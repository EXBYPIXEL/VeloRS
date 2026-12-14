# Mob AI, equipment and spawning (v0.5.2, Phase D)

velors ships **30 mob types with full AI**. Behaviour follows
vanilla Bedrock rules as documented on minecraft.wiki and the
Paper/vanilla goal model (goal priority: environmental flee >
panic > combat > follow/tempt/breed > wander), adapted to the
server's budgeted A* pathfinding. This is vanilla-*like*, not
byte-for-byte Mojang: known approximations are listed at the end.

## Mobs

Passive/neutral: pig, cow, sheep, chicken, rabbit, villager,
iron golem, squid, cod, salmon, piglin, hoglin, enderman,
zombified piglin.
Hostile: zombie, husk, drowned, skeleton, stray,
wither skeleton, spider, creeper, witch, slime, magma cube,
blaze, ghast, shulker, pillager, ender dragon.

Highlights: creeper fuse/explosion, enderman stare-aggro +
teleport, witch potion throwing + fire-resistance drinking,
piglin gold-armour neutrality, bartering and soul-fire fleeing,
hoglin knockback resistance, zombified piglin / piglin group
aggro, husk hunger, stray slowness arrows, wither skeleton
wither, drowned trident throwing, pillager crossbow (24-block
range), slime/magma-cube splitting, baby animals following a
parent, tempt/breed/panic for farm animals.

## Hazard avoidance

Pathfinding rejects lava, fire, soul fire, campfires, cactus,
magma blocks, sweet berry bushes and powder snow (fire-immune
mobs may cross lava/magma). Land mobs do not path into deep
water; endermen and blazes avoid water entirely. Wander targets
must be standable, and panic/flee directions rotate until they
do not lead into a hazard. A mob on fire or in lava runs to the
nearest water (or safe land). Piglins flee soul fire, soul
torches/lanterns and soul campfires.

## Spawn equipment (vanilla chances)

Equipment is rolled at spawn and sent with MobEquipment +
MobArmourEquipment packets; worn armour reduces damage
(4%/point, cap 80%, plus zombie-family natural armour 2), a
helmet prevents daylight burning, and each piece drops with
8.5% chance on a player kill.

| Mob | Weapon | Armour |
| --- | --- | --- |
| Skeleton / stray | bow, always | 0% easy / 7.5% normal / 15% hard |
| Zombie / husk | iron sword or shovel 1% (5% hard) | same as skeleton |
| Drowned | trident 6.25%, else zombie roll | same |
| Piglin | golden sword / crossbow 50/50 | each golden piece 10% |
| Wither skeleton | stone sword | — |
| Zombified piglin | golden sword | — |
| Pillager | crossbow | — |

Armour material weights (pre-copper vanilla): leather 37.06%,
gold 48.73%, chainmail 12.90%, iron 1.27%, diamond 0.04%.
Pieces roll helmet → chestplate → leggings → boots with the
Bedrock continuation chances (75% normal / 90% hard). Babies
(5% of natural zombie-family and piglin spawns) are ungeared.
Zombie-family knockback resistance rolls 0–5%; hoglin 60%.
Can-pick-up-loot rolls 0% / 27.5% / 55% by difficulty.

## Natural spawning

Category caps (hostile 70, passive 10, water creature 5, water
ambient 20) count every mob in range. Overworld hostiles spawn
only at light level 0 (night surface and caves), never in
mushroom fields; desert zombies are husks, snowy skeletons are
strays, swamps add slimes, and ocean/river water adds drowned
at night. Passive animals spawn at light ≥ 9 on grass;
villagers do not natural-spawn. Nether tables are biome-based
(zombified piglin, piglin, hoglin, enderman, skeleton, ghast,
magma cube) with blaze + wither skeleton in fortresses; the End
spawns endermen and shulkers in end cities. Every pack member
is validated on its own column (ground, headroom, not in
lava/water). Despawn: instant beyond 128 blocks (64 for fish),
random beyond 32 blocks after 600 ticks; name-tagged mobs never
despawn.

## Known approximations

- No regional difficulty: normal armour chance uses the 7.5%
  midpoint of vanilla's 0–15% range, hard uses the 15% maximum.
- Helmet daylight protection costs no durability.
- The witch's held potion is not shown; equipment enchantments
  are not rolled; can-pick-up-loot is rolled but pickup
  behaviour is not implemented yet.
- Pillagers spawn via `/summon` only (no patrols/raids yet).
- Light is a surface/time model, not full light propagation.
- Bedrock population caps are approximated by category caps.
- Drowned swim by floating + melee pathing, not true swimming.
