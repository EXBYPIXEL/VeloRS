//! live48 lane: nether delta patches (`minecraft:delta_feature`).
//!
//! Vendored source (read, not copied):
//! `crates/horizon-world/src/worldgen/delta.rs` (202 lines:
//! `DeltaFeature::from_json` / `DeltaFeature::place`,
//! `DeltaError`). Horizon's own code computes every cell:
//! the 90% rim draw, rim/size uniform sampling, the
//! diamond (Manhattan) walk in depth order, the cavity
//! check (cell not in the blocked set — bedrock, nether
//! bricks/fence/stairs, nether wart, chest, spawner, and
//! the contents block itself — with air above and non-air
//! on the other five sides), rim written at the walked
//! cell and contents written shifted by `(rim_x, 0, rim_z)`.
//! This file is only the Bedrock boundary: a synthetic
//! Java registry so the configured feature decodes, a
//! `FeatureWorld` that classifies caller terrain as
//! air / solid / blocked and records Horizon's writes
//! (read back by later cavity checks, as in a real world),
//! and Bedrock names for the two written kinds (Java
//! `magma_block` is Bedrock `minecraft:magma`; contents
//! `minecraft:lava` is the same name). Nothing here stamps
//! a chunk; the caller owns placement attempts and writes.
//!
//! LIVE-PARTIAL (G2 supervisor-fix wave, 2026-12-16):
//! declared in `src/live48/mod.rs:19`
//! (`pub mod delta;`) and `src/lib.rs:227`
//! (`pub mod live48;`), with a production caller:
//! `src/dimensions.rs:4174` `vanilla_delta_cells`
//! inside `stamp_nether_delta` (4159), driven from
//! `nether_decorate` (4798) at 4861, reached
//! via `dim_decor` (6613) / `dim_chunk_overlay`
//! (6644).
//! Horizon's shape / cavity rule / rim-contents
//! shift / draw order are live, the attempt model
//! is the BDS feature rule (below), attempts draw
//! from a dedicated per-feature stream, and
//! classification sees neighbouring chunks'
//! pre-delta decor. Pass order / configured values
//! / exact BDS seed derivation are still not
//! vanilla-proven, so no module-complete claim is
//! made here; supervisor + TEST + phone proof owed.
//!
//! Exact caller contract (pass8, re-grepped):
//! - Attempts: BDS `delta_feature` rule as read by
//!   the caller -- 50 iterations, origin x/z the 16
//!   in-chunk columns (`randint(0, 15)`; the rule's
//!   x/z extent [0, 16] read as everywhere in that
//!   file), y uniform `randint(0, 124)`, draws in
//!   x, y, z order, origin-column biome filter
//!   (`nether_biome_at == BIOME_BASALT_DELTAS`).
//!   No heightmap, no floor snap, no origin
//!   pre-check: a buried/floating origin is fine,
//!   Horizon's per-walked-cell cavity check decides
//!   (pinned by test). Walked/shifted cells are
//!   never biome-checked, so a delta can cross into
//!   a neighbouring biome. Chunk guard: the 50
//!   origin draws happen only if some column of the
//!   chunk is basalt deltas (work skip only; the
//!   dedicated stream needs no confinement); inside
//!   the guard a biome-mismatched origin still
//!   consumes its three origin draws and stamps
//!   nothing. Order:
//!   after the surface loop, before huge fungus /
//!   fossil / scatter; vanilla `surface_pass` order
//!   between rules is not on disk and not claimed.
//! - RNG: dedicated per-feature stream -- the
//!   caller seeds a fresh `PyRandom` with
//!   `seed_mix(seed, "delta_feature", cx, cz)` for
//!   the 50 attempts, so origins/shapes no longer
//!   depend on earlier ore/glowstone/surface draws
//!   and delta draws no longer shift the
//!   fungus/scatter decor stream. Only a
//!   biome-passing origin draws two `next_u32`s
//!   seeding a fresh `LegacyRandom`
//!   `((hi << 32) | lo) as i64`; Horizon's draws on
//!   it are, in order: rim `next_double < 0.9`,
//!   rim_x and rim_z uniform samples iff that draw
//!   fired, then size rx and rz uniform samples
//!   (pinned by test). Placed-feature shape, but
//!   the exact BDS seed derivation is not on disk:
//!   attempt counts/shapes follow the rule, not
//!   seed-identical to BDS.
//! - Classify / stamp: visible-overlay-first (own
//!   overlay, else the containing neighbour chunk's
//!   pre-delta decor overlay reproduced by
//!   `nether_pre_delta_overlay`; only terrain
//!   materials Solid -- air/basalt/blackstone/
//!   netherrack/magma/gravel; ores / decor /
//!   unknown ids / previous contents lava Blocked;
//!   overlay air Air), else density terrain
//!   (blocked-set names + lava / flowing_lava
//!   Blocked, air Air, else Solid). Returned cells
//!   stamp in order via `dim_put` /
//!   `bedrock_name()`, re-checked `0..=127` in y
//!   and against protected overlay cells (own
//!   earlier writes excepted). Classify can be
//!   asked at y = -1 / 125 (origin y 0 / 124,
//!   cavity neighbours); the caller answers from
//!   density terrain there.
//! - Cross-chunk: NOT clipped to the origin chunk.
//!   `dim_decor` bounds are the chunk expanded by 6
//!   on every side -- exactly `VANILLA_WRITE_REACH`
//!   -- and `dim_chunk_overlay` merges the 3x3
//!   decor neighbourhood, so every returned cell
//!   lands. Neighbour pre-delta decor is visible to
//!   classification and stamp protection (above),
//!   so the merge no longer stamps delta over
//!   neighbour ores/glowstone/surface decor. A
//!   neighbour's own delta cells are still not
//!   classified (delta passes do not read each
//!   other); rim-over-contents conflicts resolve at
//!   merge, where source lava beats a magma rim
//!   regardless of chunk order, matching Horizon's
//!   blocked-contents rule at the final world.
//!
//! Honest remainders (not vanilla yet):
//! (a) Exact BDS seed derivation for the dedicated
//!     stream above, re-pinned from a BDS origin
//!     diff (per-chunk histogram). The x/z extent
//!     [0, 16] reading is a caller interpretation
//!     that same diff must confirm.
//! (b) Configured values `(0, 4)` / `(0, 2)` are
//!     the caller's assertion of the vanilla
//!     basalt-deltas config; the BDS feature body
//!     is engine-internal and no JSON ships in-tree
//!     (grep `delta_feature` over `datapacks/` and
//!     `data/` is empty), so they are unverifiable
//!     here. Do not invent Java numbers as Bedrock.
//! (c) Neighbour delta-vs-delta classification and
//!     post-delta neighbour decor (fungus/scatter
//!     stamped after the delta pass) vs delta cells
//!     at merge: contents-beats-rim is resolved,
//!     the rest is later-chunk-wins merge order,
//!     not a proven vanilla pass order.
//! (d) Pass order above (surface_pass ordering
//!     between delta/fungus/fossil/scatter rules).
//!
//! Pass4 caller-partial hardening (this file only):
//! origin rejected (no RNG, no classify calls) when the
//! walk + rim shift + cavity neighbours could reach
//! past `i32` bounds — Horizon's `offset` is
//! `wrapping_add`, so an extreme origin would wrap
//! queries/writes to the opposite world edge instead
//! of failing; classify answers are memoised per call
//! (first answer wins, a consistent terrain snapshot
//! even if the caller's closure is stateful, and the
//! expensive terrain lookup runs once per distinct
//! cell); the per-thread feature cache is capped, so
//! a caller cycling many valid range pairs cannot grow
//! it without bound (misses past the cap decode fresh
//! and are not inserted).
//!
//! Pass5 caller hardening (this file only, no caller
//! change): the query/write bounds the caller already
//! relies on are now enforced at this boundary, not
//! just proved from the vendored walk. `classify` is
//! never invoked outside `origin ± (size.1 + rim_size.1
//! + 1)` in x/z and `origin_y ± 1` (an out-of-box query
//! from a future vendored change reads as `Blocked`
//! without touching the caller's closure, whose terrain
//! lookup may assume near-origin coordinates); a write
//! outside `origin ± (size.1 + rim_size.1)` in x/z or
//! off the origin plane is refused and not recorded, so
//! every returned cell is inside that box on the origin
//! plane; and recorded writes are capped at the walk's
//! theoretical maximum `2 * (1 + 2r(r+1))` for
//! `r = size.1` (Manhattan ball, rim + contents per
//! point; 82 for the vanilla `(0, 4)`), so the returned
//! `Vec` a caller stamps is bounded even if the vendored
//! walk regresses. None of these trigger for the current
//! vendored code and valid ranges. `classify` must still
//! be total: a panic in it propagates (no partial cells
//! are returned; the release profile is `panic = abort`,
//! so catching here would not save the process anyway).
//! Calling `delta_cells` re-entrantly from inside
//! `classify` is safe: the feature-cache borrow is not
//! held while Horizon places.
//!
//! Pass6 (this file only, no caller change, no cargo
//! in lane): header corrected to the exact contract
//! above; RNG draw order/count, the anisotropic
//! diamond walk (`|x| <= rx`, `|z| <= rz`,
//! `|x| + |z| <= max(rx, rz)` -- not a rectangle),
//! contents shift without a rim, and air-cell writes
//! pinned by tests. No behaviour change: no bug was
//! found in the boundary itself this pass.
//!
//! Test fix (log2): `contents_shift_without_rim`
//! wrongly read `rim_size (0, 2)` as an (x, z) pair
//! forcing `rim_x = 0`; vendored Horizon samples
//! that one range for both offsets. The test now
//! replays the draws and asserts exact cells for
//! every case (shifted-no-rim and rim+shifted);
//! production code was already correct.
//!
//! Pass7 caller-ready output (this file only, no
//! caller change, no cargo in lane): the vanilla
//! configured ranges and the bounds derived from
//! them are now exported once (`VANILLA_SIZE`,
//! `VANILLA_RIM_SIZE`, `VANILLA_WRITE_REACH`,
//! `VANILLA_QUERY_REACH`, `VANILLA_MAX_CELLS`) with
//! a `vanilla_delta_cells` wrapper, so the caller
//! stops restating `(0, 4)` / `(0, 2)` as separate
//! magic numbers that can drift apart. The
//! `dimensions.rs` caller now calls the wrapper
//! (G2 wave 2026-12-16, identical values, no
//! behaviour change); remainder (b) above still
//! applies to the values.
//!
//! Pass8 (this file only, no caller change, no
//! cargo in lane): header re-grepped against the
//! BDS attempt-model caller (50 iterations, y
//! uniform [0, 124], biome filter, chunk guard)
//! that replaced the pass6 surface-loop gate;
//! buried-origin walk, y = 0 / 124 origin planes,
//! and the anisotropic diamond (`rx != rz`) are
//! now pinned by tests -- pass6 claimed the last
//! but only tested the symmetric `rx == rz` case.
//! No behaviour change: no bug was found in the
//! boundary itself this pass.
//!
//! Pass9 (this file only, no caller change, no
//! cargo in lane): write-readback order pinned --
//! an earlier contents (lava, in Horizon's blocked
//! set) cell is never overwritten by a later rim
//! or contents write, while an earlier rim
//! (magma, not blocked) cell can be overwritten
//! by later contents, so duplicate positions in
//! the returned order are rim-then-contents only
//! and last-write-wins stamping matches a real
//! world; the `DeltaBlock` -> synthetic-state
//! mapping and refusal of unknown write states
//! pinned at the `FeatureWorld` boundary; and
//! the vanilla wrapper's classify contract
//! (once per distinct cell, inside
//! `VANILLA_QUERY_REACH` / `origin_y ± 1`) pinned
//! directly, not only at maximum ranges. No
//! behaviour change: no bug was found in the
//! boundary itself this pass either; remainders
//! (a)-(d) above are caller/integrator work.
//!
//! Pass10 (this file only, no caller change, no
//! cargo in lane): caller line refs re-grepped
//! (stamp/attempt/bounds had moved); the vanilla
//! constants cited remainder (c) for what is
//! remainder (b) (unproven configured values) --
//! fixed, and `VANILLA_MAX_CELLS` is now derived
//! from `VANILLA_SIZE` instead of a restated 82
//! that could drift from it. Two `place_at`
//! behaviours pinned by tests: rim is written
//! even when the shifted contents cell fails its
//! own cavity check (contents blocked => rim
//! only, no contents), and a blocked walked cell
//! short-circuits `is_clear` after exactly one
//! classify query (no neighbour queries, no
//! shifted attempt). No other behaviour change.
use std::collections::HashMap;

