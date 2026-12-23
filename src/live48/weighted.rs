//! live48 lane: weighted choice over the vendored Horizon
//! `worldgen::weighted` (LGPL-3.0-or-later, same licence as this
//! tree; this note is the attribution).
//!
//! G6 pass (2026-12-16, grep/read-verified, no cargo run
//! in this lane, nothing phone-verified): remaining walks
//! 1,2,5,6,7,9 and optional 8 below are now WIRED to this
//! module and their local walks deleted -- piglin barter +
//! natural spawn (entities.rs), cat gift + sheep/rabbit/
//! llama (mob_passive.rs), enchant select (gameplay.rs),
//! fishing item pick (items.rs), hero gift (villager.rs);
//! each keeps its exact RNG draw/stream and fallback
//! (piglin/fishing non-finite rolls preserved caller-side;
//! sole shift: fishing junk item_roll exactly 0.57, see
//! item 7). Dead production surface demoted test-only /
//! private; public surface is exactly the wired entries
//! (MAX_ENTRIES, pick_index, pick_index_with,
//! pick_index_with_u32, pick_index_roll_with,
//! pick_index_roll_with_u32, pick_index_roll32_with,
//! pick_index_wide_with, pick_index_roll32_wide_with).
//! Jigsaw oversized tables now delegate to vendored wide
//! choice (`pick_index_wide_with` /
//! `pick_index_roll32_wide_with`); local fallback walks
//! deleted. Still parked: JSON decode, BDS diff + phone.
//!
//! Pass-11 status (2026-12-16): WIRED-LIVE on
//! the structure-loot path. Production
//! callers outside this file, exact: (a) structures.rs
//! `roll_loot_def` (:4938) -> `pick_index_with_u32` (:4961),
//! reached live via `roll_real_loot_table_rng` (:5035) /
//! `roll_real_loot_table` (:5053) <- containers.rs
//! `roll_loot_table` (:4045) <- `fill_loot` (:4066), and
//! commands.rs `roll_loot` (:7105); output effect: which
//! loot entry each chest/brush/command roll yields.
//! (b) structures.rs `roll_weighted` (:5178) ->
//! `pick_index_with` (:5196), reached via
//! `roll_trial_reward` (:5279) and the ominous spawner
//! (:5606); output: trial consumable / spawner stack.
//! Contract items 3+4 are therefore DONE as specified
//! (same PyRandom draw, last-entry fallback; empty
//! `roll_weighted` table now empty stack, not panic).
//! (c) jigsaw.rs `weighted_position` (:1700) ->
//! `pick_index_with` (:1709) serving
//! `TemplatePool::weighted_pick` (:1824, `Draws::Yung`
//! only) + `resolve_pool_alias` Random (:5452), and
//! `apply_random_index` (:3495) ->
//! `pick_index_roll32_with` (:3509): still no production
//! generation path reaches these (assembly is
//! `Draws::Vanilla` shuffled `trial_order`; no production
//! pool constructs `Processor::ApplyRandom`), so the
//! jigsaw arm alone would not be live -- the loot arm is.
//! WEIGHTED-POOL DUPLICATE, noted not hidden: the pool
//! pick exists three times -- vendored horizon-world
//! `Pool::weighted` (structure/jigsaw.rs:438, wide
//! `draw` + local subtract walk, crate-internal), this
//! lane's jigsaw `weighted_position` delegating to
//! vendored `WeightedList::sample` with its own local
//! fallback walk (jigsaw.rs:1714) for >8192 /
//! total>i32::MAX, and `apply_random_index`'s fallback
//! walk (jigsaw.rs:3516). Retiring the duplicates needs
//! the vendored wide `draw` made pub (owner lane) or a
//! production Yung/ApplyRandom pool; do not add a fourth
//! copy here. Pass 11 also fixed a gap in this file:
//! closure helpers collected `len` weights before the
//! 8192 cap was checked, so a huge `len` allocated (and
//! called the closure) before returning `None`/Err; they
//! now reject over-cap `len` first, same result, pinned
//! by test. Remaining walks re-grepped this pass:
//! subtract sites entities :2338/:17403, gameplay :2561,
//! mob_passive :1981/:2480, villager :3358, jigsaw
//! fallbacks :1714/:3516, fishing `acc +=` items :3104;
//! no new walk, tables unchanged (piglin 459, fishing
//! 60/25/2/13, treasure 31, junk 100 incl. 0.57 edge).
//!
//! Pass-7 status: the only
//! production caller is still jigsaw (below), re-audited
//! this pass — `weighted_position` clamps weights
//! (`clamp(0, 150)` / `max(0)`) and computes its `i64`
//! total from the same clamped weights, so the vendored
//! list never rejects a caller-valid table, and
//! ApplyRandom's fallback covers every rejection. One
//! real fail was in this file and is fixed:
//! `pick_index_roll32` computed its draw in `f32`, so a
//! total above 2^24 rounded and a boundary roll picked
//! the wrong entry versus the caller's `f64` fallback
//! (weights `[16_777_217, 16_777_217]`, roll 0.5: drew
//! 16_777_216, exact boundary 16_777_217); it now
//! delegates to the `f64` draw, pinned by a test. Every
//! remaining walk below was re-read at its current line
//! numbers (drift since pass 6: piglin, natural-spawn,
//! cat, sheep/rabbit/llama). `grep -rnE
//! '\b(r|roll|pick) -= ' src/*.rs` shows exactly the
//! seven contract subtract sites (entities x2,
//! structures x2, mob_passive cat+sheep, gameplay) plus
//! the two jigsaw fallbacks (and an unrelated mob_ai
//! countdown `*r -= 1`), and `acc +=` shows only
//! fishing; no new weighted walk appeared. Mounted
//! (`src/live48/mod.rs:30 pub mod weighted;`) and referenced
//! only from `src/jigsaw.rs` (wired-partial, see pass 8) —
//! `weighted_position` (now :1365, via `pick_index_with` +
//! `MAX_ENTRIES`) serving
//! `TemplatePool::weighted_pick` (now :1466) and the
//! `PoolAlias::Random` arm of `resolve_pool_alias` (now
//! :4509), plus `apply_random_index` (now :2902) via
//! `pick_index_roll32_with` (now :2910). The two caller-side edges
//! pass 3 flagged are FIXED caller-side (wave 5, verified by
//! reading jigsaw.rs, not by running it): totals/draws are
//! `i64` end to end (`weighted_draw`, `weighted_total`, so no `as i32` wrap before the fallback), and the
//! ApplyRandom local walk is now the fallback for EVERY
//! vendored rejection (>8192 lists and total over
//! `i32::MAX`), not only >8192. Every other weighted walk in
//! `src/` is still unwired (contract list below) — do not
//! count this module as live beyond the jigsaw caller.
//!
//! # What is real Horizon here, called directly, not rewritten
//!
//! `crates/horizon-world/src/worldgen/weighted.rs` (148 lines),
//! reached as `horizon_world::worldgen::weighted` (`pub mod
//! worldgen`, horizon-world lib.rs:155; `pub mod weighted;`,
//! worldgen.rs:90). Its public surface, exactly:
//!
//! ```text
//! pub struct WeightedList<T>            // weighted.rs:7
//!   pub fn new(Vec<(T, i32)>) -> Result<Self, DecodeError>   // :15
//!   pub fn entries(&self) -> &[(T, i32)]                     // :42
//!   pub fn sample(&self, &mut impl RandomSource)
//!       -> Result<&T, InvalidBound>                          // :45
//! pub struct OptionalWeightedList<T>    // weighted.rs:84
//!   pub fn new(Vec<(T, i32)>) -> Result<Self, DecodeError>   // :86
//!   pub fn entries(&self) -> &[(T, i32)]                     // :89
//!   pub fn sample(&self, &mut impl RandomSource)
//!       -> Result<Option<&T>, InvalidBound>                  // :92
//! ```
//!
//! Semantics inherited unchanged: ordered entries, zero weights
//! retained but never picked, at most 8192 entries, no negative
//! weights, total in `1..=i32::MAX` for `WeightedList` (zero
//! total allowed only for `OptionalWeightedList`, whose sample
//! then returns `None` consuming no draw), and even a singleton
//! of total weight 1 consumes one bounded draw
//! (`next_int_bound(total)`, vanilla draw consumption).
//!
//! This file adds no selection algorithm of its own. It only
//! (a) re-exports the two vendored types, (b) builds
//! `WeightedList<usize>` index lists from the weight shapes
//! `src/` already has, and (c) adapts the draw: several Bedrock
//! call sites must keep their existing RNG stream (PyRandom
//! `randint`, xorshift `next_int` modulo, a caller-supplied
//! `[0,1)` roll) instead of switching to Horizon's
//! `RandomSource`. For those, the caller draws exactly as today
//! and hands the bounded integer (or roll) to `pick_index*` /
//! `pick_index_roll*`, which feed it to the vendored `sample`
//! through a private fixed-draw `RandomSource`. The cumulative
//! walk is therefore always Horizon's; only who produced the
//! bounded integer differs, and each call site keeps its exact
//! current draw count and stream. Call sites that already hold
//! a Horizon stream (`features::LegacyRandom`,
//! `block_tick::Rng::horizon()`, `horizon_core::LegacyRandom`)
//! should use [`sample_index`] / [`WeightedList::sample`]
//! directly and skip the fixed-draw adapter.
//!
//! # Blocked, with grep proof (2026-12-16, this tree;
//! wide choice since unblocked, see below)
//!
//! The vendored JSON decoder is crate-private to
//! `horizon-world`; `src/` is a different crate, so it
//! is not callable from here. The wide-total CHOICE is
//! callable (`weighted::pick_wide` / `pick_wide_roll`,
//! wrapped by `pick_index_wide_with` /
//! `pick_index_roll32_wide_with`, live in jigsaw); only
//! the RNG-owning `weighted::draw` stays crate-private,
//! so wide callers hand over their own bounded draw:
//!
//! ```text
//! $ grep -n 'pub(crate)' crates/horizon-world/src/worldgen/weighted.rs
//! 51:    pub(crate) fn decode(
//! 99:    pub(crate) fn decode(
//! 109:pub(crate) fn draw(total: i64, random: &mut impl RandomSource) -> Option<i64> {
//! ```
//!
//! Consequences, stated plainly:
//! * No `[{data, weight}]` JSON decoding in this lane. Datapack
//!   weighted providers keep entering through the vendored
//!   value/state/height providers that decode internally
//!   (e.g. the `minecraft:weighted` JSON `src/features.rs`
//!   already emits); this wrapper takes already-decoded weights.
//! * Totals above `i32::MAX` / entries over 8192 go
//!   through the wide wrappers above, not the narrow
//!   `pick_index*` helpers (those still return `None` on
//!   overflow, pinned by test). No local copy and no
//!   scaled-weights approximation (scaling would change
//!   the probabilities).
//!
//! # Remaining walks: exact contract for the integrator
//!
//! Items 3+4 landed (pass 11 header); the rest is not live
//! until these edits land in the owning files (this lane
//! owns only this file). Line numbers are
//! this tree, 2026-12-16 pass 11 (line numbers re-grepped
//! this pass; other lanes move them fast). Each replacement keeps the
//! caller's RNG, draw count, and stream; only the walk is
//! deleted. Equivalence for every draw / boundary roll, and
//! every divergence, is pinned by the `remaining_*` tests at
//! the bottom of this file (test-only oracles reproducing the
//! current walks; no production algorithm lives here).
//!
//! 1. `src/entities.rs` `piglin_barter_roll` (:2325, walk
//!    :2331-2339): pick becomes
//!    `pick_index_roll_with_u32(PIGLIN_BARTER_TABLE.len(),
//!    |i| PIGLIN_BARTER_TABLE[i].1, roll)`, indexing the table
//!    for name/count as today (the `count_roll` clamp/span
//!    formula :2333-2335 moves with the chosen entry,
//!    unchanged), keeping the
//!    `("minecraft:gravel", 8)` fallback for `None` (unreachable
//!    for this 18-entry, total-459 table). DIVERGENCE, decide
//!    explicitly: a non-finite `roll` today clamps to NaN and
//!    casts to pick 0 (first entry, book); `pick_index_roll*`
//!    reads it as `0.5`. Finite rolls, including negative and
//!    >= 1, agree exactly (same `0.999_999` clamp).
//! 2. `src/entities.rs` natural-spawn pick in
//!    `try_natural_spawn` (:17292, walk :17396-17404): keep
//!    `rng.randint(0, total_weight - 1)`, replace the walk with
//!    `pick_index_with(filtered.len(), |i| filtered[i].1, draw)`
//!    and `name = filtered[idx].0`, keeping `filtered[0].0` as
//!    the `None` fallback. Every `spawn_types` weight
//!    literal is 1..=8 today (86 tuples, pass-6 grep), so
//!    `None` is unreachable as wired; and keep the `randint`
//!    call itself even though `PyRandom::randint`
//!    (entities.rs, `PyRandom::randint`) consumes no draw when `b <= a`
//!    (total 1, or a hypothetical total <= 0 returning 0) —
//!    deleting it as an optimisation would be stream-safe
//!    today but breaks the keep-the-draw rule if randint
//!    ever changes. Weights must stay non-negative:
//!    today's walk lets a negative weight inflate the roll and
//!    pick a later entry; `pick_index*` returns `None` instead
//!    (pinned). Zero weights agree (never picked).
//! 3. DONE (pass 11, live: see header). Was: `src/structures.rs` `roll_loot_def` (now :4938, call :4961; walk was
//!    :4926-4936): per roll, keep `rng.randint(1, total as
//!    i32)`, pass `pick - 1` as the draw to
//!    `pick_index_with_u32(pool.entries.len(),
//!    |i| pool.entries[i].weight, (pick - 1) as u32)`; delete
//!    the subtract-until-`<= 0` walk. The `total == 0` pool
//!    skip stays, as does the last-entry default for `None`.
//!    Zero-weight entries agree (never picked, even first).
//!    Overflow edge, decide explicitly: `total` is a `u32`
//!    sum cast `as i32` for the draw, so a pool totalling
//!    over `i32::MAX` wraps the bound today (and the `u32`
//!    sum itself can wrap); through `pick_index_with_u32`
//!    it is `None` -> last entry, after the same single
//!    `randint` draw (which itself consumes nothing when
//!    the wrapped bound is <= 1). No current pool is near
//!    this; do not add a pre-draw guard, it would change
//!    the draw count versus today.
//! 4. DONE (pass 11, live: see header). Was: `src/structures.rs` `roll_weighted` (now :5178, call :5196; walk was
//!    :5152-5158): same shape over its `(weight, item, min,
//!    max, meta)` table with `pick_index_with(table.len(),
//!    |i| table[i].0, rng.randint(1, total.max(1)) - 1)`;
//!    `None` keeps today's last-entry fallback (and an empty
//!    table, which panics today at `table[table.len() - 1]`,
//!    becomes `None` — decide the fallback explicitly when
//!    wiring). Negative weights diverge as in (2), and the
//!    `i32` total sum can overflow (panic in debug, wrap in
//!    release) before either walk runs; the replacement
//!    does not fix that unless the integrator also moves
//!    the total to `total_weight_with` — if they do, note
//!    `randint(1, total.max(1))` must still be drawn (it
//!    consumes nothing at total <= 1) to keep the stream.
//! 5. `src/mob_passive.rs` `cat_gift` (:2471, walk
//!    :2478-2482; subtract-then-`< 0`, not test-then-
//!    subtract — pinned as its own oracle in pass 6): keep
//!    the 70% chance and
//!    `rng.next_int(total)` (modulo stream), replace the walk
//!    with `pick_index_with(CAT_GIFTS.len(),
//!    |i| CAT_GIFTS[i].1.max(0), draw)` — the `.max(0)` is
//!    load-bearing, it is what today's walk does — keeping
//!    `CAT_GIFTS.last()` for `None`.
//! 6. `src/gameplay.rs` `bedrock_select_enchants` (:2529,
//!    walk :2557-2563): replace the pick walk with
//!    `pick_index_roll_with(candidates.len(),
//!    |i| candidates[i].2, roll())`, `None` keeping today's
//!    last-candidate default; the remove-and-skip-incompatible
//!    loop and the extra-enchant decay stay exactly as they
//!    are (Bedrock rules, not Horizon's). Candidate weights
//!    are `ENCHANT_TABLE_DATA` e.1, all 1..=10 today
//!    (gameplay.rs, pass-7 read), so `None` cannot
//!    fire while `total > 0`; keep the last-candidate
//!    default anyway. The caller already
//!    clamps rolls to `[0, 0.999_999]` and reads non-finite as
//!    `0.5`, so there is no divergence here at all.
//! 7. `src/items.rs` `fishing_loot` (:3092, `pick`
//!    closure :3100-3108): the item tables
//!    are integral `f64` weights, so each `pick(table)` becomes
//!    `pick_index_roll_with(table.len(),
//!    |i| table[i].1 as i32, item_roll)`.
//!    DIVERGENCES, decide explicitly: `item_roll` is unclamped
//!    today — NaN and >= 1 fall through to the last entry,
//!    negative picks the first; `pick_index_roll*` reads NaN
//!    as `0.5` and clamps the rest (negative and >= 1 then
//!    agree, NaN does not). The category thresholds
//!    (fish/treasure/junk, luck-shifted, `roll` clamped to
//!    `0.999` not `0.999_999`) are NOT a plain weighted pick
//!    while luck can floor junk at 0; keep them, or pass the
//!    already-clamped roll — do not silently re-derive them.
//!    All three tables are pinned as of pass 9 (fish
//!    60/25/2/13, treasure 5/6/5/5/5/5 = 31, junk
//!    17/10/10/10/10/5/5/10/10/1/10/2 = 100; pass-6
//!    treasure/junk tables were stale). ONE further
//!    divergence, decide explicitly: junk item_roll
//!    exactly 0.57 -- today's f64 cumulative-fraction
//!    walk picks index 5 (stick), because the summed
//!    fractions through index 4 land at/below the 0.57
//!    literal, while the integer draw
//!    `(0.57 * 100) as i32` is 56 (f64 0.57*100 =
//!    56.999...), picking index 4 (rotten_flesh). Every
//!    other milli-grid roll agrees (pinned). Wiring
//!    fishing therefore shifts that single exact roll
//!    one entry earlier; if that is unacceptable, keep
//!    the local `pick` closure for junk only. And the
//!    `xp` line
//!    (:3109, also from unclamped `item_roll`) stays
//!    untouched — only the `pick` closure is replaced.
//! 8. Optional, same shape, fixed-100 tables in
//!    `src/mob_passive.rs`: `sheep_color` (:1972, walk
//!    :1978-1982; climate lists, weights [5,5,5,3] in
//!    every climate, remainder 82 then the
//!    `next_int(500) < 499` common/pink second draw),
//!    `rabbit_variant` (:2053), `llama_strength` (:2524) can draw `rng.next_int(100)` once and call
//!    `pick_index` with the weights plus the remainder as a
//!    final entry (sheep: list weights + `82` for the
//!    common/pink second draw, which stays a second draw;
//!    rabbit `[50,10,20,10,9,1]`, llama `[54,26,14,5,1]`).
//!    Only wire these if the species lane wants the tables as
//!    data; behaviour is identical either way (pinned for all
//!    100 draws).
//!
//! 9. `src/villager.rs` `roll_hero_gift` (:3342, walk
//!    :3350-3362): replace the walk
//!    with `pick_index_with_u32(entries.len(),
//!    |i| entries[i].weight,
//!    loot_roll % total.max(1))`, indexing `entries` for
//!    the may_be_empty/count logic as today; `None`
//!    keeps today's fall-through `None` (empty entries
//!    and zero-weight entries agree: never picked).
//!    No RNG is consumed here either way (`loot_roll`
//!    is caller-supplied), so the stream is untouched.
//!
//! After steps 1,2,5,6,7 and 9 (3+4 done), `grep -rnE '\b(r|roll|pick) -= '
//! src/*.rs` should show only the two jigsaw fallback
//! walks (jigsaw.rs:1714, :3516) plus sheep's `r -=`
//! (mob_passive.rs:1981) if step 8 is skipped, and
//! `grep -rn 'acc +=' src/*.rs` should show nothing. Weighted pressure plates, gossip
//! reputation weights, bundle weight and perf weighted
//! averages are different systems and are deliberately not
//! touched here.

