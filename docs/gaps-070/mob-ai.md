# velors 0.7.0 — Mob AI & entity gap list (inspection only, 2026-12-15)

Scope: `src/entities.rs` (9,342 lines), tick wiring in `src/server.rs`
(`tick_entities` ~11472, `apply_entity_event` ~11880, `tick_raids` ~11713,
`player_attack_mob`/`interact_mob` ~12542/12721), `src/packets.rs`.
Reference: Horizon clone verified non-empty at `/tmp/horizon`
(`crates/horizon-client/src/mobs/`: 223 entries, 211 `.rs` files — per-mob
goal/brain modules; LGPL-3.0-or-later, adapt to Bedrock with attribution),
Pumpkin at `~/workspace/pumpkin-research/Pumpkin` (Java goal/brain model).
No code was edited for this list.

## Honest baseline (what actually exists in 0.6.5)

- 81 `MOB_DEFS` entries (entities.rs ~339-688) = full 1.21.50 roster
  **except ender_dragon** (dragon is a hard-coded circle/perch loop in
  `tick_one_mob`, no def, no boss fight). But only **14 `Behavior` variants**
  (Animal/Villager/Swim/Melee/Ranged/Spider/Creeper/Enderman/Slime/Witch/
  Blaze/Ghast/Piglin/Shulker) — most of the 47 mobs added in the 0.6.5 round
  are a generic archetype + a few `e.short ==` special cases, not vanilla
  goal sets. That is the core of "still dumb".
- Tick is really wired: `server.rs::tick_entities` partitions mobs by
  simulation distance (default 4 chunks = 64 blocks) and calls
  `tick_mobs_single` per dimension (parallel across dims, sequential inside);
  natural spawn every 20 ticks; raids ticked; events applied same tick.
- A* pathfinding is real and width-aware (`find_path_wide`, budget
  12-32 searches/tick by goal priority, 768-node cap, 24-block radius,
  malus for water/fall/jump, LOS smoothing, cached-path reuse).
- Target memory is real (last-seen/last-known, forget 60 ticks / 180 if
  hurt-by), panic/flee with hazard-safe destinations, breeding + baby
  growth (24000 ticks), tempt, baby-follow-parent.
- Villager state machine (profession claim, offers, gossip, restock,
  schedule) and raid machine exist in entities.rs and raids are wired.
- Equipment rolls, drops, XP, despawn 32/128, category caps, biome spawn
  tables are implemented (approximations noted below).

Severity: **S0** = player-visible breakage / EXBY-reported; **S1** = major
vanilla system missing or fake; **S2** = per-mob behaviour missing/wrong;
**S3** = polish/values.

---

## S0 — Death & hurt presentation (EXBY: "no mob death animation")

Root cause found, it is a packet-sequence bug, not a missing event:

1. **Corpse removed the same tick the death event is sent.**
   `kill_mob` (entities.rs ~2843) emits, in one event list:
   `ActorEvent{event:3}` (death) → drops/XP → `MobDied` → `RemoveMob`.
   `server.rs::apply_entity_event` applies them sequentially in the same
   tick: broadcasts `actor_event_packet(id,3,0)`, then `RemoveMob`
   immediately deletes the mob and sends `remove_actor_packet` to every
   seer. The client never gets time to play the fall-over death animation;
   the mob just vanishes. There is **no `death_time`/corpse state** anywhere
   (`Mob.dead: bool` only; `tick_one_mob` early-returns on dead;
   `tick_entities` also reaps `m.dead` + RemoveActor the same tick).
   Horizon keeps `death_time` counting to 20 ticks before removal
   (`mobs/ai.rs:2472`, render fall-over over 20 ticks in `mobs/render.rs`).
   Fix: add `death_ticks` to `Mob`; on lethal damage set health 0, emit
   health attribute update + ActorEvent 3 + death sound + drops/XP, keep the
   corpse in `dim.mobs` non-colliding/non-targetable for ~20 ticks
   (Bedrock vanilla corpse duration — verify on phone), then RemoveMob.
   Touch: `entities.rs::kill_mob/damage_mob/tick_one_mob`,
   `server.rs::apply_entity_event(RemoveMob)` + reap loop in
   `tick_entities`, snapshot/`valid_target` must exclude corpses.
