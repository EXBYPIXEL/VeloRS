//! Jigsaw structure assembly: template pools, weighted element
//! selection, connector matching, depth-limited expansion, bounding
//! box collision, fallback (terminator) pools and terrain projection.
//!
//! This is the vanilla/Horizon-style machinery (pool -> element ->
//! connector -> target pool) adapted to Bedrock 1.21.50 and to the
//! embedded template set. The embedded templates carry no jigsaw
//! blocks, so connectors are declared per piece category in
//! `structures`/`dimensions` (edge-centre connectors, as in the
//! vanilla village/ancient-city/trail-ruins/bastion/end-city pools)
//! instead of being read from template block entities. Placement
//! itself still stamps the real templates through
//! `structures::place_template`, so block conversion, rotation and
//! foundations are shared with every other structure.
//!
//! Provenance: `can_attach` and the container-fit check follow
//! Horizon's `crates/horizon-world/src/worldgen/structure/
//! jigsaw.rs` (horizon-rust/horizon, LGPL-3.0-or-later; see
//! NOTICE.md), adapted to synthesized connectors and marked at
//! each site; where the vendored API is public the Horizon code
//! is called directly instead of copied (`Direction::
//! normal/opposite`, `Projection::saved_name`, the whole
//! `horizon_core::bounding_box::BoundingBox` surface behind
//! `BoundingBox3`, and `Connector`/`Junction` conversions to
//! Horizon's `Jigsaw`/`Junction` records — Horizon's own
//! `can_attach`/`Free::fits` are `pub(super)`, so those two
//! predicates stay local but run on the Horizon records/boxes).
//! Connector target names distinct from connector names,
//! placement/selection priorities, empty elements ending a
//! connector's expansion, guaranteed/limited elements,
//! junction recording, ground-level deltas, ignore-bounds
//! elements and pool aliases resolved once per assembly
//! follow the same Horizon file. Deliberate adaptations for
//! synthesized pools: a missing/empty fallback pool does not
//! kill the whole connector (Horizon skips the jigsaw when a
//! datapack pool is absent; our terminator pools can be
//! legitimately empty for some village types), and
//! processors are name-only (state/NBT processors surface as
//! helpers for the stamper). Wave 2: candidate drawing now
//! follows Horizon's `Candidates` state machine for both
//! `Draws::Vanilla` (target+fallback lists shuffled up front)
//! and `Draws::Yung` (priority entries, then weighted picks
//! without replacement, fallback only once the target pool is
//! spent; `ignore_bounds` is YUNG-only, as in Horizon), free
//! space is Horizon's nested `Free` (a connector stepping
//! inside its parent piece draws children into that piece's
//! box, siblings only), rotations and target jigsaws shuffle
//! per candidate as in `Placer::children`, and an aligned
//! vertical joint's top rotates with the piece
//! (`can_attach_rotated`).
//! The remaining assembly semantics (junction-height
//! terrain matching unless both pieces are rigid,
//! target-then-fallback candidate order over the
//! weight-expanded shuffled pool, depth `size` expanding
//! into the fallback pool only, shuffled rollable vertical
//! rotations, the expansion hack growing a child's
//! collision box upward without exempting the start piece,
//! and processors running as a sequential pipeline) follow
//! the same Horizon file / vanilla `JigsawPlacement`,
//! rewritten for
//! Bedrock because our templates carry no jigsaw blocks, so
//! connectors are synthesized per category instead of read from
//! template block entities.
//!
//! Direct-live Horizon calls (vendored copied code executed at
//! runtime, Bedrock adaptation only mapping enums/tuples at the
//! boundary): `Direction::normal/opposite`,
//! `Rotation::rotate_direction` ([`Dir::rotated`]),
//! `StructureTemplate::transform` (connector offset rotation),
//! `Projection::saved_name`, the `BoundingBox` surface behind
//! [`BoundingBox3`] (`from_corners/intersects/is_inside/
//! inflated/span/corners/center/moved/encapsulate`), and
//! Horizon's `Jigsaw`/`Junction` records behind
//! [`Connector::horizon_jigsaw`]/[`Junction::horizon`]
//! (the `can_attach`/`Free::fits` predicates themselves are
//! `pub(super)` in Horizon, so their checks run locally on
//! those Horizon records/boxes).
//! Adapted, NOT direct-live: `assemble_core` itself.
//! Horizon's public `assemble/place_start/lay_out_children`
//! require datapack `Pools` (JSON), `StructureResources`
//! (Java block registry + NBT templates carrying jigsaw
//! blocks), `FeatureBlockBindings` and a `RandomSource`;
//! this module's boundary instead has synthesized connectors,
//! centre-based [`PlacedPiece`]s, `size_of`/`height_at`
//! closures, `PyRandom`, and Bedrock-only fields Horizon
//! `PoolPiece` does not carry (depth, processors,
//! `max_slope`, `min_base_y`, `max_pieces`). Driving assembly
//! through Horizon `assemble` would mean synthesizing Java
//! NBT templates/registry here and dropping those fields, so
//! the queue/candidate/placement loop stays a local
//! adaptation of Horizon's `Placer::children`/`Candidates`
//! semantics until templates carry real jigsaw blocks.
//! Processors, pool aliases, terrain adaptation and start
//! checks likewise stay adapted: Horizon's processor/start-
//! check entry points are private or need Java registry/
//! column queries whose semantics differ from this API.
//! In particular `Candidates` (Vanilla + YUNG draws),
//! `FreeSpace` (nested free) and `can_attach_rotated` are
//! LOCAL re-implementations of Horizon's private/`pub(super)`
//! `Candidates`/`Free`/`can_attach`, running on Horizon
//! records/boxes -- adapted, not direct-live Horizon calls,
//! and not a verbatim copy. They ARE live in the one
//! `assemble_core` path every public entry point funnels
//! into, and each placed piece carries its element's
//! processors through to the stamper.
//!
//! live48 wiring lane (2026-12-16; `src/lib.rs` mounts
//! `pub mod live48;`, 46 modules in `src/live48/mod.rs`;
//! mounted is not live, and nothing below is phone-verified
//! or claimed live in game):
//! * Wired here: the three weighted-choice walks this file
//!   owned now delegate the choice to vendored Horizon
//!   `WeightedList::sample` through `live48::weighted`
//!   (`weighted_position` for the YUNG pool pick and the
//!   random pool alias, `pick_index_roll32_with` for
//!   `Processor::ApplyRandom`), keeping the exact caller
//!   draw (`PyRandom::randint` / the processor roll) and
//!   boundary semantics; oversized inputs (>8192 entries
//!   or total > `i32::MAX`) take the vendored wide choice
//!   (`pick_index_wide_with`/`pick_index_roll32_wide_with`),
//!   local fallback walks deleted. Wave 5: the draw is now
//!   `i64` (`weighted_draw`: identical `randint` stream
//!   while total <= `i32::MAX`, `PyRandom::randbelow`
//!   above it, so `(total - 1) as i32` can no longer wrap
//!   before the fallback), totals saturate instead of
//!   overflowing, and `ApplyRandom` falls back to its
//!   walk whenever the vendored list rejects (overflow
//!   total included), in `f64` so huge weights keep
//!   their ratios. [`PlacedPiece`] now also carries its
//!   element `projection` and effective
//!   `ground_level_delta` (Horizon `PoolPiece` fields),
//!   so beardifier consumers read them off the piece
//!   instead of recovering the delta from junctions;
//!   the parallel delta vec and queue projection are
//!   gone, assembly reads both off the parent piece.
//! * `live48::generator_structures` Route A is NOT wired
//!   from here, exact blocker: it is mounted but has zero
//!   production callers (grep `GeneratorStructures` outside
//!   `src/live48/` hits only a comment in `structures.rs`),
//!   and its constructor needs a Java datapack bundle
//!   (`StructureRegistry`/`StructureResources`/
//!   `FeatureBlockBindings`: pool/structure JSON, Java
//!   block registry, gzip-NBT templates with jigsaw
//!   blocks) plus a caller `StartContext` over Bedrock
//!   terrain and a production caller replacing
//!   `structures`' builders (its B1-B3). This module's
//!   boundary has none of that data -- embedded Bedrock
//!   templates carry no jigsaw blocks and connectors are
//!   synthesized -- so calling it from jigsaw would mean
//!   inventing the bundle. Owner: structures/worldgen
//!   integrator lane, once a 1.21-era bundle ships.
//! * `live48::feature_sort` `seed_index` is NOT jigsaw-
//!   side: it is the `(index, step)` vanilla mixes into
//!   `set_feature_seed` for placed *decoration features*;
//!   jigsaw assembly is structure-start generation with
//!   its own caller RNG stream, and reseeding it from a
//!   feature seed index would be invented semantics.
//!   (Wave-5 re-grep: `feature_sort` now HAS a production
//!   caller in `worldgen`'s decoration plan, so the old
//!   zero-caller note is gone; it still does not belong
//!   in jigsaw assembly.)
//! * YUNG draws / `ignore_bounds` / `yung_priority` /
//!   `yung_limit` / `min_required_depth`, connector
//!   placement/selection priorities, and guaranteed/
//!   limited elements ARE wired inside `assemble_core`
//!   (candidate gates in `Candidates::next`, priority
//!   queue + stable selection sort, `Pick::ignore_bounds`
//!   bypassing `FreeSpace::fits` while still removing the
//!   placed box), but have no production data: all five
//!   production callers use vanilla draws (`structures`
//!   village/ancient-city via `assemble_with_junctions`,
//!   trail-ruins via `assemble`; `dimensions` bastion/
//!   end-city via `assemble`) and grep shows zero
//!   setters (`with_yung_*`/`with_ignore_bounds`/
//!   `with_limit`/`with_guaranteed`/`with_priorities`)
//!   outside this file. That is correct for vanilla:
//!   YUNG fields belong to modded `yung_jigsaw`
//!   structures and priority/limit/guaranteed to
//!   Formations/Lithostitched datapack pools, none of
//!   which exist in the embedded Bedrock template set;
//!   setting nonzero values on village/bastion pools
//!   would be invented data and non-vanilla generation.
//!   Exact unblock: a pool-owning lane (`structures`/
//!   `dimensions`) loads real datapack pool data, sets
//!   the fields from it, and calls
//!   `assemble_drawing(Draws::Yung, ..)` only for
//!   `yung_jigsaw` structures (QA risk R5 stands until
//!   then: inert in game, unit-tested only).
//!
//! Caller audit (2026-12-16, structures lane; grep over
//! `src/*.rs` production code, tests excluded; mounted /
//! unit-tested is not live, nothing here is phone-verified):
//! * Production assembly callers, all vanilla draws:
//!   `structures` village + ancient-city via
//!   [`assemble_with_junctions`], trail-ruins via
//!   [`assemble`]; `dimensions` bastion extensions +
//!   end-city via [`assemble`]. [`assemble`] now layers
//!   through [`assemble_drawing`], `assemble_core` takes
//!   the [`can_attach`] specialization when both pieces
//!   are unrotated (which takes the plain
//!   [`Connector::horizon_jigsaw`] record), and
//!   [`edge_connectors`] is built from [`edge_connector`]
//!   with the flush size/2 east/south offsets `structures`
//!   had to duplicate locally -- even-sized bastion
//!   extension pieces rotated 180 degrees no longer step
//!   inside their parent and misclassify as nested. The
//!   `structures` flush duplicate can now retire onto
//!   [`edge_connectors`]/[`edge_connector`] unchanged
//!   (integrator lane; this lane owns only this file).
//! * Village POI is NOT in this module and needs no
//!   jigsaw-side wiring: village pieces/junctions from
//!   [`assemble_with_junctions`] stamp through
//!   `structures::place_template_rec`, whose
//!   `record_template_block` classifies every stamped
//!   block via Horizon `vanilla_poi` into
//!   `StructureRecords::pois`, `village_spawns` claims
//!   beds/workstations/bell off the same pieces, and
//!   `server`'s `PoiManager` is the single POI owner.
//!   Jigsaw's contract ends at pieces + junctions +
//!   per-piece processors/projection/ground delta.
//! * Re-audit (2026-12-16, jigsaw lane, grep-verified, no
//!   cargo, not phone-verified): the `structures` flush
//!   duplicate HAS retired onto [`edge_connectors`]/
//!   [`edge_connector`], `PlaceOpts::processors` is the
//!   piece's whole owned list (no 2-slot truncation), and
//!   village/ancient-city/trail-ruins pieces all stamp
//!   with `piece.processors`. Wired from this file in
//!   this pass: [`has_processor`] recurses into nested
//!   lists (the stamper's production `LavaSubmerged`
//!   gate was shallow), [`processor_ignores`] selects the
//!   `Condition` branch by template block instead of
//!   any-branch skipping, [`block_rot_keeps`]/
//!   [`gravity_offset`] recurse into ApplyRandom/Capped/
//!   Condition nests, an unsizable start element places
//!   nothing instead of a phantom 1x1 piece (Horizon
//!   `place_start` None), non-positive child sizes skip
//!   the candidate, and the max-distance container
//!   saturates instead of wrapping.
//! * Re-audit 2 (2026-12-16, jigsaw lane, grep-verified,
//!   no cargo, not phone-verified): the stamper has since
//!   wired [`flood_air_result`], [`capped_changed_indices`],
//!   [`process_block_name_ctx`] (real world/relative/
//!   reference context, not 0,0,0) and the [`has_processor`]
//!   gravity gate (plain `Gravity` or `GravityOffset`,
//!   nested included), so the paragraph this replaces is
//!   superseded. Still zero production callers:
//!   [`processor_ignores`]/[`processor_protects`]/
//!   [`processor_discards`], [`apply_capped`],
//!   [`CappedBudget`], [`assembly_bounds`],
//!   [`process_block_name`]/[`process_block_name_at`], and
//!   this file's [`block_rot_keeps`]/[`gravity_offset`] --
//!   `structures` runs name-aware local duplicates
//!   (`block_rot_keeps_local`, `processor_gravity_offset`)
//!   because these helpers cannot select a `Condition`
//!   branch by template block (gravity) or must not
//!   recurse into `Capped` delegates the stamper's capped
//!   post-pass already handles (block rot); retiring those
//!   duplicates needs a name-aware signature here plus a
//!   structures-lane switch, not a silent swap. No
//!   production pool constructs `DiscardInput`/`FloodAir`/
//!   `BlockIgnore`/`ProtectedBlocks` today, so the dead
//!   helpers lose no live output. `dimensions`
//!   bastion/end-city pieces still stamp without
//!   `piece.processors` (their pools set none today --
//!   dimensions lane, same one-line `with_processors`
//!   the structures builders already use; its ruined
//!   portal does pass `BlackstoneReplace`+`Mossify`
//!   directly). Extreme-coordinate hardening in this
//!   pass: position-predicate distances, bounding-box
//!   centre/inflate/span/volume/chunk-reach, terrain
//!   kernel distance/`dy`, junction deltas and start-check
//!   radii/columns saturate or clamp instead of wrapping
//!   or panicking in debug (identical in-range values;
//!   production coordinates never reach these edges).
//!   [`Connector::final_state`] has no production setter
//!   or reader: embedded templates carry no jigsaw
//!   blocks, and the stamper already replaces real
//!   template jigsaw blocks via [`jigsaw_replacement`]
//!   from the template's own final_state. Beardifier/bounds
//!   API ([`assembly_bounds`], [`PlacedPiece::ground_y`],
//!   [`BoundingBox3::is_close_to_chunk`],
//!   [`BoundingBox3::horizon_center`]/`volume`/
//!   `corners`/`moved`/`inflated`,
//!   [`TemplatePool::total_weight`]) -- consumers are
//!   `structures::capture_jigsaw_beard` (which still
//!   recovers the delta from `junctions[i][0]` and takes
//!   a name-based `is_rigid` closure instead of
//!   [`PlacedPiece::is_rigid`]/`ground_level_delta`) and
//!   chunk-close collection in worldgen; integrator lane.
//!   Serialization inverses ([`Dir::from_name`],
//!   [`Projection::from_saved_name`],
//!   [`Joint::from_rollable`],
//!   [`TerrainAdaptation::from_name`]) and
//!   [`assemble_with_aliases`] -- no datapack/alias data
//!   or saved-jigsaw reader exists in the embedded set;
//!   pool-owning lane, same unblock as YUNG above.
//! * Rot/gravity retirement signatures (2026-12-16,
//!   jigsaw lane, no cargo, not phone-verified):
//!   [`block_rot_keeps_capped_stopping`] and
//!   [`gravity_offset_for_capped_stopping`] now carry the
//!   exact traversal policy of the `structures` local
//!   walks (`block_rot_keeps_local` /
//!   `processor_gravity_offset`) -- name-selected
//!   `Condition` branch, every `ApplyRandom` branch,
//!   `Reference` in order, and stopping at `Capped` so
//!   the stamper's capped post-pass owns the delegate
//!   under its cap -- so those duplicates can retire
//!   whole, with no weakening and no behaviour change.
//!   They have no production caller yet: the switch is
//!   the structures lane's (this lane owns only this
//!   file), and until it lands they are unit-tested
//!   only, not live. The older [`block_rot_keeps`] /
//!   [`gravity_offset`] keep their any-branch /
//!   capped-recursing existence semantics unchanged.
//! * Junction dest projection (2026-12-16, jigsaw lane,
//!   grep-verified, no cargo, not phone-verified):
//!   [`Junction`] now carries Horizon's `dest_projection`
//!   itself, recorded in `assemble_core` exactly as
//!   Horizon `Placer::children` records it -- the parent
//!   piece's junction names the child's projection, the
//!   child's junction names the parent's (rigid parent ->
//!   `Rigid`, else `TerrainMatching`) -- so
//!   [`Junction::horizon`] no longer needs a caller to
//!   supply (or guess) it and [`Junction::from_horizon`]
//!   round-trips whole. This is live data on the real
//!   `assemble_with_junctions` path (village + ancient
//!   city in `structures`); the beard capture there still
//!   drops it into `density::JigsawJunction` (which has
//!   no such field), so no stamped output changes yet.
//! * Processor hardening (2026-12-16, jigsaw lane,
//!   grep-verified, no cargo, not phone-verified): the
//!   structures switch HAS landed --
//!   [`block_rot_keeps_capped_stopping`] /
//!   [`gravity_offset_for_capped_stopping`] are the
//!   stamper's per-block rot/gravity walks now, so the
//!   "no production caller yet" above is superseded.
//!   [`processor_any_capped_stopping`] now carries the
//!   exact traversal of the stamper's remaining local
//!   walk (`structures::processor_any`: name-selected
//!   `Condition`, any-branch `ApplyRandom`, stops at
//!   `Capped`, `want` on leaves only), so the
//!   ignore/protect/discard/sea-level/lava/flood gates
//!   can retire onto it whole; it has no production
//!   caller yet (structures lane's switch). The older
//!   [`processor_ignores`] / [`processor_protects`] /
//!   [`processor_discards`] still recurse into
//!   `Capped` and must not be wired into the per-block
//!   pass. Roll hardening, in-range identical: a
//!   pipeline roll outside `[0, 1)` fires no chance
//!   processor anywhere in the nest (NaN sentinel; a
//!   NaN roll previously fired `Rule`, a negative roll
//!   fired every chance arm), a NaN rule probability
//!   skips the rule, and a `block_rot` roll outside
//!   `[0, 1]` (or NaN integrity) never keeps (a
//!   negative roll previously kept at integrity 0).
//!   [`capped_changed_indices`]' shuffle draw no
//!   longer wraps its bound past `i32::MAX` items
//!   (same `randint` stream in range).
//! * Assembly arithmetic hardening (2026-12-16,
//!   jigsaw lane, no cargo, not phone-verified):
//!   every coordinate computation in `assemble_core`
//!   (connector/target positions, bbox adjacency,
//!   terrain/rigid base Y, slope sampling, expansion-
//!   hack stepping, candidate/parent boxes, junction
//!   deltas/ground heights, depth and limit counts)
//!   plus `bbox_of`/`expanded_top` now saturates
//!   instead of wrapping or panicking in debug at
//!   extreme caller coordinates/sizes/offsets
//!   (identical in-range values and RNG stream;
//!   production coordinates never reach these
//!   edges). A connector offset of `i32::MIN` is
//!   clamped before Horizon's `transform` negates
//!   it. [`BoundingBox3::moved`] delegates to
//!   Horizon, saturating at the edge like
//!   `inflated_xz_y` (core saturates both). Chance
//!   values must be finite
//!   to fire: an infinite `Mossify`/`BlockAge`/
//!   `CopperOxidize`/`Pick` threshold, rule
//!   probability, `block_rot` integrity or position-
//!   predicate chance no longer fires/keeps/passes
//!   (NaN already did not; finite values, including
//!   probabilities above 1, are untouched), and
//!   [`PosPredicate::test`] rejects an out-of-range
//!   roll on its chance arms (a negative roll
//!   previously passed even at chance 0).
//!   `assemble_with_aliases` resolves a duplicated
//!   alias once, first binding winning -- matching
//!   [`resolve_pool_alias`] -- instead of re-rolling
//!   it and letting the last binding win; random-
//!   group draws past `i32::MAX` groups use
//!   `randbelow` instead of wrapping the bound, and
//!   a negative `edge_connector` size clamps to the
//!   centre instead of mirroring the connector.
//! * `collect_capped` equivalent (2026-12-16, jigsaw
//!   lane, grep-verified, no cargo, not
//!   phone-verified): [`collect_capped`] /
//!   [`CappedNode`] / [`CappedPath`] /
//!   [`CappedPathStep`] now carry the stamper's
//!   capped-occurrence collector exactly (traversal
//!   order and occurrence paths unchanged), and
//!   [`capped_paths_for`] its per-stamp eligibility
//!   simulation, so `structures::collect_capped` /
//!   `capped_paths_for` / `capped_walk` /
//!   `apply_random_index` / `capped_bare_name` can
//!   retire whole. Two pipeline-agreement fixes over
//!   that copy: `Condition`/`Reference` branches
//!   recurse on the container's derived roll as
//!   `process_list_ctx` passes it (the copy passed
//!   the base roll, drawing a different branch once
//!   a chance processor preceded the container), and
//!   the `ApplyRandom` branch choice is the shared
//!   [`apply_random_index`] the name pipeline itself
//!   now runs (the copy's fallback-only walk diverges
//!   from the vendored draw for large totals near
//!   roll 1). No production caller yet: the switch
//!   is the structures lane's (this lane owns only
//!   this file), no production pool constructs
//!   `Capped`/`Condition`/`ApplyRandom` today, and
//!   until the switch lands these are unit-tested
//!   only, not live.
//! * Re-audit 3 (2026-12-16, jigsaw lane, grep-verified,
//!   no cargo, not phone-verified): the structures
//!   switches above HAVE landed --
//!   [`processor_any_capped_stopping`] is the stamper's
//!   per-block ignore/protect/discard/sea-level/lava/
//!   flood gate walk, and [`collect_capped`] /
//!   [`capped_paths_for`] / [`capped_changed_indices`]
//!   run its capped post-pass, so the "no production
//!   caller yet" notes for those are superseded (still
//!   no production pool constructs `Capped` /
//!   `Condition` / `ApplyRandom`, so that machinery
//!   remains inert in game until pool data does).
//!   [`Processor::BlockAge`] now follows Horizon
//!   `block_age` arm for arm (0.5 gate for
//!   stone/stone-bricks/chiseled and the stairs tag,
//!   mossy-vs-plain pair by mossiness, slabs/walls
//!   mossify by mossiness, obsidian 0.15; cobble /
//!   deepslate / nether / blackstone families pass
//!   through) instead of the old local table that
//!   cracked/mossified those families at
//!   `roll < mossiness` and never aged stone, chiseled
//!   bricks, or non-stone-brick stairs/slabs/walls;
//!   this is live on the trail-ruins pool
//!   (`Mossify(0.2)` + `BlockAge(0.2)` in `structures`).
//!   Assembly now caches the junction heightmap sample
//!   once per connector (Horizon `base_height`) and
//!   the candidate footprint once per rotation, instead
//!   of re-calling `height_at`/`size_of` on every
//!   candidate/rotation/mate attempt; placement, RNG
//!   order and the unsizable skip are unchanged.
//! * Step 5 (2026-12-16, jigsaw lane, no cargo, not
//!   phone-verified): slope verdicts cache per
//!   footprint on a connector (weight-expanded house
//!   copies retrying one footprint re-sampled all nine
//!   heightmap columns each) and sampling exits as
//!   soon as the range is past the limit -- same
//!   verdict, placement and RNG order, fewer
//!   `height_at` calls on the live village house path
//!   (`max_slope` in `structures`). The expansion
//!   hack's `expand_to` is now computed once per
//!   candidate rotation, as Horizon computes it before
//!   the mate loop, in centre-relative arithmetic (no
//!   per-mate recompute or target vec, and the inside
//!   test stays exact at extreme centres), and its
//!   `max_size` walk counts only elements a draw can
//!   pick -- Horizon's weight-expanded templates --
//!   so a weight-0 element reserves no room unless it
//!   is guaranteed (vanilla draws) or YUNG-priority
//!   (YUNG draws), the two ways such an element can
//!   still be drawn here. No production pool sets
//!   weight 0 today, so village output is unchanged;
//!   the slope cache is the live-path win.
//! * Adapter step 5 (2026-12-16, jigsaw lane, no
//!   cargo, not phone-verified; `docs/
//!   ADAPTER_ADOPTION_ORDER.md` step 5, distinct from
//!   the slope-cache "Step 5" above): the local
//!   `horizon_rotation` copy is deleted and the shared
//!   `crate::horizon_adapter::horizon_rotation` is
//!   imported for `Connector::rotated_offset` (its
//!   only remaining site; the 3-D offset transform
//!   itself stays local, it is not covered by
//!   `bedrock_template_local_pos`), `Dir::rotated`
//!   delegates to `horizon_direction_rotated`, and
//!   `Projection::saved_name`/`from_saved_name`
//!   delegate to `horizon_projection_name`/
//!   `horizon_projection_from_name` behind the
//!   unchanged lane signatures. Bodies are identical
//!   (adapter `horizon_rotation` is the same
//!   `Rotation::ALL[rem_euclid(4)]` mapping,
//!   `horizon_direction_rotated` the same
//!   `rotate_direction`, projection names the same
//!   Horizon `saved_name` scan), so no placement,
//!   rotation or serialized name changes; pinned
//!   exhaustively in
//!   `horizon_rotation_and_transform_delegation` and
//!   `horizon_direction_and_projection_round_trip`
//!   (tests added/extended, not run -- no cargo).
//!   `Dir::horizon`/`from_horizon` and
//!   `Projection::horizon`/`from_horizon` stay
//!   lane-owned. This is the proof run for the shared
//!   rotation import; structures step 6 is now
//!   unblocked but is its own isolated lane change,
//!   not done here.
//! * Processor sourced-data audit (2026-12-16, jigsaw
//!   lane, no cargo, not phone-verified): three
//!   name-table divergences fixed against their
//!   sources, tests extended (not run).
//!   [`jigsaw_replacement`] now follows Horizon
//!   `Processor::JigsawReplacement` exactly: only
//!   `structure_void`/unparseable final_state stamps
//!   nothing, `air` stamps as a real block (clearing,
//!   subject to the stamper's `skip_air`), and a
//!   final_state with `[props]` compares by block
//!   name. [`gravity_affected`] gains `powder_snow`
//!   (vanilla falling block; `features::is_gravity`'s
//!   list). `CopperOxidize` gains the Bedrock double
//!   cut-copper slab arms (`double_` mid-name, the
//!   stamper's `type=double` rename), so double slabs
//!   age with their single neighbours; waxed doubles
//!   still never age. Blackstone double-slab forms
//!   were NOT added: no sourced Bedrock name for them
//!   exists in this repo, and inventing one risks an
//!   unregistered output.
//! * Consumable assembly output (2026-12-16, jigsaw
//!   lane, no cargo, not phone-verified): a pool
//!   element may declare centre-relative
//!   [`LootAttachment`]s / [`SpawnerAttachment`]s
//!   (the block-entity data a template piece carries
//!   beside its blocks); [`assemble_output`] returns
//!   them transformed to world position/rotation as
//!   [`AssemblyLootRecord`]s /
//!   [`AssemblySpawnerRecord`]s in one
//!   [`AssemblyOutput`] with the pieces and junctions,
//!   field-mirroring `structures::LootRecord` /
//!   `SpawnerRecord` so the stamper/record owner can
//!   consume them 1:1 instead of assembly dropping
//!   them. The older [`assemble`] /
//!   [`assemble_with_junctions`] signatures are
//!   unchanged and discard the records, exactly as
//!   `assemble` already discards junctions; no
//!   production pool declares attachments yet (pool
//!   data is the structures/dimensions lane's), so
//!   nothing is live or phone-proven from this alone,
//!   and stamp-time scanning in `structures` remains
//!   the current loot/spawner source -- a consumer
//!   must claim each cell once, not both.
//! * Missing-vs-empty `final_state` decision pin
//!   (2026-12-16, jigsaw lane, no cargo, not
//!   phone-verified): [`jigsaw_replacement_prop`]
//!   pins the prop-boundary decision the stamper's
//!   `entry.prop("final_state").unwrap_or(
//!   "minecraft:air")` left implicit -- a jigsaw
//!   block whose `final_state` prop is MISSING
//!   stamps `minecraft:air`, while a prop present
//!   but EMPTY (unparseable) stamps nothing. Both
//!   arms are Horizon's: `Processor::
//!   JigsawReplacement` (processor.rs) defaults a
//!   missing/non-string `final_state` key to
//!   `"minecraft:air"` and drops the block when
//!   `parse_state_string` rejects the text (empty
//!   included); `legacy.rs` defaults a missing key
//!   to air the same way. So missing != empty is
//!   vanilla, not a divergence to collapse. The
//!   stamper can retire its `unwrap_or` onto this
//!   helper unchanged (structures lane's switch;
//!   until then it is unit-tested only, and the
//!   live stamper already answers identically).
//!   One boundary the prop cannot express: Horizon
//!   leaves a jigsaw with NO block-entity NBT at
//!   all unchanged (`return Ok(Some(info))`); a
//!   caller collapsing no-NBT into `None` here
//!   gets air instead -- distinguishing that needs
//!   an NBT-presence bit from the stamper, not a
//!   different pin. This is the template jigsaw
//!   block's prop, not [`Connector::final_state`]
//!   (still no production setter/reader).
//! * Expansion-hack `max_size` sizable-only
//!   (2026-12-16, jigsaw lane, no cargo, not
//!   phone-verified): the tallest-element walk now
//!   applies the placement path's own size filter
//!   (every dimension positive) before taking the
//!   height, so a drawable (weighted, guaranteed or
//!   YUNG-priority) but unsizable element -- zero or
//!   negative width/depth at a tall height, which
//!   candidate placement always skips -- no longer
//!   grows a piece's collision box and starves a
//!   neighbour that fits. Sizable elements reserve
//!   exactly as before (full Y span); no production
//!   pool is known to carry an unsizable element, so
//!   this is a consistency hardening, not a claimed
//!   village-output change. Pinned in
//!   `step5_slope_cache_and_expand_max_size`
//!   (tests extended, not run -- no cargo).
//! * Processor nesting depth cap (2026-12-16, jigsaw
//!   lane, no cargo, not phone-verified): every
//!   recursive processor walk -- the name pipeline,
//!   ignore/protect/discard, block-rot and gravity
//!   (both traversals), the capped-stopping existence
//!   walk, `collect_capped`, `capped_paths_for` and
//!   `has_processor` -- now stops at 128 nested
//!   processor lists with that walk's neutral answer
//!   (name unchanged / not found / keep / no offset /
//!   nothing collected) instead of recursing until
//!   the stack overflows on a pathologically deep
//!   `Reference`/`Condition`/`ApplyRandom`/`Capped`
//!   nest in the per-block stamper path. Production
//!   lists nest a handful deep, so in-range
//!   behaviour and RNG order are unchanged; a leaf
//!   past the cap is simply not reached, in every
//!   walk alike, so pipeline and capped simulation
//!   still agree. Pinned in
//!   `processor_nesting_depth_cap` (tests added, not
//!   run -- no cargo).
//! * Start-check radius cap (2026-12-16, jigsaw lane,
//!   no cargo, not phone-verified): a biome/terrain
//!   radius past 32 chunks now fails the check closed
//!   with no sampling instead of walking a
//!   `(2r+1)^2` chunk square -- `i32::MAX` hung the
//!   start check effectively forever from two `i32`
//!   fields. Clamping instead would pass a check over
//!   a smaller area than it demands, so over-cap is a
//!   plain `false`. Production radii are 1 (mansion;
//!   Horizon's examples 1-2), so in-range sampling,
//!   order and answers are unchanged; a terrain
//!   radius with no `terrain_range` still samples
//!   nothing and does not fail on radius alone.
//!   Pinned in `start_check_radius_cap` (tests added,
//!   not run -- no cargo).
//! * Empty-draw guard (2026-12-16, jigsaw lane, no
//!   cargo, not phone-verified): `weighted_draw` with
//!   a non-positive total and `group_index` with zero
//!   entries now return 0 without touching the RNG
//!   instead of drawing `randint(0, -1)` /
//!   `randbelow(0)`, whose rejection loop never
//!   terminates. Both callers already guard today
//!   (`total <= 0` / `groups.is_empty()`), so this is
//!   defence in depth at the draw itself; in-range
//!   draws and RNG order are unchanged. Pinned in
//!   `empty_draw_guard` (tests added, not run).
//! * Assembly config codec caps (2026-12-16, jigsaw
//!   lane, no cargo, not phone-verified): the effective
//!   `size` / `max_distance` clamp to vanilla's codec
//!   maxima (20 / 128 horizontal, Horizon
//!   `jigsaw_in_range`) instead of trusting caller
//!   `i32`s -- `size: i32::MAX` with a self-referential
//!   pool and a huge `max_pieces` expanded until the
//!   container or memory gave out (and at depth
//!   `i32::MAX` the saturating depth never passes
//!   `size`, so fallback expansion never ends), and
//!   `max_distance: i32::MAX` made the container the
//!   whole coordinate range. Clamping keeps the
//!   structure (the weight clamp's precedent), unlike
//!   Horizon's decode refusal; production passes
//!   size 2-7 / distance 48-80, so in-range assembly
//!   and RNG order are unchanged. Pinned in
//!   `assembly_config_codec_caps` (tests added, not
//!   run).
//! * Assembly piece-count cap (2026-12-16, jigsaw
//!   lane, no cargo, not phone-verified): the
//!   effective `max_pieces` now clamps to 512 --
//!   size/distance caps alone still let a branching
//!   self-referential pool (four connectors a piece,
//!   depth 20, reach 128) grow `placed`/queue/free
//!   space to ~900 pieces, and denser synthesized
//!   connectors past that, when a caller passes
//!   `usize::MAX`; every placed piece also lengthens
//!   the collision/free-space scans for the next.
//!   512 is 8x the default (64); production passes
//!   12-48, so in-range assembly and RNG order are
//!   unchanged, and the start piece still always
//!   places. Pinned in `assembly_max_pieces_cap`
//!   (tests added, not run).
//! * Assembly connector fan-out cap (2026-12-16,
//!   jigsaw lane, no cargo, not phone-verified):
//!   only the first 256 connectors of a piece (in
//!   declaration order) are cloned into the queue,
//!   tried as mates, or walked by the expansion
//!   hack -- the piece-count cap alone does not
//!   bound work, since every parent connector
//!   builds a fresh candidate list (weight-expanded
//!   target + fallback pools) and tries it over
//!   four rotations and every mate, so one piece
//!   carrying a huge synthesized connector list
//!   multiplied assembly cost without placing a
//!   single extra piece. 256 is 32x the densest
//!   production piece (8 connectors; the rest use
//!   4), so in-range assembly and RNG order are
//!   unchanged; past the cap the extra connectors
//!   are simply not considered, exactly as if the
//!   element had declared only the first 256.
//!   Pinned in `assembly_connector_cap` (tests
//!   added, not run).
//! * Pool element cap (2026-12-16, jigsaw lane, no
//!   cargo, not phone-verified): only the first 512
//!   elements of a pool (in declaration order) are
//!   considered -- by vanilla trial order, YUNG
//!   draws, the expansion hack's tallest-element
//!   walk, and `total_weight` alike. The connector
//!   cap bounds how many candidate lists get built,
//!   not how big each one is: every parent connector
//!   weight-expands (up to 150 copies an element)
//!   and shuffles the target + fallback pools, so
//!   one huge synthesized pool multiplied that cost
//!   per connector. 512 is far above every
//!   production pool (template-prefix lists and
//!   1-4 explicit elements), so in-range assembly
//!   and RNG order are unchanged; past the cap the
//!   extra elements are simply not considered,
//!   exactly as if the pool had declared only the
//!   first 512. Pinned in `assembly_pool_element_cap`
//!   (tests added, not run).
//! * Element attachment cap (2026-12-16, jigsaw
//!   lane, no cargo, not phone-verified): only the
//!   first 256 loot and first 256 spawner
//!   attachments of one element (in declaration
//!   order) are emitted as records per placed
//!   piece. The piece cap bounds how many pieces
//!   place, not how many records each one clones
//!   into the output: one element carrying a huge
//!   synthesized attachment list multiplied record
//!   memory (a template-string clone apiece) by
//!   every placement of that element. No production
//!   pool declares attachments yet and a template
//!   piece carries a handful of chests/spawners, so
//!   in-range output and RNG order are unchanged;
//!   past the cap the extras are simply not
//!   emitted, exactly as if the element had
//!   declared only the first 256 of each kind.
//!   Pinned in `assembly_element_attachment_cap`
//!   (tests added, not run).
//! * Element processor cap (2026-12-16, jigsaw
//!   lane, no cargo, not phone-verified): only the
//!   first 256 processors of one element (in
//!   declaration order) are cloned onto a placed
//!   piece, start piece included. The piece cap
//!   bounds how many pieces place, not how wide
//!   each one's processor list is: every placement
//!   cloned the whole list into the output, and
//!   the stamper then walks that list per stamped
//!   block -- the nesting depth cap bounds depth,
//!   not breadth, so one huge synthesized list
//!   multiplied both record memory and per-block
//!   work by the placement count. Production
//!   lists carry one or two processors, so
//!   in-range output and RNG order are unchanged;
//!   past the cap the extras are simply not
//!   carried, exactly as if the element had
//!   declared only the first 256. Pinned in
//!   `assembly_element_processor_cap` (tests
//!   added, not run).
//! * Pool alias cap (2026-12-16, jigsaw lane, no
//!   cargo, not phone-verified): only the first
//!   256 entries at every alias breadth level, in
//!   declaration order, are considered -- the
//!   alias list itself, a random alias's targets,
//!   a random group's groups, and the chosen
//!   group's bindings. The piece/connector/pool
//!   caps do not bound this:
//!   `assemble_with_aliases` resolved every
//!   declared alias before assembly and each
//!   resolution rescanned the whole list, so one
//!   huge synthesized list cost quadratically and
//!   rolled RNG once per random alias; a random
//!   alias's targets were weighed and walked
//!   whole, and a chosen group's bindings were
//!   inserted whole into the resolved map. No
//!   production pool declares aliases yet and a
//!   vanilla `pool_aliases` list carries a handful
//!   of each, so in-range resolution, assembly
//!   and RNG order are unchanged; past the cap
//!   the extras are simply not considered,
//!   exactly as if only the first 256 at that
//!   level had been declared. Pinned in
//!   `assembly_pool_alias_cap` (tests added, not
//!   run).
//! * Processor table/list breadth cap (2026-12-16,
//!   jigsaw lane, no cargo, not phone-verified):
//!   only the first 256 entries at every processor
//!   breadth level, in declaration order, are
//!   considered -- a processor list itself (top
//!   level, `Condition` branch, `Capped` delegate),
//!   `Reference`/`ApplyRandom` sub-lists, and the
//!   leaf tables (`Rule` rules, `BlockSwap` pairs,
//!   `Pick` picks, `BlockIgnore`/`ProtectedBlocks`/
//!   `BlockRotSet` name sets). The element
//!   processor cap bounds only the list assembly
//!   clones onto a piece; the stamper walks these
//!   lists/tables per stamped block through the
//!   public helpers, and the nesting depth cap
//!   bounds depth, not breadth, so one huge
//!   synthesized table multiplied per-block work
//!   (Horizon `process_block` walks the same
//!   tables whole; its lists come from datapack
//!   files). Every walk applies the same cap --
//!   name pipeline, ignore/protect/discard, rot
//!   and gravity (both traversals), the
//!   capped-stopping existence walk,
//!   `collect_capped`, `capped_paths_for` and
//!   `has_processor` -- so pipeline and capped
//!   simulation still agree and capped occurrence
//!   indices are unchanged. Production lists and
//!   tables carry a handful of entries, so
//!   in-range behaviour and RNG order are
//!   unchanged; past the cap the extras are
//!   simply not considered, exactly as if only
//!   the first 256 at that level had been
//!   declared. The capped-stopping/collect
//!   helpers are exact stamper replacements
//!   in range; past the cap they answer for the
//!   capped list. Pinned in
//!   `processor_table_breadth_cap` (tests added,
//!   not run).
//! * Bedrock double-slab processor forms
//!   (2026-12-16, jigsaw lane, no cargo, not
//!   phone-verified): the stamper renames a
//!   template `type=double` slab to its Bedrock
//!   `*_double_slab` name before the processor
//!   pipeline runs, but only `CopperOxidize`
//!   knew those forms. `Mossify` collapsed
//!   `stone_brick_double_slab` /
//!   `cobblestone_double_slab` to the single
//!   mossy slab (a full block became a half
//!   slab), `BlockAge`'s slab arm did the same
//!   to every `*_double_slab`, and
//!   `BlackstoneReplace` passed every double
//!   form through unreplaced (and missed
//!   `normal_stone_slab`, the Bedrock spelling
//!   of Horizon's `stone_slab` arm). All three
//!   now answer in the double form, sourced
//!   from `data/block_registry.txt`
//!   (`mossy_stone_brick_double_slab`,
//!   `mossy_cobblestone_double_slab`,
//!   `blackstone_double_slab`,
//!   `polished_blackstone_double_slab`,
//!   `polished_blackstone_brick_double_slab`
//!   all registered) -- superseding the older
//!   note that no sourced blackstone double
//!   name existed. This is live-path data:
//!   trail-ruins `Mossify` + `BlockAge` and
//!   ruined-portal `BlackstoneReplace` +
//!   `Mossify` in `structures`/`dimensions`
//!   run these arms on stamped names; single
//!   slabs and every other arm are unchanged,
//!   RNG order included. Pinned in
//!   `processor_double_slab_forms` (tests
//!   added, not run -- no cargo).
//! * Processor Bedrock name-spelling audit
//!   (2026-12-16, jigsaw lane, no cargo, not
//!   phone-verified): the stamper feeds this
//!   pipeline Bedrock names (`java_to_bedrock`
//!   runs first in `structures`), but three
//!   arms still spoke Java. `BlockAge`'s
//!   stairs pair emitted `minecraft:stone_slab`
//!   and `BlackstoneReplace` emitted
//!   `minecraft:iron_chain` -- neither is in
//!   `data/block_registry.txt` (the Bedrock
//!   spellings are `normal_stone_slab` and
//!   `chain`); the stamper's name resolver
//!   rescued the slab through its Java map
//!   but had no `iron_chain` arm, so a nether
//!   ruined portal's iron bars fell back to
//!   stone instead of becoming chain. And
//!   Bedrock `stone_stairs` is cobblestone
//!   stairs (Java `stone_stairs` arrives as
//!   `normal_stone_stairs`), so `Mossify`
//!   never fired on cobble stairs and
//!   `BlackstoneReplace` polished them while
//!   passing real stone stairs through. All
//!   three now use the Bedrock spellings
//!   (the Java `cobblestone_stairs` input
//!   arm is kept); every other processor
//!   input/output literal was audited
//!   against the registry and already
//!   matches. Live-path data only: trail-
//!   ruins `Mossify` + `BlockAge` and nether
//!   ruined-portal `BlackstoneReplace` +
//!   `Mossify` run these arms, but nothing
//!   here is phone-proven. Pinned in
//!   `processor_bedrock_name_spellings`
//!   (tests added, not run -- no cargo).
//! * Processor node budget (2026-12-16, jigsaw
//!   lane, no cargo, not phone-verified): the
//!   depth (128) and breadth (256) caps did not
//!   bound total walk work, because processor
//!   lists are `&'static` slices a `Reference`
//!   can name repeatedly -- the same sub-list
//!   referenced 256 times, nested a few levels,
//!   is a DAG whose walk multiplies
//!   exponentially while every level stays
//!   inside both caps, and these walks run per
//!   stamped block (`collect_capped` also grew
//!   its output vec without bound). All twelve
//!   recursive walks (the pipeline, the
//!   existence/rot/gravity helpers, the
//!   capped-stopping trio, `collect_capped`,
//!   `capped_paths_for`, `has_processor`) now
//!   share one [`MAX_PROCESSOR_NODES`] budget
//!   per top-level call: each list entered and
//!   each processor visited spends a node, and
//!   past the budget the walk answers with the
//!   depth cap's neutral value, as if the
//!   unvisited remainder were undeclared.
//!   Production lists carry a handful of
//!   processors, so this is caller-ready
//!   hardening only: no production data reaches
//!   it, nothing here is live-proven in game,
//!   and in-range behaviour, traversal order
//!   and RNG order are unchanged. Pinned in
//!   `processor_node_budget` (tests added, not
//!   run -- no cargo).
//! * Inclusive box end at the coordinate edge
//!   (2026-12-17, jigsaw lane, no cargo, not
//!   phone-verified): every inclusive box end was
//!   `saturating_add(..).saturating_sub(1)`, so a
//!   one-block span sitting on `i32::MAX` (footprint
//!   min and saturating exclusive end both `MAX`, or
//!   `base_y == MAX`) produced an INVERTED box --
//!   max below min -- in [`PlacedPiece::
//!   bounding_box`], `expanded_top`, the start
//!   collision top, the parent/candidate boxes and
//!   the slope-sample corner. `FreeSpace::fits`
//!   waves an inverted candidate through (its max
//!   is inside every container) while `contains`/
//!   `volume` see nothing, and `assembly_bounds`
//!   encapsulated the inversion whole. All sites
//!   now go through `inclusive_end`, which clamps
//!   the inclusive end to the span's min (the edge
//!   block itself); in-range boxes, placement and
//!   RNG order are unchanged, and production
//!   coordinates never reach the edge, so this is
//!   caller-ready hardening only. Pinned in
//!   `inclusive_box_end_at_coordinate_edge`
//!   (tests added, not run -- no cargo).
//! * Inverted-box wrapper semantics (2026-12-18,
//!   jigsaw lane, no cargo, not phone-verified):
//!   [`BoundingBox3`]'s public fields can be written
//!   inverted, and every Horizon-delegated method
//!   already read that box in ordered form, but the
//!   derived equality/`Debug` compared/printed the
//!   raw fields and `volume` alone called it empty.
//!   Equality, `Debug`, and `volume` now use the
//!   same ordered Horizon box as `contains`, `span`,
//!   `intersects`, and the rest, matching vanilla's
//!   ordering constructor; ordered boxes (every
//!   production box) are unchanged. Pinned in
//!   `extreme_coordinates_saturate_not_wrap`
//!   (tests added, not run -- no cargo).
//! * Dual count limits (2026-12-18, jigsaw lane,
//!   no cargo, not phone-verified): a YUNG element
//!   carrying both a `yung_limit` and a Lithostitched
//!   `limit` was gated by both in `Candidates::next`
//!   but counted under only the YUNG name when
//!   placed (`Pick` carried one key), so the
//!   `limit` count never rose and its cap never
//!   bound. `Pick` now carries both keys and
//!   placement counts each once (a shared key
//!   counts once, not twice); single-limit and
//!   vanilla-draw behaviour, placement and RNG
//!   order are unchanged, and no production pool
//!   declares either limit yet. Pinned in
//!   `yung_and_limited_counts_both_apply` (tests
//!   added, not run -- no cargo).
//! * Unreachable ApplyRandom branches (2026-12-18,
//!   jigsaw lane, no cargo, not phone-verified): a
//!   branch with weight <= 0 is never drawn by
//!   [`apply_random_index`] (zero weights never win,
//!   an all-non-positive table draws nothing), but
//!   every existence walk -- ignore/protect/discard,
//!   block-rot and gravity (both traversals), the
//!   capped-stopping any walk, `has_processor`, and
//!   `collect_capped` -- still treated it as
//!   reachable, so a dead branch could drop, settle
//!   or gate a block the name pipeline never sends
//!   through it. The walks now consider only
//!   drawable (positive-weight) branches, as
//!   `capped_paths_for` already did through
//!   `apply_random_index`; positive branches are
//!   still all checked (the drawn list is unknown
//!   at those boundaries), and no production pool
//!   constructs `ApplyRandom` yet. Pinned in
//!   `apply_random_zero_weight_branch_is_unreachable`
//!   (tests added, not run -- no cargo).
//! * Vertical stacking flush (2026-12-18, jigsaw
//!   lane, no cargo, not phone-verified): an
//!   exterior rigid vertical joint stacked one
//!   layer too high/low. Synthesized connectors
//!   mark the flush plane (end-city `Up` offset =
//!   piece height, mate `Down` offset 0 -- the
//!   same convention `edge_connectors` use
//!   horizontally, where bbox adjacency already
//!   compensates), but rigid vertical placement
//!   added the connector step on top, so every
//!   tower floor/roof floated one empty layer
//!   above the piece below (pitch height+1, where
//!   the side tower stacks at pitch height). An
//!   exterior rigid vertical joint now places on
//!   the flush plane and its junction `delta_y`
//!   drops the step to match, so the child's
//!   ground Y still equals the parent's; nested
//!   (interior) and terrain-projected joints keep
//!   Horizon offset/heightmap arithmetic. Pinned
//!   in `vertical_stacking_is_flush` (tests
//!   added, not run -- no cargo).
//! * Start-check cheap vetoes first (2026-12-18,
//!   jigsaw lane, no cargo, not phone-verified):
//!   [`StartChecks::pass`] sampled the whole biome
//!   square (up to 65x65 columns) before the Y
//!   bounds, the over-cap terrain radius, and the
//!   one-sample liquid-top check, although the
//!   gate is a conjunction and those three verdicts
//!   need no (or one) sample -- a candidate already
//!   vetoed by any of them paid for the square
//!   anyway (the mansion shape: 9 biome samples
//!   before its liquid veto). The cheap verdicts
//!   now run first; every answer is unchanged,
//!   including an over-cap terrain radius with no
//!   range still not failing on radius alone, and
//!   a passing candidate still samples the full
//!   biome and terrain squares. Pinned in
//!   `start_check_cheap_vetoes_sample_nothing`
//!   (tests added, not run -- no cargo).
//! * Clone/alloc-free hot paths (2026-12-18,
//!   jigsaw lane, no cargo, not phone-verified):
//!   three per-expansion/per-block copies bought
//!   nothing. `assemble_core` cloned the whole
//!   parent [`PlacedPiece`] (template string +
//!   processors vec) for every queue expansion
//!   although only its scalar fields are read;
//!   it now copies those fields into a `Copy`
//!   view. The mate trial order allocated a fresh
//!   `Vec` for every candidate x rotation; one
//!   buffer per connector is cleared and refilled
//!   (same initial order, same shuffle draws).
//!   [`capped_changed_indices`] cloned every
//!   visited item before calling the delegate,
//!   although the delegate only borrows it and
//!   the change test can compare against the item
//!   in place -- a heap clone per visited block
//!   in the capped post-pass. Placement, shuffle
//!   order, RNG stream and every answer are
//!   unchanged. Pinned in
//!   `capped_post_pass_does_not_clone_visited_items`
//!   (tests added, not run -- no cargo).
//! * Assembly-wide heightmap cache (2026-12-18,
//!   jigsaw lane, no cargo, not phone-verified):
//!   the junction height and slope verdict caches
//!   lived per connector, so a second connector
//!   stepping from the same column, or retrying
//!   the same house footprint from a neighbouring
//!   street, re-sampled the heightmap (a noise-
//!   column query on the village path) for a
//!   verdict the assembly already knew. Both
//!   caches now live for the whole assembly --
//!   the heightmap does not change while pieces
//!   are being placed, the same determinism the
//!   per-connector caches already assumed -- so
//!   each junction column and each slope
//!   footprint is sampled once per structure.
//!   Placement, candidate order and RNG stream
//!   are unchanged. Pinned in
//!   `assembly_heightmap_samples_cached_across_connectors`
//!   (tests added, not run -- no cargo).
//! * Capped-walk leaf allocations (2026-12-18,
//!   jigsaw lane, no cargo, not phone-verified):
//!   [`collect_capped`] and the per-stamp
//!   [`capped_paths_for`] simulation cloned the
//!   occurrence path for every processor, leaves
//!   included, although a leaf's path is never
//!   recorded, and the simulation re-allocated its
//!   evolving block name after every leaf whether
//!   the leaf renamed it or not -- two heap
//!   allocations per leaf processor per stamped
//!   block on the capped path. The path is now
//!   built only for processors that can contain a
//!   capped occurrence, and an unchanged name is
//!   not re-allocated. Paths, order, name
//!   evolution and every answer are unchanged.
//!   Pinned in
//!   `capped_walks_skip_leaf_paths_and_unchanged_names`
//!   (tests added, not run -- no cargo).
//! * Capped-walk borrowed name (2026-12-18,
//!   jigsaw lane, no cargo, not phone-verified):
//!   [`capped_paths_for`] still heap-copied the
//!   entry name into a `String` for every stamped
//!   block (and cloned it again inside every
//!   capped delegate, and on every leaf rename),
//!   although the evolving name is always either
//!   the borrowed entry name or a processor's
//!   `&'static` replacement. The simulation now
//!   carries a borrowed `&str` end to end, so the
//!   per-stamp walk allocates only its returned
//!   paths. Paths, order, delegate-name isolation
//!   and every answer are unchanged. Pinned in
//!   `capped_paths_borrowed_name_keeps_delegate_isolation`
//!   (tests added, not run -- no cargo).
//! * Candidate-list allocations (2026-12-18,
//!   jigsaw lane, no cargo, not phone-verified):
//!   building a connector's vanilla candidate
//!   list allocated a pool-name vec, one
//!   weight-expanded vec per pool, and a listed
//!   vec that grew through reallocations copying
//!   both -- three-plus heap allocations per
//!   connector before the first candidate was
//!   tried, and `assemble_core` hashed the
//!   target pool name twice (`contains_key`
//!   then `get`) to find its fallback. The
//!   listed vec is now allocated once at its
//!   exact final size and each pool appends
//!   its guaranteed entries and shuffles its
//!   expanded segment in place (the shuffle
//!   draws depend only on the segment length,
//!   so the permutation, candidate order and
//!   RNG stream are identical), the YUNG pool
//!   stack is built directly in pop order, and
//!   the target pool is looked up once.
//!   Pinned in
//!   `candidates_list_built_in_place_keeps_order`
//!   (tests added, not run -- no cargo).
//! * Zero-limit capped is dead (2026-12-18,
//!   jigsaw lane, no cargo, not phone-verified):
//!   a `Capped { limit: 0 }` delegate changes
//!   nothing ([`apply_capped`] returns at once),
//!   but every existence walk -- ignore/protect/
//!   discard, block-rot, gravity, `has_processor`
//!   -- still treated its leaves as reachable, so
//!   a dead delegate could drop, settle or gate a
//!   block, and [`collect_capped`] /
//!   [`capped_paths_for`] carried the dead
//!   occurrence into the post-pass. The walks now
//!   track the dead region (a nested capped with
//!   a positive limit is live again: it is its
//!   own post-pass, as documented at
//!   [`capped_paths_for`]), and the dead node
//!   itself is neither collected nor recorded as
//!   eligible, while its delegate is still
//!   searched for inner capped nodes. Positive
//!   limits keep the existing any-branch
//!   over-approximation; no production pool
//!   constructs `Capped` yet. Pinned in
//!   `zero_limit_capped_delegate_is_dead`
//!   (tests added, not run -- no cargo).
//! * Leaf-table node budget (2026-12-18, jigsaw
//!   lane, no cargo, not phone-verified): the
//!   [`MAX_PROCESSOR_NODES`] budget spent one node
//!   per list and per processor, but a leaf
//!   processor's table scan spent nothing -- a flat
//!   list of 255 `BlockIgnore` processors with
//!   256 names each paid 65,280 name comparisons
//!   for 257 budget nodes, and a DAG of such
//!   leaves could pay 256 comparisons per budget
//!   node (~2M per stamped block), so the stated
//!   total-work bound did not hold. Leaf table
//!   entries now spend one node each as they are
//!   scanned (`Rule` / `BlockSwap` / `Pick` in the
//!   pipeline, `BlockIgnore` / `ProtectedBlocks` /
//!   `BlockRotSet` name sets in the existence/rot
//!   walks), answering with the same neutral value
//!   past the budget, and the [`capped_paths_for`]
//!   simulation's leaf step shares the walk budget
//!   instead of starting a fresh one per leaf.
//!   Production tables carry a handful of entries,
//!   so in-range answers, traversal order and RNG
//!   order are unchanged. Pinned in
//!   `processor_leaf_table_budget`
//!   (tests added, not run -- no cargo).
//! * Plain-box pre-check (2026-12-18, jigsaw lane,
//!   no cargo, not phone-verified): a candidate mate
//!   whose unexpanded box already fell outside the
//!   container or intersected a placed box still paid
//!   the nine slope heightmap samples and the
//!   expansion-hack `expand_to` connector walk before
//!   `fits` rejected it, although the grown box only
//!   raises that box's top (same min/footprint), so
//!   it could never fit grown either. The plain box
//!   is now fit-checked first and such a mate pays
//!   neither; a fitting mate still samples slope and
//!   computes `expand_to` exactly as before, the
//!   grown check runs only when the hack raised the
//!   top, and `ignore_bounds` skips both checks as
//!   before. Placement and RNG order are unchanged.
//!   Pinned in
//!   `plain_box_precheck_skips_slope_and_expand`
//!   (tests added, not run -- no cargo).
//! * Grown-box verdict from the plain scan
//!   (2026-12-18, jigsaw lane, no cargo, not
//!   phone-verified): a fitting mate whose
//!   expansion hack raised its top then paid a
//!   second full `FreeSpace::fits` scan over
//!   every removed box, although the plain scan
//!   had just walked them all and the grown box
//!   differs only in its top. That scan now also
//!   records the nearest removed-box floor above
//!   the plain top over the candidate footprint
//!   (and the container top), so the grown
//!   verdict is two comparisons: a removed box
//!   can newly intersect the grown box only if
//!   it overlaps the footprint and starts above
//!   the plain top (one starting at or below it
//!   either already intersected the plain box or
//!   ends below its base), and the container can
//!   newly reject it only at its top. Placement,
//!   slope/expand order and RNG stream are
//!   unchanged; `ignore_bounds` still skips both
//!   checks. Pinned in
//!   `grown_box_verdict_from_plain_scan`
//!   (tests added, not run -- no cargo).

use crate::horizon_adapter::horizon_rotation;
use crate::worldgen::PyRandom;
use std::collections::HashMap;

/// Facing of a connector. Horizontal dirs rotate with the piece;
/// vertical dirs are used by stacked pieces (end city towers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    East,
    South,
    West,
    North,
    Up,
    Down,
}

impl Dir {
    /// This direction as Horizon's `geometry::Direction` (the
    /// type Horizon jigsaw connectors carry as front/top).
    /// Mapping the enum is the only Bedrock adaptation; the
    /// arithmetic below is Horizon's own.
    pub fn horizon(self) -> horizon_core::geometry::Direction {
        use horizon_core::geometry::Direction;
        match self {
            Dir::East => Direction::East,
            Dir::South => Direction::South,
            Dir::West => Direction::West,
            Dir::North => Direction::North,
            Dir::Up => Direction::Up,
            Dir::Down => Direction::Down,
        }
    }
    /// Inverse of [`Dir::horizon`].
    pub fn from_horizon(
        dir: horizon_core::geometry::Direction) -> Dir {
        use horizon_core::geometry::Direction;
        match dir {
            Direction::East => Dir::East,
            Direction::South => Dir::South,
            Direction::West => Dir::West,
            Direction::North => Dir::North,
            Direction::Up => Dir::Up,
            Direction::Down => Dir::Down,
        }
    }
    pub fn vec(self) -> (i32, i32, i32) {
        // Direct Horizon call: `Direction::normal`.
        let n = self.horizon().normal();
        (n[0], n[1], n[2])
    }
    pub fn opposite(self) -> Dir {
        // Direct Horizon call: `Direction::opposite`.
        Dir::from_horizon(self.horizon().opposite())
    }
    /// Rotate a horizontal dir by `rot` quarter turns (same sense as
    /// `structures::place_template` rotation). Adapter step 5:
    /// `crate::horizon_adapter::horizon_direction_rotated`
    /// (Horizon `Rotation::rotate_direction` direct; vertical
    /// dirs pass through unchanged there, as here before).
    pub fn rotated(self, rot: i32) -> Dir {
        Dir::from_horizon(
            crate::horizon_adapter::horizon_direction_rotated(
                self.horizon(), rot))
    }
    pub fn is_horizontal(self) -> bool {
        // Direct Horizon call: `Direction::normal` Y component.
        self.horizon().normal()[1] == 0
    }
    pub fn name(self) -> &'static str {
        match self {
            Dir::East => "east",
            Dir::South => "south",
            Dir::West => "west",
            Dir::North => "north",
            Dir::Up => "up",
            Dir::Down => "down",
        }
    }
    pub fn from_name(name: &str) -> Option<Dir> {
        [Dir::East, Dir::South, Dir::West, Dir::North,
         Dir::Up, Dir::Down]
            .into_iter()
            .find(|d| d.name() == name)
    }
}

/// How a piece's Y is chosen when it attaches (vanilla
/// `projection`): rigid keeps the parent Y, terrain_matching
/// projects onto the heightmap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    Rigid,
    TerrainMatching,
}

impl Projection {
    /// This projection as Horizon's identical enum (the type
    /// Horizon pool elements and junctions carry).
    pub fn horizon(self)
        -> horizon_world::worldgen::structure::jigsaw::Projection
    {
        use horizon_world::worldgen::structure::jigsaw::Projection
            as HorizonProjection;
        match self {
            Projection::Rigid => HorizonProjection::Rigid,
            Projection::TerrainMatching =>
                HorizonProjection::TerrainMatching,
        }
    }
    /// Inverse of [`Projection::horizon`].
    pub fn from_horizon(
        projection:
            horizon_world::worldgen::structure::jigsaw::Projection,
    ) -> Projection {
        use horizon_world::worldgen::structure::jigsaw::Projection
            as HorizonProjection;
        match projection {
            HorizonProjection::Rigid => Projection::Rigid,
            HorizonProjection::TerrainMatching =>
                Projection::TerrainMatching,
        }
    }
    /// Vanilla serialized name: adapter step 5,
    /// `crate::horizon_adapter::horizon_projection_name`
    /// (Horizon `Projection::saved_name` direct); Bedrock
    /// adaptation is only mapping this module's enum onto
    /// Horizon's identical one.
    pub fn saved_name(self) -> &'static str {
        crate::horizon_adapter::horizon_projection_name(
            self.horizon())
    }
    /// Inverse of [`Projection::saved_name`]: adapter
    /// step 5, `horizon_projection_from_name` (strict;
    /// unknown/case-mismatched names stay `None`, as the
    /// local scan answered).
    pub fn from_saved_name(name: &str) -> Option<Self> {
        crate::horizon_adapter::horizon_projection_from_name(
            name).map(Projection::from_horizon)
    }
}

/// Joint type of a connector (vanilla `joint`): rollable allows any
/// rotation around the connector axis, aligned keeps orientation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joint {
    Rollable,
    Aligned,
}

impl Joint {
    /// Horizon's `Jigsaw::rollable` flag for this joint type.
    pub fn rollable(self) -> bool {
        self == Joint::Rollable
    }
    /// Inverse of [`Joint::rollable`].
    pub fn from_rollable(rollable: bool) -> Joint {
        if rollable { Joint::Rollable } else { Joint::Aligned }
    }
}

/// One jigsaw connector on a piece, in piece-local coordinates
/// relative to the piece centre (x, z) and base Y.
#[derive(Clone, Debug)]
pub struct Connector {
    pub name: &'static str,
    /// Pool this connector expands into.
    pub target: &'static str,
    pub dir: Dir,
    pub offset: (i32, i32, i32),
    pub joint: Joint,
    /// Block left behind when expansion stops (vanilla final_state).
    pub final_state: &'static str,
    /// Name a mating connector must carry (Horizon
    /// `Jigsaw::target`), when it differs from this
    /// connector's own name (vanilla street -> building
    /// entrance). `None` mates name-to-name.
    pub target_name: Option<&'static str>,
    /// Horizon `placement_priority`: children placed through
    /// this connector expand before lower-priority children
    /// (FIFO within one priority).
    pub placement_priority: i32,
    /// Horizon `selection_priority`: this connector is tried
    /// before lower-priority connectors of the same piece
    /// (shuffled within one priority).
    pub selection_priority: i32,
}

impl Connector {
    pub fn new(name: &'static str, target: &'static str, dir: Dir,
               offset: (i32, i32, i32)) -> Connector {
        Connector { name, target, dir, offset, joint: Joint::Rollable,
                    final_state: "minecraft:air", target_name: None,
                    placement_priority: 0, selection_priority: 0 }
    }
    pub fn with_target_name(mut self,
                            target_name: &'static str) -> Connector {
        self.target_name = Some(target_name);
        self
    }
    pub fn with_priorities(mut self, placement: i32,
                           selection: i32) -> Connector {
        self.placement_priority = placement;
        self.selection_priority = selection;
        self
    }
    /// Name a mating connector must carry.
    pub fn mate_name(&self) -> &'static str {
        self.target_name.unwrap_or(self.name)
    }
    /// This connector as Horizon's `Jigsaw` record at world
    /// position `pos`, facing `dir` (already rotated by the
    /// caller, as in `can_attach`). Horizon's fields: `name` is
    /// the connector's own name, `pool` the pool it expands
    /// into, `target` the name a mating connector must carry
    /// ([`Connector::mate_name`]). `top` follows the vanilla
    /// orientation convention (horizontal front -> up top;
    /// vertical front -> north top, so an aligned vertical
    /// pair still shares a top and mates exactly as the
    /// pre-conversion predicate allowed). Placement and
    /// selection priorities pass through from this
    /// connector (0 unless `with_priorities` set them).
    pub fn horizon_jigsaw(&self, pos: (i32, i32, i32), dir: Dir)
        -> horizon_world::worldgen::structure::jigsaw::Jigsaw<'static>
    {
        self.horizon_jigsaw_rotated(pos, dir, 0)
    }
    /// [`Connector::horizon_jigsaw`] for a piece placed at
    /// rotation `rot`: a vertical front's top (north
    /// unrotated, the vanilla orientation convention) rotates
    /// with the piece, as Horizon's `template_jigsaws`
    /// rotates the saved orientation. Without this an aligned
    /// vertical joint mated at every rotation instead of only
    /// where the tops agree.
    pub fn horizon_jigsaw_rotated(&self, pos: (i32, i32, i32),
                                  dir: Dir, rot: i32)
        -> horizon_world::worldgen::structure::jigsaw::Jigsaw<'static>
    {
        let top = if dir.is_horizontal() { Dir::Up }
                  else { Dir::North.rotated(rot) };
        horizon_world::worldgen::structure::jigsaw::Jigsaw {
            pos: [pos.0, pos.1, pos.2],
            front: dir.horizon(),
            top: top.horizon(),
            rollable: self.joint.rollable(),
            name: Some(self.name.into()),
            pool: self.target.into(),
            target: self.mate_name().into(),
            placement_priority: self.placement_priority,
            selection_priority: self.selection_priority,
        }
    }
    fn rotated_offset(&self, rot: i32) -> (i32, i32, i32) {
        rotate_offset(self.offset, rot)
    }
}

/// Centre-relative offset rotated by a piece rotation:
/// direct Horizon call, `StructureTemplate::transform`
/// about the piece centre (pivot 0, no mirror) -- the
/// same transform Horizon applies to jigsaw positions
/// in `template_jigsaws`, and the one loot/spawner
/// attachment offsets ride so records land on the
/// stamped cell. Adapter step 5: only the
/// `horizon_rotation` argument is the shared adapter
/// import; this 3-D offset transform stays local (not
/// covered by `bedrock_template_local_pos`). Clamp
/// `i32::MIN` first: Horizon's rotation negates x/z
/// with plain `-`, which panics in debug (wraps in
/// release) at that one value; clamped, the result is
/// the saturating negation. Every other offset is
/// untouched.
fn rotate_offset(offset: (i32, i32, i32), rot: i32)
    -> (i32, i32, i32)
{
    let clamp = |v: i32| v.max(-i32::MAX);
    let p = horizon_world::worldgen::structure::StructureTemplate::transform(
        [clamp(offset.0), offset.1, clamp(offset.2)],
        horizon_world::worldgen::structure::Mirror::None,
        horizon_rotation(rot),
        [0; 3],
    );
    (p[0], p[1], p[2])
}

/// Whether a target connector may attach to a source connector.
///
/// Horizon's predicate (`crates/horizon-world/src/worldgen/
/// structure/jigsaw.rs`, `can_attach`, horizon-rust/horizon,
/// LGPL-3.0-or-later) is `pub(super)`, so it cannot be called
/// from here; instead both connectors are converted to
/// Horizon's `Jigsaw` records ([`Connector::horizon_jigsaw`])
/// and Horizon's three checks run on those records verbatim:
/// fronts opposite, rollable-or-tops-equal, and the target's
/// name absent or equal to the source's target name. (Tops are derived
/// from the fronts, so an aligned horizontal pair always
/// shares its top, as in Horizon.)
pub fn can_attach(source: &Connector, target: &Connector,
                  source_dir: Dir, target_dir: Dir) -> bool {
    can_attach_rotated(source, target, source_dir, target_dir, 0, 0)
}

/// [`can_attach`] with each piece's placement rotation, so an
/// aligned vertical joint only mates where the rotated tops
/// agree (Horizon `can_attach` on the rotated jigsaws).
pub fn can_attach_rotated(source: &Connector, target: &Connector,
                          source_dir: Dir, target_dir: Dir,
                          source_rot: i32, target_rot: i32) -> bool {
    // Unrotated pieces take the plain record conversion;
    // rotated ones rotate the vertical top with the piece.
    let source = if source_rot.rem_euclid(4) == 0 {
        source.horizon_jigsaw((0, 0, 0), source_dir)
    } else {
        source.horizon_jigsaw_rotated(
            (0, 0, 0), source_dir, source_rot)
    };
    let target = if target_rot.rem_euclid(4) == 0 {
        target.horizon_jigsaw((0, 0, 0), target_dir)
    } else {
        target.horizon_jigsaw_rotated(
            (0, 0, 0), target_dir, target_rot)
    };
    source.front == target.front.opposite()
        && (source.rollable || source.top == target.top)
        && target.name.as_deref().is_none_or(|n| n == &*source.target)
}

/// Structure processors applied while stamping (vanilla processor
/// lists, reduced to the ones Bedrock structures use).
///
/// Processor semantics adapted from Horizon's
/// `crates/horizon-world/src/worldgen/structure/processor.rs`
/// (horizon-rust/horizon @ 239cc6f, LGPL-3.0-or-later; velors is
/// LGPL-3.0-or-later too, see NOTICE.md): `BlockRot` is Horizon's
/// `Processor::BlockRot` (keep a block when the position roll is
/// <= integrity), `BlackstoneReplace` its `blackstone()` table,
/// `Gravity` its heightmap-relative placement (here: falling
/// blocks settle on the terrain, attachments follow their support
/// in `structures::place_template`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Processor {
    /// Gravity-affected blocks fall to the ground (ruined portal).
    Gravity,
    /// Random mossification chance (trail ruins / ancient city).
    Mossify(f32),
    /// Vanilla `block_age` (Horizon `Processor::BlockAge`,
    /// mossiness): stone/stone-bricks/chiseled and any
    /// stairs age on a 0.5 gate, then mossy with this
    /// probability, else cracked/plain; any slab/wall
    /// mossifies with this probability; obsidian becomes
    /// crying at 0.15 regardless. Name-level in
    /// `process_list_ctx`; the stamper preserves states.
    BlockAge(f32),
    /// Cap Y at sea level, waterlog below (ocean ruins).
    SeaLevelCap,
    /// Vanilla `block_rot`: each block survives with probability
    /// `integrity` (ocean-ruin decay 0.9/0.8/0.7/0.5, ruined
    /// portal mossiness decay). Deterministic position roll in
    /// the stamper; attachments whose template support rots away
    /// are dropped with it, never left floating.
    BlockRot(f32),
    /// Vanilla `blackstone_replace` (nether ruined portals /
    /// bastion variants): cobble/stone family becomes blackstone
    /// family, states preserved by the stamper.
    BlackstoneReplace,
    /// Copper ageing (trial chambers / trail ruins templates):
    /// unwaxed copper advances one oxidation stage with this
    /// probability (copper -> exposed -> weathered ->
    /// oxidized). Waxed copper never ages. Wave-2 lane B.
    CopperOxidize(f32),
    /// Vanilla `nop`.
    Nop,
    /// Vanilla `block_ignore`: template blocks in this set are
    /// not stamped (world block stays). Horizon
    /// `Processor::BlockIgnore`.
    BlockIgnore(&'static [&'static str]),
    /// Vanilla `protected_blocks`: never overwrite a world block
    /// in this set. Horizon `Processor::Protected`.
    ProtectedBlocks(&'static [&'static str]),
    /// Vanilla `jigsaw_replacement`: a jigsaw block becomes its
    /// `final_state`, stamped as a real block (air clears;
    /// only structure_void stamps nothing -- see
    /// [`jigsaw_replacement`]). Horizon
    /// `Processor::JigsawReplacement`.
    JigsawReplacement,
    /// Vanilla `lava_submerged_block`: a non-full block stamped
    /// into world lava becomes lava. Horizon
    /// `Processor::LavaSubmerged`.
    LavaSubmerged,
    /// Vanilla `rule`: first matching rule wins (input block,
    /// optional world/location block, probability roll).
    /// Horizon `Processor::Rule`, harmonised to static tables.
    Rule(&'static [ProcessorRule]),
    /// `lithostitched:block_swap` via Horizon
    /// `Processor::BlockSwap`: name-for-name swap, states kept
    /// by the stamper.
    BlockSwap(&'static [(&'static str, &'static str)]),
    /// `lithostitched:discard_input` via Horizon
    /// `Processor::DiscardInput`: the world's block stays
    /// (stamper drops the template block; see
    /// [`processor_discards`]).
    DiscardInput,
    /// `horizon:flood_air`: template air below sea level
    /// becomes water (see [`flood_air_result`]).
    FloodAir,
    /// Vanilla `block_rot` with a `rottable_blocks` set
    /// (Horizon `Processor::BlockRot { rottable, .. }`): only
    /// listed blocks can rot; everything else always keeps.
    /// Name-level check via [`block_rot_keeps`]; the stamper
    /// drops the block when it returns false.
    BlockRotSet { rottable: &'static [&'static str],
                  integrity: f32 },
    /// Vanilla `gravity` with its `offset` (Horizon
    /// `Processor::Gravity { heightmap, offset }`): the block
    /// lands at heightmap + offset + template-relative Y.
    /// Placement is the stamper's; see [`gravity_offset`].
    GravityOffset(i32),
    /// Vanilla `capped` (Horizon `Processor::Capped`): a
    /// post-pass over the whole piece, NOT a per-block step —
    /// `process_block` passes it through, then the delegate
    /// runs on shuffled block indices until `limit` blocks
    /// have changed. See [`apply_capped`].
    Capped { limit: u32, delegate: &'static [Processor] },
    /// `horizon:pick`: a block named `block` takes the first
    /// pick whose threshold is past the roll, else `default`
    /// (no default = unchanged). `redraw` draws a fresh roll
    /// per pick instead of reusing one.
    Pick { block: &'static str,
           picks: &'static [(f32, &'static str)],
           default: Option<&'static str>, redraw: bool },
    /// `lithostitched:set_block`: every block becomes this
    /// one (state provider reduced to a name).
    SetBlock(&'static str),
    /// `lithostitched:condition` reduced to a name test: the
    /// `then` list runs when the block is named `block`, the
    /// `otherwise` list when it is not.
    Condition { block: &'static str,
                then: &'static [Processor],
                otherwise: &'static [Processor] },
    /// `lithostitched:apply_random`: one weighted processor
    /// list is drawn (by the position roll) and runs.
    ApplyRandom(&'static [(i32, &'static [Processor])]),
    /// `lithostitched:reference`: the referenced lists run
    /// in turn.
    Reference(&'static [&'static [Processor]]),
}

/// Axis of a position predicate (vanilla `axis`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis { X, Y, Z }

impl Axis {
    fn index(self) -> usize {
        match self { Axis::X => 0, Axis::Y => 1, Axis::Z => 2 }
    }
}

/// A chance test fires only on a valid roll against
/// a finite chance: a negative roll previously
/// passed even at chance 0, and an infinite chance
/// (invalid datapack data; Horizon refuses it at
/// decode) passed every roll. Roll exactly 1 at
/// chance 1 still passes (Horizon's `draw <=
/// chance`); finite chances above 1 keep their
/// always-pass meaning for valid rolls.
fn chance_passes(roll: f32, chance: f32) -> bool {
    (0.0..=1.0).contains(&roll)
        && chance.is_finite() && roll <= chance
}

/// Vanilla rule `position_predicate` (Horizon `PosRule`):
/// tested after the input and location predicates, first
/// matching rule wins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PosPredicate {
    /// `always_true` (also the missing-predicate default).
    Always,
    /// `linear_pos` (`axis: None`, Manhattan distance from
    /// the reference) / `axis_aligned_linear_pos`: chance
    /// lerps min->max over distance min_dist..max_dist.
    Linear { min_chance: f32, max_chance: f32,
             min_dist: i32, max_dist: i32, axis: Option<Axis> },
    /// `horizon:piece_origin_axis_aligned_linear_pos`: like
    /// Linear but the distance is the block's
    /// template-relative coordinate on `axis`.
    PieceOrigin { min_chance: f32, max_chance: f32,
                  min_dist: i32, max_dist: i32, axis: Axis },
    /// `horizon:y_value`: world Y inside the range.
    YValue { min: i32, max: i32 },
}

impl PosPredicate {
    /// Horizon's `clamped_chance`: clamped lerp of the chance
    /// over distance. A degenerate range is a step at
    /// `min_dist` (Horizon refuses it at decode).
    pub fn chance(min_chance: f32, max_chance: f32,
                  min_dist: i32, max_dist: i32, dist: i32) -> f32 {
        if max_dist <= min_dist {
            return if dist < min_dist { min_chance }
                   else { max_chance };
        }
        let t = (i64::from(dist) - i64::from(min_dist)) as f32
            / (i64::from(max_dist) - i64::from(min_dist)) as f32;
        if t < 0.0 { min_chance }
        else if t > 1.0 { max_chance }
        else { min_chance + t * (max_chance - min_chance) }
    }
    /// Test against a block at `world`, template-relative
    /// `relative`, in a piece referenced at `reference`;
    /// `roll` in [0,1) stands in for Horizon's float draw
    /// (theirs keeps when `draw <= chance`).
    pub fn test(&self, relative: (i32, i32, i32),
                world: (i32, i32, i32),
                reference: (i32, i32, i32), roll: f32) -> bool {
        let rel = [relative.0, relative.1, relative.2];
        let w = [world.0, world.1, world.2];
        let r = [reference.0, reference.1, reference.2];
        match *self {
            PosPredicate::Always => true,
            PosPredicate::Linear { min_chance, max_chance,
                                   min_dist, max_dist, axis } => {
                // Saturating: extreme world/reference pairs
                // must clamp to "far", not wrap to "near"
                // (or panic on `i32::MIN.abs()` in debug).
                let dist = match axis {
                    None => (0..3).fold(0i32, |acc, i| {
                        acc.saturating_add(
                            w[i].saturating_sub(r[i])
                                .saturating_abs())
                    }),
                    Some(a) => w[a.index()]
                        .saturating_sub(r[a.index()])
                        .saturating_abs(),
                };
                chance_passes(roll, Self::chance(
                    min_chance, max_chance,
                    min_dist, max_dist, dist))
            }
            PosPredicate::PieceOrigin { min_chance, max_chance,
                                        min_dist, max_dist,
                                        axis } => {
                chance_passes(roll, Self::chance(
                    min_chance, max_chance, min_dist, max_dist,
                    rel[axis.index()].saturating_abs()))
            }
            PosPredicate::YValue { min, max } =>
                (min..=max).contains(&world.1),
        }
    }
}

/// One vanilla rule-processor rule (see [`Processor::Rule`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProcessorRule {
    /// Template block name (`minecraft:` prefix optional).
    pub input: &'static str,
    /// Required world block at the cell, if any.
    pub location: Option<&'static str>,
    pub output: &'static str,
    /// Match probability against the position roll in [0,1).
    pub probability: f32,
    /// Position predicate, tested last (Horizon `PosRule`).
    pub pos: PosPredicate,
}

impl ProcessorRule {
    pub const fn new(input: &'static str, output: &'static str)
        -> ProcessorRule
    {
        ProcessorRule { input, location: None, output,
                        probability: 1.0,
                        pos: PosPredicate::Always }
    }
    pub const fn with_pos(mut self, pos: PosPredicate)
        -> ProcessorRule
    {
        self.pos = pos;
        self
    }
}

/// Context a processor pipeline runs in (Horizon
/// `process_block`'s position/reference/relative plus the
/// world block at the cell).
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessorContext<'a> {
    pub location: Option<&'a str>,
    pub world: (i32, i32, i32),
    pub reference: (i32, i32, i32),
    pub relative: (i32, i32, i32),
}

/// One loot container a pool element carries, declared
/// centre-relative and unrotated (the same convention
/// as [`Connector::offset`]): assembly rotates it with
/// the piece and emits an [`AssemblyLootRecord`] at
/// world position. Field names mirror
/// `structures::LootRecord` so the record owner can
/// consume the output without a translation table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LootAttachment {
    pub offset: (i32, i32, i32),
    /// Bedrock block name at the cell, e.g.
    /// `minecraft:chest` / `minecraft:barrel`.
    pub block: &'static str,
    /// Vanilla loot-table id, e.g.
    /// `minecraft:chests/village/village_armorer`.
    pub loot_table: &'static str,
    pub loot_seed: i64,
}

/// One mob spawner a pool element carries, declared
/// centre-relative and unrotated (see
/// [`LootAttachment`]). Field names/defaults mirror
/// `structures::SpawnerRecord::vanilla`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpawnerAttachment {
    pub offset: (i32, i32, i32),
    pub mob: &'static str,
    pub spawn_count: i32,
    pub spawn_range: i32,
    pub min_spawn_delay: i32,
    pub max_spawn_delay: i32,
    pub required_player_range: i32,
    pub max_nearby_entities: i32,
}

impl SpawnerAttachment {
    /// Vanilla spawner tuning (4 / 4 / 200..800 / 16 / 6),
    /// as `structures::SpawnerRecord::vanilla`.
    pub fn vanilla(offset: (i32, i32, i32),
                   mob: &'static str) -> SpawnerAttachment {
        SpawnerAttachment {
            offset, mob, spawn_count: 4, spawn_range: 4,
            min_spawn_delay: 200, max_spawn_delay: 800,
            required_player_range: 16,
            max_nearby_entities: 6,
        }
    }
}

/// One weighted element of a template pool.
#[derive(Clone, Debug)]
pub struct PoolElement {
    pub template: String,
    pub weight: i32,
    pub projection: Projection,
    pub connectors: Vec<Connector>,
    pub processors: Vec<Processor>,
    /// Loot containers this element carries; emitted as
    /// world records by [`assemble_output`] (first
    /// [`MAX_ELEMENT_ATTACHMENTS`] per piece). Empty
    /// for pools whose loot the stamper scans from
    /// template blocks.
    pub loot: Vec<LootAttachment>,
    /// Mob spawners this element carries (see `loot`).
    pub spawners: Vec<SpawnerAttachment>,
    /// Terrain-matching pieces only: reject placement when the
    /// terrain height range across the footprint exceeds this
    /// (rigid houses on a cliff edge end up floating/buried even
    /// with a foundation pad; gravity-projected streets leave it
    /// None because each column follows the terrain).
    pub max_slope: Option<i32>,
    /// Horizon `ground_level_delta` (1 unless a Formations
    /// `ground_level` overrides): carried into junction
    /// ground heights for the beardifier.
    pub ground_level_delta: i32,
    /// Lithostitched `guaranteed` element (Horizon
    /// `Pool::guaranteed`): tried first in its pool, in file
    /// order, once, before the shuffled weight-expanded list.
    pub guaranteed: bool,
    /// Lithostitched `limited`/`guaranteed` count limit
    /// (Horizon `Limit`): at most `max` pieces counted under
    /// `key` per assembly, only below a parent at depth
    /// >= `min_depth`. The start piece is not counted.
    pub limit: Option<ElementLimit>,
    /// YUNG `ignore_bounds`: placed without the free-space
    /// (container + collision) test. Horizon only honours it
    /// under [`Draws::Yung`]; vanilla draws ignore it.
    pub ignore_bounds: bool,
    /// YUNG `is_priority` (Horizon `Rules::priority`): under
    /// [`Draws::Yung`] tried before the pool's other entries,
    /// in shuffled order, without a weighted draw.
    pub yung_priority: bool,
    /// YUNG `name` + `max_count` (Horizon `Rules::limit`):
    /// at most this many pieces counted under the name per
    /// assembly (start not counted), YUNG draws only.
    pub yung_limit: Option<(&'static str, i32)>,
    /// YUNG `min_required_depth`: least parent depth (start
    /// is 0), YUNG draws only.
    pub min_required_depth: i32,
}

/// Count/depth limit on a pool element (see
/// [`PoolElement::limit`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ElementLimit {
    pub key: &'static str,
    pub max: i32,
    pub min_depth: i32,
}

impl PoolElement {
    pub fn new(template: String, weight: i32,
               projection: Projection) -> PoolElement {
        PoolElement { template, weight, projection,
                      connectors: Vec::new(), processors: Vec::new(),
                      loot: Vec::new(), spawners: Vec::new(),
                      max_slope: None, ground_level_delta: 1,
                      guaranteed: false, limit: None,
                      ignore_bounds: false, yung_priority: false,
                      yung_limit: None, min_required_depth: 0 }
    }
    pub fn with_connectors(mut self,
                           connectors: Vec<Connector>) -> PoolElement {
        self.connectors = connectors;
        self
    }
    pub fn with_loot(mut self,
                     loot: Vec<LootAttachment>) -> PoolElement {
        self.loot = loot;
        self
    }
    pub fn with_spawners(
        mut self, spawners: Vec<SpawnerAttachment>)
        -> PoolElement
    {
        self.spawners = spawners;
        self
    }
    pub fn with_max_slope(mut self, max_slope: i32) -> PoolElement {
        self.max_slope = Some(max_slope);
        self
    }
    pub fn with_ground_level_delta(mut self,
                                   delta: i32) -> PoolElement {
        self.ground_level_delta = delta;
        self
    }
    pub fn with_guaranteed(mut self) -> PoolElement {
        self.guaranteed = true;
        self
    }
    pub fn with_limit(mut self, key: &'static str, max: i32,
                      min_depth: i32) -> PoolElement {
        self.limit = Some(ElementLimit { key, max, min_depth });
        self
    }
    pub fn with_ignore_bounds(mut self) -> PoolElement {
        self.ignore_bounds = true;
        self
    }
    pub fn with_yung_priority(mut self) -> PoolElement {
        self.yung_priority = true;
        self
    }
    pub fn with_yung_limit(mut self, name: &'static str,
                           max_count: i32) -> PoolElement {
        self.yung_limit = Some((name, max_count));
        self
    }
    pub fn with_min_required_depth(mut self,
                                   depth: i32) -> PoolElement {
        self.min_required_depth = depth;
        self
    }
    /// Horizon `PoolElement::Empty`: drawing it ends the
    /// connector's expansion (no fallback either).
    pub fn is_empty(&self) -> bool {
        matches!(self.template.as_str(),
                 "" | "empty" | "minecraft:empty")
    }
}

/// Position of the entry a bounded `draw` in `0..total`
/// selects from non-negative `weight`s, delegating the
/// choice to vendored Horizon `WeightedList::sample`
/// through `live48::weighted::pick_index_with` (cumulative
/// `end <= draw` skips, so a draw exactly on a boundary
/// selects the next entry and zero weights never win --
/// identical to the local subtract-walk this replaced).
/// The caller keeps its own RNG stream and draw count.
/// Oversized inputs (>8192 entries or total > `i32::MAX`)
/// take the vendored wide choice, no local walk. Wave 5:
/// `draw` is `i64` end to end, so an oversized total no
/// longer wraps through an `as i32` cast before reaching
/// the fallback; out-of-range draws select nothing
/// instead of the first/last entry.
fn weighted_position(len: usize,
                     weight: impl Fn(usize) -> i32,
                     draw: i64, total: i64) -> Option<usize> {
    if total <= 0 || draw < 0 || draw >= total {
        return None;
    }
    crate::live48::weighted::pick_index_wide_with(
        len, |i| weight(i).max(0), draw)
}

/// Bounded draw in `0..total` for [`weighted_position`].
/// While `total <= i32::MAX` this is exactly the old
/// `rng.randint(0, total - 1)` (same stream, same draw
/// count); above it, `PyRandom::randbelow` draws the
/// full `i64` range instead of wrapping the bound.
fn weighted_draw(rng: &mut PyRandom, total: i64) -> i64 {
    if total <= 0 {
        // No valid draw exists; `randint(0, -1)` would
        // reach `randbelow(0)` and loop forever.
        // Callers guard `total <= 0` today -- this
        // keeps the draw itself safe, RNG untouched,
        // and `weighted_position` still selects none.
        return 0;
    }
    if total <= i64::from(i32::MAX) {
        i64::from(rng.randint(0, (total - 1) as i32))
    } else {
        rng.randbelow(total as u64) as i64
    }
}

/// Saturating weighted total: a pool/alias of near-
/// `i32::MAX` weights must not overflow `i64` (panic in
/// debug, wrap to a negative total in release).
fn weighted_total(weights: impl Iterator<Item = i32>) -> i64 {
    weights.fold(0i64, |acc, w| {
        acc.saturating_add(i64::from(w.max(0)))
    })
}

/// A template pool with an optional fallback (terminator) pool used
/// when the depth limit is reached, exactly like vanilla.
#[derive(Clone, Debug)]
pub struct TemplatePool {
    pub name: &'static str,
    pub elements: Vec<PoolElement>,
    pub fallback: Option<&'static str>,
}

impl TemplatePool {
    /// The elements assembly considers: the first
    /// [`MAX_POOL_ELEMENTS`] in declaration order.
    /// In range this is the whole list, exactly as
    /// before; past the cap the extra elements are
    /// not drawn, walked, or weighed, as if the pool
    /// had declared only the first cap-many.
    fn capped_elements(&self) -> &[PoolElement] {
        &self.elements[..self.elements.len()
            .min(MAX_POOL_ELEMENTS)]
    }
    pub fn total_weight(&self) -> i32 {
        // Saturating: many heavy elements must not wrap
        // the total negative (callers test `<= 0`).
        // Capped like the draws, so the total only
        // weighs elements a draw can actually pick.
        self.capped_elements().iter().fold(0i32, |acc, e| {
            acc.saturating_add(e.weight.max(0))
        })
    }
    /// Element indices in vanilla trial order: Horizon's
    /// `Pool::shuffled` over the weight-expanded template list
    /// (`templates` repeats each element by its weight, then
    /// the whole list shuffles), so a heavy element that fails
    /// once is retried from its other copies before the
    /// fallback pool, exactly as vanilla. Weights are clamped
    /// to vanilla's codec range 1..=150 so a stray huge weight
    /// cannot expand into a huge list (Horizon drops such
    /// entries at decode; synthesized pools keep the element).
    #[cfg(all(test, feature = "core-tests"))]
    fn trial_order(&self, rng: &mut PyRandom) -> Vec<usize> {
        // Horizon `Candidates::new`: guaranteed entries first
        // in file order, then the shuffled weight-expanded
        // list with guaranteed entries filtered out.
        // Speed: this runs per connector, and the old
        // collect-then-extend grew the order vec through
        // repeated reallocations (guaranteed list first,
        // then up to 150 copies per element appended).
        // Drawing the expanded list first (the guaranteed
        // scan draws no RNG, so the shuffle stream and
        // the final order are unchanged) lets the order
        // vec be allocated once at its exact final size.
        let expanded = self.shuffled_expanded(rng);
        let guaranteed = self.capped_elements().iter()
            .filter(|e| e.guaranteed).count();
        let mut order = Vec::with_capacity(
            guaranteed + expanded.len());
        order.extend(self.capped_elements().iter()
            .enumerate()
            .filter(|(_, e)| e.guaranteed)
            .map(|(i, _)| i));
        order.extend(expanded);
        order
    }
    /// Horizon `Pool::shuffled`: the weight-expanded entry
    /// list shuffled whole (guaranteed entries filtered out,
    /// as `Candidates::new` does).
    #[cfg(all(test, feature = "core-tests"))]
    fn shuffled_expanded(&self, rng: &mut PyRandom) -> Vec<usize> {
        // Speed: exact capacity up front (the capped pool
        // bounds this to 512 * 150 entries) and one
        // `resize` fill per element instead of a
        // capacity-checked `push` per copy; the expanded
        // list, shuffle draws and result are unchanged.
        let elements = self.capped_elements();
        let expanded_len: usize = elements.iter()
            .filter(|e| !e.guaranteed)
            .map(|e| e.weight.clamp(0, 150) as usize)
            .sum();
        let mut drawn = Vec::with_capacity(expanded_len);
        for (i, elem) in elements.iter().enumerate() {
            if elem.guaranteed {
                continue;
            }
            let copies = elem.weight.clamp(0, 150) as usize;
            let start = drawn.len();
            drawn.resize(start + copies, i);
        }
        rng.shuffle(&mut drawn);
        drawn
    }
    /// Entries [`TemplatePool::append_trial_order`]
    /// appends: guaranteed entries once, plus the
    /// weight-expanded copies of the rest.
    fn trial_len(&self) -> usize {
        self.capped_elements().iter().map(|e| {
            if e.guaranteed { 1 }
            else { e.weight.clamp(0, 150) as usize }
        }).sum()
    }
    /// Append this pool's trial order to a
    /// candidate list, in place: guaranteed
    /// entries first in file order, then the
    /// weight-expanded copies shuffled as one
    /// segment of `out`. Building the expanded
    /// list in a scratch vec and extending `out`
    /// from it cost one allocation and one full
    /// copy of the expanded list per pool per
    /// connector; the shuffle draws depend only
    /// on the segment length, so shuffling the
    /// segment where it lands produces the
    /// identical permutation and RNG stream.
    fn append_trial_order<'a>(
        &'a self, rng: &mut PyRandom,
        out: &mut Vec<(&'a TemplatePool, usize)>)
    {
        out.reserve(self.trial_len());
        let elements = self.capped_elements();
        out.extend(elements.iter().enumerate()
            .filter(|(_, e)| e.guaranteed)
            .map(|(i, _)| (self, i)));
        let start = out.len();
        for (i, elem) in elements.iter().enumerate() {
            if elem.guaranteed {
                continue;
            }
            let copies = elem.weight.clamp(0, 150) as usize;
            let at = out.len();
            out.resize(at + copies, (self, i));
        }
        rng.shuffle(&mut out[start..]);
    }
    /// Horizon `Pool::weighted`: one weighted pick from
    /// `order` (entry indices), by position in `order`.
    /// The choice itself is vendored Horizon
    /// `WeightedList::sample` via `live48::weighted`
    /// (see [`weighted_position`]); the draw stays this
    /// caller's `PyRandom::randint`, exactly one per pick.
    /// `total` is the clamped weight sum of `order`,
    /// maintained by the caller ([`Drawing::others_total`]):
    /// recomputing it here scanned every remaining entry
    /// on every pick, so draining a pool paid that walk
    /// once per entry on top of the choice walk itself.
    fn weighted_pick(&self, order: &[usize], total: i64,
                     rng: &mut PyRandom) -> Option<usize> {
        if total <= 0 {
            return None;
        }
        let draw = weighted_draw(rng, total);
        weighted_position(
            order.len(),
            |pos| self.elements[order[pos]].weight.clamp(0, 150),
            draw, total)
    }
}

/// How pool elements are drawn for a connector (Horizon
/// `Draws`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draws {
    /// Vanilla `JigsawPlacement`'s: target pool's
    /// weight-expanded entries, then the fallback's, each
    /// shuffled up front; guaranteed entries first in file
    /// order when their pool is reached.
    Vanilla,
    /// YUNG's API's `yung_jigsaw`: pools drawn by weight
    /// from their file entries, without replacement,
    /// priority entries first, fallback only once the target
    /// pool is spent; `max_count`/`min_required_depth` and
    /// `ignore_bounds` apply.
    Yung,
}

/// One element a connector tries (Horizon `Pick`).
struct Pick<'a> {
    /// The pool `entry` indexes, resolved once when the
    /// candidate list/drawing was built. The pools map
    /// cannot change during one assembly, so carrying
    /// the reference removes two name hashes (SipHash
    /// over the pool name) from every candidate tried:
    /// `Candidates::next` gating the entry and
    /// `assemble_core` reading it.
    pool_ref: &'a TemplatePool,
    entry: usize,
    /// Counted under these keys when placed: the YUNG
    /// `max_count` name and the Lithostitched limit's
    /// key. An element can carry both limits, and
    /// both gates read `counts`, so both keys must
    /// rise on placement (a key named twice counts
    /// once -- see `assemble_core`).
    names: [Option<&'static str>; 2],
    ignore_bounds: bool,
}

/// A YUNG pool being drawn (Horizon `Drawing`): entries not
/// tried yet.
struct Drawing<'a> {
    pool_ref: &'a TemplatePool,
    priority: std::collections::VecDeque<usize>,
    others: Vec<usize>,
    /// Clamped weight sum of `others`, computed once
    /// when the drawing is built and decremented by
    /// each entry removed from it (placed or gated
    /// out alike -- removal is what spends it), so
    /// [`TemplatePool::weighted_pick`] never rescans
    /// the remaining entries for their total. The
    /// value at every pick is exactly the sum the
    /// old per-pick recomputation produced, so the
    /// draw bound, RNG stream and pick order are
    /// unchanged.
    others_total: i64,
}

/// The elements a connector tries, in order (Horizon
/// `Candidates`). Vanilla lists both pools up front (so the
/// fallback shuffle happens before any target trial, as in
/// Horizon); YUNG draws lazily, one weighted pick at a time,
/// interleaved with the caller's rotation shuffles.
enum Candidates<'a> {
    Listed(std::vec::IntoIter<(&'a TemplatePool, usize)>),
    Weighted { pools: Vec<&'static str>,
               current: Option<Drawing<'a>> },
}

impl<'a> Candidates<'a> {
    fn new(draws: Draws,
           pools: &'a HashMap<&'static str, TemplatePool>,
           target: &'static str,
           fallback: Option<&'static str>,
           below_max_depth: bool,
           rng: &mut PyRandom) -> Candidates<'a> {
        // Horizon: below the depth limit target then
        // fallback (even when both name the same pool, the
        // list repeats); at the limit, fallback only. A
        // missing fallback is vanilla's `minecraft:empty`
        // pool: present but with no entries.
        match draws {
            Draws::Vanilla => {
                // Resolve both pools first (no RNG),
                // so the listed vec is allocated
                // once at its exact final size and
                // each pool appends in place; the
                // target shuffle still draws before
                // the fallback shuffle, as before.
                let target_pool = if below_max_depth {
                    pools.get(target)
                } else {
                    None
                };
                let fallback_pool = fallback
                    .and_then(|name| pools.get(name));
                let mut listed = Vec::with_capacity(
                    target_pool.map_or(0, |p| p.trial_len())
                        + fallback_pool
                            .map_or(0, |p| p.trial_len()));
                if let Some(pool) = target_pool {
                    pool.append_trial_order(rng, &mut listed);
                }
                if let Some(pool) = fallback_pool {
                    pool.append_trial_order(rng, &mut listed);
                }
                Candidates::Listed(listed.into_iter())
            }
            Draws::Yung => Candidates::Weighted {
                // Pool stack in pop order (target
                // first, then fallback; fallback
                // only at the depth limit), built
                // directly instead of collecting
                // the names and reversing them.
                pools: {
                    let mut stack: Vec<&'static str> =
                        fallback.into_iter().collect();
                    if below_max_depth {
                        stack.push(target);
                    }
                    stack
                },
                current: None,
            },
        }
    }
    /// Next element to try below a parent at `depth`, or
    /// None when every pool is spent. Limit/max-count/depth
    /// gates skip entries here (Horizon `Candidates::next`);
    /// drawing the empty element is the caller's stop.
    fn next(&mut self,
            pools: &'a HashMap<&'static str, TemplatePool>,
            counts: &HashMap<&'static str, i32>,
            depth: i32,
            rng: &mut PyRandom) -> Option<Pick<'a>> {
        match self {
            Candidates::Listed(entries) => {
                entries.find_map(|(pool, entry)| {
                    let elem = &pool.elements[entry];
                    let limit = elem.limit;
                    limit.is_none_or(|l| {
                        depth >= l.min_depth
                            && counts.get(l.key).copied()
                                .unwrap_or(0) < l.max
                    }).then(|| Pick {
                        pool_ref: pool, entry,
                        names: [limit.map(|l| l.key), None],
                        // Horizon: vanilla draws never ignore
                        // bounds.
                        ignore_bounds: false,
                    })
                })
            }
            Candidates::Weighted { pools: names, current } => {
                loop {
                    let drawing = match current {
                        Some(d) if !d.priority.is_empty()
                            || !d.others.is_empty() => d,
                        _ => {
                            let name = names.pop()?;
                            let Some(pool) = pools.get(name)
                            else { continue };
                            let mut order: Vec<usize> =
                                (0..pool.capped_elements()
                                    .len()).collect();
                            rng.shuffle(&mut order);
                            let (priority, others): (Vec<_>, _) =
                                order.into_iter().partition(|&i| {
                                    pool.elements[i].yung_priority
                                });
                            let others_total = weighted_total(
                                others.iter().map(|&i| {
                                    pool.elements[i].weight
                                        .clamp(0, 150)
                                }));
                            *current = Some(Drawing {
                                pool_ref: pool,
                                priority: priority.into(),
                                others,
                                others_total,
                            });
                            continue;
                        }
                    };
                    let pool = drawing.pool_ref;
                    let entry = match drawing.priority.pop_front() {
                        Some(entry) => entry,
                        None => {
                            let Some(at) = pool.weighted_pick(
                                &drawing.others,
                                drawing.others_total, rng)
                            else {
                                drawing.others.clear();
                                drawing.others_total = 0;
                                continue;
                            };
                            let entry =
                                drawing.others.remove(at);
                            drawing.others_total -= i64::from(
                                pool.elements[entry].weight
                                    .clamp(0, 150));
                            entry
                        }
                    };
                    let elem = &pool.elements[entry];
                    // Horizon order: `max_count`, then depth,
                    // then the Lithostitched limit. (An empty
                    // element at its cap is skipped here; one
                    // that passes ends the connector in the
                    // caller.)
                    if let Some((name, max)) = elem.yung_limit {
                        if counts.get(name).copied().unwrap_or(0)
                            >= max
                        {
                            continue;
                        }
                    }
                    if depth < elem.min_required_depth {
                        continue;
                    }
                    if let Some(limit) = elem.limit {
                        if depth < limit.min_depth
                            || counts.get(limit.key).copied()
                                .unwrap_or(0) >= limit.max
                        {
                            continue;
                        }
                    }
                    return Some(Pick {
                        pool_ref: pool, entry,
                        names: [elem.yung_limit.map(|(n, _)| n),
                                elem.limit.map(|l| l.key)],
                        ignore_bounds: elem.ignore_bounds,
                    });
                }
            }
        }
    }
}

/// Free space for children (Horizon `Free`): an inclusive
/// container box minus placed boxes. A connector stepping
/// inside its parent piece draws into a nested free space
/// whose container is the parent box, so interior children
/// collide only with siblings placed there; every other
/// connector draws into the inherited free space.
struct FreeSpace {
    // Stored already ordered, as Horizon's box: every
    // read used to reconvert (re-order every axis of)
    // the container and each removed box -- `fits`
    // runs per candidate / rotation / mate over a
    // list that grows with the assembly, so the same
    // boxes paid that conversion on every call.
    // `new`/`remove` store exactly the ordered form
    // those reads computed, so every `fits` decision
    // is unchanged, inverted field writes included.
    container: horizon_core::bounding_box::BoundingBox,
    removed: Vec<horizon_core::bounding_box::BoundingBox>,
}

impl FreeSpace {
    fn new(container: BoundingBox3,
           removed: Vec<BoundingBox3>) -> FreeSpace {
        FreeSpace {
            container: container.horizon(),
            removed: removed.iter()
                .map(|b| b.horizon()).collect(),
        }
    }
    /// Horizon `Free::fits`: wholly inside the container and
    /// intersecting no placed box.
    fn fits(&self, b: &BoundingBox3) -> bool {
        // Only the candidate converts now (once);
        // container/removed are stored ordered (see
        // the struct). The predicates are the same
        // Horizon `contains`/`intersects` as before,
        // on the same ordered boxes.
        let b = b.horizon();
        self.container.contains(&b)
            && !self.removed.iter()
                .any(|r| r.intersects(&b))
    }
    /// [`FreeSpace::fits`] for a plain (unexpanded)
    /// candidate, also returning what the verdict
    /// for the same box with only its top raised
    /// (the expansion-hack grown box) will need:
    /// `(blocker, container_top)`, where `blocker`
    /// is the lowest floor of a removed box that
    /// overlaps the candidate footprint and starts
    /// above the plain top. `None` is the plain
    /// box not fitting, exactly as `fits` answers.
    /// A grown top `t` then fits iff
    /// `t <= container_top` and `t` stays below
    /// `blocker` (when there is one): the grown
    /// box shares the plain box's min and
    /// footprint, so the container can newly
    /// reject it only at the top, and a removed
    /// box can newly intersect it only by
    /// overlapping the footprint with a floor in
    /// `(plain_top, t]` -- one with a floor at or
    /// below the plain top either already
    /// intersected the plain box (rejected above)
    /// or ends below its base, under the grown
    /// box too. Recording that floor in the plain
    /// scan removes the second full scan over
    /// every removed box the grown check used to
    /// pay per fitting mate whose hack raised
    /// its top; a plain rejection still exits on
    /// the first intersecting box.
    fn fits_with_blocker(&self, b: &BoundingBox3)
        -> Option<(Option<i32>, i32)>
    {
        let b = b.horizon();
        if !self.container.contains(&b) {
            return None;
        }
        let mut blocker: Option<i32> = None;
        for r in &self.removed {
            if r.intersects(&b) {
                return None;
            }
            if r.min[1] > b.max[1]
                && r.min[0] <= b.max[0]
                && r.max[0] >= b.min[0]
                && r.min[2] <= b.max[2]
                && r.max[2] >= b.min[2]
            {
                blocker = Some(blocker.map_or(
                    r.min[1], |floor| floor.min(r.min[1])));
            }
        }
        Some((blocker, self.container.max[1]))
    }
    /// Remove a placed box from the free space. Union-
    /// preserving pruning (QA R9): a box already covered by
    /// a removed box adds nothing, and removed boxes the new
    /// box covers are dropped, so `fits` decisions are
    /// identical while the list cannot fragment/grow with
    /// redundant boxes on dense village assemblies.
    /// One pass, not two: this runs per placed piece over
    /// a list that grows with the assembly, and the old
    /// covered-scan plus prune-scan walked it twice. A
    /// covering box is always kept (it is the witness
    /// that `b` need not be pushed -- dropping it when
    /// `b` equals it would shrink the removed union);
    /// boxes `b` covers are dropped even when `b` itself
    /// is covered, as the covering box covers them too.
    fn remove(&mut self, b: BoundingBox3) {
        // Order the new box once and store that form;
        // the removed boxes are already stored ordered
        // (see the struct), so no box reconverts here.
        let b_horizon = b.horizon();
        let mut covered = false;
        self.removed.retain(|r| {
            let covers = r.contains(&b_horizon);
            covered |= covers;
            covers || !b_horizon.contains(r)
        });
        if !covered {
            self.removed.push(b_horizon);
        }
    }
}

type SharedFree = std::rc::Rc<std::cell::RefCell<FreeSpace>>;

/// Vanilla codec maxima for [`AssemblyConfig::size`]
/// (`Codec.intRange(0, 20)`) and
/// [`AssemblyConfig::max_distance`] (horizontal
/// `Codec.intRange(1, 128)`; Horizon `jigsaw_in_range`
/// in start.rs). `assemble_core` clamps the effective
/// values to these, so a stray huge caller value cannot
/// expand depth/container without bound; production
/// passes size 2-7, distance 48-80.
const MAX_ASSEMBLY_SIZE: i32 = 20;
const MAX_ASSEMBLY_DISTANCE: i32 = 128;

/// Local ceiling for [`AssemblyConfig::max_pieces`]
/// (no vanilla codec field -- vanilla bounds piece
/// count by pool shape alone): `assemble_core` clamps
/// the effective value to this, so a stray
/// `usize::MAX` cannot grow the placed list, queue
/// and free-space scans without bound under a
/// branching pool. 8x the default 64; production
/// passes 12-48.
const MAX_ASSEMBLY_PIECES: usize = 512;

/// Local ceiling for the connectors of one piece
/// that assembly considers (no vanilla codec field
/// -- a template's jigsaw blocks bound it there):
/// only the first this many, in declaration order,
/// are cloned into the expansion queue, tried as
/// candidate mates, or walked by the expansion
/// hack. The piece-count cap does not bound this
/// fan-out: every parent connector builds a fresh
/// candidate list and tries it over four rotations
/// and every mate, so one huge connector list
/// multiplies assembly work without placing extra
/// pieces. 32x the densest production piece (8
/// connectors; the rest use 4).
const MAX_ASSEMBLY_CONNECTORS: usize = 256;

/// Local ceiling for the elements of one pool that
/// assembly considers (no vanilla codec field -- a
/// pool file's entry list bounds it there): only
/// the first this many, in declaration order, are
/// drawn (vanilla trial order and YUNG alike),
/// walked by the expansion hack, or weighed by
/// `total_weight`. The connector cap does not bound
/// this: every parent connector weight-expands (up
/// to 150 copies an element) and shuffles the
/// target + fallback pools, so one huge synthesized
/// pool multiplies candidate-list cost per
/// connector without placing extra pieces. Far
/// above every production pool (template-prefix
/// lists and 1-4 explicit elements).
const MAX_POOL_ELEMENTS: usize = 512;

/// Local ceiling for the loot (and, separately,
/// spawner) attachments of one element that
/// assembly emits per placed piece (no vanilla
/// codec field -- a template's block entities
/// bound it there): only the first this many of
/// each kind, in declaration order, become
/// records. The piece-count cap does not bound
/// this: every placement of the element clones
/// its whole attachment list into the output
/// (template string included), so one huge
/// synthesized list multiplies record memory by
/// the placement count. Far above any template
/// piece's chest/spawner count; no production
/// pool declares attachments yet.
const MAX_ELEMENT_ATTACHMENTS: usize = 256;

/// Local ceiling for the processors of one element
/// that assembly clones onto a placed piece (no
/// vanilla codec field -- a processor-list file
/// bounds it there): only the first this many, in
/// declaration order, are carried, start piece
/// included. The piece-count cap does not bound
/// this: every placement clones the element's
/// whole list into the output and the stamper
/// walks it per stamped block, and the nesting
/// depth cap bounds depth, not breadth, so one
/// huge synthesized list multiplies record memory
/// and per-block work by the placement count.
/// Far above any production list (one or two
/// processors).
const MAX_ELEMENT_PROCESSORS: usize = 256;

/// The processors of one element a placed piece
/// carries: the first [`MAX_ELEMENT_PROCESSORS`]
/// in declaration order, cloned for the output.
/// In range this is the whole list, cloned
/// exactly as before.
fn capped_processors(processors: &[Processor])
    -> Vec<Processor>
{
    processors.iter()
        .take(MAX_ELEMENT_PROCESSORS)
        .copied()
        .collect()
}

/// The connectors of one piece assembly considers:
/// the first [`MAX_ASSEMBLY_CONNECTORS`] in
/// declaration order, cloned for the expansion
/// queue. In range this is the whole list, cloned
/// exactly as before.
fn capped_connectors(connectors: &[Connector])
    -> Vec<Connector>
{
    connectors.iter()
        .take(MAX_ASSEMBLY_CONNECTORS)
        .cloned()
        .collect()
}

/// Local ceiling for pool-alias breadth at every
/// level (no vanilla codec field -- a structure
/// file's `pool_aliases` list bounds it there):
/// only the first this many aliases, random-alias
/// targets, random groups, and bindings of the
/// chosen group, in declaration order, are
/// considered. The piece/connector/pool caps do
/// not bound this: `assemble_with_aliases`
/// resolved every declared alias before assembly
/// (each resolution rescanning the whole list, so
/// a huge synthesized list cost quadratically and
/// rolled RNG once per random alias), a random
/// alias's targets were weighed and walked whole,
/// and a chosen group's bindings were inserted
/// whole into the resolved map. Far above any
/// vanilla `pool_aliases` list (a handful of
/// aliases, targets and groups); no production
/// pool declares aliases yet.
const MAX_ALIAS_ENTRIES: usize = 256;

/// The alias entries assembly considers: the first
/// [`MAX_ALIAS_ENTRIES`] in declaration order, at
/// whichever breadth level `entries` sits. In
/// range this is the whole list, exactly as
/// before.
fn capped_alias_entries<T>(entries: &[T]) -> &[T] {
    &entries[..entries.len().min(MAX_ALIAS_ENTRIES)]
}

/// Assembly limits (vanilla jigsaw structure fields).
#[derive(Clone, Copy, Debug)]
pub struct AssemblyConfig {
    /// Jigsaw `size` (Horizon `max_depth`): pieces at depth
    /// `size` still expand, but only into their connectors'
    /// fallback pools, so terminators land at depth
    /// `size + 1`; `size <= 0` places the start piece alone
    /// (Horizon `lay_out_children` skips children entirely).
    /// Values past the vanilla codec maximum clamp to it
    /// (see [`MAX_ASSEMBLY_SIZE`]).
    pub size: i32,
    /// Maximum horizontal distance from the start piece centre
    /// (`max_distance_from_center`). Values past the vanilla
    /// codec maximum clamp to it (see
    /// [`MAX_ASSEMBLY_DISTANCE`]).
    pub max_distance: i32,
    /// Vanilla `use_expansion_hack` (villages): a child piece
    /// at most 16 tall has its collision box grown upward to
    /// contain ITS children (Horizon `expand_to`: the tallest
    /// element of the pools its inward-facing connectors
    /// point at). The grown box is what later pieces collide
    /// with and what must fit the container; the stamped
    /// piece keeps its real height. It does NOT lift the
    /// depth limit and does NOT exempt the start piece from
    /// collision (an earlier version did, which let
    /// streets/houses overlap the town centre).
    pub use_expansion_hack: bool,
    /// Reject terrain-matching pieces whose base Y is below this
    /// (villages: sea level, so pieces never assemble on a lake or
    /// ocean floor where the heightmap is under water).
    pub min_base_y: Option<i32>,
    /// Hard cap on total pieces (vanilla piece count stays bounded
    /// by pool/connector shape; our synthesized connectors are
    /// denser, so cap explicitly). Values past the local
    /// ceiling clamp to it (see [`MAX_ASSEMBLY_PIECES`]);
    /// the start piece always places, even at 0.
    pub max_pieces: usize,
}

impl Default for AssemblyConfig {
    fn default() -> Self {
        AssemblyConfig { size: 6, max_distance: 80,
                         use_expansion_hack: false, min_base_y: None,
                         max_pieces: 64 }
    }
}

/// One placed piece of an assembly.
#[derive(Clone, Debug)]
pub struct PlacedPiece {
    pub template: String,
    pub cx: i32,
    pub base_y: i32,
    pub cz: i32,
    pub rot: i32,
    pub depth: i32,
    /// (min_x, min_z, max_x, max_z) footprint, max exclusive.
    pub bbox: (i32, i32, i32, i32),
    pub height: i32,
    pub processors: Vec<Processor>,
    /// Element projection this piece placed with (Horizon
    /// `PoolPiece` / junction `dest_projection`): rigid
    /// pieces are the beardifier's rigid set, so consumers
    /// no longer re-derive it from template names.
    pub projection: Projection,
    /// Effective ground-level delta (Horizon
    /// `PoolPiece::ground_level_delta`): the start piece
    /// carries its element delta; a terrain-matching child
    /// its own; a rigid child inherits
    /// `parent delta - junction delta_y`, exactly the
    /// value junction ground heights were recorded with.
    /// Beardifier consumers pass this straight through
    /// instead of recovering it from `junctions[i][0]`.
    pub ground_level_delta: i32,
}

/// One loot container of an assembled piece, at world
/// position: the consumable form of a
/// [`LootAttachment`]. `piece` indexes
/// [`AssemblyOutput::pieces`] and `template` is that
/// piece's template (`structures::LootRecord::piece`
/// carries the same name), so a consumer can claim,
/// seed and persist it beside the stamped blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssemblyLootRecord {
    pub piece: usize,
    pub template: String,
    pub pos: (i32, i32, i32),
    pub block: &'static str,
    pub loot_table: &'static str,
    pub loot_seed: i64,
}

/// One mob spawner of an assembled piece, at world
/// position: the consumable form of a
/// [`SpawnerAttachment`], field-mirroring
/// `structures::SpawnerRecord`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssemblySpawnerRecord {
    pub piece: usize,
    pub template: String,
    pub pos: (i32, i32, i32),
    pub mob: &'static str,
    pub spawn_count: i32,
    pub spawn_range: i32,
    pub min_spawn_delay: i32,
    pub max_spawn_delay: i32,
    pub required_player_range: i32,
    pub max_nearby_entities: i32,
}

/// Everything one assembly produced, consumable whole:
/// pieces, their junctions (parallel to `pieces`), and
/// the loot/spawner records those pieces carry (world
/// positions, `piece` indexing `pieces`). A placed
/// element's attachments emit up to
/// [`MAX_ELEMENT_ATTACHMENTS`] of each kind;
/// elements that never placed emit nothing.
#[derive(Clone, Debug, Default)]
pub struct AssemblyOutput {
    pub pieces: Vec<PlacedPiece>,
    pub junctions: Vec<Vec<Junction>>,
    pub loot: Vec<AssemblyLootRecord>,
    pub spawners: Vec<AssemblySpawnerRecord>,
}

/// Emit one placed element's loot/spawner attachments
/// as world records: offset rotated with the piece
/// ([`rotate_offset`], the connector transform), then
/// translated by the piece centre/base, saturating at
/// extreme coordinates like the rest of assembly.
#[allow(clippy::too_many_arguments)]
fn push_records(loot: &mut Vec<AssemblyLootRecord>,
                spawners: &mut Vec<AssemblySpawnerRecord>,
                piece: usize, elem: &PoolElement,
                cx: i32, base_y: i32, cz: i32, rot: i32) {
    let world = |offset: (i32, i32, i32)| {
        let (x, y, z) = rotate_offset(offset, rot);
        (cx.saturating_add(x), base_y.saturating_add(y),
         cz.saturating_add(z))
    };
    // First MAX_ELEMENT_ATTACHMENTS of each kind
    // only (see the const): in range this is the
    // whole list, emitted exactly as before.
    loot.extend(elem.loot.iter()
        .take(MAX_ELEMENT_ATTACHMENTS)
        .map(|a| AssemblyLootRecord {
            piece, template: elem.template.clone(),
            pos: world(a.offset), block: a.block,
            loot_table: a.loot_table, loot_seed: a.loot_seed,
        }));
    spawners.extend(elem.spawners.iter()
        .take(MAX_ELEMENT_ATTACHMENTS).map(|a| {
        AssemblySpawnerRecord {
            piece, template: elem.template.clone(),
            pos: world(a.offset), mob: a.mob,
            spawn_count: a.spawn_count,
            spawn_range: a.spawn_range,
            min_spawn_delay: a.min_spawn_delay,
            max_spawn_delay: a.max_spawn_delay,
            required_player_range: a.required_player_range,
            max_nearby_entities: a.max_nearby_entities,
        }
    }));
}

fn bbox_of(cx: i32, cz: i32, w: i32, d: i32) -> (i32, i32, i32, i32) {
    // Saturating: extreme centre/size pairs clamp at
    // the coordinate edge instead of wrapping the
    // footprint inside-out (identical in range).
    let min_x = cx.saturating_sub(w / 2);
    let min_z = cz.saturating_sub(d / 2);
    (min_x, min_z, min_x.saturating_add(w),
     min_z.saturating_add(d))
}

/// Inclusive end of a `[min, exclusive_end)` span: the
/// saturating exclusive end clamps at `i32::MAX`, so
/// plain `exclusive_end - 1` lands BELOW `min` for a
/// one-block span sitting on the coordinate edge
/// (`min == exclusive_end == i32::MAX`) -- an inverted
/// inclusive box, which `FreeSpace::fits` then accepts
/// (its max is inside every container) while
/// `contains`/`volume` see nothing. Clamp to `min`:
/// the edge block itself. Identical in range.
fn inclusive_end(min: i32, exclusive_end: i32) -> i32 {
    exclusive_end.saturating_sub(1).max(min)
}

/// Expansion-hack collision-box top (Horizon `expand_to`
/// growth in `Placer::children`): a piece at most 16 tall
/// whose inward-facing connectors point at pools whose
/// tallest element is `expand_to` grows its box to
/// `base_y + max(expand_to + 1, height - 1)`, never below
/// its real top. `expand_to <= 0` (hack off, tall piece, or
/// no inward connector) keeps the real top.
fn expanded_top(base_y: i32, height: i32, expand_to: i32) -> i32 {
    // `inclusive_end`, not saturate-then-subtract: at
    // `base_y == i32::MAX` the plain form answered
    // `i32::MAX - 1`, a collision top below the piece.
    let top = inclusive_end(
        base_y, base_y.saturating_add(height.max(1)));
    if expand_to <= 0 || height > 16 {
        return top;
    }
    top.max(base_y.saturating_add(
        expand_to.saturating_add(1)
            .max(height.saturating_sub(1))))
}

/// Assemble a jigsaw structure.
///
/// `start` is the already-chosen start element placed at
/// (`ox`, `base_y`, `oz`) with rotation `start_rot`; expansion then
/// walks connectors in vanilla queue order (the start piece
/// first, then highest placement priority, FIFO within one
/// priority), shuffling each piece's connectors (stable-sorted
/// by selection priority, Horizon `shuffled_jigsaws`) and
/// trying pool elements in weight-expanded trial order. An
/// empty start element places nothing (Horizon `place_start`
/// returns None); drawing an empty pool element ends that
/// connector's expansion with no fallback.
/// `size_of(template, rot)` returns the rotated footprint (width, height, depth); `height_at(x, z)` is the
/// terrain heightmap used unless both pieces are rigid.
/// Pieces whose footprint intersects an already placed piece
/// (other than touching edges) or that exceed `max_distance`
/// are rejected, pieces at depth `size` expand only into
/// fallback pools, and `max_pieces` is a hard cap on the
/// total (the start piece always places).
pub fn assemble(
    pools: &HashMap<&'static str, TemplatePool>,
    start: &PoolElement,
    ox: i32, base_y: i32, oz: i32, start_rot: i32,
    config: AssemblyConfig,
    rng: &mut PyRandom,
    size_of: &dyn Fn(&str, i32) -> Option<(i32, i32, i32)>,
    height_at: &mut dyn FnMut(i32, i32) -> i32,
) -> Vec<PlacedPiece> {
    assemble_drawing(Draws::Vanilla, pools, start, ox, base_y,
                     oz, start_rot, config, rng, size_of,
                     height_at)
}

/// [`assemble`] with the given pool draws (Horizon
/// `assemble_drawing`): [`Draws::Yung`] for YUNG pools.
#[allow(clippy::too_many_arguments)]
pub fn assemble_drawing(
    draws: Draws,
    pools: &HashMap<&'static str, TemplatePool>,
    start: &PoolElement,
    ox: i32, base_y: i32, oz: i32, start_rot: i32,
    config: AssemblyConfig,
    rng: &mut PyRandom,
    size_of: &dyn Fn(&str, i32) -> Option<(i32, i32, i32)>,
    height_at: &mut dyn FnMut(i32, i32) -> i32,
) -> Vec<PlacedPiece> {
    // Discards junctions and loot/spawner records;
    // [`assemble_output`] keeps the whole output.
    assemble_core(draws, pools, &HashMap::new(), start, ox,
                  base_y, oz, start_rot, config, rng, size_of,
                  height_at).pieces
}

/// [`assemble`] returning the whole consumable output:
/// pieces + junctions + the loot/spawner records the
/// placed elements declared, at world positions.
/// Consumers that stamp pieces and claim block-entity
/// records (loot containers, spawners) use this entry
/// so those records are not dropped between assembly
/// and stamping (up to [`MAX_ELEMENT_ATTACHMENTS`]
/// of each kind per piece); each cell must still be
/// claimed once (element-declared records vs the
/// stamper's template
/// scan are alternative sources for the same cell).
#[allow(clippy::too_many_arguments)]
pub fn assemble_output(
    pools: &HashMap<&'static str, TemplatePool>,
    start: &PoolElement,
    ox: i32, base_y: i32, oz: i32, start_rot: i32,
    config: AssemblyConfig,
    rng: &mut PyRandom,
    size_of: &dyn Fn(&str, i32) -> Option<(i32, i32, i32)>,
    height_at: &mut dyn FnMut(i32, i32) -> i32,
) -> AssemblyOutput {
    assemble_core(Draws::Vanilla, pools, &HashMap::new(),
                  start, ox, base_y, oz, start_rot, config,
                  rng, size_of, height_at)
}

/// [`assemble`] also returning each piece's jigsaw junctions
/// (parallel to the pieces; Horizon `PoolPiece::junctions`),
/// for terrain adaptation / the beardifier. Junction
/// `delta_y` is Horizon's connector Y delta.
pub fn assemble_with_junctions(
    pools: &HashMap<&'static str, TemplatePool>,
    start: &PoolElement,
    ox: i32, base_y: i32, oz: i32, start_rot: i32,
    config: AssemblyConfig,
    rng: &mut PyRandom,
    size_of: &dyn Fn(&str, i32) -> Option<(i32, i32, i32)>,
    height_at: &mut dyn FnMut(i32, i32) -> i32,
) -> (Vec<PlacedPiece>, Vec<Vec<Junction>>) {
    // Discards loot/spawner records; see
    // [`assemble_output`] for the whole output.
    let out = assemble_core(
        Draws::Vanilla, pools, &HashMap::new(), start, ox,
        base_y, oz, start_rot, config, rng, size_of,
        height_at);
    (out.pieces, out.junctions)
}

/// [`assemble`] with vanilla `pool_aliases`: every alias is
/// resolved once, before assembly (random aliases roll once
/// per structure, as in Horizon), then connector target,
/// fallback and expansion-hack pool names resolve through it.
/// Only the first [`MAX_ALIAS_ENTRIES`] aliases (and, inside
/// each, the first that many targets/groups/bindings) are
/// considered; in range this is the whole list, as before.
pub fn assemble_with_aliases(
    pools: &HashMap<&'static str, TemplatePool>,
    aliases: &[PoolAlias],
    start: &PoolElement,
    ox: i32, base_y: i32, oz: i32, start_rot: i32,
    config: AssemblyConfig,
    rng: &mut PyRandom,
    size_of: &dyn Fn(&str, i32) -> Option<(i32, i32, i32)>,
    height_at: &mut dyn FnMut(i32, i32) -> i32,
) -> Vec<PlacedPiece> {
    // First MAX_ALIAS_ENTRIES aliases only (see
    // the const): extras past the cap are not
    // resolved, rolled, or inserted, exactly as
    // if they had not been declared.
    let aliases = capped_alias_entries(aliases);
    let mut resolved: HashMap<&'static str, &'static str> =
        HashMap::new();
    // A duplicated alias resolves once, first binding
    // winning -- the same entry `resolve_pool_alias`
    // returns. Re-resolving it re-rolled random
    // aliases (extra RNG draws) and let the last
    // binding silently win over the first.
    let mut seen: std::collections::HashSet<&'static str> =
        std::collections::HashSet::new();
    for alias in aliases {
        if !seen.insert(alias.alias()) {
            continue;
        }
        match *alias {
            PoolAlias::RandomGroup { .. } => {
                for &(name, target) in
                    resolve_pool_alias_group(aliases, alias.alias(),
                                             rng)
                {
                    resolved.entry(name).or_insert(target);
                }
            }
            _ => {
                resolved.entry(alias.alias()).or_insert_with(
                    || resolve_pool_alias(
                        aliases, alias.alias(), rng));
            }
        }
    }
    assemble_core(Draws::Vanilla, pools, &resolved, start, ox,
                  base_y, oz, start_rot, config, rng, size_of,
                  height_at).pieces
}

/// The scalar fields of a placed parent piece that
/// expansion reads, copied out of `placed` before
/// children are pushed into it. Cloning the whole
/// [`PlacedPiece`] here allocated its template
/// string and processors vec once per queue
/// expansion for fields nothing in the loop reads.
#[derive(Clone, Copy)]
struct ParentView {
    cx: i32,
    base_y: i32,
    cz: i32,
    rot: i32,
    depth: i32,
    bbox: (i32, i32, i32, i32),
    projection: Projection,
    ground_level_delta: i32,
}

impl ParentView {
    fn of(piece: &PlacedPiece) -> ParentView {
        ParentView {
            cx: piece.cx, base_y: piece.base_y,
            cz: piece.cz, rot: piece.rot,
            depth: piece.depth, bbox: piece.bbox,
            projection: piece.projection,
            ground_level_delta: piece.ground_level_delta,
        }
    }
    fn is_rigid(&self) -> bool {
        self.projection == Projection::Rigid
    }
}

fn assemble_core(
    draws: Draws,
    pools: &HashMap<&'static str, TemplatePool>,
    aliases: &HashMap<&'static str, &'static str>,
    start: &PoolElement,
    ox: i32, base_y: i32, oz: i32, start_rot: i32,
    config: AssemblyConfig,
    rng: &mut PyRandom,
    size_of: &dyn Fn(&str, i32) -> Option<(i32, i32, i32)>,
    height_at: &mut dyn FnMut(i32, i32) -> i32,
) -> AssemblyOutput {
    if start.is_empty() {
        return AssemblyOutput::default();
    }
    // Vanilla codec caps (see MAX_ASSEMBLY_SIZE): clamp
    // the effective depth/reach, keep everything else --
    // a huge size otherwise never ends fallback
    // expansion (depth saturates at i32::MAX == size)
    // and a huge distance makes the container the whole
    // coordinate range. Negative values keep their
    // existing meaning (start alone / reach 0 below).
    let config = AssemblyConfig {
        size: config.size.min(MAX_ASSEMBLY_SIZE),
        max_distance: config.max_distance
            .min(MAX_ASSEMBLY_DISTANCE),
        // Same clamp for the piece count: depth/reach
        // caps still admit ~900 branching pieces, and
        // denser connectors more, under usize::MAX.
        max_pieces: config.max_pieces
            .min(MAX_ASSEMBLY_PIECES),
        ..config
    };
    let resolve = |name: &'static str| -> &'static str {
        aliases.get(name).copied().unwrap_or(name)
    };
    let base_y_start = base_y;
    // Horizon `place_start` returns None when the start
    // template cannot be sized; the old (1, 1, 1) fallback
    // placed a phantom piece whose bbox/collision box no
    // template matched, and children expanded off it.
    // Non-positive dimensions are the same missing-template
    // signal (an inverted bbox fits everywhere/nothing).
    let Some((sw, sh, sd)) = size_of(&start.template, start_rot)
        .filter(|&(w, h, d)| w > 0 && h > 0 && d > 0)
    else {
        return AssemblyOutput::default();
    };
    let mut placed: Vec<PlacedPiece> = vec![PlacedPiece {
        template: start.template.clone(),
        cx: ox, base_y, cz: oz, rot: start_rot, depth: 0,
        bbox: bbox_of(ox, oz, sw, sd), height: sh,
        processors: capped_processors(&start.processors),
        projection: start.projection,
        ground_level_delta: start.ground_level_delta,
    }];
    // Collision-box top per placed piece: the real top, or
    // the expansion-hack grown top for children. Kept beside
    // `placed` because `PlacedPiece::height` is the stamped
    // height other systems read.
    let mut collision_tops: Vec<i32> =
        vec![expanded_top(base_y, sh, 0)];
    // Junctions per placed piece (Horizon
    // `PoolPiece::junctions`); projection and ground-level
    // delta ride on `PlacedPiece` itself.
    let mut junctions: Vec<Vec<Junction>> = vec![Vec::new()];
    // Loot/spawner records of placed elements, world
    // positions, in placement order (start first).
    let mut loot: Vec<AssemblyLootRecord> = Vec::new();
    let mut spawners: Vec<AssemblySpawnerRecord> = Vec::new();
    push_records(&mut loot, &mut spawners, 0, start, ox,
                 base_y, oz, start_rot);
    // Pieces placed per limited element key (Horizon counts).
    let mut counts: HashMap<&'static str, i32> = HashMap::new();
    // Tallest element height per pool (Horizon `Pool::
    // max_size`), cached for the expansion hack.
    let mut pool_max_height: HashMap<&'static str, i32> =
        HashMap::new();
    // Heightmap samples for the whole assembly: the
    // junction height per connector column and the
    // slope verdict per footprint + limit. These
    // lived per connector, so another connector
    // stepping from the same column (or retrying
    // the same footprint from a neighbouring
    // piece) re-sampled the heightmap -- a noise-
    // column query on the village path -- for a
    // verdict already known. The heightmap does
    // not change while pieces are placed, so the
    // verdicts are pure functions of their keys;
    // caching them assembly-wide changes only the
    // `height_at` call count, never placement or
    // RNG order.
    let mut junction_heights: HashMap<(i32, i32), i32> =
        HashMap::new();
    let mut slope_verdicts: HashMap<
        (i32, i32, i32, i32, i32), bool> = HashMap::new();
    // Expansion queue (Horizon `Placer::queue`): the start
    // piece expands first; children then expand highest
    // placement priority first, FIFO within one priority.
    // Items are (placed index, element connectors,
    // inherited free space) — Horizon's
    // `PieceState { piece, free, depth }` (depth and
    // projection ride on the placed piece here).
    type QueueItem = (usize, Vec<Connector>, SharedFree);
    let mut queue: std::collections::BTreeMap<
        i32, std::collections::VecDeque<QueueItem>> =
        std::collections::BTreeMap::new();
    // Horizon `lay_out_children` container: max_distance
    // around the start centre on every axis (our single
    // distance for Horizon's [horizontal, vertical] pair),
    // with the start box already removed — no start-piece
    // exemption.
    // Saturating: a huge/negative caller distance must not
    // wrap the container inside-out (production passes
    // 48/80; negative clamps to the start column).
    let reach = config.max_distance.max(0);
    let start_free: SharedFree = std::rc::Rc::new(
        std::cell::RefCell::new(FreeSpace::new(
            BoundingBox3 {
                min: (ox.saturating_sub(reach),
                      base_y_start.saturating_sub(reach),
                      oz.saturating_sub(reach)),
                max: (ox.saturating_add(reach),
                      base_y_start.saturating_add(reach),
                      oz.saturating_add(reach)),
            },
            vec![placed[0].bounding_box()],
        )));
    let mut current: Option<QueueItem> = Some((
        0, capped_connectors(&start.connectors),
        start_free));
    while let Some((parent_idx, connectors, context_free)) =
        current.take()
    {
        if placed.len() >= config.max_pieces {
            break;
        }
        let parent = ParentView::of(&placed[parent_idx]);
        // Depth `size` still expands (fallback only, below);
        // terminators at `size + 1` never do. `size <= 0`
        // places the start alone.
        if config.size <= 0 || parent.depth > config.size {
            current = queue.last_entry().and_then(|mut entry| {
                let item = entry.get_mut().pop_front();
                if entry.get().is_empty() {
                    entry.remove();
                }
                item
            });
            continue;
        }
        let mut connectors = connectors;
        rng.shuffle(&mut connectors);
        // Horizon `shuffled_jigsaws`: stable sort by selection
        // priority descending after the shuffle.
        connectors.sort_by_key(
            |c| std::cmp::Reverse(c.selection_priority));
        // Horizon `source_free`: created lazily by the first
        // connector stepping inside this piece, then shared
        // by all of them.
        let mut source_free: Option<SharedFree> = None;
        for conn in &connectors {
            // Hard cap: one parent's connectors must not push
            // the total past `max_pieces` between queue checks.
            if placed.len() >= config.max_pieces {
                break;
            }
            // Horizon `Candidates::new`: below the depth
            // limit the target pool is tried first and the
            // fallback pool second (so a street that cannot
            // fit still ends in a terminator); at depth
            // `size` only the fallback may attach
            // (`depth != max_depth`). A missing target pool
            // skips the connector, as in Horizon; a missing
            // fallback is the empty pool.
            let target_pool = resolve(conn.target);
            // One lookup, not `contains_key` then
            // `get`: both hash the pool name, and
            // this runs per connector.
            let Some(target_ref) = pools.get(target_pool)
            else {
                continue;
            };
            let fallback = target_ref.fallback.map(resolve);
            let (co_x, co_y, co_z) = conn.rotated_offset(parent.rot);
            let conn_pos = (parent.cx.saturating_add(co_x),
                            parent.base_y.saturating_add(co_y),
                            parent.cz.saturating_add(co_z));
            let conn_dir = conn.dir.rotated(parent.rot);
            let (dvx, dvy, dvz) = conn_dir.vec();
            // Horizon `children_free`: a connector stepping
            // inside its parent piece (interior jigsaw, the
            // expansion-hack shape) draws children into the
            // parent's box, colliding only with siblings
            // placed there; any other connector draws into
            // the inherited free space.
            let target_pos = (conn_pos.0.saturating_add(dvx),
                              conn_pos.1.saturating_add(dvy),
                              conn_pos.2.saturating_add(dvz));
            let parent_box = BoundingBox3 {
                min: (parent.bbox.0, parent.base_y, parent.bbox.1),
                max: (inclusive_end(parent.bbox.0,
                                    parent.bbox.2),
                      collision_tops[parent_idx],
                      inclusive_end(parent.bbox.1,
                                    parent.bbox.3)),
            };
            let nested = parent_box.contains(target_pos);
            let children_free = if nested {
                source_free.get_or_insert_with(|| {
                    std::rc::Rc::new(std::cell::RefCell::new(
                        FreeSpace::new(parent_box,
                                       Vec::new())))
                }).clone()
            } else {
                context_free.clone()
            };
            let mut candidates = Candidates::new(
                draws, pools, target_pool, fallback,
                parent.depth != config.size, rng);
            // Horizon `base_height`: the junction heightmap
            // sample is taken once per connector column
            // (lazily, on the first terrain-projected
            // candidate) and reused for every candidate/
            // rotation/mate and every later connector
            // stepping from the same column -- `conn_pos`
            // is fixed for this connector, so re-sampling
            // per attempt only repeated the caller's
            // heightmap work (village height_at is a
            // noise-column query) with the same result.
            // The local copy keeps the assembly cache
            // lookup itself to once per connector; slope
            // verdicts read the assembly cache directly.
            let mut junction_height: Option<i32> = None;
            // Mate trial-order buffer, refilled per
            // candidate x rotation below: allocating a
            // fresh Vec there cost one heap allocation
            // per candidate x rotation (four per
            // candidate) for a list that is only read.
            let mut mate_order: Vec<usize> = Vec::new();
            'connector: while let Some(pick) = candidates.next(
                pools, &counts, parent.depth, rng)
            {
                let elem = &pick.pool_ref.elements[pick.entry];
                // Horizon: drawing the empty element ends this
                // connector, fallback included.
                if elem.is_empty() {
                    break 'connector;
                }
                // Horizon `Placer::children`: all four
                // rotations shuffled per candidate, then the
                // target jigsaws shuffled per rotation;
                // `can_attach` decides which mates are tried.
                // (Horizontal fronts pin the rotation through
                // can_attach; a rollable vertical joint rolls,
                // an aligned one only mates where the rotated
                // tops agree.)
                let mut rots = [0, 1, 2, 3];
                rng.shuffle(&mut rots);
                for rot in rots {
                    // Sized once per rotation, on the first
                    // attaching mate (the shuffle/RNG order
                    // and the unsizable skip are unchanged);
                    // every mate of this rotation shares the
                    // footprint.
                    let mut rot_size:
                        Option<Option<(i32, i32, i32)>> = None;
                    // Expansion-hack `expand_to` for this
                    // rotation, computed on the first mate
                    // that reaches it (see below).
                    let mut rot_expand: Option<i32> = None;
                    // Mates past the connector cap are
                    // not considered, matching the
                    // queue clone above. Same initial
                    // order in the reused buffer, so
                    // the shuffle draws are unchanged.
                    mate_order.clear();
                    mate_order.extend(0..elem
                        .connectors.len()
                        .min(MAX_ASSEMBLY_CONNECTORS));
                    rng.shuffle(&mut mate_order);
                    for mate_idx in mate_order.iter().copied() {
                        let mate = &elem.connectors[mate_idx];
                        let mate_dir = mate.dir.rotated(rot);
                        let attaches =
                            if parent.rot.rem_euclid(4) == 0
                                && rot.rem_euclid(4) == 0
                            {
                                can_attach(conn, mate, conn_dir,
                                           mate_dir)
                            } else {
                                can_attach_rotated(
                                    conn, mate, conn_dir, mate_dir,
                                    parent.rot, rot)
                            };
                        if !attaches {
                            continue;
                        }
                        let (mw, mh, md) =
                            match *rot_size.get_or_insert_with(
                                || size_of(&elem.template, rot)
                                    .filter(|&(w, h, d)| {
                                        w > 0 && h > 0 && d > 0
                                    })) {
                                Some(s) => s,
                                // Unsizable element: skip it
                                // (next candidate), as a
                                // missing template in Horizon.
                                None => continue 'connector,
                            };
                        let (mo_x, mo_y, mo_z) =
                            mate.rotated_offset(rot);
                        // Horizontal placement by bbox adjacency:
                        // the child's footprint edge sits flush
                        // against the parent connector column.
                        // Connector-offset arithmetic is off by
                        // one for even-sized pieces rotated 180
                        // degrees (east edge offset (w-1)/2 vs
                        // west -w/2), which overlapped streets
                        // by a row; adjacency is flush for every
                        // parity/rotation. Perpendicular axis
                        // keeps connector alignment. Vertical
                        // stacking places on the flush
                        // plane (see `vertical_flush`
                        // below), not offset arithmetic.
                        // Adjacency is measured from the parent
                        // bbox edge, not the connector column:
                        // a rotated even-sized parent's connector
                        // sits one column inside its edge.
                        // Nested (interior) connectors place by
                        // Horizon connector-offset arithmetic,
                        // not bbox adjacency: adjacency puts
                        // the child flush OUTSIDE the parent,
                        // so every interior candidate failed
                        // the nested container and the pool
                        // starved (QA R1). Edge connectors
                        // (villages) are never nested -- their
                        // stepped position is outside the
                        // parent -- and keep adjacency.
                        let (cx, cz) = if nested {
                            (conn_pos.0.saturating_add(dvx)
                                 .saturating_sub(mo_x),
                             conn_pos.2.saturating_add(dvz)
                                 .saturating_sub(mo_z))
                        } else if conn_dir.is_horizontal() {
                            let cx = match conn_dir {
                                Dir::East => parent.bbox.2
                                    .saturating_add(mw / 2),
                                Dir::West => parent.bbox.0
                                    .saturating_sub(mw)
                                    .saturating_add(mw / 2),
                                _ => conn_pos.0
                                    .saturating_sub(mo_x),
                            };
                            let cz = match conn_dir {
                                Dir::South => parent.bbox.3
                                    .saturating_add(md / 2),
                                Dir::North => parent.bbox.1
                                    .saturating_sub(md)
                                    .saturating_add(md / 2),
                                _ => conn_pos.2
                                    .saturating_sub(mo_z),
                            };
                            (cx, cz)
                        } else {
                            (conn_pos.0.saturating_add(dvx)
                                 .saturating_sub(mo_x),
                             conn_pos.2.saturating_add(dvz)
                                 .saturating_sub(mo_z))
                        };
                        // Horizon `Placer::children`: only a
                        // rigid child of a rigid parent keeps the
                        // parent's Y delta; every other pairing
                        // projects onto the heightmap. Terrain
                        // projection is at the JUNCTION (the
                        // source connector column), not the piece
                        // centre: vanilla JigsawPlacement uses
                        // the heightmap at the source jigsaw
                        // position. Centre projection put houses
                        // a street-width away from the height
                        // they attach at, floating or buried on
                        // any slope. height_at is the top solid
                        // block, which is template layer 0 (the
                        // ground layer).
                        let terrain_projected = !parent.is_rigid()
                            || elem.projection
                                != Projection::Rigid;
                        // Exterior rigid vertical joint:
                        // synthesized connectors mark the
                        // flush plane (`Up` offset =
                        // height, mate `Down` offset 0,
                        // as in dimensions' end-city
                        // tower), so the connector step
                        // must not add a second layer --
                        // horizontal adjacency above
                        // already absorbs it, vertical
                        // stacking did not and every
                        // floor floated one empty layer
                        // above the piece below. Nested
                        // joints keep Horizon offset
                        // arithmetic; terrain-projected
                        // joints keep the heightmap.
                        let vertical_flush = !nested
                            && !conn_dir.is_horizontal()
                            && !terrain_projected;
                        let base_y = if terrain_projected {
                            let junction = match junction_height {
                                Some(h) => h,
                                None => {
                                    let h = match junction_heights
                                        .get(&(conn_pos.0,
                                               conn_pos.2))
                                    {
                                        Some(&h) => h,
                                        None => {
                                            let h = height_at(
                                                conn_pos.0,
                                                conn_pos.2);
                                            junction_heights
                                                .insert(
                                                    (conn_pos.0,
                                                     conn_pos.2),
                                                    h);
                                            h
                                        }
                                    };
                                    junction_height = Some(h);
                                    h
                                }
                            };
                            junction.saturating_sub(mo_y)
                        } else if vertical_flush {
                            conn_pos.1.saturating_sub(mo_y)
                        } else {
                            conn_pos.1.saturating_add(dvy)
                                .saturating_sub(mo_y)
                        };
                        if terrain_projected {
                            if let Some(min_y) = config.min_base_y {
                                if base_y < min_y {
                                    continue;
                                }
                            }
                        }
                        let bbox = bbox_of(cx, cz, mw, md);
                        // Plain-box pre-check before the
                        // slope sampling and the expansion
                        // hack below: the grown candidate
                        // box only raises this box's top
                        // (same min, same footprint), so a
                        // plain box that is outside the
                        // container or intersects a placed
                        // box can never fit grown either.
                        // Such a mate used to pay the nine
                        // slope heightmap samples and the
                        // expand_to connector walk before
                        // `fits` rejected it; now it pays
                        // neither. Placement and RNG order
                        // are unchanged (neither step draws
                        // RNG; the heightmap determinism
                        // the slope/junction caches already
                        // assume is the same one), and
                        // `ignore_bounds` skips the
                        // pre-check exactly as it skips
                        // the grown check.
                        let plain_top =
                            expanded_top(base_y, mh, 0);
                        let plain = BoundingBox3 {
                            min: (bbox.0, base_y, bbox.1),
                            max: (inclusive_end(bbox.0, bbox.2),
                                  plain_top,
                                  inclusive_end(bbox.1, bbox.3)),
                        };
                        // The scan also records the
                        // grown-box verdict inputs (see
                        // `fits_with_blocker`), so a
                        // top the hack raises below
                        // needs no second scan over
                        // every removed box.
                        let plain_fit =
                            if pick.ignore_bounds {
                                None
                            } else {
                                match children_free.borrow()
                                    .fits_with_blocker(&plain)
                                {
                                    Some(fit) => Some(fit),
                                    None => continue,
                                }
                            };
                        if terrain_projected {
                            if let Some(max_slope) = elem.max_slope {
                                let key =
                                    (cx, cz, mw, md, max_slope);
                                let passes = match slope_verdicts
                                    .get(&key)
                                {
                                    Some(&passes) => passes,
                                    None => {
                                        let (x0, z0) = (
                                            cx.saturating_sub(
                                                mw / 2),
                                            cz.saturating_sub(
                                                md / 2));
                                        let (x1, z1) = (
                                            inclusive_end(
                                                x0, x0
                                                    .saturating_add(
                                                        mw)),
                                            inclusive_end(
                                                z0, z0
                                                    .saturating_add(
                                                        md)));
                                        // i64 midpoints:
                                        // `(x0 + x1) / 2`
                                        // overflows at one
                                        // edge; same
                                        // truncating division
                                        // in range.
                                        let mid = |a: i32, b: i32| {
                                            ((i64::from(a)
                                              + i64::from(b))
                                             / 2) as i32
                                        };
                                        let mut lo = i32::MAX;
                                        let mut hi = i32::MIN;
                                        let mut passes = true;
                                        for (sx, sz) in [
                                            (x0, z0), (x1, z0),
                                            (x0, z1), (x1, z1),
                                            (cx, cz),
                                            (mid(x0, x1), z0),
                                            (mid(x0, x1), z1),
                                            (x0, mid(z0, z1)),
                                            (x1, mid(z0, z1)),
                                        ] {
                                            let h =
                                                height_at(sx, sz);
                                            lo = lo.min(h);
                                            hi = hi.max(h);
                                            // Early exit: the
                                            // range only grows,
                                            // so once it is
                                            // past the limit
                                            // the remaining
                                            // samples cannot
                                            // change the
                                            // verdict.
                                            if i64::from(hi)
                                                - i64::from(lo)
                                                > i64::from(
                                                    max_slope)
                                            {
                                                passes = false;
                                                break;
                                            }
                                        }
                                        slope_verdicts
                                            .insert(key, passes);
                                        passes
                                    }
                                };
                                if !passes {
                                    continue;
                                }
                            }
                        }
                        // Expansion hack (Horizon `expand_to`):
                        // connectors whose stepped position lands
                        // inside this piece's box reserve room
                        // above it for their tallest child.
                        // Computed once per candidate
                        // rotation, as Horizon computes it
                        // before the mate loop: the stepped
                        // position and the hack box are both
                        // relative to the piece centre/base
                        // here, so the value cannot depend
                        // on which mate (or centre) reached
                        // it first -- duplicate mates used
                        // to recompute it, allocating a
                        // target vec per inward connector.
                        // Relative arithmetic also keeps
                        // the inside test exact at extreme
                        // centres, where the absolute
                        // saturating form could clamp the
                        // stepped position into the box.
                        let expand_to = if config.use_expansion_hack
                            && mh <= 16
                        {
                            *rot_expand.get_or_insert_with(|| {
                                let mut expand_to = 0;
                                // Horizon `hack_box.is_inside`
                                // on the inclusive candidate
                                // box, centre-relative (the
                                // `bbox_of` convention).
                                let hack_box = BoundingBox3 {
                                    min: (-(mw / 2), 0,
                                          -(md / 2)),
                                    max: (mw - mw / 2 - 1,
                                          mh - 1,
                                          md - md / 2 - 1),
                                };
                                for child_conn in elem
                                    .connectors.iter()
                                    .take(
                                        MAX_ASSEMBLY_CONNECTORS)
                                {
                                    let (ox2, oy2, oz2) =
                                        child_conn
                                            .rotated_offset(rot);
                                    let (dx, dy, dz) =
                                        child_conn.dir
                                            .rotated(rot).vec();
                                    let stepped = (
                                        ox2.saturating_add(dx),
                                        oy2.saturating_add(dy),
                                        oz2.saturating_add(dz));
                                    if !hack_box
                                        .contains(stepped)
                                    {
                                        continue;
                                    }
                                    // Tallest element of
                                    // the target pool or
                                    // its fallback,
                                    // whichever is taller
                                    // (Horizon `max_size`).
                                    let target =
                                        resolve(child_conn
                                            .target);
                                    let fallback = pools
                                        .get(target)
                                        .and_then(|p| {
                                            p.fallback
                                        })
                                        .map(resolve);
                                    for target in
                                        [Some(target), fallback]
                                            .into_iter()
                                            .flatten()
                                    {
                                        let tallest =
                                            *pool_max_height
                                                .entry(target)
                                                .or_insert_with(
                                                    || {
                                                pools.get(target)
                                                    .map(|p| {
                                                        p.capped_elements()
                                                            .iter()
                                                            .filter(|e| {
                                                                // Horizon
                                                                // `max_size`
                                                                // walks
                                                                // the
                                                                // weight-
                                                                // expanded
                                                                // templates:
                                                                // an
                                                                // element
                                                                // no draw
                                                                // can pick
                                                                // (weight
                                                                // <= 0,
                                                                // and not
                                                                // guaranteed
                                                                // under
                                                                // vanilla
                                                                // draws /
                                                                // priority
                                                                // under
                                                                // YUNG)
                                                                // reserves
                                                                // no room.
                                                                !e.is_empty()
                                                                && (e.weight > 0
                                                                    || (draws == Draws::Vanilla
                                                                        && e.guaranteed)
                                                                    || (draws == Draws::Yung
                                                                        && e.yung_priority))
                                                            })
                                                            .filter_map(
                                                                |e| {
                                                                    size_of(
                                                                        &e.template,
                                                                        0,
                                                                    )
                                                                    // Horizon
                                                                    // max_size
                                                                    // is the Y
                                                                    // span:
                                                                    // BoundingBox
                                                                    // ::span is
                                                                    // max-min+1,
                                                                    // i.e. the
                                                                    // full
                                                                    // height.
                                                                    // height-1
                                                                    // shrank the
                                                                    // grown box
                                                                    // one block
                                                                    // and let a
                                                                    // piece sit
                                                                    // in the
                                                                    // reserved
                                                                    // room.
                                                                    // Only a
                                                                    // size the
                                                                    // placement
                                                                    // path
                                                                    // itself
                                                                    // accepts
                                                                    // (every
                                                                    // dimension
                                                                    // positive,
                                                                    // as the
                                                                    // candidate
                                                                    // filter
                                                                    // above)
                                                                    // reserves
                                                                    // room: an
                                                                    // unsizable
                                                                    // element
                                                                    // (zero /
                                                                    // negative
                                                                    // width or
                                                                    // depth at
                                                                    // a tall
                                                                    // height)
                                                                    // can never
                                                                    // place, so
                                                                    // its height
                                                                    // must not
                                                                    // grow the
                                                                    // collision
                                                                    // box and
                                                                    // starve a
                                                                    // neighbour
                                                                    // that fits.
                                                                    .filter(
                                                                        |&(w, h, d)| {
                                                                            w > 0
                                                                                && h > 0
                                                                                && d > 0
                                                                        },
                                                                    )
                                                                    .map(
                                                                        |s| s.1,
                                                                    )
                                                                },
                                                            )
                                                            .max()
                                                            .unwrap_or(0)
                                                    })
                                                    .unwrap_or(0)
                                                    });
                                        expand_to = expand_to
                                            .max(tallest);
                                    }
                                }
                                expand_to
                            })
                        } else {
                            0
                        };
                        let candidate_top =
                            expanded_top(base_y, mh, expand_to);
                        // Horizon `Free::fits` on the grown
                        // box, in this connector's free space
                        // (nested inside the parent, or the
                        // inherited container minus placed
                        // boxes — start box included, no
                        // parent exemption: flush adjacency
                        // does not intersect).
                        let candidate = BoundingBox3 {
                            min: (bbox.0, base_y, bbox.1),
                            max: (inclusive_end(bbox.0, bbox.2),
                                  candidate_top,
                                  inclusive_end(bbox.1, bbox.3)),
                        };
                        // The plain box already fit
                        // above, and its scan recorded
                        // the grown verdict (see
                        // `fits_with_blocker`): the
                        // grown top must stay inside
                        // the container and below the
                        // nearest removed-box floor
                        // over this footprint. An
                        // unraised top passes both by
                        // construction (the plain fit
                        // proved the first, and a
                        // blocker floor starts above
                        // the plain top), and
                        // `ignore_bounds` recorded no
                        // verdict and skips the check,
                        // exactly as before. The free
                        // space cannot have changed
                        // since the plain scan: slope
                        // sampling and the hack walk
                        // place nothing.
                        if let Some((blocker,
                                     container_top))
                            = plain_fit
                        {
                            if candidate_top > container_top
                                || blocker.is_some_and(
                                    |floor| {
                                        candidate_top >= floor
                                    })
                            {
                                continue;
                            }
                        }
                        // Horizon junction recording: delta_y
                        // is the connector Y delta; ground
                        // heights carry each piece's
                        // ground_level_delta. A flush
                        // vertical joint drops the step
                        // here too, matching its placed
                        // base Y, so the child's ground
                        // Y still equals the parent's.
                        let local_y = co_y;
                        let target_local_y = mo_y;
                        let delta_y = local_y
                            .saturating_sub(target_local_y)
                            .saturating_add(
                                if vertical_flush { 0 }
                                else { dvy });
                        let source_ground =
                            parent.ground_level_delta;
                        let target_ground =
                            if elem.projection == Projection::Rigid {
                                source_ground
                                    .saturating_sub(delta_y)
                            } else {
                                elem.ground_level_delta
                            };
                        let junction_y = if parent.is_rigid() {
                            parent.base_y
                                .saturating_add(local_y)
                        } else if elem.projection
                                == Projection::Rigid
                            {
                                base_y
                                    .saturating_add(target_local_y)
                            } else {
                                // Terrain projection already
                                // sampled the junction height:
                                // base_y = height - target_local_y.
                                base_y
                                    .saturating_add(target_local_y)
                                    .saturating_add(delta_y / 2)
                            };
                        junctions[parent_idx].push(Junction {
                            source: (
                                conn_pos.0.saturating_add(dvx),
                                conn_pos.1.saturating_add(dvy),
                                conn_pos.2.saturating_add(dvz)),
                            source_ground_y: junction_y
                                .saturating_sub(local_y)
                                .saturating_add(source_ground),
                            delta_y,
                            // Horizon: the parent piece's
                            // junction names the child's
                            // projection as its destination.
                            dest_projection: elem.projection,
                        });
                        placed.push(PlacedPiece {
                            template: elem.template.clone(),
                            cx, base_y, cz, rot,
                            depth: parent.depth
                                .saturating_add(1),
                            bbox, height: mh,
                            processors: capped_processors(
                                &elem.processors),
                            projection: elem.projection,
                            ground_level_delta: target_ground,
                        });
                        collision_tops.push(candidate_top);
                        push_records(
                            &mut loot, &mut spawners,
                            placed.len() - 1, elem, cx,
                            base_y, cz, rot);
                        junctions.push(vec![Junction {
                            source: conn_pos,
                            source_ground_y: junction_y
                                .saturating_sub(target_local_y)
                                .saturating_add(target_ground),
                            delta_y: delta_y.saturating_neg(),
                            // Horizon: the child's junction
                            // names the parent's projection
                            // (rigid parent -> Rigid, else
                            // TerrainMatching).
                            dest_projection: parent.projection,
                        }]);
                        // Horizon: the placed box leaves the
                        // free space even when bounds were
                        // ignored, the pick's limit keys are
                        // counted,
                        // and the child inherits this
                        // connector's free space.
                        children_free.borrow_mut()
                            .remove(candidate);
                        // Count every limit key the pick
                        // carries (YUNG + Lithostitched);
                        // the same key twice is one
                        // placement, counted once.
                        for (slot, name) in
                            pick.names.into_iter().enumerate()
                        {
                            if let Some(name) = name {
                                if slot == 1
                                    && pick.names[0] == Some(name)
                                {
                                    continue;
                                }
                                let count = counts
                                    .entry(name).or_default();
                                *count =
                                    count.saturating_add(1);
                            }
                        }
                        queue.entry(conn.placement_priority)
                            .or_default()
                            .push_back((placed.len() - 1,
                                        capped_connectors(
                                            &elem.connectors),
                                        children_free.clone()));
                        break 'connector;
                    }
                }
            }
        }
        // Next piece: highest placement priority, FIFO within.
        current = queue.last_entry().and_then(|mut entry| {
            let item = entry.get_mut().pop_front();
            if entry.get().is_empty() {
                entry.remove();
            }
            item
        });
    }
    AssemblyOutput { pieces: placed, junctions, loot,
                     spawners }
}

/// Edge-centre connectors on all four sides of a piece, the common
/// shape for village streets/houses and ancient-city pieces.
/// `width`/`depth` are the piece's full unrotated footprint.
/// With the centre convention of `bbox_of`/`place_template`
/// (min = centre - size/2, max exclusive = min + size) the
/// east/south offset is size/2 and the west/north offset is
/// -size/2: on an odd piece that is the edge column, on an
/// even piece the first column outside it. The old
/// (size-1)/2 east/south offset point-rotated 180 degrees to
/// one column INSIDE the opposite edge, so `assemble`
/// misclassified the exterior connector of an even-sized
/// piece as nested/interior and its children starved or
/// overlapped the parent (the village failure `structures`
/// worked around with its own flush connectors; this is now
/// the same shape, so that duplicate can retire). Flush
/// placement itself is by bbox adjacency in `assemble_core`,
/// never by connector column, so no gap opens up.
pub fn edge_connectors(name: &'static str, target: &'static str,
                       width: i32, depth: i32) -> Vec<Connector> {
    [Dir::East, Dir::South, Dir::West, Dir::North]
        .into_iter()
        .map(|dir| edge_connector(name, target, dir, width, depth))
        .collect()
}

/// One edge-centre connector on a single side (a house's door side,
/// a straight street's two ends). Horizontal sides only, as
/// before: a vertical dir panics.
pub fn edge_connector(name: &'static str, target: &'static str,
                      dir: Dir, width: i32, depth: i32) -> Connector {
    // A negative size is a caller bug; clamp to the
    // centre instead of mirroring the connector onto
    // the opposite side.
    let (width, depth) = (width.max(0), depth.max(0));
    let offset = match dir {
        Dir::East => (width / 2, 0, 0),
        Dir::South => (0, 0, depth / 2),
        Dir::West => (-width / 2, 0, 0),
        Dir::North => (0, 0, -depth / 2),
        Dir::Up | Dir::Down =>
            panic!("edge_connector: {dir:?} is not a side"),
    };
    Connector::new(name, target, dir, offset)
}

/// Whether the Gravity processor drops this block (vanilla
/// gravity-affected blocks: sand, gravel, concrete powder,
/// powder snow, anvils, dragon egg, scaffolding, pointed
/// dripstone). Powder snow is a vanilla falling block
/// (`PowderSnowBlock` extends `FallingBlock`; the same
/// list `features::is_gravity` audits with) and was
/// missing here, so a Gravity-processed piece left it
/// floating where sand/gravel settled.
pub fn gravity_affected(name: &str) -> bool {
    let short = bare_name(name);
    matches!(short,
             "sand" | "red_sand" | "gravel" | "suspicious_sand"
             | "suspicious_gravel" | "powder_snow" | "anvil"
             | "chipped_anvil" | "damaged_anvil" | "dragon_egg"
             | "scaffolding" | "pointed_dripstone")
        || short.ends_with("_concrete_powder")
}

/// Whether the SeaLevelCap processor clips a block at `y`
/// (ocean-ruin pieces never poke above sea level).
pub fn sea_level_capped(y: i32, sea_level: i32) -> bool {
    y > sea_level
}

/// Apply a processor list to a Bedrock block name at a world
/// position. Deterministic per position (hash, no RNG stream), so
/// re-stamping the same piece in neighbouring chunks agrees.
/// `roll` is a caller-supplied hash in [0,1). Returns the possibly
/// replaced name. Gravity/SeaLevelCap need terrain context and are
/// handled by the stamper (see [`gravity_affected`] /
/// [`sea_level_capped`]), not here.
pub fn process_block_name<'a>(name: &'a str,
                              processors: &[Processor],
                              roll: f32) -> &'a str {
    process_block_name_ctx(
        name, &ProcessorContext::default(), processors, roll)
}

/// [`process_block_name`] with the world block at the target
/// cell, for rule processors with a location predicate
/// (Horizon `process_block` Rule arm: input, then location,
/// then position predicates; first match wins).
pub fn process_block_name_at<'a>(name: &'a str,
                                 location: Option<&str>,
                                 processors: &[Processor],
                                 roll: f32) -> &'a str {
    match location {
        None => process_block_name(name, processors, roll),
        Some(location) => process_block_name_ctx(
            name,
            &ProcessorContext { location: Some(location),
                                ..Default::default() },
            processors, roll),
    }
}

/// [`process_block_name_at`] with the full processor
/// context (world/reference/relative positions), so rule
/// position predicates test against real coordinates.
///
/// A roll outside `[0, 1)` (negative, `>= 1`, NaN,
/// infinite -- a caller hash bug, never production)
/// fires NO chance processor anywhere in the nest:
/// it is replaced by a NaN sentinel, which every
/// chance arm tests false against and which the
/// decorrelated derived rolls (`fract` of NaN) keep.
/// Before this, a NaN roll fired `Rule` (`roll >=
/// probability` is false for NaN), a negative roll
/// fired every `Mossify`/`BlockAge`/`CopperOxidize`/
/// `Pick`, and a derived roll could resurrect chance
/// processors after the first. Deterministic
/// processors (`BlackstoneReplace`, `BlockSwap`,
/// `SetBlock`, `Condition` selection, `Reference`)
/// still run. In-range rolls are untouched.
pub fn process_block_name_ctx<'a>(name: &'a str,
                                  ctx: &ProcessorContext,
                                  processors: &[Processor],
                                  roll: f32) -> &'a str {
    let roll = if (0.0..1.0).contains(&roll) {
        roll
    } else {
        f32::NAN
    };
    let mut chance_idx = 0u32;
    process_list_ctx(name, ctx, processors, roll,
                     &mut chance_idx, 0,
                     &processor_budget())
}

/// The `ApplyRandom` branch `roll` draws, or `None` when
/// no branch runs (non-positive total, or a roll outside
/// `[0, 1)` -- the NaN invalid-roll sentinel included).
/// Choice via vendored Horizon `WeightedList::sample`
/// through `live48::weighted` (same roll, same boundary
/// semantics as the old walk for rolls in [0, 1)).
/// Oversized tables (>8192 lists, total over `i32::MAX`)
/// take the vendored wide roll choice in `f64`, so
/// near-`i32::MAX` weights keep their ratios. No
/// production pool constructs ApplyRandom yet (see
/// module header).
///
/// This is the one branch choice both the name pipeline
/// and [`capped_paths_for`] run. The stamper's local
/// copy (`structures::apply_random_index`) reproduced
/// only the fallback walk, which diverges from the
/// vendored choice for large totals near roll 1 (the
/// vendored draw clamps the roll to `0.999_999` before
/// truncating `roll * total`, so weights
/// `[1_000_000, 1]` at roll `0.999_999_5` draw the
/// first branch here and the second in the walk);
/// retiring that copy onto this function makes capped
/// eligibility agree with the branch whose name
/// transforms actually ran, for every roll and table.
pub fn apply_random_index(
    lists: &[(i32, &[Processor])], roll: f32,
) -> Option<usize> {
    // First MAX_PROCESSOR_ENTRIES branches only
    // (see the const): extras past the cap are
    // not weighed or drawn, as if undeclared, so
    // the returned index names the same branch
    // in the pipeline and the capped simulation.
    let lists = capped_processor_entries(lists);
    let total = weighted_total(lists.iter().map(|(w, _)| *w));
    if total <= 0 || !(0.0..1.0).contains(&roll) {
        return None;
    }
    crate::live48::weighted::pick_index_roll32_wide_with(
        lists.len(), |i| lists[i].0.max(0), roll)
}

/// Deepest processor-list nesting any recursive walk
/// in this module follows (the top list is depth 0;
/// each `Reference`/`Condition`/`ApplyRandom` branch
/// or `Capped` delegate is one deeper). Past it the
/// walk answers neutrally instead of recursing until
/// the stack overflows: processor lists are static
/// data a datapack-shaped table could nest
/// pathologically deep, and these walks run per
/// stamped block. 128 is far past any production
/// list (a handful deep) and matches the usual
/// JSON-decoder recursion limit such data would
/// have crossed to get here.
const MAX_PROCESSOR_DEPTH: usize = 128;

/// Local ceiling for processor breadth at every
/// level (no vanilla codec field -- a processor-
/// list file bounds it there): only the first
/// this many entries of a processor list,
/// `Reference`/`ApplyRandom` sub-list table, or
/// leaf table (`Rule`/`BlockSwap`/`Pick`/
/// `BlockIgnore`/`ProtectedBlocks`/`BlockRotSet`)
/// are considered, in declaration order. The
/// element processor cap bounds only the list
/// assembly clones; these walks run per stamped
/// block through the public helpers, and the
/// depth cap bounds nesting, not breadth, so one
/// huge synthesized table multiplied per-block
/// work. Far above any production list/table
/// (a handful of entries).
const MAX_PROCESSOR_ENTRIES: usize = 256;

/// The processor entries a walk considers: the
/// first [`MAX_PROCESSOR_ENTRIES`] in declaration
/// order, at whichever breadth level `entries`
/// sits. In range this is the whole slice,
/// exactly as before.
fn capped_processor_entries<T>(entries: &[T]) -> &[T] {
    &entries[..entries.len().min(MAX_PROCESSOR_ENTRIES)]
}

/// The `ApplyRandom` branches a walk considers: the
/// capped entries with positive weight. A branch with
/// weight <= 0 is never drawn ([`apply_random_index`]:
/// zero weights never win, and a table with no
/// positive weight draws nothing), so it must not
/// ignore/protect/discard/rot/settle/gate a block, or
/// contribute a capped node, through the existence
/// walks either -- the name pipeline and
/// [`capped_paths_for`] never send a block through
/// it. Positive branches are all yielded: which one
/// a given stamp draws is unknown at those
/// boundaries, so they stay any/all-branch.
fn drawable_apply_random<'a>(
    lists: &'a [(i32, &'a [Processor])],
) -> impl Iterator<Item = &'a [Processor]> + 'a {
    capped_processor_entries(lists).iter()
        .filter(|(weight, _)| *weight > 0)
        .map(|(_, list)| *list)
}

/// Local ceiling for the total processor nodes one
/// walk visits (no vanilla codec field -- a
/// processor-list file's tree size bounds it there).
/// The depth and breadth caps alone do not bound
/// total work: processor lists are `&'static`
/// slices, so one list can be referenced many times
/// over (a DAG, not a tree) -- a `Reference` naming
/// the same sub-list 256 times, nested a few levels
/// deep, multiplies the walk exponentially while
/// every level stays inside both caps, and these
/// walks run per stamped block. Every recursive
/// processor walk in this module therefore shares
/// one budget: each list entered, each processor
/// visited and each leaf-table entry scanned
/// (`Rule`/`BlockSwap`/`Pick` rows, `BlockIgnore`/
/// `ProtectedBlocks`/`BlockRotSet` names) spends
/// one node, and past the budget the
/// walk answers with the same neutral value the
/// depth cap answers (name unchanged, keep, not
/// found, no offset, no more capped nodes), exactly
/// as if the unvisited remainder had not been
/// declared. Far above any production list (a
/// handful of processors, nested a handful deep),
/// so in-range behaviour, traversal order and RNG
/// order are unchanged.
const MAX_PROCESSOR_NODES: usize = 8192;

/// Remaining node budget of one processor walk
/// (see [`MAX_PROCESSOR_NODES`]). A `Cell` so the
/// `any`/`all`/`find_map` closures the walks are
/// written as can all spend from the one budget.
type ProcessorBudget = std::cell::Cell<usize>;

fn processor_budget() -> ProcessorBudget {
    ProcessorBudget::new(MAX_PROCESSOR_NODES)
}

/// Spend one node of `budget`; false once it is
/// spent, and the caller answers neutrally.
fn spend_processor_node(budget: &ProcessorBudget) -> bool {
    let left = budget.get();
    if left == 0 {
        return false;
    }
    budget.set(left - 1);
    true
}

/// Whether a leaf name table (`BlockIgnore` /
/// `ProtectedBlocks` / `BlockRotSet`'s rottable set)
/// contains `name` by [`bare_name`], spending one
/// budget node per entry scanned: the table scan is
/// walk work like any other, and unbudgeted it paid
/// up to [`MAX_PROCESSOR_ENTRIES`] comparisons per
/// budget node (see [`MAX_PROCESSOR_NODES`]). Past
/// the budget the answer is the neutral `false`
/// (not ignored / not protected / not rottable),
/// exactly as if the unscanned remainder had not
/// been declared; in range the scan, its order and
/// its answer are unchanged.
fn leaf_table_contains(blocks: &[&'static str], name: &str,
                       budget: &ProcessorBudget) -> bool {
    let want = bare_name(name);
    capped_processor_entries(blocks).iter().any(|b| {
        spend_processor_node(budget) && bare_name(b) == want
    })
}

fn process_list_ctx<'a>(name: &'a str,
                        ctx: &ProcessorContext,
                        processors: &[Processor],
                        roll: f32,
                        chance_idx: &mut u32,
                        depth: usize, budget: &ProcessorBudget) -> &'a str {
    if depth >= MAX_PROCESSOR_DEPTH
        || !spend_processor_node(budget)
    {
        return name;
    }
    let location = ctx.location;
    // Horizon `process_list`: processors run in turn, each
    // transforming the previous processor's output; an
    // unmapped block passes through to the next processor
    // instead of ending the list. Chance processors each
    // draw their own roll in Horizon; here the first chance
    // processor uses the caller's position roll unchanged
    // and later ones derive decorrelated rolls from it, so
    // e.g. Mossify + BlockAge are not the same coin flip.
    let mut current = name;
    for proc in capped_processor_entries(processors) {
        if !spend_processor_node(budget) {
            return current;
        }
        let roll = if *chance_idx == 0 {
            roll
        } else {
            (roll + *chance_idx as f32 * 0.618_034).fract()
        };
        if matches!(proc, Processor::Mossify(_)
                    | Processor::BlockAge(_)
                    | Processor::CopperOxidize(_)
                    | Processor::Rule(_)
                    | Processor::Pick { .. }
                    | Processor::ApplyRandom(_)) {
            *chance_idx = chance_idx.saturating_add(1);
        }
        let short = bare_name(current);
        current = match *proc {
            Processor::Mossify(chance)
                if chance.is_finite() && roll < chance => {
                match short {
                    "stone_bricks" => "minecraft:mossy_stone_bricks",
                    "cobblestone" => "minecraft:mossy_cobblestone",
                    "stone_brick_stairs" =>
                        "minecraft:mossy_stone_brick_stairs",
                    "stone_brick_slab" =>
                        "minecraft:mossy_stone_brick_slab",
                    // Bedrock double form (stamper's
                    // `type=double` rename): mossify
                    // in kind, never collapse a full
                    // block to a half slab.
                    "stone_brick_double_slab" =>
                        "minecraft:mossy_stone_brick_double_slab",
                    "stone_brick_wall" =>
                        "minecraft:mossy_stone_brick_wall",
                    // Bedrock `stone_stairs` IS
                    // cobblestone stairs (Java
                    // `stone_stairs` arrives as
                    // `normal_stone_stairs`); the
                    // Java spelling is kept for
                    // direct callers.
                    "cobblestone_stairs" | "stone_stairs" =>
                        "minecraft:mossy_cobblestone_stairs",
                    "cobblestone_slab" =>
                        "minecraft:mossy_cobblestone_slab",
                    "cobblestone_double_slab" =>
                        "minecraft:mossy_cobblestone_double_slab",
                    "cobblestone_wall" =>
                        "minecraft:mossy_cobblestone_wall",
                    _ => current,
                }
            }
            // Horizon `block_age` (processor.rs), name-level:
            // obsidian ignores mossiness (0.15 crying);
            // stone/stone_bricks/chiseled_stone_bricks and
            // the stairs tag age only on a 0.5 gate, then
            // take the mossy pair with probability
            // mossiness, else the plain/cracked pair, one
            // of the pair chosen evenly; the slabs/walls
            // tags mossify with probability mossiness and
            // no gate. Everything else (cobblestone,
            // deepslate, nether/blackstone bricks, already
            // mossy/cracked) passes through -- the old
            // local table cracked/mossified those families
            // at `roll < mossiness` and never aged stone,
            // chiseled bricks, or non-stone-brick
            // stairs/slabs/walls, none of which is
            // Horizon/vanilla. Horizon draws a fresh float
            // per decision; this boundary has the one
            // position roll, so the mossy and pair-choice
            // draws derive decorrelated rolls from it, as
            // later chance processors do. An invalid (NaN
            // sentinel) roll fails every comparison, and a
            // non-finite mossiness ages nothing but
            // obsidian, as before. Stair facing/half and
            // slab/wall state preservation are the
            // stamper's, as with every name transform here.
            Processor::BlockAge(_) if short == "obsidian" => {
                if roll < 0.15 {
                    "minecraft:crying_obsidian"
                } else {
                    current
                }
            }
            Processor::BlockAge(mossiness)
                if mossiness.is_finite() => {
                let mossy_draw = (roll + 0.618_034).fract();
                let pair_draw = (roll + 2.0 * 0.618_034).fract();
                if matches!(short, "stone_bricks" | "stone"
                            | "chiseled_stone_bricks") {
                    // `!(roll < 0.5)`, not `roll >= 0.5`:
                    // the NaN invalid-roll sentinel must
                    // fail the gate, not age the block.
                    if !(roll < 0.5) {
                        current
                    } else if mossy_draw < mossiness {
                        if pair_draw < 0.5 {
                            "minecraft:mossy_stone_bricks"
                        } else {
                            "minecraft:mossy_stone_brick_stairs"
                        }
                    } else if pair_draw < 0.5 {
                        "minecraft:cracked_stone_bricks"
                    } else {
                        "minecraft:stone_brick_stairs"
                    }
                } else if short.ends_with("_stairs") {
                    // `!(roll < 0.5)`, not `roll >= 0.5`:
                    // the NaN invalid-roll sentinel must
                    // fail the gate, not age the block.
                    if !(roll < 0.5) {
                        current
                    } else if mossy_draw < mossiness {
                        if pair_draw < 0.5 {
                            "minecraft:mossy_stone_brick_stairs"
                        } else {
                            "minecraft:mossy_stone_brick_slab"
                        }
                    } else if pair_draw < 0.5 {
                        // Horizon's `stone_slab` in
                        // its Bedrock spelling;
                        // `stone_slab` itself is
                        // not a registered block.
                        "minecraft:normal_stone_slab"
                    } else {
                        "minecraft:stone_brick_slab"
                    }
                } else if short.ends_with("_slab") {
                    // Horizon `with_props` preserves
                    // `type=double`; the Bedrock
                    // double-slab name carries it, so
                    // answer in kind instead of
                    // collapsing to the single slab.
                    if roll < mossiness {
                        if short.ends_with("_double_slab")
                            || short.ends_with(
                                "double_cut_copper_slab")
                        {
                            "minecraft:mossy_stone_brick_double_slab"
                        } else {
                            "minecraft:mossy_stone_brick_slab"
                        }
                    } else {
                        current
                    }
                } else if short.ends_with("_wall") {
                    if roll < mossiness {
                        "minecraft:mossy_stone_brick_wall"
                    } else {
                        current
                    }
                } else {
                    current
                }
            }
            // BlackstoneReplaceProcessor's block map, adapted from
            // Horizon `processor.rs::blackstone` (LGPL-3.0-or-later)
            // with Bedrock names (chain is `chain`, not Horizon's
            // `iron_chain`, in the 1.21.50 registry; Bedrock
            // `stone_stairs` is cobblestone stairs and Java
            // `stone_stairs` arrives as `normal_stone_stairs`).
            Processor::BlackstoneReplace => {
                match short {
                    "cobblestone" | "mossy_cobblestone" =>
                        "minecraft:blackstone",
                    "stone" => "minecraft:polished_blackstone",
                    "stone_bricks" | "mossy_stone_bricks" =>
                        "minecraft:polished_blackstone_bricks",
                    "cobblestone_stairs" | "stone_stairs"
                    | "mossy_cobblestone_stairs" =>
                        "minecraft:blackstone_stairs",
                    "normal_stone_stairs" =>
                        "minecraft:polished_blackstone_stairs",
                    "stone_brick_stairs" | "mossy_stone_brick_stairs" =>
                        "minecraft:polished_blackstone_brick_stairs",
                    "cobblestone_slab" | "mossy_cobblestone_slab" =>
                        "minecraft:blackstone_slab",
                    // Bedrock double forms (stamper's
                    // `type=double` rename; registered
                    // in `data/block_registry.txt`):
                    // replace in kind instead of
                    // passing the double through.
                    "cobblestone_double_slab"
                    | "mossy_cobblestone_double_slab" =>
                        "minecraft:blackstone_double_slab",
                    // `normal_stone_slab` is the
                    // Bedrock spelling of Horizon's
                    // `stone_slab` arm.
                    "smooth_stone_slab" | "stone_slab"
                    | "normal_stone_slab" =>
                        "minecraft:polished_blackstone_slab",
                    "smooth_stone_double_slab"
                    | "normal_stone_double_slab" =>
                        "minecraft:polished_blackstone_double_slab",
                    "stone_brick_slab" | "mossy_stone_brick_slab" =>
                        "minecraft:polished_blackstone_brick_slab",
                    "stone_brick_double_slab"
                    | "mossy_stone_brick_double_slab" =>
                        "minecraft:polished_blackstone_brick_double_slab",
                    "stone_brick_wall" | "mossy_stone_brick_wall" =>
                        "minecraft:polished_blackstone_brick_wall",
                    "cobblestone_wall" | "mossy_cobblestone_wall" =>
                        "minecraft:blackstone_wall",
                    "chiseled_stone_bricks" =>
                        "minecraft:chiseled_polished_blackstone",
                    "cracked_stone_bricks" =>
                        "minecraft:cracked_polished_blackstone_bricks",
                    "iron_bars" => "minecraft:chain",
                    _ => current,
                }
            }
            Processor::CopperOxidize(chance)
                if chance.is_finite() && roll < chance => {
                // One oxidation stage; waxed stays waxed at
                // its stage (vanilla waxing stops ageing).
                if short.starts_with("waxed_") {
                    current
                } else {
                match short {
                    "copper_block" => "minecraft:exposed_copper",
                    "exposed_copper" => "minecraft:weathered_copper",
                    "weathered_copper" => "minecraft:oxidized_copper",
                    "cut_copper" => "minecraft:exposed_cut_copper",
                    "exposed_cut_copper" =>
                        "minecraft:weathered_cut_copper",
                    "weathered_cut_copper" =>
                        "minecraft:oxidized_cut_copper",
                    "cut_copper_slab" =>
                        "minecraft:exposed_cut_copper_slab",
                    "exposed_cut_copper_slab" =>
                        "minecraft:weathered_cut_copper_slab",
                    "weathered_cut_copper_slab" =>
                        "minecraft:oxidized_cut_copper_slab",
                    // Bedrock double slabs put `double_`
                    // mid-name (`structures` java_to_bedrock
                    // naming, registry-checked there): a
                    // template `type=double` cut-copper slab
                    // reaches this processor already renamed,
                    // so without these arms it never aged
                    // while its single-slab neighbours did.
                    // Waxed doubles start `waxed_` and pass
                    // through above, as waxed singles do.
                    "double_cut_copper_slab" =>
                        "minecraft:exposed_double_cut_copper_slab",
                    "exposed_double_cut_copper_slab" =>
                        "minecraft:weathered_double_cut_copper_slab",
                    "weathered_double_cut_copper_slab" =>
                        "minecraft:oxidized_double_cut_copper_slab",
                    "cut_copper_stairs" =>
                        "minecraft:exposed_cut_copper_stairs",
                    "exposed_cut_copper_stairs" =>
                        "minecraft:weathered_cut_copper_stairs",
                    "weathered_cut_copper_stairs" =>
                        "minecraft:oxidized_cut_copper_stairs",
                    "chiseled_copper" =>
                        "minecraft:exposed_chiseled_copper",
                    "exposed_chiseled_copper" =>
                        "minecraft:weathered_chiseled_copper",
                    "weathered_chiseled_copper" =>
                        "minecraft:oxidized_chiseled_copper",
                    "copper_grate" => "minecraft:exposed_copper_grate",
                    "exposed_copper_grate" =>
                        "minecraft:weathered_copper_grate",
                    "weathered_copper_grate" =>
                        "minecraft:oxidized_copper_grate",
                    "copper_bulb" => "minecraft:exposed_copper_bulb",
                    "exposed_copper_bulb" =>
                        "minecraft:weathered_copper_bulb",
                    "weathered_copper_bulb" =>
                        "minecraft:oxidized_copper_bulb",
                    "copper_door" => "minecraft:exposed_copper_door",
                    "exposed_copper_door" =>
                        "minecraft:weathered_copper_door",
                    "weathered_copper_door" =>
                        "minecraft:oxidized_copper_door",
                    "copper_trapdoor" =>
                        "minecraft:exposed_copper_trapdoor",
                    "exposed_copper_trapdoor" =>
                        "minecraft:weathered_copper_trapdoor",
                    "weathered_copper_trapdoor" =>
                        "minecraft:oxidized_copper_trapdoor",
                    _ => current,
                }
                }
            }
            Processor::Rule(rules) => {
                let mut out = current;
                for rule in capped_processor_entries(rules)
                    .iter() {
                    // One budget node per table entry
                    // scanned (see `leaf_table_contains`):
                    // past the budget no rule fires.
                    if !spend_processor_node(budget) {
                        break;
                    }
                    // `!(roll < p)`, not `roll >= p`: a NaN
                    // probability (or the NaN invalid-roll
                    // sentinel) must skip the rule, where
                    // `>=` let it fire. Identical for
                    // finite roll/probability.
                    if bare_name(rule.input) != short
                        || !rule.probability.is_finite()
                        || !(roll < rule.probability) {
                        continue;
                    }
                    if let Some(want) = rule.location {
                        match location {
                            Some(have)
                                if bare_name(want)
                                    == bare_name(have) => {}
                            _ => continue,
                        }
                    }
                    if !rule.pos.test(ctx.relative, ctx.world,
                                      ctx.reference, roll) {
                        continue;
                    }
                    out = rule.output;
                    break;
                }
                out
            }
            Processor::BlockSwap(pairs) => {
                let mut out = current;
                for (from, to) in
                    capped_processor_entries(pairs).iter() {
                    if !spend_processor_node(budget) {
                        break;
                    }
                    if bare_name(from) == short {
                        out = to;
                        break;
                    }
                }
                out
            }
            Processor::Pick { block, picks, default, redraw } => {
                if bare_name(block) != short {
                    current
                } else {
                    let mut out = default.unwrap_or(current);
                    for (i, &(threshold, picked)) in
                        capped_processor_entries(picks)
                            .iter().enumerate()
                    {
                        if !spend_processor_node(budget) {
                            break;
                        }
                        let draw = if redraw && i > 0 {
                            (roll + i as f32 * 0.618_034).fract()
                        } else {
                            roll
                        };
                        if threshold.is_finite()
                            && draw < threshold {
                            out = picked;
                            break;
                        }
                    }
                    out
                }
            }
            Processor::SetBlock(block) => block,
            Processor::Condition { block, then, otherwise } => {
                let list = if bare_name(block) == short {
                    then
                } else {
                    otherwise
                };
                process_list_ctx(current, ctx, list, roll,
                                 chance_idx, depth + 1, budget)
            }
            Processor::ApplyRandom(lists) => {
                // The branch choice itself lives in
                // [`apply_random_index`], shared with the
                // capped-eligibility simulation
                // ([`capped_paths_for`]) so the two can
                // never draw different branches.
                match apply_random_index(lists, roll) {
                    Some(at) => process_list_ctx(
                        current, ctx, lists[at].1, roll,
                        chance_idx, depth + 1, budget),
                    None => current,
                }
            }
            Processor::Reference(lists) => {
                let mut out = current;
                for list in capped_processor_entries(lists)
                    .iter()
                {
                    out = process_list_ctx(out, ctx, list, roll,
                                           chance_idx,
                                           depth + 1, budget);
                }
                out
            }
            // Capped is a whole-piece post-pass (Horizon
            // `process_block` passes it through; see
            // [`apply_capped`]). BlockRot / BlockRotSet /
            // Gravity / GravityOffset / SeaLevelCap /
            // BlockIgnore / ProtectedBlocks /
            // JigsawReplacement / LavaSubmerged /
            // DiscardInput / FloodAir need
            // placement context (skip / move / clip / world
            // block / Y), handled by the stamper via the
            // helpers below.
            _ => current,
        };
    }
    current
}

// ---------------------------------------------------------------------------
// BH-lane8 (2026-12-15): Horizon structure machinery harmonised to
// Bedrock. Sources read as text: horizon-rust
// crates/horizon-world/src/worldgen/structure/{jigsaw.rs,
// processor.rs, enhanced_terrain.rs, start_checks.rs} and
// structure_terrain.rs (LGPL-3.0-or-later, see NOTICE.md). Java/
// datapack shapes (NBT final_state, holder sets, density kernels)
// are adapted to static tables / pure functions here; not a
// verbatim transplant.
// ---------------------------------------------------------------------------

fn bare_name(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

/// Whether any processor drops this template block outright
/// (vanilla `block_ignore`; Horizon `Processor::BlockIgnore`).
pub fn processor_ignores(name: &str, processors: &[Processor]) -> bool {
    processor_ignores_at(name, processors, 0,
                         &processor_budget(), false)
}

fn processor_ignores_at(name: &str, processors: &[Processor],
                        depth: usize, budget: &ProcessorBudget,
                        dead: bool) -> bool {
    if depth >= MAX_PROCESSOR_DEPTH
        || !spend_processor_node(budget)
    {
        return false;
    }
    capped_processor_entries(processors).iter().any(|p| spend_processor_node(budget)
        && match *p {
        Processor::BlockIgnore(blocks) => !dead
            && leaf_table_contains(blocks, name, budget),
        Processor::Reference(lists) =>
            capped_processor_entries(lists).iter().any(|l| {
                processor_ignores_at(name, l, depth + 1, budget, dead)
            }),
        // Horizon `Condition` tests the template block, which
        // this helper has: only the selected branch can ignore
        // it. (Any-branch here skipped blocks whose selected
        // branch never ignored them.) ApplyRandom/Capped below
        // stay any-branch: the drawn list / cap state is not
        // known at this boundary, so they stay conservative.
        Processor::Condition { block, then, otherwise } =>
            processor_ignores_at(name,
                if bare_name(block) == bare_name(name) {
                    then
                } else {
                    otherwise
                }, depth + 1, budget, dead),
        Processor::ApplyRandom(lists) =>
            drawable_apply_random(lists).any(|l| {
                processor_ignores_at(name, l, depth + 1, budget, dead)
            }),
        Processor::Capped { limit, delegate } =>
            processor_ignores_at(name, delegate, depth + 1, budget, limit == 0),
        _ => false,
    })
}

/// Whether any processor protects this existing world block from
/// being overwritten (vanilla `protected_blocks`; Horizon
/// `Processor::Protected`).
pub fn processor_protects(existing: &str,
                          processors: &[Processor]) -> bool {
    processor_protects_at(existing, processors, 0,
                          &processor_budget(), false)
}

fn processor_protects_at(existing: &str,
                         processors: &[Processor],
                         depth: usize, budget: &ProcessorBudget,
                         dead: bool) -> bool {
    if depth >= MAX_PROCESSOR_DEPTH
        || !spend_processor_node(budget)
    {
        return false;
    }
    capped_processor_entries(processors).iter().any(|p| spend_processor_node(budget)
        && match *p {
        Processor::ProtectedBlocks(blocks) => !dead
            && leaf_table_contains(blocks, existing, budget),
        Processor::Reference(lists) =>
            capped_processor_entries(lists).iter().any(|l| {
                processor_protects_at(existing, l, depth + 1, budget, dead)
            }),
        Processor::Condition { then, otherwise, .. } =>
            processor_protects_at(existing, then, depth + 1, budget, dead)
                || processor_protects_at(
                    existing, otherwise, depth + 1, budget, dead),
        Processor::ApplyRandom(lists) =>
            drawable_apply_random(lists).any(|l| {
                processor_protects_at(existing, l, depth + 1, budget, dead)
            }),
        Processor::Capped { limit, delegate } =>
            processor_protects_at(existing, delegate, depth + 1, budget, limit == 0),
        _ => false,
    })
}

/// Whether any processor discards the template block,
/// keeping the world block (`lithostitched:discard_input`;
/// Horizon `Processor::DiscardInput`).
pub fn processor_discards(processors: &[Processor]) -> bool {
    processor_discards_at(processors, 0,
                          &processor_budget(), false)
}

fn processor_discards_at(processors: &[Processor],
                         depth: usize, budget: &ProcessorBudget,
                         dead: bool) -> bool {
    if depth >= MAX_PROCESSOR_DEPTH
        || !spend_processor_node(budget)
    {
        return false;
    }
    capped_processor_entries(processors).iter().any(|p| spend_processor_node(budget)
        && match *p {
        Processor::DiscardInput => !dead,
        Processor::Reference(lists) =>
            capped_processor_entries(lists).iter().any(|l| {
                processor_discards_at(l, depth + 1, budget, dead)
            }),
        Processor::Condition { then, otherwise, .. } =>
            processor_discards_at(then, depth + 1, budget, dead)
                || processor_discards_at(otherwise, depth + 1, budget, dead),
        Processor::ApplyRandom(lists) =>
            drawable_apply_random(lists).any(|l| {
                processor_discards_at(l, depth + 1, budget, dead)
            }),
        Processor::Capped { limit, delegate } =>
            processor_discards_at(delegate, depth + 1, budget, limit == 0),
        _ => false,
    })
}

/// One `block_rot` leaf: the block keeps when the
/// position roll is <= integrity. A roll outside
/// `[0, 1]` (negative, `> 1`, NaN, infinite -- a
/// caller hash bug) never keeps, and neither does a
/// NaN or infinite integrity: before this a
/// negative roll kept
/// every block even at integrity 0. Roll exactly 1
/// at integrity 1 still keeps (the `<=` contract);
/// in-range rolls are untouched.
fn rot_keeps(integrity: f32, roll: f32) -> bool {
    (0.0..=1.0).contains(&roll)
        && integrity.is_finite() && roll <= integrity
}

/// Whether every `block_rot` in the list keeps this block
/// (Horizon `Processor::BlockRot`: a block outside the
/// rottable set always keeps; a candidate keeps when the
/// position roll is <= integrity). No block_rot = keep.
pub fn block_rot_keeps(name: &str, processors: &[Processor],
                       roll: f32) -> bool {
    block_rot_keeps_at(name, processors, roll, 0,
                       &processor_budget(), false)
}

fn block_rot_keeps_at(name: &str, processors: &[Processor],
                      roll: f32, depth: usize, budget: &ProcessorBudget,
                      dead: bool) -> bool {
    if depth >= MAX_PROCESSOR_DEPTH
        || !spend_processor_node(budget)
    {
        return true;
    }
    capped_processor_entries(processors).iter().all(|p| !spend_processor_node(budget)
        || match *p {
        Processor::BlockRot(integrity) =>
            dead || rot_keeps(integrity, roll),
        Processor::BlockRotSet { rottable, integrity } =>
            dead || !leaf_table_contains(rottable, name, budget)
                || rot_keeps(integrity, roll),
        Processor::Reference(lists) =>
            capped_processor_entries(lists).iter().all(|l| {
                block_rot_keeps_at(name, l, roll, depth + 1, budget, dead)
            }),
        Processor::Condition { block, then, otherwise } =>
            block_rot_keeps_at(name,
                            if bare_name(block) == bare_name(name) {
                                then
                            } else {
                                otherwise
                            }, roll, depth + 1, budget, dead),
        // Nested block_rot was invisible here (kept every
        // block): every block_rot in the tree must keep it,
        // per this helper's contract. ApplyRandom's drawn
        // list and Capped's cap state are unknown at this
        // boundary, so all their lists are checked.
        Processor::ApplyRandom(lists) =>
            drawable_apply_random(lists).all(|l| {
                block_rot_keeps_at(name, l, roll, depth + 1, budget, dead)
            }),
        Processor::Capped { limit, delegate } =>
            block_rot_keeps_at(name, delegate, roll, depth + 1, budget, limit == 0),
        _ => true,
    })
}

/// The gravity processor's heightmap offset, if the list
/// has one (Horizon `Processor::Gravity { offset, .. }`;
/// plain [`Processor::Gravity`] is offset 0).
pub fn gravity_offset(processors: &[Processor]) -> Option<i32> {
    gravity_offset_at(processors, 0,
                      &processor_budget(), false)
}

fn gravity_offset_at(processors: &[Processor],
                     depth: usize, budget: &ProcessorBudget,
                     dead: bool) -> Option<i32> {
    if depth >= MAX_PROCESSOR_DEPTH
        || !spend_processor_node(budget)
    {
        return None;
    }
    capped_processor_entries(processors).iter().find_map(|p| {
        if !spend_processor_node(budget) {
            return None;
        }
        match *p {
        Processor::Gravity =>
            if dead { None } else { Some(0) },
        Processor::GravityOffset(offset) =>
            if dead { None } else { Some(offset) },
        Processor::Reference(lists) =>
            capped_processor_entries(lists).iter().find_map(|l| {
                gravity_offset_at(l, depth + 1, budget, dead)
            }),
        // Nested gravity (condition/random/capped) counts:
        // the stamper gates its column map on a gravity
        // processor existing, and a nested one was missed.
        Processor::Condition { then, otherwise, .. } =>
            gravity_offset_at(then, depth + 1, budget, dead)
                .or_else(|| gravity_offset_at(otherwise, depth + 1, budget, dead)),
        Processor::ApplyRandom(lists) =>
            drawable_apply_random(lists).find_map(|l| {
                gravity_offset_at(l, depth + 1, budget, dead)
            }),
        Processor::Capped { limit, delegate } =>
            gravity_offset_at(delegate, depth + 1, budget, limit == 0),
        _ => None,
        }
    })
}

/// Whether a `Condition` on `block` selects its `then`
/// branch for a template block named `name`, under the
/// stamper's name test: the short name after the last
/// `:` must match, whatever the namespace on either
/// side (`foo:sand`, `sand` and `minecraft:sand` all
/// select each other). This is deliberately NOT
/// [`bare_name`] (which strips only `minecraft:`): the
/// capped-stopping helpers below are exact drop-ins for
/// the `structures` local walks, whose `Condition`
/// selection is namespace-insensitive, and retiring
/// those walks must not change which branch a block
/// takes. (The rottable-set leaf test inside
/// [`block_rot_keeps_capped_stopping`] stays
/// `bare_name`, as the stamper already harmonised it
/// onto [`block_rot_keeps`].)
fn condition_selects(block: &str, name: &str) -> bool {
    fn short(name: &str) -> &str {
        name.rsplit(':').next().unwrap_or(name)
    }
    short(block) == short(name)
}

/// Name-aware, capped-stopping [`block_rot_keeps`]: the
/// per-block-pass rot check the stamper runs. Exact
/// replacement for `structures::block_rot_keeps_local`
/// (same arguments, same result in range -- see
/// [`MAX_PROCESSOR_ENTRIES`]), so
/// that duplicate can retire whole:
///
/// * `BlockRot` / `BlockRotSet` leaves decide as in
///   [`block_rot_keeps`] (roll <= integrity; a block
///   outside the rottable set always keeps, rottable
///   names compared by [`bare_name`]).
/// * `Reference` lists are all checked, in order.
/// * `Condition` follows only the branch `name`
///   selects ([`condition_selects`]).
/// * `ApplyRandom` checks every drawable branch (the drawn list
///   is unknown at this boundary, so every branch's
///   rot must keep the block -- the stamper's existing
///   over-approximation, kept, not weakened).
/// * `Capped` stops the walk: its delegate is NOT
///   checked here, because the stamper's capped
///   post-pass re-evaluates the delegate, rot included,
///   under the cap. Recursing here (as
///   [`block_rot_keeps`] does) would rot every block a
///   capped rot can reach in the per-block pass and
///   the cap would cap nothing. Rot processors outside
///   the `Capped`, before or after it, still apply.
pub fn block_rot_keeps_capped_stopping(
    name: &str, processors: &[Processor], roll: f32,
) -> bool {
    block_rot_keeps_capped_stopping_at(
        name, processors, roll, 0, &processor_budget())
}

fn block_rot_keeps_capped_stopping_at(
    name: &str, processors: &[Processor], roll: f32,
    depth: usize, budget: &ProcessorBudget,
) -> bool {
    if depth >= MAX_PROCESSOR_DEPTH
        || !spend_processor_node(budget)
    {
        return true;
    }
    capped_processor_entries(processors).iter().all(|p| !spend_processor_node(budget)
        || match *p {
        Processor::BlockRot(integrity) =>
            rot_keeps(integrity, roll),
        Processor::BlockRotSet { rottable, integrity } =>
            !leaf_table_contains(rottable, name, budget)
                || rot_keeps(integrity, roll),
        Processor::Reference(lists) => capped_processor_entries(lists).iter().all(|l| {
            block_rot_keeps_capped_stopping_at(
                name, l, roll, depth + 1, budget)
        }),
        Processor::Condition { block, then, otherwise } =>
            block_rot_keeps_capped_stopping_at(
                name,
                if condition_selects(block, name) {
                    then
                } else {
                    otherwise
                },
                roll, depth + 1, budget),
        Processor::ApplyRandom(lists) =>
            drawable_apply_random(lists).all(|l| {
                block_rot_keeps_capped_stopping_at(
                    name, l, roll, depth + 1, budget)
            }),
        // Capped (and every non-rot processor): keep.
        // The capped post-pass owns the delegate.
        _ => true,
    })
}

/// Name-aware, capped-stopping [`gravity_offset`]: the
/// gravity offset for this block in the per-block pass.
/// Exact replacement for
/// `structures::processor_gravity_offset(processors,
/// name)` -- note the argument order flips to this
/// module's name-first convention; the result is the
/// same in range (see [`MAX_PROCESSOR_ENTRIES`]), so
/// that duplicate can retire
/// whole:
///
/// * The first `Gravity` (offset 0) / `GravityOffset`
///   reached wins, in list order.
/// * `Reference` lists are searched in order.
/// * `Condition` follows only the branch `name`
///   selects ([`condition_selects`]); gravity in the
///   branch this block does not select does not settle
///   it (the name-less [`gravity_offset`] checks both).
///   If the selected branch has no gravity, the search
///   continues with the processors after the
///   `Condition`.
/// * `ApplyRandom` searches every drawable branch in order (the
///   stamper's existing over-approximation, kept).
/// * `Capped` stops the walk: gravity inside a capped
///   delegate does not leak into the per-block pass
///   (uncapped settling) or double-settle from an
///   inner capped in the delegate post-pass; the
///   capped post-pass re-evaluates it under the cap.
///   Gravity outside the `Capped`, before or after it,
///   is still found.
pub fn gravity_offset_for_capped_stopping(
    name: &str, processors: &[Processor],
) -> Option<i32> {
    gravity_offset_for_capped_stopping_at(
        name, processors, 0, &processor_budget())
}

fn gravity_offset_for_capped_stopping_at(
    name: &str, processors: &[Processor], depth: usize, budget: &ProcessorBudget,
) -> Option<i32> {
    if depth >= MAX_PROCESSOR_DEPTH
        || !spend_processor_node(budget)
    {
        return None;
    }
    capped_processor_entries(processors).iter().find_map(|p| {
        if !spend_processor_node(budget) {
            return None;
        }
        match *p {
        Processor::Gravity => Some(0),
        Processor::GravityOffset(offset) => Some(offset),
        Processor::Reference(lists) => capped_processor_entries(lists).iter()
            .find_map(|l| {
                gravity_offset_for_capped_stopping_at(
                    name, l, depth + 1, budget)
            }),
        Processor::Condition { block, then, otherwise } =>
            gravity_offset_for_capped_stopping_at(
                name,
                if condition_selects(block, name) {
                    then
                } else {
                    otherwise
                }, depth + 1, budget),
        Processor::ApplyRandom(lists) =>
            drawable_apply_random(lists).find_map(|l| {
                gravity_offset_for_capped_stopping_at(
                    name, l, depth + 1, budget)
            }),
        // Capped (and every non-gravity processor): no
        // offset here. The capped post-pass owns the
        // delegate.
        _ => None,
        }
    })
}

/// Name-aware, capped-stopping existence walk: does
/// any leaf processor reachable for a template block
/// named `name` satisfy `want`? Exact replacement for
/// the stamper's `structures::processor_any(processors,
/// name, want)` (argument order flips to this module's
/// name-first convention; same result in range --
/// see [`MAX_PROCESSOR_ENTRIES`]), so that
/// duplicate can retire whole. It is
/// the traversal the stamper's per-block gates run --
/// `BlockIgnore` / `ProtectedBlocks` / `DiscardInput`
/// / `SeaLevelCap` / `LavaSubmerged` / `FloodAir`:
///
/// * `Reference` lists are all searched.
/// * `Condition` follows only the branch `name`
///   selects ([`condition_selects`], the stamper's
///   namespace-insensitive short-name test); with no
///   name (`None`) both branches are searched.
/// * `ApplyRandom` searches every drawable branch (the drawn
///   list is unknown at this boundary).
/// * `Capped` stops the walk: a gate inside a capped
///   delegate does not apply uncapped in the
///   per-block pass; the capped post-pass
///   re-evaluates the delegate under its cap. The
///   older [`processor_ignores`] /
///   [`processor_protects`] / [`processor_discards`]
///   recurse into `Capped` (and compare leaf names by
///   [`bare_name`], not the stamper's short name), so
///   wiring those into the per-block pass would
///   ignore/protect/discard every block a capped
///   delegate can reach and the cap would cap
///   nothing -- use this walk there instead.
/// * `want` is only ever called on leaf processors,
///   never on `Reference` / `Condition` /
///   `ApplyRandom` / `Capped` themselves.
pub fn processor_any_capped_stopping(
    name: Option<&str>, processors: &[Processor],
    want: &dyn Fn(&Processor) -> bool,
) -> bool {
    processor_any_capped_stopping_at(
        name, processors, want, 0, &processor_budget())
}

fn processor_any_capped_stopping_at(
    name: Option<&str>, processors: &[Processor],
    want: &dyn Fn(&Processor) -> bool, depth: usize, budget: &ProcessorBudget,
) -> bool {
    if depth >= MAX_PROCESSOR_DEPTH
        || !spend_processor_node(budget)
    {
        return false;
    }
    capped_processor_entries(processors).iter().any(|p| spend_processor_node(budget)
        && match *p {
        Processor::Reference(lists) => capped_processor_entries(lists).iter()
            .any(|l| processor_any_capped_stopping_at(
                name, l, want, depth + 1, budget)),
        Processor::Condition { block, then, otherwise } =>
            match name {
                Some(n) => processor_any_capped_stopping_at(
                    name,
                    if condition_selects(block, n) {
                        then
                    } else {
                        otherwise
                    },
                    want, depth + 1, budget),
                None => processor_any_capped_stopping_at(
                            name, then, want, depth + 1, budget)
                    || processor_any_capped_stopping_at(
                            name, otherwise, want, depth + 1, budget),
            },
        Processor::ApplyRandom(lists) =>
            drawable_apply_random(lists).any(|l| {
                processor_any_capped_stopping_at(
                    name, l, want, depth + 1, budget)
            }),
        // Capped stops the walk (see above).
        Processor::Capped { .. } => false,
        ref leaf => want(leaf),
    })
}

/// One step of a [`CappedPath`]: where a `Capped`
/// processor sits in a piece's processor list, so the
/// per-stamp simulation ([`capped_paths_for`]) and the
/// collector ([`collect_capped`]) name the same
/// occurrence even when the same delegate list is
/// reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CappedPathStep {
    /// Index within the current processor list.
    Proc(usize),
    /// `Reference` sub-list index.
    Reference(usize),
    /// `Condition` branch taken (`true` = then).
    Condition(bool),
    /// `ApplyRandom` branch index.
    ApplyRandom(usize),
    /// Inside another capped processor's delegate.
    Delegate,
}

/// Occurrence path of one `Capped` processor (see
/// [`CappedPathStep`]).
pub type CappedPath = Vec<CappedPathStep>;

/// A `Capped` processor found in a piece's list, with
/// the path that identifies this occurrence.
#[derive(Clone, Debug, PartialEq)]
pub struct CappedNode<'a> {
    pub limit: u32,
    pub delegate: &'a [Processor],
    pub path: CappedPath,
}

/// Every positive-limit `Capped` processor in the list
/// (a limit-0 capped changes nothing and is not
/// collected, though inner capped nodes in its delegate
/// are), in list order,
/// through `Reference` / `Condition` / `ApplyRandom`
/// nesting and inside another capped delegate (the
/// outer cap bounds the outer delegate's changes, the
/// inner capped is its own whole-piece post-pass).
/// Which stamps each node may touch is decided per
/// stamp by [`capped_paths_for`], not here.
///
/// Exact replacement for the stamper's
/// `structures::collect_capped` in range (see
/// [`MAX_PROCESSOR_ENTRIES`]; same traversal order,
/// same occurrence paths, same nodes), so that
/// duplicate can retire whole; the types above are the
/// stamper's `CappedPathStep` / `CappedPath` /
/// `CappedNode` with public fields.
pub fn collect_capped<'a>(
    processors: &'a [Processor],
    out: &mut Vec<CappedNode<'a>>,
) {
    // One shared occurrence-path buffer for the
    // whole walk (see `collect_capped_at`).
    let mut path = Vec::new();
    collect_capped_at(processors, &mut path, out, 0,
                      &processor_budget());
}

fn collect_capped_at<'a>(
    processors: &'a [Processor],
    path: &mut Vec<CappedPathStep>,
    out: &mut Vec<CappedNode<'a>>,
    depth: usize, budget: &ProcessorBudget,
) {
    if depth >= MAX_PROCESSOR_DEPTH
        || !spend_processor_node(budget)
    {
        return;
    }
    for (i, proc) in capped_processor_entries(processors).iter().enumerate() {
        if !spend_processor_node(budget) {
            return;
        }
        // The occurrence path lives in one shared
        // buffer, pushed before descending into a
        // container and popped on the way back, and
        // cloned only where a node is recorded: a
        // leaf's path is never recorded, and cloning
        // the whole prefix for every container (and
        // every Reference/Condition/ApplyRandom
        // branch of it) was a heap allocation per
        // container. The recorded paths, traversal
        // order and budget spending are unchanged;
        // every push is popped after its recursion
        // returns, budget-exhausted or not, so a
        // sibling always sees its own prefix.
        match *proc {
            Processor::Capped { limit, delegate } => {
                path.push(CappedPathStep::Proc(i));
                // A limit-0 capped changes nothing
                // (`apply_capped` returns at once), so
                // the dead occurrence is not carried
                // into the post-pass; its delegate is
                // still searched below, as an inner
                // capped is its own post-pass.
                if limit > 0 {
                    out.push(CappedNode {
                        limit,
                        delegate:
                            capped_processor_entries(delegate),
                        path: path.clone(),
                    });
                }
                path.push(CappedPathStep::Delegate);
                collect_capped_at(delegate, path, out,
                                  depth + 1, budget);
                path.pop();
                path.pop();
            }
            Processor::Reference(lists) => {
                path.push(CappedPathStep::Proc(i));
                for (j, list) in capped_processor_entries(lists).iter().enumerate() {
                    path.push(CappedPathStep::Reference(j));
                    collect_capped_at(list, path, out,
                                      depth + 1, budget);
                    path.pop();
                }
                path.pop();
            }
            Processor::Condition { then, otherwise, .. } => {
                path.push(CappedPathStep::Proc(i));
                for (branch, then_branch) in
                    [(then, true), (otherwise, false)]
                {
                    path.push(
                        CappedPathStep::Condition(then_branch));
                    collect_capped_at(branch, path, out,
                                      depth + 1, budget);
                    path.pop();
                }
                path.pop();
            }
            Processor::ApplyRandom(lists) => {
                path.push(CappedPathStep::Proc(i));
                for (j, (weight, list)) in capped_processor_entries(lists).iter().enumerate() {
                    // A weight <= 0 branch is never
                    // drawn, so its capped nodes are
                    // never eligible (`capped_paths_for`
                    // never records them); collecting
                    // them only made the post-pass
                    // carry dead occurrences. Indices
                    // stay the declared ones.
                    if *weight <= 0 {
                        continue;
                    }
                    path.push(CappedPathStep::ApplyRandom(j));
                    collect_capped_at(list, path, out,
                                      depth + 1, budget);
                    path.pop();
                }
                path.pop();
            }
            _ => {}
        }
    }
}

/// The capped occurrences one stamp reaches, simulated
/// exactly as the name pipeline
/// ([`process_block_name_ctx`]) walks the list for
/// that stamp: the block name evolves processor by
/// processor (leaf transforms delegate to
/// [`process_block_name_ctx`] on single-processor
/// slices), `Condition` selects by the name at that
/// point (the pipeline's `bare_name` test),
/// chance processors (`Mossify` / `BlockAge` /
/// `CopperOxidize` / `Rule` / `Pick` / `ApplyRandom`)
/// advance the shared chance counter so a later
/// `ApplyRandom` draws with the pipeline's
/// decorrelated derived roll, and a nested
/// `ApplyRandom` recurses on its own drawn roll as the
/// new base, as the pipeline does. Computed in the
/// per-block pass, before any capped post-pass
/// mutation, so one capped delegate's rename cannot
/// feed the next capped's eligibility. `entry_name`
/// is the name entering the pipeline (after
/// lava-submerged / flood-air, before name transforms
/// and before Bedrock name resolution, matching what
/// the pipeline itself sees). A capped inside another
/// capped delegate is recorded from an isolated
/// simulation of the delegate starting at the outer
/// capped's name/counter state: the delegate does not
/// run in the per-block pass, so its renames and
/// chance draws must not leak into the processors
/// after the outer capped. Limit: the inner capped
/// still runs as its own post-pass even if the outer
/// cap is 0 or exhausted before reaching the stamp
/// (the documented extension over Horizon, which only
/// post-passes top-level capped processors).
///
/// Replacement for the stamper's
/// `structures::capped_paths_for` / `capped_walk` /
/// `apply_random_index` / `capped_bare_name`, with two
/// pipeline-agreement fixes over that copy, neither of
/// which any production pool can reach today (none
/// constructs `Capped` / `Condition` / `ApplyRandom`):
/// `Condition` and `Reference` branches recurse on the
/// container's own derived roll as their base -- as
/// `process_list_ctx` passes it -- where the stamper
/// copy passed the list's base roll, so a chance
/// processor before the container made the simulation
/// draw a different branch (and evolve a different
/// name) than the pipeline; and the `ApplyRandom`
/// branch is [`apply_random_index`], the pipeline's
/// own choice, where the copy's fallback-only walk
/// diverges for large totals near roll 1 (see there).
/// Everywhere else the simulation is the stamper's,
/// step for step.
pub fn capped_paths_for(
    entry_name: &str,
    ctx: &ProcessorContext,
    processors: &[Processor],
    roll: f32,
) -> Vec<CappedPath> {
    // The pipeline's invalid-roll sentinel: no chance
    // processor fires, deterministic processors still
    // run.
    let base_roll = if (0.0..1.0).contains(&roll) {
        roll
    } else {
        f32::NAN
    };
    // Borrowed, never copied: the evolving name is
    // always the entry name or a processor's
    // `&'static` replacement (see module note).
    let mut current = entry_name;
    let mut chance_idx = 0u32;
    let mut out = Vec::new();
    // One shared occurrence-path buffer for the
    // whole walk (see `capped_walk`); it allocates
    // only when the first container is entered.
    let mut path = Vec::new();
    capped_walk(processors, base_roll, &mut current,
                &mut chance_idx, &mut path, ctx, &mut out, 0,
                &processor_budget());
    out
}

fn capped_walk<'a>(
    processors: &[Processor],
    base_roll: f32,
    current: &mut &'a str,
    chance_idx: &mut u32,
    path: &mut Vec<CappedPathStep>,
    ctx: &ProcessorContext,
    out: &mut Vec<CappedPath>,
    depth: usize, budget: &ProcessorBudget,
) {
    if depth >= MAX_PROCESSOR_DEPTH
        || !spend_processor_node(budget)
    {
        return;
    }
    for (i, proc) in capped_processor_entries(processors).iter().enumerate() {
        if !spend_processor_node(budget) {
            return;
        }
        // `process_list_ctx`: the first chance processor
        // uses the base roll, later ones derive
        // decorrelated rolls from it, and the counter
        // advances before the processor (or its nested
        // list) runs.
        let proc_roll = if *chance_idx == 0 {
            base_roll
        } else {
            (base_roll
             + *chance_idx as f32 * 0.618_034).fract()
        };
        if matches!(proc, Processor::Mossify(_)
                    | Processor::BlockAge(_)
                    | Processor::CopperOxidize(_)
                    | Processor::Rule(_)
                    | Processor::Pick { .. }
                    | Processor::ApplyRandom(_)) {
            *chance_idx = chance_idx.saturating_add(1);
        }
        // As in `collect_capped_at`: one shared
        // path buffer, pushed before descending
        // into a container and popped on the way
        // back, cloned only where an occurrence is
        // recorded, never built for a leaf (this
        // walk runs per stamped block, and cloning
        // the whole prefix per container was a heap
        // allocation per container per block).
        // Recorded paths, traversal order, name
        // evolution and budget spending are
        // unchanged; every push is popped after its
        // recursion returns, so a sibling always
        // sees its own prefix.
        match *proc {
            Processor::Capped { limit, delegate } => {
                path.push(CappedPathStep::Proc(i));
                // Limit 0: not eligible (see
                // `collect_capped`); the delegate is
                // still simulated below for inner
                // capped occurrences.
                if limit > 0 {
                    out.push(path.clone());
                }
                let mut inner_current = *current;
                let mut inner_chance = *chance_idx;
                path.push(CappedPathStep::Delegate);
                capped_walk(delegate, base_roll,
                            &mut inner_current,
                            &mut inner_chance, path, ctx, out,
                            depth + 1, budget);
                path.pop();
                path.pop();
            }
            // `process_list_ctx` recurses into a
            // `Reference` / `Condition` branch on the
            // container's own `proc_roll` as the branch
            // base (the stamper copy passed `base_roll`,
            // diverging once a chance processor had run
            // before the container).
            Processor::Reference(lists) => {
                path.push(CappedPathStep::Proc(i));
                for (j, list) in capped_processor_entries(lists).iter().enumerate() {
                    path.push(CappedPathStep::Reference(j));
                    capped_walk(list, proc_roll, current,
                                chance_idx, path, ctx, out,
                                depth + 1, budget);
                    path.pop();
                }
                path.pop();
            }
            Processor::Condition { block, then, otherwise } => {
                let then_branch =
                    bare_name(block) == bare_name(*current);
                path.push(CappedPathStep::Proc(i));
                path.push(
                    CappedPathStep::Condition(then_branch));
                capped_walk(
                    if then_branch { then } else { otherwise },
                    proc_roll, current, chance_idx, path,
                    ctx, out, depth + 1, budget);
                path.pop();
                path.pop();
            }
            Processor::ApplyRandom(lists) => {
                if let Some(j) =
                    apply_random_index(lists, proc_roll)
                {
                    path.push(CappedPathStep::Proc(i));
                    path.push(CappedPathStep::ApplyRandom(j));
                    // The pipeline recurses on the drawn
                    // roll as the branch list's base roll.
                    capped_walk(lists[j].1, proc_roll, current,
                                chance_idx, path, ctx, out,
                                depth + 1, budget);
                    path.pop();
                    path.pop();
                }
            }
            _ => {
                // The result borrows either the
                // current name or a `&'static`
                // replacement, so a leaf rename is a
                // pointer swap, never a heap copy.
                // The leaf step shares this walk's
                // budget (and depth) instead of
                // `process_block_name_ctx`'s fresh
                // one per leaf: a leaf table scan
                // (`Rule`/`BlockSwap`/`Pick`) is
                // walk work, and a fresh budget per
                // leaf let each of up to
                // MAX_PROCESSOR_NODES leaves scan a
                // full table. `proc_roll` is already
                // the pipeline roll for this
                // processor (in [0,1) or the NaN
                // sentinel), so a zero chance
                // counter here replays it exactly;
                // past the budget the name is
                // unchanged, the neutral answer.
                *current = process_list_ctx(
                    *current, ctx, &[*proc], proc_roll,
                    &mut 0, depth, budget);
            }
        }
    }
}

/// Vanilla `capped` post-pass (Horizon): block indices are
/// shuffled, the delegate runs in that order, and it stops
/// once `limit` blocks have actually changed (unchanged
/// blocks do not spend the cap). Returns the change count.
/// `delegate` returns the replacement, or None to remove —
/// removal counts as a change and leaves `items` untouched
/// at that index (see [`capped_changed_indices`] for which
/// indices changed).
pub fn apply_capped<T: Clone + PartialEq>(
    items: &mut [T], limit: u32, rng: &mut PyRandom,
    delegate: &dyn Fn(&T) -> Option<T>) -> usize
{
    let (changed, _) = capped_changed_indices(
        items, limit, rng, delegate);
    changed.len()
}

/// [`apply_capped`] also returning which indices changed
/// (and applying replacements in place).
pub fn capped_changed_indices<T: Clone + PartialEq>(
    items: &mut [T], limit: u32, rng: &mut PyRandom,
    delegate: &dyn Fn(&T) -> Option<T>) -> (Vec<usize>, usize)
{
    if limit == 0 || items.is_empty() {
        return (Vec::new(), 0);
    }
    let max = (limit as usize).min(items.len());
    let mut indices: Vec<usize> = (0..items.len()).collect();
    // Horizon's shuffle: Fisher-Yates from the end.
    // The draw stays `randint` (identical stream) while
    // it fits `i32`; past that `i as i32` wrapped and
    // the bound went negative, so draw the full range
    // with `randbelow` instead.
    for i in (2..=indices.len()).rev() {
        let swap = if i <= i32::MAX as usize {
            rng.randint(0, i as i32 - 1) as usize
        } else {
            rng.randbelow(i as u64) as usize
        };
        indices.swap(i - 1, swap);
    }
    let mut changed = Vec::new();
    for index in indices {
        if changed.len() >= max {
            break;
        }
        // Borrow, never clone: the delegate only
        // reads the item and the change test compares
        // against it in place, so cloning here was a
        // heap copy of every visited block for
        // nothing (the `Clone` bound stays for API
        // compatibility with existing callers).
        match delegate(&items[index]) {
            Some(altered) if altered != items[index] => {
                items[index] = altered;
                changed.push(index);
            }
            None => changed.push(index),
            _ => {}
        }
    }
    let count = changed.len();
    (changed, count)
}

/// `horizon:flood_air` outcome: plain template air strictly
/// below sea level becomes water; everything else (cave air
/// included) passes through.
pub fn flood_air_result<'a>(name: &'a str, y: i32,
                            sea_level: i32) -> &'a str {
    if bare_name(name) == "air" && y < sea_level {
        "minecraft:water"
    } else {
        name
    }
}

/// Whether any processor in the list — nested inside
/// `Reference`/`Condition`/`ApplyRandom`/`Capped` included —
/// matches `want`. The stamper's production `LavaSubmerged`
/// gate goes through here; the old shallow scan missed a
/// nested lava-submerged processor entirely. Condition
/// branch / random draw / cap state are unknown at this
/// boundary, so existence in any branch counts.
pub fn has_processor(processors: &[Processor],
                     want: fn(&Processor) -> bool) -> bool {
    has_processor_at(processors, want, 0,
                     &processor_budget(), false)
}

fn has_processor_at(processors: &[Processor],
                    want: fn(&Processor) -> bool,
                    depth: usize, budget: &ProcessorBudget,
                    dead: bool) -> bool {
    if depth >= MAX_PROCESSOR_DEPTH
        || !spend_processor_node(budget)
    {
        return false;
    }
    capped_processor_entries(processors).iter().any(|p| {
        spend_processor_node(budget)
            && ((want(p) && (!dead || matches!(p,
                    Processor::Reference(_)
                    | Processor::Condition { .. }
                    | Processor::ApplyRandom(_)
                    | Processor::Capped { .. })))
                || match *p {
            Processor::Reference(lists) =>
                capped_processor_entries(lists).iter().any(|l| {
                    has_processor_at(l, want, depth + 1, budget, dead)
                }),
            Processor::Condition { then, otherwise, .. } =>
                has_processor_at(then, want, depth + 1, budget, dead)
                    || has_processor_at(otherwise, want,
                                        depth + 1, budget, dead),
            Processor::ApplyRandom(lists) =>
                drawable_apply_random(lists).any(|l| {
                    has_processor_at(l, want, depth + 1, budget, dead)
                }),
            Processor::Capped { limit, delegate } =>
                has_processor_at(delegate, want, depth + 1, budget, limit == 0),
            _ => false,
        })
    })
}

/// Vanilla `jigsaw_replacement` outcome: `None` = stamp
/// nothing, else the block to stamp. Horizon
/// `Processor::JigsawReplacement` (processor.rs): the
/// parsed `final_state` is stamped as a real block --
/// `minecraft:air` included, so it clears the world
/// block (the stamper's own `skip_air` policy still
/// decides whether template air is written) -- and
/// only `minecraft:structure_void` (or an unparseable
/// final_state, here the empty string) stamps nothing.
/// The old arm also dropped air, so a jigsaw whose
/// final_state was air left the world block standing
/// even on a stamp that writes air. A final_state
/// carrying state properties (`name[prop=value]`, as
/// vanilla templates save it) is compared by its block
/// name, as Horizon's parsed-state name check does;
/// the string itself passes through for the stamper
/// to resolve. Non-jigsaw blocks pass through
/// unchanged.
pub fn jigsaw_replacement<'a>(name: &'a str,
                              final_state: &'a str)
    -> Option<&'a str>
{
    if bare_name(name) != "jigsaw" {
        return Some(name);
    }
    let block = bare_name(final_state)
        .split('[').next().unwrap_or("");
    match block {
        "structure_void" | "" => None,
        _ => Some(final_state),
    }
}

/// [`jigsaw_replacement`] at the template-prop
/// boundary, pinning missing vs empty `final_state`
/// (plan-jigsaw5/6 §0): `None` (prop missing) stamps
/// `minecraft:air`; `Some("")` (prop present but
/// unparseable) stamps nothing. Horizon
/// `Processor::JigsawReplacement` (processor.rs)
/// defaults a missing/non-string `final_state` key
/// to `"minecraft:air"`, then drops the block when
/// `parse_state_string` rejects the text -- the
/// empty string included; `legacy.rs` defaults a
/// missing key to air identically. Missing != empty
/// is therefore the vanilla answer, and the
/// stamper's `entry.prop("final_state").unwrap_or(
/// "minecraft:air")` already agrees with it; this
/// helper exists so the decision is named and
/// tested here instead of implicit in that
/// `unwrap_or` (structures lane retires onto it).
/// Not expressible at this boundary: Horizon leaves
/// a jigsaw with no block-entity NBT at all
/// unchanged; collapsing no-NBT into `None` here
/// stamps air, so a caller that can tell the two
/// apart must not route no-NBT through this pin.
/// Non-jigsaw blocks pass through unchanged
/// whatever the prop says.
pub fn jigsaw_replacement_prop<'a>(name: &'a str,
                                   final_state: Option<&'a str>)
    -> Option<&'a str>
{
    if bare_name(name) != "jigsaw" {
        return Some(name);
    }
    match final_state {
        None => Some("minecraft:air"),
        Some(text) => jigsaw_replacement(name, text),
    }
}

/// Vanilla `lava_submerged_block`: a non-full template block
/// stamped into world lava becomes lava; full blocks and
/// non-lava cells keep the template block.
pub fn lava_submerged_result<'a>(name: &'a str, world_is_lava: bool,
                                 is_full_block: bool) -> &'a str {
    if world_is_lava && !is_full_block {
        "minecraft:lava"
    } else {
        name
    }
}

/// Vanilla `capped` processor budget (Horizon
/// `Processor::Capped`): the delegate may change at most
/// `limit` blocks per piece; further matches pass through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CappedBudget {
    pub limit: u32,
    pub used: u32,
}

impl CappedBudget {
    pub fn new(limit: u32) -> Self {
        CappedBudget { limit, used: 0 }
    }
    /// Consume one application; false when the cap is spent.
    pub fn try_apply(&mut self) -> bool {
        if self.used >= self.limit {
            return false;
        }
        self.used += 1;
        true
    }
    pub fn remaining(&self) -> u32 {
        self.limit.saturating_sub(self.used)
    }
}

/// Inclusive 3D bounding box (vanilla `BoundingBox`, Horizon
/// `horizon_core::bounding_box::BoundingBox` semantics:
/// encapsulate/inflate/is-close-to-chunk). The fields stay
/// public for structure callers, so a direct write can invert
/// an axis; like Horizon's box, every method (and equality /
/// `Debug`) reads the ordered form vanilla's constructor
/// would have produced instead of treating it as empty.
#[derive(Clone, Copy)]
pub struct BoundingBox3 {
    pub min: (i32, i32, i32),
    pub max: (i32, i32, i32),
}

impl PartialEq for BoundingBox3 {
    fn eq(&self, other: &Self) -> bool {
        self.horizon() == other.horizon()
    }
}

impl Eq for BoundingBox3 {}

impl std::fmt::Debug for BoundingBox3 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>)
        -> std::fmt::Result
    {
        let ordered = Self::from_horizon(self.horizon());
        f.debug_struct("BoundingBox3")
            .field("min", &ordered.min)
            .field("max", &ordered.max)
            .finish()
    }
}

impl BoundingBox3 {
    /// Horizon's inclusive box (the type Horizon jigsaw assembly
    /// itself carries); tuple <-> array is the only adaptation.
    fn horizon(&self) -> horizon_core::bounding_box::BoundingBox {
        horizon_core::bounding_box::BoundingBox::new(
            [self.min.0, self.min.1, self.min.2],
            [self.max.0, self.max.1, self.max.2])
    }
    fn from_horizon(b: horizon_core::bounding_box::BoundingBox) -> Self {
        BoundingBox3 {
            min: (b.min[0], b.min[1], b.min[2]),
            max: (b.max[0], b.max[1], b.max[2]),
        }
    }
    pub fn new(a: (i32, i32, i32), b: (i32, i32, i32)) -> Self {
        // BH-lane6: direct Horizon `BoundingBox::from_corners`.
        Self::from_horizon(
            horizon_core::bounding_box::BoundingBox::from_corners(
                [a.0, a.1, a.2], [b.0, b.1, b.2]))
    }
    pub fn intersects(&self, other: &BoundingBox3) -> bool {
        self.horizon().intersects(&other.horizon())
    }
    pub fn contains(&self, pos: (i32, i32, i32)) -> bool {
        self.horizon().is_inside([pos.0, pos.1, pos.2])
    }
    pub fn inflated(&self, dx: i32, dy: i32, dz: i32) -> Self {
        // Single owner: Horizon `inflated_by` (saturating;
        // a shrink past the centre flips back in order,
        // the vanilla result).
        Self::from_horizon(
            self.horizon().inflated_by([dx, dy, dz]))
    }
    /// Direct Horizon call: `BoundingBox::inflated(xz, y)`
    /// (saturating at the coordinate edge).
    pub fn inflated_xz_y(&self, xz: i32, y: i32) -> Self {
        Self::from_horizon(self.horizon().inflated(xz, y))
    }
    /// Whether `other` lies wholly inside this box:
    /// Horizon `BoundingBox::contains`, the container
    /// half of jigsaw `Free::fits`.
    pub fn contains_box(&self, other: &BoundingBox3) -> bool {
        self.horizon().contains(&other.horizon())
    }
    /// Direct Horizon call: `BoundingBox::span`
    /// (inclusive size per axis, saturating).
    pub fn span(&self) -> (i32, i32, i32) {
        let span = self.horizon().span();
        (span[0], span[1], span[2])
    }
    /// Direct Horizon call: `BoundingBox::corners`, in
    /// Horizon's corner order.
    pub fn corners(&self) -> [(i32, i32, i32); 8] {
        self.horizon().corners()
            .map(|c| (c[0], c[1], c[2]))
    }
    /// Horizon `BoundingBox::center` (`min + span/2`),
    /// saturating at the edge via the core `i64` math.
    pub fn horizon_center(&self) -> (i32, i32, i32) {
        let c = self.horizon().center();
        (c[0], c[1], c[2])
    }
    /// Direct Horizon call: `BoundingBox::moved`
    /// (saturating at the coordinate edge).
    pub fn moved(&self, d: (i32, i32, i32)) -> Self {
        Self::from_horizon(
            self.horizon().moved([d.0, d.1, d.2]))
    }
    pub fn encapsulate(&mut self, other: &BoundingBox3) {
        let mut b = self.horizon();
        b.encapsulate(&other.horizon());
        *self = Self::from_horizon(b);
    }
    /// Test-only midpoint `(min + max)/2`, kept to pin the
    /// even-span difference from Horizon's centre
    /// ([`BoundingBox3::horizon_center`], the production
    /// owner); no production caller uses this centre.
    #[cfg(all(test, feature = "core-tests"))]
    pub fn center(&self) -> (i32, i32, i32) {
        // `i64` midpoint: same truncating division, no
        // overflow when both corners sit at one edge.
        let mid = |lo: i32, hi: i32| {
            ((i64::from(lo) + i64::from(hi)) / 2) as i32
        };
        (mid(self.min.0, self.max.0),
         mid(self.min.1, self.max.1),
         mid(self.min.2, self.max.2))
    }
    pub fn volume(&self) -> i64 {
        // Direct Horizon call, on the ordered box every
        // other method here reads: an inverted field
        // write is the same box as its ordered form,
        // not an empty one.
        self.horizon().volume()
    }
    /// Vanilla `StructurePiece.isCloseToChunk` with a reach:
    /// XZ-only chunk-column proximity, Y never decides.
    pub fn is_close_to_chunk(&self, cx: i32, cz: i32,
                             reach: i32) -> bool {
        // Single owner: Horizon `BoundingBox::is_close_to_chunk`
        // (vanilla `StructurePiece.isCloseToChunk`); the local
        // chunk-box/inflate re-derivation is deleted. Bounds are
        // taken as given, so a very negative reach stays empty
        // instead of flipping through the ordering constructor.
        self.horizon().is_close_to_chunk([cx, cz], reach)
    }
}

impl PlacedPiece {
    /// Rigid pieces form the beardifier's rigid set.
    pub fn is_rigid(&self) -> bool {
        self.projection == Projection::Rigid
    }
    /// Ground Y the beardifier measures from
    /// (`base_y + ground_level_delta`, saturating).
    pub fn ground_y(&self) -> i32 {
        self.base_y.saturating_add(self.ground_level_delta)
    }
    pub fn bounding_box(&self) -> BoundingBox3 {
        // `inclusive_end` on every axis: a piece whose
        // footprint/base sits on `i32::MAX` otherwise
        // got an inverted box (max below min) that
        // `assembly_bounds` encapsulated whole.
        BoundingBox3 {
            min: (self.bbox.0, self.base_y, self.bbox.1),
            max: (inclusive_end(self.bbox.0, self.bbox.2),
                  inclusive_end(
                      self.base_y,
                      self.base_y.saturating_add(
                          self.height.max(1))),
                  inclusive_end(self.bbox.1, self.bbox.3)),
        }
    }
}

/// Encapsulated bounds of a whole assembly (vanilla structure
/// start bounding box); `None` for no pieces.
pub fn assembly_bounds(pieces: &[PlacedPiece])
    -> Option<BoundingBox3>
{
    horizon_core::bounding_box::BoundingBox::encapsulating(
        pieces.iter().map(|p| p.bounding_box().horizon()))
        .map(BoundingBox3::from_horizon)
}

/// A jigsaw junction (vanilla `JigsawJunction`): where a child
/// attached and the terrain ground Y there. The beardifier
/// measures from these. Junctions recorded by
/// [`assemble_with_junctions`] carry Horizon's connector Y
/// delta in `delta_y`; [`Junction::new`] sets it from a child
/// base Y minus the ground Y for manual construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Junction {
    pub source: (i32, i32, i32),
    pub source_ground_y: i32,
    pub delta_y: i32,
    /// Horizon `Junction::dest_projection`: projection of
    /// the piece this junction points at (the child on the
    /// parent piece's junction, the parent on the child's).
    pub dest_projection: Projection,
}

impl Junction {
    /// Manual junction; destination defaults to
    /// `TerrainMatching` (Horizon's empty/feature element
    /// projection) -- use [`Junction::with_dest_projection`]
    /// when the destination piece is rigid. Assembly
    /// records the real destination projection itself.
    pub fn new(source: (i32, i32, i32), source_ground_y: i32,
               child_base_y: i32) -> Self {
        Junction { source, source_ground_y,
                   delta_y: child_base_y
                       .saturating_sub(source_ground_y),
                   dest_projection:
                       Projection::TerrainMatching }
    }
    pub fn with_dest_projection(
        mut self, dest_projection: Projection) -> Self {
        self.dest_projection = dest_projection;
        self
    }
    /// This junction as Horizon's `Junction` record (the
    /// type Horizon pool pieces carry for the beardifier);
    /// the destination projection rides on the junction,
    /// as in Horizon, so no caller supplies it.
    pub fn horizon(&self)
        -> horizon_world::worldgen::structure::jigsaw::Junction
    {
        horizon_world::worldgen::structure::jigsaw::Junction {
            source_x: self.source.0,
            source_ground_y: self.source_ground_y,
            source_z: self.source.2,
            delta_y: self.delta_y,
            dest_projection: self.dest_projection.horizon(),
        }
    }
    /// Inverse of [`Junction::horizon`]; the source Y is not
    /// stored by Horizon (only ground Y + delta), so it is
    /// reconstructed as ground Y + delta Y. The destination
    /// projection round-trips on the junction itself.
    pub fn from_horizon(
        junction:
            horizon_world::worldgen::structure::jigsaw::Junction,
    ) -> Junction {
        Junction {
            source: (junction.source_x,
                     junction.source_ground_y
                         .saturating_add(junction.delta_y),
                     junction.source_z),
            source_ground_y: junction.source_ground_y,
            delta_y: junction.delta_y,
            dest_projection:
                Projection::from_horizon(
                    junction.dest_projection),
        }
    }
}

/// Vanilla `terrain_adaptation` (Horizon enhanced_terrain /
/// structure_terrain kernel actions bury/carve/none, harmonised
/// to the five vanilla modes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerrainAdaptation {
    None,
    BeardThin,
    BeardBox,
    Bury,
    Encapsulate,
}

impl TerrainAdaptation {
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::None, Self::BeardThin, Self::BeardBox,
         Self::Bury, Self::Encapsulate]
            .into_iter()
            .find(|a| a.name() == name)
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::BeardThin => "beard_thin",
            Self::BeardBox => "beard_box",
            Self::Bury => "bury",
            Self::Encapsulate => "encapsulate",
        }
    }
    /// Horizontal reach of the beardifier apron in blocks
    /// (harmonised: vanilla density kernel reach, capped to
    /// the stamp-time apron our overlay can express).
    pub fn radius(self) -> i32 {
        match self {
            Self::None => 0,
            Self::BeardThin => 12,
            Self::BeardBox => 12,
            Self::Bury => 12,
            Self::Encapsulate => 12,
        }
    }
    /// Signed density contribution at horizontal distance
    /// `dist` from the piece box and vertical offset `dy` from
    /// its floor: positive raises terrain (bury/beard below
    /// floor), negative carves (above floor). Smooth falloff,
    /// zero at/after the radius. Approximation of the vanilla
    /// beardifier kernel, not byte-identical density.
    pub fn kernel(self, dist: i32, dy: i32) -> f64 {
        let radius = self.radius();
        // A negative distance is inside the piece: clamp
        // to the floor line instead of amplifying the
        // weight past 1 (`fall > 1`).
        let dist = dist.max(0);
        if radius == 0 || dist >= radius {
            return 0.0;
        }
        let fall = 1.0 - dist as f64 / radius as f64;
        let weight = fall * fall;
        match self {
            Self::None => 0.0,
            // Thin beard: only near the floor line.
            Self::BeardThin =>
                if dy.saturating_abs() <= 3 {
                    weight
                        * (1.0 - dy.saturating_abs() as f64 / 4.0)
                        * if dy <= 0 { 1.0 } else { -1.0 }
                } else { 0.0 },
            Self::BeardBox | Self::Encapsulate =>
                if dy <= 0 { weight } else { -weight },
            // Bury never carves: terrain only rises over it.
            Self::Bury => if dy <= 6 { weight } else { 0.0 },
        }
    }
}

/// Vanilla pool alias bindings (`pool_aliases` on jigsaw
/// structures: direct / random / random_group), as in Horizon
/// `Pools::get` alias resolution. Only the first
/// [`MAX_ALIAS_ENTRIES`] entries at each breadth level (the
/// alias list, `targets`, `groups`, a group's bindings) are
/// considered; see the const.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PoolAlias {
    Direct { alias: &'static str, target: &'static str },
    Random { alias: &'static str,
             targets: &'static [(&'static str, i32)] },
    RandomGroup {
        alias: &'static str,
        groups: &'static [&'static [(&'static str, &'static str)]],
    },
}

impl PoolAlias {
    pub fn alias(&self) -> &'static str {
        match *self {
            Self::Direct { alias, .. }
            | Self::Random { alias, .. }
            | Self::RandomGroup { alias, .. } => alias,
        }
    }
}

/// Uniform index into `len` random-group entries:
/// the same single `randint` draw in range, and
/// `randbelow` past `i32::MAX` entries instead of
/// wrapping `len as i32 - 1` to a negative bound.
fn group_index(len: usize, rng: &mut PyRandom) -> usize {
    if len == 0 {
        // As in `weighted_draw`: `randint(0, -1)`
        // loops forever in `randbelow(0)`. Callers
        // guard empty groups today; 0 is not a valid
        // index into an empty slice, so that guard
        // stays load-bearing -- this only removes
        // the hang, RNG untouched.
        return 0;
    }
    if len <= i32::MAX as usize {
        rng.randint(0, len as i32 - 1) as usize
    } else {
        rng.randbelow(len as u64) as usize
    }
}

/// Resolve one alias to a concrete pool name. Direct/Random
/// return one pool; RandomGroup picks a group and returns its
/// first binding's target (use [`resolve_pool_alias_group`]
/// for the whole group). Unknown alias = itself. Only the
/// first [`MAX_ALIAS_ENTRIES`] aliases (and targets/groups
/// inside the matching one) are considered.
pub fn resolve_pool_alias(aliases: &[PoolAlias], name: &'static str,
                          rng: &mut PyRandom) -> &'static str {
    for alias in capped_alias_entries(aliases) {
        if alias.alias() != name {
            continue;
        }
        return match *alias {
            PoolAlias::Direct { target, .. } => target,
            PoolAlias::Random { targets, .. } => {
                // First MAX_ALIAS_ENTRIES targets
                // only: extras past the cap are not
                // weighed or walked, as if undeclared.
                let targets = capped_alias_entries(targets);
                // Choice via vendored Horizon
                // `WeightedList::sample` through
                // `live48::weighted` (see
                // [`weighted_position`]); same single
                // `randint` draw as the old walk.
                let total = weighted_total(
                    targets.iter().map(|t| t.1));
                if total <= 0 {
                    return name;
                }
                let draw = weighted_draw(rng, total);
                match weighted_position(
                    targets.len(),
                    |i| targets[i].1.max(0), draw, total)
                {
                    Some(at) => targets[at].0,
                    None => targets.last()
                        .map(|t| t.0).unwrap_or(name),
                }
            }
            PoolAlias::RandomGroup { groups, .. } => {
                // First MAX_ALIAS_ENTRIES groups
                // only, as with random targets above.
                let groups = capped_alias_entries(groups);
                if groups.is_empty() {
                    return name;
                }
                let group = groups[group_index(
                    groups.len(), rng)];
                group.first().map(|b| b.1).unwrap_or(name)
            }
        };
    }
    name
}

/// Resolve a random_group alias to its whole binding group
/// (empty for other kinds / unknown alias). Only the first
/// [`MAX_ALIAS_ENTRIES`] aliases, groups, and bindings of
/// the chosen group are considered. The first alias with
/// this name decides, as in [`resolve_pool_alias`]: a
/// later duplicate never wins, so a direct/random first
/// binding (or an empty random group) answers empty here
/// instead of falling through to a duplicate group.
pub fn resolve_pool_alias_group(
    aliases: &[PoolAlias], name: &str, rng: &mut PyRandom,
) -> &'static [(&'static str, &'static str)] {
    for alias in capped_alias_entries(aliases) {
        if alias.alias() != name {
            continue;
        }
        return match *alias {
            PoolAlias::RandomGroup { groups, .. } => {
                // First MAX_ALIAS_ENTRIES groups and
                // bindings only (see the const).
                let groups = capped_alias_entries(groups);
                if groups.is_empty() {
                    &[]
                } else {
                    capped_alias_entries(
                        groups[group_index(groups.len(), rng)])
                }
            }
            _ => &[],
        };
    }
    &[]
}

/// Largest biome/terrain radius [`StartChecks::pass`]
/// samples, in chunks: 32 chunks is 512 blocks, far
/// past production (1) and Horizon's examples (1-2),
/// and bounds one check to 65x65 samples. Past it the
/// check fails closed (see the module note) rather
/// than clamping to a smaller area than demanded.
const MAX_START_CHECK_RADIUS_CHUNKS: i32 = 32;

/// Structure start checks (Horizon `start_checks.rs`, adapted:
/// biome radius, liquid top column, terrain height range).
/// All-empty = vanilla default (always passes).
///
/// Biome membership has exactly one owner and it is not
/// this file: there is no local biome list/arm here to
/// route. The caller supplies `biome_allowed` from
/// `live48::biome_predicate`'s explicit structure sets
/// (`explicit_structure_predicate`; production reaches it
/// through `structures::structure_predicate`, e.g. the
/// woodland-mansion radius-1 gate), and this section only
/// samples that predicate over the radius. Those explicit
/// sets are pinned membership, not a vanilla
/// `#minecraft:has_structure/...` tag claim -- no tag
/// bundle ships, so do not invent one here; when real tag
/// data lands, `biome_predicate` resolves it and this
/// gate is unchanged. Pinned by
/// `start_check_biome_gate_sole_owner_is_biome_predicate`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StartChecks {
    /// Every chunk centre in this radius must be an allowed
    /// biome.
    pub biome_radius_chunks: Option<i32>,
    /// Start column top must not be liquid (height <= sea).
    pub liquid_top: bool,
    pub terrain_radius_chunks: Option<i32>,
    /// Max height spread across sampled chunk centres.
    pub terrain_range: Option<i32>,
    pub min_y: Option<i32>,
    pub max_y: Option<i32>,
}

impl StartChecks {
    /// `chunk` is the candidate chunk; closures sample biome
    /// validity / terrain height at block columns.
    pub fn pass(&self, chunk: (i32, i32), start_y: i32,
                sea_level: i32,
                biome_allowed: &mut dyn FnMut(i32, i32) -> bool,
                height_at: &mut dyn FnMut(i32, i32) -> i32) -> bool {
        let (cx, cz) = chunk;
        // Chunk centre column, saturating; a negative
        // radius clamps to the centre chunk instead of
        // an empty range that vacuously passes.
        let centre = |c: i32| c.saturating_mul(16)
            .saturating_add(7);
        // Cheapest verdicts first: every arm below is
        // one conjunct of the same gate, so reordering
        // cannot change the answer, only how much
        // sampling a failing candidate pays for. The
        // Y bounds and the over-cap radii need no
        // sampling at all, and the liquid top needs
        // one height sample; all three used to run
        // after the biome square (up to 65x65 biome
        // samples), so a candidate already vetoed by
        // its Y, by an over-cap terrain radius, or by
        // a liquid top still sampled the whole square.
        if self.min_y.is_some_and(|m| start_y < m)
            || self.max_y.is_some_and(|m| start_y > m) {
            return false;
        }
        if self.biome_radius_chunks.is_some_and(
                |r| r > MAX_START_CHECK_RADIUS_CHUNKS)
            || (self.terrain_range.is_some()
                && self.terrain_radius_chunks.is_some_and(
                    |r| r > MAX_START_CHECK_RADIUS_CHUNKS))
        {
            return false;
        }
        if self.liquid_top
            && height_at(centre(cx), centre(cz)) <= sea_level {
            return false;
        }
        if let Some(radius) = self.biome_radius_chunks {
            let radius = radius.max(0);
            for x in cx.saturating_sub(radius)
                ..=cx.saturating_add(radius)
            {
                for z in cz.saturating_sub(radius)
                    ..=cz.saturating_add(radius)
                {
                    if !biome_allowed(centre(x), centre(z)) {
                        return false;
                    }
                }
            }
        }
        if let (Some(radius), Some(range)) =
            (self.terrain_radius_chunks, self.terrain_range)
        {
            let radius = radius.max(0);
            let (mut lo, mut hi) = (i32::MAX, i32::MIN);
            for x in cx.saturating_sub(radius)
                ..=cx.saturating_add(radius)
            {
                for z in cz.saturating_sub(radius)
                    ..=cz.saturating_add(radius)
                {
                    let h = height_at(centre(x), centre(z));
                    lo = lo.min(h);
                    hi = hi.max(h);
                    // Early exit: the sampled range only
                    // grows, so once it is past the limit
                    // the remaining chunk centres (up to
                    // 65x65 heightmap samples) cannot
                    // change the verdict.
                    if i64::from(hi) - i64::from(lo)
                        > i64::from(range)
                    {
                        return false;
                    }
                }
            }
        }
        true
    }
}


#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    fn sizes(name: &str, rot: i32) -> Option<(i32, i32, i32)> {
        let (w, d) = match name {
            "center" => (9, 9),
            "street" => (5, 9),
            "house" => (7, 7),
            "term" => (3, 3),
            _ => return None,
        };
        Some(if rot % 2 == 1 { (d, 4, w) } else { (w, 4, d) })
    }

    fn village_pools() -> HashMap<&'static str, TemplatePool> {
        let mut pools = HashMap::new();
        pools.insert("streets", TemplatePool {
            name: "streets",
            fallback: Some("terminators"),
            elements: vec![PoolElement::new(
                "street".into(), 10, Projection::TerrainMatching)
                .with_connectors({
                    let mut c = edge_connectors("street", "streets", 5, 9);
                    c.extend(edge_connectors("house", "houses", 5, 9)
                        .into_iter().filter(|k| {
                            matches!(k.dir, Dir::East | Dir::West)
                        }));
                    c
                })],
        });
        pools.insert("houses", TemplatePool {
            name: "houses",
            fallback: None,
            elements: vec![PoolElement::new(
                "house".into(), 10, Projection::TerrainMatching)
                .with_connectors(edge_connectors(
                    "house", "terminators", 7, 7))],
        });
        pools.insert("terminators", TemplatePool {
            name: "terminators",
            fallback: None,
            elements: vec![PoolElement::new(
                "term".into(), 1, Projection::TerrainMatching)
                .with_connectors({
                    let mut c = edge_connectors(
                        "street", "nowhere", 3, 3);
                    c.extend(edge_connectors(
                        "house", "nowhere", 3, 3));
                    c
                })],
        });
        pools
    }

    #[test]
    fn assembly_expands_without_overlap() {
        let pools = village_pools();
        let start = PoolElement::new("center".into(), 1,
                                     Projection::TerrainMatching)
            .with_connectors(edge_connectors("street", "streets", 9, 9));
        let mut rng = PyRandom::new(42);
        let pieces = assemble(&pools, &start, 0, 64, 0, 0,
                              AssemblyConfig::default(), &mut rng,
                              &sizes, &mut |_, _| 64);
        assert!(pieces.len() > 5, "got {}", pieces.len());
        assert!(pieces.iter().any(|p| p.template == "house"));
        for (i, a) in pieces.iter().enumerate() {
            // Depth `size` expands into the fallback pool, so
            // terminators land at size + 1 (Horizon max_depth).
            assert!(a.depth <= 7);
            assert!(a.cx.abs() <= 80 && a.cz.abs() <= 80);
            for b in &pieces[i + 1..] {
                assert!(!a.bounding_box()
                            .intersects(&b.bounding_box()),
                        "{:?} vs {:?}", a, b);
            }
        }
        // Deterministic for the same seed.
        let mut rng2 = PyRandom::new(42);
        let again = assemble(&pools, &start, 0, 64, 0, 0,
                             AssemblyConfig::default(), &mut rng2,
                             &sizes, &mut |_, _| 64);
        assert_eq!(pieces.len(), again.len());
        assert_eq!(pieces[1].template, again[1].template);
    }

    #[test]
    fn depth_limit_uses_fallback() {
        let pools = village_pools();
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(edge_connectors("street", "streets", 9, 9));
        let mut rng = PyRandom::new(7);
        let pieces = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { size: 1, max_distance: 80,
                             use_expansion_hack: false,
                             min_base_y: None, max_pieces: 64 },
            &mut rng, &sizes, &mut |_, _| 64);
        // Horizon depth semantics: depth-1 streets still
        // expand, but only into the fallback pool, so
        // terminators land at depth 2 and no house ever
        // attaches (the houses pool has no fallback).
        assert!(pieces.iter().any(|p| p.template == "street"
                                    && p.depth == 1));
        assert!(pieces.iter().all(|p| p.template != "house"));
        assert!(pieces.iter().filter(|p| p.depth == 2)
                    .all(|p| p.template == "term"));
        assert!(pieces.iter().all(|p| p.depth <= 2));
        // Size 0 places the start piece alone.
        let mut rng = PyRandom::new(7);
        let pieces = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { size: 0, max_distance: 80,
                             use_expansion_hack: false,
                             min_base_y: None, max_pieces: 64 },
            &mut rng, &sizes, &mut |_, _| 64);
        assert_eq!(pieces.len(), 1);
    }

    #[test]
    fn processors_mossify_and_age_by_roll() {
        let moss = [Processor::Mossify(0.2)];
        assert_eq!(process_block_name(
            "minecraft:stone_bricks", &moss, 0.1),
            "minecraft:mossy_stone_bricks");
        assert_eq!(process_block_name(
            "minecraft:stone_bricks", &moss, 0.9),
            "minecraft:stone_bricks");
        assert_eq!(process_block_name(
            "minecraft:oak_planks", &moss, 0.0),
            "minecraft:oak_planks");
        // Horizon block_age: the 0.5 gate ages stone
        // bricks (mossiness 0.5, derived mossy draw
        // 0.918 misses, pair draw picks cracked);
        // past the gate, and families Horizon never
        // ages, pass through.
        let age = [Processor::BlockAge(0.5)];
        assert_eq!(process_block_name(
            "minecraft:stone_bricks", &age, 0.3),
            "minecraft:cracked_stone_bricks");
        assert_eq!(process_block_name(
            "minecraft:stone_bricks", &age, 0.6),
            "minecraft:stone_bricks");
        assert_eq!(process_block_name(
            "minecraft:deepslate_tiles", &age, 0.1),
            "minecraft:deepslate_tiles");
    }

    #[test]
    fn expansion_hack_does_not_lift_depth_limit() {
        let pools = village_pools();
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(edge_connectors("street", "streets", 9, 9));
        let mut rng = PyRandom::new(7);
        let pieces = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { size: 1, max_distance: 80,
                             use_expansion_hack: true,
                             min_base_y: None, max_pieces: 64 },
            &mut rng, &sizes, &mut |_, _| 64);
        // The hack grows collision boxes; it does not lift
        // the depth limit (terminators still cap at size + 1).
        assert!(pieces.iter().all(|p| p.depth <= 2));
        assert!(pieces.iter().all(|p| p.template != "house"));
        assert_eq!(expanded_top(64, 4, 0), 67);
        assert_eq!(expanded_top(64, 4, 4), 69);
        assert_eq!(expanded_top(64, 17, 40), 80);
        assert_eq!(expanded_top(64, 16, 4), 79);
    }

    #[test]
    fn weighted_trial_order_covers_pool() {
        let pool = TemplatePool {
            name: "p", fallback: None,
            elements: vec![
                PoolElement::new("a".into(), 1, Projection::Rigid),
                PoolElement::new("b".into(), 5, Projection::Rigid),
                PoolElement::new("c".into(), 0, Projection::Rigid),
            ],
        };
        let mut rng = PyRandom::new(1);
        let order = pool.trial_order(&mut rng);
        // Weight-expanded shuffled list (Horizon
        // `Pool::shuffled`): one copy of a, five of b, the
        // zero-weight element never appears.
        assert_eq!(order.len(), 6);
        assert_eq!(order.iter().filter(|&&i| i == 0).count(), 1);
        assert_eq!(order.iter().filter(|&&i| i == 1).count(), 5);
    }

    #[test]
    fn even_sized_pieces_attach_flush() {
        // Flush offsets (size/2 east/south, -size/2
        // west/north), the shape `structures` duplicated as
        // flush_edge_connectors: odd pieces keep the edge
        // column, even pieces sit one column outside it.
        // Placement is bbox adjacency, so the child bbox
        // still starts exactly at the parent's max edge.
        let east = edge_connector("s", "t", Dir::East, 10, 6);
        assert_eq!(east.offset, (5, 0, 0));
        let west = edge_connector("s", "t", Dir::West, 8, 6);
        assert_eq!(west.offset, (-4, 0, 0));
        // parent centre 0, bbox [-5,5); 8-wide child centre
        // 9, bbox [5,13): flush, no gap, no overlap.
        assert_eq!(bbox_of(0, 0, 10, 6).2, bbox_of(9, 0, 8, 6).0);
        let south = edge_connector("s", "t", Dir::South, 10, 6);
        assert_eq!(south.offset, (0, 0, 3));
        let north = edge_connector("s", "t", Dir::North, 10, 6);
        assert_eq!(north.offset, (0, 0, -3));
        // Odd sizes are unchanged from the edge column.
        assert_eq!(edge_connector("s", "t", Dir::East, 9, 9)
                   .offset, (4, 0, 0));
        // Regression (village overlap failure): for every
        // size/rotation the stepped target lies OUTSIDE the
        // piece footprint, so an exterior connector is
        // never misclassified as nested/interior. The old
        // (size-1)/2 east/south offset failed this at
        // rotation 2 for every even size.
        for w in 1..=21 {
            for d in 1..=21 {
                for conn in edge_connectors("s", "t", w, d) {
                    for rot in 0..4 {
                        let (ox, _oy, oz) =
                            conn.rotated_offset(rot);
                        let (rw, rd) = if rot % 2 == 0 {
                            (w, d)
                        } else {
                            (d, w)
                        };
                        let (dx, _dy, dz) =
                            conn.dir.rotated(rot).vec();
                        let (tx, tz) = (ox + dx, oz + dz);
                        let inside = tx >= -rw / 2
                            && tx < -rw / 2 + rw
                            && tz >= -rd / 2
                            && tz < -rd / 2 + rd;
                        assert!(!inside,
                                "{w}x{d} {:?} rot {rot} steps \
                                 inside its own footprint",
                                conn.dir);
                    }
                }
            }
        }
    }

    #[test]
    fn assembly_bounds_and_rule_builder() {
        // assembly_bounds: None empty, encapsulates every
        // piece box otherwise.
        assert_eq!(assembly_bounds(&[]), None);
        let piece = |cx: i32, base_y: i32, cz: i32| PlacedPiece {
            template: "house".into(), cx, base_y, cz, rot: 0,
            depth: 1, bbox: bbox_of(cx, cz, 7, 7), height: 5,
            processors: Vec::new(),
            projection: Projection::Rigid,
            ground_level_delta: 1,
        };
        let bounds = assembly_bounds(
            &[piece(0, 64, 0), piece(20, 70, -10)]).unwrap();
        assert_eq!(bounds.min, (-3, 64, -13));
        assert_eq!(bounds.max, (23, 74, 3));
        // ProcessorRule::new + with_pos through the full
        // context pipeline: YValue gate decides the rule.
        const RULES: &[ProcessorRule] = &[ProcessorRule::new(
            "minecraft:stone", "minecraft:mossy_cobblestone")
            .with_pos(PosPredicate::YValue { min: 60, max: 70 })];
        let procs = [Processor::Rule(RULES)];
        let ctx = |y: i32| ProcessorContext {
            world: (0, y, 0), ..Default::default() };
        assert_eq!(process_block_name_ctx(
            "minecraft:stone", &ctx(65), &procs, 0.0),
            "minecraft:mossy_cobblestone");
        assert_eq!(process_block_name_ctx(
            "minecraft:stone", &ctx(80), &procs, 0.0),
            "minecraft:stone");
    }

    #[test]
    fn terrain_matching_projects_at_junction_not_centre() {
        let pools = village_pools();
        let start = PoolElement::new("center".into(), 1,
                                     Projection::TerrainMatching)
            .with_connectors(edge_connectors("street", "streets",
                                             9, 9));
        let mut rng = PyRandom::new(3);
        // Slope rising to the east: height = 64 + x/2.
        let pieces = assemble(&pools, &start, 0, 64, 0, 0,
                              AssemblyConfig::default(), &mut rng,
                              &sizes, &mut |x, _| 64 + x / 2);
        assert!(pieces.len() > 1);
        for piece in &pieces[1..] {
            // Base Y tracks terrain near the piece, never the
            // far-away centre height of a big offset.
            let centre_h = 64 + piece.cx / 2;
            assert!((piece.base_y - centre_h).abs() <= 6,
                    "{:?} centre_h {centre_h}", piece);
        }
    }

    #[test]
    fn min_base_y_and_slope_reject_pieces() {
        let mut pools = village_pools();
        // Houses refuse steep ground.
        for e in &mut pools.get_mut("houses").unwrap().elements {
            e.max_slope = Some(2);
        }
        let start = PoolElement::new("center".into(), 1,
                                     Projection::TerrainMatching)
            .with_connectors(edge_connectors("street", "streets",
                                             9, 9));
        let mut rng = PyRandom::new(3);
        let pieces = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { min_base_y: Some(63),
                             ..AssemblyConfig::default() },
            &mut rng, &sizes, &mut |x, _| 64 + x);
        assert!(pieces.iter().all(|p| p.template != "house"),
                "steep houses placed: {:?}", pieces);
        assert!(pieces.iter().skip(1).all(|p| p.base_y >= 63));
    }
    #[test]
    fn gravity_and_sea_level_cap_helpers() {
        assert!(gravity_affected("minecraft:sand"));
        assert!(gravity_affected("minecraft:red_concrete_powder"));
        assert!(gravity_affected("gravel"));
        // Vanilla falling block (features::is_gravity list).
        assert!(gravity_affected("minecraft:powder_snow"));
        assert!(gravity_affected("minecraft:suspicious_gravel"));
        assert!(!gravity_affected("minecraft:powder_snow_cauldron"));
        assert!(!gravity_affected("minecraft:obsidian"));
        assert!(!gravity_affected("minecraft:stone_bricks"));
        assert!(sea_level_capped(64, 63));
        assert!(!sea_level_capped(63, 63));
        assert!(!sea_level_capped(40, 63));
    }

    #[test]
    fn processor_outputs_are_registered_blocks() {
        let reg = crate::registry::registry();
        for proc in [Processor::Mossify(1.0), Processor::BlockAge(1.0),
                     Processor::BlackstoneReplace] {
            for name in [
                "minecraft:stone_bricks", "minecraft:cobblestone",
                "minecraft:stone_brick_stairs",
                "minecraft:stone_brick_slab",
                "minecraft:stone_brick_wall",
                "minecraft:cobblestone_stairs",
                "minecraft:cobblestone_slab",
                "minecraft:cobblestone_wall",
                "minecraft:deepslate_bricks",
                "minecraft:deepslate_tiles",
                "minecraft:nether_brick",
                "minecraft:polished_blackstone_bricks",
                "minecraft:oak_planks",
            ] {
                let out = process_block_name(name, &[proc], 0.0);
                assert!(reg.blocks.contains_key(out),
                        "{:?} {} -> {} not registered", proc, name, out);
            }
        }
        // Horizon block_age never touches cobblestone
        // itself (only the stairs/slabs/walls tags).
        assert_eq!(process_block_name(
            "minecraft:cobblestone", &[Processor::BlockAge(0.5)], 0.1),
            "minecraft:cobblestone");
    }

    #[test]
    fn dir_names_round_trip() {
        for dir in [Dir::East, Dir::South, Dir::West, Dir::North,
                    Dir::Up, Dir::Down] {
            assert_eq!(Dir::from_name(dir.name()), Some(dir));
        }
        assert_eq!(Dir::from_name("sideways"), None);
    }

    #[test]
    fn copper_oxidize_wave2_b() {
        let proc = [Processor::CopperOxidize(0.5)];
        assert_eq!(process_block_name(
            "minecraft:copper_block", &proc, 0.1),
            "minecraft:exposed_copper");
        assert_eq!(process_block_name(
            "minecraft:weathered_cut_copper_stairs", &proc, 0.1),
            "minecraft:oxidized_cut_copper_stairs");
        // Bedrock double cut-copper slabs (`double_` mid-name,
        // the stamper's type=double rename) age one stage too;
        // waxed doubles never age.
        for (name, want) in [
            ("minecraft:double_cut_copper_slab",
             "minecraft:exposed_double_cut_copper_slab"),
            ("minecraft:exposed_double_cut_copper_slab",
             "minecraft:weathered_double_cut_copper_slab"),
            ("minecraft:weathered_double_cut_copper_slab",
             "minecraft:oxidized_double_cut_copper_slab"),
            ("minecraft:oxidized_double_cut_copper_slab",
             "minecraft:oxidized_double_cut_copper_slab"),
            ("minecraft:waxed_double_cut_copper_slab",
             "minecraft:waxed_double_cut_copper_slab"),
            ("minecraft:waxed_exposed_double_cut_copper_slab",
             "minecraft:waxed_exposed_double_cut_copper_slab"),
        ] {
            assert_eq!(process_block_name(name, &proc, 0.0), want,
                       "{name}");
        }
        // Waxed never ages; roll above chance keeps the block.
        assert_eq!(process_block_name(
            "minecraft:waxed_copper_block", &proc, 0.0),
            "minecraft:waxed_copper_block");
        assert_eq!(process_block_name(
            "minecraft:copper_block", &proc, 0.9),
            "minecraft:copper_block");
        // Every mapped output is a registered Bedrock block.
        let reg = crate::registry::registry();
        for name in ["minecraft:copper_block",
                     "minecraft:exposed_copper",
                     "minecraft:cut_copper",
                     "minecraft:chiseled_copper",
                     "minecraft:copper_grate",
                     "minecraft:copper_bulb",
                     "minecraft:copper_door",
                     "minecraft:copper_trapdoor",
                     "minecraft:double_cut_copper_slab",
                     "minecraft:exposed_double_cut_copper_slab",
                     "minecraft:weathered_double_cut_copper_slab"] {
            let out = process_block_name(name, &proc, 0.0);
            assert!(reg.blocks.contains_key(out),
                    "{} -> {} not registered", name, out);
        }
    }

    #[test]
    fn lane8_processors_and_helpers() {
        let ignore = [Processor::BlockIgnore(&["minecraft:air",
                                               "structure_void"])];
        assert!(processor_ignores("minecraft:structure_void", &ignore));
        assert!(!processor_ignores("minecraft:stone", &ignore));
        let prot = [Processor::ProtectedBlocks(&["minecraft:bedrock"])];
        assert!(processor_protects("bedrock", &prot));
        assert!(!processor_protects("minecraft:stone", &prot));
        // Horizon `JigsawReplacement`: only structure_void
        // (or an unparseable final_state) stamps nothing;
        // air is a real final_state and stamps, clearing
        // the world block subject to the stamper's
        // skip_air policy. State properties compare by
        // block name, as Horizon's parsed state does.
        assert_eq!(jigsaw_replacement("minecraft:jigsaw",
                                      "minecraft:air"),
                   Some("minecraft:air"));
        assert_eq!(jigsaw_replacement("minecraft:jigsaw",
                                      "minecraft:structure_void"),
                   None);
        assert_eq!(jigsaw_replacement(
                       "minecraft:jigsaw",
                       "minecraft:structure_void[]"), None);
        assert_eq!(jigsaw_replacement("minecraft:jigsaw", ""),
                   None);
        assert_eq!(jigsaw_replacement(
                       "minecraft:jigsaw",
                       "minecraft:oak_stairs[facing=east]"),
                   Some("minecraft:oak_stairs[facing=east]"));
        assert_eq!(jigsaw_replacement("minecraft:jigsaw",
                                      "minecraft:oak_planks"),
                   Some("minecraft:oak_planks"));
        assert_eq!(jigsaw_replacement("minecraft:stone",
                                      "minecraft:air"),
                   Some("minecraft:stone"));
        // Missing-vs-empty final_state decision pin
        // (Horizon processor.rs/legacy.rs): a missing
        // prop stamps air, a present-but-empty prop
        // stamps nothing -- the two must not collapse.
        assert_eq!(jigsaw_replacement_prop("minecraft:jigsaw",
                                           None),
                   Some("minecraft:air"));
        assert_eq!(jigsaw_replacement_prop("minecraft:jigsaw",
                                           Some("")),
                   None);
        assert_eq!(jigsaw_replacement_prop(
                       "minecraft:jigsaw",
                       Some("minecraft:structure_void")),
                   None);
        assert_eq!(jigsaw_replacement_prop(
                       "minecraft:jigsaw",
                       Some("minecraft:oak_planks")),
                   Some("minecraft:oak_planks"));
        assert_eq!(jigsaw_replacement_prop("minecraft:stone",
                                           None),
                   Some("minecraft:stone"));
        assert_eq!(jigsaw_replacement_prop("minecraft:stone",
                                           Some("")),
                   Some("minecraft:stone"));
        assert_eq!(lava_submerged_result("minecraft:oak_stairs",
                                         true, false),
                   "minecraft:lava");
        assert_eq!(lava_submerged_result("minecraft:stone",
                                         true, true),
                   "minecraft:stone");
        let mut cap = CappedBudget::new(2);
        assert!(cap.try_apply() && cap.try_apply());
        assert!(!cap.try_apply() && cap.remaining() == 0);
        // Rule: input + location + probability, first match.
        const RULES: &[ProcessorRule] = &[
            ProcessorRule { input: "minecraft:stone",
                            location: Some("minecraft:water"),
                            output: "minecraft:mossy_cobblestone",
                            probability: 1.0,
                            pos: PosPredicate::Always },
            ProcessorRule { input: "minecraft:stone",
                            location: None,
                            output: "minecraft:cobblestone",
                            probability: 0.5,
                            pos: PosPredicate::Always },
        ];
        let rule = [Processor::Rule(RULES)];
        assert_eq!(process_block_name_at(
            "minecraft:stone", Some("minecraft:water"), &rule, 0.9),
            "minecraft:mossy_cobblestone");
        assert_eq!(process_block_name_at(
            "minecraft:stone", Some("minecraft:air"), &rule, 0.1),
            "minecraft:cobblestone");
        assert_eq!(process_block_name_at(
            "minecraft:stone", None, &rule, 0.9),
            "minecraft:stone");
        const SWAP: &[(&str, &str)] =
            &[("minecraft:stone", "minecraft:andesite")];
        assert_eq!(process_block_name(
            "minecraft:stone", &[Processor::BlockSwap(SWAP)], 0.0),
            "minecraft:andesite");
    }

    #[test]
    fn lane8_bounds_alias_adaptation_start_checks() {
        let a = BoundingBox3::new((5, 70, 5), (0, 60, 0));
        assert_eq!(a.min, (0, 60, 0));
        assert!(a.contains((5, 70, 5)) && !a.contains((6, 70, 5)));
        assert!(a.intersects(&BoundingBox3::new((5, 70, 5),
                                                (9, 80, 9))));
        assert!(a.is_close_to_chunk(0, 0, 0));
        assert!(!a.is_close_to_chunk(10, 10, 0));
        let mut enc = a;
        enc.encapsulate(&BoundingBox3::new((-3, 50, 2), (2, 65, 20)));
        assert_eq!(enc.min, (-3, 50, 0));
        assert_eq!(enc.max, (5, 70, 20));
        assert_eq!(Junction::new((1, 64, 2), 63, 66).delta_y, 3);
        for name in ["none", "beard_thin", "beard_box", "bury",
                     "encapsulate"] {
            assert_eq!(TerrainAdaptation::from_name(name)
                           .unwrap().name(), name);
        }
        assert_eq!(TerrainAdaptation::None.kernel(0, 0), 0.0);
        assert!(TerrainAdaptation::Bury.kernel(0, 0) > 0.0);
        assert!(TerrainAdaptation::BeardBox.kernel(0, 5) < 0.0);
        assert_eq!(TerrainAdaptation::BeardThin.kernel(99, 0), 0.0);
        const ALIASES: &[PoolAlias] = &[
            PoolAlias::Direct { alias: "a", target: "b" },
            PoolAlias::Random { alias: "r",
                targets: &[("x", 0), ("y", 1)] },
        ];
        let mut rng = PyRandom::new(1);
        assert_eq!(resolve_pool_alias(ALIASES, "a", &mut rng), "b");
        assert_eq!(resolve_pool_alias(ALIASES, "r", &mut rng), "y");
        assert_eq!(resolve_pool_alias(ALIASES, "zzz", &mut rng), "zzz");
        // live48 weighted delegation: boundary draw selects
        // the next entry, zero weights never win.
        let w = [2, 0, 3];
        assert_eq!(weighted_position(3, |i| w[i], 0, 5), Some(0));
        assert_eq!(weighted_position(3, |i| w[i], 1, 5), Some(0));
        assert_eq!(weighted_position(3, |i| w[i], 2, 5), Some(2));
        assert_eq!(weighted_position(3, |i| w[i], 4, 5), Some(2));
        // ApplyRandom through live48 weighted: roll 0 picks
        // the first positive list, roll >= 1 keeps current.
        const AR_INNER: &[Processor] =
            &[Processor::SetBlock("minecraft:andesite")];
        const AR_LISTS: &[(i32, &[Processor])] =
            &[(0, &[]), (1, AR_INNER)];
        assert_eq!(process_block_name(
            "minecraft:stone", &[Processor::ApplyRandom(AR_LISTS)],
            0.0), "minecraft:andesite");
        assert_eq!(process_block_name(
            "minecraft:stone", &[Processor::ApplyRandom(AR_LISTS)],
            1.0), "minecraft:stone");
        let checks = StartChecks {
            biome_radius_chunks: Some(1), liquid_top: true,
            terrain_radius_chunks: Some(1),
            terrain_range: Some(10),
            min_y: Some(50), max_y: Some(120),
        };
        assert!(checks.pass((0, 0), 64, 63, &mut |_, _| true,
                            &mut |_, _| 70));
        assert!(!checks.pass((0, 0), 64, 63, &mut |x, _| x < 16,
                             &mut |_, _| 70));
        assert!(!checks.pass((0, 0), 64, 63, &mut |_, _| true,
                             &mut |_, _| 60));
        assert!(!checks.pass((0, 0), 200, 63, &mut |_, _| true,
                             &mut |_, _| 70));
        assert!(StartChecks::default().pass(
            (5, 5), -60, 63, &mut |_, _| false, &mut |_, _| 0));
    }

    #[test]
    fn horizon_rotation_and_transform_delegation() {
        // Dir::rotated is Horizon Rotation::rotate_direction:
        // clockwise quarter turns, vertical dirs unchanged,
        // counts wrap in both directions.
        assert_eq!(Dir::North.rotated(1), Dir::East);
        assert_eq!(Dir::East.rotated(1), Dir::South);
        assert_eq!(Dir::East.rotated(-1), Dir::North);
        assert_eq!(Dir::East.rotated(5), Dir::South);
        assert_eq!(Dir::Up.rotated(1), Dir::Up);
        assert_eq!(Dir::Down.rotated(3), Dir::Down);
        // Adapter step 5: Dir::rotated is the adapter's
        // horizon_direction_rotated for every dir and
        // count, extremes included (rem_euclid wrap:
        // i32::MIN -> 0 turns, i32::MAX -> 3), and the
        // imported horizon_rotation is the deleted local
        // copy's Rotation::ALL[rem_euclid(4)] mapping.
        for dir in [Dir::East, Dir::South, Dir::West,
                    Dir::North, Dir::Up, Dir::Down] {
            for rot in (-9..=9).chain([i32::MIN, i32::MIN + 1,
                                        i32::MAX - 1, i32::MAX]) {
                assert_eq!(dir.rotated(rot).horizon(),
                    crate::horizon_adapter::
                        horizon_direction_rotated(
                            dir.horizon(), rot),
                    "{dir:?} rot {rot}");
                assert_eq!(
                    crate::horizon_adapter::horizon_rotation(rot),
                    horizon_world::worldgen::structure::
                        Rotation::ALL[rot.rem_euclid(4) as usize],
                    "rot {rot}");
            }
        }
        assert_eq!(Dir::East.rotated(i32::MIN), Dir::East);
        assert_eq!(Dir::East.rotated(i32::MAX), Dir::North);
        assert!(Dir::East.is_horizontal());
        assert!(!Dir::Up.is_horizontal());
        // Connector offsets rotate by Horizon
        // StructureTemplate::transform about the centre.
        let conn = Connector::new("s", "t", Dir::East, (4, 1, -2));
        assert_eq!(conn.rotated_offset(0), (4, 1, -2));
        assert_eq!(conn.rotated_offset(1), (2, 1, 4));
        assert_eq!(conn.rotated_offset(2), (-4, 1, 2));
        assert_eq!(conn.rotated_offset(3), (-2, 1, -4));
        assert_eq!(conn.rotated_offset(-1), (-2, 1, -4));
        // contains_box is the Free::fits container half.
        let container = BoundingBox3::new((0, 60, 0), (10, 70, 10));
        assert!(container.contains_box(
            &BoundingBox3::new((0, 60, 0), (10, 70, 10))));
        assert!(!container.contains_box(
            &BoundingBox3::new((0, 60, 0), (11, 70, 10))));
    }

    #[test]
    fn horizon_direction_and_projection_round_trip() {
        use horizon_core::geometry::Direction;
        for dir in [Dir::East, Dir::South, Dir::West, Dir::North,
                    Dir::Up, Dir::Down] {
            assert_eq!(Dir::from_horizon(dir.horizon()), dir);
            let n = dir.horizon().normal();
            assert_eq!(dir.vec(), (n[0], n[1], n[2]));
            assert_eq!(dir.opposite().horizon(),
                       dir.horizon().opposite());
        }
        // Every Horizon direction maps back, none is dropped.
        for dir in Direction::ALL {
            assert_eq!(Dir::from_horizon(dir).horizon(), dir);
        }
        assert_eq!(Dir::East.vec(), (1, 0, 0));
        assert_eq!(Dir::Down.opposite(), Dir::Up);
        for projection in [Projection::Rigid,
                           Projection::TerrainMatching] {
            assert_eq!(Projection::from_horizon(
                           projection.horizon()), projection);
            assert_eq!(Projection::from_saved_name(
                           projection.saved_name()),
                       Some(projection));
        }
        assert_eq!(Projection::Rigid.saved_name(), "rigid");
        assert_eq!(Projection::TerrainMatching.saved_name(),
                   "terrain_matching");
        // Adapter step 5: saved_name/from_saved_name are
        // the adapter pair behind the lane signatures,
        // strict on unknown/case-mismatched names exactly
        // as the deleted local scan was.
        for projection in [Projection::Rigid,
                           Projection::TerrainMatching] {
            assert_eq!(projection.saved_name(),
                crate::horizon_adapter::horizon_projection_name(
                    projection.horizon()));
            assert_eq!(Projection::from_saved_name(
                           projection.saved_name()),
                       crate::horizon_adapter::
                           horizon_projection_from_name(
                               projection.saved_name())
                           .map(Projection::from_horizon));
        }
        for bogus in ["", "Rigid", "RIGID", "terrain-matching",
                      "terrain_matching ", " rigid"] {
            assert_eq!(Projection::from_saved_name(bogus), None,
                       "{bogus:?}");
        }
        assert!(Joint::Rollable.rollable());
        assert_eq!(Joint::from_rollable(false), Joint::Aligned);
    }

    #[test]
    fn horizon_jigsaw_record_and_can_attach() {
        let mut street = Connector::new("street", "streets",
                                        Dir::East, (4, 0, 0));
        let record = street.horizon_jigsaw((10, 64, -3), Dir::East);
        assert_eq!(record.pos, [10, 64, -3]);
        assert_eq!(record.front,
                   horizon_core::geometry::Direction::East);
        assert_eq!(record.top,
                   horizon_core::geometry::Direction::Up);
        assert!(record.rollable);
        assert_eq!(record.name.as_deref(), Some("street"));
        assert_eq!(&*record.pool, "streets");
        assert_eq!(&*record.target, "street");
        // Opposite fronts, same name: attaches, either joint.
        let mate = Connector::new("street", "streets",
                                  Dir::West, (-4, 0, 0));
        assert!(can_attach(&street, &mate, Dir::East, Dir::West));
        street.joint = Joint::Aligned;
        assert!(can_attach(&street, &mate, Dir::East, Dir::West));
        // Same-facing fronts never attach.
        assert!(!can_attach(&street, &mate, Dir::East, Dir::East));
        // A house-side connector does not mate a street.
        let house = Connector::new("house", "houses",
                                   Dir::West, (-3, 0, 0));
        assert!(!can_attach(&street, &house, Dir::East, Dir::West));
        // Aligned vertical pair still mates (shared north top).
        let mut up = Connector::new("tower", "towers", Dir::Up,
                                    (0, 3, 0));
        up.joint = Joint::Aligned;
        let down = Connector::new("tower", "towers", Dir::Down,
                                  (0, 0, 0));
        assert!(can_attach(&up, &down, Dir::Up, Dir::Down));
        assert_eq!(up.horizon_jigsaw((0, 0, 0), Dir::Up).top,
                   down.horizon_jigsaw((0, 0, 0), Dir::Down).top);
    }

    #[test]
    fn candidates_carry_resolved_pool_without_relookup() {
        // Regression for the pool-reference carry in
        // `Pick`/`Drawing`/`Candidates`: the pick sequence
        // and gates are exactly the name-lookup version's
        // (vanilla guaranteed first, weighted copies, limit
        // gate, then fallback; YUNG priority first, the
        // rest without replacement, fallback last), and
        // `pool_ref` is the very pool each entry indexes.
        let mut pools = HashMap::new();
        pools.insert("target", TemplatePool {
            name: "target", fallback: Some("fallback"),
            elements: vec![
                PoolElement::new("guaranteed".into(), 1,
                                 Projection::Rigid)
                    .with_guaranteed(),
                PoolElement::new("weighted".into(), 3,
                                 Projection::Rigid),
                PoolElement::new("limited".into(), 1,
                                 Projection::Rigid)
                    .with_limit("cap", 0, 0),
            ],
        });
        pools.insert("fallback", TemplatePool {
            name: "fallback", fallback: None,
            elements: vec![PoolElement::new(
                "term".into(), 1, Projection::Rigid)],
        });
        let counts = HashMap::new();
        let mut rng = PyRandom::new(7);
        let mut candidates = Candidates::new(
            Draws::Vanilla, &pools, "target",
            Some("fallback"), true, &mut rng);
        let mut picks = Vec::new();
        while let Some(pick) = candidates.next(
            &pools, &counts, 0, &mut rng)
        {
            assert!(std::ptr::eq(
                pick.pool_ref, &pools[pick.pool_ref.name]));
            picks.push((pick.pool_ref.name, pick.entry));
        }
        assert_eq!(picks.first(), Some(&("target", 0)));
        assert_eq!(picks.last(), Some(&("fallback", 0)));
        assert_eq!(picks.iter()
                       .filter(|&&p| p == ("target", 1))
                       .count(), 3);
        // Cap 0: the limited entry is gated out whole.
        assert!(!picks.contains(&("target", 2)));
        assert_eq!(picks.len(), 5);

        let mut pools = HashMap::new();
        pools.insert("target", TemplatePool {
            name: "target", fallback: Some("fallback"),
            elements: vec![
                PoolElement::new("priority".into(), 1,
                                 Projection::Rigid)
                    .with_yung_priority(),
                PoolElement::new("a".into(), 1,
                                 Projection::Rigid),
                PoolElement::new("b".into(), 1,
                                 Projection::Rigid),
            ],
        });
        pools.insert("fallback", TemplatePool {
            name: "fallback", fallback: None,
            elements: vec![PoolElement::new(
                "term".into(), 1, Projection::Rigid)],
        });
        let mut rng = PyRandom::new(7);
        let mut candidates = Candidates::new(
            Draws::Yung, &pools, "target",
            Some("fallback"), true, &mut rng);
        let mut picks = Vec::new();
        while let Some(pick) = candidates.next(
            &pools, &counts, 0, &mut rng)
        {
            assert!(std::ptr::eq(
                pick.pool_ref, &pools[pick.pool_ref.name]));
            picks.push((pick.pool_ref.name, pick.entry));
        }
        assert_eq!(picks.first(), Some(&("target", 0)));
        assert_eq!(picks.last(), Some(&("fallback", 0)));
        let mut target_entries: Vec<usize> = picks.iter()
            .filter(|&&(name, _)| name == "target")
            .map(|&(_, entry)| entry).collect();
        target_entries.sort_unstable();
        assert_eq!(target_entries, vec![0, 1, 2]);
        assert_eq!(picks.len(), 4);
    }

    #[test]
    fn horizon_bounding_box_surface() {
        let a = BoundingBox3::new((0, 60, 0), (5, 70, 9));
        assert_eq!(a.span(), (6, 11, 10));
        assert_eq!(a.volume(), 6 * 11 * 10);
        let corners = a.corners();
        assert_eq!(corners[0], a.min);
        assert_eq!(corners[7], a.max);
        assert!(corners.iter().all(|c| a.contains(*c)));
        // Horizon centre (min + span/2) vs shipped centre
        // ((min + max)/2): same on odd spans, one apart on
        // even spans.
        assert_eq!(a.horizon_center(), (3, 65, 5));
        assert_eq!(a.center(), (2, 65, 4));
        let odd = BoundingBox3::new((0, 0, 0), (4, 4, 4));
        assert_eq!(odd.horizon_center(), odd.center());
        // inflated delegates to Horizon's inflated(xz, y) when
        // dx == dz, and stays per-axis otherwise.
        assert_eq!(a.inflated(2, 3, 2), a.inflated_xz_y(2, 3));
        assert_eq!(a.inflated_xz_y(2, 3).min, (-2, 57, -2));
        assert_eq!(a.inflated_xz_y(2, 3).max, (7, 73, 11));
        assert_eq!(a.inflated(1, 0, 4).min, (-1, 60, -4));
        assert_eq!(a.inflated(1, 0, 4).max, (6, 70, 13));
        // contains_box: inside, flush, and poking out.
        assert!(a.contains_box(&BoundingBox3::new((1, 61, 1),
                                                  (4, 69, 8))));
        assert!(a.contains_box(&a));
        assert!(!a.contains_box(&BoundingBox3::new((1, 61, 1),
                                                   (6, 69, 8))));
        assert!(!a.contains_box(&BoundingBox3::new((1, 59, 1),
                                                   (4, 69, 8))));
        // FreeSpace::fits (the live container check): centre
        // (0,64,0), distance 80 contains a flush piece,
        // rejects one column past the wall on any axis, and
        // a rejected candidate leaves free space unchanged
        // (QA R3/R4: touching accepted, 1-block overlap and
        // protrusion rejected, rejection atomic).
        let free = FreeSpace::new(
            BoundingBox3 {
                min: (-80, -16, -80), max: (80, 144, 80) },
            vec![BoundingBox3::new((0, 64, 0),
                                   (4, 67, 4))],
        );
        assert!(free.fits(&BoundingBox3::new((75, 64, 75),
                                             (79, 67, 79))));
        assert!(!free.fits(&BoundingBox3::new((77, 64, 75),
                                              (81, 67, 79))));
        assert!(!free.fits(&BoundingBox3::new((0, 142, 0),
                                              (4, 145, 4))));
        assert!(free.fits(&BoundingBox3::new((5, 64, 0),
                                             (8, 67, 4))));
        assert!(!free.fits(&BoundingBox3::new((4, 64, 0),
                                              (8, 67, 4))));
        assert_eq!(free.removed.len(), 1);
        // remove() pruning keeps the same union: covered
        // boxes add nothing, covering boxes replace theirs.
        let mut free = free;
        free.remove(BoundingBox3::new((1, 64, 1), (2, 65, 2)));
        assert_eq!(free.removed.len(), 1);
        free.remove(BoundingBox3::new((0, 64, 0), (9, 67, 9)));
        assert_eq!(free.removed.len(), 1);
        assert!(!free.fits(&BoundingBox3::new((9, 64, 0),
                                              (12, 67, 4))));
        // is_close_to_chunk reach, both signs of chunk coords.
        assert!(!a.is_close_to_chunk(1, 0, 0));
        assert!(a.is_close_to_chunk(0, 0, 0));
        assert!(a.is_close_to_chunk(1, 0, 11));
        assert!(!a.is_close_to_chunk(1, 0, 10));
        assert!(!a.is_close_to_chunk(-1, -1, 0));
        assert!(a.is_close_to_chunk(-1, -1, 1));
        assert!(!a.is_close_to_chunk(-2, 0, 0));
    }

    #[test]
    fn horizon_junction_round_trip() {
        let junction = Junction::new((10, 66, -4), 63, 66)
            .with_dest_projection(Projection::Rigid);
        let record = junction.horizon();
        assert_eq!(record.source_x, 10);
        assert_eq!(record.source_ground_y, 63);
        assert_eq!(record.source_z, -4);
        assert_eq!(record.delta_y, 3);
        assert_eq!(record.dest_projection,
                   Projection::Rigid.horizon());
        assert_eq!(Junction::from_horizon(record), junction);
        // Assembly records it both ways, as Horizon does:
        // the parent piece's junction names the child's
        // projection, the child's names the parent's.
        let pools = village_pools();
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(edge_connectors("street", "streets",
                                             9, 9));
        let mut rng = PyRandom::new(42);
        let (pieces, junctions) = assemble_with_junctions(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig::default(), &mut rng, &sizes,
            &mut |_, _| 64);
        assert!(pieces.len() > 1);
        assert!(!junctions[0].is_empty());
        for junction in &junctions[0] {
            // Streets are terrain-matching in village_pools.
            assert_eq!(junction.dest_projection,
                       Projection::TerrainMatching);
        }
        // Every child's first junction points back at its
        // parent; depth-1 streets point at the rigid start.
        for (piece, owned) in pieces.iter().zip(&junctions) {
            if piece.depth == 1 {
                assert_eq!(owned[0].dest_projection,
                           Projection::Rigid);
            }
        }
    }

    #[test]
    fn max_pieces_is_a_hard_cap() {
        // One parent with four connectors must not overshoot
        // the cap between queue checks.
        let pools = village_pools();
        let start = PoolElement::new("center".into(), 1,
                                     Projection::TerrainMatching)
            .with_connectors(edge_connectors("street", "streets",
                                             9, 9));
        let mut rng = PyRandom::new(42);
        let pieces = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { max_pieces: 3,
                             ..AssemblyConfig::default() },
            &mut rng, &sizes, &mut |_, _| 64);
        assert_eq!(pieces.len(), 3);
    }

    #[test]
    fn vertical_rollable_joint_rolls_aligned_keeps_parent_rot() {
        let mut pools = HashMap::new();
        pools.insert("tower", TemplatePool {
            name: "tower", fallback: None,
            elements: vec![PoolElement::new(
                "house".into(), 1, Projection::Rigid)
                .with_connectors(vec![Connector::new(
                    "tower", "nowhere", Dir::Down, (0, 0, 0))])],
        });
        let start_with = |joint: Joint| {
            let mut conn = Connector::new("tower", "tower",
                                          Dir::Up, (0, 4, 0));
            conn.joint = joint;
            PoolElement::new("center".into(), 1,
                             Projection::Rigid)
                .with_connectors(vec![conn])
        };
        // Rollable: shuffled rotations, so seeds disagree.
        let mut rots = Vec::new();
        for seed in 0..24 {
            let mut rng = PyRandom::new(seed);
            let pieces = assemble(
                &pools, &start_with(Joint::Rollable),
                0, 64, 0, 1, AssemblyConfig::default(),
                &mut rng, &sizes, &mut |_, _| 64);
            assert_eq!(pieces.len(), 2);
            rots.push(pieces[1].rot);
        }
        assert!(rots.iter().any(|&r| r != rots[0]),
                "rollable tower never rolled: {rots:?}");
        // Aligned: always the parent rotation.
        for seed in 0..8 {
            let mut rng = PyRandom::new(seed);
            let pieces = assemble(
                &pools, &start_with(Joint::Aligned),
                0, 64, 0, 1, AssemblyConfig::default(),
                &mut rng, &sizes, &mut |_, _| 64);
            assert_eq!(pieces[1].rot, 1);
        }
    }

    #[test]
    fn vertical_stacking_is_flush() {
        // Exterior rigid vertical joints stack flush:
        // the synthesized `Up` connector marks the
        // flush plane at offset = height (dimensions'
        // end-city tower), the mate `Down` sits at
        // offset 0, so a 4-tall start at base 64
        // carries its child at 68, not 69 with an
        // empty layer between. The junction delta
        // drops the step too, so ground Y is shared.
        let tower = |mate: Connector| {
            let mut pools = HashMap::new();
            pools.insert("tower", TemplatePool {
                name: "tower", fallback: None,
                elements: vec![PoolElement::new(
                    "house".into(), 1, Projection::Rigid)
                    .with_connectors(vec![mate])],
            });
            pools
        };
        let start = |conn: Connector| {
            PoolElement::new("center".into(), 1,
                             Projection::Rigid)
                .with_connectors(vec![conn])
        };
        let mut rng = PyRandom::new(3);
        let (pieces, junctions) = assemble_with_junctions(
            &tower(Connector::new(
                "tower", "nowhere", Dir::Down, (0, 0, 0))),
            &start(Connector::new(
                "tower", "tower", Dir::Up, (0, 4, 0))),
            0, 64, 0, 0, AssemblyConfig::default(),
            &mut rng, &sizes, &mut |_, _| 64);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[1].base_y, 68);
        assert_eq!(pieces[1].ground_y(),
                   pieces[0].ground_y());
        assert_eq!(junctions[0][0].delta_y, 4);
        assert_eq!(junctions[1][0].delta_y, -4);
        // Downward stacking is flush too: a `Down`
        // connector at the parent base carries the
        // child (mate `Up` at its height) directly
        // below, base 60 for a 4-tall child.
        let mut rng = PyRandom::new(3);
        let pieces = assemble(
            &tower(Connector::new(
                "tower", "nowhere", Dir::Up, (0, 4, 0))),
            &start(Connector::new(
                "tower", "tower", Dir::Down, (0, 0, 0))),
            0, 64, 0, 0, AssemblyConfig::default(),
            &mut rng, &sizes, &mut |_, _| 64);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[1].base_y, 60);
        assert_eq!(pieces[1].ground_y(),
                   pieces[0].ground_y());
    }

    #[test]
    fn rigid_child_of_terrain_parent_projects_to_heightmap() {
        // Horizon: only rigid-of-rigid keeps the parent Y.
        let mut pools = HashMap::new();
        pools.insert("houses", TemplatePool {
            name: "houses", fallback: None,
            elements: vec![PoolElement::new(
                "house".into(), 1, Projection::Rigid)
                .with_connectors(edge_connectors(
                    "house", "nowhere", 7, 7))],
        });
        let start = PoolElement::new("center".into(), 1,
                                     Projection::TerrainMatching)
            .with_connectors(vec![edge_connector(
                "house", "houses", Dir::East, 9, 9)]);
        let mut rng = PyRandom::new(5);
        let pieces = assemble(&pools, &start, 0, 64, 0, 0,
                              AssemblyConfig::default(), &mut rng,
                              &sizes, &mut |_, _| 80);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[1].base_y, 80);
    }

    #[test]
    fn expansion_hack_reserves_room_above_child() {
        // Street east of the centre carries an inward-facing
        // house connector, so with the hack its collision box
        // grows to base_y + 5; a tower piece overlapping the
        // street footprint at that height then cannot also
        // place, whichever of the two the shuffle tries first.
        let mut pools = HashMap::new();
        pools.insert("streets", TemplatePool {
            name: "streets", fallback: None,
            elements: vec![PoolElement::new(
                "street".into(), 1, Projection::Rigid)
                .with_connectors(vec![
                    edge_connector("street", "nowhere",
                                   Dir::West, 5, 9),
                    Connector::new("house", "houses",
                                   Dir::West, (2, 0, 0)),
                ])],
        });
        pools.insert("houses", TemplatePool {
            name: "houses", fallback: None,
            elements: vec![PoolElement::new(
                "house".into(), 1, Projection::Rigid)
                .with_connectors(edge_connectors(
                    "house", "nowhere", 7, 7))],
        });
        pools.insert("tower", TemplatePool {
            name: "tower", fallback: None,
            elements: vec![PoolElement::new(
                "house".into(), 1, Projection::Rigid)
                .with_connectors(vec![Connector::new(
                    "tower", "nowhere", Dir::Down, (0, 0, 0))])],
        });
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(vec![
                edge_connector("street", "streets",
                               Dir::East, 9, 9),
                Connector::new("tower", "tower",
                               Dir::Up, (4, 4, 0)),
            ]);
        for (hack, want) in [(false, 3), (true, 2)] {
            let mut rng = PyRandom::new(11);
            let pieces = assemble(
                &pools, &start, 0, 64, 0, 0,
                AssemblyConfig { use_expansion_hack: hack,
                                 ..AssemblyConfig::default() },
                &mut rng, &sizes, &mut |_, _| 64);
            assert_eq!(pieces.len(), want,
                       "hack {hack}: {pieces:?}");
        }
    }

    #[test]
    fn processors_run_as_a_pipeline() {
        // Horizon `process_list`: each processor transforms
        // the previous output; unmapped blocks pass through
        // instead of ending the list.
        let mossy_then_blackstone = [Processor::Mossify(1.0),
                                     Processor::BlackstoneReplace];
        assert_eq!(process_block_name(
            "minecraft:cobblestone", &mossy_then_blackstone, 0.0),
            "minecraft:blackstone");
        const SWAP: &[(&str, &str)] =
            &[("minecraft:oak_planks", "minecraft:birch_planks")];
        let unmapped_then_swap = [Processor::Mossify(1.0),
                                  Processor::BlockSwap(SWAP)];
        assert_eq!(process_block_name(
            "minecraft:oak_planks", &unmapped_then_swap, 0.0),
            "minecraft:birch_planks");
        // Waxed copper passes through to later processors.
        let waxed_then_swap = [Processor::CopperOxidize(1.0),
                               Processor::BlockSwap(&[
                                   ("minecraft:waxed_copper_block",
                                    "minecraft:copper_block")])];
        assert_eq!(process_block_name(
            "minecraft:waxed_copper_block", &waxed_then_swap, 0.0),
            "minecraft:copper_block");
        // Later chance processors get a decorrelated roll:
        // roll 0.0 derives ~0.618 for the second one, and
        // a slab mossifies when that draw is under the
        // block-age mossiness (Horizon slabs arm, no gate).
        let two_chances = [Processor::Mossify(0.0),
                           Processor::BlockAge(0.7)];
        assert_eq!(process_block_name(
            "minecraft:stone_brick_slab", &two_chances, 0.0),
            "minecraft:mossy_stone_brick_slab");
        let two_chances = [Processor::Mossify(0.0),
                           Processor::BlockAge(0.5)];
        assert_eq!(process_block_name(
            "minecraft:stone_brick_slab", &two_chances, 0.0),
            "minecraft:stone_brick_slab");
    }

    #[test]
    fn horizon_connector_target_name_and_priorities() {
        // Street connector mates a building entrance, not a
        // street-named connector (Horizon Jigsaw::target).
        let street = Connector::new("street", "houses",
                                    Dir::East, (4, 0, 0))
            .with_target_name("building_entrance")
            .with_priorities(3, 2);
        let record = street.horizon_jigsaw((0, 64, 0), Dir::East);
        assert_eq!(&*record.target, "building_entrance");
        assert_eq!(record.placement_priority, 3);
        assert_eq!(record.selection_priority, 2);
        let door = Connector::new("building_entrance", "streets",
                                  Dir::West, (-3, 0, 0));
        assert!(can_attach(&street, &door, Dir::East, Dir::West));
        let other = Connector::new("street", "streets",
                                   Dir::West, (-4, 0, 0));
        assert!(!can_attach(&street, &other, Dir::East, Dir::West));
        // Assembly follows the target name too.
        let mut pools = HashMap::new();
        pools.insert("houses", TemplatePool {
            name: "houses", fallback: None,
            elements: vec![PoolElement::new(
                "house".into(), 1, Projection::Rigid)
                .with_connectors(vec![door])],
        });
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(vec![street]);
        let mut rng = PyRandom::new(1);
        let pieces = assemble(&pools, &start, 0, 64, 0, 0,
                              AssemblyConfig::default(), &mut rng,
                              &sizes, &mut |_, _| 64);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[1].template, "house");
    }

    #[test]
    fn horizon_selection_and_placement_priorities() {
        let pools = village_pools();
        // Selection: two east connectors, the high-priority
        // street connector is tried first despite the shuffle;
        // the cap leaves room for one child only.
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(vec![
                edge_connector("house", "houses", Dir::East, 9, 9),
                edge_connector("street", "streets", Dir::East, 9, 9)
                    .with_priorities(0, 10),
            ]);
        for seed in 0..8 {
            let mut rng = PyRandom::new(seed);
            let pieces = assemble(
                &pools, &start, 0, 64, 0, 0,
                AssemblyConfig { max_pieces: 2,
                                 ..AssemblyConfig::default() },
                &mut rng, &sizes, &mut |_, _| 64);
            assert_eq!(pieces[1].template, "street",
                       "seed {seed}: {pieces:?}");
        }
        // Placement: east house via priority 0, west house via
        // priority 5; both place, then the west house expands
        // first, so the one grandchild lands on the west side.
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(vec![
                edge_connector("house", "houses", Dir::East, 9, 9),
                edge_connector("house", "houses", Dir::West, 9, 9)
                    .with_priorities(5, 0),
            ]);
        for seed in 0..8 {
            let mut rng = PyRandom::new(seed);
            let pieces = assemble(
                &pools, &start, 0, 64, 0, 0,
                AssemblyConfig { max_pieces: 4,
                                 ..AssemblyConfig::default() },
                &mut rng, &sizes, &mut |_, _| 64);
            assert_eq!(pieces.len(), 4, "seed {seed}");
            assert!(pieces[3].cx < 0,
                    "seed {seed}: grandchild not west: {pieces:?}");
        }
    }

    #[test]
    fn horizon_empty_element_ends_connector() {
        // Pool of only the empty element, fallback terminators:
        // drawing empty ends the connector, no terminator.
        let mut pools = village_pools();
        pools.insert("streets", TemplatePool {
            name: "streets", fallback: Some("terminators"),
            elements: vec![PoolElement::new(
                "minecraft:empty".into(), 1,
                Projection::TerrainMatching)],
        });
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(edge_connectors("street", "streets",
                                             9, 9));
        let mut rng = PyRandom::new(1);
        let pieces = assemble(&pools, &start, 0, 64, 0, 0,
                              AssemblyConfig::default(), &mut rng,
                              &sizes, &mut |_, _| 64);
        assert_eq!(pieces.len(), 1);
        // Empty start places nothing.
        let empty = PoolElement::new("minecraft:empty".into(), 1,
                                     Projection::Rigid);
        let mut rng = PyRandom::new(1);
        assert!(assemble(&pools, &empty, 0, 64, 0, 0,
                         AssemblyConfig::default(), &mut rng,
                         &sizes, &mut |_, _| 64).is_empty());
    }

    #[test]
    fn horizon_guaranteed_limited_ignore_bounds() {
        // Guaranteed house beats a weight-150 street.
        let mut pools = HashMap::new();
        pools.insert("mix", TemplatePool {
            name: "mix", fallback: None,
            elements: vec![
                PoolElement::new("street".into(), 150,
                                 Projection::Rigid)
                    .with_connectors(edge_connectors(
                        "street", "nowhere", 5, 9)),
                PoolElement::new("house".into(), 1,
                                 Projection::Rigid)
                    .with_connectors(edge_connectors(
                        "house", "nowhere", 7, 7))
                    .with_guaranteed(),
            ],
        });
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(vec![
                edge_connector("house", "mix", Dir::East, 9, 9)
                    .with_priorities(0, 10),
                edge_connector("street", "mix", Dir::East, 9, 9),
            ]);
        // House connector first; guaranteed house beats the
        // weight-150 street; cap at one child.
        let mut rng = PyRandom::new(1);
        let pieces = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { max_pieces: 2,
                             ..AssemblyConfig::default() },
            &mut rng, &sizes, &mut |_, _| 64);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[1].template, "house");
        // Limit: at most one house per assembly.
        let mut pools = village_pools();
        for e in &mut pools.get_mut("houses").unwrap().elements {
            *e = e.clone().with_limit("house", 1, 0);
        }
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(edge_connectors("house", "houses",
                                             9, 9));
        let mut rng = PyRandom::new(1);
        let pieces = assemble(&pools, &start, 0, 64, 0, 0,
                              AssemblyConfig::default(), &mut rng,
                              &sizes, &mut |_, _| 64);
        assert_eq!(pieces.iter()
                   .filter(|p| p.template == "house").count(), 1);
        // Min depth: houses below a depth-0 parent are gated.
        let mut pools = village_pools();
        for e in &mut pools.get_mut("houses").unwrap().elements {
            *e = e.clone().with_limit("house", 9, 1);
        }
        let mut rng = PyRandom::new(1);
        let pieces = assemble(&pools, &start, 0, 64, 0, 0,
                              AssemblyConfig::default(), &mut rng,
                              &sizes, &mut |_, _| 64);
        assert!(pieces.iter().all(|p| p.template != "house"));
        // Ignore bounds is YUNG-only in Horizon: under YUNG
        // draws a house outside a tiny container still
        // places; under vanilla draws the flag is ignored.
        for (draws, ignore, want) in [
            (Draws::Yung, false, false),
            (Draws::Yung, true, true),
            (Draws::Vanilla, true, false),
        ] {
            let mut pools = village_pools();
            if ignore {
                for e in &mut pools.get_mut("houses").unwrap()
                    .elements
                {
                    *e = e.clone().with_ignore_bounds();
                }
            }
            let mut rng = PyRandom::new(1);
            let pieces = assemble_drawing(
                draws, &pools, &start, 0, 64, 0, 0,
                AssemblyConfig { max_distance: 6,
                                 ..AssemblyConfig::default() },
                &mut rng, &sizes, &mut |_, _| 64);
            assert_eq!(pieces.iter()
                       .any(|p| p.template == "house"), want,
                       "{draws:?} ignore={ignore}");
        }
    }

    #[test]
    fn horizon_junctions_and_aliases_recorded() {
        let pools = village_pools();
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_ground_level_delta(3)
            .with_connectors(vec![edge_connector(
                "street", "streets", Dir::East, 9, 9)]);
        let mut rng = PyRandom::new(1);
        let (pieces, junctions) = assemble_with_junctions(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { max_pieces: 2,
                             ..AssemblyConfig::default() },
            &mut rng, &sizes, &mut |_, _| 64);
        assert_eq!(pieces.len(), 2);
        assert_eq!(junctions.len(), 2);
        // Rigid/rigid, connector at y 64, ground delta 3.
        assert_eq!(junctions[0].len(), 1);
        assert_eq!(junctions[0][0].source, (5, 64, 0));
        assert_eq!(junctions[0][0].source_ground_y, 67);
        assert_eq!(junctions[0][0].delta_y, 0);
        assert_eq!(junctions[1].len(), 1);
        assert_eq!(junctions[1][0].source, (4, 64, 0));
        // Street is terrain-matching: its own delta (1).
        assert_eq!(junctions[1][0].source_ground_y, 65);
        // Direct alias resolves the connector pool.
        const ALIASES: &[PoolAlias] = &[PoolAlias::Direct {
            alias: "alias_pool", target: "houses" }];
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(vec![edge_connector(
                "house", "alias_pool", Dir::East, 9, 9)]);
        let mut rng = PyRandom::new(1);
        let pieces = assemble_with_aliases(
            &pools, ALIASES, &start, 0, 64, 0, 0,
            AssemblyConfig { max_pieces: 2,
                             ..AssemblyConfig::default() },
            &mut rng, &sizes, &mut |_, _| 64);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[1].template, "house");
    }

    #[test]
    fn horizon_processor_discard_flood_age_obsidian() {
        assert!(processor_discards(&[Processor::DiscardInput]));
        assert!(!processor_discards(&[Processor::Nop]));
        assert_eq!(flood_air_result("minecraft:air", 40, 63),
                   "minecraft:water");
        assert_eq!(flood_air_result("minecraft:air", 63, 63),
                   "minecraft:air");
        assert_eq!(flood_air_result("minecraft:cave_air", 40, 63),
                   "minecraft:cave_air");
        assert_eq!(flood_air_result("minecraft:stone", 40, 63),
                   "minecraft:stone");
        // Horizon block_age obsidian arm ignores mossiness.
        assert_eq!(process_block_name(
            "minecraft:obsidian", &[Processor::BlockAge(0.0)], 0.1),
            "minecraft:crying_obsidian");
        assert_eq!(process_block_name(
            "minecraft:obsidian", &[Processor::BlockAge(1.0)], 0.5),
            "minecraft:obsidian");
    }

    #[test]
    fn wave2_yung_draws_priority_count_depth() {
        // Priority entry beats a weight-150 entry under YUNG
        // draws (no weighted draw for priority entries).
        let mut pools = HashMap::new();
        pools.insert("mix", TemplatePool {
            name: "mix", fallback: None,
            elements: vec![
                PoolElement::new("street".into(), 150,
                                 Projection::Rigid)
                    .with_connectors(edge_connectors(
                        "street", "nowhere", 5, 9)),
                PoolElement::new("house".into(), 1,
                                 Projection::Rigid)
                    .with_connectors(edge_connectors(
                        "street", "nowhere", 7, 7))
                    .with_yung_priority(),
            ],
        });
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(vec![edge_connector(
                "street", "mix", Dir::East, 9, 9)]);
        let mut rng = PyRandom::new(1);
        let pieces = assemble_drawing(
            Draws::Yung, &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { max_pieces: 2,
                             ..AssemblyConfig::default() },
            &mut rng, &sizes, &mut |_, _| 64);
        assert_eq!(pieces[1].template, "house");
        // max_count + min_required_depth gate YUNG draws.
        let mut pools = village_pools();
        for e in &mut pools.get_mut("houses").unwrap().elements {
            *e = e.clone().with_yung_limit("house", 1);
        }
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(edge_connectors("house", "houses",
                                             9, 9));
        let mut rng = PyRandom::new(1);
        let pieces = assemble_drawing(
            Draws::Yung, &pools, &start, 0, 64, 0, 0,
            AssemblyConfig::default(), &mut rng, &sizes,
            &mut |_, _| 64);
        assert_eq!(pieces.iter()
                   .filter(|p| p.template == "house").count(), 1);
        let mut pools = village_pools();
        for e in &mut pools.get_mut("houses").unwrap().elements {
            *e = e.clone().with_min_required_depth(1);
        }
        let mut rng = PyRandom::new(1);
        let pieces = assemble_drawing(
            Draws::Yung, &pools, &start, 0, 64, 0, 0,
            AssemblyConfig::default(), &mut rng, &sizes,
            &mut |_, _| 64);
        assert!(pieces.iter().all(|p| p.template != "house"));
    }

    #[test]
    fn wave2_nested_free_and_aligned_vertical_top() {
        // Interior connector (stepped position inside the
        // parent box): the child must fit inside the parent
        // (Horizon nested Free), so a 7-wide house inside a
        // 9-wide centre places, a second sibling overlapping
        // it does not.
        let mut pools = HashMap::new();
        pools.insert("inner", TemplatePool {
            name: "inner", fallback: None,
            elements: vec![PoolElement::new(
                "house".into(), 1, Projection::Rigid)
                .with_connectors(vec![Connector::new(
                    "house", "nowhere", Dir::West, (-3, 0, 0))])],
        });
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(vec![
                Connector::new("house", "inner", Dir::East,
                               (-4, 0, 0)),
                Connector::new("house", "inner", Dir::East,
                               (-4, 0, 0)),
            ]);
        let mut rng = PyRandom::new(1);
        let pieces = assemble(&pools, &start, 0, 64, 0, 0,
                              AssemblyConfig::default(), &mut rng,
                              &sizes, &mut |_, _| 64);
        // Connector-offset placement puts the 7-wide house
        // inside the 9-wide centre (nested container); the
        // second sibling overlaps it there and is rejected
        // whole, leaving exactly centre + one house.
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[1].template, "house");
        assert_eq!((pieces[1].cx, pieces[1].cz), (0, 0));
        // Aligned vertical: tops must agree after rotation.
        let up = Connector { joint: Joint::Aligned,
            ..Connector::new("t", "p", Dir::Up, (0, 0, 0)) };
        let down = Connector { joint: Joint::Aligned,
            ..Connector::new("t", "p", Dir::Down, (0, 0, 0)) };
        assert!(can_attach_rotated(&up, &down, Dir::Up, Dir::Down,
                                   1, 1));
        assert!(!can_attach_rotated(&up, &down, Dir::Up, Dir::Down,
                                    1, 2));
        let roll = Connector::new("t", "p", Dir::Up, (0, 0, 0));
        assert!(can_attach_rotated(&roll, &down, Dir::Up,
                                   Dir::Down, 1, 2));
    }

    #[test]
    fn wave2_processors_pick_capped_rule_pos() {
        const PICK: &[Processor] = &[Processor::Pick {
            block: "minecraft:stone",
            picks: &[(0.3, "minecraft:cobblestone"),
                     (0.6, "minecraft:andesite")],
            default: Some("minecraft:diorite"), redraw: false }];
        assert_eq!(process_block_name("minecraft:stone", PICK, 0.1),
                   "minecraft:cobblestone");
        assert_eq!(process_block_name("minecraft:stone", PICK, 0.5),
                   "minecraft:andesite");
        assert_eq!(process_block_name("minecraft:stone", PICK, 0.9),
                   "minecraft:diorite");
        assert_eq!(process_block_name("minecraft:dirt", PICK, 0.1),
                   "minecraft:dirt");
        // Capped post-pass: at most `limit` changes, unchanged
        // blocks do not spend the cap.
        let mut items = vec!["stone"; 10];
        let mut rng = PyRandom::new(1);
        let changed = apply_capped(&mut items, 3, &mut rng,
            &|_| Some("cobblestone"));
        assert_eq!(changed, 3);
        assert_eq!(items.iter()
                   .filter(|i| **i == "cobblestone").count(), 3);
        let mut items = vec!["stone"; 4];
        let changed = apply_capped(&mut items, 3, &mut rng,
            &|i| Some(*i));
        assert_eq!(changed, 0);
        // BlockRotSet: unlisted blocks always keep.
        const ROT: &[Processor] = &[Processor::BlockRotSet {
            rottable: &["minecraft:stone_bricks"],
            integrity: 0.5 }];
        assert!(block_rot_keeps("minecraft:dirt", ROT, 0.99));
        assert!(block_rot_keeps("minecraft:stone_bricks", ROT, 0.5));
        assert!(!block_rot_keeps("minecraft:stone_bricks", ROT, 0.9));
        assert_eq!(gravity_offset(&[Processor::GravityOffset(-2)]),
                   Some(-2));
        assert_eq!(gravity_offset(&[Processor::Gravity]), Some(0));
        // Rule position predicate: linear chance by distance,
        // y_value range.
        const RULES: &[ProcessorRule] = &[ProcessorRule {
            input: "minecraft:stone", location: None,
            output: "minecraft:cobblestone", probability: 1.0,
            pos: PosPredicate::Linear {
                min_chance: 1.0, max_chance: 0.0,
                min_dist: 0, max_dist: 10, axis: None } }];
        let near = ProcessorContext {
            world: (1, 64, 0), reference: (0, 64, 0),
            ..Default::default() };
        let far = ProcessorContext {
            world: (20, 64, 0), reference: (0, 64, 0),
            ..Default::default() };
        assert_eq!(process_block_name_ctx(
            "minecraft:stone", &near, &[Processor::Rule(RULES)], 0.5),
            "minecraft:cobblestone");
        assert_eq!(process_block_name_ctx(
            "minecraft:stone", &far, &[Processor::Rule(RULES)], 0.5),
            "minecraft:stone");
        assert!(PosPredicate::YValue { min: 60, max: 70 }
            .test((0, 0, 0), (0, 64, 0), (0, 0, 0), 0.99));
        assert!(!PosPredicate::YValue { min: 60, max: 70 }
            .test((0, 0, 0), (0, 80, 0), (0, 0, 0), 0.0));
        // Reference/Condition/ApplyRandom/SetBlock pipeline.
        const INNER: &[Processor] =
            &[Processor::SetBlock("minecraft:andesite")];
        const LISTS: &[&[Processor]] = &[INNER];
        assert_eq!(process_block_name(
            "minecraft:stone", &[Processor::Reference(LISTS)], 0.0),
            "minecraft:andesite");
        const COND: &[Processor] = &[Processor::Condition {
            block: "minecraft:stone", then: INNER,
            otherwise: &[] }];
        assert_eq!(process_block_name(
            "minecraft:stone", COND, 0.0),
                   "minecraft:andesite");
        assert_eq!(process_block_name("minecraft:dirt", COND, 0.0),
                   "minecraft:dirt");
    }

    #[test]
    fn processors_carried_through_assemble() {
        // Start and child processors survive assembly onto
        // the placed pieces the stamper reads.
        let mut pools = village_pools();
        for e in &mut pools.get_mut("houses").unwrap().elements {
            e.processors = vec![Processor::Mossify(0.2)];
        }
        let mut start = PoolElement::new("center".into(), 1,
                                         Projection::Rigid)
            .with_connectors(edge_connectors("house", "houses",
                                             9, 9));
        start.processors = vec![Processor::BlockRot(0.9)];
        let mut rng = PyRandom::new(1);
        let pieces = assemble(&pools, &start, 0, 64, 0, 0,
                              AssemblyConfig::default(), &mut rng,
                              &sizes, &mut |_, _| 64);
        assert_eq!(pieces[0].processors,
                   vec![Processor::BlockRot(0.9)]);
        assert!(pieces[1..].iter()
            .filter(|p| p.template == "house")
            .all(|p| p.processors
                 == vec![Processor::Mossify(0.2)]));
        assert!(pieces.iter().any(|p| p.template == "house"));
    }

    #[test]
    fn wave5_weighted_overflow_and_placed_piece_fields() {
        // Oversized total: boundary at i32::MAX selects the
        // next entry (fallback walk, i64 draw); out-of-range
        // draws select nothing.
        let big = [i32::MAX, i32::MAX];
        let total = weighted_total(big.iter().copied());
        assert_eq!(total, 2 * i64::from(i32::MAX));
        assert_eq!(weighted_position(2, |i| big[i], 0, total),
                   Some(0));
        assert_eq!(weighted_position(
            2, |i| big[i], i64::from(i32::MAX), total), Some(1));
        assert_eq!(weighted_position(2, |i| big[i], total, total),
                   None);
        assert_eq!(weighted_position(2, |i| big[i], -1, total),
                   None);
        assert_eq!(weighted_total([i32::MAX; 4].iter().copied()),
                   4 * i64::from(i32::MAX));
        // Small totals keep the exact randint stream.
        let mut a = PyRandom::new(7);
        let mut b = PyRandom::new(7);
        assert_eq!(weighted_draw(&mut a, 100),
                   i64::from(b.randint(0, 99)));
        // Huge totals draw in range, never wrap negative.
        for seed in 0..16 {
            let mut rng = PyRandom::new(seed);
            let draw = weighted_draw(&mut rng, total);
            assert!((0..total).contains(&draw), "{draw}");
        }
        // Random alias with two i32::MAX targets resolves to
        // a real target (old cast wrapped the bound).
        const BIG_ALIAS: &[PoolAlias] = &[PoolAlias::Random {
            alias: "r",
            targets: &[("x", i32::MAX), ("y", i32::MAX)] }];
        for seed in 0..16 {
            let mut rng = PyRandom::new(seed);
            assert!(matches!(
                resolve_pool_alias(BIG_ALIAS, "r", &mut rng),
                "x" | "y"));
        }
        // ApplyRandom total over i32::MAX falls back to the
        // walk instead of keeping current.
        const A: &[Processor] =
            &[Processor::SetBlock("minecraft:andesite")];
        const B: &[Processor] =
            &[Processor::SetBlock("minecraft:granite")];
        const BIG_AR: &[(i32, &[Processor])] =
            &[(i32::MAX, A), (i32::MAX, B)];
        assert_eq!(process_block_name(
            "minecraft:stone", &[Processor::ApplyRandom(BIG_AR)],
            0.25), "minecraft:andesite");
        assert_eq!(process_block_name(
            "minecraft:stone", &[Processor::ApplyRandom(BIG_AR)],
            0.75), "minecraft:granite");
        // PlacedPiece carries projection + effective delta:
        // start rigid delta 3; rigid house inherits 3 (its
        // own element delta 9 is overridden, delta_y = 0).
        let mut pools = village_pools();
        pools.get_mut("houses").unwrap().elements[0] =
            PoolElement::new("house".into(), 10,
                             Projection::Rigid)
                .with_ground_level_delta(9)
                .with_connectors(edge_connectors(
                    "house", "terminators", 7, 7));
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_ground_level_delta(3)
            .with_connectors(edge_connectors(
                "house", "houses", 9, 9));
        let mut rng = PyRandom::new(1);
        let (pieces, junctions) = assemble_with_junctions(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { max_pieces: 2,
                             ..AssemblyConfig::default() },
            &mut rng, &sizes, &mut |_, _| 64);
        assert_eq!(pieces.len(), 2);
        assert!(pieces[0].is_rigid());
        assert_eq!(pieces[0].ground_level_delta, 3);
        assert_eq!(pieces[0].ground_y(), 67);
        assert_eq!(pieces[1].projection, Projection::Rigid);
        assert_eq!(pieces[1].ground_level_delta, 3);
        // Junction ground agrees with the piece delta:
        // source_ground_y - base_y == delta (rigid child).
        assert_eq!(junctions[1][0].source_ground_y
                   - pieces[1].base_y,
                   pieces[1].ground_level_delta);
        // Terrain-matching child keeps its own delta.
        let pools = village_pools();
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_ground_level_delta(3)
            .with_connectors(edge_connectors(
                "street", "streets", 9, 9));
        let mut rng = PyRandom::new(1);
        let pieces = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { max_pieces: 2,
                             ..AssemblyConfig::default() },
            &mut rng, &sizes, &mut |_, _| 64);
        assert_eq!(pieces[1].projection,
                   Projection::TerrainMatching);
        assert!(!pieces[1].is_rigid());
        assert_eq!(pieces[1].ground_level_delta, 1);
    }

    #[test]
    fn nested_processor_helpers_and_unsizable_start() {
        const LAVA: &[Processor] = &[Processor::LavaSubmerged];
        const ROT: &[Processor] = &[Processor::BlockRot(0.5)];
        const GRAV: &[Processor] = &[Processor::GravityOffset(-2)];
        const IGNORE: &[Processor] = &[Processor::BlockIgnore(
            &["minecraft:stone"])];
        const EMPTY: &[Processor] = &[];
        const LISTS: &[(i32, &[Processor])] = &[(1, LAVA)];
        const REFS: &[&[Processor]] = &[ROT];
        // has_processor sees through every nest (the
        // stamper's LavaSubmerged gate).
        let lava = |p: &Processor| {
            matches!(p, Processor::LavaSubmerged)
        };
        assert!(has_processor(
            &[Processor::ApplyRandom(LISTS)], lava));
        assert!(has_processor(
            &[Processor::Condition {
                block: "minecraft:stone",
                then: EMPTY, otherwise: LAVA }], lava));
        assert!(has_processor(
            &[Processor::Capped { limit: 1, delegate: LAVA }],
            lava));
        assert!(!has_processor(ROT, lava));
        // processor_ignores follows the Condition branch
        // the template block selects.
        let cond = [Processor::Condition {
            block: "minecraft:dirt",
            then: IGNORE, otherwise: EMPTY }];
        assert!(!processor_ignores("minecraft:stone", &cond));
        let cond = [Processor::Condition {
            block: "minecraft:stone",
            then: IGNORE, otherwise: EMPTY }];
        assert!(processor_ignores("minecraft:stone", &cond));
        // Nested block_rot / gravity are no longer invisible.
        assert!(!block_rot_keeps(
            "minecraft:stone",
            &[Processor::Reference(REFS)], 0.9));
        assert!(block_rot_keeps(
            "minecraft:stone",
            &[Processor::Capped { limit: 1, delegate: ROT }],
            0.4));
        assert_eq!(gravity_offset(
            &[Processor::Condition {
                block: "minecraft:stone",
                then: EMPTY, otherwise: GRAV }]), Some(-2));
        // Unsizable / non-positive start places nothing
        // (no phantom 1x1 piece to expand from).
        let pools = village_pools();
        let start = PoolElement::new("missing".into(), 1,
                                     Projection::Rigid)
            .with_connectors(edge_connectors(
                "street", "streets", 9, 9));
        let mut rng = PyRandom::new(1);
        assert!(assemble(&pools, &start, 0, 64, 0, 0,
                         AssemblyConfig::default(), &mut rng,
                         &sizes, &mut |_, _| 64).is_empty());
        let mut rng = PyRandom::new(1);
        assert!(assemble(&pools, &start, 0, 64, 0, 0,
                         AssemblyConfig {
                             max_distance: i32::MAX,
                             ..AssemblyConfig::default() },
                         &mut rng,
                         &|_, _| Some((9, 4, 9)),
                         &mut |_, _| 64).len() >= 1);
    }

    #[test]
    fn capped_stopping_rot_gravity_match_stamper_walks() {
        // The exact traversal the `structures` local
        // walks (`block_rot_keeps_local` /
        // `processor_gravity_offset`) run, so they can
        // retire onto these signatures unchanged.
        const ROT0: &[Processor] = &[Processor::BlockRot(0.0)];
        const EMPTY: &[Processor] = &[];
        const GRAV: &[Processor] =
            &[Processor::GravityOffset(-2)];
        const CAPPED_ROT: &[Processor] = &[Processor::Capped {
            limit: 3, delegate: ROT0 }];
        const CAPPED_GRAV: &[Processor] = &[Processor::Capped {
            limit: 3, delegate: GRAV }];
        const REF_CAPPED_ROT: &[&[Processor]] = &[CAPPED_ROT];
        const REF_CAPPED_GRAV: &[&[Processor]] = &[CAPPED_GRAV];
        const RAND_CAPPED_ROT: &[(i32, &[Processor])] =
            &[(1, CAPPED_ROT)];
        const RAND_CAPPED_GRAV: &[(i32, &[Processor])] =
            &[(1, CAPPED_GRAV)];
        // Capped stops both walks, however nested; the
        // older helpers recurse (the leak the stamper
        // walks exist to prevent).
        for procs in [
            CAPPED_ROT,
            &[Processor::Reference(REF_CAPPED_ROT)],
            &[Processor::Condition {
                block: "stone", then: CAPPED_ROT,
                otherwise: EMPTY }],
            &[Processor::ApplyRandom(RAND_CAPPED_ROT)],
        ] {
            assert!(block_rot_keeps_capped_stopping(
                "minecraft:stone", procs, 0.9), "{procs:?}");
        }
        assert!(!block_rot_keeps(
            "minecraft:stone", CAPPED_ROT, 0.9));
        for procs in [
            CAPPED_GRAV,
            &[Processor::Reference(REF_CAPPED_GRAV)],
            &[Processor::Condition {
                block: "sand", then: CAPPED_GRAV,
                otherwise: EMPTY }],
            &[Processor::ApplyRandom(RAND_CAPPED_GRAV)],
        ] {
            assert_eq!(gravity_offset_for_capped_stopping(
                "minecraft:sand", procs), None, "{procs:?}");
        }
        assert_eq!(gravity_offset(
            &[Processor::Capped { limit: 3, delegate: GRAV }]),
            Some(-2));
        // Rot/gravity outside the Capped still apply,
        // before or after it.
        assert!(!block_rot_keeps_capped_stopping(
            "minecraft:stone",
            &[Processor::Capped { limit: 3, delegate: EMPTY },
              Processor::BlockRot(0.0)], 0.9));
        assert!(block_rot_keeps_capped_stopping(
            "minecraft:stone",
            &[Processor::BlockRot(1.0),
              Processor::Capped { limit: 3, delegate: ROT0 }],
            0.9));
        assert_eq!(gravity_offset_for_capped_stopping(
            "minecraft:sand",
            &[Processor::Capped { limit: 3, delegate: GRAV },
              Processor::GravityOffset(5)]), Some(5));
        // Condition follows the branch the name selects
        // (namespace-insensitive short name, as the
        // stamper walks test it); the unselected
        // branch's rot/gravity never applies.
        let cond_rot = [Processor::Condition {
            block: "sand", then: ROT0, otherwise: EMPTY }];
        assert!(!block_rot_keeps_capped_stopping(
            "minecraft:sand", &cond_rot, 0.9));
        assert!(block_rot_keeps_capped_stopping(
            "minecraft:gravel", &cond_rot, 0.9));
        let cond_rot = [Processor::Condition {
            block: "foo:sand", then: ROT0, otherwise: EMPTY }];
        assert!(!block_rot_keeps_capped_stopping(
            "minecraft:sand", &cond_rot, 0.9));
        let cond_grav = [Processor::Condition {
            block: "sand", then: EMPTY, otherwise: GRAV }];
        assert_eq!(gravity_offset_for_capped_stopping(
            "minecraft:sand", &cond_grav), None);
        assert_eq!(gravity_offset_for_capped_stopping(
            "minecraft:gravel", &cond_grav), Some(-2));
        let cond_grav = [Processor::Condition {
            block: "foo:sand", then: GRAV, otherwise: EMPTY }];
        assert_eq!(gravity_offset_for_capped_stopping(
            "minecraft:sand", &cond_grav), Some(-2));
        // A selected branch with no gravity does not end
        // the search: later processors still count.
        assert_eq!(gravity_offset_for_capped_stopping(
            "minecraft:sand",
            &[Processor::Condition {
                 block: "sand", then: EMPTY,
                 otherwise: GRAV },
              Processor::Gravity]), Some(0));
        // ApplyRandom checks every branch (rot: all must
        // keep; gravity: first found in branch order);
        // Reference likewise, in order; first gravity
        // in the list wins.
        const RAND_ROT: &[(i32, &[Processor])] =
            &[(1, EMPTY), (1, ROT0)];
        const RAND_GRAV: &[(i32, &[Processor])] =
            &[(1, EMPTY), (1, GRAV)];
        const REF_GRAV: &[&[Processor]] = &[GRAV, EMPTY];
        assert!(!block_rot_keeps_capped_stopping(
            "minecraft:stone",
            &[Processor::ApplyRandom(RAND_ROT)], 0.9));
        assert_eq!(gravity_offset_for_capped_stopping(
            "minecraft:sand",
            &[Processor::ApplyRandom(RAND_GRAV)]), Some(-2));
        assert_eq!(gravity_offset_for_capped_stopping(
            "minecraft:sand",
            &[Processor::GravityOffset(3),
              Processor::GravityOffset(-2)]), Some(3));
        assert_eq!(gravity_offset_for_capped_stopping(
            "minecraft:sand",
            &[Processor::Reference(REF_GRAV)]),
            Some(-2));
        // Rottable leaf keeps `bare_name` semantics (as
        // already harmonised in the stamper): a
        // non-`minecraft:` rottable entry does not match
        // by short name, bare/`minecraft:` entries do.
        const ROT_SET_FOO: &[Processor] =
            &[Processor::BlockRotSet {
                rottable: &["foo:snow"], integrity: 0.0 }];
        assert!(block_rot_keeps_capped_stopping(
            "minecraft:snow", ROT_SET_FOO, 0.9));
        const ROT_SET: &[Processor] = &[Processor::BlockRotSet {
            rottable: &["snow"], integrity: 0.0 }];
        assert!(!block_rot_keeps_capped_stopping(
            "minecraft:snow", ROT_SET, 0.9));
        assert!(block_rot_keeps_capped_stopping(
            "minecraft:stone", ROT_SET, 0.9));
        // Agreement with the older helpers where neither
        // Capped nor (for gravity) Condition is present.
        const ROT: &[Processor] = &[Processor::BlockRot(0.5)];
        const REFS: &[&[Processor]] = &[ROT, ROT_SET];
        const RAND_REFS: &[(i32, &[Processor])] =
            &[(1, ROT), (1, ROT_SET)];
        const RAND_GRAV_ONE: &[(i32, &[Processor])] =
            &[(1, GRAV)];
        for procs in [
            ROT, ROT_SET,
            &[Processor::Reference(REFS)],
            &[Processor::ApplyRandom(RAND_REFS)],
            &[Processor::Nop, Processor::Mossify(0.2)],
        ] {
            for name in ["minecraft:snow", "minecraft:stone"] {
                for roll in [0.0, 0.5, 0.9] {
                    assert_eq!(
                        block_rot_keeps_capped_stopping(
                            name, procs, roll),
                        block_rot_keeps(name, procs, roll),
                        "{name} {procs:?} roll {roll}");
                }
            }
        }
        for procs in [
            GRAV,
            &[Processor::Gravity],
            &[Processor::Reference(REF_GRAV)],
            &[Processor::ApplyRandom(RAND_GRAV_ONE)],
            &[Processor::Nop],
        ] {
            assert_eq!(
                gravity_offset_for_capped_stopping(
                    "minecraft:sand", procs),
                gravity_offset(procs), "{procs:?}");
        }
    }

    #[test]
    fn extreme_coordinates_saturate_not_wrap() {
        // Position predicate: a far pair clamps to max
        // chance side, never wraps to near (and
        // `i32::MIN` relative must not panic on abs).
        let linear = PosPredicate::Linear {
            min_chance: 1.0, max_chance: 0.0,
            min_dist: 0, max_dist: 10, axis: None };
        assert!(!linear.test((0, 0, 0), (i32::MAX, 0, 0),
                             (i32::MIN, 0, 0), 0.5));
        assert!(linear.test((0, 0, 0), (0, 0, 0),
                            (0, 0, 0), 0.5));
        let origin = PosPredicate::PieceOrigin {
            min_chance: 1.0, max_chance: 0.0,
            min_dist: 0, max_dist: 10, axis: Axis::X };
        assert!(!origin.test((i32::MIN, 0, 0), (0, 0, 0),
                             (0, 0, 0), 0.5));
        // Bounding box at the coordinate edge.
        let edge = BoundingBox3 {
            min: (i32::MAX - 2, 60, i32::MIN),
            max: (i32::MAX, 70, i32::MIN + 2) };
        assert_eq!(edge.center().0, i32::MAX - 1);
        assert_eq!(edge.inflated(4, 0, 4).max.0, i32::MAX);
        assert_eq!(edge.inflated(4, 0, 4).min.2, i32::MIN);
        assert_eq!(edge.inflated(1, 0, 4).max.0, i32::MAX);
        assert_eq!(edge.span(), (3, 11, 3));
        assert_eq!(edge.volume(), 99);
        assert_eq!(edge.horizon_center().0, i32::MAX - 1);
        assert!(!edge.is_close_to_chunk(i32::MAX, 0, 0));
        let inverted = BoundingBox3 {
            min: (5, 70, 5), max: (0, 60, 0) };
        let ordered = BoundingBox3::new((0, 60, 0),
                                        (5, 70, 5));
        assert_eq!(inverted, ordered);
        assert_eq!(format!("{inverted:?}"),
                   format!("{ordered:?}"));
        assert_eq!(inverted.span(), ordered.span());
        assert!(inverted.contains((2, 65, 2)));
        assert_eq!(inverted.volume(), 6 * 11 * 6);
        assert_eq!(inverted.volume(), ordered.volume());
        // Kernel: negative distance is the floor line,
        // extreme dy is outside the thin beard.
        assert_eq!(TerrainAdaptation::Bury.kernel(-5, 0),
                   TerrainAdaptation::Bury.kernel(0, 0));
        assert_eq!(TerrainAdaptation::BeardThin
                       .kernel(0, i32::MIN), 0.0);
        // Junction deltas saturate.
        assert_eq!(Junction::new((0, 0, 0), i32::MIN,
                                 i32::MAX).delta_y, i32::MAX);
        // Start checks: a negative radius still checks
        // the centre chunk instead of passing vacuously.
        let checks = StartChecks {
            biome_radius_chunks: Some(-1),
            ..StartChecks::default() };
        assert!(!checks.pass((0, 0), 64, 63,
                             &mut |_, _| false, &mut |_, _| 70));
        assert!(checks.pass((0, 0), 64, 63,
                            &mut |_, _| true, &mut |_, _| 70));
    }

    #[test]
    fn processor_roll_hardening_and_capped_stopping_any() {
        // Invalid rolls fire no chance processor, however
        // nested or late in the list (the derived roll
        // must not resurrect one), while deterministic
        // processors still run.
        const RULES: &[ProcessorRule] = &[ProcessorRule {
            input: "minecraft:stone", location: None,
            output: "minecraft:cobblestone", probability: 1.0,
            pos: PosPredicate::Always }];
        const NAN_RULES: &[ProcessorRule] = &[ProcessorRule {
            input: "minecraft:stone", location: None,
            output: "minecraft:cobblestone",
            probability: f32::NAN, pos: PosPredicate::Always }];
        const SET: &[Processor] =
            &[Processor::SetBlock("minecraft:andesite")];
        const RAND: &[(i32, &[Processor])] = &[(1, SET)];
        const CHANCE: &[Processor] = &[
            Processor::Mossify(1.0),
            Processor::BlockAge(1.0),
            Processor::CopperOxidize(1.0),
            Processor::Rule(RULES),
            Processor::ApplyRandom(RAND),
        ];
        for roll in [f32::NAN, f32::INFINITY,
                     f32::NEG_INFINITY, -0.5, 1.0, 2.0] {
            assert_eq!(process_block_name(
                "minecraft:stone_bricks", CHANCE, roll),
                "minecraft:stone_bricks", "roll {roll}");
            assert_eq!(process_block_name(
                "minecraft:obsidian",
                &[Processor::BlockAge(1.0)], roll),
                "minecraft:obsidian", "roll {roll}");
            assert_eq!(process_block_name(
                "minecraft:copper_block", CHANCE, roll),
                "minecraft:copper_block", "roll {roll}");
            // Deterministic arms still run on the
            // invalid roll.
            assert_eq!(process_block_name(
                "minecraft:cobblestone",
                &[Processor::Mossify(1.0),
                  Processor::BlackstoneReplace], roll),
                "minecraft:blackstone", "roll {roll}");
        }
        // Pick falls to its default, never a pick, on an
        // invalid roll; a NaN probability skips its rule
        // even at roll 0.
        const PICK: &[Processor] = &[Processor::Pick {
            block: "minecraft:stone",
            picks: &[(1.0, "minecraft:cobblestone")],
            default: Some("minecraft:diorite"),
            redraw: true }];
        assert_eq!(process_block_name(
            "minecraft:stone", PICK, f32::NAN),
            "minecraft:diorite");
        assert_eq!(process_block_name(
            "minecraft:stone", &[Processor::Rule(NAN_RULES)],
            0.0), "minecraft:stone");
        // In-range boundaries unchanged.
        assert_eq!(process_block_name(
            "minecraft:stone_bricks",
            &[Processor::Mossify(1.0)], 0.999),
            "minecraft:mossy_stone_bricks");
        assert_eq!(process_block_name(
            "minecraft:stone_bricks",
            &[Processor::Mossify(0.0)], 0.0),
            "minecraft:stone_bricks");
        const HALF: &[ProcessorRule] = &[ProcessorRule {
            input: "minecraft:stone", location: None,
            output: "minecraft:cobblestone", probability: 0.5,
            pos: PosPredicate::Always }];
        assert_eq!(process_block_name(
            "minecraft:stone", &[Processor::Rule(HALF)], 0.49),
            "minecraft:cobblestone");
        assert_eq!(process_block_name(
            "minecraft:stone", &[Processor::Rule(HALF)], 0.5),
            "minecraft:stone");
        // block_rot: invalid roll / NaN integrity never
        // keeps, in both helpers; roll 1 at integrity 1
        // and roll 0 at integrity 0 still keep.
        const ROT1: &[Processor] = &[Processor::BlockRot(1.0)];
        const ROT0: &[Processor] = &[Processor::BlockRot(0.0)];
        const ROT_NAN: &[Processor] =
            &[Processor::BlockRot(f32::NAN)];
        for roll in [f32::NAN, f32::INFINITY, -1.0, 1.5] {
            assert!(!block_rot_keeps(
                "minecraft:stone", ROT1, roll), "roll {roll}");
            assert!(!block_rot_keeps_capped_stopping(
                "minecraft:stone", ROT1, roll), "roll {roll}");
        }
        assert!(block_rot_keeps("minecraft:stone", ROT1, 1.0));
        assert!(block_rot_keeps("minecraft:stone", ROT0, 0.0));
        assert!(!block_rot_keeps(
            "minecraft:stone", ROT_NAN, 0.0));
        assert!(!block_rot_keeps_capped_stopping(
            "minecraft:stone", ROT_NAN, 0.0));
        // processor_any_capped_stopping: the stamper's
        // processor_any traversal. Capped stops it, the
        // older helpers recurse (the uncapped leak).
        const IGNORE: &[Processor] = &[Processor::BlockIgnore(
            &["minecraft:stone"])];
        const EMPTY: &[Processor] = &[];
        const CAPPED_IGNORE: &[Processor] =
            &[Processor::Capped { limit: 1, delegate: IGNORE }];
        let ignores = |p: &Processor| {
            matches!(p, Processor::BlockIgnore(_))
        };
        assert!(!processor_any_capped_stopping(
            Some("minecraft:stone"), CAPPED_IGNORE, &ignores));
        assert!(processor_ignores(
            "minecraft:stone", CAPPED_IGNORE));
        assert!(processor_any_capped_stopping(
            Some("minecraft:stone"), IGNORE, &ignores));
        // Condition follows the name-selected branch
        // (namespace-insensitive); no name searches both.
        let cond = [Processor::Condition {
            block: "foo:sand", then: IGNORE,
            otherwise: EMPTY }];
        assert!(processor_any_capped_stopping(
            Some("minecraft:sand"), &cond, &ignores));
        assert!(!processor_any_capped_stopping(
            Some("minecraft:gravel"), &cond, &ignores));
        assert!(processor_any_capped_stopping(
            None, &cond, &ignores));
        // ApplyRandom any-branch, Reference in turn,
        // gates after a Capped still seen, and `want`
        // never sees a composite.
        const RAND_IGNORE: &[(i32, &[Processor])] =
            &[(1, EMPTY), (1, IGNORE)];
        const REF_IGNORE: &[&[Processor]] = &[EMPTY, IGNORE];
        assert!(processor_any_capped_stopping(
            Some("minecraft:stone"),
            &[Processor::ApplyRandom(RAND_IGNORE)], &ignores));
        assert!(processor_any_capped_stopping(
            Some("minecraft:stone"),
            &[Processor::Reference(REF_IGNORE)], &ignores));
        assert!(processor_any_capped_stopping(
            Some("minecraft:stone"),
            &[Processor::Capped { limit: 1, delegate: EMPTY },
              Processor::DiscardInput],
            &|p| matches!(p, Processor::DiscardInput)));
        assert!(!processor_any_capped_stopping(
            Some("minecraft:stone"),
            &[Processor::Reference(REF_IGNORE),
              Processor::Capped { limit: 1, delegate: IGNORE }],
            &|p| matches!(p, Processor::Reference(_)
                          | Processor::Capped { .. })));
        // Capped budget / post-pass edges: over-used
        // budget stays spent, limit past the item count
        // changes each item once, removal counts.
        let mut budget = CappedBudget { limit: 2, used: 5 };
        assert_eq!(budget.remaining(), 0);
        assert!(!budget.try_apply());
        let mut items = vec!["stone"; 3];
        let mut rng = PyRandom::new(3);
        let (changed, count) = capped_changed_indices(
            &mut items, u32::MAX, &mut rng,
            &|_| Some("cobblestone"));
        assert_eq!(count, 3);
        assert_eq!(changed.len(), 3);
        let mut sorted = changed.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted, vec![0, 1, 2]);
        let mut items = vec!["stone"; 3];
        let (changed, count) = capped_changed_indices(
            &mut items, 2, &mut rng, &|_| None);
        assert_eq!(count, 2);
        assert_eq!(changed.len(), 2);
        assert_eq!(items, vec!["stone"; 3]);
    }

    #[test]
    fn collect_capped_and_paths_follow_the_name_pipeline() {
        // The stamper's collect_capped / capped_paths_for
        // contract, now owned here: occurrence paths name
        // the same capped in the collector and in the
        // per-stamp simulation, and the simulation agrees
        // with the name pipeline branch for branch.
        const MOSS: &[Processor] = &[Processor::Mossify(1.0)];
        const CAPPED: &[Processor] = &[Processor::Capped {
            limit: 2, delegate: MOSS }];
        let ctx = ProcessorContext::default();
        // Condition selects by the evolving pipeline name,
        // not the final name: renaming INTO the condition
        // block after the Condition must not leak the
        // capped in, renaming AWAY after it must not drop
        // it, and renaming before it selects the branch.
        let leak = [
            Processor::Condition {
                block: "sand", then: CAPPED, otherwise: &[] },
            Processor::SetBlock("minecraft:sand")];
        assert!(capped_paths_for(
            "minecraft:stone", &ctx, &leak, 0.5).is_empty());
        let kept = [
            Processor::Condition {
                block: "sand", then: CAPPED, otherwise: &[] },
            Processor::SetBlock("minecraft:stone")];
        assert_eq!(capped_paths_for(
            "minecraft:sand", &ctx, &kept, 0.5).len(), 1);
        let renamed = [
            Processor::SetBlock("minecraft:sand"),
            Processor::Condition {
                block: "sand", then: CAPPED, otherwise: &[] }];
        assert_eq!(capped_paths_for(
            "minecraft:stone", &ctx, &renamed, 0.5).len(), 1);
        // The pipeline's Condition test is bare-name: a
        // non-minecraft condition block never selects the
        // then branch for a minecraft block.
        let foreign = [Processor::Condition {
            block: "foo:sand", then: CAPPED, otherwise: &[] }];
        assert!(capped_paths_for(
            "minecraft:sand", &ctx, &foreign, 0.5).is_empty());
        // Collector order and paths through every nest:
        // outer before inner delegate, Condition then
        // before otherwise, ApplyRandom in branch order,
        // Reference in list order.
        const GOLD: &[Processor] = &[
            Processor::Capped { limit: 1, delegate: MOSS },
            Processor::SetBlock("minecraft:gold_block")];
        const DIAMOND: &[Processor] = &[
            Processor::Capped { limit: 1, delegate: MOSS },
            Processor::SetBlock("minecraft:diamond_block")];
        const BRANCHES: &[(i32, &[Processor])] =
            &[(1, GOLD), (1, DIAMOND)];
        // ApplyRandom after a chance processor draws with
        // the derived roll: the simulated capped path is
        // the branch the name pipeline took, every roll.
        let procs = [Processor::Mossify(0.0),
                     Processor::ApplyRandom(BRANCHES)];
        let mut nodes = Vec::new();
        collect_capped(&procs, &mut nodes);
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].path, vec![
            CappedPathStep::Proc(1),
            CappedPathStep::ApplyRandom(0),
            CappedPathStep::Proc(0)]);
        assert_eq!(nodes[1].path, vec![
            CappedPathStep::Proc(1),
            CappedPathStep::ApplyRandom(1),
            CappedPathStep::Proc(0)]);
        assert_eq!((nodes[0].limit, nodes[0].delegate),
                   (1, MOSS));
        for i in 0..100 {
            let roll = i as f32 / 100.0;
            let final_name = process_block_name_ctx(
                "minecraft:stone", &ctx, &procs, roll);
            let paths = capped_paths_for(
                "minecraft:stone", &ctx, &procs, roll);
            assert_eq!(paths.len(), 1, "roll {roll}");
            assert_eq!(paths[0] == nodes[0].path,
                       final_name == "minecraft:gold_block",
                       "roll {roll} final {final_name}");
        }
        // Condition / Reference after a chance processor:
        // the branch recurses on the container's derived
        // roll (the stamper copy passed the base roll and
        // drew a different branch than the pipeline).
        const RAND_LIST: &[Processor] =
            &[Processor::ApplyRandom(BRANCHES)];
        const REF_LISTS: &[&[Processor]] = &[RAND_LIST];
        for procs in [
            vec![Processor::Mossify(0.0),
                 Processor::Condition {
                     block: "stone", then: RAND_LIST,
                     otherwise: &[] }],
            vec![Processor::Mossify(0.0),
                 Processor::Reference(REF_LISTS)],
        ] {
            let mut nodes = Vec::new();
            collect_capped(&procs, &mut nodes);
            assert_eq!(nodes.len(), 2);
            for i in 0..100 {
                let roll = i as f32 / 100.0;
                let final_name = process_block_name_ctx(
                    "minecraft:stone", &ctx, &procs, roll);
                let paths = capped_paths_for(
                    "minecraft:stone", &ctx, &procs, roll);
                assert_eq!(paths.len(), 1, "roll {roll}");
                assert_eq!(
                    paths[0] == nodes[0].path,
                    final_name == "minecraft:gold_block",
                    "roll {roll} final {final_name}");
            }
        }
        // Nested ApplyRandom recurses on its drawn roll
        // as the new base, as the pipeline does.
        const INNER: &[Processor] =
            &[Processor::ApplyRandom(BRANCHES)];
        const IRON: &[Processor] = &[
            Processor::Capped { limit: 1, delegate: MOSS },
            Processor::SetBlock("minecraft:iron_block")];
        const OUTER: &[(i32, &[Processor])] =
            &[(1, INNER), (1, IRON)];
        let procs = [Processor::ApplyRandom(OUTER)];
        let mut nodes = Vec::new();
        collect_capped(&procs, &mut nodes);
        assert_eq!(nodes.len(), 3);
        for i in 0..100 {
            let roll = i as f32 / 100.0;
            let final_name = process_block_name_ctx(
                "minecraft:stone", &ctx, &procs, roll);
            let paths = capped_paths_for(
                "minecraft:stone", &ctx, &procs, roll);
            assert_eq!(paths.len(), 1, "roll {roll}");
            let want = match final_name {
                "minecraft:gold_block" => &nodes[0].path,
                "minecraft:diamond_block" => &nodes[1].path,
                _ => &nodes[2].path,
            };
            assert_eq!(&paths[0], want,
                       "roll {roll} final {final_name}");
        }
        // Large totals near roll 1: the shared choice is
        // the pipeline's vendored draw (roll clamped to
        // 0.999_999), not the stamper copy's fallback walk
        // (which drew the second branch here).
        const BIG: &[(i32, &[Processor])] =
            &[(1_000_000, GOLD), (1, DIAMOND)];
        assert_eq!(apply_random_index(BIG, 0.999_999_5),
                   Some(0));
        let procs = [Processor::ApplyRandom(BIG)];
        let mut nodes = Vec::new();
        collect_capped(&procs, &mut nodes);
        assert_eq!(process_block_name_ctx(
            "minecraft:stone", &ctx, &procs, 0.999_999_5),
            "minecraft:gold_block");
        assert_eq!(capped_paths_for(
            "minecraft:stone", &ctx, &procs, 0.999_999_5),
            vec![nodes[0].path.clone()]);
        // Zero/negative weights never draw; a dead table
        // and an invalid roll draw nothing, while a
        // deterministic Condition capped still applies.
        const DEAD: &[(i32, &[Processor])] =
            &[(0, GOLD), (-3, DIAMOND)];
        assert_eq!(apply_random_index(DEAD, 0.5), None);
        assert_eq!(apply_random_index(BRANCHES, f32::NAN),
                   None);
        assert!(capped_paths_for(
            "minecraft:stone", &ctx,
            &[Processor::ApplyRandom(BRANCHES)],
            f32::NAN).is_empty());
        assert_eq!(capped_paths_for(
            "minecraft:sand", &ctx, &kept, f32::NAN).len(),
            1);
        // Inner capped in a delegate: collected and
        // simulated as its own occurrence, in order, and
        // its delegate simulation does not leak renames
        // into the processors after the outer capped.
        const SET_SAND: &[Processor] =
            &[Processor::SetBlock("minecraft:sand")];
        const INNER_CAPPED: &[Processor] = &[Processor::Capped {
            limit: 1, delegate: SET_SAND }];
        let nested = [
            Processor::Capped {
                limit: 3, delegate: INNER_CAPPED },
            Processor::Condition {
                block: "sand", then: CAPPED, otherwise: &[] }];
        let mut nodes = Vec::new();
        collect_capped(&nested, &mut nodes);
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[1].path, vec![
            CappedPathStep::Proc(0),
            CappedPathStep::Delegate,
            CappedPathStep::Proc(0)]);
        let paths = capped_paths_for(
            "minecraft:stone", &ctx, &nested, 0.5);
        // Outer + inner apply; the Condition capped does
        // not (the delegate's SetBlock never ran in the
        // per-block pass, and eligibility is snapshotted
        // before the post-pass renames anything).
        assert_eq!(paths, vec![nodes[0].path.clone(),
                               nodes[1].path.clone()]);
    }

    #[test]
    fn assembly_arithmetic_and_finite_chance_hardening() {
        // Saturating footprint/top/box-move at the edge.
        assert_eq!(bbox_of(i32::MAX, i32::MIN, 9, 9),
                   (i32::MAX - 4, i32::MIN,
                    i32::MAX, i32::MIN + 9));
        assert_eq!(expanded_top(i32::MAX - 2, 16, 100),
                   i32::MAX);
        assert_eq!(expanded_top(64, 4, 0), 67);
        let edge = BoundingBox3 {
            min: (i32::MAX - 2, 60, 0),
            max: (i32::MAX, 70, 2) };
        assert_eq!(edge.moved((4, 0, 0)).max.0, i32::MAX);
        assert_eq!(edge.moved((4, 0, 0)).min.0, i32::MAX);
        assert_eq!(edge.moved((-4, 1, 0)).min,
                   (i32::MAX - 6, 61, 0));
        // A connector offset of i32::MIN rotates
        // without the negation panic, saturating.
        let conn = Connector::new(
            "a", "b", Dir::East, (i32::MIN, 0, i32::MIN));
        for rot in 0..4 {
            let (x, _, z) = conn.rotated_offset(rot);
            assert!(x >= -i32::MAX && z >= -i32::MAX);
        }
        // Negative edge size clamps to the centre.
        assert_eq!(edge_connector("a", "b", Dir::East,
                                  -9, -9).offset, (0, 0, 0));
        assert_eq!(edge_connector("a", "b", Dir::West,
                                  9, 9).offset, (-4, 0, 0));
        // Position predicate: invalid roll / infinite
        // chance never passes; boundaries unchanged.
        let always = PosPredicate::Linear {
            min_chance: 1.0, max_chance: 1.0,
            min_dist: 0, max_dist: 10, axis: None };
        for roll in [-0.5, f32::NAN, f32::INFINITY, 1.5] {
            assert!(!always.test((0, 0, 0), (0, 0, 0),
                                 (0, 0, 0), roll), "roll {roll}");
        }
        assert!(always.test((0, 0, 0), (0, 0, 0),
                            (0, 0, 0), 1.0));
        let never = PosPredicate::Linear {
            min_chance: 0.0, max_chance: 0.0,
            min_dist: 0, max_dist: 10, axis: None };
        assert!(!never.test((0, 0, 0), (0, 0, 0),
                            (0, 0, 0), -0.5));
        let infinite = PosPredicate::Linear {
            min_chance: f32::INFINITY,
            max_chance: f32::INFINITY,
            min_dist: 0, max_dist: 10, axis: None };
        assert!(!infinite.test((0, 0, 0), (0, 0, 0),
                               (0, 0, 0), 0.0));
        // Infinite chance values fire nothing, in any
        // arm; finite above-1 probabilities keep
        // their always-fire meaning at a valid roll.
        const INF_RULES: &[ProcessorRule] = &[ProcessorRule {
            input: "minecraft:stone", location: None,
            output: "minecraft:cobblestone",
            probability: f32::INFINITY,
            pos: PosPredicate::Always }];
        const INF_PICK: &[Processor] = &[Processor::Pick {
            block: "minecraft:stone",
            picks: &[(f32::INFINITY, "minecraft:cobblestone")],
            default: Some("minecraft:diorite"),
            redraw: false }];
        for procs in [
            &[Processor::Mossify(f32::INFINITY)][..],
            &[Processor::BlockAge(f32::INFINITY)][..],
            &[Processor::CopperOxidize(f32::INFINITY)][..],
            &[Processor::Rule(INF_RULES)][..],
        ] {
            assert_eq!(process_block_name(
                "minecraft:stone_bricks", procs, 0.0),
                "minecraft:stone_bricks");
            assert_eq!(process_block_name(
                "minecraft:stone", procs, 0.0),
                "minecraft:stone");
            assert_eq!(process_block_name(
                "minecraft:copper_block", procs, 0.0),
                "minecraft:copper_block");
        }
        assert_eq!(process_block_name(
            "minecraft:stone", INF_PICK, 0.0),
            "minecraft:diorite");
        assert_eq!(process_block_name(
            "minecraft:stone_bricks",
            &[Processor::Mossify(2.0)], 0.999),
            "minecraft:mossy_stone_bricks");
        assert!(!block_rot_keeps(
            "minecraft:stone",
            &[Processor::BlockRot(f32::INFINITY)], 0.0));
        assert!(block_rot_keeps(
            "minecraft:stone",
            &[Processor::BlockRot(2.0)], 1.0));
        // Slope sampling over the full height range:
        // hi - lo must not wrap into acceptance.
        let mut pools = HashMap::new();
        pools.insert("houses", TemplatePool {
            name: "houses", fallback: None,
            elements: vec![PoolElement::new(
                "house".into(), 1, Projection::TerrainMatching)
                .with_connectors(vec![edge_connector(
                    "door", "houses", Dir::West, 7, 7)])
                .with_max_slope(0)],
        });
        let start = PoolElement::new(
            "center".into(), 1, Projection::TerrainMatching)
            .with_connectors(vec![edge_connector(
                "door", "houses", Dir::East, 9, 9)]);
        let mut rng = PyRandom::new(7);
        let placed = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig::default(), &mut rng, &sizes,
            &mut |x, _| if x % 2 == 0 { i32::MAX }
                        else { i32::MIN });
        assert_eq!(placed.len(), 1);
        // A duplicated alias resolves to its first
        // binding (the pool that exists), not the last.
        let rigid_start = PoolElement::new(
            "center".into(), 1, Projection::Rigid)
            .with_connectors(vec![edge_connector(
                "door", "a", Dir::East, 9, 9)]);
        let mut rigid_pools = HashMap::new();
        rigid_pools.insert("houses", TemplatePool {
            name: "houses", fallback: None,
            elements: vec![PoolElement::new(
                "house".into(), 1, Projection::Rigid)
                .with_connectors(vec![edge_connector(
                    "door", "houses", Dir::West, 7, 7)])],
        });
        let aliases = [
            PoolAlias::Direct { alias: "a", target: "houses" },
            PoolAlias::Direct { alias: "a", target: "missing" },
        ];
        let mut rng = PyRandom::new(7);
        let placed = assemble_with_aliases(
            &rigid_pools, &aliases, &rigid_start, 0, 64, 0, 0,
            AssemblyConfig::default(), &mut rng, &sizes,
            &mut |_, _| 64);
        assert_eq!(placed.len(), 2);
    }

    #[test]
    fn horizon_block_age_arms_and_junction_height_cache() {
        // Horizon `block_age`, arm by arm. Derived draws:
        // roll 0.1 -> mossy 0.718 / pair 0.336; roll 0.3
        // -> mossy 0.918 / pair 0.536; roll 0.45 -> mossy
        // 0.068 / pair 0.686.
        let age = |mossiness: f32| [Processor::BlockAge(mossiness)];
        for name in ["minecraft:stone_bricks", "minecraft:stone",
                     "minecraft:chiseled_stone_bricks"] {
            assert_eq!(process_block_name(name, &age(1.0), 0.1),
                       "minecraft:mossy_stone_bricks", "{name}");
            assert_eq!(process_block_name(name, &age(1.0), 0.3),
                       "minecraft:mossy_stone_brick_stairs",
                       "{name}");
            assert_eq!(process_block_name(name, &age(0.0), 0.1),
                       "minecraft:cracked_stone_bricks", "{name}");
            assert_eq!(process_block_name(name, &age(0.0), 0.3),
                       "minecraft:stone_brick_stairs", "{name}");
            // The 0.5 gate: no ageing past it, any mossiness.
            assert_eq!(process_block_name(name, &age(1.0), 0.6),
                       name, "{name}");
        }
        // Mossiness decides mossy vs plain inside the gate.
        assert_eq!(process_block_name(
            "minecraft:stone_bricks", &age(0.2), 0.45),
            "minecraft:mossy_stone_brick_stairs");
        assert_eq!(process_block_name(
            "minecraft:stone_bricks", &age(0.05), 0.45),
            "minecraft:stone_brick_stairs");
        // Stairs tag (any stairs), same gate and pairs.
        assert_eq!(process_block_name(
            "minecraft:oak_stairs", &age(0.0), 0.1),
            "minecraft:normal_stone_slab");
        assert_eq!(process_block_name(
            "minecraft:oak_stairs", &age(0.0), 0.3),
            "minecraft:stone_brick_slab");
        assert_eq!(process_block_name(
            "minecraft:oak_stairs", &age(1.0), 0.1),
            "minecraft:mossy_stone_brick_stairs");
        assert_eq!(process_block_name(
            "minecraft:oak_stairs", &age(1.0), 0.3),
            "minecraft:mossy_stone_brick_slab");
        assert_eq!(process_block_name(
            "minecraft:oak_stairs", &age(1.0), 0.6),
            "minecraft:oak_stairs");
        // Slabs/walls tags: mossiness only, no gate.
        // A Bedrock double slab ages in kind
        // (Horizon preserves `type=double`), never
        // collapsing to the single slab.
        for (name, aged) in [
            ("minecraft:cobblestone_slab",
             "minecraft:mossy_stone_brick_slab"),
            ("minecraft:stone_brick_double_slab",
             "minecraft:mossy_stone_brick_double_slab"),
        ] {
            assert_eq!(process_block_name(name, &age(0.5), 0.4),
                       aged, "{name}");
            assert_eq!(process_block_name(name, &age(0.5), 0.6),
                       name, "{name}");
        }
        assert_eq!(process_block_name(
            "minecraft:brick_wall", &age(0.5), 0.4),
            "minecraft:mossy_stone_brick_wall");
        assert_eq!(process_block_name(
            "minecraft:wall_torch", &age(1.0), 0.0),
            "minecraft:wall_torch");
        // Families Horizon never ages pass through even at
        // mossiness 1 / roll 0 (the old local table
        // cracked/mossified several of these).
        for name in ["minecraft:cobblestone",
                     "minecraft:deepslate_bricks",
                     "minecraft:deepslate_tiles",
                     "minecraft:nether_bricks",
                     "minecraft:polished_blackstone_bricks",
                     "minecraft:mossy_stone_bricks",
                     "minecraft:cracked_stone_bricks"] {
            assert_eq!(process_block_name(name, &age(1.0), 0.0),
                       name, "{name}");
        }
        // Non-finite mossiness ages nothing but obsidian,
        // whose arm ignores mossiness (Horizon).
        assert_eq!(process_block_name(
            "minecraft:stone_bricks", &age(f32::INFINITY), 0.0),
            "minecraft:stone_bricks");
        assert_eq!(process_block_name(
            "minecraft:obsidian", &age(f32::INFINITY), 0.1),
            "minecraft:crying_obsidian");
        // Invalid rolls age nothing, gated arms included.
        for roll in [f32::NAN, -0.5, 1.0] {
            for name in ["minecraft:stone_bricks",
                         "minecraft:oak_stairs",
                         "minecraft:stone_brick_slab",
                         "minecraft:brick_wall"] {
                assert_eq!(process_block_name(
                    name, &age(1.0), roll), name,
                    "{name} roll {roll}");
            }
        }

        // Junction height is sampled once per connector
        // (Horizon `base_height`), however many candidates
        // terrain-project and fail the container: three
        // house entries, all too wide for max_distance 6.
        let house = |connectors: Vec<Connector>| {
            PoolElement::new("house".into(), 1,
                             Projection::TerrainMatching)
                .with_connectors(connectors)
        };
        let west = || vec![edge_connector(
            "door", "houses", Dir::West, 7, 7)];
        let start = PoolElement::new(
            "center".into(), 1, Projection::TerrainMatching)
            .with_connectors(vec![edge_connector(
                "door", "houses", Dir::East, 9, 9)]);
        let config = AssemblyConfig {
            max_distance: 6, ..AssemblyConfig::default() };
        let mut pools = HashMap::new();
        pools.insert("houses", TemplatePool {
            name: "houses", fallback: None,
            elements: vec![house(west()), house(west()),
                           house(west())],
        });
        let height_calls = std::cell::Cell::new(0usize);
        let mut rng = PyRandom::new(7);
        let placed = assemble(
            &pools, &start, 0, 64, 0, 0, config, &mut rng,
            &sizes,
            &mut |_, _| {
                height_calls.set(height_calls.get() + 1);
                64
            });
        assert_eq!(placed.len(), 1);
        assert_eq!(height_calls.get(), 1);
        // One element, three attaching mates at one
        // rotation: sized once for that rotation.
        let mut pools = HashMap::new();
        pools.insert("houses", TemplatePool {
            name: "houses", fallback: None,
            elements: vec![house(vec![
                edge_connector("door", "houses", Dir::West, 7, 7),
                edge_connector("door", "houses", Dir::West, 7, 7),
                edge_connector("door", "houses", Dir::West, 7, 7),
            ])],
        });
        let size_calls = std::cell::Cell::new(0usize);
        let mut rng = PyRandom::new(7);
        let placed = assemble(
            &pools, &start, 0, 64, 0, 0, config, &mut rng,
            &|name, rot| {
                if name == "house" {
                    size_calls.set(size_calls.get() + 1);
                }
                sizes(name, rot)
            },
            &mut |_, _| 64);
        assert_eq!(placed.len(), 1);
        assert_eq!(size_calls.get(), 1);
    }

    #[test]
    fn step5_slope_cache_and_expand_max_size() {
        // Slope verdicts cache per footprint on a
        // connector: three copies of one house retry the
        // same footprint and fail the container, but the
        // nine slope samples run once (plus the one
        // junction sample), not once per copy.
        let house = || {
            PoolElement::new("house".into(), 1,
                             Projection::TerrainMatching)
                .with_connectors(vec![edge_connector(
                    "door", "houses", Dir::West, 7, 7)])
                .with_max_slope(7)
        };
        let start = PoolElement::new(
            "center".into(), 1, Projection::TerrainMatching)
            .with_connectors(vec![edge_connector(
                "door", "houses", Dir::East, 9, 9)]);
        let mut pools = HashMap::new();
        pools.insert("houses", TemplatePool {
            name: "houses", fallback: None,
            elements: vec![house(), house(), house()],
        });
        let height_calls = std::cell::Cell::new(0usize);
        let mut rng = PyRandom::new(7);
        let placed = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { max_distance: 6,
                             ..AssemblyConfig::default() },
            &mut rng, &sizes,
            &mut |_, _| {
                height_calls.set(height_calls.get() + 1);
                64
            });
        assert_eq!(placed.len(), 1);
        assert_eq!(height_calls.get(), 1 + 9);
        // Early exit: a steep footprint fails on the
        // second sample (range already past the limit),
        // and the cached verdict serves the other copies
        // with no further samples.
        for e in &mut pools.get_mut("houses").unwrap().elements {
            e.max_slope = Some(0);
        }
        let height_calls = std::cell::Cell::new(0usize);
        let mut rng = PyRandom::new(7);
        let placed = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig::default(), &mut rng, &sizes,
            &mut |x, _| {
                height_calls.set(height_calls.get() + 1);
                64 + x
            });
        assert_eq!(placed.len(), 1);
        assert_eq!(height_calls.get(), 1 + 2);

        // Expansion-hack `max_size` walks only elements a
        // draw can pick (Horizon's weight-expanded
        // templates): a weight-0 tall element reserves
        // no room, so the tower still places beside the
        // street; the same element guaranteed (drawn
        // first under vanilla draws despite weight 0) or
        // weighted reserves its full height and the
        // tower/street pair cannot both place.
        let tall_sizes = |name: &str, rot: i32| {
            if name == "tall" {
                Some((7, 20, 7))
            } else {
                sizes(name, rot)
            }
        };
        let hack_pools = |tall: PoolElement| {
            let mut pools = HashMap::new();
            pools.insert("streets", TemplatePool {
                name: "streets", fallback: None,
                elements: vec![PoolElement::new(
                    "street".into(), 1, Projection::Rigid)
                    .with_connectors(vec![
                        edge_connector("street", "nowhere",
                                       Dir::West, 5, 9),
                        Connector::new("house", "houses",
                                       Dir::West, (2, 0, 0)),
                    ])],
            });
            pools.insert("houses", TemplatePool {
                name: "houses", fallback: None,
                elements: vec![tall],
            });
            pools.insert("tower", TemplatePool {
                name: "tower", fallback: None,
                elements: vec![PoolElement::new(
                    "house".into(), 1, Projection::Rigid)
                    .with_connectors(vec![Connector::new(
                        "tower", "nowhere", Dir::Down,
                        (0, 0, 0))])],
            });
            pools
        };
        let tall = |weight: i32| {
            PoolElement::new("tall".into(), weight,
                             Projection::Rigid)
                .with_connectors(edge_connectors(
                    "house", "nowhere", 7, 7))
        };
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(vec![
                edge_connector("street", "streets",
                               Dir::East, 9, 9),
                Connector::new("tower", "tower",
                               Dir::Up, (4, 4, 0)),
            ]);
        for (elem, want) in [
            (tall(0), 3),
            (tall(0).with_guaranteed(), 2),
            (tall(1), 2),
        ] {
            let pools = hack_pools(elem);
            let mut rng = PyRandom::new(11);
            let pieces = assemble(
                &pools, &start, 0, 64, 0, 0,
                AssemblyConfig { use_expansion_hack: true,
                                 ..AssemblyConfig::default() },
                &mut rng, &tall_sizes, &mut |_, _| 64);
            assert_eq!(pieces.len(), want, "{pieces:?}");
        }
        // An unsizable tall element reserves no room
        // either, however drawable it is: placement
        // rejects every non-positive dimension, so a
        // zero/negative width or depth at height 20 can
        // never place and must not grow the street's
        // collision box over the tower (weighted and
        // guaranteed arms both).
        for (dims, elem) in [
            ((0, 20, 7), tall(1)),
            ((7, 20, 0), tall(0).with_guaranteed()),
            ((-7, 20, 7), tall(1)),
            ((7, 20, -7), tall(0).with_guaranteed()),
        ] {
            let unsizable_sizes = |name: &str, rot: i32| {
                if name == "tall" {
                    Some(dims)
                } else {
                    sizes(name, rot)
                }
            };
            let pools = hack_pools(elem);
            let mut rng = PyRandom::new(11);
            let pieces = assemble(
                &pools, &start, 0, 64, 0, 0,
                AssemblyConfig { use_expansion_hack: true,
                                 ..AssemblyConfig::default() },
                &mut rng, &unsizable_sizes, &mut |_, _| 64);
            assert_eq!(pieces.len(), 3,
                       "unsizable {dims:?}: {pieces:?}");
            assert!(pieces.iter()
                        .all(|p| p.template != "tall"),
                    "unsizable {dims:?} placed: {pieces:?}");
        }
    }

    #[test]
    fn assembly_output_keeps_loot_and_spawner_records() {
        // Element-declared loot/spawner attachments must
        // survive assembly as world records (start +
        // every placed child), transformed by the piece
        // rotation; unplaced elements emit nothing.
        let mut pools = HashMap::new();
        pools.insert("streets", TemplatePool {
            name: "streets", fallback: None,
            elements: vec![PoolElement::new(
                "street".into(), 10, Projection::Rigid)
                .with_connectors(edge_connectors(
                    "street", "streets", 5, 9))
                .with_loot(vec![LootAttachment {
                    offset: (1, 2, 0),
                    block: "minecraft:barrel",
                    loot_table:
                        "minecraft:chests/village/village_armorer",
                    loot_seed: 7,
                }])
                .with_spawners(vec![
                    SpawnerAttachment::vanilla(
                        (-1, 1, 0), "minecraft:zombie")])],
        });
        // Never targeted: its records must not appear.
        pools.insert("houses", TemplatePool {
            name: "houses", fallback: None,
            elements: vec![PoolElement::new(
                "house".into(), 10, Projection::Rigid)
                .with_loot(vec![LootAttachment {
                    offset: (0, 1, 0),
                    block: "minecraft:chest",
                    loot_table: "minecraft:chests/simple_dungeon",
                    loot_seed: 9,
                }])],
        });
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(edge_connectors(
                "street", "streets", 9, 9))
            .with_loot(vec![LootAttachment {
                offset: (2, 1, -1),
                block: "minecraft:chest",
                loot_table:
                    "minecraft:chests/village/village_cartographer",
                loot_seed: 42,
            }])
            .with_spawners(vec![SpawnerAttachment {
                // Custom tuning survives, not reset to
                // vanilla defaults.
                spawn_count: 2, min_spawn_delay: 100,
                ..SpawnerAttachment::vanilla(
                    (0, 3, 2), "minecraft:skeleton")
            }]);
        let config = AssemblyConfig { max_pieces: 8,
                                      ..AssemblyConfig::default() };
        let mut rng = PyRandom::new(42);
        // Start rotated once: offset (2, 1, -1) rotates
        // to (1, 1, 2) (connector transform), so the
        // chest lands at centre + (1, 1, 2).
        let out = assemble_output(
            &pools, &start, 10, 64, 20, 1, config,
            &mut rng, &sizes, &mut |_, _| 64);
        assert!(out.pieces.len() > 1, "{:?}", out.pieces);
        assert_eq!(out.junctions.len(), out.pieces.len());
        // One loot + one spawner per placed piece, none
        // from the unplaced house element.
        assert_eq!(out.loot.len(), out.pieces.len());
        assert_eq!(out.spawners.len(), out.pieces.len());
        assert!(out.loot.iter().all(|r| {
            r.loot_table != "minecraft:chests/simple_dungeon"
                && out.pieces[r.piece].template == r.template
        }));
        let first = &out.loot[0];
        assert_eq!((first.piece, first.pos, first.block,
                    first.loot_seed),
                   (0, (11, 65, 22), "minecraft:chest", 42));
        let spawner = &out.spawners[0];
        assert_eq!((spawner.piece, spawner.mob,
                    spawner.spawn_count,
                    spawner.min_spawn_delay,
                    spawner.max_spawn_delay,
                    spawner.required_player_range),
                   (0, "minecraft:skeleton", 2, 100, 800, 16));
        // Child records sit inside their piece footprint
        // at base_y + offset_y, fields intact.
        for record in &out.loot[1..] {
            let piece = &out.pieces[record.piece];
            assert_eq!(record.template, "street");
            assert_eq!(record.block, "minecraft:barrel");
            assert_eq!(record.loot_seed, 7);
            assert_eq!(record.pos.1, piece.base_y + 2);
            assert!(piece.bbox.0 <= record.pos.0
                    && record.pos.0 < piece.bbox.2
                    && piece.bbox.1 <= record.pos.2
                    && record.pos.2 < piece.bbox.3,
                    "{record:?} vs {piece:?}");
        }
        assert!(out.spawners[1..].iter().all(|r| {
            r.mob == "minecraft:zombie"
                && r.spawn_count == 4
                && r.pos.1
                    == out.pieces[r.piece].base_y + 1
        }));
        // Deterministic: same seed, same records; the
        // pieces-only entry places the same pieces.
        let mut rng2 = PyRandom::new(42);
        let again = assemble_output(
            &pools, &start, 10, 64, 20, 1, config,
            &mut rng2, &sizes, &mut |_, _| 64);
        assert_eq!(out.loot, again.loot);
        assert_eq!(out.spawners, again.spawners);
        let mut rng3 = PyRandom::new(42);
        let pieces = assemble(
            &pools, &start, 10, 64, 20, 1, config,
            &mut rng3, &sizes, &mut |_, _| 64);
        assert_eq!(pieces.len(), out.pieces.len());
        // Empty start: no pieces, no phantom records.
        let empty = PoolElement::new("empty".into(), 1,
                                     Projection::Rigid)
            .with_loot(start.loot.clone())
            .with_spawners(start.spawners.clone());
        let mut rng4 = PyRandom::new(1);
        let none = assemble_output(
            &pools, &empty, 0, 64, 0, 0, config,
            &mut rng4, &sizes, &mut |_, _| 64);
        assert!(none.pieces.is_empty() && none.loot.is_empty()
                && none.spawners.is_empty()
                && none.junctions.is_empty());
    }

    #[test]
    fn processor_nesting_depth_cap() {
        // A pathologically deep processor nest must stop
        // at MAX_PROCESSOR_DEPTH nested lists with each
        // walk's neutral answer, not recurse until the
        // stack overflows. `deep(n, leaf, kind)` wraps
        // the leaf list in `n` container lists, so the
        // leaf sits at depth n: 127 is reached, 128 is
        // past the cap, in every walk alike.
        fn deep(wrappers: usize, leaf: Processor,
                kind: usize) -> &'static [Processor] {
            let mut current: &'static [Processor] =
                Box::leak(vec![leaf].into_boxed_slice());
            for _ in 0..wrappers {
                let proc = match kind {
                    0 => {
                        let lists: &'static [&'static [Processor]] =
                            Box::leak(
                                vec![current].into_boxed_slice());
                        Processor::Reference(lists)
                    }
                    1 => Processor::Condition {
                        block: "minecraft:stone",
                        then: current, otherwise: &[],
                    },
                    2 => {
                        let lists: &'static
                            [(i32, &'static [Processor])] =
                            Box::leak(vec![(1, current)]
                                .into_boxed_slice());
                        Processor::ApplyRandom(lists)
                    }
                    _ => Processor::Capped {
                        limit: 1, delegate: current,
                    },
                };
                current = Box::leak(
                    vec![proc].into_boxed_slice());
            }
            current
        }
        let ctx = ProcessorContext::default();
        // Name pipeline (Reference/Condition/ApplyRandom
        // all run the leaf; Capped is a post-pass and
        // passes through at any depth).
        let set = Processor::SetBlock("minecraft:cobblestone");
        for kind in 0..3 {
            assert_eq!(process_block_name_ctx(
                "minecraft:stone", &ctx, deep(127, set, kind),
                0.0), "minecraft:cobblestone", "kind {kind}");
            assert_eq!(process_block_name_ctx(
                "minecraft:stone", &ctx, deep(128, set, kind),
                0.0), "minecraft:stone", "kind {kind}");
            assert_eq!(process_block_name_ctx(
                "minecraft:stone", &ctx, deep(200, set, kind),
                0.0), "minecraft:stone", "kind {kind}");
        }
        // Existence walks, every container kind.
        let ignore = Processor::BlockIgnore(&["minecraft:stone"]);
        for kind in 0..4 {
            assert!(processor_ignores(
                "minecraft:stone", deep(127, ignore, kind)),
                "kind {kind}");
            assert!(!processor_ignores(
                "minecraft:stone", deep(128, ignore, kind)),
                "kind {kind}");
            assert!(has_processor(
                deep(127, Processor::DiscardInput, kind),
                |p| matches!(p, Processor::DiscardInput)),
                "kind {kind}");
            assert!(!has_processor(
                deep(200, Processor::DiscardInput, kind),
                |p| matches!(p, Processor::DiscardInput)),
                "kind {kind}");
        }
        // The remaining walks at the boundary (Reference
        // nest; the other containers share the counter).
        let protect =
            Processor::ProtectedBlocks(&["minecraft:bedrock"]);
        assert!(processor_protects(
            "minecraft:bedrock", deep(127, protect, 0)));
        assert!(!processor_protects(
            "minecraft:bedrock", deep(128, protect, 0)));
        assert!(processor_discards(
            deep(127, Processor::DiscardInput, 0)));
        assert!(!processor_discards(
            deep(128, Processor::DiscardInput, 0)));
        assert!(processor_any_capped_stopping(
            Some("minecraft:stone"),
            deep(127, Processor::DiscardInput, 0),
            &|p: &Processor| {
                matches!(p, Processor::DiscardInput)
            }));
        assert!(!processor_any_capped_stopping(
            Some("minecraft:stone"),
            deep(128, Processor::DiscardInput, 0),
            &|p: &Processor| {
                matches!(p, Processor::DiscardInput)
            }));
        // Rot past the cap keeps (neutral), gravity past
        // the cap is absent, in both traversals.
        let rot = Processor::BlockRot(0.0);
        assert!(!block_rot_keeps(
            "minecraft:stone", deep(127, rot, 0), 0.5));
        assert!(block_rot_keeps(
            "minecraft:stone", deep(128, rot, 0), 0.5));
        assert!(!block_rot_keeps_capped_stopping(
            "minecraft:stone", deep(127, rot, 0), 0.5));
        assert!(block_rot_keeps_capped_stopping(
            "minecraft:stone", deep(128, rot, 0), 0.5));
        let gravity = Processor::GravityOffset(3);
        assert_eq!(gravity_offset(deep(127, gravity, 0)),
                   Some(3));
        assert_eq!(gravity_offset(deep(128, gravity, 0)),
                   None);
        assert_eq!(gravity_offset_for_capped_stopping(
            "minecraft:stone", deep(127, gravity, 0)),
            Some(3));
        assert_eq!(gravity_offset_for_capped_stopping(
            "minecraft:stone", deep(128, gravity, 0)),
            None);
        // Capped collection/simulation agree with the
        // pipeline: a capped leaf past the cap is
        // neither collected nor reached by a stamp.
        let capped = Processor::Capped { limit: 1, delegate: &[] };
        let mut out = Vec::new();
        collect_capped(deep(127, capped, 0), &mut out);
        assert_eq!(out.len(), 1);
        let mut out = Vec::new();
        collect_capped(deep(128, capped, 0), &mut out);
        assert!(out.is_empty());
        assert_eq!(capped_paths_for(
            "minecraft:stone", &ctx, deep(127, capped, 0),
            0.0).len(), 1);
        assert!(capped_paths_for(
            "minecraft:stone", &ctx, deep(128, capped, 0),
            0.0).is_empty());
    }

    #[test]
    fn start_check_radius_cap() {
        // Over-cap radii fail closed with no sampling
        // instead of walking a (2r+1)^2 square forever;
        // at-cap and production radii sample as before.
        let biome_calls = std::cell::Cell::new(0usize);
        let height_calls = std::cell::Cell::new(0usize);
        let mut biome = |_: i32, _: i32| {
            biome_calls.set(biome_calls.get() + 1);
            true
        };
        let mut height = |_: i32, _: i32| {
            height_calls.set(height_calls.get() + 1);
            70
        };
        for radius in [MAX_START_CHECK_RADIUS_CHUNKS + 1,
                       i32::MAX] {
            let checks = StartChecks {
                biome_radius_chunks: Some(radius),
                ..StartChecks::default()
            };
            assert!(!checks.pass((0, 0), 64, 63,
                                 &mut biome, &mut height),
                    "biome radius {radius}");
            let checks = StartChecks {
                terrain_radius_chunks: Some(radius),
                terrain_range: Some(10),
                ..StartChecks::default()
            };
            assert!(!checks.pass((0, 0), 64, 63,
                                 &mut biome, &mut height),
                    "terrain radius {radius}");
        }
        assert_eq!(biome_calls.get(), 0);
        assert_eq!(height_calls.get(), 0);
        // At the cap both checks still sample the full
        // 65x65 square and pass on flat/allowed input.
        let checks = StartChecks {
            biome_radius_chunks:
                Some(MAX_START_CHECK_RADIUS_CHUNKS),
            terrain_radius_chunks:
                Some(MAX_START_CHECK_RADIUS_CHUNKS),
            terrain_range: Some(10),
            ..StartChecks::default()
        };
        assert!(checks.pass((0, 0), 64, 63,
                            &mut biome, &mut height));
        assert_eq!(biome_calls.get(), 65 * 65);
        assert_eq!(height_calls.get(), 65 * 65);
        // A terrain radius with no range samples
        // nothing today and must not fail on radius
        // alone; negative radii keep clamping to the
        // centre chunk (one sample).
        let checks = StartChecks {
            terrain_radius_chunks: Some(i32::MAX),
            ..StartChecks::default()
        };
        assert!(checks.pass((0, 0), 64, 63,
                            &mut biome, &mut height));
        assert_eq!(height_calls.get(), 65 * 65);
        let checks = StartChecks {
            biome_radius_chunks: Some(-5),
            ..StartChecks::default()
        };
        assert!(checks.pass((0, 0), 64, 63,
                            &mut biome, &mut height));
        assert_eq!(biome_calls.get(), 65 * 65 + 1);
    }

    #[test]
    fn start_check_terrain_range_stops_sampling_early() {
        // Regression: the terrain-range walk sampled the
        // whole (2r+1)^2 square even after the height
        // spread already exceeded the limit, although
        // the spread can only grow. A cliff between the
        // first two sampled centres must fail the gate
        // after exactly those two height samples.
        let height_calls = std::cell::Cell::new(0usize);
        let checks = StartChecks {
            terrain_radius_chunks:
                Some(MAX_START_CHECK_RADIUS_CHUNKS),
            terrain_range: Some(10),
            ..StartChecks::default()
        };
        assert!(!checks.pass(
            (0, 0), 64, 63,
            &mut |_, _| true,
            &mut |_, _| {
                let call = height_calls.get();
                height_calls.set(call + 1);
                if call == 0 { 64 } else { 90 }
            }));
        assert_eq!(height_calls.get(), 2);
        // Within the limit every centre is still sampled
        // and the gate passes, as before.
        height_calls.set(0);
        assert!(checks.pass(
            (0, 0), 64, 63,
            &mut |_, _| true,
            &mut |_, _| {
                height_calls.set(height_calls.get() + 1);
                70
            }));
        assert_eq!(height_calls.get(), 65 * 65);
    }

    #[test]
    fn start_check_biome_gate_sole_owner_is_biome_predicate() {
        // Sole-owner pin: this file defines no biome list;
        // the radius gate only samples the caller's
        // predicate, and the one production biome-radius
        // gate (woodland_mansion, radius 1) is fed from
        // live48::biome_predicate's explicit set
        // {dark_forest 29, pale_garden 193} via
        // structures::structure_predicate. Explicit
        // membership only -- not a has_structure tag claim.
        use crate::live48::biome_predicate::
            explicit_structure_predicate;
        let checks = StartChecks {
            biome_radius_chunks: Some(1),
            ..StartChecks::default()
        };
        // Every sampled chunk centre in a member biome
        // passes, for each member of the explicit set.
        for member in [29, 193] {
            assert!(checks.pass(
                (0, 0), 70, 63,
                &mut |_, _| explicit_structure_predicate(
                    "woodland_mansion", member, 70),
                &mut |_, _| 70), "member {member}");
        }
        // One non-member sample (plains 1) at a corner
        // chunk centre (-9, -9) fails the whole gate:
        // membership is the explicit set's, not a local
        // widening, and the radius really is sampled.
        assert!(!checks.pass(
            (0, 0), 70, 63,
            &mut |x, z| explicit_structure_predicate(
                "woodland_mansion",
                if (x, z) == (-9, -9) { 1 } else { 29 }, 70),
            &mut |_, _| 70));
        // An unknown structure name has no explicit set
        // and fails closed even in a member biome, rather
        // than falling back to any local list.
        assert!(!checks.pass(
            (0, 0), 70, 63,
            &mut |_, _| explicit_structure_predicate(
                "no_such_structure", 29, 70),
            &mut |_, _| 70));
    }

    #[test]
    fn empty_draw_guard() {
        // Non-positive totals / zero entries return 0
        // immediately and consume no RNG, so the next
        // real draw matches a fresh stream.
        let mut rng = PyRandom::new(7);
        assert_eq!(weighted_draw(&mut rng, 0), 0);
        assert_eq!(weighted_draw(&mut rng, -5), 0);
        assert_eq!(weighted_draw(&mut rng, i64::MIN), 0);
        assert_eq!(group_index(0, &mut rng), 0);
        let mut fresh = PyRandom::new(7);
        assert_eq!(weighted_draw(&mut rng, 100),
                   weighted_draw(&mut fresh, 100));
        // In-range group draws stay in range.
        for seed in 0..16 {
            let mut r = PyRandom::new(seed);
            assert!(group_index(3, &mut r) < 3);
        }
    }

    #[test]
    fn assembly_config_codec_caps() {
        // Self-referential eastward chain: without the
        // caps, size/distance i32::MAX (with a huge
        // max_pieces) expands far past depth 21; with
        // them it must match size 20 / distance 128
        // exactly, same seed, terminators at depth 21.
        let mut pools = HashMap::new();
        pools.insert("chain", TemplatePool {
            name: "chain", fallback: Some("chain"),
            elements: vec![PoolElement::new(
                "link".into(), 1, Projection::Rigid)
                .with_connectors(vec![
                    edge_connector("link", "chain",
                                   Dir::West, 3, 3),
                    edge_connector("link", "chain",
                                   Dir::East, 3, 3),
                ])],
        });
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(vec![edge_connector(
                "link", "chain", Dir::East, 3, 3)]);
        let run = |size: i32, max_distance: i32| {
            let mut rng = PyRandom::new(3);
            assemble(&pools, &start, 0, 64, 0, 0,
                     AssemblyConfig {
                         size, max_distance,
                         use_expansion_hack: false,
                         min_base_y: None,
                         max_pieces: 10_000 },
                     &mut rng, &|_, _| Some((3, 4, 3)),
                     &mut |_, _| 64)
        };
        let capped = run(i32::MAX, i32::MAX);
        let at_cap = run(MAX_ASSEMBLY_SIZE,
                         MAX_ASSEMBLY_DISTANCE);
        assert!(capped.len() > 10,
                "chain should expand, got {}",
                capped.len());
        assert!(capped.iter()
                    .all(|p| p.depth <= MAX_ASSEMBLY_SIZE + 1));
        assert!(capped.iter().all(|p| {
            p.cx.abs() <= MAX_ASSEMBLY_DISTANCE
                && p.cz.abs() <= MAX_ASSEMBLY_DISTANCE
        }));
        assert_eq!(capped.len(), at_cap.len());
        for (a, b) in capped.iter().zip(&at_cap) {
            assert_eq!((&a.template, a.cx, a.cz, a.depth),
                       (&b.template, b.cx, b.cz, b.depth));
        }
        // In-range values are untouched: size 1 still
        // ends in fallback terminators at depth 2.
        let small = run(1, 80);
        assert!(small.iter().all(|p| p.depth <= 2));
        assert!(small.len() < capped.len());
    }

    #[test]
    fn assembly_max_pieces_cap() {
        // Branching self-referential pool: four
        // connectors a piece at size/distance caps
        // fills a diamond of ~900 cells, so an
        // uncapped max_pieces would place far past
        // the ceiling; usize::MAX must match the
        // ceiling exactly, same seed.
        let mut pools = HashMap::new();
        pools.insert("grid", TemplatePool {
            name: "grid", fallback: Some("grid"),
            elements: vec![PoolElement::new(
                "link".into(), 1, Projection::Rigid)
                .with_connectors(edge_connectors(
                    "link", "grid", 3, 3))],
        });
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(edge_connectors(
                "link", "grid", 3, 3));
        let run = |max_pieces: usize| {
            let mut rng = PyRandom::new(3);
            assemble(&pools, &start, 0, 64, 0, 0,
                     AssemblyConfig {
                         size: MAX_ASSEMBLY_SIZE,
                         max_distance:
                             MAX_ASSEMBLY_DISTANCE,
                         use_expansion_hack: false,
                         min_base_y: None,
                         max_pieces },
                     &mut rng, &|_, _| Some((3, 4, 3)),
                     &mut |_, _| 64)
        };
        let capped = run(usize::MAX);
        let at_cap = run(MAX_ASSEMBLY_PIECES);
        assert_eq!(capped.len(), MAX_ASSEMBLY_PIECES);
        assert_eq!(capped.len(), at_cap.len());
        for (a, b) in capped.iter().zip(&at_cap) {
            assert_eq!((&a.template, a.cx, a.cz, a.depth),
                       (&b.template, b.cx, b.cz, b.depth));
        }
        // In-range caps are untouched, and the start
        // piece still always places at 0.
        assert_eq!(run(3).len(), 3);
        assert_eq!(run(0).len(), 1);
    }

    #[test]
    fn assembly_connector_cap() {
        // One piece carrying far more connectors than
        // the cap must assemble exactly as if it had
        // declared only the first cap-many, same seed:
        // extra parent connectors place nothing, extra
        // mates never attach, and the expansion hack
        // does not walk them. The extras below would
        // place west/south/north children (and mate
        // from those sides) if they were considered.
        assert_eq!(capped_connectors(&[]).len(), 0);
        let filler = |dir: Dir, n: usize| -> Vec<Connector> {
            (0..n).map(|_| edge_connector(
                "link", "chain", dir, 3, 3)).collect()
        };
        assert_eq!(capped_connectors(
            &filler(Dir::East, MAX_ASSEMBLY_CONNECTORS + 44))
            .len(), MAX_ASSEMBLY_CONNECTORS);
        let make = |extra: bool| {
            // Element connectors: a west mate, an east
            // exit and an interior connector for the
            // expansion hack, then north filler to the
            // cap, then (over cap) the other sides.
            let mut elem_conns = vec![
                edge_connector("link", "chain", Dir::West,
                               3, 3),
                edge_connector("link", "chain", Dir::East,
                               3, 3),
                Connector::new("link", "chain", Dir::East,
                               (0, 0, 0)),
            ];
            elem_conns.extend(filler(
                Dir::North,
                MAX_ASSEMBLY_CONNECTORS - elem_conns.len()));
            if extra {
                elem_conns.extend(filler(Dir::South, 40));
                elem_conns.extend(filler(Dir::West, 40));
            }
            let mut pools = HashMap::new();
            pools.insert("chain", TemplatePool {
                name: "chain", fallback: Some("chain"),
                elements: vec![PoolElement::new(
                    "link".into(), 1, Projection::Rigid)
                    .with_connectors(elem_conns)],
            });
            // Start connectors: east filler to the cap,
            // then (over cap) every other side.
            let mut start_conns =
                filler(Dir::East, MAX_ASSEMBLY_CONNECTORS);
            if extra {
                start_conns.extend(filler(Dir::West, 40));
                start_conns.extend(filler(Dir::South, 40));
                start_conns.extend(filler(Dir::North, 40));
            }
            let start = PoolElement::new(
                "center".into(), 1, Projection::Rigid)
                .with_connectors(start_conns);
            (pools, start)
        };
        let run = |extra: bool| {
            let (pools, start) = make(extra);
            let mut rng = PyRandom::new(3);
            assemble(&pools, &start, 0, 64, 0, 0,
                     AssemblyConfig {
                         size: 3, max_distance: 80,
                         use_expansion_hack: true,
                         // Few pieces: the cap under
                         // test is per-piece fan-out,
                         // not piece count.
                         min_base_y: None, max_pieces: 4 },
                     &mut rng, &|_, _| Some((3, 4, 3)),
                     &mut |_, _| 64)
        };
        let capped = run(true);
        let at_cap = run(false);
        assert!(capped.len() > 1,
                "chain should expand, got {}",
                capped.len());
        assert_eq!(capped.len(), at_cap.len());
        for (a, b) in capped.iter().zip(&at_cap) {
            assert_eq!(
                (&a.template, a.cx, a.base_y, a.cz, a.rot,
                 a.depth),
                (&b.template, b.cx, b.base_y, b.cz, b.rot,
                 b.depth));
        }
    }

    #[test]
    fn assembly_pool_element_cap() {
        // One pool carrying far more elements than
        // the cap must assemble exactly as if it had
        // declared only the first cap-many, same seed,
        // under both draws: the extras below are
        // guaranteed (vanilla draws them first),
        // YUNG-priority (YUNG draws them first),
        // heavy, taller (the expansion hack would
        // reserve their height), and mateable, so
        // considering any of them changes the result.
        let make = |extra: bool| {
            let mut elements = vec![PoolElement::new(
                "link".into(), 1, Projection::Rigid)
                .with_connectors(vec![
                    edge_connector("link", "chain",
                                   Dir::West, 3, 3),
                    edge_connector("link", "chain",
                                   Dir::East, 3, 3),
                    Connector::new("link", "chain",
                                   Dir::East, (0, 0, 0)),
                ])];
            elements.extend(
                (0..MAX_POOL_ELEMENTS - 1).map(|_| {
                    PoolElement::new("filler".into(), 0,
                                     Projection::Rigid)
                }));
            if extra {
                elements.extend((0..40).map(|_| {
                    PoolElement::new("extra".into(), 150,
                                     Projection::Rigid)
                        .with_guaranteed()
                        .with_yung_priority()
                        .with_connectors(vec![
                            edge_connector(
                                "link", "chain",
                                Dir::West, 3, 3),
                            edge_connector(
                                "link", "chain",
                                Dir::East, 3, 3),
                        ])
                }));
            }
            let mut pools = HashMap::new();
            pools.insert("chain", TemplatePool {
                name: "chain", fallback: Some("chain"),
                elements,
            });
            let start = PoolElement::new(
                "center".into(), 1, Projection::Rigid)
                .with_connectors(vec![edge_connector(
                    "link", "chain", Dir::East, 3, 3)]);
            (pools, start)
        };
        let (pools, _) = make(true);
        assert_eq!(pools["chain"].capped_elements().len(),
                   MAX_POOL_ELEMENTS);
        // Only the link weighs anything a draw can
        // pick; the heavy extras past the cap do not.
        assert_eq!(pools["chain"].total_weight(), 1);
        let run = |extra: bool, draws: Draws| {
            let (pools, start) = make(extra);
            let mut rng = PyRandom::new(3);
            assemble_drawing(
                draws, &pools, &start, 0, 64, 0, 0,
                AssemblyConfig {
                    size: 3, max_distance: 80,
                    use_expansion_hack: true,
                    // Few pieces: the cap under test
                    // is pool size, not piece count.
                    min_base_y: None, max_pieces: 4 },
                &mut rng,
                &|name, _| Some(if name == "extra" {
                    (3, 16, 3)
                } else {
                    (3, 4, 3)
                }),
                &mut |_, _| 64)
        };
        for draws in [Draws::Vanilla, Draws::Yung] {
            let capped = run(true, draws);
            let at_cap = run(false, draws);
            assert!(capped.len() > 1,
                    "chain should expand, got {}",
                    capped.len());
            assert!(capped.iter()
                        .all(|p| p.template != "extra"));
            assert_eq!(capped.len(), at_cap.len());
            for (a, b) in capped.iter().zip(&at_cap) {
                assert_eq!(
                    (&a.template, a.cx, a.base_y, a.cz,
                     a.rot, a.depth, a.height, a.bbox),
                    (&b.template, b.cx, b.base_y, b.cz,
                     b.rot, b.depth, b.height, b.bbox));
            }
        }
    }
    #[test]
    fn assembly_element_attachment_cap() {
        // One element carrying far more loot/spawner
        // attachments than the cap must emit exactly
        // as if it had declared only the first
        // cap-many of each kind, on the start piece
        // and on every placed child alike: the extras
        // carry distinct seeds/counts past the cap, so
        // emitting any of them changes the records.
        let attachments = |extra: bool| {
            let n = MAX_ELEMENT_ATTACHMENTS
                + if extra { 40 } else { 0 };
            let loot = (0..n).map(|i| LootAttachment {
                offset: (0, 1, 0),
                block: "minecraft:chest",
                loot_table: "minecraft:chests/simple_dungeon",
                loot_seed: i as i64,
            }).collect::<Vec<_>>();
            let spawners = (0..n).map(|i| {
                SpawnerAttachment {
                    spawn_count: i as i32,
                    ..SpawnerAttachment::vanilla(
                        (0, 1, 0), "minecraft:zombie")
                }
            }).collect::<Vec<_>>();
            (loot, spawners)
        };
        let make = |extra: bool| {
            let (loot, spawners) = attachments(extra);
            let mut pools = HashMap::new();
            pools.insert("chain", TemplatePool {
                name: "chain", fallback: Some("chain"),
                elements: vec![PoolElement::new(
                    "link".into(), 1, Projection::Rigid)
                    .with_connectors(vec![
                        edge_connector("link", "chain",
                                       Dir::West, 3, 3),
                        edge_connector("link", "chain",
                                       Dir::East, 3, 3),
                    ])
                    .with_loot(loot.clone())
                    .with_spawners(spawners.clone())],
            });
            let start = PoolElement::new(
                "center".into(), 1, Projection::Rigid)
                .with_connectors(vec![edge_connector(
                    "link", "chain", Dir::East, 3, 3)])
                .with_loot(loot)
                .with_spawners(spawners);
            (pools, start)
        };
        let run = |extra: bool| {
            let (pools, start) = make(extra);
            let mut rng = PyRandom::new(3);
            assemble_output(
                &pools, &start, 0, 64, 0, 0,
                AssemblyConfig {
                    size: 3, max_distance: 80,
                    use_expansion_hack: false,
                    // Few pieces: the cap under test
                    // is per-piece records, not piece
                    // count.
                    min_base_y: None, max_pieces: 4 },
                &mut rng, &|_, _| Some((3, 4, 3)),
                &mut |_, _| 64)
        };
        let capped = run(true);
        let at_cap = run(false);
        assert!(capped.pieces.len() > 1,
                "chain should expand, got {}",
                capped.pieces.len());
        assert_eq!(capped.loot.len(),
                   capped.pieces.len()
                       * MAX_ELEMENT_ATTACHMENTS);
        assert_eq!(capped.spawners.len(),
                   capped.pieces.len()
                       * MAX_ELEMENT_ATTACHMENTS);
        // Declaration order kept, extras never emit:
        // each piece's records run seed/count
        // 0..cap, start piece included.
        for piece in 0..capped.pieces.len() {
            let seeds: Vec<i64> = capped.loot.iter()
                .filter(|r| r.piece == piece)
                .map(|r| r.loot_seed).collect();
            assert_eq!(seeds.len(), MAX_ELEMENT_ATTACHMENTS);
            assert_eq!(seeds.first(), Some(&0));
            assert_eq!(seeds.last(),
                       Some(&(MAX_ELEMENT_ATTACHMENTS as i64
                           - 1)));
            let counts: Vec<i32> = capped.spawners.iter()
                .filter(|r| r.piece == piece)
                .map(|r| r.spawn_count).collect();
            assert_eq!(counts.len(),
                       MAX_ELEMENT_ATTACHMENTS);
            assert_eq!(counts.last(),
                       Some(&(MAX_ELEMENT_ATTACHMENTS as i32
                           - 1)));
        }
        assert_eq!(capped.loot, at_cap.loot);
        assert_eq!(capped.spawners, at_cap.spawners);
        assert_eq!(capped.pieces.len(), at_cap.pieces.len());
    }
    #[test]
    fn assembly_element_processor_cap() {
        // One element carrying far more processors
        // than the cap must place exactly as if it
        // had declared only the first cap-many, on
        // the start piece and on every placed child
        // alike: the extras carry distinct chances
        // past the cap, so carrying any of them
        // changes the placed pieces (and the list
        // the stamper walks per block).
        let processors = |extra: bool| {
            let n = MAX_ELEMENT_PROCESSORS
                + if extra { 40 } else { 0 };
            (0..n).map(|i| Processor::Mossify(
                i as f32 / 1000.0)).collect::<Vec<_>>()
        };
        let make = |extra: bool| {
            let procs = processors(extra);
            let mut link = PoolElement::new(
                "link".into(), 1, Projection::Rigid)
                .with_connectors(vec![
                    edge_connector("link", "chain",
                                   Dir::West, 3, 3),
                    edge_connector("link", "chain",
                                   Dir::East, 3, 3),
                ]);
            link.processors = procs.clone();
            let mut pools = HashMap::new();
            pools.insert("chain", TemplatePool {
                name: "chain", fallback: Some("chain"),
                elements: vec![link],
            });
            let mut start = PoolElement::new(
                "center".into(), 1, Projection::Rigid)
                .with_connectors(vec![edge_connector(
                    "link", "chain", Dir::East, 3, 3)]);
            start.processors = procs;
            (pools, start)
        };
        let run = |extra: bool| {
            let (pools, start) = make(extra);
            let mut rng = PyRandom::new(3);
            assemble_output(
                &pools, &start, 0, 64, 0, 0,
                AssemblyConfig {
                    size: 3, max_distance: 80,
                    use_expansion_hack: false,
                    // Few pieces: the cap under test
                    // is per-piece list width, not
                    // piece count.
                    min_base_y: None, max_pieces: 4 },
                &mut rng, &|_, _| Some((3, 4, 3)),
                &mut |_, _| 64)
        };
        let capped = run(true);
        let at_cap = run(false);
        assert!(capped.pieces.len() > 1,
                "chain should expand, got {}",
                capped.pieces.len());
        // Declaration order kept, extras never
        // carried: every piece, start included,
        // holds chances 0..cap.
        for piece in &capped.pieces {
            assert_eq!(piece.processors.len(),
                       MAX_ELEMENT_PROCESSORS);
            assert_eq!(piece.processors.first(),
                       Some(&Processor::Mossify(0.0)));
            assert_eq!(piece.processors.last(),
                       Some(&Processor::Mossify(
                           (MAX_ELEMENT_PROCESSORS - 1)
                               as f32 / 1000.0)));
        }
        assert_eq!(capped.pieces.len(), at_cap.pieces.len());
        for (a, b) in capped.pieces.iter()
            .zip(&at_cap.pieces)
        {
            assert_eq!(a.processors, b.processors);
            assert_eq!(
                (&a.template, a.cx, a.base_y, a.cz,
                 a.rot, a.depth),
                (&b.template, b.cx, b.base_y, b.cz,
                 b.rot, b.depth));
        }
    }

    #[test]
    fn assembly_pool_alias_cap() {
        // Alias breadth past the cap must resolve
        // exactly as if only the first cap-many
        // entries had been declared, at every level:
        // the alias list itself, a random alias's
        // targets, a random group's groups, and the
        // chosen group's bindings. Extras past the
        // cap are live-looking (a random alias that
        // would roll, targets/groups/bindings that
        // would win), so considering any of them
        // changes the answer or the RNG stream.
        let filler = PoolAlias::Direct {
            alias: "filler", target: "houses" };
        // Alias list: "late" past the cap stays
        // unknown and the RNG is untouched; at the
        // last in-cap slot it resolves.
        let mut aliases = vec![filler; MAX_ALIAS_ENTRIES];
        aliases.push(PoolAlias::Direct {
            alias: "late", target: "houses" });
        let mut rng = PyRandom::new(5);
        assert_eq!(resolve_pool_alias(&aliases, "late",
                                      &mut rng),
                   "late");
        let mut fresh = PyRandom::new(5);
        assert_eq!(rng.randint(0, 1_000_000),
                   fresh.randint(0, 1_000_000));
        aliases[MAX_ALIAS_ENTRIES - 1] =
            PoolAlias::Direct { alias: "late",
                                target: "houses" };
        let mut rng = PyRandom::new(5);
        assert_eq!(resolve_pool_alias(&aliases, "late",
                                      &mut rng),
                   "houses");
        // Assembly: extras past the cap (a random
        // alias that would roll, a direct alias)
        // change neither the placed pieces nor the
        // RNG stream left after assembly.
        let pools = village_pools();
        let start = PoolElement::new(
            "center".into(), 1, Projection::Rigid)
            .with_connectors(vec![edge_connector(
                "house", "a", Dir::East, 9, 9)]);
        let mut base = vec![PoolAlias::Direct {
            alias: "a", target: "houses" }];
        base.resize(MAX_ALIAS_ENTRIES, filler);
        let mut extra = base.clone();
        extra.push(PoolAlias::Random {
            alias: "r", targets: &[("houses", 1)] });
        extra.push(PoolAlias::Direct {
            alias: "late", target: "missing" });
        let run = |aliases: &[PoolAlias]| {
            let mut rng = PyRandom::new(7);
            let pieces = assemble_with_aliases(
                &pools, aliases, &start, 0, 64, 0, 0,
                AssemblyConfig { max_pieces: 2,
                    ..AssemblyConfig::default() },
                &mut rng, &sizes, &mut |_, _| 64);
            (pieces, rng.randint(0, 1_000_000))
        };
        let (capped, capped_next) = run(&extra);
        let (at_cap, at_cap_next) = run(&base);
        assert_eq!(capped.len(), 2);
        assert_eq!(capped[1].template, "house");
        assert_eq!(capped_next, at_cap_next);
        assert_eq!(capped.len(), at_cap.len());
        for (a, b) in capped.iter().zip(&at_cap) {
            assert_eq!(
                (&a.template, a.cx, a.base_y, a.cz,
                 a.rot, a.depth),
                (&b.template, b.cx, b.base_y, b.cz,
                 b.rot, b.depth));
        }
        // Random targets: only the last in-cap
        // target weighs anything; the heavy extras
        // past the cap never win, and the draw is
        // the at-cap draw.
        let targets = |extra: bool| {
            let mut targets =
                vec![("x", 0); MAX_ALIAS_ENTRIES - 1];
            targets.push(("y", 1));
            if extra {
                targets.resize(
                    MAX_ALIAS_ENTRIES + 40, ("z", 1000));
            }
            &*Box::leak(targets.into_boxed_slice())
        };
        let resolve_random =
            |targets: &'static [(&'static str, i32)]| {
                let aliases = [PoolAlias::Random {
                    alias: "r", targets }];
                let mut rng = PyRandom::new(11);
                let picked = resolve_pool_alias(
                    &aliases, "r", &mut rng);
                (picked, rng.randint(0, 1_000_000))
            };
        let extra_targets = targets(true);
        assert_eq!(resolve_random(extra_targets),
                   resolve_random(targets(false)));
        for seed in 0..16 {
            let aliases = [PoolAlias::Random {
                alias: "r", targets: extra_targets }];
            let mut rng = PyRandom::new(seed);
            assert_eq!(resolve_pool_alias(
                &aliases, "r", &mut rng), "y");
        }
        // Random groups: every in-cap group binds
        // "a" to houses, every extra group to
        // missing; the chosen group is the at-cap
        // choice for the same seed, through both
        // resolvers.
        let house_group: &'static [(&'static str,
                                     &'static str)] =
            &[("a", "houses")];
        let missing_group: &'static [(&'static str,
                                       &'static str)] =
            &[("a", "missing")];
        let groups = |extra: bool| {
            let mut groups =
                vec![house_group; MAX_ALIAS_ENTRIES];
            if extra {
                groups.resize(MAX_ALIAS_ENTRIES + 40,
                              missing_group);
            }
            &*Box::leak(groups.into_boxed_slice())
        };
        let resolve_group = |groups: &'static [
            &'static [(&'static str, &'static str)]]| {
            let aliases = [PoolAlias::RandomGroup {
                alias: "g", groups }];
            let mut rng = PyRandom::new(13);
            let picked = resolve_pool_alias_group(
                &aliases, "g", &mut rng);
            (picked, rng.randint(0, 1_000_000))
        };
        let extra_groups = groups(true);
        assert_eq!(resolve_group(extra_groups),
                   resolve_group(groups(false)));
        assert_eq!(resolve_group(extra_groups).0,
                   [("a", "houses")].as_slice());
        for seed in 0..16 {
            let aliases = [PoolAlias::RandomGroup {
                alias: "g", groups: extra_groups }];
            let mut rng = PyRandom::new(seed);
            assert_eq!(resolve_pool_alias(
                &aliases, "g", &mut rng), "houses");
        }
        // Group bindings: only the first cap-many
        // bindings of the chosen group come back,
        // declaration order kept.
        let mut bindings =
            vec![("a", "houses"); MAX_ALIAS_ENTRIES];
        bindings[MAX_ALIAS_ENTRIES - 1] =
            ("last", "houses");
        bindings.resize(MAX_ALIAS_ENTRIES + 40,
                        ("past", "missing"));
        let bindings: &'static [(&'static str,
                                  &'static str)] =
            Box::leak(bindings.into_boxed_slice());
        let binding_groups: &'static [
            &'static [(&'static str, &'static str)]] =
            Box::leak(vec![bindings].into_boxed_slice());
        let aliases = [PoolAlias::RandomGroup {
            alias: "g", groups: binding_groups }];
        let mut rng = PyRandom::new(17);
        let picked = resolve_pool_alias_group(
            &aliases, "g", &mut rng);
        assert_eq!(picked.len(), MAX_ALIAS_ENTRIES);
        assert_eq!(picked.first(),
                   Some(&("a", "houses")));
        assert_eq!(picked.last(),
                   Some(&("last", "houses")));
        assert!(!picked.iter().any(|b| b.0 == "past"));
    }

    #[test]
    fn pool_alias_group_first_duplicate_wins() {
        // First binding wins in both resolvers: a
        // duplicate random_group behind a direct (or
        // empty-group) first binding must not leak
        // its group, and must not roll.
        const GROUPS: &[&[(&str, &str)]] =
            &[&[("a", "houses")]];
        let direct_first = [
            PoolAlias::Direct { alias: "g",
                                target: "streets" },
            PoolAlias::RandomGroup { alias: "g",
                                     groups: GROUPS },
        ];
        let mut rng = PyRandom::new(19);
        assert!(resolve_pool_alias_group(
            &direct_first, "g", &mut rng).is_empty());
        assert_eq!(resolve_pool_alias(
            &direct_first, "g", &mut rng), "streets");
        let mut fresh = PyRandom::new(19);
        assert_eq!(rng.randint(0, 1_000_000),
                   fresh.randint(0, 1_000_000));
        let empty_first = [
            PoolAlias::RandomGroup { alias: "g",
                                     groups: &[] },
            PoolAlias::RandomGroup { alias: "g",
                                     groups: GROUPS },
        ];
        let mut rng = PyRandom::new(23);
        assert!(resolve_pool_alias_group(
            &empty_first, "g", &mut rng).is_empty());
        assert_eq!(resolve_pool_alias(
            &empty_first, "g", &mut rng), "g");
        let mut fresh = PyRandom::new(23);
        assert_eq!(rng.randint(0, 1_000_000),
                   fresh.randint(0, 1_000_000));
        // And a group first still beats a later
        // duplicate direct binding.
        let group_first = [
            PoolAlias::RandomGroup { alias: "g",
                                     groups: GROUPS },
            PoolAlias::Direct { alias: "g",
                                target: "streets" },
        ];
        let mut rng = PyRandom::new(29);
        assert_eq!(resolve_pool_alias_group(
            &group_first, "g", &mut rng),
            [("a", "houses")].as_slice());
    }

    #[test]
    fn processor_table_breadth_cap() {
        // Processor breadth past the cap must answer
        // exactly as if only the first cap-many
        // entries had been declared, at every level:
        // the list itself, Reference/ApplyRandom
        // sub-lists, a Condition branch, and the
        // leaf tables. Extras past the cap are
        // live-looking (they would rename, ignore,
        // rot, discard or cap the block), so
        // considering any of them changes an answer;
        // the same entry at the last in-cap slot
        // must still act.
        let gold: &'static [Processor] =
            &[Processor::SetBlock("minecraft:gold_block")];
        let empty: &'static [Processor] = &[];
        // Top-level list, through the name pipeline.
        let mut top = vec![Processor::Nop;
                           MAX_PROCESSOR_ENTRIES];
        top.push(Processor::SetBlock(
            "minecraft:gold_block"));
        assert_eq!(process_block_name(
                       "minecraft:stone", &top, 0.5),
                   "minecraft:stone");
        top[MAX_PROCESSOR_ENTRIES - 1] =
            Processor::SetBlock("minecraft:gold_block");
        assert_eq!(process_block_name(
                       "minecraft:stone", &top, 0.5),
                   "minecraft:gold_block");
        // Reference sub-lists and a Condition branch.
        let mut refs = vec![empty; MAX_PROCESSOR_ENTRIES];
        refs.push(gold);
        let refs: &'static [&'static [Processor]] =
            Box::leak(refs.into_boxed_slice());
        assert_eq!(process_block_name(
                       "minecraft:stone",
                       &[Processor::Reference(refs)], 0.5),
                   "minecraft:stone");
        let mut refs = vec![empty; MAX_PROCESSOR_ENTRIES];
        refs[MAX_PROCESSOR_ENTRIES - 1] = gold;
        refs.push(empty);
        let refs: &'static [&'static [Processor]] =
            Box::leak(refs.into_boxed_slice());
        assert_eq!(process_block_name(
                       "minecraft:stone",
                       &[Processor::Reference(refs)], 0.5),
                   "minecraft:gold_block");
        let mut branch = vec![Processor::Nop;
                              MAX_PROCESSOR_ENTRIES];
        branch.push(Processor::SetBlock(
            "minecraft:gold_block"));
        let branch: &'static [Processor] =
            Box::leak(branch.into_boxed_slice());
        assert_eq!(process_block_name(
                       "minecraft:stone",
                       &[Processor::Condition {
                           block: "stone", then: branch,
                           otherwise: empty }], 0.5),
                   "minecraft:stone");
        // Leaf tables: Rule, BlockSwap, Pick.
        let mut rules = vec![
            ProcessorRule::new(
                "dirt", "minecraft:gold_block");
            MAX_PROCESSOR_ENTRIES];
        rules.push(ProcessorRule::new(
            "stone", "minecraft:gold_block"));
        let rules: &'static [ProcessorRule] =
            Box::leak(rules.into_boxed_slice());
        assert_eq!(process_block_name(
                       "minecraft:stone",
                       &[Processor::Rule(rules)], 0.5),
                   "minecraft:stone");
        let mut pairs = vec![
            ("dirt", "minecraft:gold_block");
            MAX_PROCESSOR_ENTRIES];
        pairs.push(("stone", "minecraft:gold_block"));
        let pairs: &'static [(&'static str,
                              &'static str)] =
            Box::leak(pairs.into_boxed_slice());
        assert_eq!(process_block_name(
                       "minecraft:stone",
                       &[Processor::BlockSwap(pairs)], 0.5),
                   "minecraft:stone");
        let mut picks = vec![
            (0.0, "minecraft:gold_block");
            MAX_PROCESSOR_ENTRIES];
        picks.push((1.0, "minecraft:gold_block"));
        let picks: &'static [(f32, &'static str)] =
            Box::leak(picks.into_boxed_slice());
        assert_eq!(process_block_name(
                       "minecraft:stone",
                       &[Processor::Pick {
                           block: "stone", picks,
                           default: None, redraw: false }],
                       0.5),
                   "minecraft:stone");
        // Name sets: ignore / protect / rottable.
        let mut names = vec!["dirt";
                             MAX_PROCESSOR_ENTRIES];
        names.push("stone");
        let names: &'static [&'static str] =
            Box::leak(names.into_boxed_slice());
        assert!(!processor_ignores(
            "stone", &[Processor::BlockIgnore(names)]));
        assert!(!processor_protects(
            "stone",
            &[Processor::ProtectedBlocks(names)]));
        let rot_set = [Processor::BlockRotSet {
            rottable: names, integrity: 0.0 }];
        assert!(block_rot_keeps("stone", &rot_set, 0.5));
        assert!(block_rot_keeps_capped_stopping(
            "stone", &rot_set, 0.5));
        let mut names = vec!["dirt";
                             MAX_PROCESSOR_ENTRIES];
        names[MAX_PROCESSOR_ENTRIES - 1] = "stone";
        names.push("dirt");
        let names: &'static [&'static str] =
            Box::leak(names.into_boxed_slice());
        assert!(processor_ignores(
            "stone", &[Processor::BlockIgnore(names)]));
        assert!(processor_protects(
            "stone",
            &[Processor::ProtectedBlocks(names)]));
        let rot_set = [Processor::BlockRotSet {
            rottable: names, integrity: 0.0 }];
        assert!(!block_rot_keeps("stone", &rot_set, 0.5));
        assert!(!block_rot_keeps_capped_stopping(
            "stone", &rot_set, 0.5));
        // ApplyRandom branches: past the cap neither
        // weighed nor drawn; the heavy past-cap
        // branch cannot steal the in-cap draw.
        let mut branches = vec![(0, empty);
                                MAX_PROCESSOR_ENTRIES];
        branches.push((100, gold));
        let branches: &'static [(i32,
                                 &'static [Processor])] =
            Box::leak(branches.into_boxed_slice());
        assert_eq!(apply_random_index(branches, 0.5),
                   None);
        assert_eq!(process_block_name(
                       "minecraft:stone",
                       &[Processor::ApplyRandom(branches)],
                       0.5),
                   "minecraft:stone");
        let dirt: &'static [Processor] =
            &[Processor::SetBlock("minecraft:dirt")];
        let mut branches = vec![(0, empty);
                                MAX_PROCESSOR_ENTRIES];
        branches[MAX_PROCESSOR_ENTRIES - 1] = (1, gold);
        branches.push((100, dirt));
        let branches: &'static [(i32,
                                 &'static [Processor])] =
            Box::leak(branches.into_boxed_slice());
        assert_eq!(apply_random_index(branches, 0.5),
                   Some(MAX_PROCESSOR_ENTRIES - 1));
        assert_eq!(process_block_name(
                       "minecraft:stone",
                       &[Processor::ApplyRandom(branches)],
                       0.5),
                   "minecraft:gold_block");
        // Capped occurrence past the cap: neither
        // collected nor simulated; at the last
        // in-cap slot both name it, and the
        // collected delegate is the capped list.
        let mut delegate = vec![Processor::Nop;
                                MAX_PROCESSOR_ENTRIES];
        delegate.push(Processor::SetBlock(
            "minecraft:gold_block"));
        let delegate: &'static [Processor] =
            Box::leak(delegate.into_boxed_slice());
        let capped = Processor::Capped {
            limit: 1, delegate };
        let mut top = vec![Processor::Nop;
                           MAX_PROCESSOR_ENTRIES];
        top.push(capped);
        let mut found = Vec::new();
        collect_capped(&top, &mut found);
        assert!(found.is_empty());
        assert!(capped_paths_for(
            "minecraft:stone",
            &ProcessorContext::default(), &top, 0.5)
            .is_empty());
        top[MAX_PROCESSOR_ENTRIES - 1] = capped;
        let mut found = Vec::new();
        collect_capped(&top, &mut found);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path,
                   vec![CappedPathStep::Proc(
                       MAX_PROCESSOR_ENTRIES - 1)]);
        assert_eq!(found[0].delegate.len(),
                   MAX_PROCESSOR_ENTRIES);
        assert_eq!(capped_paths_for(
                       "minecraft:stone",
                       &ProcessorContext::default(),
                       &top, 0.5),
                   vec![vec![CappedPathStep::Proc(
                       MAX_PROCESSOR_ENTRIES - 1)]]);
        // Existence/gravity walks over a Reference
        // table: the past-cap sub-list is invisible
        // to every walk alike.
        let loaded: &'static [Processor] = &[
            Processor::DiscardInput,
            Processor::GravityOffset(3)];
        let mut refs = vec![empty; MAX_PROCESSOR_ENTRIES];
        refs.push(loaded);
        let refs: &'static [&'static [Processor]] =
            Box::leak(refs.into_boxed_slice());
        let via_ref = [Processor::Reference(refs)];
        assert!(!processor_discards(&via_ref));
        assert!(!has_processor(&via_ref, |p| {
            matches!(p, Processor::DiscardInput)
        }));
        assert!(!processor_any_capped_stopping(
            Some("stone"), &via_ref,
            &|p| matches!(p, Processor::DiscardInput)));
        assert_eq!(gravity_offset(&via_ref), None);
        assert_eq!(gravity_offset_for_capped_stopping(
                       "stone", &via_ref), None);
        let mut refs = vec![empty; MAX_PROCESSOR_ENTRIES];
        refs[MAX_PROCESSOR_ENTRIES - 1] = loaded;
        refs.push(empty);
        let refs: &'static [&'static [Processor]] =
            Box::leak(refs.into_boxed_slice());
        let via_ref = [Processor::Reference(refs)];
        assert!(processor_discards(&via_ref));
        assert!(has_processor(&via_ref, |p| {
            matches!(p, Processor::DiscardInput)
        }));
        assert!(processor_any_capped_stopping(
            Some("stone"), &via_ref,
            &|p| matches!(p, Processor::DiscardInput)));
        assert_eq!(gravity_offset(&via_ref), Some(3));
        assert_eq!(gravity_offset_for_capped_stopping(
                       "stone", &via_ref), Some(3));
    }

    #[test]
    fn processor_double_slab_forms() {
        // The stamper renames template `type=double`
        // slabs to Bedrock `*_double_slab` names
        // before the pipeline; every name below is
        // registered in `data/block_registry.txt`.
        // Mossify answers in kind, not single.
        let moss = [Processor::Mossify(1.0)];
        for (name, out) in [
            ("minecraft:stone_brick_slab",
             "minecraft:mossy_stone_brick_slab"),
            ("minecraft:stone_brick_double_slab",
             "minecraft:mossy_stone_brick_double_slab"),
            ("minecraft:cobblestone_slab",
             "minecraft:mossy_cobblestone_slab"),
            ("minecraft:cobblestone_double_slab",
             "minecraft:mossy_cobblestone_double_slab"),
        ] {
            assert_eq!(process_block_name(name, &moss, 0.0),
                       out, "{name}");
        }
        // BlockAge slab arm: any double form ages
        // to the mossy double, copper's mid-name
        // form included; singles stay single.
        let age = [Processor::BlockAge(1.0)];
        for (name, out) in [
            ("minecraft:oak_slab",
             "minecraft:mossy_stone_brick_slab"),
            ("minecraft:oak_double_slab",
             "minecraft:mossy_stone_brick_double_slab"),
            ("minecraft:double_cut_copper_slab",
             "minecraft:mossy_stone_brick_double_slab"),
            ("minecraft:exposed_double_cut_copper_slab",
             "minecraft:mossy_stone_brick_double_slab"),
        ] {
            assert_eq!(process_block_name(name, &age, 0.0),
                       out, "{name}");
        }
        // BlackstoneReplace: doubles replace in
        // kind; `normal_stone_slab` is Bedrock's
        // spelling of Horizon's `stone_slab` arm.
        let black = [Processor::BlackstoneReplace];
        for (name, out) in [
            ("minecraft:cobblestone_double_slab",
             "minecraft:blackstone_double_slab"),
            ("minecraft:mossy_cobblestone_double_slab",
             "minecraft:blackstone_double_slab"),
            ("minecraft:normal_stone_slab",
             "minecraft:polished_blackstone_slab"),
            ("minecraft:smooth_stone_double_slab",
             "minecraft:polished_blackstone_double_slab"),
            ("minecraft:normal_stone_double_slab",
             "minecraft:polished_blackstone_double_slab"),
            ("minecraft:stone_brick_double_slab",
             "minecraft:polished_blackstone_brick_double_slab"),
            ("minecraft:mossy_stone_brick_double_slab",
             "minecraft:polished_blackstone_brick_double_slab"),
            // Singles and unmapped doubles unchanged.
            ("minecraft:cobblestone_slab",
             "minecraft:blackstone_slab"),
            ("minecraft:oak_double_slab",
             "minecraft:oak_double_slab"),
        ] {
            assert_eq!(process_block_name(name, &black, 0.0),
                       out, "{name}");
        }
        // Pipeline agreement: mossify then
        // blackstone keeps the double throughout.
        let both = [Processor::Mossify(1.0),
                    Processor::BlackstoneReplace];
        assert_eq!(process_block_name(
            "minecraft:stone_brick_double_slab", &both, 0.0),
            "minecraft:polished_blackstone_brick_double_slab");
        assert_eq!(process_block_name(
            "minecraft:cobblestone_double_slab", &both, 0.0),
            "minecraft:blackstone_double_slab");
    }

    #[test]
    fn processor_bedrock_name_spellings() {
        // The stamper feeds Bedrock names, so the
        // arms must speak Bedrock: `stone_stairs`
        // is cobblestone stairs, Java stone
        // stairs arrive as `normal_stone_stairs`,
        // and neither `stone_slab` nor
        // `iron_chain` is a registered block.
        let reg = crate::registry::registry();
        let moss = [Processor::Mossify(1.0)];
        let black = [Processor::BlackstoneReplace];
        let age = [Processor::BlockAge(0.0)];
        for (procs, name, roll, out) in [
            (&moss[..], "minecraft:stone_stairs", 0.0,
             "minecraft:mossy_cobblestone_stairs"),
            (&moss[..], "minecraft:cobblestone_stairs", 0.0,
             "minecraft:mossy_cobblestone_stairs"),
            (&moss[..], "minecraft:normal_stone_stairs", 0.0,
             "minecraft:normal_stone_stairs"),
            (&black[..], "minecraft:stone_stairs", 0.0,
             "minecraft:blackstone_stairs"),
            (&black[..], "minecraft:mossy_cobblestone_stairs",
             0.0, "minecraft:blackstone_stairs"),
            (&black[..], "minecraft:normal_stone_stairs", 0.0,
             "minecraft:polished_blackstone_stairs"),
            (&black[..], "minecraft:iron_bars", 0.0,
             "minecraft:chain"),
            (&age[..], "minecraft:oak_stairs", 0.1,
             "minecraft:normal_stone_slab"),
        ] {
            assert_eq!(process_block_name(name, procs, roll),
                       out, "{name}");
            assert!(reg.blocks.contains_key(out),
                    "{out} not registered");
        }
        // Pipeline agreement on the live paths:
        // nether ruined portal (blackstone, then
        // mossify) keeps the chain a chain, and
        // mossified cobble stairs still replace.
        let portal = [Processor::BlackstoneReplace,
                      Processor::Mossify(1.0)];
        assert_eq!(process_block_name(
            "minecraft:iron_bars", &portal, 0.0),
            "minecraft:chain");
        let moss_black = [Processor::Mossify(1.0),
                          Processor::BlackstoneReplace];
        assert_eq!(process_block_name(
            "minecraft:stone_stairs", &moss_black, 0.0),
            "minecraft:blackstone_stairs");
        // Aged stairs feed the blackstone slab
        // arm under the Bedrock spelling.
        let age_black = [Processor::BlockAge(0.0),
                         Processor::BlackstoneReplace];
        assert_eq!(process_block_name(
            "minecraft:oak_stairs", &age_black, 0.1),
            "minecraft:polished_blackstone_slab");
    }

    #[test]
    fn processor_node_budget() {
        // One shared sub-list referenced 256 times,
        // nested six deep: a DAG, not a tree. Every
        // level is inside the depth/breadth caps,
        // yet an unbudgeted walk visits
        // 256^6 leaves. The budget must bound every
        // walk, answering neutrally past it.
        fn wrap(leaf: &'static [Processor])
            -> &'static [Processor]
        {
            let mut current = leaf;
            for _ in 0..6 {
                let lists: &'static [&'static [Processor]] =
                    Box::leak(vec![current; 256]
                        .into_boxed_slice());
                current = Box::leak(
                    vec![Processor::Reference(lists)]
                        .into_boxed_slice());
            }
            current
        }
        // Existence walks still find the leaf down
        // the first branch, exactly as in range.
        let found = wrap(&[
            Processor::DiscardInput,
            Processor::GravityOffset(3),
            Processor::Capped {
                limit: 1,
                delegate: &[Processor::Nop],
            },
        ]);
        assert!(processor_discards(found));
        assert_eq!(gravity_offset(found), Some(3));
        assert_eq!(gravity_offset_for_capped_stopping(
                       "minecraft:stone", found), Some(3));
        // Collecting walks are bounded by the
        // budget, output vec included.
        let mut nodes = Vec::new();
        collect_capped(found, &mut nodes);
        assert!(!nodes.is_empty());
        assert!(nodes.len() <= MAX_PROCESSOR_NODES);
        let paths = capped_paths_for(
            "minecraft:stone",
            &ProcessorContext::default(), found, 0.5);
        assert!(!paths.is_empty());
        assert!(paths.len() <= MAX_PROCESSOR_NODES);
        // No-match walks exhaust the budget and
        // answer with the depth cap's neutral
        // value instead of walking the whole DAG.
        let empty = wrap(&[Processor::Nop]);
        assert!(!processor_discards(empty));
        assert!(!processor_protects(
            "minecraft:stone", empty));
        assert_eq!(gravity_offset(empty), None);
        assert!(!has_processor(empty, |p| {
            matches!(p, Processor::DiscardInput)
        }));
        assert!(block_rot_keeps(
            "minecraft:stone", empty, 0.5));
        assert!(block_rot_keeps_capped_stopping(
            "minecraft:stone", empty, 0.5));
        assert!(!processor_any_capped_stopping(
            Some("minecraft:stone"), empty,
            &|p| matches!(p, Processor::DiscardInput)));
        // A deciding processor after the DAG is
        // past the budget: the pipeline keeps the
        // current name, ignores/rot answer
        // neutrally. The same shapes without the
        // DAG decide normally (in range unchanged).
        let mut after: Vec<Processor> = empty.to_vec();
        after.push(Processor::SetBlock("minecraft:dirt"));
        assert_eq!(process_block_name(
                       "minecraft:stone", &after, 0.5),
                   "minecraft:stone");
        assert_eq!(process_block_name(
                       "minecraft:stone",
                       &[Processor::SetBlock(
                           "minecraft:dirt")], 0.5),
                   "minecraft:dirt");
        let mut after: Vec<Processor> = empty.to_vec();
        after.push(Processor::BlockIgnore(
            &["minecraft:stone"]));
        assert!(!processor_ignores(
            "minecraft:stone", &after));
        assert!(processor_ignores(
            "minecraft:stone",
            &[Processor::BlockIgnore(
                &["minecraft:stone"])]));
        let mut after: Vec<Processor> = empty.to_vec();
        after.push(Processor::BlockRot(0.0));
        assert!(block_rot_keeps(
            "minecraft:stone", &after, 0.5));
        assert!(!block_rot_keeps(
            "minecraft:stone",
            &[Processor::BlockRot(0.0)], 0.5));
        // Gravity after the DAG is likewise past the
        // budget in both gravity walks; without the
        // DAG the same offset is found.
        let mut after: Vec<Processor> = empty.to_vec();
        after.push(Processor::GravityOffset(7));
        assert_eq!(gravity_offset(&after), None);
        assert_eq!(gravity_offset_for_capped_stopping(
                       "minecraft:stone", &after), None);
        assert_eq!(gravity_offset(
                       &[Processor::GravityOffset(7)]),
                   Some(7));
        // Exact spend: one node for the list entered
        // plus one per entry visited, nested lists
        // included -- a non-gravity entry's `None`
        // arm continues the search, and the entry
        // that would decide is missed once the
        // budget is spent before it.
        let flat = [Processor::Nop,
                    Processor::GravityOffset(7)];
        let budget = ProcessorBudget::new(3);
        assert_eq!(gravity_offset_at(&flat, 0, &budget, false),
                   Some(7));
        assert_eq!(budget.get(), 0);
        let budget = ProcessorBudget::new(2);
        assert_eq!(gravity_offset_at(&flat, 0, &budget, false),
                   None);
        assert_eq!(budget.get(), 0);
        let budget = ProcessorBudget::new(3);
        assert_eq!(gravity_offset_for_capped_stopping_at(
                       "minecraft:stone", &flat, 0, &budget),
                   Some(7));
        let budget = ProcessorBudget::new(2);
        assert_eq!(gravity_offset_for_capped_stopping_at(
                       "minecraft:stone", &flat, 0, &budget),
                   None);
        const GRAV: &[Processor] =
            &[Processor::GravityOffset(-2)];
        const REFS: &[&[Processor]] = &[GRAV];
        let nested = [Processor::Reference(REFS)];
        let budget = ProcessorBudget::new(4);
        assert_eq!(gravity_offset_at(&nested, 0, &budget, false),
                   Some(-2));
        assert_eq!(budget.get(), 0);
        let budget = ProcessorBudget::new(3);
        assert_eq!(gravity_offset_at(&nested, 0, &budget, false),
                   None);
        let budget = ProcessorBudget::new(4);
        assert_eq!(gravity_offset_for_capped_stopping_at(
                       "minecraft:stone", &nested, 0,
                       &budget),
                   Some(-2));
        let budget = ProcessorBudget::new(3);
        assert_eq!(gravity_offset_for_capped_stopping_at(
                       "minecraft:stone", &nested, 0,
                       &budget),
                   None);
    }

    #[test]
    fn processor_leaf_table_budget() {
        // Leaf table scans spend budget nodes: 255
        // leaf processors with a full 256-entry
        // non-matching table each, then a deciding
        // 256th processor. Unbudgeted, the deciding
        // processor was reached after 65,280 table
        // comparisons for 257 budget nodes; now the
        // budget runs out inside the tables and the
        // walk answers neutrally. The deciding
        // processor alone still decides (in range
        // unchanged).
        let names: &'static [&'static str] =
            Box::leak(vec!["minecraft:dirt"; 256]
                .into_boxed_slice());
        let mut list: Vec<Processor> =
            vec![Processor::BlockIgnore(names); 255];
        list.push(Processor::BlockIgnore(
            &["minecraft:stone"]));
        assert!(!processor_ignores("minecraft:stone", &list));
        assert!(processor_ignores(
            "minecraft:stone",
            &[Processor::BlockIgnore(&["minecraft:stone"])]));
        let mut list: Vec<Processor> = vec![
            Processor::ProtectedBlocks(names); 255];
        list.push(Processor::ProtectedBlocks(
            &["minecraft:stone"]));
        assert!(!processor_protects("minecraft:stone", &list));
        assert!(processor_protects(
            "minecraft:stone",
            &[Processor::ProtectedBlocks(
                &["minecraft:stone"])]));
        let mut list: Vec<Processor> = vec![
            Processor::BlockRotSet {
                rottable: names, integrity: 0.0 }; 255];
        list.push(Processor::BlockRot(0.0));
        assert!(block_rot_keeps("minecraft:stone", &list, 0.5));
        assert!(block_rot_keeps_capped_stopping(
            "minecraft:stone", &list, 0.5));
        assert!(!block_rot_keeps(
            "minecraft:stone",
            &[Processor::BlockRot(0.0)], 0.5));
        // Pipeline leaf tables likewise: full
        // non-matching Rule tables exhaust the
        // budget before the deciding SetBlock.
        let rules: &'static [ProcessorRule] = Box::leak(
            vec![ProcessorRule::new(
                "minecraft:dirt", "minecraft:sand"); 256]
                .into_boxed_slice());
        let mut list: Vec<Processor> =
            vec![Processor::Rule(rules); 255];
        list.push(Processor::SetBlock("minecraft:dirt"));
        assert_eq!(process_block_name(
                       "minecraft:stone", &list, 0.5),
                   "minecraft:stone");
        assert_eq!(process_block_name(
                       "minecraft:stone",
                       &[Processor::Rule(&[ProcessorRule::new(
                           "minecraft:stone",
                           "minecraft:sand")])], 0.5),
                   "minecraft:sand");
        // Exact spend: one node per entry scanned,
        // stopping at the match.
        let budget = ProcessorBudget::new(2);
        assert!(leaf_table_contains(
            &["minecraft:dirt", "minecraft:stone"],
            "stone", &budget));
        assert_eq!(budget.get(), 0);
        let budget = ProcessorBudget::new(1);
        assert!(!leaf_table_contains(
            &["minecraft:dirt", "minecraft:stone"],
            "stone", &budget));
        assert_eq!(budget.get(), 0);
    }

    #[test]
    fn inclusive_box_end_at_coordinate_edge() {
        // In range: exclusive end minus one, unchanged.
        assert_eq!(inclusive_end(10, 17), 16);
        assert_eq!(inclusive_end(10, 11), 10);
        assert_eq!(expanded_top(64, 5, 0), 68);
        // One-block span on the edge: the saturating
        // exclusive end is `i32::MAX` itself, so the
        // inclusive end is the edge block, not one
        // below the span's min (an inverted box).
        assert_eq!(inclusive_end(i32::MAX, i32::MAX),
                   i32::MAX);
        assert_eq!(expanded_top(i32::MAX, 1, 0), i32::MAX);
        assert_eq!(expanded_top(i32::MAX, 16, 100),
                   i32::MAX);
        // A piece placed on the edge keeps a real
        // one-block box on every axis, and the whole
        // assembly bounds encapsulate it uninverted.
        let piece = PlacedPiece {
            template: "house".into(),
            cx: i32::MAX, base_y: i32::MAX, cz: i32::MAX,
            rot: 0, depth: 0,
            bbox: bbox_of(i32::MAX, i32::MAX, 1, 1),
            height: 1,
            processors: Vec::new(),
            projection: Projection::Rigid,
            ground_level_delta: 1,
        };
        let bb = piece.bounding_box();
        assert_eq!(bb.min, (i32::MAX, i32::MAX, i32::MAX));
        assert_eq!(bb.max, bb.min);
        assert!(bb.contains(bb.min));
        assert_eq!(bb.volume(), 1);
        let bounds = assembly_bounds(&[piece]).unwrap();
        assert_eq!(bounds.min, bb.min);
        assert_eq!(bounds.max, bb.max);
        // Assembly at the edge: the start box removed
        // from free space is that same uninverted box,
        // so a flush child candidate is judged against
        // a real box (and the container clamps at the
        // edge) instead of an inverted one `fits`
        // would wave through.
        let pools: HashMap<&'static str, TemplatePool> =
            HashMap::new();
        let start = PoolElement::new(
            "center".into(), 1, Projection::Rigid);
        let mut rng = PyRandom::new(7);
        let pieces = assemble(
            &pools, &start, i32::MAX, i32::MAX, i32::MAX,
            0, AssemblyConfig::default(), &mut rng,
            &|_, _| Some((1, 1, 1)), &mut |_, _| 64);
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].bounding_box().max,
                   pieces[0].bounding_box().min);
    }

    #[test]
    fn yung_and_limited_counts_both_apply() {
        // An element carrying BOTH a YUNG max_count and
        // a Lithostitched limit is gated by both, so
        // placement must count under both keys: with
        // the old single-key pick only the YUNG name
        // rose and the limit cap never bound (the
        // first case placed every house).
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(edge_connectors("house", "houses",
                                             9, 9));
        for (yung_name, yung_max, limit_key, limit_max,
             want) in [
            // Limit binds, YUNG cap does not.
            ("yung_house", 9, "house", 1, 1),
            // YUNG cap binds, limit does not.
            ("yung_house", 1, "house", 9, 1),
            // Same key for both: one placement counts
            // once, so two houses fit under a cap of 2
            // (double-counting would stop at one).
            ("house", 2, "house", 2, 2),
        ] {
            let mut pools = village_pools();
            for e in &mut pools.get_mut("houses").unwrap()
                .elements
            {
                *e = e.clone()
                    .with_yung_limit(yung_name, yung_max)
                    .with_limit(limit_key, limit_max, 0);
            }
            let mut rng = PyRandom::new(1);
            let pieces = assemble_drawing(
                Draws::Yung, &pools, &start, 0, 64, 0, 0,
                AssemblyConfig::default(), &mut rng, &sizes,
                &mut |_, _| 64);
            assert_eq!(pieces.iter()
                       .filter(|p| p.template == "house")
                       .count(), want,
                       "yung {yung_name}/{yung_max} \
                        limit {limit_key}/{limit_max}");
        }
    }

    #[test]
    fn apply_random_zero_weight_branch_is_unreachable() {
        // `apply_random_index` never draws a branch
        // with weight <= 0, so no existence walk may
        // treat it as reachable: the dead branch below
        // would ignore/protect/discard/rot/settle the
        // block and contribute a capped node, while
        // the pipeline only ever runs the live branch.
        const DEAD: &[Processor] = &[
            Processor::BlockIgnore(&["minecraft:sand"]),
            Processor::ProtectedBlocks(&["minecraft:stone"]),
            Processor::DiscardInput,
            Processor::BlockRot(0.0),
            Processor::GravityOffset(5),
            Processor::Capped {
                limit: 1, delegate: &[Processor::Nop] },
        ];
        const LIVE: &[Processor] = &[Processor::Nop];
        const LISTS: &[(i32, &[Processor])] =
            &[(0, DEAD), (-3, DEAD), (1, LIVE)];
        assert_eq!(apply_random_index(LISTS, 0.0), Some(2));
        assert_eq!(apply_random_index(LISTS, 0.999), Some(2));
        let procs = [Processor::ApplyRandom(LISTS)];
        assert!(!processor_ignores("minecraft:sand", &procs));
        assert!(!processor_protects("minecraft:stone", &procs));
        assert!(!processor_discards(&procs));
        assert!(block_rot_keeps("minecraft:sand", &procs, 0.9));
        assert_eq!(gravity_offset(&procs), None);
        assert!(block_rot_keeps_capped_stopping(
            "minecraft:sand", &procs, 0.9));
        assert_eq!(gravity_offset_for_capped_stopping(
            "minecraft:sand", &procs), None);
        assert!(!processor_any_capped_stopping(
            Some("minecraft:sand"), &procs,
            &|p| matches!(p, Processor::DiscardInput)));
        assert!(!has_processor(
            &procs, |p| matches!(p, Processor::DiscardInput)));
        let mut nodes = Vec::new();
        collect_capped(&procs, &mut nodes);
        assert!(nodes.is_empty(), "{nodes:?}");
        // A positive-weight branch is still checked
        // whole (the drawn list is unknown here), and
        // its capped node keeps its declared index.
        const LIVE_LISTS: &[(i32, &[Processor])] =
            &[(0, LIVE), (1, DEAD)];
        let procs = [Processor::ApplyRandom(LIVE_LISTS)];
        assert!(processor_ignores("minecraft:sand", &procs));
        assert!(processor_discards(&procs));
        assert!(!block_rot_keeps("minecraft:sand", &procs, 0.9));
        assert_eq!(gravity_offset(&procs), Some(5));
        let mut nodes = Vec::new();
        collect_capped(&procs, &mut nodes);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].path, vec![
            CappedPathStep::Proc(0),
            CappedPathStep::ApplyRandom(1),
            CappedPathStep::Proc(5)]);
    }

    #[test]
    fn start_check_cheap_vetoes_sample_nothing() {
        // The gate is a conjunction, so a candidate
        // already vetoed by its Y bounds, an over-cap
        // radius, or a liquid top must not pay for the
        // biome square (up to 65x65 samples) first:
        // those verdicts need no sampling, or one
        // height sample, and used to run after it.
        let biome_calls = std::cell::Cell::new(0usize);
        let height_calls = std::cell::Cell::new(0usize);
        let height_value = std::cell::Cell::new(70);
        let mut biome = |_: i32, _: i32| {
            biome_calls.set(biome_calls.get() + 1);
            true
        };
        let mut height = |_: i32, _: i32| {
            height_calls.set(height_calls.get() + 1);
            height_value.get()
        };
        let reset = || {
            biome_calls.set(0);
            height_calls.set(0);
        };
        // Y-bound vetoes sample nothing, even with a
        // full-cap biome square and a terrain square
        // also declared.
        for (min_y, max_y) in
            [(Some(70), None), (None, Some(60))]
        {
            reset();
            let checks = StartChecks {
                biome_radius_chunks:
                    Some(MAX_START_CHECK_RADIUS_CHUNKS),
                liquid_top: true,
                terrain_radius_chunks: Some(1),
                terrain_range: Some(32),
                min_y, max_y,
            };
            assert!(!checks.pass((0, 0), 64, 63,
                                 &mut biome, &mut height));
            assert_eq!(biome_calls.get(), 0);
            assert_eq!(height_calls.get(), 0);
        }
        // An over-cap terrain radius fails closed
        // before the biome square (and the liquid
        // sample), not after sampling both.
        reset();
        let checks = StartChecks {
            biome_radius_chunks: Some(1),
            liquid_top: true,
            terrain_radius_chunks:
                Some(MAX_START_CHECK_RADIUS_CHUNKS + 1),
            terrain_range: Some(32),
            ..StartChecks::default()
        };
        assert!(!checks.pass((0, 0), 64, 63,
                             &mut biome, &mut height));
        assert_eq!(biome_calls.get(), 0);
        assert_eq!(height_calls.get(), 0);
        // A liquid top vetoes on its one height
        // sample, before any biome/terrain sampling.
        reset();
        height_value.set(63);
        let checks = StartChecks {
            biome_radius_chunks: Some(1),
            liquid_top: true,
            terrain_radius_chunks: Some(1),
            terrain_range: Some(32),
            ..StartChecks::default()
        };
        assert!(!checks.pass((0, 0), 64, 63,
                             &mut biome, &mut height));
        assert_eq!(biome_calls.get(), 0);
        assert_eq!(height_calls.get(), 1);
        // The passing mansion shape still samples
        // everything: 3x3 biome, one liquid height
        // plus the 3x3 terrain square.
        reset();
        height_value.set(70);
        assert!(checks.pass((0, 0), 64, 63,
                            &mut biome, &mut height));
        assert_eq!(biome_calls.get(), 9);
        assert_eq!(height_calls.get(), 1 + 9);
        // An over-cap terrain radius with no range
        // still does not fail on radius alone, and
        // samples no heights.
        reset();
        let checks = StartChecks {
            biome_radius_chunks: Some(1),
            terrain_radius_chunks: Some(i32::MAX),
            ..StartChecks::default()
        };
        assert!(checks.pass((0, 0), 64, 63,
                            &mut biome, &mut height));
        assert_eq!(biome_calls.get(), 9);
        assert_eq!(height_calls.get(), 0);
    }

    #[test]
    fn capped_post_pass_does_not_clone_visited_items() {
        // Regression: the capped post-pass cloned
        // every visited item before borrowing it to
        // the delegate. A clone-counting item pins
        // the borrow-only walk, and the change /
        // unchanged / removal answers stay as before.
        use std::cell::Cell;
        use std::rc::Rc;
        #[derive(PartialEq)]
        struct Counted {
            value: i32,
            clones: Rc<Cell<usize>>,
        }
        impl Clone for Counted {
            fn clone(&self) -> Self {
                self.clones.set(self.clones.get() + 1);
                Counted { value: self.value,
                          clones: self.clones.clone() }
            }
        }
        let clones = Rc::new(Cell::new(0));
        let make = |value: i32| Counted {
            value, clones: clones.clone() };
        // Changed items: cap spends, replacements land.
        let mut items: Vec<Counted> =
            (0..10).map(|_| make(0)).collect();
        let mut rng = PyRandom::new(1);
        let changed = apply_capped(&mut items, 3, &mut rng,
            &|item| Some(Counted {
                value: item.value + 1,
                clones: item.clones.clone() }));
        assert_eq!(changed, 3);
        assert_eq!(items.iter()
                   .filter(|i| i.value == 1).count(), 3);
        assert_eq!(clones.get(), 0,
                   "visited items must not be cloned");
        // Unchanged items do not spend the cap, and
        // removal still counts, both clone-free.
        let mut items: Vec<Counted> =
            (0..4).map(|_| make(7)).collect();
        let (changed, count) = capped_changed_indices(
            &mut items, 2, &mut rng,
            &|item| Some(Counted {
                value: item.value,
                clones: item.clones.clone() }));
        assert_eq!((changed.len(), count), (0, 0));
        let (changed, count) = capped_changed_indices(
            &mut items, 2, &mut rng, &|_| None);
        assert_eq!((changed.len(), count), (2, 2));
        assert!(items.iter().all(|i| i.value == 7));
        assert_eq!(clones.get(), 0);
    }

    #[test]
    fn assembly_heightmap_samples_cached_across_connectors() {
        // Regression: the junction-height and slope
        // caches lived per connector, so the second
        // of two identical connectors re-sampled the
        // junction column and the same rejected
        // house footprint. Assembly-wide, the first
        // connector samples the junction once and
        // the slope footprint twice (the second
        // corner already breaks the limit of 0, so
        // sampling exits early); the second
        // connector samples nothing. The house is
        // rejected on slope either way.
        let mut pools = HashMap::new();
        pools.insert("houses", TemplatePool {
            name: "houses",
            fallback: None,
            elements: vec![PoolElement::new(
                "house".into(), 1,
                Projection::TerrainMatching)
                .with_connectors(edge_connectors(
                    "house", "nowhere", 7, 7))
                .with_max_slope(0)],
        });
        let east = || edge_connector(
            "house", "houses", Dir::East, 9, 9);
        let start = PoolElement::new(
            "center".into(), 1, Projection::Rigid)
            .with_connectors(vec![east(), east()]);
        let height_calls = std::cell::Cell::new(0usize);
        let mut rng = PyRandom::new(5);
        let pieces = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig::default(), &mut rng,
            &|name, _| match name {
                "center" => Some((9, 4, 9)),
                "house" => Some((7, 4, 7)),
                _ => None,
            },
            &mut |x, _| {
                height_calls.set(height_calls.get() + 1);
                64 + x
            });
        assert_eq!(pieces.len(), 1,
                   "slope-rejected house placed: {pieces:?}");
        assert_eq!(height_calls.get(), 3,
                   "junction + slope samples must be \
                    cached across connectors");
    }

    #[test]
    fn capped_walks_skip_leaf_paths_and_unchanged_names() {
        // Regression (speed): `collect_capped_at` /
        // `capped_walk` cloned the occurrence path
        // for every leaf processor and the
        // simulation re-allocated its evolving name
        // after every leaf, changed or not. Leaves
        // now build no path and an unchanged name
        // is not re-allocated; paths, order and
        // name evolution are pinned here over a
        // leaf-heavy list (the allocations
        // themselves are not observable in a test).
        const MOSS: &[Processor] =
            &[Processor::Mossify(1.0)];
        const CAPPED: &[Processor] =
            &[Processor::Capped {
                limit: 1, delegate: MOSS }];
        let ctx = ProcessorContext::default();
        // Unchanged leaves, a rename into the
        // Condition block, then another unchanged
        // leaf: the capped is collected and
        // reached exactly once, at its path.
        let procs = [
            Processor::Gravity,
            Processor::Mossify(0.0),
            Processor::SetBlock("minecraft:sand"),
            Processor::Condition {
                block: "sand", then: CAPPED,
                otherwise: &[] },
            Processor::Gravity,
        ];
        let mut nodes = Vec::new();
        collect_capped(&procs, &mut nodes);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].path, vec![
            CappedPathStep::Proc(3),
            CappedPathStep::Condition(true),
            CappedPathStep::Proc(0)]);
        assert_eq!(capped_paths_for(
            "minecraft:stone", &ctx, &procs, 0.5),
            vec![nodes[0].path.clone()]);
        // Renaming away again selects the
        // otherwise branch: no capped reached.
        let procs = [
            Processor::SetBlock("minecraft:sand"),
            Processor::SetBlock("minecraft:stone"),
            Processor::Condition {
                block: "sand", then: CAPPED,
                otherwise: &[] },
        ];
        assert!(capped_paths_for(
            "minecraft:stone", &ctx, &procs, 0.5)
            .is_empty());
        // Leaf-only list: nothing collected,
        // nothing reached.
        let leaves = [Processor::Gravity,
                      Processor::Mossify(0.0),
                      Processor::SetBlock(
                          "minecraft:sand")];
        let mut nodes = Vec::new();
        collect_capped(&leaves, &mut nodes);
        assert!(nodes.is_empty());
        assert!(capped_paths_for(
            "minecraft:stone", &ctx, &leaves, 0.5)
            .is_empty());
    }

    #[test]
    fn capped_path_buffer_restores_sibling_prefixes() {
        // Regression (speed): `collect_capped_at` /
        // `capped_walk` cloned the whole occurrence
        // prefix for every container and branch.
        // They now share one push/pop buffer, cloned
        // only where an occurrence is recorded, so
        // sibling containers must each see exactly
        // their own prefix: a missed pop would leak
        // the previous sibling's steps into every
        // later path pinned here.
        const CAPPED: &[Processor] = &[Processor::Capped {
            limit: 1, delegate: &[] }];
        const LEAF_THEN_CAPPED: &[Processor] = &[
            Processor::Gravity,
            Processor::Capped { limit: 1, delegate: &[] }];
        const BOTH: &[&[Processor]] =
            &[CAPPED, LEAF_THEN_CAPPED];
        const SECOND: &[&[Processor]] = &[LEAF_THEN_CAPPED];
        let procs = [
            Processor::Reference(BOTH),
            Processor::Reference(SECOND),
            Processor::Condition {
                block: "sand", then: CAPPED,
                otherwise: LEAF_THEN_CAPPED },
            Processor::Capped {
                limit: 1, delegate: CAPPED },
        ];
        use CappedPathStep as Step;
        let want = vec![
            vec![Step::Proc(0), Step::Reference(0),
                 Step::Proc(0)],
            vec![Step::Proc(0), Step::Reference(1),
                 Step::Proc(1)],
            vec![Step::Proc(1), Step::Reference(0),
                 Step::Proc(1)],
            vec![Step::Proc(2), Step::Condition(true),
                 Step::Proc(0)],
            vec![Step::Proc(2), Step::Condition(false),
                 Step::Proc(1)],
            vec![Step::Proc(3)],
            vec![Step::Proc(3), Step::Delegate,
                 Step::Proc(0)],
        ];
        let mut nodes = Vec::new();
        collect_capped(&procs, &mut nodes);
        assert_eq!(nodes.iter().map(|n| n.path.clone())
                       .collect::<Vec<_>>(), want);
        // The per-stamp simulation reaches every
        // sibling but the unselected Condition
        // branch, in the same order and spelling.
        let ctx = ProcessorContext::default();
        let mut sand = want.clone();
        sand.remove(4);
        assert_eq!(capped_paths_for(
            "minecraft:sand", &ctx, &procs, 0.5), sand);
        let mut stone = want;
        stone.remove(3);
        assert_eq!(capped_paths_for(
            "minecraft:stone", &ctx, &procs, 0.5), stone);
    }

    #[test]
    fn capped_paths_borrowed_name_keeps_delegate_isolation() {
        // Regression (speed): `capped_paths_for`
        // heap-copied the entry name per stamped
        // block and cloned it inside every capped
        // delegate. The simulation now borrows the
        // name; a non-'static entry name must still
        // work, a leaf rename inside a delegate
        // must select that delegate's Condition,
        // and that rename must not leak to the
        // processors after the outer capped.
        const INNER: &[Processor] =
            &[Processor::Capped {
                limit: 1, delegate: &[] }];
        const DELEGATE: &[Processor] = &[
            Processor::SetBlock("minecraft:sand"),
            Processor::Condition {
                block: "sand", then: INNER,
                otherwise: &[] },
        ];
        let procs = [
            Processor::Capped {
                limit: 1, delegate: DELEGATE },
            Processor::Condition {
                block: "sand", then: INNER,
                otherwise: &[] },
        ];
        let entry = String::from("minecraft:stone");
        let ctx = ProcessorContext::default();
        assert_eq!(capped_paths_for(
            &entry, &ctx, &procs, 0.5),
            vec![
                vec![CappedPathStep::Proc(0)],
                vec![CappedPathStep::Proc(0),
                     CappedPathStep::Delegate,
                     CappedPathStep::Proc(1),
                     CappedPathStep::Condition(true),
                     CappedPathStep::Proc(0)],
            ]);
    }

    #[test]
    fn free_space_remove_single_pass_keeps_union() {
        // Regression (speed): `FreeSpace::remove`
        // scanned the removed list twice per placed
        // piece (covered check, then prune). The
        // single pass must keep the removed union --
        // and therefore every `fits` decision --
        // identical, including the equal-box case
        // where the covering witness must survive
        // its own prune.
        let bx = |min: (i32, i32, i32),
                  max: (i32, i32, i32)| {
            BoundingBox3 { min, max }
        };
        let outer = bx((0, 0, 0), (10, 10, 10));
        let inner = bx((2, 2, 2), (3, 3, 3));
        let far = bx((20, 0, 20), (22, 4, 22));
        let mut free = FreeSpace::new(
            bx((-30, -30, -30), (30, 30, 30)),
            vec![outer, inner, far],
        );
        // Covered by `outer`: not pushed, and the
        // redundant `inner` it covers is pruned in
        // the same pass.
        free.remove(bx((1, 1, 1), (5, 5, 5)));
        assert_eq!(free.removed.len(), 2);
        assert!(!free.fits(&inner));
        assert!(!free.fits(&bx((1, 1, 1), (5, 5, 5))));
        assert!(!free.fits(&far));
        assert!(free.fits(&bx((12, 0, 12), (14, 4, 14))));
        // Equal to the covering box: the witness is
        // kept, the union does not shrink.
        free.remove(outer);
        assert_eq!(free.removed.len(), 2);
        assert!(!free.fits(&outer));
        assert!(!free.fits(&inner));
        // Uncovered box covering `far`: prunes it
        // and is pushed, as before.
        let bigger = bx((19, 0, 19), (25, 6, 25));
        free.remove(bigger);
        assert_eq!(free.removed.len(), 2);
        assert!(!free.fits(&far));
        assert!(!free.fits(&bigger));
        assert!(free.fits(&bx((12, 0, 12), (14, 4, 14))));
        // Outside the container never fits, removed
        // or not.
        assert!(!free.fits(&bx((31, 0, 31), (32, 4, 32))));
    }

    #[test]
    fn trial_order_exact_capacity_keeps_order() {
        // Regression (speed): `trial_order` /
        // `shuffled_expanded` grew their vecs through
        // repeated reallocations on every connector
        // (collect the guaranteed entries, then push
        // up to 150 copies per element). Both now
        // allocate once at the exact expanded size;
        // capacity == len pins that, and the counts /
        // guaranteed-first / same-seed order pin the
        // unchanged semantics (weights clamp to
        // 0..=150, guaranteed entries appear once,
        // first, and never in the expanded list).
        let pool = TemplatePool {
            name: "p", fallback: None,
            elements: vec![
                PoolElement::new("g".into(), 999,
                                 Projection::Rigid)
                    .with_guaranteed(),
                PoolElement::new("a".into(), 100,
                                 Projection::Rigid),
                PoolElement::new("b".into(), 50,
                                 Projection::Rigid),
                PoolElement::new("c".into(), 0,
                                 Projection::Rigid),
                PoolElement::new("d".into(), 200,
                                 Projection::Rigid),
            ],
        };
        let mut rng = PyRandom::new(3);
        let expanded = pool.shuffled_expanded(&mut rng);
        assert_eq!(expanded.len(), 100 + 50 + 150);
        assert_eq!(expanded.capacity(), expanded.len());
        assert_eq!(expanded.iter().filter(|&&i| i == 0)
                   .count(), 0);
        assert_eq!(expanded.iter().filter(|&&i| i == 1)
                   .count(), 100);
        assert_eq!(expanded.iter().filter(|&&i| i == 2)
                   .count(), 50);
        assert_eq!(expanded.iter().filter(|&&i| i == 4)
                   .count(), 150);

        let mut rng = PyRandom::new(3);
        let order = pool.trial_order(&mut rng);
        assert_eq!(order.len(), 1 + 100 + 50 + 150);
        assert_eq!(order.capacity(), order.len());
        assert_eq!(order[0], 0);
        // Same seed, same order: drawing the expanded
        // list before scanning the guaranteed entries
        // must not shift the shuffle stream.
        let mut rng = PyRandom::new(3);
        assert_eq!(pool.trial_order(&mut rng), order);
        // The expanded tail is the same shuffle the
        // standalone draw produces for that seed.
        assert_eq!(&order[1..], &expanded[..]);
    }

    #[test]
    fn candidates_list_built_in_place_keeps_order() {
        // Regression (speed): a connector's
        // vanilla candidate list used to allocate
        // a name vec, one expanded vec per pool,
        // and a listed vec grown by reallocations
        // copying both. It is now one exact-size
        // vec each pool appends into, shuffling
        // its expanded segment in place. The
        // listed sequence must stay exactly the
        // target trial order followed by the
        // fallback trial order for the same seed
        // (guaranteed first, weights clamped,
        // target shuffle drawn before fallback),
        // a missing fallback contributes nothing,
        // at the depth limit only the fallback
        // lists, and the YUNG stack stays in pop
        // order.
        let mut pools = HashMap::new();
        pools.insert("target", TemplatePool {
            name: "target", fallback: Some("fb"),
            elements: vec![
                PoolElement::new("g".into(), 999,
                                 Projection::Rigid)
                    .with_guaranteed(),
                PoolElement::new("a".into(), 30,
                                 Projection::Rigid),
                PoolElement::new("b".into(), 20,
                                 Projection::Rigid),
                PoolElement::new("c".into(), 0,
                                 Projection::Rigid),
            ],
        });
        pools.insert("fb", TemplatePool {
            name: "fb", fallback: None,
            elements: vec![
                PoolElement::new("x".into(), 10,
                                 Projection::Rigid),
                PoolElement::new("y".into(), 5,
                                 Projection::Rigid),
            ],
        });
        let listed = |below: bool, fallback| {
            let mut rng = PyRandom::new(9);
            match Candidates::new(Draws::Vanilla, &pools,
                                  "target", fallback,
                                  below, &mut rng) {
                Candidates::Listed(it) => it
                    .map(|(p, e)| (p.name, e))
                    .collect::<Vec<_>>(),
                Candidates::Weighted { .. } => {
                    panic!("vanilla draws list")
                }
            }
        };
        let mut rng = PyRandom::new(9);
        let mut want: Vec<(&str, usize)> = pools["target"]
            .trial_order(&mut rng).into_iter()
            .map(|e| ("target", e)).collect();
        want.extend(pools["fb"].trial_order(&mut rng)
            .into_iter().map(|e| ("fb", e)));
        assert_eq!(listed(true, Some("fb")), want);
        assert_eq!(want.len(), 1 + 30 + 20 + 10 + 5);
        assert_eq!(want[0], ("target", 0));
        // Missing fallback: target only, and the
        // target shuffle is the same draw.
        assert_eq!(listed(true, Some("nowhere")),
                   &want[..1 + 30 + 20]);
        // Depth limit: fallback only.
        let mut rng = PyRandom::new(9);
        let fb_only: Vec<(&str, usize)> = pools["fb"]
            .trial_order(&mut rng).into_iter()
            .map(|e| ("fb", e)).collect();
        assert_eq!(listed(false, Some("fb")), fb_only);
        assert!(listed(false, None).is_empty());
        // Appending into an empty vec allocates
        // exactly once: capacity == len.
        let mut out = Vec::new();
        let mut rng = PyRandom::new(9);
        pools["target"].append_trial_order(&mut rng,
                                           &mut out);
        assert_eq!(out.len(), 1 + 30 + 20);
        assert_eq!(out.capacity(), out.len());
        // YUNG stack: pop order target, then
        // fallback; fallback only at the limit.
        let stack = |below: bool| {
            let mut rng = PyRandom::new(9);
            match Candidates::new(Draws::Yung, &pools,
                                  "target", Some("fb"),
                                  below, &mut rng) {
                Candidates::Weighted { pools, .. } => pools,
                Candidates::Listed(_) => {
                    panic!("yung draws weigh")
                }
            }
        };
        assert_eq!(stack(true), vec!["fb", "target"]);
        assert_eq!(stack(false), vec!["fb"]);
    }

    #[test]
    fn free_space_converts_candidate_once_keeps_ordering() {
        // Regression (speed): `FreeSpace::fits` /
        // `remove` reconverted (re-ordered) the
        // container and every removed box on every
        // call. They are now stored ordered (only
        // the candidate / new box converts, once),
        // and Horizon's `contains`/`intersects` run
        // directly on the stored form. Inverted
        // field writes must still read as their
        // ordered form (the conversion being hoisted
        // is exactly that ordering), so every box
        // below is written inverted on some axis,
        // and the stored corners pin the ordering.
        let bx = |min: (i32, i32, i32),
                  max: (i32, i32, i32)| {
            BoundingBox3 { min, max }
        };
        let mut free = FreeSpace::new(
            bx((30, 30, 30), (-30, -30, -30)),
            vec![bx((10, 10, 10), (0, 0, 0))],
        );
        assert_eq!(free.container.min, [-30, -30, -30]);
        assert_eq!(free.container.max, [30, 30, 30]);
        assert_eq!(free.removed[0].min, [0, 0, 0]);
        assert_eq!(free.removed[0].max, [10, 10, 10]);
        // Inside the ordered removed box: no fit.
        assert!(!free.fits(&bx((5, 5, 5), (2, 2, 2))));
        // Clear of it, inside the container: fits.
        assert!(free.fits(&bx((20, 0, 20), (12, 4, 12))));
        // Outside the ordered container: no fit.
        assert!(!free.fits(&bx((32, 4, 32), (31, 0, 31))));
        // Covered by the removed box: not pushed.
        free.remove(bx((5, 5, 5), (1, 1, 1)));
        assert_eq!(free.removed.len(), 1);
        assert!(!free.fits(&bx((5, 5, 5), (2, 2, 2))));
        // Uncovered: pushed, and its ordered form
        // now blocks the clear spot above.
        free.remove(bx((25, 6, 25), (19, 0, 19)));
        assert_eq!(free.removed.len(), 2);
        assert_eq!(free.removed[1].min, [19, 0, 19]);
        assert_eq!(free.removed[1].max, [25, 6, 25]);
        assert!(!free.fits(&bx((20, 0, 20), (12, 4, 12))));
        // Covering the first removed box prunes it
        // and is pushed in its place; the union --
        // and every `fits` answer -- is unchanged.
        free.remove(bx((11, 11, 11), (-1, -1, -1)));
        assert_eq!(free.removed.len(), 2);
        assert!(!free.fits(&bx((5, 5, 5), (2, 2, 2))));
        assert!(!free.fits(&bx((20, 0, 20), (12, 4, 12))));
        assert!(free.fits(&bx((17, 0, 17), (13, 4, 13))));
    }

    #[test]
    fn yung_cached_total_keeps_pick_sequence() {
        // Regression (speed): `weighted_pick` used to
        // rescan every remaining entry to recompute
        // their clamped weight total on every pick.
        // `Drawing` now maintains that total (built
        // once, decremented on each removal). The
        // drained sequence must stay exactly the old
        // one for the same seed: priority entries
        // first, then weighted picks without
        // replacement (weights clamped to 150, zero
        // and negative weights never drawn), then
        // the fallback pool the same way. The oracle
        // below is the old algorithm step for step,
        // recomputing the total before every pick;
        // any drift in the cached total changes a
        // draw bound and breaks the equality (or
        // loses the entries past the drift).
        let elem = |name: &str, weight: i32| {
            PoolElement::new(name.into(), weight,
                             Projection::Rigid)
        };
        let mut pools = HashMap::new();
        pools.insert("target", TemplatePool {
            name: "target", fallback: Some("fb"),
            elements: vec![
                elem("p0", 5).with_yung_priority(),
                elem("a", 1),
                elem("b", 999),
                elem("c", 0),
                elem("d", 3),
                elem("p1", 7).with_yung_priority(),
                elem("e", -4),
                elem("f", 20),
            ],
        });
        pools.insert("fb", TemplatePool {
            name: "fb", fallback: None,
            elements: vec![
                elem("x", 2),
                elem("y", 0),
                elem("z", 9),
            ],
        });
        let counts: HashMap<&'static str, i32> =
            HashMap::new();
        let mut rng = PyRandom::new(11);
        let mut candidates = Candidates::new(
            Draws::Yung, &pools, "target", Some("fb"),
            true, &mut rng);
        let mut drained = Vec::new();
        while let Some(pick) = candidates.next(
            &pools, &counts, 0, &mut rng)
        {
            drained.push((pick.pool_ref.name, pick.entry));
        }
        // Old algorithm: per pool in pop order,
        // shuffle, partition priority first, then
        // weighted picks with the total recomputed
        // from the remaining entries each time.
        let mut rng = PyRandom::new(11);
        let mut want = Vec::new();
        for name in ["target", "fb"] {
            let pool = &pools[name];
            let mut order: Vec<usize> =
                (0..pool.capped_elements().len()).collect();
            rng.shuffle(&mut order);
            let (priority, mut others): (Vec<_>, Vec<_>) =
                order.into_iter().partition(|&i| {
                    pool.elements[i].yung_priority
                });
            want.extend(priority.iter()
                        .map(|&i| (name, i)));
            while !others.is_empty() {
                let total = weighted_total(
                    others.iter().map(|&i| {
                        pool.elements[i].weight.clamp(0, 150)
                    }));
                let Some(at) = pool.weighted_pick(
                    &others, total, &mut rng)
                else {
                    break;
                };
                want.push((name, others.remove(at)));
            }
        }
        assert_eq!(drained, want);
        // Priority first, zero/negative weights and
        // the spent fallback's zero entry absent,
        // every drawable entry exactly once.
        assert_eq!(drained.len(), 2 + 4 + 2);
        let mut seen: Vec<_> = drained.clone();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), drained.len());
        assert!(drained[..2].iter()
                .all(|&(pool, i)| pool == "target"
                     && (i == 0 || i == 5)));
        assert!(!drained.contains(&("target", 3)));
        assert!(!drained.contains(&("target", 6)));
        assert!(!drained.contains(&("fb", 1)));
    }

    #[test]
    fn zero_limit_capped_delegate_is_dead() {
        // `apply_capped` with limit 0 changes nothing,
        // so a limit-0 delegate's leaves must not
        // ignore/protect/discard/rot/settle/gate a
        // block through the existence walks, and the
        // dead occurrence must not be collected or
        // recorded as eligible. A positive-limit
        // capped nested inside it is its own
        // post-pass and stays live, path included.
        const DEAD: &[Processor] = &[
            Processor::BlockIgnore(&["minecraft:sand"]),
            Processor::ProtectedBlocks(&["minecraft:stone"]),
            Processor::DiscardInput,
            Processor::BlockRot(0.0),
            Processor::BlockRotSet {
                rottable: &["minecraft:sand"],
                integrity: 0.0 },
            Processor::GravityOffset(5),
            Processor::LavaSubmerged,
        ];
        let procs = [Processor::Capped {
            limit: 0, delegate: DEAD }];
        assert!(!processor_ignores("minecraft:sand", &procs));
        assert!(!processor_protects("minecraft:stone", &procs));
        assert!(!processor_discards(&procs));
        assert!(block_rot_keeps("minecraft:sand", &procs, 0.9));
        assert_eq!(gravity_offset(&procs), None);
        assert!(!has_processor(
            &procs,
            |p| matches!(p, Processor::LavaSubmerged)));
        let mut nodes = Vec::new();
        collect_capped(&procs, &mut nodes);
        assert!(nodes.is_empty(), "{nodes:?}");
        assert!(capped_paths_for(
            "minecraft:sand", &ProcessorContext::default(),
            &procs, 0.5).is_empty());
        // The same delegate under a positive limit is
        // still checked whole (cap state unknown at
        // these boundaries), node and path included.
        let procs = [Processor::Capped {
            limit: 1, delegate: DEAD }];
        assert!(processor_ignores("minecraft:sand", &procs));
        assert!(processor_protects("minecraft:stone", &procs));
        assert!(processor_discards(&procs));
        assert!(!block_rot_keeps("minecraft:sand", &procs, 0.9));
        assert_eq!(gravity_offset(&procs), Some(5));
        assert!(has_processor(
            &procs,
            |p| matches!(p, Processor::LavaSubmerged)));
        let mut nodes = Vec::new();
        collect_capped(&procs, &mut nodes);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].limit, 1);
        assert_eq!(capped_paths_for(
            "minecraft:sand", &ProcessorContext::default(),
            &procs, 0.5),
            vec![vec![CappedPathStep::Proc(0)]]);
        // Inner positive-limit capped inside a dead
        // delegate: live again, and only it is
        // collected / eligible, with its full path;
        // the dead leaf beside it stays dead.
        const INNER: &[Processor] = &[
            Processor::DiscardInput,
            Processor::Capped {
                limit: 2,
                delegate: &[Processor::BlockIgnore(
                    &["minecraft:sand"])],
            },
        ];
        let procs = [Processor::Capped {
            limit: 0, delegate: INNER }];
        assert!(processor_ignores("minecraft:sand", &procs));
        assert!(!processor_discards(&procs));
        let want_path = vec![
            CappedPathStep::Proc(0),
            CappedPathStep::Delegate,
            CappedPathStep::Proc(1)];
        let mut nodes = Vec::new();
        collect_capped(&procs, &mut nodes);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].limit, 2);
        assert_eq!(nodes[0].path, want_path);
        assert_eq!(capped_paths_for(
            "minecraft:sand", &ProcessorContext::default(),
            &procs, 0.5), vec![want_path]);
    }

    #[test]
    fn plain_box_precheck_skips_slope_and_expand() {
        // A house candidate outside the container
        // (max_distance 5: its footprint starts at the
        // start piece's east edge and runs past the
        // reach) must pay neither the nine slope
        // samples nor the expansion-hack tallest-pool
        // walk: only the one junction height sample
        // and one `size_of` per rotation. The same
        // candidate inside the container places, and
        // pays both exactly once.
        let mut pools = HashMap::new();
        let mut connectors =
            edge_connectors("house", "houses", 7, 7);
        // Inward connector: its stepped position is
        // inside the hack box, so a fitting candidate
        // really computes `expand_to` (one extra
        // `size_of` for the houses pool's tallest).
        connectors.push(Connector::new(
            "house", "houses", Dir::East, (0, 0, 0)));
        pools.insert("houses", TemplatePool {
            name: "houses", fallback: None,
            elements: vec![PoolElement::new(
                "house".into(), 1,
                Projection::TerrainMatching)
                .with_connectors(connectors)
                .with_max_slope(0)],
        });
        let start = PoolElement::new(
            "center".into(), 1, Projection::Rigid)
            .with_connectors(vec![edge_connector(
                "house", "houses", Dir::East, 9, 9)]);
        // (max_distance, pieces, height samples,
        // house size_of calls)
        for (reach, pieces, heights, house_sizes)
            in [(5, 1, 1, 4), (80, 2, 10, 2)]
        {
            let height_calls = std::cell::Cell::new(0);
            let house_calls = std::cell::Cell::new(0);
            let size_of = |name: &str, rot: i32| {
                if name == "house" {
                    house_calls.set(house_calls.get() + 1);
                }
                sizes(name, rot)
            };
            let mut rng = PyRandom::new(7);
            let placed = assemble(
                &pools, &start, 0, 64, 0, 0,
                AssemblyConfig {
                    size: 1, max_distance: reach,
                    use_expansion_hack: true,
                    min_base_y: None, max_pieces: 64 },
                &mut rng, &size_of,
                &mut |_, _| {
                    height_calls.set(height_calls.get() + 1);
                    64
                });
            assert_eq!(placed.len(), pieces,
                       "reach {reach}");
            assert_eq!(height_calls.get(), heights,
                       "reach {reach}");
            assert_eq!(house_calls.get(), house_sizes,
                       "reach {reach}");
            if reach == 80 {
                assert_eq!(placed[1].template, "house");
                assert_eq!(placed[1].cx, 8);
            }
        }
    }

    #[test]
    fn grown_box_verdict_from_plain_scan() {
        // Regression (speed): a fitting mate whose
        // expansion hack raised its top paid a
        // second full `fits` scan over every
        // removed box. The plain scan now records
        // the nearest removed-box floor above the
        // plain top over the footprint plus the
        // container top, and the grown verdict is
        // two comparisons. That verdict must equal
        // `fits` on the grown box for every top:
        // flush below the blocker floor fits,
        // reaching it intersects, the container
        // top binds when nothing blocks, a box
        // below the base or beside the footprint
        // never blocks, and a plain box that does
        // not fit records no verdict at all.
        let bx = |min: (i32, i32, i32),
                  max: (i32, i32, i32)| {
            BoundingBox3 { min, max }
        };
        let plain = bx((0, 10, 0), (6, 15, 6));
        let grown = |top: i32| bx((0, 10, 0), (6, top, 6));
        let verdict = |fit: (Option<i32>, i32), top: i32| {
            top <= fit.1
                && fit.0.is_none_or(|floor| top < floor)
        };
        let free = FreeSpace::new(
            bx((-30, 0, -30), (30, 50, 30)),
            vec![
                // Above the footprint: floor 20.
                bx((2, 20, 2), (8, 25, 8)),
                // Nearer, but beside the footprint.
                bx((10, 12, 0), (15, 15, 5)),
                // Below the base: ends at 9.
                bx((0, 0, 0), (6, 9, 6)),
                // Corner-touching the footprint
                // (x = z = 6): floor 30.
                bx((6, 30, 6), (9, 35, 9)),
                // Nearest blocker: floor 18.
                bx((-3, 18, 3), (1, 19, 9)),
            ],
        );
        assert!(free.fits(&plain));
        let fit = free.fits_with_blocker(&plain)
            .expect("plain box fits");
        assert_eq!(fit, (Some(18), 50));
        for top in 15..=55 {
            assert_eq!(verdict(fit, top),
                       free.fits(&grown(top)),
                       "grown top {top}");
        }
        assert!(free.fits(&grown(17)));
        assert!(!free.fits(&grown(18)));
        // The plain box written inverted reads as
        // its ordered form, blocker included.
        assert_eq!(
            free.fits_with_blocker(
                &bx((6, 15, 6), (0, 10, 0))),
            Some(fit));
        // No blocker: the container top alone
        // binds, flush with it fits, one past
        // it does not.
        let free = FreeSpace::new(
            bx((-30, 0, -30), (30, 50, 30)),
            vec![bx((10, 12, 0), (15, 15, 5)),
                 bx((0, 0, 0), (6, 9, 6))],
        );
        let fit = free.fits_with_blocker(&plain)
            .expect("plain box fits");
        assert_eq!(fit, (None, 50));
        for top in 15..=55 {
            assert_eq!(verdict(fit, top),
                       free.fits(&grown(top)),
                       "grown top {top}");
        }
        assert!(free.fits(&grown(50)));
        assert!(!free.fits(&grown(51)));
        // Plain rejections record no verdict:
        // intersecting a removed box, and poking
        // out of the container.
        let free = FreeSpace::new(
            bx((-30, 0, -30), (30, 50, 30)),
            vec![bx((3, 12, 3), (9, 20, 9))],
        );
        assert!(!free.fits(&plain));
        assert_eq!(free.fits_with_blocker(&plain), None);
        let outside = bx((28, 10, 0), (34, 15, 6));
        assert!(!free.fits(&outside));
        assert_eq!(free.fits_with_blocker(&outside),
                   None);
    }
}
