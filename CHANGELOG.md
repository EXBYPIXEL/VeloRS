# Changelog

## v0.5.1 — Phase C: architecture comparison + optimization

- New `docs/ARCHITECTURE_COMPARISON.md`: honest comparison of velors
  vs Paper/Folia, Pumpkin, PocketMine-MP, BDS, PowerNukkitX and
  LeviLamina/Endstone (threading, chunk gen/storage, networking,
  entity ticking, memory, plugins), including where velors is behind.
- Chunk packet encode 2.16 → ~0.15 ms/chunk (linear palette,
  stack indices, append-into-output, biome storage reuse);
  packets byte-identical.
- Chunk generation 14.4 → ~3.4 ms/chunk single-threaded;
  137-chunk join burst 1633 → ~286 ms (4-core build VM):
  process-wide underground/decoration overlay cache, thread-local
  generator cache reuse, air-column fill skip.
- Cave ellipsoid radii quantized to the cache key (nearest 0.5) so
  generation is a pure, request-order-independent function; cave
  boundary voxels shift slightly vs v0.5.0, golden hashes re-pinned.
- Cached chunk blocks truncated to `top_y`: ~131 KB typical
  (was 393 KB).
- New benchmark harness `examples/bench.rs`
  (`cargo run --release --example bench`).
- Android `versionName` corrected to the real release version
  (was stuck at 0.4.0), `versionCode` bumped for update installs.

## v0.5.0 — Phase B: Plugin API

- One plugin API, two transports: native Rust cdylib (C ABI v1,
  typed events) and subprocess JSON-RPC for Python/Go/PHP with
  identical JSON payloads, crash isolation and hot reload.
- Before (cancellable/mutable, priority-ordered) / after events,
  plugin commands, scheduler, permissions, services, per-plugin
  config/data/KV; example plugins and per-language tutorials.

## v0.4.0 — Phase A: configuration & data layout

- 95-property commented `server.properties`, Paper/Pumpkin-style
  data directories (plugins/datapacks/resource_packs/worlds/config/
  logs/players/crash-reports), modular generation/gameplay toggles,
  live `/reload`.

## v0.3.0 — first public release

- velors published on GitHub (EXBYPIXEL/VeloRS) with Android APK,
  Windows exe and Linux builds; Pumpkin-style console with thread
  names, command completion and history.
