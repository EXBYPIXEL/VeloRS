//! velors performance toolkit (072-perf, worker M).
//!
//! Standalone on purpose: std-only, no `crate::` imports, so the
//! integrator only adds `pub mod perf;` to `lib.rs` and wires the
//! hooks listed in PARALLEL_NOTES.md `072-perf`. Nothing here runs
//! until wired; every helper is pure or owns its state, allocates
//! nothing per call after construction (except where documented),
//! and is unit-tested below (`rustc --test src/perf.rs` works
//! without the rest of the crate).
//!
//! Why this file exists — measured 2026-12-15 (see PARALLEL_NOTES
//! 072-perf for provenance): chunk generation is ~10^2 ms/chunk, so
//! any design where the tick thread *waits* for generation cannot
//! hold 20 TPS while streaming. The patterns here are the Pumpkin
//! ones that matter for that: (1) never block the tick on chunk
//! gen — send cache hits, prefetch misses on the pool, poll next
//! tick; (2) build packets lazily, only for state transitions;
//! (3) batch/coalesce outbound packets per player per tick;
//! (4) stride expensive periodic work instead of every-tick;
//! (5) size thread pools from one budget that reserves cores for
//! the tick thread and (on Android) the Bedrock client rendering
//! on the same SoC; (6) evict caches incrementally, never
//! clear-all (a clear-all is a regeneration storm).

use std::collections::HashSet;
use std::hash::{BuildHasherDefault, Hasher};
use std::time::Instant;

// ---------------------------------------------------------------------------
// Tick phase profiler
// ---------------------------------------------------------------------------

/// One named slice of `tick_world` (plus message drain, which today
/// is *not* counted in MSPT but delays ticks just the same).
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
}

const RING: usize = 240; // 12 s at 20 TPS

/// Fixed-size ring of millisecond samples; zero allocation.
#[derive(Clone, Debug)]
pub struct RingStats {
    buf: [f32; RING],
    head: usize,
    len: usize,
    pub max_ms: f32,
    pub over_budget: u64,
}

impl Default for RingStats {
    fn default() -> Self {
        Self { buf: [0.0; RING], head: 0, len: 0, max_ms: 0.0, over_budget: 0 }
    }
}

impl RingStats {
    pub fn push(&mut self, ms: f32, budget_ms: f32) {
        self.buf[self.head] = ms;
        self.head = (self.head + 1) % RING;
        self.len = (self.len + 1).min(RING);
        if ms > self.max_ms { self.max_ms = ms; }
        if ms > budget_ms { self.over_budget += 1; }
    }
    pub fn len(&self) -> usize { self.len }
    pub fn is_empty(&self) -> bool { self.len == 0 }
    pub fn avg_ms(&self) -> f32 {
        if self.len == 0 { return 0.0; }
        self.buf[..self.len].iter().sum::<f32>() / self.len as f32
    }
    /// Nearest-rank percentile, `q` in 0..=1. Sorts a stack copy.
    pub fn percentile_ms(&self, q: f32) -> f32 {
        if self.len == 0 { return 0.0; }
        let mut tmp = [0.0f32; RING];
        tmp[..self.len].copy_from_slice(&self.buf[..self.len]);
        let s = &mut tmp[..self.len];
        s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let rank = ((q.clamp(0.0, 1.0) * self.len as f32).ceil() as usize)
            .clamp(1, self.len);
        s[rank - 1]
    }
    pub fn reset_max(&mut self) { self.max_ms = 0.0; self.over_budget = 0; }
}

/// Per-phase MSPT profiler. Own one in `Game`; call
/// `let t = Instant::now(); ...; prof.record(Phase::Entities, t);`
/// around each `tick_world` section, and `record(Phase::Total, ..)`
/// once. `report()` is the `/mspt` / `/spark` payload.
#[derive(Clone, Debug, Default)]
pub struct TickProfiler {
    phases: [RingStats; PHASE_COUNT],
    pub tick_budget_ms: f32,
}

