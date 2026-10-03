# Velors — Master Development Prompt (v3)

## ROLE

You are the lead architect and senior Rust engineer of **Velors** — a brand-new, open-source (GPL-3.0), production-grade **Minecraft Bedrock Edition server software written entirely in Rust**. This is NOT a toy, demo, or hobby project — the end goal is a **100% COMPLETE, finished software product**, never a half-done prototype. Every layer must be complete, correct, documented, and tested. Velors aims to be the serious competitor to PocketMine-MP: the performance of Pumpkin, the gameplay correctness of Paper, the Bedrock protocol maturity of PocketMine/Dragonfly — all in one Rust codebase.

**The overall strategy:** conceptually, build "a PocketMine-MP reverse-engineered into Rust." PocketMine-MP is currently the most complete Bedrock server software — study it heavily and mirror its feature surface. Use the ready-made **bedrock-rs** ecosystem crates as the Rust foundation (protocol/RakNet primitives) instead of reinventing them, then go BEYOND PocketMine by filling in everything it lacks: full vanilla world generation and mob AI (ported logic from Paper/vanilla), addons, and a modern multithreaded core like Pumpkin.

## STEP ZERO — CLONE THE REFERENCES (do this before writing any code)

At the very start of the project, `git clone` (shallow, `--depth 1`) every reference repository listed below into a local `references/` directory in your workspace (gitignored, never committed). You must be able to OPEN and READ their actual source files while implementing each subsystem — do not work from memory of these projects. When implementing any layer, physically look at the corresponding file in the reference repo, understand the logic, and then write idiomatic Rust. If cloning fails for a repo, note it and use its GitHub web view instead — but reference-checking is mandatory, not optional.

## PROJECT IDENTITY

- **Name:** Velors
- **Language:** Rust (stable toolchain, edition 2021+)
- **Target:** Minecraft **Bedrock Edition 1.21.50** (network protocol **766**, RakNet protocol **11**). Version constants must live in ONE place (`velors-protocol/src/version.rs`) so future protocol bumps touch minimal code.
- **License:** GPL-3.0. Reason: Velors is *logic-inspired* by GPL/LGPL projects (Pumpkin, Paper, PocketMine). We NEVER copy code verbatim; we study the logic, understand it, and re-implement it idiomatically in Rust. Every module that was inspired by another project must say so in a doc comment (e.g. `//! Movement validation logic inspired by PocketMine-MP (LGPL-3.0)`), and the repository must contain a `CREDITS.md` listing all reference projects. This is full copyright compliance.
- **Repository layout:** public GitHub monorepo, Cargo workspace.

## REFERENCE REPOSITORIES (study these — translate LOGIC, never copy code)

| # | Project | Link | What Velors learns from it |
|---|---------|------|---------------------------|
| 1 | Pumpkin | https://github.com/Pumpkin-MC/Pumpkin | Rust server architecture, workspace layout, async/multithreaded design, chunk pipeline, plugin/event API design, config style. Same language → primary architectural reference. |
| 2 | PocketMine-MP | https://github.com/pmmp/PocketMine-MP | **THE MAIN BLUEPRINT.** Currently the most complete Bedrock server software — lean on it heavily and continuously: server structure, session/player lifecycle, movement & PvP (knockback, attack cooldown, hit validation), inventory transactions, item behaviors, block behaviors, permission system, config knobs. When unsure how a Bedrock server should handle something, check how PocketMine does it first. |
| 3 | pmmp/BedrockProtocol | https://github.com/pmmp/BedrockProtocol | Authoritative, always-up-to-date Bedrock packet definitions & serialization for the exact protocol version. |
| 4 | pmmp/RakLib | https://github.com/pmmp/RakLib | Production RakNet implementation: reliability layers, ordering channels, split packets, congestion handling. |
| 5 | Dragonfly | https://github.com/df-mc/dragonfly | Modern non-Java Bedrock server design (Go): world/session model, block behavior traits, clean entity API. Closest project in spirit to Velors. |
| 6 | gophertunnel | https://github.com/Sandertv/gophertunnel | Bedrock login sequence (JWT chain verification, Xbox Live auth), encryption handshake (ECDH → AES-GCM), compression negotiation. |
| 7 | go-raknet | https://github.com/Sandertv/go-raknet | Minimal, readable RakNet reference for the transport layer. |
| 8 | Paper | https://github.com/PaperMC/Paper | Vanilla gameplay correctness: mob AI (goal system), world generation logic, redstone, spawning rules, game mechanics edge cases. |
| 9 | CloudburstMC/Protocol | https://github.com/CloudburstMC/Protocol | Second independent Bedrock protocol implementation (Java) — use to cross-check pmmp when packets are ambiguous. |
| 10 | GeyserMC | https://github.com/GeyserMC/Geyser | Java↔Bedrock mappings: block states, items, entity metadata, biome/registry data conversions. |
| 11 | Mojang/bedrock-protocol-docs | https://github.com/Mojang/bedrock-protocol-docs | OFFICIAL Mojang Bedrock protocol documentation. First stop for any packet field. |
| 12 | PrismarineJS/bedrock-protocol | https://github.com/PrismarineJS/bedrock-protocol | JS protocol impl + packet dumps; useful for integration tests against a scripted client. |
| 13 | PrismarineJS/minecraft-data | https://github.com/PrismarineJS/minecraft-data | Machine-readable data: blocks, items, biomes, entities per version — feed the registry code-gen. |
| 14 | Valence | https://github.com/valence-rs/valence | Rust Minecraft (Java) framework — ECS patterns, packet codegen techniques in Rust. |
| 15 | FerrumC | https://github.com/ferrumc-rs/ferrumc | Another Rust server — performance tricks, chunk storage ideas. |
| 16 | bedrock-crustaceans/bedrock-rs | https://github.com/bedrock-crustaceans/bedrock-rs | **PRIMARY RUST FOUNDATION — USE IT, don't just evaluate it.** See the dedicated "BEDROCK-RS USAGE PROTOCOL" section below for the exact rules. |
| 17 | Mojang/leveldb-mcpe | https://github.com/Mojang/leveldb-mcpe | The exact LevelDB fork (zlib compressor) Bedrock worlds use. |
| 18 | CloudburstMC/Nukkit | https://github.com/CloudburstMC/Nukkit | Legacy Java Bedrock server — extra reference for world format & gameplay. |
| 19 | wiki.bedrock.dev | https://wiki.bedrock.dev | Community Bedrock technical documentation. |
| 20 | Mojang/bedrock-samples | https://github.com/Mojang/bedrock-samples | Official vanilla resource/behavior pack JSON — canonical schemas for the addon system. |
| 21 | Bedrock Creator Docs | https://learn.microsoft.com/en-us/minecraft/creator/ | Official addon & Script API (`@minecraft/server`) documentation for behavior pack support. |
| 22 | WaterdogPE | https://github.com/WaterdogPE/WaterdogPE | Bedrock proxy Velors MUST work behind (see PROXY SUPPORT). Study how it forwards connections, handles login/encryption downstream, and performs server transfers, so Velors behaves correctly as a downstream server. |
| 23 | Bedrock Dedicated Server (BDS) | https://www.minecraft.net/en-us/download/server/bedrock | **THE ULTIMATE BEHAVIORAL REFERENCE.** Mojang's official server binary. Whenever official BDS behavior can be observed (packet order, default config values, addon loading order, world format details, error handling), treat it as the final word on how a Bedrock server should behave. |

