# velors 0.7.0 — Plugin API + performance gap list (audit only, 2026-12-15)

Scope: `src/plugins.rs` (2,214 lines), plugin glue in `src/server.rs`,
`sdk/{rust,python,go,php}`, `examples/plugins/*`, `docs/PLUGINS.md`,
`docs/PLUGIN_API_DESIGN.md`; performance: tick loop, chunk generation/
streaming, mob AI tick, RakNet/network, threading pools, Android build
(`scripts/build-apk.sh`, `src/lib.rs` JNI), per-OS build scripts.
**No code was edited for this list** (docs only, per EXBY's overnight
audit instruction). Line numbers are 0.6.5-tree approximations.

EXBY's plugin criteria (the bar this audit measures against): peak
power/quality/speed yet simple — intent in a few lines; Rust main +
Python/Go/PHP; hot reload.

Severity: **S0** = can hang/crash the server or silently break a
headline promise; **S1** = major API/perf system missing or fake;
**S2** = correctness/ergonomics gap a plugin author hits quickly;
**S3** = polish.

---

## Honest baseline (what actually exists in 0.6.5)

Plugin API 0.1 is real, not a stub — this part is genuinely good:

- Two transports sharing identical JSON payloads (`plugins.rs` header):
  subprocess JSON-RPC over stdio (Python/PHP/Go, crash-isolated,
  hot-reloadable, desktop only) and native cdylib C ABI v1 via
  `libloading` (Rust recommended path, trusted, no unload/reload).
- Bukkit/Paper/PocketMine-shaped core: `velors-plugin.toml` manifest,
  dependency-ordered load → enable → disable, before (cancellable,
  mutable, priority `lowest..monitor`, `ignore_cancelled`) / after
  (observe-only) events, plugin commands advertised in Bedrock
  `AvailableCommands` with typed params, namespaced `/plugin:cmd`
  fallback, per-plugin tick/async scheduler (disable cancels tasks),
  permission nodes (defaults + children + persisted grants), services
  registry with priority providers, custom events, per-plugin
  `config.toml` + `data/` + persisted KV, tagged logger, 3-strike
  auto-disable, per-handler deadline (subprocess, default 250 ms).
- 14 wired events (`server.rs` `fire_plugin_before/after` call sites):
  `player.pre_login/join/quit/chat/command/death/respawn`,
  `block.break/place`, `entity.spawn/damage/death`,
  `inventory.click` (opaque), `plugin.enable`, plus custom events.
  Hot paths (spawn/damage/inventory) check `has_listeners` before
  building payloads.
- Host API: log, server/players snapshots, broadcast, send
  message/title, kick, teleport, give, set gamemode, set block,
  command dispatch (all queued actions applied after dispatch — the
  re-entrancy rule is correctly enforced), permissions grant/revoke,
  config/KV/data_dir, scheduler, services, custom events.
- "Few lines" is met for the demo shape in all four languages:
  hello examples are 46–69 lines *including* join/chat/block-protect/
  command/KV/timer; the chat-ping core is ~5 lines in Python/PHP/Go,
  ~15 in Rust (trait + const specs + `export_plugin!`).
- Tests exist and are meaningful: manifest/permissions, full Python
  lifecycle (priority mutation chain, cancel, command+service
  round-trip, scheduler, hot reload, disable) in `plugins.rs` tests.

Performance architecture is also real: dedicated tick thread, tokio
multi-thread network runtime with per-session tasks, per-peer connected
UDP sockets (SO_REUSEPORT, 4 MiB buffers), send pacing (48 datagrams /
4 ms), rayon pools split three ways (global / chunk / entity, all
configurable in `server.properties`), parallel chunk gen+encode with
packet cache, spawn-area warmup thread, simulation-distance mob
partitioning, A* budget tokens, spatial grid, TPS/MSPT tracking
(`/tps`-style `tps_mspt`), release profile `opt-level=3, lto=fat,
codegen-units=1, strip`.

The gaps below are where it falls short of "peak power/speed" and of
Paper/Pumpkin/PocketMine, plus the crash/hang risks.

---

## Part 1 — Plugin API gaps

### S0 — Hang/crash risks in dispatch