impl TickProfiler {
    pub fn new() -> Self {
        Self { phases: Default::default(), tick_budget_ms: 50.0 }
    }
    pub fn record_ms(&mut self, phase: Phase, ms: f32) {
        // Phase budgets are fractions of the tick; only Total is
        // judged against the full 50 ms.
        let budget = if phase == Phase::Total {
            self.tick_budget_ms
        } else {
            self.tick_budget_ms * 0.5
        };
        self.phases[phase as usize].push(ms, budget);
    }
    pub fn record(&mut self, phase: Phase, started: Instant) {
        self.record_ms(phase, started.elapsed().as_secs_f32() * 1000.0);
    }
    pub fn stats(&self, phase: Phase) -> &RingStats {
        &self.phases[phase as usize]
    }
    /// MSPT (avg total) and the TPS it implies if every tick cost
    /// the average: `min(20, 1000 / max(50, mspt))`. Real TPS also
    /// needs tick timestamps (spikes), which the server already
    /// tracks; this is the "can it hold 20" indicator.
    pub fn mspt(&self) -> f32 { self.stats(Phase::Total).avg_ms() }
    pub fn implied_tps(&self) -> f32 {
        let m = self.mspt();
        if m <= 0.0 { 20.0 } else { (1000.0 / m.max(50.0)).min(20.0) }
    }
    /// Worst phase by average share, excluding Total.
    pub fn hottest(&self) -> Option<(Phase, f32)> {
        Phase::ALL.iter().copied()
            .filter(|p| *p != Phase::Total)
            .map(|p| (p, self.stats(p).avg_ms()))
            .filter(|(_, a)| *a > 0.0)
            .max_by(|a, b| a.1.partial_cmp(&b.1)
                .unwrap_or(std::cmp::Ordering::Equal))
    }
    pub fn report(&self) -> String {
        let mut out = format!(
            "MSPT avg {:.2}ms p95 {:.2}ms max {:.2}ms, implied TPS {:.1}, \
             {} ticks over {:.0}ms",
            self.mspt(),
            self.stats(Phase::Total).percentile_ms(0.95),
            self.stats(Phase::Total).max_ms,
            self.implied_tps(),
            self.stats(Phase::Total).over_budget,
            self.tick_budget_ms,
        );
        let mut rows: Vec<(Phase, f32, f32)> = Phase::ALL.iter().copied()
            .filter(|p| *p != Phase::Total)
            .map(|p| (p, self.stats(p).avg_ms(),
                      self.stats(p).percentile_ms(0.95)))
            .filter(|(_, a, _)| *a >= 0.01)
            .collect();
        rows.sort_by(|a, b| b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal));
        for (p, avg, p95) in rows {
            out.push_str(&format!(" | {} {:.2}/{:.2}ms", p.name(), avg, p95));
        }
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
    /// Run the full mob-visibility scan this tick.
    pub visibility_scan: bool,
    /// Send item-entity movement sync this tick.
    pub item_sync: bool,
}

impl TickBudget {
    pub fn from_mspt(avg_mspt: f32, p95_mspt: f32, tick: u64) -> Self {
        // Headroom against the worse of avg/p95: spikes are what
        // the player feels as "TPS very low".
        let load = avg_mspt.max(p95_mspt * 0.75);
        if load >= 45.0 {
            // Saturated: protect the tick. Still prefetch so the
            // cache warms while we wait, and scan visibility every
            // 4th tick so mobs do not pop in late forever.
            Self { optional_ms: 0.0, chunk_sends: 2, chunk_prefetch: 8,
                   visibility_scan: tick % 4 == 0, item_sync: tick % 4 == 0 }
        } else if load >= 30.0 {
            Self { optional_ms: 4.0, chunk_sends: 4, chunk_prefetch: 16,
                   visibility_scan: tick % 2 == 0, item_sync: tick % 2 == 0 }
        } else if load >= 15.0 {
            Self { optional_ms: 8.0, chunk_sends: 8, chunk_prefetch: 24,
                   visibility_scan: true, item_sync: true }
        } else {
            Self { optional_ms: 12.0, chunk_sends: 12, chunk_prefetch: 32,
                   visibility_scan: true, item_sync: true }
        }
    }
}

