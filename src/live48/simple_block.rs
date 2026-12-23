//! Lane 48 `simple_block`: Bedrock wrapper over vendored Horizon
//! `horizon_world::worldgen::simple_block::SimpleBlockFeature`
//! (`crates/horizon-world/src/worldgen/simple_block.rs`, 109
//! lines) — vanilla `minecraft:simple_block`: pick a state from
//! the `to_place` block-state provider, reject it if the block
//! cannot survive at the position, place it (placement flags 2),
//! and optionally schedule a block tick 1 tick later
//! (`schedule_tick`, vendored `place`, lines 76-108).
//!
//! LIVE for single-cell vegetation (group E, 2026-12-16;
//! no cargo in this lane, decoration diff + phone test
//! owed): `worldgen::Gen::put_simple_block` stamps
//! `horizon_simple_block_cells` outcomes for dead_bush,
//! fern, short_grass, sweet_berry_bush, mushrooms,
//! flowers, pumpkin and blue_orchid in
//! `decorate_vegetation`. The biome/probability table and
//! the `soil_ok`/`sand_ok` gates stay deliberately: the
//! features adapter's survival approximation accepts
//! sturdy ground (stone included) for soil plants, so
//! deleting the gates (step 3 below) would put grass on
//! stone — weaker than vanilla until the adapter's
//! survival table is exact. Aquatic single cells
//! (seagrass, lily pad) and multi-cell bodies stay local
//! / on their own lanes.
//!
//! # What is a direct Horizon call, what is blocked (grep proof)
//!
//! The selection / survival / placement body below IS Horizon's
//! vendored `SimpleBlockFeature::place`, reached through the
//! public configured-feature dispatcher the features lane already
//! built: `crate::features::horizon_configured_feature_cells`
//! (and its placed-feature twin
//! `horizon_placed_feature_cells`) decode
//! `{"type":"minecraft:simple_block",...}` via
//! `feature_graph.rs` lines 539-546
//! (`SimpleBlockFeature::decode`) and execute it at
//! `feature_graph.rs` lines 1026-1028
//! (`feature.place(world, random, origin)`). This file adds no
//! second selection, survival or placement logic — it only
//! builds the configured-feature JSON (simple / weighted /
//! caller-supplied provider) and validates wrapper inputs before
//! any RNG draw, the same contract the other `features::horizon_*`
//! preset wrappers keep.
//!
//! Blocked: calling `SimpleBlockFeature` directly from here.
//! Grep proof: `SimpleBlockFeature` occurs 0 times in
//! `src/features.rs` and `src/worldgen.rs` today, and the pieces
//! a direct call needs are not reachable —
//! `SimpleBlockFeature::decode` is `pub(crate)` (vendored
//! simple_block.rs line 48); the public `from_json` (line 40)
//! needs `StateProviderBindings` + `StateProviderCatalog` +
//! `BlockPlacementBindings` bound to one Java `BlockRegistry`
//! (registry-identity check, vendored line 55), and `place`
//! needs a `FeatureWorld + PlacementContext` world. The only
//! Bedrock-shaped instances of all of those — the synthetic
//! vegetation palette, its bindings and the name-reading world
//! adapter — are private to `src/features.rs`
//! (`fn veg_palette` line 2226, `fn veg_bindings` line 2362,
//! `struct HorizonVegWorld` line 2556; none is `pub`).
//! Rebuilding them here would duplicate ~700 lines of palette /
//! adapter code, so the dispatcher route above is the direct
//! call; it is the same route the live dimensions huge-fungus
//! caller and the features tests already use for
//! `minecraft:simple_block` (placed-feature test in
//! `src/features.rs`, count + in_square + heightmap over a
//! simple_block).
//!
//! Honest limits inherited from that route (features.rs section
//! doc): existing-block properties are not read, survival /
//! sturdy answers are name-based approximations of vanilla
//! shapes, a block outside the vegetation palette fails decode
//! with Horizon's error, and the plain entries discard the
//! ticks Horizon records — `schedule_tick: true` callers must
//! use the `_with_effects` entries (or the obligation helper)
//! below. Nothing here is phone/BDS-verified.
//!
//! # Dispatcher / schedule contract (pass6)
//!
//! Dispatcher: the JSON built here is decoded by Horizon's
//! `FeatureDefinition` graph (`"minecraft:simple_block"` arm,
//! feature_graph.rs line 539; `to_place` required,
//! `schedule_tick` optional, default `false`, vendored
//! simple_block.rs lines 60-70) against the features lane's
//! palette bindings, cached per thread by JSON text, then
//! executed as `SimpleBlockFeature::place` (feature_graph.rs
//! lines 1026-1028): provider draw, survival check, placement
//! flags 2, then the optional tick. Error split a caller may
//! rely on: wrapper validation errors (bad name, empty/zero
//! weighted entries, zero placed count) and Horizon decode
//! errors (unknown block, malformed provider JSON) happen
//! before any RNG draw, so the caller's RNG is untouched; a
//! Horizon execution error returns `Err` with no cells (the
//! overlay writes are discarded) but may have consumed RNG —
//! do not assume rollback there. `placed == false` with empty
//! cells is vanilla rejection (provider yielded nothing,
//! survival failed, or placement refused), never an error.
//!
//! Schedule: vendored `place` (lines 76-108) calls
//! `schedule_tick(world, origin, 1)` exactly once, only after
//! a successful placement, and only when `schedule_tick` is
//! true — one tick at the origin even when placement wrote
//! two cells (double-plant halves) or three (moss), and no
//! tick on any rejection path. The features adapter now
//! records that call: the `_with_effects` entries surface it
//! verbatim, the plain entries discard it, so for the plain
//! configured entries
//! (`horizon_simple_block_cells` / `_weighted_cells` /
//! `_provider_cells`) the caller owns the obligation:
//! [`simple_block_tick_obligation`] returns it iff
//! `schedule_tick && outcome.placed` and the outcome
//! actually carries a write at the origin (pass6: a
//! fabricated/clipped `placed == true` with no origin
//! cell owes no tick), and the caller must
//! schedule that one block tick (delay
//! [`SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS`]) itself after
//! stamping the cells. Do NOT derive ticks from
//! `outcome.cells` / `final_cells()` — cell count is not tick
//! count. For a placed chain the per-attempt origins are
//! not recoverable from the outcome, so use
//! `horizon_simple_block_placed_cells_with_effects`: its
//! recorded `block_ticks` carry each successful attempt's
//! origin + delay. Passing `schedule_tick: true` to the
//! plain placed entry places blocks and discards every tick.
//! Every configured shape now has an `_with_effects` twin
//! (named, weighted, caller provider, in-dimension), so
//! no `schedule_tick: true` caller need reconstruct the
//! tick; the obligation helper remains for plain-entry
//! outcomes and carries the final origin block's name.
//! Production callers today: worldgen's plain named
//! entry (`schedule_tick: false`) and dimensions.rs
//! nether ground cover via
//! `horizon_simple_block_cells_in` (wired G5 wave,
//! hand-built JSON + direct dispatcher call deleted).
//! Every other entry (provider / weighted / placed /
//! `_with_effects` twins, tick obligation) has zero
//! production caller and is demoted
//! `#[cfg(all(test, feature = "g5-tests"))]`; no
//! production caller uses `schedule_tick: true` yet.
//!
//! # Caller contract (pass6 — read before wiring)
//!
//! - Dimension: plain entries are overworld only (`MIN_Y`
//!   -64 to 319, sea level 63, world seed 0). Nether/end
//!   callers must NOT reuse them — heightmap scans and
//!   sea-level queries would read overworld values; use
//!   `horizon_simple_block_cells_in` (explicit bounds / sea
//!   level / seed, origin gated against those bounds).
//!   dimensions.rs `stamp_nether_simple_block_occupied`
//!   calls `horizon_simple_block_cells_in(short, false,
//!   origin, &mut legacy, &read, 0, 127,
//!   NETHER_LAVA_LEVEL, gen.seed)` — same dispatcher,
//!   same stamp re-check, plus name/origin validation
//!   (hand-built JSON deleted, G5 wave).
//! - Origin: validated here, before any RNG draw or
//!   `block` closure call (pass6): y inside the overworld
//!   column ([`SIMPLE_BLOCK_MIN_Y`]..=[`SIMPLE_BLOCK_MAX_Y`],
//!   placed included even though its heightmap ignores y)
//!   and |x|/|z| <= [`MAX_SIMPLE_BLOCK_COORD`] (placed:
//!   15 less, so the `in_square` +0..=15 spread stays
//!   inside the cap instead of wrapping in Horizon).
//!   Outside that is a wrapper `Err`, never a rejection:
//!   `placed == false` only ever means vanilla said no
//!   at a legal origin.
//! - `block` closure: pure and consistent for the whole
//!   call (it is read repeatedly: below/above/here for
//!   survival, the full column for placed heightmap), and
//!   total over that box — answer terrain everywhere, not
//!   just the target cell, or survival reads air and
//!   rejects. Return only palette-known short names (or
//!   the Bedrock aliases the adapter maps: `deadbush`,
//!   `waterlily`, `reeds`, `grass`, `flowing_water`,
//!   `flowing_lava`) or `None` for air. An unknown name is
//!   NOT air and NOT an error: the adapter reads it as
//!   `stone` (features.rs `veg_state_id`), i.e. sturdy
//!   support — a typo in the closure silently floats
//!   plants. The `to_place` name is the opposite way
//!   round: it must be the Java palette name (`dead_bush`,
//!   not Bedrock `deadbush`); the Bedrock spelling is a
//!   decode `Err` before any RNG draw.
//! - Stamping: stamp `outcome.cells` in order (later
//!   writes win — moss rewrites its own origin) or
//!   `outcome.final_cells()` (deduped, sorted), never a
//!   mix. Map `cell.name` AND `cell.properties` to the
//!   Bedrock state: name-only stamping loses `half`
//!   (double plants), `age`, `waterlogged`, etc. Bounds-
//!   check every cell, not just the origin: a double
//!   plant writes `origin.y + 1`, and placed cells spread
//!   over `origin.x..origin.x + 15` /
//!   `origin.z..origin.z + 15` at heightmap height
//!   (origin.y is ignored by the heightmap modifier;
//!   pass the chunk-min corner as origin.x/z). Placed
//!   `count` is attempts, not successes and not distinct
//!   cells: duplicates and rejections make
//!   `final_cells().len()` smaller, never larger.
//! - If the caller clips/drops any cell (chunk bounds,
//!   name mapping failure), `placed` and the tick
//!   obligation no longer describe the stamped world:
//!   schedule the tick only if the origin cell was
//!   actually stamped, exactly once per stamped run
//!   (re-stamping a retry must not double-schedule), with
//!   the delay counted from the stamping tick, persisted
//!   if the chunk unloads before it fires.
//! - RNG: provider draw precedes the survival check
//!   (vendored `place`), so a weighted rejection has
//!   consumed its draw while a simple-provider rejection
//!   has consumed nothing; do not rewind or re-seed
//!   between attempts expecting vanilla streams. Error
//!   strings are diagnostic text, not a stable API —
//!   branch on `Ok`/`Err` and `placed`, never on the
//!   message. Distinct provider JSON strings are cached
//!   per thread by the dispatcher, so caller-supplied
//!   provider text must come from a bounded set
//!   (datapack/config), not per-position generation.
//! - Limits (validated here, before any RNG draw or
//!   `block` closure call, mirroring Horizon's decode
//!   caps): weighted entries
//!   1..=[`MAX_SIMPLE_BLOCK_WEIGHTED_ENTRIES`], each weight
//!   >= 1 and total weight <= `i32::MAX`; placed count
//!   1..=[`MAX_SIMPLE_BLOCK_PLACED_COUNT`]; short names
//!   <= [`MAX_SIMPLE_BLOCK_NAME_LEN`] bytes, starting with
//!   a lowercase letter, no leading/trailing/doubled
//!   `_` or `/`; caller provider JSON
//!   <= [`MAX_SIMPLE_BLOCK_PROVIDER_JSON_LEN`] bytes and a
//!   single JSON object (typed/state provider) or string
//!   (named holder) — trailing garbage, arrays and bare
//!   scalars are wrapper `Err`s, not Horizon decode
//!   surprises. Duplicate weighted names are allowed and
//!   their weights add. The generated weighted JSON is
//!   exempt from the provider byte cap (8192 entries
//!   legitimately exceed it); it is bounded by the entry
//!   and name caps instead.
//!
//! # Exact wiring (steps 1-2 done by group E for the
//! plants above; step 3 deliberately not done, see LIVE
//! note; steps 4-5 still owed)
//!
//! 1. Registration is DONE (see NOT LIVE above); no
//!    Cargo.toml change needed: `horizon-world` is already a
//!    root dependency and this file only calls
//!    `crate::features`.
//! 2. Production caller — `src/worldgen.rs`
//!    `Gen::decorate_chunk`, the vegetation loop. The biome /
//!    probability table there is placed-feature configuration
//!    and stays; what moves to Horizon is the single-block
//!    selection + survival + placement currently open-coded as
//!    `self.put(overlay, bounds, x, height + 1, z,
//!    "minecraft:<plant>")` behind the local `soil_ok` /
//!    `sand_ok` gate and the overlay occupancy pre-check. For
//!    each migrated single-cell plant (short_grass, fern,
//!    flowers, deadbush, sweet_berry_bush, mushrooms,
//!    melon_block, pumpkin, blue_orchid, seagrass, sea_pickle,
//!    coral blocks, ...):
//!
//!    ```ignore
//!    let out = crate::live48::simple_block::
//!        horizon_simple_block_cells(
//!            "short_grass", false, (x, height + 1, z),
//!            &mut veg_rng,
//!            |bx, by, bz| /* terrain name at cell, None = air:
//!               surface top name at the column height, overlay
//!               name if occupied, else None */)?;
//!    for cell in &out.cells {
//!        // Map name AND properties to the Bedrock state
//!        // (half/age/waterlogged ride in cell.properties);
//!        // bounds-check every cell, a double plant's upper
//!        // half is at origin.y + 1.
//!        self.put_state(overlay, bounds, cell.pos,
//!                       bedrock_state(cell));
//!    }
//!    if let Some(tick) = crate::live48::simple_block::
//!        simple_block_tick_obligation(schedule_tick,
//!            (x, height + 1, z), &out) {
//!        // Only if the origin cell was really stamped;
//!        // exactly once, delay from the stamping tick.
//!        schedule_block_tick(tick.pos, tick.delay_ticks);
//!    }
//!    ```
//!
//!    The `block` closure must answer real terrain names (short
//!    or `minecraft:`-prefixed), not just the overlay, or
//!    Horizon's survival check reads air under every plant and
//!    rejects it — same contract as
//!    `features::horizon_configured_feature_cells`. Bedrock /
//!    Java name differences must be mapped at this boundary
//!    (e.g. Bedrock `deadbush` / `waterlily` vs palette
//!    `dead_bush` / `lily_pad`); a name outside the palette is a
//!    decode `Err`, never a silent placement, so migrate plant
//!    by plant and keep the local `put` for any that error.
//!    Multi-cell local bodies (cactus / bamboo / kelp /
//!    sugar-cane columns, tall_grass / sunflower upper halves)
//!    are NOT simple_block and stay local until their own lanes
//!    land.
//! 3. Delete the local copy as each plant migrates: once a
//!    plant goes through this module, its `soil_ok` / `sand_ok`
//!    condition and occupancy pre-check in `decorate_chunk` are
//!    dead for that plant (Horizon survival + placement replace
//!    them) — remove them plant by plant, and delete the gate
//!    entirely when the last single-cell plant migrates. Grep
//!    proof after wiring: `soil_ok` in `src/worldgen.rs` should
//!    only remain for unmigrated multi-cell bodies.
//! 4. Tests to run after wiring (this lane ran no cargo):
//!    `cargo test simple_block` (the tests below),
//!    `cargo test features` (dispatcher / palette unchanged),
//!    then a decoration diff (vegetation counts per biome vs
//!    the pre-wiring build) and EXBY's phone test before
//!    claiming vegetation placement vanilla — survival answers
//!    are name-based approximations (see limits above), so
//!    counts will move.
//! 5. Schedule recording DONE in-module: features adapter
//!    records ticks; `horizon_simple_block_cells_with_effects`
//!    and `horizon_simple_block_placed_cells_with_effects`
//!    surface them. No production caller uses schedule_tick
//!    yet (worldgen passes false) — wiring one is a caller
//!    lane, not this file.

