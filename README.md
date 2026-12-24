<p align="center">
  <img src="assets/logo.png" alt="VeloRS" width="640"/>
</p>

<h1 align="center">VELORS</h1>

<p align="center">
  <b>A Minecraft: Bedrock Edition server software, written in Rust.</b><br/>
  Multithreaded networking, vanilla-like world generation, mob AI and a live console — targeting Minecraft 1.21.50 (protocol 766), RakNet 11, offline mode.
</p>

<p align="center">
  🌐 Website: <a href="https://velors.ir">velors.ir</a> (coming soon — the site goes live when velors is complete)
</p>

<p align="center">
  <img src="assets/3.png" width="720" alt="VeloRS Showcase"/>
</p>

<p align="center">
  <a href="https://github.com/EXBYPIXEL/VeloRS">
    <picture>
      <source
        media="(prefers-color-scheme: dark)"
        srcset="https://shieldcn.dev/group/github/EXBYPIXEL/VeloRS/stars+github/EXBYPIXEL/VeloRS/license+github/EXBYPIXEL/VeloRS/contributors+github/EXBYPIXEL/VeloRS/last-commit.svg?variant=branded&size=xs"
      />
      <img
        alt="VeloRS Stats"
        src="https://shieldcn.dev/group/github/EXBYPIXEL/VeloRS/stars+github/EXBYPIXEL/VeloRS/license+github/EXBYPIXEL/VeloRS/contributors+github/EXBYPIXEL/VeloRS/last-commit.svg?variant=branded&size=xs&mode=light"
      />
    </picture>
  </a>
</p>
<p align="center"><a href="https://github.com/EXBYPIXEL/VeloRS"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/Built%20with-Rust-orange.svg?variant=branded&size=xs&logo=rust" /><img alt="Built with Rust" src="https://shieldcn.dev/badge/Built%20with-Rust-orange.svg?variant=branded&size=xs&mode=light&logo=rust" /></picture></a>
  <a href="https://discord.gg/YOUR_INVITE"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/Discord-Join%20Chat-5865F2.svg?variant=branded&size=xs&logo=discord" /><img alt="Discord" src="https://shieldcn.dev/badge/Discord-Join%20Chat-5865F2.svg?variant=branded&size=xs&mode=light&logo=discord" /></picture></a>
  <a href="https://github.com/EXBYPIXEL/VeloRS/discussions"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/GitHub-Join%20Discussions-8B5CF6.svg?variant=branded&size=xs&logo=github" /><img alt="GitHub Discussions" src="https://shieldcn.dev/badge/GitHub-Join%20Discussions-8B5CF6.svg?variant=branded&size=xs&mode=light&logo=github" /></picture></a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/-Networking-1c2130?style=flat-square&logo=cloudflare&logoColor=e07a3f" alt="Networking"/>
  <img src="https://img.shields.io/badge/-Async%20%2F%20Tokio-1c2130?style=flat-square&logo=rust&logoColor=f2b134" alt="Async"/>
  <img src="https://img.shields.io/badge/-ECS%20World-1c2130?style=flat-square&logo=databricks&logoColor=4fbf71" alt="ECS"/>
  <img src="https://img.shields.io/badge/-Multi--Protocol-1c2130?style=flat-square&logo=protocols.io&logoColor=3f7de0" alt="Multi-protocol"/>
  <img src="https://img.shields.io/badge/-LevelDB%20Storage-1c2130?style=flat-square&logo=leveldb&logoColor=e07a3f" alt="LevelDB"/>
  <img src="https://img.shields.io/badge/-Plugin%20API-1c2130?style=flat-square&logo=plug&logoColor=f2b134" alt="Plugin API"/>
</p>

<br/>

<div align="center">

<img src="assets/01-chunk-generation.gif" width="720" alt="Fast chunk generation"/>

<p align="center">
  <img src="assets/1.png" width="720" alt="VeloRS Showcase"/>
</p>

<br/><br/>

---

<br/>

<img src="assets/02-mob-ai.gif" width="720" alt="Vanilla-accurate mob AI"/>

<p align="center">
  <img src="assets/2.png" width="720" alt="VeloRS Showcase"/>
</p>
</div>

<br/>

## Table of Contents

