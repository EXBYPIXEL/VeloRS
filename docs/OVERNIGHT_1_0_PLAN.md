# velors — Overnight plan to a stable 1.0.0

Written 2026-12-15 (Asia/Tehran), planning/research only — no code changed
by this document. Baseline: **0.6.5** (`Cargo.toml`), Bedrock **1.21.50 /
protocol 766**, RakNet 11, UDP 19132, offline login. Gap sources:
`docs/gaps-070/{containers-crafting,items-redstone,mob-ai,player-survival,
village-structures}.md`, `docs/VANILLA_GAPS.md`, `docs/GENERATION.md`,
`docs/PLUGIN_API_DESIGN.md`, `RELEASE_NOTES.md` / `CHANGELOG.md`.

## 0. Honest framing (read first)

- "Complete vanilla by morning" is the **aim**, not a promise anyone can
  verify while EXBY sleeps. The gap docs list five P0 clusters (block-entity
  data, block-tick engine, player vitals, mob death/presentation + trade UI,
  village population/POI) plus redstone graph, generation fidelity and the
  plugin API. That is multiple phone-test cycles of work, not one night of
  unverified merges.
- So the overnight target is: **land every P0 in dependency order, keep the
  build green and joinable after each step, ship candidate APKs to Telegram,
  and call it 1.0.0 only when the release gate in §9 passes.** A version
  number is not a feature. If the gate fails, the morning build is
  `0.7.0-rc`/`0.9.x` with an honest list of what remains — never a relabelled
  1.0.0.
- **Release rule stands:** EXBY's blanket overnight approval covers working,
  building and sending test APKs via Telegram. It does **not** lift his
  standing rule "no GitHub push/release until I confirm it is correct"
  (the one-version lift was spent on 0.6.5). 1.0.0 is pushed/released only
  after his phone test passes, or if he explicitly lifts the rule again.
- Nothing is "fixed/vanilla/complete" from internal tests alone. Every claim
  below is labelled candidate until a real 1.21.50 client (EXBY's Xiaomi
  12T Pro, player Zuri) verifies it.

## 1. References — verified on disk / web, and what may be taken

| Reference | Location / source | Licence | Use |
|---|---|---|---|
| Horizon (horizon-rust) | `/tmp/horizon` (crates incl. `horizon-world`, `horizon-items`, `horizon-gameplay`, `horizon-mod-*`) | LGPL-3.0-or-later (verified `LICENSE`) | **Adapt code with attribution** (file header + `NOTICE.md`), re-checked against Bedrock semantics. Java values/timings are not Bedrock values. |
| Pumpkin | `~/workspace/pumpkin-research/Pumpkin` | GPL-3.0 (verified `LICENSE`) | Architecture/behaviour reading only. **No copied code** (would force GPL on velors). |
| PaperMC | `~/workspace/paper-research` (shallow clone made for this plan) | Inherited upstream licences (`LICENSE.md`) | Behaviour/API-shape reference only (events, scheduler, permissions). **No Mojang code, no copied Paper code.** Do not build/run it as part of velors work. |
| PocketMine-MP | web research (below) | check per-file before any reuse | Bedrock incumbent: packet-handler stages (session → login → resource packs → pre-spawn → in-game), cancellable priority events, plugin lifecycle `onLoad`/`onEnable`, 20 TPS main loop + async workers. Shape reference for plugin API, not a code source. |
| Bedrock protocol 766 | gophertunnel v1.43.0 in `tools/gopath` (already the container audit's reference); web: Endstone bedrock-protocol table (766 = 1.21.50–1.21.51), minecraft.wiki protocol/packets pages, Mojang's published protocol docs | docs | Packet IDs/fields/framing. Note Mojang's public docs track the *latest* protocol, not 766 — always cross-check a field against gophertunnel 766 before wiring. |

Web sources consulted for this plan (verbatim):
- https://github.com/EndstoneMC/bedrock-protocol (protocol table: 766 → 1.21.50–1.21.51)
- https://minecraft.wiki/w/Bedrock_Edition_protocol and https://minecraft.wiki/w/Bedrock_Edition_protocol/Packets
- https://mojang.github.io/bedrock-protocol-docs/1.26.60/ (latest-protocol docs; use for shape, not 766 fields)
- https://pkg.go.dev/github.com/sandertv/gophertunnel/minecraft/protocol/packet
- https://deepwiki.com/NetherGamesMC/PocketMine-MP/1-pocketmine-mp-overview and https://deepwiki.com/nethergamesmc/pocketmine-mp/6.2-events-and-apis

Bedrock-vs-Java traps to check per system (never inherit from Horizon/Paper):
no quasi-connectivity, Bedrock redstone update order, button/plate timings,
potion durations/aux values, trident/loyalty, boat controls, no Java attack
cooldown (but a swing-rate floor), fatal poison + darkness effect IDs,
shield arc/offhand rules.

## 2. Packet rules — the black-screen lesson (non-negotiable)

Root cause history: 0.6.1–0.6.4 black-screened on EXBY's phone (fly buttons,
no joystick/hotbar) while 0.5.1 was fine. Isolation tests A–E proved the
packets themselves were not corrupt — the **simultaneous join burst** was.
Test E (heavy packets staggered after spawn) passed on his phone; 0.6.5 made
it permanent. Rules for all overnight work:

