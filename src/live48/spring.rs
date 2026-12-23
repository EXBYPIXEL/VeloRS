//! live48 lane: fluid springs (`minecraft:spring_feature`).
//!
//! Vendored source (read, not copied):
//! `crates/horizon-world/src/worldgen/spring.rs` (116 lines:
//! `SpringFeature::from_json` / `SpringFeature::place`).
//! Horizon's own code makes every decision: the block above
//! must be in `valid_blocks`, the block below too when
//! `requires_block_below`, the origin must be air or a valid
//! block, and among the five neighbours (west/east/north/
//! south/below — above is not counted) exactly `rock_count`
//! must be valid and exactly `hole_count` must be air. On a
//! pass it writes the fluid source block (flags 2) and calls
//! `schedule_fluid_tick(origin, fluid, 0)`. This file is only
//! the Bedrock boundary: a synthetic Java registry so the
//! configured feature decodes, a `FeatureWorld +
//! PlacementContext` that classifies caller terrain as
//! air / valid / other and records Horizon's write and fluid
//! tick, Bedrock names for the two fluids, and (passes 3-4)
//! the drain contract below. Nothing here stamps a chunk or rolls
//! placement attempts; the caller owns both.
//!
//! WATER + OVERWORLD/FROZEN LAVA LIVE, NETHER NOT
//! (re-grep 2026-12-16, this lane; the integrator
//! patch an earlier pass proposed here has landed in
//! the shared file, so it is no longer reproduced):
//! production caller outside `src/live48/` is
//! `Gen::decorate_fluid_springs`
//! (`src/worldgen.rs:10907`), which loops water then
//! overworld lava — `(SpringConfig::water(),
//! SPRING_WATER_VALID_BLOCKS, SPRING_WATER_ATTEMPTS,
//! SPRING_WATER_Y)` then `(SpringConfig::
//! lava_overworld(), SPRING_LAVA_OVERWORLD_VALID_
//! BLOCKS, SPRING_LAVA_ATTEMPTS, SPRING_LAVA_Y)`
//! (constants worldgen.rs:6660, documented defaults,
//! NOT a vanilla rate) — on one `frng` stream, each
//! count + in_square + height_uniform via
//! `placed_positions`, calling
//! `place_spring_named_boundary` (:10937) over the
//! vegetation snapshot and consuming stamp +
//! fluid-tick queue together (`put` overlay,
//! `queue_fluid_update`, fold back
//! `fluid.short_name()` so a lava stamp never reads
//! back as water). Dispatched at decoration step 8:
//! `bedrock_horizon:fluid_springs` in every biome
//! row when `options.decoration`
//! (`decoration_feature_table`, worldgen.rs:7986;
//! dispatch arm :8688). The cache-proof drain half
//! is also wired: `requeue_fluid_source_runtimes`
//! in `Gen::generate` (worldgen.rs:11653, right
//! after `chunk_overlay` :11638), queueing exact
//! water AND lava source runtimes. Output effect:
//! accepted water/lava cavities stamp
//! `minecraft:water`/`minecraft:lava` into the
//! decoration overlay and queue a fluid tick.
//! NOT phone-verified. The features.rs
//! `decoration_spring_*_attempts` entries are
//! test-only (core-tests); production calls this
//! module directly. FROZEN WIRED (G6 spring lane):
//! `decorate_fluid_springs` runs a third loop tuple
//! `(SpringConfig::lava_frozen(),
//! SPRING_LAVA_FROZEN_VALID_BLOCKS,
//! SPRING_LAVA_FROZEN_ATTEMPTS, SPRING_LAVA_FROZEN_Y)`
//! (25 / cave-vegetation band, documented defaults
//! mirroring lava, NOT a vanilla rate), gating each
//! attempt after `placed_positions` draws on
//! [`spring_lava_frozen_biome`]`(biome_name(col.biome))`
//! so the frng stream is biome-independent. The
//! snapshot half landed too: Bedrock `snow` (full
//! block) reads `snow_block` and `powder_snow` is
//! allowlisted in `vegetation_snapshot_name`, so the
//! frozen trio can count as rock. Nether lava stays blocked on the dim-0-only
//! drain (below, ii) plus its own valid-block/
//! placed data, not carried here.
//!
//! Fluid-drain contract (pass 3, pinned down pass 4
//! against the current tree): a stamped source that never fluid-ticks never
//! flows, and Horizon's `schedule_fluid_tick(.., 0)` has no
//! direct Bedrock sink at generation time. The drain that
//! does exist is the aquifer carry, and springs must ride
//! it — do not invent a second scheduler:
//! `Gen::aquifer_fluid_updates: Vec<(i32,i32,i32)>` -> `Gen::take_aquifer_fluid_updates`
//! (worldgen.rs:1831, sorted + deduped) ->
//! `World::chunk` (server.rs:~498, dim 0 only)
//! stores per chunk ->
//! `materialise_chunk` (in server.rs; grep the symbol —
//! its line shifts under parallel lanes. The drain loop
//! itself is not dim-gated — it is effectively dim-0-only
//! because `World::chunk` only stores entries on the
//! dim-0 generate path, so other dims always take an
//! empty vec) drains via
//! `World::take_aquifer_fluid_updates` (server.rs:396),
//! re-checks the live block is water/lava/flowing_*, and
//! schedules `TickKind::Fluid` with
//! `block_tick::fluid_delay` (block_tick.rs:3626: water 5t,
//! lava 30t overworld / 10t nether). Consequences, honestly:
//! (i) Horizon's delay 0 is NOT honoured — the queue carries
//! positions only and materialise recomputes the delay, so a
//! spring starts flowing 5t/30t after its chunk first goes
//! live, not at generation; that matches vanilla
//! postprocessing timing, but it is not delay 0.
//! (ii) Dim 0 only: nether/end chunks never enter this drain
//! (`dimensions::generate_dimension_chunk_options` path), so
//! nether lava springs stamped today would sit inert until a
//! neighbour update — a server-lane blocker, not fixable in
//! this file. (iii) `generate` prunes the queue
//! (worldgen.rs:11909) to this chunk's cells whose final
//! block is still `minecraft:water`/`minecraft:lava`, so a
//! spring stamped into a neighbour chunk from this chunk's
//! decoration (margin 12) is pruned here and must be queued
//! by that neighbour's own generate. (iv) THE CACHE HOLE:
//! `cached_decoration` (worldgen.rs:11253) caches only
//! `OverlayVec` ((pos, runtime) pairs); on a cache hit
//! `decorate_chunk` never re-runs, so a spring queued during
//! the cache-miss generate is stamped from cache on every
//! later generate with NO queue entry — source placed, tick
//! lost, exactly the carver caveat already documented on
//! `take_aquifer_fluid_updates`. Fix carried here:
//! [`requeue_fluid_sources`] re-derives queue entries from
//! the final overlay's source cells on every generate
//! (cache hit or miss), deduped against the queue, so the
//! integrator never relies on the placement-time push alone.
//! Pass-6 exactness fix: the name-based scan over-queues —
//! canonical Bedrock enumerates `minecraft:water`/`lava`
//! at EVERY `liquid_depth` (registry.rs same-name test), so
//! `by_hash` name alone cannot tell a source from a
//! depth>0 cell; the :11909 prune (exact `rt_water`/
//! `rt_lava` runtime) dropped those, so it was harmless,
//! but the integrator should use
//! [`requeue_fluid_source_runtimes`] with the exact source
//! runtimes and queue only true sources. The name-based
//! [`requeue_fluid_sources`] stays for name-only callers.
//! Pass-4 pinning of WHERE: the one correct call site is
//! `Gen::generate` immediately after
//! `let overlay = self.chunk_overlay(cx, cz, structures)`
//! (worldgen.rs:11638) — `chunk_overlay` (:11327) runs on
//! EVERY generate, merges the 3x3 cached decoration +
//! underground + structure overlays, clips to the centre
//! chunk, and applies falling-support validation, so its
//! output is the final merged overlay (unique positions,
//! structure overwrites already resolved: a spring a
//! structure replaced with stone is not re-queued, and a
//! structure's own water/lava source is queued, which is
//! vanilla postprocessing behaviour anyway). Calling it
//! inside `decorate_chunk`/`cached_decoration` would
//! reintroduce the cache hole (miss-only) and queue
//! margin cells the prune then drops. Later passes can
//! still overwrite a queued source (`place_blue_ice`
//! :11894, `freeze_top_layer` :11897,
//! `validate_chunk_features` :11898, `features::fix_chunk`
//! :11903, all before the :11909 prune) — the prune's final-block
//! check is the safety net for every stale entry, which
//! is why this contract needs no removal API: queue
//! freely, prune decides. Queue order/duplicates are
//! likewise non-contractual: aquifer fill pushes raw
//! duplicates after the requeue point and
//! `take_aquifer_fluid_updates` sorts+dedups. Lifecycle
//! edges: `generate` clears the queue first (:11627) and
//! flat/void returns before `chunk_overlay`, so no stale
//! or flat-world entries; `World::chunk` stores entries
//! only on a generate (cache miss) and
//! `materialise_chunk` drains once per chunk lifetime
//! (`materialised_chunks` guard) — an entry re-stored by
//! a regenerate after first materialise is orphaned in
//! the map, harmless (the fluid already ticked;
//! `apply_config` clears the map), while after a restart
//! materialise runs again and the re-derived tick on an
//! at-rest source is a no-op flow check, as vanilla
//! postprocessing on reload.
//! Pass-8 ordering recheck of `generate` around the
//! pinned call site (the old chunk-fill aquifer pushes
//! are gone; fill marks now arrive via the material-stage
//! `postprocessing_positions` extend at :11845): requeue
//! at :11653 runs BEFORE that extend, and the overlay is
//! stamped over the staged terrain unconditionally at
//! :11875 after extraction — so a re-queued overlay source
//! wins over terrain fill, and only the later
//! `place_blue_ice` / `freeze_top_layer` /
//! `validate_chunk_features` / `fix_chunk` passes can
//! overwrite it, all before the :11909 prune. The raw
//! duplicates the :11845 extend adds are exactly why
//! queue order/dedup stays non-contractual (above).
//! Also gated upstream: `chunk_overlay` only merges
//! cached decoration when `options.trees ||
//! options.decoration`, so with decoration off no spring
//! is stamped or re-queued — the integrator's attempt
//! loop inherits that gate for free by living in
//! `decorate_chunk`, and must not queue from anywhere
//! else to "compensate".
//! (v) features.rs route (pass-8 correction — the sinks
//! are no longer no-ops): its `schedule_fluid_tick` /
//! `mark_postprocessing` (features.rs:4695/4686) now
//! RECORD into `HorizonFeatureSideEffects`, and
//! `Gen::apply_feature_side_effects` (worldgen.rs:1902)
//! routes recorded fluid ticks, bounds-clipped, into this
//! same aquifer queue (delay still dropped, consequence
//! i). That route is therefore no longer lossy, but it
//! buys springs nothing over `queue_fluid_update` and
//! does NOT remove the cache hole (iv): effects recorded
//! during a cache-miss `decorate_chunk` are not replayed
//! on a cache hit, so the per-generate requeue below is
//! required whichever push the integrator uses.
//!
//! Water + overworld-lava wiring is done (header
//! top), and the per-generate requeue call it relies
//! on exists (worldgen.rs:11653) queueing lava
//! source runtimes too, so a stamped lava spring
//! drains with no further drain work in the
//! overworld.
//!
//! Still blocked, honestly: (a) frozen lava has no
//! production caller / biome gate and nether lava
//! no drain or data (header top); (b) classification
//! reads the vegetation snapshot
//! (`decorate_fluid_springs` body): density-cave
//! voids and decoration-overlay cells read by real
//! name, stone/deepslate below the top read valid, but
//! the underground overlay (carvers/ores/cave
//! decoration) is not merged there, so carver-only air
//! can read as stone and an ore/blob wall as its stone
//! family — cavity acceptance is therefore narrower
//! than vanilla underground, for water today and lava
//! after wiring; (c) vanilla placement (attempts per
//! chunk, height ranges, biome filtering) is
//! placed-feature data, not in the vendored
//! `spring.rs`, and no datapack JSON ships in this
//! tree — attempt counts stay documented defaults to
//! calibrate against BDS; (d) lava valid-block lists
//! below are derived from the vanilla configured-
//! feature history (see their doc), not transcribed
//! from an in-repo datapack — BDS diff owed before
//! anyone calls the result vanilla; (e) nether drain
//! (ii above) and nether spring data.

