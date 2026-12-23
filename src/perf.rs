//! velors performance helpers (origin: velors 072-perf).
//!
//! Std-only, no `crate::` imports, so this file unit-tests alone
//! (`rustc --edition 2021 --test src/perf.rs`, no cargo
//! needed). Wiring status
//! verified by grep of `src/` on 2026-12-16 — update this list
//! when wiring changes:
//!
//! WIRED in `server.rs`: `TickProfiler` (only 5 of 13 phases are
//! recorded — see `Phase::recorded_by_server`; `Total` is stamped
//! once per `tick_world`, which is what `measured_tps` reads),
//! `TickBudget::from_mspt` + `plan_chunk_flush` (chunk sends; the
//! plan's `prefetch` list and the budget's
//! `visibility_scan`/`item_sync` flags still have no consumer —
//! prefetch runs on its own thread path in `server.rs`, bounded
//! there, not by `chunk_prefetch`), `plan_eviction` (caller
//! passes a constant distance, so it currently evicts
//! oldest-first only), `visibility_diff`, `pool_plan`, and
//! `TransportWindow` (now fully fed: `can_send` gate plus
//! `on_event`/`sample`/`note_sent`/`observe` in `session_task`,
//! with RakNet loss signals drained into `TransportEvent`s).
//!
//! Readout/composition APIs also have zero external callers
//! and owe no wiring: `measured_tps(_window)`, `mspt_opt`,
//! `implied_tps(_opt)`, `is_stale`, `last_tick_age_ms`,
//! `recent_mspt`/`recent_p95_ms`, `weighted_avg_ms`,
//! `unattributed_ms`, `hottest`, `recorded_phases`,
//! `total_samples`, `from_mspt_at`, `thread_role`,
//! `ChunkAuditSnapshot::verdict`/`gen_proven_off_tick`/
//! `violations`/`unknown_thread_work`, the `RingStats`
//! `_opt`/`window_*` readouts, `TransportWindow::window_bytes`/
//! `observe_with_timeout` (direct `on_ack`/`on_loss`/
//! `on_timeout` are reached via `on_event`), and the
//! `TpsSnapshot`/`ChunkAuditSnapshot`/`SERVER_READY_HOOKS`
//! types themselves. They are consumed through `report()`,
//! `tps_snapshot()`, and `chunk_audit_report()`; listing them
//! as hooks would invent call sites nobody needs.
//!
//! NOT WIRED (zero callers outside this file, re-grepped
//! 2026-12-16; this lane is perf.rs only): the
//! chunk-generation audit hooks (`set_thread_role`,
//! `audit_chunk_work`, `ChunkWorkTimer`,
//! `chunk_audit_snapshot`/`chunk_audit_report`; QA gate:
//! `snapshot.verdict() == "off-tick"`, see
//! `ChunkAuditSnapshot::gen_proven_off_tick`),
//! `TickBudget::from_profiler`,
//! `TickProfiler::with_target_tps`/`set_target_tps`,
//! `PhaseClock`/`record_lap` (the 8 unrecorded phases), and
//! `TickProfiler::tps_snapshot`. (`ThreadRoleGuard` and
//! `reset_chunk_audit` are scoped-thread/test utilities, and
//! `TransportWindow::event_counts`/`stall_age_secs` are
//! QA/log readouts: zero callers is fine for those, they are
//! not production wiring owed.) `SERVER_READY_HOOKS` below is
//! the exact integrator checklist for all of them: signature +
//! call site, one entry per edit, pinned by test. Until the
//! integrator calls them, audit counters stay at zero — and
//! `chunk_audit_report` says so explicitly, because zero here
//! means "unmeasured", NOT "generation is off the tick thread".
//! Known on-tick chunk-work paths the audit exists to catch
//! (grep 2026-12-16): `flush_chunk_queue` (join `send_chunks`
//! and dimension-change first chunks) and `resend_chunks` call
//! `chunk_packets_parallel` synchronously, so the tick thread
//! blocks waiting on the pool even though generation itself is
//! parallel; `World::block`/`block_runtime`/`surface_height`/
//! `biome_at` call `World::chunk`, which generates synchronously
//! on the caller's thread on a cache miss (gameplay reads of an
//! uncached chunk therefore generate ON the tick thread). The
//! steady-state streaming path (`flush_all_chunk_queues`) is
//! the one place that already never waits: cache hits only via
//! `plan_chunk_flush`, misses deferred + prefetched.
//!
//! TPS HONESTY (2026-12-16): every quotable TPS/MSPT figure
//! in this file is `Option` until measured —
//! `measured_tps`, `implied_tps`, `mspt_opt`, `tps_snapshot`
//! all return `None` before the ticks exist, and `report()`
//! prints `n/a`, never a perfect target rate or 0.00 ms.
//! Measured-but-stale is the same trap one step later: a
//! frozen server's last window is history, so live consumers
//! (plugin JSON, `/tps`) must quote
//! `TpsSnapshot::current_measured_tps`/`current_mspt`
//! (`None` when stale), never the raw `measured_*`/`mspt`
//! fields without the `stale`/`last_tick_age_ms` label.
//! Negative durations are broken instrumentation, not instant
//! ticks: they are dropped like NaN/inf, never clamped to
//! 0.0 ms (which read as perfect implied TPS).
//! The bare-`f32` survivors (`mspt`, `recent_mspt`,
//! `RingStats::avg_ms`/`window_max_ms`, `unattributed_ms`)
//! are arithmetic feeds for `TickBudget`/internal math only:
//! 0.0 there means "no samples", and quoting one as a
//! measurement is a bug. The production path does NOT use
//! this API yet, so live TPS is still dishonest outside this
//! file (grep 2026-12-16): `Game::tps_mspt` in `server.rs`
//! returns 20.0 with zero samples, caps measured TPS at 20.0
//! regardless of tick-rate/sprint, and spans up to 18000 tick
//! timestamps (~15 min at 20 TPS; MSPT durations cap at 1200)
//! while `/tps` in `commands.rs` labels it "last 1m";
//! `ContextSnapshot::default` seeds `tps: 20.0`; the plugin
//! snapshot JSON feeds `tps_mspt().0/.1` raw. Server owed:
//! the `tps-snapshot` hook below (snapshot builder +
//! `plugin_snapshot` + `ContextSnapshot` fields becoming
//! `Option<f64>` defaulting to `None`, `/tps` relabelled to
//! the real window). Until that lands, no live TPS number
//! from this server may be quoted as measured.
//!
//! DELETED in that audit as truly unused (zero references
//! outside this file in `src/`, `tests/`, `examples/`):
//! `PacketBatcher`, `NameCache`, `ChunkMemo`, `stride_due`,
//! `PhoneDefaults`/`view_area_chunks`, and the `FxHasher`/
//! `FxHashMap` family (entities/worldgen already carry their
//! own fast hashers). Re-add from git history if a caller
//! actually appears; do not re-add speculatively.
//!
//! Why the wired parts exist — measured 2026-12-15: chunk
//! generation is ~10^2 ms/chunk, so any design where the tick
//! thread *waits* for generation cannot hold 20 TPS while
//! streaming. The patterns: (1) never block the tick on chunk
//! gen — send cache hits, prefetch misses on the pool, poll
//! next tick; (2) build packets lazily, only for visibility
//! transitions; (3) size thread pools from one budget that
//! reserves cores for the tick thread and (on Android) the
//! Bedrock client rendering on the same SoC; (4) evict caches
//! incrementally, never clear-all (a clear-all is a
//! regeneration storm); (5) bound unacked chunk batches with
//! an AIMD window so a stalled client cannot accumulate them
//! without limit.

use std::collections::HashSet;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Server-ready hooks: exact integrator checklist (zero callers today)
// ---------------------------------------------------------------------------

/// One unwired-but-ready hook: what to call, and exactly where.
/// This exists so wiring is a checklist, not a design decision
/// re-made at each site (the failure mode that left 8 phases
/// unrecorded and the chunk audit at zero). When an entry is
/// wired, DELETE it here in the same change and update the
/// header list — a stale entry claiming "zero callers" for a
/// wired hook is the same dishonesty as a stale TPS number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServerHook {
    /// Hook name (unique; test-pinned).
    pub name: &'static str,
    /// Exact call expression to insert.
    pub call: &'static str,
    /// Exact site in `server.rs` (function, not line: lines drift).
    pub site: &'static str,
    /// Why / what breaks if it is skipped or done wrong.
    pub note: &'static str,
}

/// Every perf hook with zero callers outside this file as of
/// 2026-12-16, in wiring order (roles before timers, target
/// rate before budget). Sites verified by grep of `server.rs`
/// on that date.
pub const SERVER_READY_HOOKS: &[ServerHook] = &[
    ServerHook {
        name: "thread-role-tick",
        call: "crate::perf::set_thread_role(crate::perf::ThreadRole::Tick)",
        site: "Game::run, first line (velors-tick thread)",
        note: "Without it tick-thread chunk work counts as Unknown, never as a violation.",
    },
    ServerHook {
        name: "thread-role-chunk-pool",
        call: ".start_handler(|_| crate::perf::set_thread_role(crate::perf::ThreadRole::ChunkPool))",
        site: "start_server make_pool, chunk pool only (entity pool: ThreadRole::Other; global pool: Other)",
        note: "make_pool is shared: parameterize the role, do not mark entity workers ChunkPool.",
    },
    ServerHook {
        name: "thread-role-prefetch",
        call: "crate::perf::set_thread_role(crate::perf::ThreadRole::Other)",
        site: "flush_all_chunk_queues velors-chunk-prefetch spawn + spawn-warmup thread",
        note: "Prefetch thread only waits on the pool; generation itself is pool work.",
    },
    ServerHook {
        name: "audit-generate",
        call: "let _t = crate::perf::ChunkWorkTimer::start(crate::perf::ChunkWorkKind::Generate);",
        site: "World::chunk, immediately after the cache-miss check; drop(_t) right after the generate if/else, before eviction",
        note: "Covers gameplay block reads generating on the tick thread. Without the early drop the duration also includes eviction + edit-overlay (violation count still right, ms overstated). Timer is #[must_use]: bind it, never bare-call it.",
    },
    ServerHook {
        name: "audit-encode",
        call: "let _t = crate::perf::ChunkWorkTimer::start(crate::perf::ChunkWorkKind::Encode);",
        site: "World::chunk_packet, around ONLY the level_chunk_packet/encode_dimension_chunk expression: inside the retry loop after self.chunk(..) returns, and again at the final uncached encode after the loop",
        note: "Per encode attempt (retries re-encode). Wrapping the whole loop body would bill nested Generate time to Encode as well; the post-loop encode is a second site, not covered by the in-loop timer.",
    },
    ServerHook {
        name: "audit-blocking-wait",
        call: "let _t = crate::perf::ChunkWorkTimer::start(crate::perf::ChunkWorkKind::BlockingWait);",
        site: "World::chunk_packets_parallel, entry",
        note: "Tick-thread callers (flush_chunk_queue, resend_chunks) record the MSPT stall; rayon install may also run tasks on the calling thread, which audit-generate then catches.",
    },
    ServerHook {
        name: "audit-cache-hit-miss",
        call: "crate::perf::audit_chunk_work(if hit { crate::perf::ChunkWorkKind::CacheHitSend } else { crate::perf::ChunkWorkKind::CacheMissDeferred }, 0.0)",
        site: "flush_all_chunk_queues, per planned chunk in plan.send / deferred",
        note: "Hit rate only; cache hits alone never prove generation is off-tick (verdict stays no-generation-observed).",
    },
    ServerHook {
        name: "target-tps-init",
        call: "profiler: crate::perf::TickProfiler::with_target_tps(cfg.tick_rate as f32),",
        site: "Game::new struct literal, replacing profiler: TickProfiler::new() (tick_rate: cfg.tick_rate is in the same literal)",
        note: "Config tick-rate is 1..=100; without this the report judges every server against 20 TPS / 50ms.",
    },
    ServerHook {
        name: "target-tps-reload",
        call: "self.profiler.set_target_tps(fresh.tick_rate as f32)",
        site: "config reload, beside self.tick_rate = fresh.tick_rate",
        note: "Same value, same place: rate and profiler target must never diverge.",
    },
    ServerHook {
        name: "target-tps-command",
        call: "self.profiler.set_target_tps(rate as f32)",
        site: "Effect::Tick(TickEffect::Rate(rate)) handler, beside self.tick_rate = rate",
        note: "/tick rate clamps 1..=1000; sprint/freeze need no call (measured TPS is uncapped, staleness is reported).",
    },
    ServerHook {
        name: "budget-from-profiler",
        call: "crate::perf::TickBudget::from_profiler(&self.profiler, self.total_ticks)",
        site: "flush_all_chunk_queues, replacing TickBudget::from_mspt(self.profiler.mspt(), ..p95..)",
        note: "Recent-20 window + target rate; the 240-tick feed throttles streaming for ~12s after a stall ends.",
    },
    ServerHook {
        name: "phase-lap-chain",
        call: "let mut clock = crate::perf::PhaseClock::start(); .. self.profiler.record_lap(Phase::X, &mut clock);",
        site: "tick_world section boundaries (Phase::wiring_site per phase)",
        note: "One lap chain attributes the whole tick; MsgDrain/Visibility need their own clock (outside/nested).",
    },
    ServerHook {
        name: "tps-snapshot",
        call: "let s = game.profiler.tps_snapshot(); // live figures: s.current_measured_tps() / s.current_mspt()",
        site: "snapshot builder replacing Game::tps_mspt AND plugin_snapshot JSON (tps/mspt keys: current_measured_tps()/current_mspt() as Option, null when None — raw measured_tps/mspt only beside stale+last_tick_age_ms); commands.rs ContextSnapshot tps/mspt/mspt_min/mspt_max become Option<f64> defaulting None (not 20.0/0.0), print sites (/tps /perf /jfr /debug /timings /spark) render n/a on None, /tps drops its false 'last 1m' label for the snapshot window (<=240 ticks)",
        note: "tps_mspt defaults to 20.0 with zero samples and caps at 20.0 over up to 18000 stamps regardless of tick-rate/sprint; tps_snapshot is Option-honest, window-labelled, and carries mspt_min/mspt_max/mspt_samples for the old tuple. Feeding only the snapshot builder leaves plugin JSON and command defaults lying; feeding raw measured_tps leaves a frozen server quoting its last window as current forever.",
    },
];

// ---------------------------------------------------------------------------
// Tick phase profiler
// ---------------------------------------------------------------------------

/// One named slice of `tick_world` (plus message drain, which
/// is *not* counted in MSPT but delays ticks just the same).
///
/// HONESTY (2026-12-15 grep of `server.rs`): only 5 of these 13
/// phases are ever recorded — `ChunkFlush`, `Entities`,
/// `Containers`, `BlockEngines`, `Total`
/// (`Phase::recorded_by_server`). The other 8 (`MsgDrain`,
/// `Players`, `Visibility`, `Vehicles`, `Spawners`, `Autosave`,
/// `Plugins`, `Other`) have no `record` call site: their time
/// lands in `Total` only, so recorded phase averages do NOT
/// sum to MSPT and `hottest()` can only name a recorded phase.
/// `report()` states the recorded count for the same reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Phase {
    MsgDrain = 0,
    Players,
    ChunkFlush,
    Entities,
    Visibility,
    Vehicles,
    Containers,
    BlockEngines, // block_tick + redstone + pressure plates
    Spawners,
    Autosave,
    Plugins,
    Other,
    Total,
}

pub const PHASE_COUNT: usize = Phase::Total as usize + 1;

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Phase::MsgDrain => "msg-drain",
            Phase::Players => "players",
            Phase::ChunkFlush => "chunk-flush",
            Phase::Entities => "entities",
            Phase::Visibility => "visibility",
            Phase::Vehicles => "vehicles",
            Phase::Containers => "containers",
            Phase::BlockEngines => "block-engines",
            Phase::Spawners => "spawners",
            Phase::Autosave => "autosave",
            Phase::Plugins => "plugins",
            Phase::Other => "other",
            Phase::Total => "total",
        }
    }
    pub const ALL: [Phase; PHASE_COUNT] = [
        Phase::MsgDrain, Phase::Players, Phase::ChunkFlush,
        Phase::Entities, Phase::Visibility, Phase::Vehicles,
        Phase::Containers, Phase::BlockEngines, Phase::Spawners,
        Phase::Autosave, Phase::Plugins, Phase::Other, Phase::Total,
    ];
    /// Whether `server.rs` actually records this phase today
    /// (2026-12-15). Keep in sync with the `profiler.record`
    /// call sites; the test below pins the count at 5/13 so a
    /// wiring change has to update this deliberately.
    pub const fn recorded_by_server(self) -> bool {
        matches!(
            self,
            Phase::ChunkFlush
                | Phase::Entities
                | Phase::Containers
                | Phase::BlockEngines
                | Phase::Total
        )
    }
    /// BH-perf: phases are NOT all disjoint slices of `Total`,
    /// so summing every recorded phase double-counts.
    /// `Visibility` runs inside `tick_entities` (nested in
    /// `Entities`); `MsgDrain` runs in `Game::run` before
    /// `tick_world` (outside `Total` entirely). Only
    /// `TopLevel` phases may be summed against `Total` — see
    /// `TickProfiler::unattributed_ms`.
    pub const fn nesting(self) -> PhaseNesting {
        match self {
            Phase::MsgDrain => PhaseNesting::OutsideTotal,
            Phase::Visibility => PhaseNesting::NestedInEntities,
            Phase::Total => PhaseNesting::Total,
            _ => PhaseNesting::TopLevel,
        }
    }
    /// BH-perf: exact integrator site for recording this phase
    /// (server.rs, 2026-12-15 layout). One `PhaseClock` lap
    /// chain down `tick_world` covers the top-level sections
    /// in order; `MsgDrain`/`Visibility` need their own
    /// start/lap because they do not sit in that chain.
    pub const fn wiring_site(self) -> &'static str {
        match self {
            Phase::MsgDrain => "Game::run drain loop (outside tick_world/Total)",
            Phase::Players => "tick_world per-player loop (queue_chunks..tick_portals)",
            Phase::ChunkFlush => "tick_world flush_all_chunk_queues (recorded)",
            Phase::Entities => "tick_world tick_entities (recorded; includes Visibility)",
            Phase::Visibility => "sync_mob_visibility inside tick_entities (nested, own clock)",
            Phase::Vehicles => "tick_world tick_vehicles + tick_attached_support",
            Phase::Containers => "tick_world tick_containers (recorded)",
            Phase::BlockEngines => "tick_world tick_block_engines (recorded)",
            Phase::Spawners => "tick_world tick_spawners/trial_spawners/conduits",
            Phase::Autosave => "tick_world tick_autosave",
            Phase::Plugins => "tick_world plugin snapshot/tick/apply + server.tick fire",
            Phase::Other => "tick_world remainder lap (weather/resets/scheduled)",
            Phase::Total => "tick_world tick_start..end (recorded)",
        }
    }
}

/// BH-perf: how a `Phase` relates to `Phase::Total` (see
/// `Phase::nesting`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseNesting {
    /// Disjoint slice of `Total`; summable against it.
    TopLevel,
    /// Inside `Entities`; recording it is a breakdown of that
    /// phase, never an addition to it.
    NestedInEntities,
    /// Real delay, but not inside `tick_world`/`Total`.
    OutsideTotal,
    Total,
}

/// BH-perf: sequential lap timer for wiring the unrecorded
/// phases. A `&mut TickProfiler` RAII guard cannot span
/// `self.tick_entities()` etc. (the profiler lives on `Game`),
/// and a fresh `phase_start` per section is how 8 phases ended
/// up unrecorded. One clock, lapped at each section boundary:
/// `let mut clock = PhaseClock::start(); <players>
/// profiler.record_lap(Phase::Players, &mut clock); ...`
/// Each lap measures since the previous lap, so a full chain
/// attributes the whole tick with no gaps or overlaps.
#[derive(Clone, Copy, Debug)]
#[must_use = "a PhaseClock that is never lapped records nothing"]
pub struct PhaseClock {
    last: Instant,
    /// BH-perf6: credited time from `rewind`, kept apart from
    /// `last` instead of subtracted from the `Instant`:
    /// `Instant - Duration` panics on overflow, so a rewind
    /// larger than the monotonic clock's age (a bogus/huge
    /// credit from broken upstream math, up to
    /// `Duration::MAX`) crashed the caller instead of
    /// recording one absurd lap that `RingStats::push`
    /// then caps like any other absurd sample. Accumulated
    /// saturating, consumed by the next lap, dropped by
    /// `reset`; `elapsed_ms` reports it without consuming.
    credit: Duration,
}

impl PhaseClock {
    pub fn start() -> Self {
        Self { last: Instant::now(), credit: Duration::ZERO }
    }
    pub fn from_instant(last: Instant) -> Self {
        Self { last, credit: Duration::ZERO }
    }
    /// Milliseconds since start/last lap; resets the lap point.
    pub fn lap_ms(&mut self) -> f32 {
        let now = Instant::now();
        let ms = (now.duration_since(self.last).as_secs_f32()
            + self.credit.as_secs_f32()) * 1000.0;
        self.last = now;
        self.credit = Duration::ZERO;
        ms
    }
    /// Milliseconds since start/last lap, without resetting.
    pub fn elapsed_ms(&self) -> f32 {
        (self.last.elapsed().as_secs_f32()
            + self.credit.as_secs_f32()) * 1000.0
    }
    pub fn reset(&mut self) {
        self.last = Instant::now();
        self.credit = Duration::ZERO;
    }
    /// Rewind the lap point (tests / crediting a section that
    /// started before the clock was created). Never panics:
    /// an oversized credit saturates (see `credit`).
    pub fn rewind(&mut self, by: Duration) {
        self.credit = self.credit.saturating_add(by);
    }
}

const RING: usize = 240; // 12 s at 20 TPS

/// Fixed-size ring of millisecond samples; zero allocation.
#[derive(Debug)]
pub struct RingStats {
    buf: [f32; RING],
    head: usize,
    len: usize,
    /// Lifetime maximum (never decays). `report()` does NOT use
    /// this next to windowed avg/p95 any more — that pairing
    /// read as "current worst tick" forever after one spike.
    /// Use `window_max_ms()` for the ring window.
    pub max_ms: f32,
    /// Lifetime count of samples over the budget they were
    /// pushed with (never decays; see `over_budget_window`).
    pub over_budget: u64,
    pushes: u64,
    /// BH-perf-acc: running sum of the ring window, so
    /// `avg_ms`/`mspt` are O(1). The old form re-summed all
    /// 240 samples on every call, and `flush_all_chunk_queues`
    /// calls `profiler.mspt()` once per player slice per tick
    /// (the loop repeats while slices progress, so one tick
    /// paid the 240-add sum many times for an unchanged
    /// window). Standalone bench (rustc -O, this VM, 240
    /// samples, 2M calls): ~0.46-0.61us/call re-summing vs
    /// ~9ns/call from the running sum. `f64`, not `f32`: the
    /// window sum reaches ~8.6e8 with capped samples, where
    /// f32 add/subtract on every push would visibly drift;
    /// f64 keeps the error far below the f32 result's own
    /// resolution over any realistic push count.
    sum_ms: f64,
    /// BH-perf5: one-entry percentile cache for the tick hot
    /// path. `flush_all_chunk_queues` in `server.rs` asks for
    /// `percentile_ms(0.95)` once per player slice per tick
    /// (the flush loop repeats while slices progress), but
    /// the `Total` window cannot change mid-flush — `Total`
    /// is recorded at the end of `tick_world` — so every
    /// slice after the first paid a 240-sample copy +
    /// `select_nth_unstable` (~2.6us, see `percentile_of`)
    /// to recompute the identical value. The cache is keyed
    /// by `pushes` (any accepted sample moves it; rejected
    /// NaN/negative samples do not, and the window is
    /// unchanged for those too), plus the `(n, rank)` pair
    /// packed with the value in `pct_cache_state`
    /// (`value_bits | rank << 32 | n << 40`; rank/n <= 240).
    /// Atomics, not `Cell`, so `RingStats`/`TickProfiler`
    /// stay `Sync`: concurrent readers of one window all
    /// compute the same value for a given `(n, rank)`, and
    /// the state is a single atomic word, so a reader can
    /// never observe a torn (rank, value) pair. `push`
    /// needs `&mut self`, so no writer can change the
    /// window under a reader. Key 0 = empty; the cache is
    /// bypassed when `pushes` is 0 or saturated at
    /// `u64::MAX` (there the key would stop moving while
    /// the window keeps changing, and a hit would be stale
    /// forever). Standalone bench (rustc -O, this VM, 240
    /// samples, 2M calls): ~50-58ns/call cached vs
    /// ~3.8-5.8us/call recomputing (alternating-q thrash
    /// as the uncached proxy; VM under parallel load).
    pct_cache_key: AtomicU64,
    pct_cache_state: AtomicU64,
}

// Manual Clone: the cache atomics are not Clone, but their
// contents are plain data — a clone has the identical window,
// so a copied cache entry is valid for it verbatim.
impl Clone for RingStats {
    fn clone(&self) -> Self {
        Self {
            buf: self.buf,
            head: self.head,
            len: self.len,
            max_ms: self.max_ms,
            over_budget: self.over_budget,
            pushes: self.pushes,
            sum_ms: self.sum_ms,
            pct_cache_key: AtomicU64::new(
                self.pct_cache_key.load(Ordering::Relaxed)),
            pct_cache_state: AtomicU64::new(
                self.pct_cache_state.load(Ordering::Relaxed)),
        }
    }
}

impl Default for RingStats {
    fn default() -> Self {
        Self { buf: [0.0; RING], head: 0, len: 0, max_ms: 0.0,
               over_budget: 0, pushes: 0, sum_ms: 0.0,
               pct_cache_key: AtomicU64::new(0),
               pct_cache_state: AtomicU64::new(0) }
    }
}