1. **Heavy join packets are staggered after `PLAYER_SPAWN`, ~3 s apart:**
   `AvailableCommands` (~94 KB), `CreativeContent`, `PlayerList`/skin,
   `CraftingData` (~115 KB), skin resend, `UpdateSoftEnum`. Never re-bundle
   them into the pre-spawn burst, however "correct" it looks vs BDS.
2. **Pre-spawn burst stays minimal:** login/status, resource packs, start
   game, abilities/adventure/metadata/attributes (byte-identical to the
   known-good 0.5.1 — do not touch without a byte diff), spawn-area chunks,
   then `PLAYER_SPAWN`. Creative menu/recipes/commands appearing a few
   seconds after joining is accepted, documented behaviour.
3. **Chunk streaming must not block tick/join:** spawn-area pre-generation in
   a background warmup thread (0.6.4), streaming budget per tick, generation
   off the session path. A slow chunk must degrade to late terrain, never to
   a black screen.
4. **New large payloads join the stagger queue**, they don't get a new burst:
   e.g. potion recipes added to `CraftingData`, trade UI data, plugin-registered
   commands/enums. Measure each heavy packet's size; log it at join.
5. **Container rule (new P0):** `ContainerOpen` is silently ignored by the
   client unless the position points at a real client-side block entity.
   Always send `BlockActorData` (0x38) — in the chunk payload tail, on
   placement, and defensively before `ContainerOpen`. Same for signs, beds,
   beacons, lecterns, jukeboxes, campfires, shulkers.
6. **Auth-input tail must never drop an interaction:** accept/skip block
   actions 25/28/29 (`ACTION_INTERACT_BLOCK`, `ACTION_START_ITEM_USE_ON`, …)
   instead of erroring out the whole tail; route 25 to `interact_block` as
   fallback. Log "interact received / open sent" so phone tests are
   diagnosable from the in-app log.
7. **Per-sub-container sync:** one `InventoryContent`/`InventorySlot` per
   named sub-container (furnace ingredient 25 / fuel 24 / result 26, etc.),
   not one packet with all slots under one name. Dynamic containers use
   `StorageItem`/dynamic IDs correctly; player sync container IDs verified
   against gophertunnel 766.
8. **Framing basics (766):** VarInt-length-prefixed packets in batches,
   header = packet ID (bits 0–9) + sender/target sub-client IDs, compression
   per Network Settings, little-endian fixed types, ZigZag signed varints,
   UUID as two LE 64-bit halves (MSB half first). Any new packet gets a
   round-trip unit test + a gophertunnel field cross-check.
9. **Regression guard:** a join-sequence test (protocol-766 test client)
   asserting order + spacing of heavy packets and time-to-spawn; it runs
   before every candidate APK. If it fails, no APK is sent.

## 3. Prioritized checklist to 1.0.0

