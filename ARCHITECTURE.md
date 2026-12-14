# velors architecture

Bedrock-only (1.21.50 / protocol 766, RakNet 11) Rust server, behaviour-ported
from the Python PocketPython server, architecture patterns adapted from
PumpkinMC (ideas only; no code copied — Pumpkin is GPL-3.0 and Java/NetherNet
centric, we are RakNet-only).

## Threading model (core budget, no oversubscription)

- **tokio multi-thread runtime** — network only: one UDP socket task demuxing
  datagrams by address into per-session queues, per-session writer tasks fed
  by bounded flume channels of pre-encoded datagrams. Simulation never runs
  on async workers.
- **Dedicated tick thread** (20 TPS, monotonic deadline, park_timeout) —
  drains inbound game packets with a per-player budget, runs world tick.
  Dimensions tick in parallel on the simulation rayon pool.
- **rayon pools with a global core budget**:
  - chunk generation pool (parallel over chunks; pure functions, DashMap cache)
  - simulation pool (parallel dimensions, parallel mob AI/pathfinding batches)
  - compression of large batches happens in session writer path (flate2).
- **World state**: `DashMap<ChunkPos, Arc<Chunk>>` per dimension, edited-block
  overlay in DashMap, registries immutable after parallel precompute
  (15162 block-state hashes), player registry snapshot via RwLock<Vec<Arc<..>>>.
- Bounded queues everywhere with drop/kick policy instead of unbounded growth.

## Modules

- `codec` — Bedrock binary primitives + FNV-1a block-state hash (runtime IDs)
- `registry` — 1253 blocks / 15162 states / 1789 items from embedded data
- `raknet` — RakNet 11 transport: offline ping, handshake, reliable-ordered
  frame-sets, split/reassembly, ACK/NACK, batch compression
- `worldgen` — 5-noise climate, biomes, terrain, caves, ores, trees, decor,
  chunk encoding; parallel chunk generation
- `packets` — protocol 766 builders/parsers
- `server` — sessions, login/spawn flow, movement physics, inventory/creative,
  block break/place, commands, mobs/AI, dimensions/portals (staged)

## Fidelity rule

Behaviour comes from the Python server + PocketMine/wiki references, never
invented constants. Internal tests passing does not equal vanilla; real-client
test by EXBY is ground truth.

## Console / logging

Pumpkin-style (pattern studied from Pumpkin-MC/Pumpkin; no code copied —
Pumpkin is GPL-3.0, velors is MIT): log events are formatted as
`YYYY-MM-DD HH:MM:SS LEVEL thread-name ThreadId(xx) module: message`
with coloured levels on a TTY. Implementation lives in the `console`
module in `src/lib.rs` (formatting, level/module classification, local
time via TZif on desktop / Java `TimeZone` offset pushed over JNI on
Android) and the rustyline prompt in `src/main.rs` (tab-completion over
console + in-game command names, hints, highlighting, history;
non-TTY stdin falls back to a simple line console). rustyline is a
desktop-only dependency (`cfg(not(target_os = "android"))`), so the APK
build is unaffected.

Known seam: `server.rs` still prints its own log lines raw and does not
store the originating thread. Lines entering through `crate::log_line`
carry the real thread/module; buffered server lines are re-formatted
(timestamp/level/module, thread labelled `velors-server`) when drained
for Android. Routing `server.rs::log_line` through `console::log`
closes the seam and also enables a console command queue (`say`
broadcast, in-game commands from the console).

## Configuration & data layout (v0.4.0, Phase A)

`src/config.rs` owns the operator surface: a 95-property
`server.properties` (generated with comments from one property table so
spec, rendered file and parser cannot drift), the data-directory layout
(`plugins/ datapacks/ resource_packs/ behavior_packs/ worlds/ config/
logs/ players/ crash-reports/`, each with a README), and live `/reload`.
Loading order: defaults < server.properties < `VELORS_*` env < CLI
(`velors [port] [--data-dir <path>]`); on Android the data directory is
app-private storage passed from Java (`getFilesDir()` via JNI
`nativeSetDataDir`). Modular toggles flow into the systems as typed
options: `GenOptions` into worldgen/structures/dimensions, dedicated
rayon pools sized by `chunk-generation-threads` / `entity-threads`,
tokio workers by `network-threads`, and gameplay switches into the tick
thread (mob AI, spawning, lighting, weather cycle, autosave snapshot).
The live `Config` sits behind an `RwLock` in `Shared`; reload swaps it,
flushes the chunk cache and re-derives gamerules/difficulty/whitelist,
reporting restart-only properties by name.

