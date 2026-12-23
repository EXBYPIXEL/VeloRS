# Bedrock Horizon 0.0.0-beta — plan

Goal: separate Bedrock 1.21.50 / protocol 766 server. Copy/adapt ALL Horizon gameplay + generation + structures + mob AI to smallest details, on velors core/packets (Pumpkin Bedrock reference where useful). No GitHub push until EXBY confirms. APK candidate via Telegram only. If better than velors 0.7.2, merge into velors later.

Horizon clone: ~/workspace/horizon-rust (gameplay 16,054 lines / 89 files; world 258,054 lines / 683 files). License LGPL-3.0-or-later, attribution in NOTICE.md. Java-shaped logic must be harmonized to Bedrock protocol/data — state plainly, never claim verbatim transplant where adapted.

## 20 parallel lanes (disjoint files)
1. Core/packets/raknet audit vs velors (packets.rs, raknet.rs, codec.rs)
2. Mob AI goals/brain (entities.rs AI section)
3. Mob species behaviours A (passive/neutral)
4. Mob species behaviours B (hostile/boss)
5. Villager/POI/trade/raid
6. Generation terrain/density/biome (worldgen.rs, density.rs, biome_params.rs, vanilla_noise.rs)
7. Generation features/trees/caves/ores (features.rs)
8. Structures overworld (structures.rs, jigsaw.rs)
9. Dimensions nether/end + portals (dimensions.rs)
10. Blocks place/break/interact (items.rs block section)
11. Redstone (redstone.rs)
12. Block tick / fluids / fire / growth (block_tick.rs)
13. Items/tools/food/potions/weapons (items.rs, gameplay.rs)
14. Containers (containers.rs)
15. Crafting/recipes (crafting.rs)
16. Inventory/creative menu (inventory.rs)
17. Player survival/physics/animations (player.rs, animations.rs)
18. Commands/gamerules/selectors (commands.rs)
19. Plugin API events (plugins.rs)
20. Graphical client QA + gophertunnel matrix (tools/)
Plus coordinator: integration server.rs/lib.rs, builds APK/exe/linux, verify-dist, Telegram reports, compare vs velors 0.7.2.

## Rules
- Heavy join packets staggered ~3s after PLAYER_SPAWN (black-screen rule).
- Each lane: read Horizon source first, copy/adapt logic+tables with attribution, unit tests, notes in PARALLEL_NOTES.md under own heading, Telegram report.
- Coordinator verifies artifact (native lib version/hash) before sending APK.
- Honest %: wired code vs phone-proven, labeled.

## Reporting rule (EXBY)
Each part/file done -> Telegram report immediately: e.g. "✅ فایل X کامل کپی/سازگار شد، N خط، رفتیم سراغ فایل بعدی Y". Count lines with wc -l, name source Horizon file and destination file.
