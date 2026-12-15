# velors 0.7.0 — Player mechanics & survival gaps (listing only)

Scope audited 2026-12-15 (0.6.5 tree): `src/player.rs` (623 lines),
`src/server.rs` (damage/vitals/effects/fire/bed/respawn/attack paths),
`src/inventory.rs` + `src/gameplay.rs` + `src/items.rs` (armor/food/effects
tables), plus `src/packets.rs` (attributes/effect ids) and the player-damage
event sources in `src/entities.rs` where they feed `damage_player`.
No code was changed for this listing. Line numbers are current-tree anchors.

Severity: **P0** = survival is broken/exploitable or a headline system does
nothing · **P1** = clearly non-vanilla, felt in normal play · **P2** = detail
wrong/missing, felt in specific situations · **P3** = polish/cosmetic.
"Fix location" = where the fix belongs, not a patch.

## Headline: why EXBY takes no fall damage

Fall damage *exists* on paper and the formula is right, but the pipeline
that feeds it is client-position-driven and has several reset paths that
eat the accumulated distance before `damage_player(..., "fall")` ever runs:

1. `player.rs:542-580 physics_step` only sets `last_fall_damage` in the
   `hit_down` branch. The `else` branch (`player.rs:568-575`) sets
   `on_ground = on_ground_at(...)` (AABB shifted down 0.01) and
   `fall_distance = 0.0` **without computing damage** — a landing step that
   ends within ~0.01 blocks above the surface resets the fall silently, and
   next tick `was_airborne` is already false, so `hit_down` can't recover it.
2. `server.rs:2794-2855 handle_auth_input` runs `physics_step` from the
   *previous client position* with velocity overwritten each packet from the
   client delta (`server.rs:2833-2843`), then accepts `client_feet` and, if
   the client looks grounded, again does `fall_distance = 0.0`
   (`server.rs:2840-2842`). Server fall tracking therefore depends on the
   predicted step colliding in exactly the same packet the client lands;
   any desync (correction branch `dist_pred > 1.5`, `aabb_collides_at`
   branch, force-move-sync) drops or resets it. There is no independent
   server-side "highest Y since leaving ground / landing Y" tracking, which
   is the robust way (vanilla tracks fall distance in the entity tick, not
   in movement-packet prediction).
3. Idle physics (`server.rs:11044-11055 tick_sessions`) calls
   `physics_step(None)` and **never consumes `last_fall_damage`** — a fall
   that lands while auth input is stale (>100 ms) deals nothing.
4. `server.rs:2573-2590 handle_move` (legacy MovePlayer) teleports the
   player state to the client position with no physics/fall tracking at all.
5. Config/gamerule are *not* the cause: `fall-damage=true` in
   `server.properties:94`, default gamerule `falldamage=true`
   (`packets.rs:350`), gate at `server.rs:10065`.

Fix direction (0.7.0): track fall in the server tick from authoritative
position deltas (peak-Y → landing transition, landing surface check), apply
on the grounded transition regardless of which packet/tick produced it, and
delete the silent resets. Add a regression test: scripted auth-input fall
of 4/10/23 blocks → 1/7/20 damage; fall into water/hay/slime → reduced/zero.

---

## P0 — survival-breaking