2. **Health never synced to client after spawn.** Health is only sent in
   AddActor attributes (`Mob::actor_state`). No `UpdateAttributes` packet is
   ever built for a mob (`packets.rs::update_attributes_packet` is
   player-only) and `MobHurt`/`MobMetadataDirty` don't carry health. So the
   client health bar/heart rendering and the death trigger state are stale;
   combined with (1) the client sees full-health actor → removed.
   Fix: mob variant of UpdateAttributes (health min/current/max) emitted on
   damage/heal/death; new `EntityEvent::MobHealth` or reuse MobHurt with
   health payload. Touch: `packets.rs`, `entities.rs::damage_mob`,
   `server.rs::apply_entity_event`.
3. **Duplicate hurt event.** `damage_mob` pushes both
   `ActorEvent{event:2}` and `MobHurt{id}`; server turns MobHurt into a
   second `actor_event_packet(id,2,0)`. Hurt flash/sound trigger twice.
   Fix: drop one (keep MobHurt for plugin/health sync, remove raw
   ActorEvent 2, or vice versa). Touch: entities.rs ~2758, server.rs ~11962.
4. **No death particles / no hurt-direction knockback feel check.**
   Only particles in the whole mob system: squid ink (smoke), explosion,
   crit, projectile trails. Vanilla death = poof particles at corpse end;
   hurt = red flash is client-side from ActorEvent 2 (works once not
   duplicated). Knockback exists (velocity impulse, resistance incl.
   golem 0.6/warden 1.0) but vertical is fixed `max(0.35*(1-resist))`
   regardless of sprint/enchant, and mob-on-mob melee passes
   `knockback: None` (only player hits and explosions knock mobs back).
   Fix: death poof `Particle` event at corpse expiry; knockback vector in
   MobDamage from melee family. Touch: entities.rs combat block ~4940.
5. **Creeper explosion also instant-removes** (dead=true + RemoveMob +
   Explode same tick) — vanilla-correct-ish (no corpse), but no
   swell-metadata final state; minor, verify visually.

## S1 — Architecture: goal selector & brain are a veneer

6. **GoalSelector does not select goals.** `mob_ai` (entities.rs ~3594)
   first runs `mob_ai_inner` — a ~1,900-line early-return if-chain that
   decides *and executes* (shooting, spawning, sounds, fuse) — and only
   afterwards arbitrates the single already-chosen goal against previously
   running goals, which are fed back with `can_continue: true` forever.
   Consequences: (a) side effects happen even if the selector then blocks
   movement; (b) a non-interruptable Fuse can hold MOVE/LOOK after the
   inner chain has moved on; (c) no concurrent goals (vanilla runs
   float+look+target+move simultaneously — here look-at-player only when
   idle-wandering, no FloatGoal at all: land mobs in water just get
   buoyancy in physics); (d) only 8 `Goal` variants for 81 mobs.
   `goal_priorities()` (~7886) is documentation/test surface, not the
   registered goal set. Horizon: `mobs/goals.rs` real arbitration with
   per-goal can_use/can_continue/start/stop/tick + separate target selector.
   Fix (the big 0.7.0 refactor): split `mob_ai_inner` into goal objects
   (Float, Panic, Avoid, Breed, Tempt, FollowParent, Melee, Ranged, Stroll,
   LookAt, LookAround + target goals HurtBy/NearestAttackable) registered
   per mob from a table; selector ticks them; brain mobs (villager, piglin,
   warden, bee, allay, axolotl, frog, goat, camel, sniffer, armadillo)
   get activities/memories/sensors. Touch: entities.rs 1015-1175,
   3330-5299. This is the single highest-leverage fix for "dumb".