use crate::features::{
    horizon_configured_feature_cells,
    horizon_configured_feature_cells_in, HorizonFeatureOutcome,
    LegacyRandom,
};
#[cfg(all(test, feature = "g5-tests"))]
use crate::features::{
    horizon_configured_feature_cells_in_with_effects,
    horizon_configured_feature_cells_with_effects,
    horizon_placed_feature_cells,
    horizon_placed_feature_cells_with_effects,
    HorizonFeatureSideEffects, HorizonPlacedCell,
    ScheduledBlockTick,
};

/// Delay Horizon schedules after a successful simple_block
/// placement when `schedule_tick` is true (vendored
/// `SimpleBlockFeature::place`: `schedule_tick(world,
/// position, 1)`).
#[cfg(all(test, feature = "g5-tests"))]
const SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS: i32 = 1;

/// Max weighted entries (Horizon `WeightedList` decode cap,
/// vendored weighted.rs: lists bounded to 8192 entries).
#[cfg(all(test, feature = "g5-tests"))]
const MAX_SIMPLE_BLOCK_WEIGHTED_ENTRIES: usize = 8192;

/// Max placed attempts (Horizon `minecraft:count` provider
/// range 0..=4096, vendored placement.rs; 0 is rejected by
/// this wrapper as a caller bug, not a vanilla no-op).
#[cfg(all(test, feature = "g5-tests"))]
const MAX_SIMPLE_BLOCK_PLACED_COUNT: u32 = 4096;

