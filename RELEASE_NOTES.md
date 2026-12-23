# velors 0.0.0-beta — three-platform build (2026-12-23)

Android APK (versionCode 28, new panel), Windows x86_64 and
Linux x86_64 builds from one merged tree:

- Generation and mob AI are each selectable: `bedrock` =
  Helix (default), `java` = Horizon. The selected engine is
  live or the server refuses to start; there is no silent
  fallback to local generation/mob AI.
- Helix mob AI covers 171/178 goals; the remaining 7 are a
  known limit, not claimed complete.
- Portable desktop layout: data lives beside the executable,
  the full folder layout is created on first boot, Helix
  registry data self-installs, and the vanilla bundle
  installs in the background when both engines are bedrock.
  Console `tps` command added; shutdown is bounded.
- Boot-tested from an empty folder on Linux: both bedrock
  engines live, TPS 20.0/20. The Windows build is
  cross-compiled and was not run on Windows; the APK still
  needs a real-phone test. Not claimed vanilla-complete.

The Mojang vanilla bundle and Helix registry data are not in
this repository; they download at install/first run. The
Helix sidecars ship as separate programs with their license
files.

---

# Bedrock Horizon 0.0.0-beta (experimental candidate, unreleased — 2026-12-15)

**Not a release. No GitHub push. Not phone-verified, not complete,
not vanilla, and not a replacement for velors 0.7.2. No new APK
until the heavy-packet gaps pass (gate below).**

Snapshot note: synced 2026-12-15 23:31 Tehran (20:01Z).
`src/` recount in `PROVENANCE.md` (19:58Z) and
`docs/gaps-bh/checklist.md` (19:58Z re-audit): 188,444 lines /
36 files; `crates/` unchanged at 392,577 `*.rs` lines excl.
`target/`. Parallel lanes may still move `src/` after that
snapshot, so recount/re-grep before quoting. This lane ran no
cargo and edited no `src/` file: counts/wiring below are
source/grep snapshots, not a build result, and nothing below is
phone-verified. Compiling, where it happens, is not vanilla
behaviour.

## Current state: tests, QA, APK (2026-12-15 23:31 Tehran)

- **Targeted tests: 10/13 passing, 3 failing — fixes in
  progress.** That is a targeted subset, not the full test
  suite, not graphical QA, and not a phone test. Do not quote
  it as "tests pass" or as vanilla proof until the 3 failures
  are fixed and the targeted set is rerun green on a pinned
  source snapshot.
- **Graphical/protocol QA: BLOCKED / not yet rerun on the
  current gate.** No capture has run the current
  `HEAVY_STAGGER = 5.0 s` session-layer gate (all captures in
  `docs/QA_JOIN.md` ran the earlier 4 s design; supervisor sync
  2026-12-15 ~23:28 Tehran). QA pass bar stays ≥4.0 s
  **client-observed** for both heavy gaps (76→145 and 145→52)
  — the 5.0 s figure is send-side spacing between first sends,
  not a client-observed guarantee — on 3 quiet captures of one
  pinned binary, plus non-black spawn screenshots. The
  RakNet ordinal-ACK hold is not yet wired into the gate, so
  under packet loss client-observed spacing is still not
  guaranteed. Detail: `docs/QA_JOIN.md`, `docs/BROKEN_PACKET.md`.
- **No new APK yet.** Nothing has been built/sent from current
  source. The `dist/` APK (2026-12-15 14:24 UTC) is a stale
  trap: wrong signer cert vs the pinned key, internal
  versionCode=1 vs manifest 27, older than newest source —
  `verify-dist.sh --require apk` FAILs on it; do not send it
  (`docs/APK_CANDIDATE.md`). Next candidate is versionCode 27,
  built only after a source freeze, from the same frozen
  snapshot that passes QA, with verified fresh native lib.
  EXBY's real-phone join then decides; until then no "fixed",
  "complete", or "vanilla" claim.

## No APK until heavy gaps pass