/// What the caller's terrain looks like to Horizon's
/// cavity check. Only three answers matter: air (the cell
/// above a delta cell must be air, the other five sides
/// must not be), blocked (Horizon's blocked set plus the
/// contents block; never written over), and solid
/// (everything else; a delta cell may replace it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaBlock {
    Air,
    Solid,
    Blocked,
}

/// Which of the two configured blocks Horizon wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaKind {
    /// Rim block at the walked cell (vanilla magma block).
    Rim,
    /// Contents block shifted by `(rim_x, 0, rim_z)`
    /// (vanilla lava).
    Contents,
}

/// One cell Horizon wrote, in Horizon's write order.
/// A position can appear twice (rim, then contents over
/// it, or a later walk step); stamping in order, last
/// write wins, matches a real world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeltaCell {
    pub pos: [i32; 3],
    pub kind: DeltaKind,
}

impl DeltaCell {
    /// Bedrock block name to stamp for this cell.
    pub fn bedrock_name(&self) -> &'static str {
        match self.kind {
            DeltaKind::Rim => "minecraft:magma",
            DeltaKind::Contents => "minecraft:lava",
        }
    }
}

/// Vanilla basalt-deltas configured `size` range
/// (inclusive uniform), as asserted by the caller;
/// see header remainder (b).
pub const VANILLA_SIZE: (i32, i32) = (0, 4);
/// Vanilla basalt-deltas configured `rim_size`
/// range (inclusive uniform, sampled for both rim
/// offsets); see header remainder (b).
pub const VANILLA_RIM_SIZE: (i32, i32) = (0, 2);
/// Farthest x/z distance from the origin a vanilla
/// returned cell can land: `size.1 + rim_size.1`.
/// A caller stamping cross-chunk expands its write
/// bounds by exactly this.
pub const VANILLA_WRITE_REACH: i32 =
    VANILLA_SIZE.1 + VANILLA_RIM_SIZE.1;