7. **Brain memories are mostly decoration.** Sensors write
   `nearest_hostile`/`nearest_player` every 10 ticks for *every* mob;
   only villager flee, golem targeting, warden/bee anger and the stung-bee
   timer read memories. No POI memory (bed/bell/meeting point), no
   `walk_target`/`look_target` memory, no piglin hunt/admire activity
   (admire is a timer field), `brain_activity` only villager/piglin and
   only villager schedule is acted on. Fix with (6).
8. **No entity persistence.** No save/load of mobs found in server.rs —
   villagers (profession/trades/gossip), tamed animals, name-tagged mobs,
   equipment, babies all vanish on restart/chunk unload. Vanilla persists
   entities per chunk. Fix: serialize `Mob` (+VillagerState) into chunk/
   entity storage. Touch: server.rs world save, entities.rs Mob struct.
   (Verify against world-save code before scheduling — grep found no
   mob save path.)
9. **Trade UI still absent.** `interact_mob` villager branch sends a chat
   message "trade UI packet pending"; `execute_trade` is never called from
   server.rs; no UpdateTrade packet builder in packets.rs. Trading,
   reputation pricing, level-ups are unreachable in game.
   Fix: packets.rs UpdateTrade (protocol 766) + container/trade packet
   handling in server.rs, apply inventory, gossip on hurt/kill/trade.
10. **No illager patrols, no wandering trader spawn, no village POI
    system.** Raid machine is wired (Bad Omen near villager → waves, boss
    bar, horn, Hero of the Village) but: trigger is "any villager within
    32" not village/POI centre; no patrols (pillager captain + banner),
    no outpost, raiders don't path to village centre/bell, no
    celebration/fireworks, leader banner equipment not sent, ravager
    rider seating absent, raid boss-bar entity id is a fake negative id
    (verify client accepts). Villager POI: workstation claim scans ±8
    blocks and *steals* any workstation (no claim ownership, two villagers
    can claim the same block, no bed/home POI — `home` is spawn position,
    Rest = walk to spawn point, no sleeping, no bell/meeting, no gossip
    sharing between villagers, no farmer harvesting/planting/composting,
    no food sharing, villager breeding absent — food_level never changes).
    Fix: POI registry (bed/job/bell with claimant), patrol spawner,
    trader spawner. Touch: entities.rs villager block ~3980-4200,
    6910-7860; server.rs tick_raids/interact.
11. **Taming/ownership is a tag, not a system.** Wolf/cat: 1/3 tame roll in
    entities, but server `ItemOnEntity::Tame` path just inserts
    `velors:tamed` tag (100%, no consume logic parity, two competing tame
    paths!). No owner field → no follow-owner, sit/stand, teleport-to-owner,
    attack owner's target, collar colour, cat gifts, wolf armour effect.
    Saddle/lead/horse-armour = tags only: **horses cannot be ridden**
    (mount only for boat/minecart), no temper/breaking, no jump charge,
    no speed/health/jump-strength variance, no chest on donkey/llama,
    lead has no physics/attachment packet, name-tag works but
    Dinnerbone/Grumm/jeb_ easter eggs absent. Metadata: no saddle/tamed/
    sitting/collar/variant keys in `mob_metadata_bytes` (only sheep colour,
    villager profession, creeper swell, shulker, xp, tnt, frame, vehicle
    seat) — so even tagged state is invisible to the client.
    Fix: owner/sitting/saddled fields + metadata flags + follow goal +
    ride physics. Touch: entities.rs Mob/metadata/interact, server.rs
    interact_mob/mount.
12. **can_pick_up_loot rolled but pickup behaviour absent** (documented in
    docs/MOB_AI.md, still true): zombies/skeletons never pick up items/
    armour, no equipment swapping, no held-item drop of picked-up gear.
