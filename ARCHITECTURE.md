# Architecture

This document is a deeper technical writeup of VeloRS's internals, aimed at contributors rather than server operators. For a feature-level overview, see the [README](README.md).

## Table of Contents

- [Workspace Layout](#workspace-layout)
- [Tick Lifecycle](#tick-lifecycle)
- [Networking Stack](#networking-stack)
- [Protocol Translation](#protocol-translation)
- [ECS Scheduling Model](#ecs-scheduling-model)
- [World Storage](#world-storage)
- [Plugin ABI Boundary](#plugin-abi-boundary)
- [Error Handling Philosophy](#error-handling-philosophy)

## Workspace Layout

VeloRS is a Cargo workspace of independently testable crates. Dependency direction is one-way: lower layers (`velors-net`) never depend on higher layers (`velors-entity`, `velors-plugin-api`). This is enforced by crate dependency declarations, not just convention — a circular dependency simply won't compile.

```
velors-net        (no internal deps)
   ↑
velors-protocol   (depends on velors-net)
   ↑
velors-world, velors-entity, velors-inventory, velors-command
   ↑
velors-plugin-api
   ↑
velors-server     (binary; wires everything together)
```

## Tick Lifecycle

The server runs a fixed-rate tick loop (20 ticks/second by default, configurable). Each tick:

1. **Network ingest** — decode inbound packets already reassembled by `velors-net`, translate them via `velors-protocol` into internal command/input types.
2. **System scheduling** — the ECS scheduler runs all systems whose component access doesn't conflict with another currently-running system, across the worker pool.
3. **World mutation** — block updates, entity spawns/despawns, and inventory transactions produced during the tick are applied to authoritative state.
4. **Network egress** — state changes are diffed against last-broadcast state, translated per recipient's protocol version, and flushed to `velors-net` for transmission.

Steps 2 and 4 are where most of the parallelism lives; steps 1 and 3 are intentionally kept simple and mostly single-threaded to avoid subtle ordering bugs in state mutation.

## Networking Stack

`velors-net` owns everything below the packet-semantics layer: UDP socket I/O (via Tokio), RakNet's unconnected handshake, the reliability/ordering layer (reliable, unreliable, and reliable-ordered channels, each with independent sequencing), MTU-aware datagram splitting and reassembly, and acknowledgement/retransmission timers.

This crate has no knowledge of what a "chunk" or "entity" is — its only responsibility is delivering byte buffers with the reliability guarantees the sender asked for. That boundary is what keeps it testable in isolation (see `tests/` for the reliability-layer conformance suite, which runs against simulated packet loss and reordering).

## Protocol Translation

Each supported Bedrock protocol version has its own module under `velors-protocol/src/versions/`, containing that version's packet layouts. A `Translate` trait converts between the internal representation and a specific version's wire format:

```rust
trait Translate<V: ProtocolVersion> {
    fn to_wire(&self, ctx: &EncodeContext) -> V::Packet;
    fn from_wire(packet: V::Packet, ctx: &DecodeContext) -> Result<Self, ProtocolError>
    where
        Self: Sized;
}
```

Adding a new protocol version means implementing this trait for the new version's packet set, not touching `velors-world` or `velors-entity`. This is the mechanism that allows serving multiple protocol versions in the same world concurrently.

## ECS Scheduling Model

`velors-entity` uses archetype-based storage: entities with the same set of component types are stored together in a single contiguous table, and adding/removing a component type moves the entity to a different archetype table. This trades slightly more expensive structural changes (adding/removing components) for much faster iteration over entities that share a shape — the common case during a tick.

Systems declare their component access (read/write) up front. The scheduler builds a conflict graph across all registered systems for the tick and runs mutually non-conflicting systems concurrently on the worker pool. A system that only reads `Position` and `Health` can run alongside a system that writes `AIState`, but two systems that both write `Position` cannot run concurrently and are ordered deterministically instead.

## World Storage

Chunks are persisted in a LevelDB-backed key/value store, using a key layout compatible with Bedrock's own on-disk chunk format (chunk coordinate + subchunk index → serialized block/biome data). This is a deliberate compatibility choice: worlds are not locked into a VeloRS-specific format.

In memory, a loaded chunk is decoded into a column of subchunks, each holding a palette-compressed block array (a small palette of block states per subchunk, indexed by short integers, rather than storing a full block-state struct per block position). Saves are computed as a diff against the last-persisted state rather than a full rewrite, which keeps save I/O proportional to how much of the world actually changed.

## Plugin ABI Boundary

Plugins are compiled as dynamic libraries (`cdylib`) and loaded at runtime. Because Rust doesn't guarantee a stable ABI across compiler versions, the boundary between core and plugin is kept deliberately narrow and C-compatible: a small set of `extern "C"` entry points (`plugin_enable`, `plugin_disable`, `plugin_event_dispatch`) and an opaque context pointer. Everything richer — the event bus, service registry, typed event payloads — is built as a Rust API *on top of* that narrow boundary, on both sides of the plugin/core split, compiled against the same `velors-plugin-api` version declared in `plugin.toml`.

## Error Handling Philosophy

Debug builds treat internal invariant violations (an inventory transaction that doesn't conserve item count, a chunk index out of range) as bugs and panic with a descriptive message, on the theory that a contributor should see this immediately in local testing rather than have it silently miscorrected.

Release builds handle the same class of error by logging it with context and rejecting the specific operation (e.g. resending authoritative inventory state to a client whose transaction didn't validate) rather than crashing the server process. The rule of thumb: a bug in one player's session should not be able to bring down the server for everyone else on it.
