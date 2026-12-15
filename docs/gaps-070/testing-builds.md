# velors 0.7.0 — Testing / packets / builds audit (listing only)

Scope audited 2026-12-15 overnight (0.6.5 tree): `tools/gophertest/`
(gophertunnel harness), strict packet-decode coverage in `src/packets.rs`
(23 tests) + `tests/join_integration.rs` (1 test), the join sequence and
staggered heavy packets in `src/server.rs`, Android APK native-lib
verification, Windows mingw exe, Linux build, and `.github/workflows/ci.yml`.
**No code was changed.** Line numbers are current-tree anchors.

Snapshot caveat: other overnight work was editing `src/*.rs` while this audit
ran (`src/packets.rs` mtime 00:50 UTC, `src/entities.rs` 00:54, vs dist
artifacts built 00:23–00:28 UTC). Anything in `dist/` therefore predates the
current source and must be rebuilt + re-verified before any release claim.
`cargo test` was **not** run for this audit (tree in flux); test-failure
claims below are from reading the test against the current code.

Severity: **P0** = test suite / release artifact is lying or broken ·
**P1** = real regression can ship undetected · **P2** = detail wrong/missing ·
**P3** = polish.

## Headline findings

1. **P0 — `tests/join_integration.rs` is stale and should now fail.**
   `expected_prefix` (join_integration.rs:456-462) encodes the *pre-stagger*
   join burst: `0x4C` AvailableCommands at index 8, `0x91` CreativeContent,
   `0x34` CraftingData and `0x3F` PlayerList all *before* the 9 LevelChunks
   and PLAYER_SPAWN, and it reads the PlayerList username from
   `c.packets[24]`. Current `send_pre_spawn` (server.rs:2217-2251) sends none
   of those four pre-spawn; they arrive +3/+6/+9/+12 s after PLAYER_SPAWN via
   `tick_join_packets` (server.rs:10963-11001). So the prefix assertion, the
   chunk-window indices (29..38) and the PlayerList index all mismatch the
   current server. CI's only test job (`cargo test --release`) is therefore
   either red or has not run since the stagger landed — either way the one
   join regression test no longer guards the join.
