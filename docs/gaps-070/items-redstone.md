# velors 0.7.0 — Items / blocks / redstone / mechanics gap list

Audit only, no code changed. Baseline: **0.6.5** (`Cargo.toml:3`),
Bedrock 1.21.50 / protocol 766. Read: `src/items.rs` (1416),
`src/gameplay.rs` (749), `src/inventory.rs` (1958), `src/containers.rs`,
`src/server.rs` interact/use/tick/vehicle/portal paths, `CHANGELOG.md`,
`docs/VANILLA_GAPS.md` (0.6.1-era; several items it calls GAP are wired
since — this file supersedes it for the topics below).
Nothing here is phone-verified; "WIRED" = code path exists, read-verified.

Severity: **P0** = core survival/redstone loop broken or absent ·
**P1** = device/item visibly wrong or dead · **P2** = vanilla detail
wrong · **P3** = polish/edge.

References (verified on disk 2026-12-15):
- Horizon `/tmp/horizon` — LGPL-3.0-or-later, same licence as velors;
  adapt with attribution in file header + `NOTICE.md`. Useful:
  `crates/horizon-world/src/level/{redstone.rs,pistons.rs,piston_push.rs,
  ticks.rs,tick.rs,fluids.rs,falling.rs,growth.rs,bonemeal.rs,buckets.rs,
  rails.rs,sculk.rs,portal.rs,portal_travel.rs,survive.rs,update.rs,
  signals.rs,signal_access.rs}` + `level/tests/{redstone,pistons,
  fluid_tick}.rs`; `crates/horizon-items/src/{mining.rs,durability.rs,
  bundle.rs,firework.rs,cooldowns.rs}`; `crates/horizon-gameplay/src/
  {boats.rs,minecarts.rs,tnt.rs,trident.rs,fireworks.rs}`.
  Horizon is Java-edition semantics: values/timings must be re-checked
  against Bedrock (e.g. quasi-connectivity is Java-only — do **not**
  port it; Bedrock redstone update order differs).
- Pumpkin `~/workspace/pumpkin-research/Pumpkin` — **GPL-3.0**, not
  LGPL. Behaviour reference / architecture reading only; do not copy
  code into velors (would change licensing). Block logic under
  `crates/pumpkin-core/src/block/`.

---

## 0. The root gap: no block-tick engine (P0, blocks half this list)

`server::tick_world` (`src/server.rs:11060`) ticks players, entities,
vehicles, containers, explosions, button resets, weather, autosave —
and **nothing else**. There is no random tick, no scheduled block tick,
no neighbour-update propagation, no fluid tick, no fire tick, despite
`randomtickspeed`/`dofiretick` gamerules (`src/packets.rs:354,364`) and
config keys (`src/config.rs:135,142,253,260`) existing as dead settings.
`set_block_broadcast` (`server.rs:7299`) / `set_block_named` (`:7955`)
write + broadcast only: placing/breaking a block notifies nobody.

Consequences (each detailed below): crops/saplings never grow, leaves
never decay, fire never spreads or burns out, water/lava never flow,
sand/gravel never fall, ice/snow never melt/form, farmland never
hydrates/dries, copper never oxidises, redstone has no graph to tick.

**Fix location:** new `src/block_tick.rs` (scheduled queue + random-tick
sampler per loaded chunk section honouring `randomtickspeed`, neighbour
update queue) called from `tick_world`; `set_block_*` enqueue updates.
Adapt Horizon `level/ticks.rs` + `level/tick.rs` + `level/update.rs`
(LGPL, attribution), Bedrock timings. Everything in §5–§7 and most of
§4 depends on this; build it first, alone, with tests.

Also missing globally: **support/survival rules** — torches, rails,
crops, signs, carpets, scaffolding, etc. float when their support is
removed (only paintings/frames pop, `tick_attached_support`
`server.rs:6424`, once/sec). P1. Fix: `can_survive` table + neighbour
update (Horizon `level/survive.rs`). Placement orientation is a subset
(`placement_states`, `server.rs:~9220`: pillar/stairs/slab/cardinal/
torch); piston/observer/dispenser/dropper/hopper/rail-curve facing and
waterlogging on placement are not decoded — this alone breaks most
redstone devices visually. P0 for redstone, fix in `placement_states`
+ `interact_block` (`server.rs:8808`).

---

## 1. Tools, mining, durability

