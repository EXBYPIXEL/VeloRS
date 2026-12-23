# Bedrock Horizon provenance audit

## Amendment 3 — crates recount + supervisor verdict (2026-12-16, docs only)

Verified 2026-12-16T04:08–04:09Z (~07:38–07:39 Asia/Tehran),
docs-only lane: no cargo run, no `src/` or `crates/` edits, this
file only. Concurrent-edit check: this file's mtime/size were
unchanged at every check in this lane (mtime
2026-12-16T02:56:54Z, 41,722 bytes, 715 lines before this
amendment), while `src/` was actively growing under other lanes
— no collision on this file at check time. The output/product
name is **velors**; `bedrock-horizon` is only this working
tree's directory name, not a release claim. Nothing was pushed
or released by this lane.

- **Crates, re-proven current:** two recounts in this lane
  (`*.rs` physical lines, any `target/` / `target-*/` path
  excluded) both give **`crates/` = 392,578 lines / 933
  files**, superseding every 392,577 figure below as a current
  count. The whole +1 difference is `horizon-world`
  204,656 → **204,657** (439 files); every other per-crate
  count below re-measured identical. Arithmetic:
  365,736 vendored-copy class + 26,842 shim/mixed = 392,578;
  335,108 lines in the 7 direct root dependencies + 57,470
  transitive-only = 392,578. Shim lines are hand-written/mixed
  and are never counted as upstream copy. Compile-graph
  presence is not a live-path, vanilla, build, or phone claim.
- **Supervisor verdict:** `docs/SUPERVISOR_C2_PROVENANCE_QUOTABLE_FINAL_VERIFY.md`
  (verified 2026-12-16T03:32Z) is **PASS** — the quotable-final
  block stands with its timestamps, and its crates half
  (392,578 / 933) was re-verified unchanged there at
  03:32:28Z and 03:32:53Z, as it was again in this lane. Its
  `src/` clause (376,050 / 85 at 03:03Z) was snapshot-only and
  is long superseded as a current count.
- **`src/`, timestamped snapshot only:** at 2026-12-16T04:08:46Z
  top-level **346,460 / 36**, recursive **413,581 / 85**,
  `src/live48/` **67,121 / 49** (`pub mod live48;` at
  `src/lib.rs:227`; mounted ≠ live). By 04:09:00Z it already
  read 346,640 top-level / 413,761 recursive (+180 lines in
  14 seconds, concurrent lanes), with `src/horizon_adapter.rs`
  4,603 and `src/server.rs` 35,332 at that second read.
  Anchors re-grepped: `HEAVY_STAGGER` `src/server.rs:2257`
  (5,000 ms, still 5 s), `struct HeavyGate` `:2260`. Never
  quote any `src/` number here as current; recount and
  re-grep anchors first. No `src/*.rs` file is a verbatim
  upstream copy; adaptation is not copy, and a call site is
  not proof of live tick/join behaviour.
- **Checklist:** still **158 rows, 0 closed**
  (`docs/gaps-bh/checklist.md`: `grep -c '^- \[ \]'` = 158,
  `grep -c '^- \[x\]'` = 0 in this lane). A row closes only on
  EXBY's phone test; the phone-proven fraction is 0/158
  whatever any line count says. No live/vanilla/phone/build
  claim follows from any number in this amendment.

## Amendment 2 — `src/` numbers snapshot-qualified (2026-12-16, docs only)

Per `docs/SUPERVISOR_C2_PROVENANCE_MD_AMEND2.md` (source:
`docs/SUPERVISOR_C2_PROVENANCE_MD_VERIFY2.md`, recount
2026-12-16T02:52:19Z; no cargo, no `src/`/`crates/` edits):
**every `src/` number in this file — including the first
amendment's "corrected (02:27Z)" figures below — is valid only
as its timestamped snapshot and is superseded as a current
count.** At 02:52:19Z the tree read `src/` top-level
**307,679 / 36**, recursive **370,798 / 85**, `src/live48/`
**63,119 / 49** (unchanged; `pub mod live48;` still
`src/lib.rs:220`, mounted ≠ live), `src/horizon_adapter.rs`
**4,204**, `src/server.rs` **33,733**; anchors moved again
(`HEAVY_STAGGER` `src/server.rs:2297`, `struct HeavyGate`
`:2300`, still 5 s). It grew +440 lines during that recount
alone — quote `src/` only from a fresh recount with its
timestamp, re-grep anchors, and make no live/vanilla/phone
claim from any number here. Checklist still 158 rows, 0 closed.

## Amendment — `src/` numbers superseded (2026-12-16, docs only)

Per `docs/SUPERVISOR_C2_PROVENANCE_MD_VERIFY.md` (verified
2026-12-16T02:27–02:28Z, ~05:57–05:58 Asia/Tehran; no cargo, no
`src/`/`crates/` edits in that lane or this amendment): this file's
classification, wiring tiers, shim set, `target/` exclusion, and
no-live/no-phone warnings stand, but **every `src/` figure below is
superseded as a current count** — the 188,444 lines / 36 files
(2026-12-15T19:58:42Z), the Wave-2 211,845 / 36 (21:43Z), the
per-file `src/` table, the prefix-ref totals, and all `file:line`
anchors. Do not quote them as current; they remain only as the
timestamped snapshots they were. Corrected `src/` numbers at
2026-12-16T02:27Z (`*.rs` physical lines, `target*/` excluded):

| measure | superseded below | corrected (02:27Z) |
|---|---:|---:|
| `src/` top-level | 188,444 / 36; Wave-2 211,845 / 36 | **296,303 / 36** |
| `src/` recursive | (no subdirs; 36 total) | **359,422 / 85** |
| `src/live48/` | — not mentioned | **63,119 / 49** (mounted `pub mod live48;` at `src/lib.rs:220`; mounted ≠ live) |
| `src/horizon_adapter.rs` | 1,987 | **3,963** |
| `src/server.rs` | 26,365 (Wave-2: 26,821) | **33,379** |