13. **Conversions absent:** piglin/hoglin → zombified in overworld,
    villager → zombie villager (zombie kill), zombie villager curing,
    zombie → drowned, skeleton → stray, mooshroom lightning → brown,
    pig → zombified piglin, fox/villager etc. `zombif` grep hits are only
    the zombified_piglin def. Fix: conversion timers in tick_one_mob.

## S1/S2 — Pathfinding & movement

14. Width-aware A* exists, but: goal clamped to 24 blocks and node cap 768
    with partial-path-to-best-node — long chases repath in 24-block hops
    and can orbit obstacles; no path recalculation when the *path* becomes
    invalid (block placed), only goal-moved check; smoothing uses LOS at
    feet+0.5 which can cut corners through 1-block lips for wide mobs;
    diagonal corner-cut check uses same-Y cells only.
15. **Doors:** pathfinding treats doors as passable for villager/hard-zombie,
    and physics `passable_doors` only for villagers (they ghost through
    closed doors — no open/close toggle, no door state change broadcast);
    hard zombie door-breaking exists (240 ticks) but only zombie, not
    vindicator/ravager; no fence-gate/trapdoor handling; iron golem/villager
    door etiquette absent.
16. **Water:** land mobs avoid deep water in A* and float in physics, but
    no swim navigation (surface swimming to target, exiting water onto
    bank is jump-spam), drowned is Melee+float (no true swim/chase in
    water, no land/water speed change), aquatic mobs use random
    swim_wander with no obstacle avoidance (fish wedge in walls), guardian
    is Ranged archetype with vy hack, dolphin/axolotl/turtle/frog use
    land wander out of water. No breath/drowning for land mobs.
17. **Flying:** bee/parrot/bat/allay/phantom/vex/breeze/wither/blaze/ghast
    share wander+hover-sine; no 3D pathfinding (fly straight into walls/
    ceilings, stuck detection only when on_ground), bat never hangs/sleeps,
    bee has no hive/flower/pollination, phantom swoop is a vy formula
    (no circling phase, spawns in ambient table instead of insomnia),
    vex doesn't phase through blocks (physics collision applies),
    wither has no spawn sequence/charge/boss bar/skull variants.
18. Jump: physics auto-jump when blocked + step-up 1.0 (vanilla step 0.6,
    mobs jump 1 block) — mobs step up full blocks without jump animation
    and can step onto fences/walls vanilla mobs can't; spider climb only
    for `spider`, not cave_spider; no ladder/vine climbing; slime/rabbit
    hop exists, frog/goat/camel movement generic.
19. Simulation-distance partition: mobs outside 64 blocks (default) freeze
    completely (no despawn check, no growth, raid raiders frozen) and
    partition rebuild clones/moves the whole mob vec every tick
    (`std::mem::take` + partition) — perf + behaviour cliff at boundary.
    Movement broadcast throttled to every 2 ticks (10 Hz) with 0.5-block
    deadband — visible rubber-banding on fast mobs (horse 5.5 b/s).

## S2 — Per-mob behaviour gaps (archetype ≠ vanilla)

- **Villager:** see 9/10. Also no biome type metadata, no baby play/
  follow, no panic-to-bell, no flee-to-home, trade offers are a subset
  table (no enchanted book/armour randomisation, no second buy item,
  demand/restock only via unreachable trade path).
- **Iron golem:** targets nearest hostile from sensor (incl. creepers
  excluded — correct), but no village anchor/patrol, no poppy offering,
  crack stages/healing metadata absent (heal interact exists), spawn from
  panic exists (≥3 villagers, 2%/tick, no gossip/bed requirement, no
  cap per village beyond golem_near 32). Snow golem: snowball + trail,
  melts in hot biomes/rain absent, pumpkin shear exists server-side.
