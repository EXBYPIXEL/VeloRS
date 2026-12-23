# server.properties reference

Synced with the property table in `src/config.rs` (`PROPERTIES`, 142 keys;
the same table renders a fresh default file and drives the parser).
All 142 parse, render, take a `VELORS_<KEY>` env override and reload, but
not all are fully consumed. The census pinned in `src/config.rs` is
**27/142 not fully live**: `PARSE_ONLY_KEYS` (**22** — warn/wire/log-only,
enforcement not wired: `online-mode`, `hardcore`, the five wire-only BDS
keys `server-authoritative-movement`,
`server-authoritative-block-breaking`, `disable-player-interaction`,
`texturepack-required` (no packs are sent) and
`block-network-ids-are-hashes` (`false` only flips the advertised byte;
the encoder always produces hash ids),
9 log-only BDS keys, plus six gamerule properties forwarded to clients
but not enforced by the server — `do-entity-drops`,
`command-block-output`, `send-command-feedback`, `spawn-radius`,
`max-command-chain-length`, `function-command-limit`) plus
`BDS_UNCONSUMED_KEYS` (**5** stored/typed-only
with zero consumers: the three `content-log-*` keys, `disable-persona`,
`disable-custom-skins`), unioned as `ALL_PARSE_ONLY_KEYS` (**27**); a
non-default value for any of the 27 is named at startup/`/reload`. The other
115/142 sit outside that list, but 3 of them are still only scan gates (the
datapack / resource-pack / behavior-pack toggles, which only gate a
startup/reload folder count — pack loading/sending is a later phase),
`client-side-chunk-generation-enabled` is wire + ratio-gate only, and
`command-blocks-enabled` is an operator-interaction gate only
(command-block execution is not wired yet, so `true` does not make them
run). Those five stay out of the census on purpose: they default `true`
and `false` is the honoured direction, so census membership would warn
the working value and stay silent on the default; their limit is
labelled per row instead. Separate from that census:
`difficulty` and the 35 gamerule properties
(`GAMERULE_PROPERTY_KEYS` in `src/config.rs`) are enforced, but at
startup on an existing world the persisted `level-state.nbt` wins over
the file (gamerules are NBT-only; difficulty also falls back to the KV
snapshot), so editing them and restarting does not apply them — config
seeds a fresh world and `/reload` re-seeds them from the file, stomping
any runtime `/gamerule` change. Seven are double-gated
(`pvp`, `fall-damage`, `fire-damage`, `drowning-damage`,
`freeze-damage`, `show-death-messages`, `mob-spawning-enabled`):
`false` in the file always blocks, `true` can still be vetoed by the
persisted gamerule at startup. The
25 BDS keys in the Network table below are labelled live / wire-only /
log-only / stored-only per row; do not read "parses" as "wired". An existing `server.properties` is never overwritten
on startup, so a file rendered by an older build can lag: the copy in
this repo currently has 108 keys, missing 34 (`bonus-chest`, the eight
gamerule properties `do-limited-crafting` …
`players-sleeping-percentage`, and all 25 BDS keys — absent keys fall
back to their defaults), and still pins `show-coordinates=false`,
overriding the current Bedrock default `true`. Delete/regenerate it or add
the missing lines to pick up new defaults.
Edit `server.properties` in the data directory, then `/reload` in-game or
`reload` in the console. Properties marked **restart** need a server
restart to fully apply; `/reload` names them instead of ignoring them.

BDS-vanilla defaults: `server-port=19132` (0 falls back to 19132),
`max-players=10`, `player-idle-timeout=30` minutes (0 = never),
`simulation-distance` clamped 2-12 (BDS `tick-distance`, vanilla range
4-12; floor kept at 2 for phone perf), `network-compression-threshold=1`.
Intentional deviations from BDS (do not "fix" to vanilla):
`online-mode=false` (offline-only logins; BDS true), `op-all-players=true`
(BDS permission `member`), `allow-cheats=true` (BDS false), and a phone
chunk budget instead of BDS `view-distance=32`. Defaults below are the
desktop values; on Android `view-distance=4`, `mob-cap-multiplier=0.7`,
`entity-visibility-distance=64` and `max-cached-chunks=384` (noted per row).