use std::collections::HashMap;

/// The vendored feature type, re-exported so a caller with
/// real Horizon bindings can decode/place without naming
/// the vendored crate. `SpringFeature::from_json(json,
/// bindings)` and `feature.place(world, pos)` are the real
/// API; the synthetic-registry entry below is for Bedrock
/// callers who have neither bindings nor a Java registry.
pub use horizon_world::worldgen::spring::SpringFeature;

/// Which fluid a spring writes. Vanilla springs are water
/// or lava sources; Horizon's `FluidKind` also has flowing
/// and mod forms, which no vanilla spring config uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpringFluid {
    Water,
    Lava,
}

impl SpringFluid {
    /// Bedrock block name to stamp for the source cell.
    pub fn bedrock_name(&self) -> &'static str {
        match self {
            SpringFluid::Water => "minecraft:water",
            SpringFluid::Lava => "minecraft:lava",
        }
    }

    /// Short (unprefixed) source name, for snapshot
    /// fold-back: the decoration snapshot reads short
    /// names, so a stamped spring must fold back as
    /// `"water"`/`"lava"` (Other for later attempts),
    /// never hardcoded to water once lava is wired.
    pub fn short_name(&self) -> &'static str {
        match self {
            SpringFluid::Water => "water",
            SpringFluid::Lava => "lava",
        }
    }

    /// Horizon's fluid kind, as carried by the scheduled
    /// tick `place` requests.
    pub fn fluid_kind(
        &self,
    ) -> horizon_world::fluid::FluidKind {
        match self {
            SpringFluid::Water => {
                horizon_world::fluid::FluidKind::Water
            }
            SpringFluid::Lava => {
                horizon_world::fluid::FluidKind::Lava
            }
        }
    }
}

/// One configured spring, mirroring Horizon's JSON fields
/// (`state`, `requires_block_below`, `rock_count`,
/// `hole_count`). `valid_blocks` is not a field: it reaches
/// Horizon through the caller's classification (see
/// [`SpringCell`]), because the synthetic registry collapses
/// every valid block to one proxy state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpringConfig {
    pub fluid: SpringFluid,
    pub requires_block_below: bool,
    pub rock_count: i32,
    pub hole_count: i32,
}

impl SpringConfig {
    /// Vanilla `spring_water` shape: block below required,
    /// 4 rock neighbours, 1 hole. Lava springs differ in
    /// fluid and `requires_block_below: false`.
    pub const fn water() -> Self {
        Self {
            fluid: SpringFluid::Water,
            requires_block_below: true,
            rock_count: 4,
            hole_count: 1,
        }
    }

    /// Vanilla `spring_lava_overworld` shape: lava,
    /// NO block below required (a lava spring can sit
    /// over its one hole), 4 rock, 1 hole. Pair with
    /// [`SPRING_LAVA_OVERWORLD_VALID_BLOCKS`]. Live
    /// in production after water (module header).
    pub const fn lava_overworld() -> Self {
        Self {
            fluid: SpringFluid::Lava,
            requires_block_below: false,
            rock_count: 4,
            hole_count: 1,
        }
    }

    /// Vanilla `spring_lava_frozen` shape: same counts
    /// as overworld lava; only the valid-block list
    /// ([`SPRING_LAVA_FROZEN_VALID_BLOCKS`]) and the
    /// caller's biome gate (jagged/frozen peaks, snowy
    /// slopes, grove) differ. No production caller
    /// yet — gate owed (module header).
    pub const fn lava_frozen() -> Self {
        Self::lava_overworld()
    }
}

/// What the caller's terrain looks like to Horizon's cavity
/// check. Only three answers matter: air (counts as a hole;
/// a legal origin), valid (in the configured
/// `valid_blocks`; counts as rock, required above and
/// optionally below, a legal origin), and other (neither;
/// an illegal origin and counts for neither total).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpringCell {
    Air,
    Valid,
    Other,
}

/// Vanilla `spring_water` `valid_blocks`, as Bedrock names
/// for [`classify_name`]. Data, not logic: Horizon still
/// makes every placement decision.
pub const SPRING_WATER_VALID_BLOCKS: &[&str] = &[
    "minecraft:stone",
    "minecraft:granite",
    "minecraft:diorite",
    "minecraft:andesite",
    "minecraft:deepslate",
    "minecraft:tuff",
    "minecraft:calcite",
    "minecraft:dirt",
    "minecraft:snow_block",
    "minecraft:powder_snow",
    "minecraft:packed_ice",
];