P0 = blocks survival play / EXBY-visible breakage. Order within each phase is
dependency order; phases are integration order (§4). File ownership is given
so parallel agents don't collide in `server.rs` (14.5k lines — the contention
point; one integrator owns it per phase, others deliver logic + tests).

### Phase A — Join, containers, persistence (the "chests don't open" fix)
- [ ] A1. `BlockActorData` packet + per-kind NBT builders (chest/double
      chest pairx/pairz, barrel, furnace burn/cook, brewing fuel, beacon,
      lectern, shulker facing/colour, sign text, bed colour, campfire,
      jukebox, enchanting table, hopper/dispenser/dropper, ender chest).
      Send in chunk payload tail (plumb container store into
      `worldgen::build_chunk_payload`), on placement, before `ContainerOpen`,
      on content/lid change. (`packets.rs`, `worldgen.rs`, `containers.rs`)
- [ ] A2. Auth-input tail: accept actions 25/28/29, route interact fallback,
      join/interact/open logging. (`packets.rs`, `server.rs`)
- [ ] A3. Per-sub-container `InventoryContent`/`Slot` sync for furnace,
      brewing, anvil, smithing, grindstone, stonecutter, cartography, loom,
      enchanting; fix player sync IDs; `StorageItem` for dynamic containers.
- [ ] A4. Slot validation table per container; auto-close on distance;
      recipe-book `craft_recipe`/auto handling; shulker contents preserved
      on break/place; ender chest keyed by UUID.
- [ ] A5. Persistence v2: player state save/load (position, dimension,
      health, hunger/saturation, XP, inventory+armor+offhand, spawnpoint,
      gamemode, effects) — today disconnect/restart = total reset (P0-9);
      container pairing/facing/side data; world snapshot round-trip test.
- [ ] A6. Loot tables assigned at structure generation, rolled on first
      open (village/structure chests currently empty).

### Phase B — Block-tick engine + world mechanics (unblocks half the list)
- [ ] B1. `src/block_tick.rs` engine actually wired into `tick_world`:
      scheduled-tick queue, random-tick sampler per loaded section honouring
      `randomtickspeed`, neighbour-update queue; `set_block_*` enqueue
      updates. Ship alone with tests before building on it.
      (Adapt Horizon `level/ticks.rs`+`tick.rs`+`update.rs`, LGPL attribution.)
- [ ] B2. Support/survival rules (`can_survive` table: torch, rail, crop,
      sign, carpet, scaffolding…) + placement facing for
      piston/observer/dispenser/dropper/hopper/rail-curve + waterlogging.
- [ ] B3. Fluids (water/lava flow, Bedrock rules), fire spread/burnout
      (`dofiretick`), gravity blocks (sand/gravel/anvil…), random-tick
      growth: crops, saplings, leaves decay, farmland hydrate/dry,
      ice/snow melt/form, copper oxidation, beehive, amethyst.
- [ ] B4. Open-state fidelity: trapdoors/doors keep `open=true` from
      templates (village V1 root cause), door hinge/open/powered states.

### Phase C — Player survival core
- [ ] C1. Tick-based vitals (`tick_environment`/`tick_vitals`): fall
      tracking that survives idle/MovePlayer paths (P0-1), air/drowning
      (300t, bubbles, Respiration/Water Breathing/Conduit/Turtle Helmet),
      suffocation (1 dmg/10t Bedrock), void (4/10t below dimension floor),
      contact damage table (lava 4/10t + burn, cactus, magma, campfire,
      berry bush, wither rose, powder-snow freeze).
- [ ] C2. Damage pipeline: one cause taxonomy shared by `entities.rs` and
      `server.rs` (fixes shield-vs-mob-melee P0-5 and EPF mislabels),
      hurt invulnerability frames (10t, excess-only), armor applicability +
      durability per cause, shield arc/offhand + axe-disable, knockback
      resistance, swing-rate floor + full crit conditions, mace smash.
