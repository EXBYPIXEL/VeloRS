# gophertest — strict packet-decode harness (protocol 766)

Joins a running velors server with
[gophertunnel](https://github.com/sandertv/gophertunnel) v1.43.0
(`CurrentProtocol = 766`), strictly decodes every packet, and
**fails with a non-zero exit** on decode errors, read errors,
unknown packets, or failed assertions. Only `main.go`, `go.mod`,
`go.sum` and this README are version-controlled; the built binary
and the local Go toolchain/cache under `tools/` are gitignored.

## Build & run

```bash
cd tools/gophertest
go build -o gophertest .          # any Go >= 1.23
./gophertest 127.0.0.1:19132      # default: 20s, chat + /list probe
```

Default assertions: spawn, ≥9 LevelChunks, heavy join packets
AvailableCommands(76) → CreativeContent(145) → CraftingData(52)
present, in order, ≥ `-heavy-min-gap` apart (default 2 s legacy
floor; staggered join, CraftingData lands at spawn+12 s, so the
read window is raised to at least 16 s unless `-allow-short`),
zero decode errors, zero unknown packets, chat echo, successful
`/list` naming the player. (PlayerList is **not** a staggered
heavy packet — the own-skin entry belongs pre-spawn, see skin
scenario.)

Exit codes: `2` dial, `3` spawn, `4` decode/read/unknown,
`5` assertion failure, `0` only when everything passed.

## Full gameplay scenario

```bash
./gophertest -scenario full 127.0.0.1:19132
```

Drives chat/`/list`, chest place+open+close, pig summon+melee
death, and a 10-block fall, asserting ContainerOpen at the chest,
CraftingData recipes > 0, CreativeContent items > 0, pig
death/removal + loot, and SetHealth < 20 after the fall. It needs
the player name (`GopherTest` by default, `-name` to change) in
the server's `ops.txt` — `setblock`/`summon`/`tp`/`gamemode` are
operator commands — and a throwaway world/data-dir. Crafting is
asserted at the CraftingData level; a full ItemStackRequest craft
transaction is not driven yet.

Steps for manual probes: `/command`, `chat:text`, `sleep:N`,
`break:x,y,z`, `interact:x,y,z[,face]`, `close-container`,
`authinput:x,y,z` (feet), `fall:height`,
`attack-nearest:minecraft:pig[:hits]`. Extra flags: `-uuid`,
`-expect-ids`, `-forbid-ids`, `-allow-decode-errors`, `-no-assert`.

## Phase-2 adversarial scenario

```bash
./gophertest -scenario phase2 127.0.0.1:19132
```

Everything in `full`, plus lever→wire→lamp on **and off again**
(lamp/wire runtime IDs compared at `mark:` snapshots), summoned
villager trade (composter job site → farmer, UpdateTrade asserted)
and wandering-trader summon, bed sleep at night (Sleeping/Good
morning text + night skipped), `/locate structure village` +
teleport there (chunk + villager AddActor assertions), and a
gravity fall (server physics lands the player; scripted
auth-input descent fought movement correction). Extra steps:
`mark:label`, `interact-entity:minecraft:villager`, `tp-to-locate`
(polls for the slow /locate output). Same op/survival/throwaway
requirements as `full`.

## Crafting scenario

```bash
./gophertest -scenario crafting 127.0.0.1:19132
```

Drives the phone client's crafting paths with strict decode of
every server packet: open player inventory, 2x2 place/preview/
take-output/cursor-place, recipe-book manual (grid fill) and
auto/shift craft, crafting-table open (entity id must be -1),
3x3 ingredient place, preview, take output, shift-craft into
inventory, recipe-book at the table, close, and a failing
recipe-book request whose non-OK ItemStackResponse must still
decode (no trailing container bytes). Needs op + throwaway
world like `full`. This scenario reproduced the 0.7.1 crafting
broken packet: placing an ingredient in the table grid sent
46-bit container stack ids in ItemStackResponse/InventoryContent
(`varint overflows integer`).

## Death/respawn scenario

```bash
./gophertest -scenario death-respawn 127.0.0.1:19132
```

Drives the exact phone death flow: `/gamemode survival`,
`/give @s diamond 1`, `/kill @s`, asserts server Respawn state 0
(searching) + SetHealth 0, sends PlayerAction
`PlayerActionRespawn` (7, the death-screen Respawn button),
asserts server Respawn state 1 (ready-to-spawn), replies Respawn
state 2 (client-ready), then asserts SetHealth 20, MovePlayer
teleport (mode 2), UpdateAbilities, UpdateAttributes,
NetworkChunkPublisherUpdate and InventoryContent after
client-ready, no server-sent state 2, and chat still works.
Needs the player in `ops.txt` and a throwaway world/data-dir.
Regression: the server used to ignore action 7 and wait for a
client Respawn state 1 that never comes, wedging the phone on
the death screen (072-respawn).

## Skin scenario (072-skin)

```bash
./gophertest -scenario skin 127.0.0.1:19132                    # custom skin + cape
./gophertest -scenario skin -skin-mode invalid 127.0.0.1:19132
./gophertest -scenario skin -skin-mode transparent 127.0.0.1:19132
```

Joins with a distinctive login skin (base64 JWT documents, as a
real client sends) and strictly asserts the relayed
PlayerList/PlayerSkin skin: pixels/cape byte-exact, resource
patch and geometry as raw JSON (not base64), PlayFabID blanked,
FullID a present UUID, Trusted/PrimaryUser/OverrideAppearance
true. `invalid`/`transparent` must come back as the opaque Steve
fallback (64x64, `geometry.humanoid.custom`, no premium/persona/
cape leftovers). Timing is asserted strictly: first own
PlayerList **before** PLAYER_SPAWN and a PlayerSkin update after
spawn — against a server that still sends the first own
PlayerList as staggered step spawn+9s those two assertions fail
by design while the field assertions pass.

## Graphical headless client scenario (072-graphical-client)

```bash
./gophertest -scenario graphical 127.0.0.1:19132
# or one command with a throwaway server:
../graphical-client/run.sh
```

Decodes chunks (incl. pre-spawn burst via PacketFunc)/entities/
HUD/inventory/skin into a world model and renders PNG snapshots
(top-down, cross-section, first-person-ish raycast, HUD/inventory,
skin) per stage to `../graphical-client/qa/<timestamp>/` with
`report.json`/`summary.txt`, while checking join/surface, chest,
crafting, creative, mob animation metadata, village, dimensions,
TNT, respawn and TPS. `-gfx-out <dir>` enables capture/snapshots
(`gfx-snapshot:<label>` steps) with any scenario. NOT a Bedrock
renderer: no vanilla textures/models/animations/lighting — see
`../graphical-client/README.md` for honest limits.

## Broken-packet capture (lane F)

```bash
./gophertest -capture -dial-timeout 90 -spawn-timeout 90 127.0.0.1:19132 65 \
  'sleep:1' 'chat:hello' '/list' 'sleep:14' 'move:16,0' 'sleep:20' 'chat:late' '/list'
```

`-capture` dumps every inbound packet as
`CAPTURE seq= tDial= tSpawn= id= name= len= sha=` plus per-id
`CAPTURE-AGG` totals, so two builds' join bursts (incl. heavy
AvailableCommands/CreativeContent/CraftingData) can be diffed by
name/order/size/timing. `move:dx,dz` walks via 20 PlayerAuthInput
steps. Raise dial/spawn timeouts under parallel-lane CPU load —
a 20 s dial timeout fired spuriously at load ~17 on 1.5 CPU.