/// Vanilla `spring_lava_overworld` `valid_blocks`, as
/// Bedrock names for [`classify_name`]: the water list
/// MINUS the snow trio (`snow_block`, `powder_snow`,
/// `packed_ice`). Provenance, honestly: no datapack
/// JSON ships in this tree; derived 2026-12-16 from
/// the vanilla configured-feature history (Minecraft
/// Wiki, Spring): 21w42a lava gained calcite/dirt/
/// powder_snow/packed_ice, 21w43a split the snow trio
/// into `spring_lava_frozen`, and 1.18-pre3 removed
/// the trio from regular lava again — leaving exactly
/// these eight. BDS diff owed (module header, blocked
/// item d); do not call this vanilla-verified.
pub const SPRING_LAVA_OVERWORLD_VALID_BLOCKS: &[&str] = &[
    "minecraft:stone",
    "minecraft:granite",
    "minecraft:diorite",
    "minecraft:andesite",
    "minecraft:deepslate",
    "minecraft:tuff",
    "minecraft:calcite",
    "minecraft:dirt",
];

/// Vanilla `spring_lava_frozen` `valid_blocks`: only
/// the snow trio regular lava lost in 1.18-pre3 (see
/// [`SPRING_LAVA_OVERWORLD_VALID_BLOCKS`] provenance).
/// The caller must ALSO biome-gate frozen attempts
/// (jagged/frozen peaks, snowy slopes, grove); this
/// list alone in every biome would stamp lava in any
/// snow-block cavity. BDS diff owed.
pub const SPRING_LAVA_FROZEN_VALID_BLOCKS: &[&str] = &[
    "minecraft:snow_block",
    "minecraft:powder_snow",
    "minecraft:packed_ice",
];

/// Biomes `spring_lava_frozen` is placed in
/// (vanilla biome set for the frozen lava
/// spring), spelled as `worldgen::biome_name`
/// spells ids 182-185 so the integrator can gate
/// on `biome_name(col.biome)` with no new table.
/// Data only: the caller owns the gate (module
/// header, frozen integrator patch); attempts in
/// any other biome must be skipped, never run
/// through the every-biome water/lava loop.
pub const SPRING_LAVA_FROZEN_BIOMES: &[&str] = &[
    "jagged_peaks",
    "frozen_peaks",
    "snowy_slopes",
    "grove",
];

/// True when `biome` (short name, `minecraft:`
/// prefix optional) is a frozen-lava biome
/// ([`SPRING_LAVA_FROZEN_BIOMES`]). Unknown or
/// empty names are false: fail closed, so a
/// biome-id drift stamps no lava.
pub fn spring_lava_frozen_biome(biome: &str) -> bool {
    let short = biome
        .strip_prefix("minecraft:")
        .unwrap_or(biome);
    SPRING_LAVA_FROZEN_BIOMES.contains(&short)
}

/// Classify a Bedrock block name (with or without the
/// `minecraft:` prefix) against a valid-block list. Air
/// spellings are `Air`; listed names are `Valid`;
/// everything else — including flowing water/lava, which
/// vanilla does not list — is `Other`. The three-cell
/// collapse assumes `valid_blocks` contains no air/fluid
/// name (true of every vanilla spring list): air spelling
/// wins over listing, since one cell cannot count as both
/// rock and hole here the way Horizon's separate sets
/// could. One spelling alias: Bedrock `snow` is the
/// full snow block (Java `snow_block`, the spelling
/// the valid lists carry; `minecraft:snow_block` is
/// not a Bedrock block), so `snow` matches a listed
/// `snow_block` and vice versa — a direct
/// Bedrock-name caller classifies snow terrain
/// valid, while `snow_layer` (the layer) never
/// aliases and stays Other.
pub fn classify_name(
    name: &str,
    valid_blocks: &[&str],
) -> SpringCell {
    fn canonical(short: &str) -> &str {
        if short == "snow" {
            "snow_block"
        } else {
            short
        }
    }
    let short = canonical(
        name.strip_prefix("minecraft:")
            .unwrap_or(name));
    if matches!(short, "air" | "cave_air" | "void_air") {
        return SpringCell::Air;
    }
    let listed = valid_blocks.iter().any(|valid| {
        canonical(
            valid.strip_prefix("minecraft:")
                .unwrap_or(valid)) == short
    });
    if listed {
        SpringCell::Valid
    } else {
        SpringCell::Other
    }
}

/// A spring Horizon placed: stamp `fluid` at `pos` with
/// Horizon's write `write_flags` (2), then queue its fluid
/// tick on the aquifer drain
/// ([`SpringPlacement::queue_fluid_update`]); `tick_delay`
/// is Horizon's 0, recorded but not honoured by the drain
/// (module header, consequence i). Prefer
/// [`SpringPlacement::boundary_output`] /
/// [`place_spring_boundary`], which hand the integrator the
/// stamp and the tick as one complete value so neither half
/// can be applied without the other (no drain-only use).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpringPlacement {
    pub pos: [i32; 3],
    pub fluid: SpringFluid,
    pub write_flags: i32,
    pub tick_delay: i32,
}

/// The complete Bedrock-boundary output of one accepted
/// spring: everything Horizon decided, in caller-ready
/// form, as a single value. `stamp` is the overlay entry
/// `(pos, bedrock_name)` to write, `write_flags` is
/// Horizon's `set_block` flags (2), and `fluid_tick` is
/// the position to queue on the aquifer drain with
/// Horizon's `tick_delay` (0, recorded; the drain
/// recomputes the delay, module header consequence i).
/// Stamp and tick positions are the same cell by
/// construction — [`place_spring`] hard-checks Horizon's
/// write and tick against the origin before this exists.
/// Applying only the queue half (drain-only) or only the
/// stamp half is exactly the bug this type prevents:
/// use [`SpringBoundaryOutput::apply`] for a name overlay,
/// or consume `stamp` + `fluid_tick` together for a
/// runtime overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpringBoundaryOutput {
    pub placement: SpringPlacement,
    pub stamp: ((i32, i32, i32), &'static str),
    pub write_flags: i32,
    pub fluid_tick: (i32, i32, i32),
    pub tick_delay: i32,
}

impl SpringBoundaryOutput {
    /// Apply stamp and fluid tick together: write `stamp`
    /// into a name overlay (replacing any entry at the
    /// same position, so the overlay stays unique per
    /// cell) and queue `fluid_tick` on the aquifer drain
    /// (deduped, like
    /// [`SpringPlacement::queue_fluid_update`]). Returns
    /// `(stamped, queued)`: `stamped` is false only when
    /// the identical entry was already present, `queued`
    /// false only when the tick was already queued — so a
    /// repeated apply is idempotent and reports so.
    #[cfg(all(test, feature = "g6-tests"))]
    pub fn apply(
        &self,
        overlay: &mut Vec<((i32, i32, i32), &'static str)>,
        queue: &mut Vec<(i32, i32, i32)>,
    ) -> (bool, bool) {
        let stamped =
            match overlay.iter_mut().find(|(pos, _)| {
                *pos == self.stamp.0
            }) {
                Some(entry) if entry.1 == self.stamp.1 => {
                    false
                }
                Some(entry) => {
                    entry.1 = self.stamp.1;
                    true
                }
                None => {
                    overlay.push(self.stamp);
                    true
                }
            };
        let queued =
            self.placement.queue_fluid_update(queue);
        (stamped, queued)
    }
}

impl SpringPlacement {
    /// Queue this spring's fluid tick on the existing
    /// aquifer drain: push `pos` onto
    /// `Gen::aquifer_fluid_updates` (the
    /// `Vec<(i32, i32, i32)>` `take_aquifer_fluid_updates`
    /// drains; see module header). Positions only — the
    /// server recomputes the delay at materialise
    /// (`fluid_delay`: water 5t, lava 30t/10t), so
    /// `tick_delay` (Horizon's 0) is recorded, not queued.
    /// Deduped: queueing the same placement twice (e.g.
    /// placement push + [`requeue_fluid_sources`] scan)
    /// yields one entry. Returns true if newly queued.
    /// NOTE: this push alone does not survive a decoration
    /// cache hit — pair it with [`requeue_fluid_sources`]
    /// per generate (module header, cache hole iv).
    pub fn queue_fluid_update(
        &self,
        queue: &mut Vec<(i32, i32, i32)>,
    ) -> bool {
        let pos = (self.pos[0], self.pos[1], self.pos[2]);
        if queue.contains(&pos) {
            return false;
        }
        queue.push(pos);
        true
    }