/// Overworld column floor/ceiling of the plain dispatcher
/// (features.rs `MIN_Y` / `MIN_Y + 383`); origins outside
/// are wrapper errors (header caller contract).
const SIMPLE_BLOCK_MIN_Y: i32 = crate::worldgen::MIN_Y;
const SIMPLE_BLOCK_MAX_Y: i32 = crate::worldgen::MAX_Y;

/// Wrapper cap on |origin.x| / |origin.z|: far outside any
/// generation chunk, far inside i32 so Horizon's
/// `in_square`/survival neighbour arithmetic cannot wrap.
const MAX_SIMPLE_BLOCK_COORD: i32 = 30_000_000;

/// Max short block-name length (palette names are far
/// shorter; this only bounds JSON building).
const MAX_SIMPLE_BLOCK_NAME_LEN: usize = 128;

/// Max caller-supplied provider JSON size. The dispatcher
/// caches decoded features per thread by JSON text, so an
/// unbounded provider is an unbounded cache entry.
#[cfg(all(test, feature = "g5-tests"))]
const MAX_SIMPLE_BLOCK_PROVIDER_JSON_LEN: usize = 65_536;

/// One block tick the caller must schedule itself: the
/// features world adapter swallows Horizon's
/// `schedule_block_tick` call, so the obligation is handed
/// back instead of being silently dropped (header contract).
#[cfg(all(test, feature = "g5-tests"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SimpleBlockTick {
    pub pos: (i32, i32, i32),
    /// Short Java name of the final write at `pos`
    /// (later writes win, as when stamping): the block
    /// the tick belongs to, so a Bedrock scheduler need
    /// not re-derive it from the outcome.
    pub block: &'static str,
    pub delay_ticks: i32,
}

/// Tick obligation of one configured simple_block run
/// (`horizon_simple_block_cells` / `_weighted_cells` /
/// `_provider_cells` at `origin`): `Some` exactly when
/// `schedule_tick` was true, Horizon placed the block and
/// the outcome carries a write at `origin` — one tick at
/// `origin`, however many cells placement wrote
/// (double-plant halves are two cells, still one tick),
/// and `None` on every rejection and on an inconsistent
/// outcome (`placed` with no origin cell: clipped or
/// fabricated, nothing there to tick). Not valid for the placed entry,
/// whose per-attempt origins the outcome does not carry.
/// The caller must only act on `Some` if it actually stamped
/// the origin cell (no clipping/mapping drop), exactly once
/// per stamped run, delay counted from the stamping tick.
#[cfg(all(test, feature = "g5-tests"))]
fn simple_block_tick_obligation(
    schedule_tick: bool,
    origin: (i32, i32, i32),
    outcome: &HorizonFeatureOutcome,
) -> Option<SimpleBlockTick> {
    if !schedule_tick || !outcome.placed {
        return None;
    }
    // Last write at the origin wins (stamping order),
    // so it names the block that actually stands there.
    outcome
        .cells
        .iter()
        .rev()
        .find(|c| c.pos == origin)
        .map(|cell| SimpleBlockTick {
            pos: origin,
            block: cell.name,
            delay_ticks: SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS,
        })
}

/// Short block name safe to interpolate into configured-feature
/// JSON (no quotes/braces/namespace injection) — same rule as
/// the private `veg_valid_name` in `features.rs`, plus an
/// optional `minecraft:` prefix, which is stripped.
fn valid_short_name(name: &str) -> Option<&str> {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let bytes = short.as_bytes();
    let shape_ok = !bytes.is_empty()
        && short.len() <= MAX_SIMPLE_BLOCK_NAME_LEN
        && bytes[0].is_ascii_lowercase()
        && (bytes[bytes.len() - 1].is_ascii_lowercase()
            || bytes[bytes.len() - 1].is_ascii_digit())
        && !short.contains("//")
        && !short.contains("__")
        && bytes.iter().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'_' | b'/')
        });
    shape_ok.then_some(short)
}

/// Origin gate shared by every entry (header contract):
/// overworld y, capped |x|/|z| (`spread` reserves the
/// placed `in_square` +15). Runs before any RNG draw or
/// `block` closure call, so a bad origin cannot panic a
/// closure that assumes legal coordinates.
fn validate_origin(
    origin: (i32, i32, i32),
    spread: bool,
) -> Result<(), String> {
    validate_origin_in(
        origin, spread, SIMPLE_BLOCK_MIN_Y, SIMPLE_BLOCK_MAX_Y)
}

/// [`validate_origin`] against explicit dimension bounds
/// (nether 0..=127 etc.); inverted bounds reject every
/// origin, before any RNG draw or closure call.
fn validate_origin_in(
    origin: (i32, i32, i32),
    spread: bool,
    min_y: i32,
    max_y: i32,
) -> Result<(), String> {
    let max_xz = MAX_SIMPLE_BLOCK_COORD - if spread { 15 } else { 0 };
    if !(-max_xz..=max_xz).contains(&origin.0)
        || !(-max_xz..=max_xz).contains(&origin.2)
    {
        return Err(format!(
            "simple_block origin {origin:?} outside \
             |x|,|z| <= {max_xz}"
        ));
    }
    if !(min_y..=max_y).contains(&origin.1) {
        return Err(format!(
            "simple_block origin y {} outside {}..={}",
            origin.1, min_y, max_y
        ));
    }
    Ok(())
}

/// `minecraft:simple` provider JSON for a validated short name.
fn named_provider(short: &str) -> String {
    format!(
        "{{\"type\":\"minecraft:simple\",\"state\":\
         {{\"id\":\"minecraft:{short}\"}}}}"
    )
}

/// Caller provider gate: bounded size, one JSON object
/// (typed or full-state provider) or string (named
/// holder, resolved — or rejected — by Horizon's catalog
/// at decode). Everything else is a wrapper error before
/// the dispatcher caches or decodes anything.
#[cfg(all(test, feature = "g5-tests"))]
fn validate_provider_json(provider_json: &str) -> Result<(), String> {
    if provider_json.len() > MAX_SIMPLE_BLOCK_PROVIDER_JSON_LEN {
        return Err(format!(
            "simple_block provider JSON {} bytes > {}",
            provider_json.len(),
            MAX_SIMPLE_BLOCK_PROVIDER_JSON_LEN
        ));
    }
    match serde_json::from_str::<serde_json::Value>(provider_json) {
        Ok(serde_json::Value::Object(_))
        | Ok(serde_json::Value::String(_)) => Ok(()),
        Ok(_) => Err(
            "simple_block provider JSON must be an object              or holder string"
                .into(),
        ),
        Err(e) => Err(format!(
            "invalid simple_block provider JSON: {e}"
        )),
    }
}