/// The vendored weighted list itself (see module docs).
pub(crate) use horizon_world::worldgen::weighted::WeightedList;
// Only the test-only optional-list helpers below name this
// type; gating the import keeps the production build free of
// an unused-import warning without an `allow`.
#[cfg(all(test, feature = "g6-tests"))]
pub(crate) use horizon_world::worldgen::weighted::
    OptionalWeightedList;
/// Construction error of the vendored lists (negative weight,
/// zero total, >8192 entries, total over `i32::MAX`).
pub(crate) use horizon_world::worldgen::DecodeError;
/// Horizon's random trait, re-exported so callers can name
/// what [`sample_index`] takes without a second import path.
pub(crate) use horizon_core::random::{InvalidBound, RandomSource};
// Only the tests below construct a real Horizon stream;
// production callers keep their own RNG (see module docs).
#[cfg(all(test, feature = "g6-tests"))]
pub(crate) use horizon_core::random::LegacyRandom;

/// Vendored entry cap (`WeightedList::new` rejects more).
pub const MAX_ENTRIES: usize = 8192;

// Wide-total choice IS callable from `src/` via the
// vendored `weighted::pick_wide` / `pick_wide_roll`
// (see `pick_index_wide_with` below, live in jigsaw);
// only the RNG-owning `weighted::draw` stays
// `pub(crate)`, so callers keep their own draw.

