# server.properties reference

Generated from the property table in `src/config.rs` (the same table that
renders the default file and drives the parser, so this cannot drift).
Edit `server.properties` in the data directory, then `/reload` in-game or
`reload` in the console. Properties marked **restart** need a server
restart to fully apply; `/reload` names them instead of ignoring them.


## Server identity & access

| Property | Default | Description |
|---|---|---|
| `server-name` | `velors` | Name shown in the server list / StartGame world name. |
| `motd` | `velors Server` | Message of the day shown under the server name. |
| `max-players` | `20` | Maximum simultaneous players; extra logins are refused. |
| `online-mode` | `false` | Xbox Live authentication. NOT implemented yet: true only logs a warning, logins stay offline. |
| `white-list` | `false` | Only players in whitelist.txt (or ops) may join. |
| `op-all-players` | `true` | Give every joining player operator permission (handy for a private phone server). |
| `allow-cheats` | `true` | Allow operator commands from in-game chat (false = ops only via console/files). |

## World

| Property | Default | Description |
|---|---|---|
| `level-name` | `world` | World folder name under worlds/ (autosave snapshot lives there). |
| `level-seed` **(restart)** | *(empty)* | World generation seed. Empty = random seed for a new world, persisted in `worlds/<level-name>/seed.txt` and reused. A number (or text, hashed like vanilla) pins that exact world. Changing it needs a restart + fresh chunks. |
| `level-type` **(restart)** | `vanilla` | vanilla | flat | void. Flat = bedrock/dirt/grass plains, void = empty + spawn platform. |
| `gamemode` | `survival` | Default game mode: survival|creative|adventure|spectator (or 0-3). |
| `force-gamemode` | `false` | Force the default gamemode on every join, ignoring the saved one. |
| `difficulty` | `easy` | peaceful|easy|normal|hard (or 0-3). Peaceful also stops hostile spawning. |
| `hardcore` | `false` | Hardcore flag sent to clients (death handling is not hardcore yet). |
| `view-distance` | `4` | Chunk radius sent to clients (clamped 2-32). Higher = more RAM/bandwidth. |
| `simulation-distance` | `4` | Chunk radius around players where mobs tick / spawn (clamped 2-32). |
| `tick-rate` | `20` | Game ticks per second (vanilla 20). |
| `spawn-protection` | `0` | Radius around world spawn where non-ops cannot break/place blocks (0=off). |
| `max-world-size` | `0` | Initial world-border diameter in blocks (0 = vanilla huge border). |
| `player-idle-timeout` | `0` | Kick players idle this many minutes (0 = never). |

## Modules (modular toggles)

| Property | Default | Description |
|---|---|---|
| `generation-enabled` | `true` | Master terrain generation. Off = flat world (void if level-type=void). |
| `structures-enabled` | `true` | Villages, temples, strongholds, dungeons and other structures. |
| `caves-enabled` | `true` | Cave carvers, density caves, cheese chambers, cave-biome decoration. |
| `ores-enabled` | `true` | Ore veins/batches and amethyst geodes underground. |
| `trees-enabled` | `true` | Trees and giant mushrooms during decoration. |
| `decoration-enabled` | `true` | Surface plants: grass, flowers, coral, kelp, snow layers, cactus... |
| `mob-ai-enabled` | `true` | Mob AI ticking. Off = mobs freeze (no movement, targeting or attacks). |
| `mob-spawning-enabled` | `true` | Natural mob spawning (also gated by gamerule domobspawning). |
| `lighting-enabled` | `true` | Light-level calculation for spawning. Off = everywhere counts as full daylight. |
| `weather-enabled` | `true` | Weather system. Off = weather locked to clear, /weather refused. |
| `autosave-enabled` | `true` | Periodic autosave snapshot to worlds/<level-name>/. |
| `entities-enabled` | `true` | Item/projectile/XP-orb entity ticking (mob AI has its own toggle). |
| `nether-enabled` | `true` | Nether dimension. Off = nether chunks generate as void. |
| `end-enabled` | `true` | The End dimension. Off = end chunks generate as void. |
| `plugins-enabled` | `true` | Load plugins from plugins/ at startup (Rust/Python/Go/PHP, see docs/PLUGINS.md). Manage with /plugins. |
| `datapacks-enabled` | `true` | Scan datapacks/ at startup/reload (datapack loading is a later phase). |
| `resource-packs-enabled` | `true` | Scan resource_packs/ at startup/reload (pack sending is a later phase). |
| `behavior-packs-enabled` | `true` | Scan behavior_packs/ at startup/reload (pack loading is a later phase). |

