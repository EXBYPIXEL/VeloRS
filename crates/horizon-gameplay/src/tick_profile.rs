//! Bedrock wiring: starting the shared `horizon-report`/
//! `horizon-trace` recording in dedicated.rs turns the global
//! report bridge ([`set_global_report_sampling`]) on
//! unconditionally (`--no-samples` drops only its process-counter
//! reads, never mob costs); the production mob loop
//! (`tick_mobs_impl` in `src/entities.rs`, called per dimension
//! from `src/server.rs`, sequential for small groups and rayon
//! `par_iter` helpers for larger ones) brackets each tick step with
//! [`begin_mob_loop`]/[`end_mob_loop`], timing every mob through
//! [`start_mob_id`]/[`end_mob_id`] (keyed by the production mob's
//! `kind: String` registry id and `dimension: i32`) on sampled ticks
//! (one in [`SAMPLE_EVERY`]) and flushing helper sums into the global
//! sink; `finalize` in dedicated.rs drains [`take_global_report`]
//! into the report summary/file. The loop also carries the mod/session
//! bits set on the loop thread into its helpers (their sums stay
//! thread-local for `take_mod`/`take_session`) and, while a CPU
//! sampler session runs, keeps the caller on the timed path every
//! tick so [`start_mob_id`] sets the sampler's entity context even
//! when no report samples. While spans are wanted ([`want_spans`],
//! driven by dedicated.rs for a recording) the loop and its helpers
//! enter the sampler's mob-loop span, so the switch has a real
//! consumer: [`begin_mob_loop`] then carries a span-only bit in
//! `who` even on an unsampled step with no sampler session, since
//! the production caller takes its `who == 0` fast path otherwise
//! and its rayon helpers would never call [`begin_helper`] to enter
//! the span (the sequential path already runs under the loop's). No Bedrock caller drives the mod/session sets or the
//! thread-local Horizon API yet: those surfaces (`set_sampling`,
//! `set_mod_sampling`, `set_session_sampling`, `take`, `take_mod`,
//! `take_session`, the `Arc<MobType>` `start_mob`/`end_mob` pair,
//! `SPANS_SPIKES`/`SPANS_MOD`/`SPANS_SESSION`, `wanted`) are
//! `#[cfg(test)]`, and the dedicated-only report bridge
//! (`SAMPLE_EVERY`, `SPANS_REPORT`, `want_spans`,
//! `set_global_report_sampling`, `take_global_report`, `MobCost`
//! and its fields, `sample_cost_nanos`) is `pub(crate)`; only the
//! mob-loop/helper path `src/entities.rs` drives stays public
//! (`MobLoop`/`who`, `begin_mob_loop`/`end_mob_loop`, `Sums`,
//! `begin_helper`/`end_helper`, `merge`, and the `MobIdTick`
//! returned by `start_mob_id`/`end_mob_id` — every one has that
//! caller, so none is demotable). Wiring a real
//! mod/session caller must re-promote its set deliberately.
//! What each kind of mob costs the server tick, for the recording
//! finalize in dedicated.rs: while a report records, one tick in
//! [`SAMPLE_EVERY`] times every mob's own tick and adds it up by
//! level and mob type.
//! Off, a mob costs one thread-local read; sampled, two clock reads and a map update.
//! A mob's riders tick inside its own tick, so they count for it. The server tick's
//! spans stay enabled while the report or slow-tick ring needs them ([`want_spans`]).
//! A server mod samples apart from the report (`mob_cost_sampling`), into sums of its own, so both
//! can run; a timed profiler session (`profiler_start`) has a third set. Turning the mod's or the
//! session's sampling off drops its sums for good: a mob tick still in flight then, helper
//! sums not yet merged, and sums already merged on another thread than the one turning it
//! off (the controlling thread is not the mob loop's, in Bedrock) belong to the dropped set
//! and do not resurrect it or mix into the next session when they land or are taken (the
//! report's off only stops sampling, so its in-flight ticks still land for `take`). A tick
//! that only begins after the drop, under a sampling bit the foreign off could not clear
//! on the loop thread, is not credited either: the sets' global on/off gates the credit,
//! and turning a set back on starts a fresh drop generation, so such a tick cannot land
//! in the next session by beginning in the off window either.
//! A helper batch leaked by a panic in a mob tick (its [`end_helper`]
//! never ran) is unwound by the next [`begin_mob_loop`] on that
//! thread, or by ending or dropping the loop it leaked inside:
//! the batch's sums are lost with the panic, but its sampling, span and saved
//! outer state do not stick to the rayon thread for whatever runs
//! there next.
use horizon_client::fast_hash::FxHashMap;
#[cfg(test)]
use horizon_client::mobs::MobType;
#[cfg(test)]
use std::sync::Arc;
use std::{
    cell::{Cell, RefCell},
    marker::PhantomData,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering},
    },
    time::Instant,
};

/// One server tick in this many is sampled while a report records.
pub(crate) const SAMPLE_EVERY: usize = 4;

/// The report sampling bit.
const REPORT: u8 = 1;

/// The mod sampling bit (`mob_cost_sampling`), apart from the report's.
const MOD: u8 = 2;

/// The profiler session's sampling bit (`profiler_start`), apart from the other two.
const SESSION: u8 = 4;

/// The sums kept: the report's, the mod's, the session's.
const SETS: usize = 3;

/// The three sampling sets' bits together.
const SAMPLED_SETS: u8 = REPORT | MOD | SESSION;

/// Not a sampling set: [`MobLoop::who`] carries it while a CPU sampler
/// session runs, so the production caller takes its timed path (and
/// [`start_mob_id`] sets the sampler's entity context) on every tick,
/// sampled or not. It credits no sums: [`begin_helper`] masks it out
/// and the `start` family times only under [`SAMPLED_SETS`].
const ENTITY_CONTEXT: u8 = 8;

/// Not a sampling set either: [`MobLoop::who`] carries it while spans
/// are wanted, so the production caller leaves its `who == 0` fast
/// path and its rayon helpers call [`begin_helper`] — which enters
/// the mob-loop span — even on a step the report does not sample and
/// no CPU sampler session runs. It credits no sums: [`begin_helper`]
/// masks it out and the `start` family times only under
/// [`SAMPLED_SETS`]. Only a recording wants spans in production
/// (`SPANS_REPORT` from dedicated.rs), so the forced timed path
/// never runs on an unrecorded tick.
const SPAN_HELPERS: u8 = 16;

/// Drop generations of the mod's and the session's sets, bumped when
/// either is turned off (which drops its sums). A tick or helper batch
/// that began under an older generation is discarded for that set when
/// it lands, instead of resurrecting sums the drop meant to erase —
/// including after the set is turned back on, whose new sums are not
/// the dropped session's. Global, not thread-local: the drop runs on
/// the controlling thread while in-flight ticks and helpers land on
/// others. The report has none: its off keeps sums for `take`.
static MOD_DROP_EPOCH: AtomicU64 = AtomicU64::new(0);
static SESSION_DROP_EPOCH: AtomicU64 = AtomicU64::new(0);

/// Whether the mod's/session's set is on, globally like the drop
/// generations: turning a set off on the controlling thread cannot
/// clear the sampling bit a mob-loop thread already carries, so a
/// tick beginning there after the drop would read the new
/// generation at its start and credit the dropped set back to life
/// (the generation check only discards ticks from before the drop).
/// The credit is gated on these instead ([`credited_who`]); the
/// report has none, as its off keeps in-flight ticks landing.
static MOD_ON: AtomicBool = AtomicBool::new(false);
static SESSION_ON: AtomicBool = AtomicBool::new(false);

/// The mod/session drop generations `who` is sampling under now; a set
/// `who` does not include reads as 0 and is never checked, so an
/// unsampled or report-only mob pays no atomic load. Acquire (against
/// the drop's AcqRel bump): the drop runs on the controlling thread
/// while ticks land on the mob loop's, and a stale generation read
/// there would credit sums the drop meant to erase.
fn drop_epochs(who: u8) -> (u64, u64) {
    (
        if who & MOD != 0 {
            MOD_DROP_EPOCH.load(Ordering::Acquire)
        } else {
            0
        },
        if who & SESSION != 0 {
            SESSION_DROP_EPOCH.load(Ordering::Acquire)
        } else {
            0
        },
    )
}

/// `who` with the mod/session bits whose set is globally off
/// removed, for crediting a landed tick: a stale bit left on the
/// loop thread by a foreign off (see [`MOD_ON`]) credits nothing.
/// A report-only `who` (the production path) pays no atomic load,
/// as neither bit is set to check.
fn credited_who(who: u8) -> u8 {
    let mut who = who;
    if who & MOD != 0 && !MOD_ON.load(Ordering::Acquire) {
        who &= !MOD;
    }
    if who & SESSION != 0 && !SESSION_ON.load(Ordering::Acquire) {
        who &= !SESSION;
    }
    who
}

/// The time and the ticks of one mob type in one level.
#[derive(Default)]
struct Cost {
    nanos: u64,
    mob_ticks: u64,
}

/// Sums by level, then by the type's registry id: one entry per type, found without allocating.
/// The levels are a short `Vec`, not a map: there are only a few
/// `&'static` level names, so finding one is a length/pointer
/// compare (content compare for the same name held by another
/// static) instead of hashing the name for every sampled mob.
type Totals = Vec<(&'static str, FxHashMap<String, Cost>)>;

/// The per-type sums for level `dim` in `totals`, created empty on
/// its first sample.
fn kinds_for<'a>(
    totals: &'a mut Totals,
    dim: &'static str,
) -> &'a mut FxHashMap<String, Cost> {
    if let Some(pos) = totals.iter().position(|(level, _)| {
        level.len() == dim.len()
            && (level.as_ptr() == dim.as_ptr() || *level == dim)
    }) {
        return &mut totals[pos].1;
    }
    totals.push((dim, FxHashMap::default()));
    &mut totals.last_mut().expect("just pushed").1
}

thread_local! {
    /// The report and mod bits, set while each samples.
    static SAMPLING: Cell<u8> = const { Cell::new(0) };
    /// The report's sums, then the mod's.
    static COSTS: RefCell<[Totals; SETS]> = RefCell::default();
    /// Entity ids of the mob ticks open on this thread, outermost first:
    /// a rider ticks inside its mount's tick, so ending the rider must
    /// restore the mount's sampler context, not clear it.
    static ENTITY_STACK: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
    /// Drop generations this thread's mod/session sums in [`COSTS`]
    /// accumulated under. A drop on another thread cannot clear this
    /// thread's sums, so they are recognised as the dropped set's by
    /// their generation and discarded when next added to, merged
    /// into, or taken, instead of mixing into the next session.
    static COST_EPOCHS: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    /// Sampling, sums, cost epochs and the sampler span saved by
    /// [`begin_helper`], restored by [`end_helper`]: a rayon helper
    /// may be the mob loop's own thread participating in its
    /// parallel section, whose outer sums (the mod's/session's
    /// across ticks) a helper batch must not destroy. A stack, so
    /// helper batches may nest.
    static HELPER_SAVED:
        RefCell<Vec<(u8, [Totals; SETS], (u64, u64), Option<u16>)>> =
        const { RefCell::new(Vec::new()) };
}

/// Make `id` the sampler's entity context until [`pop_entity`].
fn push_entity(id: u16) {
    ENTITY_STACK.with(|s| s.borrow_mut().push(id));
    horizon_threads::work::set_entity(id);
}

/// A mob tick that set entity `id` ended (or was dropped unended):
/// restore the enclosing mob's context, or none. Only the entity is
/// touched — the caller's chunk/block context is not this tick's to
/// clear. Out-of-order ends remove their own entry and leave the
/// innermost tick's context in place. Returns the restored id.
fn pop_entity(id: u16) -> u16 {
    let restored = ENTITY_STACK.with(|s| {
        let mut stack = s.borrow_mut();
        // The innermost tick ending first is the ordinary case:
        // pop it directly instead of searching and shifting.
        if stack.last() == Some(&id) {
            stack.pop();
        } else if let Some(pos) = stack.iter().rposition(|&open| open == id) {
            stack.remove(pos);
        }
        stack.last().copied().unwrap_or(0)
    });
    horizon_threads::work::set_entity(restored);
    restored
}