1. **Native handlers have no deadline and run on the tick thread.**
   The 250 ms deadline exists only for subprocess RPC
   (`fire_before` → `rpc_request`). A native handler that loops,
   deadlocks, or does slow I/O freezes the whole server (no watchdog,
   tick thread is the game). Paper has the same shape for Java plugins
   but with a watchdog thread that dumps stacks; velors has neither
   watchdog nor even a "tick took X ms, plugin Y was running" log.
2. **Subprocess before-handlers block the tick thread serially, up to
   deadline × listeners.** Each `rpc_request` waits inline; 4 plugins
   on `block.break` at the default 250 ms deadline = up to 1 s of tick
   stall before strikes even start. Deadline is per-plugin manifest
   (clamped 10–5000 ms — a plugin can *ask* for 5 s). There is no
   global per-event budget and no async/queued option for
   before-events. PocketMine/Paper accept this for in-process code;
   for an IPC transport it needs a much smaller default (design doc
   sketched 10 ms) and a hard server-side cap.
3. **Single-threaded SDKs + after-event host calls = head-of-line
   blocking.** Python/PHP/Go SDKs run one dispatch loop. An
   after-handler that calls `player.send_message()` blocks reading the
   pipe until the server's next `poll()` (next tick, ≤50 ms, bounded
   drain 64 lines/plugin/tick). Any before-event request arriving in
   that window queues behind it and eats its deadline → strikes for a
   plugin that did nothing wrong. Fix shape: SDK reader thread +
   request demux (Go especially should be goroutine-per-request), or
   server services unsolicited host calls immediately off-tick for
   queued-action calls.
4. **`lifecycle.load` is fire-and-forget but `on_load` may host-call.**
   `start_runtime` sends `lifecycle.load` as a notification, then
   `enable()` immediately sends `lifecycle.enable` as a request. If
   `on_load` host-calls, the SDK blocks in `host_call`, reads the
   enable request as "interleaved", and runs `on_enable` *before*
   `on_load` returns. It happens to work in the Python SDK; ordering
   is inverted and fragile in all three subprocess SDKs. Make load a
   request like enable/disable.
5. **Strike auto-disable mid-dispatch doesn't stop native listeners.**
   `fire_before` iterates a cloned listener list and never re-checks
   `plugin_enabled` per listener. After a strike disables a native
   plugin (runtime stays mapped), its remaining listeners in the same
   dispatch still fire. Same for `fire_after`.
6. **Native disable → enable loses all listeners.** `disable()` drops
   listeners; `enable()` only re-registers when runtime is `None`
   (subprocess restart). Native runtime is never `None`, so a
   re-enabled native plugin keeps commands (manifest) but silently
   receives no events. Either keep native listeners registered while
   disabled (gate on state in dispatch — `has_listeners` already
   checks state) or re-run registration on enable.

### S1 — Power gaps vs Paper / Pumpkin / PocketMine

7. **No world/entity read API at all.** Host calls can *set* a block
   but not *get* one; no `world.get_block`, time/weather get/set,
   `entity.get/remove/damage/spawn`, `player.health/food/xp/inventory`
   get/set, `player.get(id)`. Design doc §4.8 promised all of these
   for v1; implemented surface is ~22 calls vs Paper's thousands and
   PocketMine's full object model. A protection/economy/shop plugin —
   the canonical first plugins — cannot read the world it protects.
   This is the single biggest "peak power" gap.
8. **No Bedrock forms, scoreboard, or bossbar API.** Core has
   scoreboard/bossbar machinery (`commands.rs`) but plugins can't
   touch it; forms (the main Bedrock UI surface, PocketMine's
   `sendForm`) don't exist in the API. Design doc deferred forms to
   "phase 3" — for Bedrock parity this is S1, not polish.
9. **Event set is thin and asymmetric.** Missing vs design §4.2 and
   PocketMine/Paper: `player.interact`, `player.move` (throttled),
   `player.gamemode_change/teleport/dimension_change`,
   `entity.death` before (drops/XP mutation), `block.break` XP,
   `player.chat` recipients, `server.tick/start/stop`,
   `plugin.disable`, chunk load/unload, container open/close,
   item use/pickup/drop, explosion, redstone. `entity.damage` before
   does not fire for mob-on-mob damage inside the mob tick (documented
   honestly in PLUGINS.md) — combat plugins can't see most damage.
   `inventory.click` payload is opaque.
