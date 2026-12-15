# velors 0.7.2 — WIKI_DETAILS (worker R, Minecraft Wiki Bedrock 1.21.50)

Created 2026-12-15. Research only: **no code edited**. Companion rows W01.. in `checklist.md` section 17. Status is vs code as found during concurrent 0.7.2 work (other workers were editing `src/`; re-grep before citing at ship). IMPLEMENTED rows are mostly already in checklist sections 1-16, so this file lists **missing / partial / wrong / verify** smallest details only. Nothing here is phone-verified.

**Rows: 123** across 13 systems. Priority: P0 10, P1 43, P2 62, P3 8. Status lead: PARTIAL 96, MISSING 16, WRONG 9, VERIFY 2.

## Headline finding: Java-rule leakage
Horizon/Paper-shaped imports brought Java rules into a Bedrock server. Confirmed examples: effect ids off-by-one + missing 1.21 effects, raid bonus wave + enchant odds, iron-golem panic summon, nether-portal search 128/16, saturation-boost fast regen, cauldron bottle level. Integrator should audit every imported table for Bedrock divergence, not just add features.

## P0 for integrator (flagged in PARALLEL_NOTES 072-wiki + Telegram)

- **W03 [Generation/biomes]** Creaking heart generates inside pale oak covered by logs; active at night/thunder between vertical logs; hit creaking -> particles to heart + resin clumps on tree; silk-touch harvest, natural heart drops 20-24 XP, craftable, placed heart spawns creaking at night — MISSING: creaking_heart only creative NBT in inventory.rs; creaking mob only freeze-when-looked-at (entities.rs); no heart link/resin/XP
- **W06 [Generation/biomes]** Trial chambers: underground tuff/copper, start y -40..-20, spacing 34 / separation 12, any overworld biome except deep dark, same spots Java/Bedrock — MISSING: no builder/placement/locate (grep trial_chamber only items.rs helper); checklist #42
- **W13 [Structures]** Trial spawner: 14-block LOS activation survival/adventure, per-chamber mob category (breeze/melee/ranged/small-melee), waves 6+2/player (breeze 2+1), simultaneous cap, reward eject 50% trial key for every detected player else food/potion, 30-min cooldown even unloaded, mobs never despawn — MISSING: trial_spawner only state-name conversion + creative NBT; no tick/reward/cooldown
- **W14 [Structures]** Vault: trial key, once per player (remembers 128), ejects 2-5 stacks common/rare/unique (Bedrock rare pool 20% vs Java 80%), ominous vault only ominous key, heavy core 7.5%, unmineable/no drop — MISSING: vault only in block_tick immovable list; no key/open/loot/memory
- **W15 [Structures]** Ominous trial: trial omen converts nearby spawners, armored mobs + thrown potions/projectiles, ominous key 30%, ominous vaults pre-placed (not converted) — MISSING: trial_omen only items.rs helper, effect id missing in packets.rs
- **W40 [Items]** Effect ids Bedrock: bad_omen 28, village_hero 29, darkness 30, trial_omen 31, raid_omen 32, wind_charged 33, weaving 34, oozing 35, infested 36 — WRONG: packets effect_id: bad_omen 29, hero 30, darkness 31, 1.21 effects missing -> wrong icons/no packet
- **W41 [Items]** Ominous bottle I-V: drink -> Bad Omen level = bottle, 100 min; in village -> Raid Omen 30s; near trial spawner -> Trial Omen 15min/level — WRONG/PARTIAL: server always bad_omen amp 0; items ominous_bottle_effect helper unwired; no raid/trial omen conversion
- **W69 [Villager/trade/raid]** Raid Bedrock: waves 3/5/7 by difficulty ONLY, omen level does NOT add bonus wave (Java) nor enchant odds; trigger 64x23x64 village region, raid omen 30s milk-cancel, bossbar 128x88x128, horn, 15s between waves — WRONG/PARTIAL: entities has_bonus_wave omen>1 + enchant_odds (Java); server instant trigger villager<=32, no raid omen
- **W107 [Dimensions]** Dimension change packet stagger (072-dimension-stagger), chunk resend, abilities/HUD, portal nausea overlay, loading screen packets — PARTIAL: checklist #183; EXBY end black screen fix claimed, phone retest
- **W118 [Animations/sounds/particles]** Pose metadata flags: bow draw, crossbow charge, shield block, eat/drink, sleep, swim/crawl, elytra glide, sneak, sprint, using item - SetActorData for seers + self — PARTIAL: animations.rs catalog standalone unwired; packets metadata only sneak/sprint/fly/invisible (072-animations)

## Generation/biomes