## Server identity & access

| Property | Default | Description |
|---|---|---|
| `server-name` | `velors` | Name shown in the server list / StartGame world name. Semicolons are stripped (BDS forbids them; they would corrupt the RakNet pong fields); capped at 512 chars. |
| `motd` | `velors Server` | Message of the day shown under the server name (capped at 512 chars). |
| `max-players` | `10` | Maximum simultaneous players; extra logins are refused. (BDS vanilla default 10.) |
| `online-mode` | `false` | Xbox Live authentication. NOT implemented yet: true only logs a warning, logins stay offline. |
| `white-list` | `false` | Only players in whitelist.txt (or ops) may join. BDS name allow-list is accepted as an alias. |
| `op-all-players` | `true` | Give every joining player operator permission (handy for a private phone server; BDS default-player-permission-level=operator\|member\|visitor is accepted and maps onto this). |
| `allow-cheats` | `true` | In-game commands for non-operators (false = non-ops are refused built-in in-game commands; operators are not affected and can still run in-game commands, and `/plugins` + plugin commands are handled before this gate). Per-command permission still applies when true. |
## World

| Property | Default | Description |
|---|---|---|
| `level-name` **(restart)** | `world` | World folder name under worlds/ (autosave snapshot lives there). |
| `level-seed` **(restart)** | *(empty)* | World generation seed. Empty = random i64 seed for a new world, persisted in worlds/<level-name>/seed.txt and reused on later starts (delete seed.txt + keep empty for a fresh random world). A value (number, or text hashed like vanilla) pins that exact world. Changing it needs a restart + fresh chunks. |
| `level-type` **(restart)** | `vanilla` | vanilla \| flat \| void. Java/Horizon namespaced values are accepted too: `minecraft:normal` → `vanilla`, `minecraft:flat` → `flat` (case-insensitive; other namespaced types such as `minecraft:amplified` have no velors generation and error instead of being silently swallowed). Flat = bedrock/dirt/grass plains, void = empty + spawn platform. |
| `gamemode` | `survival` | Default game mode: survival\|creative\|adventure\|spectator (or 0-3). |
| `force-gamemode` | `false` | Force the default gamemode on every join, ignoring the saved one. |
| `difficulty` | `easy` | peaceful\|easy\|normal\|hard (or 0-3). Peaceful also stops hostile spawning. Startup: on an existing world the persisted world state wins over this key; `/reload` re-seeds it from this file. |
| `hardcore` | `false` | Hardcore flag sent to clients (death handling is not hardcore yet). |
| `bonus-chest` **(restart)** | `false` | **Live.** Place a bonus chest (starter loot + torches) near spawn when a NEW world is created; existing worlds are never retro-fitted. Not a real BDS `server.properties` key — in vanilla Bedrock this is a world-creation toggle (default off) carried in LevelSettings; this is velors' BDS-style spelling of it. The fresh-world stamp is wired and the LevelSettings bool sent to clients is sourced from the persisted creation fact, so flipping the key on an existing world does not advertise a chest that was never stamped. |
| `view-distance` | `6` (Android `4`) | Chunk radius sent to clients (clamped 2-32). Higher = more RAM/bandwidth. |
| `simulation-distance` | `4` | Chunk radius around players where mobs tick / spawn (clamped 2-12; BDS tick-distance, vanilla range 4-12, min kept at 2 for phone perf). tick-distance is accepted as an alias. |
| `tick-rate` | `20` | Game ticks per second (vanilla 20). |
| `spawn-protection` | `0` | Radius around world spawn where non-ops cannot break/place blocks (0=off). |
| `max-world-size` | `0` | World-border diameter in blocks (0 = vanilla huge border). `/reload` re-applies it only when the key itself changed (returning to 0 restores the huge border; an unrelated reload does not stomp a `/worldborder` size). |
| `player-idle-timeout` | `30` | Kick players idle this many minutes (BDS vanilla default 30; 0 = never; clamped 0-1000000). |
| `initial-time-of-day` **(restart)** | `6000` | Time of day at startup (0-23999; 6000 = noon). Read once for a fresh world; changing it needs a restart. |
## Modules (modular toggles)