10. **Commands: typed in the packet, strings in the handler.**
    `AvailableCommands` advertises typed params, but dispatch splits
    on whitespace and hands the handler `Vec<String>` — no core
    parsing/validation (Pumpkin's consumed-args / Paper Brigadier
    pattern), `message` params arrive pre-split, no enum validation,
    no suggestions callback, no console sender (plugin commands are
    player-only; console can only run `/plugins`), no
    `override`/vanilla-shadow control, and plugin commands bypass the
    `allow-cheats` gate entirely (permission node or nothing).
11. **Permissions: nodes yes, system no.** No groups, no attachments
    (Paper/PocketMine permission-attachment model), no wildcard
    resolution beyond literal `*` grant, no per-player effective-set
    query, grants keyed by *name* (offline-mode reality, documented).
    A LuckPerms-style plugin cannot be built on this yet because
    there's no attachment hook into `has_permission`.
12. **No plugin capabilities/sandbox declaration.** Design §4.6 layer 2
    (filesystem scope, network, packet access, deadline/memory caps
    declared in manifest, granted in config) is unimplemented.
    Subprocess plugins run with full server-user FS/network access
    with no warning surface beyond docs; `command.dispatch` and
    `permissions.grant` are ungated host calls any plugin can use.
13. **Android = no plugins, effectively.** Subprocess: no interpreter,
    exec restricted (documented, fails soft). Native: `.so` from app
    storage restricted on modern Android, unverified on EXBY's phone.
    So on the platform EXBY actually tests, the plugin system is
    currently decorative. The design doc's answer was WASM (wasmtime
    spike never run; deferred for APK size/support tier). Until that
    spike happens, "Rust main + hot reload" is desktop-only and the
    docs should say so in the headline, not a footnote. Alternatives
    worth one spike each: wasmtime with a size budget, or embedding a
    tiny interpreter (Rhai/Lua) for Android-only scripting.
14. **Hot reload is subprocess-only and not transactional.**
    `reload()` = disable → remove → re-parse → load → enable. If the
    new code fails to load, the old plugin is already gone (no
    rollback, listeners/commands vanish mid-game). No file-watcher
    auto-reload (edit → reload is manual `/plugins reload`), no
    state handoff (`on_reload` / KV is the only bridge), dependent
    plugins aren't reloaded/relinked when a dependency reloads, and
    services registered by the old instance are dropped without
    notifying consumers. Native: restart-only (documented honestly).
15. **API versioning is exact-match-or-skip.** `api != "0.1"` → plugin
    skipped. No semver range (`api = ">=0.1, <0.3"`), so every API
    bump breaks every plugin — Paper's `api-version` lesson. Decide
    the compat policy before 0.2, while there are no third-party
    plugins to break.

### S2 — Ergonomics / correctness

16. **Rust SDK is the least "few lines" of the four** despite being the
    recommended path: const `EVENTS`/`COMMANDS` specs + trait +
    per-event methods (`on_chat`, `on_join`, `on_block_break`, …) +
    `export_plugin!`. Design §6.1 sketched `#[plugin]` /
    `#[event_handler]` proc-macros; not implemented. Also only
    Chat/Join/Block events are typed — everything else is
    `GenericEvent` JSON spelunking, and payloads are JSON-parsed in
    the SDK (not zero-copy; the C ABI passes JSON strings both ways).
    A typed, allocation-light native ABI is the main speed lever left
    (see benchmark below).
17. **Manifest `load = "startup"|"postworld"` is parsed and ignored.**
    All plugins load at the same point (start of tick thread, after
    world spawn exists). Either implement two-phase or drop the field
    before authors depend on it.
18. **Snapshot staleness by construction.** Reads (`players.list`,
    `server.info`, `player.has_permission` op flag) answer from a
    snapshot refreshed before dispatch — but `plugin_snapshot()` is
    also rebuilt *every tick unconditionally* (see perf §P6) and
    position/health in event payloads are as of dispatch, with no
    `player.get` to re-read. Document freshness, or add live reads.
