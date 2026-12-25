# bedrock-entity-sidecar

Separate Go process importing Bedrock entity
(github.com/bedrock-bedrock/entity, PolyForm Noncommercial +
additional permissions; see LICENSE.bedrock / NOTICE.bedrock.md /
ADDITIONAL-PERMISSIONS.bedrock.md). Never vendored into velors;
`install.sh` clones the pinned commit at install time and
builds this binary beside the server (Windows `.exe`, Linux,
Android `libbedrock_entity_sidecar.so` in APK jniLibs executed
from nativeLibraryDir, like the worldgen sidecar).

Selected by `mobai=bedrock` (default) in server.properties:
`Select mobai 'bedrock' or 'java'(faster): (default bedrock)`.
`mobai=java` runs the in-process Velors-copy mob AI instead
and never spawns this process. Engine selection is exact:
under `mobai=bedrock` Bedrock owns mob AI and there is no
fallback to java decisions — if this sidecar is missing or
crashes, mob AI idles (physics/lifecycle still tick) and the
server log says so loudly; at startup the server refuses to
run with `mobai=bedrock` and no sidecar.

## Ownership

Bedrock goal selectors decide targeting, movement and combat.
Movement waypoints come from Bedrock's own pathfinder
(`entity/path`) over the real block grid velors sends;
combat intents come from the melee / ranged / fire-at-target
/ swell / guardian-beam / sonic-boom / ram / swoop / charge /
delayed-attack goals. velors only applies the decision:
physics integration (gravity, drag, collision, step, jump
execution on the path), projectile/damage/explosion event
realisation from species data tables. The local (java) goals,
pathing, targeting and combat initiation do not run at all
for a bedrock-owned mob (`entities::AiOwner`), including the
species movement decisions that used to hide in physics
(breeze leap, hop cadence, float swim-up, door breaking,
local look selector) and the local post-phase passes
(ground-loot pickup, villager gossip, panda sneeze reaction,
group-anger targeting).

## Protocol v2 (JSON lines over stdin/stdout)

- `{"type":"hello"}` →
  `{"type":"hello","engine":"bedrock-entity","protocol":2,
  "goals_wired":171,"goals_total":178}`
- Tick request: `tick`, `day`, `time`, `difficulty`,
  `peaceful`, `mob_griefing`, `rain`, full `mobs` snapshot
  (kind/category/behavior, position/velocity, yaw/pitch,
  health, size, speed blocks/second, follow range, ground/
  water/lava/fire state, baby/sitting/angry/in-love, owner,
  current target, last attacker, held item, creeper
  swell/fuse/ignited, home), `players` (position/velocity,
  yaw/pitch, gamemode, health, held item, armour coverage),
  and `grids`: palette-encoded real block grids
  (81×25×81 around the snapshot mobs per dimension, palette
  of `[name, flags]`, base64 cells, resent every 6 ticks and
  cached here between sends). Grid flags: solid, water,
  lava, door, fence/wall, slab, stairs, trapdoor, leaves,
  hurts, climbable, open, fence gate.
- Tick reply: one decision per mob — `target`, `move`
  waypoint + `speed` (blocks/second), `look` point,
  `attack {target, damage?, knockback, cause}`, `shoot
  {target, power, def?, from?, dir?}`, `swell` direction,
  `jump`, `vel` (direct velocity), `teleport`, `panic`,
  `sitting`, `breed` partner, `set_blocks`, `break_blocks`,
  plus the extended intents listed under Coverage.

Decision batch is capped at the 64 nearest mobs per tick
(perf); mobs past the cap stay bedrock-owned and idle that
tick, logged once. Blocks outside the ±40-block grid read as
air, so pathing/targeting beyond the grid is the honest
limit (follow range 32 > grid radius).

## Coverage (honest)