| ID | Wiki detail (Bedrock 1.21.50) | Status | Code evidence | Priority |
|---|---|---|---|---|
| W01 | Pale garden (1.21.50): dark-forest variant on plateaus, pale oak/moss/hanging moss, eyeblossom patches, NO natural animal spawns, no music (fades out), block-driven ambience | **PARTIAL** | worldgen pale_oak/pale_moss present; eyeblossom only crafting.rs/features.rs lists, no open/close tick (grep eyeblossom_open=0); animal exclusion + music fade unverified | P1 |
| W02 | Eyeblossom: closed by day / open+glowing at night, transitions by time, bonemeal grass in pale garden or eyeblossom renews it, open/closed dye + mooshroom suspicious stew, bee poison interaction | **MISSING** | only dye recipes crafting.rs:840; no generation/tick/stew wiring found | P1 |
| W03 | Creaking heart generates inside pale oak covered by logs; active at night/thunder between vertical logs; hit creaking -> particles to heart + resin clumps on tree; silk-touch harvest, natural heart drops 20-24 XP, craftable, placed heart spawns creaking at night | **MISSING** | creaking_heart only creative NBT in inventory.rs; creaking mob only freeze-when-looked-at (entities.rs); no heart link/resin/XP | P0 |
| W04 | Resin: clumps from creaking hits -> smelt resin brick (0.1 XP) -> resin block/bricks/stairs/slab/wall/chiseled + resin armor-trim material (section-sign v colour) | **PARTIAL** | crafting resin recipes present; clump source missing (see heart), trim material verify | P2 |
| W05 | Wandering trader sells pale oak sapling, eyeblossoms, pale moss, hanging moss (1.21.50) | **VERIFY** | trader offers in entities.rs; pale-garden additions not confirmed | P2 |
| W06 | Trial chambers: underground tuff/copper, start y -40..-20, spacing 34 / separation 12, any overworld biome except deep dark, same spots Java/Bedrock | **MISSING** | no builder/placement/locate (grep trial_chamber only items.rs helper); checklist #42 | P0 |
| W07 | Buried treasure: beach/snowy beach/stony shore, heart of the sea guaranteed, found via treasure map X marker | **PARTIAL** | builder added by 072-structures (structures.rs build_buried_treasure, checklist #43 stale); treasure-map rendering/marker missing | P1 |
| W08 | Stronghold placement + eye of ender thrown in air flies toward nearest stronghold, 20% shatter | **PARTIAL** | builder exists, not in STRUCTURES table (checklist #38); ender_eye only frame-insert in server.rs, no throw-toward-stronghold found | P1 |
| W09 | Slime chunks (seed-based) + swamp slimes at night scaled by moon phase; mushroom fields no hostile spawns; deep dark only warden | **MISSING** | grep slime_chunk=0; biome spawn exclusions unverified | P1 |
| W10 | Desert well, fossil (coal/diamond ore in fossil), amethyst geode budding stages (small/medium/large/cluster, waterlogged growth, silk vs fortune shards) | **PARTIAL** | fossil/geode approximated (checklist #16/#41); desert_well grep=0; budding growth verify | P2 |
| W11 | Aquifer + beardifier + vanilla surface-rule tree (exact BDS terrain) | **MISSING** | admitted docs/GENERATION.md; checklist #8/#9/#10; village beard apron added 072-village-foundation only | P1 |
| W12 | Large copper/iron ore veins; ore air-exposure discard; deepslate ore variants below y0 | **PARTIAL** | checklist #14/#15 veins missing | P2 |

## Structures

| ID | Wiki detail (Bedrock 1.21.50) | Status | Code evidence | Priority |
|---|---|---|---|---|
| W13 | Trial spawner: 14-block LOS activation survival/adventure, per-chamber mob category (breeze/melee/ranged/small-melee), waves 6+2/player (breeze 2+1), simultaneous cap, reward eject 50% trial key for every detected player else food/potion, 30-min cooldown even unloaded, mobs never despawn | **MISSING** | trial_spawner only state-name conversion + creative NBT; no tick/reward/cooldown | P0 |
| W14 | Vault: trial key, once per player (remembers 128), ejects 2-5 stacks common/rare/unique (Bedrock rare pool 20% vs Java 80%), ominous vault only ominous key, heavy core 7.5%, unmineable/no drop | **MISSING** | vault only in block_tick immovable list; no key/open/loot/memory | P0 |
| W15 | Ominous trial: trial omen converts nearby spawners, armored mobs + thrown potions/projectiles, ominous key 30%, ominous vaults pre-placed (not converted) | **MISSING** | trial_omen only items.rs helper, effect id missing in packets.rs | P0 |
| W16 | Village: zombie village variant, abandoned buildings, meeting point bell, paths, farms, animal pens, golem/cat spawns, biome house styles incl. stone square fix | **PARTIAL** | checklist #28; 072-village-foundation apron; zombie village verify | P1 |
| W17 | Desert pyramid suspicious sand side room + TNT trap; jungle temple dispenser arrows + lever puzzle; igloo basement 50% with cure setup; witch hut witch+cat | **PARTIAL** | builders exist checklist #29/#34/#35; trap/puzzle/basement-odds phone-unverified | P2 |
| W18 | Pillager outpost cages (allay/iron golem), captain on top, patrol spawn; mansion evoker/vindicator rooms + allay cage; monument elder mining-fatigue aura + sponge rooms + prismarine | **PARTIAL** | builders checklist #30/#31/#32; allay_cage grep=0; aura unverified | P2 |
| W19 | Ocean ruin warm/cold drowned + suspicious sand/gravel; shipwreck types (beached/ocean, 1-3 chests, treasure map); ruined portal gold block + crying obsidian + loot; mineshaft badlands surface + gold, cave-spider spawner, chest minecarts | **PARTIAL** | builders checklist #33/#36/#37; loot generic fallbacks | P2 |
| W20 | Ancient city: swift sneak / echo shard / disc fragment loot, sculk shrieker warden warning, reinforced deepslate frame, wool carpets dampen vibration | **PARTIAL** | builder checklist #39; warning_level grep=0; vibration completeness unverified | P1 |
| W21 | Trail ruins suspicious gravel/sand brush loot (sherds, sniffer egg, armor trims), buried tower tip only exposed | **PARTIAL** | builder+brush checklist #40; loot table exactness verify | P2 |
| W22 | Nether fortress blaze spawner + wither skeleton + nether wart room; bastion 4 types (bridge/hoglin stable/housing/treasure) piglin brutes + gold; end city elytra item frame + shulkers + dragon head ship | **PARTIAL** | dimensions.rs builders checklist #48/#49; types/loot verify | P1 |
| W23 | Structure loot: fill on first open, no re-roll, luck of the sea does NOT affect chests, loot seed per chest | **PARTIAL** | containers fill_loot checklist #44; generic fallbacks admitted | P2 |

## Blocks

| ID | Wiki detail (Bedrock 1.21.50) | Status | Code evidence | Priority |
|---|---|---|---|---|
| W24 | Cauldron Bedrock: 6 fill levels, bottle +/-2 levels, potion/dyed-water contents, dye mixing, leather/horse/wolf armor dye+wash, shulker wash, banner layer wash, tipped arrows (16/level efficiency), mixing substances empties+explosion sound, rain/dripstone fill, lava/powder snow | **WRONG/PARTIAL** | server try_cauldron: bottle -1 level, potion only water meta=0, no dye/potion/tipped-arrow/wash | P1 |
| W25 | Campfire: 4 food slots, 30s cook, signal smoke with hay bale below (taller), soul campfire damage 2, unlit by water/shovel, relight flint | **PARTIAL** | campfire slots/tick checklist #111; campfire_signal grep=0 | P2 |
| W26 | Composter: 7 levels, item chances, bone meal output, comparator = level, villager farmer POI | **PARTIAL** | inline server path checklist #63; composter_level logic unwired | P2 |
| W27 | Farmland: hydration from water within 4 blocks, moisture 0-7, crop growth light>=9, rows bonus, trampling, dirt path conversion | **PARTIAL** | moisture code exists; farmland_moisture/hydration exactness verify | P2 |
| W28 | Beehive/bee nest: honey level 0-5, bees housed (3), campfire smoke calms, shear honeycomb / bottle honey, anger on harvest without smoke | **PARTIAL** | honey_level present; beehive_harvest unwired checklist #63 | P2 |
| W29 | Sculk sensor/shrieker/catalyst/calibrated: vibration frequencies 1-15, wool occlusion, shrieker warning level 1-4 + darkness + warden summon cooldown, catalyst XP spread on mob death | **PARTIAL** | redstone sculk_signal checklist #66; warning_level grep=0 | P1 |
| W30 | Pointed dripstone: stalactite drip fills cauldron water/lava, falling stalactite damage, stalagmite fall damage x2, growth from water above | **MISSING** | dripstone_drip/cauldron_drip grep=0 | P2 |
| W31 | Powder snow: freeze 140t, leather boots walk on top, bucket fill, cauldron collect in snowy biome, extinguish fire, fall reset | **PARTIAL** | freeze in player.rs checklist #157; boots/cauldron verify | P2 |
| W32 | Copper bulb toggle on rising edge + comparator 15/0, waxing/oxidation stages, copper door/trapdoor/grate oxidation, lightning de-oxidize | **PARTIAL** | copper_bulb 18 hits; oxidation random tick checklist #55; edge/comparator verify | P2 |
| W33 | Crafter: 3x3 grid, slot disable toggle, redstone pulse crafts + ejects, comparator = filled/disabled slots, craft fail click | **PARTIAL** | crafter_craft checklist #104; comparator/toggle verify | P2 |
| W34 | Note block: instrument by block below, 25 pitches, tune on use, comparator reads pitch, mob head on top plays mob sound | **PARTIAL** | note_instrument checklist #65; comparator/head verify | P3 |
| W35 | Bell: ring by hand/projectile/redstone, highlight nearby raiders (glowing), villager meeting POI, directional swing | **PARTIAL** | bell in containers/redstone; raid highlight verify | P3 |
| W36 | Waterlogging (Bedrock: many blocks incl. enchanting table), snow layer stacking/shovel, double slab, leaves persistent vs decay, grass/mycelium spread, coral death out of water | **PARTIAL** | waterlog 18 hits; checklist #55; per-block exactness verify | P2 |
| W37 | Conduit: prismarine frame activation, conduit power radius by frame size, damages hostiles in water, particles/sound | **MISSING** | conduit only in block_tick light list; no activation/aura found | P1 |
| W38 | Respawn anchor: glowstone charge 0-4, set respawn in nether, explode in overworld/end (respawnblocksexplode), comparator = charge | **PARTIAL** | inline server checklist #185; comparator/gamerule verify | P2 |
| W39 | Block light/sky light propagation (spawn light, crop growth, ice melt, mob burn, sculk, daylight sensor) | **MISSING** | checklist #68 no light engine; approximations only | P1 |

## Items

| ID | Wiki detail (Bedrock 1.21.50) | Status | Code evidence | Priority |
|---|---|---|---|---|
| W40 | Effect ids Bedrock: bad_omen 28, village_hero 29, darkness 30, trial_omen 31, raid_omen 32, wind_charged 33, weaving 34, oozing 35, infested 36 | **WRONG** | packets effect_id: bad_omen 29, hero 30, darkness 31, 1.21 effects missing -> wrong icons/no packet | P0 |
| W41 | Ominous bottle I-V: drink -> Bad Omen level = bottle, 100 min; in village -> Raid Omen 30s; near trial spawner -> Trial Omen 15min/level | **WRONG/PARTIAL** | server always bad_omen amp 0; items ominous_bottle_effect helper unwired; no raid/trial omen conversion | P0 |
| W42 | Captain drops ominous bottle I-V outside raid (patrol/outpost/mansion); raid captains in Bedrock drop special loot, banner on chestplate slot | **VERIFY** | captain banner exists; bottle drop not found in entities.rs grep | P1 |
| W43 | Map/locator map Bedrock split: 9 paper = map no marker, 8 paper+compass = locator, cartography 1 paper, zoom 0-4 (128..2048), clone sync, lock glass pane, banner/frame markers, explorer/treasure maps, nether map blank-ish, map data packet updates | **MISSING/PARTIAL** | empty_map->filled_map only; no ClientboundMapItemData/render/markers found | P1 |
| W44 | Bundle: 64 weight, mixed stacks, insert/remove UI, persistence in item NBT, dyed bundles? (not 1.21.50), shulker-in-bundle rules | **PARTIAL** | BundleContents unwired, per-player approx checklist #84 | P1 |
| W45 | Armor trims: 18 patterns incl. flow/bolt, materials incl. resin, smithing template duplication (7 diamonds), trim tooltip colour codes | **PARTIAL** | smithing/trim checklist #108; template duplication + resin verify | P2 |
| W46 | Mace: fall smash damage scaling, wind burst launch, density/breach, heavy core+breeze rod craft, smash resets fall + AoE knockback | **PARTIAL** | mace partial checklist #76; heavy core source missing (vault) | P1 |
| W47 | Wind charge: throw knockback, dispenser, breeze drop wind charge? breeze rod -> 4 wind charges, wind-charged death burst | **PARTIAL** | wind_charge_push items.rs; death burst effect missing | P2 |
| W48 | Goat horn 8 variants (screaming goat), spyglass zoom, brush suspicious blocks + armadillo scute, wolf armor dye/repair, armadillo scute | **PARTIAL** | items present checklist #88; variant/dye verify | P3 |
| W49 | Recovery compass death position, lodestone compass, clock spins in nether/end, compass points world spawn | **PARTIAL** | lodestone/compass/clock hits; death-pos + spin verify | P3 |
| W50 | Shield banner pattern, axe disable 5s, shield block frontal 180, durability per damage | **PARTIAL** | shield_blocks checklist #78; banner shield grep=0 earlier | P2 |
| W51 | Totem offhand/mainhand, effects regen II 40s + absorption II 5s + fire resistance 40s, advancement/particle/sound | **PARTIAL** | totem wired checklist #89; exact effects verify | P2 |
| W52 | Item NBT tooltip: enchants/name/lore/trim/can-place-on/can-destroy/item-lock/keep-on-death (Bedrock give components) | **PARTIAL** | tooltip NBT not encoded checklist #94 | P1 |
| W53 | Suspicious stew flower effects (incl. eyeblossom), pufferfish poison/hunger/nausea, chorus fruit teleport + eat in creative, golden carrot saturation | **PARTIAL** | food table checklist #81; stew NBT not modelled | P3 |

## Mobs

| ID | Wiki detail (Bedrock 1.21.50) | Status | Code evidence | Priority |
|---|---|---|---|---|
| W54 | Simulation distance Bedrock: spawn shell 24-44 (sim 4) / 24-128 capped taxicab (sim>4), random despawn 32+, instant >44/>128, fish 40, density caps per 9x9, global cap 200, 11/2000 chunk attempt | **WRONG/PARTIAL** | config sim default 4 but server AI sphere sim*16=64; despawn_limit/idle approx entities.rs; caps checklist #133 | P1 |
| W55 | Iron golem Bedrock village spawn: >=20 beds, >=10 villagers, 75% worked past day, 100% bed-linked, sim distance, 17x13x17, 1/700 tick, 1 per 10 villagers; NO panic/gossip summon (Java) | **WRONG** | entities.rs panic summon >=3 villagers in 16 (Java rule) | P1 |
| W56 | Cat village spawn + gifts after sleep, ocelot trust, phantom insomnia 3 days + size, drowned trident/nautilus shell, husk hunger, stray/bogged arrows, bogged shear mushrooms | **PARTIAL** | mob specials checklist #127/#128; exact odds verify | P2 |
| W57 | Wolf variants (9 biome), wolf armor, armadillo roll + scute brush, camel dash, sniffer sniff/dig torchflower/pitcher seeds, allay duplicate with amethyst shard + note block dance | **PARTIAL** | armadillo roll present; variants/sniffer/allay verify checklist #128 | P2 |
| W58 | Warden: emerge/dig, anger 150, sonic boom through walls, darkness pulse, sniff, despawn 60s calm, catalyst/shrieker link | **PARTIAL** | warden in MOB_DEFS checklist #131; anger/sonic depth unverified | P1 |
| W59 | Breeze: wind charge deflect projectiles, leap, trial chamber only; creaking freeze + heart link (see generation) | **PARTIAL** | breeze in MOB_DEFS; deflect/heart verify | P1 |
| W60 | Piglin barter table + admire gold, aggro gold armor, repellent soul fire/lantern/torch, hoglin repellent warped fungus, zombify in overworld 15s | **PARTIAL** | piglin/hoglin checklist #129; barter table exactness verify | P2 |
| W61 | Villager/zombie conversion odds by difficulty (easy 0/normal 50/hard 100), cure weakness+golden apple 3-5min, iron bars/bed speedup, discount | **PARTIAL** | conversions checklist #130/#151; timing/speedup verify | P2 |
| W62 | Breeding: food, willingness, baby 20min growth, breed cooldown 5min, XP, love hearts, inheritance (horse stats, panda genes, axolotl blue 1/1200, frog variant by biome temp) | **PARTIAL** | animal AI checklist #125; inheritance verify | P2 |
| W63 | Taming: wolf/cat/parrot/horse/llama/camel/strider/pig saddle+carrot, owner follow/teleport, sit, collar dye, name tag persistence, lead fence knot | **PARTIAL** | tame state checklist #126; owner-follow packet hook open | P1 |
| W64 | Bosses: dragon perch/crystals/heal beam/XP 12000 first/500 repeat/egg/gateway, respawn 4 crystals; wither spawn explosion/health bar/skull effects/nether star | **PARTIAL** | dragon tick checklist #140; no fight state machine | P1 |
| W65 | Mob equipment spawn odds + enchant odds, pickup loot persistence, baby variants, jockeys (spider/chicken/ravager), left-handed, sheep colours pink 0.164% | **PARTIAL** | equipment checklist #134; odds verify | P3 |

## Villager/trade/raid

| ID | Wiki detail (Bedrock 1.21.50) | Status | Code evidence | Priority |
|---|---|---|---|---|
| W66 | Trade demand: demand += 2*uses - maxUses at restock, price = floor(base*(1+mult*max(0,demand))) - floor(mult*reputation) - hero discount, clamp 1..stack, mult 0.05/0.2 | **WRONG/PARTIAL** | entities restock demand+=1 only; price formula partial | P1 |
| W67 | Restock twice/day at workstation AND Bedrock requires linked bed (not sleep); trade lock, level XP thresholds, unlock 2-3 slots/level total 7-10 Bedrock | **PARTIAL** | restock 2/day present; bed-link check not in restock(); slots verify | P1 |
| W68 | Gossip Bedrock: reputation only lowers price (negative ignored for price), cure major+minor positive, nearby cured villagers discount up to 10 within 16, hero 30%+6.25%/level | **PARTIAL** | gossip present checklist #143; Bedrock clamp/cured-nearby verify | P2 |
| W69 | Raid Bedrock: waves 3/5/7 by difficulty ONLY, omen level does NOT add bonus wave (Java) nor enchant odds; trigger 64x23x64 village region, raid omen 30s milk-cancel, bossbar 128x88x128, horn, 15s between waves | **WRONG/PARTIAL** | entities has_bonus_wave omen>1 + enchant_odds (Java); server instant trigger villager<=32, no raid omen | P0 |
| W70 | Hero of village: only killers in village, 40min, gifts by profession (Java gifts? verify Bedrock), discount, fireworks celebration, loss on village destruction + bad omen to all (Bedrock) | **PARTIAL** | hero action present; duration/gifts/loss verify | P2 |
| W71 | Villager schedule/POI: bed/workstation/bell claim tickets, work/meet/sleep times, farming, door toggling, panic bell, baby growth, profession skin biome+level (072-villager-skins) | **PARTIAL** | brain/POI checklist #145/#146; door hook open | P1 |
| W72 | Wandering trader: spawn near player/village bell, 40-60min despawn, trader llamas, offers incl. pale garden + nautilus shell, invisibility potion night, milk morning | **PARTIAL** | trader checklist #148; offers/potions verify | P2 |
| W73 | Illager patrol: captain banner, spawn rules daytime, outpost patrols, mobevent toggle | **PARTIAL** | patrol checklist #149; mobevent command missing | P2 |

## Survival

| ID | Wiki detail (Bedrock 1.21.50) | Status | Code evidence | Priority |
|---|---|---|---|---|
| W74 | Saturation boost fast regen is JAVA ONLY; Bedrock regen hunger>=18 every 80t, saturation consumed first | **WRONG** | player.rs saturation_regen_timer 10t fast regen implemented | P1 |
| W75 | Exhaustion: sprint 0.1/m, sprint-jump 0.2, jump 0.05, swim 0.01/m, break 0.005, attack 0.1, regen 6.0/HP, hunger effect 0.1/s/level; sprint blocked hunger<=6, starvation thresholds easy 10/normal 1/hard 0 | **PARTIAL** | hunger implemented checklist #158; per-action exhaustion wiring verify | P2 |
| W76 | Effect stacking hidden effects, amplifier/duration sync, milk clears all, honey clears poison, beacon ambient, totem, absorption hearts | **PARTIAL** | hidden_effect present; sync checklist #159; effect ids wrong (Items) | P1 |
| W77 | Death: keepinventory XP cap 100? death drop XP min(7*level,100), respawn spawnradius 5 Bedrock, bed obstructed/missing message, anchor charges, hardcore spectate/ban | **PARTIAL** | death/respawn checklist #161, 072-respawn; XP cap/obstruction verify | P2 |
| W78 | Sleep: monsters nearby block, thunder sleep, % players (playerssleepingpercentage? Bedrock rule verify), wake time, insomnia reset, bed bounce fall | **PARTIAL** | sleep implemented checklist #162; rule presence grep=1 only | P2 |
| W79 | Weather: clear/rain/thunder durations, lightning rod attraction, charged creeper, skeleton trap horse, fire extinguish rain, snow/ice formation biome temp | **PARTIAL** | weather tick checklist #165; durations/lightning verify | P2 |
| W80 | Drowning air 300, bubble column up/down, conduit/water breathing, swim sprint pose, crawl 1-block, elytra crash, riptide rain/water only | **PARTIAL** | air/swim checklist #155; bubble/crawl verify | P2 |
| W81 | Fall resets: water/cobweb/slime/hay/bed/honey/scaffold/powder snow/sweet berry, feather falling, slow falling, levitation | **PARTIAL** | fall formula checklist #154; resets verify per block | P2 |

## Redstone

| ID | Wiki detail (Bedrock 1.21.50) | Status | Code evidence | Priority |
|---|---|---|---|---|
| W82 | Bedrock redstone: NO quasi-connectivity, P-tick/C-tick two-phase, dust updates every game tick, observer = block-update detector (not state-change like Java, misses stem growth) | **PARTIAL** | no QC noted checklist #167-175; P/C tick + observer semantics verify | P1 |
| W83 | Sticky piston 1-tick pulse pulls block back in Bedrock (Java spits out); piston push 12, slime/honey non-stick, immovable list, head collision | **PARTIAL** | piston rules checklist #171; 1-tick behaviour verify | P2 |
| W84 | Button wood 30t / stone 20t, pressure plate item count weighted light/heavy, tripwire hook/string, target projectile accuracy signal, daylight sensor inverted + sky light | **PARTIAL** | sources checklist #168; durations/weighted verify | P2 |
| W85 | Torch burnout: 8 toggles in 60t -> burnout + smoke/sound; repeater lock by side repeater/comparator; comparator subtract/compare + container/lectern/cake/composter/cauldron/beehive/chiseled bookshelf/crafter/copper bulb signals | **PARTIAL** | torch/comparator checklist #169/#170/#174; burnout + signal table verify | P2 |
| W86 | Dispenser 4t delay C-tick, random slot, per-item behaviours: armor equip, boat/minecart place, shear, bone meal, bucket/bottle, flint, TNT, shulker/powder snow place, trident throw (Bedrock), brush armadillo, respawn anchor charge, water bottle mud | **PARTIAL** | dispense_one checklist #104; behaviour table completeness verify | P1 |
| W87 | Dropper into container vs eject, hopper cooldown 8t + pull item entities + lock, minecart hopper/chest, comparator fullness formula | **PARTIAL** | hopper checklist #103/#114; cooldown/suck verify | P2 |
| W88 | Powered rail power 9 blocks, activator eject/ignite TNT cart, detector rail comparator minecart fullness, rail shapes/slopes/curves | **PARTIAL** | rails checklist #59; power range verify | P3 |
| W89 | Sculk sensor frequency table, calibrated amethyst side input filter, observer pulse 2t, note/cake/etc comparator (above) | **PARTIAL** | sculk_signal checklist #66/#174 | P2 |

## Containers/crafting

| ID | Wiki detail (Bedrock 1.21.50) | Status | Code evidence | Priority |
|---|---|---|---|---|
| W90 | Double chest pairing direction, trapped chest signal = viewers, chest blocked cat/solid above, lid animation/sound, barrel no block-above rule, ender chest silk-touch else obsidian | **PARTIAL** | chest checklist #98; trapped/cat/lid verify | P2 |
| W91 | Furnace/blast/smoker 2x speed + XP stored, campfire XP, fuel table, progress arrows, hopper in/out sides | **PARTIAL** | furnace checklist #101; cook_xp unwired | P2 |
| W92 | Recipe unlock toast + recipesunlock/showrecipemessages gamerules, recipe book craftable filter, knowledge book | **MISSING** | recipe unlock grep=0 checklist #195; gamerules missing | P1 |
| W93 | Crafting specials: firework star/rocket, banner patterns, shield banner, map clone/zoom, book copy, leather dye (cauldron Bedrock), tipped arrow lingering 8, suspicious stew, cake, repair grid removes enchant/name/penalty | **PARTIAL** | recipes >900 checklist #105; specials verify | P2 |
| W94 | Stonecutter list, smithing netherite upgrade template, loom patterns, cartography (map row), grindstone XP + curse keep + penalty reset | **PARTIAL** | stations checklist #108/#109; grindstone approx 5/level | P2 |
| W95 | Lectern comparator page signal, chiseled bookshelf comparator last slot, decorated pot insert/shatter, jukebox comparator disc id + hopper disc, beehive comparator honey | **PARTIAL** | lectern/pot/bookshelf checklist #111; comparator signals verify | P3 |
| W96 | Container auto-close >8 blocks/dimension/death, viewer sync, break drops contents, shulker contents NBT + dye wash | **PARTIAL** | persistence checklist #112; viewer/lid verify | P2 |

## Enchant/potion

| ID | Wiki detail (Bedrock 1.21.50) | Status | Code evidence | Priority |
|---|---|---|---|---|
| W97 | Enchant table: 15 bookshelves max, 1-block air gap (any block incl torch blocks shelf), lapis 1-3 = levels charged, requirement vs cost, seed reroll on enchant, enchantability, additional enchants, treasure enchants NOT from table (mending/frost walker/soul speed/swift sneak/wind burst) | **PARTIAL** | enchant logic unwired checklist #91; shelf-gap/treasure exclusion verify | P1 |
| W98 | Anvil: prior work 0/1/3/7/15/31, too expensive >39 survival (Bedrock rename also refused >39, Java rename capped), rename 1 level + penalty, name max 30 chars Bedrock, degrade 12%, material repair 25% | **PARTIAL** | anvil live checklist #92; anvil_total_cost unwired; Bedrock rename cap verify | P1 |
| W99 | Enchant conflicts/applicability/max, curse binding/vanishing, grindstone curse keep, disenchant XP, villager book prices, loot enchant odds | **PARTIAL** | enchant tables checklist #90; sweeping_edge Java-only correctly excluded id | P2 |
| W100 | Brewing: 20s brew, blaze powder 20 charges, awkward base, weakness from water, corruption table, redstone extend / glowstone enhance (mutually exclusive), gunpowder splash, dragon breath lingering | **PARTIAL** | brew_transform checklist #102; modifier exclusivity verify | P2 |
| W101 | Potion durations Bedrock differences: regeneration/poison extended 2:00 (Java 1:30), poison II 0:22, turtle master slowness+resistance, slow falling, ominous/trial potions wind/weaving/oozing/infested 3:00 | **PARTIAL** | POTIONS 44 kinds checklist #82; Bedrock durations + death effects verify | P1 |
| W102 | Splash radius/attenuation, lingering cloud radius shrink + duration, tipped arrow 1/8 duration, cauldron tipping (Blocks), potion cauldron storage | **PARTIAL** | potions checklist #82; cloud/arrow/cauldron verify | P2 |
| W103 | Beacon: pyramid 1-4, primary/secondary, range 20+10/level, duration, payment iron/gold/emerald/diamond/netherite, beam colour glass | **PARTIAL** | beacon logic checklist #110; application unverified | P2 |

## Dimensions

| ID | Wiki detail (Bedrock 1.21.50) | Status | Code evidence | Priority |
|---|---|---|---|---|
| W104 | Nether portal search Bedrock 128 in BOTH dimensions (Java 128 overworld / 16 nether), closest 3D, create within 16 horizontal, frame 4x5..23x23, entity travel + cooldown, parrot shoulder blocks (1.21.50) | **WRONG** | dimensions find_destination_portal radius 128/16 Java rule | P1 |
| W105 | End: dragon fight/respawn, exit portal credits/poem, gateway to outer islands ~1000 blocks, chorus fruit/plant, shulker levitation, end city elytra | **PARTIAL** | end gen checklist #179/#182; credits grep=0; gateway verify | P1 |
| W106 | Nether: lava flow faster, water evaporates (bucket empty sound), sponge dries, bed/anchor explosion respawnblocksexplode, compass/clock spin, map useless, soul speed, basalt/crimson/warped fungus bonemeal huge fungus, strider shiver | **PARTIAL** | nether gen checklist #177/#178; per-rule verify | P2 |
| W107 | Dimension change packet stagger (072-dimension-stagger), chunk resend, abilities/HUD, portal nausea overlay, loading screen packets | **PARTIAL** | checklist #183; EXBY end black screen fix claimed, phone retest | P0 |
| W108 | Respawn anchor/bed per dimension, portal linking piglin/zombie, wither/dragon cannot portal, item/projectile portal travel | **PARTIAL** | portal checklist #181; entity travel verify | P2 |

## Commands/gamemode

| ID | Wiki detail (Bedrock 1.21.50) | Status | Code evidence | Priority |
|---|---|---|---|---|
| W109 | Bedrock gamerules missing: commandblocksenabled, functioncommandlimit 10000, recipesunlock, showbordereffect, showdaysplayed, showrecipemessages, showtags (+ verify showcoordinates default, playerssleepingpercentage) | **MISSING** | packets default_gamerules 26; grep all seven =0 | P1 |
| W110 | Bedrock commands missing: tickingarea, replaceitem, structure, camerashake/camera, fog, hud, inputpermission, dialogue, event, playanimation, mobevent, clearspawnpoint, daylock/alwaysday, setmaxplayers, allowlist, permission, changesetting, titleraw, testfor/testforblock, scriptevent, ability/worldbuilder/immutableworld | **MISSING** | COMMAND_DEFS 87 Java/Paper-shaped; grep tickingarea/replaceitem/etc =0 | P1 |
| W111 | Java/Paper commands advertised that Bedrock client does not have (datapack, advancement, attribute, bossbar?, debug, jfr, publish, return, team?, worldborder, fillbiome, item, spectate) - autocomplete honesty | **PARTIAL** | COMMAND_STATUS partial/unsupported checklist #199; AvailableCommands sends all 87 | P2 |
| W112 | Selectors Bedrock: @a/@e/@p/@r/@s/@initiator, c=, r=/rm=, m=, l=/lm=, scores={}, type/family/name/tag, x/y/z/dx/dy/dz, rx/rym | **PARTIAL** | selectors checklist #201; Bedrock args verify | P2 |
| W113 | Execute Bedrock syntax as/at/if/unless block/entity/score, positioned, in, run; command blocks chain/conditional/repeat + commandblocksenabled/output | **PARTIAL** | execute partial checklist #201/#207 | P2 |
| W114 | Give/replaceitem components can_place_on/can_destroy/item_lock/keep_on_death JSON, summon spawn event + name, event entity, loot table, recipe give/take | **PARTIAL** | give/summon checklist #200/#203; components verify | P2 |
| W115 | Gamemodes: spectator no damage/interact (072-gamemode), adventure can-place/destroy tags, creative pick block/instant break, default gamemode, cheats required + achievements lock, permission visitor/member/operator | **PARTIAL** | gamemode checklist #164; spectator fix claimed phone retest | P1 |
| W116 | Scoreboard Bedrock dummy only + trigger, display slots sidebar/list/belowname, bossbar, title/actionbar/raw JSON, tellraw JSON | **PARTIAL** | scoreboard/bossbar checklist #193/#204; criteria dummy/trigger only | P2 |
| W117 | Locate structure names Bedrock (village, temple, mansion, monument, stronghold, trial_chambers, buriedtreasure...) + locate biome, place feature/structure | **PARTIAL** | locate names in commands.rs; trial_chambers/buried missing from list | P1 |

## Animations/sounds/particles

| ID | Wiki detail (Bedrock 1.21.50) | Status | Code evidence | Priority |
|---|---|---|---|---|
| W118 | Pose metadata flags: bow draw, crossbow charge, shield block, eat/drink, sleep, swim/crawl, elytra glide, sneak, sprint, using item - SetActorData for seers + self | **PARTIAL** | animations.rs catalog standalone unwired; packets metadata only sneak/sprint/fly/invisible (072-animations) | P0 |
| W119 | CompletedUsingItem 0x8E + LevelSoundEvent 0x7B packets missing; eat/drink/bow/shield/chest sounds, swing others-only | **MISSING** | animations.rs header; packets.rs no 0x8E/0x7B | P1 |
| W120 | Mob animations: death fall-over, creeper swell/flash/hiss, skeleton bow pose, villager work/sleep/celebrate, golem poppy, warden emerge/sonic, dragon perch/death, breeze leap, creaking freeze | **PARTIAL** | 072-mob-ai-deep/072-animations claimed; phone retest EXBY | P1 |
| W121 | Sounds: ambient cave/biome, pale garden ambience + music fade, raid horn, trial spawner/vault, creaking heart/hanging moss, note/bell/anvil/door/chest/piston/dispenser click, disc/goat horn, warden heartbeat | **PARTIAL** | 91 sound names server/entities; coverage checklist #235 unverified | P2 |
| W122 | Particles: block break, eating, critical, enchant, portal, totem, explosion/TNT flash, sculk, trial omen, resin/creaking trail, heart/villager anger, breeding hearts | **PARTIAL** | spawn_particle packet exists; per-action coverage unverified | P2 |
| W123 | Block events: chest/shulker lid, piston extend, bell swing, note particle, end portal open, conduit, beacon beam | **PARTIAL** | BlockEvent id present; wiring verify | P2 |

## Sources (Minecraft Wiki unless noted; accessed 2026-12-15, pages may describe later versions - 1.21.50 scope filtered by changelog)
- Bedrock 1.21.50 / Garden Awakens: https://minecraft.wiki/w/1.21.50
- Game rule: https://Minecraft.wiki/w/Game_rule?oldid=3864412
- Trading: https://minecraft.wiki/w/Trading_interface
- Enchanting table: https://minecraft.wiki/w/Enchant_table
- Food/hunger: https://minecraft.wiki/w/Food#Starvation
- Commands: https://minecraft.wiki/w/Cheat
- Simulation distance: https://minecraft.wiki/w/Simulation_Distance
- Block update detector / observer Bedrock: https://minecraft.wiki/w/Tutorial:Block_update_detector
- Raid: https://Minecraft.wiki/w/Raid?curid=102577&diff=3838832&oldid=3805918
- Iron golem: https://minecraft.wiki/w/Iron_Golems
- Structure: https://minecraft.wiki/w/Structure
- Nether portal: https://minecraft.wiki/w/Nether_Portal
- Cauldron: https://Minecraft.wiki/w/Caldron
- Effect ids: https://minecraft.wiki/w/Mob_effect
- Dispenser: https://minecraft.wiki/w/Dispencer
- Anvil mechanics: https://minecraft.wiki/w/Anvil_mechanic
- Map: https://minecraft.wiki/w/Map#Starting_map
Trial chambers/vault numbers cross-checked against wiki-derived loot/spawner tables in search results (14-block activation, 50% key, 30% ominous key, 30-min cooldown, heavy core 7.5%).

## Phone test script for P0 rows
1. Creative: /effect give trial_omen/raid_omen/wind_charged - icon + name correct, no wrong effect.
2. Drink ominous bottle V in village: raid omen 30s, milk cancels; repeat: waves = difficulty only.
3. /locate structure trial_chambers, enter, spawner waves, key, vault once, ominous repeat.
4. Pale garden at night: eyeblossom open, creaking spawns, hit it, resin + particles to heart, break heart.
5. Dimension change + join: no black screen, poses visible to second client (bow/shield/eat/sleep/swim).