- **Warden:** anger from sprint/close + melee only; no vibration system
  (sculk sensors/shriekers, projectile/landing vibrations), no sniff/
  investigate, no emerge/dig animation or despawn, sonic boom is instant
  hitscan damage (no charge, no armour/shield bypass flag), darkness
  effect absent. Def exists, behaviour is Melee + boom.
- **Bee:** sting→die timer + anger exist; no pollination/hive/flower,
  no nectar metadata, group anger absent (only the hit bee), breed food
  is flowers but no hive return.
- **Wolf/cat/fox/ocelot:** prey lists exist; tame/owner absent (11);
  wolf pack anger, cat creeper/phantom deterrence radius only via flee
  goal, fox sleep/berry/item-holding/pounce absent, ocelot trust absent.
- **Horse family:** Animal archetype; no riding/taming/temper/stats/
  breeding genetics (horse+donkey→mule absent — breed is same-species
  only), skeleton/zombie horse traps absent, llama caravan/spit exists
  as Ranged, no chest/decor.
- **Aquatic:** squid/glow squid ink is smoke particle, no jet escape;
  pufferfish inflate/poison absent; tropical fish variants metadata
  absent; axolotl play-dead/hunt/regeneration absent; dolphin grace/
  treasure absent; turtle home beach/egg-laying absent; frog tongue/
  frogspawn/tadpole growth absent (tadpole is Swim def only).
- **Nether:** piglin barter/gold-neutrality/group aggro exist; no
  bastion behaviour, baby piglin play, hoglin hunt by piglins exists,
  strider lava-walk/shiver/saddle-ride absent (Animal on land),
  magma cube split exists, blaze burst exists, ghast fireball exists
  (no deflection), wither skeleton/wither see above, piglin brute is
  plain Melee.
- **End:** enderman stare/teleport/block-carry exist (carry not rendered —
  no held-block metadata/equipment); shulker bullet exists (no homing —
  check projectile steering), shell open/close metadata static 30,
  endermite lifetime exists; **ender dragon**: circle/perch lerp only —
  no health phases, crystal healing, breath, egg, portal, boss bar.
- **Illagers:** evoker fangs are instant damage (no fang entity), vex
  summon exists; illusioner bow only (no clones/blindness); pillager
  crossbow is arrow projectile (no charge pose/metadata); vindicator
  plain melee (no Johnny), ravager plain melee (no roar/stun, no rider).
- **Passive misc:** panda genes/sneeze, goat ram/horn, armadillo roll/
  scute, sniffer dig/seed, camel dash/sit/2-rider, allay item pickup/
  note-block, parrot dance/shoulder, bat hang, rabbit killer variant,
  chicken jockey / spider jockey / baby zombie chicken-riding absent,
  sheep colour genetics (baby copies parent A colour only), mooshroom
  stew/shear-to-cow partial.
- **Hostile misc:** creeper charged/lightning + swell metadata every
  5 ticks (choppy), skeleton strafe exists but no bow-draw metadata/
  aim lead beyond 6-tick player velocity, witch potion choice simplified
  + held potion not shown, slime size health/damage approximations,
  silverfish infested-block summon is a spawn clone (no block break),
  guardian beam no visual/metadata, elder guardian mining fatigue absent,
  breeze wind charge no knockback/interaction, creaking heart link
  absent (1 HP def, freeze-when-looked exists), bogged shear/mushroom
  drop server-side only.

## S2 — Spawning, caps, despawn, equipment, drops/XP

20. Spawn cadence: one round every 20 ticks for all categories
    (`spawn_pass_interval` exists but server uses fixed interval config);
    passive attempts only when `tick % 100 == 0` inside that round →
    effectively every 100 ticks, not vanilla 400-tick creature cycle with
    per-category attempts. Caps: category caps 70/10/5/20 with Neutral
    folded into Hostile (vanilla Bedrock has separate density caps);
    cap counting is per-player 128-block radius, overlapping players
    double-count attempts; no spawn-chunk/density checks, no
    structure-specific spawns (witch hut, mansion, monument, bastion,
    trial chambers), no phantom insomnia, no wandering trader, no patrol.
