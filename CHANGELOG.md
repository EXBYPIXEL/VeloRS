# Changelog

## v0.6.5 — black-screen fix permanent, village/jigsaw, 81-mob AI, item mechanics

- Black screen fixed permanently (EXBY testD/E diagnosis): packet
  contents were fine; the simultaneous heavy join burst stalled the
  phone client. AvailableCommands, CreativeContent, PlayerList
  (own skin) and CraftingData are now sent stepwise after
  PLAYER_SPAWN, one every ~3 seconds, instead of in the pre-spawn
  burst. Expect the creative menu / recipe book / commands to
  appear a few seconds after joining.
- Village/jigsaw structures fixed: edge connectors use full
  width/depth (even sizes were off by one), house door-side
  connectors read from templates, streets connect at ends and house
  sides, crossroads/turns, terminators attach, rigid pieces get
  terrain pad/foundation, streets follow terrain per column, lamps
  on street corners, structure radius widened so edge pieces are
  not cut in far chunks.
- Mob AI: roster 34 -> 81 mobs (wolf/cat/fox/bee/horse/goat/
  iron+snow golem/warden/wither/breeze/creaking/...), goal-selector
  flag arbitration, brain memories/sensors, neutral mobs no longer
  auto-aggro, golems hunt hostiles, villagers summon golems,
  warden anger/sonic boom, guardian beam, phantom swoop, biome
  spawn tables, width-aware pathfinding.
- Item mechanics wired server-side: absorption hearts (golden
  apple/totem/effect pool eaten before health), lingering potion
  clouds (shrinking radius, periodic effect), item-on-entity
  (name tag from anvil rename, saddle, lead, horse/wolf armor,
  dye, shear, milk, bucket-catch fish/axolotl, tame), right-click
  equip incl. elytra/pumpkin/heads and shield/totem to offhand,
  armor/offhand slot validation, crafting repeat-craft cap from
  crafting preview, elytra glide (jump while airborne) + firework
  boost, basic bundle insert/extract, redstone basics (lever/
  button -> wire propagation -> dispenser/dropper/TNT, TNT now
  primes with an 80-tick fuse instead of exploding instantly).
- Known limits: generation is vanilla-like, not byte-for-byte
  Mojang; no repeater/comparator/piston execution yet; dispenser
  facing is a +Z approximation; saddle/lead/tamed state has no
  rider/owner physics yet; bundle contents are per-player (no
  stack NBT); villager trade UI packet still pending.
- Candidate for real-client phone test.

## v0.6.4 — black screen: spawn-area warmup

- Byte-diff vs working 0.5.1 (same seed, gophertunnel capture):
  UpdateAbilities, UpdateAdventureSettings, SetActorData and
  UpdateAttributes are byte-identical; StartGame differs only in
  spawn/time. Spawn column is air at feet/head, biome id valid,
  chunk payload parses clean (11 subchunks, 24 biome storages,
  no trailing bytes, all block hashes registered).
- Remaining difference is join load: density chunk generation on
  demand plus the ~115KB CraftingData in the pre-spawn burst left
  the phone client on the black loading screen (fly buttons, no
  hotbar/joystick).
- Spawn-area chunks (view-distance radius) are now pre-generated
  in a background warmup thread at server start, nearest-first,
  so the first join streams from cache. CraftingData moved to
  after PLAYER_SPAWN. Candidate for real-client phone test:
  wait for "[warmup] spawn area ready" in the app log, then join.

## v0.6.3 — black-screen join regression fix

- Root cause: 0.6.x density generation made chunk delivery ~10x
  slower than 0.5.1 (first chunk 3.76s vs 0.11s, 113/137 chunks in
  10s on desktop; far worse on phone), so the client sat on the
  black loading screen without movement controls.
- `column_at` now reads surface height from the cached chunk
  density grid instead of re-scanning the cave stack per column;
  climate/biome results cached per quart cell; noodle caves only
  evaluated where they can carve.
- Streaming budget 2 -> 12 chunks/tick (clamped for existing
  installs); join budget stays 9 so PLAYER_SPAWN is not delayed.
- Measured (EXBY seed, radius 6, desktop): first chunk 0.47s,
  all 137 chunks 5.44s, gophertunnel protocol 766 spawn/chat/list
  OK, zero decode errors. Candidate for real-client phone test.