19. **Scheduler scopes are thinner than design §4.5:** no
    player/entity/location-scoped tasks with retired callbacks, async
    tasks are just a sleeper thread per task (unbounded thread spawn
    per `run_async_timer` — a plugin scheduling 100 timers = 100 OS
    threads), no task listing/inspection in `/plugins info` beyond a
    count, no per-plugin tick-time accounting.
20. **Services are JSON-only and synchronous-blocking** (depth-capped
    at 8, good), with no version negotiation beyond a stored string,
    no `services.list`/lookup-without-call, and a slow provider blocks
    the caller's handler deadline. Fine for 0.1; name it as such.
21. **Error surface:** host calls return `{"error": string}` — no
    stable error codes (`not_found`/`permission_denied`/… from design
    §4.8), SDKs raise generic exceptions. `player.give` with an
    unknown item, teleport to unloaded dimension, etc. fail silently
    in the queued-action applier (no feedback to the plugin, ever —
    queued actions are fire-and-forget with no completion callback).
22. **KV/config writes are whole-file, synchronous, on the tick
    thread** (`kv.set` rewrites `kv.json`; `config.get` re-reads and
    re-parses TOML every call). A chatty plugin turns this into tick
    I/O. Debounce/batch KV persistence; cache config with mtime check.
23. **No plugin discovery/install story:** folder-copy only, SDK file
    must be copied alongside Python/PHP plugins (examples bundle it),
    Go needs a build step or `go run` (slow cold start, needs Go
    toolchain on the server), no `.velors` package format, no
    checksum/signature, no in-game plugin browser. PocketMine's Poggit
    is the bar; even a zip-install command would close most of it.
24. **Docs drift:** PLUGINS.md says measured dispatch numbers are in
    RELEASE_NOTES.md — they aren't (checked; no bench figures there).
    The bench test exists (`bench_dispatch`, ignored) but results
    were never recorded. Fix the pointer or paste numbers (below).

### Benchmark (measured this audit, read-only)

Existing harness: `cargo test --release bench_dispatch -- --ignored
--nocapture` (in `src/plugins.rs` tests). Run on this VM (4 cores,
shared/noisy — treat as order-of-magnitude, not phone numbers):

**Result: no numbers — the benchmark did not finish compiling.**
Attempted during this audit with a 280 s timeout; `cargo test
--release` (fat LTO, `codegen-units=1`) was still compiling the lib
when the timeout killed it, on a 4-core shared VM with other builds
running in parallel. That is itself a finding (see per-OS §: release
profile build cost), and it means dispatch cost is currently
**unmeasured and unrecorded anywhere** — PLUGINS.md's pointer to
RELEASE_NOTES.md numbers is dangling (§24). Re-run on an idle machine
and paste results here + into PLUGINS.md before quoting any dispatch
figure. Do not claim "fast dispatch" until then.

Interpretation against the criteria: no-listener fast path must stay
~free (it is the cost every server pays with zero plugins); Python
round-trip is the floor for subprocess before-handlers — at chat/block
rates it's fine, at `entity.damage`-in-combat rates it is not, which
is exactly why mob-on-mob damage doesn't fire before-events today.
Native dispatch was **not** benchmarked by the harness (no native
handler in the bench) — add one; it's the recommended path and its
JSON-string ABI cost is currently unmeasured.

---

## Part 2 — Performance audit

### Threading map (as built)

| Thread(s) | Work | Notes |
|---|---|---|
| `velors-tick` ×1 | all game logic, plugin dispatch, chunk flush *waiting*, entity event application | the bottleneck by design (Bukkit model) |
| `velors-tokio` ×2–8 | UDP demux + per-session RakNet tasks | `network-threads`, auto clamp 2–8 |
| rayon global ×N | misc (registry load) | `worker-threads`, 0 = all cores |
| `velors-chunk` ×N | chunk gen + encode | default = worker count |
| `velors-entity` ×N | per-dimension entity tick | default = worker count; see P2 |
| `velors-warmup` ×1 | spawn-area pre-gen | batches of 12 via chunk pool |
| per subprocess plugin ×2 | stdout/stderr readers | + 1 thread per async timer task |