| Property | Default | Description |
|---|---|---|
| `generation-enabled` | `true` | Master terrain generation. Off = flat world (void if level-type=void). |
| `structures-enabled` | `true` | Villages, temples, strongholds, dungeons and other structures. Java/Horizon name `generate-structures` is accepted as an alias. |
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
| `end-enabled` | `true` | The End dimension. Off = end chunks generate as void. Java/Horizon name `allow-end` is accepted as an alias. |
| `plugins-enabled` **(restart)** | `true` | Load plugins from plugins/ at startup (Rust/Python/Go/PHP, see docs/PLUGINS.md). Manage with /plugins. Changing it needs a restart (`/reload` does not load/unload the plugin manager). |
| `datapacks-enabled` | `true` | Scan-only: count datapacks/ entries at startup/reload; datapacks are NOT loaded yet (later phase). `false` disables the scan. |
| `resource-packs-enabled` | `true` | Scan-only: count resource_packs/ entries at startup/reload; packs are NOT sent to clients yet (later phase). `false` disables the scan. |
| `behavior-packs-enabled` | `true` | Scan-only: count behavior_packs/ entries at startup/reload; packs are NOT loaded yet (later phase). `false` disables the scan. |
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
| `do-entity-drops` | `true` | Non-mob entities drop items (gamerule doentitydrops, forwarded to clients). **Not enforced yet:** entity drops are not gated by it; non-default is named at startup/`/reload`. |
| `tnt-explodes` | `true` | TNT can explode (gamerule tntexplodes). |
| `respawn-blocks-explode` | `true` | Beds/anchors explode in wrong dimensions (gamerule respawnblocksexplode). |
| `show-coordinates` | `true` | Show coordinates to players (gamerule showcoordinates; Bedrock 1.21 default true — older rendered files may still pin `false`). |
| `show-death-messages` | `true` | Broadcast death messages (gamerule showdeathmessages). |
| `command-block-output` | `true` | Command blocks report output (gamerule commandblockoutput, forwarded to clients). **Not enforced yet;** non-default is named at startup/`/reload`. |
| `send-command-feedback` | `true` | Commands send feedback to the sender (gamerule sendcommandfeedback, forwarded to clients). **Not enforced yet;** non-default is named at startup/`/reload`. |
| `do-insomnia` | `true` | Phantoms spawn for sleepless players (gamerule doinsomnia). |
| `do-daylight-cycle` | `true` | Time of day advances (gamerule dodaylightcycle). |
| `do-weather-cycle` | `true` | Weather changes on its own (gamerule doweathercycle). |
| `do-fire-tick` | `true` | Fire spreads and burns out (gamerule dofiretick). |
| `immediate-respawn` | `false` | Skip the death screen (gamerule doimmediaterespawn). |
| `do-limited-crafting` | `false` | Only craft unlocked recipes (gamerule dolimitedcrafting; Bedrock default false). |
| `recipes-unlock` | `true` | Recipes unlock as items are collected (gamerule recipesunlock; Bedrock default true). |
| `show-border-effect` | `true` | Border blocks show red particles (gamerule showbordereffect; Bedrock default true). |
| `show-days-played` | `false` | Show days played on the HUD (gamerule showdaysplayed; Bedrock default false). |
| `show-recipe-messages` | `true` | Show recipe-unlock toasts (gamerule showrecipemessages; Bedrock default true). |
| `show-tags` | `true` | Show item can-place/can-destroy tags (gamerule showtags; Bedrock default true). |
| `function-command-limit` | `10000` | Max commands one /function may run (gamerule functioncommandlimit, forwarded to clients; Bedrock default 10000; negative values clamp to 0). **Not enforced yet:** no function-command cap reads it. |
| `players-sleeping-percentage` | `100` | Percent of overworld players who must sleep to skip night (gamerule playerssleepingpercentage; Bedrock default 100, <=0 = one player, >100 = never, as vanilla; not clamped). |
| `spawn-animals` | `true` | Natural spawning includes passive animals. |
| `spawn-monsters` | `true` | Natural spawning includes hostile monsters. |
| `spawn-npcs` | `true` | Natural spawning includes villagers/NPCs. |
| `natural-spawn-interval-ticks` | `20` | Ticks between natural-spawn attempts (20 = once per second). |
| `mob-cap-multiplier` | `1` (Android `0.7`) | Scales how many mobs natural spawning may add per attempt (0.1-10). Only values below 1 reduce spawning; above 1 does not increase it yet (2-10 spawn exactly like 1). |
| `random-tick-speed` | `1` | Random block ticks per chunk section (gamerule randomtickspeed; clamped 0-4096, effective cap 1000 in the tick engine, so 1001-4096 run as 1000). Startup: persisted gamerule wins on an existing world; `/reload` re-seeds. |
| `spawn-radius` | `5` | Respawn scatter radius around world spawn (gamerule spawnradius, forwarded to clients; Bedrock default 5, not Java 10; clamped 0-128). **Not enforced yet:** respawn lands on the exact spawn point, no scatter. |
| `max-command-chain-length` | `65536` | Max chained commands (gamerule maxcommandchainlength, forwarded to clients). **Not enforced yet:** no command-chain cap reads it. |
| `weather-cycle-interval-ticks` | `12000` | Ticks between automatic weather changes (12000 = 10 minutes). |
| `allow-flight` | `true` | Allow flight-like movement; false tightens movement correction for survival players. |
| `chat-enabled` | `true` | Player chat messages are broadcast (commands still work when off). |
| `command-blocks-enabled` | `true` | Operator interaction with command blocks (gamerule commandblocksenabled, forwarded to clients; Bedrock default true). **Interaction-gate only:** false blocks operator interaction, but command-block execution is not wired yet, so true does not make command blocks run. |
| `entity-visibility-distance` | `96` (Android `64`) | Distance in blocks at which mobs are shown to players (hidden beyond +16). |
| `item-despawn-seconds` | `300` | Seconds before dropped items despawn (vanilla 300; 0 = never; clamped to at most 86400). |
## Gamerules (all 35 Bedrock 1.21.50 rules)

