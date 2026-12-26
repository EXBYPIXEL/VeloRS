# Changelog

## Unreleased changes based on 0.8.5

- Complete bow and crossbow use on release. Cancel interrupted draws and
  meals on a hand change and ignore stale releases from other hotbar slots.
- Send the named eating sound during the existing consumption loop.
- Place creative substitutes beside their vanilla equivalents and omit
  state-only entries from the menu. Preserve creative entry ids.
- Offer an optional texture pack to native 1.21.50 clients.
  See [resource pack setup](resource_packs/README.md).
- Use the Helix module repositories already named in both Go manifests.
  Keep the existing commit and data pins. Align Cargo.lock with 0.8.5.

## 0.8.5 (2026-12-25)

- Performance: non-blocking mob AI IPC, movement coalescing and
  per-recipient batching, cached binary mob grid, faster chunk
  encoding and mob tick.
- Java generation spawn crash fixed; nether spawn/portal, end
  crystal/dragon and End City placement fixed.
- Mob AI, bow, inventory, daylight burning and vanilla knockback
  fixes; beacon, fishing and weather completed.
- Complete command list (117), WaterdogPE proxy support, form
  answer callbacks in all four plugin SDKs.
- Version 0.8.5 (Android versionCode 34); three-platform builds.

## 0.8.4 (2026-12-24)

- Sounds, survival drop/pickup, daylight burning, skeleton arrows and zombie range fixed.
- Multiplayer nametags, player height, client skins and respawn model fixed.
- Vanilla fall damage, damage and knockback.
- 1.21.90 / 1.26.52 join kicks and console experience fixed; wider Plugin API and ScoreHud.

## 0.8.3 (2026-12-24)

- Mob/dimension fixes: wider mob block grid, dimension-filtered
  sidecar views, dragon home/crystal-count/freeze fixes, end
  crystal dedup (probe: ring zombies 33/36 reached, dragon path
  253 blocks/40s, crystals 20 -> 11).
- Gameplay: creative count=1 + substitute pick with real names,
  destroy-block level event (2001) reaches the breaker,
  kill/respawn/movement fixes.
- Secure defaults: op-all-players=false, allow-cheats=false,
  packet-log=false; ops only from ops.txt.
- Multi-version gameplay translation for all 23 protocols
  (join/chunks/movement/inventory/creative, substitute identity
  with real names); synthetic-client test 23/23, real-client
  per-version tests still owed (MULTIVERSION_MATRIX.md).
- Performance: single-flight encode/generation, no redundant
  re-encode, autosave, warmup sweep (10.8x hot-path bench).
- Version 0.8.3 (Android versionCode 32); three-platform builds.

## 0.8.2 — lag-fix release (2026-12-24)

- Outbound-queue lag fix: per-tick coalesced block updates for
  loaded chunks only, stale-update superseding, chunk-streaming
  backpressure with per-session unsent-byte accounting, and
  priority for chat/time/command/movement packets over queued
  chunk batches.
- Desktop transport-window profile; mob-AI roundtrip on a
  worker thread with a bounded tick wait; block grid served
  from cached chunks, no synchronous generation on the tick.
- Natural-spawn caps and instant-despawn distances aligned to
  vanilla simulation-distance behaviour.
- Version bumped to 0.8.2 everywhere (Cargo, Android
  versionName, versionCode 31, banner, server.properties);
  three-platform builds (Android APK, Windows zip, Linux zip)
  with internal data under the hidden `.velors/` folder.

## 0.8.1 — three-platform release (2026-12-23)

- Merged Bedrock mob AI completion (171/178 goals), portable
  boot/layout fixes with self-installing Bedrock registry data
  and background bundle install, and the new Android panel
  (versionCode 30) into one tree; Linux, Windows and Android
  builds produced from it.
- Fixed a pre-existing test-only compile error in
  `src/redstone.rs` (shared `lever` fixture cfg).

## Unreleased — velors harmonization wave (2026-12-15, not released, no push)

Summary of the harmonization wave only. This entry is **not** a
release, does not replace velors 0.7.2, and claims nothing as
complete, fixed, vanilla, or better than velors. This lane ran
no cargo, so the wave as summarised here is **compile-unverified
in this lane**; it is also **phone-unverified** — no fresh APK
from this exact source has passed EXBY's real-phone test.