/// Who wants the tick's spans recorded besides nobody: `HORIZON_SPIKES` (the slow ring's steps),
/// a report's recording.
#[cfg(test)]
const SPANS_SPIKES: u8 = 1;
pub(crate) const SPANS_REPORT: u8 = 2;
/// A profiler session (`profiler_start`) wants them.
#[cfg(test)]
#[allow(dead_code)]
const SPANS_SESSION: u8 = 8;
#[cfg(test)]
const SPANS_MOD: u8 = 4;
static SPAN_USERS: AtomicU8 = AtomicU8::new(0);
/// Serializes a span-user update with the `enable` it drives: without it,
/// a concurrent on/off pair (console report vs profiler session) could
/// apply the stale `enable(false)` last and leave spans off while a
/// user still wants them.
static SPAN_LOCK: Mutex<()> = Mutex::new(());

/// `user` wants the spans recorded, or no longer does: they stay on while anyone does.
pub(crate) fn want_spans(user: u8, on: bool) {
    let _guard = SPAN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let users = if on {
        SPAN_USERS.fetch_or(user, Ordering::Relaxed) | user
    } else {
        SPAN_USERS.fetch_and(!user, Ordering::Relaxed) & !user
    };
    horizon_client::spans::enable(users != 0);
}

/// Whether `user` has spans on. No caller outside this module's
/// tests yet (parked with the mod/session sets, see header).
#[cfg(test)]
#[allow(dead_code)]
fn wanted(user: u8) -> bool {
    SPAN_USERS.load(Ordering::Relaxed) & user != 0
}

/// The sampler span the mob loop and its helpers run under while
/// spans are wanted: one name for both, so a recording's mob work
/// aggregates as one row however it was split across threads.
const MOB_LOOP_SPAN: &str = "mob loop";

/// Enter [`MOB_LOOP_SPAN`] if `want` (the caller's snapshot of
/// whether spans are wanted), returning the span it replaced for
/// [`leave_mob_span`]; `None` while nobody does. The snapshot is
/// taken once per mob loop ([`begin_mob_loop`]) and carried to its
/// helpers in [`MobLoop::who`]'s [`SPAN_HELPERS`] bit, so neither
/// the loop nor a per-mob helper pays a second atomic load to
/// re-ask, and the loop and its helpers agree on the answer even
/// if spans toggle mid-step.
fn enter_mob_span_if(want: bool) -> Option<u16> {
    want.then(|| horizon_threads::work::enter_span(MOB_LOOP_SPAN))
}

/// Leave the span [`enter_mob_span_if`] entered, restoring the one it
/// replaced.
fn leave_mob_span(previous: Option<u16>) {
    if let Some(previous) = previous {
        horizon_threads::work::leave_span(previous);
    }
}

/// Sample (or stop sampling) the mob ticks this thread runs next, for the report.
#[cfg(test)]
fn set_sampling(on: bool) {
    set(REPORT, on);
}

/// Sample (or stop sampling) the mob ticks this thread runs next, for a mod, apart from the
/// report; off drops what it sampled.
#[cfg(test)]
fn set_mod_sampling(on: bool) {
    if on {
        // A fresh generation on the off-to-on transition only, so a
        // tick that began in the off window under a stale bit (its
        // start generation is the dropped set's) is discarded when
        // it lands in the new session, while a redundant on while
        // already on discards nothing in flight.
        if !MOD_ON.swap(true, Ordering::AcqRel) {
            MOD_DROP_EPOCH.fetch_add(1, Ordering::AcqRel);
        }
        set(MOD, true);
    } else {
        // Gate the credit first: a tick beginning on another thread
        // under its stale bit from here on credits nothing, even
        // before the generation bump below is visible there.
        MOD_ON.store(false, Ordering::Release);
        set(MOD, false);
        // Bump before clearing: anything from before the drop that
        // lands from here on is discarded for this set. Other
        // threads' sums are left for their generation check
        // ([`COST_EPOCHS`]); this thread's are cleared now.
        let epoch = MOD_DROP_EPOCH.fetch_add(1, Ordering::AcqRel) + 1;
        COSTS.with(|c| c.borrow_mut()[1] = Totals::default());
        COST_EPOCHS.with(|e| e.set((epoch, e.get().1)));
    }
}

/// Sample (or stop sampling) every mob tick this thread runs next, for a profiler session; off
/// drops what it sampled.
#[cfg(test)]
fn set_session_sampling(on: bool) {
    if on {
        // Fresh generation on the off-to-on transition, as in
        // `set_mod_sampling`.
        if !SESSION_ON.swap(true, Ordering::AcqRel) {
            SESSION_DROP_EPOCH.fetch_add(1, Ordering::AcqRel);
        }
        set(SESSION, true);
    } else {
        SESSION_ON.store(false, Ordering::Release);
        set(SESSION, false);
        let epoch = SESSION_DROP_EPOCH.fetch_add(1, Ordering::AcqRel) + 1;
        COSTS.with(|c| c.borrow_mut()[2] = Totals::default());
        COST_EPOCHS.with(|e| e.set((e.get().0, epoch)));
    }
}

#[cfg(test)]
fn set(who: u8, on: bool) {
    SAMPLING.with(|s| s.set(if on { s.get() | who } else { s.get() & !who }));
}

/// Who samples on this thread: what a helper thread running part of its mob loop samples for.
/// Ungated with the helper sums below: Bedrock's mob loop ticks on rayon
/// helpers, so they are production API, not source retention.
fn sampling() -> u8 {
    SAMPLING.with(Cell::get)
}

/// A helper thread's sums, for the thread whose mob loop it ran part of ([`merge`]),
/// with the mod/session drop generations its sums accumulated under.
pub struct Sums {
    totals: [Totals; SETS],
    epochs: (u64, u64),
}

/// This helper thread samples for `who` ([`sampling`] of the thread it helps), from empty sums.
pub fn begin_helper(who: u8) {
    // One `HELPER_SAVED` visit for the reserve and the push: this
    // runs per mob on the rayon helpers, so the saved-state stack
    // is borrowed once and held across the span entry and the
    // state swap below instead of being visited, dropped and
    // visited again. Nothing in between re-enters `HELPER_SAVED`
    // (the span entry interns a name, `drop_epochs` loads atomics,
    // and the swap touches the other thread-locals), so holding
    // the borrow cannot collide with a nested batch, which only
    // begins after this call returns and releases it.
    HELPER_SAVED.with(|s| {
        let mut stack = s.borrow_mut();
        // Reserve the saved-state slot before switching any state:
        // the push below then cannot allocate (or panic) with this
        // thread already switched into the batch and its outer sums
        // taken. Steady state the capacity is already there.
        stack.reserve(1);
        // The span follows the loop's snapshot bit, not a fresh atomic
        // load per mob (see `enter_mob_span_if`).
        let span_previous = enter_mob_span_if(who & SPAN_HELPERS != 0);
        // Only the three known bits: a stray bit would make `start` time every
        // mob while `add_kind` records none of them.
        let who = who & SAMPLED_SETS;
        let epochs = drop_epochs(who);
        // One thread-local visit each for the sampling and the epochs:
        // read the outer value and install the batch's in the same
        // visit, instead of a get now and a set after the push. The
        // batch's empty sums accumulate under its begin generations.
        let saved = (
            SAMPLING.with(|s| s.replace(who)),
            COSTS.with(|c| std::mem::take(&mut *c.borrow_mut())),
            COST_EPOCHS.with(|e| e.replace(epochs)),
            span_previous,
        );
        stack.push(saved);
    });
}

/// What this helper thread sampled since [`begin_helper`]; the sampling
/// and sums [`begin_helper`] saved are restored, so an outer mob loop
/// on this same thread resumes exactly where it left off. An unpaired
/// end (a double end, or an end after [`heal_leaked_helpers`] already
/// unwound the batch) has no batch of its own: it returns empty sums
/// and touches nothing, instead of stealing the outer sums it would
/// otherwise take and clearing the outer sampling.
pub fn end_helper() -> Sums {
    // Pop first, before taking any sums: with no saved state there is
    // no batch to end, and the sums currently on this thread belong
    // to whoever is outside the (non-existent) batch.
    let Some((sampling, costs, cost_epochs, span_previous)) =
        HELPER_SAVED.with(|s| s.borrow_mut().pop())
    else {
        return Sums {
            totals: Default::default(),
            epochs: COST_EPOCHS.with(Cell::get),
        };
    };
    // The generations the batch's sums accumulated under
    // ([`COST_EPOCHS`], updated as ticks land), not merely the ones
    // it began under: a tick that began before [`begin_helper`] is
    // credited to whoever sampled at its start, so the batch can
    // hold a set the helper itself never sampled for — whose begin
    // generation is the unsampled sentinel 0, which [`merge`] would
    // read as stale against any real drop generation and discard
    // sums that legitimately landed. Likewise a tick landing after
    // a mid-batch drop clears the dropped sums and advances
    // `COST_EPOCHS`, so only its own generation merges.
    // One thread-local visit each for the sums and the epochs:
    // installing the saved outer value and taking the batch's out
    // are the same `replace`, instead of a take now and a restore
    // after the span leave (this runs per mob on the helpers).
    let sums = Sums {
        totals: COSTS.with(|c| std::mem::replace(&mut *c.borrow_mut(), costs)),
        epochs: COST_EPOCHS.with(|e| e.replace(cost_epochs)),
    };
    leave_mob_span(span_previous);
    SAMPLING.with(|s| s.set(sampling));
    sums
}

/// Unwind helper batches leaked on this thread by a panic in a mob
/// tick, whose [`end_helper`] never ran: without this the batch's
/// sampling bits, entered span and saved outer state stick to the
/// rayon thread, so every later batch there restores the leaked
/// state and the sampler keeps blaming the mob loop for whatever
/// the thread does next. The leaked batches' own sums are lost
/// with the panic (they were never merged); the outermost saved
/// state — the one from before the first leaked batch — is
/// restored. Called where a mob loop begins, ends or is dropped:
/// a loop is never legitimately begun or ended inside a helper
/// batch (helpers run inside a loop, not the other way round), so
/// any batch still open at those points is leaked, and a batch
/// leaked inside a loop is open when that loop ends or is dropped
/// unended. Healing at the end, before the loop flushes, is what
/// keeps the leaked batch's sums out of the report and the outer
/// sums it saved in the batch that flushes; healing only in the
/// drop would run after the flush and after the loop left its
/// span, restoring the outer sums too late and re-entering the
/// loop's span as the thread's current one.
fn heal_leaked_helpers() {
    // The empty case is every ordinary loop begin/end/drop: taking the
    // stack there would also take its capacity, so the next helper
    // batch on this thread reallocates the saved-state Vec every
    // tick. Only a leaked (non-empty) stack is taken.
    let Ok(saved) = HELPER_SAVED.try_with(|s| {
        let mut stack = s.borrow_mut();
        if stack.is_empty() {
            Vec::new()
        } else {
            std::mem::take(&mut *stack)
        }
    }) else {
        return;
    };
    if saved.is_empty() {
        return;
    }
    // Sampling, sums and epochs restore from the outermost batch,
    // but the span from the first batch that entered one: the
    // outermost may carry no `SPAN_HELPERS` bit while a nested
    // leaked batch entered the mob-loop span, and leaving only the
    // outermost batch's `None` would stick that span to the thread.
    // The first entering batch's saved span is the one from before
    // any leaked batch entered, so leaving it unwinds them all.
    let span_previous = saved.iter().find_map(|saved| saved.3);
    if let Some((sampling, costs, cost_epochs, _)) =
        saved.into_iter().next()
    {
        leave_mob_span(span_previous);
        let _ = SAMPLING.try_with(|s| s.set(sampling));
        let _ = COSTS.try_with(|c| *c.borrow_mut() = costs);
        let _ = COST_EPOCHS.try_with(|e| e.set(cost_epochs));
    }
}