    /// The complete boundary output for this placement
    /// (stamp + write flags + fluid tick, one value; see
    /// [`SpringBoundaryOutput`]).
    pub fn boundary_output(&self) -> SpringBoundaryOutput {
        let pos = (self.pos[0], self.pos[1], self.pos[2]);
        SpringBoundaryOutput {
            placement: *self,
            stamp: (pos, self.fluid.bedrock_name()),
            write_flags: self.write_flags,
            fluid_tick: pos,
            tick_delay: self.tick_delay,
        }
    }
}

/// True for a fluid SOURCE block name (`minecraft:water`
/// / `minecraft:lava`, prefix optional, exact lowercase —
/// Bedrock registry names are lowercase, so no case
/// folding). Flowing names are false: mid-flow state the
/// fluid engine reschedules itself, and `generate`'s
/// prune (final block must be exactly the source runtime)
/// would drop them anyway. Name-only caveat (pass 6):
/// canonical `minecraft:water`/`lava` exist at every
/// `liquid_depth`, so a depth>0 runtime also passes this
/// name test — over-queueing the prune then drops. Prefer
/// [`requeue_fluid_source_runtimes`] where runtimes are
/// available. This predicate is the drain contract's name
/// half; the position half is the queue.
#[cfg(all(test, feature = "g6-tests"))]
pub fn is_fluid_source_name(name: &str) -> bool {
    matches!(
        name.strip_prefix("minecraft:").unwrap_or(name),
        "water" | "lava")
}

/// Cache-proof fluid-drain re-derivation (module header,
/// cache hole iv + pass-4 call-site pinning): scan the
/// FINAL merged overlay (`Gen::chunk_overlay` output, not
/// a raw decoration vec) as `((x, y, z), block_name)`
/// entries and queue every water/lava SOURCE cell
/// ([`is_fluid_source_name`]) not already queued, so a
/// spring stamped from the cached overlay still
/// fluid-ticks when its chunk materialises. Add-only:
/// pre-existing entries (aquifer/surface boundary cells,
/// a placement-time push for a spring a later pass
/// overwrote) are never removed here — `generate`'s
/// final-block prune owns removal, so a stale entry is
/// harmless and a missing one is the only real bug.
/// Duplicate positions in the iterator (a caller passing
/// unmerged vecs) queue once; the first source entry
/// wins, and if a later duplicate is a solid the stale
/// entry is again the prune's to drop. Returns how many
/// entries were added. O(overlay + queue): the queue can
/// hold a whole chunk's aquifer boundary cells, so dedup
/// goes through a set, not a linear scan per source.
#[cfg(all(test, feature = "g6-tests"))]
pub fn requeue_fluid_sources<'a>(
    overlay: impl IntoIterator<Item = ((i32, i32, i32), &'a str)>,
    queue: &mut Vec<(i32, i32, i32)>,
) -> usize {
    let mut seen: std::collections::HashSet<(i32, i32, i32)> =
        queue.iter().copied().collect();
    let mut added = 0;
    for (pos, name) in overlay {
        if !is_fluid_source_name(name) {
            continue;
        }
        if !seen.insert(pos) {
            continue;
        }
        queue.push(pos);
        added += 1;
    }
    added
}

/// Exact-runtime form of [`requeue_fluid_sources`]
/// (pass 6, preferred for the integrator): queue overlay
/// cells whose runtime is exactly the water or lava
/// SOURCE runtime (`Gen::runtime("minecraft:water")` /
/// `("minecraft:lava")`, the same ids `generate`'s prune
/// compares against), so depth>0 cells sharing the source
/// NAME are never queued in the first place. Same
/// add-only / dedup / return-count contract as the
/// name-based scan. Fail-closed on identical
/// runtimes: two distinct source blocks cannot
/// share a runtime, so equality means a caller
/// lookup fell back (e.g. both names unresolved to
/// one default) and queueing that runtime would
/// tick every cell of an unrelated block — queue
/// nothing instead.
pub fn requeue_fluid_source_runtimes(
    overlay: impl IntoIterator<Item = ((i32, i32, i32), i32)>,
    water_source_runtime: i32,
    lava_source_runtime: i32,
    queue: &mut Vec<(i32, i32, i32)>,
) -> usize {
    if water_source_runtime == lava_source_runtime {
        return 0;
    }
    let mut seen: std::collections::HashSet<(i32, i32, i32)> =
        queue.iter().copied().collect();
    let mut added = 0;
    for (pos, runtime) in overlay {
        if runtime != water_source_runtime
            && runtime != lava_source_runtime
        {
            continue;
        }
        if !seen.insert(pos) {
            continue;
        }
        queue.push(pos);
        added += 1;
    }
    added
}

// Synthetic-registry state ids, in construction order
// below. The registry exists only so Horizon's bindings
// decode the configured feature: bindings require
// air/cave_air/void_air, `FluidBlockBindings` requires
// water and lava at every level 0..=15 (a level-less
// liquid state fails `FluidStateTable` construction inside
// `FeatureBlockBindings::new`), and `valid_blocks` must
// resolve — here to the single stone proxy every `Valid`
// cell classifies into. Bedrock (the block) is the `Other`
// proxy: neither air nor valid. No Bedrock name ever
// resolves through this registry. Same pattern as the
// feature registry in features.rs.
const ID_AIR: u32 = 0;
// 1 = cave_air, 2 = void_air (bindings require all three).
const ID_VALID: u32 = 3; // minecraft:stone proxy.
const ID_OTHER: u32 = 4; // minecraft:bedrock proxy.
const ID_WATER_SOURCE: u32 = 5; // water level 0; 5..=20.
const ID_LAVA_SOURCE: u32 = 21; // lava level 0; 21..=36.

/// Decode (and cache per generation thread) the Horizon
/// spring feature for one config. Panics only on a bug in
/// the JSON literal below, never on caller input: the
/// config fields are plain integers/bool/fluid, formatted
/// directly.
fn horizon_spring_feature(
    config: SpringConfig,
) -> SpringFeature {
    thread_local! {
        static FEATURES: std::cell::RefCell<HashMap<
            (bool, bool, i32, i32),
            SpringFeature>>
            = std::cell::RefCell::new(HashMap::new());
    }
    let key = (
        config.fluid == SpringFluid::Lava,
        config.requires_block_below,
        config.rock_count,
        config.hole_count,
    );
    FEATURES.with(|cache| {
        if let Some(feature) = cache.borrow().get(&key) {
            return feature.clone();
        }
        use horizon_core::nbt::Tag;
        let plain = |id: &str| {
            Tag::compound([("id", Tag::String(id.into()))])
        };
        let liquid = |id: &str, level: u32| {
            Tag::compound([
                ("id", Tag::String(id.into())),
                (
                    "properties",
                    Tag::compound([(
                        "level",
                        Tag::String(
                            level.to_string().as_str().into()),
                    )]),
                ),
            ])
        };
        let mut states = vec![
            plain("minecraft:air"),
            plain("minecraft:cave_air"),
            plain("minecraft:void_air"),
            plain("minecraft:stone"),
            plain("minecraft:bedrock"),
        ];
        for level in 0..16 {
            states.push(liquid("minecraft:water", level));
        }
        for level in 0..16 {
            states.push(liquid("minecraft:lava", level));
        }
        let defaults = Tag::compound([
            ("minecraft:air", Tag::Int(ID_AIR as i32)),
            ("minecraft:cave_air", Tag::Int(1)),
            ("minecraft:void_air", Tag::Int(2)),
            ("minecraft:stone", Tag::Int(ID_VALID as i32)),
            ("minecraft:bedrock", Tag::Int(ID_OTHER as i32)),
            (
                "minecraft:water",
                Tag::Int(ID_WATER_SOURCE as i32),
            ),
            (
                "minecraft:lava",
                Tag::Int(ID_LAVA_SOURCE as i32),
            ),
        ]);
        let registry = horizon_world::registry::BlockRegistry::
            from_nbt(&Tag::compound([
                (
                    "DataVersion",
                    Tag::Int(horizon_world::DATA_VERSION),
                ),
                ("states", Tag::List(states)),
                ("defaults", defaults),
            ]))
            .expect("spring registry is valid");
        let bindings = horizon_world::worldgen::block_feature::
            FeatureBlockBindings::new(
                &registry, std::collections::BTreeSet::new())
            .expect("spring bindings are valid");
        // Horizon's native fluid-state JSON (`id`, not the
        // datapack `Name`/`Properties` shape): a source, so
        // `FluidBlockBindings` maps it to level 0.
        let json = format!(
            "{{\"state\":{{\"id\":\"{}\"}},\
             \"requires_block_below\":{},\
             \"rock_count\":{},\"hole_count\":{},\
             \"valid_blocks\":[\"minecraft:stone\"]}}",
            config.fluid.bedrock_name(),
            config.requires_block_below,
            config.rock_count,
            config.hole_count,
        );
        let feature = SpringFeature::from_json(&json, &bindings)
            .expect("spring feature JSON is valid");
        cache.borrow_mut().insert(key, feature.clone());
        feature
    })
}

/// `FeatureWorld + PlacementContext` over the caller's
/// classification: reads classify terrain (Horizon's own
/// write reads back first), the write and the fluid tick
/// are recorded. `PlacementContext`'s other methods keep
/// their defaults — `place` reads blocks through
/// `FeatureWorld` and only schedules the tick through the
/// context — so the required `generation`/`min_y`/`height`
/// answers are inert overworld bounds, never consulted by
/// the vendored spring code.
struct SpringWorld<F> {
    classify: F,
    written: Option<(u32, [i32; 3], i32)>,
    tick: Option<([i32; 3], horizon_world::fluid::FluidKind, i32)>,
}

impl<F: FnMut(i32, i32, i32) -> SpringCell>
    horizon_world::worldgen::feature::FeatureWorld
    for SpringWorld<F>
{
    type Error = std::convert::Infallible;

    fn block(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        horizon_world::registry::BlockStateId,
        Self::Error,
    > {
        use horizon_world::registry::BlockStateId;
        if let Some((id, pos, _flags)) = self.written {
            if pos == position {
                return Ok(BlockStateId(id));
            }
        }
        Ok(BlockStateId(match (self.classify)(
            position[0], position[1], position[2],
        ) {
            SpringCell::Air => ID_AIR,
            SpringCell::Valid => ID_VALID,
            SpringCell::Other => ID_OTHER,
        }))
    }

    fn set_block(
        &mut self,
        position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
        flags: i32,
    ) -> Result<bool, Self::Error> {
        match state.0 {
            ID_WATER_SOURCE | ID_LAVA_SOURCE => {
                self.written =
                    Some((state.0, position, flags));
                Ok(true)
            }
            // Horizon writes only the configured fluid
            // source here; any other state is a vendored
            // change this adapter must be updated for, not
            // stamped.
            _ => Ok(false),
        }
    }
}

impl<F: FnMut(i32, i32, i32) -> SpringCell>
    horizon_world::worldgen::placement::PlacementContext
    for SpringWorld<F>
{
    fn generation(
        &self,
    ) -> horizon_world::worldgen::anchor::WorldGenerationContext
    {
        // Inert: vendored `place` never reads it (see the
        // struct doc). Overworld bounds for honesty.
        horizon_world::worldgen::anchor::WorldGenerationContext::new(
            -64, 384, 63)
    }

    fn min_y(
        &mut self,
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        Ok(-64)
    }

    fn height(
        &mut self,
        _kind: horizon_world::heightmap::HeightmapType,
        _x: i32,
        _z: i32,
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        Err(horizon_world::worldgen::placement::
            PlacementQueryError::Unavailable)
    }

    fn schedule_fluid_tick(
        &mut self,
        position: [i32; 3],
        fluid: horizon_world::fluid::FluidKind,
        delay: i32,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.tick = Some((position, fluid, delay));
        Ok(())
    }
}

/// One spring placement attempt, decided by Horizon's
/// `SpringFeature::place` over the caller's classification.
/// `origin` is the cell the source would occupy: valid
/// block above it, the five side/below neighbours matching
/// the config's rock/hole counts. Returns the placement
/// (with Horizon's tick delay) or `None` when Horizon
/// rejects the cavity. No RNG: vanilla spring placement
/// randomness lives in the placed feature, which is the
/// caller's (see module header, blocked item c).
pub(crate) fn place_spring<F: FnMut(i32, i32, i32) -> SpringCell>(
    origin: [i32; 3],
    config: SpringConfig,
    classify: F,
) -> Option<SpringPlacement> {
    let feature = horizon_spring_feature(config);
    let mut world = SpringWorld {
        classify,
        written: None,
        tick: None,
    };
    // Infallible world and a tick sink that never errors:
    // `place` cannot fail here, only accept or reject.
    let placed = feature.place(&mut world, origin).ok()?;
    if !placed {
        return None;
    }
    let (written_id, pos, write_flags) = world.written?;
    let (tick_pos, kind, delay) = world.tick?;
    // Hard checks, not debug_assert (pass 6): a vendored
    // change writing a different cell/state or ticking a
    // different fluid/position must yield no placement,
    // never a stamp+queue for the wrong fluid in release.
    let expected_id = match config.fluid {
        SpringFluid::Water => ID_WATER_SOURCE,
        SpringFluid::Lava => ID_LAVA_SOURCE,
    };
    if pos != origin || tick_pos != origin
        || written_id != expected_id
        || write_flags != 2
        || kind != config.fluid.fluid_kind()
    {
        return None;
    }
    Some(SpringPlacement {
        pos,
        fluid: config.fluid,
        write_flags,
        tick_delay: delay,
    })
}

/// One spring attempt returning the COMPLETE boundary
/// output ([`SpringBoundaryOutput`]: overlay stamp +
/// Horizon's write flags + fluid-tick queue entry) or
/// `None` when Horizon rejects the cavity. This is the
/// integrator entry point: a caller cannot end up with
/// only the drain half or only the stamp half, because
/// both arrive in one value and
/// [`SpringBoundaryOutput::apply`] consumes them together.
/// Water + overworld lava are wired in production
/// through the named form below (module header);
/// this classify-closure form is the features.rs
/// entry's.
pub(crate) fn place_spring_boundary<
    F: FnMut(i32, i32, i32) -> SpringCell,
>(
    origin: [i32; 3],
    config: SpringConfig,
    classify: F,
) -> Option<SpringBoundaryOutput> {
    place_spring(origin, config, classify)
        .map(|placed| placed.boundary_output())
}

/// Name-reader form of [`place_spring_boundary`]: the
/// integrator entry for a snapshot/overlay reader that
/// answers short (or prefixed) block names, `None`
/// for air/missing — exactly `VegetationSnapshot::block`
/// in the production water caller. Classification is
/// [`classify_name`] against `valid_blocks`, so water
/// and lava attempts differ only in
/// `(config, valid_blocks)` and the caller loop cannot
/// classify lava against the water list (or fold a
/// lava stamp back as `"water"`: use
/// `out.placement.fluid.short_name()`). Horizon still
/// makes every placement decision.
pub fn place_spring_named_boundary<'a, F>(
    origin: [i32; 3],
    config: SpringConfig,
    valid_blocks: &[&str],
    mut name_at: F,
) -> Option<SpringBoundaryOutput>
where
    F: FnMut(i32, i32, i32) -> Option<&'a str>,
{
    place_spring_boundary(origin, config, |x, y, z| {
        classify_name(
            name_at(x, y, z).unwrap_or("air"),
            valid_blocks)
    })
}

#[cfg(all(test, feature = "g6-tests"))]
mod tests {
    use super::*;