## Plugin API (Phase B, v0.5.0)

One API, two transports, identical JSON payloads (`src/plugins.rs`,
reference in `docs/PLUGINS.md`):

- **Native cdylib, C ABI v1** (`libloading`) — Rust recommended path
  (`sdk/rust`, typed events, `export_plugin!`). In-process on the tick
  thread, trusted only, no unload/reload (restart required). The host
  function table is `'static`; host calls from a handler are serviced
  through a thread-local manager pointer set around every native call.
- **Subprocess JSON-RPC over stdio** — Python/PHP/Go with real
  interpreters/binaries (`sdk/python`, `sdk/php`, `sdk/go`),
  crash-isolated, hot-reloadable, desktop only (no interpreter in the
  Android APK). Full-duplex pipe: `host.call` requests arriving while
  awaiting an event response are serviced inline, and SDKs dispatch
  interleaved requests (e.g. a service call back into the same
  plugin) reentrantly, so nested calls cannot deadlock.

Core model: manifest `velors-plugin.toml`, dependency-ordered
load/enable/disable, before (cancellable/mutable, priority ordered,
`ignore_cancelled`, monitor observe-only) / after events, plugin
commands in AvailableCommands, per-plugin tick/async scheduler
(async callbacks delivered on the tick thread), permission nodes
with persisted grants, priority services registry, per-plugin
`config.toml` + `data/` + persisted KV. World-mutating host calls
queue as actions applied by `server.rs` after dispatch — handlers
never mutate the world mid-event. Hot paths check `has_listeners`
before building payloads; measured dispatch: ~3 ns no-listener,
~62 µs Python handler, ~5 µs native handler (see RELEASE_NOTES).

WASM/wasmtime was evaluated and deferred (Android support tier +
APK size); the research and the spike plan are in
`docs/PLUGIN_API_DESIGN.md`.

## Performance pass (Phase C, v0.5.1)

Architecture comparison against Paper/Folia, Pumpkin, PocketMine-MP,
BDS, PowerNukkitX and LeviLamina/Endstone lives in
`docs/ARCHITECTURE_COMPARISON.md`. The optimizations it motivated,
all measured with `examples/bench.rs` (before/after in
RELEASE_NOTES.md):

- **Chunk packet encode** (`worldgen::paletted_storage_into`):
  linear-search palette with last-value cache, stack indices,
  append-into-output; biome storages encoded once and repeated
  (cave/surface forms overworld, one form dimensions). Byte-identical
  packets, 2.16 -> 0.15 ms/chunk.
- **Neighbourhood overlay cache**: underground + decoration feature
  overlays are pure functions of (seed, options, chunk), so they are
  computed once and cached process-wide (DashMap, compact Vec form,
  512-entry cap each) instead of recomputed for every chunk's 3x3
  neighbourhood. This required quantizing cave ellipsoid radii to
  the cache key (nearest 0.5) so offsets are a pure function of the
  key; cave boundary voxels shifted slightly vs v0.5.0 and golden
  hashes were re-pinned. Generation is now request-order independent.
- **Thread-local Gen reuse** (`worldgen::with_cached_gen`): climate/
  column/profile/carver caches persist across neighbouring chunks
  per rayon worker, with size caps.
- **Terrain fill** skips the all-air column above max(height, sea).
- **Chunk storage truncation**: `ChunkData.blocks` keeps only
  subchunks up to `top_y` (~131 KB typical vs 393 KB); reads above
  are air, writes grow.

Result on the 4-core build VM: join burst of 137 chunks
1633 -> ~286 ms, chunk generation 14.4 -> 3.4 ms/chunk
single-threaded. Known remaining ceilings: single simulation tick
thread (no Folia-style regions), no entity activation ranges, no
world persistence or Xbox auth yet.