- Scope: supervised parallel lanes, roughly one lane per
  `src/*.rs` server file (36 files), harmonising the copied
  Velors crates into the Bedrock (1.21.50 / protocol 766) server
  core — copy first, then Bedrock adaptation. Adaptation is not
  copy: no `src/*.rs` gameplay file is a verbatim upstream copy,
  and a call site into a vendored crate is not proof of vanilla
  behaviour. Full audit: `PROVENANCE.md`.
- Provenance snapshot (2026-12-15, `*.rs` physical lines under
  `crates/`, excluding `target/`; recount before quoting, as
  parallel lanes were still editing `src/`): 392,577 lines /
  933 files vendored under `crates/`, of which 335,107 lines in
  the seven direct root dependencies (world, core, items,
  client-lib shim, command, gameplay, mod-vocab shim) and
  57,470 lines reached transitively. Hand-written/adapted shims
  (`velors-client-lib`, `velors-mod-vocab`, `velors-mod-package`,
  `velors-protocol`) carry documented stub limits and are never
  counted as upstream copy. Vendored `velors-gameplay` is
  16,054 lines and `velors-items` 26,359 lines; the Bedrock
  `src/` tree was ~185k lines / 36 files at the last audit
  snapshot and still growing.
- Wiring claimed on grep/call-site evidence only
  (WIRED-UNVERIFIED, not behaviour-proven): Velors gameplay cfg
  on by default via root `build.rs`; villager social pass,
  ground-loot / villager and piglin pickups calling vendored
  gameplay; item paths calling vendored items; direct Velors
  aquifer and carver-mask in generation; trial-chambers /
  trial-spawner / vault partial wiring; session-layer heavy
  join-packet gate (incl. PlayerSkin) pacing packets after
  actual send. Each of these needs the build + QA + phone
  proof below before any stronger wording.
- Checklist state: `docs/gaps-bh/checklist.md` holds 158 rows
  and **no row is marked complete** — a row closes only on
  EXBY's phone test. Known gaps carried over include, among
  others: generation not byte-for-byte Mojang, block-light BFS
  with no live caller, creaking-heart live loop, slime chunks,
  and shim stubs that must not silently answer gameplay.
- Packet caution carried over: the last measured graphical QA
  (`docs/QA_JOIN.md`) still failed the >=3-4 s heavy-packet gap
  target on the first gap (2.67-2.72 s client-observed) and the
  then-current source did not compile; later lane edits are
  unmeasured here. The candidate APK EXBY phone-tested earlier
  showed broken packet / black screen, and `dist/` artifacts
  predate current source — do not send them as proof of it.
- Next proof required, in order: one clean current-source build
  (single build, not parallel), graphical/protocol QA with
  heavy-packet gaps re-measured against the >=4 s gate, a fresh
  APK built from that exact source with `verify-dist` checked,
  then EXBY's real-phone join/gameplay test. Only after that
  may any item above be called fixed, and only a phone-proven
  win over velors 0.7.2 justifies moving this tree into velors.

## velors 0.0.0-beta — experimental line (2026-12-15, unreleased, no push)

Separate experimental tree on the velors Bedrock core
(1.21.50 / protocol 766, RakNet 11, offline mode). This entry does
not supersede velors 0.7.2 below and is **not** phone-verified,
complete, fixed, or vanilla. No GitHub push or release.

- Phone verdict on the candidate APK (built 2026-12-15 14:24 UTC):
  broken packet, screen black moments before. The `dist/` APK
  (14:24 UTC) and Linux binary (14:30 UTC) predate current source
  and must not be sent as proof of it.
- Measured cause shape (older binary, lane-C QA): the
  AvailableCommands-to-CreativeContent heavy-packet gap compressed
  to 1.307 s client-observed, because tick-thread stagger is
  enqueue-time and the chunk backlog compresses it. Detail:
  `docs/QA_JOIN.md`, `docs/BROKEN_PACKET.md`.
- Current source only: session-layer heavy-packet gate in
  `src/server.rs` (at least 4 s after `PLAYER_SPAWN` actually sent
  and at least 4 s after the previous heavy packet actually sent).
  Not yet in any `dist/` APK, not yet re-measured on current
  source, not phone-verified.
