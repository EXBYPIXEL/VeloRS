# Horizon mob AI — integrator notes for velors 0.6.0

Source: horizon-rust/horizon (Java 26.3 Rust rewrite, LGPL-3.0-or-later;
velors relicensed LGPL-3.0-or-later, attribution in
THIRD_PARTY_NOTICES.md). EXBY confirmed copy/adapt with attribution.
Note: local clone checkout failed an execution-risk check, so no
Horizon code was run/built/copied in this round; this file documents
the machinery from Horizon's own text/docs and the vanilla algorithm
structure, for the integrator to adapt to Bedrock 1.21.50.

## What Horizon claims
- Same terrain, mobs, villagers and redstone as vanilla Java;
  differential harnesses vs vanilla.
- Mob AI is vanilla goal/target architecture reimplemented in Rust:
  goal selector (priority, flags MOVE/LOOK/JUMP/TARGET), target
  selector, navigation (pathfinding with node evaluators/malus),
  senses (line-of-sight, hearing), brain-based mobs (villager,
  piglin, warden, allay, axolotl, frog, tadpole, goat, camel,
  sniffer) with memories/activities/sensors, raid system
  (bad-omen -> raid waves, illager composition, village center/POI),
  natural spawning (caps per category, spawn potentials, despawn
  rules), villager trading/professions/POI claiming, breeding,
  gossip/reputation, iron golem spawning.

## Adaptation map to velors (Bedrock 1.21.50, protocol 766)
1. Keep velors entities.rs goal-priority AI; add brain layer only
   for villager/piglin/warden-class mobs (memory map + activity
   schedule), Bedrock behavior differences noted per mob.
2. Villager: profession/workstation POI claim, trade table with
   demand/price adjustments, restock 2x/day, gossip, breeding
   willingness, raid participation (bell, hide, hero of village).
3. Raid: bad omen levels, wave composition table, spawn points
   around village center, raid bar via BossEvent packet.
4. Spawning: category caps (monster 70, creature 10, ambient 15,
   water), pack spawning, despawn 32/128 rules, light rules Bedrock.
5. Navigation: A* with malus (water, fire, cactus, fall), door
   opening for zombies/villagers, swim/fly/climb node types.
6. Verify with gophertunnel decode + EXBY real-client checks;
   Java values that differ in Bedrock must use Bedrock values.

## Open for integrator
- Trade UI packets (UpdateTrade), raid bar, villager metadata.
- Brain mobs beyond villager/piglin are post-0.6.0 unless time.

## 0.6.1 wiring (entities.rs only; server hooks below)

Horizon clone verified at /tmp/horizon HEAD 9fdce81 (read-only;
nothing executed/built from it). Adapted with LGPL attribution in
entities.rs header + NOTICE.md. Now wired into the real tick path
(`server.rs::tick_entities` -> `tick_mobs_single` /
`natural_spawn_tick`, no server.rs change needed for these):

- Peaceful tick clears via `allowed_in_peaceful` (piglin/enderman/
  hoglin included, not only Hostile category); natural spawns are
  peaceful-filtered too.
- Despawn uses `despawn_limit` (128, water-ambient 64).
- Natural-spawn caps use `mob_cap_scaled` (cap * 289*players / 289;
  overlapping player squares not de-duplicated — approximation).
- Villager: unemployed adult claims a workstation block within
  8 blocks (throttled scan) -> profession + offers + metadata-dirty
  rebroadcast; work sound at job site during Work. Schedule,
  restock (2/day), gossip decay, trading-hold were already live.
- Illagers (pillager/vindicator/evoker/ravager/vex) hunt villagers
  when no player target; witch only when raid-tagged.
- `tick_raid(raid, mobs, players, world, ctx, rng, next_id)`:
  counts tagged raiders/villagers, registers heroes (<=64 blocks),
  advances waves, materialises SpawnWave into ground-snapped mobs
  tagged `velors:raid` (+ `velors:raid_leader`), returns
  BossBar/Horn/Victory/Loss actions. End-to-end tested.

### Server hooks still needed (integrator, server.rs)
1. Store `Option<Raid>` per dimension (DimState); in tick_entities
   after tick_mobs: `let (spawned, actions) = entities::tick_raid(
   raid, &dim.mobs, &views, &*world, &ctx, &mut rng, &mut alloc);
   dim.mobs.extend(spawned);` then realise actions: BossBar ->
   BossEvent packet, Horn -> raid horn sound, Victory -> Hero of
   the Village effect on heroes, Loss -> message. Clear raid when
   `raid.is_over()`.
2. Trigger: player with Bad Omen enters village (villager/bell
   nearby) -> `Raid::new(center, dim, difficulty, tick)` +
   `absorb_omen(amplifier)`, consume the effect.
3. Trade UI: on villager interact set `villager.trading_with`,
   send UpdateTrade from `villager.offers`; on trade packet call
   `execute_trade(state, index, player_id)` and apply inventory.
4. Not yet: iron-golem spawning from villager panic/gossip,
   warden mob def (anger helpers exist), ravager rider seating
   packets, leader banner equipment packet.

## Audit + wiring (2026-12-15, mob-AI audit)

