//! The cache files a start writes on threads of their own, so a short-lived
//! run whose only job is to make them can wait for them before it exits. An
//! ordinary start never waits: it ends when the player quits and an
//! unfinished write leaves the previous file.
//!
//! Bedrock wiring: both snapshot writers (`horizon-items` block-facts
//! snapshot and `horizon-world` worldgen block-table snapshot) run their
//! writes through [`spawn`], the single owner of the count — the duplicate
//! pending-write tracker `horizon-items` used to keep beside it is deleted.
//! The producers only run once a cache folder exists, so `start_server`
//! (`src/server.rs`, the one start path desktop, Android and embedders
//! share) sets it to `<data_dir>/.horizon-cache` before any loader runs;
//! without that call every snapshot store silently skipped and the waits
//! below counted nothing. Every graceful exit/stop path calls
//! [`wait_idle_or_report`] with a 10-second limit: desktop `src/main.rs`
//! before exit on graceful shutdown and on a failed start (which exits
//! the process), and Android `nativeStop` in `src/lib.rs` after
//! `ServerHandle::shutdown` and also with no handle (failed start, or a
//! second Stop after the first gave up — that process stays alive, so
//! an abandoned write would race the next start's cache reads). So a
//! stop lets an in-flight cache snapshot land for the next start
//! instead of abandoning it mid-write, and logs how many were left if
//! it gives up. (The one deliberate exception is a second
//! SIGINT/SIGTERM on desktop, which forces immediate exit in
//! `src/main.rs` and abandons any in-flight write, leaving the
//! previous snapshot file — the operator asked for now, not a drain.)
//! The drain also seals the count ([`wait_idle_or_report`]):
//! a snapshot producer racing shutdown after zero was observed runs
//! its write inline instead of starting a thread exit would abandon,
//! and `start_server` calls [`reopen`] so an in-process restart
//! (Android Stop then Start) spawns writes normally again. There is
//! still no `--warm-cache`
//! flag, and the unbounded `wait_until_idle` is module-private: its
//! only callers are this module's overflow path and tests, since the
//! `horizon-items` wrapper that used it had no production caller and
//! is now test-only. Production waits go through the bounded,
//! sealing [`wait_idle_or_report`].
//!
//! Honest reachability today: the waits and the cache-folder set are on
//! live production paths, and the block-facts producer is wired into
//! its loader — `BlockFacts::load` (`horizon-items`) tries the cache
//! snapshot first and, on a source load, stores through
//! `BlockFacts::store_snapshot`, so [`spawn`]/[`reopen`]/
//! [`wait_idle_or_report`] have a real producer whenever that loader
//! runs. That loader now runs in the shipped server: `Game::new`
//! (`src/server.rs`) attaches the Horizon bridge from
//! `BH_HORIZON_RESOURCES` or `<data_dir>/horizon-resources`, and
//! `HorizonBridge::load` (`src/block_tick.rs`) runs
//! `BlockFacts::load` on the same resources and holds the table.
//! The honest limit is the resources themselves: they are prepared
//! per player from a Java install and are not bundled, so a stock
//! run without them logs the missing names, stays native, and the
//! shutdown waits count zero that run; with resources present the
//! producer is real and the waits drain it. The worldgen writer
//! still sits behind `GeneratorData::load`, which no production
//! path calls until the generator flip lands its bundle. The behaviour
//! and registry cache snapshots are written synchronously inside their
//! loaders, so they are deliberately not counted: there is no thread
//! for a wait to drain.
//!
//! Pub-surface audit (grep over `src/` + `crates/`): exactly three
//! `pub` items remain, each with a non-test caller outside this crate,
//! so none can be demoted from this file alone without breaking that
//! caller — [`reopen`] from `start_server` (`src/server.rs`),
//! [`wait_idle_or_report`] from the desktop/Android shutdown paths
//! (`src/main.rs`, `src/lib.rs`), and [`spawn`] from the two snapshot
//! writers above (`horizon-items` `store_in_background`,
//! `horizon-world` worldgen `store`). Per the reachability note
//! above, the block-facts caller is reached by a live path whenever
//! the Horizon resources are present, while the worldgen caller
//! still waits on the generator flip; `spawn` stays `pub` for them,
//! not as a general thread-spawning API. Everything else is already compile-enforced
//! narrower: `Pending`/`Drain`/`wait_until_idle` are module-private
//! and `begin`/`State::begin_pending`/`pending_count`/`wait_idle`
//! are `#[cfg(test)]`, so no
//! production code outside this module can name them.

use std::{
    cell::Cell,
    sync::{Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};

struct State {
    pending: usize,
    /// Set by [`wait_idle_or_report`] (the shutdown drain): a [`spawn`]
    /// that arrives after the drain observed zero would otherwise be
    /// abandoned mid-write by the exiting process, so once sealed it
    /// runs inline on its caller instead. [`reopen`] clears it for an
    /// in-process restart (Android Stop then Start).
    sealed: bool,
    /// Shutdown drains currently inside [`wait_idle_or_report`]. A
    /// [`reopen`] that races one must not unseal mid-drain: a [`spawn`]
    /// could then start a thread after the drain observed zero and be
    /// abandoned by the exit the drain was guarding. The reopen is
    /// deferred instead (see `reopen_after_drain`) and lands when the
    /// last drain returns, so the restart still spawns normally.
    drains: usize,
    /// A [`reopen`] arrived while a drain was running; clear `sealed`
    /// when the last drain finishes. A drain that starts after the
    /// reopen request cancels it — that later shutdown seals again.
    reopen_after_drain: bool,
    /// Own-write counts of the waits registered in
    /// `wait_until_idle`/`wait_idle_count`, and the largest of them.
    /// A finished write notifies only when some waiter could
    /// actually proceed (`pending <= max_waiter_own`): with no
    /// waiter — the usual case, writes landing long before any
    /// shutdown drain — or while other writes still block every
    /// waiter, `notify_all` would only wake threads to re-check
    /// the count and re-block. The counts themselves are kept, not
    /// just their maximum, so `max_waiter_own` stays exact when
    /// the waiter that set it leaves while others remain: a
    /// stale-high maximum made *every* later finish notify, waking
    /// the remaining waiters to re-check and re-block each time,
    /// until the last of them left. The vector's capacity is
    /// retained in this static, so only the first concurrent waits
    /// allocate; the cached maximum keeps the per-finish decision
    /// O(1), recomputed only when its last holder unregisters.
    /// `max_waiter_count` tracks how many registered waiters hold
    /// that maximum, so deciding whether the last holder just left
    /// is O(1) too instead of a `contains` scan of the whole vector
    /// on every unregister at the maximum (followed, when it did
    /// leave, by a second scan for the new maximum; the recompute
    /// below is a single pass that also recounts the new holders).
    /// Zero exactly when no waiter is registered.
    waiter_owns: Vec<usize>,
    max_waiter_own: usize,
    max_waiter_count: usize,
}

static PENDING: (Mutex<State>, Condvar) = (
    Mutex::new(State {
        pending: 0,
        sealed: false,
        drains: 0,
        reopen_after_drain: false,
        waiter_owns: Vec::new(),
        max_waiter_own: 0,
        max_waiter_count: 0,
    }),
    Condvar::new(),
);

fn lock_state() -> MutexGuard<'static, State> {
    PENDING.0.lock().unwrap_or_else(|e| e.into_inner())
}

thread_local! {
    /// Writes running on this thread right now (a threaded write, or a
    /// sealed write running inline on its producer). Each is counted in
    /// `State::pending`, so a drain called from inside a write must
    /// exclude them: otherwise it waits for itself — the full limit,
    /// then reports its own write as left behind — even when every
    /// other write has landed.
    ///
    /// Const-initialized: a plain `Cell<usize>` needs no lazy
    /// initialization or destructor, so the lazy form only added an
    /// init check (and first-access registration on every fresh
    /// write thread) to the enter/drop/read paths below. The const
    /// form is a direct TLS slot with the same semantics.
    static SELF_WRITES: Cell<usize> = const { Cell::new(0) };
}

fn self_writes() -> usize {
    SELF_WRITES.with(Cell::get)
}

/// Marks one write as running on this thread until dropped, including
/// during unwind. Held only around the write closure in [`spawn`].
struct SelfWrite(());

impl SelfWrite {
    fn enter() -> SelfWrite {
        SELF_WRITES.with(|count| count.set(count.get().saturating_add(1)));
        SelfWrite(())
    }
}

impl Drop for SelfWrite {
    fn drop(&mut self) {
        SELF_WRITES.with(|count| count.set(count.get().saturating_sub(1)));
    }
}

/// The wake a finished write owes the registered waiters; see
/// `State::waiter_notify` for when each form is owed.
#[derive(Debug, PartialEq, Eq)]
enum WaiterNotify {
    None,
    One,
    All,
}

impl State {
    /// Count one more write in flight. Checked, not saturating: a
    /// saturated count would be decremented by the next finished
    /// write and could reach zero while writes are still in flight,
    /// letting a wait return early. Overflow means the count no
    /// longer describes reality either way; fail loudly instead of
    /// silently under-counting. (The panic poisons the mutex;
    /// `lock_state` recovers it, so later calls still work.) The one
    /// owner of this arithmetic: the test-only `begin` counts through
    /// here and [`spawn`] through the fail-soft `try_begin_pending`
    /// below, instead of each hand-rolling the increment.
    /// `#[cfg(test)]` like its only caller: production counting goes
    /// through `try_begin_pending`, so an ungated copy here was dead
    /// surface in every shipped build.
    #[cfg(test)]
    fn begin_pending(&mut self) {
        assert!(
            self.try_begin_pending(),
            "background write count overflow"
        );
    }

    /// `State::begin_pending` (test-only) without the panic: `false`, count
    /// untouched, when it would overflow. [`spawn`] uses this form
    /// because its production callers already fail soft on a spawn
    /// error (both snapshot writers log and load on), so an overflow
    /// must reach them as that error, not unwind through the loader
    /// and crash the start over a cache snapshot.
    fn try_begin_pending(&mut self) -> bool {
        match self.pending.checked_add(1) {
            Some(pending) => {
                self.pending = pending;
                true
            }
            None => false,
        }
    }