    /// Cavity at the origin: valid above and below, three
    /// valid sides, one air side (west) — rock 4, hole 1,
    /// the vanilla water shape. Everything else is other.
    fn water_cavity(x: i32, y: i32, z: i32) -> SpringCell {
        match (x, y, z) {
            (0, 1, 0) | (0, -1, 0) => SpringCell::Valid,
            (1, 0, 0) | (0, 0, -1) | (0, 0, 1) => {
                SpringCell::Valid
            }
            (-1, 0, 0) | (0, 0, 0) => SpringCell::Air,
            _ => SpringCell::Other,
        }
    }

    #[test]
    fn water_spring_places_source_and_tick() {
        let placed = place_spring(
            [0, 0, 0],
            SpringConfig::water(),
            water_cavity,
        )
        .expect("vanilla cavity places");
        assert_eq!(placed.pos, [0, 0, 0]);
        assert_eq!(placed.fluid, SpringFluid::Water);
        assert_eq!(
            placed.fluid.bedrock_name(), "minecraft:water");
        assert_eq!(placed.tick_delay, 0);
    }

    #[test]
    fn origin_may_be_a_valid_block() {
        // Horizon replaces a valid origin, not only air.
        let placed = place_spring(
            [0, 0, 0],
            SpringConfig::water(),
            |x, y, z| {
                if (x, y, z) == (0, 0, 0) {
                    SpringCell::Valid
                } else {
                    water_cavity(x, y, z)
                }
            },
        );
        assert!(placed.is_some());
    }