/// Whether the vendored `[{data, weight}]` JSON decoder
/// (`WeightedList::decode`, `pub(crate)`, weighted.rs:51) is
/// callable from `src/`. It is not; this lane takes
/// already-decoded weights.
#[cfg(all(test, feature = "g6-tests"))]
pub const JSON_DECODE_AVAILABLE: bool = false;

/// Checked total of `weights` under the vendored invariants:
/// `Some(total)` only for at most [`MAX_ENTRIES`] entries, no
/// negative weight, and `1 <= total <= i32::MAX`. This is the
/// bound a caller draws against (`draw` in `0..total`) before
/// calling [`pick_index`]; it computes no choice itself.
fn total_weight(weights: &[i32]) -> Option<i32> {
    total_weight_with(weights.len(), |i| weights[i])
}

/// [`total_weight`] over a weight closure, for struct tables
/// (`|i| table[i].weight`) that are not `(T, i32)` slices.
fn total_weight_with(
    len: usize,
    mut weight: impl FnMut(usize) -> i32,
) -> Option<i32> {
    if len > MAX_ENTRIES {
        return None;
    }
    let mut total = 0_i32;
    for i in 0..len {
        let w = weight(i);
        if w < 0 {
            return None;
        }
        total = total.checked_add(w)?;
    }
    if total == 0 {
        None
    } else {
        Some(total)
    }
}

