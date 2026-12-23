# velors 0.8.1 (2026-12-23)

Android APK (versionCode 30, new panel), Windows x86_64 and
Linux x86_64 builds from one tree:

- Multi-protocol join on port 19132: clients from 1.21.0 to
  1.26.60 (23 protocols) are dispatched on the same port,
  with translation created only when a player of that
  version joins. Full gameplay is native 1.21.50 today; the
  other 22 versions complete login, StartGame and spawn,
  and their gameplay translation is still in progress.
- Generation and mob AI are each selectable in
  `server.properties` (`bedrock` by default, or `java`). The
  selected engine is live or the server refuses to start;
  there is no silent fallback to another engine.
- Mob AI covers 171/178 goals; the remaining 7 are a known
  limit, not claimed complete.
- Portable desktop layout: data lives beside the executable,
  the full folder layout is created on first boot, registry
  data self-installs, and the vanilla bundle installs in the
  background when it is not needed yet. Console `tps` command
  added; shutdown is bounded.
- Boot-tested from an empty folder on Linux: TPS 20.0/20.
  The Windows build is cross-compiled and was not run on
  Windows; the APK still needs a real-phone test.

The Mojang vanilla bundle is not in this repository; it
downloads at install/first run. Sidecar programs ship as
separate programs with their license files.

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