/// Farthest x/z distance from the origin `classify`
/// is ever asked about for the vanilla ranges:
/// write reach plus one cavity neighbour. (Y is
/// always `origin_y ± 1`.)
pub const VANILLA_QUERY_REACH: i32 = VANILLA_WRITE_REACH + 1;
/// Most cells one vanilla attempt can return:
/// `2 * (1 + 2 * size.1 * (size.1 + 1))` = 82.
pub const VANILLA_MAX_CELLS: usize =
    (2 * (1 + 2 * VANILLA_SIZE.1 * (VANILLA_SIZE.1 + 1)))
        as usize;

// Synthetic-registry state ids, in construction order
// below. The registry exists only so Horizon's bindings
// decode the configured feature (contents, rim, and every
// name in its blocked set must resolve); no Bedrock name
// ever resolves through it. Same pattern as the chorus
// registry in dimensions.rs and the feature registry in
// features.rs.
const ID_AIR: u32 = 0;
// 1 = cave_air, 2 = void_air (bindings require all three).
const ID_LAVA: u32 = 3; // lava level 0 (source); see below.
const ID_MAGMA_BLOCK: u32 = 4;
const ID_BEDROCK: u32 = 5;
// 6..=11 = nether_bricks, nether_brick_fence,
// nether_brick_stairs, nether_wart, chest, spawner
// (blocked set; never written, only classified into).
const ID_BASALT: u32 = 12; // solid proxy, not blocked.

/// Decode (and cache per generation thread) the Horizon
/// delta feature for one configured size/rim range pair.
/// Panics only on a bug in the JSON literal below, never
/// on caller input: ranges are validated by the caller
/// function before they reach the format string.
fn horizon_delta_feature(
    size: (i32, i32),
    rim_size: (i32, i32),
) -> horizon_world::worldgen::delta::DeltaFeature {
    thread_local! {
        static FEATURES: std::cell::RefCell<HashMap<
            (i32, i32, i32, i32),
            horizon_world::worldgen::delta::DeltaFeature>>
            = std::cell::RefCell::new(HashMap::new());
    }
    // Cap: valid ranges alone allow 153*153 keys; the
    // production caller uses one. Past the cap, decode
    // fresh without inserting (correct, just uncached).
    const CACHE_CAP: usize = 64;
    let key = (size.0, size.1, rim_size.0, rim_size.1);
    FEATURES.with(|cache| {
        if let Some(feature) = cache.borrow().get(&key) {
            return feature.clone();
        }
        use horizon_core::nbt::Tag;
        let plain = |id: &str| {
            Tag::compound([("id", Tag::String(id.into()))])
        };
        // Lava must carry its `level` property (0 =
        // source, the contents vanilla writes):
        // `FeatureBlockBindings::new` builds a
        // `FluidStateTable` over EVERY registry state,
        // and Horizon's `FluidState::from_block`
        // rejects a level-less liquid state with
        // "invalid liquid block level" -- the panic
        // behind all 15 delta test failures (and, via
        // the dimensions.rs caller, a production crash
        // on the first basalt-deltas attempt). Same
        // shape as spring.rs's liquid states; the
        // other names here are not liquids and need
        // no properties. Only level 0 is registered:
        // nothing here reads flowing levels, and the
        // table only validates states that exist.
        let state = |id: &str| {
            if id == "minecraft:lava" {
                Tag::compound([
                    ("id", Tag::String(id.into())),
                    ("properties", Tag::compound([(
                        "level",
                        Tag::String("0".into()),
                    )])),
                ])
            } else {
                plain(id)
            }
        };
        let names = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:lava",
            "minecraft:magma_block",
            "minecraft:bedrock",
            "minecraft:nether_bricks",
            "minecraft:nether_brick_fence",
            "minecraft:nether_brick_stairs",
            "minecraft:nether_wart",
            "minecraft:chest",
            "minecraft:spawner",
            "minecraft:basalt",
        ];
        let registry = horizon_world::registry::BlockRegistry::
            from_nbt(&Tag::compound([
                ("DataVersion",
                 Tag::Int(horizon_world::DATA_VERSION)),
                ("states", Tag::List(
                    names.iter().map(|n| state(n)).collect())),
                ("defaults", Tag::compound(
                    names.iter().enumerate().map(|(i, n)| {
                        (*n, Tag::Int(i as i32))
                    }).collect::<Vec<_>>())),
            ])).expect("delta registry is valid");
        let bindings = horizon_world::worldgen::block_feature::
            FeatureBlockBindings::new(
                &registry, std::collections::BTreeSet::new())
            .expect("delta bindings are valid");
        let json = format!(
            "{{\"contents\":{{\"id\":\"minecraft:lava\"}},\
             \"rim\":{{\"id\":\"minecraft:magma_block\"}},\
             \"size\":{{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":{},\"max_inclusive\":{}}},\
             \"rim_size\":{{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":{},\"max_inclusive\":{}}}}}",
            size.0, size.1, rim_size.0, rim_size.1);
        let feature = horizon_world::worldgen::delta::
            DeltaFeature::from_json(&json, &bindings)
            .expect("delta feature JSON is valid");
        let mut cache = cache.borrow_mut();
        if cache.len() < CACHE_CAP {
            cache.insert(key, feature.clone());
        }
        feature
    })
}

/// `FeatureWorld` over the caller's classification:
/// reads classify terrain (Horizon's own writes read
/// back first, so a contents cell blocks later steps
/// exactly as lava does in a real world), writes are
/// recorded in order.
struct DeltaWorld<F> {
    classify: F,
    writes: Vec<DeltaCell>,
    written: HashMap<[i32; 3], u32>,
    /// First classify answer per cell (snapshot; see
    /// header). Horizon's own writes still read back
    /// first via `written`, exactly as in a real world.
    seen: HashMap<[i32; 3], DeltaBlock>,
    /// Enforced boundary (pass5, see header): queries
    /// outside `origin ± query_reach` (x/z) / `± 1` (y)
    /// read `Blocked` without calling `classify`;
    /// writes outside `origin ± write_reach` (x/z) /
    /// off-plane, or past `max_writes`, are refused.
    origin: [i32; 3],
    query_reach: i32,
    write_reach: i32,
    max_writes: usize,
}

/// Theoretical write maximum for `size.1 == r`: the
/// walk visits a subset of the Manhattan ball of
/// radius `r` (`1 + 2r(r+1)` points), at most rim +
/// contents per point. `r` is validated to `0..=16`
/// before this is called, so no overflow.
fn max_delta_writes(r: i32) -> usize {
    let r = r as usize;
    2 * (1 + 2 * r * (r + 1))
}