21. Light model is surface/time + emissive scan, not light propagation —
    cave/torch-lit spawning wrong both ways (documented). Spawn position
    24-64 blocks ring (vanilla attempts in 128 sphere, despawn rules
    interact); pack validation good. Baby chance only zombie-family/
    piglin (vanilla baby animals in passive packs absent), sheep colour
    roll simplified, horse stats/variants absent, villager profession/
    type at village gen — check structures.rs (not inspected here).
22. Despawn: 128 instant / 32+600-tick random exists for natural
    hostile/neutral/water; passive natural mobs never despawn (correct-ish)
    but also never persist (8); name-tagged check exists, tamed/leashed/
    equipped persistence flags don't (tags not checked). Endermite 2400
    exists; vex lifetime, phantom despawn-at-day, drowned daylight
    behaviour approximations.
23. Equipment: rolls + packets + armour reduction + 8.5% drop exist;
    enchantments on gear absent, helmet durability cost absent, regional
    difficulty absent (documented), offhand/shield mobs absent, banner
    captain absent, equipment not persisted, pickup absent (12).
24. Drops/XP: loot tables are flat DropDefs — no looting bonus, no
    player-kill-only rare drops distinction beyond gear, XP only on
    player kill (correct) but no XP for breeding via player? (breed XP
    exists), baby no-drop correct, cooked-on-fire correct; missing:
    wither rose, creeper head (charged), dragon egg/XP fountain, elder
    guardian sponge exists, raid totem exists; `doMobLoot` respected,
    `doTileDrops` in explosion respected.

## S3 — Sounds, particles, metadata, values

25. Sound bases missing for vindicator, evocation_illager, ravager, vex,
    skeleton_horse, zombie_horse, tadpole, tropical_fish, pufferfish,
    illusioner → silent hurt/death/ambient. Suffixes used are only
    say/hurt/death + a few specials; vanilla step/attack/charge/eat/
    drink/celebrate sounds absent; ambient chance is per-20-tick 2%
    flat for all mobs (no per-mob interval/distance falloff — PlaySound
    broadcast to whole dimension, no distance cull in server Sound arm).
26. Particles: see S0-4. No hearts beyond ActorEvent 21, no villager
    angry/happy, no golem crack, no warden sonic particles, no bee
    pollen, no splash/wake for swimmers.
27. Metadata coverage thin (11): variant/colour for horse/llama/cat/wolf
    collar/fox/tropical fish/parrot/axolotl/frog/panda, villager biome
    type + level badge, pig saddle, strider saddle, shulker facing,
    guardian beam target, creeper charged flag, enderman held block,
    baby scale is metadata scale 0.5 (hitbox scale follows `scale` —
    verify baby hitbox vs vanilla per-mob).
28. Values: speeds are blocks/s approximations; follow ranges, damage
    tables mostly wiki; knockback resistance table partial; attack
    cooldown flat 20 ticks all melee; ranged cooldowns flat per type.
    docs/MOB_AI.md is stale (says 30 mobs, v0.5.2) and HORIZON_MOB_AI.md
    audit section predates the 0.6.5 roster — update docs with 0.7.0.

## Suggested 0.7.0 order

1. S0 death/hurt sequence (corpse state + health sync + dedupe hurt +
   death particles) — small, phone-verifiable, EXBY-visible.
2. Trade UI packet + execute_trade wiring (9) and metadata pack (27/11
   visible state).
3. Goal-object refactor (6/7) mob-family by mob-family, starting
   passive animals + zombie/skeleton, brain for villager/piglin/warden.
4. Owner/tame/ride system (11), conversions (13), patrol/trader/POI (10).
5. Persistence (8), spawn cadence/caps (20), per-mob specials (S2 list),
   sounds/particles (25/26).