On an 8-core phone that's ~1 + 8 + 8 + 8 + 8 = 33 server threads
before plugins, all competing with the Minecraft client on the same
SoC. Oversubscription is the default, not an edge case.

### P0/P1 — structural

- **P1. Thread pools oversubscribe by default, worst on Android.**
  `worker_threads` = all cores; chunk pool = worker; entity pool =
  worker; tokio = clamp(worker,2,8). No total budget, no Android
  reduction, no big/little-core awareness. Chunk gen (rayon) +
  entity tick (rayon) + tokio + tick + client rendering all runnable
  at once → scheduler thrash and thermal throttling on the phone,
  which then looks like "server lag". Fix shape: one global budget
  (e.g. cores−1 on Android, cores on desktop) split across pools;
  chunk pool largest, entity smaller, tokio 2. Also `available_
  parallelism` on Android reports all cores including little ones.
- **P2. Mob AI is effectively single-threaded.** `tick_entities`
  parallelises across the 3 dimensions (`dims.par_iter_mut()` — in
  practice 1 populated dimension) and inside each dimension calls
  `tick_mobs_single` — the *sequential* variant — even though
  `tick_mobs` (rayon `par_iter_mut` over mobs, snapshot+grid model)
  exists and is benchmarked in `examples/bench.rs`. The entity pool
  is therefore mostly idle while the tick thread waits on one core's
  worth of AI. This is the largest single perf lever in the codebase:
  wire `tick_mobs` in (determinism note: event order changes —
  `apply_entity_event` must tolerate it; the sequential variant was
  presumably chosen for ordering/debugging).
- **P3. Chunk streaming blocks the tick thread.** `flush_all_chunk_
  queues` runs on the tick thread and *waits* for
  `chunk_packets_parallel` (rayon) to finish the whole batch
  (budget 12 chunks/player/tick; join budget 9). One slow chunk
  (structure/village gen) stalls the tick for everyone; there is no
  async completion queue ("send when ready") and no time budget
  (ms) — only a count budget. Paper/BDS generate off-thread and
  deliver async. Also every flush clones each packet `Vec<u8>` per
  player (`(**p).clone()`) despite the cache holding `Arc<Vec<u8>>` —
  the Arc is defeated at the last metre; `Outbound::Batch` should
  carry `Arc<[u8]>`.
- **P4. `World::block()` generates whole chunks synchronously on the
  caller's thread.** Any block read in an uncached chunk (mob AI
  `block_name`/`surface_height` — 64 call sites in `entities.rs`,
  redstone, containers, spawn-point scan) triggers full generation
  inline, including on the tick/entity path. No "not loaded → air/
  unknown" fast path, no in-flight dedup (two rayon workers needing
  the same chunk both generate it; last insert wins), no negative
  cache. This is a classic source of random MSPT spikes.
- **P5. Cache eviction is clear-everything.** When `chunks.len() >
  max_cached_chunks` (default 1024) both chunk and packet caches are
  wiped wholesale → regeneration storm of the entire working set,
  exactly when the server is busiest. No LRU/segmented eviction, no
  per-dimension budget, packet cache has no independent bound.
  Memory per cached chunk+packet is measured by `examples/bench.rs`
  but no number is recorded in docs; on a phone 1024 chunks ×
  (blocks+biomes+packet) is the RAM ceiling to verify against EXBY's
  Xiaomi 12T Pro.
- **P6. Per-tick unconditional allocations on the tick thread.**
  `tick_world` calls `plugin_snapshot()` every tick even with zero
  plugins (builds player JSON array + clones whole `Config` via
  `self.config()`), and `config()` (full clone incl. strings) is
  called repeatedly inside tick paths. `has_listeners` is a linear
  scan with a nested linear `plugin_enabled` scan per listener;
  `sorted_listeners` clones + sorts on *every* dispatch;
  `fire_before` clones the event JSON per listener. All small, all
  every tick/event — the fix is boring (gate snapshot on
  `enabled && !listeners.is_empty()`, index listeners by
  (event,phase), cache sorted order, `Arc<Config>`), which is why it
  should be done before it compounds.