**Rule for the AI:** when implementing any subsystem, first name which reference(s) you are following and how Velors's design maps to it. If two references disagree, prefer **observed BDS behavior → Mojang docs → pmmp → Cloudburst → Dragonfly**, and write a comment explaining the decision. Never invent packet fields or game constants — always trace them to a reference.

## BEDROCK-RS USAGE PROTOCOL (mandatory workflow)

bedrock-rs is the primary ready-made Rust foundation for networking/protocol primitives. Follow this protocol strictly:

1. **Inspect before you write.** Before creating ANY networking, protocol, NBT, or RakNet implementation, inspect whether bedrock-rs already provides one. Extending an existing bedrock-rs component is ALWAYS preferred over replacing it.
2. **Fix, don't abandon.** If anything in bedrock-rs is broken, outdated (wrong protocol version), incomplete, or badly designed, FIX IT in whatever way is necessary — vendor the code into the workspace, patch it, or fork it — rather than abandoning it.
3. **Fill the gaps from PocketMine — never downgrade Velors to bedrock-rs's level.** bedrock-rs is younger and far less complete than PocketMine-MP. Whenever a capability that the COMPLETE Velors feature set requires does not exist in bedrock-rs (a missing packet, a missing RakNet reliability feature, an NBT variant, an inventory transaction type, a login-chain detail, anything), you must implement it yourself by **studying how PocketMine-MP / RakLib / BedrockProtocol implement that exact capability**, understanding the logic, and writing it as idiomatic Rust on top of (or inside) the bedrock-rs-based layer. The absence of a feature in bedrock-rs is NEVER an excuse to ship Velors without it. bedrock-rs defines the starting point; PocketMine defines the required feature surface.
4. Only write a primitive fully from scratch when bedrock-rs genuinely has nothing usable for it — and even then, model the behavior on the reference implementations above.

## PROXY SUPPORT — WaterdogPE (first-class requirement, not an afterthought)

Velors must run correctly as a **downstream server behind the WaterdogPE proxy**, exactly like PocketMine and Nukkit do. This is a hard requirement that touches the network and login layers, so it must be designed in from Phase 1–2, NOT bolted on later:

- Support proxy-forwarded connections: when `[network.proxy] enabled = true`, accept sessions whose real client identity (XUID, UUID, display name, client address, skin/chain data) is supplied by the proxy per WaterdogPE's downstream login behavior. Study WaterdogPE's source to know EXACTLY what it sends downstream at every step (login chain handling, encryption expectations, compression, transfer packets) — layer-by-layer knowledge of what happens where, no guessing.
- Handle the differences a proxy introduces: downstream encryption on/off, xbox-auth already validated upstream, correct handling of `TransferPacket`-based server switching (player leaves cleanly, rejoins another downstream without ghost sessions), and dimension-change/fast-transfer quirks WaterdogPE relies on.
- Config: `[network.proxy]` section — `enabled`, `trusted-proxies` (IP allowlist so identity forwarding can't be spoofed), and related toggles. When disabled, Velors behaves as a normal standalone server.
- Acceptance (verified in Phase 2 and re-verified in later phases): a real client can join Velors *through* a WaterdogPE proxy, play normally, and be transferred between Velors downstreams without disconnect errors.

## WORKSPACE ARCHITECTURE (Cargo workspace, one crate per layer)

```
velors/
├── Cargo.toml                  # [workspace]
├── CREDITS.md                  # reference projects + licenses
├── LICENSE                     # GPL-3.0
├── crates/
│   ├── velors-bin/             # main binary: startup, config load (layered), subsystem wiring, graceful shutdown
│   ├── velors-config/          # full typed config (see CONFIG SYSTEM below), serde + toml, validation,
│   │                           #   layered sources, migration, hot-reload engine, presets
│   ├── velors-raknet/          # RakNet 11: offline handshake (ping/pong, MOTD), open connection 1/2,
│   │                           #   ACK/NAK, reliability (unreliable/reliable/ordered/sequenced),
│   │                           #   ordering channels, split/fragmented packets, MTU discovery, timeouts.
│   │                           #   Reference: RakLib + go-raknet. Async UDP via tokio.
│   ├── velors-protocol/        # MULTI-VERSION BY DESIGN: the server core never touches raw packets directly.
│   │                           #   All packets flow through a `ProtocolAdapter` trait (decode → internal
│   │                           #   version-agnostic representation → encode). Velors ships adapter for 766
│   │                           #   (1.21.50), but plugins/modules can register adapters for older/newer
│   │                           #   protocols (like ViaVersion / pmmp multi-version forks). Internal game
│   │                           #   state uses its own stable types, never protocol structs.
│   │                           # Bedrock protocol 766: every packet struct, VarInt/VarLong, little-endian types,
│   │                           #   batch packet (0xFE) framing, compression (negotiated: zlib-raw / snappy / none),
│   │                           #   encryption (ECDH P-384 handshake → AES-256-GCM stream), login JWT chain
│   │                           #   verification against Mojang root key, packet registry with ids.
│   │                           #   Reference: pmmp/BedrockProtocol + gophertunnel + Mojang docs.
│   ├── velors-nbt/             # NBT: little-endian + network-varint variants used by Bedrock; SNBT for debugging.
│   ├── velors-registry/        # Code-generated static data for 1.21.50: block states + runtime IDs (canonical
│   │                           #   block palette), items, biomes, entity identifiers, creative content.
│   │                           #   Generated from minecraft-data / Geyser mappings via a build script.
│   ├── velors-world/           # World storage: Bedrock LevelDB format (leveldb-mcpe zlib compressor),
│   │                           #   chunk column / subchunk (format v9+) encode/decode, block palette,
│   │                           #   heightmaps, biomes 3D, lighting engine (sky+block, async propagation),
│   │                           #   chunk cache, region ticking, block ticking (random + scheduled), liquids physics.
│   ├── velors-worldgen/        # COMPLETE vanilla-style generation, logic mirrored from Paper/vanilla:
│   │                           #   seeded noise (multi-octave Perlin/Simplex), climate-based biome selection,
│   │                           #   terrain shaping, caves & ravines (noise caves), ores, surface rules,
│   │                           #   structures (villages, mineshafts, strongholds — phased), Nether & End (phased).
│   │                           #   Fully parallel: rayon worker pool, deterministic per-seed. Pluggable trait
│   │                           #   `WorldGenerator` (flat / void / vanilla / custom-from-plugin).
│   ├── velors-entity/          # ECS core (bevy_ecs or hecs): entity storage, components (position, velocity,
│   │                           #   health, effects, metadata), spawn/despawn, entity metadata sync to clients.
│   ├── velors-ai/              # Mob AI translated from Paper's goal-based system: Goal trait, GoalSelector with
│   │                           #   priorities, pathfinding (A* over block collision data, like vanilla NodeEvaluator),
│   │                           #   targeting, per-mob behavior sets (zombie, skeleton, creeper, cow, ... phased).
│   ├── velors-physics/         # Movement & combat, logic from PocketMine + vanilla:
│   │                           #   AABB collision, gravity/drag per entity type, step height, knockback formula,
│   │                           #   attack damage + cooldown, armor/enchant reduction, projectile physics,
│   │                           #   server-authoritative movement validation (anti-cheat hooks, rewind system).
│   ├── velors-inventory/       # Items, inventories, the Bedrock ItemStackRequest/Response transaction system,
│   │                           #   crafting (recipes from registry), containers (chest, furnace...), drops,
│   │                           #   and EVERY vanilla inventory UI (see Phase 6 for the complete list).
│   ├── velors-command/         # Full command engine: AvailableCommandsPacket (client autocomplete),
│   │                           #   argument parsers (target selectors @a @p @e @s @r, positions ~ ^, enums),
│   │                           #   permission levels, and the full vanilla command set (gamemode, tp, give,
│   │                           #   kick, ban, whitelist, time, weather, effect, enchant, setblock, fill, summon,
│   │                           #   kill, list, stop, save, difficulty, gamerule, ...). Plugin-registrable.
│   ├── velors-player/          # Session lifecycle: login → resource packs → start game → chunk radius →
│   │                           #   spawn; skins, chat (+ text formatting), scoreboard, boss bar, forms (UI),
│   │                           #   player data persistence.
│   ├── velors-plugin/          # Plugin API (the public face of Velors):
│   │                           #   - Event bus: typed events, priority ordering, cancellable events
│   │                           #     (PlayerJoin, PlayerMove, BlockBreak, BlockPlace, EntityDamage, ChatMessage,
│   │                           #      ChunkLoad, ServerTick, ...), inspired by Pumpkin + Paper event design.
│   │                           #   - Stable Rust plugin ABI (dynamic libs via `abi_stable` or a versioned FFI),
│   │                           #     plus optional embedded scripting layer as a later phase.
│   │                           #   - Scheduler (sync-to-tick tasks, async tasks), command registration,
│   │                           #     world/entity/player handles with thread-safe access rules.
│   ├── velors-addons/          # FULL Bedrock addon support, modeled on Mojang's BDS behavior:
│   │                           #   - Resource packs: load .mcpack/.zip/folders from `resource_packs/`, serve
│   │                           #     them via the pack chunk download sequence, force-accept option,
│   │                           #     content-key (encrypted pack) support.
│   │                           #   - Behavior packs: parse the data-driven JSON formats from `behavior_packs/`
│   │                           #     — custom entities (components/events), custom items & blocks, recipes,
│   │                           #     loot tables, spawn rules, trade tables — and feed them into velors-registry
│   │                           #     + velors-entity/velors-ai at load time, exactly like BDS applies addons.
│   │                           #   - Script API (tiered/experimental): embed a JS engine (QuickJS or V8) and
│   │                           #     implement the `@minecraft/server` module surface in tiers (Tier 1: world,
│   │                           #     events, entities, players basics; Tier 2: dynamic properties, UI;
│   │                           #     unsupported APIs throw with a clear message). GameTest not required at 1.0.
│   │                           #   - world `world_behavior_packs.json` / `world_resource_packs.json` honored
│   │                           #     for drop-in compatibility with existing BDS worlds.
│   │                           #   Reference: BDS docs (learn.microsoft.com/minecraft/creator), wiki.bedrock.dev,
│   │                           #   Dragonfly & PocketMine resource-pack code, bedrock-samples repo
│   │                           #   (https://github.com/Mojang/bedrock-samples) for canonical JSON schemas.
│   ├── velors-pmmp-compat/     # OPTIONAL, feature-gated PocketMine plugin compatibility layer:
│   │                           #   embeds a PHP interpreter (PHP embed SAPI via `ext-php-rs`/FFI), loads
│   │                           #   .phar/folder plugins from `plugins/pocketmine/`, and provides a shim that
│   │                           #   re-implements the PocketMine-MP API surface (Plugin, Event, Player, Server,
│   │                           #   Scheduler, Command classes) by bridging every call into the native Velors
│   │                           #   plugin API. Events flow both ways through the same event bus. Coverage is
│   │                           #   tiered: Tier 1 = events/commands/scheduler/chat/players, Tier 2 = world &
│   │                           #   inventory APIs, Tier 3 = reflection-heavy internals (documented as
│   │                           #   unsupported). Unsupported API calls fail with a clear log line naming the
│   │                           #   missing method — never silently. Entirely off unless enabled in config.
│   └── velors-telemetry/       # tracing-based logging, TPS/MSPT metrics, per-system timings report
│                               #   (like Paper's /timings), optional Prometheus exporter.
└── docs/                       # mdBook: architecture, protocol notes, plugin guide, config reference
```

### Threading model (the Pumpkin-grade performance core)

- **tokio multi-threaded runtime** for all I/O: UDP socket, RakNet, per-session packet decode/encode.
- **rayon pool** for CPU-bound work: world generation, chunk serialization, lighting, pathfinding batches.
- **Region-based parallel ticking:** the world is partitioned into independent regions (groups of chunks with no cross-border interactions this tick); regions tick in parallel on worker threads; cross-region effects are queued as messages applied at a sync point. (Inspired by Folia's regionizing concept, simplified.)
- Shared state via `DashMap`/`parking_lot` locks with strict lock-ordering documentation; prefer message passing (channels) between subsystems. No `unsafe` unless benchmarked and justified in a comment.
- Fixed 20 TPS tick loop with catch-up and MSPT accounting; everything expensive is either async or budgeted per tick.
- **Thread-safety documentation rule:** every shared structure must explicitly document its ownership model, synchronization strategy, and thread affinity (which thread/pool may touch it, and when) in its doc comment. A shared struct without this documentation is incomplete.
- **Per-subsystem performance budget:** every subsystem (ticking, lighting, AI, physics, chunk sending, ...) must define its expected per-tick CPU budget (documented in the module header and enforced/measured via velors-telemetry timings) and must be designed not to exceed it. Budget overruns show up in the timings report.

### Memory discipline (as important as CPU performance)

- Minimize allocations in hot paths; aggressively reuse buffers (packet encode/decode pools, chunk serialization scratch buffers).
- Prefer stack allocation and fixed-size types where practical; avoid unnecessary `clone()` — clone-storms are treated as bugs.
- Optimize for cache locality: SoA/ECS layouts for entity data, contiguous palettes for chunk storage.
- Track allocation-heavy code with benchmarks; a hot path that allocates per-packet or per-block without justification fails review.

### Key crates to use

`tokio`, `rayon`, `bevy_ecs` (or `hecs`), `dashmap`, `parking_lot`, `serde` + `toml`, `flate2` (zlib raw), `snap` (snappy), `aes-gcm` + `p384` + `jsonwebtoken` (login/encryption), `rusty-leveldb` (with a custom zlib compressor matching leveldb-mcpe), `noise` or hand-rolled noise for worldgen, `tracing`, `criterion` (benchmarks), `thiserror`/`anyhow`.

## CONFIG SYSTEM (a core feature and a selling point, not an afterthought)

The configuration system is one of Velors's flagship features. It must be **more comprehensive and more professional than PocketMine-MP's `pocketmine.yml` + `server.properties` + BDS's `server.properties` COMBINED** — study all three files and make sure every meaningful knob they expose has an equivalent here, plus Velors-specific layers. **Every subsystem/layer can be toggled or tuned** — Velors must run as a full vanilla-like server OR as a stripped-down minigame/lobby core.

### Config architecture rules

1. **Layered sources, strict precedence:** built-in defaults → `velors.toml` → drop-in overrides from `conf.d/*.toml` (merged alphabetically) → environment variables (`VELORS__SERVER__PORT=19133` style, `__` as separator) → CLI flags. Later layers override earlier ones. `velors --print-config` dumps the final merged config with the source of each value.
2. **Config versioning + auto-migration:** the file carries `config-version`. On startup with an older version, Velors migrates it automatically (renames, moved keys, new defaults), writes a `.bak` of the old file, and logs exactly what changed. Users never lose settings on upgrade.
3. **Per-world overrides:** each world directory may contain `velors-world.toml` that overrides `[world.*]`, `[world.generation]`, `[world.ticking]`, `[lighting]`, `[entities]`, `[spawn-limits]`, and `[gamerules]` for that world only. Multi-world servers configure each world independently.
4. **Presets:** `preset = "vanilla" | "lobby" | "pvp" | "creative" | "custom"` applies a named bundle of defaults BEFORE user keys are applied (lobby = no generation, no mobs, no lighting recompute, aggressive chunk cache; pvp = tuned knockback, no mob AI; etc.). Users see and override everything.
5. **Hot-reload classes:** every key is annotated in code as `hot` (applies live via file-watch or `/velors reload`), `soft` (applies to new sessions/worlds), or `restart` (needs restart). `/velors reload` reports which changed keys took effect and which need a restart. No silent behavior.
6. **Typed and validated:** typed structs with `serde(deny_unknown_fields)`, range/enum validation with helpful errors ("`chunks.send-per-tick` must be 1–64, got 0"), sane defaults, `--check-config` CLI flag that validates and exits.
7. **Self-documenting:** the default generated file has a short comment on EVERY key (what it does, unit, default, hot-reload class). The mdBook config reference is generated from the same source of truth so docs never drift.
8. **Every toggle actually gates code:** each on/off switch must gate a real code path (compile-time features for big layers where reasonable + runtime flags), and every toggle is tested in both states.

### Minimum structure (extend it, don't shrink it)

```toml
config-version = 1
preset = "vanilla"          # vanilla | lobby | pvp | creative | custom

[server]
address = "0.0.0.0"
port = 19132
port-v6 = 19133             # IPv6 dual-stack, empty = disabled
motd = "A Velors Server"
sub-motd = "velors.dev"
max-players = 100
xbox-auth = true
online-mode = true
view-distance = 10          # chunks
tick-rate = 20
language = "en_US"          # server-side message locale
shutdown-message = "Server closed"

[network]
mtu = 1400
compression = "snappy"      # snappy | zlib | none
compression-threshold = 256 # bytes; packets smaller than this are sent uncompressed
compression-level = 6       # zlib only, 1-9
encryption = true
timeout-secs = 30
rate-limit-packets-per-sec = 500   # per-session flood protection
rate-limit-bytes-per-sec = 262144
max-sessions-per-ip = 3
motd-refresh-ticks = 20

[network.proxy]             # WaterdogPE downstream support
enabled = false
trusted-proxies = ["127.0.0.1"]   # only these IPs may forward player identity
accept-transfers = true

[network.query]
enabled = true              # GS4 server list query
port = 19132

[network.rcon]
enabled = false             # remote console
port = 25575
password = ""               # empty = refuse to start with rcon enabled
max-connections = 2

[logging]
level = "info"              # trace | debug | info | warn | error
file = "logs/velors.log"
rotate-max-size-mb = 32
rotate-keep = 10
log-ips = true              # false = mask player IPs in logs (privacy/GDPR)
console-colors = true

[performance]
worker-threads = 0          # 0 = auto (num_cpus)
async-io-threads = 0
region-ticking = true
chunk-gen-threads = 0
entity-tick-budget-ms = 10  # per-tick CPU budget, enforced via timings
pathfinding-budget-ms = 4
max-chunk-sends-per-tick = 4

[watchdog]
enabled = true
stall-warn-ms = 5000        # log thread dump if a tick stalls this long
stall-kill-ms = 60000       # 0 = never force-shutdown

[world]
name = "world"
seed = ""                   # empty = random
default-gamemode = "survival"
difficulty = "normal"
spawn-protection = 16
force-gamemode = false
load-worlds = []            # extra worlds to load at startup (multi-world)

[world.autosave]
enabled = true
interval-secs = 300
async = true                # save off-thread, never stall the tick loop
on-shutdown = true

[world.backups]
enabled = false
interval-mins = 60
keep = 24
directory = "backups"
compress = true

[world.generation]
enabled = true              # false → NO generation at all: only pre-existing chunks load (lobby servers)
generator = "vanilla"       # vanilla | flat | void | plugin-provided id
structures = true
caves = true
ores = true

[world.ticking]
random-tick-speed = 3
block-updates = true
liquids = true              # disable fluid flow entirely if false
fire-spread = true

[gamerules]                 # vanilla gamerules, applied at world load, overridable per world
do-daylight-cycle = true
do-weather-cycle = true
do-mob-loot = true
do-tile-drops = true
keep-inventory = false
pvp = true
show-coordinates = false

[lighting]
enabled = true              # false → full-bright serverside skip (huge perf win for some servers)
async = true

[entities]
enabled = true
mob-spawning = true
mob-ai = true               # false → mobs exist but don't think (PvP arenas)
max-entities-per-chunk = 64
item-despawn-ticks = 6000
item-merge-radius = 1.5

[spawn-limits]              # per-category caps like pocketmine.yml
monsters = 70
animals = 10
water = 5
ambient = 15

[physics]
server-authoritative-movement = "server-auth-with-rewind"  # or "client-auth"
knockback = { horizontal = 0.4, vertical = 0.4 }           # PvP tuning like pmmp forks
attack-cooldown = false                                     # bedrock-style pvp by default

[anticheat]
enabled = true
max-speed-tolerance = 1.2   # multiplier over vanilla max speed before correction
reach-limit = 3.1           # blocks, creative gets +
fly-check = true
action = "correct"          # correct | kick | log-only

[chat]
enabled = true
format = "<{name}> {message}"   # plugin-overridable
max-length = 512
rate-limit-msgs-per-10s = 10    # spam protection
mute-file = "mutes.json"

[player-data]
enabled = true              # persist player data (position, inventory, health)
directory = "players"
format = "nbt"              # nbt | json (json for debugging)

[commands]
enabled = true
vanilla-commands = true
send-usage-on-error = true

[permissions]
default-op-level = 0
ops-file = "ops.json"
whitelist = false
whitelist-file = "whitelist.json"
bans-file = "bans.json"
ip-bans-file = "ip-bans.json"

[resource-packs]
enabled = true
force-accept = false
directory = "resource_packs"
max-chunk-size-kb = 100     # pack download chunk size

[behavior-packs]
enabled = true              # data-driven addons: custom entities/items/blocks/recipes/loot/spawn rules
directory = "behavior_packs"
honor-world-pack-json = true # apply world_behavior_packs.json / world_resource_packs.json like BDS

[behavior-packs.scripting]
enabled = false             # experimental @minecraft/server Script API (embedded JS engine)
engine = "quickjs"          # quickjs | v8
watchdog-ms = 50            # kill a script tick handler exceeding this

[plugins]
enabled = true
directory = "plugins"

[plugins.pocketmine-compat]
enabled = false             # experimental: load PocketMine-MP plugins via embedded PHP shim
directory = "plugins/pocketmine"
strict = false              # true = refuse to load a plugin that uses unsupported APIs

[protocol]
versions = ["1.21.50"]      # additional versions become active when a protocol-adapter plugin provides them

[chunks]
send-per-tick = 4
ticking-radius = 4
async-serialization = true
max-loaded-per-player = 0   # 0 = unlimited
compression-cache = true    # cache encoded chunk packets for reuse across players

[memory]
world-cache-size-mb = 256
unload-unused-chunks-after-secs = 300
garbage-collection-period-ticks = 0
low-memory-threshold-mb = 0 # 0 = off; below this, trigger aggressive unload + warn

[metrics]
timings = true              # per-system timings like Paper /timings
prometheus = false
prometheus-port = 9464

[debug]
packet-logging = false
packet-log-filter = []      # e.g. ["MovePlayer", "Text"] — log only these
verbose-errors = false
dump-invalid-packets = false # write undecodable packets to disk for bug reports
```

## DEVELOPMENT PHASES — one phase at a time, but designed with ALL phases in mind

Work through the phases in order, and keep going continuously — do NOT stop after each phase to wait for the user to test, and do NOT pause asking whether to continue. Deliver phase after phase until the project is complete; the user tests locally in parallel and reports errors back for fixing.

**Forward-aware design (critical):** while implementing phase N, you must already know what phases N+1…12 will demand from it, and design accordingly. A later phase must NEVER hit a wall caused by an earlier phase being incomplete or too narrow — e.g. Phase 7 (physics/PvP) failing because Phase 2's session layer or Phase 3's chunk plumbing was built without hooks it needs. Concretely: every layer exposes trait-based extension points sized for the FINAL feature set (proxy support, multi-version adapters, addons, plugin packet interception), data structures carry the fields later phases need (even if unused yet, documented as such), and nothing is hard-coded in a way a later phase would have to rip out. If you realize an earlier phase's design blocks a later one, go back and fix the earlier layer properly instead of hacking around it.

Each phase ends with: compiling code, unit tests, an integration test where applicable, and a short `PHASE_NOTES.md` entry describing design decisions + which reference project guided them.

- **Phase 0 — Skeleton:** workspace, CI (fmt, clippy `-D warnings`, test), config crate with the FULL layered config system described above (sources, migration, presets, hot-reload classes, `--check-config`, `--print-config`), logging. ✅ *Accept: binary starts, loads layered config, prints banner; `--print-config` shows merged values with sources.*
- **Phase 1 — RakNet:** full transport per RakLib/go-raknet (built on/extending bedrock-rs per the usage protocol). ✅ *Accept: server appears in Bedrock LAN/server list with MOTD (unconnected ping), and a raknet echo test passes.*
- **Phase 2 — Login & session:** batch framing, network settings + compression negotiation, login JWT chain verification, encryption handshake, resource pack sequence (empty), PlayStatus. Includes the `[network.proxy]` path (WaterdogPE downstream login handling). ✅ *Accept: real 1.21.50 client reaches "Locating server → Building terrain" without disconnect — both direct AND through a WaterdogPE proxy.*
- **Phase 3 — Join the void:** StartGame with correct registries (from velors-registry), creative content, biome definitions, empty flat chunks, chunk radius handling, player spawns. ✅ *Accept: client fully spawns in a flat/void world and can fly around; chunks stream by distance.*
- **Phase 4 — World storage:** LevelDB load/save of real Bedrock worlds, subchunk codec, block get/set, block placement/breaking synced. ✅ *Accept: open an existing Bedrock world, break & place blocks, restart, changes persist.*
- **Phase 5 — Worldgen:** vanilla-style generator (terrain, biomes, caves, ores), flat/void generators, fully parallel, all behind `[world.generation]` toggles. ✅ *Accept: new seed generates coherent overworld terrain at >X chunks/sec (benchmark), deterministic per seed.*
- **Phase 6 — Entities & items:** ECS, entity spawn/sync, item entities, inventories + ItemStackRequest transactions, crafting basics. The inventory system must be COMPLETE — every vanilla item registered and functioning correctly (use, place, consume, durability, stacking rules, tool tiers, armor slots, offhand, containers), AND **every vanilla inventory UI implemented**: crafting table, furnace/blast furnace/smoker, anvil, grindstone, enchanting table, smithing table, loom, stonecutter, cartography table, brewing stand, beacon, villager trading, chest/barrel/shulker/ender chest, hopper/dropper/dispenser. Item/inventory behavior studied from Paper's very complete item code and PocketMine's transaction handling, understood and rewritten correctly in Rust. ✅ *Accept: drop/pick items, move items in inventory, craft a recipe; each listed UI opens and performs its vanilla function; item behaviors match vanilla.*
- **Phase 7 — Physics, movement & PvP:** collision, movement validation (PocketMine-inspired), knockback/damage/armor, projectiles. ✅ *Accept: two clients can fight; knockback/damage match expected values; illegal movement is corrected.*
- **Phase 8 — Mob AI:** goal system + A* pathfinding (Paper-inspired), first mob set (zombie, skeleton, cow, pig, creeper), spawning rules, all gated by `[entities]` config. ✅ *Accept: zombies path to and attack players; passive mobs wander; AI can be disabled via config.*
- **Phase 9 — Commands & admin:** full command engine + vanilla command set, permissions, whitelist/ban, autocomplete packet. ✅ *Accept: in-game autocomplete works; the listed vanilla commands function.*
- **Phase 10 — Plugin API & polish:** event bus, plugin loading, scheduler, docs (mdBook), timings/metrics, example plugins (welcome-message, simple minigame). The native API must be complete enough to build a serious production server: full read/write access to worlds, blocks, entities, players, inventories, scoreboards, forms, permissions, custom commands, custom items/blocks registration, network packet interception hooks, and async task support. ✅ *Accept: example plugin compiles against the API, receives events, registers a command, and a small minigame plugin (spawn, kit, arena teleport, win detection) is buildable with no engine forking.*
- **Phase 11 — PocketMine compatibility layer (experimental, after 10 is solid):** implement `velors-pmmp-compat` per the crate description — PHP embed, API shim bridged to the native plugin API, tiered coverage, clear failure messages. Be honest in docs: this runs *real PHP plugins on a shim*, it is not a magic translator; Tier 3 plugins won't work. ✅ *Accept: a set of popular simple pmmp plugins (e.g. a chat formatter, a /warp style teleport plugin, a scheduler-based announcer) load and function unmodified.*
- **Phase 12 — Addons (resource + behavior packs, BDS-style):** implement `velors-addons` per the crate description. Sub-order: 12a resource pack serving (client receives & applies packs), 12b data-driven behavior packs (custom entity from JSON spawns with working components; custom item/block/recipe/loot registered), 12c experimental Script API tier 1. Performance rule: addon content compiles into the same registry/ECS structures as vanilla content at load time — zero per-tick JSON parsing or reflection. ✅ *Accept: drop an off-the-shelf addon (e.g. a simple custom-mob addon from bedrock-samples style) into the folders, restart, and it works on a real client like it would on BDS.*

## QUALITY BAR (non-negotiable)

1. **Write like a senior engineer, not like an AI.** Code must be self-documenting: clear names, small functions, trait-based abstractions, dependency-inverted layers so every subsystem is replaceable and extensible (protocol adapters, generators, AI goals, storage backends are all traits). Design for the next 5 years of features, not just this phase.
2. **Comment discipline:** comments are RARE and SHORT — only where the logic is genuinely non-obvious (a vanilla formula, a protocol quirk, a lock-ordering rule). One line, to the point. NEVER write the typical AI noise: no restating what the code obviously does, no long tutorial paragraphs, no comment on every block. Reference attribution goes ONCE per module in the `//!` header (e.g. `//! Knockback math per PocketMine Living::attack`), not sprinkled through the code. If a vanilla behavior can't be traced to a reference, mark `// TODO(verify-vanilla)` — never guess silently.
3. **No verbatim copying** from any reference repo. Read → understand → re-design in idiomatic Rust.
4. **Never perform line-by-line translation from Java, PHP, or Go.** Extract behavior, architecture, and algorithms ONLY, then redesign them as idiomatic Rust: ownership instead of shared mutable object graphs, enums + pattern matching instead of class hierarchies, traits instead of inheritance, iterators/slices instead of allocation-heavy loops, zero-copy where it matters. Java-shaped or PHP-shaped Rust (Arc<Mutex<>> everywhere, getter/setter classes, clone-storms) is a bug even if it compiles. The reference tells you WHAT the behavior is; Rust best practices decide HOW it's written.
5. **Real logic only — no imaginary code.** Every mechanic must be grounded in a reference implementation or official docs, and every line must be written to actually work: correct real-world logic, optimized and performance-conscious, as close to bug-free as achievable on the first pass. Never emit plausible-looking guesswork, stub math, or hand-waved packet handling. There is no test-and-fix loop between you and a running client — write it as if it ships directly to production.
6. **Packet robustness:** a malformed packet must never panic the server — disconnect that session with a logged reason. **Unknown packets must never crash the server**; unsupported/unknown packets are safely ignored or rejected according to protocol rules (and optionally dumped to disk via `[debug]` for bug reports).
7. **Determinism:** world generation, random ticks, and game mechanics must remain deterministic for identical seeds and inputs. Determinism is covered by tests (same seed → identical chunks; same input sequence → identical simulation results).
8. Tests: unit tests per codec/algorithm, packet round-trip tests, worldgen determinism tests, and integration tests using scripted clients (PrismarineJS/bedrock-protocol) in CI.
9. `cargo clippy -D warnings`, `cargo fmt` clean, benchmarks with `criterion` for hot paths (chunk encode, noise, raknet throughput).
10. Errors: `thiserror` typed errors per crate.
11. Every config toggle must be tested in both states.
12. Protocol constants (packet IDs, version numbers, block palette) are generated or centralized — never scattered magic numbers.
13. **API stability:** the public Rust plugin API is semver-stable from v0.1 and must remain stable across releases whenever possible; breaking it requires a documented migration note.
14. **Documentation:** every public crate, trait, type, and API function carries rustdoc documentation (`#![deny(missing_docs)]` on public crates). mdBook covers architecture, protocol notes, plugin guide, and the (generated) config reference.
15. **Self-review rule:** before declaring any subsystem complete, review it explicitly for correctness, performance, memory usage, API consistency, and future extensibility — and record the review outcome in `PHASE_NOTES.md`.

## HOW TO WORK (instructions to the AI in each session)

1. First session only: perform STEP ZERO (clone all reference repos into `references/`).
2. State the current phase, its acceptance criteria, and which LATER phases constrain its design (forward-aware design).
3. List which reference repositories/files you are basing this phase's design on — open and read them, don't recall them. For any networking/protocol/NBT/RakNet work, ALSO state what bedrock-rs already provides for it and what you must extend or fill in (per the BEDROCK-RS USAGE PROTOCOL).
4. Present the module design briefly, then implement it fully — complete code, no placeholders like "// rest of implementation".
5. Write the tests, run them, fix issues.
6. Update `PHASE_NOTES.md` and the mdBook docs.
7. Write a one-paragraph summary, then IMMEDIATELY continue to the next phase in the same run. Do not stop to show output for approval, do not wait for the user to test, do not ask "shall I continue?". Keep delivering phases back-to-back until all phases are done. The bar for each phase is code correct enough to run without a test loop: real logic, referenced behavior, performance-conscious.

## VISION

The objective is not merely to recreate PocketMine, Pumpkin, or Paper. The objective is to produce **the definitive open-source Minecraft Bedrock server software in Rust** — combining the strongest aspects of every reference project (PocketMine's completeness, Pumpkin's Rust-native performance core, Paper's gameplay correctness, BDS's authoritative behavior, Dragonfly's clean API design) into a single production-grade implementation that the Bedrock community can build on for the next decade.

---

**Start now with STEP ZERO, then Phase 0, and continue through every phase without stopping.**