WIRED/good: hardness/tool/harvest from registry, crack timing +
airborne ×5 penalty (`break_speed` `server.rs:~7440`), tool tiers/
speeds (`held_tool_info` `:7166`, note shifted 1..6 scale vs
`items::tool_def` 0..4 — unify, P3), durability values incl. crossbow
465/brush 64/mace 500/wolf armor 64 (`inventory::max_durability`
`inventory.rs:157`), Unbreaking probability (`inventory.rs:817-855`),
damage on break/use in most paths.

| Sev | Gap | Fix location |
|---|---|---|
| P1 | **Efficiency enchant does nothing** — `gameplay::efficiency_bonus` (`gameplay.rs:480`) never called; `break_time_seconds` (`server.rs:7215`) ignores held enchants | `break_speed`/`break_time_seconds`: add `level²+1` when tool correct |
| P1 | **Silk Touch / Fortune do nothing** — admitted at `block_drops` (`server.rs:7724`); glass/ice/grass/leaves/ore-block drops, fortune ore/crop multipliers all absent | `block_drops` take held enchants; loot table per block |
| P1 | Haste / Mining Fatigue / underwater ×5 (Aqua Affinity cancels) not in break speed; only airborne | `break_speed` + player effects |
| P2 | No XP orbs from ore mining (coal/diamond/emerald/lapis/redstone/quartz…) | `break_block` (`server.rs:7548`) after drops |
| P2 | Drops are a hand subset + registry first-drop ×1 (`block_drops` end): crop age drops (wheat/seeds, beetroot, nether wart, cocoa, sweet berries), melon/pumpkin stem, tall plant, snow layer count, slab/stair, door, bed colour, sign/banner/shulker contents identity, bee nest, spawner, etc. wrong/generic; item meta/NBT (name, enchants, potion aux, bundle/shulker contents) lost on block drop (`ItemStack::new(name,count,0)`) | loot-table module; preserve block-entity stack |
| P2 | Durability: sword/hoe/shears/trident hitting blocks, axe/shovel weapon hits, shield block amount (damage ≥3 → floor(dmg)+1), armor per-hit, elytra per-second glide, fishing catch vs junk (2 vs 1), flint on TNT/campfire, brush — mostly flat `damage_held(1)` or missing; mending never repairs from XP | `damage_held` call sites; XP pickup path |
| P2 | Tool right-click: hoe (no coarse-dirt/rooted-dirt, no farmland moisture), shovel path (also campfire extinguish missing), axe strip/scrape WIRED but no waxing with honeycomb, shears only pumpkin (leaves/vine/glow-lichen/web/tripwire/bee-nest-on-block partial), brush instant-loot instead of staged archaeology + wrong loot table (`server.rs:~8780`) | `try_item_on_block` (`server.rs:8598`), `items::item_on_block` |
| P3 | Instant-break blocks still gated by `hardness>0` durability (ok) but creative/adventure edge cases, break progress reset on tool swap mid-break | `tick_block_breaking` |

## 2. Buckets, flint & steel, bone meal, bottles

WIRED: bucket fill/empty incl. fish/axolotl/tadpole, milk, bottle fill,
cauldron fill/scoop, flint ignite + portal, fire charge, bone meal on
crops/grass (`try_item_on_block`, `items.rs:352-397,724`).

| Sev | Gap | Fix location |
|---|---|---|
| P1 | **Bucket fill accepts flowing water/lava** and deletes the clicked cell regardless of level state — vanilla: source only (`liquid_depth`/level 0). Infinite-water / dupe adjacent | `items::bucket_fill` + BucketFill arm: check block state |
| P1 | Water/lava placed by bucket is a static source that never flows (§6); lava in Nether vs overworld speed, water evaporation in Nether absent | fluid tick (§0/§6); bucket placement |
| P2 | Flint & steel: no campfire/candle/TNT-via-face rules beyond TNT special-case, no soul-fire on soul soil/sand, ignites any replaceable cell incl. mid-air faces vanilla rejects, no fire on flammable-only check | `interact_block` flint arm (`server.rs:8833`) |
| P2 | Bone meal: sapling arm — `bone_meal_works` true but server only handles `growth`/`age` state or grass, so **saplings/mushrooms/kelp/bamboo/cactus/sugar cane/vine/moss/azalea/coral/flower do nothing yet return true** (meal not consumed, silent dead click); crop jump +2..5 regardless of crop (beetroot max, stem, cocoa/sweet-berry handled); grass scatter ignores biome flowers/tall grass, places on any grass in 7×7 | BoneMeal arm (`server.rs:~8650`); Horizon `level/bonemeal.rs` |
| P2 | Bottle on dragon-breath cloud, water cauldron dye/leather/banner washing, powder-snow cauldron dripstone filling — absent | `try_cauldron` (`server.rs:~8540`) |
| P3 | Milking has no cooldown/sound; fish bucket loses fish variant/name/health; axolotl variant lost | `interact_mob`, bucket stack NBT |

