//! Per-key metadata: documentation and hot-reload class for every config key.
//!
//! This table is the single source of truth the generated default file, the
//! `--print-config` dump, unknown-key detection, reload classification, and the
//! mdBook config reference are all derived from. Tests assert it stays in exact
//! sync with the typed model — a key added to one without the other fails CI.

use std::fmt;

/// When a change to a key takes effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReloadClass {
    /// Applies live via file-watch or `/velors reload`.
    Hot,
    /// Applies to new sessions/worlds/connections only.
    Soft,
    /// Requires a server restart.
    Restart,
}

impl fmt::Display for ReloadClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Hot => "hot",
            Self::Soft => "soft",
            Self::Restart => "restart",
        })
    }
}

/// Metadata for one leaf config key.
#[derive(Debug, Clone, Copy)]
pub struct KeyMeta {
    /// Dotted kebab-case path, e.g. `server.max-players`.
    pub path: &'static str,
    /// When a change takes effect.
    pub reload: ReloadClass,
    /// One-line description (what it does, unit if any).
    pub doc: &'static str,
}

/// Looks up metadata for a dotted key path.
pub fn find(path: &str) -> Option<&'static KeyMeta> {
    SCHEMA.iter().find(|m| m.path == path)
}

/// One-line descriptions for each table section, in generated-file order.
pub const SECTION_DOCS: &[(&str, &str)] = &[
    ("server", "Core server identity and limits."),
    (
        "network",
        "Transport, compression, encryption, and rate limiting.",
    ),
    (
        "network.proxy",
        "Running as a WaterdogPE downstream. Identity forwarding only from trusted-proxies.",
    ),
    ("network.query", "GS4 server list query."),
    (
        "network.rcon",
        "Remote console. Refuses to start when enabled without a password.",
    ),
    ("logging", "Log output. File logs rotate by size."),
    (
        "performance",
        "Thread pools and per-tick CPU budgets (enforced via timings).",
    ),
    ("watchdog", "Stalled-tick detection."),
    (
        "world",
        "Default world. Any world dir may override world/gamerules/lighting/entities/spawn-limits via velors-world.toml.",
    ),
    ("world.autosave", "Periodic asynchronous saving."),
    ("world.backups", "Scheduled world backups."),
    (
        "world.generation",
        "Terrain generation. Disable entirely for lobby servers.",
    ),
    ("world.ticking", "Block and liquid ticking."),
    ("gamerules", "Vanilla gamerules, applied at world load."),
    ("lighting", "Server-side lighting engine."),
    ("entities", "Entity systems."),
    ("spawn-limits", "Per-category mob caps."),
    ("physics", "Movement and combat."),
    (
        "physics.knockback",
        "PvP knockback tuning (blocks/tick impulse).",
    ),
    ("anticheat", "Server-side movement/combat validation."),
    ("chat", "Chat relay, formatting, and spam protection."),
    ("player-data", "Player data persistence."),
    ("commands", "Command engine."),
    ("permissions", "Operators, whitelist, and bans."),
    ("resource-packs", "Resource pack serving."),
    ("behavior-packs", "Data-driven addons (BDS-style)."),
    (
        "behavior-packs.scripting",
        "Experimental @minecraft/server Script API.",
    ),
    ("plugins", "Native plugin loading."),
    (
        "plugins.pocketmine-compat",
        "Experimental PocketMine-MP plugin shim (embedded PHP).",
    ),
    ("protocol", "Protocol versions served."),
    ("chunks", "Chunk streaming and caching."),
    ("memory", "Cache ceilings and unload policy."),
    ("metrics", "Timings and Prometheus exporter."),
    ("debug", "Developer diagnostics."),
];

const fn key(path: &'static str, reload: ReloadClass, doc: &'static str) -> KeyMeta {
    KeyMeta { path, reload, doc }
}

use ReloadClass::{Hot, Restart, Soft};