Every Bedrock gamerule has a `server.properties` property at its vanilla
default (asserted by `bh_config_bedrock_gamerule_defaults_complete` in
`src/config.rs`); `server.rs` forwards them into the gamerule set sent to
clients, and `/gamerule` can still change them at runtime. At startup
on an existing world the persisted `level-state.nbt` gamerules overwrite
the values seeded from this file, so an edit plus restart does not apply
until `/reload` re-seeds them (see the census note at the top).

| Gamerule | Property | Default |
|---|---|---|
| `pvp` | `pvp` | `true` |
| `falldamage` | `fall-damage` | `true` |
| `firedamage` | `fire-damage` | `true` |
| `drowningdamage` | `drowning-damage` | `true` |
| `freezedamage` | `freeze-damage` | `true` |
| `naturalregeneration` | `natural-regeneration` | `true` |
| `keepinventory` | `keep-inventory` | `false` |
| `mobgriefing` | `mob-griefing` | `true` |
| `domobloot` | `do-mob-loot` | `true` |
| `dotiledrops` | `do-tile-drops` | `true` |
| `doentitydrops` | `do-entity-drops` | `true` |
| `tntexplodes` | `tnt-explodes` | `true` |
| `respawnblocksexplode` | `respawn-blocks-explode` | `true` |
| `showcoordinates` | `show-coordinates` | `true` |
| `showdeathmessages` | `show-death-messages` | `true` |
| `commandblockoutput` | `command-block-output` | `true` |
| `sendcommandfeedback` | `send-command-feedback` | `true` |
| `doinsomnia` | `do-insomnia` | `true` |
| `dodaylightcycle` | `do-daylight-cycle` | `true` |
| `doweathercycle` | `do-weather-cycle` | `true` |
| `dofiretick` | `do-fire-tick` | `true` |
| `doimmediaterespawn` | `immediate-respawn` | `false` |
| `domobspawning` | `mob-spawning-enabled` | `true` |
| `commandblocksenabled` | `command-blocks-enabled` | `true` |
| `dolimitedcrafting` | `do-limited-crafting` | `false` |
| `recipesunlock` | `recipes-unlock` | `true` |
| `showbordereffect` | `show-border-effect` | `true` |
| `showdaysplayed` | `show-days-played` | `false` |
| `showrecipemessages` | `show-recipe-messages` | `true` |
| `showtags` | `show-tags` | `true` |
| `randomtickspeed` | `random-tick-speed` | `1` |
| `spawnradius` | `spawn-radius` | `5` |
| `maxcommandchainlength` | `max-command-chain-length` | `65536` |
| `functioncommandlimit` | `function-command-limit` | `10000` |
| `playerssleepingpercentage` | `players-sleeping-percentage` | `100` |