- [ ] C3. Death/respawn/sleep: drop armor/offhand/cursor/crafting grid,
      XP orbs `min(7×level,100)`, Curse of Vanishing, respawn point/bed
      rules (occupied, monsters nearby, Nether/End explosion), night skip.
- [ ] C4. Hunger/exhaustion/difficulty correctness; movement media
      (water/lava/climb/web/soul/honey/slime + Depth Strider etc.);
      elytra durability/metadata.
- [ ] C5. Effects completion: haste/fatigue break speed, invisibility
      metadata, blindness sprint/crit block, slow falling, dolphin's grace,
      fatal poison; refresh keeps stronger/longer; milk/honey send
      MobEffect-remove packets; absorption attribute = actual pool;
      health-boost expiry clamps health. Mending on XP pickup, Thorns,
      ender-pearl cooldown/endermite/depenetration, chorus safe landing.

### Phase D — Items, weapons, redstone
- [ ] D1. Mining truth: Efficiency, Silk Touch/Fortune, haste/fatigue/
      underwater/on-ground break speed, ore XP, block loot tables.
- [ ] D2. Weapons/use items: crossbow load/multishot/piercing, bow
      tipped/punch/flame, trident loyalty/channeling/riptide, spyglass,
      fishing loot/XP, potion `CraftingData` recipes (aux values verified
      vs gophertunnel), goat horn, ominous bottle, empty map, bundle depth.
- [ ] D3. Redstone graph on the Phase-B engine: wire power/shapes/decay,
      torch, lever/button/pressure-plate pulses (Bedrock timings), repeater
      delay, comparator compare/subtract, lamp/door/trapdoor/rail/hopper-lock,
      dispenser/dropper edge firing, TNT priming (80t fuse exists).
      **No quasi-connectivity** (Java-only).
- [ ] D4. Piston/observer (push/pull, sticky, block-entity limits), then
      note block, daylight detector, tripwire, target, sculk sensor/
      shrieker, crafter. (Horizon `redstone.rs`/`pistons.rs` as adapted
      reference; Bedrock update order.)
- [ ] D5. Entities-place depth: armor-stand equip/pose, rail connection +
      cart variants, boat variants/controls (Bedrock), portal entity travel
      + linking registry (Nether/End), beacon/lectern/jukebox/crafter
      execution, sounds/animations (lid, door, button), banner/map/trims
      persistence.

### Phase E — Mobs, village, structures
- [ ] E1. Death/hurt presentation (EXBY-visible): corpse state, health sync,
      deduped hurt, death particles/sound, drops/XP. Small, phone-verifiable.
- [ ] E2. Villager trade UI packet + `execute_trade` wiring; visible-state
      metadata pack. (Trade UI was the stated 0.6.5 limit.)
- [ ] E3. Goal-selector/Brain refactor family by family (passive animals,
      zombie/skeleton first; villager/piglin/warden brain), replacing the
      archetype veneer; A* width-aware pathfinding already present — verify
      hazard/door/water behaviour per family.
- [ ] E4. Village population: structure spawn records → villagers (profession
      + biome variant), iron golem, cats, animals; POI registry
      (bed/job-site/bell) with sleep/meet/bell-ring; farmer work, door use,
      gossip/breeding consequences; raid trigger on village POI centre.
- [ ] E5. Spawners live (delay, cap, range, spawn data); natural spawning
      cadence/caps/despawn/equipment per biome+light; owner/tame/ride
      system; conversions (zombie villager, drowned, husk, piglin→zombified…);
      patrols/wandering trader; mob persistence across restart.
- [ ] E6. Structure fidelity S1–S9 (desert/jungle temple, outpost, mansion,
      monument, ruin/shipwreck/igloo/ruined portal, mineshaft/stronghold/
      dungeon, ancient city/trail ruins/fossil, nether/end structures),
      trial chambers + buried treasure last (largest/missing).

### Phase F — Generation fidelity (parallel track, genlab)
- [ ] F1. Keep the BDS black-box tuning loop running as its own track
      (`~/workspace/velors-genlab`); new builds ship meanwhile, improvements
      land when multi-seed validated. Current honest numbers (0.6.0/0.6.1
      reports): biome match 95.0–96.8%, height MAE 1.30–3.36, origin biome
      still mismatched on seed 20261214 — **not** byte-for-byte Mojang.