    #[test]
    fn lava_spring_needs_no_block_below() {
        // Four valid sides, air below (the one hole), valid
        // above: places only with requires_block_below off.
        let cavity = |x: i32, y: i32, z: i32| match (x, y, z) {
            (0, 1, 0) => SpringCell::Valid,
            (1, 0, 0) | (-1, 0, 0) | (0, 0, 1)
            | (0, 0, -1) => SpringCell::Valid,
            _ => SpringCell::Air,
        };
        let lava = SpringConfig {
            fluid: SpringFluid::Lava,
            requires_block_below: false,
            ..SpringConfig::water()
        };
        let placed = place_spring([0, 0, 0], lava, cavity)
            .expect("lava cavity places");
        assert_eq!(placed.fluid, SpringFluid::Lava);
        assert_eq!(
            placed.fluid.bedrock_name(), "minecraft:lava");
        // Same cavity, water config: below is air, rejected.
        assert!(place_spring(
            [0, 0, 0],
            SpringConfig::water(),
            cavity,
        )
        .is_none());
    }

    #[test]
    fn rejects_bad_cavities() {
        // Air above: Horizon requires a valid block there.
        assert!(place_spring(
            [0, 0, 0],
            SpringConfig::water(),
            |x, y, z| {
                if (x, y, z) == (0, 1, 0) {
                    SpringCell::Air
                } else {
                    water_cavity(x, y, z)
                }
            },
        )
        .is_none());
        // Sealed cavity: 5 rock, 0 holes, not 4/1.
        assert!(place_spring(
            [0, 0, 0],
            SpringConfig::water(),
            |x, y, z| {
                if (x, y, z) == (-1, 0, 0) {
                    SpringCell::Valid
                } else {
                    water_cavity(x, y, z)
                }
            },
        )
        .is_none());
        // Other origin (e.g. bedrock): never replaced.
        assert!(place_spring(
            [0, 0, 0],
            SpringConfig::water(),
            |x, y, z| {
                if (x, y, z) == (0, 0, 0) {
                    SpringCell::Other
                } else {
                    water_cavity(x, y, z)
                }
            },
        )
        .is_none());
        // Impossible counts (only five neighbours exist):
        // Horizon rejects, no panic.
        let impossible = SpringConfig {
            rock_count: 6,
            ..SpringConfig::water()
        };
        assert!(place_spring(
            [0, 0, 0], impossible, water_cavity)
            .is_none());
    }

    #[test]
    fn classify_name_uses_the_valid_list() {
        let valid = SPRING_WATER_VALID_BLOCKS;
        assert_eq!(
            classify_name("minecraft:stone", valid),
            SpringCell::Valid);
        assert_eq!(
            classify_name("packed_ice", valid),
            SpringCell::Valid);
        assert_eq!(
            classify_name("minecraft:air", valid),
            SpringCell::Air);
        assert_eq!(
            classify_name("cave_air", valid),
            SpringCell::Air);
        // Not listed: neither rock nor hole.
        assert_eq!(
            classify_name("minecraft:bedrock", valid),
            SpringCell::Other);
        assert_eq!(
            classify_name("minecraft:water", valid),
            SpringCell::Other);
    }

    #[test]
    fn placement_queues_one_drain_entry() {
        // The drain queue is positions only: Horizon's
        // delay 0 is recorded on the placement, not queued
        // (server recomputes fluid_delay at materialise).
        let placed = place_spring(
            [3, -20, 7],
            SpringConfig::water(),
            |x, y, z| water_cavity(x - 3, y + 20, z - 7),
        )
        .expect("vanilla cavity places");
        assert_eq!(placed.tick_delay, 0);
        let mut queue: Vec<(i32, i32, i32)> = Vec::new();
        assert!(placed.queue_fluid_update(&mut queue));
        assert_eq!(queue, vec![(3, -20, 7)]);
        // Placement push + requeue scan must not double up.
        assert!(!placed.queue_fluid_update(&mut queue));
        assert_eq!(queue.len(), 1);
    }

    #[test]
    fn rejected_spring_queues_nothing() {
        // Sealed cavity: no placement, so the caller's
        // `if let Some` never queues a phantom tick.
        let mut queue: Vec<(i32, i32, i32)> = Vec::new();
        if let Some(placed) = place_spring(
            [0, 0, 0],
            SpringConfig::water(),
            |x, y, z| {
                if (x, y, z) == (-1, 0, 0) {
                    SpringCell::Valid
                } else {
                    water_cavity(x, y, z)
                }
            },
        ) {
            placed.queue_fluid_update(&mut queue);
        }
        assert!(queue.is_empty());
    }

    #[test]
    fn requeue_recovers_cache_hit_sources() {
        // Cache-hit generate: overlay stamps the spring
        // source but decorate never ran, queue starts with
        // only an aquifer entry. The scan re-derives the
        // spring (and a lava source), skips flowing cells
        // and solids, and dedups against the queue.
        let mut queue = vec![(1, 60, 1)];
        let overlay = [
            ((3, -20, 7), "minecraft:water"), // spring
            ((4, -20, 7), "minecraft:flowing_water"),
            ((5, -30, 7), "lava"), // prefix optional
            ((6, -30, 7), "minecraft:flowing_lava"),
            ((7, -30, 7), "minecraft:stone"),
            ((1, 60, 1), "minecraft:water"), // already queued
        ];
        assert_eq!(requeue_fluid_sources(overlay, &mut queue), 2);
        assert_eq!(
            queue,
            vec![(1, 60, 1), (3, -20, 7), (5, -30, 7)]);
        // Idempotent: a second scan (next generate, same
        // cached overlay, fresh queue seeded by the first)
        // adds nothing new.
        assert_eq!(requeue_fluid_sources(overlay, &mut queue), 0);
        assert_eq!(queue.len(), 3);
    }

    #[test]
    fn source_name_predicate_is_exact() {
        assert!(is_fluid_source_name("minecraft:water"));
        assert!(is_fluid_source_name("lava"));
        // Flowing, other fluids' blocks, case variants and
        // near-misses are not sources the drain queues.
        for name in [
            "minecraft:flowing_water",
            "flowing_lava",
            "minecraft:Water",
            "minecraft:waterlogged",
            "minecraft:air",
            "",
        ] {
            assert!(!is_fluid_source_name(name), "{name}");
        }
    }

    #[test]
    fn requeue_contract_edges() {
        // Empty overlay: nothing added, queue untouched.
        let mut queue = vec![(0, 0, 0)];
        let empty: [((i32, i32, i32), &str); 0] = [];
        assert_eq!(requeue_fluid_sources(empty, &mut queue), 0);
        assert_eq!(queue, vec![(0, 0, 0)]);
        // Duplicate positions (unmerged caller vecs) queue
        // once, even across fluids.
        let dup = [
            ((2, -10, 2), "minecraft:water"),
            ((2, -10, 2), "minecraft:lava"),
            ((2, -10, 2), "minecraft:water"),
        ];
        assert_eq!(requeue_fluid_sources(dup, &mut queue), 1);
        assert_eq!(queue, vec![(0, 0, 0), (2, -10, 2)]);
        // Add-only: a placement-time entry whose final
        // overlay cell was overwritten with stone is NOT
        // removed here — generate's final-block prune owns
        // removal (module header, pass-4 pinning).
        let overwritten = [((2, -10, 2), "minecraft:stone")];
        assert_eq!(
            requeue_fluid_sources(overwritten, &mut queue), 0);
        assert_eq!(queue.len(), 2);
    }