## Storage & logging

| Property | Default | Description |
|---|---|---|
| `log-level` | `info` | Minimum log level: trace\|debug\|info\|warn\|error\|off. VELORS_LOG/RUST_LOG env overrides. |
| `log-color` | `true` | Coloured console output (auto-off when stdout is not a TTY or NO_COLOR is set). |
| `log-timestamp` | `true` | Timestamp in console log lines. |
| `log-timestamp-format` | `time` | time (HH:MM:SS, Pumpkin) \| datetime (YYYY-MM-DD HH:MM:SS) \| none. |
| `log-threads` | `false` | Show the calling thread name in log lines (Pumpkin default: off). |
| `log-thread-ids` | `false` | Show ThreadId(nn) in log lines (Pumpkin default: off). |
| `log-target` | `false` | Show the module/target in log lines, dim (Pumpkin default: off). |
| `console-tty` **(restart)** | `true` | Interactive rustyline console ($ prompt, tab completion) when stdin is a TTY; false = plain stdin lines (panels). Built once at startup; changing it needs a restart. |
| `console-enabled` **(restart)** | `true` | Accept console commands at all (false disables console input). Read once at startup; changing it needs a restart. |
| `autosave-interval-seconds` | `300` | Seconds between autosave snapshots (when autosave-enabled; 0 = no periodic autosave). |
| `log-to-file` | `true` | Also write logs/latest.log ([LEVEL] message, ANSI stripped, previous run gzipped to logs/YYYY-MM-DD-N.log.gz). |
| `player-data-saving` | `true` | Write players/<name>.txt when a player leaves. |
| `crash-reports-enabled` | `true` | Write crash-reports/crash-<time>.txt on panic. |
| `save-backups` | `true` | Keep the previous generation of every save file as <file>.bak; a torn/corrupt save is healed from it on load. |
| `save-on-shutdown` | `true` | Write a world snapshot and save online players on clean shutdown (stop / Ctrl-C). |
| `entity-persistence` | `true` | Persist villagers, tamed/named/leashed/saddled and structure mobs in world snapshots (plain natural spawns still despawn). |
| `world-lock` **(restart)** | `true` | Refuse to start if another velors instance already holds this data directory (velors.lock); prevents two servers corrupting one world. The lock is taken once at startup; changing it needs a restart. |
| `persistence-format` | `both` | both \| nbt \| kv. both (default) writes legacy KV text plus Horizon-harmonized Bedrock NBT side by side (players/<name>-<uuid8>.txt + .nbt; worlds/<level>/level-state.nbt: time/weather/gamerules/spawn). Loads try NBT first, then KV, each only when the format allows it. NOTE: the KV snapshot set (containers/entities/block-edits) always writes even in nbt mode; it has no NBT form yet. |
## Network

The last 25 rows are the BDS keys (`BDS_KEYS` in `src/config.rs`, at BDS
vanilla defaults) so a pasted BDS file parses here. Only 6/25 are fully
live; 5 more are wire-only (value sent in StartGame, enforcement still
parse-only, counted in the 22 `PARSE_ONLY_KEYS`), 9 are log-only and 5
stored/typed-only (`BDS_UNCONSUMED_KEYS`), labelled per row. Of the 25, only `server-portv6` needs a restart; the other 24 apply
on `/reload` (for the dead ones, that means the parsed value reloads —
nothing consumes it).