- [Overview](#overview)
- [Why VeloRS](#why-velors)
- [Project Goals](#project-goals)
- [Core Design Principles](#core-design-principles)
- [Features](#features)
- [Architecture Overview](#architecture-overview)
  - [Networking & RakNet](#networking--raknet)
  - [Protocol Layer & Multi-Version Support](#protocol-layer--multi-version-support)
  - [World Engine](#world-engine)
  - [Entity System](#entity-system)
  - [Physics](#physics)
  - [Mob AI](#mob-ai)
  - [Inventory & Transactions](#inventory--transactions)
  - [Commands](#commands)
- [Configuration](#configuration)
- [Plugin API](#plugin-api)
- [PocketMine Compatibility Layer](#pocketmine-compatibility-layer)
- [Resource Packs & Behavior Packs](#resource-packs--behavior-packs)
- [Performance](#performance)
- [Project Structure](#project-structure)
- [Documentation](#documentation)
- [Roadmap](#roadmap)
- [Contributing](#contributing)
- [Support](#support)
- [FAQ](#faq)
- [License](#license)

---

## Overview

velors is a server software implementation for **Minecraft: Bedrock Edition 1.21.50 (protocol 766)**, written from the ground up in Rust. It implements the RakNet networking stack, world generation, entity simulation, and gameplay systems required to host a multiplayer world that real Bedrock clients can join, without depending on Mojang's server binaries.

The project is aimed at server operators who want predictable performance under load — including running the server from an Android phone with the bundled launcher app. velors is not a fork or a wrapper around an existing project — the networking stack, world engine, and entity system are independent implementations built specifically for this codebase, with PaperMC/PocketMine behaviour and modern server architecture as reference. (That describes the velors core; this experimental tree additionally
includes upstream crates under `crates/` — exactly which ones, and
which are actually wired in, is audited in
[PROVENANCE.md](PROVENANCE.md) and attributed in
[NOTICE.md](NOTICE.md).)

**velors — experimental tree (2026-12-16), not a release.**
This is a separate experimental line built on the velors Bedrock core
(1.21.50 / protocol 766, RakNet 11, offline mode); the velors 0.7.x
history below and in [CHANGELOG.md](CHANGELOG.md) is its lineage, not
a claim that this tree is phone-verified. It has **not** replaced
velors 0.7.2, is not pushed/released, and must not be described as
complete, fixed, or vanilla. The internal verification checklist
still stands at **158 rows, 0 closed** — a row closes only on a real
phone test, so nothing in this tree is phone-proven yet.

Honest status at this snapshot:

- An earlier candidate APK sent for phone test (built 2026-12-15
  14:24 UTC) failed on the real phone: black screen moments before a
  broken packet. A later test candidate was sent after that, with no
  phone verdict recorded yet; the `dist/` APK is that candidate's
  build and is stale against current source, so it does not prove
  current source either.
- Current source contains a session-layer heavy-packet gate (heavy
  join packets held until at least 4 s after `PLAYER_SPAWN` was
  actually sent and at least 4 s after the previous heavy packet was
  actually sent). Internal measurements of a gate are not a phone
  verdict: current source is not phone-verified (see
  [docs/QA_JOIN.md](docs/QA_JOIN.md) and
  [docs/BROKEN_PACKET.md](docs/BROKEN_PACKET.md)).
- Provenance is audited file by file in
  [PROVENANCE.md](PROVENANCE.md). As of 2026-12-16T03:03Z,
  re-verified unchanged at 03:06:52Z, 03:07:08Z, 03:32:28Z,
  03:32:53Z and again in this docs lane at 03:55:58Z: `crates/`
  holds **392,578 lines of Rust in 933 files** (`*.rs` physical
  lines, generated `target/` output excluded) — 365,736 in the
  vendored upstream class and 26,842 in hand-written/mixed
  adaptation shims that keep upstream names and contain documented
  stubs; the shims are never counted as upstream code. All 17 code
  crates are in the server dependency graph (335,108 lines via the
  7 direct root dependencies, 57,470 transitive-only); the one
  remaining crate directory is asset-only. Earlier figures that
  included generated build output (418,144 / 391,302 / 360,674) are
  superseded and must not be quoted. Line counts say nothing about
  live behaviour, vanilla parity, or phone verification.
  Wired into the graph is not the same as live: most
  gameplay calls in `src/entities.rs` / `src/villager.rs`
  remain behind `#[cfg(velors_gameplay)]`, which no
  default build sets, so the Bedrock fallback adapters still run
  there; un-gated direct calls exist for items/command/mod_api and
  the pure boat/minecart rules. The Bedrock server gameplay files
  under `src/` remain adapted/rewritten logic or velors core — no
  `src/*.rs` file is a verbatim upstream copy. Compile success is
  not vanilla behaviour and not phone verification. Licence and
  attribution for all of the above: [NOTICE.md](NOTICE.md); each
  crate carries its own LGPL `LICENSE`.
- Generation is vanilla-like, not byte-for-byte Mojang; gameplay
  parity with vanilla Bedrock is an ongoing effort. Known limits
  are listed in [RELEASE_NOTES.md](RELEASE_NOTES.md).

<div align="center">
<br/>
<img src="assets/04-easy-setup.gif" width="640" alt="Fast, easy setup"/>

<b>Download, configure, run. A working server in minutes.</b>
<br/><br/>
</div>

## Why VeloRS

Existing Bedrock server implementations sit at two ends of a spectrum. Interpreted-language servers (PHP, JavaScript) are approachable and have mature plugin ecosystems, but pay a real runtime cost per tick as world size and player count grow. Lower-level implementations in systems languages exist, but often trade away ergonomics for developers writing plugins or extending core behavior.

VeloRS's premise is that this doesn't have to be a trade-off:

- **Rust** gives us memory safety without a garbage collector, which matters for a workload that allocates heavily per tick (entities, packets, chunk data).
- **An async runtime (Tokio)** lets a single server process handle thousands of concurrent socket operations without a thread-per-connection model.
- **Parallel simulation** (rayon worker pools) keeps entity AI, physics, and chunk generation spread across cores instead of stalling one tick thread.
- **A clean modular layout** (codec, raknet, packets, worldgen, entities, inventory, commands, server) means each system can evolve without rewriting the rest.

None of this is presented as a replacement for existing projects in the ecosystem — VeloRS exists as an independent option for operators and developers who want these specific tradeoffs.

## Project Goals

| Goal | Description |
|---|---|
| **Correctness first** | Match vanilla Bedrock behavior for core mechanics (movement, combat, redstone-equivalent circuitry, container logic) before optimizing further. |
| **Predictable performance** | No unbounded per-tick allocations in hot paths; degrade gracefully under load rather than stall. |
| **Runs anywhere** | Android APK with launcher + live log, Windows exe, and Linux binary from the same codebase. |
| **Protocol exactness** | Byte-exact protocol 766 packets, regression-tested against a real gophertunnel client. |
| **Operability** | Config, logs, and metrics should be legible to someone running the server at 2 a.m., not just to the developers who wrote it. |

## Core Design Principles

1. **Data-oriented world state.** Registries (1,253 blocks, 15,162 block states, 1,789 items) are immutable and shared; chunk and entity state lives in sharded, typed storage. This is what makes parallel tick processing tractable.
2. **Explicit over implicit.** Systems declare what data they read and write. This is enforced at the scheduler level, which is what allows automatic parallelization of independent systems without manual locking.
3. **Protocol and simulation are decoupled.** Gameplay code works on internal state; the packets module converts it to exact protocol-766 wire format, and vice versa for input.
4. **Fail loud in development, fail safe in production.** Debug builds panic on invariant violations (e.g. an inventory transaction that doesn't balance). Release builds log and reject the offending operation instead of crashing the server.
5. **Honest limits.** Anything not implemented yet says so clearly (in-game and in the docs) instead of pretending to work.

## Features

| Category | Feature | Notes |
|---|---|---|
| Networking | RakNet-compatible transport | Custom implementation, UDP + reliability/ordering layer |
| Networking | Packet compression | zlib batch compression with threshold, MTU-aware splitting |
| Protocol | Exact protocol 766 | Minecraft 1.21.50, offline-mode login, gophertunnel-verified |
| World | Chunk-based world engine | On-demand parallel generation, edited-block overlay, 3 dimensions |
| World | Vanilla-like generation | 64 overworld biomes, 278 real vanilla structure templates, caves, ores |
| Entities | Parallel entity system | 30 mob types, goal-priority AI, spawn equipment, budgeted A* pathfinding |
| Physics | AABB collision & tick-based movement | Shared model for players, mobs, and projectiles |
| AI | Goal-based mob AI | Vanilla behaviours: creeper fuse, enderman stare, witch potions, piglin barter |
| Inventory | Transactional inventory system | Server-authoritative, matches Bedrock's transaction packets |
| Commands | 87 commands | Paper-style set with autocomplete, selectors, permission defaults |
| Console | Live console | Thread-tagged coloured log, tab-completion, command hints |
| Mobile | Android launcher app | Start/stop, live in-app log, copy/share log, join from the same phone |
| Content | Full registries | 1,253 blocks / 15,162 states / 1,789 items, creative inventory |
| Ops | Simple configuration | Sensible defaults, offline mode, UDP 19132 |

## Architecture Overview

velors is organized as clean modules in one crate. Each module has one job — the world/entity simulation, for instance, has no knowledge of sockets or packet framing.

### What VeloRS Supports Today

<table>
<tr>
<td width="72" align="center"><img src="https://img.shields.io/badge/-net-1c2130?style=flat-square&logo=cloudflare&logoColor=e07a3f" alt=""/></td>
<td><b>Networking</b><br/>Custom RakNet transport over UDP — handshake, reliability/ordering channels, MTU-aware datagram splitting, ack/retransmission. See <a href="#networking--raknet">Networking &amp; RakNet</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-proto-1c2130?style=flat-square&logo=protocols.io&logoColor=3f7de0" alt=""/></td>
<td><b>Protocol 766</b><br/>Byte-exact Minecraft 1.21.50 packets, verified with a real gophertunnel client (zero decode errors on join). See <a href="#protocol-layer--multi-version-architecture">Protocol Layer</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-world-1c2130?style=flat-square&logo=leveldb&logoColor=e07a3f" alt=""/></td>
<td><b>World Engine</b><br/>Vanilla-like noise generation with 64 overworld biomes, 278 real structure templates, caves, ores, nether and end. See <a href="#world-engine">World Engine</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-ecs-1c2130?style=flat-square&logo=databricks&logoColor=4fbf71" alt=""/></td>
<td><b>Entity System</b><br/>30 mob types with goal-priority AI, vanilla spawn equipment and budgeted A* pathfinding, ticked in parallel. See <a href="#entity-system">Entity System</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-ai-1c2130?style=flat-square&logo=googlebard&logoColor=f2b134" alt=""/></td>
<td><b>Physics &amp; Mob AI</b><br/>Shared AABB collision path for players/mobs/projectiles; vanilla movement speeds, gravity and knockback. See <a href="#physics">Physics</a> &amp; <a href="#mob-ai">Mob AI</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-inv-1c2130?style=flat-square&logo=archive&logoColor=3f7de0" alt=""/></td>
<td><b>Inventory &amp; Transactions</b><br/>Server-authoritative transaction validation, matching Bedrock's own inventory transaction protocol. See <a href="#inventory--transactions">Inventory</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-cmd-1c2130?style=flat-square&logo=gnubash&logoColor=e07a3f" alt=""/></td>
<td><b>Commands</b><br/>87 Paper-style commands with autocomplete, selectors and permission defaults. See <a href="#commands">Commands</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-plugin-1c2130?style=flat-square&logo=plug&logoColor=f2b134" alt=""/></td>
<td><b>Console</b><br/>Live console: thread-tagged coloured logs, tab-completion and command hints, mirrored in the Android app. See <a href="#plugin-api">Plugin API</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-pack-1c2130?style=flat-square&logo=box&logoColor=4fbf71" alt=""/></td>
<td><b>Dimensions &amp; Portals</b><br/>Nether and end with working portals, fortresses, bastions, end cities and chorus islands. See <a href="#resource-packs--behavior-packs">Resource Packs</a>.</td>
</tr>
</table>

<div align="center">
<svg width="680" height="380" viewBox="0 0 680 380" xmlns="http://www.w3.org/2000/svg">
  <defs>
    <linearGradient id="layerA" x1="0" y1="0" x2="1" y2="0">
      <stop offset="0%" stop-color="#e07a3f"/><stop offset="100%" stop-color="#f2b134"/>
    </linearGradient>
  </defs>
  <rect width="680" height="380" fill="#0f1115" rx="10"/>
  <text x="20" y="30" fill="#f4f4f5" font-family="Consolas, monospace" font-size="14" font-weight="700">velors modules — layer diagram</text>

  <rect x="20" y="50" width="640" height="50" rx="6" fill="#1c2130" stroke="#e07a3f" stroke-width="1.5"/>
  <text x="35" y="80" fill="#f4f4f5" font-family="Consolas, monospace" font-size="13">raknet.rs — RakNet transport, reliability, splitting, compression</text>

  <rect x="20" y="112" width="640" height="50" rx="6" fill="#1c2130" stroke="#f2b134" stroke-width="1.5"/>
  <text x="35" y="142" fill="#f4f4f5" font-family="Consolas, monospace" font-size="13">packets.rs — exact protocol 766 packet definitions</text>

  <rect x="20" y="174" width="300" height="50" rx="6" fill="#1c2130" stroke="#4fbf71" stroke-width="1.5"/>
  <text x="35" y="204" fill="#f4f4f5" font-family="Consolas, monospace" font-size="12">worldgen.rs — biomes, terrain, caves</text>

  <rect x="360" y="174" width="300" height="50" rx="6" fill="#1c2130" stroke="#4fbf71" stroke-width="1.5"/>
  <text x="375" y="204" fill="#f4f4f5" font-family="Consolas, monospace" font-size="12">entities.rs — mobs, physics, AI</text>

  <rect x="20" y="236" width="300" height="50" rx="6" fill="#1c2130" stroke="#3f7de0" stroke-width="1.5"/>
  <text x="35" y="266" fill="#f4f4f5" font-family="Consolas, monospace" font-size="12">inventory.rs — items, creative menu</text>

  <rect x="360" y="236" width="300" height="50" rx="6" fill="#1c2130" stroke="#3f7de0" stroke-width="1.5"/>
  <text x="375" y="266" fill="#f4f4f5" font-family="Consolas, monospace" font-size="12">commands.rs — 87 commands</text>

  <rect x="20" y="298" width="640" height="50" rx="6" fill="#1c2130" stroke="url(#layerA)" stroke-width="1.5"/>
  <text x="35" y="328" fill="#f4f4f5" font-family="Consolas, monospace" font-size="13">server.rs — sessions, tick loop, console</text>

  <line x1="340" y1="100" x2="340" y2="112" stroke="#4a4f5a"/>
  <line x1="340" y1="162" x2="340" y2="174" stroke="#4a4f5a"/>
  <line x1="340" y1="286" x2="340" y2="298" stroke="#4a4f5a"/>
</svg>
</div>

### Networking & RakNet

Bedrock Edition clients speak RakNet over UDP rather than Java Edition's raw TCP framing. `raknet.rs` implements the pieces of RakNet actually used by Bedrock clients: unconnected handshake, the reliability layer (ordered and reliable-ordered channels), datagram splitting/reassembly for packets larger than the MTU, and acknowledgement/retransmission.

Networking runs on Tokio with bounded, never-drop session queues and send pacing, so a join burst of hundreds of chunk datagrams cannot overflow a phone's UDP buffers.

### Protocol Layer & Multi-Version Architecture

velors targets **Minecraft 1.21.50, protocol 766** exactly. `packets.rs` encodes every packet byte-exact for that protocol — including the details real clients are strict about (creative-content shield data, mob-effect layout, feet-based entity positions). A gophertunnel client harness in `tools/gophertest` joins the server in tests and must report zero decode errors.

Login is offline-mode: real clients join with their username, UUID and skin from the login token.

### World Engine

World generation follows the vanilla approach: 5-noise climate (temperature, humidity, continentalness, erosion, weirdness) with domain warp, a continental spline from deep ocean to inland, relief peaks, rivers and beaches, then biome surface rules and placed features. 64 overworld biomes, 5 nether biomes and end islands are generated on demand in parallel (rayon), with 278 real vanilla structure templates — villages, igloos, outposts, shipwrecks, bastions, end cities, ancient cities and more.

Edited blocks live in a per-dimension overlay, so breaking and placing works everywhere and new joiners see the edits. Persistence across restarts is not implemented yet and is stated honestly in the release notes.

### Entity System

30 mob types ship with goal-priority AI: passive animals, villagers, squid and fish; hostiles like zombie, husk, drowned, skeleton, stray, wither skeleton, spider, creeper, witch, slime, magma cube, blaze, ghast, piglin, hoglin, zombified piglin, pillager and shulker — each with its vanilla behaviour (creeper fuse and explosion, enderman stare-aggro and teleport, witch potion throwing, piglin gold-armour neutrality and bartering, hazard avoidance so mobs do not walk into lava or deep water). Mobs spawn with vanilla equipment chances (skeleton bows, zombie armour/swords, piglin gold gear, pillager crossbows) sent via MobEquipment/MobArmourEquipment. Natural spawning follows vanilla caps and light/biome/dimension rules (hostiles only at light 0, husks in deserts, strays in snow, drowned in night water). See [docs/MOB_AI.md](docs/MOB_AI.md).

World features are validated against vanilla survival rules before a chunk ships — plants need valid soil and support, seagrass/kelp/coral only underwater, cactus and sugarcane follow their placement rules, snow layers cover snowy biomes, and nothing floats: an automated audit over six biome regions reports zero violations (`examples/qa_scan.rs`).

### Physics

Movement and collision use axis-aligned bounding boxes against the block collision mesh, evaluated once per tick. Vanilla constants are used throughout: gravity, drag, jump velocity, walk/sprint/sneak/fly speeds and knockback. The same collision code path serves players, mobs and projectiles.

### Mob AI

Mob behaviour is a prioritized goal system per entity type (flee, attack, wander, look-at-player, and species-specific goals). Pathfinding uses A* over the block graph with a per-tick budget, and AI ticks run in parallel across cores, so many mobs pathing at once does not spike tick time.

### Inventory & Transactions

Inventory is server-authoritative and follows Bedrock's own transaction protocol: creative-menu picks, cursor handling, hotbar selection, item use (food, bow, ender pearl, potions, fishing, flint & steel, bone meal), armour and durability all round-trip through ItemStackRequest/Response exactly as the client expects.

### Commands

87 commands are registered with client autocomplete, selectors (`@s/@p/@a/@e/@r` with arguments), aliases and Paper-style permission defaults: gamemode, give, tp, time, weather, effect, enchant, fill, clone, setblock, summon, locate, scoreboard, bossbar, title, playsound and more. Commands that are only partial say so in `/help <command>`; unsupported ones return a clear error instead of pretending.

## Configuration

velors runs with sensible defaults out of the box: UDP **19132**, offline mode, view distance negotiated with the client. On Android, the launcher app shows the live log, server address and start/stop controls; on desktop, the live console accepts commands with tab-completion.

On first startup velors creates its data-directory layout (current directory on desktop, app-private storage on Android), each folder with a README explaining its use:

```
plugins/  datapacks/  resource_packs/  behavior_packs/
worlds/   config/     logs/            players/     crash-reports/
server.properties   whitelist.txt   ops.txt   banned-players.txt   banned-ips.txt
```

**Access is secure by default:** joining players are plain members — no creative, no operator commands. Only players listed in `ops.txt` are operators; grant the first one from the server console with `op <player>` (or edit `ops.txt` and run `reload`). The console also manages `deop`, `whitelist on|off|add|remove|list`, `ban`/`pardon` and `ban-ip`/`pardon-ip`, and every change is persisted to those files immediately. `op-all-players=true` exists as an explicit opt-in for a private server only. Note logins are offline (no Xbox Live authentication yet), so on a public server also consider `white-list=true` — anyone can join under any name.

`server.properties` is generated with **95 commented properties**: identity/access, world (seed, level-type vanilla/flat/void, view/simulation distance, tick rate), modular toggles (generation, structures, caves, ores, trees, decoration, mob AI, spawning, lighting, weather, autosave, entities, nether/end, pack scanning), gameplay (gamemode, difficulty, PvP, hunger, fall/fire/drowning/freeze damage, gamerule-backed switches, spawn categories), network (port, bind IP, MTU, compression, session timeout, chunk budgets), per-subsystem threads (worker/network/chunk-generation/entity) and storage/logging. The toggles are wired into the real systems — e.g. `generation-enabled=false` gives a flat world, `mob-ai-enabled=false` freezes mobs, `weather-enabled=false` locks clear weather. Edit the file and run `/reload` in game or `reload` in the console to apply changes live; properties that need a restart are reported by name.

| Platform | Artifact |
|---|---|
| Android (arm64) | `velors.apk` — launcher app with live log |
| Windows x86-64 | `velors.exe` |
| Linux x86-64 | `velors-linux-x86_64` |

## Plugin API

<div align="center">
<img src="assets/05-plugin-api.gif" width="640" alt="Powerful plugin API"/>

<b>A plugin API built for real development — powerful and complete.</b>
<br/><br/>
</div>

The plugin API is **live in v0.5.0**: write plugins in **Rust (recommended, native cdylib, type-safe typed events), Python, Go or PHP** (subprocess JSON-RPC, real interpreters, hot-reloadable) with the same few-lines surface — register an event handler or a command, no boilerplate. Before (cancellable/mutable, priority-ordered) and after events for join/quit/chat/command/block break/place/entity spawn/damage/death/player death/respawn/inventory click, plugin commands in AvailableCommands, tick/async scheduler, permission nodes, services, per-plugin config/data/KV. Manage with `/plugins` in-game or in the console. Measured dispatch: ~3 ns with no listener, ~62 µs per Python handler, ~5 µs per native Rust handler.

Start here: [docs/PLUGINS.md](docs/PLUGINS.md) · tutorials [Python](docs/tutorials/plugin-python.md) / [Go](docs/tutorials/plugin-go.md) / [PHP](docs/tutorials/plugin-php.md) / [Rust](docs/tutorials/plugin-rust.md) · examples in `examples/plugins/hello-{python,go,php,rust}/`. Honest limits: subprocess plugins are desktop-only (no interpreter in the Android APK), native plugins are trusted per-platform builds without hot reload, and there is no Bukkit/PocketMine plugin compatibility.

## PocketMine Compatibility Layer

<div align="center">
<img src="assets/06-pocketmine-compat.gif" width="640" alt="PocketMine plugin compatibility"/>

<b>Bring your PocketMine plugins straight to VeloRS.</b>
<br/><br/>
</div>

velors follows PocketMine-MP and PaperMC behaviour where it matters to players and operators — movement feel, inventory transactions, command names and permission defaults — so existing knowledge carries over. PHP plugins **are** executed (subprocess SDK, PocketMine-shaped `PluginBase` + `#[On]`/`#[Command]` attributes), but PocketMine `.phar` plugins themselves are not compatible — they target a different API; porting is a rewrite against the velors SDK, usually a small one.

## Resource Packs & Behavior Packs

Resource and behavior pack delivery is not implemented yet; `resource_packs/` and `behavior_packs/` folders are created and scanned at startup and on `/reload`, ready for the pack phase. The full vanilla registries (blocks, items, biomes, entity identifiers) are embedded, so clients join with correct names, states and creative inventory without extra packs.

## Performance

<div align="center">
<img src="assets/03-multithreading.gif" width="640" alt="Full multithreading"/>

<b>Multithreaded from top to bottom — every module, every tick.</b>
<br/><br/>
</div>

Performance work in velors is organized around avoiding two failure modes common in Bedrock server software: unbounded per-tick allocation, and single-threaded world ticking that doesn't scale with core count.

Concretely:

- Tokio async UDP networking with per-session queues that never silently drop game packets.
- Chunk generation and mob AI run on rayon worker pools; a dedicated 20 TPS tick thread owns game state.
- Measured on the 4-core build VM (v0.5.1, `cargo run --release --example bench`, best of 3): chunk generation ~3.4 ms/chunk single-threaded, ~2.1 ms/chunk parallel; LevelChunk packet encode ~0.15 ms/chunk; a 137-chunk join burst (generate + structures + encode) ~0.29 s; 200-mob tick ~0.13 ms parallel. Cached chunk blocks ~131 KB typical. Plugin event dispatch: ~3 ns with no listener subscribed, ~62 µs average per Python subprocess handler, ~5 µs per native Rust handler. Phone numbers will differ and are reported honestly.
- How this architecture compares with Paper/Folia, Pumpkin, PocketMine-MP, BDS, PowerNukkitX and LeviLamina/Endstone — including where velors is behind — is documented in [docs/ARCHITECTURE_COMPARISON.md](docs/ARCHITECTURE_COMPARISON.md).

## Project Structure

```
velors/
├── src/
│   ├── codec.rs       # varint / NBT / binary primitives
│   ├── raknet.rs      # RakNet transport, reliability, splitting
│   ├── packets.rs     # exact protocol 766 packets
│   ├── registry.rs    # 1,253 blocks / 15,162 states / 1,789 items
│   ├── worldgen.rs    # climate, biomes, terrain, caves, ores
│   ├── vanilla_noise.rs / density.rs / biome_params.rs # vanilla noise + density
│   ├── containers.rs / crafting.rs / items.rs / gameplay.rs # gameplay systems
│   ├── jigsaw.rs    # structure assembly
│   ├── structures.rs  # 278 real vanilla templates
│   ├── dimensions.rs  # nether, end, portals
│   ├── entities.rs    # 30 mobs, AI, equipment, physics, pathfinding
│   ├── inventory.rs   # transactions, creative menu, item use
│   ├── commands.rs    # 87 commands
│   ├── player.rs      # player state, movement validation
│   ├── server.rs      # sessions, tick loop, console
│   ├── plugins.rs     # plugin API: EventBus, scheduler, transports
│   ├── velors_adapter.rs # glue to the wired vendored crates (see PROVENANCE.md)
│   ├── lib.rs         # Android JNI bridge
│   └── main.rs        # desktop entrypoint
├── crates/            # vendored upstream crates + adaptation shims (PROVENANCE.md tiers)
├── data/              # embedded registries & templates (base64 text)
├── android/           # launcher app (live log, start/stop)
├── scripts/           # build-apk / build-windows / build-linux
├── sdk/               # plugin SDKs: rust / python / go / php
├── examples/plugins/  # hello-{rust,python,go,php} example plugins
├── docs/              # plugin reference, tutorials, config reference
├── tests/             # join integration test (protocol parity)
└── tools/gophertest/  # real gophertunnel client harness
```

## Documentation

| Document | Description |
|---|---|
| [docs/README.md](docs/README.md) | Documentation index |
| [docs/PLUGINS.md](docs/PLUGINS.md) | Plugin API reference (Rust/Python/Go/PHP) |
| [docs/tutorials/](docs/tutorials/plugin-python.md) | Plugin tutorials per language |
| [docs/CONFIGURATION.md](docs/CONFIGURATION.md) | Every server.properties key (95) |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Module layout and threading model |
| [docs/ARCHITECTURE_COMPARISON.md](docs/ARCHITECTURE_COMPARISON.md) | velors vs Paper/Folia, Pumpkin, PocketMine-MP, BDS, PowerNukkitX, LeviLamina/Endstone |
| [PROVENANCE.md](PROVENANCE.md) | Per-file provenance audit: vendored vs shim vs adapted/rewritten vs velors core, wiring tiers |
| [NOTICE.md](NOTICE.md) | Licence/attribution record for vendored crates, shims and adapted logic |
| [docs/QA_JOIN.md](docs/QA_JOIN.md) | Join/spawn QA status and heavy-packet measurements |
| [docs/BROKEN_PACKET.md](docs/BROKEN_PACKET.md) | Broken-packet / black-screen capture diff |
| [CHANGELOG.md](CHANGELOG.md) | Version history |
| [RELEASE_NOTES.md](RELEASE_NOTES.md) | What works, known limits, how to join |
| [README.md](README.md) | This page |

## Roadmap

Near-term: fuller world persistence across restarts, villager trading depth, the ender-dragon fight, and Xbox authentication/encryption. Generation is vanilla-like, not yet byte-for-byte Mojang, and keeps improving with measured tuning rounds.

## Contributing

Contributions are welcome. Please run `cargo test --release` and the gophertunnel harness (`tools/gophertest`) before opening a pull request — join must stay at zero decode errors.

## Support

For usage questions, open a GitHub issue or discussion on this repository. For vulnerability reports, please do not open public issues for security-sensitive reports.

## FAQ

**Which Minecraft version?** Bedrock 1.21.50 (protocol 766), offline mode, UDP 19132.

**Can I run it on my phone?** Yes — the Android APK is a launcher with a live log; join from the same phone or your LAN.

**Is generation exactly vanilla?** Vanilla-like and improving, with real structure templates; not byte-for-byte Mojang.

## License

velors is licensed under the [GNU Lesser General Public License v3.0 or later](LICENSE) (LGPL-3.0-or-later). Each crate under `crates/` carries its own copy of that licence text; see [NOTICE.md](NOTICE.md) for attribution.

## Sources

velors is built with reference to open-source Minecraft server
projects, alongside Paper, PocketMine-MP and the Minecraft Wiki.
Third-party licenses and attributions are noted in
[NOTICE.md](NOTICE.md).

Generation and mob AI are each selectable in
`server.properties` (`bedrock` by default, or `java`), and the
selection is exact — the chosen engine is live or the server
refuses to start, with no silent fallback to the other engine
or to local logic. The `bedrock` engine runs as separate
sidecar programs shipped beside the desktop builds and
packaged into the Android APK; their license files ship
with them (see [NOTICE.md](NOTICE.md)), and their registry
data self-installs on first run and is kept locally beside
the server.

Java-to-Bedrock block, item and biome translation tables come from
[GeyserMC/mappings](https://github.com/GeyserMC/mappings), used under
the MIT License (Copyright GeyserMC contributors), downloaded at
install time at pinned revision
03224e6f18805cfccff3bea37770320cb62193d2 and kept locally like the
vanilla data above. GeyserMC does not relicense Minecraft or Mojang data.

## Vanilla data

velors uses the full vanilla Minecraft data bundle (world
generation, biome, feature and structure definitions) provided by
Mojang. This data is
**not** included in this repository and is never redistributed with
velors: at install time / first run it is downloaded directly from
Mojang's official servers (the official Minecraft server download),
verified against Mojang's published checksums, and kept locally on
the operator's machine. Removing the local copy simply makes velors
download it again on the next start.

Minecraft is a trademark of Mojang AB / Microsoft. velors is an
independent, unofficial project and is not affiliated with, endorsed
by, or sponsored by Mojang or Microsoft. Use of the downloaded data
is subject to the [Minecraft End User License
Agreement](https://www.minecraft.net/en-us/eula).
.