- Phone verdict so far: the candidate APK (built 2026-12-15
  14:24 UTC, still the file in `dist/`) showed a black screen
  moments before a broken packet on the real phone. The `dist/`
  APK (14:24 UTC) and Linux binary (14:30 UTC) predate current
  source — do not send or cite them as evidence for it.
- Measured gaps, client-observed: older binary
  AvailableCommands→CreativeContent compressed to 1.307 s
  (tick-thread stagger is enqueue-time; chunk backlog compresses
  it). Lane-G2 current-ish source reruns (quiet): 2.67–2.72 s /
  4.01–4.06 s — second gap passes, first still FAILs the ≥3–4 s
  target despite the gate's design spacing; under load one run
  collapsed to 0.717 s / 0.005 s, the phone black-screen shape.
  At that QA snapshot the on-disk source also failed to compile
  (`src/features.rs:250` type mismatch); whether that specific
  error is gone is unverified in this lane. Detail:
  `docs/QA_JOIN.md`, `docs/BROKEN_PACKET.md`.
- In current source only, unverified: session-layer HeavyGate in
  `src/server.rs` with `HEAVY_STAGGER` = 5 s after `PLAYER_SPAWN`
  actually sent and after the previous heavy packet actually
  sent; PlayerSkin is now heavy-gated too (no pre-spawn
  exemption). Dimension-change heavy resend is paced by the same
  gate (partial, overlay/HUD completeness unproven).
- Gate before any new APK: (1) the 3 targeted-test failures
  fixed and the targeted set rerun green, current source
  compiles clean; (2) graphical/protocol QA on that exact
  frozen source passes the ≥4.0 s client-observed heavy-gap
  gate (`tools/graphical-client/heavy_gap.py`: 76→145 and
  145→52, spawn screenshots non-black) in 3 quiet captures on
  one pinned binary; (3) fresh APK (versionCode 27) built from
  that exact frozen source with verified fresh native lib and
  pinned signer cert; (4) EXBY's real-phone join (no black
  screen/broken packet, HUD + joystick + hotbar) decides.
  Until then: no APK, no "fixed" claim. QA is currently
  blocked at step (2) — it has not run on the 5.0 s gate.

## Wired systems (grep evidence only — WIRED-UNVERIFIED)

Provenance, corrected (supersedes the stale 418,144 / 391,302 /
325,642 figures, which counted generated `target/` output):
`crates/` = 392,577 `*.rs` lines excl. `target/` — 365,735 in
vendored-copy-class Horizon crates + 26,842 in hand-written/mixed
shim crates (`horizon-client-lib`, `horizon-mod-vocab` as
`mod_api`, `horizon-mod-package`, `horizon-protocol`; documented
stubs, never counted as upstream copy). Wiring tiers
(`PROVENANCE.md` 19:58Z):

- **Tier 1a — direct root dependencies** (7 crates, 335,107
  lines): `horizon-world` 204,656 · `horizon-core` 45,364 ·
  `horizon-items` 26,359 · `horizon-client-lib` 20,246 (shim) ·
  `horizon-command` 17,454 · `horizon-gameplay` 16,054 ·
  `horizon-mod-vocab` 4,974 (shim, as `mod_api`).
- **Tier 1b — transitive path dependencies only** (10 crates,
  57,470 lines): client-core, assets, threads, mod-runtime,
  simd, mod-api-macros, guest-stack, mod-package (shim),
  protocol (shim), engine-slots — reached via Tier-1a crates'
  own path deps, not named by the server package.
- **Tier 2 — workspace-only, not in the server graph:** none
  left among the code crates (`crates/horizon-client/` is
  language assets only, 0 `.rs` lines, excluded; no
  renderer/client code is vendored or wired).
- **Tier 3 — adaptation shims** (a class, not a wiring tier;
  26,842 lines, all in-graph): client-lib + mod-vocab are
  Tier 1a, mod-package + protocol are Tier 1b. Hand-written/
  mixed with documented stubs — never counted as upstream copy.

All 17 code crates are in the server dependency graph. That is
a compile-graph fact, not a gameplay fact: being a dependency
is not being called on a live path, and dead-code elimination
decides what lands in a binary. No `src/*.rs` gameplay file is
a verbatim upstream copy — `src/` is velors core plus
adapted/rewritten logic that calls vendored crates at some
sites; adaptation is never presented as copy.