- Velors gameplay cfg ON by default (2026-12-15): root
  `build.rs` emits `cargo:rustc-cfg=velors_gameplay`
  (plus its `rustc-check-cfg` declaration) for every build of
  the root package — lib, bin, tests and the Android cdylib —
  so `scripts/*.sh` and the APK inherit it with no `RUSTFLAGS`.
  Opt-out for bisect/fallback comparison only:
  `BH_NO_VELORS_GAMEPLAY=1`. Honest scope: cfg ON compiles the
  gated code in; only systems with a live caller run. Today
  that is the 200-tick villager social pass in `tick_mobs_impl`
  (direct Velors reputation/meet/golem instead of the Bedrock
  fallback) and ground loot: `server.rs` swapped to
  `tick_mobs_with_items` / `tick_mobs_single_with_items` with
  `&mut dim.items`, so mob looting / villager pickups
  (`mob_loot_pickup` -> `velors_mob_loot_tick`) run on the
  live server; the swap is pinned in
  `tests/velors_gameplay_items_wiring.rs`
  (`server_tick_mobs_with_items_swap_is_live`). The
  `DirectVelorsGameplay` adapter struct still compiles in with
  no live caller — not claimed live (the social pass
  instantiates `DirectVillagerGameplay`). Not yet
  compiled/phone-verified in this lane (no cargo run); next
  proof is a current-source build + QA + phone test below.
- Provenance (full audit: `PROVENANCE.md`; recount 2026-12-15,
  `*.rs` physical lines under `crates/`, excluding `target/`):
  392,577 lines total — 365,735 in vendored-copy-class crates
  and 26,842 in hand-written/adapted shim crates
  (`velors-client-lib`, `velors-mod-vocab`,
  `velors-mod-package`, `velors-protocol`, with documented
  stub limits; never counted as upstream copy). This replaces
  the earlier stale total. Core/world/gameplay/items/command/
  client-lib/`mod_api` are root dependencies; the vendored
  gameplay/items crates are 16,054 + 26,359 lines. The
  `src/*.rs` gameplay files remain adapted/rewritten logic or
  velors core that now also calls vendored crates at the call
  sites pinned in `tests/velors_gameplay_items_wiring.rs` —
  none is claimed as a verbatim upstream gameplay copy, and a
  call site is not proof of vanilla behaviour on a phone.
- Known limits carried over: generation vanilla-like, not
  byte-for-byte Mojang (biome about 95%, land-height gap, no real
  aquifers); block-light model, trial chambers / trial spawner /
  vault, creaking-heart link, plugin Android transport, and
  vanilla LevelDB format remain missing or partial.
- Next proof required before any stronger claim: current-source
  graphical/protocol QA with heavy-packet gaps re-measured, a fresh
  APK built from that exact source, then a real-phone join test.

## v0.7.2 — EXBY phone-bug wave: crafting packet, skin, End portal, TNT/lever, creative catalog, animations, TPS, spectator, villager skins, plugin events

Candidate for real-client phone test (not yet phone-verified, not
released, no GitHub push until EXBY confirms).

- Crafting broken packet root causes fixed: stack ids are Varint32
  on the wire (46-bit mask removed), non-OK ItemStackResponse
  carries no container info, inventory container ids corrected
  (combined 12, armor 6, offhand 34, cursor 59, crafting input 13),
  recipe-book manual fill refreshes the 2x2 output preview.
- Skin: own PlayerList is now pre-spawn (last in the burst) plus a
  post-spawn PlayerSkin packet; heavy join packets stay staggered
  ~3 s apart after spawn (black-screen guard kept).
- Dimensions: ChangeDimension stagger plan (initial batch, first
  chunks +1 s, PlayerSkin +3 s, world actors +6 s), End spawn
  platform regenerated, End portal frame activation (12 frames +
  eyes, cardinal direction), exit portal inactive until dragon
  death, nether portal search 128 in both dimensions (Bedrock).
- TNT is a primed entity (fuse/flash/smoke, chain prime, underwater
  no block damage); lever placement direction + toggle priority
  update/click; door/trapdoor/gate/button/bell sounds.
- Creative menu: exact vanilla catalog (1713 entries, menu order,
  meta/block-state form/NBT per entry) instead of registry dump.
- Animations: pose metadata (eat/drink/bow/shield/sleep/swim/
  crawl/glide/fire/riding), hurt/death/totem/crit broadcasts,
  chest lid BlockEvent + heartbeat + trapped-chest signal.
- Performance: tick thread never waits for chunk generation
  (packet-cache sends + pool prefetch), mob visibility transitions
  only, one thread-pool budget reserving tick+client cores on
  Android, phone defaults (view 4, entity visibility 64, cache
  384), phase profiler in /mspt and /spark.
- Gamemode guards: spectator cannot attack/interact/mount/pick up/
  modify inventory; adventure place/break gates; void/kill damage
  lands on creative/spectator; projectile/explosion hit rules.
- Villager biome + profession skins (metadata variant/mark-variant/
  trade tier/skin id, persisted), trade badge updates.