| # | Gap | Evidence | Fix location |
|---|-----|----------|--------------|
| P0-1 | **Fall damage unreliable/absent in real client play** (see headline). Formula `ceil(fall-3)` itself is vanilla (`player.rs:558`), gamemode gate 0/2 correct, Feather Falling EPF wired (`server.rs:10120-10124`). | resets at `player.rs:573`, `server.rs:2841`; idle path drops it `server.rs:11052`; MovePlayer bypass `server.rs:2585` | `player.rs physics_step` + `server.rs handle_auth_input/tick_sessions`: tick-based fall tracking |
| P0-2 | **No drowning at all.** No air/oxygen field anywhere (`PlayerState`, `packets.rs:251-286` has none); no bubbles, no 2-damage/20t drown ticks, Respiration/Water Breathing/Conduit Power/Turtle Helmet do nothing. `drowningdamage` gamerule gate exists (`server.rs:10069`) but nothing ever calls it. Underwater is 100% safe forever. | grep: `drown` only in gamerule/armor-bypass lists | new `air` in `player.rs Player` + `server.rs tick_vitals` (head-in-water check, 300t air, refill rate, effect/enchant modifiers) + air attribute/metadata in `packets.rs` |
| P0-3 | **No suffocation.** Head inside a solid block (sand/gravel collapse, piston, teleport, respawn-in-bed) never damages. No check exists. | grep `suffocat` = 0 hits | `server.rs tick_vitals` or new `tick_environment`: eye-cell solid & suffocating-block list, 1 dmg/10t (Bedrock), creative/spectator exempt |
| P0-4 | **No void damage.** Falling below the world (End void, bedrock hole) = fall forever, no 4 dmg/10t below dimension floor, no death, soft-lock until disconnect/teleport. `cause=="void"` handling exists in `damage_player` (absorption/totem bypass, `server.rs:10147,10194`) but nothing emits it. | grep `position.1 <` = 0 hits | `server.rs tick_world/tick_vitals`: per-dimension min-Y check → `damage_player(4.0,"void")` every 10t |
| P0-5 | **Shield does not block mob melee.** `damage_player` blocks only causes `player\|mob\|melee\|arrow\|trident` (`server.rs:10104-10108`), but mob melee events carry `cause = e.short` (e.g. `"zombie"`, `entities.rs:4652,4950`), which never matches. Shield only works vs PvP/arrows/tridents. | `server.rs:10104` vs `entities.rs:4652` | normalize damage causes at `entities.rs` event emission or match by damage *kind* enum in `server.rs damage_player` |
| P0-6 | **No hurt invulnerability frames.** No `hurt_timer`/last-damage tracking in `Player`/`damage_player`: every hit lands full — mob swarms, projectile + melee same tick, fire ticks stacking with lava, click-spam PvP. Vanilla: 10t window, only the excess over the previous hit applies. This also makes several P1 items far deadlier than vanilla. | grep `invulner\|hurt_timer` = 0 hits | `player.rs Player` fields + `server.rs damage_player` gate (exempt void/starve/drown-style periodic causes per vanilla) |
| P0-7 | **Lava contact damage missing.** `tick_player_fire` only ignites (300t) and burn-ticks 1 dmg/20t (`server.rs:6647-6670`); the comment "lava damage itself is applied by the environment damage path" (`server.rs:6649`) refers to a path that does not exist. Vanilla lava = 4 dmg per 10t contact + burning. Standing in lava is currently ~1 dmg/s. Same missing environment path ⇒ **cactus (1/10t), magma block (1), campfire (1, soul 2), sweet berry bush (1 while moving), wither rose, powder-snow freeze** all deal nothing. | grep `cactus\|magma\|campfire` damage = 0; `freeze` only gamerule | new `server.rs tick_environment_damage` (feet/head/adjacent cells, per-block cadence, armor applicability per cause) called from `tick_world` |
| P0-8 | **Death drops lose armor/offhand and all XP silently.** `kill_player` drops only inventory 0-35 (`server.rs:10284-10290`); armor (4), offhand, cursor, crafting grid stay on the corpse and are kept through respawn for free. XP is neither dropped (vanilla: `min(7×level,100)` orbs) nor cleared — death is XP-free. Curse of Vanishing ignored. | `server.rs:10267-10338` | `server.rs kill_player`: drop armor/offhand/cursor, spawn XP orbs, clear `xp_total` (unless keepInventory), vanishing check |
| P0-9 | **No player-state persistence.** Snapshot writes only world metadata + containers (`server.rs:1709-1740`); join always creates a fresh `Player` at world spawn, full health/hunger, empty inventory, no spawnpoint (`server.rs:1833-1845`, `player.rs:145-231`). Disconnect/restart = total survival reset. (May be tracked elsewhere as a world-save item; listed here because it nullifies every survival system below.) | `server.rs write_snapshot`, `handle_msg NewSession` | player save/load keyed by username/uuid: position, dimension, health, hunger, saturation, xp, inventory+armor+offhand, spawnpoint, gamemode, effects |

## P1 — clearly non-vanilla in normal play