## 3. Weapons & use items: bow/crossbow/trident/fishing/potions/food

WIRED: bow draw curve + Infinity/Flame recorded, crossbow charge
(Quick Charge), trident throw + riptide dash, shield block + axe
disable 100t, totem, elytra glide + firework boost, wind charge,
goat horn (chat text only), ominous bottle, bundle basic, food table
complete with effects/returns/eat-times (`items::food_def`), potion
drink/splash/lingering + absorption + lingering cloud, brewing
transforms with real Bedrock aux (`containers::brew_transform`).

| Sev | Gap | Fix location |
|---|---|---|
| P1 | **Crossbow**: no Multishot (logic `items::crossbow_projectiles` unused), no Piercing, no firework-rocket loading, arrow type always plain `minecraft:arrow` (tipped/spectral in inventory/offhand ignored), charge state not stored (must release to fire; vanilla loads and keeps), fixed 9.0 damage | `release_item` (`server.rs:~9725`), `use_item_air` bow arm |
| P1 | **Bow**: Punch knockback absent, Flame marker explicitly unread by hit path (`server.rs:~9810` comment), tipped/spectral arrows not consumed/used, `arrow_damage` = `2+8·power` approximation (`items.rs:480`), no arrow pickup entity on miss/ground, crit only at full draw flag | `release_item`, projectile hit in `entities.rs` |
| P1 | **Trident**: Loyalty = drop approximation (`server.rs:9462`), Channeling absent (no lightning), Impaling bonus logic unused in melee, thrown trident not a pickupable entity with enchants, riptide damage/cooldown/rain-only check (`weather != clear` also matches thunder ok but no sky exposure), no charge-up time | trident arm `use_item_air`; Horizon `horizon-gameplay/trident.rs` |
| P1 | **Mace**: classified + damage table only; fall-smash bonus (`items::mace_fall_bonus`), fall-damage negation, Density/Breach/Wind Burst (enchant ids unknown → `None`, `gameplay.rs:264`) not wired — `grep mace server.rs` = 0 | melee path `server.rs` attack + `gameplay::melee_attack` |
| P1 | **Spyglass**: zero server handling (no zoom state); goat horn no sound/cooldown/variant; ender eye throw toward stronghold absent (only portal-frame fill) | `use_item_air` (`server.rs:9370`) |
| P2 | **Fishing**: flat 8-item equal-weight loot (`reel_fishing` `server.rs:9950`) — no fish/treasure/junk weights, Luck of the Sea / Lure do nothing, no XP, no open-water check, bite timing/splash/particles, hook entity physics, reeling entities/items | `reel_fishing` + cast arm; loot table |
| P2 | **Potions**: CraftingData potion + container-change recipes sent empty (`packets.rs:1066-1067`, client recipe book/brewing UI broken); blaze powder 1/brew instead of 20 brews (`containers.rs:395`); tipped-arrow crafting/effect on hit absent; splash self/others falloff + instant heal/harm scaling approximate; lingering cloud is server-side radius only (no client cloud entity verified); bad-omen/raid-omen, ominous trial effects partial | `packets.rs` crafting data, `containers::tick_brewing` |
| P2 | Food: suspicious stew flower effect needs NBT (logic `items::suspicious_stew_effect` unused), chorus teleport safety, honey/milk in creative, cake slice hunger/saturation + comparator, eating interrupt/movement slow, saturation cap vs hunger (`apply_food` ok) | `complete_eating` (`server.rs:9829`) |
| P2 | Shield: blocking angle/knockback/explosion/projectile rules, banner pattern, durability amount; elytra: no durability drain, collision damage, rocket flight-duration variants (boost fixed level 1, `server.rs:~9550`), firework explosion damage/stars absent | damage path, `tick_glide` (`server.rs:11208`) |
| P3 | Bundle: per-player contents, no stack NBT, dyed bundles (`*_bundle` air-use only matches plain `bundle` in server), no GUI selection; name-tag/lead/saddle/armor state in mob tags, no rider/owner physics (admitted 0.6.5) | `use_item_air` bundle arm, `interact_mob` |