## Gameplay

| Property | Default | Description |
|---|---|---|
| `pvp` | `true` | Players can damage each other (also gamerule pvp). |
| `hunger-enabled` | `true` | Hunger/saturation drain and starvation. Off = hunger stays full. |
| `fall-damage` | `true` | Fall damage (also gamerule falldamage). |
| `fire-damage` | `true` | Fire/lava damage gamerule (firedamage). |
| `drowning-damage` | `true` | Drowning damage gamerule (drowningdamage). |
| `freeze-damage` | `true` | Powder-snow freeze damage gamerule (freezedamage). |
| `natural-regeneration` | `true` | Health regen from a full hunger bar (gamerule naturalregeneration). |
| `keep-inventory` | `false` | Keep inventory on death (gamerule keepinventory). |
| `mob-griefing` | `true` | Mobs may modify blocks, e.g. creeper explosions (gamerule mobgriefing). |
| `do-mob-loot` | `true` | Mobs drop loot on death (gamerule domobloot). |
| `do-tile-drops` | `true` | Blocks drop items when broken (gamerule dotiledrops). |
| `do-entity-drops` | `true` | Non-mob entities drop items (gamerule doentitydrops). |
| `tnt-explodes` | `true` | TNT can explode (gamerule tntexplodes). |
| `respawn-blocks-explode` | `true` | Beds/anchors explode in wrong dimensions (gamerule respawnblocksexplode). |
| `show-coordinates` | `false` | Show coordinates to players (gamerule showcoordinates). |
| `show-death-messages` | `true` | Broadcast death messages (gamerule showdeathmessages). |
| `command-block-output` | `true` | Command blocks report output (gamerule commandblockoutput). |
| `send-command-feedback` | `true` | Commands send feedback to the sender (gamerule sendcommandfeedback). |
| `do-insomnia` | `true` | Phantoms spawn for sleepless players (gamerule doinsomnia). |
| `do-daylight-cycle` | `true` | Time of day advances (gamerule dodaylightcycle). |
| `do-weather-cycle` | `true` | Weather changes on its own (gamerule doweathercycle). |
| `do-fire-tick` | `true` | Fire spreads and burns out (gamerule dofiretick). |
| `immediate-respawn` | `false` | Skip the death screen (gamerule doimmediaterespawn). |
| `spawn-animals` | `true` | Natural spawning includes passive animals. |
| `spawn-monsters` | `true` | Natural spawning includes hostile monsters. |
| `spawn-npcs` | `true` | Natural spawning includes villagers/NPCs. |
| `natural-spawn-interval-ticks` | `20` | Ticks between natural-spawn attempts (20 = once per second). |
| `mob-cap-multiplier` | `1` | Scales how many mobs natural spawning may add per attempt (0.1-10). |
| `random-tick-speed` | `1` | Random block ticks per chunk section (gamerule randomtickspeed). |
| `spawn-radius` | `5` | Respawn scatter radius around world spawn (gamerule spawnradius). |
| `max-command-chain-length` | `65536` | Max chained commands (gamerule maxcommandchainlength). |
| `weather-cycle-interval-ticks` | `12000` | Ticks between automatic weather changes (12000 = 10 minutes). |
| `allow-flight` | `true` | Allow flight-like movement; false tightens movement correction for survival players. |
| `chat-enabled` | `true` | Player chat messages are broadcast (commands still work when off). |
| `command-blocks-enabled` | `true` | Command blocks may be placed/used by operators. |
| `entity-visibility-distance` | `96` | Distance in blocks at which mobs are shown to players (hidden beyond +16). |
| `item-despawn-seconds` | `300` | Seconds before dropped items despawn (vanilla 300; 0 = never). |