/// Configured run behind the origin gate. Internal
/// generated providers (named/weighted) come through here
/// directly, exempt from the caller provider byte cap.
fn run_configured(
    provider_json: &str,
    schedule_tick: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    validate_origin(origin, false)?;
    horizon_configured_feature_cells(
        &simple_block_json(provider_json, schedule_tick),
        origin,
        rng,
        block,
    )
}

/// [`run_configured`] plus recorded side effects: the
/// shared body of every configured `_with_effects`
/// entry, so no configured shape (named / weighted /
/// caller provider) can silently drop Horizon's tick.
#[cfg(all(test, feature = "g5-tests"))]
fn run_configured_with_effects(
    provider_json: &str,
    schedule_tick: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<
    (HorizonFeatureOutcome, HorizonFeatureSideEffects), String>
{
    validate_origin(origin, false)?;
    horizon_configured_feature_cells_with_effects(
        &simple_block_json(provider_json, schedule_tick),
        origin,
        rng,
        block,
    )
}

/// Configured-feature JSON for one `minecraft:simple_block`
/// whose `to_place` is the caller-supplied block-state provider
/// JSON (datapack shape, e.g. a `minecraft:rule_based` or
/// `minecraft:noise_threshold` provider this wrapper does not
/// model). The provider text is interpolated verbatim — it is
/// trusted datapack JSON, not user input; this builder does
/// no validation, so prefer
/// [`horizon_simple_block_provider_cells`], which gates size
/// and shape before dispatch. Malformed JSON or an unknown
/// block surfaces as a decode error from the `*_cells`
/// entries, never a panic.
fn simple_block_json(
    provider_json: &str,
    schedule_tick: bool,
) -> String {
    format!(
        "{{\"type\":\"minecraft:simple_block\",\
         \"to_place\":{provider_json},\
         \"schedule_tick\":{schedule_tick}}}"
    )
}

/// Run one `minecraft:simple_block` with a caller-supplied
/// `to_place` provider JSON through Horizon's own
/// `SimpleBlockFeature::place` (provider selection, survival
/// check, ordered placement) at `origin`, reading existing
/// blocks from `block` (short or `minecraft:`-prefixed name,
/// `None` = air; the closure must answer terrain, not just an
/// overlay, for the survival check). `placed == false` with no
/// cells means the provider yielded nothing or the block could
/// not survive there — vanilla behaviour, not an error.
#[cfg(all(test, feature = "g5-tests"))]
pub fn horizon_simple_block_provider_cells(
    provider_json: &str,
    schedule_tick: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    // Origin first: a bad origin must not pay for (or
    // be masked by) provider parsing.
    validate_origin(origin, false)?;
    validate_provider_json(provider_json)?;
    run_configured(provider_json, schedule_tick, origin, rng, block)
}

/// [`horizon_simple_block_provider_cells`] plus the
/// side effects Horizon recorded: the entry a
/// `schedule_tick: true` caller-provider run must use
/// (the plain entry discards the recorded tick; the
/// obligation helper only reconstructs it).
#[cfg(all(test, feature = "g5-tests"))]
pub fn horizon_simple_block_provider_cells_with_effects(
    provider_json: &str,
    schedule_tick: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<
    (HorizonFeatureOutcome, HorizonFeatureSideEffects), String>
{
    validate_origin(origin, false)?;
    validate_provider_json(provider_json)?;
    run_configured_with_effects(
        provider_json, schedule_tick, origin, rng, block)
}

/// One named block through Horizon's `SimpleBlockFeature`
/// (`minecraft:simple` state provider): the direct replacement
/// for a local single `put` behind a hand-written survival
/// gate. `name` is a short palette name (`"short_grass"`) or
/// `minecraft:`-prefixed. An invalid name errors before any RNG
/// draw; a name outside the features palette errors with
/// Horizon's decode error.
pub fn horizon_simple_block_cells(
    name: &str,
    schedule_tick: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    let Some(short) = valid_short_name(name) else {
        return Err(format!("invalid simple_block name {name:?}"));
    };
    run_configured(
        &named_provider(short), schedule_tick, origin, rng, block)
}

/// [`horizon_simple_block_cells`] in an explicit dimension
/// (bounds, sea level, world seed): the entry nether/end
/// callers must use instead of hand-building simple_block
/// JSON for the features dispatcher (dimensions.rs
/// `stamp_nether_simple_block_occupied` today — integrator
/// patch in the header). Origin y is gated against
/// `min_y..=max_y` here, before any RNG draw or closure
/// call; the dispatcher re-validates bounds/origin.
#[allow(clippy::too_many_arguments)]
pub fn horizon_simple_block_cells_in(
    name: &str,
    schedule_tick: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    let Some(short) = valid_short_name(name) else {
        return Err(format!("invalid simple_block name {name:?}"));
    };
    validate_origin_in(origin, false, min_y, max_y)?;
    horizon_configured_feature_cells_in(
        &simple_block_json(&named_provider(short), schedule_tick),
        origin, rng, &block, None,
        min_y, max_y, sea_level, world_seed)
}

/// [`horizon_simple_block_cells_in`] plus recorded
/// side effects: a nether/end `schedule_tick: true`
/// caller gets Horizon's recorded tick (origin, block,
/// delay [`SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS`]) instead
/// of the plain entry's silent discard — the dimension
/// form of [`horizon_simple_block_cells_with_effects`].
/// Test-only (demoted G5 wave): no production caller.
#[allow(clippy::too_many_arguments)]
#[cfg(all(test, feature = "g5-tests"))]
pub fn horizon_simple_block_cells_in_with_effects(
    name: &str,
    schedule_tick: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    world_seed: i64,
) -> Result<
    (HorizonFeatureOutcome, HorizonFeatureSideEffects), String>
{
    let Some(short) = valid_short_name(name) else {
        return Err(format!("invalid simple_block name {name:?}"));
    };
    validate_origin_in(origin, false, min_y, max_y)?;
    horizon_configured_feature_cells_in_with_effects(
        &simple_block_json(&named_provider(short), schedule_tick),
        origin, rng, &block, None,
        min_y, max_y, sea_level, world_seed)
}

/// [`horizon_simple_block_cells`] plus the side effects
/// Horizon recorded: with `schedule_tick: true` a placed
/// block yields exactly one `effects.block_ticks` entry
/// (origin, delay [`SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS`]) —
/// the recorded tick itself, not a reconstruction. The
/// plain entries discard recorded effects, so a caller
/// that schedules ticks must use this entry (or
/// [`simple_block_tick_obligation`] on the plain outcome).
#[cfg(all(test, feature = "g5-tests"))]
pub fn horizon_simple_block_cells_with_effects(
    name: &str,
    schedule_tick: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<
    (HorizonFeatureOutcome, HorizonFeatureSideEffects), String>
{
    let Some(short) = valid_short_name(name) else {
        return Err(format!("invalid simple_block name {name:?}"));
    };
    validate_origin(origin, false)?;
    horizon_configured_feature_cells_with_effects(
        &simple_block_json(&named_provider(short), schedule_tick),
        origin, rng, block)
}

/// Weighted choice of one block through Horizon's
/// `SimpleBlockFeature` (`minecraft:weighted` state provider,
/// vanilla draw order inside Horizon): `entries` is
/// `(short name, weight)`; duplicate names are allowed and
/// their weights add. Empty/over-cap entries
/// (>[`MAX_SIMPLE_BLOCK_WEIGHTED_ENTRIES`]), a zero weight,
/// a total weight over `i32::MAX` or an invalid name error
/// before any RNG draw. The draw precedes the survival
/// check, so a floating rejection still consumes it.
#[cfg(all(test, feature = "g5-tests"))]
pub fn horizon_simple_block_weighted_cells(
    entries: &[(&str, u32)],
    schedule_tick: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    // Origin first: a bad origin must not pay for
    // building up to 8192 entries of provider JSON.
    validate_origin(origin, false)?;
    let provider = weighted_provider(entries)?;
    run_configured(&provider, schedule_tick, origin, rng, block)
}

/// [`horizon_simple_block_weighted_cells`] plus the
/// side effects Horizon recorded: with
/// `schedule_tick: true` the one recorded tick names
/// the block the weighted draw actually picked — the
/// entry a tick-scheduling weighted caller must use
/// (the plain entry discards it).
#[cfg(all(test, feature = "g5-tests"))]
pub fn horizon_simple_block_weighted_cells_with_effects(
    entries: &[(&str, u32)],
    schedule_tick: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<
    (HorizonFeatureOutcome, HorizonFeatureSideEffects), String>
{
    validate_origin(origin, false)?;
    let provider = weighted_provider(entries)?;
    run_configured_with_effects(
        &provider, schedule_tick, origin, rng, block)
}

/// Validated `minecraft:weighted` provider JSON shared
/// by both weighted entries (all gates before any RNG
/// draw or closure call).
#[cfg(all(test, feature = "g5-tests"))]
fn weighted_provider(
    entries: &[(&str, u32)],
) -> Result<String, String> {
    if entries.is_empty() {
        return Err("empty simple_block weighted entries".into());
    }
    if entries.len() > MAX_SIMPLE_BLOCK_WEIGHTED_ENTRIES {
        return Err(format!(
            "too many simple_block weighted entries: {} > {}",
            entries.len(),
            MAX_SIMPLE_BLOCK_WEIGHTED_ENTRIES
        ));
    }
    let mut total: u64 = 0;
    let mut parts = Vec::with_capacity(entries.len());
    for (name, weight) in entries {
        let Some(short) = valid_short_name(name) else {
            return Err(format!(
                "invalid simple_block name {name:?}"
            ));
        };
        if *weight == 0 {
            return Err(format!(
                "zero simple_block weight for {name:?}"
            ));
        }
        total += u64::from(*weight);
        if total > i32::MAX as u64 {
            return Err(
                "simple_block total weight exceeds i32::MAX"
                    .into(),
            );
        }
        parts.push(format!(
            "{{\"data\":{{\"id\":\"minecraft:{short}\"}},\
             \"weight\":{weight}}}"
        ));
    }
    Ok(format!(
        "{{\"type\":\"minecraft:weighted\",\"entries\":[{}]}}",
        parts.join(",")
    ))
}

/// Placed simple_block: Horizon's `FeaturePlacer` chain
/// count + in_square + heightmap
/// (`MOTION_BLOCKING_NO_LEAVES`) over one named block — the
/// vanilla grass/flower patch shape, and the exact chain the
/// features placed-feature test exercises. `origin` is the
/// chunk corner the placer spreads over; cells land on the
/// heightmap surface read from `block`; `origin.y` is
/// ignored (heightmap sets y), `origin.x/z` should be the
/// chunk-min corner, cells spread +0..=15 from it, and
/// `count` is attempts, not distinct cells. `count` outside
/// 1..=[`MAX_SIMPLE_BLOCK_PLACED_COUNT`] errors before any
/// RNG draw. `schedule_tick: true` places but the plain
/// entry discards the recorded ticks — use
/// [`horizon_simple_block_placed_cells_with_effects`] if
/// ticks matter (header schedule contract).
#[cfg(all(test, feature = "g5-tests"))]
pub fn horizon_simple_block_placed_cells(
    name: &str,
    schedule_tick: bool,
    count: u32,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    let json = placed_json(name, schedule_tick, count, origin)?;
    horizon_placed_feature_cells(&json, origin, rng, block)
}

/// [`horizon_simple_block_placed_cells`] plus recorded
/// side effects: with `schedule_tick: true` every
/// successful attempt yields one `effects.block_ticks`
/// entry at its own (otherwise unrecoverable) origin,
/// delay [`SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS`] — this is
/// the placed entry a tick-scheduling caller must use;
/// the plain placed entry discards those ticks.
#[cfg(all(test, feature = "g5-tests"))]
pub fn horizon_simple_block_placed_cells_with_effects(
    name: &str,
    schedule_tick: bool,
    count: u32,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<
    (HorizonFeatureOutcome, HorizonFeatureSideEffects), String>
{
    let json = placed_json(name, schedule_tick, count, origin)?;
    horizon_placed_feature_cells_with_effects(
        &json, origin, rng, block)
}

/// Validated placed-feature JSON shared by both placed
/// entries (name/count/origin gates before any RNG draw).
#[cfg(all(test, feature = "g5-tests"))]
fn placed_json(
    name: &str,
    schedule_tick: bool,
    count: u32,
    origin: (i32, i32, i32),
) -> Result<String, String> {
    let Some(short) = valid_short_name(name) else {
        return Err(format!("invalid simple_block name {name:?}"));
    };
    if count == 0 {
        return Err("zero simple_block placed count".into());
    }
    if count > MAX_SIMPLE_BLOCK_PLACED_COUNT {
        return Err(format!(
            "simple_block placed count {count} > {}",
            MAX_SIMPLE_BLOCK_PLACED_COUNT
        ));
    }
    validate_origin(origin, true)?;
    Ok(format!(
        "{{\"feature\":{},\
         \"placement\":[{{\"type\":\"minecraft:count\",\
         \"count\":{count}}},\
         {{\"type\":\"minecraft:in_square\"}},\
         {{\"type\":\"minecraft:heightmap\",\"heightmap\":\
         \"MOTION_BLOCKING_NO_LEAVES\"}}]}}",
        simple_block_json(&named_provider(short), schedule_tick)
    ))
}

#[cfg(all(test, feature = "g5-tests"))]
mod tests {
    use super::*;
    // LegacyRandom::next_long is a RandomSource trait method
    // (no inherent impl); the tests below pin RNG stream
    // position with it, so the trait must be in scope here.
    use horizon_core::random::RandomSource;

    fn ground(
        _x: i32,
        y: i32,
        _z: i32,
    ) -> Option<&'static str> {
        if y == 63 {
            Some("grass_block")
        } else if y < 63 {
            Some("dirt")
        } else {
            None
        }
    }

    #[test]
    fn simple_block_places_on_soil_and_rejects_floating() {
        let mut rng = LegacyRandom::new(9);
        let out = horizon_simple_block_cells(
            "short_grass",
            false,
            (8, 64, 8),
            &mut rng,
            ground,
        )
        .expect("simple_block places");
        assert!(out.placed, "{out:?}");
        assert_eq!(out.count("short_grass"), 1, "{out:?}");
        assert_eq!(out.cells[0].pos, (8, 64, 8));

        // Survival check is Horizon's: no soil below, no block.
        let mut rng = LegacyRandom::new(9);
        let out = horizon_simple_block_cells(
            "minecraft:short_grass",
            false,
            (8, 70, 8),
            &mut rng,
            ground,
        )
        .expect("floating simple_block is not an error");
        assert!(!out.placed, "{out:?}");
        assert!(out.cells.is_empty(), "{out:?}");

        // schedule_tick is accepted and still places (the tick
        // itself is swallowed by the wrapper world — header).
        let mut rng = LegacyRandom::new(9);
        let out = horizon_simple_block_cells(
            "poppy",
            true,
            (8, 64, 8),
            &mut rng,
            ground,
        )
        .expect("schedule_tick simple_block places");
        assert!(out.placed && out.count("poppy") == 1, "{out:?}");
    }

    #[test]
    fn simple_block_weighted_and_placed() {
        let mut rng = LegacyRandom::new(4);
        let out = horizon_simple_block_weighted_cells(
            &[("short_grass", 3), ("dandelion", 1), ("poppy", 1)],
            false,
            (8, 64, 8),
            &mut rng,
            ground,
        )
        .expect("weighted simple_block places");
        assert!(out.placed, "{out:?}");
        assert_eq!(out.final_cells().len(), 1, "{out:?}");
        assert!(
            matches!(
                out.final_cells()[0].name,
                "short_grass" | "dandelion" | "poppy"
            ),
            "{out:?}"
        );

        // Placed chain: count + in_square + heightmap, every
        // cell on the surface (y=64 over the y=63 ground).
        let mut rng = LegacyRandom::new(9);
        let out = horizon_simple_block_placed_cells(
            "short_grass",
            false,
            8,
            (0, 0, 0),
            &mut rng,
            ground,
        )
        .expect("placed simple_block places");
        assert!(out.count("short_grass") >= 1, "{out:?}");
        assert!(
            out.final_cells().iter().all(|c| c.pos.1 == 64),
            "{out:?}"
        );
    }

    #[test]
    fn simple_block_invalid_inputs_error_without_rng() {
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_simple_block_cells(
            "short_grass\"}",
            false,
            (8, 64, 8),
            &mut rng,
            ground,
        )
        .is_err());
        assert!(horizon_simple_block_weighted_cells(
            &[],
            false,
            (8, 64, 8),
            &mut rng,
            ground,
        )
        .is_err());
        assert!(horizon_simple_block_weighted_cells(
            &[("poppy", 0)],
            false,
            (8, 64, 8),
            &mut rng,
            ground,
        )
        .is_err());
        assert!(horizon_simple_block_placed_cells(
            "short_grass",
            false,
            0,
            (0, 0, 0),
            &mut rng,
            ground,
        )
        .is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());

        // Unknown block is Horizon's decode error, not a panic
        // or a silent placement.
        let mut rng = LegacyRandom::new(1);
        assert!(horizon_simple_block_cells(
            "no_such_block",
            false,
            (8, 64, 8),
            &mut rng,
            ground,
        )
        .is_err());

        // Caller-supplied provider entry reaches Horizon too
        // (simple provider here; rule_based/noise_threshold
        // datapack shapes take the same verbatim path), and a
        // malformed provider is a decode Err, not a panic.
        let mut rng = LegacyRandom::new(9);
        let out = horizon_simple_block_provider_cells(
            "{\"type\":\"minecraft:simple\",\"state\":\
             {\"id\":\"minecraft:dandelion\"}}",
            false,
            (8, 64, 8),
            &mut rng,
            ground,
        )
        .expect("provider simple_block places");
        assert!(out.placed && out.count("dandelion") == 1, "{out:?}");
        let mut rng = LegacyRandom::new(9);
        assert!(horizon_simple_block_provider_cells(
            "not json",
            false,
            (8, 64, 8),
            &mut rng,
            ground,
        )
        .is_err());

        // JSON shape carries provider + schedule_tick verbatim.
        let json = simple_block_json(
            "{\"type\":\"minecraft:simple\"}",
            true,
        );
        assert!(json.contains("\"minecraft:simple_block\""));
        assert!(json.contains("\"schedule_tick\":true"));
        assert_eq!(
            json,
            "{\"type\":\"minecraft:simple_block\",\
             \"to_place\":{\"type\":\"minecraft:simple\"},\
             \"schedule_tick\":true}"
        );
    }

    #[test]
    fn simple_block_schedule_contract() {
        // schedule_tick changes nothing observable except the
        // obligation: same seed, same cells, same RNG state.
        let mut rng_off = LegacyRandom::new(9);
        let off = horizon_simple_block_cells(
            "poppy", false, (8, 64, 8), &mut rng_off, ground,
        )
        .expect("unscheduled poppy places");
        let mut rng_on = LegacyRandom::new(9);
        let on = horizon_simple_block_cells(
            "poppy", true, (8, 64, 8), &mut rng_on, ground,
        )
        .expect("scheduled poppy places");
        assert_eq!(off.placed, on.placed);
        assert_eq!(off.cells, on.cells);
        assert_eq!(rng_off.next_long(), rng_on.next_long());

        // Obligation: exactly one tick at the origin, delay 1,
        // only when scheduled and placed.
        assert_eq!(
            simple_block_tick_obligation(true, (8, 64, 8), &on),
            Some(SimpleBlockTick {
                pos: (8, 64, 8),
                block: "poppy",
                delay_ticks: SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS,
            })
        );
        assert_eq!(SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS, 1);
        assert_eq!(
            simple_block_tick_obligation(false, (8, 64, 8), &off),
            None
        );

        // Rejection (floating) owes no tick even when asked.
        let mut rng = LegacyRandom::new(9);
        let rejected = horizon_simple_block_cells(
            "poppy", true, (8, 70, 8), &mut rng, ground,
        )
        .expect("floating poppy is not an error");
        assert!(!rejected.placed && rejected.cells.is_empty());
        assert_eq!(
            simple_block_tick_obligation(true, (8, 70, 8), &rejected),
            None
        );
    }

    #[test]
    fn simple_block_dispatcher_errors_leave_rng_untouched() {
        // Wrapper validation: every malformed name shape.
        for bad in [
            "",
            "minecraft:",
            "other:poppy",
            "Poppy",
            "poppy-x",
            "poppy.x",
            " poppy",
            "poppy ",
        ] {
            let mut rng = LegacyRandom::new(5);
            assert!(
                horizon_simple_block_cells(
                    bad, false, (8, 64, 8), &mut rng, ground,
                )
                .is_err(),
                "{bad:?} must error"
            );
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long(), "{bad:?}");
        }

        // A bad later weighted entry errors before any draw,
        // not after picking among the valid prefix.
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_simple_block_weighted_cells(
            &[("poppy", 1), ("Bad Name", 1)],
            false,
            (8, 64, 8),
            &mut rng,
            ground,
        )
        .is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());

        // Horizon decode errors (unknown block, malformed
        // provider) also precede placement: RNG untouched.
        for run in 0..2 {
            let mut rng = LegacyRandom::new(5);
            let result = if run == 0 {
                horizon_simple_block_cells(
                    "no_such_block",
                    false,
                    (8, 64, 8),
                    &mut rng,
                    ground,
                )
            } else {
                horizon_simple_block_provider_cells(
                    "not json",
                    false,
                    (8, 64, 8),
                    &mut rng,
                    ground,
                )
            };
            assert!(result.is_err());
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long());
        }
    }

    #[test]
    fn simple_block_weighted_deterministic_and_single() {
        // Same seed, same pick — Horizon's draw order is the
        // only randomness, the wrapper adds none.
        let pick = |seed: i64| {
            let mut rng = LegacyRandom::new(seed);
            horizon_simple_block_weighted_cells(
                &[("short_grass", 3), ("dandelion", 1), ("poppy", 1)],
                false,
                (8, 64, 8),
                &mut rng,
                ground,
            )
            .expect("weighted places")
            .cells
        };
        assert_eq!(pick(4), pick(4));

        // A single weighted entry lands exactly where the
        // named entry does.
        let mut rng = LegacyRandom::new(4);
        let weighted = horizon_simple_block_weighted_cells(
            &[("poppy", 7)],
            false,
            (8, 64, 8),
            &mut rng,
            ground,
        )
        .expect("single weighted places");
        assert_eq!(weighted.count("poppy"), 1, "{weighted:?}");
        assert_eq!(weighted.cells[0].pos, (8, 64, 8));
    }

    #[test]
    fn simple_block_limits_error_without_rng() {
        // Weighted caps mirror Horizon decode (8192 entries,
        // total weight <= i32::MAX) but fail here, clearly,
        // before JSON building or any RNG draw.
        let many = vec![("poppy", 1u32);
            MAX_SIMPLE_BLOCK_WEIGHTED_ENTRIES + 1];
        for entries in [
            many.as_slice(),
            &[("poppy", u32::MAX)][..],
            &[("poppy", i32::MAX as u32), ("dandelion", 1)][..],
        ] {
            let mut rng = LegacyRandom::new(5);
            assert!(horizon_simple_block_weighted_cells(
                entries, false, (8, 64, 8), &mut rng, ground,
            )
            .is_err());
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long());
        }
        // Boundary total weight still places, duplicates add.
        let mut rng = LegacyRandom::new(4);
        let out = horizon_simple_block_weighted_cells(
            &[("minecraft:poppy", i32::MAX as u32)],
            false, (8, 64, 8), &mut rng, ground,
        )
        .expect("max-weight weighted places");
        assert_eq!(out.count("poppy"), 1, "{out:?}");
        let mut rng = LegacyRandom::new(4);
        let out = horizon_simple_block_weighted_cells(
            &[("poppy", 1), ("poppy", 2)],
            false, (8, 64, 8), &mut rng, ground,
        )
        .expect("duplicate weighted names place");
        assert_eq!(out.count("poppy"), 1, "{out:?}");

        // Placed count cap (Horizon count provider 0..=4096).
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_simple_block_placed_cells(
            "short_grass",
            false,
            MAX_SIMPLE_BLOCK_PLACED_COUNT + 1,
            (0, 0, 0),
            &mut rng,
            ground,
        )
        .is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn simple_block_caller_contract_edges() {
        // to_place needs the Java palette name; the Bedrock
        // spelling is a decode Err, RNG untouched.
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_simple_block_cells(
            "deadbush", false, (8, 64, 8), &mut rng, ground,
        )
        .is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        let mut rng = LegacyRandom::new(5);
        let out = horizon_simple_block_cells(
            "dead_bush", false, (8, 64, 8), &mut rng, ground,
        )
        .expect("dead_bush places on soil");
        assert!(out.placed, "{out:?}");

        // Closure hazard, pinned: an unknown terrain name
        // reads as stone (sturdy), not air — a closure typo
        // floats the plant instead of rejecting it.
        let typo = |_x: i32, y: i32, _z: i32| {
            (y == 63).then_some("no_such_terrain")
        };
        let mut rng = LegacyRandom::new(9);
        let out = horizon_simple_block_cells(
            "poppy", false, (8, 64, 8), &mut rng, typo,
        )
        .expect("unknown closure name is not an error");
        assert!(out.placed, "{out:?}");

        // Draw order: simple rejection consumes no RNG,
        // weighted rejection consumed its provider draw
        // (provider precedes survival in vendored place).
        let mut rng = LegacyRandom::new(9);
        let out = horizon_simple_block_cells(
            "poppy", false, (8, 70, 8), &mut rng, ground,
        )
        .expect("floating poppy is not an error");
        assert!(!out.placed);
        let mut expect = LegacyRandom::new(9);
        assert_eq!(rng.next_long(), expect.next_long());
        let mut rng = LegacyRandom::new(9);
        let out = horizon_simple_block_weighted_cells(
            &[("poppy", 3), ("dandelion", 2)],
            false, (8, 70, 8), &mut rng, ground,
        )
        .expect("floating weighted is not an error");
        assert!(!out.placed && out.cells.is_empty(), "{out:?}");
        let mut expect = LegacyRandom::new(9);
        assert_ne!(rng.next_long(), expect.next_long());

        // Malformed provider shapes: decode Err, RNG intact.
        for bad in ["", "null", "[]", "{}", "42"] {
            let mut rng = LegacyRandom::new(5);
            assert!(
                horizon_simple_block_provider_cells(
                    bad, false, (8, 64, 8), &mut rng, ground,
                )
                .is_err(),
                "{bad:?} must error"
            );
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long());
        }
        // schedule_tick:false is emitted verbatim too.
        assert_eq!(
            simple_block_json("{\"type\":\"minecraft:simple\"}", false),
            "{\"type\":\"minecraft:simple_block\",\
             \"to_place\":{\"type\":\"minecraft:simple\"},\
             \"schedule_tick\":false}"
        );
    }

    #[test]
    fn simple_block_double_plant_and_placed_spread() {
        // Double plant: two cells, lower then upper, half in
        // properties (name-only stamping would lose it), and
        // still exactly one tick obligation at the origin.
        let mut rng = LegacyRandom::new(9);
        let out = horizon_simple_block_cells(
            "tall_grass", true, (8, 64, 8), &mut rng, ground,
        )
        .expect("tall_grass places");
        assert!(out.placed, "{out:?}");
        assert_eq!(out.cells.len(), 2, "{out:?}");
        assert_eq!(out.cells[0].pos, (8, 64, 8));
        assert_eq!(out.cells[1].pos, (8, 65, 8));
        assert!(out.cells[0].properties
            .contains(&("half", "lower")), "{out:?}");
        assert!(out.cells[1].properties
            .contains(&("half", "upper")), "{out:?}");
        assert_eq!(
            simple_block_tick_obligation(true, (8, 64, 8), &out),
            Some(SimpleBlockTick {
                pos: (8, 64, 8),
                block: "tall_grass",
                delay_ticks: SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS,
            })
        );

        // Placed spread: origin.x/z + 0..=15, y from the
        // heightmap (origin.y ignored); count is attempts,
        // so max count still dedupes to at most 16x16 cells.
        let mut rng = LegacyRandom::new(9);
        let out = horizon_simple_block_placed_cells(
            "minecraft:short_grass",
            false,
            MAX_SIMPLE_BLOCK_PLACED_COUNT,
            (16, 0, 32),
            &mut rng,
            ground,
        )
        .expect("max-count placed places");
        assert!(out.placed, "{out:?}");
        let finals = out.final_cells();
        assert!(!finals.is_empty() && finals.len() <= 256);
        assert!(finals.iter().all(|c| {
            (16..=31).contains(&c.pos.0)
                && c.pos.1 == 64
                && (32..=47).contains(&c.pos.2)
        }), "{finals:?}");
    }

    #[test]
    fn simple_block_pass6_origin_gate() {
        // Boundaries are legal, one past them is not;
        // placed reserves the in_square +15 spread.
        for origin in [
            (MAX_SIMPLE_BLOCK_COORD, SIMPLE_BLOCK_MAX_Y,
             -MAX_SIMPLE_BLOCK_COORD),
            (0, SIMPLE_BLOCK_MIN_Y, 0),
        ] {
            assert!(validate_origin(origin, false).is_ok(),
                    "{origin:?}");
        }
        assert!(validate_origin(
            (MAX_SIMPLE_BLOCK_COORD - 15, 64, 0), true).is_ok());
        for (origin, spread) in [
            ((MAX_SIMPLE_BLOCK_COORD + 1, 64, 0), false),
            ((i32::MIN, 64, 0), false),
            ((0, SIMPLE_BLOCK_MAX_Y + 1, 0), false),
            ((0, SIMPLE_BLOCK_MIN_Y - 1, 0), false),
            ((MAX_SIMPLE_BLOCK_COORD - 14, 64, 0), true),
            ((0, i32::MAX, 0), true),
        ] {
            assert!(validate_origin(origin, spread).is_err(),
                    "{origin:?} spread={spread}");
        }

        // Every entry rejects a bad origin before any RNG
        // draw and without calling the block closure.
        let no_call = |_: i32, _: i32, _: i32|
            -> Option<&'static str> {
            panic!("closure called for invalid input")
        };
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_simple_block_cells(
            "poppy", false, (8, 320, 8), &mut rng, no_call,
        ).is_err());
        assert!(horizon_simple_block_weighted_cells(
            &[("poppy", 1)], false, (i32::MAX, 64, 8),
            &mut rng, no_call,
        ).is_err());
        assert!(horizon_simple_block_provider_cells(
            "{\"type\":\"minecraft:simple\",\"state\":\
             {\"id\":\"minecraft:poppy\"}}",
            false, (8, -65, 8), &mut rng, no_call,
        ).is_err());
        assert!(horizon_simple_block_placed_cells(
            "poppy", false, 4,
            (MAX_SIMPLE_BLOCK_COORD, 64, 0), &mut rng, no_call,
        ).is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn simple_block_pass6_name_and_provider_gates() {
        let no_call = |_: i32, _: i32, _: i32|
            -> Option<&'static str> {
            panic!("closure called for invalid input")
        };
        // Name shape: no leading/trailing/doubled separator,
        // no digit start, bounded length.
        let long = "a".repeat(MAX_SIMPLE_BLOCK_NAME_LEN + 1);
        for bad in ["_poppy", "poppy_", "poppy__x", "9poppy",
                    "/poppy", "poppy/", "poppy//x",
                    long.as_str()] {
            let mut rng = LegacyRandom::new(5);
            assert!(horizon_simple_block_cells(
                bad, false, (8, 64, 8), &mut rng, no_call,
            ).is_err(), "{bad:?} must error");
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long());
        }

        // Provider shape/size: trailing garbage, bare
        // scalars and oversized text are wrapper errors,
        // closure untouched, RNG untouched.
        let oversized = format!(
            "{{\"type\":\"minecraft:simple\"}}{}",
            " ".repeat(MAX_SIMPLE_BLOCK_PROVIDER_JSON_LEN));
        for bad in ["{\"type\":\"minecraft:simple\"} garbage",
                    "true", "\"unterminated",
                    oversized.as_str()] {
            let mut rng = LegacyRandom::new(5);
            assert!(horizon_simple_block_provider_cells(
                bad, false, (8, 64, 8), &mut rng, no_call,
            ).is_err(), "provider must error");
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long());
        }
        // Object and holder-string shapes pass the gate
        // (Horizon decode decides the rest).
        assert!(validate_provider_json(
            "{\"id\":\"minecraft:poppy\"}").is_ok());
        assert!(validate_provider_json(
            "\"minecraft:some_holder\"").is_ok());
    }

    #[test]
    fn simple_block_pass6_tick_needs_origin_cell() {
        // Fabricated/clipped outcomes owe no tick: placed
        // with no cells, or cells only elsewhere.
        for cells in [
            Vec::new(),
            vec![HorizonPlacedCell {
                pos: (8, 65, 8),
                name: "poppy",
                properties: Vec::new(),
            }],
        ] {
            let outcome = HorizonFeatureOutcome {
                placed: true,
                cells,
            };
            assert_eq!(
                simple_block_tick_obligation(
                    true, (8, 64, 8), &outcome),
                None
            );
        }
        // Origin write present (even rewritten later):
        // exactly the one obligation.
        let outcome = HorizonFeatureOutcome {
            placed: true,
            cells: vec![
                HorizonPlacedCell {
                    pos: (8, 64, 8),
                    name: "poppy",
                    properties: Vec::new(),
                },
                HorizonPlacedCell {
                    pos: (8, 64, 8),
                    name: "dandelion",
                    properties: Vec::new(),
                },
            ],
        };
        assert_eq!(
            simple_block_tick_obligation(true, (8, 64, 8), &outcome),
            Some(SimpleBlockTick {
                pos: (8, 64, 8),
                block: "dandelion",
                delay_ticks: SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS,
            })
        );
    }

    #[test]
    fn simple_block_in_dimension_bounds_and_effects() {
        // Nether-shaped bounds (0..=127, lava level 31):
        // places low in the column where the plain
        // overworld entry's sea level/bounds would differ.
        let low = |_x: i32, y: i32, _z: i32| {
            if y == 9 { Some("grass_block") }
            else if y < 9 { Some("dirt") } else { None }
        };
        let mut rng = LegacyRandom::new(9);
        let out = horizon_simple_block_cells_in(
            "poppy", false, (8, 10, 8), &mut rng, low,
            0, 127, 31, 42)
            .expect("in-dimension poppy places");
        assert!(out.placed && out.count("poppy") == 1, "{out:?}");
        assert_eq!(out.cells[0].pos, (8, 10, 8));

        // Origin outside the dimension (or inverted
        // bounds) errors before RNG/closure, even though
        // y=200 is a legal overworld origin.
        let no_call = |_: i32, _: i32, _: i32|
            -> Option<&'static str> {
            panic!("closure called for invalid input")
        };
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_simple_block_cells_in(
            "poppy", false, (8, 200, 8), &mut rng, no_call,
            0, 127, 31, 42).is_err());
        assert!(horizon_simple_block_cells_in(
            "poppy", false, (8, 10, 8), &mut rng, no_call,
            127, 0, 31, 42).is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());

        // Recorded tick, not reconstructed: exactly one,
        // at the origin, delay 1, naming the placed block;
        // schedule off records none, rejection none.
        let mut rng = LegacyRandom::new(9);
        let (out, fx) = horizon_simple_block_cells_with_effects(
            "poppy", true, (8, 64, 8), &mut rng, ground)
            .expect("scheduled poppy places");
        assert!(out.placed, "{out:?}");
        assert_eq!(fx.block_ticks, vec![ScheduledBlockTick {
            pos: (8, 64, 8), block: "poppy",
            delay: SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS }]);
        let mut rng = LegacyRandom::new(9);
        let (_, fx) = horizon_simple_block_cells_with_effects(
            "poppy", false, (8, 64, 8), &mut rng, ground)
            .expect("unscheduled poppy places");
        assert!(fx.block_ticks.is_empty(), "{fx:?}");
        let mut rng = LegacyRandom::new(9);
        let (out, fx) = horizon_simple_block_cells_with_effects(
            "poppy", true, (8, 70, 8), &mut rng, ground)
            .expect("floating poppy is not an error");
        assert!(!out.placed && fx.block_ticks.is_empty());

        // Placed chain: one recorded tick per successful
        // attempt (== cells written), each on the surface
        // with delay 1 — origins the outcome alone loses.
        let mut rng = LegacyRandom::new(9);
        let (out, fx) =
            horizon_simple_block_placed_cells_with_effects(
                "short_grass", true, 8, (0, 0, 0),
                &mut rng, ground)
                .expect("placed scheduled grass places");
        assert!(!fx.block_ticks.is_empty(), "{out:?} {fx:?}");
        assert_eq!(fx.block_ticks.len(), out.cells.len());
        assert!(fx.block_ticks.iter().all(|t| {
            t.block == "short_grass"
                && t.delay == SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS
                && t.pos.1 == 64
                && (0..=15).contains(&t.pos.0)
                && (0..=15).contains(&t.pos.2)
        }), "{fx:?}");
    }

    #[test]
    fn simple_block_effects_twins_for_every_configured_shape() {
        // Weighted: the recorded tick names the block
        // the draw actually picked (== origin cell).
        let mut rng = LegacyRandom::new(4);
        let (out, fx) =
            horizon_simple_block_weighted_cells_with_effects(
                &[("short_grass", 3), ("dandelion", 1),
                  ("poppy", 1)],
                true, (8, 64, 8), &mut rng, ground)
                .expect("weighted scheduled places");
        assert!(out.placed, "{out:?}");
        assert_eq!(fx.block_ticks.len(), 1, "{fx:?}");
        assert_eq!(fx.block_ticks[0].pos, (8, 64, 8));
        assert_eq!(fx.block_ticks[0].block, out.cells[0].name);
        assert_eq!(fx.block_ticks[0].delay,
                   SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS);
        // Weighted rejection records no tick.
        let mut rng = LegacyRandom::new(4);
        let (out, fx) =
            horizon_simple_block_weighted_cells_with_effects(
                &[("poppy", 1)], true, (8, 70, 8),
                &mut rng, ground)
                .expect("floating weighted is not an error");
        assert!(!out.placed && fx.block_ticks.is_empty());

        // Caller provider: same recorded-tick contract.
        let mut rng = LegacyRandom::new(9);
        let (out, fx) =
            horizon_simple_block_provider_cells_with_effects(
                "{\"type\":\"minecraft:simple\",\"state\":\
                 {\"id\":\"minecraft:poppy\"}}",
                true, (8, 64, 8), &mut rng, ground)
                .expect("provider scheduled places");
        assert!(out.placed, "{out:?}");
        assert_eq!(fx.block_ticks, vec![ScheduledBlockTick {
            pos: (8, 64, 8), block: "poppy",
            delay: SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS }]);

        // In-dimension: nether bounds, recorded tick;
        // schedule off records none.
        let low = |_x: i32, y: i32, _z: i32| {
            if y == 9 { Some("grass_block") }
            else if y < 9 { Some("dirt") } else { None }
        };
        let mut rng = LegacyRandom::new(9);
        let (out, fx) =
            horizon_simple_block_cells_in_with_effects(
                "poppy", true, (8, 10, 8), &mut rng, low,
                0, 127, 31, 42)
                .expect("in-dimension scheduled places");
        assert!(out.placed, "{out:?}");
        assert_eq!(fx.block_ticks, vec![ScheduledBlockTick {
            pos: (8, 10, 8), block: "poppy",
            delay: SIMPLE_BLOCK_SCHEDULE_DELAY_TICKS }]);
        let mut rng = LegacyRandom::new(9);
        let (_, fx) =
            horizon_simple_block_cells_in_with_effects(
                "poppy", false, (8, 10, 8), &mut rng, low,
                0, 127, 31, 42)
                .expect("in-dimension unscheduled places");
        assert!(fx.block_ticks.is_empty(), "{fx:?}");

        // Invalid input on every new twin: Err before
        // any RNG draw or closure call.
        let no_call = |_: i32, _: i32, _: i32|
            -> Option<&'static str> {
            panic!("closure called for invalid input")
        };
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_simple_block_weighted_cells_with_effects(
            &[("poppy", 0)], true, (8, 64, 8),
            &mut rng, no_call).is_err());
        assert!(horizon_simple_block_provider_cells_with_effects(
            "not json", true, (8, 64, 8),
            &mut rng, no_call).is_err());
        assert!(horizon_simple_block_cells_in_with_effects(
            "poppy", true, (8, 200, 8), &mut rng, no_call,
            0, 127, 31, 42).is_err());
        // Bad origin beats bad provider/entries (origin
        // gate first, no JSON built or parsed).
        assert!(horizon_simple_block_provider_cells(
            "not json", false, (8, 320, 8),
            &mut rng, no_call).is_err());
        assert!(horizon_simple_block_weighted_cells(
            &[("Bad Name", 1)], false, (i32::MAX, 64, 8),
            &mut rng, no_call).is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }
}
