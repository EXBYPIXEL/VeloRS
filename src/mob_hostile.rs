//! Hostile / boss mob behaviours (BH lane 4) — Bedrock 1.21.50.
//!
//! Copied/adapted (LGPL-3.0-or-later, see NOTICE.md) from the Horizon
//! clone at `~/workspace/horizon-rust`, read as text only:
//! `crates/horizon-client/src/mobs/{hostile,undead,combat,witch,nether,
//! guardian,shulker,illager,ravager,phantom,cube,wither,warden,
//! warden_brain}.rs` and `goals.rs` (LeapAtTarget). Horizon is
//! Java-shaped; the goal logic, state machines and constants below are
//! harmonized to Bedrock protocol/data — this is an adaptation, not a
//! verbatim transplant, and Bedrock values win where they differ
//! (noted per item).
//!
//! Lane B Horizon wiring: behaviour state machines stay adapted
//! (their Horizon originals are in client/gameplay crates that are
//! vendored but not wired, see horizon_adapter.rs); the difficulty
//! ids below now map to/from the wired `horizon-world` difficulty
//! type used by its food/damage arithmetic.
//!
//! This module has no `crate::` types: every behaviour is a pure
//! state machine / decision function over plain inputs, returning
//! an action enum the coordinator realises in `entities.rs`
//! (movement, packets, projectiles, sounds). Its external
//! dependencies are the wired `horizon-world` difficulty type
//! above and `horizon_core::geometry::Vec3` (re-exported below;
//! no local `[f64; 3]` duplicate).
//! It is wired in `lib.rs` (`pub mod mob_hostile;`); nothing here
//! is phone-proven until EXBY tests it.
//!
//! ADOPTION STATUS (re-audited 2026-12-16 against entities.rs,
//! qualified `mob_hostile::` grep incl. line-broken paths):
//! the species decision cores ARE live via entities — skeleton,
//! spider (+climb, daylight acquire/give-up), witch
//! (+potion-away), guardian (+elder curse, spikes), shulker,
//! wither, warden (+investigate, anger after/decay, sonic
//! range/particles), dragon, creaking (+observer), breeze
//! (+leap), creeper, blaze, ghast, illagers (pillager, evoker),
//! cube (slime/magma), zombie family, piglin
//! hostility, small hostiles, and `hostile_target_gate` are all
//! called from entities today (19 of the 21 `*_tick_decision`
//! cores). Ravager and phantom are the exceptions: entities
//! ticks their per-mob `HostileMachine` instead, so
//! `ravager_tick_decision`/`phantom_tick_decision` have no
//! production caller and must not be wired beside the machine
//! (double-drive). So are the leaf cores it names
//! (explosion damage/impact, cave-spider poison, husk hunger,
//! cure/conversion timers, charged-creeper head, shulker
//! armor/teleport, wither arrow immunity, dragon scale/xp,
//! cube spawn size, villager zombify chance). Piglin
//! finish/throw cores were deleted with the piglin fallback;
//! copied Horizon gameplay is the single owner in every build.
//!
//! UNCONSUMED-FIELD TRIAGE (2026-12-16): dead duplicate/echo/
//! derivable fields were DELETED from the stateless decisions
//! (spider `poison_ticks`, wither `charging`/`charge_complete`/
//! `powered`, the whole dead `warden_full_decision` (its
//! `next_anger`/`anger_level`/`hostile` anger echoes plus its
//! darkness/sonic/emerge echoes — live warden anger/sonic stay
//! on the leaf mutators/gates below, see single-owner note),
//! creeper `swell_fraction`/`max_damage`, ExplosionSpec
//! `damage_radius`/`griefing_gated`/`block_drop_chance`, blaze
//! `charging`/`fall_vy` and ravager `blind`/`stunned_by_shield`
//! — both adopted into `HostileMachine` outputs instead —
//! phantom `damage`, cube `harmless`/`speed`, shulker
//! `movement`, zombie-family fields other than
//! `hit_effect`/`throw_trident`, piglin-hostility fields other
//! than `hostile_to_player`, small-hostile `wake_delay_ticks`;
//! their behaviours stay live via leaf cores/constants, the
//! mob def table, or the machine). Signature parameters that
//! only fed a deleted field are underscore-prefixed and kept
//! for entities call-site compatibility. The remaining
//! unconsumed fields are real missing behaviour, labelled
//! OWED at each struct with the exact entities contract:
//! guardian `beam_magic`/`keeps_target`, shulker `peek_open`,
//! wither `dangerous_skull`, dragon `flight`/`target`,
//! evoker `cast_ticks`/`vex_life_ticks`, ExplosionSpec
//! `lingering_effects`, ghast fire `power`.
//!
//! WARDEN ANGER SINGLE-OWNER: `e.brain.anger` in entities is
//! the only anger state. Its only mutators are
//! `warden_anger_after` (stimulus) and `warden_anger_decay`
//! (1/20t), called by entities. `warden_tick_decision` only
//! reads anger for the sonic gate and returns no anger field
//! at all. The dead `warden_full_decision` core (with its
//! `next_anger`/`anger_level`/`hostile` echoes) was DELETED
//! whole, not wired: its sites could not supply real inputs
//! (no darkness state exists; the vibration site is
//! targetless; the damage site has no attacker position) and
//! its non-anger outputs were unsafe or already live as
//! stricter leaves. Do not reintroduce an anger echo beside
//! the mutators — dual ownership would double-decay /
//! resurrect spent anger. Known warden limits, NOT fixed by
//! that deletion and not owed fields here: no darkness aura,
//! no emerge/dig-down/sniff/roar state machine (the darkness/
//! emerge/sound-delay constants below are dead-pending a
//! future aura/emerge patch), vibration is an entities
//! proximity proxy, anger is not persisted, and live sonic
//! damage is instant (no 34t sound delay).
//!
//! WAVE2 (2026-12-16): the remaining fuller machines (BowGoal,
//! CreeperFuse, BlazeVolley, GhastShoot, RavagerState,
//! PhantomSweep, WitherCharge, DragonBrain, CreakingBrain) and
//! leaf cores are adoption-ready through the WAVE2 ENTRY POINTS
//! section near the end of this file (`HostileMachine` one-call
//! dispatch + `hostile_damage_decision` / `hostile_attack_spec`
//! / `hostile_spawn_traits` / `hostile_death_decision` and
//! per-species `*_full_decision` / `*_extras`). entities.rs
//! calls `HostileMachine` ONLY for ravager/phantom (stored
//! per-mob, `None` for every other species); the leaf entry
//! points and `*_full_decision` cores have zero entities
//! callers, so they are NOT live — adopting
//! `HostileMachine` replaces the stateless branch for that
//! species, never runs beside it. Its outputs now carry the
//! fields the stateless branches dropped (blaze
//! charging/fall_vy, ravager blind/stunned, ghast face_open,
//! phantom anchor/scale/flee_cat) and its input carries
//! creeper ignited + lingering effects, so adoption loses
//! nothing the stateless cores surface. The exact owed
//! adoption contract (per entry point: branch replaced,
//! inputs entities must supply, blockers) is the OWED
//! ADOPTION CONTRACT in the WAVE2 section. Dead duplicates
//! deleted in
//! wave2: the piglin pickup/inventory machine and the
//! village-section helpers (default path already runs vendored
//! `horizon_gameplay::piglins::piglin_pickups`; `villager.rs`
//! owns `is_village`; zombie sieges are Java-only in Bedrock).
//! Skeleton cycle is vanilla 60t shot-to-shot on normal (40t
//! post-shot wait + 20t draw, matching BowGoal tick-for-tick
//! under entities' decrement-cooldown-before-decision order);
//! creeper fuse is 30t and damage stays vanilla
//! `explosion_damage` (43 normal point-blank). Nothing here is
//! phone-proven until EXBY tests the build that wires it.
//!
//! WAVE6 (2026-12-16, creeper/skeleton lane): production-caller
//! recount (qualified `mob_hostile::` names in entities.rs
//! production code, tests excluded): 63/141 top-level `pub fn`
//! (44.7%), 22/101 `pub const`, 14/76 pub types have a direct
//! production caller — the old "21%" understates direct callers
//! and must not be quoted as the fn share. Most of the other 78
//! fns are internal leaves of a live core or of a dead entry
//! point (`hostile_*_decision/spec/traits`, `*_full_decision`,
//! `*_extras`); only ravager/phantom machines are ticked live,
//! creeper/dragon machines are stored mirrors entities does not
//! tick. Wired in-file this wave (output effect on live cores,
//! no signature change, no weakening): skeleton hidden-draw hold
//! (below), creeper peaceful defuse (stateless + machine),
//! `skeleton_arrow_damage` shared by the live decision and
//! `hostile_attack_spec` (which now also fills skeleton
//! `projectile_damage`), `skeleton_weapon_decision` inside
//! `hostile_spawn_traits`. Still OWED to entities (cannot be
//! wired from this file): skeleton see-time strafe gate +
//! no-lead `skeleton_shot_spec` aim/uncertainty (entities
//! `mob_shoot` still leads the player and uses inline spread),
//! skeleton wolf-avoid / creeper cat-avoid movement (needs
//! nearest wolf/cat distance + flee realisation; constants and
//! spawn traits are ready), creeper lingering-effect cloud,
//! off-hand bow check (entities passes `None`).
//!
//! WAVE7 (2026-12-16, creeper/skeleton lane): the 3-block prime
//! gate now lives inside `CreeperFuse::tick` itself, not only in
//! the stateless wrapper — the stored creeper machine previously
//! primed from the 3..7 keep-swelling band on a seen target,
//! which SwellGoal.canUse forbids (that band only *keeps* a
//! started fuse). Cat-avoid is wired into the creeper machine
//! dispatch with vanilla goal priority (Swell 2 above Avoid 3:
//! a swelling/ignited creeper does NOT flee and its fuse is not
//! reset; an unprimed one flees at 1.2x inside 6 blocks and
//! cannot prime) via `creeper_cat_avoid_decision` /
//! `CreeperAction::FleeCat`; wolf-avoid likewise preempts the
//! bow machine (`HostileMachineInput::wolf_dist`,
//! `BowAction::FleeWolf`, bow lowered) and
//! `skeleton_weapon_decision` now carries the flee speed.
//! BowGoal counters saturate (hidden draw at i32::MAX, Horizon's
//! count_use_tick) and non-finite geometry / a corrupt radius or
//! interval fail closed instead of shooting a NaN arrow or
//! redrawing instantly. Still OWED to entities: supplying
//! `wolf_dist`/`cat_dist` + flee movement realisation (live
//! creeper cat-flee in entities still resets the fuse to 0
//! instantly and preempts swelling — replace with
//! `creeper_cat_avoid_decision`), skeleton see-time strafe gate
//! + no-lead aim in `mob_shoot`, off-hand bow check.
//!
//! WAVE8 (2026-12-16, watchdog lane): entities has since wired
//! the creeper machine live (`tick_creeper_machine`, single
//! fuse driver; cat_dist deliberately not fed there — the
//! AvoidEntityGoal block owns cat-flee via
//! `creeper_cat_avoid_decision`, no double-drive) and
//! skeleton wolf-avoid via `skeleton_weapon_decision`.
//! Wired in-file this wave: the Horizon BowAttack movement
//! gate's provable half inside the live
//! `skeleton_tick_decision` — an unseen tick means
//! see_time <= 0 < 20, so movement is Approach
//! (`nav_move_to_entity`), never a blind strafe/back-off
//! (entities realises Approach as move_toward). Seen ticks
//! keep the live band; the exact see_time>=20 strafe start
//! still needs entities to supply see_time or adopt the
//! BowGoal machine (not ticked live; stateless decision is
//! the single skeleton driver). Still OWED to entities:
//! no-lead aim/uncertainty in `mob_shoot` (still leads +
//! inline spread), off-hand bow check (passes `None`),
//! wither_skeleton wolf-avoid (Horizon AbstractSkeleton
//! goal covers it; entities' avoid list is
//! skeleton/stray/bogged only), creeper lingering cloud.
//!
//! WAVE5 (2026-12-16): re-audited the adoption contract against
//! entities.rs — `HostileMachine` is live ONLY for
//! ravager/phantom there (ravager: roar/immobile consumed,
//! `blind`/`stunned_by_shield` not read, shield roll still
//! `None`; phantom: swoop/anchor/scale/flee_cat consumed,
//! `stop()` on pass completion) and every OWED field above is
//! still unconsumed (grep: no
//! `beam_magic`/`keeps_target`/`peek_open`/`dangerous_skull`/
//! `cast_ticks`/`vex_life_ticks`/`lingering_effects` in
//! entities; ghast `power: _`; dragon reads only
//! `next_position`/`yaw`), so no other label was upgraded.
//! Machine dispatch traps fixed before adoption can hit them:
//! blaze/ghast with `target: None` but stale `sees: true` no
//! longer melee/charge/fire at themselves; bow/blaze/ghast/
//! phantom firing is peaceful-gated like creeper (and like the
//! stateless ghast core entities calls today); bow with no
//! target reports `BowAction::Idle` movement instead of a
//! meaningless Chase; a ravager already stunned/roaring cannot
//! be re-stunned by a repeated shield-block roll.
//!
//! WAVE9 (2026-12-16, watchdog lane): entities has since wired
//! the bow/creeper/blaze/ghast/wither-charge/dragon/creaking
//! machines live too (its header is the caller record; the
//! WAVE2/WAVE5 "ravager/phantom only" labels above are stale
//! history, not current state). Fixed in-file: `evoker_fangs`
//! tuple contract — it returned (x, z, yaw_deg, delay) while
//! the sole live caller destructured (x, y, z, delay), so fang
//! particles spawned at [x, z + 0.2, yaw]; it now returns
//! (x, y, z, delay), y = evoker feet, dead yaw deleted (see
//! the fn doc). Still OWED to entities: fang floor-snap
//! (Horizon `fang_floor`), honouring fang `delay` instead of
//! instant cast-tick damage, real fang entities (re-derive
//! yaw then), plus the OWED fields/inputs named above
//! (beam_magic split — note it is also nonzero in peaceful
//! where beam_damage totals 0, so a split must gate it —
//! keeps_target, peek_open, dangerous_skull, cast/vex-life
//! delays, ghast Fire.power, lingering cloud, no-lead aim,
//! off-hand bow, wither_skeleton wolf-avoid, ravager shield
//! roll input).
//!
//! WAVE10 (2026-12-16): entities has since realised the
//! beam_magic split, keeps_target drop, and shulker peek
//! storage (its header is the caller record), so those OWED
//! labels are stale history. Fixed in-file, the trap the
//! WAVE9 note named: `guardian_beam_magic` returned 1/3 in
//! peaceful (and `GuardianDecision::beam_magic` was nonzero
//! on every charging tick), so a split reading the field
//! outside the fire tick dealt damage the beam total had
//! gated out; the leaf now returns 0 at peaceful/negative
//! difficulty and the decision reports magic only on the
//! fire tick. Same contract, second half: a normal guardian
//! whose target closed inside 3 reported `keeps_target:
//! false` yet still accrued charge and fired a full beam
//! point-blank that tick — charge/beam now end with the
//! drop. Checked, no change: shulker `peek_open` (in-range
//! gates peek, LOS gates only the bullet; entities stores
//! and clears it) and wither skulls (`fire_skull`/payload
//! consumed; `dangerous_skull` still OWED — entities fires
//! the generic fireball either way, no blue variant yet).
//!
//! WAVE11 (2026-12-16, ravager shield pose/cue lane): the
//! shield sequence now surfaces an explicit pose/cue contract
//! in-file — `RavagerPose::{Stunned,Roaring}` (level, stun
//! phase vs roar phase; `blind` conflated them, so no caller
//! could pick the STUNNED 83 vs ROARING 84 metadata flag),
//! `pose_dirty` (edge on stun start / stun->roar / roar end,
//! for one metadata-dirty emission per transition), and
//! `fling_defender` (the failed-roll shield outcome, which
//! was indistinguishable from no block / invalid roll /
//! already stunned). The anti-re-stun guard now also covers
//! the stateless `ravager_tick_decision` and
//! `RavagerState::on_shield_block`, which could still
//! re-stun-lock / stun mid-roar. NOT live yet: entities
//! feeds the shield roll and consumes only
//! `roar_fired`/`immobile` today — realising pose flags
//! (key-92 flags2), the LevelEvent 2022 roar cue (replacing
//! ActorEvent 62), `blind` target handling, the fling, and
//! adding the new fields to its fallback
//! `RavagerMachineTick` literal are OWED to the entities /
//! animations lanes. No pose/cue claim until that caller
//! lands and EXBY's phone test passes.
//!
//! WAVE11 (2026-12-16, attack-spec peaceful lane): the
//! `hostile_attack_spec` peaceful gate zeroed melee/
//! projectile damage and cleared effects but left
//! `special_damage` live — peaceful creeper 43 (generic
//! `explosion_damage` has no peaceful arm), evoker fang 6,
//! ravager roar 6, warden sonic 10, ghast/breeze blast
//! power, vex dps; only guardian read 0, via its WAVE10
//! leaf. The gate now zeroes `special_damage` too, except
//! the wither/dragon peaceful exceptions
//! (`hostile_active_in_peaceful`; the live wither core
//! fires skulls with no difficulty input, so zeroing its
//! spec would contradict the live branch). The generic
//! explosion leaf is unchanged (TNT is not a hostile).
//!
//! WAVE12 (2026-12-16, zombie lane): the live drowned trident
//! gate in `zombie_family_tick_decision` carried an invented
//! inline 4..16-block band; Horizon `DrownedTridentAttack`
//! (`RangedAttack(1.0, 40, 40, 10.0)`, undead.rs) fires with
//! sight at any acquired-target distance — its 10-block
//! radius only stops movement (seen >= 5t) and scales the
//! ignored power. The band is gone (valid_dist fail-closed
//! guard kept), and the 40t interval / 10 radius are named
//! consts. Still OWED to entities: it assigns cooldown 60
//! (not 40) and mob_shoots at inline speed/damage instead of
//! `drowned_trident_spec` (speed 1.6, uncertainty 14-4*diff);
//! stop-moving inside the radius is also entities' movement
//! branch, not this decision.
//!
//! WAVE12 (2026-12-16, witch lane): `witch_full_decision` is now
//! a gated adoption surface, not an always-throw preview —
//! Horizon RangedAttack/witch_attack/aiStep gates in-file
//! (sees + 60t attack_time, drinking blocks the throw and a
//! drink starting this tick preempts it, due-but-unseen/
//! drinking re-arms 60, peaceful/non-finite fail closed,
//! movement Hold only inside radius 10 with see_time>=5 else
//! Approach, raider-heal throw drops the target) plus
//! `witch_drink_effect` (completion: 3600t effects, heal 4).
//! Still NOT live: entities calls the inline
//! `witch_tick_decision`; adopting the full core replaces
//! that branch (never beside it). Heal fork resolved in
//! the surface: thrown healing/regeneration ride
//! `throw_effect` (instant_health 1t / regeneration 900t,
//! via `witch_throw_effect`), self-heal is ONLY
//! `drink_completion_heal` +4 after the 32t drink -- the
//! inline instant +6 (p=0.01 below half) is superseded,
//! never stacked with it. Adoption still owes entities:
//! routing splash instant_health to mobs (its splash
//! handler special-cases only instant_damage today), the
//! 32t drink timer/held-potion metadata, and supplying
//! see_time/drinking/target-effect flags. No phone claim.
//! WAVE13 (2026-12-16, evoker adoption lane): the owed
//! evoker surface carried three traps vs Horizon illager.rs
//! UseSpell/summon_vexes, fixed in-file (entities reads only
//! spell/vex_count/fangs/next_shoot_cooldown/prepare_sound
//! today, so no live behaviour changes): (a) the timing
//! tuple is (warmup, casting, interval) — `cast_ticks`
//! reported the warmup (20/20) as the cast length, so an
//! adopter holding the effect for cast_ticks and posing
//! that long would fire at the right tick with a pose
//! 80/20t short; the decision now reports `warmup_ticks`
//! (effect delay) and `cast_ticks` (pose length 100/40)
//! separately, and `next_shoot_cooldown` is the interval
//! from cast START (assign on the spell tick, not after
//! the warmup, or the cycle stretches by the warmup).
//! (b) Wololo was chosen inside this TARGETED decision
//! when sheep_nearby && vexes >= 8, replacing fangs;
//! Horizon EvokerWololoSpellGoal.canUse requires NO
//! target (plus a blue sheep and griefing), so a targeted
//! tick can never wololo — the parameter is underscore-
//! kept and wololo stays owed as a separate targetless
//! decision. (c) `vex_life_ticks` was one scalar life for
//! all three vexes (same-tick expiry) with no spawn
//! offsets (entities stacks all three on the evoker);
//! `vex_spawns` now carries per-vex Horizon rolls
//! (x/z offset -2..=2 from the evoker's block, +1 y, own
//! 30..119s life). Still OWED to entities: holding the
//! effect for warmup_ticks with the cast pose/sound,
//! stamping vex_spawns offsets+life, fang delay/floor-
//! snap/real fang entities, targetless wololo. No phone
//! claim.
//! WAVE14 (2026-12-16, ghast adoption lane): `Fire.power`
//! was hard-coded 1, but Horizon `Ghast.explosionPower`
//! (nether.rs register/to_nbt/from_nbt) is per-mob state:
//! default 1, loaded from the `ExplosionPower` byte
//! (any numeric tag narrowed to i8, so 300 loads as 44),
//! saved back as that byte, and handed to the large
//! fireball whose blast uses it. A summoned/loaded ghast
//! with power 0/6 therefore could not be represented at
//! all, and an adopter reading `power` would silently
//! get the default. `GhastShoot` now carries the power
//! (manual `Default` = 1, never the derive's 0),
//! `set_explosion_power` byte-narrows like the load,
//! `explosion_power_byte` is the save value, the stateless
//! `ghast_tick_decision` (no production caller) takes the
//! power as an input instead of inventing 1, and
//! `HostileMachine::set_ghast_explosion_power` is the
//! spawn/NBT stamp (mirrors `set_charged`). Default-ghast
//! behaviour is unchanged (power 1). Still OWED to
//! entities/server: stamping a non-default power from
//! summon/NBT, carrying `Fire.power` to the projectile
//! impact (entities still binds `power: _` and the impact
//! fixes blast 1.0), and persisting the byte. No
//! non-default-power or phone claim until that lands.
//! WAVE15 (2026-12-16, evoker wololo lane): the targetless
//! wololo decision WAVE13 left owed now exists in-file
//! (`evoker_wololo_decision`, Horizon illager.rs
//! EvokerWololoSpellGoal.canUse): NO target, not already
//! casting, cooldown ready, mobGriefing on, and a live blue
//! sheep (colour 11) inside the 16/4/16 box whose
//! visibility-scaled range (floor 2, cap 16) still reaches
//! it; the pick among eligible sheep is uniform, and the
//! surface carries warmup 40 / cast 60 / interval 140 /
//! prepare sound / recolour-to-red (14) separately, like
//! WAVE13. No difficulty gate (Horizon canUse has none;
//! peaceful despawn is entities' spawn/despawn lane, not
//! this decision). Still NOT live: entities' evoker branch
//! runs only inside its targeted Ranged arm and feeds
//! `sheep_nearby: false`. OWED to entities: calling this
//! on targetless ticks, supplying candidates (same
//! dimension, colour, visibility range — its snapshot has
//! no invisibility field yet), holding the recolour for
//! warmup_ticks with cast pose/sound, rechecking the sheep
//! is still blue/alive at effect time, and a wololo
//! cooldown of its own (Horizon keeps one `next` per spell
//! goal; sharing `e.shoot_cooldown` would let wololo delay
//! fangs/vexes and vice versa). No phone claim.
//! WAVE16 (2026-12-16, evoker adoption lane): checked
//! entities' `MobSnapshot` — it already carries runtime_id /
//! short / dimension / dead / color / position, everything
//! the wololo candidates and the vex count need except
//! invisibility (still owed, see WAVE15). Three adoption
//! traps fixed in-file, live behaviour unchanged (entities
//! still calls only the targeted decision): (a) one shared
//! `shoot_cooldown` locked BOTH spells — a vex cast blocked
//! fangs for 340t and a fang cast blocked vexes for 100t,
//! where Horizon keeps one `next` per UseSpell goal
//! (priorities vexes 4, fangs 5, wololo 6) and only the
//! casting counter blocks the others, so fangs may follow a
//! vex cast once its 100t pose ends; the adoption
//! decision takes/returns `EvokerSpellCooldowns` + a
//! casting gate and touches only the cast spell's timer.
//! (b) entities counts vexes inside 32 blocks; Horizon
//! counts `range(16)` — `evoker_vexes_nearby` counts the
//! snapshot-shaped rows at <=16, same dimension, alive.
//! (c) wololo candidates had no builder, so an adopter had
//! to hand-filter dimension/dead/species (the decision
//! itself trusts same-dimension input);
//! `evoker_wololo_candidates` does that from the same rows.
//! The live sees / <16 / peaceful gates are kept in the
//! adoption decision on purpose (Horizon canUse has none;
//! dropping them is a behaviour change for the entities
//! lane to make explicitly, not a stealth adoption delta).
//! Still NOT live / OWED to entities: storing per-spell
//! cooldowns + a casting counter, calling the adoption
//! decision instead of (never beside) the targeted one,
//! feeding it the snapshot builders, holding effects for
//! warmup_ticks, fang delay/floor-snap/entities, wololo
//! call + recolour event, invisibility in the snapshot.
//! No phone claim.
//! WAVE17 (2026-12-16, evoker pending-spell lane): the
//! adoption decisions compute their payload (fang
//! placements, vex spawns) on the cast-START tick, but
//! Horizon computes it at warmup expiry
//! (`UseSpell::tick` -> `cast_fangs`/`summon_vexes` read
//! the then-current positions) and aborts a targeted spell
//! whose target died meanwhile (`can_continue`). Holding
//! the start-tick payload for `warmup_ticks` would fire a
//! stale fang line (ring-vs-line and direction frozen 20t
//! early) at a possibly dead target. `EvokerPendingSpell`
//! is the missing hold: tick it once per server tick, it
//! recomputes the effect at expiry from live positions,
//! aborts targeted spells on target death (pose/casting
//! gate still runs out, as Horizon's counter does), and
//! never aborts wololo on sheep death/dye (Horizon
//! `can_continue` checks only the stored sheep id, and
//! its Wololo handler recolours without a blue recheck —
//! the WAVE15 "recheck still blue/alive" owed note is
//! stricter than Horizon and is corrected here). Still
//! NOT live / OWED to entities: storing the pending spell
//! per evoker, feeding target-alive + live positions,
//! realising the effect + cast sound at expiry, pose
//! metadata while `casting()`, and everything WAVE16
//! owed. No phone claim.
//! WAVE18 (2026-12-16, evoker pending-guard lane): three
//! adoption traps in the WAVE17 hold, fixed in-file, live
//! behaviour unchanged (entities still calls only the
//! targeted decision; zero callers of the adoption /
//! wololo / pending surfaces outside this file): (a) a
//! wololo pending spell started with no sheep fired
//! `Wololo(-1)` at expiry — Horizon stores the sheep id
//! in `counter2`, `can_continue` fails when it is 0 and
//! the effect tick guards `id != 0`, so no-sheep wololo
//! now aborts on its first tick and never fires; (b)
//! non-finite live positions at fang expiry produced 16
//! NaN fang placements (`dist2` NaN takes the line
//! branch) — expiry now fails closed with the aborted
//! edge instead of handing entities NaN coordinates to
//! spawn/damage at; (c) adopters had to hand-map a
//! decision into `start(spell, sheep_id)`, so a `None`
//! spell or a mismatched sheep id could start a phantom
//! pose — `from_adoption` / `from_wololo` build the hold
//! only from a decision that actually cast. Still NOT
//! live / OWED to entities: everything WAVE16/17 owed
//! (per-spell cooldowns + casting/pending storage,
//! calling the adoption/wololo decisions, snapshot
//! builders, warmup hold + effect/cast-sound realisation,
//! fang delay/floor-snap/entities, invisibility in the
//! snapshot). No phone claim.
//! WAVE19 (2026-12-16, evoker wololo-adoption lane):
//! snapshot re-checked — entities has since adopted the
//! targeted decision (per-spell cooldowns + pending
//! stored, vex count at 16; its branch is the caller
//! record, still not phone-proven), but wololo is still
//! owed there (no targetless call, no recolour event,
//! the wololo cooldown slot rides untouched) and the
//! three cooldowns are hand-decremented in entities.
//! Two adoption traps fixed in-file, live behaviour
//! unchanged: (a) the wololo decision took/returned a
//! bare `i64`, so an adopter had to hand-map
//! `cooldowns.wololo` in and `next_cooldown` back out —
//! cross-wiring it into fangs/vexes or forgetting the
//! store-back would silently re-lock or free a spell;
//! `evoker_wololo_adoption_decision` takes the whole
//! `EvokerSpellCooldowns` + snapshot rows and returns
//! it with only the wololo slot touched. (b) the
//! countdown had no single owner —
//! `EvokerSpellCooldowns::tick` is now the one
//! decrement (floor 0, ready exactly `interval` ticks
//! after cast start, matching Horizon `age < next`);
//! entities' three hand lines are behaviour-identical
//! and replacing them is owed there, not done here.
//! Still NOT live / OWED to entities: calling the
//! wololo wrapper on targetless ticks, realising
//! `EvokerSpellEffect::Wololo` (recolour event; its
//! pending arm is ignored today), pose metadata while
//! casting, invisibility in the snapshot, and
//! everything WAVE16/17/18 owed for fangs/vexes. No
//! phone claim.
//! WAVE20 (2026-12-16, drowned trident-cooldown lane):
//! picked over ghast power-stamp (WAVE14 already stamps
//! it; only the default-only attack spec remains) and
//! skeleton aim/off-hand (`skeleton_shot_spec` /
//! `skeleton_uses_bow` already exist as leaves) because
//! the drowned cooldown is still hand-assigned wrong in
//! entities: the live branch reads only the
//! `throw_trident` bool, then sets `shoot_cooldown = 60`
//! and mob_shoots inline (speed 1.4, spread 0.02/0.01,
//! target-led), where Horizon `DrownedTridentAttack`
//! (WAVE12: `RangedAttack(1.0, 40, 40, 10.0)`) intervals
//! 40t and `drowned_trident_spec` carries speed 1.6 /
//! uncertainty 14-4*diff / no-lead aim. The bool gave an
//! adopter no cooldown to assign, so the 60 could only
//! be fixed by hand-editing entities against a const.
//! `drowned_trident_adoption_decision` is that surface:
//! it delegates the throw gate to the live
//! `zombie_family_tick_decision` (single owner; sight +
//! held trident + due cooldown + non-peaceful, NO
//! distance gate), returns `next_shoot_cooldown` = 40
//! on a throw and the input echoed untouched otherwise
//! (assign unconditionally, after entities' per-tick
//! decrement: next throw exactly 40 ticks later), and
//! bundles `spec` on the throw tick only, failing
//! closed on non-finite geometry/aim instead of
//! handing out a NaN trident. Live behaviour is
//! unchanged (zero callers outside this file). Still
//! NOT live / OWED to entities: calling this instead
//! of the bool branch, assigning `next_shoot_cooldown`
//! (deleting the hand 60), spawning the thrown trident
//! from `spec` start/aim/speed/uncertainty instead of
//! inline mob_shoot (trident DAMAGE is not in the spec
//! and not evidenced here — entities' 8.0 stays its
//! call, not settled by adoption), and stop-moving
//! inside `radius` 10 once seen >= 5t (no see_time
//! input here; entities stops only on the throw tick
//! today). Due-but-unseen does not re-arm: the timer
//! echoes <= 0 and the first seen tick throws, exactly
//! as live — no Horizon re-arm is claimed. No phone
//! claim.
//! WAVE21 (2026-12-16, ghast attack-spec lane): picked
//! over skeleton aim/off-hand — `skeleton_shot_spec` /
//! `skeleton_uses_bow` leaves exist, but entities' Mob
//! has no generic off-hand to supply (both call sites
//! pass `None`), the BowGoal machine already ticks live
//! and its Shoot effect/speed are consumed, and
//! replacing `mob_shoot` lead/spread/arc + the Bedrock
//! 2/3/4 damage table with the no-lead aim/uncertainty
//! is an explicit entities behaviour decision, not a
//! missing pure surface. The ghast trap WAVE20 left is
//! pure: `hostile_attack_spec("ghast", ..)` has no
//! power input, so its `special_damage` is always the
//! default 1 — a loaded/summoned power 0/6 ghast (WAVE14
//! per-mob state) reads as a default ghast to any spec
//! adopter, exactly the silent reset WAVE14 removed
//! from `Fire.power`. `ghast_attack_spec_adoption_
//! decision` is that surface: it byte-narrows the
//! loaded `ExplosionPower` through `GhastShoot` (single
//! narrowing owner, 300 -> 44), delegates charge 20 /
//! interval 40 / cycle 60 / radius 64 to
//! `hostile_attack_spec` (no second copy of those
//! constants), and overwrites only `special_damage`
//! with this ghast's power — peaceful/negative
//! difficulty still reads 0 (WAVE11 gate), and a
//! negative loaded power is preserved, not clamped
//! (no clamp is evidenced in-file). Live behaviour is
//! unchanged (zero callers of either spec fn outside
//! this file). Still NOT live / OWED to entities/
//! server: stamping a non-default power from summon/
//! NBT (`set_ghast_explosion_power` has no caller
//! outside this file; no `ExplosionPower` read exists
//! in src/), reading this decision instead of the
//! default-only spec for a ghast, carrying
//! `Fire.power` past `power: _` — `SpawnProjectile`
//! and the projectile have no power field today, and
//! `projectile_hit` fixes the fireball/skull blast at
//! `Explode { power: 1.0 }` — persisting
//! `explosion_power_byte`, and mapping a non-positive
//! power before the `Explode` channel (a negative
//! `Explode.power` is entities' wind-burst sentinel,
//! so forwarding -1 raw would knock back instead of
//! blasting; that mapping is not invented here). No
//! non-default-power or phone claim.
//! WAVE22 (2026-12-16, spider full-decision lane):
//! `spider_full_decision` is the next adoption-ready
//! cluster with zero callers outside this file —
//! entities still runs the live split (day/sky
//! `spider_can_acquire_now` acquire proxy,
//! `spider_gives_up(1.0)` daylight give-up, and
//! `spider_tick_decision`'s preserved inline leap
//! 0.5 / 2..5 / p=0.05), and it has no eye-brightness
//! input to feed the fuller Horizon model (acquire
//! < 0.5, give-up p=1/100 in bright light, leap
//! 0.4 / 2..4 / 1-in-5). Three adoption traps fixed
//! in-file, live behaviour unchanged: (a) the full
//! decision had no species or difficulty gate, so a
//! peaceful/negative-difficulty tick — or any
//! non-spider short an adopter misrouted — still
//! reported `can_acquire` in darkness and could
//! leap, where entities' acquire is difficulty > 0
//! and spider/cave-spider only; both now return the
//! inert decision (no acquire, no give-up, no leap,
//! poison 0). (b) Brightness is documented 0..1 at
//! the eye, but a corrupt negative read as darkness
//! (`can_acquire`), +inf/>1 read as bright
//! (give-up roll), and NaN suppressed acquire yet
//! still allowed the leap; out-of-range/non-finite
//! brightness is now inert in the full decision and
//! in the `spider_can_acquire` / `spider_gives_up`
//! leaves (the live give-up caller passes 1.0, so
//! it is unchanged). (c) `spider_leap` folded the
//! current velocity in unchecked, so a NaN/inf
//! velocity produced a NaN/inf leap velocity for
//! entities to assign; the leaf now fails closed
//! on a non-finite result. Preserved on purpose:
//! a bright-light spider with an existing target
//! still leaps until the give-up roll fires
//! (acquire and give-up are separate gates), and
//! the Horizon leap values are NOT harmonised to
//! the live inline ones — adopting the full core
//! is that deliberate upgrade, never beside the
//! live split. Still NOT live / OWED to entities:
//! supplying eye brightness in 0..1, calling this
//! instead of (never beside) the acquire/give-up/
//! leap split, assigning `leap_velocity`, applying
//! `poison_ticks` on the melee hit (the field only
//! reports the ticks), and peaceful despawn/target
//! clearing, which stays entities' lane — the
//! inert peaceful decision does not clear a target
//! by itself. Climb stays `spider_climb_decision`,
//! outside this decision. No phone claim.
//! WAVE23 (2026-12-16, creaking/breeze extras lane):
//! `creaking_extras` / `breeze_extras` are the next
//! adoption-ready cluster with zero callers outside this
//! file — entities still runs the live split (creaking
//! observer loop + heart despawn leaf, breeze tick/leap
//! decisions + inline projectile deflection). Three
//! adoption traps fixed in-file, live behaviour
//! unchanged: (a) `creaking_extras.frozen` had no
//! observer-distance gate, so look/LOS alone froze it
//! for a player at any distance (or `player_dist:
//! None`); it now requires a valid distance inside the
//! 32-block leash scale, like the live
//! `creaking_observer_freezes` (alert stays the tighter
//! 12-block gate, and the >= vs > 0.5 dot boundary
//! difference between `creaking_in_view` and the live
//! observer test is preserved, not harmonised).
//! (b) `look_dot` is a dot product in [-1, 1], but a
//! corrupt >1/+inf reading passed both view tests; both
//! now fail closed outside the range. A negative
//! `dist_to_heart` likewise reported comparator signal
//! 15 (touching the heart); it now reads 0 like NaN.
//! (c) `breeze_deflects` matched only
//! `minecraft:`-prefixed projectile names, so a bare
//! "wind_charge"/"splash_potion" (the form entities
//! uses for damage causes/shorts) read as deflectable
//! and an empty name deflected too; it now strips the
//! prefix like `breeze_burst_interacts` and fails
//! closed on empty. Still NOT live / OWED to entities:
//! calling either extras surface instead of (never
//! beside) the live split, supplying player_dist /
//! look_dot / LOS / pumpkin / heart state for creaking
//! and block/projectile/griefing for breeze, gating
//! resin placement on `resin_due` (clumps/cooldown are
//! constants reported every tick), and realising
//! alert/freeze/resin/despawn/deflection. No phone
//! claim.
//! WAVE24 (2026-12-17, dragon extras lane): `dragon_extras`
//! is live in entities (crystal heal + breath ticks +
//! contact damage), and two of its fields contradicted
//! that caller. (a) `crystal_heal_amount` was the bare
//! per-crystal constant 1.0 on every tick — off-cadence,
//! at age 0, and with zero crystals connected — so any
//! reader applying the amount without re-checking
//! `crystal_heal_due` healed 20x too fast and with no
//! crystal at all; and on the due tick it still read 1.0
//! however many crystals were connected, where the
//! constant's own contract is +1 per connected crystal
//! beam. The amount is now 0 off the due tick and
//! `crystals_connected` x 1.0 on it (the live one-crystal
//! heal is unchanged: +1/10t). (b) `breath_due` fired in
//! peaceful/negative difficulty, where the live caller
//! gates the breath cloud on difficulty > 0 and
//! `contact_damage` already reads 0 — the dragon's
//! peaceful exception is existing, not damaging; the
//! cadence now carries the same gate. Preserved on
//! purpose: crystal healing is NOT difficulty-gated
//! (a peaceful dragon still heals from its crystals),
//! and `breath_damage`/`breath_ticks` stay the cloud
//! constants on every tick because entities reads
//! `breath_ticks` on sitting entry, not on the
//! `breath_due` cadence. Still OWED to entities: its
//! header's "+1/10t" heal note now means per connected
//! crystal, and `xp_on_death` is still reported every
//! tick (entities passes first_kill=true and does not
//! read it; the death-XP owner is elsewhere). No phone
//! claim.
//! WAVE25 (2026-12-18, shulker killing-blow lane): the
//! live hurt path rolls `shulker_teleport_chance` on the
//! post-damage health with no alive check (unlike its
//! guardian-spikes / armadillo / ravager / silverfish
//! neighbours, all `health > 0.0` gated), and the leaf
//! only required health below half — so a killing blow
//! still gave the corpse a 30% teleport, moving it (and
//! its drops/XP) before death handling. The leaf now
//! requires a living shulker (health > 0); a survived
//! below-half hit still reads 0.3 exactly as before.
//! `hostile_damage_decision` shares the leaf, so the
//! adoption surface is fixed with it. No phone claim.
//! WAVE26 (2026-12-18, creeper peaceful-drain lane): the
//! `HostileMachine` creeper peaceful path drained a stored
//! swell with `(swell - 1).max(0)` and no upper clamp, the
//! one swell path that skipped the 0..=30 sanitise
//! `CreeperFuse::tick` and the stateless
//! `creeper_tick_decision` both apply — a corrupt stored
//! swell of 999 read back as swell 998 for metadata and
//! needed ~1000 peaceful ticks to defuse, where the
//! stateless core reads the same fuse as 29. The machine
//! now clamps to `CREEPER_FUSE_TICKS` before draining;
//! in-range stored swells drain exactly as before
//! (5 -> 4, 0 -> 0). No phone claim.
//! WAVE27 (2026-12-18, dragon overflow lane): `DragonBrain`
//! computed missing crystals as `10 - crystals_left` and
//! bumped the public `strafes` counter with `+= 1`, the two
//! non-saturating arithmetic spots left in the brain — a
//! corrupt `crystals_left` of `i32::MIN` (or a stored
//! `strafes` of `i32::MAX` on a completed strafe) overflowed
//! (debug panic / release wrap to a negative count) where
//! every neighbouring clock already saturates. Both now
//! saturate before the existing clamp; in-range crystal
//! counts and strafe counts read exactly as before.
//! No phone claim.
//! WAVE28 (2026-12-18, roll zero-state lane): `Roll`'s
//! tuple field is public, so `Roll(0)` (or a stored state
//! zeroed by a caller) bypassed `Roll::new`'s `seed | 1`
//! guard — and xorshift's zero state is a fixed point, so
//! every roll read 0.0 forever: every `chance(p > 0)`
//! fired, every `next_int` read 0. `next_u64` now reseeds
//! a zero state to 1, the same state `Roll::new(0)`
//! produces; every nonzero state is bit-identical to
//! before. No phone claim.
//! WAVE29 (2026-12-18, witch corpse lane): neither witch
//! surface had the alive gate its wither/shulker neighbours
//! carry -- the live `witch_tick_decision` threw and drank
//! fire resistance with no health check at all and its
//! +6 `drink_heal` only required health below half, and
//! the `witch_drink` leaf (shared by `witch_full_decision`)
//! let a corpse qualify for the +4 completion heal while
//! its water/fire/speed branches never looked at health.
//! A witch on its death tick (health <= 0, or corrupt
//! NaN/inf) could throw a potion and heal itself back
//! before death handling. Both surfaces now require a
//! finite health > 0 for throw/drinks; movement is
//! unchanged and a living witch is bit-identical. No
//! phone claim.
/// World position / velocity, blocks (feet position unless noted).
/// Horizon's own type (horizon-core geometry), single owner; the
/// local `[f64; 3]` alias that duplicated it is deleted. Component
/// indexing (`pos[0]`) rides geometry's `Index`/`IndexMut` impls.
pub use horizon_core::geometry::Vec3;

/// Vanilla difficulty ids: 0 peaceful, 1 easy, 2 normal, 3 hard.
pub type Difficulty = i32;
pub const PEACEFUL: Difficulty = 0;
pub const EASY: Difficulty = 1;
pub const NORMAL: Difficulty = 2;
pub const HARD: Difficulty = 3;

/// Horizon difficulty for a Bedrock difficulty id (direct-copy
/// `horizon_world::food::Difficulty`, shared by Horizon's hunger /
/// starvation arithmetic). Out-of-range ids are `None`, not clamped.
pub fn horizon_difficulty(difficulty: Difficulty) -> Option<horizon_world::food::Difficulty> {
    use horizon_world::food::Difficulty as H;
    Some(match difficulty {
        PEACEFUL => H::Peaceful,
        EASY => H::Easy,
        NORMAL => H::Normal,
        HARD => H::Hard,
        _ => return None,
    })
}

/// Bedrock difficulty id for a Horizon difficulty (inverse).
pub fn bedrock_difficulty(difficulty: horizon_world::food::Difficulty) -> Difficulty {
    use horizon_world::food::Difficulty as H;
    match difficulty {
        H::Peaceful => PEACEFUL,
        H::Easy => EASY,
        H::Normal => NORMAL,
        H::Hard => HARD,
    }
}

pub fn dist2(a: Vec3, b: Vec3) -> f64 {
    let (x, y, z) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    x * x + y * y + z * z
}
pub fn dist(a: Vec3, b: Vec3) -> f64 {
    dist2(a, b).sqrt()
}
fn horiz_dist(a: Vec3, b: Vec3) -> f64 {
    let (x, z) = (a[0] - b[0], a[2] - b[2]);
    (x * x + z * z).sqrt()
}

/// A caller-computed distance is only usable when finite and
/// non-negative; NaN/negative must fail closed, not slip past
/// `>= range` gates (every NaN comparison is false).
fn valid_dist(d: f64) -> bool {
    d.is_finite() && d >= 0.0
}
/// A caller-supplied uniform roll only counts inside [0, 1):
/// a negative sentinel must not read as "always succeeds".
fn roll_below(roll: f64, p: f64) -> bool {
    (0.0..1.0).contains(&roll) && roll < p
}

/// Deterministic xorshift64* so behaviours that need a roll are
/// reproducible in tests; the coordinator may instead pass its own
/// rolls into the `*_with_roll` entry points.
#[derive(Clone, Debug)]
pub struct Roll(pub u64);
impl Roll {
    pub fn new(seed: u64) -> Self {
        Roll(seed | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        // Zero is xorshift's fixed point: the public tuple
        // field lets `Roll(0)` bypass `new`'s `seed | 1`, and
        // a zeroed stored state would roll 0.0 forever (every
        // chance fires). Reseed to the `Roll::new(0)` state.
        let mut x = if self.0 == 0 { 1 } else { self.0 };
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in [0, 1).
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Uniform integer in [0, n).
    pub fn next_int(&mut self, n: i32) -> i32 {
        if n <= 0 {
            0
        } else {
            (self.next_f64() * n as f64) as i32
        }
    }
    pub fn chance(&mut self, p: f64) -> bool {
        self.next_f64() < p
    }
}

// =====================================================================
// Skeleton family — RangedBowAttackGoal + performRangedAttack
// (Horizon undead.rs: BowAttack, SkeletonWeapon, bow_power,
// perform_ranged_attack). Fixes EXBY's "skeletons shoot dumbly":
// vanilla does NOT lead the target and does NOT shoot on sight — it
// needs 20 ticks of continuous sight before it stops and strafes,
// draws the bow a full 20 ticks, then waits the attack interval.
// =====================================================================

/// Bow goal attack radius (blocks); beyond it the skeleton paths in.
pub const SKELETON_BOW_RADIUS: f64 = 15.0;
/// Full bow draw before release (ticks).
pub const BOW_DRAW_TICKS: i32 = 20;
/// Sight ticks required before the skeleton stops/strafe-shoots.
pub const BOW_SEE_TICKS_TO_STRAFE: i32 = 20;
/// Hidden ticks after which a drawn bow is lowered again.
pub const BOW_HIDDEN_CANCEL_TICKS: i32 = 60;
/// Arrow launch speed (blocks/tick) at full power.
pub const SKELETON_ARROW_SPEED: f64 = 1.6;

/// Attack interval between shots (the wait AFTER a shot, before the
/// next draw starts): skeleton/stray/wither-skeleton 40, hard 20;
/// bogged 70, hard 50. Bedrock matches. (Horizon's parched is
/// post-1.21.50 and deliberately absent — it must not acquire the
/// slow interval, or any behaviour, in this build.)
pub fn skeleton_attack_interval(short: &str, difficulty: Difficulty) -> i32 {
    let slow = short == "bogged";
    match (slow, difficulty >= HARD) {
        (true, true) => 50,
        (true, false) => 70,
        (false, true) => 20,
        (false, false) => 40,
    }
}

/// `BowItem.getPowerForTime`: power for a draw of `ticks`.
pub fn bow_power(ticks: i32) -> f64 {
    let t = ticks.max(0) as f64 / 20.0;
    ((t * t + t * 2.0) / 3.0).clamp(0.0, 1.0)
}

/// `RangedAttackMob.rangedAttackUncertainty`: 14 - 4*difficulty
/// (peaceful 14, easy 10, normal 6, hard 2). Lower = straighter.
pub fn ranged_uncertainty(difficulty: Difficulty) -> f64 {
    14.0 - 4.0 * difficulty.clamp(0, 3) as f64
}

/// Tipped-arrow effect a skeleton-family shot carries, if any:
/// stray slowness 600t, bogged poison 100t (Bedrock durations match).
pub fn skeleton_arrow_effect(short: &str) -> Option<(&'static str, i32)> {
    match short {
        "stray" => Some(("minecraft:slowness", 600)),
        "bogged" => Some(("minecraft:poison", 100)),
        _ => None,
    }
}

/// Live Bedrock arrow damage table (easy 2 / normal 3 / hard 4,
/// peaceful 0). Single owner: `skeleton_tick_decision` (live)
/// and `hostile_attack_spec` both read this, so the spec can
/// never drift from the damage the live branch deals. (The
/// Java-shaped `skeleton_arrow` base_damage formula is lower;
/// adopting it would weaken skeletons, so it stays machine-only.)
pub fn skeleton_arrow_damage(difficulty: Difficulty) -> f64 {
    match difficulty {
        EASY => 2.0,
        NORMAL => 3.0,
        d if d >= HARD => 4.0,
        _ => 0.0,
    }
}

/// One skeleton arrow, fully specified for the projectile spawner.
#[derive(Clone, Debug, PartialEq)]
pub struct ArrowShot {
    /// Spawn point: shooter eye - 0.1 (vanilla AbstractArrow ctor).
    pub start: Vec3,
    /// Un-normalised aim vector (shoot() normalises, then scales by
    /// `speed`, then applies `uncertainty` spread).
    pub aim: Vec3,
    pub speed: f64,
    pub uncertainty: f64,
    /// Base damage: power*2 + triangle(difficulty*0.11, 0.57425).
    pub base_damage: f64,
    pub effect: Option<(&'static str, i32)>,
    /// Wither-skeleton arrows burn 100 s (2000 fire ticks).
    pub fire_ticks: i32,
}

/// `AbstractSkeleton.performRangedAttack`: aim at the target's lower
/// third (`feet + height/3`), raised by 0.2 * horizontal distance to
/// compensate arrow drop. NO target leading — a strafing player
/// dodges, which is vanilla. `triangle_roll` is in [-1, 1]
/// (vanilla `triangle(mean, deviation)` = mean + deviation*(r1-r2)).
pub fn skeleton_arrow(
    short: &str,
    shooter_feet: Vec3,
    shooter_eye_y: f64,
    target_feet: Vec3,
    target_height: f64,
    power: f64,
    difficulty: Difficulty,
    triangle_roll: f64,
) -> ArrowShot {
    let start = Vec3::new(shooter_feet[0], shooter_eye_y - 0.1, shooter_feet[2]);
    let xd = target_feet[0] - shooter_feet[0];
    let yd = target_feet[1] + target_height / 3.0 - start[1];
    let zd = target_feet[2] - shooter_feet[2];
    let flat = (xd * xd + zd * zd).sqrt();
    ArrowShot {
        start,
        aim: Vec3::new(xd, yd + flat * 0.2, zd),
        speed: SKELETON_ARROW_SPEED,
        uncertainty: ranged_uncertainty(difficulty),
        base_damage: (if power.is_finite() {
            power.clamp(0.0, 1.0)
        } else {
            0.0
        }) * 2.0
            + difficulty.clamp(0, 3) as f64 * 0.11
            + 0.57425
                * (if triangle_roll.is_finite() {
                    triangle_roll.clamp(-1.0, 1.0)
                } else {
                    0.0
                }),
        effect: skeleton_arrow_effect(short),
        fire_ticks: if short == "wither_skeleton" { 2000 } else { 0 },
    }
}

/// What the bow goal wants this tick. Movement/look are advisory:
/// the coordinator feeds them to navigation + head-look (30°/tick).
#[derive(Clone, Debug, PartialEq)]
pub enum BowAction {
    /// No live target (or peaceful): do not path anywhere.
    /// Only `HostileMachine` emits this; `BowGoal::tick` itself
    /// always has a target and never returns it.
    Idle,
    /// Out of radius or not seen long enough: path toward target.
    Chase { speed_mult: f64 },
    /// In band and seen >= 20t: stop pathing, strafe. `forward` is
    /// +0.5 (close in) / -0.5 (back off), `side` is ±0.5.
    Strafe { forward: f64, side: f64 },
    /// Begin the 20-tick draw (using-item pose on).
    StartDraw,
    /// Draw continues; `pull` ticks so far (pose/metadata).
    Drawing { pull: i32 },
    /// Target hidden > 60t mid-draw: lower the bow, no shot.
    CancelDraw,
    /// Release: spawn this arrow, play shoot sound.
    Shoot(ArrowShot),
    /// Waiting out the attack interval (still strafing/chasing per
    /// the movement half of the same tick — see `BowTick`).
    Cooldown,
    /// Wolf inside 6 blocks: AvoidEntityGoal (priority 3)
    /// preempts the bow goal, bow lowered; flee the wolf at
    /// this speed multiplier (1.2 while inside 7 blocks, which
    /// the <6 flee gate always is). Only `HostileMachine`
    /// emits this (it owns the wolf distance input).
    FleeWolf { speed_mult: f64 },
}

/// One tick of bow-goal output: movement + firing are independent
/// in vanilla (it strafes while drawing), so both are reported.
#[derive(Clone, Debug, PartialEq)]
pub struct BowTick {
    pub movement: BowAction, // Idle/FleeWolf (machine), Chase or Strafe
    pub firing: BowAction,   // StartDraw/Drawing/CancelDraw/Shoot/Cooldown
    /// Head should track the target's eye at 30°/tick either way.
    pub look_at_target_eye: bool,
}

/// `RangedBowAttackGoal` state (Horizon BowAttack), verbatim logic.
#[derive(Clone, Debug)]
pub struct BowGoal {
    pub interval_min: i32,
    pub radius: f64,
    attack_time: i32,
    see_time: i32,
    strafe_clockwise: bool,
    strafe_back: bool,
    strafe_time: i32,
    /// Ticks the bow has been drawn (0 = not drawing).
    pub using_item: i32,
}

impl BowGoal {
    pub fn new(short: &str, difficulty: Difficulty) -> Self {
        BowGoal {
            interval_min: skeleton_attack_interval(short, difficulty),
            radius: SKELETON_BOW_RADIUS,
            attack_time: -1,
            see_time: 0,
            strafe_clockwise: false,
            strafe_back: false,
            strafe_time: -1,
            using_item: 0,
        }
    }
    /// Goal stop: sight/attack clocks reset, bow lowered.
    pub fn stop(&mut self) {
        self.see_time = 0;
        self.attack_time = -1;
        self.using_item = 0;
        self.strafe_time = -1;
    }
    pub fn see_time(&self) -> i32 {
        self.see_time
    }

    /// Tick with a live target. `sees` = eye-to-target line of sight.
    /// Rolls are consumed only on strafe-flip ticks (every 20 strafe
    /// ticks, 30% each) exactly like vanilla.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        short: &str,
        shooter_feet: Vec3,
        shooter_eye_y: f64,
        target_feet: Vec3,
        target_height: f64,
        sees: bool,
        difficulty: Difficulty,
        roll: &mut Roll,
    ) -> BowTick {
        // Fail closed on corrupt geometry: a stale `sees: true`
        // with NaN positions must not release a NaN arrow, and a
        // corrupt radius falls back to the vanilla 15 instead of
        // NaN-comparing the strafe gate shut/open.
        let sees = sees
            && shooter_feet.is_finite() && target_feet.is_finite()
            && shooter_eye_y.is_finite()
            && target_height.is_finite();
        let d2 = dist2(shooter_feet, target_feet);
        let radius = if self.radius.is_finite() && self.radius > 0.0 {
            self.radius
        } else {
            SKELETON_BOW_RADIUS
        };
        let radius2 = radius * radius;
        if sees != (self.see_time > 0) {
            self.see_time = 0;
        }
        if sees {
            self.see_time = self.see_time.saturating_add(1);
        } else {
            self.see_time = self.see_time.saturating_sub(1);
        }
        let movement = if d2 <= radius2 && self.see_time() >= BOW_SEE_TICKS_TO_STRAFE {
            self.strafe_time = self.strafe_time.saturating_add(1);
            if self.strafe_time >= 20 {
                if roll.next_f64() < 0.3 {
                    self.strafe_clockwise = !self.strafe_clockwise;
                }
                if roll.next_f64() < 0.3 {
                    self.strafe_back = !self.strafe_back;
                }
                self.strafe_time = 0;
            }
            // Keep the 7.5..~13 band: back off inside radius/2,
            // close in beyond radius*sqrt(0.75).
            if d2 > radius2 * 0.75 {
                self.strafe_back = false;
            } else if d2 < radius2 * 0.25 {
                self.strafe_back = true;
            }
            BowAction::Strafe {
                forward: if self.strafe_back { -0.5 } else { 0.5 },
                side: if self.strafe_clockwise { 0.5 } else { -0.5 },
            }
        } else {
            self.strafe_time = -1;
            BowAction::Chase { speed_mult: 1.0 }
        };
        let firing = if self.using_item > 0 {
            if !sees && self.see_time() < -BOW_HIDDEN_CANCEL_TICKS {
                self.using_item = 0;
                BowAction::CancelDraw
            } else if sees && self.using_item >= BOW_DRAW_TICKS {
                let pull = self.using_item;
                self.using_item = 0;
                // A corrupt non-positive interval must not
                // redraw instantly; fall back to vanilla.
                self.attack_time = if self.interval_min > 0 {
                    self.interval_min
                } else {
                    skeleton_attack_interval(short, difficulty)
                };
                let tri = roll.next_f64() - roll.next_f64();
                let shot = skeleton_arrow(
                    short,
                    shooter_feet,
                    shooter_eye_y,
                    target_feet,
                    target_height,
                    bow_power(pull),
                    difficulty,
                    tri,
                );
                // Finite-but-extreme geometry passes the
                // input gate above yet overflows the aim
                // (opposite ±1e308 ends, or flat = sqrt(xd²)
                // at xd ~1e200): never hand entities a
                // non-finite arrow spawn, like blaze/ghast.
                // Bow is already lowered and attack_time
                // re-armed, so CancelDraw keeps the cadence.
                if shot.start.is_finite() && shot.aim.is_finite() {
                    BowAction::Shoot(shot)
                } else {
                    BowAction::CancelDraw
                }
            } else {
                // Saturate like Horizon's count_use_tick: a
                // hidden draw held at i32::MAX must not wrap
                // negative (debug panic / instant re-draw).
                self.using_item = self.using_item.saturating_add(1);
                BowAction::Drawing {
                    pull: self.using_item,
                }
            }
        } else {
            self.attack_time = self.attack_time.saturating_sub(1);
            if self.attack_time <= 0 && self.see_time() >= -BOW_HIDDEN_CANCEL_TICKS {
                self.using_item = 1;
                BowAction::StartDraw
            } else {
                BowAction::Cooldown
            }
        };
        BowTick {
            movement,
            firing,
            look_at_target_eye: true,
        }
    }
}

/// Skeleton weapon reassessment: bow in either hand -> bow goal,
/// otherwise melee at 1.2x speed (Horizon SkeletonWeapon). A weapon
/// change mid-goal stops the running goal.
pub fn skeleton_uses_bow(main_hand: Option<&str>, off_hand: Option<&str>) -> bool {
    main_hand == Some("minecraft:bow") || off_hand == Some("minecraft:bow")
}
pub const SKELETON_MELEE_SPEED_MULT: f64 = 1.2;
/// Skeletons flee wolves within 6 blocks.
pub const SKELETON_WOLF_AVOID_RANGE: f64 = 6.0;
/// AvoidEntityGoal speeds (Horizon goals.rs): sprint 1.2 while
/// the avoided mob is inside 7 blocks, walk 1.0 beyond it (the
/// goal continues to its flee spot after leaving the 6-block
/// trigger). Shared by skeleton/wolf and creeper/cat.
pub const AVOID_SPRINT_SPEED_MULT: f64 = 1.2;
pub const AVOID_WALK_SPEED_MULT: f64 = 1.0;
pub const AVOID_SPRINT_RANGE2: f64 = 49.0;
/// Avoid speed for a flee already running at `dist` from the
/// avoided mob.
pub fn avoid_speed_mult(dist: f64) -> f64 {
    if valid_dist(dist) && dist * dist < AVOID_SPRINT_RANGE2 {
        AVOID_SPRINT_SPEED_MULT
    } else {
        AVOID_WALK_SPEED_MULT
    }
}

// =====================================================================
// Creeper — SwellGoal + Creeper.tick + explodeCreeper
// (Horizon hostile.rs). Vanilla explosion: power 3 (charged 6),
// fuse 30t, prime inside 3 blocks, keep swelling while the target
// stays within 7 and visible, defuse 1/tick otherwise. Flint-ignited
// creepers never defuse. The block/damage blast itself is the
// vanilla ray model already in entities::explode — this module
// supplies the exact trigger state machine + damage spec so the
// coordinator does not re-derive (or overstate) it.
// =====================================================================

pub const CREEPER_FUSE_TICKS: i32 = 30;
pub const CREEPER_POWER: f64 = 3.0;
pub const CREEPER_CHARGED_POWER: f64 = 6.0;
/// Prime range: swell goal can start strictly inside 3 blocks.
pub const CREEPER_PRIME_RANGE2: f64 = 9.0;
/// Defuse range: beyond 7 blocks (or unseen) the fuse runs down.
pub const CREEPER_DEFUSE_RANGE2: f64 = 49.0;
/// Creepers flee cats/ocelots within 6 blocks (avoid speeds
/// above: 1.2 inside 7 blocks, so always 1.2 at the trigger).
pub const CREEPER_CAT_AVOID_RANGE: f64 = 6.0;

#[derive(Clone, Debug, PartialEq)]
pub enum CreeperAction {
    /// Fuse running down or idle; `swell` for metadata/flash.
    Swelling { swell: i32, direction: i32 },
    /// First tick of swelling from 0: hiss (entity.creeper.primed,
    /// volume 1, pitch 0.5) + prime_fuse game event.
    Primed { swell: i32 },
    /// Fuse complete: remove creeper, explode with this spec.
    Explode(ExplosionSpec),
    /// Cat/ocelot inside 6 blocks and the fuse has not primed:
    /// flee it at this speed multiplier; do not prime. Only
    /// `HostileMachine` emits this (it owns the cat distance);
    /// a swelling/ignited creeper never gets it (SwellGoal
    /// priority 2 holds MOVE above Avoid 3).
    FleeCat { speed_mult: f64 },
}

/// Cat-avoid verdict with vanilla goal priority: Swell (2)
/// preempts Avoid (3), so only an unprimed, unignited creeper
/// flees — and fleeing never resets a fuse, because there is
/// no fuse to reset yet. (Entities' live cat-flee zeroes the
/// fuse instantly and preempts swelling; adopting this verdict
/// replaces that.)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreeperCatAvoidDecision {
    pub flee_cat: bool,
    /// 1.2 while fleeing (inside 6 < sprint range 7); walk
    /// speed otherwise, for a flee path already running.
    pub speed_mult: f64,
    /// True when a started/ignited fuse holds MOVE and the
    /// cat is ignored this tick.
    pub swell_preempts: bool,
}

pub fn creeper_cat_avoid_decision(
    cat_dist: Option<f64>,
    fuse: i64,
    ignited: bool,
) -> CreeperCatAvoidDecision {
    let swell_preempts = ignited || fuse > 0;
    let flee_cat = !swell_preempts
        && cat_dist.is_some_and(|d| {
            valid_dist(d) && d < CREEPER_CAT_AVOID_RANGE
        });
    CreeperCatAvoidDecision {
        flee_cat,
        speed_mult: if flee_cat {
            avoid_speed_mult(cat_dist.unwrap_or(f64::INFINITY))
        } else {
            AVOID_WALK_SPEED_MULT
        },
        swell_preempts,
    }
}

/// Everything the blast realiser needs, vanilla-exact.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplosionSpec {
    /// CONSUMED by entities (Explode event power). Damage
    /// radius is 2*power and block drop chance 1/power; the
    /// entities explosion path derives both, so they are not
    /// carried as fields.
    pub power: f64,
    /// In water the blast breaks no blocks (damage still
    /// applies). CONSUMED by entities (with its own
    /// mobGriefing gate).
    pub in_water: bool,
    /// Lingering cloud from the creeper's active effects
    /// (name, amplifier, ticks). OWED: entities must pass the
    /// creeper's active effects in (stateless callers pass
    /// none today; `HostileMachineInput::creeper_effects` is
    /// the production path) and spawn the cloud on Explode —
    /// no cloud is spawned live yet.
    pub lingering_effects: Vec<(String, i32, i32)>,
}

pub fn creeper_explosion(
    charged: bool,
    in_water: bool,
    effects: Vec<(String, i32, i32)>,
) -> ExplosionSpec {
    let power = if charged {
        CREEPER_CHARGED_POWER
    } else {
        CREEPER_POWER
    };
    ExplosionSpec {
        power,
        in_water,
        lingering_effects: effects,
    }
}

/// Vanilla explosion damage at `distance` from the centre with
/// `exposure` = unblocked fraction of centre->victim rays.
/// impact = (1 - d/(2*power)) * exposure;
/// dmg = ((impact^2 + impact)/2) * 7 * (2*power) + 1, then Bedrock
/// difficulty scaling easy dmg/2+1, hard dmg*1.5. Point-blank
/// creeper maxima: easy 22.5 / normal 43 / hard 64.5 — NOT the
/// inflated values EXBY reported when exposure ignored walls.
pub fn explosion_damage(
    power: f64,
    distance: f64,
    exposure: f64,
    difficulty: Difficulty,
) -> f64 {
    let radius = power * 2.0;
    // A finite-but-huge power overflows radius (or the damage
    // product below) to inf; that must fail closed like an
    // infinite power, never deal infinite damage.
    if !power.is_finite() || !radius.is_finite() || radius <= 0.0
        || !valid_dist(distance)
        || distance >= radius || !exposure.is_finite() || exposure <= 0.0
    {
        return 0.0;
    }
    let impact = ((1.0 - distance / radius) * exposure).clamp(0.0, 1.0);
    let mut dmg = ((impact * impact + impact) / 2.0) * 7.0 * radius + 1.0;
    if difficulty == EASY {
        dmg = dmg / 2.0 + 1.0;
    } else if difficulty >= HARD {
        dmg *= 1.5;
    }
    if dmg.is_finite() {
        dmg
    } else {
        0.0
    }
}

/// Explosion knockback strength = impact (before resistance).
pub fn explosion_impact(power: f64, distance: f64, exposure: f64) -> f64 {
    let radius = power * 2.0;
    if !power.is_finite() || !radius.is_finite() || radius <= 0.0
        || !valid_dist(distance)
        || distance >= radius || !exposure.is_finite()
    {
        0.0
    } else {
        ((1.0 - distance / radius) * exposure).clamp(0.0, 1.0)
    }
}

/// Charged-creeper kill head drops: only these species drop a head,
/// and only once per charged explosion (coordinator tracks that).
pub fn charged_creeper_head_drop(short: &str) -> Option<&'static str> {
    match short {
        "zombie" => Some("minecraft:zombie_head"),
        "skeleton" => Some("minecraft:skeleton_skull"),
        "creeper" => Some("minecraft:creeper_head"),
        "piglin" => Some("minecraft:piglin_head"),
        "wither_skeleton" => Some("minecraft:wither_skeleton_skull"),
        _ => None,
    }
}

/// Creeper swell state machine (SwellGoal + Creeper.tick).
#[derive(Clone, Debug)]
pub struct CreeperFuse {
    pub swell: i32,
    /// +1 swelling, -1 defusing (DATA_SWELL_DIR starts at -1).
    pub direction: i32,
    /// Flint-and-steel ignited: direction forced +1, never defuses,
    /// explodes even with no target.
    pub ignited: bool,
    pub charged: bool,
}

impl Default for CreeperFuse {
    fn default() -> Self {
        CreeperFuse::new(false)
    }
}
impl CreeperFuse {
    pub fn new(charged: bool) -> Self {
        CreeperFuse {
            swell: 0,
            direction: -1,
            ignited: false,
            charged,
        }
    }
    /// SwellGoal.canUse: already swelling, or a live target inside
    /// 3 blocks. (Goal priority 2, below Float, above avoid/melee;
    /// while running it holds MOVE so the creeper stands still.)
    pub fn can_use(&self, target_dist2: Option<f64>) -> bool {
        self.swell > 0
            || self.ignited
            || target_dist2.is_some_and(|d2| {
                valid_dist(d2) && d2 < CREEPER_PRIME_RANGE2
            })
    }
    /// One tick. `target` = (dist2, sees) for a live target.
    pub fn tick(
        &mut self,
        target: Option<(f64, bool)>,
        in_water: bool,
        effects: Vec<(String, i32, i32)>,
    ) -> CreeperAction {
        // Sanitize a corrupt stored swell before it can read
        // as already-primed (negative) or past the fuse.
        self.swell = self.swell.clamp(0, CREEPER_FUSE_TICKS);
        self.direction = if self.ignited {
            1
        } else {
            match target {
                // Keep-swelling band is 7 blocks, but PRIMING
                // is strictly inside 3 (SwellGoal.canUse): a
                // seen target at 3..7 must not start a fuse.
                // The stateless wrapper pre-gated this; the
                // stored machine did not, so the gate lives
                // here where both paths share it.
                Some((d2, sees)) if sees && valid_dist(d2)
                    && d2 <= CREEPER_DEFUSE_RANGE2
                    && (self.swell > 0 || d2 < CREEPER_PRIME_RANGE2) => 1,
                _ => -1,
            }
        };
        let was = self.swell;
        self.swell = (self.swell + self.direction).clamp(0, CREEPER_FUSE_TICKS);
        if self.swell >= CREEPER_FUSE_TICKS {
            return CreeperAction::Explode(creeper_explosion(
                self.charged,
                in_water,
                effects,
            ));
        }
        if self.direction > 0 && was == 0 {
            CreeperAction::Primed { swell: self.swell }
        } else {
            CreeperAction::Swelling {
                swell: self.swell,
                direction: self.direction,
            }
        }
    }
    /// Client flash/swell fraction for metadata (oldSwell lerp is
    /// the renderer's; server sends swell + direction + IGNITED).
    pub fn swell_fraction(&self) -> f64 {
        (self.swell as f64 / CREEPER_FUSE_TICKS as f64).clamp(0.0, 1.0)
    }
}

// =====================================================================
// Spider / cave spider (Horizon hostile.rs SpiderAttack + goals.rs
// LeapAtTarget): neutral in bright light, leap at the target,
// climb walls, cave-spider poison by difficulty.
// =====================================================================

/// Brightness (0..1 at the eye) at/above which spiders are neutral.
pub const SPIDER_BRIGHT_NEUTRAL: f64 = 0.5;
/// A brightness reading is only usable inside its documented
/// 0..1 range: a corrupt negative must not read as darkness,
/// +inf/>1 must not read as bright, and NaN must not slip
/// past either gate (WAVE22).
fn valid_brightness(brightness: f64) -> bool {
    brightness.is_finite() && (0.0..=1.0).contains(&brightness)
}
/// In bright light the attack goal gives up with p=1/100 per tick.
/// Corrupt brightness never gives up (and consumes no roll).
pub fn spider_gives_up(brightness: f64, roll: &mut Roll) -> bool {
    valid_brightness(brightness)
        && brightness >= SPIDER_BRIGHT_NEUTRAL
        && roll.next_int(100) == 0
}
/// New spider targets only acquire in darkness (< 0.5 brightness).
/// Corrupt brightness never acquires.
pub fn spider_can_acquire(brightness: f64) -> bool {
    valid_brightness(brightness)
        && brightness < SPIDER_BRIGHT_NEUTRAL
}

/// LeapAtTargetGoal: on ground, target 2..4 blocks away (dist2
/// 4..=16), 1-in-5 chance per check; velocity = 0.4 toward target
/// + 0.2 * current horizontal velocity, vy = 0.4 for spiders.
/// Fails closed on a non-finite result: the current velocity is
/// folded in, so a NaN/inf velocity (or geometry that overflows
/// to one) must never hand entities a NaN/inf velocity to
/// assign (WAVE22).
pub fn spider_leap(
    pos: Vec3,
    velocity: Vec3,
    target: Vec3,
    on_ground: bool,
    roll: &mut Roll,
) -> Option<Vec3> {
    let d2 = dist2(pos, target);
    if !on_ground || !(4.0..=16.0).contains(&d2) || roll.next_int(5) != 0 {
        return None;
    }
    let (dx, dz) = (target[0] - pos[0], target[2] - pos[2]);
    let len = (dx * dx + dz * dz).sqrt();
    let leap = if len <= 1e-4 {
        Vec3::new(velocity[0] * 0.2, 0.4, velocity[2] * 0.2)
    } else {
        Vec3::new(dx / len * 0.4 + velocity[0] * 0.2, 0.4, dz / len * 0.4 + velocity[2] * 0.2)
    };
    leap.is_finite().then_some(leap)
}

/// Cave-spider poison on hit, ticks by difficulty (easy none).
pub fn cave_spider_poison_ticks(difficulty: Difficulty) -> i32 {
    match difficulty {
        NORMAL => 140,
        d if d >= HARD => 300,
        _ => 0,
    }
}

// =====================================================================
// Zombie family (Horizon undead.rs + combat.rs): villager
// conversion, husk hunger, drowned trident, reinforcements,
// door breaking (hard), baby speed, curing.
// =====================================================================

/// Chance a killed villager becomes a zombie villager:
/// easy 0%, normal 50%, hard 100%.
pub fn villager_zombify_chance(difficulty: Difficulty) -> f64 {
    match difficulty {
        NORMAL => 0.5,
        d if d >= HARD => 1.0,
        _ => 0.0,
    }
}
/// Husk hunger duration on hit (Bedrock: 30 s at any difficulty
/// that deals damage; Java scales with regional difficulty).
pub fn husk_hunger_ticks(difficulty: Difficulty) -> i32 {
    if difficulty <= PEACEFUL {
        0
    } else {
        600
    }
}
/// Wither-skeleton wither on hit: 10 s.
pub const WITHER_SKELETON_WITHER_TICKS: i32 = 200;
/// Drowned trident throw: same aim shape as the skeleton arrow
/// (lower third + 0.2*flat), speed 1.6, uncertainty 14-4*difficulty.
pub fn drowned_trident_aim(
    shooter_feet: Vec3,
    shooter_eye_y: f64,
    target_feet: Vec3,
    target_height: f64,
) -> (Vec3, Vec3) {
    let start = Vec3::new(shooter_feet[0], shooter_eye_y - 0.1, shooter_feet[2]);
    let xd = target_feet[0] - shooter_feet[0];
    let zd = target_feet[2] - shooter_feet[2];
    let flat = (xd * xd + zd * zd).sqrt();
    let yd = target_feet[1] + target_height / 3.0 - start[1];
    (start, Vec3::new(xd, yd + flat * 0.2, zd))
}
/// Drowned only hunt on land at night; in water, any time.
pub fn drowned_can_attack(daylight: bool, target_in_water: bool) -> bool {
    !daylight || target_in_water
}
/// Zombie reinforcement: on being hurt, spawn chance is the mob's
/// reinforcement attribute (rolled 0..0.1 at spawn, leaders higher);
/// the caller passes it. Reinforcements spawn 7..40 blocks away
/// (x/z ±7..40 ring, y ±7..40 clamped by the caller to ground).
pub fn zombie_reinforcement_offset(roll: &mut Roll) -> Vec3 {
    let ring = |r: &mut Roll| {
        let v = 7.0 + r.next_f64() * 33.0;
        if r.chance(0.5) {
            -v
        } else {
            v
        }
    };
    Vec3::new(ring(roll), ring(roll), ring(roll))
}
/// Only hard-difficulty zombies (and vindicators in raids) break
/// wooden doors; breaking takes 240 ticks of pounding (12 s).
pub const DOOR_BREAK_TICKS: i32 = 240;
pub fn can_break_doors(short: &str, difficulty: Difficulty, in_raid: bool) -> bool {
    match short {
        "zombie" | "husk" | "drowned" | "zombie_villager" => difficulty >= HARD,
        "vindicator" => in_raid,
        _ => false,
    }
}
/// Baby zombies move at 1.5x and never burn slower/grow up.
pub const BABY_ZOMBIE_SPEED_MULT: f64 = 1.5;
/// Zombie-villager curing: weakness + golden apple, 3600..6000
/// ticks (3..5 min), sped by nearby iron bars / bed (caller
/// applies the vanilla 0.3% per tick bonus checks).
pub fn cure_ticks(roll: &mut Roll) -> i32 {
    3600 + roll.next_int(2401)
}
/// Skeleton -> stray in powder snow: 140 ticks to start, then
/// 300 ticks of conversion (Horizon ConversionTracker).
pub const SKELETON_FREEZE_START_TICKS: i32 = 140;
pub const SKELETON_TO_STRAY_TICKS: i32 = 300;
/// Zombie -> drowned submerged: 600 ticks.
pub const ZOMBIE_TO_DROWNED_TICKS: i32 = 600;

// =====================================================================
// Witch (Horizon witch.rs): potion choice + drinking. Ranged goal
// radius 10, interval 60..60 scaled by distance fraction.
// =====================================================================

pub const WITCH_RADIUS: f64 = 10.0;
pub const WITCH_INTERVAL: i32 = 60;
/// Drink time (ticks); witch stands still while drinking.
pub const WITCH_DRINK_TICKS: i32 = 32;

/// Which splash potion the witch throws (Horizon witch_attack):
/// heal raiders, slowness at range, poison on healthy targets,
/// weakness up close (25%), else harming.
#[allow(clippy::too_many_arguments)]
pub fn witch_potion(
    flat_dist: f64,
    target_health: f64,
    target_is_raider: bool,
    has_slowness: bool,
    has_poison: bool,
    has_weakness: bool,
    roll: &mut Roll,
) -> &'static str {
    if target_is_raider {
        if target_health <= 4.0 {
            "minecraft:healing"
        } else {
            "minecraft:regeneration"
        }
    } else if flat_dist >= 8.0 && !has_slowness {
        "minecraft:slowness"
    } else if target_health >= 8.0 && !has_poison {
        "minecraft:poison"
    } else if flat_dist <= 3.0 && !has_weakness && roll.next_f64() < 0.25 {
        "minecraft:weakness"
    } else {
        "minecraft:harming"
    }
}

/// Witch throw: leads by target velocity (unlike skeletons),
/// aims at eye-1.1, +0.2*flat drop compensation, speed 0.75
/// (0.45 point-blank), uncertainty 8.
pub fn witch_throw_aim(
    pos: Vec3,
    eye_y: f64,
    target_feet: Vec3,
    target_eye_y: f64,
    target_velocity: Vec3,
) -> (Vec3, Vec3, f64) {
    let start = Vec3::new(pos[0], eye_y - 0.1, pos[2]);
    let xd = target_feet[0] + target_velocity[0] - pos[0];
    let zd = target_feet[2] + target_velocity[2] - pos[2];
    let yd = target_eye_y - 1.1 - pos[1];
    let flat = (xd * xd + zd * zd).sqrt();
    let speed = if flat <= 2.0 { 0.45 } else { 0.75 };
    (start, Vec3::new(xd, yd + flat * 0.2, zd), speed)
}
pub const WITCH_THROW_UNCERTAINTY: f64 = 8.0;

/// What a witch drinks for herself, in vanilla priority order.
/// Returns (potion, cooldown ticks before she may drink again).
pub fn witch_drink(
    in_water: bool,
    on_fire: bool,
    health: f64,
    max_health: f64,
    target_flat_dist: Option<f64>,
    has_water_breathing: bool,
    has_fire_resistance: bool,
    has_speed: bool,
    roll: &mut Roll,
) -> Option<(&'static str, i32)> {
    // Only while alive: a dead (health <= 0) or corrupt-health
    // (NaN/inf) witch must not start a drink -- the healing
    // branch read health < max_health, so a corpse qualified
    // for the +4 completion heal, and the water/fire/speed
    // branches never looked at health at all. Same alive
    // gate as `wither_powered`/`shulker_teleport_chance`
    // (WAVE25); a living witch is bit-identical.
    if !health.is_finite() || health <= 0.0 {
        return None;
    }
    if in_water && !has_water_breathing && roll.next_f64() < 0.15 {
        Some(("minecraft:water_breathing", 0))
    } else if (on_fire) && !has_fire_resistance && roll.next_f64() < 0.15 {
        Some(("minecraft:fire_resistance", 0))
    } else if health < max_health && roll.next_f64() < 0.05 {
        Some(("minecraft:healing", 0))
    } else if target_flat_dist.is_some_and(|d| d > 11.0)
        && !has_speed
        && roll.next_f64() < 0.5
    {
        Some(("minecraft:swiftness", 0))
    } else {
        None
    }
}

// =====================================================================
// Blaze + Ghast (Horizon nether.rs).
// =====================================================================

/// Blaze volley: melee inside 2 blocks; otherwise 60t charge,
/// then 3 small fireballs 6t apart, then 100t rest.
#[derive(Clone, Debug, Default)]
pub struct BlazeVolley {
    step: i32,
    time: i32,
    last_seen: i32,
    pub charging: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BlazeAction {
    Melee,
    ChargeStart,
    Fireball { aim: Vec3, start: Vec3 },
    Rest,
    Chase,
    Idle,
}
impl BlazeVolley {
    pub fn tick(
        &mut self,
        pos: Vec3,
        height: f64,
        target: Vec3,
        target_height: f64,
        sees: bool,
        follow_range: f64,
        roll: &mut Roll,
    ) -> BlazeAction {
        // Fail closed on corrupt geometry, like BowGoal: a
        // stale `sees: true` with a NaN height/target_height
        // used to emit a Fireball whose aim/start y was NaN
        // for entities to spawn.
        let sees = sees
            && pos.is_finite() && target.is_finite()
            && height.is_finite() && target_height.is_finite();
        self.time = self.time.saturating_sub(1);
        if sees {
            self.last_seen = 0;
        } else {
            self.last_seen = self.last_seen.saturating_add(1);
        }
        let d2 = dist2(pos, target);
        if d2 < 4.0 {
            self.charging = false;
            if !sees {
                return BlazeAction::Idle;
            }
            if self.time <= 0 {
                self.time = 20;
                return BlazeAction::Melee;
            }
            return BlazeAction::Chase;
        }
        if follow_range.is_finite() && follow_range > 0.0
            && d2 < follow_range * follow_range && sees
        {
            if self.time > 0 {
                return BlazeAction::Idle;
            }
            self.step = self.step.saturating_add(1);
            if self.step == 1 {
                self.time = 60;
                self.charging = true;
                return BlazeAction::ChargeStart;
            }
            if self.step <= 4 {
                self.time = 6;
                // Aim spread grows with sqrt(distance): triangle
                // deviation 2.297 * sqrt(sqrt(d2)) * 0.5 on x/z.
                let sqd = d2.sqrt().sqrt() * 0.5;
                let spread = 2.297 * sqd;
                let aim = Vec3::new(
                    target[0] - pos[0] + spread * (roll.next_f64() - roll.next_f64()),
                    (target[1] + target_height * 0.5) - (pos[1] + height * 0.5),
                    target[2] - pos[2] + spread * (roll.next_f64() - roll.next_f64()));
                let start = Vec3::new(
                    pos[0], pos[1] + height * 0.5 + 0.5, pos[2]);
                // Finite-but-extreme geometry can still
                // overflow aim/start to inf; never hand
                // entities a non-finite spawn.
                if !aim.is_finite() || !start.is_finite() {
                    self.charging = false;
                    return BlazeAction::Idle;
                }
                return BlazeAction::Fireball { aim, start };
            }
            self.time = 100;
            self.step = 0;
            self.charging = false;
            return BlazeAction::Rest;
        }
        self.charging = false;
        if self.last_seen < 5 {
            BlazeAction::Chase
        } else {
            BlazeAction::Idle
        }
    }
}
/// Blaze slow-fall: vy *= 0.6 per tick while falling.
/// A corrupt non-finite vy must not propagate into the
/// velocity entities assign from `BlazeMachineTick::fall_vy`
/// (NaN compares false and slipped through unchanged, and
/// ±inf stayed infinite); it reads as no vertical motion.
pub fn blaze_fall_vy(vy: f64) -> f64 {
    if !vy.is_finite() {
        0.0
    } else if vy < 0.0 {
        vy * 0.6
    } else {
        vy
    }
}

/// Horizon `Ghast.explosionPower` field initialiser: a ghast
/// that never loaded a save starts at blast power 1.
pub const GHAST_DEFAULT_EXPLOSION_POWER: i32 = 1;

/// Ghast: 64-block range, warn cry at charge 10, fireball at 20,
/// then 40t cooldown (charge = -40). The fireball's blast
/// power is per-mob state (Horizon `Ghast.explosionPower`,
/// default 1, `ExplosionPower` NBT byte), not a constant:
/// direct hit damage is the fireball's, block damage
/// griefing-gated.
#[derive(Clone, Debug)]
pub struct GhastShoot {
    pub charge: i32,
    /// Byte-ranged by construction: only set through
    /// [`GhastShoot::set_explosion_power`] (load narrowing)
    /// or the default, so `Fire.power` and the saved byte
    /// can never disagree.
    explosion_power: i32,
}
impl Default for GhastShoot {
    fn default() -> Self {
        // Manual, not derived: a derived Default would start
        // every fresh ghast at power 0 (a dud fireball).
        Self {
            charge: 0,
            explosion_power: GHAST_DEFAULT_EXPLOSION_POWER,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum GhastAction {
    Idle,
    Warn,
    /// OWED: `power` (this ghast's explosion power, default
    /// 1) is bound `power: _` in entities and its fireball
    /// impact fixes blast 1.0 itself; adoption carries this
    /// value to the explosion on impact. Kept in the variant
    /// because entities' match names the field.
    Fire { start: Vec3, aim: Vec3, power: i32 },
    Charging { charge: i32 },
}
impl GhastShoot {
    /// Stamp the loaded/summoned `ExplosionPower`: Horizon
    /// `getByteOr("ExplosionPower", 1)` takes any numeric
    /// tag narrowed to a byte (300 -> 44, -129 -> 127).
    pub fn set_explosion_power(&mut self, power: i64) {
        self.explosion_power = i32::from(power as i8);
    }
    /// This ghast's blast power, as handed to the fireball.
    pub fn explosion_power(&self) -> i32 {
        self.explosion_power
    }
    /// Save value: Horizon `putByte("ExplosionPower", ..)`.
    pub fn explosion_power_byte(&self) -> i8 {
        self.explosion_power as i8
    }

    pub fn tick(
        &mut self,
        pos: Vec3,
        height: f64,
        yaw_deg: f64,
        target: Vec3,
        target_height: f64,
        sees: bool,
    ) -> GhastAction {
        // Fail closed on corrupt geometry, like BowGoal: a
        // NaN yaw/height used to emit Fire with NaN start/aim
        // for entities to spawn; the charge decays instead.
        let sees = sees
            && pos.is_finite() && target.is_finite()
            && height.is_finite() && target_height.is_finite()
            && yaw_deg.is_finite();
        if dist2(pos, target) < 4096.0 && sees {
            self.charge = self.charge.saturating_add(1);
            if self.charge == 10 {
                return GhastAction::Warn;
            }
            if self.charge >= 20 {
                let yaw = yaw_deg.to_radians();
                let view = [-yaw.sin(), yaw.cos()];
                let start = Vec3::new(pos[0] + view[0] * 4.0, pos[1] + height * 0.5 + 0.5, pos[2] + view[1] * 4.0);
                let aim = Vec3::new(target[0] - start[0], target[1] + target_height * 0.5 - start[1], target[2] - start[2]);
                self.charge = -40;
                // Finite-but-extreme geometry can still
                // overflow start/aim to inf; never hand
                // entities a non-finite spawn.
                if !aim.is_finite() || !start.is_finite() {
                    return GhastAction::Idle;
                }
                return GhastAction::Fire {
                    start,
                    aim,
                    power: self.explosion_power,
                };
            }
            GhastAction::Charging {
                charge: self.charge,
            }
        } else {
            if self.charge > 0 {
                self.charge = self.charge.saturating_sub(1);
            }
            GhastAction::Idle
        }
    }
    /// Eyes/mouth open while charge > 10 (metadata).
    pub fn face_open(&self) -> bool {
        self.charge > 10
    }
}

// =====================================================================
// Guardian / elder guardian (Horizon guardian.rs): beam charge,
// magic + melee damage, spikes, elder mining-fatigue curse.
// =====================================================================

/// Beam charge duration: guardian 80t, elder 60t (after a 10t
/// wind-up where attack_time runs -10..0 before the beam shows).
pub fn guardian_beam_ticks(elder: bool) -> i32 {
    if elder {
        60
    } else {
        80
    }
}
pub const GUARDIAN_BEAM_WINDUP: i32 = 10;
/// Guardians only acquire targets beyond 3 blocks; a normal
/// guardian drops a target that closes inside 3 (elder does not).
pub fn guardian_keeps_target(elder: bool, dist2_: f64) -> bool {
    valid_dist(dist2_) && (elder || dist2_ > 9.0)
}
/// Beam magic damage (before the follow-up melee hit):
/// 1, +2 on hard, +2 for elder. Melee part is the mob's attack
/// damage (guardian 6/8/9-ish by difficulty in Bedrock tables —
/// coordinator uses its mob def). Peaceful/negative difficulty
/// deals no beam damage at all, so the magic portion is 0 there
/// too — a split of the beam total must never resurrect damage
/// the total already gated out.
pub fn guardian_beam_magic(elder: bool, difficulty: Difficulty) -> f64 {
    if difficulty <= PEACEFUL {
        return 0.0;
    }
    1.0 + if difficulty >= HARD { 2.0 } else { 0.0 }
        + if elder { 2.0 } else { 0.0 }
}
/// Spikes: a non-moving guardian reflects 2 damage on direct
/// (non-projectile, non-magic/thorns/explosion) melee hits.
pub const GUARDIAN_SPIKES_DAMAGE: f64 = 2.0;
pub fn guardian_spikes_apply(moving: bool, direct_melee: bool) -> bool {
    !moving && direct_melee
}
/// Elder curse: every 1200t, mining fatigue III for 6000t to
/// players within 50 blocks (Bedrock matches).
pub const ELDER_CURSE_INTERVAL: i32 = 1200;
pub const ELDER_CURSE_RADIUS: f64 = 50.0;
pub const ELDER_CURSE_TICKS: i32 = 6000;
pub const ELDER_CURSE_AMPLIFIER: i32 = 2; // level III

// =====================================================================
// Shulker (Horizon shulker.rs): peek, bullet cadence, teleport.
// =====================================================================

/// Bullet cadence (shulker_tick_decision): first shot 20t after
/// acquiring, then every 20 + (0..10)*10 ticks; drop at >= 20.
pub const SHULKER_BULLET_DAMAGE: f64 = 4.0;
pub const SHULKER_LEVITATION_TICKS: i32 = 200;
/// Closed shulker: armor 20 (shell); open: 0. Teleport chance
/// when hurt below half health (caller rolls / finds the spot:
/// up to 5 tries within ±8 x/z, ±4 y, needs a solid attach face).
pub fn shulker_armor(peek_open: bool) -> f64 {
    if peek_open {
        0.0
    } else {
        20.0
    }
}
/// Teleport chance on a hurt shulker: 0.3 below half
/// health, but only while it is still alive — the live
/// caller rolls this on post-damage health, so a killing
/// blow (health <= 0) must read 0 or the corpse teleports
/// before death handling (WAVE25).
pub fn shulker_teleport_chance(health: f64, max_health: f64) -> f64 {
    if max_health.is_finite() && max_health > 0.0
        && health.is_finite() && health > 0.0
        && health < max_health * 0.5
    {
        0.3
    } else {
        0.0
    }
}

// =====================================================================
// Illagers (Horizon illager.rs + ravager.rs + vex.rs).
// =====================================================================

/// Pillager crossbow: 25t charge, then hold/shoot; volley cadence
/// in raids is the raid lane's. Out of raid: shoot, 30t cooldown.
pub const PILLAGER_CHARGE_TICKS: i32 = 25;
/// Vindicator named "Johnny" (latched, never cleared) attacks
/// everything; axe damage is in the mob def.
pub fn vindicator_johnny(custom_name: Option<&str>, already_latched: bool) -> bool {
    already_latched || custom_name == Some("Johnny")
}

/// Evoker spells: (warmup ticks until the effect fires,
/// casting/pose ticks, interval ticks from cast start to
/// the next cast, prepare sound) — Horizon illager.rs
/// UseSpell::timing, same order and values. The first
/// element is NOT the cast length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvokerSpell {
    Vexes,
    Fangs,
    Wololo,
}
pub fn evoker_spell_timing(spell: EvokerSpell) -> (i32, i32, i32, &'static str) {
    match spell {
        EvokerSpell::Vexes => (20, 100, 340, "entity.evoker.prepare_summon"),
        EvokerSpell::Fangs => (20, 40, 100, "entity.evoker.prepare_attack"),
        EvokerSpell::Wololo => (40, 60, 140, "entity.evoker.prepare_wololo"),
    }
}
/// Vex summon gate: fewer than 8 vexes within 16 blocks and a
/// 1-in-(vexes+1) style roll (vanilla: nextInt(8)+1 > vexes).
pub fn evoker_can_summon(vexes_nearby: i32, roll: &mut Roll) -> bool {
    (0..8).contains(&vexes_nearby) && roll.next_int(8) + 1 > vexes_nearby
}
/// One vex's limited life: 30..119 s (rolled per vex in
/// Horizon summon_vexes, never one life shared by all 3).
pub fn vex_life_ticks(roll: &mut Roll) -> i32 {
    20 * (30 + roll.next_int(90))
}
/// Vexes take 1 damage/sec once their limited life expires.
pub const VEX_EXPIRED_DAMAGE_PER_SEC: f64 = 1.0;

/// Evoker fang pattern: close target (< 3 blocks) = ring of 5 at
/// r=1.5 (delay 0) + ring of 8 at r=2.5 (delay 3); otherwise a
/// line of 16 fangs, 1.25 blocks apart, delay = index
/// (Horizon illager.rs `cast_fangs`, same radii/delays).
/// Returns (x, y, z, delay) placements with y = the evoker's
/// feet y; the caller floor-snaps y (Horizon `fang_floor`
/// between the two feet levels — OWED in entities, which
/// today only raises a particle at y + 0.2).
///
/// This tuple used to be (x, z, yaw_deg, delay) while its sole
/// production caller (entities' evoker branch, via
/// `EvokerDecision::fangs`) destructured it as (x, y, z, delay),
/// so fang particles spawned at [x, z + 0.2, yaw_deg] — the
/// evoker's z coordinate as height and a 0..360 yaw as z. The
/// yaw was a dead field (no consumer; entities spawns no fang
/// entity yet) and is deleted rather than carried in a slot a
/// caller can misread; a future fang-entity adoption re-derives
/// yaw from the placement direction and owes the delay/floor
/// realisation at the same time.
pub fn evoker_fangs(pos: Vec3, target: Vec3) -> Vec<(f64, f64, f64, i32)> {
    // Fail closed at the leaf: a NaN dist2 fails `< 9.0`, so
    // non-finite geometry used to fall into the line branch and
    // emit 16 NaN placements to the caller.
    if !pos.is_finite() || !target.is_finite() {
        return Vec::new();
    }
    let angle = (target[2] - pos[2]).atan2(target[0] - pos[0]);
    if dist2(pos, target) < 9.0 {
        let mut out = Vec::with_capacity(13);
        for i in 0..5 {
            let a = angle + i as f64 * std::f64::consts::PI * 0.4;
            let (sin, cos) = a.sin_cos();
            out.push((pos[0] + cos * 1.5, pos[1], pos[2] + sin * 1.5, 0));
        }
        for i in 0..8 {
            let a = angle + i as f64 * std::f64::consts::PI * 2.0 / 8.0
                + std::f64::consts::PI * 2.0 / 5.0;
            let (sin, cos) = a.sin_cos();
            out.push((pos[0] + cos * 2.5, pos[1], pos[2] + sin * 2.5, 3));
        }
        out
    } else {
        // One sin_cos for the whole line: the angle never
        // changes across the 16 fangs (was 32 trig calls).
        let (sin, cos) = angle.sin_cos();
        let mut out = Vec::with_capacity(16);
        for i in 0..16 {
            let reach = 1.25 * (i + 1) as f64;
            out.push((pos[0] + cos * reach, pos[1], pos[2] + sin * reach, i));
        }
        out
    }
}
/// Fang damage on snap (6, ignores armor? no — magic-type in
/// Bedrock it is plain damage; coordinator applies mob def).
pub const EVOKER_FANG_DAMAGE: f64 = 6.0;

/// Ravager: shield-block stuns 50% (40t stun, then roar), else
/// flings the defender. Roar: 6 damage + strong knockback to
/// non-illagers within 4 blocks. Immobile/blind while stunned
/// or roaring (blind also while biting? no — biting only
/// immobilises; Horizon ravager.rs).
#[derive(Clone, Debug, Default)]
pub struct RavagerState {
    pub bite_ticks: i32,
    pub stun_ticks: i32,
    pub roar_ticks: i32,
}

/// Shield-sequence pose (level): the metadata flag a caller
/// shows for this phase — `Stunned` while the stun clock
/// runs, `Roaring` while the roar clock runs, `None`
/// otherwise. `blind`/`immobile` cannot express this (both
/// phases are blind + immobile), which is why the stun pose
/// never reached clients. The bite animation is a separate
/// cue, not a pose here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RavagerPose {
    #[default]
    None,
    Stunned,
    Roaring,
}

impl RavagerState {
    pub fn immobile(&self) -> bool {
        self.bite_ticks > 0 || self.stun_ticks > 0 || self.roar_ticks > 0
    }
    pub fn blind(&self) -> bool {
        self.stun_ticks > 0 || self.roar_ticks > 0
    }
    pub fn pose(&self) -> RavagerPose {
        if self.stun_ticks > 0 {
            RavagerPose::Stunned
        } else if self.roar_ticks > 0 {
            RavagerPose::Roaring
        } else {
            RavagerPose::None
        }
    }
    /// A shield-block roll only counts on a ravager that can
    /// still bite: already stunned/roaring it cannot land a
    /// bite, so a repeated roll must neither re-stun-lock
    /// nor fling (Horizon `blocked` roar guard, extended to
    /// the stun phase like the machine dispatch).
    fn shield_roll_counts(&self) -> bool {
        self.stun_ticks <= 0 && self.roar_ticks <= 0
    }
    /// Shield blocked the bite: true = stunned (40t).
    pub fn on_shield_block(&mut self, roll: &mut Roll) -> bool {
        if self.shield_roll_counts() && roll.chance(0.5) {
            self.stun_ticks = 40;
            true
        } else {
            false
        }
    }
    /// One shield-block roll (`Some(roll01)` on the blocked
    /// tick) as (stunned, fling_defender) edges: exactly one
    /// is true for a valid roll on a biting ravager — stun
    /// below 0.5, defender fling at/above it. No roll, an
    /// invalid roll (outside [0, 1), fail closed), or an
    /// already stunned/roaring ravager gives (false, false),
    /// so a caller never flings on a non-block.
    pub fn apply_shield_roll(
        &mut self,
        shield_blocked: Option<f64>,
    ) -> (bool, bool) {
        match shield_blocked {
            Some(r) if self.shield_roll_counts() => {
                if roll_below(r, 0.5) {
                    self.stun_ticks = 40;
                    (true, false)
                } else if (0.5..1.0).contains(&r) {
                    (false, true)
                } else {
                    (false, false)
                }
            }
            _ => (false, false),
        }
    }
    /// Tick clocks; returns true on the tick the roar fires
    /// (stun just ended -> 20t roar).
    pub fn tick(&mut self) -> bool {
        if self.bite_ticks > 0 {
            self.bite_ticks -= 1;
        }
        if self.roar_ticks > 0 {
            self.roar_ticks -= 1;
        }
        if self.stun_ticks > 0 {
            self.stun_ticks -= 1;
            if self.stun_ticks == 0 {
                self.roar_ticks = 20;
                return true;
            }
        }
        false
    }
}
pub const RAVAGER_ROAR_DAMAGE: f64 = 6.0;
pub const RAVAGER_ROAR_RADIUS: f64 = 4.0;
pub fn ravager_roar_hits(short: &str) -> bool {
    !matches!(
        short,
        "pillager" | "vindicator" | "evocation_illager" | "evoker" | "illusioner"
            | "ravager" | "vex" | "witch"
    )
}

// =====================================================================
// Phantom (Horizon phantom.rs): circle anchor, swoop every
// 8..11 s, scared by cats, size-scaled damage.
// =====================================================================

#[derive(Clone, Debug)]
pub struct PhantomSweep {
    pub swooping: bool,
    next_sweep: i32,
    /// Anchor height offset above the target (20..39), rolled
    /// once and held until the swoop ends (0 = unrolled). The
    /// stateless core re-derives it from entities' phased seed
    /// instead; the machine owns it so anchor_y is stable.
    pub anchor_offset: i32,
}
impl Default for PhantomSweep {
    fn default() -> Self {
        PhantomSweep {
            swooping: false,
            next_sweep: 10,
            anchor_offset: 0,
        }
    }
}
impl PhantomSweep {
    /// Tick while it has a visible target; true = start swoop now
    /// (play swoop sound, anchor above target). Swoop ends when
    /// the caller reports the pass complete (`end_swoop`).
    pub fn tick(&mut self, roll: &mut Roll) -> bool {
        if self.swooping {
            return false;
        }
        self.next_sweep -= 1;
        if self.next_sweep <= 0 {
            self.swooping = true;
            self.next_sweep = (8 + roll.next_int(4)) * 20;
            return true;
        }
        false
    }
    pub fn end_swoop(&mut self) {
        self.swooping = false;
        self.anchor_offset = 0; // re-roll anchor for next circle
    }
    /// Anchor y for this tick, rolling/holding the offset.
    pub fn anchor_y(&mut self, target_y: f64, sea_level: i32,
                    roll: &mut Roll) -> i32 {
        if self.anchor_offset == 0 {
            self.anchor_offset = 20 + roll.next_int(20);
        }
        let base = if target_y.is_finite() {
            target_y.floor() as i32
        } else {
            sea_level
        };
        base.saturating_add(self.anchor_offset)
            .max(sea_level.saturating_add(1))
    }
}
/// Anchor height above target: +20..39, at least sea level + 1.
pub fn phantom_anchor_y(target_y: f64, sea_level: i32, roll: &mut Roll) -> i32 {
    let base = if target_y.is_finite() {
        target_y.floor() as i32
    } else {
        sea_level
    };
    base.saturating_add(20 + roll.next_int(20))
        .max(sea_level.saturating_add(1))
}
/// Phantom size 0..64: attack damage 6 + size, box scale
/// 1 + 0.15*size. (Bedrock damage table differs for size 0 —
/// coordinator's mob def wins for the base hit.)
pub fn phantom_damage(size: i32) -> f64 {
    6.0 + size.clamp(0, 64) as f64
}
pub fn phantom_scale(size: i32) -> f64 {
    1.0 + 0.15 * size.clamp(0, 64) as f64
}
/// Cats scare phantoms off (avoid goal, like creepers).
pub const PHANTOM_CAT_AVOID_RANGE: f64 = 16.0;

// =====================================================================
// Slime / magma cube (Horizon cube.rs), silverfish, endermite.
// =====================================================================

/// Cube sizes in this build are 1/2/4 only (`cube_spawn_size`
/// rolls 1, 2 or 4; splits halve). A corrupt stored size must
/// not scale health/attack/armor/speed/melee without bound:
/// `size.max(1)` alone read an i32::MAX size as ~4.6e18 health
/// here and ~3.2e9 melee in `cube_tick_decision`. Clamp to the
/// documented domain, like `phantom_damage` clamps 0..64.
fn cube_size(size: i32) -> i32 {
    size.clamp(1, 4)
}
/// Cube stats by size (1/2/4): health size^2, attack size
/// (magma cube +2), armor magma size*3, speed 0.2 + 0.1*size.
pub fn cube_stats(short: &str, size: i32) -> (f64, f64, f64, f64) {
    let s = cube_size(size) as f64;
    let magma = short == "magma_cube";
    (
        s * s,
        s + if magma { 2.0 } else { 0.0 },
        if magma { s * 3.0 } else { 0.0 },
        0.2 + 0.1 * s,
    )
}
/// Split on death: size > 1 splits into 2..4 children of half
/// size (caller rolls count = 2 + nextInt(3)).
pub fn cube_split_count(size: i32, roll: &mut Roll) -> i32 {
    if size <= 1 {
        0
    } else {
        2 + roll.next_int(3)
    }
}
/// Spawn size roll: sizes 1, 2 or 4 (scale 0..2, +1 half the
/// time below max, scaled by regional difficulty multiplier).
pub fn cube_spawn_size(special_multiplier: f64, roll: &mut Roll) -> i32 {
    let mult = if special_multiplier.is_finite() {
        special_multiplier.clamp(0.0, 2.0)
    } else {
        0.0
    };
    let mut scale = roll.next_int(3);
    if scale < 2 && roll.next_f64() < 0.5 * mult {
        scale += 1;
    }
    1 << scale
}
/// Smallest slimes (size 1) deal no damage and are harmless.
pub fn cube_harmless(short: &str, size: i32) -> bool {
    short == "slime" && size <= 1
}

/// Silverfish: hurt -> 20t later wake infested blocks within
/// ±10 x/z, ±5 y, each break 50% to stop the chain.
pub const SILVERFISH_WAKE_DELAY: i32 = 20;
pub fn is_infested_host(name: &str) -> bool {
    matches!(
        name,
        "minecraft:stone"
            | "minecraft:cobblestone"
            | "minecraft:stone_bricks"
            | "minecraft:mossy_stone_bricks"
            | "minecraft:cracked_stone_bricks"
            | "minecraft:chiseled_stone_bricks"
            | "minecraft:deepslate"
    )
}
/// Endermite lifetime: despawns after 2400 ticks unless persistent.
pub const ENDERMITE_LIFE_TICKS: i32 = 2400;

// =====================================================================
// BOSS: Wither (Horizon wither.rs). Bedrock health 300 (Java 300
// too; Bedrock wither is stronger: skulls, dash attack at half
// health in Bedrock — noted where it diverges).
// =====================================================================

/// Spawn charge: 220 ticks invulnerable at 1/3 health, then a
/// power-7 explosion (griefing-gated) and full health.
pub const WITHER_CHARGE_TICKS: i32 = 220;
pub const WITHER_SPAWN_EXPLOSION_POWER: f64 = 7.0;
pub const WITHER_MAX_HEALTH: f64 = 300.0;
/// Powered (armored) at <= half health: immune to arrows/tridents
/// (and wind charges), flies lower, breaks blocks around itself.
/// Only while alive: a killing blow (health <= 0) must not read
/// as powered, or the corpse stays arrow-immune in the damage
/// decision and steers as powered (same gate as the shulker
/// teleport chance, WAVE25).
pub fn wither_powered(health: f64, max_health: f64) -> bool {
    max_health.is_finite() && max_health > 0.0
        && health.is_finite() && health > 0.0
        && health <= max_health / 2.0
}
pub fn wither_arrow_immune(health: f64, max_health: f64) -> bool {
    wither_powered(health, max_health)
}
/// Wither friends (undead) and other withers cannot hurt it.
pub fn wither_shielded_from(attacker_short: &str) -> bool {
    matches!(
        attacker_short,
        "wither"
            | "zombie"
            | "husk"
            | "drowned"
            | "zombie_villager"
            | "skeleton"
            | "stray"
            | "bogged"
            | "wither_skeleton"
            | "zombified_piglin"
            | "phantom"
            | "skeleton_horse"
            | "zombie_horse"
    )
}
/// Head positions: centre +3.0y, sides +2.2y and 1.3 out
/// (times scale), side heads offset by body yaw ±180 in Horizon's
/// convention — coordinator maps to its yaw convention.
/// Fails closed on corrupt input like `wither_steer`: a
/// non-finite pos axis reads as 0, a non-finite yaw as 0, and a
/// non-finite/non-positive scale as the unscaled 1.0, so the
/// steer decision never hands entities NaN/inf head positions
/// (or heads inverted below the body by a negative scale); a
/// finite-but-huge scale/pos that overflows an offset scrubs
/// that axis back to the body axis. Normal inputs are exact.
pub fn wither_head_pos(pos: Vec3, body_yaw_deg: f64, head: usize, scale: f64) -> Vec3 {
    let clean = |x: f64| if x.is_finite() { x } else { 0.0 };
    let (x, y, z) = (clean(pos[0]), clean(pos[1]), clean(pos[2]));
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let out = if head == 0 {
        Vec3::new(x, y + 3.0 * scale, z)
    } else {
        let a = (clean(body_yaw_deg) + 180.0 * (head as f64 - 1.0)).to_radians();
        Vec3::new(x + a.cos() * 1.3 * scale, y + 2.2 * scale, z + a.sin() * 1.3 * scale)
    };
    Vec3::new(
        if out[0].is_finite() { out[0] } else { x },
        if out[1].is_finite() { out[1] } else { y },
        if out[2].is_finite() { out[2] } else { z },
    )
}
/// Main-head skull cadence: ranged goal interval 40t, radius 20,
/// aim at target mid-height; 0.1% of main skulls are "dangerous"
/// (blue, power 1 blast that breaks almost anything). Side heads
/// fire at their own targets on a similar cadence (caller tracks
/// per-head targets; idle side heads retarget every 10..40t).
pub const WITHER_SKULL_INTERVAL: i32 = 40;
pub const WITHER_SKULL_RADIUS: f64 = 20.0;
pub fn wither_dangerous_skull(roll: &mut Roll) -> bool {
    roll.next_f64() < 0.001
}
/// Skull hit: 8 damage + wither II for 200t (Bedrock: wither
/// effect 10 s); explosion power 1 (dangerous: also 1 but with
/// near-universal block breaking — coordinator's blast table).
pub const WITHER_SKULL_DAMAGE: f64 = 8.0;
pub const WITHER_SKULL_WITHER_TICKS: i32 = 200;
pub const WITHER_SKULL_POWER: f64 = 1.0;
/// Wither regenerates 1 health per 20 ticks (Java; Bedrock same).
pub const WITHER_REGEN_INTERVAL: i32 = 20;
/// When hurt, wither breaks blocks in a 3x4x3 box around itself
/// (not bedrock/end portal frames/etc.) — griefing-gated.
pub const WITHER_BREAK_BOX: [i32; 3] = [3, 4, 3];

/// Wither steering (Horizon steer): vy damped 0.6, climbs toward
/// target height (+5 while not powered), horizontal accel 0.3
/// toward target beyond 3 blocks, velocity damped 0.6.
/// Fails closed on corrupt input like `spider_leap` /
/// `blaze_fall_vy`: a non-finite velocity component reads as
/// no motion on that axis, a non-finite pos/target steers
/// nowhere, and an overflowing geometry delta must never
/// hand entities a NaN/inf velocity to assign.
pub fn wither_steer(
    pos: Vec3,
    velocity: Vec3,
    target: Option<Vec3>,
    powered: bool,
) -> Vec3 {
    let clean = |x: f64| if x.is_finite() { x } else { 0.0 };
    let mut v = Vec3::new(
        clean(velocity[0]),
        clean(velocity[1]) * 0.6,
        clean(velocity[2]),
    );
    if let Some(t) =
        target.filter(|t| pos.is_finite() && t.is_finite())
    {
        if pos[1] < t[1] || (!powered && pos[1] < t[1] + 5.0) {
            let mut yd = v[1].max(0.0);
            yd += 0.3 - yd * 0.6;
            v[1] = yd;
        }
        let (dx, dz) = (t[0] - pos[0], t[2] - pos[2]);
        if dx * dx + dz * dz > 9.0 {
            let len = (dx * dx + dz * dz).sqrt();
            v[0] += dx / len * 0.3 - v[0] * 0.6;
            v[2] += dz / len * 0.3 - v[2] * 0.6;
        }
    }
    // dx/dz can overflow to inf for finite-but-opposite
    // extremes (inf/inf = NaN); scrub any such component.
    Vec3::new(clean(v[0]), clean(v[1]), clean(v[2]))
}

/// Wither spawn-charge state machine.
#[derive(Clone, Debug)]
pub struct WitherCharge {
    pub ticks_left: i32,
}
impl Default for WitherCharge {
    fn default() -> Self {
        WitherCharge {
            ticks_left: WITHER_CHARGE_TICKS,
        }
    }
}
impl WitherCharge {
    /// Health fraction shown during charge: grows 1/3 -> full.
    pub fn health_fraction(&self) -> f64 {
        let left = self.ticks_left.clamp(0, WITHER_CHARGE_TICKS);
        let done = 1.0 - left as f64 / WITHER_CHARGE_TICKS as f64;
        1.0 / 3.0 + done * 2.0 / 3.0
    }
    pub fn invulnerable(&self) -> bool {
        self.ticks_left > 0
    }
    /// True on the tick the charge completes (explode + heal full).
    pub fn tick(&mut self) -> bool {
        if self.ticks_left <= 0 {
            return false;
        }
        self.ticks_left -= 1;
        self.ticks_left == 0
    }
}

// =====================================================================
// BOSS-ish: Warden (Horizon warden.rs + warden_brain.rs). Not a
// boss bar mob in vanilla, but 500 HP and the sonic boom.
// =====================================================================

pub const WARDEN_MAX_HEALTH: f64 = 500.0;
pub const WARDEN_MAX_ANGER: i32 = 150;
pub const WARDEN_ANGRY_AT: i32 = 80;
pub const WARDEN_AGITATED_AT: i32 = 40;
/// Anger gains: vibration suspect 35, projectile 10, hurt boost
/// +20 on top of the suspect gain. Decays 1 per 20 ticks.
pub const WARDEN_ANGER_VIBRATION: i32 = 35;
pub const WARDEN_ANGER_PROJECTILE: i32 = 10;
pub const WARDEN_ANGER_HURT_BOOST: i32 = 20;
/// Single-owner anger mutator (stimulus gain): entities'
/// `e.brain.anger` is the only state; this and
/// `warden_anger_decay` are its only writers. Decision cores
/// must not also assign anger (see header).
pub fn warden_anger_after(current: i32, gain: i32) -> i32 {
    current.saturating_add(gain).clamp(0, WARDEN_MAX_ANGER)
}
pub fn warden_anger_decay(current: i32, ticks: i64) -> i32 {
    let current = current.clamp(0, WARDEN_MAX_ANGER);
    if ticks <= 0 {
        return current;
    }
    // Compare in i64: a huge tick span must decay to 0, not wrap
    // through `as i32` back into anger.
    let decay = (ticks / 20).min(i64::from(current));
    current - decay as i32
}
/// Pure threshold classification of the single owner's anger
/// value — derivable, carries no state and no Calm/Agitated
/// behaviour of its own; live readers gate on >=
/// `WARDEN_ANGRY_AT` (hostile/sonic) or > 0 (investigate).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AngerLevel {
    Calm,
    Agitated,
    Angry,
}
pub fn warden_anger_level(anger: i32) -> AngerLevel {
    if anger >= WARDEN_ANGRY_AT {
        AngerLevel::Angry
    } else if anger >= WARDEN_AGITATED_AT {
        AngerLevel::Agitated
    } else {
        AngerLevel::Calm
    }
}
/// Darkness aura values for a FUTURE aura patch only: radius
/// 20, 260t, reapplied when <= 200t left, pulsed every 120t.
/// Dead-pending: no per-player darkness state/aura exists in
/// entities today, so nothing consumes these and no darkness
/// is applied live.
pub const WARDEN_DARKNESS_RADIUS: f64 = 20.0;
pub const WARDEN_DARKNESS_TICKS: i32 = 260;
pub const WARDEN_DARKNESS_REAPPLY_AT: i32 = 200;
/// Emerge 134t, dig-down cooldown 1200t after last stimulus
/// (Horizon DIGGING_COOLDOWN; brain value), sniff/roar are
/// anims. Dead-pending: no emerge/dig-down state machine
/// exists in entities today; constant only, not live.
pub const WARDEN_EMERGE_TICKS: i32 = 134;

/// Sonic boom: 60t behaviour, sound/beam after 34t delay in
/// vanilla (live entities sonic damage is instant today, so
/// `WARDEN_SONIC_SOUND_DELAY` is a dead-pending constant, not
/// a live delay), then 40t cooldown. Range: horizontal 15,
/// vertical 20 (closerThan).
/// Damage 10 (Bedrock 10; Java 10) bypassing armor, knockback
/// 2.5 horizontal / 0.5 vertical in vanilla units — coordinator
/// maps to its knockback model. Only when it cannot reach the
/// target in melee / target is out of melee range (brain gate:
/// boom cooldown + target beyond melee reach).
pub const WARDEN_SONIC_DURATION: i32 = 60;
pub const WARDEN_SONIC_SOUND_DELAY: i32 = 34;
pub const WARDEN_SONIC_COOLDOWN: i32 = 40;
pub const WARDEN_SONIC_DAMAGE: f64 = 10.0;
pub fn warden_sonic_in_range(from: Vec3, target: Vec3) -> bool {
    horiz_dist(from, target) < 15.0 && (target[1] - from[1]).abs() < 20.0
}
/// Beam particle positions: from chest (+1.6y) toward target eye,
/// one particle per block for floor(length)+7 steps.
pub fn warden_sonic_particles(from: Vec3, target_eye: Vec3) -> Vec<Vec3> {
    let source = Vec3::new(from[0], from[1] + 1.6, from[2]);
    let delta = Vec3::new(target_eye[0] - source[0], target_eye[1] - source[1], target_eye[2] - source[2]);
    let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
    if !len.is_finite() || len < 1e-5 {
        return Vec::new();
    }
    let n = Vec3::new(delta[0] / len, delta[1] / len, delta[2] / len);
    // Sonic range is <25 blocks diagonally; cap so a bogus far
    // target cannot allocate an unbounded particle list.
    let steps = (len.floor() as i32).min(32) + 7;
    (1..steps)
        .map(|i| {
            let d = i as f64;
            Vec3::new(source[0] + n[0] * d, source[1] + n[1] * d, source[2] + n[2] * d)
        })
        .collect()
}
/// Warden melee reach gate for choosing boom vs melee: boom only
/// if target is beyond ~4 blocks or unreachable (caller supplies
/// path-reachable flag from navigation). A corrupt distance
/// (NaN/negative/inf) fails closed even when melee is
/// unreachable: `!melee_reachable` alone used to prefer boom
/// for a target at an impossible distance.
pub fn warden_prefers_boom(dist_: f64, melee_reachable: bool, cooldown_ready: bool) -> bool {
    cooldown_ready && valid_dist(dist_)
        && (dist_ > 4.0 || !melee_reachable)
}

// =====================================================================
// BOSS: Ender dragon (vanilla phase model; Horizon has no dragon
// AI file in the clone — dragon_contacts.rs only — so this is the
// vanilla Java/Bedrock phase structure, harmonized: circling the
// island, strafing runs, landing/perching on the exit portal,
// sitting (breath + roar), takeoff, dying. Bedrock dragon also
// charges players and perches less predictably; values marked
// approx are Bedrock-observed, not byte-exact Mojang.)
// =====================================================================

pub const DRAGON_MAX_HEALTH: f64 = 200.0;
/// Crystal healing: +1 health every 10 ticks per connected
/// crystal beam (approx; vanilla heals while a crystal is in
/// range and not already healing another dragon).
pub const DRAGON_CRYSTAL_HEAL_INTERVAL: i32 = 10;
pub const DRAGON_CRYSTAL_HEAL_AMOUNT: f64 = 1.0;
/// Dragon takes reduced damage from explosions/projectiles to
/// the body; head hits full. Perched: melee is the way.
pub fn dragon_damage_scale(hit_head: bool, explosion: bool) -> f64 {
    if hit_head {
        1.0
    } else if explosion {
        0.25
    } else {
        0.5
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragonPhase {
    Circling,
    Strafing,
    Landing,
    Sitting,
    Takeoff,
    Dying,
}

/// Phase machine: circle until a strafe/perch decision, strafe at
/// a target, land when crystals are gone / health low / timer,
/// sit (breath) then takeoff. Timers are vanilla-ish ranges;
/// coordinator supplies crystal count + target presence.
#[derive(Clone, Debug)]
pub struct DragonBrain {
    pub phase: DragonPhase,
    pub phase_ticks: i32,
    /// Successful strafes since last perch (vanilla perches more
    /// often as crystals die).
    pub strafes: i32,
}
impl Default for DragonBrain {
    fn default() -> Self {
        DragonBrain {
            phase: DragonPhase::Circling,
            phase_ticks: 0,
            strafes: 0,
        }
    }
}
impl DragonBrain {
    /// Perch probability per circling decision: rises as crystals
    /// are destroyed (vanilla: landing chance scales with missing
    /// crystals). `crystals_left` of the original 10.
    pub fn perch_chance(crystals_left: i32) -> f64 {
        let missing = 10_i32.saturating_sub(crystals_left).clamp(0, 10) as f64;
        (missing / 10.0).powi(2) * 0.9 + 0.05
    }
    /// Advance one tick. Returns the (possibly new) phase.
    /// `at_portal` = reached perch point; `strafe_done` = pass
    /// complete; `health_frac` 0..1.
    pub fn tick(
        &mut self,
        has_target: bool,
        crystals_left: i32,
        at_portal: bool,
        strafe_done: bool,
        health_frac: f64,
        roll: &mut Roll,
    ) -> DragonPhase {
        self.phase_ticks = self.phase_ticks.saturating_add(1);
        match self.phase {
            DragonPhase::Circling => {
                // Decision point every ~5 s of circling.
                if self.phase_ticks >= 100 {
                    self.phase_ticks = 0;
                    if roll.next_f64() < Self::perch_chance(crystals_left)
                        || (health_frac.is_finite() && health_frac < 0.25)
                    {
                        self.phase = DragonPhase::Landing;
                    } else if has_target {
                        self.phase = DragonPhase::Strafing;
                    }
                }
            }
            DragonPhase::Strafing => {
                if strafe_done || self.phase_ticks > 400 {
                    self.strafes = self.strafes.saturating_add(1);
                    self.phase_ticks = 0;
                    self.phase = DragonPhase::Circling;
                }
            }
            DragonPhase::Landing => {
                if at_portal {
                    self.phase_ticks = 0;
                    self.phase = DragonPhase::Sitting;
                } else if self.phase_ticks > 600 {
                    self.phase_ticks = 0;
                    self.phase = DragonPhase::Circling;
                }
            }
            DragonPhase::Sitting => {
                // Sit ~10 s (breath/roar), leave early if hurt a
                // lot while perched (caller may force takeoff by
                // setting phase; timer is the vanilla-ish default).
                if self.phase_ticks >= 200 {
                    self.phase_ticks = 0;
                    self.strafes = 0;
                    self.phase = DragonPhase::Takeoff;
                }
            }
            DragonPhase::Takeoff => {
                if self.phase_ticks >= 100 {
                    self.phase_ticks = 0;
                    self.phase = DragonPhase::Circling;
                }
            }
            DragonPhase::Dying => {}
        }
        self.phase
    }
    pub fn start_dying(&mut self) {
        self.phase = DragonPhase::Dying;
        self.phase_ticks = 0;
    }
}
/// Dragon breath (perched): lingering cloud, harming-style damage
/// 3 per 10 ticks inside (approx Bedrock), cloud lasts 600t.
/// Fireball: explodes into a breath cloud on impact, no direct
/// blast damage.
pub const DRAGON_BREATH_TICKS: i32 = 600;
pub const DRAGON_BREATH_DAMAGE: f64 = 3.0;
pub const DRAGON_BREATH_INTERVAL: i32 = 10;
/// Contact/charge damage by difficulty (Bedrock melee table):
/// easy 6, normal 10, hard 15, plus knockback.
pub fn dragon_contact_damage(difficulty: Difficulty) -> f64 {
    match difficulty {
        EASY => 6.0,
        NORMAL => 10.0,
        d if d >= HARD => 15.0,
        _ => 0.0,
    }
}
/// XP: first kill 12000, respawned dragon 500.
pub fn dragon_xp(first_kill: bool) -> i32 {
    if first_kill {
        12000
    } else {
        500
    }
}

// =====================================================================
// Shared hostile targeting helpers (Horizon goals.rs target
// selectors, Bedrock follow ranges from the mob defs).
// =====================================================================

/// Iron golems never target creepers (vanilla canAttack refusal);
/// creepers never target goats; guardians target players/squid/
/// axolotls beyond 3 blocks; skeletons also hunt iron golems and
/// baby turtles on land; wither skeletons hunt piglins first.
pub fn hostile_can_target(attacker: &str, target: &str) -> bool {
    match (attacker, target) {
        ("iron_golem", "creeper") => false,
        ("creeper", "goat") => false,
        ("guardian" | "elder_guardian", t) => {
            matches!(t, "player" | "squid" | "glow_squid" | "axolotl")
        }
        ("wither", t) => !wither_shielded_from(t),
        _ => true,
    }
}
/// Peaceful: hostiles despawn / cannot acquire. Shulker team
/// defense and the wither/dragon are the vanilla exceptions
/// (coordinator decides; this is the default gate).
pub fn hostile_active_in_peaceful(short: &str) -> bool {
    matches!(short, "wither" | "ender_dragon")
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    #[test]
    fn skeleton_intervals_and_uncertainty() {
        assert_eq!(skeleton_attack_interval("skeleton", NORMAL), 40);
        assert_eq!(skeleton_attack_interval("skeleton", HARD), 20);
        assert_eq!(skeleton_attack_interval("bogged", NORMAL), 70);
        assert_eq!(skeleton_attack_interval("bogged", HARD), 50);
        // Parched does not exist in 1.21.50: no slow interval.
        assert_eq!(skeleton_attack_interval("parched", NORMAL), 40);
        assert_eq!(ranged_uncertainty(PEACEFUL), 14.0);
        assert_eq!(ranged_uncertainty(HARD), 2.0);
        assert!((bow_power(20) - 1.0).abs() < 1e-9);
        assert!(bow_power(10) < 0.6);
    }

    #[test]
    fn skeleton_aim_is_vanilla_no_lead() {
        // Target 10 blocks east, same height: aim y = lower third
        // + 0.2*10 drop compensation, x straight at the target.
        let shot = skeleton_arrow(
            "stray",
            Vec3::new(0.0, 64.0, 0.0),
            65.62,
            Vec3::new(10.0, 64.0, 0.0),
            1.8,
            1.0,
            NORMAL,
            0.0,
        );
        assert!((shot.aim[0] - 10.0).abs() < 1e-9);
        assert!((shot.aim[1] - (64.6 - 65.52 + 2.0)).abs() < 1e-6);
        assert_eq!(shot.effect, Some(("minecraft:slowness", 600)));
        assert_eq!(shot.speed, 1.6);
        assert!((shot.base_damage - (2.0 + 0.22)).abs() < 1e-9);
    }

    #[test]
    fn bow_goal_needs_sight_then_draws_then_waits() {
        let mut goal = BowGoal::new("skeleton", NORMAL);
        let mut roll = Roll::new(42);
        let mut shots = 0;
        let mut first_shot_tick = None;
        for t in 0..200 {
            let out = goal.tick(
                "skeleton",
                Vec3::new(0.0, 64.0, 0.0),
                65.62,
                Vec3::new(10.0, 64.0, 0.0),
                1.8,
                true,
                NORMAL,
                &mut roll,
            );
            if matches!(out.firing, BowAction::Shoot(_)) {
                shots += 1;
                if first_shot_tick.is_none() {
                    first_shot_tick = Some(t);
                }
            }
            if t < 19 {
                assert_eq!(out.movement, BowAction::Chase { speed_mult: 1.0 });
            }
        }
        // Draw starts immediately (attack_time -1 -> 0) but the
        // shot needs the full 20t draw; then 40t interval + 20t
        // draw = ~60t cycle.
        assert_eq!(first_shot_tick, Some(20));
        assert!((3..=4).contains(&shots), "shots={shots}");
    }

    #[test]
    fn bow_goal_cancels_draw_when_hidden() {
        let mut goal = BowGoal::new("skeleton", NORMAL);
        let mut roll = Roll::new(7);
        // Start drawing, then hide for > 60 ticks.
        let _ = goal.tick("skeleton", Vec3::new(0.0, 64.0, 0.0), 65.62,
            Vec3::new(10.0, 64.0, 0.0), 1.8, true, NORMAL, &mut roll);
        assert_eq!(goal.using_item, 1);
        let mut cancelled = false;
        for _ in 0..80 {
            let out = goal.tick("skeleton", Vec3::new(0.0, 64.0, 0.0), 65.62,
                Vec3::new(10.0, 64.0, 0.0), 1.8, false, NORMAL, &mut roll);
            if out.firing == BowAction::CancelDraw {
                cancelled = true;
            }
            assert!(!matches!(out.firing, BowAction::Shoot(_)));
        }
        assert!(cancelled);
    }

    #[test]
    fn creeper_primes_inside_3_defuses_beyond_7() {
        let mut fuse = CreeperFuse::new(false);
        assert!(!fuse.can_use(Some(16.0))); // 4 blocks: no prime
        assert!(fuse.can_use(Some(4.0))); // 2 blocks: prime
        let a = fuse.tick(Some((4.0, true)), false, vec![]);
        assert_eq!(a, CreeperAction::Primed { swell: 1 });
        // Target steps to 5 blocks, still visible: keeps swelling.
        for _ in 0..5 {
            fuse.tick(Some((25.0, true)), false, vec![]);
        }
        assert_eq!(fuse.swell, 6);
        // Target escapes beyond 7: defuses 1/tick, no explosion.
        for _ in 0..10 {
            let a = fuse.tick(Some((100.0, true)), false, vec![]);
            assert!(!matches!(a, CreeperAction::Explode(_)));
        }
        assert_eq!(fuse.swell, 0);
    }

    #[test]
    fn creeper_explodes_at_30_and_ignited_never_defuses() {
        let mut fuse = CreeperFuse::new(true);
        fuse.ignited = true;
        let mut exploded = None;
        for t in 0..40 {
            if let CreeperAction::Explode(spec) =
                fuse.tick(None, false, vec![])
            {
                exploded = Some((t, spec));
                break;
            }
        }
        let (t, spec) = exploded.expect("ignited creeper explodes");
        assert_eq!(t, 29); // 30 ticks of swell
        assert_eq!(spec.power, 6.0); // charged
        assert!(!spec.in_water && spec.lingering_effects.is_empty());
    }

    #[test]
    fn explosion_damage_vanilla_maxima() {
        // Point-blank, full exposure, creeper power 3.
        assert!((explosion_damage(3.0, 0.0, 1.0, NORMAL) - 43.0).abs() < 1e-9);
        assert!((explosion_damage(3.0, 0.0, 1.0, EASY) - 22.5).abs() < 1e-9);
        assert!((explosion_damage(3.0, 0.0, 1.0, HARD) - 64.5).abs() < 1e-9);
        // Behind a wall: zero exposure, zero damage.
        assert_eq!(explosion_damage(3.0, 1.0, 0.0, HARD), 0.0);
        // Beyond radius 6: nothing.
        assert_eq!(explosion_damage(3.0, 6.0, 1.0, HARD), 0.0);
        // Charged creeper point-blank normal: 85.
        assert!((explosion_damage(6.0, 0.0, 1.0, NORMAL) - 85.0).abs() < 1e-9);
    }

    #[test]
    fn spider_daylight_and_leap() {
        let mut roll = Roll::new(1);
        assert!(spider_can_acquire(0.2));
        assert!(!spider_can_acquire(0.9));
        assert_eq!(cave_spider_poison_ticks(EASY), 0);
        assert_eq!(cave_spider_poison_ticks(HARD), 300);
        // Leap only 2..4 blocks, on ground.
        let mut leapt = false;
        for _ in 0..50 {
            if spider_leap(Vec3::new(0.0, 64.0, 0.0), Vec3::new(0.0, 0.0, 0.0), Vec3::new(3.0, 64.0, 0.0), true, &mut roll)
                .is_some()
            {
                leapt = true;
            }
        }
        assert!(leapt);
        assert!(spider_leap(Vec3::new(0.0, 64.0, 0.0), Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 64.0, 0.0), true, &mut roll)
            .is_none());
    }

    #[test]
    fn zombie_family_rules() {
        assert_eq!(villager_zombify_chance(EASY), 0.0);
        assert_eq!(villager_zombify_chance(HARD), 1.0);
        assert!(can_break_doors("zombie", HARD, false));
        assert!(!can_break_doors("zombie", NORMAL, false));
        assert!(can_break_doors("vindicator", NORMAL, true));
        assert!(!drowned_can_attack(true, false));
        assert!(drowned_can_attack(true, true));
    }

    #[test]
    fn witch_potion_choice() {
        let mut roll = Roll::new(3);
        assert_eq!(
            witch_potion(9.0, 20.0, false, false, false, false, &mut roll),
            "minecraft:slowness"
        );
        assert_eq!(
            witch_potion(5.0, 20.0, false, false, false, false, &mut roll),
            "minecraft:poison"
        );
        assert_eq!(
            witch_potion(5.0, 4.0, false, false, true, false, &mut roll),
            "minecraft:harming"
        );
        assert_eq!(
            witch_potion(5.0, 3.0, true, false, false, false, &mut roll),
            "minecraft:healing"
        );
    }

    #[test]
    fn blaze_volley_three_shots_then_rest() {
        let mut volley = BlazeVolley::default();
        let mut roll = Roll::new(9);
        let mut fireballs = 0;
        let mut charged = false;
        for _ in 0..300 {
            match volley.tick(
                Vec3::new(0.0, 64.0, 0.0),
                1.8,
                Vec3::new(10.0, 64.0, 0.0),
                1.8,
                true,
                48.0,
                &mut roll,
            ) {
                BlazeAction::ChargeStart => charged = true,
                BlazeAction::Fireball { .. } => fireballs += 1,
                _ => {}
            }
            if fireballs == 3 && charged {
                break;
            }
        }
        assert!(charged);
        assert_eq!(fireballs, 3);
    }

    #[test]
    fn ghast_warns_then_fires() {
        let mut ghast = GhastShoot::default();
        let mut warned = false;
        let mut fired = false;
        for _ in 0..25 {
            match ghast.tick(
                Vec3::new(0.0, 70.0, 0.0),
                4.0,
                0.0,
                Vec3::new(0.0, 64.0, 20.0),
                1.8,
                true,
            ) {
                GhastAction::Warn => warned = true,
                GhastAction::Fire { power, .. } => {
                    fired = true;
                    assert_eq!(power, 1);
                }
                _ => {}
            }
        }
        assert!(warned && fired);
        assert_eq!(ghast.charge, -40 + 5);
    }

    #[test]
    fn guardian_and_shulker_numbers() {
        assert_eq!(guardian_beam_ticks(false), 80);
        assert_eq!(guardian_beam_ticks(true), 60);
        assert_eq!(guardian_beam_magic(true, HARD), 5.0);
        // Peaceful/negative: no beam, so no magic portion.
        assert_eq!(guardian_beam_magic(false, PEACEFUL), 0.0);
        assert_eq!(guardian_beam_magic(true, PEACEFUL), 0.0);
        assert_eq!(guardian_beam_magic(true, -1), 0.0);
        assert!(!guardian_keeps_target(false, 4.0));
        assert!(guardian_keeps_target(true, 4.0));
        assert_eq!(shulker_armor(false), 20.0);
        assert_eq!(shulker_armor(true), 0.0);
    }

    #[test]
    fn evoker_fangs_patterns() {
        let ring = evoker_fangs(Vec3::new(0.0, 64.0, 0.0), Vec3::new(2.0, 64.0, 0.0));
        assert_eq!(ring.len(), 13);
        let line = evoker_fangs(Vec3::new(0.0, 64.0, 0.0), Vec3::new(10.0, 64.0, 0.0));
        assert_eq!(line.len(), 16);
        assert_eq!(line[15].3, 15);
    }

    #[test]
    fn ravager_stun_then_roar() {
        let mut r = RavagerState::default();
        r.stun_ticks = 2;
        assert!(r.immobile() && r.blind());
        assert!(!r.tick());
        assert!(r.tick()); // roar fires
        assert_eq!(r.roar_ticks, 20);
        assert!(!ravager_roar_hits("pillager"));
        assert!(ravager_roar_hits("player"));
    }

    #[test]
    fn phantom_and_cube() {
        let mut sweep = PhantomSweep::default();
        let mut roll = Roll::new(5);
        let mut swooped = false;
        for _ in 0..30 {
            if sweep.tick(&mut roll) {
                swooped = true;
            }
        }
        assert!(swooped);
        assert_eq!(cube_stats("slime", 4).0, 16.0);
        assert_eq!(cube_stats("magma_cube", 2).1, 4.0);
        assert!(cube_harmless("slime", 1));
        assert_eq!(cube_split_count(1, &mut roll), 0);
    }

    #[test]
    fn wither_charge_and_powered() {
        let mut charge = WitherCharge::default();
        assert!(charge.invulnerable());
        assert!((charge.health_fraction() - 1.0 / 3.0).abs() < 1e-9);
        let mut done = false;
        for _ in 0..220 {
            done = charge.tick();
        }
        assert!(done);
        assert!(wither_powered(150.0, 300.0));
        assert!(!wither_powered(151.0, 300.0));
        assert!(wither_shielded_from("skeleton"));
        assert!(!wither_shielded_from("player"));
        let v = wither_steer(Vec3::new(0.0, 64.0, 0.0), Vec3::new(0.0, 0.0, 0.0), Some(Vec3::new(10.0, 64.0, 0.0)), false);
        assert!(v[0] > 0.0 && v[1] > 0.0);
    }

    #[test]
    fn warden_anger_and_sonic() {
        assert_eq!(warden_anger_level(35), AngerLevel::Calm);
        assert_eq!(warden_anger_level(80), AngerLevel::Angry);
        assert_eq!(warden_anger_after(140, 35), 150);
        assert_eq!(warden_anger_decay(80, 200), 70);
        assert!(warden_sonic_in_range(Vec3::new(0.0, 64.0, 0.0), Vec3::new(10.0, 64.0, 0.0)));
        assert!(!warden_sonic_in_range(Vec3::new(0.0, 64.0, 0.0), Vec3::new(20.0, 64.0, 0.0)));
        let pts = warden_sonic_particles(Vec3::new(0.0, 64.0, 0.0), Vec3::new(10.0, 65.62, 0.0));
        assert!(pts.len() > 10);
    }

    #[test]
    fn dragon_phases_and_perch_chance() {
        assert!(DragonBrain::perch_chance(0) > DragonBrain::perch_chance(10));
        // Corrupt extremes saturate into the same clamp as
        // 0 / 10 crystals instead of overflowing.
        assert_eq!(DragonBrain::perch_chance(i32::MIN),
            DragonBrain::perch_chance(0));
        assert_eq!(DragonBrain::perch_chance(i32::MAX),
            DragonBrain::perch_chance(10));
        // A stored strafe count at the ceiling stays there
        // on a completed strafe instead of wrapping negative.
        let mut capped = DragonBrain {
            phase: DragonPhase::Strafing,
            phase_ticks: 0,
            strafes: i32::MAX,
        };
        assert_eq!(capped.tick(true, 10, false, true, 1.0,
            &mut Roll::new(11)), DragonPhase::Circling);
        assert_eq!(capped.strafes, i32::MAX);
        let mut brain = DragonBrain::default();
        let mut roll = Roll::new(11);
        // No crystals, low health: must land at the decision point.
        let mut phase = DragonPhase::Circling;
        for _ in 0..100 {
            phase = brain.tick(true, 0, false, false, 0.1, &mut roll);
        }
        assert_eq!(phase, DragonPhase::Landing);
        assert_eq!(brain.tick(true, 0, true, false, 0.1, &mut roll),
            DragonPhase::Sitting);
        assert_eq!(dragon_xp(true), 12000);
        assert_eq!(dragon_damage_scale(true, false), 1.0);
    }

    #[test]
    fn targeting_exceptions() {
        assert!(!hostile_can_target("iron_golem", "creeper"));
        assert!(!hostile_can_target("creeper", "goat"));
        assert!(hostile_can_target("guardian", "squid"));
        assert!(!hostile_can_target("guardian", "zombie"));
        assert!(!hostile_active_in_peaceful("zombie"));
        assert!(hostile_active_in_peaceful("wither"));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane_b {
    use super::*;
    #[test]
    fn horizon_difficulty_round_trip() {
        for d in [PEACEFUL, EASY, NORMAL, HARD] {
            assert_eq!(bedrock_difficulty(horizon_difficulty(d).unwrap()), d);
        }
        assert!(horizon_difficulty(4).is_none());
        assert!(horizon_difficulty(-1).is_none());
    }
}

// =====================================================================
// Piglin admire/barter: copied `horizon_gameplay::piglins` is the
// single owner in every build (pickup, hand-over `give_piglin`,
// admire finish/throw). The local pickup/inventory machine, the
// hand-admire gate and the finish/throw fallback cores
// (`piglin_finish_admiring`/`piglin_throw_target`/`piglin_throw`)
// were all deleted as duplicates; BH_NO_HORIZON_GAMEPLAY=1 no
// longer changes piglin behaviour. Only the Bedrock admire
// duration constant remains here, for the bridge callers that
// extend Horizon's 119t to Bedrock's 160t.
// =====================================================================

/// Ticks spent admiring a held item. Bedrock divergence: 8 s
/// (160t) in Bedrock 1.21.50, not Horizon/Java's 119t (~6 s) —
/// Bedrock values win in this file, so barter payout and the
/// seen-admire memory both run 160t here.
pub const PIGLIN_ADMIRE_TICKS: i32 = 160;

// =====================================================================
// Piglin aggro/flee, Creaking, Breeze — Bedrock 1.21.50 pure logic.
// Piglin pickup/admire/barter is vendored horizon_gameplay; this adds
// the hostility rules around it. Creaking (1.21.50 Garden Awakens)
// and breeze (trial chambers) had no section here before; entities.rs
// implements parts inline with the same numbers (breeze range 16 /
// cooldown 30, creaking leash 32 / resin cooldown 100) — these are
// the testable decision functions for the coordinator to wire to,
// not a second behaviour. Known entities.rs divergence flagged for
// that lane: its creaking damage table is [2, 3, 4], vanilla is
// 2.5 / 3 / 4.5 (see creaking_damage), and it makes breezes immune
// to every wind charge, vanilla only to other breezes' (see
// breeze_wind_charge_hurts).
// =====================================================================

// ---- Piglin hostility ------------------------------------------------

/// Provoked anger lasts 30 s; group aggravation reaches 16 blocks
/// (from the player for container/gold-block triggers, from the
/// damaged piglin for attack triggers; no-gold sight aggro is
/// ~15 blocks with line of sight — caller applies the geometry).
pub const PIGLIN_ANGER_TICKS: i32 = 600;
pub const PIGLIN_AGGRO_RADIUS: f64 = 16.0;
/// Outside the Nether (Overworld or End) a piglin/brute zombifies
/// after 15 s; the timer resets back in the Nether.
pub const PIGLIN_ZOMBIFY_TICKS: i32 = 300;

/// Only an adult regular piglin barters: babies keep the ingot,
/// brutes ignore gold entirely.
pub fn piglin_barters(short: &str, baby: bool) -> bool {
    short == "piglin" && !baby
}

/// Hostile to this player right now? Babies never are. A brute
/// always is (gold armour and gold distraction do not apply).
/// An adult piglin is hostile when provoked (anger timer running)
/// or the player wears no gold armour piece — but admiring a
/// loved item distracts it and pauses the attack.
pub fn piglin_hostile_to_player(
    short: &str,
    baby: bool,
    player_wears_gold_armor: bool,
    anger_ticks_left: i32,
    admiring: bool,
) -> bool {
    if short == "piglin_brute" {
        return true;
    }
    if short != "piglin" || baby || admiring {
        return false;
    }
    anger_ticks_left > 0 || !player_wears_gold_armor
}

/// Opening or breaking one of these containers provokes nearby
/// adult piglins even through gold armour (hoppers do not count).
pub fn piglin_container_provokes(name: &str) -> bool {
    matches!(
        name,
        "minecraft:chest"
            | "minecraft:trapped_chest"
            | "minecraft:ender_chest"
            | "minecraft:barrel"
            | "minecraft:shulker_box"
            | "minecraft:chest_minecart"
    ) || name
        .strip_prefix("minecraft:")
        .is_some_and(|n| n.ends_with("_shulker_box") || n.ends_with("_chest_boat"))
}

/// Breaking a gold-related block provokes nearby adult piglins
/// even through gold armour and invisibility.
pub fn piglin_gold_block_provokes(name: &str) -> bool {
    matches!(
        name,
        "minecraft:gold_ore"
            | "minecraft:deepslate_gold_ore"
            | "minecraft:nether_gold_ore"
            | "minecraft:gilded_blackstone"
            | "minecraft:gold_block"
            | "minecraft:raw_gold_block"
    )
}

/// Soul-fire repellents. Idle piglins flee them; a hostile piglin
/// loses that fear (but still flees zombified piglins/zoglins).
/// Brutes never retreat from any of it.
pub fn piglin_repellent_block(name: &str) -> bool {
    matches!(
        name,
        "minecraft:soul_fire"
            | "minecraft:soul_torch"
            | "minecraft:soul_lantern"
            | "minecraft:soul_campfire"
    )
}
pub fn piglin_flees_block(short: &str, hostile: bool, name: &str) -> bool {
    short == "piglin" && !hostile && piglin_repellent_block(name)
}
/// Mob fears: zombified piglins and zoglins always (even hostile);
/// babies additionally flee wither skeletons and withers, which
/// adults attack on sight instead. Brutes flee nothing.
pub fn piglin_flees_mob(short: &str, baby: bool, other: &str) -> bool {
    if short != "piglin" {
        return false;
    }
    match other {
        "zombified_piglin" | "zoglin" => true,
        "wither_skeleton" | "wither" => baby,
        _ => false,
    }
}
pub fn piglin_attacks_on_sight(short: &str, baby: bool, other: &str) -> bool {
    (short == "piglin_brute" || (short == "piglin" && !baby))
        && matches!(other, "wither_skeleton" | "wither")
}

/// Zombification due: piglin/brute outside the Nether for the
/// full 300 ticks (caller counts continuous ticks outside and
/// resets the count in the Nether).
pub fn piglin_zombify_due(short: &str, in_nether: bool, ticks_outside: i32) -> bool {
    matches!(short, "piglin" | "piglin_brute")
        && !in_nether
        && ticks_outside >= PIGLIN_ZOMBIFY_TICKS
}

// ---- Creaking --------------------------------------------------------

pub const CREAKING_MAX_HEALTH: f64 = 1.0;
pub const CREAKING_SPEED: f64 = 0.3;
/// Alert range: entering a survival/adventure player's view
/// within ~12 blocks alerts it (eyes brighten, activation sound).
pub const CREAKING_ALERT_RANGE: f64 = 12.0;
/// Heart leash: never willingly moves beyond 32 blocks of its
/// heart; pushed beyond, it dies/despawns and the heart respawns
/// a new one. Spawned within 16 horizontal / 8 vertical of it.
pub const CREAKING_LEASH_RANGE: f64 = 32.0;
pub const CREAKING_SPAWN_RANGE_XZ: f64 = 16.0;
pub const CREAKING_SPAWN_RANGE_Y: f64 = 8.0;
/// Resin: a player-caused hit on a heart-linked creaking grows
/// 2-3 resin clumps on pale oak logs near the heart, 5 s cooldown.
pub const CREAKING_RESIN_COOLDOWN_TICKS: i32 = 100;
pub const CREAKING_RESIN_CLUMPS: (i32, i32) = (2, 3);
/// Freeze cone: facing within 60 degrees (dot >= cos60 = 0.5)
/// with line of sight. FOV setting / third person do not matter;
/// invisibility does not help the player.
pub const CREAKING_VIEW_DOT: f64 = 0.5;
/// Illagers flee creakings within 8 blocks (ravagers do not;
/// illusioners are Java-only, absent in Bedrock 1.21.50).
pub const CREAKING_ILLAGER_FLEE_RANGE: f64 = 8.0;

/// Melee headbutt damage: base 3 with vanilla difficulty scaling
/// (easy 3/2+1 = 2.5, hard 3*1.5 = 4.5); peaceful none.
pub fn creaking_damage(difficulty: Difficulty) -> f64 {
    match difficulty {
        EASY => 2.5,
        NORMAL => 3.0,
        d if d >= HARD => 4.5,
        _ => 0.0,
    }
}

/// In the player's view cone with line of sight. `look_dot` is
/// the dot of the player's facing with the direction to the
/// creaking (both pitch and yaw count).
pub fn creaking_in_view(look_dot: f64, line_of_sight: bool) -> bool {
    // A dot product lives in [-1, 1]: a corrupt >1/+inf
    // reading must not read as "looking straight at it".
    line_of_sight && look_dot.is_finite()
        && (CREAKING_VIEW_DOT..=1.0).contains(&look_dot)
}

/// Alert trigger: a survival/adventure player sees it within
/// 12 blocks. A carved pumpkin does NOT prevent alerting.
pub fn creaking_alerts(
    player_dist: f64,
    survival_or_adventure: bool,
    in_view: bool,
) -> bool {
    survival_or_adventure && in_view && valid_dist(player_dist)
        && player_dist <= CREAKING_ALERT_RANGE
}

/// Frozen (immobile, cannot attack, cannot be pushed by player
/// attacks) while a survival/adventure player observes it —
/// unless that player wears a carved pumpkin.
pub fn creaking_frozen(
    survival_or_adventure: bool,
    in_view: bool,
    carved_pumpkin: bool,
) -> bool {
    survival_or_adventure && in_view && !carved_pumpkin
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreakingAction {
    /// Unalerted: wander aimlessly, eyes dim.
    Wander,
    /// Alerted and observed: completely immobile.
    Freeze,
    /// Alerted and unobserved: chase/attack the player.
    Chase,
    /// Last player left detection range / creative / spectator:
    /// back to unalerted (deactivation sound).
    Calm,
}

/// Alert state machine. Caller supplies, per tick: distance to
/// the nearest survival/adventure player (`None` = none in
/// detection range), whether any such player sees it in view
/// (alert input), and whether it is frozen by observation.
/// Detection range for staying alerted is the 32-block leash
/// scale; alerting itself needs the 12-block view trigger.
#[derive(Clone, Debug, Default)]
pub struct CreakingBrain {
    pub alerted: bool,
}
impl CreakingBrain {
    pub fn tick(
        &mut self,
        nearest_player_dist: Option<f64>,
        seen_in_view: bool,
        frozen: bool,
    ) -> CreakingAction {
        // Invalid distance reads as "no player", never as chase.
        let nearest_player_dist = nearest_player_dist.filter(|d| valid_dist(*d));
        match nearest_player_dist {
            None => {
                if self.alerted {
                    self.alerted = false;
                    return CreakingAction::Calm;
                }
                return CreakingAction::Wander;
            }
            Some(d) if d > CREAKING_LEASH_RANGE && self.alerted => {
                self.alerted = false;
                return CreakingAction::Calm;
            }
            Some(d) => {
                if !self.alerted && creaking_alerts(d, true, seen_in_view) {
                    self.alerted = true;
                }
            }
        }
        if !self.alerted {
            CreakingAction::Wander
        } else if frozen {
            CreakingAction::Freeze
        } else {
            CreakingAction::Chase
        }
    }
}

/// Heart-linked creakings are immune to all damage except void
/// and /kill; egg/command-spawned (unlinked) ones have 1 HP and
/// take damage normally, persist through the day, and use portals.
pub fn creaking_damageable(heart_linked: bool, void_or_kill_command: bool) -> bool {
    !heart_linked || void_or_kill_command
}

/// Resin clumps grow on a player-caused hit at night when the
/// per-heart cooldown is ready. Caller places 2-3 clumps on
/// pale oak logs within 2 blocks of the heart.
pub fn creaking_resin_due(
    heart_linked: bool,
    player_caused: bool,
    night: bool,
    cooldown_ready: bool,
) -> bool {
    heart_linked && player_caused && night && cooldown_ready
}

/// Heart-linked despawn: daytime (heart inactive, no thunder),
/// pushed beyond the 32-block leash, or the heart was broken
/// (twitch, then die). Unlinked creakings never despawn this way.
pub fn creaking_despawn(
    heart_linked: bool,
    heart_active: bool,
    dist_to_heart: f64,
    heart_broken: bool,
) -> bool {
    heart_linked
        && (heart_broken || !heart_active || dist_to_heart > CREAKING_LEASH_RANGE)
}

/// Comparator signal from a heart with a live creaking:
/// 15 - floor(distance/32 * 15), clamped 0..15.
pub fn creaking_heart_signal(dist_to_heart: f64) -> i32 {
    if !valid_dist(dist_to_heart)
        || dist_to_heart >= CREAKING_LEASH_RANGE
    {
        return 0;
    }
    (15 - (dist_to_heart / CREAKING_LEASH_RANGE * 15.0).floor() as i32).clamp(0, 15)
}

pub fn creaking_frightens(short: &str) -> bool {
    matches!(short, "pillager" | "evoker" | "evocation_illager" | "vindicator")
}

// ---- Breeze ----------------------------------------------------------

pub const BREEZE_MAX_HEALTH: f64 = 30.0;
/// Wind-charge attack range (blocks).
pub const BREEZE_ATTACK_RANGE: f64 = 16.0;
/// Bedrock cooldown between wind-charge attempts: 30 ticks
/// (Java is 32 — Bedrock value wins here).
pub const BREEZE_COOLDOWN_TICKS: i32 = 30;
/// Breeze-thrown burst power (knockback only, no block damage);
/// player-thrown wind charges burst at 1.2.
pub const BREEZE_BURST_POWER: f64 = 3.0;
pub const PLAYER_WIND_BURST_POWER: f64 = 1.2;
/// Leap caps: up to 15 horizontal / 5 vertical; in lava the
/// vertical cap collapses to 1. Immune to all fall damage.
/// Drops 1-2 breeze rods.
pub const BREEZE_LEAP_MAX_XZ: f64 = 15.0;
pub const BREEZE_LEAP_MAX_Y: f64 = 5.0;
pub const BREEZE_LEAP_MAX_Y_LAVA: f64 = 1.0;
pub const BREEZE_FALL_DAMAGE_IMMUNE: bool = true;
pub const BREEZE_ROD_DROP: (i32, i32) = (1, 2);

/// Direct-hit wind-charge damage (the burst itself only knocks
/// back): easy/normal 1, hard 1.5, peaceful none.
pub fn breeze_wind_charge_damage(difficulty: Difficulty) -> f64 {
    match difficulty {
        EASY | NORMAL => 1.0,
        d if d >= HARD => 1.5,
        _ => 0.0,
    }
}

/// Projectile deflection: every projectile that hits a breeze is
/// sent back at full speed except wind charges (which hurt it)
/// and splash/lingering potions + firework rockets, whose blast
/// radius cannot be deflected and affects it normally.
pub fn breeze_deflects(projectile: &str) -> bool {
    // Accept bare and `minecraft:`-prefixed names alike
    // (entities carries both: projectile kinds prefixed,
    // damage causes / shorts bare), like
    // `breeze_burst_interacts`; a bare "wind_charge" must
    // not read as deflectable. Empty is corrupt, not a
    // projectile to send back.
    let name = projectile
        .strip_prefix("minecraft:")
        .unwrap_or(projectile);
    !name.is_empty()
        && !matches!(
            name,
            "wind_charge"
                | "splash_potion"
                | "lingering_potion"
                | "firework_rocket"
        )
}

/// A breeze takes no damage from another breeze's wind charge,
/// but a player-thrown wind charge does hurt it.
pub fn breeze_wind_charge_hurts(thrown_by_breeze: bool) -> bool {
    !thrown_by_breeze
}

pub fn breeze_leap_max_y(in_lava: bool) -> f64 {
    if in_lava {
        BREEZE_LEAP_MAX_Y_LAVA
    } else {
        BREEZE_LEAP_MAX_Y
    }
}

/// Wind-burst block interaction (mobGriefing-gated): toggles
/// non-iron doors/trapdoors, buttons, levers and fence gates,
/// and extinguishes lit candles. Iron doors/trapdoors never move.
pub fn breeze_burst_interacts(block: &str, mob_griefing: bool) -> bool {
    if !mob_griefing {
        return false;
    }
    let name = block.strip_prefix("minecraft:").unwrap_or(block);
    if name.starts_with("iron_") {
        return false;
    }
    name == "lever"
        || name.ends_with("_button")
        || name.ends_with("_door")
        || name.ends_with("_trapdoor")
        || name.ends_with("_fence_gate")
        || name == "candle"
        || name.ends_with("_candle")
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_piglin_creaking_breeze {
    use super::*;

    #[test]
    fn piglin_hostility_gold_baby_brute_admire() {
        // No gold armour: hostile. Gold: neutral. Provoked: hostile anyway.
        assert!(piglin_hostile_to_player("piglin", false, false, 0, false));
        assert!(!piglin_hostile_to_player("piglin", false, true, 0, false));
        assert!(piglin_hostile_to_player("piglin", false, true, 600, false));
        // Admiring distracts even a provoked, gold-less encounter.
        assert!(!piglin_hostile_to_player("piglin", false, false, 600, true));
        // Babies never hostile; brutes always, gold or not.
        assert!(!piglin_hostile_to_player("piglin", true, false, 600, false));
        assert!(piglin_hostile_to_player("piglin_brute", false, true, 0, true));
        assert!(piglin_barters("piglin", false));
        assert!(!piglin_barters("piglin", true));
        assert!(!piglin_barters("piglin_brute", false));
        // Bedrock admire is 8 s.
        assert_eq!(PIGLIN_ADMIRE_TICKS, 160);
    }

    #[test]
    fn piglin_provocation_and_flee_rules() {
        assert!(piglin_container_provokes("minecraft:chest"));
        assert!(piglin_container_provokes("minecraft:ender_chest"));
        assert!(piglin_container_provokes("minecraft:red_shulker_box"));
        assert!(!piglin_container_provokes("minecraft:hopper"));
        assert!(piglin_gold_block_provokes("minecraft:nether_gold_ore"));
        assert!(piglin_gold_block_provokes("minecraft:gilded_blackstone"));
        assert!(!piglin_gold_block_provokes("minecraft:gold_ingot"));
        // Soul fire: idle flees, hostile does not, brute never.
        assert!(piglin_flees_block("piglin", false, "minecraft:soul_torch"));
        assert!(!piglin_flees_block("piglin", true, "minecraft:soul_torch"));
        assert!(!piglin_flees_block("piglin_brute", false, "minecraft:soul_fire"));
        // Zombified/zoglin fear survives hostility; baby-only wither fear.
        assert!(piglin_flees_mob("piglin", false, "zombified_piglin"));
        assert!(piglin_flees_mob("piglin", true, "wither_skeleton"));
        assert!(!piglin_flees_mob("piglin", false, "wither_skeleton"));
        assert!(piglin_attacks_on_sight("piglin", false, "wither_skeleton"));
        assert!(piglin_attacks_on_sight("piglin_brute", false, "wither"));
        assert!(!piglin_flees_mob("piglin_brute", false, "zoglin"));
        // Zombify: 300 ticks outside the Nether, piglin and brute.
        assert!(!piglin_zombify_due("piglin", false, 299));
        assert!(piglin_zombify_due("piglin", false, 300));
        assert!(piglin_zombify_due("piglin_brute", false, 300));
        assert!(!piglin_zombify_due("piglin", true, 10_000));
    }

    #[test]
    fn creaking_alert_freeze_chase_calm() {
        let mut brain = CreakingBrain::default();
        // Unseen at 20 blocks: wanders, not hostile yet.
        assert_eq!(brain.tick(Some(20.0), false, false), CreakingAction::Wander);
        // Seen within 12: alerts and freezes while observed.
        assert_eq!(brain.tick(Some(10.0), true, true), CreakingAction::Freeze);
        assert!(brain.alerted);
        // Look away: it chases. Look back: freezes again.
        assert_eq!(brain.tick(Some(10.0), false, false), CreakingAction::Chase);
        assert_eq!(brain.tick(Some(10.0), true, true), CreakingAction::Freeze);
        // Player leaves: calms down, then wanders.
        assert_eq!(brain.tick(None, false, false), CreakingAction::Calm);
        assert_eq!(brain.tick(None, false, false), CreakingAction::Wander);
        // View cone: 60 degrees is dot 0.5; walls break it.
        assert!(creaking_in_view(0.5, true));
        assert!(!creaking_in_view(0.49, true));
        assert!(!creaking_in_view(1.0, false));
        // Pumpkin: still alerts, but does not freeze.
        assert!(creaking_alerts(10.0, true, true));
        assert!(!creaking_alerts(13.0, true, true));
        assert!(!creaking_alerts(10.0, false, true)); // creative/spectator
        assert!(creaking_frozen(true, true, false));
        assert!(!creaking_frozen(true, true, true));
    }

    #[test]
    fn creaking_heart_rules() {
        assert_eq!(creaking_damage(EASY), 2.5);
        assert_eq!(creaking_damage(NORMAL), 3.0);
        assert_eq!(creaking_damage(HARD), 4.5);
        assert_eq!(creaking_damage(PEACEFUL), 0.0);
        // Linked: immune except void/kill. Unlinked: 1 HP, damageable.
        assert!(!creaking_damageable(true, false));
        assert!(creaking_damageable(true, true));
        assert!(creaking_damageable(false, false));
        assert!(creaking_resin_due(true, true, true, true));
        assert!(!creaking_resin_due(true, true, false, true)); // daytime
        assert!(!creaking_resin_due(true, false, true, true)); // not player-caused
        assert!(!creaking_resin_due(true, true, true, false)); // cooldown
        // Despawn: dawn, leash break, heart broken; unlinked never.
        assert!(creaking_despawn(true, false, 5.0, false));
        assert!(creaking_despawn(true, true, 32.1, false));
        assert!(!creaking_despawn(true, true, 32.0, false));
        assert!(creaking_despawn(true, true, 5.0, true));
        assert!(!creaking_despawn(false, false, 100.0, true));
        // Comparator: 15 at the heart, 0 at the leash edge.
        assert_eq!(creaking_heart_signal(0.0), 15);
        assert_eq!(creaking_heart_signal(32.0), 0);
        assert_eq!(creaking_heart_signal(16.0), 8);
        assert!(creaking_frightens("vindicator"));
        assert!(!creaking_frightens("ravager"));
        assert!(!creaking_frightens("illusioner")); // Java-only
    }

    #[test]
    fn breeze_bedrock_cadence_and_deflection() {
        assert_eq!(breeze_wind_charge_damage(EASY), 1.0);
        assert_eq!(breeze_wind_charge_damage(NORMAL), 1.0);
        assert_eq!(breeze_wind_charge_damage(HARD), 1.5);
        assert_eq!(BREEZE_COOLDOWN_TICKS, 30); // Bedrock, Java is 32
        // Live decision: out of 16 / exactly 16 holds fire,
        // inside fires and cools down exactly 30t (Bedrock).
        assert!(!breeze_tick_decision(NORMAL, 20.0, true, 0).fire_wind_charge);
        assert!(!breeze_tick_decision(NORMAL, 16.0, true, 0).fire_wind_charge);
        let d = breeze_tick_decision(NORMAL, 15.9, true, 0);
        assert!(d.fire_wind_charge && d.next_shoot_cooldown == 30);
        assert!(!breeze_tick_decision(NORMAL, 10.0, true, 29).fire_wind_charge);
        assert!(!breeze_tick_decision(NORMAL, 10.0, false, 0).fire_wind_charge);
        // Deflection exceptions: wind charge, splash/lingering, fireworks.
        assert!(breeze_deflects("minecraft:arrow"));
        assert!(breeze_deflects("minecraft:trident"));
        assert!(breeze_deflects("minecraft:snowball"));
        assert!(!breeze_deflects("minecraft:wind_charge"));
        assert!(!breeze_deflects("minecraft:splash_potion"));
        assert!(!breeze_deflects("minecraft:firework_rocket"));
        // Own-kind charges do not hurt it; player-thrown do.
        assert!(!breeze_wind_charge_hurts(true));
        assert!(breeze_wind_charge_hurts(false));
        assert_eq!(breeze_leap_max_y(false), 5.0);
        assert_eq!(breeze_leap_max_y(true), 1.0);
        // Burst toggles non-iron interactables, griefing-gated.
        assert!(breeze_burst_interacts("minecraft:oak_door", true));
        assert!(breeze_burst_interacts("minecraft:lever", true));
        assert!(breeze_burst_interacts("minecraft:stone_button", true));
        assert!(breeze_burst_interacts("minecraft:red_candle", true));
        assert!(!breeze_burst_interacts("minecraft:iron_door", true));
        assert!(!breeze_burst_interacts("minecraft:iron_trapdoor", true));
        assert!(!breeze_burst_interacts("minecraft:oak_door", false));
    }
}

// =====================================================================
// ADOPTED decision cores (adopted by entities.rs; see the file
// header for the exact live symbol list and unconsumed fields).
//
// Shape contract: every core is stateless and pure. Inputs are
// values entities.rs already computes at the branch (tdist,
// line_of_sight result, e.charge, e.shoot_cooldown, e.brain.anger,
// e.age, ctx.difficulty, e.rng rolls passed in as plain numbers).
// Outputs are the next values of those same fields plus an action
// enum; entities keeps owning events/packets/projectiles/movement
// realisation. Behaviour deltas vs the old inline code are called
// out per core; where the inline value already matched vanilla it
// is preserved exactly so adoption is not a stealth balance change.
// =====================================================================

/// Shared movement-band verdict for ranged/witch cores; entities
/// maps it to its existing `move_toward`/`safe_away`/`Desired`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BandMove {
    Approach,
    BackOff,
    Strafe,
    Hold,
}

// ---- Skeleton family -------------------------------------------------
// Vanilla (RangedBowAttackGoal / BowGoal above): draw 20t while
// seen + cooldown<=0, shot, then attack_time = the attack
// interval — the wait AFTER the shot, before the next draw:
// skeleton/stray 40 (20 hard), bogged 70 (50 hard); shot-to-shot
// is therefore interval + 20t draw = 60t on normal (the shot
// leaves the tick after charge reaches 20, as in BowGoal). Strafe 4..12, approach >12,
// back off <4 only when not drawing.
// Vanilla delta vs the old inline code (adopted in entities):
// inline set shoot_cooldown 20 (0 hard) and gave bogged the
// skeleton values; this core assigns the full vanilla interval
// (bogged 70/50). Do NOT subtract the draw: skeleton_attack_
// interval is already the post-shot wait (see its doc and
// BowGoal::tick `attack_time = interval_min`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkeletonAction {
    /// Cooling down, out of range, peaceful, or hidden past
    /// the cancel cap / before any draw started: bow lowered.
    LowerBow,
    /// Drawing (seen, or hidden mid-draw within the vanilla
    /// 60t cancel window); `next_charge` is the new e.charge.
    Drawing,
    /// Release now; entities spawns the arrow (skeleton_arrow /
    /// mob_shoot) and the shoot sound, sets fields from decision.
    Shoot,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkeletonDecision {
    pub action: SkeletonAction,
    /// Assign to `e.charge` (0 unless Drawing).
    pub next_charge: i32,
    /// Assign to `e.shoot_cooldown` only on Shoot; else unchanged
    /// (tick_one_mob already decrements it once per tick).
    pub next_shoot_cooldown: i64,
    pub movement: BandMove,
    /// Metadata dirty needed (draw pose on/off) this tick.
    pub pose_dirty: bool,
    /// Arrow damage by difficulty (inline table 2/3/4).
    pub arrow_damage: f64,
    /// Tipped effect, `minecraft:`-prefixed as in
    /// skeleton_arrow_effect (stray slowness 600 / bogged poison
    /// 100); entities strips the prefix for its effect table.
    pub effect: Option<(&'static str, i32)>,
}

/// One tick of the skeleton/stray/bogged/illusioner bow branch.
/// `charge`/`shoot_cooldown` are `e.charge`/`e.shoot_cooldown`
/// BEFORE this tick; `sees` is entities' eye-to-chest LOS already
/// gated by `tdist < SKELETON_BOW_RADIUS` (15).
pub fn skeleton_tick_decision(
    short: &str,
    difficulty: Difficulty,
    tdist: f64,
    sees: bool,
    charge: i32,
    shoot_cooldown: i64,
) -> SkeletonDecision {
    let charge = charge.max(0);
    // Horizon BowAttack movement (undead.rs): strafe only
    // while `d <= radius^2 && see_time >= 20`; otherwise
    // `nav_move_to_entity` (Approach). This stateless core
    // has no see_time, but an unseen tick proves
    // see_time <= 0 < 20, so unseen must Approach, never
    // strafe/back off around a target it cannot see (the
    // old band strafed blind in 4..12 and backed off blind
    // inside 4). Seen ticks keep the live Bedrock band
    // (strafe 4..12, approach >12 — entities' side-only
    // strafe has no forward component, so strafing at
    // 12..15 would never close; back off <4 not drawing).
    // Peaceful keeps the old band: no hunt is started here
    // and entities' target gate owns peaceful despawn.
    let movement = if !valid_dist(tdist) || tdist > 12.0
        || (!sees && difficulty > PEACEFUL)
    {
        BandMove::Approach
    } else if tdist < 4.0 && charge == 0 {
        BandMove::BackOff
    } else {
        BandMove::Strafe
    };
    let base = SkeletonDecision {
        action: SkeletonAction::LowerBow,
        next_charge: 0,
        next_shoot_cooldown: shoot_cooldown,
        movement,
        pose_dirty: charge > 0,
        arrow_damage: skeleton_arrow_damage(difficulty),
        effect: skeleton_arrow_effect(short),
    };
    // Range/peaceful/cooldown are re-gated here, not only by the
    // caller's `sees`: a stale target must not draw/shoot from
    // beyond the bow radius or in peaceful (arrow_damage is
    // already 0 there).
    if shoot_cooldown > 0 || !valid_dist(tdist)
        || tdist >= SKELETON_BOW_RADIUS || difficulty <= PEACEFUL
    {
        return base;
    }
    if !sees {
        // Vanilla/BowGoal hidden draw: losing sight mid-draw does
        // NOT lower the bow — using-item keeps counting and the
        // shot releases on re-sight once pull >= 20; only >60
        // consecutive hidden ticks cancel. The stateless charge
        // is exactly that using-item count (a seen tick at
        // charge >= 20 shoots, so charge > 20 is only reachable
        // hidden), so holding/incrementing it here reproduces
        // BowGoal without a see_time input, bounded by the
        // draw+hidden-cancel cap: a draw lost at full pull
        // cancels on hidden tick 61 exactly like vanilla, one
        // lost earlier cancels by hidden tick 80 at the latest
        // (exact 60 needs entities to supply see_time or adopt
        // the BowGoal machine — owed, see header). Never START
        // a draw blind (stricter than vanilla, preserved), and
        // never shoot blind.
        if charge == 0
            || charge >= BOW_DRAW_TICKS + BOW_HIDDEN_CANCEL_TICKS
        {
            return base; // LowerBow; pose_dirty iff was drawing
        }
        return SkeletonDecision {
            action: SkeletonAction::Drawing,
            next_charge: charge.saturating_add(1),
            pose_dirty: false,
            ..base
        };
    }
    // Vanilla/BowGoal timing: the draw starts at charge 1 and
    // the shot leaves on the tick AFTER charge reaches 20
    // (ticksUsingItem >= 20), so a fresh draw shoots on tick 21
    // and, with entities decrementing shoot_cooldown before
    // this decision, shot-to-shot is interval + 20 = 60t on
    // normal. Shooting at next_charge >= 20 made it 59t.
    let next_charge = charge.saturating_add(1);
    if charge >= BOW_DRAW_TICKS {
        // Vanilla post-shot wait = the full attack interval
        // (skeleton 40/20, bogged 70/50 by difficulty); the 20t
        // draw comes after it, it is not part of the interval.
        let rest = skeleton_attack_interval(short, difficulty) as i64;
        SkeletonDecision {
            action: SkeletonAction::Shoot,
            next_charge: 0,
            next_shoot_cooldown: rest,
            pose_dirty: true,
            ..base
        }
    } else {
        SkeletonDecision {
            action: SkeletonAction::Drawing,
            next_charge,
            pose_dirty: next_charge == 1,
            ..base
        }
    }
}

// ---- Spider / cave spider -------------------------------------------
// Pre-adoption inline: daylight+sky-exposed = neutral acquire;
// leap tdist 2..5, on ground, p=0.05, velocity 0.5 toward + 0.4 up
// (~L8717); climb vy=0.2 on horizontal block (mob_physics ~L9062).
// Preserved; spider_leap above is the Horizon 0.4/2..4 variant if
// entities ever wants it instead — this core keeps live values.
// Live via entities: spider_tick_decision + climb + acquire +
// spider_gives_up (daylight give-up, wired).

/// Acquire gate replacing `daylight_neutral`: spiders only take a
/// NEW target at night or under cover; an existing target is kept
/// (vanilla bright-light give-up is `spider_gives_up`, also
/// wired in entities).
pub fn spider_can_acquire_now(is_day: bool, sky_exposed: bool) -> bool {
    !(is_day && sky_exposed)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpiderDecision {
    /// Leap velocity to assign to `e.velocity`, if leaping.
    /// (Cave-spider poison is applied via the
    /// `cave_spider_poison_ticks` leaf on melee hit, and via
    /// `spider_full_decision` in the production API.)
    pub leap_velocity: Option<Vec3>,
}

/// `roll01` is `e.rng` uniform [0,1) supplied by entities (only
/// consumed when the leap gate is otherwise open, matching the
/// inline short-circuit order).
pub fn spider_tick_decision(
    _short: &str,
    _difficulty: Difficulty,
    pos: Vec3,
    target: Vec3,
    tdist: f64,
    on_ground: bool,
    roll01: f64,
) -> SpiderDecision {
    let leap_velocity = if valid_dist(tdist) && tdist > 2.0 && tdist < 5.0
        && on_ground && roll_below(roll01, 0.05)
        && pos.is_finite() && target.is_finite()
    {
        let (dx, dz) = (target[0] - pos[0], target[2] - pos[2]);
        let norm = (dx * dx + dz * dz).sqrt().max(1e-9);
        // Finite endpoints can still overflow the delta
        // (opposite extremes: dx = inf, norm = inf,
        // inf/inf = NaN) when `tdist` is stale; entities
        // assigns this straight to `e.velocity`, so fail
        // closed like `spider_leap` instead of handing it
        // a NaN velocity.
        let leap = Vec3::new(dx / norm * 0.5, 0.4, dz / norm * 0.5);
        leap.is_finite().then_some(leap)
    } else {
        None
    };
    SpiderDecision { leap_velocity }
}

/// Wall-climb verdict for mob_physics: blocked horizontally ->
/// climb at vy 0.2 (entities also nudges pos y +0.2, clears
/// on_ground; that stays inline, it is physics not decision).
pub fn spider_climb_decision(short: &str, blocked_horizontal: bool) -> Option<f64> {
    if blocked_horizontal && matches!(short, "spider" | "cave_spider") {
        Some(0.2)
    } else {
        None
    }
}

// ---- Witch -----------------------------------------------------------
// Pre-adoption inline: fire-resistance drink p=0.05 while burning,
// heal +6 p=0.01 below half health, throw at tdist<12 + LOS every
// 60t (poison 400 if target hp>14, slowness 300 beyond 8, weakness
// 600 p=0.5, else instant_damage), back off <6, approach >11.
// Preserved exactly; witch_potion/witch_drink above are the fuller
// Horizon choice tables, adoption-ready via `witch_full_decision`.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WitchDecision {
    /// Extinguish + drink event (ActorEvent 29) this tick.
    pub drink_fire_resistance: bool,
    /// Heal amount to apply (0 = no drink); entities sets held
    /// splash_potion + metadata dirty as today.
    pub drink_heal: f64,
    /// Throw now; entities mob_shoots splash_potion + ActorEvent 30.
    pub throw_potion: bool,
    /// (effect, amplifier, ticks) for the thrown potion.
    pub throw_effect: Option<(&'static str, i32, i32)>,
    /// Assign to `e.shoot_cooldown` only when throw_potion.
    pub next_shoot_cooldown: i64,
    pub movement: BandMove,
}

/// Rolls are entities' `e.rng` uniforms, consumed in inline order:
/// fire roll only if burning, heal roll only if below half,
/// weakness roll only if the throw reaches that arm. Pass 1.0 for
/// a roll that would not be consumed.
#[allow(clippy::too_many_arguments)]
pub fn witch_tick_decision(
    tdist: f64,
    sees: bool,
    shoot_cooldown: i64,
    health: f64,
    max_health: f64,
    fire_ticks: i64,
    target_is_player: bool,
    target_health: Option<f64>,
    fire_roll: f64,
    heal_roll: f64,
    weakness_roll: f64,
) -> WitchDecision {
    // Only while alive: this core had no health gate on the
    // throw or the fire drink, and drink_heal only required
    // health below half -- so on its death tick a witch
    // (health <= 0, or corrupt NaN/inf) still threw a potion
    // and drank +6 heal, which entities applies as a heal
    // and can resurrect the corpse before death handling.
    // Same alive gate as `wither_tick_decision`; movement
    // stays ungated (entities owns corpse despawn) and a
    // living witch is bit-identical.
    let alive = health.is_finite() && health > 0.0;
    let throw_potion = alive && valid_dist(tdist) && tdist < 12.0
        && shoot_cooldown <= 0 && sees;
    let throw_effect = if !throw_potion {
        None
    } else if target_is_player && target_health.unwrap_or(0.0) > 14.0 {
        Some(("poison", 0, 400))
    } else if tdist > 8.0 {
        Some(("slowness", 0, 300))
    } else if roll_below(weakness_roll, 0.5) {
        Some(("weakness", 0, 600))
    } else {
        Some(("instant_damage", 0, 1))
    };
    WitchDecision {
        drink_fire_resistance: alive && fire_ticks > 0
            && roll_below(fire_roll, 0.05),
        drink_heal: if alive && max_health.is_finite() && max_health > 0.0
            && health < max_health * 0.5
            && roll_below(heal_roll, 0.01)
        {
            6.0
        } else {
            0.0
        },
        throw_potion,
        throw_effect,
        next_shoot_cooldown: if throw_potion {
            WITCH_INTERVAL as i64
        } else {
            shoot_cooldown
        },
        movement: if !valid_dist(tdist) || tdist > 11.0 {
            BandMove::Approach
        } else if tdist < 6.0 {
            BandMove::BackOff
        } else {
            BandMove::Hold
        },
    }
}

/// Species-tick potion-away gate (~L6554): clear held splash
/// potion once the throw/drink cooldown has mostly run down.
pub fn witch_put_potion_away(held: Option<&str>, shoot_cooldown: i64) -> bool {
    held == Some("minecraft:splash_potion") && shoot_cooldown < 30
}

// ---- Guardian / elder guardian ---------------------------------------
// Pre-adoption inline: charge++ while tdist<16 + LOS, beam at
// charge>=60 for BOTH kinds, damage guardian 4/6/9 elder 5/8/12,
// approach >12 else hold vy=0. Delta: vanilla beam charge is
// guardian 80t / elder 60t (guardian_beam_ticks) — inline fires
// the normal guardian 20t early; this core fixes that one value,
// everything else preserved. Elder curse pulse (~L6471) already
// matches ELDER_CURSE_*; elder_curse_due just names the gate.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuardianDecision {
    /// Assign to `e.charge`.
    pub next_charge: i32,
    /// Beam damage to deal this tick (None = still charging);
    /// entities emits PlayerDamage/MobDamage kb 0.2 as today.
    pub beam_damage: Option<f64>,
    /// Magic portion of beam_damage (guardian_beam_magic),
    /// split out by entities as an armor-bypassing hit.
    /// Nonzero only on the fire tick (`beam_damage` is
    /// `Some`): charging, peaceful, and dropped-target ticks
    /// all report 0, so reading this field alone can never
    /// deal damage the beam itself did not.
    pub beam_magic: f64,
    /// False = drop target (normal guardian, target inside 3;
    /// entities clears the target and backs off). The core
    /// agrees with the drop: no charge accrues and no beam
    /// fires on a tick this is false.
    pub keeps_target: bool,
    pub movement: BandMove,
}

pub fn guardian_tick_decision(
    elder: bool,
    difficulty: Difficulty,
    tdist: f64,
    sees: bool,
    charge: i32,
) -> GuardianDecision {
    // Peaceful/negative difficulty deals no beam damage (the old
    // catch-all arms silently gave peaceful the HARD table).
    let total = match (elder, difficulty) {
        (_, d) if d <= PEACEFUL => 0.0,
        (true, EASY) => 5.0,
        (true, NORMAL) => 8.0,
        (true, _) => 12.0,
        (false, EASY) => 4.0,
        (false, NORMAL) => 6.0,
        (false, _) => 9.0,
    };
    // Validate before squaring: a corrupt negative distance
    // squares to a plausible dist2 (-10 -> 100 > 9), so the
    // guardian kept a target at an impossible distance even
    // though the beam gate below already failed closed.
    let keeps_target = valid_dist(tdist)
        && guardian_keeps_target(elder, tdist * tdist);
    // A dropped target (normal guardian, target inside 3) ends
    // the beam: charge does not accrue and a full charge does
    // not fire point-blank on the same tick the caller is told
    // to drop the target.
    let (next_charge, beam_damage) = if keeps_target
        && valid_dist(tdist) && tdist < 16.0
        && sees && difficulty > PEACEFUL
    {
        let c = charge.max(0).saturating_add(1);
        if c >= guardian_beam_ticks(elder) {
            (0, Some(total))
        } else {
            (c, None)
        }
    } else {
        (0, None)
    };
    GuardianDecision {
        next_charge,
        beam_damage,
        // Portion of this tick's beam only (see the field doc).
        beam_magic: if beam_damage.is_some() {
            guardian_beam_magic(elder, difficulty)
        } else {
            0.0
        },
        keeps_target,
        movement: if !valid_dist(tdist) || tdist > 12.0 {
            BandMove::Approach
        } else {
            BandMove::Hold
        },
    }
}

/// Elder curse pulse gate: every 1200t, phase-spread by runtime
/// id, never at tick 0 (inline ~L6471). Radius/duration/amplifier
/// are ELDER_CURSE_RADIUS/TICKS/AMPLIFIER above.
pub fn elder_curse_due(now: u64, runtime_id: i64) -> bool {
    now > 0
        && now % ELDER_CURSE_INTERVAL as u64
            == runtime_id.rem_euclid(ELDER_CURSE_INTERVAL as i64) as u64
}

// ---- Shulker ----------------------------------------------------------
// Pre-adoption inline: fire at tdist<16 + LOS, cooldown
// randint(40,60), bullet 0.5 speed / 4 damage, always Hold.
// Delta: vanilla cadence is first shot 20t after acquiring then
// 20+(0..10)*10 and target kept to 20 blocks;
// this core encodes vanilla, so adoption changes cadence/range
// deliberately — flagged, not stealth. Peek/armor/teleport
// helpers above are wired through `hostile_damage_decision`.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShulkerDecision {
    pub fire_bullet: bool,
    /// Assign to `e.shoot_cooldown` only when fire_bullet.
    pub next_shoot_cooldown: i64,
    /// Shell open (armor 0) while it has a target in range
    /// (line of sight gates the bullet, not the peek).
    /// Entities stores this per mob (`shulker_peek_open`,
    /// cleared targetless/peaceful) and feeds it to the
    /// shell-peek metadata and `shulker_armor`. Movement
    /// is not carried: entities holds shulkers in place.
    pub peek_open: bool,
}

/// `roll_int_0_10` is entities' `e.rng` int in [0,10), consumed
/// only on a fire tick. Initial acquisition: entities sets
/// shoot_cooldown=20 when the target is first acquired (vanilla
/// first-shot delay); with cooldown already <=0 it fires at once,
/// matching today's inline behaviour for a fresh shulker.
pub fn shulker_tick_decision(
    tdist: f64,
    sees: bool,
    shoot_cooldown: i64,
    roll_int_0_10: i32,
) -> ShulkerDecision {
    let in_range = valid_dist(tdist) && tdist < 20.0;
    let fire_bullet = in_range && sees && shoot_cooldown <= 0;
    ShulkerDecision {
        fire_bullet,
        next_shoot_cooldown: if fire_bullet {
            20 + roll_int_0_10.clamp(0, 9) as i64 * 10
        } else {
            shoot_cooldown
        },
        peek_open: in_range,
    }
}

// ---- Wither -----------------------------------------------------------
// Inline before adoption: skull via the shared Ranged branch (~L8255):
// range 24, no draw, cooldown 20, fireball 8 dmg / 1.2 speed,
// approach >23, strafe inside. Delta: vanilla main-head cadence
// 40t / radius 20 (WITHER_SKULL_*); core encodes vanilla cadence
// and range, flagged. Spawn charge/regen/powered have no inline
// equivalent in mob_ai_inner (charge is spawn-side); the core
// surfaces regen/skull from e.age/health in the same branch.
// Spawn charge itself is NOT surfaced here: entities floors
// age at the charge length, so charge fields could never fire
// live — they were deleted; the production path is
// `HostileMachine::WitherCharge` (state, not age).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WitherDecision {
    /// (Spawn charge: `HostileMachine::WitherCharge`, not
    /// this core. Powered arrow-immunity: `wither_arrow_immune`
    /// leaf, live in the damage path.)
    pub fire_skull: bool,
    /// Assign to `e.shoot_cooldown` only when fire_skull.
    pub next_shoot_cooldown: i64,
    /// Blue dangerous skull (0.1%); roll consumed only on fire.
    /// OWED: entities fires a generic fireball either way;
    /// adoption spawns the blue skull variant (breaks blocks
    /// it passes, wither effect) when this is true.
    pub dangerous_skull: bool,
    /// +1 health regen due this tick (every 20t, not charging).
    pub regen_due: bool,
    pub movement: BandMove,
}

pub fn wither_tick_decision(
    age: u64,
    health: f64,
    max_health: f64,
    tdist: f64,
    sees: bool,
    shoot_cooldown: i64,
    dangerous_roll: f64,
) -> WitherDecision {
    let charging = age < WITHER_CHARGE_TICKS as u64;
    // Only while alive: `health` used to gate regen alone, so
    // a dead (health <= 0) or corrupt-health (NaN/inf) wither
    // still fired skulls on its death ticks. Same alive gate
    // as `wither_powered`/`shulker_teleport_chance`; an alive
    // wither is bit-identical (max_health still only bounds
    // regen below).
    let alive = health.is_finite() && health > 0.0;
    let fire_skull = alive && !charging
        && valid_dist(tdist) && tdist < WITHER_SKULL_RADIUS
        && sees
        && shoot_cooldown <= 0;
    WitherDecision {
        fire_skull,
        next_shoot_cooldown: if fire_skull {
            WITHER_SKULL_INTERVAL as i64
        } else {
            shoot_cooldown
        },
        dangerous_skull: fire_skull && roll_below(dangerous_roll, 0.001),
        // `age > charge`, not `>=`: entities floors age at
        // WITHER_CHARGE_TICKS while spawn-charge is unwired, so a
        // young wither presents age == 220 every tick and
        // 220 % 20 == 0 would regen EVERY tick. Excluding the
        // exact charge tick also matches the machine's
        // charge-complete full heal making regen moot that tick.
        regen_due: alive
            && age > WITHER_CHARGE_TICKS as u64
            && age % WITHER_REGEN_INTERVAL as u64 == 0
            && max_health.is_finite()
            && health < max_health,
        movement: if !valid_dist(tdist) || tdist > WITHER_SKULL_RADIUS - 1.0 {
            BandMove::Approach
        } else {
            BandMove::Strafe
        },
    }
}

// ---- Warden -----------------------------------------------------------
// Live split: entities owns anger decay 1/20t + drop target
// below 80 (warden_anger_decay leaf); this core is sonic-only.
// sonic at 4<tdist<16 + LOS, cooldown 100, damage 10, kb 0.6
// (~L8595), investigate walk when targetless + anger>0 (~L6586).
// Preserved exactly (100 = vanilla 60t boom + 40t cooldown
// collapsed into one cooldown, as inline does).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WardenDecision {
    /// Sonic only. No anger field by design: entities'
    /// `e.brain.anger` is the single owner (mutated only by
    /// `warden_anger_after`/`warden_anger_decay`, which also
    /// own hostility/target-drop); an echoed next_anger here
    /// invited dual ownership and was deleted.
    pub sonic_boom: bool,
    /// Assign to `e.shoot_cooldown` only when sonic_boom.
    pub next_shoot_cooldown: i64,
    pub sonic_damage: f64,
}

/// `anger` must already include this tick's decay: entities
/// applies `warden_anger_decay` earlier in the same tick
/// (`now % 20 == 0` phase), so this core must NOT decay again
/// (that double-decayed once per second). `_now` is retained
/// only for call-site signature compatibility.
pub fn warden_tick_decision(
    _now: u64,
    anger: i32,
    tdist: f64,
    sees: bool,
    shoot_cooldown: i64,
) -> WardenDecision {
    let anger = anger.clamp(0, WARDEN_MAX_ANGER);
    // Sonic only while actually hostile: a stale target with
    // anger already decayed below 80 must not boom.
    let sonic_boom = anger >= WARDEN_ANGRY_AT
        && tdist > 4.0 && tdist < 16.0 && sees
        && shoot_cooldown <= 0;
    WardenDecision {
        sonic_boom,
        next_shoot_cooldown: if sonic_boom {
            (WARDEN_SONIC_DURATION + WARDEN_SONIC_COOLDOWN) as i64
        } else {
            shoot_cooldown
        },
        sonic_damage: WARDEN_SONIC_DAMAGE,
    }
}

/// Investigate gate (species tick ~L6586): targetless, some anger,
/// sensed spot more than 2 blocks away horizontally -> walk there
/// at 0.9 speed. Entities supplies the brain memory position.
pub fn warden_investigate(
    has_target: bool,
    anger: i32,
    pos: Vec3,
    sensed: Option<Vec3>,
) -> Option<Vec3> {
    if has_target || anger <= 0 {
        return None;
    }
    sensed.filter(|ip| {
        // `horiz_dist` never looks at y, so a corrupt sensed
        // spot with NaN/inf height passed the >2 gate and was
        // handed back as the walk target. Require the whole
        // spot finite; a finite spot is returned unchanged
        // even if the warden's own y is corrupt (recovery).
        if !ip.is_finite() {
            return false;
        }
        let d = horiz_dist(pos, *ip);
        d.is_finite() && d > 2.0
    })
}

// ---- Ender dragon ------------------------------------------------------
// Live core preserves the old inline cycle: age++ then 1200t —
// circle radius 40 at y~84 for 800t, perch point (0.5,66,0.5) to
// 1000t, exit point (40,84,0) after; position lerps 2%/tick to
// the target, yaw from circle angle, MobMoved every tick.
// Preserved bit-for-bit; DragonBrain above is the fuller phase
// machine, adoption-ready via `HostileMachine` (wave2), NOT this
// adoption — adopting it replaces this age cycle.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragonFlight {
    Circling,
    Perching,
    Leaving,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragonDecision {
    /// OWED: entities assigns next_position/yaw only;
    /// adoption passes `flight == Perching` to
    /// `dragon_extras` (breath cadence) until the DragonBrain
    /// machine replaces this cycle.
    pub flight: DragonFlight,
    /// Point the dragon lerps toward this tick (already
    /// folded into `next_position`; kept for perch/breath
    /// positioning in the same adoption).
    pub target: Vec3,
    /// New position after the 2% lerp; assign to `e.position`.
    pub next_position: Vec3,
    /// Assign to `e.yaw` and `e.head_yaw` (unchanged off-circle:
    /// pass current yaw in, it is echoed back).
    pub yaw: f64,
}

/// `age` is `e.age` AFTER tick_one_mob's `age += 1`.
pub fn dragon_tick_decision(age: u64, pos: Vec3, yaw: f64) -> DragonDecision {
    let cycle = age % 1200;
    let (flight, target, yaw) = if cycle < 800 {
        let angle = age as f64 * 0.01;
        (
            DragonFlight::Circling,
            Vec3::new(angle.cos() * 40.0, 84.0 + (angle * 3.0).sin() * 4.0, angle.sin() * 40.0),
            (-angle).to_degrees().rem_euclid(360.0),
        )
    } else if cycle < 1000 {
        (DragonFlight::Perching, Vec3::new(0.5, 66.0, 0.5), yaw)
    } else {
        (DragonFlight::Leaving, Vec3::new(40.0, 84.0, 0.0), yaw)
    };
    // A corrupt stored pos/yaw must not be handed back for
    // entities to assign: the 2% lerp of a NaN/inf axis is
    // NaN and stays NaN every later tick (the dragon never
    // recovers), and the perch/leaving arms echo yaw raw.
    // A non-finite axis snaps to this tick's target axis
    // (finite axes keep the exact lerp); a non-finite yaw
    // reads as 0. Normal ticks are bit-identical.
    let lerp = |from: f64, to: f64| {
        if from.is_finite() {
            from + (to - from) * 0.02
        } else {
            to
        }
    };
    DragonDecision {
        flight,
        target,
        next_position: Vec3::new(
            lerp(pos[0], target[0]),
            lerp(pos[1], target[1]),
            lerp(pos[2], target[2]),
        ),
        yaw: if yaw.is_finite() { yaw } else { 0.0 },
    }
}

// ---- Creaking ----------------------------------------------------------
// Live core preserves the old inline gate: heart-linked +
// from heart) -> despawn; else any survival/adventure player
// within 32 whose look dot > 0.5 with LOS -> freeze (Idle, look
// at them, zero horizontal velocity). Preserved; entities still
// loops players computing dot/LOS and passes the first freezing
// candidate (runtime id) — or pre-reduces to `observed_by`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreakingTick {
    /// Despawn now (RemoveMob, death_ticks = DEATH_TICKS).
    Despawn,
    /// Frozen by observation; entities sets goal Idle, look
    /// target = observer, velocity [0, min(vy,0), 0], Hold.
    Freeze { observer: i64 },
    /// Normal AI proceeds (wander/chase via the generic chain).
    Proceed,
}

/// `heart` = (heart_active, dist_to_heart) for a heart-linked
/// creaking, None if unlinked. `observed_by` = runtime id of the
/// first player passing entities' dot>0.5 + LOS + gamemode +
/// within-32 checks, None if nobody observes it.
pub fn creaking_tick_decision(
    heart: Option<(bool, f64)>,
    observed_by: Option<i64>,
) -> CreakingTick {
    if let Some((heart_active, dist_to_heart)) = heart {
        if creaking_despawn(true, heart_active, dist_to_heart, false) {
            return CreakingTick::Despawn;
        }
    }
    match observed_by {
        Some(observer) => CreakingTick::Freeze { observer },
        None => CreakingTick::Proceed,
    }
}

/// The per-player freeze test entities runs in its loop, named:
/// survival/adventure (gamemode not 1/3), within 32, look dot
/// strictly > 0.5 (inline uses >, creaking_in_view uses >=; the
/// boundary difference is preserved here), LOS clear.
pub fn creaking_observer_freezes(
    gamemode: i32,
    dist_to_player: f64,
    look_dot: f64,
    line_of_sight: bool,
) -> bool {
    gamemode != 1
        && gamemode != 3
        && valid_dist(dist_to_player)
        && dist_to_player <= CREAKING_LEASH_RANGE
        && look_dot.is_finite()
        && look_dot > CREAKING_VIEW_DOT
        && look_dot <= 1.0
        && line_of_sight
}

// ---- Breeze ------------------------------------------------------------
// Live core in the shared Ranged branch: wind charge,
// range 16, cooldown 30 (Bedrock), damage 1/1/1.5, approach >12,
// strafe inside, never back off. Leap in mob_physics (~L8920):
// on ground + wants to move, hop_cooldown--, leap every 10t
// (2t right after being hurt), vy 0.85 (0.42 in lava), horizontal
// want*6 clamped +-0.9, else horizontal damped *0.4.
// Both preserved exactly.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BreezeDecision {
    pub fire_wind_charge: bool,
    /// Assign to `e.shoot_cooldown` only when firing.
    pub next_shoot_cooldown: i64,
    pub damage: f64,
    pub movement: BandMove,
}

pub fn breeze_tick_decision(
    difficulty: Difficulty,
    tdist: f64,
    sees: bool,
    shoot_cooldown: i64,
) -> BreezeDecision {
    let fire = valid_dist(tdist) && tdist < BREEZE_ATTACK_RANGE && sees
        && shoot_cooldown <= 0 && difficulty > PEACEFUL;
    BreezeDecision {
        fire_wind_charge: fire,
        next_shoot_cooldown: if fire {
            BREEZE_COOLDOWN_TICKS as i64
        } else {
            shoot_cooldown
        },
        damage: breeze_wind_charge_damage(difficulty),
        movement: if !valid_dist(tdist) || tdist > 12.0 {
            BandMove::Approach
        } else {
            BandMove::Strafe
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BreezeLeapDecision {
    /// Assign to `e.hop_cooldown` (already decremented if the
    /// leap gate was open; unchanged otherwise).
    pub next_hop_cooldown: i64,
    /// Leap velocity (vx, vy, vz) + jump sound, if leaping.
    pub leap_velocity: Option<Vec3>,
    /// Not leaping but gate open: damp horizontal velocity *0.4.
    pub damp_horizontal: bool,
}

/// `want_vx/want_vz` are mob_physics' desired horizontal velocity;
/// `recently_hurt` is `ctx.tick < e.invuln_until`.
#[allow(clippy::too_many_arguments)]
pub fn breeze_leap_decision(
    on_ground: bool,
    desired_speed: f64,
    hop_cooldown: i64,
    recently_hurt: bool,
    in_lava: bool,
    want_vx: f64,
    want_vz: f64,
) -> BreezeLeapDecision {
    if !on_ground || !(desired_speed > 0.0) {
        return BreezeLeapDecision {
            next_hop_cooldown: hop_cooldown,
            leap_velocity: None,
            damp_horizontal: false,
        };
    }
    let cd = hop_cooldown.saturating_sub(1);
    if cd <= 0 {
        BreezeLeapDecision {
            next_hop_cooldown: if recently_hurt { 2 } else { 10 },
            leap_velocity: Some(Vec3::new(if want_vx.is_finite() {
                    (want_vx * 6.0).clamp(-0.9, 0.9)
                } else {
                    0.0
                }, if in_lava { 0.42 } else { 0.85 }, if want_vz.is_finite() {
                    (want_vz * 6.0).clamp(-0.9, 0.9)
                } else {
                    0.0
                })),
            damp_horizontal: false,
        }
    } else {
        BreezeLeapDecision {
            next_hop_cooldown: cd,
            leap_velocity: None,
            damp_horizontal: true,
        }
    }
}


// ---- Remaining species (BH114 adoption API, adopted) ----------------
// Stateless decisions over fields entities.rs already owns
// (e.fuse / e.charge / e.burst / e.shoot_cooldown / e.age / e.size),
// delegating to the fuller cores above instead of duplicating them.
// entities.rs calls all of these today (see header). Vanilla deltas
// vs the old inline branches are flagged per core; where inline
// already matched vanilla it is preserved.

/// Skeleton shot-to-shot cycle on normal: 40t post-shot wait + 20t
/// draw = 60t. Do not "fix" the cooldown to 60 — that would make
/// the cycle 80t (EXBY: skeletons must not shoot dumbly/fast).
pub const SKELETON_SHOT_CYCLE_TICKS: i32 =
    BOW_DRAW_TICKS + 40; // skeleton_attack_interval(_, NORMAL)

/// Full arrow spec for a Shoot tick (delegates `skeleton_arrow`:
/// no target lead, lower-third aim + 0.2*flat, speed 1.6).
#[allow(clippy::too_many_arguments)]
pub fn skeleton_shot_spec(
    short: &str,
    feet: Vec3,
    eye_y: f64,
    target_feet: Vec3,
    target_height: f64,
    difficulty: Difficulty,
) -> ArrowShot {
    skeleton_arrow(short, feet, eye_y, target_feet, target_height,
                   1.0, difficulty, 0.0)
}

#[derive(Clone, Debug, PartialEq)]
pub enum CreeperTickAction {
    /// No target / peaceful: fuse held at 0, wander.
    Idle,
    /// Target beyond prime range, fuse 0: approach (do not swell
    /// in the 3..7 band — that band only *keeps* a started fuse).
    Approach,
    /// First swelling tick: hiss + prime actor event.
    Primed,
    Swelling,
    Defusing,
    /// Remove without drops, explode with this spec. Damage is
    /// vanilla `explosion_damage` (power 3/6, exposure-scaled;
    /// point-blank maxima easy 22.5 / normal 43 / hard 64.5) —
    /// entities must not add its own multiplier on top.
    Explode(ExplosionSpec),
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreeperDecision {
    pub action: CreeperTickAction,
    /// Assign to `e.fuse`; resend metadata every tick it changes
    /// (swell flash), including defuse.
    pub next_fuse: i64,
    // No swell_fraction/max_damage fields: client swell rides
    // fuse metadata (`CreeperFuse::swell_fraction` leaf) and
    // live damage is `explosion_damage` in the entities
    // explosion path (43 normal point-blank).
}

/// One creeper tick. `fuse` is `e.fuse` before this tick;
/// `target` is (tdist, sees) for a live target, `None` if none
/// (flint-ignited creepers still explode targetless, vanilla).
pub fn creeper_tick_decision(
    fuse: i64,
    ignited: bool,
    charged: bool,
    difficulty: Difficulty,
    target: Option<(f64, bool)>,
    in_water: bool,
) -> CreeperDecision {
    let fuse_i = fuse.clamp(0, i64::from(CREEPER_FUSE_TICKS)) as i32;
    let idle = |action| CreeperDecision {
        action, next_fuse: i64::from(fuse_i),
    };
    if difficulty <= PEACEFUL {
        // Peaceful never primes/explodes, ignited or not — and a
        // fuse stored from before the difficulty switch drains
        // 1/tick instead of staying swollen, so raising the
        // difficulty again cannot detonate a held fuse instantly.
        return if fuse_i > 0 {
            CreeperDecision {
                action: CreeperTickAction::Defusing,
                next_fuse: i64::from(fuse_i - 1),
            }
        } else {
            idle(CreeperTickAction::Idle)
        };
    }
    // Prime gate (SwellGoal.canUse): start only inside 3 blocks.
    if fuse_i == 0 && !ignited {
        return match target {
            Some((d, true)) if valid_dist(d) && d * d < CREEPER_PRIME_RANGE2 => {
                let mut f = CreeperFuse { swell: 0, direction: -1,
                    ignited, charged };
                let a = f.tick(Some((d * d, true)), in_water, Vec::new());
                debug_assert!(matches!(a, CreeperAction::Primed { .. }));
                CreeperDecision { action: CreeperTickAction::Primed,
                    next_fuse: i64::from(f.swell) }
            }
            Some(_) => idle(CreeperTickAction::Approach),
            None => idle(CreeperTickAction::Idle),
        };
    }
    let mut f = CreeperFuse { swell: fuse_i, direction: -1, ignited, charged };
    let t = target.and_then(|(d, sees)| {
        valid_dist(d).then_some((d * d, sees))
    });
    match f.tick(t, in_water, Vec::new()) {
        CreeperAction::Explode(spec) => CreeperDecision {
            action: CreeperTickAction::Explode(spec),
            next_fuse: i64::from(CREEPER_FUSE_TICKS) },
        CreeperAction::Primed { .. } => CreeperDecision {
            action: CreeperTickAction::Primed,
            next_fuse: i64::from(f.swell) },
        CreeperAction::Swelling { direction, .. } => CreeperDecision {
            action: if direction > 0 { CreeperTickAction::Swelling }
                    else { CreeperTickAction::Defusing },
            next_fuse: i64::from(f.swell) },
        // Unreachable: this stateless core takes no cat
        // distance (cat-avoid is the machine dispatch /
        // `creeper_cat_avoid_decision`); mapped to the fuse
        // state it would carry if it ever fired.
        CreeperAction::FleeCat { .. } => CreeperDecision {
            action: CreeperTickAction::Idle,
            next_fuse: i64::from(f.swell) },
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlazeDecision {
    pub action: BlazeAction,
    /// Assign to `e.burst` (volley step 0..=4, redefined from
    /// today's shots-left) and `e.charge` (volley timer; NOT
    /// e.shoot_cooldown, which tick_one_mob auto-decrements and
    /// would double-count the 60t charge / 6t gaps / 100t rest).
    pub next_step: i32,
    pub next_time: i32,
    pub movement: BandMove,
    // Charging metadata/glow and slow-fall vy are not carried
    // here: they surface in `BlazeMachineTick` (production
    // API); `blaze_fall_vy` is the leaf meanwhile.
}

/// One blaze tick, delegating `BlazeVolley` (vanilla delta vs
/// inline: 60t charge before the volley, melee inside 2 blocks;
/// inline fired the first burst only after a 100t cooldown).
/// `ticks_since_seen` is `now - e.target_last_seen`; `roll_seed`
/// seeds the fireball spread (e.g. runtime_id ^ tick).
#[allow(clippy::too_many_arguments)]
pub fn blaze_tick_decision(
    step: i32,
    time: i32,
    pos: Vec3,
    height: f64,
    target: Vec3,
    target_height: f64,
    sees: bool,
    ticks_since_seen: i32,
    _vy: f64,
    roll_seed: u64,
) -> BlazeDecision {
    let mut v = BlazeVolley { step: step.clamp(0, 4), time,
        last_seen: ticks_since_seen.max(0),
        charging: step == 1 && time > 0 };
    let mut roll = Roll::new(roll_seed);
    let action = v.tick(pos, height, target, target_height, sees, 48.0,
                        &mut roll);
    let tdist = dist(pos, target);
    BlazeDecision {
        movement: if !valid_dist(tdist) || tdist > 10.0 {
            BandMove::Approach
        } else if tdist < 5.0 { BandMove::BackOff } else { BandMove::Hold },
        next_step: v.step, next_time: v.time, action,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GhastDecision {
    pub action: GhastAction,
    /// Assign to `e.charge` only; do NOT also set shoot_cooldown
    /// (vanilla delta: charge runs to -40 = 40t cooldown, inline
    /// used a separate 60t shoot_cooldown).
    pub next_charge: i32,
    pub face_open: bool,
    pub movement: BandMove,
}

/// One ghast tick, delegating `GhastShoot` (warn at charge 10,
/// fire at 20, 64-block range). `explosion_power` is the
/// mob's loaded `ExplosionPower` (byte-narrowed here, as on
/// load; pass [`GHAST_DEFAULT_EXPLOSION_POWER`] for a fresh
/// ghast) — it used to be invented as 1, so adopting this
/// core would have silently reset a non-default ghast.
/// No production caller today: entities ticks the machine.
#[allow(clippy::too_many_arguments)]
pub fn ghast_tick_decision(
    charge: i32,
    pos: Vec3,
    height: f64,
    yaw_deg: f64,
    target: Vec3,
    target_height: f64,
    sees: bool,
    difficulty: Difficulty,
    explosion_power: i64,
) -> GhastDecision {
    let mut g = GhastShoot {
        charge: charge.clamp(-40, 20),
        ..GhastShoot::default()
    };
    g.set_explosion_power(explosion_power);
    let action = if difficulty <= PEACEFUL {
        if g.charge > 0 { g.charge -= 1; }
        GhastAction::Idle
    } else {
        g.tick(pos, height, yaw_deg, target, target_height, sees)
    };
    let tdist = dist(pos, target);
    GhastDecision {
        movement: if !valid_dist(tdist) || tdist > 30.0 {
            BandMove::Approach
        } else if tdist < 12.0 { BandMove::BackOff } else { BandMove::Strafe },
        next_charge: g.charge, face_open: g.face_open(), action,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PillagerDecision {
    pub shoot: bool,
    /// Assign to `e.charge` (crossbow draw pose while > 0).
    pub next_charge: i32,
    /// Assign to `e.shoot_cooldown` only on shoot (inline 35
    /// preserved; charge is the vanilla 25t).
    pub next_shoot_cooldown: i64,
    pub pose_dirty: bool,
    pub arrow_damage: f64,
    pub movement: BandMove,
}

pub fn pillager_tick_decision(
    tdist: f64,
    sees: bool,
    charge: i32,
    shoot_cooldown: i64,
    difficulty: Difficulty,
) -> PillagerDecision {
    let charge = charge.max(0);
    let base = PillagerDecision {
        shoot: false, next_charge: 0, next_shoot_cooldown: shoot_cooldown,
        pose_dirty: charge > 0,
        arrow_damage: match difficulty {
            EASY => 3.0, NORMAL => 4.0, d if d >= HARD => 5.0, _ => 0.0 },
        movement: if !valid_dist(tdist) || tdist > 23.0 {
            BandMove::Approach
        } else if tdist < 4.0 && charge == 0 { BandMove::BackOff }
        else { BandMove::Strafe },
    };
    if !sees || shoot_cooldown > 0 || !valid_dist(tdist)
        || tdist >= 24.0 || difficulty <= PEACEFUL {
        return base;
    }
    let next = charge.saturating_add(1);
    if next >= PILLAGER_CHARGE_TICKS {
        PillagerDecision { shoot: true, next_charge: 0,
            next_shoot_cooldown: 35, pose_dirty: true, ..base }
    } else {
        PillagerDecision { next_charge: next,
            pose_dirty: next == 1, ..base }
    }
}

/// One summoned vex (Horizon summon_vexes, per-vex rolls):
/// spawn at the evoker's block + `offset` (x/z in -2..=2,
/// y +1), despawn/damage after its own `life_ticks`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvokerVexSpawn {
    pub offset: [i32; 3],
    pub life_ticks: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvokerDecision {
    pub spell: Option<EvokerSpell>,
    /// Ticks from this spell tick until the effect applies
    /// (Horizon warmup: vexes/fangs 20). OWED: entities
    /// applies the effect immediately live; adoption holds
    /// it this long (prepare sound now, cast sound + effect
    /// at expiry), it does not re-decide meanwhile.
    pub warmup_ticks: i32,
    /// Cast-pose length in ticks (Horizon casting: vexes
    /// 100, fangs 40) — longer than the warmup; the pose
    /// outlasts the effect tick. OWED with `warmup_ticks`.
    pub cast_ticks: i32,
    /// Assign to `e.shoot_cooldown` on the spell tick only
    /// (Horizon interval runs from cast start: vexes 340,
    /// fangs 100; assigning it after the warmup stretches
    /// the cycle by the warmup).
    pub next_shoot_cooldown: i64,
    pub prepare_sound: Option<&'static str>,
    /// Vexes: count (+ `vex_spawns`). Fangs: (x, y, z,
    /// delay) placements from `evoker_fangs` (y = evoker feet,
    /// caller floor-snaps) + EVOKER_FANG_DAMAGE. OWED: entities
    /// ignores `delay` (instant damage + particles on the cast
    /// tick) and does not floor-snap; adoption honours both and
    /// spawns real fang entities. Wololo is never chosen by
    /// this targeted decision (see WAVE13 header).
    pub vex_count: i32,
    /// Per-vex spawn offset + own limited life (len ==
    /// vex_count; empty unless summoning). OWED: entities
    /// stacks all vexes on the evoker with no life timer
    /// live; adoption spawns each at block+offset and
    /// stamps its life (then `VEX_EXPIRED_DAMAGE_PER_SEC`
    /// / despawn via `small_hostile_tick_decision`).
    pub vex_spawns: Vec<EvokerVexSpawn>,
    pub fangs: Vec<(f64, f64, f64, i32)>,
}

/// One evoker tick. `roll01` is an e.rng uniform consumed only
/// when the summon gate is checked (pass 1.0 if not consumed).
#[allow(clippy::too_many_arguments)]
pub fn evoker_tick_decision(
    pos: Vec3,
    target: Vec3,
    sees: bool,
    shoot_cooldown: i64,
    difficulty: Difficulty,
    vexes_nearby: i32,
    _sheep_nearby: bool,
    roll01: f64,
    roll_seed: u64,
) -> EvokerDecision {
    let none = EvokerDecision { spell: None, warmup_ticks: 0,
        cast_ticks: 0, next_shoot_cooldown: shoot_cooldown,
        prepare_sound: None, vex_count: 0,
        vex_spawns: Vec::new(), fangs: Vec::new() };
    let tdist = dist(pos, target);
    if !sees || shoot_cooldown > 0 || !valid_dist(tdist)
        || tdist >= 16.0 || difficulty <= PEACEFUL {
        return none;
    }
    // Vanilla summon gate: nextInt(8)+1 > vexes_nearby (< 8).
    let can_summon = (0..8).contains(&vexes_nearby)
        && roll_below(roll01, 1.0)
        && (roll01 * 8.0) as i32 + 1 > vexes_nearby;
    // Never Wololo here: Horizon EvokerWololoSpellGoal
    // requires NO target (blue sheep + griefing), and this
    // decision only runs on a seen target inside 16.
    // `_sheep_nearby` is kept for call-site compatibility;
    // wololo is owed as a separate targetless decision.
    let spell = if can_summon { EvokerSpell::Vexes }
        else { EvokerSpell::Fangs };
    let (warmup, cast, next_delay, sound) =
        evoker_spell_timing(spell);
    let mut roll = Roll::new(roll_seed);
    EvokerDecision {
        spell: Some(spell), warmup_ticks: warmup,
        cast_ticks: cast,
        next_shoot_cooldown: i64::from(next_delay),
        prepare_sound: Some(sound),
        vex_count: if spell == EvokerSpell::Vexes { 3 } else { 0 },
        // Horizon summon_vexes roll order per vex: x offset,
        // z offset, own life.
        vex_spawns: if spell == EvokerSpell::Vexes {
            (0..3).map(|_| EvokerVexSpawn {
                offset: [roll.next_int(5) - 2, 1,
                    roll.next_int(5) - 2],
                life_ticks: vex_life_ticks(&mut roll),
            }).collect()
        } else { Vec::new() },
        fangs: if spell == EvokerSpell::Fangs {
            evoker_fangs(pos, target) } else { Vec::new() },
    }
}

/// Sheep dye colour ids (entities `SHEEP_COLORS` order,
/// same ids Horizon illager.rs compares): wololo turns a
/// blue sheep red.
pub const EVOKER_WOLOLO_BLUE: i32 = 11;
pub const EVOKER_WOLOLO_RED: i32 = 14;

/// One sheep candidate for wololo, as entities can supply
/// it from its mob snapshot. `visibility_range` is the
/// Horizon `TargetingConditions.forNonCombat().range(16)`
/// reach for this sheep: 16.0 fully visible, scaled down
/// by its visibility percent (invisibility/armour cover);
/// the decision floors it at 2 and caps it at 16, as
/// Horizon's `reach_sqr` does. OWED: entities' snapshot
/// carries no invisibility field yet, so it can only pass
/// 16.0 until that lands — invisible blue sheep would be
/// picked from too far, never the reverse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvokerWololoSheep {
    pub runtime_id: i64,
    pub pos: Vec3,
    pub color: i32,
    pub alive: bool,
    pub visibility_range: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvokerWololoDecision {
    /// The sheep to recolour, `None` = no cast this tick
    /// (every other field then reads inert and
    /// `next_cooldown` echoes the input untouched).
    pub sheep_id: Option<i64>,
    /// Ticks until the recolour applies (Horizon warmup
    /// 40); hold it, do not re-decide meanwhile.
    pub warmup_ticks: i32,
    /// Cast-pose length (60), outlasts the warmup.
    pub cast_ticks: i32,
    /// Assign on the cast tick only: Horizon interval 140
    /// runs from cast start. OWED: this wants a wololo
    /// cooldown of its own (one `next` per spell goal in
    /// Horizon), not the shared `e.shoot_cooldown`.
    pub next_cooldown: i64,
    pub prepare_sound: Option<&'static str>,
    /// Colour to stamp at effect time (`EVOKER_WOLOLO_RED`).
    /// Horizon recolours the stored sheep with no blue
    /// recheck (WAVE17); a sheep gone from the mob list
    /// simply is not found.
    pub recolor_to: i32,
}

/// Targetless evoker wololo tick (Horizon illager.rs
/// `EvokerWololoSpellGoal.canUse`, WAVE15). This is the
/// separate decision WAVE13 left owed: it must run on
/// ticks where the evoker has NO target — the targeted
/// `evoker_tick_decision` never wololos. `casting` is the
/// spell-casting counter > 0 (any spell), `cooldown` the
/// wololo interval timer, `mob_griefing` the gamerule.
/// Candidates must already be same-dimension sheep;
/// colour/alive/box/range are gated here. The pick among
/// eligible sheep is uniform (`roll_seed`), as Horizon's
/// `next_int_bound(sheep.len())`. No difficulty gate:
/// Horizon canUse has none.
pub fn evoker_wololo_decision(
    pos: Vec3,
    has_target: bool,
    casting: bool,
    cooldown: i64,
    mob_griefing: bool,
    sheep: &[EvokerWololoSheep],
    roll_seed: u64,
) -> EvokerWololoDecision {
    let none = EvokerWololoDecision {
        sheep_id: None, warmup_ticks: 0, cast_ticks: 0,
        next_cooldown: cooldown, prepare_sound: None,
        recolor_to: EVOKER_WOLOLO_RED,
    };
    if has_target || casting || cooldown > 0 || !mob_griefing
        || !pos.is_finite()
    {
        return none;
    }
    let eligible: Vec<i64> = sheep.iter()
        .filter(|s| {
            if !s.alive || s.color != EVOKER_WOLOLO_BLUE
                || !s.pos.is_finite()
                || !s.visibility_range.is_finite()
            {
                return false;
            }
            // Horizon search box: 16 sideways, 4 up/down.
            if (s.pos[0] - pos[0]).abs() > 16.0
                || (s.pos[1] - pos[1]).abs() > 4.0
                || (s.pos[2] - pos[2]).abs() > 16.0
            {
                return false;
            }
            // Visibility-scaled range, floor 2, cap 16.
            let range = s.visibility_range.clamp(2.0, 16.0);
            dist2(pos, s.pos) <= range * range
        })
        .map(|s| s.runtime_id)
        .collect();
    if eligible.is_empty() {
        return none;
    }
    let pick = Roll::new(roll_seed)
        .next_int(eligible.len() as i32) as usize;
    let (warmup, cast, interval, sound) =
        evoker_spell_timing(EvokerSpell::Wololo);
    EvokerWololoDecision {
        sheep_id: Some(eligible[pick.min(eligible.len() - 1)]),
        warmup_ticks: warmup,
        cast_ticks: cast,
        next_cooldown: i64::from(interval),
        prepare_sound: Some(sound),
        recolor_to: EVOKER_WOLOLO_RED,
    }
}

/// Per-spell interval timers (WAVE16): Horizon keeps one
/// `next` per UseSpell goal, so a vex cast (interval 340)
/// never delays fangs and a fang cast (100) never delays
/// vexes; only the casting counter blocks the other goals
/// while a pose runs. The live branch's single shared
/// `e.shoot_cooldown` cannot express this. `wololo` rides
/// here too so an adopter stores one struct; the targeted
/// adoption decision echoes it untouched (wololo's own
/// decision owns that timer, WAVE15).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EvokerSpellCooldowns {
    pub vexes: i64,
    pub fangs: i64,
    pub wololo: i64,
}

impl EvokerSpellCooldowns {
    /// The one countdown owner (WAVE19): call once per
    /// server tick, before the spell decisions, and
    /// never on a cast-start tick (that tick sets the
    /// cast spell's slot to its interval). A slot set
    /// to `interval` at cast start then reads ready
    /// (`<= 0`) exactly `interval` ticks later, as
    /// Horizon's `age < next` gate does
    /// (`next = age + interval`). Floors at 0 so a
    /// ready slot stays ready instead of drifting
    /// negative. OWED: entities still hand-decrements
    /// the three slots (behaviour-identical); swapping
    /// those lines for this call is its lane's step.
    pub fn tick(&mut self) {
        self.vexes = self.vexes.saturating_sub(1).max(0);
        self.fangs = self.fangs.saturating_sub(1).max(0);
        self.wololo = self.wololo.saturating_sub(1).max(0);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvokerAdoptionDecision {
    pub spell: Option<EvokerSpell>,
    /// Effect delay / pose length, as on `EvokerDecision`
    /// (WAVE13 split); inert 0 when no spell starts.
    pub warmup_ticks: i32,
    pub cast_ticks: i32,
    pub prepare_sound: Option<&'static str>,
    pub vex_count: i32,
    pub vex_spawns: Vec<EvokerVexSpawn>,
    pub fangs: Vec<(f64, f64, f64, i32)>,
    /// Store back whole: only the cast spell's timer is
    /// set (to its interval from cast start); the other
    /// two echo the input, as does every timer when no
    /// spell starts.
    pub next_cooldowns: EvokerSpellCooldowns,
}

/// Targeted evoker tick, adoption form (WAVE16): vexes
/// (goal priority 4) before fangs (5) — a failed summon
/// roll or a cooling vex timer falls through to fangs the
/// same tick, and a cooling fang timer never blocks a
/// ready summon. `casting` is any spell's pose counter
/// > 0 and blocks both, as Horizon's `counter > 0` does.
/// The live sees / <16 / peaceful gates are kept (see the
/// WAVE16 header). `roll01` is consumed only when the vex
/// timer is ready and the gates pass; pass a real roll
/// then, anything otherwise. Replaces
/// `evoker_tick_decision` on adoption, never beside it.
/// OWED: entities still runs the shared-cooldown targeted
/// decision and has no casting counter to feed this.
#[allow(clippy::too_many_arguments)]
pub fn evoker_adoption_decision(
    pos: Vec3,
    target: Vec3,
    sees: bool,
    casting: bool,
    cooldowns: EvokerSpellCooldowns,
    difficulty: Difficulty,
    vexes_nearby: i32,
    roll01: f64,
    roll_seed: u64,
) -> EvokerAdoptionDecision {
    let none = EvokerAdoptionDecision {
        spell: None, warmup_ticks: 0, cast_ticks: 0,
        prepare_sound: None, vex_count: 0,
        vex_spawns: Vec::new(), fangs: Vec::new(),
        next_cooldowns: cooldowns,
    };
    let tdist = dist(pos, target);
    if !sees || casting || !valid_dist(tdist)
        || tdist >= 16.0 || difficulty <= PEACEFUL
    {
        return none;
    }
    let can_summon = cooldowns.vexes <= 0
        && (0..8).contains(&vexes_nearby)
        && roll_below(roll01, 1.0)
        && (roll01 * 8.0) as i32 + 1 > vexes_nearby;
    let spell = if can_summon {
        EvokerSpell::Vexes
    } else if cooldowns.fangs <= 0 {
        EvokerSpell::Fangs
    } else {
        return none;
    };
    let (warmup, cast, interval, sound) =
        evoker_spell_timing(spell);
    let mut next_cooldowns = cooldowns;
    match spell {
        EvokerSpell::Vexes =>
            next_cooldowns.vexes = i64::from(interval),
        EvokerSpell::Fangs =>
            next_cooldowns.fangs = i64::from(interval),
        // Never chosen here (targetless, WAVE13/15).
        EvokerSpell::Wololo => {}
    }
    let mut roll = Roll::new(roll_seed);
    EvokerAdoptionDecision {
        spell: Some(spell),
        warmup_ticks: warmup,
        cast_ticks: cast,
        prepare_sound: Some(sound),
        vex_count: if spell == EvokerSpell::Vexes {
            3
        } else {
            0
        },
        vex_spawns: if spell == EvokerSpell::Vexes {
            (0..3).map(|_| EvokerVexSpawn {
                offset: [roll.next_int(5) - 2, 1,
                    roll.next_int(5) - 2],
                life_ticks: vex_life_ticks(&mut roll),
            }).collect()
        } else {
            Vec::new()
        },
        fangs: if spell == EvokerSpell::Fangs {
            evoker_fangs(pos, target)
        } else {
            Vec::new()
        },
        next_cooldowns,
    }
}

/// One mob row shaped like entities' `MobSnapshot` (checked
/// 2026-12-16: runtime_id / short / dimension / dead /
/// color / position are all there; invisibility is not).
/// Plain fields only — this module takes no `crate::`
/// types, so entities maps its snapshot into these rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvokerSnapshotMob<'a> {
    pub runtime_id: i64,
    pub short: &'a str,
    pub dimension: i32,
    pub dead: bool,
    pub color: i32,
    pub pos: Vec3,
}

/// Horizon summon gate counts vexes at `range(16)`.
pub const EVOKER_VEX_COUNT_RADIUS: f64 = 16.0;

/// Live vexes within 16 blocks, same dimension — the
/// `vexes_nearby` input both targeted decisions want,
/// saturating at 8: the summon gate only distinguishes
/// 0..=7 from >= 8 (`nextInt(8)+1 > vexes`), so the scan
/// stops at the eighth vex instead of walking the whole
/// mob snapshot on every evoker tick. Counts below 8 are
/// exact. OWED: entities counts inside 32 blocks today,
/// so vexes 16..32 away wrongly suppress summons live;
/// feeding it this count is the adoption step. Non-finite
/// rows never count (`dist2` NaN fails the comparison).
pub fn evoker_vexes_nearby(
    pos: Vec3,
    dimension: i32,
    mobs: &[EvokerSnapshotMob],
) -> i32 {
    mobs.iter()
        .filter(|m| {
            m.short == "vex" && !m.dead
                && m.dimension == dimension
                && dist2(pos, m.pos)
                    <= EVOKER_VEX_COUNT_RADIUS
                        * EVOKER_VEX_COUNT_RADIUS
        })
        .take(8)
        .count() as i32
}

/// Wololo candidates from snapshot rows: live sheep in the
/// evoker's dimension (the decision gates colour/box/range
/// itself, but trusts same-dimension input). Colour rides
/// through untouched. OWED: `visibility_range` is the
/// fully-visible 16.0 because the snapshot has no
/// invisibility field yet (WAVE15) — invisible blue sheep
/// would be picked from too far, never the reverse.
pub fn evoker_wololo_candidates(
    dimension: i32,
    mobs: &[EvokerSnapshotMob],
) -> Vec<EvokerWololoSheep> {
    mobs.iter()
        .filter(|m| {
            m.short == "sheep" && !m.dead
                && m.dimension == dimension
        })
        .map(|m| EvokerWololoSheep {
            runtime_id: m.runtime_id,
            pos: m.pos,
            color: m.color,
            alive: true,
            visibility_range: 16.0,
        })
        .collect()
}

/// Targetless wololo tick, adoption form (WAVE19):
/// the whole cooldown struct and the snapshot rows in,
/// the decision and the struct back with ONLY the
/// wololo slot touched (set to the 140 interval on a
/// cast, echoed untouched otherwise; vexes/fangs
/// always echo). This is the wololo mirror of
/// `evoker_adoption_decision`: no hand-mapping a bare
/// `i64` into or out of `cooldowns.wololo`, and the
/// candidate filter (live same-dimension sheep) is
/// the snapshot builder's, not the caller's. Pair it
/// with `EvokerPendingSpell::from_wololo` on a cast.
/// Still NOT live: entities makes no targetless wololo
/// call and realises no recolour yet (WAVE19 header).
#[allow(clippy::too_many_arguments)]
pub fn evoker_wololo_adoption_decision(
    pos: Vec3,
    dimension: i32,
    has_target: bool,
    casting: bool,
    cooldowns: EvokerSpellCooldowns,
    mob_griefing: bool,
    mobs: &[EvokerSnapshotMob],
    roll_seed: u64,
) -> (EvokerWololoDecision, EvokerSpellCooldowns) {
    let candidates =
        evoker_wololo_candidates(dimension, mobs);
    let decision = evoker_wololo_decision(
        pos, has_target, casting, cooldowns.wololo,
        mob_griefing, &candidates, roll_seed);
    let mut next_cooldowns = cooldowns;
    next_cooldowns.wololo = decision.next_cooldown;
    (decision, next_cooldowns)
}

/// The effect a pending evoker spell fires at warmup
/// expiry, computed from live positions on that tick
/// (WAVE17) — never the cast-start payload.
#[derive(Clone, Debug, PartialEq)]
pub enum EvokerSpellEffect {
    Vexes(Vec<EvokerVexSpawn>),
    Fangs(Vec<(f64, f64, f64, i32)>),
    /// Recolour this sheep red; no blue/alive recheck
    /// (Horizon Wololo handler, WAVE17).
    Wololo(i64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvokerPendingTick {
    /// `Some` only on the expiry tick: realise it and
    /// play `entity.evoker.cast_spell` then.
    pub effect: Option<EvokerSpellEffect>,
    /// Edge: a targeted spell aborted this tick because
    /// its target died during the warmup. No effect will
    /// fire; the pose/casting gate still runs out.
    pub aborted: bool,
    /// Pose still running after this tick (feed the
    /// adoption decisions' `casting` gate and the
    /// spellcasting metadata).
    pub casting: bool,
}

/// One evoker spell between cast start and pose end
/// (Horizon `UseSpell` warmup + `counter`, WAVE17).
/// Start it from an adoption/wololo decision instead of
/// holding that decision's payload, then `tick` once per
/// server tick starting the tick after the cast starts:
/// the effect fires on the `warmup_ticks`-th tick.
/// OWED: entities stores none of this yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvokerPendingSpell {
    pub spell: EvokerSpell,
    pub warmup_left: i32,
    pub cast_left: i32,
    /// Wololo's stored sheep (Horizon `counter2`).
    pub sheep_id: Option<i64>,
    aborted: bool,
}

impl EvokerPendingSpell {
    pub fn start(spell: EvokerSpell,
        sheep_id: Option<i64>) -> Self
    {
        let (warmup, cast, _, _) = evoker_spell_timing(spell);
        EvokerPendingSpell { spell, warmup_left: warmup,
            cast_left: cast, sheep_id, aborted: false }
    }

    /// Hold for a targeted adoption decision (WAVE18):
    /// `None` when the decision cast nothing, so a
    /// no-spell tick can never start a phantom pose.
    /// The decision's start-tick payload is dropped on
    /// purpose — `tick` recomputes it at expiry (WAVE17).
    pub fn from_adoption(
        decision: &EvokerAdoptionDecision) -> Option<Self>
    {
        decision.spell.map(|spell| Self::start(spell, None))
    }

    /// Hold for a wololo decision (WAVE18): `None` when
    /// it picked no sheep; the stored id is the
    /// decision's own pick, never a hand-mapped one.
    pub fn from_wololo(
        decision: &EvokerWololoDecision) -> Option<Self>
    {
        decision.sheep_id.map(|sheep_id|
            Self::start(EvokerSpell::Wololo, Some(sheep_id)))
    }

    pub fn casting(&self) -> bool {
        self.cast_left > 0
    }

    /// `target_alive` is the targeted spells' can_continue
    /// input (ignored for wololo); `pos`/`target` are the
    /// live feet positions the expiry effect is computed
    /// from; `roll_seed` rolls the vex spawns at expiry.
    pub fn tick(&mut self, target_alive: bool, pos: Vec3,
        target: Vec3, roll_seed: u64) -> EvokerPendingTick
    {
        let mut aborted_now = false;
        if self.warmup_left > 0 && !self.aborted {
            // Horizon can_continue: targeted spells need a
            // live target; wololo needs its stored sheep
            // id (counter2 != 0). A no-sheep wololo must
            // never reach expiry and fire a bogus id.
            let can_continue = match self.spell {
                EvokerSpell::Wololo =>
                    self.sheep_id.is_some(),
                _ => target_alive,
            };
            if !can_continue {
                self.aborted = true;
                aborted_now = true;
            } else {
                self.warmup_left -= 1;
            }
        }
        let effect = if !self.aborted
            && self.warmup_left == 0
            && self.cast_left > 0
        {
            // Fire once: park warmup below zero so later
            // pose ticks do not re-fire.
            self.warmup_left = -1;
            match self.spell {
                EvokerSpell::Vexes => {
                    let mut roll = Roll::new(roll_seed);
                    Some(EvokerSpellEffect::Vexes(
                        (0..3).map(|_| EvokerVexSpawn {
                            offset: [roll.next_int(5) - 2, 1,
                                roll.next_int(5) - 2],
                            life_ticks:
                                vex_life_ticks(&mut roll),
                        }).collect()))
                }
                // Fail closed on corrupt geometry: NaN /
                // infinite live positions would otherwise
                // hand entities 16 NaN fang placements.
                EvokerSpell::Fangs
                    if pos.is_finite() && target.is_finite() =>
                    Some(EvokerSpellEffect::Fangs(
                        evoker_fangs(pos, target))),
                EvokerSpell::Fangs => {
                    self.aborted = true;
                    aborted_now = true;
                    None
                }
                // No stored sheep, no effect — never a
                // bogus sentinel id (Horizon `id != 0`).
                EvokerSpell::Wololo => self.sheep_id
                    .map(EvokerSpellEffect::Wololo),
            }
        } else {
            None
        };
        if self.cast_left > 0 {
            self.cast_left -= 1;
        }
        EvokerPendingTick { effect, aborted: aborted_now,
            casting: self.casting() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RavagerDecision {
    /// Assign back: bite -> `e.fuse`, stun -> `e.charge`,
    /// roar -> `e.burst` (ravager uses none of them otherwise).
    pub next_bite: i32,
    pub next_stun: i32,
    pub next_roar: i32,
    pub immobile: bool,
    /// Shield-sequence pose after this tick (see
    /// `RavagerPose`); `pose_dirty` edges on every pose
    /// transition (stun start, stun->roar, roar end) so a
    /// caller emits metadata dirty once per transition.
    pub pose: RavagerPose,
    pub pose_dirty: bool,
    /// Edge: shield blocked the bite and the stun roll
    /// succeeded this tick (stun cue).
    pub stunned_by_shield: bool,
    /// Edge: shield blocked the bite and the stun roll
    /// failed — fling the defender instead. Mutually
    /// exclusive with `stunned_by_shield`; both false means
    /// no shield outcome this tick.
    pub fling_defender: bool,
    /// True only on the tick the roar fires: RAVAGER_ROAR_DAMAGE
    /// + knockback to non-illagers within RAVAGER_ROAR_RADIUS
    /// (`ravager_roar_hits`).
    pub roar_fired: bool,
}

/// One ravager tick, delegating `RavagerState`. `shield_blocked`
/// is Some(roll01) on a tick a shield blocked its bite.
/// NOT live: entities ticks `HostileMachine::Ravager` instead;
/// wiring this beside it double-drives the clocks.
pub fn ravager_tick_decision(
    bite: i32,
    stun: i32,
    roar: i32,
    shield_blocked: Option<f64>,
) -> RavagerDecision {
    let mut r = RavagerState { bite_ticks: bite.max(0),
        stun_ticks: stun.max(0), roar_ticks: roar.max(0) };
    let pose_before = r.pose();
    let (stunned_by_shield, fling_defender) =
        r.apply_shield_roll(shield_blocked);
    let roar_fired = r.tick();
    RavagerDecision { next_bite: r.bite_ticks, next_stun: r.stun_ticks,
        next_roar: r.roar_ticks, immobile: r.immobile(),
        pose: r.pose(), pose_dirty: r.pose() != pose_before,
        stunned_by_shield, fling_defender, roar_fired }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhantomDecision {
    pub start_swoop: bool,
    /// Assign to `e.charge` (ticks to next swoop; swooping state
    /// is `e.burst != 0`, cleared by caller when the pass ends).
    pub next_sweep: i32,
    pub anchor_y: i32,
    /// (Melee damage: mob def table live; `phantom_damage`
    /// leaf for the size table.)
    pub scale: f64,
    /// Cat within PHANTOM_CAT_AVOID_RANGE: flee, do not swoop.
    pub flee_cat: bool,
}

/// NOT live: entities ticks `HostileMachine::Phantom` instead;
/// wiring this beside it double-drives the swoop clock.
#[allow(clippy::too_many_arguments)]
pub fn phantom_tick_decision(
    swooping: bool,
    next_sweep: i32,
    sees_target: bool,
    target_y: f64,
    sea_level: i32,
    cat_dist: Option<f64>,
    size: i32,
    roll_seed: u64,
) -> PhantomDecision {
    let flee_cat = cat_dist.is_some_and(|d| {
        valid_dist(d) && d < PHANTOM_CAT_AVOID_RANGE });
    let mut roll = Roll::new(roll_seed);
    let mut sweep = PhantomSweep { swooping,
        next_sweep: next_sweep.clamp(1, 11 * 20),
        anchor_offset: 0 };
    let start = sees_target && !flee_cat && sweep.tick(&mut roll);
    PhantomDecision { start_swoop: start,
        next_sweep: sweep.next_sweep,
        anchor_y: phantom_anchor_y(target_y, sea_level, &mut roll),
        scale: phantom_scale(size),
        flee_cat }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubeDecision {
    pub hop: bool,
    /// Assign to `e.hop_cooldown` (inline slime 10..20 preserved;
    /// magma cubes hop too in vanilla — inline only slime/rabbit).
    pub next_hop_cooldown: i64,
    /// Harmlessness folded in (0 for size-1 slime); movement
    /// speed comes from the mob def, not this struct.
    pub melee_damage: f64,
    /// Children on death (0 for size 1); caller spawns half size.
    pub split_count: i32,
}

pub fn cube_tick_decision(
    short: &str,
    size: i32,
    difficulty: Difficulty,
    on_ground: bool,
    moving: bool,
    hop_cooldown: i64,
    hop_roll_10_20: i64,
    split_roll_seed: u64,
) -> CubeDecision {
    // Clamp once: melee below scales with size/2, so a corrupt
    // stored size must read as the largest real cube (4), not
    // as an unbounded damage multiplier (see `cube_size`).
    let size = cube_size(size);
    let harmless = cube_harmless(short, size);
    // Inline Bedrock melee table preserved (cube_stats attack is
    // the Java size table; entities' def wins for the hit).
    let melee_damage = if harmless || difficulty <= PEACEFUL { 0.0 }
        else { [0.0, 2.0, 3.0][(difficulty.clamp(1, 3) - 1) as usize]
            * f64::from((size / 2).max(1)) };
    let cd = hop_cooldown.saturating_sub(1);
    let hop = on_ground && moving && cd <= 0;
    CubeDecision { hop,
        next_hop_cooldown: if hop { hop_roll_10_20.clamp(10, 20) }
            else { cd },
        melee_damage,
        split_count: cube_split_count(size,
            &mut Roll::new(split_roll_seed)) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Only the fields entities consumes. Door-breaking, baby
/// speed, drowned daylight gate and conversions are live via
/// leaf cores/constants in entities (`can_break_doors`/
/// `DOOR_BREAK_TICKS`, `BABY_ZOMBIE_SPEED_MULT`,
/// `drowned_can_attack`, `ZOMBIE_TO_DROWNED_TICKS` /
/// `SKELETON_FREEZE_START_TICKS`+`SKELETON_TO_STRAY_TICKS`),
/// so duplicate fields for them were deleted; the parameters
/// that fed them are underscore-kept for call compatibility.
pub struct ZombieFamilyDecision {
    /// On-hit effect (name, ticks): husk hunger / wither-skeleton
    /// wither; None otherwise or peaceful.
    pub hit_effect: Option<(&'static str, i32)>,
    /// Drowned trident throw this tick (aim via
    /// `drowned_trident_spec`). OWED in entities: it assigns
    /// shoot_cooldown 60 where Horizon's RangedAttack interval
    /// is `DROWNED_TRIDENT_INTERVAL_TICKS` (40), and its
    /// mob_shoot speed/damage are inline, not the spec's.
    /// `drowned_trident_adoption_decision` (WAVE20) returns
    /// the assignable cooldown + spec so adoption deletes
    /// the hand 60 instead of re-deriving it from the bool.
    pub throw_trident: bool,
}

/// Horizon `DrownedTridentAttack` = `RangedAttack(1.0, 40, 40,
/// 10.0)` (undead.rs): throw interval 40t at any range; the
/// 10-block radius only stops movement once seen >= 5t and
/// scales the (ignored) power — it is NOT a firing gate.
pub const DROWNED_TRIDENT_INTERVAL_TICKS: i64 = 40;
pub const DROWNED_TRIDENT_RADIUS: f64 = 10.0;

#[allow(clippy::too_many_arguments)]
pub fn zombie_family_tick_decision(
    short: &str,
    difficulty: Difficulty,
    _baby: bool,
    _in_raid: bool,
    _daylight: bool,
    _target_in_water: bool,
    tdist: f64,
    sees: bool,
    shoot_cooldown: i64,
    held_item: Option<&str>,
    _submerged_ticks: i32,
    _powder_snow_ticks: i32,
) -> ZombieFamilyDecision {
    let hit_effect = if difficulty <= PEACEFUL { None }
        else { match short {
            "husk" => Some(("hunger", husk_hunger_ticks(difficulty))),
            "wither_skeleton" =>
                Some(("wither", WITHER_SKELETON_WITHER_TICKS)),
            _ => None,
        } };
    ZombieFamilyDecision {
        hit_effect,
        // Horizon RangedAttack.tick fires on attack_time == 0
        // with sight that tick and NO distance condition (the
        // radius only gates stop-moving/power, see the consts
        // above); the old inline 4..16 band made a trident
        // drowned hold fire point-blank and beyond 16 blocks
        // while its target was still acquired and visible.
        // valid_dist stays as the fail-closed corrupt-input
        // guard; target acquisition/follow range is entities'.
        throw_trident: short == "drowned"
            && held_item.is_some_and(|h| crate::inventory::items::item_can_perform(h, "trident_throw"))
            && valid_dist(tdist)
            && sees && shoot_cooldown <= 0 && difficulty > PEACEFUL,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Only the field entities consumes. Barter/flee/attack/
/// zombify live in Horizon gameplay (default path) and as
/// leaf cores here (`piglin_barters`, `piglin_flees_block`,
/// `piglin_flees_mob`, `piglin_attacks_on_sight`,
/// `piglin_zombify_due`) for the fallback; duplicate fields
/// that could never fire (entities passes no near-block/mob
/// or outside-nether time) were deleted.
pub struct PiglinHostilityDecision {
    pub hostile_to_player: bool,
}

/// Piglin/brute hostility tick (pickup/admire/barter stay with
/// vendored `horizon_gameplay::piglins`, already delegated by
/// entities; this covers only the aggro/flee/zombify cores).
#[allow(clippy::too_many_arguments)]
pub fn piglin_hostility_tick_decision(
    short: &str,
    baby: bool,
    player_wears_gold: bool,
    anger_ticks: i32,
    admiring: bool,
    _near_block: Option<&str>,
    _near_mob: Option<&str>,
    _in_nether: bool,
    _ticks_outside_nether: i32,
) -> PiglinHostilityDecision {
    PiglinHostilityDecision {
        hostile_to_player: piglin_hostile_to_player(short, baby,
            player_wears_gold, anger_ticks, admiring),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Silverfish wake/infested-block chain is not wired here
/// (entities spawns a silverfish inline on hurt); it lives
/// in `silverfish_wake_decision` (production API), so the
/// duplicate wake field was deleted from this struct.
pub struct SmallHostileDecision {
    /// Vex limited life / endermite lifetime expired: despawn
    /// (vex takes VEX_EXPIRED_DAMAGE_PER_SEC instead if caller
    /// models it; inline despawns both at 2400t age).
    pub expired: bool,
    pub johnny: bool,
}

/// Vex / silverfish / endermite / vindicator tick gates.
pub fn small_hostile_tick_decision(
    short: &str,
    age_ticks: u64,
    custom_name: Option<&str>,
    johnny_latched: bool,
    _hurt_this_tick: bool,
) -> SmallHostileDecision {
    SmallHostileDecision {
        expired: match short {
            "vex" | "endermite" =>
                age_ticks > u64::try_from(ENDERMITE_LIFE_TICKS)
                    .unwrap_or(2400),
            _ => false,
        },
        johnny: short == "vindicator"
            && vindicator_johnny(custom_name, johnny_latched),
    }
}

/// Target-acquire gate for the shared exceptions (iron golem vs
/// creeper, creeper vs goat, guardian prey list, wither vs undead)
/// plus the peaceful gate. Entities keeps range/LOS checks.
pub fn hostile_target_gate(
    attacker: &str,
    target: &str,
    difficulty: Difficulty,
) -> bool {
    (difficulty > PEACEFUL || hostile_active_in_peaceful(attacker))
        && hostile_can_target(attacker, target)
}


// =====================================================================
// WAVE2 ENTRY POINTS — fuller machines + leaf cores, adoption-ready.
//
// The stateless `*_tick_decision` cores above are what entities.rs
// calls today. The fuller state machines above them (BowGoal,
// CreeperFuse, BlazeVolley, GhastShoot, RavagerState, PhantomSweep,
// WitherCharge, DragonBrain, CreakingBrain) and the leaf cores
// (damage-path, attack/spawn/death tables, witch/spider/
// wither/dragon/creaking/breeze extras) had no production caller:
// they were reachable only from this file's tests. This section
// makes them adoptable in one call per path, mirroring
// mob_passive's wave2 entry points:
//
//   * [`HostileMachine`] — entities stores ONE of these per Mob
//     (it is Clone + Debug like Mob) and calls `tick` once per mob
//     tick with a [`HostileMachineInput`] snapshot. Adopting it
//     REPLACES the stateless branch for that species; running both
//     double-drives movement/cooldowns. Deltas vs the stateless
//     cores are the fuller vanilla rules already documented on
//     each machine (bow see-time/strafe/hidden-cancel, dragon
//     phase machine instead of the 1200t age cycle, creaking
//     alert state, wither spawn charge as state not age).
//   * Leaf decisions — `hostile_damage_decision` (damage_mob
//     path), `hostile_attack_spec` / `hostile_spawn_traits` /
//     `hostile_death_decision` (tables entities currently keeps
//     inline), and per-species `*_full_decision` / `*_extras`
//     wrappers over the remaining leaf cores.
//
// OWED ADOPTION CONTRACT (entities lane; this lane may not
// edit entities.rs — ravager/phantom machine storage+tick
// LANDED there, everything below is still owed for the rest):
//   1. Storage: DONE for ravager/phantom (`Mob::hostile`,
//      `for_short` at spawn, re-created on kind swap into
//      those species, `None` otherwise). For any further
//      species: same field, `for_short(short, difficulty,
//      charged)` at spawn (and on kind swap re-create it).
//      Post-spawn changes go through `set_charged` (creeper
//      lightning), `set_difficulty` (bow interval),
//      `dragon_start_dying` (death), `stop` (target lost).
//   2. Tick: DONE for ravager/phantom. For the rest, build
//      `HostileMachineInput` from the snapshot entities
//      already computes and call `tick` INSTEAD OF the
//      stateless branch for bow/creeper/blaze/ghast/
//      wither-charge/dragon/creaking — never both. Inputs
//      only the machine needs: `ignited` +
//      `creeper_effects` (creeper), `size`/`sea_level`/
//      `cat_dist` (phantom, supplied), `shield_blocked_roll`
//      (ravager, Some(roll01) on the shield-block tick —
//      still owed: entities passes the Default `None`, so
//      machine stun never fires live yet),
//      `crystals_left`/`at_portal`/`strafe_done`
//      (dragon), creaking player-observation triple.
//   3. Realise outputs: BowTick movement/firing/look;
//      CreeperAction (Explode -> Explode event + lingering
//      cloud from spec.lingering_effects); BlazeMachineTick
//      action + charging metadata + fall_vy; GhastMachineTick
//      action + face_open metadata (Fire.power = blast);
//      RavagerMachineTick roar/stun/immobile/blind;
//      PhantomMachineTick swoop/anchor/scale/flee_cat;
//      WitherCharge complete -> power-7 explosion + full
//      heal, then swap machine to None and let
//      `wither_tick_decision` own the fight; DragonPhase ->
//      flight steering (replaces the 1200t age cycle);
//      CreakingAction freeze/calm/alert.
//   4. Leaf entry points replace their inline tables at the
//      damage/attack/spawn/death sites; `*_full_decision` /
//      `*_extras` replace the stateless species branch only
//      where entities can supply the fuller inputs (spider
//      brightness at eye, witch target-effect flags, creaking
//      heart state). Warden has no `*_full_decision` entry
//      point: it was deleted whole (see header single-owner
//      note); anger stays on the after/decay mutators only.
//   5. Input honesty: `roll_seed` MUST vary per tick (e.g.
//      runtime_id ^ tick) — the Default seed 1 repeats the
//      same strafe/spread/swoop/perch roll every tick. The
//      other Defaults are placeholders, not safe values:
//      `pos`/`eye_y`/`health`/`max_health` left default aim
//      from y=0 and read the dragon as full health. Blaze
//      follow range is fixed at 48 in dispatch (no input
//      field); ghast range 64 lives in `GhastShoot`.
//   6. OWED fields on the live stateless cores (guardian
//      beam_magic/keeps_target, shulker peek_open, wither
//      dangerous_skull, dragon flight/target, evoker
//      cast_ticks/vex_life_ticks, ghast Fire.power,
//      ExplosionSpec.lingering_effects) are realised at their
//      existing branches; each is labelled OWED in place.
//
// HONEST LIMIT: entities.rs calls only the ravager/phantom
// machine arms of this section (this lane may not edit it);
// the other machines, leaf entry points and `*_full_decision`
// cores change no gameplay until that adoption lands; nothing
// here is vanilla-proven or phone-tested.
// Piglin pickup/inventory and the village-section helpers were
// DELETED in this pass, not wrapped: the default path already
// runs the vendored `horizon_gameplay::piglins::piglin_pickups`
// and `villager.rs` owns `is_village`, so the adapted copies were
// dead duplicates in both the default and fallback paths. The
// piglin admire-finish/throw fallback cores were deleted too;
// copied Horizon piglins is single owner in every build.
// =====================================================================

/// One tick of inputs for [`HostileMachine::tick`]: values
/// entities already computes at the species branch. Fields a
/// machine does not use are ignored; `..Default::default()` fills
/// the rest (difficulty defaults to NORMAL, not peaceful, so a
/// forgotten field cannot silently pacify a mob).
#[derive(Clone, Debug, PartialEq)]
pub struct HostileMachineInput<'a> {
    /// Mob short name (`e.short`); the bow machine needs it for
    /// the arrow effect / interval table.
    pub short: &'a str,
    pub difficulty: Difficulty,
    /// Feet position, eye height (absolute y), box height.
    pub pos: Vec3,
    pub eye_y: f64,
    pub height: f64,
    pub velocity: Vec3,
    pub yaw_deg: f64,
    /// Live target feet position, if any.
    pub target: Option<Vec3>,
    pub target_height: f64,
    /// Eye-to-target line of sight, as entities computes it.
    pub sees: bool,
    pub on_ground: bool,
    pub in_water: bool,
    pub health: f64,
    pub max_health: f64,
    /// Dragon: crystals left of the original 10, reached the
    /// perch point, strafe pass complete.
    pub crystals_left: i32,
    pub at_portal: bool,
    pub strafe_done: bool,
    /// Ravager: `Some(roll01)` on a tick a shield blocked its bite.
    pub shield_blocked_roll: Option<f64>,
    /// Creaking: distance to nearest survival/adventure player,
    /// whether one sees it in view, whether observation freezes it
    /// (see `creaking_alerts` / `creaking_frozen`).
    pub nearest_player_dist: Option<f64>,
    pub seen_in_view: bool,
    pub frozen: bool,
    /// Creeper: flint-ignited (latched into the fuse) and its
    /// active effects for the lingering cloud on Explode.
    pub ignited: bool,
    pub creeper_effects: Vec<(String, i32, i32)>,
    /// Phantom: size (scale), sea level (anchor floor),
    /// nearest cat distance (flee gate). The same `cat_dist`
    /// feeds the creeper machine's cat-avoid.
    pub size: i32,
    pub sea_level: i32,
    pub cat_dist: Option<f64>,
    /// Skeleton: nearest wolf distance (flee gate, bow
    /// machine). OWED: entities must supply it; `None` (the
    /// default) keeps today's no-flee behaviour.
    pub wolf_dist: Option<f64>,
    /// Seeds this tick's rolls (e.g. runtime_id ^ tick); rolls are
    /// consumed only on the ticks the machine itself rolls.
    pub roll_seed: u64,
}
impl Default for HostileMachineInput<'_> {
    fn default() -> Self {
        HostileMachineInput {
            short: "",
            difficulty: NORMAL,
            pos: Vec3::new(0.0, 0.0, 0.0),
            eye_y: 0.0,
            height: 1.8,
            velocity: Vec3::new(0.0, 0.0, 0.0),
            yaw_deg: 0.0,
            target: None,
            target_height: 1.8,
            sees: false,
            on_ground: false,
            in_water: false,
            health: 0.0,
            max_health: 0.0,
            crystals_left: 10,
            at_portal: false,
            strafe_done: false,
            shield_blocked_roll: None,
            nearest_player_dist: None,
            seen_in_view: false,
            frozen: false,
            ignited: false,
            creeper_effects: Vec::new(),
            size: 0,
            sea_level: 63,
            cat_dist: None,
            wolf_dist: None,
            roll_seed: 1,
        }
    }
}

/// Ravager machine output (the `RavagerState` clocks stay inside
/// the machine; entities realises roar/stun/pose/cues).
/// OWED (entities/animations): `pose`/`pose_dirty`/
/// `fling_defender`/`blind`/`stunned_by_shield` are not read
/// live yet — only `roar_fired`/`immobile` are (WAVE11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RavagerMachineTick {
    pub roar_fired: bool,
    pub stunned_by_shield: bool,
    /// Edge: shield blocked the bite, stun roll failed —
    /// fling the defender. Mutually exclusive with
    /// `stunned_by_shield`; both false = no shield outcome.
    pub fling_defender: bool,
    pub immobile: bool,
    pub blind: bool,
    /// Shield-sequence pose after this tick (see
    /// `RavagerPose`): `Stunned` = STUNNED metadata flag,
    /// `Roaring` = ROARING flag, `None` = neither.
    pub pose: RavagerPose,
    /// True only on a pose transition tick (stun start,
    /// stun->roar, roar end): emit metadata dirty then,
    /// not per tick.
    pub pose_dirty: bool,
}

/// Blaze machine output: volley action plus the charging
/// metadata flag and slow-fall vy the stateless core dropped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlazeMachineTick {
    pub action: BlazeAction,
    pub charging: bool,
    pub fall_vy: f64,
}

/// Ghast machine output: action plus face-open metadata.
#[derive(Clone, Debug, PartialEq)]
pub struct GhastMachineTick {
    pub action: GhastAction,
    pub face_open: bool,
}

/// Phantom machine output: everything the stateless
/// `phantom_tick_decision` surfaces (anchor held by the
/// machine, not re-rolled per tick).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhantomMachineTick {
    pub start_swoop: bool,
    pub anchor_y: i32,
    pub scale: f64,
    pub flee_cat: bool,
}

/// Output of one [`HostileMachine::tick`], one variant per machine.
#[derive(Clone, Debug, PartialEq)]
pub enum HostileMachineOutput {
    None,
    Bow(BowTick),
    Creeper(CreeperAction),
    Blaze(BlazeMachineTick),
    Ghast(GhastMachineTick),
    Ravager(RavagerMachineTick),
    Phantom(PhantomMachineTick),
    WitherCharge {
        /// True only on the completion tick: power-7 explosion
        /// (`WITHER_SPAWN_EXPLOSION_POWER`) + heal to full.
        complete: bool,
        invulnerable: bool,
        health_fraction: f64,
    },
    Dragon(DragonPhase),
    Creaking(CreakingAction),
}

/// The fuller hostile state machine for one mob, stored by
/// entities as a single Mob field. `None` for species whose
/// stateless `*_tick_decision` is already the fuller core
/// (witch/guardian/shulker/warden/breeze/illagers/cube/zombie
/// family/piglin hostility/small hostiles).
#[derive(Clone, Debug, Default)]
pub enum HostileMachine {
    #[default]
    None,
    Bow(BowGoal),
    Creeper(CreeperFuse),
    Blaze(BlazeVolley),
    Ghast(GhastShoot),
    Ravager(RavagerState),
    Phantom(PhantomSweep),
    WitherCharge(WitherCharge),
    Dragon(DragonBrain),
    Creaking(CreakingBrain),
}

impl HostileMachine {
    /// Machine for a species at spawn. `charged` is the creeper's
    /// lightning flag; difficulty sets the bow interval. The
    /// wither machine is only its 220t spawn charge: once
    /// `complete` fires, entities swaps it for `None` and the
    /// stateless `wither_tick_decision` owns the fight.
    pub fn for_short(short: &str, difficulty: Difficulty, charged: bool) -> Self {
        match short {
            "skeleton" | "stray" | "bogged" => {
                HostileMachine::Bow(BowGoal::new(short, difficulty))
            }
            "creeper" => HostileMachine::Creeper(CreeperFuse::new(charged)),
            "blaze" => HostileMachine::Blaze(BlazeVolley::default()),
            "ghast" => HostileMachine::Ghast(GhastShoot::default()),
            "ravager" => HostileMachine::Ravager(RavagerState::default()),
            "phantom" => HostileMachine::Phantom(PhantomSweep::default()),
            "wither" => HostileMachine::WitherCharge(WitherCharge::default()),
            "ender_dragon" => HostileMachine::Dragon(DragonBrain::default()),
            "creaking" => HostileMachine::Creaking(CreakingBrain::default()),
            _ => HostileMachine::None,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            HostileMachine::None => "none",
            HostileMachine::Bow(_) => "bow",
            HostileMachine::Creeper(_) => "creeper",
            HostileMachine::Blaze(_) => "blaze",
            HostileMachine::Ghast(_) => "ghast",
            HostileMachine::Ravager(_) => "ravager",
            HostileMachine::Phantom(_) => "phantom",
            HostileMachine::WitherCharge(_) => "wither_charge",
            HostileMachine::Dragon(_) => "dragon",
            HostileMachine::Creaking(_) => "creaking",
        }
    }

    /// True when this mob has a fuller machine (entities
    /// ticks it instead of the stateless branch).
    pub fn is_active(&self) -> bool {
        !matches!(self, HostileMachine::None)
    }

    /// Creeper struck by lightning after spawn.
    pub fn set_charged(&mut self, charged: bool) {
        if let HostileMachine::Creeper(fuse) = self {
            fuse.charged = charged;
        }
    }

    /// Ghast loaded/summoned with an `ExplosionPower` byte
    /// (byte-narrowed as on load; a fresh ghast keeps the
    /// default 1). No-op for other species. OWED: entities
    /// must call this at spawn/NBT load and carry
    /// `Fire.power` to the impact — today it does neither,
    /// so only the default power is live.
    pub fn set_ghast_explosion_power(&mut self, power: i64) {
        if let HostileMachine::Ghast(shoot) = self {
            shoot.set_explosion_power(power);
        }
    }

    /// Difficulty changed mid-life: bow interval follows.
    pub fn set_difficulty(&mut self, short: &str,
                          difficulty: Difficulty) {
        if let HostileMachine::Bow(goal) = self {
            goal.interval_min =
                skeleton_attack_interval(short, difficulty);
        }
    }

    /// Dragon death: phase machine enters Dying.
    pub fn dragon_start_dying(&mut self) {
        if let HostileMachine::Dragon(brain) = self {
            brain.start_dying();
        }
    }

    /// Goal stop / target lost: bow lowered and clocks reset,
    /// creaking calmed, phantom swoop ended. Other machines keep
    /// their clocks (vanilla cadences survive target loss).
    pub fn stop(&mut self) {
        match self {
            HostileMachine::Bow(goal) => goal.stop(),
            HostileMachine::Creaking(brain) => brain.alerted = false,
            HostileMachine::Phantom(sweep) => sweep.end_swoop(),
            _ => {}
        }
    }

    /// Advance the machine one tick. Peaceful gates every
    /// firing machine (bow/blaze/ghast/phantom swoop, creeper
    /// fuse — matching the stateless ghast/creeper cores);
    /// ravager/creaking clocks and the wither/dragon machines
    /// still tick (peaceful exceptions / entities' despawn
    /// gate decides whether the mob exists at all). A stale
    /// `sees: true` with `target: None` never fires: sight is
    /// gated on a live target in dispatch.
    pub fn tick(&mut self, input: &HostileMachineInput) -> HostileMachineOutput {
        // Difficulty can change mid-life; the bow interval must
        // follow the live input, not only the spawn-time value
        // (`set_difficulty` no-ops for non-bow machines).
        self.set_difficulty(input.short, input.difficulty);
        let mut roll = Roll::new(input.roll_seed);
        match self {
            HostileMachine::None => HostileMachineOutput::None,
            HostileMachine::Bow(goal) => {
                // AvoidEntityGoal (wolf, priority 3) preempts
                // the bow goal: bow lowered, clocks reset, no
                // draw/shot while fleeing. Flee movement
                // realisation is entities' (away from the
                // wolf at `speed_mult`).
                if input.wolf_dist.is_some_and(|d| {
                    valid_dist(d) && d < SKELETON_WOLF_AVOID_RANGE
                }) {
                    goal.stop();
                    return HostileMachineOutput::Bow(BowTick {
                        movement: BowAction::FleeWolf {
                            speed_mult: avoid_speed_mult(
                                input.wolf_dist.unwrap_or(f64::INFINITY)),
                        },
                        firing: BowAction::Cooldown,
                        look_at_target_eye: false,
                    });
                }
                let tick = match input.target {
                    Some(target) if input.difficulty > PEACEFUL => goal.tick(
                        input.short,
                        input.pos,
                        input.eye_y,
                        target,
                        input.target_height,
                        input.sees,
                        input.difficulty,
                        &mut roll,
                    ),
                    _ => {
                        goal.stop();
                        BowTick {
                            movement: BowAction::Idle,
                            firing: BowAction::Cooldown,
                            look_at_target_eye: false,
                        }
                    }
                };
                HostileMachineOutput::Bow(tick)
            }
            HostileMachine::Creeper(fuse) => {
                if input.ignited {
                    fuse.ignited = true;
                }
                // Peaceful never primes, ignited or not (same
                // gate as the stateless creeper core); a stored
                // swell drains 1/tick (direction -1 must move
                // the fuse, not hold it swollen). Clamp first,
                // like `CreeperFuse::tick` and the stateless
                // core: a corrupt stored swell above the fuse
                // (999) drained from 999 here, returning an
                // out-of-range swell for metadata and taking
                // ~1000 peaceful ticks to defuse, where the
                // stateless core reads the same fuse as 29.
                if input.difficulty <= PEACEFUL {
                    fuse.direction = -1;
                    fuse.swell = (fuse.swell
                        .clamp(0, CREEPER_FUSE_TICKS) - 1)
                        .max(0);
                    return HostileMachineOutput::Creeper(CreeperAction::Swelling {
                        swell: fuse.swell,
                        direction: -1,
                    });
                }
                // Cat-avoid below Swell in priority: only an
                // unprimed, unignited creeper flees (and then
                // cannot prime this tick); a swelling creeper
                // ignores the cat and keeps its fuse.
                let avoid = creeper_cat_avoid_decision(
                    input.cat_dist, i64::from(fuse.swell), fuse.ignited);
                if avoid.flee_cat {
                    fuse.direction = -1;
                    return HostileMachineOutput::Creeper(
                        CreeperAction::FleeCat {
                            speed_mult: avoid.speed_mult,
                        });
                }
                let target = input.target.map(|t| (dist2(input.pos, t), input.sees));
                HostileMachineOutput::Creeper(fuse.tick(
                    target,
                    input.in_water,
                    input.creeper_effects.clone(),
                ))
            }
            HostileMachine::Blaze(volley) => {
                // No target / peaceful: never melee or volley at
                // itself (target defaults to own pos, d2 = 0).
                let sees = input.sees
                    && input.target.is_some()
                    && input.difficulty > PEACEFUL;
                let action = volley.tick(
                    input.pos,
                    input.height,
                    input.target.unwrap_or(input.pos),
                    input.target_height,
                    sees,
                    48.0,
                    &mut roll,
                );
                HostileMachineOutput::Blaze(BlazeMachineTick {
                    action,
                    charging: volley.charging,
                    fall_vy: blaze_fall_vy(input.velocity[1]),
                })
            }
            HostileMachine::Ghast(shoot) => {
                // Same gate as the stateless ghast core: peaceful
                // or targetless decays the charge, never fires.
                let sees = input.sees
                    && input.target.is_some()
                    && input.difficulty > PEACEFUL;
                let action = shoot.tick(
                    input.pos,
                    input.height,
                    input.yaw_deg,
                    input.target.unwrap_or(input.pos),
                    input.target_height,
                    sees,
                );
                HostileMachineOutput::Ghast(GhastMachineTick {
                    action,
                    face_open: shoot.face_open(),
                })
            }
            HostileMachine::Ravager(state) => {
                // Already stunned/roaring: a repeated roll (the
                // bite cannot land then) must not re-stun-lock
                // or fling; a failed roll on a biting ravager
                // flings the defender (`apply_shield_roll`).
                let pose_before = state.pose();
                let (stunned, fling_defender) =
                    state.apply_shield_roll(input.shield_blocked_roll);
                let roar_fired = state.tick();
                HostileMachineOutput::Ravager(RavagerMachineTick {
                    roar_fired,
                    stunned_by_shield: stunned,
                    fling_defender,
                    immobile: state.immobile(),
                    blind: state.blind(),
                    pose: state.pose(),
                    pose_dirty: state.pose() != pose_before,
                })
            }
            HostileMachine::Phantom(sweep) => {
                let flee_cat = input.cat_dist.is_some_and(|d| {
                    valid_dist(d) && d < PHANTOM_CAT_AVOID_RANGE
                });
                // The sweep clock only runs while the target is
                // visible and no cat scares it off (stateless
                // core's short-circuit order).
                let start_swoop = input.sees
                    && input.target.is_some()
                    && input.difficulty > PEACEFUL
                    && !flee_cat
                    && sweep.tick(&mut roll);
                let target_y = input.target.map_or(input.pos[1], |t| t[1]);
                HostileMachineOutput::Phantom(PhantomMachineTick {
                    start_swoop,
                    anchor_y: sweep.anchor_y(
                        target_y, input.sea_level, &mut roll),
                    scale: phantom_scale(input.size),
                    flee_cat,
                })
            }
            HostileMachine::WitherCharge(charge) => {
                let complete = charge.tick();
                HostileMachineOutput::WitherCharge {
                    complete,
                    invulnerable: charge.invulnerable(),
                    health_fraction: charge.health_fraction(),
                }
            }
            HostileMachine::Dragon(brain) => {
                let health_frac = if input.max_health.is_finite()
                    && input.max_health > 0.0
                    && input.health.is_finite()
                {
                    (input.health / input.max_health).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                HostileMachineOutput::Dragon(brain.tick(
                    input.target.is_some(),
                    input.crystals_left,
                    input.at_portal,
                    input.strafe_done,
                    health_frac,
                    &mut roll,
                ))
            }
            HostileMachine::Creaking(brain) => HostileMachineOutput::Creaking(
                brain.tick(input.nearest_player_dist, input.seen_in_view, input.frozen),
            ),
        }
    }
}

// ---- Leaf entry points: damage path ----------------------------------

/// Inputs for [`hostile_damage_decision`] (the `damage_mob` path).
#[derive(Clone, Debug, PartialEq)]
pub struct HostileDamageInput<'a> {
    pub short: &'a str,
    pub difficulty: Difficulty,
    pub health: f64,
    pub max_health: f64,
    /// Cube size (magma armor); ignored for other species.
    pub size: i32,
    /// Attacker short name, if a mob dealt the hit.
    pub attacker_short: Option<&'a str>,
    /// Projectile item id, if the hit is a projectile.
    pub projectile: Option<&'a str>,
    /// Wind charge thrown by another breeze (not a player).
    pub wind_charge_by_breeze: bool,
    /// Direct (non-projectile/magic/thorns/explosion) melee hit,
    /// and whether the victim is moving (guardian spikes).
    pub direct_melee: bool,
    pub moving: bool,
    /// Shulker shell open.
    pub peek_open: bool,
    /// Creaking heart link / void-or-kill-command damage.
    pub heart_linked: bool,
    pub void_or_kill: bool,
    /// Dragon head hit / explosion damage.
    pub hit_head: bool,
    pub explosion: bool,
    /// Fall damage.
    pub fall: bool,
}
impl Default for HostileDamageInput<'_> {
    fn default() -> Self {
        HostileDamageInput {
            short: "",
            difficulty: NORMAL,
            health: 0.0,
            max_health: 0.0,
            size: 1,
            attacker_short: None,
            projectile: None,
            wind_charge_by_breeze: false,
            direct_melee: false,
            moving: false,
            peek_open: false,
            heart_linked: false,
            void_or_kill: false,
            hit_head: false,
            explosion: false,
            fall: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostileDamageDecision {
    /// No damage at all (wither powered vs projectile / undead
    /// attacker, heart-linked creaking, breeze fall/wind charge).
    pub immune: bool,
    /// Multiplier on the incoming amount (dragon body hits).
    pub damage_scale: f64,
    /// Armor points to apply (shulker shell, magma cube).
    pub armor: f64,
    /// Reflected spikes damage to the attacker (guardian).
    pub spikes_damage: f64,
    /// Projectile is deflected back (breeze).
    pub deflect_projectile: bool,
    /// Chance to teleport away from this hit (shulker).
    pub teleport_chance: f64,
    /// Wither powered/armored state.
    pub powered: bool,
}

/// One damage-path verdict over the leaf cores entities currently
/// re-derives inline (guardian spikes, shulker armor/teleport,
/// wither powered/shielded, dragon scale, creaking immunity,
/// breeze deflect/fall). Species with no special rule get the
/// identity decision.
pub fn hostile_damage_decision(input: &HostileDamageInput) -> HostileDamageDecision {
    let mut d = HostileDamageDecision {
        immune: false,
        damage_scale: 1.0,
        armor: 0.0,
        spikes_damage: 0.0,
        deflect_projectile: false,
        teleport_chance: 0.0,
        powered: false,
    };
    match input.short {
        "guardian" | "elder_guardian" => {
            if guardian_spikes_apply(input.moving, input.direct_melee) {
                d.spikes_damage = GUARDIAN_SPIKES_DAMAGE;
            }
        }
        "shulker" => {
            d.armor = shulker_armor(input.peek_open);
            d.teleport_chance =
                shulker_teleport_chance(input.health, input.max_health);
        }
        "magma_cube" => d.armor = cube_stats(input.short, input.size).2,
        "wither" => {
            d.powered = wither_powered(input.health, input.max_health);
            d.immune = (input.projectile.is_some()
                && wither_arrow_immune(input.health, input.max_health))
                || input.attacker_short.is_some_and(wither_shielded_from);
        }
        "ender_dragon" => {
            d.damage_scale = dragon_damage_scale(input.hit_head, input.explosion);
        }
        "creaking" => {
            d.immune = !creaking_damageable(input.heart_linked, input.void_or_kill);
        }
        "breeze" => {
            d.deflect_projectile = input.projectile.is_some_and(breeze_deflects);
            // Bare and prefixed names alike, like
            // `breeze_deflects`: entities carries the bare
            // form for damage causes/shorts, and a bare
            // "wind_charge" from another breeze must read
            // immune, not merely non-deflectable.
            d.immune = (input.fall && BREEZE_FALL_DAMAGE_IMMUNE)
                || (input.projectile.is_some_and(|p| {
                        p.strip_prefix("minecraft:").unwrap_or(p)
                            == "wind_charge"
                    })
                    && !breeze_wind_charge_hurts(input.wind_charge_by_breeze));
        }
        _ => {}
    }
    d
}

// ---- Leaf entry points: attack / spawn / death tables ----------------

/// Attack table for one species: only values this file owns.
/// `None` means entities' mob def / inline branch still owns it —
/// this spec must not be read as a complete damage table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostileAttackSpec {
    pub melee_damage: Option<f64>,
    pub hit_effect: Option<(&'static str, i32)>,
    pub projectile_damage: Option<f64>,
    pub projectile_effect: Option<(&'static str, i32)>,
    /// Charge/draw ticks before the attack releases.
    pub charge_ticks: Option<i32>,
    /// Post-attack wait before the next charge starts.
    pub attack_interval_ticks: Option<i32>,
    /// Shot-to-shot cycle (charge + interval) where both are known.
    pub shot_cycle_ticks: Option<i32>,
    pub attack_radius: Option<f64>,
    /// Species special (creeper point-blank max, ravager roar,
    /// evoker fang, guardian beam magic, warden sonic, dragon
    /// breath, breeze burst power, vex expired dps, ghast blast
    /// power, wither spawn explosion power). Peaceful/negative
    /// difficulty zeroes it like every other damage field
    /// here, except the wither/dragon peaceful exceptions.
    pub special_damage: Option<f64>,
}

pub fn hostile_attack_spec(
    short: &str,
    difficulty: Difficulty,
    size: i32,
    elder: bool,
) -> HostileAttackSpec {
    let mut s = HostileAttackSpec {
        melee_damage: None,
        hit_effect: None,
        projectile_damage: None,
        projectile_effect: None,
        charge_ticks: None,
        attack_interval_ticks: None,
        shot_cycle_ticks: None,
        attack_radius: None,
        special_damage: None,
    };
    match short {
        "skeleton" | "stray" | "bogged" | "wither_skeleton" => {
            if short == "wither_skeleton" {
                // Melee species: wither on hit, no bow cycle —
                // the spec must not claim a draw/interval/radius
                // or arrow damage it never deals.
                s.hit_effect = Some(("wither", WITHER_SKELETON_WITHER_TICKS));
            } else {
                let interval = skeleton_attack_interval(short, difficulty);
                s.charge_ticks = Some(BOW_DRAW_TICKS);
                s.attack_interval_ticks = Some(interval);
                s.shot_cycle_ticks = Some(BOW_DRAW_TICKS + interval);
                s.attack_radius = Some(SKELETON_BOW_RADIUS);
                // Same table the live decision deals (single
                // owner `skeleton_arrow_damage`).
                s.projectile_damage = Some(skeleton_arrow_damage(difficulty));
                s.projectile_effect = skeleton_arrow_effect(short);
            }
        }
        "creeper" => {
            s.charge_ticks = Some(CREEPER_FUSE_TICKS);
            s.attack_radius = Some(CREEPER_PRIME_RANGE2.sqrt());
            s.special_damage =
                Some(explosion_damage(CREEPER_POWER, 0.0, 1.0, difficulty));
        }
        "spider" | "cave_spider" => {
            let ticks = cave_spider_poison_ticks(difficulty);
            if short == "cave_spider" && ticks > 0 {
                s.hit_effect = Some(("poison", ticks));
            }
        }
        "husk" => {
            let ticks = husk_hunger_ticks(difficulty);
            if ticks > 0 {
                s.hit_effect = Some(("hunger", ticks));
            }
        }
        "witch" => {
            s.attack_interval_ticks = Some(WITCH_INTERVAL);
            s.attack_radius = Some(WITCH_RADIUS);
        }
        "blaze" => s.charge_ticks = Some(60),
        "ghast" => {
            s.charge_ticks = Some(20);
            s.attack_interval_ticks = Some(40);
            s.shot_cycle_ticks = Some(60);
            s.attack_radius = Some(64.0);
            // Default blast power only: a loaded ghast's own
            // power rides `GhastAction::Fire.power`, and its
            // spec is `ghast_attack_spec_adoption_decision`
            // (WAVE21) — never read this arm for one.
            s.special_damage =
                Some(f64::from(GHAST_DEFAULT_EXPLOSION_POWER));
        }
        "guardian" | "elder_guardian" => {
            let beam = guardian_beam_ticks(elder);
            s.charge_ticks = Some(beam);
            s.attack_interval_ticks = Some(GUARDIAN_BEAM_WINDUP);
            s.shot_cycle_ticks = Some(beam + GUARDIAN_BEAM_WINDUP);
            s.attack_radius = Some(16.0);
            s.special_damage = Some(guardian_beam_magic(elder, difficulty));
        }
        "shulker" => {
            s.projectile_damage = Some(SHULKER_BULLET_DAMAGE);
            s.projectile_effect = Some(("levitation", SHULKER_LEVITATION_TICKS));
            s.attack_radius = Some(20.0);
        }
        "pillager" => {
            s.charge_ticks = Some(PILLAGER_CHARGE_TICKS);
            s.attack_interval_ticks = Some(35);
            s.shot_cycle_ticks = Some(PILLAGER_CHARGE_TICKS + 35);
            s.attack_radius = Some(24.0);
            s.projectile_damage = Some(match difficulty {
                EASY => 3.0,
                NORMAL => 4.0,
                d if d >= HARD => 5.0,
                _ => 0.0,
            });
        }
        "evoker" | "evocation_illager" => {
            s.special_damage = Some(EVOKER_FANG_DAMAGE);
            s.attack_radius = Some(16.0);
        }
        "ravager" => {
            s.special_damage = Some(RAVAGER_ROAR_DAMAGE);
            s.attack_radius = Some(RAVAGER_ROAR_RADIUS);
        }
        "phantom" => s.melee_damage = Some(phantom_damage(size)),
        "slime" | "magma_cube" => {
            // Java size table (cube_stats); cube_tick_decision's
            // Bedrock melee table is what the live branch deals.
            s.melee_damage = Some(if cube_harmless(short, size) {
                0.0
            } else {
                cube_stats(short, size).1
            });
        }
        "wither" => {
            s.projectile_damage = Some(WITHER_SKULL_DAMAGE);
            s.projectile_effect = Some(("wither", WITHER_SKULL_WITHER_TICKS));
            s.attack_interval_ticks = Some(WITHER_SKULL_INTERVAL);
            s.attack_radius = Some(WITHER_SKULL_RADIUS);
            s.special_damage = Some(WITHER_SPAWN_EXPLOSION_POWER);
        }
        "warden" => {
            s.special_damage = Some(WARDEN_SONIC_DAMAGE);
            s.charge_ticks = Some(WARDEN_SONIC_DURATION);
            s.attack_interval_ticks = Some(WARDEN_SONIC_COOLDOWN);
            s.shot_cycle_ticks =
                Some(WARDEN_SONIC_DURATION + WARDEN_SONIC_COOLDOWN);
            s.attack_radius = Some(15.0);
        }
        "ender_dragon" => {
            s.melee_damage = Some(dragon_contact_damage(difficulty));
            s.special_damage = Some(DRAGON_BREATH_DAMAGE);
            s.attack_interval_ticks = Some(DRAGON_BREATH_INTERVAL);
        }
        "creaking" => s.melee_damage = Some(creaking_damage(difficulty)),
        "breeze" => {
            s.projectile_damage = Some(breeze_wind_charge_damage(difficulty));
            s.attack_interval_ticks = Some(BREEZE_COOLDOWN_TICKS);
            s.attack_radius = Some(BREEZE_ATTACK_RANGE);
            s.special_damage = Some(BREEZE_BURST_POWER);
        }
        "vex" => s.special_damage = Some(VEX_EXPIRED_DAMAGE_PER_SEC),
        "silverfish" => s.charge_ticks = Some(SILVERFISH_WAKE_DELAY),
        _ => {}
    }
    // Peaceful gate covers EVERY damage-valued field, special
    // included: the old gate zeroed melee/projectile/effects
    // but left `special_damage` live, so a peaceful creeper
    // spec still read 43 point-blank (the generic
    // `explosion_damage` leaf has no peaceful arm — TNT is
    // not a hostile), evoker fang 6, ravager roar 6, warden
    // sonic 10, ghast/breeze blast power, vex dps. An adopter
    // reading the spec alone would deal damage peaceful had
    // gated out (the WAVE10 beam_magic trap, one field over;
    // guardian was already 0 via its leaf). Wither/dragon are
    // the vanilla peaceful exceptions (`hostile_active_in_
    // peaceful`, and the live wither core fires skulls with
    // no difficulty input), so their spec values stay.
    if difficulty <= PEACEFUL && !hostile_active_in_peaceful(short) {
        s.melee_damage = s.melee_damage.map(|_| 0.0);
        s.projectile_damage = s.projectile_damage.map(|_| 0.0);
        s.special_damage = s.special_damage.map(|_| 0.0);
        s.hit_effect = None;
        s.projectile_effect = None;
    }
    s
}

/// Ghast attack spec, adoption form (WAVE21): the
/// `hostile_attack_spec` ghast arm with this ghast's own
/// blast power instead of the default-only 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GhastAttackSpecAdoptionDecision {
    /// Charge 20 / interval 40 / cycle 60 / radius 64
    /// delegated to `hostile_attack_spec` (single owner);
    /// only `special_damage` is overwritten, with
    /// `explosion_power` as f64 — or 0 in peaceful/
    /// negative difficulty, the WAVE11 gate, so a spec
    /// adopter cannot resurrect a blast peaceful gated
    /// out. A negative loaded power stays negative here:
    /// no clamp is evidenced, and entities must map a
    /// non-positive power before its `Explode` channel,
    /// whose negative power is the wind-burst sentinel
    /// (WAVE21 header) — never forward it raw.
    pub spec: HostileAttackSpec,
    /// This ghast's byte-narrowed `ExplosionPower`, the
    /// same value `GhastAction::Fire.power` carries.
    pub explosion_power: i32,
    /// Save value for the `ExplosionPower` byte
    /// (`GhastShoot::explosion_power_byte`).
    pub explosion_power_byte: i8,
}

/// One ghast's attack spec for adoption.
/// `explosion_power` is the mob's loaded/summoned
/// `ExplosionPower` (any numeric tag, byte-narrowed
/// here through `GhastShoot` as on load, WAVE14; pass
/// [`GHAST_DEFAULT_EXPLOSION_POWER`] for a fresh ghast,
/// which reproduces the default-only spec exactly).
/// NOT live: entities binds `Fire.power` as `power: _`,
/// its projectile carries no power, and the impact
/// blast is fixed at 1.0 (WAVE21 header).
pub fn ghast_attack_spec_adoption_decision(
    difficulty: Difficulty,
    explosion_power: i64,
) -> GhastAttackSpecAdoptionDecision {
    let mut shoot = GhastShoot::default();
    shoot.set_explosion_power(explosion_power);
    let power = shoot.explosion_power();
    // Size/elder are unused by the ghast arm; delegating
    // keeps charge/interval/cycle/radius single-owned.
    let mut spec =
        hostile_attack_spec("ghast", difficulty, 1, false);
    spec.special_damage = Some(if difficulty <= PEACEFUL {
        0.0
    } else {
        f64::from(power)
    });
    GhastAttackSpecAdoptionDecision {
        spec,
        explosion_power: power,
        explosion_power_byte: shoot.explosion_power_byte(),
    }
}

/// Spawn-time traits for one species; `None` = entities' mob def
/// owns it (this file only names the values it adapted).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostileSpawnTraits {
    pub active_in_peaceful: bool,
    pub max_health: Option<f64>,
    /// (species it flees, range): skeleton/wolf, creeper/cat,
    /// phantom/cat.
    pub avoid: Option<(&'static str, f64)>,
    /// (species that flees it, range): creaking/illagers.
    pub frightens: Option<(&'static str, f64)>,
    pub life_ticks: Option<i32>,
    pub speed: Option<f64>,
    pub speed_mult: Option<f64>,
    pub scale: Option<f64>,
    pub uses_bow: Option<bool>,
    pub melee_speed_mult: Option<f64>,
    pub drink_ticks: Option<i32>,
    /// Piglin provocation anger duration / group radius.
    pub provoke_ticks: Option<i32>,
    pub provoke_radius: Option<f64>,
    /// Creaking heart spawn range (xz, y) and leash range.
    pub spawn_range: Option<(f64, f64)>,
    pub leash_range: Option<f64>,
}

pub fn hostile_spawn_traits(
    short: &str,
    size: i32,
    baby: bool,
    main_hand: Option<&str>,
    off_hand: Option<&str>,
) -> HostileSpawnTraits {
    let mut t = HostileSpawnTraits {
        active_in_peaceful: hostile_active_in_peaceful(short),
        max_health: None,
        avoid: None,
        frightens: None,
        life_ticks: None,
        speed: None,
        speed_mult: None,
        scale: None,
        uses_bow: None,
        melee_speed_mult: None,
        drink_ticks: None,
        provoke_ticks: None,
        provoke_radius: None,
        spawn_range: None,
        leash_range: None,
    };
    match short {
        "skeleton" | "stray" | "bogged" | "wither_skeleton" => {
            // Weapon verdict via its leaf entry point (single
            // owner of uses_bow / melee speed / wolf range).
            let w = skeleton_weapon_decision(main_hand, off_hand, None);
            t.avoid = Some(("wolf", w.wolf_avoid_range));
            t.uses_bow = Some(w.uses_bow);
            t.melee_speed_mult = Some(w.melee_speed_mult);
        }
        "creeper" => t.avoid = Some(("cat", CREEPER_CAT_AVOID_RANGE)),
        "phantom" => {
            t.avoid = Some(("cat", PHANTOM_CAT_AVOID_RANGE));
            t.scale = Some(phantom_scale(size));
        }
        "witch" => t.drink_ticks = Some(WITCH_DRINK_TICKS),
        "slime" | "magma_cube" => {
            let (hp, _, _, speed) = cube_stats(short, size);
            t.max_health = Some(hp);
            t.speed = Some(speed);
        }
        "zombie" if baby => t.speed_mult = Some(BABY_ZOMBIE_SPEED_MULT),
        "piglin" => {
            t.provoke_ticks = Some(PIGLIN_ANGER_TICKS);
            t.provoke_radius = Some(PIGLIN_AGGRO_RADIUS);
        }
        "wither" => t.max_health = Some(WITHER_MAX_HEALTH),
        "warden" => t.max_health = Some(WARDEN_MAX_HEALTH),
        "ender_dragon" => t.max_health = Some(DRAGON_MAX_HEALTH),
        "creaking" => {
            t.max_health = Some(CREAKING_MAX_HEALTH);
            t.speed = Some(CREAKING_SPEED);
            t.frightens = Some(("illager", CREAKING_ILLAGER_FLEE_RANGE));
            t.spawn_range =
                Some((CREAKING_SPAWN_RANGE_XZ, CREAKING_SPAWN_RANGE_Y));
            t.leash_range = Some(CREAKING_LEASH_RANGE);
        }
        "breeze" => t.max_health = Some(BREEZE_MAX_HEALTH),
        "endermite" => t.life_ticks = Some(ENDERMITE_LIFE_TICKS),
        _ => {}
    }
    t
}

/// Rolled spawn values (cube size, vex life) from one seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostileSpawnRoll {
    pub cube_size: Option<i32>,
    pub vex_life_ticks: Option<i32>,
}

pub fn hostile_spawn_roll(
    short: &str,
    special_multiplier: f64,
    roll_seed: u64,
) -> HostileSpawnRoll {
    let mut roll = Roll::new(roll_seed);
    HostileSpawnRoll {
        cube_size: matches!(short, "slime" | "magma_cube")
            .then(|| cube_spawn_size(special_multiplier, &mut roll)),
        vex_life_ticks: (short == "vex").then(|| vex_life_ticks(&mut roll)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostileDeathDecision {
    pub xp: Option<i32>,
    /// Head dropped because a charged creeper killed it (caller
    /// tracks the once-per-explosion rule).
    pub head_drop: Option<&'static str>,
    /// Cube children on death (half size).
    pub split_count: i32,
    pub rod_drop: Option<(i32, i32)>,
    /// Villager -> zombie villager conversion chance and roll.
    pub zombify_chance: f64,
    pub zombifies: bool,
}

pub fn hostile_death_decision(
    short: &str,
    difficulty: Difficulty,
    first_kill: bool,
    charged_creeper_kill: bool,
    size: i32,
    roll_seed: u64,
) -> HostileDeathDecision {
    let mut roll = Roll::new(roll_seed);
    let zombify_chance = if short == "villager" {
        villager_zombify_chance(difficulty)
    } else {
        0.0
    };
    HostileDeathDecision {
        xp: (short == "ender_dragon").then(|| dragon_xp(first_kill)),
        head_drop: charged_creeper_kill
            .then(|| charged_creeper_head_drop(short))
            .flatten(),
        split_count: if matches!(short, "slime" | "magma_cube") {
            cube_split_count(size, &mut roll)
        } else {
            0
        },
        rod_drop: (short == "breeze").then_some(BREEZE_ROD_DROP),
        zombify_chance,
        zombifies: zombify_chance > 0.0 && roll.chance(zombify_chance),
    }
}

// ---- Leaf entry points: per-species fuller cores ---------------------

/// Skeleton weapon verdict: bow goal vs melee, wolf flee gate,
/// and the normal-skeleton shot cycle for QA/logs. On a stateless
/// `SkeletonAction::Shoot` tick, `skeleton_shot_spec` gives the
/// full arrow spec to spawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkeletonWeaponDecision {
    pub uses_bow: bool,
    pub melee_speed_mult: f64,
    pub flee_wolf: bool,
    pub wolf_avoid_range: f64,
    /// Flee speed while `flee_wolf` (1.2: inside 6 blocks is
    /// inside the 7-block avoid sprint range); walk speed
    /// otherwise, for a flee path already running.
    pub wolf_flee_speed_mult: f64,
    pub normal_shot_cycle_ticks: i32,
}

pub fn skeleton_weapon_decision(
    main_hand: Option<&str>,
    off_hand: Option<&str>,
    wolf_dist: Option<f64>,
) -> SkeletonWeaponDecision {
    let flee_wolf = wolf_dist
        .is_some_and(|d| valid_dist(d) && d < SKELETON_WOLF_AVOID_RANGE);
    SkeletonWeaponDecision {
        uses_bow: skeleton_uses_bow(main_hand, off_hand),
        melee_speed_mult: SKELETON_MELEE_SPEED_MULT,
        flee_wolf,
        wolf_avoid_range: SKELETON_WOLF_AVOID_RANGE,
        wolf_flee_speed_mult: if flee_wolf {
            avoid_speed_mult(wolf_dist.unwrap_or(f64::INFINITY))
        } else {
            AVOID_WALK_SPEED_MULT
        },
        normal_shot_cycle_ticks: SKELETON_SHOT_CYCLE_TICKS,
    }
}

/// Fuller spider tick (brightness model): acquire gate, bright
/// give-up roll, Horizon leap, cave-spider poison. This is the
/// deliberate-upgrade alternative to the adopted
/// `spider_tick_decision` (day/sky proxy + inline leap values);
/// do not run both. NOT live: entities has no eye-brightness
/// input and still runs that live split (WAVE22 header).
/// Peaceful/negative difficulty, a non-spider `short`, and
/// corrupt brightness (outside 0..1 / non-finite) all return
/// the inert decision — no acquire, no give-up, no leap,
/// poison 0 — so adoption can neither resurrect peaceful
/// aggression nor act on a misrouted/corrupt tick. The inert
/// peaceful decision does not clear an existing target;
/// despawn/target clearing stays entities' lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpiderFullDecision {
    /// New target may be acquired (darkness only; an existing
    /// target is kept until `gives_up`, leap included).
    pub can_acquire: bool,
    /// Bright-light give-up roll fired: clear the target.
    pub gives_up: bool,
    /// Leap velocity to assign; `None` on a give-up tick.
    pub leap_velocity: Option<Vec3>,
    /// Cave-spider poison ticks to apply on the melee hit
    /// (reported only; applying it is entities').
    pub poison_ticks: i32,
}

pub fn spider_full_decision(
    short: &str,
    difficulty: Difficulty,
    brightness: f64,
    pos: Vec3,
    velocity: Vec3,
    target: Vec3,
    on_ground: bool,
    roll_seed: u64,
) -> SpiderFullDecision {
    // Species + difficulty + brightness gate first, before any
    // roll is consumed: entities' acquire is spider/cave-spider
    // only at difficulty > 0, and corrupt brightness is inert
    // (WAVE22). Rolls then run give-up first, leap second,
    // exactly as before for a valid hostile tick.
    if !matches!(short, "spider" | "cave_spider")
        || difficulty <= PEACEFUL
        || !valid_brightness(brightness)
    {
        return SpiderFullDecision {
            can_acquire: false,
            gives_up: false,
            leap_velocity: None,
            poison_ticks: 0,
        };
    }
    let mut roll = Roll::new(roll_seed);
    let gives_up = spider_gives_up(brightness, &mut roll);
    SpiderFullDecision {
        can_acquire: spider_can_acquire(brightness),
        gives_up,
        leap_velocity: if gives_up {
            None
        } else {
            spider_leap(pos, velocity, target, on_ground, &mut roll)
        },
        poison_ticks: if short == "cave_spider" {
            cave_spider_poison_ticks(difficulty)
        } else {
            0
        },
    }
}

/// Fuller witch decision: Horizon potion choice + throw aim +
/// self-drink, the deliberate-upgrade alternative to the adopted
/// `witch_tick_decision` (inline tables). Gated like Horizon's
/// RangedAttack goal + `witch_attack` + `aiStep` drink, so
/// entities can adopt it as the single witch driver: a throw
/// needs a seen target, a due 60t attack timer, non-peaceful
/// difficulty, finite geometry, and no drink in progress (a
/// drink starting this tick preempts the throw, aiStep order);
/// a due timer that cannot fire (unseen/drinking) re-arms to
/// 60, matching attack_time cycling past 0. Movement is
/// Horizon's, not the inline band: Hold only inside radius 10
/// with `see_time >= 5`, otherwise Approach (no back-off);
/// drinking holds still. Rolls are consumed drink-first, then
/// potion, from one seeded stream. NOT live yet: entities
/// still calls `witch_tick_decision`; adoption replaces that
/// branch (heal fork: inline instant +6 is superseded by
/// the +4 drink-completion heal below, never both) and
/// owes splash instant_health routing to mobs, the 32t
/// drink timer/held metadata, and the new inputs.
#[derive(Clone, Debug, PartialEq)]
pub struct WitchFullInput {
    pub pos: Vec3,
    pub eye_y: f64,
    pub target_feet: Vec3,
    pub target_eye_y: f64,
    pub target_velocity: Vec3,
    pub target_health: f64,
    pub target_is_raider: bool,
    pub target_has_slowness: bool,
    pub target_has_poison: bool,
    pub target_has_weakness: bool,
    pub in_water: bool,
    pub on_fire: bool,
    pub health: f64,
    pub max_health: f64,
    pub has_water_breathing: bool,
    pub has_fire_resistance: bool,
    pub has_speed: bool,
    pub difficulty: Difficulty,
    /// Line of sight to the target this tick.
    pub sees: bool,
    /// Ticks the target has been continuously seen, including
    /// this tick (0 when unseen); Horizon see_time.
    pub see_time: i32,
    /// Attack timer (`e.shoot_cooldown`); <= 0 is due.
    pub shoot_cooldown: i64,
    /// A self-drink is already in progress (32t timer owned
    /// by entities); blocks throw and a new drink start.
    pub drinking: bool,
    pub roll_seed: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WitchFullDecision {
    /// Throw this tick; `potion`/aim are only meaningful then
    /// (aim zeroed, speed 0 otherwise, so a stray read cannot
    /// spawn a NaN/point-blank potion).
    pub throw_potion: bool,
    pub potion: Option<&'static str>,
    /// Splash effect for `potion` (`witch_throw_effect`),
    /// ready for mob_shoot's effect slot; None unless
    /// throwing. Healing is ("instant_health", 0, 1): the
    /// raider-heal arm, NOT a timed effect and NOT the
    /// witch's self-heal.
    pub throw_effect: Option<(&'static str, i32, i32)>,
    pub throw_start: Vec3,
    pub throw_aim: Vec3,
    pub throw_speed: f64,
    pub throw_uncertainty: f64,
    /// Assign to `e.shoot_cooldown`: 60 after a throw or a
    /// due-but-blocked tick, otherwise the input unchanged.
    pub next_shoot_cooldown: i64,
    /// Raider-heal throw: clear the target afterwards
    /// (Horizon `set_ai_target(None)` in witch_attack).
    pub drop_target: bool,
    pub movement: BandMove,
    /// Self-drink STARTING this tick (potion, cooldown ticks);
    /// entities runs the 32t timer, then applies
    /// `witch_drink_effect`. None while already drinking.
    pub drink: Option<(&'static str, i32)>,
    /// Timed effect the starting drink applies ON
    /// COMPLETION (after `drink_ticks`), from
    /// `witch_drink_effect`; None for healing/no drink.
    pub drink_completion_effect: Option<(&'static str, i32, i32)>,
    /// Instant heal the starting drink applies ON
    /// COMPLETION only (+4 for healing, else 0) -- never
    /// on the start tick, and never in addition to the
    /// inline `witch_tick_decision` +6 it supersedes.
    pub drink_completion_heal: f64,
    pub drink_ticks: i32,
    pub radius: f64,
    pub interval_ticks: i32,
}

/// Splash effect a thrown witch potion carries, for
/// mob_shoot's effect slot: every `witch_potion` output
/// maps, anything else is None (fail closed, no guessed
/// effect). Poison/slowness/weakness/instant_damage ticks
/// are the preserved inline Bedrock values; healing is
/// instant_health level I (+4 living / harms undead, the
/// apply_mob_effect contract); regeneration is the base
/// potion's 45s (splash duration = drink duration here).
pub fn witch_throw_effect(
    potion: &str,
) -> Option<(&'static str, i32, i32)> {
    match potion {
        "minecraft:healing" => Some(("instant_health", 0, 1)),
        "minecraft:regeneration" => Some(("regeneration", 0, 900)),
        "minecraft:slowness" => Some(("slowness", 0, 300)),
        "minecraft:poison" => Some(("poison", 0, 400)),
        "minecraft:weakness" => Some(("weakness", 0, 600)),
        "minecraft:harming" => Some(("instant_damage", 0, 1)),
        _ => None,
    }
}

/// What a finished witch drink applies (Horizon drink
/// completion): (effect, amplifier, ticks) for the timed
/// potions, or an instant heal amount for healing. Exactly
/// one of the two is Some/nonzero for a known drink potion.
pub fn witch_drink_effect(
    potion: &str,
) -> (Option<(&'static str, i32, i32)>, f64) {
    match potion {
        "minecraft:water_breathing" =>
            (Some(("water_breathing", 0, 3600)), 0.0),
        "minecraft:fire_resistance" =>
            (Some(("fire_resistance", 0, 3600)), 0.0),
        "minecraft:swiftness" => (Some(("speed", 0, 3600)), 0.0),
        "minecraft:healing" => (None, 4.0),
        _ => (None, 0.0),
    }
}

pub fn witch_full_decision(input: &WitchFullInput) -> WitchFullDecision {
    let mut roll = Roll::new(input.roll_seed);
    let flat = horiz_dist(input.pos, input.target_feet);
    let finite = flat.is_finite()
        && input.pos.is_finite() && input.target_feet.is_finite()
            && input.target_velocity.is_finite()
        && input.eye_y.is_finite() && input.target_eye_y.is_finite()
        && input.target_health.is_finite();
    // aiStep drink runs before the ranged goal: a drink
    // starting now sets the drinking flag the throw checks.
    let drink = if input.drinking {
        None
    } else {
        witch_drink(
            input.in_water,
            input.on_fire,
            input.health,
            input.max_health,
            // Speed drink needs a real far target; a corrupt
            // distance must not read as "far".
            if flat.is_finite() { Some(flat) } else { None },
            input.has_water_breathing,
            input.has_fire_resistance,
            input.has_speed,
            &mut roll,
        )
    };
    let due = input.shoot_cooldown <= 0;
    let throw_due = due && input.sees && !input.drinking
        && drink.is_none() && input.difficulty > PEACEFUL && finite;
    // Finite-but-extreme geometry passes `finite` (flat is
    // pos->target only) yet overflows the aim: a huge target
    // velocity makes xd²/flat inf, opposite ±1e308 heights
    // make yd inf. Never hand entities a non-finite potion
    // spawn, like blaze/ghast; the due timer still re-arms
    // below, so the cadence is kept without a throw.
    let throw_spec = throw_due.then(|| {
        witch_throw_aim(
            input.pos,
            input.eye_y,
            input.target_feet,
            input.target_eye_y,
            input.target_velocity,
        )
    }).filter(|(start, aim, speed)| {
        start.is_finite() && aim.is_finite() && speed.is_finite()
    });
    let throw_potion = throw_spec.is_some();
    let (potion, throw_start, throw_aim, throw_speed) =
        if let Some((start, aim, speed)) = throw_spec {
            let potion = witch_potion(
                flat,
                input.target_health,
                input.target_is_raider,
                input.target_has_slowness,
                input.target_has_poison,
                input.target_has_weakness,
                &mut roll,
            );
            (Some(potion), start, aim, speed)
        } else {
            (None, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0), 0.0)
        };
    let (drink_completion_effect, drink_completion_heal) =
        match drink {
            Some((p, _)) => witch_drink_effect(p),
            None => (None, 0.0),
        };
    WitchFullDecision {
        throw_potion,
        potion,
        throw_effect: potion.and_then(witch_throw_effect),
        throw_start,
        throw_aim,
        throw_speed,
        throw_uncertainty: WITCH_THROW_UNCERTAINTY,
        // Due-but-blocked (unseen/drinking/drink-start) re-arms
        // like Horizon attack_time; peaceful/corrupt geometry
        // leave the timer alone rather than cycling it.
        next_shoot_cooldown: if due && input.difficulty > PEACEFUL
            && finite
        {
            WITCH_INTERVAL as i64
        } else {
            input.shoot_cooldown
        },
        drop_target: throw_potion && input.target_is_raider,
        movement: if input.drinking || drink.is_some() {
            BandMove::Hold
        } else if finite && flat <= WITCH_RADIUS
            && input.sees && input.see_time >= 5
        {
            BandMove::Hold
        } else {
            BandMove::Approach
        },
        drink,
        drink_completion_effect,
        drink_completion_heal,
        drink_ticks: WITCH_DRINK_TICKS,
        radius: WITCH_RADIUS,
        interval_ticks: WITCH_INTERVAL,
    }
}

/// Drowned trident shot spec (aim + speed + uncertainty), the
/// projectile half of `zombie_family_tick_decision::throw_trident`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrownedTridentSpec {
    pub start: Vec3,
    pub aim: Vec3,
    pub speed: f64,
    pub uncertainty: f64,
}

pub fn drowned_trident_spec(
    shooter_feet: Vec3,
    shooter_eye_y: f64,
    target_feet: Vec3,
    target_height: f64,
    difficulty: Difficulty,
) -> DrownedTridentSpec {
    let (start, aim) =
        drowned_trident_aim(shooter_feet, shooter_eye_y, target_feet, target_height);
    DrownedTridentSpec {
        start,
        aim,
        speed: SKELETON_ARROW_SPEED,
        uncertainty: ranged_uncertainty(difficulty),
    }
}

/// Drowned trident tick, adoption form (WAVE20): the throw
/// gate delegated to the live `zombie_family_tick_decision`
/// (sight + held `minecraft:trident` + due cooldown +
/// non-peaceful, no distance gate — WAVE12), plus the two
/// things the bool left entities to hand-derive wrong: the
/// cooldown to assign and the projectile spec.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrownedTridentAdoptionDecision {
    pub throw_trident: bool,
    /// Assign to `e.shoot_cooldown` unconditionally, after
    /// entities' per-tick decrement: 40
    /// (`DROWNED_TRIDENT_INTERVAL_TICKS`, Horizon
    /// `RangedAttack(1.0, 40, 40, 10.0)`) on a throw, so
    /// the next throw is exactly 40 ticks later — not the
    /// hand-assigned 60 live today — and the input echoed
    /// untouched otherwise, so storing it back can neither
    /// free nor re-lock the timer. Due-but-unseen echoes
    /// <= 0 (first seen tick throws, as live; no Horizon
    /// re-arm claimed, WAVE20 header).
    pub next_shoot_cooldown: i64,
    /// Projectile spec on the throw tick only (no-lead
    /// lower-third aim, speed 1.6, uncertainty
    /// 14-4*difficulty); `None` otherwise, so a stale spec
    /// can never be spawned off a no-throw tick. Damage is
    /// deliberately absent: not evidenced in-file, so
    /// entities' value stays its call.
    pub spec: Option<DrownedTridentSpec>,
    /// Horizon interval/radius, echoed for the adopter's
    /// movement branch: `radius` 10 only stops movement
    /// once seen >= 5t, it never gates the throw. This
    /// decision takes no see_time, so realising the stop
    /// is still owed to entities.
    pub interval_ticks: i64,
    pub radius: f64,
}

/// One drowned trident tick for adoption. `tdist`/`sees`/
/// `shoot_cooldown`/`held_item` are exactly the live
/// branch's inputs (cooldown AFTER the per-tick
/// decrement); geometry feeds `drowned_trident_spec` and
/// fails closed — non-finite positions/eye/height, or an
/// aim that overflows to non-finite, never throw, where
/// the live bool would have mob_shot a NaN trident.
/// NOT live: entities still reads the bool, hand-assigns
/// 60 and mob_shoots inline (WAVE20 header).
#[allow(clippy::too_many_arguments)]
pub fn drowned_trident_adoption_decision(
    difficulty: Difficulty,
    tdist: f64,
    sees: bool,
    shoot_cooldown: i64,
    held_item: Option<&str>,
    shooter_feet: Vec3,
    shooter_eye_y: f64,
    target_feet: Vec3,
    target_height: f64,
) -> DrownedTridentAdoptionDecision {
    let gated = zombie_family_tick_decision(
        "drowned", difficulty, false, false, false, false,
        tdist, sees, shoot_cooldown, held_item, 0, 0,
    )
    .throw_trident;
    let spec = gated.then(|| {
        drowned_trident_spec(
            shooter_feet, shooter_eye_y, target_feet,
            target_height, difficulty,
        )
    });
    let spec = spec.filter(|s| {
        s.start.is_finite() && s.aim.is_finite()
            && s.speed.is_finite()
            && s.uncertainty.is_finite()
    });
    let throw_trident = spec.is_some();
    DrownedTridentAdoptionDecision {
        throw_trident,
        next_shoot_cooldown: if throw_trident {
            DROWNED_TRIDENT_INTERVAL_TICKS
        } else {
            shoot_cooldown
        },
        spec,
        interval_ticks: DROWNED_TRIDENT_INTERVAL_TICKS,
        radius: DROWNED_TRIDENT_RADIUS,
    }
}

/// Zombie reinforcement: caller supplies the mob's reinforcement
/// attribute chance and its roll; `Some(offset)` = spawn a
/// reinforcement at pos + offset (caller clamps y to ground).
pub fn zombie_reinforcement_decision(
    reinforcement_chance: f64,
    roll01: f64,
    roll_seed: u64,
) -> Option<Vec3> {
    let chance = if reinforcement_chance.is_finite() {
        reinforcement_chance.clamp(0.0, 1.0)
    } else {
        0.0
    };
    roll_below(roll01, chance)
        .then(|| zombie_reinforcement_offset(&mut Roll::new(roll_seed)))
}

/// Evoker summon gate from a seed (the adopted
/// `evoker_tick_decision` applies the same
/// `nextInt(8)+1 > vexes` rule to entities' roll01).
pub fn evoker_summon_decision(vexes_nearby: i32, roll_seed: u64) -> bool {
    evoker_can_summon(vexes_nearby, &mut Roll::new(roll_seed))
}

/// Explosion verdict: damage + knockback impact + charged head
/// drop, over `explosion_damage` / `explosion_impact`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExplosionDecision {
    pub damage: f64,
    pub impact: f64,
    pub head_drop_if_killed: Option<&'static str>,
}

pub fn explosion_decision(
    power: f64,
    distance: f64,
    exposure: f64,
    difficulty: Difficulty,
    victim_short: &str,
    charged_creeper: bool,
) -> ExplosionDecision {
    ExplosionDecision {
        damage: explosion_damage(power, distance, exposure, difficulty),
        impact: explosion_impact(power, distance, exposure),
        head_drop_if_killed: charged_creeper
            .then(|| charged_creeper_head_drop(victim_short))
            .flatten(),
    }
}

/// Silverfish hurt verdict: wake delay for infested blocks, and
/// whether a named block is an infested host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SilverfishWakeDecision {
    pub wake_delay_ticks: Option<i32>,
    pub infested_host: bool,
    /// Each woken block breaks with this chance to stop the chain.
    pub chain_stop_chance: f64,
}

pub fn silverfish_wake_decision(
    block_name: &str,
    hurt_this_tick: bool,
) -> SilverfishWakeDecision {
    SilverfishWakeDecision {
        wake_delay_ticks: hurt_this_tick.then_some(SILVERFISH_WAKE_DELAY),
        infested_host: is_infested_host(block_name),
        chain_stop_chance: 0.5,
    }
}

/// Piglin provocation verdict for a container/gold block the
/// player just opened or broke (group anger radius/duration).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PiglinProvokeDecision {
    pub provokes: bool,
    pub anger_ticks: i32,
    pub aggro_radius: f64,
}

pub fn piglin_provoke_decision(block_name: Option<&str>) -> PiglinProvokeDecision {
    PiglinProvokeDecision {
        provokes: block_name.is_some_and(|n| {
            piglin_container_provokes(n) || piglin_gold_block_provokes(n)
        }),
        anger_ticks: PIGLIN_ANGER_TICKS,
        aggro_radius: PIGLIN_AGGRO_RADIUS,
    }
}

/// Wither steering + head positions + powered/break-box verdict.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WitherSteerDecision {
    pub velocity: Vec3,
    pub head_positions: [Vec3; 3],
    pub powered: bool,
    pub break_box: [i32; 3],
    pub skull_power: f64,
    /// Blue dangerous skull; roll consumed only when firing.
    pub dangerous_skull: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn wither_steer_decision(
    pos: Vec3,
    velocity: Vec3,
    target: Option<Vec3>,
    health: f64,
    max_health: f64,
    body_yaw_deg: f64,
    scale: f64,
    firing_skull: bool,
    roll_seed: u64,
) -> WitherSteerDecision {
    let powered = wither_powered(health, max_health);
    WitherSteerDecision {
        velocity: wither_steer(pos, velocity, target, powered),
        head_positions: [
            wither_head_pos(pos, body_yaw_deg, 0, scale),
            wither_head_pos(pos, body_yaw_deg, 1, scale),
            wither_head_pos(pos, body_yaw_deg, 2, scale),
        ],
        powered,
        break_box: WITHER_BREAK_BOX,
        skull_power: WITHER_SKULL_POWER,
        dangerous_skull: firing_skull
            && wither_dangerous_skull(&mut Roll::new(roll_seed)),
    }
}

/// Dragon per-tick extras beside the phase machine: crystal
/// healing, perched breath cadence, contact damage, death XP.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragonExtras {
    pub crystal_heal_due: bool,
    pub crystal_heal_amount: f64,
    pub breath_due: bool,
    pub breath_damage: f64,
    pub breath_ticks: i32,
    pub contact_damage: f64,
    pub xp_on_death: i32,
}

pub fn dragon_extras(
    age: u64,
    crystals_connected: i32,
    perched: bool,
    difficulty: Difficulty,
    first_kill: bool,
) -> DragonExtras {
    let crystal_heal_due = age > 0
        && crystals_connected > 0
        && age % DRAGON_CRYSTAL_HEAL_INTERVAL as u64 == 0;
    DragonExtras {
        crystal_heal_due,
        // +1 per connected crystal beam, on the due tick
        // only; 0 off-cadence / with no crystal, so the
        // amount alone can never heal.
        crystal_heal_amount: if crystal_heal_due {
            crystals_connected as f64
                * DRAGON_CRYSTAL_HEAL_AMOUNT
        } else {
            0.0
        },
        // Peaceful/negative difficulty: no breath cadence,
        // matching the live cloud gate and contact damage
        // 0; crystal healing above stays ungated.
        breath_due: perched
            && difficulty > 0
            && age > 0
            && age % DRAGON_BREATH_INTERVAL as u64 == 0,
        breath_damage: DRAGON_BREATH_DAMAGE,
        breath_ticks: DRAGON_BREATH_TICKS,
        contact_damage: dragon_contact_damage(difficulty),
        xp_on_death: dragon_xp(first_kill),
    }
}

/// Creaking extras beside the brain: alert/freeze gates, resin,
/// despawn, heart signal, damageability, illager fright.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreakingExtrasInput<'a> {
    pub difficulty: Difficulty,
    pub player_dist: Option<f64>,
    pub survival_or_adventure: bool,
    pub look_dot: f64,
    pub line_of_sight: bool,
    pub carved_pumpkin: bool,
    pub heart_linked: bool,
    pub player_caused_hit: bool,
    pub night: bool,
    pub resin_cooldown_ready: bool,
    pub heart_active: bool,
    pub dist_to_heart: f64,
    pub heart_broken: bool,
    pub void_or_kill: bool,
    pub nearby_short: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreakingExtras {
    pub alerts: bool,
    pub frozen: bool,
    pub resin_due: bool,
    pub resin_clumps: (i32, i32),
    pub resin_cooldown_ticks: i32,
    pub despawn: bool,
    pub heart_signal: i32,
    pub damageable: bool,
    pub melee_damage: f64,
    pub frightens_nearby: bool,
    pub alert_range: f64,
    pub leash_range: f64,
}

pub fn creaking_extras(input: &CreakingExtrasInput) -> CreakingExtras {
    let in_view = creaking_in_view(input.look_dot, input.line_of_sight);
    CreakingExtras {
        alerts: input.player_dist.is_some_and(|d| {
            creaking_alerts(d, input.survival_or_adventure, in_view)
        }),
        // Freeze needs an observer inside the 32-block
        // leash scale, like the live
        // `creaking_observer_freezes`; look/LOS alone
        // froze it for a player at any distance (or
        // none). Alert stays the tighter 12-block gate.
        frozen: input.player_dist.is_some_and(|d| {
            valid_dist(d) && d <= CREAKING_LEASH_RANGE
        }) && creaking_frozen(
            input.survival_or_adventure,
            in_view,
            input.carved_pumpkin,
        ),
        resin_due: creaking_resin_due(
            input.heart_linked,
            input.player_caused_hit,
            input.night,
            input.resin_cooldown_ready,
        ),
        resin_clumps: CREAKING_RESIN_CLUMPS,
        resin_cooldown_ticks: CREAKING_RESIN_COOLDOWN_TICKS,
        despawn: creaking_despawn(
            input.heart_linked,
            input.heart_active,
            input.dist_to_heart,
            input.heart_broken,
        ),
        heart_signal: creaking_heart_signal(input.dist_to_heart),
        damageable: creaking_damageable(input.heart_linked, input.void_or_kill),
        melee_damage: creaking_damage(input.difficulty),
        frightens_nearby: input.nearby_short.is_some_and(creaking_frightens),
        alert_range: CREAKING_ALERT_RANGE,
        leash_range: CREAKING_LEASH_RANGE,
    }
}

/// Breeze extras beside the tick/leap decisions: burst block
/// interaction, deflection, leap caps, drops.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BreezeExtras {
    pub burst_interacts: bool,
    pub deflects_projectile: bool,
    pub wind_charge_hurts: bool,
    pub leap_max_xz: f64,
    pub leap_max_y: f64,
    pub burst_power: f64,
    pub player_burst_power: f64,
    pub fall_immune: bool,
    pub rod_drop: (i32, i32),
    pub wind_charge_damage: f64,
}

pub fn breeze_extras(
    difficulty: Difficulty,
    block: Option<&str>,
    mob_griefing: bool,
    projectile: Option<&str>,
    wind_charge_by_breeze: bool,
    in_lava: bool,
) -> BreezeExtras {
    BreezeExtras {
        burst_interacts: block
            .is_some_and(|b| breeze_burst_interacts(b, mob_griefing)),
        deflects_projectile: projectile.is_some_and(breeze_deflects),
        wind_charge_hurts: breeze_wind_charge_hurts(wind_charge_by_breeze),
        leap_max_xz: BREEZE_LEAP_MAX_XZ,
        leap_max_y: breeze_leap_max_y(in_lava),
        burst_power: BREEZE_BURST_POWER,
        player_burst_power: PLAYER_WIND_BURST_POWER,
        fall_immune: BREEZE_FALL_DAMAGE_IMMUNE,
        rod_drop: BREEZE_ROD_DROP,
        wind_charge_damage: breeze_wind_charge_damage(difficulty),
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_adoption_prep {
    use super::*;

    #[test]
    fn skeleton_draw_shoot_cycle_matches_inline() {
        // Unseen mid-draw: vanilla/BowGoal keeps drawing (the
        // bow is NOT lowered on a 1-tick LOS loss), charge keeps
        // counting, pose already dirty-free. Unseen with no draw
        // started never starts blind.
        let d = skeleton_tick_decision("skeleton", NORMAL, 10.0, false, 5, 0);
        assert_eq!(d.action, SkeletonAction::Drawing);
        assert_eq!(d.next_charge, 6);
        assert!(!d.pose_dirty);
        // Horizon BowAttack: unseen => see_time <= 0 < 20,
        // so movement is nav_move_to_entity (Approach),
        // never a blind strafe — even mid-draw.
        assert_eq!(d.movement, BandMove::Approach);
        let d = skeleton_tick_decision("skeleton", NORMAL, 10.0, false, 0, 0);
        assert_eq!((d.action, d.next_charge),
                   (SkeletonAction::LowerBow, 0));
        // Hidden past the draw+60 cancel cap lowers the bow;
        // re-sight at pull > 20 (only reachable hidden) shoots.
        let d = skeleton_tick_decision("skeleton", NORMAL, 10.0, false, 79, 0);
        assert_eq!((d.action, d.next_charge),
                   (SkeletonAction::Drawing, 80));
        let d = skeleton_tick_decision("skeleton", NORMAL, 10.0, false, 80, 0);
        assert_eq!((d.action, d.next_charge, d.pose_dirty),
                   (SkeletonAction::LowerBow, 0, true));
        let d = skeleton_tick_decision("skeleton", NORMAL, 10.0, true, 25, 0);
        assert_eq!(d.action, SkeletonAction::Shoot);
        // Hidden hold never overrides range/peaceful/cooldown.
        for (diff, td, cd) in [(NORMAL, 15.0, 0), (PEACEFUL, 10.0, 0),
                               (NORMAL, 10.0, 7)] {
            let d = skeleton_tick_decision("skeleton", diff, td, false, 5, cd);
            assert_eq!((d.action, d.next_charge),
                       (SkeletonAction::LowerBow, 0));
        }
        // Draw: pose dirty only on the first draw tick.
        let d = skeleton_tick_decision("skeleton", NORMAL, 10.0, true, 0, 0);
        assert_eq!((d.action, d.next_charge, d.pose_dirty),
                   (SkeletonAction::Drawing, 1, true));
        let d = skeleton_tick_decision("skeleton", NORMAL, 10.0, true, 1, 0);
        assert_eq!((d.action, d.next_charge, d.pose_dirty),
                   (SkeletonAction::Drawing, 2, false));
        // Charge 19 -> 20 still drawing; the shot leaves the
        // tick AFTER charge reaches 20 (vanilla ticksUsingItem
        // >= 20, as in BowGoal). Cooldown is the vanilla
        // post-shot interval (draw not subtracted): 40 / hard 20.
        let d = skeleton_tick_decision("skeleton", NORMAL, 10.0, true, 19, 0);
        assert_eq!((d.action, d.next_charge),
                   (SkeletonAction::Drawing, 20));
        let d = skeleton_tick_decision("skeleton", NORMAL, 10.0, true, 20, 0);
        assert_eq!(d.action, SkeletonAction::Shoot);
        assert_eq!(d.next_shoot_cooldown, 40);
        assert_eq!(d.arrow_damage, 3.0);
        let d = skeleton_tick_decision("skeleton", HARD, 10.0, true, 20, 0);
        assert_eq!(d.next_shoot_cooldown, 20);
        assert_eq!(d.arrow_damage, 4.0);
        // Bogged vanilla interval 70 normal / 50 hard (adopted
        // delta; inline gave it the skeleton values). Effect
        // names are minecraft:-prefixed (entities strips it).
        let d = skeleton_tick_decision("bogged", NORMAL, 10.0, true, 20, 0);
        assert_eq!(d.next_shoot_cooldown, 70);
        assert_eq!(d.effect, Some(("minecraft:poison", 100)));
        let d = skeleton_tick_decision("bogged", HARD, 10.0, true, 20, 0);
        assert_eq!(d.next_shoot_cooldown, 50);
        let d = skeleton_tick_decision("stray", EASY, 10.0, true, 20, 0);
        assert_eq!(d.effect, Some(("minecraft:slowness", 600)));
        assert_eq!(d.arrow_damage, 2.0);
        // Movement band: approach >12, back off <4 only not drawing.
        // Unseen inside the band approaches too (Horizon
        // see_time gate, above); seen inside it strafes.
        assert_eq!(skeleton_tick_decision("skeleton", NORMAL, 10.0, false, 0, 0)
            .movement, BandMove::Approach);
        assert_eq!(skeleton_tick_decision("skeleton", NORMAL, 3.0, false, 0, 0)
            .movement, BandMove::Approach);
        assert_eq!(skeleton_tick_decision("skeleton", NORMAL, 10.0, true, 0, 0)
            .movement, BandMove::Strafe);
        assert_eq!(skeleton_tick_decision("skeleton", NORMAL, 13.0, true, 0, 0)
            .movement, BandMove::Approach);
        assert_eq!(skeleton_tick_decision("skeleton", NORMAL, 3.0, true, 0, 5)
            .movement, BandMove::BackOff);
        assert_eq!(skeleton_tick_decision("skeleton", NORMAL, 3.0, true, 3, 0)
            .movement, BandMove::Strafe);
        // Cooling down never draws even with sight.
        let d = skeleton_tick_decision("skeleton", NORMAL, 10.0, true, 0, 7);
        assert_eq!(d.action, SkeletonAction::LowerBow);
        assert_eq!(d.next_shoot_cooldown, 7);
    }

    #[test]
    fn spider_acquire_leap_climb() {
        assert!(!spider_can_acquire_now(true, true));
        assert!(spider_can_acquire_now(true, false));
        assert!(spider_can_acquire_now(false, true));
        // Leap: 2<tdist<5, grounded, roll<0.05, 0.5 toward + 0.4 up.
        let d = spider_tick_decision("spider", NORMAL, Vec3::new(0.0, 64.0, 0.0),
            Vec3::new(3.0, 64.0, 4.0), 5.0 - 0.1, true, 0.01);
        let v = d.leap_velocity.expect("leap");
        assert!((v[0] - 0.3).abs() < 1e-9 && v[1] == 0.4
            && (v[2] - 0.4).abs() < 1e-9);
        for (td, ground, roll) in [(2.0, true, 0.0), (5.0, true, 0.0),
                                   (3.0, false, 0.0), (3.0, true, 0.05)] {
            assert!(spider_tick_decision("spider", NORMAL, Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(3.0, 0.0, 0.0), td, ground, roll).leap_velocity.is_none());
        }
        // Poison rides the leaf / spider_full_decision, not
        // this struct.
        assert_eq!(cave_spider_poison_ticks(HARD), 300);
        assert_eq!(spider_climb_decision("spider", true), Some(0.2));
        assert_eq!(spider_climb_decision("cave_spider", true), Some(0.2));
        assert_eq!(spider_climb_decision("spider", false), None);
        assert_eq!(spider_climb_decision("zombie", true), None);
    }

    #[test]
    fn witch_throw_drink_band() {
        let d = witch_tick_decision(10.0, true, 0, 26.0, 26.0, 0,
            true, Some(20.0), 1.0, 1.0, 1.0);
        assert!(d.throw_potion);
        assert_eq!(d.throw_effect, Some(("poison", 0, 400)));
        assert_eq!(d.next_shoot_cooldown, 60);
        assert_eq!(d.movement, BandMove::Hold);
        // Slowness beyond 8 when target not healthy; weakness/harm close.
        assert_eq!(witch_tick_decision(9.0, true, 0, 26.0, 26.0, 0,
            true, Some(10.0), 1.0, 1.0, 1.0).throw_effect,
            Some(("slowness", 0, 300)));
        assert_eq!(witch_tick_decision(5.0, true, 0, 26.0, 26.0, 0,
            true, Some(10.0), 1.0, 1.0, 0.1).throw_effect,
            Some(("weakness", 0, 600)));
        assert_eq!(witch_tick_decision(5.0, true, 0, 26.0, 26.0, 0,
            true, Some(10.0), 1.0, 1.0, 0.9).throw_effect,
            Some(("instant_damage", 0, 1)));
        // No throw: out of range / no LOS / cooling. Band edges.
        assert!(!witch_tick_decision(12.0, true, 0, 26.0, 26.0, 0,
            true, Some(20.0), 1.0, 1.0, 1.0).throw_potion);
        assert!(!witch_tick_decision(10.0, false, 0, 26.0, 26.0, 0,
            true, Some(20.0), 1.0, 1.0, 1.0).throw_potion);
        assert_eq!(witch_tick_decision(5.0, true, 9, 26.0, 26.0, 0,
            true, Some(20.0), 1.0, 1.0, 1.0).movement, BandMove::BackOff);
        assert_eq!(witch_tick_decision(11.5, true, 9, 26.0, 26.0, 0,
            true, Some(20.0), 1.0, 1.0, 1.0).movement, BandMove::Approach);
        // Drinks: fire p<0.05, heal +6 p<0.01 below half only.
        let d = witch_tick_decision(10.0, true, 9, 10.0, 26.0, 100,
            true, Some(20.0), 0.01, 0.001, 1.0);
        assert!(d.drink_fire_resistance && d.drink_heal == 6.0);
        let d = witch_tick_decision(10.0, true, 9, 20.0, 26.0, 100,
            true, Some(20.0), 0.5, 0.001, 1.0);
        assert!(!d.drink_fire_resistance && d.drink_heal == 0.0);
        // Dead/corrupt-health witch: no throw, no drinks --
        // the +6 heal must not resurrect a corpse on its
        // death tick (same alive gate as wither/shulker).
        // Every roll is in firing range, so only the gate
        // stops them; movement band is unchanged.
        for hp in [0.0, -5.0, f64::NAN, f64::INFINITY] {
            let d = witch_tick_decision(10.0, true, 0, hp, 26.0, 100,
                true, Some(20.0), 0.01, 0.001, 0.1);
            assert!(!d.throw_potion && d.throw_effect.is_none());
            assert!(!d.drink_fire_resistance && d.drink_heal == 0.0);
            assert_eq!(d.movement, BandMove::Hold);
        }
        // Living low-health witch unchanged: heal still fires.
        assert_eq!(witch_tick_decision(10.0, true, 9, 1.0, 26.0, 0,
            true, Some(20.0), 1.0, 0.001, 1.0).drink_heal, 6.0);
        assert!(witch_put_potion_away(Some("minecraft:splash_potion"), 29));
        assert!(!witch_put_potion_away(Some("minecraft:splash_potion"), 30));
        assert!(!witch_put_potion_away(None, 0));
    }

    #[test]
    fn witch_full_adoption_gates() {
        let base = WitchFullInput {
            pos: Vec3::new(0.0, 64.0, 0.0), eye_y: 65.62,
            target_feet: Vec3::new(5.0, 64.0, 0.0), target_eye_y: 65.62,
            target_velocity: Vec3::new(0.0, 0.0, 0.0), target_health: 20.0,
            target_is_raider: false, target_has_slowness: false,
            target_has_poison: false, target_has_weakness: false,
            in_water: false, on_fire: false, health: 26.0,
            max_health: 26.0, has_water_breathing: false,
            has_fire_resistance: false, has_speed: false,
            difficulty: NORMAL, sees: true, see_time: 5,
            shoot_cooldown: 0, drinking: false, roll_seed: 5,
        };
        // Due + seen + in radius + see_time>=5: throw, re-arm
        // 60, hold. Poison on a healthy target inside 8.
        let d = witch_full_decision(&base);
        assert!(d.throw_potion && !d.drop_target);
        assert_eq!(d.potion, Some("minecraft:poison"));
        assert_eq!(d.next_shoot_cooldown, 60);
        assert_eq!(d.movement, BandMove::Hold);
        assert!(d.throw_speed > 0.0 && d.drink.is_none());
        assert_eq!(d.throw_effect, Some(("poison", 0, 400)));
        assert_eq!((d.drink_completion_effect,
                    d.drink_completion_heal), (None, 0.0));
        // Unseen due tick: no throw, timer still re-arms
        // (Horizon attack_time cycles), approach, zeroed aim.
        let d = witch_full_decision(&WitchFullInput {
            sees: false, see_time: 0, ..base.clone() });
        assert!(!d.throw_potion && d.potion.is_none());
        assert!(d.throw_effect.is_none());
        assert_eq!(d.next_shoot_cooldown, 60);
        assert_eq!(d.movement, BandMove::Approach);
        assert_eq!((d.throw_aim, d.throw_speed), (Vec3::new(0.0, 0.0, 0.0), 0.0));
        // Cooling / peaceful / corrupt: no throw; only the
        // cooling timer is left counting, peaceful and NaN
        // geometry do not cycle the timer.
        let d = witch_full_decision(&WitchFullInput {
            shoot_cooldown: 30, ..base.clone() });
        assert!(!d.throw_potion && d.next_shoot_cooldown == 30);
        let d = witch_full_decision(&WitchFullInput {
            difficulty: PEACEFUL, ..base.clone() });
        assert!(!d.throw_potion && d.next_shoot_cooldown == 0);
        let d = witch_full_decision(&WitchFullInput {
            target_feet: Vec3::new(f64::NAN, 64.0, 0.0), ..base.clone() });
        assert!(!d.throw_potion && d.next_shoot_cooldown == 0);
        assert_eq!(d.movement, BandMove::Approach);
        // See-time gate: seen but <5 ticks inside radius
        // still approaches (Horizon nav), throw unaffected.
        let d = witch_full_decision(&WitchFullInput {
            see_time: 4, shoot_cooldown: 30, ..base.clone() });
        assert_eq!(d.movement, BandMove::Approach);
        // Already drinking: no throw, no new drink, hold,
        // due timer re-arms.
        let d = witch_full_decision(&WitchFullInput {
            drinking: true, on_fire: true, ..base.clone() });
        assert!(!d.throw_potion && d.drink.is_none());
        assert_eq!(d.next_shoot_cooldown, 60);
        assert_eq!(d.movement, BandMove::Hold);
        // Drink starting this tick (seed 80 fire roll <0.15)
        // preempts the due throw and holds her still.
        let d = witch_full_decision(&WitchFullInput {
            on_fire: true, roll_seed: 80, ..base.clone() });
        assert_eq!(d.drink, Some(("minecraft:fire_resistance", 0)));
        assert_eq!(d.drink_completion_effect,
                   Some(("fire_resistance", 0, 3600)));
        assert_eq!(d.drink_completion_heal, 0.0);
        assert!(!d.throw_potion && d.next_shoot_cooldown == 60);
        assert_eq!(d.movement, BandMove::Hold);
        // Raider heal throw drops the target afterwards.
        let d = witch_full_decision(&WitchFullInput {
            target_is_raider: true, target_health: 3.0,
            ..base.clone() });
        assert!(d.throw_potion && d.drop_target);
        assert_eq!(d.potion, Some("minecraft:healing"));
        // Heal fork, thrown arm: instant_health for the
        // raider, not a timed effect, not self-heal.
        assert_eq!(d.throw_effect, Some(("instant_health", 0, 1)));
        assert_eq!(d.drink_completion_heal, 0.0);
        // Healthier raider: regeneration arm, still drops.
        let d = witch_full_decision(&WitchFullInput {
            target_is_raider: true, target_health: 10.0,
            ..base.clone() });
        assert_eq!(d.potion, Some("minecraft:regeneration"));
        assert_eq!(d.throw_effect, Some(("regeneration", 0, 900)));
        assert!(d.drop_target);
        // Heal fork, self arm: hurt witch (seed 80 roll
        // <0.05) starts a healing drink; +4 lands only on
        // completion, throw preempted, no timed effect.
        // This supersedes the inline instant +6 -- the
        // surface carries no second heal to stack.
        let d = witch_full_decision(&WitchFullInput {
            health: 20.0, roll_seed: 80, ..base.clone() });
        assert_eq!(d.drink, Some(("minecraft:healing", 0)));
        assert_eq!(d.drink_completion_heal, 4.0);
        assert!(d.drink_completion_effect.is_none());
        assert!(!d.throw_potion && d.throw_effect.is_none());
        // Every witch_potion output maps; unknown fails
        // closed instead of guessing an effect.
        for (potion, effect) in [
            ("minecraft:slowness", ("slowness", 0, 300)),
            ("minecraft:poison", ("poison", 0, 400)),
            ("minecraft:weakness", ("weakness", 0, 600)),
            ("minecraft:harming", ("instant_damage", 0, 1)),
        ] {
            assert_eq!(witch_throw_effect(potion), Some(effect));
        }
        assert_eq!(witch_throw_effect("minecraft:strength"), None);
        assert_eq!(witch_throw_effect(""), None);
        // Drink completion effects (Horizon): 3600t timed,
        // healing is an instant +4, unknown applies nothing.
        assert_eq!(witch_drink_effect("minecraft:fire_resistance"),
                   (Some(("fire_resistance", 0, 3600)), 0.0));
        assert_eq!(witch_drink_effect("minecraft:swiftness"),
                   (Some(("speed", 0, 3600)), 0.0));
        assert_eq!(witch_drink_effect("minecraft:healing"),
                   (None, 4.0));
        assert_eq!(witch_drink_effect("minecraft:harming"),
                   (None, 0.0));
    }

    #[test]
    fn guardian_beam_and_elder_curse() {
        // Normal guardian: 80t charge (inline 60 was early, flagged).
        let d = guardian_tick_decision(false, NORMAL, 10.0, true, 59);
        assert_eq!((d.next_charge, d.beam_damage), (60, None));
        // Magic is a portion of this tick's beam only: a
        // charging tick reports 0, never a preview to split.
        assert_eq!(d.beam_magic, 0.0);
        let d = guardian_tick_decision(false, NORMAL, 10.0, true, 79);
        assert_eq!((d.next_charge, d.beam_damage), (0, Some(6.0)));
        assert_eq!(d.beam_magic, 1.0);
        assert_eq!(d.movement, BandMove::Hold);
        // Elder: 60t, damage 5/8/12, magic +2.
        let d = guardian_tick_decision(true, HARD, 13.0, true, 59);
        assert_eq!(d.beam_damage, Some(12.0));
        assert_eq!(d.beam_magic, 5.0);
        assert_eq!(d.movement, BandMove::Approach);
        assert_eq!(guardian_tick_decision(true, EASY, 10.0, true, 59)
            .beam_damage, Some(5.0));
        assert_eq!(guardian_tick_decision(false, HARD, 10.0, true, 79)
            .beam_damage, Some(9.0));
        // Lose sight / out of 16: charge resets, no beam.
        let d = guardian_tick_decision(false, NORMAL, 10.0, false, 40);
        assert_eq!((d.next_charge, d.beam_damage), (0, None));
        assert_eq!(guardian_tick_decision(false, NORMAL, 16.0, true, 40)
            .next_charge, 0);
        // Target keeping: normal drops inside 3, elder never.
        assert!(!guardian_tick_decision(false, NORMAL, 3.0, true, 0)
            .keeps_target);
        assert!(guardian_tick_decision(true, NORMAL, 1.0, true, 0)
            .keeps_target);
        // The drop ends the beam: even a full charge neither
        // fires point-blank nor accrues on the drop tick.
        let d = guardian_tick_decision(false, NORMAL, 2.0, true, 79);
        assert!(!d.keeps_target);
        assert_eq!((d.next_charge, d.beam_damage, d.beam_magic),
                   (0, None, 0.0));
        assert_eq!(guardian_tick_decision(false, NORMAL, 2.0, true, 40)
            .next_charge, 0);
        // Elder point-blank still beams (it keeps the target).
        let d = guardian_tick_decision(true, NORMAL, 1.0, true, 59);
        assert_eq!((d.beam_damage, d.beam_magic), (Some(8.0), 3.0));
        // Curse pulse: phase by runtime id, never tick 0.
        assert!(elder_curse_due(1205, 5));
        assert!(!elder_curse_due(1205, 6));
        assert!(!elder_curse_due(0, 0));
        assert!(elder_curse_due(2400, 1200));
    }

    #[test]
    fn shulker_vanilla_cadence() {
        let d = shulker_tick_decision(10.0, true, 0, 3);
        assert!(d.fire_bullet && d.peek_open);
        assert_eq!(d.next_shoot_cooldown, 50); // 20 + 3*10
        // No movement field: entities holds shulkers in place
        // (deleted in the unconsumed-field triage; peek_open is
        // the OWED field that remains).
        assert_eq!(shulker_tick_decision(10.0, true, 0, 0)
            .next_shoot_cooldown, 20);
        assert_eq!(shulker_tick_decision(10.0, true, 0, 9)
            .next_shoot_cooldown, 110);
        // Cooling / no LOS / at-or-beyond 20: no fire, shell state.
        assert!(!shulker_tick_decision(10.0, true, 5, 0).fire_bullet);
        assert!(!shulker_tick_decision(10.0, false, 0, 0).fire_bullet);
        // LOS gates the bullet, not the peek: shell stays open
        // (armor 0) for an in-range target behind a wall.
        assert!(shulker_tick_decision(10.0, false, 0, 0).peek_open);
        let d = shulker_tick_decision(20.0, true, 0, 0);
        assert!(!d.fire_bullet && !d.peek_open);
        assert!(shulker_tick_decision(19.9, true, 5, 0).peek_open);
    }

    #[test]
    fn wither_charge_skull_regen() {
        // Charging window (age < 220): no skulls even in range.
        // Charge state itself is HostileMachine::WitherCharge.
        let d = wither_tick_decision(100, 100.0, 300.0, 10.0, true, 0, 0.0);
        assert!(!d.fire_skull);
        assert!(wither_powered(100.0, 300.0)); // leaf, live
        let d = wither_tick_decision(220, 300.0, 300.0, 10.0, true, 0, 0.5);
        assert!(d.fire_skull);
        assert_eq!(d.next_shoot_cooldown, 40);
        assert!(!d.dangerous_skull);
        // Dangerous skull only on fire with roll < 0.001.
        assert!(wither_tick_decision(300, 300.0, 300.0, 10.0, true, 0, 0.0005)
            .dangerous_skull);
        assert!(!wither_tick_decision(300, 300.0, 300.0, 25.0, true, 0, 0.0)
            .fire_skull); // beyond skull radius 20
        assert!(!wither_tick_decision(300, 300.0, 300.0, 10.0, false, 0, 0.0)
            .fire_skull);
        // Regen every 20t when hurt and not charging.
        assert!(wither_tick_decision(300, 299.0, 300.0, 30.0, false, 0, 1.0)
            .regen_due);
        assert!(!wither_tick_decision(301, 299.0, 300.0, 30.0, false, 0, 1.0)
            .regen_due);
        assert!(!wither_tick_decision(300, 300.0, 300.0, 30.0, false, 0, 1.0)
            .regen_due);
        assert_eq!(wither_tick_decision(300, 300.0, 300.0, 19.5, true, 0, 1.0)
            .movement, BandMove::Approach);
        assert_eq!(wither_tick_decision(300, 300.0, 300.0, 10.0, true, 0, 1.0)
            .movement, BandMove::Strafe);
    }

    #[test]
    fn warden_anger_sonic_investigate() {
        // No second decay here (entities decayed earlier this
        // tick) and no anger field to wire back: sonic only.
        let d = warden_tick_decision(20, 80, 10.0, true, 0);
        assert!(d.sonic_boom);
        assert_eq!(d.next_shoot_cooldown, 100);
        assert_eq!(d.sonic_damage, 10.0);
        // Below 80 (already decayed): no sonic.
        let d = warden_tick_decision(21, 79, 10.0, true, 0);
        assert!(!d.sonic_boom);
        // Sonic band is strict 4<tdist<16 with LOS and cooldown ready.
        for (td, sees, cd) in [(4.0, true, 0), (16.0, true, 0),
                               (10.0, false, 0), (10.0, true, 3)] {
            assert!(!warden_tick_decision(21, 100, td, sees, cd).sonic_boom);
        }
        assert_eq!(warden_investigate(false, 10, Vec3::new(0.0, 64.0, 0.0),
            Some(Vec3::new(5.0, 64.0, 0.0))), Some(Vec3::new(5.0, 64.0, 0.0)));
        assert_eq!(warden_investigate(true, 10, Vec3::new(0.0, 0.0, 0.0),
            Some(Vec3::new(5.0, 0.0, 0.0))), None);
        assert_eq!(warden_investigate(false, 0, Vec3::new(0.0, 0.0, 0.0),
            Some(Vec3::new(5.0, 0.0, 0.0))), None);
        assert_eq!(warden_investigate(false, 10, Vec3::new(0.0, 0.0, 0.0),
            Some(Vec3::new(1.0, 9.0, 0.0))), None); // horizontal only
    }

    #[test]
    fn dragon_cycle_matches_inline() {
        // Circling: target on radius-40 ring, 2% lerp, yaw set.
        let d = dragon_tick_decision(1, Vec3::new(0.0, 84.0, 0.0), 123.0);
        assert_eq!(d.flight, DragonFlight::Circling);
        let angle = 0.01f64;
        assert!((d.target[0] - angle.cos() * 40.0).abs() < 1e-9);
        assert!((d.next_position[0] - d.target[0] * 0.02).abs() < 1e-9);
        assert!(d.yaw != 123.0 && (0.0..360.0).contains(&d.yaw));
        // Perch window 800..1000, leaving 1000..1200, yaw untouched.
        let d = dragon_tick_decision(800, Vec3::new(10.0, 80.0, 10.0), 45.0);
        assert_eq!(d.flight, DragonFlight::Perching);
        assert_eq!(d.target, Vec3::new(0.5, 66.0, 0.5));
        assert_eq!(d.yaw, 45.0);
        assert!((d.next_position[1] - (80.0 + (66.0 - 80.0) * 0.02)).abs() < 1e-9);
        let d = dragon_tick_decision(1000, Vec3::new(0.0, 66.0, 0.0), 45.0);
        assert_eq!(d.flight, DragonFlight::Leaving);
        assert_eq!(d.target, Vec3::new(40.0, 84.0, 0.0));
        // Cycle wraps at 1200: 1999 is cycle 799 (last circling
        // tick), 2000 is cycle 800 (first perching tick).
        assert_eq!(dragon_tick_decision(1200, Vec3::new(0.0, 0.0, 0.0), 0.0).flight,
                   DragonFlight::Circling);
        assert_eq!(dragon_tick_decision(1999, Vec3::new(0.0, 0.0, 0.0), 0.0).flight,
                   DragonFlight::Circling);
        assert_eq!(dragon_tick_decision(2000, Vec3::new(0.0, 0.0, 0.0), 0.0).flight,
                   DragonFlight::Perching);
    }

    #[test]
    fn creaking_freeze_despawn() {
        assert_eq!(creaking_tick_decision(Some((false, 5.0)), None),
                   CreakingTick::Despawn); // heart inactive (dawn)
        assert_eq!(creaking_tick_decision(Some((true, 32.1)), Some(7)),
                   CreakingTick::Despawn); // past leash, even if observed
        assert_eq!(creaking_tick_decision(Some((true, 32.0)), Some(7)),
                   CreakingTick::Freeze { observer: 7 });
        assert_eq!(creaking_tick_decision(Some((true, 5.0)), None),
                   CreakingTick::Proceed);
        assert_eq!(creaking_tick_decision(None, None),
                   CreakingTick::Proceed); // unlinked never despawns
        assert_eq!(creaking_tick_decision(None, Some(3)),
                   CreakingTick::Freeze { observer: 3 });
        // Observer test: gamemode, 32 range, dot strictly > 0.5, LOS.
        assert!(creaking_observer_freezes(0, 10.0, 0.6, true));
        assert!(creaking_observer_freezes(2, 32.0, 1.0, true));
        assert!(!creaking_observer_freezes(1, 10.0, 1.0, true));
        assert!(!creaking_observer_freezes(3, 10.0, 1.0, true));
        assert!(!creaking_observer_freezes(0, 32.1, 1.0, true));
        assert!(!creaking_observer_freezes(0, 10.0, 0.5, true));
        assert!(!creaking_observer_freezes(0, 10.0, 1.0, false));
    }

    #[test]
    fn breeze_fire_and_leap() {
        let d = breeze_tick_decision(HARD, 10.0, true, 0);
        assert!(d.fire_wind_charge);
        assert_eq!(d.next_shoot_cooldown, 30);
        assert_eq!(d.damage, 1.5);
        assert_eq!(d.movement, BandMove::Strafe);
        assert_eq!(breeze_tick_decision(NORMAL, 13.0, true, 0).movement,
                   BandMove::Approach);
        assert!(!breeze_tick_decision(NORMAL, 16.0, true, 0)
            .fire_wind_charge);
        assert!(!breeze_tick_decision(NORMAL, 10.0, false, 0)
            .fire_wind_charge);
        assert!(!breeze_tick_decision(NORMAL, 10.0, true, 4)
            .fire_wind_charge);
        // Leap: gate closed leaves cooldown untouched.
        let d = breeze_leap_decision(false, 1.0, 5, false, false, 0.1, 0.0);
        assert_eq!(d.next_hop_cooldown, 5);
        assert!(d.leap_velocity.is_none() && !d.damp_horizontal);
        // Counting down: damp horizontal.
        let d = breeze_leap_decision(true, 1.0, 5, false, false, 0.1, 0.0);
        assert_eq!(d.next_hop_cooldown, 4);
        assert!(d.leap_velocity.is_none() && d.damp_horizontal);
        // Leap tick: vy 0.85, horizontal want*6 clamped, cd 10 (2 hurt).
        // Epsilon compare: -0.05*6 is -0.30000000000000004 in f64,
        // so exact equality with -0.3 can never hold.
        let d = breeze_leap_decision(true, 1.0, 1, false, false, 0.5, -0.05);
        assert_eq!(d.next_hop_cooldown, 10);
        let v = d.leap_velocity.expect("leap");
        assert!((v[0] - 0.9).abs() < 1e-9 && (v[1] - 0.85).abs() < 1e-9
            && (v[2] - -0.3).abs() < 1e-9);
        let d = breeze_leap_decision(true, 1.0, 0, true, true, 0.0, 0.0);
        assert_eq!(d.next_hop_cooldown, 2);
        assert_eq!(d.leap_velocity, Some(Vec3::new(0.0, 0.42, 0.0))); // lava hop
    }

    #[test]
    fn adopted_core_audit_gaps() {
        // Skeleton: range/peaceful re-gated in-core, charge clamped.
        let d = skeleton_tick_decision("skeleton", NORMAL, 15.0, true, 19, 0);
        assert_eq!(d.action, SkeletonAction::LowerBow);
        let d = skeleton_tick_decision("skeleton", PEACEFUL, 10.0, true, 19, 0);
        assert_eq!(d.action, SkeletonAction::LowerBow);
        assert_eq!(d.arrow_damage, 0.0);
        let d = skeleton_tick_decision("skeleton", NORMAL, 10.0, true, -5, 0);
        assert_eq!((d.action, d.next_charge), (SkeletonAction::Drawing, 1));
        assert_eq!(skeleton_tick_decision("skeleton", NORMAL, 3.0, true, -1, 5)
            .movement, BandMove::BackOff);
        // Guardian: peaceful is not hard; negative charge clamped.
        // The magic split is gated with the total (was 3.0 here).
        let d = guardian_tick_decision(true, PEACEFUL, 10.0, true, 59);
        assert_eq!((d.next_charge, d.beam_damage, d.beam_magic),
                   (0, None, 0.0));
        assert_eq!(hostile_attack_spec("elder_guardian", PEACEFUL, 1, true)
            .special_damage, Some(0.0));
        assert_eq!(guardian_tick_decision(false, NORMAL, 10.0, true, -3)
            .next_charge, 1);
        // Breeze: peaceful never fires (damage already 0 there).
        assert!(!breeze_tick_decision(PEACEFUL, 10.0, true, 0)
            .fire_wind_charge);
        // Wither: floored age == charge tick must not regen
        // every tick; first real regen phase after it does.
        assert!(!wither_tick_decision(220, 299.0, 300.0, 30.0, false, 0, 1.0)
            .regen_due);
        assert!(wither_tick_decision(240, 299.0, 300.0, 30.0, false, 0, 1.0)
            .regen_due);
        // Warden: no double decay, no sonic below hostile anger,
        // negative/over-max anger clamped for the gate.
        assert!(warden_tick_decision(20, 81, 10.0, true, 0).sonic_boom);
        assert!(!warden_tick_decision(21, 79, 10.0, true, 0).sonic_boom);
        assert!(!warden_tick_decision(21, -5, 10.0, true, 0).sonic_boom);
        // Breeze leap: NaN desired speed is gate-closed, not a leap.
        let d = breeze_leap_decision(true, f64::NAN, 0, false, false, 0.1, 0.0);
        assert!(d.leap_velocity.is_none() && !d.damp_horizontal);
        assert_eq!(d.next_hop_cooldown, 0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_dead_core_audit {
    use super::*;

    #[test]
    fn invalid_geometry_and_rolls_fail_closed() {
        // Bow power / arrow damage are bounded for any input.
        assert_eq!(bow_power(-10), 0.0);
        assert_eq!(bow_power(10_000), 1.0);
        let shot = skeleton_arrow("skeleton", Vec3::new(0.0, 0.0, 0.0), 1.62,
            Vec3::new(10.0, 0.0, 0.0), 1.8, f64::NAN, NORMAL, 0.0);
        assert!(shot.base_damage.is_finite() && shot.base_damage < 1.0);
        // Explosion: NaN/negative/inf inputs deal nothing, never NaN.
        for (p, d, e) in [(3.0, f64::NAN, 1.0), (3.0, -1.0, 1.0),
                          (f64::NAN, 0.0, 1.0), (3.0, 0.0, f64::INFINITY),
                          (f64::INFINITY, 0.0, 1.0)] {
            assert_eq!(explosion_damage(p, d, e, HARD), 0.0);
            assert_eq!(explosion_impact(p, d, e), 0.0);
        }
        assert_eq!(explosion_damage(3.0, 0.0, 2.0, NORMAL), 43.0);
        // Finite-but-huge power: radius/product overflow to
        // inf must fail closed, not deal infinite damage
        // (1e308 overflows radius itself, 1e307 only the
        // damage product; impact stays the clamped 1.0
        // point-blank value for the latter).
        assert_eq!(explosion_damage(1e308, 0.0, 1.0, HARD), 0.0);
        assert_eq!(explosion_impact(1e308, 0.0, 1.0), 0.0);
        assert_eq!(explosion_damage(1e307, 0.0, 1.0, HARD), 0.0);
        assert_eq!(explosion_impact(1e307, 0.0, 1.0), 1.0);
        // Adopted cores: NaN/negative tdist never fires.
        let d = skeleton_tick_decision("skeleton", NORMAL, f64::NAN, true, 19, 0);
        assert_eq!(d.action, SkeletonAction::LowerBow);
        assert_eq!(d.movement, BandMove::Approach);
        assert!(!witch_tick_decision(-1.0, true, 0, 26.0, 26.0, 0,
            true, Some(20.0), -1.0, -1.0, -1.0).throw_potion);
        assert!(!shulker_tick_decision(-1.0, true, 0, 0).fire_bullet);
        assert!(!breeze_tick_decision(NORMAL, -1.0, true, 0).fire_wind_charge);
        let d = wither_tick_decision(300, 300.0, 300.0, -1.0, true, 0, -1.0);
        assert!(!d.fire_skull && !d.dangerous_skull);
        assert!(spider_tick_decision("spider", NORMAL, Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(3.0, 0.0, 0.0), 3.0, true, -1.0).leap_velocity.is_none());
        assert!(!creaking_observer_freezes(0, -1.0, 1.0, true));
        assert!(!creaking_alerts(-1.0, true, true));
        // Negative rolls are not successes (witch drinks / weakness).
        let d = witch_tick_decision(5.0, true, 0, 1.0, 26.0, 100,
            true, Some(1.0), -1.0, -1.0, -1.0);
        assert!(!d.drink_fire_resistance && d.drink_heal == 0.0);
        assert_eq!(d.throw_effect, Some(("instant_damage", 0, 1)));
    }

    #[test]
    fn counters_saturate_instead_of_overflowing() {
        // Adopted charge counters at i32::MAX still resolve.
        assert_eq!(skeleton_tick_decision("skeleton", NORMAL, 10.0, true,
            i32::MAX, 0).action, SkeletonAction::Shoot);
        assert_eq!(guardian_tick_decision(false, NORMAL, 10.0, true,
            i32::MAX).beam_damage, Some(6.0));
        let d = breeze_leap_decision(true, 1.0, i64::MIN, false, false,
            f64::NAN, f64::INFINITY);
        assert_eq!(d.leap_velocity, Some(Vec3::new(0.0, 0.85, 0.0)));
        // Warden anger: gains clamp, decay never runs backwards
        // or wraps on a huge tick span (adopted via entities).
        assert_eq!(warden_anger_after(i32::MAX, i32::MAX), WARDEN_MAX_ANGER);
        assert_eq!(warden_anger_after(10, -50), 0);
        assert_eq!(warden_anger_decay(80, -10_000), 80);
        assert_eq!(warden_anger_decay(80, i64::MAX), 0);
        assert_eq!(warden_anger_decay(999, 0), WARDEN_MAX_ANGER);
        assert!(warden_tick_decision(0, 999, 10.0, true, 0).sonic_boom);
        // Dead state machines at their edges.
        let mut ghast = GhastShoot {
            charge: 25,
            ..GhastShoot::default()
        };
        assert!(matches!(ghast.tick(Vec3::new(0.0, 70.0, 0.0), 4.0, 0.0,
            Vec3::new(0.0, 64.0, 20.0), 1.8, true), GhastAction::Fire { .. }));
        let mut roll = Roll::new(3);
        // Absence burns no cadence (live shulker core).
        assert!(!shulker_tick_decision(100.0, true, 20, 0).fire_bullet);
        let mut blaze = BlazeVolley::default();
        blaze.charging = true;
        assert_eq!(blaze.tick(Vec3::new(0.0, 0.0, 0.0), 1.8, Vec3::new(1.0, 0.0, 0.0), 1.8,
            true, 48.0, &mut roll), BlazeAction::Melee);
        assert!(!blaze.charging);
        // Creeper default is the un-primed state, fraction bounded.
        let mut fuse = CreeperFuse::default();
        assert_eq!((fuse.swell, fuse.direction), (0, -1));
        fuse.swell = 999;
        assert_eq!(fuse.swell_fraction(), 1.0);
    }

    #[test]
    fn dead_core_numeric_edges() {
        let mut roll = Roll::new(7);
        assert!(!evoker_can_summon(-1, &mut roll));
        assert!(phantom_anchor_y(f64::NAN, 63, &mut roll) >= 64);
        assert!(phantom_anchor_y(1e30, 63, &mut roll) > 63);
        assert!(matches!(cube_spawn_size(f64::NAN, &mut roll), 1 | 2 | 4));
        assert!(!wither_powered(0.0, 0.0));
        assert!(!wither_powered(f64::NAN, 300.0));
        assert_eq!(shulker_teleport_chance(1.0, 0.0), 0.0);
        // Killing blow: a dead shulker never teleports
        // (WAVE25); a survived below-half hit still does.
        assert_eq!(shulker_teleport_chance(0.0, 30.0), 0.0);
        assert_eq!(shulker_teleport_chance(-5.0, 30.0), 0.0);
        assert_eq!(shulker_teleport_chance(14.0, 30.0), 0.3);
        assert_eq!(shulker_teleport_chance(15.0, 30.0), 0.0);
        let mut charge = WitherCharge { ticks_left: 999 };
        assert!((charge.health_fraction() - 1.0 / 3.0).abs() < 1e-9);
        charge.ticks_left = -5;
        assert!((charge.health_fraction() - 1.0).abs() < 1e-9);
        // Sonic particles: bounded list, empty on NaN geometry.
        assert!(warden_sonic_particles(Vec3::new(0.0, 0.0, 0.0), Vec3::new(10_000.0, 0.0, 0.0)).len() <= 38);
        assert!(warden_sonic_particles(Vec3::new(0.0, 0.0, 0.0), Vec3::new(f64::NAN, 0.0, 0.0)).is_empty());
        // Creaking signal: inf/NaN read 0, never overflow-panic.
        assert_eq!(creaking_heart_signal(f64::INFINITY), 0);
        assert_eq!(creaking_heart_signal(f64::NAN), 0);
        let mut brain = CreakingBrain { alerted: true };
        assert_eq!(brain.tick(Some(f64::NAN), true, true), CreakingAction::Calm);
        assert!(!breeze_tick_decision(NORMAL, f64::NAN, true, 0)
            .fire_wind_charge);
    }

    #[test]
    fn piglin_edges() {
        // Chest boats are per-wood ids; unnamespaced lookalikes are not.
        assert!(piglin_container_provokes("minecraft:oak_chest_boat"));
        assert!(piglin_container_provokes("minecraft:dark_oak_chest_boat"));
        assert!(!piglin_container_provokes("oak_chest_boat"));
        assert!(!piglin_container_provokes("minecraft:boat"));
        // Provoke entry point agrees with the leaf cores.
        assert!(piglin_provoke_decision(Some("minecraft:chest")).provokes);
        assert!(!piglin_provoke_decision(Some("minecraft:hopper")).provokes);
        assert!(!piglin_provoke_decision(None).provokes);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh114_remaining_species {
    use super::*;

    #[test]
    fn skeleton_cycle_60_and_creeper_vanilla_damage() {
        assert_eq!(SKELETON_SHOT_CYCLE_TICKS, 60);
        assert_eq!(skeleton_attack_interval("skeleton", NORMAL), 40);
        // Tick-simulate entities' order (decrement
        // shoot_cooldown BEFORE the decision): first shot on
        // tick 21, then exactly 60t shot-to-shot on normal,
        // 40t on hard (20 wait + 20 draw), bogged 90t.
        for (short, diff, first, cycle) in [
            ("skeleton", NORMAL, 21, 60),
            ("skeleton", HARD, 21, 40),
            ("bogged", NORMAL, 21, 90),
        ] {
            let (mut charge, mut cd, mut shots) = (0, 0i64, Vec::new());
            for tick in 1..=300 {
                if cd > 0 { cd -= 1; }
                let d = skeleton_tick_decision(
                    short, diff, 10.0, true, charge, cd);
                charge = d.next_charge;
                if d.action == SkeletonAction::Shoot {
                    shots.push(tick);
                    cd = d.next_shoot_cooldown;
                }
            }
            assert_eq!(shots[0], first, "{short} first shot");
            assert_eq!(shots[1] - shots[0], cycle, "{short} cycle");
            assert_eq!(shots[2] - shots[1], cycle, "{short} cycle 2");
        }
        // Creeper: prime inside 3, explode exactly on fuse
        // tick 30 (not 29/31), power 3.
        let (mut fuse, mut exploded_at) = (0i64, None);
        for tick in 1..=40 {
            let c = creeper_tick_decision(
                fuse, false, false, NORMAL, Some((2.0, true)), false);
            fuse = c.next_fuse;
            if let CreeperTickAction::Explode(spec) = c.action {
                assert_eq!(spec.power, 3.0);
                exploded_at = Some(tick);
                break;
            }
        }
        assert_eq!(exploded_at, Some(30));
        // Vanilla creeper maxima, not inflated (explosion_damage
        // leaf; the decision carries no max_damage field).
        for (diff, want) in [(EASY, 22.5), (NORMAL, 43.0), (HARD, 64.5)] {
            let c = creeper_tick_decision(0, false, false, diff,
                Some((2.0, true)), false);
            assert_eq!(c.action, CreeperTickAction::Primed);
            assert_eq!(explosion_damage(3.0, 0.0, 1.0, diff), want);
        }
        // 3..7 band does not start a fuse; it only keeps one.
        let c = creeper_tick_decision(0, false, false, NORMAL,
            Some((5.0, true)), false);
        assert_eq!(c.action, CreeperTickAction::Approach);
        assert_eq!(c.next_fuse, 0);
        let c = creeper_tick_decision(10, false, false, NORMAL,
            Some((5.0, true)), false);
        assert_eq!(c.action, CreeperTickAction::Swelling);
        assert_eq!(c.next_fuse, 11);
        let c = creeper_tick_decision(10, false, false, NORMAL,
            Some((8.0, true)), false);
        assert_eq!(c.action, CreeperTickAction::Defusing);
        // Ignited, targetless: explodes at fuse 30, power 3.
        let c = creeper_tick_decision(29, true, false, NORMAL, None, false);
        match c.action {
            CreeperTickAction::Explode(spec) => {
                assert_eq!(spec.power, 3.0);
                assert!(!spec.in_water);
            }
            other => panic!("expected explode, got {other:?}"),
        }
        // Peaceful / NaN never prime; a stored peaceful fuse
        // drains 1/tick instead of staying swollen.
        assert_eq!(creeper_tick_decision(0, true, false, PEACEFUL,
            None, false).action, CreeperTickAction::Idle);
        let c = creeper_tick_decision(10, true, false, PEACEFUL,
            None, false);
        assert_eq!((c.action, c.next_fuse),
                   (CreeperTickAction::Defusing, 9));
        let c = creeper_tick_decision(1, false, false, PEACEFUL,
            Some((2.0, true)), false);
        assert_eq!((c.action, c.next_fuse),
                   (CreeperTickAction::Defusing, 0));
        assert_eq!(creeper_tick_decision(0, false, false, NORMAL,
            Some((f64::NAN, true)), false).action,
            CreeperTickAction::Approach);
    }

    #[test]
    fn blaze_ghast_pillager_cadences() {
        // Blaze: charge start, then volley via delegated machine.
        let d = blaze_tick_decision(0, 0, Vec3::new(0.0, 0.0, 0.0), 1.8,
            Vec3::new(10.0, 0.0, 0.0), 1.8, true, 0, -0.5, 7);
        assert_eq!(d.action, BlazeAction::ChargeStart);
        assert_eq!((d.next_step, d.next_time), (1, 60));
        // charging/fall_vy surface in BlazeMachineTick (below).
        assert_eq!(blaze_fall_vy(-0.5), -0.3);
        assert_eq!(blaze_fall_vy(0.5), 0.5);
        // Corrupt vy never reaches the assigned velocity.
        assert_eq!(blaze_fall_vy(f64::NAN), 0.0);
        assert_eq!(blaze_fall_vy(f64::INFINITY), 0.0);
        assert_eq!(blaze_fall_vy(f64::NEG_INFINITY), 0.0);
        // Ghast: warn 10, fire 20, charge -40 (40t cooldown).
        let d = ghast_tick_decision(9, Vec3::new(0.0, 70.0, 0.0), 4.0, 0.0,
            Vec3::new(0.0, 64.0, 20.0), 1.8, true, NORMAL,
            i64::from(GHAST_DEFAULT_EXPLOSION_POWER));
        assert_eq!(d.action, GhastAction::Warn);
        let d = ghast_tick_decision(19, Vec3::new(0.0, 70.0, 0.0), 4.0, 0.0,
            Vec3::new(0.0, 64.0, 20.0), 1.8, true, NORMAL,
            i64::from(GHAST_DEFAULT_EXPLOSION_POWER));
        assert!(matches!(d.action, GhastAction::Fire { power: 1, .. }));
        assert_eq!(d.next_charge, -40);
        // Pillager: 25t charge, shoot, inline 35 cooldown kept.
        let d = pillager_tick_decision(10.0, true, 24, 0, NORMAL);
        assert!(d.shoot && d.next_shoot_cooldown == 35);
        assert_eq!(d.arrow_damage, 4.0);
        assert!(!pillager_tick_decision(10.0, false, 24, 0, NORMAL).shoot);
    }

    #[test]
    fn evoker_ravager_phantom_cube() {
        let d = evoker_tick_decision(Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0), true,
            0, NORMAL, 0, false, 0.0, 3);
        assert_eq!(d.spell, Some(EvokerSpell::Vexes));
        assert_eq!(d.vex_count, 3);
        assert_eq!(d.next_shoot_cooldown, 340);
        let d = evoker_tick_decision(Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0), true,
            0, NORMAL, 8, false, 0.0, 3);
        assert_eq!(d.spell, Some(EvokerSpell::Fangs));
        assert_eq!(d.fangs.len(), 16);
        // Ravager shield stun -> roar on stun end (blind/
        // stunned verdicts surface in RavagerMachineTick).
        let d = ravager_tick_decision(0, 0, 0, Some(0.1));
        assert!(d.next_stun == 39 && d.immobile);
        let d = ravager_tick_decision(0, 1, 0, None);
        assert!(d.roar_fired && d.next_roar == 20);
        // Phantom swoop + cat flee.
        let d = phantom_tick_decision(false, 1, true, 64.0, 63,
            None, 0, 5);
        assert!(d.start_swoop && phantom_damage(0) == 6.0);
        let d = phantom_tick_decision(false, 1, true, 64.0, 63,
            Some(4.0), 0, 5);
        assert!(d.flee_cat && !d.start_swoop);
        // Cube: small slime harmless (folded into damage),
        // size-4 splits.
        let d = cube_tick_decision("slime", 1, NORMAL, true, true, 0, 15, 9);
        assert!(d.melee_damage == 0.0 && d.hop);
        assert_eq!(d.split_count, 0);
        let d = cube_tick_decision("magma_cube", 4, HARD, true, true,
            5, 15, 9);
        assert_eq!(d.melee_damage, 6.0);
        assert!((2..=4).contains(&d.split_count));
    }

    #[test]
    fn zombie_piglin_small_and_target_gate() {
        let d = zombie_family_tick_decision("husk", NORMAL, false,
            false, true, false, 5.0, true, 0, None, 0, 0);
        assert_eq!(d.hit_effect, Some(("hunger", 600)));
        let d = zombie_family_tick_decision("drowned", NORMAL, false,
            false, true, false, 10.0, true, 0,
            Some("minecraft:trident"), 0, 0);
        assert!(d.throw_trident);
        // Horizon RangedAttack has no firing-distance gate:
        // point-blank and past the old inline 16-block cap both
        // throw while seen and off cooldown; sight, cooldown,
        // held trident, peaceful and corrupt distance still gate.
        let throw_at = |tdist: f64, sees: bool, cd: i64,
                        held: Option<&str>, diff: Difficulty| {
            zombie_family_tick_decision("drowned", diff, false,
                false, false, true, tdist, sees, cd, held, 0, 0)
                .throw_trident
        };
        assert!(throw_at(2.0, true, 0, Some("minecraft:trident"), NORMAL));
        assert!(throw_at(25.0, true, 0, Some("minecraft:trident"), NORMAL));
        assert!(!throw_at(10.0, false, 0, Some("minecraft:trident"), NORMAL));
        assert!(!throw_at(10.0, true, 1, Some("minecraft:trident"), NORMAL));
        assert!(!throw_at(10.0, true, 0, None, NORMAL));
        assert!(!throw_at(10.0, true, 0, Some("minecraft:trident"), PEACEFUL));
        assert!(!throw_at(f64::NAN, true, 0, Some("minecraft:trident"), NORMAL));
        assert_eq!(DROWNED_TRIDENT_INTERVAL_TICKS, 40);
        assert_eq!(DROWNED_TRIDENT_RADIUS, 10.0);
        assert!(!drowned_can_attack(true, false)); // leaf, live
        // Door/speed/conversion behaviours: leaves, not fields.
        assert!(can_break_doors("zombie", HARD, false));
        assert_eq!(BABY_ZOMBIE_SPEED_MULT, 1.5);
        assert_eq!(ZOMBIE_TO_DROWNED_TICKS, 600);
        let d = piglin_hostility_tick_decision("piglin", false, false,
            0, false, Some("minecraft:soul_torch"),
            Some("zoglin"), false, 300);
        assert!(d.hostile_to_player);
        // Flee/barter/zombify: leaves for the fallback path.
        assert!(piglin_barters("piglin", false));
        assert!(piglin_flees_mob("piglin", false, "zoglin"));
        assert!(!piglin_flees_block("piglin", true,
            "minecraft:soul_torch")); // hostile: no block fear
        assert!(piglin_zombify_due("piglin", false, 300));
        let d = small_hostile_tick_decision("vindicator", 0,
            Some("Johnny"), false, false);
        assert!(d.johnny && !d.expired);
        assert!(small_hostile_tick_decision("endermite", 2401,
            None, false, false).expired);
        assert!(!hostile_target_gate("iron_golem", "creeper", NORMAL));
        assert!(!hostile_target_gate("zombie", "player", PEACEFUL));
        assert!(hostile_target_gate("wither", "player", PEACEFUL));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave2_entry_points {
    use super::*;

    fn input(short: &'static str) -> HostileMachineInput<'static> {
        HostileMachineInput {
            short,
            pos: Vec3::new(0.0, 64.0, 0.0),
            eye_y: 65.62,
            target: Some(Vec3::new(10.0, 64.0, 0.0)),
            sees: true,
            health: 20.0,
            max_health: 20.0,
            roll_seed: 42,
            ..Default::default()
        }
    }

    #[test]
    fn machine_dispatch_and_bow_fuller_cycle() {
        assert_eq!(HostileMachine::for_short("witch", NORMAL, false).kind(), "none");
        assert_eq!(HostileMachine::for_short("creeper", NORMAL, true).kind(), "creeper");
        // BowGoal: draws 20t, shoots once, then waits the 40t
        // interval (60t shot-to-shot, not the stateless shortcut).
        let mut m = HostileMachine::for_short("skeleton", NORMAL, false);
        let inp = input("skeleton");
        let mut shoots = 0;
        let mut strafed = false;
        for _ in 0..60 {
            if let HostileMachineOutput::Bow(t) = m.tick(&inp) {
                if matches!(t.firing, BowAction::Shoot(_)) {
                    shoots += 1;
                }
                if matches!(t.movement, BowAction::Strafe { .. }) {
                    strafed = true;
                }
            } else {
                panic!("bow machine must output Bow");
            }
        }
        assert_eq!(shoots, 1);
        assert!(strafed); // see-time gate reached
        // Target lost: goal stops, no shot.
        let mut lost = input("skeleton");
        lost.target = None;
        assert!(matches!(
            m.tick(&lost),
            HostileMachineOutput::Bow(BowTick { firing: BowAction::Cooldown, .. })
        ));
    }

    #[test]
    fn machine_creeper_wither_dragon_creaking() {
        // Creeper primes inside 3 and explodes at fuse 30.
        let mut m = HostileMachine::for_short("creeper", NORMAL, false);
        let mut inp = input("creeper");
        inp.target = Some(Vec3::new(2.0, 64.0, 0.0));
        let mut exploded = false;
        for _ in 0..30 {
            if let HostileMachineOutput::Creeper(CreeperAction::Explode(spec)) =
                m.tick(&inp)
            {
                assert_eq!(spec.power, 3.0);
                exploded = true;
            }
        }
        assert!(exploded);
        // Peaceful never primes, and a stored swell drains.
        let mut m = HostileMachine::for_short("creeper", PEACEFUL, false);
        inp.difficulty = PEACEFUL;
        assert!(matches!(
            m.tick(&inp),
            HostileMachineOutput::Creeper(CreeperAction::Swelling { swell: 0, .. })
        ));
        let mut m = HostileMachine::for_short("creeper", NORMAL, false);
        inp.difficulty = NORMAL;
        for _ in 0..5 { let _ = m.tick(&inp); }
        inp.difficulty = PEACEFUL;
        assert!(matches!(
            m.tick(&inp),
            HostileMachineOutput::Creeper(
                CreeperAction::Swelling { swell: 4, direction: -1 })
        ));
        // Wither charge completes exactly at 220.
        let mut m = HostileMachine::for_short("wither", NORMAL, false);
        let inp = input("wither");
        for tick in 1..=220 {
            if let HostileMachineOutput::WitherCharge { complete, invulnerable, .. } =
                m.tick(&inp)
            {
                assert_eq!(complete, tick == 220);
                assert_eq!(invulnerable, tick < 220);
            } else {
                panic!("wither machine must output WitherCharge");
            }
        }
        // Dragon brain leaves circling at the 100t decision point.
        let mut m = HostileMachine::for_short("ender_dragon", NORMAL, false);
        let mut inp = input("ender_dragon");
        inp.health = 200.0;
        inp.max_health = 200.0;
        let mut phase = DragonPhase::Circling;
        for _ in 0..100 {
            if let HostileMachineOutput::Dragon(p) = m.tick(&inp) {
                phase = p;
            }
        }
        assert_ne!(phase, DragonPhase::Circling);
        // Creaking brain: alert+freeze, then calm with no player.
        let mut m = HostileMachine::for_short("creaking", NORMAL, false);
        let mut inp = input("creaking");
        inp.nearest_player_dist = Some(5.0);
        inp.seen_in_view = true;
        inp.frozen = true;
        assert_eq!(
            m.tick(&inp),
            HostileMachineOutput::Creaking(CreakingAction::Freeze)
        );
        inp.nearest_player_dist = None;
        assert_eq!(
            m.tick(&inp),
            HostileMachineOutput::Creaking(CreakingAction::Calm)
        );
    }

    #[test]
    fn machine_blaze_ghast_phantom_creeper_lifecycle() {
        // Blaze: charging + fall_vy adopted into machine output.
        let mut m = HostileMachine::for_short("blaze", NORMAL, false);
        assert!(m.is_active());
        let mut inp = input("blaze");
        inp.velocity = Vec3::new(0.0, -0.5, 0.0);
        match m.tick(&inp) {
            HostileMachineOutput::Blaze(t) => {
                assert_eq!(t.action, BlazeAction::ChargeStart);
                assert!(t.charging && t.fall_vy == -0.3);
            }
            other => panic!("blaze machine output, got {other:?}"),
        }
        // Ghast: face_open adopted; warn at 10, fire at 20.
        let mut m = HostileMachine::for_short("ghast", NORMAL, false);
        let mut inp = input("ghast");
        inp.pos = Vec3::new(0.0, 70.0, 0.0);
        inp.target = Some(Vec3::new(0.0, 64.0, 20.0));
        let mut warned = false;
        let mut fired = false;
        for _ in 0..20 {
            if let HostileMachineOutput::Ghast(t) = m.tick(&inp) {
                warned |= t.action == GhastAction::Warn;
                fired |= matches!(t.action,
                    GhastAction::Fire { power: 1, .. });
                if fired {
                    assert!(!t.face_open); // charge reset to -40
                }
            } else {
                panic!("ghast machine output");
            }
        }
        assert!(warned && fired);
        // Phantom: anchor held stable, scale + flee_cat carried,
        // cat blocks the swoop clock.
        let mut m = HostileMachine::for_short("phantom", NORMAL, false);
        let mut inp = input("phantom");
        inp.size = 2;
        let anchor = match m.tick(&inp) {
            HostileMachineOutput::Phantom(t) => {
                assert!(!t.flee_cat && (t.scale - 1.3).abs() < 1e-9);
                t.anchor_y
            }
            other => panic!("phantom machine output, got {other:?}"),
        };
        assert!((84..=103).contains(&anchor)); // target 64 + 20..39
        inp.roll_seed = 999;
        match m.tick(&inp) {
            HostileMachineOutput::Phantom(t) =>
                assert_eq!(t.anchor_y, anchor),
            other => panic!("phantom machine output, got {other:?}"),
        }
        inp.cat_dist = Some(4.0);
        match m.tick(&inp) {
            HostileMachineOutput::Phantom(t) =>
                assert!(t.flee_cat && !t.start_swoop),
            other => panic!("phantom machine output, got {other:?}"),
        }
        // Creeper: ignited latches targetless, effects ride the
        // spec, set_charged after spawn raises power to 6.
        let mut m = HostileMachine::for_short("creeper", NORMAL, false);
        m.set_charged(true);
        let mut inp = input("creeper");
        inp.target = None;
        inp.ignited = true;
        inp.creeper_effects =
            vec![("minecraft:poison".to_string(), 0, 100)];
        let mut spec = None;
        for _ in 0..30 {
            if let HostileMachineOutput::Creeper(
                CreeperAction::Explode(sp)) = m.tick(&inp)
            {
                spec = Some(sp);
            }
        }
        let spec = spec.expect("ignited creeper explodes");
        assert_eq!(spec.power, 6.0);
        assert_eq!(spec.lingering_effects.len(), 1);
        // Bow difficulty + dragon dying lifecycle setters.
        let mut m = HostileMachine::for_short("skeleton", NORMAL, false);
        m.set_difficulty("skeleton", HARD);
        if let HostileMachine::Bow(goal) = &m {
            assert_eq!(goal.interval_min,
                skeleton_attack_interval("skeleton", HARD));
        } else {
            panic!("bow machine");
        }
        let mut m = HostileMachine::for_short("ender_dragon", NORMAL, false);
        m.dragon_start_dying();
        let inp = input("ender_dragon");
        assert_eq!(m.tick(&inp),
            HostileMachineOutput::Dragon(DragonPhase::Dying));
        assert!(!HostileMachine::for_short("witch", NORMAL, false)
            .is_active());
    }

    #[test]
    fn leaf_damage_attack_spawn_death() {
        // Wither powered: arrow immune, undead attacker shielded.
        let d = hostile_damage_decision(&HostileDamageInput {
            short: "wither",
            health: 100.0,
            max_health: 300.0,
            projectile: Some("minecraft:arrow"),
            ..Default::default()
        });
        assert!(d.powered && d.immune);
        let d = hostile_damage_decision(&HostileDamageInput {
            short: "shulker",
            health: 10.0,
            max_health: 30.0,
            ..Default::default()
        });
        assert_eq!((d.armor, d.teleport_chance), (20.0, 0.3));
        let d = hostile_damage_decision(&HostileDamageInput {
            short: "breeze",
            projectile: Some("minecraft:arrow"),
            fall: true,
            ..Default::default()
        });
        assert!(d.deflect_projectile && d.immune);
        let d = hostile_damage_decision(&HostileDamageInput {
            short: "creaking",
            heart_linked: true,
            ..Default::default()
        });
        assert!(d.immune);
        let d = hostile_damage_decision(&HostileDamageInput {
            short: "ender_dragon",
            explosion: true,
            ..Default::default()
        });
        assert_eq!(d.damage_scale, 0.25);
        // Attack spec: skeleton 60t cycle + live arrow damage
        // table, wither skeleton melee-only (no bow claim),
        // shulker bullet, peaceful 0.
        let s = hostile_attack_spec("skeleton", NORMAL, 1, false);
        assert_eq!(s.shot_cycle_ticks, Some(60));
        assert_eq!(s.projectile_damage, Some(3.0));
        assert_eq!(skeleton_arrow_damage(HARD), 4.0);
        assert_eq!(skeleton_arrow_damage(PEACEFUL), 0.0);
        let s = hostile_attack_spec("wither_skeleton", NORMAL, 1, false);
        assert_eq!(s.hit_effect, Some(("wither", 200)));
        assert_eq!((s.charge_ticks, s.projectile_damage), (None, None));
        let s = hostile_attack_spec("bogged", HARD, 1, false);
        assert_eq!(s.shot_cycle_ticks, Some(70)); // 20 draw + 50 wait
        assert_eq!(s.projectile_effect, Some(("minecraft:poison", 100)));
        let s = hostile_attack_spec("shulker", NORMAL, 1, false);
        assert_eq!(s.projectile_damage, Some(4.0));
        assert_eq!(s.projectile_effect, Some(("levitation", 200)));
        let s = hostile_attack_spec("creaking", PEACEFUL, 1, false);
        assert_eq!(s.melee_damage, Some(0.0));
        // Spawn traits + rolled values + death.
        let t = hostile_spawn_traits("skeleton", 1, false, Some("minecraft:bow"), None);
        assert_eq!(t.uses_bow, Some(true));
        assert_eq!(t.avoid, Some(("wolf", 6.0)));
        let t = hostile_spawn_traits("wither", 1, false, None, None);
        assert_eq!(t.max_health, Some(300.0));
        assert!(t.active_in_peaceful);
        assert!(matches!(
            hostile_spawn_roll("slime", 1.0, 7).cube_size,
            Some(1 | 2 | 4)
        ));
        let d = hostile_death_decision("ender_dragon", NORMAL, true, false, 1, 7);
        assert_eq!(d.xp, Some(12000));
        let d = hostile_death_decision("zombie", NORMAL, false, true, 1, 7);
        assert_eq!(d.head_drop, Some("minecraft:zombie_head"));
        let d = hostile_death_decision("villager", HARD, false, false, 1, 7);
        assert_eq!((d.zombify_chance, d.zombifies), (1.0, true));
    }

    #[test]
    fn leaf_species_fuller_cores() {
        let w = skeleton_weapon_decision(None, None, Some(3.0));
        assert!(!w.uses_bow && w.flee_wolf && w.normal_shot_cycle_ticks == 60);
        let shot = skeleton_shot_spec(
            "stray", Vec3::new(0.0, 0.0, 0.0), 1.62, Vec3::new(10.0, 0.0, 0.0), 1.8, NORMAL,
        );
        assert_eq!(shot.speed, 1.6);
        assert_eq!(shot.effect, Some(("minecraft:slowness", 600)));
        let s = spider_full_decision(
            "cave_spider", HARD, 0.1, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0),
            true, 5,
        );
        assert!(s.can_acquire && !s.gives_up && s.poison_ticks == 300);
        let w = witch_full_decision(&WitchFullInput {
            pos: Vec3::new(0.0, 64.0, 0.0),
            eye_y: 65.62,
            target_feet: Vec3::new(10.0, 64.0, 0.0),
            target_eye_y: 65.62,
            target_velocity: Vec3::new(0.0, 0.0, 0.0),
            target_health: 20.0,
            target_is_raider: false,
            target_has_slowness: false,
            target_has_poison: false,
            target_has_weakness: false,
            in_water: false,
            on_fire: false,
            health: 26.0,
            max_health: 26.0,
            has_water_breathing: false,
            has_fire_resistance: false,
            has_speed: false,
            difficulty: NORMAL,
            sees: true,
            see_time: 5,
            shoot_cooldown: 0,
            drinking: false,
            roll_seed: 5,
        });
        assert!(w.throw_potion);
        assert_eq!(w.potion, Some("minecraft:slowness")); // range >= 8
        assert_eq!(w.next_shoot_cooldown, 60);
        assert_eq!(w.movement, BandMove::Hold);
        assert_eq!(w.throw_uncertainty, 8.0);
        let t = drowned_trident_spec(Vec3::new(0.0, 0.0, 0.0), 1.62, Vec3::new(10.0, 0.0, 0.0), 1.8, HARD);
        assert_eq!((t.speed, t.uncertainty), (1.6, 2.0));
        assert!(zombie_reinforcement_decision(0.1, 0.05, 5).is_some());
        assert!(zombie_reinforcement_decision(0.1, 0.5, 5).is_none());
        assert!(!evoker_summon_decision(8, 5));
        let e = explosion_decision(3.0, 0.0, 1.0, NORMAL, "creeper", true);
        assert_eq!(e.damage, 43.0);
        assert_eq!(e.head_drop_if_killed, Some("minecraft:creeper_head"));
        let s = silverfish_wake_decision("minecraft:stone_bricks", true);
        assert!(s.infested_host && s.wake_delay_ticks == Some(20));
        let p = piglin_provoke_decision(Some("minecraft:gold_block"));
        assert!(p.provokes && p.anger_ticks == 600 && p.aggro_radius == 16.0);
        let w = wither_steer_decision(
            Vec3::new(0.0, 64.0, 0.0), Vec3::new(0.0, 0.0, 0.0), Some(Vec3::new(10.0, 64.0, 0.0)),
            100.0, 300.0, 0.0, 1.0, false, 5,
        );
        assert!(w.powered && !w.dangerous_skull);
        assert_eq!(w.head_positions[0], Vec3::new(0.0, 67.0, 0.0));
        // Warden: no full-decision core (deleted whole); the
        // same verdicts via the live single-owner leaves.
        // Hurt gain = vibration suspect 35 + hurt boost 20.
        let anger = warden_anger_after(
            50, WARDEN_ANGER_VIBRATION + WARDEN_ANGER_HURT_BOOST);
        assert_eq!(anger, 105); // 50 + 35 + 20
        assert_eq!(warden_anger_level(anger), AngerLevel::Angry);
        assert!(anger >= WARDEN_ANGRY_AT); // hostile threshold
        assert!(warden_sonic_in_range(
            Vec3::new(0.0, 64.0, 0.0), Vec3::new(10.0, 64.0, 0.0)));
        assert!(warden_prefers_boom(10.0, false, true));
        assert!(!warden_sonic_particles(
            Vec3::new(0.0, 64.0, 0.0), Vec3::new(10.0, 65.62, 0.0)).is_empty());
        // Darkness constants stay dead-pending a future aura
        // patch (no live aura): pin their values, apply nothing.
        assert_eq!((WARDEN_DARKNESS_RADIUS, WARDEN_DARKNESS_TICKS,
                    WARDEN_DARKNESS_REAPPLY_AT), (20.0, 260, 200));
        assert_eq!((WARDEN_EMERGE_TICKS, WARDEN_SONIC_SOUND_DELAY),
                   (134, 34));
        let d = dragon_extras(20, 3, true, NORMAL, false);
        assert!(d.crystal_heal_due && d.breath_due && d.xp_on_death == 500);
        let c = creaking_extras(&CreakingExtrasInput {
            difficulty: NORMAL,
            player_dist: Some(5.0),
            survival_or_adventure: true,
            look_dot: 1.0,
            line_of_sight: true,
            carved_pumpkin: false,
            heart_linked: true,
            player_caused_hit: true,
            night: true,
            resin_cooldown_ready: true,
            heart_active: true,
            dist_to_heart: 16.0,
            heart_broken: false,
            void_or_kill: false,
            nearby_short: Some("pillager"),
        });
        assert!(c.alerts && c.frozen && c.resin_due && !c.damageable);
        assert_eq!(c.heart_signal, 8); // 15 - floor(16/32*15)
        assert!(c.frightens_nearby);
        let b = breeze_extras(
            HARD,
            Some("minecraft:oak_door"),
            true,
            Some("minecraft:wind_charge"),
            true,
            true,
        );
        assert!(b.burst_interacts && !b.deflects_projectile);
        assert!(!b.wind_charge_hurts && b.leap_max_y == 1.0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave5_machine_traps_and_leaf_cores {
    use super::*;

    fn input(short: &'static str) -> HostileMachineInput<'static> {
        HostileMachineInput {
            short,
            pos: Vec3::new(0.0, 64.0, 0.0),
            eye_y: 65.62,
            target: Some(Vec3::new(10.0, 64.0, 0.0)),
            sees: true,
            health: 20.0,
            max_health: 20.0,
            roll_seed: 42,
            ..Default::default()
        }
    }

    #[test]
    fn machine_no_target_or_peaceful_never_fires() {
        // Stale sees=true with no target: blaze must not melee
        // itself (target defaults to own pos), ghast must not
        // charge/fire, bow reports Idle movement, phantom no swoop.
        let mut m = HostileMachine::for_short("blaze", NORMAL, false);
        let mut inp = input("blaze");
        inp.target = None;
        for _ in 0..80 {
            match m.tick(&inp) {
                HostileMachineOutput::Blaze(t) =>
                    assert_eq!(t.action, BlazeAction::Idle),
                other => panic!("blaze output, got {other:?}"),
            }
        }
        let mut m = HostileMachine::for_short("ghast", NORMAL, false);
        let mut inp = input("ghast");
        inp.target = None;
        for _ in 0..40 {
            match m.tick(&inp) {
                HostileMachineOutput::Ghast(t) => {
                    assert_eq!(t.action, GhastAction::Idle);
                    assert!(!t.face_open);
                }
                other => panic!("ghast output, got {other:?}"),
            }
        }
        let mut m = HostileMachine::for_short("skeleton", NORMAL, false);
        let mut inp = input("skeleton");
        inp.target = None;
        match m.tick(&inp) {
            HostileMachineOutput::Bow(t) => {
                assert_eq!(t.movement, BowAction::Idle);
                assert_eq!(t.firing, BowAction::Cooldown);
                assert!(!t.look_at_target_eye);
            }
            other => panic!("bow output, got {other:?}"),
        }
        // Peaceful with a live visible target: same gates.
        for short in ["skeleton", "blaze", "ghast", "phantom"] {
            let mut m = HostileMachine::for_short(short, PEACEFUL, false);
            let mut inp = input(short);
            inp.difficulty = PEACEFUL;
            for _ in 0..40 {
                match m.tick(&inp) {
                    HostileMachineOutput::Bow(t) =>
                        assert_eq!(t.movement, BowAction::Idle),
                    // Blaze may Chase (movement) for a few
                    // ticks; it must never charge/fire/melee.
                    HostileMachineOutput::Blaze(t) => assert!(
                        matches!(t.action,
                            BlazeAction::Idle | BlazeAction::Chase)
                            && !t.charging),
                    HostileMachineOutput::Ghast(t) =>
                        assert_eq!(t.action, GhastAction::Idle),
                    HostileMachineOutput::Phantom(t) =>
                        assert!(!t.start_swoop),
                    other => panic!("{short} output, got {other:?}"),
                }
            }
        }
        // Ghast charge built up, then peaceful: decays, no fire.
        let mut m = HostileMachine::for_short("ghast", NORMAL, false);
        let mut inp = input("ghast");
        inp.target = Some(Vec3::new(0.0, 64.0, 20.0));
        for _ in 0..15 { m.tick(&inp); }
        inp.difficulty = PEACEFUL;
        for _ in 0..30 {
            match m.tick(&inp) {
                HostileMachineOutput::Ghast(t) =>
                    assert_eq!(t.action, GhastAction::Idle),
                other => panic!("ghast output, got {other:?}"),
            }
        }
    }

    #[test]
    fn machine_ravager_cannot_be_restun_locked() {
        let mut m = HostileMachine::for_short("ravager", NORMAL, false);
        let mut inp = input("ravager");
        inp.shield_blocked_roll = Some(0.0); // always stuns
        match m.tick(&inp) {
            HostileMachineOutput::Ravager(t) =>
                assert!(t.stunned_by_shield && t.immobile && t.blind),
            other => panic!("ravager output, got {other:?}"),
        }
        // Repeated rolls while stunned/roaring never re-stun;
        // exactly one roar fires when the 40t stun ends.
        let mut roars = 0;
        for _ in 0..59 { // 39t stun left + 20t roar
            match m.tick(&inp) {
                HostileMachineOutput::Ravager(t) => {
                    assert!(!t.stunned_by_shield);
                    roars += i32::from(t.roar_fired);
                }
                other => panic!("ravager output, got {other:?}"),
            }
        }
        assert_eq!(roars, 1);
        // After stun+roar fully end a fresh block can stun again.
        match m.tick(&inp) {
            HostileMachineOutput::Ravager(t) =>
                assert!(t.stunned_by_shield),
            other => panic!("ravager output, got {other:?}"),
        }
        // Invalid rolls never stun (fail closed).
        let mut m = HostileMachine::for_short("ravager", NORMAL, false);
        for r in [-1.0, 1.0, f64::NAN] {
            inp.shield_blocked_roll = Some(r);
            match m.tick(&inp) {
                HostileMachineOutput::Ravager(t) =>
                    assert!(!t.stunned_by_shield),
                other => panic!("ravager output, got {other:?}"),
            }
        }
    }

    #[test]
    fn ravager_shield_pose_and_cue_edges() {
        fn rav(m: &mut HostileMachine,
               inp: &HostileMachineInput) -> RavagerMachineTick {
            match m.tick(inp) {
                HostileMachineOutput::Ravager(t) => t,
                other => panic!("ravager output, got {other:?}"),
            }
        }
        let mut m = HostileMachine::for_short("ravager", NORMAL, false);
        let mut inp = input("ravager");
        // No block: no cue, no pose, no dirty.
        let t = rav(&mut m, &inp);
        assert!(!t.stunned_by_shield && !t.fling_defender
            && t.pose == RavagerPose::None && !t.pose_dirty);
        // Failed roll: fling cue only, ravager keeps coming.
        inp.shield_blocked_roll = Some(0.9);
        let t = rav(&mut m, &inp);
        assert!(!t.stunned_by_shield && t.fling_defender
            && !t.immobile && !t.blind
            && t.pose == RavagerPose::None && !t.pose_dirty);
        // Invalid rolls: neither cue (fail closed, no fling
        // on a non-block).
        for r in [-1.0, 1.0, f64::NAN] {
            inp.shield_blocked_roll = Some(r);
            let t = rav(&mut m, &inp);
            assert!(!t.stunned_by_shield && !t.fling_defender);
        }
        // Stun roll: stun cue + Stunned pose, dirty once.
        inp.shield_blocked_roll = Some(0.0);
        let t = rav(&mut m, &inp);
        assert!(t.stunned_by_shield && !t.fling_defender
            && t.pose == RavagerPose::Stunned && t.pose_dirty
            && t.immobile && t.blind && !t.roar_fired);
        // Mid-stun: pose holds, no dirty, repeated rolls
        // neither re-stun nor fling.
        for _ in 0..38 {
            let t = rav(&mut m, &inp);
            assert!(!t.stunned_by_shield && !t.fling_defender
                && t.pose == RavagerPose::Stunned && !t.pose_dirty
                && !t.roar_fired);
        }
        // Stun end: roar cue + Roaring pose, dirty once.
        let t = rav(&mut m, &inp);
        assert!(t.roar_fired && t.pose == RavagerPose::Roaring
            && t.pose_dirty && t.immobile && t.blind);
        // Mid-roar: pose holds, no dirty, no shield outcome.
        for _ in 0..19 {
            let t = rav(&mut m, &inp);
            assert!(!t.stunned_by_shield && !t.fling_defender
                && t.pose == RavagerPose::Roaring && !t.pose_dirty
                && !t.roar_fired);
        }
        // Roar end: pose clears, dirty once, free again.
        inp.shield_blocked_roll = None;
        let t = rav(&mut m, &inp);
        assert!(t.pose == RavagerPose::None && t.pose_dirty
            && !t.immobile && !t.blind && !t.roar_fired);
        let t = rav(&mut m, &inp);
        assert!(t.pose == RavagerPose::None && !t.pose_dirty);
        // Stateless parity: same pose/cue contract, and a
        // roll mid-stun/mid-roar cannot re-stun-lock.
        let d = ravager_tick_decision(0, 0, 0, Some(0.9));
        assert!(d.fling_defender && !d.stunned_by_shield
            && d.pose == RavagerPose::None && !d.pose_dirty);
        let d = ravager_tick_decision(0, 0, 0, Some(0.1));
        assert!(d.stunned_by_shield && !d.fling_defender
            && d.pose == RavagerPose::Stunned && d.pose_dirty);
        let d = ravager_tick_decision(0, 10, 0, Some(0.0));
        assert!(!d.stunned_by_shield && !d.fling_defender
            && d.next_stun == 9 && d.pose == RavagerPose::Stunned
            && !d.pose_dirty);
        let d = ravager_tick_decision(0, 0, 10, Some(0.0));
        assert!(!d.stunned_by_shield && !d.fling_defender
            && d.next_roar == 9 && d.pose == RavagerPose::Roaring
            && !d.pose_dirty && !d.roar_fired);
        // Direct state: shield block never stuns a stunned
        // or roaring ravager, whatever the roll.
        for seed in 0..64 {
            let mut s = RavagerState { bite_ticks: 0,
                stun_ticks: 5, roar_ticks: 0 };
            assert!(!s.on_shield_block(&mut Roll::new(seed)));
            assert_eq!(s.stun_ticks, 5);
            let mut s = RavagerState { bite_ticks: 0,
                stun_ticks: 0, roar_ticks: 5 };
            assert!(!s.on_shield_block(&mut Roll::new(seed)));
            assert_eq!((s.stun_ticks, s.roar_ticks), (0, 5));
        }
    }

    #[test]
    fn leaf_cores_skeleton_creeper_spider_zombie() {
        assert_eq!(dist2(Vec3::new(0.0, 0.0, 0.0), Vec3::new(3.0, 4.0, 0.0)), 25.0);
        assert_eq!(dist(Vec3::new(0.0, 0.0, 0.0), Vec3::new(3.0, 4.0, 0.0)), 5.0);
        assert_eq!(skeleton_arrow_effect("stray"),
                   Some(("minecraft:slowness", 600)));
        assert_eq!(skeleton_arrow_effect("bogged"),
                   Some(("minecraft:poison", 100)));
        assert_eq!(skeleton_arrow_effect("skeleton"), None);
        assert!(skeleton_uses_bow(Some("minecraft:bow"), None));
        assert!(skeleton_uses_bow(None, Some("minecraft:bow")));
        assert!(!skeleton_uses_bow(Some("minecraft:sword"), None));
        assert!(!skeleton_uses_bow(None, None));
        let spec = creeper_explosion(true, true,
            vec![("minecraft:poison".to_string(), 0, 100)]);
        assert_eq!(spec.power, 6.0);
        assert!(spec.in_water && spec.lingering_effects.len() == 1);
        assert_eq!(creeper_explosion(false, false, Vec::new()).power, 3.0);
        assert_eq!(charged_creeper_head_drop("zombie"),
                   Some("minecraft:zombie_head"));
        assert_eq!(charged_creeper_head_drop("wither_skeleton"),
                   Some("minecraft:wither_skeleton_skull"));
        assert_eq!(charged_creeper_head_drop("spider"), None);
        // Bright-light give-up only in bright light; NaN never.
        let mut bright_giveups = 0;
        for seed in 0..2000u64 {
            if spider_gives_up(0.5, &mut Roll::new(seed)) {
                bright_giveups += 1;
            }
            assert!(!spider_gives_up(0.49, &mut Roll::new(seed)));
            assert!(!spider_gives_up(f64::NAN, &mut Roll::new(seed)));
        }
        assert!(bright_giveups > 0 && bright_giveups < 100);
        assert_eq!(husk_hunger_ticks(PEACEFUL), 0);
        assert_eq!(husk_hunger_ticks(EASY), 600);
        assert_eq!(husk_hunger_ticks(HARD), 600);
        let (start, aim) = drowned_trident_aim(
            Vec3::new(0.0, 64.0, 0.0), 65.62, Vec3::new(10.0, 64.0, 0.0), 1.8);
        assert_eq!(start[0], 0.0);
        assert!((start[1] - 65.52).abs() < 1e-9);
        assert_eq!(aim[0], 10.0);
        assert!((aim[1] - (64.6 - 65.52 + 2.0)).abs() < 1e-9);
        for seed in 0..200u64 {
            let off = zombie_reinforcement_offset(&mut Roll::new(seed));
            for v in off.components() {
                assert!((7.0..40.0).contains(&v.abs()), "{v}");
            }
            let cure = cure_ticks(&mut Roll::new(seed));
            assert!((3600..=6000).contains(&cure), "{cure}");
        }
    }

    #[test]
    fn leaf_cores_witch_guardian_illager_cube() {
        // Witch throw leads by velocity; point-blank speed 0.45.
        let (start, aim, speed) = witch_throw_aim(
            Vec3::new(0.0, 64.0, 0.0), 65.62, Vec3::new(10.0, 64.0, 0.0), 65.62,
            Vec3::new(1.0, 0.0, 0.0));
        assert!((start[1] - 65.52).abs() < 1e-9);
        assert_eq!(aim[0], 11.0);
        assert_eq!(speed, 0.75);
        let (_, _, speed) = witch_throw_aim(
            Vec3::new(0.0, 64.0, 0.0), 65.62, Vec3::new(1.0, 64.0, 0.0), 65.62, Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(speed, 0.45);
        // Drink priorities: each branch eventually fires and
        // only ever returns its own potion.
        for seed in 0..500u64 {
            if let Some((p, cd)) = witch_drink(
                true, false, 26.0, 26.0, None, false, false, false,
                &mut Roll::new(seed)) {
                assert_eq!((p, cd), ("minecraft:water_breathing", 0));
            }
            if let Some((p, _)) = witch_drink(
                false, true, 26.0, 26.0, None, false, false, false,
                &mut Roll::new(seed)) {
                assert_eq!(p, "minecraft:fire_resistance");
            }
            // Full health, dry, not burning, no far target: never.
            assert_eq!(witch_drink(
                false, false, 26.0, 26.0, Some(5.0),
                false, false, false, &mut Roll::new(seed)), None);
        }
        // Dead/corrupt-health witch never starts a drink --
        // in water, on fire, hurt and far-target all at once
        // (alive gate; no seed may slip a branch through).
        for seed in 0..500u64 {
            for hp in [0.0, -5.0, f64::NAN, f64::INFINITY] {
                assert_eq!(witch_drink(
                    true, true, hp, 26.0, Some(20.0),
                    false, false, false, &mut Roll::new(seed)), None);
            }
        }
        assert!(guardian_spikes_apply(false, true));
        assert!(!guardian_spikes_apply(true, true));
        assert!(!guardian_spikes_apply(false, false));
        assert!(vindicator_johnny(Some("Johnny"), false));
        assert!(vindicator_johnny(None, true)); // latched
        assert!(!vindicator_johnny(Some("johnny"), false));
        assert!(!vindicator_johnny(None, false));
        assert_eq!(evoker_spell_timing(EvokerSpell::Vexes).0, 20);
        assert_eq!(evoker_spell_timing(EvokerSpell::Fangs).2, 100);
        assert_eq!(evoker_spell_timing(EvokerSpell::Wololo).0, 40);
        for seed in 0..200u64 {
            let life = vex_life_ticks(&mut Roll::new(seed));
            assert!(life % 20 == 0 && (600..2400).contains(&life));
        }
        assert!(is_infested_host("minecraft:stone_bricks"));
        assert!(is_infested_host("minecraft:deepslate"));
        assert!(!is_infested_host("minecraft:dirt"));
        assert_eq!(phantom_scale(0), 1.0);
        assert!((phantom_scale(2) - 1.3).abs() < 1e-9);
        assert_eq!(phantom_scale(999), phantom_scale(64));
        assert_eq!(phantom_scale(-5), 1.0);
    }

    #[test]
    fn leaf_cores_wither_warden_dragon_piglin_roll() {
        assert!(wither_arrow_immune(150.0, 300.0));
        assert!(!wither_arrow_immune(151.0, 300.0));
        assert!(!wither_arrow_immune(f64::NAN, 300.0));
        assert_eq!(wither_head_pos(Vec3::new(0.0, 64.0, 0.0), 0.0, 0, 1.0),
                   Vec3::new(0.0, 67.0, 0.0));
        let side = wither_head_pos(Vec3::new(0.0, 64.0, 0.0), 0.0, 1, 1.0);
        assert!((side[0] - 1.3).abs() < 1e-9 && side[1] == 66.2);
        let mut dangerous = 0;
        for seed in 0..20000u64 {
            dangerous += i32::from(
                wither_dangerous_skull(&mut Roll::new(seed)));
        }
        assert!(dangerous > 0 && dangerous < 100, "{dangerous}");
        assert!(warden_prefers_boom(10.0, true, true));
        assert!(warden_prefers_boom(2.0, false, true));
        assert!(!warden_prefers_boom(2.0, true, true));
        assert!(!warden_prefers_boom(10.0, false, false));
        assert!(!warden_prefers_boom(f64::NAN, true, true));
        assert_eq!(dragon_contact_damage(PEACEFUL), 0.0);
        assert_eq!(dragon_contact_damage(EASY), 6.0);
        assert_eq!(dragon_contact_damage(NORMAL), 10.0);
        assert_eq!(dragon_contact_damage(HARD), 15.0);
        assert!(piglin_repellent_block("minecraft:soul_torch"));
        assert!(piglin_repellent_block("minecraft:soul_campfire"));
        assert!(!piglin_repellent_block("minecraft:torch"));
        // Roll: deterministic, bounded, seed 0 == seed 1 (forced odd).
        let mut a = Roll::new(0);
        let mut b = Roll::new(1);
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        // The public tuple field bypasses `new`'s odd-seed
        // guard: a direct/zeroed Roll(0) must not stick at
        // xorshift's zero fixed point (every roll 0.0).
        let mut zero = Roll(0);
        let mut one = Roll::new(1);
        for _ in 0..100 {
            assert_eq!(zero.next_u64(), one.next_u64());
        }
        let mut r = Roll::new(7);
        for _ in 0..1000 {
            let f = r.next_f64();
            assert!((0.0..1.0).contains(&f));
            assert!((0..5).contains(&r.next_int(5)));
        }
        assert_eq!(r.next_int(0), 0);
        assert_eq!(r.next_int(-3), 0);
        assert!(!r.chance(0.0));
        assert!(r.chance(1.0));
        // BowGoal see-time + stop, PhantomSweep end_swoop re-roll,
        // RavagerState direct shield block, DragonBrain dying.
        let mut goal = BowGoal::new("skeleton", NORMAL);
        let mut roll = Roll::new(3);
        goal.tick("skeleton", Vec3::new(0.0, 64.0, 0.0), 65.62,
                  Vec3::new(10.0, 64.0, 0.0), 1.8, true, NORMAL, &mut roll);
        assert_eq!(goal.see_time(), 1);
        goal.stop();
        assert_eq!(goal.see_time(), 0);
        assert_eq!(goal.using_item, 0);
        let mut sweep = PhantomSweep::default();
        let anchor = sweep.anchor_y(64.0, 63, &mut Roll::new(9));
        sweep.end_swoop();
        assert!(!sweep.swooping && sweep.anchor_offset == 0);
        assert!((84..=103).contains(&anchor));
        let mut rav = RavagerState::default();
        let mut stunned = false;
        for seed in 0..100u64 {
            let mut s = RavagerState::default();
            if s.on_shield_block(&mut Roll::new(seed)) {
                assert_eq!(s.stun_ticks, 40);
                stunned = true;
            } else {
                assert_eq!(s.stun_ticks, 0);
            }
        }
        assert!(stunned);
        rav.stun_ticks = 1;
        assert!(rav.tick()); // roar on stun end
        assert_eq!(rav.roar_ticks, 20);
        let mut brain = DragonBrain::default();
        brain.start_dying();
        assert_eq!(brain.phase, DragonPhase::Dying);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave7_creeper_skeleton {
    use super::*;

    fn input(short: &'static str) -> HostileMachineInput<'static> {
        HostileMachineInput {
            short,
            pos: Vec3::new(0.0, 64.0, 0.0),
            eye_y: 65.62,
            target: Some(Vec3::new(10.0, 64.0, 0.0)),
            sees: true,
            health: 20.0,
            max_health: 20.0,
            roll_seed: 42,
            ..Default::default()
        }
    }

    #[test]
    fn creeper_machine_never_primes_from_keep_band() {
        // Seen target at 5 blocks (3..7 keep band): the stored
        // machine must not prime; only inside 3 does it start,
        // and once started the band keeps it swelling.
        let mut fuse = CreeperFuse::new(false);
        for _ in 0..40 {
            assert_eq!(
                fuse.tick(Some((25.0, true)), false, vec![]),
                CreeperAction::Swelling { swell: 0, direction: -1 });
        }
        assert_eq!(fuse.tick(Some((4.0, true)), false, vec![]),
                   CreeperAction::Primed { swell: 1 });
        assert_eq!(fuse.tick(Some((25.0, true)), false, vec![]),
                   CreeperAction::Swelling { swell: 2, direction: 1 });
        // Exactly 3 blocks does not prime (strictly inside);
        // NaN/negative dist2 neither primes nor can_use.
        let mut fuse = CreeperFuse::new(false);
        assert!(!fuse.can_use(Some(9.0)));
        assert!(!fuse.can_use(Some(f64::NAN)));
        assert!(!fuse.can_use(Some(-1.0)));
        assert_eq!(fuse.tick(Some((9.0, true)), false, vec![]),
                   CreeperAction::Swelling { swell: 0, direction: -1 });
        // Corrupt stored swell is sanitized, not read as primed.
        fuse.swell = -5;
        assert_eq!(fuse.tick(Some((25.0, true)), false, vec![]),
                   CreeperAction::Swelling { swell: 0, direction: -1 });
        // Machine dispatch agrees (target 5 blocks away).
        let mut m = HostileMachine::for_short("creeper", NORMAL, false);
        let mut inp = input("creeper");
        inp.target = Some(Vec3::new(5.0, 64.0, 0.0));
        for _ in 0..40 {
            assert!(matches!(m.tick(&inp),
                HostileMachineOutput::Creeper(
                    CreeperAction::Swelling { swell: 0, .. })));
        }
    }

    #[test]
    fn creeper_cat_avoid_below_swell_priority() {
        // Unprimed + cat inside 6: flee at 1.2, no prime even
        // with a player inside prime range.
        let d = creeper_cat_avoid_decision(Some(4.0), 0, false);
        assert!(d.flee_cat && !d.swell_preempts);
        assert_eq!(d.speed_mult, 1.2);
        // Swelling/ignited: swell preempts, cat ignored, fuse
        // untouched (no instant reset).
        for (fuse, ignited) in [(10, false), (0, true)] {
            let d = creeper_cat_avoid_decision(Some(4.0), fuse, ignited);
            assert!(!d.flee_cat && d.swell_preempts);
        }
        // At/beyond 6, absent, or NaN: no flee.
        for cat in [Some(6.0), Some(9.0), None, Some(f64::NAN)] {
            assert!(!creeper_cat_avoid_decision(cat, 0, false).flee_cat);
        }
        assert_eq!(avoid_speed_mult(6.9), 1.2);
        assert_eq!(avoid_speed_mult(7.0), 1.0);
        assert_eq!(avoid_speed_mult(f64::NAN), 1.0);
        // Machine: cat blocks priming; once primed (cat gone,
        // then back) swelling continues past the cat.
        let mut m = HostileMachine::for_short("creeper", NORMAL, false);
        let mut inp = input("creeper");
        inp.target = Some(Vec3::new(2.0, 64.0, 0.0));
        inp.cat_dist = Some(4.0);
        assert_eq!(m.tick(&inp),
            HostileMachineOutput::Creeper(
                CreeperAction::FleeCat { speed_mult: 1.2 }));
        inp.cat_dist = None;
        assert!(matches!(m.tick(&inp),
            HostileMachineOutput::Creeper(
                CreeperAction::Primed { swell: 1 })));
        inp.cat_dist = Some(4.0);
        assert!(matches!(m.tick(&inp),
            HostileMachineOutput::Creeper(
                CreeperAction::Swelling { swell: 2, direction: 1 })));
    }

    #[test]
    fn skeleton_wolf_avoid_preempts_bow() {
        let w = skeleton_weapon_decision(
            Some("minecraft:bow"), None, Some(3.0));
        assert!(w.uses_bow && w.flee_wolf);
        assert_eq!(w.wolf_flee_speed_mult, 1.2);
        let w = skeleton_weapon_decision(
            Some("minecraft:bow"), None, Some(9.0));
        assert!(!w.flee_wolf && w.wolf_flee_speed_mult == 1.0);
        // Machine: wolf inside 6 lowers a drawn bow and flees;
        // no shot that tick or while the wolf stays.
        let mut m = HostileMachine::for_short("skeleton", NORMAL, false);
        let mut inp = input("skeleton");
        for _ in 0..10 { let _ = m.tick(&inp); }
        inp.wolf_dist = Some(4.0);
        for _ in 0..30 {
            match m.tick(&inp) {
                HostileMachineOutput::Bow(t) => {
                    assert_eq!(t.movement,
                        BowAction::FleeWolf { speed_mult: 1.2 });
                    assert!(!matches!(t.firing, BowAction::Shoot(_)));
                    assert!(!t.look_at_target_eye);
                }
                other => panic!("bow output, got {other:?}"),
            }
        }
        // Wolf gone: draw restarts from zero (stop reset it),
        // first shot a full draw later, cycle unchanged.
        inp.wolf_dist = None;
        let mut shot_at = None;
        for tick in 1..=30 {
            if let HostileMachineOutput::Bow(t) = m.tick(&inp) {
                if matches!(t.firing, BowAction::Shoot(_)) {
                    shot_at = Some(tick);
                    break;
                }
            }
        }
        assert_eq!(shot_at, Some(21));
    }

    #[test]
    fn bow_goal_corrupt_state_fails_closed() {
        let mut roll = Roll::new(3);
        // Hidden draw at i32::MAX saturates, never wraps.
        let mut goal = BowGoal::new("skeleton", NORMAL);
        goal.using_item = i32::MAX;
        let out = goal.tick("skeleton", Vec3::new(0.0, 64.0, 0.0), 65.62,
            Vec3::new(10.0, 64.0, 0.0), 1.8, false, NORMAL, &mut roll);
        assert_eq!(goal.using_item, i32::MAX);
        assert_eq!(out.firing, BowAction::Drawing { pull: i32::MAX });
        // NaN target with stale sees: no NaN arrow released.
        let mut goal = BowGoal::new("skeleton", NORMAL);
        goal.using_item = 25;
        let out = goal.tick("skeleton", Vec3::new(0.0, 64.0, 0.0), 65.62,
            Vec3::new(f64::NAN, 64.0, 0.0), 1.8, true, NORMAL, &mut roll);
        assert!(!matches!(out.firing, BowAction::Shoot(_)));
        // Corrupt radius/interval: vanilla radius, no instant
        // redraw (attack_time never negative after a shot).
        let mut goal = BowGoal::new("skeleton", NORMAL);
        goal.radius = f64::NAN;
        goal.interval_min = -100;
        goal.using_item = 20;
        let out = goal.tick("skeleton", Vec3::new(0.0, 64.0, 0.0), 65.62,
            Vec3::new(10.0, 64.0, 0.0), 1.8, true, NORMAL, &mut roll);
        assert!(matches!(out.firing, BowAction::Shoot(_)));
        let out = goal.tick("skeleton", Vec3::new(0.0, 64.0, 0.0), 65.62,
            Vec3::new(10.0, 64.0, 0.0), 1.8, true, NORMAL, &mut roll);
        assert_eq!(out.firing, BowAction::Cooldown);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave9_evoker_fang_contract {
    use super::*;

    // Regression: the tuple is (x, y, z, delay) — the order the
    // live entities caller destructures. With the old
    // (x, z, yaw_deg, delay) order these coordinates read as
    // y = 200.2-ish and z = yaw, i.e. particles nowhere near
    // the evoker. A far-from-origin evoker makes any slot swap
    // visible (at the origin x/z/yaw all look plausible).
    #[test]
    fn evoker_fangs_line_is_xyz_delay() {
        let line = evoker_fangs(Vec3::new(100.0, 64.0, 200.0), Vec3::new(110.0, 64.0, 200.0));
        assert_eq!(line.len(), 16);
        // Due +x: first fang 1.25 out, last 20 out, y/z held.
        assert_eq!(line[0], (101.25, 64.0, 200.0, 0));
        assert_eq!(line[15], (120.0, 64.0, 200.0, 15));
        for (i, &(x, y, z, delay)) in line.iter().enumerate() {
            assert_eq!(y, 64.0, "fang {i} y must be evoker feet");
            assert!((z - 200.0).abs() < 1e-9, "fang {i} z drifted: {z}");
            assert_eq!(delay, i as i32);
            assert!(x > 100.0 && x <= 120.0);
        }
        // Due +z line advances z, holds x (a z/yaw swap would
        // pin z near the 90-degree yaw instead).
        let line = evoker_fangs(Vec3::new(100.0, 64.0, 200.0), Vec3::new(100.0, 64.0, 210.0));
        assert!((line[0].0 - 100.0).abs() < 1e-9);
        assert_eq!(line[0].1, 64.0);
        assert!((line[0].2 - 201.25).abs() < 1e-9);
        assert!((line[15].2 - 220.0).abs() < 1e-9);
    }

    #[test]
    fn evoker_fangs_ring_is_xyz_delay() {
        // Close target (< 3): ring of 5 at r=1.5 delay 0, then
        // ring of 8 at r=2.5 delay 3, all at evoker feet y and
        // centred on the evoker's x/z.
        let ring = evoker_fangs(Vec3::new(100.0, 64.0, 200.0), Vec3::new(102.0, 64.0, 200.0));
        assert_eq!(ring.len(), 13);
        for (i, &(x, y, z, delay)) in ring.iter().enumerate() {
            assert_eq!(y, 64.0, "ring fang {i} y");
            let r = ((x - 100.0).powi(2) + (z - 200.0).powi(2)).sqrt();
            if i < 5 {
                assert!((r - 1.5).abs() < 1e-9, "inner ring r={r}");
                assert_eq!(delay, 0);
            } else {
                assert!((r - 2.5).abs() < 1e-9, "outer ring r={r}");
                assert_eq!(delay, 3);
            }
        }
    }

    #[test]
    fn evoker_fangs_fail_closed_on_non_finite() {
        // NaN dist2 fails `< 9.0`, so without the leaf guard the
        // line branch emitted 16 NaN placements.
        for (pos, target) in [
            (Vec3::new(f64::NAN, 64.0, 0.0), Vec3::new(10.0, 64.0, 0.0)),
            (Vec3::new(0.0, 64.0, 0.0), Vec3::new(f64::INFINITY, 64.0, 0.0)),
            (Vec3::new(0.0, f64::NEG_INFINITY, 0.0), Vec3::new(2.0, 64.0, 0.0)),
        ] {
            assert!(evoker_fangs(pos, target).is_empty());
        }
    }

    #[test]
    fn evoker_decision_fangs_carry_caller_coordinates() {
        // The live path: evoker_tick_decision surfaces the same
        // (x, y, z, delay) placements entities spawns particles
        // from ([fx, fy + 0.2, fz]).
        let d = evoker_tick_decision(
            Vec3::new(100.0, 64.0, 200.0), Vec3::new(110.0, 64.0, 200.0), true,
            0, NORMAL, 8, false, 0.0, 3);
        assert_eq!(d.spell, Some(EvokerSpell::Fangs));
        assert_eq!(d.fangs.len(), 16);
        assert_eq!(d.fangs[0], (101.25, 64.0, 200.0, 0));
        assert_eq!(d.fangs[15], (120.0, 64.0, 200.0, 15));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave11_attack_spec_peaceful {
    use super::*;

    // Regression: the peaceful gate in hostile_attack_spec
    // zeroed melee/projectile/effects but left special_damage
    // live (creeper 43, fang 6, roar 6, sonic 10, blast
    // powers). Every damage-valued field must read 0/None in
    // peaceful for every species that despawns there.
    #[test]
    fn peaceful_spec_has_no_live_damage_field() {
        let species = [
            "skeleton", "stray", "bogged", "wither_skeleton",
            "creeper", "spider", "cave_spider", "husk", "witch",
            "blaze", "ghast", "guardian", "elder_guardian",
            "shulker", "pillager", "evoker", "evocation_illager",
            "ravager", "phantom", "slime", "magma_cube",
            "warden", "creaking", "breeze", "vex", "silverfish",
        ];
        for short in species {
            for difficulty in [PEACEFUL, -1] {
                let s = hostile_attack_spec(short, difficulty, 4, true);
                assert!(s.melee_damage.is_none_or(|d| d == 0.0),
                    "{short} melee {s:?}");
                assert!(s.projectile_damage.is_none_or(|d| d == 0.0),
                    "{short} projectile {s:?}");
                assert!(s.special_damage.is_none_or(|d| d == 0.0),
                    "{short} special {s:?}");
                assert_eq!(s.hit_effect, None, "{short} hit effect");
                assert_eq!(s.projectile_effect, None,
                    "{short} projectile effect");
            }
        }
        // The headline leak: peaceful creeper read the normal
        // point-blank maximum.
        assert_eq!(hostile_attack_spec("creeper", PEACEFUL, 1, false)
            .special_damage, Some(0.0));
        assert_eq!(hostile_attack_spec("evoker", PEACEFUL, 1, false)
            .special_damage, Some(0.0));
        assert_eq!(hostile_attack_spec("warden", PEACEFUL, 1, false)
            .special_damage, Some(0.0));
    }

    #[test]
    fn normal_spec_and_generic_explosion_unchanged() {
        // No weakening: normal/hard specials keep their values.
        assert_eq!(hostile_attack_spec("creeper", NORMAL, 1, false)
            .special_damage, Some(43.0));
        assert_eq!(hostile_attack_spec("creeper", HARD, 1, false)
            .special_damage, Some(64.5));
        assert_eq!(hostile_attack_spec("evoker", NORMAL, 1, false)
            .special_damage, Some(EVOKER_FANG_DAMAGE));
        assert_eq!(hostile_attack_spec("ravager", NORMAL, 1, false)
            .special_damage, Some(RAVAGER_ROAR_DAMAGE));
        assert_eq!(hostile_attack_spec("warden", NORMAL, 1, false)
            .special_damage, Some(WARDEN_SONIC_DAMAGE));
        assert_eq!(hostile_attack_spec("ghast", NORMAL, 1, false)
            .special_damage, Some(1.0));
        assert_eq!(hostile_attack_spec("breeze", NORMAL, 1, false)
            .special_damage, Some(BREEZE_BURST_POWER));
        // The generic explosion leaf is NOT peaceful-gated:
        // TNT is not a hostile mob.
        assert_eq!(explosion_damage(3.0, 0.0, 1.0, PEACEFUL), 43.0);
    }

    #[test]
    fn wither_dragon_peaceful_exceptions_keep_spec() {
        // Vanilla peaceful exceptions stay active (and the
        // live wither core fires with no difficulty input),
        // so their spec must not be zeroed.
        let s = hostile_attack_spec("wither", PEACEFUL, 1, false);
        assert_eq!(s.projectile_damage, Some(WITHER_SKULL_DAMAGE));
        assert_eq!(s.projectile_effect,
            Some(("wither", WITHER_SKULL_WITHER_TICKS)));
        assert_eq!(s.special_damage,
            Some(WITHER_SPAWN_EXPLOSION_POWER));
        let s = hostile_attack_spec("ender_dragon", PEACEFUL, 1, false);
        assert_eq!(s.special_damage, Some(DRAGON_BREATH_DAMAGE));
        // Dragon contact damage still comes from its leaf
        // table, which is 0 in peaceful.
        assert_eq!(s.melee_damage, Some(0.0));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave13_evoker_adoption {
    use super::*;

    // Regression (Horizon illager.rs UseSpell::timing):
    // the tuple is (warmup, casting, interval, sound);
    // cast_ticks used to report the warmup as cast length.
    #[test]
    fn timing_tuple_is_warmup_casting_interval() {
        assert_eq!(evoker_spell_timing(EvokerSpell::Vexes),
            (20, 100, 340, "entity.evoker.prepare_summon"));
        assert_eq!(evoker_spell_timing(EvokerSpell::Fangs),
            (20, 40, 100, "entity.evoker.prepare_attack"));
        assert_eq!(evoker_spell_timing(EvokerSpell::Wololo),
            (40, 60, 140, "entity.evoker.prepare_wololo"));
        let d = evoker_tick_decision(Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0),
            true, 0, NORMAL, 0, false, 0.0, 3);
        assert_eq!(d.spell, Some(EvokerSpell::Vexes));
        assert_eq!((d.warmup_ticks, d.cast_ticks,
            d.next_shoot_cooldown), (20, 100, 340));
        let d = evoker_tick_decision(Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0),
            true, 0, NORMAL, 8, false, 0.0, 3);
        assert_eq!(d.spell, Some(EvokerSpell::Fangs));
        assert_eq!((d.warmup_ticks, d.cast_ticks,
            d.next_shoot_cooldown), (20, 40, 100));
    }

    // Regression: wololo needs NO target in Horizon; the
    // targeted decision must cast fangs, never wololo,
    // however many sheep/vexes are nearby.
    #[test]
    fn targeted_decision_never_wololo() {
        for vexes in [8, 9, 100] {
            let d = evoker_tick_decision(Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(10.0, 0.0, 0.0), true, 0, NORMAL, vexes,
                true, 0.0, 3);
            assert_eq!(d.spell, Some(EvokerSpell::Fangs),
                "vexes={vexes}");
            assert_eq!(d.fangs.len(), 16);
            assert!(d.vex_spawns.is_empty());
        }
    }

    // Regression: one scalar life for all 3 vexes (same-tick
    // expiry, stacked spawn) -> per-vex offset + own life.
    #[test]
    fn vex_spawns_are_per_vex() {
        let mut any_distinct_lives = false;
        for seed in 0..64u64 {
            let d = evoker_tick_decision(Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(10.0, 0.0, 0.0), true, 0, NORMAL, 0, false,
                0.0, seed);
            assert_eq!(d.vex_count, 3);
            assert_eq!(d.vex_spawns.len(), 3);
            for v in &d.vex_spawns {
                assert!((-2..=2).contains(&v.offset[0]));
                assert_eq!(v.offset[1], 1);
                assert!((-2..=2).contains(&v.offset[2]));
                assert!(v.life_ticks % 20 == 0
                    && (600..2400).contains(&v.life_ticks),
                    "life {}", v.life_ticks);
            }
            let l = [d.vex_spawns[0].life_ticks,
                d.vex_spawns[1].life_ticks,
                d.vex_spawns[2].life_ticks];
            any_distinct_lives |= !(l[0] == l[1] && l[1] == l[2]);
        }
        assert!(any_distinct_lives,
            "vex lives must be rolled per vex, not shared");
    }

    #[test]
    fn no_spell_no_owed_fields_live() {
        // Peaceful / unseen / cooling: every owed field
        // reads inert, cooldown echoed untouched.
        for (sees, cd, diff) in
            [(true, 0, PEACEFUL), (false, 0, NORMAL),
             (true, 50, NORMAL)] {
            let d = evoker_tick_decision(Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(10.0, 0.0, 0.0), sees, cd, diff, 0, true,
                0.0, 3);
            assert_eq!(d.spell, None);
            assert_eq!((d.warmup_ticks, d.cast_ticks,
                d.vex_count), (0, 0, 0));
            assert_eq!(d.next_shoot_cooldown, cd);
            assert!(d.vex_spawns.is_empty() && d.fangs.is_empty());
            assert_eq!(d.prepare_sound, None);
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave14_ghast_power {
    use super::*;

    fn fire_power(g: &mut GhastShoot) -> i32 {
        g.charge = 19;
        match g.tick(Vec3::new(0.0, 70.0, 0.0), 4.0, 0.0,
            Vec3::new(0.0, 64.0, 20.0), 1.8, true) {
            GhastAction::Fire { power, .. } => power,
            other => panic!("expected Fire, got {other:?}"),
        }
    }

    // Regression (Horizon nether.rs register_ghast): a fresh
    // ghast's explosionPower is 1 — a derived Default on the
    // new field would have made every fireball a dud (0).
    #[test]
    fn fresh_ghast_power_is_default_not_zero() {
        let mut g = GhastShoot::default();
        assert_eq!(g.explosion_power(),
            GHAST_DEFAULT_EXPLOSION_POWER);
        assert_eq!(g.explosion_power_byte(), 1);
        assert_eq!(fire_power(&mut g), 1);
        assert_eq!(g.charge, -40);
    }

    // Regression: Fire.power was hard-coded 1, so a loaded
    // ExplosionPower 6 / 0 ghast was unrepresentable.
    // Horizon load narrows any numeric tag to a byte
    // (300 -> 44) and saves that byte back.
    #[test]
    fn loaded_power_rides_the_fireball() {
        for (loaded, expected) in
            [(6i64, 6i32), (0, 0), (300, 44), (-129, 127),
             (-1, -1)]
        {
            let mut g = GhastShoot::default();
            g.set_explosion_power(loaded);
            assert_eq!(g.explosion_power(), expected,
                "loaded {loaded}");
            assert_eq!(g.explosion_power_byte(),
                expected as i8, "loaded {loaded}");
            assert_eq!(fire_power(&mut g), expected,
                "loaded {loaded}");
            // Power survives the shot/cooldown cycle.
            assert_eq!(g.explosion_power(), expected);
        }
    }

    // The stateless core must not invent the default for a
    // non-default ghast, and peaceful stays inert at any
    // power.
    #[test]
    fn stateless_decision_carries_power() {
        let d = ghast_tick_decision(19, Vec3::new(0.0, 70.0, 0.0),
            4.0, 0.0, Vec3::new(0.0, 64.0, 20.0), 1.8, true, NORMAL, 6);
        assert!(matches!(d.action,
            GhastAction::Fire { power: 6, .. }));
        assert_eq!(d.next_charge, -40);
        let d = ghast_tick_decision(19, Vec3::new(0.0, 70.0, 0.0),
            4.0, 0.0, Vec3::new(0.0, 64.0, 20.0), 1.8, true, PEACEFUL,
            6);
        assert_eq!(d.action, GhastAction::Idle);
    }

    // Machine stamp: spawn/NBT entry point, no-op off-ghast,
    // and the live dispatch reports the stamped power.
    #[test]
    fn machine_stamp_reaches_dispatch() {
        let mut m = HostileMachine::for_short(
            "ghast", NORMAL, false);
        m.set_ghast_explosion_power(300);
        let mut inp = HostileMachineInput {
            short: "ghast",
            difficulty: NORMAL,
            pos: Vec3::new(0.0, 70.0, 0.0),
            height: 4.0,
            target: Some(Vec3::new(0.0, 64.0, 20.0)),
            target_height: 1.8,
            sees: true,
            ..Default::default()
        };
        let mut fired = None;
        for _ in 0..20 {
            if let HostileMachineOutput::Ghast(t) =
                m.tick(&inp)
            {
                if let GhastAction::Fire { power, .. } =
                    t.action
                {
                    fired = Some(power);
                }
            }
        }
        assert_eq!(fired, Some(44));
        inp.short = "zombie";
        let mut other = HostileMachine::for_short(
            "zombie", NORMAL, false);
        other.set_ghast_explosion_power(6);
        assert!(matches!(other,
            HostileMachine::None | HostileMachine::Bow(_)
            | HostileMachine::Creeper(_)
            | HostileMachine::Blaze(_)
            | HostileMachine::Ravager(_)
            | HostileMachine::Phantom(_)
            | HostileMachine::WitherCharge(_)
            | HostileMachine::Dragon(_)
            | HostileMachine::Creaking(_)));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave15_evoker_wololo {
    use super::*;

    fn sheep(id: i64, pos: Vec3) -> EvokerWololoSheep {
        EvokerWololoSheep { runtime_id: id, pos,
            color: EVOKER_WOLOLO_BLUE, alive: true,
            visibility_range: 16.0 }
    }
    fn decide(sheep: &[EvokerWololoSheep])
        -> EvokerWololoDecision
    {
        evoker_wololo_decision(Vec3::new(0.0, 64.0, 0.0), false,
            false, 0, true, sheep, 7)
    }

    // Horizon canUse happy path + WAVE13 timing split:
    // warmup 40 is the effect delay, cast 60 the pose,
    // interval 140 from cast start, blue -> red (11 -> 14).
    #[test]
    fn targetless_blue_sheep_casts_wololo() {
        let d = decide(&[sheep(42, Vec3::new(5.0, 64.0, 0.0))]);
        assert_eq!(d.sheep_id, Some(42));
        assert_eq!((d.warmup_ticks, d.cast_ticks,
            d.next_cooldown), (40, 60, 140));
        assert_eq!(d.prepare_sound,
            Some("entity.evoker.prepare_wololo"));
        assert_eq!(d.recolor_to, EVOKER_WOLOLO_RED);
        assert_eq!((EVOKER_WOLOLO_BLUE, EVOKER_WOLOLO_RED),
            (11, 14));
    }

    // Every canUse gate fails closed and inert, cooldown
    // echoed untouched: target present (the WAVE13 trap,
    // mirrored), already casting, cooling, griefing off.
    #[test]
    fn gates_fail_closed() {
        let flock = [sheep(1, Vec3::new(5.0, 64.0, 0.0))];
        for (target, casting, cd, grief) in
            [(true, false, 0, true),
             (false, true, 0, true),
             (false, false, 30, true),
             (false, false, 0, false)]
        {
            let d = evoker_wololo_decision(
                Vec3::new(0.0, 64.0, 0.0), target, casting, cd,
                grief, &flock, 7);
            assert_eq!(d.sheep_id, None,
                "target={target} casting={casting} \
                 cd={cd} grief={grief}");
            assert_eq!((d.warmup_ticks, d.cast_ticks),
                (0, 0));
            assert_eq!(d.next_cooldown, cd);
            assert_eq!(d.prepare_sound, None);
        }
        assert_eq!(decide(&[]).sheep_id, None);
    }

    // Candidate gates: only live blue sheep inside the
    // 16/4/16 box and the visibility-scaled range.
    #[test]
    fn candidate_gates() {
        let mut red = sheep(2, Vec3::new(5.0, 64.0, 0.0));
        red.color = EVOKER_WOLOLO_RED;
        let mut dead = sheep(3, Vec3::new(5.0, 64.0, 0.0));
        dead.alive = false;
        // Box edges: x/z 16 in, beyond out; y 4 in, 5 out
        // even though the 3D range would still reach.
        assert_eq!(decide(&[sheep(4, Vec3::new(16.0, 64.0, 0.0))])
            .sheep_id, Some(4));
        assert_eq!(decide(&[sheep(5, Vec3::new(0.0, 68.0, 0.0))])
            .sheep_id, Some(5));
        for s in [red, dead,
                  sheep(6, Vec3::new(16.5, 64.0, 0.0)),
                  sheep(7, Vec3::new(0.0, 69.0, 0.0)),
                  sheep(8, Vec3::new(12.0, 64.0, 12.0)),
                  sheep(9, Vec3::new(f64::NAN, 64.0, 0.0))]
        {
            assert_eq!(decide(&[s]).sheep_id, None,
                "sheep {}", s.runtime_id);
        }
        // Invisible sheep: scaled range 1.12 floors at 2,
        // so 5 blocks is out of reach but 1.5 is in
        // (Horizon illager.rs invisible-sheep tests).
        let mut hidden = sheep(10, Vec3::new(5.0, 64.0, 0.0));
        hidden.visibility_range = 1.12;
        assert_eq!(decide(&[hidden]).sheep_id, None);
        hidden.pos = Vec3::new(1.5, 64.0, 0.0);
        assert_eq!(decide(&[hidden]).sheep_id, Some(10));
        // A bogus over-16 range caps at 16; NaN fails shut.
        let mut far = sheep(11, Vec3::new(15.0, 64.0, 0.0));
        far.visibility_range = 100.0;
        assert_eq!(decide(&[far]).sheep_id, Some(11));
        far.pos = Vec3::new(16.0, 68.0, 0.0);
        assert_eq!(decide(&[far]).sheep_id, None);
        far.visibility_range = f64::NAN;
        far.pos = Vec3::new(5.0, 64.0, 0.0);
        assert_eq!(decide(&[far]).sheep_id, None);
    }

    // Uniform pick among eligible sheep only: ineligible
    // flock-mates never win, every eligible sheep can.
    #[test]
    fn pick_is_uniform_among_eligible() {
        let mut red = sheep(99, Vec3::new(1.0, 64.0, 0.0));
        red.color = 0;
        let flock = [sheep(1, Vec3::new(3.0, 64.0, 0.0)), red,
            sheep(2, Vec3::new(4.0, 64.0, 0.0)),
            sheep(3, Vec3::new(5.0, 64.0, 0.0))];
        let mut seen = [false; 4];
        for seed in 0..256u64 {
            let d = evoker_wololo_decision(
                Vec3::new(0.0, 64.0, 0.0), false, false, 0, true,
                &flock, seed);
            let id = d.sheep_id.expect("eligible flock");
            assert!((1..=3).contains(&id), "picked {id}");
            seen[id as usize] = true;
        }
        assert!(seen[1] && seen[2] && seen[3],
            "every eligible sheep must be pickable");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave16_evoker_adoption {
    use super::*;

    fn decide(cooldowns: EvokerSpellCooldowns, vexes: i32,
        roll01: f64) -> EvokerAdoptionDecision
    {
        evoker_adoption_decision(Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0),
            true, false, cooldowns, NORMAL, vexes, roll01, 3)
    }
    fn mob<'a>(id: i64, short: &'a str, dimension: i32,
        dead: bool, color: i32, pos: Vec3)
        -> EvokerSnapshotMob<'a>
    {
        EvokerSnapshotMob { runtime_id: id, short, dimension,
            dead, color, pos }
    }

    // Regression: one shared cooldown locked both spells
    // (vex cast -> fangs blocked 340t, fang cast -> vexes
    // blocked 100t). Horizon timers are per goal: a cooling
    // vex timer falls through to fangs, a cooling fang
    // timer never blocks a ready summon, and only the cast
    // spell's timer moves.
    #[test]
    fn per_spell_cooldowns_do_not_lock_each_other() {
        let cd = EvokerSpellCooldowns {
            vexes: 300, fangs: 0, wololo: 55 };
        let d = decide(cd, 0, 0.0);
        assert_eq!(d.spell, Some(EvokerSpell::Fangs));
        assert_eq!(d.fangs.len(), 16);
        assert_eq!(d.next_cooldowns,
            EvokerSpellCooldowns {
                vexes: 300, fangs: 100, wololo: 55 });

        let cd = EvokerSpellCooldowns {
            vexes: 0, fangs: 80, wololo: 55 };
        let d = decide(cd, 0, 0.0);
        assert_eq!(d.spell, Some(EvokerSpell::Vexes));
        assert_eq!((d.vex_count, d.vex_spawns.len()), (3, 3));
        assert_eq!(d.next_cooldowns,
            EvokerSpellCooldowns {
                vexes: 340, fangs: 80, wololo: 55 });
    }

    // Priority + fall-through: both ready and the summon
    // roll passes -> vexes (goal 4 before 5); roll fails
    // (1 vex nearby, roll 0 -> 1 > 1 false) -> fangs the
    // same tick, vex timer untouched for the next tick.
    #[test]
    fn vex_priority_and_roll_fallthrough() {
        let cd = EvokerSpellCooldowns::default();
        assert_eq!(decide(cd, 0, 0.0).spell,
            Some(EvokerSpell::Vexes));
        let d = decide(cd, 1, 0.0);
        assert_eq!(d.spell, Some(EvokerSpell::Fangs));
        assert_eq!(d.next_cooldowns.vexes, 0);
        assert_eq!(d.next_cooldowns.fangs, 100);
        // 8+ vexes nearby: summon gate shut, fangs still go.
        assert_eq!(decide(cd, 8, 0.0).spell,
            Some(EvokerSpell::Fangs));
    }

    // Casting blocks both spells even with both timers
    // ready (Horizon counter > 0); both timers cooling is
    // likewise inert. Every timer echoes untouched and
    // the live gates (unseen / peaceful / far) still hold.
    #[test]
    fn casting_and_gates_fail_closed() {
        let cd = EvokerSpellCooldowns {
            vexes: 0, fangs: 0, wololo: 9 };
        let d = evoker_adoption_decision(Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0), true, true, cd, NORMAL, 0,
            0.0, 3);
        assert_eq!(d.spell, None);
        assert_eq!(d.next_cooldowns, cd);
        assert_eq!((d.warmup_ticks, d.cast_ticks,
            d.vex_count), (0, 0, 0));
        assert_eq!(d.prepare_sound, None);

        let cd = EvokerSpellCooldowns {
            vexes: 10, fangs: 10, wololo: 9 };
        let d = decide(cd, 0, 0.0);
        assert_eq!(d.spell, None);
        assert_eq!(d.next_cooldowns, cd);

        for (sees, diff, target) in
            [(false, NORMAL, Vec3::new(10.0, 0.0, 0.0)),
             (true, PEACEFUL, Vec3::new(10.0, 0.0, 0.0)),
             (true, NORMAL, Vec3::new(16.0, 0.0, 0.0)),
             (true, NORMAL, Vec3::new(f64::NAN, 0.0, 0.0))]
        {
            let d = evoker_adoption_decision(Vec3::new(0.0, 0.0, 0.0),
                target, sees, false,
                EvokerSpellCooldowns::default(), diff, 0,
                0.0, 3);
            assert_eq!(d.spell, None,
                "sees={sees} diff={diff} target={target:?}");
        }
    }

    // Regression: entities counts vexes inside 32 blocks;
    // Horizon range(16). Exactly 16 counts, 16..32 does
    // not, and dead / other-dimension / non-vex / NaN
    // rows never count.
    #[test]
    fn vex_count_is_range16_same_dimension() {
        let mobs = [
            mob(1, "vex", 0, false, 0, Vec3::new(16.0, 0.0, 0.0)),
            mob(2, "vex", 0, false, 0, Vec3::new(3.0, 4.0, 0.0)),
            mob(3, "vex", 0, false, 0, Vec3::new(20.0, 0.0, 0.0)),
            mob(4, "vex", 0, false, 0, Vec3::new(31.0, 0.0, 0.0)),
            mob(5, "vex", 0, true, 0, Vec3::new(1.0, 0.0, 0.0)),
            mob(6, "vex", -1, false, 0, Vec3::new(1.0, 0.0, 0.0)),
            mob(7, "sheep", 0, false, 11, Vec3::new(1.0, 0.0, 0.0)),
            mob(8, "vex", 0, false, 0, Vec3::new(f64::NAN, 0.0, 0.0)),
        ];
        assert_eq!(evoker_vexes_nearby(Vec3::new(0.0, 0.0, 0.0), 0, &mobs), 2);
        assert_eq!(evoker_vexes_nearby(Vec3::new(0.0, 0.0, 0.0), -1, &mobs), 1);
        assert_eq!(EVOKER_VEX_COUNT_RADIUS, 16.0);
    }

    // Snapshot -> wololo: builder keeps live same-dimension
    // sheep (colour untouched, decision gates blue), drops
    // dead / other-dimension / non-sheep rows the decision
    // would otherwise trust, and the built candidates feed
    // the WAVE15 decision end to end.
    #[test]
    fn wololo_candidates_from_snapshot_rows() {
        let mobs = [
            mob(1, "sheep", 0, false, EVOKER_WOLOLO_BLUE,
                Vec3::new(5.0, 64.0, 0.0)),
            mob(2, "sheep", 0, false, EVOKER_WOLOLO_RED,
                Vec3::new(4.0, 64.0, 0.0)),
            mob(3, "sheep", 0, true, EVOKER_WOLOLO_BLUE,
                Vec3::new(3.0, 64.0, 0.0)),
            mob(4, "sheep", 1, false, EVOKER_WOLOLO_BLUE,
                Vec3::new(3.0, 64.0, 0.0)),
            mob(5, "vex", 0, false, EVOKER_WOLOLO_BLUE,
                Vec3::new(3.0, 64.0, 0.0)),
        ];
        let candidates = evoker_wololo_candidates(0, &mobs);
        let ids: Vec<i64> = candidates.iter()
            .map(|s| s.runtime_id).collect();
        assert_eq!(ids, [1, 2]);
        assert!(candidates.iter().all(|s| s.alive
            && s.visibility_range == 16.0));
        assert_eq!(candidates[0].color, EVOKER_WOLOLO_BLUE);
        let d = evoker_wololo_decision(Vec3::new(0.0, 64.0, 0.0),
            false, false, 0, true, &candidates, 7);
        assert_eq!(d.sheep_id, Some(1));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave17_evoker_pending {
    use super::*;

    // Fangs are computed at warmup expiry from live
    // positions, not held from cast start: target far at
    // start (line of 16) but close at expiry (rings of
    // 5 + 8), and the effect fires exactly once, on the
    // warmup-th tick, while the pose outlasts it.
    #[test]
    fn fangs_recomputed_at_expiry() {
        let mut p = EvokerPendingSpell::start(
            EvokerSpell::Fangs, None);
        assert_eq!((p.warmup_left, p.cast_left), (20, 40));
        for t in 1..20 {
            let tick = p.tick(true, Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(10.0, 0.0, 0.0), 3);
            assert!(tick.effect.is_none() && !tick.aborted
                && tick.casting, "tick {t}");
        }
        let tick = p.tick(true, Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0), 3);
        match tick.effect {
            Some(EvokerSpellEffect::Fangs(fangs)) =>
                assert_eq!(fangs.len(), 13),
            other => panic!("expected fang rings, {other:?}"),
        }
        assert!(tick.casting);
        for _ in 0..19 {
            assert!(p.tick(true, Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(2.0, 0.0, 0.0), 3).effect.is_none());
        }
        let last = p.tick(true, Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0), 3);
        assert!(last.effect.is_none() && !last.casting);
        assert!(!p.casting());
    }

    // Target death during the warmup aborts a targeted
    // spell (Horizon can_continue): no effect ever, one
    // aborted edge, pose/casting gate still runs out.
    #[test]
    fn target_death_aborts_but_pose_runs_out() {
        let mut p = EvokerPendingSpell::start(
            EvokerSpell::Vexes, None);
        for _ in 0..5 {
            assert!(p.tick(true, Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(10.0, 0.0, 0.0), 3).effect.is_none());
        }
        let tick = p.tick(false, Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0), 3);
        assert!(tick.aborted && tick.effect.is_none()
            && tick.casting);
        for _ in 0..200 {
            let tick = p.tick(false, Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(10.0, 0.0, 0.0), 3);
            assert!(!tick.aborted && tick.effect.is_none());
        }
        assert!(!p.casting());
    }

    // Vex spawns roll at expiry (3 spawns, offsets in
    // -2..=2, own lives), wololo never aborts on the
    // sheep's fate and fires its stored id at tick 40.
    #[test]
    fn vexes_and_wololo_at_expiry() {
        let mut p = EvokerPendingSpell::start(
            EvokerSpell::Vexes, None);
        let mut effect = None;
        for _ in 0..20 {
            effect = p.tick(true, Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(10.0, 0.0, 0.0), 9).effect.or(effect);
        }
        match effect {
            Some(EvokerSpellEffect::Vexes(spawns)) => {
                assert_eq!(spawns.len(), 3);
                assert!(spawns.iter().all(|s|
                    (-2..=2).contains(&s.offset[0])
                    && s.offset[1] == 1
                    && (-2..=2).contains(&s.offset[2])
                    && (600..2400).contains(&s.life_ticks)));
            }
            other => panic!("expected vexes, {other:?}"),
        }
        let mut w = EvokerPendingSpell::start(
            EvokerSpell::Wololo, Some(42));
        assert_eq!((w.warmup_left, w.cast_left), (40, 60));
        for t in 1..40 {
            let tick = w.tick(false, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0), 1);
            assert!(tick.effect.is_none() && !tick.aborted,
                "tick {t}");
        }
        let tick = w.tick(false, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0), 1);
        assert_eq!(tick.effect,
            Some(EvokerSpellEffect::Wololo(42)));
        assert!(tick.casting);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave18_evoker_pending_guards {
    use super::*;

    // Regression: a wololo hold started with no sheep
    // fired Wololo(-1) at expiry. Horizon can_continue
    // fails on counter2 == 0: abort on the first tick,
    // one edge, no effect ever, pose still runs out.
    #[test]
    fn wololo_without_sheep_never_fires() {
        let mut p = EvokerPendingSpell::start(
            EvokerSpell::Wololo, None);
        let tick = p.tick(false, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0), 1);
        assert!(tick.aborted && tick.effect.is_none()
            && tick.casting);
        for _ in 0..200 {
            let tick = p.tick(false, Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(0.0, 0.0, 0.0), 1);
            assert!(!tick.aborted
                && tick.effect.is_none());
        }
        assert!(!p.casting());
    }

    // Regression: NaN/infinite live positions at fang
    // expiry handed entities 16 NaN placements. Expiry
    // fails closed: aborted edge, no effect, no re-fire
    // once geometry is finite again.
    #[test]
    fn fangs_fail_closed_on_nonfinite_geometry() {
        for bad in [Vec3::new(f64::NAN, 0.0, 0.0),
                    Vec3::new(f64::INFINITY, 0.0, 0.0),
                    Vec3::new(10.0, f64::NEG_INFINITY, 0.0)]
        {
            let mut p = EvokerPendingSpell::start(
                EvokerSpell::Fangs, None);
            for _ in 1..20 {
                assert!(p.tick(true, Vec3::new(0.0, 0.0, 0.0),
                    Vec3::new(10.0, 0.0, 0.0), 3)
                    .effect.is_none());
            }
            let tick = p.tick(true, Vec3::new(0.0, 0.0, 0.0), bad, 3);
            assert!(tick.aborted
                && tick.effect.is_none(),
                "bad={bad:?}");
            for _ in 0..60 {
                let tick = p.tick(true, Vec3::new(0.0, 0.0, 0.0),
                    Vec3::new(10.0, 0.0, 0.0), 3);
                assert!(!tick.aborted
                    && tick.effect.is_none());
            }
            assert!(!p.casting());
        }
        // Corrupt evoker position, finite target: same.
        let mut p = EvokerPendingSpell::start(
            EvokerSpell::Fangs, None);
        for _ in 1..20 {
            p.tick(true, Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0), 3);
        }
        let tick = p.tick(true, Vec3::new(f64::NAN, f64::NAN, f64::NAN),
            Vec3::new(10.0, 0.0, 0.0), 3);
        assert!(tick.aborted && tick.effect.is_none());
    }

    // Constructors: only a decision that cast starts a
    // hold, with its own spell/sheep; a no-spell tick
    // and a no-sheep wololo build nothing, so no
    // phantom pose and no hand-mapped id.
    #[test]
    fn pending_builds_only_from_cast_decisions() {
        let idle = evoker_adoption_decision(Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0), false, false,
            EvokerSpellCooldowns::default(), NORMAL, 0,
            0.0, 3);
        assert_eq!(idle.spell, None);
        assert_eq!(EvokerPendingSpell::from_adoption(
            &idle), None);

        let cast = evoker_adoption_decision(Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0), true, false,
            EvokerSpellCooldowns::default(), NORMAL, 0,
            0.0, 3);
        assert_eq!(cast.spell, Some(EvokerSpell::Vexes));
        let p = EvokerPendingSpell::from_adoption(&cast)
            .expect("cast decision builds a hold");
        assert_eq!((p.spell, p.warmup_left, p.cast_left,
            p.sheep_id),
            (EvokerSpell::Vexes, 20, 100, None));

        let sheep = [EvokerWololoSheep {
            runtime_id: 7, pos: Vec3::new(5.0, 64.0, 0.0),
            color: EVOKER_WOLOLO_BLUE, alive: true,
            visibility_range: 16.0 }];
        let no_cast = evoker_wololo_decision(
            Vec3::new(0.0, 64.0, 0.0), true, false, 0, true,
            &sheep, 7);
        assert_eq!(no_cast.sheep_id, None);
        assert_eq!(EvokerPendingSpell::from_wololo(
            &no_cast), None);

        let wololo = evoker_wololo_decision(
            Vec3::new(0.0, 64.0, 0.0), false, false, 0, true,
            &sheep, 7);
        assert_eq!(wololo.sheep_id, Some(7));
        let mut p = EvokerPendingSpell::from_wololo(
            &wololo).expect("wololo builds a hold");
        assert_eq!((p.spell, p.warmup_left, p.cast_left,
            p.sheep_id),
            (EvokerSpell::Wololo, 40, 60, Some(7)));
        let mut effect = None;
        for _ in 0..40 {
            effect = p.tick(false, Vec3::new(0.0, 64.0, 0.0),
                Vec3::new(0.0, 0.0, 0.0), 1).effect.or(effect);
        }
        assert_eq!(effect,
            Some(EvokerSpellEffect::Wololo(7)));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave19_evoker_wololo_adoption {
    use super::*;

    fn mob<'a>(runtime_id: i64, short: &'a str,
        dimension: i32, dead: bool, color: i32,
        pos: Vec3) -> EvokerSnapshotMob<'a>
    {
        EvokerSnapshotMob { runtime_id, short, dimension,
            dead, color, pos }
    }

    // Countdown contract: a slot set to its interval at
    // cast start is still cooling one tick before the
    // interval elapses and ready exactly on it (Horizon
    // `age < next`), and a ready slot floors at 0
    // instead of drifting negative.
    #[test]
    fn cooldown_tick_ready_exactly_at_interval() {
        let mut cd = EvokerSpellCooldowns {
            vexes: 340, fangs: 100, wololo: 140 };
        for _ in 0..99 {
            cd.tick();
        }
        assert_eq!(cd, EvokerSpellCooldowns {
            vexes: 241, fangs: 1, wololo: 41 });
        cd.tick();
        assert_eq!(cd.fangs, 0);
        for _ in 0..300 {
            cd.tick();
        }
        assert_eq!(cd, EvokerSpellCooldowns::default());
        cd.tick();
        assert_eq!(cd, EvokerSpellCooldowns::default());
    }

    // Adoption wrapper: a cast touches only the wololo
    // slot (140 from cast start) and picks through the
    // snapshot filter — dead, other-dimension, red and
    // non-sheep rows never reach the decision, so the
    // one live blue sheep is the pick even while the
    // targeted spells are still cooling.
    #[test]
    fn wololo_adoption_touches_only_wololo_slot() {
        let mobs = [
            mob(1, "sheep", 0, true, EVOKER_WOLOLO_BLUE,
                Vec3::new(3.0, 64.0, 0.0)),
            mob(2, "sheep", 1, false, EVOKER_WOLOLO_BLUE,
                Vec3::new(3.0, 64.0, 0.0)),
            mob(3, "sheep", 0, false, EVOKER_WOLOLO_RED,
                Vec3::new(3.0, 64.0, 0.0)),
            mob(4, "vex", 0, false, EVOKER_WOLOLO_BLUE,
                Vec3::new(3.0, 64.0, 0.0)),
            mob(5, "sheep", 0, false, EVOKER_WOLOLO_BLUE,
                Vec3::new(5.0, 64.0, 0.0)),
        ];
        let cd = EvokerSpellCooldowns {
            vexes: 340, fangs: 100, wololo: 0 };
        let (d, next) = evoker_wololo_adoption_decision(
            Vec3::new(0.0, 64.0, 0.0), 0, false, false, cd, true,
            &mobs, 7);
        assert_eq!(d.sheep_id, Some(5));
        assert_eq!((d.warmup_ticks, d.cast_ticks), (40, 60));
        assert_eq!(next, EvokerSpellCooldowns {
            vexes: 340, fangs: 100, wololo: 140 });
        // The cast builds its pending hold directly.
        let p = EvokerPendingSpell::from_wololo(&d)
            .expect("wololo cast builds a hold");
        assert_eq!((p.spell, p.sheep_id),
            (EvokerSpell::Wololo, Some(5)));
    }

    // No cast (target present, casting, wololo cooling,
    // griefing off): the whole struct echoes untouched,
    // so storing it back can neither free nor re-lock
    // any spell; and a cooling wololo slot never blocks
    // the targeted fangs decision sharing the struct.
    #[test]
    fn wololo_no_cast_echoes_and_never_cross_locks() {
        let mobs = [mob(5, "sheep", 0, false,
            EVOKER_WOLOLO_BLUE, Vec3::new(5.0, 64.0, 0.0))];
        for (has_target, casting, wololo, griefing) in [
            (true, false, 0, true),
            (false, true, 0, true),
            (false, false, 140, true),
            (false, false, 0, false),
        ] {
            let cd = EvokerSpellCooldowns {
                vexes: 12, fangs: 34, wololo };
            let (d, next) =
                evoker_wololo_adoption_decision(
                    Vec3::new(0.0, 64.0, 0.0), 0, has_target,
                    casting, cd, griefing, &mobs, 7);
            assert_eq!(d.sheep_id, None);
            assert_eq!(next, cd);
        }
        let cd = EvokerSpellCooldowns {
            vexes: 340, fangs: 0, wololo: 140 };
        let d = evoker_adoption_decision(Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0), true, false, cd, NORMAL, 8,
            0.0, 3);
        assert_eq!(d.spell, Some(EvokerSpell::Fangs));
        assert_eq!(d.next_cooldowns, EvokerSpellCooldowns {
            vexes: 340, fangs: 100, wololo: 140 });
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave20_drowned_trident_adoption {
    use super::*;

    fn decide(difficulty: Difficulty, tdist: f64,
        sees: bool, cd: i64, held: Option<&str>)
        -> DrownedTridentAdoptionDecision
    {
        drowned_trident_adoption_decision(
            difficulty, tdist, sees, cd, held,
            Vec3::new(0.0, 0.0, 0.0), 1.62, Vec3::new(10.0, 0.0, 0.0), 1.8)
    }

    // Throw tick: cooldown is Horizon's 40 (never the
    // hand-assigned live 60) and the spec is bundled —
    // no-lead lower-third aim (start eye-0.1, aim raised
    // 0.2*flat), speed 1.6, uncertainty 14-4*diff.
    #[test]
    fn throw_assigns_40_and_bundles_spec() {
        let d = decide(NORMAL, 10.0, true, 0,
            Some("minecraft:trident"));
        assert!(d.throw_trident);
        assert_eq!(d.next_shoot_cooldown, 40);
        assert_eq!(d.next_shoot_cooldown,
            DROWNED_TRIDENT_INTERVAL_TICKS);
        assert_eq!((d.interval_ticks, d.radius), (40, 10.0));
        let spec = d.spec.expect("throw carries its spec");
        assert_eq!(spec.start, Vec3::new(0.0, 1.52, 0.0));
        assert!((spec.aim[0] - 10.0).abs() < 1e-9);
        // 1.8/3 - 1.52 + 0.2*10 = 1.08, no target lead.
        assert!((spec.aim[1] - 1.08).abs() < 1e-9);
        assert_eq!(spec.aim[2], 0.0);
        assert_eq!(spec.speed, 1.6);
        assert_eq!(spec.uncertainty, 6.0); // 14 - 4*2
        assert_eq!(decide(EASY, 10.0, true, 0,
            Some("minecraft:trident"))
            .spec.map(|s| s.uncertainty), Some(10.0));
        assert_eq!(decide(HARD, 10.0, true, 0,
            Some("minecraft:trident"))
            .spec.map(|s| s.uncertainty), Some(2.0));
    }

    // Cadence under entities' order (decrement if > 0,
    // then decide, assign the result): a throw at tick T
    // rethrows exactly at T+40 — not T+39, not the live
    // hand-60 cadence.
    #[test]
    fn rethrow_exactly_40_ticks_later() {
        let mut cd = decide(NORMAL, 10.0, true, 0,
            Some("minecraft:trident")).next_shoot_cooldown;
        for tick in 1..40 {
            if cd > 0 {
                cd -= 1;
            }
            let d = decide(NORMAL, 10.0, true, cd,
                Some("minecraft:trident"));
            assert!(!d.throw_trident, "tick +{tick}");
            assert_eq!(d.spec, None);
            cd = d.next_shoot_cooldown;
        }
        if cd > 0 {
            cd -= 1;
        }
        assert_eq!(cd, 0);
        let d = decide(NORMAL, 10.0, true, cd,
            Some("minecraft:trident"));
        assert!(d.throw_trident);
        assert_eq!(d.next_shoot_cooldown, 40);
    }

    // No throw echoes the cooldown exactly (cooling,
    // due-but-unseen, unarmed, peaceful, corrupt tdist):
    // unconditional store-back neither frees nor re-locks
    // the timer, and no spec leaks off a no-throw tick.
    // The gate is the live one, delegated: point-blank
    // and past the old 16 cap both throw (WAVE12).
    #[test]
    fn no_throw_echoes_and_gate_matches_live() {
        for (diff, tdist, sees, cd, held) in [
            (NORMAL, 10.0, true, 17,
                Some("minecraft:trident")),
            (NORMAL, 10.0, false, 0,
                Some("minecraft:trident")),
            (NORMAL, 10.0, false, -5,
                Some("minecraft:trident")),
            (NORMAL, 10.0, true, 0, None),
            (NORMAL, 10.0, true, 0,
                Some("minecraft:bow")),
            (PEACEFUL, 10.0, true, 0,
                Some("minecraft:trident")),
            (NORMAL, f64::NAN, true, 0,
                Some("minecraft:trident")),
        ] {
            let d = decide(diff, tdist, sees, cd, held);
            assert!(!d.throw_trident);
            assert_eq!(d.next_shoot_cooldown, cd);
            assert_eq!(d.spec, None);
            assert_eq!((d.interval_ticks, d.radius),
                (40, 10.0));
        }
        for tdist in [2.0, 10.0, 25.0] {
            let live = zombie_family_tick_decision(
                "drowned", NORMAL, false, false, false,
                false, tdist, true, 0,
                Some("minecraft:trident"), 0, 0)
                .throw_trident;
            assert!(live);
            assert_eq!(decide(NORMAL, tdist, true, 0,
                Some("minecraft:trident")).throw_trident,
                live);
        }
    }

    // Corrupt geometry fails closed even when the live
    // gate (valid tdist, seen, due) would throw: a NaN
    // eye/height or an aim overflowing to infinity must
    // not hand entities a NaN trident, and the cooldown
    // echoes so the throw is retried, not consumed.
    #[test]
    fn non_finite_geometry_never_throws() {
        for (feet, eye, target, height) in [
            (Vec3::new(f64::NAN, 0.0, 0.0), 1.62,
                Vec3::new(10.0, 0.0, 0.0), 1.8),
            (Vec3::new(0.0, 0.0, 0.0), f64::NAN,
                Vec3::new(10.0, 0.0, 0.0), 1.8),
            (Vec3::new(0.0, 0.0, 0.0), 1.62,
                Vec3::new(10.0, 0.0, 0.0), f64::INFINITY),
            (Vec3::new(1e308, 0.0, 0.0), 1.62,
                Vec3::new(-1e308, 0.0, 0.0), 1.8),
        ] {
            let d = drowned_trident_adoption_decision(
                NORMAL, 10.0, true, 0,
                Some("minecraft:trident"),
                feet, eye, target, height);
            assert!(!d.throw_trident);
            assert_eq!(d.next_shoot_cooldown, 0);
            assert_eq!(d.spec, None);
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave21_ghast_attack_spec_adoption {
    use super::*;

    // A fresh ghast reproduces the default-only spec
    // exactly — adoption is not a stealth balance change
    // for the ghasts entities actually spawns today.
    #[test]
    fn default_power_matches_default_only_spec() {
        for difficulty in [PEACEFUL, EASY, NORMAL, HARD] {
            let d = ghast_attack_spec_adoption_decision(
                difficulty,
                i64::from(GHAST_DEFAULT_EXPLOSION_POWER));
            assert_eq!(d.spec, hostile_attack_spec(
                "ghast", difficulty, 1, false));
            assert_eq!(d.explosion_power,
                GHAST_DEFAULT_EXPLOSION_POWER);
            assert_eq!(d.explosion_power_byte, 1);
        }
        let d = ghast_attack_spec_adoption_decision(
            NORMAL, 1);
        assert_eq!((d.spec.charge_ticks,
            d.spec.attack_interval_ticks,
            d.spec.shot_cycle_ticks, d.spec.attack_radius,
            d.spec.special_damage),
            (Some(20), Some(40), Some(60), Some(64.0),
             Some(1.0)));
    }

    // The trap: a loaded power 6 / 0 ghast read as
    // default 1 through the old spec. Only
    // special_damage moves; cadence/radius delegate
    // unchanged, and the power agrees with the value
    // Fire.power carries for the same loaded tag.
    #[test]
    fn loaded_power_replaces_only_special_damage() {
        for (loaded, expected) in [(6i64, 6i32), (0, 0)] {
            let d = ghast_attack_spec_adoption_decision(
                NORMAL, loaded);
            let mut base = hostile_attack_spec(
                "ghast", NORMAL, 1, false);
            assert_eq!(base.special_damage, Some(1.0));
            base.special_damage =
                Some(f64::from(expected));
            assert_eq!(d.spec, base, "loaded {loaded}");
            assert_eq!(d.explosion_power, expected);
            assert_eq!(d.explosion_power_byte,
                expected as i8);
            let fired = ghast_tick_decision(
                19, Vec3::new(0.0, 70.0, 0.0), 4.0, 0.0,
                Vec3::new(0.0, 64.0, 20.0), 1.8, true, NORMAL,
                loaded);
            assert!(matches!(fired.action,
                GhastAction::Fire { power, .. }
                    if power == expected),
                "loaded {loaded}");
        }
    }

    // Byte narrowing is GhastShoot's, not re-derived:
    // 300 loads as 44 and -129 as 127 in spec, power
    // and save byte alike; a negative power is
    // preserved unclamped (entities maps it before
    // its Explode wind-burst sentinel, WAVE21 header).
    #[test]
    fn power_byte_narrows_and_negative_is_kept() {
        for (loaded, expected) in
            [(300i64, 44i32), (-129, 127), (-1, -1)]
        {
            let d = ghast_attack_spec_adoption_decision(
                HARD, loaded);
            assert_eq!(d.explosion_power, expected,
                "loaded {loaded}");
            assert_eq!(d.explosion_power_byte,
                expected as i8, "loaded {loaded}");
            assert_eq!(d.spec.special_damage,
                Some(f64::from(expected)),
                "loaded {loaded}");
        }
    }

    // WAVE11 gate survives adoption: peaceful/negative
    // difficulty reads special 0 at any loaded power,
    // while the power/byte still report the mob's own
    // state for persistence; easy/hard do not rescale
    // the blast (no difficulty factor is evidenced).
    #[test]
    fn peaceful_zeroes_spec_but_keeps_power_state() {
        for difficulty in [PEACEFUL, -1] {
            let d = ghast_attack_spec_adoption_decision(
                difficulty, 6);
            assert_eq!(d.spec.special_damage, Some(0.0));
            assert_eq!((d.explosion_power,
                d.explosion_power_byte), (6, 6));
            assert_eq!((d.spec.charge_ticks,
                d.spec.attack_interval_ticks,
                d.spec.shot_cycle_ticks,
                d.spec.attack_radius),
                (Some(20), Some(40), Some(60),
                 Some(64.0)));
        }
        for difficulty in [EASY, NORMAL, HARD] {
            assert_eq!(
                ghast_attack_spec_adoption_decision(
                    difficulty, 6).spec.special_damage,
                Some(6.0));
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave22_spider_full_adoption {
    use super::*;

    // Seed 20's first roll is a leap success (next_int(5)
    // == 0) and seed 80's is a give-up (next_int(100)
    // == 0); seed 2 survives the bright give-up roll
    // and then leaps. Target 3 blocks out is inside
    // the Horizon 2..4 leap band.
    fn dark(short: &str, difficulty: Difficulty)
        -> SpiderFullDecision
    {
        spider_full_decision(
            short, difficulty, 0.1, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(3.0, 0.0, 0.0), true, 20)
    }

    // Happy path unchanged: darkness acquires, the
    // Horizon leap (0.4 toward, vy 0.4) fires, and
    // cave-spider poison rides the decision. The
    // plain spider reports no poison.
    #[test]
    fn dark_spider_acquires_and_leaps() {
        let d = dark("cave_spider", HARD);
        assert!(d.can_acquire && !d.gives_up);
        assert_eq!(d.leap_velocity, Some(Vec3::new(0.4, 0.4, 0.0)));
        assert_eq!(d.poison_ticks, 300);
        let d = dark("spider", HARD);
        assert!(d.can_acquire && !d.gives_up);
        assert_eq!(d.leap_velocity, Some(Vec3::new(0.4, 0.4, 0.0)));
        assert_eq!(d.poison_ticks, 0);
        // Brightness boundaries: 0.0 is darkness, 0.5
        // is neutral, 1.0 is valid bright (no acquire).
        for (brightness, acquire) in
            [(0.0, true), (0.49, true), (0.5, false),
             (1.0, false)]
        {
            assert_eq!(spider_can_acquire(brightness),
                       acquire, "brightness {brightness}");
        }
    }

    // Preserved split: bright light blocks NEW
    // acquire but an existing target is kept — and
    // still leapt at — until the give-up roll fires;
    // on the give-up tick the leap is suppressed.
    #[test]
    fn bright_spider_keeps_target_until_give_up() {
        let d = spider_full_decision(
            "spider", NORMAL, 0.9, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(3.0, 0.0, 0.0), true, 2);
        assert!(!d.can_acquire && !d.gives_up);
        assert_eq!(d.leap_velocity, Some(Vec3::new(0.4, 0.4, 0.0)));
        let d = spider_full_decision(
            "spider", NORMAL, 0.9, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(3.0, 0.0, 0.0), true, 80);
        assert!(!d.can_acquire && d.gives_up);
        assert_eq!(d.leap_velocity, None);
        // The live give-up caller passes brightness
        // 1.0; that path is unchanged.
        assert!(spider_gives_up(1.0, &mut Roll::new(80)));
        assert!(!spider_gives_up(0.1, &mut Roll::new(80)));
    }

    // The traps: peaceful/negative difficulty and a
    // misrouted non-spider short used to acquire in
    // darkness and leap (seed 20 would leap). Both
    // are now the inert decision, poison included.
    #[test]
    fn peaceful_and_non_spider_are_inert() {
        let inert = SpiderFullDecision {
            can_acquire: false,
            gives_up: false,
            leap_velocity: None,
            poison_ticks: 0,
        };
        for difficulty in [PEACEFUL, -1] {
            assert_eq!(dark("cave_spider", difficulty),
                       inert, "difficulty {difficulty}");
            // Bright peaceful is inert too: it does
            // not clear a target by itself (entities'
            // despawn lane, WAVE22 header).
            assert_eq!(
                spider_full_decision(
                    "spider", difficulty, 0.9, Vec3::new(0.0, 0.0, 0.0),
                    Vec3::new(0.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0), true, 80),
                inert, "difficulty {difficulty}");
        }
        for short in ["zombie", "witch", ""] {
            assert_eq!(dark(short, HARD), inert,
                       "short {short:?}");
        }
    }

    // Corrupt brightness is inert in the full
    // decision and in both leaves: negative no
    // longer reads as darkness, >1/+inf no longer
    // rolls give-up, NaN no longer allows the leap
    // it suppressed acquire for.
    #[test]
    fn corrupt_brightness_is_inert() {
        let inert = SpiderFullDecision {
            can_acquire: false,
            gives_up: false,
            leap_velocity: None,
            poison_ticks: 0,
        };
        for brightness in [f64::NAN, -0.1, 1.1,
                           f64::INFINITY,
                           f64::NEG_INFINITY]
        {
            assert_eq!(
                spider_full_decision(
                    "cave_spider", HARD, brightness,
                    Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0),
                    true, 20),
                inert, "brightness {brightness}");
            assert!(!spider_can_acquire(brightness),
                    "brightness {brightness}");
            // Seed 80 gives up at any valid bright
            // reading; corrupt readings consume no
            // roll and never give up.
            assert!(!spider_gives_up(
                        brightness, &mut Roll::new(80)),
                    "brightness {brightness}");
        }
    }

    // Corrupt motion/geometry fails the leap closed
    // instead of handing entities a NaN/inf velocity
    // to assign; the darkness acquire verdict itself
    // is unaffected.
    #[test]
    fn corrupt_leap_geometry_fails_closed() {
        for (pos, velocity, target) in [
            (Vec3::new(0.0, 0.0, 0.0), Vec3::new(f64::NAN, 0.0, 0.0),
             Vec3::new(3.0, 0.0, 0.0)),
            (Vec3::new(0.0, 0.0, 0.0), Vec3::new(f64::INFINITY, 0.0, 0.0),
             Vec3::new(3.0, 0.0, 0.0)),
            (Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, f64::NEG_INFINITY),
             Vec3::new(3.0, 0.0, 0.0)),
            (Vec3::new(f64::NAN, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0),
             Vec3::new(3.0, 0.0, 0.0)),
            (Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0),
             Vec3::new(f64::INFINITY, 0.0, 0.0)),
        ] {
            let d = spider_full_decision(
                "spider", NORMAL, 0.1, pos, velocity,
                target, true, 20);
            assert!(d.can_acquire && !d.gives_up);
            assert_eq!(d.leap_velocity, None,
                       "pos {pos:?} velocity {velocity:?} \
                        target {target:?}");
            assert_eq!(
                spider_leap(pos, velocity, target, true,
                            &mut Roll::new(20)),
                None);
        }
        // Finite velocity still folds in at 0.2x.
        assert_eq!(
            spider_leap(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, -1.0),
                        Vec3::new(3.0, 0.0, 0.0), true,
                        &mut Roll::new(20)),
            Some(Vec3::new(0.4 + 0.2, 0.4, -0.2)));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave23_creaking_breeze_extras {
    use super::*;

    fn creaking(player_dist: Option<f64>, look_dot: f64)
        -> CreakingExtras
    {
        creaking_extras(&CreakingExtrasInput {
            difficulty: NORMAL,
            player_dist,
            survival_or_adventure: true,
            look_dot,
            line_of_sight: true,
            carved_pumpkin: false,
            heart_linked: true,
            player_caused_hit: false,
            night: true,
            resin_cooldown_ready: true,
            heart_active: true,
            dist_to_heart: 16.0,
            heart_broken: false,
            void_or_kill: false,
            nearby_short: None,
        })
    }

    #[test]
    fn freeze_needs_observer_inside_leash() {
        assert!(creaking(Some(5.0), 1.0).frozen);
        assert!(creaking(Some(32.0), 1.0).frozen);
        // Alert is the tighter 12-block gate.
        assert!(creaking(Some(12.0), 1.0).alerts);
        assert!(!creaking(Some(20.0), 1.0).alerts);
        assert!(creaking(Some(20.0), 1.0).frozen);
        for dist in [None, Some(32.1), Some(f64::NAN),
                     Some(-1.0), Some(f64::INFINITY)] {
            assert!(!creaking(dist, 1.0).frozen,
                    "dist {dist:?}");
            assert!(!creaking(dist, 1.0).alerts,
                    "dist {dist:?}");
        }
    }

    #[test]
    fn corrupt_look_dot_and_heart_dist_fail_closed() {
        for dot in [1.1, f64::INFINITY, f64::NAN] {
            assert!(!creaking_in_view(dot, true), "dot {dot}");
            assert!(!creaking(Some(5.0), dot).frozen);
            assert!(!creaking_observer_freezes(
                0, 5.0, dot, true), "dot {dot}");
        }
        // Boundary preserved: in_view >= 0.5, live
        // observer test strictly > 0.5.
        assert!(creaking_in_view(0.5, true));
        assert!(!creaking_observer_freezes(0, 5.0, 0.5, true));
        assert_eq!(creaking_heart_signal(-1.0), 0);
        assert_eq!(creaking_heart_signal(f64::NAN), 0);
        assert_eq!(creaking_heart_signal(0.0), 15);
    }

    #[test]
    fn breeze_deflects_bare_and_prefixed_names() {
        for name in ["wind_charge", "splash_potion",
                     "lingering_potion", "firework_rocket",
                     "minecraft:wind_charge",
                     "minecraft:splash_potion", ""] {
            assert!(!breeze_deflects(name), "name {name}");
        }
        for name in ["arrow", "minecraft:arrow", "trident"] {
            assert!(breeze_deflects(name), "name {name}");
        }
        let b = breeze_extras(
            NORMAL, None, true, Some("wind_charge"),
            false, false);
        assert!(!b.deflects_projectile);
        assert!(b.wind_charge_hurts);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave24_dragon_extras {
    use super::*;

    #[test]
    fn crystal_heal_amount_scales_and_gates_to_due() {
        // Due tick: +1 per connected crystal beam.
        let d = dragon_extras(20, 3, true, NORMAL, false);
        assert!(d.crystal_heal_due);
        assert_eq!(d.crystal_heal_amount, 3.0);
        // One crystal is the live entities heal: +1/10t.
        let d = dragon_extras(10, 1, false, NORMAL, true);
        assert!(d.crystal_heal_due);
        assert_eq!(d.crystal_heal_amount, 1.0);
        assert_eq!(d.xp_on_death, 12000);
        // Off-cadence, age 0, and no/negative crystals:
        // not due and the amount alone cannot heal.
        for (age, crystals) in
            [(21, 3), (0, 3), (20, 0), (20, -2)]
        {
            let d = dragon_extras(
                age, crystals, true, NORMAL, false);
            assert!(!d.crystal_heal_due,
                    "age {age} crystals {crystals}");
            assert_eq!(d.crystal_heal_amount, 0.0,
                       "age {age} crystals {crystals}");
        }
    }

    #[test]
    fn breath_cadence_is_difficulty_gated_heal_is_not() {
        let d = dragon_extras(20, 2, true, NORMAL, false);
        assert!(d.breath_due);
        assert_eq!(d.breath_damage, DRAGON_BREATH_DAMAGE);
        assert_eq!(d.breath_ticks, DRAGON_BREATH_TICKS);
        assert_eq!(d.contact_damage, 10.0);
        // Not perched / off-cadence: no breath due, but
        // the cloud constants stay readable (entities
        // reads breath_ticks on sitting entry).
        for (age, perched) in [(20, false), (21, true)] {
            let d = dragon_extras(
                age, 2, perched, NORMAL, false);
            assert!(!d.breath_due, "age {age}");
            assert_eq!(d.breath_ticks, DRAGON_BREATH_TICKS);
        }
        // Peaceful/negative: no breath, no contact damage,
        // but crystal healing still runs (the dragon's
        // peaceful exception is existing, not damaging).
        for diff in [PEACEFUL, -1] {
            let d = dragon_extras(20, 2, true, diff, false);
            assert!(!d.breath_due, "diff {diff}");
            assert_eq!(d.contact_damage, 0.0, "diff {diff}");
            assert!(d.crystal_heal_due, "diff {diff}");
            assert_eq!(d.crystal_heal_amount, 2.0,
                       "diff {diff}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wither_steer_finite {
    use super::*;

    #[test]
    fn wither_steer_never_returns_non_finite_velocity() {
        let pos = Vec3::new(0.0, 64.0, 0.0);
        // Corrupt stored velocity, no target: each bad axis
        // reads as no motion, the finite axis is preserved
        // (vy still damped 0.6).
        let v = wither_steer(
            pos,
            Vec3::new(f64::NAN, f64::INFINITY, 2.0),
            None,
            false,
        );
        assert_eq!(v, Vec3::new(0.0, 0.0, 2.0));
        // Corrupt target/pos: no steering is added on top of
        // the (cleaned, damped) velocity.
        for (p, t) in [
            (pos, Vec3::new(f64::NAN, 64.0, 0.0)),
            (Vec3::new(f64::INFINITY, 64.0, 0.0),
             Vec3::new(10.0, 64.0, 0.0)),
        ] {
            let v = wither_steer(
                p,
                Vec3::new(1.0, 1.0, -1.0),
                Some(t),
                false,
            );
            assert_eq!(v, Vec3::new(1.0, 0.6, -1.0));
        }
        // Finite-but-opposite extremes overflow dx to inf
        // (inf/inf = NaN): result must stay finite.
        let v = wither_steer(
            Vec3::new(-1e308, 64.0, 0.0),
            Vec3::new(0.0, 0.0, 0.0),
            Some(Vec3::new(1e308, 64.0, 0.0)),
            true,
        );
        assert!(v.is_finite(), "velocity {v:?}");
        // Normal steering is unchanged.
        let v = wither_steer(
            pos,
            Vec3::new(0.0, 0.0, 0.0),
            Some(Vec3::new(10.0, 64.0, 0.0)),
            false,
        );
        assert!(v[0] > 0.0 && v[1] > 0.0 && v[2] == 0.0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave26_creeper_peaceful_drain {
    use super::*;

    #[test]
    fn machine_peaceful_drain_clamps_corrupt_swell() {
        // A corrupt stored swell above the fuse drains from
        // the fuse cap, agreeing with the stateless core
        // (fuse 999 peaceful -> next_fuse 29), instead of
        // returning an out-of-range swell for metadata.
        let mut m = HostileMachine::Creeper(CreeperFuse {
            swell: 999,
            direction: 1,
            ignited: true,
            charged: false,
        });
        let inp = HostileMachineInput {
            short: "creeper",
            difficulty: PEACEFUL,
            ..Default::default()
        };
        assert_eq!(
            m.tick(&inp),
            HostileMachineOutput::Creeper(
                CreeperAction::Swelling {
                    swell: CREEPER_FUSE_TICKS - 1,
                    direction: -1,
                }
            )
        );
        assert_eq!(
            creeper_tick_decision(999, true, false, PEACEFUL,
                None, false).next_fuse,
            i64::from(CREEPER_FUSE_TICKS - 1)
        );
        // In-range stored swells drain exactly as before,
        // and an unprimed/negative swell stays at 0.
        for (stored, drained) in [(5, 4), (1, 0), (0, 0), (-5, 0)] {
            let mut m = HostileMachine::Creeper(CreeperFuse {
                swell: stored,
                direction: 1,
                ignited: false,
                charged: false,
            });
            assert_eq!(
                m.tick(&inp),
                HostileMachineOutput::Creeper(
                    CreeperAction::Swelling {
                        swell: drained,
                        direction: -1,
                    }
                ),
                "stored swell {stored}"
            );
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave27_blaze_ghast_finite {
    use super::*;

    #[test]
    fn blaze_ghast_never_emit_non_finite_fireball() {
        let pos = Vec3::new(0.0, 64.0, 0.0);
        let target = Vec3::new(10.0, 64.0, 0.0);
        // Normal volley/fire ticks are unchanged and finite.
        let d = blaze_tick_decision(
            1, 0, pos, 1.8, target, 1.8, true, 0, 0.0, 7);
        match d.action {
            BlazeAction::Fireball { aim, start } => {
                assert!(aim.is_finite() && start.is_finite());
            }
            other => panic!("blaze fireball, got {other:?}"),
        }
        let d = ghast_tick_decision(
            19, pos, 4.0, 0.0, target, 1.8, true, NORMAL, 1);
        match d.action {
            GhastAction::Fire { start, aim, .. } => {
                assert!(aim.is_finite() && start.is_finite());
            }
            other => panic!("ghast fire, got {other:?}"),
        }
        // Corrupt height/target_height/yaw fail closed like
        // BowGoal instead of spawning a NaN-aim fireball.
        for (h, th) in [(f64::NAN, 1.8), (1.8, f64::INFINITY)] {
            let d = blaze_tick_decision(
                1, 0, pos, h, target, th, true, 0, 0.0, 7);
            assert!(
                !matches!(d.action, BlazeAction::Fireball { .. }),
                "blaze h={h} th={th}: {:?}", d.action);
        }
        for (h, yaw, th) in [
            (4.0, f64::NAN, 1.8),
            (f64::INFINITY, 0.0, 1.8),
            (4.0, 0.0, f64::NAN),
        ] {
            let d = ghast_tick_decision(
                19, pos, h, yaw, target, th, true, NORMAL, 1);
            assert_eq!(d.action, GhastAction::Idle,
                "ghast h={h} yaw={yaw} th={th}");
            assert_eq!(d.next_charge, 18);
        }
        // Finite-but-extreme geometry overflowing start/aim
        // to inf is also never emitted.
        let far = Vec3::new(0.0, 1.7e308, 0.0);
        let far_target = Vec3::new(10.0, 1.7e308, 0.0);
        let d = blaze_tick_decision(
            1, 0, far, 1.7e308, far_target, 1.8, true, 0, 0.0, 7);
        assert_eq!(d.action, BlazeAction::Idle);
        let d = ghast_tick_decision(
            19, far, 1.7e308, 0.0, far_target, 1.8, true,
            NORMAL, 1);
        assert_eq!(d.action, GhastAction::Idle);
        assert_eq!(d.next_charge, -40);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave28_bow_witch_finite {
    use super::*;

    #[test]
    fn bow_witch_never_emit_non_finite_projectile() {
        // Normal bow release is unchanged and finite.
        let mut goal = BowGoal::new("skeleton", NORMAL);
        goal.using_item = BOW_DRAW_TICKS;
        let mut roll = Roll::new(7);
        let tick = goal.tick(
            "skeleton", Vec3::new(0.0, 64.0, 0.0), 65.62,
            Vec3::new(10.0, 64.0, 0.0), 1.8, true, NORMAL,
            &mut roll);
        match tick.firing {
            BowAction::Shoot(shot) => {
                assert!(shot.start.is_finite()
                    && shot.aim.is_finite());
            }
            other => panic!("bow shoot, got {other:?}"),
        }
        // Finite-but-extreme geometry overflows the aim
        // (opposite ends: xd = inf; far target: flat =
        // sqrt(xd^2) = inf): bow lowers, no arrow, and the
        // attack interval is still re-armed (next tick is
        // Cooldown, not an instant re-draw).
        for (shooter, target) in [
            (Vec3::new(-1e308, 64.0, 0.0),
             Vec3::new(1e308, 64.0, 0.0)),
            (Vec3::new(0.0, 64.0, 0.0),
             Vec3::new(1e200, 64.0, 0.0)),
        ] {
            let mut goal = BowGoal::new("skeleton", NORMAL);
            goal.using_item = BOW_DRAW_TICKS;
            let tick = goal.tick(
                "skeleton", shooter, 65.62, target, 1.8,
                true, NORMAL, &mut roll);
            assert_eq!(tick.firing, BowAction::CancelDraw,
                "shooter {shooter:?} target {target:?}");
            assert_eq!(goal.using_item, 0);
            let tick = goal.tick(
                "skeleton", shooter, 65.62, target, 1.8,
                true, NORMAL, &mut roll);
            assert_eq!(tick.firing, BowAction::Cooldown);
        }
        // Witch: normal throw unchanged; velocity/height
        // overflow (flat pos->target stays small and
        // finite) must not throw a non-finite potion, and
        // the due timer still re-arms to 60.
        let base = WitchFullInput {
            pos: Vec3::new(0.0, 64.0, 0.0), eye_y: 65.62,
            target_feet: Vec3::new(5.0, 64.0, 0.0),
            target_eye_y: 65.62,
            target_velocity: Vec3::new(0.0, 0.0, 0.0),
            target_health: 20.0, target_is_raider: false,
            target_has_slowness: false,
            target_has_poison: false,
            target_has_weakness: false, in_water: false,
            on_fire: false, health: 26.0, max_health: 26.0,
            has_water_breathing: false,
            has_fire_resistance: false, has_speed: false,
            difficulty: NORMAL, sees: true, see_time: 5,
            shoot_cooldown: 0, drinking: false, roll_seed: 5,
        };
        let d = witch_full_decision(&base);
        assert!(d.throw_potion && d.throw_aim.is_finite()
            && d.throw_start.is_finite());
        for input in [
            WitchFullInput {
                target_velocity: Vec3::new(1.7e308, 0.0, 0.0),
                ..base.clone()
            },
            WitchFullInput {
                pos: Vec3::new(0.0, -1e308, 0.0),
                eye_y: -1e308, target_eye_y: 1e308,
                target_is_raider: true, target_health: 3.0,
                ..base.clone()
            },
        ] {
            let d = witch_full_decision(&input);
            assert!(!d.throw_potion && d.potion.is_none()
                && d.throw_effect.is_none() && !d.drop_target,
                "witch overflow: {d:?}");
            assert_eq!((d.throw_start, d.throw_aim,
                        d.throw_speed),
                       (Vec3::new(0.0, 0.0, 0.0),
                        Vec3::new(0.0, 0.0, 0.0), 0.0));
            assert_eq!(d.next_shoot_cooldown, 60);
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wave29_vex_count_saturates {
    use super::*;

    fn vexes(n: i64) -> Vec<EvokerSnapshotMob<'static>> {
        (0..n).map(|id| EvokerSnapshotMob {
            runtime_id: id, short: "vex", dimension: 0,
            dead: false, color: 0,
            pos: Vec3::new(1.0, 0.0, 0.0),
        }).collect()
    }

    // Regression (perf): the count used to walk the whole
    // mob snapshot even though the summon gate only
    // distinguishes 0..=7 from >= 8. It now saturates at 8
    // (scan stops at the eighth vex); below 8 stays exact,
    // and the saturated value still shuts the gate.
    #[test]
    fn vex_count_saturates_at_summon_gate() {
        let origin = Vec3::new(0.0, 0.0, 0.0);
        assert_eq!(evoker_vexes_nearby(origin, 0, &vexes(0)), 0);
        assert_eq!(evoker_vexes_nearby(origin, 0, &vexes(7)), 7);
        assert_eq!(evoker_vexes_nearby(origin, 0, &vexes(8)), 8);
        assert_eq!(evoker_vexes_nearby(origin, 0, &vexes(64)), 8);
        let mut roll = Roll::new(3);
        assert!(!evoker_can_summon(
            evoker_vexes_nearby(origin, 0, &vexes(64)),
            &mut roll));
    }
}

#[cfg(test)]
mod tests_wave30_spider_leap_finite {
    use super::*;

    // Regression: finite-but-opposite-extreme endpoints
    // overflow the leap delta to inf (inf/inf = NaN); with
    // a stale in-band `tdist` the decision used to hand
    // entities a NaN leap velocity to assign to
    // `e.velocity`. It now fails closed like
    // `spider_leap`; an ordinary in-band leap is unchanged.
    #[test]
    fn spider_tick_leap_never_nan() {
        let leap = spider_tick_decision(
            "spider", NORMAL,
            Vec3::new(0.0, 64.0, 0.0),
            Vec3::new(3.0, 64.0, 0.0),
            3.0, true, 0.0,
        ).leap_velocity.expect("in-band leap fires");
        assert_eq!((leap[0], leap[1], leap[2]), (0.5, 0.4, 0.0));
        assert!(spider_tick_decision(
            "spider", NORMAL,
            Vec3::new(-1e308, 64.0, 0.0),
            Vec3::new(1e308, 64.0, 0.0),
            3.0, true, 0.0,
        ).leap_velocity.is_none());
    }
}

#[cfg(test)]
mod tests_wave31_dragon_finite {
    use super::*;

    // Regression: a corrupt stored pos/yaw was handed back
    // for entities to assign — the 2% lerp of a NaN/inf
    // axis is NaN and stays NaN every later tick, and the
    // perch/leaving arms echoed a NaN/inf yaw raw. A
    // non-finite axis now snaps to this tick's target
    // axis (finite axes keep the exact lerp) and a
    // non-finite yaw reads as 0; normal ticks unchanged.
    #[test]
    fn dragon_tick_never_returns_non_finite() {
        // Normal perch tick: exact lerp, yaw echoed.
        let d = dragon_tick_decision(
            800, Vec3::new(10.0, 80.0, 10.0), 45.0);
        assert_eq!(d.flight, DragonFlight::Perching);
        assert_eq!(d.yaw, 45.0);
        assert!((d.next_position[1]
            - (80.0 + (66.0 - 80.0) * 0.02)).abs() < 1e-9);
        // Corrupt pos/yaw on the perch tick.
        let d = dragon_tick_decision(
            800,
            Vec3::new(f64::NAN, f64::INFINITY,
                      f64::NEG_INFINITY),
            f64::NAN,
        );
        assert_eq!(d.next_position, Vec3::new(0.5, 66.0, 0.5));
        assert_eq!(d.yaw, 0.0);
        // Circling: only the corrupt axis snaps to the
        // ring target; finite axes keep the exact lerp.
        let d = dragon_tick_decision(
            1, Vec3::new(f64::NAN, 84.0, 0.0), 123.0);
        assert_eq!(d.next_position[0], d.target[0]);
        assert!((d.next_position[1]
            - (84.0 + (d.target[1] - 84.0) * 0.02)).abs()
            < 1e-9);
        assert!(d.next_position.is_finite()
            && d.yaw.is_finite());
        // Leaving: an inf yaw does not echo back.
        let d = dragon_tick_decision(
            1000, Vec3::new(0.0, 66.0, 0.0), f64::INFINITY);
        assert_eq!(d.flight, DragonFlight::Leaving);
        assert_eq!(d.yaw, 0.0);
    }
}

#[cfg(test)]
mod tests_wave32_warden_investigate_finite {
    use super::*;

    // Regression: the investigate gate measured only the
    // horizontal distance, so a sensed spot with a corrupt
    // (NaN/inf) y passed and was returned as the walk
    // target. It now fails closed; a finite spot beyond
    // 2 blocks horizontally is returned exactly as before.
    #[test]
    fn warden_investigate_never_returns_non_finite_spot() {
        let pos = Vec3::new(0.0, 64.0, 0.0);
        let spot = Vec3::new(5.0, 64.0, 0.0);
        assert_eq!(
            warden_investigate(false, 10, pos, Some(spot)),
            Some(spot));
        for bad_y in [f64::NAN, f64::INFINITY,
                      f64::NEG_INFINITY] {
            assert_eq!(
                warden_investigate(
                    false, 10, pos,
                    Some(Vec3::new(5.0, bad_y, 0.0))),
                None, "bad_y {bad_y}");
        }
        // Within the 2-block horizontal gate still idles,
        // whatever the height difference.
        assert_eq!(
            warden_investigate(
                false, 10, pos,
                Some(Vec3::new(1.0, 200.0, 0.0))),
            None);
    }
}

#[cfg(test)]
mod tests_wave33_guardian_negative_dist {
    use super::*;

    // Regression: `keeps_target` squared `tdist` before any
    // validity check, so a corrupt negative distance read as
    // a real one (-10 -> dist2 100 > 9) and the guardian kept
    // its target. It now fails closed like the beam gate;
    // real distances keep/drop exactly as before.
    #[test]
    fn guardian_never_keeps_target_at_negative_dist() {
        for elder in [false, true] {
            for bad in [-10.0, -1.0, f64::NAN, f64::INFINITY] {
                // Full charge + sight: still no keep, no
                // charge accrual, no beam.
                let d = guardian_tick_decision(
                    elder, NORMAL, bad, true, 79);
                assert!(!d.keeps_target, "elder {elder} bad {bad}");
                assert_eq!(d.next_charge, 0);
                assert_eq!(d.beam_damage, None);
                assert_eq!(d.beam_magic, 0.0);
            }
        }
        // Unchanged real-distance verdicts: normal guardian
        // keeps beyond 3 and drops at 3, elder keeps point
        // blank.
        assert!(guardian_tick_decision(
            false, NORMAL, 10.0, true, 0).keeps_target);
        assert!(!guardian_tick_decision(
            false, NORMAL, 3.0, true, 0).keeps_target);
        assert!(guardian_tick_decision(
            true, NORMAL, 1.0, true, 0).keeps_target);
    }
}

#[cfg(test)]
mod tests_wave34_warden_prefers_boom_finite {
    use super::*;

    // Regression: `!melee_reachable` bypassed every distance
    // check, so a corrupt distance (NaN/negative/inf) still
    // preferred sonic boom whenever navigation said melee
    // was unreachable and the cooldown was ready. It now
    // fails closed like the other distance gates; real
    // distances keep their exact verdicts, boundary included.
    #[test]
    fn warden_never_prefers_boom_at_corrupt_dist() {
        for bad in [-10.0, -1.0, f64::NAN, f64::INFINITY,
                    f64::NEG_INFINITY] {
            for melee_reachable in [false, true] {
                assert!(
                    !warden_prefers_boom(
                        bad, melee_reachable, true),
                    "bad {bad} reachable {melee_reachable}");
            }
        }
        // Unchanged real-distance verdicts.
        assert!(warden_prefers_boom(10.0, true, true));
        assert!(warden_prefers_boom(2.0, false, true));
        assert!(!warden_prefers_boom(2.0, true, true));
        assert!(!warden_prefers_boom(10.0, false, false));
        // Boundary: exactly 4 is melee range, not beyond it,
        // unless melee cannot reach the target at all.
        assert!(!warden_prefers_boom(4.0, true, true));
        assert!(warden_prefers_boom(4.0, false, true));
    }
}

#[cfg(test)]
mod tests_wave35_wither_dead_and_head_finite {
    use super::*;

    // Regression: `wither_powered` had no alive gate, so a
    // dead wither (health <= 0) read as powered/armored and
    // stayed arrow-immune; and `wither_head_pos` echoed
    // corrupt pos/yaw/scale raw, handing the steer decision
    // NaN/inf (or negative-scale inverted) head positions.
    // Both now fail closed; alive/normal verdicts exact.
    #[test]
    fn dead_wither_is_not_powered_or_arrow_immune() {
        for dead in [0.0, -5.0] {
            assert!(!wither_powered(dead, 300.0), "health {dead}");
            assert!(!wither_arrow_immune(dead, 300.0),
                    "health {dead}");
        }
        // Unchanged alive verdicts, half-health boundary in.
        assert!(wither_powered(150.0, 300.0));
        assert!(wither_arrow_immune(0.5, 300.0));
        assert!(!wither_powered(151.0, 300.0));
        assert!(!wither_powered(f64::NAN, 300.0));
    }

    #[test]
    fn wither_head_pos_never_non_finite() {
        // Normal heads exact: centre +3y, sides 1.3 out.
        let pos = Vec3::new(0.0, 64.0, 0.0);
        assert_eq!(wither_head_pos(pos, 0.0, 0, 1.0),
                   Vec3::new(0.0, 67.0, 0.0));
        assert_eq!(wither_head_pos(pos, 0.0, 1, 1.0),
                   Vec3::new(1.3, 66.2, 0.0));
        // Corrupt pos/yaw/scale: finite, unscaled offsets.
        for head in 0..3 {
            let p = wither_head_pos(
                Vec3::new(f64::NAN, f64::INFINITY,
                          f64::NEG_INFINITY),
                f64::NAN, head, f64::NAN);
            assert!(p.is_finite(), "head {head}: {p:?}");
        }
        for bad_scale in [0.0, -2.0, f64::INFINITY] {
            assert_eq!(wither_head_pos(pos, 0.0, 0, bad_scale),
                       Vec3::new(0.0, 67.0, 0.0),
                       "scale {bad_scale}");
        }
        // Finite-but-huge scale overflows the offset to inf;
        // that axis scrubs back to the body axis.
        assert_eq!(wither_head_pos(pos, 0.0, 0, 1e308),
                   Vec3::new(0.0, 64.0, 0.0));
    }
}

#[cfg(test)]
mod tests_wave36_cube_size_clamped {
    use super::*;

    // Regression: cube size was only floored (`size.max(1)`),
    // never capped, so a corrupt stored size scaled without
    // bound — i32::MAX read as ~4.6e18 health / huge armor and
    // speed in `cube_stats` (spawn traits, attack spec, magma
    // armor) and ~3.2e9 melee in the live `cube_tick_decision`.
    // Sizes in this build are 1/2/4 (`cube_spawn_size`); the
    // clamp keeps every real size bit-identical.
    #[test]
    fn corrupt_cube_size_reads_as_largest_real_cube() {
        // Real sizes unchanged.
        assert_eq!(cube_stats("slime", 4).0, 16.0);
        assert_eq!(cube_stats("magma_cube", 2).1, 4.0);
        assert_eq!(cube_tick_decision(
            "magma_cube", 4, HARD, true, true, 5, 15, 9)
            .melee_damage, 6.0);
        assert_eq!(cube_tick_decision(
            "slime", 4, NORMAL, true, true, 5, 15, 9)
            .melee_damage, 4.0);
        assert_eq!(cube_tick_decision(
            "slime", 1, NORMAL, true, true, 5, 15, 9)
            .melee_damage, 0.0);
        // Corrupt sizes clamp to the 1..=4 domain everywhere.
        for bad in [5, 100, i32::MAX] {
            assert_eq!(cube_stats("magma_cube", bad),
                       cube_stats("magma_cube", 4),
                       "size {bad}");
            assert_eq!(cube_tick_decision(
                "magma_cube", bad, HARD, true, true, 5, 15, 9)
                .melee_damage, 6.0, "size {bad}");
        }
        for bad in [0, -3, i32::MIN] {
            assert_eq!(cube_stats("slime", bad),
                       cube_stats("slime", 1), "size {bad}");
            assert_eq!(cube_tick_decision(
                "slime", bad, NORMAL, true, true, 5, 15, 9)
                .melee_damage, 0.0, "size {bad}");
        }
        // Transitive readers of `cube_stats` inherit the cap.
        assert_eq!(hostile_attack_spec(
            "magma_cube", NORMAL, i32::MAX, false)
            .melee_damage, Some(6.0));
        assert_eq!(hostile_spawn_traits(
            "slime", i32::MAX, false, None, None)
            .max_health, Some(16.0));
        assert_eq!(hostile_damage_decision(&HostileDamageInput {
            short: "magma_cube", size: i32::MAX,
            ..Default::default()
        }).armor, 12.0);
    }
}

#[cfg(test)]
mod tests_wave37_breeze_bare_wind_charge_immune {
    use super::*;

    // Regression: `hostile_damage_decision` recognised only
    // the prefixed "minecraft:wind_charge" for breeze
    // immunity, while `breeze_deflects` (WAVE23) accepts the
    // bare form entities uses for damage causes/shorts. A
    // bare "wind_charge" thrown by another breeze therefore
    // read as neither deflectable nor immune and dealt
    // damage `breeze_wind_charge_hurts(true)` says it must
    // not. Both name forms now read immune; a player-thrown
    // charge still hurts, and other projectiles still
    // deflect without immunity.
    #[test]
    fn breeze_immune_to_bare_and_prefixed_own_wind_charge() {
        for name in ["wind_charge", "minecraft:wind_charge"] {
            let own = hostile_damage_decision(&HostileDamageInput {
                short: "breeze",
                projectile: Some(name),
                wind_charge_by_breeze: true,
                ..Default::default()
            });
            assert!(own.immune, "name {name}");
            assert!(!own.deflect_projectile, "name {name}");
            // Player-thrown: hurts, still not deflectable.
            let player = hostile_damage_decision(&HostileDamageInput {
                short: "breeze",
                projectile: Some(name),
                wind_charge_by_breeze: false,
                ..Default::default()
            });
            assert!(!player.immune, "name {name}");
            assert!(!player.deflect_projectile, "name {name}");
        }
        // Unchanged neighbours: arrow deflects, no immunity;
        // fall damage stays immune with no projectile.
        let arrow = hostile_damage_decision(&HostileDamageInput {
            short: "breeze",
            projectile: Some("arrow"),
            ..Default::default()
        });
        assert!(arrow.deflect_projectile && !arrow.immune);
        let fall = hostile_damage_decision(&HostileDamageInput {
            short: "breeze",
            fall: true,
            ..Default::default()
        });
        assert!(fall.immune && !fall.deflect_projectile);
    }
}