| # | Gap | Evidence | Fix location |
|---|-----|----------|--------------|
| P1-1 | **Exhaustion model wrong.** Only source besides regen/hunger-effect is sprinting: `+0.1` **per tick** while sprinting on ground (`server.rs:11258-11260`) = 2.0/s, vs vanilla 0.1 **per metre** (~0.56/s at sprint speed) — drains ~3.5× too fast, and drains while sprinting into a wall. Missing exhaustion: jump 0.05, sprint-jump 0.2, swim 0.01/m, break block 0.005, attack hit 0.1, take damage 0.1. Walking correctly costs 0. | grep `exhaustion` = only `server.rs:11259,11277,11379` | `server.rs tick_vitals` (distance-based sprint/swim) + hooks in jump/attack/break/damage paths |
| P1-2 | **Starvation floor ignores difficulty.** Stops at `health > 1.0` on every difficulty (`server.rs:11285-11290`): Easy should stop at 10 HP, Normal at 1 HP, Hard can kill. Peaceful still drains exhaustion/hunger (shouldn't) and has no peaceful health regen/hunger refill. | `server.rs:11285` | `server.rs tick_vitals` difficulty table |
| P1-3 | **Adventure mode hunger frozen.** `tick_vitals` returns unless `gamemode == 0` (`server.rs:11255`); vanilla adventure drains/regens/starves like survival. (Creative/spectator correctly exempt.) | `server.rs:11255` | `server.rs tick_vitals` gate `matches!(0\|2)` |
| P1-4 | **Sprint not gated by hunger/blindness.** `FLAG_START_SPRINTING` accepted unconditionally (`server.rs:2691-2698`); vanilla can't sprint at hunger ≤6 or while blind. Server also never force-stops sprint when hunger drops. Client mostly enforces this, so it's an exploit/consistency gap rather than visible in honest play. | `server.rs:2691` | `server.rs handle_auth_input` + `tick_vitals` |
| P1-5 | **Fire/lava bypass armor points.** `damage_player` routes fire/lava with 0 armor points, EPF only (`server.rs:10125-10131`). Vanilla armor *does* reduce fire/lava (only fall/starve/drown/suffocation/void/magic/wither/freeze-style causes bypass armor; Fire Protection EPF stacks on top). Full diamond currently burns like naked except enchants. | `server.rs:10116-10137` comment asserts the opposite | `server.rs damage_player` cause table |
| P1-6 | **Armor durability wrong.** Every damaging hit damages **all four** pieces by 1 (`server.rs:10162-10166`), including fall/fire/starve-type causes that bypass armor; vanilla: only armor-applicable damage, amount `max(1, floor(damage/4))` per piece. Fully-absorbed hits return before durability (`server.rs:10153-10159`) — inconsistent with the rest. Shield blocks take no durability at all (vanilla: `floor(damage)+1` when damage ≥3… Bedrock rule to confirm). | `server.rs:10153-10166` | `server.rs damage_player` + shield branch |
| P1-7 | **Shield is main-hand-only, omnidirectional, instant.** Only held shield via `use_item_air` raises it (`server.rs:9512-9521`); offhand shield + sneak (the normal Bedrock way) does nothing. No frontal-arc check (`items::shield_blocks` exists, unused — blocks hits from behind), no 5t raise delay, no movement slow while blocking, doesn't block explosion/fireball causes, axe-disable only in PvP (vindicator axe won't), no cooldown visual packet, blocking persists until `release_item` even if item swapped. | `server.rs:9512,10102-10109,12592-12605`; `items.rs:504` unused | `server.rs use_item_air/handle_auth_input` (sneak+offhand), `damage_player` (arc check needs attacker position — causes currently carry none) |
| P1-8 | **No swim/climb/special-block movement physics.** `physics_step` knows only walk/sprint/sneak/fly + gravity (`player.rs:460-580`): no water buoyancy/drag/swim-sprint, lava slow-sink, ladder/vine/cave-vine/scaffolding climb, cobweb, soul sand/honey slow, slime bounce, bubble column, powder snow sink. Client position is accepted within 1.5 blocks (`server.rs:2817-2843`) so it *looks* playable, but server velocity/fall/on-ground are wrong in all of these (fall into water, climb-then-fall, web landing), and prediction mismatch can rubber-band (`correction` branch). Depth Strider, Frost Walker, Soul Speed, Swift Sneak, Aqua Affinity: not wired anywhere. | grep `swim\|climb` in player/server = 0 | `player.rs physics_step` medium detection (feet/head block) + enchant modifiers from `inventory.rs` |
| P1-9 | **Sleep = instant night skip by one click.** Bed click at night sets `time_of_day = 0` immediately (`server.rs:8262-8270`): no sleeping state/animation, no all-players/`playersSleepingPercentage` rule (gamerule doesn't exist), no wake-up on damage, no phantom insomnia reset (no time-since-rest tracking), `occupied` hardcoded `false` (`server.rs:8230`), monster check is 8-block radius + partial mob list, no distance-to-bed check. Spawnpoint is set even on a failed/daytime click (that part is vanilla) but stored as bed-top `pos+1` with no obstruction/bed-still-exists validation at respawn. | `server.rs:8218-8280`; `items.rs:576-585` | `server.rs try_hand_block Bed` + sleeping state in `player.rs`, respawn validation in `handle_respawn` |
| P1-10 | **Respawn doesn't reset survival state.** `handle_respawn` sets health/hunger 20 and position only (`server.rs:10351-10364`): saturation/exhaustion keep pre-death values, effects keep ticking through death, absorption pool survives, velocity/fall/fire (fire cleared in kill) — and `doImmediateRespawn` gamerule is defined (`packets.rs:348`) but never read; hardcore death → spectator not implemented (`hardcore` only sent in StartGame). Respawn anchor charge is never consumed on respawn; bed/anchor broken or obstructed still respawns there (no "bed missing/obstructed" fallback to world spawn). World-spawn respawn ignores `spawnradius` scatter/safety. | `server.rs:10340-10380,8453-8480` | `server.rs handle_respawn/kill_player` |
| P1-11 | **Death message ignores `showdeathmessages`.** `damage_player` passes `None` when the gamerule/config is off (`server.rs:10255-10261`), then `kill_player` does `message.unwrap_or_else(\|\| "X died")` and broadcasts unconditionally (`server.rs:10324-10337`). Also messages are generic `X died (cause)` with raw internal cause strings (`zombie`, `on_fire`) instead of vanilla death messages. No hurt sound/animation broadcast to other players on damage (only victim gets health/attributes, `server.rs:10167-10175`). | `server.rs:10255,10324` | `server.rs kill_player/damage_player` |
| P1-12 | **Explosion damage has no exposure/occlusion.** `entities::explode` damages by centre distance only (`entities.rs:3018-3045`): standing behind obsidian/walls takes full damage; knockback is horizontal-only via `knockback_player` (fixed +0.4 vy). Blast Protection EPF is wired (cause `explosion`), difficulty scaling exists, but peaceful still takes TNT/bed explosion damage (correct for TNT; verify bed/anchor). Block destruction is a random sphere, not raycast blast resistance (out of player scope, noted). | `entities.rs:3008-3100` | `entities.rs explode` (raycast exposure) + `server.rs knockback_player` |
| P1-13 | **Knockback ignores resistance and momentum.** `knockback_player` overwrites velocity with `(dir×strength, 0.4)` (`server.rs:12287-12302`): netherite/attribute knockback resistance unused (`gameplay::knockback_velocity` implements it, unused for players), existing velocity discarded, no on-ground friction difference, explosion/mob/PvP all identical shape. Sprint-hit doesn't stop the attacker's sprint (no w-tap mechanic). | `server.rs:12287`; `gameplay.rs:533-544` unused here | `server.rs knockback_player` |
| P1-14 | **No attack-rate limit (Bedrock has no Java cooldown — correctly absent — but also no floor).** `player_attack_mob` can be invoked per packet with full damage/crit/knockback; vanilla Bedrock still has swing timing. Combined with P0-6, packet-spam = instant kills both ways. Crit conditions incomplete: `!on_ground && vy<0 && !sprinting` only (`server.rs:12581`, `entities.rs:3113`) — crits while climbing/swimming/riding/blind/slow-falling. Mace smash (`items::mace_fall_bonus`) never applied in player attack and doesn't negate fall damage; sweeping correctly absent for Bedrock. | `server.rs:12542-12620`; `items.rs:462` unused in attack | `server.rs player_attack_mob` swing timer + crit conditions |
| P1-15 | **Effects: half the roster is cosmetic-only.** Server-ticked: regeneration, poison, wither, hunger, saturation, levitation (`server.rs:11297-11407`). Attribute-driven: speed/slowness, strength/weakness, health boost (max only), jump boost (in physics), resistance, fire resistance, absorption (pool). **Not implemented server-side:** haste/mining fatigue (break speed), invisibility (metadata), blindness/nausea/night vision/darkness (client-only visuals, but blindness must block sprint/crit), water breathing/conduit power (see P0-2), slow falling (fall physics), dolphin's grace, fatal poison (Bedrock-specific), instant health/damage via `/effect`. Effect refresh overwrites unconditionally (`apply_effect_player`, `server.rs:12304-12336`) — weaker/shorter application replaces stronger; vanilla keeps higher amplifier / extends. Milk/honey clear effects server-side with **no MobEffect-remove packets** (`server.rs:9930-9936` in complete_eating) so client icons/particles persist. Health-boost expiry doesn't clamp health; absorption attribute sent to client is `4×effect_level`, not the actual remaining pool (`packets.rs:1349`), so golden-apple hearts display wrong after taking damage. | `server.rs:11297,12304`; `packets.rs:1349,2452-2476` (ids exist incl. fatal_poison=25, darkness=31; dolphin's grace id missing) | `server.rs tick_effects/apply_effect_player`, `packets.rs update_attributes_packet` |
| P1-16 | **Elytra: no durability, no wall damage, no metadata.** Glide is a simplified step (`items.rs:938-954`, `server.rs:11208-11232`): no 1-durability/second drain (broken elytra glides forever), no kinetic wall-collision damage, gliding flag never broadcast in metadata (other players see a falling player), firework boost always flight-duration 1 (`server.rs:9558-9568`), landing at speed doesn't convert to fall/kinetic damage consistently (fall_distance zeroed every glide tick). | `server.rs:11208,9548-9575` | `server.rs tick_glide/use_item_air`, metadata in `packets.rs` |
| P1-17 | **Ender pearl: damage correct (5, bypasses armor), rest missing.** No 20t use cooldown (`items::use_cooldown_ticks` exists, unused), no endermite spawn chance, teleport target not depenetrated (pearl into wall = suffocation, which also doesn't exist, P0-3), pearl damage applies even in creative-adjacent cases via `damage_player` gamemode gate (ok), thrower-death/dimension-change pearl keeps flying. Chorus fruit teleport is ±8 random with no safe-landing search (`server.rs:9945-9955`). | `entities.rs:6170-6182`; `server.rs:9536-9541` | `server.rs use_item_air`, `entities.rs projectile_hit` |
| P1-18 | **XP: curve/orbs right, sinks/sources incomplete.** Level curve and orb denominations are vanilla (`packets.rs:1291-1320`, `entities.rs:2058-2085`), pickup magnet ok. Missing: Mending repair on pickup (enchant exists in tables only), death XP drop (P0-8), level-up sound, orb pickup cooldown/merging, creative/spectator still absorb orbs (`entities.rs:6250-6315` checks only spawned/dead/dimension). Enchant/anvil level deduction preserves progress approximately (`server.rs:5556-5580`) — verify against vanilla "levels are spent, progress fraction kept". | `entities.rs:6250`; `server.rs:12204` pickup | `server.rs XpPickup` handler, `entities.rs tick_xp_orbs` |

## P2 — detail wrong / situational

| # | Gap | Evidence | Fix location |
|---|-----|----------|--------------|
| P2-1 | Fall-damage modifiers missing: Slow Falling, Jump Boost safe-distance, hay bale (−80%), bed/slime/honey landing, water/cobweb/scaffolding/powder-snow fall reset, landing while climbing/gliding/riding, mace-smash negation. Feather Falling works via EPF. | `player.rs:556-563` flat formula | fall application in `server.rs` (needs landing block + effects) |
| P2-2 | Regen details: hunger ≥18 → +1 HP/80t +6 exhaustion (`server.rs:11270-11284`) matches Bedrock's slow regen, but shared `regen_timer` also drives starvation and isn't reset when conditions change (full-health timer carries into instant starve tick); max health hardcoded 20 (health boost/attribute ignored in regen, instant-health, respawn). Saturation never fast-regens (correct for Bedrock — keep, but pin with a test so a Java-style "fix" doesn't regress it). | `server.rs:11264-11293,9920-9930` | `server.rs tick_vitals` |
| P2-3 | Eating: `release_item` completes eating up to 8 ticks early (`server.rs:9735-9743`); eating while sprinting/blocking not prevented server-side; food table itself is complete Bedrock values with effects/returns (`items.rs:82-149`) — suspicious stew flower effect not modelled (no item NBT). Cake bite saturation 0.4 vs vanilla 0.4 total over… verify (cake slice = 2 hunger, 0.4 saturation is correct per slice). | `server.rs:9370-9400,9724-9750` | `server.rs use_item_air/release_item` |
| P2-4 | Totem works (main/offhand, health=1, Regen II 45s/Absorption II 5s/Fire Res 40s, void excluded, actor event 65) but: no statistics/advancement hook, totem in offhand doesn't sync the offhand slot to client (`sync_slot` only for main hand, `server.rs:10224-10226`), absorption pool from totem can be overwritten by weaker golden-apple grant order. | `server.rs:10193-10245` | `server.rs damage_player` totem branch |
| P2-5 | Gamemode transitions: `set_gamemode` flips flying/fall and packets (`server.rs:10385-10418`) but doesn't clear fire/effects on creative/spectator, doesn't restore hunger/health on survival return, spectator has no server noclip (physics collides, movement correction fights the client), adventure build/mine restrictions are ability-packet-only (server enforcement to verify in break/place paths). Creative hunger bar stays at whatever it was (not refilled/hidden server-side). | `server.rs:10385`; `packets.rs:1395-1445` abilities | `server.rs set_gamemode`, `player.rs physics_step` spectator |
| P2-6 | Sneak/sprint presentation: sneak height 1.5 in physics (`player.rs:525-529`) but eye-height/metadata pose not updated for others; no swim/crawl pose (0.6 height) metadata; sprint particles/FOV are client-side (ok); sneak edge-stop is client-only (server accepts walking off while sneaking if client sends it). Swift Sneak not wired (P1-8). | `player.rs:412-417,525` | `packets.rs entity_metadata_bytes`, `player.rs` |
| P2-7 | Projectile-vs-player causes mislabelled for EPF/shield: trident (projectile protection should apply; shield does block), fireball/shulker/evoker/warden-sonic causes fall through to generic armor+Protection only; snowball/egg deal 0 damage but still knockback via event path even when `damage_player` returns 0 (`server.rs:11864-11867` applies knockback unconditionally). Arrow damage formula is approximated (`items.rs:480-487`, noted in-code). | `entities.rs:5984-6225`; `server.rs:11856-11870` | cause taxonomy shared by `entities.rs`/`server.rs` (same fix as P0-5) |
| P2-8 | Poison tick bypasses `damage_player` (direct health edit, `server.rs:11350-11364`): no absorption interaction, no plugin event, floor at 1 HP correct for poison but fatal-poison variant absent; regeneration effect likewise direct-edits and ignores absorption/max-health correctly only via `max_health_value`. Wither correctly routes through `damage_player`. | `server.rs:11335-11380` | `server.rs tick_effects` |
| P2-9 | Fire: burn cadence `fire_ticks % 20 == 0` after decrement (`server.rs:6658-6670`) makes first burn tick timing depend on initial duration parity; rain extinguish ignores biome (noted in-code); fire-resistance players still get ignite attempts each tick in lava (extinguish branch returns early unless lava — then ignite is blocked in `Player::ignite`, ok); soul fire same as fire; no fire damage from burning mobs/projectiles beyond Fire Aspect/Flame marker (flame arrow effect recorded but, per in-code comment, hit path may not read it). | `server.rs:6588-6675,9810-9825` | `server.rs tick_player_fire` |
| P2-10 | Spawn safety: world spawn lifted above highest solid (`server.rs:208-232`, good) but no spawn-radius scatter, no check for lava/water/leaf canopy at respawn, bed respawn at bed-top can be inside a block (P1-9/10). First-join spawn = respawn spawn for everyone (no per-player). | `server.rs:208,10344` | `server.rs handle_respawn`, `World::spawn_point` |
| P2-11 | Thorns enchantment: in tables (`gameplay.rs:266`) but no reflect damage/durability anywhere. Respiration/Depth Strider/Aqua Affinity/Frost Walker/Soul Speed/Swift Sneak similarly table-only (see P0-2/P1-8). | grep `thorns` = table only | `server.rs damage_player` (needs attacker reference — same plumbing as P1-7) |
| P2-12 | Difficulty: mob melee damage by difficulty exists (`entities.rs:299,4507`), explosion scaling exists; but peaceful doesn't despawn/refill (P1-2), regional difficulty absent (acceptable), hunger/starve per P1-2. `difficulty` in `tick_vitals` read once per call (ok). | `entities.rs:4502-4510` | — |

## P3 — polish

| # | Gap | Fix location |
|---|-----|--------------|
| P3-1 | No hurt/death sounds, fall landing particles/sound, eat/drink sounds, XP level-up/pickup sounds, shield block sound, totem sound (only actor event), sleep/wake sounds. | `server.rs damage_player/kill_player/complete_eating`, `packets.rs play_sound_packet` (exists) |
| P3-2 | Death screen cause text generic (P1-11); no death coordinates message; no "respawn point set" distinction bed vs anchor beyond text. | `server.rs kill_player` |
| P3-3 | Absorption hearts, air bubbles (P0-2), effect icons (P1-15) client desyncs. | `packets.rs update_attributes_packet` |
| P3-4 | `last_fall_damage`/`regen_timer` etc. are ad-hoc fields; a small `Vitals` struct with timers (hurt, air, fire, environment cadence) would prevent the next three P0s. | `player.rs` |

## Verified OK (don't regress)

- Armor points per material/piece incl. turtle helmet (`inventory.rs:207-234`),
  toughness diamond 2 / netherite 3 per piece (`gameplay.rs:221-231`),
  damage formula armor→EPF (cap 20, 4%/pt)→Resistance 20%/level
  (`gameplay.rs:236-259`), EPF weights: Protection 1, Fire/Blast/Projectile
  Protection 2, Feather Falling 3 (`gameplay.rs:419-433`).
- Weapon damage Bedrock values (sword 4-8, axe 3-7, trident 9, mace 6),
  Sharpness `0.5+0.5×lvl`, Smite/Bane 2.5/lvl, Strength +3 / Weakness −4,
  crit ×1.5, knockback 0.4 + 0.5/level incl. sprint (`gameplay.rs:194-220,501-528`).
  No Java attack cooldown — correct for Bedrock.
- Food table: full Bedrock hunger/saturation/effects/containers/eat-times
  (`items.rs:82-166`); saturation capped at hunger on eat; always-edible set.
- Hunger drain mechanics core: exhaustion threshold 4.0, saturation before
  hunger (`server.rs:11261-11269`); initial saturation 5 (`packets.rs:313`).
- XP curve, orb denominations, magnet pickup (`packets.rs:1291-1320`,
  `entities.rs:2058-2085,6250-6315`).
- Totem rescue core, ender-pearl 5 damage bypassing armor, bed explodes in
  Nether/End (power 5), respawn anchor charge/explode rules (except P1-10),
  gamerule gates for fall/fire/drowning/freeze damage, creative/spectator
  damage immunity, absorption pool eating damage before health (void exempt).
- Walk 4.317 / sprint ×1.3 / sneak ×0.3 speeds, jump 0.42 + Jump Boost,
  gravity 0.08/drag 0.02 (`player.rs:412-417`, `entities.rs:61-67`) —
  constants vanilla; the *medium* handling around them is the gap (P1-8).

## Suggested 0.7.0 order (survival slice)

1. Tick-based environment/vitals core: fall tracking (P0-1), air/drowning
   (P0-2), suffocation (P0-3), void (P0-4), contact damage table (P0-7) —
   one `tick_environment` + `Vitals` timers.
2. Damage pipeline: cause taxonomy (P0-5, P2-7), hurt frames (P0-6),
   armor applicability + durability (P1-5, P1-6), shield arc/offhand (P1-7),
   knockback resistance (P1-13), attack-rate floor (P1-14).
3. Death/respawn/sleep completeness (P0-8, P1-9, P1-10, P1-11).
4. Hunger/exhaustion/difficulty correctness (P1-1..P1-4, P2-2).
5. Movement media: water/lava/climb/web/soul/honey/slime + enchant hooks
   (P1-8), elytra durability/metadata (P1-16).
6. Effects completion + refresh/clear packets (P1-15), XP mending/death
   (P1-18), persistence (P0-9, if not owned by another slice).
