# velors v0.5.0

Fast, multithreaded Minecraft Bedrock 1.21.50 (protocol 766) server in Rust.

## Phase B: Plugin API (Rust / Python / Go / PHP)

- **One API, two transports, identical JSON payloads.** Rust (recommended): native cdylib, versioned C ABI v1, type-safe typed events (`sdk/rust`, `export_plugin!`). Python/Go/PHP: subprocess JSON-RPC over stdio with real interpreters/binaries (`sdk/python/velors.py`, `sdk/go`, `sdk/php/Velors.php`), crash-isolated and hot-reloadable. Minimal boilerplate in every language: `@on`/`@command` (Python), `velors.On`/`velors.Command` (Go), `#[On]`/`#[Command]` (PHP), trait + `EventSpec` (Rust).
- **Core**: `velors-plugin.toml` manifest, dependency-ordered load/enable/disable/reload, before (cancellable/mutable, priority `lowest->monitor`, `ignore_cancelled`) / after events — `player.pre_login`, `player.join`, `player.quit`, `player.chat`, `player.command`, `block.break`, `block.place`, `entity.spawn`, `entity.damage`, `entity.death`, `player.death`, `player.respawn`, `inventory.click`, custom events. Plugin commands advertised in AvailableCommands with permission checks, tick/async scheduler (per-plugin owned), permission nodes with persisted grants, priority services registry, per-plugin `config.toml` + `data/` + persisted KV, tagged plugin logger. `/plugins [list|info|enable|disable|reload]` in-game and in the console.
- **Examples**: `examples/plugins/hello-{python,go,php,rust}/` — join greeting, `ping`->`pong` chat trigger, diamond-ore break protection (cancel demo), `/hello` command with KV counter, minute scheduler broadcast.
- **Docs**: `docs/PLUGINS.md` reference, per-language tutorials in `docs/tutorials/`, `docs/CONFIGURATION.md` (all 95 `server.properties` keys), architecture notes in `ARCHITECTURE.md`, design research in `docs/PLUGIN_API_DESIGN.md`.
- Handler safety: subprocess deadline (default 250 ms), 3 strikes auto-disable; world-mutating host calls queue and apply after dispatch. Nested host calls (e.g. a service call back into the same plugin) dispatch reentrantly — no deadlock.

## Benchmark (release, build VM)

`cargo test --release bench_dispatch -- --ignored --nocapture`

- `has_listeners` (no listener): **3 ns/op**
- `fire_before` (no listener): **137 ns/op**
- `fire_before` with a real Python subprocess handler (full round-trip): **avg 62.0 us, p95 75.6 us**
- Native Rust handler (direct C ABI call + typed parse + host call): **avg 5.3 us, p95 5.0 us**

Payloads are JSON in API 0.1 (not zero-copy); hooks check `has_listeners` before building payloads on hot paths.

## Verified

- `cargo test --lib`: 95 passed, 0 failed (includes plugin lifecycle/priority/cancel/command/service/scheduler/reload integration test with a real Python subprocess plugin).
- gophertunnel (protocol 766), 0 decode errors, with each example plugin enabled in turn — hello-python, hello-rust (native cdylib), hello-go (subprocess binary): join greeting, `ping`->`pong`, `/hello`, `/plugins`, `/setblock` diamond ore + break attempt cancelled with protection message, `/list`.
- PHP SDK/example written to the same protocol but **not executed** here (no PHP on the build VM) — please test with PHP 8+.
- Candidate build: please test on a real phone client (APK).

## Artifacts

- `velors.apk` — Android arm64 launcher (installs as update over previous velors/PocketRust)
- `velors.exe` — Windows x86-64
- `velors-linux-x86_64` — Linux x86-64

## Honest limits

Generation is vanilla-like, not byte-for-byte Mojang. No Xbox auth/encryption (`online-mode=true` only warns), no full world persistence yet (autosave is a snapshot file; terrain is deterministic from the seed, block edits are not persisted), datapack/resource-pack/behavior-pack loading is scanned but not executed yet, weather changes do not send a client visual update yet, villager trading and dragon fight partial.

Plugins: subprocess plugins (Python/PHP/Go) are desktop-only — there is no interpreter inside the Android APK and Android restricts exec; they are reported as failed to load there and the server keeps running. Native Rust plugins are trusted, per-platform builds, share the server address space (a segfault kills velors), and cannot hot-reload (restart to unload). No WASM transport yet (wasmtime Android risk — see design doc), no Bukkit/PocketMine plugin compatibility, no custom blocks/items/entities, no packet-level events or forms API yet; `inventory.click` payload is opaque in API 0.1 and mob-on-mob before-damage inside the mob tick is not fired.
