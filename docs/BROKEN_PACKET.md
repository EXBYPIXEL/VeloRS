# Broken packet / black screen — lane F capture diff (2026-12-15)

> **Supervisor update (2026-12-16 ~06:02 Tehran) — read first.**
> Current source has `HEAVY_STAGGER = 5000 ms` (was 4 s in the
> captures/QA below), PlayerSkin (93) is fully HeavyGate-gated
> with no pre-spawn exemption, and the RakNet send-ordinal ACK
> hold **is now wired into the HeavyGate** (verified by source
> read in this lane; no cargo, no build, no capture): the
> session task brackets encapsulation with
> `next_send_ordinal()` before/after, `record_sent` stores the
> resulting cutoff for the last heavy and for PLAYER_SPAWN,
> each session iteration polls `ack_state_before(cutoff)`, and
> `ready_at_for` gives the next heavy no ready instant until
> the previous heavy's (and the spawn's) cutoff is observed
> ACKed, then holds it a further `HEAVY_STAGGER` from that
> clear instant as well as from the send. A cutoff cleared by
> resend give-up / unacked overflow (`Unrecoverable`) never
> stamps a clear — fail-closed, no fail-open timer; teardown
> is the bound. Sections below are the historical record that
> led here and are superseded where they say the ACK primitive
> is "not yet wired" / "NOT wired" or "≥4 s gate design" (the
> current design value is 5 s). Nothing in this update is a
> new build, capture, or phone result — see "Honest limits"
> at the end. **Candidate, not proven:** do not claim the
> broken-packet/black-screen fix proven until a current-source
> capture and EXBY's phone test pass.

Phone report (EXBY): broken packet, screen black moments before, on
the APK built 14:24 UTC — i.e. **before** the lane-E server fix
(`src/server.rs` HeavyGate, landed after 14:24 UTC; dist linux
14:30 UTC also predates it). No `src/` edits in this lane; harness
changes only in `tools/gophertest/**` (`-capture`, `-dial-timeout`,
`-spawn-timeout`, `move:dx,dz` step, semantic audit in `audit.go`).

## Method

gophertunnel protocol 766 (`tools/gophertest/gophertest-f -capture
-dial-timeout 90 -spawn-timeout 90 <addr> 65`), fresh data-dir per
run, steps: `sleep:1, chat, /list, sleep:14, move:16,0, sleep:3,
chat, /list, move:-16,0, sleep:20, chat, /list` — 65 s read window
after spawn, covering the whole heavy-join stagger. Every inbound
packet dumped as `CAPTURE seq/tDial/tSpawn/id/name/len/sha` plus
per-id aggregates. gophertunnel decode is strict (trailing bytes =
decode error), so decodeErrors=0 means structurally well-formed.

Caveat: VM load was 9–22 on 1.5 CPU (parallel lanes), so absolute
timings are inflated/compressed vs phone; order, sizes and hashes
are load-independent. A 20 s dial timeout fired spuriously once.

## Captures

| build | binary | exit | inbound | decodeErr | unknown | chunks |
|---|---|---|---|---|---|---|
| velors 0.7.2 | `minecraft-bedrock-server-rust/dist/velors-linux-x86_64` (12:00 UTC, sha256 b9ca6f48…) | 0 | 1319 / 2480 (2 runs) | 0 | 0 | 80 / 137 |
| BH dist (pre-fix, ≈APK) | `bedrock-horizon/dist/bedrock-horizon-linux-x86_64` (14:30 UTC, sha256 e964acfc…) | 0 | 446 / 1748 (2 runs) | 0 | 0 | 59 / 98 |
| BH current | `~/workspace/bh-f-target/release/bedrock-horizon` | **build starved, see below** | — | — | — | — | TBD |

All runs: chat echo ×3, `/list` ×3 naming GopherTest, move ±16
blocks (one movement-correction each), heavy packets present and
ordered AvailableCommands → CreativeContent → CraftingData.

## Join-burst diff (velors 0.7.2 vs BH pre-fix)