/// Add one set of sums into another, by level and type: the single
/// owner of the merge the helper path and the global report flush
/// both need. An empty level merges nothing and creates no level
/// entry; a level with nothing in it yet takes the incoming map
/// whole instead of rehashing every kind into a fresh one (the
/// first helper batch into a loop, the first flush into the
/// global sink after an enable or a take).
fn merge_totals(into: &mut Totals, from: Totals) {
    for (dim, kinds) in from {
        if kinds.is_empty() {
            continue;
        }
        let into = kinds_for(into, dim);
        if into.is_empty() {
            *into = kinds;
            continue;
        }
        for (kind, cost) in kinds {
            let sum = into.entry(kind).or_default();
            sum.nanos += cost.nanos;
            sum.mob_ticks += cost.mob_ticks;
        }
    }
}

/// Add a helper thread's sums to this thread's. A mod/session set whose
/// drop generation moved since its sums accumulated was dropped
/// meanwhile: that set is discarded, the others still merge. This thread's own
/// set from an older generation (dropped from another thread, which
/// could not clear it here) is cleared before the batch lands, so the
/// dropped sums do not mix into the new session's. An empty set merges
/// nothing and pays no drop-generation load: production merges one
/// helper batch per mob, empty on every unsampled span/entity-context
/// step and report-only on sampled ones, so the common merge must not
/// take two atomic loads for sets it does not carry. Skipping an empty
/// set leaves this thread's older-generation sums in place, which the
/// next add, take or non-empty merge still recognises by its stored
/// generation and discards before anything new lands or is handed out.
pub fn merge(sums: Sums) {
    if sums.totals.iter().all(|totals| totals.is_empty()) {
        return;
    }
    // The production sampled helper batch carries only the report
    // set (one merge per mob): it has no drop generation, on gate
    // or epoch bookkeeping to check, so it merges straight into
    // the report sums instead of walking the three-set machinery
    // below, which would find nothing stale and nothing to track.
    if sums.totals[1].is_empty() && sums.totals[2].is_empty() {
        let [report, _, _] = sums.totals;
        COSTS.with(|c| merge_totals(&mut c.borrow_mut()[0], report));
        return;
    }
    let current = (
        if sums.totals[1].is_empty() {
            sums.epochs.0
        } else {
            MOD_DROP_EPOCH.load(Ordering::Acquire)
        },
        if sums.totals[2].is_empty() {
            sums.epochs.1
        } else {
            SESSION_DROP_EPOCH.load(Ordering::Acquire)
        },
    );
    // A set that is globally off takes nothing either, however its
    // sums were accumulated: the generation check alone would let
    // a batch carrying the current generation merge into a dropped
    // set. The on loads are paid only for a set the batch carries
    // whose generation still matches.
    let stale = [
        false,
        !sums.totals[1].is_empty()
            && (sums.epochs.0 != current.0 || !MOD_ON.load(Ordering::Acquire)),
        !sums.totals[2].is_empty()
            && (sums.epochs.1 != current.1 || !SESSION_ON.load(Ordering::Acquire)),
    ];
    // Only a batch carrying a live mod/session set reads or writes
    // this thread's generations; the production report-only batch
    // (one merge per mob) pays neither thread-local access.
    let track_epochs = (1..SETS).any(|i| !stale[i] && !sums.totals[i].is_empty());
    let mut cost_epochs = if track_epochs {
        COST_EPOCHS.with(Cell::get)
    } else {
        (0, 0)
    };
    COSTS.with(|c| {
        let mut costs = c.borrow_mut();
        for (i, ((into, from), stale)) in
            costs.iter_mut().zip(sums.totals).zip(stale).enumerate()
        {
            if stale || from.is_empty() {
                continue;
            }
            if i > 0 {
                let (stored, batch) = if i == 1 {
                    (&mut cost_epochs.0, sums.epochs.0)
                } else {
                    (&mut cost_epochs.1, sums.epochs.1)
                };
                if *stored != batch {
                    *into = Totals::default();
                    *stored = batch;
                }
            }
            merge_totals(into, from);
        }
    });
    if track_epochs {
        COST_EPOCHS.with(|e| e.set(cost_epochs));
    }
}

/// When this tick is sampled, the start of a mob's tick.
#[inline]
fn start() -> Option<Instant> {
    (SAMPLING.with(Cell::get) & SAMPLED_SETS != 0).then(Instant::now)
}

/// A sampled mob of type `kind` in level `dim` ticked since `started`.
#[inline]
#[cfg(test)]
fn add(dim: &'static str, kind: &MobType, started: Instant) {
    add_kind(dim, &kind.id, started);
}

/// One mob tick `start_mob` began: its sampled start, and whether it set
/// the CPU sampler's entity context. The context is set only while a
/// sampler session runs (`work::sampling`), so with everything off a mob
/// costs the one thread-local read promised above instead of an
/// `entity_id` intern lookup per mob per tick, and [`end_mob`] restores
/// only what this tick set — never a caller's chunk or block context.
/// Dropping the tick unended (a panic or early return mid-tick) restores
/// the context too, so the sampler does not keep blaming this mob for
/// whatever the thread does next; only the sampled cost is lost, as it
/// has no dimension to be credited under.
#[cfg(test)]
struct MobTick {
    /// Start, type, who was sampling when the tick began, and that
    /// sampling's mod/session drop generations: the cost is attributed
    /// to that set even if sampling toggles mid-tick, instead of being
    /// credited to a set that started later — unless the set was
    /// dropped meanwhile, which discards it (see [`MOD_DROP_EPOCH`]).
    sampled: Option<(Instant, Arc<MobType>, u8, (u64, u64))>,
    entity_set: bool,
    entity_id: u16,
    /// The entity stack and sampling this tick touches are
    /// thread-local: ending or dropping it on another thread
    /// would pop that thread's context and strand this one's, so
    /// the tick must not move between threads.
    thread_bound: PhantomData<*mut ()>,
}

#[cfg(test)]
impl Drop for MobTick {
    fn drop(&mut self) {
        if self.entity_set {
            pop_entity(self.entity_id);
        }
    }
}

/// A mob of type `kind` starts its tick: the CPU sampler's work, and `horizon-report`'s cost by mob type when sampled.
#[cfg(test)]
fn start_mob(kind: &Arc<MobType>) -> MobTick {
    let entity_set = horizon_threads::work::sampling();
    let entity_id = if entity_set {
        let id = horizon_threads::work::entity_id(&kind.id);
        push_entity(id);
        id
    } else {
        0
    };
    let who = sampling();
    MobTick {
        sampled: (who & SAMPLED_SETS != 0)
            .then(|| (Instant::now(), Arc::clone(kind), who, drop_epochs(who))),
        entity_set,
        entity_id,
        thread_bound: PhantomData,
    }
}

/// The mob `start_mob` started ended its tick in level `dim`.
#[cfg(test)]
fn end_mob(dim: &'static str, mut tick: MobTick) {
    if tick.entity_set {
        // Cleared before the pop so the drop at the end of this call
        // does not pop an enclosing tick of the same type.
        tick.entity_set = false;
        pop_entity(tick.entity_id);
    }
    if let Some((started, kind, who, epochs)) = tick.sampled.take() {
        add_kind_who(dim, &kind.id, started, who, epochs);
    }
}

/// Bedrock dimension id to the level name costs are summed under:
/// 0 overworld, 1 nether, 2 end; anything else counts as overworld,
/// matching the Bedrock server's own name fallback.
fn bedrock_dimension_name(dimension: i32) -> &'static str {
    // Delegated to `horizon_core::dimension::Dimension`, the single
    // owner of the Bedrock id / level-id table; the overworld fold
    // for unknown ids is this caller's, kept here.
    horizon_core::dimension::Dimension::from_bedrock_id(dimension)
        .unwrap_or(horizon_core::dimension::Dimension::Overworld)
        .id()
}

/// One Bedrock mob tick [`start_mob_id`] began: `MobTick` without the
/// `Arc<MobType>`, the caller passing its registry id again to
/// [`end_mob_id`].
pub struct MobIdTick {
    /// Start, who was sampling when the tick began, and its drop
    /// generations (see `MobTick`).
    sampled: Option<(Instant, u8, (u64, u64))>,
    entity_set: bool,
    entity_id: u16,
    /// Thread-bound like `MobTick`: the entity stack and sampling
    /// are thread-local, so ending or dropping this tick on
    /// another thread would pop that thread's sampler context
    /// and strand the starting thread's.
    thread_bound: PhantomData<*mut ()>,
}

impl Drop for MobIdTick {
    fn drop(&mut self) {
        if self.entity_set {
            pop_entity(self.entity_id);
        }
    }
}

/// `start_mob` for a Bedrock production mob, which carries its type as
/// a registry-id string (`kind`, e.g. `minecraft:zombie`) rather than an
/// `Arc<MobType>`: the CPU sampler's work, and the sampled cost's start.
/// Gating the entity context on a running sampler session matters most
/// here: a production mob's `kind: String` sits at a fresh address, so an
/// ungated `entity_id` misses its address cache and takes the intern
/// table's global lock on every mob tick of every rayon helper.
pub fn start_mob_id(kind_id: &str) -> MobIdTick {
    let entity_set = horizon_threads::work::sampling();
    let entity_id = if entity_set {
        let id = horizon_threads::work::entity_id(kind_id);
        push_entity(id);
        id
    } else {
        0
    };
    let who = sampling();
    MobIdTick {
        sampled: (who & SAMPLED_SETS != 0)
            .then(|| (Instant::now(), who, drop_epochs(who))),
        entity_set,
        entity_id,
        thread_bound: PhantomData,
    }
}

/// The mob [`start_mob_id`] started ended its tick in Bedrock dimension
/// `dimension`, as type `kind_id`.
pub fn end_mob_id(dimension: i32, kind_id: &str, mut tick: MobIdTick) {
    if tick.entity_set {
        tick.entity_set = false;
        pop_entity(tick.entity_id);
    }
    if let Some((started, who, epochs)) = tick.sampled.take() {
        add_kind_who(
            bedrock_dimension_name(dimension),
            kind_id,
            started,
            who,
            epochs,
        );
    }
}

/// `add` for the type with registry id `id`, credited to whoever is
/// sampling now (the bare `start`/`add` pair carries no snapshot,
/// so its drop generations are the current ones by construction).
fn add_kind(dim: &'static str, id: &str, started: Instant) {
    let who = sampling();
    add_kind_who(dim, id, started, who, drop_epochs(who));
}

/// Credit one sampled tick of `id` in level `dim` to one set's sums:
/// one hash lookup on the hit path (every sampled mob after its
/// type's first sample in a level, which is also the only time the
/// id is copied).
fn credit(sums: &mut Totals, dim: &'static str, id: &str, nanos: u64) {
    let kinds = kinds_for(sums, dim);
    let cost = match kinds.get_mut(id) {
        Some(cost) => cost,
        None => kinds.entry(id.to_owned()).or_default(),
    };
    cost.nanos += nanos;
    cost.mob_ticks += 1;
}

/// [`add_kind`] credited to `who`, the set sampling when the tick
/// began, under its drop generations `epochs`: a mod/session set
/// dropped since then takes nothing, and this thread's sums from an
/// older generation (dropped from another thread) are cleared before
/// the tick lands instead of mixing into the new session.
fn add_kind_who(dim: &'static str, id: &str, started: Instant, who: u8, epochs: (u64, u64)) {
    // The production path: report-only ticks pay no credited/drop
    // generation checks and no walk over the three sets. The
    // entity-context/span bits a sequential loop thread carries in
    // `who` credit nothing, so they do not leave the fast path.
    if who & SAMPLED_SETS == REPORT {
        let nanos = started.elapsed().as_nanos() as u64;
        COSTS.with(|c| credit(&mut c.borrow_mut()[0], dim, id, nanos));
        return;
    }
    // A mod/session bit whose set was turned off (on the controlling
    // thread, which could not clear this thread's bit) credits
    // nothing, whether the tick began before the drop (its
    // generation is stale below) or only after it (its generation
    // is current, so the generation check alone would credit it).
    let who = credited_who(who);
    if who & SAMPLED_SETS == 0 {
        return;
    }
    let current = drop_epochs(who);
    let stale = [false, epochs.0 != current.0, epochs.1 != current.1];
    let nanos = started.elapsed().as_nanos() as u64;
    // Report-only ticks (the production path) pay no generation
    // bookkeeping: the dummy is never read, as no mod/session set is
    // credited below.
    let mut cost_epochs = if who & (MOD | SESSION) != 0 {
        COST_EPOCHS.with(Cell::get)
    } else {
        (0, 0)
    };
    COSTS.with(|c| {
        let mut costs = c.borrow_mut();
        for (i, ((sums, bit), stale)) in costs
            .iter_mut()
            .zip([REPORT, MOD, SESSION])
            .zip(stale)
            .enumerate()
        {
            if who & bit == 0 || stale {
                continue;
            }
            if i > 0 {
                let (stored, tick) = if i == 1 {
                    (&mut cost_epochs.0, epochs.0)
                } else {
                    (&mut cost_epochs.1, epochs.1)
                };
                if *stored != tick {
                    *sums = Totals::default();
                    *stored = tick;
                }
            }
            credit(sums, dim, id, nanos);
        }
    });
    if who & (MOD | SESSION) != 0 {
        COST_EPOCHS.with(|e| e.set(cost_epochs));
    }
}