- Prefix-ref totals (non-comment) at 02:27Z — top-level: world 489 ·
  core 389 · items 162 · gameplay 127 · mod_api 59 · command 47 ·
  client-lib 18 · adapter 44; recursive: world 975 · core 535 ·
  items 162 · gameplay 127 · mod_api 59 · command 47 ·
  client-lib 18 · adapter 45. Presence (incl. cfg-gated/test/helper
  code) ≠ live path. All 10 transitive crate prefixes still 0/0.
- Stale anchors corrected: `HeavyGate` `src/server.rs:1955` →
  **`:2284`**, `HEAVY_STAGGER` `:1952` → **`:2281`** (still 5 s).
  Re-grep before quoting any other anchor below.
- `src/` grew +16,267 recursive lines in the ~30 min before 02:27Z
  (all top-level; live48 unchanged) and concurrent lanes were still
  editing — every `src/` number needs its timestamp; recount before
  quoting. No `src/*.rs` file is a verbatim Horizon copy; no
  live/vanilla/phone claim follows from any number here. Checklist
  still 158 rows, 0 closed; a row closes only on EXBY's phone test.

Snapshot: 2026-12-15T19:58:42Z (supervisor provenance lane, no cargo, no `src/` edits;
recount + live-caller re-grep). Drift since the 2026-12-15T19:34Z
snapshot: `crates/` **unchanged** (392,577 `*.rs` lines / 933 files
excl. `target/`, every per-crate count identical) and every
non-comment `src/` crate-prefix ref total **unchanged** (core 241 ·
world 247 · gameplay 118 · items 62 · command 32 · client-lib 3 ·
mod_api 28 · adapter 21); `src/` grew 187,452 → 188,444 lines
(+992) across 12 files (commands.rs +417, jigsaw.rs +302,
structures.rs +115, server.rs +75, features.rs +36, worldgen.rs +17,
block_tick.rs +9, entities.rs +8, items.rs +7, biome_params.rs +2,
mob_passive.rs +2, packets.rs +2),
concurrent lanes still editing — `src/` was still growing during
this recount, so every `src/` line count and `file:line` below is a
snapshot at 2026-12-15T19:58:42Z, not a promise; recount/re-grep before quoting.
Counting method: `*.rs` files only, physical lines, **excluding
`target/` (and `target-*/`) build-output directories**:
`find crates -type d \( -name target -o -name 'target-*' \) -prune
-o -type f -name '*.rs' -print0 | xargs -0 wc -l` = **392,577**
(933 files). Including `target/` gives 418,144; the
25,567-line difference is generated build output under
`crates/horizon-world/target/` (serde/thiserror/unicode_names2
`out/*.rs`), not vendored source — the 418,144 / 391,302 /
"horizon-world 230,223" figures in the 2026-12-15T17:47Z snapshot
counted it and are superseded, as are the earlier "~325,642 lines
direct copy" / "horizon-world 258,054 lines" figures. Do not quote
any of them.

## The honest summary

Three different things live in this tree. Do not conflate them:

1. **Vendored upstream crates** under `crates/` — copied from
   [Horizon](https://github.com/horizon-rust/horizon)
   (LGPL-3.0-or-later, see NOTICE.md; each crate now also carries
   its own `LICENSE`, copied verbatim from the repo-root LICENSE).
   Five vendored crates are direct dependencies of the Bedrock
   server package (core, world, gameplay, items, command), plus
   two shims from point 2; the rest reach the server dependency
   graph transitively (tiers below).
2. **Adaptation shims** under `crates/` — hand-written/mixed crates
   that keep upstream names (`horizon-client-lib`, `horizon-mod-vocab`
   as `mod_api`, `horizon-mod-package`, `horizon-protocol`) so the
   vendored gameplay/items crates can compile. They contain
   documented stubs; they are **not** upstream copies and must never
   be counted as such.
3. **The Bedrock server** under `src/` (188,444 lines / 36 files at snapshot) —
   velors core plus adapted/rewritten logic. **No `src/*.rs` gameplay
   file is a verbatim upstream copy.** Some files now *call* vendored
   crates directly (table below); a call site is not a copy, and its
   presence in a file is not proof it runs on the live tick/join path
   or behaves like vanilla on a phone.

Compile success is not vanilla behaviour and not phone verification.
Nothing here has replaced velors 0.7.2, and this tree is not
pushed/released as a finished version.

## Wave 2 (2026-12-15T21:43Z, docs only — no cargo, no `src/` edits)

Summarised from the wave-2 live audits, not re-grepped here:
`docs/GEN_HORIZON_LIVE_AUDIT.md` (§0, 2026-12-15T21:39Z),
`docs/MOB_HORIZON_LIVE_AUDIT.md` (2026-12-16 00:40 Tehran),
`docs/STRUCTURES_LIVE_AUDIT.md` (2026-12-15T21:39Z),
`docs/GAMEPLAY_LIVE_AUDIT.md` (2026-12-15T21:37–21:40Z), and
`docs/gaps-bh/checklist.md`. Every audit's verdict is the same:
**no ✅** — nothing is complete, vanilla, or phone-proven, and
adaptation is never presented as copy below. A row closes only on
EXBY's phone test; the checklist is **158 rows, 0 closed**
(`grep -c '^- \[ \]'` = 158, `grep -c '^- \[x\]'` = 0 at this
snapshot), so the phone-proven fraction is 0/158 whatever grep says.
`wc -l src/*.rs` at 2026-12-15T21:43:38Z: **211,845 lines / 36
files** (server.rs 26,821 · entities.rs 19,800 · commands.rs
12,817 · structures.rs 10,546 · packets.rs 9,611 · plugins.rs
8,920 · block_tick.rs 8,742 · worldgen.rs 8,232 · persistence.rs
7,713 · containers.rs 6,576 · mob_passive.rs 6,319 · redstone.rs
6,113 · inventory.rs 6,013 · items.rs 5,559 · mob_hostile.rs
5,404 · player.rs 5,090 · dimensions.rs 4,833 · gameplay.rs 4,435
· animations.rs 4,165 · crafting.rs 4,170 · registry.rs 4,017 ·
jigsaw.rs 3,929 · mob_ai.rs 3,664 · villager.rs 3,350 ·
features.rs 3,388 · raknet.rs 3,430 · horizon_adapter.rs 3,001 ·
density.rs 2,847 · config.rs 2,593 · perf.rs 2,470 ·
biome_params.rs 1,910 · lib.rs 1,674 · main.rs 1,425 · codec.rs
1,124 · vanilla_noise.rs 748 · terrain_splines.rs 396). The tree
was growing under concurrent lanes during this recount
(211,549 → 211,845 within minutes; the 188,444-line `src/` table
below is the older 19:58Z snapshot and is superseded as a count,
not as a classification) — recount before quoting. **No
`src/*.rs` file is a verbatim Horizon copy**; "direct Horizon copy
live" below means vendored `crates/` code actually called from a
production path with its result consumed, which is a different
claim from the calling `src/` file being a copy.

### Generation (`GEN_HORIZON_LIVE_AUDIT.md` §0)

- **Direct Horizon copy live:** aquifer (`NoiseBasedAquifer` +
  DensityRegistry/AquiferConfig compile, consumed in chunk fill and
  the carver fluid guard; fluid updates now drained by server),
  carver mask (`generate_carving_mask`, cave/cave-extra/canyon trio
  via `features::horizon_carving_mask`), climate search core in
  biome_params, cave density roots (spaghetti/cheese/noodle/pillar
  samplers) and noise stacks in density.rs, and wave-2 additions:
  `MaterialConditions` (deepslate gradient, steep) +
  `MaterialSurface` (surface depth, badlands clay band) +
  `BiomeTemperatureSettings::height_adjusted` in worldgen.rs, and
  nether/end `final_density` + nether climate compiled through
  Horizon `DensityRegistry::from_json`/`DensityCompiler` in
  dimensions.rs (homemade FBM/hash no longer decides solidity).
  Denominator, quoted the audit's way: **12 of 87**
  `horizon_world::worldgen::*` modules have a live, output-affecting
  production caller (anchor, aquifer, biome_temperature, carver,
  climate, density, height_provider, material_condition,
  material_surface, structure, structure_terrain, value_provider);
  19 are referenced at all, 68 unreferenced. Never convert this to
  "% Horizon".
- **Adapted/rewrite (not copy):** the bulk — terrain fill, surface
  profile rule tree (only 2 conditions + depth/band/temperature
  queries are Horizon; "surface rules Horizon" is rejected),
  `final_density` composition (beardifier still passed `0.0`, no
  full overworld router), ores/trees/decoration placement,
  snow/freeze policy, lakes, chunk encode, biome parameter tables
  and cave-biome logic, and the nether/end density *trees*
  themselves (local JSON with named Bedrock adaptations) plus
  dimension surface/decoration/structure building.
- **Dead/unwired:** wave-2's new ore/blob/placement wrappers in
  features.rs (`ore_blob_cells`, `scattered_ore_cells`,
  `horizon_block_blob_cells`, `horizon_replace_blob_cells`,
  `horizon_placement_positions{,_in}`, placement modifiers) have
  **zero production callers** — a bigger dead wrapper, not wiring,
  until worldgen consumes them and the local paths are deleted.
  Also uncalled: `material_stage::build_surface`,
  `terrain::fill_noise`, `snow_freeze`, router/settings,
  `end_gateway`/`end_podium`/`end_spike`, `EndBiomeSource`, and
  `decoration_order::vanilla_order` is scheduling-only/
  output-neutral. Biome-based carver selection is not applied.
- **Dated supersede 2026-12-16 (C9; `docs/CHECKLIST_CORRECTIONS.md` §3
  + `docs/CHECKLIST_CORRECTIONS_SUPERVISOR_REVIEW.md` §3):** the
  dead/unwired bullet above was true at its snapshot; do not rewrite
  it silently. Split it: ore/scattered shapes
  (`ore_blob_cells`/`scattered_ore_cells`) move to
  adapted/wired-unverified — later re-grep found production-shaped
  callers from `worldgen.rs` ore/blob placement (emerald via
  scattered), grep-verified only, no cargo/BDS/phone in that pass —
  with the synthetic-registry caveat (synthetic `always_true` target /
  stone state / discard 0.0 over a virtual all-stone world; Horizon
  computes cell shapes only, attempts/y-ranges/targets/filtering/RNG
  stream local). `horizon_block_blob_cells`/
  `horizon_replace_blob_cells`/`horizon_placement_positions{,_in}` and
  the placement modifiers stay dead/unwired. The live-module
  denominator quoted above must be recounted before re-quoting it (or
  converting it to a %): recount **OWED**, not done by this note. No
  row closed or upgraded by this supersede.

### Mob AI (`MOB_HORIZON_LIVE_AUDIT.md`)

- **Direct Horizon copy live:** vendored `horizon-gameplay`
  villagers/piglins/mob-looting over the hand-written bridge level
  (villager social pass, ground-loot/villager + piglin pickups,
  cfg `bedrock_horizon_gameplay` ON by default via build.rs), plus
  cat_spawner / village_siege / wandering_trader slivers (see
  Gameplay). That is the whole direct-copy live mob surface.
- **Adapted/rewrite (not copy):** what actually runs on the default
  tick — `entities.rs`'s own if-chain + simplified 12-variant goal
  enum and string-keyed brain map, `mob_ai.rs` pathfinding only
  (`find_path`/`smooth_path`/`classify_column`), and a minority of
  adapted decision cores: mob_hostile default-live 32/302 pub items
  (10.6%; skeleton/spider/witch/guardian/shulker/wither/warden/
  dragon/creaking/breeze `*_tick_decision`, elder curse, piglin
  hand-admire), mob_passive 27/287 (9.4%; allay/cat/fox/panda
  slivers), mob_ai 8/85 (9.4%, navigation only). These fractions
  are library adoption, **not** percent vanilla. Named ≠ reached ≠
  inputs real ≠ outputs consumed ≠ vanilla ≠ phone-tested.
- **Dead/unwired:** the full Horizon-shaped goal/brain/navigation
  core in mob_ai.rs (`GoalSelector`/`Brain`/`Navigation`/
  `MobAiCore`, all `sense_*`), most species cores in
  mob_hostile.rs/mob_passive.rs (266 + 260 externally unnamed pub
  items; e.g. creeper/blaze/ghast/pillager/evoker/ravager/phantom/
  cube/zombie-family tick decisions), and vendored gameplay mob
  modules `allays`/`foxes`/`mob_index`/`pandas`/`leads` — zero
  production callers. Fallback-only loot/piglin cores run only
  under `BH_NO_HORIZON_GAMEPLAY=1`, not in the default build.

### Structures (`STRUCTURES_LIVE_AUDIT.md`)

- **Direct Horizon copy live:** random-spread candidate chunk
  (`potential_chunk`) + `LegacyRandom` substrate, template
  transform/rotation, stronghold `ring_searches`, jigsaw
  `Direction`/`Projection`/`BoundingBox`/`Jigsaw`/`Junction`
  records, POI classification (`vanilla_poi`), `is_village`/
  `find_first_poi`, gossip storage, profession table. Village/
  jigsaw/loot/POI is live-wired end to end in the overworld
  (chunk gen → overlay → records → materialisation → villagers/
  claimed POIs/loot containers) — as local code with these Horizon
  call sites, **not** a Horizon transplant.
- **Adapted/rewrite (not copy):** every structure builder, village
  pools/weights/connectors (hand-approximations, not datapack
  JSON; templates carry no jigsaw blocks, so connectors are
  synthesized) and terrain adaptation, the jigsaw assembly loop
  (`assemble_core` reimplements Horizon semantics; Horizon
  `jigsaw::assemble` is never called), template decode +
  Java→Bedrock conversion via the registry translator, loot tables
  and rolls (17 village tables collapse to one generic `village`
  table; flat weighted lists, no vanilla pools/conditions), POI
  registry/tickets, raid/trade Bedrock tables. Java salts are used
  for placement, so origins will not match Bedrock vanilla
  seed-for-seed.
- **Dead/unwired / defects:** **11 named loot tables roll to
  nothing** (buried_treasure, igloo_chest, pillager_outpost,
  ruined_portal, trail_ruins_common/rare, trial_chambers/reward,
  trial_chamber/ranged, underwater_ruin_big/small,
  woodland_mansion) — those chests open empty forever; archaeology
  loot is recorded but never paid out. POI is three parallel
  systems that never talk: the live server registry is
  write-and-claim only (never read by villager AI, never released),
  and `villager::PoiManager` is never instantiated in production.
  `dimension_structure_records` has no production caller, so
  nether/end loot/spawns use the coarser block-entity scan fallback
  (e.g. bastion treasure rolls `bastion_other`); waterlogged and
  skull records are produced and dropped.

### Gameplay (`GAMEPLAY_LIVE_AUDIT.md`)

- **Direct Horizon copy live:** a minority sliver.
  `horizon-gameplay` (16,054 lines): 14/39 modules referenced from
  production `src/` (boats, cat_spawner, item_areas, minecarts,
  mob_level, mob_looting, piglin_level, piglins, seats, tnt size,
  village_siege, villager_level, villagers, wandering_trader).
  `horizon-items` (26,359 lines): 14/23 modules referenced (bundle
  weight math, cooldown state, durability, enchant tables,
  equipment, firework, flowers, mining, properties, …) — but no
  Horizon item catalog is loaded (`Items::empty()` at call sites),
  so referenced-module lines overstate liveness; treat as an upper
  bound. Cooldowns are the model sliver: local Bedrock duration
  table + Horizon state.
- **Adapted/rewrite (not copy):** almost everything that runs —
  block_tick, items, inventory, containers, crafting, redstone,
  player, entities, server. Checklist §3–§10 (90 gameplay rows)
  are overwhelmingly PARTIAL local logic; across all 158 rows ~140
  contain PARTIAL and 36 contain MISSING/WRONG/SHIM-STUB (the
  checklist's own words — do not convert to "% vanilla"). Known
  Java-leakage rows must keep Bedrock values (raid, golem, portal
  search, regen, cauldron, effect ids); wiring more Horizon tables
  without the BH07 diff would be a regression, and some dead
  modules (Java commands, `dim`, redstone timing) should stay dead.
- **Dead/unwired:** 25/39 `horizon-gameplay` modules (10,875
  whole-file lines, ~68% of the crate) and 9/23 `horizon-items`
  modules (4,124 lines) have zero production references — cauldron,
  block-entity ticks, trial-spawner `custom_spawner`, fireworks,
  trident, leads, paintings, item NBT, block definitions, mace
  kinetic rules are all local or absent, so "copied Horizon
  gameplay runs" is false for those systems. Grep-provable holes:
  light BFS `compute_light` has test-only callers (BH52), bundle
  contents are not serialized on the wire (BH77, client sees an
  empty bundle), creaking-heart cores have no server caller (BH21),
  slime chunks missing (BH23), Horizon `mods()` still `&[]`
  (BH182). Heavy-packet/dimension stagger (BH00/BH01) remains
  VERIFY-FIX-CLAIMED/PARTIAL, not phone-verified — if join
  black-screens, no gameplay row can even be tested.

Wave-2 bottom line, in the audits' own terms: real direct-Horizon
algorithms now run in generation (aquifer/carver/climate/material
queries/dimension density), mob (villager/piglin/looting), structure
placement records, and gameplay slivers (boats/minecarts/cooldowns/
mining/enchant tables); the bulk of terrain, mob behaviour,
structure building, and gameplay is adapted/rewrite `src/` logic;
large copied surfaces remain dead/unwired (68/87 worldgen modules,
25/39 gameplay modules, 9/23 items modules, most mob-library
cores); checklist 158 rows, 0 closed, 0 phone-proven. Not vanilla,
not complete, not "copied-and-running" — a candidate for EXBY's
phone test, nothing more.

## Wiring tiers (who actually reaches the server binary)

Root `Cargo.toml` `[dependencies]` now names seven `crates/` path
dependencies: `horizon-core`, `horizon-world`, `horizon-gameplay`,
`horizon-items`, `horizon-command`, `horizon-client-lib`
(`default-features = false`), and `mod_api`
(package `horizon-mod-vocab`). That is the change since the
2026-12-15T17:21Z snapshot, when only core/world were root deps and
gameplay/items/command were workspace-only.

- **Tier 1a — direct root dependencies** (7 crates, 335,107 `*.rs`
  lines excl. `target/`): `horizon-world` 204,656 · `horizon-core` 45,364 ·
  `horizon-items` 26,359 · `horizon-client-lib` 20,246 (shim) ·
  `horizon-command` 17,454 · `horizon-gameplay` 16,054 ·
  `horizon-mod-vocab` 4,974 (shim, as `mod_api`).
- **Tier 1b — transitive path dependencies only** (10 crates,
  57,470 lines): `horizon-client-core` 15,570 · `horizon-assets`
  14,547 · `horizon-threads` 12,487 · `horizon-mod-runtime` 6,841 ·
  `horizon-simd` 3,887 · `horizon-mod-api-macros` 1,203 ·
  `horizon-guest-stack` 1,085 · `horizon-mod-package` 868 (shim) ·
  `horizon-protocol` 754 (shim) · `horizon-engine-slots` 228.
  Reached via the Tier-1a crates' own `Cargo.toml` path deps
  (e.g. gameplay/client-lib pull in client-core, mod-runtime,
  engine-slots, mod-package, protocol, threads; world pulls in
  assets, threads, mod-api-macros; core pulls in simd).
- **Tier 2 — workspace-only, not in the server dependency graph**:
  none left among the code crates. `crates/horizon-client/` holds
  only language assets (0 `.rs` lines), is excluded from the
  workspace, and no renderer/client code is vendored or wired.
- **Tier 3 — adaptation shims** (a class, not a wiring tier; all
  four are now in the server graph): `horizon-client-lib` and
  `horizon-mod-vocab` are Tier 1a, `horizon-mod-package` and
  `horizon-protocol` are Tier 1b. They exist so the vendored
  crates compile against the names they import; stub limits are
  documented in each crate's `src/lib.rs` header and summarised
  below. 26,842 shim lines total — never counted as upstream copy.
- `third_party/libmimalloc-sys` is a copied patch crate (own
  `LICENSE.txt` in place), wired via `[patch.crates-io]`.

In-graph total: all 17 code crates under `crates/`, 392,577 `*.rs`
lines excl. `target/` (365,735 vendored-copy class + 26,842
shim/mixed) are in the server package's dependency graph. **That is a compile-graph fact,
not a gameplay fact.** Being a dependency is not the same as being
called on a live path, and feature flags / dead-code elimination
decide what code actually lands in a binary (this lane ran no
cargo, so no build claim is made here). The live call surface from
`src/` is the per-file table below, plus `pub use` re-exports in
`src/lib.rs` (command, core, gameplay, items, world, mod_api).
Two honesty qualifiers on that surface:

- **Cfg default ON, live callers still narrow — but wider than the
  2026-12-15T18:25Z snapshot (unchanged since 19:34Z).** `horizon_gameplay::` refs in `src/` now
  total 118 (entities 58 · villager 24 ·
  horizon_adapter 24 · gameplay 7 · player 5),
  mostly behind `#[cfg(bedrock_horizon_gameplay)]` in
  entities/villager, and root `build.rs` emits
  `cargo:rustc-cfg=bedrock_horizon_gameplay` (plus its
  `rustc-check-cfg` declaration) for **every** build of the root
  package by default — lib, bin, tests, Android cdylib — so the
  gated code compiles in with no `RUSTFLAGS`. Opt-out for
  bisect/fallback comparison only: `BH_NO_HORIZON_GAMEPLAY=1`
  (then the Bedrock fallback adapters run). This lane ran no
  cargo, so "compiles in" is a source fact, not a build result,
  and nothing here is phone-verified. Compiled-in is not live:
  the gated systems with a real caller in current source are
  (a) the 200-tick villager social pass in `tick_mobs_impl`
  (`horizon_villager_social_tick` → villager.rs'
  `DirectVillagerGameplay`: reputation/meet/golem/composter on
  live villagers), and (b) ground loot / villager + piglin
  pickups — `src/server.rs:22673` calls
  `tick_mobs_with_items` / `tick_mobs_single_with_items` with
  `&mut dim.items` for near mobs, `tick_mobs_impl` calls
  `mob_loot_pickup`, and under the cfg that returns
  `horizon_mob_loot_tick`, which instantiates entities.rs'
  `DirectHorizonGameplay` over the bridge level
  (`src/entities.rs:16056`) — so, correcting the
  previous snapshot, `DirectHorizonGameplay` **does** now have a
  live caller (the loot pass; piglin admire-finish also runs
  through the bridge in `mob_ai_inner`). Still **no live
  caller**: villager birth (`adapter.birth` itself does not run;
  only the free-bed scan is wired into Bedrock breeding),
  wandering-trader spawner, bonemeal spending and the
  murdered/throw/trade-pending direct forms (blockers listed in
  the entities.rs section header). The un-gated gameplay refs
  are pure boat/minecart rule wrappers: `src/gameplay.rs`
  (7 refs), `src/player.rs` (5 refs, `*_horizon` methods)
  and the newer `src/horizon_adapter.rs` boat/minecart/armor-stand
  wrappers (24 refs, `boat_wood`/`cart_*`/`armor_stand_dimensions`
  at `src/horizon_adapter.rs:1208` ff.) — no external
  caller of the adapter wrappers was grepped outside their own
  file, and wrapper presence is not claimed as a live vehicle
  path; Bedrock formulas in entities.rs stay live there.
- `horizon_client_lib::` has 3 non-comment refs in `src/`;
  its real consumers are the vendored gameplay crate and the
  cfg-gated level bridge. `horizon_items::` (62 refs),
  `horizon_command::` (32) and `mod_api::` (28) have un-gated
  call sites in items/inventory/crafting/containers, commands,
  and plugins/adapter respectively
  — presence in a file is still not proof of live tick/join-path
  execution or vanilla behaviour on a phone.

## Crate table (snapshot)

| crate | .rs files | lines | class | wired into server? |
|---|---:|---:|---|---|
| crates/horizon-world | 439 | 204,656 | vendored copy | yes — root dep (Tier 1a) |
| crates/horizon-core | 109 | 45,364 | vendored copy | yes — root dep (Tier 1a) |
| crates/horizon-items | 57 | 26,359 | vendored copy | yes — root dep (Tier 1a) |
| crates/horizon-client-lib | 62 | 20,246 | shim (mixed, see below) | yes — root dep (Tier 1a) |
| crates/horizon-command | 23 | 17,454 | vendored copy | yes — root dep (Tier 1a) |
| crates/horizon-gameplay | 89 | 16,054 | vendored copy | yes — root dep (Tier 1a); src/ calls cfg-gated, cfg ON by default via build.rs, live callers narrow — see tiers |
| crates/horizon-client-core | 28 | 15,570 | vendored copy | transitive (Tier 1b) |
| crates/horizon-assets | 30 | 14,547 | vendored copy | transitive (Tier 1b) |
| crates/horizon-threads | 35 | 12,487 | vendored copy | transitive (Tier 1b) |
| crates/horizon-mod-runtime | 18 | 6,841 | vendored copy | transitive (Tier 1b) |
| crates/horizon-mod-vocab | 17 | 4,974 | shim (`mod_api`) | yes — root dep (Tier 1a) |
| crates/horizon-simd | 7 | 3,887 | vendored copy | transitive (Tier 1b) |
| crates/horizon-mod-api-macros | 3 | 1,203 | vendored copy | transitive (Tier 1b) |
| crates/horizon-guest-stack | 2 | 1,085 | vendored copy | transitive (Tier 1b) |
| crates/horizon-mod-package | 7 | 868 | shim | transitive (Tier 1b) |
| crates/horizon-protocol | 5 | 754 | shim | transitive (Tier 1b) |
| crates/horizon-engine-slots | 2 | 228 | vendored copy | transitive (Tier 1b) |
| crates/horizon-client | 0 | 0 | lang assets only | no — excluded |

Totals at snapshot: 392,577 `*.rs` lines under `crates/` excl.
`target/` generated output, of which 26,842 are shim/mixed
(client-lib + mod-vocab + mod-package + protocol) and 365,735 are
in crates classified as vendored copies.
"Vendored copy" is the classification recorded when each crate was
brought in (cp verbatim, `Cargo.toml` workspace refs fixed); lane 15
did **not** re-diff every file against upstream, so treat per-file
verbatim status as claimed-by-importer, not re-verified here. The
shim crates are the known exception and are labelled in their own
headers.

## `src/` table (snapshot — superseded counts, see Amendment at top)

Class is unchanged from the previous audit (velors core/rewrite vs
adapted/rewritten logic), except the `mob_*` dead-library and
`registry` translator-owner annotations. "Direct refs" counts
non-comment occurrences of each vendored/shim crate prefix in the
file (core/world/gameplay/items/command/client-lib/mod_api, plus
the hand-written `horizon_adapter::`; includes tests, helper-only
and cfg-gated code — presence ≠ live path, see the cfg qualifier
in the tiers section and "Live vs dead surface" below). Totals at
snapshot: core 241 · world 247 · gameplay 118 ·
items 62 · command 32 · client-lib 3 · mod_api 28 ·
adapter 21. `src/` total 188,444 lines / 36 files
(previous snapshots: 187,452 at 2026-12-15T19:34Z, 166,963 at
2026-12-15T18:25Z; the +992 since 19:34Z is concurrent lanes in
12 files — commands.rs +417, jigsaw.rs +302, structures.rs +115, server.rs +75, features.rs +36, worldgen.rs +17, block_tick.rs +9, entities.rs +8, items.rs +7, biome_params.rs +2, mob_passive.rs +2, packets.rs +2 — with zero change to any
crate-prefix ref total). `src/gameplay.rs` and
`src/items.rs` are mounted once as `inventory::gameplay` /
`inventory::items` (see `src/lib.rs` module map), not as top-level
modules.

| file | lines | class | direct refs |
|---|---:|---|---|
| src/animations.rs | 3,538 | velors core/rewrite | core 12 |
| src/biome_params.rs | 1,647 | adapted/rewrite | core 2 · world 5 |
| src/block_tick.rs | 7,942 | adapted/rewrite | core 9 · world 41 |
| src/codec.rs | 865 | velors core/rewrite | — |
| src/commands.rs | 10,380 | velors core/rewrite | core 13 · command 32 |
| src/config.rs | 2,283 | velors core/rewrite | — |
| src/containers.rs | 6,026 | velors core/rewrite | items 6 |
| src/crafting.rs | 3,614 | velors core/rewrite | items 4 |
| src/density.rs | 2,049 | adapted/rewrite | core 46 · world 27 |
| src/dimensions.rs | 4,458 | adapted/rewrite | core 13 · world 19 |
| src/entities.rs | 19,138 | adapted/rewrite | core 23 · world 6 · gameplay 58 · client-lib 1 · adapter 6 |
| src/features.rs | 3,079 | adapted/rewrite | core 46 · world 53 |
| src/gameplay.rs | 3,845 | velors core/rewrite | core 10 · world 20 · gameplay 7 · items 5 · client-lib 1 |
| src/horizon_adapter.rs | 1,987 | hand-written adapter | core 16 · world 28 · gameplay 24 · items 7 |
| src/inventory.rs | 5,345 | velors core/rewrite | adapter 1 |
| src/items.rs | 4,857 | adapted/rewrite | core 3 · world 8 · items 37 · adapter 1 |
| src/jigsaw.rs | 3,008 | adapted/rewrite | core 11 · world 9 |
| src/lib.rs | 1,601 | velors core/rewrite (re-exports command+core+gameplay+items+world+mod_api, declares adapter; `pub use` lines carry no `::` prefix so ref count is —) | — |
| src/main.rs | 1,254 | velors core/rewrite | — |
| src/mob_ai.rs | 3,431 | adapted/rewrite (mostly dead library, adopted slivers growing — see below) | core 9 |
| src/mob_hostile.rs | 4,883 | adapted/rewrite (mostly dead library, adopted slivers growing — see below) | world 4 |
| src/mob_passive.rs | 4,880 | adapted/rewrite (mostly dead library, adopted slivers growing — see below) | core 2 |
| src/packets.rs | 8,807 | velors core/rewrite | — |
| src/perf.rs | 1,615 | velors core/rewrite | — |
| src/persistence.rs | 5,457 | velors core/rewrite | — |
| src/player.rs | 4,397 | velors core/rewrite | core 5 · world 12 · gameplay 5 · items 3 · client-lib 1 · adapter 10 |
| src/plugins.rs | 8,309 | velors core/rewrite | core 4 · mod_api 28 |
| src/raknet.rs | 3,126 | velors core/rewrite | — |
| src/redstone.rs | 5,201 | adapted/rewrite | core 2 · world 5 |
| src/registry.rs | 3,553 | velors core/rewrite (translator owner, see below) | — |
| src/server.rs | 26,365 | velors core/rewrite | adapter 1 |
| src/structures.rs | 10,042 | adapted/rewrite | core 6 · world 5 |
| src/terrain_splines.rs | 393 | adapted/rewrite | core 1 |
| src/vanilla_noise.rs | 597 | adapted/rewrite | core 7 |
| src/villager.rs | 2,794 | adapted/rewrite | core 1 · world 4 · gameplay 24 · adapter 2 |
| src/worldgen.rs | 7,678 | adapted/rewrite | world 1 |

Notable honesty points in that table:

- `src/server.rs` (sessions/tick/join, 26,365 lines at snapshot)
  has one `horizon_adapter::` ref and zero direct vendored-crate
  refs; `src/packets.rs` (protocol 766) has zero. The Bedrock wire
  path is velors core; the heavy-packet join gate lives in
  server.rs (`HeavyGate` `src/server.rs:1955`, `HEAVY_STAGGER`
  5 s `src/server.rs:1952`) and remains not phone-verified.
- `src/worldgen.rs` has only 1 direct `horizon_world::` ref, yet
  generation calls Horizon directly in two places through
  neighbouring modules: the carver mask via `features.rs` and the
  aquifer via `density.rs` (below). The rest of generation
  (density/surface/biome/chunk fill) is still the
  adapted/rewritten implementation — direct calls in two systems
  is not vendored worldgen taking over.
- `src/horizon_adapter.rs` (1,987 lines) is hand-written glue. It
  no longer keeps name/aux/state tables: all Bedrock↔Horizon
  translation delegates to the single registry translator
  (below); its newest surface is the boat/minecart/armor-stand
  pure-rule wrappers over `horizon_gameplay::` (no external
  caller grepped yet — see tiers). Its header describes the
  post-wave wiring; the accurate summary is the tiers section plus "Live vs dead
  surface".
- Mob AI running on the tick is adapted `entities.rs` logic plus
  the two live Horizon passes (villager social, ground loot).
  The adapted `mob_ai.rs` / `mob_hostile.rs` / `mob_passive.rs`
  libraries (13,194 lines combined) are still mostly dead
  code beside it, but their adopted slivers grew since the
  2026-12-15T18:25Z snapshot (mob_* ref counts unchanged in
  this recount; below) — do not count the libraries as
  wired mob AI.

## Live vs dead surface (re-audit 2026-12-15T19:58:42Z, grep callers)

Live = a non-test caller on a server tick/join/generation path was
grepped at snapshot. None of this ran cargo or a phone client in
this lane; live-in-source ≠ compiled ≠ vanilla ≠ phone-verified.

- **Carver — live via worldgen mask.** `src/worldgen.rs:1756`
  calls `features::horizon_carving_mask` and stamps
  `carving_mask_cells` through its solid/aquifer guard. The mask
  is Horizon's own `generate_carving_mask` (17×17 origin
  neighbourhood, cave/cave-extra/canyon trio built from vanilla
  configs) at `src/features.rs:955`. Limits: biome-based
  carver selection is not applied (same trio at every origin);
  the adapted `CarverStep` walks in features.rs have no caller
  outside that file; fluid fill stays the aquifer's. A mask
  error silently carves nothing (worldgen header).
- **Aquifer — direct Horizon.** `NoiseBasedAquifer` per chunk
  column (`src/density.rs:1385`), samplers compiled through
  Horizon's DensityRegistry + AquiferConfig, live callers in
  chunk fill and the carver fluid guard
  (`src/worldgen.rs:1717`). Boundary adaptations: sentinel fluid
  ids instead of Java registry ids, `surface_level` capped,
  out-of-volume via Horizon's `DisabledAquifer`. The density
  engine around it remains the independent 1.21 implementation;
  no BDS underground-fluid diff yet.
- **Villager social + ground loot — live Horizon (cfg default
  ON); `DirectHorizonGameplay` now live via loot.** 200-tick
  social pass (`horizon_villager_social_tick` →
  `DirectVillagerGameplay`: reputation/meet/golem/composter)
  and loot pass (`mob_loot_pickup` → `horizon_mob_loot_tick` →
  `DirectHorizonGameplay` over `BedrockHorizonLevel`,
  `src/entities.rs:16056`; Horizon `tick_mob_looting` +
  `villager_pickups` + `piglins::piglin_pickups`, piglin
  admire-finish in `mob_ai_inner`), both reached from the live
  server at `src/server.rs:22673` (`tick_mobs_with_items` /
  `tick_mobs_single_with_items` with `&mut dim.items`). This
  corrects the 2026-12-15T18:25Z snapshot, where
  `DirectHorizonGameplay` had no live caller and piglin ground
  pickup was unwired. Still no live caller: villager birth
  (`adapter.birth`), wandering-trader spawner, bonemeal
  spending and the murdered/throw/trade-pending direct forms.
  Opt-out `BH_NO_HORIZON_GAMEPLAY=1` runs the Bedrock fallbacks
  (loot fallback gates route through the mob_ai/mob_passive
  cores). Source-only until a current-source build + QA +
  phone test proves it.
- **`mob_*` — still mostly dead libraries, adopted slivers
  growing.** External non-comment `crate::mob_*::` refs, all
  from `entities.rs`: mob_ai 10 · mob_hostile 46 ·
  mob_passive 41 (2026-12-15T18:25Z snapshot: piglin hand-admire/barter,
  `allay_considers_equal` and loot gates only). Now adopted on
  the default path per the files' own adoption audits:
  mob_hostile `*_tick_decision` cores (skeleton, spider, witch,
  guardian, shulker, wither, warden, dragon, creaking, breeze),
  elder curse and piglin hand-admire (36 symbols named by
  entities; piglin finish/throw cores fallback-only);
  mob_passive allay use/duplicate, panda sneeze, fox held-food,
  cat gift / creeper-phantom avoid (~6% of its pub fns by its
  header audit); mob_ai pathfinding (`find_path`/`smooth_path`
  via entities' `PathWorldAdapter`) and loot gates. Everything
  else — goal selector/brain, most species cores — has zero
  callers outside its own tests; the behaviour that runs is
  still largely duplicated inline in entities.rs, and some
  adopted decision fields are not yet consumed by entities
  (listed in the mob_hostile header). Adopted ≠ full-fidelity
  and ≠ phone-proven.
- **Bundle — per-stack, wire-invisible.** Contents live on the
  stack: `packets::ItemStack.bundle: Option<Box<BundleData>>`
  (`src/packets.rs:433`), recursive in containers/crafting
  Stacks (their own `bundle: Option<Box<Vec<Stack>>>` fields,
  with direct `horizon_items::bundle::CustomBundleContents`
  calls in containers.rs/crafting.rs as well as items.rs),
  merge/split/identity guards in inventory, air-use
  insert/remove on the held stack, recursive persistence.
  Weight/room are Horizon `CustomBundleContents` exact
  fractions; insert/remove themselves are a local
  identity-preserving reimplementation of Horizon semantics.
  **Wire gap:** contents are not serialized (packets.rs bundle
  header) — the client sees an empty bundle and any wire
  round-trip drops contents. Per-stack server-side is not
  bundle UI on the phone.
- **Cooldowns — local duration table, Horizon state.**
  `use_cooldown_ticks` (`src/items.rs:856`: pearl/chorus 20 t,
  goat horn 140 t, wind charge 10 t) is a local Bedrock table,
  deliberately not routed through `horizon_items::cooldowns`
  (no Horizon item catalog is loaded, so that lookup could only
  echo the supplied default). Cooldown state is Horizon's
  `Cooldowns` behind `BedrockCooldowns` (horizon_adapter.rs),
  one owner (`player::Player::item_cooldowns`), live adds/checks
  in server.rs (`src/server.rs:17307` ff.). Group keys are
  Horizon ids via the registry translator; unregistered ids
  silently get no cooldown.
- **Translator — unified on the registry.** One strict owner:
  `src/registry.rs` name/aux/entity maps and full block-state
  translation, validated against `data/`. `horizon_adapter`
  delegates with no tables of its own; `block_tick` delegates
  first, tolerant hand table only for strict-refused live
  states; `structures` delegates template states, snap fallback
  only for aux-colour/malformed entries. Strictness: aux-less
  legacy and Bedrock-only ids → None (never guessed), Java-only
  properties dropped inbound and not invented outbound. The two
  fallbacks mean "unified" is the primary path, not literally
  the only code that ever translates.

## Adaptation shims — stub limits

Summarised from the shim headers / previous audit; the headers in
each crate are authoritative.

### `crates/horizon-mod-vocab` (`mod_api`) — 17 files, 4,974 lines
Hand-written/adapted shim (upstream vocab is ~121k lines + codegen;
not vendored). Stub limits: no mod host; `mods()` empty, hook queries
false, `block_definitions()` None, item/block keys intern any id,
vanilla particles encoded as reserved `vanilla:{index}` names,
arm-pose registrar table empty, `wire::Reader` supports only
`ArmPose` decoding, state-predicate tag constructor omitted.

### `crates/horizon-client-lib` (`horizon_client`) — 62 files, 20,246 lines
Mixed: some verbatim copies (header note only), some adapted copies,
some hand-written record/stub shims. Stub limits include: no
renderer/mod host/live Java-client state; sparse Chunk (air predicate
matches nothing), empty LAN hub, `prepare_components` always Some /
`resolve_display` None, `read_saved_dat` without datafix, invented
`MoveFail` variants, placeholder arrow `MobHooks`, mob AI/brain state
only (no goals/pathfinding), simplified `Mob::damage` (no
armor/effects/knockback/death events), distance-only line of sight,
first-candidate `summon_golem`, snapshot-only `murder_witnesses`,
`EntityModelDocument::model` None, omitted station tables/load and
spawner tick surface. Its `mobs/mod.rs` is adapted/hand-written shim,
not a copy of upstream mobs.

### `crates/horizon-mod-package` — 7 files, 868 lines
Shim for a ~31k-line upstream crate: only the surface vendored
crates name (enabled-mods snapshot, manifest records, content
declarations). No package loading.

### `crates/horizon-protocol` — 5 files, 754 lines
Shim for the ~78k-line upstream Java protocol crate: only the API
surface `horizon-command`/`horizon-gameplay` name. This tree speaks
Bedrock protocol 766 from `src/packets.rs`; no Java wire protocol is
vendored or used.

## What would change this audit

- A current-source build proving the cfg-default tree compiles,
  QA re-measuring the join, and a phone test — cfg ON by default
  (build.rs, opt-out `BH_NO_HORIZON_GAMEPLAY=1`) and the
  social/loot live callers are source facts only until then.
  Giving the remaining gated systems (villager birth,
  wandering-trader spawner, bonemeal, murdered/throw/
  trade-pending) and the adapter boat/minecart wrappers a real
  caller would likewise move them from compiled-in/wrapped to
  live. (`DirectHorizonGameplay` got its live loot caller since
  the previous snapshot.)
  (Adding gameplay/items/command/mod_api/client-lib to root
  `[dependencies]` already happened; this snapshot recounts it.)
- Replacing an adapted `src/` system with calls into a vendored
  crate — the file's class stays "adapted/rewrite" until the adapted
  logic is actually gone, not merely bypassed in one place.
- A phone test passing. Provenance says where code came from; only
  the real client says whether it works.

- Java<->Bedrock translation tables: GeyserMC/mappings
  (https://github.com/GeyserMC/mappings), MIT License,
  Copyright GeyserMC contributors. Pinned revision
  03224e6f18805cfccff3bea37770320cb62193d2 (Java 26.3 <->
  Bedrock 1.26.70), downloaded at install time and kept
  locally; not vendored into this repo. GeyserMC does not
  relicense Minecraft/Mojang data. ViaBedrock (GPL) and
  minecraft-data (stale) are not used.
