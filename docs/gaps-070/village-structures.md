# velors 0.7.0 — Village & structures gap list

Gap listing only (no code changed). Inspected 2026-12-15 against 0.6.5:
`src/structures.rs` (2856 lines), `src/jigsaw.rs` (831), `src/worldgen.rs`,
`src/dimensions.rs`, `src/entities.rs` (villager/raid), `src/containers.rs`,
`src/server.rs` (container open / bell / raid trigger), and the embedded
template blobs (`data/vanilla_templates.bin.b64` +
`data/dimension_templates.bin.b64`, decoded and counted directly).

Severity: **P0** = player-visible breakage EXBY already hit / village does
not function as a village. **P1** = clearly non-vanilla detail a player
notices in normal play. **P2** = fidelity/polish, rarer or subtler.

## Reference check (verified, not assumed)

- Horizon reference at `/tmp/horizon` **exists and is non-empty** (210 MB,
  82 crates). Relevant read-only sources: `crates/horizon-world/src/poi.rs`
  (470 lines, POI types/tickets/valid range), `.../src/loot.rs` (5345),
  `.../src/worldgen/structure/{jigsaw.rs 1771, template.rs 1072,
  processor.rs 2358, temple.rs, mansion.rs, monument.rs, stronghold.rs,
  mineshaft.rs, fortress.rs, end_city.rs, ocean_ruin.rs, ruined_portal.rs}`.
  Earlier conflicting reports ("clone files empty") are wrong for this copy.
- Pumpkin reference at `~/workspace/pumpkin-research/Pumpkin` also exists:
  `crates/pumpkin-world/src/generation/structure/`,
  `crates/pumpkin-world/src/poi/mod.rs`,
  `crates/pumpkin-core/src/entity/passive/villager/`.
- Both are Java-edition references: use for algorithms/pool/POI/loot
  semantics, adapt states/packets to Bedrock 1.21.50. Keep public wording
  clean (sources only at README bottom); LGPL attribution in code/NOTICE
  where adapted.

## Template inventory (measured by decoding the blobs)

- 278 templates total (236 vanilla + 42 dimension), 963 palette entries,
  210,654 blocks. Village = 134 templates: plains/desert/savanna/snowy 27
  each, taiga 25, common 1 (`village/common/well_bottom`, never placed).
- Per village type only **14 house templates** (e.g. plains: accessory,
  animal_pen, armorer, big_house_1, butcher, cartographer, fisher,
  fletcher, large_farm, library_2, masons, medium_house_2, small_farm,
  small_house_1). Vanilla pools have several variants per profession
  (small_house_2..8, medium_house_1, library_1, shepherd, tannery,
  weaponsmith, temple, stable, etc.) — villages will look repetitive and
  some professions (shepherd/leatherworker/weaponsmith/cleric in plains)
  can never appear from generation.
- Taiga has **no terminator and no lamp template** (3 `taiga_decoration_*`
  templates exist but are never placed); savanna has 1 terminator, no
  second; snowy has 3 lamp posts, no terminators listed under
  `snowy/terminators/` (streets just stop). Desert/plains have 2
  terminators each.
- Templates carry **blocks only — no block entities, no entities, no
  jigsaw blocks, no loot tables**. Counted in village templates: 166 door
  halves, 180 trapdoors, 8 fence gates, 38 bed halves (19 beds), 16
  chests + 16 barrels, 18 bells, 27 wall banners, 68 workstation blocks,
  245 farmland, 0 signs, 0 spawners. Across all templates: 118 chests,
  16 barrels, exactly 1 spawner block, 0 dispensers/droppers/hoppers,
  0 TNT, 0 tripwire, 0 shulker boxes. Every consequence below flows from
  this: anything vanilla stores in a block entity or entity list is
  currently lost at generation time.

---

## P0 — village does not function / EXBY-visible breakage

### V1. Trapdoors (and the one open door) lose `open=true` — root cause found
- Evidence: 179 of 180 village trapdoors are `open=true,powered=false`
  in the templates (vanilla decorative shutters/awnings); the single
  open jungle door pair is also `open=true,powered=false`.