/// One level's mob type: its sampled time and mob ticks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MobCost {
    pub(crate) dimension: &'static str,
    pub(crate) kind: String,
    pub(crate) nanos: u64,
    pub(crate) mob_ticks: u64,
}

/// The report's costs sampled since the last call, costliest first; clears them.
#[cfg(test)]
fn take() -> Vec<MobCost> {
    take_of(0)
}

/// [`take`] of the mod's own samples.
#[cfg(test)]
fn take_mod() -> Vec<MobCost> {
    take_of(1)
}

/// [`take`] of the profiler session's samples.
#[cfg(test)]
fn take_session() -> Vec<MobCost> {
    take_of(2)
}

fn take_of(sums: usize) -> Vec<MobCost> {
    if sums > 0 {
        // Sums from an older generation were dropped from another
        // thread, which could not clear them here: discard, do not
        // hand the dropped session's costs to the next taker.
        let current = drop_epochs(MOD | SESSION);
        let (stored, current) = if sums == 1 {
            (COST_EPOCHS.with(Cell::get).0, current.0)
        } else {
            (COST_EPOCHS.with(Cell::get).1, current.1)
        };
        COST_EPOCHS.with(|e| {
            let mut epochs = e.get();
            if sums == 1 {
                epochs.0 = current;
            } else {
                epochs.1 = current;
            }
            e.set(epochs);
        });
        if stored != current {
            COSTS.with(|c| c.borrow_mut()[sums] = Totals::default());
            return Vec::new();
        }
    }
    sorted(COSTS.with(|c| std::mem::take(&mut c.borrow_mut()[sums])))
}

fn sorted(costs: Totals) -> Vec<MobCost> {
    // Exact capacity up front: flattening per-level maps gives
    // `collect` no useful size hint, so the output Vec otherwise
    // grows (and copies every row so far) a few times on the way.
    let rows = costs.iter().map(|(_, kinds)| kinds.len()).sum();
    let mut out: Vec<MobCost> = Vec::with_capacity(rows);
    out.extend(costs.into_iter().flat_map(|(dimension, kinds)| {
        kinds.into_iter().map(move |(kind, c)| MobCost {
            dimension,
            kind,
            nanos: c.nanos,
            mob_ticks: c.mob_ticks,
        })
    }));
    // Dimension breaks the last tie so equal-cost rows do not come out in
    // hash-map order. That also makes the comparator a total order --
    // one map per level (`kinds_for`) and one entry per kind in it, so
    // no two rows share (kind, dimension) -- hence the unstable sort
    // yields exactly the stable sort's sequence without paying for
    // stability nothing can observe.
    out.sort_unstable_by(|a, b| {
        b.nanos
            .cmp(&a.nanos)
            .then_with(|| a.kind.cmp(&b.kind))
            .then_with(|| a.dimension.cmp(b.dimension))
    });
    out
}

/// The Bedrock report bridge. Horizon runs the report on the server
/// thread that ticks the mobs, so thread-local sampling suffices
/// there; Bedrock's `horizon-report` console word runs on the
/// console/sampler thread while mobs tick on per-dimension rayon
/// threads and their inner helpers, so the on/off switch and the
/// drained sums are global and each mob loop flushes its
/// thread-local batch into the sink. Only the report set is bridged:
/// no Bedrock caller drives the mod/session sets yet.
static GLOBAL_REPORT_ON: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
/// Bumped on every report enable: a mob loop that began under an
/// older generation (the previous report, still in flight when this
/// one started) is discarded at flush instead of landing in the new
/// report's sums.
static REPORT_EPOCH: AtomicU64 = AtomicU64::new(0);
static GLOBAL_COSTS: std::sync::LazyLock<Mutex<Totals>> =
    std::sync::LazyLock::new(|| Mutex::new(Totals::default()));

/// Turn global report sampling on or off, from any thread. On starts
/// from empty sums under a fresh generation; off stops sampling and
/// keeps the sums for `take_global_report` (the report semantics
/// above). A loop still in flight at off lands after the take and is
/// cleared by the next enable.
pub(crate) fn set_global_report_sampling(on: bool) {
    if on {
        // Off first: no loop may begin under the new generation
        // before the sink is cleared and lose its batch to the clear.
        GLOBAL_REPORT_ON.store(false, Ordering::Relaxed);
        REPORT_EPOCH.fetch_add(1, Ordering::Relaxed);
        *GLOBAL_COSTS.lock().unwrap_or_else(|e| e.into_inner()) = Totals::default();
        GLOBAL_REPORT_ON.store(true, Ordering::Relaxed);
    } else {
        GLOBAL_REPORT_ON.store(false, Ordering::Relaxed);
    }
}

/// One production mob-loop step bracketed by [`begin_mob_loop`] /
/// [`end_mob_loop`]: who this step samples for (0 = nobody, no
/// sampler session and no spans wanted, the caller's fast path;
/// [`ENTITY_CONTEXT`] or [`SPAN_HELPERS`] alone still takes the
/// timed path, for the sampler's entity context or the helpers'
/// span) and the report generation it began under.
pub struct MobLoop {
    who: u8,
    report_epoch: u64,
    /// The sampler span [`begin_mob_loop`] replaced, restored by
    /// [`end_mob_loop`] (or by dropping the loop unended).
    span_previous: Option<u16>,
    /// [`end_mob_loop`] already healed, left the span and cleared
    /// the bits: the drop that follows it on that path has nothing
    /// left to restore, so it touches no thread-local at all
    /// instead of repeating the heal, the bit clear and the batch
    /// clear on every loop. Only a loop dropped unended (panic or
    /// early return, or a panic inside `end_mob_loop` before it
    /// sets this) runs the drop's cleanup.
    ended: bool,
    /// Thread-bound: the sampling bits, report batch and span
    /// this loop owns are thread-local, so ending or dropping it
    /// on another thread would clear that thread's state and
    /// strand this one's. Only [`Sums`] (and `who`) cross to the
    /// helper threads, never the loop itself.
    thread_bound: PhantomData<*mut ()>,
}

impl Drop for MobLoop {
    fn drop(&mut self) {
        if self.ended {
            return;
        }
        // A loop dropped unended (panic or early return mid-step)
        // must not leave its span or its report/entity/span bits on this
        // thread for whatever runs next; only its batch is lost.
        // The normal path never reaches here: `end_mob_loop` sets
        // `ended` once it has healed, left the span and cleared
        // the bits, and its flush after that runs no mob tick that
        // could leak a helper or set a bit again. A helper batch leaked
        // inside this loop by a panicking mob tick is unwound first
        // (its saved span is this loop's, restored before the loop's
        // own leave), so the bit clear below is the last word on
        // sampling and the batch clear below discards the loop's
        // own sums the heal restored, not the leaked batch's.
        heal_leaked_helpers();
        leave_mob_span(self.span_previous.take());
        let _ = SAMPLING.try_with(|s| s.set(s.get() & (MOD | SESSION)));
        if self.who & REPORT != 0 {
            // The lost batch is discarded, not left in the
            // thread-local sums for a later `take` to hand out as
            // if the loop had ended normally. An unsampled loop
            // clears nothing: the report sums then are an outer
            // sampler's, not this loop's batch. `try_borrow_mut`:
            // a drop must not panic (and abort an unwind) over a
            // borrow this loop cannot legitimately still hold.
            let _ = COSTS.try_with(|c| {
                if let Ok(mut costs) = c.try_borrow_mut() {
                    costs[0].clear();
                }
            });
        }
    }
}

impl MobLoop {
    /// Who helper threads of this loop sample for ([`begin_helper`]).
    pub fn who(&self) -> u8 {
        self.who
    }
}

/// A production mob loop starts tick step `tick` on this thread:
/// while a report records, one step in [`SAMPLE_EVERY`] samples
/// (every dimension sees the same tick, so they sample together).
/// Sets this thread's sampling for its sequential path; parallel
/// helpers take [`MobLoop::who`] through [`begin_helper`] and their
/// [`Sums`] are [`merge`]d back here before [`end_mob_loop`]. The
/// loop owns this thread's report bit (the global bridge replaces
/// `set_sampling` here), but the mod/session bits set on this
/// thread ride along into the helpers and their sums are left
/// untouched, so all three sets can run at once as in Horizon; a
/// sampled step clears only the report sums, so the batch it
/// flushes is its own, never leftovers from an earlier loop. While
/// a CPU sampler session runs, [`ENTITY_CONTEXT`] keeps the caller
/// on its timed path every tick for the entity context, and while
/// spans are wanted [`SPAN_HELPERS`] does the same so its helpers
/// enter the mob-loop span on unsampled steps too.
pub fn begin_mob_loop(tick: u64) -> MobLoop {
    // A helper batch still open here leaked from a panicking mob
    // tick on this thread (see `heal_leaked_helpers`); restore the
    // state it saved before reading this loop's own.
    heal_leaked_helpers();
    // One thread-local visit reads the mod/session bits riding
    // along and installs this loop's sampling, instead of a get
    // and a set around the atomic loads between them.
    let (who, report_epoch, spans_wanted) = SAMPLING.with(|s| {
        let mut who = s.get() & (MOD | SESSION);
        let mut report_epoch = 0;
        // The tick test first: unsampled steps (three in four)
        // pay no load of the generation or the global switch, and
        // the generation is only ever checked for a sampled loop
        // ([`end_mob_loop`] returns before it otherwise). On a
        // sampled step the generation is read before the on
        // switch: a report enabled after this read discards this
        // loop's batch at flush instead of the batch landing in
        // the new report's sums under a generation it did not
        // begin in.
        if tick % SAMPLE_EVERY as u64 == 0 {
            report_epoch = REPORT_EPOCH.load(Ordering::Relaxed);
            if GLOBAL_REPORT_ON.load(Ordering::Relaxed) {
                who |= REPORT;
                COSTS.with(|c| c.borrow_mut()[0] = Totals::default());
            }
        }
        if horizon_threads::work::sampling() {
            who |= ENTITY_CONTEXT;
        }
        // One snapshot for both the helpers' bit and this loop's
        // span entry, so they cannot disagree if spans toggle
        // between the two reads this replaces.
        let spans_wanted = horizon_client::spans::enabled();
        if spans_wanted {
            who |= SPAN_HELPERS;
        }
        s.set(who);
        (who, report_epoch, spans_wanted)
    });
    MobLoop {
        who,
        report_epoch,
        span_previous: enter_mob_span_if(spans_wanted),
        ended: false,
        thread_bound: PhantomData,
    }
}