## 4. Spawn eggs, armor stand, boats/minecarts/rails, entity-place

WIRED: 84 spawn eggs map + place (`gameplay::spawn_egg_entity`),
armor stand/painting/frame/end-crystal placement, chest-boat variant
kept for drop, boat buoyancy/steering, minecart rail-axis + powered
boost/brake + slope (`tick_one_vehicle` `server.rs:6843`), hopper
container transfer (`containers::tick_hopper`).

| Sev | Gap | Fix location |
|---|---|---|
| P1 | **Armor stand is a statue**: no equip/unequip armor or held item, no pose/sneak-pose cycling, no arms/baseplate/small/invisible, breaking drops, dispenser equipping. `interact_mob` (`server.rs:12721`) handles vehicle/frame/item-on-entity only | `interact_mob` armor-stand arm + mob equipment sync |
| P1 | **Rails don't connect**: placement never computes `rail_direction` from neighbours (curves/ascending), powered/detector/activator rails never change state from redstone/cart, rail support pop absent; cart curve handling picks axis by velocity (derails at junctions), no cart-cart collision/train, furnace minecart no fuel/push, TNT minecart no prime/explode, hopper minecart no pickup/transfer, chest minecart UI?, activator eject/ignite absent, detector output absent | `placement_states` + neighbour update (§0); `tick_one_vehicle`; Horizon `level/rails.rs`, `horizon-gameplay/minecarts.rs` |
| P2 | Boats: wood variant rendering (entity collapses to generic `boat`, motive only for drop), passenger mob boarding, lead towing, boat on ice speed, fall break, dispenser placement, chest-boat inventory UI | entity-place arm (`server.rs:~8920`), `tick_one_vehicle` |
| P2 | Spawn eggs: no baby variant, no spawner-block setting, no egg-on-mob = baby of same kind, dispenser egg ok but position/facing crude, egg in creative on spawner, trial-spawner/vault keys (`items::TrialKey` logic only) dead | spawn-egg arm `interact_block`; `try_hand_use_block` |
| P2 | Item frame: map display, item rotation persistence, glow frame light, frame on floor/ceiling item orientation; painting motive size-fit read-verified only | `interact_mob` frame arm |
| P3 | End crystal: beam/healing dragon, explosion on hit, respawn ritual | entities |

## 5. Redstone (the big one)

Current state, precisely: `redstone_trigger` (`server.rs:8025`) — on
lever-on or button press only, scans a 33×9×33 box for wire, BFS decay
(`items::propagate_wire`, logic-tested), and fires dispenser/dropper/
TNT adjacent to source/wire. That is all. Wire block state
(`redstone_signal`) is never written, so clients don't even see lit
wire; lever-off triggers nothing; button un-press (`pending_block_resets`)
triggers nothing; breaking/placing wire/lever/button updates nothing.