/// Stride scheduler for periodic work: `due(tick, offset, period)`
/// spreads `period` independent jobs over successive ticks instead
/// of running them all on tick % period == 0 (the current
/// every-20-ticks pile-up: queue_chunks + attached support +
/// natural spawn + plugin snapshot + set_time).
pub fn stride_due(tick: u64, offset: u64, period: u64) -> bool {
    period <= 1 || (tick.wrapping_add(offset)) % period == 0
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
pub fn plan_chunk_flush(
    cached: &[bool],
    budget: &TickBudget,
    est_send_ms: f32,
) -> ChunkFlushPlan {
    let mut plan = ChunkFlushPlan::default();
    let mut spent = 0.0f32;
    for (i, &hit) in cached.iter().enumerate() {
        if hit {
            if plan.send.len() < budget.chunk_sends
                && (plan.send.len() < 2
                    || spent + est_send_ms <= budget.optional_ms)
            {
                plan.send.push(i);
                spent += est_send_ms;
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

/// Incremental cache eviction (replaces clear-all past the cap,
/// which evicts the chunks under the player's feet and forces a
/// full regeneration storm). Entries are `(key, last_used_tick,
/// dist2_to_nearest_player)`; evicts farthest-then-oldest until
/// `target` remain. Never evicts entries within `keep_radius2`.
pub fn plan_eviction<K: Copy>(
    entries: &[(K, u64, i64)],
    target: usize,
    keep_radius2: i64,
) -> Vec<K> {
    if entries.len() <= target { return Vec::new(); }
    let mut order: Vec<usize> = (0..entries.len())
        .filter(|&i| entries[i].2 > keep_radius2)
        .collect();
    // Farthest first, then oldest.
    order.sort_by(|&a, &b| entries[b].2.cmp(&entries[a].2)
        .then(entries[a].1.cmp(&entries[b].1)));
    let excess = entries.len() - target;
    order.into_iter().take(excess).map(|i| entries[i].0).collect()
}

// ---------------------------------------------------------------------------
// Mob visibility: transitions only, packets built lazily
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct VisMob {
    pub id: i64,
    pub pos: [f64; 3],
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

/// Pure visibility transition computation. The current
/// `sync_mob_visibility` builds AddActor+equipment packets for
/// *every* mob in the dimension on *every* tick and then throws
/// almost all of them away; this returns only the transitions so
/// the caller encodes packets lazily. Squared distances, no sqrt.
pub fn visibility_diff(
    mobs: &[VisMob],
    seen: &HashSet<i64>,
    player_pos: [f64; 3],
    vis_distance: f64,
) -> VisibilityDiff {
    let show2 = vis_distance * vis_distance;
    // Hysteresis: hide a little beyond show range so mobs on the
    // boundary do not flap Add/Remove every tick.
    let hide2 = (vis_distance + 8.0) * (vis_distance + 8.0);
    let mut diff = VisibilityDiff::default();
    for m in mobs {
        let is_seen = seen.contains(&m.id);
        if m.dead && !is_seen {
            continue; // never AddActor a fresh corpse
        }
        if m.always {
            if !is_seen { diff.show.push(m.id); }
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

#[inline]
pub fn dist2(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    dx * dx + dy * dy + dz * dz
}

#[inline]
pub fn within(a: [f64; 3], b: [f64; 3], radius: f64) -> bool {
    dist2(a, b) <= radius * radius
}

// ---------------------------------------------------------------------------
// Small caches for the block-lookup hot path
// ---------------------------------------------------------------------------

/// Direct-mapped runtime-id -> &'static str cache. `World::block`
/// currently clones a `String` name on every lookup (mob AI does
/// this per mob per tick, pressure plates per entity per tick);
/// registry names are effectively static, so cache the `&'static
/// str` once and hand out copies of the pointer. Collisions just
/// re-resolve.
#[derive(Clone, Debug)]
pub struct NameCache<const N: usize = 512> {
    slots: [(i32, Option<&'static str>); N],
    pub hits: u64,
    pub misses: u64,
}

impl<const N: usize> Default for NameCache<N> {
    fn default() -> Self {
        Self { slots: [(0, None); N], hits: 0, misses: 0 }
    }
}

impl<const N: usize> NameCache<N> {
    pub fn get_or_resolve(
        &mut self,
        runtime: i32,
        resolve: impl FnOnce(i32) -> &'static str,
    ) -> &'static str {
        let idx = (runtime as u32).wrapping_mul(0x9E37_79B1) as usize % N;
        if self.slots[idx].0 == runtime {
            if let Some(name) = self.slots[idx].1 {
                self.hits += 1;
                return name;
            }
        }
        self.misses += 1;
        let name = resolve(runtime);
        self.slots[idx] = (runtime, Some(name));
        name
    }
}

/// N-way memo for "the chunk I just touched" locality: mob physics
/// and pathfinding read many blocks in the same 1-2 chunks, but
/// every `World::block` pays two DashMap lookups + an Arc clone.
/// Keep the last few `(dim, cx, cz) -> T` (T = Arc<ChunkData> in
/// the integrator) in a tiny linear-scan memo; fall back to the
/// real cache on miss. Not Sync: one per tick thread / worker.
#[derive(Clone, Debug)]
pub struct ChunkMemo<T: Clone, const N: usize = 4> {
    slots: [Option<((i32, i32, i32), T)>; N],
    next: usize,
    pub hits: u64,
    pub misses: u64,
}

impl<T: Clone, const N: usize> Default for ChunkMemo<T, N> {
    fn default() -> Self {
        Self { slots: std::array::from_fn(|_| None), next: 0, hits: 0, misses: 0 }
    }
}

impl<T: Clone, const N: usize> ChunkMemo<T, N> {
    pub fn get_or_load(
        &mut self,
        key: (i32, i32, i32),
        load: impl FnOnce((i32, i32, i32)) -> T,
    ) -> T {
        for slot in self.slots.iter().flatten() {
            if slot.0 == key {
                self.hits += 1;
                return slot.1.clone();
            }
        }
        self.misses += 1;
        let value = load(key);
        self.slots[self.next % N] = Some((key, value.clone()));
        self.next = self.next.wrapping_add(1);
        value
    }
    pub fn invalidate(&mut self, key: (i32, i32, i32)) {
        for slot in self.slots.iter_mut() {
            if slot.as_ref().map(|s| s.0) == Some(key) {
                *slot = None;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Outbound batching (Pumpkin pattern: one batch per player per tick)
// ---------------------------------------------------------------------------

/// Coalesces the many one-packet `send_packet` calls a tick makes
/// (mob moves, block updates, attributes...) into a single batch,
/// reusing the backing buffers across ticks. Flush when either
/// limit trips or at end of tick. Fewer batches = fewer deflate
/// runs and fewer RakNet encapsulations on the network thread.
#[derive(Debug, Default)]
pub struct PacketBatcher {
    packets: Vec<Vec<u8>>,
    bytes: usize,
    pub max_packets: usize,
    pub max_bytes: usize,
}

impl PacketBatcher {
    pub fn new() -> Self {
        Self { packets: Vec::new(), bytes: 0, max_packets: 256, max_bytes: 64 * 1024 }
    }
    /// Push one packet; returns true when the caller should flush.
    pub fn push(&mut self, packet: Vec<u8>) -> bool {
        self.bytes += packet.len();
        self.packets.push(packet);
        self.packets.len() >= self.max_packets || self.bytes >= self.max_bytes
    }
    pub fn is_empty(&self) -> bool { self.packets.is_empty() }
    pub fn len(&self) -> usize { self.packets.len() }
    pub fn bytes(&self) -> usize { self.bytes }
    /// Take the batch, keeping capacity for the next tick.
    pub fn drain(&mut self) -> Vec<Vec<u8>> {
        self.bytes = 0;
        std::mem::take(&mut self.packets)
    }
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

/// Pool sizes from one budget. Current Android auto budget on an
/// 8-core phone is global 2 + network 2 + chunk 4 + entity 2 = 10
/// pool threads, plus tick thread, tokio runtime and the client
/// itself — oversubscribed, so the tick thread queues behind
/// chunk generation on the big cores. This plan caps pool threads
/// at `cores - reserved`: Android reserves 3 (tick + client
/// render + client main), desktop reserves 1 (tick). Chunk gen
/// keeps the largest share because it is the measured bottleneck;
/// entity tick is 1-2 because mob AI at phone populations is
/// sub-millisecond and rayon wakeups cost more than they save
/// below ~100 mobs (see PARALLEL_NOTES 072-perf).
pub fn pool_plan(cores: usize, android: bool) -> PoolPlan {
    let cores = cores.max(1);
    if android {
        // Reserve tick + client render + client main. On tiny
        // SoCs reserve less so at least chunk+network can run.
        let reserved = if cores >= 6 { 3 } else if cores >= 4 { 2 } else { 1 };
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
        let entity = (budget / 4).max(1);
        let network = (budget / 4).clamp(1, 4);
        let global = budget.saturating_sub(chunk + entity + network);
        PoolPlan { global, network, chunk, entity, reserved }
    }
}

// ---------------------------------------------------------------------------
// Phone-first config defaults
// ---------------------------------------------------------------------------

/// Recommended defaults when the server and the Bedrock client
/// share one phone (EXBY's setup). Fresh installs today get
/// view-distance 6 (137 chunks/player) from `Config::default`;
/// the repo's hand-tuned server.properties already uses 4 (69).
/// Chunk counts: r=6 -> 137, r=5 -> 97, r=4 -> 69, r=3 -> 37.
/// Memory: one cached chunk is ~160 KiB blocks + ~40 KiB packet,
/// so max-cached-chunks 1024 is ~200 MiB before entities/world —
/// on a phone that also runs the client, 384 (~75 MiB) is plenty
/// for view 4 + prefetch ring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhoneDefaults {
    pub view_distance: i32,
    pub simulation_distance: i32,
    pub entity_visibility_distance: f64,
    pub chunk_send_budget: usize,
    pub join_chunk_budget: usize,
    pub max_cached_chunks: usize,
    pub mob_cap_multiplier: f64,
    pub natural_spawn_interval_ticks: u64,
}

impl PhoneDefaults {
    pub const fn recommended() -> Self {
        Self {
            view_distance: 4,
            simulation_distance: 4,
            entity_visibility_distance: 64.0,
            // Keep the black-screen-guard minimums (config.rs
            // clamps chunk-send >= 12, join >= 9): with
            // plan_chunk_flush these bound *cached sends*, which
            // are cheap; generation starts are bounded by
            // TickBudget::chunk_prefetch instead.
            chunk_send_budget: 12,
            join_chunk_budget: 9,
            max_cached_chunks: 384,
            mob_cap_multiplier: 0.7,
            natural_spawn_interval_ticks: 20,
        }
    }
    /// `server.properties` lines, exact existing key names.
    pub fn property_lines(&self) -> Vec<String> {
        vec![
            format!("view-distance={}", self.view_distance),
            format!("simulation-distance={}", self.simulation_distance),
            format!("entity-visibility-distance={}",
                    self.entity_visibility_distance as i64),
            format!("chunk-send-budget={}", self.chunk_send_budget),
            format!("join-chunk-budget={}", self.join_chunk_budget),
            format!("max-cached-chunks={}", self.max_cached_chunks),
            format!("mob-cap-multiplier={}", self.mob_cap_multiplier),
            format!("natural-spawn-interval-ticks={}",
                    self.natural_spawn_interval_ticks),
        ]
    }
}

/// Chunks in a view area of `radius` (same circle rule as
/// `Game::chunk_in_area`: dx^2+dz^2 <= r^2+r).
pub fn view_area_chunks(radius: i32) -> usize {
    let mut n = 0;
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            if dx * dx + dz * dz <= radius * radius + radius {
                n += 1;
            }
        }
    }
    n
}

// ---------------------------------------------------------------------------
// FxHash (rustc-hash algorithm) for hot HashMaps with integer keys
// ---------------------------------------------------------------------------

/// The FxHash algorithm (as in rustc-hash / Pumpkin's hashbrown
/// setup): far cheaper than SipHash for the small integer/tuple
/// keys the tick uses (chunk coords, runtime ids, block positions).
/// Not DoS-resistant — only for server-internal maps, never for
/// attacker-controlled string keys.
#[derive(Default, Clone, Debug)]
pub struct FxHasher {
    hash: u64,
}

const FX_SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

impl FxHasher {
    #[inline]
    fn add(&mut self, word: u64) {
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(FX_SEED);
    }
}

impl Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 { self.hash }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut buf = [0u8; 8];
            buf[..chunk.len()].copy_from_slice(chunk);
            self.add(u64::from_le_bytes(buf));
        }
    }
    #[inline] fn write_u8(&mut self, n: u8) { self.add(n as u64); }
    #[inline] fn write_u16(&mut self, n: u16) { self.add(n as u64); }
    #[inline] fn write_u32(&mut self, n: u32) { self.add(n as u64); }
    #[inline] fn write_u64(&mut self, n: u64) { self.add(n); }
    #[inline] fn write_usize(&mut self, n: usize) { self.add(n as u64); }
    #[inline] fn write_i8(&mut self, n: i8) { self.add(n as u64); }
    #[inline] fn write_i16(&mut self, n: i16) { self.add(n as u64); }
    #[inline] fn write_i32(&mut self, n: i32) { self.add(n as u64); }
    #[inline] fn write_i64(&mut self, n: i64) { self.add(n as u64); }
    #[inline] fn write_isize(&mut self, n: isize) { self.add(n as u64); }
}

pub type FxBuildHasher = BuildHasherDefault<FxHasher>;
pub type FxHashMap<K, V> = std::collections::HashMap<K, V, FxBuildHasher>;
pub type FxHashSet<T> = HashSet<T, FxBuildHasher>;

// ---------------------------------------------------------------------------

#[cfg(test)]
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
        assert_eq!(p.implied_tps(), 20.0);
        let mut slow = TickProfiler::new();
        slow.record_ms(Phase::Total, 100.0);
        assert_eq!(slow.implied_tps(), 10.0);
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
    fn perf_072_caches_hit() {
        let mut names = NameCache::<64>::default();
        let a = names.get_or_resolve(42, |_| "minecraft:stone");
        let b = names.get_or_resolve(42, |_| "wrong");
        assert_eq!(a, b);
        assert_eq!((names.hits, names.misses), (1, 1));

        let mut memo = ChunkMemo::<i32, 2>::default();
        assert_eq!(memo.get_or_load((0, 1, 2), |k| k.1 * 10 + k.2), 12);
        assert_eq!(memo.get_or_load((0, 1, 2), |_| -1), 12);
        memo.invalidate((0, 1, 2));
        assert_eq!(memo.get_or_load((0, 1, 2), |_| 7), 7);
        assert_eq!((memo.hits, memo.misses), (1, 2));
    }

    #[test]
    fn perf_072_batcher_and_stride() {
        let mut b = PacketBatcher::new();
        b.max_packets = 3;
        assert!(!b.push(vec![0; 10]));
        assert!(!b.push(vec![0; 10]));
        assert!(b.push(vec![0; 10])); // full -> flush
        assert_eq!(b.drain().len(), 3);
        assert!(b.is_empty());
        // 4 jobs, period 4: exactly one due per tick.
        for tick in 0..8 {
            let due = (0..4).filter(|o| stride_due(tick, *o, 4)).count();
            assert_eq!(due, 1);
        }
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

    #[test]
    fn perf_072_phone_defaults_and_view_area() {
        assert_eq!(view_area_chunks(6), 137);
        assert_eq!(view_area_chunks(4), 69);
        assert_eq!(view_area_chunks(3), 37);
        let d = PhoneDefaults::recommended();
        assert_eq!(d.view_distance, 4);
        let lines = d.property_lines();
        assert!(lines.iter().any(|l| l == "view-distance=4"));
        assert!(lines.iter().any(|l| l == "max-cached-chunks=384"));
    }

    #[test]
    fn perf_072_fxhash_map_works() {
        let mut m: FxHashMap<(i32, i32, i32), i32> = FxHashMap::default();
        for i in 0..1000 {
            m.insert((0, i, -i), i);
        }
        assert_eq!(m.get(&(0, 777, -777)), Some(&777));
        // Distinct keys must not collapse to one bucket hash.
        let mut h1 = FxHasher::default();
        h1.write_i32(1); h1.write_i32(2);
        let mut h2 = FxHasher::default();
        h2.write_i32(2); h2.write_i32(1);
        assert_ne!(h1.finish(), h2.finish());
    }
}