impl RingStats {
    pub fn push(&mut self, ms: f32, budget_ms: f32) {
        // BH-laneQ: a NaN/inf sample (clock glitch, 0/0 upstream)
        // poisoned avg/p95 forever — every comparison against NaN
        // is false, so TickBudget read it as "idle" and piled
        // optional work onto a saturated tick. Drop non-finite.
        // BH-wave5: drop negatives too instead of clamping to
        // 0.0 — a negative duration is broken instrumentation,
        // and clamped it dragged MSPT down and read as perfect
        // implied TPS. (A genuine 0.0 sample still counts.)
        if !ms.is_finite() || ms < 0.0 {
            return;
        }
        // Saturate absurd-but-finite samples (a suspended
        // process resuming mid-tick): 240 x 1e38 would overflow
        // the f32 avg sum to inf and poison MSPT/TickBudget.
        let ms = ms.min(3_600_000.0);
        self.pushes = self.pushes.saturating_add(1);
        // Keep the window sum exact: a full ring evicts the
        // sample at `head` (the oldest) for the new one.
        if self.len == RING {
            self.sum_ms += ms as f64 - self.buf[self.head] as f64;
        } else {
            self.sum_ms += ms as f64;
        }
        self.buf[self.head] = ms;
        self.head = (self.head + 1) % RING;
        self.len = (self.len + 1).min(RING);
        if ms > self.max_ms { self.max_ms = ms; }
        // Saturate like `pushes` above (and the TransportWindow
        // event counters): `+= 1` panics on overflow in debug
        // and wraps the lifetime count toward zero in release,
        // so report() would quote a lifetime over-count that
        // silently restarted. `over_budget` is pub, so the
        // ceiling is reachable without 2^64 ticks.
        if ms > budget_ms {
            self.over_budget = self.over_budget.saturating_add(1);
        }
    }
    pub fn len(&self) -> usize { self.len }
    pub fn is_empty(&self) -> bool { self.len == 0 }
    /// Lifetime samples accepted (ring holds the last `RING`).
    /// The ratio of two phases' push counts is how often one
    /// runs per tick of the other — see `weighted_avg_ms`.
    pub fn total_pushes(&self) -> u64 { self.pushes }
    /// Max over the current ring window only (decays as old
    /// spikes rotate out, unlike the lifetime `max_ms` field).
    /// 0.0 when empty — arithmetic only; quote
    /// `window_max_ms_opt` instead.
    pub fn window_max_ms(&self) -> f32 {
        self.buf[..self.len].iter().copied().fold(0.0, f32::max)
    }
    /// Window min, or `None` before the first sample.
    pub fn window_min_ms_opt(&self) -> Option<f32> {
        self.buf[..self.len].iter().copied()
            .reduce(f32::min)
    }
    /// Window max, or `None` before the first sample (a
    /// genuine 0.0 ms sample still reads `Some(0.0)`).
    pub fn window_max_ms_opt(&self) -> Option<f32> {
        if self.len == 0 { None } else { Some(self.window_max_ms()) }
    }
    /// Samples in the current window strictly over `budget_ms`
    /// (non-finite budget counts none). This is the number
    /// `report()` pairs with windowed avg/p95.
    pub fn over_budget_window(&self, budget_ms: f32) -> usize {
        if !budget_ms.is_finite() { return 0; }
        self.buf[..self.len].iter().filter(|&&v| v > budget_ms).count()
    }
    /// BH-perf14: `window_max_ms_opt` + `over_budget_window`
    /// in one pass over the ring. `report()` quotes the pair
    /// together on every command snapshot, and the two
    /// separate scans each walked all 240 samples with a
    /// serial fold/filter chain. Exact same values, in the
    /// same order: max folds from 0.0 with `f32::max`, and a
    /// non-finite budget counts none (mapped to +inf, which
    /// no finite ring sample exceeds — `push` drops
    /// non-finite samples, so the count is still 0).
    fn window_max_and_over(
        &self, budget_ms: f32,
    ) -> (Option<f32>, usize) {
        if self.len == 0 { return (None, 0); }
        let budget_ms = if budget_ms.is_finite() {
            budget_ms
        } else {
            f32::INFINITY
        };
        let mut max = 0.0f32;
        let mut over = 0usize;
        for &v in &self.buf[..self.len] {
            max = max.max(v);
            over += (v > budget_ms) as usize;
        }
        (Some(max), over)
    }
    /// BH-perf14: `window_min_ms_opt` + `window_max_ms_opt`
    /// in one pass, for `tps_snapshot` (which quoted both
    /// from two 240-sample scans). Exact same values: min
    /// folds in ring order (starting from +inf yields the
    /// first sample verbatim, `-0.0` included, as the
    /// `reduce` form did), max folds from 0.0 as before.
    fn window_min_max_opt(&self) -> (Option<f32>, Option<f32>) {
        if self.len == 0 { return (None, None); }
        let mut min = f32::INFINITY;
        let mut max = 0.0f32;
        for &v in &self.buf[..self.len] {
            min = min.min(v);
            max = max.max(v);
        }
        (Some(min), Some(max))
    }
    /// Most recent sample, if any.
    pub fn last_ms(&self) -> Option<f32> {
        if self.len == 0 { None }
        else { Some(self.buf[(self.head + RING - 1) % RING]) }
    }
    /// Average of the most recent `n` samples (all of them if
    /// fewer). Reacts/recovers in `n` ticks where the full
    /// 240-sample `avg_ms` lags for up to 12 s at 20 TPS —
    /// `TickBudget::from_profiler` feeds on this so chunk
    /// streaming is not throttled long after a stall ends.
    /// BH-perf7: the most recent `n` samples (already clamped
    /// to `len`) as at most two contiguous slices, oldest
    /// first. The old recent-window reads indexed
    /// `buf[(head + RING - 1 - i) % RING]` per sample —
    /// modulo + bounds check + a serial f32 add chain, paid
    /// on every `recent_mspt` call (`TickBudget::from_profiler`
    /// asks once per player slice, and unlike the p95 beside
    /// it this average has no cache) and on every
    /// recent-percentile cache miss. Standalone bench
    /// (rustc -O, this VM, n=20, head rotating, 5M calls):
    /// avg 121.5 -> 43.7 ns/call, percentile fill
    /// 123.0 -> 41.5 ns/call. Sum order changes from
    /// newest-first to oldest-first, so `recent_avg_ms` may
    /// differ by an f32 ulp from the old form; the sample
    /// set is identical, and percentile selection is
    /// order-insensitive, hence exact.
    fn recent_window(&self, n: usize) -> (&[f32], &[f32]) {
        let start = (self.head + RING - n) % RING;
        let first = (RING - start).min(n);
        (&self.buf[start..start + first], &self.buf[..n - first])
    }
    pub fn recent_avg_ms(&self, n: usize) -> f32 {
        let n = n.min(self.len);
        if n == 0 { return 0.0; }
        let (a, b) = self.recent_window(n);
        (a.iter().sum::<f32>() + b.iter().sum::<f32>()) / n as f32
    }
    /// Nearest-rank percentile over the most recent `n` samples.
    pub fn recent_percentile_ms(&self, n: usize, q: f32) -> f32 {
        let n = n.min(self.len);
        if n == 0 { return 0.0; }
        self.percentile_cached(n, q, || {
            let mut tmp = [0.0f32; RING];
            let (a, b) = self.recent_window(n);
            tmp[..a.len()].copy_from_slice(a);
            tmp[a.len()..n].copy_from_slice(b);
            percentile_of(&mut tmp[..n], q)
        })
    }
    /// BH-perf5: percentile through the one-entry cache (see
    /// the `pct_cache_key` field doc). `n == self.len` (the
    /// full window) and a recent-`n` read share an entry only
    /// when they really are the same sample set. The key is
    /// stored last with `Release` and read first with
    /// `Acquire`, so a hit always sees the state word that
    /// was published with that key (or a concurrent
    /// same-window writer's, which holds the same value for
    /// the same `(n, rank)`).
    fn percentile_cached(
        &self, n: usize, q: f32, compute: impl FnOnce() -> f32,
    ) -> f32 {
        let rank = percentile_rank(n, q);
        let pushes = self.pushes;
        if pushes == 0 || pushes == u64::MAX {
            return compute();
        }
        if self.pct_cache_key.load(Ordering::Acquire) == pushes {
            let state = self.pct_cache_state.load(Ordering::Relaxed);
            if state >> 32 == (rank as u64) | ((n as u64) << 8) {
                return f32::from_bits(state as u32);
            }
        }
        let value = compute();
        let state = (value.to_bits() as u64)
            | ((rank as u64) << 32)
            | ((n as u64) << 40);
        self.pct_cache_state.store(state, Ordering::Relaxed);
        self.pct_cache_key.store(pushes, Ordering::Release);
        value
    }
    /// Window average; 0.0 when empty (arithmetic only —
    /// quote `avg_ms_opt`, unmeasured is not instant).
    pub fn avg_ms(&self) -> f32 {
        if self.len == 0 { return 0.0; }
        (self.sum_ms / self.len as f64) as f32
    }
    pub fn avg_ms_opt(&self) -> Option<f32> {
        if self.len == 0 { None } else { Some(self.avg_ms()) }
    }
    /// Nearest-rank percentile, `q` in 0..=1 (NaN `q` reads as
    /// the median instead of silently returning the minimum).
    /// Selects from a stack copy (no full sort; see
    /// `percentile_of`).
    pub fn percentile_ms(&self, q: f32) -> f32 {
        if self.len == 0 { return 0.0; }
        // BH-perf5: cached per window (see `pct_cache_key`):
        // the per-player-slice flush loop re-asks this exact
        // question against an unchanged window every slice.
        self.percentile_cached(self.len, q, || {
            let mut tmp = [0.0f32; RING];
            tmp[..self.len].copy_from_slice(&self.buf[..self.len]);
            percentile_of(&mut tmp[..self.len], q)
        })
    }
    /// Reset the lifetime max AND lifetime over-budget count
    /// (window samples/pushes are kept, so `report()`'s
    /// "lifetime" figures then date from this reset).
    pub fn reset_max(&mut self) { self.max_ms = 0.0; self.over_budget = 0; }
}

/// Nearest-rank index (1-based) for `q` over `n` samples.
/// NaN/inf `q` reads as the median, out-of-range `q` clamps —
/// normalized here so the percentile cache key (which stores
/// the rank, not `q`) treats `q = 2.0` and `q = 1.0`, or NaN
/// and `0.5`, as the same question.
fn percentile_rank(n: usize, q: f32) -> usize {
    let q = if q.is_finite() { q.clamp(0.0, 1.0) } else { 0.5 };
    ((q * n as f32).ceil() as usize).clamp(1, n.max(1))
}

fn percentile_of(s: &mut [f32], q: f32) -> f32 {
    if s.is_empty() { return 0.0; }
    let rank = percentile_rank(s.len(), q);
    // BH-perf (watchdog 0520): nearest-rank needs only the
    // element at `rank - 1`, not a full ordering — and this is
    // on the tick hot path: `flush_all_chunk_queues` in
    // server.rs recomputes `TickBudget` per player slice per
    // tick, feeding it `percentile_ms(0.95)` over the 240-tick
    // ring each time. Measured standalone (rustc -O, 240
    // samples, 200k calls, this VM): full sort 17.6us/call,
    // `select_nth_unstable` 2.6us/call (~6.7x), identical
    // result. BH-perf5: repeats against an unchanged window
    // now hit the one-entry cache in `percentile_cached`
    // instead of re-selecting. Ring samples are finite by
    // construction (`push` drops NaN/inf/negative and caps
    // the rest, `buf` is private, and the only callers are
    // the two `RingStats` percentile methods), so the
    // comparator is a total order and the selected element
    // is exactly the sorted one, duplicates included; the
    // old pre-scan for non-finite samples (a second O(n)
    // pass on every miss) guarded a state `push` already
    // makes unreachable, and is gone.
    *s.select_nth_unstable_by(rank - 1, |a, b| {
        a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
    }).1
}

/// Per-phase MSPT profiler, owned by `Game` in `server.rs`.
/// Only the 5 phases in `Phase::recorded_by_server` are fed
/// today (4 `tick_world` sections + `Total`); wrapping the
/// remaining sections is integrator work in `server.rs`, not
/// something this file can do. `report()` is the perf payload
/// surfaced to commands.
#[derive(Clone, Debug)]
pub struct TickProfiler {
    phases: [RingStats; PHASE_COUNT],
    pub tick_budget_ms: f32,
    /// Configured tick rate the implied-TPS math is judged
    /// against (20 unless `set_target_tps` is wired to
    /// `/tick rate` / config `tick-rate`). Sanitized on read:
    /// a pub-field NaN/zero assignment reads as 20, never as
    /// "infinite TPS is fine".
    pub target_tps: f32,
    /// Wall-clock stamps of the last `RING` `Total` records.
    /// MSPT alone cannot give TPS: message drain and
    /// `tick_sessions` run outside `tick_world`/`Total`, and a
    /// frozen/paused server keeps presenting its last MSPT as
    /// current. Intervals between these stamps are the real
    /// tick period, drain/sleep included (`measured_tps`), and
    /// the newest stamp is the staleness check
    /// (`last_tick_age_ms`).
    total_stamps: [Option<Instant>; RING],
    stamps_head: usize,
}

/// Honest TPS/MSPT snapshot (see `TickProfiler::tps_snapshot`).
/// `measured_*` is the real tick rate over its stated window
/// (uncapped: sprint exceeds target legitimately);
/// `implied_tps` is headroom from MSPT alone, capped at
/// target, and excludes drain/session time outside
/// `tick_world`. Neither is a number before it is measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TpsSnapshot {
    pub measured_tps: Option<f32>,
    pub measured_ticks: usize,
    pub measured_span_secs: f32,
    pub implied_tps: Option<f32>,
    pub mspt: Option<f32>,
    /// Window min/max MSPT (same <=240-tick window as
    /// `mspt`), `None` before the first tick. These plus
    /// `mspt_samples` are the honest replacement for the
    /// `(tps, mspt, min, max, samples)` tuple `Game::tps_mspt`
    /// returns today with 20.0/0.0 defaults.
    pub mspt_min: Option<f32>,
    pub mspt_max: Option<f32>,
    /// Ticks in the MSPT window (<=240; 0 = unmeasured).
    pub mspt_samples: usize,
    pub target_tps: f32,
    pub last_tick_age_ms: Option<f32>,
    /// Last tick is old: figures are history (frozen/paused).
    pub stale: bool,
}

impl TpsSnapshot {
    /// Measured TPS as a *current* figure: `None` before it
    /// is measured AND when stale. This (not the raw
    /// `measured_tps` field) is what live consumers — plugin
    /// JSON, `/tps`, snapshot builder — may quote; the raw
    /// field is the last window's history and must travel
    /// with `stale`/`last_tick_age_ms` when quoted at all.
    pub fn current_measured_tps(&self) -> Option<f32> {
        if self.stale { None } else { self.measured_tps }
    }
    /// Implied TPS as a current figure (see above).
    pub fn current_implied_tps(&self) -> Option<f32> {
        if self.stale { None } else { self.implied_tps }
    }
    /// MSPT as a current figure (see above). `mspt_min`/
    /// `mspt_max` are window history of the same age: quote
    /// them only when this returns `Some`, or label stale.
    pub fn current_mspt(&self) -> Option<f32> {
        if self.stale { None } else { self.mspt }
    }
}

impl Default for TickProfiler {
    fn default() -> Self { Self::new() }
}

impl TickProfiler {
    pub fn new() -> Self {
        Self::with_target_tps(20.0)
    }
    /// Profiler already judged against the configured tick
    /// rate, for the `Game::new` struct literal where a
    /// post-construction `set_target_tps` call cannot go
    /// (see `SERVER_READY_HOOKS` entry `target-tps-init`).
    /// Invalid rates read as 20, same as `set_target_tps`
    /// ignoring them.
    pub fn with_target_tps(tps: f32) -> Self {
        let mut p = Self {
            phases: Default::default(),
            tick_budget_ms: 50.0,
            target_tps: 20.0,
            total_stamps: [None; RING],
            stamps_head: 0,
        };
        p.set_target_tps(tps);
        p
    }
    /// Sanitized target tick rate (see field doc).
    pub fn target_tps(&self) -> f32 {
        if self.target_tps.is_finite() && self.target_tps > 0.0 {
            // BH-perf8: clamp the low end too, not just the
            // 1000 ceiling. Config tick-rate is 1..=100 and
            // `/tick rate` is 1..=1000 (see SERVER_READY_HOOKS),
            // so below 1 is broken input, not a slow server —
            // and unclamped it overflowed: a tiny positive
            // target (1e-40) made `period_ms`/`tick_budget_ms`
            // infinite, `is_stale` never fire (age > inf is
            // false), implied TPS read 0, and
            // `TickBudget::from_mspt_at` granted the idle-max
            // budget with `optional_ms = inf` even at
            // 10_000 ms load (thresholds scaled to inf).
            self.target_tps.clamp(1.0, 1000.0)
        } else {
            20.0
        }
    }
    /// Integrator hook for `/tick rate` and config reload:
    /// sets the target rate AND the per-tick budget to match,
    /// so implied TPS / over-budget stop assuming 20 TPS /
    /// 50 ms on a server configured otherwise. Invalid rates
    /// are ignored (previous target kept).
    pub fn set_target_tps(&mut self, tps: f32) {
        if tps.is_finite() && tps > 0.0 {
            // Same 1..=1000 clamp as the getter (BH-perf8):
            // storing a tiny positive rate verbatim set
            // `tick_budget_ms` to infinity here.
            self.target_tps = tps.clamp(1.0, 1000.0);
            self.tick_budget_ms = 1000.0 / self.target_tps;
        }
    }
    /// Target tick period in ms (50 at 20 TPS).
    pub fn period_ms(&self) -> f32 { 1000.0 / self.target_tps() }
    /// BH-lane13: `tick_budget_ms` is pub, so a NaN/zero/negative
    /// assignment must not poison over-budget accounting (every
    /// comparison against NaN is false: nothing ever over budget).
    fn budget_ms(&self) -> f32 {
        if self.tick_budget_ms.is_finite() && self.tick_budget_ms > 0.0 {
            self.tick_budget_ms
        } else {
            50.0
        }
    }
    pub fn record_ms(&mut self, phase: Phase, ms: f32) {
        // Stamp only samples RingStats will accept (finite,
        // non-negative): a stamp without a sample (or the
        // reverse) desyncs measured_tps_window's tick count
        // from the stamps it spans.
        if phase == Phase::Total && ms.is_finite() && ms >= 0.0 {
            self.total_stamps[self.stamps_head] = Some(Instant::now());
            self.stamps_head = (self.stamps_head + 1) % RING;
        }
        // Phase budgets are fractions of the tick; only Total is
        // judged against the full 50 ms.
        let budget = if phase == Phase::Total {
            self.budget_ms()
        } else {
            self.budget_ms() * 0.5
        };
        self.phases[phase as usize].push(ms, budget);
    }
    pub fn record(&mut self, phase: Phase, started: Instant) {
        self.record_ms(phase, started.elapsed().as_secs_f32() * 1000.0);
    }
    /// BH-perf: record one `PhaseClock` lap (see its doc).
    pub fn record_lap(&mut self, phase: Phase, clock: &mut PhaseClock) {
        let ms = clock.lap_ms();
        self.record_ms(phase, ms);
    }
    /// A phase's average cost *per tick*, weighting sporadic
    /// phases by how often they actually run. `avg_ms` alone
    /// is cost per *recorded* sample: an autosave recorded
    /// every 600 ticks at 30 ms has avg 30 ms but costs
    /// 0.05 ms/tick, and summing raw averages (the old
    /// `unattributed_ms`/`hottest`) credited it with 600x its
    /// real share. Weight = phase pushes / Total pushes,
    /// capped at 1 (a phase recorded more often than Total,
    /// e.g. per player, is not discounted — its raw average
    /// already understates it; see `report` sample counts).
    pub fn weighted_avg_ms(&self, phase: Phase) -> f32 {
        let total = self.stats(Phase::Total).total_pushes();
        let st = self.stats(phase);
        if total == 0 || st.is_empty() { return 0.0; }
        let w = (st.total_pushes() as f32 / total as f32).min(1.0);
        st.avg_ms() * w
    }
    /// BH-perf: average `Total` time not attributed to any
    /// recorded top-level phase. This is where the 8
    /// unrecorded phases hide today; as they get wired it
    /// must shrink toward the lap-chain remainder (`Other`).
    /// Nested (`Visibility`) and outside-total (`MsgDrain`)
    /// phases are excluded — summing them would double-count
    /// and could drive this negative on a fully wired server.
    /// Averages are over each phase's own ring, so this is an
    /// indicator, not an exact per-tick identity. Bare 0.0
    /// before the first tick is arithmetic only (`report()`
    /// prints n/a there).
    pub fn unattributed_ms(&self) -> f32 {
        let mut weighted = [0.0f32; PHASE_COUNT];
        for p in Phase::ALL {
            if p.nesting() == PhaseNesting::TopLevel {
                weighted[p as usize] = self.weighted_avg_ms(p);
            }
        }
        self.unattributed_from(&weighted)
    }
    /// BH-perf14: `unattributed_ms` over weighted averages
    /// the caller already computed (`report()` builds the
    /// per-phase rows from the same values, so recomputing
    /// all ten top-level weights there was pure repeat).
    /// Same `Phase::ALL` summation order, same result.
    fn unattributed_from(
        &self, weighted: &[f32; PHASE_COUNT],
    ) -> f32 {
        let attributed: f32 = Phase::ALL.iter().copied()
            .filter(|p| p.nesting() == PhaseNesting::TopLevel)
            .map(|p| weighted[p as usize])
            .sum();
        (self.mspt() - attributed).max(0.0)
    }
    /// Lifetime `Total` samples (ticks profiled).
    pub fn total_samples(&self) -> u64 {
        self.stats(Phase::Total).total_pushes()
    }
    /// Measured TPS from `Total` record stamps over the last
    /// `k` ticks (whole ring if `k` is larger): real tick
    /// period including drain/sessions/sleep, unlike
    /// `implied_tps` which assumes ticks run back-to-back at
    /// MSPT cost. `None` with fewer than 2 stamps. NOT capped
    /// at target: `/tick sprint` legitimately exceeds it, and
    /// capping would hide exactly that. Note the stamps are
    /// taken at end of `tick_world`, so this is period-accurate
    /// in steady state but a single interval straddles two
    /// ticks' outside-Total work.
    pub fn measured_tps(&self, k: usize) -> Option<f32> {
        self.measured_tps_window(k).map(|(tps, _, _)| tps)
    }
    /// `measured_tps` with its evidence: `(tps, ticks, span_secs)`.
    /// A bare TPS number hides its window — 240 ticks at 20 TPS
    /// is 12 s of history (a freeze inside it depresses the
    /// figure long after recovery), 240 ticks in a sprint is a
    /// fraction of a second. Callers quoting TPS must quote
    /// the window with it; `report()` does.
    pub fn measured_tps_window(
        &self, k: usize,
    ) -> Option<(f32, usize, f32)> {
        let n = k.min(self.stats(Phase::Total).len()).min(RING);
        if n < 2 { return None; }
        let last = self.total_stamps[(self.stamps_head + RING - 1) % RING]?;
        let first = self.total_stamps[(self.stamps_head + RING - n) % RING]?;
        let span = last.duration_since(first).as_secs_f32();
        if span > 0.0 {
            Some(((n - 1) as f32 / span, n, span))
        } else {
            None
        }
    }
    /// True when the newest tick is old enough that every
    /// figure here is history, not current load (frozen,
    /// paused, or stalled server). One definition, shared by
    /// `report()` and `tps_snapshot()` so they cannot disagree.
    pub fn is_stale(&self) -> bool {
        self.stale_for_age(self.last_tick_age_ms())
    }
    /// BH-perf14: the one staleness definition, over an age
    /// the caller already read. `report()` and
    /// `tps_snapshot()` quote the age beside the flag, and
    /// each used to read the clock twice — once inside
    /// `is_stale`, once for the quoted age — so the flag and
    /// the age beside it could straddle the threshold and
    /// disagree, besides paying two clock reads per call.
    fn stale_for_age(&self, age_ms: Option<f32>) -> bool {
        match age_ms {
            Some(age) => age > self.period_ms() * 2.0 && age > 250.0,
            None => false,
        }
    }
    /// Milliseconds since the last `Total` record, or `None`
    /// before the first tick. A large age with a healthy MSPT
    /// means frozen/paused/stalled — the MSPT is history, not
    /// current load, and `report()` flags it as stale.
    pub fn last_tick_age_ms(&self) -> Option<f32> {
        self.total_stamps[(self.stamps_head + RING - 1) % RING]
            .map(|t| t.elapsed().as_secs_f32() * 1000.0)
    }
    /// Recent-window MSPT (last 20 ticks = 1 s at 20 TPS) and
    /// its p95: the fast-reacting pair `TickBudget` should
    /// consume instead of the 240-tick window.
    pub fn recent_mspt(&self) -> f32 {
        self.stats(Phase::Total).recent_avg_ms(20)
    }
    pub fn recent_p95_ms(&self) -> f32 {
        self.stats(Phase::Total).recent_percentile_ms(20, 0.95)
    }
    pub fn stats(&self, phase: Phase) -> &RingStats {
        &self.phases[phase as usize]
    }
    /// MSPT (avg total, last <=240 ticks) and the TPS it implies
    /// if ticks ran back-to-back at the average cost, judged
    /// against `target_tps`. This is a headroom indicator, NOT
    /// measured TPS (drain/sessions/sleep/freeze are outside
    /// `Total`): use `measured_tps` for the real rate.
    /// Bare MSPT for arithmetic feeds (`TickBudget`); 0.0
    /// before the first tick. Never quote it — `mspt_opt` /
    /// `tps_snapshot` are the quotable forms.
    pub fn mspt(&self) -> f32 { self.stats(Phase::Total).avg_ms() }
    /// MSPT, or `None` before the first tick. `mspt()` alone
    /// reads 0.0 both for "no ticks yet" and for a genuinely
    /// instant tick; only this form may be quoted as a number.
    pub fn mspt_opt(&self) -> Option<f32> {
        if self.stats(Phase::Total).is_empty() {
            None
        } else {
            Some(self.mspt())
        }
    }
    /// Implied TPS, or `None` before the first tick. The
    /// pre-2026-12-16 behaviour returned the target rate with
    /// zero samples: a server that had never ticked reported
    /// a perfect 20/20. Unmeasured is not perfect, so there
    /// is deliberately no bare-`f32` form any more (the old
    /// `implied_tps() -> f32` had zero callers outside this
    /// file when it was removed, grep 2026-12-16).
    pub fn implied_tps(&self) -> Option<f32> {
        self.implied_tps_for(self.mspt_opt(), self.target_tps())
    }
    /// BH-perf14: `implied_tps` over the MSPT/target the
    /// caller already read (`tps_snapshot` quotes all three;
    /// recomputing each was repeat arithmetic, and the
    /// period is `1000.0 / target` exactly as `period_ms`
    /// computes it from the same sanitized target).
    fn implied_tps_for(
        &self, mspt: Option<f32>, target: f32,
    ) -> Option<f32> {
        let m = mspt?;
        if m <= 0.0 {
            Some(target)
        } else {
            Some((1000.0 / m.max(1000.0 / target)).min(target))
        }
    }
    /// Alias kept for callers already written against the
    /// `_opt` name; identical to `implied_tps`.
    pub fn implied_tps_opt(&self) -> Option<f32> {
        self.implied_tps()
    }
    /// One honest TPS/MSPT snapshot for commands and the
    /// server snapshot builder (see `SERVER_READY_HOOKS`
    /// entry `tps-snapshot`): every figure is `Option` until
    /// measured, measured TPS carries its window, and
    /// `stale` marks frozen/paused history. Replaces
    /// `Game::tps_mspt`, which defaults to and caps at 20.0.
    pub fn tps_snapshot(&self) -> TpsSnapshot {
        // BH-perf14: each figure read once — min/max from a
        // single ring pass (`window_min_max_opt`), implied
        // TPS from the MSPT/target quoted beside it, and
        // `stale` judged on the very age quoted in
        // `last_tick_age_ms` (one clock read, so the flag
        // and the age cannot straddle the threshold).
        let measured = self.measured_tps_window(RING);
        let total = self.stats(Phase::Total);
        let mspt = self.mspt_opt();
        let target_tps = self.target_tps();
        let (mspt_min, mspt_max) = total.window_min_max_opt();
        let last_tick_age_ms = self.last_tick_age_ms();
        TpsSnapshot {
            measured_tps: measured.map(|(tps, _, _)| tps),
            measured_ticks: measured.map(|(_, n, _)| n).unwrap_or(0),
            measured_span_secs: measured.map(|(_, _, s)| s).unwrap_or(0.0),
            implied_tps: self.implied_tps_for(mspt, target_tps),
            mspt,
            mspt_min,
            mspt_max,
            mspt_samples: total.len(),
            target_tps,
            last_tick_age_ms,
            stale: self.stale_for_age(last_tick_age_ms),
        }
    }
    /// Worst recorded *top-level* phase by per-tick weighted
    /// average share (see `weighted_avg_ms`). Unrecorded
    /// phases (8/13 today) can never win —
    /// a slow unrecorded section shows up only as Total >> sum
    /// of recorded phases in `report()`.
    pub fn hottest(&self) -> Option<(Phase, f32)> {
        // Top-level only, per-tick weighted: nested Visibility
        // could previously "win" over the Entities phase that
        // contains it, outside-total MsgDrain could win over
        // phases inside the tick it delays, and a sporadic
        // phase's per-run average could win over every-tick
        // work. All three read as "this slice of MSPT", which
        // none of them is.
        Phase::ALL.iter().copied()
            .filter(|p| p.nesting() == PhaseNesting::TopLevel)
            .map(|p| (p, self.weighted_avg_ms(p)))
            .filter(|(_, a)| *a > 0.0)
            .max_by(|a, b| a.1.partial_cmp(&b.1)
                .unwrap_or(std::cmp::Ordering::Equal))
    }
    /// Phases with at least one sample. On a live server this
    /// is 5/13 today (see `Phase::recorded_by_server`); less
    /// before the first tick completes.
    pub fn recorded_phases(&self) -> usize {
        Phase::ALL.iter()
            .filter(|p| !self.stats(**p).is_empty())
            .count()
    }
    pub fn report(&self) -> String {
        use std::fmt::Write as _;
        let total = self.stats(Phase::Total);
        let budget = self.budget_ms();
        // Windowed max / over-count next to windowed avg/p95;
        // lifetime figures are labelled as such (they never
        // decay, so unlabelled they read as current load).
        // Implied TPS and MSPT are n/a before the first tick:
        // zero samples must not read as a perfect target rate
        // or as instant 0.00ms ticks.
        // Target/budget print exact: {:.0} rounded a 19.5 TPS
        // target to "/20" and a 33.3ms budget (30 TPS) to
        // "33ms" while the over-count used the real value.
        // BH-perf14: this runs on every command snapshot
        // (`perf_report` in `ContextSnapshot`), and the old
        // form paid a temporary `String` per segment/row
        // (`push_str(&format!(..))`, plus the `exact`/`ms`
        // closures), two 240-sample ring scans for the
        // window max / over-count pair, a heap `Vec` for at
        // most 12 phase rows, ten recomputed weighted
        // averages inside `unattributed_ms`, a second
        // `recorded_phases` walk, and two clock reads for
        // the stale flag + quoted age. Now: one reserved
        // buffer written in place, one ring pass
        // (`window_max_and_over`), rows in a stack array,
        // weighted averages + recorded count computed once
        // and shared with `unattributed_from`, one age read
        // judged by `stale_for_age`, and the audit line
        // written straight into the buffer. The output is
        // byte-identical to the old form.
        let write_exact = |out: &mut String, v: f32| {
            if v.fract() == 0.0 {
                let _ = write!(out, "{v:.0}");
            } else {
                let _ = write!(out, "{v:.1}");
            }
        };
        let write_ms = |out: &mut String, v: Option<f32>| match v {
            Some(v) => {
                let _ = write!(out, "{v:.2}ms");
            }
            None => out.push_str("n/a"),
        };
        let (window_max, over_window) =
            total.window_max_and_over(budget);
        let total_samples = self.total_samples();
        let mut out = String::with_capacity(640);
        out.push_str("MSPT avg ");
        write_ms(&mut out, self.mspt_opt());
        let _ = write!(
            out, " (last {} ticks, recent20 ", total.len());
        write_ms(&mut out, if total.is_empty() {
            None
        } else {
            Some(self.recent_mspt())
        });
        out.push_str(") p95 ");
        write_ms(&mut out, if total.is_empty() {
            None
        } else {
            Some(total.percentile_ms(0.95))
        });
        out.push_str(" max ");
        write_ms(&mut out, window_max);
        out.push_str(", implied TPS ");
        match self.implied_tps() {
            Some(tps) => {
                let _ = write!(out, "{tps:.1}/");
                write_exact(&mut out, self.target_tps());
            }
            None => {
                out.push_str("n/a/");
                write_exact(&mut out, self.target_tps());
                out.push_str(" (no ticks yet)");
            }
        }
        let _ = write!(
            out, ", {over_window} of last {} ticks over ",
            total.len());
        write_exact(&mut out, budget);
        let _ = write!(
            out, "ms (lifetime: {total_samples} ticks, max ");
        write_ms(&mut out, if total_samples == 0 {
            None
        } else {
            Some(total.max_ms)
        });
        let _ = write!(out, ", {} over)", total.over_budget);
        // Measured TPS always carries its window (ticks + span):
        // the full ring is ~12s at 20 TPS but a fraction of a
        // second in a sprint, and a freeze inside the window
        // depresses it until those stamps rotate out.
        match self.measured_tps_window(RING) {
            Some((tps, n, span)) => {
                let _ = write!(
                    out,
                    " | measured TPS {tps:.1} \
                     (last {n} ticks over {span:.1}s)");
            }
            None => out.push_str(" | measured TPS n/a (<2 ticks)"),
        }
        let age_ms = self.last_tick_age_ms();
        if self.stale_for_age(age_ms) {
            // Frozen/paused/stalled: every figure above is
            // history until ticks resume, measured included.
            let _ = write!(
                out,
                " | STALE: last tick {:.1}s ago \
                 (figures historical)",
                age_ms.unwrap_or(0.0) / 1000.0);
        }
        let mut weighted = [0.0f32; PHASE_COUNT];
        let mut recorded = 0usize;
        for p in Phase::ALL {
            if !self.stats(p).is_empty() {
                recorded += 1;
            }
            weighted[p as usize] = self.weighted_avg_ms(p);
        }
        let mut rows =
            [(Phase::Total, 0.0f32, 0.0f32, 0usize);
             PHASE_COUNT - 1];
        let mut nrows = 0usize;
        for p in Phase::ALL.iter().copied()
            .filter(|p| *p != Phase::Total)
        {
            let w = weighted[p as usize];
            // BH-perf15: decide inclusion before the p95.
            // The old form ran `percentile_ms(0.95)` for
            // every phase, including rows it then dropped
            // (a tiny every-tick phase under the 0.01ms
            // weighted/raw floor): each such phase paid a
            // ring copy + select on every report whose
            // window had moved since the last one (the
            // one-entry cache only helps repeats against
            // an unchanged window), for a value never
            // printed. Included rows compute the identical
            // p95, so the output is byte-identical.
            if w >= 0.01
                || (p.nesting() != PhaseNesting::TopLevel
                    && self.stats(p).avg_ms() >= 0.01)
            {
                rows[nrows] = (
                    p,
                    w,
                    self.stats(p).percentile_ms(0.95),
                    self.stats(p).len(),
                );
                nrows += 1;
            }
        }
        rows[..nrows].sort_by(|a, b| b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal));
        for &(p, weighted_avg, p95, n) in &rows[..nrows] {
            let raw = self.stats(p).avg_ms();
            match p.nesting() {
                PhaseNesting::TopLevel => {
                    let _ = write!(
                        out, " | {} {weighted_avg:.2}/{p95:.2}ms",
                        p.name());
                    // Sporadic phase: weighted is per-tick
                    // share, raw is cost when it runs (the
                    // spike). Show both, they differ wildly.
                    if raw > weighted_avg * 1.5 && raw >= 0.01 {
                        let _ = write!(
                            out,
                            " ({raw:.2}ms when run, n={n})");
                    }
                }
                // Nested/outside rows are breakdowns/delays,
                // not slices of MSPT: label them so nobody
                // sums the row list against Total.
                PhaseNesting::NestedInEntities => {
                    let _ = write!(
                        out,
                        " | {} {raw:.2}/{p95:.2}ms \
                         (inside entities)",
                        p.name());
                }
                PhaseNesting::OutsideTotal => {
                    let _ = write!(
                        out,
                        " | {} {raw:.2}/{p95:.2}ms \
                         (outside total)",
                        p.name());
                }
                PhaseNesting::Total => {}
            }
        }
        // BH-D: never let the phase rows read as a full tick
        // breakdown while most phases are unrecorded.
        // BH-perf: name the unattributed remainder explicitly
        // (nested/outside-total phases excluded, see
        // `unattributed_ms`) so a slow unrecorded section is
        // a number, not an inference.
        // Unattributed is n/a before the first tick too:
        // 0.00ms there would read as "fully attributed".
        out.push_str(" | unattributed ");
        if total.is_empty() {
            out.push_str("n/a");
        } else {
            let _ = write!(
                out, "{:.2}ms",
                self.unattributed_from(&weighted));
        }
        let _ = write!(
            out,
            " | phases {recorded}/{PHASE_COUNT} recorded \
             (rest in total only) | ");
        write_chunk_audit_report(&mut out);
        out
    }
}