/// The mob loop [`begin_mob_loop`] started ended: the loop's report,
/// entity-context and span-helper bits come off this thread (the mod/session
/// bits stay as they are), and its report batch (its own mobs plus
/// merged helper sums) joins the global sink — unless a newer report
/// began meanwhile, whose sums this batch must not pollute. The
/// generation is rechecked under the sink lock: checking before it
/// would let a batch that passed the check merge after a racing
/// enable cleared the sink, into the new report's sums. An empty
/// batch (a sampled step in a dimension with no mobs) merges
/// nothing, so it never takes the sink lock the other dimensions'
/// flushes contend for. A helper
/// batch leaked inside the loop on this thread is unwound first
/// ([`heal_leaked_helpers`]), so the batch flushed below is the
/// loop's own and the span left below is the loop's, in that order.
pub fn end_mob_loop(mut mob_loop: MobLoop) {
    heal_leaked_helpers();
    leave_mob_span(mob_loop.span_previous.take());
    SAMPLING.with(|s| s.set(s.get() & (MOD | SESSION)));
    // Healed, span left, bits cleared: the drop after the flush
    // below (which runs no mob tick, so nothing can leak or set a
    // bit again meanwhile, even if it panics) has nothing to
    // restore and must not repeat this work per loop.
    mob_loop.ended = true;
    if mob_loop.who & REPORT == 0 {
        return;
    }
    let batch = COSTS.with(|c| std::mem::take(&mut c.borrow_mut()[0]));
    if batch.is_empty() {
        return;
    }
    let mut global = GLOBAL_COSTS.lock().unwrap_or_else(|e| e.into_inner());
    if mob_loop.report_epoch != REPORT_EPOCH.load(Ordering::Relaxed) {
        return;
    }
    merge_totals(&mut global, batch);
}

/// The global report sums sampled since the last call (or the last
/// enable), costliest first; clears them. The consumer is
/// `horizon-report`'s finalize in dedicated.rs.
pub(crate) fn take_global_report() -> Vec<MobCost> {
    // Take under the lock, sort after it: the guard temporary in
    // the `let` drops at the end of that statement, while the
    // same temporary nested in the `sorted(...)` call would live
    // across the whole flatten and sort, blocking the mob loops'
    // flushes and the next enable on work that only touches the
    // sums already taken out.
    let costs = std::mem::take(&mut *GLOBAL_COSTS.lock().unwrap_or_else(|e| e.into_inner()));
    sorted(costs)
}