/// `pos` within `reach` of `origin` in x/z and within
/// `y_radius` in y. `i64` differences, so even a
/// wrapped/extreme `pos` from the vendored walk cannot
/// overflow the check itself.
fn in_box(
    pos: [i32; 3],
    origin: [i32; 3],
    reach: i32,
    y_radius: i32,
) -> bool {
    (pos[0] as i64 - origin[0] as i64).abs() <= reach as i64
        && (pos[2] as i64 - origin[2] as i64).abs()
            <= reach as i64
        && (pos[1] as i64 - origin[1] as i64).abs()
            <= y_radius as i64
}

impl<F: FnMut(i32, i32, i32) -> DeltaBlock>
    horizon_world::worldgen::feature::FeatureWorld
    for DeltaWorld<F>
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
        if !in_box(position, self.origin, self.query_reach, 1) {
            // Out-of-contract query: never hand the
            // caller's closure coordinates it did not
            // agree to classify (pass5, see header).
            return Ok(BlockStateId(ID_BEDROCK));
        }
        if let Some(&id) = self.written.get(&position) {
            return Ok(BlockStateId(id));
        }
        let class = match self.seen.get(&position) {
            Some(&class) => class,
            None => {
                let class = (self.classify)(
                    position[0], position[1], position[2],
                );
                self.seen.insert(position, class);
                class
            }
        };
        Ok(BlockStateId(match class {
            DeltaBlock::Air => ID_AIR,
            DeltaBlock::Solid => ID_BASALT,
            DeltaBlock::Blocked => ID_BEDROCK,
        }))
    }

    fn set_block(
        &mut self,
        position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        let kind = match state.0 {
            ID_MAGMA_BLOCK => DeltaKind::Rim,
            ID_LAVA => DeltaKind::Contents,
            // Horizon writes only rim/contents here; any
            // other state is a vendored-code change this
            // adapter must be updated for, not stamped.
            _ => return Ok(false),
        };
        if !in_box(position, self.origin, self.write_reach, 0)
            || self.writes.len() >= self.max_writes
        {
            // Refused writes are not recorded in
            // `written` either, so a later cavity check
            // still sees the caller's terrain there.
            return Ok(false);
        }
        self.written.insert(position, state.0);
        self.writes.push(DeltaCell { pos: position, kind });
        Ok(true)
    }
}

/// Vanilla delta cells for one placement attempt,
/// computed by Horizon's `DeltaFeature::place` on the
/// caller's stream. `origin` need not be a surface
/// cell (the BDS caller draws y uniform [0, 124]):
/// Horizon's cavity check runs per walked cell on
/// the origin plane, so a buried or floating origin
/// neither fails nor forces the walk. `size` /
/// `rim_size` are
/// inclusive uniform ranges; vanilla basalt deltas use
/// `(0, 4)` / `(0, 2)`. Ranges outside Horizon's decode
/// bound (0..=16, min <= max) return no cells and consume
/// no RNG; so does an origin too close to the `i32`
/// bounds for the walk/shift/neighbours to stay in range
/// (Horizon offsets wrap — see header). `classify` is
/// asked at most once per distinct cell, only inside
/// `origin ± (size.1 + rim_size.1 + 1)` in x/z and
/// `origin_y ± 1`, and must be total (a panic in it
/// propagates; no partial cells are returned). Every
/// returned cell is on the origin plane within
/// `origin ± (size.1 + rim_size.1)` in x/z, and at most
/// `2 * (1 + 2 * size.1 * (size.1 + 1))` cells are
/// returned (82 for the vanilla ranges). An empty result
/// is also Horizon's answer when
/// no walked cell passes the cavity check; the RNG draws
/// (rim roll, sizes) still happened, as in vanilla.
pub fn delta_cells<F: FnMut(i32, i32, i32) -> DeltaBlock>(
    origin: [i32; 3],
    size: (i32, i32),
    rim_size: (i32, i32),
    rng: &mut horizon_core::random::LegacyRandom,
    classify: F,
) -> Vec<DeltaCell> {
    let valid = |r: (i32, i32)| {
        0 <= r.0 && r.0 <= r.1 && r.1 <= 16
    };
    if !valid(size) || !valid(rim_size) {
        return Vec::new();
    }
    // Farthest reach from origin: walk (size.1) + rim
    // shift (rim_size.1, +x/+z only) + one cavity
    // neighbour. Require that whole box inside i32 so
    // no Horizon wrapping_add can wrap a query/write.
    let reach = size.1 + rim_size.1 + 1;
    let in_range = |v: i32, r: i32| {
        v.checked_sub(r).is_some()
            && v.checked_add(r).is_some()
    };
    if !in_range(origin[0], reach)
        || !in_range(origin[2], reach)
        || !in_range(origin[1], 1)
    {
        return Vec::new();
    }
    let feature = horizon_delta_feature(size, rim_size);
    let max_writes = max_delta_writes(size.1);
    let mut world = DeltaWorld {
        classify,
        writes: Vec::with_capacity(max_writes),
        written: HashMap::new(),
        seen: HashMap::new(),
        origin,
        query_reach: reach,
        write_reach: size.1 + rim_size.1,
        max_writes,
    };
    // Infallible world; a Random error cannot occur for
    // validated ranges (uniform bound is max-min+1 >= 1).
    let _ = feature.place(&mut world, rng, origin);
    world.writes
}

/// One vanilla basalt-deltas attempt: `delta_cells`
/// with `VANILLA_SIZE` / `VANILLA_RIM_SIZE`, so the
/// caller supplies only the origin, its RNG stream,
/// and terrain classification. Same contract as
/// `delta_cells`: `classify` is asked at most once
/// per distinct cell, only within
/// `VANILLA_QUERY_REACH` of the origin in x/z and
/// `origin_y ± 1`; every returned cell is on the
/// origin plane within `VANILLA_WRITE_REACH`, at
/// most `VANILLA_MAX_CELLS` cells, in Horizon's
/// write order for stamping via `bedrock_name()`.
/// An origin too close to the `i32` bounds returns
/// no cells and consumes no RNG.
pub fn vanilla_delta_cells<F: FnMut(i32, i32, i32) -> DeltaBlock>(
    origin: [i32; 3],
    rng: &mut horizon_core::random::LegacyRandom,
    classify: F,
) -> Vec<DeltaCell> {
    delta_cells(origin, VANILLA_SIZE, VANILLA_RIM_SIZE, rng, classify)
}

#[cfg(all(test, feature = "g2-tests"))]
mod tests {
    use super::*;

    fn flat_floor(
        _x: i32,
        y: i32,
        _z: i32,
    ) -> DeltaBlock {
        // Surface cell at y=31, air above, solid below.
        if y > 31 {
            DeltaBlock::Air
        } else {
            DeltaBlock::Solid
        }
    }