    /// Count one write finished; `true` when that was the last one.
    /// Checked, not saturating: every guard came from
    /// `begin_pending`, so the count is at least one here.
    /// Saturating would hide a broken invariant (and, after a
    /// saturated `begin_pending`, under-count); panic instead. This
    /// cannot fire during a writing thread's unwind unless the
    /// invariant was already broken before that write began.
    fn end_pending(&mut self) -> bool {
        self.pending = self
            .pending
            .checked_sub(1)
            .expect("background write count underflow");
        self.pending == 0
    }

    /// Register one wait about to block, with the own-write count it
    /// excludes. Called under the same lock hold that first checks
    /// the count, before the condvar wait releases the lock, so a
    /// finishing write's notify decision (also under the lock)
    /// either already happened — and the waiter sees the lowered
    /// count and never blocks — or sees this registration.
    fn register_waiter(&mut self, own: usize) {
        self.waiter_owns.push(own);
        if own > self.max_waiter_own {
            self.max_waiter_own = own;
            self.max_waiter_count = 1;
        } else if own == self.max_waiter_own {
            // Also the first registration at `own == 0`, where the
            // maximum starts at 0 with no holder yet.
            self.max_waiter_count += 1;
        }
    }

    /// Unregister one wait, by the own-write count it registered
    /// with, keeping `max_waiter_own` exact for the waiters that
    /// remain. A count that is not registered is a no-op rather
    /// than a panic, like `Drain`'s drop: this runs during unwind
    /// exactly when it matters most, and a panic here would abort
    /// the process over an invariant that is already broken.
    fn unregister_waiter(&mut self, own: usize) {
        let Some(index) = self.waiter_owns.iter().position(|&held| held == own)
        else {
            return;
        };
        self.waiter_owns.swap_remove(index);
        if own != self.max_waiter_own {
            return;
        }
        // Saturating, like Drain drop: if the holder count is
        // already broken low, a plain decrement underflows and
        // panics during unwind, aborting over the broken
        // invariant this no-panic path exists to survive. Zero
        // falls through to the recompute below, which restores
        // both fields exactly from the remaining waiters.
        self.max_waiter_count = self.max_waiter_count.saturating_sub(1);
        if self.max_waiter_count > 0 {
            return;
        }
        // The last holder of the maximum left: one pass over the
        // remaining waiters finds the new maximum and recounts its
        // holders, instead of a `contains` scan to learn the holder
        // was the last plus a second scan for the maximum itself.
        let (max, count) = self.waiter_owns.iter().copied().fold(
            (0, 0),
            |(max, count), held| {
                if held > max {
                    (held, 1)
                } else if held == max {
                    (max, count + 1)
                } else {
                    (max, count)
                }
            },
        );
        self.max_waiter_own = max;
        self.max_waiter_count = count;
    }

    /// How a write that just finished must wake the registered
    /// waiters, if at all. A waiter can proceed once its excluded
    /// own writes are the only ones still in flight, and
    /// `max_waiter_own` is the largest exclusion, so above even
    /// that every waiter would only re-check and re-block: wake
    /// none. With exactly one waiter — the usual blocking drain —
    /// waking that one is enough, and a broadcast only asks the
    /// platform to consider every waiter there is not. With
    /// several, broadcast stands: only the waiter holding the
    /// maximum may be able to proceed, and the condvar, not this
    /// code, chooses which waiter a single wake reaches, so
    /// waking one could pick a waiter that re-blocks while the
    /// one that could proceed stays asleep.
    fn waiter_notify(&self) -> WaiterNotify {
        if self.waiter_owns.is_empty() || self.pending > self.max_waiter_own {
            WaiterNotify::None
        } else if self.waiter_owns.len() == 1 {
            WaiterNotify::One
        } else {
            WaiterNotify::All
        }
    }

    /// Test-only form of [`State::waiter_notify`]: whether any
    /// waiter is woken at all. Production matches on the full
    /// decision so the single-waiter case can wake one instead
    /// of broadcasting.
    #[cfg(test)]
    fn should_notify_waiters(&self) -> bool {
        self.waiter_notify() != WaiterNotify::None
    }
}

/// One write in flight: held by the writing thread until it is done (or has failed).
/// Dropping it early counts the write as finished, so it must be moved into
/// the writing thread and held for the whole write.
///
/// Module-private, like the test-only `begin`: a producer outside this module holding
/// this guard could start its write on a thread of its own after the
/// shutdown drain sealed the count, and exit would abandon that thread
/// mid-write — the exact outcome [`spawn`]'s seal exists to prevent.
/// Outside producers go through [`spawn`], the single lifecycle owner.
#[derive(Debug)]
#[must_use = "hold the guard in the writing thread until the write finishes; dropping it counts the write as done"]
struct Pending(());

/// Count a write as in flight. Call before spawning its thread and move the result into it.
/// If spawning then fails, dropping the guard (or never moving it) un-counts
/// the write again, so a failed spawn cannot wedge a later wait.
///
/// Test-only on purpose (see [`Pending`]): this bare count does not
/// consult the shutdown seal, so exposing it would let a producer bypass
/// [`spawn`]'s inline-after-seal landing and be abandoned by exit. Both
/// snapshot producers already go through [`spawn`]; nothing outside this
/// module calls this, and production code cannot: `#[cfg(test)]`
/// makes the seal bypass below unrepresentable outside tests.
#[cfg(test)]
fn begin() -> Pending {
    lock_state().begin_pending();
    Pending(())
}

/// Drop a value whose destructor must not crash the producer: a
/// caught panic payload, or a write closure discarded unrun on a
/// fail-soft path. The panic hook has already reported a caught
/// panic; a destructor that panics while being discarded gets no
/// second chance to unwind through the loader over a cache
/// snapshot. The caught payload is forgotten, not dropped:
/// dropping it would run its destructor here, and a payload whose
/// own destructor panics (a `panic_any` of a panicking-on-drop
/// value, from a capture destructor or a spawner) would then
/// unwind out of the discard after all, replacing the fail-soft
/// `Err` this exists to preserve. Forgetting leaks only that
/// payload, only on a path where a destructor already panicked.
fn discard_panicking<T>(value: T) {
    if let Err(payload) = std::panic::catch_unwind(
        std::panic::AssertUnwindSafe(move || drop(value)),
    ) {
        std::mem::forget(payload);
    }
}

/// A write closure that has not run yet. [`spawn`]'s fail-soft
/// paths (an unusable thread name, a count that would overflow, a
/// thread that cannot start) drop it unrun and return `Err` for
/// the snapshot writers to log and load on from — but a bare
/// closure drop lets a panicking destructor among its captures
/// unwind through the producer instead, crashing the start over
/// the snapshot that was just declined. Dropping this guard
/// discards the closure through [`discard_panicking`], so the
/// `Err` is what the producer sees. Running the write empties
/// the guard first, so a write that runs (threaded or
/// sealed-inline) keeps its exact panic behaviour: its captures
/// drop inside the call, as they did before the guard existed.
struct UnrunWrite<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> UnrunWrite<F> {
    fn run(mut self) {
        if let Some(write) = self.0.take() {
            write();
        }
    }
}

impl<F: FnOnce()> Drop for UnrunWrite<F> {
    fn drop(&mut self) {
        if let Some(write) = self.0.take() {
            discard_panicking(write);
        }
    }
}

/// Run `write` on a named thread of its own, counted from before the spawn
/// until the closure returns or panics. This owns the whole lifecycle the
/// snapshot writers otherwise hand-roll around a bare count: the guard cannot
/// be dropped early by the caller, and a failed spawn drops the closure
/// (and with it the guard), un-counting the write so a later wait cannot
/// wedge on a thread that never started. A count that would overflow
/// fails the same soft way — `Err`, closure dropped unrun, count
/// untouched — instead of panicking through the loader, since both
/// snapshot writers already treat a spawn error as "no snapshot this
/// start" and load on. The returned handle is only for
/// callers that want the panic; waiting is [`wait_idle_or_report`]'s job.
pub fn spawn<F>(name: impl Into<String>, write: F) -> std::io::Result<std::thread::JoinHandle<()>>
where
    F: FnOnce() + Send + 'static,
{
    // Guard the closure before any fail-soft return below can
    // drop it: those returns promise the producer an `Err`, and a
    // panicking capture destructor must not replace it with an
    // unwind (see `UnrunWrite`).
    let write = UnrunWrite(Some(write));
    // Validate the name before counting: `Builder::spawn` panics on
    // an interior NUL instead of returning the `Err` both snapshot
    // writers fail soft on, so an unusable name must become that
    // error here — closure dropped unrun, count untouched — rather
    // than unwind through the loader over a cache snapshot. (Both
    // current callers pass fixed valid names; this keeps the
    // fail-soft contract true for the `pub` surface itself.)
    let name = name.into();
    if name.contains('\0') {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "background write thread name contains a null byte",
        ));
    }
    // Count and read `sealed` under one lock hold: a drain that seals
    // either sees this write in the count and waits for it, or sealed
    // first and this write runs inline below — never neither.
    let (pending, sealed) = {
        let mut state = lock_state();
        if !state.try_begin_pending() {
            return Err(std::io::Error::other(
                "background write count overflow",
            ));
        }
        (Pending(()), state.sealed)
    };
    // One owner for the named-thread spawn both branches need: the
    // sealed branch replays the inline write's outcome on it, the
    // ordinary branch runs the write on it.
    fn spawn_named<F>(
        name: String,
        run: F,
    ) -> std::io::Result<std::thread::JoinHandle<()>>
    where
        F: FnOnce() + Send + 'static,
    {
        std::thread::Builder::new().name(name).spawn(run)
    }
    if sealed {
        // Shutdown already drained (or gave up): a fresh thread could
        // be abandoned by exit, so land the write on this thread.
        // The returned handle exists only to keep the signature the
        // snapshot writers already use, replaying the outcome so a
        // panicking write surfaces through it exactly as it would on
        // its own thread. See `spawn_sealed_with` for the ordering
        // and for why a replay thread that cannot start no longer
        // takes the write down with it.
        return spawn_sealed_with(pending, move || write.run(), |outcome| {
            spawn_named(name, move || outcome.replay())
        });
    }
    // A spawn that fails drops the closure (guard and count with
    // it, un-counting the write); a spawn that panics instead of
    // returning that failure must reach the producer as the same
    // `Err`, not unwind through the loader — the name was
    // validated above, so this is the contract holding even if
    // the platform spawn path panics for a reason of its own.
    let run = move || {
        let _pending = pending;
        let _self_write = SelfWrite::enter();
        write.run();
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        spawn_named(name, run)
    })) {
        Ok(spawned) => spawned,
        Err(payload) => {
            discard_panicking(payload);
            Err(std::io::Error::other(
                "background write thread spawn panicked",
            ))
        }
    }
}