First-seen order is identical through the pre-spawn burst:
NetworkSettings, PlayStatus, ResourcePacksInfo, ResourcePackStack,
StartGame, AvailableActorIdentifiers, BiomeDefinitionList,
UpdateAttributes, UpdateAbilities, UpdateAdventureSettings,
SetActorData, InventoryContent×3, InventorySlot×5, MobEquipment,
PlayerHotBar, SetTime, SetSpawnPosition, PlayerList,
ChunkRadiusUpdated, NetworkChunkPublisherUpdate, LevelChunk…,
then AvailableCommands+PlayerSkin (same instant), UpdateSoftEnum,
Text, CommandOutput, …, CreativeContent, …, CraftingData.

Heavy / large packet sizes (payload bytes):

| packet | velors 0.7.2 | BH pre-fix | note |
|---|---|---|---|
| StartGame (11) | 52856 | 52856 | sha differs (spawn/seed) |
| AvailableActorIdentifiers (119) | 8378 | 8378 | identical sha |
| BiomeDefinitionList (122) | 22132 | 22132 | identical sha |
| PlayerList (63, pre-spawn) | 18706 | 18706 | sha differs (uuids) |
| AvailableCommands (76) | 94500 (88 cmds, 59 enums, 247 values) | **95565 (94 cmds, 61 enums, 256 values)** | +6 cmds: clearspawnpoint, daylock, replaceitem, testfor, testforblock, titleraw |
| PlayerSkin (93, with 76) | 18685 | 18685 | same instant as AvailableCommands in both |
| CreativeContent (145) | 44840 | 44840 | **byte-identical sha a8eb2e32** |
| CraftingData (52) | 122061 (1191 recipes) | **136644 (1301 recipes)** | +27 shaped, +83 shapeless, stonecutter 158→198 |

Semantic audit (`audit.go`, real-client-style validation that
gophertunnel does not do):

- CraftingData: **0 anomalies in both** (no dup/zero recipe network
  IDs, no dup recipe IDs, shaped dims = inputs, all input/output
  item runtime IDs known from StartGame, counts in range).
- AvailableCommands: same 2 anomalies in both — duplicate `plugins`
  command and duplicate `pluginsAliases` enum (pre-existing in
  velors 0.7.2, so not the BH regression). No uppercase names, no
  alias/chained/enum/soft-enum offset out of range, no
  required-after-optional params in either.

So **no structurally or semantically malformed packet** was found
in the pre-fix BH join burst by gophertunnel. The only changed
heavy packets vs the phone-proven velors 0.7.2 are
AvailableCommands (+1065 B) and CraftingData (+14583 B);
CreativeContent is byte-identical.

## Timing (the differentiator)

Client-observed heavy gaps in these loaded-VM captures were
4.5–19.6 s (tick-thread stagger stretched by CPU starvation) —
but that is enqueue-time stagger: when the session send queue is
backlogged with chunks (phone: server + client on one device),
queued heavy packets flush back-to-back and the client-observed
gap compresses (lane-C measured AvailableCommands→CreativeContent
at **1.307 s** on an older binary). Black screen moments before
the broken-packet disconnect matches the known heavy-burst
black-screen regression shape (0.6.1–0.6.4): the client chokes
processing AvailableCommands+PlayerSkin (95.5 KB + 18.7 KB same
instant) followed too soon by CreativeContent (44.8 KB) and then
the largest packet, CraftingData (136.6 KB, +12 % vs velors).

**Exact broken-packet candidate: CreativeContent (145) arriving
compressed behind AvailableCommands (76)+PlayerSkin (93)** — with
CraftingData (52) as the second candidate if the disconnect lands
later in the stagger. It is a timing/burst failure, not a malformed
payload: every packet decodes strictly and audits clean.

## Current build verification

**Blocked by VM thrash, not by code.** `CARGO_TARGET_DIR=
~/workspace/bh-f-target cargo build --release` started 15:35 UTC;
`pocketrust` rustc started 15:57 UTC (so it includes the lane-E
HeavyGate `src/server.rs` of 15:44 UTC), but by 16:35 UTC it had
accumulated only ~53 s CPU: parallel lanes had 39–53 concurrent
`rustc` processes, load average 35–57 on 1.5 CPU, memory pressure
full avg10 ~28 %. A proxy capture against lane-E's own binary
(`bh-e-target`, 15:18 UTC) likewise starved in dial/spawn
(exit 2, i/o timeout at 16:45 UTC). The bh-f build finally ended
16:52 UTC **without producing a binary** (no
`bh-f-target/release/bedrock-horizon`, no `deps/`; only warnings
in the tail — consistent with OOM/starvation kill under load
37–46). Retry only once load drops.
Re-run once load drops:

```bash
export PATH=$HOME/.cargo/bin:$PATH
cd ~/workspace/bedrock-horizon
CARGO_TARGET_DIR=$HOME/workspace/bh-f-target cargo build --release --bin bedrock-horizon
# then the 65 s -capture run from Method above against it
```

Expected with HeavyGate (heavy packets gated on actual send time,
≥4 s after PLAYER_SPAWN send and ≥4 s after previous heavy
actually sent): heavy gaps ≥4 s client-observed even under chunk
backlog, same sizes/order as pre-fix, decodeErrors=0. **Not yet
verified — do not claim the fix proven until this capture and
EXBY's phone test pass.** Note `src/` kept changing under other
lanes during the build (animations/player/features/dimensions/
structures/worldgen after 16:06 UTC), so the eventual binary is a
~15:57 UTC snapshot for `pocketrust`, not a clean tree state.

## Lane 19 — capture harness heavy gaps (2026-12-15, code only)

Harness-only change (`tools/gophertest/heavy.go` +
`heavy_test.go`, wiring in `main.go`, docs in its README);
**not run and not built in this lane** (parallel-lane CPU), so
nothing below is a new measurement — it is how the next capture
must be read. No `src/` edits.

What was wrong with the old readout: the only heavy-gap check
was an ASSERT with a hard-coded **≥2 s** floor on first-seen
76→145→52, timed from dial. Lane G2 (`docs/QA_JOIN.md`) then
measured BH quiet-rerun gaps of **2.67–2.72 s / 4.01–4.06 s** —
printed PASS, while failing the ≥3–4 s QA target and the
HeavyGate ≥4 s design; and a loaded run collapsed to
**0.717 s / 0.005 s**. A 2 s floor cannot distinguish those.

Now every run (capture, default, graphical) prints stable
`HEAVY*` lines, diffable with `grep ^HEAVY`:

- `HEAVY-SPAWN source=playstatus2` — zero point is the
  PLAYER_SPAWN packet itself (2nd inbound PlayStatus), the
  event HeavyGate keys on; `dospawn-fallback` is printed
  explicitly if it was not captured. `HEAVY … tSpawn=` and
  `HEAVY-GAP from=PLAYER_SPAWN to=76` (report-only) follow.
- `HEAVY-GAP from=76 to=145 gap=… vs2=… vs3=… vs4=…` — all
  three yardsticks per gap (2 s legacy, 3 s QA minimum, 4 s
  gate design), so 2.67 s reads `vs2=PASS vs3=FAIL vs4=FAIL`,
  never a bare PASS. `-heavy-min-gap N` sets the assert floor
  (default 2, unchanged legacy meaning); a HeavyGate proof run
  uses `-heavy-min-gap 4` and exits 5 on any shorter gap.
- `betweenPackets/betweenBytes/betweenChunks/
  betweenChunkBytes` per gap: near-zero traffic + short gap =
  server sent too soon; heavy chunk backlog + short gap =
  queue flush compression (the phone shape). This separates
  gate bugs from backlog without server instrumentation.
- `burstPrev1sBytes/burstNext1sBytes` per heavy: catches
  same-instant companions the gap alone hides — PlayerSkin
  (93, 18685 B) rides with AvailableCommands, so the client
  actually absorbs ~114 KB at the 76 instant, not 95.5 KB.
- `HEAVY-REPEAT` for heavy re-sends (dimension change /
  respawn re-sync) with gap from the previous heavy of any
  id — first-seen asserts are blind to a re-burst.
- `HEAVY-LARGE` inventory of every packet ≥
  `-heavy-large-bytes` (default 8192: StartGame, PlayerList,
  BiomeDefinitionList, AvailableActorIdentifiers, PlayerSkin,
  chunks, heavies) and a one-line `HEAVY-SUMMARY`
  (present/ordered/repeats/large/minFirstGap + verdicts).
  Missing heavies print `present=false`; order is asserted
  explicitly (`heavy-order-76-145-52`).

Proof-run command for whoever builds next (quiet VM, fresh
data-dir, then EXBY phone test — phone stays ground truth):