    #[test]
    fn requeue_runtimes_queues_only_exact_sources() {
        // Pass 6: depth>0 water shares the source NAME, so
        // only the exact-runtime scan can exclude it before
        // the prune. Distinct ids stand in for source /
        // depth>0 / flowing / solid runtimes.
        const WATER_SRC: i32 = 100;
        const LAVA_SRC: i32 = 200;
        let mut queue = vec![(1, 60, 1)];
        let overlay = [
            ((3, -20, 7), WATER_SRC), // spring source
            ((4, -20, 7), 101), // water depth>0, same name
            ((5, -30, 7), LAVA_SRC),
            ((6, -30, 7), 201), // lava depth>0
            ((7, -30, 7), 300), // stone
            ((1, 60, 1), WATER_SRC), // already queued
            ((3, -20, 7), WATER_SRC), // duplicate position
        ];
        assert_eq!(
            requeue_fluid_source_runtimes(
                overlay, WATER_SRC, LAVA_SRC, &mut queue),
            2);
        assert_eq!(
            queue,
            vec![(1, 60, 1), (3, -20, 7), (5, -30, 7)]);
        assert_eq!(
            requeue_fluid_source_runtimes(
                overlay, WATER_SRC, LAVA_SRC, &mut queue),
            0);
    }

    #[test]
    fn requeue_dedups_against_a_large_queue() {
        // Aquifer boundary queues run to thousands of cells;
        // every overlay source already queued adds nothing,
        // and new sources append in overlay order.
        let mut queue: Vec<(i32, i32, i32)> =
            (0..4096)
                .map(|i| (i % 16, -64 + i / 256, i / 16 % 16))
                .collect();
        let overlay = [
            ((0, -64, 0), "minecraft:water"), // queued
            ((15, -49, 15), "minecraft:lava"), // queued
            ((100, 0, 100), "minecraft:water"), // new
            ((101, 0, 100), "minecraft:lava"), // new
        ];
        assert_eq!(requeue_fluid_sources(overlay, &mut queue), 2);
        assert_eq!(queue.len(), 4098);
        assert_eq!(
            &queue[4096..], &[(100, 0, 100), (101, 0, 100)]);
    }

    /// Simulate the integrator + `generate` tail (module
    /// header): placement push, requeue scan over the
    /// final overlay, raw duplicate pushes from aquifer /
    /// postprocessing, final-block prune, sort+dedup take.
    /// Returns the drained positions.
    fn drain_sim(
        overlay: &[((i32, i32, i32), &str)],
        placement: Option<SpringPlacement>,
        raw_pushes: &[(i32, i32, i32)],
    ) -> Vec<(i32, i32, i32)> {
        let mut queue: Vec<(i32, i32, i32)> = Vec::new();
        if let Some(placed) = placement {
            placed.queue_fluid_update(&mut queue);
        }
        requeue_fluid_sources(
            overlay.iter().copied(), &mut queue);
        queue.extend_from_slice(raw_pushes);
        // :11909 prune shape (worldgen.rs): this chunk (0,0) only, final
        // block still a fluid source.
        queue.retain(|&(x, y, z)| {
            x.div_euclid(16) == 0 && z.div_euclid(16) == 0
                && overlay.iter().any(|&(pos, name)| {
                    pos == (x, y, z)
                        && is_fluid_source_name(name)
                })
        });
        queue.sort_unstable();
        queue.dedup();
        queue
    }

    #[test]
    fn drain_cache_miss_and_hit_agree() {
        // The cache hole (header iv) in one assertion:
        // miss = placement push + scan, hit = scan only,
        // same drained set either way.
        let overlay = [
            ((3, -20, 7), "minecraft:water"),
            ((4, -20, 7), "minecraft:stone"),
        ];
        let placed = SpringPlacement {
            pos: [3, -20, 7],
            fluid: SpringFluid::Water,
            write_flags: 2,
            tick_delay: 0,
        };
        let miss = drain_sim(&overlay, Some(placed), &[]);
        let hit = drain_sim(&overlay, None, &[]);
        assert_eq!(miss, vec![(3, -20, 7)]);
        assert_eq!(hit, miss);
    }

    #[test]
    fn drain_prune_drops_overwritten_and_neighbour() {
        // Structure overwrote the spring with stone after
        // the placement push; a neighbour-chunk source was
        // queued from this chunk's margin. Both are the
        // prune's to drop — requeue never removes, and
        // must not resurrect the overwritten cell.
        let overlay = [
            ((3, -20, 7), "minecraft:stone"),
            ((20, -20, 7), "minecraft:lava"),
            ((5, -20, 7), "minecraft:water"),
        ];
        let placed = SpringPlacement {
            pos: [3, -20, 7],
            fluid: SpringFluid::Water,
            write_flags: 2,
            tick_delay: 0,
        };
        // Raw aquifer/postprocessing duplicates included:
        // take's sort+dedup collapses them.
        let drained = drain_sim(
            &overlay, Some(placed),
            &[(5, -20, 7), (5, -20, 7), (20, -20, 7)]);
        assert_eq!(drained, vec![(5, -20, 7)]);
    }

    #[test]
    fn drain_order_is_not_contractual() {
        // Same sources, different overlay/push order:
        // drained (sorted) result identical, so no caller
        // may depend on queue insertion order.
        let a = [
            ((9, 0, 1), "minecraft:lava"),
            ((2, 0, 1), "minecraft:water"),
        ];
        let b = [a[1], a[0]];
        assert_eq!(
            drain_sim(&a, None, &[(2, 0, 1)]),
            drain_sim(&b, None, &[(9, 0, 1)]));
    }

