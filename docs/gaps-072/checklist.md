# velors 0.7.2 — comprehensive inventory / checklist (code as-is, 0.7.1 tree)

Created 2026-12-15 (worker E) as the inventory base for the 0.7.2 final report. **No code was edited for this file.** Snapshot: 2026-12-15 ~13:21 Asia/Tehran, `Cargo.toml` version **0.7.1**, Bedrock 1.21.50 / protocol 766, RakNet 11, UDP 19132, offline login. Source tree at audit time: 29 `src/*.rs` files, ~92,395 lines, 349 `#[test]` in `src/` + 1 join integration test. Concurrent 0.7.2 workers began editing `src/` during this audit (first seen ~13:23 Tehran) — those in-flight changes are **not** reflected here; re-grep evidence lines before citing at ship time.

## How to read this (do not overclaim)
- **IMPLEMENTED** = a real code path exists and is wired into the game/server path (grep/read evidence given). It does **not** mean phone-verified or vanilla-exact.
- **PARTIAL** = logic/table exists but unwired, approximated, subset-only, or phone-failed/unproven. The evidence says which.
- **MISSING** = no implementation found in `src/` (grep/doc evidence given).
- A row only becomes *proven* when its **Phone/client test** passes on EXBY's real Bedrock 1.21.50 client (fresh + existing world, relog/restart where persistence matters) and the result is recorded with version + seed/coords. Internal/unit/gophertest passes never close a row alone.
- **Reference rule:** Horizon (horizon-rust, LGPL-3.0-or-later, same licence as velors) may be adapted with attribution — it is Java-shaped, so this is harmonization to Bedrock protocol/data, never a verbatim whole-codebase transplant. Pumpkin/PaperMC are GPL: behaviour/values reference only, no code copying. Where Java and Bedrock values differ, Bedrock 1.21.50 wins.
- Supersedes `docs/gaps-071/checklist.md` (579 rows, 0.7.0 tree) for status; that file remains the detailed per-detail phone-test list. `docs/VANILLA_GAPS.md` (2026-12-14) is partially stale.

## Counts
- **Total inventory items: 263**
- IMPLEMENTED: 52 (19%)
- PARTIAL: 190 (72%)
- MISSING: 21 (7%)

| Section | Items | Implemented | Partial | Missing |
|---|---:|---:|---:|---:|
| 1. Generation — climate, terrain, caves, ores, decoration | 24 | 8 | 10 | 6 |
| 2. Structures & villages | 25 | 2 | 21 | 2 |
| 3. Blocks — registry, place/break, block tick | 21 | 3 | 17 | 1 |
| 4. Items — registry, use, tools, weapons, food, potions, enchants | 26 | 5 | 21 | 0 |
| 5. Containers, crafting & stations | 18 | 7 | 11 | 0 |
| 6. Mobs & AI (81 MOB_DEFS) | 27 | 2 | 25 | 0 |
| 7. Villagers, trade, raids, POI | 10 | 0 | 10 | 0 |
| 8. Survival, player physics & vitals | 15 | 2 | 13 | 0 |
| 9. Redstone | 10 | 1 | 9 | 0 |
| 10. Dimensions, portals & endgame | 10 | 2 | 8 | 0 |
| 11. Multiplayer, chat, PvP & social | 11 | 0 | 7 | 4 |
| 12. Commands, gamerules, selectors | 12 | 1 | 9 | 2 |
| 13. Plugin API | 14 | 5 | 7 | 2 |
| 14. Packets, RakNet & network | 12 | 4 | 7 | 1 |
| 15. Persistence, config & console | 15 | 6 | 7 | 2 |
| 16. Performance, platforms & builds | 13 | 4 | 8 | 1 |

## P0 phone gates carried into 0.7.2 (from EXBY verdicts, code claims do not override)
1. Trapdoor/door/gate: hand toggle both ways + generated closed + redstone edge (0.7.0 PHONE-FAIL, 0.7.1 fix claimed, retest pending).
2. Chest/container open + contents on phone, placed and generated (0.7.0 PHONE-FAIL, actor-id -1 fix claimed).
3. Chunk streaming under load: fly/sprint/teleport, no stall/holes (0.7.0 PHONE-FAIL, pruning fix claimed).
4. Mob AI vanilla feel per family + village alive (POI/trade/sleep/work).
5. Trees/generation look vanilla; fall damage + mob death animation/loot.
6. Black-screen guard: heavy join packets staggered after PLAYER_SPAWN; APK contains fresh native lib (verify-dist).
7. No GitHub push/release until EXBY confirms the version on his phone.

## 1. Generation — climate, terrain, caves, ores, decoration
- **Horizon/Pumpkin reference:** Horizon horizon-world density router/aquifer/surface/carver stage order (LGPL, adapt w/ attribution); Pumpkin density-function noise router + quart biome blending + placed-feature modifiers (GPL, behaviour ref only)
- **Phone/client test to prove (section):** Phone: fresh world, fixed seed; fly 1000+ blocks each direction + /locate biome checks; compare same seed/coords vs BDS 1.21.50 screenshots; relog and confirm chunks identical

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 1 | Seed rules: empty=random+persisted seed.txt, numeric=exact, text=Java hashCode | **IMPLEMENTED** | docs/GENERATION.md seed rules; src/config.rs level-seed; src/server.rs seed persistence |
| 2 | Overworld height range -64..319, 24 subchunks, paletted LevelChunk encoding | **IMPLEMENTED** | src/worldgen.rs:68-70 MIN_Y/MAX_Y/SUBCHUNKS, paletted_storage_into |
| 3 | Climate noise: Xoroshiro128++ + MD5 positional split, NormalNoise (temp/humidity/cont/erosion/ridge/offset), quart sampling | **IMPLEMENTED** | src/vanilla_noise.rs; src/worldgen.rs header + Gen; docs/GENERATION.md §1 |
| 4 | Biome selection: quantized 6-D parameter-point nearest search incl. depth axis | **PARTIAL** | src/biome_params.rs:1-60 — points generated from published bands, offsets all 0, vanilla ~7.6k merged list NOT transcribed |
| 5 | Overworld biome id table (65 BIOME_* consts incl. pale_garden 193, cherry_grove 192, mangrove 191, deep_dark 190, lush/dripstone caves) | **IMPLEMENTED** | src/worldgen.rs:73-135 BIOME_* consts (counted 65) |
| 6 | Cave biomes via depth (lush 0.2-0.9, dripstone, deep dark depth 1.1) + cave decoration | **PARTIAL** | src/biome_params.rs header; src/worldgen.rs cave decoration; positions/RNG not BDS-exact |
| 7 | Terrain: final_density stack (sloped cheese, base_3d_noise, entrances/spaghetti/noodle/pillars, slides, squeeze, 4x8x4 cells) | **PARTIAL** | src/density.rs final_density_with_beardifier:828ff; src/terrain_splines.rs; docs/GENERATION.md metrics: height-exact 53.4%/37.1%/96.7% by seed — NOT byte-exact |
| 8 | Beardifier / structure terrain adaptation | **MISSING** | src/density.rs:828 beardifier term exists but always 0.0; docs/GENERATION.md:65,146 |
| 9 | Aquifer system (cells, barriers, fluid levels, preliminary surface level consumer) | **MISSING** | src/worldgen.rs:18-20 admitted; docs/GENERATION.md §3 — approximated: sea water to y=62, lava below y=-54, hash pockets |
| 10 | Vanilla material-rule surface tree (stone/water depth, clay bands, exposed-face rules) | **MISSING** | docs/GENERATION.md §4 — hand-coded surface_profile per biome instead |
| 11 | Surface profiles: per-biome top/filler, badlands bands, deepslate gradient y0..7, bedrock floor gradient | **PARTIAL** | src/worldgen.rs surface_profile; docs/GENERATION.md §4 |
| 12 | Ocean/river water level (top water block y=62, SEA_LEVEL datum 63) | **IMPLEMENTED** | src/worldgen.rs header; src/config.rs SEA_LEVEL; BDS metric improvement recorded docs/GENERATION.md |
| 13 | Carvers (cave/canyon ellipsoid-step walk, vanilla prob/y-ranges) | **PARTIAL** | src/worldgen.rs underground features; own walk + PyRandom seeding, not vanilla carver RNG |
| 14 | Stone blobs + ores in vanilla order, attempts/y/targets, air-exposure discard | **PARTIAL** | src/worldgen.rs header; ellipsoid shapes not vanilla sphere-segment blobs (docs/GENERATION.md §5) |
| 15 | Large copper/iron ore veins | **MISSING** | docs/GENERATION.md:146 known gap; no vein code in src/worldgen.rs |
| 16 | Amethyst geodes, dungeons, underwater disks | **PARTIAL** | src/worldgen.rs underground features (docs/GENERATION.md §5); placement RNG approximated |
| 17 | Trees/vegetation decoration per-biome densities + survival validation + fix_chunk pass | **PARTIAL** | src/worldgen.rs decorate/validate_chunk_features; src/features.rs:471 fix_chunk; RNG = PyRandom invented salts, positions never match BDS |
| 18 | Tree shapes/placers (0.7.1 Horizon placer fixes claimed) | **PARTIAL** | src/worldgen.rs tree code; EXBY 0.7.0 verdict: some trees broken/non-vanilla — phone retest pending |
| 19 | Flat generator + generator toggles (caves/ores/decoration/generation on-off) | **IMPLEMENTED** | src/config.rs generator/caves-enabled/ores-enabled/decoration-enabled/enable-generation keys |
| 20 | Chunk cache + packet cache, edit overlay invalidation | **IMPLEMENTED** | src/server.rs:163-210 World DashMaps; :390 set_block invalidates |
| 21 | Generation metrics tooling (gen_dump vs BDS harvest compare) | **IMPLEMENTED** | examples/gen_dump.rs, gen_metrics.rs; tools/bds-compare/; docs/GENERATION.md metrics table |
| 22 | Byte-for-byte Mojang generation | **MISSING** | Explicitly not claimed: docs/GENERATION.md:3 'vanilla-like, not byte-for-byte'; biome ~95%, land height main gap |
| 23 | Horizon generation code copied/adapted | **MISSING** | docs/GENERATION.md Horizon section: studied only, no Horizon code copied in generation modules (independent implementations) |
| 24 | fillbiome biome overrides in chunks | **PARTIAL** | src/commands.rs COMMAND_STATUS fillbiome: stored+sent, terrain/decoration do not regenerate |