- Bug: `src/structures.rs:564-572` (`java_to_bedrock_uncached`) sets
  `open_bit` from `open`, then the `powered` branch **overwrites**
  `open_bit` with `powered` (lever hack). Result: every template
  trapdoor/door/fence-gate stamps closed and flat — exactly EXBY's
  "trapdoors/doors open/wrong" report (shutters lying flat across
  windows/doorways instead of standing open).
- Fix location: `src/structures.rs` `java_to_bedrock_uncached`, powered
  branch (~line 567): only write `open_bit` from `powered` for lever
  (block name check), never for door/trapdoor/fence-gate/barrel. Add a
  regression test converting `spruce_trapdoor|facing=north,half=bottom,
  open=true,powered=false` and asserting `open_bit=1`, plus door
  upper/lower pair consistency.
- Also verify on device after fix: Bedrock trapdoor `direction`
  semantics vs Java `facing` (hinge side) — conversion currently maps
  `facing` straight to `direction` (south=0,west=1,north=2,east=3,
  `direction_of` ~line 210). If shutters hinge on the wrong side after
  the open fix, trapdoor/door need a facing flip in the same function.
  This cannot be settled from Java references; needs EXBY phone check
  or a BDS-captured state.

### V2. Villages generate with no villagers, no golem, no cats, no animals
- Structure generation is a pure block overlay
  (`build_village` `src/structures.rs:1382`, `cached_structure_chunk`,
  `apply_structures`): there is **no entity/spawn list** anywhere in the
  pipeline. Natural spawning explicitly never spawns villagers
  (`src/entities.rs:6379`). So every generated village is empty forever;
  animal pens are empty, farms untended.
- Vanilla: villagers spawn per house/bed/workstation (profession from
  the job site in their house, biome clothing variant), ~1 iron golem
  per village (Bedrock), cats, and pen animals; zombie villages (2%)
  spawn zombie villagers, cobwebs, no doors/lights.
- Fix location: new structure-entity channel beside the overlay —
  `build_village` returns spawn records (kind, pos, profession, biome
  variant, home bed, workstation) stored with the cached structure and
  materialised once when the chunk first loads (server chunk-load path),
  persisted so they do not respawn. Same channel needed by outpost
  (pillagers + captain), mansion (evoker/vindicator/allay), monument
  (guardians/elder), witch hut (witch+cat), igloo basement (villager +
  zombie villager), fortress/bastion/end city, shipwreck drowned, etc.
- Villager metadata currently sends profession variant only
  (`src/entities.rs` ~1780); biome clothing variant (plains/desert/
  savanna/taiga/snowy) is not stored or sent — desert villagers will
  wear plains clothes. Fix in `VillagerState` (`src/entities.rs:7261`)
  + metadata encoder.

### V3. No POI system: beds/workstations/bell are decorative blocks
- `VillagerState` (`src/entities.rs:7261`) has `workstation: Option<[i32;3]>`
  but **no home/bed POI, no meeting-point POI**. `home` is just the spawn
  position (`Mob.home`). Rest activity walks to spawn point, not to a
  claimed bed; villagers never sleep in beds (`occupied_bit` never set
  by a villager; no sleeping state at all in entities/server).
- Workstation claiming is a periodic 17×5×17 block scan
  (`src/entities.rs:4110-4142`): no ticket/ownership, so two villagers
  can claim the same workstation, a claimed workstation that is broken
  is never released/reassigned, profession never lost when the job site
  is destroyed (vanilla: loses profession if not locked by trading),
  and claiming ignores distance-to-village/bed. Barrels double as
  fisherman job site **and** loot container — claiming logic must not
  fight container opening.
- Bell/meeting point: town-center templates contain the bell (18 across
  village templates, 1–2 per meeting point) but nothing records the
  meeting point; Meet activity just wanders. Bell block interaction is
  classified `HandUse` (`src/items.rs` block_interact) but
  `try_hand_use_block` (`src/server.rs` ~8340) has no `bell` arm — falls
  to `_ => false`: no ring sound/animation, no villager gather, no
  raid-highlight glow of nearby raiders. Bell `toggle_bit`/attachment
  conversion also untested (bell states: attachment, direction,
  toggle_bit; Java `powered` currently feeds `toggle_bit` via the same
  powered branch as V1).