// ---------------------------------------------------------------------------
// Adaptive budgets: spend the tick where it is cheap
// ---------------------------------------------------------------------------

/// How much optional work this tick may start, derived from recent
/// MSPT. The rule that fixes streaming TPS: when ticks are already
/// over budget, optional work (chunk sends beyond cache hits,
/// visibility scans, item-move sync) shrinks to zero instead of
/// piling onto an overloaded tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TickBudget {
    /// Milliseconds of optional work allowed this tick.
    pub optional_ms: f32,
    /// Max chunks to *send* (cache hits only) per player.
    pub chunk_sends: usize,
    /// Max chunk generations to *start* on the pool (prefetch).
    pub chunk_prefetch: usize,
    /// Advisory: run the full mob-visibility scan this tick.
    /// No consumer in `server.rs` as of 2026-12-15 — the scan
    /// runs unconditionally; this flag changes nothing yet.
    pub visibility_scan: bool,
    /// Advisory: send item-entity movement sync this tick.
    /// Likewise unconsumed as of 2026-12-15.
    pub item_sync: bool,
}

impl TickBudget {
    /// 20 TPS / 50 ms period, as before. Callers on a server
    /// with a different configured rate should use
    /// `from_profiler` (or `from_mspt_at`): judging a 10 TPS
    /// server's healthy 60 ms ticks against 45 ms "saturated"
    /// throttles chunk streaming forever, and a 40 TPS server
    /// gets optional work piled onto already-late ticks.
    pub fn from_mspt(avg_mspt: f32, p95_mspt: f32, tick: u64) -> Self {
        Self::from_mspt_at(avg_mspt, p95_mspt, tick, 20.0)
    }
    /// `from_mspt` with thresholds scaled to the target tick
    /// period (saturated = 90% of period, etc.). Invalid
    /// target reads as 20 TPS.
    pub fn from_mspt_at(
        avg_mspt: f32, p95_mspt: f32, tick: u64, target_tps: f32,
    ) -> Self {
        let period = if target_tps.is_finite() && target_tps > 0.0 {
            // 1..=1000, matching `TickProfiler::target_tps`
            // (BH-perf8): a tiny positive rate scaled every
            // threshold and `optional_ms` to infinity, so a
            // saturated tick read as idle-max.
            1000.0 / target_tps.clamp(1.0, 1000.0)
        } else {
            50.0
        };
        let scale = period / 50.0;
        // Headroom against the worse of avg/p95: spikes are what
        // the player feels as "TPS very low".
        // BH-laneQ: non-finite input must read as saturated, not
        // idle (NaN comparisons are all false and fell through to
        // the maximum-work budget). Negative inputs are likewise
        // broken instrumentation, not an idle server.
        let load = if avg_mspt.is_finite() && p95_mspt.is_finite()
            && avg_mspt >= 0.0 && p95_mspt >= 0.0
        {
            avg_mspt.max(p95_mspt * 0.75)
        } else {
            f32::MAX
        };
        if load >= 45.0 * scale {
            // Saturated: protect the tick. Still prefetch so the
            // cache warms while we wait, and scan visibility every
            // 4th tick so mobs do not pop in late forever.
            Self { optional_ms: 0.0, chunk_sends: 2, chunk_prefetch: 8,
                   visibility_scan: tick % 4 == 0, item_sync: tick % 4 == 0 }
        } else if load >= 30.0 * scale {
            Self { optional_ms: 4.0 * scale, chunk_sends: 4, chunk_prefetch: 16,
                   visibility_scan: tick % 2 == 0, item_sync: tick % 2 == 0 }
        } else if load >= 15.0 * scale {
            Self { optional_ms: 8.0 * scale, chunk_sends: 8, chunk_prefetch: 24,
                   visibility_scan: true, item_sync: true }
        } else {
            Self { optional_ms: 12.0 * scale, chunk_sends: 12, chunk_prefetch: 32,
                   visibility_scan: true, item_sync: true }
        }
    }
    /// Preferred feed: recent-20-tick avg/p95 at the profiler's
    /// target rate. The current `server.rs` call site passes
    /// the 240-tick window avg/p95 to `from_mspt`, so after a
    /// stall burst the budget stays saturated for up to ~12 s
    /// of healthy ticks (p95 of 240 needs >12 bad ticks to
    /// move, then needs them to rotate out) and chunk sends
    /// crawl during recovery. One-line integrator change in
    /// `flush_all_chunk_queues`:
    /// `TickBudget::from_profiler(&self.profiler, self.total_ticks)`.
    /// Caveat either way: the budget is recomputed per player
    /// slice inside the flush loop, so `chunk_sends` bounds a
    /// slice, not a whole tick — the loop's 6/10 ms time
    /// budget is the real per-tick bound there.
    pub fn from_profiler(profiler: &TickProfiler, tick: u64) -> Self {
        if profiler.total_samples() == 0 || profiler.is_stale() {
            // Unmeasured is not idle: recent MSPT reads 0.0
            // before the first tick, which used to grant the
            // maximum-work budget to the very first flush.
            // Stale is not idle either: after a freeze/stall
            // the recent window is pre-freeze history (see
            // `TpsSnapshot::current_mspt`), so a healthy-looking
            // window must not pile maximum optional work onto
            // the first tick back — current load is unknown
            // until a fresh `Total` lands, one tick later.
            // Saturated tier still sends its 2-chunk floor and
            // prefetches, so streaming starts, just bounded.
            return Self::from_mspt_at(
                f32::NAN, f32::NAN, tick, profiler.target_tps());
        }
        Self::from_mspt_at(
            profiler.recent_mspt(),
            profiler.recent_p95_ms(),
            tick,
            profiler.target_tps(),
        )
    }
}

// ---------------------------------------------------------------------------
// Chunk streaming plan: the tick thread never waits for generation
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChunkFlushPlan {
    /// Indices into the queue to send now (all cache hits).
    pub send: Vec<usize>,
    /// Indices to start generating on the pool (prefetch).
    pub prefetch: Vec<usize>,
    /// Queue entries left for later ticks.
    pub deferred: usize,
}

/// Plan one player's chunk flush. `cached[i]` = packet already in
/// the packet cache (sending it costs only a clone + batch).
/// Misses are *never* generated synchronously here — they go to
/// `prefetch` and become sends on a later tick once cached. This
/// replaces the current first-slice-always-runs behaviour, where
/// one slice of 4 uncached chunks blocks the tick for a full
/// generation time (~10^2 ms measured) every tick while moving.
///
/// Order is preserved for sends (nearest-first queue), but a miss
/// at the head does not block cached chunks behind it.
///
/// Wiring note (2026-12-15): the `server.rs` caller consumes
/// `send`/`deferred` only; `prefetch` is computed but not fed
/// to the chunk pool there (prefetch runs on its own thread
/// path), so `chunk_prefetch` currently bounds nothing live.
#[must_use]
pub fn plan_chunk_flush(
    cached: &[bool],
    budget: &TickBudget,
    est_send_ms: f32,
) -> ChunkFlushPlan {
    let mut plan = ChunkFlushPlan::default();
    // BH-perf: `optional_ms` is a pub field; NaN/negative read as
    // 0 (floor sends only), +inf stays (chunk_sends still caps).
    let optional_ms = if budget.optional_ms.is_nan()
        || budget.optional_ms < 0.0
    {
        0.0
    } else {
        budget.optional_ms
    };
    // BH-laneQ: sanitize the estimate — NaN made every
    // `spent + est <= optional_ms` false after the 2-send minimum
    // (streaming stall), a negative estimate made it always true
    // (unbounded sends against the optional-ms budget).
    let est_send_ms = if est_send_ms.is_finite() {
        est_send_ms.max(0.0)
    } else {
        f32::MAX
    };
    let mut spent = 0.0f32;
    // BH-perf-acc: size each output vec once (caps are
    // <=12 sends / <=32 prefetch from `TickBudget`, so the
    // default growth path reallocates several times per
    // player slice per tick), and stop scanning once both
    // caps are closed: every remaining entry is deferred
    // whether hit or miss, so the tail only needs counting,
    // not visiting. Send is closed when its count cap is hit
    // OR the optional-ms budget can no longer admit another
    // send past the floor (`spent`/`est_send_ms` never shrink,
    // so that state is final); prefetch is closed at its cap.
    // BH-perf10: the reserve is lazy, at the first admitted
    // entry of each kind, not up front. The steady-state
    // queues are one-sided — all hits once prefetch has
    // warmed the cache, all misses on a cold join — so the
    // up-front form allocated (and freed) one output vec
    // that stayed empty on every player slice of every tick:
    // `prefetch` capacity 32 dropped unused on all-hit
    // queues (doubly wasteful: the caller does not even
    // consume `prefetch` today), `send` capacity 12 on
    // all-miss queues. Lazy reserve keeps exactly one
    // allocation for a vec that is used and zero for one
    // that is not, sized by the entries still remaining so
    // a first hit at the queue tail does not reserve the
    // full cap for one index.
    for (i, &hit) in cached.iter().enumerate() {
        let send_closed = plan.send.len() >= budget.chunk_sends
            || (plan.send.len() >= budget.chunk_sends.min(2)
                && spent + est_send_ms > optional_ms);
        if send_closed && plan.prefetch.len() >= budget.chunk_prefetch {
            plan.deferred += cached.len() - i;
            break;
        }
        if hit {
            // BH-lane13: the 2-send floor must not override an
            // explicit chunk_sends=0 pause (join/heavy-packet gate
            // holding chunk traffic); floor is min(2, chunk_sends).
            if plan.send.len() < budget.chunk_sends
                && (plan.send.len() < budget.chunk_sends.min(2)
                    || spent + est_send_ms <= optional_ms)
            {
                if plan.send.is_empty() {
                    plan.send.reserve(
                        budget.chunk_sends.min(cached.len() - i));
                }
                plan.send.push(i);
                spent += est_send_ms;
            } else {
                plan.deferred += 1;
            }
        } else if plan.prefetch.len() < budget.chunk_prefetch {
            if plan.prefetch.is_empty() {
                plan.prefetch.reserve(
                    budget.chunk_prefetch.min(cached.len() - i));
            }
            plan.prefetch.push(i);
        } else {
            plan.deferred += 1;
        }
    }
    plan
}

/// Incremental cache eviction (replaces clear-all past the cap,
/// which evicts the chunks under the player's feet and forces a
/// full regeneration storm). Entries are `(key, last_used_tick,
/// dist2_to_nearest_player)`; evicts farthest-then-oldest until
/// `target` remain. Never evicts entries within `keep_radius2`.
///
/// Wiring note (2026-12-15): the sole caller passes a constant
/// `dist2 = 1` and `keep_radius2 = 0`, so the distance/keep-
/// radius logic is inert live and eviction is oldest-first
/// until the caller supplies real distances.
#[must_use]
pub fn plan_eviction<K: Copy>(
    entries: &[(K, u64, i64)],
    target: usize,
    keep_radius2: i64,
) -> Vec<K> {
    if entries.len() <= target { return Vec::new(); }
    // BH-perf-acc: only the `excess` head of the farthest-
    // then-oldest order is ever returned (live shape: cache
    // just over cap, target = 3/4 cap, so excess ~= cap/4),
    // yet the old form stable-sorted every candidate index
    // with a comparator that random-accessed `entries` on
    // each comparison. Carry the sort keys inline instead —
    // `(Reverse(dist2), last_used, index)`, whose derived
    // order is exactly farthest, then oldest, then original
    // position (the old stable sort's tie order, so output
    // is byte-identical, ties included) — select the excess
    // prefix in O(n), and sort only that prefix. Standalone
    // bench (rustc -O, this VM, live shape dist2=1, target
    // 3n/4): n=1025 130->35us/call, n=4097 618->342,
    // n=16385 2623->795 (~1.8-3.7x; VM under parallel load,
    // ratios are the signal). `Reverse` wraps, never negates,
    // so `i64::MIN` distances order correctly too.
    // BH-perf18: the candidate vec was built by `collect()`
    // over a `filter` iterator, whose size hint has no lower
    // bound, so it grew by doubling from empty — 9-13
    // reallocations (each copying the 24-byte tuples built
    // so far) on every eviction, in the live shape where
    // every entry is a candidate. Count the candidates
    // first (one stride scan of the `dist2` field), reserve
    // exactly that many slots, and fill by iterator instead
    // of indexed access. Counting-allocator harness
    // (standalone, this VM): reallocations 9/11/13 -> 0 and
    // allocated bytes ~3.8x less at n=1025/4097/16385
    // all-candidate, and still exact (never an upper-bound
    // reserve) when the keep radius filters most entries
    // out — including zero candidates, which now returns
    // before allocating at all. Paired ABBA timing under
    // parallel load read total ratios 0.84/0.83 at
    // n=1025/4097 and ~parity at n=16385 (median round
    // ratios 0.93/0.81/0.97); the allocation counts are the
    // deterministic part of the claim. Output is identical:
    // same tuples, same order, same select/sort below.
    let candidates = entries.iter()
        .filter(|e| e.2 > keep_radius2).count();
    let take = (entries.len() - target).min(candidates);
    if take == 0 { return Vec::new(); }
    let mut order: Vec<(std::cmp::Reverse<i64>, u64, usize)> =
        Vec::with_capacity(candidates);
    order.extend(
        entries.iter().enumerate()
            .filter(|(_, e)| e.2 > keep_radius2)
            .map(|(i, e)| (std::cmp::Reverse(e.2), e.1, i)),
    );
    if take < order.len() {
        order.select_nth_unstable(take - 1);
    }
    order[..take].sort_unstable();
    order[..take].iter().map(|&(_, _, i)| entries[i].0).collect()
}

