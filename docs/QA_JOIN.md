# QA_JOIN — Lane G2 join/spawn/survival (2026-12-15, Tehran evening)

> **Supervisor sync (amended 2026-12-16 ~06:02 Tehran per
> `docs/SUPERVISOR_C2_QA_JOIN_VERIFY.md`) — read first.**
> Current source design is `HEAVY_STAGGER = 5000 ms` (5.0 s,
> session-layer, send-stamped; was 4 s in the lane-G2 captures
> below), PlayerSkin (93) is fully HeavyGate-gated with no
> pre-spawn exemption, and PlayerList (63) TYPE_ADD is heavy
> (only exemption: before the first spawn, a batch whose only
> heavy is a PlayerList ADD, e.g. [PlayerList, AddPlayer] after
> splitting; it still stamps the gate. PlayerList with a
> missing/unknown action byte is heavy, fail-closed; only
> TYPE_REMOVE action 1 is light). See
> `docs/BROKEN_PACKET.md` supervisor update for the mechanism.
> Read the numbers precisely: the guarantee is **>=5.0 s
> between first sends** (the stamp is taken after encapsulate
> + socket hand-off, and readiness is `max(last_heavy+5s,
> prev_ack_clear+5s, spawn+5s, spawn_ack_clear+5s)`, so
> first-send spacing is >=5 s plus send duration), NOT
> >=5.0 s client-observed —
> ordered delivery lag behind the chunk flood (~1.45 s
> measured on PlayerSkin) legitimately shaves the observed
> gap, which is exactly why the design went 4 s -> 5 s.
> The QA pass floor therefore stays **>=4.0 s
> client-observed** (`-heavy-min-gap 4` /
> `heavy_gap.py --min-gap 4`; use 5 only when asserting
> send-side spacing from server stamps, never as the
> client-observed bar). Gate shape, unchanged: **3 quiet
> captures** on one pinned binary + graphical QA + an APK
> built from that **same frozen source snapshot**, then
> EXBY's phone test. The candidate2 captures below DID run
> against the 20:20 UTC binary and passed 3/3 (30 PASS /
> 0 FAIL each), but on-disk source has since moved past that
> binary, so that evidence does not transfer to current
> source — the gate is BLOCKED for current source until
> freeze + build + 3 fresh quiet captures on that snapshot.
> The RakNet ordinal-ACK hold IS wired now, fail-closed,
> twice: prev-heavy cutoff and PLAYER_SPAWN cutoff; readiness
> stays blocked while either is uncleared, and once cleared
> the stagger also runs from the ACK-clear instant
> (`clear + HEAVY_STAGGER`), so a late resend gap-fill cannot
> compress the next gap. Give-up/overflow never stamps a
> clear (no fail-open timer; teardown is the bound); an empty
> ordinal range (no datagram produced) clears at send.
> Caveat: that is code inspection only — no loss-injection
> capture or phone test yet proves it on the wire. Do not
> claim the black-screen/broken-packet fix proven until
> fresh captures on the current snapshot and the phone test
> pass.

## Verdict: HeavyGate IMPROVED, not proven >=3-4s — do not claim fix complete

EXBY explicitly confirmed build/run. Built current BH source into
separate `~/workspace/bh-g-target` (release, 95m42s under load
30-50 from parallel lanes; binary 2026-12-15 17:12 UTC, 7,495,096 B).
No `src/` edits, no push. Ran `GFX_ONLY=survival,tps` (join always
on), seed 20261215, BH x3 + velors 0.7.2 dist x1, same scenario.

Caveat on "current source": `src/server.rs` (HeavyGate,
HEAVY_STAGGER=4s) modified 15:44 UTC, before the main crate compiled,
so the gate is in the binary. But src kept changing during the long
build (features.rs 16:35, plugins.rs 16:38, config.rs 16:53 UTC) and
on-disk source now FAILS to compile: `src/features.rs:250`
error[E0271] LegacyPositionalRandom Source type mismatch
(features::LegacyRandom vs horizon_core::random::LegacyRandom).
Incremental rebuild EXIT=101. An APK from current on-disk source is
blocked until the owning lane fixes that; lane G2 must not edit src.