- Fix location: POI registry modelled on Horizon `poi.rs`
  (type, tickets, valid range) / Pumpkin `poi/mod.rs`: register
  bed/workstation/bell on generation + block place/break; villager
  brain claims home+job+meeting POIs; `/locate poi` currently errors
  "no villager POI system" (`src/commands.rs:3223`) — wire it once POIs
  exist.

### V4. Loot chests/barrels are empty; chests reported not opening
- All 118 template chests + 16 barrels + procedural chests (desert/
  jungle temple, mineshaft, stronghold, fortress, bastion, dungeon)
  materialise as empty containers on first open
  (`src/server.rs:3551` `do_open_container` comment admits this).
  `containers::BlockEntity.loot_table/loot_seed` exist
  (`src/containers.rs:165`) but are **never set anywhere** (grep: only
  definition + default). `/loot` has a few built-in tables
  (`src/commands.rs:3989`) not connected to structures.
- Vanilla: each structure chest rolls its loot table once on first open
  (village house type matters: cartographer map, armorer armor,
  butcher food, library book, etc.), with loot seed; barrels in
  fisherman/butcher houses likewise.
- "Chests don't open" (EXBY): container open path exists
  (`open_container`/`do_open_container`, dynamic container id 63), but
  chunk payload sends **no block-actor NBT at all**
  (`src/worldgen.rs:4084` `build_chunk_payload` ends with border-block
  count 0; no tile-entity section). Bedrock client derives chest
  pairing/lid/bed colour/sign text/banner/spawner mob from block-actor
  data; without it generated chests can render unpaired and interaction
  can silently fail or desync, and double chests in structures will not
  pair visually. Fix location: chunk payload + block-update packets
  must carry block-actor NBT for chest/barrel/bed/sign/banner/skull/
  spawner/bell/etc., sourced from `containers` store + generation
  records. Verify with EXBY whether player-placed chests open but
  generated ones do not — that splits packet bug vs block-actor bug.
- Also: chest `facing` conversion — chest states are only `direction`
  (registry: `chest|...|57` = facing_direction) while conversion writes
  generic `direction`+`facing_direction`; check the surviving state
  actually orients the lid/latch (template chests face all 4 ways).

### V5. Spawners are inert decoration
- Template spawner count = 1; procedural spawners in mineshaft
  (`src/structures.rs:1844`), stronghold portal room (1885), dungeon
  (`src/worldgen.rs:1934`), fortress (`src/dimensions.rs` ~812) are
  bare `mob_spawner` blocks. No spawner block entity, no mob type, no
  spawn logic anywhere (grep `spawner` in server/entities/containers:
  nothing). Vanilla: dungeon = zombie/skeleton/spider (weighted),
  mineshaft = cave spider, stronghold = silverfish, fortress = blaze,
  with activation range 16, delay 200–800t, cap 6 within 9×3×9, flame/
  smoke particles, spinning mob inside.
- Fix location: spawner block entity + tick in server/containers,
  mob type assigned by structure builder through the same generation
  record channel as V2/V4.

### V6. Raids exist as a state machine but cannot trigger from a real village
- Raid waves/omen/boss-bar are wired (`src/entities.rs` raid section
  ~7454+, `src/server.rs:11713` `tick_raids`), but trigger = Bad Omen
  player within 32 blocks of any villager; with V2 (no villagers) raids
  are unreachable in generated villages. Vanilla trigger is entering a
  village (POI-defined centre/radius), raid centre = meeting point,
  waves spawn at village edge with pathing to centre, villagers hide/
  ring bell, golem fights, victory/loss affects gossip/prices.
- Captain/ominous banner: outpost captains and raid captains dropping
  ominous banner + Bad Omen on kill (`src/server.rs:9529` grants omen)
  need the outpost spawn channel (V2) and banner block-entity pattern
  (V4) to be visible. Hero of the Village discounts need trade UI (V7).