// ---------------------------------------------------------------------------
// Mob visibility: transitions only, packets built lazily
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct VisMob {
    pub id: i64,
    pub pos: [f64; 3],
    /// Dead-but-present (corpse playing its death animation;
    /// the caller filters fully-removed mobs out and handles
    /// their RemoveActor itself). A seen corpse stays shown
    /// until it leaves hide range or the caller drops it —
    /// hiding it here would cut the death animation — while
    /// an unseen corpse is never shown. Dead `always` mobs
    /// (dragon/crystal, no corpse) hide immediately.
    pub dead: bool,
    /// Dragon/crystal style: visible at any distance once spawned.
    pub always: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VisibilityDiff {
    /// Mob ids that became visible: build AddActor (+equipment)
    /// for these and only these.
    pub show: Vec<i64>,
    /// Mob ids that left range: send RemoveActor.
    pub hide: Vec<i64>,
}

/// BH-perf-acc: flat open-addressing index over `seen` ids for
/// `visibility_diff`. The std `HashSet<i64>` SipHash lookup ran
/// once per mob per player per `sync_mob_visibility` call and
/// dominated this function's cost; a splitmix64 probe over a
/// half-full table is several times cheaper. Standalone bench
/// (rustc -O, this VM, build+lookups per call): 500 mobs/50
/// seen 13.4us HashSet vs ~2.6us index; 500/200 22.7us vs
/// ~4.2us; 100/90 1.5us vs ~1.1us. Only built when it pays:
/// at least 8 mobs remain at the first lookup and `seen` is
/// no larger than twice that remainder (BH-perf17).
/// BH-perf9: the old bound was 4x the mob count, but building
/// is O(seen) while the saving is O(mobs), so at seen = 4x
/// mobs the index was slower than the HashSet it replaced
/// (standalone bench under parallel load, index vs HashSet
/// path: 16/64, 32/128, 64/256 and 200/800 shapes all
/// 1.6-3.2x slower); a `seen` more than twice the mobs
/// remaining at the first lookup keeps the HashSet path, as
/// do empty/small inputs where SipHash is never the
/// bottleneck. In the live shape `seen` is a subset of the
/// mob list, so an early first lookup still builds it.
/// BH-perf9 also dropped the occupancy bitmap (a second heap
/// allocation per call plus a bitmap load/shift on every
/// probe step): empty slots hold the `i64::MIN` sentinel and
/// that one id is carried by `has_min` instead, so every
/// `i64` value — `i64::MIN`/`MAX` included — is still a valid
/// id. Semantics are identical either way — the tests below
/// pin both paths against one reference.
struct SeenIndex {
    table: Vec<i64>,
    mask: usize,
    has_min: bool,
}

impl SeenIndex {
    fn build(seen: &HashSet<i64>) -> Self {
        let cap = (seen.len() * 2).next_power_of_two().max(16);
        let mut idx = Self {
            table: vec![i64::MIN; cap],
            mask: cap - 1,
            has_min: false,
        };
        for &id in seen {
            if id == i64::MIN {
                idx.has_min = true;
                continue;
            }
            let mut i = Self::hash(id) & idx.mask;
            while idx.table[i] != i64::MIN {
                i = (i + 1) & idx.mask;
            }
            idx.table[i] = id;
        }
        idx
    }
    #[inline]
    fn hash(id: i64) -> usize {
        // splitmix64 finalizer: sequential runtime ids (the
        // common case) spread evenly; patterned ids cannot
        // cluster the way a bare multiply-shift would let them.
        let mut x = (id as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (x ^ (x >> 31)) as usize
    }
    #[inline]
    fn contains(&self, id: i64) -> bool {
        if id == i64::MIN {
            return self.has_min;
        }
        let mut i = Self::hash(id) & self.mask;
        loop {
            let v = self.table[i];
            if v == id {
                return true;
            }
            if v == i64::MIN {
                return false;
            }
            i = (i + 1) & self.mask;
        }
    }
}

/// Pure visibility transition computation, wired into
/// `sync_mob_visibility`: returns only show/hide transitions so
/// the caller encodes AddActor+equipment lazily for mobs
/// becoming visible instead of for every mob on every call.
/// Squared distances, no sqrt.
#[must_use]
pub fn visibility_diff(
    mobs: &[VisMob],
    seen: &HashSet<i64>,
    player_pos: [f64; 3],
    vis_distance: f64,
) -> VisibilityDiff {
    // BH-lane13: NaN/negative distance made show/hide comparisons
    // all-false (seen mobs never hidden, unseen never shown).
    // BH-net: +inf is "unlimited" (show2/hide2 = inf), not 0 —
    // mapping it to 0 hid every seen mob beyond 8 blocks.
    // BH-perf: invalid (NaN/negative) is not the same as a
    // legitimate 0: mapping it to 0 let the +8 hysteresis keep
    // seen mobs within 8 blocks rendered forever under a broken
    // config. Invalid hides every seen non-always mob.
    let vis_invalid = vis_distance.is_nan() || vis_distance < 0.0;
    let vis_distance = if vis_invalid { 0.0 } else { vis_distance };
    // BH-net: non-finite player position made every d2 NaN, so
    // seen mobs stayed rendered forever (mob-pos twin below).
    let player_ok = player_pos.iter().all(|v| v.is_finite());
    let show2 = vis_distance * vis_distance;
    // Hysteresis: hide a little beyond show range so mobs on the
    // boundary do not flap Add/Remove every tick.
    let hide2 = (vis_distance + 8.0) * (vis_distance + 8.0);
    // BH-perf-acc: flat seen-index when building it pays
    // (see `SeenIndex`); otherwise the caller's HashSet.
    // BH-perf11: an empty `seen` must not fall through to
    // that HashSet path. `HashSet::contains` SipHashes the
    // id even when the set is empty, so a player who has
    // seen no mobs yet (first sync after spawn, or every
    // sync while all mobs stay far/dead and `seen` therefore
    // stays empty) paid one SipHash per mob per call to
    // learn `false` every time. Standalone bench (rustc -O,
    // this VM under parallel load, 500 ids): empty-set
    // `contains` 11-19us per 500 lookups vs ~0 for the
    // `is_empty` shortcut (lookup portion only; the mob
    // loop's position/distance work is unchanged).
    // BH-perf12: the same waste one step up — a tiny `seen`
    // (<=4: first syncs after spawn, sparse areas) paid a
    // SeenIndex allocation + splitmix probe per mob (or a
    // SipHash per mob below the 16-mob index threshold) to
    // answer membership in a handful of ids. Carry those
    // ids in a stack array and compare directly; empty
    // `seen` is the 0-length case of the same path, so the
    // BH-perf11 shortcut is subsumed. And the lookup itself
    // now runs only when the outcome depends on it: a live
    // mob inside the hysteresis band (`show2 < d2 <= hide2`,
    // 96..112 blocks at the live vis distance) transitions
    // neither way seen or unseen, and a corpse inside hide
    // range likewise (unseen never shows, seen stays for
    // the death animation) — both previously paid the
    // lookup before the distance was even computed.
    // Standalone paired bench (rustc -O, this VM under
    // parallel load, 500 mobs, vis 96; ratios are the
    // signal): seen 1-2 ~9.6-11 -> ~4.8-6.8us/call,
    // band-heavy (all mobs 100-110 blocks, half seen)
    // 1.2-1.7x, 12 mobs/seen 2 ~0.25-0.47 -> ~0.10us/call.
    // `small_n == usize::MAX` marks the >4 path.
    let mut small = [0i64; 4];
    let small_n = if seen.len() <= small.len() {
        for (slot, &id) in small.iter_mut().zip(seen.iter()) {
            *slot = id;
        }
        seen.len()
    } else {
        usize::MAX
    };
    // BH-perf16: build the `SeenIndex` lazily, on the
    // first lookup that actually needs it. BH-perf12
    // stopped band/corpse mobs from *looking up*, but the
    // index was still built up front — a heap allocation
    // plus a splitmix insert per seen id on every call,
    // even when every mob sat in the hysteresis band or
    // was an in-range corpse and no lookup ever ran (the
    // steady state for mobs parked at view edge). Now a
    // zero-lookup call pays no index cost at all, and a
    // call that does look up builds exactly the same
    // index, once, at first need; the per-lookup cost is
    // one predictable `index_decided` branch. Paired
    // ABBA bench (rustc -O, this VM under parallel load,
    // 500 mobs / 250 seen, best of 12x20k, two runs):
    // band-only 5.8-6.2 -> 1.5-4.1us/call, corpse-only
    // 3.0-6.0 -> 1.4-2.5, mixed near/far (every mob
    // looks up) ~parity, 10.8-11.2 vs 10.2-11.1.
    // A macro, not a closure: the old shared closure
    // inlined into the mob loop, and the lazy form needs
    // `&mut` state — as an `FnMut` closure it stopped
    // inlining and taxed every lookup that did happen.
    // BH-perf17: the build decision uses the mobs
    // *remaining* at the first lookup, not the whole list.
    // BH-perf16 made the build lazy, but eligibility still
    // compared `seen` against every mob: 496 band mobs
    // followed by 4 transitions built a 250-entry index
    // (allocation + 250 splitmix inserts) to answer 4
    // lookups the HashSet answers directly. `remaining`
    // (this mob included) is the hard upper bound on
    // lookups still to come, so build only when at least 8
    // remain and `seen <= 2 * remaining` — past that the
    // inserts outnumber the lookups they could ever
    // cheapen (break-even measured between 100 and 150
    // lookups at 250 seen). Paired interleaved benches
    // (rustc -O, this VM under parallel load, 500 mobs,
    // vis 96, min of 120 batches x 200): band+4 lookup /
    // 250 seen 2636 -> 1529 ns/call, band+20/250 2806 ->
    // 1814, band+50/250 2977 -> 2377, band+100/250 (now
    // HashSet) 3606 -> 3209; shapes that still build are
    // at parity (dense 500/250 5357 -> 5283, band-only
    // 1588 -> 1588), and an identical-copy control on the
    // tail shapes read ~0.98x, so the tail gap is the
    // skipped build, not module layout. Both paths answer
    // identically (tests below).
    let mut index: Option<SeenIndex> = None;
    let mut index_decided = false;
    let mob_count = mobs.len();
    // Declared before the macro: hygiene makes a variable
    // first bound inside the loop invisible to `is_seen!`.
    // Assigned at the top of every iteration, before any
    // invocation reads it.
    let mut remaining: usize;
    macro_rules! is_seen {
        ($id:expr) => {{
            if small_n != usize::MAX {
                small[..small_n].contains(&$id)
            } else {
                if !index_decided {
                    index_decided = true;
                    if remaining >= 8
                        && seen.len()
                            <= remaining.saturating_mul(2)
                    {
                        index = Some(SeenIndex::build(seen));
                    }
                }
                match &index {
                    Some(idx) => idx.contains($id),
                    None => seen.contains(&$id),
                }
            }
        }};
    }
    let mut diff = VisibilityDiff::default();
    for (i, m) in mobs.iter().enumerate() {
        remaining = mob_count - i;
        if m.always {
            // BH-lane13: non-finite position (physics glitch)
            // has NaN distance: a seen mob stayed rendered
            // forever. Hide it; never show an unseen one.
            // Always mobs have no distance test to catch it,
            // so they keep the explicit check the ordinary
            // path folds into `d2` below (BH-perf13).
            if !m.pos.iter().all(|v| v.is_finite()) {
                if is_seen!(m.id) { diff.hide.push(m.id); }
                continue;
            }
            // BH-laneQ: a dead always-visible mob (dragon/crystal)
            // that was seen never got hidden — RemoveActor was
            // never sent and the corpse stayed on the client.
            if m.dead {
                if is_seen!(m.id) { diff.hide.push(m.id); }
            } else if !is_seen!(m.id) {
                diff.show.push(m.id);
            }
            continue;
        }
        if vis_invalid || !player_ok {
            // BH-net: no sane distance exists; hide seen, show
            // none (always-visible handled above; an unseen
            // corpse is not seen, so it still shows nothing).
            // Non-finite mob positions land here too, with the
            // same hide-seen/show-none outcome as before.
            if is_seen!(m.id) { diff.hide.push(m.id); }
            continue;
        }
        // BH-perf13: `dx` alone past hide range decides "far"
        // whatever dy/dz are — including non-finite dy/dz,
        // which the old finite-check-first form also hid
        // (seen) / ignored (unseen) — so far mobs (most of a
        // dimension's mob list, most ticks; this runs per
        // player per tick from `sync_mob_visibility`) skip
        // dy/dz and the 3x `is_finite` scan. The remaining
        // non-finite positions surface in `d2` itself: NaN (a
        // NaN coordinate), or inf with a non-finite coordinate
        // (`vis = +inf` would otherwise read `inf <= inf` as
        // "show" for a glitched mob). A finite position whose
        // squared distance merely overflowed to inf keeps the
        // old branch outcome. Standalone bench (rustc -O,
        // this VM under parallel load, 500 mobs, vis 96,
        // seen 250 index path; ratios are the signal): far
        // 15.3/15.0/18.7 -> 11.6/16.2/11.4us/call, mixed
        // 30.3/16.0/13.2 -> 11.8/12.1/11.1, near/band within
        // noise.
        let dx = m.pos[0] - player_pos[0];
        let dx2 = dx * dx;
        if dx2 > hide2 {
            if is_seen!(m.id) { diff.hide.push(m.id); }
            continue;
        }
        let dy = m.pos[1] - player_pos[1];
        let dz = m.pos[2] - player_pos[2];
        let d2 = dx2 + dy * dy + dz * dz;
        if !d2.is_finite()
            && (d2.is_nan()
                || !m.pos.iter().all(|v| v.is_finite()))
        {
            if is_seen!(m.id) { diff.hide.push(m.id); }
            continue;
        }
        if m.dead {
            // Never AddActor a fresh corpse; a seen corpse
            // hides only past hide range. Inside it the
            // outcome is "nothing" either way (BH-perf12:
            // no lookup).
            if d2 > hide2 && is_seen!(m.id) {
                diff.hide.push(m.id);
            }
        } else if d2 <= show2 {
            if !is_seen!(m.id) { diff.show.push(m.id); }
        } else if d2 > hide2 {
            if is_seen!(m.id) { diff.hide.push(m.id); }
        }
        // Hysteresis band: no transition seen or unseen,
        // and no lookup paid to learn that (BH-perf12).
    }
    diff
}

#[inline]
pub fn dist2(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    dx * dx + dy * dy + dz * dz
}


// ---------------------------------------------------------------------------
// Transport congestion window (packet pacing)
// ---------------------------------------------------------------------------

/// BH-lane13: AIMD congestion window for one connection's outbound
/// datagrams. The transport retained every unacked datagram with
/// no in-flight bound: a client that stopped ACKing (dead phone,
/// black-screen stall) accumulated chunk batches without limit
/// and the resend timer re-flooded it. Window is in bytes
/// because chunk datagrams are MTU-sized while control
/// datagrams are tiny; a datagram count would misprice both.
///
/// WIRING (re-grepped 2026-12-16): fully fed in `server.rs`
/// `session_task` — `can_send` gate in `take_next_outbound`,
/// `on_event` from `conn.drain_loss_signals()
/// .transport_events()` after both `handle_datagram` and
/// `conn.tick` (exact Acked/NackResent/TimeoutResent, so
/// `sample` is called with `acked_bytes = 0` there: feeding
/// the derived unacked-drop as well would double-count ACK
/// progress), `note_sent` after `encapsulate_batch_at`, and
/// `observe` on the session tick. `event_counts()` is the
/// live proof: all three counters can move. The pre-wiring
/// note that stood here ("on_loss/on_timeout have NO
/// caller") was stale and has been removed — do not
/// reintroduce wiring claims without a fresh grep.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransportWindow {
    window_bytes: usize,
    min_bytes: usize,
    max_bytes: usize,
    /// BH-perf: sub-16-byte ACK remainder, so tiny/split ACKs
    /// accumulate toward growth instead of each rounding up to
    /// +1 (ACK-splitting window inflation).
    ack_credit: usize,
    /// BH-perf: one multiplicative decrease per ACK epoch —
    /// repeated NACK/resend signals for the same flight must
    /// not halve repeatedly down to the floor.
    decreased_since_ack: bool,
    /// BH-D: when the current stall-watch interval began
    /// (seconds, caller's monotonic clock), for `observe`.
    /// `None` = no flight being watched. BH-perf: cleared
    /// only by *sufficient* ACK progress (a full flight's
    /// worth, see `acked_since_stall`) or in-flight draining
    /// (to zero, or to a quarter of the snapshot) — a trickle
    /// ACK every <2 s previously reset the clock forever and
    /// a effectively-dead client never floored the window.
    stall_since_secs: Option<f64>,
    /// BH-perf: in-flight bytes when the watch interval began;
    /// the ACK-progress bar for clearing it.
    stall_in_flight_bytes: usize,
    /// BH-perf: bytes ACKed since the watch interval began.
    acked_since_stall: usize,
    /// BH-D: event counters so QA/logs can prove which feeds
    /// are actually wired (today: acks > 0, loss/timeout = 0).
    ack_events: u64,
    loss_events: u64,
    timeout_events: u64,
}

/// BH-D: no ACK progress with bytes in flight for this long is
/// a stall. Matches RakNet's first timeout-resend delay (2 s,
/// doubling after), so the window floors at the same moment
/// the transport starts resending into the stall instead of
/// also admitting fresh chunk batches at full window. The
/// floor still admits oversize chunk batches when not full
/// (`can_send`), so this cannot deadlock streaming.
pub const STALL_TIMEOUT_SECS: f64 = 2.0;

/// BH-D: one transport signal for `TransportWindow::on_event`.
/// All variants are emitted live: `raknet.rs`
/// `drain_loss_signals().transport_events()` produces them
/// and `server.rs` `session_task` feeds every one to
/// `on_event` (grep 2026-12-16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportEvent {
    /// Bytes newly ACKed (exact, or the caller's estimate).
    Acked { bytes: usize },
    /// A datagram was resent because the peer NACKed it.
    NackResent { bytes: usize },
    /// A datagram was resent because its resend timer expired.
    TimeoutResent { bytes: usize },
    /// No ACK progress for a full stall interval (`observe`
    /// derives this itself; emitted here for callers that
    /// track stalls on their own clock).
    StallTimeout,
}

impl TransportWindow {
    /// `initial`/`min`/`max` are sanitized into `0 < min <=
    /// initial <= max` (a zero window would deadlock the stream).
    pub fn new(initial_bytes: usize, min_bytes: usize, max_bytes: usize) -> Self {
        let min_bytes = min_bytes.max(1);
        let max_bytes = max_bytes.max(min_bytes);
        Self {
            window_bytes: initial_bytes.clamp(min_bytes, max_bytes),
            min_bytes,
            max_bytes,
            ack_credit: 0,
            decreased_since_ack: false,
            stall_since_secs: None,
            stall_in_flight_bytes: 0,
            acked_since_stall: 0,
            ack_events: 0,
            loss_events: 0,
            timeout_events: 0,
        }
    }
    /// Phone/LAN defaults: start at ~16 MTU datagrams, floor 4,
    /// ceiling 256 (about one 32 KiB batch group in flight x8).
    pub fn lan_default() -> Self {
        Self::new(16 * 1400, 4 * 1400, 256 * 1400)
    }
    /// Desktop/server profile: a wired host serving remote
    /// clients starts with a real flight (128 datagrams) and
    /// may grow to 2048 (~2.9 MB in flight) instead of the
    /// phone/LAN ceiling of 256, which throttled chunk
    /// streaming to a trickle and let the outbound queue --
    /// not the wire -- become the latency. AIMD loss/stall
    /// handling is identical; only the bounds differ.
    pub fn desktop_default() -> Self {
        Self::new(128 * 1400, 16 * 1400, 2048 * 1400)
    }
    /// Profile for this build target: Android keeps the
    /// phone/LAN window, every desktop/server build gets
    /// the larger one.
    pub fn platform_default() -> Self {
        if cfg!(target_os = "android") {
            Self::lan_default()
        } else {
            Self::desktop_default()
        }
    }
    pub fn window_bytes(&self) -> usize { self.window_bytes }
    /// Bytes that may still go out given `in_flight_bytes` unacked.
    pub fn allowance(&self, in_flight_bytes: usize) -> usize {
        self.window_bytes.saturating_sub(in_flight_bytes)
    }
    /// May a datagram/batch of `next_len` go out now? A normal
    /// unit must fit the window. One *oversize* unit (larger
    /// than the whole window — a typical LevelChunk batch vs
    /// the initial/min window) may go out whenever the window
    /// is not already full: requiring `in_flight == 0` starved
    /// chunk streaming forever when exempt non-chunk traffic
    /// (mob sync, control) kept unacked bytes permanently
    /// above zero. Overshoot is bounded by that one batch.
    /// (`allowance()` alone is not the test for oversize units.)
    pub fn can_send(&self, in_flight_bytes: usize, next_len: usize) -> bool {
        next_len == 0
            || in_flight_bytes.saturating_add(next_len) <= self.window_bytes
            || (next_len > self.window_bytes
                && in_flight_bytes < self.window_bytes)
    }
    /// Additive increase: grow by 1/16 of the ACKed bytes (a full
    /// window ACKed per RTT grows the window ~6% per RTT), capped.
    pub fn on_ack(&mut self, acked_bytes: usize) {
        // BH-net: a zero-byte ACK event must not grow the window
        // (repeated on_ack(0) inflated it to max with no traffic).
        if acked_bytes == 0 {
            return;
        }
        self.decreased_since_ack = false;
        // BH-perf: only a full flight's worth of ACK progress
        // ends the stall watch; a trickle accumulates toward
        // the bar instead of resetting the clock each time.
        if self.stall_since_secs.is_some() {
            self.acked_since_stall = self
                .acked_since_stall
                .saturating_add(acked_bytes);
            if self.acked_since_stall >= self.stall_in_flight_bytes {
                self.clear_stall_watch();
            }
        }
        self.ack_events = self.ack_events.saturating_add(1);
        // BH-perf: cap one ACK event's credit at the current
        // window — a duplicated/replayed or over-estimated ACK
        // (the integrator estimates ACKed bytes from the unacked
        // count drop, exempt batches included) must not jump
        // the window straight to max in a single event.
        let credited = self
            .ack_credit
            .saturating_add(acked_bytes.min(self.window_bytes));
        self.window_bytes = self
            .window_bytes
            .saturating_add(credited / 16)
            .min(self.max_bytes);
        self.ack_credit = credited % 16;
    }
    /// Multiplicative decrease on loss (NACK / timeout resend).
    /// Once per ACK epoch: further loss signals before any ACK
    /// progress are the same flight failing, not new evidence;
    /// a full no-progress timeout is `on_timeout`'s job.
    pub fn on_loss(&mut self) {
        self.loss_events = self.loss_events.saturating_add(1);
        if self.decreased_since_ack {
            return;
        }
        self.decreased_since_ack = true;
        self.ack_credit = 0;
        self.window_bytes = (self.window_bytes / 2).max(self.min_bytes);
    }
    /// Full timeout with no ACK progress: back to the floor.
    pub fn on_timeout(&mut self) {
        self.timeout_events = self.timeout_events.saturating_add(1);
        self.decreased_since_ack = true;
        self.ack_credit = 0;
        self.window_bytes = self.min_bytes;
    }
    /// BH-D: feed one transport signal (see `TransportEvent`).
    /// A resend of any size is one loss epoch signal — the
    /// once-per-ACK-epoch rule in `on_loss` absorbs a burst of
    /// NACK resends for the same flight, so the caller may
    /// emit per-datagram without pre-coalescing.
    pub fn on_event(&mut self, event: TransportEvent) {
        match event {
            TransportEvent::Acked { bytes } => self.on_ack(bytes),
            TransportEvent::NackResent { .. } => self.on_loss(),
            TransportEvent::TimeoutResent { .. }
            | TransportEvent::StallTimeout => self.on_timeout(),
        }
    }
    fn begin_stall_watch(&mut self, now_secs: f64, in_flight_bytes: usize) {
        self.stall_since_secs = Some(now_secs);
        self.stall_in_flight_bytes = in_flight_bytes;
        self.acked_since_stall = 0;
    }
    fn clear_stall_watch(&mut self) {
        self.stall_since_secs = None;
        self.stall_in_flight_bytes = 0;
        self.acked_since_stall = 0;
    }
    /// BH-perf: send hook — call after encapsulating a batch
    /// with the resulting unacked bytes. Starts the stall
    /// watch at actual send time: `observe` alone cannot know
    /// flight age, so a session loop starved by an outbound
    /// flood would start the clock at its first post-flood
    /// tick and miss a stall by a full interval. Deliberately
    /// does NOT restart an existing watch: fresh sends into a
    /// stalled flight must not postpone the timeout.
    pub fn note_sent(&mut self, now_secs: f64, in_flight_bytes: usize) {
        if !now_secs.is_finite() {
            return;
        }
        if in_flight_bytes == 0 {
            self.clear_stall_watch();
        } else if self.stall_since_secs.is_none() {
            self.begin_stall_watch(now_secs, in_flight_bytes);
        } else {
            // Peak-flight bar: sends that grow the flight
            // raise the ACK-progress bar (never lower it, and
            // never move the clock).
            self.stall_in_flight_bytes =
                self.stall_in_flight_bytes.max(in_flight_bytes);
        }
    }
    /// BH-perf: one-call hook for the datagram branch:
    /// apply derived ACK progress, then observe. ACK first,
    /// so progress that arrived just before this sample is
    /// counted before any firing decision at the same
    /// instant. Returns true iff the stall timeout fired.
    /// See the struct doc for how `acked_bytes` must be
    /// derived (drop across an inbound datagram only).
    pub fn sample(
        &mut self,
        now_secs: f64,
        in_flight_bytes: usize,
        acked_bytes: usize,
    ) -> bool {
        if acked_bytes > 0 {
            self.on_ack(acked_bytes);
        }
        self.observe(now_secs, in_flight_bytes)
    }
    /// Seconds the current flight has been watched without
    /// sufficient ACK progress, for logs/QA. `None` when no
    /// flight is being watched or the clock reading is bad.
    pub fn stall_age_secs(&self, now_secs: f64) -> Option<f64> {
        if !now_secs.is_finite() {
            return None;
        }
        self.stall_since_secs
            .map(|since| (now_secs - since).max(0.0))
    }
    /// BH-D: stall observer for the existing session loop.
    /// Call every tick (and/or after inbound datagrams) with a
    /// monotonic `now_secs` and current unacked bytes. Returns
    /// true exactly on the call that fires `on_timeout`.
    /// Sufficient ACK progress (see `on_ack`), in-flight
    /// draining to zero, or draining to a quarter of the
    /// watch snapshot (evicted/given-up datagrams never ACK,
    /// so the bar must not wait for them) resets the watch;
    /// a stall that persists re-fires once per interval
    /// (window already at the floor, counter keeps the
    /// evidence). This derives timeout only — NACK loss is
    /// invisible from unacked counts, see the wiring note.
    pub fn observe(&mut self, now_secs: f64, in_flight_bytes: usize) -> bool {
        self.observe_with_timeout(now_secs, in_flight_bytes, STALL_TIMEOUT_SECS)
    }
    /// `observe` with a caller-chosen stall interval.
    /// Non-finite/non-positive intervals fall back to
    /// `STALL_TIMEOUT_SECS`; a non-finite clock reading is
    /// ignored (never poisons the stall state); a backwards
    /// clock restarts the interval instead of firing.
    pub fn observe_with_timeout(
        &mut self,
        now_secs: f64,
        in_flight_bytes: usize,
        timeout_secs: f64,
    ) -> bool {
        if !now_secs.is_finite() {
            return false;
        }
        if in_flight_bytes == 0 {
            self.clear_stall_watch();
            return false;
        }
        let timeout_secs = if timeout_secs.is_finite() && timeout_secs > 0.0 {
            timeout_secs
        } else {
            STALL_TIMEOUT_SECS
        };
        match self.stall_since_secs {
            None => {
                self.begin_stall_watch(now_secs, in_flight_bytes);
                false
            }
            Some(since) if now_secs < since => {
                self.begin_stall_watch(now_secs, in_flight_bytes);
                false
            }
            // Drained to a quarter of the snapshot (mostly
            // ACKed, or raknet eviction / resend give-up for
            // bytes that will never ACK): that flight is
            // effectively gone. Checked before firing so a
            // first observe after a long gap does not floor
            // the window over bytes that no longer exist.
            Some(_)
                if in_flight_bytes.saturating_mul(4)
                    <= self.stall_in_flight_bytes =>
            {
                self.begin_stall_watch(now_secs, in_flight_bytes);
                false
            }
            Some(since) if now_secs - since >= timeout_secs => {
                self.begin_stall_watch(now_secs, in_flight_bytes);
                self.on_timeout();
                true
            }
            Some(_) => {
                // Peak-flight bar, same as `note_sent`: growth
                // first seen here (exempt traffic, or an
                // observe-only caller) must raise the
                // ACK-progress bar too. Without this, ACKing
                // only the small flight present when the watch
                // began cleared the watch while most of the
                // grown flight was still stalled, and the next
                // observe restarted the clock — delaying the
                // floor by a full stall interval. Checked
                // after the quarter-drain arm above, which must
                // judge against the previous peak, not the
                // current (trivially undrained) flight.
                self.stall_in_flight_bytes =
                    self.stall_in_flight_bytes.max(in_flight_bytes);
                false
            }
        }
    }
    /// (ack, loss, timeout) signal counts — the wiring proof:
    /// all three feeds are live (see struct doc), so a loss
    /// or timeout count stuck at zero on a lossy link means
    /// the feed broke, not that it was never wired.
    pub fn event_counts(&self) -> (u64, u64, u64) {
        (self.ack_events, self.loss_events, self.timeout_events)
    }
}

// ---------------------------------------------------------------------------
// Chunk-generation off-tick audit hooks
// ---------------------------------------------------------------------------
//
// Purpose: prove (or refute) "chunk generation never blocks the
// tick thread" with counters instead of assertions. Three
// different sins are counted separately, because they have
// different fixes:
//   * Generate/Encode ON the tick thread (synchronous
//     `World::chunk` cache miss from a gameplay block read).
//   * BlockingWait ON the tick thread (generation is parallel
//     but the tick waits for it: `chunk_packets_parallel` from
//     `flush_chunk_queue`/`resend_chunks`). MSPT pays either
//     way; only the second is fixed by prefetching earlier.
//   * CacheHitSend / CacheMissDeferred (the healthy streaming
//     path's hit rate; a low hit rate predicts future waits).
//
// HONESTY: no caller wires these hooks yet (grep 2026-12-16,
// this lane is perf.rs only). Counters therefore read zero on a
// live server and `chunk_audit_report` says "no hooks
// reported" rather than letting zero read as proof. Exact
// integrator sites:
//   1. `Game::run` first line: `perf::set_thread_role(Tick)`;
//      chunk-pool builder threads: `set_thread_role(ChunkPool)`
//      (rayon `start_handler`), prefetch/warmup threads: Other.
//      Unmarked threads count as Unknown, never assumed safe.
//   2. `World::chunk` cache-miss branch, around generation:
//      `let _t = perf::ChunkWorkTimer::start(Generate);`
//      `World::chunk_packet` encode branch: `Encode`.
//   3. `World::chunk_packets_parallel` entry:
//      `let _t = ChunkWorkTimer::start(BlockingWait);` — on a
//      pool/prefetch thread this is harmless bookkeeping; on
//      the tick thread it records the wait that stalls MSPT.
//      (Nested Generate timers on pool threads are separate
//      counters, no double-count of tick time.)
//   4. `flush_all_chunk_queues` per planned chunk:
//      `audit_chunk_work(CacheHitSend|CacheMissDeferred, 0.0)`.
// Counters are process-global atomics: hook cost is a few
// relaxed increments, safe from rayon threads.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ThreadRole {
    Unknown = 0,
    Tick = 1,
    ChunkPool = 2,
    Network = 3,
    Other = 4,
}

thread_local! {
    static THREAD_ROLE: Cell<u8> = const { Cell::new(0) };
}

/// Mark the calling thread's role for the audit hooks. Call
/// once per long-lived thread (tick, pool workers, network).
pub fn set_thread_role(role: ThreadRole) {
    THREAD_ROLE.with(|r| r.set(role as u8));
}

pub fn thread_role() -> ThreadRole {
    match THREAD_ROLE.with(|r| r.get()) {
        1 => ThreadRole::Tick,
        2 => ThreadRole::ChunkPool,
        3 => ThreadRole::Network,
        4 => ThreadRole::Other,
        _ => ThreadRole::Unknown,
    }
}

/// RAII role mark: restores the previous role on drop. Use on
/// scoped/borrowed threads (rayon tasks, prefetch spawns, tests)
/// where a bare `set_thread_role` would leak the role into
/// unrelated later work on the same thread — a leaked `Tick`
/// fabricates violations, a leaked `ChunkPool` hides real ones.
/// Long-lived dedicated threads may still use `set_thread_role`.
#[must_use = "bind the guard: dropping it immediately restores the previous role"]
pub struct ThreadRoleGuard {
    prev: ThreadRole,
}

impl ThreadRoleGuard {
    pub fn enter(role: ThreadRole) -> Self {
        let prev = thread_role();
        set_thread_role(role);
        Self { prev }
    }
}