## v0.6.1 — Horizon items subsystem wiring

- Interact paths wired (were logic-only tables): doors/trapdoors/
  fence gates toggle (incl. bare oak `trapdoor`/`fence_gate`, copper
  hand-toggleable, iron redstone-only), beds sleep/set respawn/
  explode in Nether/End, lever/button (timed un-press)/repeater
  delay/comparator mode, TNT ignite, cake, composter, cauldron
  fill/scoop/bottle, beehive honey bottle/honeycomb, jukebox disc
  insert/eject, sweet berries/cocoa harvest, respawn anchor,
  end-portal-frame eye, decorated pot, campfire hand-cooking.
- Item-on-block: hoe till, shovel path, axe strip/scrape copper,
  shears pumpkin, bone meal crops/grass scatter, bucket fill,
  fish-bucket empty (water + mob), bottle fill, fire charge,
  brush suspicious sand/gravel.
- Air use: food effects/container returns/eat times from the
  canonical table, potion drinking + splash/lingering throws with
  real Bedrock `potion_type` aux values (brewing transforms fixed
  from invented meta ids; redstone/glowstone/fermented/gunpowder/
  dragon-breath steps), crossbow charge/fire, trident throw +
  riptide dash, wind charge, goat horn, ominous bottle, empty map,
  shield blocking + axe disable (100t), totem of undying rescue.
- Combat: weapon enchants now apply against mobs too (sharpness/
  smite/bane/knockback/fire aspect ignites mobs; previously PvP
  only). Bow Power/Infinity/Flame recorded, crossbow damage.
- Entity items: chest boats/rafts keep their chest and wood
  variant on drop; milking cow/mooshroom/goat; dyeing sheep.
- Previews/skin: crafting/smithing/stonecutter preview slot is
  always sent (stale result cleared), 2x2 inventory crafting
  preview refreshes, own skin re-sent right after PLAYER_SPAWN.
- Honest limits: redstone signal propagation/pistons/dispensers,
  elytra flight, spyglass zoom, bundle contents, name-tag rename
  storage, absorption damage pool, lingering cloud entity, and
  boat wood rendering variant remain unimplemented. Candidate for
  real-client phone test; not claimed vanilla-complete.

## v0.6.0

- Gameplay: 84 spawn eggs and entity-place items, block containers
  with progress bars and persistence, 1,072 crafting recipes,
  station previews, stored enchants, armor toughness, PvP
  validation/knockback, boat/minecart riding, vanilla creative tabs.
- Generation: vanilla noise/density terrain, six-dimensional biome
  search with depth, jigsaw structures, reworked nether/end;
  measured against local BDS 1.21.50 on multiple seeds (biome match
  95.0–96.8%, height MAE 1.30–3.36 blocks).
- Mob AI: 30 mobs, target memory, hazard-aware pathfinding,
  vanilla spawn equipment and rules.
- Player skin loads on join without a pause-menu reload.
- Console: coloured levels, `$ ` prompt, argument completion,
  paginated `help`, log rotation; Android log mirrors desktop.
- License changed from MIT to LGPL-3.0-or-later; sources are listed
  at the bottom of the README.

## v0.5.2 — Phase D: mob AI + generation vanilla

- 7 new mobs with full AI (23 → 30): husk, drowned, stray,
  wither skeleton, zombified piglin, pillager, magma cube.
- Spawn equipment with vanilla chances (skeleton/stray bow,
  zombie/husk armour + iron weapon, drowned trident, piglin
  golden sword/crossbow + gold armour, wither skeleton stone
  sword, pillager crossbow), sent via MobEquipment +
  MobArmourEquipment (0x20); armour reduces damage, helmets
  prevent daylight burning, 8.5% equipment drop chance,
  zombie knockback resistance 0-5%.
- Hazard avoidance: pathfinding rejects lava/fire/cactus/magma/
  campfire/berry/powder snow and deep water for land mobs;
  wander/panic/flee validate destinations; burning mobs run to
  water; piglins flee soul fire; babies follow parents.
- Spawning: hostiles only at light 0, husks in deserts, strays
  in snow, drowned in night ocean/river water, magma cubes and
  zombified piglins in the nether, wither skeletons in
  fortresses, no villager natural spawns, nothing in mushroom
  fields, per-member pack validation, caps count all mobs,
  name-tagged mobs never despawn.