### V7. Villager trading has no Bedrock trade UI
- Trades/gossip/restock logic exists (`src/entities.rs` 6890-7450) but
  interacting only prints a chat line; comment at `src/entities.rs:3223`
  admits "trade UI packet pending". No `UpdateTrade`/NPC dialog packet
  anywhere. Fix location: packets + server interact path; offers must
  include demand/gossip price modifiers already computed in entities.

---

## P1 — clearly non-vanilla village detail

### V8. Doors: hinge/open/powered + villager door use
- Door conversion writes direction/hinge/open/upper from Java props
  (after V1 fix, closed doors should be correct), but: double doors
  (two adjacent doors, e.g. library/temple) hinge pairing untested;
  villager pathing treats doors as passable (`passable_doors`,
  `src/entities.rs:5162`) without opening/closing them — villagers
  ghost through closed doors and never close them behind; zombie door
  breaking exists (~5212) but only hard difficulty check + progress
  sound/cracks missing. Vanilla villagers open/close wooden doors,
  flee indoors at night/danger and stay in.
- Fence gates (8 in templates): same V1 overwrite; `in_wall_bit`
  conversion exists; animal-pen gates must stay closed or pen animals
  (once V2 lands) escape.

### V9. Beds: colour, head/foot, occupancy, respawn
- Bed colour is lost: Java `white_bed` etc. map to single Bedrock `bed`
  (`java_name_map` colour loop) and colour lives in block-actor NBT,
  which is never sent (V4) — all village beds render default colour.
- `head_piece_bit`/`occupied_bit`/direction conversion exists
  (~579-584) but player sleep ignores occupancy
  (`bed_use(dim, is_night, false, monsters)` hardcodes `occupied=false`,
  `src/server.rs` try_hand_block Bed arm), no sleep animation/pose, no
  "bed obstructed/missing" respawn checks, instant time skip instead
  of vanilla sleep transition. Villagers never claim/sleep (V3), so
  beds never show occupied and golem/breeding bed-count rules cannot
  work.

### V10. Farms: crops frozen, farmland never dries, no farmer work
- Template farms stamp wheat age 0–7 (104 at age 7, 87 at age 0),
  farmland moisture 7 (245) / 0 (7), pumpkin stems age 7, hay bales.
  There is **no random-tick crop growth / farmland moisture system**
  (grep: only gamerule plumbing) — crops never grow, farmland never
  dries or reverts, moisture-0 farmland in desert farms stays wrong.
  Carrots/potatoes/beetroot/melons are absent from village templates
  counted (wheat/pumpkin only) vs vanilla biome farm mixes.
- Farmer villager: no harvest/plant/compost behaviour, no food sharing/
  breeding willingness from inventory beyond a `food_level` counter.
  Fix location: random-tick in server tick + farmer goals in entities.

### V11. Paths, lamps, meeting-point dressing
- Streets are gravity-projected per column clamped ±3
  (`terrain_gravity`, `src/structures.rs:1111`) with `skip_air`: on
  slopes paths step/bury/float at clamp edges, path blocks do not
  connect/flatten like vanilla terrain-matching + beardifier; houses
  use a cobblestone/sandstone pad ring (`terrain_pad` ~1080) that
  visibly differs from vanilla (grass/dirt blend, path to door). Door
  step: pad ring fills to `base_y` but street column delta can put the
  path 1–3 blocks off the door threshold — houses reachable only by
  jumping in some terrain. Needs slope test villages on EXBY's seed.
- Lamps: placed at street-piece corner (`bbox.0+1,bbox.1+1`) with 35%
  chance per street piece (`src/structures.rs:1453-1472`), random
  rotation, `skip_air`, no check the spot is path edge / not inside a
  house footprint overlap / not in water beyond sea-level check. Taiga
  villages get **no lamps at all** (no lamp template; decorations
  unused). Vanilla lamps are part of street/terminator templates at
  designed spots. Lamp light itself is client-side, but server
  `light_level` approximation (`src/entities.rs:6318`) must count
  lanterns/torches or night spawns happen inside lit villages.
