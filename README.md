<p align="center">
  <img src="assets/logo.png" alt="VeloRS" width="640"/>
</p>

<h1 align="center">VELORS</h1>

<p align="center">
  <b>A Minecraft: Bedrock Edition server software, written in Rust.</b><br/>
  Independent networking stack, world engine, ECS-based entity simulation, and a native plugin API — with a PocketMine-style compatibility layer for porting existing plugins.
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
  <a href="https://vercel.com/oss"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/Vercel_OSS_Program_Member.svg?variant=branded&amp;size=xs&amp;logo=vercel" /><img alt="Vercel OSS Program Member" src="https://shieldcn.dev/badge/Vercel_OSS_Program_Member.svg?variant=branded&amp;size=xs&amp;mode=light&amp;logo=vercel" /></picture></a>
  <a href="https://openpanel.dev?ref=justinlevine.me"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/analytics%20by-openpanel.svg?variant=branded&amp;size=xs&amp;logo=openpanel" /><img alt="analytics by openpanel" src="https://shieldcn.dev/badge/analytics%20by-openpanel.svg?variant=branded&amp;size=xs&amp;mode=light&amp;logo=openpanel" /></picture></a>
  <a href="https://neon.com/?utm_source=shieldcn.dev"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/powered%20by-Neon-37C38F.svg?variant=branded&amp;size=xs&amp;logo=neon&amp;logoColor=fff" /><img alt="Powered by Neon" src="https://shieldcn.dev/badge/powered%20by-Neon-37C38F.svg?variant=branded&amp;size=xs&amp;mode=light&amp;logo=neon&amp;logoColor=fff" /></picture></a>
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

VeloRS is a server software implementation for **Minecraft: Bedrock Edition**, written from the ground up in Rust. It implements the Bedrock networking stack, world format, entity simulation, and gameplay systems required to host a persistent, plugin-extensible multiplayer world, without depending on Mojang's server binaries.

The project is aimed at server operators who want predictable performance under load, and at plugin developers who want a stable, versioned API to build against. VeloRS is not a fork or a wrapper around an existing project — the networking stack, world engine, and entity system are independent implementations built specifically for this codebase.

VeloRS is currently under active development. Core systems (networking, world storage, entity simulation) are functional; gameplay parity with vanilla Bedrock is an ongoing, tracked effort — see [ROADMAP.md](ROADMAP.md) for current status.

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
- **An ECS-based world model** keeps entity simulation cache-friendly and makes it straightforward to parallelize systems like AI, physics, and block ticking across cores.
- **A layered protocol abstraction** means new Bedrock protocol versions can be added without rewriting gameplay code, and older clients aren't immediately locked out on every game update.

None of this is presented as a replacement for existing projects in the ecosystem — VeloRS exists as an independent option for operators and developers who want these specific tradeoffs.

## Project Goals

| Goal | Description |
|---|---|
| **Correctness first** | Match vanilla Bedrock behavior for core mechanics (movement, combat, redstone-equivalent circuitry, container logic) before optimizing further. |
| **Predictable performance** | No unbounded per-tick allocations in hot paths; degrade gracefully under load rather than stall. |
| **Stable plugin surface** | Breaking changes to the plugin API follow semantic versioning and a deprecation window. |
| **Protocol longevity** | Support more than one Bedrock protocol version concurrently where the underlying packet semantics allow it. |
| **Operability** | Config, logs, and metrics should be legible to someone running the server at 2 a.m., not just to the developers who wrote it. |

## Core Design Principles