/// Vendored index list for `weights`: sampling it yields the
/// chosen entry's index. Build once and reuse where the table
/// is static; the `pick_index*` helpers build per call.
#[cfg(all(test, feature = "g6-tests"))]
pub fn index_list(
    weights: &[i32],
) -> Result<WeightedList<usize>, DecodeError> {
    index_list_with(weights.len(), |i| weights[i])
}

/// [`index_list`] over a weight closure.
fn index_list_with(
    len: usize,
    mut weight: impl FnMut(usize) -> i32,
) -> Result<WeightedList<usize>, DecodeError> {
    // Reject over-cap before collecting/calling `weight`:
    // same error the vendored build returns, no huge alloc.
    if len > MAX_ENTRIES {
        return Err(DecodeError::Field("weighted list size"));
    }
    WeightedList::new((0..len).map(|i| (i, weight(i))).collect())
}

/// Optional counterpart: zero total is allowed and samples to
/// `None` consuming no draw (vendored semantics).
#[cfg(all(test, feature = "g6-tests"))]
pub fn optional_index_list(
    weights: &[i32],
) -> Result<OptionalWeightedList<usize>, DecodeError> {
    OptionalWeightedList::new(
        weights.iter().copied().enumerate().collect(),
    )
}

/// Sample an index list on a real Horizon stream: exactly one
/// vendored bounded draw, singleton included. `None` only if
/// the stream itself rejects the (positive) bound.
fn sample_index(
    list: &WeightedList<usize>,
    random: &mut impl RandomSource,
) -> Option<usize> {
    list.sample(random).ok().copied()
}

/// Sample an optional index list; `None` (and no draw consumed)
/// when the total weight is zero.
#[cfg(all(test, feature = "g6-tests"))]
pub fn sample_optional_index(
    list: &OptionalWeightedList<usize>,
    random: &mut impl RandomSource,
) -> Option<usize> {
    list.sample(random).ok().flatten().copied()
}

/// Pick an index for an already-drawn bounded integer
/// `draw in 0..total`, delegating the choice to the vendored
/// `sample`. `None` for invalid weights (see [`total_weight`])
/// or an out-of-range draw. The caller keeps its own RNG
/// stream and draw count; this consumes no randomness itself.
pub fn pick_index(weights: &[i32], draw: i32) -> Option<usize> {
    pick_index_with(weights.len(), |i| weights[i], draw)
}

/// [`pick_index`] over a weight closure.
pub fn pick_index_with(
    len: usize,
    weight: impl FnMut(usize) -> i32,
    draw: i32,
) -> Option<usize> {
    let list = index_list_with(len, weight).ok()?;
    sample_index(&list, &mut FixedDraw(draw))
}

/// [`pick_index`] for `u32` weight tables (loot entries, piglin
/// barter): a weight or draw above `i32::MAX` is `None`, never
/// a wrapping cast.
#[cfg(all(test, feature = "g6-tests"))]
pub fn pick_index_u32(weights: &[u32], draw: u32) -> Option<usize> {
    pick_index_with_u32(weights.len(), |i| weights[i], draw)
}

/// [`pick_index_u32`] over a weight closure.
pub fn pick_index_with_u32(
    len: usize,
    mut weight: impl FnMut(usize) -> u32,
    draw: u32,
) -> Option<usize> {
    if len > MAX_ENTRIES {
        return None;
    }
    let weights: Vec<i32> = (0..len)
        .map(|i| i32::try_from(weight(i)).ok())
        .collect::<Option<Vec<_>>>()?;
    pick_index(&weights, i32::try_from(draw).ok()?)
}

/// Pick an index from a caller-supplied uniform roll in
/// `[0, 1)`, matching the existing Bedrock call sites:
/// `draw = (roll.clamp(0.0, 0.999_999) * total) as i32`, then
/// the vendored choice. A non-finite roll reads as `0.5`,
/// the `gameplay::bedrock_select_enchants` convention.
fn pick_index_roll(weights: &[i32], roll: f64) -> Option<usize> {
    let total = total_weight(weights)?;
    pick_index(weights, roll_draw(roll, total))
}

/// [`pick_index_roll`] over a weight closure. The closure is
/// called once per index (weights are collected first), so it
/// need not be pure, but it must describe one fixed table.
pub fn pick_index_roll_with(
    len: usize,
    mut weight: impl FnMut(usize) -> i32,
    roll: f64,
) -> Option<usize> {
    if len > MAX_ENTRIES {
        return None;
    }
    let weights: Vec<i32> = (0..len).map(|i| weight(i)).collect();
    pick_index_roll(&weights, roll)
}

/// [`pick_index_roll_with`] for `u32` weight tables (piglin
/// barter): a weight above `i32::MAX` is `None`, never a
/// wrapping cast.
pub fn pick_index_roll_with_u32(
    len: usize,
    mut weight: impl FnMut(usize) -> u32,
    roll: f64,
) -> Option<usize> {
    if len > MAX_ENTRIES {
        return None;
    }
    let weights: Vec<i32> = (0..len)
        .map(|i| i32::try_from(weight(i)).ok())
        .collect::<Option<Vec<_>>>()?;
    pick_index_roll(&weights, roll)
}

