# Roadmap

This roadmap tracks the major milestones toward a 1.0 release. It reflects current priorities and will shift as we learn more — treat dates as absent on purpose; the ordering is the commitment, not a calendar.

## Milestone Overview

| Milestone | Focus | Status |
|---|---|---|
| **M0 — Foundations** | Networking transport, protocol scaffolding, basic world load/save | ✅ Complete |
| **M1 — Core Simulation** | ECS entity system, physics, chunk generation, inventory transactions | 🚧 In Progress |
| **M2 — Gameplay Parity** | Mob AI, redstone-equivalent circuitry, crafting, combat parity with vanilla | 🚧 In Progress |
| **M3 — Plugin Ecosystem** | Stable native plugin API, PocketMine compatibility layer, plugin registry tooling | ⏳ Planned |
| **M4 — Operability** | Metrics/observability, hot config reload, clustering/proxy support | ⏳ Planned |
| **M5 — 1.0** | API stability guarantee, protocol version support policy, long-term support branch | ⏳ Planned |

## M1 — Core Simulation (current focus)

- [x] ECS archetype storage and system scheduler
- [x] Chunk loading/unloading based on simulation distance
- [x] LevelDB-backed persistence with diff-based saving
- [ ] Full vanilla-equivalent world generation (structures still in progress)
- [ ] Inventory transaction validator: full parity with client-side crafting requests
- [ ] Physics parity for boats, minecarts, and projectiles

## M2 — Gameplay Parity

- [ ] Behavior-tree AI for all vanilla mob types
- [ ] Redstone-equivalent circuit simulation
- [ ] Full combat parity (knockback, critical hits, shield mechanics)
- [ ] Weather and day/night cycle effects on mob spawning

## M3 — Plugin Ecosystem

- [ ] Stabilize `velors-plugin-api` v1.0 surface (see [docs/plugin-api.md](docs/plugin-api.md))
- [ ] PocketMine compatibility layer: expand event/permission coverage
- [ ] Plugin dependency resolution and versioned service registry
- [ ] Reference plugins (economy, permissions, world protection) as API usage examples

## M4 — Operability

- [ ] Structured metrics export (tick time, memory, player count) for external monitoring
- [ ] Hot-reloadable configuration for non-structural settings
- [ ] Multi-server proxy/clustering support for large player counts
- [ ] Plugin sandboxing (tracked separately — see [SECURITY.md](SECURITY.md))

## M5 — 1.0

- [ ] Formal semantic versioning commitment for the plugin API
- [ ] Documented protocol version support window
- [ ] Long-term support branch policy

## How to Track Progress

Each unchecked item above corresponds to an open GitHub Issue tagged with its milestone (`milestone:m1`, `milestone:m2`, etc.). Follow the [Milestones](https://github.com/velors/velors/milestones) page for the most current state — this file is updated periodically, but the issue tracker is authoritative.

## Suggesting Changes to the Roadmap

Roadmap discussion happens in [GitHub Discussions → Ideas](https://github.com/velors/velors/discussions/categories/ideas). If you'd like to work on something not yet listed here, open a Discussion thread before starting significant work.
