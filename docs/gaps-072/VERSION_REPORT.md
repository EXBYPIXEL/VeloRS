# velors 0.7.2 — VERSION REPORT (final integrator, candidate)

> Candidate for EXBY phone test on Xiaomi 12T Pro. **Not
> phone-verified, not complete, not vanilla-exact, not released.**
> No GitHub push/release until EXBY confirms on his phone.
> Evidence: `docs/gaps-072/checklist.md` (263 inventory rows,
> 0.7.1-tree snapshot) + `docs/gaps-072/WIKI_DETAILS.md` (123 wiki
> rows) + `PARALLEL_NOTES.md` sections 072-*.

## Scorecard (honest %, wave 1 of the long vanilla mission)

Counting method, stated plainly so the % cannot be gamed:
checklist 263 rows at audit = 52 IMPLEMENTED / 190 PARTIAL /
21 MISSING. Wiki 123 rows = 96 PARTIAL / 16 MISSING / 9 WRONG /
2 VERIFY (smallest details only, overlaps checklist).
0.7.2 integration wired the documented hooks for the EXBY bug
wave + wiki P0 feasible rows, which moves many PARTIAL rows to
"wired, phone-unproven" but does **not** make them proven.

- Wired-code estimate: **~55-60%** of inventoried systems have a
  real wired path (implemented + newly wired partials).
- Phone-proven vanilla: **~35-40%** (only what EXBY has actually
  passed on his client through 0.7.1; 0.7.2 fixes are unproven
  until his test).
- Target ~90% phone-proven vanilla is a multi-day loop:
  checklist + wiki row by row, implement, client-check smallest
  to largest, EXBY phone verdict per wave. This is wave 1.

## What 0.7.2 contains (biomes/structures to smallest details)

### Generation / biomes
- 65 biome constants incl. pale garden/cherry grove/mangrove/
  deep dark/lush/dripstone; climate noise + 6-D biome search;
  density terrain + caves; surface material-rule rewrite (dry
  shore no longer bare dirt), disks, decoration gates; floating
  attachment/torch repair; village foundation beard/apron blend
  (stone square removed), lamps/street grass.
- Limits: biome ~95% vs BDS harvest, land height seed-dependent
  (53.4%/37.1%/96.7% height-exact by seed at last audit), no real
  aquifers, surface-rule tree not Mojang, feature/structure
  positions not BDS-identical, nether/end partly FBM.

### Structures
- Village/jigsaw, temples, igloo (snow pad Bedrock name, basement
  depth), stronghold portal room, buried treasure, fortress/
  bastion/end-city/ruined-portal placement; exact loot table +
  spawner mob by structure at chunk (bastion != fortress);
  exit portal inactive until dragon death, egg after.
- Missing: trial chambers + trial spawner + vault + ominous
  trial (wiki W06/W13/W14/W15), creaking heart link/resin
  (W03). Ancient city/trail ruins/mineshaft not Horizon-exact.

### EXBY 0.7.1 bug wave (all wired, phone-unproven)
- Crafting broken packet: Varint32 stack ids, non-OK response
  shape, container ids 12/6/34/59/13, recipe preview refresh.
- Skin pre-spawn PlayerList + PlayerSkin; heavy packets still
  staggered ~3 s (commands +3, creative +6, crafting +9).
- End portal activation, dimension stagger (+1/+3/+6 s), End
  platform regen. Respawn handshake (worker G) kept.
- Primed TNT entity (fuse/flash/smoke/chain/underwater), lever
  direction + priority toggle, door/trapdoor/gate/button/bell.
- Creative exact catalog 1713 entries with meta/form/NBT.
- Animations: pose metadata, hurt/death/totem/crit, chest lid +
  heartbeat + trapped-chest signal, shield block feedback.
- TPS: tick never waits on chunk generation (cache + prefetch),
  visibility transitions only, pool budget, phone defaults,
  /mspt + /spark phase profiler.
- Spectator/gamemode guards everywhere incl. projectile/
  explosion; adventure gates; void/kill on creative/spectator.
- Skeleton draw/LOS/strafe, pillager charge, creeper swell/
  defuse, explosion exposure/difficulty, env damage, looting.
- Villager biome/profession/skin-id metadata + persistence.
- Plugin API: 129-event catalog, 35 wired events (19 new this
  wave), all queued host actions applied, effects/biomes feeds.

### Bedrock-not-Java (wiki audit)
- Effect ids 26-36 correct + trial/raid omen, wind charged,
  weaving, oozing, infested. Ominous bottle I-V, village ->
  Raid Omen 30 s, trial spawner -> Trial Omen. Raid waves
  3/5/7 by difficulty only. No panic golem summon. No
  saturation fast regen. Portal search 128 both dimensions.
  Cauldron bottle = 2 of 6 levels.