| Property | Default | Description |
|---|---|---|
| `max-packet-size` | `1048576` | Largest accepted game packet in bytes; bigger packets are dropped. |
| `server-port` **(restart)** | `19132` | UDP port to listen on (BDS vanilla 19132; 0 falls back to 19132). Changing it needs a restart. |
| `server-ip` **(restart)** | *(empty)* | Bind address; empty = all interfaces (0.0.0.0). Needs a restart. |
| `max-mtu` **(restart)** | `1492` | RakNet MTU ceiling negotiated with clients (400-65535). |
| `network-compression-enabled` | `true` | Deflate game batches after NetworkSettings (Bedrock standard). |
| `network-compression-threshold` | `1` | Compression threshold advertised to clients (bytes; BDS vanilla 1, BDS name compression-threshold is accepted as an alias). |
| `session-timeout-seconds` | `15` | Drop sessions with no datagram for this many seconds. |
| `chunk-send-budget` | `12` | Chunks generated+sent per player per tick while streaming. |
| `join-chunk-budget` | `9` | Chunks sent immediately during join before PLAYER_SPAWN. |
| `server-portv6` **(restart)** | `19133` | **Live.** BDS IPv6 UDP port (0 falls back to 19133); drives the IPv6 bind. Changing it needs a restart. |
| `texturepack-required` | `false` | **Live (wire-only).** Force clients to accept server resource packs; sent to clients in StartGame, but no packs are sent (pack info/stack are empty), so `true` delivers and rejects nothing; a non-default value is named at startup/`/reload`. |
| `enable-lan-visibility` | `true` | **Live.** Answer LAN discovery pings; gates LAN pong replies and is sent in StartGame. |
| `server-authoritative-movement` | `server-auth` | **Live (wire-only).** client-auth \| server-auth \| server-auth-with-rewind (legacy true/false accepted). The value is sent in StartGame, but movement enforcement is parse-only and the rewind size is hard-coded 0. |
| `player-movement-score-threshold` | `20` | **Dead (log-only).** BDS movement anomaly score before correction. No movement validation consumes it; a non-default value only prints a "parse-only, not enforced yet" log line. |
| `player-movement-action-direction-threshold` | `0.85` | **Dead (log-only).** BDS movement direction threshold. Not enforced; non-default only logs parse-only. |
| `player-movement-distance-threshold` | `0.3` | **Dead (log-only).** BDS movement distance threshold in blocks. Not enforced; non-default only logs parse-only. |
| `player-movement-duration-threshold-in-ms` | `500` | **Dead (log-only).** BDS movement duration threshold in ms. Not enforced; non-default only logs parse-only. |
| `correct-player-movement` | `false` | **Dead (log-only).** Snap corrected players back to the server position. No correction/rewind consumes it; non-default only logs parse-only. |
| `server-authoritative-block-breaking` | `false` | **Live (wire-only).** Server validates block breaking. The value is sent in StartGame, but enforcement is parse-only. |
| `chat-restriction` | `None` | **Live.** None \| dropped \| disabled. Sent in StartGame and combined with `chat-enabled` in the chat gate. |
| `disable-player-interaction` | `false` | **Live (wire-only).** Clients ignore other players when interacting. Sent in StartGame; enforcement is parse-only. |
| `client-side-chunk-generation-enabled` | `true` | **Live (wire + ratio gate).** Allow client-side chunk generation; advertised to clients in StartGame and gates `server-build-radius-ratio` narrowing. By itself it does not reduce server streaming (ratio `Disabled` streams the full radius); `false` is honoured. |
| `block-network-ids-are-hashes` | `true` | **Live (wire-only).** Block runtime ids are hashes; sent in StartGame. `false` is not honoured yet: the encoder always produces hash ids, so `false` only changes the advertised byte and is named at startup/`/reload`. |
| `compression-algorithm` | `zlib` | **Live.** zlib \| snappy \| none, honoured in the send path together with `network-compression-enabled`. There is no snappy codec: `snappy` falls back to zlib with a log line; zlib/none are real. |
| `emit-server-telemetry` | `false` | **Dead (log-only).** Send BDS telemetry. No telemetry is sent; non-default only logs parse-only. |
| `allow-outbound-script-debugging` | `false` | **Dead (log-only).** Script debugger may connect out. No script-debugger gate consumes it; non-default only logs parse-only. |
| `allow-inbound-script-debugging` | `false` | **Dead (log-only).** Script debugger may connect in. No script-debugger gate consumes it; non-default only logs parse-only. |
| `content-log-file-enabled` | `false` | **Dead (stored/typed-only).** Log content (add-on/pack) errors to a file. Parses/renders/reloads and type-checks, but content logging is not wired; a non-default value is warned about by name at startup/reload. |
| `content-log-console-output-enabled` | `false` | **Dead (stored/typed-only).** Log content errors to stdout. No consumer; a non-default value is warned about by name at startup/reload. |
| `content-log-level` | `info` | **Dead (stored/typed-only).** error \| warning \| info \| verbose. No consumer; a non-default value is warned about by name at startup/reload. |
| `disable-persona` | `false` | **Dead (stored/typed-only).** Disable persona skins (BDS internal use). No consumer; a non-default value is warned about by name at startup/reload. |
| `disable-custom-skins` | `false` | **Dead (stored/typed-only).** Disable custom skins made outside store/Character Creator assets. No consumer; a non-default value is warned about by name at startup/reload. |
| `server-build-radius-ratio` | `Disabled` | **Live.** Disabled \| 0.0-1.0 share of the view the server builds vs client-side generation. Narrows the streamed chunk radius (ceil, floor 2) only when `client-side-chunk-generation-enabled`; Disabled streams the full radius and the client still sees its full view radius. |
| `script-debugger-auto-attach` | `disabled` | **Dead (log-only).** disabled \| connect \| listen. Cross-validated against the `allow-*-script-debugging` keys and warned about by name, but no script engine/debugger attaches and no socket opens. |
## Threads & performance