## 2. Structures & villages
- **Horizon/Pumpkin reference:** Horizon horizon-world structure/jigsaw + POI (LGPL adapt); Pumpkin structure placement behaviour ref (GPL)
- **Phone/client test to prove (section):** Phone: /locate each structure, travel there, walk through doors/trapdoors, open every chest, check loot/spawners/villagers, relog + restart and re-check (no duplication/loss)

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 25 | Placement: Java random_spread spacing/separation/salt table (15 STRUCTURES entries) | **PARTIAL** | src/structures.rs:3721 STRUCTURES (village 34/8 … ancient_city, trail_ruins); centre biome/height predicate only, Bedrock RNG closed |
| 26 | Embedded vanilla templates + Java->Bedrock conversion (947 palette entries, rotations/mirrors) | **IMPLEMENTED** | src/structures.rs:49-440 decode_template_blob/java_to_bedrock; data/vanilla_templates.bin.b64, dimension_templates.bin.b64 |
| 27 | Jigsaw assembly (village/ancient city/trail ruins/bastion/end city) | **PARTIAL** | src/jigsaw.rs assemble:338; synthetic edge connectors — templates carry no jigsaw blocks (docs/GENERATION.md §7); connector shapes approximate (structures.rs:2086) |
| 28 | Village (buildings, paths, POI records, villagers, loot) | **PARTIAL** | src/structures.rs:2659 build_village_with_records, PoiRecord:1037; EXBY verdicts: doors/trapdoors generated open (0.7.0), alive-ness unproven on phone |
| 29 | Desert temple / jungle temple (traps, loot) | **PARTIAL** | src/structures.rs:2822/2889 builders; trap wiring via redstone/block_tick unproven on phone |
| 30 | Pillager outpost (20% freq, village exclusion) | **PARTIAL** | src/structures.rs:2940, STRUCTURES chance 0.2 |
| 31 | Woodland mansion | **PARTIAL** | src/structures.rs:3004 build_mansion |
| 32 | Ocean monument (elder guardians, sponge rooms) | **PARTIAL** | src/structures.rs:3113; elder_guardian in MOB_DEFS; mining fatigue aura unverified |
| 33 | Ocean ruin / shipwreck (loot, buried-treasure maps) | **PARTIAL** | src/structures.rs:3173/3225; loot tables containers.rs roll_loot_table |
| 34 | Igloo (basement, villager cure setup) | **PARTIAL** | src/structures.rs:3268 |
| 35 | Witch hut (witch + cat spawn) | **PARTIAL** | src/structures.rs:3303; spawn rules in entities.rs unverified |
| 36 | Ruined portal (overworld + nether) | **PARTIAL** | src/structures.rs:3360; src/dimensions.rs:1052 |
| 37 | Mineshaft (corridors, rails, cave-spider spawners, loot carts) | **PARTIAL** | src/structures.rs:3391; region approx 8x8@23% instead of per-chunk 0.4% (comment :3733) |
| 38 | Stronghold (portal room, library, silverfish spawner) | **PARTIAL** | src/structures.rs:3441 build_stronghold — NOT in STRUCTURES placement table; locate/placement path must be verified |
| 39 | Ancient city (sculk, warden summoning, loot) | **PARTIAL** | src/structures.rs:3519; warden in MOB_DEFS; sculk shrieker/sensor chain partial (redstone sculk_signal) |
| 40 | Trail ruins (suspicious gravel, brush loot) | **PARTIAL** | src/structures.rs:3607; brush logic items.rs |
| 41 | Fossil | **PARTIAL** | src/structures.rs:3672; region approximation, vanilla is placed feature (:3739) |
| 42 | Trial chambers (trial spawner/vault gameplay) | **MISSING** | Only state-name conversion src/structures.rs:778-789; no builder/placement (docs/GENERATION.md:146) |
| 43 | Buried treasure | **MISSING** | docs/GENERATION.md:146; grep buried_treasure = doc mention only |
| 44 | Structure loot tables + fallback tables, fill on first open, no re-roll | **PARTIAL** | src/structures.rs:1339-1480 loot_table_for_*; src/containers.rs:794-864 loot_table_names/roll_loot_table/fill_loot; generic fallbacks admitted |
| 45 | Spawner records (mob type per context) + spawner ticking | **PARTIAL** | src/structures.rs:1083 SpawnerRecord, spawner_mob_for:1482; tick path in server/entities unverified on phone |
| 46 | Block-entity records from structures (chests/signs/beds/POI) materialised per chunk | **IMPLEMENTED** | src/structures.rs:1112-1200 StructureRecords/finalize; src/server.rs materialise_chunk (do_open_container:5789) |
| 47 | Structure doors/trapdoors/gates spawn closed | **PARTIAL** | 0.7.1 claimed fix (structures conversion); EXBY phone verdict pending — was PHONE-FAIL in 0.7.0 |
| 48 | Nether fortress / bastion remnant | **PARTIAL** | src/dimensions.rs:866 build_fortress (procedural), :978 build_bastion (templates); origins PyRandom not vanilla spacing |
| 49 | End city + ship, chorus, gateway ring | **PARTIAL** | src/dimensions.rs:1070 build_end_city, :1209 gateway ring comment |

## 3. Blocks — registry, place/break, block tick
- **Horizon/Pumpkin reference:** Horizon horizon-world level/{ticks,update,survive,fluids,falling,growth} (LGPL adapt); Pumpkin block behaviour/state ref (GPL)
- **Phone/client test to prove (section):** Phone: place/break every block family in survival+creative, silk/fortune variants, support-removal cascades, fluids/fire/growth watched over minutes, relog persistence

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 50 | Block registry: 1254 block rows, state keys/types, runtime-id hashing (15162 states verified 0.7.1 diag) | **IMPLEMENTED** | data/block_registry.txt (1256 lines); src/registry.rs |
| 51 | Block placement (facing, slab/stair/log orientation, multi-block doors/beds/plants) | **PARTIAL** | src/server.rs handle_use_item_data:10501/interact_block:11443; orientation edge cases phone-unverified |
| 52 | Block breaking progress (hardness/tool tier/efficiency/airborne penalty) | **PARTIAL** | src/items.rs destroy_speed/break_ticks (Horizon formula, test vectors pass) NOT wired in server.rs (grep=0) — server still uses older dig path |
| 53 | Block drops (plain/silk/fortune, crops, leaves, gravel flint, door/bed halves) | **PARTIAL** | src/block_tick.rs:1719 pop_drops_full NOT wired in server.rs (grep=0); older pop_drops:754 path live |
| 54 | Scheduled ticks + neighbour updates + support/survival rules | **IMPLEMENTED** | src/block_tick.rs:306-369 BlockTickEngine schedule/on_block_changed/tick; wired via server tick_world |
| 55 | Random ticks: crops, saplings, leaves decay, ice/snow, farmland, grass, copper oxidation, coral, column plants | **PARTIAL** | src/block_tick.rs:1272 random_tick; leaf decay = cube-scan approx (:1576), rates phone-unverified |
| 56 | Fluid flow water/lava (levels, falling, source creation, lava+water interactions, nether speed) | **PARTIAL** | src/block_tick.rs:796-847 FluidKind/fluid_info/fluid_delay + flow in tick; exact Bedrock flow rules unverified |
| 57 | Fire spread/burnout, infiniburn, flammability table | **PARTIAL** | src/block_tick.rs:1104-1153 flammability/is_infiniburn; dofiretick gamerule |
| 58 | Falling blocks (sand/gravel/anvil/concrete powder, landing, anvil damage) | **PARTIAL** | src/block_tick.rs is_gravity_block:534 + Effect falling entity; server execution unverified |
| 59 | Rails: shapes/slopes, powered/activator/detector behaviour | **PARTIAL** | src/block_tick.rs:541-595 rail_direction; redstone powered-rail output; minecart physics partial (see mobs/vehicles) |
| 60 | Doors/trapdoors/fence gates hand toggle + collision + sounds | **PARTIAL** | src/items.rs hand_toggleable; src/server.rs ToggleOpen; redstone edge-trigger fix 0.7.1 — EXBY phone: 0.7.0 trapdoor opens won't close, retest pending |
| 61 | Iron door/trapdoor redstone-only; copper hand-toggle | **PARTIAL** | src/items.rs:567 hand_toggleable excludes iron_; phone unverified |
| 62 | Beds: sleep, respawn point, night skip %, monsters-nearby, nether/end explosion | **IMPLEMENTED** | src/server.rs:10832-10889 bed use, :15322 night skip; src/player.rs:690-708 can_sleep/required_sleepers/monster_blocks_sleep |
| 63 | Cake / composter / cauldron / beehive / berries / cocoa / respawn anchor hand use | **PARTIAL** | Live inline src/server.rs:10974-11182; newer pure logic block_tick.rs:1827-1899 NOT wired (grep server=0) — behaviour may differ from vanilla tables |
| 64 | Signs/banners/beds block-entity data + editing UI | **PARTIAL** | src/containers.rs Sign/Bed/Banner kinds (0 slots); sign text edit packet path unverified (grep sign_edit=0) |
| 65 | Note block pitch/instrument, bell, jukebox discs | **PARTIAL** | src/redstone.rs:142 note_instrument, note_click:306; containers Jukebox kind; disc playback phone-unverified |
| 66 | Sculk sensor/shrieker/catalyst, calibrated sensor | **PARTIAL** | src/redstone.rs:1249 sculk_signal; vibration event system completeness unverified |
| 67 | Command block / structure block / jigsaw block / light block / barrier (creative/op blocks) | **PARTIAL** | grep: command_block 23 hits, structure_block 4, light_block 9, barrier 5 in src/; full editor UI + execution unverified; jigsaw_block=0 MISSING as block |
| 68 | Block light / sky light propagation model | **MISSING** | No light engine: src/entities.rs:9029 light_level is approximate spawn check only; config lighting-enabled toggles that approx |
| 69 | Explosion block destruction (TNT/creeper/bed/anchor, resistance, drops %) | **PARTIAL** | src/server.rs explosion paths + block_tick effects; vanilla yield/resistance unverified |
| 70 | Piston-moved block entities, sticky adhesion (slime/honey) | **PARTIAL** | src/redstone.rs:1049-1240 piston rules; see redstone section |