1. **Data-oriented world state.** Entities, block states, and components are stored in contiguous, typed storage (via an ECS), not as a graph of heap-allocated objects. This is what makes parallel tick processing tractable.
2. **Explicit over implicit.** Systems declare what data they read and write. This is enforced at the scheduler level, which is what allows automatic parallelization of independent systems without manual locking.
3. **Protocol and simulation are decoupled.** The world simulation does not know which protocol version a client speaks. A translation layer converts internal state into version-specific packets, and vice versa for input.
4. **Fail loud in development, fail safe in production.** Debug builds panic on invariant violations (e.g. an inventory transaction that doesn't balance). Release builds log and reject the offending operation instead of crashing the server.
5. **The plugin API is a contract, not an implementation detail.** Internal refactors should not require plugin authors to change their code, provided they're using the public API surface.

## Features

| Category | Feature | Notes |
|---|---|---|
| Networking | RakNet-compatible transport | Custom implementation, UDP + reliability/ordering layer |
| Networking | Packet compression & encryption | zlib/snappy compression, Bedrock's ECDH-based encryption handshake |
| Protocol | Multi-version packet translation | Runs multiple supported protocol versions side by side |
| World | Chunk-based world engine | LevelDB-backed persistence, compatible on-disk layout |
| World | Vanilla-equivalent generation | Biome-aware noise generation, structure placement |
| Entities | ECS-based entity system | Archetype storage, parallel system scheduling |
| Physics | AABB collision & tick-based movement | Shared model for players, mobs, and projectiles |
| AI | Behavior-tree mob AI | Pathfinding via A\*, configurable per entity type |
| Inventory | Transactional inventory system | Server-authoritative, matches Bedrock's transaction packets |
| Commands | Structured command graph | Brigadier-style argument parsing and permission binding |
| Plugins | Native Rust plugin API | Dynamic library loading, event bus, service registration |
| Compatibility | PocketMine-style compatibility layer | Eases porting of plugins written against a PMMP-shaped API |
| Content | Resource & behavior pack delivery | Chunked transfer, hash verification, pack stacking |
| Ops | Layered TOML configuration | Defaults → file → environment, with schema validation |

## Architecture Overview

VeloRS is organized as a set of layered crates. Each layer only depends on the layer(s) beneath it — the world/entity simulation, for instance, has no knowledge of sockets or packet framing.

### What VeloRS Supports Today

<table>
<tr>
<td width="72" align="center"><img src="https://img.shields.io/badge/-net-1c2130?style=flat-square&logo=cloudflare&logoColor=e07a3f" alt=""/></td>
<td><b>Networking</b><br/>Custom RakNet transport over UDP — handshake, reliability/ordering channels, MTU-aware datagram splitting, ack/retransmission. See <a href="#networking--raknet">Networking &amp; RakNet</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-proto-1c2130?style=flat-square&logo=protocols.io&logoColor=3f7de0" alt=""/></td>
<td><b>Multi-Version Protocol</b><br/>Translates internal state to/from several Bedrock protocol versions concurrently, so clients on different game versions can share a world. See <a href="#protocol-layer--multi-version-architecture">Protocol Layer</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-world-1c2130?style=flat-square&logo=leveldb&logoColor=e07a3f" alt=""/></td>
<td><b>World Engine</b><br/>LevelDB-backed chunk storage compatible with Bedrock's on-disk layout, vanilla-equivalent noise-based generation and biome/structure placement. See <a href="#world-engine">World Engine</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-ecs-1c2130?style=flat-square&logo=databricks&logoColor=4fbf71" alt=""/></td>
<td><b>Entity System (ECS)</b><br/>Archetype-based storage with a conflict-aware scheduler that parallelizes independent systems automatically. See <a href="#entity-system">Entity System</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-ai-1c2130?style=flat-square&logo=googlebard&logoColor=f2b134" alt=""/></td>
<td><b>Physics &amp; Mob AI</b><br/>Shared AABB collision path for players/mobs/projectiles; behavior-tree AI with A* pathfinding and a per-tick node budget. See <a href="#physics">Physics</a> &amp; <a href="#mob-ai">Mob AI</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-inv-1c2130?style=flat-square&logo=archive&logoColor=3f7de0" alt=""/></td>
<td><b>Inventory &amp; Transactions</b><br/>Server-authoritative transaction validation, matching Bedrock's own inventory transaction protocol. See <a href="#inventory--transactions">Inventory</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-cmd-1c2130?style=flat-square&logo=gnubash&logoColor=e07a3f" alt=""/></td>
<td><b>Commands</b><br/>Structured, Brigadier-style command graph with parsing, tab-completion, and permission binding built in. See <a href="#commands">Commands</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-plugin-1c2130?style=flat-square&logo=plug&logoColor=f2b134" alt=""/></td>
<td><b>Plugin API</b><br/>Native Rust plugin ABI (event bus + service registry), plus a PocketMine-style compatibility layer for porting existing plugin logic. See <a href="#plugin-api">Plugin API</a>.</td>
</tr>
<tr>
<td align="center"><img src="https://img.shields.io/badge/-pack-1c2130?style=flat-square&logo=box&logoColor=4fbf71" alt=""/></td>
<td><b>Resource &amp; Behavior Packs</b><br/>Chunked pack transfer, hash verification, and pack stacking with priority. See <a href="#resource-packs--behavior-packs">Resource Packs</a>.</td>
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
  <text x="20" y="30" fill="#f4f4f5" font-family="Consolas, monospace" font-size="14" font-weight="700">velors workspace — layer diagram</text>

  <rect x="20" y="50" width="640" height="50" rx="6" fill="#1c2130" stroke="#e07a3f" stroke-width="1.5"/>
  <text x="35" y="80" fill="#f4f4f5" font-family="Consolas, monospace" font-size="13">velors-net — RakNet transport, packet framing, encryption, compression</text>

  <rect x="20" y="112" width="640" height="50" rx="6" fill="#1c2130" stroke="#f2b134" stroke-width="1.5"/>
  <text x="35" y="142" fill="#f4f4f5" font-family="Consolas, monospace" font-size="13">velors-protocol — versioned packet definitions, translation layer</text>

  <rect x="20" y="174" width="300" height="50" rx="6" fill="#1c2130" stroke="#4fbf71" stroke-width="1.5"/>
  <text x="35" y="204" fill="#f4f4f5" font-family="Consolas, monospace" font-size="12">velors-world — chunks, storage, gen</text>

  <rect x="360" y="174" width="300" height="50" rx="6" fill="#1c2130" stroke="#4fbf71" stroke-width="1.5"/>
  <text x="375" y="204" fill="#f4f4f5" font-family="Consolas, monospace" font-size="12">velors-entity — ECS, physics, AI</text>

  <rect x="20" y="236" width="300" height="50" rx="6" fill="#1c2130" stroke="#3f7de0" stroke-width="1.5"/>
  <text x="35" y="266" fill="#f4f4f5" font-family="Consolas, monospace" font-size="12">velors-inventory — items, containers</text>

  <rect x="360" y="236" width="300" height="50" rx="6" fill="#1c2130" stroke="#3f7de0" stroke-width="1.5"/>
  <text x="375" y="266" fill="#f4f4f5" font-family="Consolas, monospace" font-size="12">velors-command — command graph</text>

  <rect x="20" y="298" width="640" height="50" rx="6" fill="#1c2130" stroke="url(#layerA)" stroke-width="1.5"/>
  <text x="35" y="328" fill="#f4f4f5" font-family="Consolas, monospace" font-size="13">velors-plugin-api — event bus, service registry, PMMP compatibility shim</text>

  <line x1="340" y1="100" x2="340" y2="112" stroke="#4a4f5a"/>
  <line x1="340" y1="162" x2="340" y2="174" stroke="#4a4f5a"/>
  <line x1="340" y1="286" x2="340" y2="298" stroke="#4a4f5a"/>
</svg>
</div>

### Networking & RakNet

Bedrock Edition clients speak RakNet over UDP rather than Java Edition's raw TCP framing. `velors-net` implements the pieces of RakNet actually used by Bedrock clients: unconnected handshake (`OpenConnectionRequest`/`Reply` 1 and 2), the reliability layer (ordered, unreliable, and reliable-ordered channels), datagram splitting/reassembly for packets larger than the MTU, and acknowledgement/retransmission.

This is a from-scratch implementation rather than a bound of an existing RakNet library, which is what lets the reliability layer share buffers with the async runtime instead of copying between a C library and Rust-owned memory on every packet.

### Protocol Layer & Multi-Version Architecture

Bedrock's protocol changes with nearly every game update, and those changes aren't always additive. `velors-protocol` defines each supported protocol version as its own packet schema, and a translation layer maps between "current internal representation" and "wire format for protocol version N" in both directions.

Practically, this means the simulation layer (`velors-entity`, `velors-world`) works against one stable internal model, and adding a new protocol version is a matter of writing a new translation table rather than touching gameplay logic. It also means VeloRS can serve two clients on different game versions in the same world simultaneously, as long as the versions' capabilities don't fundamentally diverge (see [docs/getting-started.md](docs/getting-started.md) for the currently supported version range).

### World Engine

World data is stored using a LevelDB-backed key/value layout compatible with Bedrock's on-disk chunk format, so worlds can be moved between VeloRS and other Bedrock-compatible tooling. Chunks are loaded on demand based on player and simulation-distance, decoded into an in-memory column representation, and diffed back to storage on save rather than rewritten wholesale.

World generation follows the vanilla approach of layered noise functions for terrain shape, followed by biome assignment and biome-specific decoration/structure placement, so that generated terrain is visually and structurally consistent with vanilla Bedrock worlds rather than being a stylistic reinterpretation.

### Entity System

Entities — including players — are represented in an Entity Component System (archetype-based storage, not a sparse-set model). Components are plain data (position, velocity, health, AI state, inventory reference); behavior lives in systems that operate over queries of components.

This matters for two reasons: components of the same type are stored contiguously, which is friendly to the CPU cache during a full-world tick; and systems that don't share write access to the same component types can be scheduled to run on different threads automatically, without a plugin author or core contributor needing to write locking code by hand.

### Physics

Movement and collision use axis-aligned bounding boxes against the block collision mesh, evaluated once per tick per entity. The same collision code path is used for players, mobs, and projectiles — there is no separate "player physics" special case, which has historically been a source of divergent bugs in other implementations.

### Mob AI

Mob behavior is modeled as a behavior tree per entity type: a prioritized list of goals (flee, attack, wander, look-at-player, etc.), each of which can claim control of the entity's movement and action state for as long as its conditions hold. Pathfinding uses A\* over the block graph with a configurable node budget per tick, so pathfinding cost doesn't spike world tick time when many mobs path simultaneously.

### Inventory & Transactions

Inventory state is server-authoritative. Client-initiated changes (moving items, crafting, dropping) arrive as transaction packets describing a proposed set of slot changes; the server validates the transaction against current state and either applies it atomically or rejects it and resends the authoritative state to the client. This mirrors how Bedrock's own transaction protocol is structured, and avoids the class of duplication/desync bugs that comes from applying client-reported state directly.

### Commands

Commands are registered into a structured graph (literal and argument nodes, similar in shape to Mojang's Brigadier), which gives argument parsing, tab-completion, and permission checks for free once a command is registered, rather than requiring each command to implement its own parsing.

## Configuration

Configuration is TOML-based and layered: built-in defaults, overridden by `server.toml`, overridden by environment variables (useful for container deployments). Configuration is validated against a schema at startup — an invalid or unknown key fails startup with a specific error rather than being silently ignored.

| File | Purpose |
|---|---|
| `server.toml` | Core server settings: network bind address, view distance, tick rate, world name |
| `permissions.toml` | Role-based permission groups and per-command overrides |
| `worlds/<name>/world.toml` | Per-world overrides (generator type, seed, game rules) |
| `plugins/<plugin>/config.toml` | Plugin-owned configuration, loaded and validated independently |

See [docs/configuration.md](docs/configuration.md) for the full reference.

## Plugin API

<div align="center">
<img src="assets/05-plugin-api.gif" width="640" alt="Powerful plugin API"/>

<b>A plugin API built for real development — powerful and complete.</b>
<br/><br/>
</div>

The native plugin API is Rust-first: plugins are compiled as dynamic libraries and loaded at startup, communicating with the core server through a stable ABI boundary, an event bus (block/entity/player/world events), and a service registry that lets plugins expose and consume functionality from one another without direct crate dependencies.

```toml
# plugin.toml
[plugin]
name = "example-plugin"
version = "0.1.0"
api-version = "1.0"
entry = "libexample_plugin.so"
```

```rust
use velors_plugin_api::{Plugin, EventBus, events::PlayerJoinEvent};

struct ExamplePlugin;

impl Plugin for ExamplePlugin {
    fn on_enable(&mut self, bus: &mut EventBus) {
        bus.subscribe::<PlayerJoinEvent>(|event, ctx| {
            ctx.broadcast(&format!("{} joined the server", event.player_name()));
        });
    }
}
```

Full API reference: [docs/plugin-api.md](docs/plugin-api.md).

## PocketMine Compatibility Layer

<div align="center">
<img src="assets/06-pocketmine-compat.gif" width="640" alt="PocketMine plugin compatibility"/>

<b>Bring your PocketMine plugins straight to VeloRS.</b>
<br/><br/>
</div>

A large existing ecosystem of plugins is written against PocketMine-MP's plugin API shape (event names, permission structure, and general lifecycle). Rather than asking plugin authors to relearn a new model from scratch, VeloRS ships an optional compatibility layer that maps PMMP-shaped API calls onto VeloRS's native event bus and service registry.

This is a compatibility shim, not a PHP runtime — plugins written in PHP are not executed directly. The layer targets developers **porting** PMMP-style plugin logic to native VeloRS plugins, by keeping the API surface (event names, method signatures, permission model) familiar during the port. See [docs/plugin-api.md#pocketmine-compatibility](docs/plugin-api.md) for the mapping table and current coverage.

## Resource Packs & Behavior Packs

VeloRS serves resource and behavior packs to clients using Bedrock's chunked pack-transfer protocol: packs are hashed at startup, advertised to connecting clients, and streamed in fixed-size chunks on request. Multiple packs can be stacked with defined priority, and behavior pack entity/item definitions are merged into the world's registry before the world starts accepting connections.

## Performance

<div align="center">
<img src="assets/03-multithreading.gif" width="640" alt="Full multithreading"/>

<b>Multithreaded from top to bottom — every module, every tick.</b>
<br/><br/>
</div>

Performance work in VeloRS is organized around avoiding two failure modes common in Bedrock server software: unbounded per-tick allocation, and single-threaded world ticking that doesn't scale with core count.

Concretely:

- The ECS scheduler parallelizes systems with disjoint component access across a worker thread pool sized to the host's core count.
- Chunk (de)serialization and world generation run off the main tick thread and hand off completed chunks through a lock-free queue.
- Packet encoding for broadcast events (block updates, entity movement) is batched per-tick rather than per-recipient where the payload is shared across recipients.

Benchmark methodology, hardware baselines, and reproducible test worlds are documented in [docs/performance.md](docs/performance.md) as the suite is finalized; we'd rather publish numbers with a stated methodology than headline figures without one.

## Project Structure

```
velors/
├── crates/
│   ├── velors-net/          # RakNet transport, framing, encryption
│   ├── velors-protocol/     # versioned packet definitions + translation
│   ├── velors-world/        # chunks, storage, world generation
│   ├── velors-entity/       # ECS, physics, mob AI
│   ├── velors-inventory/    # items, containers, transactions
│   ├── velors-command/      # command graph, argument parsing
│   ├── velors-plugin-api/   # plugin ABI, event bus, PMMP compat layer
│   └── velors-server/       # binary entrypoint, config, lifecycle
├── docs/                    # extended documentation (see docs/index.md)
├── examples/                # example plugins and configs
└── tests/                   # integration tests, protocol conformance suite
```

## Documentation

| Document | Description |
|---|---|
| [docs/index.md](docs/index.md) | Documentation home and navigation |
| [docs/getting-started.md](docs/getting-started.md) | Installing and running a first server |
| [docs/configuration.md](docs/configuration.md) | Full configuration reference |
| [docs/plugin-api.md](docs/plugin-api.md) | Plugin API reference and PMMP compatibility mapping |
| [docs/performance.md](docs/performance.md) | Benchmark methodology and tuning guidance |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Deeper architectural writeup for contributors |

## Roadmap

See [ROADMAP.md](ROADMAP.md) for the current milestone breakdown and what's tracked as in-progress vs. planned.

## Contributing

Contributions are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md) for setup instructions, coding conventions, and the PR process. Please also read [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

## Support

For usage questions, see [SUPPORT.md](SUPPORT.md). For vulnerability reports, see [SECURITY.md](SECURITY.md) — please do not open public issues for security-sensitive reports.

## FAQ

Common questions are answered in [FAQ.md](FAQ.md).

## License

VeloRS is licensed under the [MIT License](LICENSE).