- Gameplay cfg ON by default: root `build.rs` emits
  `bedrock_horizon_gameplay` for every root-package build
  (opt-out `BH_NO_HORIZON_GAMEPLAY=1` for fallback comparison).
  Live gated callers are still narrow: the 200-tick villager
  social pass (reputation/meet/golem/composter) and ground loot /
  villager + piglin pickups via `tick_mobs_with_items` →
  `mob_loot_pickup` → `horizon_mob_loot_tick`
  (`DirectHorizonGameplay` does have that live loot caller).
  Still no live caller: villager birth, wandering-trader spawner,
  bonemeal spending, murdered/throw/trade-pending direct forms.
- Un-gated call sites: `horizon_items::` (bundle weight/room via
  `CustomBundleContents`, cooldown state; no Horizon item catalog
  loaded, cooldown durations are a local Bedrock table),
  `horizon_command::`, `mod_api::`, pure boat/minecart rules.
  Bundle contents are per-stack server-side but **wire-invisible**
  (not serialized — client sees an empty bundle).
- Generation: direct Horizon aquifer (`NoiseBasedAquifer`) and
  carver mask are live; density/surface/biome paths remain adapted
  `src/` logic calling Horizon helpers. Generation is vanilla-like,
  not byte-for-byte Mojang (biome ~95%, land-height gap).
- Newer partial wiring (grep only): trial-chambers builder +
  trial-spawner/vault tick + ominous state machine, conduit tick
  (effect-only), seven Bedrock gamerules registered, unified
  registry translator (with tolerant fallbacks — not literally
  single-path), `mob_*` libraries partially adopted (decision
  cores/pathfinding slivers; majority still dead, behaviour largely
  duplicated inline in `entities.rs`).
- Still dead/missing on grep: light BFS (no caller outside tests),
  creaking-heart live loop, slime chunks, Horizon mods (`mods()`
  empty), block-light model, plugin Android transport, vanilla
  LevelDB format.