    #[test]
    fn zero_size_writes_contents_at_origin_only() {
        // rim_size 0 forces rim=false in Horizon, so the
        // single walked cell gets contents, unshifted.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let cells = delta_cells(
            [10, 31, -5], (0, 0), (0, 0), &mut rng, flat_floor);
        assert_eq!(
            cells,
            vec![DeltaCell {
                pos: [10, 31, -5],
                kind: DeltaKind::Contents,
            }]);
        assert_eq!(cells[0].bedrock_name(), "minecraft:lava");
    }

    #[test]
    fn floating_origin_fails_cavity_check() {
        // All air: the five non-up neighbours must be
        // non-air, so Horizon writes nothing.
        let mut rng =
            horizon_core::random::LegacyRandom::new(7);
        let cells = delta_cells(
            [0, 31, 0], (0, 4), (0, 2), &mut rng,
            |_, _, _| DeltaBlock::Air);
        assert!(cells.is_empty());
    }

    #[test]
    fn blocked_floor_is_never_written_over() {
        let mut rng =
            horizon_core::random::LegacyRandom::new(7);
        let cells = delta_cells(
            [0, 31, 0], (0, 4), (0, 2), &mut rng,
            |_, y, _| {
                if y > 31 {
                    DeltaBlock::Air
                } else {
                    DeltaBlock::Blocked
                }
            });
        assert!(cells.is_empty());
    }

    #[test]
    fn vanilla_ranges_stay_on_surface_plane() {
        // Across seeds: cells exist, all on the origin
        // plane, within size+rim reach, and both kinds
        // appear (rim draw is 90% in Horizon).
        let (mut rim, mut contents) = (0, 0);
        for seed in 0..64i64 {
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let cells = delta_cells(
                [100, 31, 100], (0, 4), (0, 2), &mut rng,
                flat_floor);
            for cell in &cells {
                assert_eq!(cell.pos[1], 31);
                assert!((cell.pos[0] - 100).abs() <= 6);
                assert!((cell.pos[2] - 100).abs() <= 6);
                match cell.kind {
                    DeltaKind::Rim => {
                        rim += 1;
                        assert_eq!(
                            cell.bedrock_name(),
                            "minecraft:magma");
                    }
                    DeltaKind::Contents => contents += 1,
                }
            }
        }
        assert!(rim > 0, "no rim cells in 64 seeds");
        assert!(contents > 0, "no contents in 64 seeds");
    }

    #[test]
    fn invalid_ranges_write_nothing() {
        for (size, rim) in
            [((-1, 4), (0, 2)), ((0, 17), (0, 2)),
             ((4, 0), (0, 2)), ((0, 4), (0, 99))]
        {
            let mut rng =
                horizon_core::random::LegacyRandom::new(1);
            assert!(delta_cells(
                [0, 31, 0], size, rim, &mut rng, flat_floor)
                .is_empty());
        }
    }

    #[test]
    fn blocked_above_fails_cavity_check() {
        // The cell above must be air; blocked is non-air,
        // so even a solid floor writes nothing.
        let mut rng =
            horizon_core::random::LegacyRandom::new(7);
        let cells = delta_cells(
            [0, 31, 0], (0, 4), (0, 2), &mut rng,
            |_, y, _| {
                if y > 31 {
                    DeltaBlock::Blocked
                } else {
                    DeltaBlock::Solid
                }
            });
        assert!(cells.is_empty());
    }

    #[test]
    fn rim_and_shifted_contents_exact_cells() {
        // size 0 = one walked cell; rim_size (2, 2) makes
        // rim_x = rim_z = 2 whenever the 90% rim draw
        // fires, so the write order is exactly rim at the
        // origin, then contents shifted by (2, 0, 2).
        // (Draw not firing gives contents at origin only;
        // loop seeds until it fires.)
        let mut found = false;
        for seed in 0..64i64 {
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let cells = delta_cells(
                [10, 31, -5], (0, 0), (2, 2), &mut rng,
                flat_floor);
            if cells.len() == 2 {
                assert_eq!(cells, vec![
                    DeltaCell { pos: [10, 31, -5],
                                kind: DeltaKind::Rim },
                    DeltaCell { pos: [12, 31, -3],
                                kind: DeltaKind::Contents },
                ]);
                found = true;
                break;
            }
            assert_eq!(cells, vec![DeltaCell {
                pos: [10, 31, -5],
                kind: DeltaKind::Contents,
            }]);
        }
        assert!(found, "rim draw never fired in 64 seeds");
    }

    #[test]
    fn invalid_ranges_consume_no_rng() {
        use horizon_core::random::RandomSource;
        let mut rng =
            horizon_core::random::LegacyRandom::new(99);
        assert!(delta_cells(
            [0, 31, 0], (0, 99), (0, 2), &mut rng, flat_floor)
            .is_empty());
        let mut fresh =
            horizon_core::random::LegacyRandom::new(99);
        assert_eq!(rng.next_double(), fresh.next_double());
    }

    #[test]
    fn extreme_origin_rejected_no_rng_no_classify() {
        use horizon_core::random::RandomSource;
        // reach = 4 + 2 + 1 = 7 for the vanilla ranges.
        for origin in [
            [i32::MAX - 6, 31, 0],
            [i32::MIN + 6, 31, 0],
            [0, 31, i32::MAX],
            [0, i32::MAX, 0],
            [0, i32::MIN, 0],
        ] {
            let mut rng =
                horizon_core::random::LegacyRandom::new(5);
            let cells = delta_cells(
                origin, (0, 4), (0, 2), &mut rng,
                |_, _, _| panic!("classify must not run"));
            assert!(cells.is_empty(), "origin {origin:?}");
            let mut fresh =
                horizon_core::random::LegacyRandom::new(5);
            assert_eq!(rng.next_double(), fresh.next_double());
        }
    }

    #[test]
    fn origin_at_exact_reach_margin_still_works() {
        // One cell further in than the rejected case:
        // queries may touch i32::MAX but never wrap.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let cells = delta_cells(
            [i32::MAX - 7, 31, 0], (0, 4), (0, 2),
            &mut rng, flat_floor);
        assert!(!cells.is_empty());
        assert!(cells.iter().all(|c| c.pos[0] > 0));
    }

    #[test]
    fn classify_snapshot_first_answer_wins() {
        // Stateful closure: correct flat floor on the
        // first ask per cell, Blocked on every repeat.
        // Memoised snapshot => same result as flat_floor;
        // unmemoised, repeat cavity queries would fail.
        let mut asked =
            std::collections::HashSet::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let cells = delta_cells(
            [10, 31, -5], (0, 4), (0, 2), &mut rng,
            |x, y, z| {
                if asked.insert((x, y, z)) {
                    flat_floor(x, y, z)
                } else {
                    DeltaBlock::Blocked
                }
            });
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let expected = delta_cells(
            [10, 31, -5], (0, 4), (0, 2), &mut rng,
            flat_floor);
        assert!(!expected.is_empty());
        assert_eq!(cells, expected);
    }

    #[test]
    fn many_range_pairs_past_cache_cap_still_decode() {
        // > CACHE_CAP distinct valid keys on this thread:
        // past-cap decodes are uncached but must stay
        // correct (flat floor always writes >= 1 cell).
        for i in 0..80i32 {
            let mut rng =
                horizon_core::random::LegacyRandom::new(3);
            let cells = delta_cells(
                [0, 31, 0], (0, i % 17), (0, i / 17),
                &mut rng, flat_floor);
            assert!(!cells.is_empty(), "pair index {i}");
            assert!(cells.iter().all(|c| c.pos[1] == 31));
        }
    }

    #[test]
    fn max_writes_formula() {
        assert_eq!(max_delta_writes(0), 2);
        assert_eq!(max_delta_writes(4), 82);
        assert_eq!(max_delta_writes(16), 1090);
    }

    #[test]
    fn query_and_write_box_at_max_ranges() {
        // Largest valid ranges: classify must only ever
        // see origin ± 33 in x/z, y in 30..=32, and
        // returned cells stay on-plane within ± 32 and
        // under the write cap (pass5 guarantees).
        let mut classify_calls = 0usize;
        for seed in 0..16i64 {
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let cells = delta_cells(
                [100, 31, -100], (16, 16), (16, 16),
                &mut rng,
                |x, y, z| {
                    classify_calls += 1;
                    assert!((x - 100).abs() <= 33, "x {x}");
                    assert!((z + 100).abs() <= 33, "z {z}");
                    assert!((30..=32).contains(&y), "y {y}");
                    flat_floor(x, y, z)
                });
            assert!(!cells.is_empty(), "seed {seed}");
            assert!(cells.len() <= max_delta_writes(16));
            for cell in &cells {
                assert_eq!(cell.pos[1], 31);
                assert!((cell.pos[0] - 100).abs() <= 32);
                assert!((cell.pos[2] + 100).abs() <= 32);
            }
        }
        // Memoised: at most one classify per distinct
        // queried cell, itself bounded by 7 reads per
        // cavity check, 2 checks per walked point.
        assert!(classify_calls <= 16 * 14 * 545);
    }

    fn test_world<F>(classify: F, max_writes: usize)
        -> DeltaWorld<F>
    {
        DeltaWorld {
            classify,
            writes: Vec::new(),
            written: HashMap::new(),
            seen: HashMap::new(),
            origin: [10, 31, -5],
            query_reach: 7,
            write_reach: 6,
            max_writes,
        }
    }

    #[test]
    fn world_refuses_out_of_box_query_and_write() {
        use horizon_world::registry::BlockStateId;
        use horizon_world::worldgen::feature::FeatureWorld;
        // classify must not run for out-of-box queries,
        // including wrapped/extreme coordinates.
        let mut world = test_world(
            |_, _, _| panic!("classify must not run"), 82);
        for pos in [
            [18, 31, -5], [10, 33, -5], [10, 29, -5],
            [i32::MIN, 31, -5], [10, i32::MAX, -5],
        ] {
            assert_eq!(
                world.block(pos).unwrap(),
                BlockStateId(ID_BEDROCK), "pos {pos:?}");
        }
        // Writes past write_reach or off-plane refused
        // and unrecorded; an in-box write still lands.
        for pos in [[17, 31, -5], [10, 32, -5], [10, 30, -5]] {
            assert!(!world
                .set_block(pos, BlockStateId(ID_LAVA), 3)
                .unwrap(), "pos {pos:?}");
        }
        assert!(world.writes.is_empty());
        assert!(world
            .set_block([16, 31, -5], BlockStateId(ID_LAVA), 3)
            .unwrap());
        assert_eq!(world.writes.len(), 1);
    }

    #[test]
    fn world_write_cap_refuses_and_does_not_record() {
        use horizon_world::registry::BlockStateId;
        use horizon_world::worldgen::feature::FeatureWorld;
        let mut world =
            test_world(|_, _, _| DeltaBlock::Solid, 2);
        for x in [10, 11] {
            assert!(world
                .set_block([x, 31, -5],
                           BlockStateId(ID_MAGMA_BLOCK), 3)
                .unwrap());
        }
        assert!(!world
            .set_block([12, 31, -5],
                       BlockStateId(ID_MAGMA_BLOCK), 3)
            .unwrap());
        assert_eq!(world.writes.len(), 2);
        // The refused cell reads back as caller terrain
        // (solid proxy), not as the refused rim write.
        assert_eq!(
            world.block([12, 31, -5]).unwrap(),
            BlockStateId(ID_BASALT));
        assert_eq!(
            world.block([10, 31, -5]).unwrap(),
            BlockStateId(ID_MAGMA_BLOCK));
    }

    #[test]
    fn classify_may_reenter_delta_cells() {
        // The feature-cache borrow is not held during
        // placement, so a nested call from inside
        // classify works and does not disturb the outer
        // result.
        let mut reentered = false;
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let cells = delta_cells(
            [10, 31, -5], (0, 4), (0, 2), &mut rng,
            |x, y, z| {
                if !reentered {
                    reentered = true;
                    let mut inner_rng =
                        horizon_core::random::LegacyRandom::new(1);
                    let inner = delta_cells(
                        [0, 31, 0], (0, 0), (0, 0),
                        &mut inner_rng, flat_floor);
                    assert_eq!(inner.len(), 1);
                }
                flat_floor(x, y, z)
            });
        assert!(reentered);
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let expected = delta_cells(
            [10, 31, -5], (0, 4), (0, 2), &mut rng,
            flat_floor);
        assert!(!expected.is_empty());
        assert_eq!(cells, expected);
    }

    #[test]
    fn rng_draw_order_and_count_pinned() {
        // Pass6 contract: rim double, rim_x/rim_z
        // samples iff it fired, then rx/rz samples --
        // and nothing else, whatever classify answers.
        use horizon_core::random::RandomSource;
        for seed in 0..32i64 {
            for classify_air in [false, true] {
                let mut rng =
                    horizon_core::random::LegacyRandom::new(seed);
                let _ = delta_cells(
                    [10, 31, -5], (0, 4), (0, 2), &mut rng,
                    |x, y, z| {
                        if classify_air {
                            DeltaBlock::Air
                        } else {
                            flat_floor(x, y, z)
                        }
                    });
                let mut expect =
                    horizon_core::random::LegacyRandom::new(seed);
                if expect.next_double() < 0.9 {
                    let _ = expect
                        .next_int_between_inclusive(0, 2)
                        .unwrap();
                    let _ = expect
                        .next_int_between_inclusive(0, 2)
                        .unwrap();
                }
                let _ = expect
                    .next_int_between_inclusive(0, 4)
                    .unwrap();
                let _ = expect
                    .next_int_between_inclusive(0, 4)
                    .unwrap();
                assert_eq!(rng.state(), expect.state(),
                           "seed {seed} air {classify_air}");
            }
        }
    }

    #[test]
    fn walk_is_diamond_not_rectangle() {
        // size (4,4) forces rx = rz = 4; rim (0,0)
        // forces unshifted contents only. The walk is
        // |x| + |z| <= 4 (41 points), not the 9x9
        // rectangle (81) a naive reading suggests.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let cells = delta_cells(
            [10, 31, -5], (4, 4), (0, 0), &mut rng,
            flat_floor);
        let mut got: Vec<[i32; 3]> =
            cells.iter().map(|c| c.pos).collect();
        assert!(cells.iter()
            .all(|c| c.kind == DeltaKind::Contents));
        got.sort();
        let mut want = Vec::new();
        for dx in -4i32..=4 {
            for dz in -4i32..=4 {
                if dx.abs() + dz.abs() <= 4 {
                    want.push([10 + dx, 31, -5 + dz]);
                }
            }
        }
        want.sort();
        assert_eq!(got, want);
        assert_eq!(cells.len(), 41);
    }

    #[test]
    fn contents_shift_without_rim() {
        // Vendored proof (crates/horizon-world/src/
        // worldgen/delta.rs place/place_at): rim_size
        // is ONE uniform range sampled for BOTH rim_x
        // and rim_z (not an (x, z) pair), the rim
        // write is gated on `draw && rim_x != 0 &&
        // rim_z != 0`, and the contents shift by
        // (rim_x, 0, rim_z) is unconditional. So with
        // rim_size (0, 2) a fired draw with exactly
        // one zero offset shifts contents with no rim
        // write, and both-nonzero writes rim then
        // shifted contents. Replay Horizon's draws
        // (order pinned by rng_draw_order_and_count_
        // pinned) and assert the exact cells per seed.
        use horizon_core::random::RandomSource;
        let (mut shifted_no_rim, mut rim_seen) =
            (false, false);
        for seed in 0..256i64 {
            let mut replay =
                horizon_core::random::LegacyRandom::new(seed);
            let (rim_x, rim_z) =
                if replay.next_double() < 0.9 {
                    (replay
                        .next_int_between_inclusive(0, 2)
                        .unwrap(),
                     replay
                        .next_int_between_inclusive(0, 2)
                        .unwrap())
                } else {
                    (0, 0)
                };
            let contents = DeltaCell {
                pos: [10 + rim_x, 31, -5 + rim_z],
                kind: DeltaKind::Contents,
            };
            let want = if rim_x != 0 && rim_z != 0 {
                rim_seen = true;
                vec![DeltaCell {
                    pos: [10, 31, -5],
                    kind: DeltaKind::Rim,
                }, contents]
            } else {
                shifted_no_rim |= rim_x + rim_z > 0;
                vec![contents]
            };
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let cells = delta_cells(
                [10, 31, -5], (0, 0), (0, 2), &mut rng,
                flat_floor);
            assert_eq!(cells, want, "seed {seed}");
        }
        assert!(shifted_no_rim,
                "no shifted-without-rim case in 256 seeds");
        assert!(rim_seen, "no rim case in 256 seeds");
    }

    #[test]
    fn air_cell_itself_can_be_written() {
        // Horizon's cavity check never requires the
        // walked cell itself to be solid -- only not
        // blocked, air above, non-air on five sides.
        // The caller passes a solid floor cell, but
        // the boundary must not invent a stricter rule.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let cells = delta_cells(
            [10, 31, -5], (0, 0), (0, 0), &mut rng,
            |x, y, z| {
                if y > 31 || (x, y, z) == (10, 31, -5) {
                    DeltaBlock::Air
                } else {
                    DeltaBlock::Solid
                }
            });
        assert_eq!(cells, vec![DeltaCell {
            pos: [10, 31, -5],
            kind: DeltaKind::Contents,
        }]);
    }

    #[test]
    fn vanilla_wrapper_matches_explicit_ranges() {
        // Pass7: the wrapper is exactly delta_cells
        // with the exported vanilla ranges -- same
        // cells, same RNG consumption -- and the
        // exported bounds are the derived ones the
        // caller expands/stamps by.
        assert_eq!(VANILLA_SIZE, (0, 4));
        assert_eq!(VANILLA_RIM_SIZE, (0, 2));
        assert_eq!(VANILLA_WRITE_REACH, 6);
        assert_eq!(VANILLA_QUERY_REACH, 7);
        assert_eq!(VANILLA_MAX_CELLS, max_delta_writes(4));
        for seed in 0..64i64 {
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let cells = vanilla_delta_cells(
                [100, 31, 100], &mut rng, flat_floor);
            let mut expect_rng =
                horizon_core::random::LegacyRandom::new(seed);
            let expected = delta_cells(
                [100, 31, 100], VANILLA_SIZE,
                VANILLA_RIM_SIZE, &mut expect_rng,
                flat_floor);
            assert_eq!(cells, expected, "seed {seed}");
            assert_eq!(rng.state(), expect_rng.state(),
                       "seed {seed}");
            assert!(cells.len() <= VANILLA_MAX_CELLS);
            for cell in &cells {
                assert_eq!(cell.pos[1], 31);
                assert!((cell.pos[0] - 100).abs()
                    <= VANILLA_WRITE_REACH);
                assert!((cell.pos[2] - 100).abs()
                    <= VANILLA_WRITE_REACH);
            }
        }
    }

    #[test]
    fn buried_origin_does_not_fail_the_walk() {
        // BDS attempt model: origin y is uniform
        // [0, 124] with no pre-check, so the origin
        // cell itself may be buried (blocked above)
        // while neighbouring walked cells on the
        // same plane pass the cavity check. size
        // (4, 4) / rim (0, 0): the 41-point diamond
        // minus the origin cell, contents only.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let cells = delta_cells(
            [10, 31, -5], (4, 4), (0, 0), &mut rng,
            |x, y, z| {
                if (x, y, z) == (10, 32, -5) {
                    DeltaBlock::Blocked
                } else {
                    flat_floor(x, y, z)
                }
            });
        assert_eq!(cells.len(), 40);
        assert!(cells.iter()
            .all(|c| c.pos != [10, 31, -5]
                && c.kind == DeltaKind::Contents));
    }

    #[test]
    fn origin_planes_at_bds_y_bounds() {
        // Origin y = 0 and y = 124 are both drawable;
        // classify is then asked at y = -1 / 125 for
        // the cavity neighbours and must answer
        // there (the caller reads density terrain).
        // A floor exactly on the origin plane writes.
        for oy in [0, 124] {
            let mut asked_y = Vec::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(42);
            let cells = delta_cells(
                [10, oy, -5], (0, 0), (0, 0), &mut rng,
                |_, y, _| {
                    asked_y.push(y);
                    if y > oy {
                        DeltaBlock::Air
                    } else {
                        DeltaBlock::Solid
                    }
                });
            assert_eq!(cells, vec![DeltaCell {
                pos: [10, oy, -5],
                kind: DeltaKind::Contents,
            }], "origin y {oy}");
            assert!(asked_y.contains(&(oy - 1)),
                    "no below query at y {oy}");
            assert!(asked_y.contains(&(oy + 1)),
                    "no above query at y {oy}");
        }
    }

    #[test]
    fn anisotropic_walk_exact_cells() {
        // rx != rz: the walk is |x| <= rx, |z| <= rz,
        // |x| + |z| <= max(rx, rz) -- neither the
        // rectangle nor the symmetric diamond. Replay
        // Horizon's draws (rim double, rim samples
        // iff fired, then rx/rz) and assert the exact
        // cell set per seed until an anisotropic
        // case is covered.
        use horizon_core::random::RandomSource;
        let mut anisotropic = false;
        for seed in 0..256i64 {
            let mut replay =
                horizon_core::random::LegacyRandom::new(seed);
            if replay.next_double() < 0.9 {
                let _ = replay
                    .next_int_between_inclusive(0, 0)
                    .unwrap();
                let _ = replay
                    .next_int_between_inclusive(0, 0)
                    .unwrap();
            }
            let rx = replay
                .next_int_between_inclusive(0, 4)
                .unwrap();
            let rz = replay
                .next_int_between_inclusive(0, 4)
                .unwrap();
            anisotropic |= rx != rz;
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let cells = delta_cells(
                [10, 31, -5], (0, 4), (0, 0), &mut rng,
                flat_floor);
            let mut got: Vec<[i32; 3]> =
                cells.iter().map(|c| c.pos).collect();
            assert!(cells.iter()
                .all(|c| c.kind == DeltaKind::Contents));
            got.sort();
            let mut want = Vec::new();
            for dx in -rx..=rx {
                for dz in -rz..=rz {
                    if dx.abs() + dz.abs() <= rx.max(rz) {
                        want.push([10 + dx, 31, -5 + dz]);
                    }
                }
            }
            want.sort();
            assert_eq!(got, want, "seed {seed} rx {rx} rz {rz}");
        }
        assert!(anisotropic, "no rx != rz case in 256 seeds");
    }

    #[test]
    fn contents_blocks_later_writes_rim_does_not() {
        // Pass9: Horizon's blocked set contains the
        // contents block (lava) but not the rim
        // (magma), and this boundary reads its own
        // writes back, so in returned order a
        // position is never written after Contents
        // (no Rim-after-Contents, no second
        // Contents), while Contents-after-Rim does
        // occur (a shifted contents landing on an
        // earlier rim cell) -- duplicate positions
        // are rim-then-contents only.
        let mut contents_over_rim = false;
        for seed in 0..512i64 {
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let cells = vanilla_delta_cells(
                [10, 31, -5], &mut rng, flat_floor);
            let mut seen: HashMap<[i32; 3], DeltaKind> =
                HashMap::new();
            for cell in &cells {
                match seen.get(&cell.pos) {
                    Some(DeltaKind::Contents) => panic!(
                        "seed {seed}: {:?} written over \
                         contents at {:?}", cell.kind,
                        cell.pos),
                    Some(DeltaKind::Rim) => {
                        assert_eq!(cell.kind,
                                   DeltaKind::Contents,
                                   "seed {seed} pos {:?}",
                                   cell.pos);
                        contents_over_rim = true;
                    }
                    None => {}
                }
                seen.insert(cell.pos, cell.kind);
            }
        }
        assert!(contents_over_rim,
                "no contents-over-rim case in 512 seeds");
    }

    #[test]
    fn world_classify_mapping_and_unknown_write() {
        // Pass9: the three caller answers map to
        // exactly the synthetic states Horizon's
        // cavity/blocked checks distinguish (air in
        // its air set, bedrock in its blocked set,
        // basalt in neither), and a write of any
        // state other than rim/contents is refused
        // and unrecorded, so readback still sees
        // caller terrain.
        use horizon_world::registry::BlockStateId;
        use horizon_world::worldgen::feature::FeatureWorld;
        let mut world = test_world(
            |x, _, _| match x {
                10 => DeltaBlock::Air,
                11 => DeltaBlock::Solid,
                _ => DeltaBlock::Blocked,
            }, 82);
        assert_eq!(world.block([10, 31, -5]).unwrap(),
                   BlockStateId(ID_AIR));
        assert_eq!(world.block([11, 31, -5]).unwrap(),
                   BlockStateId(ID_BASALT));
        assert_eq!(world.block([12, 31, -5]).unwrap(),
                   BlockStateId(ID_BEDROCK));
        for id in [ID_AIR, ID_BASALT, ID_BEDROCK] {
            assert!(!world
                .set_block([11, 31, -5],
                           BlockStateId(id), 3)
                .unwrap(), "state id {id}");
        }
        assert!(world.writes.is_empty());
        assert_eq!(world.block([11, 31, -5]).unwrap(),
                   BlockStateId(ID_BASALT));
    }

    #[test]
    fn vanilla_classify_once_within_query_box() {
        // Pass9: the production (vanilla) ranges
        // ask classify at most once per distinct
        // cell and only inside VANILLA_QUERY_REACH
        // in x/z, origin_y ± 1 in y -- the box the
        // caller's overlay/terrain lookup and the
        // expand-by-VANILLA_WRITE_REACH stamp
        // bounds are sized for.
        let mut asked =
            std::collections::HashSet::new();
        for seed in 0..64i64 {
            asked.clear();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let cells = vanilla_delta_cells(
                [100, 31, 100], &mut rng,
                |x, y, z| {
                    assert!(asked.insert((x, y, z)),
                            "seed {seed}: classify asked \
                             twice for ({x}, {y}, {z})");
                    assert!((x - 100).abs()
                            <= VANILLA_QUERY_REACH,
                            "seed {seed} x {x}");
                    assert!((z - 100).abs()
                            <= VANILLA_QUERY_REACH,
                            "seed {seed} z {z}");
                    assert!((30..=32).contains(&y),
                            "seed {seed} y {y}");
                    flat_floor(x, y, z)
                });
            assert!(cells.len() <= VANILLA_MAX_CELLS,
                    "seed {seed}");
        }
    }

    #[test]
    fn rim_written_even_if_shifted_contents_blocked() {
        // Pass10: place_at writes rim first, then
        // cavity-checks the shifted cell on its own;
        // a blocked shifted cell suppresses only the
        // contents, never the rim already written.
        // rim_size (2, 2): shift is (2, 0, 2) whenever
        // the rim draw fires (loop seeds until it does).
        let mut found = false;
        for seed in 0..64i64 {
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let cells = delta_cells(
                [10, 31, -5], (0, 0), (2, 2), &mut rng,
                |x, y, z| {
                    if (x, y, z) == (12, 31, -3) {
                        DeltaBlock::Blocked
                    } else {
                        flat_floor(x, y, z)
                    }
                });
            if cells.len() == 1
                && cells[0].kind == DeltaKind::Rim
            {
                assert_eq!(cells, vec![DeltaCell {
                    pos: [10, 31, -5],
                    kind: DeltaKind::Rim,
                }]);
                found = true;
                break;
            }
            // Draw did not fire: unshifted contents.
            assert_eq!(cells, vec![DeltaCell {
                pos: [10, 31, -5],
                kind: DeltaKind::Contents,
            }], "seed {seed}");
        }
        assert!(found, "rim draw never fired in 64 seeds");
    }

    #[test]
    fn blocked_walked_cell_queries_classify_once() {
        // Pass10: is_clear checks the walked cell
        // against the blocked set first and returns
        // before any neighbour query; place_at then
        // makes no shifted attempt. One walked cell
        // (size 0) => exactly one classify call.
        let mut calls = 0usize;
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let cells = delta_cells(
            [10, 31, -5], (0, 0), (0, 0), &mut rng,
            |_, _, _| {
                calls += 1;
                DeltaBlock::Blocked
            });
        assert!(cells.is_empty());
        assert_eq!(calls, 1);
    }
}