| Property | Default | Description |
|---|---|---|
| `worker-threads` **(restart)** | `0` | General worker pool size (0 = auto budget from perf::pool_plan, reserving tick/client cores; explicit value overrides). Needs a restart. |
| `network-threads` **(restart)** | `0` | Tokio network runtime threads (0 = auto budget from perf::pool_plan). Needs a restart. |
| `chunk-generation-threads` **(restart)** | `0` | Rayon pool for chunk generation/encoding (0 = auto budget from perf::pool_plan). Needs a restart. |
| `entity-threads` **(restart)** | `0` | Rayon pool for per-dimension entity ticking (0 = auto budget; on small budgets entities tick on the tick thread with no pool). Needs a restart. |
| `max-cached-chunks` | `1024` (Android `384`) | Generated-chunk cache size before it is flushed (clamped 16-65536). |

Environment overrides: `VELORS_<PROPERTY>` (upper-case, `-` → `_`),
legacy `POCKETRUST_*` also accepted; short aliases `VELORS_PORT`/`SEED`/
`THREADS`/`NAME` apply last. CLI: `velors [port] [--data-dir <path>]`.
Aliases accepted in the file (BDS/Java/legacy spellings, from
`canonical_key` in `src/config.rs`): `allow-list`/`whitelist` →
`white-list`, `default-player-permission-level` → `op-all-players`,
`tick-distance` → `simulation-distance`, `compression-threshold` →
`network-compression-threshold`, `max-threads`/`threads` →
`worker-threads`, `allow-nether` → `nether-enabled`,
`generate-structures` → `structures-enabled`, `allow-end` →
`end-enabled` (Java/Horizon spellings whose semantics velors models
exactly; Java keys with no velors consumer, e.g. `rate-limit` /
`max-tick-time`, stay unknown errors),
`enable-command-block` → `command-blocks-enabled`, `seed`/`world-seed` →
`level-seed`, `default-gamemode`/`game-mode` → `gamemode`, `port` →
`server-port`, `mtu` → `max-mtu`, `max-view-distance` → `view-distance`,
`world-type`/`generator` → `level-type`, `server-port-v6` →
`server-portv6`, `require-resource-pack` → `texturepack-required`,
`bonus-chest-enabled`/`spawn-bonus-chest` → `bonus-chest`, `save-format` →
`persistence-format`, `mob-ai` → `mob-ai-enabled`,
`spawning-enabled` → `mob-spawning-enabled`, and `modules.<name>` /
`enable-<name>` forms for the module toggles. Keys are
case-insensitive and `_` is treated as `-`. `level-type` also accepts the
Java/Horizon values `minecraft:normal` (= `vanilla`) and `minecraft:flat`
(= `flat`).