impl Drop for ThreadRoleGuard {
    fn drop(&mut self) {
        set_thread_role(self.prev);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChunkWorkKind {
    Generate,
    Encode,
    BlockingWait,
    CacheHitSend,
    CacheMissDeferred,
}

static AUDIT_HOOKS_SEEN: AtomicBool = AtomicBool::new(false);
static AUDIT_GEN_ON_TICK: AtomicU64 = AtomicU64::new(0);
static AUDIT_GEN_OFF_TICK: AtomicU64 = AtomicU64::new(0);
static AUDIT_GEN_UNKNOWN: AtomicU64 = AtomicU64::new(0);
static AUDIT_GEN_ON_TICK_US: AtomicU64 = AtomicU64::new(0);
static AUDIT_GEN_ON_TICK_MAX_US: AtomicU64 = AtomicU64::new(0);
static AUDIT_ENCODE_ON_TICK: AtomicU64 = AtomicU64::new(0);
static AUDIT_ENCODE_OFF_TICK: AtomicU64 = AtomicU64::new(0);
static AUDIT_ENCODE_UNKNOWN: AtomicU64 = AtomicU64::new(0);
static AUDIT_ENCODE_ON_TICK_US: AtomicU64 = AtomicU64::new(0);
static AUDIT_WAIT_ON_TICK: AtomicU64 = AtomicU64::new(0);
static AUDIT_WAIT_OFF_TICK: AtomicU64 = AtomicU64::new(0);
static AUDIT_WAIT_UNKNOWN: AtomicU64 = AtomicU64::new(0);
static AUDIT_WAIT_ON_TICK_US: AtomicU64 = AtomicU64::new(0);
static AUDIT_WAIT_ON_TICK_MAX_US: AtomicU64 = AtomicU64::new(0);
static AUDIT_CACHE_HIT_SENDS: AtomicU64 = AtomicU64::new(0);
static AUDIT_CACHE_MISS_DEFERRED: AtomicU64 = AtomicU64::new(0);

/// Saturating atomic add for the audit counters/totals.
/// `fetch_add` wraps: a wrapped violation counter reads back
/// toward zero, which is exactly the value `verdict()` treats
/// as clean — overflow must pin at the ceiling, never restart
/// the evidence. Same rule as `RingStats::pushes` and the
/// `TransportWindow` event counters.
fn audit_add(counter: &AtomicU64, by: u64) {
    loop {
        let v = counter.load(Ordering::Relaxed);
        let next = v.saturating_add(by);
        if next == v
            || counter.compare_exchange_weak(
                v, next, Ordering::Relaxed, Ordering::Relaxed,
            ).is_ok()
        {
            return;
        }
    }
}

fn audit_us(ms: f32) -> u64 {
    if ms.is_finite() && ms > 0.0 {
        (ms.min(3_600_000.0) * 1000.0) as u64
    } else {
        0
    }
}

/// Record one chunk-work event on the calling thread.
/// `duration_ms` is the work/wait duration (0 for hit/miss
/// counts). Non-finite/negative durations count the event with
/// zero time rather than poisoning the totals.
pub fn audit_chunk_work(kind: ChunkWorkKind, duration_ms: f32) {
    AUDIT_HOOKS_SEEN.store(true, Ordering::Relaxed);
    let us = audit_us(duration_ms);
    let role = thread_role();
    let on_tick = role == ThreadRole::Tick;
    let unknown = role == ThreadRole::Unknown;
    let bump = |c: &AtomicU64| audit_add(c, 1);
    match kind {
        ChunkWorkKind::Generate => {
            if on_tick {
                bump(&AUDIT_GEN_ON_TICK);
                audit_add(&AUDIT_GEN_ON_TICK_US, us);
                AUDIT_GEN_ON_TICK_MAX_US.fetch_max(us, Ordering::Relaxed);
            } else if unknown {
                bump(&AUDIT_GEN_UNKNOWN);
            } else {
                bump(&AUDIT_GEN_OFF_TICK);
            }
        }
        ChunkWorkKind::Encode => {
            if on_tick {
                bump(&AUDIT_ENCODE_ON_TICK);
                audit_add(&AUDIT_ENCODE_ON_TICK_US, us);
            } else if unknown {
                bump(&AUDIT_ENCODE_UNKNOWN);
            } else {
                bump(&AUDIT_ENCODE_OFF_TICK);
            }
        }
        ChunkWorkKind::BlockingWait => {
            // Only tick-thread waits stall MSPT, but off-tick /
            // unknown waits are counted too: without them a
            // hooks_seen snapshot with zero tick waits cannot
            // distinguish "waits happened, all off-tick" from
            // "the wait hook was never wired".
            if on_tick {
                bump(&AUDIT_WAIT_ON_TICK);
                audit_add(&AUDIT_WAIT_ON_TICK_US, us);
                AUDIT_WAIT_ON_TICK_MAX_US
                    .fetch_max(us, Ordering::Relaxed);
            } else if unknown {
                bump(&AUDIT_WAIT_UNKNOWN);
            } else {
                bump(&AUDIT_WAIT_OFF_TICK);
            }
        }
        ChunkWorkKind::CacheHitSend => bump(&AUDIT_CACHE_HIT_SENDS),
        ChunkWorkKind::CacheMissDeferred => {
            bump(&AUDIT_CACHE_MISS_DEFERRED)
        }
    }
}

/// RAII timer for the integrator sites above: records the
/// elapsed time as `kind` on drop, on whatever thread drops it.
/// Keep it on the thread doing the work — moving it to another
/// thread attributes the work to that thread's role.
#[must_use = "bind the timer: a bare ChunkWorkTimer::start(..) records ~0ms on drop"]
pub struct ChunkWorkTimer {
    kind: ChunkWorkKind,
    started: Instant,
    armed: bool,
}

impl ChunkWorkTimer {
    pub fn start(kind: ChunkWorkKind) -> Self {
        Self { kind, started: Instant::now(), armed: true }
    }
    /// Record now instead of at scope exit (e.g. before an
    /// early return path that does unrelated work first).
    pub fn finish(mut self) {
        self.record();
    }
    /// Discard without recording (work turned out to be a
    /// cache hit / no-op, not the `kind` being timed).
    pub fn cancel(mut self) {
        self.armed = false;
    }
    fn record(&mut self) {
        if self.armed {
            self.armed = false;
            audit_chunk_work(
                self.kind,
                self.started.elapsed().as_secs_f32() * 1000.0,
            );
        }
    }
}

impl Drop for ChunkWorkTimer {
    fn drop(&mut self) {
        self.record();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChunkAuditSnapshot {
    /// False until any hook fires: zeros then mean unwired,
    /// not "clean".
    pub hooks_seen: bool,
    pub generate_on_tick: u64,
    pub generate_off_tick: u64,
    pub generate_unknown_thread: u64,
    pub generate_on_tick_ms: f64,
    pub generate_on_tick_max_ms: f64,
    pub encode_on_tick: u64,
    pub encode_off_tick: u64,
    pub encode_unknown_thread: u64,
    pub encode_on_tick_ms: f64,
    pub blocking_waits_on_tick: u64,
    pub blocking_waits_off_tick: u64,
    pub blocking_waits_unknown_thread: u64,
    pub blocking_wait_on_tick_ms: f64,
    pub blocking_wait_on_tick_max_ms: f64,
    pub cache_hit_sends: u64,
    pub cache_miss_deferred: u64,
}

impl ChunkAuditSnapshot {
    /// Tick-thread sins: generation, encode, or blocking wait
    /// on the tick thread. Any nonzero value stalls MSPT.
    pub fn violations(&self) -> u64 {
        // Saturating: the fields are pub, and a wrapped sum
        // (panic in debug) could read 0 — the one value
        // `verdict()`/`gen_proven_off_tick()` treat as clean.
        self.generate_on_tick
            .saturating_add(self.encode_on_tick)
            .saturating_add(self.blocking_waits_on_tick)
    }
    /// Work on threads nobody marked: neither proven off-tick
    /// nor a proven violation — a wiring gap, counted apart.
    pub fn unknown_thread_work(&self) -> u64 {
        self.generate_unknown_thread
            .saturating_add(self.encode_unknown_thread)
            .saturating_add(self.blocking_waits_unknown_thread)
    }
    /// The only state that may be quoted as "chunk generation
    /// is off the tick thread": hooks fired, generation was
    /// actually observed off-tick, and there were zero
    /// violations and zero unknown-thread work. Cache-hit
    /// sends alone do not prove it (no generation observed).
    pub fn gen_proven_off_tick(&self) -> bool {
        self.hooks_seen
            && self.generate_off_tick > 0
            && self.violations() == 0
            && self.unknown_thread_work() == 0
    }
    /// Machine-checkable verdict for QA gates / logs, in
    /// priority order. `"off-tick"` is the only passing value.
    pub fn verdict(&self) -> &'static str {
        if !self.hooks_seen {
            "unwired"
        } else if self.violations() > 0 {
            "violations"
        } else if self.unknown_thread_work() > 0 {
            "unknown-thread"
        } else if self.generate_off_tick == 0 {
            "no-generation-observed"
        } else {
            "off-tick"
        }
    }
}

pub fn chunk_audit_snapshot() -> ChunkAuditSnapshot {
    let load = |c: &AtomicU64| c.load(Ordering::Relaxed);
    ChunkAuditSnapshot {
        hooks_seen: AUDIT_HOOKS_SEEN.load(Ordering::Relaxed),
        generate_on_tick: load(&AUDIT_GEN_ON_TICK),
        generate_off_tick: load(&AUDIT_GEN_OFF_TICK),
        generate_unknown_thread: load(&AUDIT_GEN_UNKNOWN),
        generate_on_tick_ms: load(&AUDIT_GEN_ON_TICK_US) as f64 / 1000.0,
        generate_on_tick_max_ms:
            load(&AUDIT_GEN_ON_TICK_MAX_US) as f64 / 1000.0,
        encode_on_tick: load(&AUDIT_ENCODE_ON_TICK),
        encode_off_tick: load(&AUDIT_ENCODE_OFF_TICK),
        encode_unknown_thread: load(&AUDIT_ENCODE_UNKNOWN),
        encode_on_tick_ms:
            load(&AUDIT_ENCODE_ON_TICK_US) as f64 / 1000.0,
        blocking_waits_on_tick: load(&AUDIT_WAIT_ON_TICK),
        blocking_waits_off_tick: load(&AUDIT_WAIT_OFF_TICK),
        blocking_waits_unknown_thread: load(&AUDIT_WAIT_UNKNOWN),
        blocking_wait_on_tick_ms:
            load(&AUDIT_WAIT_ON_TICK_US) as f64 / 1000.0,
        blocking_wait_on_tick_max_ms:
            load(&AUDIT_WAIT_ON_TICK_MAX_US) as f64 / 1000.0,
        cache_hit_sends: load(&AUDIT_CACHE_HIT_SENDS),
        cache_miss_deferred: load(&AUDIT_CACHE_MISS_DEFERRED),
    }
}

/// Zero all audit counters (tests / `/perf` reset). Does not
/// clear thread roles.
pub fn reset_chunk_audit() {
    for c in [
        &AUDIT_GEN_ON_TICK, &AUDIT_GEN_OFF_TICK, &AUDIT_GEN_UNKNOWN,
        &AUDIT_GEN_ON_TICK_US, &AUDIT_GEN_ON_TICK_MAX_US,
        &AUDIT_ENCODE_ON_TICK, &AUDIT_ENCODE_OFF_TICK,
        &AUDIT_ENCODE_UNKNOWN, &AUDIT_ENCODE_ON_TICK_US,
        &AUDIT_WAIT_ON_TICK, &AUDIT_WAIT_OFF_TICK,
        &AUDIT_WAIT_UNKNOWN, &AUDIT_WAIT_ON_TICK_US,
        &AUDIT_WAIT_ON_TICK_MAX_US, &AUDIT_CACHE_HIT_SENDS,
        &AUDIT_CACHE_MISS_DEFERRED,
    ] {
        c.store(0, Ordering::Relaxed);
    }
    AUDIT_HOOKS_SEEN.store(false, Ordering::Relaxed);
}

/// One-line audit summary for `report()` / logs. When no hook
/// has ever fired it says so in words: unwired zeros must
/// never be quoted as "chunk gen is off-tick".
pub fn chunk_audit_report() -> String {
    let mut out = String::with_capacity(320);
    write_chunk_audit_report(&mut out);
    out
}

/// BH-perf14: `chunk_audit_report` written into the
/// caller's buffer, so `TickProfiler::report` does not
/// allocate a temporary audit `String` just to copy it
/// into its own. Byte-identical output.
fn write_chunk_audit_report(out: &mut String) {
    use std::fmt::Write as _;
    let a = chunk_audit_snapshot();
    if !a.hooks_seen {
        out.push_str("chunk-gen audit: no hooks reported                 (unwired = unmeasured, not proof gen is off-tick)");
        return;
    }
    // Saturating denominator: a wrapped sum would print a
    // hit rate over 100% (or n/a over real sends).
    let sends = a.cache_hit_sends.saturating_add(a.cache_miss_deferred);
    let _ = write!(
        out,
        "chunk-gen audit [{}]: gen on-tick {} ({:.1}ms, max {:.1}ms) \
         off-tick {} unknown-thread {}, \
         encode on-tick {} ({:.1}ms), \
         tick blocking waits {} ({:.1}ms total, max {:.1}ms) \
         off-tick {} unknown {}, \
         cache-hit sends {} / deferred {} (",
        a.verdict(),
        a.generate_on_tick, a.generate_on_tick_ms,
        a.generate_on_tick_max_ms,
        a.generate_off_tick, a.generate_unknown_thread,
        a.encode_on_tick, a.encode_on_tick_ms,
        a.blocking_waits_on_tick, a.blocking_wait_on_tick_ms,
        a.blocking_wait_on_tick_max_ms,
        a.blocking_waits_off_tick, a.blocking_waits_unknown_thread,
        a.cache_hit_sends, a.cache_miss_deferred,
    );
    if sends > 0 {
        let _ = write!(
            out, "{:.0}%",
            a.cache_hit_sends as f64 * 100.0 / sends as f64);
    } else {
        out.push_str("n/a");
    }
    out.push(')');
}

// ---------------------------------------------------------------------------
// Thread-pool budget (one budget, reserves for tick + client)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolPlan {
    pub global: usize,
    pub network: usize,
    pub chunk: usize,
    pub entity: usize,
    /// Cores deliberately left for the tick thread and, on
    /// Android, the Bedrock client rendering on the same SoC.
    pub reserved: usize,
}

impl PoolPlan {
    pub fn total(&self) -> usize {
        self.global + self.network + self.chunk + self.entity
    }
}

/// Pool sizes from one budget (wired via `auto_thread_budget`
/// in `server.rs`; explicit server.properties counts win). The
/// pre-072 Android auto budget on an 8-core phone was global 2
/// + network 2 + chunk 4 + entity 2 = 10 pool threads, plus
/// tick thread, tokio runtime and the client itself —
/// oversubscribed, so the tick thread queued behind chunk
/// generation on the big cores. This plan caps pool threads
/// at `cores - reserved` (except a 2-thread floor on 1-2 core
/// devices, where chunk+network must still both run):
/// Android reserves 3 (tick + client
/// render + client main), desktop reserves 1 (tick). Chunk gen
/// keeps the largest share because it is the measured bottleneck;
/// entity tick is 1-2 because mob AI at phone populations is
/// sub-millisecond and rayon wakeups cost more than they save
/// below ~100 mobs (see PARALLEL_NOTES 072-perf).
#[must_use]
pub fn pool_plan(cores: usize, android: bool) -> PoolPlan {
    let cores = cores.max(1);
    if android {
        // Reserve tick + client render + client main. On tiny
        // SoCs reserve less so at least chunk+network can run.
        let reserved = if cores >= 8 { 4 } else if cores >= 6 { 3 } else if cores >= 4 { 2 } else { 1 }; // perf: reserve client+tick on 8-core phones; Go sidecars capped separately
        let budget = cores.saturating_sub(reserved).max(2);
        // Chunk gen is the bottleneck and gets the rest; entity
        // ticking shares the tick thread (0) on small budgets —
        // mob AI is sub-ms at phone populations, a dedicated pool
        // only pays off on big SoCs. global 0 = reuse chunk pool
        // for misc rayon work instead of a fourth pool.
        let network = 1;
        let entity = if cores >= 12 { 2 } else if budget >= 5 { 1 } else { 0 };
        let chunk = budget.saturating_sub(network + entity).max(1);
        PoolPlan { global: 0, network, chunk, entity, reserved }
    } else {
        let reserved = 1;
        let budget = cores.saturating_sub(reserved).max(2);
        let chunk = (budget / 2).max(1);
        // BH-lane13: on 2-3 core desktops the old max(1) entity
        // pool pushed total+reserved past the core count; entity
        // shares the tick thread until the budget can afford it.
        let entity = if budget >= 4 { (budget / 4).max(1) } else { 0 };
        let network = (budget / 4).clamp(1, 4);
        let global = budget.saturating_sub(chunk + entity + network);
        PoolPlan { global, network, chunk, entity, reserved }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    #[test]
    fn perf_072_profiler_avg_p95_hottest() {
        let mut p = TickProfiler::new();
        for i in 0..100 {
            p.record_ms(Phase::Total, if i == 99 { 500.0 } else { 10.0 });
            p.record_ms(Phase::ChunkFlush, 8.0);
            p.record_ms(Phase::Entities, 1.0);
        }
        assert!((p.mspt() - 14.9).abs() < 0.01);
        assert_eq!(p.stats(Phase::Total).percentile_ms(0.95), 10.0);
        assert_eq!(p.stats(Phase::Total).max_ms, 500.0);
        assert_eq!(p.stats(Phase::Total).over_budget, 1);
        assert_eq!(p.hottest(), Some((Phase::ChunkFlush, 8.0)));
        assert!(p.report().contains("chunk-flush"));
        assert_eq!(p.implied_tps(), Some(20.0));
        let mut slow = TickProfiler::new();
        slow.record_ms(Phase::Total, 100.0);
        assert_eq!(slow.implied_tps(), Some(10.0));
    }

    #[test]
    fn perf_072_budget_shrinks_under_load() {
        let idle = TickBudget::from_mspt(2.0, 3.0, 0);
        assert_eq!(idle.chunk_sends, 12);
        assert!(idle.visibility_scan);
        let saturated = TickBudget::from_mspt(42.0, 80.0, 1);
        assert_eq!(saturated.chunk_sends, 2);
        assert_eq!(saturated.optional_ms, 0.0);
        assert!(!saturated.visibility_scan); // tick 1, period 4
        assert!(TickBudget::from_mspt(42.0, 80.0, 4).visibility_scan);
        // Prefetch never stops: warming the cache is how we recover.
        assert!(saturated.chunk_prefetch > 0);
    }

    #[test]
    fn perf_072_chunk_plan_never_sends_misses() {
        let budget = TickBudget::from_mspt(2.0, 3.0, 0);
        // Head of queue is a miss; cached chunks behind it still go.
        let cached = [false, true, true, false, true];
        let plan = plan_chunk_flush(&cached, &budget, 0.2);
        assert_eq!(plan.send, vec![1, 2, 4]);
        assert_eq!(plan.prefetch, vec![0, 3]);
        assert_eq!(plan.deferred, 0);
        // Saturated tick: at most 2 sends, misses only prefetch.
        let sat = TickBudget::from_mspt(60.0, 90.0, 0);
        let plan = plan_chunk_flush(&[true; 20], &sat, 0.2);
        assert_eq!(plan.send.len(), 2);
        assert_eq!(plan.deferred, 18);
        let plan = plan_chunk_flush(&[false; 20], &sat, 0.2);
        assert!(plan.send.is_empty());
        assert_eq!(plan.prefetch.len(), sat.chunk_prefetch);
    }

    #[test]
    fn perf_072_eviction_keeps_near_chunks() {
        // (key, last_used, dist2): near chunks survive even if old.
        let entries: Vec<(i32, u64, i64)> = (0..10)
            .map(|i| (i, i as u64, (i as i64) * 10))
            .collect();
        let evict = plan_eviction(&entries, 6, 25);
        assert_eq!(evict.len(), 4);
        assert!(evict.iter().all(|k| *k >= 3)); // dist2 > 25
        assert_eq!(evict[0], 9); // farthest first
        assert!(plan_eviction(&entries, 10, 25).is_empty());
    }

    #[test]
    fn perf_072_visibility_transitions_only() {
        let mobs = [
            VisMob { id: 1, pos: [0.0, 64.0, 0.0], dead: false, always: false },
            VisMob { id: 2, pos: [500.0, 64.0, 0.0], dead: false, always: false },
            VisMob { id: 3, pos: [10.0, 64.0, 0.0], dead: true, always: false },
            VisMob { id: 4, pos: [900.0, 64.0, 0.0], dead: false, always: true },
            VisMob { id: 5, pos: [200.0, 64.0, 0.0], dead: false, always: false },
        ];
        let seen: HashSet<i64> = [1, 5].into_iter().collect();
        let diff = visibility_diff(&mobs, &seen, [0.0, 64.0, 0.0], 64.0);
        assert_eq!(diff.show, vec![4]); // dragon; 1 already seen, 3 corpse
        assert_eq!(diff.hide, vec![5]); // left range
        // Boundary hysteresis: at 70 blocks with vis 64, a seen mob
        // stays (hide radius 72), an unseen mob is not shown.
        let edge = [VisMob { id: 9, pos: [70.0, 64.0, 0.0],
                             dead: false, always: false }];
        let seen9: HashSet<i64> = [9].into_iter().collect();
        assert!(visibility_diff(&edge, &seen9, [0.0, 64.0, 0.0], 64.0).hide.is_empty());
        assert!(visibility_diff(&edge, &HashSet::new(), [0.0, 64.0, 0.0], 64.0)
            .show.is_empty());
    }



    #[test]
    fn perf_072_pool_plan_never_oversubscribes() {
        for cores in 1..=16 {
            for android in [true, false] {
                let plan = pool_plan(cores, android);
                assert!(plan.chunk >= 1 && plan.network >= 1);
                if cores >= 4 {
                    assert!(plan.total() + plan.reserved <= cores + 1,
                        "cores={cores} android={android} plan={plan:?}");
                }
            }
        }
        // 8-core phone: was 2+2+4+2=10 pool threads; now <= 5.
        let phone = pool_plan(8, true);
        assert!(phone.total() <= 5, "{phone:?}");
        assert_eq!(phone.reserved, 3);
    }



    // -- BH-laneQ -----------------------------------------------------

    #[test]
    fn bh_q_profiler_rejects_nonfinite_samples() {
        let mut p = TickProfiler::new();
        p.record_ms(Phase::Total, 10.0);
        p.record_ms(Phase::Total, f32::NAN);
        p.record_ms(Phase::Total, f32::INFINITY);
        p.record_ms(Phase::Total, -5.0);
        // BH-wave5: negative is dropped, not clamped to an
        // instant 0.0ms tick dragging MSPT toward perfect.
        assert_eq!(p.stats(Phase::Total).len(), 1);
        assert_eq!(p.mspt(), 10.0);
        assert!(p.report().contains("MSPT"));
    }

    #[test]
    fn bh_q_budget_nonfinite_reads_saturated_not_idle() {
        for (avg, p95) in [(f32::NAN, 3.0), (2.0, f32::NAN),
                           (f32::INFINITY, 3.0)] {
            let b = TickBudget::from_mspt(avg, p95, 1);
            assert_eq!(b.chunk_sends, 2, "avg={avg} p95={p95}");
            assert_eq!(b.optional_ms, 0.0);
        }
    }

    #[test]
    fn bh_q_chunk_plan_sanitizes_estimate() {
        let budget = TickBudget::from_mspt(2.0, 3.0, 0);
        // Negative estimate: must not blow past optional_ms.
        let plan = plan_chunk_flush(&[true; 20], &budget, -100.0);
        assert!(plan.send.len() <= budget.chunk_sends);
        // NaN estimate: minimum sends still flow, no stall/panic.
        let plan = plan_chunk_flush(&[true; 20], &budget, f32::NAN);
        assert_eq!(plan.send.len(), 2);
    }




    #[test]
    fn bh_q_dead_always_visible_mob_is_hidden() {
        let mobs = [VisMob {
            id: 7, pos: [900.0, 64.0, 0.0], dead: true, always: true,
        }];
        let seen: HashSet<i64> = [7].into_iter().collect();
        let diff = visibility_diff(&mobs, &seen, [0.0, 64.0, 0.0], 64.0);
        assert_eq!(diff.hide, vec![7]);
        assert!(diff.show.is_empty());
    }

    // -- BH-lane13 ----------------------------------------------------

    #[test]
    fn bh_13_chunk_plan_zero_budget_pauses_sends() {
        let mut budget = TickBudget::from_mspt(2.0, 3.0, 0);
        budget.chunk_sends = 0; // explicit pause (heavy-packet gate)
        let plan = plan_chunk_flush(&[true, true, true], &budget, 0.1);
        assert!(plan.send.is_empty(), "floor overrode pause: {plan:?}");
        assert_eq!(plan.deferred, 3);
        // Saturated budget still gets its 2-send floor.
        let sat = TickBudget::from_mspt(60.0, 90.0, 0);
        assert_eq!(plan_chunk_flush(&[true; 5], &sat, 99.0).send.len(), 2);
    }

    #[test]
    fn bh_13_profiler_sanitizes_budget_and_visibility_nan() {
        let mut p = TickProfiler::new();
        p.tick_budget_ms = f32::NAN;
        p.record_ms(Phase::Total, 100.0);
        assert_eq!(p.stats(Phase::Total).over_budget, 1);
        assert!(p.report().contains("over 50ms"));
        // NaN distance / NaN position: seen mob hidden, none shown.
        let mobs = [
            VisMob { id: 1, pos: [0.0, 64.0, 0.0], dead: false, always: false },
            VisMob { id: 2, pos: [f64::NAN, 64.0, 0.0], dead: false, always: false },
        ];
        let seen: HashSet<i64> = [1, 2].into_iter().collect();
        let diff = visibility_diff(&mobs, &seen, [0.0, 64.0, 0.0], f64::NAN);
        assert_eq!(diff.hide, vec![1, 2]);
        assert!(diff.show.is_empty());
        // BH-net: NaN player position hides seen, shows none;
        // +inf distance is unlimited, not zero.
        let diff = visibility_diff(&mobs, &seen, [f64::NAN, 64.0, 0.0], 64.0);
        assert_eq!(diff.hide, vec![1, 2]);
        assert!(diff.show.is_empty());
        let far = [VisMob { id: 3, pos: [5000.0, 64.0, 0.0],
                             dead: false, always: false }];
        let diff = visibility_diff(&far, &HashSet::new(),
                                   [0.0, 64.0, 0.0], f64::INFINITY);
        assert_eq!(diff.show, vec![3]);
        let seen3: HashSet<i64> = [3].into_iter().collect();
        assert!(visibility_diff(&far, &seen3, [0.0, 64.0, 0.0],
                                f64::INFINITY).hide.is_empty());
    }

    #[test]
    fn bh_13_transport_window() {
        let w = TransportWindow::new(0, 0, 0); // sanitized, no deadlock
        assert!(w.window_bytes() >= 1);
        let mut w = TransportWindow::lan_default();
        assert!(w.can_send(0, usize::MAX / 2)); // idle oversize allowed
        assert!(!w.can_send(w.window_bytes(), 1)); // full window blocks
        assert_eq!(w.allowance(w.window_bytes() + 5), 0);
        let before = w.window_bytes();
        w.on_ack(0); // BH-net: zero-byte ACK grows nothing
        assert_eq!(w.window_bytes(), before);
        w.on_ack(before);
        assert!(w.window_bytes() > before);
        w.on_loss();
        assert!(w.window_bytes() < before);
        w.on_timeout();
        assert_eq!(w.window_bytes(), 4 * 1400);
        // Growth is capped at max.
        for _ in 0..100 {
            w.on_ack(usize::MAX / 4);
        }
        assert_eq!(w.window_bytes(), 256 * 1400);
    }

    #[test]
    fn bh_13_pool_plan_small_desktop_not_oversubscribed() {
        for cores in 3..=16 {
            let plan = pool_plan(cores, false);
            assert!(
                plan.total() + plan.reserved <= cores,
                "cores={cores} plan={plan:?}"
            );
        }
    }

    // -- BH-perf ------------------------------------------------------

    #[test]
    fn bh_perf_oversize_chunk_not_starved_by_exempt_traffic() {
        let w = TransportWindow::new(1000, 100, 10_000);
        // Oversize batch, window not full (exempt traffic in
        // flight): must progress, not wait for in_flight == 0.
        assert!(w.can_send(999, 5000));
        assert!(w.can_send(0, 5000));
        // Window already full: oversize waits.
        assert!(!w.can_send(1000, 5000));
        assert!(!w.can_send(5000, 5000));
        // Normal units must still fit exactly.
        assert!(w.can_send(999, 1));
        assert!(!w.can_send(999, 2));
        // Zero-byte unit never blocks.
        assert!(w.can_send(usize::MAX, 0));
    }

    #[test]
    fn bh_perf_ack_growth_capped_and_split_proof() {
        // One huge/duplicated ACK: at most ~window/16 growth.
        let mut w = TransportWindow::lan_default();
        let before = w.window_bytes();
        w.on_ack(usize::MAX / 4);
        assert_eq!(w.window_bytes(), before + before / 16);
        // Split ACKs grow the same as one combined ACK.
        let mut a = TransportWindow::new(1600, 100, 100_000);
        let mut b = TransportWindow::new(1600, 100, 100_000);
        for _ in 0..16 {
            a.on_ack(100);
        }
        b.on_ack(1600);
        assert_eq!(a.window_bytes(), b.window_bytes());
        // Tiny ACKs accumulate via credit, no +1 rounding each.
        let mut c = TransportWindow::new(1600, 100, 100_000);
        c.on_ack(8);
        assert_eq!(c.window_bytes(), 1600);
        c.on_ack(8);
        assert_eq!(c.window_bytes(), 1601);
    }

    #[test]
    fn bh_perf_loss_once_per_ack_epoch() {
        let mut w = TransportWindow::lan_default();
        let before = w.window_bytes();
        w.on_loss();
        assert_eq!(w.window_bytes(), before / 2);
        // Repeated NACK/resend for the same flight: no re-halving.
        w.on_loss();
        w.on_loss();
        assert_eq!(w.window_bytes(), before / 2);
        // ACK progress re-arms the decrease.
        w.on_ack(1600);
        let mid = w.window_bytes();
        w.on_loss();
        assert_eq!(w.window_bytes(), (mid / 2).max(4 * 1400));
        // Timeout still floors regardless of epoch state.
        w.on_timeout();
        assert_eq!(w.window_bytes(), 4 * 1400);
    }

    #[test]
    fn bh_perf_chunk_plan_invariant_and_optional_sanitize() {
        // send + prefetch + deferred == queue, indices unique,
        // sends/prefetch in queue order, for varied budgets.
        let cached: Vec<bool> = (0..97).map(|i| i % 3 != 0).collect();
        for (avg, p95) in [(2.0, 3.0), (20.0, 25.0), (60.0, 90.0)] {
            let budget = TickBudget::from_mspt(avg, p95, 0);
            let plan = plan_chunk_flush(&cached, &budget, 0.3);
            assert_eq!(
                plan.send.len() + plan.prefetch.len() + plan.deferred,
                cached.len()
            );
            assert!(plan.send.windows(2).all(|w| w[0] < w[1]));
            assert!(plan.prefetch.windows(2).all(|w| w[0] < w[1]));
            assert!(plan.send.iter().all(|&i| cached[i]));
            assert!(plan.prefetch.iter().all(|&i| !cached[i]));
            assert!(plan.send.len() <= budget.chunk_sends);
            assert!(plan.prefetch.len() <= budget.chunk_prefetch);
        }
        // NaN/negative optional_ms: floor sends only, no stall.
        let mut budget = TickBudget::from_mspt(2.0, 3.0, 0);
        for bad in [f32::NAN, -5.0] {
            budget.optional_ms = bad;
            assert_eq!(plan_chunk_flush(&[true; 20], &budget, 0.1)
                .send.len(), 2);
        }
        // +inf optional_ms: chunk_sends cap still binds.
        budget.optional_ms = f32::INFINITY;
        assert_eq!(plan_chunk_flush(&[true; 20], &budget, 0.1)
            .send.len(), budget.chunk_sends);
    }

    // -- BH-D (supervisor D, half-wired audit) -----------------------

    #[test]
    fn bh_d_profiler_phases_5_of_13_honesty() {
        let wired: Vec<Phase> = Phase::ALL.iter().copied()
            .filter(|p| p.recorded_by_server()).collect();
        assert_eq!(wired, vec![
            Phase::ChunkFlush, Phase::Entities, Phase::Containers,
            Phase::BlockEngines, Phase::Total,
        ]);
        let mut p = TickProfiler::new();
        assert_eq!(p.recorded_phases(), 0);
        for phase in wired {
            p.record_ms(phase, 5.0);
        }
        assert_eq!(p.recorded_phases(), 5);
        assert!(p.report().contains("phases 5/13 recorded"),
            "{}", p.report());
        // Unrecorded phases stay empty, so phase rows cannot
        // be mistaken for a full breakdown.
        assert!(p.stats(Phase::Players).is_empty());
        assert!(p.stats(Phase::MsgDrain).is_empty());
    }

    #[test]
    fn bh_d_transport_observe_derives_stall_timeout() {
        let mut w = TransportWindow::lan_default();
        let floor = 4 * 1400;
        // In flight, no ACK progress: fires at >= 2s, not before.
        assert!(!w.observe(100.0, 5000));
        assert!(!w.observe(101.9, 5000));
        assert!(w.observe(102.0, 5000));
        assert_eq!(w.window_bytes(), floor);
        assert_eq!(w.event_counts(), (0, 0, 1));
        // Persisting stall re-fires once per interval.
        assert!(!w.observe(103.0, 5000));
        assert!(w.observe(104.0, 5000));
        assert_eq!(w.event_counts().2, 2);
        // BH-perf: sufficient ACK progress (a full flight's
        // worth) resets the stall clock; a trickle does not
        // (see bh_perf_trickle_ack_does_not_defeat_stall).
        w.on_ack(5000);
        assert!(!w.observe(105.0, 5000));
        assert!(!w.observe(106.9, 5000));
        // Draining to zero also resets; next flight starts fresh.
        assert!(!w.observe(107.0, 0));
        assert!(!w.observe(120.0, 5000));
        assert!(!w.observe(121.0, 5000));
        assert!(w.observe(122.0, 5000));
        // Bad clocks never fire and never poison the state.
        assert!(!w.observe(f64::NAN, 5000));
        assert!(!w.observe(50.0, 5000)); // backwards: restart
        assert!(!w.observe(51.0, 5000));
        assert!(w.observe(52.0, 5000));
        // Custom/invalid intervals: invalid falls back to 2s.
        let mut v = TransportWindow::lan_default();
        assert!(!v.observe_with_timeout(0.0, 1, f64::NAN));
        assert!(!v.observe_with_timeout(1.0, 1, -3.0));
        assert!(v.observe_with_timeout(2.0, 1, 0.0));
    }

    #[test]
    fn bh_d_transport_on_event_mapping_and_counts() {
        let mut w = TransportWindow::lan_default();
        let before = w.window_bytes();
        w.on_event(TransportEvent::Acked { bytes: before });
        assert!(w.window_bytes() > before);
        let grown = w.window_bytes();
        // A burst of NACK resends = one halving (one epoch),
        // but every signal is counted for wiring proof.
        for _ in 0..5 {
            w.on_event(TransportEvent::NackResent { bytes: 1400 });
        }
        assert_eq!(w.window_bytes(), (grown / 2).max(4 * 1400));
        w.on_event(TransportEvent::TimeoutResent { bytes: 1400 });
        assert_eq!(w.window_bytes(), 4 * 1400);
        w.on_event(TransportEvent::StallTimeout);
        assert_eq!(w.event_counts(), (1, 5, 2));
        // Zero-byte ACK is not progress and not counted.
        w.on_event(TransportEvent::Acked { bytes: 0 });
        assert_eq!(w.event_counts().0, 1);
    }

    // -- BH-perf (observe hooks + profiler phases) -------------------

    #[test]
    fn bh_perf_trickle_ack_does_not_defeat_stall() {
        let mut w = TransportWindow::lan_default();
        assert!(!w.observe(0.0, 22_400));
        // One MTU ACKed every 1.9s: old code reset the clock
        // on each and never floored this effectively-dead peer.
        for i in 1..=3 {
            w.on_ack(1400);
            assert!(!w.observe(i as f64 * 0.5, 22_400));
        }
        assert!(w.observe(2.0, 22_400), "trickle defeated stall");
        assert_eq!(w.window_bytes(), 4 * 1400);
        // Split ACKs summing to a full flight do clear it.
        let mut v = TransportWindow::lan_default();
        assert!(!v.observe(0.0, 5600));
        for _ in 0..4 {
            v.on_ack(1400);
        }
        assert_eq!(v.stall_age_secs(10.0), None);
        assert!(!v.observe(10.0, 5600)); // fresh watch starts
        assert!(!v.observe(11.9, 5600));
    }

    #[test]
    fn bh_perf_note_sent_flight_age_and_no_postpone() {
        let mut w = TransportWindow::lan_default();
        // Sent at t=0, session loop starved until t=1.5:
        // stall still fires at t=2, not t=3.5.
        w.note_sent(0.0, 5000);
        assert!(!w.observe(1.5, 5000));
        // Fresh sends into the stalled flight do not postpone.
        w.note_sent(1.9, 9000);
        assert!(w.observe(2.0, 9000));
        assert_eq!(w.stall_age_secs(2.5), Some(0.5));
        assert_eq!(w.stall_age_secs(f64::NAN), None);
        // Bad clock / drained flight clear or ignore cleanly.
        w.note_sent(f64::NAN, 5000);
        w.note_sent(3.0, 0);
        assert_eq!(w.stall_age_secs(3.0), None);
    }

    #[test]
    fn bh_perf_observe_drain_to_quarter_restarts_watch() {
        let mut w = TransportWindow::lan_default();
        assert!(!w.observe(0.0, 20_000));
        // 80% ACKed (below the full-flight bar) and first
        // observe is after the interval: no floor over a
        // flight that has effectively drained.
        w.on_ack(16_000);
        assert!(!w.observe(2.5, 4_000));
        // Remainder then stalls for real.
        assert!(!w.observe(4.4, 4_000));
        assert!(w.observe(4.5, 4_000));
    }

    #[test]
    fn bh_perf_sample_one_call_hook() {
        let mut w = TransportWindow::lan_default();
        // Datagram branch: acked derived as prev - current.
        assert!(!w.sample(0.0, 5000, 0));
        assert!(!w.sample(1.0, 0, 5000)); // full flight ACKed
        assert_eq!(w.event_counts(), (1, 0, 0));
        assert!(!w.sample(2.0, 5000, 0));
        assert!(w.sample(4.0, 5000, 0)); // stall fires via sample
        assert_eq!(w.event_counts(), (1, 0, 1));
    }

    #[test]
    fn bh_perf_profiler_nesting_unattributed_and_lap_clock() {
        // Classification: 10 top-level + nested + outside + total.
        let count = |n: PhaseNesting| Phase::ALL.iter()
            .filter(|p| p.nesting() == n).count();
        assert_eq!(count(PhaseNesting::TopLevel), 10);
        assert_eq!(count(PhaseNesting::NestedInEntities), 1);
        assert_eq!(count(PhaseNesting::OutsideTotal), 1);
        assert!(Phase::ALL.iter().all(|p| !p.wiring_site().is_empty()));
        // Unattributed excludes nested/outside (no double count).
        let mut p = TickProfiler::new();
        p.record_ms(Phase::Total, 40.0);
        p.record_ms(Phase::Entities, 10.0);
        p.record_ms(Phase::Visibility, 9.0); // inside Entities
        p.record_ms(Phase::MsgDrain, 30.0); // outside Total
        p.record_ms(Phase::ChunkFlush, 5.0);
        assert_eq!(p.unattributed_ms(), 25.0);
        assert!(p.report().contains("unattributed 25.00ms"),
            "{}", p.report());
        // Fully attributed top-level chain: remainder is zero,
        // never negative from nested/outside rows.
        p.record_ms(Phase::Players, 25.0);
        assert_eq!(p.unattributed_ms(), 0.0);
        // Lap clock: sequential laps attribute without overlap.
        let mut clock = PhaseClock::start();
        clock.rewind(Duration::from_millis(30));
        assert!(clock.elapsed_ms() >= 29.0);
        let mut q = TickProfiler::new();
        q.record_lap(Phase::Players, &mut clock);
        assert!(q.stats(Phase::Players).avg_ms() >= 29.0);
        q.record_lap(Phase::Entities, &mut clock);
        assert!(q.stats(Phase::Entities).avg_ms() < 29.0);
        clock.reset();
        assert!(clock.elapsed_ms() < 29.0);
    }

    // -- BH-perf 2026-12-16: TPS/MSPT correctness + chunk audit ----

    #[test]
    fn bh_perf2_window_stats_decay_lifetime_do_not() {
        let mut p = TickProfiler::new();
        p.record_ms(Phase::Total, 500.0); // one ancient spike
        for _ in 0..300 {
            p.record_ms(Phase::Total, 10.0);
        }
        let total = p.stats(Phase::Total);
        assert_eq!(total.window_max_ms(), 10.0); // spike rotated out
        assert_eq!(total.max_ms, 500.0); // lifetime kept, labelled
        assert_eq!(total.over_budget_window(50.0), 0);
        assert_eq!(total.over_budget, 1);
        assert_eq!(p.total_samples(), 301);
        assert_eq!(total.last_ms(), Some(10.0));
        assert_eq!(total.recent_avg_ms(20), 10.0);
        let r = p.report();
        assert!(r.contains("0 of last 240 ticks over 50ms"), "{r}");
        assert!(r.contains("lifetime: 301 ticks"), "{r}");
        // Absurd finite sample saturates instead of inf-poisoning.
        let mut q = TickProfiler::new();
        q.record_ms(Phase::Total, 1e38);
        assert!(q.mspt().is_finite());
        // NaN percentile q = median, not minimum.
        let mut ring = RingStats::default();
        for v in [1.0, 2.0, 100.0] { ring.push(v, 50.0); }
        assert_eq!(ring.percentile_ms(f32::NAN), 2.0);
    }

    #[test]
    fn bh_perf_percentile_select_matches_sorted_reference() {
        // percentile_of selects instead of sorting (hot path:
        // per-player-slice TickBudget feed in server.rs); pin
        // exact equality with the sorted nearest-rank reference
        // over a full ring with duplicates, every edge q.
        let mut seed = 0x2545_F491u32;
        let mut ring = RingStats::default();
        let mut vals: Vec<f32> = Vec::new();
        for _ in 0..240 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let v = (seed % 6000) as f32 / 100.0;
            ring.push(v, 50.0);
            vals.push(v);
        }
        vals.sort_by(|a, b| a.partial_cmp(b).unwrap());
        for q in [0.0f32, 0.25, 0.5, 0.95, 0.99, 1.0, f32::NAN] {
            let qc = if q.is_finite() { q.clamp(0.0, 1.0) } else { 0.5 };
            let rank = ((qc * vals.len() as f32).ceil() as usize)
                .clamp(1, vals.len());
            assert_eq!(ring.percentile_ms(q), vals[rank - 1], "q={q}");
        }
        // recent_percentile_ms over the last 20 pushes.
        let mut ring2 = RingStats::default();
        let mut tail: Vec<f32> = Vec::new();
        for i in 0..240 {
            let v = ((i * 37) % 61) as f32;
            ring2.push(v, 50.0);
            if i >= 220 { tail.push(v); }
        }
        tail.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let rank = ((0.95f32 * 20.0).ceil() as usize).clamp(1, 20);
        assert_eq!(ring2.recent_percentile_ms(20, 0.95), tail[rank - 1]);
    }

    #[test]
    fn bh_perf2_sporadic_phase_weighted_not_raw() {
        let mut p = TickProfiler::new();
        for i in 0..100 {
            p.record_ms(Phase::Total, 20.0);
            p.record_ms(Phase::Entities, 5.0);
            if i == 0 {
                p.record_ms(Phase::Autosave, 30.0); // once per 100
            }
            p.record_ms(Phase::Visibility, 4.0); // nested in Entities
            p.record_ms(Phase::MsgDrain, 9.0); // outside Total
        }
        assert!((p.weighted_avg_ms(Phase::Autosave) - 0.3).abs() < 0.01);
        // Nested/outside can never be "hottest slice of MSPT".
        assert_eq!(p.hottest(), Some((Phase::Entities, 5.0)));
        // Unattributed: 20 - 5 - 0.3, visibility/drain excluded.
        assert!((p.unattributed_ms() - 14.7).abs() < 0.01);
        let r = p.report();
        assert!(r.contains("30.00ms when run"), "{r}");
        assert!(r.contains("(inside entities)"), "{r}");
        assert!(r.contains("(outside total)"), "{r}");
    }

    #[test]
    fn bh_perf2_target_tps_and_budget_scaling() {
        let mut p = TickProfiler::new();
        p.record_ms(Phase::Total, 60.0);
        assert!((p.implied_tps().unwrap() - 16.7).abs() < 0.1); // vs 20 TPS
        p.set_target_tps(10.0); // 100ms period: 60ms is healthy
        assert_eq!(p.tick_budget_ms, 100.0);
        assert_eq!(p.implied_tps(), Some(10.0));
        p.set_target_tps(f32::NAN); // ignored
        assert_eq!(p.target_tps(), 10.0);
        p.target_tps = -3.0; // pub-field garbage reads as 20
        assert_eq!(p.target_tps(), 20.0);
        // Budget thresholds scale with period.
        assert_eq!(TickBudget::from_mspt_at(50.0, 50.0, 0, 10.0)
            .chunk_sends, 8); // 50ms of 100ms period: mid tier
        assert_eq!(TickBudget::from_mspt(60.0, 60.0, 0)
            .chunk_sends, 2); // saturated at 20 TPS
        assert_eq!(TickBudget::from_mspt_at(-1.0, 3.0, 1, 20.0)
            .chunk_sends, 2); // negative = broken, not idle
        // Recent-window feed recovers fast after a stall burst
        // that still saturates the 240-tick window.
        let mut q = TickProfiler::new();
        for _ in 0..60 { q.record_ms(Phase::Total, 200.0); }
        for _ in 0..30 { q.record_ms(Phase::Total, 5.0); }
        assert_eq!(TickBudget::from_mspt(
            q.mspt(), q.stats(Phase::Total).percentile_ms(0.95), 0)
            .chunk_sends, 2);
        assert_eq!(TickBudget::from_profiler(&q, 0).chunk_sends, 12);
    }

    #[test]
    fn bh_perf2_measured_tps_and_staleness() {
        let mut p = TickProfiler::new();
        assert_eq!(p.measured_tps(240), None);
        assert_eq!(p.last_tick_age_ms(), None);
        for _ in 0..5 {
            p.record_ms(Phase::Total, 10.0);
            std::thread::sleep(Duration::from_millis(10));
        }
        // ~10ms period => ~100 TPS measured, uncapped (sprint),
        // while implied stays capped at target.
        let m = p.measured_tps(240).unwrap();
        assert!(m > 40.0 && m < 200.0, "measured {m}");
        assert_eq!(p.implied_tps(), Some(20.0));
        assert!(p.last_tick_age_ms().unwrap() < 250.0);
        assert!(!p.report().contains("STALE"), "{}", p.report());
    }

    #[test]
    fn bh_perf2_chunk_audit_hooks() {
        reset_chunk_audit();
        // Unwired zeros must say so, never read as proof.
        assert!(chunk_audit_report().contains("no hooks reported"));
        assert!(!chunk_audit_snapshot().hooks_seen);
        // Unknown thread: not assumed off-tick.
        set_thread_role(ThreadRole::Unknown);
        audit_chunk_work(ChunkWorkKind::Generate, 100.0);
        // Tick thread generation + blocking wait: the sins.
        set_thread_role(ThreadRole::Tick);
        audit_chunk_work(ChunkWorkKind::Generate, 120.0);
        audit_chunk_work(ChunkWorkKind::BlockingWait, 80.0);
        audit_chunk_work(ChunkWorkKind::BlockingWait, f32::NAN);
        audit_chunk_work(ChunkWorkKind::CacheHitSend, 0.0);
        audit_chunk_work(ChunkWorkKind::CacheMissDeferred, 0.0);
        // Pool thread generation is the design working.
        set_thread_role(ThreadRole::ChunkPool);
        audit_chunk_work(ChunkWorkKind::Generate, 100.0);
        audit_chunk_work(ChunkWorkKind::BlockingWait, 100.0);
        {
            let _t = ChunkWorkTimer::start(ChunkWorkKind::Encode);
        }
        let a = chunk_audit_snapshot();
        assert!(a.hooks_seen);
        assert_eq!(a.generate_on_tick, 1);
        assert_eq!(a.generate_off_tick, 1);
        assert_eq!(a.generate_unknown_thread, 1);
        assert_eq!(a.generate_on_tick_ms, 120.0);
        assert_eq!(a.encode_off_tick, 1);
        assert_eq!(a.blocking_waits_on_tick, 2);
        assert_eq!(a.blocking_wait_on_tick_ms, 80.0);
        assert_eq!(a.blocking_wait_on_tick_max_ms, 80.0);
        assert_eq!(a.cache_hit_sends, 1);
        assert_eq!(a.cache_miss_deferred, 1);
        assert!(chunk_audit_report().contains("gen on-tick 1"));
        assert_eq!(a.generate_on_tick_max_ms, 120.0);
        assert_eq!(a.blocking_waits_off_tick, 1);
        assert_eq!(a.violations(), 3); // 1 gen + 0 encode + 2 waits
        assert_eq!(a.unknown_thread_work(), 1);
        assert_eq!(a.verdict(), "violations");
        assert!(!a.gen_proven_off_tick());
        // Clean run: only pool generation -> proven off-tick.
        // Guard restores the previous (Unknown) role on drop;
        // cancelled timer records nothing.
        reset_chunk_audit();
        assert_eq!(chunk_audit_snapshot().verdict(), "unwired");
        set_thread_role(ThreadRole::Unknown);
        {
            let _g = ThreadRoleGuard::enter(ThreadRole::ChunkPool);
            assert_eq!(thread_role(), ThreadRole::ChunkPool);
            ChunkWorkTimer::start(ChunkWorkKind::Generate).finish();
            ChunkWorkTimer::start(ChunkWorkKind::Generate).cancel();
        }
        assert_eq!(thread_role(), ThreadRole::Unknown);
        let clean = chunk_audit_snapshot();
        assert_eq!(clean.generate_off_tick, 1);
        assert!(clean.gen_proven_off_tick());
        assert_eq!(clean.verdict(), "off-tick");
        assert!(chunk_audit_report().contains("[off-tick]"));
        // Cache hits alone never prove generation is off-tick.
        reset_chunk_audit();
        audit_chunk_work(ChunkWorkKind::CacheHitSend, 0.0);
        assert_eq!(
            chunk_audit_snapshot().verdict(),
            "no-generation-observed"
        );
        // Leave global state clean for other tests' reports.
        set_thread_role(ThreadRole::Unknown);
        reset_chunk_audit();
    }

    // -- BH-perf 2026-12-16b: hook checklist + honest TPS -----------

    #[test]
    fn bh_perf3_server_ready_hooks_exact_and_unique() {
        // The checklist is the contract: every entry complete,
        // names unique, and the load-bearing hooks present.
        // Wiring one means deleting its entry in the same
        // change — this count makes that a deliberate edit.
        assert_eq!(SERVER_READY_HOOKS.len(), 13);
        let mut names: Vec<&str> =
            SERVER_READY_HOOKS.iter().map(|h| h.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SERVER_READY_HOOKS.len());
        for h in SERVER_READY_HOOKS {
            assert!(!h.call.is_empty() && !h.site.is_empty()
                && !h.note.is_empty(), "{h:?}");
        }
        for required in [
            "thread-role-tick", "audit-generate", "audit-blocking-wait",
            "target-tps-init", "target-tps-command",
            "budget-from-profiler", "tps-snapshot",
        ] {
            assert!(SERVER_READY_HOOKS.iter().any(|h| h.name == required),
                "missing hook {required}");
        }
        // BH-wave5: exact ordered contract, not just a subset —
        // adding/removing/reordering a hook is a deliberate
        // edit here and in the header wiring list together.
        let ordered: Vec<&str> =
            SERVER_READY_HOOKS.iter().map(|h| h.name).collect();
        assert_eq!(ordered, [
            "thread-role-tick", "thread-role-chunk-pool",
            "thread-role-prefetch", "audit-generate",
            "audit-encode", "audit-blocking-wait",
            "audit-cache-hit-miss", "target-tps-init",
            "target-tps-reload", "target-tps-command",
            "budget-from-profiler", "phase-lap-chain",
            "tps-snapshot",
        ]);
        // The TPS hook must route live consumers through the
        // stale-aware accessors, not the raw history fields.
        let tps_hook = SERVER_READY_HOOKS.iter()
            .find(|h| h.name == "tps-snapshot").unwrap();
        assert!(tps_hook.call.contains("current_measured_tps()"));
        assert!(tps_hook.site.contains("current_mspt()"));
    }

    #[test]
    fn bh_perf3_tps_unmeasured_is_not_perfect() {
        let p = TickProfiler::new();
        // Zero ticks: no figure may read as target/perfect.
        assert_eq!(p.mspt_opt(), None);
        assert_eq!(p.implied_tps(), None);
        assert_eq!(p.implied_tps_opt(), None);
        let s = p.tps_snapshot();
        assert_eq!(s.measured_tps, None);
        assert_eq!(s.implied_tps, None);
        assert_eq!(s.mspt, None);
        assert_eq!(s.mspt_min, None);
        assert_eq!(s.mspt_max, None);
        assert_eq!(s.mspt_samples, 0);
        assert_eq!(s.measured_ticks, 0);
        assert!(!s.stale);
        let r = p.report();
        assert!(r.contains("MSPT avg n/a"), "{r}");
        assert!(r.contains("unattributed n/a"), "{r}");
        assert!(!r.contains("avg 0.00ms"), "{r}");
        assert!(r.contains("implied TPS n/a/20 (no ticks yet)"), "{r}");
        assert!(r.contains("measured TPS n/a"), "{r}");
        // One tick: implied/MSPT exist, measured still needs 2.
        let mut q = TickProfiler::new();
        q.record_ms(Phase::Total, 100.0);
        assert_eq!(q.mspt_opt(), Some(100.0));
        assert_eq!(q.implied_tps_opt(), Some(10.0));
        assert_eq!(q.tps_snapshot().measured_tps, None);
        let qs = q.tps_snapshot();
        assert_eq!(qs.mspt_min, Some(100.0));
        assert_eq!(qs.mspt_max, Some(100.0));
        assert_eq!(qs.mspt_samples, 1);
        // Constructor form for the Game::new struct literal:
        // configured rate applies from birth, garbage is 20.
        let c = TickProfiler::with_target_tps(10.0);
        assert_eq!(c.target_tps(), 10.0);
        assert_eq!(c.tick_budget_ms, 100.0);
        assert_eq!(c.implied_tps(), None);
        assert_eq!(TickProfiler::with_target_tps(f32::NAN)
            .target_tps(), 20.0);
        // Budget before any tick: saturated floor, not idle-max.
        let b = TickBudget::from_profiler(&TickProfiler::new(), 0);
        assert_eq!(b.chunk_sends, 2);
        assert_eq!(b.optional_ms, 0.0);
        assert!(b.chunk_prefetch > 0);
    }

    #[test]
    fn bh_perf3_measured_window_labelled_and_stale_historical() {
        let mut p = TickProfiler::new();
        for _ in 0..5 {
            p.record_ms(Phase::Total, 10.0);
            std::thread::sleep(Duration::from_millis(10));
        }
        let (tps, n, span) = p.measured_tps_window(240).unwrap();
        assert_eq!(n, 5);
        assert!(span > 0.03 && span < 0.2, "span {span}");
        assert!((tps - 4.0 / span).abs() < 0.01);
        // Window cap honoured exactly.
        assert_eq!(p.measured_tps_window(3).unwrap().1, 3);
        assert_eq!(p.measured_tps_window(1), None);
        assert_eq!(p.measured_tps_window(0), None);
        let r = p.report();
        assert!(r.contains("measured TPS"), "{r}");
        assert!(r.contains("last 5 ticks over"), "{r}");
        assert!(!r.contains("STALE"), "{r}");
        assert!(!p.is_stale());
        assert_eq!(p.tps_snapshot().measured_ticks, 5);
    }

    // -- BH-wave5: stale != current, negative != instant ------

    #[test]
    fn bh_wave5_stale_snapshot_current_is_none_negative_dropped() {
        // Negative-only profiler: nothing measured, no perfect
        // implied TPS, no stamp/sample desync.
        let mut neg = TickProfiler::new();
        neg.record_ms(Phase::Total, -50.0);
        assert_eq!(neg.mspt_opt(), None);
        assert_eq!(neg.implied_tps(), None);
        assert_eq!(neg.measured_tps(240), None);
        assert_eq!(neg.last_tick_age_ms(), None);
        assert_eq!(neg.tps_snapshot().current_measured_tps(), None);
        // Genuine 0.0 is a measured instant tick: implied caps
        // at target (headroom), measured still needs 2 stamps.
        let mut zero = TickProfiler::new();
        zero.record_ms(Phase::Total, 0.0);
        assert_eq!(zero.mspt_opt(), Some(0.0));
        assert_eq!(zero.implied_tps(), Some(20.0));
        assert_eq!(zero.tps_snapshot().current_mspt(), Some(0.0));
        // Fresh measured window: current == raw.
        let mut p = TickProfiler::new();
        for _ in 0..3 {
            p.record_ms(Phase::Total, 10.0);
            std::thread::sleep(Duration::from_millis(5));
        }
        let fresh = p.tps_snapshot();
        assert!(!fresh.stale);
        assert_eq!(fresh.current_measured_tps(), fresh.measured_tps);
        assert_eq!(fresh.current_mspt(), Some(10.0));
        assert_eq!(fresh.current_implied_tps(), Some(20.0));
        // Freeze: backdate every stamp 10s. Raw fields keep
        // the history (labelled stale), current_* go None so
        // a live consumer cannot quote them as now.
        for stamp in p.total_stamps.iter_mut().flatten() {
            *stamp -= Duration::from_secs(10);
        }
        assert!(p.is_stale());
        let frozen = p.tps_snapshot();
        assert!(frozen.stale);
        assert!(frozen.measured_tps.is_some());
        assert_eq!(frozen.current_measured_tps(), None);
        assert_eq!(frozen.current_implied_tps(), None);
        assert_eq!(frozen.current_mspt(), None);
        assert!(frozen.last_tick_age_ms.unwrap() > 9_000.0);
        assert!(p.report().contains("STALE"), "{}", p.report());
    }

    #[test]
    fn bh_wave6_report_exact_target_budget_and_corpse_visibility() {
        // Non-integer target/budget print exact, not rounded
        // to a different server's numbers.
        let mut p = TickProfiler::with_target_tps(30.0);
        p.record_ms(Phase::Total, 40.0); // over the 33.3ms budget
        let r = p.report();
        assert!(r.contains("implied TPS 25.0/30"), "{r}");
        assert!(r.contains("1 of last 1 ticks over 33.3ms"), "{r}");
        let mut q = TickProfiler::with_target_tps(19.5);
        q.record_ms(Phase::Total, 10.0);
        assert!(q.report().contains("implied TPS 19.5/19.5"),
            "{}", q.report());
        // Corpse semantics: seen dead non-always stays shown
        // in range (death animation), hides out of range,
        // unseen corpse never shows.
        let corpse = [VisMob {
            id: 1, pos: [10.0, 64.0, 0.0], dead: true, always: false,
        }];
        let seen: HashSet<i64> = [1].into_iter().collect();
        let d = visibility_diff(&corpse, &seen, [0.0, 64.0, 0.0], 64.0);
        assert!(d.show.is_empty() && d.hide.is_empty(), "{d:?}");
        let d = visibility_diff(&corpse, &seen, [500.0, 64.0, 0.0], 64.0);
        assert_eq!(d.hide, vec![1]);
        let d = visibility_diff(&corpse, &HashSet::new(),
                                [0.0, 64.0, 0.0], 64.0);
        assert!(d.show.is_empty() && d.hide.is_empty(), "{d:?}");
    }

    #[test]
    fn bh_perf_counters_saturate_never_wrap_to_clean() {
        // Lifetime over-budget count at the ceiling (pub field):
        // one more over-budget tick pins it, never wraps it
        // toward zero or panics (debug overflow checks).
        let mut ring = RingStats::default();
        ring.over_budget = u64::MAX;
        ring.pushes = u64::MAX;
        ring.push(100.0, 50.0);
        assert_eq!(ring.over_budget, u64::MAX);
        assert_eq!(ring.total_pushes(), u64::MAX);
        // Audit atomic add saturates (local counter: the
        // process-global audit state belongs to
        // bh_perf2_chunk_audit_hooks, tests run in parallel).
        let counter = AtomicU64::new(u64::MAX - 1);
        audit_add(&counter, 1);
        audit_add(&counter, 3_600_000_000);
        assert_eq!(counter.load(Ordering::Relaxed), u64::MAX);
        // Snapshot sums saturate: a wrapped violations() == 0
        // is the one value verdict() reads as clean, so a
        // ceiling snapshot must stay "violations", never flip
        // to a proven off-tick.
        let a = ChunkAuditSnapshot {
            hooks_seen: true,
            generate_on_tick: u64::MAX,
            encode_on_tick: 1,
            blocking_waits_on_tick: 1,
            generate_off_tick: 1,
            generate_unknown_thread: u64::MAX,
            encode_unknown_thread: 1,
            blocking_waits_unknown_thread: 1,
            ..Default::default()
        };
        assert_eq!(a.violations(), u64::MAX);
        assert_eq!(a.unknown_thread_work(), u64::MAX);
        assert_eq!(a.verdict(), "violations");
        assert!(!a.gen_proven_off_tick());
    }

    #[test]
    fn bh_perf_stale_profiler_budget_not_idle_max() {
        // Fresh healthy window: maximum-work budget.
        let mut p = TickProfiler::new();
        for _ in 0..30 { p.record_ms(Phase::Total, 5.0); }
        assert!(!p.is_stale());
        assert_eq!(TickBudget::from_profiler(&p, 0).chunk_sends, 12);
        // Freeze: backdate every stamp 10s. The recent window
        // still reads a healthy 5ms, but it is history, not
        // current load — the first flush back must get the
        // saturated floor (2 sends, no optional work), not
        // the idle maximum piled onto an unknown tick.
        for stamp in p.total_stamps.iter_mut().flatten() {
            *stamp -= Duration::from_secs(10);
        }
        assert!(p.is_stale());
        assert_eq!(p.recent_mspt(), 5.0); // the trap: looks idle
        let b = TickBudget::from_profiler(&p, 0);
        assert_eq!(b.chunk_sends, 2);
        assert_eq!(b.optional_ms, 0.0);
        assert!(b.chunk_prefetch > 0); // cache still warms
        // One fresh tick re-measures current load and the
        // budget recovers immediately, not after the window.
        p.record_ms(Phase::Total, 5.0);
        assert!(!p.is_stale());
        assert_eq!(TickBudget::from_profiler(&p, 0).chunk_sends, 12);
    }

    #[test]
    fn bh_perf_acc_visibility_seen_index_matches_hashset() {
        // Reference: the pre-index semantics, computed with a
        // plain HashSet lookup per mob. Both the flat-index
        // path and every fallback must match it exactly,
        // including i64::MIN/MAX ids (no sentinel collisions),
        // duplicate mob ids, corpses, always-visible mobs,
        // non-finite positions, and invalid view distance.
        fn reference(
            mobs: &[VisMob], seen: &HashSet<i64>,
            player_pos: [f64; 3], vis_distance: f64,
        ) -> VisibilityDiff {
            let vis_invalid = vis_distance.is_nan() || vis_distance < 0.0;
            let vis = if vis_invalid { 0.0 } else { vis_distance };
            let player_ok = player_pos.iter().all(|v| v.is_finite());
            let (show2, hide2) = (vis * vis, (vis + 8.0) * (vis + 8.0));
            let mut diff = VisibilityDiff::default();
            for m in mobs {
                let is_seen = seen.contains(&m.id);
                if !m.pos.iter().all(|v| v.is_finite()) {
                    if is_seen { diff.hide.push(m.id); }
                    continue;
                }
                if m.dead && !is_seen { continue; }
                if m.always {
                    if m.dead {
                        if is_seen { diff.hide.push(m.id); }
                    } else if !is_seen {
                        diff.show.push(m.id);
                    }
                    continue;
                }
                if vis_invalid || !player_ok {
                    if is_seen { diff.hide.push(m.id); }
                    continue;
                }
                let d2 = dist2(m.pos, player_pos);
                if !is_seen && d2 <= show2 {
                    diff.show.push(m.id);
                } else if is_seen && d2 > hide2 {
                    diff.hide.push(m.id);
                }
            }
            diff
        }
        let mob = |id: i64, x: f64, dead: bool, always: bool| VisMob {
            id, pos: [x, 64.0, 0.0], dead, always,
        };
        // Index path: >=16 mobs, seen <= mobs (BH-perf9).
        let mut mobs: Vec<VisMob> = (0..60i64)
            .map(|i| mob(i * 7 - 100, (i % 5) as f64 * 40.0,
                         i % 11 == 0, i % 13 == 0))
            .collect();
        mobs.push(mob(i64::MIN, 10.0, false, false)); // seen, near
        mobs.push(mob(i64::MAX, 500.0, false, false)); // seen, far
        mobs.push(mob(i64::MIN, 500.0, false, false)); // duplicate id
        mobs.push(mob(-1, f64::NAN, false, false)); // seen, glitched
        mobs.push(mob(999_999, 10.0, false, false)); // unseen, near
        let seen: HashSet<i64> = (0..60i64)
            .filter(|i| i % 3 == 0)
            .map(|i| i * 7 - 100)
            .chain([i64::MIN, i64::MAX, -1])
            .collect();
        for vis in [64.0, 0.0, f64::INFINITY, f64::NAN, -5.0] {
            assert_eq!(
                visibility_diff(&mobs, &seen, [0.0, 64.0, 0.0], vis),
                reference(&mobs, &seen, [0.0, 64.0, 0.0], vis),
                "index path, vis={vis}");
        }
        // Fallbacks: few mobs, empty seen, seen >> mobs.
        assert_eq!(
            visibility_diff(&mobs[..8], &seen, [0.0, 64.0, 0.0], 64.0),
            reference(&mobs[..8], &seen, [0.0, 64.0, 0.0], 64.0));
        let empty = HashSet::new();
        assert_eq!(
            visibility_diff(&mobs, &empty, [0.0, 64.0, 0.0], 64.0),
            reference(&mobs, &empty, [0.0, 64.0, 0.0], 64.0));
        let huge_seen: HashSet<i64> = (0..5_000i64).collect();
        assert_eq!(
            visibility_diff(&mobs[..20], &huge_seen,
                            [0.0, 64.0, 0.0], 64.0),
            reference(&mobs[..20], &huge_seen,
                      [0.0, 64.0, 0.0], 64.0));
    }

    #[test]
    fn bh_perf_acc_running_sum_avg_and_plan_early_exit() {
        // Running-sum avg must match the re-summed window
        // exactly enough after many ring wraps, including
        // capped huge samples alternating with tiny ones
        // (the drift case for an f32 running sum), and
        // rejected samples must not move it.
        let mut r = RingStats::default();
        assert_eq!(r.avg_ms(), 0.0);
        let mut window: Vec<f32> = Vec::new();
        for i in 0..20_000usize {
            let v = match i % 4 {
                0 => 3_600_000.0,
                1 => 0.001,
                2 => (i % 97) as f32 * 0.37,
                _ => 49.9,
            };
            r.push(v, 50.0);
            window.push(v);
            if window.len() > RING { window.remove(0); }
        }
        let expect = (window.iter().map(|&v| v as f64).sum::<f64>()
            / window.len() as f64) as f32;
        assert!((r.avg_ms() - expect).abs() <= expect.abs() * 1e-6,
            "avg {} vs window {expect}", r.avg_ms());
        let before = r.avg_ms();
        r.push(f32::NAN, 50.0);
        r.push(-5.0, 50.0);
        r.push(f32::INFINITY, 50.0);
        assert_eq!(r.avg_ms(), before);
        // Small exact values stay exact (report/mspt pinning).
        let mut p = TickProfiler::new();
        for _ in 0..300 { p.record_ms(Phase::Total, 10.0); }
        assert_eq!(p.mspt(), 10.0);

        // plan_chunk_flush early exit + preallocation must be
        // byte-identical to the full-scan reference for every
        // budget/estimate shape, including zero caps (pause),
        // floor-only admission, inf optional-ms, and the
        // sanitized non-finite estimate.
        fn reference(
            cached: &[bool], budget: &TickBudget, est: f32,
        ) -> ChunkFlushPlan {
            let optional_ms = if budget.optional_ms.is_nan()
                || budget.optional_ms < 0.0 { 0.0 }
                else { budget.optional_ms };
            let est = if est.is_finite() { est.max(0.0) }
                else { f32::MAX };
            let mut plan = ChunkFlushPlan::default();
            let mut spent = 0.0f32;
            for (i, &hit) in cached.iter().enumerate() {
                if hit {
                    if plan.send.len() < budget.chunk_sends
                        && (plan.send.len() < budget.chunk_sends.min(2)
                            || spent + est <= optional_ms)
                    {
                        plan.send.push(i);
                        spent += est;
                    } else {
                        plan.deferred += 1;
                    }
                } else if plan.prefetch.len() < budget.chunk_prefetch {
                    plan.prefetch.push(i);
                } else {
                    plan.deferred += 1;
                }
            }
            plan
        }
        let patterns: Vec<Vec<bool>> = vec![
            vec![true; 64], vec![false; 64],
            (0..64).map(|i| i % 3 != 0).collect(),
            (0..64).map(|i| i % 5 == 0).collect(),
            vec![], vec![true], vec![false],
        ];
        for (sends, prefetch, optional) in [
            (12, 32, 12.0), (2, 8, 0.0), (0, 0, 0.0),
            (0, 8, 12.0), (12, 0, 12.0), (1, 1, 0.0),
            (12, 32, f32::INFINITY), (12, 32, f32::NAN),
            (64, 64, 1.0), (3, 2, -1.0),
        ] {
            let budget = TickBudget {
                optional_ms: optional, chunk_sends: sends,
                chunk_prefetch: prefetch,
                visibility_scan: true, item_sync: true,
            };
            for est in [0.0, 0.5, 99.0, f32::NAN, -1.0, f32::MAX] {
                for cached in &patterns {
                    assert_eq!(
                        plan_chunk_flush(cached, &budget, est),
                        reference(cached, &budget, est),
                        "sends={sends} prefetch={prefetch}                          optional={optional} est={est}");
                }
            }
        }
    }

    #[test]
    fn bh_perf_acc_eviction_select_matches_full_sort() {
        // Select-prefix eviction must return the exact same
        // keys in the exact same order as the old full stable
        // sort, including (dist2, last_used) ties, the keep
        // radius, fewer candidates than the excess, and
        // extreme distances.
        fn reference(
            entries: &[(i32, u64, i64)], target: usize, keep: i64,
        ) -> Vec<i32> {
            if entries.len() <= target { return Vec::new(); }
            let mut order: Vec<usize> = (0..entries.len())
                .filter(|&i| entries[i].2 > keep).collect();
            order.sort_by(|&a, &b| entries[b].2.cmp(&entries[a].2)
                .then(entries[a].1.cmp(&entries[b].1)));
            order.into_iter().take(entries.len() - target)
                .map(|i| entries[i].0).collect()
        }
        let shapes: Vec<Vec<(i32, u64, i64)>> = vec![
            // Live shape: constant dist2, tick ties.
            (0..1025).map(|i| (i, (i % 50) as u64, 1)).collect(),
            // Varied dist2 with heavy ties both keys.
            (0..777).map(|i| (i, (i % 7) as u64, ((i * 37) % 11) as i64))
                .collect(),
            // Extremes + negatives.
            vec![(0, 5, i64::MIN), (1, 5, i64::MAX), (2, 1, -9),
                 (3, 9, i64::MAX), (4, 5, 0), (5, 5, i64::MIN)],
            vec![], vec![(1, 1, 1)],
        ];
        for entries in &shapes {
            for target in [0, 1, entries.len() / 4, entries.len() / 2,
                           entries.len().saturating_sub(1),
                           entries.len(), entries.len() + 5] {
                for keep in [i64::MIN, -10, 0, 1, 25, i64::MAX] {
                    assert_eq!(
                        plan_eviction(entries, target, keep),
                        reference(entries, target, keep),
                        "n={} target={target} keep={keep}",
                        entries.len());
                }
            }
        }
    }

    #[test]
    fn bh_perf4_observe_growth_raises_stall_ack_bar() {
        // Flight growth first seen by `observe` (not
        // `note_sent`) raises the peak ACK-progress bar:
        // ACKing only the 5_000 bytes present when the watch
        // began must not clear it while 35_000 of the grown
        // flight is still stalled, or the next observe
        // restarts the clock and the floor is delayed a full
        // stall interval.
        let mut w = TransportWindow::lan_default();
        assert!(!w.observe(0.0, 5_000));
        assert!(!w.observe(0.5, 40_000)); // growth via observe
        w.on_ack(5_000);
        assert_eq!(w.stall_age_secs(1.0), Some(1.0),
            "initial-flight ACK cleared a grown stalled flight");
        assert!(w.observe(2.0, 35_000),
            "stall did not fire on the original clock");
        assert_eq!(w.window_bytes(), 4 * 1400);
        // The quarter-drain restart still judges against the
        // raised peak: draining to a quarter of 40_000 ends
        // that flight's watch instead of firing over it.
        let mut v = TransportWindow::lan_default();
        assert!(!v.observe(0.0, 5_000));
        assert!(!v.observe(0.5, 40_000));
        assert!(!v.observe(2.5, 10_000));
        assert!(!v.observe(4.4, 10_000));
        assert!(v.observe(4.5, 10_000));
    }

    #[test]
    fn bh_perf5_percentile_cache_exact_and_invalidates() {
        // The one-entry cache must be invisible except in
        // speed: exact sorted-reference values on hits,
        // misses, and alternating-q thrash; a stale hit after
        // an accepted push is the failure this pins.
        fn reference(window: &[f32], q: f32) -> f32 {
            let mut vals = window.to_vec();
            vals.sort_by(|a, b| a.partial_cmp(b).unwrap());
            vals[percentile_rank(vals.len(), q) - 1]
        }
        let mut ring = RingStats::default();
        let mut window: Vec<f32> = Vec::new();
        let mut seed = 0x9E37_79B9u32;
        for _ in 0..RING {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let v = (seed % 6000) as f32 / 100.0;
            ring.push(v, 50.0);
            window.push(v);
        }
        // First call misses and publishes; repeats hit.
        let p95 = reference(&window, 0.95);
        assert_eq!(ring.percentile_ms(0.95), p95);
        assert_eq!(
            ring.pct_cache_key.load(Ordering::Relaxed),
            ring.total_pushes());
        let state = ring.pct_cache_state.load(Ordering::Relaxed);
        assert_eq!(state >> 32,
            (percentile_rank(RING, 0.95) as u64) | ((RING as u64) << 8));
        assert_eq!(f32::from_bits(state as u32), p95);
        for _ in 0..50 {
            assert_eq!(ring.percentile_ms(0.95), p95);
        }
        // Alternating q thrashes the single entry but stays
        // exact; rank-normalized q shares an entry.
        for _ in 0..20 {
            assert_eq!(ring.percentile_ms(0.5),
                reference(&window, 0.5));
            assert_eq!(ring.percentile_ms(0.95), p95);
        }
        assert_eq!(ring.percentile_ms(2.0), reference(&window, 1.0));
        assert_eq!(ring.percentile_ms(f32::NAN),
            reference(&window, 0.5));
        // Recent-window reads use their own (n, rank) entry
        // and do not corrupt the full-window answer.
        let tail = &window[RING - 20..];
        assert_eq!(ring.recent_percentile_ms(20, 0.95),
            reference(tail, 0.95));
        assert_eq!(ring.percentile_ms(0.95), p95);
        // Rejected samples change neither window nor key:
        // the cached value stays correct and stays cached.
        let key = ring.pct_cache_key.load(Ordering::Relaxed);
        for bad in [f32::NAN, -1.0, f32::INFINITY] {
            ring.push(bad, 50.0);
        }
        assert_eq!(ring.percentile_ms(0.95), p95);
        assert_eq!(ring.pct_cache_key.load(Ordering::Relaxed), key);
        // Accepted pushes move the key and the answer: flood
        // the ring with spikes, p95 must follow the window,
        // never the pre-flood cache entry.
        for _ in 0..RING {
            ring.push(500.0, 50.0);
            window.remove(0);
            window.push(500.0);
        }
        assert_eq!(ring.percentile_ms(0.95), 500.0);
        assert_eq!(ring.percentile_ms(0.95),
            reference(&window, 0.95));
        // Clone carries a valid entry; pushing the clone
        // does not move the original's answer.
        let mut cloned = ring.clone();
        assert_eq!(cloned.percentile_ms(0.95), 500.0);
        for _ in 0..RING { cloned.push(1.0, 50.0); }
        assert_eq!(cloned.percentile_ms(0.95), 1.0);
        assert_eq!(ring.percentile_ms(0.95), 500.0);
        // Concurrent readers (RingStats stays Sync): mixed q
        // across threads, every answer exact.
        std::thread::scope(|s| {
            for q in [0.25f32, 0.5, 0.95, 0.99] {
                let ring = &ring;
                let window = &window;
                s.spawn(move || {
                    for _ in 0..200 {
                        assert_eq!(ring.percentile_ms(q),
                            reference(window, q));
                    }
                });
            }
        });
        // Saturated push counter: the key can no longer move,
        // so the cache must bypass instead of going stale.
        let mut small = RingStats::default();
        for v in [1.0, 2.0, 3.0] { small.push(v, 50.0); }
        small.pushes = u64::MAX;
        assert_eq!(small.percentile_ms(0.95), 3.0);
        assert_ne!(
            small.pct_cache_key.load(Ordering::Relaxed), u64::MAX);
        small.push(100.0, 50.0); // pushes stays u64::MAX
        assert_eq!(small.percentile_ms(0.95), 100.0);
    }

    #[test]
    fn bh_perf6_phase_clock_huge_rewind_saturates_not_panics() {
        // `Instant - Duration::MAX` panicked ("overflow when
        // subtracting duration from instant"): a bogus huge
        // credit crashed instead of recording one capped lap.
        let mut clock = PhaseClock::start();
        clock.rewind(Duration::MAX);
        clock.rewind(Duration::MAX); // saturates, never wraps
        assert!(clock.elapsed_ms() > 3_600_000.0);
        // The lap consumes the credit exactly once and the
        // absurd sample caps in RingStats like any other.
        let mut p = TickProfiler::new();
        p.record_lap(Phase::Players, &mut clock);
        assert_eq!(p.stats(Phase::Players).avg_ms(), 3_600_000.0);
        assert!(clock.elapsed_ms() < 1_000.0,
            "credit leaked into the next lap");
        // `reset` drops un-lapped credit too.
        clock.rewind(Duration::from_secs(60));
        clock.reset();
        assert!(clock.elapsed_ms() < 1_000.0);
        // Ordinary rewind is unchanged.
        clock.rewind(Duration::from_millis(30));
        assert!(clock.elapsed_ms() >= 29.0);
    }

    #[test]
    fn bh_perf7_recent_window_segments_match_reference() {
        // The two-slice recent window must hold exactly the
        // newest-first reference's sample set at every ring
        // phase: empty, partial (head == len), exactly full,
        // and wrapped with the window straddling the buffer
        // end. Percentile is exact (selection ignores order);
        // the average may move by an f32 ulp with the new
        // oldest-first sum order, never more.
        let empty = RingStats::default();
        assert_eq!(empty.recent_avg_ms(20), 0.0);
        assert_eq!(empty.recent_percentile_ms(20, 0.95), 0.0);
        let mut ring = RingStats::default();
        let mut window: Vec<f32> = Vec::new();
        let mut seed = 0x2545_F491u32;
        for push in 0..(RING * 3 + 37) {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let v = (seed % 6000) as f32 / 100.0;
            ring.push(v, 50.0);
            window.push(v);
            if window.len() > RING { window.remove(0); }
            // Check densely around the fill/wrap boundaries,
            // sparsely elsewhere (each check is O(RING)).
            let near_boundary = push < 3
                || (RING - 25..=RING + 25).contains(&push)
                || push % 61 == 0;
            if !near_boundary { continue; }
            for n in [0, 1, 2, 19, 20, 21, RING - 1, RING,
                      RING + 1, 1000] {
                let take = n.min(window.len());
                let tail = &window[window.len() - take..];
                let expect_avg = if take == 0 {
                    0.0
                } else {
                    tail.iter().map(|&x| x as f64).sum::<f64>()
                        / take as f64
                };
                let got = ring.recent_avg_ms(n) as f64;
                assert!((got - expect_avg).abs()
                        <= expect_avg.abs() * 1e-6 + 1e-9,
                    "push={push} n={n} avg {got} vs {expect_avg}");
                if take == 0 { continue; }
                let mut sorted = tail.to_vec();
                sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
                for q in [0.0, 0.5, 0.95, 1.0, f32::NAN] {
                    assert_eq!(
                        ring.recent_percentile_ms(n, q),
                        sorted[percentile_rank(take, q) - 1],
                        "push={push} n={n} q={q}");
                }
            }
        }
    }

    #[test]
    fn bh_perf8_tiny_target_tps_clamped_not_infinite() {
        // A tiny positive target rate is broken input (config
        // 1..=100, /tick rate 1..=1000), not a slow server:
        // unclamped, 1e-40 overflowed period/budget to inf,
        // implied TPS read 0, staleness could never fire, and
        // the budget granted idle-max optional work (inf ms)
        // at any load. It must clamp to 1 TPS everywhere.
        let mut p = TickProfiler::new();
        p.set_target_tps(1e-40);
        assert_eq!(p.target_tps(), 1.0);
        assert_eq!(p.period_ms(), 1000.0);
        assert_eq!(p.tick_budget_ms, 1000.0);
        for _ in 0..30 { p.record_ms(Phase::Total, 5.0); }
        assert_eq!(p.implied_tps(), Some(1.0));
        let b = TickBudget::from_profiler(&p, 0);
        assert!(b.optional_ms.is_finite(), "{b:?}");
        // Saturated load at a tiny target stays saturated.
        let sat = TickBudget::from_mspt_at(10_000.0, 10_000.0, 0, 1e-40);
        assert_eq!(sat.chunk_sends, 2);
        assert_eq!(sat.optional_ms, 0.0);
        // Pub-field assignment is sanitized on read the same
        // way, and ordinary rates are untouched.
        p.target_tps = 1e-40;
        assert_eq!(p.target_tps(), 1.0);
        assert_eq!(p.period_ms(), 1000.0);
        p.set_target_tps(10.0);
        assert_eq!(p.target_tps(), 10.0);
        assert_eq!(p.tick_budget_ms, 100.0);
    }

    #[test]
    fn bh_perf9_seen_index_sentinel_and_threshold_shapes() {
        // BH-perf9: the index dropped its occupancy bitmap for
        // an `i64::MIN` empty-slot sentinel plus a `has_min`
        // flag, and the build threshold tightened from
        // seen <= 4x mobs to seen <= mobs (at 4x the O(seen)
        // build cost more than the O(mobs) lookup saving).
        // The sentinel id itself is the failure mode: a seen
        // `i64::MIN` mob must read seen, an unseen one must
        // not, and neither may alias an empty slot.
        let mob = |id: i64, x: f64| VisMob {
            id, pos: [x, 64.0, 0.0], dead: false, always: false,
        };
        // Direct index membership against the source set,
        // extremes included, present and absent.
        for seen in [
            HashSet::from([i64::MIN]),
            HashSet::from([i64::MAX, -1, 0, 1]),
            (0..200i64).map(|i| i * 3 - 300)
                .chain([i64::MIN, i64::MAX]).collect(),
        ] {
            let idx = SeenIndex::build(&seen);
            for id in (0..400i64).map(|i| i * 3 - 450)
                .chain([i64::MIN, i64::MAX, -1, 0, 1])
            {
                assert_eq!(idx.contains(id), seen.contains(&id),
                    "id={id} seen_len={}", seen.len());
            }
        }
        // Index path (>=16 mobs, seen <= mobs) with only the
        // sentinel id seen: near MIN mob stays, far MIN mob
        // hides, unseen near mobs show.
        let mut mobs: Vec<VisMob> = (0..20i64)
            .map(|i| mob(i, 10.0)).collect();
        mobs.push(mob(i64::MIN, 10.0));
        mobs.push(mob(i64::MIN, 500.0));
        let seen_min = HashSet::from([i64::MIN]);
        let diff = visibility_diff(
            &mobs, &seen_min, [0.0, 64.0, 0.0], 64.0);
        assert_eq!(diff.hide, vec![i64::MIN]);
        assert_eq!(diff.show, (0..20i64).collect::<Vec<_>>());
        // Same shape with MIN unseen: both MIN mobs are
        // ordinary unseen ids (near shows, far does not).
        let seen_other = HashSet::from([7i64]);
        let diff = visibility_diff(
            &mobs, &seen_other, [0.0, 64.0, 0.0], 64.0);
        assert!(diff.hide.is_empty(), "{diff:?}");
        assert!(diff.show.contains(&i64::MIN), "{diff:?}");
        assert_eq!(diff.show.len(), 20, "{diff:?}");
        // Threshold shapes (seen just over / far over the mob
        // count now take the HashSet path): output must stay
        // identical to the plain-lookup expectation either
        // way, sentinel id included.
        for seen_len in [22usize, 44, 88, 500] {
            let seen: HashSet<i64> = (0..seen_len as i64)
                .chain([i64::MIN]).collect();
            let diff = visibility_diff(
                &mobs, &seen, [0.0, 64.0, 0.0], 64.0);
            // All 20 ordinary mobs seen and near: no show.
            // Near MIN seen: stays. Far MIN seen: hides.
            assert!(diff.show.is_empty(),
                "seen_len={seen_len} {diff:?}");
            assert_eq!(diff.hide, vec![i64::MIN],
                "seen_len={seen_len}");
        }
    }

    #[test]
    fn bh_perf10_chunk_plan_lazy_reserve_no_empty_alloc() {
        // BH-perf10: output vecs reserve at their first
        // admitted entry, not up front. One-sided queues
        // (all hits in steady state, all misses on a cold
        // join) must not allocate the vec that stays empty —
        // capacity 0 is the deterministic proof no allocation
        // happened — while contents stay exactly what the
        // up-front form produced (the full reference sweep
        // is bh_perf_acc_running_sum_avg_and_plan_early_exit).
        let budget = TickBudget {
            optional_ms: 12.0, chunk_sends: 12,
            chunk_prefetch: 32,
            visibility_scan: true, item_sync: true,
        };
        // All hits: sends fill to the cap, prefetch is
        // never allocated.
        let plan = plan_chunk_flush(&[true; 64], &budget, 0.5);
        assert_eq!(plan.send, (0..12).collect::<Vec<_>>());
        assert!(plan.prefetch.is_empty());
        assert_eq!(plan.prefetch.capacity(), 0,
            "empty prefetch vec allocated on all-hit queue");
        assert_eq!(plan.deferred, 52);
        // All misses: prefetch fills to the cap, send is
        // never allocated.
        let plan = plan_chunk_flush(&[false; 64], &budget, 0.5);
        assert!(plan.send.is_empty());
        assert_eq!(plan.send.capacity(), 0,
            "empty send vec allocated on all-miss queue");
        assert_eq!(plan.prefetch, (0..32).collect::<Vec<_>>());
        assert_eq!(plan.deferred, 32);
        // Mixed: both vecs used, both sized once for their
        // cap (no growth reallocations past the reserve).
        let mixed: Vec<bool> =
            (0..64).map(|i| i % 3 != 0).collect();
        let plan = plan_chunk_flush(&mixed, &budget, 0.5);
        assert_eq!(plan.send.len(), 12);
        assert!(plan.send.capacity() >= 12);
        assert!(!plan.prefetch.is_empty());
        assert!(plan.prefetch.capacity() >= plan.prefetch.len());
        assert_eq!(plan.send.len() + plan.prefetch.len()
            + plan.deferred, 64);
        // Paused sends (chunk_sends = 0) over an all-hit
        // queue: nothing admitted, nothing allocated.
        let paused = TickBudget { chunk_sends: 0, ..budget };
        let plan = plan_chunk_flush(&[true; 64], &paused, 0.5);
        assert!(plan.send.is_empty() && plan.prefetch.is_empty());
        assert_eq!(plan.send.capacity(), 0);
        assert_eq!(plan.prefetch.capacity(), 0);
        assert_eq!(plan.deferred, 64);
        // First (only) hit at the queue tail still sends,
        // and the misses before it still prefetch.
        let mut tail = vec![false; 40];
        tail.push(true);
        let plan = plan_chunk_flush(&tail, &budget, 0.5);
        assert_eq!(plan.send, vec![40]);
        assert_eq!(plan.prefetch, (0..32).collect::<Vec<_>>());
        assert_eq!(plan.deferred, 8);
        // Empty queue allocates nothing either.
        let plan = plan_chunk_flush(&[], &budget, 0.5);
        assert_eq!(plan.send.capacity(), 0);
        assert_eq!(plan.prefetch.capacity(), 0);
        assert_eq!(plan.deferred, 0);
    }

    #[test]
    fn bh_perf11_visibility_empty_seen_no_hash_lookup() {
        // BH-perf11: empty `seen` short-circuits the per-mob
        // HashSet lookup (SipHash even on an empty set).
        // Every mob is unseen, so: near alive shows, far
        // alive does not, dead never shows, alive `always`
        // shows at any distance, dead `always` and
        // non-finite positions produce nothing (nothing was
        // seen, so nothing can hide) — at both the small
        // shape and the >=16-mob shape that would otherwise
        // build a SeenIndex. Invalid distance / player
        // position still show no ordinary mob.
        let mob = |id: i64, x: f64, dead: bool, always: bool| {
            VisMob { id, pos: [x, 64.0, 0.0], dead, always }
        };
        let mut mobs = vec![
            mob(1, 10.0, false, false),       // near: show
            mob(2, 500.0, false, false),      // far: nothing
            mob(3, 10.0, true, false),        // corpse: nothing
            mob(4, 500.0, false, true),       // always: show
            mob(5, 10.0, true, true),         // dead always: -
            mob(i64::MIN, 10.0, false, false), // near: show
            VisMob { id: 6, pos: [f64::NAN, 64.0, 0.0],
                     dead: false, always: false },
        ];
        // Pad past the SeenIndex threshold with far mobs.
        mobs.extend((100..120i64)
            .map(|id| mob(id, 500.0, false, false)));
        let empty = HashSet::new();
        let diff = visibility_diff(
            &mobs, &empty, [0.0, 64.0, 0.0], 64.0);
        assert_eq!(diff.show, vec![1, 4, i64::MIN], "{diff:?}");
        assert!(diff.hide.is_empty(), "{diff:?}");
        // Invalid vis distance / player pos: ordinary mobs
        // show nothing, alive `always` still shows, and
        // still nothing hides (nothing was seen).
        for (ppos, vis) in [
            ([0.0, 64.0, 0.0], f64::NAN),
            ([0.0, 64.0, 0.0], -1.0),
            ([f64::NAN, 64.0, 0.0], 64.0),
        ] {
            let diff = visibility_diff(&mobs, &empty, ppos, vis);
            assert_eq!(diff.show, vec![4], "vis={vis} {diff:?}");
            assert!(diff.hide.is_empty(), "vis={vis} {diff:?}");
        }
        // Non-empty `seen` is untouched by the shortcut:
        // a seen far mob hides, a seen near mob stays, an
        // unseen near mob shows (HashSet path, small shape;
        // the index path is pinned by bh_perf9).
        let seen = HashSet::from([1i64, 2]);
        let diff = visibility_diff(
            &mobs[..3], &seen, [0.0, 64.0, 0.0], 64.0);
        assert!(diff.show.is_empty(), "{diff:?}");
        assert_eq!(diff.hide, vec![2], "{diff:?}");
    }

    #[test]
    fn bh_perf12_visibility_tiny_seen_and_band_skip_lookup() {
        // BH-perf12: `seen` of <=4 ids is answered by direct
        // comparison (no SeenIndex allocation, no SipHash),
        // and the lookup runs only when the outcome depends
        // on it — hysteresis-band mobs and in-range corpses
        // transition neither way. The failure modes are a
        // band/corpse mob wrongly showing or hiding once the
        // lookup is skipped, and the tiny-seen path
        // disagreeing with the index/HashSet paths it
        // replaces (sentinel id included). Live vis shape:
        // show <=96, hide >112.
        let mob = |id: i64, x: f64, dead: bool, always: bool| {
            VisMob { id, pos: [x, 64.0, 0.0], dead, always }
        };
        let mobs = vec![
            mob(1, 10.0, false, false),    // near
            mob(2, 104.0, false, false),   // hysteresis band
            mob(3, 500.0, false, false),   // far
            mob(4, 10.0, true, false),     // corpse in range
            mob(5, 500.0, true, false),    // corpse far
            mob(6, 500.0, false, true),    // always, far
            mob(7, 10.0, true, true),      // dead always
            mob(i64::MIN, 10.0, false, false),
            VisMob { id: 8, pos: [f64::NAN, 64.0, 0.0],
                     dead: false, always: false },
        ];
        let ppos = [0.0, 64.0, 0.0];
        // Tiny seen (band mob 2 + corpse 4 seen): both stay
        // silent; unseen near/always/MIN show; nothing hides.
        let seen = HashSet::from([2i64, 4]);
        let diff = visibility_diff(&mobs, &seen, ppos, 96.0);
        assert_eq!(diff.show, vec![1, 6, i64::MIN], "{diff:?}");
        assert!(diff.hide.is_empty(), "{diff:?}");
        // Tiny seen at the 4-id cap, holding the far mobs:
        // far live + far corpse hide, band mob unseen stays
        // silent, near corpse unseen never shows.
        let seen = HashSet::from([3i64, 5, i64::MIN, 8]);
        let diff = visibility_diff(&mobs, &seen, ppos, 96.0);
        assert_eq!(diff.show, vec![1, 6], "{diff:?}");
        assert_eq!(diff.hide, vec![3, 5, 8], "{diff:?}");
        // One id past the cap crosses to the HashSet path
        // (9 mobs < 16): identical semantics.
        let seen = HashSet::from([2i64, 3, 4, 5, 7]);
        let diff = visibility_diff(&mobs, &seen, ppos, 96.0);
        assert_eq!(diff.show, vec![1, 6, i64::MIN], "{diff:?}");
        assert_eq!(diff.hide, vec![3, 5, 7], "{diff:?}");
        // Invalid distance with tiny seen: ordinary seen
        // mobs (band and corpse included) hide, alive
        // `always` still shows, unseen shows nothing else.
        let seen = HashSet::from([2i64, 4]);
        let diff = visibility_diff(&mobs, &seen, ppos, f64::NAN);
        assert_eq!(diff.show, vec![6], "{diff:?}");
        assert_eq!(diff.hide, vec![2, 4], "{diff:?}");

        // Reference sweep: the pre-BH-perf12 semantics
        // (lookup first, then branch) over shapes crossing
        // every path boundary — seen 0/1/2/4/5/16/40, mob
        // counts under/at/over the 16-mob index threshold,
        // band/corpse/always/non-finite/duplicate mobs —
        // must match exactly at every vis distance.
        fn reference(
            mobs: &[VisMob], seen: &HashSet<i64>,
            player_pos: [f64; 3], vis_distance: f64,
        ) -> VisibilityDiff {
            let vis_invalid =
                vis_distance.is_nan() || vis_distance < 0.0;
            let vis = if vis_invalid { 0.0 } else { vis_distance };
            let player_ok =
                player_pos.iter().all(|v| v.is_finite());
            let (show2, hide2) =
                (vis * vis, (vis + 8.0) * (vis + 8.0));
            let mut diff = VisibilityDiff::default();
            for m in mobs {
                let is_seen = seen.contains(&m.id);
                if !m.pos.iter().all(|v| v.is_finite()) {
                    if is_seen { diff.hide.push(m.id); }
                    continue;
                }
                if m.dead && !is_seen { continue; }
                if m.always {
                    if m.dead {
                        if is_seen { diff.hide.push(m.id); }
                    } else if !is_seen {
                        diff.show.push(m.id);
                    }
                    continue;
                }
                if vis_invalid || !player_ok {
                    if is_seen { diff.hide.push(m.id); }
                    continue;
                }
                let d2 = dist2(m.pos, player_pos);
                if !is_seen && d2 <= show2 {
                    diff.show.push(m.id);
                } else if is_seen && d2 > hide2 {
                    diff.hide.push(m.id);
                }
            }
            diff
        }
        // 64 mobs cycling near/band/far/corpse/always, plus
        // sentinel + duplicate + non-finite ids.
        let mut many: Vec<VisMob> = (0..64i64).map(|i| {
            let x = [10.0, 100.0, 104.0, 112.0, 500.0]
                [(i % 5) as usize];
            mob(i, x, i % 7 == 0, i % 11 == 0)
        }).collect();
        many.push(mob(i64::MIN, 104.0, false, false));
        many.push(mob(i64::MIN, 500.0, true, false));
        many.push(VisMob { id: 3, pos: [f64::INFINITY, 64.0, 0.0],
                           dead: false, always: false });
        for mob_count in [0usize, 1, 9, 15, 16, 17, 67] {
            for seen_len in [0i64, 1, 2, 4, 5, 16, 40, 200] {
                // Exactly `seen_len` ids, sentinel included
                // whenever the set is non-empty.
                let seen: HashSet<i64> = (0..seen_len.saturating_sub(1))
                    .map(|i| i * 2 - 5)
                    .chain((seen_len > 0).then_some(i64::MIN))
                    .collect();
                assert_eq!(seen.len(), seen_len as usize);
                for vis in [96.0, 0.0, f64::INFINITY, f64::NAN, -5.0] {
                    for ppos in [[0.0, 64.0, 0.0],
                                 [f64::NAN, 64.0, 0.0]] {
                        assert_eq!(
                            visibility_diff(
                                &many[..mob_count], &seen, ppos, vis),
                            reference(
                                &many[..mob_count], &seen, ppos, vis),
                            "mobs={mob_count} seen={seen_len}                              vis={vis} ppos={ppos:?}");
                    }
                }
            }
        }
    }
    #[test]
    fn bh_perf13_visibility_dx_early_exit_nonfinite_exact() {
        // BH-perf13: the ordinary path no longer scans
        // `pos.is_finite()` first — far-x decides on `dx`
        // alone, and other non-finite positions surface as
        // NaN/inf `d2`. The failure modes are a glitched mob
        // showing under `vis = +inf` (`inf <= inf`), a seen
        // glitched mob staying rendered, and a finite
        // overflow-distance mob changing outcome. Every
        // expectation below is the pre-BH-perf13 semantics.
        let mob = |id: i64, pos: [f64; 3], dead: bool,
                   always: bool| VisMob { id, pos, dead, always };
        let mobs = vec![
            mob(1, [500.0, f64::NAN, 0.0], false, false),
            mob(2, [500.0, f64::NAN, 0.0], false, false),
            mob(3, [10.0, f64::NAN, 0.0], false, false),
            mob(4, [f64::NAN, 64.0, 0.0], false, false),
            mob(5, [f64::INFINITY, 64.0, 0.0], false, false),
            mob(6, [10.0, f64::INFINITY, 0.0], false, false),
            mob(7, [10.0, 64.0, f64::NEG_INFINITY],
                false, false),
            mob(8, [500.0, f64::NAN, 0.0], true, false),
            mob(9, [f64::INFINITY, 64.0, 0.0], false, true),
            mob(10, [f64::NAN, 64.0, 0.0], false, true),
        ];
        let seen = HashSet::from([1i64, 3, 5, 6, 8, 10]);
        let ppos = [0.0, 64.0, 0.0];
        // Seen glitched mobs hide, unseen glitched mobs
        // never show — at the live vis distance and at
        // +inf, where the inf-`d2` guard is the only thing
        // between a glitched mob and `inf <= inf` showing it.
        for vis in [96.0, f64::INFINITY] {
            let diff = visibility_diff(&mobs, &seen, ppos, vis);
            assert!(diff.show.is_empty(), "vis={vis} {diff:?}");
            assert_eq!(diff.hide, vec![1, 3, 5, 6, 8, 10],
                "vis={vis}");
        }
        // Invalid distance / player position: same hide set,
        // still no shows (always mobs included).
        for (p, vis) in [(ppos, f64::NAN),
                         ([f64::NAN, 64.0, 0.0], 96.0),
                         ([f64::INFINITY, 64.0, 0.0], 96.0)] {
            let diff = visibility_diff(&mobs, &seen, p, vis);
            assert!(diff.show.is_empty(), "vis={vis} {diff:?}");
            assert_eq!(diff.hide, vec![1, 3, 5, 6, 8, 10],
                "vis={vis}");
        }
        // Finite position, squared distance overflowed to
        // inf: old branch outcome kept — shows under +inf
        // vis, hides (seen) / stays silent (unseen) at 96.
        let huge = [mob(11, [1e308, 64.0, 0.0], false, false)];
        let diff = visibility_diff(
            &huge, &HashSet::new(), ppos, f64::INFINITY);
        assert_eq!(diff.show, vec![11], "{diff:?}");
        let diff = visibility_diff(
            &huge, &HashSet::new(), ppos, 96.0);
        assert!(diff.show.is_empty() && diff.hide.is_empty(),
            "{diff:?}");
        let seen_huge = HashSet::from([11i64]);
        let diff = visibility_diff(
            &huge, &seen_huge, ppos, f64::INFINITY);
        assert!(diff.show.is_empty() && diff.hide.is_empty(),
            "{diff:?}");
        let diff = visibility_diff(&huge, &seen_huge, ppos, 96.0);
        assert_eq!(diff.hide, vec![11], "{diff:?}");
        // Ordinary near/band/far/corpse outcomes unchanged
        // on the dx-first path.
        let ordinary = vec![
            mob(1, [10.0, 64.0, 0.0], false, false),
            mob(2, [104.0, 64.0, 0.0], false, false),
            mob(3, [500.0, 64.0, 0.0], false, false),
            mob(4, [10.0, 64.0, 0.0], true, false),
            mob(5, [0.0, 64.0, 500.0], false, false),
        ];
        let seen = HashSet::from([2i64, 3, 5]);
        let diff = visibility_diff(&ordinary, &seen, ppos, 96.0);
        assert_eq!(diff.show, vec![1], "{diff:?}");
        assert_eq!(diff.hide, vec![3, 5], "{diff:?}");
    }
    #[test]
    fn bh_perf14_report_snapshot_single_pass_exact() {
        // BH-perf14: the one-pass ring helpers must return
        // exactly what the separate public scans return —
        // empty, `-0.0`, over-budget edges, non-finite
        // budgets, and after the ring wraps.
        let mut st = RingStats::default();
        assert_eq!(st.window_max_and_over(50.0), (None, 0));
        assert_eq!(st.window_min_max_opt(), (None, None));
        for v in [-0.0, 10.0, 80.0, 50.0, 51.0] {
            st.push(v, 50.0);
        }
        for budget in [50.0, 0.0, -1.0, f32::NAN,
                       f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(
                st.window_max_and_over(budget),
                (st.window_max_ms_opt(),
                 st.over_budget_window(budget)),
                "budget {budget}");
        }
        assert_eq!(st.window_min_max_opt(),
                   (st.window_min_ms_opt(),
                    st.window_max_ms_opt()));
        assert_eq!(st.window_min_max_opt().0.unwrap().to_bits(),
                   (-0.0f32).to_bits());
        for i in 0..300 {
            st.push((i % 97) as f32, 50.0);
        }
        assert_eq!(st.window_max_and_over(50.0),
                   (st.window_max_ms_opt(),
                    st.over_budget_window(50.0)));
        assert_eq!(st.window_min_max_opt(),
                   (st.window_min_ms_opt(),
                    st.window_max_ms_opt()));
        // Snapshot: min/max/implied from the quoted figures,
        // and `stale` judged on the quoted age itself.
        let mut p = TickProfiler::new();
        for v in [10.0, 80.0, 20.0] {
            p.record_ms(Phase::Total, v);
        }
        let s = p.tps_snapshot();
        assert_eq!(s.mspt_min, Some(10.0));
        assert_eq!(s.mspt_max, Some(80.0));
        assert_eq!(s.mspt_samples, 3);
        assert_eq!(s.implied_tps, p.implied_tps());
        let age = s.last_tick_age_ms.unwrap();
        assert_eq!(s.stale, age > 100.0 && age > 250.0);
        assert!(!s.stale);
        for stamp in p.total_stamps.iter_mut().flatten() {
            *stamp -= Duration::from_secs(10);
        }
        let s = p.tps_snapshot();
        let age = s.last_tick_age_ms.unwrap();
        assert!(age > 9_000.0);
        assert_eq!(s.stale, age > 100.0 && age > 250.0);
        assert!(s.stale);
        // Report output byte-identical to the old form: the
        // whole deterministic prefix, empty and one-tick
        // (the audit tail is global state other tests own,
        // so only its heading is pinned here).
        let empty = TickProfiler::new().report();
        assert!(empty.starts_with(
            "MSPT avg n/a (last 0 ticks, recent20 n/a) \
             p95 n/a max n/a, implied TPS n/a/20 \
             (no ticks yet), 0 of last 0 ticks over 50ms \
             (lifetime: 0 ticks, max n/a, 0 over) \
             | measured TPS n/a (<2 ticks) \
             | unattributed n/a \
             | phases 0/13 recorded (rest in total only) \
             | chunk-gen audit"), "{empty}");
        let mut q = TickProfiler::new();
        q.record_ms(Phase::ChunkFlush, 8.0);
        q.record_ms(Phase::Entities, 1.0);
        q.record_ms(Phase::Containers, 0.5);
        q.record_ms(Phase::BlockEngines, 2.0);
        q.record_ms(Phase::Total, 40.0);
        let r = q.report();
        assert!(r.starts_with(
            "MSPT avg 40.00ms (last 1 ticks, recent20 \
             40.00ms) p95 40.00ms max 40.00ms, \
             implied TPS 20.0/20, 0 of last 1 ticks over \
             50ms (lifetime: 1 ticks, max 40.00ms, 0 over) \
             | measured TPS n/a (<2 ticks) \
             | chunk-flush 8.00/8.00ms \
             | block-engines 2.00/2.00ms \
             | entities 1.00/1.00ms \
             | containers 0.50/0.50ms \
             | unattributed 28.50ms \
             | phases 5/13 recorded (rest in total only) \
             | chunk-gen audit"), "{r}");
        // The audit line writes into a caller buffer.
        let mut buf = String::from("prefix|");
        write_chunk_audit_report(&mut buf);
        assert!(buf.starts_with("prefix|chunk-gen audit"),
                "{buf}");
    }

    #[test]
    fn bh_perf15_report_skips_p95_for_dropped_rows() {
        // BH-perf15: `report()` must not run the p95
        // ring copy + select for phase rows it drops
        // under the 0.01ms floor — a full 240-sample
        // window on a tiny every-tick phase (top-level
        // Players, nested Visibility, outside-total
        // MsgDrain) previously paid it on every report
        // after the window moved. The percentile cache
        // key is the deterministic proof: still empty
        // (0) after `report()` means no p95 was
        // computed for that phase, while the included
        // Entities row (and Total) did compute theirs.
        // Output is unchanged: dropped rows stay
        // dropped, the included row prints as before,
        // and asking a dropped phase directly afterwards
        // still returns its exact p95.
        let mut p = TickProfiler::new();
        for _ in 0..RING {
            p.record_ms(Phase::Total, 10.0);
            p.record_ms(Phase::Entities, 1.0);
            p.record_ms(Phase::Players, 0.005);
            p.record_ms(Phase::Visibility, 0.005);
            p.record_ms(Phase::MsgDrain, 0.005);
        }
        let r = p.report();
        assert!(r.contains("| entities 1.00/1.00ms"), "{r}");
        assert!(!r.contains("players"), "{r}");
        assert!(!r.contains("visibility"), "{r}");
        assert!(!r.contains("msg-drain"), "{r}");
        assert!(r.contains("phases 5/13 recorded"), "{r}");
        for phase in [Phase::Players, Phase::Visibility,
                      Phase::MsgDrain] {
            assert_eq!(
                p.stats(phase)
                    .pct_cache_key.load(Ordering::Relaxed),
                0,
                "report computed p95 for dropped {phase:?}");
        }
        assert_ne!(
            p.stats(Phase::Entities)
                .pct_cache_key.load(Ordering::Relaxed),
            0);
        assert_eq!(
            p.stats(Phase::Players).percentile_ms(0.95),
            0.005);
        assert_ne!(
            p.stats(Phase::Players)
                .pct_cache_key.load(Ordering::Relaxed),
            0);
    }

    #[test]
    fn bh_perf16_visibility_lazy_seen_index_exact() {
        // BH-perf16: the `SeenIndex` is built on first
        // lookup, not up front, so a call whose mobs all
        // sit in the hysteresis band / are in-range
        // corpses pays no index allocation or inserts.
        // The failure modes are the lazy build answering
        // wrong once a lookup finally happens (index path
        // and HashSet path alike), and band/corpse mobs
        // transitioning just because the index was never
        // built. Live vis shape: show <=96, hide >112.
        let mob = |id: i64, x: f64, dead: bool, always: bool| {
            VisMob { id, pos: [x, 64.0, 0.0], dead, always }
        };
        let ppos = [0.0, 64.0, 0.0];
        // Index-eligible shape (96 mobs, 49 seen incl.
        // the sentinel) with zero lookups needed: band
        // mobs and in-range corpses, half of them seen.
        let mut mobs: Vec<VisMob> = (0..64i64)
            .map(|i| mob(i, 104.0, false, false))
            .chain((64..96i64)
                .map(|i| mob(i, 10.0, true, false)))
            .collect();
        let seen: HashSet<i64> = (0..48i64)
            .map(|i| i * 2)
            .chain([i64::MIN])
            .collect();
        assert_eq!(seen.len(), 49);
        let diff = visibility_diff(&mobs, &seen, ppos, 96.0);
        assert!(diff.show.is_empty(), "{diff:?}");
        assert!(diff.hide.is_empty(), "{diff:?}");
        // First lookup happens only at the tail: the
        // lazily built index must still answer exactly —
        // unseen near shows, seen far and seen dead
        // `always` hide, sentinel corpse stays silent.
        mobs.push(mob(1000, 10.0, false, false));
        mobs.push(mob(0, 500.0, false, false));
        mobs.push(mob(2, 500.0, true, true));
        mobs.push(mob(i64::MIN, 10.0, true, false));
        let diff = visibility_diff(&mobs, &seen, ppos, 96.0);
        assert_eq!(diff.show, vec![1000], "{diff:?}");
        assert_eq!(diff.hide, vec![0, 2], "{diff:?}");
        // Lookup first, band after: same answers.
        let mut mobs2 = vec![mob(1000, 10.0, false, false)];
        mobs2.extend(mobs[..96].iter().copied());
        mobs2.push(mob(0, 500.0, false, false));
        let diff = visibility_diff(&mobs2, &seen, ppos, 96.0);
        assert_eq!(diff.show, vec![1000], "{diff:?}");
        assert_eq!(diff.hide, vec![0], "{diff:?}");
        // HashSet path (seen larger than the mob list):
        // the lazy decision must not build an index, and
        // answers stay exact after band mobs.
        let mut mobs3: Vec<VisMob> = (0..18i64)
            .map(|i| mob(i, 104.0, false, false))
            .collect();
        mobs3.push(mob(1000, 10.0, false, false));
        mobs3.push(mob(101, 500.0, false, false));
        let seen3: HashSet<i64> = (0..200i64).collect();
        let diff = visibility_diff(&mobs3, &seen3, ppos, 96.0);
        assert_eq!(diff.show, vec![1000], "{diff:?}");
        assert_eq!(diff.hide, vec![101], "{diff:?}");
    }

    #[test]
    fn bh_perf17_visibility_index_decision_uses_remaining() {
        // BH-perf17: eligibility is judged on the mobs
        // remaining at the first lookup. The failure mode
        // is either path answering wrong at the boundary:
        // a tail first lookup (HashSet path despite a
        // large mob list) and an early one (index path)
        // must both be exact, sentinel included.
        let mob = |id: i64, x: f64, dead: bool, always: bool| {
            VisMob { id, pos: [x, 64.0, 0.0], dead, always }
        };
        let ppos = [0.0, 64.0, 0.0];
        // 200 band mobs, then 4 tail lookups; seen=101 is
        // far past 2 * remaining(4), so no index is built.
        let mut mobs: Vec<VisMob> = (0..200i64)
            .map(|i| mob(i, 104.0, false, false))
            .collect();
        mobs.push(mob(1000, 10.0, false, false));
        mobs.push(mob(0, 500.0, false, false));
        mobs.push(mob(2, 500.0, true, true));
        mobs.push(mob(i64::MIN, 10.0, true, false));
        let seen: HashSet<i64> =
            (0..100i64).chain([i64::MIN]).collect();
        assert_eq!(seen.len(), 101);
        let diff = visibility_diff(&mobs, &seen, ppos, 96.0);
        assert_eq!(diff.show, vec![1000], "{diff:?}");
        assert_eq!(diff.hide, vec![0, 2], "{diff:?}");
        // First lookup with 20 remaining and seen=15
        // (<= 2 * 20): index path, exact answers.
        let mobs2: Vec<VisMob> = (0..20i64)
            .map(|i| mob(i, 10.0, false, false))
            .collect();
        let seen2: HashSet<i64> =
            (0..15i64).map(|i| i * 2).collect();
        let diff = visibility_diff(&mobs2, &seen2, ppos, 96.0);
        assert_eq!(
            diff.show,
            (0..20i64).filter(|i| i % 2 == 1)
                .collect::<Vec<_>>(),
            "{diff:?}");
        assert!(diff.hide.is_empty(), "{diff:?}");
        // Boundary both sides: 8 remaining, seen=16 builds
        // (16 <= 2 * 8), seen=17 does not; same answers.
        for seen_n in [16i64, 17] {
            let mobs3: Vec<VisMob> = (100..108i64)
                .map(|i| mob(i, 10.0, false, false))
                .collect();
            let seen3: HashSet<i64> = (0..seen_n).collect();
            let diff =
                visibility_diff(&mobs3, &seen3, ppos, 96.0);
            assert_eq!(
                diff.show,
                (100..108i64).collect::<Vec<_>>(),
                "seen_n={seen_n} {diff:?}");
            assert!(diff.hide.is_empty(), "{diff:?}");
        }
    }

    #[test]
    fn bh_perf18_eviction_exact_reserve_matches_reference() {
        // BH-perf18: candidates are counted first and the
        // order vec reserved exactly, instead of `collect()`
        // over a filter iterator growing it by doubling
        // (9-13 reallocations per eviction in the live
        // shape). The failure modes are the count/fill
        // passes disagreeing (a candidate dropped or
        // duplicated), the early `take == 0` return firing
        // when candidates exist, and tie order drifting.
        // Pin the output against a naive full-sort
        // reference across candidate densities, ties,
        // extreme distances, and boundary targets.
        fn reference(
            entries: &[(i64, u64, i64)],
            target: usize,
            keep_radius2: i64,
        ) -> Vec<i64> {
            if entries.len() <= target { return Vec::new(); }
            let mut cand: Vec<(std::cmp::Reverse<i64>, u64, usize)> =
                entries.iter().enumerate()
                    .filter(|(_, e)| e.2 > keep_radius2)
                    .map(|(i, e)| {
                        (std::cmp::Reverse(e.2), e.1, i)
                    })
                    .collect();
            cand.sort_unstable();
            let take = (entries.len() - target).min(cand.len());
            cand[..take].iter()
                .map(|&(_, _, i)| entries[i].0).collect()
        }
        // Deterministic pseudo-random shapes: live shape
        // (all candidates, dist2 = 1, keep = 0), mixed
        // distances with ties, keep radius filtering most
        // or all entries out, candidates fewer than the
        // excess, and targets at/above the entry count.
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for (n, dist_mod, keep) in [
            (1025usize, 1i64, 0i64),
            (4097, 1, 0),
            (500, 7, 3),
            (500, 100, 98),
            (500, 100, 100),
            (64, 3, -1),
            (2, 5, 0),
            (1, 5, 0),
        ] {
            let entries: Vec<(i64, u64, i64)> = (0..n as i64)
                .map(|i| {
                    let r = next();
                    (i, r % 977, (r % dist_mod as u64) as i64 + 1)
                })
                .collect();
            for target in [0, n / 4, n * 3 / 4, n - 1, n, n + 10] {
                assert_eq!(
                    plan_eviction(&entries, target, keep),
                    reference(&entries, target, keep),
                    "n={n} dist_mod={dist_mod} keep={keep} \
                     target={target}");
            }
        }
        // Extreme distances order by value, never by a
        // negated overflow: farthest (i64::MAX) first,
        // i64::MIN is within any keep radius >= it.
        let entries = [
            (10i64, 5u64, i64::MIN),
            (11, 5, i64::MAX),
            (12, 1, i64::MAX),
            (13, 9, 0),
        ];
        assert_eq!(plan_eviction(&entries, 1, i64::MIN),
                   vec![12, 11, 13]);
        // The i64::MIN entry is never a candidate: no keep
        // radius is below it.
        assert_eq!(plan_eviction(&entries, 0, i64::MIN),
                   vec![12, 11, 13]);
        assert!(plan_eviction(&entries, 0, i64::MAX).is_empty());
        // Result capacity is exact (no growth tail): the
        // returned vec is the one allocation the caller
        // keeps.
        let live: Vec<(i64, u64, i64)> = (0..1025i64)
            .map(|i| (i, i as u64, 1)).collect();
        let out = plan_eviction(&live, 768, 0);
        assert_eq!(out.len(), 257);
        assert_eq!(out.capacity(), out.len());
        assert_eq!(out, (0..257i64).collect::<Vec<_>>());
    }
}