- `village/common/well_bottom` never placed under meeting-point wells;
  fountain water is static template water (no flow/spread checks —
  check water does not leak/flood when street gravity shifts columns).

### V12. Village assembly shape vs vanilla pools
- Connectors are synthesised edge-centres (`village_pools`
  `src/structures.rs:1273`): every street offers houses on both long
  sides, crossroads on all sides, houses attach only via door side
  (door centroid heuristic `template_door_dir` ~1231 — multi-door
  buildings like library/temple/butcher can front the wrong way).
  Vanilla jigsaw connectors are at designed positions/heights with
  `building_entrance`/`street` names and terminator fallback; current
  villages can be denser/more grid-like, houses can attach at street
  ends facing sideways, and depth-6/max-48-pieces cap
  (`build_village` AssemblyConfig) truncates large villages abruptly
  (streets ending without terminator where taiga/snowy lack them).
- Weights are guessed (street 10/crossroad 4/turn 2; small/medium 10,
  farm/pen 6, big 3, other 5) vs vanilla pool weights — profession
  building frequency (library/armorer/etc.) will skew.
- No zombie-village variant, no village name, village type from centre
  biome only (`village_type` ~1220): savanna-plateau/meadow/sunflower
  fall through to plains templates even when predicate allowed them;
  a village straddling biome border keeps centre type (vanilla too,
  but predicate uses centre column only — villages can generate mostly
  in water/forest if centre column passes; `min_base_y` only rejects
  pieces below sea level, not a centre on a 1-block shore).

### V13. Workstation/profession detail
- 68 workstation blocks in templates but only composter/barrel/
  cartography/fletching/stonecutter/blast-furnace/lectern/loom/smoker
  counted — brewing stand, cauldron, smithing table, grindstone are
  missing from the embedded set (cleric/leatherworker/toolsmith/
  weaponsmith houses absent or workstation-less), matching the
  14-house limit in the inventory above.
- Profession block states: lectern `has_book` dropped (no book),
  blast furnace/smoker `lit` handled by name swap, composter `level=0`
  always (vanilla farms sometimes pre-filled), barrel facing down/side
  in butcher/fisherman houses must survive conversion (barrel states:
  facing_direction + open_bit — same powered/open overwrite family).
- Restock requires reaching job site (currently time-based restock in
  Work activity regardless of distance/blocked path); work sounds exist
  but no work animation/particles; nitwit/unemployed/baby behaviour
  (play, follow, jump on beds) is wander-only.

### V14. Golem, cats, breeding, gossip consequences
- Iron golem only via panic-summon hack (≥3 villagers, 2% roll,
  `src/entities.rs` ~3994): vanilla Bedrock villages generate with a
  golem and villagers summon replacements based on bed/workstation
  counts + gossip, with spawn-position validity checks. Golem flower
  offering to villagers, crack stages/repair with iron ingot (partial:
  heal on interact exists ~3266), village-bound wandering radius — all
  missing or partial.
- Cats: no village cat spawning (black cat at witch hut / village cats
  per bed count), no morning gift. Breeding: food/willingness/bed
  surplus rules not tied to POIs (V3); baby villager growth/profession
  inheritance absent. Gossip exists but price effect needs trade UI
  (V7); villager anger/happy particles and reputation decay visibility
  untested on device.

---

## P1/P2 — other structures

### S1. Desert temple (procedural, `build_desert_temple` ~1475)
Hand-built pyramid, not the vanilla template: no chiseled-sandstone
floor pattern/ankh, towers simplified, treasure room 5×5 with 1 TNT +
4 empty chests (vanilla 9 TNT under pressure plate), **no stone
pressure plate trap** — stepping on the blue terracotta does nothing.
Fix: template or faithful rebuild + loot (V4) + pressure-plate→TNT
redstone (plate currently classified Redstone but no entity-step
trigger for generated plates — verify).

### S2. Jungle temple (procedural, ~1524)
Box rooms, 1 chest + 2 empty dispensers: no tripwire traps, no lever
puzzle/combination lock, no second chest, no arrows in dispensers, no
redstone wiring. Templates contain 0 tripwire/dispenser blocks, so this
needs procedural trap logic + dispenser contents via V4 channel.

