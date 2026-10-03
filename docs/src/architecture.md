# Architecture

Velors is a Cargo workspace with one crate per layer. Crates depend downward
only, so each is testable in isolation and replaceable behind its traits.

## Crate layout

| Crate | Responsibility |
|---|---|
| `velors-config` | Layered, typed configuration (defaults → preset → `velors.toml` → `conf.d` → env → CLI), migration, presets, hot-reload classes, `--print-config`/`--check-config`. |
| `velors-nbt` | Bedrock NBT — network-varint and little-endian variants. |
| `velors-raknet` | RakNet 11 transport: offline handshake, reliability, ordering, split packets, congestion control. |
| `velors-protocol` | Protocol 766 packets, batch framing, compression, ECDH+AES encryption, login-chain verification, the item table. |
| `velors-registry` | Static 1.21.50 data: block-state palette, biomes, and the item table. |
| `velors-world` | LevelDB world storage, chunk/subchunk codecs, `level.dat`, block access, and the world generators. |
| `velors-entity` | ECS (hecs) entity storage, components, metadata, and spawn/despawn tracking. |
| `velors-inventory` | Item stacks, inventories, container UIs, crafting, and the inventory-transaction engine. |
| `velors-physics` | AABB collision, gravity/drag/friction, knockback, armor, and movement validation. |
| `velors-ai` | Goal-based mob AI, A* pathfinding, and spawn rules. |
| `velors-command` | Command parsing, dispatch, permissions, and the vanilla command set. |
| `velors-plugin` | The public plugin API: a typed event bus, plugin lifecycle, and the tick scheduler. |
| `velors-telemetry` | `tracing`-based logging and per-system timings. |
| `velors-bin` | The server binary: startup, config load, subsystem wiring, graceful shutdown. |

## Threading model

- **tokio** multi-threaded runtime for all I/O (UDP socket, RakNet, per-session
  packet codec).
- **Dedicated LevelDB thread** behind a `Send` command channel (rusty-leveldb is
  single-threaded).
- **Scoped worker threads** for parallel chunk generation (`World::preload`).
- A fixed **20 TPS tick loop** (arriving with the entity/physics integration)
  drives entities, physics, AI, and the scheduler.

Every shared structure documents its ownership model and thread affinity in its
doc comment; message passing (channels) is preferred over shared mutable state.

## Dependency-inverted extension points

The layers that a server operator or plugin author might replace are traits:

- `ChunkGenerator` — world generation (`vanilla`, `flat`, `void`, plugin ids).
- `ProtocolAdapter` (planned) — multi-version protocol support.
- `Goal` / `NavGrid` — mob behavior and pathfinding.
- `Command` / `CommandContext` — commands and the world they act on.
- `Event` / `Plugin` — the plugin API.
- `Compressor` (rusty-leveldb) — the Bedrock zlib-raw storage codec.