## 4. Items — registry, use, tools, weapons, food, potions, enchants
- **Horizon/Pumpkin reference:** Horizon crates/horizon-items component tables (LGPL adapt, Bedrock values); Pumpkin item behaviour ref (GPL)
- **Phone/client test to prove (section):** Phone: creative menu scroll all tabs, give/use every item family in survival, durability/XP/tooltip checks, relog with items in inventory/chest/shulker/bundle

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 71 | Item registry: 1789 rows, 84 spawn eggs, stack sizes, aux/meta | **IMPLEMENTED** | data/item_table.txt counted; src/registry.rs; src/packets.rs max_stack_size |
| 72 | Creative menu content + tab/family ordering, pick-block | **IMPLEMENTED** | src/inventory.rs creative logic; src/gameplay.rs creative_sort_key; packets CreativeContent 0x91 |
| 73 | Item-use classification for every registered item (0 Unknown audit) | **IMPLEMENTED** | src/gameplay.rs ItemUse/classify_item_use; docs/VANILLA_GAPS.md audit |
| 74 | Spawn eggs (84) + entity-place items (armor stand/boat/minecart/frame/painting/end crystal) | **PARTIAL** | src/gameplay.rs spawn_egg_entity; server placement; generic spawn_egg NBT entity not guessed |
| 75 | Tools: tiers, mining speed, harvest levels, durability, unbreaking | **PARTIAL** | src/items.rs ToolDef/destroy_speed (Horizon mining formula) unwired; server held-tool path live but older approx |
| 76 | Weapons melee: damage, crits, sweep (Bedrock rules), knockback enchant | **PARTIAL** | src/gameplay.rs weapon_damage/knockback; mace fall smash + wind burst partial |
| 77 | Bow/crossbow/trident: draw/charge, arrows, loyalty/riptide/channeling, multishot/piercing | **PARTIAL** | src/items.rs crossbow/trident tables; server use_item_air:12023; arrow damage/enchant application admitted approx in VANILLA_GAPS (verify current) |
| 78 | Shield blocking + axe disable + banner-on-shield | **PARTIAL** | src/items.rs shield_blocks; shield_pattern grep=0 — banner shield likely missing |
| 79 | Armor + toughness + EPF + resistance damage math, armor equip/swap, elytra slot | **IMPLEMENTED** | src/gameplay.rs damage_after_armor; inventory armor slots |
| 80 | Elytra glide + firework boost + crash damage | **PARTIAL** | src/server.rs tick_glide (0.7.0); phone unverified |
| 81 | Food table (41 foods+milk: hunger/saturation/eat ticks/effects/returns) + eating path | **PARTIAL** | src/items.rs food_def; server eating; suspicious stew flower NBT not modelled |
| 82 | Potions: drink/splash/lingering, effects, tipped arrows, modifiers/corruption | **PARTIAL** | src/items.rs POTIONS (44 kinds); containers brew_transform; CraftingData potion recipes completeness unverified |
| 83 | Item cooldowns (ender pearl, chorus, shield, goat horn…) | **PARTIAL** | src/items.rs ItemCooldowns (Horizon cooldowns.rs) NOT wired in server.rs (grep=0) |
| 84 | Bundle contents (weight, insert/remove, persistence, UI) | **PARTIAL** | src/items.rs BundleContents unwired; server basic bundle src/server.rs:12223 per-player approx (player.rs:179), no item-NBT contents |
| 85 | Buckets/bottles fill+empty, milking, fish/axolotl buckets, powder snow | **PARTIAL** | src/items.rs bucket_fill/empty/bottle_fill; server wiring partial per VANILLA_GAPS 0.6.1 update |
| 86 | Tool right-click: hoe/shovel/axe strip+scrape+ wax/shears/bone meal/brush/fire charge | **PARTIAL** | src/items.rs item_on_block/stripped_variant; block_tick waxed_variant:1696; server interact paths |
| 87 | Name tag rename storage, lead attach/fence, saddle/armor equip, dyes (sheep/collar/shulker/sign) | **PARTIAL** | src/entities.rs tame/saddle/lead state; name-tag storage was GAP in VANILLA_GAPS — verify current wiring |
| 88 | Goat horn, spyglass, wind charge, ominous bottle, trial keys, recovery compass, maps | **PARTIAL** | src/items.rs item_air_use/ominous_bottle_effect/wind_charge_push; map_item grep=0 — filled-map rendering likely MISSING |
| 89 | Totem of undying rescue + effects | **IMPLEMENTED** | src/items.rs totem_effects; server damage_player path (0.6.1 wired claim) |
| 90 | Enchantments: 42 enchants, applicability/conflicts/max, Bedrock ids incl wind_burst38/density39/breach40 | **PARTIAL** | src/gameplay.rs enchant tables (0.7.1 ids fixed); sweeping_edge Java-only id None |
| 91 | Enchanting table: costs/options/seed reroll/bookshelves | **PARTIAL** | src/gameplay.rs enchant_table_costs/select_table_enchants (Horizon enchant.rs) NOT wired (server grep=0); older server option path live src/server.rs:8711 |
| 92 | Anvil: combine/rename/repair, prior-work, too-expensive, wear stages | **PARTIAL** | Live src/server.rs:7179 anvil_output + degrade_anvil:7967; gameplay anvil_total_cost unwired |
| 93 | Grindstone: disenchant XP, curse retention | **PARTIAL** | Live src/server.rs:7259 grindstone_output (5/level approx :7273); gameplay grindstone_result unwired |
| 94 | Item NBT tooltip encode (enchants/name/lore visible on client) | **PARTIAL** | commands.rs COMMAND_STATUS enchant: 'client tooltip NBT is not encoded'; items.rs:177 NOT yet mapped in packets |
| 95 | Durability damage + break, mending (2 dur/XP), XP orb split/curve | **PARTIAL** | src/inventory.rs mending_repair/xp_orb_split/xp_total_for_level (0.7.1); wiring verify |
| 96 | Fishing loot + luck/lure, treasure/junk tables | **PARTIAL** | server fishing path; loot tables containers.rs |

## 5. Containers, crafting & stations
- **Horizon/Pumpkin reference:** Horizon horizon-world block entities + horizon-items recipes (LGPL adapt); PocketMine/gophertunnel container packet shapes (behaviour ref)
- **Phone/client test to prove (section):** Phone: open EVERY container placed+generated, take/put/shift-click/drag, close-reopen, walk away auto-close, break with contents, relog/restart contents intact, second player same chest

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 97 | Container kinds: 33 ContainerKind variants w/ slot counts + window types | **IMPLEMENTED** | src/containers.rs:52-165 (Chest…ChestBoat); window_type verified vs gophertunnel |
| 98 | Chest single/double/trapped: pairing, 54-slot dynamic content, blocked-by-above/cat rules | **PARTIAL** | src/containers.rs try_pair_chest/chest_blocked_by_above:928; server do_open_container:5784 — 0.7.1 actor-id -1 fix wired inline, EXBY phone retest pending (0.7.0 PHONE-FAIL) |
| 99 | ContainerOpen sequence as ONE batch (BlockActorData->Open->Content) | **PARTIAL** | src/packets.rs container_open_block_sequence exists but server grep=0 — open still split send_packet/sync_inventory/sync_container (interleave risk noted PARALLEL_NOTES 071) |
| 100 | Barrel/ender chest (per-player, uuid+name)/shulker box contents encode | **IMPLEMENTED** | src/containers.rs ender_slots_for:1495, shulker encode/decode:692-724 |
| 101 | Furnace/blast/smoker smelting+fuel+XP+progress bars (ContainerSetData) | **PARTIAL** | src/containers.rs tick_furnace:1200; src/crafting.rs fuel_ticks vanilla table + cook_xp (cook_xp unwired in server); server tick_containers |
| 102 | Brewing stand ticking, blaze-powder 20-brew fuel, recipes | **PARTIAL** | src/containers.rs tick_brewing:1264/brew_transform:1325; server brew fuel bookkeeping tick_containers |
| 103 | Hopper pull/push, lock by redstone, minecart/chest-boat containers | **PARTIAL** | src/containers.rs tick_hopper:1544/hopper_pull/push_slots; redstone hopper-lock output |
| 104 | Dispenser/dropper/crafter firing + slot toggle | **PARTIAL** | src/containers.rs dispense_one/crafter_craft:1063; redstone rising-edge outputs; dispenser_action items.rs |
| 105 | Crafting recipes: >900 total (shaped/shapeless/smelting/blasting/smoking/campfire/stonecutting/smithing), grid match/consume/preview/recipe-book plan | **IMPLEMENTED** | src/crafting.rs recipes():818, match_grid:829, plan_recipe_book_craft:1041; tests assert >900 recipes, >800 ids |
| 106 | CraftingData packet recipes (incl potion/container-change lists) | **PARTIAL** | src/packets.rs CraftingData 0x34; potion/container recipe lists were empty in VANILLA_GAPS — verify current |
| 107 | 2x2 inventory crafting + 3x3 table, stack-request craft actions | **IMPLEMENTED** | src/server.rs handle_item_stack_request:5140/handle_recipe_book:8420; inventory slot mapping header |
| 108 | Stonecutter / smithing (templates, trims) / loom (banner patterns) / cartography (maps/clone/lock) | **PARTIAL** | src/crafting.rs stonecut/smithing/trim:1123ff; server station previews:6843ff; map rendering partial |
| 109 | Enchanting/anvil/grindstone station UI + previews | **PARTIAL** | src/server.rs handle_station_request:8536, station previews anvil2/grindstone52/loom44/cartography; logic tables unwired (see items) |
| 110 | Beacon: pyramid levels, effect selection/validation, range/duration | **PARTIAL** | src/containers.rs:1004-1063 beacon_*; server application unverified |
| 111 | Lectern (book, page turn, comparator), jukebox, decorated pot, chiseled bookshelf, campfire cooking | **PARTIAL** | src/containers.rs bookshelf_interact/pot_insert/lectern_turn_page; campfire slots+tick |
| 112 | Container persistence (serialize/deserialize), break drops, viewers/lid, auto-close >8 blocks/dimension/death | **IMPLEMENTED** | src/containers.rs serialize:1653/deserialize:1700, should_auto_close:908; server tick_containers auto-close |
| 113 | Slot acceptance rules (fuel/output/brewing ingredient etc.) | **IMPLEMENTED** | src/containers.rs slot_accepts:500/can_place:554 |
| 114 | Comparator container signal (fullness) | **IMPLEMENTED** | src/containers.rs comparator_output:350; redstone container_signal:1242 |