171 of the 178 registry goals are wired (`wiredGoals` in
main.go, registry names from Bedrock `component/goals.go`):
the original 40 plus the extended sets in `goals_extra.go`
assigned per vanilla species with BDS default configs (or a
small documented hand config where BDS defaults carry no
species data: evoker summon/send-event choices, avoid-block
lists, lay-egg targets, charge-held-item arrows, witch
potions, tempt foods). Interfaces live in `interfaces.go`
over the extended snapshot; every wired goal has a real
caller in `buildGoals`/`addExtraGoals` and an output effect
applied by velors (`bedrock_apply` / server event arms).

Extended snapshot: mob/player armour piece names (piglin
gold-armour exemption is real now), held block, can-pick-up,
saddled/rider/leashed, sheared/size/charged/nectar/air,
villager profession/bed/bell/workstation/sleeping/food/
seeds/trading-with, warden anger, dragon crystal count,
piglin offhand + 8-slot inventory + admire deadline, named,
pushed-by, ground item entities near the batch (cap 128),
raid dimensions, player sprinting. Goal sets rebuild when
owner/baby/held item/profession changes.

Extended decision intents: `spawns` (evoker vex; fangs are
realised as particle + damage at the fang point), `drops`
(barter loot is a sentinel velors rolls from its Bedrock
barter table), `remove_self` (warden dig), `doors`
(open_bit only, direction/hinge preserved), `held_set`/
`held`, `armor_set`, `effect`, `heal`, `actor_events`,
`sleeping`, `poi_claim`, `anger_delta`, `work_stamp`
(villager restock), `home_set`, `ride` (find_mount),
`take_items`, `inventory`/`inv_set` (piglin persistent;
other species' sidecar inventory is session-only),
`events` (send_event choices: wololo recolour, illusioner
mirror marker; velors: realization sentinels for cat gift,
skeleton-horse lightning trap, frog pull/remove/loot,
sniffer dig loot, admire start).

Not wired (7 of 178), with blockers:

- `aquatic_charge_attack` — nautilus is not a velors mob.
- `circle_around_anchor` — happy ghast is not a velors mob.
- `float_tempt` is wired for bee only as the flying tempt
  variant; its vanilla carrier is the happy ghast.
- `timer_flag_1/2/3` — definition-config goals: without the
  species' entity JSON (duration/cooldown/on-start/on-end
  component-group events) the flag has no consumer; wiring
  an inert flag would be fake coverage.
- `transport_items` — copper golem + real containers are
  not in velors.
- `use_kinetic_weapon` — kinetic spear/nautilus state is
  not in velors (`KineticReach` reports not-ok).

Known limits of the wired set (candidate, not phone-proven):

- Not definition-driven: vanilla entity JSON component
  groups/priorities/per-species configs are not loaded
  (no Mojang definitions are embedded or redistributed);
  configs are BDS defaults + the hand configs above, so
  priority order is velors' approximation of vanilla.
- Sound/particle hooks in the sidecar are mostly no-ops
  (no Bedrock-to-velors sound-id mapping); goals whose main
  effect is movement/combat/state still act, their sounds
  may not play.
- Warden vibration input is not in the snapshot: anger
  comes from velors state, suspicion is sidecar-side;
  emerge/roar/sniff/investigate/dig run, vibration-driven
  anger growth does not.
- Allay noteblock goals run but `HeardNoteblock` has no
  input yet, so give-to-owner is the live path.
- Dragon node ring is synthesised around home (podium
  approximation), crystal count is real; breath is an
  event marker, crystal healing/contact damage from the
  local dragon machine do not run under bedrock.
- Villager POI claim does not check other villagers'
  claims; crop growth state is not in the grid (found
  crops read as grown); trade_interest has no offer list
  in the snapshot, so it only looks.
- Pet sleep-with-owner has no owner bed/sleeping input.
- Grid radius ±40 covers follow range 32-35 around the batch centroid; decision batch cap
  64 mobs/tick; goal state resets when a mob leaves the
  batch. Blocks outside the grid read as air.