    #[test]
    fn boundary_output_is_complete_and_atomic() {
        // Not drain-only: one accepted attempt yields the
        // stamp, Horizon's write flags and the fluid tick
        // together, all for the same cell, and apply()
        // consumes both halves at once.
        let out = place_spring_boundary(
            [3, -20, 7],
            SpringConfig::water(),
            |x, y, z| water_cavity(x - 3, y + 20, z - 7),
        )
        .expect("vanilla cavity places");
        assert_eq!(out.stamp, ((3, -20, 7), "minecraft:water"));
        assert_eq!(out.write_flags, 2);
        assert_eq!(out.placement.write_flags, 2);
        assert_eq!(out.fluid_tick, (3, -20, 7));
        assert_eq!(out.tick_delay, 0);
        assert_eq!(out.placement.pos, [3, -20, 7]);
        assert!(is_fluid_source_name(out.stamp.1));

        let mut overlay: Vec<((i32, i32, i32), &'static str)> =
            vec![((3, -20, 7), "minecraft:stone")];
        let mut queue: Vec<(i32, i32, i32)> = Vec::new();
        // Replaces the stale entry and queues the tick.
        assert_eq!(out.apply(&mut overlay, &mut queue),
                   (true, true));
        assert_eq!(overlay,
                   vec![((3, -20, 7), "minecraft:water")]);
        assert_eq!(queue, vec![(3, -20, 7)]);
        // Idempotent: neither half duplicates.
        assert_eq!(out.apply(&mut overlay, &mut queue),
                   (false, false));
        assert_eq!(overlay.len(), 1);
        assert_eq!(queue.len(), 1);
        // The stamped source is exactly what the cache-hit
        // requeue scan re-derives: stamp and drain agree.
        let mut recovered: Vec<(i32, i32, i32)> = Vec::new();
        assert_eq!(
            requeue_fluid_sources(
                overlay.iter().copied(), &mut recovered),
            1);
        assert_eq!(recovered, queue);

        // Lava carries its own stamp name through the
        // same complete output.
        let lava = SpringConfig {
            fluid: SpringFluid::Lava,
            requires_block_below: false,
            ..SpringConfig::water()
        };
        let out = place_spring_boundary(
            [0, 0, 0], lava,
            |x, y, z| match (x, y, z) {
                (0, 1, 0) => SpringCell::Valid,
                (1, 0, 0) | (-1, 0, 0) | (0, 0, 1)
                | (0, 0, -1) => SpringCell::Valid,
                _ => SpringCell::Air,
            },
        )
        .expect("lava cavity places");
        assert_eq!(out.stamp, ((0, 0, 0), "minecraft:lava"));
        assert_eq!(out.fluid_tick, (0, 0, 0));
        assert_eq!(out.write_flags, 2);

        // Rejected cavity: no output at all, so neither a
        // stamp nor a phantom tick can be applied.
        let rejected = place_spring_boundary(
            [0, 0, 0],
            SpringConfig::water(),
            |x, y, z| {
                if (x, y, z) == (-1, 0, 0) {
                    SpringCell::Valid
                } else {
                    water_cavity(x, y, z)
                }
            },
        );
        assert!(rejected.is_none());
    }

    #[test]
    fn lava_presets_and_valid_lists() {
        // Config shapes: lava needs no block below,
        // water does; counts identical 4/1.
        let lava = SpringConfig::lava_overworld();
        assert_eq!(lava.fluid, SpringFluid::Lava);
        assert!(!lava.requires_block_below);
        assert_eq!((lava.rock_count, lava.hole_count), (4, 1));
        assert_eq!(SpringConfig::lava_frozen(), lava);
        assert!(SpringConfig::water().requires_block_below);
        // Overworld lava list = water list minus snow
        // trio; frozen list = exactly that trio.
        assert_eq!(SPRING_LAVA_OVERWORLD_VALID_BLOCKS.len(), 8);
        for name in SPRING_LAVA_OVERWORLD_VALID_BLOCKS {
            assert!(SPRING_WATER_VALID_BLOCKS.contains(name),
                    "{name}");
            assert_eq!(
                classify_name(name,
                    SPRING_LAVA_OVERWORLD_VALID_BLOCKS),
                SpringCell::Valid);
        }
        for name in SPRING_LAVA_FROZEN_VALID_BLOCKS {
            assert!(SPRING_WATER_VALID_BLOCKS.contains(name),
                    "{name}");
            // Snow trio is NOT valid for overworld lava,
            // and rock is NOT valid for frozen lava.
            assert_eq!(
                classify_name(name,
                    SPRING_LAVA_OVERWORLD_VALID_BLOCKS),
                SpringCell::Other);
            assert_eq!(
                classify_name(name,
                    SPRING_LAVA_FROZEN_VALID_BLOCKS),
                SpringCell::Valid);
        }
        assert_eq!(
            classify_name("stone",
                SPRING_LAVA_FROZEN_VALID_BLOCKS),
            SpringCell::Other);
        // No list carries air/fluid (classify contract).
        for list in [SPRING_WATER_VALID_BLOCKS,
                     SPRING_LAVA_OVERWORLD_VALID_BLOCKS,
                     SPRING_LAVA_FROZEN_VALID_BLOCKS] {
            for name in list {
                assert!(!is_fluid_source_name(name), "{name}");
            }
        }
        assert_eq!(SpringFluid::Water.short_name(), "water");
        assert_eq!(SpringFluid::Lava.short_name(), "lava");
    }

    #[test]
    fn named_boundary_lava_and_frozen_place() {
        // Snapshot-shaped reader: short names, None=air.
        // Lava cavity: valid above + 4 valid sides, air
        // below (the hole) — places only because lava
        // requires no block below.
        let rock = |x: i32, y: i32, z: i32| match (x, y, z) {
            (0, 1, 0) | (1, 0, 0) | (-1, 0, 0)
            | (0, 0, 1) | (0, 0, -1) => Some("stone"),
            _ => None,
        };
        let out = place_spring_named_boundary(
            [0, 0, 0], SpringConfig::lava_overworld(),
            SPRING_LAVA_OVERWORLD_VALID_BLOCKS, rock)
            .expect("lava cavity places");
        assert_eq!(out.stamp, ((0, 0, 0), "minecraft:lava"));
        assert_eq!(out.fluid_tick, (0, 0, 0));
        assert_eq!(out.write_flags, 2);
        assert_eq!(out.placement.fluid.short_name(), "lava");
        // Same cavity as water: below is air, rejected.
        assert!(place_spring_named_boundary(
            [0, 0, 0], SpringConfig::water(),
            SPRING_WATER_VALID_BLOCKS, rock).is_none());
        // Frozen: snow-trio cavity places with the frozen
        // list, and the SAME cavity rejects under the
        // overworld lava list (snow reads Other).
        let snow = |x: i32, y: i32, z: i32| match (x, y, z) {
            (0, 1, 0) => Some("snow_block"),
            (1, 0, 0) | (-1, 0, 0) => Some("packed_ice"),
            (0, 0, 1) | (0, 0, -1) => Some("powder_snow"),
            _ => None,
        };
        let out = place_spring_named_boundary(
            [0, 0, 0], SpringConfig::lava_frozen(),
            SPRING_LAVA_FROZEN_VALID_BLOCKS, snow)
            .expect("frozen cavity places");
        assert_eq!(out.stamp.1, "minecraft:lava");
        assert!(place_spring_named_boundary(
            [0, 0, 0], SpringConfig::lava_overworld(),
            SPRING_LAVA_OVERWORLD_VALID_BLOCKS, snow)
            .is_none());
        // Water through the named form still places
        // (production caller's shape, short names).
        let water = |x: i32, y: i32, z: i32| match (x, y, z) {
            (0, 1, 0) | (0, -1, 0) | (1, 0, 0)
            | (0, 0, -1) | (0, 0, 1) => Some("deepslate"),
            _ => None,
        };
        let out = place_spring_named_boundary(
            [0, 0, 0], SpringConfig::water(),
            SPRING_WATER_VALID_BLOCKS, water)
            .expect("water cavity places");
        assert_eq!(out.stamp.1, "minecraft:water");
        assert_eq!(out.placement.fluid.short_name(), "water");
    }

    #[test]
    fn production_foldback_and_count_edges() {
        // Production loop shape (module header): water
        // attempts first, lava second, one snapshot; a
        // stamped spring folds back under its own short
        // name and reads Other to later attempts — never
        // rock, never hole. Model that reader directly:
        // lava cavity (valid above + 4 valid sides, air
        // below) places, but with an earlier water
        // spring as one side it is 3 rock / 1 hole and
        // Horizon rejects; same for an earlier lava.
        let lava_cavity = |side: Option<&'static str>| {
            move |x: i32, y: i32, z: i32| match (x, y, z) {
                (0, 1, 0) | (-1, 0, 0) | (0, 0, 1)
                | (0, 0, -1) => Some("stone"),
                (1, 0, 0) => side,
                _ => None,
            }
        };
        assert!(place_spring_named_boundary(
            [0, 0, 0], SpringConfig::lava_overworld(),
            SPRING_LAVA_OVERWORLD_VALID_BLOCKS,
            lava_cavity(Some("stone"))).is_some());
        for earlier in ["water", "lava"] {
            assert!(place_spring_named_boundary(
                [0, 0, 0], SpringConfig::lava_overworld(),
                SPRING_LAVA_OVERWORLD_VALID_BLOCKS,
                lava_cavity(Some(earlier))).is_none(),
                "{earlier}");
        }
        // cave_air counts as the hole / legal origin
        // through the named form, as Horizon's air set
        // includes it.
        let cave = |x: i32, y: i32, z: i32| match (x, y, z) {
            (0, 1, 0) | (0, -1, 0) | (1, 0, 0)
            | (0, 0, -1) | (0, 0, 1) => Some("stone"),
            (-1, 0, 0) => Some("cave_air"),
            (0, 0, 0) => Some("void_air"),
            _ => None,
        };
        assert!(place_spring_named_boundary(
            [0, 0, 0], SpringConfig::water(),
            SPRING_WATER_VALID_BLOCKS, cave).is_some());
        // Negative counts can never match Horizon's
        // non-negative tallies: reject, no panic, and
        // the cached feature does not poison later
        // vanilla attempts on this thread.
        for bad in [
            SpringConfig { rock_count: -1,
                ..SpringConfig::water() },
            SpringConfig { hole_count: -1,
                ..SpringConfig::water() },
        ] {
            assert!(place_spring(
                [0, 0, 0], bad, water_cavity).is_none());
        }
        assert!(place_spring(
            [0, 0, 0], SpringConfig::water(),
            water_cavity).is_some());
    }

    #[test]
    fn frozen_lava_biome_gate_is_exact() {
        // Live caller: worldgen `decorate_fluid_springs`
        // gates frozen lava per origin column on this
        // predicate over `biome_name(col.biome)` (short
        // names; ids 182..=185). Exact set, prefix
        // optional, everything else fail-closed.
        assert_eq!(
            SPRING_LAVA_FROZEN_BIOMES,
            ["jagged_peaks", "frozen_peaks",
             "snowy_slopes", "grove"]);
        for name in SPRING_LAVA_FROZEN_BIOMES {
            assert!(spring_lava_frozen_biome(name), "{name}");
            assert!(
                spring_lava_frozen_biome(
                    &format!("minecraft:{name}")),
                "{name}");
        }
        for name in [
            "", "minecraft:", "snowy_plains", "ice_spikes",
            "meadow", "grove_hills", "Grove",
            "minecraft:minecraft:grove",
        ] {
            assert!(!spring_lava_frozen_biome(name), "{name}");
        }
        // Fluid kind mapping the boundary check reads.
        assert_eq!(
            SpringFluid::Water.fluid_kind(),
            horizon_world::fluid::FluidKind::Water);
        assert_eq!(
            SpringFluid::Lava.fluid_kind(),
            horizon_world::fluid::FluidKind::Lava);
    }
}