- [ ] F2. Biggest known approximations, in order: aquifer system (today
      hash-cell pockets + lava below y=-54), vanilla material-rule surface
      (today per-biome profile), beardifier/terrain adaptation for
      structures, decoration seeding (today PyRandom salts — feature
      positions never match BDS), large copper/iron veins, nether/end
      density+climate (today own Perlin FBM), structure origin spacing for
      nether/end.
- [ ] F3. Seed rules stay: empty `level-seed` = random per new world
      (persisted), manual = pinned. Every generation change validated on
      held-out seeds, numbers reported with provenance (which seeds, pre/post).

### Phase G — Plugin API (design exists; implement in slices)
Design: `docs/PLUGIN_API_DESIGN.md` (WASM Component Model/WIT primary,
subprocess JSON-RPC secondary for Python/PHP/Go on desktop, native cdylib
trusted escape hatch). 1.0.0 scope = a **stable, documented v1 surface**,
not every transport perfected:
- [ ] G1. Core: manifest `velors-plugin.toml`, lifecycle load/enable/disable,
      handles-not-objects, cancellable events with priorities (PocketMine/
      Paper shape), commands (registered into `AvailableCommands` — via the
      stagger queue, §2.4), scheduler (tick/async), two-layer permissions,
      per-plugin config/data dirs, event deadline + memory caps.
- [ ] G2. Host API v1 grouped: server/world/block/entity/player/inventory/
      chat/scoreboard/forms. Intent in a few lines; heavy systems possible;
      event dispatch off the hot path (no plugin code inside chunk gen or
      packet encode).
- [ ] G3. Transports: WASM/WIT on all platforms incl. Android; subprocess
      JSON-RPC desktop-only (documented as such); native cdylib trusted-only
      with explicit warning. Example plugins in Rust/Python/PHP/Go from
      `docs/tutorials/` must actually run — tutorial = test.
- [ ] G4. Freeze API v1: semver promise, `api_version` in manifest, breaking
      changes only on major. Plugin crash/timeout never takes the tick down.

