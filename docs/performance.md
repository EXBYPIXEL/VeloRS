# Performance & Tuning

## Philosophy

We'd rather publish a benchmark methodology and let people reproduce numbers on their own hardware than publish headline figures without one. This document covers what actually affects tick time, how to measure it on your own setup, and how to tune configuration for your workload.

## What Affects Tick Time

In rough order of typical impact:

1. **Entity count and AI complexity** — mob pathfinding and behavior-tree evaluation is usually the first thing to show up in profiling on a busy survival world.
2. **View distance / simulation distance** — these scale roughly quadratically with radius; halving view distance can meaningfully more than halve the chunk-related workload.
3. **Redstone-equivalent circuit density** — large circuits re-evaluate dependent blocks each tick; this is a known area still being optimized (see [ROADMAP.md](../ROADMAP.md#m2--gameplay-parity)).
4. **Plugin event handler cost** — a slow synchronous handler on a hot event (e.g. block break) adds directly to tick time; see [plugin-api.md](plugin-api.md#event-bus) for guidance on offloading long-running work.

## Built-in Instrumentation

Run with `--log-level debug` to get per-tick timing breakdowns by subsystem (network ingest, ECS scheduling, world mutation, network egress). For sustained monitoring, structured metrics export is planned for the M4 milestone (see [ROADMAP.md](../ROADMAP.md#m4--operability)) — until then, the debug log is the primary tool.

```bash
velors-server --log-level debug --log-filter tick_timing
```

## Reproducing Benchmarks Locally

The `tests/bench/` directory contains fixed-seed test worlds and a load-generation harness that simulates a configurable number of connected clients performing scripted movement and block interaction. To run it against your own hardware:

```bash
cargo run --release -p velors-bench -- --world tests/bench/worlds/stress-1 --clients 50 --duration 300
```

This prints average and p99 tick time over the run. Because results depend heavily on CPU, storage speed (world I/O), and the specific test world's entity/circuit density, we report methodology rather than a single official number — please treat any numbers you see quoted elsewhere (including in Discussions) as specific to the hardware and world used, not a general claim about VeloRS performance.

## Tuning Guidance

| Symptom | Likely cause | What to try |
|---|---|---|
| Tick time spikes with many mobs nearby | AI pathfinding cost | Lower `entity-ai-tick-budget` in `[performance]` (trades pathfinding responsiveness for tick stability) |
| High steady-state tick time, low player count | View/simulation distance too high for hardware | Lower `view-distance` / `simulation-distance` in `[world]` |
| Slow world save / high disk I/O | Large world, HDD rather than SSD storage | Increase `chunk-io-threads`; consider moving `worlds/` to faster storage |
| Uneven core utilization | `worker-threads` set below available cores | Check `[performance] worker-threads` isn't manually capped below your core count |

## A Note on Comparisons

We don't publish comparative benchmarks against other Bedrock server implementations in this repository. Different projects make different architectural tradeoffs (see [README.md — Why VeloRS](../README.md#why-velors)), and a single number rarely captures that fairly. If you run your own comparison, the methodology above is designed to make that reproducible — we'd encourage sharing methodology alongside any numbers.
