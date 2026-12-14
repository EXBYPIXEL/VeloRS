<p align="center">
  <img src="assets/logo.png" alt="velors" width="640"/>
</p>

# velors

Fast, multithreaded Minecraft **Bedrock** server software in Rust —
PaperMC/PocketMine-style behaviour, Pumpkin-style console, targeting
Minecraft **1.21.50 (protocol 766)**, RakNet 11, offline mode.

> Formerly "PocketRust". The library crate (`pocketrust`) and the Android
> package id (`com.pocketrust.server`) keep their old names internally so
> existing tests keep compiling and the APK installs as an update; every
> user-visible name — binary, app label, server name, MOTD — is **velors**.

## Showcase

<p align="center">
  <img src="assets/3.png" width="720" alt="velors Showcase"/>
</p>

| Chunk generation | Mob AI | Multithreading |
|---|---|---|
| <img src="assets/01-chunk-generation.gif" width="260"/> | <img src="assets/02-mob-ai.gif" width="260"/> | <img src="assets/03-multithreading.gif" width="260"/> |
| **Easy setup** | **Plugin API** | **PocketMine compat** |
| <img src="assets/04-easy-setup.gif" width="260"/> | <img src="assets/05-plugin-api.gif" width="260"/> | <img src="assets/06-pocketmine-compat.gif" width="260"/> |

<p align="center">
  <img src="assets/1.png" width="420" alt="velors screenshot 1"/>
  <img src="assets/2.png" width="420" alt="velors screenshot 2"/>
</p>

## Console

Desktop runs a Pumpkin-style live console: ASCII banner, then log lines as

```
2026-12-14 15:42:01  INFO main ThreadId(01) velors::main: velors 0.3.0 listening on UDP 0.0.0.0:19132
```

timestamp (local time) + coloured level + thread name/id + module.
The prompt uses rustyline: tab-completion over all command names, grey
hints, highlighted command word, history in `.velors_history`.
Console commands: `help`, `list`, `say <message>`, `version`, `stop`
(Ctrl-C also stops gracefully). In-game command names complete in the
prompt but are pass-through only for now (no console command queue in the
server core yet) — the console says so instead of faking execution.
With stdin piped (hosting panel), it falls back to a simple line console.
Disable colours with `NO_COLOR=1`.

Android shows the same formatted lines (timestamp, level, thread, module)
in the in-app live log.

## Architecture
- **tokio** async UDP/RakNet networking (demux by address, bounded per-session queues)
- Dedicated **20 TPS tick thread** for game logic
- **rayon** parallel chunk generation + parallel mob AI
- DashMap sharded chunk cache + edited-block overlay per dimension
- Immutable registries: 1,253 blocks, 15,162 block states, 1,789 items

See [ARCHITECTURE.md](ARCHITECTURE.md).

## Modules (`src/`)
`codec` protocol primitives · `config` · `registry` · `raknet` ·
`packets` (766) · `worldgen` (overworld) · `dimensions` (nether/end/portals) ·
`structures` (real vanilla templates) · `entities` (23 mobs + AI) ·
`inventory` (incl. creative) · `commands` (87) · `player` · `server` (core) ·
console/logging in `lib.rs` (`console` module) + `main.rs` (rustyline prompt)

## Build
```sh
cargo build --release            # Linux binary: target/release/velors
bash scripts/build-linux.sh      # dist/velors-linux-x86_64
bash scripts/build-windows.sh    # dist/velors.exe (mingw)
bash scripts/build-apk.sh        # dist/velors.apk (arm64, Android launcher app)
cargo test --release             # unit + UDP join integration tests
```

## Run
Desktop: `./velors [port]` (default UDP 19132). Android: install the APK, tap
"شروع سرور", join from Minecraft via Play → Servers → Add Server.

Configuration via environment: `VELORS_PORT`, `VELORS_SEED`,
`VELORS_THREADS`, `VELORS_NAME`, `VELORS_MOTD`
(legacy `POCKETRUST_*` names still work as fallback).

## Status / honest limits
Candidate build: verified by unit tests + simulated UDP join; real-client
verdict is the ground truth. World generation is vanilla-like, not
byte-for-byte Mojang. No Xbox auth/encryption, no persistence yet,
villager trading and dragon fight partial. Console `say` is logged only
until a console command queue lands in the server core.

## License
MIT — see [LICENSE](LICENSE).