## Heavy-gap summary (lane 19, every run)

With or without `-capture`, every run prints `HEAVY*` lines
(`heavy.go`, offline-tested in `heavy_test.go`):

- `HEAVY-SPAWN source=playstatus2|dospawn-fallback` — zero point
  is PLAYER_SPAWN (2nd inbound PlayStatus), not DoSpawn return.
- `HEAVY id= seq= tDial= tSpawn= len= sha= burstPrev1sBytes=
  burstNext1sBytes=` per first-seen 76/145/52 (`present=false`
  if missing). Burst bytes expose same-instant companions
  (PlayerSkin ~18.7 KB rides with AvailableCommands).
- `HEAVY-GAP from= to= gap= min= vs2= vs3= vs4= betweenPackets=
  betweenBytes= betweenChunks= betweenChunkBytes=` — verdicts vs
  2 s legacy floor / 3 s QA minimum / 4 s HeavyGate design, plus
  the traffic between heavies (backlog-compression evidence).
  First gap is `from=PLAYER_SPAWN`, report-only.
- `HEAVY-REPEAT …` for heavy re-sends (dimension/respawn),
  `HEAVY-LARGE …` for every packet ≥ `-heavy-large-bytes`
  (default 8192), and one `HEAVY-SUMMARY` line.

HeavyGate proof run (assert floor = design target, exit 5 if any
first-seen gap < 4 s):

```bash
./gophertest -capture -heavy-min-gap 4 -dial-timeout 90 \
  -spawn-timeout 90 127.0.0.1:19132 65 'sleep:20' 'chat:late' '/list'
grep -E '^(HEAVY|ASSERT heavy)' run.log
```

A gap that passes vs2 but fails vs3/vs4 (e.g. the measured
2.67 s first gap) is **not** a proven stagger — see
`docs/BROKEN_PACKET.md` lane-19 section.