/// `f32` counterpart of [`pick_index_roll`], for the jigsaw
/// processor roll. Same clamp and non-finite convention.
/// The draw is computed in `f64` (the `f32` roll converts
/// exactly), matching the jigsaw caller's `f64` fallback
/// walk: in `f32` arithmetic a total above 2^24 rounds, so
/// e.g. weights `[16_777_217, 16_777_217]` at roll 0.5
/// drew 16_777_216 (first entry) where the exact draw
/// 16_777_217 is the boundary selecting the second.
fn pick_index_roll32(weights: &[i32], roll: f32) -> Option<usize> {
    pick_index_roll(weights, f64::from(roll))
}

/// [`pick_index_roll32`] over a weight closure.
pub fn pick_index_roll32_with(
    len: usize,
    mut weight: impl FnMut(usize) -> i32,
    roll: f32,
) -> Option<usize> {
    if len > MAX_ENTRIES {
        return None;
    }
    let weights: Vec<i32> = (0..len).map(|i| weight(i)).collect();
    pick_index_roll32(&weights, roll)
}

/// Wide counterpart of [`pick_index_with`] for tables the
/// vendored vanilla list rejects (>8192 entries or total
/// above `i32::MAX`): delegates to vendored Horizon
/// `weighted::pick_wide`, same boundary semantics. The caller
/// keeps its RNG stream and hands over the bounded `i64` draw.
pub fn pick_index_wide_with(
    len: usize,
    weight: impl FnMut(usize) -> i32,
    draw: i64,
) -> Option<usize> {
    horizon_world::worldgen::weighted::pick_wide(len, weight, draw)
}

/// Wide counterpart of [`pick_index_roll32_with`] (jigsaw
/// processor roll over oversized tables): delegates to
/// vendored Horizon `weighted::pick_wide_roll`.
pub fn pick_index_roll32_wide_with(
    len: usize,
    weight: impl FnMut(usize) -> i32,
    roll: f32,
) -> Option<usize> {
    horizon_world::worldgen::weighted::pick_wide_roll(
        len, weight, f64::from(roll))
}

/// Pick from `(value, weight)` entries for an already-drawn
/// bounded integer, returning the value by reference. The
/// vendored list is built over references, so nothing is
/// cloned; for a static table sampled repeatedly, build a
/// [`WeightedList`] once and call its `sample` directly.
#[cfg(all(test, feature = "g6-tests"))]
pub fn pick_ref<'a, T>(
    entries: &'a [(T, i32)],
    draw: i32,
) -> Option<&'a T> {
    if entries.len() > MAX_ENTRIES {
        return None;
    }
    let list = WeightedList::new(
        entries.iter().map(|(value, w)| (value, *w)).collect(),
    )
    .ok()?;
    list.sample(&mut FixedDraw(draw)).ok().copied()
}

fn roll_draw(roll: f64, total: i32) -> i32 {
    let roll = if roll.is_finite() { roll } else { 0.5 };
    let draw = (roll.clamp(0.0, 0.999_999) * f64::from(total)) as i32;
    draw.min(total - 1)
}

/// Private adapter feeding one caller-drawn bounded integer to
/// the vendored `sample`, which asks its `RandomSource` for
/// exactly `next_int_bound(total)`. Every other method is
/// unreachable from `sample`; they return the fixed draw (or
/// zero) rather than panicking, so a future vendored change
/// degrades to a wrong-but-defined pick, never a crash in the
/// tick path. An out-of-range draw is `InvalidBound`, which
/// the `pick_index*` helpers surface as `None`.
#[derive(Clone, Copy, Debug)]
struct FixedDraw(i32);

#[derive(Clone, Copy, Debug)]
struct FixedPositional(i32);

impl horizon_core::random::PositionalRandom for FixedPositional {
    type Source = FixedDraw;
    fn at(
        &self,
        _position: horizon_core::position::BlockPos,
    ) -> FixedDraw {
        FixedDraw(self.0)
    }
    fn from_seed(&self, _seed: i64) -> FixedDraw {
        FixedDraw(self.0)
    }
    fn from_hash_of(&self, _name: &str) -> FixedDraw {
        FixedDraw(self.0)
    }
    fn from_hash_of_utf16(&self, _name: &[u16]) -> FixedDraw {
        FixedDraw(self.0)
    }
}

impl RandomSource for FixedDraw {
    type Positional = FixedPositional;
    fn set_seed(&mut self, seed: i64) {
        self.0 = seed as i32;
    }
    fn next_int(&mut self) -> i32 {
        self.0
    }
    fn next_int_bound(
        &mut self,
        bound: i32,
    ) -> Result<i32, InvalidBound> {
        if bound <= 0 || self.0 < 0 || self.0 >= bound {
            Err(InvalidBound)
        } else {
            Ok(self.0)
        }
    }
    fn next_long(&mut self) -> i64 {
        i64::from(self.0)
    }
    fn next_boolean(&mut self) -> bool {
        self.0 & 1 == 1
    }
    fn next_float(&mut self) -> f32 {
        0.0
    }
    fn next_double(&mut self) -> f64 {
        0.0
    }
    fn next_gaussian(&mut self) -> f64 {
        0.0
    }
    fn fork_positional(&mut self) -> FixedPositional {
        FixedPositional(self.0)
    }
    fn fork(&mut self) -> Self {
        *self
    }
}

#[cfg(all(test, feature = "g6-tests"))]
mod tests {
    use super::*;

    // Gated `g6-tests` (slot mode test-g6). They pin the
    // wrapper contract: vendored choice, caller-owned
    // draw, and the exact shapes the jigsaw caller uses.

    #[test]
    fn boundaries_and_zero_weights() {
        // Zero-weight entries are retained but never picked.
        let weights = [2, 0, 3];
        assert_eq!(total_weight(&weights), Some(5));
        assert_eq!(pick_index(&weights, 0), Some(0));
        assert_eq!(pick_index(&weights, 1), Some(0));
        assert_eq!(pick_index(&weights, 2), Some(2));
        assert_eq!(pick_index(&weights, 4), Some(2));
        assert_eq!(pick_index(&weights, 5), None);
        assert_eq!(pick_index(&weights, -1), None);
    }

    #[test]
    fn invalid_tables_are_none_not_panics() {
        assert_eq!(pick_index(&[], 0), None);
        assert_eq!(pick_index(&[0, 0], 0), None);
        assert_eq!(pick_index(&[1, -1], 0), None);
        assert_eq!(pick_index(&[i32::MAX, 1], 0), None);
        assert_eq!(pick_index(&vec![1; MAX_ENTRIES + 1], 0), None);
        assert!(index_list(&[0]).is_err());
        assert!(optional_index_list(&[0]).is_ok());
    }

    #[test]
    fn roll_mapping_matches_existing_call_sites() {
        let weights = [1, 3];
        assert_eq!(pick_index_roll(&weights, 0.0), Some(0));
        assert_eq!(pick_index_roll(&weights, 0.24), Some(0));
        assert_eq!(pick_index_roll(&weights, 0.25), Some(1));
        assert_eq!(pick_index_roll(&weights, 0.999), Some(1));
        assert_eq!(pick_index_roll(&weights, f64::NAN), Some(1));
        assert_eq!(pick_index_roll32(&weights, 0.25), Some(1));
        assert_eq!(
            pick_index_roll_with(2, |i| weights[i], 0.25),
            Some(1)
        );
    }