/// The outcome of a sealed write, handed to its replay thread so a
/// panic replays there and surfaces through the returned handle.
/// Guarded like `UnrunWrite`: every path that discards it unreplayed
/// — the replay thread cannot start, so the spawn drops the closure
/// holding it, or the spawner panics with it in hand — drops a
/// caught panic payload with it, and that payload's destructor must
/// not get a second chance to crash the producer
/// (`discard_panicking`).
struct SealedOutcome(Option<Result<(), Box<dyn std::any::Any + Send>>>);

impl SealedOutcome {
    fn replay(mut self) {
        if let Some(Err(payload)) = self.0.take() {
            std::panic::resume_unwind(payload);
        }
    }
}

impl Drop for SealedOutcome {
    fn drop(&mut self) {
        if let Some(outcome) = self.0.take() {
            discard_panicking(outcome);
        }
    }
}

/// Land a sealed write inline, with `spawn_replay` starting the
/// thread that replays its outcome. Split out with the spawner
/// injected so tests can refuse the replay thread, which no test
/// can make the OS do on demand.
///
/// The write runs first and the replay thread starts only once it
/// has landed. The thread exists only to carry the
/// handle/panic-replay contract, so holding one parked on a channel
/// for the whole write bought nothing: it cost a channel
/// allocation and a send/recv handshake per sealed write, and
/// nested sealed writes (a sealed write that itself produces one)
/// each accumulated another parked thread for the duration.
/// Starting it after also lets the count clear before the spawn
/// attempt, so a drain waiting on this write wakes when the write
/// lands, not after a thread start. Spawning after the write
/// cannot crash the producer this path promises not to crash: a
/// spawner that panics instead of returning its failure is caught
/// below, and the outcome it held is discarded through
/// `SealedOutcome`'s guard either way.
///
/// Its failure likewise no longer returns with the write unrun.
/// The seal exists to land the write on the producer instead of
/// abandoning it, and the producer thread is right here —
/// refusing to write because an auxiliary thread could not start
/// (thread exhaustion during shutdown is exactly when this races)
/// lost a snapshot the seal could have landed. So on spawn
/// failure the write has still run inline, counted and
/// self-marked as usual, a panic in it is caught as usual (the
/// panic hook has already reported it; only the payload replay
/// is lost, there being no handle to replay through), and the
/// spawn error is returned so the caller still learns no handle
/// exists. Both snapshot writers already fail soft on a spawn
/// `Err` and load on, so a landed snapshot behind the error is
/// harmless: the next start simply finds it in the cache, and
/// even a retry would only rewrite it.
fn spawn_sealed_with<F, S>(
    pending: Pending,
    write: F,
    spawn_replay: S,
) -> std::io::Result<std::thread::JoinHandle<()>>
where
    F: FnOnce(),
    S: FnOnce(SealedOutcome) -> std::io::Result<std::thread::JoinHandle<()>>,
{
    let pending_guard = pending;
    let self_write_guard = SelfWrite::enter();
    // A panicking write must not crash the producer that raced
    // shutdown: on its own thread the panic would only surface
    // through the handle, so keep that contract here too.
    let outcome = SealedOutcome(Some(std::panic::catch_unwind(
        std::panic::AssertUnwindSafe(write),
    )));
    // The write has landed: clear the self-mark and the count
    // before the spawn attempt, in the order the guards would
    // drop at the end of the function, so a waiting drain is
    // released by the landing itself.
    drop(self_write_guard);
    drop(pending_guard);
    // A spawner that panics instead of returning its failure is
    // the same refusal as an `Err`: the write has landed inline
    // above and the producer gets an error, rather than the
    // panic unwinding through it — the outcome the `Err` path
    // above was fixed to prevent. The outcome guard discards a
    // caught payload safely on either refusal.
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        spawn_replay(outcome)
    })) {
        Ok(spawned) => spawned,
        Err(payload) => {
            discard_panicking(payload);
            Err(std::io::Error::other(
                "background write replay thread spawn panicked",
            ))
        }
    }
}

/// Clear the shutdown seal set by [`wait_idle_or_report`], so an
/// in-process restart (Android Stop then Start, a retried failed
/// start) spawns snapshot writes on their own threads again instead
/// of running every one inline for the rest of the process. Called
/// from `start_server` before any loader can produce a write; a
/// no-op on a first start.
///
/// If a shutdown drain is still running on another thread (a restart
/// racing Stop), the clear is deferred until that drain returns:
/// unsealing mid-drain would let a [`spawn`] start a thread after
/// the drain observed zero, which the exiting/stopping path could
/// then abandon — the exact write the seal exists to land inline.
/// Writes spawned in the gap still land inline, and the first spawn
/// after the drain finishes is threaded again.
pub fn reopen() {
    let mut state = lock_state();
    if state.drains > 0 {
        state.reopen_after_drain = true;
    } else {
        state.sealed = false;
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        let mut state = lock_state();
        state.end_pending();
        // The decision is not "count reached zero": a waiter inside
        // a write waits for the *other* writes (see `SELF_WRITES`),
        // and the last of those finishing brings the count to that
        // waiter's own writes, not to zero — which `waiter_notify`
        // covers through `max_waiter_own`, while finishes that
        // cannot release any waiter (above all, finishes with no
        // waiter at all) skip the wakeup entirely.
        match state.waiter_notify() {
            WaiterNotify::None => {}
            // A lone waiter is woken singly, but under this lock
            // hold, not after releasing it. Released first, a late
            // waiter could register and block in the gap — it needs
            // only `pending` above its own count, which a waiter
            // inside a write leaves behind (its own write is still
            // counted) — and `notify_one`, which may wake any
            // blocked thread, could then pick that late waiter: it
            // re-checks, re-blocks, and the lone waiter the wake
            // was owed stays asleep with no finisher left to wake
            // it, since the only write still counted is its own,
            // which cannot finish while it waits. Under the lock
            // no late waiter can register between the decision and
            // the wake, so the single wake can only reach the
            // waiter it was decided for (or nobody, if that waiter
            // already woke spuriously and is queued on this lock —
            // it then re-checks the lowered count and proceeds).
            // The woken waiter queues on the lock only until this
            // guard drops at the end of the function.
            WaiterNotify::One => PENDING.1.notify_one(),
            // Several waiters get the broadcast, for the reason on
            // `waiter_notify`, and it stays after the lock: a late
            // waiter registering in the gap is woken along with
            // the rest and simply re-checks, so no wake can be
            // stolen, and waiters woken under the lock would only
            // queue straight back onto it. A write that begins in
            // the gap likewise only makes a woken waiter re-check
            // and keep waiting, as documented on
            // [`wait_until_idle`].
            WaiterNotify::All => {
                drop(state);
                PENDING.1.notify_all();
            }
        }
    }
}

/// How many writes are in flight right now. Test-only: no production
/// caller reads the bare count — a shutdown path that gives up gets
/// the count from [`wait_idle_or_report`]'s `Some(n)` instead, read
/// under the same lock hold that observed the deadline pass, which a
/// separate count read could not promise. Tests use this to assert
/// the count itself; `#[cfg(test)]` keeps production code from
/// reintroducing the racy wait-then-count pairing.
#[cfg(test)]
fn pending_count() -> usize {
    lock_state().pending
}

/// Wait until no write is in flight, however long that takes.
/// Module-private: no production path outside this module calls the
/// unbounded form (the `horizon-items` wrapper that did was dead and
/// is test-only now), so production code cannot reintroduce an
/// unbounded shutdown wait; [`wait_idle_or_report`] is the public,
/// bounded, sealing drain. Inside the module it backs
/// `wait_idle_count`'s deadline-overflow path and the tests.
///
/// The wait drains every write counted before the count reaches zero,
/// including one that begins while the wait is already blocked, so a
/// producer that keeps starting writes can postpone it indefinitely.
/// Conversely a write that begins only after the count was observed at
/// zero is not covered by this wait: callers must stop (or never start)
/// producers before waiting if "idle" has to mean "nothing will be
/// written" — or use the sealing shutdown drain,
/// [`wait_idle_or_report`], after which [`spawn`] lands writes inline.
/// One registered wait. The wait functions unregister it under
/// the lock hold that observed idle (or the deadline), so the
/// common exit pays no second lock acquisition just to remove
/// its own registration — and no finishing write can slip into
/// the gap between the guard dropping and a re-locking
/// unregister, see this wait still registered, and notify for
/// a waiter that is already leaving. Drop remains the unwind
/// fallback, so `State::waiter_owns` cannot leak and turn every
/// later finish back into a notify. It carries the own-write
/// count it registered with, so unregistration removes exactly
/// that wait and the cached maximum stays exact for the rest.
/// Held only by the two wait functions below, which declare it
/// *before* their lock guard so the fallback drop runs after
/// that guard is released — it re-locks the state, and dropping
/// it while the guard was still held would deadlock.
struct Waiter {
    own: usize,
    registered: bool,
}

impl Waiter {
    fn register(state: &mut State, own: usize) -> Waiter {
        state.register_waiter(own);
        Waiter {
            own,
            registered: true,
        }
    }

    /// Unregister under a lock hold the caller already has,
    /// disarming the drop fallback so it does not re-lock.
    fn unregister(&mut self, state: &mut State) {
        if self.registered {
            self.registered = false;
            state.unregister_waiter(self.own);
        }
    }
}