## 6. Mobs & AI (81 MOB_DEFS)
- **Horizon/Pumpkin reference:** Horizon crates/horizon-client/src/mobs/{goals,brain,nav,path,target,visibility,stroll,hostile_sensor} (LGPL adapt — structure adapted, Java-shaped, harmonized to Bedrock; NOT verbatim transplant); Pumpkin entity AI behaviour ref (GPL)
- **Phone/client test to prove (section):** Phone: spawn-egg/summon each family, watch idle/wander/target/attack/flee/breed/tame/sleep 2+ min each, kill for drops/XP/death anim, relog persistence; compare feel vs BDS side by side

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 115 | MOB_DEFS roster: 81 mobs (pig…wither; hp/speed/dmg-by-difficulty/xp/category/behavior/size/follow/drops/food/burns/flies/fire-immune) | **IMPLEMENTED** | src/entities.rs:321-718 MOB_DEFS, test assert len==81 :11273 |
| 116 | Roster gaps vs Bedrock 1.21.50 (e.g. ender dragon/wither boss not in MOB_DEFS, handled as summoned; check: creaking/breeze/bogged/armadillo present) | **PARTIAL** | src/entities.rs MOB_DEFS list counted; dragon src/entities.rs:7837 summoned path |
| 117 | Goal selector: priority + MOVE/LOOK/JUMP/TARGET flag arbitration, non-interruptable goals | **IMPLEMENTED** | src/entities.rs header mob-AI round; GoalSelector |
| 118 | Brain: memories w/ expiry + sensors (nearest hostile/hurt-by/walk target), villager POI memories | **PARTIAL** | src/entities.rs brain section; memories read in tick (0.7.0 claim) |
| 119 | Pathfinding A* + token budget/priority (target/panic/fire, need-based), waypoint stuck timeout, hazard-guarded LOS steering | **PARTIAL** | src/entities.rs nav/path; PARALLEL_NOTES 071-mob-ai; budget under many mobs phone-unverified |
| 120 | Targeting: nearest villager prey (zombie/illagers), mob-head visibility halving, sneak/invisible scaling | **PARTIAL** | PARALLEL_NOTES 071-mob-ai; sneak/invisible PlayerView hook still open (server hook list) |
| 121 | Melee/ranged combat: circling in cooldown, strafe, skeleton/bogged/breeze/pillager shooting, witch potions, evoker fangs/vex | **PARTIAL** | src/entities.rs mob_ai; evoker fangs approximated as damage (:6908), no fang entity |
| 122 | Creeper fuse/explosion, charged, mob-head drops | **PARTIAL** | src/entities.rs Behavior::Creeper |
| 123 | Enderman teleport/dodge, block pickup, stare aggro, water/rain flee | **PARTIAL** | src/entities.rs Behavior::Enderman, EndermanDodge event |
| 124 | Spider climbing, cave spider poison, slime/magma split, silverfish/endermite | **PARTIAL** | src/entities.rs behaviors |
| 125 | Passive animals: wander, graze (sheep/cow/mooshroom/goat), follow food, breed, baby growth, egg laying, shearing/milking/dye | **PARTIAL** | src/entities.rs animal AI + PARALLEL_NOTES grazing; breeding hearts/XP phone-unverified |
| 126 | Taming/owner/sit/saddle/lead/ride (wolf/cat/horse/llama/camel/strider/pig), owner-follow packets | **PARTIAL** | src/entities.rs tame state; owner-follow packet hook open per PARALLEL_NOTES |
| 127 | Aquatic: swim, schooling, dolphin grace/lead-to-treasure, turtle home/eggs, axolotl play-dead, frog/tadpole, glow squid | **PARTIAL** | src/entities.rs Behavior::Swim + specials |
| 128 | Flying: bat, bee (pollinate/sting/anger), parrot, allay (item pickup/dance), phantom (insomnia swoop), ghast/blaze | **PARTIAL** | src/entities.rs specials; allay duplication unverified |
| 129 | Nether mobs: piglin barter/aggro/repellent memory, hoglin, strider, wither skeleton, zombified piglin anger | **PARTIAL** | src/entities.rs piglin/hoglin repellent flee memory (071) |
| 130 | Conversions: piglin/hoglin zombify, zombie->drowned, husk->zombie, skeleton->stray, villager<->zombie villager cure, lightning (witch/mooshroom/villager) | **PARTIAL** | src/entities.rs conversions (0.7.0 header) |
| 131 | Warden (sculk emergence, anger, sonic boom), breeze (wind charge, trial), creaking (heart link) | **PARTIAL** | src/entities.rs MOB_DEFS warden/breeze/creaking; sonic/heart mechanics depth unverified |
| 132 | Iron/snow golem (village defence, pumpkin, snowball, melt) | **PARTIAL** | src/entities.rs golem AI, patrol/golem anchor |
| 133 | Natural spawning: caps by category, light approx, biome spawn tables, despawn, persistence flags | **PARTIAL** | src/entities.rs:9025 light_level approx + spawn caps; no real block-light (see blocks) |
| 134 | Mob equipment/armor spawn odds, enchant odds, pickup loot, baby variants, jockeys | **PARTIAL** | src/entities.rs equipment/loot pickup; raid leader enchant odds :10677 |
| 135 | Death: corpse fall-over ~20 ticks, poof, drops+XP timing, looting/fire-aspect cooked drops | **PARTIAL** | src/entities.rs death_ticks; EXBY 0.6.5: no death animation — 0.7.x retest pending |
| 136 | Projectiles: arrow/trident/snowball/egg/pearl/fireball/shulker bullet/llama spit/wind charge physics+hit | **PARTIAL** | src/entities.rs projectile tick :1913-2286; loyalty return approximated by drop (:8746) |
| 137 | Item entities/XP orbs: merge, pickup delay, despawn, magnet | **PARTIAL** | src/entities.rs item entities; config item-despawn-seconds |
| 138 | Vehicles: boat/chest boat, minecart variants, rail physics, rider packets | **PARTIAL** | commands ride partial: SetActorLink, no vehicle physics (COMMAND_STATUS); boat wood variant collapses (VANILLA_GAPS) |
| 139 | Armor stand / painting / item frame / end crystal / falling block / TNT entities | **PARTIAL** | src/gameplay.rs entity-place; entities summoned tick |
| 140 | Bosses: ender dragon fight (circles/perch/crystals/XP fountain/egg/gateway), wither fight | **PARTIAL** | src/entities.rs:7837 dragon tick, :3389 death drops; no dragon_fight state machine (grep=0); wither in MOB_DEFS |
| 141 | Mob sounds/animations/metadata sync (baby, sitting, charged, variant skins) | **PARTIAL** | src/packets.rs SetActorData 0x27/Animate 0x2C; variant completeness unverified |

## 7. Villagers, trade, raids, POI
- **Horizon/Pumpkin reference:** Horizon villager_brain + raid.rs (LGPL adapt); Pumpkin villager/POI behaviour ref (GPL)
- **Phone/client test to prove (section):** Phone: live in a village 2 in-game days: claim bed/workstation, work/sleep/meet schedule, trade+restock+level up, cure zombie villager, trigger raid with omen, win/lose outcomes

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 142 | Professions (13+nitwit/unemployed) + workstation mapping + profession skins/levels | **PARTIAL** | src/structures.rs:1292 profession_for_workstation_block; src/entities.rs professions/trades :9490ff |
| 143 | Trade offers per profession/level, emerald economy, demand/price adjustments, gossip discounts | **PARTIAL** | src/entities.rs trading/gossip; persistence TradeOfferRecord src/persistence.rs:1030 |
| 144 | Trade UI packets (open, select, complete, close >8 blocks) | **PARTIAL** | src/server.rs trade_sessions + close_trade in tick_containers; phone: EXBY village-alive verdict pending |
| 145 | POI claiming: bed/workstation/bell tickets, valid range, release on break/death | **PARTIAL** | src/structures.rs PoiKind/PoiRecord:1002-1052 max_tickets/valid_range; entities brain POI |
| 146 | Daily schedule: work/meet/sleep, stroll around POI anchor, farming, breeding, door toggling | **PARTIAL** | src/entities.rs brain_activity/villager stroll (071); villager door toggling hook open |
| 147 | Restock (2x/day at workstation), trade locking | **PARTIAL** | src/entities.rs villager logic; timing unverified |
| 148 | Wandering trader + trader llamas spawn/despawn, offers | **PARTIAL** | src/entities.rs wandering trader spawners; MOB_DEFS wandering_trader/trader_llama |
| 149 | Illager patrols (daytime, captain banner, anchor) | **PARTIAL** | src/entities.rs:9601 patrol_spawn, velors:patrol tags |
| 150 | Raids: omen absorb, waves by difficulty, bonus wave, raider composition/riders, win/lose, hero of village | **PARTIAL** | src/entities.rs:10535-10800 raid (Horizon raid.rs adapted); bossbar tie-in unverified |
| 151 | Zombie villager curing (weakness+apple, discount), villager conversion odds by difficulty | **PARTIAL** | src/entities.rs conversions |