    #[test]
    fn u32_tables_never_wrap() {
        assert_eq!(pick_index_u32(&[2, 3], 4), Some(1));
        assert_eq!(pick_index_u32(&[u32::MAX], 0), None);
        assert_eq!(
            pick_index_with_u32(2, |i| [2_u32, 3][i], 1),
            Some(0)
        );
    }

    #[test]
    fn sample_and_pick_agree_on_the_same_draw() {
        let weights = [5, 1, 4, 0, 2];
        let list = index_list(&weights).unwrap();
        for seed in -20..20 {
            let mut sampled = LegacyRandom::new(seed);
            let mut drawn = LegacyRandom::new(seed);
            let draw = drawn.next_int_bound(12).unwrap();
            assert_eq!(
                sample_index(&list, &mut sampled),
                pick_index(&weights, draw)
            );
            // Identical stream position afterwards: one bounded
            // draw consumed, no more.
            assert_eq!(sampled.next_long(), drawn.next_long());
        }
    }

    #[test]
    fn singleton_consumes_a_draw_optional_zero_does_not() {
        let single = index_list(&[1]).unwrap();
        let mut rng = LegacyRandom::new(42);
        let mut untouched = rng.clone();
        assert_eq!(sample_index(&single, &mut rng), Some(0));
        assert_ne!(rng.next_long(), untouched.next_long());

        let empty = optional_index_list(&[0, 0]).unwrap();
        let mut rng = LegacyRandom::new(42);
        let mut untouched = rng.clone();
        assert_eq!(sample_optional_index(&empty, &mut rng), None);
        assert_eq!(rng.next_long(), untouched.next_long());
    }

    #[test]
    fn pick_ref_returns_the_entry() {
        let entries = [("a", 1), ("b", 0), ("c", 2)];
        assert_eq!(pick_ref(&entries, 0), Some(&"a"));
        assert_eq!(pick_ref(&entries, 2), Some(&"c"));
        assert_eq!(pick_ref(&entries, 3), None);
    }

    #[test]
    fn jigsaw_caller_shapes() {
        // weighted_position / weighted_pick / pool alias:
        // clamped non-negative weights, boundary draw selects
        // the next entry, zero weights never win (mirrors the
        // jigsaw.rs caller test on the same table).
        let w = [2_i32, 0, 3];
        for (draw, want) in [(0, 0), (1, 0), (2, 2), (4, 2)] {
            assert_eq!(
                pick_index_with(3, |i| w[i].clamp(0, 150), draw),
                Some(want)
            );
        }
        // ApplyRandom: roll 0 picks the first positive list
        // even when entry 0 has weight 0; a roll exactly on a
        // boundary picks the next list, as the old subtract
        // walk did (`pick < 0.0` after subtracting).
        let lists = [0_i32, 1, 3];
        assert_eq!(
            pick_index_roll32_with(3, |i| lists[i].max(0), 0.0),
            Some(1)
        );
        assert_eq!(
            pick_index_roll32_with(3, |i| lists[i].max(0), 0.25),
            Some(2)
        );
        assert_eq!(
            pick_index_roll32_with(3, |i| lists[i].max(0), 0.999),
            Some(2)
        );
        // The caller guards `roll in [0, 1)` itself; here a
        // roll at/above 1 clamps to the last entry instead of
        // keeping `current`. Pin the difference.
        assert_eq!(pick_index_roll32(&lists, 1.0), Some(2));
        // Latent ApplyRandom edge (module docs): at most 8192
        // entries but total over i32::MAX is None, not a pick.
        assert_eq!(pick_index_roll32(&[i32::MAX, 1], 0.0), None);
        // Pass 7: totals above 2^24 must not round in f32.
        // Exact draw at roll 0.5 is the 16_777_217 boundary
        // (second entry); f32 arithmetic drew 16_777_216.
        let big = [16_777_217_i32, 16_777_217];
        assert_eq!(pick_index_roll32(&big, 0.5), Some(1));
        assert_eq!(
            pick_index_roll32(&big, 0.5),
            pick_index_roll(&big, 0.5)
        );
        assert_eq!(pick_index_roll32(&big, f32::NAN), Some(1));
    }

    #[test]
    fn entry_cap_boundary_is_exact() {
        // Exactly MAX_ENTRIES entries is accepted (the jigsaw
        // fallback triggers only above it); one more is not.
        assert_eq!(
            pick_index(&vec![1; MAX_ENTRIES], 0),
            Some(0)
        );
        assert_eq!(
            pick_index(&vec![1; MAX_ENTRIES], MAX_ENTRIES as i32 - 1),
            Some(MAX_ENTRIES - 1)
        );
        assert_eq!(pick_index(&vec![1; MAX_ENTRIES + 1], 0), None);
    }

    #[test]
    fn u32_roll_never_wraps() {
        // Piglin-barter shape: u32 weights, f64 roll.
        let w = [5_u32, 8, 8];
        assert_eq!(
            pick_index_roll_with_u32(3, |i| w[i], 0.0),
            Some(0)
        );
        assert_eq!(
            pick_index_roll_with_u32(3, |i| w[i], 0.999),
            Some(2)
        );
        assert_eq!(
            pick_index_roll_with_u32(1, |_| u32::MAX, 0.0),
            None
        );
    }

    // --- Remaining-walk contract (pass 4, re-pinned pass 6) -
    // Test-only oracles reproducing the CURRENT walks in the
    // owning files, so the integrator can delete each walk
    // knowing the replacement agrees draw-for-draw. These
    // oracles are not production code and must not be copied
    // out of the test module.

    /// entities natural-spawn / piglin / sheep shape:
    /// `if roll < w { pick } roll -= w`, first-entry default.
    fn oracle_subtract_lt(weights: &[i32], draw: i32) -> usize {
        let mut roll = draw;
        for (i, w) in weights.iter().enumerate() {
            if roll < *w {
                return i;
            }
            roll -= w;
        }
        0
    }

    /// mob_passive cat / gameplay enchant shape: subtract
    /// then `< 0`, last-entry default. (Pass 6: cat was
    /// previously mislabelled as the test-then-subtract
    /// shape; the two agree on non-negative weights, but
    /// pin the walk that actually exists.)
    fn oracle_subtract_lt0(weights: &[i32], draw: i32) -> usize {
        let mut roll = draw;
        for (i, w) in weights.iter().enumerate() {
            roll -= w;
            if roll < 0 {
                return i;
            }
        }
        weights.len() - 1
    }

    /// structures loot shape: 1-based pick, subtract then
    /// `<= 0`, last-entry default.
    fn oracle_one_based(weights: &[i32], draw: i32) -> usize {
        let mut pick = draw + 1;
        for (i, w) in weights.iter().enumerate() {
            pick -= w;
            if pick <= 0 {
                return i;
            }
        }
        weights.len() - 1
    }