## Heavy-packet gaps, client-observed (the black-screen metric)

| run | 76 AvailableCommands | 145 CreativeContent | gap 76->145 | 52 CraftingData | gap 145->52 |
|---|---|---|---|---|---|
| BH run1 (load/render 5.1s) | t+15.87 len=95476 | t+16.59 len=44840 | **0.717s FAIL** | t+16.60 len=136644 | **0.005s FAIL** |
| BH rerun (quiet) | t+7.54 | t+10.26 | 2.721s | t+14.31 | 4.056s |
| BH rerun2 (quiet) | t+7.70 | t+10.37 | 2.670s | t+14.39 | 4.013s |
| velors 0.7.2 | t+8.67 len=94500 | t+10.60 len=44840 | 1.926s FAIL(<2s) | t+13.60 len=122061 | 2.997s |
| laneC BH old binary | t+9.39 | t+10.70 | 1.307s FAIL | t+13.62 | 2.921s |

- vs the >=2s assert: BH reruns PASS both gaps (24/24 checks,
  DONE OK, exit 0); velors 0.7.2 FAILs first gap (1.926s).
- vs EXBY/coordinator >=3-4s target: BH first gap 2.67-2.72s
  **FAIL (<3s, well under the gate's 4s design)**; second gap
  4.01-4.06s PASS. So HeavyGate doubled the old 1.307s gap but
  client-observed spacing is NOT >=4s. Possible causes (not
  proven here): 76 decode/queue delay on the client compressing
  the observed gap, or a non-single-packet 76 batch bypassing
  `is_heavy_join_batch` (packets.len()==1 required).
- Run1 shows compression can still collapse gaps to ~0 under
  load/client render stall — exactly the phone black-screen
  shape. Phone remains ground truth; joystick/hotbar are NOT
  captured by this headless client (HUD PNG is synthetic).

## Other metrics (BH rerun2 vs velors 0.7.2, seed 20261215)

| metric | BH (17:12 binary) | velors 0.7.2 |
|---|---|---|
| checks | 24/24 PASS | 22/24 (effect cmd, heavy gap) |
| spawn | -138.5,69,57.5 grass_block y=68 | -139.5,72,58.5 oak_leaves y=71 |
| chunks at spawn snapshot | 18 (593,746 blocks) | 14 (463,313) |
| LevelChunk packets / decoded final | 69 / 69 | 69 / 69 |
| chunk decode errors / unknown hashes | 0 / 0 | 0 / 0 |
| survival health/hunger/XP/armor/spectator/sleep | PASS all | PASS except /effect |
| TPS / MSPT | 17.30 / 8.54ms PASS | 16.80 / 11.33ms PASS |
| skin relayed 64x64 | PASS | PASS |

compare.py velors072 -> bh-rerun2: 0 regressions, 2 fixes
(survival-effect-command, heavy-145-after-76>=2s); COMPARE.md in
qa/laneG2-bh-rerun2/.

## Screenshots (first seconds, sent to Telegram)

- `tools/graphical-client/qa/laneG2-bh-rerun2/01-spawn-{fpv,hud,top}.png`
  — textured grass/leaves terrain, hp=20 hunger=20, not black.
- `tools/graphical-client/qa/laneG2-velors072/01-spawn-{fpv,hud}.png`
  — spawn on oak leaves, textured, not black.
- survival: `qa/laneG2-{bh-rerun2,velors072}/12-survival-fpv.png`.
Artifacts: qa/laneG2-bh{,-rerun,-rerun2}/, qa/laneG2-velors072/
(summary.txt, report.json, 15 PNGs each; logs qa/laneG2-*.log).

## Recommendation to coordinator

Do NOT build/ship an APK claiming HeavyGate proven >=4s. First:
(1) fix features.rs:250 compile error (owning lane), rebuild;
(2) explain/fix the 2.67s first gap (instrument server send times
vs client decode, check 76 batch shape); (3) rerun this QA, then
EXBY phone test decides black-screen/HUD.

## Lane18 QA harness: >=4s assert + screenshots (code only, 2026-12-15)

Scope was `tools/graphical-client/` + this file; no server/build/
QA run was executed. The >=2s heavy assert lives in
`tools/gophertest/main.go` (outside lane18 scope, untouched), so
the >=4s bar is enforced as a post-run gate instead:

- `tools/graphical-client/heavy_gap.py` (308 lines): parses a qa
  dir's `report.json`; asserts 76/145/52 present in order and
  gaps 76->145, 145->52 each **>=4.0s client-observed**
  (ms-precision `gap=` detail, cross-checked against rounded
  `first=t+` times; `--min-gap <4` refused, no softening).
  Screenshots: `01-spawn-{fpv,hud,top}.png` must exist, be valid
  PNGs (>=320x200, >=1KiB), decode (pure-python, sampled) and not
  be >=99.5% pure-black / single-colour; every PNG inventoried
  (dims/bytes/sha256/black-frac/distinct/mean-lum) into
  `HEAVY_GAP.md` + `heavy_gap.json`. Exit 0/1/2 = pass/fail/usage.
- `tools/graphical-client/run.sh`: always pins `-gfx-out`
  (default `qa/<stamp>`) and runs the gate after gophertest;
  gophertest's exit code is never masked by the gate's.
- `tools/graphical-client/test_heavy_gap.py`: stdlib unit tests
  incl. the rerun2 shape (2.67s FAIL / 4.013s PASS), missing
  packet/screenshot, black screenshot. Not executed by lane18.
- README/BH_QA/MATRIX notes updated (MATRIX.md note will be
  overwritten by matrix regen until gophertest/matrix.go syncs).

Expected verdict on the rerun2 artifacts above, once run:
**FAIL** — gap1 2.67s <4s (gap2 4.013s PASS, spawn trio
non-black). Next BH candidate must pass this gate on a quiet
machine and then EXBY's phone test; neither alone proves the
black-screen fix.

## Current-binary QA plan + APK gate (amended 2026-12-16 ~06:02 Tehran per SUPERVISOR_C2_QA_JOIN_VERIFY, 5.0 s stagger + ACK hold)

This section supersedes the recommendation above for the current
candidate. It is a plan + gate, not a new QA run: no cargo was run
and no `src/` file was edited for this update. Design stagger is
5.0 s send-side + ACK hold (see header); the candidate evidence
below is from the 4 s era, the candidate2 evidence is from the
5.0 s gate on the 20:20 binary, and neither covers current
source, which has moved past that binary.

### Binary identity (pin this, or the QA proves nothing)

| artifact | mtime (UTC) | bytes | sha256 |
|---|---|---|---|
| `target/release/bedrock-horizon` (candidate2 binary) | 2026-12-15 20:20:25 | 13,792,296 | `1790c6668845f417ca0eda88f86a3c825b80cd1e48a546896270c5a6bfbb9d6b` |
| `dist/bedrock-horizon.apk` (on disk; snapshot identity not recorded here) | 2026-12-15 20:29:04 | 11,493,855 | `b2561f5bc36d8786f21defc98ea8776db119b9eef735433206f5e806771dd44d` |

- Superseded candidate evidence: `tools/graphical-client/qa/bh-candidate-20261215/`
  (18:10-18:11 UTC, seed 20261215, spawn + survival snapshots,
  against the old 18:08 UTC / 12,569,960 B binary). That binary
  predates the 5.0 s stagger and the full PlayerSkin/PlayerList
  gating, so its gaps are historical evidence only.
- Candidate2 evidence: `tools/graphical-client/qa/bh-candidate2-run{1,2,3}/`
  (summaries 2026-12-15 20:21-20:22 UTC, against the 20:20
  binary above) — see the 3/3 numbers under Current evidence.
- Source drift: `src/*.rs` mtimes run to 2026-12-16 02:28 UTC
  at verify time (`src/server.rs` 02:25) and were still
  advancing on recheck (~02:34 UTC), i.e. on-disk source is
  **not** the 20:20 candidate2 binary. Any rebuild is a new
  candidate and restarts this whole gate; never mix evidence
  across binaries.
- The dist APK on disk (20:29 UTC) postdates the candidate2
  binary, but no frozen-snapshot identity for it is recorded
  here, and current source has moved past both. It must not be
  sent or described as a build of current source.

### Current evidence, honestly

- Old candidate (18:08 binary): `heavy_gap.py` gate **8/8
  PASS** — spawn->76 gap 8.778s, 76->145 gap 4.459s,
  145->52 gap 4.514s (all >=4s client-observed), spawn
  screenshot trio non-black.
- But its `summary.txt` is **27 PASS / 1 FAIL**: PlayerSkin (93)
  sits only **3.053s** before AvailableCommands (76)
  (`heavy-adjacency-93-seq70>=4s FAIL`, len=24830). The 8/8
  headline does not include this adjacency check, so quoting
  "8/8 PASS" alone would be misleading.
- Candidate2 (20:20 binary) closed that FAIL: 3/3 captures
  `bh-candidate2-run{1,2,3}`, each **30 PASS / 0 FAIL**,
  HEAVY_GAP 8/8, gaps 76->145 / 145->52 =
  5.007/5.011, 5.002/5.005, 5.002/5.006 s; spawn->76 =
  4.759 / 4.848 / 9.758 s; PlayerList-63 adjacency
  5.399 / 5.246 / 10.349 s; PlayerSkin-93 adjacency
  5.001 / 5.006 / 4.944 s (all >=4 s); 0 unknown hashes.
  So the heavy-gap part of the gate WAS met for that binary.
- **Verdict: heavy-gap gate met for candidate2 binary; APK
  gate BLOCKED for current source** (2026-12-16, past the
  20:20 binary) until freeze + fresh build from that frozen
  snapshot + 3/3 quiet captures below + graphical QA on that
  snapshot, then EXBY's phone test. Candidate2 evidence does
  not transfer across the source drift.

### Heavy-gap capture steps (per candidate binary)

1. Freeze one source snapshot: record binary path, mtime, size,
   sha256, newest `src/*.rs` mtime, and a snapshot identity
   (commit/tree hash or file-hash manifest) before the run;
   re-check sha256 after. If either changed mid-run, discard
   the run. This same snapshot identity is what the APK must
   later be built from (see APK gate) — QA evidence from one
   snapshot never covers an APK built from another.
2. Quiet machine only: note load average in the report. The
   lane-G2 run1 collapse (gaps 0.717s / 0.005s under load) is
   the failure shape being guarded against; a loaded run is
   evidence of risk, never a pass.
3. Capture (join scope; full graphical matrix is a separate gate):

   ```sh
   cd ~/workspace/bedrock-horizon
   VELORS_BIN=$PWD/target/release/bedrock-horizon \
   GFX_SEED=20261215 GFX_ONLY=survival,tps \
   GFX_OUT=$PWD/tools/graphical-client/qa/bh-<candidate>-run<N> \
     tools/graphical-client/run.sh
   echo "run.sh exit=$?"   # gophertest code, else heavy_gap.py code
   ```

   `run.sh` passes `-heavy-min-gap 4` to gophertest and then runs
   `heavy_gap.py --min-gap 4` (which refuses <4; do not soften).
   That 4 is the client-observed QA floor, not the design
   value: the gate spaces first sends >=5.0s, delivery lag
   shaves the observed gap, and a client-observed gap in
   [4.0s, 5.0s) is a PASS, not a gate failure — check server
   send stamps before calling the gate broken. Conversely a
   gap <4.0s client-observed FAILs the run however clean the
   send stamps look; report both numbers.
4. Repeat **3 quiet runs** on the same pinned binary from the
   same frozen snapshot. One pass is not a gate pass; gap
   compression is intermittent, and all 3 must pass — a 2/3
   with one compressed gap is a FAIL, not a majority vote.
5. From each run's `summary.txt` + `report.json` + `HEAVY_GAP.md`,
   record verbatim: packet seq / first-time / len for 76, 145,
   52; gaps spawn->76, 76->145, 145->52; repeat-heavy adjacency;
   PlayerList (63) and PlayerSkin (93) adjacency to nearest
   heavy and to PLAYER_SPAWN; betweenBytes/betweenChunks;
   total PASS/FAIL counts. Adjacency rules being verified:
   PlayerSkin 93 is fully gated (no pre-spawn exemption, it
   stamps the gate so the next heavy is a full 5.0s send-side
   after it, and it must never ride in the same instant/batch
   as AvailableCommands 76); PlayerList 63 TYPE_ADD (action 0)
   is heavy, with the sole exemption of a batch whose only
   heavy is a PlayerList ADD before the first spawn (e.g.
   [PlayerList, AddPlayer] after splitting; own-skin entry)
   which still stamps the gate so the first big heavy is
   >=5.0s send-side after it — after a spawn, PlayerList ADD
   is gated like any heavy; PlayerList TYPE_REMOVE (action 1)
   is not heavy, and a missing/unknown action byte is heavy
   (fail-closed). Order is not FIFO: a big heavy may overtake
   earlier queued post-spawn skin heavies (priority in
   `take_next_outbound`; adjacency unchanged — candidate2
   runs 1-2 show PlayerSkin after 52). A batch is
   heavy if ANY packet in it is heavy, so adjacency is
   checked per batch, not per single-packet batch. Every
   PLAYER_SPAWN (join or dimension change) re-arms the gate,
   so dimension-change heavies are spaced from the dimension
   spawn too. A FAIL anywhere is reported with its exact
   number, not rounded up or hidden behind the 8/8 sub-gate.

### Graphical QA steps

1. Require `01-spawn-{fpv,hud,top}.png` + survival snapshots in
   **each of the 3 capture dirs** (graphical evidence from one
   run does not cover the other two); `heavy_gap.py` inventories
   every PNG (dims, bytes, sha256, black_frac, distinct colours,
   mean luminance) and fails a >=99.5% black / single-colour
   spawn trio.
2. Also **look at the images**: textured terrain at spawn (not
   void/leaves-only), sane surface block, skin relayed, HUD
   health/hunger. Black-fraction alone is not a visual pass.
3. Require 0 chunk decode errors and 0 unknown block hashes in
   `summary.txt`; record chunks/blocks decoded at spawn.
4. Send the spawn screenshots to EXBY with the numbers. State
   the limit every time: this headless client is not the real
   Bedrock renderer and its HUD is synthetic — joystick/hotbar
   on the phone are **not** proven by these PNGs.

### APK gate criteria (ALL must hold before an APK is sent)

- [ ] Fresh APK built from the **same frozen source snapshot**
      as the QA'd binary (same snapshot identity recorded at
      freeze time — commit/tree hash or file-hash manifest,
      not just "built the same day"); verify the native library
      inside the APK (version/timestamp/hash) actually is that
      build — a repackaged older `.so` fails the gate outright.
      If source moved after the QA captures, the APK is a new
      candidate: rebuild the QA binary from that snapshot and
      redo all 3 captures, never mix snapshot evidence.