## 8. Survival, player physics & vitals
- **Horizon/Pumpkin reference:** Horizon horizon-client movement/physics (LGPL adapt); Paper player physics values behaviour ref (GPL); Bedrock values win where they differ
- **Phone/client test to prove (section):** Phone: survival run: sprint/jump/swim/fall heights measured, hunger drain, eat, effects, death+respawn, sleep, XP levels; creative flight; compare numbers vs vanilla

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 152 | Movement validation: PlayerAuthInput + MovePlayer, correct-move prediction, anti-cheat tolerance | **PARTIAL** | src/server.rs handle_move:4770/handle_auth_input:4855; packets CorrectPlayerMovePrediction 0xA1; rubber-band feel unverified |
| 153 | Walk/sprint/sneak speeds, auto-jump, jump, gravity/terminal velocity | **PARTIAL** | src/player.rs physics_step; client-authoritative feel, server checks partial |
| 154 | Fall damage formula + resets (water/cobweb/slime/hay/bed/honey/scaffold/powder snow) + feather falling | **PARTIAL** | src/player.rs:585-601 fall_damage_amount; EXBY 0.6.5 no fall damage — retest pending |
| 155 | Swim/sprint-swim/sink/exit water, drowning air 300 + bubble HUD | **PARTIAL** | src/player.rs:481 air; server tick_player_survival |
| 156 | Fire/lava burn, fire resistance, extinguish water/rain/cauldron | **PARTIAL** | src/server.rs tick_player_fire, :9143-9192 extinguish |
| 157 | Suffocation, void damage per dimension, freeze powder snow 140t, cactus/berry/magma/campfire contact | **PARTIAL** | src/player.rs:644-651 void/suffocation, :482 freeze |
| 158 | Hunger/saturation/exhaustion drain, starvation by difficulty, natural regen, peaceful regen | **IMPLEMENTED** | src/player.rs:487 exhaustion constants + survival tick; config hunger-enabled |
| 159 | Effects system: apply/tick/expire, HUD icons, milk/honey clear, beacon/ambient flags | **PARTIAL** | src/player.rs effects; packets MobEffect 0x1C; amplifier/duration sync unverified |
| 160 | XP: orbs, level curve, enchanting/anvil costs, death drop cap, mending | **PARTIAL** | src/inventory.rs xp curve (071); server XP sync UpdateAttributes |
| 161 | Death: drops (keepInventory), death screen/message, respawn point/anchor/bed, immediate respawn, hardcore | **PARTIAL** | src/server.rs damage_player:12715/handle_respawn:13039; packets Respawn 0x2D |
| 162 | Sleep: bed entry, % rule, night skip, insomnia/phantom reset, wake on damage | **IMPLEMENTED** | src/server.rs:15322-15355; src/player.rs begin_sleep:1094 |
| 163 | Shield blocking state, knockback taken/resist, hurt i-frames, attack cooldown (Bedrock) | **PARTIAL** | src/player.rs shield; src/gameplay.rs knockback |
| 164 | Gamemodes survival/creative/adventure/spectator + abilities sync (fly/build/mine/containers) | **PARTIAL** | src/packets.rs UpdateAbilities 0xBB/UpdateAdventureSettings 0xBC; spectate partial (COMMAND_STATUS) |
| 165 | Weather/time cycle: daylight, rain/thunder durations, lightning strikes, mob burn, sleep in thunder | **PARTIAL** | src/server.rs weather field + tick; LevelEvent weather; exact cycle lengths unverified |
| 166 | World border damage/warning (no wall rendering) | **PARTIAL** | src/commands.rs COMMAND_STATUS worldborder; src/server.rs tick_worldborder:15358 |

## 9. Redstone
- **Horizon/Pumpkin reference:** Horizon horizon-world level/{redstone,signals,signal_access,pistons,piston_push} (LGPL adapt, no verbatim copy); Pumpkin redstone behaviour ref (GPL); Bedrock rules: NO quasi-connectivity
- **Phone/client test to prove (section):** Phone: build lever->wire(15 decay)->lamp, torch inverter+burnout, repeater delays/lock, comparator container read, piston/sticky push 12, observer, plates, dispenser, TNT prime; timing vs vanilla tick counts

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 167 | Power model: strong/weak, wire decay + redstone_signal state writeback | **IMPLEMENTED** | src/redstone.rs:188-492 RedstoneEngine recompute; header |
| 168 | Sources: lever/button (wood/stone pulse)/plates (incl weighted)/tripwire/target/daylight/detector rail/sculk | **PARTIAL** | src/redstone.rs set_source:249/plate_update:266/daylight_signal:135/tripwire_signal:1258 |
| 169 | Torch inversion + burnout | **PARTIAL** | src/redstone.rs torch_attached:125 + toggle history |
| 170 | Repeater delay 1-4 + locking, comparator compare/subtract + container/back reading | **PARTIAL** | src/redstone.rs diode_output_dir:121/container_signal:1242; attached approx (:911) |
| 171 | Pistons: push/pull 12, slime/honey adhesion, immovable/breakable, head collision block | **PARTIAL** | src/redstone.rs:1049-1240 piston_set/rules; facing conventions flagged verify-on-phone (header) |
| 172 | Observer pulse, dispenser/dropper/crafter/note rising edges, TNT priming effect | **PARTIAL** | src/redstone.rs tick:354 Effects Dispense/PrimeTnt/NotePlay; server execution |
| 173 | Outputs: lamp, door/trapdoor/gate edge-trigger (iron level), powered rail, hopper lock | **PARTIAL** | src/redstone.rs recompute outputs; 0.7.1 edge-trigger fix — phone retest is P0 |
| 174 | Note block instrument/pitch + comparator/cake/composter/cauldron/lectern/beehive signals | **PARTIAL** | src/redstone.rs note_instrument:142; block_tick comparator helpers |
| 175 | Redstone tick scheduling/order, 0-tick/Bedrock update order fidelity | **PARTIAL** | src/redstone.rs tick(now) scheduled outputs; exact Bedrock order unverified |
| 176 | Command block execution on redstone (chain/conditional/repeat) | **PARTIAL** | grep command_block 23 hits src/; maxcommandchainlength gamerule; completeness unverified |

## 10. Dimensions, portals & endgame
- **Horizon/Pumpkin reference:** Horizon dimension/portal logic (LGPL adapt); Nukkit/PowerNukkitX staged generation studied (rewritten, dimensions.rs header); Pumpkin dimension ref (GPL)
- **Phone/client test to prove (section):** Phone: build+light nether portal both ways (coords /8), end portal with eyes, dragon fight, exit portal, gateway, respawn anchor, bed in nether, relog in each dimension

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 177 | Nether generation: 0..127, bedrock floor/ceiling, lava sea y31, 5 biomes, cavern density | **PARTIAL** | src/dimensions.rs:45-315; own Perlin FBM not vanilla density/climate (docs/GENERATION.md §8) |
| 178 | Nether biomes (wastes/soulsand/crimson/warped/basalt) + surface/features per biome | **PARTIAL** | src/dimensions.rs:49-55 NETHER_BIOMES, nether_biome_at:148 (2-D FBM nearest point) |
| 179 | End generation: main island, pillars, exit portal, spawn platform (100,49,0), void ring, outer islands, chorus | **PARTIAL** | src/dimensions.rs:61-65,466-539,1146 build_end_main_island; FBM outer islands |
| 180 | End biome reporting (single Bedrock End biome) | **IMPLEMENTED** | src/dimensions.rs BIOME_THE_END=9 header note |
| 181 | Nether portal frame detect/fill, axis, destination search/create, safe Y, cooldown, entity travel | **PARTIAL** | src/dimensions.rs:1679-1933 portal functions; server dimension travel; piglin/zombie portal behaviour unverified |
| 182 | End portal frame/eyes activation, end gateway teleport, dragon respawn ritual | **PARTIAL** | src/structures.rs stronghold portal room; dimensions gateway ring; respawn ritual unverified |
| 183 | ChangeDimension packet sequence + chunk resend + abilities/HUD restore, no black screen | **PARTIAL** | src/packets.rs ChangeDimension 0x3D; server travel path; phone unverified |
| 184 | Dimension toggles nether-enabled/end-enabled, per-dimension edits/containers/entities | **IMPLEMENTED** | src/config.rs keys; server dims[3] + edits[3] DashMaps |
| 185 | Respawn anchor charge/set/explode rules per dimension | **PARTIAL** | block_tick respawn_anchor_use:1899 unwired; server inline :11088 |
| 186 | Dragon egg teleport, end crystal explosion/heal beam | **PARTIAL** | src/dimensions.rs:1165 egg; server crystal handling :16515 |