/// What sampling one mob costs on this machine, in nanoseconds: the report's own overhead.
pub(crate) fn sample_cost_nanos() -> f64 {
    const N: u32 = 20_000;
    let was = SAMPLING.with(Cell::get);
    let kept = COSTS.with(|c| std::mem::take(&mut c.borrow_mut()[0]));
    SAMPLING.with(|s| s.set(REPORT));
    let timer = Instant::now();
    for _ in 0..N {
        if let Some(started) = start() {
            add_kind("calibration", "calibration", started);
        }
    }
    let per = timer.elapsed().as_nanos() as f64 / f64::from(N);
    SAMPLING.with(|s| s.set(was));
    COSTS.with(|c| c.borrow_mut()[0] = kept);
    per
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(dim: &'static str, id: &str, started: Instant) {
        add_kind(dim, id, started);
    }

    /// Mobs add up by level and type, only on sampled ticks; taking them clears them.
    #[test]
    fn costs_add_up_by_level_and_type_while_sampling() {
        let (zombie, cow) = ("minecraft:zombie", "minecraft:cow");
        set_sampling(false);
        assert!(start().is_none(), "nothing is timed while off");
        set_sampling(true);
        for _ in 0..3 {
            let t = start().expect("sampled");
            std::thread::sleep(std::time::Duration::from_millis(1));
            add("minecraft:overworld", zombie, t);
        }
        add("minecraft:overworld", cow, Instant::now());
        add("minecraft:the_nether", zombie, Instant::now());
        set_sampling(false);
        let costs = take();
        assert_eq!(costs.len(), 3, "{costs:?}");
        assert_eq!(costs[0].kind, "minecraft:zombie");
        assert_eq!(costs[0].dimension, "minecraft:overworld");
        assert_eq!(costs[0].mob_ticks, 3);
        assert!(costs[0].nanos >= 3_000_000, "{}", costs[0].nanos);
        let nether = costs
            .iter()
            .find(|c| c.dimension == "minecraft:the_nether")
            .unwrap();
        assert_eq!(
            (nether.kind.as_str(), nether.mob_ticks),
            ("minecraft:zombie", 1)
        );
        assert!(take().is_empty());
    }

    /// Level sums are found by name, not by which static holds it:
    /// the same level name from two different `&'static str`s (the
    /// dimension table's and a caller's literal) is one level with
    /// one row per type, not two levels that happen to spell alike.
    #[test]
    fn the_same_level_name_from_two_statics_is_one_level() {
        let dim_a: &'static str = Box::leak(
            "minecraft:tick_profile_dim_probe"
                .to_owned()
                .into_boxed_str(),
        );
        let dim_b: &'static str = Box::leak(
            "minecraft:tick_profile_dim_probe"
                .to_owned()
                .into_boxed_str(),
        );
        assert_ne!(dim_a.as_ptr(), dim_b.as_ptr(), "distinct statics");
        set_sampling(false);
        let _ = take();
        set_sampling(true);
        add(dim_a, "minecraft:zombie", Instant::now());
        add(dim_b, "minecraft:zombie", Instant::now());
        add(dim_b, "minecraft:cow", Instant::now());
        set_sampling(false);
        let costs = take();
        assert_eq!(costs.len(), 2, "{costs:?}");
        assert!(
            costs.iter().all(|c| c.dimension == dim_a),
            "one level, not two spelled alike: {costs:?}"
        );
        let zombie = costs
            .iter()
            .find(|c| c.kind == "minecraft:zombie")
            .unwrap();
        assert_eq!(zombie.mob_ticks, 2, "both statics credited one level");
    }

    /// A mod's sampling is kept apart from the report's: each takes only its own, and turning
    /// the mod's off drops what it had.
    #[test]
    fn a_mods_sampling_is_apart_from_the_reports() {
        let pig = "minecraft:pig";
        set_sampling(false);
        set_mod_sampling(true);
        add(
            "minecraft:overworld",
            pig,
            start().expect("sampled for the mod"),
        );
        assert!(take().is_empty(), "the report sampled nothing");
        set_sampling(true);
        add("minecraft:overworld", pig, Instant::now());
        set_sampling(false);
        assert_eq!(take().len(), 1);
        let costs = take_mod();
        assert_eq!(costs.len(), 1);
        assert_eq!(
            (costs[0].kind.as_str(), costs[0].mob_ticks),
            ("minecraft:pig", 2)
        );
        add("minecraft:overworld", pig, Instant::now());
        set_mod_sampling(false);
        assert!(take_mod().is_empty());
        assert!(start().is_none());
    }

    /// A helper thread running part of the mob loop samples for whoever samples on the thread
    /// it helps, and its sums join that thread's.
    #[test]
    fn a_helper_threads_samples_join_the_server_threads() {
        let zombie = "minecraft:zombie";
        set_sampling(true);
        add("minecraft:overworld", zombie, Instant::now());
        let who = sampling();
        let helped = std::thread::spawn(move || {
            begin_helper(who);
            for _ in 0..2 {
                add("minecraft:overworld", zombie, start().expect("sampled"));
            }
            let sums = end_helper();
            assert!(start().is_none(), "the helper stops sampling");
            sums
        })
        .join()
        .unwrap();
        merge(helped);
        set_sampling(false);
        let costs = take();
        assert_eq!(costs.len(), 1, "{costs:?}");
        assert_eq!(costs[0].mob_ticks, 3);
    }

    /// Many mobs of one type over several ticks, some ticked on helper threads and merged back,
    /// make one row for the type in each level, with every tick counted.
    #[test]
    fn one_row_per_type_however_many_mobs_and_threads() {
        let who = {
            set_sampling(true);
            sampling()
        };
        let chicken = "minecraft:chicken";
        let mut helpers = Vec::new();
        for _ in 0..4 {
            // A sampled server tick: mobs on this thread, mobs on two helpers.
            for _ in 0..5 {
                add("minecraft:overworld", chicken, start().unwrap());
            }
            add("minecraft:the_nether", chicken, Instant::now());
            add("minecraft:overworld", "minecraft:bee", Instant::now());
            for _ in 0..2 {
                helpers.push(
                    std::thread::spawn(move || {
                        begin_helper(who);
                        for _ in 0..3 {
                            add("minecraft:overworld", chicken, start().unwrap());
                        }
                        end_helper()
                    })
                    .join()
                    .unwrap(),
                );
            }
            for sums in helpers.drain(..) {
                merge(sums);
            }
        }
        set_sampling(false);
        let costs = take();
        let ticks = |dim: &str, kind: &str| {
            let rows: Vec<_> = costs
                .iter()
                .filter(|c| c.dimension == dim && c.kind == kind)
                .collect();
            assert_eq!(rows.len(), 1, "{costs:?}");
            rows[0].mob_ticks
        };
        assert_eq!(ticks("minecraft:overworld", chicken), 4 * (5 + 2 * 3));
        assert_eq!(ticks("minecraft:the_nether", chicken), 4);
        assert_eq!(ticks("minecraft:overworld", "minecraft:bee"), 4);
        assert_eq!(costs.len(), 3, "{costs:?}");
    }

    /// The profiler session samples apart from the report and the mod: each set keeps its own sums.
    #[test]
    fn the_session_samples_apart_from_the_other_two() {
        set_session_sampling(true);
        add("minecraft:overworld", "minecraft:cow", Instant::now());
        assert!(take().is_empty() && take_mod().is_empty());
        set_session_sampling(false);
        assert!(take_session().is_empty(), "off drops what was sampled");
        set_session_sampling(true);
        add("minecraft:overworld", "minecraft:cow", Instant::now());
        add("minecraft:the_nether", "minecraft:cow", Instant::now());
        let costs = take_session();
        set_session_sampling(false);
        assert_eq!(costs.len(), 2, "{costs:?}");
        assert!(
            costs
                .iter()
                .all(|c| c.kind == "minecraft:cow" && c.mob_ticks == 1)
        );
        assert!(take_session().is_empty(), "taking clears");
    }

    /// Spans stay on while anyone wants them.
    #[test]
    fn spans_stay_on_while_anyone_wants_them() {
        // Only the mod's bit: other tests may want them as the report meanwhile.
        want_spans(SPANS_MOD, true);
        assert!(horizon_client::spans::enabled());
        assert_ne!(SPAN_USERS.load(Ordering::Relaxed) & SPANS_MOD, 0);
        want_spans(SPANS_MOD, false);
        assert_eq!(SPAN_USERS.load(Ordering::Relaxed) & SPANS_MOD, 0);
    }

    /// While spans are wanted the mob loop and its helpers enter
    /// the sampler's mob-loop span (the switch's consumer), even on
    /// a step the report does not sample. Only this test drives
    /// `SPANS_SPIKES`, so no parallel test can switch it off under
    /// the assertions.
    #[test]
    fn mob_loop_and_helper_enter_the_span_while_wanted() {
        want_spans(SPANS_SPIKES, true);
        // Tick 1 is never a sampled report step (SAMPLE_EVERY).
        let mob_loop = begin_mob_loop(1);
        assert!(mob_loop.span_previous.is_some(), "loop enters the span");
        // The production caller only calls `begin_helper` off its
        // `who == 0` fast path, so wanted spans must keep `who`
        // nonzero on this unsampled step or the rayon helpers
        // would never enter the span.
        assert_ne!(mob_loop.who() & SPAN_HELPERS, 0, "helpers leave fast path");
        begin_helper(mob_loop.who());
        assert_eq!(sampling() & SPAN_HELPERS, 0, "span bit credits no sums");
        assert!(
            HELPER_SAVED.with(|s| s
                .borrow()
                .last()
                .is_some_and(|saved| saved.3.is_some())),
            "helper enters the span"
        );
        let _ = end_helper();
        end_mob_loop(mob_loop);
        want_spans(SPANS_SPIKES, false);
        // Nobody may want spans now — but a parallel test might, so
        // only assert the off path when the switch really is off.
        let mob_loop = begin_mob_loop(1);
        if !horizon_client::spans::enabled() {
            assert!(mob_loop.span_previous.is_none(), "no span while unwanted");
        }
        end_mob_loop(mob_loop);
    }

    /// The Bedrock entry points sample by dimension id, and with sampling
    /// off they set no sampler context and record nothing.
    #[test]
    fn bedrock_mob_id_entry_points_sample_by_dimension() {
        set_sampling(false);
        let tick = start_mob_id("minecraft:zombie");
        assert!(tick.sampled.is_none(), "nothing is timed while off");
        assert_eq!(
            tick.entity_set,
            horizon_threads::work::sampling(),
            "entity context only while a sampler session runs"
        );
        end_mob_id(0, "minecraft:zombie", tick);
        assert!(take().is_empty());
        set_sampling(true);
        let tick = start_mob_id("minecraft:zombie");
        assert!(tick.sampled.is_some());
        end_mob_id(1, "minecraft:zombie", tick);
        end_mob_id(2, "minecraft:cow", start_mob_id("minecraft:cow"));
        set_sampling(false);
        let costs = take();
        assert_eq!(costs.len(), 2, "{costs:?}");
        assert!(costs.iter().any(|c| {
            c.dimension == "minecraft:the_nether"
                && c.kind == "minecraft:zombie"
                && c.mob_ticks == 1
        }));
        assert!(costs.iter().any(|c| {
            c.dimension == "minecraft:the_end" && c.kind == "minecraft:cow" && c.mob_ticks == 1
        }));
    }

    /// A tick is credited to whoever sampled when it began: toggling
    /// report off and mod on mid-tick neither drops it nor credits the mod.
    #[test]
    fn a_tick_is_credited_to_whoever_sampled_at_its_start() {
        set_sampling(true);
        let tick = start_mob_id("minecraft:zombie");
        set_sampling(false);
        set_mod_sampling(true);
        end_mob_id(0, "minecraft:zombie", tick);
        assert!(take_mod().is_empty(), "the mod was not sampling at start");
        set_mod_sampling(false);
        let costs = take();
        assert_eq!(costs.len(), 1, "{costs:?}");
        assert_eq!(
            (costs[0].kind.as_str(), costs[0].mob_ticks),
            ("minecraft:zombie", 1)
        );
    }

    /// A rider ticking inside its mount restores the mount's sampler
    /// context when it ends instead of clearing it, an out-of-order end
    /// leaves the innermost tick's context, and a tick dropped unended
    /// (panic/early return) restores it too.
    #[test]
    fn nested_and_dropped_ticks_restore_the_entity_context() {
        let (mount, rider) = (11, 22);
        push_entity(mount);
        push_entity(rider);
        assert_eq!(pop_entity(rider), mount, "rider end restores the mount");
        push_entity(rider);
        assert_eq!(pop_entity(mount), rider, "out-of-order end keeps rider");
        assert_eq!(pop_entity(rider), 0);
        push_entity(mount);
        drop(MobIdTick {
            sampled: None,
            entity_set: true,
            entity_id: mount,
            thread_bound: PhantomData,
        });
        assert!(
            ENTITY_STACK.with(|s| s.borrow().is_empty()),
            "dropped unended tick pops its context"
        );
    }

    /// A mob loop and a mob tick own thread-local state (sampling
    /// bits, report batch, entity stack, span), so neither may
    /// move to another thread to end or drop there; the helper
    /// sums are the one thing that crosses threads, and stay
    /// `Send` for the merge back on the loop thread.
    #[test]
    fn loops_and_ticks_stay_on_their_thread_but_sums_cross() {
        // `assert_not_send` by ambiguity: if `T: Send`, both
        // impls apply and the call does not compile.
        trait AmbiguousIfSend<A> {
            fn check() {}
        }
        impl<T: ?Sized> AmbiguousIfSend<()> for T {}
        impl<T: ?Sized + Send> AmbiguousIfSend<u8> for T {}
        fn assert_not_send<T: ?Sized>() {
            <T as AmbiguousIfSend<_>>::check()
        }
        fn assert_send<T: Send>() {}
        assert_not_send::<MobLoop>();
        assert_not_send::<MobIdTick>();
        assert_send::<Sums>();
    }

    /// Turning the mod's/session's sampling off drops its sums for
    /// good: a tick in flight at the drop, and helper sums merged
    /// after it, do not resurrect them — not even once sampling is
    /// back on, whose sums are a new session's.
    #[test]
    fn dropping_mod_or_session_discards_in_flight_and_helper_sums() {
        set_mod_sampling(true);
        let tick = start_mob_id("minecraft:zombie");
        set_mod_sampling(false);
        end_mob_id(0, "minecraft:zombie", tick);
        assert!(take_mod().is_empty(), "in-flight tick resurrects the drop");

        set_session_sampling(true);
        let tick = start_mob_id("minecraft:cow");
        set_session_sampling(false);
        set_session_sampling(true);
        end_mob_id(0, "minecraft:cow", tick);
        assert!(
            take_session().is_empty(),
            "dropped session's tick lands in the new session"
        );
        set_session_sampling(false);

        // Helper sums sampled for the mod before its drop merge to nothing.
        set_mod_sampling(true);
        let who = sampling();
        let helped = std::thread::spawn(move || {
            begin_helper(who);
            end_mob_id(0, "minecraft:pig", start_mob_id("minecraft:pig"));
            end_helper()
        })
        .join()
        .unwrap();
        set_mod_sampling(false);
        merge(helped);
        assert!(take_mod().is_empty(), "helper sums resurrect the drop");

        // A tick that begins and ends under the current generation is
        // kept. Retried: the drop generations are global, so a parallel
        // test dropping the mod mid-attempt discards that attempt too.
        set_mod_sampling(true);
        let mut kept = Vec::new();
        for _ in 0..50 {
            end_mob_id(0, "minecraft:bee", start_mob_id("minecraft:bee"));
            kept = take_mod();
            if !kept.is_empty() {
                break;
            }
        }
        set_mod_sampling(false);
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!(kept[0].kind, "minecraft:bee");
    }

    /// A drop from another thread (the controlling thread is not the
    /// mob loop's) also drops sums already merged on this thread:
    /// taking them yields nothing, and the next session's sums do not
    /// mix with the dropped one's. Parallel tests dropping the sets
    /// only make the sums staler, so the empty takes hold regardless;
    /// the kept bee retries past a parallel drop.
    #[test]
    fn a_foreign_drop_discards_already_merged_sums() {
        let mut kept = Vec::new();
        for _ in 0..50 {
            set_mod_sampling(true);
            end_mob_id(0, "minecraft:pig", start_mob_id("minecraft:pig"));
            std::thread::spawn(|| set_mod_sampling(false))
                .join()
                .unwrap();
            assert!(
                take_mod().is_empty(),
                "pre-merged sums resurrect a foreign drop"
            );
            set_mod_sampling(true);
            end_mob_id(0, "minecraft:bee", start_mob_id("minecraft:bee"));
            kept = take_mod();
            if kept.iter().any(|c| c.kind == "minecraft:bee") {
                break;
            }
        }
        set_mod_sampling(false);
        assert!(
            kept.iter().any(|c| c.kind == "minecraft:bee" && c.mob_ticks == 1),
            "{kept:?}"
        );
        assert!(
            kept.iter().all(|c| c.kind != "minecraft:pig"),
            "dropped session mixed into the next: {kept:?}"
        );

        set_session_sampling(true);
        end_mob_id(0, "minecraft:cow", start_mob_id("minecraft:cow"));
        std::thread::spawn(|| set_session_sampling(false))
            .join()
            .unwrap();
        assert!(
            take_session().is_empty(),
            "pre-merged session sums resurrect a foreign drop"
        );
        set_session_sampling(false);
    }

    /// A tick that only begins after a foreign drop does not
    /// resurrect the set either: the off ran on the controlling
    /// thread and could not clear this thread's sampling bit, so
    /// the tick starts under the stale bit with the drop's new
    /// generation, which the generation check alone would credit.
    /// The helper path under the same stale bit (a loop's `who`
    /// snapshot from before the drop) is gated the same way.
    /// Retried: a parallel test turning the set back on inside the
    /// off window legitimately credits that attempt's ticks.
    #[test]
    fn a_tick_after_a_foreign_drop_does_not_resurrect_the_set() {
        for (set_set, take_set, bit, label) in [
            (
                set_mod_sampling as fn(bool),
                take_mod as fn() -> Vec<MobCost>,
                MOD,
                "mod",
            ),
            (
                set_session_sampling as fn(bool),
                take_session as fn() -> Vec<MobCost>,
                SESSION,
                "session",
            ),
        ] {
            let mut absent = false;
            for attempt in 0..50 {
                let kind = format!("minecraft:tick_profile_after_drop_{label}_{attempt}");
                let helped_kind =
                    format!("minecraft:tick_profile_after_drop_helped_{label}_{attempt}");
                set_set(true);
                std::thread::spawn(move || set_set(false))
                    .join()
                    .unwrap();
                // This thread's bit still carries the set: the
                // foreign off could not clear it.
                assert_ne!(sampling() & bit, 0, "the stale bit is the setup");
                end_mob_id(0, &kind, start_mob_id(&kind));
                begin_helper(bit);
                end_mob_id(0, &helped_kind, start_mob_id(&helped_kind));
                merge(end_helper());
                absent = take_set()
                    .iter()
                    .all(|c| c.kind != kind && c.kind != helped_kind);
                if absent {
                    break;
                }
            }
            set_set(false);
            assert!(
                absent,
                "a tick after a foreign {label} drop resurrects the set"
            );
        }
    }

    /// The Bedrock bridge: a report enabled on one thread samples the
    /// mob loop on another (one tick step in `SAMPLE_EVERY`, helpers
    /// merged back), and the sums drain from the global sink. Unique
    /// kind id: the bridge is process-global, other tests may record
    /// a report meanwhile.
    #[test]
    fn global_report_bridge_samples_the_mob_loop() {
        let kind = "minecraft:tick_profile_bridge_probe";
        set_global_report_sampling(true);
        // Unsampled steps time nothing.
        let mob_loop = begin_mob_loop(1);
        assert_eq!(mob_loop.who() & REPORT, 0);
        end_mob_id(0, kind, start_mob_id(kind));
        end_mob_loop(mob_loop);
        // A sampled step: this thread's mob plus a helper's.
        let mob_loop = begin_mob_loop(SAMPLE_EVERY as u64);
        assert_ne!(mob_loop.who() & REPORT, 0);
        end_mob_id(0, kind, start_mob_id(kind));
        let who = mob_loop.who();
        let helped = std::thread::spawn(move || {
            begin_helper(who);
            end_mob_id(1, kind, start_mob_id(kind));
            end_helper()
        })
        .join()
        .unwrap();
        merge(helped);
        end_mob_loop(mob_loop);
        set_global_report_sampling(false);
        let costs: Vec<_> = take_global_report()
            .into_iter()
            .filter(|c| c.kind == kind)
            .collect();
        assert_eq!(costs.len(), 2, "{costs:?}");
        assert!(costs.iter().all(|c| c.mob_ticks == 1), "{costs:?}");
        assert!(costs.iter().any(|c| c.dimension == "minecraft:the_nether"));
        // Off: the loop samples nothing and the sink stays empty.
        let mob_loop = begin_mob_loop(0);
        assert_eq!(mob_loop.who() & REPORT, 0);
        end_mob_loop(mob_loop);
        assert!(
            take_global_report().iter().all(|c| c.kind != kind),
            "off must not sample"
        );
    }

    /// A helper batch on the mob loop's own thread (rayon
    /// participation) restores the outer sampling and sums instead
    /// of destroying them, and nested batches restore in order.
    #[test]
    fn a_helper_batch_restores_the_outer_state() {
        set_sampling(true);
        add("minecraft:overworld", "minecraft:cow", Instant::now());
        begin_helper(REPORT);
        add("minecraft:overworld", "minecraft:pig", Instant::now());
        begin_helper(REPORT);
        add("minecraft:overworld", "minecraft:bee", Instant::now());
        let inner = end_helper();
        assert_eq!(sampling(), REPORT, "inner end restores the outer batch");
        merge(inner);
        let outer = end_helper();
        assert_eq!(sampling(), REPORT, "outer end restores the loop thread");
        merge(outer);
        set_sampling(false);
        let costs = take();
        assert_eq!(costs.len(), 3, "{costs:?}");
        assert!(costs.iter().all(|c| c.mob_ticks == 1), "{costs:?}");
    }

    /// Nested helper batches carrying the span bit (the unsampled
    /// recording step's helpers) save and restore in order, span
    /// entry included: entering the span while the saved-state
    /// stack is borrowed for the batch must not disturb the outer
    /// batch's saved state or the sums outside both.
    #[test]
    fn nested_span_helper_batches_restore_in_order() {
        // Normalize: unwind and drain anything an earlier test on
        // this thread leaked, so the depths below are this test's.
        end_mob_loop(begin_mob_loop(1));
        let _ = take();
        set_sampling(true);
        add("minecraft:overworld", "minecraft:cow", Instant::now());
        begin_helper(REPORT | SPAN_HELPERS);
        assert_eq!(sampling(), REPORT, "span bit credits no set");
        add("minecraft:overworld", "minecraft:pig", Instant::now());
        begin_helper(REPORT | SPAN_HELPERS);
        assert_eq!(
            HELPER_SAVED.with(|s| s.borrow().len()),
            2,
            "both batches saved their outer state"
        );
        add("minecraft:overworld", "minecraft:bee", Instant::now());
        merge(end_helper());
        assert_eq!(sampling(), REPORT, "inner end restores the outer batch");
        merge(end_helper());
        assert!(
            HELPER_SAVED.with(|s| s.borrow().is_empty()),
            "both batches unwound"
        );
        assert_eq!(sampling(), REPORT, "outer end restores the loop thread");
        set_sampling(false);
        let costs = take();
        assert_eq!(costs.len(), 3, "{costs:?}");
        assert!(costs.iter().all(|c| c.mob_ticks == 1), "{costs:?}");
    }

    /// An unpaired `end_helper` (before any batch, or a second end
    /// after a paired one) returns empty sums and steals nothing:
    /// the outer sampling stays on and the outer sums stay put,
    /// instead of being taken as if they were a helper batch's.
    #[test]
    fn an_unpaired_end_helper_steals_nothing() {
        // Normalize: unwind anything an earlier test on this thread
        // leaked, so the first end below really is unpaired.
        end_mob_loop(begin_mob_loop(1));
        set_sampling(true);
        add("minecraft:overworld", "minecraft:cow", Instant::now());
        let stray = end_helper();
        assert!(
            stray.totals.iter().all(|totals| totals.is_empty()),
            "an unpaired end returned the outer sums"
        );
        assert_ne!(sampling() & REPORT, 0, "outer sampling cleared");
        begin_helper(REPORT);
        add("minecraft:overworld", "minecraft:pig", Instant::now());
        merge(end_helper());
        let stray = end_helper();
        assert!(
            stray.totals.iter().all(|totals| totals.is_empty()),
            "a double end returned the merged outer sums"
        );
        assert_ne!(sampling() & REPORT, 0, "outer sampling cleared");
        set_sampling(false);
        let costs = take();
        assert_eq!(costs.len(), 2, "{costs:?}");
        assert!(costs.iter().all(|c| c.mob_ticks == 1), "{costs:?}");
    }

    /// The mob loop carries the mod bit set on its thread through an
    /// unsampled step (helpers included) and leaves it set after,
    /// instead of clobbering the mod's sampling and sums; the report
    /// set is not credited. Unique kind: the drop generations are
    /// global, so retry past a parallel test's drop.
    #[test]
    fn the_mob_loop_carries_the_mod_bit_through() {
        let kind = "minecraft:tick_profile_mod_probe";
        let mut kept = Vec::new();
        for _ in 0..50 {
            set_mod_sampling(true);
            // Tick 1 is never a sampled report step (SAMPLE_EVERY).
            let mob_loop = begin_mob_loop(1);
            assert_ne!(mob_loop.who() & MOD, 0, "mod bit rides the loop");
            assert_eq!(mob_loop.who() & REPORT, 0);
            end_mob_id(0, kind, start_mob_id(kind));
            let who = mob_loop.who();
            let helped = std::thread::spawn(move || {
                begin_helper(who);
                end_mob_id(0, kind, start_mob_id(kind));
                end_helper()
            })
            .join()
            .unwrap();
            merge(helped);
            end_mob_loop(mob_loop);
            assert_ne!(sampling() & MOD, 0, "mod bit survives the loop");
            kept = take_mod();
            if kept.iter().any(|c| c.kind == kind && c.mob_ticks == 2) {
                break;
            }
        }
        set_mod_sampling(false);
        assert!(
            kept.iter().any(|c| c.kind == kind && c.mob_ticks == 2),
            "{kept:?}"
        );
        assert!(
            take().iter().all(|c| c.kind != kind),
            "the report set was not credited"
        );
    }

    /// A tick that began before a helper batch is credited to
    /// whoever sampled at its start, so a report-only batch can
    /// hold the mod's sums; merging it must not discard them as
    /// stale merely because the helper never sampled for the mod
    /// (its begin generation for that set is the unsampled 0,
    /// while the real drop generation is nonzero after any drop).
    /// Retried: the drop generations are global, so a parallel
    /// test dropping the mod mid-attempt discards that attempt.
    #[test]
    fn a_tick_crossing_into_a_helper_batch_keeps_its_set() {
        let kind = "minecraft:tick_profile_crossing_probe";
        // Guarantee a nonzero mod drop generation, so the unsampled
        // sentinel cannot accidentally compare equal to it.
        set_mod_sampling(false);
        let mut kept = Vec::new();
        for _ in 0..50 {
            set_sampling(true);
            set_mod_sampling(true);
            let tick = start_mob_id(kind);
            begin_helper(REPORT);
            end_mob_id(0, kind, tick);
            merge(end_helper());
            set_sampling(false);
            let report = take();
            assert!(
                report
                    .iter()
                    .any(|c| c.kind == kind && c.mob_ticks == 1),
                "report sums merge: {report:?}"
            );
            kept = take_mod();
            if kept.iter().any(|c| c.kind == kind && c.mob_ticks == 1) {
                break;
            }
        }
        set_mod_sampling(false);
        assert!(
            kept.iter().any(|c| c.kind == kind && c.mob_ticks == 1),
            "mod sums landed in the batch but were discarded: {kept:?}"
        );
    }

    /// A helper batch leaked by a panicking mob tick (its
    /// `end_helper` never ran) does not stick to the thread: the
    /// next mob loop unwinds it, restoring the outer sums it saved
    /// and discarding the leaked batch's, and dropping a loop with
    /// a batch leaked inside it does the same.
    #[test]
    fn a_panicked_helper_batch_is_healed_by_the_next_mob_loop() {
        set_sampling(true);
        add("minecraft:overworld", "minecraft:cow", Instant::now());
        let panicked = std::panic::catch_unwind(|| {
            begin_helper(REPORT);
            add("minecraft:overworld", "minecraft:pig", Instant::now());
            panic!("mob tick panics inside its helper batch");
        });
        assert!(panicked.is_err());
        assert_eq!(
            HELPER_SAVED.with(|s| s.borrow().len()),
            1,
            "the batch leaked: end_helper never ran"
        );
        // Tick 1 is never a sampled report step (SAMPLE_EVERY), so
        // the loop itself neither clears nor flushes report sums:
        // what `take` returns is exactly what the heal restored.
        let mob_loop = begin_mob_loop(1);
        assert!(
            HELPER_SAVED.with(|s| s.borrow().is_empty()),
            "the loop unwound the leaked batch"
        );
        end_mob_loop(mob_loop);
        set_sampling(false);
        let costs = take();
        assert_eq!(costs.len(), 1, "{costs:?}");
        assert_eq!(
            (costs[0].kind.as_str(), costs[0].mob_ticks),
            ("minecraft:cow", 1),
            "outer sums restored, leaked batch sums discarded"
        );

        // Leaked inside a loop and dropped with it unended.
        let mob_loop = begin_mob_loop(1);
        begin_helper(REPORT);
        drop(mob_loop);
        assert!(
            HELPER_SAVED.with(|s| s.borrow().is_empty()),
            "dropping the loop unwound the leaked batch"
        );
        assert_eq!(sampling() & REPORT, 0, "no sampling bit sticks");
    }

    /// Nested leaked batches where only the inner one entered the
    /// mob-loop span (the outer carried no `SPAN_HELPERS` bit):
    /// healing must leave the inner batch's span too, not just the
    /// outer batch's `None`, or the sampler keeps blaming the mob
    /// loop for whatever the thread does next.
    #[test]
    fn nested_leaked_helpers_do_not_stick_the_inner_span() {
        // The span active before the leak, probed by entering a
        // helper batch: it records the span it replaced.
        begin_helper(SPAN_HELPERS);
        let before = HELPER_SAVED.with(|s| s.borrow().last().unwrap().3);
        let _ = end_helper();
        let panicked = std::panic::catch_unwind(|| {
            begin_helper(REPORT);
            begin_helper(SPAN_HELPERS);
            panic!("mob tick panics inside nested helper batches");
        });
        assert!(panicked.is_err());
        assert_eq!(
            HELPER_SAVED.with(|s| s.borrow().len()),
            2,
            "both batches leaked: end_helper never ran"
        );
        // The next mob loop heals the leak (its own span entry, if
        // spans are wanted meanwhile, leaves symmetrically).
        end_mob_loop(begin_mob_loop(1));
        assert!(
            HELPER_SAVED.with(|s| s.borrow().is_empty()),
            "the loop unwound the leaked batches"
        );
        begin_helper(SPAN_HELPERS);
        let after = HELPER_SAVED.with(|s| s.borrow().last().unwrap().3);
        let _ = end_helper();
        assert_eq!(
            after, before,
            "the inner leaked batch's span sticks to the thread"
        );
    }

    /// Healing with no leaked batch (every ordinary loop begin and
    /// end) keeps the saved-state stack's capacity, so the next
    /// helper batch on this thread does not reallocate it per tick.
    #[test]
    fn healing_an_empty_helper_stack_keeps_its_capacity() {
        // Normalize: unwind anything an earlier test on this thread
        // leaked, then grow the stack with one ordinary batch.
        end_mob_loop(begin_mob_loop(1));
        begin_helper(REPORT);
        let _ = end_helper();
        let capacity = HELPER_SAVED.with(|s| s.borrow().capacity());
        assert!(capacity > 0, "the batch grew the stack");
        // Begin and end heal; the ended loop's drop touches nothing.
        end_mob_loop(begin_mob_loop(1));
        assert_eq!(
            HELPER_SAVED.with(|s| s.borrow().capacity()),
            capacity,
            "an empty heal stole the stack's capacity"
        );
    }

    /// Merging an empty batch (every unsampled span/entity-context
    /// helper) or a report-only one (every sampled production helper)
    /// skips the mod/session generation loads, without changing what
    /// the generations mean: current mod sums survive an empty merge,
    /// and mod sums dropped from another thread still do not mix into
    /// the next session just because a report-only merge landed while
    /// they sat stale on this thread. Retried: the drop generations
    /// are global, so a parallel test dropping the mod mid-attempt
    /// discards that attempt too.
    #[test]
    fn merging_empty_or_report_only_sums_keeps_epoch_semantics() {
        let kind = "minecraft:tick_profile_empty_merge_probe";
        let mut kept = Vec::new();
        for _ in 0..50 {
            set_mod_sampling(true);
            end_mob_id(0, kind, start_mob_id(kind));
            merge(Sums {
                totals: Default::default(),
                epochs: drop_epochs(MOD | SESSION),
            });
            kept = take_mod();
            if kept.iter().any(|c| c.kind == kind && c.mob_ticks == 1) {
                break;
            }
        }
        set_mod_sampling(false);
        assert!(
            kept.iter().any(|c| c.kind == kind && c.mob_ticks == 1),
            "an empty merge ate current mod sums: {kept:?}"
        );

        let (pig, cow, bee) = (
            "minecraft:tick_profile_stale_pig_probe",
            "minecraft:tick_profile_report_cow_probe",
            "minecraft:tick_profile_next_bee_probe",
        );
        let mut kept = Vec::new();
        for _ in 0..50 {
            set_mod_sampling(true);
            end_mob_id(0, pig, start_mob_id(pig));
            std::thread::spawn(|| set_mod_sampling(false))
                .join()
                .unwrap();
            begin_helper(REPORT);
            end_mob_id(0, cow, start_mob_id(cow));
            merge(end_helper());
            assert!(
                take().iter().any(|c| c.kind == cow && c.mob_ticks == 1),
                "the report-only batch still merges"
            );
            assert!(
                take_mod().iter().all(|c| c.kind != pig),
                "dropped mod sums resurrect through a report-only merge"
            );
            set_mod_sampling(true);
            end_mob_id(0, bee, start_mob_id(bee));
            kept = take_mod();
            if kept.iter().any(|c| c.kind == bee && c.mob_ticks == 1) {
                break;
            }
        }
        set_mod_sampling(false);
        assert!(
            kept.iter().any(|c| c.kind == bee && c.mob_ticks == 1),
            "{kept:?}"
        );
        assert!(
            kept.iter().all(|c| c.kind != pig),
            "dropped session mixed into the next: {kept:?}"
        );
    }

    /// A helper batch leaked inside a sampled loop (its tick's
    /// panic was caught, so the loop still ends normally) is healed
    /// by `end_mob_loop` before it flushes: the loop's own sums
    /// reach the global sink, the leaked batch's do not, and the
    /// thread's span is the one from before the loop, not the
    /// loop's re-entered by a heal running only in the drop, after
    /// the flush and the loop's span leave. Only this test drives
    /// `SPANS_SESSION`, so no parallel test can switch spans off
    /// under it; the flush retries past a parallel report enable
    /// clearing the sink or moving the generation mid-attempt
    /// (unique kinds per attempt, so a wiped attempt cannot pass
    /// on an earlier one's sums).
    #[test]
    fn ending_a_loop_heals_a_helper_leaked_inside_it() {
        want_spans(SPANS_SESSION, true);
        set(MOD | SESSION, false);
        let mut flushed: Vec<MobCost> = Vec::new();
        let mut span_restored = false;
        let mut leaked_flushed = false;
        for attempt in 0..20 {
            let outer = format!("minecraft:tick_profile_end_heal_outer_{attempt}");
            let leaked = format!("minecraft:tick_profile_end_heal_leaked_{attempt}");
            // The span active before the loop, probed by entering a
            // helper batch: it records the span it replaced.
            begin_helper(SPAN_HELPERS);
            let before = HELPER_SAVED.with(|s| s.borrow().last().unwrap().3);
            let _ = end_helper();
            set_global_report_sampling(true);
            let mob_loop = begin_mob_loop(0);
            end_mob_id(0, &outer, start_mob_id(&outer));
            begin_helper(REPORT | SPAN_HELPERS);
            end_mob_id(0, &leaked, start_mob_id(&leaked));
            // The batch leaked: `end_helper` never runs.
            end_mob_loop(mob_loop);
            set_global_report_sampling(false);
            let costs = take_global_report();
            begin_helper(SPAN_HELPERS);
            let after = HELPER_SAVED.with(|s| s.borrow().last().unwrap().3);
            let _ = end_helper();
            span_restored = after == before;
            leaked_flushed = costs.iter().any(|c| c.kind == leaked);
            flushed = costs
                .into_iter()
                .filter(|c| c.kind == outer)
                .collect();
            if leaked_flushed || !flushed.is_empty() {
                break;
            }
        }
        want_spans(SPANS_SESSION, false);
        let _ = take();
        assert!(
            span_restored,
            "the loop's span sticks to the thread after it ends"
        );
        assert!(
            !leaked_flushed,
            "the leaked batch's sums reached the report"
        );
        assert_eq!(flushed.len(), 1, "{flushed:?}");
        assert_eq!(flushed[0].mob_ticks, 1, "{flushed:?}");
    }

    /// A report-only helper batch merged while a mod set is live
    /// credits the report and leaves the mod's sums (and the
    /// generations they accumulated under) untouched: the merge's
    /// report-only path skips the generation bookkeeping, so it
    /// must neither clear nor strand the mod set.
    #[test]
    fn a_report_only_merge_leaves_a_live_mod_set_alone() {
        let kind = "minecraft:tick_profile_report_merge_probe";
        set_sampling(false);
        set_mod_sampling(true);
        add("minecraft:overworld", kind, Instant::now());
        begin_helper(REPORT);
        add("minecraft:overworld", kind, Instant::now());
        let sums = end_helper();
        merge(sums);
        let report: Vec<_> = take()
            .into_iter()
            .filter(|c| c.kind == kind)
            .collect();
        assert_eq!(report.len(), 1, "{report:?}");
        assert_eq!(report[0].mob_ticks, 1, "{report:?}");
        let mods: Vec<_> = take_mod()
            .into_iter()
            .filter(|c| c.kind == kind)
            .collect();
        assert_eq!(mods.len(), 1, "{mods:?}");
        assert_eq!(mods[0].mob_ticks, 1, "{mods:?}");
        set_mod_sampling(false);
    }

    /// Ending a sampled loop whose batch is empty (a dimension
    /// with no mobs on a sampled step) does not wait for the
    /// global sink lock: it merges nothing, so taking the lock
    /// only serializes it against the other dimensions' flushes.
    /// Retried: the bridge is process-global, so a parallel test
    /// turning the report off before the worker begins makes that
    /// attempt's loop unsampled, which ends early either way.
    #[test]
    fn ending_an_empty_sampled_loop_does_not_wait_for_the_global_sink() {
        for _ in 0..50 {
            set_global_report_sampling(true);
            let (who_tx, who_rx) = std::sync::mpsc::channel();
            let (done_tx, done_rx) = std::sync::mpsc::channel();
            let sink = GLOBAL_COSTS.lock().unwrap_or_else(|e| e.into_inner());
            let worker = std::thread::spawn(move || {
                // Tick 0 is a sampled step while the report records.
                let mob_loop = begin_mob_loop(0);
                let _ = who_tx.send(mob_loop.who());
                end_mob_loop(mob_loop);
                let _ = done_tx.send(());
            });
            let who = who_rx.recv().expect("the worker began its loop");
            if who & REPORT == 0 {
                drop(sink);
                worker.join().unwrap();
                continue;
            }
            let ended = done_rx
                .recv_timeout(std::time::Duration::from_secs(10))
                .is_ok();
            drop(sink);
            worker.join().unwrap();
            set_global_report_sampling(false);
            assert!(
                ended,
                "an empty sampled loop waited for the global sink lock"
            );
            return;
        }
        set_global_report_sampling(false);
        panic!("the report never stayed on for a sampled empty loop");
    }

    /// A sampled loop dropped unended (panic or early return
    /// mid-step) loses its batch for real: the sums do not stay in
    /// the thread-local report set for a later `take` to hand out
    /// as if the loop had ended normally. An unsampled loop's drop
    /// discards nothing, as the report sums then belong to an
    /// outer sampler, not to the loop. Retried: the bridge is
    /// process-global, so a parallel test turning the report off
    /// before the loop begins makes that attempt unsampled.
    #[test]
    fn a_sampled_loop_dropped_unended_discards_its_batch() {
        let outer = "minecraft:tick_profile_dropped_loop_outer";
        set_sampling(true);
        add("minecraft:overworld", outer, Instant::now());
        set_sampling(false);
        // Tick 1 is never a sampled report step (SAMPLE_EVERY).
        let mob_loop = begin_mob_loop(1);
        assert_eq!(mob_loop.who() & REPORT, 0);
        drop(mob_loop);
        assert!(
            take().iter().any(|c| c.kind == outer),
            "an unsampled loop's drop discarded outer report sums"
        );

        let mut discarded = false;
        for attempt in 0..50 {
            let kind = format!("minecraft:tick_profile_dropped_loop_{attempt}");
            set_global_report_sampling(true);
            // Tick 0 is a sampled step while the report records.
            let mob_loop = begin_mob_loop(0);
            if mob_loop.who() & REPORT == 0 {
                drop(mob_loop);
                continue;
            }
            end_mob_id(0, &kind, start_mob_id(&kind));
            // Dropped unended: no flush, and no batch left behind.
            drop(mob_loop);
            set_global_report_sampling(false);
            discarded = take().iter().all(|c| c.kind != kind);
            break;
        }
        set_global_report_sampling(false);
        assert!(
            discarded,
            "a dropped sampled loop's batch resurfaced in take"
        );
    }

    /// A loop `end_mob_loop` already ended drops without touching
    /// anything: it healed, left the span and cleared the bits
    /// itself, so its drop must not repeat that work per loop —
    /// and must not clear state set after the end. The unended
    /// twin in the same state still cleans up, so the flag is the
    /// only difference. Built directly, touching only this
    /// thread's sampling and sums, so parallel tests cannot
    /// disturb it.
    #[test]
    fn an_ended_loops_drop_touches_nothing() {
        fn loop_with(ended: bool) -> MobLoop {
            MobLoop {
                who: REPORT,
                report_epoch: 0,
                span_previous: None,
                ended,
                thread_bound: PhantomData,
            }
        }
        // Normalize: unwind anything an earlier test on this thread
        // leaked, and drain its sums and bits.
        end_mob_loop(begin_mob_loop(1));
        let _ = take();
        set(MOD | SESSION, false);
        set_sampling(true);
        add("minecraft:overworld", "minecraft:cow", Instant::now());
        drop(loop_with(true));
        assert_eq!(
            sampling(),
            REPORT,
            "an ended loop's drop cleared the bits"
        );
        let costs = take();
        assert_eq!(costs.len(), 1, "{costs:?}");
        assert_eq!(
            (costs[0].kind.as_str(), costs[0].mob_ticks),
            ("minecraft:cow", 1),
            "an ended loop's drop discarded the sums"
        );
        // The unended twin discards its batch and clears the
        // report bit.
        add("minecraft:overworld", "minecraft:cow", Instant::now());
        drop(loop_with(false));
        assert_eq!(sampling(), 0, "an unended loop clears the report bit");
        assert!(take().is_empty(), "an unended loop discards its batch");
        set_sampling(false);
    }

    /// Equal-cost rows come out in (kind, dimension) order, not
    /// hash-map order: the comparator `sorted` hands the unstable
    /// sort is a total order over its rows, so the sequence is the
    /// stable sort's. Built directly, touching no sampling state,
    /// so parallel tests cannot disturb it.
    #[test]
    fn sorted_breaks_cost_ties_by_kind_then_dimension() {
        fn level(
            dimension: &'static str,
            kinds: &[(&str, u64)],
        ) -> (&'static str, FxHashMap<String, Cost>) {
            (
                dimension,
                kinds
                    .iter()
                    .map(|&(kind, nanos)| {
                        (
                            kind.to_owned(),
                            Cost {
                                nanos,
                                mob_ticks: 1,
                            },
                        )
                    })
                    .collect(),
            )
        }
        let rows: Vec<_> = sorted(vec![
            level(
                "minecraft:overworld",
                &[
                    ("minecraft:zombie", 10),
                    ("minecraft:cow", 10),
                    ("minecraft:pig", 30),
                ],
            ),
            level(
                "minecraft:the_nether",
                &[("minecraft:zombie", 10), ("minecraft:blaze", 10)],
            ),
            level("minecraft:the_end", &[("minecraft:cow", 10)]),
        ])
        .into_iter()
        .map(|c| (c.dimension, c.kind, c.nanos))
        .collect();
        assert_eq!(
            rows,
            [
                ("minecraft:overworld", "minecraft:pig".to_owned(), 30),
                ("minecraft:the_nether", "minecraft:blaze".to_owned(), 10),
                ("minecraft:overworld", "minecraft:cow".to_owned(), 10),
                ("minecraft:the_end", "minecraft:cow".to_owned(), 10),
                ("minecraft:overworld", "minecraft:zombie".to_owned(), 10),
                ("minecraft:the_nether", "minecraft:zombie".to_owned(), 10),
            ]
        );
    }

    /// Calibrating leaves what was sampled, and the switch, as they were.
    #[test]
    fn calibration_keeps_the_samples() {
        set_sampling(true);
        add("minecraft:overworld", "minecraft:pig", Instant::now());
        let per = sample_cost_nanos();
        assert!(per > 0.0 && per < 100_000.0, "{per}");
        assert!(start().is_some(), "still sampling");
        set_sampling(false);
        let costs = take();
        assert_eq!(costs.len(), 1);
        assert_eq!(costs[0].kind, "minecraft:pig");
    }
}