- Checklist: `docs/gaps-bh/checklist.md` — 158 rows, **0 closed**
  (a row closes only on EXBY's phone test). Honest harmonization
  estimate stays ~40% of systems, 0% phone-proven for this build.
  Full audit: `PROVENANCE.md`; licence/attribution: `NOTICE.md`.

---

# velors v0.7.2 (candidate)

EXBY phone-bug wave. Candidate for real-client phone test — not
yet phone-verified, not released, no GitHub push until EXBY
confirms.

Crafting broken packet fixed (stack-id width, response shape,
container ids, recipe preview), skin loads pre-spawn, End portal
activates and dimension change is staggered (no black screen),
primed-TNT entity + lever pose, exact 1713-entry creative
catalog, pose/hurt/death/totem/crit animations + chest lids,
chunk streaming never blocks the tick (TPS), spectator guards,
villager biome/profession skins, skeleton/creeper AI, surface/
village structure fixes, plugin events + actions, Bedrock effect
ids/raid/ominous-bottle rules. Known missing: trial chambers,
creaking heart, byte-exact generation. See CHANGELOG v0.7.2 and
docs/gaps-072/VERSION_REPORT.md.

# velors v0.7.0 (candidate)

Overnight integration build. Candidate for real-client phone test —
not yet phone-verified, not released.

Containers open for real (BlockActorData on chunk/place/open),
block-tick + redstone engines live (fluids, fire, growth, wire
graph, pistons, observers, plates), structures materialise
villagers/POI/loot/spawners once and persist, mob death animation
+ health sync + villager trade UI, full player survival (fall,
shield arc/i-frames, death drops/XP, sleeping), mining enchants
(efficiency/silk/fortune/ore XP). Heavy join packets still
staggered after spawn. Known limits in CHANGELOG v0.7.0.

# velors v0.6.5

Black-screen join fix made permanent (heavy join packets staggered
after spawn, ~3s apart — creative menu/recipes/commands appear a
few seconds after joining), village/jigsaw structure fixes, mob AI
expanded to 81 mobs, and item mechanics wired: absorption hearts,
lingering clouds, item-on-entity (name tag/saddle/lead/armor/dye/
shear/milk/bucket-catch/tame), elytra glide + firework boost,
bundle basics, redstone basics (lever/button -> wire ->
dispenser/dropper/TNT with fuse). Known limits in CHANGELOG.
Candidate for real-client phone test.

# velors v0.6.4

Black-screen join fix, round 2: spawn-area chunks pre-generated in
the background at server start (wait for "[warmup] spawn area ready"
in the log before joining), CraftingData moved after PLAYER_SPAWN.
Abilities/adventure/metadata packets verified byte-identical to the
working 0.5.1. Candidate for real-client phone test.

# velors v0.6.3

Black-screen-on-join fix: chunk generation/delivery was ~10x slower
than 0.5.1, leaving the client on the black loading screen without
movement controls. Generation hot paths cached (density grid heights,
quart climate/biome), streaming budget raised to 12 chunks/tick.
Measured on desktop with the reported seed: first chunk 0.47s (was
3.76s), all 137 chunks in 5.44s. Fresh native library verified in
APK. Candidate for real-client phone test.

# velors v0.6.2

Black-screen-on-join fix: spawn is lifted above the highest solid block of the assembled chunk so the camera cannot start inside terrain. Fresh native library verified in APK. Candidate for real-client phone test; if still black, send the in-app log.

# velors v0.6.1

Items/interaction corrective build on top of v0.6.0: see
CHANGELOG v0.6.1. Candidate for real-client phone test.

# velors v0.6.0 (previous)

Fast, multithreaded Minecraft Bedrock 1.21.50 (protocol 766) server in Rust.
Android APK (arm64 launcher with live log), Windows exe and Linux binary below.
Site: https://velors.ir · License: LGPL-3.0-or-later (changed from MIT)

## Gameplay: items, containers, crafting, PvP
- Spawn eggs (84) and entity-place items (armor stand with snapped yaw,
  boats, minecarts, painting/frames, end crystal) work.
- Block containers: chest/double chest, barrel, ender chest, shulker,
  furnace/blast/smoker with real smelting + ContainerSetData progress
  bars, brewing, hopper, dispenser/dropper, campfire; contents drop on
  break/explosion/setblock; persisted per world.
- Crafting: 1,072 vanilla recipes sent in CraftingData (shaped,
  shapeless, furnace family, stonecutter, smithing); crafting table
  3x3 and inventory 2x2 result previews consume inputs.
- Stations: anvil, grindstone, loom, cartography previews; enchanting
  table options with bookshelf power, lapis and level costs.
- Enchants stored and applied (protection EPF, sharpness family,
  unbreaking, efficiency, knockback, fire aspect ignites players with
  burn ticks/extinguish), armor toughness formula, PvP validation +
  crit/sprint knockback, boat/minecart riding and physics.
- Creative menu in vanilla tab order.
- Player skin loads on join (no pause-menu reload needed).

## Generation + mob AI
- Vanilla noise/density terrain with six-dimensional biome search
  (including depth), feature fix pass (nothing floats / dry
  seagrass removed), jigsaw structures with vanilla spacing/salt,
  stronghold rings, and reworked nether/end generation.
- Seed: empty level-seed = random per new world (persisted), manual
  seed pinned. Measured against a local BDS 1.21.50 world on
  multiple seeds: biome match 95.0–96.8%, height MAE 1.30–3.36
  blocks, underground histogram overlap up to 82.4%. Tuning rounds
  continue after release, validated on held-out seeds.
- 30 mobs with AI: target memory/last-known chase, hazard-aware
  pathfinding, creeper defuse, witch line-of-sight, piglin/hoglin,
  separation, vanilla spawn equipment and rules.

## Honest limits
Candidate for real-client phone test. Item NBT display lost on full
inventory sync; anvil prior-work penalty, real map data, banner
persistence, boat variants, enchant RNG simplified; generation is
vanilla-like, not yet byte-identical Bedrock (BDS diff above).