```bash
cd tools/gophertest && go build -o gophertest .   # not done in lane 19
./gophertest -capture -heavy-min-gap 4 -dial-timeout 90 \
  -spawn-timeout 90 127.0.0.1:19132 65 \
  'sleep:1' 'chat:hello' '/list' 'sleep:14' 'move:16,0' \
  'sleep:20' 'chat:late' '/list' | tee heavy-proof.log
grep -E '^(HEAVY|ASSERT heavy|DONE)' heavy-proof.log
```

Pass bar for claiming the stagger proven headlessly:
`HEAVY-SUMMARY present=3/3 ordered=true … vs4=PASS`,
`ASSERT heavy-145-after-76>=4s PASS`,
`ASSERT heavy-52-after-145>=4s PASS`, decodeErrors=0 — and
still only a candidate until the phone joins without black
screen / broken packet. Offline unit tests
(`heavy_test.go`) pin the verdict logic to the G2 numbers
above (0.717/0.005 fail all; 2.67 passes vs2 only; 4.05
passes all) plus missing/repeat/large/fallback cases; they
were written, not executed, in this lane.

## Supervisor update — HeavyGate 5 s, PlayerSkin, RakNet ordinal ACK (2026-12-15 ~23:05 Tehran)

Docs-only lane: no `src/` edits, no cargo/build, no capture,
no phone test. Everything below is read from current source
(`src/server.rs`, `src/packets.rs`, `src/raknet.rs`, all
still being edited by parallel lanes at ~19:28–19:35 UTC)
plus the historical captures above. `dist/` artifacts
(APK 14:24 UTC, linux 14:30 UTC) predate all of it.

### HeavyGate is now 5 s, session-layer, send-stamped

- `HEAVY_STAGGER = Duration::from_millis(5000)`
  (`src/server.rs`), up from the 4 s design the captures and
  `docs/QA_JOIN.md` measured against (2.67–2.72 s /
  4.01–4.06 s quiet-rerun gaps, 0.717 s / 0.005 s loaded).
  Those numbers neither prove nor refute the current gate.
- The gate lives in the session layer, not the tick
  schedule: a heavy batch is ready at
  `max(last_heavy_sent_at, spawn_sent_at) + 5 s`, and
  `record_sent` stamps it only after encapsulation and
  every datagram has been handed to the socket. Enqueue-time
  stagger (the original compression bug: lane-C measured
  AvailableCommands→CreativeContent at 1.307 s
  client-observed) therefore no longer sets the spacing.
- Every PLAYER_SPAWN send (join or dimension change)
  re-arms `spawn_sent_at`, so dimension-change heavies are
  spaced from the dimension spawn, not just the join spawn.
- Classification is per packet and a batch is heavy if ANY
  packet in it is heavy (big: 76/145/52; skin-bearing:
  PlayerList TYPE_ADD 63 action 0, PlayerSkin 93;
  PlayerList TYPE_REMOVE is not heavy). Producer batches
  are split so each piece carries at most one heavy and a
  PLAYER_SPAWN piece carries none — the old
  single-packet-only test let multi-packet batches such as
  [PlayerList, AddPlayer] bypass the gate entirely.
- A queued StartGame/Disconnect blocks every heavy; a
  queued PLAYER_SPAWN/ChangeDimension blocks big heavies
  and PlayerSkin (and PlayerList ADD once a spawn has been
  sent), so a gate-ready heavy cannot land on a loading
  screen ahead of its spawn batch.
- Why 5 s and not 4.5 s (per the code comment): the extra
  margin absorbs client delivery lag — ordered reassembly
  behind the chunk flood delivered a heavy ~1.45 s after
  its datagrams were sent while the next heavy was
  observed promptly — so the client-observed gap stays
  above the 4 s QA floor. Read that precisely: the
  guarantee is **≥5 s between first sends**, not ≥5 s
  client-observed, and not even ≥4 s client-observed if
  delivery lag or loss exceeds the margin (see below).

### PlayerSkin (93) gating

- PlayerSkin is a post-spawn refresh (join-initialized /
  dimension OwnPlayerList), never the pre-spawn own-skin
  entry, so it gets **no pre-spawn exemption**: before any
  PLAYER_SPAWN has been sent it is held like a big heavy;
  after one, it is spaced 5 s from that spawn and from
  the previous heavy, and it stamps `last_heavy_sent_at`
  so the next heavy is held a full stagger after it.
  This closes the same-instant AvailableCommands+PlayerSkin
  burst (~95.5 KB + 18.7 KB) seen in the pre-fix captures.