## 11. Multiplayer, chat, PvP & social
- **Horizon/Pumpkin reference:** Horizon session/player sync (LGPL adapt); Pumpkin multiplayer packet order ref (GPL)
- **Phone/client test to prove (section):** Phone + second client: join/leave messages, see each other move/skin/equipment, chat/whisper, PvP hits/knockback, sleep %, container sharing, teleport, dimension split

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 187 | Join/leave, PlayerList + skins/persona/cape, AddPlayer/RemoveActor sync | **PARTIAL** | src/packets.rs PlayerList 0x3F/AddPlayer 0x0C/skin; skin-load-without-pause fix unverified |
| 188 | Entity visibility distance + spawn/despawn sync per player | **PARTIAL** | src/config.rs entity-visibility-distance; server entity sync in tick_world |
| 189 | Chat: broadcast, join/leave/death messages, /me /msg /tellraw, chat-enabled toggle | **PARTIAL** | src/server.rs handle_chat:4718; packets Text 0x09; muted/restrictions unverified |
| 190 | PvP: reach/dimension/gamemode validation, knockback, crits, pvp gamerule, friendly fire teams | **PARTIAL** | src/gameplay.rs PvP validation; team friendly-fire NOT implemented (COMMAND_STATUS team) |
| 191 | Permissions: op/deop, whitelist, ban/ban-ip/pardon, permission level sync + command visibility | **PARTIAL** | src/commands.rs op/whitelist/ban defs; config allowlist; join enforcement unverified |
| 192 | Max players, duplicate login, idle timeout kick, transfer packet | **PARTIAL** | src/config.rs max-players/player-idle-timeout; commands transfer partial |
| 193 | Scoreboard objectives/display packets, bossbar packets, title/actionbar, forms (modal) | **PARTIAL** | src/packets.rs scoreboard 0x6A-6C/BossEvent 0x4A/SetTitle 0x58; server ModalForm 0x64/0x65; criteria dummy/trigger only |
| 194 | Advancements/achievements criteria engine + UI | **MISSING** | src/commands.rs COMMAND_STATUS advancement: stored grant/revoke only, no criteria engine/UI |
| 195 | Recipe unlock toast/sync | **MISSING** | grep recipe_unlock in src = 0 (071 checklist #56) |
| 196 | Server-authoritative movement/input-permissions packets, fog/camera definitions | **MISSING** | grep server_authoritative/fog in src = 0; camera packet partial packets.rs |
| 197 | Education/NPC features | **MISSING** | grep education=0; npc 7 hits only (no NPC editor/dialogue system verified) |

## 12. Commands, gamerules, selectors
- **Horizon/Pumpkin reference:** Horizon command framework (LGPL adapt); Pumpkin/Paper command behaviour ref (GPL) — Java-only commands honestly partial/unsupported
- **Phone/client test to prove (section):** Phone+console: run every command in AvailableCommands autocomplete, selectors @a/@e/@p/@r/@s with filters, gamerule toggles observed in gameplay, permission denial for non-op

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 198 | Command registry: 87 COMMAND_DEFS with overloads/aliases/permission + AvailableCommands sync | **IMPLEMENTED** | src/commands.rs COMMAND_DEFS (87) + packets AvailableCommands 0x4C; staggered after spawn |
| 199 | Status honesty table: 52 full / 31 partial / 4 unsupported (datapack/function/publish/return) | **PARTIAL** | src/commands.rs header + COMMAND_STATUS table (35 entries listed) |
| 200 | Core full commands: gamemode/give/tp/time/weather/kill/clear/say/spawnpoint/difficulty/gamerule/list/kick/op/deop/whitelist/xp/seed/stop… | **PARTIAL** | src/commands.rs execute_command; per-command phone proof still required |
| 201 | Selectors + tokenizer + execute as/at/positioned/in/if/unless/run subset | **PARTIAL** | src/commands.rs tokenizer/selectors; execute partial per COMMAND_STATUS |
| 202 | World-edit: setblock/fill/clone/fillbiome/place/structure locate | **PARTIAL** | src/commands.rs World trait mutations + BlocksChanged effect; place template/jigsaw unsupported |
| 203 | summon (entity list incl dragon/wither/tnt/projectiles/displays), ride, spectate, damage, effect, enchant, item replace | **PARTIAL** | src/commands.rs SUMMONABLE_ENTITIES; ride/spectate/item partial per COMMAND_STATUS |
| 204 | scoreboard/bossbar/team/tag/trigger/advancement/recipe/data/loot/attribute | **PARTIAL** | COMMAND_STATUS partial entries quoted in checklist evidence |
| 205 | Server admin: plugins/version/restart/timings/tps/mspt/spark/paper/debug/jfr/perf/tick/reload/save-all | **PARTIAL** | src/commands.rs + server tps_mspt; restart re-exec partial, save-all JSON snapshot not vanilla folder |
| 206 | Gamerules: 26 defaults synced (dodaylightcycle…maxcommandchainlength) + set/query + GameRulesChanged | **PARTIAL** | src/packets.rs:353 default_gamerules counted 26; enforcement per rule varies (verify each) |
| 207 | Command blocks + chain length + commandblockoutput/sendcommandfeedback | **PARTIAL** | gamerules + command_block hits; execution depth unverified |
| 208 | Datapack/function/schedule-function execution | **MISSING** | COMMAND_STATUS datapack/function unsupported; config datapacks-enabled = scan only, loading later phase (config.rs:371) |
| 209 | Console executor for vanilla in-game commands | **MISSING** | src/main.rs:17-18 admitted: vanilla commands have no console executor, reported honestly |

## 13. Plugin API
- **Horizon/Pumpkin reference:** Horizon/Paper/PocketMine/Endstone plugin model shape (design refs); velors own JSON API — no code copied claim
- **Phone/client test to prove (section):** Desktop+phone: install hello-python/php/go/rust examples, enable/disable/reload live, cancel block-break/chat, custom command in autocomplete, form/scoreboard/bossbar on phone, slow plugin deadline strike

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 210 | API v0.1 + native ABI v1, manifest velors-plugin.toml, api version ranges (^/~/x/comparators) | **IMPLEMENTED** | src/plugins.rs:78-127 PLUGIN_API_VERSION/NATIVE_ABI_VERSION/api_compatible |
| 211 | Lifecycle load->enable->disable, dependency ordering, reload + reload_changed (hot) | **PARTIAL** | src/plugins.rs:1110 load_all/1398 enable/1524 reload/1669 reload_changed; native reload needs restart (header) |
| 212 | Transports: subprocess JSON-RPC stdio (Python/PHP/Go) desktop | **IMPLEMENTED** | src/plugins.rs header + subprocess handling; examples/plugins/hello-{python,php,go} |
| 213 | Transport: native cdylib C ABI (Rust/C, trusted, libloading) | **PARTIAL** | src/plugins.rs header; cannot unload, segfault kills server (panic=abort) |
| 214 | Transport: WASM | **MISSING** | src/plugins.rs:548-552,892 recognised in manifest, not yet implemented, fails honestly |
| 215 | Android plugin transport (subprocess/native) | **MISSING** | src/plugins.rs:713 platform_plugin_support guards off with log; APK has no interpreter, exec/.so restricted |
| 216 | Events before (cancellable/mutable/priority/ignore_cancelled) + after (observe), custom events | **PARTIAL** | src/plugins.rs:2104 fire_before/2176 fire_after; server dispatch :2757 — event catalogue coverage per gameplay action must be audited (block.break/player.chat/entity.damage… present) |
| 217 | Host calls: world/player/entity read+write queued actions, chat/title/forms/scoreboard/bossbar, command dispatch | **PARTIAL** | src/plugins.rs:2731 handle_host_call + capability list :95; reads fail not_available: honestly |
| 218 | Capabilities gating (19 known) — legacy unrestricted when absent | **PARTIAL** | src/plugins.rs:95 KNOWN_CAPABILITIES; not an OS sandbox (header) |
| 219 | Deadlines: default 250ms, cap 1000ms, event budget 250ms, watchdog, 3-strike auto-disable | **IMPLEMENTED** | src/plugins.rs:83-86 constants + header |
| 220 | Scheduler tick/async later+timer+cancel, services registry, permissions nodes grant/revoke, KV store, per-plugin config+data, tagged logger | **PARTIAL** | src/plugins.rs scheduler/services/permissions/KV host calls |
| 221 | Plugin commands in AvailableCommands + console commands + /plugins management | **IMPLEMENTED** | src/plugins.rs:2272 all_commands/command_defs, :3482 plugins_command; main.rs console routing |
| 222 | SDKs + tutorials: Rust/Python/PHP/Go | **IMPLEMENTED** | sdk/{rust,python,php,go}; docs/tutorials/plugin-{rust,python,php,go}.md; docs/PLUGINS.md |
| 223 | Transactional hot reload / state migration guarantee | **PARTIAL** | reload_changed exists; transactional guarantee claimed 0.7.0, needs plugin-state phone/desktop proof |

## 14. Packets, RakNet & network
- **Horizon/Pumpkin reference:** gophertunnel/PocketMine packet layouts (behaviour ref); Pumpkin login/play order ref (GPL); Horizon session handling (LGPL adapt)
- **Phone/client test to prove (section):** Phone: cold join, rejoin, wrong-version client, slow/lossy network, join under load, dimension change, long session — no black screen/hang/desync; gophertest scenario suite green

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 224 | RakNet protocol 11: offline ping/pong MOTD, OCR1/OCR2, MTU, frame-sets, split/reassembly, ACK/NACK, batch 0xFE + deflate | **IMPLEMENTED** | src/raknet.rs header + ids; src/codec.rs |
| 225 | Bedrock protocol 766 packet ids: ~82 PK_* consts (login..serverbound loading screen 0x138) | **IMPLEMENTED** | src/packets.rs:27-109 counted; server ModalForm/PlayerEnchantOptions/AddPainting extra |
| 226 | Login: offline mode, StartGame, PlayStatus PLAYER_SPAWN, chunk radius, publisher update | **PARTIAL** | src/server.rs handle_login:4010; online/Xbox identity + encryption handshake unverified (grep encryption=1) |
| 227 | Heavy join packets staggered ~3s after PLAYER_SPAWN (AvailableCommands/CreativeContent/PlayerList/CraftingData) — black-screen rule | **IMPLEMENTED** | src/server.rs tick_join_packets:14919; regression guard P0 every release |
| 228 | Chunk streaming: queue nearest-first, budgets, watched-section diff + sent_chunks pruning (0.7.1 stall fix) | **PARTIAL** | src/server.rs:4192-4460 queue_chunks/flush_all_chunk_queues + pruning; EXBY 0.7.0 chunks stall PHONE-FAIL, retest pending |
| 229 | Inventory sync: InventoryContent/Slot, ItemStackRequest/Response, legacy transactions, cursor rescue | **PARTIAL** | src/server.rs handle_item_stack_request:5140/handle_inventory_transaction:5304; src/inventory.rs slot mapping |
| 230 | Container packets: Open(-1 block)/Close/SetData/BlockActorData/dynamic container ids | **PARTIAL** | src/packets.rs container_open_block_*; server inline -1 fix; single-batch sequence unwired |
| 231 | Entity packets: AddActor/AddPlayer/MoveAbsolute/SetActorData/Motion/Link/Animate/ActorEvent/Remove | **PARTIAL** | src/packets.rs ids 0x0C-0x2C; metadata completeness unverified |
| 232 | Resource/behavior pack offer/stack/send + client response | **MISSING** | Packets ids exist (0x06-0x08) but config.rs:372-373 pack sending/loading = later phase, scan only |
| 233 | Compression threshold/enabled, max packet size, network threads | **IMPLEMENTED** | src/config.rs network-compression-*/max-packet-size/network-threads; player Outbound SetCompression |
| 234 | Unknown/unimplemented packet handling (ignore, no crash) | **PARTIAL** | src/server.rs:4006 unknown/unimplemented: ignore |
| 235 | Sounds/particles/level+block events sync (PlaySound/StopSound/SpawnParticle/LevelEvent/BlockEvent) | **PARTIAL** | src/packets.rs ids 0x19/0x1A/0x56/0x57/0x76; coverage per action unverified |

## 15. Persistence, config & console
- **Horizon/Pumpkin reference:** Horizon/Pumpkin config+console behaviour ref (GPL ref only; rustyline console Pumpkin-style); velors own JSON snapshot format (not vanilla LevelDB)
- **Phone/client test to prove (section):** Phone+desktop: build/edit/trade/enchant, stop server (graceful + kill -9), restart, verify world/player/containers/entities/ender chest; corrupt a file and check recovery; edit every config key

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 236 | Atomic writes + backup + validated read + quarantine + stale-tmp cleanup | **IMPLEMENTED** | src/persistence.rs:141-340 atomic_write/read_validated/quarantine |
| 237 | Snapshot manifest write/verify/recover (multi-file set) | **IMPLEMENTED** | src/persistence.rs:1716-1938 write_snapshot_set/verify/recover |
| 238 | Instance lock (single server per data dir) | **IMPLEMENTED** | src/persistence.rs:342 acquire_instance_lock; velors.lock |
| 239 | Player records: position/inventory/armor/ender/XP/effects/gamemode/spawn/enchant seed/bundle/custom names | **PARTIAL** | src/persistence.rs:680 PlayerRecord encode/decode; server save/load :2907-3062; bundle per-player approx |
| 240 | Entity/villager/trade records + structure-mob legacy decode | **PARTIAL** | src/persistence.rs:1030-1614 EntityRecord/VillagerRecord/TradeOfferRecord |
| 241 | Block edits + biome overrides persistence (overlay model, chunks regenerate) | **PARTIAL** | src/persistence.rs:1614-1716 encode_block_edits; server edits DashMaps |
| 242 | Container store serialize/deserialize + ender chest per player | **IMPLEMENTED** | src/containers.rs:1653-1700 |
| 243 | World meta: seed.txt, time/weather/difficulty/gamerules/bans/ops/whitelist snapshot | **PARTIAL** | src/server.rs snapshot :3473; save-all partial (not vanilla world folder) |
| 244 | Vanilla world folder / LevelDB import-export (BDS world compatibility) | **MISSING** | COMMAND_STATUS save-all: JSON snapshot, not vanilla folder; no LevelDB writer in src/ |
| 245 | Config: server.properties 124 pub fields, grouped keys, reload live, module toggles, thread/budget keys | **PARTIAL** | src/config.rs (1626 lines, pub fields counted 124); docs/CONFIGURATION.md; some keys scan-only (packs/datapacks) |
| 246 | Autosave interval/enabled, crash reports, log file/level/color/timestamp/thread-ids | **PARTIAL** | src/config.rs autosave-*/crash-reports-*/log-* keys; crash-reports/ dir |
| 247 | Console: rustyline TTY (completion/hints/highlight, logs above prompt) Unix desktop | **IMPLEMENTED** | src/main.rs:3-18,209-285 VelorsCompleter; Cargo.toml rustyline unix-only |
| 248 | Console: simple stdin fallback (pipe/panel/Windows), help/list/say/stop/plugins/reload | **PARTIAL** | src/main.rs:426-445; say = logged only, broadcast not wired (:73-76) |
| 249 | Console: vanilla in-game command execution | **MISSING** | src/main.rs:190 honest error (see commands) |
| 250 | Data dir resolution per platform + install detection | **IMPLEMENTED** | src/persistence.rs:1938-2027 platform_data_dir/resolve_data_dir |

## 16. Performance, platforms & builds
- **Horizon/Pumpkin reference:** Pumpkin multithreaded architecture patterns (behaviour ref, GPL); Horizon bounded loaded-set/prefetch (LGPL adapt)
- **Phone/client test to prove (section):** Phone-hosted APK: TPS/MSPT under village+mobs+chunk flight, join time, 30-min soak, thermal/battery note; desktop Linux+Windows same world; verify-dist before any send

| # | Item | Status | Code evidence (file) |
|---|---|---|---|
| 251 | Architecture: tokio UDP demux -> per-session RakNet tasks -> bounded flume -> dedicated 20-TPS tick thread | **IMPLEMENTED** | src/server.rs:1-3 header; src/player.rs Outbound queues |
| 252 | Rayon: chunk generation pool + per-dimension entity ticking, Android-aware auto thread budget | **PARTIAL** | src/server.rs:173-198 chunk_pool, :626-634 auto_thread_budget; config chunk-generation-threads/entity-threads |
| 253 | Chunk send budgets (join/normal), flush time budget, nearest-first queue | **PARTIAL** | src/config.rs chunk-send-budget/join-chunk-budget; server flush_all_chunk_queues; phone stall retest P0 |
| 254 | Caches: chunk + encoded packet DashMap, max-cached-chunks eviction, edit invalidation | **PARTIAL** | src/server.rs:176-210,309-390; memory bound under exploration unverified |
| 255 | Release profile opt3/fat LTO/codegen1/strip, panic=abort | **IMPLEMENTED** | Cargo.toml profile.release (panic=abort = plugin/native crash kills server) |
| 256 | TPS/MSPT measurement + timings/spark/paper reports from real tick data | **PARTIAL** | src/commands.rs timings/spark/paper partial; server tps_mspt |
| 257 | Android APK: JNI start/stop/log/data-dir/UTC offset, MainActivity+ServerService, live in-app log | **PARTIAL** | src/lib.rs:1181-1358 jni_android; android/src/com/pocketrust/server/{MainActivity,ServerService}.java |
| 258 | Android version sync Cargo==manifest (0.7.1, versionCode 23) + verify-dist stale-.so guard | **IMPLEMENTED** | android/AndroidManifest.xml:5-6; scripts/verify-dist.sh (sha256 .so match, ZIP_STORED, ELF aarch64) |
| 259 | Linux x86_64 + Windows exe builds (zig cross-link, simple console on Windows) | **PARTIAL** | scripts/build-{linux,windows,apk}.sh; dist/velors-linux-x86_64 + velors.exe present at snapshot; Windows console no rustyline (Cargo.toml note) |
| 260 | macOS / iOS / other arch builds | **MISSING** | No build scripts/targets in scripts/ or Cargo.toml for macOS/iOS |
| 261 | Tests: 349 #[test] in src + 1 join integration test; gophertest protocol scenarios | **PARTIAL** | Counted #[test] per file (entities 45, packets 26, worldgen 22…); tests/join_integration.rs; tools/gophertest — internal tests never close phone rows |
| 262 | Benchmarks/examples: bench, gen_dump/metrics, qa_scan | **IMPLEMENTED** | examples/{bench,gen_dump,gen_metrics,qa_scan}.rs |
| 263 | Docs: README/ARCHITECTURE/CONFIGURATION/CONSOLE_SPEC/GENERATION/MOB_AI/PLUGINS/VANILLA_GAPS + gaps-070/071 | **PARTIAL** | docs/ listing; VANILLA_GAPS dated 2026-12-14 partially stale vs 0.7.1 — this inventory supersedes for status |

## Known unwired-logic list (logic exists, server.rs grep = 0 at snapshot)
`enchant_table_costs`, `select_table_enchants`, `anvil_total_cost`, `grindstone_result`, `break_ticks`, `destroy_speed`, `pop_drops_full`, `ItemCooldowns`, `BundleContents`, `cake_eat`, `composter_add`, `cauldron_bucket_*`, `beehive_harvest`, `hand_harvest`, `respawn_anchor_use`, `cook_xp`, `container_open_block_sequence`, `update_block_priority_packet`, `containers::dynamic_container_id` (server has own hash). Older inline server paths cover some of these behaviours approximately — wiring the tables is 0.7.2 work, not a claim.

## Audit method
Read module headers + grep evidence per system (function/table existence, server.rs wiring checks for 0.7.1 logic, admitted approximations in comments/docs, COMMAND_STATUS honesty table, GENERATION.md BDS metrics). Counts (items/blocks/mobs/commands/packets/tests/biomes) were counted from data files/source at snapshot, not copied from older reports.

## 17. Wiki details — smallest Bedrock 1.21.50 details (worker R, 2026-12-15)
Full detail, wiki sources and phone script: `docs/gaps-072/WIKI_DETAILS.md`. **123 added rows** (W01-W123), priority P0 10, P1 43, P2 62, P3 8. These are additional to the 263 inventory rows above; do not merge counts without re-auditing concurrent 0.7.2 code changes. Headline: Java-rule leakage (effect ids, raid bonus wave, golem panic, portal search, saturation boost, cauldron levels).

| ID | System | Detail | Status | Priority |
|---|---|---|---|---|
| W01 | Generation/biomes | Pale garden (1.21.50) | **PARTIAL** | P1 |
| W02 | Generation/biomes | Eyeblossom | **MISSING** | P1 |
| W03 | Generation/biomes | Creaking heart generates inside pale oak covered by logs | **MISSING** | P0 |
| W04 | Generation/biomes | Resin | **PARTIAL** | P2 |
| W05 | Generation/biomes | Wandering trader sells pale oak sapling, eyeblossoms, pale moss, hanging moss (1.21.50) | **VERIFY** | P2 |
| W06 | Generation/biomes | Trial chambers | **MISSING** | P0 |
| W07 | Generation/biomes | Buried treasure | **PARTIAL** | P1 |
| W08 | Generation/biomes | Stronghold placement + eye of ender thrown in air flies toward nearest stronghold, 20% shatter | **PARTIAL** | P1 |
| W09 | Generation/biomes | Slime chunks (seed-based) + swamp slimes at night scaled by moon phase | **MISSING** | P1 |
| W10 | Generation/biomes | Desert well, fossil (coal/diamond ore in fossil), amethyst geode budding stages (small/medium/large/cluster... | **PARTIAL** | P2 |
| W11 | Generation/biomes | Aquifer + beardifier + vanilla surface-rule tree (exact BDS terrain) | **MISSING** | P1 |
| W12 | Generation/biomes | Large copper/iron ore veins | **PARTIAL** | P2 |
| W13 | Structures | Trial spawner | **MISSING** | P0 |
| W14 | Structures | Vault | **MISSING** | P0 |
| W15 | Structures | Ominous trial | **MISSING** | P0 |
| W16 | Structures | Village | **PARTIAL** | P1 |
| W17 | Structures | Desert pyramid suspicious sand side room + TNT trap | **PARTIAL** | P2 |
| W18 | Structures | Pillager outpost cages (allay/iron golem), captain on top, patrol spawn | **PARTIAL** | P2 |
| W19 | Structures | Ocean ruin warm/cold drowned + suspicious sand/gravel | **PARTIAL** | P2 |
| W20 | Structures | Ancient city | **PARTIAL** | P1 |
| W21 | Structures | Trail ruins suspicious gravel/sand brush loot (sherds, sniffer egg, armor trims), buried tower tip only exp... | **PARTIAL** | P2 |
| W22 | Structures | Nether fortress blaze spawner + wither skeleton + nether wart room | **PARTIAL** | P1 |
| W23 | Structures | Structure loot | **PARTIAL** | P2 |
| W24 | Blocks | Cauldron Bedrock | **WRONG/PARTIAL** | P1 |
| W25 | Blocks | Campfire | **PARTIAL** | P2 |
| W26 | Blocks | Composter | **PARTIAL** | P2 |
| W27 | Blocks | Farmland | **PARTIAL** | P2 |
| W28 | Blocks | Beehive/bee nest | **PARTIAL** | P2 |
| W29 | Blocks | Sculk sensor/shrieker/catalyst/calibrated | **PARTIAL** | P1 |
| W30 | Blocks | Pointed dripstone | **MISSING** | P2 |
| W31 | Blocks | Powder snow | **PARTIAL** | P2 |
| W32 | Blocks | Copper bulb toggle on rising edge + comparator 15/0, waxing/oxidation stages, copper door/trapdoor/grate ox... | **PARTIAL** | P2 |
| W33 | Blocks | Crafter | **PARTIAL** | P2 |
| W34 | Blocks | Note block | **PARTIAL** | P3 |
| W35 | Blocks | Bell | **PARTIAL** | P3 |
| W36 | Blocks | Waterlogging (Bedrock | **PARTIAL** | P2 |
| W37 | Blocks | Conduit | **MISSING** | P1 |
| W38 | Blocks | Respawn anchor | **PARTIAL** | P2 |
| W39 | Blocks | Block light/sky light propagation (spawn light, crop growth, ice melt, mob burn, sculk, daylight sensor) | **MISSING** | P1 |
| W40 | Items | Effect ids Bedrock | **WRONG** | P0 |
| W41 | Items | Ominous bottle I-V | **WRONG/PARTIAL** | P0 |
| W42 | Items | Captain drops ominous bottle I-V outside raid (patrol/outpost/mansion) | **VERIFY** | P1 |
| W43 | Items | Map/locator map Bedrock split | **MISSING/PARTIAL** | P1 |
| W44 | Items | Bundle | **PARTIAL** | P1 |
| W45 | Items | Armor trims | **PARTIAL** | P2 |
| W46 | Items | Mace | **PARTIAL** | P1 |
| W47 | Items | Wind charge | **PARTIAL** | P2 |
| W48 | Items | Goat horn 8 variants (screaming goat), spyglass zoom, brush suspicious blocks + armadillo scute, wolf armor... | **PARTIAL** | P3 |
| W49 | Items | Recovery compass death position, lodestone compass, clock spins in nether/end, compass points world spawn | **PARTIAL** | P3 |
| W50 | Items | Shield banner pattern, axe disable 5s, shield block frontal 180, durability per damage | **PARTIAL** | P2 |
| W51 | Items | Totem offhand/mainhand, effects regen II 40s + absorption II 5s + fire resistance 40s, advancement/particle... | **PARTIAL** | P2 |
| W52 | Items | Item NBT tooltip | **PARTIAL** | P1 |
| W53 | Items | Suspicious stew flower effects (incl. eyeblossom), pufferfish poison/hunger/nausea, chorus fruit teleport +... | **PARTIAL** | P3 |
| W54 | Mobs | Simulation distance Bedrock | **WRONG/PARTIAL** | P1 |
| W55 | Mobs | Iron golem Bedrock village spawn | **WRONG** | P1 |
| W56 | Mobs | Cat village spawn + gifts after sleep, ocelot trust, phantom insomnia 3 days + size, drowned trident/nautil... | **PARTIAL** | P2 |
| W57 | Mobs | Wolf variants (9 biome), wolf armor, armadillo roll + scute brush, camel dash, sniffer sniff/dig torchflowe... | **PARTIAL** | P2 |
| W58 | Mobs | Warden | **PARTIAL** | P1 |
| W59 | Mobs | Breeze | **PARTIAL** | P1 |
| W60 | Mobs | Piglin barter table + admire gold, aggro gold armor, repellent soul fire/lantern/torch, hoglin repellent wa... | **PARTIAL** | P2 |
| W61 | Mobs | Villager/zombie conversion odds by difficulty (easy 0/normal 50/hard 100), cure weakness+golden apple 3-5mi... | **PARTIAL** | P2 |
| W62 | Mobs | Breeding | **PARTIAL** | P2 |
| W63 | Mobs | Taming | **PARTIAL** | P1 |
| W64 | Mobs | Bosses | **PARTIAL** | P1 |
| W65 | Mobs | Mob equipment spawn odds + enchant odds, pickup loot persistence, baby variants, jockeys (spider/chicken/ra... | **PARTIAL** | P3 |
| W66 | Villager/trade/raid | Trade demand | **WRONG/PARTIAL** | P1 |
| W67 | Villager/trade/raid | Restock twice/day at workstation AND Bedrock requires linked bed (not sleep) | **PARTIAL** | P1 |
| W68 | Villager/trade/raid | Gossip Bedrock | **PARTIAL** | P2 |
| W69 | Villager/trade/raid | Raid Bedrock | **WRONG/PARTIAL** | P0 |
| W70 | Villager/trade/raid | Hero of village | **PARTIAL** | P2 |
| W71 | Villager/trade/raid | Villager schedule/POI | **PARTIAL** | P1 |
| W72 | Villager/trade/raid | Wandering trader | **PARTIAL** | P2 |
| W73 | Villager/trade/raid | Illager patrol | **PARTIAL** | P2 |
| W74 | Survival | Saturation boost fast regen is JAVA ONLY | **WRONG** | P1 |
| W75 | Survival | Exhaustion | **PARTIAL** | P2 |
| W76 | Survival | Effect stacking hidden effects, amplifier/duration sync, milk clears all, honey clears poison, beacon ambie... | **PARTIAL** | P1 |
| W77 | Survival | Death | **PARTIAL** | P2 |
| W78 | Survival | Sleep | **PARTIAL** | P2 |
| W79 | Survival | Weather | **PARTIAL** | P2 |
| W80 | Survival | Drowning air 300, bubble column up/down, conduit/water breathing, swim sprint pose, crawl 1-block, elytra c... | **PARTIAL** | P2 |
| W81 | Survival | Fall resets | **PARTIAL** | P2 |
| W82 | Redstone | Bedrock redstone | **PARTIAL** | P1 |
| W83 | Redstone | Sticky piston 1-tick pulse pulls block back in Bedrock (Java spits out) | **PARTIAL** | P2 |
| W84 | Redstone | Button wood 30t / stone 20t, pressure plate item count weighted light/heavy, tripwire hook/string, target p... | **PARTIAL** | P2 |
| W85 | Redstone | Torch burnout | **PARTIAL** | P2 |
| W86 | Redstone | Dispenser 4t delay C-tick, random slot, per-item behaviours | **PARTIAL** | P1 |
| W87 | Redstone | Dropper into container vs eject, hopper cooldown 8t + pull item entities + lock, minecart hopper/chest, com... | **PARTIAL** | P2 |
| W88 | Redstone | Powered rail power 9 blocks, activator eject/ignite TNT cart, detector rail comparator minecart fullness, r... | **PARTIAL** | P3 |
| W89 | Redstone | Sculk sensor frequency table, calibrated amethyst side input filter, observer pulse 2t, note/cake/etc compa... | **PARTIAL** | P2 |
| W90 | Containers/crafting | Double chest pairing direction, trapped chest signal = viewers, chest blocked cat/solid above, lid animatio... | **PARTIAL** | P2 |
| W91 | Containers/crafting | Furnace/blast/smoker 2x speed + XP stored, campfire XP, fuel table, progress arrows, hopper in/out sides | **PARTIAL** | P2 |
| W92 | Containers/crafting | Recipe unlock toast + recipesunlock/showrecipemessages gamerules, recipe book craftable filter, knowledge book | **MISSING** | P1 |
| W93 | Containers/crafting | Crafting specials | **PARTIAL** | P2 |
| W94 | Containers/crafting | Stonecutter list, smithing netherite upgrade template, loom patterns, cartography (map row), grindstone XP ... | **PARTIAL** | P2 |
| W95 | Containers/crafting | Lectern comparator page signal, chiseled bookshelf comparator last slot, decorated pot insert/shatter, juke... | **PARTIAL** | P3 |
| W96 | Containers/crafting | Container auto-close >8 blocks/dimension/death, viewer sync, break drops contents, shulker contents NBT + d... | **PARTIAL** | P2 |
| W97 | Enchant/potion | Enchant table | **PARTIAL** | P1 |
| W98 | Enchant/potion | Anvil | **PARTIAL** | P1 |
| W99 | Enchant/potion | Enchant conflicts/applicability/max, curse binding/vanishing, grindstone curse keep, disenchant XP, village... | **PARTIAL** | P2 |
| W100 | Enchant/potion | Brewing | **PARTIAL** | P2 |
| W101 | Enchant/potion | Potion durations Bedrock differences | **PARTIAL** | P1 |
| W102 | Enchant/potion | Splash radius/attenuation, lingering cloud radius shrink + duration, tipped arrow 1/8 duration, cauldron ti... | **PARTIAL** | P2 |
| W103 | Enchant/potion | Beacon | **PARTIAL** | P2 |
| W104 | Dimensions | Nether portal search Bedrock 128 in BOTH dimensions (Java 128 overworld / 16 nether), closest 3D, create wi... | **WRONG** | P1 |
| W105 | Dimensions | End | **PARTIAL** | P1 |
| W106 | Dimensions | Nether | **PARTIAL** | P2 |
| W107 | Dimensions | Dimension change packet stagger (072-dimension-stagger), chunk resend, abilities/HUD, portal nausea overlay... | **PARTIAL** | P0 |
| W108 | Dimensions | Respawn anchor/bed per dimension, portal linking piglin/zombie, wither/dragon cannot portal, item/projectil... | **PARTIAL** | P2 |
| W109 | Commands/gamemode | Bedrock gamerules missing | **MISSING** | P1 |
| W110 | Commands/gamemode | Bedrock commands missing | **MISSING** | P1 |
| W111 | Commands/gamemode | Java/Paper commands advertised that Bedrock client does not have (datapack, advancement, attribute, bossbar... | **PARTIAL** | P2 |
| W112 | Commands/gamemode | Selectors Bedrock | **PARTIAL** | P2 |
| W113 | Commands/gamemode | Execute Bedrock syntax as/at/if/unless block/entity/score, positioned, in, run | **PARTIAL** | P2 |
| W114 | Commands/gamemode | Give/replaceitem components can_place_on/can_destroy/item_lock/keep_on_death JSON, summon spawn event + nam... | **PARTIAL** | P2 |
| W115 | Commands/gamemode | Gamemodes | **PARTIAL** | P1 |
| W116 | Commands/gamemode | Scoreboard Bedrock dummy only + trigger, display slots sidebar/list/belowname, bossbar, title/actionbar/raw... | **PARTIAL** | P2 |
| W117 | Commands/gamemode | Locate structure names Bedrock (village, temple, mansion, monument, stronghold, trial_chambers, buriedtreas... | **PARTIAL** | P1 |
| W118 | Animations/sounds/particles | Pose metadata flags | **PARTIAL** | P0 |
| W119 | Animations/sounds/particles | CompletedUsingItem 0x8E + LevelSoundEvent 0x7B packets missing | **MISSING** | P1 |
| W120 | Animations/sounds/particles | Mob animations | **PARTIAL** | P1 |
| W121 | Animations/sounds/particles | Sounds | **PARTIAL** | P2 |
| W122 | Animations/sounds/particles | Particles | **PARTIAL** | P2 |
| W123 | Animations/sounds/particles | Block events | **PARTIAL** | P2 |