    #[test]
    fn remaining_draw_walks_match_for_every_draw() {
        // Spawn (2), cat (5, weights pre-clamped with max(0)),
        // loot (3) and roll_weighted (4) shapes, zero weights
        // included: identical index for every legal draw.
        for weights in [
            &[1_i32][..],
            &[2, 0, 3][..],
            &[0, 1, 3][..],
            &[5, 5, 5, 3][..],
            &[10, 5, 2, 1, 0, 7][..],
        ] {
            let total: i32 = weights.iter().sum();
            for draw in 0..total {
                assert_eq!(
                    pick_index(weights, draw),
                    Some(oracle_subtract_lt(weights, draw)),
                    "subtract-lt {weights:?} draw {draw}"
                );
                assert_eq!(
                    pick_index(weights, draw),
                    Some(oracle_one_based(weights, draw)),
                    "one-based {weights:?} draw {draw}"
                );
            }
        }
        // Cat shape specifically: subtract-then-`< 0` over
        // max(0)-clamped weights, closure must carry max(0).
        // Real CAT_GIFTS is seven 1s (uniform today); the
        // negative entry pins the clamp, not the table.
        let gifts = [1_i32, -2, 1];
        for draw in 0..2 {
            assert_eq!(
                pick_index_with(3, |i| gifts[i].max(0), draw),
                Some(oracle_subtract_lt0(&[1, 0, 1], draw))
            );
        }
        for draw in 0..7 {
            assert_eq!(
                pick_index(&[1; 7], draw),
                Some(oracle_subtract_lt0(&[1; 7], draw))
            );
        }
        // Enchant shape is the same oracle; zero-weight
        // candidates (none in ENCHANT_TABLE_DATA today)
        // are never picked, even first.
        for draw in 0..4 {
            assert_eq!(
                pick_index(&[0, 2, 0, 2], draw),
                Some(oracle_subtract_lt0(&[0, 2, 0, 2], draw))
            );
        }
    }

    #[test]
    fn remaining_negative_weights_diverge_by_design() {
        // Today's spawn/roll_weighted walks let a negative
        // weight inflate the roll and pick a later entry;
        // the vendored list rejects the table. Integrator
        // keeps weights non-negative (or clamps, as cat does).
        let weights = [1_i32, -5, 1];
        assert_eq!(oracle_subtract_lt(&weights, 0), 0);
        assert_eq!(pick_index(&weights, 0), None);
        assert_eq!(total_weight(&weights), None);
    }

    #[test]
    fn remaining_piglin_roll_matches_except_nan() {
        // Real PIGLIN_BARTER_TABLE weights, total 459.
        let w = [
            5_u32, 8, 8, 8, 10, 10, 10, 20, 20, 40, 40, 40, 40,
            40, 40, 40, 40, 40,
        ];
        assert_eq!(w.iter().sum::<u32>(), 459);
        let oracle = |roll: f64| {
            let mut pick =
                (roll.clamp(0.0, 0.999_999) * 459.0) as u32;
            for (i, weight) in w.iter().enumerate() {
                if pick < *weight {
                    return i;
                }
                pick -= weight;
            }
            usize::MAX // gravel fallback, unreachable here
        };
        for milli in -100..=1100 {
            let roll = f64::from(milli) / 1000.0;
            assert_eq!(
                pick_index_roll_with_u32(18, |i| w[i], roll),
                Some(oracle(roll)),
                "piglin roll {roll}"
            );
        }
        // Divergence pinned: NaN casts to pick 0 today (first
        // entry); pick_index_roll* reads NaN as 0.5.
        assert_eq!(oracle(f64::NAN), 0);
        assert_ne!(
            pick_index_roll_with_u32(18, |i| w[i], f64::NAN),
            Some(0)
        );
    }

    #[test]
    fn remaining_enchant_roll_matches_for_every_roll() {
        // gameplay bedrock_select_enchants: caller already
        // clamps to [0, 0.999_999] / non-finite as 0.5, then
        // pick = (roll * total) as i32, subtract, `< 0`.
        let w = [10_i32, 5, 2, 1];
        let oracle = |roll: f64| {
            let roll = if roll.is_finite() {
                roll.clamp(0.0, 0.999_999)
            } else {
                0.5
            };
            let mut pick = (roll * 18.0) as i32;
            for (i, weight) in w.iter().enumerate() {
                pick -= weight;
                if pick < 0 {
                    return i;
                }
            }
            w.len() - 1
        };
        for milli in -100..=1100 {
            let roll = f64::from(milli) / 1000.0;
            assert_eq!(
                pick_index_roll_with(4, |i| w[i], roll),
                Some(oracle(roll)),
                "enchant roll {roll}"
            );
        }
        assert_eq!(
            pick_index_roll_with(4, |i| w[i], f64::NAN),
            Some(oracle(f64::NAN))
        );
    }

    #[test]
    fn remaining_fishing_item_roll_matches_except_nan() {
        // items fishing_loot pick(): integral f64 weights,
        // cumulative fraction, item_roll unclamped. All
        // three real tables as of pass 9 (treasure/junk
        // changed since pass 6: book weighted 6, junk
        // gained the damaged rod 2, sums 31 / 100).
        let tables: [&[f64]; 3] = [
            &[60.0, 25.0, 2.0, 13.0],
            &[5.0, 6.0, 5.0, 5.0, 5.0, 5.0],
            &[17.0, 10.0, 10.0, 10.0, 10.0, 5.0, 5.0, 10.0,
              10.0, 1.0, 10.0, 2.0],
        ];
        for table in tables {
            let oracle = |item_roll: f64| {
                let total: f64 = table.iter().sum();
                let mut acc = 0.0;
                for (i, weight) in table.iter().enumerate() {
                    acc += weight / total;
                    if item_roll < acc {
                        return i;
                    }
                }
                table.len() - 1
            };
            for milli in -100..=1100 {
                let roll = f64::from(milli) / 1000.0;
                // Sole milli-grid divergence (pass 9):
                // junk roll exactly 0.57. The f64
                // cumulative fractions through index 4
                // land at/below the 0.57 literal, so
                // today's walk continues to index 5
                // (stick); the integer draw
                // (0.57 * 100) as i32 is 56, inside
                // index 4 (rotten_flesh). Pinned, not
                // hidden: wiring fishing shifts this
                // one exact roll one entry earlier.
                if table.len() == 12 && milli == 570 {
                    assert_eq!(oracle(roll), 5);
                    assert_eq!(
                        pick_index_roll_with(
                            table.len(),
                            |i| table[i] as i32,
                            roll
                        ),
                        Some(4)
                    );
                    continue;
                }
                assert_eq!(
                    pick_index_roll_with(
                        table.len(),
                        |i| table[i] as i32,
                        roll
                    ),
                    Some(oracle(roll)),
                    "fishing {table:?} roll {roll}"
                );
            }
            // Divergence pinned: NaN falls through to the
            // last entry today; pick_index_roll* reads 0.5
            // (mid-table on all three, never the last).
            assert_eq!(oracle(f64::NAN), table.len() - 1);
            assert_ne!(
                pick_index_roll_with(
                    table.len(),
                    |i| table[i] as i32,
                    f64::NAN
                ),
                Some(table.len() - 1)
            );
        }
    }
    #[test]
    fn remaining_fixed100_tables_match_for_every_draw() {
        // Sheep (list + 82 remainder = common/pink second
        // draw), rabbit, llama: identical for all 100 draws.
        let sheep = [5_i32, 5, 5, 3, 82];
        let rabbit = [50_i32, 10, 20, 10, 9, 1];
        let llama = [54_i32, 26, 14, 5, 1];
        for draw in 0..100 {
            for table in [&sheep[..], &rabbit[..], &llama[..]] {
                assert_eq!(
                    pick_index(table, draw),
                    Some(oracle_subtract_lt(table, draw)),
                    "fixed100 {table:?} draw {draw}"
                );
            }
        }
        // Remainder entry is exactly the fall-through region.
        assert_eq!(pick_index(&sheep, 17), Some(3));
        assert_eq!(pick_index(&sheep, 18), Some(4));
        assert_eq!(pick_index(&sheep, 99), Some(4));
    }