Honest state before this round: the Horizon-adapted raid machine,
villager trading/gossip and goal-priority tables existed in
entities.rs, but `tick_raid` was never called from server.rs, no
`Raid` was stored, Bad Omen did nothing, and there is still no
UpdateTrade packet — so raids/trading could not happen in game.
`goal_priorities`/`brain_activity`/warden-anger helpers are
documentation/test surface only; `mob_ai` is a single early-return
if-chain (no goal-selector flags arbitration, no brain memories/
sensors). Only 34 mob defs (no iron golem, warden, wolf, horse,
bee, fox, guardian, wither, ...; summoned non-def mobs get gravity
only). Pathfinding: budgeted A* (6 searches/tick, 256-node cap,
24-block radius), tokens were handed out in slice order so idle
wanderers starved chasing hostiles, and paths were recomputed
every 10-20 ticks even when still valid.

Fixed this round (candidate, awaiting EXBY phone test; no push):
- A* tokens now allocated by goal priority (flee/panic/fuse/combat
  before love/tempt/wander), most-overdue first within a tier;
  a cached path whose goal moved <=2.5 blocks is reused instead
  of recomputed (`Mob::path_goal`). Regression test:
  `combat_mob_gets_path_budget_before_wanderers`.
- Raid wired into the real tick: `DimState.raid`,
  `Game::tick_raids` called from `tick_entities`; Bad Omen near a
  villager (<=32 blocks, overworld, non-peaceful) starts the raid
  and is consumed; BossBar/Horn/Victory (Hero of the Village
  40 min)/Loss actions realised as packets/text.

Still missing vs Horizon/vanilla: trade UI packets + inventory
application, iron-golem spawning, brain mobs (villager memories/
POI beyond workstation claim, piglin/warden/allay/...), patrols,
ravager rider seating + leader banner packets, mob width in
pathfinding (wide mobs use 1-wide paths), door toggling by
villagers, regional difficulty, ~45 vanilla mob types.

## 071 mob-AI round (2026-12-15)

Horizon re-cloned shallow/sparse at /tmp/horizon, HEAD 350c892,
verified `crates/horizon-client/src/mobs/{goals.rs,brain.rs,
nav.rs,path.rs,target.rs,visibility.rs,goals/stroll.rs,
villager_brain/hostile_sensor.rs}` exist; read as text only
(nothing executed/built from the clone). EXBY confirmed direct
copy/adapt with LGPL attribution; this round adapted structure
and values, rewritten for Bedrock 1.21.50 (no verbatim client
code pasted into the server). Pumpkin behavior reference was
not needed beyond existing Paper-style target memory.

Audit of the pre-round tick path (`tick_mobs_single` ->
`tick_one_mob` -> `mob_ai` goal-selector arbitration around
`mob_ai_inner` if-chain): selector/brain/A* existed and were
live, but these real-path behaviours were still dumb:

- Zombie/illager villager prey = first in grid order, not
  nearest. Fixed to nearest (min distance).
- Detection ignored visibility: matching mob head
  (skeleton skull / zombie / creeper / piglin head) now halves
  that species' detection range, floor 2 (Horizon
  `visibility.rs` mob_visibility 0.5, adapted).
- `move_toward` direct LOS steering walked straight over
  lava/fire/cactus/magma/sweet-berry/powder-snow; A* rejected
  those cells but the LOS shortcut bypassed it. Ground along
  the segment is now sampled; a hazard forces the path branch.
- A* tokens sorted by last tick's goal only and were wasted on
  mobs with a reusable cached path. Effective priority now
  accounts for a just-acquired target / panic / burning, and
  mobs with no usable cached path outrank path refreshers.
- Ranged strafe flipped for every skeleton on the same global
  tick and strafed blind into walls/hazards/ledges. Per-mob
  staggered flip; strafe destination must be standable, flip
  once, else stand and shoot.
- Melee mobs stood frozen at reach during the 20-tick attack
  cooldown. They now circle the target at reach (standable
  ground only) while cooldown > 4.
- Villagers at a Work/Meet POI anchor stood statue-still all
  day. They now stroll around the anchor (standable spots
  within ~4 blocks, pauses between strolls; Horizon stroll
  interval model).
- Grazing existed only as sheared-sheep wool regrowth.
  Sheep/cow/mooshroom/goat now graze head-down on grass via a
  brain memory (sheared sheep still regrow + eat the block).
- Piglin soul-fire and hoglin warped-fungus flee applied only
  on the staggered scan tick (mob walked back on other ticks;
  hoglin offset could point into lava). Both now ride a
  persistent `repellent` brain memory + cached flee target.
- Panic flee recomputed `safe_away` every tick, so the flee
  target flipped as the threat moved. `flee_desired` caches
  the destination in brain memory while it stays valid.

Not done / honest limits: no sneaking/invisibility detection
scaling (PlayerView carries no sneak/invisible flags — server
hook needed), no door toggling by villagers, trade UI still a
server.rs hook, brain activities beyond villager remain
goal-chain approximations, phone verification pending.
- Also: prey AvoidEntityGoal (sheep/pig flee wolf, chicken flee
  fox/ocelot/cat, rabbit flee wolf/fox) and navigation waypoint
  stuck timeout (~100 ticks on same waypoint abandons stale
  path and forces repath; Horizon nav.rs timeout model).
  Pumpkin/Paper tick/target logic reference: hurt-by-target +
  unseen-target memory already in the tick path; no Pumpkin
  code copied this round.