/// Every leaf key, in the order the generated default file lists them.
pub const SCHEMA: &[KeyMeta] = &[
    key(
        "config-version",
        Restart,
        "Config format version; migrated automatically on upgrade.",
    ),
    key(
        "preset",
        Restart,
        "Bundle of defaults applied before your keys: vanilla | lobby | pvp | creative | custom.",
    ),
    // [server]
    key("server.address", Restart, "IPv4 bind address."),
    key("server.port", Restart, "UDP port for IPv4."),
    key(
        "server.port-v6",
        Restart,
        "UDP port for IPv6 dual-stack; 0 disables IPv6.",
    ),
    key(
        "server.motd",
        Hot,
        "First MOTD line shown in the server list.",
    ),
    key(
        "server.sub-motd",
        Hot,
        "Second MOTD line shown in the server list.",
    ),
    key("server.max-players", Hot, "Maximum concurrent players."),
    key(
        "server.xbox-auth",
        Restart,
        "Require Xbox Live authentication (default off for LAN; true for production).",
    ),
    key(
        "server.online-mode",
        Restart,
        "Verify login chains against Mojang's root key (default off for LAN; true for production).",
    ),
    key("server.view-distance", Soft, "View distance in chunks."),
    key(
        "server.tick-rate",
        Restart,
        "Simulation ticks per second (vanilla: 20).",
    ),
    key("server.language", Soft, "Server-side message locale."),
    key(
        "server.shutdown-message",
        Hot,
        "Disconnect message shown on shutdown.",
    ),
    // [network]
    key(
        "network.mtu",
        Restart,
        "Maximum RakNet datagram size, bytes (576-1492).",
    ),
    key(
        "network.compression",
        Soft,
        "Batch compression algorithm: snappy | zlib | none.",
    ),
    key(
        "network.compression-threshold",
        Soft,
        "Packets smaller than this many bytes are sent uncompressed.",
    ),
    key(
        "network.compression-level",
        Soft,
        "zlib compression level (1-9); ignored for snappy.",
    ),
    key(
        "network.encryption",
        Soft,
        "Encrypt sessions after login (ECDH -> AES-GCM).",
    ),
    key(
        "network.timeout-secs",
        Hot,
        "Seconds of silence before a session is dropped.",
    ),
    key(
        "network.rate-limit-packets-per-sec",
        Hot,
        "Per-session inbound packet budget per second.",
    ),
    key(
        "network.rate-limit-bytes-per-sec",
        Hot,
        "Per-session inbound byte budget per second.",
    ),
    key(
        "network.max-sessions-per-ip",
        Hot,
        "Maximum simultaneous sessions from one IP.",
    ),
    key(
        "network.motd-refresh-ticks",
        Hot,
        "Ticks between refreshes of the cached MOTD pong payload.",
    ),
    // [network.proxy]
    key(
        "network.proxy.enabled",
        Restart,
        "Accept proxy-forwarded player identity (WaterdogPE downstream).",
    ),
    key(
        "network.proxy.trusted-proxies",
        Hot,
        "Only these IPs may forward player identity.",
    ),
    key(
        "network.proxy.accept-transfers",
        Hot,
        "Handle TransferPacket-based server switching.",
    ),
    // [network.query]
    key(
        "network.query.enabled",
        Restart,
        "Answer GS4 server list query packets.",
    ),
    key(
        "network.query.port",
        Restart,
        "Query port (usually the game port).",
    ),
    // [network.rcon]
    key("network.rcon.enabled", Restart, "Accept RCON connections."),
    key("network.rcon.port", Restart, "RCON TCP port."),
    key(
        "network.rcon.password",
        Soft,
        "RCON password; empty refuses to start with rcon enabled.",
    ),
    key(
        "network.rcon.max-connections",
        Hot,
        "Maximum simultaneous RCON connections.",
    ),
    // [logging]
    key(
        "logging.level",
        Hot,
        "Minimum level written to outputs: trace | debug | info | warn | error.",
    ),
    key(
        "logging.file",
        Restart,
        "Log file path; empty disables file logging.",
    ),
    key(
        "logging.rotate-max-size-mb",
        Hot,
        "Rotate the log file when it exceeds this many MiB.",
    ),
    key(
        "logging.rotate-keep",
        Hot,
        "Rotated files kept before the oldest is deleted.",
    ),
    key(
        "logging.log-ips",
        Hot,
        "false masks player IPs in logs (privacy/GDPR).",
    ),
    key(
        "logging.console-colors",
        Restart,
        "ANSI colors on the console.",
    ),
    // [performance]
    key(
        "performance.worker-threads",
        Restart,
        "CPU worker threads; 0 = number of cores.",
    ),
    key(
        "performance.async-io-threads",
        Restart,
        "Async I/O threads; 0 = runtime default.",
    ),
    key(
        "performance.region-ticking",
        Restart,
        "Tick independent world regions in parallel.",
    ),
    key(
        "performance.chunk-gen-threads",
        Restart,
        "World generation threads; 0 = share the worker pool.",
    ),
    key(
        "performance.entity-tick-budget-ms",
        Hot,
        "Per-tick CPU budget for entity ticking, ms.",
    ),
    key(
        "performance.pathfinding-budget-ms",
        Hot,
        "Per-tick CPU budget for pathfinding, ms.",
    ),
    key(
        "performance.max-chunk-sends-per-tick",
        Hot,
        "Upper bound on chunk packets sent per tick across all players.",
    ),
    // [watchdog]
    key("watchdog.enabled", Hot, "Watch the tick loop for stalls."),
    key(
        "watchdog.stall-warn-ms",
        Hot,
        "Log a thread dump when a tick stalls this long, ms.",
    ),
    key(
        "watchdog.stall-kill-ms",
        Hot,
        "Force-shutdown after a stall this long, ms; 0 = never.",
    ),
    // [world]
    key(
        "world.name",
        Restart,
        "Directory name of the default world.",
    ),
    key("world.seed", Restart, "World seed; empty = random."),
    key(
        "world.default-gamemode",
        Soft,
        "Game mode for new players: survival | creative | adventure | spectator.",
    ),
    key(
        "world.difficulty",
        Hot,
        "World difficulty: peaceful | easy | normal | hard.",
    ),
    key(
        "world.spawn-protection",
        Hot,
        "Radius in blocks around spawn where only operators may build; 0 disables.",
    ),
    key(
        "world.force-gamemode",
        Soft,
        "Force every player into the default game mode on join.",
    ),
    key(
        "world.load-worlds",
        Restart,
        "Extra worlds loaded at startup (multi-world).",
    ),
    // [world.autosave]
    key(
        "world.autosave.enabled",
        Hot,
        "Save periodically while running.",
    ),
    key(
        "world.autosave.interval-secs",
        Hot,
        "Seconds between autosaves.",
    ),
    key(
        "world.autosave.async",
        Hot,
        "Save off-thread; never stalls the tick loop.",
    ),
    key(
        "world.autosave.on-shutdown",
        Hot,
        "Always save on shutdown.",
    ),
    // [world.backups]
    key("world.backups.enabled", Hot, "Take scheduled backups."),
    key(
        "world.backups.interval-mins",
        Hot,
        "Minutes between backups.",
    ),
    key(
        "world.backups.keep",
        Hot,
        "Backups kept before the oldest is deleted.",
    ),
    key(
        "world.backups.directory",
        Restart,
        "Directory backups are written to.",
    ),
    key("world.backups.compress", Hot, "Compress backup archives."),
    // [world.generation]
    key(
        "world.generation.enabled",
        Soft,
        "false = no generation at all; only pre-existing chunks load.",
    ),
    key(
        "world.generation.generator",
        Restart,
        "Generator id: vanilla | flat | void | plugin-provided id.",
    ),
    key(
        "world.generation.structures",
        Soft,
        "Generate structures (villages, mineshafts, ...).",
    ),
    key("world.generation.caves", Soft, "Carve caves and ravines."),
    key("world.generation.ores", Soft, "Place ore veins."),
    // [world.ticking]
    key(
        "world.ticking.random-tick-speed",
        Hot,
        "Random ticks per subchunk per tick (crop growth etc.); 0 disables.",
    ),
    key(
        "world.ticking.block-updates",
        Hot,
        "Process scheduled block updates.",
    ),
    key(
        "world.ticking.liquids",
        Hot,
        "Fluid flow; false freezes all liquids.",
    ),
    key(
        "world.ticking.fire-spread",
        Hot,
        "Fire spreading and burning.",
    ),
    // [gamerules]
    key(
        "gamerules.do-daylight-cycle",
        Hot,
        "Day/night cycle advances.",
    ),
    key(
        "gamerules.do-weather-cycle",
        Hot,
        "Weather changes over time.",
    ),
    key("gamerules.do-mob-loot", Hot, "Mobs drop loot."),
    key(
        "gamerules.do-tile-drops",
        Hot,
        "Blocks drop items when broken.",
    ),
    key(
        "gamerules.keep-inventory",
        Hot,
        "Players keep inventory on death.",
    ),
    key("gamerules.pvp", Hot, "Players can damage each other."),
    key(
        "gamerules.show-coordinates",
        Hot,
        "Show coordinates on clients.",
    ),
    // [lighting]
    key(
        "lighting.enabled",
        Soft,
        "false skips server-side light recomputation entirely.",
    ),
    key(
        "lighting.async",
        Soft,
        "Propagate light asynchronously off the tick thread.",
    ),
    // [entities]
    key(
        "entities.enabled",
        Soft,
        "Master switch for all non-player entities.",
    ),
    key("entities.mob-spawning", Hot, "Natural mob spawning."),
    key(
        "entities.mob-ai",
        Hot,
        "false = mobs exist but don't think (PvP arenas).",
    ),
    key(
        "entities.max-entities-per-chunk",
        Hot,
        "Cap on entities per chunk before spawns are refused.",
    ),
    key(
        "entities.item-despawn-ticks",
        Hot,
        "Ticks before a dropped item despawns (6000 = 5 minutes).",
    ),
    key(
        "entities.item-merge-radius",
        Hot,
        "Radius in blocks within which dropped item stacks merge.",
    ),
    // [spawn-limits]
    key("spawn-limits.monsters", Hot, "Hostile mob cap."),
    key("spawn-limits.animals", Hot, "Passive animal cap."),
    key("spawn-limits.water", Hot, "Water creature cap."),
    key("spawn-limits.ambient", Hot, "Ambient creature (bat) cap."),
    // [physics]
    key(
        "physics.server-authoritative-movement",
        Soft,
        "Movement authority: server-auth-with-rewind | server-auth | client-auth.",
    ),
    key(
        "physics.attack-cooldown",
        Hot,
        "Java-style 1.9 attack cooldown; false = Bedrock-style PvP.",
    ),
    key(
        "physics.knockback.horizontal",
        Hot,
        "Horizontal knockback strength.",
    ),
    key(
        "physics.knockback.vertical",
        Hot,
        "Vertical knockback strength.",
    ),
    // [anticheat]
    key(
        "anticheat.enabled",
        Hot,
        "Validate movement and combat server-side.",
    ),
    key(
        "anticheat.max-speed-tolerance",
        Hot,
        "Multiplier over vanilla max speed tolerated before action.",
    ),
    key(
        "anticheat.reach-limit",
        Hot,
        "Melee reach limit in blocks (creative gets a bonus).",
    ),
    key("anticheat.fly-check", Hot, "Detect unauthorized flight."),
    key(
        "anticheat.action",
        Hot,
        "On detection: correct | kick | log-only.",
    ),
    // [chat]
    key("chat.enabled", Hot, "Relay player chat."),
    key(
        "chat.format",
        Hot,
        "Message template; {name} and {message} are substituted.",
    ),
    key(
        "chat.max-length",
        Hot,
        "Maximum accepted message length in characters.",
    ),
    key(
        "chat.rate-limit-msgs-per-10s",
        Hot,
        "Messages allowed per player per 10 seconds.",
    ),
    key("chat.mute-file", Restart, "File persisting muted players."),
    // [player-data]
    key(
        "player-data.enabled",
        Soft,
        "Persist player data (position, inventory, health).",
    ),
    key(
        "player-data.directory",
        Restart,
        "Directory player files are stored in.",
    ),
    key(
        "player-data.format",
        Soft,
        "Serialization format: nbt | json (json for debugging).",
    ),
    // [commands]
    key("commands.enabled", Restart, "Enable the command engine."),
    key(
        "commands.vanilla-commands",
        Restart,
        "Register the vanilla command set.",
    ),
    key(
        "commands.send-usage-on-error",
        Hot,
        "Reply with usage text on malformed commands.",
    ),
    // [permissions]
    key(
        "permissions.default-op-level",
        Soft,
        "Permission level for non-operator players (0-4).",
    ),
    key("permissions.ops-file", Restart, "Operator list file."),
    key(
        "permissions.whitelist",
        Hot,
        "Only whitelisted players may join.",
    ),
    key("permissions.whitelist-file", Restart, "Whitelist file."),
    key("permissions.bans-file", Restart, "Player ban file."),
    key("permissions.ip-bans-file", Restart, "IP ban file."),
    // [resource-packs]
    key(
        "resource-packs.enabled",
        Soft,
        "Serve resource packs to clients.",
    ),
    key(
        "resource-packs.force-accept",
        Soft,
        "Refuse clients that decline the packs.",
    ),
    key(
        "resource-packs.directory",
        Restart,
        "Directory scanned for .mcpack/.zip/folder packs.",
    ),
    key(
        "resource-packs.max-chunk-size-kb",
        Soft,
        "Pack download chunk size, KiB.",
    ),
    // [behavior-packs]
    key(
        "behavior-packs.enabled",
        Restart,
        "Load data-driven addons (custom entities/items/blocks/recipes).",
    ),
    key(
        "behavior-packs.directory",
        Restart,
        "Directory scanned for behavior packs.",
    ),
    key(
        "behavior-packs.honor-world-pack-json",
        Restart,
        "Apply world_behavior_packs.json / world_resource_packs.json like BDS.",
    ),
    // [behavior-packs.scripting]
    key(
        "behavior-packs.scripting.enabled",
        Restart,
        "Run behavior pack scripts (experimental).",
    ),
    key(
        "behavior-packs.scripting.engine",
        Restart,
        "JavaScript engine: quickjs | v8.",
    ),
    key(
        "behavior-packs.scripting.watchdog-ms",
        Hot,
        "Kill a script tick handler exceeding this many ms.",
    ),
    // [plugins]
    key("plugins.enabled", Restart, "Load native plugins."),
    key(
        "plugins.directory",
        Restart,
        "Directory scanned for plugins.",
    ),
    // [plugins.pocketmine-compat]
    key(
        "plugins.pocketmine-compat.enabled",
        Restart,
        "Load PocketMine-MP plugins via the embedded PHP shim (experimental).",
    ),
    key(
        "plugins.pocketmine-compat.directory",
        Restart,
        "Directory scanned for .phar/folder plugins.",
    ),
    key(
        "plugins.pocketmine-compat.strict",
        Restart,
        "true = refuse to load plugins that use unsupported APIs.",
    ),
    // [protocol]
    key(
        "protocol.versions",
        Soft,
        "Game versions accepted; extra versions need an adapter plugin.",
    ),
    // [chunks]
    key(
        "chunks.send-per-tick",
        Hot,
        "Chunk packets sent per player per tick (1-64).",
    ),
    key(
        "chunks.ticking-radius",
        Soft,
        "Radius in chunks around players where blocks/entities tick.",
    ),
    key(
        "chunks.async-serialization",
        Soft,
        "Serialize chunks off-thread.",
    ),
    key(
        "chunks.max-loaded-per-player",
        Hot,
        "Cap on chunks kept loaded per player; 0 = unlimited.",
    ),
    key(
        "chunks.compression-cache",
        Soft,
        "Cache encoded chunk packets for reuse across players.",
    ),
    // [memory]
    key(
        "memory.world-cache-size-mb",
        Hot,
        "In-memory chunk cache budget, MiB.",
    ),
    key(
        "memory.unload-unused-chunks-after-secs",
        Hot,
        "Unload chunks unused for this many seconds.",
    ),
    key(
        "memory.garbage-collection-period-ticks",
        Hot,
        "Period of explicit cache-trim passes, ticks; 0 = disabled.",
    ),
    key(
        "memory.low-memory-threshold-mb",
        Hot,
        "Below this many free MiB, aggressively unload and warn; 0 = off.",
    ),
    // [metrics]
    key(
        "metrics.timings",
        Hot,
        "Collect per-system timings (like Paper's /timings).",
    ),
    key(
        "metrics.prometheus",
        Restart,
        "Expose a Prometheus scrape endpoint.",
    ),
    key("metrics.prometheus-port", Restart, "Prometheus HTTP port."),
    // [debug]
    key(
        "debug.packet-logging",
        Hot,
        "Log every packet sent/received.",
    ),
    key(
        "debug.packet-log-filter",
        Hot,
        "With packet-logging, log only these packet names; empty = all.",
    ),
    key(
        "debug.verbose-errors",
        Hot,
        "Include internal detail in client-visible error messages.",
    ),
    key(
        "debug.dump-invalid-packets",
        Hot,
        "Write undecodable packets to disk for bug reports.",
    ),
];