### Systems
- Containers/crafting/redstone/block-tick: comparator signals,
  automation rules, furnace/brewing/campfire/hopper single
  bookkeeping, recipe tag/special planners, copper bulb, rails,
  observer, fluids/waterlogging/bubble columns, leaf decay,
  coral, crops, fire, gravity/support, scheduled ticks.
- Items/mobs: 1789 item rows, 84 spawn eggs, 81 MOB_DEFS,
  87 COMMAND_DEFS, 26 gamerules, 124 config fields, >900
  recipes (inventory counts, 0.7.1 snapshot).

## Honest partial / missing (do not claim)
- Trial chambers/spawner/vault/ominous trial; creaking heart.
- Byte-exact generation; aquifers; beardifier; block-light
  model; advancement criteria; recipe-unlock sync; fog/camera;
  pack sending; datapack functions; LevelDB world format;
  plugin Android/WASM transport; macOS/iOS.
- Partial: enchant/anvil/grindstone/break-speed/drops/cooldown/
  bundle tables partly unwired (older inline paths run);
  mob effect amplifier scaling + armor/carpet/pumpkin equipment
  sync; projectile looting stored at throw; observer/detector/
  sculk/target/lightning pulse wiring; scheduled-tick
  persistence; creative enchanted-book seed + NBT relog
  persistence; barrel lid, piston/note/jukebox/fishing anims;
  plugin events beyond the 35 wired (catalog lists hooks).
- Wiki: 123 rows, P0 feasible done above; P1-P3 remain the
  long-mission backlog in WIKI_DETAILS.md.

## Phone test script (EXBY, in order)
1. Join fresh + existing world: skin immediately, HUD/hotbar,
   no black screen; creative menu tidy with textures (wait ~12 s
   for staggered packets); crafting 2x2 + table + recipe book.
2. Shore/village: grass not bare dirt, torches on posts, no
   stone square, villager skins by biome/profession, trade.
3. TNT ignite/chain, lever pose, chest lid open/close, door/
   trapdoor/gate/button/bell, eat/bow/shield/sleep poses (2nd
   client if possible), hurt/death/totem.
4. End portal build + eyes, enter End (no black screen), exit
   portal inactive while dragon alive; nether both ways.
5. Spectator: cannot hit mobs/players, open containers, pick up.
6. Skeleton/creeper fight, explosion damage feel, fall damage.
7. Fly far + return: chunk speed/holes, TPS feel; /mspt output.
8. Death/respawn, relog, restart: inventory/containers/skins.

## Artifacts / tests (filled at ship time below)
- Version: 0.7.2 (Cargo.toml == AndroidManifest, versionCode 24)
- Tests: cargo test --release --lib: 422 passed, 0 failed,
  3 ignored (209.64s).
- Gophertest (seed 20261214, port 19133, strict decode):
  full PASS, crafting PASS, death-respawn PASS (health 0->20),
  skin PASS (PlayerList pre-spawn, PlayerSkin post-spawn),
  all decodeErrors=0, unknown=none, heavy gaps ~3.0s.
  Graphical dimension/tnt/respawn/mob: nether/end/overworld
  PASS, lever-ignited TNT PASS (primed entity + explosion),
  respawn health 20 PASS, skeleton bow metadata PASS,
  Animate=13, spawn surface grass_block; one heavy-gap
  assertion failed at 1.07s client-observed under chunk
  backpressure, so join stagger raised 3s -> 4s per packet
  (CraftingData at spawn+12s) in the shipped candidate.
- verify-dist --require all: OK 0.7.2. APK 5853663 B
  sha256 2b0d171129e774658c31f827971f31ebbe10d2f63e498acea5a872c71429d68f,
  native .so sha256 d4192b0a2b105418c5dd9271a0580c855166677c89ce706ad0ecfe0eab67f798;
  Linux 7084128 B sha256 b9ca6f48ccbcccbbfd81060a43be70662cf98407ff36e119922c49ef0b827dab;
  Windows 6600192 B sha256 ae81680a39e37439c9c118bf7e69c2ca2b18b86bf2fa3c5ec6232fb8497b533f.
- Horizon: clone verified at ~/workspace/horizon-rust
  (ae677e67, LGPL-3.0). Existing adaptations keep LGPL
  attribution in NOTICE.md + source headers; they are
  Java-shaped harmonizations to Bedrock, not verbatim
  whole-module transplants. Whole-module transplant of the
  fresh clone is EXBY explicitly permitted copying/adapting Horizon
  through to the end of the mission (2026-12-15 15:29 Tehran,
  after the Telegram 995 risk warning); do not ask again.
- EXBY phone verdict: pending
- GitHub push/release: only after EXBY confirms.