impl Drop for Waiter {
    fn drop(&mut self) {
        if self.registered {
            lock_state().unregister_waiter(self.own);
        }
    }
}

fn wait_until_idle() {
    // Writes running on this thread are not waited for: this wait may
    // be called from inside one, and it cannot finish before the wait
    // returns. Fixed for the whole wait — this thread starts no write
    // while it is blocked here.
    let own = self_writes();
    // Declared before `state` so its drop fallback runs after the
    // lock guard (see `Waiter`). Registered only when this wait
    // will actually block: an already-idle count never waits, so
    // it needs no notify.
    let mut waiter;
    let mut state = lock_state();
    waiter = (state.pending > own).then(|| Waiter::register(&mut state, own));
    while state.pending.saturating_sub(own) > 0 {
        state = PENDING.1.wait(state).unwrap_or_else(|e| e.into_inner());
    }
    // Unregister under this same hold instead of dropping the
    // guard and re-locking in `Waiter`'s drop.
    if let Some(waiter) = &mut waiter {
        waiter.unregister(&mut state);
    }
}

/// Wait until no write is in flight, at most `limit`. `false` when some
/// still were. Test-only: production shutdown paths use
/// [`wait_idle_or_report`], which also returns how many were left for
/// the giving-up log line, so this bare-boolean form has no production
/// caller and `#[cfg(test)]` keeps it that way. A `limit` too large to
/// add to the current instant is treated as unbounded rather than
/// panicking on the addition.
#[cfg(test)]
fn wait_idle(limit: Duration) -> bool {
    wait_idle_count(limit).is_none()
}

/// The bounded wait for a shutdown path: `None` when every write landed
/// within `limit`, else `Some(n)` with the writes still in flight for
/// the giving-up log line. This is the one owner of that wait-then-count
/// pairing — the desktop and Android shutdown paths both call it instead
/// of each hand-rolling a bounded wait plus a separate count read.
/// The count is read under the same lock hold that observed the deadline
/// pass, so it can never report `Some(0)` for a write that landed in the
/// gap between giving up and counting. It is the count in flight at that
/// moment: a write that began after the limit expired but before the
/// waiter re-acquired the lock is included, which is what a shutdown log
/// wants — it too is being left behind. The one exclusion is a write
/// running on the waiting thread itself (a drain called from inside a
/// write, threaded or sealed-inline): it cannot land before the wait
/// returns, so waiting for it would only burn the limit and then
/// report the caller's own write as left behind.
pub fn wait_idle_or_report(limit: Duration) -> Option<usize> {
    // Seal before waiting, under the same lock the count lives in:
    // a producer racing this drain is then either counted before the
    // seal (and waited for) or sees the seal in [`spawn`] and lands
    // its write inline — the one outcome this removes is a write
    // begun after zero was observed and abandoned by exit. No
    // producer can sidestep the seal with a bare `begin`: it is
    // test-only, and both snapshot producers go through
    // [`spawn`]. Registering the
    // drain in the same hold makes a racing [`reopen`] defer its
    // unseal until this drain returns instead of reopening the gap
    // above mid-wait; a drain starting now also cancels any reopen
    // deferred by an earlier drain, since this shutdown is later.
    // The registration is an RAII guard, not unregister-after-wait
    // code: if the wait itself panics, the guard still unregisters
    // during unwind, so `drains` cannot leak and wedge every later
    // [`reopen`] into deferring forever — which would leave an
    // in-process restart (Android Stop then Start) running every
    // snapshot write inline for the rest of the process.
    //
    // The seal hold also answers whether anything besides this
    // thread's own writes is in flight. When nothing is — the
    // documented stock run, whose shutdown waits count zero — the
    // drain is already done, so it is not registered at all:
    // returning here skips the second lock hold and clock read
    // `wait_idle_count` would pay only to observe the same idle
    // count, and the third hold the guard's drop would pay to
    // unregister a drain that never waited. This reopens no gap:
    // the seal is already set in that same hold, so a producer
    // racing the return sees it in [`spawn`] and lands inline,
    // exactly as one racing a drain that waited and observed
    // zero; and a [`reopen`] racing the return is a restart
    // arriving after this drain already observed idle, so its
    // unseal landing at once is the same outcome the guard's
    // drop would have produced a moment later. The idle drain
    // still cancels a reopen deferred by an earlier, still
    // waiting drain (see `Drain::begin`), since this shutdown is
    // later. When other writes are in flight the bounded wait
    // below runs unchanged, deadline included: it was already
    // computed after this seal hold, so the fast path extends
    // no limit.
    let (_drain, idle_at_seal) = Drain::begin(self_writes());
    if idle_at_seal {
        return None;
    }
    wait_idle_count(limit)
}

/// One shutdown drain in flight: seals and registers on creation,
/// unregisters (and lands a deferred [`reopen`]) on drop, including
/// during unwind. Held only by [`wait_idle_or_report`], and only
/// while it actually waits — an already-idle drain gets no guard
/// from `Drain::begin` and pays no drop lock to unregister.
struct Drain(());

impl Drain {
    /// Seal, reporting whether the count was already idle at that
    /// moment for a waiter excluding `own` writes of its own (see
    /// [`wait_idle_or_report`]'s fast path), and registering the
    /// drain only when it is not idle and will actually wait.
    /// Read under the seal's own lock hold, so the answer and the
    /// seal are atomic against a racing [`spawn`]: a write counted
    /// before the hold makes it non-idle (unless it is the
    /// waiter's own), and one counted after sees the seal and
    /// lands inline instead of being waited for. An idle drain
    /// still seals and still cancels a reopen deferred by an
    /// earlier drain — this shutdown is later — it merely skips
    /// the registration (and its drop lock), since there is no
    /// wait for a racing [`reopen`] to unseal in the middle of.
    fn begin(own: usize) -> (Option<Drain>, bool) {
        let mut state = lock_state();
        let idle_at_seal = state.pending <= own;
        if !idle_at_seal {
            // Checked increment first, seal second: an overflow
            // panic must not leave the count sealed (or a deferred
            // reopen cancelled) with no drain registered to ever
            // land it. An idle drain registers nothing, so it
            // cannot overflow either.
            state.drains = state
                .drains
                .checked_add(1)
                .expect("background write drain count overflow");
        }
        state.sealed = true;
        state.reopen_after_drain = false;
        ((!idle_at_seal).then_some(Drain(())), idle_at_seal)
    }
}

impl Drop for Drain {
    fn drop(&mut self) {
        let mut state = lock_state();
        // Saturating, unlike `State::end_pending`: this drop runs
        // during unwind exactly when it matters most, and a panic
        // here would abort the process (on Android, the app) over
        // an invariant that is already broken. Landing the deferred
        // reopen below is the part that must not be skipped.
        state.drains = state.drains.saturating_sub(1);
        if state.drains == 0 && state.reopen_after_drain {
            state.reopen_after_drain = false;
            state.sealed = false;
        }
    }
}