- Mob AI: skeleton bow draw/LOS/strafe/spread, pillager charge,
  creeper swell/defuse/ignited, explosion exposure + difficulty
  maxima, environmental damage table, mob fall damage, looting +
  player-credit, interact table (milk/dye/shear/bucket/tame/armor).
- Systems: comparator signals, furnace/brewing/campfire/hopper
  bookkeeping, recipe corrections, fluids/waterlogging, surface
  material rules (bare-dirt shore), village foundation blend (no
  stone square), floating torch repair, structure loot/spawner
  exact tables, igloo snow pad.
- Plugin API: 129-event catalog, 19 more events wired (move,
  teleport, dimension/gamemode change, interact, item use/consume/
  drop/pickup, held change, inventory open/close, mount/dismount,
  kick, weather, explosion, server.tick) and all queued host
  actions applied (actionbar/velocity/effects/inventory/entity/
  world/server/teams).
- Bedrock-not-Java fixes (wiki audit): effect ids + 1.21 effects,
  ominous bottle levels + Raid Omen conversion, raid waves by
  difficulty only, no panic golem summon, no saturation fast
  regen, cauldron bottle = 2 of 6 levels.
- Known missing/partial (honest): trial chambers, trial spawner/
  vault, creaking heart link, generation not byte-for-byte Mojang
  (biome ~95%, land height gap, no aquifers), block-light model,
  plugin Android/WASM transport, vanilla LevelDB format. Full
  list: docs/gaps-072/VERSION_REPORT.md + checklist + WIKI_DETAILS.

## v0.7.0 — containers open for real, block ticks + redstone engines, structure life, survival

Candidate for real-client phone test (not yet phone-verified).

- Containers: BlockActorData is now sent on chunk send, on
  placement and before ContainerOpen — the root cause of generated
  chests/furnaces ignoring clicks on the real client. Per-sub-
  container InventoryContent sync (furnace fuel/result, brewing
  bottles, dynamic chest storage item), server-side slot
  validation (fuel/result/shulker-in-shulker), auto-close beyond
  8 blocks / dimension change / death, chest blocked by solid
  block or sitting cat, ender chest keyed by player UUID, shulker
  contents travel with the dropped item, structure loot fills once
  on first open, recipe-book craft (manual grid fill + shift-click
  auto) and stonecutter selection by recipe.
- Block tick engine wired: scheduled/neighbour/random ticks,
  fluids, fire spread, gravity blocks, crop/plant growth,
  support checks, ice/snow, note blocks, daylight detectors,
  crafter firing. Redstone engine wired: wire power graph,
  torches, repeaters, comparators (incl. container fullness),
  pistons/sticky pistons, observers, pressure plates, tripwire,
  target, lever/button both edges. Dispenser/dropper/TNT/note
  effects execute from engine events.
- Structures come alive: village/structure records materialise
  once (persisted) — villagers with profession/home/workstation/
  bell, POI registry (beds/job sites/bells with claims), loot
  tables/seeds, live mob spawners with vanilla activation, bed/
  banner block entities; alive structure mobs persist across
  restarts. Generated block entities are scanned per chunk.
- Mobs: death animation (corpse ~20 ticks before removal, never
  AddActor'd fresh), health attribute sync on hurt/death,
  villager trade UI (UpdateTrade) with offer execution, mount
  marker routed to riding.
- Player survival: unified tick (hunger/starve/regen, effects
  cadence, drowning, suffocation, freeze, void, contact damage),
  fall damage from authoritative position, hurt i-frames, shield
  raise delay + frontal arc + durability, full death drops
  (armor/offhand/cursor/grid, Curse of Vanishing, XP orbs),
  respawn reset, real sleeping with playersSleepingPercentage
  night skip, occupied-bed and monster checks.
- Mining: Efficiency, Haste/Fatigue, water/airborne multipliers,
  Silk Touch/Fortune drops, ore XP.
- Join packet staggering from 0.6.5 preserved unchanged.
- Known limits: generation vanilla-like, not byte-for-byte
  Mojang; falling blocks land instantly (no falling entity);
  tree growth shape is a small approximation; trade offers NBT
  and execution path need phone verification; dimension
  structure records use chunk scan + generic loot (no per-
  structure records for nether/end yet); block light not
  modelled (sky light by time of day); shulker contents keyed by
  stack id in memory (placed shulkers persist, dropped-item
  contents do not survive a server restart).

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

## v0.6.1 — Velors items subsystem wiring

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