2. **P0 — the gophertunnel harness is not in version control or CI.**
   `.gitignore` ignores `/tools` and `/dist` wholesale, so
   `tools/gophertest/{main.go,go.mod,go.sum}` never reach GitHub, and
   `ci.yml` has no gophertest job. README claims ("regression-tested against
   a real gophertunnel client", "must report zero decode errors" before a PR)
   are unenforceable for anyone but this machine: a fresh clone has no
   harness, no Go module cache (`tools/gopath`), no zig fallback
   (`dist/zig-cc.sh` + dlltool shim are also gitignored).
3. **P1 — gophertest cannot fail.** Decode errors go to stderr via slog
   `ErrorLog`; the program still prints `DONE OK` and exits 0. Only dial
   (exit 2) and DoSpawn (exit 3) are non-zero; a mid-run `READ ERROR` breaks
   the loop and still ends `DONE OK`. There are zero assertions — output is
   eyeballed. A packet that stops decoding entirely looks identical to
   success unless a human reads stderr.
4. **P1 — gophertest's default 12 s window races the staggered join.**
   The read deadline starts after `DoSpawnTimeout` returns, and CraftingData
   (step 3) is sent at PLAYER_SPAWN+12 s. A default run can end before (or
   exactly as) CraftingData arrives, so "0 decode errors on join" runs may
   never have decoded the largest packet (~115 KB). Use ≥20 s until fixed.
5. **P1 — strict decode coverage is mostly ID-only.** `builder_packet_ids`
   (packets.rs:~4957) checks only the first varuint of ~57 builder outputs.
   Full trailing-byte-exact checks exist for just a handful (MobEffect,
   Animate, PlaySound Y, CraftingData full decode, chest BlockActorData exact
   bytes). ~80 `*_packet` builders exist; several have no test at all
   (AddActor, BlockEvent, ChestLidEvent, ContainerOpenAt, ContainerSetData,
   MobArmorEquipment, MoveItemActor, PlayerAction, SetActorMotion,
   SetActorDataMovement, UpdateSoftEnum). The real strict decoder is
   gophertunnel — which per (2)/(3) is local-only and assertion-free.
6. **P1 — dist artifacts predate current source and sit next to traps.**
   `dist/` holds `PocketRust.apk/.exe` (old brand) and
   `velors-testA…testE*.apk` diagnostic builds beside `velors.apk/.exe`.
   Nothing stamps or checks which file is current; sending the wrong APK to
   the phone is one tab-completion away. (This audit verified the *current*
   `velors.apk` contents — see Builds — but that was manual, not scripted.)

---

## 1. gophertunnel harness — `tools/gophertest` (protocol 766)

Facts: single `main.go`, 201 lines, one function. `go.mod` pins
`github.com/sandertv/gophertunnel v1.43.0`, whose
`minecraft/protocol/info.go` has `CurrentProtocol = 766` — matches
`PROTOCOL_VERSION = 766` (config.rs:25) and the 1.21.50 target. The checked-in
binary `tools/gophertest/gophertest` (12 MB, not stripped) has the same mtime
minute as `main.go` (2026-12-14 14:36), so it is probably current, but nothing
verifies that (no version stamp, no rebuild step documented).

What it does well:

- Real RakNet + login + `DoSpawnTimeout(30s)`; a spawn failure is a hard
  exit 3. This is the only true end-to-end protocol check in the repo.
- `PacketFunc` counts every inbound packet ID and records first-seen order —
  exactly the data that diagnosed the black-screen burst.
- Step DSL: `chat:…`, `/command …` (CommandRequest, 0.4 s apart),
  `sleep:N`, `break:x,y,z` (UseItem break-block transaction).
- Prints decoded detail for Text, CommandOutput, AddActor (pos/vel/meta),
  AddItemActor, MoveActorAbsolute (first 3 + every 20th per actor),
  RemoveActor, MobEffect, ActorEvent, Animate, SpawnParticleEffect,
  PlaySound, SetActorData, SetHealth, Disconnect.

Gaps:

| # | Gap | Evidence | Fix location |
|---|-----|----------|--------------|
| G1 | No assertions / exit-code contract; decode errors and READ ERROR still exit 0 with `DONE OK` | main.go:53-55 ErrorLog→stderr; 165-170 read-error break; 198-200 unconditional DONE OK | count ErrorLog lines + read errors; exit 4 if >0; add `-expect id,id,…` / `-forbid` flags |
| G2 | Default 12 s window can miss CraftingData at spawn+12 s (headline 4) | main.go:34 `seconds := 12.0`; server.rs:10995 3 s/step | default 20 s; or wait until all 4 heavy IDs seen |
| G3 | No timestamps, sizes, or hashes per packet — burst/timing regressions (the black-screen class) are invisible except by eye | PacketFunc main.go:56-63 counts only | log `t+ms id len sha8` per packet (the /tmp/testD capture format, productised) |
| G4 | Step DSL can't express most gameplay: no move/auth-input, no inventory/container/craft/creative-take, no interact/use-item place, no respawn, no second client | main.go:83-124 four step kinds | add `move:`, `authinput:`, `stackreq:` (or scripted scenarios, §5); second identity flag |
| G5 | Packet counting keyed on `src.String() == addr` — dialing `localhost:19132` instead of `127.0.0.1:19132` silently counts nothing | main.go:57 | compare against `conn.RemoteAddr()` |
| G6 | Fixed identity (`GopherTest`, fixed UUID) — can't test two players, whitelist/ban/op paths, or same-name rejoin | main.go:55 | `-name`/`-uuid` flags |
| G7 | Interesting-packet printing is a hard-coded subset; ContainerOpen/InventoryContent/ItemStackResponse/CraftingData/CreativeContent/AvailableCommands/PlayerList/LevelChunk decode only implicitly (error → stderr) | main.go:141-183 switch | print one-line summaries for container/inventory/stack-response; assert heavy-4 arrival + decode |
| G8 | Not in git / CI (headline 2); binary committed-to-disk only, unstripped, no rebuild doc | `.gitignore` `/tools` | un-ignore `tools/gophertest/{main.go,go.mod,go.sum}`; CI job: build server, run harness 20 s, fail on decode errors |
| G9 | `break:` sends HotBarSlot 0 with empty held item and no preceding auth-input — fine for break, but no `place:` counterpart, so block-place/container-open paths are untestable from the harness | main.go:96-110 | add `place:x,y,z,face` + `interact:` steps |

## 2. Strict packet decode coverage

Inventory: 82 `PK_*` constants (packets.rs:27-109), ~80 `*_packet` builder
functions, 17 `parse_*` inbound parsers, 23 unit tests in packets.rs,
288 `#[test]` repo-wide (entities 44, packets 23, structures 20, worldgen 19,
containers 16, inventory 15, raknet 13, items 13, …), 1 integration test.

What is genuinely strict today:

- Trailing-byte checks (`r.remaining() == 0`): MobEffect (no ambient byte),
  Animate (float only for boat rowing), PlaySound (Y is varuint not zigzag).
- `crafting_data_packet_decodes_fully` — full self-decode of the ~115 KB
  packet; `block_actor_data_chest_exact_bytes`; `actor_positions_are_feet_based`;
  `start_game_contains_item_table`; item-wrapper / stack-request / auth-input /
  inventory-transaction roundtrips; creative entries sane + sorted.
- gophertunnel itself is a strict decoder for every packet it receives —
  *when run, for long enough, with stderr read* (G1/G2).

Gaps:

| # | Gap | Evidence | Fix location |
|---|-----|----------|--------------|
| D1 | `builder_packet_ids` asserts only the first varuint for ~57 packets — a truncated/misaligned body passes | packets.rs builder_packet_ids | per-builder golden bytes or self-decode with `remaining()==0`; at minimum length floors |
| D2 | Builders with no test at all: AddActor, BlockEvent, ChestLidEvent, ContainerOpenAt, ContainerSetData, MobArmorEquipment, MoveItemActor, PlayerAction, SetActorMotion, SetActorDataMovement, UpdateSoftEnum, PlayerInventory | grep of packets.rs tests vs builder list | add to builder_packet_ids + one strict case each for the entity/container ones |
| D3 | Inbound dispatch silently ignores unknown/unimplemented IDs — no log, no counter; a client sending ActorPickRequest (0x23, defined packets.rs:53) or any newer packet is invisible | server.rs dispatch `_ => {}` (~:2134); PK_ANIMATE / PK_SERVERBOUND_LOADING_SCREEN no-op | log-once per unknown ID + counter in `/status`-style dump |
| D4 | Only ~21 inbound IDs handled; parsers exist for 17. No fuzz/property test that parsers never panic on truncated/garbage payloads (panic=abort in release profile!) | Cargo.toml `panic = "abort"`; parse_* fns packets.rs:3696-4872 | truncation sweep test: every parser × every prefix length of a valid payload |
| D5 | No golden-capture regression: byte-exactness vs 0.5.1/BDS was done ad hoc in /tmp (PARALLEL_NOTES) and is not repeatable from the repo | PARALLEL_NOTES.md:57-66 | commit a small capture fixture (join burst ids/lens/hashes) + diff tool |
| D6 | LevelChunk has no strict-decode test in Rust (only gophertunnel/phone); biome/light/height regressions rely on eyeballing renders in `qa/` | no chunk test in packets.rs list | chunk roundtrip/self-decode test + gophertunnel chunk-count assert |

## 3. Join sequence & staggered heavy packets

Current sequence (server.rs): RequestNetworkSettings (protocol must equal
766, else PlayStatus 1/2 + disconnect, :2008-2032) → NetworkSettings +
compression toggle → Login → PlayStatus 0 + ResourcePacksInfo → (3
HAVE_ALL_PACKS) ResourcePackStack → (4 COMPLETED) `send_pre_spawn` batch:
StartGame, AvailableActorIdentifiers, BiomeDefinitionList, UpdateAttributes,
UpdateAbilities, UpdateAdventureSettings, SetActorData, InventoryContent
×3 (inv/armor/offhand), InventorySlot ×5 (UI cursor + 2×2 crafting),
MobEquipment, PlayerHotbar, SetTime, SetSpawnPosition → RequestChunkRadius
(clamped 2..view_distance) → ChunkRadiusUpdated → NetworkChunkPublisherUpdate
+ nearest-first chunk queue, first flush = `join_chunk_budget` (default 9,
clamped 9..128) LevelChunks → PlayStatus 3 PLAYER_SPAWN → heavy steps at
+3 s AvailableCommands (~94 KB), +6 s CreativeContent (~35 KB), +9 s
PlayerList own skin (~19 KB), +12 s CraftingData (~115 KB)
(`tick_join_packets`, server.rs:10963-11001). SetLocalPlayerAsInitialized →
phase Play; own-skin PlayerList resend suppressed while steps pending
(server.rs:2420-2432); other players get PlayerList+AddPlayer immediately,
and an UpdateSoftEnum "Player" broadcast goes out at initialized
(server.rs:2471).

This fixed the phone black screen (testE, EXBY-verified) — packet contents
were fine; the simultaneous burst was not. Remaining gaps:

| # | Gap | Evidence | Fix location |
|---|-----|----------|--------------|
| J1 | Join integration test encodes the old burst and should fail (headline 1); nothing asserts heavy-4 arrival, order, or ≥3 s spacing | join_integration.rs:456-478 | rewrite expected sequence; wait ≤15 s; assert ids at spawn+3/6/9/12 s ±tolerance and none before spawn |
| J2 | Fixed wall-clock 3 s steps, no client ack — on a slow phone the 115 KB CraftingData can still land mid-chunk-stream; on a fast one, creative menu is empty for ~6 s and commands unknown for ~3 s (UX + "is it broken?" reports) | server.rs:2271, 10995 | consider ack/loading-screen-aware pacing or shorter first step; document the 12 s warm-up in release notes / in-game hint |
| J3 | Multiplayer partially re-creates the burst: a second joiner triggers immediate PlayerList+AddPlayer to the newcomer plus UpdateSoftEnum broadcast, even while the newcomer's own heavy steps are pending | server.rs:2433-2471 handle_initialized | queue non-essential packets behind join steps, or at least test 2-client join on phone |
| J4 | Rejoin/disconnect mid-steps: `join_step` lives on the Player (player.rs:175,288) — a fresh session restarts at step 0 (good), but there is no test for disconnect at +4 s then rejoin, nor for dimension change during steps | no test | gophertest scenario + phone check (§5) |
| J5 | No join timing/size telemetry in server log — `[join] chunk radius` is logged, heavy-step sends are not (the [diag] logs were testD/E-only) | server.rs:2053 vs tick_join_packets silent | log each heavy step with bytes + ms since spawn |
| J6 | Chunk streaming after the first 9 has no completion signal/assert; a stalled queue looks like "world ends at spawn" | flush_chunk_queue/flush_all_chunk_queues | log chunks sent/total per player at spawn+30 s; gophertest LevelChunk count assert |

## 4. Builds — APK / Windows / Linux / CI

Verified manually in this audit (2026-12-15 ~00:55 UTC, artifacts from
00:23–00:28 UTC):

- **APK** `dist/velors.apk` (4.2 MB): `lib/arm64-v8a/libpocketrust.so`
  inside the APK is byte-identical to `dist/apk/lib/arm64-v8a/libpocketrust.so`
  and to `target/aarch64-linux-android/release/libpocketrust.so`
  (4,319,192 B, sha256 prefix `0dd7593986d9bb95`), stored **uncompressed**
  (ZIP_STORED, as build-apk.sh requires for mmap), ELF aarch64 stripped,
  contains version string `0.6.5`. Manifest: package `com.pocketrust.server`
  (kept for update installs), versionCode 21, versionName 0.6.5, minSdk 26,
  targetSdk 34, `extractNativeLibs=true`. classes.dex + manifest present;
  apksigner block present (POCKETRU.SF/RSA).
- **Windows** `dist/velors.exe` (4.6 MB): PE32+ x86-64 console, stripped,
  imports only system DLLs (kernel32, ws2_32, msvcrt, bcryptprimitives,
  api-ms-win-core-synch, ntdll) — no mingw runtime DLL dependency; contains
  `0.6.5`. Built via mingw if present, else zig-cc fallback (build-windows.sh).
- **Linux** `dist/velors-linux-x86_64` (5.1 MB): ELF x86-64 PIE, stripped,
  dynamically linked to glibc/libm/libgcc only; contains `0.6.5`.

Gaps:

| # | Gap | Evidence | Fix location |
|---|-----|----------|--------------|
| B1 | No scripted artifact verification: nothing checks APK .so hash vs target/, version string vs Cargo.toml, versionName/Code vs Cargo version, exe/ELF version, or STORED compression. The 0.6.0 "repackaged old .so" incident is exactly what this would catch | scripts/build-*.sh end at `ls -la` | `scripts/verify-dist.sh`: hashes, `strings` version grep, zip entry compression, manifest dump; run in CI + before Telegram send |
| B2 | versionCode/versionName are hand-edited in AndroidManifest.xml; Cargo version hand-edited separately; no consistency check — forgetting one ships an APK Android refuses as an update (same/lower versionCode) | AndroidManifest.xml:5-6 vs Cargo.toml:3 | verify script (B1) or generate manifest from Cargo version |
| B3 | CI APK is signed with a fresh debug keystore generated per run (dist/debug.keystore absent in CI) → CI APK cannot update-install over the locally signed APK on EXBY's phone, and vice versa | build-apk.sh keytool block; ci.yml build-android | document CI APK as install-fresh-only, or store the debug keystore as a CI secret |
| B4 | Windows zig fallback depends on gitignored `dist/zig-cc.sh` + dlltool shim — fresh clone without mingw cannot build the exe; CI uses apt mingw (fine) but local/CI linkers differ, so CI exe ≠ local exe | build-windows.sh:8-13; `.gitignore` /dist | commit zig wrapper under scripts/ or drop fallback and require mingw |
| B5 | No smoke run anywhere: CI builds all three artifacts and uploads them without executing any (no `--help`/version/boot-and-ping); Linux binary is glibc-dynamic with no stated minimum glibc | ci.yml (4 jobs, upload-artifact only) | CI step: run linux binary, ping MOTD 766; `wine` optional for exe; note glibc floor in release notes |
| B6 | CI hygiene: actions pinned by major tag only, Rust `stable` unpinned, no clippy/fmt job, no gophertest job (G8), no artifact checksums/retention, no concurrency cancel; Android job relies on setup-android license handling implicitly | ci.yml | pin toolchain, add clippy `-D warnings` (or allow-list), checksums in artifact names |
| B7 | Stale/trap artifacts in dist/ (headline 6): PocketRust.* + testA–E APKs beside release files; dist predates current src after overnight edits | `ls dist/` | archive diagnostics to dist/diag/ with dates; verify-dist (B1) prints mtime vs src |
| B8 | APK is arm64-v8a only — fine for EXBY's Xiaomi 12T Pro, but any 32-bit/x86 emulator test is impossible; no ABI note in README/release | build-apk.sh single target | document arm64-only; add x86_64 lib only if emulator testing is wanted |
| B9 | `panic = "abort"` + stripped release = phone crash gives no Rust backtrace; crash-reports/ exists but nothing ties an APK build to a crash report | Cargo.toml profile.release | embed build hash/date string in .so + log it at startup (also serves B1) |

## 5. Test matrix — smallest details

Layers: **U** = Rust unit/integration, **G** = gophertest scenario,
**P** = EXBY phone (ground truth; never claim fixed from U/G alone).
Timing rule for every join-adjacent case: commands usable ≈ spawn+3 s,
creative menu ≈ +6 s, own skin ≈ +9 s, crafting recipes ≈ +12 s — a check
run before its packet lands is a false failure.

### 5.1 Join / HUD
- U: rewritten join_integration — exact ID order through PLAYER_SPAWN;
  heavy-4 absent before spawn, present in order at +3/6/9/12 s (±1 s);
  PlayerList carries Token-JWT username; 9 chunks before spawn at radius 4.
- G: 20 s run, zero decode errors (exit-code enforced, G1); LevelChunk
  count ≥ budget; first-seen order matches §3; chat + `/list` answered.
- P: cold join on phone — joystick + hotbar visible (the black-screen
  signature was fly buttons only), hearts/hunger/XP bar correct, skin loads
  without opening pause menu, no black screen at spawn/+3/+6/+9/+12 s marks;
  rejoin after disconnect at ~+4 s; second player joins while first is
  still in heavy steps (J3).

### 5.2 Creative keep-item
- P (primary): creative → take diamond sword + 64 stone from menu *after*
  +6 s → close menu → item in hotbar with correct count/icon → place/break
  with it → reopen creative, take same item again (stack behaviour) →
  switch survival → item persists → relog → item persists with same slot.
- G (once G4 lands): ItemStackRequest creative-take action → ItemStackResponse
  success + InventorySlot echo with matching stack id/count.
- U: creative entries sane/sorted (exists); stack-id determinism on
  creative take (add).

### 5.3 Chest open
- P: place chest → open: UI opens, lid animates (BlockEvent), contents
  empty → put 64 stone + sword in → close (lid closes) → reopen: contents
  intact → break chest: contents drop as items → double chest: 54 slots,
  both halves' lids → second player opens same chest (contents sync).
- G: interact step (G9) → ContainerOpen with real block pos + window type,
  InventoryContent with dynamic container id, ContainerClose roundtrip.
- U: container_sync sub-containers/storage (exists); chest BlockActorData
  exact bytes (exists); ContainerOpenAt/SetData strict case (D2).

### 5.4 Craft
- P: *after* +12 s — 2×2: 1 oak log → 4 planks (preview shows, take,
  ingredients consumed) → crafting table 3×3: planks+sticks → wooden
  pickaxe → shift/repeat craft stops at grid limit (preview cap) → wrong
  recipe shows no output → close table mid-grid: ingredients returned.
- G: stack-request craft actions preserved (U exists:
  craft_stack_actions_preserved); full CraftingData decode (exists U;
  G must actually receive it — G2).
- U: recipe network-id mapping (exists); crafting preview cap cases (add
  exact counts: grid for 3 crafts, request 10 → 3).

### 5.5 Fall damage
- P: survival, full hearts — fall 3 blocks: 0 damage; 4 blocks: 1 (½ heart);
  10 blocks: 7; into water: 0; onto hay: reduced; creative fall: 0.
  Watch SetHealth/UpdateAttributes agree with hearts shown.
- G: SetHealth printed (exists) — scripted teleport-up + auth-input fall
  once G4 lands; assert SetHealth sequence 20 → 19 → 13.
- U: scripted auth-input fall 4/10/23 → 1/7/20 damage; water/hay/slime
  reductions (per player-survival.md headline).

### 5.6 Mob death
- P: `/summon pig` → hit until death: hurt flash + sound, death animation/
  ActorEvent, porkchop drops (AddItemActor), XP orbs, corpse removed
  (RemoveActor), no ghost hitbox; zombie burns at dawn / drops loot;
  kill with Looting sword: increased drops.
- G: `/summon` + break/attack steps → AddActor type/pos, ActorEvent death,
  AddItemActor loot, RemoveActor — all printable today except attack.
- U: entities.rs death/loot tests (44 tests exist — audit which assert
  loot table + removal, add missing).

### 5.7 Village doors
- P: find village → every house door: both halves present, aligned with
  path/threshold, opens/closes with sound, state syncs to second player,
  villager paths through open door and is blocked by closed, door not
  floating/buried after ground flattening, no door inside wall/floor.
- G: join at village seed → AddActor villager count/types, no decode
  errors in structure chunks.
- U: structures.rs door-connector/threshold tests (20 tests exist — assert
  door column has path block + clear 1×2 opening for every house piece).

### 5.8 Cross-cutting smallest details
- MOTD pong shows `;766;1.21.50;`; wrong-protocol client gets PlayStatus
  1/2 + readable disconnect, not a hang.
- Chat echo, `/list`, command tab-completion only after +3 s (document).
- Hotbar scroll syncs MobEquipment to other players; held item visible.
- Death → respawn screen → respawn at spawn/bed with health 20, inventory
  per keepInventory gamerule.
- Dimension change (nether portal) during heavy steps and after (J4).
- Server restart with player data: inventory/position/gamemode restored.

## 6. Priority order for 0.7.0 (testing/builds only)

1. Fix `join_integration.rs` to the staggered sequence + heavy-4 timing
   asserts (J1) — CI green means something again.
2. Un-ignore + CI the gophertest harness with exit-code contract and 20 s
   default (G1/G2/G8); per-packet t/id/len/hash log (G3).
3. `scripts/verify-dist.sh` (B1/B2/B7): .so hash vs target, version strings
   vs Cargo, manifest versionCode/Name, STORED check, trap-artifact warning;
   run before every Telegram APK send.
4. Parser truncation sweep (D4) — panic=abort makes this P1, cheap to add.
5. Strict cases for untested builders (D2) + unknown-inbound-ID logging (D3).
6. CI smoke run + checksums + pinned toolchain (B5/B6); decide CI APK
   signing story (B3).
7. Harness step extensions (move/auth-input/stackreq/interact, G4/G9) so
   §5.2–5.6 become G-layer instead of phone-only.
