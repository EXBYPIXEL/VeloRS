<p align="center">
  <img src="assets/logo.png" alt="velors — Minecraft Bedrock server software in Rust" width="640"/>
</p>

<h1 align="center">VELORS</h1>

<p align="center">
  <b>Fast, multithreaded Minecraft Bedrock server software written in Rust.</b><br/>
  Run a Minecraft: Bedrock Edition (MCBE) server on Android, Windows or Linux — selectable world generation and mob AI engines, a plugin API, multi-version clients on one port (UDP 19132), and a live console. Native target: Minecraft 1.21.50 (protocol 766), RakNet 11, offline mode.
</p>

<p align="center">
  ⬇️ <a href="https://github.com/EXBYPIXEL/VeloRS/releases/latest">Download the latest release</a> · 🌐 Website: <a href="https://velors.ir">velors.ir</a>
</p>

<p align="center">
  <img src="assets/3.png" width="720" alt="velors Minecraft Bedrock server screenshot"/>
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

<img src="assets/01-chunk-generation.gif" width="720" alt="velors Minecraft Bedrock world generation"/>

<p align="center">
  <img src="assets/1.png" width="720" alt="velors Minecraft Bedrock server screenshot"/>
</p>

<br/><br/>

---

<br/>

<img src="assets/02-mob-ai.gif" width="720" alt="velors Minecraft Bedrock mob AI"/>

<p align="center">
  <img src="assets/2.png" width="720" alt="velors Minecraft Bedrock server screenshot"/>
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


## Download & Quick Start

Download the latest build for your platform from the
[GitHub Releases page](https://github.com/EXBYPIXEL/VeloRS/releases/latest):

| Platform | File | How to run |
|---|---|---|
| Android (arm64) | `velors.apk` | Install the APK, open the velors launcher, tap start, then join from Minecraft Bedrock |
| Windows x86-64 | `velors-windows-x86_64.zip` | Unzip and run the server executable |
| Linux x86-64 | `velors-linux-x86_64.zip` | Unzip and run the server executable |

On first start velors creates its folders and `server.properties` beside the
executable. Players join on **UDP port 19132**. Generation and mob AI engines
are selectable in `server.properties` (`worldgenerator` and `mobai`:
`bedrock` by default, or `java`); the selected engine runs exactly as chosen.

**Keywords:** Minecraft Bedrock server, MCBE server software, Bedrock Edition
server in Rust, Android Minecraft server, PocketMine alternative, RakNet
server, plugin API, world generation, mob AI, multi-version Bedrock server.

---

## Overview

velors is open-source server software for **Minecraft: Bedrock Edition** (native target **1.21.50, protocol 766**), written in Rust for server operators who want a fast, multithreaded MCBE server on Android, Windows or Linux. It implements the RakNet networking stack, world generation, entity simulation, and gameplay systems required to host a multiplayer world that real Bedrock clients can join, without depending on Mojang's server binaries.

The project is aimed at server operators who want predictable performance under load — including running the server from an Android phone with the bundled launcher app. velors is not a fork or a wrapper around an existing project — the networking stack, world engine, and entity system are independent implementations built specifically for this codebase, with PaperMC/PocketMine behaviour and modern server architecture as reference. Third-party components are attributed in [NOTICE.md](NOTICE.md).

**Current release: velors 0.8.5.** Downloads for Android, Windows and Linux
are on the [Releases page](https://github.com/EXBYPIXEL/VeloRS/releases).
Multi-version clients from Minecraft 1.21.0 to 1.26.60 can join on the same
port (19132); full gameplay is native on 1.21.50 (protocol 766), and older or
newer clients are translated per session. Generation and mob AI each have two
selectable engines (`bedrock` and `java`), chosen in `server.properties`.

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
| Commands | 117 commands | Paper-style set with autocomplete, selectors, permission defaults |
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
<td><b>Commands</b><br/>117 commands with autocomplete, selectors and permission defaults. See <a href="#commands">Commands</a>.</td>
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
  <text x="375" y="266" fill="#f4f4f5" font-family="Consolas, monospace" font-size="12">commands.rs — 117 commands</text>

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

velors is native on **Minecraft 1.21.50, protocol 766**. Clients from
1.21.0 to 1.26.60 (23 protocols) join on the same port, 19132; each
non-native session gets its own translation adapter, created only when such a
player joins, so unused versions cost nothing. Substitute blocks keep their
original names in the creative menu and in drops.

Login is offline-mode: real clients join with their username, UUID and skin from the login token.

### World Engine

World generation follows the vanilla approach: 5-noise climate (temperature, humidity, continentalness, erosion, weirdness) with domain warp, a continental spline from deep ocean to inland, relief peaks, rivers and beaches, then biome surface rules and placed features. 64 overworld biomes, 5 nether biomes and end islands are generated on demand in parallel (rayon), with 278 real vanilla structure templates — villages, igloos, outposts, shipwrecks, bastions, end cities, ancient cities and more.

Edited blocks live in a per-dimension overlay, so breaking and placing works everywhere and new joiners see the edits. Worlds, player data and edits persist across restarts with periodic autosave.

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

117 commands are registered with client autocomplete, selectors (`@s/@p/@a/@e/@r` with arguments), aliases and Paper-style permission defaults: gamemode, give, tp, time, weather, effect, enchant, fill, clone, setblock, summon, locate, scoreboard, bossbar, title, playsound and more. Commands that are only partial say so in `/help <command>`; unsupported ones return a clear error instead of pretending.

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
│   ├── commands.rs    # 117 commands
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

**Which Minecraft version?** Native Bedrock 1.21.50 (protocol 766), offline mode, UDP 19132. Clients from 1.21.0 to 1.26.60 can join on the same port.

**Is velors a PocketMine alternative?** velors is independent Rust server software for Minecraft Bedrock with its own plugin API (Rust, Python, Go and PHP SDKs). PocketMine `.phar` plugins do not run directly; plugins are written against the velors SDK.

**Can I run a Bedrock server on a small VPS?** Yes — velors is built for low consumption: idle players and unused protocol versions cost almost nothing, and per-OS performance profiles keep small machines responsive.

**Does velors support plugins?** Yes. The plugin API covers events, commands, scoreboards, boss bars, forms and custom JSON UI, plus registering custom mob AI. See [docs/PLUGINS.md](docs/PLUGINS.md).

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