- The only remaining exemption is a PlayerList-only batch
  before the first spawn (the own-skin entry that is
  supposed to precede PLAYER_SPAWN); it still stamps the
  gate, so the first big heavy is ≥5 s after it. After a
  spawn, PlayerList ADD is gated like any other heavy.
- Skin-gap history (code comment, graphical QA): PlayerSkin
  was observed 3.053 s before AvailableCommands (skin at
  spawn+5.73, commands at spawn+8.778) even though the
  server-side sends were a full stagger apart — the skin
  took the first gate slot, its stamp delayed
  AvailableCommands correctly, and ~1.45 s of delivery lag
  on the split skin packet compressed the client-observed
  gap; the plain capture measured 4.515 s. That is the
  direct motivation for 5 s over 4.5 s. It also means a
  future client-observed gap slightly under 5 s is not by
  itself proof the gate failed — check server send stamps
  and the harness `between*`/`burst*` fields first.

### RakNet ordinal ACK primitive — exists, NOT wired

- `src/raknet.rs` now has the primitive for the only
  spacing guarantee that survives packet loss:
  `Connection::next_send_ordinal()` (snapshot before/after
  encapsulating heavy A to get its ordinal range) and
  `Connection::has_unacked_between(start, end)` (true
  while any datagram first sent in that range is still
  unacked). Resends keep their original ordinal under a
  fresh datagram seq, so the range stays valid across
  NACK/timeout resends — tracking seqs would break.
  A unit test (`bh_raknet_heavy_ordinal_range_tracks_ack_
  across_resend`) pins this; it was read, not run, here.
- **It is not wired into the HeavyGate.** Grep confirms
  `next_send_ordinal` / `has_unacked_between` have no
  caller outside `src/raknet.rs` (definition, doc comment,
  and its own test only). The gate still spaces heavies by
  first-send time; it does not hold heavy B until heavy A
  is ACKed.
- Consequence under loss, stated plainly: all batches are
  reliable-ordered on channel 0, so one lost split part of
  heavy A holds A and everything after it in the client's
  order buffer; the resend that completes A releases A and
  B back-to-back in one delivery, however far apart the
  gate sent them. Resends also bypass the gate and never
  re-stamp it (immediate NACK resends and tick resends
  leave below the session layer), and delaying a resend
  cannot fix the back-to-back release. Until the ordinal
  range is wired in — snapshot around each heavy, hold the
  next heavy while `has_unacked_between` is true, and
  check `disconnected` first because a range can also
  clear via resend give-up / unacked overflow — the
  guarantee is first-send spacing only. Do not claim
  client-observed heavy spacing under packet loss.
- Related feed that does exist: `LossSignals` /
  `drain_loss_signals` give perf exact ACK/NACK/timeout
  counts and bytes, so the chunk window that creates the
  loss can shrink; that mitigates, it does not guarantee.

### Honest limits / what would prove it

- No new evidence in this lane: no build, no capture, no
  unit-test run, no APK, no phone test. Source was moving
  under parallel lanes while this was written, and the
  `dist/` APK (14:24 UTC) predates the 5 s gate,
  PlayerSkin gating, and the ordinal primitive — the phone
  broken-packet report was against that pre-fix shape and
  says nothing about current source, good or bad.
- The malformed-payload hypothesis remains ruled out only
  for the pre-fix join burst actually captured (strict
  gophertunnel decode, semantic audit clean, CreativeContent
  byte-identical to velors 0.7.2). Current-source payloads
  (AvailableCommands/CraftingData grew vs 0.7.2 and may
  have grown again) have not been re-captured here.
- Proof bar, unchanged in shape, updated in numbers:
  quiet-VM current-source capture with the lane-19 harness
  (`-heavy-min-gap 4` asserts the client-observed QA floor;
  use `-heavy-min-gap 5` only if asserting send-side design
  spacing, knowing delivery lag can legitimately shave the
  client-observed gap), `HEAVY-SUMMARY present=3/3
  ordered=true`, decodeErrors=0, no PlayerSkin riding with
  AvailableCommands (`burstPrev1sBytes`/`burstNext1sBytes`
  clean), then a fresh APK and EXBY's phone test. Phone
  stays ground truth; until it joins without black screen
  / broken packet, this is a candidate fix, not a proven
  one — and under packet loss it is not even a complete
  design until the ordinal ACK hold is wired.