## Storage & logging

| Property | Default | Description |
|---|---|---|
| `log-level` | `info` | Minimum log level: trace\|debug\|info\|warn\|error\|off. `VELORS_LOG`/`RUST_LOG` env overrides. |
| `log-color` | `true` | Coloured console output (auto-off when stdout is not a TTY or `NO_COLOR` is set). |
| `log-timestamp` | `true` | Timestamp in console log lines. |
| `log-timestamp-format` | `time` | `time` (HH:MM:SS, Pumpkin) \| `datetime` \| `none`. |
| `log-threads` | `false` | Show the calling thread name in log lines (Pumpkin default: off). |
| `log-thread-ids` | `false` | Show `ThreadId(nn)` in log lines (Pumpkin default: off). |
| `log-target` | `false` | Show the module/target in log lines, dim (Pumpkin default: off). |
| `console-tty` | `true` | Interactive rustyline console (`$ ` prompt, tab completion) when stdin is a TTY; false = plain stdin lines (panels). |
| `console-enabled` | `true` | Accept console commands at all (false disables console input). |

## Network

| Property | Default | Description |
|---|---|---|
| `max-packet-size` | `1048576` | Largest accepted game packet in bytes; bigger packets are dropped. |

## World

| Property | Default | Description |
|---|---|---|
| `initial-time-of-day` | `6000` | Time of day at startup (0-23999; 6000 = noon). |

## Network

| Property | Default | Description |
|---|---|---|
| `server-port` **(restart)** | `0` | UDP port to listen on. Changing it needs a restart. |
| `server-ip` **(restart)** | `` | Bind address; empty = all interfaces (0.0.0.0). Needs a restart. |
| `max-mtu` **(restart)** | `1492` | RakNet MTU ceiling negotiated with clients (400-65535). |
| `network-compression-enabled` | `true` | Deflate game batches after NetworkSettings (Bedrock standard). |
| `network-compression-threshold` | `1` | Compression threshold advertised to clients (bytes). |
| `session-timeout-seconds` | `15` | Drop sessions with no datagram for this many seconds. |
| `chunk-send-budget` | `2` | Chunks generated+sent per player per tick while streaming. |
| `join-chunk-budget` | `9` | Chunks sent immediately during join before PLAYER_SPAWN. |

## Threads & performance

| Property | Default | Description |
|---|---|---|
| `worker-threads` **(restart)** | `0` | General worker pool size (0 = all cores). Needs a restart. |
| `network-threads` **(restart)** | `0` | Tokio network runtime threads (0 = auto, clamped 2-8). Needs a restart. |
| `chunk-generation-threads` **(restart)** | `0` | Rayon pool for chunk generation/encoding (0 = worker-threads). Needs a restart. |
| `entity-threads` **(restart)** | `0` | Rayon pool for per-dimension entity ticking (0 = worker-threads). Needs a restart. |
| `max-cached-chunks` | `1024` | Generated-chunk cache size before it is flushed. |

## Storage & logging

| Property | Default | Description |
|---|---|---|
| `autosave-interval-seconds` | `300` | Seconds between autosave snapshots (when autosave-enabled). |
| `log-to-file` | `true` | Also write `logs/latest.log` (`[LEVEL] message`, ANSI stripped, previous run gzipped to `logs/YYYY-MM-DD-N.log.gz`). |
| `player-data-saving` | `true` | Write players/<name>.txt when a player leaves. |
| `crash-reports-enabled` | `true` | Write crash-reports/crash-<time>.txt on panic. |

Environment overrides: `VELORS_<PROPERTY>` (upper-case, `-` → `_`),
legacy `POCKETRUST_*` also accepted. CLI: `velors [port] [--data-dir <path>]`.