- [ ] 3/3 quiet heavy-gap captures on that binary (5.0s
      send-side stagger): order 76->145->52, and **every** gap
      >=4.0s client-observed — spawn->76, 76->145, 145->52, any
      repeat heavy, and PlayerList-63 / PlayerSkin-93 adjacency
      to nearest heavy and to PLAYER_SPAWN (PlayerList pre-spawn
      own-skin exemption still stamps the gate; PlayerSkin has
      no exemption and never rides with 76). Gaps in [4.0s,5.0s)
      pass the floor; <4.0s fails that run and the gate.
- [ ] `summary.txt` has **0 FAIL** (not just heavy_gap 8/8),
      0 decode errors, 0 unknown hashes, no broken-packet or
      black-screen lines in the server/client logs.
- [ ] Graphical QA above passes on all 3 capture dirs,
      screenshots visually checked and sent to EXBY with exact
      gap numbers, snapshot identity, and binary sha256.
- [ ] Only then: APK to EXBY as a **phone-test candidate**.
      No "fixed / vanilla / complete" claim until his real
      client joins with joystick + hotbar visible and no black
      screen or broken packet. His phone is ground truth; if it
      fails there, this gate reopens regardless of headless PASS.
      Known limit to state with the APK: the RakNet ordinal-ACK
      hold is wired into the HeavyGate (prev-heavy + PLAYER_SPAWN
      cutoffs, fail-closed, stagger also runs from the ACK-clear
      instant), but that is code inspection only — no
      loss-injection capture or phone test yet proves it on the
      wire under packet loss.