### Phase H — Performance & robustness
- [ ] H1. Budgets (measure, don't assert): 20 TPS with 1 player + village +
      mob caps on the phone; join time-to-spawn and time-to-heavy-packets;
      chunk gen ms/chunk (desktop reference: 137 chunks in 0.59 s in 0.6.4);
      memory ceiling on Android. Profile before optimising; rayon/DashMap/
      flume already in tree — keep generation/pathfinding off the tick thread.
- [ ] H2. Soak: 2+ players, dimension travel, container spam, redstone clock,
      plugin event storm — no panic (`panic=abort` in release: a panic is a
      crash), no unbounded queues, autosave under load.
- [ ] H3. Fuzz/robustness: malformed packets, auth-input tails, inventory
      transactions (dupe checks), oversized batches. Reject, log, stay up.

## 4. Integration order (overnight sequence)

1. **A1+A2 first, alone** — chests opening is the single most visible fix and
   validates the packet rules. Candidate APK → Telegram.
2. **B1 alone** (block-tick engine + tests), then B2–B4. Everything in D/E
   depends on it; merging it together with redstone hides regressions.
3. **C1+C2** (vitals + damage pipeline) — survival stops being fake.
   Then A3–A6 and C3–C5 in parallel (different files; one `server.rs`
   integrator).
4. **D1–D3**, then D4–D5. Redstone only after B is phone-verified.
5. **E1+E2** early in parallel (small, visible), E3–E6 after B/C land.
6. **F** continuously in genlab; merge only multi-seed-validated wins.
7. **G1–G3** after gameplay events exist to hook (events must wrap real
   systems, not stubs); G4 freeze last.
8. **H** throughout; final soak + test matrix (§5) before any 1.0.0 label.

Merge discipline: one phase = one candidate build = one Telegram APK with a
short Persian changelog + exact phone checks requested. Never stack two
unverified P0 phases into one APK — if it breaks, nobody knows which phase
did it (the 0.6.0 lesson: shipped APK didn't even contain the claimed code —
verify the native library version/features inside the APK before sending).

## 5. Test matrix

| Layer | Android (APK, Xiaomi 12T Pro) | Linux (binary) | Windows (exe) |
|---|---|---|---|
| Build | arm64 APK, fresh `libpocketrust.so` verified inside (version string + feature check), live in-app log | release binary, `cargo test` green (212 tests at 0.6.5 — count must only grow) | mingw PE32+ x86-64 exe, version verified inside; **never upload a stale exe** (delete before build; zig-cc `___chkstk_ms` issue — Windows uses simple console, no rustyline) |
| Join | Cold join, warm join, rejoin after restart: no black screen, joystick/hotbar present, heavy packets arrive staggered, skin loads without pause-menu | Protocol-766 test client: spawn/chat/`/list`, join-order assertion (§2.9) | Same test client against exe; console commands |
| Gameplay (phone, real client) | Chest/barrel/furnace open + loot; fall/drown/lava damage; village has villagers + trade UI; mob death animation; redstone lever→wire→lamp/dispenser; piston; sleep/respawn; death drops | Scripted: container transactions, crafting previews, redstone graph unit tests, mob goal tests | Smoke: join, place/break, container, chat command |
| Persistence | Kill app → rejoin: inventory/position/health intact; world reload | Snapshot round-trip test | Same world folder opens |
| Perf | TPS + join time on phone, village + mob caps | Chunk-gen benchmark, tick-time histogram | Tick-time smoke |
| Plugins | WASM example plugin loads, event + command work | WASM + subprocess (Python/PHP/Go) examples | WASM + subprocess examples |

Rules: desktop-green ≠ phone-fixed. Each candidate lists what was tested
where, and the exact checks EXBY should do. Known limits are stated up
front, not discovered by him.

## 6. Version ladder

- `0.7.0` — Phases A+B (containers open, world ticks). 
- `0.8.0` — Phases C+D (survival truth, redstone).
- `0.9.0` — Phases E+G (mobs/village/trade, plugin API v1) + F merges.
- `1.0.0-rc` — feature-complete candidate, full test matrix, soak.
- `1.0.0` — only via §9 gate + EXBY confirmation. Then GitHub release
  (APK + Linux + Windows exe), README text harmonised (logo/photos/GIFs
  untouched, Horizon/Pumpkin listed only as sources at the bottom, no
  awkward wording), `velors.ir` updated.

## 7. Risks

- `server.rs` contention between parallel agents → file ownership + one
  integrator per phase (§3 header).
- Horizon code is Java semantics → Bedrock re-check per system (§1 traps);
  attribution in header + `NOTICE.md` for every adapted file.
- Pumpkin/Paper are GPL-family → reference only; a single copied block
  relicenses the project. When in doubt, rewrite from behaviour.
- Generation "exactly vanilla" may not converge overnight → ship honest
  metrics; 1.0.0 gate requires stated thresholds, not byte-identity claims
  nobody measured.
- Android perf ceiling → budgets in H1 measured on the phone, not desktop.

## 8. Morning report format (Persian, Telegram)

Per candidate and at wake-up: version, what landed (phase IDs), what was
tested where (phone/desktop/test-client), numbers with provenance, known
limits, exact phone checks requested, APK attached. No "complete/fixed/
vanilla" without the phone result that proves it.

## 9. Release gate for 1.0.0 (all must hold)

1. EXBY phone test passes: join (no black screen), containers/loot, survival
   damage set, village+trade, mob death, redstone+piston, sleep/death/
   respawn, persistence across restart.
2. Full §5 matrix green on Android/Linux/Windows; fresh artifacts verified
   inside (no stale exe/APK library).
3. `cargo test` green; join-order regression test green; soak (H2) clean.
4. Plugin API v1 frozen + example plugins run on desktop, WASM on Android.
5. Generation metrics reported multi-seed with provenance; limits stated in
   release notes.
6. EXBY explicitly confirms → only then GitHub push/release + site update.