### S3. Pillager outpost (~1556)
Watchtower + 2–4 random features at ±10–18: no pillager/captain spawns
(V2), cage features empty (no iron golem/allay in cage), chest loot
empty, banner pattern missing (V4), features can land in water/on
cliffs (only `fy > SEA_LEVEL` check, no pad/foundation for features).

### S4. Woodland mansion (~1586)
Entrance + random 1x1 rooms on a grid + wings + roof slabs: vanilla
mansion is a room-graph (1x1/1x2/2x2, secret rooms, staircase, carpet
corridors, third floor). Current: 18% rooms skipped leaving holes,
corridor only centre column, roof_front offset `rz+4` unrotated (wrong
for rot≠0), no evoker/vindicator/allay spawns, no loot chests filled,
no dark-oak door/trapdoor detail check. Largest structure fidelity gap
after village.

### S5. Ocean monument (~1646)
Scaled-down procedural box (~37 wide vs vanilla 58): no wings/entrance
tunnel, no elder guardians (3) / guardians, sponge room = 1 sponge
block (vanilla 1–2 sponge rooms), gold-block core room missing (1 sea
lantern + sponge instead), no prismarine stairs/slab detail, mining
fatigue aura absent. Monument predicate/placement triangular spread OK.

### S6. Ocean ruin / shipwreck / igloo / ruined portal (template, ~1679-1811)
Templates stamp but: ruin chest loot empty + no drowned spawns;
shipwreck 3 chests (supply/treasure/map) empty, no buried-treasure map
item exists in loot; igloo basement villager/zombie-villager + brewing
stand contents (weakness potion) + golden apple chest missing, ladder/
trapdoor alignment under rotation untested; ruined portal chest loot,
gold blocks, crying obsidian, lava/fire, netherrack spread processors
(Gravity/SeaLevelCap processors declared in jigsaw but `process_block_name`
only implements mossify/block-age — gravity fall for portal/ruin blocks
never applied).

### S7. Mineshaft / stronghold / dungeon (procedural)
- Mineshaft (~1812): 3 straight corridors from origin, always oak,
  rails every block, chest at corridor end empty, spawner inert (V5),
  no branches/crossings/staircases, no mesa variant (dark oak, surface
  exposure), no cave-spider spawner room with cobwebs density, Y range
  −30..30 uniform vs vanilla distribution, region approximation
  (8×8 @23%) vs per-chunk 0.4% — density clustering wrong.
- Stronghold (~1849): 40-long corridor + library-ish rooms + portal
  room: no room graph (prison/storage/fountain/altar), end portal
  frames have no eyes ever (vanilla 0–12, ~10% each), silverfish
  spawner inert, chest loot empty, no infested stone bricks, library
  bookshelves single row, portal activation (placing eyes → End
  portal) untested.
- Dungeon (`worldgen.rs:1914`): fixed 7×7×5, 2% per chunk at any Y
  −45..35 (vanilla: attempts per chunk, needs air openings in walls —
  currently generates sealed inside solid rock / floating in caves
  equally), 1 chest (vanilla 1–2), spawner mob type absent.

### S8. Ancient city / trail ruins / fossil (~1890-2050)
- Ancient city: carved cylinder cavern + jigsaw pieces; no warden
  summoning from sculk shriekers (shrieker/sensor interaction, darkness
  effect), chest loot empty (swift sneak / echo shard / disc fragments
  impossible), no sculk spread/catalyst behaviour, city centre portal
  frame loot/secret room missing, pieces lifted +2 except centre
  (alignment hack — verify floors/doors line up).
- Trail ruins: buried jigsaw + mossify/block-age processors; suspicious
  gravel/sand brushing exists as item interaction but generated
  suspicious blocks carry no loot (archaeology impossible), no
  decorated-pot loot, pieces sunk by height−lift heuristic can bury
  chests/doors fully.
- Fossil: template at Y −8..40 in desert/swamp; vanilla fossil also
  has coal-ore variant underground and diamond-ore replacement chance;
  no such processor.