- Generation feature audit (`worldgen::audit_features` +
  `examples/qa_scan.rs`): support/soil/water survival rules for
  every placed feature; six biome regions went from 487-1982
  violations each to 0. Fixes: vegetation soil/occupancy gates,
  cactus neighbour rule, sugarcane water-adjacency, aquatic
  placement, full snow-layer cover, tree decorator attachment,
  connected fancy/mega tree branches, falling-block support.
- Seed rules: empty `level-seed` (new default) rolls a random
  seed for a new world and persists it in
  `worlds/<level-name>/seed.txt`; a manual number/text seed
  (Java hashCode for text, like vanilla) pins that exact world.
- Generation QA: `examples/gen_metrics.rs` (biome census /
  height / ocean / nether / end metrics over wide areas),
  `tools/bds_diff.py` (BDS black-box dump diff harness;
  minecraft.net is unreachable from the build VM, so BDS itself
  could not be downloaded there), `docs/GENERATION.md`
  (Paper/Java overworld + Nukkit/PowerNukkitX nether/end
  reference strategy, rewritten in Rust, no code copied).
- Golden payload hashes and village overlay size re-pinned
  (decoration intentionally changed; structure overlay
  unchanged). New doc `docs/MOB_AI.md`.

## Console (included in v0.6.0)

- Console (docs/CONSOLE_SPEC.md): dim
  `HH:MM:SS`, right-aligned non-bold coloured levels, `$ ` rustyline
  prompt with logs printed above it (ExternalPrinter), argument tab
  completion, paginated coloured `help` (7/page), startup/shutdown lines, `version` block with OSC 8 links
  (velors.ir), replies without log prefix, CTRL-C/CTRL-D log lines.
- New `server.properties` keys: `log-color`, `log-timestamp`,
  `log-timestamp-format`, `log-threads`, `log-thread-ids`,
  `log-target`, `console-tty`, `console-enabled`; `VELORS_LOG` /
  `RUST_LOG` override `log-level`.
- `logs/latest.log` is now `[LEVEL] message` (ANSI stripped) with
  gzip rotation of the previous run; Android in-app log mirrors the
  desktop format as plain text.

## v0.5.1 — Phase C: architecture comparison + optimization

- New `docs/ARCHITECTURE_COMPARISON.md`: honest comparison of velors
  vs Paper/Folia, Pumpkin, PocketMine-MP, BDS, PowerNukkitX and
  LeviLamina/Endstone (threading, chunk gen/storage, networking,
  entity ticking, memory, plugins), including where velors is behind.
- Chunk packet encode 2.16 → ~0.15 ms/chunk (linear palette,
  stack indices, append-into-output, biome storage reuse);
  packets byte-identical.
- Chunk generation 14.4 → ~3.4 ms/chunk single-threaded;
  137-chunk join burst 1633 → ~286 ms (4-core build VM):
  process-wide underground/decoration overlay cache, thread-local
  generator cache reuse, air-column fill skip.
- Cave ellipsoid radii quantized to the cache key (nearest 0.5) so
  generation is a pure, request-order-independent function; cave
  boundary voxels shift slightly vs v0.5.0, golden hashes re-pinned.
- Cached chunk blocks truncated to `top_y`: ~131 KB typical
  (was 393 KB).
- New benchmark harness `examples/bench.rs`
  (`cargo run --release --example bench`).
- Android `versionName` corrected to the real release version
  (was stuck at 0.4.0), `versionCode` bumped for update installs.

## v0.5.0 — Phase B: Plugin API

- One plugin API, two transports: native Rust cdylib (C ABI v1,
  typed events) and subprocess JSON-RPC for Python/Go/PHP with
  identical JSON payloads, crash isolation and hot reload.
- Before (cancellable/mutable, priority-ordered) / after events,
  plugin commands, scheduler, permissions, services, per-plugin
  config/data/KV; example plugins and per-language tutorials.

## v0.4.0 — Phase A: configuration & data layout

- 95-property commented `server.properties`, modern data directories (plugins/datapacks/resource_packs/worlds/config/
  logs/players/crash-reports), modular generation/gameplay toggles,
  live `/reload`.

## v0.3.0 — first public release

- velors published on GitHub (EXBYPIXEL/VeloRS) with Android APK,
  Windows exe and Linux builds; console with thread
  names, command completion and history.