| Sev | Gap | Fix location |
|---|---|---|
| P0 | **No power model**: no strong/weak power, no powered-block state, no wire connection shapes (dot/cross/line, up/down slopes), no torch inversion/burnout, no redstone block/lamp/door/trapdoor/gate/rail/hopper-lock/crafter/note/daylight/observer/tripwire/sculk/target outputs or inputs. `block_interact` classifies them Redstone (`items.rs:545`) but `try_hand_block` returns `false` for all except lever/button/repeater-delay/comparator-mode/TNT (`server.rs:8274`) | new `src/redstone.rs` graph on §0 tick engine; Horizon `level/redstone.rs` (1667 lines) + `signals.rs`/`signal_access.rs`, Bedrock rules (no quasi-connectivity) |
| P0 | **Repeater**: delay setting cycles, signal never passes, no locking, no diode direction from placement facing | redstone graph + placement facing |
| P0 | **Comparator**: mode toggles, output never computed; container fullness logic exists (`containers::comparator_output` `containers.rs:214`) but nothing reads it; cake/cauldron/composter/beehive/lectern/jukebox/frame/end-portal-frame inputs absent | redstone graph |
| P0 | **Piston/sticky piston**: zero execution (`grep piston server.rs` = 1 comment). Pure logic exists and is tested (`items::piston_push/pullable/immovable` `items.rs:1051-1116`, 12-block limit) but no facing, no moving-block entity/animation, no slime/honey adhesion, no block-entity push rules, no quasi/Bedrock update order, no head collision | `src/redstone.rs` + entities moving block; Horizon `level/pistons.rs`/`piston_push.rs`/`piston_reactions.rs` |
| P1 | **Observer**: no block-change detection, no 2-tick pulse (`items::OBSERVER_PULSE_TICKS` unused), facing not placed | neighbour update (§0) |
| P1 | **Dispenser/dropper**: facing hard-coded +Z (`server.rs:8074` admitted), fires only from lever/button BFS (not wire power change, torch, observer, comparator…), no rising-edge semantics (retrigger rules), dropper-into-container vs dispenser behaviours partial: armor equip/saddle/shear/bone-meal/flint/bucket-scoop/firework/TNT classification exists (`items::dispenser_action`) but server match falls through to item-drop for several; random slot choice seeded by tick+pos (predictable); no click sound/particles | `dispense_from` (`server.rs:8077`) + redstone graph |
| P1 | **Hopper**: transfers container→container only; no item-entity pickup, no redstone lock, no minecart/boat chest pull, pull only from directly above (no side), slot restrictions ignored (furnace fuel/output, brewing, composter, crafter, shulker), cooldown 8 set only when moved (vanilla also on failed push into full), comparator/hopper interaction | `containers::tick_hopper` (`containers.rs:553`) |
| P1 | **TNT**: prime removes block instantly + explosion at fixed centre after 80t (`prime_tnt` `server.rs:8012`) — no primed-TNT entity (no movement, water, knockback chain, dispenser/flame-arrow/explosion priming with random short fuse), explosion block-drop chance/resistance/blast exposure in `entities::explode` unverified vs vanilla, TNT in water destroys nothing rule, mobGriefing/tntExplodes partial | primed entity in `entities.rs`; Horizon `horizon-gameplay/tnt.rs` |
| P1 | **Pressure plates / tripwire / daylight / note / target / sculk / lightning rod**: classified, zero execution. No entity-on-plate detection (wood vs stone item rules, weighted counts — `items::weighted_plate_signal` unused), tripwire string/hook line + shears defuse, daylight curve logic unused (`items::daylight_signal`) + inverted toggle, note pitch/instrument-by-block-below/redstone play, target hit signal/duration, sculk sensor vibration frequencies + calibrated filter + wool occlusion, sculk catalyst/shrieker/vein spread | redstone graph + entity tick hooks; Horizon `level/sculk.rs` |
| P2 | Crafter: opens as crafting UI, redstone-triggered auto-craft + slot disabling + comparator output absent (1.21 device, EXBY will test it) | containers + redstone |
| P2 | Doors/trapdoors/gates/iron variants don't respond to power (hand-toggle only); lever/button/plate placement facing/support; button arrow/projectile press | redstone graph |
| P2 | Trapped chest output, lectern page output, jukebox playing output, bell ringing, beacon effects/UI, conduit, respawn anchor comparator — hand-use partial or dead (`try_hand_use_block` has no bell/beacon/conduit/lectern-book arms) | `try_hand_use_block` (`server.rs:~8330`) |

## 6. World mechanics: farming, fire, fluids, gravity, ice/snow, leaves, saplings

All P0/P1 via §0 — none of these tick today:

| Sev | Gap | Fix location |
|---|---|---|
| P0 | **Farming**: crops (wheat/carrot/potato/beetroot/nether wart/cocoa/sweet berry/melon/pumpkin stem/torchflower/pitcher) never grow; farmland hydration/drying/trampling/revert-to-dirt, light-level growth, row bonus, stem fruit placement absent. Bone meal is the only growth path | random tick; Horizon `level/growth.rs` |
| P0 | **Fluids**: water/lava never flow, no level decay, no source creation (2-source infinite), no lava+water → stone/cobble/obsidian/basalt, no flowing damage/push, bubble columns static, waterlogging absent, kelp/seagrass/coral in placed water, sponge absorption, cauldron dripstone | fluid tick; Horizon `level/fluids.rs` + tests |
| P0 | **Fire**: placed fire is permanent and inert — no spread to flammables, no burn-out, no rain extinguish, campfire/soul-campfire cooking tick exists but lighting/extinguishing (shovel/water/rain), candle lighting, TNT/portal ignition by fire spread absent; `dofiretick` dead | fire tick; Horizon fire tests |
| P1 | **Gravity blocks**: sand/red sand/gravel/concrete powder/anvil/dragon egg/scaffolding/pointed dripstone never fall when support removed or placed mid-air; falling-block entity exists (`entities.rs:1809`, defaults to sand) but nothing spawns it from blocks; anvil fall damage/stages, concrete powder + water hardening absent | neighbour update + falling entity; Horizon `level/falling.rs` |
| P1 | **Leaf decay**: leaves never decay after log removal (persistent vs natural state ignored), no decay drops | random tick |
| P1 | **Saplings/trees**: saplings never grow (bone meal dead, §2), 2×2 mega trees, mangrove propagule, azalea, mushroom huge growth, chorus, bamboo/sugar-cane/cactus/kelp/vine/cave-vine/twisting-weeping growth + height caps absent | random tick + tree gen reuse `worldgen` |
| P1 | **Ice/snow**: ice/frosted-ice melt, snow layer melt/accumulation in snowfall, water freezing in cold biomes, powder-snow freezing damage (player freeze exists? block side no), frost walker absent | random/weather tick |
| P2 | Copper oxidation + waxing, coral death out of water, grass/mycelium/podzol spread, dirt→grass, mushroom spread, sculk spread, moss/azalea, dripstone growth/dripping, amethyst bud growth, turtle egg hatching, frogspawn, sniffer egg, cactus/sugar-cane item-entity destruction, magma/bubble, soul sand/soil effects on blocks | random tick |
| P2 | Block breaking by fluids/pistons/explosions drop rules; support pop drops (§0) | neighbour update |

## 7. Portal details

WIRED: frame detection/fill, flint/fire-charge ignite, extinguish on
frame break, 80t survival / instant creative travel, 8:1 coordinate
mapping, destination search-or-build, End portal/gateway basics
(`server.rs:10598-10860`, `dimensions.rs`).

| Sev | Gap | Fix location |
|---|---|---|
| P1 | Destination linking: `known` portal list is hard-coded empty (`travel_nether_portal`), search reads generated/edited blocks only within probe limits — player-built portals far from target point won't link (vanilla search radius 128/16), no portal POI persistence | `dimensions::find_destination_portal` + persisted portal registry |
| P1 | Entities/items/mobs/vehicles don't travel through portals (players only); portal cooldown per-entity, return-portal creation for mobs absent | `tick_portals` + entity tick |
| P2 | Frame rules: corners optional/size 4×5–23×23 validation, crying obsidian in frame, portal block axis states, ignite by fire spread/lava/ghast fireball, dispenser flint, water extinguish | `dimensions::find_portal_frame` |
| P2 | End: dragon respawn ritual, gateway generation per dragon kill, exit portal egg/podium, void/fall, ender-eye throw + stronghold location, portal frame eye count/comparator | dimensions + entities |
| P3 | Nausea/overlay timing, portal sound/particles, respawn anchor charge/explosion in overworld/End (hand-use exists, verify), bed explosion power/fire | `try_hand_use_block` |

## 8. Suggested 0.7.0 order (dependency-first)

1. **Block-tick engine + neighbour updates + support rules + placement
   facing** (§0) — unblocks everything; ship alone with tests.
2. **Fluids + fire + gravity + random tick** (crops/leaves/saplings/
   ice/snow/farmland) (§6) — survival world feels alive.
3. **Redstone graph**: wire state/shapes, torch, lever/button/plate,
   repeater, comparator, lamp/door/rail/hopper-lock, dispenser edge
   (§5) — then piston/observer, then note/daylight/tripwire/target/
   sculk/crafter.
4. **Mining/enchant truth**: Efficiency, Silk/Fortune, haste/fatigue/
   underwater, ore XP, loot tables (§1).
5. **Weapon completeness**: crossbow load/multishot/piercing, bow
   tipped/punch/flame, trident loyalty/channeling, mace, spyglass,
   fishing loot/XP (§3); armor stand equip, rail connection + cart
   variants (§4).
6. Portal entity travel + linking registry (§7); potion CraftingData
   recipes (§3).

Each step: candidate build to EXBY's phone first; no push/release
before his confirmation (standing rule). Horizon adaptations keep
LGPL attribution (header + `NOTICE.md`); Pumpkin is GPL — reference
only, no copied code. Bedrock-vs-Java differences (redstone update
order, no quasi-connectivity, button/plate timings, potion durations,
trident/loyalty, boat controls) must be checked per system, not
inherited from Horizon values.