### S9. Nether/end structures (`src/dimensions.rs`)
- Fortress (~739): procedural cross, spawner inert, chests empty,
  nether-wart farm unharvestable detail, no blaze/wither-skeleton
  structure spawns (natural spawn table may cover), no lava-well/
  staircase/balcony room variety.
- Bastion (~851): template jigsaw but piglin/brute/hoglin spawns
  absent, treasure chest + gold blocks hand-placed at fixed offset
  (can float/overlap pieces), magma cube spawner in treasure variant
  absent, loot empty.
- End city (~943): jigsaw towers + ship; no shulkers, elytra item frame
  (item frames are entities — template has none), ender chest/loot
  empty, dragon head on ship prow missing, levitation detail OK.
- End main island: pillars without end crystals (comment admits),
  gateway/portal detail partial — dragon fight consequences belong to
  mob/combat list, noted here for structure completeness.
- Missing entirely: **trial chambers** (1.21 structure — vaults, trial
  spawners, ominous variants; registry has trial_spawner/vault states
  but no templates/builder), **buried treasure** (no builder, no map),
  desert well, bonus chest. Trial chambers are the biggest wholly
  absent 1.21.50 structure.

### S10. Generation/placement detail (all structures)
- Placement uses Java random-spread salts/spacing (`STRUCTURES` table
  ~2070); Bedrock placement differs internally — spacing/frequency feel
  right, exact seed positions will not match Bedrock vanilla. Accept
  or document; do not claim seed-parity.
- Structure bounds hard-clipped at origin ±80 (`cached_structure_chunk`)
  and radius table: village/ancient-city pieces at exactly 80 can clip;
  mansion wings at ±20 + room grid can exceed radius 44 reach check in
  `apply_structures`, causing missing slices in far chunks (verify
  radius ≥ actual footprint per structure).
- Overlap between different structures (village + outpost exclusion
  exists; village + ruined portal/mineshaft/dungeon, temple + village)
  has no arbitration — later overlay wins per block, can slice houses.
- Terrain adaptation: only village houses/streets get pad/gravity;
  temple/outpost/mansion/igloo/witch-hut use foundation-perimeter or
  nothing — floating/buried on slopes, witch hut fixed at sea+2
  regardless of swamp terrain, monument fixed Y.
- Processors: mossify/block-age applied by position hash
  (`place_template` ~1185) but replacement drops block states
  (`runtime_id(processed, &[])`) — mossy stairs/walls lose facing/half.
  Gravity/SeaLevelCap processors declared, never implemented.
- Waterlogging: template `waterlogged=true` (8 village blocks, more in
  ruins/shipwreck) is dropped — Bedrock second liquid layer never set;
  fences/stairs in fountains/wells render dry inside water. Fix in
  conversion + chunk encoding (liquid layer) or accept visual gap.
- Signs/banners/skulls: 27 village wall banners lose pattern/colour
  (block-actor, V4); mansion/end-city skulls, outpost banners same.
  Flower pots lose plant (potted_* → flower_pot), item frames/armor
  stands in templates are entities and absent entirely.
- Persistence: generated structure blocks are regenerated from seed +
  edits overlay; loot/POI/spawn records (V2/V4) must persist or chests
  refill and villagers duplicate on relog/restart. Block entities do
  persist (server snapshot ~1370/1720) — generation records must join
  that snapshot.

## Suggested 0.7.0 order (details first, as EXBY asked)

1. V1 open_bit fix + door/trapdoor/gate/barrel conversion tests (tiny,
   immediately visible on his phone).
2. V4 block-actor NBT in chunk/update packets + loot-table assignment
   on generation, roll on first open (chests open + contain loot).
3. V2 structure spawn records + village villagers/golem/cats with
   profession + biome variant; outpost/mansion/monument spawns reuse it.
4. V3 POI registry (bed/job/bell) + sleep/meet/bell-ring; V7 trade UI.
5. V5 spawners, V6 raid trigger on village POI centre.
6. V10 random-tick crops/farmland, V11 lamp/path fixes, V8 villager
   door use.
7. S1–S9 structure-by-structure fidelity, trial chambers last (largest).