- **P7. Entity tick copies:** simulation-distance partition moves the
  whole mob Vec every tick (`mem::take` + partition + extend);
  snapshot Vec + spatial grid rebuilt every tick (necessary for the
  parallel model, but currently paid even though the sequential path
  runs); `mobs_snapshot: Vec<Mob>` **cloned whole** every tick any
  projectile exists; `apply_entity_event` + movement broadcasts are
  sequential on the tick thread with per-player packet clones in
  `broadcast()` (clone per recipient, no `Arc`). Mob movement
  broadcast has a distance/yaw gate (good) but no per-tick send
  budget like chunk streaming has.
- **P8. Unbounded queues everywhere (deliberate, but unbounded).**
  Game queue, per-session inbound/outbound: all `flume::unbounded`
  (comment explains bounded queues dropped join-burst packets on the
  phone — fair). But a slow/stuck client or a packet flood now grows
  memory without limit and the tick thread drains up to 8192 messages
  per loop iteration before ticking. Needs a high-water mark with
  drop-oldest for movement-class packets + metrics, not a return to
  small bounded queues. RakNet `unacked` map similarly has no window
  cap visible; resend after 2 s fixed (no RTT-adaptive RTO), ACK
  flush per datagram batch.
- **P9. No MSPT budget enforcement / tick watchdog.** MSPT is measured
  (`tps_mspt`) but nothing acts on it: no "can't keep up" warning
  naming the subsystem, no per-phase timing (plugins vs entities vs
  chunks vs containers), no watchdog stack dump, no automatic
  degradation (reduce chunk budget / sim distance) under sustained
  overload. On a thermally-throttling phone this is the difference
  between graceful slowdown and a death spiral. `tick_containers`
  also scans all block entities every tick (brew snapshot + campfire
  scan allocate Vecs per tick) with no active/inactive split
  (Paper's tile-entity activation range idea).

### Android constraints

- **A1. Plugins don't run** (see §13) — the headline Android gap.
- **A2. `panic = "abort"` nullifies the JNI `catch_unwind` guards.**
  Release profile sets `panic="abort"`; `nativeStart/nativeStop` wrap
  in `catch_unwind` expecting to return an error string — in the
  shipped APK a panic aborts the process instead. Either build the
  Android cdylib with `panic="unwind"` (size cost) or delete the
  false safety net and make panic-freedom the contract. Same issue:
  tick-thread panic = whole app death, no supervisor/restart, world
  state since last autosave lost. Crash-report hook writes a file
  (good) but nothing restarts or even surfaces it in-app beyond log.
- **A3. Thread/thermal/RAM defaults are desktop-shaped** (P1, P5):
  view-distance 6, sim-distance 4, chunk budget 12/player/tick,
  1024-chunk cache, all-cores pools — while sharing the SoC with the
  Bedrock client. Needs an Android profile (detected at runtime or
  baked into APK config): fewer threads, smaller cache, lower chunk
  budget, maybe sim-distance 3. Battery/thermal: tick loop wakes
  every ≤5 ms even idle (`recv_timeout` cap) and session tasks tick
  at 50 ms each — fine plugged in, measurable on battery.
- **A4. Single ABI (arm64-v8a only), minSdk 26, targetSdk 34, debug
  signing key, no Gradle** (`build-apk.sh` hand-rolled: javac/d8/
  aapt2/zipalign/apksigner). Works, but: no 32-bit/armeabi or x86_64
  (emulator) build, `.so` stored uncompressed (required, documented
  in script), no 16 KB page-size check for newer Android
  (`extractNativeLibs="true"` is set). Foreground service + wake
  lock do exist (`ServerService`, `dataSync` type — good); whether
  Android 14+ FGS limits bite a long-running server is unverified
  on EXBY's phone. Data dir is app-private storage — users can't
  drop plugin folders in even if plugins worked.
- **A5. Same-phone client+server contention is already handled in
  places** (send pacing 48/4 ms, 4 MiB socket buffers, staggered join
  packets, warmup) — keep these; they're load-bearing lessons from
  the black-screen saga, not to be "optimised" away.

### Per-OS optimisation gaps

- **Linux:** no `target-cpu` tuning (generic x86-64 baseline; the
  density/noise hot paths would benefit from x86-64-v2/v3 or
  `-C target-cpu=native` for local builds — needs a compat decision
  for release binaries), no PGO, no mimalloc/jemalloc (glibc malloc
  under many rayon threads), no `io_uring`/recvmmsg batching (one
  `recv_from` per datagram in demux; per-peer sockets help), no
  CPU affinity for tick thread, no `SCHED`/nice guidance. SO_REUSEPORT
  per-peer sockets: good, Linux/Android only.
- **Windows:** falls back to shared socket + `send_to` (no per-peer
  connected sockets, no buffer-size tuning in the fallback path —
  `bind_main_socket` non-unix branch sets neither recv nor send
  buffer), simple console (rustyline excluded; zig-cc `___chkstk_ms`
  history), mingw cross-build. Plugin subprocess spawn: `python`
  vs `python3` handled; `.go` entry needs Go toolchain; native
  `.dll` loading untested in CI as far as this audit could see.
  Windows timer resolution / `sleep` granularity affects the 5 ms
  tick-loop wake and 4 ms send pacing — unverified.
- **macOS:** no build script, no release artifact, `.dylib` plugin
  entry recognised but untested. Either support or explicitly
  declare unsupported.
- **All:** `lto=fat + codegen-units=1` = slow release builds (the
  bench compile in this audit is the evidence) — consider
  `lto=thin` for dev/CI profiles; `strip=true` + no debuginfo makes
  crash reports symbol-poor (keep a separate symbols artifact).
  No allocator choice, no `#[global_allocator]` anywhere.

### Crash risks (ranked)

1. Native plugin segfault/panic/hang = server death/hang (trusted
   code, documented, no watchdog). (§S0.1)
2. Any tick-thread panic = process abort (`panic="abort"`), no
   restart, unsaved state lost; JNI `catch_unwind` is dead code in
   release. (A2) `unwrap()` count: server.rs 75, entities.rs 44,
   raknet.rs 31, plugins.rs 17 — each is a potential abort on
   adversarial input (network-facing raknet/packets paths first).
3. Subprocess plugin deadline stalls (S0.2) — soft crash (TPS death)
   without process death.
4. Memory: unbounded queues (P8) + clear-all cache regeneration (P5)
   + 1024-chunk cache on phone RAM (A3) → OOM kill by Android LMK,
   which looks like a crash with no crash report.
5. Reload failure leaves plugin unloaded (S1.14); native
   disable/enable silently kills listeners (S0.6) — "plugin stopped
   working" class bugs.
6. Autosave writes snapshot+containers synchronously on the tick
   thread (`write_snapshot` in `tick_autosave`); large container
   stores = periodic MSPT spike; write is not atomic (crash mid-write
   = corrupt `containers.txt`, loaded uncritically at startup).

---

## Suggested 0.7.0 order (dependency-first)

1. **Stop the bleeding (S0):** per-event global deadline budget +
   smaller default; native-handler tick-time accounting + watchdog
   log; fix load-request ordering, strike re-check, native
   re-enable listeners; SDK reader-thread demux (Go first).
2. **Android decision:** run the wasmtime spike (size + phone perf)
   or pick embedded scripting; until then, docs headline =
   "plugins: desktop only". Android perf profile + thread budget
   (P1/A3) in the same pass — EXBY tests on the phone.
3. **Perf levers with existing code:** wire parallel `tick_mobs`
   (P2), async chunk delivery + `Arc` packets (P3), block-read
   no-generate fast path + in-flight dedup (P4), LRU cache (P5),
   gate per-tick snapshot/config clones (P6). Re-run
   `examples/bench.rs` + `bench_dispatch` and *record* numbers.
4. **API power:** world/entity/player read+write host calls (§7),
   forms + scoreboard/bossbar (§8), missing events (§9), typed
   command args + console sender (§10), error codes + queued-action
   completion (§21), semver API compat (§15) before 0.2.
5. **Ergonomics:** Rust proc-macros + typed events for all events
   (§16), transactional reload + file watcher (§14), package/install
   command (§23), capabilities manifest (§12) before any public
   plugin repository.