    #[test]
    fn remaining_hero_gift_walk_matches_for_every_roll() {
        // villager roll_hero_gift (contract item 9):
        // pick = loot_roll % total.max(1), test-then-
        // subtract over u32 weights, fall-through None.
        // Shapes: single entry, zero weight, the fletcher
        // 26-weight entry among 1s (pass-9 read).
        for weights in [
            &[1_u32][..],
            &[1, 0, 1][..],
            &[26, 1, 1, 1][..],
            &[1; 16][..],
        ] {
            let total: u32 = weights.iter().sum();
            for loot_roll in 0..(total * 3 + 2) {
                let mut pick = loot_roll % total.max(1);
                let mut want = None;
                for (i, w) in weights.iter().enumerate() {
                    if pick < *w {
                        want = Some(i);
                        break;
                    }
                    pick -= w;
                }
                assert_eq!(
                    pick_index_with_u32(
                        weights.len(),
                        |i| weights[i],
                        loot_roll % total.max(1)
                    ),
                    want,
                    "hero gift {weights:?} roll {loot_roll}"
                );
            }
        }
        // Empty entries: today total 0, pick 0, loop never
        // runs, None; the replacement agrees.
        assert_eq!(
            pick_index_with_u32(0, |_| 1_u32, 0),
            None
        );
    }

    #[test]
    fn optional_positive_and_closure_total() {
        // Pass 10: optional list with positive total samples
        // like the plain list (zero entries never win), and
        // the closure total matches the slice total.
        let list = optional_index_list(&[0, 2, 3]).unwrap();
        assert_eq!(list.entries(), &[(0, 0), (1, 2), (2, 3)]);
        for seed in -10..10 {
            let mut a = LegacyRandom::new(seed);
            let mut b = LegacyRandom::new(seed);
            assert_eq!(
                sample_optional_index(&list, &mut a),
                sample_index(&index_list(&[0, 2, 3]).unwrap(), &mut b)
            );
            assert_eq!(a.next_long(), b.next_long());
        }
        assert_eq!(total_weight_with(3, |i| [0, 2, 3][i]), Some(5));
        assert_eq!(total_weight_with(0, |_| 1), None);
        assert_eq!(pick_ref(&[("a", -1)], 0), None);
    }

    #[test]
    fn over_cap_closure_never_called() {
        // Pass 11: over-cap len rejects before collecting,
        // so the closure (which may index a real table)
        // is never called with an out-of-range index.
        let boom = |_: usize| -> i32 { panic!("called") };
        assert!(index_list_with(MAX_ENTRIES + 1, boom).is_err());
        assert_eq!(
            pick_index_roll_with(MAX_ENTRIES + 1, boom, 0.5),
            None
        );
        assert_eq!(
            pick_index_roll32_with(MAX_ENTRIES + 1, boom, 0.5),
            None
        );
        let boom32 = |_: usize| -> u32 { panic!("called") };
        assert_eq!(
            pick_index_with_u32(MAX_ENTRIES + 1, boom32, 0),
            None
        );
        assert_eq!(
            pick_index_roll_with_u32(MAX_ENTRIES + 1, boom32, 0.5),
            None
        );
        // Structures loot shapes now live (items 3+4):
        // 1-based draw handed over 0-based, zero-weight
        // first entry never picked, last-entry fallback
        // is the caller's for None (overflow total).
        assert_eq!(
            pick_index_with_u32(3, |i| [0_u32, 2, 3][i], 0),
            Some(1)
        );
        assert_eq!(
            pick_index_with(3, |i| [30_i32, 30, 20][i], 79),
            Some(2)
        );
        assert_eq!(pick_index_with(0, |_| 1, 0), None);
    }

    #[test]
    fn wide_choice_covers_oversized_tables() {
        // Live jigsaw surface (`weighted_position` /
        // `apply_random_index`): totals over i32::MAX and
        // entry counts over MAX_ENTRIES pick through the
        // vendored wide choice, same boundary semantics
        // as the narrow list (boundary draw selects the
        // next entry, zero weights never win).
        let big = [i32::MAX, 1, 0, 2];
        assert_eq!(pick_index(&big, 0), None); // narrow rejects
        assert_eq!(
            pick_index_wide_with(4, |i| big[i], 0), Some(0));
        assert_eq!(
            pick_index_wide_with(
                4, |i| big[i], i64::from(i32::MAX) - 1),
            Some(0));
        assert_eq!(
            pick_index_wide_with(
                4, |i| big[i], i64::from(i32::MAX)),
            Some(1));
        assert_eq!(
            pick_index_wide_with(
                4, |i| big[i], i64::from(i32::MAX) + 1),
            Some(3));
        assert_eq!(
            pick_index_wide_with(
                4, |i| big[i], i64::from(i32::MAX) + 3),
            None);
        assert_eq!(
            pick_index_wide_with(4, |i| big[i], -1), None);
        // Negative weight rejects only once reached:
        // draw 0 already selected entry 0.
        assert_eq!(
            pick_index_wide_with(2, |i| [1, -1][i], 0),
            Some(0));
        assert_eq!(
            pick_index_wide_with(2, |i| [1, -1][i], 1), None);
        assert_eq!(pick_index_wide_with(0, |_| 1, 0), None);
        // Over-cap entry count: last entry reachable.
        assert_eq!(
            pick_index_wide_with(
                MAX_ENTRIES + 1, |_| 1,
                MAX_ENTRIES as i64),
            Some(MAX_ENTRIES));
        // Wide roll: exact ratios past 2^24, roll 1
        // clamps (0.999_999) inside the last positive
        // entry on a small table, and a
        // non-finite roll selects NOTHING here (unlike
        // the narrow roll helpers' 0.5 convention) --
        // jigsaw guards `roll in [0, 1)` itself.
        let huge = [16_777_217_i32, 16_777_217];
        assert_eq!(
            pick_index_roll32_wide_with(2, |i| huge[i], 0.5),
            Some(1));
        assert_eq!(
            pick_index_roll32_wide_with(
                3, |i| [0, 1, 3][i], 1.0),
            Some(2));
        assert_eq!(
            pick_index_roll32_wide_with(
                4, |i| big[i], f32::NAN),
            None);
        assert_eq!(
            pick_index_roll32_wide_with(2, |i| [0, 0][i], 0.0),
            None);
        // JSON decode alone stays blocked, named not faked.
        assert!(!JSON_DECODE_AVAILABLE);
    }
}