fn wait_idle_count(limit: Duration) -> Option<usize> {
    let Some(deadline) = Instant::now().checked_add(limit) else {
        wait_until_idle();
        return None;
    };
    // As in `wait_until_idle`: a drain from inside a write waits for
    // the other writes, never for itself, and the count it reports
    // on giving up excludes its own write too.
    let own = self_writes();
    // Declared before `state` so its drop fallback runs after the
    // lock guard (see `Waiter`), on the giving-up returns below as
    // well as on idle; those exits unregister under the hold they
    // already have instead of re-locking in the drop. Registered
    // only once the deadline check below shows this wait will
    // actually block: registering up front made an already expired
    // (or zero) limit pay for the registration anyway — the first
    // such wait allocated `waiter_owns`, its drop re-locked to
    // unregister, and a write finishing in that window saw a waiter
    // and notified for a wait that never blocked.
    let mut waiter: Option<Waiter> = None;
    let mut state = lock_state();
    while state.pending.saturating_sub(own) > 0 {
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            let left_behind = state.pending.saturating_sub(own);
            if let Some(waiter) = &mut waiter {
                waiter.unregister(&mut state);
            }
            return Some(left_behind);
        };
        if left.is_zero() {
            let left_behind = state.pending.saturating_sub(own);
            if let Some(waiter) = &mut waiter {
                waiter.unregister(&mut state);
            }
            return Some(left_behind);
        }
        if waiter.is_none() {
            waiter = Some(Waiter::register(&mut state, own));
        }
        // Cap each condvar slice: `left` can be enormous yet still
        // addable to `Instant` (only the unaddable case took the
        // unbounded path above), and handing that whole span to
        // `wait_timeout` overflows the platform timespec on some
        // targets (Android/bionic `pthread_cond_timedwait` answers
        // EINVAL, which std turns into a panic) — crashing the
        // shutdown drain this wait exists to bound. The loop
        // rechecks the real deadline after every slice, and the
        // zero-count notify still wakes it at once.
        state = PENDING
            .1
            .wait_timeout(state, left.min(Duration::from_secs(3600)))
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
    if let Some(waiter) = &mut waiter {
        waiter.unregister(&mut state);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    // The pending count is process-global, so these tests must not run
    // concurrently: one test holding a guard (or a blocked spawned write)
    // would make another test's `wait_idle` time out or return early
    // depending on scheduling, which is exactly the flake a loaded TEST
    // run cannot afford. Serialize them on a test-only lock.
    static SERIAL: Mutex<()> = Mutex::new(());

    /// A write blocked until released, for asserting it stays counted
    /// (threaded, not inline) for exactly as long as it runs.
    fn spawn_blocked(
        name: &'static str,
    ) -> (std::sync::mpsc::Sender<()>, std::thread::JoinHandle<()>) {
        let (release, released) = std::sync::mpsc::channel::<()>();
        let handle = spawn(name, move || {
            let _ = released.recv();
        })
        .unwrap();
        (release, handle)
    }

    /// After a reopen, the next write is threaded again: counted while
    /// blocked, drained once released.
    fn assert_next_write_is_threaded(name: &'static str) {
        let (release, handle) = spawn_blocked(name);
        assert_eq!(pending_count(), 1);
        release.send(()).unwrap();
        assert!(wait_idle(Duration::from_secs(10)));
        handle.join().unwrap();
    }

    /// While sealed, a write lands inline before `spawn` returns and
    /// leaves nothing counted behind it. The count is compared
    /// against what it was before the spawn, not against zero: the
    /// deferred-reopen test calls this while another write is still
    /// legitimately in flight (the one its drain is waiting on), so
    /// an absolute zero here failed that test even though the sealed
    /// write itself had landed and un-counted correctly.
    fn assert_sealed_write_lands_inline(name: &'static str) {
        let pending_before = pending_count();
        let landed = std::sync::Arc::new(Mutex::new(false));
        let flag = landed.clone();
        let handle = spawn(name, move || {
            *flag.lock().unwrap() = true;
        })
        .unwrap();
        assert!(*landed.lock().unwrap());
        assert_eq!(pending_count(), pending_before);
        handle.join().unwrap();
    }

    fn serial() -> MutexGuard<'static, ()> {
        let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // The seal is process-global too: a shutdown-drain test must
        // not leave later tests running their writes inline.
        reopen();
        guard
    }

    #[test]
    fn waits_for_a_write_to_finish() {
        let _serial = serial();
        let write = begin();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            drop(write);
        });
        assert!(wait_idle(Duration::from_secs(10)));
        thread.join().unwrap();
    }

    #[test]
    fn spawn_holds_the_count_for_the_whole_write() {
        let _serial = serial();
        // Blocked write: counted until the closure is released, so a wait
        // cannot return early just because the spawn itself succeeded.
        let (release, handle) = spawn_blocked("background-write-test");
        assert!(!wait_idle(Duration::from_millis(10)));
        release.send(()).unwrap();
        assert!(wait_idle(Duration::from_secs(10)));
        handle.join().unwrap();

        // Panicking write: the guard drops during unwind, so the count
        // still clears and a later wait is not wedged by the failure.
        let handle = spawn("background-write-panic-test", || {
            panic!("snapshot write failed");
        })
        .unwrap();
        assert!(wait_idle(Duration::from_secs(10)));
        assert!(handle.join().is_err());
    }

    #[test]
    fn pending_count_tracks_writes_for_the_giving_up_log() {
        let _serial = serial();
        assert_eq!(pending_count(), 0);
        let first = begin();
        let second = begin();
        assert_eq!(pending_count(), 2);
        // A zero limit never blocks, and the count left behind is what a
        // shutdown path logs when it gives up.
        assert!(!wait_idle(Duration::ZERO));
        assert_eq!(pending_count(), 2);
        drop(first);
        assert_eq!(pending_count(), 1);
        drop(second);
        assert_eq!(pending_count(), 0);
        assert!(wait_idle(Duration::ZERO));
    }

    #[test]
    fn wait_idle_or_report_counts_what_it_gave_up_on() {
        let _serial = serial();
        assert_eq!(wait_idle_or_report(Duration::ZERO), None);
        let write = begin();
        assert_eq!(
            wait_idle_or_report(Duration::from_millis(10)),
            Some(1)
        );
        drop(write);
        assert_eq!(wait_idle_or_report(Duration::from_secs(10)), None);
    }

    #[test]
    fn wait_until_idle_releases_every_waiter() {
        let _serial = serial();
        let write = begin();
        let waiters: Vec<_> = (0..2)
            .map(|_| std::thread::spawn(wait_until_idle))
            .collect();
        std::thread::sleep(Duration::from_millis(50));
        assert!(waiters.iter().all(|waiter| !waiter.is_finished()));
        drop(write);
        for waiter in waiters {
            waiter.join().unwrap();
        }
    }

    #[test]
    fn a_write_begun_during_the_wait_is_drained_too() {
        let _serial = serial();
        // The shutdown waits rely on this ordering: a snapshot writer
        // that starts while the wait is blocked (count never reached
        // zero) must not be abandoned just because the write that was
        // in flight when the wait began has landed.
        let first = begin();
        let waiter = std::thread::spawn(|| wait_idle(Duration::from_secs(10)));
        std::thread::sleep(Duration::from_millis(50));
        let second = begin();
        drop(first);
        std::thread::sleep(Duration::from_millis(50));
        assert!(!waiter.is_finished());
        drop(second);
        assert!(waiter.join().unwrap());
    }

    #[test]
    fn count_overflow_and_underflow_fail_loudly() {
        let _serial = serial();
        // A saturated count decremented by finished writes could
        // reach zero with writes still in flight, so `begin` must
        // refuse rather than saturate — and leave the count intact.
        lock_state().pending = usize::MAX;
        assert!(std::panic::catch_unwind(begin).is_err());
        assert_eq!(pending_count(), usize::MAX);
        lock_state().pending = 0;
        // A guard that never went through `begin` (only constructible
        // inside this module) must not drive the count below zero.
        assert!(
            std::panic::catch_unwind(|| drop(Pending(()))).is_err()
        );
        assert_eq!(pending_count(), 0);
        assert!(wait_idle(Duration::ZERO));
    }

    #[test]
    fn spawn_after_shutdown_drain_lands_inline_until_reopen() {
        let _serial = serial();
        // The drain seals: a producer racing it after zero was
        // observed must land its write before `spawn` returns, not
        // start a thread the exiting process would abandon.
        assert_eq!(wait_idle_or_report(Duration::ZERO), None);
        assert_sealed_write_lands_inline("background-write-sealed-test");
        // A panicking sealed write likewise surfaces only through
        // the handle, never by crashing the racing producer.
        let handle = spawn("background-write-sealed-panic-test", || {
            panic!("sealed snapshot write failed");
        })
        .unwrap();
        assert_eq!(pending_count(), 0);
        assert!(handle.join().is_err());
        // An in-process restart reopens: writes go back to their own
        // thread, so a blocked one is counted, not run inline.
        reopen();
        assert_next_write_is_threaded("background-write-reopened-test");
    }

    #[test]
    fn reopen_during_a_drain_is_deferred_until_it_returns() {
        let _serial = serial();
        // A restart racing Stop: reopen must not unseal while the
        // drain is still waiting, or a spawn could start a thread
        // after the drain observed zero and be abandoned by exit.
        let write = begin();
        let drain =
            std::thread::spawn(|| wait_idle_or_report(Duration::from_secs(10)));
        // Wait until the drain has actually sealed and registered,
        // so the reopen below provably races a running drain rather
        // than landing before it starts.
        wait_for_drains(1);
        reopen();
        // Still sealed mid-drain: this write lands inline, before
        // `spawn` returns, even though reopen was already called.
        assert_sealed_write_lands_inline("background-write-deferred-reopen-test");
        // The drain returns once the original write finishes, and
        // the deferred reopen then takes effect: the next write is
        // threaded (counted while blocked), not inline.
        drop(write);
        assert_eq!(drain.join().unwrap(), None);
        assert_next_write_is_threaded("background-write-after-deferred-reopen-test");
    }

    fn wait_for_drains(expected: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while lock_state().drains != expected {
            assert!(Instant::now() < deadline, "drains never reached {expected}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_later_drain_cancels_a_deferred_reopen() {
        let _serial = serial();
        // Two shutdown paths can drain at once (desktop exit racing an
        // Android Stop in an embedder). A reopen deferred by the first
        // must not unseal when it returns if a second, later drain has
        // since started: that shutdown is the newer one and its seal
        // stands until the next start reopens.
        let write = begin();
        let first =
            std::thread::spawn(|| wait_idle_or_report(Duration::from_secs(10)));
        wait_for_drains(1);
        reopen();
        let second =
            std::thread::spawn(|| wait_idle_or_report(Duration::from_secs(10)));
        wait_for_drains(2);
        drop(write);
        assert_eq!(first.join().unwrap(), None);
        assert_eq!(second.join().unwrap(), None);
        // Still sealed: this write lands inline, before `spawn` returns.
        assert_sealed_write_lands_inline("background-write-cancelled-reopen-test");
        // The next start's reopen clears it as usual.
        reopen();
        assert_next_write_is_threaded("background-write-after-cancelled-reopen-test");
    }

    #[test]
    fn a_panicking_drain_still_unregisters_and_lands_the_reopen() {
        let _serial = serial();
        // The drain registration is RAII: if the wait inside
        // `wait_idle_or_report` panicked, plain unregister-after-wait
        // code would never run, `drains` would leak, and every later
        // reopen would defer forever — an in-process restart would
        // run all snapshot writes inline for the rest of the process.
        // Simulate that unwind with the guard held and a reopen
        // already deferred against it. A write is held in flight
        // so the drain actually registers: an already-idle drain
        // takes no guard (see `Drain::begin`) and has no wait
        // that could panic.
        let write = begin();
        let panicked = std::panic::catch_unwind(|| {
            let (_drain, idle_at_seal) = Drain::begin(0);
            assert!(!idle_at_seal);
            reopen();
            assert!(lock_state().sealed);
            panic!("drain wait failed");
        });
        assert!(panicked.is_err());
        assert_eq!(lock_state().drains, 0);
        drop(write);
        // The deferred reopen landed during unwind: the next write
        // is threaded (counted while blocked), not inline.
        assert_next_write_is_threaded("background-write-after-panicked-drain-test");
    }

    #[test]
    fn an_unaddable_limit_waits_unbounded_instead_of_panicking() {
        let _serial = serial();
        // `Instant + Duration::MAX` overflows; the wait must treat it
        // as unbounded (returning at once when already idle, and
        // draining a write that finishes) rather than panic.
        assert!(wait_idle(Duration::MAX));
        let write = begin();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            drop(write);
        });
        assert!(wait_idle(Duration::MAX));
        thread.join().unwrap();
    }

    #[test]
    fn spawn_at_count_overflow_fails_soft_instead_of_panicking() {
        let _serial = serial();
        // Both snapshot writers treat a spawn `Err` as "no snapshot
        // this start" and load on, so an overflowing count must
        // reach them as that error — sealed or not — never as a
        // panic unwinding through the loader. The closure must not
        // run and the count must be left exactly as it was.
        for sealed in [false, true] {
            if sealed {
                assert_eq!(wait_idle_or_report(Duration::ZERO), None);
            }
            let ran = std::sync::Arc::new(Mutex::new(false));
            let flag = ran.clone();
            lock_state().pending = usize::MAX;
            let result = spawn("background-write-overflow-test", move || {
                *flag.lock().unwrap() = true;
            });
            let count_after = pending_count();
            lock_state().pending = 0;
            assert!(result.is_err(), "sealed={sealed}");
            assert!(!*ran.lock().unwrap(), "sealed={sealed}");
            assert_eq!(count_after, usize::MAX, "sealed={sealed}");
            reopen();
        }
        assert!(wait_idle(Duration::ZERO));
    }

    #[test]
    fn a_null_byte_in_the_name_fails_soft_instead_of_panicking() {
        let _serial = serial();
        // `Builder::spawn` panics on an interior NUL rather than
        // returning `Err`, so `spawn` must reject the name itself:
        // both snapshot writers treat a spawn `Err` as "no snapshot
        // this start" and load on, and a panic would unwind through
        // the loader instead — sealed or not. The closure must not
        // run and the count must be left exactly as it was.
        for sealed in [false, true] {
            if sealed {
                assert_eq!(wait_idle_or_report(Duration::ZERO), None);
            }
            let ran = std::sync::Arc::new(Mutex::new(false));
            let flag = ran.clone();
            let result = spawn("background-write\0test", move || {
                *flag.lock().unwrap() = true;
            });
            assert!(result.is_err(), "sealed={sealed}");
            assert!(!*ran.lock().unwrap(), "sealed={sealed}");
            assert_eq!(pending_count(), 0, "sealed={sealed}");
            reopen();
        }
        assert!(wait_idle(Duration::ZERO));
    }

    #[test]
    fn sealed_write_lands_even_when_the_replay_thread_cannot_start() {
        let _serial = serial();
        // Regression: the sealed branch returned the replay
        // thread's spawn error with the write unrun, so thread
        // exhaustion during shutdown lost a snapshot the seal
        // exists to land inline on the producer. The replay
        // thread only carries the handle/panic-replay contract;
        // refusing it (injected here, since a test cannot make
        // the OS refuse on demand) must still land the write,
        // counted and self-marked, and only then report the
        // spawn error — the spawner runs after the landing,
        // with the count already cleared, so no thread sits
        // parked on the write while it runs. Seal first so
        // this exercises the state
        // `spawn` would be in; `begin` supplies the count
        // `spawn` would have taken under the same lock hold.
        assert_eq!(wait_idle_or_report(Duration::ZERO), None);
        let landed = Cell::new(false);
        let result = spawn_sealed_with(
            begin(),
            || {
                assert_eq!(self_writes(), 1);
                assert_eq!(pending_count(), 1);
                landed.set(true);
            },
            |_outcome| {
                assert!(landed.get());
                assert_eq!(pending_count(), 0);
                Err(std::io::Error::other("replay thread refused"))
            },
        );
        assert!(result.is_err());
        assert!(landed.get());
        assert_eq!(pending_count(), 0);
        assert_eq!(self_writes(), 0);
        // A panicking sealed write likewise still runs and is
        // caught when no replay thread can replay it: the spawn
        // error is reported, the producer is not crashed, and
        // nothing stays counted behind it.
        let result = spawn_sealed_with(
            begin(),
            || panic!("sealed snapshot write failed"),
            |_outcome| Err(std::io::Error::other("replay thread refused")),
        );
        assert!(result.is_err());
        assert_eq!(pending_count(), 0);
        assert_eq!(self_writes(), 0);
        // The drain sealed; reopen as a restart would, and the
        // next write is threaded again.
        reopen();
        assert_next_write_is_threaded("background-write-after-refused-replay-test");
    }

    #[test]
    fn fail_soft_spawn_paths_do_not_crash_the_producer() {
        let _serial = serial();
        // Regression: the fail-soft returns dropped the unrun
        // closure bare, so a panicking destructor among its
        // captures replaced the promised `Err` with an unwind
        // through the producer; and a replay-thread spawner that
        // panicked instead of returning `Err` lost the sealed
        // write the same way. Both must now surface as the error
        // (and, sealed, still land the write).
        struct PanicOnDrop;
        impl Drop for PanicOnDrop {
            fn drop(&mut self) {
                panic!("capture destructor failed");
            }
        }
        // Unusable name: `Err`, closure unrun, count untouched —
        // not a panic out of dropping its captures.
        let ran = std::sync::Arc::new(Mutex::new(false));
        let flag = ran.clone();
        let bomb = PanicOnDrop;
        let result = spawn("background-write\0test", move || {
            let _bomb = bomb;
            *flag.lock().unwrap() = true;
        });
        assert!(result.is_err());
        assert!(!*ran.lock().unwrap());
        assert_eq!(pending_count(), 0);
        // Count overflow: same, with the count left exactly as it
        // was.
        let flag = ran.clone();
        let bomb = PanicOnDrop;
        lock_state().pending = usize::MAX;
        let result = spawn("background-write-overflow-drop-test", move || {
            let _bomb = bomb;
            *flag.lock().unwrap() = true;
        });
        let count_after = pending_count();
        lock_state().pending = 0;
        assert!(result.is_err());
        assert!(!*ran.lock().unwrap());
        assert_eq!(count_after, usize::MAX);
        // Sealed, with a spawner that panics instead of refusing:
        // the write still lands inline, counted and self-marked,
        // and only the spawn failure is reported.
        assert_eq!(wait_idle_or_report(Duration::ZERO), None);
        let landed = Cell::new(false);
        let result = spawn_sealed_with(
            begin(),
            || {
                assert_eq!(self_writes(), 1);
                assert_eq!(pending_count(), 1);
                landed.set(true);
            },
            |_outcome| {
                assert!(landed.get());
                panic!("replay thread spawner failed")
            },
        );
        assert!(result.is_err());
        assert!(landed.get());
        assert_eq!(pending_count(), 0);
        assert_eq!(self_writes(), 0);
        // The drain sealed; reopen as a restart would, and the
        // next write is threaded again.
        reopen();
        assert_next_write_is_threaded("background-write-after-fail-soft-test");
    }

    #[test]
    fn a_panicking_payload_destructor_does_not_escape_the_discard() {
        let _serial = serial();
        // Regression: `discard_panicking` dropped the payload
        // `catch_unwind` handed back, so a capture destructor
        // that panicked with `panic_any` of a value whose own
        // destructor panics unwound a second time out of the
        // discard — replacing the fail-soft `Err` with a panic
        // through the producer, the exact crash the discard
        // exists to prevent. The payload is forgotten now.
        struct Bomb;
        impl Drop for Bomb {
            fn drop(&mut self) {
                panic!("payload destructor failed");
            }
        }
        struct Capture;
        impl Drop for Capture {
            fn drop(&mut self) {
                std::panic::panic_any(Bomb);
            }
        }
        // Directly: discarding the capture returns normally.
        discard_panicking(Capture);
        // Through `spawn`'s fail-soft path: an unusable name
        // returns `Err`, the closure never runs, and nothing
        // stays counted — no panic out of dropping its captures.
        let ran = std::sync::Arc::new(Mutex::new(false));
        let flag = ran.clone();
        let capture = Capture;
        let result = spawn("background-write\0test", move || {
            let _capture = capture;
            *flag.lock().unwrap() = true;
        });
        assert!(result.is_err());
        assert!(!*ran.lock().unwrap());
        assert_eq!(pending_count(), 0);
        assert!(wait_idle(Duration::ZERO));
    }

    #[test]
    fn a_huge_but_addable_limit_waits_without_panicking() {
        let _serial = serial();
        // Distinct from the unaddable `Duration::MAX` case above: this
        // limit adds to `Instant` fine, so it reaches the bounded
        // wait, where handing the whole span to one condvar wait
        // could overflow the platform timespec and panic the drain.
        // It must simply stay blocked while a write is in flight and
        // return once that write lands.
        let (release, handle) = spawn_blocked("background-write-huge-limit-test");
        let waiter = std::thread::spawn(|| {
            wait_idle(Duration::from_secs(1 << 42))
        });
        std::thread::sleep(Duration::from_millis(50));
        assert!(!waiter.is_finished());
        release.send(()).unwrap();
        assert!(waiter.join().unwrap());
        handle.join().unwrap();
    }

    #[test]
    fn a_write_draining_from_inside_itself_does_not_wait_for_itself() {
        let _serial = serial();
        // A write is counted in `pending` while it runs, so a drain
        // called from inside it used to wait for itself: the full
        // limit burned, then its own write reported as left behind,
        // even with nothing else in flight. Sealed-inline first, with
        // one other write held: the inner drain must report exactly
        // that other write, not itself plus it.
        assert_eq!(wait_idle_or_report(Duration::ZERO), None);
        let other = begin();
        let seen = std::sync::Arc::new(Mutex::new(None));
        let seen_in_write = seen.clone();
        spawn("background-write-self-drain-sealed-test", move || {
            *seen_in_write.lock().unwrap() =
                Some(wait_idle_or_report(Duration::ZERO));
        })
        .unwrap()
        .join()
        .unwrap();
        assert_eq!(*seen.lock().unwrap(), Some(Some(1)));
        drop(other);
        // Nothing else in flight: the inner drain is idle at once.
        let seen_in_write = seen.clone();
        spawn("background-write-self-drain-sealed-idle-test", move || {
            *seen_in_write.lock().unwrap() =
                Some(wait_idle_or_report(Duration::ZERO));
        })
        .unwrap()
        .join()
        .unwrap();
        assert_eq!(*seen.lock().unwrap(), Some(None));
        assert_eq!(pending_count(), 0);
        // Same on a write's own thread after a reopen. The inner
        // drain seals again, so reopen before the threaded check.
        reopen();
        let seen_in_write = seen.clone();
        spawn("background-write-self-drain-threaded-test", move || {
            *seen_in_write.lock().unwrap() =
                Some(wait_idle_or_report(Duration::ZERO));
        })
        .unwrap()
        .join()
        .unwrap();
        assert_eq!(*seen.lock().unwrap(), Some(None));
        reopen();
        assert_next_write_is_threaded("background-write-after-self-drain-test");
    }

    #[test]
    fn notify_decision_only_when_a_waiter_can_proceed() {
        // Pure decision on a local state, no global count touched:
        // a finish notifies only if a registered waiter could
        // actually proceed, so the common no-waiter finish and
        // finishes that still leave every waiter blocked skip the
        // wakeup, while a waiter inside a write is released when
        // the count falls to its own writes, not only at zero.
        let mut state = State {
            pending: 0,
            sealed: false,
            drains: 0,
            reopen_after_drain: false,
            waiter_owns: Vec::new(),
            max_waiter_own: 0,
            max_waiter_count: 0,
        };
        assert!(!state.should_notify_waiters());
        state.register_waiter(0);
        state.pending = 1;
        assert!(!state.should_notify_waiters());
        state.pending = 0;
        assert!(state.should_notify_waiters());
        state.register_waiter(2);
        state.pending = 3;
        assert!(!state.should_notify_waiters());
        state.pending = 2;
        assert!(state.should_notify_waiters());
        // The largest exclusion is exact, not stale-high: once
        // the waiter that set it leaves, the remaining waiter's
        // own count governs, and it resets when the last waiter
        // leaves.
        state.unregister_waiter(2);
        assert_eq!(state.max_waiter_own, 0);
        state.pending = 1;
        assert!(!state.should_notify_waiters());
        state.pending = 0;
        assert!(state.should_notify_waiters());
        state.unregister_waiter(0);
        assert!(state.waiter_owns.is_empty());
        assert_eq!(state.max_waiter_own, 0);
        assert!(!state.should_notify_waiters());
    }

    #[test]
    fn a_lone_waiter_is_woken_singly_several_by_broadcast() {
        // Pure decision on a local state, no global count touched:
        // the finish that can release the only registered waiter
        // wakes that one singly instead of broadcasting, while
        // several waiters keep the broadcast — only the holder of
        // the maximum exclusion may be able to proceed, and a
        // single wake could reach a waiter that only re-blocks.
        // Finishes that release nobody wake nobody either way.
        let mut state = State {
            pending: 0,
            sealed: false,
            drains: 0,
            reopen_after_drain: false,
            waiter_owns: Vec::new(),
            max_waiter_own: 0,
            max_waiter_count: 0,
        };
        assert_eq!(state.waiter_notify(), WaiterNotify::None);
        state.register_waiter(2);
        state.pending = 3;
        assert_eq!(state.waiter_notify(), WaiterNotify::None);
        state.pending = 2;
        assert_eq!(state.waiter_notify(), WaiterNotify::One);
        state.register_waiter(0);
        assert_eq!(state.waiter_notify(), WaiterNotify::All);
        state.pending = 0;
        assert_eq!(state.waiter_notify(), WaiterNotify::All);
        // Back to one waiter, the single wake returns with it.
        state.unregister_waiter(2);
        assert_eq!(state.waiter_notify(), WaiterNotify::One);
        state.pending = 1;
        assert_eq!(state.waiter_notify(), WaiterNotify::None);
        state.unregister_waiter(0);
        state.pending = 0;
        assert_eq!(state.waiter_notify(), WaiterNotify::None);
    }

    #[test]
    fn notify_max_recomputed_when_highest_waiter_leaves() {
        // Regression: the cached maximum used to stay stale-high
        // after its waiter left while another remained, so every
        // later finish notified — waking the remaining waiter to
        // re-check and re-block each time — instead of only the
        // finish that could actually release it.
        let mut state = State {
            pending: 0,
            sealed: false,
            drains: 0,
            reopen_after_drain: false,
            waiter_owns: Vec::new(),
            max_waiter_own: 0,
            max_waiter_count: 0,
        };
        state.register_waiter(0);
        state.register_waiter(3);
        state.register_waiter(1);
        assert_eq!(state.max_waiter_own, 3);
        // A second waiter at the maximum keeps it when one of
        // them leaves; the last holder's exit drops it to the
        // next remaining waiter's count.
        state.register_waiter(3);
        state.unregister_waiter(3);
        assert_eq!(state.max_waiter_own, 3);
        state.unregister_waiter(3);
        assert_eq!(state.max_waiter_own, 1);
        // Finishes above the remaining maximum skip the wakeup;
        // the one that reaches it still notifies.
        state.pending = 2;
        assert!(!state.should_notify_waiters());
        state.pending = 1;
        assert!(state.should_notify_waiters());
        // Leaving out of maximum order, and an unregistered
        // count (the unwind path), disturb nothing.
        state.unregister_waiter(0);
        assert_eq!(state.max_waiter_own, 1);
        state.unregister_waiter(9);
        assert_eq!(state.max_waiter_own, 1);
        assert_eq!(state.waiter_owns.len(), 1);
        state.unregister_waiter(1);
        assert!(state.waiter_owns.is_empty());
        assert_eq!(state.max_waiter_own, 0);
    }

    #[test]
    fn max_waiter_count_tracks_the_holders_of_the_maximum() {
        // Regression guard for counting the maximum's holders
        // instead of scanning for one on every unregister at the
        // maximum: the count must stay exact through duplicate
        // maxima, a maximum of zero (where the first registration
        // joins the initial 0 rather than raising it), an
        // unregistered count, and the recompute when the last
        // holder leaves — or the cached maximum would go stale
        // and finishes would notify waiters that cannot proceed,
        // or worse, skip the finish that releases one.
        let mut state = State {
            pending: 0,
            sealed: false,
            drains: 0,
            reopen_after_drain: false,
            waiter_owns: Vec::new(),
            max_waiter_own: 0,
            max_waiter_count: 0,
        };
        state.register_waiter(0);
        state.register_waiter(0);
        assert_eq!((state.max_waiter_own, state.max_waiter_count), (0, 2));
        state.register_waiter(2);
        state.register_waiter(2);
        state.register_waiter(1);
        assert_eq!((state.max_waiter_own, state.max_waiter_count), (2, 2));
        // One holder leaving keeps the maximum; an unregistered
        // count disturbs neither field.
        state.unregister_waiter(2);
        assert_eq!((state.max_waiter_own, state.max_waiter_count), (2, 1));
        state.unregister_waiter(9);
        assert_eq!((state.max_waiter_own, state.max_waiter_count), (2, 1));
        assert_eq!(state.waiter_owns.len(), 4);
        // The last holder leaving recomputes both fields in one
        // pass, down through the zero maximum's two holders.
        state.unregister_waiter(2);
        assert_eq!((state.max_waiter_own, state.max_waiter_count), (1, 1));
        state.unregister_waiter(1);
        assert_eq!((state.max_waiter_own, state.max_waiter_count), (0, 2));
        state.pending = 1;
        assert!(!state.should_notify_waiters());
        state.pending = 0;
        assert!(state.should_notify_waiters());
        state.unregister_waiter(0);
        assert_eq!((state.max_waiter_own, state.max_waiter_count), (0, 1));
        state.unregister_waiter(0);
        assert!(state.waiter_owns.is_empty());
        assert_eq!((state.max_waiter_own, state.max_waiter_count), (0, 0));
        // Registering again after emptying starts from the same
        // initial maximum, whether at zero or above it.
        state.register_waiter(0);
        assert_eq!((state.max_waiter_own, state.max_waiter_count), (0, 1));
        state.unregister_waiter(0);
        state.register_waiter(3);
        assert_eq!((state.max_waiter_own, state.max_waiter_count), (3, 1));
        // A holder count already broken to zero must not underflow
        // on unregister (it runs during unwind, where a panic
        // aborts): it falls through to the recompute, restoring
        // both fields exactly from the remaining waiters.
        state.register_waiter(1);
        state.max_waiter_count = 0;
        state.unregister_waiter(3);
        assert_eq!((state.max_waiter_own, state.max_waiter_count), (1, 1));
        state.unregister_waiter(1);
        assert!(state.waiter_owns.is_empty());
        assert_eq!((state.max_waiter_own, state.max_waiter_count), (0, 0));
    }

    #[test]
    fn a_blocking_drain_inside_a_write_wakes_when_the_others_land() {
        let _serial = serial();
        // The zero-limit self-drain test above never blocks, so it
        // cannot prove the wakeup: this drain, inside a threaded
        // write, blocks on the condvar while one other write is in
        // flight, and must be woken when that write lands — the
        // count then equals its own write, not zero, which is
        // exactly the finish the notify decision must not skip.
        let other = begin();
        let (done, drained) = std::sync::mpsc::channel();
        let handle = spawn("background-write-blocking-self-drain-test", move || {
            let _ = done.send(wait_idle_or_report(Duration::from_secs(30)));
        })
        .unwrap();
        // Wait until the inner drain has actually registered, so
        // releasing `other` provably goes through the notify path
        // rather than the drain observing the lowered count first.
        let deadline = Instant::now() + Duration::from_secs(10);
        while lock_state().waiter_owns.len() != 1 {
            assert!(Instant::now() < deadline, "inner drain never registered");
            std::thread::sleep(Duration::from_millis(1));
        }
        drop(other);
        assert_eq!(
            drained.recv_timeout(Duration::from_secs(5)).unwrap(),
            None
        );
        handle.join().unwrap();
        assert!(lock_state().waiter_owns.is_empty());
        // The inner drain sealed; reopen as a restart would.
        reopen();
        assert_next_write_is_threaded("background-write-after-blocking-self-drain-test");
    }

    #[test]
    fn a_late_waiter_cannot_steal_a_lone_self_drains_wake() {
        let _serial = serial();
        // Regression: the lone-waiter wake was issued after the
        // finishing write released the lock, so a late waiter
        // could register and block in that gap and be the thread
        // `notify_one` picked. It re-blocked (the self-draining
        // write is still counted, above its own zero), and the
        // drain it stole the wake from stayed asleep with no
        // finisher left — the only write still counted was its
        // own, which cannot finish while it waits. The wake is
        // issued under the lock now, so no late waiter can
        // register between the decision and the wake. That gap
        // cannot be forced from a test, so this exercises the
        // mixed-own concurrent waiters around it in every order
        // scheduling allows: the late waiter registering before
        // the other write lands (broadcast), in the gap (the
        // stolen-wake order), or after it (sees the count still
        // above zero and blocks) must all release the drain
        // promptly and then be released itself once the
        // self-draining write finishes.
        let other = begin();
        let (done, drained) = std::sync::mpsc::channel();
        let handle = spawn("background-write-late-waiter-self-drain-test", move || {
            let _ = done.send(wait_idle_or_report(Duration::from_secs(30)));
        })
        .unwrap();
        // Wait until the inner drain is the lone registered
        // waiter, so the other write landing owes it the single
        // wake this regression is about.
        let deadline = Instant::now() + Duration::from_secs(10);
        while lock_state().waiter_owns.len() != 1 {
            assert!(Instant::now() < deadline, "inner drain never registered");
            std::thread::sleep(Duration::from_millis(1));
        }
        let (late_done, late_drained) = std::sync::mpsc::channel();
        let late = std::thread::spawn(move || {
            wait_until_idle();
            let _ = late_done.send(());
        });
        drop(other);
        assert_eq!(
            drained.recv_timeout(Duration::from_secs(5)).unwrap(),
            None
        );
        handle.join().unwrap();
        // The late waiter is released by the self-draining write
        // itself finishing, and nothing stays registered.
        late_drained.recv_timeout(Duration::from_secs(5)).unwrap();
        late.join().unwrap();
        assert!(lock_state().waiter_owns.is_empty());
        assert_eq!(pending_count(), 0);
        // The inner drain sealed; reopen as a restart would.
        reopen();
        assert_next_write_is_threaded("background-write-after-late-waiter-test");
    }

    #[test]
    fn self_write_count_is_per_thread_nests_and_restores_on_unwind() {
        let _serial = serial();
        // Regression guard for the const-initialized `SELF_WRITES`:
        // the count a drain excludes must start at zero on every
        // thread, nest for a sealed write spawning another inline,
        // stay invisible to other threads, and restore on drop —
        // including the unwind drop of a panicking write, or a
        // later drain on this thread would exclude writes that are
        // not its own and could return while they still run.
        assert_eq!(self_writes(), 0);
        {
            let _outer = SelfWrite::enter();
            assert_eq!(self_writes(), 1);
            {
                let _inner = SelfWrite::enter();
                assert_eq!(self_writes(), 2);
            }
            assert_eq!(self_writes(), 1);
            let other = std::thread::spawn(|| {
                assert_eq!(self_writes(), 0);
                let _write = SelfWrite::enter();
                assert_eq!(self_writes(), 1);
            });
            other.join().unwrap();
            assert_eq!(self_writes(), 1);
        }
        assert_eq!(self_writes(), 0);
        let panicked = std::panic::catch_unwind(|| {
            let _write = SelfWrite::enter();
            assert_eq!(self_writes(), 1);
            panic!("snapshot write failed");
        });
        assert!(panicked.is_err());
        assert_eq!(self_writes(), 0);
    }

    #[test]
    fn gives_up_at_the_limit() {
        let _serial = serial();
        let write = begin();
        assert!(!wait_idle(Duration::from_millis(10)));
        drop(write);
        assert!(wait_idle(Duration::from_secs(10)));
    }

    #[test]
    fn an_expired_limit_does_not_register_a_waiter() {
        let _serial = serial();
        // Regression: `wait_idle_count` registered its waiter before
        // checking the deadline, so a zero/expired limit that returns
        // without ever blocking still allocated `waiter_owns` (first
        // such wait), re-locked to unregister on drop, and briefly
        // made a finishing write notify for nobody. Shrink the
        // retained capacity away so a registration would have to
        // allocate again and become visible here.
        lock_state().waiter_owns.shrink_to_fit();
        assert_eq!(lock_state().waiter_owns.capacity(), 0);
        let write = begin();
        assert_eq!(wait_idle_or_report(Duration::ZERO), Some(1));
        assert!(lock_state().waiter_owns.is_empty());
        assert_eq!(lock_state().waiter_owns.capacity(), 0);
        drop(write);
        // The drain sealed; reopen as a restart would, and the count
        // is idle again with nothing left registered.
        reopen();
        assert!(wait_idle(Duration::ZERO));
        assert!(lock_state().waiter_owns.is_empty());
    }

    #[test]
    fn an_already_idle_drain_seals_without_entering_the_wait() {
        let _serial = serial();
        // Regression guard for the idle-at-seal fast path: the
        // seal hold itself must answer idle exactly when no write
        // besides the waiter's own is in flight, or the drain
        // would either return while another write still runs (a
        // write exit then abandons) or keep paying the bounded
        // wait's second lock and clock read on the stock run
        // whose waits count zero.
        let (drain, idle_at_seal) = Drain::begin(0);
        assert!(idle_at_seal);
        // Already idle: no guard, nothing registered, so the
        // return pays no drop lock to unregister.
        assert!(drain.is_none());
        assert_eq!(lock_state().drains, 0);
        // Another write in flight: not idle for a waiter with no
        // writes of its own, idle for the write itself.
        let other = begin();
        let (drain, idle_at_seal) = Drain::begin(0);
        assert!(!idle_at_seal);
        assert!(drain.is_some());
        assert_eq!(lock_state().drains, 1);
        drop(drain);
        assert_eq!(lock_state().drains, 0);
        let (drain, idle_at_seal) = Drain::begin(1);
        assert!(idle_at_seal);
        assert!(drain.is_none());
        assert_eq!(lock_state().drains, 0);
        drop(other);
        // Through the public drain: already idle returns `None`
        // at once yet still seals, so the next write lands inline
        // instead of starting a thread exit would abandon; and a
        // drain that is not idle still goes through the bounded
        // wait and reports what it gave up on.
        reopen();
        assert_eq!(wait_idle_or_report(Duration::ZERO), None);
        assert_sealed_write_lands_inline("background-write-idle-drain-sealed-test");
        reopen();
        let write = begin();
        assert_eq!(wait_idle_or_report(Duration::ZERO), Some(1));
        drop(write);
        reopen();
        assert_next_write_is_threaded("background-write-after-idle-drain-test");
    }

    #[test]
    fn an_idle_drain_registers_nothing_but_still_seals_and_cancels() {
        let _serial = serial();
        // Regression guard for skipping the registration (and
        // its drop lock) when the seal hold already observes
        // idle: the idle drain must still seal, must still
        // cancel a reopen deferred by an earlier waiting drain
        // (this shutdown is later), and must leave that drain's
        // registration exactly as it found it — or a restart
        // would unseal mid-drain, or the earlier drain's drop
        // would unregister a count it never took.
        let write = begin();
        let (waiting, idle_at_seal) = Drain::begin(0);
        assert!(!idle_at_seal);
        assert!(waiting.is_some());
        reopen();
        assert!(lock_state().reopen_after_drain);
        // Idle for the write itself: no guard, no registration,
        // but the deferred reopen is cancelled and the seal
        // stands.
        let (idle, idle_at_seal) = Drain::begin(1);
        assert!(idle_at_seal);
        assert!(idle.is_none());
        assert_eq!(lock_state().drains, 1);
        assert!(!lock_state().reopen_after_drain);
        assert!(lock_state().sealed);
        drop(waiting);
        assert_eq!(lock_state().drains, 0);
        // The cancelled reopen does not land when the waiting
        // drain returns: the next write still lands inline.
        drop(write);
        assert_sealed_write_lands_inline("background-write-idle-drain-cancel-test");
        reopen();
        assert_next_write_is_threaded("background-write-after-idle-drain-cancel-test");
        // Registering nothing also means an idle drain cannot
        // overflow the drain count, while a waiting one still
        // panics on overflow before sealing or cancelling a
        // deferred reopen.
        lock_state().drains = usize::MAX;
        let (idle, idle_at_seal) = Drain::begin(0);
        let drains_after = lock_state().drains;
        let sealed_after = lock_state().sealed;
        lock_state().drains = 0;
        assert!(idle_at_seal);
        assert!(idle.is_none());
        assert_eq!(drains_after, usize::MAX);
        assert!(sealed_after);
        reopen();
        let write = begin();
        lock_state().drains = usize::MAX;
        let panicked = std::panic::catch_unwind(|| Drain::begin(0));
        let sealed_after = lock_state().sealed;
        lock_state().drains = 0;
        drop(write);
        assert!(panicked.is_err());
        assert!(!sealed_after);
        assert!(wait_idle(Duration::ZERO));
    }

    #[test]
    fn a_blocking_wait_unregisters_before_it_returns() {
        let _serial = serial();
        // Regression guard for unregistering under the lock hold
        // that observed idle/the deadline instead of re-locking in
        // `Waiter`'s drop: both blocking exits must still remove
        // exactly their registration and reset the cached maximum,
        // or a leaked entry would make every later finish notify
        // for a waiter that already left. Poll for the registration
        // so each wait provably blocked before it is released.
        fn wait_for_waiters(expected: usize) {
            let deadline = Instant::now() + Duration::from_secs(10);
            while lock_state().waiter_owns.len() != expected {
                assert!(
                    Instant::now() < deadline,
                    "waiters never reached {expected}"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        // Unbounded wait, released by the write landing.
        let write = begin();
        let waiter = std::thread::spawn(wait_until_idle);
        wait_for_waiters(1);
        drop(write);
        waiter.join().unwrap();
        assert!(lock_state().waiter_owns.is_empty());
        assert_eq!(lock_state().max_waiter_own, 0);
        // Bounded wait that gives up at its limit while registered.
        let write = begin();
        assert_eq!(
            wait_idle_or_report(Duration::from_millis(10)),
            Some(1)
        );
        assert!(lock_state().waiter_owns.is_empty());
        assert_eq!(lock_state().max_waiter_own, 0);
        drop(write);
        // The drain sealed; reopen as a restart would, and the
        // next write is threaded again with nothing registered.
        reopen();
        assert_next_write_is_threaded("background-write-after-blocking-wait-test");
        assert!(lock_state().waiter_owns.is_empty());
    }
}
