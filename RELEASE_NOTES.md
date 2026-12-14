# velors v0.4.0

Fast, multithreaded Minecraft Bedrock 1.21.50 (protocol 766) server in Rust.

## Phase A: structure & configuration
- On startup velors creates its data-directory layout — `plugins/`, `datapacks/`, `resource_packs/`, `behavior_packs/`, `worlds/`, `config/`, `logs/`, `players/`, `crash-reports/` — each with a README explaining its use. On Android this lives in app-private storage (`getFilesDir()`); on desktop it is the current directory or `--data-dir <path>`.
- `server.properties` is generated with **95 commented properties**: identity/access, world (seed, level-type vanilla/flat/void, view/simulation distance, tick rate, spawn protection, world size), modular toggles, gameplay, network (port, bind IP, MTU, compression, session timeout, chunk budgets), per-subsystem threads (worker/network/chunk-generation/entity) and storage/logging.
- Modular toggles are wired into the real systems: generation off = flat world (void with `level-type=void`), structures/caves/ores/trees/decoration off removes that generation stage, mob-AI off freezes mobs, spawning off stops natural spawns, lighting off = full daylight for spawn logic, weather off locks clear weather, autosave writes `worlds/<level-name>/level-snapshot.txt`, nether/end off generates void dimension chunks, pack folders are scanned (runtime loading is a later phase).
- Gameplay toggles: gamemode/difficulty, PvP (newly implemented player-vs-player damage), hunger, fall/fire/drowning/freeze damage, gamerule-backed switches, spawn animals/monsters/NPCs, natural-spawn interval and mob-cap multiplier, weather cycle (newly implemented), chat, allow-cheats, allow-flight, entity visibility distance, item despawn time.
- `/reload` in game and `reload` in the console re-read `server.properties`, `whitelist.txt`, `ops.txt` and `banned-players.txt`, rescan pack folders, flush the chunk cache and apply changes live; restart-only properties are reported by name.
- Log file (`logs/latest.log`), per-player data files (`players/<name>.txt`), crash reports on panic, log-level filtering.

## Fixes
- GameRulesChanged int values were written as LE u32 instead of varuint (gophertunnel decode error); fixed.

## Verified
- `cargo test --release`: 92 lib tests + 1 join integration test, 0 failures (includes new config roundtrip/layout and generation-toggle tests).
- gophertunnel (protocol 766) join: 137 chunks, `/list`, `/reload`, `/gamerule`, chat — 0 decode errors. Candidate build: please test on a real phone client.

## Artifacts
- `velors.apk` — Android arm64 launcher (installs as update over previous velors/PocketRust)
- `velors.exe` — Windows x86-64
- `velors-linux-x86_64` — Linux x86-64

## Honest limits
Generation is vanilla-like, not byte-for-byte Mojang. No Xbox auth/encryption (`online-mode=true` only warns), no full world persistence yet (autosave is a snapshot file; terrain is deterministic from the seed, block edits are not persisted), plugin/datapack/pack loading is scanned but not executed yet, weather changes do not send a client visual update yet, villager trading and dragon fight partial.
