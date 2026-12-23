//! Vanilla overworld density engine: `depth`, `sloped_cheese`,
//! `base_3d_noise` (old blended noise), `final_density` including the
//! density-cave terms, and the 1.21 preliminary-surface-level scan.
//!
//! Sources, in order of authority for this file:
//! - `NOISE_RESEARCH.md` section 9 (composition, constants, scan) and
//!   sections 4-8 (NormalNoise parameters, smeared ImprovedNoise,
//!   float32 spline evaluation, shift/climate wiring).
//! - The published vanilla datapack density-function trees for
//!   `overworld/final_density`, `overworld/caves/{entrances,noodle,
//!   pillars,spaghetti_2d,spaghetti_2d_thickness_modulator,
//!   spaghetti_roughness_function}` and the matching `noise/*`
//!   parameters, translated from the newer schema names
//!   (`cache`/`upscale`/`gradient`/`noise`) to their 1.21 equivalents
//!   (`cache`/`interpolated`/`y_clamped_gradient`/unshifted noise).
//!   Caveat: the local datapack copy is a 26.x snapshot whose values
//!   were cross-checked against 1.21 where checked (see
//!   `NOISE_RESEARCH.md`); the cave trees are assumed unchanged from
//!   1.21 and still need a BDS diff to confirm.
//! - Architecture (density graph evaluated at 4x8x4 cell corners,
//!   flat-cached per-column spline values, router-style roots) follows
//!   the Horizon study in `HORIZON_RESEARCH.md`. The spline/cave-tree/
//!   cell-interpolation composition is an independent implementation
//!   of the vanilla algorithm; the noise and aquifer primitives are
//!   direct calls into the vendored Horizon crates (below). Horizon
//!   is LGPL-3.0-or-later, as is velors; see `NOTICE.md` and
//!   `LICENSE`.
//!
//! Wired into generation (0.6.1): `worldgen::Gen` holds the shared
//! per-seed engine ([`density_for_seed`]); `column_at` heights come
//! from [`DensityEngine::surface_height`], `chunk_columns` and the
//! chunk fill use one [`ChunkDensity`] grid per chunk (solid iff
//! density > 0, so cheese/spaghetti/noodle caves and overhangs are
//! real terrain, not a heightfield), and cave-biome depth uses the
//! density column offset. The beardifier node is in the graph
//! and production binds it (see the latest lane notes below).
//!
//! BH per-file lane (density.rs): the noise-based aquifer is now a
//! direct Horizon call, not the BH-lane6 adapted copy (deleted).
//! `horizon_world::worldgen::aquifer::NoiseBasedAquifer` runs per
//! chunk column inside [`AquiferCache`], fed by
//! `horizon_world::worldgen::aquifer::AquiferSamplers` compiled
//! through `horizon_world::worldgen::density::DensityRegistry` +
//! `AquiferConfig` (see `build_aquifer_samplers`): the four aquifer
//! noises keep their 1.21.50 registry parameters, encoded in the
//! newer schema with `normalize: "legacy"` so Horizon's parity
//! amplitudes match the old local stack (test-verified), scales are
//! the vanilla datapack values, and `exclusion` is constant 0
//! (1.21 has no exclusion field; Horizon's is a 26.x addition).
//! Bedrock adaptations, all at the boundary: sentinel
//! `BlockStateId`s (0 = water, 1 = lava, 2 = air) instead of Java
//! registry ids, since Bedrock fluids are runtime hashes; the
//! `surface_level` sampler is this engine's preliminary surface
//! level (capped at 320 instead of vanilla's `i32::MAX`, whose
//! wrapping arithmetic would poison Horizon's skip-above-y for the
//! whole chunk); out-of-volume queries go through Horizon's
//! `DisabledAquifer` global-fluid path. The density engine itself
//! (splines, blended noise, cave trees, cell interpolation) remains
//! the independent 1.21 implementation described above; only the
//! aquifer density roots are Horizon-compiled. Not byte-exact vs
//! BDS until a fresh black-box harvest diffs underground fluids.
//!
//! BH density lane: `base_3d_noise` is also a direct Horizon call
//! (now `BlendedNoise::compile`, see the blended-noise section),
//! and `ChunkDensity` evaluates noodle corners next to core corners
//! above -0.5 instead of only positive ones, so chunk density
//! values match the point sampler in slightly-negative cells too
//! (the aquifer barrier-pressure test consumes the magnitude).
//!
//! BH density lane (earlier pass): the cave noises and the jagged
//! noise became direct Horizon `NoiseStack`s too (they have since
//! moved into the Horizon-compiled roots below, jagged included),
//! so no noise primitive in this file goes through a local
//! wrapper any more. `AquiferCache` now also resets its Horizon
//! `SamplerContext` whenever the queried (seed, chunk) changes,
//! per Horizon's contract that cached sampler results must not
//! cross chunks or graphs (previously it reset only when a new
//! chunk aquifer was inserted, so alternating between two cached
//! chunks of different seeds could read the other graph's cached
//! values). (Superseded below: the cave trees, splines and cell
//! interpolation are Horizon-compiled graph nodes now.)
//!
//! BH density lane (earlier pass): the cave trees and the
//! blended noise composition became Horizon-compiled. The
//! vanilla cave trees already encoded in this file (entrances,
//! spaghetti roughness/2d, pillars, the cheese base term and
//! the four noodle components) are encoded as density-function
//! JSON at the boundary and evaluated live by vendored Horizon
//! code (`horizon_world::worldgen::density::DensityRegistry` +
//! `horizon_core::density::graph::DensityCompiler`, the same
//! path as the aquifer roots; see `build_cave_samplers`), and
//! `base_3d_noise` samples Horizon's own
//! `BlendedNoise::compile` lerp sampler instead of a local
//! alpha/lerp composition over the FbmSet stacks.
//!
//! BH wave2 density lane (this pass): the final composition is
//! Horizon-compiled too, so the whole overworld stack is one
//! Horizon density graph. The climate coordinates
//! (continents/erosion/ridges with `shift_a`/`shift_b` offset,
//! `ridges_folded`), the terrain-shaper splines (offset/factor/
//! jaggedness, generated as spline JSON from the
//! `terrain_splines` tables), `depth`, `sloped_cheese` (with
//! the graph's `old_blended_noise`, seeded by Horizon from
//! `fromHashOf("minecraft:terrain")` exactly as the local
//! `BlendedNoise` is), the core-density range-choice/min/max
//! composition over the cave roots, both slides, the
//! `squeeze(0.64 * interpolated(core))` head, the noodle
//! component recombination after per-component interpolation,
//! and `initial_density_without_jaggedness` are all named
//! Horizon roots (`velors:density/*`, plus the vanilla cave
//! names). [`ChunkDensity`] volume-samples the final root over
//! the chunk (Horizon's interpolated nodes evaluate the
//! 4x8x4 cell corners; its compiler slices the y-invariant
//! climate/spline subtrees), and the point sampler samples the
//! same root scalar-ly, so squeeze/slide/noodle recombination
//! and cell interpolation are vendored Horizon code, not local
//! composition. Horizon evaluates the graph in f32 where the
//! deleted local composition used f64 over f32 noise samples;
//! the equivalence test bounds the difference at `< 2e-4`
//! (`bh_density_final_roots_match_local_composition`, against a
//! reconstruction of the local composition), so sign flips are
//! possible only within that band of a zero crossing.
//!
//! BH density lane (this pass): the beardifier is a graph node,
//! not a local `+ 0.0`. `final_density` (and its direct form) is
//! `add(minecraft:beardifier, min(squeeze(..), noodle))` as in
//! the vanilla tree; Horizon's `WorldField::Beardifier` binding
//! supplies the vendored `horizon_core::density::Beardifier`
//! sampler (rigid pieces + jigsaw junctions) through
//! [`DensityEngine::chunk_with_beardifier`] /
//! [`DensityEngine::sampler_with_beardifier`] /
//! [`DensitySampler::set_beardifier`], and an unbound field
//! falls back to 0.0 exactly as Horizon's world-field fallback
//! does. The per-column [`Column`] values are likewise sampled
//! from the graph's climate/spline/jagged roots instead of a
//! parallel local climate+spline composition, and the reference
//! `squeeze`/`slide` formulas are test-only now. Production
//! binding (worldgen lane, verified by grep at the live48 pass):
//! `worldgen::Gen::chunk_density` always fills through
//! [`DensityEngine::chunk_with_beardifier`] with pieces collected
//! before the fill, and `density_sampler_for_chunk` /
//! `final_density_at` go through
//! [`DensityEngine::sampler_with_beardifier`]; `None` there is
//! preliminary/collection mode or a genuinely empty beard, whose
//! correct value is the graph's 0.0, not a missing binding. The
//! binding API is unchanged by the live48 pass: re-exported
//! `Beardifier`/`RigidPiece`/`JigsawJunction`/`StructureBounds`/
//! `TerrainAdjustment`, `Option<Arc<Beardifier>>` in, per-chunk
//! or per-sampler, cache-invalidating on rebind. (The
//! preliminary-surface scan loop was still local then; wave5
//! below moved it to the router root.)
//!
//! BH live48 density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! `live48::settings::OVERWORLD` is now the single authority for
//! this file's column geometry (`MIN_Y`/`MAX_Y`/`HEIGHT`, chunk
//! volume size/origin, grid length/index, aquifer volume, scan
//! top); the public constant names are kept so callers do not
//! move. `live48::router::BedrockRouter` compiles the graph:
//! the previously absent `temperature`/`vegetation` roots are
//! registered as `d_climate(..)` trees with the noise parameters
//! already live in `vanilla_noise::Climate` (temperature
//! `-10, [1.5,0,1,0,0,0]`, vegetation `-8, [1,1,0,0,0,0]`; no
//! invented data, no silent zero), and
//! `continents`/`erosion`/`ridges`/`depth`/`final_density` are
//! served from the router's compiled samplers while the cave/
//! spline/`initial_density` roots compile through the returned
//! shared compiler. The three spline call sites use
//! `terrain_splines::spline_json` (root wrapper only,
//! bare child splines -- the shape Horizon's decoder
//! requires; the former local `d_spline` duplicate was
//! deleted, see the spline lane note below).
//! Remaining
//! blockers, not hidden: (1) biome climate still samples
//! `vanilla_noise::Climate`, not `BedrockRouter::climate_sampler`
//! -- that switch is BDS-diff-gated (wave5 plan below);
//! (2) the preliminary scan then still looped over
//! `initial_density` (wave5 moved it to the router root);
//! (3) full `NoiseGeneratorSettings` stays unwrappable from this
//! crate (settings header: the vendored decode is private), so
//! sea level etc. remain local data; (4) `worldgen` still carries
//! its own `MIN_Y`/`MAX_Y` literals (outside this file) -- they
//! agree today (-64/319) but are a second authority until that
//! lane aliases `OVERWORLD` too.
//!
//! BH wave5 density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! router/settings live audit. (1) Preliminary scan is now via
//! the router: [`DensityEngine::preliminary_surface_level`] and
//! the aquifer `surface_level` root both sample
//! `BedrockRouter`'s `chunk_surface_level`
//! (`find_top_surface` over `initial_density - 0.390625`,
//! upper 320, lower -64, cell height 8); the local scan loop
//! is deleted. Safety, checked against vendored
//! `FindTopSurfaceSampler`: probes are floor(320/8)*8=320,
//! 312, ..., -64 (the deleted loop's exact set), the
//! threshold subtraction is exact in f32 (0.390625 = 25/64,
//! Sterbenz near the crossing), `(x, z)` is quart-snapped by
//! the router wrapper / aquifer sampler as before, and the
//! root's `-64` "none" cannot be a real hit here because
//! `initial_density` is slid to 0.1171875 at y=-64 (and
//! -0.078125 at y=320), both under the threshold -- pinned
//! by test, with a manual-scan equivalence test over the
//! `initial_density` root. (2) Local duplicates deleted:
//! `CaveSamplers` no longer clones the router's
//! depth/final_density/continents/erosion/ridges samplers
//! into parallel fields (callers read
//! `router.sampler(..)`), and the private `HEIGHT` alias is
//! gone (`OVERWORLD.grid_height()` at the test site).
//! Remaining numeric literals in the graph trees (slide
//! -64..-40 / 240..256, depth gradient -64..320, noodle
//! y-band) are 1.21 datapack tree values, not geometry
//! authority, and deliberately do not follow `OVERWORLD`;
//! `CELL_XZ`/`CELL_Y` are the vanilla interpolation cell,
//! pinned to the router JSON's `cell_height`/bounds by test.
//! `AQUIFER_SEA_LEVEL` stays local (full settings still
//! unwrappable, blocker (3) above).
//!
//! `climate_sampler` BDS-gated plan (not taken here; biome
//! climate still samples `vanilla_noise::Climate` via
//! `worldgen::Gen::climate_at`, quart-cached, and
//! `live48::biome::climate_sampler_for_seed` composes its
//! own sampler with a caller depth): step 1, offline
//! equivalence -- router `climate_sampler()` (quart
//! positions `<< 2`, six fields in Horizon order
//! temperature/humidity/continentalness/erosion/depth/
//! weirdness, quantized x10000) vs `Climate::sample` at the
//! quart origin plus this engine's `depth` root at the
//! quart y; the test added this pass pins quantized
//! agreement within 1 unit, but that is self-consistency,
//! not BDS proof. Step 2, BDS diff -- harvest biome ids /
//! climate targets from a BDS 1.21.50 world for fixed seeds
//! over surface and cave quart cells (depth axis matters
//! underground; surface depth-0 shortcuts must not be
//! compared), and require zero biome-id flips vs the
//! current `Climate` path before switching; any flip is
//! investigated as evaluation-order/cache or depth-root
//! drift, not averaged away. Step 3, switch in the biome/
//! worldgen lanes (outside this file): one sampler per
//! engine graph, a cached `SamplerContext` owned by that
//! graph alone (never the aquifer context), quart inputs
//! only -- block-column callers keep `temperature`/
//! `vegetation`/`column` -- then delete the
//! `climate_sampler_for_seed` composition if its depth
//! argument becomes the router depth root. Step 4, phone
//! test on EXBY's client before any vanilla claim. Until
//! step 2 passes, do not claim router climate live.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! three in-file defects fixed, no composition change.
//! (1) `DensitySampler::surface_height` claimed exactness
//! but only scanned above its preliminary window when the
//! window top itself was solid, so a solid shelf above an
//! air gap at the window top (jagged peak or beardifier
//! shelf) was missed, as was any shelf over an all-air
//! window; it now always scans above the window, capped
//! at y=255 when no beardifier is bound (at y>=256 both
//! interpolated core corners are slid to -0.078125, so
//! `squeeze` is negative and the noodle `min` cannot make
//! the un-bearded density positive) and at `MAX_Y` when
//! one is. (2) `AquiferCache` was keyed by seed, so two
//! distinct same-seed engines alternating through one
//! cache shared Horizon aquifers and a sampler context
//! across compiled graphs, against Horizon's contract;
//! engines now carry a unique graph id and the cache keys
//! on it. (3) `density_for_seed` get-then-insert could
//! publish two engines for one seed under a race; it now
//! publishes through the DashMap entry, so every caller
//! gets the one stored instance (a racing duplicate is
//! dropped unpublished). The aquifer `surface_level`
//! sampler also implements `sample_volume` over one fresh
//! cached context for the whole volume (the aquifer
//! constructor's max-surface sweep), instead of a fresh
//! context per column; values are unchanged.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! router/aquifer/splines production-path audit (caller
//! grep, this pass) plus temperature/vegetation wiring.
//! Production, verified: router `final_density` via
//! `worldgen::Gen::chunk_density` ->
//! [`DensityEngine::chunk_with_beardifier`] (volume sample)
//! and `density_sampler_for_chunk`/`final_density_at` ->
//! [`DensitySampler::final_density`]; router
//! `chunk_surface_level` via
//! [`DensityEngine::preliminary_surface_level`] (worldgen
//! column fallback, carving/material inputs) and as the
//! aquifer `surface_level` root; router
//! continents/erosion/ridges/depth via [`DensityEngine::column`]
//! / [`DensityEngine::depth`] (cave-biome offset through
//! `column_from_climate`); the offset/factor/jaggedness
//! spline roots (`spline_json` over `terrain_splines` tables,
//! coordinates continents/erosion/ridges/ridges_folded)
//! feed depth/sloped_cheese/initial_density inside the
//! graph, so the chunk fill evaluates them live -- no
//! local spline composition remains in production
//! (`eval_spline_f32` is a test reference); the aquifer
//! runs Horizon's `NoiseBasedAquifer` through
//! [`DensityEngine::aquifer_substance`], called from
//! worldgen's terrain fill with the grid's real density
//! (and `live48::terrain`'s aquifer adapter). Wiring
//! taken, the safe in-file part: [`Column`] now carries
//! router `temperature`/`vegetation`, sampled in
//! [`DensityEngine::column`]'s shared cached context, so
//! every production column (sampler surface scan,
//! cave-biome `column_from_climate`) carries the router
//! values from the same graph; and
//! [`DensityEngine::climate`] samples all five climate
//! roots in `Climate::sample` order as the drop-in shape
//! for `Gen::climate_at`. Not taken, deliberately: biome
//! selection still samples `vanilla_noise::Climate`
//! (`Gen::climate_at`, quart-cached) -- that switch is
//! outside this file and stays BDS-diff-gated (plan
//! above); terrain values are unchanged by this pass
//! (temperature/vegetation feed no density root), and
//! router climate must not be claimed the biome authority
//! until that gate and EXBY's phone test pass.

//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! remaining-local-logic audit after `climate()` landed.
//! Deleted toward the Horizon router/graph: (1) the second,
//! separately-constructed `BlendedNoise` instance (its own
//! 40-octave stacks, seeded in parallel with the graph's
//! `old_blended_noise` node inside `sloped_cheese`) --
//! `base_3d_noise` is now the named graph root
//! `velors:density/base_3d_noise`, `sloped_cheese`
//! references that same root instead of an inline copy of
//! the node, and [`DensityEngine::base_3d_noise`] samples
//! it, so one Horizon blended-noise node exists per graph
//! and the equivalence test now pins the production node
//! itself against the reconstructed local stacks (same
//! assertions/tolerance, not weakened); (2) the duplicated
//! five-field climate sampling in `climate()`/`column()`
//! (one private `climate_ctx`, same context and order);
//! (3) hand-rolled router-field sampling in
//! `temperature`/`vegetation`/`depth` and
//! `DensitySampler::final_density`, now delegating to
//! `BedrockRouter::{temperature,vegetation,sample,
//! final_density}`; (4) the public `eval_spline_f32`
//! re-export (grep: no caller outside this file's tests;
//! canonical home stays `terrain_splines`), now test-only.
//! Audited and deliberately kept, with reasons: the `d_*`
//! JSON encoders, noise-parameter table and datapack tree
//! values are boundary data the router only binds by name
//! (no router equivalent; the spline sites call
//! `terrain_splines::spline_json`, root wrapper only);
//! the non-router `CaveSamplers` roots (roughness/entrances/
//! spaghetti_2d/pillars/cheese_base/noodle parts/core/
//! noodle/direct/initial/sloped) are compiled samplers
//! over shared graph subtrees, not local composition --
//! several are test/diagnostic-only and deleting them
//! would delete the equivalence pins, so they stay;
//! `DensitySampler::surface_height`'s bounded scan and
//! `ChunkDensity`'s grid are caller-side adapters over
//! the router final root (the router has no final-density
//! surface scan; its scan is the preliminary one);
//! aquifer sentinel states/`PreliminarySurfaceSampler`/
//! factory are the Bedrock boundary around Horizon's
//! aquifer (the sampler's quart-snap/none mapping mirrors
//! the router's but caps at 320 for the aquifer contract,
//! so it cannot delegate to the `i32::MAX` form);
//! `column_from_climate` is a compat shim with a live
//! `worldgen` caller -- delete it only in the lane that
//! moves that caller to `column()`/`climate()`;
//! `AQUIFER_SEA_LEVEL` stays local until full
//! `NoiseGeneratorSettings` is wrappable (blocker above).
//! No production density composition remains local: every
//! value above is a Horizon graph/router sample or an
//! adapter over one. Biome selection still does NOT use
//! `climate()` (BDS gate below).
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! the local `d_spline`/`d_spline_node` duplicate encoder
//! is deleted; the three production spline sites
//! (offset/factor/jaggedness in `build_cave_samplers`) and
//! the spline-JSON regression test now call
//! `terrain_splines::spline_json` directly (already in
//! scope via the `terrain_splines::*` import). That
//! encoder now emits the root wrapper only, with bare
//! child spline objects, so the earlier notes above
//! claiming it wraps children (and that `d_spline` must
//! stay) are superseded. Output on the valid vanilla
//! tables is byte-identical to the deleted encoder (same
//! format strings, coordinate refs and number formatting;
//! the regression test's exact-JSON pin and Horizon
//! registry decode are unchanged, not weakened);
//! `spline_json` additionally panics on an empty-points
//! node or a child index below -1, where the local copy
//! silently emitted a leaf.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! `climate_ctx` now delegates its first two axes to
//! `BedrockRouter::temperature_vegetation` and the other
//! three to `BedrockRouter::sample`, instead of hand-
//! sampling router fields through `router.sampler(..)`;
//! same roots, same `[x, 0, z]`, same shared context and
//! field order, so values are unchanged by construction.
//! `BUILDER_OFFSET` status, stated plainly because three
//! unrelated "offsets" meet here: (a) `minecraft:offset`
//! is the shift noise inside the `d_climate` trees;
//! (b) `velors:density/offset` / [`Column::offset`] is
//! the terrain-shaper offset spline feeding `depth`;
//! (c) `BUILDER_OFFSET` is neither -- it is the private
//! constant in `biome_params.rs` stamped on every
//! overworld multi-noise `ParameterPoint` that lane
//! builds, and it is still `0.0`, unverified against
//! vanilla (`biome_params::VANILLA_OFFSETS_TRANSCRIBED`
//! is `false`; gaps-072 #4 stays PARTIAL there). This
//! file neither defines nor can close it: the router
//! supplies only the climate axes and `depth` that a
//! biome search consumes, while the preset points and
//! their offsets are the search's other input, and no
//! vanilla preset/offset table exists in-repo to
//! transcribe (biome lane's re-audit; nothing invented
//! or decompiled here). Consequence: even after the
//! BDS-gated router-climate switch below passes, biome
//! winners still compete with offset 0.0 on invented
//! builder points, so router-climate harmonization must
//! never be reported as vanilla-exact biome selection
//! until that separate data gap closes in its own lane.
//! A test pins the flag from this side
//! (`bh_density_router_climate_does_not_close_builder_offset`)
//! so the claim cannot drift silently.
//!
//! BH density lane 0520 (2026-12-16, this file only, no
//! cargo by lane rule -- candidate, not live/phone-verified):
//! land-height scan context harmonization. The production
//! height path (`worldgen::Gen::final_density_at` ->
//! [`DensitySampler::final_density`], and
//! [`DensitySampler::surface_height`] over it) evaluated the
//! same Horizon graph through three contexts per column:
//! `column()` built a fresh cached context, the sampler's
//! preliminary level delegated to the engine's fresh-context
//! form, and only `final_density` used the sampler context,
//! so the climate/spline `cache` nodes re-evaluated per
//! query. `column_ctx` is the single column sampling site;
//! [`DensitySampler::column`] and
//! [`DensitySampler::preliminary_surface_level`] now sample
//! in the sampler's context, sharing those cache nodes with
//! the final-density probes. Values are unchanged (same
//! graph/roots; neither root set contains the beardifier
//! node, so a bound beardifier cannot leak into column or
//! preliminary values), pinned exact against the
//! fresh-context engine forms, beardifier bound and after
//! `clear`, by
//! `bh_density_sampler_height_scan_shares_one_context`.
//! Engine-level `column`/`preliminary_surface_level` keep
//! their fresh-context forms for stateless callers
//! (worldgen column fallback, aquifer surface root).
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! height scans are volume/slice scans, not scalar probes.
//! (1) [`DensitySampler::surface_height`] volume-samples the
//! router `final_density` root over the one column
//! (`[1, 384, 1]`, in the sampler's own beardifier-bound
//! context) and takes the topmost positive cell, replacing
//! the preliminary-window + jagged-margin + above-window
//! scalar scan: that scan always probed from the ceiling
//! (255 un-bearded, `MAX_Y` bearded) down to the surface
//! anyway -- each scalar probe re-evaluating the graph's
//! five interpolated nodes' corners -- so the window only
//! reordered the probes, it never bounded them. The volume
//! form is the same Horizon evaluation the production
//! chunk grid already uses, and sampler-vs-grid height
//! equality is pinned column for column (beardifier bound
//! and not); the brute-force scalar equality tests are kept
//! unchanged, so a volume-vs-scalar sign flip inside the
//! f32 band the chunk test already bounds (`< 2e-4`)
//! would still fail loudly instead of being averaged away.
//! The preliminary level and column jaggedness are no
//! longer inputs to the height scan at all (both remain
//! live for their other consumers). (2)
//! [`ChunkDensity::surface_height`] /
//! [`ChunkDensity::surface_heights`] scan the grid's
//! column slices directly (layout `(lx + lz * 16) *
//! grid_height`, output index `lx * 16 + lz` -- the
//! transpose is pinned against the per-column form for
//! all 256 columns) instead of routing every cell through
//! `density()`'s asserts and checked `grid_index` math;
//! values are identical, only the addressing changes.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! cache/scratch harmonization, values unchanged.
//! (1) `AquiferCache` eviction was clear-all: inserting the
//! 65th chunk column dropped all 64 cached Horizon
//! aquifers, so a `Gen` alternating between two regions
//! more than 64 chunks apart (or simply generating past
//! 64) recomputed every aquifer's surface sweep and cell
//! jitter. It is now a true LRU at chunk-switch
//! granularity: recency updates only when the queried
//! (graph, chunk) key changes -- the same switch that
//! already resets the shared sampler context -- so the
//! per-block path pays no order maintenance, and inserting
//! past the cap evicts only the least-recently-queried
//! chunk column. Evicted aquifers recompute exactly
//! (deterministic per seed, as before); the cap, the
//! graph-id keying and the context-reset contract are
//! unchanged. (2) [`DensitySampler::surface_height`]
//! reuses one scratch column buffer instead of allocating
//! a fresh 384-cell vec per scan, and
//! [`DensityEngine::final_density`] samples the router
//! root in a fresh cached context directly instead of
//! building a throwaway [`DensitySampler`] (whose column
//! cache it never used); both are the same Horizon
//! evaluation as before, pinned exact in tests. The
//! remaining router gap is unchanged and not papered
//! over: the 1.21 `vein_toggle`/`vein_ridged`/`vein_gap`
//! slots still have no roots in this graph (large
//! copper/iron veins unplaced; `live48::router` maps them
//! `Separate`), and no vein tree values were invented
//! here to fill them -- that needs the datapack trees
//! transcribed in their own pass, then a worldgen-lane
//! caller, before any vein claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! ore-vein roots landed dark (plan-ores2 V1), closing the
//! "no vein tree values" gap above without changing any
//! terrain byte: nothing consumes them yet. The 1.21
//! `vein_toggle`/`vein_ridged`/`vein_gap` trees are now
//! named Horizon roots (`velors:density/vein_*`) in the
//! same graph/compiler as the cave/final roots, transcribed
//! from the vanilla overworld noise-router trees
//! (cross-checked 2026-12-16 against a generated vanilla
//! `noise_settings/overworld.json` and the four noise
//! registry entries): toggle =
//! `interpolated(range_choice(y in [-60, 51),
//! ore_veininess @1.5, 0))`, ridged = `-0.08f32 +
//! max(|interpolated(range_choice(y, ore_vein_a @4, 0))|,
//! |... ore_vein_b @4 ...|)`, gap = `ore_gap @1`; noises
//! `ore_veininess` -8/[1], `ore_vein_a`/`ore_vein_b`
//! -7/[1], `ore_gap` -5/[1], legacy-normalized like every
//! other registry entry here. Horizon's decoder has no
//! `minecraft:y` coordinate node, so the y input is the
//! gradient identity on [-61, 51] (clamped outside): at
//! integer y -- every scalar probe and every 4x8x4
//! interpolation corner -- its range-choice membership is
//! exactly `y in [-60, 51)`, pinned by test at both band
//! edges and outside them. [`DensityEngine::vein_toggle`]
//! / [`DensityEngine::vein_ridged`] /
//! [`DensityEngine::vein_gap`] sample the roots, and
//! [`DensityEngine::vein_samplers`] hands the compiled
//! samplers to the material-rule lane (V2) sharing this
//! graph's cache namespace, as plan-ores2 requires.
//! Still not live: no `OreVein` material node, no vein
//! blocks in the sentinel table, `features::COPPER_VEIN`/
//! `IRON_VEIN` local model untouched (its deletion is
//! V2's same-commit job), and the y taper / richness /
//! 0.4 threshold / 2% raw chance stay with the future
//! consumer -- they are OreVeinifier logic, not density
//! trees. No vein claim until V2 + census + phone test.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! check10/check11 density mentions closed: both logs'
//! only `src/density.rs` findings were five unused
//! `horizon_core::density::DensitySampler as _` imports
//! (the `end_density`/`end_column` E0425s in check10 are
//! `src/dimensions.rs`, not this file). Those five are
//! deleted -- every receiver there is `Arc<dyn
//! DensitySampler>`/`&Arc<dyn ..>` (router sampler,
//! aquifer `get`, root), whose trait-object method calls
//! need no trait in scope; the one remaining import, in
//! the beardifier test, stays because `Arc<Beardifier>`
//! is concrete and its `sample_value` does need it.
//! Router/spline audit, no behaviour change: the eight
//! router roots bind the registered `velors:density/*`
//! trees, `spline_json` has exactly 3 production callers
//! (offset/factor/jaggedness in `build_cave_samplers`)
//! + 4 in its regression test, `d_spline` has no caller
//! or definition left, and the three stale header claims
//! that it stayed (live48/audit notes above) now state
//! the `spline_json` truth. No offsets invented, no
//! tolerance weakened; biome climate remains BDS-gated
//! on `vanilla_noise::Climate` as above.
//!
//! BDS-diff notes (prepared, not run -- no BDS harvest in
//! this lane; nothing here is BDS- or phone-proven):
//! Goal: prove/disprove the 1.21.50 equivalence the local
//! tests cannot, namely (a) cave trees taken from a 26.x
//! datapack snapshot, (b) f32 graph evaluation vs the
//! deleted f64 composition (sign flips possible only
//! within the pinned `< 2e-4` band of zero), (c) router
//! climate vs `vanilla_noise::Climate` for biome choice,
//! (d) aquifer fluids (legacy-normalized noises,
//! `exclusion: 0`, surface level capped at 320 instead of
//! `i32::MAX`), (e) beardifier-shaped terrain at
//! structures, (f) the noodle y-band gate (-60..=320) and
//! preliminary-surface probe set. Harvest: BDS 1.21.50
//! worlds at fixed seeds (at minimum 42, 20261214 and a
//! negative 64-bit seed, matching the test seeds), same
//! seeds through velors; regions chosen to cover deep
//! ocean, jagged peaks, cheese/spaghetti/noodle caves
//! (including y near -60 and the noodle band edges),
//! underground water/lava aquifers, and a village or
//! other beardifier structure. Compare per block: BDS
//! saved block state + biome id (quart cells, surface
//! and cave) vs velors density sign / aquifer fluid /
//! `climate()` + depth. BDS blocks are post-surface-rule/
//! carver/feature, so classify before counting: a flip
//! counts against density only where the BDS block is
//! density-decided (stone/air/fluid underground, terrain
//! surface), never where a carver, feature, structure
//! piece or surface rule explains it; report flips by
//! y-band and by `|final_density|` band. Pass criteria:
//! zero unexplained flips with `|density| >= 2e-4`, zero
//! biome-id flips for the climate switch (step 2 of the
//! plan above), aquifer fluid mismatches only where the
//! density band explains them; any other flip is a bug
//! to root-cause (tree value, seeding stream, cache/
//! context, or evaluation order), not to average away.
//! Only after that harvest and EXBY's phone test may
//! router climate / this graph be claimed vanilla.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! climate flat-cache harmonization. The five climate
//! roots (temperature/vegetation/continents/erosion/
//! ridges) were the only vanilla `flat_cache` positions
//! in this graph without a cache node -- offset/factor/
//! jaggedness already carried one -- so in a cached
//! context every consuming spline (offset, factor,
//! jaggedness, via ridges_folded) re-evaluated the same
//! shifted climate noises at the same position. They now
//! carry Horizon's `cache` node, shared between the
//! router fields and the spline-coordinate references to
//! the same roots. Stated plainly: Horizon's cache keys
//! the full position/volume, not (x, z) alone as
//! vanilla's flat cache does, so this is the harmonized
//! position, not a verbatim flat cache -- scalar probes
//! at a new y still miss and recompute exactly. Values
//! are unchanged by construction and pinned exact
//! (shared-context vs fresh-context climate/column/
//! preliminary/final/chunk-grid, and router climate vs
//! the live `vanilla_noise::Climate` within the existing
//! tolerance) by
//! `bh_density_climate_roots_carry_flat_cache_positions`.
//! Biome selection still does not use router climate
//! (BDS gate above); no vanilla claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! shared-subtree cache harmonization, values unchanged.
//! Four named roots were still re-evaluated at every
//! reference in one cached context: the spaghetti-2d
//! thickness modulator (referenced by both the ridge and
//! band terms), pillars (the range-choice input and its
//! out-of-range branch, so the pillar noises ran twice
//! wherever the branch was taken), `ridges_folded`
//! (a spline coordinate of all three terrain-shaper
//! splines, plus the column root), and `jagged_term`
//! (the 16-octave y-invariant jagged noise, sampled by
//! both `sloped_cheese` and the column root). They now
//! carry Horizon's `cache` node like the climate/
//! spline/noodle roots already did; Horizon's cache keys
//! the full position/volume, so this shares exact
//! positions only and changes no value. The engine point
//! paths also stop defeating those nodes:
//! `sample_root`, `temperature`, `vegetation` and
//! `depth` sampled in a default (uncached) context, so
//! every cache node in the graph passed through and
//! shared subtrees re-evaluated per reference; they now
//! use a fresh cached context per call, as `climate`,
//! `final_density` and the preliminary scan already did
//! (fresh per call, so no cache cell crosses graphs or
//! chunks). Pinned exact, shared-context sampler vs
//! engine point forms interleaved across positions,
//! heights and a volume scan, by
//! `bh_density_shared_subtree_caches_and_point_contexts_exact`.
//! Biome selection still does not use router climate
//! and `BUILDER_OFFSET` is still unverified (above); no
//! vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! inline-duplicate cache harmonization, values
//! unchanged. Three duplicated subtrees were still
//! evaluated once per inline copy in one cached context:
//! (1) every `d_climate` tree inlined its own
//! `shift_a`/`shift_b` offset-noise nodes, so sampling
//! the five climate roots at one position (the
//! `climate_ctx` path) evaluated the offset noise ten
//! times; the shifts are now the named cached roots
//! `velors:density/shift_a` / `velors:density/shift_b`
//! (the exact former inline trees under Horizon's
//! `cache` node) and `d_climate` references them, so one
//! cached context evaluates each shift once per
//! position. (2) `caves/entrances` inlined the
//! `spaghetti_3d_rarity` noise as both interval-select
//! inputs (the `_1` and `_2` branches); it is now the
//! named cached root
//! `velors:density/spaghetti_3d_rarity`, referenced by
//! both. (3) `spaghetti_2d` and `cheese_base` were the
//! last cave subtrees inside the interpolated core
//! without a cache node (entrances/roughness/thickness
//! modulator/pillars/noodle components already carried
//! one), so shared cell corners in a volume sample and
//! repeated references in one context re-evaluated
//! them; both now carry `cache` like their siblings.
//! No tree value, scale or threshold changed -- only
//! node sharing -- pinned exact, shared-context sampler
//! vs fresh-context engine forms and a second same-seed
//! engine interleaved across positions, heights and a
//! volume scan, by
//! `bh_density_inline_duplicate_caches_exact`. Biome
//! selection still does not use router climate and
//! `BUILDER_OFFSET` is still unverified (above); no
//! vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! y-gate inline-duplicate cache harmonization, values
//! unchanged. The last two duplicated pure-gradient
//! subtrees were still inlined once per consumer: the
//! noodle y-band gate (`min` of the -61..-60 and
//! 320..321 gradients) was cloned into all eight gated
//! components (four interpolated in `noodle`, four in
//! `noodle_direct`), and the ore-vein gradient-identity
//! y input was rebuilt inside each of the three banded
//! vein trees. Both are now the named cached roots
//! `velors:density/noodle_y` / `velors:density/vein_y`
//! (the exact former inline trees under Horizon's
//! `cache` node) and every consumer references them, so
//! one cached context evaluates each gate once per
//! position instead of once per component. No tree
//! value, band edge or threshold changed -- only node
//! sharing -- pinned exact across both band edges,
//! shared-context sampler vs fresh-context engine forms
//! and a second same-seed engine interleaved with a
//! volume scan, by `bh_density_y_gate_inline_caches_exact`.
//! The vein roots stay dark (no consumer yet, above),
//! biome selection still does not use router climate
//! and `BUILDER_OFFSET` is still unverified; no
//! vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! pure-root cache harmonization, values unchanged. Four
//! named roots were still uncached although each is both
//! a subtree of another root and sampled standalone in
//! the same graph: `base_3d_noise` (inside the cached
//! `sloped_cheese`, plus [`DensityEngine::base_3d_noise`]),
//! `core` (interpolated in `final_density`, direct in
//! `final_density_direct`, plus
//! [`DensityEngine::core_density`]), `noodle` (inside
//! `final_density`, plus [`DensitySampler::noodle`]) and
//! `initial_density` (inside the router
//! `chunk_surface_level` root, plus
//! [`DensityEngine::initial_density_without_jaggedness`]).
//! They now carry Horizon's `cache` node like the other
//! multi-reference roots, so one cached context evaluates
//! each once per position/volume instead of once per
//! consumer; all four are pure (no beardifier node --
//! that sits outside `core`/`noodle` in the final roots),
//! so no binding can leak through their cache cells, and
//! the context is still reset on rebind as before.
//! Deliberately not cached: `final_density` /
//! `final_density_direct` (they contain the beardifier
//! world field, whose value is binding-dependent) and
//! the single-consumer `noodle_direct` / vein roots
//! (dark, above; vein roots since cached below),
//! where a cache cell would share nothing. No tree
//! value, scale or threshold changed --
//! only node sharing -- pinned exact, shared-context
//! sampler (volume scan and beardifier bound/cleared)
//! vs fresh-context engine forms and a second same-seed
//! engine, by `bh_density_pure_root_caches_exact`.
//! Biome selection still does not use router climate
//! and `BUILDER_OFFSET` is still unverified; no
//! vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! vein-root cache harmonization, values unchanged. The
//! pure-root pass above left the three ore-vein roots
//! uncached as single-consumer; that no longer matches
//! their seam: [`DensityEngine::vein_samplers`] hands
//! toggle/ridged/gap to the material-rule lane, whose
//! consumer probes the same position repeatedly in one
//! context (toggle for sign and richness, ridged/gap
//! gates), and the engine point forms sample them
//! standalone. They now carry Horizon's `cache` node
//! like the other pure roots, so one cached context
//! evaluates each once per position/volume instead of
//! once per probe; all three are pure (no beardifier
//! node), so no binding can leak through their cells.
//! Still deliberately not cached: the beardifier-
//! carrying final roots, and `noodle_direct` (one
//! reference inside `final_density_direct`, no
//! standalone sampler, so a cell would share nothing).
//! No tree value, band edge or threshold changed --
//! only node sharing -- pinned exact, shared-context
//! vein samplers interleaved across both band edges
//! vs fresh-context engine forms and a second
//! same-seed engine, by
//! `bh_density_vein_root_caches_exact`. The vein roots
//! stay dark (no consumer yet, above), biome selection
//! still does not use router climate and
//! `BUILDER_OFFSET` is still unverified; no vanilla,
//! BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! aquifer-root cache harmonization, values unchanged.
//! The four Horizon-compiled aquifer noise roots
//! (barrier / fluid_level_floodedness /
//! fluid_level_spread / lava) were the last pure roots
//! in this file without Horizon's `cache` node, although
//! Horizon's aquifer samples them through
//! `AquiferCache`'s shared cached context (reset on
//! every chunk/graph switch, so no cell crosses chunks
//! or graphs). They now carry `cache` like every other
//! pure root above, so one cached context evaluates
//! each once per position instead of once per probe;
//! all four are pure noises (no beardifier node), so no
//! binding can leak through their cells. Deliberately
//! not cached: `exclusion` (the constant 0) and the
//! `surface_level` adapter (a foreign-graph root that
//! must never sample through the aquifer context; its
//! volume form already shares one fresh context of its
//! own). No noise parameter, scale or threshold changed
//! -- only node sharing -- pinned exact, shared-context
//! repeated probes vs fresh-context and second-engine
//! values plus unchanged `aquifer_substance`, by
//! `bh_density_aquifer_root_caches_exact`. Biome
//! selection still does not use router climate and
//! `BUILDER_OFFSET` is still unverified; no vanilla,
//! BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! slide-gradient inline-duplicate cache harmonization,
//! values unchanged. `d_slide` inlined its two pure
//! y-gradient alphas (bottom -64..-40, top 240..256)
//! into both consumers -- the slid `core` inside
//! `final_density` and `initial_density` inside the
//! router `chunk_surface_level` root -- so a sampler
//! context probing preliminary level and final density
//! over one column (the production height scan) built
//! and evaluated each gradient twice. Both alphas are
//! now the named cached roots
//! `velors:density/slide_bottom` /
//! `velors:density/slide_top` (the exact former inline
//! trees under Horizon's `cache` node) and `d_slide`
//! references them, so one cached context evaluates
//! each once per position. No slide endpoint, band
//! edge or threshold changed -- only node sharing --
//! pinned exact across both slide bands, shared-context
//! sampler (preliminary + volume scan + final) vs
//! fresh-context engine forms and a second same-seed
//! engine, with the graph slide endpoints exact, by
//! `bh_density_slide_gradient_inline_caches_exact`.
//! Biome selection still does not use router climate
//! and `BUILDER_OFFSET` is still unverified; no
//! vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! noodle gated-component inline-duplicate cache
//! harmonization, values unchanged. The four y-gated
//! noodle component trees (gate/thickness/ridge_a/
//! ridge_b, each a range-choice over the cached
//! `noodle_y` root around its cached component root)
//! were built inline twice: once under `interpolated`
//! in `noodle`, once bare in `noodle_direct`, so a
//! context probing final density and the direct form
//! over one column evaluated each gated tree twice.
//! They are now the named cached roots
//! `velors:density/noodle_{gate,thickness,ridge_a,
//! ridge_b}_gated` (the exact former inline trees under
//! Horizon's `cache` node) and both recombinations
//! reference them, the interpolated form still
//! interpolating the same gated tree at cell corners.
//! All four are pure (no beardifier node), so no
//! binding can leak through their cells. Still
//! deliberately not cached: `noodle_direct` itself
//! (one reference inside `final_density_direct`, no
//! standalone sampler) and the beardifier-carrying
//! final roots. No band edge, outside value or
//! threshold changed -- only node sharing -- pinned
//! exact across both y-band edges, shared-context
//! sampler (noodle + final) vs fresh-context engine
//! forms and a second same-seed engine, by
//! `bh_density_noodle_gated_inline_caches_exact`.
//! Cache-node decode of the new roots is unproven
//! until the integrator's cargo check (no cargo by
//! lane rule). Biome selection still does not use
//! router climate and `BUILDER_OFFSET` is still
//! unverified; no vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! final-head pure-subtree cache harmonization, values
//! unchanged. The two final roots were the last
//! uncached compositions in this graph because each
//! carries the beardifier node, whose binding must
//! never leak through a cache cell -- but everything
//! under their `add` is pure: `min(squeeze(0.64 *
//! core), noodle)` in the interpolated form and the
//! same head over bare core/`noodle_direct` in the
//! direct form. Those exact former inline heads are
//! now the named cached roots
//! `velors:density/final_head` /
//! `velors:density/final_head_direct` (under Horizon's
//! `cache` node) and each final root is just
//! `add(beardifier, final_head[_direct])`, so the
//! beardifier add stays outside and uncached while a
//! shared context probing surface height (volume) and
//! final density (scalar) over one column reuses the
//! pure head instead of re-evaluating it. Rebinding
//! still rebuilds the sampler context, so no cached
//! head value can carry a stale beardifier. No factor,
//! threshold or band edge changed -- only node sharing
//! -- pinned exact across the slide/noodle bands,
//! shared-context sampler (surface-height volume +
//! final) vs fresh-context engine forms and a second
//! same-seed engine, with a bound beardifier still
//! moving final density by exactly its own value and
//! unbinding restoring the plain value, by
//! `bh_density_final_head_caches_exact`. Cache-node
//! decode of the new roots is unproven until the
//! integrator's cargo check (no cargo by lane rule).
//! Biome selection still does not use router climate
//! and `BUILDER_OFFSET` is still unverified; no
//! vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! core-subtree + noodle_direct cache harmonization,
//! values unchanged. The last inline pure compositions
//! in this graph were inside `core`: the underground
//! cheese term, the carved min over
//! cheese/entrances/spaghetti_2d+roughness, and the
//! pillars range-choice gate, each built inline once
//! under the cached `core` root -- so a context that
//! reaches `core` through a different form (interpolated
//! corners in `final_head`, bare in
//! `final_head_direct`, standalone `core_density`)
//! re-evaluated all three even at a position already
//! probed. They are now the named cached roots
//! `velors:density/cheese` / `velors:density/carved` /
//! `velors:density/pillars_gated` (the exact former
//! inline trees under Horizon's `cache` node) and
//! `core` references them. `noodle_direct`, the last
//! uncached pure root (single reference inside the
//! cached `final_head_direct`), now also carries
//! `cache` like its interpolated sibling `noodle`, so
//! the direct recombination shares one cell per
//! position/volume instead of re-evaluating under a
//! head cache miss; stated plainly, that one is
//! consistency, not a claimed big saving. All four are
//! pure (no beardifier node -- that sits outside
//! `core`/`noodle_direct` in the final roots), so no
//! binding can leak through their cells. Still
//! deliberately not cached: only the beardifier-
//! carrying final roots in this graph (and the aquifer
//! constant/surface adapter, above). No tree value,
//! threshold or band edge changed -- only node sharing
//! -- pinned exact across the slide/noodle bands,
//! shared-context sampler (surface-height volume +
//! noodle + final) and standalone core vs
//! fresh-context engine forms and a second same-seed
//! engine, by `bh_density_core_subtree_caches_exact`.
//! Cache-node decode of the new roots is unproven
//! until the integrator's cargo check (no cargo by
//! lane rule). Biome selection still does not use
//! router climate and `BUILDER_OFFSET` is still
//! unverified; no vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! core-choice cache harmonization, values unchanged.
//! Audit of what remains uncached in this graph: every
//! named root now carries Horizon's `cache` node except
//! the two beardifier-carrying final roots, and in the
//! aquifer graph the constant `exclusion` and the
//! surface adapter (a bound sampler, sampled in a fresh
//! context, never the aquifer graph's -- both must stay
//! outside any cache cell). No identical inline tree is
//! duplicated across roots any more; the remaining
//! inline terms (entrances/spaghetti_2d/pillars/
//! cheese_base branches, the noodle recombination and
//! final squeeze heads, the vein banded trees, the
//! spline trees inside offset/factor/jaggedness) are
//! single-reference compositions under an already
//! cached root. The largest of them was `core`'s unslid
//! range-choice -- `sloped_cheese` in
//! [-1000000, 1.5625) selecting
//! `min(sloped_cheese, 5 * entrances)`, else
//! `max(carved, pillars_gated)` -- built inline once
//! under the cached `core` root, so a context reaching
//! `core` through a different form (interpolated
//! corners in `final_head`, bare in
//! `final_head_direct`, standalone `core_density`, the
//! chunk volume grid) re-evaluated the whole choice on
//! a `core` cache miss even at a position already
//! probed. It is now the named cached root
//! `velors:density/core_choice` (the exact former
//! inline tree under Horizon's `cache` node) and `core`
//! is just the slide over a reference to it; stated
//! plainly, its inputs were already cached roots, so
//! this is consistency of the same kind as
//! `noodle_direct` above, not a claimed big saving. It
//! is pure (no beardifier node -- that stays outside
//! `core` in the final roots' `add`, and rebinding
//! still rebuilds the sampler context), so no binding
//! can leak through its cells. No threshold, factor or
//! band edge changed -- only node sharing -- pinned
//! exact across the slide/noodle bands, shared-context
//! sampler (surface-height volume + noodle + final,
//! beardifier bound and after unbinding) and
//! standalone core vs fresh-context engine forms and a
//! second same-seed engine, by
//! `bh_density_core_choice_cache_exact`. Cache-node
//! decode of the new root is unproven until the
//! integrator's cargo check (no cargo by lane rule).
//! Biome selection still does not use router climate
//! and `BUILDER_OFFSET` is still unverified; no
//! vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! entrances rarity-interval cache harmonization, values
//! unchanged. Cache-id/binding audit first: no in-file
//! context crosses graphs or bindings -- engine/sampler/
//! chunk contexts sample only this graph (rebind and
//! `clear` rebuild the sampler context, chunk grids use
//! a fresh one), `AquiferCache` resets its context on
//! every (graph id, chunk) switch and its surface
//! adapter ignores the aquifer context for a fresh
//! overworld one, and the beardifier `add` stays
//! outside every cache cell in the two uncached final
//! roots. The two deliberate escape hatches remain
//! documented same-graph-context contracts, not
//! enforced ones: [`DensityEngine::router`] and
//! [`DensityEngine::vein_samplers`] hand out compiled
//! samplers whose caller must not reuse a context
//! across graphs or bindings. Remaining inline
//! duplication: the two rarity interval selects inside
//! `entrances` -- `abs(interval(spaghetti_3d_rarity,
//! [-0.5, 0.0, 0.5], scale/multiplier branches))` over
//! `spaghetti_3d_1` and over `spaghetti_3d_2`, the same
//! thresholds and scale/multiplier pairs differing only
//! in the noise -- were built inline once each under
//! the cached `entrances` root, so a context reaching
//! `entrances` through a different form (interpolated
//! corners in `final_head`, bare in
//! `final_head_direct`, standalone `cave_entrances`)
//! re-evaluated both interval trees on an `entrances`
//! cache miss even at a position already probed. They
//! are now the named cached roots
//! `velors:density/entrances_spaghetti_3d_1` /
//! `velors:density/entrances_spaghetti_3d_2` (the exact
//! former inline `abs(interval(..))` trees under
//! Horizon's `cache` node) and `entrances` takes the
//! `max` of references to them; stated plainly, their
//! rarity input was already a cached root, so this is
//! consistency of the same kind as `core_choice` above,
//! not a claimed big saving. Both are pure (no
//! beardifier node -- that sits outside `core` in the
//! final roots, and rebinding still rebuilds the
//! sampler context), so no binding can leak through
//! their cells. No threshold, scale, multiplier or
//! band edge changed -- only node sharing -- pinned
//! exact across the entrance-gradient and slide/noodle
//! bands, shared-context sampler (surface-height volume
//! + noodle + final, beardifier bound and after
//! unbinding) and standalone entrances/core vs
//! fresh-context engine forms and a second same-seed
//! engine, by `bh_density_entrances_interval_caches_exact`.
//! Cache-node decode of the new roots is unproven until
//! the integrator's cargo check (no cargo by lane
//! rule). Biome selection still does not use router
//! climate and `BUILDER_OFFSET` is still unverified; no
//! vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! spaghetti_2d ridge/band subtree cache harmonization,
//! values unchanged. The two `max` branches inside
//! `spaghetti_2d` -- the ridge term
//! (`|interval(spaghetti_2d_modulator, [-0.75, -0.5,
//! 0.5, 0.75], scale/multiplier branches)|` plus
//! `thickness_modulator * 0.083`) and the band term
//! (`cube(|elevation * 8 + y-gradient(-64..320,
//! 8..-40)| + thickness_modulator)`) -- were built
//! inline once each under the cached `spaghetti_2d`
//! root, so a context reaching `spaghetti_2d` through
//! a different form (interpolated corners in
//! `final_head`, bare in `final_head_direct`,
//! standalone `spaghetti_2d`) re-evaluated both branch
//! trees on a `spaghetti_2d` cache miss even at a
//! position already probed. They are now the named
//! cached roots `velors:density/spaghetti_2d_ridge` /
//! `velors:density/spaghetti_2d_band` (the exact former
//! inline trees under Horizon's `cache` node) and
//! `spaghetti_2d` is the clamp of the `max` of
//! references to them; stated plainly, their thickness
//! input was already a cached root, so this is
//! consistency of the same kind as the entrances
//! intervals above, not a claimed big saving. Both
//! are pure (no beardifier node -- that sits outside
//! `core` in the final roots, and rebinding still
//! rebuilds the sampler context), so no binding can
//! leak through their cells. No threshold, scale,
//! multiplier, gradient endpoint or clamp bound
//! changed -- only node sharing -- pinned exact across
//! the band-gradient and slide/noodle bands,
//! shared-context sampler (surface-height volume +
//! noodle + final, beardifier bound and after
//! unbinding) and standalone spaghetti_2d/core vs
//! fresh-context engine forms and a second same-seed
//! engine, by `bh_density_spaghetti_2d_subtree_caches_exact`.
//! Cache-node decode of the new roots is unproven until
//! the integrator's cargo check (no cargo by lane
//! rule). Biome selection still does not use router
//! climate and `BUILDER_OFFSET` is still unverified; no
//! vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! entrances branch subtree cache harmonization, values
//! unchanged. The two `min` branches inside `entrances`
//! -- the entrance-gradient term (`cave_entrance` noise
//! plus the -10..30 y-gradient, + 0.37) and the
//! spaghetti term (roughness plus the clamped
//! `max(entrances_spaghetti_3d_1,
//! entrances_spaghetti_3d_2)` plus the
//! `spaghetti_3d_thickness` term) -- were built inline
//! once each under the cached `entrances` root, so a
//! context reaching `entrances` through a different
//! form (interpolated corners in `final_head`, bare in
//! `final_head_direct`, standalone `cave_entrances`)
//! re-evaluated both branch trees on an `entrances`
//! cache miss even at a position already probed. They
//! are now the named cached roots
//! `velors:density/entrances_gradient` /
//! `velors:density/entrances_spaghetti` (the exact
//! former inline trees under Horizon's `cache` node)
//! and `entrances` is the `min` of references to them;
//! stated plainly, their rarity/roughness inputs were
//! already cached roots, so this is consistency of the
//! same kind as the spaghetti_2d branches above, not a
//! claimed big saving. Both are pure (no beardifier
//! node -- that sits outside `core` in the final
//! roots, and rebinding still rebuilds the sampler
//! context), so no binding can leak through their
//! cells. No noise scale, gradient endpoint, constant
//! or clamp bound changed -- only node sharing --
//! pinned exact across the entrance-gradient and
//! slide/noodle bands, shared-context sampler
//! (surface-height volume + noodle + final, beardifier
//! bound and after unbinding) and standalone
//! entrances/core vs fresh-context engine forms and a
//! second same-seed engine, by
//! `bh_density_entrances_branch_caches_exact`.
//! Cache-node decode of the new roots is unproven
//! until the integrator's cargo check (no cargo by
//! lane rule). Biome selection still does not use
//! router climate and `BUILDER_OFFSET` is still
//! unverified; no vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! pillars + cheese_base branch subtree cache
//! harmonization, values unchanged. The two `mul`
//! factors inside `pillars` -- the pillar/rareness term
//! (`pillar * 2 - pillar_rareness - 1`) and the cubed
//! thickness term (`(pillar_thickness * 0.55 + 0.55)^3`)
//! -- and the two `add` terms inside `cheese_base` --
//! the layer term (`4 * cave_layer^2`) and the clamped
//! cheese term (`clamp(cave_cheese + 0.27, -1, 1)`) --
//! were built inline once each under their cached
//! roots, so a context reaching `pillars`/`cheese_base`
//! through a different form (interpolated corners in
//! `final_head`, bare in `final_head_direct`, standalone
//! `cave_pillars`/`cheese_base`) re-evaluated all four
//! branch trees on a root cache miss even at a position
//! already probed. They are now the named cached roots
//! `velors:density/pillars_factor` /
//! `pillars_thickness_factor` / `cheese_base_layer` /
//! `cheese_base_cheese` (the exact former inline trees
//! under Horizon's `cache` node) and `pillars` is the
//! `mul` of references to its pair, `cheese_base` the
//! `add` of references to its pair; stated plainly,
//! these are consistency of the same kind as the
//! entrances branches above, not a claimed big saving.
//! All four are pure (no beardifier node -- that sits
//! outside `core` in the final roots, and rebinding
//! still rebuilds the sampler context), so no binding
//! can leak through their cells. No noise scale,
//! constant or clamp bound changed -- only node
//! sharing -- pinned exact across the slide/noodle
//! bands, shared-context sampler (surface-height volume
//! + noodle + final, beardifier bound and after
//! unbinding) and standalone pillars/cheese_base/core
//! vs fresh-context engine forms and a second same-seed
//! engine, by
//! `bh_density_pillars_cheese_base_branch_caches_exact`.
//! Cache-node decode of the new roots is unproven until
//! the integrator's cargo check (no cargo by lane
//! rule). Biome selection still does not use router
//! climate and `BUILDER_OFFSET` is still unverified;
//! no vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! roughness + cheese/carved branch subtree cache
//! harmonization, values unchanged. The two `mul`
//! factors inside `spaghetti_roughness_function` --
//! the modulator term (`modulator * -0.05 - 0.05`) and
//! the roughness term (`|roughness| - 0.4`) -- the
//! clamped sloped term inside `cheese`
//! (`clamp(1.5 - 0.64 * sloped_cheese, 0, 0.5)`) and
//! the two `min` branches inside `carved`
//! (`min(cheese, entrances)` and `spaghetti_2d +
//! spaghetti_roughness_function`) were built inline
//! once each under their cached roots, so a context
//! reaching them through a different form
//! (interpolated corners in `final_head`, bare in
//! `final_head_direct`, standalone
//! `spaghetti_roughness`/`core_density`) re-evaluated
//! all five branch trees on a root cache miss even at
//! a position already probed. They are now the named
//! cached roots `velors:density/roughness_modulator_factor`
//! / `roughness_abs_factor` / `cheese_sloped_term` /
//! `carved_cheese_entrances` / `carved_spaghetti`
//! (the exact former inline trees under Horizon's
//! `cache` node) and each parent is the `mul`/`add`/
//! `min` of references to its pair; stated plainly,
//! these are consistency of the same kind as the
//! pillars/cheese_base branches above, not a claimed
//! big saving. All five are pure (no beardifier node
//! -- that sits outside `core` in the final roots, and
//! rebinding still rebuilds the sampler context), so
//! no binding can leak through their cells. No noise
//! scale, constant or clamp bound changed -- only
//! node sharing -- pinned exact across the slide/noodle
//! bands, shared-context sampler (surface-height volume
//! + noodle + final, beardifier bound and after
//! unbinding) and standalone roughness/core vs
//! fresh-context engine forms and a second same-seed
//! engine, by
//! `bh_density_roughness_cheese_carved_branch_caches_exact`.
//! Cache-node decode of the new roots is unproven until
//! the integrator's cargo check (no cargo by lane
//! rule). Biome selection still does not use router
//! climate and `BUILDER_OFFSET` is still unverified;
//! no vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-16, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! sloped/initial/core-choice branch subtree cache
//! harmonization, values unchanged. The quarter-negative
//! term inside `sloped_cheese` (`4 * quarter_negative(
//! (depth + jagged_term) * factor)`), the clamped term
//! inside `initial_density` (`clamp(-0.703125 + 4 *
//! quarter_negative(depth * factor), -64, 64)`, under
//! its slide) and the two range-choice branches inside
//! `core_choice` (`min(sloped_cheese, 5 * entrances)`
//! and `max(carved, pillars_gated)`) were built inline
//! once each under their cached roots, so a context
//! reaching them through a different form (interpolated
//! corners in `final_head`, bare in
//! `final_head_direct`, standalone
//! `sloped_cheese`/`initial_density_without_jaggedness`/
//! `core_density`, the preliminary surface scan)
//! re-evaluated all four branch trees on a root cache
//! miss even at a position already probed. They are now
//! the named cached roots
//! `velors:density/sloped_cheese_term` /
//! `initial_density_term` / `core_choice_surface` /
//! `core_choice_underground` (the exact former inline
//! trees under Horizon's `cache` node) and each parent
//! is the `add`/slide/range-choice of references to
//! them; stated plainly, these are consistency of the
//! same kind as the roughness/cheese/carved branches
//! above, not a claimed big saving. All four are pure
//! (no beardifier node -- that sits outside `core` in
//! the final roots, and rebinding still rebuilds the
//! sampler context), so no binding can leak through
//! their cells. No constant, factor, clamp bound or
//! band edge changed -- only node sharing -- pinned
//! exact across the slide/noodle bands, shared-context
//! sampler (surface-height volume + preliminary + noodle
//! + final, beardifier bound and after unbinding) and
//! standalone sloped/initial/core vs fresh-context
//! engine forms and a second same-seed engine, by
//! `bh_density_sloped_initial_core_choice_branch_caches_exact`.
//! Cache-node decode of the new roots is unproven until
//! the integrator's cargo check (no cargo by lane
//! rule). Biome selection still does not use router
//! climate and `BUILDER_OFFSET` is still unverified;
//! no vanilla, BDS or phone claim.
//!
//! BH integrator lane (2026-12-16, this file only, no
//! cargo by lane rule -- candidate, not live/phone-
//! verified): router/material_stage production-caller
//! audit. Verified live in source: router
//! `final_density` via `worldgen::Gen::chunk_density`
//! -> [`DensityEngine::chunk_with_beardifier`] and
//! `final_density_at` -> [`DensitySampler::final_density`];
//! router `chunk_surface_level` via
//! [`DensityEngine::preliminary_surface_level`] into
//! `live48::material_stage::PreliminaryLevelSampler`
//! inside the one production `stage::build_surface`
//! call in `Gen::generate` (plus the aquifer
//! `surface_level` root); column climate/spline roots
//! via `column_from_climate` (cave-biome offset).
//! Wiring taken: `climate_ctx` and
//! [`DensityEngine::depth`] now delegate to the
//! router's own `BedrockRouter::climate` /
//! `BedrockRouter::depth` accessors instead of
//! hand-assembling the same five roots /
//! `sample(RouterField::Depth, ..)` here -- same
//! roots, `[x, 0, z]` / `[column.x, y, column.z]`,
//! shared context and field order, so values are
//! unchanged by construction and the router is the
//! single sampling site its header names. Not taken:
//! biome selection still samples
//! `vanilla_noise::Climate` (BDS-gated, plan above --
//! not switched here), and the ore-vein splice
//! (`features::horizon_large_ore_vein_rules` over
//! [`DensityEngine::vein_samplers`] into the
//! material_stage walk rule) is a worldgen-lane
//! caller outside this file; vein roots stay dark
//! until it lands, no vein claim.
//!
//! BH density lane (2026-12-18, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! `Gen::climate_at` duplicate audit. In-file duplicate
//! deleted: the single-axis `DensityEngine::temperature`/
//! `vegetation` accessors (no production caller; test-only)
//! restated axes 0/1 of [`DensityEngine::climate`], so
//! `climate()`/`climate_ctx` is now the one five-axis
//! entry in this file and `column()` shares it; test pins
//! read `climate()[0]`/`[1]` with the same roots, order and
//! tolerances, and the exact climate-vs-column pins stay.
//! Not deletable from this file, reported to the
//! integrator: (a) `climate_ctx` still hand-assembles the
//! five roots because the identical
//! `BedrockRouter::climate` accessor in shared
//! `live48/router.rs` is `#[cfg(all(test, feature =
//! "g5-tests"))]`-gated -- ungate it there and
//! `climate_ctx` becomes a one-line delegation (same
//! roots/context/order); (b) `column_from_climate` stays
//! until shared `worldgen::Gen::cave_biome_at` moves its
//! two `.column_from_climate(qx, qz, climate).offset`
//! calls to the already-pinned bit-identical
//! [`DensityEngine::offset_at`], then the shim and its
//! test use delete here; (c) biome selection still
//! samples `vanilla_noise::Climate` via
//! `Gen::climate_at` -- that flip stays BDS-diff-gated
//! (plan above), not taken, no vanilla/BDS/phone claim.
//!
//! BH density lane wd4 (2026-12-18, this file only, no
//! cargo by lane rule -- candidate, not live/phone-
//! verified): aquifer/global duplicate audit, values
//! unchanged. (1) The `DisabledAquifer` global-fluid
//! decision was spelled twice in `aquifer_substance`
//! (out-of-volume and Horizon-error fallback); both now
//! call the one `disabled_aquifer_result` owner (same
//! picker, sentinel states, density gate and
//! `should_schedule_fluid_update`), pinned by full
//! `AquiferResult` equality incl. zero/NaN density in
//! `bh_density_aquifer_chunk_cache_and_global_edges`.
//! (2) Deleted test-only
//! `preliminary_surface_level_column` (no caller outside
//! this file's test; it only restated
//! `preliminary_surface_level(column.x, column.z)`, which
//! the manual-scan pin now asserts directly) and the
//! single-caller `clone_aquifer_samplers` wrapper (the
//! aquifer constructor clones the field inline). Biome
//! selection still does not use router climate and
//! `BUILDER_OFFSET` is still unverified; no vanilla,
//! BDS or phone claim.
//!
//! BH density lane wd5 (2026-12-18, this file only, no
//! cargo by lane rule -- candidate, not live/phone-
//! verified): the `column_from_climate` compat shim is
//! deleted, closing item (b) of the 2026-12-18 audit
//! above. Its only production caller
//! (`worldgen::Gen::cave_biome_at`) now reads
//! [`DensityEngine::offset_at`] directly, so the shim
//! had no caller outside this file's test and only
//! restated `column(x, z)` while silently ignoring the
//! climate sample it accepted -- a misleading entry
//! point a future caller could pass a foreign-seed
//! climate to and still get this engine's column.
//! `column()`/`climate()`/`offset_at()` are the column
//! entries now; `offset_at == column().offset` stays
//! pinned bit-exact, widened to a second seed and
//! negative/quart columns in
//! `bh_density_wd5_offset_at_is_column_offset_exact`.
//! Biome selection still does not use router climate
//! (BDS gate above) and `BUILDER_OFFSET` is still
//! unverified; no vanilla, BDS or phone claim.
//!
//! BH density lane acc (2026-12-18, this file only, no
//! cargo by lane rule -- candidate, not live/phone-
//! verified): per-block hot-path acceleration, values
//! unchanged. (1) `aquifer_substance` hashed its chunk
//! key twice per block (`contains_key` then `get_mut`)
//! and ran two `div_euclid(16)` divisions; the cached-
//! chunk hit path is now one `get_mut` (the second
//! lookup is miss-only, beside aquifer construction)
//! and the chunk coordinate is `>> 4`, arithmetic-shift
//! floor division, exact for negative coordinates too.
//! (2) `ChunkDensity::density` re-ran
//! `OVERWORLD.grid_index`'s checked i64/usize math per
//! block; it now indexes the column slice (this file's
//! one layout owner) directly, keeping both panic
//! asserts. Pinned exact -- aquifer hit/miss/alternating
//! and negative-boundary queries vs fresh caches, and
//! `density` vs `grid_index` over the grid edges -- by
//! `bh_density_acc_hot_paths_exact`. Biome selection
//! still does not use router climate (BDS gate above)
//! and `BUILDER_OFFSET` is still unverified; no
//! vanilla, BDS or phone claim.

//! BH density lane flip-prep (2026-12-18, this file only, no
//! cargo by lane rule -- candidate, not live/phone-verified):
//! router-climate flip seam prepared, flip itself NOT taken
//! (no BDS harvest exists in this lane, no numbers invented).
//! Real hazard fixed: [`DensityEngine::climate`] samples the
//! exact block column it is given, while the live
//! `Gen::climate_at` path quart-snaps and caches, so a naive
//! flip to `climate(block_x, block_z)` would move the sample
//! position inside 15 of every 16 columns of a quart cell and
//! manufacture biome flips the BDS diff never measured.
//! [`DensityEngine::climate_quart_at_block`] is the one
//! flip-ready entry: it snaps x/y/z to the quart origin
//! (floor, negatives included) and samples the five climate
//! roots plus the `depth` root in one shared cached context
//! (one context, not `climate()` + `depth()`'s two, and no
//! ten-root `column()` built just to reach depth). The caller
//! still chooses the surface depth-0 query vs the cave depth
//! lane, exactly as today. [`ClimateFlipEvidence`] is the
//! mechanical gate for step 2 of the plan above: its default
//! (no harvest) and any surface-only, cave-only, empty or
//! flipping harvest are not ready, so zero flips can never
//! pass vacuously on zero compared cells; only real BDS
//! counts supplied by the integrator can make it ready, and
//! even then the switch itself is the biome/worldgen lane's,
//! after which EXBY's phone test decides. Biome selection
//! still does not use router climate and `BUILDER_OFFSET`
//! is still unverified; no vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-18, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! [`ChunkDensity::surface_heights`] is one
//! `chunks_exact(grid_height)` pass over the grid instead
//! of 256 [`ChunkDensity::surface_height`] calls, each of
//! which re-ran `column_slice`'s range assert, the
//! `grid_height` lookup and checked slice bounds. Values
//! are unchanged (same slices, same topmost-positive
//! scan, same `lx * 16 + lz` output transpose, derived
//! from the grid column by mask/shift); one grid-length
//! assert keeps the former panic on a malformed short
//! grid that `chunks_exact` alone would truncate
//! silently. Pinned exact against the per-column form
//! for all 256 columns plus an independently computed
//! expectation on a synthetic grid (distinct top per
//! column, all-negative / zero-only / NaN-above-top /
//! ceiling-top edge columns) by
//! `bh_density_surface_heights_single_pass_exact`. No
//! vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-18, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! aquifer-cache key hashing, values unchanged. The
//! per-block `aquifer_substance` hit path hashed its
//! `(graph_id, cx, cz)` key with the default SipHash;
//! the capped (64-entry) chunk map now uses a
//! deterministic Fx-style hasher (one rotate/xor/
//! multiply per integer field), so even crafted chunk
//! coordinates can force at most 64 comparisons per
//! lookup -- the unbounded `DensitySampler` column
//! cache keeps the default hasher. `touch` likewise
//! removes the one recency position instead of
//! `retain`-rescanning/shifting the whole deque on
//! every chunk switch. Pinned by
//! `bh_density_aquifer_cache_fast_key_hash_exact`
//! (distinct hashes over a 64x64 chunk grid, exact
//! values and recency order across alternating chunk
//! switches) plus the existing LRU/hot-path tests. No
//! vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-18, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! [`DensitySampler::column`] last-column memo, values
//! unchanged. The column cache is the unbounded map the
//! aquifer lane deliberately left on the default SipHash,
//! so every repeat query for the column a caller is
//! already working on paid a tuple hash + probe, and a
//! miss hashed twice (`get` then `insert`). The sampler
//! now memoizes the last returned [`Column`] (a `Copy`
//! value carrying its own `x`/`z`) and answers a repeat
//! of that column by coordinate compare alone; other
//! columns go through one `entry` hash whether hit or
//! miss. The map stays the owner for every non-last
//! column and keeps the default hasher; `clear` drops
//! the memo with the map, and a beardifier rebind cannot
//! stale it (none of the ten column roots contains the
//! beardifier node, as `column_ctx` states). Pinned
//! bit-exact against fresh-context `engine.column`
//! across repeats, alternation, rebind and `clear` by
//! `bh_density_sampler_column_last_memo_exact`. No
//! vanilla, BDS or phone claim.
//!
//! BH density lane (2026-12-18, this file only, no cargo
//! by lane rule -- candidate, not live/phone-verified):
//! `AquiferCache::touch` switch-path scan direction.
//! Recency updates only on a chunk switch, and the
//! common switch alternates between the two most
//! recently queried columns, so the touched key sits
//! near the back of `order`; the former front
//! `position` scan compared nearly every cached key
//! (63 of 64 at the cap) to find it. `touch` now
//! searches from the back (`rposition`: same index,
//! `order` has no duplicates; 2 comparisons for the
//! alternating-recent switch). The `contains_key`
//! guard stays: without it an uncached key -- every
//! switch into a not-yet-generated chunk -- would
//! scan the whole deque instead of missing on one
//! hash. Values and recency order are
//! unchanged, pinned exact (alternation among eight
//! cached columns, oldest-column switch, unknown-key
//! no-op, order == cached keys) by
//! `bh_density_aquifer_touch_back_scan_exact`. No
//! vanilla, BDS or phone claim.
use crate::live48::router::{BedrockRouter, Field as RouterField};
use crate::live48::settings::OVERWORLD;
use crate::terrain_splines::*;
#[cfg(all(test, feature = "core-tests"))]
use crate::vanilla_noise::{Splitter, Xoroshiro};

/// Horizon's beardifier sampler and its piece/junction inputs,
/// re-exported so the worldgen/structures lanes can build one
/// for [`DensityEngine::chunk_with_beardifier`] without naming
/// the vendored crate. `affected` must cover the pieces grown
/// by the beard radius (12), as in Horizon's
/// `Beardifier::forStructuresInChunk`.
pub use horizon_core::density::{
    Beardifier, JigsawJunction, RigidPiece, StructureBounds, TerrainAdjustment,
};
#[cfg(all(test, feature = "core-tests"))]
use crate::vanilla_noise::NormalNoise;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// Column geometry from Horizon's validated noise settings via
/// `live48::settings` (min_y -64, height 384, top block 319);
/// names kept for existing callers.
pub const MIN_Y: i32 = OVERWORLD.min_y();
pub const MAX_Y: i32 = OVERWORLD.max_y();
/// NoiseChunk interpolation cell size (blocks): 4 x 8 x 4.
pub const CELL_XZ: i32 = 4;
pub const CELL_Y: i32 = 8;

// ------------------------------------------------------------ helpers

// Reference formulas for the equivalence tests only; the live
// composition is the Horizon graph (see header). No production
// caller used the former `pub squeeze`/`pub slide`.
#[cfg(all(test, feature = "core-tests"))]
#[inline]
fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo { lo } else if v > hi { hi } else { v }
}

/// Vanilla `Mth.lerp(delta, start, end)`.
#[cfg(all(test, feature = "core-tests"))]
#[inline]
fn lerp(delta: f64, start: f64, end: f64) -> f64 {
    start + delta * (end - start)
}

#[cfg(all(test, feature = "core-tests"))]
#[inline]
fn half_negative(v: f64) -> f64 {
    if v < 0.0 { v / 2.0 } else { v }
}

/// Vanilla `squeeze`, reference formula for tests; the live
/// final-density head is the Horizon graph's `squeeze` node.
#[cfg(all(test, feature = "core-tests"))]
#[inline]
fn squeeze(v: f64) -> f64 {
    let c = clamp(v, -1.0, 1.0);
    c / 2.0 - c * c * c / 24.0
}

/// `y_clamped_gradient(from_y, to_y, from_value, to_value)` at `y`.
#[cfg(all(test, feature = "core-tests"))]
#[inline]
fn gradient_y(y: i32, from_y: i32, to_y: i32, from_value: f64, to_value: f64) -> f64 {
    let t = clamp(
        (y - from_y) as f64 / (to_y - from_y) as f64,
        0.0,
        1.0,
    );
    lerp(t, from_value, to_value)
}

/// Bottom/top density slides: toward 0.1171875 over y -64..-40,
/// toward -0.078125 over y 240..256. Reference formula for
/// tests; the live slides are `lerp`/`gradient` nodes in the
/// Horizon graph (see `d_slide`).
#[cfg(all(test, feature = "core-tests"))]
#[inline]
fn slide(y: i32, core: f64) -> f64 {
    lerp(
        gradient_y(y, -64, -40, 0.0, 1.0),
        0.1171875,
        lerp(gradient_y(y, 240, 256, 1.0, 0.0), -0.078125, core),
    )
}

/// `range_choice` membership: `min_inclusive <= v < max_exclusive`.
/// Test-only: the live range choices are graph nodes.
#[cfg(all(test, feature = "core-tests"))]
#[inline]
fn in_range(v: f64, min_inclusive: f64, max_exclusive: f64) -> bool {
    v >= min_inclusive && v < max_exclusive
}

// ------------------------------------------------- float32 splines
//
// Canonical evaluator lives in `terrain_splines` (BH-lane6 unified
// the density/worldgen copies). Test reference only: no caller
// outside this file (grep, 2026-12-16 lane), so no re-export.
#[cfg(all(test, feature = "core-tests"))]
use crate::terrain_splines::eval_spline_f32;

// ------------------------------------------- old blended noise
//
// No local instance: `base_3d_noise` is the named graph root
// `velors:density/base_3d_noise` (Horizon `old_blended_noise`
// node, overworld parameters xz 0.25 / y 0.125 / factors
// 80/160 / smear 8, seeded by Horizon from
// `fromHashOf("minecraft:terrain")`), and `sloped_cheese`
// references that same root. The separately-constructed
// `BlendedNoise` wrapper that duplicated those 40 octaves
// beside the graph was deleted in the 2026-12-16 audit
// (header); equivalence against the reconstructed local
// stacks is pinned by
// `bh_density_blended_noise_matches_local_stacks`, now
// sampling the production root through
// [`DensityEngine::base_3d_noise`].

// -------------------------------------------------------- column

/// Per-(x,z) flat-cached terrain-shaper values: the spline outputs
/// plus the jagged-noise term of `sloped_cheese`. Everything else in
/// the density stack varies with y or is a raw 3D noise.
#[derive(Clone, Copy, Debug)]
pub struct Column {
    pub x: i32,
    pub z: i32,
    /// Router `temperature` root at this column (y-invariant).
    /// Carried here so production column consumers read the
    /// router value from the same graph sample as the spline
    /// inputs, instead of a parallel `vanilla_noise::Climate`
    /// sample; biome selection itself still uses the latter
    /// (BDS-gated switch, see header).
    pub temperature: f64,
    /// Router `vegetation` root (the humidity axis); see
    /// `temperature` above.
    pub vegetation: f64,
    pub continents: f64,
    pub erosion: f64,
    pub ridges: f64,
    pub ridges_folded: f64,
    /// `-0.50375 + offset spline` (already includes the constant).
    /// Terrain-shaper offset only: not `minecraft:offset`
    /// (the climate shift noise) and not `biome_params`'
    /// unverified `BUILDER_OFFSET = 0.0` on its overworld
    /// multi-noise points (see header).
    pub offset: f64,
    pub factor: f64,
    pub jaggedness: f64,
    /// `jaggedness * half_negative(jagged(1500x, 0, 1500z))`.
    pub jagged_term: f64,
}

// ---------------------------------------------------- cave noises

/// Horizon-compiled overworld density roots (see header and
/// `build_cave_samplers`): each field is a vendored Horizon
/// sampler evaluating one vanilla density tree live, from the
/// cave subtrees up to the composed `final_density`.
struct CaveSamplers {
    /// live48 router over this graph: temperature/vegetation/
    /// continents/erosion/depth/ridges/chunk_surface_level/
    /// final_density compiled by Horizon's `NoiseRouter`.
    /// Those eight are read through `router.sampler(..)` only;
    /// no parallel cloned fields (wave5 duplicate deletion).
    router: BedrockRouter,
    spaghetti_roughness: Arc<dyn horizon_core::density::DensitySampler>,
    cave_entrances: Arc<dyn horizon_core::density::DensitySampler>,
    spaghetti_2d: Arc<dyn horizon_core::density::DensitySampler>,
    cave_pillars: Arc<dyn horizon_core::density::DensitySampler>,
    /// `4 * cave_layer^2 + clamp(cave_cheese + 0.27)`; the
    /// sloped-dependent third cheese term stays in
    /// `core_density`, since it is not a function of position
    /// alone.
    #[allow(dead_code)]
    cheese_base: Arc<dyn horizon_core::density::DensitySampler>,
    #[allow(dead_code)]
    noodle_gate: Arc<dyn horizon_core::density::DensitySampler>,
    #[allow(dead_code)]
    noodle_thickness: Arc<dyn horizon_core::density::DensitySampler>,
    #[allow(dead_code)]
    noodle_ridge_a: Arc<dyn horizon_core::density::DensitySampler>,
    #[allow(dead_code)]
    noodle_ridge_b: Arc<dyn horizon_core::density::DensitySampler>,
    /// `base_3d_noise`: the graph `old_blended_noise` root,
    /// shared with `sloped_cheese` by reference (one node).
    base_3d_noise: Arc<dyn horizon_core::density::DensitySampler>,
    /// `sloped_cheese`: quarter-negative depth/factor term plus
    /// the graph `old_blended_noise`.
    sloped_cheese: Arc<dyn horizon_core::density::DensitySampler>,
    /// Slid core inside `final_density` (range-choice over
    /// sloped cheese and the cave roots, then the slide).
    core: Arc<dyn horizon_core::density::DensitySampler>,
    /// `caves/noodle` with each component interpolated
    /// separately, then recombined, in the graph.
    noodle: Arc<dyn horizon_core::density::DensitySampler>,
    // `final_density` is the router field of the same name:
    // `add(beardifier, min(squeeze(0.64 * interpolated(core)),
    // noodle))`, beardifier bound per chunk/sampler context.
    /// `final_density` without any interpolation (diagnostic).
    final_density_direct: Arc<dyn horizon_core::density::DensitySampler>,
    /// Caves-off final root: slid `sloped_cheese` alone
    /// (no entrances cap, carved/pillars choice or noodle),
    /// squeeze/beardifier head as `final_density`. The
    /// `options.caves = false` terrain authority; deleting
    /// it would resurrect the local heightfield seed.
    final_density_caves_off: Arc<dyn horizon_core::density::DensitySampler>,
    /// Router slot `initial_density_without_jaggedness`
    /// (slide included), for the preliminary-surface scan.
    initial_density: Arc<dyn horizon_core::density::DensitySampler>,
    /// Per-column spline/jagged roots backing [`Column`]
    /// (continents/erosion/ridges are router fields), so
    /// column values cannot drift from the graph the terrain
    /// fill samples.
    ridges_folded: Arc<dyn horizon_core::density::DensitySampler>,
    /// 1.21 ore-vein router roots, dark (see header):
    /// compiled in this graph, consumed by nobody yet; the
    /// material-rule lane takes them via
    /// [`DensityEngine::vein_samplers`].
    vein_toggle: Arc<dyn horizon_core::density::DensitySampler>,
    vein_ridged: Arc<dyn horizon_core::density::DensitySampler>,
    vein_gap: Arc<dyn horizon_core::density::DensitySampler>,
    offset: Arc<dyn horizon_core::density::DensitySampler>,
    factor: Arc<dyn horizon_core::density::DensitySampler>,
    jaggedness: Arc<dyn horizon_core::density::DensitySampler>,
    jagged_term: Arc<dyn horizon_core::density::DensitySampler>,
}

/// Compiled 1.21 ore-vein roots handed to the material
/// rule (see [`DensityEngine::vein_samplers`]). Sample
/// them only in a context belonging to the engine graph
/// they came from, like every root in this file.
pub struct OreVeinSamplers {
    pub toggle: Arc<dyn horizon_core::density::DensitySampler>,
    pub ridged: Arc<dyn horizon_core::density::DensitySampler>,
    pub gap: Arc<dyn horizon_core::density::DensitySampler>,
}

/// Sampler context for the overworld graph with Horizon's
/// world fields bound (cached, so the graph's `cache` nodes
/// engage): the blending fields always come from
/// `horizon_world::worldgen::blending::bedrock_world_fields`
/// (the empty blender -- Bedrock storage holds no old chunks
/// to blend with; see that module), and the beardifier field
/// when `beardifier` is given (`None` leaves Horizon's 0.0
/// fallback for that field alone). Binding at context
/// creation is what keeps the graph's cached depth/core/head
/// cells honest: they contain the blend fields, and
/// `with_world_fields` clears caches whenever bindings are
/// attached, so no cell can leak across blenders.
fn beardifier_context(
    beardifier: Option<&Arc<Beardifier>>,
) -> horizon_core::density::SamplerContext {
    let fields = horizon_world::worldgen::blending::bedrock_world_fields();
    let fields = match beardifier {
        Some(beardifier) => {
            let sampler: Arc<dyn horizon_core::density::DensitySampler> =
                beardifier.clone();
            fields.with_field(
                horizon_core::density::WorldField::Beardifier,
                sampler,
            )
        }
        None => fields,
    };
    horizon_core::density::SamplerContext::cached().with_world_fields(fields)
}

/// Sample one Horizon-compiled density root, widened to f64.
/// A fresh cached context per sample: the graph's `cache`
/// nodes engage within this one evaluation (shared
/// subtrees -- climate/spline coordinates and their
/// shift pair, the spaghetti-2d thickness modulator,
/// pillars, the entrances rarity noise -- evaluate
/// once per position instead of once per reference), and
/// freshness means no cache cell can leak across graphs
/// or chunks (the aquifer context, whose cache ids belong
/// to another compiler, must never sample these roots).
fn sample_root(
    root: &Arc<dyn horizon_core::density::DensitySampler>,
    x: i32,
    y: i32,
    z: i32,
) -> f64 {
    sample_root_ctx(
        root,
        &mut horizon_core::density::SamplerContext::cached(),
        x,
        y,
        z,
    )
}

/// [`sample_root`] in a caller-owned context. The context must
/// belong to this graph alone (see [`DensitySampler`]).
fn sample_root_ctx(
    root: &Arc<dyn horizon_core::density::DensitySampler>,
    context: &mut horizon_core::density::SamplerContext,
    x: i32,
    y: i32,
    z: i32,
) -> f64 {
    f64::from(
        root.sample_value(context, [x, y, z])
            .expect("overworld density roots are infallible"),
    )
}

/// Direct Horizon call (tests): vanilla `NormalNoise` for registry noise
/// `minecraft:{name}` -- Horizon's parity construction seeded from
/// `fromHashOf("minecraft:{name}")`, exactly the stream the
/// `vanilla_noise::NormalNoise` wrapper consumed (bit-identical
/// samples, test-verified in
/// `bh_density_cave_roots_match_local_trees`).
#[cfg(all(test, feature = "core-tests"))]
fn horizon_normal_noise(
    splitter: &Splitter,
    name: &str,
    first_octave: i32,
    amps: &[f64],
) -> horizon_core::noise::NoiseStack {
    use horizon_core::random::PositionalRandom as _;
    horizon_core::noise::NormalNoise::create_parity(first_octave, amps)
        .and_then(|params| {
            params.create(&mut splitter.horizon().from_hash_of(&format!("minecraft:{name}")))
        })
        .expect("valid NormalNoise amplitudes")
}

/// Sample a direct Horizon noise stack, widened to f64 as the
/// wrapper's `get` did. Test-only since the jagged term moved
/// into the graph.
#[cfg(all(test, feature = "core-tests"))]
#[inline]
fn nz(noise: &horizon_core::noise::NoiseStack, x: f64, y: f64, z: f64) -> f64 {
    use horizon_core::noise::Noise as _;
    f64::from(noise.get3(x, y, z))
}

/// The wrapper form, kept for equivalence tests only.
#[cfg(all(test, feature = "core-tests"))]
fn normal_noise(splitter: &Splitter, name: &str, first_octave: i32, amps: &[f64]) -> NormalNoise {
    NormalNoise::new(
        &mut splitter.split_string(&format!("minecraft:{name}")),
        first_octave,
        amps,
    )
}

/// Legacy-normalized noise-registry JSON for one vanilla noise
/// (firstOctave/amplitudes), in Horizon's newer schema; shared
/// by the cave and aquifer registries below.
fn legacy_noise_json(base_octave: i32, modifiers: &str) -> String {
    format!(
        "{{\"base_octave\":{base_octave},\"octave_count\":{},\
         \"amplitude_modifiers\":{modifiers},\"normalize\":\"legacy\"}}",
        modifiers.matches(',').count() + 1
    )
}

// Density-function JSON encoders: boundary data only. Every
// tree built with these is decoded and evaluated by vendored
// Horizon code (`DensityRegistry` + `DensityCompiler`).
fn d_noise(name: &str, xz_scale: f64, y_scale: f64) -> String {
    format!(
        "{{\"type\":\"noise\",\"noise\":\"minecraft:{name}\",\
         \"xz_scale\":{xz_scale},\"y_scale\":{y_scale}}}"
    )
}
fn d_bin(op: &str, left: String, right: String) -> String {
    format!("{{\"type\":\"{op}\",\"left\":{left},\"right\":{right}}}")
}
fn d_unary(op: &str, input: String) -> String {
    format!("{{\"type\":\"{op}\",\"input\":{input}}}")
}
fn d_const(v: f64) -> String {
    format!("{v}")
}
fn d_add_const(input: String, v: f64) -> String {
    d_bin("add", input, d_const(v))
}
fn d_mul_const(input: String, v: f64) -> String {
    d_bin("mul", input, d_const(v))
}
fn d_clamp(input: String, min: f64, max: f64) -> String {
    format!(
        "{{\"type\":\"clamp\",\"input\":{input},\"min\":{min},\"max\":{max}}}"
    )
}
fn d_gradient_y(from: i32, to: i32, from_value: f64, to_value: f64) -> String {
    format!(
        "{{\"type\":\"gradient\",\"axis\":\"y\",\
         \"from_coordinate\":{from},\"to_coordinate\":{to},\
         \"from_value\":{from_value},\"to_value\":{to_value}}}"
    )
}
fn d_interval(input: String, thresholds: &[f64], branches: Vec<String>) -> String {
    let thresholds = thresholds
        .iter()
        .map(|t| format!("{t}"))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"type\":\"interval_select\",\"input\":{input},\
         \"thresholds\":[{thresholds}],\"functions\":[{}]}}",
        branches.join(",")
    )
}
fn d_ref(name: &str) -> String {
    format!("\"{name}\"")
}
fn d_cache(input: String) -> String {
    d_unary("cache", input)
}
fn d_lerp(alpha: String, first: String, second: String) -> String {
    format!(
        "{{\"type\":\"lerp\",\"alpha\":{alpha},\
         \"first\":{first},\"second\":{second}}}"
    )
}
fn d_range_choice(
    input: String,
    min_inclusive: f64,
    max_exclusive: f64,
    when_in_range: String,
    when_out_of_range: String,
) -> String {
    format!(
        "{{\"type\":\"range_choice\",\"input\":{input},\
         \"min_inclusive\":{min_inclusive},\
         \"max_exclusive\":{max_exclusive},\
         \"when_in_range\":{when_in_range},\
         \"when_out_of_range\":{when_out_of_range}}}"
    )
}
/// Vanilla `interpolated` over the 4x8x4 noise cell.
fn d_interpolated(input: String) -> String {
    format!(
        "{{\"type\":\"interpolated\",\"cell_size_xz\":{CELL_XZ},\
         \"cell_size_y\":{CELL_Y},\"input\":{input}}}"
    )
}
/// The bottom/top slide around `core`, as graph nodes (the
/// test-only reference `slide` spells the same composition).
/// The two gradient alphas are references to the named
/// cached roots `velors:density/slide_bottom` /
/// `velors:density/slide_top` (registered in
/// `build_cave_samplers`), not inline copies: both
/// consumers (slid `core`, `initial_density`) share the
/// one pair, so a cached context evaluates each gradient
/// once per position instead of once per slide.
fn d_slide(core: String) -> String {
    d_lerp(
        d_ref("velors:density/slide_bottom"),
        d_const(0.1171875),
        d_lerp(
            d_ref("velors:density/slide_top"),
            d_const(-0.078125),
            core,
        ),
    )
}
/// One shifted climate coordinate (`continents`/`erosion`/
/// `ridges` in the datapack): the named noise at xz 0.25 with
/// `shift_a`/`shift_b` offset, exactly the coordinates
/// the climate stack computes (same shifted coordinates).
/// The shifts are references to the named cached roots
/// `velors:density/shift_a` / `velors:density/shift_b`
/// (registered in `build_cave_samplers`), not inline
/// copies: all five climate trees share the one pair, so
/// a cached context evaluates the offset noise once per
/// shift per position instead of once per climate root.
fn d_climate(name: &str) -> String {
    format!(
        "{{\"type\":\"noise\",\"noise\":\"minecraft:{name}\",\
         \"xz_scale\":0.25,\"y_scale\":0,\
         \"shift_x\":\"velors:density/shift_a\",\
         \"shift_z\":\"velors:density/shift_b\"}}"
    )
}
/// Compile the vanilla overworld density trees through direct
/// `horizon_world`/`horizon_core` calls, exactly like the
/// aquifer roots in `build_aquifer_samplers`: the noise
/// registry keeps the 1.21.50 parameters with
/// `normalize: "legacy"`, and the trees are the datapack
/// values this file previously evaluated locally (see header
/// for provenance and the f32 caveat). Named entries let
/// Horizon's graph share subtrees between roots (roughness,
/// the spaghetti-2d thickness modulator, climate coordinates,
/// offset/factor, sloped cheese, entrances); `cache` nodes on
/// the shared entries sit at vanilla's flat-cache positions
/// (the five climate coordinates and offset/factor/
/// jaggedness included; Horizon's cache keys the full
/// position/volume, not (x, z) alone -- see the registry
/// comment and header) and on the other multi-reference
/// roots (spaghetti-2d thickness modulator, pillars,
/// ridges_folded, jagged_term, the shared climate
/// shift_a/shift_b pair, the entrances rarity noise,
/// spaghetti_2d/cheese_base inside the interpolated
/// core, the noodle/vein y-gate gradient trees, the
/// y-gated noodle components shared by the interpolated
/// and direct recombinations, the
/// slide gradient alphas shared by core/initial_density,
/// the pure multi-reference roots base_3d_noise/core/
/// noodle/initial_density, the pure vein roots
/// handed out via `vein_samplers`, and the pure
/// final heads extracted from under the beardifier
/// `add` -- never the beardifier-carrying final roots
/// themselves -- the pillars/cheese_base factor
/// and term pairs, and the roughness factor pair plus
/// the cheese/carved branch terms), and only engage
/// under a cached sampler context.
fn build_cave_samplers(seed: i64) -> CaveSamplers {
    use std::collections::BTreeMap;
    // (name, firstOctave, amplitudes) from the vanilla noise
    // registry; a bare base_octave in the newer schema is one
    // amplitude 1.
    let noise_params: [(&str, i32, &str); 25] = [
        ("cave_layer", -8, "[1.0]"),
        ("cave_cheese", -8, "[0.5,1.0,2.0,1.0,2.0,1.0,0.0,2.0,0.0]"),
        ("cave_entrance", -7, "[0.4,0.5,1.0]"),
        ("spaghetti_3d_1", -7, "[1.0]"),
        ("spaghetti_3d_2", -7, "[1.0]"),
        ("spaghetti_3d_rarity", -11, "[1.0]"),
        ("spaghetti_3d_thickness", -8, "[1.0]"),
        ("spaghetti_2d", -7, "[1.0]"),
        ("spaghetti_2d_modulator", -11, "[1.0]"),
        ("spaghetti_2d_elevation", -8, "[1.0]"),
        ("spaghetti_2d_thickness", -11, "[1.0]"),
        ("spaghetti_roughness", -5, "[1.0]"),
        ("spaghetti_roughness_modulator", -8, "[1.0]"),
        ("pillar", -7, "[1.0,1.0]"),
        ("pillar_rareness", -8, "[1.0]"),
        ("pillar_thickness", -8, "[1.0]"),
        ("noodle", -8, "[1.0]"),
        ("noodle_thickness", -8, "[1.0]"),
        ("noodle_ridge_a", -7, "[1.0]"),
        ("noodle_ridge_b", -7, "[1.0]"),
        // Climate stack entries are generated below from
        // `vanilla_noise::CLIMATE_NOISE_PARAMS` (single owner);
        // jagged noise:
        (
            "jagged",
            -16,
            "[1.0,1.0,1.0,1.0,1.0,1.0,1.0,1.0,\
             1.0,1.0,1.0,1.0,1.0,1.0,1.0,1.0]",
        ),
        // Ore-vein noises (vanilla registry, see header).
        ("ore_veininess", -8, "[1.0]"),
        ("ore_vein_a", -7, "[1.0]"),
        ("ore_vein_b", -7, "[1.0]"),
        ("ore_gap", -5, "[1.0]"),
    ];
    let mut noises: BTreeMap<String, String> = noise_params
        .iter()
        .map(|(name, base, amps)| {
            (format!("minecraft:{name}"), legacy_noise_json(*base, amps))
        })
        .collect();
    // Climate + offset parameters: single owner is
    // `vanilla_noise` (the live `Climate` stack); generate the
    // registry JSON from that table instead of restating it.
    for (name, base, amps) in crate::vanilla_noise::CLIMATE_NOISE_PARAMS
        .iter()
        .chain(std::iter::once(&crate::vanilla_noise::OFFSET_NOISE_PARAMS))
    {
        let amps_json = format!(
            "[{}]",
            amps.iter()
                .map(|a| format!("{a:?}"))
                .collect::<Vec<_>>()
                .join(",")
        );
        noises.insert(
            format!("minecraft:{name}"),
            legacy_noise_json(*base, &amps_json),
        );
    }

    // caves/spaghetti_roughness_function:
    // (modulator * -0.05 - 0.05) * (|roughness| - 0.4)
    // The two `mul` factors are registered below as the
    // named cached roots
    // `velors:density/roughness_modulator_factor` /
    // `roughness_abs_factor` (header): the exact former
    // inline trees, so the roughness root references
    // them and one context evaluates each once per
    // position whichever form reaches it. Pure: no
    // beardifier node inside either -- that sits
    // outside `core` in the final roots -- so no
    // binding can leak through their cells.
    let roughness_modulator_factor = d_add_const(
        d_mul_const(d_noise("spaghetti_roughness_modulator", 1.0, 1.0), -0.05),
        -0.05,
    );
    let roughness_abs_factor = d_add_const(
        d_unary("abs", d_noise("spaghetti_roughness", 1.0, 1.0)),
        -0.4,
    );
    let roughness = d_bin(
        "mul",
        d_ref("velors:density/roughness_modulator_factor"),
        d_ref("velors:density/roughness_abs_factor"),
    );
    // caves/entrances: min(entrance noise + 0.37 + y gradient,
    // roughness + clamp(max(|spaghetti_3d_1|, |spaghetti_3d_2|)
    // + thickness)), with the rarity interval selecting the
    // spaghetti scale/multiplier pair.
    let spaghetti_branch = |name: &str, scale: f64, mult: f64| {
        d_mul_const(d_noise(name, scale, scale), mult)
    };
    let rarity_scales = [
        (1.3333333333333333, 0.75),
        (1.0, 1.0),
        (0.6666666666666666, 1.5),
        (0.5, 2.0),
    ];
    // Both interval selects take the same rarity noise;
    // reference the named cached root (registered below)
    // instead of inlining it twice. The two
    // `abs(interval(..))` trees themselves are registered
    // below as the named cached roots
    // `velors:density/entrances_spaghetti_3d_1` /
    // `entrances_spaghetti_3d_2` (header): the exact
    // former inline trees, so `entrances` references
    // them and one context evaluates each once per
    // position whichever form reaches `entrances`.
    // Pure: no beardifier node inside either -- that
    // sits outside `core` in the final roots -- so no
    // binding can leak through their cells.
    let rarity_ref = d_ref("velors:density/spaghetti_3d_rarity");
    let entrances_spaghetti_3d_1 = d_unary(
        "abs",
        d_interval(
            rarity_ref.clone(),
            &[-0.5, 0.0, 0.5],
            rarity_scales
                .iter()
                .map(|(s, m)| spaghetti_branch("spaghetti_3d_1", *s, *m))
                .collect(),
        ),
    );
    let entrances_spaghetti_3d_2 = d_unary(
        "abs",
        d_interval(
            rarity_ref,
            &[-0.5, 0.0, 0.5],
            rarity_scales
                .iter()
                .map(|(s, m)| spaghetti_branch("spaghetti_3d_2", *s, *m))
                .collect(),
        ),
    );
    // The two `min` branches are registered below as
    // the named cached roots
    // `velors:density/entrances_gradient` /
    // `entrances_spaghetti` (header): the exact former
    // inline trees, so `entrances` references them and
    // one context evaluates each once per position
    // whichever form reaches `entrances`. Pure: no
    // beardifier node inside either -- that sits
    // outside `core` in the final roots -- so no
    // binding can leak through their cells.
    let entrances_gradient = d_add_const(
        d_bin(
            "add",
            d_noise("cave_entrance", 0.75, 0.5),
            d_gradient_y(-10, 30, 0.3, 0.0),
        ),
        0.37,
    );
    let entrances_spaghetti = d_bin(
        "add",
        d_ref("minecraft:overworld/caves/spaghetti_roughness_function"),
        d_clamp(
            d_bin(
                "add",
                d_bin(
                    "max",
                    d_ref("velors:density/entrances_spaghetti_3d_1"),
                    d_ref("velors:density/entrances_spaghetti_3d_2"),
                ),
                d_add_const(
                    d_mul_const(
                        d_noise("spaghetti_3d_thickness", 1.0, 1.0),
                        -0.011500001,
                    ),
                    -0.0765,
                ),
            ),
            -1.0,
            1.0,
        ),
    );
    let entrances = d_bin(
        "min",
        d_ref("velors:density/entrances_gradient"),
        d_ref("velors:density/entrances_spaghetti"),
    );
    // caves/spaghetti_2d_thickness_modulator, shared by the
    // ridge and band terms of caves/spaghetti_2d.
    let thickness_modulator = d_add_const(
        d_mul_const(d_noise("spaghetti_2d_thickness", 2.0, 1.0), -0.34999996),
        -0.95,
    );
    let modulator_scales = [
        (2.0, 0.5),
        (1.3333333333333333, 0.75),
        (1.0, 1.0),
        (0.5, 2.0),
        (0.3333333333333333, 3.0),
    ];
    let thickness_ref =
        d_ref("minecraft:overworld/caves/spaghetti_2d_thickness_modulator");
    // The ridge and band branches are registered below
    // as the named cached roots
    // `velors:density/spaghetti_2d_ridge` /
    // `spaghetti_2d_band` (header): the exact former
    // inline trees, so `spaghetti_2d` references them
    // and one context evaluates each once per position
    // whichever form reaches `spaghetti_2d`. Pure: no
    // beardifier node inside either -- that sits
    // outside `core` in the final roots -- so no
    // binding can leak through their cells.
    // ridge: |spaghetti_2d at modulator scale|
    //        + thickness_modulator * 0.083
    let spaghetti_2d_ridge = d_bin(
        "add",
        d_unary(
            "abs",
            d_interval(
                d_noise("spaghetti_2d_modulator", 2.0, 1.0),
                &[-0.75, -0.5, 0.5, 0.75],
                modulator_scales
                    .iter()
                    .map(|(s, m)| spaghetti_branch("spaghetti_2d", *s, *m))
                    .collect(),
            ),
        ),
        d_mul_const(thickness_ref.clone(), 0.083),
    );
    // band^3, band = |elevation * 8 + y gradient|
    //                + thickness_modulator
    let spaghetti_2d_band = d_unary(
        "cube",
        d_bin(
            "add",
            d_unary(
                "abs",
                d_bin(
                    "add",
                    d_mul_const(
                        d_noise("spaghetti_2d_elevation", 1.0, 0.0),
                        8.0,
                    ),
                    d_gradient_y(-64, 320, 8.0, -40.0),
                ),
            ),
            thickness_ref,
        ),
    );
    let spaghetti_2d = d_clamp(
        d_bin(
            "max",
            d_ref("velors:density/spaghetti_2d_ridge"),
            d_ref("velors:density/spaghetti_2d_band"),
        ),
        -1.0,
        1.0,
    );
    // caves/pillars: (pillar * 2 - rareness - 1) * thickness^3
    // The two `mul` factors are registered below as the
    // named cached roots `velors:density/pillars_factor`
    // / `pillars_thickness_factor` (header): the exact
    // former inline trees, so `pillars` references them
    // and one context evaluates each once per position
    // whichever form reaches `pillars`. Pure: no
    // beardifier node inside either -- that sits
    // outside `core` in the final roots -- so no
    // binding can leak through their cells.
    let pillars_factor = d_add_const(
        d_bin(
            "add",
            d_mul_const(d_noise("pillar", 25.0, 0.3), 2.0),
            d_mul_const(d_noise("pillar_rareness", 1.0, 1.0), -1.0),
        ),
        -1.0,
    );
    let pillars_thickness_factor = d_unary(
        "cube",
        d_add_const(
            d_mul_const(d_noise("pillar_thickness", 1.0, 1.0), 0.55),
            0.55,
        ),
    );
    let pillars = d_bin(
        "mul",
        d_ref("velors:density/pillars_factor"),
        d_ref("velors:density/pillars_thickness_factor"),
    );
    // Cheese base: 4 * cave_layer(y*8)^2
    //              + clamp(cave_cheese(y*2/3) + 0.27)
    // The two `add` terms are registered below as the
    // named cached roots `velors:density/cheese_base_layer`
    // / `cheese_base_cheese` (header): the exact former
    // inline trees, so `cheese_base` references them and
    // one context evaluates each once per position
    // whichever form reaches `cheese_base`. Pure: no
    // beardifier node inside either -- that sits
    // outside `core` in the final roots -- so no
    // binding can leak through their cells.
    let cheese_base_layer = d_mul_const(
        d_unary("square", d_noise("cave_layer", 1.0, 8.0)),
        4.0,
    );
    let cheese_base_cheese = d_clamp(
        d_add_const(
            d_noise("cave_cheese", 1.0, 0.6666666666666666),
            0.27,
        ),
        -1.0,
        1.0,
    );
    let cheese_base = d_bin(
        "add",
        d_ref("velors:density/cheese_base_layer"),
        d_ref("velors:density/cheese_base_cheese"),
    );
    // caves/noodle components, interpolated separately and
    // recombined in the graph below.
    let noodle_s = 2.6666666666666665;
    // Final composition (BH wave2): climate coordinates,
    // terrain-shaper splines, depth/sloped-cheese, the core
    // range-choice over the cave roots, slides, squeeze head
    // and noodle recombination, all as graph nodes over named
    // entries. The formulas are the ones this file previously
    // composed locally in f64 (see header for the f32 caveat).
    let ridges_ref = d_ref("velors:density/ridges");
    // ridges_folded: -3 * (||ridges| - 0.6666667| - 0.33333334)
    let ridges_folded = d_mul_const(
        d_add_const(
            d_unary(
                "abs",
                d_add_const(d_unary("abs", ridges_ref), -0.6666667),
            ),
            -0.33333334,
        ),
        -3.0,
    );
    let offset = d_cache(d_add_const(
        spline_json(OFFSET_NODES, OFFSET_ROOT),
        OFFSET_CONST,
    ));
    let factor = d_cache(d_add_const(
        spline_json(FACTOR_NODES, FACTOR_ROOT),
        FACTOR_CONST,
    ));
    let jaggedness = d_cache(d_add_const(
        spline_json(JAGGEDNESS_NODES, JAGGEDNESS_ROOT),
        JAGGEDNESS_CONST,
    ));
    // jaggedness * half_negative(jagged(1500x, 0, 1500z))
    let jagged_term = d_bin(
        "mul",
        d_ref("velors:density/jaggedness"),
        d_unary("half_negative", d_noise("jagged", 1500.0, 0.0)),
    );
    // Vanilla depth: y gradient plus the terrain-shaper
    // offset lerped from the old chunks' blend offset by
    // blend alpha (`lerp(blend_alpha, blend_offset, offset)`;
    // alpha 1 / offset 0 from the empty Bedrock blender, so
    // the offset stands -- owned by `worldgen::blending`,
    // bound in `beardifier_context`, no implicit default).
    let depth = d_cache(d_bin(
        "add",
        d_gradient_y(-64, 320, 1.5, -1.5),
        d_lerp(
            "{\"type\":\"minecraft:blend_alpha\"}".to_string(),
            "{\"type\":\"minecraft:blend_offset\"}".to_string(),
            d_ref("velors:density/offset"),
        ),
    ));
    // base_3d_noise: the graph old_blended_noise node, seeded
    // by Horizon from fromHashOf("minecraft:terrain"). Named
    // root so sloped_cheese and DensityEngine::base_3d_noise
    // share the one node (no parallel local instance).
    let base_3d_noise = "{\"type\":\"old_blended_noise\",\"xz_scale\":0.25,\
         \"y_scale\":0.125,\"xz_factor\":80.0,\"y_factor\":160.0,\
         \"smear_scale_multiplier\":8.0}"
        .to_string();
    // sloped_cheese: 4 * quarter_negative((depth + jagged_term)
    // * factor) + base_3d_noise (the named root above).
    // The quarter-negative term is registered below as
    // the named cached root
    // `velors:density/sloped_cheese_term` (header): the
    // exact former inline tree, so `sloped_cheese`
    // references it and one context evaluates it once
    // per position whichever form reaches it. Pure: no
    // beardifier node inside it -- that sits outside
    // `core` in the final roots -- so no binding can
    // leak through its cells.
    let sloped_cheese_term = d_mul_const(
        d_unary(
            "quarter_negative",
            d_bin(
                "mul",
                d_bin(
                    "add",
                    d_ref("velors:density/depth"),
                    d_ref("velors:density/jagged_term"),
                ),
                d_ref("velors:density/factor"),
            ),
        ),
        4.0,
    );
    let sloped_cheese = d_cache(d_bin(
        "add",
        d_ref("velors:density/sloped_cheese_term"),
        d_ref("velors:density/base_3d_noise"),
    ));
    let sloped_ref = d_ref("velors:density/sloped_cheese");
    let entrances_ref = d_ref("minecraft:overworld/caves/entrances");
    // Underground cheese: cheese_base + clamp(1.5 - 0.64 *
    // sloped, 0, 0.5), carved by entrances and spaghetti_2d.
    // Cheese/carved/pillars_gated are registered below as
    // the named cached roots `velors:density/cheese` /
    // `carved` / `pillars_gated` (header): the exact
    // former inline trees, so `core` references them and
    // one context evaluates each once per position
    // whichever form reaches `core`.
    // The clamped sloped term inside `cheese` and the
    // two `min` branches inside `carved` are registered
    // below as the named cached roots
    // `velors:density/cheese_sloped_term` /
    // `carved_cheese_entrances` / `carved_spaghetti`
    // (header): the exact former inline trees, so
    // `cheese`/`carved` reference them and one context
    // evaluates each once per position whichever form
    // reaches `core`. Pure: no beardifier node inside
    // any of them -- that sits outside `core` in the
    // final roots -- so no binding can leak through
    // their cells.
    let cheese_sloped_term = d_clamp(
        d_add_const(d_mul_const(sloped_ref.clone(), -0.64), 1.5),
        0.0,
        0.5,
    );
    let cheese = d_bin(
        "add",
        d_ref("velors:density/cheese_base"),
        d_ref("velors:density/cheese_sloped_term"),
    );
    let carved_cheese_entrances = d_bin(
        "min",
        d_ref("velors:density/cheese"),
        entrances_ref.clone(),
    );
    let carved_spaghetti = d_bin(
        "add",
        d_ref("minecraft:overworld/caves/spaghetti_2d"),
        d_ref("minecraft:overworld/caves/spaghetti_roughness_function"),
    );
    let carved = d_bin(
        "min",
        d_ref("velors:density/carved_cheese_entrances"),
        d_ref("velors:density/carved_spaghetti"),
    );
    let pillars_ref = d_ref("minecraft:overworld/caves/pillars");
    let pillars_gated = d_range_choice(
        pillars_ref.clone(),
        -1000000.0,
        0.03,
        d_const(-1000000.0),
        pillars_ref,
    );
    // Unslid core choice: near/above the surface sloped
    // cheese capped by entrances, underground the
    // carved/pillars max. Registered below as the named
    // cached root `velors:density/core_choice` (header):
    // the exact former inline range-choice tree from
    // inside `core`, so `core` is just the slide over a
    // reference to it and one context evaluates the
    // choice once per position whichever form
    // (interpolated, direct, standalone) reaches `core`.
    // Pure: no beardifier node inside it -- that sits
    // outside `core` in the final roots -- so no binding
    // can leak through its cells.
    // The two range-choice branches are registered
    // below as the named cached roots
    // `velors:density/core_choice_surface` /
    // `core_choice_underground` (header): the exact
    // former inline trees, so `core_choice` references
    // them and one context evaluates each once per
    // position whichever form reaches `core`. Pure: no
    // beardifier node inside either -- that sits
    // outside `core` in the final roots -- so no
    // binding can leak through their cells.
    let core_choice_surface = d_bin(
        "min",
        sloped_ref.clone(),
        d_mul_const(entrances_ref, 5.0),
    );
    let core_choice_underground = d_bin(
        "max",
        d_ref("velors:density/carved"),
        d_ref("velors:density/pillars_gated"),
    );
    let core_choice = d_range_choice(
        sloped_ref,
        -1000000.0,
        1.5625,
        d_ref("velors:density/core_choice_surface"),
        d_ref("velors:density/core_choice_underground"),
    );
    // Slid core: the slide over the named cached
    // `core_choice` root above (header).
    let core = d_slide(d_ref("velors:density/core_choice"));
    // initial_density_without_jaggedness:
    // slide(clamp(-0.703125 + 4 * quarter_negative(depth *
    // factor), -64, 64))
    // The clamped term under the slide is registered
    // below as the named cached root
    // `velors:density/initial_density_term` (header):
    // the exact former inline tree, so
    // `initial_density` is the slide over a reference
    // to it and one context evaluates it once per
    // position whichever form (standalone, preliminary
    // surface scan) reaches it. Pure: no beardifier
    // node inside it, so no binding can leak through
    // its cells.
    let initial_density_term = d_clamp(
        d_add_const(
            d_mul_const(
                d_unary(
                    "quarter_negative",
                    d_bin(
                        "mul",
                        d_ref("velors:density/depth"),
                        d_ref("velors:density/factor"),
                    ),
                ),
                4.0,
            ),
            -0.703125,
        ),
        -64.0,
        64.0,
    );
    let initial_density =
        d_slide(d_ref("velors:density/initial_density_term"));
    // Noodle y gate: components are the outside values
    // (gate -1, others 0) outside y -60..=320, matching the
    // corner values the local composition used. The min of
    // the two gradients is 1 exactly on that band (integer y)
    // and 0 outside it. Registered below as the named
    // cached root `velors:density/noodle_y`; the four
    // gated component trees reference it instead of
    // inlining a clone each (header).
    let noodle_y = d_bin(
        "min",
        d_gradient_y(-61, -60, 0.0, 1.0),
        d_gradient_y(320, 321, 1.0, 0.0),
    );
    // The four gated component trees are registered
    // below as the named cached roots
    // `velors:density/noodle_*_gated` (header): both
    // recombinations reference the one gated tree per
    // component instead of inlining a clone each.
    let gated = |component: &str, outside: f64| {
        d_range_choice(
            d_ref("velors:density/noodle_y"),
            0.5,
            2.0,
            d_ref(component),
            d_const(outside),
        )
    };
    let noodle_gate_gated = gated("velors:density/noodle_gate", -1.0);
    let noodle_thickness_gated =
        gated("velors:density/noodle_thickness", 0.0);
    let noodle_ridge_a_gated =
        gated("velors:density/noodle_ridge_a", 0.0);
    let noodle_ridge_b_gated =
        gated("velors:density/noodle_ridge_b", 0.0);
    let noodle_recombine = |gate: String,
                            thickness: String,
                            ridge_a: String,
                            ridge_b: String| {
        d_range_choice(
            gate,
            -1000000.0,
            0.0,
            d_const(64.0),
            d_bin(
                "add",
                thickness,
                d_mul_const(
                    d_bin(
                        "max",
                        d_unary("abs", ridge_a),
                        d_unary("abs", ridge_b),
                    ),
                    1.5,
                ),
            ),
        )
    };
    let noodle = noodle_recombine(
        d_interpolated(d_ref("velors:density/noodle_gate_gated")),
        d_interpolated(d_ref("velors:density/noodle_thickness_gated")),
        d_interpolated(d_ref("velors:density/noodle_ridge_a_gated")),
        d_interpolated(d_ref("velors:density/noodle_ridge_b_gated")),
    );
    let noodle_direct = noodle_recombine(
        d_ref("velors:density/noodle_gate_gated"),
        d_ref("velors:density/noodle_thickness_gated"),
        d_ref("velors:density/noodle_ridge_a_gated"),
        d_ref("velors:density/noodle_ridge_b_gated"),
    );
    // final_density head, vanilla tree: add(beardifier,
    // blend_density(min(squeeze(0.64 * interpolated(core)),
    // noodle))); the direct form drops interpolation. The
    // beardifier and blend_density nodes are Horizon's world
    // fields (see `beardifier_context`; the empty Bedrock
    // blender makes blend_density the identity). The
    // pure head under each `add` is registered below as the
    // named cached root `velors:density/final_head` /
    // `velors:density/final_head_direct` (header): the exact
    // former inline `min` tree, so the beardifier add stays
    // outside the cache and no binding can leak through a
    // head cache cell.
    let beardifier = "{\"type\":\"minecraft:beardifier\"}".to_string();
    let final_head = d_bin(
        "min",
        d_unary(
            "squeeze",
            d_mul_const(
                d_interpolated(d_ref("velors:density/core")),
                0.64,
            ),
        ),
        d_ref("velors:density/noodle"),
    );
    let final_head_direct = d_bin(
        "min",
        d_unary(
            "squeeze",
            d_mul_const(d_ref("velors:density/core"), 0.64),
        ),
        d_ref("velors:density/noodle_direct"),
    );
    let blend_density = |head: &str| {
        format!(
            "{{\"type\":\"minecraft:blend_density\",\"input\":{}}}",
            d_ref(head)
        )
    };
    let final_density = d_bin(
        "add",
        beardifier.clone(),
        blend_density("velors:density/final_head"),
    );
    let final_density_direct = d_bin(
        "add",
        beardifier.clone(),
        blend_density("velors:density/final_head_direct"),
    );
    // Caves-off root: the core with every cave term removed
    // -- slid sloped_cheese (no entrances cap on the surface
    // branch, no carved/pillars underground branch), then
    // the same squeeze head without the noodle min, wrapped
    // in blend_density like the vanilla final root, plus
    // beardifier. Registered cached like `core`.
    let core_caves_off =
        d_slide(d_ref("velors:density/sloped_cheese"));
    let final_head_caves_off = d_unary(
        "squeeze",
        d_mul_const(
            d_interpolated(d_ref("velors:density/core_caves_off")),
            0.64,
        ),
    );
    let final_density_caves_off = d_bin(
        "add",
        beardifier,
        blend_density("velors:density/final_head_caves_off"),
    );
    // Ore-vein router trees (1.21 vanilla, dark -- see
    // header). Horizon's decoder has no `minecraft:y`
    // coordinate node; the gradient identity on [-61, 51]
    // (clamped outside) has exactly `y in [-60, 51)`
    // range-choice membership at integer y, which covers
    // every scalar probe and interpolation corner.
    // Registered below as the named cached root
    // `velors:density/vein_y`; the three banded trees
    // reference it instead of rebuilding it inline each
    // (header).
    let vein_y = d_gradient_y(-61, 51, -61.0, 51.0);
    let vein_banded = |name: &str, scale: f64| {
        d_interpolated(d_range_choice(
            d_ref("velors:density/vein_y"),
            -60.0,
            51.0,
            d_noise(name, scale, scale),
            d_const(0.0),
        ))
    };
    let vein_toggle = vein_banded("ore_veininess", 1.5);
    // -0.08f32 widened, as the datapack tree spells it.
    let vein_ridged = d_add_const(
        d_bin(
            "max",
            d_unary("abs", vein_banded("ore_vein_a", 4.0)),
            d_unary("abs", vein_banded("ore_vein_b", 4.0)),
        ),
        -0.07999999821186066,
    );
    let vein_gap = d_noise("ore_gap", 1.0, 1.0);
    let densities = BTreeMap::from([
        (
            "minecraft:overworld/caves/spaghetti_roughness_function".to_string(),
            d_cache(roughness),
        ),
        // The roughness `mul` factors (header): the exact
        // former inline factor trees from inside
        // `spaghetti_roughness_function`, named and
        // cached so one context evaluates each once per
        // position whichever form (interpolated, direct,
        // standalone) reaches it. No beardifier node
        // inside either, so no binding can leak through
        // their cells.
        (
            "velors:density/roughness_modulator_factor".to_string(),
            d_cache(roughness_modulator_factor),
        ),
        (
            "velors:density/roughness_abs_factor".to_string(),
            d_cache(roughness_abs_factor),
        ),
        (
            "minecraft:overworld/caves/entrances".to_string(),
            d_cache(entrances),
        ),
        // Cache on the multi-reference roots (header):
        // thickness_modulator is referenced by both terms
        // of spaghetti_2d, pillars by the range-choice
        // input and its out-of-range branch.
        (
            "minecraft:overworld/caves/spaghetti_2d_thickness_modulator"
                .to_string(),
            d_cache(thickness_modulator),
        ),
        // spaghetti_2d / cheese_base: the last cave
        // subtrees inside the interpolated core without a
        // cache node (header); cached like entrances /
        // roughness / pillars so shared cell corners and
        // repeated references in one context share them.
        (
            "minecraft:overworld/caves/spaghetti_2d".to_string(),
            d_cache(spaghetti_2d),
        ),
        // The spaghetti_2d ridge/band branches (header):
        // the exact former inline `max` branch trees from
        // inside `spaghetti_2d`, named and cached so one
        // context evaluates each once per position
        // whichever form (interpolated, direct,
        // standalone) reaches `spaghetti_2d`. No
        // beardifier node inside either, so no binding
        // can leak through their cells.
        (
            "velors:density/spaghetti_2d_ridge".to_string(),
            d_cache(spaghetti_2d_ridge),
        ),
        (
            "velors:density/spaghetti_2d_band".to_string(),
            d_cache(spaghetti_2d_band),
        ),
        (
            "minecraft:overworld/caves/pillars".to_string(),
            d_cache(pillars),
        ),
        // The pillars `mul` factors (header): the exact
        // former inline factor trees from inside
        // `pillars`, named and cached so one context
        // evaluates each once per position whichever
        // form (interpolated, direct, standalone)
        // reaches `pillars`. No beardifier node inside
        // either, so no binding can leak through their
        // cells.
        (
            "velors:density/pillars_factor".to_string(),
            d_cache(pillars_factor),
        ),
        (
            "velors:density/pillars_thickness_factor".to_string(),
            d_cache(pillars_thickness_factor),
        ),
        (
            "velors:density/cheese_base".to_string(),
            d_cache(cheese_base),
        ),
        // The cheese_base `add` terms (header): the
        // exact former inline term trees from inside
        // `cheese_base`, named and cached so one
        // context evaluates each once per position
        // whichever form (interpolated, direct,
        // standalone) reaches `cheese_base`. No
        // beardifier node inside either, so no binding
        // can leak through their cells.
        (
            "velors:density/cheese_base_layer".to_string(),
            d_cache(cheese_base_layer),
        ),
        (
            "velors:density/cheese_base_cheese".to_string(),
            d_cache(cheese_base_cheese),
        ),
        // The entrances rarity noise, referenced by both
        // interval selects (header): one cached root
        // instead of two inline copies.
        (
            "velors:density/spaghetti_3d_rarity".to_string(),
            d_cache(d_noise("spaghetti_3d_rarity", 2.0, 1.0)),
        ),
        // The entrances rarity interval selects (header):
        // the exact former inline `abs(interval(..))`
        // trees from inside `entrances`, named and cached
        // so one context evaluates each once per position
        // whichever form (interpolated, direct,
        // standalone) reaches `entrances`. No beardifier
        // node inside either, so no binding can leak
        // through their cells.
        (
            "velors:density/entrances_spaghetti_3d_1".to_string(),
            d_cache(entrances_spaghetti_3d_1),
        ),
        (
            "velors:density/entrances_spaghetti_3d_2".to_string(),
            d_cache(entrances_spaghetti_3d_2),
        ),
        // The entrances `min` branches (header): the
        // exact former inline branch trees from inside
        // `entrances`, named and cached so one context
        // evaluates each once per position whichever
        // form (interpolated, direct, standalone)
        // reaches `entrances`. No beardifier node
        // inside either, so no binding can leak
        // through their cells.
        (
            "velors:density/entrances_gradient".to_string(),
            d_cache(entrances_gradient),
        ),
        (
            "velors:density/entrances_spaghetti".to_string(),
            d_cache(entrances_spaghetti),
        ),
        // The noodle y-band gate, referenced by the four
        // gated component trees (header): one cached root
        // instead of inline gradient clones.
        ("velors:density/noodle_y".to_string(), d_cache(noodle_y)),
        (
            "velors:density/noodle_gate".to_string(),
            d_cache(d_noise("noodle", 1.0, 1.0)),
        ),
        (
            "velors:density/noodle_thickness".to_string(),
            d_cache(d_add_const(
                d_mul_const(d_noise("noodle_thickness", 1.0, 1.0), -0.025),
                -0.075,
            )),
        ),
        (
            "velors:density/noodle_ridge_a".to_string(),
            d_cache(d_noise("noodle_ridge_a", noodle_s, noodle_s)),
        ),
        (
            "velors:density/noodle_ridge_b".to_string(),
            d_cache(d_noise("noodle_ridge_b", noodle_s, noodle_s)),
        ),
        // The y-gated noodle components, referenced by
        // both recombinations (interpolated in `noodle`,
        // bare in `noodle_direct`, header): the exact
        // former inline gated trees, named and cached
        // so one context evaluates each once per
        // position instead of once per recombination.
        (
            "velors:density/noodle_gate_gated".to_string(),
            d_cache(noodle_gate_gated),
        ),
        (
            "velors:density/noodle_thickness_gated".to_string(),
            d_cache(noodle_thickness_gated),
        ),
        (
            "velors:density/noodle_ridge_a_gated".to_string(),
            d_cache(noodle_ridge_a_gated),
        ),
        (
            "velors:density/noodle_ridge_b_gated".to_string(),
            d_cache(noodle_ridge_b_gated),
        ),
        // The shared climate shifts (header): the exact
        // `shift_a`/`shift_b` trees `d_climate` used to
        // inline into every climate root, now named and
        // cached so the five roots share one pair.
        (
            "velors:density/shift_a".to_string(),
            d_cache(
                "{\"type\":\"shift_a\",\"noise\":\"minecraft:offset\"}"
                    .to_string(),
            ),
        ),
        (
            "velors:density/shift_b".to_string(),
            d_cache(
                "{\"type\":\"shift_b\",\"noise\":\"minecraft:offset\"}"
                    .to_string(),
            ),
        ),
        // The five climate coordinates carry vanilla's
        // `flat_cache` positions (temperature/vegetation/
        // continents/erosion/ridges in the 1.21 router), like
        // offset/factor/jaggedness below: Horizon's single
        // `cache` node is the harmonized form, shared between
        // the router fields and the spline coordinates that
        // reference the same roots, so one cached context
        // evaluates each shifted noise once per position
        // instead of once per consuming spline. Horizon's
        // cache keys the full position/volume, not just
        // (x, z) as vanilla's flat cache does, so scalar
        // probes at a new y still miss -- values are exact
        // either way (pinned by
        // `bh_density_climate_roots_carry_flat_cache_positions`).
        (
            "velors:density/temperature".to_string(),
            d_cache(d_climate("temperature")),
        ),
        (
            "velors:density/vegetation".to_string(),
            d_cache(d_climate("vegetation")),
        ),
        (
            "velors:density/continents".to_string(),
            d_cache(d_climate("continentalness")),
        ),
        (
            "velors:density/erosion".to_string(),
            d_cache(d_climate("erosion")),
        ),
        (
            "velors:density/ridges".to_string(),
            d_cache(d_climate("ridge")),
        ),
        // ridges_folded is a spline coordinate of all
        // three terrain-shaper splines plus the column
        // root; jagged_term (16-octave y-invariant jagged
        // noise) is sampled by sloped_cheese and the
        // column root -- both cached (header).
        (
            "velors:density/ridges_folded".to_string(),
            d_cache(ridges_folded),
        ),
        ("velors:density/offset".to_string(), offset),
        ("velors:density/factor".to_string(), factor),
        ("velors:density/jaggedness".to_string(), jaggedness),
        (
            "velors:density/jagged_term".to_string(),
            d_cache(jagged_term),
        ),
        ("velors:density/depth".to_string(), depth),
        // Pure multi-reference roots (header): each is a
        // subtree of another root and sampled standalone,
        // so they carry `cache` like the roots above.
        // base_3d_noise feeds sloped_cheese; core feeds
        // both final forms; noodle feeds final_density;
        // initial_density feeds the router
        // chunk_surface_level root. The final roots
        // themselves stay uncached (beardifier node);
        // only their pure heads below carry `cache`.
        (
            "velors:density/base_3d_noise".to_string(),
            d_cache(base_3d_noise),
        ),
        ("velors:density/sloped_cheese".to_string(), sloped_cheese),
        // The sloped-cheese quarter-negative term
        // (header): the exact former inline tree from
        // inside `sloped_cheese`, named and cached so
        // one context evaluates it once per position
        // whichever form (interpolated, direct,
        // standalone) reaches it. No beardifier node
        // inside it, so no binding can leak through
        // its cells.
        (
            "velors:density/sloped_cheese_term".to_string(),
            d_cache(sloped_cheese_term),
        ),
        // Core subtrees (header): the exact former inline
        // cheese/carved/pillars-gate trees from inside
        // `core`, named and cached so one context
        // evaluates each once per position whichever
        // form (interpolated, direct, standalone)
        // reaches `core`. No beardifier node inside any
        // of them, so no binding can leak through
        // their cells.
        ("velors:density/cheese".to_string(), d_cache(cheese)),
        ("velors:density/carved".to_string(), d_cache(carved)),
        // The cheese sloped term and carved `min`
        // branches (header): the exact former inline
        // trees from inside `cheese`/`carved`, named and
        // cached so one context evaluates each once per
        // position whichever form (interpolated, direct,
        // standalone) reaches `core`. No beardifier node
        // inside any of them, so no binding can leak
        // through their cells.
        (
            "velors:density/cheese_sloped_term".to_string(),
            d_cache(cheese_sloped_term),
        ),
        (
            "velors:density/carved_cheese_entrances".to_string(),
            d_cache(carved_cheese_entrances),
        ),
        (
            "velors:density/carved_spaghetti".to_string(),
            d_cache(carved_spaghetti),
        ),
        (
            "velors:density/pillars_gated".to_string(),
            d_cache(pillars_gated),
        ),
        // Core choice (header): the exact former inline
        // unslid range-choice tree from inside `core`,
        // named and cached so one context evaluates it
        // once per position whichever form
        // (interpolated, direct, standalone) reaches
        // `core`. No beardifier node inside it, so no
        // binding can leak through its cells; the slide
        // and the beardifier `add` stay outside it.
        (
            "velors:density/core_choice".to_string(),
            d_cache(core_choice),
        ),
        // The core-choice range-choice branches
        // (header): the exact former inline trees from
        // inside `core_choice`, named and cached so
        // one context evaluates each once per position
        // whichever form (interpolated, direct,
        // standalone) reaches `core`. No beardifier
        // node inside either, so no binding can leak
        // through their cells.
        (
            "velors:density/core_choice_surface".to_string(),
            d_cache(core_choice_surface),
        ),
        (
            "velors:density/core_choice_underground".to_string(),
            d_cache(core_choice_underground),
        ),
        ("velors:density/core".to_string(), d_cache(core)),
        ("velors:density/noodle".to_string(), d_cache(noodle)),
        // noodle_direct (header): the last uncached pure
        // root, single reference inside the cached
        // final_head_direct; cached like its
        // interpolated sibling `noodle` for one shared
        // cell per position/volume.
        (
            "velors:density/noodle_direct".to_string(),
            d_cache(noodle_direct),
        ),
        // The pure final heads (header): the exact former
        // inline `min(squeeze(0.64 * core), noodle)` trees
        // from under each final root's beardifier `add`,
        // named and cached so one context probing surface
        // height and final density over a column evaluates
        // each head once per position. No beardifier node
        // inside either head, so no binding can leak
        // through their cells.
        (
            "velors:density/final_head".to_string(),
            d_cache(final_head),
        ),
        (
            "velors:density/final_head_direct".to_string(),
            d_cache(final_head_direct),
        ),
        (
            "velors:density/core_caves_off".to_string(),
            d_cache(core_caves_off),
        ),
        (
            "velors:density/final_head_caves_off".to_string(),
            d_cache(final_head_caves_off),
        ),
        (
            "velors:density/final_density_caves_off".to_string(),
            final_density_caves_off,
        ),
        ("velors:density/final_density".to_string(), final_density),
        (
            "velors:density/final_density_direct".to_string(),
            final_density_direct,
        ),
        (
            "velors:density/initial_density".to_string(),
            d_cache(initial_density),
        ),
        // The initial-density clamped term (header):
        // the exact former inline tree from under
        // `initial_density`'s slide, named and cached
        // so one context evaluates it once per
        // position whichever form (standalone,
        // preliminary surface scan) reaches it. No
        // beardifier node inside it, so no binding can
        // leak through its cells.
        (
            "velors:density/initial_density_term".to_string(),
            d_cache(initial_density_term),
        ),
        // The slide gradient alphas, referenced by both
        // `d_slide` consumers (core and initial_density,
        // header): the exact former inline trees, named
        // and cached so one context evaluates each once
        // per position instead of once per slide.
        (
            "velors:density/slide_bottom".to_string(),
            d_cache(d_gradient_y(-64, -40, 0.0, 1.0)),
        ),
        (
            "velors:density/slide_top".to_string(),
            d_cache(d_gradient_y(240, 256, 1.0, 0.0)),
        ),
        // The vein gradient-identity y input, referenced
        // by the three banded vein trees (header): one
        // cached root instead of three inline copies.
        ("velors:density/vein_y".to_string(), d_cache(vein_y)),
        // Pure vein roots (header): handed to the
        // material-rule lane via `vein_samplers`, whose
        // consumer probes one position repeatedly in a
        // shared context, so they carry `cache` like the
        // other pure roots. Still dark: no consumer yet.
        (
            "velors:density/vein_toggle".to_string(),
            d_cache(vein_toggle),
        ),
        (
            "velors:density/vein_ridged".to_string(),
            d_cache(vein_ridged),
        ),
        ("velors:density/vein_gap".to_string(), d_cache(vein_gap)),
    ]);
    let registry = horizon_world::worldgen::density::DensityRegistry::from_json(
        &noises,
        &densities,
    )
    .expect("overworld density registry decodes");
    // Router fields (temperature/vegetation/continents/erosion/
    // depth/ridges/chunk_surface_level/final_density) compile
    // through live48::router below; only the non-router roots
    // are hand-listed here, through the same shared compiler.
    let ids = {
        let root = |name: &str| {
            registry.value(name).unwrap_or_else(|| {
                panic!("overworld density root {name} registered")
            })
        };
        [
            root("minecraft:overworld/caves/spaghetti_roughness_function"),
            root("minecraft:overworld/caves/entrances"),
            root("minecraft:overworld/caves/spaghetti_2d"),
            root("minecraft:overworld/caves/pillars"),
            root("velors:density/cheese_base"),
            root("velors:density/noodle_gate"),
            root("velors:density/noodle_thickness"),
            root("velors:density/noodle_ridge_a"),
            root("velors:density/noodle_ridge_b"),
            root("velors:density/base_3d_noise"),
            root("velors:density/sloped_cheese"),
            root("velors:density/core"),
            root("velors:density/noodle"),
            root("velors:density/final_density_direct"),
            root("velors:density/final_density_caves_off"),
            root("velors:density/initial_density"),
            root("velors:density/ridges_folded"),
            root("velors:density/offset"),
            root("velors:density/factor"),
            root("velors:density/jaggedness"),
            root("velors:density/jagged_term"),
            root("velors:density/vein_toggle"),
            root("velors:density/vein_ridged"),
            root("velors:density/vein_gap"),
        ]
    };
    let (router, mut compiler) =
        BedrockRouter::compile_bedrock_overworld(registry, seed, false)
            .expect("live48 router binds the overworld roots");
    let mut compiled = ids
        .iter()
        .map(|id| {
            compiler
                .get_sampler(*id)
                .expect("overworld density root compiles")
        })
        .collect::<Vec<_>>()
        .into_iter();
    CaveSamplers {
        router,
        spaghetti_roughness: compiled.next().expect("roughness root"),
        cave_entrances: compiled.next().expect("entrances root"),
        spaghetti_2d: compiled.next().expect("spaghetti_2d root"),
        cave_pillars: compiled.next().expect("pillars root"),
        cheese_base: compiled.next().expect("cheese_base root"),
        noodle_gate: compiled.next().expect("noodle gate root"),
        noodle_thickness: compiled.next().expect("noodle thickness root"),
        noodle_ridge_a: compiled.next().expect("noodle ridge_a root"),
        noodle_ridge_b: compiled.next().expect("noodle ridge_b root"),
        base_3d_noise: compiled.next().expect("base_3d_noise root"),
        sloped_cheese: compiled.next().expect("sloped_cheese root"),
        core: compiled.next().expect("core root"),
        noodle: compiled.next().expect("noodle root"),
        final_density_direct: compiled
            .next()
            .expect("final_density_direct root"),
        final_density_caves_off: compiled
            .next()
            .expect("final_density_caves_off root"),
        initial_density: compiled.next().expect("initial_density root"),
        ridges_folded: compiled.next().expect("ridges_folded root"),
        offset: compiled.next().expect("offset root"),
        factor: compiled.next().expect("factor root"),
        jaggedness: compiled.next().expect("jaggedness root"),
        jagged_term: compiled.next().expect("jagged_term root"),
        vein_toggle: compiled.next().expect("vein_toggle root"),
        vein_ridged: compiled.next().expect("vein_ridged root"),
        vein_gap: compiled.next().expect("vein_gap root"),
    }
}

// The preliminary-surface scan itself is the router's
// `chunk_surface_level` root (wave5, see header): no local
// loop over `initial_density` remains in production; the
// manual scan survives only as a test reconstruction.
// --------------------------------------------------------- engine

/// Counts from one BDS climate harvest: canonical type in
/// `horizon_core::density` (single owner; the former local
/// duplicate here was deleted 2026-12-19). Only counts from
/// a real BDS harvest can satisfy `ready`; the default is
/// the honest current state (nothing harvested).
pub use horizon_core::density::ClimateFlipEvidence;

pub struct DensityEngine {
    seed: i64,
    /// Unique per constructed engine (not per seed): two
    /// same-seed engines hold distinct compiled graphs, and
    /// Horizon's cached sampler results must not cross
    /// graphs, so `AquiferCache` keys on this, not the seed.
    graph_id: u64,
    caves: CaveSamplers,
    /// Horizon-compiled aquifer density roots (direct
    /// `horizon_world` density/aquifer calls; see header).
    aquifer_samplers: horizon_world::worldgen::aquifer::AquiferSamplers,
}

impl DensityEngine {
    pub fn new(seed: i64) -> Self {
        let caves = build_cave_samplers(seed);
        // The aquifer's surface_level sampler samples the
        // same router chunk_surface_level root as the engine.
        let aquifer_samplers = build_aquifer_samplers(
            seed,
            caves
                .router
                .sampler(RouterField::ChunkSurfaceLevel)
                .clone(),
        );
        static NEXT_GRAPH_ID: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(1);
        Self {
            seed,
            graph_id: NEXT_GRAPH_ID
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            caves,
            aquifer_samplers,
        }
    }

    pub fn seed(&self) -> i64 {
        self.seed
    }

    /// The live48 router compiled over this engine's graph
    /// (all eight Horizon router fields; see header for the
    /// BDS-gated climate switch not taken yet).
    pub fn router(&self) -> &BedrockRouter {
        &self.caves.router
    }

    /// All five router climate roots at a block column, in
    /// `vanilla_noise::Climate::sample` order
    /// `[temperature, vegetation/humidity, continents,
    /// erosion, ridges]`, sampled in one shared cached
    /// context so the `shift_a`/`shift_b` subtrees evaluate
    /// once. This is the exact drop-in shape for
    /// `worldgen::Gen::climate_at` (which quart-snaps and
    /// caches caller-side) once the BDS-diff gate in the
    /// header passes; until then biome selection stays on
    /// `Climate::sample` and this is not the biome authority.
    /// Even then it supplies only the search axes: the
    /// overworld preset points still carry `biome_params`'
    /// unverified `BUILDER_OFFSET = 0.0` (header), so this
    /// alone never makes biome selection vanilla-exact.
    pub fn climate(&self, x: i32, z: i32) -> [f64; 5] {
        self.climate_ctx(
            &mut horizon_core::density::SamplerContext::cached(),
            x,
            z,
        )
    }

    /// Flip-ready router climate at a block position: the
    /// five [`Self::climate`] roots plus the `depth` root,
    /// all sampled at the block's quart origin (x/y/z floored
    /// to a multiple of 4, negatives included) in one shared
    /// cached context. This is the entry the BDS-gated flip
    /// must call, not [`Self::climate`] at raw block
    /// coordinates: the live `Gen::climate_at` path quart-
    /// snaps, so sampling the unsnapped column would move
    /// the position inside the quart cell and flip biome
    /// winners for a reason the BDS diff never measured
    /// (header, flip-prep lane). Every block in one quart
    /// cell therefore returns bit-identical values. The
    /// depth lane is returned, not applied: the caller keeps
    /// today's choice between the surface depth-0 query and
    /// the cave depth lane. Not the biome authority until
    /// [`ClimateFlipEvidence::ready`] passes on a real BDS
    /// harvest and the biome/worldgen lane takes the switch.
    pub fn climate_quart_at_block(
        &self,
        x: i32,
        y: i32,
        z: i32,
    ) -> ([f64; 5], f64) {
        // `& !3` is floor-to-multiple-of-4 in two's
        // complement, exact for negative coordinates too
        // (a truncating snap would pick the wrong cell).
        let (qx, qy, qz) = (x & !3, y & !3, z & !3);
        let mut context =
            horizon_core::density::SamplerContext::cached();
        let climate = self.climate_ctx(&mut context, qx, qz);
        let depth = self
            .caves
            .router
            .sample(RouterField::Depth, &mut context, [qx, qy, qz])
            .expect("router depth root is infallible");
        (climate, depth)
    }

    /// The five climate roots in `Climate::sample` order, in a
    /// caller-owned context belonging to this graph alone.
    /// Single sampling site for [`Self::climate`] and
    /// [`Self::column`] (which shares its context with the
    /// spline/jagged roots), so the field list cannot drift.
    fn climate_ctx(
        &self,
        context: &mut horizon_core::density::SamplerContext,
        x: i32,
        z: i32,
    ) -> [f64; 5] {
        // Delegate to the router's own accessors (the pair
        // contract for temperature/vegetation, `sample` for
        // the rest) instead of hand-sampling fields through
        // `router.sampler(..)`: same roots, `[x, 0, z]`,
        // shared context and order as before.
        let [temperature, vegetation] = self
            .caves
            .router
            .temperature_vegetation(context, x, z)
            .expect("router climate roots are infallible");
        let mut at = |field: RouterField| {
            self.caves
                .router
                .sample(field, context, [x, 0, z])
                .expect("router climate roots are infallible")
        };
        [
            temperature,
            vegetation,
            at(RouterField::Continents),
            at(RouterField::Erosion),
            at(RouterField::Ridges),
        ]
    }

    /// Flat-cached column values at a block column, sampled
    /// from the Horizon graph's climate/spline/jagged roots
    /// (the same roots the terrain fill evaluates), so they
    /// cannot drift from `final_density`.
    pub fn column(&self, x: i32, z: i32) -> Column {
        self.column_ctx(
            &mut horizon_core::density::SamplerContext::cached(),
            x,
            z,
        )
    }

    /// [`Self::column`] in a caller-owned context belonging to
    /// this graph alone. [`DensitySampler`] passes its own
    /// context, so the land-height scan's column, preliminary
    /// level and `final_density` probes share one Horizon
    /// cached context (and its climate/spline `cache` nodes)
    /// instead of rebuilding three contexts over the same
    /// graph per column. None of the ten roots contains the
    /// beardifier node, so a bound beardifier in that context
    /// cannot leak into column values.
    fn column_ctx(
        &self,
        context: &mut horizon_core::density::SamplerContext,
        x: i32,
        z: i32,
    ) -> Column {
        // The roots' `cache` nodes share the climate subtrees
        // between the ten samples. All ten are y-invariant;
        // sample at y = 0.
        let [temperature, vegetation, continents, erosion, ridges] =
            self.climate_ctx(context, x, z);
        let mut at = |root: &Arc<dyn horizon_core::density::DensitySampler>| {
            sample_root_ctx(root, context, x, 0, z)
        };
        Column {
            x,
            z,
            temperature,
            vegetation,
            continents,
            erosion,
            ridges,
            ridges_folded: at(&self.caves.ridges_folded),
            offset: at(&self.caves.offset),
            factor: at(&self.caves.factor),
            jaggedness: at(&self.caves.jaggedness),
            jagged_term: at(&self.caves.jagged_term),
        }
    }

    /// Terrain-shaper `offset` root alone at a block column:
    /// exactly [`Column::offset`] (same Horizon-compiled root,
    /// sampled at y = 0 in a fresh cached context, as
    /// [`Self::column`] does), without sampling the other nine
    /// column roots. This is the closable climate slice for the
    /// cave-biome caller, which already holds the live
    /// `vanilla_noise::Climate` sample (biome selection stays on
    /// it until the BDS-diff gate in the header passes -- this
    /// accessor switches no climate authority) and consumes only
    /// this offset today, instead of building a whole column
    /// and discarding temperature/vegetation/continents/
    /// erosion/ridges/ridges_folded/factor/jaggedness/
    /// jagged_term. Values are bit-identical to
    /// [`Self::column`]'s offset (pinned exact in tests), so
    /// the caller-side switch cannot flip a biome winner;
    /// the former `column_from_climate` shim that restated
    /// `column(x, z)` while ignoring its climate argument is
    /// deleted (wd5 header).
    pub fn offset_at(&self, x: i32, z: i32) -> f64 {
        sample_root(&self.caves.offset, x, 0, z)
    }

    /// `depth` density function: y gradient plus the offset
    /// spline, evaluated by the Horizon-compiled root at the
    /// column's position. Sign/range (pinned against the
    /// biome cave winner by
    /// `bh_density_g1_depth_axis_sign_range_vs_cave_winner`):
    /// the gradient is clamped, `1.5 + offset` at y=-64
    /// falling 1/128 per block to `-1.5 + offset` at y=320,
    /// so depth is positive underground -- where the cave
    /// parameter points live (depth span 0.2..=0.9, bottom
    /// point 1.1) -- and negative high above the surface;
    /// it is never negated or rescaled for the biome search.
    pub fn depth(&self, column: &Column, y: i32) -> f64 {
        self.caves
            .router
            .sample(
                RouterField::Depth,
                &mut horizon_core::density::SamplerContext::cached(),
                [column.x, y, column.z],
            )
            .expect("router depth root is infallible")
    }

    /// `base_3d_noise` (graph `old_blended_noise` root, the
    /// same node `sloped_cheese` references) at a block.
    pub fn base_3d_noise(&self, x: i32, y: i32, z: i32) -> f64 {
        sample_root(&self.caves.base_3d_noise, x, y, z)
    }

    /// `sloped_cheese`: `4 * quarter_negative((depth +
    /// jagged_term) * factor) + base_3d_noise`, evaluated by
    /// the Horizon-compiled root at the column's position.
    pub fn sloped_cheese(&self, column: &Column, y: i32) -> f64 {
        sample_root(&self.caves.sloped_cheese, column.x, y, column.z)
    }

    /// Router slot `initial_density_without_jaggedness`,
    /// evaluated by the Horizon-compiled root (slide included)
    /// at the column's position.
    pub fn initial_density_without_jaggedness(&self, column: &Column, y: i32) -> f64 {
        sample_root(&self.caves.initial_density, column.x, y, column.z)
    }

    /// 1.21 `NoiseChunk.preliminarySurfaceLevel`, via the
    /// router `chunk_surface_level` root (wave5 header): snap
    /// to the quart origin, scan y = 320, 312, ..., -64 for
    /// the first `initial_density_without_jaggedness >
    /// 0.390625`. Returns
    /// `i32::MAX` when nothing qualifies (vanilla
    /// `Integer.MAX_VALUE`). Sits a few blocks below the real
    /// surface by design; aquifers and surface rules consume it.
    pub fn preliminary_surface_level(&self, x: i32, z: i32) -> i32 {
        // Fresh cached context per call: the graph's cache
        // nodes share the y-invariant climate/spline subtrees
        // across the root's probes, and no cache cell can leak
        // across graphs or chunks.
        self.caves
            .router
            .preliminary_surface_level(
                &mut horizon_core::density::SamplerContext::cached(),
                x,
                z,
            )
            .expect("chunk_surface_level root is infallible")
    }

    // ---- cave sub-functions (datapack trees, see header) ----

    /// `caves/spaghetti_roughness_function`, evaluated by the
    /// Horizon-compiled root (see `build_cave_samplers`).
    pub fn spaghetti_roughness(&self, x: i32, y: i32, z: i32) -> f64 {
        sample_root(&self.caves.spaghetti_roughness, x, y, z)
    }

    /// `caves/entrances` (cheese-cave entrances + spaghetti 3D),
    /// Horizon-compiled root.
    pub fn cave_entrances(&self, x: i32, y: i32, z: i32) -> f64 {
        sample_root(&self.caves.cave_entrances, x, y, z)
    }

    /// `caves/spaghetti_2d`, Horizon-compiled root.
    pub fn spaghetti_2d(&self, x: i32, y: i32, z: i32) -> f64 {
        sample_root(&self.caves.spaghetti_2d, x, y, z)
    }

    /// `caves/pillars`, Horizon-compiled root.
    pub fn cave_pillars(&self, x: i32, y: i32, z: i32) -> f64 {
        sample_root(&self.caves.cave_pillars, x, y, z)
    }

    // ---- ore-vein roots (1.21 router trees, dark) ----

    /// `vein_toggle`: interpolated `ore_veininess` banded
    /// to y in [-60, 51), 0 outside the band's cells.
    /// Sign picks copper (> 0) vs iron, magnitude is the
    /// richness input; the y taper and 0.4 threshold are
    /// the consumer's (OreVeinifier), not this tree's.
    pub fn vein_toggle(&self, x: i32, y: i32, z: i32) -> f64 {
        sample_root(&self.caves.vein_toggle, x, y, z)
    }

    /// `vein_ridged`: `-0.08 + max(|ore_vein_a|,
    /// |ore_vein_b|)`, each interpolated and y-banded as
    /// [`Self::vein_toggle`]; negative inside a vein body,
    /// exactly -0.08f32 above the band.
    pub fn vein_ridged(&self, x: i32, y: i32, z: i32) -> f64 {
        sample_root(&self.caves.vein_ridged, x, y, z)
    }

    /// `vein_gap`: raw `ore_gap` noise at scale 1 (the
    /// filler-vs-ore gate; no y band in the tree).
    pub fn vein_gap(&self, x: i32, y: i32, z: i32) -> f64 {
        sample_root(&self.caves.vein_gap, x, y, z)
    }

    /// The compiled vein samplers for the material-rule
    /// lane's `OreVein` nodes, sharing this graph's cache
    /// namespace (plan-ores2 V1 seam). Dark until that
    /// lane wires them: taking these changes no terrain.
    pub fn vein_samplers(&self) -> OreVeinSamplers {
        OreVeinSamplers {
            toggle: self.caves.vein_toggle.clone(),
            ridged: self.caves.vein_ridged.clone(),
            gap: self.caves.vein_gap.clone(),
        }
    }

    /// Inner (pre-interpolation) noodle components at a cell corner:
    /// `[gate, thickness, ridge_a, ridge_b]`, each a
    /// Horizon-compiled root, with the y-band outside values
    /// the graph's gated components produce. Kept for tests;
    /// the live noodle root interpolates and recombines the
    /// components inside the graph.
    #[cfg(all(test, feature = "core-tests"))]
    fn noodle_parts_at(&self, x: i32, y: i32, z: i32) -> [f64; 4] {
        if !in_range(y as f64, -60.0, 321.0) {
            return [-1.0, 0.0, 0.0, 0.0];
        }
        [
            sample_root(&self.caves.noodle_gate, x, y, z),
            sample_root(&self.caves.noodle_thickness, x, y, z),
            sample_root(&self.caves.noodle_ridge_a, x, y, z),
            sample_root(&self.caves.noodle_ridge_b, x, y, z),
        ]
    }

    /// The slid core inside `final_density`, evaluated directly
    /// at a block (before the 0.64 factor, interpolation and
    /// squeeze) by the Horizon-compiled core root: the
    /// range-choice/min/max composition over sloped cheese and
    /// the cave roots, then the slide, all in the graph.
    /// Vanilla only ever samples this at cell corners.
    pub fn core_density(&self, column: &Column, y: i32) -> f64 {
        sample_root(&self.caves.core, column.x, y, column.z)
    }

    /// `final_density` with no interpolation anywhere (core and
    /// noodle sampled at the block itself), evaluated by the
    /// Horizon-compiled direct root. Diagnostic only: vanilla
    /// terrain comes from the interpolated form, and the two
    /// differ by design (NOISE_RESEARCH.md section 9).
    pub fn final_density_direct(&self, x: i32, y: i32, z: i32) -> f64 {
        sample_root(&self.caves.final_density_direct, x, y, z)
    }

    /// Vanilla `final_density` at one block, with 4x8x4 cell
    /// interpolation inside the Horizon graph. Solid iff
    /// `> 0.0`. For bulk work use [`Self::sampler`] (shared
    /// sampler context) or [`Self::chunk`] (one volume sample
    /// per chunk) instead of recomputing per block.
    pub fn final_density(&self, x: i32, y: i32, z: i32) -> f64 {
        // The router root in a fresh cached context -- exactly
        // what a throwaway un-bearded `DensitySampler` sampled,
        // without building its (unused) column cache.
        self.caves
            .router
            .final_density(
                &mut horizon_core::density::SamplerContext::cached(),
                [x, y, z],
            )
            .expect("router final_density root is infallible")
    }

    /// Highest solid y in `MIN_Y..=MAX_Y` at a column, or `None` if
    /// the whole column is air. This is the density surface before
    /// aquifers, surface rules, carvers and features.
    pub fn surface_height(&self, x: i32, z: i32) -> Option<i32> {
        self.sampler().surface_height(x, z)
    }

    pub fn sampler(&self) -> DensitySampler<'_> {
        self.sampler_with_beardifier(None)
    }

    /// Sampler with Horizon's beardifier bound into the graph
    /// (see header). The binding is per-sampler: create one per
    /// chunk/region whose structures it covers.
    pub fn sampler_with_beardifier(
        &self,
        beardifier: Option<Arc<Beardifier>>,
    ) -> DensitySampler<'_> {
        self.sampler_with_beardifier_caves(beardifier, true)
    }

    /// [`Self::sampler_with_beardifier`] with the caves
    /// toggle: `caves = false` samples the caves-off root
    /// (slid sloped cheese, no cave terms) so point queries
    /// agree with the caves-off chunk grid/fill.
    pub fn sampler_with_beardifier_caves(
        &self,
        beardifier: Option<Arc<Beardifier>>,
        caves: bool,
    ) -> DensitySampler<'_> {
        DensitySampler {
            engine: self,
            columns: HashMap::new(),
            last_column: None,
            context: beardifier_context(beardifier.as_ref()),
            beardifier,
            caves,
            height_scratch: Vec::new(),
        }
    }

    /// Precomputed final-density grid for one chunk, volume-
    /// sampled from the Horizon root; the intended worldgen
    /// fill path.
    pub fn chunk(&self, cx: i32, cz: i32) -> ChunkDensity {
        ChunkDensity::new(self, cx, cz)
    }

    /// Chunk grid with Horizon's beardifier bound into the
    /// graph: rigid structure pieces/junctions shape the
    /// terrain density itself, as vanilla. This is the entry
    /// point the worldgen fill must switch to (with pieces
    /// collected before the fill) for production terrain to
    /// see a non-zero beardifier; see the header blocker.
    pub fn chunk_with_beardifier(
        &self,
        cx: i32,
        cz: i32,
        beardifier: Option<Arc<Beardifier>>,
    ) -> ChunkDensity {
        self.chunk_with_beardifier_caves(cx, cz, beardifier, true)
    }

    /// [`Self::chunk_with_beardifier`] with the caves
    /// toggle: `caves = false` volume-samples the caves-off
    /// root, so column heights and the terrain fill share
    /// the no-cave density authority.
    pub fn chunk_with_beardifier_caves(
        &self,
        cx: i32,
        cz: i32,
        beardifier: Option<Arc<Beardifier>>,
        caves: bool,
    ) -> ChunkDensity {
        ChunkDensity::with_beardifier_caves(
            self, cx, cz, beardifier, caves)
    }
}

// -------------------------------------------------------- sampler

/// Stateful sampler sharing flat-cached columns and one Horizon
/// sampler context across queries. The cached context lets the
/// graph's `cache` nodes reuse cell-corner volumes between
/// neighbouring blocks; it belongs to this engine's graph
/// alone and must not sample another compiler's roots. Create
/// one per chunk/region/thread; the column cache grows with
/// the area queried, so do not keep one forever. Not `Sync`.
pub struct DensitySampler<'a> {
    engine: &'a DensityEngine,
    columns: HashMap<(i32, i32), Column>,
    /// Last column returned by [`Self::column`]: a repeat
    /// query for the same `(x, z)` is answered by
    /// coordinate compare instead of hashing the tuple
    /// into the (default-SipHash, unbounded) map above.
    /// Always a value also present in `columns`; dropped
    /// by [`Self::clear`] with the map. A beardifier
    /// rebind cannot stale it: none of the ten column
    /// roots contains the beardifier node.
    last_column: Option<Column>,
    context: horizon_core::density::SamplerContext,
    beardifier: Option<Arc<Beardifier>>,
    /// Sample the caves-off root instead of router
    /// `final_density` (see
    /// [`DensityEngine::sampler_with_beardifier_caves`]).
    caves: bool,
    /// Reused column buffer for [`Self::surface_height`]'s
    /// volume scan (one grid-height column), so repeated
    /// scans do not allocate per query.
    height_scratch: Vec<f32>,
}

impl<'a> DensitySampler<'a> {
    pub fn engine(&self) -> &'a DensityEngine {
        self.engine
    }

    pub fn clear(&mut self) {
        self.columns.clear();
        self.last_column = None;
        // `reset` drops world-field bindings; rebind the
        // beardifier so clearing caches cannot silently revert
        // to the 0.0 fallback.
        self.context = beardifier_context(self.beardifier.as_ref());
    }

    /// Bind (or clear) Horizon's beardifier for subsequent
    /// samples. Cached graph values are invalidated, as
    /// Horizon's contract requires when bindings change.
    pub fn set_beardifier(&mut self, beardifier: Option<Arc<Beardifier>>) {
        self.context = beardifier_context(beardifier.as_ref());
        self.beardifier = beardifier;
    }

    pub fn column(&mut self, x: i32, z: i32) -> Column {
        // Repeat of the last column: coordinate compare
        // only, no tuple hash into the map (header lane).
        if let Some(c) = self.last_column {
            if c.x == x && c.z == z {
                return c;
            }
        }
        // One `entry` hash for hit and miss alike; the
        // former `get` + `insert` hashed a miss twice.
        // This sampler's context, not a fresh one: the column
        // roots are the same graph subtrees `final_density`
        // and the preliminary scan evaluate, so their `cache`
        // nodes are shared across the whole height scan.
        let engine = self.engine;
        let c = match self.columns.entry((x, z)) {
            std::collections::hash_map::Entry::Occupied(entry) => {
                *entry.get()
            }
            std::collections::hash_map::Entry::Vacant(entry) => {
                let c = engine.column_ctx(&mut self.context, x, z);
                entry.insert(c);
                c
            }
        };
        self.last_column = Some(c);
        c
    }

    /// Interpolated `caves/noodle` at a block, evaluated by
    /// the Horizon-compiled noodle root (per-component
    /// interpolation and recombination in the graph).
    pub fn noodle(&mut self, x: i32, y: i32, z: i32) -> f64 {
        sample_root_ctx(&self.engine.caves.noodle, &mut self.context, x, y, z)
    }

    /// Vanilla `final_density` at a block, evaluated by the
    /// Horizon-compiled final root, beardifier node included
    /// (bound via [`Self::set_beardifier`], 0.0 fallback when
    /// unbound -- no local addition).
    pub fn final_density(&mut self, x: i32, y: i32, z: i32) -> f64 {
        if self.caves {
            self.engine
                .caves
                .router
                .final_density(&mut self.context, [x, y, z])
                .expect("router final_density root is infallible")
        } else {
            sample_root_ctx(
                &self.engine.caves.final_density_caves_off,
                &mut self.context, x, y, z)
        }
    }

    pub fn surface_height(&mut self, x: i32, z: i32) -> Option<i32> {
        // One volume sample of the router `final_density`
        // root over the whole column, in this sampler's
        // context (beardifier binding included), then the
        // topmost positive cell. This replaces the
        // preliminary-window scalar scan: exactness forced
        // that scan to also probe above its window up to
        // the ceiling (255 un-bearded, `MAX_Y` bearded), so
        // it probed every y from the ceiling down to the
        // surface anyway, each scalar probe re-evaluating
        // the graph's interpolated-node corners. The volume
        // form is the evaluation the production chunk grid
        // already uses (Horizon evaluates the 4x8x4 cell
        // corners once), so a jagged peak or beardifier
        // shelf above an air gap is found by construction,
        // with no preliminary level, jaggedness margin or
        // ceiling argument to keep exact. Buffer layout is
        // Horizon's Y-innermost: index `y - MIN_Y`.
        let volume = horizon_core::noise::DensityVolume::new(
            [1, OVERWORLD.volume_size()[1], 1],
            [x, MIN_Y, z],
            [1, 1, 1],
        )
        .expect("column density volume is valid");
        self.height_scratch
            .resize(OVERWORLD.grid_height(), 0.0);
        let engine = self.engine;
        let root = if self.caves {
            engine.caves.router.sampler(RouterField::FinalDensity)
        } else {
            &engine.caves.final_density_caves_off
        };
        root.sample_volume(
            &mut self.context,
            &mut self.height_scratch,
            volume,
        )
        .expect("column final-density volume samples");
        self.height_scratch
            .iter()
            .rposition(|&density| density > 0.0)
            .map(|index| MIN_Y + index as i32)
    }

    /// Router `chunk_surface_level` in this sampler's context
    /// (shared with [`Self::column`] / [`Self::final_density`]
    /// `cache` nodes), instead of the fresh context
    /// [`DensityEngine::preliminary_surface_level`] builds per
    /// call. The root is `initial_density`-only -- no
    /// beardifier node -- so a bound beardifier cannot leak
    /// into the preliminary level, matching vanilla.
    pub fn preliminary_surface_level(&mut self, x: i32, z: i32) -> i32 {
        let engine = self.engine;
        engine
            .caves
            .router
            .preliminary_surface_level(&mut self.context, x, z)
            .expect("chunk_surface_level root is infallible")
    }
}

// ---------------------------------------------------- chunk grids

/// Final-density grid for one chunk, y `MIN_Y..=MAX_Y`,
/// volume-sampled in one call from the Horizon-compiled
/// `final_density` root. Horizon's interpolated nodes
/// evaluate the 4x8x4 cell corners once (vanilla `NoiseChunk`
/// behaviour) and its compiler slices the y-invariant
/// climate/spline subtrees, so this is the intended
/// integration point for chunk fill: solid iff
/// `density(lx, y, lz) > 0.0`.
pub struct ChunkDensity {
    pub cx: i32,
    pub cz: i32,
    /// Final density per block, index
    /// `(y - MIN_Y) + (lx + lz * 16) * grid_height` (Horizon
    /// `DensityVolume` layout).
    grid: Vec<f32>,
}

impl ChunkDensity {
    pub fn new(engine: &DensityEngine, cx: i32, cz: i32) -> Self {
        Self::with_beardifier(engine, cx, cz, None)
    }

    /// Volume-sample the final root with Horizon's beardifier
    /// bound into the graph context (0.0 fallback when `None`).
    pub fn with_beardifier(
        engine: &DensityEngine,
        cx: i32,
        cz: i32,
        beardifier: Option<Arc<Beardifier>>,
    ) -> Self {
        Self::with_beardifier_caves(engine, cx, cz, beardifier, true)
    }

    /// [`Self::with_beardifier`] sampling the caves-off
    /// root when `caves` is false.
    pub fn with_beardifier_caves(
        engine: &DensityEngine,
        cx: i32,
        cz: i32,
        beardifier: Option<Arc<Beardifier>>,
        caves: bool,
    ) -> Self {
        let volume = horizon_core::noise::DensityVolume::new(
            OVERWORLD.volume_size(),
            OVERWORLD.volume_origin(cx, cz),
            [1, 1, 1],
        )
        .expect("chunk density volume is valid");
        let mut grid = vec![0.0f32; OVERWORLD.grid_len()];
        // A fresh cached context per chunk: the graph's cache
        // nodes engage for shared corner volumes, and no cache
        // cell crosses chunks or graphs. The beardifier binding
        // rides this context into the graph's beardifier node.
        let root = if caves {
            engine.caves.router.sampler(RouterField::FinalDensity)
        } else {
            &engine.caves.final_density_caves_off
        };
        root.sample_volume(
            &mut beardifier_context(beardifier.as_ref()),
            &mut grid,
            volume,
        )
        .expect("chunk final-density volume samples");
        Self { cx, cz, grid }
    }

    /// `final_density` at chunk-local `lx, lz in 0..16`,
    /// `y in MIN_Y..=MAX_Y`. Any beardifier is already inside
    /// the sampled grid (bound at construction); there is no
    /// local post-addition.
    #[inline]
    pub fn density(&self, lx: i32, y: i32, lz: i32) -> f64 {
        assert!((MIN_Y..=MAX_Y).contains(&y), "y out of world");
        // The column slice is the one layout owner in this
        // file; routing every per-block fill query through
        // `OVERWORLD.grid_index` re-ran its checked i64/usize
        // math (and a second range check) for an index the
        // asserts above already bound. Same cell, pinned
        // exact against `grid_index` in tests.
        f64::from(self.column_slice(lx, lz)[(y - MIN_Y) as usize])
    }

    #[inline]
    pub fn is_solid(&self, lx: i32, y: i32, lz: i32) -> bool {
        self.density(lx, y, lz) > 0.0
    }

    /// The grid column slice for `(lx, lz)`: layout
    /// `(lx + lz * 16) * grid_height + (y - MIN_Y)` (Horizon
    /// `DensityVolume` Y-innermost, see `grid`), so a column
    /// is one contiguous slice and its surface is the
    /// topmost positive cell. Panics on out-of-chunk
    /// `lx`/`lz`, as [`Self::density`] does.
    fn column_slice(&self, lx: i32, lz: i32) -> &[f32] {
        assert!((0..16).contains(&lx) && (0..16).contains(&lz), "lx/lz out of chunk");
        let height = OVERWORLD.grid_height();
        let base = (lx as usize + lz as usize * 16) * height;
        &self.grid[base..base + height]
    }

    pub fn surface_height(&self, lx: i32, lz: i32) -> Option<i32> {
        self.column_slice(lx, lz)
            .iter()
            .rposition(|&density| density > 0.0)
            .map(|index| MIN_Y + index as i32)
    }

    /// All 256 column surface heights (index lx*16+lz).
    /// One `chunks_exact` pass over the grid's contiguous
    /// column slices (grid column order is `lx + lz * 16`,
    /// the transpose of the output index), instead of 256
    /// `surface_height` calls each re-running
    /// `column_slice`'s range assert, `grid_height` lookup
    /// and checked slice bounds for a column the grid
    /// layout already bounds. The one length assert keeps
    /// the former panic on a malformed (short) grid, which
    /// `chunks_exact` alone would silently truncate.
    pub fn surface_heights(&self) -> [Option<i32>; 256] {
        let height = OVERWORLD.grid_height();
        assert_eq!(
            self.grid.len(),
            OVERWORLD.grid_len(),
            "chunk density grid length"
        );
        let mut out = [None; 256];
        for (column, slice) in self.grid.chunks_exact(height).enumerate() {
            // `column == lx + lz * 16`; 16 is a power of
            // two, so the transpose to the output index
            // `lx * 16 + lz` needs no division.
            let (lx, lz) = (column & 15, column >> 4);
            out[lx * 16 + lz] = slice
                .iter()
                .rposition(|&density| density > 0.0)
                .map(|index| MIN_Y + index as i32);
        }
        out
    }
}


// ---------------------------------------------------------- aquifer
//
// Direct Horizon calls (see header): NoiseBasedAquifer per chunk
// column, AquiferSamplers compiled via DensityRegistry +
// AquiferConfig, GlobalFluidPicker / DisabledAquifer for the
// global-fluid paths. Cell size 16x12x16, jittered cell points,
// fluid status per cell and barrier pressure are all Horizon's
// `worldgen/aquifer/noise_based.rs`, unchanged.

/// Sea-level datum: global water fills below this y (top block 62).
pub const AQUIFER_SEA_LEVEL: i32 = 63;

// Sentinel block states handed to Horizon in place of Java
// registry ids (Bedrock fluids are runtime hashes, resolved by
// the caller from AquiferFluid).
const WATER_STATE: horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(0);
const LAVA_STATE: horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(1);
const AIR_STATE: horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AquiferFluid {
    /// Density (plus barrier pressure) keeps the default solid.
    Solid,
    Air,
    Water,
    Lava,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AquiferResult {
    pub fluid: AquiferFluid,
    /// Vanilla `shouldScheduleFluidUpdate` for this block.
    pub schedule_update: bool,
}

fn fluid_of(state: horizon_world::registry::BlockStateId) -> AquiferFluid {
    if state == WATER_STATE {
        AquiferFluid::Water
    } else if state == LAVA_STATE {
        AquiferFluid::Lava
    } else {
        AquiferFluid::Air
    }
}

/// Direct Horizon call: the vanilla global fluid picker (lava
/// below y=-54 at level -54, else water up to sea level).
fn global_picker() -> horizon_world::worldgen::aquifer::GlobalFluidPicker {
    horizon_world::worldgen::aquifer::GlobalFluidPicker::new(
        AQUIFER_SEA_LEVEL,
        WATER_STATE,
        LAVA_STATE,
        AIR_STATE,
    )
}

/// The one global-fluid decision in this file: Horizon's
/// `DisabledAquifer` over [`global_picker`] (solid iff
/// density > 0, else the global fluid at this height;
/// zero/NaN density call the picker, as vanilla does).
/// Both `aquifer_substance` fallbacks -- out-of-volume
/// queries and a Horizon aquifer error -- go through
/// here, so the two paths cannot drift apart.
fn disabled_aquifer_result(x: i32, y: i32, z: i32, density: f64) -> AquiferResult {
    let disabled = horizon_world::worldgen::aquifer::DisabledAquifer::new(
        global_picker(),
        AIR_STATE,
    );
    AquiferResult {
        fluid: match disabled.compute_substance([x, y, z], density) {
            None => AquiferFluid::Solid,
            Some(state) => fluid_of(state),
        },
        schedule_update: disabled.should_schedule_fluid_update(),
    }
}

/// Aquifer block-state classification over the sentinel ids.
struct SentinelBlockStates;

impl horizon_world::worldgen::aquifer::AquiferBlockStates for SentinelBlockStates {
    fn air(&self) -> horizon_world::registry::BlockStateId {
        AIR_STATE
    }
    fn lava(&self) -> horizon_world::registry::BlockStateId {
        LAVA_STATE
    }
    fn is_air(&self, state: horizon_world::registry::BlockStateId) -> bool {
        state == AIR_STATE
    }
    fn is_lava(&self, state: horizon_world::registry::BlockStateId) -> bool {
        state == LAVA_STATE
    }
    fn is_water(&self, state: horizon_world::registry::BlockStateId) -> bool {
        state == WATER_STATE
    }
}

/// The aquifer positional factory, derived through Horizon's own
/// xoroshiro chain exactly as the old local stack derived it:
/// seed -> fork_positional -> from_hash_of("minecraft:aquifer")
/// -> fork_positional. Cell jitter draws are therefore identical
/// to the deleted adapted copy (test-verified).
fn aquifer_factory(
    seed: i64,
) -> horizon_core::random::XoroshiroPositionalRandom {
    use horizon_core::random::{PositionalRandom as _, RandomSource as _};
    let mut root = horizon_core::random::XoroshiroRandom::new(seed);
    let mut source = root
        .fork_positional()
        .from_hash_of("minecraft:aquifer");
    source.fork_positional()
}

/// `surface_level` density root for the Horizon aquifer: the
/// router `chunk_surface_level` root (the engine's preliminary
/// surface level, wave5 header). The root's `-64` no-surface
/// result maps to 320 (the scan top), capping vanilla's
/// `i32::MAX` sentinel as before: Horizon's surface sampler
/// contract is a finite level, and MAX would wrap its
/// skip-above-y arithmetic negative and turn the whole chunk
/// into global fluid. A real hit at -64 is impossible (slide
/// endpoint, test-pinned), so the mapping loses nothing.
struct PreliminarySurfaceSampler {
    chunk_surface_level: Arc<dyn horizon_core::density::DensitySampler>,
}

impl std::fmt::Debug for PreliminarySurfaceSampler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreliminarySurfaceSampler").finish()
    }
}

impl PreliminarySurfaceSampler {
    /// Capped preliminary level at a column, in a context
    /// belonging to this graph alone.
    fn level_at(
        &self,
        context: &mut horizon_core::density::SamplerContext,
        x: i32,
        z: i32,
    ) -> f32 {
        // Quart-snap the column (the root does not snap itself).
        let level = sample_root_ctx(
            &self.chunk_surface_level,
            context,
            crate::biome_params::quart_origin(x),
            0,
            crate::biome_params::quart_origin(z),
        );
        if !level.is_finite() || level <= f64::from(MIN_Y) {
            OVERWORLD.exclusive_top() as f32
        } else {
            level.min(f64::from(OVERWORLD.exclusive_top())) as f32
        }
    }
}

impl horizon_core::density::DensitySampler for PreliminarySurfaceSampler {
    fn sample_value(
        &self,
        _context: &mut horizon_core::density::SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, horizon_core::density::SampleError> {
        // The passed context belongs to the aquifer graph; its
        // cache ids must not sample this graph's roots, so the
        // root is sampled in a fresh cached context.
        Ok(self.level_at(
            &mut horizon_core::density::SamplerContext::cached(),
            position[0],
            position[2],
        ))
    }

    fn sample_volume(
        &self,
        _context: &mut horizon_core::density::SamplerContext,
        buffer: &mut [f32],
        volume: horizon_core::noise::DensityVolume,
    ) -> Result<(), horizon_core::density::SampleError> {
        // The aquifer constructor's max-surface sweep samples a
        // whole quart lattice through here; one fresh cached
        // context for the volume (never the aquifer graph's)
        // lets the root's cache nodes and scratch buffers be
        // reused across columns instead of rebuilt per column.
        // Layout is Horizon's Z, X, Y (Y innermost), with the
        // same wrapping coordinate arithmetic.
        if buffer.len() < volume.size() {
            return Err(horizon_core::noise::DensityError::BufferTooShort.into());
        }
        let [sx, sy, sz] = volume.sizes();
        let minimum = volume.minimum();
        let steps = volume.steps();
        let coord = |axis: usize, index: usize| {
            minimum[axis].wrapping_add((index as i32).wrapping_mul(steps[axis]))
        };
        let mut context = horizon_core::density::SamplerContext::cached();
        let mut index = 0;
        for iz in 0..sz {
            let z = coord(2, iz);
            for ix in 0..sx {
                let level = self.level_at(&mut context, coord(0, ix), z);
                // The level is y-invariant; every layer of the
                // column carries it, as pointwise sampling did.
                for _ in 0..sy {
                    buffer[index] = level;
                    index += 1;
                }
            }
        }
        Ok(())
    }
}

/// Compile the six aquifer density roots through direct
/// `horizon_world` calls: `DensityRegistry::from_json` for the
/// noise registry, `AquiferConfig::from_json` + `compile` for the
/// roots. Noise parameters are the 1.21.50 registry values
/// (firstOctave/amplitudes) encoded in the newer schema with
/// `normalize: "legacy"`, which reproduces vanilla parity
/// amplitudes; scales are the vanilla datapack values.
/// `exclusion` is constant 0 (no such field in 1.21) and the
/// compiled `surface_level` placeholder is replaced by
/// [`PreliminarySurfaceSampler`]. The four noise roots carry
/// Horizon's `cache` node (header): pure roots sampled
/// through `AquiferCache`'s shared cached context, reset on
/// chunk/graph switch; the constant and the surface adapter
/// stay uncached.
fn build_aquifer_samplers(
    seed: i64,
    chunk_surface_level: Arc<dyn horizon_core::density::DensitySampler>,
) -> horizon_world::worldgen::aquifer::AquiferSamplers {
    use horizon_world::worldgen::aquifer::{AquiferConfig, AquiferField};
    use std::collections::BTreeMap;
    let noise = legacy_noise_json;
    let noises = BTreeMap::from([
        ("minecraft:aquifer_barrier".to_string(), noise(-3, "[1.0]")),
        (
            "minecraft:aquifer_fluid_level_floodedness".to_string(),
            noise(-7, "[1.0,1.0,0.0]"),
        ),
        (
            "minecraft:aquifer_fluid_level_spread".to_string(),
            noise(-5, "[1.0,1.0,0.0]"),
        ),
        ("minecraft:aquifer_lava".to_string(), noise(-1, "[1.0,1.0]")),
    ]);
    let mut registry =
        horizon_world::worldgen::density::DensityRegistry::from_json(
            &noises,
            &BTreeMap::new(),
        )
        .expect("aquifer noise registry decodes");
    // The four noise roots are wrapped in Horizon's
    // `cache` node exactly as spelled for the registry
    // roots above (`d_cache`); every inner token (noise
    // id, scales) is the former bare tree, unchanged.
    let config = AquiferConfig::from_bedrock_json(
        r#"{
            "barrier": {"type": "cache", "input":
                        {"type": "minecraft:noise",
                         "noise": "minecraft:aquifer_barrier",
                         "xz_scale": 1.0, "y_scale": 0.5}},
            "fluid_level_floodedness": {"type": "cache", "input":
                        {"type": "minecraft:noise",
                         "noise": "minecraft:aquifer_fluid_level_floodedness",
                         "xz_scale": 1.0, "y_scale": 0.67}},
            "fluid_level_spread": {"type": "cache", "input":
                        {"type": "minecraft:noise",
                         "noise": "minecraft:aquifer_fluid_level_spread",
                         "xz_scale": 1.0, "y_scale": 0.714}},
            "lava": {"type": "cache", "input":
                        {"type": "minecraft:noise",
                         "noise": "minecraft:aquifer_lava",
                         "xz_scale": 1.0, "y_scale": 1.0}}
        }"#,
        &mut registry,
    )
    .expect("aquifer config decodes");
    let mut compiler = horizon_core::density::graph::DensityCompiler::new_seeded(
        registry.into_graph(),
        seed,
        false,
    );
    let compiled = config
        .compile(&mut compiler)
        .expect("aquifer roots compile");
    let surface: Arc<dyn horizon_core::density::DensitySampler> =
        Arc::new(PreliminarySurfaceSampler { chunk_surface_level });
    compiled.with_replaced(AquiferField::SurfaceLevel, surface)
}

type HorizonAquifer = horizon_world::worldgen::aquifer::NoiseBasedAquifer<
    horizon_world::worldgen::aquifer::GlobalFluidPicker,
    horizon_core::random::XoroshiroPositionalRandom,
    SentinelBlockStates,
>;

/// Deterministic Fx-style hasher for [`AquiferCache`]'s
/// chunk keys: the hit path hashes `(graph_id, cx, cz)`
/// per block in the terrain fill, where the default
/// SipHash over three integers costs far more than the
/// lookup it feeds. One rotate/xor/multiply per field.
/// Deterministic (no per-map random keys) is safe here:
/// the cache is capped at `AQUIFER_CACHE_CHUNKS`
/// entries, so even crafted chunk coordinates can force
/// at most that many comparisons per lookup, and the
/// keys are engine/chunk integers, not attacker
/// strings. The unbounded column cache in
/// [`DensitySampler`] keeps the default hasher. Values
/// are unchanged: hash choice cannot change which
/// aquifer a key finds.
#[derive(Default)]
struct AquiferKeyHasher(u64);

impl AquiferKeyHasher {
    #[inline]
    fn mix(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value)
            .wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl std::hash::Hasher for AquiferKeyHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.mix(u64::from(byte));
        }
    }
    #[inline]
    fn write_u64(&mut self, value: u64) {
        self.mix(value);
    }
    #[inline]
    fn write_i64(&mut self, value: i64) {
        self.mix(value as u64);
    }
    #[inline]
    fn write_i32(&mut self, value: i32) {
        self.mix(i64::from(value) as u64);
    }
    #[inline]
    fn write_usize(&mut self, value: usize) {
        self.mix(value as u64);
    }
}

/// Per-chunk Horizon aquifers plus their shared sampler context.
/// Horizon's aquifer is volume-bound, so one instance is kept per
/// (engine graph, chunk column) over the full world height;
/// deterministic per seed, so chunk borders agree and a fresh
/// cache recomputes identical points/statuses. Keyed by the
/// engine's unique graph id, not the seed: two distinct
/// same-seed engines hold distinct compiled graphs, and neither
/// their aquifers nor the shared context may cross between
/// them. Bounded LRU: at most `AQUIFER_CACHE_CHUNKS`
/// chunk columns are kept; inserting past the cap evicts
/// only the least-recently-queried column (recompute is
/// exact), instead of the old clear-all that dropped every
/// cached aquifer on the 65th column.
pub struct AquiferCache {
    chunks: HashMap<
        (u64, i32, i32),
        HorizonAquifer,
        std::hash::BuildHasherDefault<AquiferKeyHasher>,
    >,
    /// Chunk keys in query-recency order (front = least
    /// recent), exactly the keys of `chunks`. Recency is
    /// updated only when the queried key switches -- the
    /// same switch that resets the shared context -- so
    /// per-block queries within one chunk pay nothing.
    order: VecDeque<(u64, i32, i32)>,
    context: horizon_core::density::SamplerContext,
    /// (graph id, cx, cz) the shared context's cached sampler
    /// results belong to. Horizon's contract is that cached
    /// results must not cross chunks or graphs (cache ids can
    /// refer to different functions in another compiled graph),
    /// so the context is reset whenever the queried key changes
    /// -- not only when a new chunk aquifer is inserted.
    context_key: Option<(u64, i32, i32)>,
}

/// Chunk columns kept by [`AquiferCache`] before LRU
/// eviction (see its doc).
const AQUIFER_CACHE_CHUNKS: usize = 64;

impl Default for AquiferCache {
    fn default() -> Self {
        Self {
            chunks: HashMap::default(),
            order: VecDeque::new(),
            context: horizon_core::density::SamplerContext::cached(),
            context_key: None,
        }
    }
}

impl AquiferCache {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn clear(&mut self) {
        self.chunks.clear();
        self.order.clear();
        self.context.reset();
        self.context_key = None;
    }
    /// Mark `key` most-recently-queried if it is cached.
    /// Called only on a queried-key switch, never per block.
    fn touch(&mut self, key: (u64, i32, i32)) {
        // Search from the back, not the front: recency
        // updates only on a chunk switch, and the common
        // switch alternates between the two most recently
        // queried columns, so the touched key sits near
        // the back -- a front scan compared nearly every
        // cached key (63 of 64 at the cap) to reach it.
        // `order` has no duplicates (insert/touch maintain
        // it), so `rposition` finds the same index
        // `position` did. The `contains_key` guard stays:
        // an uncached key (every switch into a
        // not-yet-generated chunk) must miss on one hash,
        // not scan the whole deque from either end.
        // Removing the one position shifts only the tail
        // after it, unlike `retain`.
        if self.chunks.contains_key(&key) {
            if let Some(pos) =
                self.order.iter().rposition(|k| *k == key)
            {
                self.order.remove(pos);
            }
            self.order.push_back(key);
        }
    }
    /// Evict least-recently-queried columns until one more
    /// insert fits under the cap.
    fn evict_to_fit(&mut self) {
        while self.chunks.len() >= AQUIFER_CACHE_CHUNKS {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.chunks.remove(&oldest);
        }
    }
    /// Aquifer cells whose jittered point has been drawn, across
    /// all cached chunk columns.
    pub fn cached_cells(&self) -> usize {
        self.chunks
            .values()
            .map(|aquifer| {
                aquifer
                    .cached_cells()
                    .filter(|(location, _)| *location != i64::MAX)
                    .count()
            })
            .sum()
    }
    pub fn cached_chunks(&self) -> usize {
        self.chunks.len()
    }
}

/// One Horizon aquifer query plus the global-fluid fallback
/// (see [`disabled_aquifer_result`]): samplers here are
/// infallible and the query is inside the volume by
/// construction; if Horizon ever errors, fall back to the
/// global fluid rather than panic mid-chunk-generation.
fn compute_aquifer(
    aquifer: &mut HorizonAquifer,
    context: &mut horizon_core::density::SamplerContext,
    x: i32,
    y: i32,
    z: i32,
    density: f64,
) -> AquiferResult {
    match aquifer.compute_substance(context, [x, y, z], density) {
        Ok(None) => AquiferResult {
            fluid: AquiferFluid::Solid,
            schedule_update: aquifer.should_schedule_fluid_update(),
        },
        Ok(Some(state)) => AquiferResult {
            fluid: fluid_of(state),
            schedule_update: aquifer.should_schedule_fluid_update(),
        },
        Err(_) => disabled_aquifer_result(x, y, z, density),
    }
}

impl DensityEngine {
    /// Vanilla `NoiseBasedAquifer.computeSubstance`, via the
    /// direct Horizon aquifer for the block's chunk column: what
    /// fills a block whose `final_density` is `density` (solid iff
    /// the result is [`AquiferFluid::Solid`]).
    pub fn aquifer_substance(
        &self,
        cache: &mut AquiferCache,
        x: i32,
        y: i32,
        z: i32,
        density: f64,
    ) -> AquiferResult {
        // Outside the volume Horizon's aquifer is bound to, the
        // global picker decides (direct DisabledAquifer call):
        // solid for positive density, else lava/air by height.
        if !(MIN_Y..=MAX_Y).contains(&y) {
            return disabled_aquifer_result(x, y, z, density);
        }
        // Arithmetic shift is floor division by 16 for every
        // i32, negative coordinates included -- exactly
        // `div_euclid(16)` without the division instruction
        // on this per-block path (pinned at the negative
        // chunk boundaries in tests).
        let key = (self.graph_id, x >> 4, z >> 4);
        if cache.context_key != Some(key) {
            cache.context.reset();
            cache.context_key = Some(key);
            // Chunk switch: the one place recency updates,
            // so the per-block path stays order-free.
            cache.touch(key);
        }
        // Hit path first, one hash lookup: this runs per
        // block in the terrain fill, and the former
        // `contains_key` + `get_mut` hashed the key twice
        // for every block of an already-cached chunk. The
        // second lookup below is miss-only (once per chunk
        // column, next to building its aquifer).
        if let Some(aquifer) = cache.chunks.get_mut(&key) {
            return compute_aquifer(aquifer, &mut cache.context, x, y, z, density);
        }
        cache.evict_to_fit();
        let volume = horizon_core::noise::DensityVolume::new(
            OVERWORLD.volume_size(),
            OVERWORLD.volume_origin(key.1, key.2),
            [1, 1, 1],
        )
        .expect("chunk aquifer volume is valid");
        let aquifer: HorizonAquifer =
            horizon_world::worldgen::aquifer::NoiseBasedAquifer::new(
                self.aquifer_samplers.clone(),
                global_picker(),
                aquifer_factory(self.seed),
                SentinelBlockStates,
                volume,
                &mut cache.context,
            )
            .expect("chunk aquifer grid is valid");
        cache.chunks.insert(key, aquifer);
        cache.order.push_back(key);
        let aquifer = cache
            .chunks
            .get_mut(&key)
            .expect("aquifer inserted above");
        compute_aquifer(aquifer, &mut cache.context, x, y, z, density)
    }
}

/// Shared per-seed engine (construction builds ~190 Perlin noises:
/// climate + jagged + cave stack + the graph blended-noise
/// node's 40 octaves).
pub fn density_for_seed(seed: i64) -> Arc<DensityEngine> {
    use dashmap::DashMap;
    use std::sync::OnceLock;
    static CACHE: OnceLock<DashMap<i64, Arc<DensityEngine>>> = OnceLock::new();
    let cache = CACHE.get_or_init(DashMap::new);
    if let Some(e) = cache.get(&seed) {
        return e.clone();
    }
    // Build outside the shard lock (construction is heavy and
    // must stay parallel across seeds), then publish through
    // the entry: a racing builder's engine is dropped
    // unpublished, so every caller for a seed shares the one
    // stored instance -- and with it one compiled graph, which
    // `AquiferCache` identity keying relies on. The previous
    // get-then-insert let the loser overwrite the winner, so
    // two live engines for one seed could both be handed out.
    let arc = Arc::new(DensityEngine::new(seed));
    (*cache.entry(seed).or_insert(arc)).clone()
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    #[test]
    fn spline_f32_ocean_and_extremes() {
        // Deep ocean: offset spline is flat -0.2222, factor 3.95,
        // jaggedness 0 (NOISE_RESEARCH.md section 8).
        let coords = [-0.8, 0.0, 0.0, 1.0];
        let offset = eval_spline_f32(OFFSET_NODES, OFFSET_ROOT, coords);
        assert!((offset - -0.2222).abs() < 1e-6, "offset {offset}");
        let factor = eval_spline_f32(FACTOR_NODES, FACTOR_ROOT, coords);
        assert!((factor - 3.95).abs() < 1e-6, "factor {factor}");
        let jagged = eval_spline_f32(JAGGEDNESS_NODES, JAGGEDNESS_ROOT, coords);
        assert_eq!(jagged, 0.0);
        // Mountain coords: jaggedness clearly positive, factor > 0.
        let coords = [0.5, -0.9, 0.0, 1.0];
        let jagged = eval_spline_f32(JAGGEDNESS_NODES, JAGGEDNESS_ROOT, coords);
        assert!(jagged > 0.3, "jaggedness {jagged}");
        assert!(eval_spline_f32(FACTOR_NODES, FACTOR_ROOT, coords) > 0.0);
    }

    #[test]
    fn bh_density_spline_json_nested_child_unwrapped_and_decodes() {
        // Regression (87-test cascade): a child spline point
        // value is the bare spline object, never the root
        // `{"type":"spline","spline":{..}}` wrapper -- the
        // decoder requires `coordinate` at that level.
        static PIN: &[(usize, &[(f64, f64, f64, i32)])] = &[
            (0, &[(-1.1, 0.0, 0.044, -1), (0.25, 0.0, 0.0, 1)]),
            (3, &[(-1.0, 0.5, -0.3, -1), (1.0, 0.007000001, 0.060000002, -1)]),
        ];
        assert_eq!(
            spline_json(PIN, 0),
            "{\"type\":\"spline\",\"spline\":{\"coordinate\":\
             \"velors:density/continents\",\"points\":[\
             {\"location\":-1.1,\"derivative\":0,\"value\":0.044},\
             {\"location\":0.25,\"derivative\":0,\"value\":\
             {\"coordinate\":\"velors:density/ridges_folded\",\
             \"points\":[\
             {\"location\":-1,\"derivative\":0.5,\"value\":-0.3},\
             {\"location\":1,\"derivative\":0.007000001,\
             \"value\":0.060000002}]}}]}}"
        );
        // All three vanilla tables decode through Horizon's
        // registry exactly as `build_cave_samplers` feeds
        // them (coordinate roots as constants here).
        use std::collections::BTreeMap;
        let mut densities: BTreeMap<String, String> = SPLINE_COORDINATE_REFS
            .iter()
            .map(|name| (name.to_string(), "0".to_string()))
            .collect();
        densities.insert(
            "velors:density/offset".to_string(),
            spline_json(OFFSET_NODES, OFFSET_ROOT),
        );
        densities.insert(
            "velors:density/factor".to_string(),
            spline_json(FACTOR_NODES, FACTOR_ROOT),
        );
        densities.insert(
            "velors:density/jaggedness".to_string(),
            spline_json(JAGGEDNESS_NODES, JAGGEDNESS_ROOT),
        );
        horizon_world::worldgen::density::DensityRegistry::from_json(
            &BTreeMap::new(),
            &densities,
        )
        .expect("terrain spline JSON decodes in Horizon registry");
    }

    #[test]
    fn spline_f32_close_to_f64_eval() {
        // The f32-exact form must track the existing f64 Hermite
        // evaluation closely everywhere; a big gap means a bug in
        // one of them, not a precision effect.
        for cont in [-1.0, -0.5, -0.16, 0.0, 0.25, 0.8] {
            for erosion in [-0.9, -0.4, 0.0, 0.45, 0.7] {
                for ridges in [-0.8f64, -0.1, 0.0, 0.3, 0.9] {
                    let folded = -3.0 * ((ridges.abs() - 0.6666667).abs() - 0.33333334);
                    let coords = [cont, erosion, ridges, folded];
                    for (nodes, root) in [
                        (OFFSET_NODES, OFFSET_ROOT),
                        (FACTOR_NODES, FACTOR_ROOT),
                        (JAGGEDNESS_NODES, JAGGEDNESS_ROOT),
                    ] {
                        let a = eval_spline_f32(nodes, root, coords);
                        let b = eval_spline(nodes, root, coords);
                        assert!((a - b).abs() < 1e-4, "{coords:?} f32 {a} f64 {b}");
                    }
                }
            }
        }
    }

    #[test]
    fn depth_gradient_and_slides() {
        let engine = DensityEngine::new(42);
        let col = engine.column(0, 0);
        // Depth is the Horizon root now: f32 graph vs the
        // f64 column offset.
        assert!((engine.depth(&col, -64) - (1.5 + col.offset)).abs() < 2e-5);
        assert!((engine.depth(&col, 320) - (-1.5 + col.offset)).abs() < 2e-5);
        let mut prev = f64::INFINITY;
        for y in (-64..=320).step_by(16) {
            let d = engine.depth(&col, y);
            assert!(d < prev, "depth not decreasing at {y}");
            prev = d;
        }
        assert_eq!(slide(-64, 10.0), 0.1171875);
        assert_eq!(slide(256, -10.0), -0.078125);
        assert_eq!(slide(100, 0.5), 0.5);
        assert_eq!(squeeze(0.0), 0.0);
        assert!(squeeze(10.0) < 0.5 && squeeze(-10.0) > -0.5);
    }

    #[test]
    fn blended_noise_deterministic_bounded_continuous() {
        let a = DensityEngine::new(12345);
        let b = DensityEngine::new(12345);
        let c = DensityEngine::new(54321);
        let mut differs = false;
        let mut mean_abs = 0.0;
        let mut n = 0;
        for x in (-64..64).step_by(7) {
            for y in [-40, 0, 63, 120] {
                for z in (-64..64).step_by(11) {
                    let v = a.base_3d_noise(x, y, z);
                    assert!(v.is_finite() && v.abs() < 1.5, "base_3d {v} at {x},{y},{z}");
                    assert_eq!(v, b.base_3d_noise(x, y, z));
                    if v != c.base_3d_noise(x, y, z) {
                        differs = true;
                    }
                    mean_abs += v.abs();
                    n += 1;
                }
            }
        }
        assert!(differs);
        mean_abs /= n as f64;
        assert!(mean_abs > 0.01, "base_3d suspiciously flat: {mean_abs}");
        // One-block steps are small relative to the value range.
        let v0 = a.base_3d_noise(10, 64, 10);
        let v1 = a.base_3d_noise(11, 64, 10);
        assert!((v0 - v1).abs() < 0.5, "{v0} -> {v1}");
    }

    #[test]
    fn sloped_cheese_sign_deep_vs_high() {
        let engine = DensityEngine::new(42);
        let col = engine.column(0, 0);
        assert!(col.factor > 0.0);
        assert!(engine.sloped_cheese(&col, -60) > 0.0);
        assert!(engine.sloped_cheese(&col, 300) < 0.0);
    }

    #[test]
    fn preliminary_surface_level_scan_properties() {
        for seed in [20261214, 42, 12345] {
            let engine = DensityEngine::new(seed);
            for (x, z) in [(0, 0), (13, -7), (-100, 55), (1000, -1000)] {
                let level = engine.preliminary_surface_level(x, z);
                assert!(level == i32::MAX || (MIN_Y..=320).contains(&level));
                if level != i32::MAX {
                    assert_eq!(level % 8, 0, "level {level} not a cell boundary");
                    let col = engine.column((x >> 2) << 2, (z >> 2) << 2);
                    assert!(
                        engine.initial_density_without_jaggedness(&col, level) > 0.390625,
                        "seed {seed} at {x},{z} level {level}"
                    );
                    if level < 320 {
                        assert!(
                            engine.initial_density_without_jaggedness(&col, level + 8)
                                <= 0.390625
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn final_density_corner_matches_direct() {
        // At a cell corner interpolation is the identity, so the
        // interpolated and direct Horizon roots must agree up
        // to f32 graph evaluation.
        let engine = DensityEngine::new(42);
        for (x, y, z) in [(0, 64, 0), (8, 0, -12), (-16, 128, 20), (4, -64, 4)] {
            let interp = engine.final_density(x, y, z);
            let direct = engine.final_density_direct(x, y, z);
            assert!((interp - direct).abs() < 2e-5, "{x},{y},{z}: {interp} vs {direct}");
        }
    }

    #[test]
    fn chunk_density_matches_point_sampler() {
        let engine = DensityEngine::new(20261214);
        let chunk = engine.chunk(0, 0);
        let mut sampler = engine.sampler();
        for (lx, y, lz) in [(0, 64, 0), (3, 63, 5), (15, -20, 15), (7, 100, 2), (1, -64, 1)] {
            let a = chunk.density(lx, y, lz);
            let b = sampler.final_density(lx, y, lz);
            assert!((a - b).abs() < 2e-5, "{lx},{y},{lz}: chunk {a} point {b}");
        }
        // Negative chunk coordinates align to the same global cells.
        let chunk = engine.chunk(-1, 2);
        let a = chunk.density(5, 70, 9);
        let b = sampler.final_density(-16 + 5, 70, 32 + 9);
        assert!((a - b).abs() < 2e-5, "neg chunk {a} vs {b}");
    }

    #[test]
    fn surface_heights_sane_for_bds_seeds() {
        // Origin biomes per TUNING_LOG.md: 20261214 snowy taiga,
        // 42 dark forest, 12345 ocean. Heights are the density
        // surface (pre surface-rules/features); ocean must sit below
        // sea level 63. The two land origins happen to sit in
        // cave-entrance carves (entrances ~= 0 there), so their
        // single-column heights are well below the regional mean
        // checked below.
        for (seed, lo, hi) in [(20261214, 30, 160), (42, 30, 140), (12345, -40, 62)] {
            let engine = DensityEngine::new(seed);
            let h = engine.surface_height(0, 0).expect("solid column");
            let prelim = engine.preliminary_surface_level(0, 0);
            eprintln!("seed {seed}: surface_height(0,0)={h} preliminary={prelim}");
            assert!((lo..=hi).contains(&h), "seed {seed} height {h}");
            // Preliminary level is designed to sit near/below the
            // real surface, never far above it.
            assert!(prelim <= h + 16, "seed {seed} prelim {prelim} height {h}");
            assert!(prelim >= h - 80, "seed {seed} prelim {prelim} height {h}");
        }
        // Regional mean surface height guards against a systematic
        // vertical shift (wrong offset constant, depth gradient or
        // slide) that single columns cannot distinguish from a cave
        // entrance. BDS spawn-area mean heights are 66-71
        // (TUNING_LOG.md); the origin region includes valleys/coast,
        // so it sits somewhat lower, and the ocean seed far lower.
        for (seed, lo, hi) in [(42, 52.0, 78.0), (12345, 20.0, 62.0)] {
            let engine = DensityEngine::new(seed);
            let (mut sum, mut n) = (0i64, 0i64);
            for cx in -1..=1 {
                for cz in -1..=1 {
                    let chunk = engine.chunk(cx, cz);
                    for lx in 0..16 {
                        for lz in 0..16 {
                            sum += chunk.surface_height(lx, lz).unwrap_or(MIN_Y) as i64;
                            n += 1;
                        }
                    }
                }
            }
            let mean = sum as f64 / n as f64;
            eprintln!("seed {seed}: 3x3-chunk mean surface height {mean:.1}");
            assert!((lo..=hi).contains(&mean), "seed {seed} mean height {mean}");
        }
    }

    #[test]
    fn bounded_surface_height_matches_brute_force() {
        // The volume-sampled column scan must never change the
        // result vs scalar-scanning every y from the top, incl.
        // mountain columns.
        for seed in [20261214, 42, 12345, -7] {
            let engine = DensityEngine::new(seed);
            let mut sampler = engine.sampler();
            for x in (-512..512).step_by(37) {
                for z in (-512..512).step_by(41) {
                    let fast = sampler.surface_height(x, z);
                    let brute = (MIN_Y..=MAX_Y).rev().find(|&y| {
                        sampler.final_density(x, y, z) > 0.0
                    });
                    assert_eq!(fast, brute, "seed {seed} at {x},{z}");
                }
            }
        }
    }

    #[test]
    fn bh_lane6_aquifer_substance() {
        let engine = DensityEngine::new(42);
        let mut cache = AquiferCache::new();
        // Positive density is always solid; deep air is lava.
        assert_eq!(engine.aquifer_substance(&mut cache, 0, 0, 0, 0.5).fluid,
                   AquiferFluid::Solid);
        assert_eq!(engine.aquifer_substance(&mut cache, 0, -60, 0, -0.5).fluid,
                   AquiferFluid::Lava);
        assert_eq!(engine.aquifer_substance(&mut cache, 3, -55, -2, -0.5).fluid,
                   AquiferFluid::Lava);
        // High above any fluid level: air.
        assert_eq!(engine.aquifer_substance(&mut cache, 0, 200, 0, -0.5).fluid,
                   AquiferFluid::Air);
        // Deterministic across fresh caches (chunk-border agreement)
        // and across engines with the same seed.
        let engine2 = DensityEngine::new(42);
        let mut cache2 = AquiferCache::new();
        let (mut water, mut air, mut lava, mut solid) = (0, 0, 0, 0);
        let mut sampler = engine.sampler();
        for x in (-64..64).step_by(3) {
            for z in (-64..64).step_by(3) {
                for y in (-52..56).step_by(4) {
                    let d = sampler.final_density(x, y, z);
                    if d > 0.0 {
                        continue;
                    }
                    let r = engine.aquifer_substance(&mut cache, x, y, z, d);
                    let r2 = engine2.aquifer_substance(&mut cache2, x, y, z, d);
                    assert_eq!(r, r2, "aquifer differs at {x},{y},{z}");
                    match r.fluid {
                        AquiferFluid::Water => water += 1,
                        AquiferFluid::Air => air += 1,
                        AquiferFluid::Lava => lava += 1,
                        AquiferFluid::Solid => solid += 1,
                    }
                }
            }
        }
        eprintln!("aquifer seed42 cave-air: water={water} air={air} lava={lava} solid={solid}");
        // Underground cave air is mostly dry with real aquifer
        // water pockets, not the old all-water-below-sea-level fill.
        assert!(air > water, "air {air} water {water}");
        assert!(water > 0, "no aquifer water found");
        assert!(cache.cached_cells() > 0);
    }

    #[test]
    fn chunk_solid_fractions_sane() {
        let engine = DensityEngine::new(42);
        let chunk = engine.chunk(0, 0);
        let fraction = |y: i32| {
            let mut solid = 0;
            for lx in 0..16 {
                for lz in 0..16 {
                    if chunk.is_solid(lx, y, lz) {
                        solid += 1;
                    }
                }
            }
            solid as f64 / 256.0
        };
        // Deep underground mostly solid (density caves carve some),
        // high sky mostly air, bedrock slide solid at the bottom.
        assert!(fraction(-60) > 0.9, "y=-60 {}", fraction(-60));
        assert!(fraction(0) > 0.5, "y=0 {}", fraction(0));
        assert!(fraction(200) < 0.1, "y=200 {}", fraction(200));
        assert!(fraction(319) == 0.0);
    }

    #[test]
    fn bh_density_aquifer_samplers_match_local_noises() {
        // The Horizon-compiled aquifer roots (DensityRegistry +
        // AquiferConfig, legacy normalization) must reproduce the
        // old local NormalNoise stack at the vanilla scales.
        use horizon_world::worldgen::aquifer::AquiferField;
        let engine = DensityEngine::new(42);
        let splitter = Xoroshiro::from_seed(42).splitter();
        let cases = [
            (AquiferField::Barrier,
             normal_noise(&splitter, "aquifer_barrier", -3, &[1.0]), 0.5),
            (AquiferField::Floodedness,
             normal_noise(&splitter, "aquifer_fluid_level_floodedness",
                          -7, &[1.0, 1.0, 0.0]), 0.67),
            (AquiferField::Spread,
             normal_noise(&splitter, "aquifer_fluid_level_spread",
                          -5, &[1.0, 1.0, 0.0]), 0.714),
            (AquiferField::Lava,
             normal_noise(&splitter, "aquifer_lava", -1, &[1.0, 1.0]), 1.0),
        ];
        let mut context = horizon_core::density::SamplerContext::cached();
        for (field, noise, y_scale) in &cases {
            for pos in [[0, 0, 0], [13, -40, -7], [-100, 55, 33], [1000, -60, -1000]] {
                let sampled = engine
                    .aquifer_samplers
                    .get(*field)
                    .sample_value(&mut context, pos)
                    .unwrap() as f64;
                let expected = noise.get(
                    pos[0] as f64,
                    pos[1] as f64 * y_scale,
                    pos[2] as f64,
                );
                assert!(
                    (sampled - expected).abs() < 1e-6,
                    "{field:?} at {pos:?}: horizon {sampled} local {expected}"
                );
            }
        }
        // 1.21 has no exclusion field: constant 0 (never excludes).
        assert_eq!(
            engine
                .aquifer_samplers
                .get(AquiferField::Exclusion)
                .sample_value(&mut context, [0, 0, 0])
                .unwrap(),
            0.0
        );
        // Surface root is this engine's preliminary surface level.
        for (x, z) in [(0, 0), (13, -7), (-100, 55)] {
            let sampled = engine
                .aquifer_samplers
                .get(AquiferField::SurfaceLevel)
                .sample_value(&mut context, [x, 0, z])
                .unwrap();
            assert_eq!(
                sampled,
                engine.preliminary_surface_level(x, z).min(320) as f32,
                "surface level at {x},{z}"
            );
        }
    }

    #[test]
    fn bh_density_aquifer_factory_matches_local_splitter() {
        // Cell jitter draws from Horizon's xoroshiro factory chain
        // must equal the old local Splitter chain, cell for cell.
        use horizon_core::random::{PositionalRandom as _, RandomSource as _};
        for seed in [42i64, 20261214, -7179544617146600325] {
            let local = Xoroshiro::from_seed(seed)
                .splitter()
                .split_string("minecraft:aquifer")
                .splitter();
            let horizon = aquifer_factory(seed);
            for cell in [(0, 0, 0), (3, -5, -2), (-17, 26, 9), (1000, -7, -1000)] {
                let mut a = local.at(cell.0, cell.1, cell.2);
                let mut b = horizon.at(horizon_core::position::BlockPos::new(
                    cell.0, cell.1, cell.2,
                ));
                assert_eq!(a.next_bounded(10), b.next_int_bound(10).unwrap());
                assert_eq!(a.next_bounded(9), b.next_int_bound(9).unwrap());
                assert_eq!(a.next_bounded(10), b.next_int_bound(10).unwrap());
            }
        }
    }

    #[test]
    fn bh_density_aquifer_chunk_cache_and_global_edges() {
        let engine = DensityEngine::new(42);
        let mut cache = AquiferCache::new();
        // Out-of-volume queries take the one
        // `disabled_aquifer_result` global path (the same
        // owner the Horizon-error fallback calls): full
        // result pinned, fluid and schedule flag alike.
        // Zero and NaN density call the picker, as vanilla
        // does; only positive density keeps the solid.
        for (y, density, fluid) in [
            (MAX_Y + 80, -1.0, AquiferFluid::Air),
            (MAX_Y + 80, 0.0, AquiferFluid::Air),
            (MAX_Y + 80, f64::NAN, AquiferFluid::Air),
            (MIN_Y - 40, -1.0, AquiferFluid::Lava),
            (MIN_Y - 40, 0.0, AquiferFluid::Lava),
            (MAX_Y + 80, 0.5, AquiferFluid::Solid),
            (MIN_Y - 40, 0.5, AquiferFluid::Solid),
        ] {
            assert_eq!(
                engine.aquifer_substance(&mut cache, 0, y, 0, density),
                AquiferResult {
                    fluid,
                    schedule_update: false,
                },
                "global path at y={y} density={density}"
            );
            assert_eq!(
                disabled_aquifer_result(0, y, 0, density),
                AquiferResult {
                    fluid,
                    schedule_update: false,
                },
                "disabled owner at y={y} density={density}"
            );
        }
        assert_eq!(cache.cached_chunks(), 0);
        // In-volume queries build one Horizon aquifer per chunk
        // column and reuse it.
        let _ = engine.aquifer_substance(&mut cache, 1, 0, 1, -1.0);
        let _ = engine.aquifer_substance(&mut cache, 15, -30, 15, -1.0);
        assert_eq!(cache.cached_chunks(), 1);
        assert!(cache.cached_cells() > 0);
        let _ = engine.aquifer_substance(&mut cache, 16, 0, 1, -1.0);
        assert_eq!(cache.cached_chunks(), 2);
        cache.clear();
        assert_eq!(cache.cached_chunks(), 0);
        assert_eq!(cache.cached_cells(), 0);
    }

    #[test]
    fn bh_density_blended_noise_matches_local_stacks() {
        // The Horizon FbmSet must reproduce the deleted local
        // stack_sum form (same stream order, same amplitudes:
        // limit 2^i/65536, main alpha (m/10+1)/2), up to f32
        // accumulation inside Horizon's NoiseStack.
        use crate::vanilla_noise::ImprovedNoise;
        fn wrap(x: f64) -> f64 {
            if (-16777216.0..16777216.0).contains(&x) {
                x
            } else {
                x - (x / 33554432.0 + 0.5).floor() * 33554432.0
            }
        }
        fn stack_sum(octaves: &[ImprovedNoise], x: f64, y: f64, z: f64, smear: f64) -> f64 {
            let mut sum = 0.0;
            let mut pow = 1.0;
            for octave in octaves {
                sum += octave.get_smeared(
                    wrap(x * pow),
                    wrap(y * pow),
                    wrap(z * pow),
                    smear * pow,
                    y * pow,
                ) / pow;
                pow *= 0.5;
            }
            sum
        }
        for seed in [42i64, 20261214, -7179544617146600325] {
            let splitter = Xoroshiro::from_seed(seed).splitter();
            let mut stream = splitter.split_string("minecraft:terrain");
            let build = |stream: &mut Xoroshiro, count: usize| {
                (0..count).map(|_| ImprovedNoise::new(stream)).collect::<Vec<_>>()
            };
            let min_limit = build(&mut stream, 16);
            let max_limit = build(&mut stream, 16);
            let main = build(&mut stream, 8);
            let engine = DensityEngine::new(seed);
            for x in (-256..256).step_by(37) {
                for y in [-60, -20, 0, 63, 120, 250] {
                    for z in (-256..256).step_by(41) {
                        let (lx, ly, lz) = (
                            x as f64 * 684.412 * 0.25,
                            y as f64 * 684.412 * 0.125,
                            z as f64 * 684.412 * 0.25,
                        );
                        let limit_smear = 684.412 * 0.125 * 8.0;
                        let main_value = stack_sum(
                            &main, lx / 80.0, ly / 160.0, lz / 80.0, limit_smear / 160.0);
                        let factor = (main_value / 10.0 + 1.0) / 2.0;
                        let expected = if factor >= 1.0 {
                            stack_sum(&max_limit, lx, ly, lz, limit_smear) / 512.0 / 128.0
                        } else if factor <= 0.0 {
                            stack_sum(&min_limit, lx, ly, lz, limit_smear) / 512.0 / 128.0
                        } else {
                            lerp(
                                factor,
                                stack_sum(&min_limit, lx, ly, lz, limit_smear) / 512.0,
                                stack_sum(&max_limit, lx, ly, lz, limit_smear) / 512.0,
                            ) / 128.0
                        };
                        let actual = engine.base_3d_noise(x, y, z);
                        assert!(
                            (actual - expected).abs() < 2e-5,
                            "seed {seed} at {x},{y},{z}: horizon {actual} local {expected}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn bh_density_chunk_matches_sampler_in_negative_band() {
        // ChunkDensity (volume-sampled Horizon final root) must
        // match the point sampler (scalar-sampled same root) as
        // a value, not just in sign: slightly-negative main
        // density is where the noodle term can be the min, and
        // the aquifer barrier-pressure test consumes that
        // magnitude. Volume and scalar interpolation are
        // distinct f32 paths in Horizon, hence the tolerance.
        for seed in [42i64, 20261214] {
            let engine = DensityEngine::new(seed);
            let mut sampler = engine.sampler();
            let mut negative_band = 0usize;
            for (cx, cz) in [(0, 0), (-3, 5)] {
                let chunk = engine.chunk(cx, cz);
                for lx in 0..16 {
                    for lz in 0..16 {
                        for y in (MIN_Y..=MAX_Y).step_by(4) {
                            let a = chunk.density(lx, y, lz);
                            let b = sampler.final_density(cx * 16 + lx, y, cz * 16 + lz);
                            if (-0.16..0.0).contains(&b) {
                                negative_band += 1;
                            }
                            assert!(
                                (a - b).abs() < 2e-5,
                                "seed {seed} chunk {cx},{cz} at {lx},{y},{lz}: {a} vs {b}"
                            );
                        }
                    }
                }
            }
            assert!(negative_band > 0, "seed {seed}: negative band never sampled");
        }
    }

    #[test]
    fn bh_density_cave_roots_match_local_trees() {
        // The Horizon-compiled cave roots must reproduce the
        // deleted local f64 trees (reconstructed here from the
        // vanilla_noise wrapper, itself Horizon underneath) up
        // to Horizon's f32 graph evaluation.
        for seed in [42i64, 20261214, -7179544617146600325] {
            let engine = DensityEngine::new(seed);
            let splitter = Xoroshiro::from_seed(seed).splitter();
            let n = |name: &str, first_octave: i32, amps: &[f64]| {
                normal_noise(&splitter, name, first_octave, amps)
            };
            let cave_layer = n("cave_layer", -8, &[1.0]);
            let cave_cheese = n(
                "cave_cheese", -8, &[0.5, 1.0, 2.0, 1.0, 2.0, 1.0, 0.0, 2.0, 0.0]);
            let cave_entrance = n("cave_entrance", -7, &[0.4, 0.5, 1.0]);
            let spag1 = n("spaghetti_3d_1", -7, &[1.0]);
            let spag2 = n("spaghetti_3d_2", -7, &[1.0]);
            let rarity = n("spaghetti_3d_rarity", -11, &[1.0]);
            let spag_thickness = n("spaghetti_3d_thickness", -8, &[1.0]);
            let spag_2d = n("spaghetti_2d", -7, &[1.0]);
            let spag_2d_mod = n("spaghetti_2d_modulator", -11, &[1.0]);
            let spag_2d_elev = n("spaghetti_2d_elevation", -8, &[1.0]);
            let spag_2d_thick = n("spaghetti_2d_thickness", -11, &[1.0]);
            let rough = n("spaghetti_roughness", -5, &[1.0]);
            let rough_mod = n("spaghetti_roughness_modulator", -8, &[1.0]);
            let pillar = n("pillar", -7, &[1.0, 1.0]);
            let pillar_rareness = n("pillar_rareness", -8, &[1.0]);
            let pillar_thickness = n("pillar_thickness", -8, &[1.0]);
            let noodle = n("noodle", -8, &[1.0]);
            let noodle_thickness = n("noodle_thickness", -8, &[1.0]);
            let noodle_a = n("noodle_ridge_a", -7, &[1.0]);
            let noodle_b = n("noodle_ridge_b", -7, &[1.0]);
            // Jagged noise: Horizon's direct NoiseStack (the
            // graph's jagged root uses the same construction)
            // is bit-identical to the wrapper.
            let jagged = n("jagged", -16, &[1.0; 16]);
            let jagged_horizon =
                horizon_normal_noise(&splitter, "jagged", -16, &[1.0; 16]);
            for (x, y, z) in [
                (0, 0, 0), (13, -40, -7), (-100, 55, 33),
                (1000, -60, -1000), (-37, 120, 91), (64, -59, -64),
            ] {
                let (xf, yf, zf) = (x as f64, y as f64, z as f64);
                assert_eq!(nz(&jagged_horizon, xf, yf, zf), jagged.get(xf, yf, zf));
                let roughness = (rough_mod.get(xf, yf, zf) * -0.05 + -0.05)
                    * (rough.get(xf, yf, zf).abs() + -0.4);
                let entrance = cave_entrance.get(xf * 0.75, yf * 0.5, zf * 0.75)
                    + 0.37
                    + gradient_y(y, -10, 30, 0.3, 0.0);
                let r = rarity.get(xf * 2.0, yf, zf * 2.0);
                let (scale, mult) = if r < -0.5 {
                    (1.3333333333333333, 0.75)
                } else if r < 0.0 {
                    (1.0, 1.0)
                } else if r < 0.5 {
                    (0.6666666666666666, 1.5)
                } else {
                    (0.5, 2.0)
                };
                let thickness =
                    spag_thickness.get(xf, yf, zf) * -0.011500001 + -0.0765;
                let caves = roughness
                    + clamp(
                        (spag1.get(xf * scale, yf * scale, zf * scale) * mult)
                            .abs()
                            .max(
                                (spag2.get(xf * scale, yf * scale, zf * scale)
                                    * mult)
                                    .abs(),
                            )
                            + thickness,
                        -1.0,
                        1.0,
                    );
                let entrances = entrance.min(caves);
                let thickness_mod =
                    spag_2d_thick.get(xf * 2.0, yf, zf * 2.0) * -0.34999996 + -0.95;
                let m = spag_2d_mod.get(xf * 2.0, yf, zf * 2.0);
                let (scale2, mult2) = if m < -0.75 {
                    (2.0, 0.5)
                } else if m < -0.5 {
                    (1.3333333333333333, 0.75)
                } else if m < 0.5 {
                    (1.0, 1.0)
                } else if m < 0.75 {
                    (0.5, 2.0)
                } else {
                    (0.3333333333333333, 3.0)
                };
                let ridge = (spag_2d.get(xf * scale2, yf * scale2, zf * scale2)
                    * mult2)
                    .abs()
                    + thickness_mod * 0.083;
                let elevation = spag_2d_elev.get(xf, 0.0, zf) * 8.0;
                let band =
                    (elevation + gradient_y(y, -64, 320, 8.0, -40.0)).abs()
                        + thickness_mod;
                let spaghetti_2d = clamp(ridge.max(band * band * band), -1.0, 1.0);
                let pillars = (pillar.get(xf * 25.0, yf * 0.3, zf * 25.0) * 2.0
                    + (pillar_rareness.get(xf, yf, zf) * -1.0 + -1.0))
                    * {
                        let t = pillar_thickness.get(xf, yf, zf) * 0.55 + 0.55;
                        t * t * t
                    };
                let layer = cave_layer.get(xf, yf * 8.0, zf);
                let cheese_base = 4.0 * layer * layer
                    + clamp(
                        cave_cheese.get(xf, yf * 0.6666666666666666, zf) + 0.27,
                        -1.0,
                        1.0,
                    );
                let s = 2.6666666666666665;
                let noodle_parts = [
                    noodle.get(xf, yf, zf),
                    noodle_thickness.get(xf, yf, zf) * -0.025 + -0.075,
                    noodle_a.get(xf * s, yf * s, zf * s),
                    noodle_b.get(xf * s, yf * s, zf * s),
                ];
                let cases = [
                    ("roughness", engine.spaghetti_roughness(x, y, z), roughness),
                    ("entrances", engine.cave_entrances(x, y, z), entrances),
                    ("spaghetti_2d", engine.spaghetti_2d(x, y, z), spaghetti_2d),
                    ("pillars", engine.cave_pillars(x, y, z), pillars),
                    (
                        "cheese_base",
                        sample_root(&engine.caves.cheese_base, x, y, z),
                        cheese_base,
                    ),
                ];
                for (name, actual, expected) in cases {
                    assert!(
                        (actual - expected).abs() < 2e-5,
                        "seed {seed} {name} at {x},{y},{z}: \
                         horizon {actual} local {expected}"
                    );
                }
                for (actual, expected) in
                    engine.noodle_parts_at(x, y, z).iter().zip(noodle_parts)
                {
                    assert!(
                        (actual - expected).abs() < 2e-5,
                        "seed {seed} noodle at {x},{y},{z}: \
                         horizon {actual} local {expected}"
                    );
                }
            }
        }
    }

    #[test]
    fn bh_density_final_roots_match_local_composition() {
        // The Horizon-compiled final composition (climate and
        // spline roots, depth/sloped-cheese, core range-choice,
        // slides, squeeze head, noodle recombination) must
        // reproduce the deleted local f64 composition,
        // reconstructed here from the per-column values and
        // the cave roots, up to Horizon's f32 graph evaluation.
        // Positions span the slide bands, the noodle y gate
        // edges and underground cheese.
        for seed in [42i64, 20261214, -7179544617146600325] {
            let engine = DensityEngine::new(seed);
            for (x, y, z) in [
                (0, 64, 0),
                (13, -40, -7),
                (-100, 55, 33),
                (1000, -60, -1000),
                (-37, 120, 91),
                (64, -64, -64),
                (8, 320, -12),
                (-16, 248, 20),
                (4, -59, 4),
            ] {
                let col = engine.column(x, z);
                let depth = gradient_y(y, -64, 320, 1.5, -1.5) + col.offset;
                let quarter = |v: f64| if v < 0.0 { v / 4.0 } else { v };
                let sloped = 4.0
                    * quarter((depth + col.jagged_term) * col.factor)
                    + engine.base_3d_noise(x, y, z);
                let core = if in_range(sloped, -1000000.0, 1.5625) {
                    sloped.min(5.0 * engine.cave_entrances(x, y, z))
                } else {
                    let cheese = sample_root(&engine.caves.cheese_base, x, y, z)
                        + clamp(1.5 - 0.64 * sloped, 0.0, 0.5);
                    let carved = cheese
                        .min(engine.cave_entrances(x, y, z))
                        .min(
                            engine.spaghetti_2d(x, y, z)
                                + engine.spaghetti_roughness(x, y, z),
                        );
                    let pillars = engine.cave_pillars(x, y, z);
                    let pillars = if in_range(pillars, -1000000.0, 0.03) {
                        -1000000.0
                    } else {
                        pillars
                    };
                    carved.max(pillars)
                };
                let core = slide(y, core);
                let initial = slide(
                    y,
                    clamp(
                        -0.703125 + 4.0 * quarter(depth * col.factor),
                        -64.0,
                        64.0,
                    ),
                );
                let [gate, thickness, ridge_a, ridge_b] =
                    engine.noodle_parts_at(x, y, z);
                let noodle = if in_range(gate, -1000000.0, 0.0) {
                    64.0
                } else {
                    thickness + ridge_a.abs().max(ridge_b.abs()) * 1.5
                };
                let direct = squeeze(0.64 * core).min(noodle);
                let cases = [
                    ("depth", engine.depth(&col, y), depth),
                    ("sloped_cheese", engine.sloped_cheese(&col, y), sloped),
                    ("core", engine.core_density(&col, y), core),
                    (
                        "initial_density",
                        engine.initial_density_without_jaggedness(&col, y),
                        initial,
                    ),
                    (
                        "final_density_direct",
                        engine.final_density_direct(x, y, z),
                        direct,
                    ),
                ];
                for (name, actual, expected) in cases {
                    assert!(
                        (actual - expected).abs() < 2e-4,
                        "seed {seed} {name} at {x},{y},{z}: \
                         horizon {actual} local {expected}"
                    );
                }
            }
        }
    }

    #[test]
    fn bh_density_beardifier_is_horizon_graph_node() {
        // A bound Horizon Beardifier (one rigid beard-box piece)
        // must move final_density through the graph's
        // `minecraft:beardifier` node -- point sampler and chunk
        // volume alike -- by exactly the vendored sampler's own
        // value, and unbound sampling keeps the 0.0 fallback.
        use horizon_core::density::DensitySampler as _;
        let engine = DensityEngine::new(42);
        let piece = RigidPiece {
            bounds: StructureBounds::new([0, 60, 0], [4, 64, 4]).unwrap(),
            adjustment: TerrainAdjustment::BeardBox,
            ground_level_delta: 0,
        };
        let beardifier = Arc::new(Beardifier::new(
            vec![piece],
            Vec::new(),
            StructureBounds::new([-12, 48, -12], [16, 76, 16]),
        ));
        let (x, y, z) = (2, 58, 2);
        let expected = f64::from(
            beardifier
                .sample_value(
                    &mut horizon_core::density::SamplerContext::default(),
                    [x, y, z],
                )
                .unwrap(),
        );
        assert!(expected != 0.0, "piece must beard at {x},{y},{z}");
        let plain = engine.sampler().final_density(x, y, z);
        let mut bound = engine.sampler_with_beardifier(Some(beardifier.clone()));
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        // Clearing caches must not drop the binding.
        bound.clear();
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        bound.set_beardifier(None);
        assert!((bound.final_density(x, y, z) - plain).abs() < 2e-4);
        let chunk = engine.chunk_with_beardifier(0, 0, Some(beardifier));
        let plain_chunk = engine.chunk(0, 0);
        assert!(
            (chunk.density(x, y, z) - plain_chunk.density(x, y, z) - expected).abs()
                < 2e-4
        );
        // Column values are the graph roots themselves.
        let col = engine.column(x, z);
        assert_eq!(col.offset, sample_root(&engine.caves.offset, x, 0, z));
        assert_eq!(
            col.jagged_term,
            sample_root(&engine.caves.jagged_term, x, 0, z)
        );
    }

    #[test]
    fn bh_density_aquifer_cache_context_isolation() {
        // Alternating between cached chunks of two seeds through
        // one AquiferCache must give the same results as isolated
        // caches: the shared Horizon SamplerContext is reset on
        // every (graph, chunk) switch, so no cached sampler value
        // crosses graphs. Positions span several chunk columns
        // and the aquifer band; density -0.5 forces the
        // barrier-pressure path to sample the aquifer noises.
        let a = DensityEngine::new(42);
        let b = DensityEngine::new(20261214);
        let mut positions = Vec::new();
        for x in (-32..32).step_by(7) {
            for z in (-32..32).step_by(9) {
                for y in (-52..56).step_by(8) {
                    positions.push((x, y, z));
                }
            }
        }
        let mut shared = AquiferCache::new();
        let mut interleaved_a = Vec::new();
        let mut interleaved_b = Vec::new();
        for &(x, y, z) in &positions {
            interleaved_a.push(a.aquifer_substance(&mut shared, x, y, z, -0.5));
            interleaved_b.push(b.aquifer_substance(&mut shared, x, y, z, -0.5));
        }
        assert!(shared.cached_chunks() > 2);
        for (engine, interleaved) in [(&a, interleaved_a), (&b, interleaved_b)] {
            let mut isolated = AquiferCache::new();
            for (i, &(x, y, z)) in positions.iter().enumerate() {
                assert_eq!(
                    engine.aquifer_substance(&mut isolated, x, y, z, -0.5),
                    interleaved[i],
                    "seed {} at {x},{y},{z}",
                    engine.seed()
                );
            }
        }
    }

    #[test]
    fn live48_settings_and_router_are_the_density_authorities() {
        // Settings: public names and grid geometry are OVERWORLD's.
        assert_eq!((MIN_Y, MAX_Y, OVERWORLD.grid_height()), (-64, 319, 384));
        assert_eq!(OVERWORLD.grid_len(), 16 * OVERWORLD.grid_height() * 16);
        assert_eq!(
            OVERWORLD.volume_size(),
            [16, OVERWORLD.grid_height() as i32, 16]
        );
        // Router JSON geometry must agree with settings/cell:
        // a drifted bound or cell height would silently change
        // the preliminary scan's probe set (wave5 audit).
        let json = crate::live48::router::BEDROCK_OVERWORLD_ROUTER_JSON;
        assert!(json.contains(&format!(
            "\"upper_bound\": {}",
            OVERWORLD.exclusive_top()
        )));
        assert!(json.contains(&format!("\"lower_bound\": {MIN_Y}")));
        assert!(json.contains(&format!("\"cell_height\": {CELL_Y}")));
        // Router: temperature/vegetation roots reproduce the
        // live vanilla_noise::Climate values they were sourced
        // from -- no invented data, no silent zero. (Wave5
        // deleted the cloned CaveSamplers fields, so there is
        // no second Arc left to ptr-compare against.)
        let engine = DensityEngine::new(42);
        let climate = crate::vanilla_noise::Climate::new(42);
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            let [temp, humid, cont, erosion, ridges] = climate.sample(x, z);
            assert!((engine.climate(x, z)[0] - temp).abs() < 1e-5,
                "temperature at {x},{z}");
            assert!((engine.climate(x, z)[1] - humid).abs() < 1e-5,
                "vegetation at {x},{z}");
            let col = engine.column(x, z);
            assert!((col.continents - cont).abs() < 1e-5, "continents {x},{z}");
            assert!((col.erosion - erosion).abs() < 1e-5, "erosion {x},{z}");
            assert!((col.ridges - ridges).abs() < 1e-5, "ridges {x},{z}");
            // Temperature/vegetation wiring: the production
            // column carries the router roots (same values as
            // `climate()` and the live Climate sample),
            // and `climate()` is the five-root drop-in shape
            // in Climate::sample order.
            assert!((col.temperature - temp).abs() < 1e-5,
                "column temperature at {x},{z}");
            assert!((col.vegetation - humid).abs() < 1e-5,
                "column vegetation at {x},{z}");
            assert!((col.temperature - engine.climate(x, z)[0]).abs() < 1e-6,
                "column vs climate temperature at {x},{z}");
            assert!((col.vegetation - engine.climate(x, z)[1]).abs() < 1e-6,
                "column vs climate vegetation at {x},{z}");
            let routed = engine.climate(x, z);
            for (axis, (a, e)) in routed
                .iter()
                .zip([temp, humid, cont, erosion, ridges])
                .enumerate()
            {
                assert!((a - e).abs() < 1e-5,
                    "climate axis {axis} at {x},{z}: router {a} vs live {e}");
            }
            // offset_at is the same root column() samples:
            // bit-identical, so the cave-biome caller can drop
            // the nine discarded column roots with no value
            // change (and no climate-authority switch).
            assert_eq!(engine.offset_at(x, z), col.offset);
        }
    }

    #[test]
    fn wave5_router_preliminary_matches_manual_scan() {
        // Router chunk_surface_level vs the deleted local loop,
        // reconstructed over the initial_density root: same
        // quart snap, probe set 320..-64 step 8, threshold.
        for seed in [20261214, 42, 12345, -7179544617146600325] {
            let engine = DensityEngine::new(seed);
            for (x, z) in [(0, 0), (13, -7), (-100, 55), (1000, -1000), (-1, -1)] {
                let (qx, qz) = ((x >> 2) << 2, (z >> 2) << 2);
                let col = engine.column(qx, qz);
                // Slide endpoints: a real hit at MIN_Y (or the
                // 320 probe) is impossible, so the router root's
                // -64 "none" loses nothing (wave5 header).
                let bottom = engine.initial_density_without_jaggedness(&col, MIN_Y);
                assert!((bottom - 0.1171875).abs() < 1e-6, "seed {seed} {x},{z}: {bottom}");
                let top = engine
                    .initial_density_without_jaggedness(&col, OVERWORLD.exclusive_top());
                assert!((top - -0.078125).abs() < 1e-6, "seed {seed} {x},{z}: {top}");
                let mut manual = i32::MAX;
                let mut y = OVERWORLD.exclusive_top();
                while y >= MIN_Y {
                    if engine.initial_density_without_jaggedness(&col, y) > 0.390625 {
                        manual = y;
                        break;
                    }
                    y -= CELL_Y;
                }
                assert_eq!(
                    engine.preliminary_surface_level(x, z),
                    manual,
                    "seed {seed} at {x},{z}"
                );
                assert_eq!(
                    engine.preliminary_surface_level(col.x, col.z),
                    manual
                );
            }
        }
    }

    #[test]
    fn wave5_router_climate_sampler_quantized_agreement() {
        // BDS-gated plan step 1 (header): self-consistency only,
        // NOT BDS proof and NOT a production switch. Router
        // climate_sampler at quart positions vs the live
        // vanilla_noise::Climate at the quart origin plus this
        // engine's depth root at the quart y, quantized x10000
        // as Horizon's TargetPoint does.
        let engine = DensityEngine::new(42);
        let climate = crate::vanilla_noise::Climate::new(42);
        let sampler = engine.router().climate_sampler();
        let mut context = horizon_core::density::SamplerContext::cached();
        for quart in [[0, 16, 0], [9, -8, -23], [-128, 4, 256], [250, 64, -250]] {
            let target = sampler.sample(&mut context, quart).unwrap();
            let [temp, humid, cont, erosion, ridges] =
                climate.sample(quart[0] << 2, quart[2] << 2);
            let col = engine.column(quart[0] << 2, quart[2] << 2);
            let depth = engine.depth(&col, quart[1] << 2);
            let expected = [temp, humid, cont, erosion, depth, ridges];
            let actual = [
                target.temperature,
                target.humidity,
                target.continentalness,
                target.erosion,
                target.depth,
                target.weirdness,
            ];
            for (axis, (a, e)) in actual.iter().zip(expected).enumerate() {
                let quantized = (e as f32 * 10_000.0) as i64;
                assert!(
                    (*a - quantized).abs() <= 1,
                    "quart {quart:?} axis {axis}: router {a} vs live {quantized}"
                );
            }
        }
    }

    #[test]
    fn bh_density_aquifer_cache_keys_on_graph_not_seed() {
        // Two distinct engines with the SAME seed hold distinct
        // compiled graphs: alternating them through one cache
        // must keep separate chunk aquifers (and reset the
        // shared context on every switch), where the old
        // seed keying silently shared both across graphs.
        // Values stay identical (same seed, deterministic);
        // the cached-chunk count is what pins the isolation.
        let a = DensityEngine::new(42);
        let b = DensityEngine::new(42);
        assert_ne!(a.graph_id, b.graph_id);
        let mut shared = AquiferCache::new();
        let ra = a.aquifer_substance(&mut shared, 1, 0, 1, -0.5);
        let rb = b.aquifer_substance(&mut shared, 1, 0, 1, -0.5);
        assert_eq!(ra, rb);
        assert_eq!(shared.cached_chunks(), 2);
        // Re-querying the first engine reuses its own aquifer,
        // not the second engine's.
        assert_eq!(a.aquifer_substance(&mut shared, 2, -20, 2, -0.5),
                   a.aquifer_substance(&mut AquiferCache::new(), 2, -20, 2, -0.5));
        assert_eq!(shared.cached_chunks(), 2);
    }

    #[test]
    fn bh_density_for_seed_publishes_one_instance() {
        // Every caller for a seed gets the one stored engine
        // (entry publication), never a racing duplicate.
        let a = density_for_seed(987_654_321);
        let b = density_for_seed(987_654_321);
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!(a.seed(), 987_654_321);
    }

    #[test]
    fn bh_density_for_seed_race_publishes_one_instance() {
        // The race the entry publication guards, exercised
        // for real (DENSITY_VERIFY test gap: the sequential
        // test above cannot pin it). Concurrent first callers
        // for a fresh seed all miss the cache, build in
        // parallel outside the shard lock, then race to
        // publish; every loser must be dropped unpublished
        // and every caller must get the one stored instance.
        // A seed distinct from the sequential test's, so the
        // cache starts empty for it in this process.
        const SEED: i64 = 987_654_322;
        const THREADS: usize = 4;
        let barrier = Arc::new(std::sync::Barrier::new(THREADS));
        let handles: Vec<_> = (0..THREADS)
            .map(|_| {
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    density_for_seed(SEED)
                })
            })
            .collect();
        let engines: Vec<_> = handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .expect("density_for_seed racing caller panicked")
            })
            .collect();
        assert_eq!(engines[0].seed(), SEED);
        for engine in &engines[1..] {
            assert!(
                Arc::ptr_eq(&engines[0], engine),
                "racing caller got a duplicate engine for seed {SEED}"
            );
        }
    }

    #[test]
    fn bh_density_surface_height_scans_above_window() {
        // A beardifier shelf high above the preliminary window
        // (air gap at the window top) must be found: the old
        // scan only looked above the window when its top was
        // itself solid. Equality with the brute-force scan
        // alone could pass vacuously if the piece produced no
        // solid above the window, so the bearded result is
        // also asserted to exceed the plain result below --
        // the shelf case is pinned, not just reachable
        // (DENSITY_VERIFY test gap).
        let engine = DensityEngine::new(42);
        let piece = RigidPiece {
            bounds: StructureBounds::new([0, 200, 0], [4, 204, 4]).unwrap(),
            adjustment: TerrainAdjustment::BeardBox,
            ground_level_delta: 0,
        };
        let beardifier = Arc::new(Beardifier::new(
            vec![piece],
            Vec::new(),
            StructureBounds::new([-12, 188, -12], [16, 216, 16]),
        ));
        let mut sampler = engine.sampler_with_beardifier(Some(beardifier));
        let fast = sampler.surface_height(2, 2);
        let brute = (MIN_Y..=MAX_Y)
            .rev()
            .find(|&y| sampler.final_density(2, y, 2) > 0.0);
        assert_eq!(fast, brute);
        // Un-bearded: nothing at y >= 256 is solid (top slide),
        // so the plain height below cannot be a slide artefact.
        let mut plain = engine.sampler();
        for y in 256..=MAX_Y {
            assert!(plain.final_density(2, y, 2) <= 0.0, "solid at {y}");
        }
        let plain_height = plain.surface_height(2, 2);
        assert_eq!(
            plain_height,
            (MIN_Y..=MAX_Y)
                .rev()
                .find(|&y| plain.final_density(2, y, 2) > 0.0)
        );
        // The shelf actually materialised above the plain
        // surface: without this, `fast == brute` above would
        // still pass if the beardifier piece added no solid
        // at all and both scans just found the plain surface.
        assert!(
            fast > plain_height,
            "bearded shelf {fast:?} must exceed plain surface {plain_height:?}"
        );
    }

    #[test]
    fn bh_density_volume_height_matches_chunk_grid() {
        // The sampler's one-column volume scan and the chunk
        // grid are the same Horizon evaluation, so their
        // heights must agree column for column -- plain and
        // with a beardifier bound (the shelf case) -- and
        // `surface_heights`' output index (`lx * 16 + lz`)
        // must be the transpose of the grid column order
        // (`lx + lz * 16`) for every one of the 256 columns,
        // not just the diagonal where they coincide.
        let engine = DensityEngine::new(42);
        let piece = RigidPiece {
            bounds: StructureBounds::new([0, 200, 0], [4, 204, 4]).unwrap(),
            adjustment: TerrainAdjustment::BeardBox,
            ground_level_delta: 0,
        };
        let beardifier = Arc::new(Beardifier::new(
            vec![piece],
            Vec::new(),
            StructureBounds::new([-12, 188, -12], [16, 216, 16]),
        ));
        for beard in [None, Some(beardifier)] {
            let grid = engine.chunk_with_beardifier(0, 0, beard.clone());
            let heights = grid.surface_heights();
            let mut sampler = engine.sampler_with_beardifier(beard);
            for lx in 0..16 {
                for lz in 0..16 {
                    assert_eq!(
                        heights[(lx * 16 + lz) as usize],
                        grid.surface_height(lx, lz),
                        "surface_heights transpose at {lx},{lz}"
                    );
                    assert_eq!(
                        sampler.surface_height(lx, lz),
                        grid.surface_height(lx, lz),
                        "volume column vs chunk grid at {lx},{lz}"
                    );
                }
            }
        }
        // Negative chunk: the column volume origin is the
        // block column itself, so no chunk alignment can
        // shift the scan.
        let grid = engine.chunk(-2, 3);
        let mut sampler = engine.sampler();
        for (lx, lz) in [(0, 0), (5, 11), (15, 15), (9, 2)] {
            assert_eq!(
                sampler.surface_height(-32 + lx, 48 + lz),
                grid.surface_height(lx, lz),
                "negative chunk at {lx},{lz}"
            );
        }
    }

    #[test]
    fn bh_density_sampler_height_scan_shares_one_context() {
        // The sampler's column/preliminary/final probes now
        // share its one cached context instead of rebuilding
        // fresh contexts per query; values must stay exactly
        // the fresh-context engine values, including with a
        // beardifier bound (it must not leak into the column
        // or preliminary roots, which have no beardifier
        // node) and after `clear`.
        let engine = DensityEngine::new(42);
        let piece = RigidPiece {
            bounds: StructureBounds::new([0, 200, 0], [4, 204, 4]).unwrap(),
            adjustment: TerrainAdjustment::BeardBox,
            ground_level_delta: 0,
        };
        let beardifier = Arc::new(Beardifier::new(
            vec![piece],
            Vec::new(),
            StructureBounds::new([-12, 188, -12], [16, 216, 16]),
        ));
        let mut sampler = engine.sampler_with_beardifier(Some(beardifier));
        for (x, z) in [(2, 2), (-13, 7), (100, -57), (-1000, 999)] {
            let shared = sampler.column(x, z);
            let fresh = engine.column(x, z);
            assert_eq!(shared.temperature, fresh.temperature, "at {x},{z}");
            assert_eq!(shared.vegetation, fresh.vegetation, "at {x},{z}");
            assert_eq!(shared.continents, fresh.continents, "at {x},{z}");
            assert_eq!(shared.erosion, fresh.erosion, "at {x},{z}");
            assert_eq!(shared.ridges, fresh.ridges, "at {x},{z}");
            assert_eq!(shared.ridges_folded, fresh.ridges_folded, "at {x},{z}");
            assert_eq!(shared.offset, fresh.offset, "at {x},{z}");
            assert_eq!(shared.factor, fresh.factor, "at {x},{z}");
            assert_eq!(shared.jaggedness, fresh.jaggedness, "at {x},{z}");
            assert_eq!(shared.jagged_term, fresh.jagged_term, "at {x},{z}");
            assert_eq!(
                sampler.preliminary_surface_level(x, z),
                engine.preliminary_surface_level(x, z),
                "preliminary at {x},{z}"
            );
        }
        // Height scan through the shared context still finds
        // the bearded shelf exactly (brute-force equality is
        // pinned by bh_density_surface_height_scans_above_window).
        let bearded = sampler.surface_height(2, 2);
        sampler.clear();
        assert_eq!(sampler.surface_height(2, 2), bearded);
        assert_eq!(
            sampler.preliminary_surface_level(2, 2),
            engine.preliminary_surface_level(2, 2)
        );
    }

    #[test]
    fn bh_density_aquifer_surface_volume_matches_pointwise() {
        // The surface_level sampler's volume form (one shared
        // fresh context, Z/X/Y layout) must reproduce its
        // pointwise form exactly, including a strided quart
        // lattice like the aquifer constructor's sweep and a
        // short-buffer rejection.
        let engine = DensityEngine::new(42);
        let surface = engine
            .aquifer_samplers
            .get(horizon_world::worldgen::aquifer::AquiferField::SurfaceLevel);
        let volume = horizon_core::noise::DensityVolume::new(
            [5, 3, 4],
            [-16, 0, 8],
            [4, 1, 4],
        )
        .unwrap();
        let mut buffer = vec![0.0f32; volume.size()];
        surface
            .sample_volume(
                &mut horizon_core::density::SamplerContext::cached(),
                &mut buffer,
                volume,
            )
            .unwrap();
        let mut index = 0;
        for iz in 0..4 {
            for ix in 0..5 {
                let expected = surface
                    .sample_value(
                        &mut horizon_core::density::SamplerContext::cached(),
                        [-16 + ix * 4, 0, 8 + iz * 4],
                    )
                    .unwrap();
                for _ in 0..3 {
                    assert_eq!(buffer[index], expected, "at {ix},{iz}");
                    index += 1;
                }
            }
        }
        let mut short = vec![0.0f32; volume.size() - 1];
        assert!(surface
            .sample_volume(
                &mut horizon_core::density::SamplerContext::cached(),
                &mut short,
                volume,
            )
            .is_err());
    }

    #[test]
    fn bh_density_router_climate_does_not_close_builder_offset() {
        // Honesty pin (header): router climate harmonization
        // supplies the biome search axes only. The overworld
        // preset points in `biome_params` still carry the
        // unverified `BUILDER_OFFSET = 0.0`, so this flag
        // must stay false until that lane transcribes real
        // vanilla offsets -- flipping it there must update
        // this file's header claim in the same change.
        assert!(!crate::biome_params::VANILLA_OFFSETS_TRANSCRIBED);
        // The delegation itself: `climate()`'s five axes are
        // identical to what `column()` carries from the same
        // graph (one `climate_ctx` sampling site).
        let engine = DensityEngine::new(42);
        for (x, z) in [(0, 0), (13, -29), (-64, 64)] {
            let climate = engine.climate(x, z);
            let column = engine.column(x, z);
            assert_eq!(climate[0], column.temperature, "col temp {x},{z}");
            assert_eq!(climate[1], column.vegetation, "col veg {x},{z}");
            assert_eq!(climate[2], column.continents, "cont {x},{z}");
            assert_eq!(climate[3], column.erosion, "erosion {x},{z}");
            assert_eq!(climate[4], column.ridges, "ridges {x},{z}");
        }
    }

    #[test]
    fn bh_density_g1_biome_search_surface_from_router_climate() {
        // G1 biome-search integration (climate section):
        // the router five-root `climate()` sample, taken at
        // the quart origin exactly as production
        // `column_with_height` snaps it, must drive the
        // overworld parameter-point search through every
        // entry shape to the same winner. This pins the
        // density -> biome_params seam only: production
        // biome selection still samples
        // `vanilla_noise::Climate` (BDS gate, header) and
        // the preset offsets are still unverified (the
        // builder-offset pin above), so no winner here is
        // claimed vanilla-exact.
        use crate::biome_params::{
            biome_at_climate, biome_at_density_climate, climate_target,
            is_cave_biome, java_name_for_bedrock_id, overworld_points,
            quart_origin, BiomeSearcher, TargetPoint,
        };
        assert_eq!(
            BiomeSearcher::overworld().point_count(),
            overworld_points().len()
        );
        for seed in [42i64, 20261214] {
            let engine = DensityEngine::new(seed);
            for (x, z) in [(0, 0), (37, -91), (-512, 1024), (-13, 7)] {
                let (qx, qz) = (quart_origin(x), quart_origin(z));
                let climate = engine.climate(qx, qz);
                assert!(
                    climate.iter().all(|axis| axis.is_finite()),
                    "seed {seed} climate at {qx},{qz}: {climate:?}"
                );
                // The search input is the column's own
                // router sample, lane for lane.
                let column = engine.column(qx, qz);
                assert_eq!(
                    climate,
                    [
                        column.temperature,
                        column.vegetation,
                        column.continents,
                        column.erosion,
                        column.ridges,
                    ],
                    "seed {seed} at {qx},{qz}"
                );
                // Surface query: depth 0 (production
                // shape). Fresh searcher per entry shape
                // so previous-result tie state cannot
                // mask a divergence between them.
                let biome = BiomeSearcher::overworld()
                    .find_density_climate(climate, 0.0);
                assert_eq!(
                    biome,
                    BiomeSearcher::overworld()
                        .find_climate(climate_target(climate, 0.0)),
                    "seed {seed} at {qx},{qz}"
                );
                assert_eq!(biome, biome_at_density_climate(climate, 0.0));
                assert_eq!(
                    biome,
                    biome_at_climate(climate_target(climate, 0.0))
                );
                let (found, fitness, index) = BiomeSearcher::overworld()
                    .find(&TargetPoint::new(climate_target(climate, 0.0)));
                assert_eq!(found, biome, "seed {seed} at {qx},{qz}");
                assert!(fitness >= 0, "fitness {fitness}");
                assert!(
                    index < overworld_points().len(),
                    "point index {index}"
                );
                assert!(
                    java_name_for_bedrock_id(biome).is_some(),
                    "seed {seed} biome {biome} at {qx},{qz}"
                );
                // Depth 0 is the surface copy's query: a
                // cave point (depth span away from 0)
                // must not win it.
                assert!(
                    !is_cave_biome(biome),
                    "seed {seed} surface biome {biome} at {qx},{qz}"
                );
                // Quart invariance: every block in the
                // cell snaps to this origin and therefore
                // to this winner (production cache-key
                // shape).
                for (bx, bz) in [(qx, qz), (qx + 3, qz + 3), (qx + 1, qz + 2)] {
                    assert_eq!(quart_origin(bx), qx);
                    assert_eq!(quart_origin(bz), qz);
                    assert_eq!(
                        biome_at_density_climate(
                            engine.climate(
                                quart_origin(bx),
                                quart_origin(bz),
                            ),
                            0.0,
                        ),
                        biome,
                        "seed {seed} block {bx},{bz}"
                    );
                }
            }
        }
    }

    #[test]
    fn bh_density_g1_biome_search_cave_from_router_depth() {
        // G1 cave seam: router `depth()` at the quart
        // origin is the depth lane the cave search
        // consumes (production `cave_biome_at` shape,
        // still on the live Climate sample there), and
        // the cave entry is exactly the unfiltered
        // winner filtered to cave biomes -- `None` means
        // a surface winner, never an empty searcher.
        use crate::biome_params::{
            biome_at_density_climate, cave_biome_at_climate, depth_at,
            is_cave_biome, quart_origin, BiomeSearcher,
        };
        let engine = DensityEngine::new(42);
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            let (qx, qz) = (quart_origin(x), quart_origin(z));
            let climate = engine.climate(qx, qz);
            let column = engine.column(qx, qz);
            // Depth falls 1/128 per block upward
            // (gradient root); the offset spline cancels
            // between heights of one column.
            let deep = engine.depth(&column, -60);
            let shallow = engine.depth(&column, 64);
            assert!(deep > shallow, "at {qx},{qz}: {deep} vs {shallow}");
            assert!(
                ((deep - shallow) - 124.0 / 128.0).abs() < 1e-4,
                "at {qx},{qz}: depth span {}",
                deep - shallow
            );
            for y in [-60, -32, 0, 64] {
                let qy = quart_origin(y);
                let depth = engine.depth(&column, qy);
                assert!(depth.is_finite(), "depth at {qx},{qy},{qz}");
                // Router depth root and biome_params'
                // `depth_at` over the same column offset
                // are the same gradient + offset value.
                assert!(
                    (depth - depth_at(qy, column.offset)).abs() < 1e-4,
                    "at {qx},{qy},{qz}: router {depth} vs depth_at {}",
                    depth_at(qy, column.offset)
                );
                let winner = biome_at_density_climate(climate, depth);
                let cave = cave_biome_at_climate(climate, depth);
                assert_eq!(
                    cave,
                    is_cave_biome(winner).then_some(winner),
                    "at {qx},{qy},{qz} depth {depth}"
                );
                assert_eq!(
                    BiomeSearcher::overworld()
                        .find_cave_density_climate(climate, depth),
                    cave,
                    "at {qx},{qy},{qz} depth {depth}"
                );
            }
            // Surface depth never yields a cave biome.
            assert_eq!(
                cave_biome_at_climate(climate, 0.0),
                None,
                "at {qx},{qz}"
            );
        }
    }

    #[test]
    fn bh_density_g1_depth_axis_sign_range_vs_cave_winner() {
        // Depth-axis sign/range vs the biome cave winner:
        // the existing overworld points (read, not invented
        // here -- no preset/offset data is added) put every
        // cave point at positive depth (underground span
        // 0.2..=0.9, bottom point 1.1) and every surface
        // point at depth point 0 or 1, so the router depth
        // root must be positive underground and negative
        // high above the surface, unnegated and unrescaled,
        // for a cave biome to ever win. A sign flip in the
        // gradient (or a negation at the search seam) would
        // make the cave winner unreachable at real depths
        // and reachable at negated ones; both directions
        // are pinned below.
        use crate::biome_params::{
            biome_at_density_climate, cave_biome_at_climate,
            is_cave_biome, overworld_points, AXIS_DEPTH,
            BIOME_LUSH_CAVES,
        };
        let mut cave_points = 0;
        let mut surface_points = 0;
        for point in overworld_points() {
            let span = point.spans[AXIS_DEPTH];
            if is_cave_biome(point.biome) {
                cave_points += 1;
                assert!(
                    span.min >= 0.2 && span.max <= 1.1,
                    "cave biome {} depth span {}..={}",
                    point.biome, span.min, span.max
                );
            } else {
                surface_points += 1;
                assert!(
                    span.min == span.max
                        && (span.min == 0.0 || span.min == 1.0),
                    "surface biome {} depth span {}..={}",
                    point.biome, span.min, span.max
                );
            }
        }
        assert_eq!(cave_points, 3);
        assert!(surface_points > 0);

        // Existing lush-caves probe climate from
        // biome_params' own tests (humidity lane inside
        // the lush span); a query input, not a preset.
        let lush = [0.0, 0.85, 0.1, 0.2, -0.1];
        let engine = DensityEngine::new(42);
        for (x, z) in [(0, 0), (36, -92)] {
            let column = engine.column(x, z);
            assert!(
                (-0.75..0.75).contains(&column.offset),
                "offset {} at {x},{z}",
                column.offset
            );
            // Range + clamp: full gradient span is exactly
            // 3 (1.5 to -1.5, offset cancels), positive at
            // the world bottom, negative at the top, and
            // clamped -- not extrapolated -- outside.
            let bottom = engine.depth(&column, -64);
            let top = engine.depth(&column, 320);
            assert!(bottom > 0.9, "bottom depth {bottom} at {x},{z}");
            assert!(top < 0.0, "top depth {top} at {x},{z}");
            assert!(
                ((bottom - top) - 3.0).abs() < 1e-4,
                "depth span {} at {x},{z}",
                bottom - top
            );
            assert!(
                (engine.depth(&column, -1000) - bottom).abs() < 1e-5,
                "depth below -64 not clamped at {x},{z}"
            );
            assert!(
                (engine.depth(&column, 1000) - top).abs() < 1e-5,
                "depth above 320 not clamped at {x},{z}"
            );
            // Sign: depth strictly falls as y rises, by
            // 1/128 per block (offset cancels).
            assert!(bottom > engine.depth(&column, 0));
            assert!(engine.depth(&column, 0) > engine.depth(&column, 64));
            assert!(engine.depth(&column, 64) > top);
            assert!(
                ((engine.depth(&column, 0)
                    - engine.depth(&column, 64))
                    - 0.5)
                    .abs()
                    < 1e-4,
                "depth slope at {x},{z}"
            );
            // Cave winner at real underground depths: the
            // y whose router depth is each edge/middle of
            // the underground span 0.2..=0.9 (inverting
            // depth = 1.5 - (y + 64) / 128 + offset) must
            // make lush caves the unfiltered winner.
            for target in [0.2, 0.55, 0.9] {
                let y = (128.0 - 128.0 * target
                    + 128.0 * column.offset)
                    .round() as i32;
                assert!(
                    (-64..=320).contains(&y),
                    "target depth {target} at y {y} ({x},{z})"
                );
                let depth = engine.depth(&column, y);
                assert!(
                    (depth - target).abs() <= 1.0 / 128.0,
                    "depth {depth} vs target {target} at {x},{y},{z}"
                );
                assert_eq!(
                    biome_at_density_climate(lush, depth),
                    BIOME_LUSH_CAVES,
                    "at {x},{y},{z} depth {depth}"
                );
                assert_eq!(
                    cave_biome_at_climate(lush, depth),
                    Some(BIOME_LUSH_CAVES),
                    "at {x},{y},{z} depth {depth}"
                );
                // The negated axis must not produce the
                // cave winner: this is the sign-flip pin.
                assert_eq!(
                    cave_biome_at_climate(lush, -depth),
                    None,
                    "negated depth {} at {x},{y},{z}",
                    -depth
                );
                assert!(!is_cave_biome(biome_at_density_climate(
                    lush, -depth
                )));
            }
            // Surface and above-surface depths never yield
            // the cave winner for the same climate.
            assert_eq!(cave_biome_at_climate(lush, 0.0), None);
            assert_eq!(cave_biome_at_climate(lush, top), None);
            assert!(!is_cave_biome(biome_at_density_climate(
                lush, top
            )));
        }
    }

    #[test]
    fn bh_density_g1_biome_search_determinism_and_seed_sensitivity() {
        // Same seed, two engines: identical router
        // climate and identical search winner; a kept
        // searcher repeats its winner for a repeated
        // query and `reset_previous` returns it to the
        // fresh-searcher answer. Across seeds and across
        // space the winner must actually move -- a search
        // stuck on one biome (or a climate sample stuck
        // at the centre) fails here even if every
        // entry-shape equality above still holds.
        use crate::biome_params::{
            biome_at_density_climate, quart_origin, BiomeSearcher,
        };
        let a = DensityEngine::new(42);
        let b = DensityEngine::new(42);
        let climate = a.climate(36, -92);
        assert_eq!(climate, b.climate(36, -92));
        let biome = biome_at_density_climate(climate, 0.0);
        assert_eq!(
            biome,
            biome_at_density_climate(b.climate(36, -92), 0.0)
        );
        let mut searcher = BiomeSearcher::overworld();
        assert_eq!(searcher.find_density_climate(climate, 0.0), biome);
        assert_eq!(searcher.find_density_climate(climate, 0.0), biome);
        searcher.reset_previous();
        assert_eq!(searcher.find_density_climate(climate, 0.0), biome);

        // Spatial diversity + seed sensitivity on one
        // quart-snapped grid.
        let other = DensityEngine::new(20261214);
        let origin_climate = a.climate(0, 0);
        let mut seen: Vec<i32> = Vec::new();
        let mut seed_differs = false;
        let mut climate_moves = false;
        let mut searcher = BiomeSearcher::overworld();
        for gx in -4..=4 {
            for gz in -4..=4 {
                let (qx, qz) =
                    (quart_origin(gx * 512), quart_origin(gz * 512));
                let climate = a.climate(qx, qz);
                if climate != origin_climate {
                    climate_moves = true;
                }
                let biome = searcher.find_density_climate(climate, 0.0);
                if !seen.contains(&biome) {
                    seen.push(biome);
                }
                if biome_at_density_climate(other.climate(qx, qz), 0.0)
                    != biome
                {
                    seed_differs = true;
                }
            }
        }
        assert!(climate_moves, "router climate stuck across the grid");
        assert!(seen.len() >= 3, "only {seen:?} across the grid");
        assert!(
            seed_differs,
            "seed 20261214 matched seed 42 everywhere on the grid"
        );
    }

    #[test]
    fn bh_density_g1_climate_axes_match_biome_searcher_target_order() {
        // Axes-order pin, searcher side: the five-lane
        // density climate (`climate()` order) plus depth
        // must land in the six search lanes in
        // `biome_params` axis order -- depth inserted
        // between erosion and ridges, ridges read as
        // weirdness, vegetation as humidity, continents
        // as continentalness. The query lanes below are
        // a synthetic distinct-valued probe only: no
        // parameter point, preset, or offset is invented
        // or asserted here (preset offsets stay the
        // unverified builder values pinned above).
        use crate::biome_params::{
            climate_target, TargetPoint, AXIS_CONTINENTALNESS,
            AXIS_DEPTH, AXIS_EROSION, AXIS_HUMIDITY,
            AXIS_TEMPERATURE, AXIS_WEIRDNESS, CLIMATE_CONTINENTS,
            CLIMATE_CONTINENTALNESS, CLIMATE_EROSION,
            CLIMATE_HUMIDITY, CLIMATE_RIDGES, CLIMATE_TEMPERATURE,
            CLIMATE_VEGETATION, CLIMATE_WEIRDNESS,
        };
        assert_eq!(
            [
                AXIS_TEMPERATURE,
                AXIS_HUMIDITY,
                AXIS_CONTINENTALNESS,
                AXIS_EROSION,
                AXIS_DEPTH,
                AXIS_WEIRDNESS,
            ],
            [0, 1, 2, 3, 4, 5]
        );
        assert_eq!(
            [
                CLIMATE_TEMPERATURE,
                CLIMATE_VEGETATION,
                CLIMATE_CONTINENTS,
                CLIMATE_EROSION,
                CLIMATE_RIDGES,
            ],
            [0, 1, 2, 3, 4]
        );
        // The biome-parameter aliases name the same
        // density lanes, not shifted ones.
        assert_eq!(CLIMATE_HUMIDITY, CLIMATE_VEGETATION);
        assert_eq!(CLIMATE_CONTINENTALNESS, CLIMATE_CONTINENTS);
        assert_eq!(CLIMATE_WEIRDNESS, CLIMATE_RIDGES);
        // Binary-exact distinct lanes, so quantization
        // is exact and any lane swap changes the target.
        let climate = [0.125, -0.25, 0.375, -0.625, 0.75];
        let depth = -0.875;
        assert_eq!(
            climate_target(climate, depth),
            [0.125, -0.25, 0.375, -0.625, -0.875, 0.75]
        );
        let target = TargetPoint::new(climate_target(climate, depth));
        assert_eq!(
            target.0,
            [1250, -2500, 3750, -6250, -8750, 7500, 0]
        );
        assert_eq!(target.0[AXIS_TEMPERATURE], 1250);
        assert_eq!(target.0[AXIS_HUMIDITY], -2500);
        assert_eq!(target.0[AXIS_CONTINENTALNESS], 3750);
        assert_eq!(target.0[AXIS_EROSION], -6250);
        assert_eq!(target.0[AXIS_DEPTH], -8750);
        assert_eq!(target.0[AXIS_WEIRDNESS], 7500);
    }

    #[test]
    fn bh_density_g1_climate_sampler_axes_match_biome_searcher() {
        // Axes-order pin, sampler side: Horizon's
        // quantized six-field `climate_sampler()` target
        // (temperature, humidity, continentalness,
        // erosion, depth, weirdness at quart positions)
        // must be lane-for-lane the `biome_params`
        // search target built from this engine's
        // five-lane `climate()` at the quart origin with
        // router `depth()` inserted at the depth lane --
        // exact, same roots, not the wave5 tolerance
        // against the live `vanilla_noise::Climate`.
        // Searching that sampler target through the
        // existing overworld searcher (no preset points
        // invented here) must then give the identical
        // winner/fitness/index as the density-climate
        // entry. Production biome selection still
        // samples `vanilla_noise::Climate` (BDS gate,
        // header); this pins the seam only.
        use crate::biome_params::{
            climate_target, quart_origin, BiomeSearcher, TargetPoint,
        };
        for seed in [42i64, 20261214] {
            let engine = DensityEngine::new(seed);
            let sampler = engine.router().climate_sampler();
            let mut context =
                horizon_core::density::SamplerContext::cached();
            for quart in
                [[0, 16, 0], [9, -8, -23], [-128, 4, 256], [-13, -15, 7]]
            {
                let (qx, qy, qz) = (
                    quart_origin(quart[0] << 2),
                    quart_origin(quart[1] << 2),
                    quart_origin(quart[2] << 2),
                );
                assert_eq!([qx, qy, qz], quart.map(|q| q << 2));
                let climate = engine.climate(qx, qz);
                let column = engine.column(qx, qz);
                let depth = engine.depth(&column, qy);
                let expected =
                    TargetPoint::new(climate_target(climate, depth));
                let sampled =
                    sampler.sample(&mut context, quart).unwrap();
                assert_eq!(
                    &[
                        sampled.temperature,
                        sampled.humidity,
                        sampled.continentalness,
                        sampled.erosion,
                        sampled.depth,
                        sampled.weirdness,
                    ][..],
                    &expected.0[..6],
                    "seed {seed} quart {quart:?}"
                );
                // Horizon's seventh lane is the constant
                // zero offset lane the searcher expects.
                assert_eq!(sampled.parameters(), expected.0);
                assert_eq!(expected.0[6], 0);
                // Fresh searchers: previous-result tie
                // state cannot mask a lane-order drift
                // between the sampler target and the
                // density-climate entry.
                let from_sampler = BiomeSearcher::overworld()
                    .find(&TargetPoint(sampled.parameters()));
                assert_eq!(
                    from_sampler,
                    BiomeSearcher::overworld().find(&expected),
                    "seed {seed} quart {quart:?}"
                );
                assert_eq!(
                    from_sampler.0,
                    BiomeSearcher::overworld()
                        .find_density_climate(climate, depth),
                    "seed {seed} quart {quart:?}"
                );
            }
        }
    }

    #[test]
    fn bh_density_aquifer_cache_evicts_lru_not_all() {
        // Inserting past the cap must evict only the
        // least-recently-queried chunk column, not clear all
        // 64 cached aquifers (the old behaviour), and recency
        // must follow chunk switches: a column re-queried
        // after a switch survives over untouched older ones.
        // Values are unchanged: surviving and evicted-then-
        // recomputed columns answer exactly as a fresh cache.
        let engine = DensityEngine::new(42);
        let mut cache = AquiferCache::new();
        let query = |cache: &mut AquiferCache, cx: i32| {
            engine.aquifer_substance(cache, cx * 16 + 1, 0, 1, -1.0)
        };
        for cx in 0..AQUIFER_CACHE_CHUNKS as i32 {
            let _ = query(&mut cache, cx);
        }
        assert_eq!(cache.cached_chunks(), AQUIFER_CACHE_CHUNKS);
        // Re-query chunk 1, then chunk 0 (two switches):
        // recency order becomes 2, 3, ..., 63, 1, 0.
        let _ = query(&mut cache, 1);
        let surviving = query(&mut cache, 0);
        // The 65th column evicts chunk 2 only.
        let _ = query(&mut cache, AQUIFER_CACHE_CHUNKS as i32);
        assert_eq!(cache.cached_chunks(), AQUIFER_CACHE_CHUNKS);
        let key = |cx: i32| (engine.graph_id, cx, 0);
        assert!(cache.chunks.contains_key(&key(0)), "touched chunk 0 survives");
        assert!(cache.chunks.contains_key(&key(1)), "touched chunk 1 survives");
        assert!(
            !cache.chunks.contains_key(&key(2)),
            "least-recently-queried chunk 2 is the one evicted"
        );
        assert!(cache
            .chunks
            .contains_key(&key(AQUIFER_CACHE_CHUNKS as i32)));
        // Order tracks exactly the cached keys, no duplicates.
        let mut ordered: Vec<_> = cache.order.iter().copied().collect();
        let mut cached: Vec<_> = cache.chunks.keys().copied().collect();
        ordered.sort_unstable();
        cached.sort_unstable();
        assert_eq!(ordered, cached);
        // Exact values: the surviving column and the evicted
        // column (recomputed on re-query) match a fresh cache.
        let mut fresh = AquiferCache::new();
        assert_eq!(query(&mut fresh, 0), surviving);
        let evicted_fresh = query(&mut fresh, 2);
        assert_eq!(query(&mut cache, 2), evicted_fresh);
        // clear() drops the order with the chunks.
        cache.clear();
        assert_eq!(cache.cached_chunks(), 0);
        assert!(cache.order.is_empty());
    }

    #[test]
    fn bh_density_engine_final_density_and_scratch_reuse() {
        // `DensityEngine::final_density` now samples the
        // router root directly instead of through a throwaway
        // sampler, and `surface_height` reuses its scratch
        // column: both must stay exact against the sampler /
        // chunk-grid forms, and the scratch must not
        // reallocate between scans.
        let engine = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        for (x, y, z) in [(0, 64, 0), (13, -30, -29), (-100, 120, 57), (8, 319, 8)] {
            assert_eq!(
                engine.final_density(x, y, z),
                sampler.final_density(x, y, z),
                "final_density at {x},{y},{z}"
            );
        }
        let grid = engine.chunk(0, 0);
        assert_eq!(sampler.surface_height(3, 5), grid.surface_height(3, 5));
        assert_eq!(sampler.height_scratch.len(), OVERWORLD.grid_height());
        let capacity = sampler.height_scratch.capacity();
        assert_eq!(sampler.surface_height(11, 2), grid.surface_height(11, 2));
        assert_eq!(
            sampler.height_scratch.capacity(),
            capacity,
            "second scan reuses the scratch buffer"
        );
    }

    #[test]
    fn bh_density_climate_roots_carry_flat_cache_positions() {
        // The five climate roots now carry Horizon's `cache`
        // node at vanilla's flat-cache positions (header):
        // shared between the router fields and the spline
        // coordinates referencing the same roots. A cache
        // node must never change a value, so everything
        // sampled through one shared cached context --
        // climate, column (whose splines re-reference
        // continents/erosion/ridges at the same position),
        // preliminary level, final density, and a column
        // volume scan interleaved with scalar probes at
        // other columns/heights -- must stay exactly the
        // fresh-context engine values, and router climate
        // must stay within the existing tolerance of the
        // live `vanilla_noise::Climate` sample.
        let engine = DensityEngine::new(42);
        let live = crate::vanilla_noise::Climate::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024), (-13, 7)] {
            assert_eq!(engine.climate(x, z), engine.climate(x, z));
            for (axis, (routed, expected)) in engine
                .climate(x, z)
                .iter()
                .zip(live.sample(x, z))
                .enumerate()
            {
                assert!(
                    (routed - expected).abs() < 1e-5,
                    "climate axis {axis} at {x},{z}: {routed} vs live {expected}"
                );
            }
            let shared = sampler.column(x, z);
            let fresh = engine.column(x, z);
            assert_eq!(shared.temperature, fresh.temperature, "at {x},{z}");
            assert_eq!(shared.vegetation, fresh.vegetation, "at {x},{z}");
            assert_eq!(shared.continents, fresh.continents, "at {x},{z}");
            assert_eq!(shared.erosion, fresh.erosion, "at {x},{z}");
            assert_eq!(shared.ridges, fresh.ridges, "at {x},{z}");
            assert_eq!(shared.offset, fresh.offset, "at {x},{z}");
            assert_eq!(shared.factor, fresh.factor, "at {x},{z}");
            assert_eq!(shared.jaggedness, fresh.jaggedness, "at {x},{z}");
            assert_eq!(
                sampler.preliminary_surface_level(x, z),
                engine.preliminary_surface_level(x, z),
                "preliminary at {x},{z}"
            );
            for y in [-64, -17, 0, 63, 120, 255, 319] {
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
            }
            // Volume scan in the shared context, then scalar
            // probes again: cached climate volumes from the
            // scan must not leak into other columns.
            assert_eq!(sampler.surface_height(x, z), engine.surface_height(x, z));
            assert_eq!(
                sampler.final_density(x + 5, 64, z - 3),
                engine.final_density(x + 5, 64, z - 3),
                "post-volume final at {x},{z}"
            );
            assert_eq!(
                sampler.column(x + 5, z - 3).continents,
                engine.column(x + 5, z - 3).continents
            );
        }
        // Chunk grid (fresh cached context, volume form)
        // still agrees with the scalar sampler exactly at
        // cell corners and within the existing f32 band
        // elsewhere is pinned by the chunk tests; here the
        // grid itself must be deterministic across engines.
        let grid = engine.chunk(-1, 2);
        let again = DensityEngine::new(42).chunk(-1, 2);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in [-64, 0, 64, 319] {
                    assert_eq!(grid.density(lx, y, lz), again.density(lx, y, lz));
                }
            }
        }
    }

    #[test]
    fn bh_density_vein_roots_match_vanilla_trees_dark() {
        // Ore-vein roots (dark, header): the Horizon graph
        // must reproduce the 1.21 trees -- banded
        // interpolated toggle/ridged, raw gap noise -- and
        // the gradient-identity y input must give exactly
        // `y in [-60, 51)` membership at integer y.
        for seed in [42i64, 20261214, -7179544617146600325] {
            let engine = DensityEngine::new(seed);
            let splitter = Xoroshiro::from_seed(seed).splitter();
            let veininess = normal_noise(&splitter, "ore_veininess", -8, &[1.0]);
            let vein_a = normal_noise(&splitter, "ore_vein_a", -7, &[1.0]);
            let vein_b = normal_noise(&splitter, "ore_vein_b", -7, &[1.0]);
            let gap = normal_noise(&splitter, "ore_gap", -5, &[1.0]);
            // Cell corners inside the band: interpolation is
            // the corner value itself.
            for (x, y, z) in [(0, 0, 0), (16, -56, -16), (-64, 48, 64), (128, -8, -128)] {
                let (xf, yf, zf) = (x as f64, y as f64, z as f64);
                let toggle = veininess.get(xf * 1.5, yf * 1.5, zf * 1.5);
                assert!(
                    (engine.vein_toggle(x, y, z) - toggle).abs() < 1e-5,
                    "seed {seed} toggle at {x},{y},{z}"
                );
                let ridged = -0.07999999821186066
                    + vein_a
                        .get(xf * 4.0, yf * 4.0, zf * 4.0)
                        .abs()
                        .max(vein_b.get(xf * 4.0, yf * 4.0, zf * 4.0).abs());
                assert!(
                    (engine.vein_ridged(x, y, z) - ridged).abs() < 1e-5,
                    "seed {seed} ridged at {x},{y},{z}"
                );
                assert!(
                    (engine.vein_gap(x, y, z) - gap.get(xf, yf, zf)).abs() < 1e-6,
                    "seed {seed} gap at {x},{y},{z}"
                );
            }
            // Outside the band's cells the banded roots are
            // the outside values exactly; gap is unbanded.
            for y in [56, 64, 120, -72, -120] {
                assert_eq!(engine.vein_toggle(8, y, 8), 0.0, "seed {seed} y {y}");
                assert_eq!(
                    engine.vein_ridged(8, y, 8),
                    f64::from(-0.08f32),
                    "seed {seed} y {y}"
                );
            }
            // The handed-out samplers are the same roots.
            let samplers = engine.vein_samplers();
            assert_eq!(
                sample_root(&samplers.toggle, 8, 24, -8),
                engine.vein_toggle(8, 24, -8)
            );
            assert_eq!(
                sample_root(&samplers.ridged, 8, 24, -8),
                engine.vein_ridged(8, 24, -8)
            );
            assert_eq!(
                sample_root(&samplers.gap, 8, 24, -8),
                engine.vein_gap(8, 24, -8)
            );
        }
        // Census sanity, not a vanilla claim: vein-body
        // cells (ridged < 0 past the consumer's 0.4 toggle
        // threshold) exist but stay rare in the band, and
        // sampling is deterministic across engines.
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let (mut body, mut total) = (0usize, 0usize);
        for x in (-256..256).step_by(8) {
            for z in (-256..256).step_by(8) {
                for y in [-48, -32, -16, 0, 16, 32, 48] {
                    total += 1;
                    if engine.vein_ridged(x, y, z) < 0.0
                        && engine.vein_toggle(x, y, z).abs() >= 0.4
                    {
                        body += 1;
                    }
                }
            }
        }
        let fraction = body as f64 / total as f64;
        assert!(
            (0.0005..0.05).contains(&fraction),
            "vein-body fraction {fraction} ({body}/{total})"
        );
        assert_eq!(engine.vein_toggle(8, 24, -8), again.vein_toggle(8, 24, -8));
        assert_eq!(engine.vein_ridged(8, 24, -8), again.vein_ridged(8, 24, -8));
    }

    #[test]
    fn bh_density_shared_subtree_caches_and_point_contexts_exact() {
        // Shared-subtree caches (header): thickness
        // modulator, pillars, ridges_folded and jagged_term
        // now carry Horizon's `cache` node, and the engine
        // point paths (`sample_root`, temperature,
        // vegetation, depth) sample in a fresh cached
        // context instead of a default one that made every
        // cache node pass through. A cache node must never
        // change a value: engine point forms, one shared
        // sampler context interleaved across positions and
        // heights, a volume scan in that context, and a
        // second same-seed engine must all agree exactly.
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024), (-13, 7)] {
            let column = engine.column(x, z);
            let shared = sampler.column(x, z);
            assert_eq!(shared.ridges_folded, column.ridges_folded, "at {x},{z}");
            assert_eq!(shared.jagged_term, column.jagged_term, "at {x},{z}");
            assert_eq!(shared.offset, column.offset, "at {x},{z}");
            assert_eq!(shared.factor, column.factor, "at {x},{z}");
            assert_eq!(shared.jaggedness, column.jaggedness, "at {x},{z}");
            // ridges_folded is the fold of the column's
            // ridges, not a drifted parallel value.
            let folded = -3.0
                * ((column.ridges.abs() - 0.6666667).abs() - 0.33333334);
            assert!(
                (column.ridges_folded - folded).abs() < 1e-6,
                "folded at {x},{z}: {} vs {folded}",
                column.ridges_folded
            );
            assert_eq!(engine.climate(x, z)[0], column.temperature, "at {x},{z}");
            assert_eq!(engine.climate(x, z)[1], column.vegetation, "at {x},{z}");
            for y in [-64, -30, 0, 63, 120, 319] {
                assert_eq!(
                    engine.depth(&column, y),
                    again.depth(&again.column(x, z), y),
                    "depth at {x},{y},{z}"
                );
                assert_eq!(
                    engine.sloped_cheese(&column, y),
                    again.sloped_cheese(&again.column(x, z), y),
                    "sloped at {x},{y},{z}"
                );
                assert_eq!(
                    engine.initial_density_without_jaggedness(&column, y),
                    again.initial_density_without_jaggedness(&again.column(x, z), y),
                    "initial at {x},{y},{z}"
                );
                assert_eq!(
                    engine.spaghetti_roughness(x, y, z),
                    again.spaghetti_roughness(x, y, z),
                    "roughness at {x},{y},{z}"
                );
                assert_eq!(
                    engine.cave_entrances(x, y, z),
                    again.cave_entrances(x, y, z),
                    "entrances at {x},{y},{z}"
                );
                assert_eq!(
                    engine.spaghetti_2d(x, y, z),
                    again.spaghetti_2d(x, y, z),
                    "spaghetti_2d at {x},{y},{z}"
                );
                assert_eq!(
                    engine.cave_pillars(x, y, z),
                    again.cave_pillars(x, y, z),
                    "pillars at {x},{y},{z}"
                );
                assert_eq!(
                    engine.core_density(&column, y),
                    again.core_density(&again.column(x, z), y),
                    "core at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density_direct(x, y, z),
                    again.final_density_direct(x, y, z),
                    "direct at {x},{y},{z}"
                );
                // Shared sampler context (cache cells warm
                // from the column/volume probes) vs the
                // fresh-context engine form, exact.
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.noodle(x, y, z),
                    sample_root(&engine.caves.noodle, x, y, z),
                    "noodle at {x},{y},{z}"
                );
            }
            // Volume scan in the shared context, then the
            // point forms again: cached volumes for the
            // newly cached roots must not leak across
            // columns or heights.
            assert_eq!(sampler.surface_height(x, z), engine.surface_height(x, z));
            assert_eq!(
                engine.cave_pillars(x + 5, -20, z - 3),
                again.cave_pillars(x + 5, -20, z - 3),
                "post-volume pillars at {x},{z}"
            );
            assert_eq!(
                engine.spaghetti_2d(x + 5, -20, z - 3),
                again.spaghetti_2d(x + 5, -20, z - 3),
                "post-volume spaghetti_2d at {x},{z}"
            );
            assert_eq!(
                sampler.column(x + 5, z - 3).jagged_term,
                engine.column(x + 5, z - 3).jagged_term,
                "post-volume jagged_term at {x},{z}"
            );
            assert_eq!(
                sampler.column(x + 5, z - 3).ridges_folded,
                engine.column(x + 5, z - 3).ridges_folded,
                "post-volume ridges_folded at {x},{z}"
            );
        }
    }

    #[test]
    fn bh_density_inline_duplicate_caches_exact() {
        // Inline-duplicate caches (header): the climate
        // shift_a/shift_b pair and the entrances rarity
        // noise are named cached roots referenced by every
        // former inline copy, and spaghetti_2d/cheese_base
        // carry `cache` inside the interpolated core. Node
        // sharing must never change a value: router climate
        // stays within the existing tolerance of the live
        // `vanilla_noise::Climate`, and entrances /
        // spaghetti_2d / cheese_base / core / final sampled
        // through one shared context (cache cells warm from
        // climate, column and a volume scan) stay exactly
        // the fresh-context engine values and a second
        // same-seed engine's.
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let live = crate::vanilla_noise::Climate::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024), (-13, 7)] {
            for (axis, (routed, expected)) in engine
                .climate(x, z)
                .iter()
                .zip(live.sample(x, z))
                .enumerate()
            {
                assert!(
                    (routed - expected).abs() < 1e-5,
                    "climate axis {axis} at {x},{z}: {routed} vs live {expected}"
                );
            }
            let column = engine.column(x, z);
            let shared = sampler.column(x, z);
            assert_eq!(shared.temperature, column.temperature, "at {x},{z}");
            assert_eq!(shared.vegetation, column.vegetation, "at {x},{z}");
            assert_eq!(shared.continents, column.continents, "at {x},{z}");
            assert_eq!(shared.erosion, column.erosion, "at {x},{z}");
            assert_eq!(shared.ridges, column.ridges, "at {x},{z}");
            for y in [-64, -30, 0, 63, 120, 319] {
                assert_eq!(
                    engine.cave_entrances(x, y, z),
                    again.cave_entrances(x, y, z),
                    "entrances at {x},{y},{z}"
                );
                assert_eq!(
                    engine.spaghetti_2d(x, y, z),
                    again.spaghetti_2d(x, y, z),
                    "spaghetti_2d at {x},{y},{z}"
                );
                assert_eq!(
                    sample_root(&engine.caves.cheese_base, x, y, z),
                    sample_root(&again.caves.cheese_base, x, y, z),
                    "cheese_base at {x},{y},{z}"
                );
                assert_eq!(
                    engine.core_density(&column, y),
                    again.core_density(&again.column(x, z), y),
                    "core at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
            }
            // Volume scan in the shared context, then the
            // point forms again: cached shift/rarity/cave
            // volumes must not leak across columns/heights.
            assert_eq!(sampler.surface_height(x, z), engine.surface_height(x, z));
            assert_eq!(
                engine.cave_entrances(x + 5, -20, z - 3),
                again.cave_entrances(x + 5, -20, z - 3),
                "post-volume entrances at {x},{z}"
            );
            assert_eq!(
                sampler.column(x + 5, z - 3).continents,
                engine.column(x + 5, z - 3).continents,
                "post-volume continents at {x},{z}"
            );
            assert_eq!(
                sampler.final_density(x + 5, -20, z - 3),
                engine.final_density(x + 5, -20, z - 3),
                "post-volume final at {x},{z}"
            );
        }
        // Chunk grid (volume form over the newly cached
        // cave roots) is deterministic across engines.
        let grid = engine.chunk(-1, 2);
        let grid_again = again.chunk(-1, 2);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in [-64, -30, 0, 64, 319] {
                    assert_eq!(
                        grid.density(lx, y, lz),
                        grid_again.density(lx, y, lz),
                        "grid at {lx},{y},{lz}"
                    );
                }
            }
        }
    }

    #[test]
    fn bh_density_y_gate_inline_caches_exact() {
        // Y-gate inline caches (header): the noodle y-band
        // gate and the vein gradient-identity y input are
        // named cached roots referenced by every former
        // inline copy (eight gated noodle components, three
        // banded vein trees). Node sharing must never
        // change a value, least of all at the band edges:
        // noodle (interpolated and direct), final and the
        // vein roots sampled through one shared context
        // (cache cells warm from a volume scan) stay
        // exactly the fresh-context engine values and a
        // second same-seed engine's, across both edges of
        // both bands.
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            // Volume scan first, so the shared context's
            // noodle_y cache cells are warm before the
            // point probes below.
            assert_eq!(sampler.surface_height(x, z), engine.surface_height(x, z));
            for y in [-64, -61, -60, -59, 0, 50, 51, 52, 319, 320] {
                assert_eq!(
                    sampler.noodle(x, y, z),
                    sample_root(&again.caves.noodle, x, y, z),
                    "noodle at {x},{y},{z}"
                );
                assert_eq!(
                    sample_root(&engine.caves.noodle, x, y, z),
                    sample_root(&again.caves.noodle, x, y, z),
                    "noodle fresh at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density_direct(x, y, z),
                    again.final_density_direct(x, y, z),
                    "direct at {x},{y},{z}"
                );
                assert_eq!(
                    engine.vein_toggle(x, y, z),
                    again.vein_toggle(x, y, z),
                    "vein_toggle at {x},{y},{z}"
                );
                assert_eq!(
                    engine.vein_ridged(x, y, z),
                    again.vein_ridged(x, y, z),
                    "vein_ridged at {x},{y},{z}"
                );
                assert_eq!(
                    engine.vein_gap(x, y, z),
                    again.vein_gap(x, y, z),
                    "vein_gap at {x},{y},{z}"
                );
            }
            // Below the noodle band the gated components are
            // the outside values, so noodle is the constant
            // 64 recombination; above the vein band the
            // banded roots are their outside values exactly.
            assert_eq!(
                sampler.noodle(x, -64, z),
                64.0,
                "noodle below band at {x},{z}"
            );
            assert_eq!(
                engine.vein_toggle(x, 64, z),
                0.0,
                "toggle above band at {x},{z}"
            );
            assert_eq!(
                engine.vein_ridged(x, 64, z),
                f64::from(-0.08f32),
                "ridged above band at {x},{z}"
            );
            assert_eq!(
                sampler.final_density(x, -20, z),
                engine.final_density(x, -20, z),
                "final at {x},-20,{z}"
            );
        }
    }

    #[test]
    fn bh_density_pure_root_caches_exact() {
        // Pure-root caches (header): base_3d_noise, core,
        // noodle and initial_density carry Horizon's
        // `cache` node; the beardifier-carrying final
        // roots do not. Node sharing must never change a
        // value or let a beardifier binding leak through
        // a pure root's cache cells: shared-context
        // sampler values (volume scan first, beardifier
        // bound then cleared) stay exactly the
        // fresh-context engine values and a second
        // same-seed engine's.
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            assert_eq!(sampler.surface_height(x, z), engine.surface_height(x, z));
            assert_eq!(
                sampler.preliminary_surface_level(x, z),
                engine.preliminary_surface_level(x, z),
                "preliminary at {x},{z}"
            );
            let column = engine.column(x, z);
            for y in [-64, -30, 0, 63, 120, 319] {
                assert_eq!(
                    engine.base_3d_noise(x, y, z),
                    again.base_3d_noise(x, y, z),
                    "base_3d_noise at {x},{y},{z}"
                );
                assert_eq!(
                    engine.core_density(&column, y),
                    again.core_density(&again.column(x, z), y),
                    "core at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.noodle(x, y, z),
                    sample_root(&again.caves.noodle, x, y, z),
                    "noodle at {x},{y},{z}"
                );
                assert_eq!(
                    engine.initial_density_without_jaggedness(&column, y),
                    again.initial_density_without_jaggedness(
                        &again.column(x, z),
                        y
                    ),
                    "initial at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density_direct(x, y, z),
                    again.final_density_direct(x, y, z),
                    "direct at {x},{y},{z}"
                );
            }
        }
        // Beardifier bound, then cleared, in one sampler:
        // the pure-root caches warm under the binding must
        // not keep the bearded value (or lose it) after
        // the context reset that rebind/clear performs.
        let piece = RigidPiece {
            bounds: StructureBounds::new([0, 60, 0], [4, 64, 4]).unwrap(),
            adjustment: TerrainAdjustment::BeardBox,
            ground_level_delta: 0,
        };
        let beardifier = Arc::new(Beardifier::new(
            vec![piece],
            Vec::new(),
            StructureBounds::new([-12, 48, -12], [16, 76, 16]),
        ));
        let (x, y, z) = (2, 58, 2);
        let plain = engine.final_density(x, y, z);
        let mut bound = engine.sampler_with_beardifier(Some(beardifier));
        let bearded = bound.final_density(x, y, z);
        assert_ne!(bearded, plain, "piece must beard at {x},{y},{z}");
        assert_eq!(bound.noodle(x, y, z), sampler.noodle(x, y, z));
        bound.clear();
        assert_eq!(bound.final_density(x, y, z), bearded);
        bound.set_beardifier(None);
        assert_eq!(bound.final_density(x, y, z), plain);
        // Chunk grid (volume form over the newly cached
        // core/noodle roots) is deterministic across
        // engines.
        let grid = engine.chunk(-1, 2);
        let grid_again = again.chunk(-1, 2);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in [-64, -30, 0, 64, 319] {
                    assert_eq!(
                        grid.density(lx, y, lz),
                        grid_again.density(lx, y, lz),
                        "grid at {lx},{y},{lz}"
                    );
                }
            }
        }
    }

    #[test]
    fn bh_density_vein_root_caches_exact() {
        // Vein-root caches (header): toggle/ridged/gap
        // carry Horizon's `cache` node for the
        // `vein_samplers` consumer seam. Node sharing
        // must never change a value, least of all at the
        // y-band edges: the handed-out samplers probed
        // repeatedly in one shared context (the consumer
        // shape: toggle sign + richness, ridged/gap
        // gates, same position again) stay exactly the
        // fresh-context engine values and a second
        // same-seed engine's, and terrain is untouched.
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let samplers = engine.vein_samplers();
        let mut context = horizon_core::density::SamplerContext::cached();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            for y in [-64, -61, -60, -59, 0, 50, 51, 52, 319] {
                for _ in 0..2 {
                    assert_eq!(
                        sample_root_ctx(&samplers.toggle, &mut context, x, y, z),
                        engine.vein_toggle(x, y, z),
                        "vein_toggle shared at {x},{y},{z}"
                    );
                    assert_eq!(
                        sample_root_ctx(&samplers.ridged, &mut context, x, y, z),
                        engine.vein_ridged(x, y, z),
                        "vein_ridged shared at {x},{y},{z}"
                    );
                    assert_eq!(
                        sample_root_ctx(&samplers.gap, &mut context, x, y, z),
                        engine.vein_gap(x, y, z),
                        "vein_gap shared at {x},{y},{z}"
                    );
                }
                assert_eq!(
                    engine.vein_toggle(x, y, z),
                    again.vein_toggle(x, y, z),
                    "vein_toggle at {x},{y},{z}"
                );
                assert_eq!(
                    engine.vein_ridged(x, y, z),
                    again.vein_ridged(x, y, z),
                    "vein_ridged at {x},{y},{z}"
                );
                assert_eq!(
                    engine.vein_gap(x, y, z),
                    again.vein_gap(x, y, z),
                    "vein_gap at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density(x, y, z),
                    again.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
            }
            // Outside the band the cached roots are still
            // their exact outside values.
            assert_eq!(
                sample_root_ctx(&samplers.toggle, &mut context, x, 64, z),
                0.0,
                "toggle above band at {x},{z}"
            );
            assert_eq!(
                sample_root_ctx(&samplers.ridged, &mut context, x, 64, z),
                f64::from(-0.08f32),
                "ridged above band at {x},{z}"
            );
        }
    }

    #[test]
    fn bh_density_aquifer_root_caches_exact() {
        // Aquifer-root caches (header): barrier /
        // floodedness / spread / lava carry Horizon's
        // `cache` node, sampled through `AquiferCache`'s
        // shared cached context in production. Node
        // sharing must never change a value: repeated
        // interleaved probes of all four roots in one
        // shared context stay exactly the fresh-context
        // values and a second same-seed engine's, and
        // `aquifer_substance` answers are unchanged.
        use horizon_world::worldgen::aquifer::AquiferField;
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let fields = [
            AquiferField::Barrier,
            AquiferField::Floodedness,
            AquiferField::Spread,
            AquiferField::Lava,
        ];
        let mut context = horizon_core::density::SamplerContext::cached();
        for pos in [[0, 0, 0], [13, -40, -7], [-100, 55, 33], [1000, -60, -1000]] {
            for _ in 0..2 {
                for field in fields {
                    let shared = engine
                        .aquifer_samplers
                        .get(field)
                        .sample_value(&mut context, pos)
                        .unwrap();
                    let fresh = engine
                        .aquifer_samplers
                        .get(field)
                        .sample_value(
                            &mut horizon_core::density::SamplerContext::cached(),
                            pos,
                        )
                        .unwrap();
                    assert_eq!(shared, fresh, "{field:?} shared at {pos:?}");
                    let other = again
                        .aquifer_samplers
                        .get(field)
                        .sample_value(
                            &mut horizon_core::density::SamplerContext::cached(),
                            pos,
                        )
                        .unwrap();
                    assert_eq!(shared, other, "{field:?} second engine at {pos:?}");
                }
            }
        }
        // The consumer seam: substance answers through a
        // shared cache (chunk switches included) match a
        // second engine's fresh cache exactly.
        let mut cache = AquiferCache::new();
        let mut cache2 = AquiferCache::new();
        for (x, y, z) in [(0, 0, 0), (3, -55, -2), (37, -30, 91), (-64, 40, 64), (0, 0, 0)] {
            assert_eq!(
                engine.aquifer_substance(&mut cache, x, y, z, -0.5),
                again.aquifer_substance(&mut cache2, x, y, z, -0.5),
                "aquifer substance at {x},{y},{z}"
            );
        }
    }

    #[test]
    fn bh_density_slide_gradient_inline_caches_exact() {
        // Slide-gradient inline caches (header): the
        // bottom/top slide alphas are named cached roots
        // referenced by both `d_slide` consumers (slid
        // core inside final_density, initial_density
        // inside chunk_surface_level). Node sharing must
        // never change a value, least of all inside the
        // slide bands: a shared-context sampler probing
        // preliminary level, volume scan and final
        // density over one column (the production height
        // scan, both slides warm in one context) stays
        // exactly the fresh-context engine values and a
        // second same-seed engine's, across both bands.
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            assert_eq!(
                sampler.preliminary_surface_level(x, z),
                engine.preliminary_surface_level(x, z),
                "preliminary at {x},{z}"
            );
            assert_eq!(sampler.surface_height(x, z), engine.surface_height(x, z));
            let column = engine.column(x, z);
            let column_again = again.column(x, z);
            for y in [-64, -63, -52, -41, -40, -39, 0, 239, 240, 248, 255, 256, 319] {
                assert_eq!(
                    engine.core_density(&column, y),
                    again.core_density(&column_again, y),
                    "core at {x},{y},{z}"
                );
                assert_eq!(
                    engine.initial_density_without_jaggedness(&column, y),
                    again.initial_density_without_jaggedness(&column_again, y),
                    "initial at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final shared at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density(x, y, z),
                    again.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density_direct(x, y, z),
                    again.final_density_direct(x, y, z),
                    "direct at {x},{y},{z}"
                );
            }
            // The graph slide endpoints are the exact
            // datapack constants in both consumers.
            assert_eq!(
                engine.core_density(&column, -64),
                0.1171875,
                "core bottom endpoint at {x},{z}"
            );
            assert_eq!(
                engine.initial_density_without_jaggedness(&column, -64),
                0.1171875,
                "initial bottom endpoint at {x},{z}"
            );
            assert_eq!(
                engine.core_density(&column, 256),
                -0.078125,
                "core top endpoint at {x},{z}"
            );
            assert_eq!(
                engine.initial_density_without_jaggedness(&column, 256),
                -0.078125,
                "initial top endpoint at {x},{z}"
            );
        }
        // Chunk grid (volume form over the slid core) is
        // deterministic across engines.
        let grid = engine.chunk(-1, 2);
        let grid_again = again.chunk(-1, 2);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in [-64, -52, -40, 0, 248, 256, 319] {
                    assert_eq!(
                        grid.density(lx, y, lz),
                        grid_again.density(lx, y, lz),
                        "grid at {lx},{y},{lz}"
                    );
                }
            }
        }
    }

    #[test]
    fn bh_density_noodle_gated_inline_caches_exact() {
        // Noodle gated-component inline caches (header):
        // gate/thickness/ridge_a/ridge_b gated trees are
        // named cached roots referenced by both the
        // interpolated `noodle` and bare `noodle_direct`
        // recombinations. Node sharing must never change
        // a value, least of all at the y-band edges
        // (outside values gate -1, others 0): a
        // shared-context sampler probing noodle and
        // final density over one column stays exactly
        // the fresh-context engine values and a second
        // same-seed engine's, and the direct form --
        // the other consumer of the same gated roots --
        // is exact across both edges.
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        let mut sampler_again = again.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            for y in [-64, -62, -61, -60, -59, 0, 63, 319, 320, 321] {
                assert_eq!(
                    sampler.noodle(x, y, z),
                    sampler_again.noodle(x, y, z),
                    "noodle shared at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final shared at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density(x, y, z),
                    again.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density_direct(x, y, z),
                    again.final_density_direct(x, y, z),
                    "direct at {x},{y},{z}"
                );
            }
            // Below the band the gated gate is its outside
            // value, so both recombinations take the
            // range-choice 64.0 branch exactly.
            assert_eq!(
                sampler.noodle(x, -64, z),
                64.0,
                "noodle below band at {x},{z}"
            );
        }
        // Chunk grid (volume form over the interpolated
        // noodle) is deterministic across engines.
        let grid = engine.chunk(-1, 2);
        let grid_again = again.chunk(-1, 2);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in [-64, -60, 0, 63, 319] {
                    assert_eq!(
                        grid.density(lx, y, lz),
                        grid_again.density(lx, y, lz),
                        "grid at {lx},{y},{lz}"
                    );
                }
            }
        }
    }

    #[test]
    fn bh_density_final_head_caches_exact() {
        // Final-head caches (header): the pure
        // `min(squeeze(0.64 * core), noodle)` heads are
        // named cached roots under each final root's
        // beardifier `add`, which itself stays uncached.
        // Node sharing must never change a value or let a
        // beardifier binding leak through a head cache
        // cell: a shared-context sampler probing surface
        // height (volume) then final density (scalar)
        // over one column stays exactly the fresh-context
        // engine values and a second same-seed engine's,
        // across the slide and noodle bands, and a bound
        // beardifier still moves final density by exactly
        // its own value, with unbinding restoring the
        // plain value.
        use horizon_core::density::DensitySampler as _;
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            assert_eq!(
                sampler.surface_height(x, z),
                engine.surface_height(x, z),
                "surface at {x},{z}"
            );
            for y in [-64, -61, -60, -52, -40, 0, 63, 240, 256, 319, 320] {
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final shared at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density(x, y, z),
                    again.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density_direct(x, y, z),
                    again.final_density_direct(x, y, z),
                    "direct at {x},{y},{z}"
                );
            }
        }
        // Bound beardifier: the cached head is pure, so
        // the bound value is the plain value plus exactly
        // the beardifier's own, and clearing the binding
        // (fresh context) restores the plain value.
        let piece = RigidPiece {
            bounds: StructureBounds::new([0, 60, 0], [4, 64, 4]).unwrap(),
            adjustment: TerrainAdjustment::BeardBox,
            ground_level_delta: 0,
        };
        let beardifier = Arc::new(Beardifier::new(
            vec![piece],
            Vec::new(),
            StructureBounds::new([-12, 48, -12], [16, 76, 16]),
        ));
        let (x, y, z) = (2, 58, 2);
        let expected = f64::from(
            beardifier
                .sample_value(
                    &mut horizon_core::density::SamplerContext::default(),
                    [x, y, z],
                )
                .unwrap(),
        );
        assert!(expected != 0.0, "piece must beard at {x},{y},{z}");
        let plain = engine.sampler().final_density(x, y, z);
        let mut bound = engine.sampler_with_beardifier(Some(beardifier.clone()));
        // Warm the head cache in the bound context first,
        // then probe again: no stale or doubled beard.
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        bound.set_beardifier(None);
        assert_eq!(bound.final_density(x, y, z), plain);
        // Chunk grid (volume form over the cached head)
        // is deterministic across engines, bearded or not.
        let grid = engine.chunk(-1, 2);
        let grid_again = again.chunk(-1, 2);
        let bearded = engine.chunk_with_beardifier(0, 0, Some(beardifier));
        let plain_chunk = engine.chunk(0, 0);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in [-64, -60, 0, 58, 63, 256, 319] {
                    assert_eq!(
                        grid.density(lx, y, lz),
                        grid_again.density(lx, y, lz),
                        "grid at {lx},{y},{lz}"
                    );
                }
            }
        }
        assert!(
            (bearded.density(x, y, z) - plain_chunk.density(x, y, z) - expected)
                .abs()
                < 2e-4
        );
    }

    #[test]
    fn bh_density_core_subtree_caches_exact() {
        // Core-subtree + noodle_direct caches (header):
        // cheese/carved/pillars_gated are named cached
        // roots referenced by `core`, and noodle_direct
        // carries `cache` like `noodle`. Node sharing
        // must never change a value: a shared-context
        // sampler probing surface height (volume),
        // noodle and final density over one column, plus
        // standalone core and the direct form, stays
        // exactly the fresh-context engine values and a
        // second same-seed engine's, across the slide
        // and noodle bands.
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            let column = engine.column(x, z);
            let column_again = again.column(x, z);
            assert_eq!(
                sampler.surface_height(x, z),
                engine.surface_height(x, z),
                "surface at {x},{z}"
            );
            for y in [-64, -61, -60, -52, -40, 0, 63, 240, 256, 319, 320] {
                assert_eq!(
                    engine.core_density(&column, y),
                    again.core_density(&column_again, y),
                    "core at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.noodle(x, y, z),
                    again.sampler().noodle(x, y, z),
                    "noodle shared at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final shared at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density(x, y, z),
                    again.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density_direct(x, y, z),
                    again.final_density_direct(x, y, z),
                    "direct at {x},{y},{z}"
                );
            }
            // Slide endpoints through the cached core
            // subtrees, exact as before this pass.
            assert_eq!(
                engine.core_density(&column, -64),
                0.1171875,
                "core bottom endpoint at {x},{z}"
            );
            assert_eq!(
                engine.core_density(&column, 256),
                -0.078125,
                "core top endpoint at {x},{z}"
            );
        }
        // Chunk grid (volume form over the cached core
        // subtrees and noodle) is deterministic across
        // engines.
        let grid = engine.chunk(-1, 2);
        let grid_again = again.chunk(-1, 2);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in [-64, -60, 0, 63, 256, 319] {
                    assert_eq!(
                        grid.density(lx, y, lz),
                        grid_again.density(lx, y, lz),
                        "grid at {lx},{y},{lz}"
                    );
                }
            }
        }
    }

    #[test]
    fn bh_density_core_choice_cache_exact() {
        // Core-choice cache (header): `core`'s unslid
        // range-choice is the named cached root
        // `velors:density/core_choice` and `core` is the
        // slide over a reference to it. Node sharing
        // must never change a value or let a beardifier
        // binding leak through its cells (the beardifier
        // `add` stays outside `core` in the final
        // roots): a shared-context sampler probing
        // surface height (volume), noodle and final
        // density over one column, plus standalone core
        // and the direct form, stays exactly the
        // fresh-context engine values and a second
        // same-seed engine's, across the slide and
        // noodle bands, and a bound beardifier still
        // moves final density by exactly its own value,
        // with unbinding restoring the plain value.
        use horizon_core::density::DensitySampler as _;
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            let column = engine.column(x, z);
            let column_again = again.column(x, z);
            assert_eq!(
                sampler.surface_height(x, z),
                engine.surface_height(x, z),
                "surface at {x},{z}"
            );
            for y in [-64, -61, -60, -52, -40, 0, 63, 240, 256, 319, 320] {
                assert_eq!(
                    engine.core_density(&column, y),
                    again.core_density(&column_again, y),
                    "core at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.noodle(x, y, z),
                    again.sampler().noodle(x, y, z),
                    "noodle shared at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final shared at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density(x, y, z),
                    again.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density_direct(x, y, z),
                    again.final_density_direct(x, y, z),
                    "direct at {x},{y},{z}"
                );
            }
            // Slide endpoints through the cached choice,
            // exact as before this pass.
            assert_eq!(
                engine.core_density(&column, -64),
                0.1171875,
                "core bottom endpoint at {x},{z}"
            );
            assert_eq!(
                engine.core_density(&column, 256),
                -0.078125,
                "core top endpoint at {x},{z}"
            );
        }
        // Bound beardifier: the cached choice is pure,
        // so the bound value is the plain value plus
        // exactly the beardifier's own, and clearing the
        // binding (fresh context) restores the plain
        // value.
        let piece = RigidPiece {
            bounds: StructureBounds::new([0, 60, 0], [4, 64, 4]).unwrap(),
            adjustment: TerrainAdjustment::BeardBox,
            ground_level_delta: 0,
        };
        let beardifier = Arc::new(Beardifier::new(
            vec![piece],
            Vec::new(),
            StructureBounds::new([-12, 48, -12], [16, 76, 16]),
        ));
        let (x, y, z) = (2, 58, 2);
        let expected = f64::from(
            beardifier
                .sample_value(
                    &mut horizon_core::density::SamplerContext::default(),
                    [x, y, z],
                )
                .unwrap(),
        );
        assert!(expected != 0.0, "piece must beard at {x},{y},{z}");
        let plain = engine.sampler().final_density(x, y, z);
        let mut bound = engine.sampler_with_beardifier(Some(beardifier));
        // Warm the choice cache in the bound context
        // first, then probe again: no stale or doubled
        // beard.
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        bound.set_beardifier(None);
        assert_eq!(bound.final_density(x, y, z), plain);
        // Chunk grid (volume form over the cached
        // choice) is deterministic across engines.
        let grid = engine.chunk(-1, 2);
        let grid_again = again.chunk(-1, 2);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in [-64, -60, 0, 63, 256, 319] {
                    assert_eq!(
                        grid.density(lx, y, lz),
                        grid_again.density(lx, y, lz),
                        "grid at {lx},{y},{lz}"
                    );
                }
            }
        }
    }

    #[test]
    fn bh_density_entrances_interval_caches_exact() {
        // Entrances rarity-interval cache (header): the
        // two `abs(interval(spaghetti_3d_rarity, ..))`
        // trees inside `entrances` are the named cached
        // roots `velors:density/entrances_spaghetti_3d_1`
        // / `entrances_spaghetti_3d_2` and `entrances`
        // takes the `max` of references to them. Node
        // sharing must never change a value or let a
        // beardifier binding leak through their cells
        // (the beardifier `add` stays outside `core` in
        // the final roots): a shared-context sampler
        // probing surface height (volume), noodle and
        // final density over one column, plus standalone
        // entrances/core and the direct form, stays
        // exactly the fresh-context engine values and a
        // second same-seed engine's, across the
        // entrance-gradient (-10..30) and slide/noodle
        // bands, and a bound beardifier still moves
        // final density by exactly its own value, with
        // unbinding restoring the plain value.
        use horizon_core::density::DensitySampler as _;
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            let column = engine.column(x, z);
            let column_again = again.column(x, z);
            assert_eq!(
                sampler.surface_height(x, z),
                engine.surface_height(x, z),
                "surface at {x},{z}"
            );
            for y in [-64, -61, -60, -52, -40, -10, 0, 30, 63, 240, 256, 319, 320] {
                assert_eq!(
                    engine.cave_entrances(x, y, z),
                    again.cave_entrances(x, y, z),
                    "entrances at {x},{y},{z}"
                );
                assert_eq!(
                    engine.core_density(&column, y),
                    again.core_density(&column_again, y),
                    "core at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.noodle(x, y, z),
                    again.sampler().noodle(x, y, z),
                    "noodle shared at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final shared at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density(x, y, z),
                    again.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density_direct(x, y, z),
                    again.final_density_direct(x, y, z),
                    "direct at {x},{y},{z}"
                );
            }
        }
        // Bound beardifier: the cached intervals are
        // pure, so the bound value is the plain value
        // plus exactly the beardifier's own, and
        // clearing the binding (fresh context) restores
        // the plain value.
        let piece = RigidPiece {
            bounds: StructureBounds::new([0, 60, 0], [4, 64, 4]).unwrap(),
            adjustment: TerrainAdjustment::BeardBox,
            ground_level_delta: 0,
        };
        let beardifier = Arc::new(Beardifier::new(
            vec![piece],
            Vec::new(),
            StructureBounds::new([-12, 48, -12], [16, 76, 16]),
        ));
        let (x, y, z) = (2, 58, 2);
        let expected = f64::from(
            beardifier
                .sample_value(
                    &mut horizon_core::density::SamplerContext::default(),
                    [x, y, z],
                )
                .unwrap(),
        );
        assert!(expected != 0.0, "piece must beard at {x},{y},{z}");
        let plain = engine.sampler().final_density(x, y, z);
        let mut bound = engine.sampler_with_beardifier(Some(beardifier));
        // Warm the interval caches in the bound context
        // first, then probe again: no stale or doubled
        // beard.
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        bound.set_beardifier(None);
        assert_eq!(bound.final_density(x, y, z), plain);
        // Chunk grid (volume form over the cached
        // intervals) is deterministic across engines.
        let grid = engine.chunk(-1, 2);
        let grid_again = again.chunk(-1, 2);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in [-64, -60, -10, 0, 30, 63, 256, 319] {
                    assert_eq!(
                        grid.density(lx, y, lz),
                        grid_again.density(lx, y, lz),
                        "grid at {lx},{y},{lz}"
                    );
                }
            }
        }
    }

    #[test]
    fn bh_density_spaghetti_2d_subtree_caches_exact() {
        // Spaghetti_2d ridge/band cache (header): the
        // two `max` branch trees inside `spaghetti_2d`
        // are the named cached roots
        // `velors:density/spaghetti_2d_ridge` /
        // `spaghetti_2d_band` and `spaghetti_2d` is the
        // clamp of the `max` of references to them.
        // Node sharing must never change a value or let
        // a beardifier binding leak through their cells
        // (the beardifier `add` stays outside `core` in
        // the final roots): a shared-context sampler
        // probing surface height (volume), noodle and
        // final density over one column, plus standalone
        // spaghetti_2d/core and the direct form, stays
        // exactly the fresh-context engine values and a
        // second same-seed engine's, across the
        // band-gradient (-64..320) and slide/noodle
        // bands, and a bound beardifier still moves
        // final density by exactly its own value, with
        // unbinding restoring the plain value.
        use horizon_core::density::DensitySampler as _;
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            let column = engine.column(x, z);
            let column_again = again.column(x, z);
            assert_eq!(
                sampler.surface_height(x, z),
                engine.surface_height(x, z),
                "surface at {x},{z}"
            );
            for y in [-64, -61, -60, -52, -40, 0, 63, 240, 256, 319, 320] {
                assert_eq!(
                    engine.spaghetti_2d(x, y, z),
                    again.spaghetti_2d(x, y, z),
                    "spaghetti_2d at {x},{y},{z}"
                );
                assert_eq!(
                    engine.core_density(&column, y),
                    again.core_density(&column_again, y),
                    "core at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.noodle(x, y, z),
                    again.sampler().noodle(x, y, z),
                    "noodle shared at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final shared at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density(x, y, z),
                    again.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density_direct(x, y, z),
                    again.final_density_direct(x, y, z),
                    "direct at {x},{y},{z}"
                );
            }
        }
        // Bound beardifier: the cached branches are
        // pure, so the bound value is the plain value
        // plus exactly the beardifier's own, and
        // clearing the binding (fresh context) restores
        // the plain value.
        let piece = RigidPiece {
            bounds: StructureBounds::new([0, 60, 0], [4, 64, 4]).unwrap(),
            adjustment: TerrainAdjustment::BeardBox,
            ground_level_delta: 0,
        };
        let beardifier = Arc::new(Beardifier::new(
            vec![piece],
            Vec::new(),
            StructureBounds::new([-12, 48, -12], [16, 76, 16]),
        ));
        let (x, y, z) = (2, 58, 2);
        let expected = f64::from(
            beardifier
                .sample_value(
                    &mut horizon_core::density::SamplerContext::default(),
                    [x, y, z],
                )
                .unwrap(),
        );
        assert!(expected != 0.0, "piece must beard at {x},{y},{z}");
        let plain = engine.sampler().final_density(x, y, z);
        let mut bound = engine.sampler_with_beardifier(Some(beardifier));
        // Warm the branch caches in the bound context
        // first, then probe again: no stale or doubled
        // beard.
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        bound.set_beardifier(None);
        assert_eq!(bound.final_density(x, y, z), plain);
        // Chunk grid (volume form over the cached
        // branches) is deterministic across engines.
        let grid = engine.chunk(-1, 2);
        let grid_again = again.chunk(-1, 2);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in [-64, -60, 0, 63, 256, 319] {
                    assert_eq!(
                        grid.density(lx, y, lz),
                        grid_again.density(lx, y, lz),
                        "grid at {lx},{y},{lz}"
                    );
                }
            }
        }
    }

    #[test]
    fn bh_density_entrances_branch_caches_exact() {
        // Entrances branch cache (header): the two
        // `min` branch trees inside `entrances` are
        // the named cached roots
        // `velors:density/entrances_gradient` /
        // `entrances_spaghetti` and `entrances` is
        // the `min` of references to them. Node
        // sharing must never change a value or let
        // a beardifier binding leak through their
        // cells (the beardifier `add` stays outside
        // `core` in the final roots): a
        // shared-context sampler probing surface
        // height (volume), noodle and final density
        // over one column, plus standalone
        // entrances/core and the direct form, stays
        // exactly the fresh-context engine values
        // and a second same-seed engine's, across
        // the entrance-gradient (-10..30) and
        // slide/noodle bands, and a bound
        // beardifier still moves final density by
        // exactly its own value, with unbinding
        // restoring the plain value.
        use horizon_core::density::DensitySampler as _;
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            let column = engine.column(x, z);
            let column_again = again.column(x, z);
            assert_eq!(
                sampler.surface_height(x, z),
                engine.surface_height(x, z),
                "surface at {x},{z}"
            );
            for y in [
                -64, -61, -60, -52, -40, -10, 0, 30, 63, 240, 256, 319,
                320,
            ] {
                assert_eq!(
                    engine.cave_entrances(x, y, z),
                    again.cave_entrances(x, y, z),
                    "entrances at {x},{y},{z}"
                );
                assert_eq!(
                    engine.core_density(&column, y),
                    again.core_density(&column_again, y),
                    "core at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.noodle(x, y, z),
                    again.sampler().noodle(x, y, z),
                    "noodle shared at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final shared at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density(x, y, z),
                    again.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density_direct(x, y, z),
                    again.final_density_direct(x, y, z),
                    "direct at {x},{y},{z}"
                );
            }
        }
        // Bound beardifier: the cached branches are
        // pure, so the bound value is the plain
        // value plus exactly the beardifier's own,
        // and clearing the binding (fresh context)
        // restores the plain value.
        let piece = RigidPiece {
            bounds: StructureBounds::new([0, 60, 0], [4, 64, 4]).unwrap(),
            adjustment: TerrainAdjustment::BeardBox,
            ground_level_delta: 0,
        };
        let beardifier = Arc::new(Beardifier::new(
            vec![piece],
            Vec::new(),
            StructureBounds::new([-12, 48, -12], [16, 76, 16]),
        ));
        let (x, y, z) = (2, 58, 2);
        let expected = f64::from(
            beardifier
                .sample_value(
                    &mut horizon_core::density::SamplerContext::default(),
                    [x, y, z],
                )
                .unwrap(),
        );
        assert!(expected != 0.0, "piece must beard at {x},{y},{z}");
        let plain = engine.sampler().final_density(x, y, z);
        let mut bound = engine.sampler_with_beardifier(Some(beardifier));
        // Warm the branch caches in the bound
        // context first, then probe again: no stale
        // or doubled beard.
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        bound.set_beardifier(None);
        assert_eq!(bound.final_density(x, y, z), plain);
        // Chunk grid (volume form over the cached
        // branches) is deterministic across engines.
        let grid = engine.chunk(-1, 2);
        let grid_again = again.chunk(-1, 2);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in [-64, -60, -10, 0, 30, 63, 256, 319] {
                    assert_eq!(
                        grid.density(lx, y, lz),
                        grid_again.density(lx, y, lz),
                        "grid at {lx},{y},{lz}"
                    );
                }
            }
        }
    }
    #[test]
    fn bh_density_pillars_cheese_base_branch_caches_exact() {
        // Pillars + cheese_base branch cache (header):
        // the two `mul` factor trees inside `pillars`
        // and the two `add` term trees inside
        // `cheese_base` are the named cached roots
        // `velors:density/pillars_factor` /
        // `pillars_thickness_factor` /
        // `cheese_base_layer` / `cheese_base_cheese`,
        // and each root is the `mul`/`add` of
        // references to its pair. Node sharing must
        // never change a value or let a beardifier
        // binding leak through their cells (the
        // beardifier `add` stays outside `core` in
        // the final roots): a shared-context sampler
        // probing surface height (volume), noodle and
        // final density over one column, plus
        // standalone pillars/cheese_base/core and the
        // direct form, stays exactly the fresh-context
        // engine values and a second same-seed
        // engine's, across the slide/noodle bands, and
        // a bound beardifier still moves final density
        // by exactly its own value, with unbinding
        // restoring the plain value.
        use horizon_core::density::DensitySampler as _;
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            let column = engine.column(x, z);
            let column_again = again.column(x, z);
            assert_eq!(
                sampler.surface_height(x, z),
                engine.surface_height(x, z),
                "surface at {x},{z}"
            );
            for y in [
                -64, -61, -60, -52, -40, -10, 0, 30, 63, 240, 256, 319,
                320,
            ] {
                assert_eq!(
                    engine.cave_pillars(x, y, z),
                    again.cave_pillars(x, y, z),
                    "pillars at {x},{y},{z}"
                );
                assert_eq!(
                    sample_root(&engine.caves.cheese_base, x, y, z),
                    sample_root(&again.caves.cheese_base, x, y, z),
                    "cheese_base at {x},{y},{z}"
                );
                assert_eq!(
                    engine.core_density(&column, y),
                    again.core_density(&column_again, y),
                    "core at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.noodle(x, y, z),
                    again.sampler().noodle(x, y, z),
                    "noodle shared at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final shared at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density(x, y, z),
                    again.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density_direct(x, y, z),
                    again.final_density_direct(x, y, z),
                    "direct at {x},{y},{z}"
                );
            }
        }
        // Bound beardifier: the cached branches are
        // pure, so the bound value is the plain value
        // plus exactly the beardifier's own, and
        // clearing the binding (fresh context) restores
        // the plain value.
        let piece = RigidPiece {
            bounds: StructureBounds::new([0, 60, 0], [4, 64, 4]).unwrap(),
            adjustment: TerrainAdjustment::BeardBox,
            ground_level_delta: 0,
        };
        let beardifier = Arc::new(Beardifier::new(
            vec![piece],
            Vec::new(),
            StructureBounds::new([-12, 48, -12], [16, 76, 16]),
        ));
        let (x, y, z) = (2, 58, 2);
        let expected = f64::from(
            beardifier
                .sample_value(
                    &mut horizon_core::density::SamplerContext::default(),
                    [x, y, z],
                )
                .unwrap(),
        );
        assert!(expected != 0.0, "piece must beard at {x},{y},{z}");
        let plain = engine.sampler().final_density(x, y, z);
        let mut bound = engine.sampler_with_beardifier(Some(beardifier));
        // Warm the branch caches in the bound
        // context first, then probe again: no stale
        // or doubled beard.
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        bound.set_beardifier(None);
        assert_eq!(bound.final_density(x, y, z), plain);
        // Chunk grid (volume form over the cached
        // branches) is deterministic across engines.
        let grid = engine.chunk(-1, 2);
        let grid_again = again.chunk(-1, 2);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in [-64, -60, -10, 0, 30, 63, 256, 319] {
                    assert_eq!(
                        grid.density(lx, y, lz),
                        grid_again.density(lx, y, lz),
                        "grid at {lx},{y},{lz}"
                    );
                }
            }
        }
    }

    #[test]
    fn bh_density_roughness_cheese_carved_branch_caches_exact() {
        // Roughness + cheese/carved branch cache
        // (header): the two `mul` factor trees inside
        // `spaghetti_roughness_function`, the clamped
        // sloped term inside `cheese` and the two
        // `min` branch trees inside `carved` are the
        // named cached roots
        // `velors:density/roughness_modulator_factor` /
        // `roughness_abs_factor` / `cheese_sloped_term`
        // / `carved_cheese_entrances` /
        // `carved_spaghetti`, and each parent is the
        // `mul`/`add`/`min` of references to its pair.
        // Node sharing must never change a value or let
        // a beardifier binding leak through their cells
        // (the beardifier `add` stays outside `core` in
        // the final roots): a shared-context sampler
        // probing surface height (volume), noodle and
        // final density over one column, plus
        // standalone roughness/core and the direct
        // form, stays exactly the fresh-context engine
        // values and a second same-seed engine's,
        // across the slide/noodle bands, and a bound
        // beardifier still moves final density by
        // exactly its own value, with unbinding
        // restoring the plain value.
        use horizon_core::density::DensitySampler as _;
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            let column = engine.column(x, z);
            let column_again = again.column(x, z);
            assert_eq!(
                sampler.surface_height(x, z),
                engine.surface_height(x, z),
                "surface at {x},{z}"
            );
            for y in [
                -64, -61, -60, -52, -40, -10, 0, 30, 63, 240, 256, 319,
                320,
            ] {
                assert_eq!(
                    engine.spaghetti_roughness(x, y, z),
                    again.spaghetti_roughness(x, y, z),
                    "roughness at {x},{y},{z}"
                );
                assert_eq!(
                    engine.core_density(&column, y),
                    again.core_density(&column_again, y),
                    "core at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.noodle(x, y, z),
                    again.sampler().noodle(x, y, z),
                    "noodle shared at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final shared at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density(x, y, z),
                    again.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density_direct(x, y, z),
                    again.final_density_direct(x, y, z),
                    "direct at {x},{y},{z}"
                );
            }
        }
        // Bound beardifier: the cached branches are
        // pure, so the bound value is the plain value
        // plus exactly the beardifier's own, and
        // clearing the binding (fresh context) restores
        // the plain value.
        let piece = RigidPiece {
            bounds: StructureBounds::new([0, 60, 0], [4, 64, 4]).unwrap(),
            adjustment: TerrainAdjustment::BeardBox,
            ground_level_delta: 0,
        };
        let beardifier = Arc::new(Beardifier::new(
            vec![piece],
            Vec::new(),
            StructureBounds::new([-12, 48, -12], [16, 76, 16]),
        ));
        let (x, y, z) = (2, 58, 2);
        let expected = f64::from(
            beardifier
                .sample_value(
                    &mut horizon_core::density::SamplerContext::default(),
                    [x, y, z],
                )
                .unwrap(),
        );
        assert!(expected != 0.0, "piece must beard at {x},{y},{z}");
        let plain = engine.sampler().final_density(x, y, z);
        let mut bound = engine.sampler_with_beardifier(Some(beardifier));
        // Warm the branch caches in the bound
        // context first, then probe again: no stale
        // or doubled beard.
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        bound.set_beardifier(None);
        assert_eq!(bound.final_density(x, y, z), plain);
        // Chunk grid (volume form over the cached
        // branches) is deterministic across engines.
        let grid = engine.chunk(-1, 2);
        let grid_again = again.chunk(-1, 2);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in [-64, -60, -10, 0, 30, 63, 256, 319] {
                    assert_eq!(
                        grid.density(lx, y, lz),
                        grid_again.density(lx, y, lz),
                        "grid at {lx},{y},{lz}"
                    );
                }
            }
        }
    }
    #[test]
    fn bh_density_sloped_initial_core_choice_branch_caches_exact() {
        // Sloped/initial/core-choice branch cache
        // (header): the quarter-negative term inside
        // `sloped_cheese`, the clamped term inside
        // `initial_density` and the two range-choice
        // branch trees inside `core_choice` are the
        // named cached roots
        // `velors:density/sloped_cheese_term` /
        // `initial_density_term` /
        // `core_choice_surface` /
        // `core_choice_underground`, and each parent is
        // the `add`/slide/range-choice of references to
        // them. Node sharing must never change a value
        // or let a beardifier binding leak through
        // their cells (the beardifier `add` stays
        // outside `core` in the final roots): a
        // shared-context sampler probing surface height
        // (volume), preliminary level, noodle and final
        // density over one column, plus standalone
        // sloped/initial/core and the direct form,
        // stays exactly the fresh-context engine values
        // and a second same-seed engine's, across the
        // slide/noodle bands, and a bound beardifier
        // still moves final density by exactly its own
        // value, with unbinding restoring the plain
        // value.
        use horizon_core::density::DensitySampler as _;
        let engine = DensityEngine::new(42);
        let again = DensityEngine::new(42);
        let mut sampler = engine.sampler();
        for (x, z) in [(0, 0), (37, -91), (-512, 1024)] {
            let column = engine.column(x, z);
            let column_again = again.column(x, z);
            assert_eq!(
                sampler.surface_height(x, z),
                engine.surface_height(x, z),
                "surface at {x},{z}"
            );
            assert_eq!(
                sampler.preliminary_surface_level(x, z),
                engine.preliminary_surface_level(x, z),
                "preliminary shared at {x},{z}"
            );
            assert_eq!(
                engine.preliminary_surface_level(x, z),
                again.preliminary_surface_level(x, z),
                "preliminary at {x},{z}"
            );
            for y in [
                -64, -61, -60, -52, -40, -10, 0, 30, 63, 240, 256, 319,
                320,
            ] {
                assert_eq!(
                    engine.sloped_cheese(&column, y),
                    again.sloped_cheese(&column_again, y),
                    "sloped at {x},{y},{z}"
                );
                assert_eq!(
                    engine.initial_density_without_jaggedness(&column, y),
                    again
                        .initial_density_without_jaggedness(&column_again, y),
                    "initial at {x},{y},{z}"
                );
                assert_eq!(
                    engine.core_density(&column, y),
                    again.core_density(&column_again, y),
                    "core at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.noodle(x, y, z),
                    again.sampler().noodle(x, y, z),
                    "noodle shared at {x},{y},{z}"
                );
                assert_eq!(
                    sampler.final_density(x, y, z),
                    engine.final_density(x, y, z),
                    "final shared at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density(x, y, z),
                    again.final_density(x, y, z),
                    "final at {x},{y},{z}"
                );
                assert_eq!(
                    engine.final_density_direct(x, y, z),
                    again.final_density_direct(x, y, z),
                    "direct at {x},{y},{z}"
                );
            }
        }
        // Bound beardifier: the cached branches are
        // pure, so the bound value is the plain value
        // plus exactly the beardifier's own, and
        // clearing the binding (fresh context) restores
        // the plain value.
        let piece = RigidPiece {
            bounds: StructureBounds::new([0, 60, 0], [4, 64, 4]).unwrap(),
            adjustment: TerrainAdjustment::BeardBox,
            ground_level_delta: 0,
        };
        let beardifier = Arc::new(Beardifier::new(
            vec![piece],
            Vec::new(),
            StructureBounds::new([-12, 48, -12], [16, 76, 16]),
        ));
        let (x, y, z) = (2, 58, 2);
        let expected = f64::from(
            beardifier
                .sample_value(
                    &mut horizon_core::density::SamplerContext::default(),
                    [x, y, z],
                )
                .unwrap(),
        );
        assert!(expected != 0.0, "piece must beard at {x},{y},{z}");
        let plain = engine.sampler().final_density(x, y, z);
        let mut bound = engine.sampler_with_beardifier(Some(beardifier));
        // Warm the branch caches in the bound
        // context first, then probe again: no stale
        // or doubled beard.
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        assert!((bound.final_density(x, y, z) - plain - expected).abs() < 2e-4);
        bound.set_beardifier(None);
        assert_eq!(bound.final_density(x, y, z), plain);
        // Chunk grid (volume form over the cached
        // branches) is deterministic across engines.
        let grid = engine.chunk(-1, 2);
        let grid_again = again.chunk(-1, 2);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in [-64, -60, -10, 0, 30, 63, 256, 319] {
                    assert_eq!(
                        grid.density(lx, y, lz),
                        grid_again.density(lx, y, lz),
                        "grid at {lx},{y},{lz}"
                    );
                }
            }
        }
    }

    #[test]
    fn bh_density_wd5_offset_at_is_column_offset_exact() {
        // wd5: `column_from_climate` is deleted; the
        // cave-biome caller's replacement path is
        // `offset_at`, so pin it bit-identical to the
        // full column's offset across seeds and
        // negative/quart-boundary columns (the exact
        // coordinates that caller passes), not merely
        // close -- a last-bit drift could flip a biome
        // winner at a parameter-point boundary.
        for seed in [42, -1] {
            let engine = DensityEngine::new(seed);
            for (x, z) in [(0, 0), (4, -4), (-8, 12), (37, -91), (-512, 1024)] {
                let col = engine.column(x, z);
                assert!(col.offset.is_finite(), "seed {seed} {x},{z}");
                assert_eq!(
                    engine.offset_at(x, z).to_bits(),
                    col.offset.to_bits(),
                    "seed {seed} {x},{z}"
                );
            }
        }
    }

    #[test]
    fn bh_density_acc_hot_paths_exact() {
        // acc lane: the per-block paths changed shape, not
        // values. (1) `aquifer_substance` hit path is one
        // `get_mut` and the chunk key is `x >> 4` instead
        // of `div_euclid(16)`: sequential same-chunk blocks
        // (hits), alternating chunks (switch + touch), and
        // negative chunk boundaries (-1/-16/-17, where a
        // truncating division would pick the wrong chunk)
        // must all answer exactly as a fresh cache does,
        // and land in the floor-division chunk columns.
        let engine = DensityEngine::new(42);
        let mut cache = AquiferCache::new();
        let positions = [
            (0, 0, 0),
            (15, -30, 15),
            (1, 40, 1),
            (-1, -30, -1),
            (-16, 0, -16),
            (-17, -50, 3),
            (0, 0, 0),
            (-1, -30, -1),
        ];
        for (x, y, z) in positions {
            let mut fresh = AquiferCache::new();
            assert_eq!(
                engine.aquifer_substance(&mut cache, x, y, z, -1.0),
                engine.aquifer_substance(&mut fresh, x, y, z, -1.0),
                "aquifer at {x},{y},{z}"
            );
        }
        // Chunks (0,0), (-1,-1) and (-2,0): -1 and -16 are
        // chunk -1, -17 is chunk -2 (floor, not truncation).
        assert_eq!(cache.cached_chunks(), 3);
        for (cx, cz) in [(0, 0), (-1, -1), (-2, 0)] {
            assert!(
                cache.chunks.contains_key(&(engine.graph_id, cx, cz)),
                "chunk {cx},{cz} cached"
            );
        }
        // (2) `ChunkDensity::density` indexes the column
        // slice directly: exact against the checked
        // `OVERWORLD.grid_index` cell over the grid edges
        // and a stride through the interior.
        let grid = engine.chunk(-1, 2);
        for lx in [0, 1, 7, 15] {
            for lz in [0, 3, 8, 15] {
                for y in [MIN_Y, MIN_Y + 1, -1, 0, 63, 200, MAX_Y] {
                    let idx = OVERWORLD
                        .grid_index(lx, y, lz)
                        .expect("inside the overworld column");
                    assert_eq!(
                        grid.density(lx, y, lz).to_bits(),
                        f64::from(grid.grid[idx]).to_bits(),
                        "density at {lx},{y},{lz}"
                    );
                    assert_eq!(
                        grid.is_solid(lx, y, lz),
                        grid.grid[idx] > 0.0,
                        "is_solid at {lx},{y},{lz}"
                    );
                }
            }
        }
    }

    #[test]
    fn bh_density_climate_flip_quart_seam_and_bds_gate() {
        // Flip-prep lane (header): the seam the BDS-gated
        // router-climate flip must call. (1) Quart snap:
        // every block in a quart cell -- positive and
        // negative cells, where a truncating snap would
        // land in the wrong cell -- returns bit-identical
        // climate + depth, exactly `climate()`/`depth()` at
        // the quart origin, so the flip cannot move the
        // sample position inside the cell the way raw
        // `climate(block_x, block_z)` would. (2) Gate: the
        // synthetic counts below are logic fixtures only,
        // NOT BDS data; they pin that no-harvest, empty,
        // surface-only, cave-only and flipping evidence
        // are never ready, so zero flips cannot pass
        // vacuously before a real harvest exists.
        let engine = DensityEngine::new(42);
        for (ox, oy, oz) in [(36, 64, -92), (-16, -64, 4), (0, -4, 0)] {
            let column = engine.column(ox, oz);
            let expected_climate = engine.climate(ox, oz);
            let expected_depth = engine.depth(&column, oy);
            for dx in 0..4 {
                for dy in 0..4 {
                    for dz in 0..4 {
                        let (climate, depth) = engine
                            .climate_quart_at_block(
                                ox + dx,
                                oy + dy,
                                oz + dz,
                            );
                        assert_eq!(
                            climate.map(f64::to_bits),
                            expected_climate.map(f64::to_bits),
                            "climate in cell {ox},{oy},{oz} +{dx},{dy},{dz}"
                        );
                        assert_eq!(
                            depth.to_bits(),
                            expected_depth.to_bits(),
                            "depth in cell {ox},{oy},{oz} +{dx},{dy},{dz}"
                        );
                    }
                }
            }
        }
        // No harvest yet: the honest default is not ready.
        assert!(!ClimateFlipEvidence::default().ready());
        assert_eq!(
            ClimateFlipEvidence::default().compared_quart_cells(),
            0
        );
        for evidence in [
            // Surface-only and cave-only harvests cannot
            // prove the other depth regime.
            ClimateFlipEvidence {
                surface_quart_cells: 1,
                cave_quart_cells: 0,
                biome_id_flips: 0,
            },
            ClimateFlipEvidence {
                surface_quart_cells: 0,
                cave_quart_cells: 1,
                biome_id_flips: 0,
            },
            // Any flip blocks the switch (header step 2).
            ClimateFlipEvidence {
                surface_quart_cells: 1,
                cave_quart_cells: 1,
                biome_id_flips: 1,
            },
        ] {
            assert!(!evidence.ready(), "{evidence:?} must not flip");
        }
        let complete = ClimateFlipEvidence {
            surface_quart_cells: 1,
            cave_quart_cells: 1,
            biome_id_flips: 0,
        };
        assert_eq!(complete.compared_quart_cells(), 2);
        assert!(complete.ready());
    }

    #[test]
    fn bh_density_surface_heights_single_pass_exact() {
        // `surface_heights` is one `chunks_exact` pass now,
        // not 256 `surface_height` calls: pin it exact
        // against the per-column form and against an
        // independently computed expectation on a synthetic
        // grid (no engine sample, so every column's top is
        // known by construction). Each column's top index
        // is its grid column number `lx + lz * 16`, all
        // distinct, so any transpose slip between grid
        // order and the `lx * 16 + lz` output index moves
        // a height and fails. Edge columns: all-negative
        // and zero-only columns have no surface (solid is
        // strictly `> 0.0`), a NaN above the top is not
        // solid, and a top at the last cell is `MAX_Y`.
        let height = OVERWORLD.grid_height();
        let mut grid = vec![-1.0f32; OVERWORLD.grid_len()];
        let mut expected = [None; 256];
        for lz in 0..16usize {
            for lx in 0..16usize {
                let column = lx + lz * 16;
                grid[column * height + column] = 1.0;
                expected[lx * 16 + lz] = Some(MIN_Y + column as i32);
            }
        }
        // (0, 0): no positive cell at all.
        grid[0] = -1.0;
        expected[0] = None;
        // (1, 0): zero is not solid.
        grid[height + 1] = 0.0;
        expected[16] = None;
        // (2, 0): NaN above the known top stays air.
        grid[2 * height + height - 1] = f32::NAN;
        // (15, 15): top at the ceiling cell.
        grid[255 * height + height - 1] = 1.0;
        expected[15 * 16 + 15] = Some(MAX_Y);
        let chunk = ChunkDensity { cx: 0, cz: 0, grid };
        let heights = chunk.surface_heights();
        assert_eq!(heights, expected);
        for lz in 0..16 {
            for lx in 0..16 {
                assert_eq!(
                    heights[(lx * 16 + lz) as usize],
                    chunk.surface_height(lx, lz),
                    "surface_heights transpose at {lx},{lz}"
                );
            }
        }
    }

    #[test]
    fn bh_density_aquifer_cache_fast_key_hash_exact() {
        // The chunk map's deterministic Fx-style key
        // hasher must not collapse distinct chunk keys
        // (negative coordinates included), and the
        // position+remove `touch` must keep exact values
        // and recency order across alternating chunk
        // switches, where the touched key sits at the
        // back of the deque.
        use std::hash::{Hash, Hasher};
        let mut seen = std::collections::HashSet::new();
        for cx in -32..32 {
            for cz in -32..32 {
                let mut hasher = AquiferKeyHasher::default();
                (1u64, cx, cz).hash(&mut hasher);
                seen.insert(hasher.finish());
            }
        }
        assert_eq!(
            seen.len(),
            4096,
            "chunk-key hashes distinct over the grid"
        );
        let engine = DensityEngine::new(42);
        let mut cache = AquiferCache::new();
        for cx in [0, -1, 0, -1, 0] {
            let mut fresh = AquiferCache::new();
            assert_eq!(
                engine.aquifer_substance(
                    &mut cache,
                    cx * 16 + 1,
                    -30,
                    1,
                    -1.0,
                ),
                engine.aquifer_substance(
                    &mut fresh,
                    cx * 16 + 1,
                    -30,
                    1,
                    -1.0,
                ),
                "alternating chunk {cx}"
            );
        }
        assert_eq!(cache.cached_chunks(), 2);
        assert_eq!(
            cache.order.iter().copied().collect::<Vec<_>>(),
            vec![(engine.graph_id, -1, 0), (engine.graph_id, 0, 0)],
            "most-recently-queried chunk at the back"
        );
    }

    #[test]
    fn bh_density_sampler_column_last_memo_exact() {
        // Last-column memo lane (header): repeats of the
        // last column skip the map hash and misses hash
        // once via `entry`, but every returned column must
        // stay bit-identical to the fresh-context engine
        // column -- across immediate repeats, alternation
        // back to a non-last cached column, a beardifier
        // rebind (column roots carry no beardifier node,
        // so the memo cannot go stale) and `clear` (which
        // must drop the memo with the map).
        let engine = DensityEngine::new(42);
        let piece = RigidPiece {
            bounds: StructureBounds::new([0, 200, 0], [4, 204, 4]).unwrap(),
            adjustment: TerrainAdjustment::BeardBox,
            ground_level_delta: 0,
        };
        let beardifier = Arc::new(Beardifier::new(
            vec![piece],
            Vec::new(),
            StructureBounds::new([-12, 188, -12], [16, 216, 16]),
        ));
        let mut sampler = engine.sampler_with_beardifier(Some(beardifier));
        let assert_exact = |got: Column, x: i32, z: i32| {
            let fresh = engine.column(x, z);
            assert_eq!((got.x, got.z), (x, z), "coords at {x},{z}");
            for (name, a, b) in [
                ("temperature", got.temperature, fresh.temperature),
                ("vegetation", got.vegetation, fresh.vegetation),
                ("continents", got.continents, fresh.continents),
                ("erosion", got.erosion, fresh.erosion),
                ("ridges", got.ridges, fresh.ridges),
                ("ridges_folded", got.ridges_folded, fresh.ridges_folded),
                ("offset", got.offset, fresh.offset),
                ("factor", got.factor, fresh.factor),
                ("jaggedness", got.jaggedness, fresh.jaggedness),
                ("jagged_term", got.jagged_term, fresh.jagged_term),
            ] {
                assert_eq!(
                    a.to_bits(),
                    b.to_bits(),
                    "{name} at {x},{z}"
                );
            }
        };
        for (x, z) in [
            (2, 2),
            (2, 2),
            (-13, 7),
            (2, 2),
            (100, -57),
            (100, -57),
            (-13, 7),
        ] {
            assert_exact(sampler.column(x, z), x, z);
        }
        // The map still owns one entry per distinct
        // column; the memo is only the last one returned.
        assert_eq!(sampler.columns.len(), 3);
        let last = sampler.last_column.expect("memo after queries");
        assert_eq!((last.x, last.z), (-13, 7));
        // Rebind: the memo survives and stays exact.
        sampler.set_beardifier(None);
        assert_exact(sampler.column(-13, 7), -13, 7);
        // Clear drops memo and map together; the next
        // query recomputes through the entry miss path.
        sampler.clear();
        assert!(sampler.last_column.is_none());
        assert!(sampler.columns.is_empty());
        assert_exact(sampler.column(-13, 7), -13, 7);
        assert_eq!(sampler.columns.len(), 1);
    }

    #[test]
    fn bh_density_aquifer_touch_back_scan_exact() {
        // touch lane (header): searching `order` from the
        // back must keep recency exact -- alternation
        // between the two most recent of eight cached
        // columns (the
        // touched key second-from-back, where the former
        // front scan compared 7 of 8 keys), a switch to
        // the oldest column, and an uncached key leaving
        // the order untouched (pushing it would break
        // the order == cached-keys invariant eviction
        // relies on).
        let engine = DensityEngine::new(42);
        let mut cache = AquiferCache::new();
        let key = |cx: i32| (engine.graph_id, cx, 0);
        let order = |cache: &AquiferCache| {
            cache.order.iter().copied().collect::<Vec<_>>()
        };
        for cx in 0..8 {
            let _ = engine.aquifer_substance(
                &mut cache,
                cx * 16 + 1,
                -30,
                1,
                -1.0,
            );
        }
        assert_eq!(
            order(&cache),
            (0..8).map(key).collect::<Vec<_>>()
        );
        // Alternate the two most recent columns: exact
        // order after every switch, values vs fresh cache.
        for cx in [6, 7, 6, 7] {
            let mut fresh = AquiferCache::new();
            assert_eq!(
                engine.aquifer_substance(
                    &mut cache,
                    cx * 16 + 1,
                    -30,
                    1,
                    -1.0,
                ),
                engine.aquifer_substance(
                    &mut fresh,
                    cx * 16 + 1,
                    -30,
                    1,
                    -1.0,
                ),
                "alternating chunk {cx}"
            );
            let other = if cx == 6 { 7 } else { 6 };
            let mut expected: Vec<_> = (0..6).map(key).collect();
            expected.push(key(other));
            expected.push(key(cx));
            assert_eq!(order(&cache), expected, "order after {cx}");
        }
        // Switch to the oldest column: it alone moves to
        // the back.
        let _ = engine.aquifer_substance(&mut cache, 1, -30, 1, -1.0);
        let mut expected: Vec<_> = (1..8).map(key).collect();
        expected.push(key(0));
        assert_eq!(order(&cache), expected);
        // Uncached keys: touch is a no-op, and the order
        // is still exactly the cached keys, no duplicates.
        cache.touch(key(99));
        cache.touch((engine.graph_id + 1, 0, 0));
        assert_eq!(order(&cache), expected);
        assert_eq!(cache.cached_chunks(), 8);
        let mut ordered = order(&cache);
        let mut cached: Vec<_> =
            cache.chunks.keys().copied().collect();
        ordered.sort_unstable();
        cached.sort_unstable();
        assert_eq!(ordered, cached);
    }
}
