# velors v0.5.1

Fast, multithreaded Minecraft Bedrock 1.21.50 (protocol 766) server in Rust.

## Phase C: architecture comparison + optimization

- **New doc: `docs/ARCHITECTURE_COMPARISON.md`** — honest comparison
  of velors vs Paper/Folia, Pumpkin, PocketMine-MP, BDS,
  PowerNukkitX and LeviLamina/Endstone: threading model, chunk
  generation/storage, networking, entity ticking, memory, plugin
  system, plus where velors is ahead and where it is behind
  (no persistence/Xbox auth, single tick thread, young plugin API).
- **Chunk packet encode**: `paletted_storage` rewritten — linear
  palette with last-value cache instead of a SipHash HashMap per
  subchunk, stack indices instead of a heap Vec, append directly
  into the payload, biome storages encoded once and repeated.
  Packets are byte-identical (golden parity test).
- **Chunk generation**: underground + decoration feature overlays
  are pure functions of (seed, options, chunk), so they are now
  computed once and cached process-wide (shared by all rayon
  workers, compact Vec form, capped) instead of recomputed for
  every chunk's 3x3 neighbourhood — caves were ~75% of generation
  cost. Generator caches (climate/columns/profiles/carvers) persist
  per worker thread across neighbouring chunks; terrain fill skips
  the all-air column above the surface.
- **Cave shape note**: ellipsoid radii are quantized to the cache
  key (nearest 0.5) so cave carving is a pure, request-order-
  independent function (previously it depended on call history).
  Cave boundary voxels shift slightly vs v0.5.0; golden test hashes
  were re-pinned with the reason documented. Terrain, biomes,
  trees, ores and structures are unchanged.
- **Memory**: cached chunks keep only subchunks up to `top_y`
  (~131 KB typical instead of 393 KB); reads above are air,
  writes grow the array. Overlay caches are hard-capped.
- **Benchmark harness**: `examples/bench.rs`
  (`cargo run --release --example bench`).

## Benchmark (release, 4-core build VM, best of 3, fresh coords)

| Metric | v0.5.0 | v0.5.1 |
|---|---|---|
| Chunk generation, single-thread | 14.44 ms/chunk | ~3.4 ms/chunk |
| Chunk generation, parallel x100 | 7.98 ms/chunk | ~2.1 ms/chunk |
| LevelChunk packet encode | 2.16 ms/chunk | ~0.15 ms/chunk |
| Join burst, 137 chunks (gen+structures+encode) | 1633 ms | ~286 ms |
| 200-mob tick, parallel (single) | 0.140 (0.252) ms | ~0.13 (~0.25) ms |
| Cached chunk blocks | 393 KB | ~131 KB typical |
| RSS after warmup | ~12 MB | ~13 MB |

Phone numbers will differ; please test the APK on a real client.

## Verified

- `cargo test --release`: 95 lib tests + 1 integration test
  passed, 0 failed, 2 ignored.
- gophertunnel (real protocol-766 client) joined the Linux build:
  chunks, mobs, chat and `/list` OK, **0 decode errors**
  (`DONE OK`).
- Candidate build: please test on a real phone client (APK).

## Artifacts

- `velors.apk` — Android arm64 launcher (installs as update over
  previous velors/PocketRust; versionName 0.5.1)
- `velors.exe` — Windows x86-64
- `velors-linux-x86_64` — Linux x86-64

## Honest limits

Generation is vanilla-like, not byte-for-byte Mojang. No Xbox
auth/encryption (`online-mode=true` only warns), no full world
persistence yet (autosave is a snapshot file; terrain is
deterministic from the seed, block edits are not persisted),
datapack/resource-pack/behavior-pack loading is scanned but not
executed yet, weather changes do not send a client visual update
yet, villager trading and dragon fight partial. Single simulation
tick thread (no Folia-style region threading), no entity activation
ranges yet.

Plugins: subprocess plugins (Python/PHP/Go) are desktop-only — there
is no interpreter inside the Android APK and Android restricts exec;
they are reported as failed to load there and the server keeps
running. Native Rust plugins are trusted, per-platform builds,
share the server address space (a segfault kills velors), and cannot
hot-reload (restart to unload). No WASM transport yet, no
Bukkit/PocketMine plugin compatibility, no custom
blocks/items/entities, no packet-level events or forms API yet.
