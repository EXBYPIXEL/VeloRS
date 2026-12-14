# velors architecture comparison

How velors (v0.5.1) compares with the servers it is measured against:
Paper/Folia (Java), Pumpkin (Rust), PocketMine-MP (PHP), Bedrock
Dedicated Server (BDS, Mojang C++), Nukkit/PowerNukkitX (Java), and
LeviLamina/Endstone (C++/Python mod loaders on top of BDS).

This is an honest comparison, not marketing. Where velors is behind,
it says so. Performance numbers for velors are from
`cargo run --release --example bench` on the 4-core build VM
(best of 3 rounds, fresh coordinates); other projects' numbers are
only quoted where they publish them, and are not directly comparable
(different hardware, different workloads, different game versions).

## At a glance

| | velors | Paper / Folia | Pumpkin | PocketMine-MP | BDS | PowerNukkitX | LeviLamina / Endstone |
|---|---|---|---|---|---|---|---|
| Language | Rust | Java (JVM) | Rust | PHP | C++ (closed) | Java (JVM) | C++ / Python on BDS |
| Edition | Bedrock 1.21.50 (766) | Java | Java + Bedrock | Bedrock | Bedrock (vanilla) | Bedrock | Bedrock (vanilla core) |
| Source | open, MIT, from scratch | open, fork of vanilla | open, GPL-3.0, from scratch | open, from scratch | closed binary | open, Nukkit lineage | open loaders, closed core |
| Runs on Android phone | yes (APK launcher) | no | no | yes (PHP binary) | no | no | no |
| Vanilla gameplay parity | partial, vanilla-like | ~full (Java) | partial | partial (minigame-focused) | full by definition | closer to vanilla than Nukkit | full (it is BDS) |
| Plugin languages | Rust native, Python/Go/PHP subprocess | Java (Bukkit/Paper API) | WASM (Rust/Python/C#/Go/…) | PHP | JS Script API (@minecraft/server) | Java | C++ (LeviLamina), Python/C++ (Endstone) |

## Threading model

- **velors** — tokio multi-thread runtime for network I/O only
  (one UDP socket task demuxing by address, per-session writer tasks,
  bounded flume queues); a dedicated 20 TPS tick thread for game
  logic; rayon pools with a core budget for chunk generation and
  parallel mob AI / dimension ticking. Simulation never runs on
  async workers. This is the same split Pumpkin converged on after
  removing async from its game loop.
- **Paper** — one main tick thread for simulation; chunk loading/
  generation/lighting offloaded to the Moonrise chunk system
  (separate I/O and worker pools, prioritised, per-player rate
  limits); Netty I/O threads. The simulation itself is still one
  core.
- **Folia** (Paper fork) — no main thread: nearby loaded chunks form
  independent regions, each ticked in parallel on a thread pool,
  plus a global region. Scales with spread-out players; needs many
  cores (project suggests ≥16 physical) and every plugin must be
  rewritten for region ownership. velors has nothing like this; a
  single tick thread is velors' main scaling ceiling today.
- **Pumpkin** — tokio for I/O, rayon for CPU work (chunk generation
  pool of `(cpus/2).clamp(2,16)` with a scheduler thread, lighting,
  compression, pathfinding); synchronous tick. Closest relative of
  velors' model.
- **PocketMine-MP** — single main thread (tick, worlds, entities,
  packet processing, plugin events); an AsyncPool of PHP worker
  threads (ext-pmmpthread) for terrain generation, lighting, batch
  compression, auth. Workers cannot touch server state; results
  return via completion callbacks on the main thread.
- **BDS** — closed source; observable behaviour is a main server
  thread with worker threads for chunk generation/loading and
  networking. Script API runs on the level thread with a watchdog.
- **PowerNukkitX** — Java; game loop + scheduler + AsyncPool; each
  world ticks on its own thread (coarser than Folia regions, finer
  than one global main thread). velors ticks dimensions in parallel
  on rayon but players/mobs of one dimension share the tick thread
  (mob AI itself is parallelised).
- **LeviLamina/Endstone** — inherit BDS threading; plugins run
  in-process on BDS threads via binary hooks. Endstone claims >2x
  BDS TPS under load from its own chunk/network optimisations.

## Chunk generation and storage

- **velors** — custom vanilla-like generator (5-noise climate,
  biomes, terrain, carvers, ores, trees, structures): ~3.6 ms/chunk
  single-thread amortised over neighbours, ~3.7 ms/chunk for a
  137-chunk join burst in parallel (v0.5.1, 4 cores; was 11.9).
  Neighbourhood feature overlays (underground + decoration) are
  computed once and cached process-wide, like a generation-stage
  cache. **Storage is the weak point: no LevelDB/Anvil persistence
  yet** — terrain is deterministic from the seed, player edits live
  in an in-memory overlay and are not persisted across restarts.
  Cached chunk = truncated block array (~160 KB typical, was
  393 KB) + encoded packet (~14 KB), capped by
  `max-cached-chunks` (default 1024, flushed wholesale).
- **Paper/Folia** — vanilla generation stages parallelised by
  Moonrise (everything except features/light/full can run on worker
  threads), Anvil region files, incremental autosave with per-tick
  budgets, delayed chunk unloads. Mature and battle-tested at
  hundreds of players.
- **Pumpkin** — data-driven vanilla density-function generator
  (flat node array, volume sampling, interpolated cells), staged
  tasks over a DAG with neighbourhood ownership; Anvil, Linear
  (zstd, 50–95% smaller), Slime and native Pump formats.
- **PocketMine-MP** — generator + population tasks on async workers;
  LevelDB / Anvil / PMAnvil providers. Generation quality is
  deliberately not vanilla-identical.
- **BDS** — vanilla generator; one LevelDB database per world
  (all dimensions, entities, dynamic properties), `level.dat` NBT.
  One world per process.
- **PowerNukkitX** — Terra-based generation, staged
  (biome → terrain → features → lighting), LevelDB storage
  compatible with BDS/PocketMine worlds.
- **LeviLamina/Endstone** — BDS generation and LevelDB, unmodified
  (Endstone optimises loading paths).

## Networking

- **velors** — own RakNet 11 implementation (offline ping,
  handshake, reliable-ordered frame-sets, split/reassembly,
  ACK/NACK), batch packets with raw-deflate (level 7) above 256 B,
  encoded LevelChunk packets cached per chunk and shared by
  reference (`Arc`) across sessions; encode cost 0.13 ms/chunk
  (v0.5.1; was 2.16). No Xbox auth/encryption yet — offline mode
  only, which is a real limitation vs BDS/PocketMine/PNX.
- **Paper/Folia** — Netty (TCP, Java protocol), packet compression,
  per-player chunk send/generate rate limiters, max-joins-per-tick.
- **Pumpkin** — tokio listeners for Java/Bedrock/RCON/Query/LAN;
  Bedrock via NetherNet in newer versions.
- **PocketMine-MP** — RakLib (own RakNet) in a separate thread,
  batch compression on async workers, full Xbox auth + encryption.
- **BDS** — RakNet (and NetherNet in newer versions), Xbox auth,
  encryption; the reference implementation.
- **PowerNukkitX** — RakNet via CloudburstMC protocol libraries,
  Xbox auth supported.
- **LeviLamina/Endstone** — BDS networking, with packet-level hooks
  for plugins (velors has no packet events yet).

## Entity ticking

- **velors** — 30 mob types with custom AI (v0.5.2: vanilla spawn
  equipment, hazard avoidance, light-0 hostile spawning); mob tick parallelised
  with rayon over the mob slice (200 mobs: 0.12 ms/tick parallel,
  0.24 single, 4 cores). No activation-range throttling: every mob
  ticks fully every tick. Cheap today because the AI is simpler
  than vanilla; Paper-style entity activation ranges are the known
  next step if mob counts grow.
- **Paper** — entity activation ranges (animals/monsters 32,
  raiders 64, misc/water 16, villagers 32 by default): entities far
  from players tick at a crawl (`inactiveTick`), with immunities
  (fire, water, target, hurt…). Plus per-player mob caps, despawn
  ranges, collision budgets.
- **Folia** — entities belong to regions and tick on region threads.
- **Pumpkin** — synchronous entity ticking, rayon for pathfinding/
  physics batches.
- **PocketMine-MP** — entities tick on the main thread; vanilla mob
  AI is largely not implemented (minigame focus), which is both its
  performance trick and its fidelity limit.
- **BDS / LeviLamina / Endstone** — full vanilla entity simulation
  (behavior-pack driven), ticking ranges/simulation distance.
- **PowerNukkitX** — vanilla-like mob AI in Java, per-world threads.

## Memory

- **velors** — native binary, no GC. ~12 MB RSS after warmup on the
  build VM; a 137-chunk join burst peaks with the chunk cache
  (default cap 1024 chunks ≈ 160 MB of block data worst case) plus
  bounded overlay caches (512 entries each). No heap tuning knobs
  needed; the trade-off is Rust development speed.
- **Paper/Folia** — JVM heap + GC tuning is a discipline of its own
  (Aikar flags, G1/ZGC); several GB typical for large servers.
- **Pumpkin** — native; publishes ~60 MiB idle, 1.5–2 GiB for
  hundreds of players.
- **PocketMine-MP** — PHP memory limits (`memory.main-limit`),
  per-object overhead is high; async workers duplicate state.
- **BDS** — native C++, moderate footprint, no tuning surface.
- **PowerNukkitX** — JVM heap, Java 21+.
- **Endstone** — BDS footprint plus Python interpreter per plugin
  host process.

## Plugin system

- **velors** — one API, two transports, identical JSON payloads:
  native Rust cdylib (C ABI v1, typed events, ~5 µs/handler,
  trusted, no hot-unload) and subprocess JSON-RPC for
  Python/Go/PHP (~62 µs/handler, crash-isolated, hot-reloadable,
  desktop only — no interpreter in the Android APK). Before
  (cancellable/mutable, priority-ordered) / after events, plugin
  commands, scheduler, permissions, services, per-plugin
  config/data/KV. Young API (0.1): no custom blocks/items/entities,
  no forms, no packet events yet.
- **Paper** — the Bukkit/Paper Java API: the largest plugin
  ecosystem in Minecraft, in-process, main-thread event model
  (Folia breaks it deliberately and requires opt-in + new
  schedulers).
- **Pumpkin** — WASM plugins via Wasmtime + WIT bindings
  (Rust/Python/C#/C/Go/Kotlin), sandboxed memory, near-native
  speed. velors evaluated WASM and deferred it (Android support
  tier + APK size; see `docs/PLUGIN_API_DESIGN.md`).
- **PocketMine-MP** — PHP plugins in-process on the main thread,
  mature API + Poggit ecosystem; a plugin crash/exception is
  contained, a hang is not.
- **BDS** — Script API (@minecraft/server, QuickJS): sandboxed,
  before/after events with restricted execution, watchdog; cannot
  modify core gameplay deeply.
- **PowerNukkitX** — Java plugins, Bukkit-like event model, custom
  blocks/items/entities via Java API + generated resource packs.
- **LeviLamina** — C++ mods in-process with deep hooks into BDS
  internals; powerful, version-fragile.
- **Endstone** — Python + C++ plugins over a layered API
  (header-only C++ API, Python bindings, core, binary-hook
  runtime); aims at Paper/ScriptAPI parity on vanilla core.

## Where velors is genuinely ahead

- Runs a real Bedrock server from an Android phone (APK launcher
  with live log) — only PocketMine-MP shares the phone niche, and
  velors' native tick/gen is far cheaper per chunk than PHP.
- Chunk encode and join burst after v0.5.1 (0.13 ms encode,
  137 chunks in ~0.50 s on 4 cores) with byte-identical packets.
- Polyglot plugins without a JVM/PHP runtime: native Rust for
  speed, subprocess Python/Go/PHP for safety and hot reload.
- Small idle footprint (~12 MB RSS) and no GC pauses.

## Where velors is behind (honest list)

- No world persistence (LevelDB/Anvil), no Xbox auth/encryption,
  one protocol version (766), offline mode only.
- Single tick thread for simulation (no Folia-style regions);
  player count scaling is unproven beyond small groups.
- Generation is vanilla-like, not byte-for-byte Mojang; no 3D
  density functions like Pumpkin/vanilla.
- Plugin API is young: no custom content, forms, or packet events;
  no Bukkit/PocketMine compatibility; subprocess plugins do not
  run in the Android APK.
- Entity AI is simpler than vanilla; no activation ranges yet.

## Sources

- Folia region threading: https://deepwiki.com/PaperMC/Folia/2-region-threading-system
  and the Folia README (region model, thread budgeting, ≥16 cores).
- Paper/Moonrise chunk system and activation ranges: Paper global/
  world config docs (`chunk-system.io-threads/worker-threads`,
  `entity-activation-range` in spigot.yml).
- Pumpkin architecture, Tokio-vs-Rayon split, chunk generation:
  https://docs.pumpkinmc.org/developer/architecture ,
  https://blog.pumpkinmc.org/2026-09-26-from-async-to-sync/
- PocketMine-MP threading/AsyncTask model: PMMP API docs
  (`pocketmine\scheduler\AsyncTask`) and architecture overviews.
- BDS LevelDB world format and Script API (QuickJS, watchdog):
  Minecraft Wiki (Bedrock Dedicated Server) and BDS manuals.
- PowerNukkitX structure (per-world threads, LevelDB, Terra):
  project documentation and repository layout.
- LeviLamina architecture (layered C++ API over BDS headers) and
  Endstone (Python/C++ plugin layers, performance claims):
  https://levimc.org/LeviLamina/developer_guides/architecture/ ,
  Endstone documentation / PyPI page.
- velors numbers: `examples/bench.rs` in this repository
  (see RELEASE_NOTES.md for the v0.5.1 before/after table).
