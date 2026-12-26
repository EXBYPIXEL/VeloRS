#![allow(dead_code)]

// BH lane 2026-12-18 (this file only, NO cargo):
// FlagSet::changed_from called Velors's
// bedrock_dirty_ids on every pose check, including
// the unchanged-pose common case (same two flag
// words tick after tick), where the dirty set is
// provably empty. Identical words now return false
// directly; any difference still goes through the
// Velors dirty decision unchanged, so the verdict
// is identical for every pair (oracle-pinned
// against bedrock_dirty_ids itself in the
// regression test; standalone mock harness: dirty
// calls 2M -> 0 on the equal path). Candidate only.

// BH lane 2026-12-18 (this file only, NO cargo):
// SwingGate::note_server_swing overwrote the last
// server-swing tick unconditionally, so a stale /
// out-of-order note (tick 90 after tick 100) moved
// the gate backwards and reopened the 2t echo
// window -- a client echo 1t after the real server
// swing read due and double-swung for seers, the
// exact relay the gate exists to suppress. The
// note now keeps the max tick; identity on every
// monotonic note sequence (the real tick order),
// pinned by the regression test. Candidate only.

// BH lane 2026-12-18 (this file only, NO cargo):
// emit::call scanned all three ready-site tables
// (6+9+3 rows) before checking the landed
// site-None list, so every production emit
// constructor (mob melee, shield block, door
// toggle, elder curse, ...) paid 18 string
// compares that could only miss. The landed list
// is now the match arm checked first (same single
// list, no copy); owed constructors still scan
// and still assert a row exists. Site verdicts
// identical for every constructor, pinned by the
// regression test. Candidate only.

// BH lane 2026-12-18 (this file only, NO cargo):
// note_instrument was up to 16 sequential
// str::contains needle scans per NoteBlock cue
// (redstone music bursts), each rebuilding a
// pattern searcher over a ~20-byte block id; now
// one byte pass records which needles are present
// (first-byte dispatch + starts_with) and the
// precedence chain evaluates the flags in the
// exact old order, infested_ (highest needle)
// returning on sight. Needles are ASCII, so the
// byte scan matches contains on every input,
// non-ASCII included; oracle-pinned over 110k
// needle-fragment triples in the regression test
// (standalone rustc: ~5x faster on realistic ids).
// Candidate only.

// BH lane 2026-12-18 (this file only, NO cargo):
// PlaySound/StopSound name fold fast path -- every
// cue/plugin sound paid packets::bedrock_note_sound
// (5 prefix strips + a 27-row case-insensitive
// instrument scan) even though dotted non-note names
// (item.shield.break, random.pop, ...) can never be
// an instrument (no NOTE_INSTRUMENTS entry contains
// a dot; pinned in the regression test) and the 16
// exact note.* names note_instrument emits fold to
// themselves. Those now pass through directly; every
// other spelling (bare instrument, note.bass,
// block.note_block.*, imitate.*, case variants)
// still goes through the single-owner fold, so wire
// bytes are identical for every input. Candidate only.

// BH lane 2026-12-18 (this file only, NO cargo):
// valid_wire_name was a chars() Unicode-table scan
// per BlockPlace/NoteBlock/Emote cue for names that
// are ASCII by construction (dotted sound names,
// minecraft: block ids, emote ids); now a single
// byte pass, falling back to the exact char scan
// only when a non-ASCII byte appears. Result
// identical for every input (ASCII union of
// is_whitespace/is_control is <=0x20 or 0x7F;
// oracle-pinned in the regression test).
// Candidate only.

// BH lane 2026-12-18 (this file only, NO cargo):
// note_pitch was a libm powf per note-block cue for
// a 25-value domain (pitch clamped 0..=24); now a
// const table lookup. Entries are the exact f32
// results of the old 2^((pitch-12)/12) powf (bits
// pinned in the regression test), so wire pitch
// bytes are identical for every input, clamped
// out-of-range included. Candidate only.

// BH lane 2026-12-18 (this file only, NO cargo):
// direct packet builders hardened to the same wire
// invariants plan_cues/emit already enforce --
// negative runtime no longer sign-extends into a
// bogus varuint (animate/actor-event/emote fall
// back to 0, never an empty packet: callers
// broadcast the return value), non-finite vec3
// components fall back to 0 (level/level-sound/
// particle), PlaySound pos clamps inside the 2^28
// wire limit instead of saturating pos*8 and
// non-finite volume/pitch fall back to 1.0.
// Valid inputs byte-identical; regression test
// written, not run. Candidate only.

// BH lane 2026-12-18 (this file only, NO cargo):
// cue packet builders pre-size their buffers
// (was Vec::new() growth per packet) and the
// warden beam pre-sizes its cue vec; wire bytes
// unchanged, existing wire-shape tests cover it.

// BH lane 2026-12-18 (this file only, NO cargo):
// Emote planner id domain completed -- the landed
// PK_EMOTE handler validates id non-empty, <=128
// (CATALOG emote row), but plan_cues only checked
// valid_wire_name + length_ticks, so a >128-byte
// id formed a relay cue the handler itself rejects.
// Now EMOTE_ID_MAX_LEN=128, plan nothing past it;
// real emote ids (UUID-shaped) unaffected, trigger
// stays DirectPacketBypass planner-only, no row
// flipped, counts unchanged. Test written, not run.
// BH lane 2026-12-18 (this file only, NO cargo;
// server.rs/entities.rs read-only re-grep): emit
// partition reconciled with live callers --
// FireworkBlast LANDED (entities pushes
// EntityEvent::FireworkBlast at lifetime expiry
// and angled hit, server blast_attached_firework
// + the apply_entity_event arm both send_cues it;
// 53 production send_cues sites) and WaterSplash
// left send_cues (the auth-input splash now
// broadcasts the Velors doWaterSplashEffect
// PlaySound + particles directly). Partition
// 40 wired + 6 server-ready owed + 27 planner-only
// (10 DirectPacketBypass) = 73. No CATALOG row
// flipped: firework/water rows stay Partial until
// EXBY phone-verifies; never send_cues
// WaterSplash on top of the direct splash.

// Vanilla Bedrock (1.21.50 / protocol 766) animation & event catalog
// plus pure helpers — worker K, 072-animations.
//
// Pure by design: no state and no server imports (direct
// `velors_core` calls for UseAnimation/ArmPose, plus the
// `crate::velors_adapter` name tables adopted in step 3),
// declared in `lib.rs`
// since wave 1 (pose flags + chest lid + bell + CompletedUsingItem
// wired in server.rs/packets.rs, not yet phone-verified).
// Remaining call sites are listed in [`INTEGRATOR_WIRING`] and
// the 072-wave2-C PARALLEL_NOTES section; [`plan_cues`] builds
// the packets for the one-shot rows so each hook is one loop.
//
// Cue honesty (BH PERSIST-ANIM audit, 2026-12-15): a
// [`CueTrigger`] existing in [`plan_cues`] is NOT wiring.
// Only the triggers in [`WIRED_CUE_TRIGGERS`] reach a
// server.rs `send_cues` call on a real gameplay path
// today (BH-hooks held-use wiring landed during this
// audit; re-grep `send_cues` before trusting the list);
// every
// other trigger is planner-only until its hook lands, and
// its CATALOG row must stay Partial/Missing. CATALOG
// `Wired` means the packet is actually sent on the real
// gameplay path (audited against server.rs/packets.rs/
// entities.rs send sites, not comments); rows that were
// sent with the wrong audience/sound or a missing half
// were downgraded to Partial in this audit.
// BH anim18 re-audit (2026-12-15, server.rs read-only):
// `send_cues` call sites are exactly the nine triggers in
// [`WIRED_CUE_TRIGGERS`] (UseStart/UseStop/UseTick/
// UseComplete/CrossbowCharged/BowShoot/CrossbowShoot/
// TridentThrow/DispenserFire) — no new trigger landed.
// FIVE of the six anim18 server conditions HAVE landed
// and their rows flipped Partial -> Wired: `swing_arm`
// broadcasts `exclude=Some(addr)`; `release_item`
// interrupt + unusable (+ plugin-cancel) paths send
// CompletedUsingItem before clearing eating, burp on
// potion finish via UseComplete; the 20t lid heartbeat
// resends both double-chest halves (deduped); shulker
// lid sounds are `random.shulkerboxopen/closed` via
// `sound::SHULKER_BOX_OPEN/CLOSE`. The one remaining
// [`ANIM18_PENDING_FLIPS`] row is knockback motion.
// Re-audit 2026-12-15 (entities.rs/server.rs read-only):
// `knockback_player` broadcasts SetActorMotion to seers,
// entities.rs now emits `EntityEvent::MobMotion` at the
// damage_mob + explode wind-burst/TNT-push sites, and
// server.rs `apply_entity_event` has the unthrottled
// `broadcast_to_seers` + `set_actor_motion_packet` arm.
// The row is nevertheless HELD Partial in this lane
// (flip procedure + phone verify pending, see
// [`KNOCKBACK_MOTION_FLIP_HOOK`] step 6) — do not flip
// it from this file alone.
// Wired rows are exactly [`EXPECTED_WIRED_NOW`] (19);
// [`EXPECTED_WIRED_AFTER_ANIM18`] (20) is that set plus
// the held knockback flip.
// BH lane (animations, 2026-12-16, this file only):
// `plan_cues` now has a trigger for every Missing row and
// every code-needed Partial row in docs/ANIMATIONS_AUDIT.md
// (riptide/barrel/piston/TNT-minecart/warden/emote/mob
// swing/door/bell/conduit/firework/boat-row/fishing/
// pickup-pop/potion-splash/tame/villager/guardian/plate/
// crossbow-stage/goat-horn-variant; piglin admire is
// pose-flag state, zero cues by design). [`EVENT_WIRING`]
// maps each such row to its trigger and the exact real
// server/entities emit site that must call `send_cues`.
// That is planner completeness, NOT wiring: no server.rs /
// entities.rs emit site was added from this lane, no row
// flipped, `WIRED_CUE_TRIGGERS` unchanged (9). Rows stay
// Missing/Partial until the integrator lands the emit and
// EXBY phone-verifies.
// BH wave2 verify (2026-12-16, this file only, NO cargo;
// server.rs/entities.rs read-only re-grep): `send_cues`
// sites are still exactly the nine [`WIRED_CUE_TRIGGERS`]
// (no new trigger landed). EVENT_WIRING sites were
// corrected to the real current emit points and their
// double-play traps: bonemeal LevelEvent 2005 is ALREADY
// broadcast on both server paths (row Missing -> Wired,
// removed from EVENT_WIRING, do not send Bonemeal cue);
// morning wake Animate 3, PvP crit/magic-crit Animate
// 4/5, warden sonic-boom sound_event, piston
// tile.piston.out/in Effect::Sound, redstone-bell
// block.bell.hit Effect::Sound, squid/tame-fail/potion
// basic_smoke particles and tame-success ActorEvent 21
// already exist — the matching rows flipped Missing ->
// Partial and their cues must REPLACE, not stack on,
// those emits. Elder-guardian curse currently emits the
// WRONG ActorEvent 64 (caravan) on the elder per cursed
// player; ravager roar emits the WRONG ActorEvent 62
// (complete-trade) and had no CATALOG row/planner at
// all — both now have planners (ElderGuardianCurse,
// RavagerRoar LevelEvent 2022). BlockPlace planner
// added as the phone-verify fallback (no place sound
// exists server-side today). Mob metadata key 92
// (extended flags) is hard-coded 0 in entities.rs, so
// ADMIRING/SONIC_BOOM pose flags cannot reach clients
// until that encoder carries them. Counts after this
// verify: Wired 19, Partial 57, Missing 17,
// ClientDriven 4 (97 rows); EVENT_WIRING 51 entries.
// No row flipped on planner strength alone; bonemeal
// flipped only because its packet is really broadcast.
// BH lane 2026-12-16 (this file only, NO cargo):
// [`SERVER_READY_EMIT_SITES`] pins the next 12 unwired
// cue triggers (Piston/TntMinecartPrime/WardenSonicBoom/
// MobMeleeSwing/DoorToggle/FireworkBlast/PotionSplash/
// Tame/GuardianAttack/GoatHornVariant/RavagerRoar/
// ElderGuardianCurse) to exact `send_cues` call templates
// (runtime/pos/dim/self_addr sources, edge guard, and the
// existing emit each cue must REPLACE, never stack on).
// Server-ready planner data, NOT wiring: no server.rs /
// entities.rs site was added from this lane and no
// CATALOG row flipped. Duplicate BlockEvent builders are
// labelled at [`BLOCK_EVENT_BUILDER_CANONICAL`]: this
// file's builder is canonical, the packets.rs pair is
// the duplicate to delete (outside this lane's file).
// BH reconcile 2026-12-16 (this file only, NO cargo;
// server.rs/entities.rs read-only re-grep, supersedes
// the nine-trigger claims above): server.rs now has 42
// `self.send_cues(` call sites (entities.rs 0 — it
// cannot reach `send_cues`) covering 33 distinct
// triggers, and [`WIRED_CUE_TRIGGERS`] is updated
// 9 -> 33 to match exactly. The 24 newly wired:
// Barrel/BellRing/BoatRow/ConduitPulse/Crit/
// CrossbowStage/FallLand/FireworkLaunch/FishingCast/
// FishingReel/ItemPickupPop/Jukebox/LevelUp/NoteBlock/
// Piston/PressurePlateClick/RespawnAppear/RiptideSpin/
// ShieldDisabled/Teleport/VillagerMood/WakeUp/
// WaterSplash/XpOrbPickup. That is emit-site wiring,
// NOT phone proof: no CATALOG row flipped in this lane
// (Wired 19 / Partial 57 / Missing 17 unchanged), row
// flips + EVENT_WIRING/PARTIAL_HOOKS pruning for the
// landed triggers are owed after EXBY phone-verifies.
// [`SERVER_READY_EMIT_SITES`] stays 12 owed planner
// triggers: Piston landed server-side so it left the
// table, SquidInk took its slot. Duplicate BlockEvent
// builder re-verified: canonical here, packets.rs pair
// still unused outside packets.rs, deletion owed there.
// BH wave5 (2026-12-16, this file only, NO cargo;
// server.rs/entities.rs read-only re-grep): still 42
// `self.send_cues(` sites / 33 distinct triggers in
// server.rs, 0 in entities.rs, and all 12
// [`SERVER_READY_EMIT_SITES`] triggers are still absent
// from both files — none landed, none flipped. The
// string call templates are replaced by typed
// [`emit`] constructors returning [`EmitCall`] (exact
// `send_cues` argument tuple; elder-curse requires the
// player addr, door-toggle encodes its edge guard).
// That is API preparation, NOT wiring: no server.rs /
// entities.rs site calls them yet. Duplicates deleted
// in-file: the 12 [`EVENT_WIRING`] rows that repeated
// [`SERVER_READY_EMIT_SITES`] (51 -> 39 entries; the
// emit-site table is canonical for those rows).
// Tests for the new API are written, not run (no-cargo
// lane); integrator must run them before trusting.
// BH lane 2026-12-16 (this file only, NO cargo): emit
// constructors are now validating `Option` builders
// (runtime > 0, finite pos, dim 0..=2, aux >= 0) and
// `EmitCall` fields are private with accessors, so a
// call cannot be forged past its guard — still zero
// external callers, still NOT wiring. Fixed live wire
// defect: `put_block_pos` sign-extended negative y to
// a 10-byte varuint (deepslate chest lid via wired
// `container_lid_packet`, PlaySound below y=0); now
// the varuint32 u32 pattern, codec::block_pos parity.
// `plan_cues` no longer plays a wrong sound for
// out-of-range DoorToggle/GoatHornVariant/
// CrossbowStage variants (empty plan).
// BH audit 2026-12-16 (this file only, NO cargo;
// server.rs/entities.rs read-only re-grep): production
// callers re-verified - 42 `self.send_cues(` sites /
// 33 distinct triggers in server.rs, 0 in entities.rs,
// ZERO production callers of typed `emit::` (12
// SERVER_READY_EMIT_SITES still planner-only). Two
// production paths bypass `send_cues`: emote relay
// (PK_EMOTE -> packets::emote_packet; CueTrigger::Emote
// id is &'static str) and armor equip/swap
// (broadcast_armor_equipment). Stale PARTIAL_HOOKS /
// EVENT_WIRING "code owed" entries for landed emits
// (crossbow stage-2, shield-disabled, respawn-appear,
// plate edges, note instrument, hand bell direction,
// conduit BE sync, wake funnel, boat row, fishing
// cast/reel, pickup pop, teleport both ends, villager
// happy, mount pose, fall/water edges) now say
// phone-verify; NO CATALOG row flipped (Wired 19 /
// Partial 57 / Missing 17), no guard weakened. Real
// gaps unchanged: 12 emit sites, mob-side crit,
// trident held charge, goat-horn variant, redstone
// bell swing, villager angry, firework blast, key-92.
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs/entities.rs/mob_passive.rs/mob_hostile.rs
// read-only re-grep): the 12 SERVER_READY_EMIT_SITES plan
// re-verified against the real emit sites. Still 42
// `self.send_cues(` sites / 33 triggers in server.rs, 0
// in entities.rs, ZERO production `emit::` callers, all
// 12 triggers still absent — planner only, no row
// flipped (Wired 19 / Partial 57 / Missing 17). Stale
// replace/guard text corrected: squid emits
// ink_particle/glow_ink_particle (not basic_smoke);
// ravager wrong ActorEvent 62 exists at TWO sites
// (damage_mob 25% roll AND hostile decision.roar_fired)
// — both must be replaced and deduped to one cue;
// warden already emits a sonic_explosion particle line
// beside sound_event (cue replaces both, never stacks);
// guardian target is written enc(37) while
// meta_key::TARGET_EID=6 / LEAD_HOLDER_EID=37, so the
// encoder key is owed a fix before phone-verify, and
// the beam-start edge is charge 0 -> next_charge 1 (no
// explicit decision field); firework has NO rocket
// fuse/lifetime (only generic projectile age>1200
// despawn), so the blast edge must be built, not just
// hooked. INTEGRATOR_WIRING item 18 / knockback step 6
// counts fixed 18 -> 19 wired rows, nine -> 33 triggers.
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs/entities.rs read-only re-grep, supersedes
// the 42-site / 33-trigger / 12-owed counts above):
// GoatHornVariant LANDED server-side — the goat_horn
// arm reads held stack.meta (not NBT), begin_use_cue
// skips the variant-0 UseStart, and the first
// production `emit::` caller feeds
// emit::goat_horn_variant(...).args() to send_cues.
// Now 43 `self.send_cues(` sites / 34 distinct
// triggers in server.rs, 0 in entities.rs;
// WIRED_CUE_TRIGGERS 33 -> 34, SERVER_READY_EMIT_SITES
// 12 -> 11 (other 11 triggers still absent outside
// this file). EmitCall.site is now Option: None only
// for the landed goat constructor, Some(row) for the
// 11 owed. No CATALOG row flipped (goat horn stays
// Partial, Wired 19 / Partial 57 / Missing 17) until
// EXBY phone-verifies; fallback trap named in
// PARTIAL_HOOKS (pose set before emit validation).
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs/entities.rs/mob_passive.rs read-only
// re-grep): still 43 `self.send_cues(` sites / 34
// distinct triggers in server.rs, 0 in entities.rs,
// all 11 SERVER_READY_EMIT_SITES triggers still absent
// outside this file — none landed, none flipped.
// Counts honest/unchanged: Wired 19, Partial 57,
// Missing 17, ClientDriven 4 (97 CATALOG rows).
// SquidInk (first owed site) cannot be wired from
// this file: its only missing hop is in entities.rs,
// pinned step-by-step in [`SQUID_INK_EMIT_BLOCKER`]
// (server.rs already broadcasts forwarded ActorEvents
// to seers, so no send_cues/server change is needed).
// Row stays Partial until that hop lands + phone test.
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs/entities.rs/block_tick.rs read-only
// re-grep): emit catalog partitioned honestly.
// CueTrigger has 73 variants = 34 [`WIRED_CUE_TRIGGERS`]
// (43 `self.send_cues(` sites in server.rs, 0 in
// entities.rs; one site selects BowShoot/
// CrossbowShoot, one feeds emit::goat_horn_variant)
// + 11 [`SERVER_READY_EMIT_SITES`] owed + 28
// [`PLANNER_ONLY_TRIGGERS`], each classified by why
// it is not send_cues-wired (8 direct-packet bypass,
// 5 superseded by Use* cues, 3 ACTION_ANIM_WIRING
// owed, 9 EVENT_WIRING owed, 1 pose-only zero-cue,
// 1 fallback-only, 1 client-driven). Planner-only
// is NOT wiring and bypass is NOT send_cues: no
// CATALOG row flipped (Wired 19 / Partial 57 /
// Missing 17 / ClientDriven 4, 97 rows), no guard
// weakened. [`emit_class`] resolves any trigger
// name against the three tables.
// BH lane 0520 (2026-12-16, this file only, NO cargo;
// server.rs read-only re-grep): swing/hurt/eat states.
// Live today: swing_arm Animate 1 exclude=swinger on
// attack/mine/break/use/PvP/mob-attack, damage_player_from
// ActorEvent 2 broadcast when health dealt > 0, eat/drink
// UseStart/UseTick/UseComplete via begin_use + tick loop.
// Gaps found, planner/decision only (NOT wiring, no row
// flipped): (1) PK_ANIMATE client swing echo is ignored
// server-side, so air swings never reach seers —
// CueTrigger::PlayerSwing + SwingGate dedupe vs swing_arm;
// (2) shield-block ActorEvent 81 + sound go to self only
// and absorption-only damage sends no hurt flash —
// hurt_anim() copies Velors living_hurt broadcast/mark
// rules (fresh only; blocked -> shield cue, not hurt);
// (3) milk completion sends UseComplete (burp) with no
// ActorEvent 78 — CueTrigger::MilkComplete replaces it in
// the milk branch; (4) eat UseTick is aligned to the
// global tick (% 4), not use start — use_tick_due().
// Exact caller sites are in ACTION_ANIM_WIRING below.
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs read-only re-grep): emit catalog extended
// to the 3 ActionWiringOwed triggers. Still 43
// `self.send_cues(` sites / 34 triggers in server.rs,
// PK_ANIMATE echo still ignored ({} arm), shield-block
// ActorEvent 81 still self-only, milk finish still
// UseComplete{Drink} without ActorEvent 78 — none
// landed, no CATALOG row flipped (Wired 19 / Partial
// 57 / Missing 17 / ClientDriven 4, 97 rows; partition
// still 34 + 11 + 28 = 73). New: typed emit::
// player_swing / shield_blocked / milk_complete
// constructors (addr required: SeersNotSelf exclusion
// / seers broadcast / SelfOnly completion) pinned in
// [`ACTION_READY_EMIT_SITES`]; EmitCall.site now
// resolves against either ready table, goat remains
// the only site-less (landed) constructor. Planner/API
// only, NOT wiring.
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs/entities.rs read-only re-grep): adapter
// adoption step 3 LANDED here — the four local name
// tables (UseKind/ArmPose velors_name +
// from_velors_name) are deleted and delegate to
// `crate::velors_adapter` (velors_use_animation_name/
// _from_name, velors_arm_pose_name/_from_name) through
// to_velors()/from_velors(). Verified exact before
// the swap: 12 use names incl. `none`, 11 arm-pose
// names incl. `bow_and_arrow`; both unknown-name folds
// stay in the wrappers (unknown -> UseKind::None /
// ArmPose::Empty, incl. "custom"; ArmPose name
// unwrap_or("empty") is unreachable via to_velors
// because Custom has no Bedrock form). Signatures and
// callers unchanged; enum<->Velors conversions stay
// lane-owned. Emit catalog continued to the 9
// EventWiringOwed triggers: typed emit:: constructors
// + [`EVENT_READY_EMIT_SITES`] (edge-guarded golem
// flower / wolf shake). Still 43 `self.send_cues(`
// sites / 34 triggers in server.rs, 0 in entities.rs,
// all 9 triggers absent outside this file — planner/
// API only, NOT wiring, no CATALOG row flipped
// (Wired 19 / Partial 57 / Missing 17 /
// ClientDriven 4, 97 rows; partition 34+11+28=73).
// Tests written, not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs/entities.rs read-only re-grep): adapter
// swap continued — `block_centre` now delegates to
// `crate::velors_adapter::bedrock_block_centre`
// (Velors Vec3::from_block + 0.5, f64 -> f32 at the
// Bedrock cue boundary). Identical to the deleted
// local `pos as f32 + 0.5` for |pos| < 2^23; beyond
// that it rounds the true centre instead of the
// already-rounded f32 coordinate (more accurate, not
// a weakening). Emit catalog completed: the last 3
// planner-only singletons (PiglinAdmire pose-only,
// BlockPlace fallback-only, Jump client-driven) get
// guarded typed constructors in
// [`CONDITIONAL_READY_EMIT_SITES`] — each returns
// `None` unless its precondition is proven (admire
// state flip / 2-client phone test proved non-placers
// hear nothing / mob with upward velocity), so none
// can fire on speculation. The 8 DirectPacketBypass
// + 5 SupersededPlanner triggers deliberately get NO
// constructor: their packet already goes out on
// another path, a typed emit would only invite
// double-play. Coverage now: 34 send_cues-wired +
// 26 owed constructors (11 server + 3 action + 9
// event + 3 conditional) + 13 constructor-less by
// design = 73. Still 43 `self.send_cues(` sites /
// 34 triggers in server.rs, 0 in entities.rs, all 3
// conditional triggers absent outside this file —
// planner/API only, NOT wiring, no CATALOG row
// flipped (Wired 19 / Partial 57 / Missing 17 /
// ClientDriven 4, 97 rows; partition 34+11+28=73).
// Tests written, not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs read-only re-grep): still 43
// `self.send_cues(` sites / 34 triggers, and those
// sites call `plan_cues` directly, bypassing the
// emit constructors' validation. `plan_cues` now
// guards itself: runtime < 0 (sign-extended varuint)
// or non-finite pos plans nothing (runtime 0 stays
// legal for block/level cues), and invalid payloads
// (riptide level outside 1..=3, potion aux < 0,
// empty emote id / block-place sound) plan nothing
// instead of a clamped/wrong cue — same rule the
// DoorToggle/GoatHornVariant/CrossbowStage arms
// already followed. `crossbow_stage_sound` likewise
// returns None outside stages 0..=3 instead of
// replaying loading-end. Live-path hardening only:
// no CATALOG row flipped (Wired 19 / Partial 57 /
// Missing 17 / ClientDriven 4), no guard weakened,
// tests written not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs read-only re-grep, supersedes the
// 43-site / 34-trigger / action-owed counts above):
// all five ACTION_ANIM_WIRING items LANDED server-side.
// MilkComplete + ShieldBlocked send via emit::
// milk_complete / shield_blocked -> send_cues (now 45
// `self.send_cues(` sites / 36 distinct triggers,
// entities.rs 0; WIRED_CUE_TRIGGERS 34 -> 36); the
// PK_ANIMATE air-swing echo relays through swing_arm
// behind SwingGate (PlayerSwing = DirectPacketBypass,
// identical Animate 1 wire packet, NOT send_cues —
// emit::player_swing deleted so it cannot double-swing
// on top of swing_arm); absorption-only damage now
// broadcasts ActorEvent 2; eat/brush UseTick is phased
// by use_tick_due from use start. ACTION_READY_
// EMIT_SITES + EmitClass::ActionWiringOwed deleted
// (empty class); shield/milk constructors are landed
// (site None, like goat). Partition now 36 wired +
// 11 server-ready owed + 26 planner-only (9 bypass +
// 5 superseded + 9 event-owed + 1 pose + 1 fallback +
// 1 client) = 73. No CATALOG row flipped (Wired 19 /
// Partial 57 / Missing 17 / ClientDriven 4, 97 rows):
// shield/drink stay Partial until EXBY phone-verifies.
// Tests updated, not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs read-only re-grep): still 45
// `self.send_cues(` sites / 36 distinct triggers,
// entities.rs 0, all 11 SERVER_READY_EMIT_SITES
// triggers still absent outside this file — none
// landed, none flipped (Wired 19 / Partial 57 /
// Missing 17 / ClientDriven 4, 97 rows; partition
// 36+11+26=73). plan_cues payload guards completed
// for the remaining clamped/wrong-cue arms:
// NoteBlock pitch outside 0..=24, Jukebox
// disc_data < 0 (0 = stop, legal), BlockDestroy
// block_runtime_id < 0, Piston facing and BellRing
// direction outside 0..=5 now plan nothing instead
// of clamping to a wrong note/disc/block/facing.
// Live callers already pass in-range values
// (bell_direction 2..=5, disc 0 or >=1, normalised
// piston facing), so no live cue is lost. Tests
// extended, not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs read-only re-grep): still 45
// `self.send_cues(` sites / 36 distinct triggers,
// entities.rs 0, all 11 SERVER_READY_EMIT_SITES
// triggers still absent outside this file — none
// landed, none flipped (Wired 19 / Partial 57 /
// Missing 17 / ClientDriven 4, 97 rows; partition
// 36+11+26=73). plan_cues runtime guard completed:
// [`trigger_encodes_actor`] (exhaustive over all 73
// variants; UseStart encodes only for eat/drink)
// classifies which triggers put the runtime id on
// the wire (Animate/ActorEvent/Emote), and those
// now plan nothing at runtime 0 instead of
// animating entity 0 on a failed lookup; positional
// sound/level/block cues keep runtime 0 legal, so
// no live cue is lost (live actor sites pass a real
// player/mob/projectile runtime, block sites pass
// 0). note_instrument harmonized with
// redstone::note_instrument: carved_pumpkin ->
// didgeridoo, sea_lantern/beacon -> hat,
// *_concrete_powder -> snare, bedrock/deepslate ->
// bd (all previously fell through to harp here);
// wool -> guitar kept (redstone lacks it, server
// representative-block map relies on it). Tests
// extended, not run (no-cargo lane); integrator
// must run animations:: tests before trusting.
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs read-only re-grep): still 45
// `self.send_cues(` sites / 36 distinct triggers,
// entities.rs 0, all 11 SERVER_READY_EMIT_SITES
// triggers still absent outside this file — none
// landed, none flipped (Wired 19 / Partial 57 /
// Missing 17 / ClientDriven 4, 97 rows; partition
// 36+11+26=73). plan_cues wire-representability
// guards: finite pos with any |component| >= 2^28
// plans nothing (PlaySound pos*8 and block-pos
// floor casts saturate i32 = wrong block/sound
// spot); Jukebox disc_data / PotionSplash aux
// above i32::MAX plan nothing (LevelEvent data is
// varint32 on the wire); NoteBlock empty
// block_below plans nothing (was silent harp, same
// empty-name class as Emote/BlockPlace);
// UseComplete/MilkComplete item_network_id < 0
// plans nothing (no such item; live callers pass
// held-item id or 0). emit::valid carries the same
// pos bound so constructors reject it up front.
// Tests written, not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs/entities.rs read-only re-grep): still 45
// `self.send_cues(` sites / 36 distinct triggers,
// entities.rs 0, all 11 SERVER_READY_EMIT_SITES
// triggers still absent outside this file — none
// landed, none flipped (Wired 19 / Partial 57 /
// Missing 17 / ClientDriven 4, 97 rows; partition
// 36+11+26=73). Planner/guard cluster: the two
// block-pos emit constructors (door_toggle_edge /
// block_place_fallback) bypassed emit::valid, so an
// extreme block pos formed an EmitCall whose centre
// is past the 2^28 wire limit (cues plan empty, but
// the call claimed ready) — both now validate the
// centre like every other constructor. Name payloads
// completed past the empty-name class: whitespace/
// control-bearing emote id / block-place sound /
// note block_below plan nothing (no such id/sound/
// block; live callers pass dotted sound names,
// namespaced block ids, real emote ids). Negative
// use_method (no such CompletedUsingItem enum
// value; live sites pass 1) plans nothing in
// UseComplete/MilkComplete and emit::milk_complete
// refuses it up front. Tests written, not run
// (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs read-only re-grep: still 45
// `self.send_cues(` sites / 36 triggers): one
// emit-unwired trigger wired correctly in-file —
// WardenSonicBoom. Its sonic_explosion cue is
// SpawnParticleEffect (0x76), whose first field is
// the dimension byte, but the builder hard-coded 0
// and plan_cues had no dim, so the emit path could
// only ever form an overworld particle packet (a
// nether/end boom would carry the wrong dimension).
// Now [`plan_cues_in_dim`] threads dim into that
// packet (same existing packet, no invented form;
// the other particle cues share the builder),
// `plan_cues` delegates with dim 0 so live callers
// are byte-identical, and `EmitCall::cues` plans
// in the call's own dim. Landing the site still
// needs the entities/server emit + send_cues
// switching to plan_cues_in_dim(dim); trigger
// stays owed, row stays Partial, counts unchanged.
// Tests written, not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs read-only re-grep): plan_cues_in_dim
// adopted in the send_cues surface here —
// [`send_cues_plan`] mirrors server.rs
// `send_cues(trigger, runtime, pos, dim, self_addr)`
// exactly and plans in dim, `EmitCall::cues`
// delegates to it, and the AnimCue call-site example
// uses the dim form. This is NOT live yet: server.rs
// send_cues still calls plan_cues (dim 0), so the
// already-wired NoteBlock/ConduitPulse/FishingReel
// particle cues (not just the owed WardenSonicBoom)
// stamp overworld in nether/end today. Integrator
// one-line swap in send_cues:
// plan_cues(trigger, runtime, pos) ->
// send_cues_plan(trigger, runtime, pos, dim,
// self_addr). No CATALOG row flipped, counts
// unchanged (Wired 19 / Partial 57 / Missing 17 /
// ClientDriven 4; 45 sites / 36 triggers). Tests
// written, not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// entities.rs/server.rs read-only re-grep): elder-curse
// emit surface completed for the entities origin.
// `emit::elder_guardian_curse` requires a SocketAddr
// entities cannot supply, so [`ElderCurseCue`] is the
// addr-free forwarded descriptor (validated
// player runtime/pos/dim, f64 entities pos narrowed
// here), `resolve(addr)` on the server side builds
// the EmitCall, and [`elder_curse_coalesce`] dedupes
// a same-tick multi-elder batch per player (never
// across ticks). [`ELDER_CURSE_EMIT_BLOCKER`] pins
// the exact hop: delete the WRONG ActorEvent 64 on
// the elder, forward per cursed player, resolve
// SelfOnly in apply_entity_event, never special-case
// mining_fatigue in the PlayerEffect arm. Still zero
// production callers, trigger still owed, row stays
// Partial, counts unchanged (Wired 19 / Partial 57 /
// Missing 17; 45 sites / 36 triggers). Tests written,
// not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// concurrent snapshot re-grep server.rs/entities.rs):
// DoorToggle + RavagerRoar LANDED server-side
// (48 `self.send_cues(` sites; send_cues now plans
// via send_cues_plan with real dim; door edges are
// engine-recorded open_bit flips deduped in
// send_door_toggles, hand use excluded; ravager
// WRONG 62 from both entities sites is intercepted
// in apply_entity_event by kind+event, same-tick
// deduped, cue LevelEvent 2022, roar sound kept --
// double sound if both edges fire one tick is the
// entities half, STUNNED flag still owed).
// ElderGuardianCurse did NOT land despite a server
// intercept: entities now pushes ActorEvent 35 on
// the PLAYER id, which apply_entity_event routes to
// broadcast_to_seers(player_id) = nobody, and the
// elder-64 intercept it waits for no longer exists
// entities-side; no ghost, no curse sound. It stays
// owed (ELDER_CURSE_EMIT_BLOCKER rewritten).
// Partition 38 wired + 9 owed + 26 planner = 73.
// No CATALOG row flipped (Wired 19 / Partial 57 /
// Missing 17 / ClientDriven 4, 97 rows): door/ravager
// stay Partial until EXBY phone-verifies. Stale
// catalog test wired-list (34, missing MilkComplete/
// ShieldBlocked) fixed to the exact 38. Tests
// updated, not run (no-cargo lane); not compiled,
// not phone-verified.
// BH lane 2026-12-16 (this file only, NO cargo;
// server.rs/entities.rs read-only re-grep, supersedes
// the 38-wired / 9-owed counts above): ElderGuardian-
// Curse + MobMeleeSwing LANDED server-side at the
// apply_entity_event ActorEvent choke point. Elder:
// entities pushes ActorEvent 35 on each cursed PLAYER
// id beside mining_fatigue; server resolves that
// player, dedupes same-tick multi-elder pulses per
// player (EmitEdgeGate keyed by player runtime), and
// sends emit::elder_guardian_curse SelfOnly (35 +
// curse sound); dead elder-64 intercept deleted,
// generic mining_fatigue never ghosts. Melee: the
// single entities attack_cooldown site pushes
// ActorEvent 4 data 0; server swaps that raw forward
// for emit::mob_melee_swing -> send_cues (same 4/0
// packet, SeersAndSelf approximated by send_cues as
// dimension broadcast; nonzero-data 4 and unknown id
// still forward raw). Still 48 `self.send_cues(`
// sites (elder own site; ravager+melee share one),
// now 40 distinct triggers. Partition 40 wired +
// 7 owed + 26 planner = 73; owed left: SquidInk,
// TntMinecartPrime, GuardianAttack, WardenSonicBoom,
// Tame, PotionSplash, FireworkBlast. ElderCurseCue /
// elder_curse_coalesce are now an unused alternative
// descriptor: do NOT wire them beside the landed
// player-id-35 path (double ghost). No CATALOG row
// flipped (Wired 19 / Partial 57 / Missing 17 /
// ClientDriven 4, 97 rows): elder + mob-melee rows
// stay Partial until EXBY phone-verifies. Tests
// updated, not run (no-cargo lane); not compiled,
// not phone-verified.
// BH lane 2026-12-16 (this file only, NO cargo;
// snapshot re-grep: still 48 `self.send_cues(` sites /
// 40 triggers in server.rs, 0 in entities.rs, all 7
// owed triggers still absent outside this file —
// partition 40 + 7 + 26 = 73 reconciled, none landed,
// none flipped): next owed trigger audited,
// TntMinecartPrime. It is NOT a one-line hook: no cart
// fuse state exists (Mob.fuse is set only for
// short=="tnt", tick_one_mob early-returns vehicles,
// IGNITED/FUSE_LENGTH metadata is short=="tnt" only),
// items::activator_rail_action has zero production
// callers, tick_vehicles never checks activator rails,
// and the collision-ignite helpers have no live
// caller. Exact build order is pinned in
// [`TNT_MINECART_PRIME_BLOCKER`]. In-file fix: the
// plain emit::tnt_minecart_prime constructor is
// replaced by edge-guarded
// emit::tnt_minecart_prime_edge (None unless
// was_primed=false -> primed=true), because a powered
// activator rail is a per-tick level, not an edge —
// the plain form invited ActorEvent 31 + fuse hiss
// spam every tick the cart sat primed on the rail.
// CATALOG row stays Missing (its empty note now says
// why); counts unchanged (Wired 19 / Partial 57 /
// Missing 17 / ClientDriven 4, 97 rows). Tests
// written, not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// snapshot re-grep: still 48 `self.send_cues(` sites /
// 40 triggers in server.rs, 0 in entities.rs, all 7
// owed triggers still absent outside this file --
// partition 40 + 7 + 26 = 73 reconciled, none landed,
// none flipped): next owed trigger audited,
// GuardianAttack. The metadata-key half is no longer
// owed: entities.rs now writes the beam target via
// packets::apply_actor_eid_entries (TARGET_EID key 6,
// gated guardian/elder/shulker, -1 = none; 37 is
// lead-holder only) and the point-blank drop path
// pushes MobMetadataDirty, so every stale enc(37)
// claim in this file is corrected below. What is
// still owed is ActorEvent 28 itself (never emitted)
// plus a metadata resend on the beam-start edge, so
// TARGET_EID reaches seers when charging starts, not
// on some later dirty. Exact build order is pinned
// in [`GUARDIAN_ATTACK_EMIT_BLOCKER`]. In-file fix:
// the plain emit::guardian_attack constructor is
// replaced by edge-guarded
// emit::guardian_attack_edge(prev_charge,
// next_charge, ...) (None unless 0 -> 1), because
// the guardian arm runs per tick for the whole
// 80t/60t charge -- the plain form invited
// ActorEvent 28 spam every charging tick. CATALOG
// row stays Partial; counts unchanged (Wired 19 /
// Partial 57 / Missing 17 / ClientDriven 4, 97
// rows). Tests written, not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// snapshot re-grep: still 48 `self.send_cues(` sites /
// 40 triggers in server.rs, 0 in entities.rs, all 7
// owed triggers still absent outside this file --
// partition 40 + 7 + 26 = 73 reconciled, none landed,
// none flipped): next owed trigger audited,
// WardenSonicBoom. It is NOT server-ready as written:
// (a) no charge state exists -- decision.sonic_boom
// fires instantly and shoot_cooldown=100 collapses
// vanilla 60t charge + 40t cooldown, so there is no
// interval to set SONIC_BOOM flag 107 in; (b) mob
// metadata key 92 is ravager-only (STUNNED/ROARING),
// warden flag 107 still encodes 0, and PoseState is
// the per-player server pose, not a mob channel;
// (c) the plain cue carried only the warden pos, so
// replacing BOTH entities emits as the site row said
// would regress the sonic_explosion beam line
// (warden_sonic_particles, chest -> target eye) to
// one particle at the warden. Exact build order is
// pinned in [`WARDEN_SONIC_BOOM_EMIT_BLOCKER`].
// In-file fix: CueTrigger::WardenSonicBoom now
// carries target_eye_millis (millis keep Eq) and
// plan_cues forms sound + the same beam particle
// line geometry entities emits today; emit::
// warden_sonic_boom takes target_eye and rejects a
// degenerate/non-finite target. CATALOG row stays
// Partial; counts unchanged (Wired 19 / Partial 57 /
// Missing 17 / ClientDriven 4, 97 rows). Tests
// written, not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// snapshot re-grep: still 48 `self.send_cues(` sites /
// 40 triggers in server.rs, 0 in entities.rs, all 7
// owed triggers still absent outside this file --
// partition 40 + 7 + 26 = 73 reconciled, none landed,
// none flipped): next owed trigger audited, Tame.
// It is TWO resolved-attempt sites, not one: (a)
// wolf/cat/parrot feed attempt in entities
// interact_mob (owner none + def food; success emits
// the WRONG ActorEvent 21 love, fail a basic_smoke
// Particle dimension broadcast), and (b) horse-family
// breaking (horse/donkey/mule/camel mount attempt;
// success also WRONG 21, fail buck + angry sound and
// NO smoke/6 at all). ActorEvent 21 cannot be
// intercepted server-side to recover the tame edge:
// breed/allay/villager-gift paths emit the same 21
// legitimately. The cue is exactly ActorEvent 7/6
// SeersAndSelf on a mob runtime, which the generic
// apply_entity_event ActorEvent arm already forwards
// broadcast_to_seers -- so landing is entities pushing
// 7/6 directly (SquidInk shape), never send_cues
// beside it. Exact build order is pinned in
// [`TAME_EMIT_BLOCKER`]. In-file fix: the plain
// emit::tame constructor is replaced by guarded
// emit::tame_attempt(was_tamed, baby, success, ...)
// (None unless was_tamed=false and baby=false, the
// mob_passive try_tame Pass rule), because the plain
// form invited hearts/smoke for an already-tamed mob
// fed to heal, or a baby the facade never attempts.
// CATALOG row stays Partial; counts unchanged (Wired
// 19 / Partial 57 / Missing 17 / ClientDriven 4, 97
// rows). Tests written, not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// snapshot re-grep: still 48 `self.send_cues(` sites /
// 40 triggers in server.rs, 0 in entities.rs, all 7
// owed triggers still absent outside this file --
// partition 40 + 7 + 26 = 73 reconciled, none landed,
// none flipped): next owed trigger audited,
// PotionSplash. Both land arms exist (entities
// projectile-hit splash_potion + lingering_potion)
// and both push the same basic_smoke Particle
// unconditionally, but the aux the LevelEvent 2002
// burst needs is NOT on the projectile: the player
// throw site reads stack.meta, derives only the
// effect tuple, and discards meta; Projectile carries
// effect (name/amp/ticks) and no aux field, and
// entities potion_aux_value(effect name) collapses
// long/strong to the base aux and maps
// turtle-master/wind-charged/weaving/oozing/
// infested (and water/mundane/awkward) to 0, so
// deriving data=aux at land time would burst the
// wrong colour for those. There is also no
// EntityEvent::LevelEvent channel: entities cannot
// reach send_cues and the Particle arm it would
// replace broadcasts a dim-0 SpawnParticleEffect
// byte dimension-filtered. Exact build order is
// pinned in [`POTION_SPLASH_EMIT_BLOCKER`]. In-file
// fix: aux is now the real Bedrock potion_type
// domain 0..=46 (items::POTION_AUX, infested last)
// in both plan_cues and emit::potion_splash --
// 47..=i32::MAX previously formed a burst for a
// potion that does not exist, the same wrong-cue
// class as GoatHornVariant > 7. CATALOG row stays
// Partial; counts unchanged (Wired 19 / Partial 57 /
// Missing 17 / ClientDriven 4, 97 rows). Tests
// written, not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// snapshot re-grep: 48 `self.send_cues(` sites / 40
// triggers in server.rs at audit start, 50 sites by
// write time -- the 2 new sites are already-wired
// XpOrbPickup/LevelUp, so still 40 triggers, 0 in
// entities.rs, all 7 owed triggers still absent
// outside this file -- partition 40 + 7 + 26 = 73
// reconciled, none landed, none flipped): last owed
// trigger audited,
// FireworkBlast. There is no rocket to blast: the
// player arm throws a generic projectile along the
// look vector (gravity 0.03 + drag, not Velors
// next_motion vy+0.04 / velorstal x1.15), the
// dispenser arm spawns one at fixed +z velocity with
// NO FireworkLaunch cue, both discard the stack's
// flight/explosions, Projectile carries age only (no
// life/lifetime/explosions), expiry is the generic
// age>1200 despawn, and a hit falls into the
// projectile_hit wildcard remove -- silent either
// way. The SquidInk/Tame shape (entities pushes
// ActorEvent 25) would reach NOBODY here:
// broadcast_to_seers only walks seen_mobs and a
// projectile runtime is never in it; the blast must
// forward to server send_cues (non-mob runtime routes
// SeersAndSelf/Nearby to dimension broadcast). Exact
// build order is pinned in
// [`FIREWORK_BLAST_EMIT_BLOCKER`]. In-file fix: the
// plain emit::firework_blast constructor is replaced
// by lifetime-edge-guarded
// emit::firework_blast_edge(prev_life, life,
// lifetime, ...) (None unless prev_life < lifetime
// <= life), because the plain form invited a blast
// on any despawn/hit and repeated blasts every tick
// past expiry. CATALOG row stays Partial; counts
// unchanged (Wired 19 / Partial 57 / Missing 17 /
// ClientDriven 4, 97 rows). Tests written, not run
// (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// snapshot re-grep: 50 `self.send_cues(` sites / 40
// distinct triggers in server.rs -- 33 direct
// CueTrigger:: names in production code + 7 emit-fed
// (door_toggle_edge / goat_horn_variant /
// milk_complete / shield_blocked /
// elder_guardian_curse / ravager_roar /
// mob_melee_swing) = exactly WIRED_CUE_TRIGGERS, 0
// sites in entities.rs, all 7 owed triggers still
// absent outside this file): the 26 planner-only
// triggers reconciled from disk -- partition
// 40 wired + 7 owed + 26 planner = 73 CueTrigger
// variants, planner classes 9 DirectPacketBypass +
// 5 SupersededPlanner + 9 EventWiringOwed + 1
// PoseOnlyZeroCue + 1 FallbackOnly + 1
// ClientDrivenPlanner, no dupes, none missing from
// the partition; CATALOG recounted by parsing all
// 97 spec rows: Wired 19 / Partial 57 / Missing 17
// / ClientDriven 4, unchanged, no row flipped.
// One planner trigger audited, FishingBite
// (EventWiringOwed, correctly classified: absent
// outside this file, not wired, not server-ready
// owed). catch_tick is a per-tick LEVEL, not an
// edge: entities sets it once in water
// (tick + 100..600), never clears it, and the reel
// loot check is total_ticks >= catch_tick forever
// (no FISH_BITE_WINDOW expiry), so the plain
// emit::fishing_bite constructor invited ActorEvent
// 13 spam every tick from catch_tick until reel.
// In-file fix: replaced by edge-guarded
// emit::fishing_bite_edge(prev_tick, tick,
// catch_tick, in_water, ...) (None unless in water
// and prev_tick < catch_tick <= tick). Audience
// trap pinned in [`FISHING_BITE_EMIT_BLOCKER`]: the
// hook is a projectile, never in seen_mobs, so an
// entities ActorEvent 13 forward would reach nobody
// via broadcast_to_seers -- the edge must forward
// to server send_cues (non-mob SeersAndSelf routes
// to dimension broadcast). Its CATALOG row
// ("fishing bobber bubbles", Missing) is shared
// with FishingBubble/Tease (ActorEvents 11/14,
// approach state still owed), so landing the bite
// alone flips nothing. Tests written, not run
// (no-cargo lane); not compiled, not phone-verified.
// BH lane 2026-12-16 (this file only, NO cargo;
// snapshot re-grep: still 50 `self.send_cues(` sites /
// 40 triggers in server.rs, 0 in entities.rs, all 7
// owed + all 9 EventWiringOwed triggers still absent
// outside this file -- partition 40 + 7 + 26 = 73
// reconciled, none landed, none flipped): next
// planner cluster audited, FishingBubble/FishingTease
// (the rest of the shared fishing row FishingBite
// started). No approach state exists: the hook is a
// generic Projectile whose only fishing field is the
// never-cleared catch_tick (set once in water,
// tick + 100..600), so the plain emit::fishing_bubble
// / fishing_tease constructors invited ActorEvent
// 11/14 spam on every tick a caller judged catch_tick
// "near", with no defined near, no once-per-approach
// latch, and the same seen_mobs audience trap as the
// bite (hook runtime is a projectile, never in
// seen_mobs). In-file fix: both replaced by phase-
// window edge constructors emit::fishing_bubble_edge /
// fishing_tease_edge(prev_tick, tick, catch_tick,
// in_water, ...) -- bubble only on crossing into
// [catch_tick - duration::FISH_BUBBLE_LEAD,
// catch_tick - duration::FISH_TEASE_LEAD), tease only
// on crossing into [catch_tick - FISH_TEASE_LEAD,
// catch_tick); a tick jump over a whole window fires
// only the later phase, a jump past catch_tick fires
// neither (bite only), dry/unset/already-in-window
// hooks fire nothing. Lead times are planner-chosen
// (60t/20t, inside the 100..600 wait), NOT measured
// vanilla -- phone-verify may retune the constants,
// the edge shape stays. Exact build order is pinned
// in [`FISHING_APPROACH_EMIT_BLOCKER`]. CATALOG row
// stays Missing; counts unchanged (Wired 19 /
// Partial 57 / Missing 17 / ClientDriven 4, 97
// rows). Tests written, not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// snapshot re-grep: still 50 `self.send_cues(` sites /
// 40 triggers in server.rs, 0 in entities.rs,
// ArrowShake absent outside this file -- partition
// 40 + 7 + 26 = 73 reconciled, none landed, none
// flipped): next owed trigger audited, ArrowShake
// (EventWiringOwed). No lodged-arrow state exists:
// entities Projectile has only in_ground (block hit,
// plus a SpawnItem arrow for survival throwers) and
// projectile_hit's arrow arm removes the arrow on
// both player and mob hits (enderman dodge and
// breeze deflect remove/deflect earlier still), so
// the plain emit::arrow_shake constructor invited
// ActorEvent 39 on any hit -- or, once a lodged
// count exists, on every tick it stays lodged (a
// level, not an edge) -- with no stuck arrow for
// the client to wobble. In-file fix: replaced by
// emit::arrow_shake_edge(prev_lodged, lodged, ...),
// Some only when the mob's lodged count increases
// (equal / decay / removal all refuse). Unlike the
// fishing hook, the mob runtime IS in seen_mobs, so
// landing is an entities ActorEvent 39 push beside
// MobDamage (server fallback forwards it), never a
// send_cues stacked beside it -- exact build order
// (lodged state + count sync + expiry/cleanup,
// player-hit and block-hit exclusions) pinned in
// [`ARROW_SHAKE_EMIT_BLOCKER`]. CATALOG row stays
// Missing; counts unchanged (Wired 19 / Partial 57 /
// Missing 17 / ClientDriven 4, 97 rows). Tests
// written, not run (no-cargo lane).
// BH lane 2026-12-16 (this file only, NO cargo;
// snapshot re-grep: still 50 `self.send_cues(` sites /
// 40 triggers in server.rs, 0 in entities.rs,
// DeathSmoke absent outside this file -- partition
// 40 + 7 + 26 = 73 reconciled, none landed, none
// flipped): next owed trigger audited, DeathSmoke
// (EventWiringOwed). The corpse edge already exists
// and is already once-only: tick_corpse early-returns
// at death_ticks >= DEATH_TICKS (20), increments, and
// at expiry pushes basic_smoke_particle + RemoveMob
// in that order; the plain emit::death_smoke
// constructor nevertheless invited ActorEvent 61 on
// any dead-mob level tick, on the instant removals
// that must never poof (ender_crystal / despawn /
// no-def kill_mob arm sets death_ticks = DEATH_TICKS
// and RemoveMob same tick), or after RemoveMob had
// already cleared seen_mobs (broadcast_to_seers then
// reaches nobody). In-file fix: replaced by
// emit::death_smoke_edge(prev_death_ticks,
// death_ticks, instant, ...), Some only on the
// non-instant crossing prev < duration::DEATH_CORPSE
// <= death_ticks. Landing is an entities ActorEvent
// 61 push replacing the Particle in tick_corpse,
// BEFORE the RemoveMob beside it (mob runtime is in
// seen_mobs until that arm runs; server fallback
// forwards 61 raw, mob_actor_event_emit does not
// intercept it) -- never send_cues stacked beside
// it, never intercept the basic_smoke name
// server-side (tame-fail / potion / blaze /
// transform push it too). Far-partition corpses
// never expire today (tick_death_timers has no
// server caller; far mobs are partitioned out of
// tick_mobs and reaped only once removable), so
// wiring that call is part of the landing build,
// pinned in [`DEATH_SMOKE_EMIT_BLOCKER`]. CATALOG
// row "mob death fall-over" stays Wired (ActorEvent
// 3 half; landing flips nothing); counts unchanged
// (Wired 19 / Partial 57 / Missing 17 /
// ClientDriven 4, 97 rows). Tests written, not run
// (no-cargo lane).
// BH-lane11 wires the held-use cues to the Velors use
// animation / arm pose: [`PoseState::apply_use`] drives the
// pose flags from [`UseKind`], and `UseStart`/`UseStop`/
// `UseTick`/`UseComplete` cues carry their kind + [`ArmPose`].
//
// Why EXBY sees "many actions lack animations": in Bedrock most
// animations are *client-driven from synced state*, not one packet
// per animation. The server must sync three kinds of state, and
// velors currently syncs only the first reliably:
//
// 1. One-shot events — `Animate` (0x2C), `ActorEvent` (0x1B),
//    `LevelEvent` (0x19), `BlockEvent` (0x1A). Swing, block crack,
//    mob hurt/death and eating-start already use these.
// 2. Continuous pose state — entity metadata flags (key 0, plus the
//    extended word) in `AddPlayer`/`AddActor`/`SetActorData`
//    (0x27). Bow draw, crossbow charge, shield block, eating pose,
//    sleeping, swimming and elytra gliding are ALL this: if the
//    flag is never set, other clients (and often the local client
//    after prediction ends) see a player standing still holding an
//    item. `packets::entity_metadata_bytes` now emits the
//    pose flags (using-item/blocking/sleeping/swimming/
//    gliding/crawling/on-fire/riding + key 25/28), and
//    server.rs broadcasts pose on change; what remains is
//    per-trigger coverage (see CATALOG notes), not the
//    metadata channel itself.
// 3. Completion / sound events — `CompletedUsingItem` (0x8E,
//    wired wave 1) ends the local eat/drink animation;
//    `LevelSoundEvent` (0x7B, builder here since wave2-C) /
//    `PlaySound` (0x56) carry eat/drink/bow/shield/chest sounds.
//
// Flag numbering below is the PocketMine/BDS numbering, which is
// what velors already uses (sheared=31, breathing=35,
// has_collision=48, affected_by_gravity=49). Do NOT use the older
// wiki.vg table: it is off by one for swimming (56 vs 57),
// blocking (71 vs 72) and sleeping (75 vs 76).
//
// Audience rule of thumb: pose flags and one-shot events go to
// everyone who can see the actor *including* the actor for flags
// (the local client needs `CompletedUsingItem` + flag clear to end
// its own animation), while `Animate` swing is broadcast to
// *others* only (the swinger already predicted it) — velors'
// `swing_arm` already does exactly that.

// ---------------------------------------------------------------------------
// Packet ids (protocol 766)
// ---------------------------------------------------------------------------

pub mod packet {
    pub const ADD_PLAYER: u64 = 0x0C;
    pub const ADD_ACTOR: u64 = 0x0D;
    pub const REMOVE_ACTOR: u64 = 0x0E;
    pub const ADD_ITEM_ACTOR: u64 = 0x0F;
    pub const TAKE_ITEM_ACTOR: u64 = 0x11; // item flies to picker-upper
    pub const MOVE_ACTOR_ABSOLUTE: u64 = 0x12;
    pub const MOVE_PLAYER: u64 = 0x13;
    pub const UPDATE_BLOCK: u64 = 0x15; // door/trapdoor/piston state
    pub const LEVEL_EVENT: u64 = 0x19; // particles, crack, fuse sound…
    pub const BLOCK_EVENT: u64 = 0x1A; // chest lid, bell, piston…
    pub const ACTOR_EVENT: u64 = 0x1B; // hurt, death, eat, totem…
    pub const MOB_EFFECT: u64 = 0x1C;
    pub const UPDATE_ATTRIBUTES: u64 = 0x1D; // health sync beside hurt
    pub const MOB_EQUIPMENT: u64 = 0x1F; // held item shown in hand
    pub const MOB_ARMOR_EQUIPMENT: u64 = 0x20;
    pub const PLAYER_ACTION: u64 = 0x24; // client→server break actions
    pub const SET_ACTOR_DATA: u64 = 0x27; // metadata flags (poses)
    pub const SET_ACTOR_MOTION: u64 = 0x28; // knockback / riptide dash
    pub const SET_ACTOR_LINK: u64 = 0x29; // riding pose
    pub const ANIMATE: u64 = 0x2C; // swing / wake / crit / row
    pub const RESPAWN: u64 = 0x2D;
    pub const CONTAINER_OPEN: u64 = 0x2E;
    pub const CONTAINER_CLOSE: u64 = 0x2F;
    pub const BLOCK_ACTOR_DATA: u64 = 0x38; // chest/shulker/bell BE
    pub const PLAY_SOUND: u64 = 0x56; // named sound (sounds.json)
    pub const STOP_SOUND: u64 = 0x57;
    pub const SPAWN_PARTICLE_EFFECT: u64 = 0x76; // named particle
    /// LevelSoundEvent: enum sound at a position. Layout verified
    /// against gophertunnel v1.43.0 (766 pool) in wave2-C;
    /// builder is [`super::level_sound_event_packet`].
    pub const LEVEL_SOUND_EVENT: u64 = 0x7B;
    /// CompletedUsingItem: server→local client, ends eat/drink/use
    /// animation. Layout: lei16 used-item network id + lei32
    /// use-method. In packets.rs since wave 1; builder below.
    pub const COMPLETED_USING_ITEM: u64 = 0x8E;
    pub const PLAYER_AUTH_INPUT: u64 = 0x90; // client pose input flags
    pub const ANIMATE_ENTITY: u64 = 0x9E; // named animation (addons)
    pub const EMOTE: u64 = 0x8A; // player emotes (138)
}

// ---------------------------------------------------------------------------
// Animate (0x2C) actions — PocketMine AnimatePacket constants.
// Note 2 is unused; stop-sleep is 3, crit 4, magic crit 5.
// ---------------------------------------------------------------------------

pub mod animate_action {
    pub const SWING_ARM: i64 = 1;
    pub const STOP_SLEEP: i64 = 3; // wake-up arm/pose reset
    pub const CRITICAL_HIT: i64 = 4;
    pub const MAGIC_CRITICAL_HIT: i64 = 5; // enchanted-weapon crit
    /// Boat rowing: only these two actions carry a trailing
    /// lef32 rowing-time after the runtime id. Other values
    /// with bit 0x80 set are not 766 Animate actions and must
    /// not acquire a float tail (packets::animate_packet
    /// parity; swing must NOT carry the float either).
    pub const ROW_RIGHT: i64 = 128;
    pub const ROW_LEFT: i64 = 129;

    pub fn needs_rowing_float(action: i64) -> bool {
        matches!(action, ROW_RIGHT | ROW_LEFT)
    }
}

// ---------------------------------------------------------------------------
// ActorEvent (0x1B) event ids — PocketMine ActorEvent table.
// Wire: varuint runtime id, u8 event, varint data.
// ---------------------------------------------------------------------------

pub mod actor_event {
    pub const JUMP: u8 = 1;
    pub const HURT: u8 = 2; // red flash + hurt sound, data=cause-ish
    pub const DEATH: u8 = 3; // fall-over; remove after ~20t
    pub const ARM_SWING: u8 = 4; // mob melee swing (not Animate!)
    pub const STOP_ATTACK: u8 = 5;
    pub const TAME_FAIL: u8 = 6; // smoke particles
    pub const TAME_SUCCESS: u8 = 7; // heart particles
    pub const SHAKE_WET: u8 = 8; // wolf shake-off-water
    pub const USE_ITEM: u8 = 9;
    pub const EAT_GRASS: u8 = 10; // sheep head-down graze
    pub const FISH_HOOK_BUBBLE: u8 = 11;
    pub const FISH_HOOK_POSITION: u8 = 12;
    pub const FISH_HOOK_HOOK: u8 = 13;
    pub const FISH_HOOK_TEASE: u8 = 14;
    pub const SQUID_INK_CLOUD: u8 = 15;
    pub const ZOMBIE_VILLAGER_CURE: u8 = 16;
    pub const PLAY_AMBIENT_SOUND: u8 = 17;
    pub const RESPAWN: u8 = 18;
    pub const IRON_GOLEM_OFFER_FLOWER: u8 = 19;
    pub const IRON_GOLEM_WITHDRAW_FLOWER: u8 = 20;
    pub const LOVE_PARTICLES: u8 = 21;
    pub const VILLAGER_ANGRY: u8 = 22;
    pub const VILLAGER_HAPPY: u8 = 23;
    pub const WITCH_SPELL_PARTICLES: u8 = 24;
    pub const FIREWORK_PARTICLES: u8 = 25;
    pub const IN_LOVE_PARTICLES: u8 = 26;
    pub const SILVERFISH_SPAWN: u8 = 27;
    pub const GUARDIAN_ATTACK: u8 = 28;
    pub const WITCH_DRINK_POTION: u8 = 29;
    pub const WITCH_THROW_POTION: u8 = 30;
    pub const MINECART_TNT_PRIME_FUSE: u8 = 31;
    pub const CREEPER_PRIME_FUSE: u8 = 32;
    pub const AIR_SUPPLY_EXPIRED: u8 = 33;
    pub const PLAYER_ADD_XP_LEVELS: u8 = 34; // level-up burst
    pub const ELDER_GUARDIAN_CURSE: u8 = 35; // ghost + mining fatigue
    pub const AGENT_ARM_SWING: u8 = 36;
    pub const ENDER_DRAGON_DEATH: u8 = 37;
    pub const DUST_PARTICLES: u8 = 38;
    pub const ARROW_SHAKE: u8 = 39; // arrow stuck in mob wobbles
    // 40..=56 unused in this protocol line.
    pub const EATING_ITEM: u8 = 57; // eat/drink arm + crumbs start
    // 58, 59 unused.
    pub const BABY_ANIMAL_FEED: u8 = 60;
    pub const DEATH_SMOKE_CLOUD: u8 = 61; // poof at corpse removal
    pub const COMPLETE_TRADE: u8 = 62;
    pub const REMOVE_LEASH: u8 = 63;
    pub const CARAVAN_UPDATED: u8 = 64;
    pub const CONSUME_TOTEM: u8 = 65; // totem pop-up + particles
    pub const ENTITY_SPAWN: u8 = 67;
    pub const DRAGON_PUKE: u8 = 68;
    pub const ITEM_ENTITY_MERGE: u8 = 69;
    pub const START_SWIM: u8 = 70;
    pub const BALLOON_POP: u8 = 71;
    pub const CHARGED_ITEM: u8 = 74; // crossbow fully charged click
    pub const FALL: u8 = 75;
    pub const GROW_UP: u8 = 76;
    pub const VIBRATION_DETECTED: u8 = 77;
    pub const DRINK_MILK: u8 = 78;
    pub const SHAKE_WETNESS_STOP: u8 = 79;
    pub const KINETIC_DAMAGE_DEALT: u8 = 80; // elytra wall hit
    pub const HURT_WITHOUT_DAMAGE: u8 = 81; // shield-blocked flash
}

// ---------------------------------------------------------------------------
// LevelEvent (0x19) ids — gophertunnel level_event.go.
// Wire: varint event, vec3 pos, varint data.
// ---------------------------------------------------------------------------

pub mod level_event {
    // Sounds (client picks the exact sample):
    pub const SOUND_CLICK: i64 = 1000;
    pub const SOUND_CLICK_FAIL: i64 = 1001;
    pub const SOUND_LAUNCH: i64 = 1002; // dispenser / projectile
    pub const SOUND_OPEN_DOOR: i64 = 1003;
    pub const SOUND_FIZZ: i64 = 1004; // lava / extinguish
    pub const SOUND_FUSE: i64 = 1005; // TNT / creeper ignite hiss
    pub const SOUND_PLAY_RECORDING: i64 = 1006; // jukebox, data=disc
    pub const SOUND_GHAST_WARNING: i64 = 1007;
    pub const SOUND_GHAST_FIREBALL: i64 = 1008;
    pub const SOUND_BLAZE_FIREBALL: i64 = 1009;
    pub const SOUND_ZOMBIE_WOODEN_DOOR: i64 = 1010;
    pub const SOUND_ZOMBIE_DOOR_CRASH: i64 = 1012;
    pub const SOUND_ENDERMAN_TELEPORT: i64 = 1018;
    pub const SOUND_ANVIL_BROKEN: i64 = 1020;
    pub const SOUND_ANVIL_USED: i64 = 1021;
    pub const SOUND_ANVIL_LAND: i64 = 1022;
    pub const SOUND_TELEPORT_ENDER_PEARL: i64 = 1032;
    pub const SOUND_ADD_ITEM: i64 = 1040; // item-frame / insert
    pub const SOUND_ITEM_FRAME_BREAK: i64 = 1041;
    pub const SOUND_ITEM_FRAME_PLACE: i64 = 1042;
    pub const SOUND_ITEM_FRAME_REMOVE_ITEM: i64 = 1043;
    pub const SOUND_ITEM_FRAME_ROTATE_ITEM: i64 = 1044;
    pub const SOUND_XP_ORB_PICKUP: i64 = 1051;
    pub const SOUND_TOTEM_USED: i64 = 1052;
    pub const SOUND_ARMOR_STAND_BREAK: i64 = 1060;
    pub const SOUND_ARMOR_STAND_HIT: i64 = 1061;
    pub const SOUND_ARMOR_STAND_LAND: i64 = 1062;
    pub const SOUND_ARMOR_STAND_PLACE: i64 = 1063;
    pub const SOUND_DYE_USED: i64 = 1065;
    pub const SOUND_INK_SAC_USED: i64 = 1066;
    // Particles:
    pub const PARTICLES_SHOOT: i64 = 2000; // dispenser smoke
    pub const PARTICLES_DESTROY_BLOCK: i64 = 2001; // data=runtime id
    pub const PARTICLES_POTION_SPLASH: i64 = 2002; // data=potion aux
    pub const PARTICLES_EYE_OF_ENDER_DEATH: i64 = 2003;
    pub const PARTICLES_MOB_BLOCK_SPAWN: i64 = 2004;
    pub const PARTICLE_CROP_GROWTH: i64 = 2005; // bonemeal sparkle
    pub const PARTICLE_GUARDIAN_GHOST: i64 = 2006;
    pub const PARTICLE_DEATH_SMOKE: i64 = 2007;
    pub const PARTICLE_DENY_BLOCK: i64 = 2008;
    pub const PARTICLE_GENERIC_SPAWN: i64 = 2009;
    pub const PARTICLES_DRAGON_EGG: i64 = 2010;
    pub const PARTICLES_CROP_EATEN: i64 = 2011;
    pub const PARTICLES_CRITICAL: i64 = 2012;
    pub const PARTICLES_TELEPORT: i64 = 2013;
    pub const PARTICLES_CRACK_BLOCK: i64 = 2014; // punch chips
    pub const PARTICLES_BUBBLE: i64 = 2015;
    pub const PARTICLES_EVAPORATE: i64 = 2016;
    pub const PARTICLES_DESTROY_ARMOR_STAND: i64 = 2017;
    pub const PARTICLES_BREAKING_EGG: i64 = 2018;
    pub const PARTICLES_DESTROY_BLOCK_NO_SOUND: i64 = 2021;
    pub const PARTICLES_KNOCKBACK_ROAR: i64 = 2022; // ravager
    pub const PARTICLES_TELEPORT_TRAIL: i64 = 2023;
    pub const PARTICLES_EXPLOSION: i64 = 2025;
    pub const PARTICLES_BLOCK_EXPLOSION: i64 = 2026;
    pub const PARTICLES_VIBRATION_SIGNAL: i64 = 2027;
    // World / block:
    pub const START_RAINING: i64 = 3001;
    pub const START_THUNDERSTORM: i64 = 3002;
    pub const STOP_RAINING: i64 = 3003;
    pub const STOP_THUNDERSTORM: i64 = 3004;
    pub const ACTIVATE_BLOCK: i64 = 3500;
    /// Block cracking: data = (65535 * break_speed_per_tick) as i64.
    pub const START_BLOCK_CRACKING: i64 = 3600;
    pub const STOP_BLOCK_CRACKING: i64 = 3601;
    pub const UPDATE_BLOCK_CRACKING: i64 = 3602;
    pub const PARTICLES_CRACK_BLOCK_DOWN: i64 = 3603;
    pub const PARTICLES_CRACK_BLOCK_UP: i64 = 3604;
    pub const PARTICLES_CRACK_BLOCK_NORTH: i64 = 3605;
    pub const PARTICLES_CRACK_BLOCK_SOUTH: i64 = 3606;
    pub const PARTICLES_CRACK_BLOCK_WEST: i64 = 3607;
    pub const PARTICLES_CRACK_BLOCK_EAST: i64 = 3608;
    pub const PARTICLES_SHOOT_WHITE_SMOKE: i64 = 3609;
}

// ---------------------------------------------------------------------------
// BlockEvent (0x1A): UBlockPos + varint type + varint data.
// Meaning is defined by the block at the position.
// ---------------------------------------------------------------------------

pub mod block_event {
    /// Chest / trapped / ender chest / shulker box: type 1,
    /// data = viewer count (0 closes the lid, >=1 opens it).
    /// Vanilla resends every ~20t while open and on every
    /// open/close. server.rs sends `container_lid_packet`
    /// (this file) on open/close + 20t heartbeat.
    /// DUPLICATE (labelled, delete outside this lane):
    /// `packets::chest_lid_event_packet` +
    /// `packets::block_event_packet` re-encode the same
    /// 0x1A packet, are unused, and lose the viewer count
    /// (bool open only) — integrator deletes that pair or
    /// re-exports this builder; never wire both. See
    /// [`super::BLOCK_EVENT_BUILDER_CANONICAL`].
    pub const CONTAINER_VIEWERS: i64 = 1;
    /// Bell: type 1, data = direction rung from
    /// (down 0, up 1, north 2, south 3, west 4, east 5).
    pub const BELL_RING: i64 = 1;
    /// Note block: type 0, data 0 (pitch/particle from BE/state).
    pub const NOTE_BLOCK_PLAY: i64 = 0;
    /// Piston: type 0 extend / 1 retract / 2 cancel extension,
    /// data = facing direction. In Bedrock the moving blocks are
    /// mostly carried by UpdateBlock + piston block-entity data;
    /// send the BlockEvent too so the head animates instead of
    /// teleporting. Verify on phone — piston BE sync is the part
    /// velors redstone currently lacks entirely.
    pub const PISTON_EXTEND: i64 = 0;
    pub const PISTON_RETRACT: i64 = 1;
    pub const PISTON_CANCEL: i64 = 2;
}

// ---------------------------------------------------------------------------
// Entity metadata: keys + flag bits (PocketMine numbering).
// Flags < 64 live in key 0; flags >= 64 live in the extended word
// at bit (flag - 64). velors writes the extended word under key 92
// (player + mob metadata both) — keep that convention.
// ---------------------------------------------------------------------------

pub mod meta_key {
    pub const FLAGS: u64 = 0; // type 7 (varint i64)
    pub const HEALTH: u64 = 1;
    pub const VARIANT: u64 = 2;
    pub const COLOR: u64 = 3;
    pub const NAMETAG: u64 = 4;
    pub const OWNER_EID: u64 = 5;
    pub const TARGET_EID: u64 = 6;
    pub const AIR_SUPPLY: u64 = 7; // i16, 400 full in velors
    pub const HURT_TIME: u64 = 11;
    pub const ROW_TIME_LEFT: u64 = 13;
    pub const ROW_TIME_RIGHT: u64 = 14;
    pub const SWELL: u64 = 19; // creeper swell amount
    pub const OLD_SWELL: u64 = 20;
    pub const SWELL_DIRECTION: u64 = 21;
    pub const CHARGE_AMOUNT: u64 = 22;
    pub const CARRIED_BLOCK: u64 = 23; // enderman
    /// Byte: non-zero while the actor is using the held item
    /// (eat/drink/bow/shield). Pair with flag ACTION(4).
    pub const USING_ITEM: u64 = 25;
    pub const PLAYER_FLAGS: u64 = 26; // byte; bit1 = asleep (legacy)
    pub const BED_POSITION: u64 = 28; // vec3i; sleeping pose anchor
    pub const LEAD_HOLDER_EID: u64 = 37;
    pub const SCALE: u64 = 38; // TNT pulsation rides this
    pub const MAX_AIR_SUPPLY: u64 = 42;
    pub const BOUNDING_BOX_WIDTH: u64 = 53;
    pub const BOUNDING_BOX_HEIGHT: u64 = 54;
    /// Int: primed-TNT fuse remaining — drives the white flash.
    pub const FUSE_LENGTH: u64 = 55;
    pub const SHULKER_PEEK: u64 = 63;
    pub const SHULKER_ATTACH_FACE: u64 = 64;
    pub const TRADE_TARGET_EID: u64 = 67;
    pub const ARMOR_STAND_POSE: u64 = 78;
    pub const EATING_COUNTER: u64 = 90;
    /// Extended flags word as velors writes it (type 7).
    pub const FLAGS_EXTENDED: u64 = 92;
}

pub mod flag {
    pub const ON_FIRE: u32 = 0;
    pub const SNEAKING: u32 = 1;
    pub const RIDING: u32 = 2;
    pub const SPRINTING: u32 = 3;
    /// "Using item" pose: eating, drinking, bow/crossbow draw,
    /// trident charge, spyglass, goat horn. THE missing flag.
    pub const USING_ITEM: u32 = 4;
    pub const INVISIBLE: u32 = 5;
    pub const TEMPTED: u32 = 6;
    pub const IN_LOVE: u32 = 7;
    pub const SADDLED: u32 = 8;
    pub const POWERED: u32 = 9; // charged creeper aura
    pub const IGNITED: u32 = 10; // primed TNT flash driver
    pub const BABY: u32 = 11;
    pub const CONVERTING: u32 = 12; // zombie villager shake
    pub const CRITICAL: u32 = 13;
    pub const CAN_SHOW_NAMETAG: u32 = 14;
    pub const ALWAYS_SHOW_NAMETAG: u32 = 15;
    pub const NO_AI: u32 = 16;
    pub const SILENT: u32 = 17;
    pub const WALL_CLIMBING: u32 = 18;
    pub const CAN_CLIMB: u32 = 19;
    pub const CAN_SWIM: u32 = 20;
    pub const CAN_FLY: u32 = 21;
    pub const WALKER: u32 = 22;
    pub const RESTING: u32 = 23;
    pub const SITTING: u32 = 24;
    pub const ANGRY: u32 = 25;
    pub const INTERESTED: u32 = 26;
    pub const CHARGED: u32 = 27;
    pub const TAMED: u32 = 28;
    pub const ORPHANED: u32 = 29;
    pub const LEASHED: u32 = 30;
    pub const SHEARED: u32 = 31;
    pub const GLIDING: u32 = 32; // elytra pose
    pub const ELDER: u32 = 33;
    pub const MOVING: u32 = 34;
    pub const BREATHING: u32 = 35;
    pub const CHESTED: u32 = 36;
    pub const STACKABLE: u32 = 37;
    pub const SHOW_BASE: u32 = 38;
    pub const REARING: u32 = 39;
    pub const VIBRATING: u32 = 40;
    pub const IDLING: u32 = 41;
    pub const EVOKER_SPELL: u32 = 42;
    pub const CHARGE_ATTACK: u32 = 43;
    pub const WASD_CONTROLLED: u32 = 44;
    pub const CAN_POWER_JUMP: u32 = 45;
    pub const CAN_DASH: u32 = 46;
    pub const LINGER: u32 = 47;
    pub const HAS_COLLISION: u32 = 48;
    pub const AFFECTED_BY_GRAVITY: u32 = 49;
    pub const FIRE_IMMUNE: u32 = 50;
    pub const DANCING: u32 = 51;
    pub const ENCHANTED: u32 = 52;
    pub const SHOW_TRIDENT_ROPE: u32 = 53;
    pub const CONTAINER_PRIVATE: u32 = 54;
    pub const TRANSFORMING: u32 = 55;
    pub const SPIN_ATTACK: u32 = 56; // riptide spin pose
    pub const SWIMMING: u32 = 57; // swim pose (not CAN_SWIM)
    pub const BRIBED: u32 = 58;
    pub const PREGNANT: u32 = 59;
    pub const LAYING_EGG: u32 = 60;
    pub const RIDER_CAN_PICK: u32 = 61;
    pub const TRANSITION_SITTING: u32 = 62;
    pub const EATING: u32 = 63; // panda/fox-style eating pose
    // --- extended word (bit = flag - 64) ---
    pub const LAYING_DOWN: u32 = 64;
    pub const SNEEZING: u32 = 65;
    pub const TRUSTING: u32 = 66;
    pub const ROLLING: u32 = 67;
    pub const SCARED: u32 = 68;
    pub const IN_SCAFFOLDING: u32 = 69;
    pub const OVER_SCAFFOLDING: u32 = 70;
    pub const FALL_THROUGH_SCAFFOLDING: u32 = 71;
    pub const BLOCKING: u32 = 72; // shield raised pose
    pub const TRANSITION_BLOCKING: u32 = 73;
    pub const BLOCKED_USING_SHIELD: u32 = 74;
    pub const BLOCKED_USING_DAMAGED_SHIELD: u32 = 75;
    pub const SLEEPING: u32 = 76;
    pub const WANTS_TO_WAKE: u32 = 77;
    pub const TRADE_INTEREST: u32 = 78;
    pub const DOOR_BREAKER: u32 = 79;
    pub const BREAKING_OBSTRUCTION: u32 = 80;
    pub const DOOR_OPENER: u32 = 81;
    pub const ILLAGER_CAPTAIN: u32 = 82;
    pub const STUNNED: u32 = 83; // ravager / goat ram
    pub const ROARING: u32 = 84;
    pub const DELAYED_ATTACKING: u32 = 85;
    pub const AVOIDING_MOBS: u32 = 86;
    pub const AVOIDING_BLOCK: u32 = 87;
    pub const FACING_TARGET_TO_RANGE_ATTACK: u32 = 88;
    pub const HIDDEN_WHEN_INVISIBLE: u32 = 89;
    pub const IS_IN_UI: u32 = 90;
    pub const STALKING: u32 = 91;
    pub const EMOTING: u32 = 92;
    pub const CELEBRATING: u32 = 93;
    pub const ADMIRING: u32 = 94; // piglin gold admire
    pub const CELEBRATING_SPECIAL: u32 = 95;
    pub const RAM_ATTACK: u32 = 97;
    pub const PLAYING_DEAD: u32 = 98;
    pub const CROAKING: u32 = 101;
    pub const EMERGING: u32 = 104;
    pub const SNIFFING: u32 = 105;
    pub const DIGGING: u32 = 106;
    pub const SONIC_BOOM: u32 = 107; // warden
    pub const CRAWLING: u32 = 114;
}

/// PlayerAuthInput input-flag bits the server reads to know a pose
/// started/stopped (client→server). velors packets.rs already
/// defines sprint/sneak/fly; these are the animation-relevant rest.
pub mod auth_flag {
    pub const START_SPRINTING: u32 = 25;
    pub const STOP_SPRINTING: u32 = 26;
    pub const START_SNEAKING: u32 = 27;
    pub const STOP_SNEAKING: u32 = 28;
    pub const START_SWIMMING: u32 = 29;
    pub const STOP_SWIMMING: u32 = 30;
    pub const START_JUMPING: u32 = 31;
    pub const START_GLIDING: u32 = 32;
    pub const STOP_GLIDING: u32 = 33;
    pub const PERFORM_ITEM_INTERACTION: u32 = 34;
    pub const PERFORM_BLOCK_ACTIONS: u32 = 35;
    pub const START_CRAWLING: u32 = 40;
    pub const STOP_CRAWLING: u32 = 41;
    pub const START_FLYING: u32 = 42;
    pub const STOP_FLYING: u32 = 43;
    pub const START_USING_ITEM: u32 = 53;
}

// ---------------------------------------------------------------------------
// Sound / particle hook names (PlaySound 0x56 / SpawnParticleEffect
// 0x76). Prefer the LevelEvent/ActorEvent form where one exists —
// the client then picks pitch/variant itself and a PlaySound on top
// double-plays. Names are Bedrock sounds.json keys; verify any new
// one against the client's sounds.json before shipping.
// ---------------------------------------------------------------------------

pub mod sound {
    pub const EAT: &str = "random.eat";
    pub const DRINK: &str = "random.drink";
    pub const BURP: &str = "random.burp";
    pub const BOW_SHOOT: &str = "random.bow";
    pub const BOW_HIT: &str = "random.bowhit";
    pub const CROSSBOW_SHOOT: &str = "crossbow.shoot";
    pub const CROSSBOW_LOADING_START: &str = "crossbow.loading.start";
    pub const CROSSBOW_LOADING_MIDDLE: &str = "crossbow.loading.middle";
    pub const CROSSBOW_LOADING_END: &str = "crossbow.loading.end";
    pub const SHIELD_BLOCK: &str = "item.shield.block";
    pub const SHIELD_BREAK: &str = "item.shield.break";
    pub const TRIDENT_THROW: &str = "item.trident.throw";
    pub const TRIDENT_RIPTIDE: &str = "item.trident.riptide_1";
    pub const TOTEM: &str = "random.totem";
    pub const SHULKER_BOX_OPEN: &str = "random.shulkerboxopen";
    pub const SHULKER_BOX_CLOSE: &str = "random.shulkerboxclosed";
    pub const BARREL_OPEN: &str = "block.barrel.open";
    pub const BARREL_CLOSE: &str = "block.barrel.close";
    pub const BELL_HIT: &str = "block.bell.hit";
    pub const PISTON_EXTEND: &str = "tile.piston.out";
    pub const PISTON_RETRACT: &str = "tile.piston.in";
    pub const DOOR_OPEN: &str = "random.door_open";
    pub const DOOR_CLOSE: &str = "random.door_close";
    pub const FUSE: &str = "random.fuse";
    pub const EXPLODE: &str = "random.explode";
    pub const SPLASH: &str = "random.splash";
    pub const SWIM: &str = "random.swim";
    pub const LEVEL_UP: &str = "random.levelup";
    pub const POP: &str = "random.pop"; // item pickup
    pub const FIZZ: &str = "random.fizz";
    pub const ANVIL_USE: &str = "random.anvil_use";
    pub const ANVIL_BREAK: &str = "random.anvil_break";
    pub const NOTE: &str = "note.harp"; // + instrument by block below
    pub const FIREWORK_LAUNCH: &str = "firework.launch";
    pub const FIREWORK_BLAST: &str = "firework.blast";
    pub const PORTAL: &str = "portal.portal";
    pub const TELEPORT: &str = "mob.endermen.portal";
    pub const GOAT_HORN: &str = "item.goat_horn.sound.0";
    pub const SPYGLASS_USE: &str = "item.spyglass.use";
    pub const SPYGLASS_STOP: &str = "item.spyglass.stop_using";
    pub const BRUSH: &str = "brush.brushing.generic";
    pub const FISHING_CAST: &str = "random.bow"; // vanilla reuses bow-ish
    pub const FISHING_REEL: &str = "random.splash";
}

pub mod particle {
    pub const CRITICAL_HIT: &str = "minecraft:critical_hit_emitter";
    pub const MAGIC_CRITICAL: &str = "minecraft:magic_critical_hit_emitter";
    pub const TOTEM: &str = "minecraft:totem_particle";
    pub const HEART: &str = "minecraft:heart_particle";
    pub const ANGRY_VILLAGER: &str = "minecraft:villager_angry";
    pub const HAPPY_VILLAGER: &str = "minecraft:villager_happy";
    pub const PORTAL: &str = "minecraft:portal_directional";
    pub const TELEPORT: &str = "minecraft:teleport";
    pub const EXPLOSION: &str = "minecraft:large_explosion";
    pub const SMOKE: &str = "minecraft:basic_smoke_particle";
    pub const SPLASH: &str = "minecraft:water_splash_particle";
    pub const BUBBLE: &str = "minecraft:basic_bubble_particle";
    pub const ENCHANT: &str = "minecraft:enchanting_table_particle";
    pub const NOTE: &str = "minecraft:note_particle";
    pub const SONIC_BOOM: &str = "minecraft:sonic_explosion";
}

// ---------------------------------------------------------------------------
// Durations (ticks @ 20 tps) and timing helpers
// ---------------------------------------------------------------------------

pub mod duration {
    pub const EAT: u64 = 32; // most food
    pub const EAT_FAST: u64 = 16; // dried kelp
    pub const DRINK: u64 = 32; // potion / milk
    pub const HONEY_BOTTLE: u64 = 40;
    pub const BOW_FULL_DRAW: u64 = 20;
    pub const BOW_MIN_DRAW: u64 = 3;
    pub const CROSSBOW_CHARGE: u64 = 25; // -5 per Quick Charge level
    pub const SHIELD_RAISE_DELAY: u64 = 5; // before it blocks
    pub const SHIELD_DISABLE: u64 = 100; // axe hit
    pub const TRIDENT_MIN_CHARGE: u64 = 10;
    pub const HURT_FLASH: u64 = 10; // invulnerability window
    pub const DEATH_CORPSE: u64 = 20; // ActorEvent 3 → RemoveActor
    pub const SLEEP_FADE: u64 = 101; // then night may skip
    // Single owner: velors_gameplay::tnt::PrimedTnt.
    pub const TNT_FUSE: u64 = velors_gameplay::tnt::PrimedTnt::DEFAULT_FUSE as u64;
    pub const TNT_CHAIN_FUSE_MIN: u64 = velors_gameplay::tnt::PrimedTnt::CHAIN_FUSE_MIN as u64;
    pub const TNT_CHAIN_FUSE_MAX: u64 = velors_gameplay::tnt::PrimedTnt::CHAIN_FUSE_MAX as u64;
    pub const CREEPER_SWELL: u64 = 30;
    pub const CHEST_LID_RESEND: u64 = 20; // viewer-count heartbeat
    pub const BLOCK_PUNCH_FX_EVERY: u64 = 5; // crack chips + swing
    pub const SWING: u64 = 6; // arm swing length, approx
    pub const TOTEM_ANIM: u64 = 40; // pop-up overlay, approx
    pub const BELL_SWING: u64 = 40; // approx, client-side
    pub const PISTON_MOVE: u64 = 2; // approx; BE-driven in Bedrock
    pub const FISH_BITE_WINDOW: u64 = 20; // hook dips ~1s
    /// Approach-cue lead times before catch_tick
    /// (planner-chosen, NOT measured vanilla: bubble
    /// phase [catch-60, catch-20), tease phase
    /// [catch-20, catch); both inside the entities
    /// 100..600t wait roll, retune on phone-verify).
    pub const FISH_BUBBLE_LEAD: u64 = 60;
    pub const FISH_TEASE_LEAD: u64 = 20;
    pub const ITEM_PICKUP_FLY: u64 = 5; // TakeItemActor flight
    pub const ELYTRA_DEPLOY: u64 = 10; // pose blend, approx
    pub const CROSSBOW_LOADED_HOLD: u64 = 0; // until fired/swapped
    pub const RIPTIDE_SPIN: u64 = 20; // SPIN_ATTACK flag held
    pub const PIGLIN_ADMIRE: u64 = 120; // ADMIRING flag, 6s barter
    pub const DRAGON_DEATH: u64 = 200; // ~10s death sequence
    pub const WITHER_CHARGE: u64 = 220; // spawn invulnerable phase
    pub const WOLF_SHAKE: u64 = 40; // approx, client-side shake
    pub const USE_TICK_LOOP: u64 = 4; // eat/drink/brush loop cadence
}

/// Crossbow charge ticks by Quick Charge level (vanilla:
/// 25 − 5·level, floored by velors items::crossbow_charge_ticks).
pub fn crossbow_charge_ticks(quick_charge: i32) -> u64 {
    (25 - 5 * quick_charge.clamp(0, 3) as i64).max(10) as u64
}

/// Bow draw power 0..=1 from ticks held (vanilla curve).
pub fn bow_power(drawn_ticks: u64) -> f64 {
    let p = (drawn_ticks as f64 / duration::BOW_FULL_DRAW as f64).min(1.0);
    (p * p + p * 2.0) / 3.0
}

/// Held-item model stage while drawing/charging: 0 idle,
/// 1/2/3 = the three pull textures (bow_pull_0/1/2,
/// crossbow_pull_0/1/2 + crossbow_arrow when loaded).
/// Client derives this from USING_ITEM + elapsed time; the server
/// only needs it to know when to play loading sounds / CHARGED_ITEM.
pub fn draw_stage(elapsed: u64, total: u64) -> u8 {
    if total == 0 || elapsed >= total {
        return 3;
    }
    // Stage = floor(3*elapsed/total), decided by the
    // transition thresholds ceil(total/3) and
    // ceil(2*total/3) = total - floor(total/3) instead
    // of forming 3*elapsed: saturating_mul pinned that
    // product at u64::MAX for elapsed > MAX/3, so a
    // near-complete draw over a huge total read stage 1
    // instead of 2. One division by the constant 3
    // (compiler magic-multiply) also replaces the old
    // variable u64 division by `total`.
    let third = total / 3;
    if elapsed >= total - third {
        2
    } else if elapsed >= third + u64::from(total % 3 != 0) {
        1
    } else {
        0
    }
}

/// Shield actually blocks only after the 5-tick raise delay.
pub fn shield_ready(raised_ticks_ago: u64) -> bool {
    raised_ticks_ago >= duration::SHIELD_RAISE_DELAY
}

/// Block-crack overlay stage 0..=9 from break progress 0..1.
pub fn crack_stage(progress: f64) -> u8 {
    if progress <= 0.0 {
        0
    } else if progress >= 1.0 {
        9
    } else {
        (progress * 10.0) as u8
    }
}

/// LevelEvent 3600/3602 data word for a per-tick break speed.
pub fn crack_speed_data(speed_per_tick: f64) -> i64 {
    // BH-lane P: the data word is a 0..=65535 fraction; an
    // instant-break speed (>1/tick) must clamp, not overflow
    // into a bogus crack speed on the client.
    (65535.0 * speed_per_tick.clamp(0.0, 1.0)) as i64
}

/// LevelEvent 2014 (punch chips) data word: block runtime id in
/// the low 24 bits, face in the top byte, as a signed i32.
/// (Same packing server::tick_block_breaking already uses.)
pub fn punch_block_data(runtime_id: i32, face: i64) -> i64 {
    let mut data = ((runtime_id as i64) & 0xFF_FFFF) | ((face & 0xFF) << 24);
    if data >= 1 << 31 {
        data -= 1 << 32;
    }
    data
}

// Primed-TNT white-flash / render-scale single owner:
// `velors_gameplay::tnt::PrimedTnt::flash_on` / `anim_scale`
// (vanilla TntRenderer: 5-tick flash phase, quartic scale
// pulsation in the last 10 fuse ticks). The local
// tnt_flash_white / tnt_anim_scale duplicates (divergent
// accelerating period / linear curve) are deleted; the client
// derives the flash from IGNITED + FUSE_LENGTH metadata and
// the scale arrives as SCALE metadata from entities.rs.

/// Eat/drink completion check with the vanilla early-release
/// tolerance velors already applies (finish − 8).
pub fn use_completed(now: u64, finish_tick: u64) -> bool {
    now >= finish_tick.saturating_sub(8)
}

/// Riptide launch sound by enchant level (1..=3, clamped).
pub fn riptide_sound(level: i32) -> &'static str {
    match level.clamp(1, 3) {
        1 => "item.trident.riptide_1",
        2 => "item.trident.riptide_2",
        _ => "item.trident.riptide_3",
    }
}

/// Goat-horn sound by instrument variant (0..=7, clamped);
/// the held stack's instrument id selects it server-side.
/// Velors `velors_items::items::goat_horn_sound` owns the
/// variant->instrument-sound table (local match deleted).
pub fn goat_horn_sound(variant: u8) -> &'static str {
    velors_items::items::goat_horn_sound(variant.min(7))
        .expect("clamped variant 0..=7 has an instrument")
}

/// Goat-horn toot volume by variant (0..=7, clamped): Velors
/// `InstrumentItem` plays at instrument `range / 16` (256/16 = 16),
/// owned by `condition_files::goat_horn_volume`; the hand-listed
/// 1.0 cue volumes are deleted.
pub fn goat_horn_volume(variant: u8) -> f32 {
    velors_items::items::goat_horn_volume(variant.min(7))
        .expect("clamped variant 0..=7 has an instrument")
}

/// First elapsed tick at which `draw_stage(elapsed, total)`
/// reaches `stage` (1/2 loading sounds, 3 = charged). Lets
/// the charge tick schedule loading-middle exactly instead
/// of polling stage transitions. 0 for stage 0 / total 0.
pub fn crossbow_stage_transition_tick(stage: u8, total: u64) -> u64 {
    if total == 0 {
        return 0;
    }
    match stage {
        0 => 0,
        1 => total.div_ceil(3),
        // ceil(2*total/3) without overflowing 2*total.
        2 => total - total / 3,
        _ => total,
    }
}

/// Bell BlockEvent direction from hitter offset relative to
/// the bell (dx, dz = hitter - bell): Bedrock facing ids
/// 2 north / 3 south / 4 west / 5 east, dominant axis wins.
/// Integrator: verify sign on phone (swing axis), the
/// catalog row stays Partial until then.
pub fn bell_direction(dx: f32, dz: f32) -> i64 {
    if dx.abs() >= dz.abs() {
        if dx >= 0.0 { 5 } else { 4 }
    } else if dz >= 0.0 {
        3
    } else {
        2
    }
}

// ---------------------------------------------------------------------------
// Pose flags: the continuous-animation state
// ---------------------------------------------------------------------------

/// Two metadata words: key 0 (flags 0..63) and the extended word
/// (flags 64..127 at bit flag−64).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlagSet {
    pub main: i64,
    pub extended: i64,
}

impl FlagSet {
    pub fn set(&mut self, flag_bit: u32, on: bool) {
        if flag_bit < 64 {
            if on {
                self.main |= 1i64 << flag_bit;
            } else {
                self.main &= !(1i64 << flag_bit);
            }
        } else if flag_bit < 128 {
            let bit = flag_bit - 64;
            if on {
                self.extended |= 1i64 << bit;
            } else {
                self.extended &= !(1i64 << bit);
            }
        }
    }

    pub fn has(&self, flag_bit: u32) -> bool {
        if flag_bit < 64 {
            self.main & (1i64 << flag_bit) != 0
        } else if flag_bit < 128 {
            self.extended & (1i64 << (flag_bit - 64)) != 0
        } else {
            false
        }
    }

    /// True when a SetActorData resend is needed (pose changed).
    /// The dirty decision is Velors's synchronized-data storage
    /// (`velors_world::synced_values::bedrock_dirty_ids`) over
    /// the two Bedrock flag words — metadata key 0 (main) and
    /// key 92 (extended) — not a local equality duplicate.
    /// Identical words are the one provable identity case
    /// (same ids, same values: the dirty set is empty by
    /// construction), so the unchanged-pose check every
    /// tick takes returns without the call; any differing
    /// word still delegates to Velors below.
    /// Integrator: cache the last-sent FlagSet per player/mob and
    /// only broadcast on change — never per tick.
    pub fn changed_from(&self, previous: &FlagSet) -> bool {
        if self == previous {
            return false;
        }
        use velors_world::synced_values::{bedrock_dirty_ids, DataValue};
        bedrock_dirty_ids(
            &[
                DataValue { id: 0, value: previous.main },
                DataValue { id: 92, value: previous.extended },
            ],
            &[
                DataValue { id: 0, value: self.main },
                DataValue { id: 92, value: self.extended },
            ],
        )
        .is_some()
    }
}

/// Everything about an actor that changes how it *looks* while
/// acting. Player fields map 1:1 onto velors `Player` state
/// (eating/bow_draw_tick/blocking/sleeping/gliding + auth-input
/// sneak/sprint/swim); mob fields onto `Mob` state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PoseState {
    pub on_fire: bool,
    pub sneaking: bool,
    pub riding: bool,
    pub sprinting: bool,
    /// Eating, drinking, bow/crossbow/trident draw, spyglass,
    /// goat horn, brush — anything held-use.
    pub using_item: bool,
    pub invisible: bool,
    pub baby: bool,
    pub can_fly: bool,
    pub sitting: bool,
    pub angry: bool,
    pub tamed: bool,
    pub leashed: bool,
    pub sheared: bool,
    pub gliding: bool,
    pub spin_attack: bool,
    pub swimming: bool,
    pub eating_pose: bool,
    pub blocking: bool,
    pub transition_blocking: bool,
    pub blocked_using_shield: bool,
    pub sleeping: bool,
    pub crawling: bool,
    pub ignited: bool,
    pub charged: bool,
    pub converting: bool,
    pub in_love: bool,
    pub saddled: bool,
    pub chested: bool,
    pub climbing: bool,
    pub can_show_nametag: bool,
    pub always_show_nametag: bool,
    pub breathing: bool,
    pub has_collision: bool,
    pub affected_by_gravity: bool,
    // Mob pose rows (wiki W120, wave2-C): extended-word flags
    // the client animates from (warden/piglin/villager/…).
    pub admiring: bool,
    pub celebrating: bool,
    pub sonic_boom: bool,
    pub emerging: bool,
    pub sniffing: bool,
    pub digging: bool,
    pub roaring: bool,
    pub stunned: bool,
    pub dancing: bool,
    pub laying_down: bool,
    pub sneezing: bool,
    pub rolling: bool,
    pub scared: bool,
    pub ram_attack: bool,
    pub playing_dead: bool,
    pub croaking: bool,
    pub trade_interest: bool,
    pub celebrating_special: bool,
    // BH-lane P: charged-creeper aura (flag POWERED 9, distinct
    // from CHARGED 27), shield-hit variant, sleep wake intent.
    pub powered: bool,
    pub blocked_using_damaged_shield: bool,
    pub wants_to_wake: bool,
}

impl PoseState {
    /// Baseline every living actor carries in velors today.
    pub fn living() -> Self {
        PoseState {
            can_show_nametag: true,
            breathing: true,
            has_collision: true,
            affected_by_gravity: true,
            ..Default::default()
        }
    }

    pub fn flags(&self) -> FlagSet {
        // Branchless word build: the former form
        // materialised a 55-entry (bit, bool) array and ran
        // FlagSet::set (two range branches plus a
        // read-modify-write) for every field, true or false,
        // on every pose check. OR-ing each bool shifted to
        // its bit yields the identical two words (pinned
        // field-by-field by
        // pose_flags_branchless_matches_set_oracle) with no
        // array, loop or branch. Extended-word bits shift by
        // flag - 64, exactly FlagSet::set's split.
        FlagSet {
            main:
                (self.on_fire as i64) << flag::ON_FIRE
                | (self.sneaking as i64) << flag::SNEAKING
                | (self.riding as i64) << flag::RIDING
                | (self.sprinting as i64) << flag::SPRINTING
                | (self.using_item as i64) << flag::USING_ITEM
                | (self.invisible as i64) << flag::INVISIBLE
                | (self.in_love as i64) << flag::IN_LOVE
                | (self.saddled as i64) << flag::SADDLED
                | (self.ignited as i64) << flag::IGNITED
                | (self.baby as i64) << flag::BABY
                | (self.converting as i64) << flag::CONVERTING
                | (self.can_show_nametag as i64) << flag::CAN_SHOW_NAMETAG
                | (self.always_show_nametag as i64) << flag::ALWAYS_SHOW_NAMETAG
                | (self.climbing as i64) << flag::WALL_CLIMBING
                | (self.can_fly as i64) << flag::CAN_FLY
                | (self.sitting as i64) << flag::SITTING
                | (self.angry as i64) << flag::ANGRY
                | (self.tamed as i64) << flag::TAMED
                | (self.leashed as i64) << flag::LEASHED
                | (self.sheared as i64) << flag::SHEARED
                | (self.gliding as i64) << flag::GLIDING
                | (self.breathing as i64) << flag::BREATHING
                | (self.chested as i64) << flag::CHESTED
                | (self.has_collision as i64) << flag::HAS_COLLISION
                | (self.affected_by_gravity as i64) << flag::AFFECTED_BY_GRAVITY
                | (self.charged as i64) << flag::CHARGED
                | (self.spin_attack as i64) << flag::SPIN_ATTACK
                | (self.swimming as i64) << flag::SWIMMING
                | (self.eating_pose as i64) << flag::EATING
                | (self.dancing as i64) << flag::DANCING
                | (self.powered as i64) << flag::POWERED,
            extended:
                (self.blocking as i64) << (flag::BLOCKING - 64)
                | (self.transition_blocking as i64) << (flag::TRANSITION_BLOCKING - 64)
                | (self.blocked_using_shield as i64) << (flag::BLOCKED_USING_SHIELD - 64)
                | (self.sleeping as i64) << (flag::SLEEPING - 64)
                | (self.crawling as i64) << (flag::CRAWLING - 64)
                | (self.admiring as i64) << (flag::ADMIRING - 64)
                | (self.celebrating as i64) << (flag::CELEBRATING - 64)
                | (self.sonic_boom as i64) << (flag::SONIC_BOOM - 64)
                | (self.emerging as i64) << (flag::EMERGING - 64)
                | (self.sniffing as i64) << (flag::SNIFFING - 64)
                | (self.digging as i64) << (flag::DIGGING - 64)
                | (self.roaring as i64) << (flag::ROARING - 64)
                | (self.stunned as i64) << (flag::STUNNED - 64)
                | (self.laying_down as i64) << (flag::LAYING_DOWN - 64)
                | (self.sneezing as i64) << (flag::SNEEZING - 64)
                | (self.rolling as i64) << (flag::ROLLING - 64)
                | (self.scared as i64) << (flag::SCARED - 64)
                | (self.ram_attack as i64) << (flag::RAM_ATTACK - 64)
                | (self.playing_dead as i64) << (flag::PLAYING_DEAD - 64)
                | (self.croaking as i64) << (flag::CROAKING - 64)
                | (self.trade_interest as i64) << (flag::TRADE_INTEREST - 64)
                | (self.celebrating_special as i64) << (flag::CELEBRATING_SPECIAL - 64)
                | (self.blocked_using_damaged_shield as i64) << (flag::BLOCKED_USING_DAMAGED_SHIELD - 64)
                | (self.wants_to_wake as i64) << (flag::WANTS_TO_WAKE - 64),
        }
    }

    /// BH-lane11: drive the held-use pose flags from the
    /// Velors use animation (`UseKind`) in one place, so the
    /// Bedrock flags a seer derives the arm pose from can never
    /// drift from the server-side Velors `ArmPose`. Returns
    /// that arm pose (two-handed / offhand-suppression truth
    /// for the integrator). Call on use start, on crossbow
    /// charge→loaded, and with `UseKind::None` on stop /
    /// release / interrupt; broadcast SetActorData only when
    /// `flags()` changed (`FlagSet::changed_from`).
    pub fn apply_use(
        &mut self, kind: UseKind, crossbow_loaded: bool,
    ) -> ArmPose {
        // The Velors UseAnimation value owns the pose and
        // the wire flags (velors_core::use_animation::
        // UseAnimation::bedrock_arm_pose / bedrock_flags);
        // no local pose table and no local eat/drink
        // exception — both live with the animation.
        let animation = kind.to_velors();
        let pose = animation
            .bedrock_arm_pose(crossbow_loaded, kind != UseKind::None);
        (self.using_item, self.blocking) = animation
            .bedrock_flags(crossbow_loaded, kind != UseKind::None);
        if !self.blocking {
            self.transition_blocking = false;
        }
        pose
    }

    /// Use ended (finished, released, interrupted, slot
    /// swapped): clear the held-use flags `apply_use` set.
    /// Idle held-item pose is `arm_pose_for(UseKind::None, ..)`.
    pub fn clear_use(&mut self) {
        self.apply_use(UseKind::None, false);
    }
}

/// What kind of held-use an item starts, for pose + completion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UseKind {
    Eat,
    Drink,
    BowDraw,
    CrossbowCharge,
    ShieldBlock,
    TridentCharge,
    Spyglass,
    GoatHorn,
    Brush,
    /// Velors `UseAnimation::Bundle` (was missing here).
    Bundle,
    /// Velors `UseAnimation::Spear` (was missing here; no spear
    /// item exists on Bedrock 766, kept for Velors-name parity).
    Spear,
    None,
}

impl UseKind {
    /// Default hold duration in ticks (0 = hold until released).
    pub fn duration_ticks(self) -> u64 {
        match self {
            UseKind::Eat => duration::EAT,
            UseKind::Drink => duration::DRINK,
            UseKind::BowDraw => duration::BOW_FULL_DRAW,
            UseKind::CrossbowCharge => duration::CROSSBOW_CHARGE,
            UseKind::TridentCharge => duration::TRIDENT_MIN_CHARGE,
            // Instrument `use_duration` ticks, owned by Velors
            // `condition_files` (variant 0; every vanilla goat-horn
            // instrument shares it, local 140 deleted).
            UseKind::GoatHorn => velors_items::items::goat_horn_use_duration_ticks(0)
                .expect("variant 0 has an instrument"),
            _ => 0,
        }
    }

    /// ActorEvent sent when the use starts, if any. Eat/drink also
    /// need USING_ITEM flag + CompletedUsingItem at the end; the
    /// event alone (all velors sends today) only plays crumbs.
    pub fn start_actor_event(self) -> Option<u8> {
        match self {
            UseKind::Eat | UseKind::Drink => Some(actor_event::EATING_ITEM),
            _ => None,
        }
    }

    /// Velors `UseAnimation` name (velors-items
    /// use_animation.rs / velors-core UseAnimation), so a
    /// consumable component's `animation` string maps 1:1.
    /// Adapter step 3: the name table lives in
    /// `crate::velors_adapter`, keyed by the Velors
    /// value; this wrapper only converts the enum.
    pub fn velors_name(self) -> &'static str {
        crate::velors_adapter::velors_use_animation_name(
            self.to_velors())
    }

    /// Inverse of [`UseKind::velors_name`]; unknown names
    /// fold to `UseKind::None` exactly as Velors's
    /// `animation_name` falls back (the fold stays in
    /// this wrapper; the adapter lookup is strict).
    /// `"none"` itself resolves through the adapter to
    /// the same `UseKind::None`.
    ///
    /// Test-only: no production caller decodes a use kind
    /// from a name (the live path classifies the held item
    /// through velors-items' `animation_name`); kept so
    /// the name round-trip stays pinned by the tests.
    #[cfg(all(test, feature = "core-tests"))]
    pub fn from_velors_name(name: &str) -> UseKind {
        crate::velors_adapter::
            velors_use_animation_from_name(name)
            .map(UseKind::from_velors)
            .unwrap_or(UseKind::None)
    }

    /// Direct Velors call: the vendored
    /// `velors_core::use_animation::UseAnimation` value
    /// this kind is (1:1, no Bedrock-only kinds).
    pub fn to_velors(self)
        -> velors_core::use_animation::UseAnimation
    {
        use velors_core::use_animation::UseAnimation as H;
        match self {
            UseKind::Eat => H::Eat,
            UseKind::Drink => H::Drink,
            UseKind::ShieldBlock => H::Block,
            UseKind::BowDraw => H::Bow,
            UseKind::CrossbowCharge => H::Crossbow,
            UseKind::TridentCharge => H::Trident,
            UseKind::Spyglass => H::Spyglass,
            UseKind::GoatHorn => H::TootHorn,
            UseKind::Brush => H::Brush,
            UseKind::Bundle => H::Bundle,
            UseKind::Spear => H::Spear,
            UseKind::None => H::None,
        }
    }

    /// Inverse of [`UseKind::to_velors`].
    pub fn from_velors(
        h: velors_core::use_animation::UseAnimation,
    ) -> UseKind {
        use velors_core::use_animation::UseAnimation as H;
        match h {
            H::Eat => UseKind::Eat,
            H::Drink => UseKind::Drink,
            H::Block => UseKind::ShieldBlock,
            H::Bow => UseKind::BowDraw,
            H::Crossbow => UseKind::CrossbowCharge,
            H::Trident => UseKind::TridentCharge,
            H::Spyglass => UseKind::Spyglass,
            H::TootHorn => UseKind::GoatHorn,
            H::Brush => UseKind::Brush,
            H::Bundle => UseKind::Bundle,
            H::Spear => UseKind::Spear,
            H::None => UseKind::None,
        }
    }

    /// BH-lane11: catalog row this use animation serves, so
    /// every use cue is traceable to one CATALOG entry (the
    /// same contract `plan_cues` cues already carry).
    pub fn catalog_row(self) -> &'static str {
        match self {
            UseKind::Eat => "eat food",
            UseKind::Drink => "drink potion/milk/honey",
            UseKind::BowDraw => "bow draw",
            UseKind::CrossbowCharge => "crossbow charge",
            UseKind::ShieldBlock => "shield raise/block",
            UseKind::TridentCharge => "trident charge/throw",
            UseKind::Spyglass => "spyglass",
            UseKind::GoatHorn => "goat horn",
            UseKind::Brush => "brush",
            UseKind::Bundle => "bundle use",
            UseKind::Spear => "spear charge",
            UseKind::None => "using-item pose",
        }
    }

    /// Velors `ArmPose` this use animation poses the arm in
    /// (see [`arm_pose_for`] for the crossbow-loaded split).
    pub fn arm_pose(self, crossbow_loaded: bool) -> ArmPose {
        arm_pose_for(self, crossbow_loaded, self != UseKind::None)
    }
}

/// Humanoid arm pose: the Velors type itself
/// (`velors_core::arm_pose::ArmPose`), single owner — the
/// former local mirror enum and its to/from conversions are
/// deleted. Bedrock derives the pose client-side from
/// USING_ITEM/BLOCKING + held item; this is the server-side
/// truth carried by `PoseState::apply_use` and every
/// `AnimCue`. Velors's mod-registered `Custom` pose rides
/// along in the type; Bedrock paths never construct it and
/// name lookup folds it to `Empty` (see `ArmPoseExt`).
pub use velors_core::arm_pose::ArmPose;

/// Bedrock-side helpers on the Velors `ArmPose` that Velors
/// itself does not provide (name fold, use-kind inverse).
/// `application_order` is a test-only fold over Velors's
/// client-render helper, which has no Bedrock server output.
pub trait ArmPoseExt {
    /// Velors declaration name, folding `Custom` (no name)
    /// to `"empty"`. Test-only: no Bedrock server output
    /// reads pose names.
    #[cfg(test)]
    fn velors_name(self) -> &'static str;
    /// Inverse of `velors_name`; unknown names (incl.
    /// `"custom"`) fold to `Empty`. Test-only, as above.
    #[cfg(test)]
    fn from_velors_name(name: &str) -> ArmPose;
    /// Use animation that poses the arm this way, if any.
    /// CrossbowHold folds back to CrossbowCharge (loaded is
    /// a charge sub-state); Empty/Item/Custom are not
    /// held-uses.
    fn use_kind(self) -> UseKind;
    /// Physical arm call order in Velors
    /// `HumanoidModel.setupAnim`: `true` is right, `false`
    /// is left, `None` is the arm whose pose gives way.
    /// Test-only: no Bedrock server output reads it.
    #[cfg(test)]
    fn application_order(right: ArmPose, left: ArmPose)
        -> [Option<bool>; 2];
}

impl ArmPoseExt for ArmPose {
    #[cfg(test)]
    fn velors_name(self) -> &'static str {
        self.name().unwrap_or("empty")
    }

    #[cfg(test)]
    fn from_velors_name(name: &str) -> ArmPose {
        ArmPose::from_name(name).unwrap_or(ArmPose::Empty)
    }

    fn use_kind(self) -> UseKind {
        match self {
            ArmPose::Block => UseKind::ShieldBlock,
            ArmPose::Bow => UseKind::BowDraw,
            ArmPose::CrossbowHold | ArmPose::CrossbowCharge => {
                UseKind::CrossbowCharge
            }
            ArmPose::ThrowTrident => UseKind::TridentCharge,
            ArmPose::TootHorn => UseKind::GoatHorn,
            ArmPose::Spyglass => UseKind::Spyglass,
            ArmPose::Spear => UseKind::Spear,
            ArmPose::Brush => UseKind::Brush,
            ArmPose::Empty | ArmPose::Item
            | ArmPose::Custom { .. } => UseKind::None,
        }
    }

    #[cfg(test)]
    fn application_order(
        right: ArmPose, left: ArmPose,
    ) -> [Option<bool>; 2] {
        velors_core::arm_pose::application_order(right, left)
    }
}

/// Arm pose for a held-use state. `crossbow_loaded` picks
/// CrossbowHold over CrossbowCharge once charging finished
/// (the distinction PoseState alone cannot express). The
/// animation-to-pose table itself is owned by
/// `velors_core::use_animation::UseAnimation::
/// bedrock_arm_pose`; this only converts the kind.
pub fn arm_pose_for(
    use_kind: UseKind, crossbow_loaded: bool, holding_item: bool,
) -> ArmPose {
    use_kind
        .to_velors()
        .bedrock_arm_pose(crossbow_loaded, holding_item)
}

// Held-item -> use-animation classification is owned by
// `crate::inventory::items::item_use_animation` (Velors
// consumable component + velors-items `use_animation`
// decode), consumed by server `classify_use`; the former
// local `use_kind_for_item` item table duplicated it and is
// deleted. `UseKind::from_velors` is the only conversion.

/// Catalog-free name classification: the same two owners
/// `item_use_animation` reads, in its order, minus its
/// kinetic-weapon arm -- `velors_consumable` (food/potion/
/// ominous-bottle projection, a static table decode) then
/// velors-items `bedrock_held_use_animation` (vanilla
/// identity slice). Neither touches the `item_catalog`
/// OnceLock, whose first-call build (whole Bedrock catalog
/// + component bind) otherwise blocks every concurrent
/// classifier behind `get_or_init` -- in the full test
/// suite that held `use_kind_classification` and
/// `bh_p_bundle_and_horn_classification` past 60s while
/// unrelated tests also queued. A kinetic-weapon stack
/// (spear pose, no vanilla Bedrock 766 item) still needs
/// the catalog path `item_use_animation`; name-only
/// vanilla classification must not pay for it.
pub fn use_kind_for_vanilla_item_name(name: &str) -> UseKind {
    if let Some(consumable) =
        crate::inventory::items::velors_consumable(name)
    {
        return UseKind::from_velors(consumable.animation);
    }
    UseKind::from_velors(
        velors_items::use_animation::bedrock_held_use_animation(
            name))
}

// ---------------------------------------------------------------------------
// Minimal pure packet builders (byte-identical to packets.rs forms;
// CompletedUsingItem is new). Integrator may instead add these to
// packets.rs and delete the duplicates — keep one copy only.
// ---------------------------------------------------------------------------

fn put_varuint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

fn put_varint(out: &mut Vec<u8>, v: i64) {
    put_varuint(out, ((v << 1) ^ (v >> 63)) as u64);
}

/// Protocol-766 Varint32 field: clamp to the i32 domain
/// before zigzag encoding (packets::wire_i32 parity).
/// Encoding the raw i64 emitted a 6+-byte varuint for
/// out-of-range event/data values, which the client's
/// Varint32 reader rejects as a broken packet. Identity
/// for every in-range value, so valid cues are unchanged.
fn put_varint32(out: &mut Vec<u8>, v: i64) {
    put_varint(out, v.clamp(i32::MIN as i64, i32::MAX as i64));
}

/// Runtime id for a direct packet builder: a negative
/// id is no actor (plan_cues/emit reject it), and
/// `runtime_id as u64` sign-extended it into a bogus
/// 10-byte varuint. Direct builders cannot plan
/// nothing (callers broadcast the returned packet;
/// an empty one is itself malformed), so fall back
/// to 0 like animate_packet's phantom-action
/// fallback. Identity for every real (positive) id.
fn wire_runtime(runtime_id: i64) -> u64 {
    runtime_id.max(0) as u64
}

fn put_vec3(out: &mut Vec<u8>, p: (f32, f32, f32)) {
    // A non-finite component is no position
    // (plan_cues/emit reject it); direct builders
    // (level/level-sound/particle, incl. the live
    // splash particle path) must not put a NaN/inf
    // vec3 on the wire. Fall back to 0 per
    // component, like animate's rowing float.
    // Identity for every finite position.
    for c in [p.0, p.1, p.2] {
        let c = if c.is_finite() { c } else { 0.0 };
        out.extend_from_slice(&c.to_le_bytes());
    }
}

fn put_block_pos(out: &mut Vec<u8>, p: (i32, i32, i32)) {
    // UBlockPos: varint x, varuint32 y, varint z. Negative
    // y (deepslate containers/bells, PlaySound below 0)
    // travels as its u32 bit pattern (codec::block_pos
    // parity); `p.1 as u64` sign-extends to a 10-byte
    // varuint the client's varuint32 reader rejects.
    put_varint(out, p.0 as i64);
    put_varuint(out, p.1 as u32 as u64);
    put_varint(out, p.2 as i64);
}

/// Animate 0x2C: varint32 action, varuint runtime id,
/// lef32 rowing time only for ROW_RIGHT / ROW_LEFT.
/// A phantom action (2, 6, 133, negative, huge) is no
/// 766 action: fall back to SwingArm with no float tail,
/// exactly packets::animate_packet, instead of putting
/// an unknown action (and, for bit-0x80 values, a float
/// the client does not expect) on the wire. A
/// non-finite or negative rowing time is no row phase:
/// send 0 rather than a NaN/inf float.
pub fn animate_packet(runtime_id: i64, action: i64, rowing_time: f32) -> Vec<u8> {
    use animate_action::*;
    let action = match action {
        SWING_ARM | STOP_SLEEP | CRITICAL_HIT
        | MAGIC_CRITICAL_HIT | ROW_RIGHT | ROW_LEFT => action,
        _ => SWING_ARM,
    };
    let mut w = Vec::with_capacity(16);
    put_varuint(&mut w, packet::ANIMATE);
    put_varint32(&mut w, action);
    put_varuint(&mut w, wire_runtime(runtime_id));
    if animate_action::needs_rowing_float(action) {
        let rowing_time = if rowing_time.is_finite()
            && rowing_time >= 0.0 { rowing_time } else { 0.0 };
        w.extend_from_slice(&rowing_time.to_le_bytes());
    }
    w
}

/// ActorEvent 0x1B: varuint runtime id, u8 event,
/// varint32 data.
pub fn actor_event_packet(runtime_id: i64, event: u8, data: i64) -> Vec<u8> {
    let mut w = Vec::with_capacity(16);
    put_varuint(&mut w, packet::ACTOR_EVENT);
    put_varuint(&mut w, wire_runtime(runtime_id));
    w.push(event);
    put_varint32(&mut w, data);
    w
}

/// Canonical BlockEvent (0x1A) builder for the whole
/// server: [`block_event_packet`] here (plus its
/// [`container_lid_packet`] / [`bell_ring_packet`]
/// wrappers, which delegate — one encoder, no copies).
/// Labelled duplicate to DELETE in the packets.rs lane:
/// `packets::block_event_packet` and its only caller
/// `packets::chest_lid_event_packet(pos, open: bool)`
/// (unused anywhere; bool cannot carry the vanilla
/// viewer count). Until that deletion lands, nothing may
/// call the packets.rs pair — two encoders for one wire
/// packet is how lid counts silently diverged before.
pub const BLOCK_EVENT_BUILDER_CANONICAL: &str =
    "animations::block_event_packet";
pub const BLOCK_EVENT_BUILDER_DUPLICATE_DELETE: &str =
    "packets::block_event_packet +      packets::chest_lid_event_packet (unused, bool-only)";

/// BlockEvent 0x1A: UBlockPos, varint32 type,
/// varint32 data. THE canonical encoder — see
/// [`BLOCK_EVENT_BUILDER_CANONICAL`].
pub fn block_event_packet(pos: (i32, i32, i32), event_type: i64, data: i64) -> Vec<u8> {
    let mut w = Vec::with_capacity(24);
    put_varuint(&mut w, packet::BLOCK_EVENT);
    put_block_pos(&mut w, pos);
    put_varint32(&mut w, event_type);
    put_varint32(&mut w, data);
    w
}

/// Chest/ender/trapped/shulker lid: BlockEvent type 1,
/// data = viewer count (0 = close).
pub fn container_lid_packet(pos: (i32, i32, i32), viewers: i64) -> Vec<u8> {
    block_event_packet(pos, block_event::CONTAINER_VIEWERS, viewers.max(0))
}

/// Bell ring: BlockEvent type 1, data = direction rung from.
pub fn bell_ring_packet(pos: (i32, i32, i32), direction: i64) -> Vec<u8> {
    block_event_packet(pos, block_event::BELL_RING, direction.clamp(0, 5))
}

/// LevelEvent 0x19: varint32 event, vec3 pos,
/// varint32 data.
pub fn level_event_packet(event: i64, pos: (f32, f32, f32), data: i64) -> Vec<u8> {
    let mut w = Vec::with_capacity(24);
    put_varuint(&mut w, packet::LEVEL_EVENT);
    put_varint32(&mut w, event);
    put_vec3(&mut w, pos);
    put_varint32(&mut w, data);
    w
}

/// CompletedUsingItem 0x8E: lei16 item network id, lei32 use
/// method. Send to the *local* player only when eat/drink/use
/// finishes or is interrupted, together with clearing USING_ITEM.
/// Use-method values are protocol-enum defined; pass the method
/// the integrator verifies for 766 (eat/drink vs equip differ).
pub fn completed_using_item_packet(item_network_id: i16, use_method: i32) -> Vec<u8> {
    let mut w = Vec::with_capacity(8);
    put_varuint(&mut w, packet::COMPLETED_USING_ITEM);
    w.extend_from_slice(&item_network_id.to_le_bytes());
    w.extend_from_slice(&use_method.to_le_bytes());
    w
}

// ---------------------------------------------------------------------------
// 072-wave2-C: LevelSoundEvent (0x7B, wiki W119) + cue planner for
// the remaining Missing/Partial catalog rows. Wire layout verified
// against gophertunnel v1.43.0 packet.LevelSoundEvent Marshal
// (protocol 766 pool): varuint sound-type, vec3 position,
// varint32 extra-data, string entity-type, bool baby-mob,
// bool disable-relative-volume. Sound-type ids below are the
// iota indices of that same table (counted, not guessed).
// ---------------------------------------------------------------------------

pub mod sound_event {
    // Block interaction ids (gophertunnel LevelSoundEvent
    // iota; PocketMine BlockPunchSound=HIT,
    // BlockPlaceSound=PLACE, extra data = block runtime id).
    // These are server-sent: the client does not derive the
    // digging/place sound from LevelEvent 2014 / UpdateBlock.
    pub const HIT: u32 = 1;
    pub const STEP: u32 = 2;
    pub const BREAK: u32 = 5;
    pub const PLACE: u32 = 6;
    pub const DEATH: u32 = 14;
    pub const HURT: u32 = 17;
    pub const BOW: u32 = 21;
    pub const SPLASH: u32 = 26;
    pub const SWIM: u32 = 29;
    pub const DRINK: u32 = 30;
    pub const EAT: u32 = 31;
    pub const SHEAR: u32 = 45;
    pub const MILK: u32 = 46;
    pub const EXPLODE: u32 = 48;
    pub const FUSE: u32 = 51;
    pub const LAUNCH: u32 = 56;
    pub const LEVEL_UP: u32 = 62;
    pub const CHEST_OPEN: u32 = 67;
    pub const CHEST_CLOSED: u32 = 68;
    pub const SHULKER_BOX_OPEN: u32 = 69;
    pub const ENDER_CHEST_OPEN: u32 = 71;
    pub const POP: u32 = 79;
    pub const NOTE: u32 = 81;
    pub const PISTON_IN: u32 = 83;
    pub const PISTON_OUT: u32 = 84;
    pub const BURP: u32 = 89;
    pub const BUCKET_FILL_WATER: u32 = 90;
    pub const BUCKET_EMPTY_WATER: u32 = 92;
    pub const GUARDIAN_CURSE: u32 = 115;
    pub const TELEPORT: u32 = 118;
    pub const POTION_BREWED: u32 = 128;
    pub const ANVIL_USE: u32 = 175;
    pub const CROSSBOW_LOADING_START: u32 = 245;
    pub const CROSSBOW_LOADING_MIDDLE: u32 = 246;
    pub const CROSSBOW_LOADING_END: u32 = 247;
    pub const CROSSBOW_SHOOT: u32 = 248;
    pub const SHIELD_BLOCK: u32 = 255;
    pub const GRINDSTONE_USE: u32 = 257;
    pub const BELL: u32 = 258;
    pub const BARREL_OPEN: u32 = 270;
    pub const BARREL_CLOSE: u32 = 271;
    pub const SMITHING_TABLE_USE: u32 = 280;
    pub const FURNACE_USE: u32 = 283;
    pub const USE_SPYGLASS: u32 = 345;
    pub const STOP_USING_SPYGLASS: u32 = 346;
    pub const BLOCK_CLICK: u32 = 363;
    pub const BLOCK_CLICK_FAIL: u32 = 364;
    pub const DRINK_MILK: u32 = 432;
    pub const SONIC_BOOM: u32 = 436;
    pub const RECORD_PLAYING: u32 = 441;
    pub const ENCHANTING_TABLE_USE: u32 = 442;
    pub const PRESSURE_PLATE_CLICK_ON: u32 = 449;
    pub const BUTTON_CLICK_OFF: u32 = 450;
    pub const BUTTON_CLICK_ON: u32 = 451;
    pub const DOOR_OPEN: u32 = 452;
    pub const DOOR_CLOSE: u32 = 453;
    pub const TRAPDOOR_OPEN: u32 = 454;
    // Counted iota neighbours of the verified ids around
    // them; phone-verify before trusting (audit R1).
    pub const TRAPDOOR_CLOSE: u32 = 455;
    pub const FENCE_GATE_OPEN: u32 = 456;
    pub const FENCE_GATE_CLOSE: u32 = 457;
    pub const BRUSH: u32 = 462;
}

/// LevelSoundEvent 0x7B. Prefer this over PlaySound where a
/// sound-event id exists: the client picks pitch/variant and
/// positional volume itself (double-play rule: never send both
/// for the same action).
pub fn level_sound_event_packet(
    sound_type: u32, pos: (f32, f32, f32), extra_data: i32,
    entity_type: &str, baby: bool,
) -> Vec<u8> {
    let mut w = Vec::with_capacity(
        entity_type.len() + 24);
    put_varuint(&mut w, packet::LEVEL_SOUND_EVENT);
    put_varuint(&mut w, sound_type as u64);
    put_vec3(&mut w, pos);
    put_varint32(&mut w, extra_data as i64);
    put_varuint(&mut w, entity_type.len() as u64);
    w.extend_from_slice(entity_type.as_bytes());
    w.push(baby as u8);
    w.push(0); // relative volume on
    w
}

/// One packet the integrator must send, with its audience.
/// [`send_cues_plan`] returns these so the server.rs
/// `send_cues` call site is:
/// `for cue in animations::send_cues_plan(
///      trigger, runtime, pos, dim, self_addr) {
///      broadcast(cue.packet, cue.audience) }`
/// (the dim-less `plan_cues` stamps particle cues
/// overworld — never use it where a dim is known)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimCue {
    pub packet: Vec<u8>,
    pub audience: Audience,
    /// Catalog row this cue serves (traceability in logs/tests).
    pub catalog: &'static str,
    /// BH-lane11: Velors use animation this cue belongs to
    /// (`UseKind::None` for non-held-use cues), so the
    /// integrator can log/verify the cue against the player's
    /// current use state instead of trusting the call site.
    pub use_kind: UseKind,
    /// Velors arm pose in effect when this cue fires
    /// (`ArmPose::Empty` for non-held-use cues; release cues
    /// carry the post-release `Item` pose, not the draw pose).
    pub arm_pose: ArmPose,
}

/// Tag cues with their Velors use animation + arm pose.
fn tag_cues(
    mut cues: Vec<AnimCue>, kind: UseKind, pose: ArmPose,
) -> Vec<AnimCue> {
    for cue in &mut cues {
        cue.use_kind = kind;
        cue.arm_pose = pose;
    }
    cues
}

/// One-shot triggers for the catalog rows that were Missing/
/// Partial at wave-2 audit. Pose rows stay PoseState flags —
/// they are state, not cues, and must not be resent per tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CueTrigger {
    Crit { magic: bool },
    PlayerHurt,
    PlayerDeath,
    RespawnAppear,
    ArrowShake,
    ShieldBlocked,
    ShieldDisabled,
    WakeUp,
    SwimStart,
    LeverClick { on: bool },
    NoteBlock { pitch: i64, block_below: &'static str },
    Jukebox { disc_data: i64 },
    DispenserFire,
    XpOrbPickup,
    LevelUp,
    Bonemeal,
    ElderGuardianCurse,
    GolemFlower { offer: bool },
    SquidInk,
    SilverfishSpawn,
    DragonDeath,
    WolfShake { stop: bool },
    FishingBubble,
    FishingTease,
    FishingBite,
    DeathSmoke,
    TotemPop,
    CrossbowCharged,
    MilkDrink,
    EatTick,
    DrinkTick,
    Burp,
    // BH-lane17 additions (catalog rows already existed except
    // water splash / fall land, added below).
    EatStart,
    BowShoot,
    Teleport,
    BlockDestroy { block_runtime_id: i32 },
    Jump,
    WaterSplash,
    FallLand,
    // BH-lane11: held-use lifecycle keyed by the Velors use
    // animation. The pose itself is PoseState::apply_use
    // state (flag broadcast on change); these are only the
    // one-shot packets around it, so pose-only kinds
    // (bow/shield/trident/spear/bundle start, most stops)
    // plan zero cues — that is correct, not a missing hook.
    /// Use started: eat/drink ActorEvent, spyglass/horn/
    /// brush/crossbow-loading-start sound. Pair with
    /// `PoseState::apply_use(kind, crossbow_loaded)`.
    UseStart { kind: UseKind, crossbow_loaded: bool },
    /// Use released/interrupted before completion: spyglass
    /// stop sound; other kinds are flag-clear only. Pair
    /// with `PoseState::clear_use()`.
    UseStop { kind: UseKind },
    /// Per-tick loop sound while using (eat/drink/brush);
    /// other kinds plan zero cues. Throttle at the call site
    /// (vanilla repeats roughly every 4 ticks), never send
    /// the pose flags per tick.
    UseTick { kind: UseKind },
    /// Eat/drink finished: CompletedUsingItem to self +
    /// burp nearby. Do not also send `Burp`. Other kinds
    /// plan zero cues (their release triggers cover them).
    UseComplete {
        kind: UseKind,
        item_network_id: i16,
        use_method: i32,
    },
    /// Loaded crossbow fired (post-release pose is Item).
    CrossbowShoot,
    /// Trident thrown (post-release pose is Item).
    TridentThrow,
    // BH lane 2026-12-16: planner triggers for every
    // remaining Missing / code-needed Partial row (see
    // EVENT_WIRING for the exact owed emit site per row).
    // Pose-flag halves (riptide SPIN_ATTACK, piglin
    // ADMIRING, warden SONIC_BOOM) are PoseState state the
    // integrator sets/clears + broadcasts on change; these
    // variants carry only the one-shot packets.
    /// Riptide launch: level sound; set spin_attack for
    /// duration::RIPTIDE_SPIN ticks alongside.
    RiptideSpin { level: i32 },
    /// Barrel window opened/closed (lid is block-state).
    Barrel { open: bool },
    /// Piston moved: BlockEvent type 0 extend / 1 retract,
    /// data = facing; head/BE animation still owed server.
    Piston { extend: bool, facing: i64 },
    /// TNT minecart ignited (ActorEvent 31 + fuse hiss).
    TntMinecartPrime,
    /// Warden sonic boom fired (sound + beam particle
    /// line chest -> target eye; the SONIC_BOOM pose
    /// flag is state, set during charge).
    /// `target_eye_millis` is the target eye pos x1000
    /// (millis keep `CueTrigger: Eq`, like BoatRow):
    /// without it the cue could only stamp one
    /// particle at the warden, and replacing the
    /// entities beam line would regress it to a point.
    WardenSonicBoom { target_eye_millis: (i64, i64, i64) },
    /// Piglin admiring gold: pose-flag only, plans zero
    /// cues. Set admiring for duration::PIGLIN_ADMIRE.
    PiglinAdmire,
    /// Player emote relayed to seers (flags bit0 set).
    Emote { emote_id: &'static str, length_ticks: u64 },
    /// Mob melee/special attack swing (ActorEvent 4,
    /// never Animate 1 — that is the player swing).
    MobMeleeSwing,
    /// Door/trapdoor/gate toggled by redstone/mob (hand
    /// use already sounds server-side; do not double-play).
    /// variant: 0 door, 1 trapdoor, 2 fence gate.
    DoorToggle { open: bool, variant: u8 },
    /// Bell rung with real hit direction (bell_direction).
    BellRing { direction: i64 },
    /// Conduit activate/deactivate edge particle; the
    /// BlockActorData/state sync is still owed server-side.
    ConduitPulse { active: bool },
    /// Firework rocket launched / exploded at expiry.
    FireworkLaunch,
    FireworkBlast,
    /// Boat row stroke (Animate 128 right / 129 left +
    /// rowing float, millis to keep CueTrigger: Eq).
    BoatRow { right: bool, rowing_time_millis: u32 },
    /// Fishing cast: swing (SeersNotSelf) + cast sound.
    /// Integrator must not also call swing_arm for the cast.
    FishingCast,
    /// Fishing reel: splash particle + reel sound at hook.
    FishingReel,
    /// Item pickup pop at the picker (after TakeItemActor).
    ItemPickupPop,
    /// Splash/lingering potion landed, data = potion aux.
    PotionSplash { aux: i64 },
    /// Tame attempt resolved (ActorEvent 7 / 6).
    Tame { success: bool },
    /// Villager mood (ActorEvent 23 happy / 22 angry;
    /// 62 complete-trade is already emitted entities-side).
    VillagerMood { happy: bool },
    /// Guardian beam attack start (ActorEvent 28, beside
    /// TARGET_EID metadata; clear target on beam end).
    GuardianAttack,
    /// Pressure-plate signal edge click (single LevelEvent
    /// click; lever/button already sound, never add there).
    PressurePlateClick { on: bool },
    /// Crossbow loading stage reached (1 start / 2 middle
    /// / 3 end). Stage 3 must not double with the wired
    /// CrossbowCharged cue — prefer that one at full charge.
    CrossbowStage { stage: u8 },
    /// Goat horn with real instrument variant. Send this
    /// INSTEAD of the UseStart horn cue (variant 0), plus
    /// the pose, or the toot double-plays.
    GoatHornVariant { variant: u8 },
    // BH wave2 verify additions.
    /// Ravager roar: LevelEvent 2022 knockback-roar
    /// particles only. The roar sound already emits via
    /// entities sound_event(e, "roar"); the current
    /// ActorEvent 62 there is complete-trade (wrong) and
    /// must be replaced by this cue, never stacked.
    RavagerRoar,
    /// Player arm swing (Animate 1, SeersNotSelf: the
    /// swinger predicted it). LANDED as DirectPacketBypass:
    /// swing_arm sends this exact packet on attack/mine/
    /// use paths AND relays the PK_ANIMATE air-swing echo
    /// behind SwingGate, so this trigger must never be
    /// send_cues'd on top (double-swing); planner form
    /// kept only as the wire reference.
    PlayerSwing,
    /// Milk finished: CompletedUsingItem (SelfOnly) +
    /// ActorEvent 78 drink-milk (SeersAndSelf) + burp
    /// (Nearby). LANDED: emit::milk_complete replaces
    /// UseComplete{Drink} in the milk branch of
    /// complete_eating only; plain UseComplete has no 78
    /// and MilkDrink alone has no completion packet.
    MilkComplete { item_network_id: i16, use_method: i32 },
    /// Block-place sound fallback (phone-verify row):
    /// caller passes the block's place sound name;
    /// SeersNotSelf because the placer predicted it.
    /// Send only if the phone test proves non-placers
    /// hear nothing from UpdateBlock alone.
    BlockPlace { sound: &'static str },
}

/// Highest Bedrock `potion_type` aux (1.21.50):
/// items::POTION_AUX runs water 0 .. infested 46.
/// LevelEvent 2002 data and projectile metadata
/// key 36 carry this aux; anything above it is a
/// potion that does not exist, never a burst colour
/// to clamp or forward (cf. GoatHornVariant > 7).
pub const POTION_AUX_MAX: i64 = 46;

/// Longest emote id the landed PK_EMOTE handler
/// accepts, in bytes (CATALOG "emote" row:
/// non-empty, <=128). A longer id is no emote the
/// server relays, so [`plan_cues`] plans nothing
/// for it instead of forming a cue the handler
/// itself rejects (cf. [`POTION_AUX_MAX`]).
pub const EMOTE_ID_MAX_LEN: usize = 128;

/// True when at least one cue packet for `trigger`
/// encodes the acting entity's runtime id on the wire
/// (Animate / ActorEvent / Emote). Such a trigger with
/// runtime 0 would animate entity 0 — a failed runtime
/// lookup at the call site, never a real actor — so
/// [`plan_cues`] plans nothing for it. Sound/particle/
/// level/block cues encode only `pos`, so runtime 0
/// stays legal for them (block cues pass 0 by design;
/// a positional sound is still correct at its pos).
/// Exhaustive on purpose: a new variant must classify
/// itself here before it can plan.
pub fn trigger_encodes_actor(trigger: CueTrigger) -> bool {
    use CueTrigger::*;
    match trigger {
        // Eat/drink start is ActorEvent 57; every other
        // held-use start is a positional sound or pose.
        UseStart { kind, .. } => {
            matches!(kind, UseKind::Eat | UseKind::Drink)
        }
        Crit { .. } | PlayerHurt | PlayerDeath
        | RespawnAppear | ArrowShake | ShieldBlocked
        | WakeUp | SwimStart | LevelUp
        | ElderGuardianCurse | GolemFlower { .. }
        | SquidInk | SilverfishSpawn | DragonDeath
        | WolfShake { .. } | FishingBubble
        | FishingTease | FishingBite | DeathSmoke
        | TotemPop | CrossbowCharged | MilkDrink
        | EatStart | Jump | FallLand
        | TntMinecartPrime | Emote { .. }
        | MobMeleeSwing | FireworkBlast
        | BoatRow { .. } | FishingCast
        | Tame { .. } | VillagerMood { .. }
        | GuardianAttack | PlayerSwing
        | MilkComplete { .. } => true,
        ShieldDisabled | LeverClick { .. }
        | NoteBlock { .. } | Jukebox { .. }
        | DispenserFire | XpOrbPickup | Bonemeal
        | EatTick | DrinkTick | Burp | BowShoot
        | Teleport | BlockDestroy { .. }
        | WaterSplash | UseStop { .. }
        | UseTick { .. } | UseComplete { .. }
        | CrossbowShoot | TridentThrow
        | RiptideSpin { .. } | Barrel { .. }
        | Piston { .. } | WardenSonicBoom { .. }
        | PiglinAdmire | DoorToggle { .. }
        | BellRing { .. } | ConduitPulse { .. }
        | FireworkLaunch | FishingReel
        | ItemPickupPop | PotionSplash { .. }
        | PressurePlateClick { .. }
        | CrossbowStage { .. }
        | GoatHornVariant { .. } | RavagerRoar
        | BlockPlace { .. } => false,
    }
}

/// A wire name payload (emote id, PlaySound name,
/// namespaced block id) is formable only when it is
/// non-empty and carries no whitespace/control
/// characters: no such id, sound or block exists,
/// and sending it would play/relay nothing while
/// looking like a real cue. Live callers pass dotted
/// sound names, `minecraft:` block ids and real
/// emote ids, none of which contain either class.
fn valid_wire_name(name: &str) -> bool {
    // Byte fast path: every real wire name is ASCII
    // (dotted sound names, `minecraft:` block ids,
    // emote ids), where the whitespace/control union
    // is exactly bytes <= 0x20 plus 0x7F (DEL) -- one
    // pass, no char decode or Unicode table lookup
    // per BlockPlace/NoteBlock/Emote cue. A non-ASCII
    // byte (never a real name, but the old scan
    // accepted e.g. a Latin-1 letter and rejected
    // NBSP) falls back to that exact char scan, so
    // the result is identical for every input.
    if name.is_empty() {
        return false;
    }
    for &b in name.as_bytes() {
        if b >= 0x80 {
            return !name.chars().any(|c| {
                c.is_whitespace() || c.is_control()
            });
        }
        if b <= 0x20 || b == 0x7F {
            return false;
        }
    }
    true
}

/// Build every packet for one trigger. `runtime_id` is the
/// acting entity (0 for pure block/level cues), `pos` its
/// position (block centre for block cues). Empty when the
/// trigger is pose-state only (BH-lane11 use lifecycle:
/// the arm pose travels in PoseState flags, not a cue).
pub fn plan_cues(
    trigger: CueTrigger, runtime_id: i64, pos: (f32, f32, f32),
) -> Vec<AnimCue> {
    plan_cues_in_dim(trigger, runtime_id, pos, 0)
}

/// The `send_cues` planning surface: exact argument
/// order of server.rs `send_cues(trigger, runtime,
/// pos, dim, self_addr)`, planning in `dim` via
/// [`plan_cues_in_dim`] so SpawnParticleEffect cues
/// (NoteBlock/ConduitPulse/FishingReel today,
/// WardenSonicBoom when its site lands) carry the
/// real dimension byte instead of overworld 0.
/// `self_addr` does not change the plan — audience
/// routing (SelfOnly/SeersNotSelf) stays at the send
/// site — it is carried so the integrator swap is
/// argument-for-argument and cannot transpose dim
/// and addr. Dim outside 0..=2 plans nothing (see
/// [`plan_cues_in_dim`]); server.rs send_cues
/// adopted this swap (concurrent snapshot), so
/// particle cues carry the real dim live.
pub fn send_cues_plan(
    trigger: CueTrigger, runtime_id: i64,
    pos: (f32, f32, f32), dim: i32,
    self_addr: Option<std::net::SocketAddr>,
) -> Vec<AnimCue> {
    let _ = self_addr;
    plan_cues_in_dim(trigger, runtime_id, pos, dim)
}

/// [`plan_cues`] in a named dimension (0 overworld /
/// 1 nether / 2 end). Only the SpawnParticleEffect
/// cues encode dim on the wire (its first field is
/// the dimension byte — WardenSonicBoom's
/// sonic_explosion, plus note/conduit/fishing
/// particles); every other cue is byte-identical
/// across dims and dim only filters the audience at
/// the send site. A dim outside 0..=2 is no
/// dimension: plan nothing rather than stamp a
/// bogus byte. `send_cues` must plan through
/// [`send_cues_plan`] (this form with its dim):
/// the wired NoteBlock/ConduitPulse/FishingReel
/// particle cues already ship an overworld byte in
/// nether/end while it calls `plan_cues`, and the
/// owed WardenSonicBoom would too.
pub fn plan_cues_in_dim(
    trigger: CueTrigger, runtime_id: i64,
    pos: (f32, f32, f32), dim: i32,
) -> Vec<AnimCue> {
    if !(0..=2).contains(&dim) {
        return Vec::new();
    }
    // Direct send_cues callers bypass emit validation:
    // a negative runtime sign-extends into a bogus
    // varuint and a non-finite pos is a NaN vec3 /
    // saturated block pos on the wire. Plan nothing.
    // Runtime 0 stays legal only where no cue packet
    // encodes it (block/level/sound cues); an actor
    // cue at runtime 0 would animate entity 0.
    // Finite is not enough: at |component| >= 2^28
    // the PlaySound pos*8 cast and the block-pos
    // floor casts saturate i32, putting the cue at
    // a wrong block/sound spot instead of failing.
    // Real block/player positions are far inside.
    const POS_WIRE_LIMIT: f32 = 268_435_456.0; // 2^28
    if runtime_id < 0 || !pos.0.is_finite()
        || !pos.1.is_finite() || !pos.2.is_finite()
        || pos.0.abs() >= POS_WIRE_LIMIT
        || pos.1.abs() >= POS_WIRE_LIMIT
        || pos.2.abs() >= POS_WIRE_LIMIT
        || (runtime_id == 0
            && trigger_encodes_actor(trigger)) {
        return Vec::new();
    }
    use Audience::*;
    let cue = |packet: Vec<u8>, audience, catalog| AnimCue {
        packet, audience, catalog,
        use_kind: UseKind::None, arm_pose: ArmPose::Empty,
    };
    let actor = |event: u8, audience, catalog| {
        cue(actor_event_packet(runtime_id, event, 0),
            audience, catalog)
    };
    let level = |event: i64, data: i64, audience, catalog| {
        cue(level_event_packet(event, pos, data), audience, catalog)
    };
    let sound = |id: u32, catalog| {
        cue(level_sound_event_packet(id, pos, 0, "", false),
            Nearby, catalog)
    };
    match trigger {
        CueTrigger::Crit { magic } => vec![cue(
            animate_packet(runtime_id,
                if magic { animate_action::MAGIC_CRITICAL_HIT }
                else { animate_action::CRITICAL_HIT }, 0.0),
            SeersAndSelf,
            if magic { "magic critical hit" }
            else { "critical hit" })],
        CueTrigger::PlayerHurt =>
            vec![actor(actor_event::HURT, SeersAndSelf,
                       "player hurt flash")],
        CueTrigger::PlayerSwing => vec![cue(
            animate_packet(runtime_id,
                animate_action::SWING_ARM, 0.0),
            SeersNotSelf,
            "swing arm (attack/mine/place/interact)")],
        // Negative item id is no item; completing it
        // would end the wrong local use animation.
        // Negative use_method is no CompletedUsingItem
        // enum value (live sites pass 1).
        CueTrigger::MilkComplete {
            item_network_id, use_method }
            if item_network_id < 0 || use_method < 0 =>
            Vec::new(),
        CueTrigger::MilkComplete {
            item_network_id, use_method,
        } => tag_cues(vec![
            cue(completed_using_item_packet(
                    item_network_id, use_method),
                SelfOnly, "complete using item"),
            actor(actor_event::DRINK_MILK, SeersAndSelf,
                  "drink potion/milk/honey"),
            sound(sound_event::BURP,
                  "complete using item"),
        ], UseKind::Drink, ArmPose::Item),
        CueTrigger::PlayerDeath =>
            vec![actor(actor_event::DEATH, SeersAndSelf,
                       "player death")],
        CueTrigger::RespawnAppear =>
            vec![actor(actor_event::RESPAWN, SeersAndSelf,
                       "respawn appear")],
        CueTrigger::ArrowShake =>
            vec![actor(actor_event::ARROW_SHAKE, SeersAndSelf,
                       "arrow shake in mob")],
        CueTrigger::ShieldBlocked => tag_cues(vec![
            actor(actor_event::HURT_WITHOUT_DAMAGE, SeersAndSelf,
                  "shield blocks hit"),
            sound(sound_event::SHIELD_BLOCK, "shield blocks hit"),
        ], UseKind::ShieldBlock, ArmPose::Block),
        // Flag clear is PoseState; the cue is the break sound
        // (no LevelSoundEvent id for shield break in 766 table).
        // Pose drops Block -> Item once disabled.
        CueTrigger::ShieldDisabled => tag_cues(vec![cue(
            play_sound_packet(sound::SHIELD_BREAK, pos, 1.0, 1.0),
            Nearby, "shield disabled (axe)")],
            UseKind::ShieldBlock, ArmPose::Item),
        CueTrigger::WakeUp => vec![cue(
            animate_packet(runtime_id,
                animate_action::STOP_SLEEP, 0.0),
            SeersAndSelf, "wake up")],
        CueTrigger::SwimStart =>
            vec![actor(actor_event::START_SWIM, SeersAndSelf,
                       "swim pose")],
        // BH-lane P: was LevelEvent click + LevelSoundEvent
        // BLOCK_CLICK together = double-play (own rule 15), and
        // off used SOUND_CLICK_FAIL, which is the
        // empty-dispenser fail click, not a lever/button
        // release. Vanilla clicks both ways; pitch differs
        // client-side. One cue only.
        CueTrigger::LeverClick { on: _ } => vec![
            level(level_event::SOUND_CLICK, 0, Nearby,
                  "lever/button/plate click"),
        ],
        // Pitch outside 0..=24 is not a note; do not
        // clamp to the edge note (wrong pitch cue).
        // Empty/whitespace block_below is a missing
        // lookup, not a harp block (name class).
        CueTrigger::NoteBlock { pitch, block_below }
            if !(0..=24).contains(&pitch)
                || !valid_wire_name(block_below) =>
            Vec::new(),
        CueTrigger::NoteBlock { pitch, block_below } => vec![
            cue(block_event_packet(
                    (pos.0.floor() as i32, pos.1.floor() as i32,
                     pos.2.floor() as i32),
                    block_event::NOTE_BLOCK_PLAY, 0),
                Nearby, "note block"),
            cue(play_sound_packet(
                    note_instrument(block_below), pos, 3.0,
                    note_pitch(pitch)),
                Nearby, "note block"),
            cue(spawn_particle_effect_packet_in_dim(
                    particle::NOTE, (pos.0, pos.1 + 0.5, pos.2),
                    dim),
                Nearby, "note block"),
        ],
        // disc_data 0 stops the disc, >=1 plays it;
        // negative is no disc, plan nothing. Above
        // i32::MAX it cannot travel: LevelEvent data
        // is varint32, the client would read a
        // truncated/wrong disc.
        CueTrigger::Jukebox { disc_data }
            if disc_data < 0
                || disc_data > i32::MAX as i64 =>
            Vec::new(),
        CueTrigger::Jukebox { disc_data } => vec![level(
            level_event::SOUND_PLAY_RECORDING, disc_data, Nearby,
            "jukebox disc")],
        CueTrigger::DispenserFire => vec![
            level(level_event::SOUND_LAUNCH, 0, Nearby,
                  "dispenser/dropper fire"),
            level(level_event::PARTICLES_SHOOT, 0, Nearby,
                  "dispenser/dropper fire"),
        ],
        CueTrigger::XpOrbPickup => vec![level(
            level_event::SOUND_XP_ORB_PICKUP, 0, SelfOnly,
            "XP orb pickup")],
        CueTrigger::LevelUp => vec![
            actor(actor_event::PLAYER_ADD_XP_LEVELS,
                  SeersAndSelf, "level up"),
            sound(sound_event::LEVEL_UP, "level up"),
        ],
        CueTrigger::Bonemeal => vec![level(
            level_event::PARTICLE_CROP_GROWTH, 0, Nearby,
            "bonemeal sparkle")],
        // BH-lane P: curse ghost+sound target only the cursed
        // player; the sound cue leaked to Nearby via `sound()`.
        CueTrigger::ElderGuardianCurse => vec![
            actor(actor_event::ELDER_GUARDIAN_CURSE, SelfOnly,
                  "elder guardian curse ghost"),
            cue(level_sound_event_packet(
                    sound_event::GUARDIAN_CURSE, pos, 0, "", false),
                SelfOnly, "elder guardian curse ghost"),
        ],
        CueTrigger::GolemFlower { offer } => vec![actor(
            if offer { actor_event::IRON_GOLEM_OFFER_FLOWER }
            else { actor_event::IRON_GOLEM_WITHDRAW_FLOWER },
            SeersAndSelf, "iron golem flower offer")],
        CueTrigger::SquidInk =>
            vec![actor(actor_event::SQUID_INK_CLOUD,
                       SeersAndSelf, "squid ink cloud")],
        CueTrigger::SilverfishSpawn =>
            vec![actor(actor_event::SILVERFISH_SPAWN,
                       SeersAndSelf, "silverfish spawn wiggle")],
        CueTrigger::DragonDeath =>
            vec![actor(actor_event::ENDER_DRAGON_DEATH, Nearby,
                       "ender dragon death sequence")],
        CueTrigger::WolfShake { stop } => vec![actor(
            if stop { actor_event::SHAKE_WETNESS_STOP }
            else { actor_event::SHAKE_WET },
            SeersAndSelf, "wolf shake water")],
        CueTrigger::FishingBubble =>
            vec![actor(actor_event::FISH_HOOK_BUBBLE,
                       SeersAndSelf, "fishing bobber bubbles")],
        CueTrigger::FishingTease =>
            vec![actor(actor_event::FISH_HOOK_TEASE,
                       SeersAndSelf, "fishing bobber bubbles")],
        CueTrigger::FishingBite =>
            vec![actor(actor_event::FISH_HOOK_HOOK,
                       SeersAndSelf, "fishing bobber bubbles")],
        CueTrigger::DeathSmoke =>
            vec![actor(actor_event::DEATH_SMOKE_CLOUD,
                       SeersAndSelf, "mob death fall-over")],
        CueTrigger::TotemPop => vec![
            actor(actor_event::CONSUME_TOTEM, SeersAndSelf,
                  "totem of undying pop"),
            level(level_event::SOUND_TOTEM_USED, 0, Nearby,
                  "totem of undying pop"),
        ],
        CueTrigger::CrossbowCharged => tag_cues(vec![
            actor(actor_event::CHARGED_ITEM, SeersAndSelf,
                  "crossbow charge"),
            sound(sound_event::CROSSBOW_LOADING_END,
                  "crossbow charge"),
        ], UseKind::CrossbowCharge, ArmPose::CrossbowHold),
        CueTrigger::MilkDrink => tag_cues(vec![
            actor(actor_event::DRINK_MILK, SeersAndSelf,
                  "drink potion/milk/honey"),
            sound(sound_event::DRINK_MILK,
                  "drink potion/milk/honey"),
        ], UseKind::Drink, ArmPose::Item),
        CueTrigger::EatTick => tag_cues(
            vec![sound(sound_event::EAT, "eat food")],
            UseKind::Eat, ArmPose::Item),
        CueTrigger::DrinkTick => tag_cues(
            vec![sound(sound_event::DRINK,
                       "drink potion/milk/honey")],
            UseKind::Drink, ArmPose::Item),
        CueTrigger::Burp => tag_cues(
            vec![sound(sound_event::BURP, "complete using item")],
            UseKind::Eat, ArmPose::Item),
        // BH-lane17: eat-start pose event for seers (the eater
        // predicted it; USING_ITEM flag is PoseState, separate).
        CueTrigger::EatStart => tag_cues(
            vec![actor(actor_event::EATING_ITEM, SeersAndSelf,
                       "eat food")],
            UseKind::Eat, ArmPose::Item),
        // Release cue: draw pose is already gone, arm is Item.
        CueTrigger::BowShoot => tag_cues(
            vec![sound(sound_event::BOW, "bow shoot")],
            UseKind::BowDraw, ArmPose::Item),
        CueTrigger::Teleport => vec![
            level(level_event::PARTICLES_TELEPORT, 0, Nearby,
                  "teleport particles"),
            sound(sound_event::TELEPORT, "teleport particles"),
        ],
        CueTrigger::BlockDestroy { block_runtime_id }
            if block_runtime_id < 0 => Vec::new(),
        CueTrigger::BlockDestroy { block_runtime_id } =>
            vec![level(level_event::PARTICLES_DESTROY_BLOCK,
                       block_runtime_id as i64, Nearby,
                       "block destroy burst")],
        CueTrigger::Jump =>
            vec![actor(actor_event::JUMP, SeersAndSelf, "jump")],
        CueTrigger::WaterSplash =>
            vec![sound(sound_event::SPLASH, "water splash")],
        CueTrigger::FallLand =>
            vec![actor(actor_event::FALL, SeersAndSelf, "fall land")],
        // BH-lane11 held-use lifecycle (Velors UseAnimation
        // -> Bedrock one-shots; pose flags via apply_use).
        CueTrigger::UseStart { kind, crossbow_loaded } => {
            let pose = kind.arm_pose(crossbow_loaded);
            let cues = match kind {
                UseKind::Eat | UseKind::Drink => vec![actor(
                    actor_event::EATING_ITEM, SeersAndSelf,
                    kind.catalog_row())],
                UseKind::Spyglass => vec![sound(
                    sound_event::USE_SPYGLASS, kind.catalog_row())],
                // Variant 0 is the default horn; per-instrument
                // variants (sound.1..7) need the held horn's
                // instrument id, which the planner cannot know.
                UseKind::GoatHorn => vec![cue(
                    play_sound_packet(goat_horn_sound(0), pos,
                                      goat_horn_volume(0), 1.0),
                    Nearby, kind.catalog_row())],
                UseKind::Brush => vec![sound(
                    sound_event::BRUSH, kind.catalog_row())],
                // Loading-start only; middle/end come from
                // crossbow_stage_sound / CrossbowCharged. A
                // loaded crossbow raised again is pose-only.
                UseKind::CrossbowCharge if !crossbow_loaded => {
                    vec![sound(
                        sound_event::CROSSBOW_LOADING_START,
                        kind.catalog_row())]
                }
                // Bow/shield/trident/spear/bundle/none and
                // loaded-crossbow starts are pose-flag only.
                _ => Vec::new(),
            };
            tag_cues(cues, kind, pose)
        }
        CueTrigger::UseStop { kind } => {
            let cues = match kind {
                UseKind::Spyglass => vec![sound(
                    sound_event::STOP_USING_SPYGLASS,
                    kind.catalog_row())],
                _ => Vec::new(),
            };
            // Post-stop the arm is back to the idle item pose.
            tag_cues(cues, kind, ArmPose::Item)
        }
        CueTrigger::UseTick { kind } => {
            let cues = match kind {
                // Resolve eating by name, independent of the
                // LevelSoundEvent entity identifier / sound table.
                UseKind::Eat => vec![cue(
                    play_sound_packet(sound::EAT, pos, 1.0, 1.0),
                    Nearby, kind.catalog_row())],
                UseKind::Drink => vec![sound(
                    sound_event::DRINK, kind.catalog_row())],
                UseKind::Brush => vec![sound(
                    sound_event::BRUSH, kind.catalog_row())],
                _ => Vec::new(),
            };
            tag_cues(cues, kind, kind.arm_pose(false))
        }
        // Negative item id / use_method: see
        // MilkComplete guard. (Non-eat/drink kinds
        // already plan zero.)
        CueTrigger::UseComplete {
            item_network_id, use_method, .. }
            if item_network_id < 0 || use_method < 0 =>
            Vec::new(),
        CueTrigger::UseComplete {
            kind, item_network_id, use_method,
        } => {
            let cues = match kind {
                UseKind::Eat | UseKind::Drink => vec![
                    cue(completed_using_item_packet(
                            item_network_id, use_method),
                        SelfOnly, "complete using item"),
                    sound(sound_event::BURP,
                          "complete using item"),
                ],
                _ => Vec::new(),
            };
            tag_cues(cues, kind, ArmPose::Item)
        }
        CueTrigger::CrossbowShoot => tag_cues(
            vec![sound(sound_event::CROSSBOW_SHOOT,
                       "crossbow shoot")],
            UseKind::CrossbowCharge, ArmPose::Item),
        CueTrigger::TridentThrow => tag_cues(vec![cue(
            play_sound_packet(sound::TRIDENT_THROW, pos,
                              1.0, 1.0),
            Nearby, "trident charge/throw")],
            UseKind::TridentCharge, ArmPose::Item),
        // BH lane 2026-12-16 arms (EVENT_WIRING emit sites).
        // Level outside 1..=3 has no riptide sound;
        // do not clamp to riptide_1/_3 (wrong cue).
        CueTrigger::RiptideSpin { level }
            if !(1..=3).contains(&level) => Vec::new(),
        CueTrigger::RiptideSpin { level } => tag_cues(vec![cue(
            play_sound_packet(riptide_sound(level), pos,
                              1.0, 1.0),
            Nearby, "riptide spin")],
            UseKind::TridentCharge, ArmPose::ThrowTrident),
        CueTrigger::Barrel { open } => vec![sound(
            if open { sound_event::BARREL_OPEN }
            else { sound_event::BARREL_CLOSE },
            "barrel open/close")],
        // Facing outside 0..=5 is no direction; do
        // not clamp the head animation to down/east.
        CueTrigger::Piston { facing, .. }
            if !(0..=5).contains(&facing) => Vec::new(),
        CueTrigger::Piston { extend, facing } => vec![
            cue(block_event_packet(
                    (pos.0.floor() as i32, pos.1.floor() as i32,
                     pos.2.floor() as i32),
                    if extend { block_event::PISTON_EXTEND }
                    else { block_event::PISTON_RETRACT },
                    facing),
                Nearby, "piston extend/retract"),
            sound(if extend { sound_event::PISTON_OUT }
                  else { sound_event::PISTON_IN },
                  "piston extend/retract"),
        ],
        CueTrigger::TntMinecartPrime => vec![
            actor(actor_event::MINECART_TNT_PRIME_FUSE,
                  SeersAndSelf, "TNT minecart prime"),
            level(level_event::SOUND_FUSE, 0, Nearby,
                  "TNT minecart prime"),
        ],
        CueTrigger::WardenSonicBoom { target_eye_millis } => {
            // Beam geometry mirrors entities'
            // warden_sonic_particles exactly (source =
            // chest pos+1.6y, one particle per block
            // for steps = min(floor(len), 32) + 7,
            // points 1..steps toward the target eye),
            // so replacing that emit with this cue
            // keeps the line instead of regressing it
            // to one particle at the warden. A
            // degenerate target (eye at the chest) or
            // one past the 2^28 wire limit is no boom:
            // plan nothing, never a clamped beam.
            let target = (
                target_eye_millis.0 as f64 / 1000.0,
                target_eye_millis.1 as f64 / 1000.0,
                target_eye_millis.2 as f64 / 1000.0);
            let source = (pos.0 as f64, pos.1 as f64 + 1.6,
                          pos.2 as f64);
            let delta = (target.0 - source.0,
                         target.1 - source.1,
                         target.2 - source.2);
            let len = (delta.0 * delta.0
                       + delta.1 * delta.1
                       + delta.2 * delta.2).sqrt();
            if !len.is_finite() || len < 1e-5
                || target.0.abs() >= POS_WIRE_LIMIT as f64
                || target.1.abs() >= POS_WIRE_LIMIT as f64
                || target.2.abs() >= POS_WIRE_LIMIT as f64 {
                Vec::new()
            } else {
                let n = (delta.0 / len, delta.1 / len,
                         delta.2 / len);
                let steps = (len.floor() as i32).min(32) + 7;
                // 1 sound + (steps - 1) particles.
                let mut cues = Vec::with_capacity(
                    steps as usize);
                cues.push(sound(
                    sound_event::SONIC_BOOM,
                    "warden sonic boom"));
                for i in 1..steps {
                    let d = i as f64;
                    cues.push(cue(
                        spawn_particle_effect_packet_in_dim(
                            particle::SONIC_BOOM,
                            ((source.0 + n.0 * d) as f32,
                             (source.1 + n.1 * d) as f32,
                             (source.2 + n.2 * d) as f32),
                            dim),
                        Nearby, "warden sonic boom"));
                }
                cues
            }
        }
        // Pose-flag only (ADMIRING): zero cues by design.
        CueTrigger::PiglinAdmire => Vec::new(),
        // Length is Varuint32 on the wire: a wider
        // value would wrap to a wrong emote duration
        // in the builder, so plan nothing (same
        // invalid-payload rule as Jukebox disc_data).
        // Id past EMOTE_ID_MAX_LEN is outside the
        // landed PK_EMOTE handler's accepted domain:
        // plan nothing, never a relay cue it rejects.
        CueTrigger::Emote { emote_id, length_ticks }
            if !valid_wire_name(emote_id)
                || emote_id.len() > EMOTE_ID_MAX_LEN
                || length_ticks > u32::MAX as u64 =>
            Vec::new(),
        CueTrigger::Emote { emote_id, length_ticks } =>
            vec![cue(emote_packet(runtime_id, emote_id,
                                  length_ticks, 1),
                     SeersAndSelf, "emote")],
        CueTrigger::MobMeleeSwing =>
            vec![actor(actor_event::ARM_SWING, SeersAndSelf,
                       "mob melee swing")],
        // variant > 2 is not a door: plan nothing rather
        // than silently playing the door sound.
        CueTrigger::DoorToggle { open: _open, variant } if variant > 2 =>
            Vec::new(),
        CueTrigger::DoorToggle { open, variant } => vec![sound(
            match (variant, open) {
                (1, true) => sound_event::TRAPDOOR_OPEN,
                (1, false) => sound_event::TRAPDOOR_CLOSE,
                (2, true) => sound_event::FENCE_GATE_OPEN,
                (2, false) => sound_event::FENCE_GATE_CLOSE,
                (_, true) => sound_event::DOOR_OPEN,
                (_, false) => sound_event::DOOR_CLOSE,
            },
            "door/trapdoor/gate toggle")],
        CueTrigger::BellRing { direction }
            if !(0..=5).contains(&direction) =>
            Vec::new(),
        CueTrigger::BellRing { direction } => vec![
            cue(bell_ring_packet(
                    (pos.0.floor() as i32, pos.1.floor() as i32,
                     pos.2.floor() as i32), direction),
                Nearby, "bell ring swing"),
            sound(sound_event::BELL, "bell ring swing"),
        ],
        CueTrigger::ConduitPulse { active: _ } => vec![cue(
            spawn_particle_effect_packet_in_dim(
                particle::BUBBLE, pos, dim),
            Nearby, "conduit activation")],
        CueTrigger::FireworkLaunch => vec![cue(
            play_sound_packet(sound::FIREWORK_LAUNCH, pos,
                              1.0, 1.0),
            Nearby, "firework launch/blast")],
        CueTrigger::FireworkBlast => vec![
            actor(actor_event::FIREWORK_PARTICLES,
                  SeersAndSelf, "firework launch/blast"),
            cue(play_sound_packet(sound::FIREWORK_BLAST, pos,
                                  1.0, 1.0),
                Nearby, "firework launch/blast"),
        ],
        CueTrigger::BoatRow { right, rowing_time_millis } =>
            vec![cue(animate_packet(
                    runtime_id,
                    if right { animate_action::ROW_RIGHT }
                    else { animate_action::ROW_LEFT },
                    rowing_time_millis as f32 / 1000.0),
                SeersNotSelf, "boat rowing")],
        CueTrigger::FishingCast => vec![
            cue(animate_packet(runtime_id,
                               animate_action::SWING_ARM, 0.0),
                SeersNotSelf, "fishing cast"),
            cue(play_sound_packet(sound::FISHING_CAST, pos,
                                  1.0, 1.0),
                Nearby, "fishing cast"),
        ],
        CueTrigger::FishingReel => vec![
            cue(spawn_particle_effect_packet_in_dim(
                    particle::SPLASH, pos, dim),
                Nearby, "fishing reel/catch"),
            cue(play_sound_packet(sound::FISHING_REEL, pos,
                                  1.0, 1.0),
                Nearby, "fishing reel/catch"),
        ],
        CueTrigger::ItemPickupPop =>
            vec![sound(sound_event::POP,
                       "item pickup fly-to-player")],
        // Aux outside the Bedrock potion_type domain
        // 0..=POTION_AUX_MAX (46) is not a potion;
        // emit rejects it too — never send it as
        // LevelEvent data (wrong burst colour).
        CueTrigger::PotionSplash { aux }
            if !(0..=POTION_AUX_MAX).contains(&aux) =>
            Vec::new(),
        CueTrigger::PotionSplash { aux } => vec![level(
            level_event::PARTICLES_POTION_SPLASH, aux, Nearby,
            "potion splash burst")],
        CueTrigger::Tame { success } => vec![actor(
            if success { actor_event::TAME_SUCCESS }
            else { actor_event::TAME_FAIL },
            SeersAndSelf, "tame hearts/smoke")],
        CueTrigger::VillagerMood { happy } => vec![actor(
            if happy { actor_event::VILLAGER_HAPPY }
            else { actor_event::VILLAGER_ANGRY },
            SeersAndSelf, "villager angry/happy/trade")],
        CueTrigger::GuardianAttack =>
            vec![actor(actor_event::GUARDIAN_ATTACK,
                       SeersAndSelf, "guardian beam/attack")],
        CueTrigger::PressurePlateClick { on: _ } => vec![
            level(level_event::SOUND_CLICK, 0, Nearby,
                  "lever/button/plate click"),
        ],
        // Stages are 1..=3; 0 is no transition and >3
        // would silently replay the loading-end sound.
        CueTrigger::CrossbowStage { stage }
            if !(1..=3).contains(&stage) => Vec::new(),
        CueTrigger::CrossbowStage { stage } => tag_cues(
            match crossbow_stage_sound(
                stage.saturating_sub(1), stage) {
                Some(id) => vec![sound(id, "crossbow charge")],
                None => Vec::new(),
            },
            UseKind::CrossbowCharge,
            if stage >= 3 { ArmPose::CrossbowHold }
            else { ArmPose::CrossbowCharge }),
        // variant > 7 has no instrument; do not clamp to
        // sound.7 (wrong toot, caller bug hidden).
        CueTrigger::GoatHornVariant { variant } if variant > 7 =>
            Vec::new(),
        CueTrigger::GoatHornVariant { variant } => tag_cues(
            vec![cue(play_sound_packet(
                    goat_horn_sound(variant), pos,
                    goat_horn_volume(variant), 1.0),
                Nearby, "goat horn")],
            UseKind::GoatHorn, ArmPose::TootHorn),
        CueTrigger::RavagerRoar => vec![level(
            level_event::PARTICLES_KNOCKBACK_ROAR, 0, Nearby,
            "ravager roar")],
        CueTrigger::BlockPlace { sound: name }
            if !valid_wire_name(name) => Vec::new(),
        CueTrigger::BlockPlace { sound: name } => vec![cue(
            play_sound_packet(name, pos, 1.0, 1.0),
            SeersNotSelf, "block place")],
    }
}

/// Crossbow loading sound for a draw-stage transition
/// (0→1 start, 1→2 middle, 2→3 end+CHARGED_ITEM cue).
/// None when the stage did not change — call every tick with
/// (prev, now) and send only on Some, never per tick.
pub fn crossbow_stage_sound(
    prev_stage: u8, now_stage: u8,
) -> Option<u32> {
    if now_stage <= prev_stage || now_stage > 3 {
        return None;
    }
    Some(match now_stage {
        1 => sound_event::CROSSBOW_LOADING_START,
        2 => sound_event::CROSSBOW_LOADING_MIDDLE,
        _ => sound_event::CROSSBOW_LOADING_END,
    })
}

/// Note-block instrument sound by the block *below* the note
/// block (shared Bedrock/Java table, harmonized with
/// redstone::note_instrument so the planner and the
/// redstone effect agree on every block either table
/// names; wool->guitar is the row redstone lacks and
/// the server representative-block map relies on).
/// The Bedrock-only flute rows (honeycomb / infested)
/// and the bass-drum material rows below (ores,
/// concrete, nylium, corals, observer, respawn
/// anchor) are planner rows the same way: vanilla
/// Bedrock plays them flute/bd, and redstone's table
/// must mirror them or the two paths disagree.
/// PlaySound form is used because the LevelSoundEvent
/// NOTE extra-data packing is not verified for 766 —
/// do not invent it.
pub fn note_instrument(block_below: &str) -> &'static str {
    // Exact instrument blocks first, exactly as
    // before; only the needle chain below changed
    // shape (one byte pass + flag evaluation in
    // the old precedence order, see header note).
    match block_below {
        "minecraft:gold_block" => return "note.bell",
        // Bedrock-only flute rows beside clay:
        // honeycomb block and infested blocks
        // (monster_egg is the Bedrock infested id);
        // honeycomb read harp and infested_stone
        // read bd via the stone needle before.
        "minecraft:clay" | "minecraft:honeycomb_block"
        | "minecraft:monster_egg" => return "note.flute",
        "minecraft:packed_ice" => return "note.chime",
        "minecraft:bone_block" => return "note.xylophone",
        "minecraft:iron_block" => return "note.iron_xylophone",
        "minecraft:soul_sand" => return "note.cow_bell",
        // Carved pumpkin is the same instrument block
        // (redstone table); plain pumpkin only was a
        // silent harp fallback.
        "minecraft:pumpkin" | "minecraft:carved_pumpkin" =>
            return "note.didgeridoo",
        "minecraft:emerald_block" => return "note.bit",
        "minecraft:hay_block" => return "note.banjo",
        "minecraft:glowstone" => return "note.pling",
        // Glass-family hat blocks redstone names that
        // contain neither "glass" nor any later needle.
        "minecraft:sea_lantern" | "minecraft:beacon" =>
            return "note.hat",
        _ => {}
    }
    // One pass over the bytes recording which
    // contains-needles occur. Every needle is
    // ASCII, and ASCII bytes never occur inside a
    // multi-byte UTF-8 sequence, so a byte match
    // is exactly the old str::contains match for
    // every input. Overlapping needles record
    // together (sandstone also sets SAND, the
    // stone inside redstone sets STONE), which is
    // what the old sequential contains calls saw.
    const WOOL: u32 = 1 << 0;
    const BAMBOO: u32 = 1 << 1;
    const SANDSTONE: u32 = 1 << 2;
    const SAND: u32 = 1 << 3;
    const GRAVEL: u32 = 1 << 4;
    const GLASS: u32 = 1 << 5;
    const STONE: u32 = 1 << 6;
    const REDSTONE: u32 = 1 << 7;
    const COBBLE: u32 = 1 << 8;
    const NETHERRACK: u32 = 1 << 9;
    const OBSIDIAN: u32 = 1 << 10;
    const QUARTZ: u32 = 1 << 11;
    const BRICK: u32 = 1 << 12;
    const DEEPSLATE: u32 = 1 << 13;
    const CORAL: u32 = 1 << 14;
    let b = block_below;
    let bytes = b.as_bytes();
    let mut found: u32 = 0;
    for i in 0..bytes.len() {
        let rest = &bytes[i..];
        match bytes[i] {
            // Infested variants (infested_stone,
            // infested_cobblestone, infested_*_bricks)
            // are flute on Bedrock and outrank every
            // other needle, so return on sight
            // instead of finishing the scan.
            b'i' => if rest.starts_with(b"infested_") {
                return "note.flute";
            },
            b'w' => if rest.starts_with(b"wool") {
                found |= WOOL;
            },
            b'b' => {
                if rest.starts_with(b"bamboo") {
                    found |= BAMBOO;
                }
                if rest.starts_with(b"brick") {
                    found |= BRICK;
                }
            }
            b's' => {
                if rest.starts_with(b"sandstone") {
                    found |= SANDSTONE | SAND;
                } else if rest.starts_with(b"sand") {
                    found |= SAND;
                }
                if rest.starts_with(b"stone") {
                    found |= STONE;
                }
            }
            b'g' => {
                if rest.starts_with(b"gravel") {
                    found |= GRAVEL;
                }
                if rest.starts_with(b"glass") {
                    found |= GLASS;
                }
            }
            b'r' => if rest.starts_with(b"redstone") {
                found |= REDSTONE;
            },
            b'c' => {
                if rest.starts_with(b"cobble") {
                    found |= COBBLE;
                }
                if rest.starts_with(b"coral") {
                    found |= CORAL;
                }
            }
            b'n' => if rest.starts_with(b"netherrack") {
                found |= NETHERRACK;
            },
            b'o' => if rest.starts_with(b"obsidian") {
                found |= OBSIDIAN;
            },
            b'q' => if rest.starts_with(b"quartz") {
                found |= QUARTZ;
            },
            b'd' => if rest.starts_with(b"deepslate") {
                found |= DEEPSLATE;
            },
            _ => {}
        }
    }
    // Precedence chain in the exact old order.
    if found & WOOL != 0 {
        "note.guitar"
    } else if b.ends_with("_log") || b.ends_with("_planks")
        || b.ends_with("_wood") || b.ends_with("_stem")
        || b.ends_with("_hyphae") || found & BAMBOO != 0 {
        "note.bassattack"
    // BH-lane P: sandstone/red_sandstone are stone
    // (bd); only loose sand/gravel is snare. Order
    // matters: "sandstone" contains "sand".
    } else if found & SANDSTONE != 0 {
        "note.bd"
    // Loose powder is snare like sand/gravel
    // (redstone table); it contains no "sand".
    } else if found & (SAND | GRAVEL) != 0
        || b.ends_with("concrete_powder") {
        "note.snare"
    // Bare needles must not claim the names that
    // merely contain them (redstone table is
    // suffix-only for exactly this reason):
    // spyglass is not glass-family hat, and
    // redstone_block/lamp are not stone-family
    // basedrum -- both read harp in redstone, so
    // the planner must agree. Redstone ore is
    // still basedrum, via the ore suffix below
    // (ores are bass-drum material), not via the
    // excluded stone needle.
    } else if found & GLASS != 0
        && !b.ends_with("spyglass") {
        "note.hat"
    // Bedrock/deepslate are bass-drum stone that
    // contains no "stone" needle (redstone table:
    // bedrock, deepslate, blackstone, *_stone,
    // *_bricks -- the last three already match the
    // stone/brick needles). The remaining vanilla
    // bass-drum materials name no stone either and
    // read harp before: ores, set concrete (powder
    // stays snare above), nylium, corals, observer,
    // respawn anchor.
    } else if (found & STONE != 0 && found & REDSTONE == 0)
        || found & (COBBLE | NETHERRACK | OBSIDIAN
                    | QUARTZ | BRICK | DEEPSLATE
                    | CORAL) != 0
        || b.ends_with("bedrock")
        || b.ends_with("_ore")
        || b.ends_with("_nylium")
        || b == "minecraft:concrete"
        || b.ends_with("_concrete")
        || b == "minecraft:observer"
        || b == "minecraft:respawn_anchor" {
        "note.bd"
    } else {
        "note.harp"
    }
}

/// Note pitch 0..=24 (F#3..F#5) to playback pitch
/// multiplier: 2^((pitch-12)/12). The domain is 25
/// clamped values, so this is a table lookup, not a
/// libm `powf` per note-block cue (redstone music
/// machines fire these in bursts). Each entry is
/// the exact f32 the old powf produced for that
/// pitch; the regression test pins all 25 bit
/// patterns, so the PlaySound pitch bytes are
/// unchanged for in-range and clamped inputs alike.
pub fn note_pitch(pitch: i64) -> f32 {
    const TABLE: [f32; 25] = [
        0.5, 0.5297315, 0.561231, 0.59460354,
        0.62996054, 0.6674199, 0.70710677, 0.74915355,
        0.7937005, 0.8408964, 0.8908987, 0.9438743,
        1.0, 1.0594631, 1.122462, 1.1892071,
        1.2599211, 1.3348398, 1.4142135, 1.4983071,
        1.587401, 1.6817929, 1.7817974, 1.8877486,
        2.0,
    ];
    TABLE[pitch.clamp(0, 24) as usize]
}

/// Wire name for PlaySound/StopSound: the
/// `packets::bedrock_note_sound` fold, minus the
/// scan for names it provably leaves alone. The
/// fold only fires when, after stripping a
/// `note.` / `block.note_block.` /
/// `minecraft:block.note_block.` prefix (the
/// `imitate.` forms ride the last two), the rest
/// is a bare instrument/alias -- and no
/// `NOTE_INSTRUMENTS` entry or alias contains a
/// dot, so a dotted name under no such prefix
/// (`item.shield.break`, `random.pop`, every
/// non-note cue sound) folds to itself. The 16
/// exact `note.*` names [`note_instrument`]
/// emits also fold to themselves (`note.bd` via
/// basedrum, `note.bassattack` via bass, the
/// rest directly). Everything else -- bare
/// instruments, `note.bass` / `note.basedrum`,
/// prefixed and case-variant spellings -- takes
/// the single-owner fold unchanged.
fn wire_sound_name(name: &str) -> &str {
    if let Some(rest) = name.strip_prefix("note.") {
        match rest {
            "harp" | "bd" | "snare" | "hat"
            | "bassattack" | "flute" | "bell"
            | "guitar" | "chime" | "xylophone"
            | "iron_xylophone" | "cow_bell"
            | "didgeridoo" | "bit" | "banjo"
            | "pling" => return name,
            _ => {}
        }
    } else if name.contains('.')
        && !name.starts_with("block.note_block.")
        && !name.starts_with(
            "minecraft:block.note_block.")
    {
        return name;
    }
    crate::packets::bedrock_note_sound(name)
        .unwrap_or(name)
}

/// PlaySound 0x56 (byte-identical to packets::play_sound_packet:
/// string name, SoundPos = block-pos of pos*8, lef32 volume,
/// lef32 pitch). Here so cue planning stays self-contained.
/// Note-instrument spellings fold to the one Bedrock name
/// through the single owner, `packets::bedrock_note_sound`,
/// exactly as the packets builder does: plugin
/// `world.play_sound` sends through packets while
/// `world.stop_sound` sends through [`stop_sound_packet`]
/// here, so without the same fold a stop naming e.g.
/// `minecraft:block.note_block.basedrum` / `bass_drum`
/// would not match the `note.bd` actually played and the
/// sound would keep ringing. Non-note names (every cue
/// planner name) pass through byte-identical.
pub fn play_sound_packet(
    name: &str, pos: (f32, f32, f32), volume: f32, pitch: f32,
) -> Vec<u8> {
    let name = wire_sound_name(name);
    let mut w = Vec::with_capacity(name.len() + 24);
    put_varuint(&mut w, packet::PLAY_SOUND);
    put_varuint(&mut w, name.len() as u64);
    w.extend_from_slice(name.as_bytes());
    // Direct callers bypass plan_cues' wire limit
    // (live splash path): past |pos| >= 2^28 the
    // pos*8 cast saturates i32 and the sound lands
    // at a wrong spot; a non-finite component cast
    // to 0 by accident, not by decision. Clamp to
    // the largest pos whose *8 still fits i32 and
    // fall non-finite back to 0; a non-finite
    // volume/pitch is no playback parameter, fall
    // back to 1.0. Identity for every real cue
    // (planner pos is already inside 2^28, volume/
    // pitch finite), so valid bytes are unchanged.
    let sound_pos = |c: f32| {
        if c.is_finite() {
            (c.clamp(-268_435_424.0, 268_435_424.0)
                * 8.0) as i32
        } else {
            0
        }
    };
    put_block_pos(&mut w, (sound_pos(pos.0),
                           sound_pos(pos.1),
                           sound_pos(pos.2)));
    let volume = if volume.is_finite() { volume }
                 else { 1.0 };
    let pitch = if pitch.is_finite() { pitch }
                else { 1.0 };
    w.extend_from_slice(&volume.to_le_bytes());
    w.extend_from_slice(&pitch.to_le_bytes());
    w
}

/// StopSound 0x57: string name, bool stop-all, bool false
/// (packets::stop_sound_packet shape; plugin world.stop_sound).
/// Same note-instrument fold as [`play_sound_packet`], so a
/// stop names the sound the play actually sent; the empty
/// stop-all name is not an instrument and passes through.
pub fn stop_sound_packet(name: &str, stop_all: bool) -> Vec<u8> {
    let name = wire_sound_name(name);
    let mut w = Vec::with_capacity(name.len() + 8);
    put_varuint(&mut w, packet::STOP_SOUND);
    put_varuint(&mut w, name.len() as u64);
    w.extend_from_slice(name.as_bytes());
    w.push(stop_all as u8);
    w.push(0);
    w
}

/// SpawnParticleEffect 0x76 in the overworld;
/// [`spawn_particle_effect_packet_in_dim`] is the
/// dimension-carrying form cue planning uses.
pub fn spawn_particle_effect_packet(
    name: &str, pos: (f32, f32, f32),
) -> Vec<u8> {
    spawn_particle_effect_packet_in_dim(name, pos, 0)
}

/// SpawnParticleEffect 0x76, byte-identical shape to
/// packets::spawn_particle_effect_packet (u8 dimension,
/// varint actor unique id -1 = unattached, vec3, string
/// name, bool false) — except the dimension byte is
/// the caller's real dim instead of hard-coded 0, so
/// a nether/end particle (WardenSonicBoom) is not
/// stamped overworld. Dim outside 0..=2 forms no
/// packet (empty), never a clamped/wrong dimension.
pub fn spawn_particle_effect_packet_in_dim(
    name: &str, pos: (f32, f32, f32), dim: i32,
) -> Vec<u8> {
    if !(0..=2).contains(&dim) {
        return Vec::new();
    }
    let mut w = Vec::with_capacity(name.len() + 24);
    put_varuint(&mut w, packet::SPAWN_PARTICLE_EFFECT);
    w.push(dim as u8); // dimension
    put_varint(&mut w, -1); // actor unique id: unattached
    put_vec3(&mut w, pos);
    put_varuint(&mut w, name.len() as u64);
    w.extend_from_slice(name.as_bytes());
    w.push(0);
    w
}

/// Emote 0x8A, byte-identical shape to packets::emote_packet
/// (varuint runtime id, string emote id, varuint32 length
/// ticks, string xuid, string platform id, u8 flags;
/// flags bit0 = server-side, bit1 = mute-chat, set when
/// relaying). Length truncates to the Varuint32 field
/// width and undefined flag bits are masked off, exactly
/// packets::emote_packet — a wider length emitted a
/// 6+-byte varuint the client rejects. (plan_cues is
/// stricter: it plans nothing past u32::MAX instead of
/// wrapping the duration.)
pub fn emote_packet(
    runtime_id: i64, emote_id: &str, length_ticks: u64,
    flags: u8,
) -> Vec<u8> {
    let mut w = Vec::with_capacity(emote_id.len() + 24);
    put_varuint(&mut w, packet::EMOTE);
    put_varuint(&mut w, wire_runtime(runtime_id));
    put_varuint(&mut w, emote_id.len() as u64);
    w.extend_from_slice(emote_id.as_bytes());
    put_varuint(&mut w, length_ticks as u32 as u64);
    put_varuint(&mut w, 0); // xuid
    put_varuint(&mut w, 0); // platform id
    w.push(flags & 0b11);
    w
}

// ---------------------------------------------------------------------------
// The catalog
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mechanism {
    /// Animate packet one-shot.
    Animate,
    /// ActorEvent packet one-shot.
    ActorEvent,
    /// LevelEvent packet (particles / sounds / cracking).
    LevelEvent,
    /// BlockEvent packet (lid / bell / piston).
    BlockEvent,
    /// Metadata flag pose, held while state is true.
    PoseFlag,
    /// UpdateBlock state change; client animates the transition.
    BlockState,
    /// Dedicated packet (TakeItemActor, CompletedUsingItem, …).
    DedicatedPacket,
    /// Client derives it from movement/equipment already synced.
    ClientDerived,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    /// Everyone who sees the actor, actor included.
    SeersAndSelf,
    /// Everyone who sees the actor except the actor (predicted).
    SeersNotSelf,
    /// Only the acting player (local HUD/animation end).
    SelfOnly,
    /// Everyone in the dimension near the position.
    Nearby,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Already wired in velors (audited 2026-12-15).
    Wired,
    /// Partly wired; the note says what is missing.
    Partial,
    /// Not sent at all today.
    Missing,
    /// No server work needed beyond existing sync.
    ClientDriven,
}

#[derive(Clone, Copy, Debug)]
pub struct AnimSpec {
    pub name: &'static str,
    pub trigger: &'static str,
    pub mechanism: Mechanism,
    pub packet_id: u64,
    /// Event/action/flag id within the packet (see modules above).
    pub event_id: i64,
    pub duration_ticks: u64,
    pub audience: Audience,
    pub sound_hook: &'static str,
    pub particle_hook: &'static str,
    pub status: Status,
    pub note: &'static str,
}

const fn spec(
    name: &'static str,
    trigger: &'static str,
    mechanism: Mechanism,
    packet_id: u64,
    event_id: i64,
    duration_ticks: u64,
    audience: Audience,
    sound_hook: &'static str,
    particle_hook: &'static str,
    status: Status,
    note: &'static str,
) -> AnimSpec {
    AnimSpec {
        name,
        trigger,
        mechanism,
        packet_id,
        event_id,
        duration_ticks,
        audience,
        sound_hook,
        particle_hook,
        status,
        note,
    }
}

use Audience::*;
use Mechanism::*;
use Status::*;

/// Every vanilla Bedrock animation/event a survival server must
/// drive, with its wire mechanism and velors status at audit time.
pub const CATALOG: &[AnimSpec] = &[
    // ---- held-item use (the big missing family) ----
    spec("eat food", "use-item with food held", ActorEvent, packet::ACTOR_EVENT,
        actor_event::EATING_ITEM as i64, duration::EAT, SeersAndSelf,
        sound::EAT, "item crumbs (client)", Partial,
        "UseStart ActorEvent 57 + USING_ITEM pose via begin_use, UseTick eat-sound loop ~4t + UseComplete on finish wired (BH-hooks); phone verify pending"),
    spec("drink potion/milk/honey", "use-item with drink held", ActorEvent,
        packet::ACTOR_EVENT, actor_event::EATING_ITEM as i64, duration::DRINK,
        SeersAndSelf, sound::DRINK, "", Partial,
        "same as eat (UseTick drink loop phased by use_tick_due from use start); milk completion sends MilkComplete (CompletedUsingItem + ActorEvent 78 + burp) via emit::milk_complete; phone verify pending"),
    spec("using-item pose", "any held-use start/stop", PoseFlag,
        packet::SET_ACTOR_DATA, flag::USING_ITEM as i64, 0, SeersAndSelf,
        "", "", Partial,
        "begin_use/end_use/finish_use drive PoseState apply_use/clear_use + pose broadcast; UseStart/UseStop/UseTick(~4t eat/drink/brush)/UseComplete cues wired (BH-hooks); phone verify pending"),
    spec("complete using item", "eat/drink finishes or interrupted",
        DedicatedPacket, packet::COMPLETED_USING_ITEM, 0, 0, SelfOnly,
        sound::BURP, "", Wired,
        "UseComplete cue on eat/drink finish = CompletedUsingItem + burp (food+potion); release_item interrupt + unusable + plugin-cancel send CompletedUsingItem before clearing eating (anim18 landed); phone unverified"),
    spec("bow draw", "use-item bow, hold", PoseFlag, packet::SET_ACTOR_DATA,
        flag::USING_ITEM as i64, duration::BOW_FULL_DRAW, SeersAndSelf,
        "", "", Partial,
        "USING_ITEM flag wired wave1; draw-stage sounds n/a, phone unverified"),
    spec("bow shoot", "release bow", DedicatedPacket, packet::ADD_ACTOR, 0, 0,
        Nearby, sound::BOW_SHOOT, "", Wired,
        "arrow spawns + BowShoot cue (LevelSoundEvent BOW) on release; phone unverified"),
    spec("crossbow charge", "use-item crossbow, hold", PoseFlag,
        packet::SET_ACTOR_DATA, flag::USING_ITEM as i64,
        duration::CROSSBOW_CHARGE, SeersAndSelf,
        sound::CROSSBOW_LOADING_START, "", Partial,
        "USING_ITEM pose + UseStart loading-start + CrossbowCharged (CHARGED_ITEM + loading-end, exactly on charge tick) wired (BH-hooks); loading-middle stage sound (crossbow_stage_sound) + phone verify pending"),
    spec("crossbow loaded hold", "charge complete, still holding", PoseFlag,
        packet::SET_ACTOR_DATA, flag::USING_ITEM as i64, 0, SeersAndSelf,
        sound::CROSSBOW_LOADING_END, "", Partial,
        "flag held while bow_draw_tick set; apply_use(CrossbowCharge, true) CrossbowHold on charge tick wired (BH-hooks); verify loaded-arrow model on phone"),
    spec("shield raise/block", "use-item shield (main or offhand)", PoseFlag,
        packet::SET_ACTOR_DATA, flag::BLOCKING as i64, 0, SeersAndSelf,
        "", "", Partial,
        "BLOCKING 72 + USING_ITEM wired wave1; phone unverified"),
    spec("shield blocks hit", "blocked attack", ActorEvent, packet::ACTOR_EVENT,
        actor_event::HURT_WITHOUT_DAMAGE as i64, 0, SeersAndSelf,
        sound::SHIELD_BLOCK, "", Partial,
        "emit::shield_blocked -> send_cues on fully-blocked hit: ActorEvent 81 + shield LevelSoundEvent to SeersAndSelf (replaced self-only 81+sound); phone verify pending"),
    spec("shield disabled (axe)", "axe hit on raised shield", PoseFlag,
        packet::SET_ACTOR_DATA, flag::BLOCKING as i64, duration::SHIELD_DISABLE,
        SeersAndSelf, sound::SHIELD_BREAK, "", Partial,
        "axe-disable: clear_blocking + start_item_cooldown(shield_disable_ticks) + finish_use pose/BLOCKING clear wired (server player_attack_mob); only item.shield.break sound missing"),
    spec("trident charge/throw", "use-item trident", PoseFlag,
        packet::SET_ACTOR_DATA, flag::USING_ITEM as i64,
        duration::TRIDENT_MIN_CHARGE, SeersAndSelf, sound::TRIDENT_THROW, "",
        Partial, "throw + TridentThrow cue wired; no held charge state server-side yet, so charge pose/duration unverified"),
    spec("riptide spin", "riptide trident in water/rain", PoseFlag,
        packet::SET_ACTOR_DATA, flag::SPIN_ATTACK as i64, 20, SeersAndSelf,
        sound::TRIDENT_RIPTIDE, particle::SPLASH, Missing,
        "dash motion sent; spin flag 56 in PoseState, server trigger hook pending"),
    spec("spyglass", "use-item spyglass", PoseFlag, packet::SET_ACTOR_DATA,
        flag::USING_ITEM as i64, 0, SeersAndSelf, sound::SPYGLASS_USE, "",
        Partial, "UseStart/UseStop spyglass cues + pose wired via begin_use/end_use; zoom handling + phone verify pending"),
    spec("goat horn", "use-item goat horn", PoseFlag, packet::SET_ACTOR_DATA,
        flag::USING_ITEM as i64, 0, Nearby, sound::GOAT_HORN, "", Partial,
        "GoatHornVariant cue with held stack.meta instrument + pose wired via begin_use_cue (UseStart skipped, no double toot); phone verify pending"),
    spec("brush", "use-item brush on block/mob", PoseFlag,
        packet::SET_ACTOR_DATA, flag::USING_ITEM as i64, 0, SeersAndSelf,
        sound::BRUSH, "", Partial,
        "UseStart brush cue + pose + UseTick brush loop ~4t wired via begin_use (BH-hooks); phone verify pending"),
    spec("bundle use", "use-item bundle open/insert", ClientDerived, 0, 0, 0,
        SeersAndSelf, "", "", ClientDriven,
        "Velors UseAnimation::Bundle has no Bedrock using-item pose; apply_use sets no flag, UseStart plans no cue (BH-lane11)"),
    spec("spear charge", "use-item spear (Velors only)", PoseFlag,
        packet::SET_ACTOR_DATA, flag::USING_ITEM as i64, 0, SeersAndSelf,
        "", "", Missing,
        "no spear item on Bedrock 766; UseKind/ArmPose kept for Velors-name parity (BH-lane11)"),
    spec("crossbow shoot", "release loaded crossbow", DedicatedPacket,
        packet::LEVEL_SOUND_EVENT, sound_event::CROSSBOW_SHOOT as i64, 0,
        Nearby, sound::CROSSBOW_SHOOT, "", Wired,
        "CrossbowShoot cue on loaded release; phone unverified"),
    // ---- combat / arm ----
    spec("swing arm (attack/mine/place/interact)", "left/right click action",
        Animate, packet::ANIMATE, animate_action::SWING_ARM, duration::SWING,
        SeersNotSelf, "", "", Wired,
        "swing_arm sends Animate 1 broadcast exclude=Some(addr), so the predicting swinger is not double-swung; air swing landed: PK_ANIMATE action-1 echo relayed via swing_arm behind SwingGate (own runtime + spawned/alive checked, crit/wake/row never relayed); phone unverified"),
    spec("critical hit", "falling melee hit", Animate, packet::ANIMATE,
        animate_action::CRITICAL_HIT, 0, SeersAndSelf, "",
        particle::CRITICAL_HIT, Partial,
        "critical_hit_emitter particle emitted (entities player_attack_mob); Animate 4 never sent on gameplay path (plugin play_animation only); PvP crit path has neither"),
    spec("magic critical hit", "enchanted-weapon crit", Animate,
        packet::ANIMATE, animate_action::MAGIC_CRITICAL_HIT, 0, SeersAndSelf,
        "", particle::MAGIC_CRITICAL, Partial, "PvP crit branch already broadcasts Animate 5 (enchanted) / 4 (plain) in server; entities player_attack_mob crit sends only the particle, no Animate — mob half owed, do not re-add PvP"),
    spec("mob melee swing", "mob attacks player/mob", ActorEvent,
        packet::ACTOR_EVENT, actor_event::ARM_SWING as i64, duration::SWING,
        SeersAndSelf, "", "", Partial,
        "LANDED: single entities melee ActorEvent 4 (attack_cooldown edge) intercepted in server apply_entity_event -> emit::mob_melee_swing -> send_cues, same 4/0 packet, SeersAndSelf approximated as dimension broadcast; nonzero-data 4 / unknown id forward raw; ranged/other mob attack paths still emit none; player swing is Animate 1, mob swing ActorEvent 4 — do not mix; phone-verify"),
    spec("player hurt flash", "player takes damage", ActorEvent,
        packet::ACTOR_EVENT, actor_event::HURT as i64, duration::HURT_FLASH,
        SeersAndSelf, "", "", Wired,
        "damage path broadcasts ActorEvent 2 to seers+self when health dealt>0 and on absorption-only hits (landed); fully shield-blocked hit sends ShieldBlocked 81+sound SeersAndSelf instead; phone unverified"),
    spec("mob hurt flash", "mob takes damage", ActorEvent, packet::ACTOR_EVENT,
        actor_event::HURT as i64, duration::HURT_FLASH, SeersAndSelf, "", "",
        Wired, "MobHurt -> ActorEvent 2 to seers + broadcast_mob_attributes, exactly once (entities test)"),
    spec("mob death fall-over", "mob health reaches 0", ActorEvent,
        packet::ACTOR_EVENT, actor_event::DEATH as i64, duration::DEATH_CORPSE,
        SeersAndSelf, "", "", Wired,
        "ActorEvent 3 + 20t corpse before RemoveActor; removal poof is basic_smoke_particle, not ActorEvent 61 -- edge-guarded emit::death_smoke_edge on the non-instant corpse-expiry crossing, DEATH_SMOKE_EMIT_BLOCKER (row already Wired for the 3 half; landing flips nothing)"),
    spec("player death", "player health reaches 0", DedicatedPacket,
        packet::RESPAWN, 0, 0, SeersAndSelf, "", "", Partial,
        "ActorEvent 3 broadcast wave1; respawn-appear cue pending"),
    spec("arrow shake in mob", "arrow sticks in mob", ActorEvent,
        packet::ACTOR_EVENT, actor_event::ARROW_SHAKE as i64, 0, SeersAndSelf,
        "", "", Missing, "ActorEvent 39 never sent; no lodged-arrow state (mob hit removes arrow, in_ground is block hit) -- edge-guarded emit::arrow_shake_edge on lodged-count increase, ARROW_SHAKE_EMIT_BLOCKER"),
    // TODO(anim18): flip Partial -> Wired only when mob
    // knockback also broadcasts SetActorMotion to seers
    // (knockback_player already does); documented
    // movement-sync reliance alone does NOT flip this
    // row. Exact hook: KNOCKBACK_MOTION_FLIP_HOOK.
    spec("knockback motion", "hit with knockback", DedicatedPacket,
        packet::SET_ACTOR_MOTION, 0, 0, SeersAndSelf, "", "", Partial,
        "knockback_player sends SetActorMotion to victim + seers; entities MobMotion emits (damage_mob + explode bypasses) and server apply_entity_event broadcast_to_seers arm are now in tree, but row HELD Partial pending KNOCKBACK_MOTION_FLIP_HOOK step 6 flip + phone verify — do not flip in this lane"),
    // ---- block breaking / placing / interacting ----
    spec("block crack overlay", "start/continue mining", LevelEvent,
        packet::LEVEL_EVENT, level_event::START_BLOCK_CRACKING, 0, Nearby,
        "", "", Wired, "3600 start / 3602 speed / 3601 stop all broadcast"),
    spec("block punch chips", "mining, every 5t", LevelEvent,
        packet::LEVEL_EVENT, level_event::PARTICLES_CRACK_BLOCK, 0, Nearby,
        "", "", Wired,
        "2014 with runtime|face<<24 packing + LevelSoundEvent HIT (extra=runtime, PocketMine BlockPunchSound) + swing every 5t; breaker included"),
    spec("block destroy burst", "block broken", LevelEvent, packet::LEVEL_EVENT,
        level_event::PARTICLES_DESTROY_BLOCK, 0, Nearby,
        "block break sound (client)", "", Wired, "2001 data=runtime id"),
    spec("block place", "place block", BlockState, packet::UPDATE_BLOCK, 0, 0,
        Nearby, "", "", Wired,
        "UpdateBlock + LevelSoundEvent PLACE (extra=placed runtime, PocketMine BlockPlaceSound) to dimension incl. placer; phone-verify no double sound for placer"),
    spec("door/trapdoor/gate toggle", "use or redstone", BlockState,
        packet::UPDATE_BLOCK, 0, 0, Nearby, sound::DOOR_OPEN, "", Partial,
        "hand use PlaySound wired; redstone/engine open_bit flips now emit DoorToggle cue via send_door_toggles (dedupe two-high doors, hand use excluded); phone-verify redstone door/trapdoor/gate sound once per flip"),
    spec("lever/button/plate click", "use/step", LevelEvent, packet::LEVEL_EVENT,
        level_event::SOUND_CLICK, 0, Nearby, "", "", Partial,
        "lever (pitch 0.8/0.6) + button random.click PlaySound broadcast wired; pressure-plate step/release click missing; do NOT also send plan_cues LeverClick LevelEvent 1000 on lever/button (double-play)"),
    spec("note block", "use or redstone", BlockEvent, packet::BLOCK_EVENT,
        block_event::NOTE_BLOCK_PLAY, 0, Nearby, sound::NOTE,
        particle::NOTE, Partial, "hand use + redstone both route redstone.note_click -> BlockEffect::NotePlay, but server plays note.harp only (instrument discarded), no BlockEvent 0 / note particle; plan_cues NoteBlock hook pending"),
    spec("jukebox disc", "insert disc", LevelEvent, packet::LEVEL_EVENT,
        level_event::SOUND_PLAY_RECORDING, 0, Nearby, "", particle::NOTE,
        Missing, "LevelEvent 1006 data=disc never sent"),
    spec("dispenser/dropper fire", "redstone pulse", LevelEvent,
        packet::LEVEL_EVENT, level_event::SOUND_LAUNCH, 0, Nearby, "",
        "smoke 2000", Wired, "send_cues(DispenserFire) in dispense_from: LevelEvent 1002 launch + 2000 smoke"),
    // ---- block entities ----
    spec("chest lid open/close", "open/close chest window", BlockEvent,
        packet::BLOCK_EVENT, block_event::CONTAINER_VIEWERS, 0, Nearby,
        velors_gameplay::storage::CHEST_OPEN, "", Wired,
        "BlockEvent viewer count + sound on open/close for both double-chest halves; 20t heartbeat resends both halves deduped (anim18 landed); phone unverified"),
    spec("ender chest lid", "open/close ender chest", BlockEvent,
        packet::BLOCK_EVENT, block_event::CONTAINER_VIEWERS, 0, Nearby,
        velors_gameplay::storage::ENDER_CHEST_OPEN, particle::PORTAL, Wired, "broadcast_container_lid + 20t heartbeat (single block, no partner half); portal particles are client-derived, not sent; phone unverified"),
    spec("trapped chest lid", "open/close trapped chest", BlockEvent,
        packet::BLOCK_EVENT, block_event::CONTAINER_VIEWERS, 0, Nearby,
        velors_gameplay::storage::CHEST_OPEN, "", Wired, "lid+sound+redstone viewer signal on open/close; 20t heartbeat resends both double-chest halves deduped (anim18 landed); phone unverified"),
    spec("shulker box lid", "open/close shulker box", BlockEvent,
        packet::BLOCK_EVENT, block_event::CONTAINER_VIEWERS, 0, Nearby,
        sound::SHULKER_BOX_OPEN, "", Wired, "BlockEvent lid + heartbeat wired; server plays random.shulkerboxopen/closed via sound::SHULKER_BOX_OPEN/CLOSE (anim18 landed); phone unverified"),
    spec("barrel open/close", "open/close barrel", DedicatedPacket,
        packet::PLAY_SOUND, 0, 0, Nearby, sound::BARREL_OPEN, "", Missing,
        "barrel lid is block-state driven; at minimum broadcast open/close sound"),
    spec("bell ring swing", "hit/use bell or raid", BlockEvent,
        packet::BLOCK_EVENT, block_event::BELL_RING, duration::BELL_SWING,
        Nearby, sound::BELL_HIT, "", Partial,
        "BlockEvent + block.bell.hit on hand-use wave1; direction always 0, raid ring pending"),
    spec("piston extend/retract", "redstone power change", BlockEvent,
        packet::BLOCK_EVENT, block_event::PISTON_EXTEND, duration::PISTON_MOVE,
        Nearby, sound::PISTON_EXTEND, "", Missing,
        "blocks teleport via UpdateBlock; no piston BE/head animation or sound"),
    spec("furnace/brewing progress", "container open", DedicatedPacket,
        0x33, 0, 0, SelfOnly, "", "", Wired,
        "ContainerSetData progress bars already synced"),
    spec("enchanting table book", "player near table", ClientDerived, 0, 0, 0,
        Nearby, "", particle::ENCHANT, ClientDriven,
        "client animates from block + glyph particles if sent"),
    spec("beacon beam", "beacon active", BlockState, packet::UPDATE_BLOCK, 0, 0,
        Nearby, "", "", ClientDriven, "client renders beam from BE data"),
    spec("conduit activation", "conduit powered", BlockState,
        packet::UPDATE_BLOCK, 0, 0, Nearby, "", particle::BUBBLE, Partial,
        "tick_conduits grants Conduit Power effect only; no conduit BlockActorData/state sync or activation cue sent, client eye/beam state unverified"),
    // ---- TNT / explosions / fire ----
    spec("TNT prime + flash + pulse", "ignite TNT block", PoseFlag,
        packet::SET_ACTOR_DATA, flag::IGNITED as i64, duration::TNT_FUSE,
        Nearby, sound::FUSE, particle::SMOKE, Partial,
        "primed-TNT actor + IGNITED flag + scale pulse in mob metadata wired; random.fuse hiss at prime (entities TNT_PRIME_SOUND) + chain fuse phone-verify pending"),
    spec("TNT minecart prime", "ignite TNT minecart", ActorEvent,
        packet::ACTOR_EVENT, actor_event::MINECART_TNT_PRIME_FUSE as i64,
        duration::TNT_FUSE, Nearby, sound::FUSE, "", Missing,
        "no cart fuse state exists: Mob.fuse set only for short==tnt, tick_one_mob early-returns vehicles, IGNITED/FUSE_LENGTH metadata short==tnt only; activator_rail_action zero production callers, tick_vehicles never checks activator rails — build order in TNT_MINECART_PRIME_BLOCKER, cue is ActorEvent 31 + LevelEvent SOUND_FUSE via emit::tnt_minecart_prime_edge"),
    spec("creeper swell/flash", "creeper fuse", PoseFlag,
        packet::SET_ACTOR_DATA, flag::IGNITED as i64, duration::CREEPER_SWELL,
        Nearby, sound::FUSE, "", Partial,
        "ActorEvent 32 prime + IGNITED flag in mob metadata while fuse>0; POWERED flag 9 when charged; swell keys 19-21 not in mob metadata encoder — phone-verify swell scale"),
    spec("explosion burst", "TNT/creeper/bed explosion", LevelEvent,
        packet::LEVEL_EVENT, level_event::PARTICLES_EXPLOSION, 0, Nearby,
        sound::EXPLODE, particle::EXPLOSION, Partial,
        "entities::explode emits random.explode Sound + minecraft:explosion_particle Particle (forwarded by server apply_entity_event); no LevelEvent explosion form; bed/anchor explosion paths bypassing explode unverified"),
    spec("on-fire flames", "entity burning", PoseFlag, packet::SET_ACTOR_DATA,
        flag::ON_FIRE as i64, 0, SeersAndSelf, "", "", Partial,
        "ON_FIRE flag 0 wired both: player broadcast_fire_state on ignite/extinguish, mob metadata flags when fire_ticks>0; phone-verify mob flames"),
    spec("firework launch/blast", "use firework / dispenser", ActorEvent,
        packet::ACTOR_EVENT, actor_event::FIREWORK_PARTICLES as i64, 0, Nearby,
        sound::FIREWORK_LAUNCH, "", Partial, "launch cue + elytra boost wired; blast LANDED: entities EntityEvent::FireworkBlast at lifetime expiry + angled hit and server attached-rocket expiry both send_cues FireworkBlast (ActorEvent 25 + blast sound); phone-verify pending, FIREWORK_BLAST_EMIT_BLOCKER"),
    // ---- totem / sleep / swim / glide / movement poses ----
    spec("totem of undying pop", "lethal damage with totem", ActorEvent,
        packet::ACTOR_EVENT, actor_event::CONSUME_TOTEM as i64,
        duration::TOTEM_ANIM, SeersAndSelf, sound::TOTEM, particle::TOTEM,
        Partial,
        "ActorEvent 65 + LevelEvent 1052 broadcast dimension-wide (seers+self) on totem rescue; phone-verify pop seen by other client"),
    spec("sleep pose", "enter bed at night", PoseFlag, packet::SET_ACTOR_DATA,
        flag::SLEEPING as i64, duration::SLEEP_FADE, SeersAndSelf, "", "",
        Partial,
        "SLEEPING 76 + BED_POSITION key 28 wired wave1; phone unverified"),
    spec("wake up", "leave bed / damage / morning", Animate, packet::ANIMATE,
        animate_action::STOP_SLEEP, 0, SeersAndSelf, "", "", Partial,
        "morning wake already broadcasts Animate 3 + pose in server sleep-skip; damage wake (damage_player_from player.wake_up) sends nothing — that half owed"),
    spec("swim pose", "sprint-swim in water", PoseFlag, packet::SET_ACTOR_DATA,
        flag::SWIMMING as i64, 0, SeersAndSelf, sound::SWIM,
        particle::BUBBLE, Partial,
        "SWIMMING 57 metadata wired wave1; ActorEvent 70 sent in auth path; phone unverified"),
    spec("crawl pose", "crawl in 1-block gap", PoseFlag, packet::SET_ACTOR_DATA,
        flag::CRAWLING as i64, 0, SeersAndSelf, "", "", Partial,
        "CRAWLING 114 metadata wired wave1; auth trigger verify on phone"),
    spec("elytra glide pose", "jump airborne with elytra", PoseFlag,
        packet::SET_ACTOR_DATA, flag::GLIDING as i64, 0, SeersAndSelf, "", "",
        Partial,
        "GLIDING 32 metadata wired wave1; phone unverified"),
    spec("sneak pose", "sneak input", PoseFlag, packet::SET_ACTOR_DATA,
        flag::SNEAKING as i64, 0, SeersAndSelf, "", "", Wired,
        "flag 1 in entity metadata; SetActorData to seers on auth-input change (self predicted)"),
    spec("sprint pose/FOV", "sprint input", PoseFlag, packet::SET_ACTOR_DATA,
        flag::SPRINTING as i64, 0, SeersAndSelf, "", "", Wired,
        "flag 3 metadata to seers on auth change + movement attributes to self (FOV); self pose predicted"),
    spec("riding pose", "mount boat/horse/minecart", DedicatedPacket,
        packet::SET_ACTOR_LINK, 0, 0, SeersAndSelf, "", "", Partial,
        "SetActorLink sent on mount; RIDING flag 2 set by player sync_state but mount sends no metadata/pose broadcast (audit R7), seat offset for other viewers phone-verify pending"),
    spec("boat rowing", "row boat", Animate, packet::ANIMATE,
        animate_action::ROW_RIGHT, 0, SeersNotSelf, "", "", Partial,
        "animate builder supports 128/129+rowing float, but no auth-input rowing relay in server.rs (plugin play_animation row_left/row_right only)"),
    spec("jump", "mob/player jumps", ActorEvent, packet::ACTOR_EVENT,
        actor_event::JUMP as i64, 0, SeersAndSelf, "", "", ClientDriven,
        "movement sync covers players; mobs may need ActorEvent 1"),
    // ---- fishing ----
    spec("fishing cast", "use rod (cast)", Animate, packet::ANIMATE,
        animate_action::SWING_ARM, duration::SWING, SeersNotSelf,
        sound::FISHING_CAST, "", Partial,
        "fishing_hook projectile spawns on cast; no cast swing_arm / fishing cast sound in the fishing_rod use arm"),
    spec("fishing bobber bubbles", "fish approaches hook", ActorEvent,
        packet::ACTOR_EVENT, actor_event::FISH_HOOK_BUBBLE as i64, 0,
        SeersAndSelf, "", particle::BUBBLE, Missing,
        "ActorEvents 11/14/13 never sent; approach+bite invisible until reel (edge constructors ready, forwarding owed -- FISHING_APPROACH_EMIT_BLOCKER / FISHING_BITE_EMIT_BLOCKER)"),
    spec("fishing reel/catch", "use rod (reel)", DedicatedPacket,
        packet::REMOVE_ACTOR, 0, 0, Nearby, sound::FISHING_REEL,
        particle::SPLASH, Partial, "reel_fishing removes hook + grants loot; no splash particle / reel sound, loot does not fly to player"),
    // ---- items / XP / misc one-shots ----
    spec("item pickup fly-to-player", "walk over item", DedicatedPacket,
        packet::TAKE_ITEM_ACTOR, 0, duration::ITEM_PICKUP_FLY, SeersAndSelf,
        sound::POP, "", Partial, "TakeItemActor broadcast dimension-wide before RemoveActor on full pickup (partial pickup resends AddItemActor); player-pickup random.pop missing (mob pickup pop exists in entities)"),
    spec("XP orb pickup", "orb reaches player", LevelEvent, packet::LEVEL_EVENT,
        level_event::SOUND_XP_ORB_PICKUP, 0, SelfOnly, "", "", Missing,
        "LevelEvent 1051"),
    spec("level up", "XP level increases", ActorEvent, packet::ACTOR_EVENT,
        actor_event::PLAYER_ADD_XP_LEVELS as i64, 0, SeersAndSelf,
        sound::LEVEL_UP, "", Missing, "ActorEvent 34"),
    spec("respawn appear", "respawn completes", ActorEvent, packet::ACTOR_EVENT,
        actor_event::RESPAWN as i64, 0, SeersAndSelf, "", "", Missing,
        "ActorEvent 18 to seers"),
    spec("teleport particles", "ender pearl / chorus / enderman", LevelEvent,
        packet::LEVEL_EVENT, level_event::PARTICLES_TELEPORT, 0, Nearby,
        sound::TELEPORT, particle::TELEPORT, Partial,
        "no LevelEvent 2013 / teleport sound at either end of ender-pearl or chorus teleport; only damage/movement sync"),
    spec("potion splash burst", "splash potion lands", LevelEvent,
        packet::LEVEL_EVENT, level_event::PARTICLES_POTION_SPLASH, 0, Nearby,
        "", "", Partial, "both entities land arms (splash + lingering) apply effects/cloud but push basic_smoke Particle, never LevelEvent 2002 data=aux; thrown stack meta is discarded at throw, Projectile carries effect only and potion_aux_value collapses long/strong + zeroes turtle/wind/weaving/oozing/infested -- POTION_SPLASH_EMIT_BLOCKER"),
    spec("bonemeal sparkle", "bonemeal success", LevelEvent, packet::LEVEL_EVENT,
        level_event::PARTICLE_CROP_GROWTH, 0, Nearby, "", "", Wired,
        "server bonemeal arm broadcasts LevelEvent 2005 on Spend (outcome.particles) and on the water-plant fallback; do NOT also send plan_cues Bonemeal (double sparkle); phone unverified"),
    spec("tame hearts/smoke", "tame attempt", ActorEvent, packet::ACTOR_EVENT,
        actor_event::TAME_SUCCESS as i64, 0, SeersAndSelf, "",
        particle::HEART, Partial, "two entities attempt sites (wolf/cat/parrot feed, horse-family breaking) set owner but emit WRONG ActorEvent 21 on success and basic_smoke (feed) / nothing (horse) on fail; ActorEvent 6 fail / 7 success never emitted -- TAME_EMIT_BLOCKER"),
    spec("breed love hearts", "feed two animals", ActorEvent,
        packet::ACTOR_EVENT, actor_event::LOVE_PARTICLES as i64, 0,
        SeersAndSelf, "", particle::HEART, Partial,
        "ActorEvent 21 LOVE_PARTICLES emitted on breed/feed paths + IN_LOVE flag 7 in mob metadata; phone-verify hearts (catalog event_id corrected 26 -> 21, the emitted id)"),
    spec("sheep graze", "sheep eats grass", ActorEvent, packet::ACTOR_EVENT,
        actor_event::EAT_GRASS as i64, 40, SeersAndSelf, "", "", Partial,
        "ActorEvent 10 emitted by sheep graze goal (two entities sites) + MobMetadataDirty; phone-verify head-down graze"),
    spec("wolf shake water", "wet wolf shakes", ActorEvent, packet::ACTOR_EVENT,
        actor_event::SHAKE_WET as i64, 0, SeersAndSelf, "", particle::SPLASH,
        Missing, "ActorEvent 8 / 79 stop"),
    spec("villager angry/happy/trade", "hit/feed/trade villager", ActorEvent,
        packet::ACTOR_EVENT, actor_event::VILLAGER_ANGRY as i64, 0,
        SeersAndSelf, "", particle::ANGRY_VILLAGER, Partial,
        "ActorEvent 62 complete-trade emitted (entities trade path) and 23 happy wired via VillagerMood{happy:true} send_cues on trade (phone-verify); 22 angry never emitted"),
    spec("witch drink/throw potion", "witch AI", ActorEvent,
        packet::ACTOR_EVENT, actor_event::WITCH_DRINK_POTION as i64, 0,
        SeersAndSelf, "", "", Partial, "ActorEvent 29 drink + 30 throw emitted in witch AI (entities); phone-verify"),
    spec("guardian beam/attack", "guardian targets", ActorEvent,
        packet::ACTOR_EVENT, actor_event::GUARDIAN_ATTACK as i64, 0,
        SeersAndSelf, "", "", Partial,
        "beam target now written via apply_actor_eid_entries TARGET_EID key 6 (guardian/elder/shulker gated, -1 none; point-blank drop pushes MobMetadataDirty); ActorEvent 28 guardian attack never emitted and no metadata resend on beam-start edge — GUARDIAN_ATTACK_EMIT_BLOCKER"),
    spec("ravager roar", "ravager hurt / blocked attack", LevelEvent,
        packet::LEVEL_EVENT, level_event::PARTICLES_KNOCKBACK_ROAR, 0,
        Nearby, "mob.ravager.roar", "knockback roar particles", Partial,
        "both entities roar sites still emit sound + WRONG ActorEvent 62; server apply_entity_event intercepts ravager+62 -> RavagerRoar LevelEvent 2022, same-tick deduped, villager 62 untouched; STUNNED 83 / ROARING 84 now encoded in entities mob metadata key 92 (ravager-only; warden SONIC_BOOM 107 / piglin ADMIRING 94 still 0); owed: double roar sound if both edges fire one tick (entities), phone-verify pose + roar"),
    spec("elder guardian curse ghost", "elder guardian pulse", ActorEvent,
        packet::ACTOR_EVENT, actor_event::ELDER_GUARDIAN_CURSE as i64, 0,
        SelfOnly, "", "", Partial, "LANDED: entities ActorEvent 35 on each cursed player id -> server resolves player, same-tick dedupe per player, emit::elder_guardian_curse SelfOnly (35 + curse sound); dead elder-64 intercept deleted, generic mining_fatigue never ghosts; see ELDER_CURSE_PHONE_VERIFY; phone-verify"),
    spec("iron golem flower offer", "golem near villager", ActorEvent,
        packet::ACTOR_EVENT, actor_event::IRON_GOLEM_OFFER_FLOWER as i64, 0,
        SeersAndSelf, "", "", Missing, "19 offer / 20 withdraw"),
    spec("squid ink cloud", "squid hurt", ActorEvent, packet::ACTOR_EVENT,
        actor_event::SQUID_INK_CLOUD as i64, 0, SeersAndSelf, "", "",
        Partial, "hurt squid/glow_squid already emits minecraft:ink_particle / glow_ink_particle (mob_passive squid_ink facade, count 30 collapsed to one Particle event) + jet escape; owed: ActorEvent 15 ink cloud replacing that particle event"),
    spec("silverfish spawn wiggle", "silverfish exits block", ActorEvent,
        packet::ACTOR_EVENT, actor_event::SILVERFISH_SPAWN as i64, 0,
        SeersAndSelf, "", "", Missing, "ActorEvent 27"),
    spec("ender dragon death sequence", "dragon killed", ActorEvent,
        packet::ACTOR_EVENT, actor_event::ENDER_DRAGON_DEATH as i64, 200,
        Nearby, "", particle::EXPLOSION, Missing,
        "37 + beams/explosions over ~10s"),
    spec("wither spawn charge", "wither summoned", PoseFlag,
        packet::SET_ACTOR_DATA, flag::CHARGED as i64, 220, Nearby, "", "",
        Partial, "no invulnerable-ticks meta key 48 / CHARGED flag / scale-growth sync in mob metadata encoder for wither spawn charge"),
    spec("warden sonic boom", "warden ranged attack", PoseFlag,
        packet::SET_ACTOR_DATA, flag::SONIC_BOOM as i64, 0, Nearby, "",
        particle::SONIC_BOOM, Partial, "entities warden arm already emits sonic_boom sound_event + a minecraft:sonic_explosion beam line (warden_sonic_particles) + instant damage, cooldown 100 collapsing 60t charge + 40t cooldown; owed: charge state + SONIC_BOOM flag 107 in mob metadata key 92 (ravager-only today, warden encodes 0); cue now carries target eye and forms sound + same beam line, must REPLACE both emits, never stack -- WARDEN_SONIC_BOOM_EMIT_BLOCKER"),
    spec("piglin admire gold", "piglin picks up gold", PoseFlag,
        packet::SET_ACTOR_DATA, flag::ADMIRING as i64, 0, SeersAndSelf, "",
        "", Missing, "ADMIRING flag in PoseState (wave2-C); piglin AI hook pending"),
    spec("armor equip/swap", "equip armor by use/inventory", DedicatedPacket,
        packet::MOB_ARMOR_EQUIPMENT, 0, 0, SeersAndSelf, "", "", Partial,
        "broadcast_armor_equipment sends MobArmorEquipment to seers on armor change (direct packet, bypasses send_cues; phone-verify); mob spawn also sends it"),
    spec("held item change", "hotbar scroll", DedicatedPacket,
        packet::MOB_EQUIPMENT, 0, 0, SeersNotSelf, "", "", Partial,
        "set_selected_slot + sync_inventory broadcast MobEquipment to others (exclude self); inventory-window equip/swap paths phone-verify pending"),
    spec("emote", "emote wheel", DedicatedPacket, packet::EMOTE, 0, 0,
        SeersAndSelf, "", "", Missing, "handler LANDED: PK_EMOTE validates sender runtime + id (non-empty, <=128) + length cap, relays packets::emote_packet dimension-wide minus sender (not seers); owed EmoteList 0x98 sync + phone-verify (menu may not open without it); status held Missing, no flip without EXBY phone test; CueTrigger::Emote stays planner-only, do not relay twice"),
    // BH-lane17 rows (plan_cues triggers exist; server emit
    // sites are the integrator hook in PARALLEL_NOTES BH-lane17).
    spec("water splash", "entity enters water fast", DedicatedPacket,
        packet::LEVEL_SOUND_EVENT, sound_event::SPLASH as i64, 0,
        Nearby, "random.splash", "splash particles (client)", Partial,
        "air->water edge broadcasts Velors doWaterSplashEffect PlaySound + particles directly (DirectPacketBypass; CueTrigger::WaterSplash planner cue must not stack); phone-verify pending"),
    spec("fall land", "entity lands from a fall", ActorEvent,
        packet::ACTOR_EVENT, actor_event::FALL as i64, 0,
        SeersAndSelf, "step sound (client)", "land particles (client)",
        Partial, "CueTrigger::FallLand; emit on grounded transition after fall"),
];

/// CueTriggers with a real server.rs `send_cues` call
/// site (re-grepped 2026-12-18: 53
/// `self.send_cues(` sites in server.rs, Jukebox
/// x4, was 48; 0 in
/// entities.rs, 40 distinct triggers; one site
/// selects BowShoot/CrossbowShoot, emit:: args feed
/// goat_horn_variant / milk_complete / shield_blocked
/// / door_toggle_edge / elder_guardian_curse, and one
/// shared site feeds ravager_roar / mob_melee_swing
/// from the apply_entity_event ActorEvent intercept).
/// Sorted. Every other CueTrigger is planner-only: its
/// packets build and unit-test, but no gameplay path
/// sends them, so no CATALOG row may claim Wired on
/// the strength of `plan_cues` alone — and membership
/// here is emit wiring, not phone verification. Update
/// this list in the same change that adds a
/// `send_cues` call.
pub const WIRED_CUE_TRIGGERS: &[&str] = &[
    "Barrel", "BellRing", "BoatRow", "BowShoot",
    "ConduitPulse", "Crit", "CrossbowCharged",
    "CrossbowShoot", "CrossbowStage", "DispenserFire",
    "DoorToggle", "ElderGuardianCurse", "FallLand",
    "FireworkBlast", "FireworkLaunch",
    "FishingCast",
    "FishingReel", "GoatHornVariant", "ItemPickupPop",
    "Jukebox", "LevelUp", "MilkComplete",
    "MobMeleeSwing", "NoteBlock",
    "Piston", "PressurePlateClick", "RavagerRoar",
    "RespawnAppear", "RiptideSpin", "ShieldBlocked",
    "ShieldDisabled", "Teleport",
    "TridentThrow", "UseComplete", "UseStart",
    "UseStop", "UseTick", "VillagerMood", "WakeUp",
    "XpOrbPickup",
];

/// Why a CueTrigger is (not) emitted today. The three
/// trigger tables partition all 73 CueTrigger
/// variants exactly: [`WIRED_CUE_TRIGGERS`] (40) +
/// [`SERVER_READY_EMIT_SITES`] (6) +
/// [`PLANNER_ONLY_TRIGGERS`] (27). Only
/// `SendCuesWired` may be reported as send_cues
/// wiring; `DirectPacketBypass` packets really are
/// sent today but through their own packet path, so
/// sending the planner cue too would double-play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmitClass {
    /// Real server.rs `send_cues` call site.
    SendCuesWired,
    /// Typed `emit::` constructor ready, site owed
    /// ([`SERVER_READY_EMIT_SITES`]).
    ServerReadyOwed,
    /// Packet sent today bypassing `send_cues`;
    /// planner cue must REPLACE it, never stack.
    DirectPacketBypass,
    /// Replaced by the kind-tagged UseStart/UseTick/
    /// UseComplete cues; do not send separately.
    SupersededPlanner,
    /// Exact owed site in [`EVENT_WIRING`]; typed
    /// constructor in [`EVENT_READY_EMIT_SITES`].
    EventWiringOwed,
    /// Pose-flag state, zero cues by design; edge
    /// constructor in [`CONDITIONAL_READY_EMIT_SITES`].
    PoseOnlyZeroCue,
    /// Send only if phone test proves the client
    /// does not already cover it; guarded constructor
    /// in [`CONDITIONAL_READY_EMIT_SITES`].
    FallbackOnly,
    /// Movement sync covers players; mob half has a
    /// guarded constructor in
    /// [`CONDITIONAL_READY_EMIT_SITES`].
    ClientDrivenPlanner,
}

/// The 27 CueTriggers with no `send_cues` site and no
/// [`SERVER_READY_EMIT_SITES`] row, classified honestly
/// (the 9 event-owed + 3 conditional rows do have
/// typed `emit::` constructors in their own ready
/// tables; a constructor is API preparation, not
/// wiring; the 10 bypass + 5 superseded rows
/// deliberately have none — double-play trap),
/// (BH lane 2026-12-16, server.rs/entities.rs/
/// block_tick.rs read-only re-grep). Membership here
/// is NOT wiring: bypass rows name the packet that
/// already goes out, owed rows name their checklist.
/// Sorted by class, then trigger name.
pub const PLANNER_ONLY_TRIGGERS: &[(&str, EmitClass, &str)] = &[
    // DirectPacketBypass (10): sent today, other path.
    ("BlockDestroy", EmitClass::DirectPacketBypass,
     "server break path broadcasts LevelEvent 2001 \
      (LEVEL_EVENT_PARTICLE_DESTROY) data=runtime id"),
    ("Bonemeal", EmitClass::DirectPacketBypass,
     "LevelEvent 2005 broadcast on both server \
      bonemeal paths; row Wired, never send cue too"),
    ("Emote", EmitClass::DirectPacketBypass,
     "PK_EMOTE relay via packets::emote_packet \
      dimension-wide minus sender (not seers); \
      EmoteList sync + phone-verify owed"),
    ("LeverClick", EmitClass::DirectPacketBypass,
     "lever/button random.click PlaySound broadcast; \
      LevelEvent 1000 cue would double-play"),
    ("PlayerDeath", EmitClass::DirectPacketBypass,
     "ActorEvent 3 broadcast exclude=self on death; \
      RespawnAppear half is send_cues-wired"),
    ("PlayerHurt", EmitClass::DirectPacketBypass,
     "ActorEvent 2 broadcast when health dealt > 0 \
      and on absorption-only hits (landed); shield-\
      blocked hits send ShieldBlocked instead"),
    ("PlayerSwing", EmitClass::DirectPacketBypass,
     "Animate 1 via swing_arm exclude=swinger, incl. \
      PK_ANIMATE air-swing echo behind SwingGate; \
      never send_cues on top (double-swing)"),
    ("SwimStart", EmitClass::DirectPacketBypass,
     "ActorEvent 70 broadcast on auth-input swim \
      start edge, beside SWIMMING pose broadcast"),
    ("TotemPop", EmitClass::DirectPacketBypass,
     "ActorEvent 65 + LevelEvent 1052 broadcast \
      dimension-wide on totem save"),
    ("WaterSplash", EmitClass::DirectPacketBypass,
     "auth-input air->water edge broadcasts the \
      Velors doWaterSplashEffect PlaySound + \
      bubble/splash particles directly; the \
      LevelSoundEvent cue would double-play"),
    // SupersededPlanner (5): Use* cues own these.
    ("Burp", EmitClass::SupersededPlanner,
     "UseComplete carries the burp; do not also send"),
    ("DrinkTick", EmitClass::SupersededPlanner,
     "UseTick{kind:Drink} owns the drink loop"),
    ("EatStart", EmitClass::SupersededPlanner,
     "UseStart{kind:Eat} owns ActorEvent 57 + pose"),
    ("EatTick", EmitClass::SupersededPlanner,
     "UseTick{kind:Eat} owns the eat loop"),
    ("MilkDrink", EmitClass::SupersededPlanner,
     "MilkComplete (ActorEvent 78) landed in the \
      milk branch; do not also send this"),
    // EventWiringOwed (9): EVENT_WIRING checklist.
    ("ArrowShake", EmitClass::EventWiringOwed,
     "no lodged-arrow state exists (mob hit removes \
      the arrow); build it, then ActorEvent 39 only \
      on lodged-count increase via edge-guarded \
      emit::arrow_shake_edge -- entities ActorEvent \
      push beside MobDamage, never send_cues stacked \
      beside it (mob is in seen_mobs)"),
    ("DeathSmoke", EmitClass::EventWiringOwed,
     "corpse-expiry poof is basic_smoke_particle, \
      not ActorEvent 61; replace it in tick_corpse \
      only on the non-instant death_ticks crossing \
      via edge-guarded emit::death_smoke_edge, \
      pushed as entities ActorEvent 61 BEFORE \
      RemoveMob (mob is in seen_mobs until then), \
      never send_cues stacked beside it; \
      far-partition tick_death_timers has no \
      server caller yet"),
    ("DragonDeath", EmitClass::EventWiringOwed,
     "kill_mob dragon arm sends generic ActorEvent \
      3 only; ActorEvent 37 sequence owed"),
    ("FishingBite", EmitClass::EventWiringOwed,
     "ActorEvent 13 on hook runtime at the \
      catch_tick crossing only (edge-guarded \
      emit::fishing_bite_edge; catch_tick is a \
      never-cleared level, plain form spams); \
      forward to send_cues, never ActorEvent \
      forwarding (hook not in seen_mobs)"),
    ("FishingBubble", EmitClass::EventWiringOwed,
     "ActorEvent 11 only on crossing into the \
      bubble phase window before catch_tick \
      (edge-guarded emit::fishing_bubble_edge; \
      no approach state exists, plain form \
      spams); forward to send_cues, never \
      ActorEvent forwarding (hook not in \
      seen_mobs)"),
    ("FishingTease", EmitClass::EventWiringOwed,
     "ActorEvent 14 only on crossing into the \
      tease phase window before catch_tick \
      (edge-guarded emit::fishing_tease_edge; \
      same no-approach-state / seen_mobs traps \
      as FishingBubble)"),
    ("GolemFlower", EmitClass::EventWiringOwed,
     "no offer-flower goal exists; build goal, then \
      ActorEvent 19/20"),
    ("SilverfishSpawn", EmitClass::EventWiringOwed,
     "ActorEvent 27 on hurt-summoned silverfish; \
      infested-block exit does not exist yet"),
    ("WolfShake", EmitClass::EventWiringOwed,
     "no wet/shake goal exists; build it, then \
      ActorEvent 8 start / 79 stop"),
    // PoseOnlyZeroCue (1).
    ("PiglinAdmire", EmitClass::PoseOnlyZeroCue,
     "zero cues by design; ADMIRING flag blocked on \
      mob metadata key 92 (hard-coded 0 today)"),
    // FallbackOnly (1).
    ("BlockPlace", EmitClass::FallbackOnly,
     "send SeersNotSelf only if 2-client phone test \
      proves non-placers hear no place sound"),
    // ClientDrivenPlanner (1).
    ("Jump", EmitClass::ClientDrivenPlanner,
     "movement sync covers players; mobs may need \
      ActorEvent 1, unproven"),
];

/// Resolve a trigger name (as returned by
/// [`cue_trigger_name`]) to its emit class, or
/// `None` for a name no CueTrigger variant has.
pub fn emit_class(trigger: &str) -> Option<EmitClass> {
    // WIRED_CUE_TRIGGERS is documented sorted (and a
    // test pins strict sortedness), so membership is
    // a binary search instead of a 40-entry linear
    // scan on every classification; the verdict is
    // identical for every name, wired or not.
    if WIRED_CUE_TRIGGERS.binary_search(&trigger).is_ok() {
        return Some(EmitClass::SendCuesWired);
    }
    if SERVER_READY_EMIT_SITES
        .iter()
        .any(|site| site.trigger == trigger)
    {
        return Some(EmitClass::ServerReadyOwed);
    }
    PLANNER_ONLY_TRIGGERS
        .iter()
        .find(|(name, _, _)| *name == trigger)
        .map(|(_, class, _)| *class)
}

/// Honest emit-catalog counts:
/// (send_cues-wired, server-ready owed,
/// planner-only) trigger counts. Their sum is the
/// CueTrigger variant count (73 today); none of
/// these numbers is a CATALOG row count.
pub fn emit_catalog_counts() -> (usize, usize, usize) {
    (
        WIRED_CUE_TRIGGERS.len(),
        SERVER_READY_EMIT_SITES.len(),
        PLANNER_ONLY_TRIGGERS.len(),
    )
}

/// Exact wired-row set today (sorted, 19 rows): every
/// CATALOG row whose packet is actually sent on a real
/// gameplay path, audited against server.rs send sites
/// (send_cues triggers are the 40 in
/// [`WIRED_CUE_TRIGGERS`]; newly landed triggers do
/// not flip rows here until phone-verified). Asserted in
/// `catalog_is_complete_and_consistent`.
pub const EXPECTED_WIRED_NOW: &[&str] = &[
    "block crack overlay",
    "block destroy burst",
    "block punch chips",
    "bonemeal sparkle",
    "bow shoot",
    "chest lid open/close",
    "complete using item",
    "crossbow shoot",
    "dispenser/dropper fire",
    "ender chest lid",
    "furnace/brewing progress",
    "mob death fall-over",
    "mob hurt flash",
    "player hurt flash",
    "shulker box lid",
    "sneak pose",
    "sprint pose/FOV",
    "swing arm (attack/mine/place/interact)",
    "trapped chest lid",
];

/// TODO(anim18) catalog flip still pending: (CATALOG row,
/// exact server condition). Five of the original six rows
/// flipped 2026-12-15 after re-grep proved their server
/// conditions landed (see module docs). Do NOT flip the
/// remaining row until its condition has landed in
/// server.rs and been re-grepped; then, in one change:
/// flip the row status + note, delete its TODO(anim18)
/// comment, move the row from this list into
/// [`EXPECTED_WIRED_NOW`] (keeping it sorted), and leave
/// [`EXPECTED_WIRED_AFTER_ANIM18`] untouched — it is the
/// fixed end-state (20 = 19 now + 1 pending).
pub const ANIM18_PENDING_FLIPS: &[(&str, &str)] = &[
    ("knockback motion",
     "mob knockback broadcasts SetActorMotion to seers \
      via KNOCKBACK_MOTION_FLIP_HOOK (knockback_player \
      already does; documented movement-sync reliance \
      alone does not flip)"),
];

/// Exact hook that flips the "knockback motion" row
/// Partial -> Wired (audited 2026-12-15 against
/// entities.rs/server.rs/packets.rs, read-only from this
/// lane; function names are the anchor). STATUS
/// 2026-12-15 re-audit: steps 1-4 below are now IN TREE
/// (entities.rs `MobMotion` variant + damage_mob/explode
/// emits with entities tests; server.rs
/// `apply_entity_event` MobMotion arm =
/// `broadcast_to_seers` + `set_actor_motion_packet`,
/// unthrottled, beside MobHurt). The row stays Partial
/// until step 5 phone-verify + step 6 flip are done by
/// the integrator — this lane must not flip it. Original
/// steps, in order:
pub const KNOCKBACK_MOTION_FLIP_HOOK: &[&str] = &[
    "1. entities.rs EntityEvent (~1050, beside MobHurt): add variant `MobMotion { id: i64, velocity: DVec3 }` = post-knockback ABSOLUTE velocity for the server to send as SetActorMotion. Do NOT extend MobHurt (exactly-once hurt + health-sync trigger; its count is asserted in entities tests) and do NOT reuse MobMoved (position-only, and server.rs throttles its arm to 2t/10t with jitter skips, which would drop/coalesce the impulse). apply_cross_mob_events matches with `_ => {}` so it needs no arm; server.rs apply_entity_event is exhaustive, so the compiler forces step 4.",
    "2. entities.rs damage_mob knockback block (~3648, `if let Some((kx, kz)) = knockback`, after the resistance scaling — iron_golem 0.6 else knockback_resistance — and after velocity[0] += / velocity[1] = max(vy ..) / velocity[2] +=): push exactly one `EntityEvent::MobMotion { id: e.runtime_id, velocity: e.velocity }`. Send the full post-resistance e.velocity, never the raw (kx, vy, kz): SetActorMotion is absolute, velorstal is += onto prior velocity, and vy is a max() floor. This one site covers every damage knockback: player melee (entities::player_attack_mob -> damage_mob Some((dx/norm*kb, dz/norm*kb))), projectile + mob-on-mob (EntityEvent::MobDamage -> apply_cross_mob_events in tick_mobs, or server.rs MobDamage arm -> damage_mob), and explosion damage (entities::explode -> damage_mob). Early returns above the block (dead, amount<=0, primed TNT, heart-linked creaking, breeze wind_charge, fire-immune, invulnerability-frames amount<=last_damage) mutate no velocity and must emit no MobMotion; knockback=None emits none.",
    "3. entities.rs explode bypasses (the only other `velocity +=` knockback sites in entities.rs — re-grep `velocity[` to confirm): wind-burst branch (power<0, ~4349, velocity += strength, vy=max(strength*0.7)) and primed-TNT explosion push (~4467, velocity += impact) each push the same MobMotion { id: e.runtime_id, velocity: e.velocity } after mutating, keeping their existing MobMoved. Without these the flip is incomplete: wind-charge/breeze and blast-pushed TNT would still be movement-sync only. Self-locomotion velocity writes (spider/fox leap, corpse settle, teleports) are not knockback and emit nothing.",
    "4. server.rs apply_entity_event, new arm beside MobHurt (~22157): `EntityEvent::MobMotion { id, velocity } => self.broadcast_to_seers(id, set_actor_motion_packet(id, (velocity[0] as f32, velocity[1] as f32, velocity[2] as f32)))`. broadcast_to_seers (~22530) already filters spawned && seen_mobs.contains(&id) — exactly the Seers audience; a mob has no self client, so no victim send. Do NOT copy knockback_player/SpawnMob's dimension-wide broadcast(None, Some(dim)) (sends to non-seers who never got AddActor) and do NOT throttle like MobMoved. Event order then gives seers MobHurt (ActorEvent 2 + attributes) then SetActorMotion in the same apply pass.",
    "5. Integrator tests to add with the hook (entities.rs/server.rs lanes, not this file): damage_mob with knockback=Some emits exactly one MobMotion carrying post-resistance velocity (iron_golem 0.6 and a knockback_resistance case), knockback=None and an invulnerability-frame early return emit none; explode wind-burst and primed-TNT push each emit one MobMotion; server arm sends 0x28 to a seer (seen_mobs contains id) and nothing to a non-seer. Then phone-verify: hit a mob with Knockback/sprint and watch it pop immediately, not slide on the next movement sync.",
    "6. Only after steps 1-4 land and are re-grepped, flip in this file in one change: catalog row Partial -> Wired + rewrite its note, delete the TODO(anim18) comment above it, remove the ANIM18_PENDING_FLIPS entry, insert \"knockback motion\" into EXPECTED_WIRED_NOW keeping it sorted (19 -> 20), leave EXPECTED_WIRED_AFTER_ANIM18 untouched, and update the hard-coded lengths asserted in catalog_is_complete_and_consistent (EXPECTED_WIRED_NOW 19) and anim18_flip_structure_ready (pending 1, after 20 = now + pending).",
];

/// Exact wired-row set once every ANIM18_PENDING_FLIPS row
/// has flipped (sorted, 20 rows = 19 EXPECTED_WIRED_NOW +
/// 1 pending). Fixed end-state: a partial flip moves a row
/// pending -> EXPECTED_WIRED_NOW and never edits this.
pub const EXPECTED_WIRED_AFTER_ANIM18: &[&str] = &[
    "block crack overlay",
    "block destroy burst",
    "block punch chips",
    "bonemeal sparkle",
    "bow shoot",
    "chest lid open/close",
    "complete using item",
    "crossbow shoot",
    "dispenser/dropper fire",
    "ender chest lid",
    "furnace/brewing progress",
    "knockback motion",
    "mob death fall-over",
    "mob hurt flash",
    "player hurt flash",
    "shulker box lid",
    "sneak pose",
    "sprint pose/FOV",
    "swing arm (attack/mine/place/interact)",
    "trapped chest lid",
];

/// Exact remaining hook / flip condition for EVERY
/// Partial CATALOG row (BH animations lane re-audit
/// 2026-12-15, server.rs/entities.rs/packets.rs read-only;
/// function names are the anchor, not line numbers).
/// One entry per Partial row, same order as CATALOG —
/// asserted in `partial_hooks_cover_every_partial_row`.
/// "phone-verify" = code path already sends the packet;
/// the row flips only after EXBY's phone test passes,
/// in the same change that updates EXPECTED_WIRED_NOW.
/// Anything else names the exact missing emit site.
/// Knockback is listed for coverage but its flip is
/// governed solely by KNOCKBACK_MOTION_FLIP_HOOK.
pub const PARTIAL_HOOKS: &[(&str, &str)] = &[
    ("eat food", "phone-verify: begin_use UseStart ActorEvent 57 + USING_ITEM, UseTick eat loop phased by use_tick_due from use start (first at start+4t, never finish tick), UseComplete; 2-client eat pose/crumbs/burp"),
    ("drink potion/milk/honey", "phone-verify: same UseStart/UseTick path as eat; milk finish sends MilkComplete (ActorEvent 78 SeersAndSelf + CompletedUsingItem self + burp) instead of UseComplete{Drink}"),
    ("using-item pose", "phone-verify: PoseState apply_use/clear_use flag broadcast on change (seers+self), never per tick"),
    ("bow draw", "phone-verify: USING_ITEM while bow_draw_tick set, draw stages 1/2/3 client-derived; no server draw sound in vanilla"),
    ("crossbow charge", "phone-verify: server charge tick sends CrossbowStage{stage:2} at crossbow_stage_transition_tick(2,total) (loading-middle; start/end wired, never double stage 3)"),
    ("crossbow loaded hold", "phone-verify: apply_use(CrossbowCharge,true) CrossbowHold + flag held until fire/slot change; loaded-arrow model"),
    ("shield raise/block", "phone-verify: BLOCKING 72 + USING_ITEM pose broadcast on raise/lower, main+offhand"),
    ("shield blocks hit", "phone-verify: emit::shield_blocked -> send_cues (ActorEvent 81 + shield LevelSoundEvent, SeersAndSelf) on fully-blocked hit, replacing the old self-only 81+sound; partial block still hurt-flashes; do not stack a second 81"),
    ("shield disabled (axe)", "phone-verify: server PvP axe-vs-raised-shield branch sends ShieldDisabled cue after finish_use(target); flag clear + cooldown wired"),
    ("trident charge/throw", "code: add held-charge state in server use_item_air trident arm (set bow_draw_tick-like tick + USING_ITEM pose via begin_use, clear on release/slot change); TridentThrow cue already wired"),
    ("spyglass", "phone-verify: UseStart/UseStop spyglass sounds + USING_ITEM pose; zoom is client-derived from flag+held item"),
    ("goat horn", "phone-verify: server goat_horn arm reads held stack.meta 0..=7, begin_use_cue skips variant-0 UseStart, emit::goat_horn_variant -> send_cues (first production emit:: caller); out-of-range meta falls back to begin_use variant 0; trap: pose is set before emit validation, so an emit None (bad runtime/pos/dim) then early-returns in begin_use and the toot is lost — validate before begin_use_cue if that edge is ever reachable"),
    ("brush", "phone-verify: UseStart brush + UseTick brush loop ~4t + pose via begin_use"),
    ("critical hit", "code: entities player_attack_mob critical branch only (server PvP crit already broadcasts Animate 4/5) emits Animate 4 on ATTACKER runtime to SeersAndSelf (plan_cues Crit{magic:false}); particle emitter already sent, keep both"),
    ("magic critical hit", "code: same entities player_attack_mob crit branch with enchanted weapon emits Animate 5 (plan_cues Crit{magic:true}); PvP half already wired, do not re-add"),
    ("mob melee swing", "phone-verify: entities melee ActorEvent 4 intercepted -> emit::mob_melee_swing send_cues once per strike, seers see swing, no double 4; code owed: audit ranged/special attack paths beyond that single site; never Animate 1 for mobs"),
    ("player death", "phone-verify: handle_respawn sends RespawnAppear ActorEvent 18 after Respawn packet; ActorEvent 3 death broadcast wired"),
    ("knockback motion", "HELD: KNOCKBACK_MOTION_FLIP_HOOK steps 1-4 in tree; flip only via its step 5 phone-verify + step 6 procedure, not in this lane"),
    ("block place", "phone-verify 2 clients: non-placer hears place sound from UpdateBlock alone (no place sound exists server-side today); if not, code: send_cues BlockPlace{sound} SeersNotSelf in server place path"),
    ("door/trapdoor/gate toggle", "phone-verify: redstone/engine open_bit flip sends DoorToggle sound once (send_door_toggles dedupes two-high), hand use not doubled; mob-driven flip if any path bypasses EngineWorld::set_block"),
    ("lever/button/plate click", "phone-verify: server plate tick edge-detects via plate_seen, PressurePlateClick{on} once per edge not per tick; lever/button wired"),
    ("note block", "phone-verify: BlockEffect::NotePlay maps instrument to representative block_below, sends NoteBlock{pitch,block_below} (sound+BlockEvent 0+particle)"),
    ("bell ring swing", "phone-verify hand bell (BellRing real bell_direction(dx,dz)); code owed: redstone bell Effect::Sound only, add BlockEvent swing without re-playing sound"),
    ("conduit activation", "phone-verify: tick_conduits BlockActorData + ConduitPulse{active} on activate/deactivate edges; effect grant wired"),
    ("TNT prime + flash + pulse", "phone-verify: prime hiss random.fuse, IGNITED white-flash, scale pulse, chain-prime fuse 10..29"),
    ("creeper swell/flash", "phone-verify swell scale/flash from IGNITED+ActorEvent 32; if scale static, code: add swell keys 19/20/21 to entities mob metadata encoder while fuse>0"),
    ("explosion burst", "phone-verify TNT/creeper/bed burst+boom; verified 2026-12-16 bed explosion routes through server explode -> entities::explode Sound+Particle emits, no bypass planner owed"),
    ("on-fire flames", "phone-verify: mob flames (metadata ON_FIRE) + player flames (broadcast_fire_state) ignite/extinguish transitions"),
    ("firework launch/blast", "phone-verify: lifetime-expiry + angled-hit + attached-elytra rockets blast exactly once (ActorEvent 25 + blast sound via send_cues FireworkBlast, before RemoveProjectile); dispenser launch cue; row Partial until phone pass"),
    ("totem of undying pop", "phone-verify 2 clients: other client sees ActorEvent 65 pop + LevelEvent 1052 (broadcast is dimension-wide)"),
    ("sleep pose", "phone-verify: SLEEPING 76 + BED_POSITION key 28 seen by other client, wake clears both (Animate 3 is wake-up row)"),
    ("wake up", "phone-verify: wake_player funnel sends WakeUp Animate 3 + cleared pose, morning and damage wake alike"),
    ("swim pose", "phone-verify: SWIMMING 57 pose + ActorEvent 70 swim start from auth-input path"),
    ("crawl pose", "phone-verify: CRAWLING 114 from auth-input crawl trigger in 1-block gap"),
    ("elytra glide pose", "phone-verify: GLIDING 32 on glide start/land pose broadcast"),
    ("riding pose", "phone-verify: mount_vehicle broadcasts pose (RIDING 2) beside SetActorLink; seat offset for viewers"),
    ("boat rowing", "phone-verify: auth-input boat steering sends BoatRow Animate 128/129 + rowing float SeersNotSelf"),
    ("fishing cast", "phone-verify: fishing_rod cast arm sends FishingCast (swing+sound)"),
    ("fishing reel/catch", "phone-verify: reel path sends FishingReel splash+sound at hook pos"),
    ("item pickup fly-to-player", "phone-verify: ItemPickupPop after TakeItemActor, before RemoveActor"),
    ("teleport particles", "phone-verify: ender-pearl Teleport cue at BOTH origin and destination; chorus path to verify"),
    ("potion splash burst", "code: POTION_SPLASH_EMIT_BLOCKER -- carry the thrown stack meta (aux 0..=46) on Projectile from throw (player + witch sites) to BOTH entities land arms, forward LevelEvent 2002 data=aux replacing basic_smoke at both, never derive aux from effect name (long/strong collapse, turtle/etc zero); row Partial until phone pass"),
    ("tame hearts/smoke", "code: TAME_EMIT_BLOCKER -- BOTH entities sites (wolf/cat/parrot feed attempt + horse-family breaking) push ActorEvent 7 success / 6 fail directly instead of WRONG 21 / basic_smoke / nothing; server ActorEvent arm already broadcasts to seers, never intercept 21 (breed/allay/villager) and never stack send_cues; row Partial until phone pass"),
    ("breed love hearts", "phone-verify: ActorEvent 21 hearts on feed/breed + IN_LOVE flag 7"),
    ("sheep graze", "phone-verify: ActorEvent 10 head-down graze animation + grass block consumed"),
    ("villager angry/happy/trade", "code: ActorEvent 22 villager angry in entities; happy wired (VillagerMood{happy:true} on trade, phone-verify); ActorEvent 62 complete-trade wired"),
    ("witch drink/throw potion", "phone-verify: ActorEvent 29 drink / 30 throw animations in witch AI"),
    ("guardian beam/attack", "code: GUARDIAN_ATTACK_EMIT_BLOCKER — beam-start edge charge 0 -> next_charge 1 forwards ActorEvent 28 + MobMetadataDirty (TARGET_EID key 6 already fixed entities-side); row Partial until phone pass"),
    ("ravager roar", "phone-verify: roar particles LevelEvent 2022 + one roar sound, no complete-trade 62; code owed: double sound if hurt+hostile edges fire same tick (entities); STUNNED 83 / ROARING 84 key 92 landed entities-side, phone-verify pose"),
    ("elder guardian curse ghost", "phone-verify: ELDER_CURSE_PHONE_VERIFY -- player-id ActorEvent 35 -> emit::elder_guardian_curse SelfOnly ghost+sound once per cursed player per pulse, bystander gets neither, /effect mining_fatigue never ghosts; do not also wire ElderCurseCue (double ghost)"),
    ("squid ink cloud", "code: SQUID_INK_EMIT_BLOCKER steps 1-2 — BOTH entities PE::Particles arms (damage_mob + apply_passive_events) must forward ink/glow_ink ids as ActorEvent 15 instead of Particle; server ActorEvent arm already broadcasts to seers, no send_cues; jet velocity wired; row Partial until phone pass"),
    ("wither spawn charge", "code: wither spawn invulnerable phase syncs meta key 48 invulnerable ticks + CHARGED flag + scale growth in entities mob metadata, cleared at charge end"),
    ("warden sonic boom", "code: WARDEN_SONIC_BOOM_EMIT_BLOCKER -- build 60t charge state (today instant fire, cooldown 100 collapsed), SONIC_BOOM 107 in key 92 (ravager-only today) with dirty on set/clear, then forward fire edge to emit::warden_sonic_boom(runtime, pos, target_eye, dim) replacing BOTH sound_event and beam line (cue carries target eye, line preserved), not stack; row Partial until phone pass"),
    ("armor equip/swap", "phone-verify: broadcast_armor_equipment MobArmorEquipment to seers on armor change (direct packet, bypasses send_cues)"),
    ("held item change", "phone-verify: hotbar scroll + inventory swap seen by other client (MobEquipment broadcast exclude-self already wired)"),
    ("water splash", "phone-verify: air->water edge broadcasts Velors splash sound + particles once, edge-triggered only; never send_cues WaterSplash on top"),
    ("fall land", "phone-verify: grounded edge after fall sends FallLand ActorEvent 75, edge-triggered only"),
];

/// BH lane 2026-12-16, wave2-verified against current
/// server.rs/entities.rs (read-only re-grep): every
/// Missing/code-needed rows NOT in
/// [`SERVER_READY_EMIT_SITES`] (wave5 deleted the 12
/// rows that duplicated that table: 51 -> 39 entries;
/// it is canonical for its 12) mapped to (catalog row,
/// trigger/pose to send,
/// exact real emit site that must call it). This is the
/// integrator checklist, NOT wiring: until the named
/// site actually calls `send_cues` (or broadcasts the
/// pose flag / replaces the wrong emit named) and EXBY
/// phone-verifies, the row stays Missing/Partial and
/// must not be reported as animated. Double-play and
/// replace-don't-stack warnings are part of the hook;
/// several sites already emit a sound/particle half.
/// Bonemeal is absent on purpose: its LevelEvent 2005
/// is already broadcast server-side (row Wired).
/// RECONCILE 2026-12-16: entries whose trigger is now
/// in [`WIRED_CUE_TRIGGERS`] (40) have their emit site
/// landed server-side; those entries are kept only as
/// the phone-verify / row-flip checklist, not as owed
/// emits. Prune each entry in the same change that
/// flips its CATALOG row after EXBY phone-verifies.
pub const EVENT_WIRING: &[(&str, &str, &str)] = &[
    // Missing (16 of 17; TNT minecart prime is in
    // SERVER_READY_EMIT_SITES, not duplicated here)
    ("riptide spin", "RiptideSpin{level} + PoseState.spin_attack for duration::RIPTIDE_SPIN", "server use_item_air trident riptide branch (velocity + SetActorMotion to self only today): send_cues + pose broadcast on set and on clear after 20t"),
    ("spear charge", "none (no spear item on Bedrock 766)", "by design; UseKind::Spear kept for Velors name parity only"),
    ("arrow shake in mob", "ArrowShake", "no stick-in-mob state exists (projectile in_ground is block hit + SpawnItem arrow, mob/player hit removes arrow, enderman dodge / breeze deflect never lodge); build lodged count on the mob in entities projectile_hit arrow arm, sync it to seers, expire/clear on decay/death/despawn, then ActorEvent 39 only on count increase via emit::arrow_shake_edge pushed as entities ActorEvent beside MobDamage (mob runtime is in seen_mobs, server fallback forwards; never stack send_cues) -- ARROW_SHAKE_EMIT_BLOCKER"),
    ("jukebox disc", "Jukebox{disc_data}", "server try_hand_use_block jukebox arm insert branch (slot set + consume, no sound today); LevelEvent 1006 data=disc, stop on eject branch"),
    ("barrel open/close", "Barrel{open}", "server broadcast_container_lid: barrel has_block_event_lid=false so positions empty and play_sound() false (no sound at all today); special-case Barrel on LidUpdate opener edge before the play_sound return, sound only 0->1 / 1->0"),
    ("piston extend/retract", "Piston{extend,facing}", "redstone piston move already emits Effect::Sound tile.piston.out/in (server BlockEffect::Sound broadcasts it) — Piston cue sound would double-play; owed half is BlockEvent 0/1 data=facing + piston BE/head sync via a new Effect, or replace the Sound effect with the full cue"),
    ("fishing bobber bubbles", "FishingBubble/FishingTease/FishingBite", "entities projectile tick sets hook catch_tick (100..600t) in water and never clears it, no approach state; emit ActorEvent 11 only on crossing into [catch_tick-60, catch_tick-20) via emit::fishing_bubble_edge and 14 only on crossing into [catch_tick-20, catch_tick) via emit::fishing_tease_edge (no approach state exists; leads are planner-chosen duration::FISH_BUBBLE_LEAD/FISH_TEASE_LEAD, not measured vanilla -- FISHING_APPROACH_EMIT_BLOCKER) and 13 only on the catch_tick crossing via emit::fishing_bite_edge forwarded to server send_cues (never entities ActorEvent forwarding: hook runtime is not in seen_mobs, broadcast_to_seers reaches nobody); bite window duration::FISH_BITE_WINDOW expiry/re-roll + reel-check window owed -- FISHING_BITE_EMIT_BLOCKER"),
    ("XP orb pickup", "XpOrbPickup", "server apply_entity_event XpPickup arm (xp_total += value, attributes, RemoveActor today): send_cues XpOrbPickup SelfOnly to collector; LevelEvent 1051"),
    ("level up", "LevelUp", "same XpPickup arm: compare xp_level_and_progress(xp_total) before/after the += and send LevelUp only on level increase (no add_xp fn exists); ActorEvent 34 + levelup sound"),
    ("respawn appear", "RespawnAppear", "server handle_respawn after Respawn packet; ActorEvent 18 to seers (player death half already broadcasts ActorEvent 3)"),
    ("wolf shake water", "WolfShake{stop}", "no wet/shake goal or state exists in entities; build wet-wolf shake goal first, then ActorEvent 8 at start and 79 after duration::WOLF_SHAKE"),
    ("iron golem flower offer", "GolemFlower{offer}", "no offer-flower goal exists in entities; build goal first, then ActorEvent 19 offer / 20 withdraw"),
    ("silverfish spawn wiggle", "SilverfishSpawn", "entities damage_mob silverfish hurt-summon SpawnMob (30%) is the only spawn site; ActorEvent 27 on the spawned mob (infested-block exit does not exist yet)"),
    ("ender dragon death sequence", "DragonDeath", "entities kill_mob ender_dragon arm (XP fountain + egg + generic ActorEvent 3 + corpse ticks today, no 37); ActorEvent 37 at death start, sequence over duration::DRAGON_DEATH before removal"),
    ("piglin admire gold", "PiglinAdmire (zero cues) + PoseState.admiring", "entities piglin admire state exists (admire_until, 160t) but mob metadata key 92 extended flags hard-coded 0, so ADMIRING 94 cannot reach clients; encoder must carry admiring while admire_until>now, metadata dirty on both edges"),
    ("emote", "Emote{emote_id,length_ticks} planner only", "handler LANDED: PK_EMOTE validates sender runtime + id length, relays packets::emote_packet dimension-wide minus sender, not seers (bypasses send_cues, CueTrigger::Emote id is static str); owed EmoteList sync + phone-verify, do not relay twice"),
    // Code-needed / fallback Partial (rows whose
    // trigger is owed live in SERVER_READY_EMIT_SITES)
    ("magic critical hit", "Crit{magic:true}", "entities player_attack_mob crit branch when weapon enchanted only — server PvP crit already broadcasts Animate 5/4, do not re-add; keep crit particle"),
    ("wake up", "WakeUp", "damage wake only: server damage_player_from player.wake_up() sends WakeUp + pose broadcast; morning sleep-skip wake already broadcasts Animate 3, dedupe"),
    ("crossbow charge", "CrossbowStage{stage:2} at crossbow_stage_transition_tick(2,total)", "server crossbow charge tick (UseTick/CrossbowCharged send_cues exist there); loading-middle only, start (UseStart) and end (CrossbowCharged) already wired, never double stage 3"),
    ("shield disabled (axe)", "ShieldDisabled", "server PvP axe-vs-raised-shield branch after finish_use(target) (clear_blocking + cooldown wired, no sound today); item.shield.break Nearby"),
    ("trident charge/throw", "PoseState.apply_use(TridentCharge) held state", "server use_item_air trident arm throws instantly today (no held charge): set charge tick + USING_ITEM pose via begin_use, clear on release/slot change; TridentThrow cue already wired"),
    ("critical hit", "Crit{magic:false}", "entities player_attack_mob critical branch only — server PvP crit already broadcasts Animate 4/5, do not re-add; keep crit particle"),
    ("player death", "RespawnAppear (death half wired)", "server handle_respawn after Respawn packet; ActorEvent 3 death broadcast already wired"),
    ("block place", "BlockPlace{sound} (fallback only)", "server place path, only if 2-client phone test proves non-placers hear nothing from UpdateBlock (no place sound server-side today); SeersNotSelf"),
    ("lever/button/plate click", "PressurePlateClick{on} via plate edge Effect", "redstone plate_update prev-signal edge (0->on / on->0) must emit the click Effect; server occupancy tick reports every tick and would spam; lever/button already sound"),
    ("note block", "NoteBlock{pitch,block_below}", "server BlockEffect::NotePlay arm discards instrument and hard-codes note.harp; replace with NoteBlock cue (instrument sound + BlockEvent 0 + note particle)"),
    ("bell ring swing", "BellRing{direction:bell_direction(dx,dz)}", "hand bell: pass real direction instead of bell_ring_packet(pos,0), sound already broadcast (cue sound would double); redstone/raid bell: Effect::Sound only today, add BlockEvent swing without re-playing sound"),
    ("conduit activation", "ConduitPulse{active} + conduit BlockActorData sync", "server tick_conduits active-set edge; effect grant already wired, BE/state sync is the owed half"),
    ("riding pose", "PoseState.riding metadata broadcast on mount", "LANDED: mount_vehicle broadcasts pose beside SetActorLink; phone-verify seat offset"),
    ("boat rowing", "BoatRow{right,rowing_time_millis}", "auth-input boat steering capture / vehicle tick row-stroke edges; Animate 128/129 SeersNotSelf"),
    ("fishing cast", "FishingCast", "server fishing_rod cast arm (throw_projectile fishing_hook); cue carries swing+sound, do not also call swing_arm"),
    ("fishing reel/catch", "FishingReel", "server reel_fishing at hook pos before RemoveActor (loot spawn wired, no splash/sound today); splash + reel sound"),
    ("item pickup fly-to-player", "ItemPickupPop", "server try_pickup_item after TakeItemActor, before RemoveActor; random.pop Nearby (mob take() pop is separate, do not double)"),
    ("teleport particles", "Teleport at both ends", "entities ender_pearl PlayerTeleport -> server apply arm + chorus self.teleport in server; capture origin before move, LevelEvent 2013 + sound at origin AND destination"),
    ("villager angry/happy/trade", "VillagerMood{happy}", "entities villager hit/angry (22) and happy trade/feed (23) paths; 62 complete-trade already wired (ravager roar 62 is a different wrong emit, see ravager roar)"),
    ("wither spawn charge", "PoseState.charged + meta key 48 + scale sync", "entities wither spawn invulnerable phase (duration::WITHER_CHARGE) in mob metadata encoder, cleared at charge end"),
    ("armor equip/swap", "packets::mob_armor_equipment_packet broadcast", "LANDED: broadcast_armor_equipment on armor change to seers (direct packet); phone-verify only"),
    ("water splash", "WaterSplash (bypass, do not send)", "LANDED as direct broadcast: auth-input air->water edge sends Velors doWaterSplashEffect PlaySound + particles; planner cue would double-play, phone-verify only"),
    ("fall land", "FallLand", "grounded transition after fall distance over threshold; ActorEvent 75 edge-triggered only, no such edge state today"),
];


/// Which hurt animation a landed hit plays. Copied from
/// Velors `living_hurt::finish_equipment_hurt` broadcast
/// rules, harmonized to Bedrock cues: only a *fresh* hit
/// (outside the hurt i-frame window, hurt_duration=10)
/// broadcasts; a shield-blocked hit plays the shield cue
/// instead of the hurt flash (`on_blocked` replaces
/// `broadcast_damage`); `mark_hurt` (the red flash) is
/// skipped for NoImpact sources and fully-blocked hits,
/// but a partially blocked hit (damage > 0 through the
/// shield) still flashes. Absorption eating the whole
/// hit is damage > 0 dealt to the pool, so it flashes —
/// landed server-side: the absorption branch broadcasts
/// ActorEvent 2 like the dealt > 0 path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HurtAnim {
    /// No packet: stale i-frame hit or NoImpact source.
    None,
    /// CueTrigger::PlayerHurt (ActorEvent 2, SeersAndSelf).
    HurtFlash,
    /// CueTrigger::ShieldBlocked (ActorEvent 81 + shield
    /// sound, SeersAndSelf — landed via emit::shield_blocked).
    ShieldBlocked,
}

pub fn hurt_anim(
    fresh: bool, blocked_amount: f64,
    damage_after_block: f64, no_impact: bool,
) -> HurtAnim {
    if !fresh || no_impact {
        return HurtAnim::None;
    }
    if blocked_amount > 0.0 && damage_after_block <= 0.0 {
        return HurtAnim::ShieldBlocked;
    }
    if damage_after_block > 0.0 {
        return HurtAnim::HurtFlash;
    }
    HurtAnim::None
}

/// Dedupe for the PK_ANIMATE client swing echo vs the
/// server `swing_arm` broadcast. The client echoes every
/// swing it predicts (including mining/attack swings the
/// server already broadcast exclude=swinger); relaying
/// those echoes would double-swing for seers, while
/// ignoring all echoes loses air swings. Landed: the
/// PK_ANIMATE arm relays action 1 only, for the
/// sender's own spawned/alive runtime, through
/// swing_arm when this gate says due. Gate:
/// record each server swing tick; a client echo is due
/// only when no server swing landed within the last
/// 2 ticks (same-tick packet order is not guaranteed,
/// mining re-swings every 5t so a 2t window never eats
/// a real next swing). One gate per player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SwingGate {
    last_server_swing: Option<u64>,
}

impl SwingGate {
    pub fn note_server_swing(&mut self, tick: u64) {
        // Keep the latest tick: a stale/out-of-order
        // note must not move the gate backwards and
        // reopen the echo window after a newer swing.
        self.last_server_swing = Some(
            self.last_server_swing.map_or(tick, |last| {
                last.max(tick)
            }));
    }

    /// True = relay the swing echo via swing_arm.
    pub fn client_echo_due(&self, tick: u64) -> bool {
        match self.last_server_swing {
            None => true,
            Some(last) => tick.saturating_sub(last) > 2,
        }
    }
}

/// Brush UseTick cadence from *use start*, not the global
/// tick: first loop sound 4t after start, then every 4t,
/// never at elapsed 0 (UseStart owns it); brush has no
/// finish tick (u64::MAX). Eat/drink no longer use this:
/// their emission cadence is Velors
/// `Consumable::should_emit` (elapsed past 21.875% of the
/// total, every 4 remaining ticks) in the server tick
/// loop, which replaced the local eat/drink duplicate.
pub fn use_tick_due(
    start_tick: u64, now: u64, finish_tick: u64,
) -> bool {
    now > start_tick && now < finish_tick
        && (now - start_tick) % duration::USE_TICK_LOOP == 0
}

/// Swing/hurt/eat action animations: all five items
/// LANDED server-side (re-grepped 2026-12-16, this file
/// only). Kept as the phone-verify checklist — landing
/// is emit wiring, not phone proof, and no CATALOG row
/// flipped on it (shield/drink stay Partial).
pub const ACTION_ANIM_WIRING: &[&str] = &[
    "swing LANDED: PK_ANIMATE arm parses action+runtime, relays action 1 only for the sender's own spawned/alive runtime when SwingGate.client_echo_due(total_ticks), via swing_arm (Animate 1 exclude=swinger + player.animation plugin event; note_server_swing inside swing_arm caps echo spam); crit/wake/row echoes never relayed. Phone-verify: 2 clients, air swing seen by seer once, mining/attack swing not doubled",
    "hurt LANDED: damage_player_from shield branch returns ShieldBlocked outcome; caller feeds emit::shield_blocked(runtime, pos, dim, addr).args() to send_cues (ActorEvent 81 + shield sound SeersAndSelf), self-only 81+sound deleted. Phone-verify: seer sees/hears block, blocker exactly once, partial block hurt-flashes instead",
    "hurt LANDED: absorption branch (pool ate the hit) broadcasts ActorEvent 2 like the dealt > 0 path. Phone-verify: absorption-only hit flashes for seers+self, no health loss",
    "eat LANDED: complete_eating milk branch feeds emit::milk_complete(item_network_id, 1, runtime, pos, dim, addr).args() to send_cues INSTEAD of UseComplete{Drink} (ActorEvent 78 added, CompletedUsingItem + burp exactly once); potion/food keep UseComplete. Phone-verify: milk finish anim ends locally, seers see 78, one burp",
    "eat LANDED: tick loop UseTick phased by use_tick_due(use_start_tick, total_ticks, finish_tick) for eat/drink (finish-32 fallback anchor) and brush (u64::MAX finish). Phone-verify: first loop sound ~4t after start regardless of global tick phase, none on finish tick",
];

/// One server-ready emit site: everything the integrator
/// needs to drop a `send_cues` call into server.rs (or,
/// for entities-origin triggers, to forward one new
/// `EntityEvent` variant into `apply_entity_event` and
/// call it there — entities.rs cannot reach `send_cues`).
/// `api` names the typed [`emit`] constructor that
/// builds the exact `send_cues(trigger, runtime, pos,
/// dim, self_addr)` arguments (wave5: string call
/// templates deleted, they duplicated that API);
/// `guard` is the edge condition that stops
/// per-tick spam; `replace` names the existing emit the
/// cue supersedes (stacking both double-plays).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmitSite {
    pub trigger: &'static str,
    pub catalog: &'static str,
    pub api: &'static str,
    pub guard: &'static str,
    pub replace: &'static str,
}

/// The next 6 unwired cue triggers, server-ready
/// (BH lane 2026-12-16; re-grepped absent from
/// server.rs/entities.rs production emit sites at
/// write time; reconcile same day: Piston,
/// GoatHornVariant, DoorToggle, RavagerRoar,
/// ElderGuardianCurse and MobMeleeSwing landed
/// server-side and left this table for
/// [`WIRED_CUE_TRIGGERS`], SquidInk took Piston's
/// slot; FireworkBlast landed 2026-12-18 and left
/// too, so 6 remain owed). Order =
/// integrator priority: redstone/block first, then mob
/// events, then player-item. Landing a
/// site means: call `api` under `guard`, feed its
/// [`EmitCall::args`] to `send_cues`, delete the
/// `replace` emit, move the trigger into
/// [`WIRED_CUE_TRIGGERS`], drop its [`EVENT_WIRING`]
/// row, and flip its CATALOG row only after EXBY
/// phone-verifies. Until then every row stays
/// Missing/Partial — this table is not wiring.
pub const SERVER_READY_EMIT_SITES: &[EmitSite; 6] = &[
    EmitSite {
        trigger: "SquidInk",
        catalog: "squid ink cloud",
        api: "emit::squid_ink(mob_runtime, mob_pos, dim)",
        guard: "entities damage_mob squid/glow_squid \
                hurt edge only, once per ink burst; \
                jet-escape velocity already wired",
        replace: "ink_particle / glow_ink_particle \
                  Particle event from the squid_ink \
                  facade; cue is ActorEvent 15, do \
                  not stack",
    },
    EmitSite {
        trigger: "TntMinecartPrime",
        catalog: "TNT minecart prime",
        api: "emit::tnt_minecart_prime_edge(was_primed, primed, cart_runtime, cart_pos, dim)",
        guard: "ignite edge only: constructor returns \
                None unless was_primed=false -> \
                primed=true (a powered activator rail \
                is a per-tick level, not an edge); \
                needs the TNT-minecart fuse state built \
                first (TNT_MINECART_PRIME_BLOCKER), \
                IGNITED metadata while it burns",
        replace: "nothing (no ignite site exists yet: \
                  activator_rail_action has zero \
                  production callers, tick_vehicles \
                  never checks activator rails)",
    },
    EmitSite {
        trigger: "GuardianAttack",
        catalog: "guardian beam/attack",
        api: "emit::guardian_attack_edge(prev_charge, next_charge, mob_runtime, mob_pos, dim)",
        guard: "beam-start edge only: constructor \
                returns None unless prev_charge=0 -> \
                next_charge=1 (guardian arm is \
                per-tick for the whole 80t/60t \
                charge); also push MobMetadataDirty \
                on that edge so TARGET_EID reaches \
                seers at beam start",
        replace: "nothing for ActorEvent 28 (never \
                  emitted); metadata key already \
                  fixed: TARGET_EID=6 via \
                  apply_actor_eid_entries, 37 is \
                  lead-holder only — do not \
                  re-fix the encoder",
    },
    EmitSite {
        trigger: "WardenSonicBoom",
        catalog: "warden sonic boom",
        api: "emit::warden_sonic_boom(mob_runtime, mob_pos, target_eye, dim)",
        guard: "fire edge only, and NOT ready today: \
                no charge state exists (instant fire, \
                cooldown 100 = 60t charge + 40t \
                cooldown collapsed) and mob key 92 \
                is ravager-only, so SONIC_BOOM 107 \
                cannot reach clients -- build order \
                in WARDEN_SONIC_BOOM_EMIT_BLOCKER; \
                PoseState is per-player, not the \
                mob flag channel",
        replace: "BOTH sound_event(e, \"sonic_boom\") and \
                  the warden_sonic_particles \
                  sonic_explosion beam line in the \
                  warden arm (cue carries target \
                  eye and forms sound + same beam \
                  line; stacking either \
                  double-plays, dropping the line \
                  regresses it to a point)",
    },
    EmitSite {
        trigger: "Tame",
        catalog: "tame hearts/smoke",
        api: "emit::tame_attempt(was_tamed, baby, success, mob_runtime, mob_pos, dim)",
        guard: "resolved attempt on an untamed adult \
                only: constructor returns None unless \
                was_tamed=false and baby=false (the \
                mob_passive try_tame Pass rule); feed \
                consumed / mount attempt resolved, \
                success and fail both exactly once; \
                landing is entities pushing ActorEvent \
                7/6 directly (TAME_EMIT_BLOCKER), the \
                constructor is the wire reference, \
                never a send_cues stacked beside it",
        replace: "BOTH sites: wolf/cat/parrot feed \
                  (WRONG ActorEvent 21 success, \
                  basic_smoke Particle fail) and \
                  horse-family breaking (WRONG 21 \
                  success, buck + angry sound and no \
                  cue on fail -- keep buck/sound, add \
                  6); never intercept ActorEvent 21 \
                  server-side, breed/allay/villager \
                  emit it legitimately",
    },
    EmitSite {
        trigger: "PotionSplash",
        catalog: "potion splash burst",
        api: "emit::potion_splash(aux, impact_pos, dim)",
        guard: "splash/lingering projectile land edge \
                (BOTH entities arms), aux = thrown \
                stack meta carried on Projectile \
                (0..=46, POTION_SPLASH_EMIT_BLOCKER); \
                never derive aux from effect name \
                (long/strong collapse, turtle/wind/ \
                weaving/oozing/infested zero)",
        replace: "basic_smoke Particle at BOTH land \
                  arms (splash + lingering); cue is \
                  LevelEvent 2002 data=aux, do not \
                  stack; LingeringCloud + radius \
                  effects unchanged",
    },
];

/// Look up the server-ready emit site for a trigger name.
pub fn server_ready_emit_site(
    trigger: &str,
) -> Option<&'static EmitSite> {
    SERVER_READY_EMIT_SITES
        .iter()
        .find(|site| site.trigger == trigger)
}

/// The 9 EventWiringOwed triggers, emit-ready (BH
/// lane 2026-12-16; re-grepped absent from server.rs/
/// entities.rs `CueTrigger::` sites at write time —
/// every one still needs its state/goal/edge built in
/// entities first, named in `guard`). Same
/// [`EmitSite`] shape and landing rules as
/// [`SERVER_READY_EMIT_SITES`], kept separate so the
/// 40 + 6 + 27 partition and [`emit_catalog_counts`]
/// stay honest: these 9 are counted in
/// [`PLANNER_ONLY_TRIGGERS`] (EventWiringOwed), not in
/// the 9. Landing one: build the guard state, call
/// `api` on its edge, feed [`EmitCall::args`] to
/// `send_cues` (entities-origin: forward one
/// `EntityEvent` into `apply_entity_event` and call
/// there), delete the `replace` emit, move the trigger
/// PlannerOnly -> [`WIRED_CUE_TRIGGERS`] (27 -> 26,
/// 40 -> 41), drop its row here and its
/// [`EVENT_WIRING`] entry, flip its CATALOG row only
/// after EXBY phone-verifies. DeathSmoke's row
/// ("mob death fall-over") is already Wired for
/// ActorEvent 3 — landing it replaces only the
/// removal poof, it flips nothing. The fishing
/// trio shares one Missing row ("fishing bobber
/// bubbles"). ArrowShake is the
/// other exception: its mob runtime is in
/// seen_mobs, so it lands by entities ActorEvent
/// forwarding (like Tame), not send_cues -- on
/// landing it reclassifies EventWiringOwed ->
/// DirectPacketBypass inside
/// [`PLANNER_ONLY_TRIGGERS`] instead of moving to
/// [`WIRED_CUE_TRIGGERS`] (partition unchanged).
/// Landing FishingBite alone flips nothing either
/// (Missing -> Partial at most
/// after phone pass while 11/14 are still owed;
/// Wired only when the trio is complete). Until
/// DeathSmoke is the same ActorEvent-forwarding
/// exception as ArrowShake (mob runtime in
/// seen_mobs until RemoveMob): on landing it
/// reclassifies EventWiringOwed ->
/// DirectPacketBypass inside
/// [`PLANNER_ONLY_TRIGGERS`], partition unchanged,
/// and its already-Wired row flips nothing
/// (DEATH_SMOKE_EMIT_BLOCKER). Until
/// then this table is API preparation, NOT wiring.
pub const EVENT_READY_EMIT_SITES: &[EmitSite; 9] = &[
    EmitSite {
        trigger: "ArrowShake",
        catalog: "arrow shake in mob",
        api: "emit::arrow_shake_edge(prev_lodged, \
              lodged, mob_runtime, mob_pos, dim)",
        guard: "lodged-arrow state MUST BE BUILT first \
                (projectile in_ground is a block hit, \
                mob hit removes the arrow); \
                constructor returns None unless the \
                lodged count increases (a lodged \
                level / decay / removal never \
                shakes); landing is an entities \
                ActorEvent 39 push beside MobDamage \
                -- mob is in seen_mobs, never stack \
                send_cues (ARROW_SHAKE_EMIT_BLOCKER)",
        replace: "nothing (ActorEvent 39 never sent; \
                  do not also keep the removed \
                  arrow projectile or spawn a \
                  pickup item for a lodged arrow)",
    },
    EmitSite {
        trigger: "DeathSmoke",
        catalog: "mob death fall-over",
        api: "emit::death_smoke_edge(prev_death_ticks, \
              death_ticks, instant, mob_runtime, \
              mob_pos, dim)",
        guard: "constructor returns None unless the \
                non-instant corpse crosses \
                prev < duration::DEATH_CORPSE (20) \
                <= death_ticks (a dead level, an \
                already-expired corpse, and the \
                instant crystal/despawn/no-def \
                removals never poof); landing is \
                an entities ActorEvent 61 push in \
                tick_corpse BEFORE the RemoveMob \
                beside it -- mob is in seen_mobs \
                until that arm runs, never stack \
                send_cues (DEATH_SMOKE_EMIT_BLOCKER)",
        replace: "minecraft:basic_smoke_particle Particle \
                  event at corpse expiry (dimension \
                  broadcast today, dim byte 0); cue \
                  is ActorEvent 61 to seers, do not \
                  stack, and never intercept the \
                  basic_smoke name server-side",
    },
    EmitSite {
        trigger: "DragonDeath",
        catalog: "ender dragon death sequence",
        api: "emit::dragon_death(dragon_runtime, dragon_pos, dim)",
        guard: "kill_mob ender_dragon death-start edge, \
                once; sequence runs \
                duration::DRAGON_DEATH before removal, \
                XP fountain + egg unchanged",
        replace: "generic ActorEvent 3 on the dragon \
                  arm; cue is ActorEvent 37 Nearby",
    },
    EmitSite {
        trigger: "FishingBubble",
        catalog: "fishing bobber bubbles",
        api: "emit::fishing_bubble_edge(prev_tick, tick, catch_tick, in_water, hook_runtime, hook_pos, dim)",
        guard: "constructor returns None unless in \
                water and the tick crosses into \
                [catch_tick - FISH_BUBBLE_LEAD, \
                catch_tick - FISH_TEASE_LEAD) \
                (no approach state exists; a \
                per-tick 'near' level spams 11); \
                forward the edge to server \
                send_cues -- never entities \
                ActorEvent forwarding, the hook \
                runtime is not in seen_mobs \
                (FISHING_APPROACH_EMIT_BLOCKER)",
        replace: "nothing (ActorEvent 11 never sent)",
    },
    EmitSite {
        trigger: "FishingTease",
        catalog: "fishing bobber bubbles",
        api: "emit::fishing_tease_edge(prev_tick, tick, catch_tick, in_water, hook_runtime, hook_pos, dim)",
        guard: "constructor returns None unless in \
                water and the tick crosses into \
                [catch_tick - FISH_TEASE_LEAD, \
                catch_tick); a jump over the \
                bubble window fires tease only, \
                a jump past catch_tick neither \
                (bite only); same send_cues \
                forwarding trap as FishingBubble \
                (FISHING_APPROACH_EMIT_BLOCKER)",
        replace: "nothing (ActorEvent 14 never sent)",
    },
    EmitSite {
        trigger: "FishingBite",
        catalog: "fishing bobber bubbles",
        api: "emit::fishing_bite_edge(prev_tick, tick, catch_tick, in_water, hook_runtime, hook_pos, dim)",
        guard: "constructor returns None unless in \
                water and prev_tick < catch_tick \
                <= tick (catch_tick is a \
                never-cleared level, not an edge); \
                bite window \
                duration::FISH_BITE_WINDOW expiry / \
                re-roll owed, reel half already \
                wired (FishingReel); forward the \
                edge to server send_cues -- never \
                entities ActorEvent forwarding, \
                the hook runtime is not in \
                seen_mobs (FISHING_BITE_EMIT_BLOCKER)",
        replace: "nothing (ActorEvent 13 never sent)",
    },
    EmitSite {
        trigger: "GolemFlower",
        catalog: "iron golem flower offer",
        api: "emit::golem_flower_edge(was_offering, offering, mob_runtime, mob_pos, dim)",
        guard: "offer-flower goal MUST BE BUILT first; \
                constructor returns None unless the \
                offering state flips (19 offer / \
                20 withdraw)",
        replace: "nothing (ActorEvents 19/20 never sent)",
    },
    EmitSite {
        trigger: "SilverfishSpawn",
        catalog: "silverfish spawn wiggle",
        api: "emit::silverfish_spawn(mob_runtime, mob_pos, dim)",
        guard: "spawn edge on the NEW silverfish \
                runtime: damage_mob hurt-summon (30%) \
                today; infested-block exit does not \
                exist yet, same call when it does",
        replace: "nothing (ActorEvent 27 never sent; \
                  SpawnMob itself is unchanged)",
    },
    EmitSite {
        trigger: "WolfShake",
        catalog: "wolf shake water",
        api: "emit::wolf_shake_edge(was_shaking, shaking, mob_runtime, mob_pos, dim)",
        guard: "wet/shake goal MUST BE BUILT first; \
                constructor returns None unless the \
                shaking state flips (8 start / 79 \
                stop after duration::WOLF_SHAKE)",
        replace: "nothing (ActorEvents 8/79 never sent)",
    },
];

/// Look up the event-ready emit site for a trigger.
pub fn event_ready_emit_site(
    trigger: &str,
) -> Option<&'static EmitSite> {
    EVENT_READY_EMIT_SITES
        .iter()
        .find(|site| site.trigger == trigger)
}

/// The 3 conditional planner-only triggers, emit-ready
/// (BH lane 2026-12-16; re-grepped absent from
/// server.rs/entities.rs `CueTrigger::` sites at write
/// time). Unlike the tables above, landing these is
/// NOT unconditional: each constructor encodes its
/// precondition and returns `None` until it holds, so
/// wiring the call site early still sends nothing.
/// Same [`EmitSite`] shape and honesty rules: counted
/// in [`PLANNER_ONLY_TRIGGERS`], partition unchanged
/// (40 + 6 + 27 = 73), CATALOG rows flip only after
/// EXBY phone-verifies. PiglinAdmire plans zero cues —
/// its payload is the ADMIRING pose flag, so the
/// constructor only marks the edge; the flag broadcast
/// (and the mob metadata key-92 encoder fix) is the
/// real owed work, named in `guard`.
pub const CONDITIONAL_READY_EMIT_SITES: &[EmitSite; 3] = &[
    EmitSite {
        trigger: "PiglinAdmire",
        catalog: "piglin admire gold",
        api: "emit::piglin_admire_edge(was_admiring, admiring, mob_runtime, mob_pos, dim)",
        guard: "admire state flip only (constructor \
                returns None without one); on Some, \
                set PoseState.admiring to the new \
                state and broadcast on the edge — \
                mob metadata key 92 is hard-coded 0 \
                today, so ADMIRING 94 cannot reach \
                clients until that encoder carries \
                the extended word",
        replace: "nothing (zero cues by design; the \
                  pose flag is the payload, never \
                  stack a sound/particle on it)",
    },
    EmitSite {
        trigger: "BlockPlace",
        catalog: "block place",
        api: "emit::block_place_fallback(phone_proved_silent, sound, block_pos, dim, placer_addr)",
        guard: "ONLY after a 2-client phone test \
                proves non-placers hear no place \
                sound from UpdateBlock alone; \
                constructor returns None while \
                phone_proved_silent is false or \
                sound is empty; addr required \
                (SeersNotSelf: placer predicted it)",
        replace: "nothing today (no place PlaySound \
                  server-side); if the phone test \
                  shows clients already cover it, \
                  never wire this at all",
    },
    EmitSite {
        trigger: "Jump",
        catalog: "jump",
        api: "emit::mob_jump(mob, vy, mob_runtime, mob_pos, dim)",
        guard: "mob jump-start edge only: mob=true \
                and upward vy > 0 (constructor \
                returns None for players — movement \
                sync covers them — and for vy <= 0 \
                ledge falls); phone-verify mobs \
                actually need ActorEvent 1 before \
                landing",
        replace: "nothing (ActorEvent 1 never sent; \
                  do not add for players, their \
                  jump is client-predicted + synced)",
    },
];

/// Look up the conditional-ready emit site for a
/// trigger.
pub fn conditional_ready_emit_site(
    trigger: &str,
) -> Option<&'static EmitSite> {
    CONDITIONAL_READY_EMIT_SITES
        .iter()
        .find(|site| site.trigger == trigger)
}

/// Exact blocker for the planner-only FishingBite
/// emit (BH lane 2026-12-16, entities.rs/server.rs
/// read-only re-grep; this lane owns animations.rs
/// only, so the build below is documented, NOT
/// landed -- the shared "fishing bobber bubbles"
/// row stays Missing, counts stay Wired 19 /
/// Partial 57 / Missing 17 / ClientDriven 4,
/// partition stays 40 + 6 + 27 = 73). Verified
/// today: entities projectile tick sets
/// hook.catch_tick once in water (tick + 100..600)
/// and never clears or re-rolls it; no approach
/// state exists for FishingBubble/Tease
/// (ActorEvents 11/14); server reel loot succeeds
/// whenever total_ticks >= catch_tick, with no
/// duration::FISH_BITE_WINDOW expiry. The cue is
/// ActorEvent 13 (actor_event::FISH_HOOK_HOOK, in
/// this file) SeersAndSelf on the HOOK runtime.
pub const FISHING_BITE_EMIT_BLOCKER: &[&str] = &[
    "1. Edge, not level: call emit::fishing_bite_edge(prev_tick, tick, hook.catch_tick, in_water, hook_runtime, hook_pos, dim) from the entities projectile tick (or a server hook scan) with prev_tick = tick - 1; it returns None unless in water and prev_tick < catch_tick <= tick. Never call it (or plan_cues FishingBite) on the level total_ticks >= catch_tick: catch_tick is never cleared today, so that spams ActorEvent 13 every tick until reel.",
    "2. Forward to server send_cues, never ActorEvent forwarding: entities cannot reach send_cues, and pushing EntityEvent::ActorEvent { id: hook_runtime, event: 13, data: 0 } reaches NOBODY -- apply_entity_event's fallback is broadcast_to_seers(id), which only walks seen_mobs, and a fishing-hook projectile runtime is never in it (same trap as FireworkBlast). Forward one descriptor/new EntityEvent variant carrying hook runtime/pos/dim (prev_tick/tick/catch_tick/in_water if the edge check moves server-side) and call emit::fishing_bite_edge(...).args() -> send_cues in apply_entity_event; send_cues routes the non-mob SeersAndSelf cue to dimension broadcast (cue_route), which is the audience that can see the hook.",
    "3. Bite window owed in the same build: after duration::FISH_BITE_WINDOW ticks past catch_tick with no reel, clear/re-roll catch_tick (new tick + 100..600 in water) and gate the server reel loot check to the window instead of total_ticks >= catch_tick forever; otherwise the bite visual ends but the catch succeeds minutes later, or a re-rolled bite can never fire because the old catch_tick level already passed. Do not stack a second bite cue inside one window.",
    "4. FishingBubble (ActorEvent 11) / FishingTease (ActorEvent 14) stay owed but are now edge-guarded in-file (emit::fishing_bubble_edge / fishing_tease_edge phase windows before catch_tick): they need the same send_cues forwarding as the bite, never a per-tick catch_tick - tick level -- see FISHING_APPROACH_EMIT_BLOCKER; land the trio in one build so the shared row can flip once.",
    "5. Integrator tests (entities/server lanes): hook in water crossing catch_tick emits exactly one ActorEvent 13 on the hook runtime and zero on the ticks before/after; dry hook, catch_tick None, and a hook reeled before catch_tick emit none; window expiry re-rolls and a late reel grants no loot; second crossing after re-roll bites once again. Then EXBY phone-verify: cast, bobber dips/hooks once at the bite (visible to a second client in the dimension), reel inside the window catches, reel after it does not.",
    "6. Only after 1-5 + phone pass, move in this file in one change: FishingBite PLANNER_ONLY_TRIGGERS -> WIRED_CUE_TRIGGERS (27 -> 26 planner, 40 -> 41 wired, partition 41 + 6 + 26 = 73), drop its EVENT_READY_EMIT_SITES row (9 -> 8; array length updated, emit::fishing_bite_edge becomes a landed site-None constructor added to the emit::call assert list like mob_melee_swing), rewrite the EVENT_WIRING fishing entry to bubble/tease only. CATALOG: the shared \"fishing bobber bubbles\" row goes Missing -> Partial at most while 11/14 are owed (counts Missing 17 -> 16 / Partial 57 -> 58); Wired only when bubble + tease also land and phone-verify. If another trigger lands first, recount from the then-current partition instead of copying these numbers.",
];

/// Exact blocker for the planner-only
/// FishingBubble/FishingTease emits (BH lane
/// 2026-12-16, entities.rs/server.rs read-only
/// re-grep; this lane owns animations.rs only, so
/// the build below is documented, NOT landed --
/// the shared "fishing bobber bubbles" row stays
/// Missing, counts stay Wired 19 / Partial 57 /
/// Missing 17 / ClientDriven 4, partition stays
/// 40 + 6 + 27 = 73). Verified today: the hook is
/// a generic entities Projectile whose only
/// fishing field is catch_tick: Option<u64>, set
/// once on the first in-water tick
/// (ctx.tick + rng 100..600) and never cleared,
/// expired or re-rolled; there is no approach /
/// fish-position state, no bubble/tease latch, and
/// ActorEvents 11/14 are never sent anywhere. The
/// cues are ActorEvent 11 (FISH_HOOK_BUBBLE) and
/// 14 (FISH_HOOK_TEASE) SeersAndSelf on the HOOK
/// runtime. Lead times duration::FISH_BUBBLE_LEAD
/// (60t) / FISH_TEASE_LEAD (20t) are planner-chosen
/// phase windows inside the 100..600 wait, NOT
/// measured vanilla timings.
pub const FISHING_APPROACH_EMIT_BLOCKER: &[&str] = &[
    "1. Phase edges, not levels: from the entities projectile tick (or a server hook scan) call emit::fishing_bubble_edge(prev_tick, tick, hook.catch_tick, in_water, hook_runtime, hook_pos, dim) and emit::fishing_tease_edge(same args) with prev_tick = tick - 1. Bubble returns Some only on crossing into [catch_tick - duration::FISH_BUBBLE_LEAD, catch_tick - duration::FISH_TEASE_LEAD), tease only on crossing into [catch_tick - duration::FISH_TEASE_LEAD, catch_tick); already-in-window, dry, catch_tick None, and at/past catch_tick all return None. Never call plan_cues FishingBubble/FishingTease on a per-tick 'catch_tick near' level: that spams ActorEvent 11/14 every tick of the approach.",
    "2. Forward to server send_cues, never ActorEvent forwarding: entities cannot reach send_cues, and pushing EntityEvent::ActorEvent { id: hook_runtime, event: 11 or 14, data: 0 } reaches NOBODY -- apply_entity_event's fallback is broadcast_to_seers(id), which only walks seen_mobs, and a fishing-hook projectile runtime is never in it (same trap as FishingBite/FireworkBlast). Reuse the one fishing-cue descriptor/new EntityEvent variant from FISHING_BITE_EMIT_BLOCKER step 2 for all three phases and call the matching emit::*_edge(...).args() -> send_cues in apply_entity_event; send_cues routes the non-mob SeersAndSelf cue to dimension broadcast (cue_route), the audience that can see the hook. Do not build a second forwarding channel for approach vs bite.",
    "3. One approach per catch_tick: the phase windows are derived from catch_tick, so they re-arm automatically only when the bite-window build (FISHING_BITE_EMIT_BLOCKER step 3) clears/re-rolls catch_tick after a missed bite; until that lands, a hook left in water past catch_tick must emit no further bubble/tease (the constructors already return None at/past catch_tick) and no second approach. If the hook leaves water mid-approach and re-enters, in_water=false ticks emit nothing and the window crossing still fires at most once per phase -- do not add a latch that replays a phase on re-entry.",
    "4. Lead-time honesty: FISH_BUBBLE_LEAD=60 / FISH_TEASE_LEAD=20 are planner-chosen, not copied vanilla/Velors timings (no approach state exists to copy). Phone-verify may retune the two constants in duration; do not hard-code 60/20 at the call site, and do not claim vanilla approach timing in any report until EXBY has seen it on his phone. If a future wait modifier (Lure/rain/open-sky) can roll a wait shorter than FISH_BUBBLE_LEAD, clamp the leads to that wait in the same build: today a catch_tick already inside a phase window when first observed refuses (saturating window start) instead of firing bubble/tease at cast, which is safe but would silently lose the approach cues for very short waits.",
    "5. Integrator tests (entities/server lanes): in-water hook crossing catch_tick-60 emits exactly one ActorEvent 11 and crossing catch_tick-20 exactly one 14, zero on neighbouring ticks and zero 11 once the tease window starts; a tick jump from before catch_tick-60 into the tease window emits 14 only, a jump past catch_tick emits neither (bite only); dry hook, catch_tick None, and a hook reeled before catch_tick-60 emit none; after a missed-bite re-roll the new catch_tick produces one fresh 11 then one fresh 14. Then EXBY phone-verify: cast into water, bubbles approach once, tease once closer in, bite dip once (visible to a second client in the dimension), no bubble/tease spam while waiting.",
    "6. Only after 1-5 + phone pass, and only together with the FishingBite landing (same build, FISHING_BITE_EMIT_BLOCKER step 6 numbers superseded by this trio flip), move in this file in one change: FishingBubble/FishingTease/FishingBite PLANNER_ONLY_TRIGGERS -> WIRED_CUE_TRIGGERS (27 -> 24 planner, 40 -> 43 wired, partition 43 + 6 + 24 = 73), drop all three EVENT_READY_EMIT_SITES rows (9 -> 6; array length updated, the three emit::fishing_*_edge constructors become landed site-None constructors added to the emit::call assert list like mob_melee_swing), delete the EVENT_WIRING fishing entry. CATALOG: the shared \"fishing bobber bubbles\" row goes Missing -> Wired only when all three phases landed and phone-verified (one row: counts Missing 17 -> 16 / Wired 19 -> 20); landing approach without bite (or bite without approach) flips it Missing -> Partial at most. If another trigger lands first, recount from the then-current partition instead of copying these numbers.",
];

/// Exact blocker for the planner-only ArrowShake
/// emit (BH lane 2026-12-16, entities.rs/server.rs
/// read-only re-grep; this lane owns animations.rs
/// only, so the build below is documented, NOT
/// landed -- the "arrow shake in mob" row stays
/// Missing, counts stay Wired 19 / Partial 57 /
/// Missing 17 / ClientDriven 4, partition stays
/// 40 + 6 + 27 = 73). Verified today: entities
/// Projectile carries in_ground/on_ground/catch_tick
/// but no lodged-in target or count, and no mob
/// field counts stuck arrows; projectile_hit's
/// arrow arm removes the projectile on player hit
/// and on mob hit (MobDamage + tipped effect),
/// enderman dodge removes it with no damage, the
/// breeze deflect returns before the arrow arm,
/// and a block hit (target None) sets in_ground
/// and spawns a pickup arrow item for a survival
/// thrower. ActorEvent 39 is never sent anywhere.
/// The cue is ActorEvent 39 (ARROW_SHAKE)
/// SeersAndSelf on the MOB runtime.
pub const ARROW_SHAKE_EMIT_BLOCKER: &[&str] = &[
    "1. Lodged state first, cue second: add a per-mob lodged-arrow count (with per-arrow expiry ticks) in entities, incremented only in projectile_hit's arrow arm on a real mob hit that deals damage -- never on enderman dodge, breeze deflect, player hit (this row is mob-only; a player stuck-arrow visual is a separate row/state), or block hit (in_ground + SpawnItem pickup stays exactly as today). Remove the projectile as today: a lodged arrow is mob state, not a live projectile, and must not also drop/spawn a pickup item. Cap the count at whatever the client sync in step 3 can carry; a hit past the cap deals damage but lodges nothing and shakes nothing.",
    "2. Edge, not level: push EntityEvent::ActorEvent { id: mob_runtime, event: 39, data: 0 } beside the MobDamage only when the count increases, i.e. exactly when emit::arrow_shake_edge(prev_lodged, lodged, mob_runtime, mob_pos, dim) would return Some (lodged > prev_lodged). Never push 39 per tick while arrows stay lodged, on decay/expiry (count decreasing), on mob death/despawn cleanup, or on a same-count re-sync. Multiple arrows lodging in one tick may coalesce to one 39 for that mob that tick; do not queue a shake per arrow.",
    "3. Count sync owed in the same build: seers must see the stuck arrows the shake wobbles, so the lodged count must reach clients in mob metadata (dirty on increase and on expiry-to-lower, cleared before/at corpse removal) and in AddActor for late seers. ActorEvent 39 alone, with no visible stuck arrow, does not flip the row -- if the Bedrock 766 metadata channel for the count cannot be identified, land steps 1-2 only as Partial progress and keep the row Missing, saying so in the report.",
    "4. Forwarding: entities ActorEvent push, never send_cues stacked beside it. Unlike the fishing hook / firework rocket, the mob runtime is in seen_mobs, so apply_entity_event's fallback broadcast_to_seers(id, actor_event_packet(id, 39, 0)) reaches exactly the seers; no new EntityEvent variant and no server.rs change are needed, and the constructor above is the wire reference (entities does not import animations today). Do not intercept 39 server-side like ravager 62 / melee 4 unless a second producer of 39 appears.",
    "5. Integrator tests (entities lane): arrow mob hit lodges 1 and emits exactly one ActorEvent 39 on the mob runtime beside MobDamage; second arrow lodges 2 and shakes once more; ticks with arrows lodged, expiry decay, and corpse cleanup emit no 39; enderman dodge, breeze deflect, player hit, and block hit lodge nothing and emit no 39 (block hit still in_ground + pickup item); cap hit damages without lodging/shaking. Then EXBY phone-verify: shoot a mob, stuck arrow visible and wobbles once per new arrow (visible to a second client), no shake spam while it stays lodged, arrows disappear on expiry/death.",
    "6. Only after 1-5 + phone pass, flip in this file in one change: CATALOG \"arrow shake in mob\" Missing -> Wired + note rewrite, drop the ArrowShake EVENT_READY_EMIT_SITES row (9 -> 8; array length updated, emit::arrow_shake_edge becomes a landed constructor -- add \"ArrowShake\" to the emit::call site-None assert list like mob_melee_swing), delete the EVENT_WIRING arrow entry, and reclassify ArrowShake inside PLANNER_ONLY_TRIGGERS from EventWiringOwed to DirectPacketBypass (bypass 10 -> 11, event-owed 9 -> 8, planner stays 27, partition stays 40 + 6 + 27 = 73; counts Wired 19 -> 20 / Missing 17 -> 16). Do NOT add \"ArrowShake\" to WIRED_CUE_TRIGGERS: that list is send_cues sites only (53 sites / 40 triggers) and this trigger is wired by ActorEvent forwarding. If another trigger lands first, recount from the then-current partition instead of copying these numbers.",
];

/// Exact blocker for the planner-only DeathSmoke
/// emit (BH lane 2026-12-16, entities.rs/server.rs
/// read-only re-grep; this lane owns animations.rs
/// only, so the build below is documented, NOT
/// landed -- the "mob death fall-over" row stays
/// Wired for its ActorEvent 3 half, counts stay
/// Wired 19 / Partial 57 / Missing 17 /
/// ClientDriven 4, partition stays 40 + 6 + 27 =
/// 73). Verified today: kill_mob pushes one
/// ActorEvent 3 and, except for instant removals
/// (ender_crystal / despawn / no mob def:
/// death_ticks = DEATH_TICKS + RemoveMob same
/// tick, no poof), leaves a 20t corpse;
/// tick_corpse (near partition via tick_one_mob)
/// early-returns at death_ticks >= DEATH_TICKS,
/// increments, and at expiry pushes a
/// basic_smoke_particle Particle (pos + height/2)
/// then RemoveMob, exactly once. The Particle
/// arm broadcasts dimension-wide with a dim-0
/// SpawnParticleEffect byte; ActorEvent 61 is
/// never sent anywhere. tick_death_timers (the
/// far-partition corpse timer) has NO server
/// caller: far mobs are partitioned out of
/// tick_mobs in tick_entities and only reaped
/// once is_removable, so a corpse whose killer
/// walks past simulation distance never expires
/// (no poof, no RemoveActor) until a player
/// returns. The cue is ActorEvent 61
/// (DEATH_SMOKE_CLOUD) SeersAndSelf on the MOB
/// runtime.
pub const DEATH_SMOKE_EMIT_BLOCKER: &[&str] = &[
    "1. Replace in tick_corpse, in place and in order: capture prev_death_ticks before the increment, and at the expiry crossing push EntityEvent::ActorEvent { id: e.runtime_id, event: 61, data: 0 } INSTEAD of the basic_smoke_particle Particle, keeping the RemoveMob push immediately after it. Order is the audience: apply_entity_event runs sequentially, broadcast_to_seers(id) only walks seen_mobs, and the RemoveMob arm removes the id from seen_mobs -- 61 after RemoveMob (or after the tick_entities reap loop) reaches nobody, and send_cues after the mob left the slice misroutes to a dimension broadcast. Exactly when emit::death_smoke_edge(prev, death_ticks, false, ...) would return Some; never per dead tick, never on re-tick of an expired corpse.",
    "2. Instant removals never poof: the kill_mob instant arm (ender_crystal / despawn / no-def) and every transform/cure path that sets death_ticks = DEATH_TICKS directly keep sending no 61 and no smoke -- death_smoke_edge's instant=true refusal is that rule; do not call the constructor from kill_mob at all. A dragon corpse follows the same 20t tick_corpse path today; if DragonDeath's 200t sequence lands first, the dragon expiry edge moves with it and 61 must not fire at 20t mid-sequence -- land the two in one build or gate the dragon short out here.",
    "3. Forwarding: entities ActorEvent push, never send_cues stacked beside it and never a server-side basic_smoke intercept. The mob runtime is in seen_mobs, so apply_entity_event's fallback broadcast_to_seers(id, actor_event_packet(id, 61, 0)) reaches exactly the seers; mob_actor_event_emit does not intercept 61 (only ravager 62 / melee 4), and no new EntityEvent variant or server.rs change is needed. Intercepting the Particle name would steal tame-fail / potion-land / blaze / transform smoke, which push the same name legitimately.",
    "4. Far corpses in the same build: call entities::tick_death_timers on the far partition in tick_entities (it exists, tick_corpse(e, None), and has no caller today) and apply its events in the same sequential pass, so a corpse past simulation distance still expires once with 61 + RemoveMob instead of freezing until a player returns. Near corpses must not be double-ticked: tick_death_timers only on the far vec, tick_one_mob only on near, exactly the partition tick_entities already makes.",
    "5. Integrator tests (entities/server lanes): non-instant kill emits ActorEvent 3 once, then exactly one ActorEvent 61 on the mob runtime at tick 20 immediately before RemoveMob and zero basic_smoke Particle; ticks 1..19 and any re-tick after expiry emit no 61; ender_crystal / despawn / transform removals emit no 61; a corpse partitioned far at tick 10 still expires once (61 + RemoveMob) with no player near; tame-fail and potion-land basic_smoke still forward as Particle. Then EXBY phone-verify, 2 clients: kill a mob, fall-over then death-smoke poof at removal seen by both, no generic smoke double, crystal/despawn removal has no poof.",
    "6. Only after 1-5 + phone pass, flip in this file in one change: CATALOG \"mob death fall-over\" stays Wired (note rewrite only -- landing flips nothing, counts stay Wired 19 / Partial 57 / Missing 17 / ClientDriven 4), drop the DeathSmoke EVENT_READY_EMIT_SITES row (9 -> 8; array length updated, emit::death_smoke_edge becomes a landed constructor -- add \"DeathSmoke\" to the emit::call site-None assert list like mob_melee_swing), and reclassify DeathSmoke inside PLANNER_ONLY_TRIGGERS from EventWiringOwed to DirectPacketBypass (bypass 10 -> 11, event-owed 9 -> 8, planner stays 27, partition stays 40 + 6 + 27 = 73). Do NOT add \"DeathSmoke\" to WIRED_CUE_TRIGGERS: that list is send_cues sites only (53 sites / 40 triggers) and this trigger is wired by ActorEvent forwarding. If another trigger lands first, recount from the then-current partition instead of copying these numbers.",
];

/// Exact blocker for the first owed emit, SquidInk
/// (BH lane 2026-12-16, entities.rs/mob_passive.rs/
/// server.rs read-only re-grep; this lane owns
/// animations.rs only, so the hop below is documented,
/// NOT landed — the row stays Partial, counts stay
/// Wired 19 / Partial 57 / Missing 17 / ClientDriven 4).
/// Why it cannot land here: `plan_cues(SquidInk)` and
/// `emit::squid_ink` already build the one ActorEvent 15
/// cue, but nothing outside this file calls them, and
/// entities.rs cannot reach server.rs `send_cues`.
/// It does not need to: server.rs `apply_entity_event`
/// already has `EntityEvent::ActorEvent { id, event,
/// data } => broadcast_to_seers(id,
/// actor_event_packet(id, event, data))`, which is
/// exactly this cue's Seers audience. The whole fix is
/// therefore the entities.rs forwarding hop in steps
/// 1-2; no server.rs change, no new EntityEvent
/// variant, no mob_passive.rs change.
pub const SQUID_INK_EMIT_BLOCKER: &[&str] = &[
    "1. entities.rs damage_mob, the `PE::Particles { id, .. }` arm fed by passive.damage (comment: squid ink + jet escape): when id is \"minecraft:ink_particle\" or \"minecraft:glow_ink_particle\", push `EntityEvent::ActorEvent { id: e.runtime_id, event: 15, data: 0 }` INSTEAD of `EntityEvent::Particle { name: id.. }` (stacking both double-plays the cloud); keep the jet-escape `e.velocity = [uniform(-0.5,0.5), 0.2, uniform(-0.5,0.5)]` exactly as-is. Any other particle id keeps the Particle push.",
    "2. entities.rs apply_passive_events, its `PE::Particles { id, count: _ }` arm (the tick path: mob_passive fresh_hurt -> squid_ink): same ink-id match -> same ActorEvent 15 push instead of Particle; other ids (heart/smoke/...) unchanged. Both arms must change or one hurt path still sends the raw particle. The shared squid_ink cooldown (100t, mob_passive) already dedupes damage-vs-tick to one burst; do not add a second guard.",
    "3. No server.rs / send_cues change: apply_entity_event's ActorEvent arm already broadcasts actor_event_packet(id, 15, 0) to seers. Do NOT also call emit::squid_ink/send_cues for this trigger afterwards — that would send ActorEvent 15 twice.",
    "4. Integrator tests (entities lane): hurt squid and glow_squid each emit exactly one ActorEvent{event:15} and zero ink/glow_ink Particle events, jet velocity still set, second hurt inside the 100t cooldown emits neither; a heart-particle passive event still forwards as Particle. Then EXBY phone-verify: hit a squid, ink cloud on the squid (not a generic particle burst), once per burst.",
    "5. Only after 1-4 + phone pass, flip in this file in one change: CATALOG \"squid ink cloud\" Partial -> Wired + note rewrite, delete its PARTIAL_HOOKS entry, drop the SquidInk SERVER_READY_EMIT_SITES row (6 -> 5; EmitSite array length + emit::squid_ink site assert in emit::call must be updated the same way goat_horn_variant was), counts Wired 19 -> 20 / Partial 57 -> 56. Do NOT add \"SquidInk\" to WIRED_CUE_TRIGGERS: that list is send_cues sites only (53 sites / 40 triggers) and this trigger is wired by ActorEvent forwarding, not send_cues.",
];

/// Exact blocker for the second owed emit,
/// TntMinecartPrime (BH lane 2026-12-16, server.rs/
/// entities.rs/items.rs read-only re-grep; this lane
/// owns animations.rs only, so the build below is
/// documented, NOT landed — the row stays Missing,
/// counts stay Wired 19 / Partial 57 / Missing 17 /
/// ClientDriven 4). Unlike SquidInk this is not a
/// forwarding hop: the whole prime state machine is
/// absent. Verified absent today: (a) cart fuse state
/// — `Mob.fuse` is initialised only for short=="tnt"
/// (80t) and counts down only in tick_primed_tnt;
/// a tnt_minecart spawns with fuse 0 and tick_one_mob
/// early-returns every vehicle before any fuse logic;
/// (b) ignite sites — items::activator_rail_action
/// (PrimeTnt for a powered activator rail) has zero
/// production callers, server tick_vehicles reads
/// rail_state/powered_rail boost but never checks for
/// activator_rail, flint-and-steel interact covers
/// creeper only, and the velors collision-ignite
/// helpers (tnt_ignites_by_collision) have no live
/// caller; (c) client sync while burning — the mob
/// metadata encoder sets IGNITED (flag 10) and
/// FUSE_LENGTH (key 55) only for short=="tnt" (and
/// IGNITED for creeper), so a primed cart would show
/// no flash/pulse even if a fuse existed. The cue
/// itself is ready: plan_cues(TntMinecartPrime) =
/// ActorEvent 31 SeersAndSelf + LevelEvent SOUND_FUSE
/// Nearby, built only through the edge-guarded
/// emit::tnt_minecart_prime_edge.
pub const TNT_MINECART_PRIME_BLOCKER: &[&str] = &[
    "1. entities.rs fuse state: reuse Mob.fuse for short==\"tnt_minecart\" (0 = unprimed, >0 = ticks remaining, vanilla 80). tick_one_mob must count it down BEFORE the is_vehicle early-return (or tick_vehicles owns the countdown — pick one owner, never both): at 0 emit RemoveMob + Explode(power 4, chain-prime neighbours like tick_primed_tnt), metadata dirty while burning. Persist primed/fuse with the cart or a reload silently defuses it.",
    "2. entities.rs metadata encoder: extend the IGNITED flag-10 arm and the FUSE_LENGTH key-55 arm from short==\"tnt\" to also cover a primed tnt_minecart (fuse>0, not dead), so the client flash/pulse runs during the burn; unprimed cart sends neither, exactly like today.",
    "3. Ignite sites, each setting fuse=80 ONLY on the unprimed->primed edge (was_primed = fuse>0 before, primed = fuse>0 after) and forwarding that edge to server apply_entity_event, which feeds emit::tnt_minecart_prime_edge(was_primed, primed, cart_runtime, cart_pos, dim).args() to send_cues: (a) powered activator rail under the cart in tick_vehicles (items::activator_rail_action(cart short, powered) == PrimeTnt — first production caller; the rail being powered is a per-tick level, the edge constructor is what stops 80 ticks of ActorEvent 31 + hiss spam); (b) flint-and-steel / fire-charge interact on the cart (creeper arm is the template); (c) flame projectile / fire damage igniting the cart, and fast velorstal collision via the existing tnt_ignites_by_collision helper. Any site that re-primes an already-burning cart must not reset the fuse or re-send the cue.",
    "4. Do NOT also send entities TNT_PRIME_SOUND (random.fuse PlaySound, the primed-TNT-block hiss) for the cart: the cue's LevelEvent SOUND_FUSE is the hiss half, stacking both double-plays. ActorEvent 31 has no other sender today, so nothing is replaced.",
    "5. Integrator tests (entities/server lanes): cart on a powered activator rail primes once (exactly one ActorEvent 31 + one SOUND_FUSE across the whole 80t burn, fuse 80->0, then Explode + RemoveMob), cart on an unpowered activator rail never primes, flint primes once and a second flint while burning changes nothing, metadata carries IGNITED + FUSE_LENGTH only while primed. Then EXBY phone-verify: TNT minecart over a powered activator rail flashes/pulses with one hiss and explodes ~4s later; unpowered rail does nothing.",
    "6. Only after 1-5 + phone pass, flip in this file in one change: CATALOG \"TNT minecart prime\" Missing -> Wired + note rewrite, drop the TntMinecartPrime SERVER_READY_EMIT_SITES row (6 -> 5; EmitSite array length updated, emit::tnt_minecart_prime_edge becomes a landed site-None constructor added to the emit::call assert list like door_toggle_edge), add \"TntMinecartPrime\" to WIRED_CUE_TRIGGERS (40 -> 41; partition 41 + 5 + 27 = 73), counts Wired 19 -> 20 / Missing 17 -> 16.",
];


/// Exact blocker for the third owed emit,
/// GuardianAttack (BH lane 2026-12-16, entities.rs/
/// mob_hostile.rs/server.rs read-only re-grep; this
/// lane owns animations.rs only, so the build below
/// is documented, NOT landed — the row stays
/// Partial, counts stay Wired 19 / Partial 57 /
/// Missing 17 / ClientDriven 4). Unlike SquidInk/
/// TntMinecartPrime the state machine and the
/// metadata channel both exist: guardian_tick_decision
/// charges 80t (elder 60t) and fires beam_damage on
/// the reset tick, and the mob metadata encoder
/// writes the beam target on TARGET_EID key 6 via
/// packets::apply_actor_eid_entries (gated
/// guardian/elder/shulker, -1 = none). Verified
/// absent today: (a) ActorEvent 28 — no sender
/// anywhere outside this file; (b) a beam-start
/// metadata resend — target acquire sets e.target
/// with no MobMetadataDirty, so TARGET_EID reaches
/// seers only on the next unrelated dirty (the
/// point-blank drop path does push one, clearing
/// the beam); (c) any charge-reset beam clear —
/// LOS/range loss resets charge to 0 but keeps
/// e.target, so whether the client beam visual
/// persists past a broken charge is unproven until
/// phone test. The cue itself is ready:
/// plan_cues(GuardianAttack) = ActorEvent 28
/// SeersAndSelf, built only through the
/// edge-guarded emit::guardian_attack_edge.
pub const GUARDIAN_ATTACK_EMIT_BLOCKER: &[&str] = &[
    "1. entities.rs guardian arm (Behavior::Ranged guardian/elder_guardian): capture prev_charge = e.charge BEFORE guardian_tick_decision, and on the prev_charge == 0 && decision.next_charge == 1 edge push EntityEvent::ActorEvent { id: e.runtime_id, event: 28, data: 0 } AND EntityEvent::MobMetadataDirty { id: e.runtime_id } (TARGET_EID key 6 resend at beam start). No other tick pushes either: the arm runs per tick for the whole 80t/60t charge, and steady charging must stay silent.",
    "2. server.rs apply_entity_event ActorEvent arm: intercept event == 28 on a live guardian/elder_guardian mob id and feed emit::guardian_attack_edge(0, 1, mob_runtime, mob_pos, dim).args() to send_cues (the entities push already proved the 0 -> 1 edge; same intercept shape as MobMeleeSwing). Never raw-forward 28 beside the cue (double attack animation), and drop 28 for an unknown/dead/non-guardian id instead of forwarding a cue-owned event raw.",
    "3. Charge-reset beam clear, verify before assuming: LOS/range loss resets charge to 0 while e.target stays set, and the fire tick also resets to 0. If EXBY's phone test shows the beam visual persisting after a broken charge or after the fire tick, gate the encoder target_eid on e.charge > 0 (guardian/elder only, shulker unchanged) plus MobMetadataDirty on the reset edge; if the client clears on ActorEvent 28 / fire by itself, change nothing. Do NOT clear e.target on charge reset — that would break re-acquire/charge restart, which vanilla keeps.",
    "4. Nothing is replaced: ActorEvent 28 has no other sender today, beam damage (melee + magic split, kb 0.2) and the point-blank drop clear-set (target/angry/charge/look/target_state + MobMetadataDirty) stay exactly as-is. Elder guardian uses the same edge (60t charge); its curse pulse is a separate trigger and must not be merged into this one.",
    "5. Integrator tests (entities/server lanes): guardian acquiring a target in beam range emits exactly one ActorEvent 28 + one MobMetadataDirty across the whole charge, elder likewise at 60t, LOS break mid-charge emits no second 28 and re-charge from 0 emits exactly one more, point-blank normal guardian drops with TARGET_EID -1 resend and no 28. Then EXBY phone-verify: beam draws to the target from charge start, one attack animation/sound, beam ends on fire and on LOS break, elder beam likewise.",
    "6. Only after 1-5 + phone pass, flip in this file in one change: CATALOG \"guardian beam/attack\" Partial -> Wired + note rewrite, delete its PARTIAL_HOOKS entry, drop the GuardianAttack SERVER_READY_EMIT_SITES row (6 -> 5; EmitSite array length updated, emit::guardian_attack_edge becomes a landed site-None constructor added to the emit::call assert list like mob_melee_swing), add \"GuardianAttack\" to WIRED_CUE_TRIGGERS (40 -> 41; partition 41 + 5 + 27 = 73), counts Wired 19 -> 20 / Partial 57 -> 56.",
];

/// Exact blocker for the fourth owed emit,
/// WardenSonicBoom (BH lane 2026-12-16, entities.rs/
/// mob_hostile.rs/server.rs read-only re-grep; this
/// lane owns animations.rs only, so the build below
/// is documented, NOT landed -- the row stays
/// Partial, counts stay Wired 19 / Partial 57 /
/// Missing 17 / ClientDriven 4). Unlike the first
/// three owed triggers the one-shot half already
/// emits live (sound_event mob.warden.sonic_boom +
/// warden_sonic_particles beam line + damage in the
/// entities warden arm); what is absent is everything
/// around it: (a) charge state -- warden_tick_decision
/// fires sonic_boom instantly when anger/range/LOS/
/// cooldown pass and shoot_cooldown=100 collapses
/// vanilla 60t charge + 40t cooldown (mob_hostile
/// WARDEN_SONIC_DURATION/COOLDOWN, sound delay 34t is
/// a dead-pending constant), so there is no interval
/// to hold the pose flag in; (b) the flag channel --
/// mob_metadata_bytes key 92 encodes only ravager
/// STUNNED 83 / ROARING 84, warden SONIC_BOOM 107
/// encodes 0, and PoseState.sonic_boom is the
/// per-player server pose, never a mob channel;
/// (c) the forwarding hop -- nothing outside this
/// file names WardenSonicBoom. The cue itself is
/// ready and now carries the target eye, so it forms
/// sound + the same beam line entities emits today.
pub const WARDEN_SONIC_BOOM_EMIT_BLOCKER: &[&str] = &[
    "1. entities.rs/mob_hostile.rs charge state: split the collapsed cooldown 100 into a 60t sonic charge (entered on the decision.sonic_boom + in-range + prefers-boom edge, SONIC_BOOM flag held for the charge, sound/beam/damage on the +34t fire tick per WARDEN_SONIC_SOUND_DELAY) and a separate 40t cooldown after it. Target death/loss or warden death mid-charge clears the flag (step 2 dirty) and fires nothing; do not keep instant damage beside the charge or the boom lands twice in effect. Persist or deliberately drop charge on reload -- never reload into a stuck flag.",
    "2. entities.rs mob_metadata_bytes key 92: add the warden arm beside ravager -- flags2 |= 1 << (107 - 64) while charging and alive, 0 otherwise (ravager STUNNED/ROARING unchanged, one species arm each). Push MobMetadataDirty only on the flag set and clear edges, never per charging tick. Do NOT wire PoseState.sonic_boom for this: PoseState is per-player in server.rs and no mob reads it.",
    "3. Fire-edge forwarding: on the +34t fire tick entities forwards (runtime, pos, target eye = target.position + 1.62y, dimension) to server apply_entity_event, which feeds emit::warden_sonic_boom(mob_runtime, mob_pos, target_eye, dim).args() to send_cues, replacing BOTH sound_event(e, \"sonic_boom\") and the warden_sonic_particles Particle pushes in the same change (cue forms LevelSoundEvent 436 + the identical chest->eye beam line; stacking either double-plays, and the old plain cue without target eye would have regressed the line to one particle at the warden). Damage/knockback stay exactly as-is, moved to the fire tick by step 1.",
    "4. Audience honesty: cue audience is Nearby, which send_cues approximates as dimension broadcast today (no seer/distance gate) -- the entities Particle arm it replaces broadcasts dimension-filtered with a dim-0 packet byte, so the cue fixes the byte but not the audience. Do not claim seer-only delivery; the far second-client check in step 5 is the symptom test, root fix is the send_cues seer audience, not this trigger.",
    "5. Integrator tests (entities/server lanes): angry warden in range enters charge once (one key-92 set dirty, flag 107 present, no sound/damage before +34t), fire tick emits exactly one sound + one beam line and zero sound_event/Particle duplicates, flag clears with one dirty, next boom no sooner than charge+cooldown, target loss mid-charge clears flag and fires nothing, ravager key 92 unchanged. Then EXBY phone-verify, 2 clients: seer sees charge pose then beam line to the target with one boom sound; far client in same dimension reports whether boom/beam still play (expected today, step 4); nether/end boom carries the real dimension byte, no broken packet.",
    "6. Only after 1-5 + phone pass, flip in this file in one change: CATALOG \"warden sonic boom\" Partial -> Wired + note rewrite, delete its PARTIAL_HOOKS entry, drop the WardenSonicBoom SERVER_READY_EMIT_SITES row (6 -> 5; EmitSite array length updated, emit::warden_sonic_boom becomes a landed site-None constructor added to the emit::call assert list like mob_melee_swing), add \"WardenSonicBoom\" to WIRED_CUE_TRIGGERS (40 -> 41; partition 41 + 5 + 27 = 73), counts Wired 19 -> 20 / Partial 57 -> 56.",
];

/// Exact blocker for the fifth owed emit, Tame
/// (BH lane 2026-12-16, entities.rs/mob_passive.rs/
/// server.rs read-only re-grep; this lane owns
/// animations.rs only, so the build below is
/// documented, NOT landed -- the row stays Partial,
/// counts stay Wired 19 / Partial 57 / Missing 17 /
/// ClientDriven 4). Unlike GuardianAttack there is
/// no intercept to build and unlike SquidInk there
/// are two sites: (a) entities interact_mob
/// wolf/cat/parrot feed attempt (owner none + held
/// in def food, which for wolf/cat is exactly the
/// tame item and for parrot only 4 of the facade's
/// 6 seeds/pods; ConsumeHeld always; success sets
/// owner/persistent/tags, wolf sits + 40hp, and
/// pushes the WRONG ActorEvent 21 love + dirty;
/// fail pushes a basic_smoke Particle, dimension
/// broadcast with a dim-0 packet byte) and (b)
/// horse-family breaking in the rideable arm
/// (horse/donkey/mule/camel, owner none, empty
/// hand/stick; temper roll; success sets owner +
/// WRONG 21 + dirty and falls through to mount,
/// fail bucks + angry sound, returns, and emits no
/// smoke cue at all). Verified traps: ActorEvent
/// 21 is also the legitimate breed/allay-duplicate/
/// allay-give/villager-gift hearts event, so a
/// server intercept of 21 would steal those; the
/// feed arm has no baby guard (mob_passive
/// try_tame Passes babies, and also applies cat
/// collar + parrot sit the entities arm does not --
/// facade interact_passive has no production
/// caller, entities is the live path). The cue
/// itself is ready: plan_cues(Tame) = ActorEvent
/// 7 success / 6 fail SeersAndSelf, built only
/// through guarded emit::tame_attempt.
pub const TAME_EMIT_BLOCKER: &[&str] = &[
    "1. entities.rs interact_mob wolf/cat/parrot feed attempt: capture was_tamed = e.owner.is_some() and baby = e.baby BEFORE the roll (both false on this arm today -- owner-none is in the guard, baby is not: add the !e.baby guard mob_passive try_tame already has, so a baby is not consumed/attempted). On success push EntityEvent::ActorEvent { id: e.runtime_id, event: 7, data: 0 } INSTEAD of event 21; on fail push ActorEvent { event: 6, data: 0 } INSTEAD of the basic_smoke Particle. ConsumeHeld, owner/persistent/tags, wolf sit + max-health and MobMetadataDirty stay exactly as-is, exactly once per consumed feed.",
    "2. entities.rs horse-family breaking (rideable arm): same swap at the temper roll -- success ActorEvent 7 instead of 21 (dirty + mount fall-through unchanged), fail ADD ActorEvent 6 beside the buck velocity + angry sound (keep both; today fail has no cue). was_tamed/baby are already false here (owner-none guard, !e.baby rideable guard); do not add a second roll or re-attempt on the mount fall-through.",
    "3. No server.rs / send_cues change: apply_entity_event's generic ActorEvent arm already broadcast_to_seers(actor_event_packet(id, 7/6, 0)), which is this cue's mob-seers audience (tamer included as a seer). Do NOT intercept ActorEvent 21 in that arm (breed/allay/villager-gift hearts are legitimate 21s) and do NOT also call emit::tame_attempt/send_cues afterwards -- either double-plays or steals love hearts. emit::tame_attempt is the guarded wire reference for the packet/audience, like emit::squid_ink.",
    "4. Adjacent gaps, NOT claimed by this cue and not to be silently folded in: parrot torchflower_seeds/pitcher_pod are facade tame items but absent from the entities def food list, so those attempts never resolve today; cat default collar and parrot ordered-to-sit exist only in mob_passive try_tame (no production caller). Fixing any of these is its own entities change with its own test; the hearts/smoke flip must not claim them. Ocelot is trust, not tame (no owner, no attempt arm) -- no 7/6 for ocelot feeding.",
    "5. Integrator tests (entities lane): untamed adult wolf/cat/parrot feed success emits exactly one ActorEvent 7 and zero 21/Particle, fail exactly one 6 and zero basic_smoke, item consumed once either way; baby feed attempt consumes nothing and emits neither; already-tamed owner feed-heal still emits 60, never 7/6; horse breaking success one 7, fail one 6 + buck + angry sound; breed feed still emits 21. Then EXBY phone-verify, 2 clients: tamer and bystander both see hearts on success / smoke on fail for wolf and horse, no love-hearts double, far non-seer sees nothing.",
    "6. Only after 1-5 + phone pass, flip in this file in one change: CATALOG \"tame hearts/smoke\" Partial -> Wired + note rewrite, delete its PARTIAL_HOOKS entry, drop the Tame SERVER_READY_EMIT_SITES row (6 -> 5; EmitSite array length updated, emit::tame_attempt becomes a landed site-None constructor added to the emit::call assert list like squid_ink), counts Wired 19 -> 20 / Partial 57 -> 56. Do NOT add \"Tame\" to WIRED_CUE_TRIGGERS: that list is send_cues sites only (53 sites / 40 triggers) and this trigger is wired by ActorEvent forwarding, not send_cues.",
];

/// Exact blocker for the sixth owed emit,
/// PotionSplash (BH lane 2026-12-16, entities.rs/
/// server.rs/items.rs read-only re-grep; this lane
/// owns animations.rs only, so the build below is
/// documented, NOT landed -- the row stays Partial,
/// counts stay Wired 19 / Partial 57 / Missing 17 /
/// ClientDriven 4). The land edges both exist:
/// entities projectile-hit `minecraft:splash_potion`
/// (radius PlayerEffect/MobEffect, instant-damage
/// special case) and `minecraft:lingering_potion`
/// (LingeringCloud), and BOTH then push the same
/// unconditional basic_smoke Particle. What is
/// absent is the aux and the channel: (a) aux --
/// server player throw reads held stack.meta,
/// derives effect via potion_kind_from_aux +
/// potion_def, then discards meta (unknown aux
/// still consumes + throws with effect None, unlike
/// the drink arm which refuses); witch throw spawns
/// splash_potion with effect from witch_splash_effect
/// only; Projectile has effect (name/amp/ticks) and
/// NO aux field, SpawnProjectile likewise, so at
/// land time only the effect name survives and
/// entities potion_aux_value(name) collapses
/// long/strong to base (long_swiftness 15 and
/// strong_swiftness 16 both -> 14) and maps
/// resistance (turtle master 37..39),
/// wind_charged/weaving/oozing/infested (43..46)
/// and every no-effect kind to 0 water -- the same
/// loss already in projectile metadata key 36;
/// (b) channel -- there is no EntityEvent::LevelEvent
/// variant and entities cannot reach send_cues; the
/// Particle arm server-side broadcasts
/// spawn_particle_effect_packet (dim-0 byte)
/// dimension-filtered. The cue itself is ready:
/// plan_cues(PotionSplash) = LevelEvent 2002
/// data=aux Nearby, aux domain now 0..=46 in both
/// planner and emit::potion_splash.
pub const POTION_SPLASH_EMIT_BLOCKER: &[&str] = &[
    "1. Carry the aux: add potion_aux: i16 (or Option) to entities Projectile + EntityEvent::SpawnProjectile, default 0. Player throw site stores the held stack.meta it already reads (validate 0..=46 there: unknown aux refuses the throw like the drink arm refuses, never consume+throw a water-looking bottle); witch throw stores the aux of the potion it chose (poison 25 / slowness 17 / weakness 34 / harming 23 / healing 21 / regeneration 28 -- from the chosen kind, not back-derived from the effect name). projectile_metadata_bytes key 36 then writes the carried aux instead of potion_aux_value(effect name), fixing the in-flight bottle colour for long/strong/turtle/etc in the same change.",
    "2. Forward the burst: add EntityEvent::LevelEvent { event: i64, data: i64, position, dimension } (or a PotionSplash-specific variant carrying aux/pos/dim) and, at BOTH entities land arms, push it with event 2002 / data = carried aux INSTEAD of the basic_smoke Particle (stacking both double-plays; fixing only the splash arm leaves lingering smoking). Radius effects, instant-damage credit, LingeringCloud spawn and remove(e) stay exactly as-is, burst exactly once per land, water/no-effect aux 0..4 included (vanilla bursts those too).",
    "3. server.rs apply_entity_event: new arm feeds emit::potion_splash(aux, impact_pos, dim).args() to send_cues (Nearby audience; send_cues approximates Nearby as dimension broadcast today -- do not claim seer/distance gating). Do NOT intercept the basic_smoke Particle name in the Particle arm to recover this edge: blaze charging, tame fail and corpse expiry push the same name legitimately. Do NOT derive aux server-side from anything at land time; the carried aux is the only source.",
    "4. Adjacent gaps, NOT claimed by this cue: turtle-master secondary slowness (items::potion_secondary_effect) is not applied by the splash radius loop today, and splash falloff is a flat <4.0 radius with full duration (items splash falloff helper unused at the land arm). Fixing either is its own entities change; the burst flip must not claim them.",
    "5. Integrator tests (entities/server lanes): throw long_swiftness (15), strong_swiftness (16), turtle_master (37), infested (46) and water (0) splash + one lingering: metadata key 36 carries the exact aux in flight, land emits exactly one LevelEvent 2002 with that data and zero basic_smoke, effects/cloud unchanged; witch throw bursts its chosen aux; unknown-aux stack refuses throw unconsumed. Then EXBY phone-verify, 2 clients: coloured burst matching the thrown potion (long vs strong visibly same colour family, turtle/infested not water-clear), lingering bursts once then cloud ticks, bystander in dimension sees it, no smoke double.",
    "6. Only after 1-5 + phone pass, flip in this file in one change: CATALOG \"potion splash burst\" Partial -> Wired + note rewrite, delete its PARTIAL_HOOKS entry, drop the PotionSplash SERVER_READY_EMIT_SITES row (6 -> 5; EmitSite array length updated, emit::potion_splash becomes a landed site-None constructor added to the emit::call assert list like mob_melee_swing), add \"PotionSplash\" to WIRED_CUE_TRIGGERS (40 -> 41; partition 41 + 5 + 27 = 73), counts Wired 19 -> 20 / Partial 57 -> 56.",
];

/// Landed firework-blast path + phone-verify
/// checklist (BH lane 2026-12-18, entities.rs/
/// server.rs read-only re-grep; this lane owns
/// animations.rs only). The former blocker is
/// resolved: entities carries the Velors rocket
/// (life/lifetime/explosions), pushes
/// `EntityEvent::FireworkBlast` at lifetime expiry
/// and on angled hit before RemoveProjectile, and
/// server `apply_entity_event` plus the attached
/// elytra-rocket expiry arm both `send_cues`
/// FireworkBlast (ActorEvent 25 + blast sound).
/// Trigger is in [`WIRED_CUE_TRIGGERS`]; CATALOG
/// row stays Partial until EXBY phone-verifies.
/// Superseded name kept so older lane notes/links
/// resolve, like [`ELDER_CURSE_EMIT_BLOCKER`].
pub const FIREWORK_BLAST_EMIT_BLOCKER: &[&str] = &[
    "1. LANDED carry + flight: entities Projectile carries the Velors BedrockRocket (life/lifetime/explosions from the launched stack, both player and dispenser sites); generic age>1200 despawn is not a blast.",
    "2. LANDED expiry edge: lifetime crossing and angled-rocket hit push EntityEvent::FireworkBlast exactly once, before RemoveProjectile; attached elytra rockets blast from the server expiry arm.",
    "3. LANDED forward: server apply_entity_event + blast_attached_firework send_cues(CueTrigger::FireworkBlast) -- ActorEvent 25 SeersAndSelf + firework.blast Nearby, dimension broadcast for the non-mob rocket runtime; never an entities ActorEvent push (seen_mobs trap) and never stack emit::firework_blast_edge beside it.",
    "4. Adjacent gaps, NOT claimed by this cue: explosion colours/shapes on the client (ActorEvent 25 may render a default burst -- phone check decides) and dispenser launch cue/aim; each is its own change.",
    "5. Phone-verify, 2 clients: flight-1 and flight-3 rockets blast exactly once at expiry (not at launch, not 60s later), angled hit blasts, attached elytra rocket blasts at expiry, bystander sees burst + hears blast, far/other-dimension client hears nothing, no double blast.",
    "6. Only after the phone pass, flip in this file in one change: CATALOG \"firework launch/blast\" Partial -> Wired + note rewrite, delete its PARTIAL_HOOKS entry, counts Wired 19 -> 20 / Partial 57 -> 56; trigger already in WIRED_CUE_TRIGGERS, partition unchanged.",
];

/// Centre of a block position, the `pos` every block cue
/// wants (server.rs open-coded `+ 0.5` per axis at each
/// `send_cues` site; use this instead of a fourth copy).
/// Adapter swap (BH lane 2026-12-16): delegates to
/// `crate::velors_adapter::bedrock_block_centre`
/// (Velors `Vec3::from_block` + 0.5 in f64), narrowed
/// to f32 only at this Bedrock cue boundary. Identical
/// to the deleted local `pos as f32 + 0.5` for
/// |pos| < 2^23; beyond that the f64 centre rounds to
/// the true centre where the local form rounded the
/// coordinate first (e.g. 16777217 -> 16777218.0, not
/// 16777216.0) — strictly more accurate.
pub fn block_centre(pos: (i32, i32, i32)) -> (f32, f32, f32) {
    let c = crate::velors_adapter::bedrock_block_centre(
        [pos.0, pos.1, pos.2]);
    (c[0] as f32, c[1] as f32, c[2] as f32)
}

/// Stable variant name of a trigger, for integrator
/// logging and for reconciling against
/// [`WIRED_CUE_TRIGGERS`] / [`SERVER_READY_EMIT_SITES`]
/// (both store these exact strings).
pub fn cue_trigger_name(trigger: CueTrigger) -> &'static str {
    match trigger {
        CueTrigger::Crit { .. } => "Crit",
        CueTrigger::PlayerHurt => "PlayerHurt",
        CueTrigger::PlayerDeath => "PlayerDeath",
        CueTrigger::RespawnAppear => "RespawnAppear",
        CueTrigger::ArrowShake => "ArrowShake",
        CueTrigger::ShieldBlocked => "ShieldBlocked",
        CueTrigger::ShieldDisabled => "ShieldDisabled",
        CueTrigger::WakeUp => "WakeUp",
        CueTrigger::SwimStart => "SwimStart",
        CueTrigger::LeverClick { .. } => "LeverClick",
        CueTrigger::NoteBlock { .. } => "NoteBlock",
        CueTrigger::Jukebox { .. } => "Jukebox",
        CueTrigger::DispenserFire => "DispenserFire",
        CueTrigger::XpOrbPickup => "XpOrbPickup",
        CueTrigger::LevelUp => "LevelUp",
        CueTrigger::Bonemeal => "Bonemeal",
        CueTrigger::ElderGuardianCurse => "ElderGuardianCurse",
        CueTrigger::GolemFlower { .. } => "GolemFlower",
        CueTrigger::SquidInk => "SquidInk",
        CueTrigger::SilverfishSpawn => "SilverfishSpawn",
        CueTrigger::DragonDeath => "DragonDeath",
        CueTrigger::WolfShake { .. } => "WolfShake",
        CueTrigger::FishingBubble => "FishingBubble",
        CueTrigger::FishingTease => "FishingTease",
        CueTrigger::FishingBite => "FishingBite",
        CueTrigger::DeathSmoke => "DeathSmoke",
        CueTrigger::TotemPop => "TotemPop",
        CueTrigger::CrossbowCharged => "CrossbowCharged",
        CueTrigger::MilkDrink => "MilkDrink",
        CueTrigger::EatTick => "EatTick",
        CueTrigger::DrinkTick => "DrinkTick",
        CueTrigger::Burp => "Burp",
        CueTrigger::EatStart => "EatStart",
        CueTrigger::BowShoot => "BowShoot",
        CueTrigger::Teleport => "Teleport",
        CueTrigger::BlockDestroy { .. } => "BlockDestroy",
        CueTrigger::Jump => "Jump",
        CueTrigger::WaterSplash => "WaterSplash",
        CueTrigger::FallLand => "FallLand",
        CueTrigger::UseStart { .. } => "UseStart",
        CueTrigger::UseStop { .. } => "UseStop",
        CueTrigger::UseTick { .. } => "UseTick",
        CueTrigger::UseComplete { .. } => "UseComplete",
        CueTrigger::CrossbowShoot => "CrossbowShoot",
        CueTrigger::TridentThrow => "TridentThrow",
        CueTrigger::RiptideSpin { .. } => "RiptideSpin",
        CueTrigger::Barrel { .. } => "Barrel",
        CueTrigger::Piston { .. } => "Piston",
        CueTrigger::TntMinecartPrime => "TntMinecartPrime",
        CueTrigger::WardenSonicBoom { .. } => "WardenSonicBoom",
        CueTrigger::PiglinAdmire => "PiglinAdmire",
        CueTrigger::Emote { .. } => "Emote",
        CueTrigger::MobMeleeSwing => "MobMeleeSwing",
        CueTrigger::DoorToggle { .. } => "DoorToggle",
        CueTrigger::BellRing { .. } => "BellRing",
        CueTrigger::ConduitPulse { .. } => "ConduitPulse",
        CueTrigger::FireworkLaunch => "FireworkLaunch",
        CueTrigger::FireworkBlast => "FireworkBlast",
        CueTrigger::BoatRow { .. } => "BoatRow",
        CueTrigger::FishingCast => "FishingCast",
        CueTrigger::FishingReel => "FishingReel",
        CueTrigger::ItemPickupPop => "ItemPickupPop",
        CueTrigger::PotionSplash { .. } => "PotionSplash",
        CueTrigger::Tame { .. } => "Tame",
        CueTrigger::VillagerMood { .. } => "VillagerMood",
        CueTrigger::GuardianAttack => "GuardianAttack",
        CueTrigger::PressurePlateClick { .. } => "PressurePlateClick",
        CueTrigger::CrossbowStage { .. } => "CrossbowStage",
        CueTrigger::GoatHornVariant { .. } => "GoatHornVariant",
        CueTrigger::RavagerRoar => "RavagerRoar",
        CueTrigger::PlayerSwing => "PlayerSwing",
        CueTrigger::MilkComplete { .. } => "MilkComplete",
        CueTrigger::BlockPlace { .. } => "BlockPlace",
    }
}

/// One ready-to-send emit: the exact argument tuple of
/// server.rs `send_cues(trigger, runtime, pos, dim,
/// self_addr)`, built by an [`emit`] constructor so the
/// integrator cannot transpose runtime/pos/dim or forget
/// `self_addr` on a SelfOnly cue. Integrator shape:
///
/// ```ignore
/// if let Some(call) =
///     animations::emit::squid_ink(rt, pos, dim) {
///     let (t, r, pos, dim, addr) = call.args();
///     self.send_cues(t, r, pos, dim, addr);
/// }
/// ```
///
/// Building an `EmitCall` sends nothing; wiring is the
/// server.rs call above, still owed for the 6 sites
/// in [`SERVER_READY_EMIT_SITES`].
#[derive(Clone, Copy, Debug)]
pub struct EmitCall {
    // Private on purpose: an `emit` constructor is the
    // only way to build one, so its guards (edge, variant
    // range, required addr, runtime/pos/dim validity, site
    // match) cannot be forged or mutated away afterwards.
    trigger: CueTrigger,
    runtime: i64,
    pos: (f32, f32, f32),
    dim: i32,
    self_addr: Option<std::net::SocketAddr>,
    /// The ready-site row this call satisfies, from
    /// [`SERVER_READY_EMIT_SITES`],
    /// [`EVENT_READY_EMIT_SITES`] or
    /// [`CONDITIONAL_READY_EMIT_SITES`] (guard + replace
    /// rule travel with it); `None` only for a landed
    /// constructor whose row left its table
    /// (goat_horn_variant / shield_blocked /
    /// milk_complete / door_toggle_edge / ravager_roar
    /// / elder_guardian_curse / mob_melee_swing /
    /// firework_blast_edge).
    site: Option<&'static EmitSite>,
}

/// `f32` is not `Eq`, so equality cannot be derived.
/// Compare `pos` by bit pattern instead: this is a
/// total (reflexive) equality — identical NaN payloads
/// are equal and `+0.0` differs from `-0.0` — while
/// every other field keeps its derived comparison and
/// the public `pos: (f32, f32, f32)` shape is unchanged.
impl PartialEq for EmitCall {
    fn eq(&self, other: &Self) -> bool {
        self.trigger == other.trigger
            && self.runtime == other.runtime
            && self.pos.0.to_bits() == other.pos.0.to_bits()
            && self.pos.1.to_bits() == other.pos.1.to_bits()
            && self.pos.2.to_bits() == other.pos.2.to_bits()
            && self.dim == other.dim
            && self.self_addr == other.self_addr
            && self.site == other.site
    }
}

impl Eq for EmitCall {}

impl EmitCall {
    pub fn trigger(&self) -> CueTrigger { self.trigger }
    pub fn runtime(&self) -> i64 { self.runtime }
    pub fn pos(&self) -> (f32, f32, f32) { self.pos }
    pub fn dim(&self) -> i32 { self.dim }
    pub fn self_addr(&self) -> Option<std::net::SocketAddr> {
        self.self_addr
    }
    pub fn site(&self) -> Option<&'static EmitSite> {
        self.site
    }

    /// Destructure into `send_cues` argument order.
    pub fn args(self) -> (CueTrigger, i64, (f32, f32, f32),
                          i32, Option<std::net::SocketAddr>) {
        (self.trigger, self.runtime, self.pos, self.dim,
         self.self_addr)
    }

    /// Packets `send_cues` will plan for this call
    /// (assert/log before wiring; sends nothing).
    /// Planned in the call's own dim, so a particle
    /// cue (WardenSonicBoom) carries the right
    /// dimension byte; planned through
    /// [`send_cues_plan`], the same surface
    /// `send_cues` must use with its dim argument,
    /// so this preview cannot drift from the send.
    pub fn cues(&self) -> Vec<AnimCue> {
        send_cues_plan(self.trigger, self.runtime,
                       self.pos, self.dim,
                       self.self_addr)
    }
}

/// Typed constructors for the 6
/// [`SERVER_READY_EMIT_SITES`]
/// (tnt_minecart_prime_edge returns `None` without
/// the unprimed -> primed flip), the 9
/// [`EVENT_READY_EMIT_SITES`]
/// (arrow_shake_edge returns `None` without a
/// lodged-count increase, golem_flower_edge /
/// wolf_shake_edge without a state flip,
/// fishing_bubble_edge /
/// fishing_tease_edge / fishing_bite_edge without
/// their in-water phase-window / catch_tick
/// crossings), the 3
/// [`CONDITIONAL_READY_EMIT_SITES`] (each `None`
/// until its precondition is proven) plus the landed
/// goat_horn_variant / shield_blocked / milk_complete
/// / door_toggle_edge / ravager_roar /
/// elder_guardian_curse / mob_melee_swing /
/// firework_blast_edge (site None).
/// The 10
/// DirectPacketBypass + 5
/// SupersededPlanner triggers deliberately have NO
/// constructor here: their packet already goes out
/// on another path and a typed emit would only
/// invite double-play. Each encodes
/// what the deleted string template only described:
/// runtime 0 for block/level cues, block centre for
/// door toggles, a required addr for the SelfOnly elder
/// curse, and `None` where the guard cannot fire (door
/// state unchanged / variant out of range) or the input
/// cannot form a valid packet (actor runtime <= 0 —
/// negative ids sign-extend into a bogus varuint —
/// non-finite pos, dim outside 0..=2, potion aux
/// outside 0..=46).
/// `None` means send nothing; never fall back to a raw
/// `send_cues` with the same values. Entities-origin
/// sites still need one forwarded `EntityEvent` variant
/// each — entities.rs cannot reach `send_cues`; call
/// these in the `apply_entity_event` arm.
pub mod emit {
    use super::{CueTrigger, EmitCall, block_centre,
                 conditional_ready_emit_site,
                 event_ready_emit_site,
                 server_ready_emit_site};
    use std::net::SocketAddr;

    fn valid(pos: (f32, f32, f32), dim: i32) -> bool {
        // Same 2^28 wire limit as plan_cues: beyond
        // it the PlaySound/block-pos casts saturate.
        const POS_WIRE_LIMIT: f32 = 268_435_456.0;
        pos.0.is_finite() && pos.1.is_finite()
            && pos.2.is_finite()
            && pos.0.abs() < POS_WIRE_LIMIT
            && pos.1.abs() < POS_WIRE_LIMIT
            && pos.2.abs() < POS_WIRE_LIMIT
            && (0..=2).contains(&dim)
    }

    /// Actor cue: runtime must be a live actor id (> 0).
    fn actor(trigger: CueTrigger, runtime: i64,
             pos: (f32, f32, f32), dim: i32,
             self_addr: Option<SocketAddr>)
        -> Option<EmitCall>
    {
        if runtime <= 0 || !valid(pos, dim) {
            return None;
        }
        Some(call(trigger, runtime, pos, dim, self_addr))
    }

    fn call(trigger: CueTrigger, runtime: i64,
            pos: (f32, f32, f32), dim: i32,
            self_addr: Option<SocketAddr>) -> EmitCall {
        let name = super::cue_trigger_name(trigger);
        // Site-None assert list first: only landed
        // triggers with a real production send_cues
        // caller may lack a ready-site row, and they
        // are exactly the constructors production
        // calls (mob melee, shield block, door
        // toggle, ...), so resolving them by match
        // skips the 6+9+3-row table scans that could
        // only miss for them. No weakening: every
        // other name still scans all three tables
        // and a constructor without a row is still a
        // table bug, not a free emit. Landing a
        // trigger still means dropping its table row
        // and adding its name to this list, one edit.
        let site = match name {
            "GoatHornVariant" | "ShieldBlocked"
            | "MilkComplete" | "DoorToggle"
            | "RavagerRoar" | "ElderGuardianCurse"
            | "MobMeleeSwing" | "FireworkBlast" => None,
            _ => {
                let site = server_ready_emit_site(name)
                    .or_else(|| event_ready_emit_site(name))
                    .or_else(||
                        conditional_ready_emit_site(name));
                assert!(site.is_some(),
                        "emit constructor without \
                         emit site: {name}");
                site
            }
        };
        EmitCall { trigger, runtime, pos, dim,
                    self_addr, site }
    }

    /// Squid/glow-squid hurt edge; replaces the
    /// ink_particle/glow_ink_particle Particle event.
    pub fn squid_ink(runtime: i64, pos: (f32, f32, f32),
                     dim: i32) -> Option<EmitCall> {
        actor(CueTrigger::SquidInk, runtime, pos, dim, None)
    }

    /// Redstone/mob door, trapdoor or fence-gate flip.
    /// `None` when `was_open == open` (no edge, no spam)
    /// or `variant` is not 0 door / 1 trapdoor / 2 gate.
    /// Hand use already sounds server-side: never call
    /// this there.
    pub fn door_toggle_edge(
        was_open: bool, open: bool, variant: u8,
        block_pos: (i32, i32, i32), dim: i32,
    ) -> Option<EmitCall> {
        // Centre must pass the same wire limit as
        // every other constructor: an extreme block
        // pos is past 2^28 and its cue cannot travel.
        let centre = block_centre(block_pos);
        if was_open == open || variant > 2
            || !valid(centre, dim) {
            return None;
        }
        Some(call(CueTrigger::DoorToggle { open, variant },
                  0, centre, dim, None))
    }

    /// TNT-minecart ignite edge. `None` unless the
    /// cart flips unprimed -> primed
    /// (`was_primed == false && primed == true`): a
    /// powered activator rail is a per-tick level, so
    /// a plain constructor called from the vehicle
    /// tick would spam ActorEvent 31 + fuse hiss on
    /// every tick of the 80t burn, and re-priming a
    /// burning cart must send nothing. No cart fuse
    /// state exists yet — build order in
    /// [`super::TNT_MINECART_PRIME_BLOCKER`]; IGNITED
    /// metadata while it burns is part of that build,
    /// not of this cue.
    pub fn tnt_minecart_prime_edge(
        was_primed: bool, primed: bool,
        runtime: i64, pos: (f32, f32, f32), dim: i32,
    ) -> Option<EmitCall> {
        if was_primed || !primed {
            return None;
        }
        actor(CueTrigger::TntMinecartPrime, runtime, pos,
              dim, None)
    }

    /// Mob melee/special strike edge (ActorEvent 4,
    /// never Animate 1). LANDED 2026-12-16: server
    /// apply_entity_event intercepts the single
    /// entities melee ActorEvent 4 (data 0, live mob)
    /// and sends this instead of the raw forward;
    /// site() is None, row stays Partial until phone
    /// verify. Nonzero-data 4 forwards raw server-side
    /// and must never be routed here.
    pub fn mob_melee_swing(runtime: i64,
                           pos: (f32, f32, f32),
                           dim: i32) -> Option<EmitCall> {
        actor(CueTrigger::MobMeleeSwing, runtime, pos, dim,
              None)
    }

    /// Guardian beam-start edge. `None` unless the
    /// charge flips 0 -> 1 (`prev_charge == 0 &&
    /// next_charge == 1`): the guardian arm runs per
    /// tick for the whole 80t/60t charge, so a plain
    /// constructor called from that arm would spam
    /// ActorEvent 28 on every charging tick, and the
    /// fire/reset ticks (next_charge 0) must send
    /// nothing. Beam-start MobMetadataDirty
    /// (TARGET_EID key 6, already fixed
    /// entities-side) is part of the landing build
    /// in [`super::GUARDIAN_ATTACK_EMIT_BLOCKER`],
    /// not of this cue.
    pub fn guardian_attack_edge(
        prev_charge: i32, next_charge: i32,
        runtime: i64, pos: (f32, f32, f32), dim: i32,
    ) -> Option<EmitCall> {
        if prev_charge != 0 || next_charge != 1 {
            return None;
        }
        actor(CueTrigger::GuardianAttack, runtime, pos, dim,
              None)
    }

    /// Elder-guardian curse ghost, once per cursed
    /// player. Addr is required, not optional: the cue
    /// is SelfOnly and `send_cues` silently drops it
    /// without one. LANDED 2026-12-16: entities pushes
    /// ActorEvent 35 on the cursed player id, server
    /// apply_entity_event resolves that player and
    /// calls this -> send_cues (same-tick dedupe per
    /// player); site() is None, row stays Partial
    /// until phone verify. Do NOT also forward
    /// [`super::ElderCurseCue`] beside that path.
    pub fn elder_guardian_curse(
        player_runtime: i64, player_pos: (f32, f32, f32),
        dim: i32, player_addr: SocketAddr,
    ) -> Option<EmitCall> {
        actor(CueTrigger::ElderGuardianCurse, player_runtime,
              player_pos, dim, Some(player_addr))
    }

    /// Ravager roar edge (either of the two roar
    /// sites, deduped); replaces wrong ActorEvent 62
    /// at both, keeps one roar sound_event.
    pub fn ravager_roar(runtime: i64, pos: (f32, f32, f32),
                        dim: i32) -> Option<EmitCall> {
        actor(CueTrigger::RavagerRoar, runtime, pos, dim,
              None)
    }

    /// Warden sonic-boom fire edge; replaces BOTH
    /// the sound_event and the sonic_explosion beam
    /// line (cue carries target eye and forms sound
    /// + the same chest->eye line). `None` for a
    /// degenerate target eye (at the chest, no beam
    /// direction) or a non-finite/past-wire-limit
    /// target. No charge state or key-92 warden arm
    /// exists yet -- build order in
    /// [`super::WARDEN_SONIC_BOOM_EMIT_BLOCKER`]; the
    /// SONIC_BOOM flag is mob metadata, not
    /// PoseState (per-player).
    pub fn warden_sonic_boom(runtime: i64,
                             pos: (f32, f32, f32),
                             target_eye: (f32, f32, f32),
                             dim: i32) -> Option<EmitCall> {
        if !valid(target_eye, dim) {
            return None;
        }
        // The planner only ever sees the millis eye,
        // so the degenerate check must run on the
        // rounded eye it will plan from, not the raw
        // f32 eye: a target a fraction of a milliblock
        // off the chest passed a raw len check, rounded
        // onto the chest, and this constructor returned
        // Some for a call whose cues() plan empty.
        let target_eye_millis = (
            (target_eye.0 as f64 * 1000.0).round() as i64,
            (target_eye.1 as f64 * 1000.0).round() as i64,
            (target_eye.2 as f64 * 1000.0).round() as i64);
        let target = (
            target_eye_millis.0 as f64 / 1000.0,
            target_eye_millis.1 as f64 / 1000.0,
            target_eye_millis.2 as f64 / 1000.0);
        let delta = (target.0 - pos.0 as f64,
                     target.1 - (pos.1 as f64 + 1.6),
                     target.2 - pos.2 as f64);
        let len = (delta.0 * delta.0 + delta.1 * delta.1
                   + delta.2 * delta.2).sqrt();
        if !len.is_finite() || len < 1e-5 {
            return None;
        }
        actor(CueTrigger::WardenSonicBoom {
                  target_eye_millis },
              runtime, pos, dim, None)
    }

    /// Tame attempt resolved on an untamed adult,
    /// exactly once either way; replaces WRONG
    /// ActorEvent 21 / basic_smoke / nothing at the
    /// two entities sites (TAME_EMIT_BLOCKER).
    /// `was_tamed` / `baby` encode the mob_passive
    /// `try_tame` Pass rule: an already-tamed mob fed
    /// to heal and a baby are never a tame attempt,
    /// so they must never form hearts/smoke here.
    pub fn tame_attempt(was_tamed: bool, baby: bool,
                        success: bool, runtime: i64,
                        pos: (f32, f32, f32), dim: i32)
        -> Option<EmitCall>
    {
        if was_tamed || baby {
            return None;
        }
        actor(CueTrigger::Tame { success }, runtime, pos,
              dim, None)
    }

    /// Splash/lingering potion land edge, `aux` = the
    /// thrown stack's real potion_type aux
    /// (0..=super::POTION_AUX_MAX; never derive it
    /// from the effect name at land time, that
    /// collapses long/strong and zeroes turtle
    /// master etc. -- POTION_SPLASH_EMIT_BLOCKER);
    /// replaces basic_smoke at both land arms.
    pub fn potion_splash(aux: i64, impact_pos: (f32, f32, f32),
                         dim: i32) -> Option<EmitCall> {
        if !(0..=super::POTION_AUX_MAX).contains(&aux)
            || !valid(impact_pos, dim) {
            return None;
        }
        Some(call(CueTrigger::PotionSplash { aux }, 0,
                  impact_pos, dim, None))
    }

    /// Rocket lifetime crossing, before
    /// RemoveProjectile. LANDED 2026-12-18: entities
    /// forwards EntityEvent::FireworkBlast at expiry
    /// / angled hit and the server attached-rocket
    /// arm send_cues the raw trigger; site() is None,
    /// row stays Partial until phone verify. This
    /// constructor is the edge reference -- never
    /// stack it beside those sends.
    /// Edge-guarded like tnt_minecart_prime_edge:
    /// `None` unless `prev_life < lifetime <= life`
    /// with a real lifetime, so a caller ticking past
    /// expiry cannot blast every tick and a despawn/
    /// hit path cannot blast a rocket that never
    /// reached its lifetime.
    pub fn firework_blast_edge(prev_life: i64,
                               life: i64,
                               lifetime: i64,
                               runtime: i64,
                               pos: (f32, f32, f32),
                               dim: i32)
        -> Option<EmitCall> {
        if lifetime <= 0 || prev_life >= lifetime
            || life < lifetime {
            return None;
        }
        actor(CueTrigger::FireworkBlast, runtime, pos, dim,
              None)
    }

    /// Shield fully blocked a fresh hit (ActorEvent 81
    /// + shield sound, SeersAndSelf). Addr required so
    /// the blocker is in the audience exactly once.
    /// LANDED 2026-12-16: damage_player_from caller
    /// sends this instead of the old self-only 81+sound;
    /// site() is None, row stays Partial until phone
    /// verify. Gate on hurt_anim(..) == ShieldBlocked.
    pub fn shield_blocked(
        runtime: i64, pos: (f32, f32, f32), dim: i32,
        addr: SocketAddr,
    ) -> Option<EmitCall> {
        actor(CueTrigger::ShieldBlocked, runtime, pos,
              dim, Some(addr))
    }

    /// Milk finished: CompletedUsingItem (SelfOnly) +
    /// ActorEvent 78 (SeersAndSelf) + burp (Nearby),
    /// instead of UseComplete{Drink} in the milk
    /// branch only. Addr required: without it the
    /// SelfOnly completion cue is silently dropped and
    /// the local drink animation never ends. LANDED
    /// 2026-12-16 in complete_eating; site() is None,
    /// row stays Partial until phone verify.
    pub fn milk_complete(
        item_network_id: i16, use_method: i32,
        runtime: i64, pos: (f32, f32, f32), dim: i32,
        addr: SocketAddr,
    ) -> Option<EmitCall> {
        if item_network_id < 0 || use_method < 0 {
            return None;
        }
        actor(CueTrigger::MilkComplete {
                  item_network_id, use_method },
              runtime, pos, dim, Some(addr))
    }

    /// Lodged-arrow shake edge (ActorEvent 39 on
    /// the mob runtime), once per newly lodged
    /// arrow: `None` unless the mob's lodged count
    /// increases (`lodged > prev_lodged`). No
    /// stick-in-mob state exists yet (mob hit
    /// removes the arrow, in_ground is a block
    /// hit), so a plain constructor invited 39 on
    /// any hit -- or per tick once a count exists,
    /// since lodged is a level. Equal counts,
    /// decay/expiry decreases, and removal cleanup
    /// all refuse. Landing is an entities
    /// ActorEvent 39 push beside MobDamage (mob is
    /// in seen_mobs); this constructor is the wire
    /// reference, never a send_cues stacked beside
    /// it ([`super::ARROW_SHAKE_EMIT_BLOCKER`]).
    pub fn arrow_shake_edge(
        prev_lodged: u32, lodged: u32,
        runtime: i64, pos: (f32, f32, f32), dim: i32,
    ) -> Option<EmitCall> {
        if lodged <= prev_lodged {
            return None;
        }
        actor(CueTrigger::ArrowShake, runtime, pos, dim,
              None)
    }

    /// Corpse-expiry poof edge (ActorEvent 61 on
    /// the mob runtime), once per corpse: `None`
    /// unless a non-instant corpse crosses expiry
    /// (`prev_death_ticks < duration::DEATH_CORPSE
    /// <= death_ticks`, 20t). tick_corpse already
    /// emits its basic_smoke + RemoveMob once, but
    /// a plain constructor invited 61 on any dead
    /// level tick, on the instant crystal/despawn/
    /// no-def removals (`instant`, death_ticks set
    /// straight to DEATH_TICKS -- those must never
    /// poof), and after RemoveMob cleared
    /// seen_mobs. Landing is an entities
    /// ActorEvent 61 push replacing the Particle
    /// in tick_corpse, BEFORE RemoveMob (mob is
    /// in seen_mobs until then); this constructor
    /// is the wire reference, never a send_cues
    /// stacked beside it
    /// ([`super::DEATH_SMOKE_EMIT_BLOCKER`]). The
    /// ActorEvent 3 death half is already wired
    /// and its row stays Wired either way.
    pub fn death_smoke_edge(
        prev_death_ticks: u32, death_ticks: u32,
        instant: bool,
        runtime: i64, pos: (f32, f32, f32), dim: i32,
    ) -> Option<EmitCall> {
        let expiry = super::duration::DEATH_CORPSE as u32;
        if instant || prev_death_ticks >= expiry
            || death_ticks < expiry {
            return None;
        }
        actor(CueTrigger::DeathSmoke, runtime, pos, dim,
              None)
    }

    /// Dragon death-start edge (ActorEvent 37,
    /// Nearby), replacing the generic ActorEvent 3 on
    /// the kill_mob ender_dragon arm.
    pub fn dragon_death(runtime: i64,
                        pos: (f32, f32, f32),
                        dim: i32) -> Option<EmitCall> {
        actor(CueTrigger::DragonDeath, runtime, pos, dim,
              None)
    }

    /// Shared fishing-approach phase crossing:
    /// `Some` only when the hook is in water and
    /// the tick crosses into the half-open phase
    /// window `[catch_tick - lead, catch_tick -
    /// next_lead)` (`next_lead` 0 = up to the bite).
    /// Already-in-window, dry, unset catch_tick,
    /// a jump over the whole window, and at/past
    /// catch_tick all refuse, so one catch_tick
    /// yields at most one bubble and one tease.
    fn fishing_approach_crossing(
        prev_tick: u64, tick: u64,
        catch_tick: Option<u64>, in_water: bool,
        lead: u64, next_lead: u64,
    ) -> bool {
        let Some(catch_tick) = catch_tick else {
            return false;
        };
        if !in_water || lead <= next_lead {
            return false;
        }
        let start = catch_tick.saturating_sub(lead);
        let end = catch_tick.saturating_sub(next_lead);
        prev_tick < start && tick >= start && tick < end
    }

    /// Fish approaching the hook, bubble phase edge
    /// (ActorEvent 11 on the hook runtime), once per
    /// catch_tick: `None` unless in water and the
    /// tick crosses into `[catch_tick -
    /// duration::FISH_BUBBLE_LEAD, catch_tick -
    /// duration::FISH_TEASE_LEAD)`. No approach
    /// state exists in entities (only the
    /// never-cleared catch_tick), so a plain
    /// constructor called on a per-tick "near" level
    /// would spam ActorEvent 11 for the whole
    /// approach. Forward the edge to server
    /// `send_cues`, never entities ActorEvent
    /// forwarding (hook runtime not in seen_mobs;
    /// [`super::FISHING_APPROACH_EMIT_BLOCKER`]).
    pub fn fishing_bubble_edge(
        prev_tick: u64, tick: u64,
        catch_tick: Option<u64>, in_water: bool,
        hook_runtime: i64, pos: (f32, f32, f32),
        dim: i32,
    ) -> Option<EmitCall> {
        if !fishing_approach_crossing(
            prev_tick, tick, catch_tick, in_water,
            super::duration::FISH_BUBBLE_LEAD,
            super::duration::FISH_TEASE_LEAD) {
            return None;
        }
        actor(CueTrigger::FishingBubble, hook_runtime,
              pos, dim, None)
    }

    /// Fish teasing the hook, tease phase edge
    /// (ActorEvent 14 on the hook runtime), once per
    /// catch_tick: `None` unless in water and the
    /// tick crosses into `[catch_tick -
    /// duration::FISH_TEASE_LEAD, catch_tick)`. A
    /// jump over the bubble window fires tease
    /// only; a jump past catch_tick fires neither
    /// approach cue (bite only). Same send_cues
    /// forwarding trap as fishing_bubble_edge.
    pub fn fishing_tease_edge(
        prev_tick: u64, tick: u64,
        catch_tick: Option<u64>, in_water: bool,
        hook_runtime: i64, pos: (f32, f32, f32),
        dim: i32,
    ) -> Option<EmitCall> {
        if !fishing_approach_crossing(
            prev_tick, tick, catch_tick, in_water,
            super::duration::FISH_TEASE_LEAD, 0) {
            return None;
        }
        actor(CueTrigger::FishingTease, hook_runtime,
              pos, dim, None)
    }

    /// Bite edge at catch_tick (ActorEvent 13 on the
    /// hook runtime), once per bite. Edge-guarded
    /// like firework_blast_edge: `None` unless the
    /// hook is in water and the tick crosses
    /// catch_tick (`prev_tick < catch_tick <= tick`),
    /// because entities sets catch_tick once and
    /// never clears it -- a plain constructor called
    /// from the projectile tick on the level
    /// `tick >= catch_tick` would spam ActorEvent 13
    /// every tick until reel, and a dry/unset hook
    /// must never bite. Forward the edge to server
    /// `send_cues`, never entities ActorEvent
    /// forwarding (hook runtime not in seen_mobs;
    /// [`super::FISHING_BITE_EMIT_BLOCKER`]).
    pub fn fishing_bite_edge(
        prev_tick: u64, tick: u64,
        catch_tick: Option<u64>, in_water: bool,
        hook_runtime: i64, pos: (f32, f32, f32),
        dim: i32,
    ) -> Option<EmitCall> {
        let catch_tick = catch_tick?;
        if !in_water || prev_tick >= catch_tick
            || tick < catch_tick {
            return None;
        }
        actor(CueTrigger::FishingBite, hook_runtime,
              pos, dim, None)
    }

    /// Iron-golem flower offer flip. `None` when
    /// `was_offering == offering` (no edge, no spam);
    /// offer = ActorEvent 19, withdraw = 20. No
    /// offer-flower goal exists yet — build it first.
    pub fn golem_flower_edge(
        was_offering: bool, offering: bool,
        runtime: i64, pos: (f32, f32, f32), dim: i32,
    ) -> Option<EmitCall> {
        if was_offering == offering {
            return None;
        }
        actor(CueTrigger::GolemFlower { offer: offering },
              runtime, pos, dim, None)
    }

    /// Silverfish spawn wiggle (ActorEvent 27) on the
    /// NEW mob's runtime, at its spawn edge.
    pub fn silverfish_spawn(runtime: i64,
                            pos: (f32, f32, f32),
                            dim: i32) -> Option<EmitCall> {
        actor(CueTrigger::SilverfishSpawn, runtime, pos,
              dim, None)
    }

    /// Wet-wolf shake flip. `None` when
    /// `was_shaking == shaking`; start = ActorEvent 8,
    /// stop = 79 after duration::WOLF_SHAKE. No
    /// wet/shake goal exists yet — build it first.
    pub fn wolf_shake_edge(
        was_shaking: bool, shaking: bool,
        runtime: i64, pos: (f32, f32, f32), dim: i32,
    ) -> Option<EmitCall> {
        if was_shaking == shaking {
            return None;
        }
        actor(CueTrigger::WolfShake { stop: !shaking },
              runtime, pos, dim, None)
    }

    /// Piglin admire state flip (pose-only, zero
    /// cues). `None` when `was_admiring == admiring`.
    /// A `Some` only marks the edge: the integrator
    /// sets `PoseState.admiring` to the new state and
    /// broadcasts it — feeding `args()` to `send_cues`
    /// sends nothing, by design. Blocked on the mob
    /// metadata key-92 encoder (hard-coded 0 today).
    pub fn piglin_admire_edge(
        was_admiring: bool, admiring: bool,
        runtime: i64, pos: (f32, f32, f32), dim: i32,
    ) -> Option<EmitCall> {
        if was_admiring == admiring {
            return None;
        }
        actor(CueTrigger::PiglinAdmire, runtime, pos,
              dim, None)
    }

    /// Block-place sound fallback. `None` unless a
    /// 2-client phone test has PROVEN non-placers hear
    /// nothing from UpdateBlock alone
    /// (`phone_proved_silent`) and `sound` is a real
    /// place-sound name. Addr required: the cue is
    /// SeersNotSelf and `send_cues` cannot exclude
    /// the placer (who predicted the sound) without
    /// it. Runtime 0, block centre, like door_toggle.
    pub fn block_place_fallback(
        phone_proved_silent: bool, sound: &'static str,
        block_pos: (i32, i32, i32), dim: i32,
        placer_addr: SocketAddr,
    ) -> Option<EmitCall> {
        let centre = block_centre(block_pos);
        if !phone_proved_silent
            || !super::valid_wire_name(sound)
            || !valid(centre, dim) {
            return None;
        }
        Some(call(CueTrigger::BlockPlace { sound }, 0,
                  centre, dim, Some(placer_addr)))
    }

    /// Mob jump-start (ActorEvent 1). `None` for
    /// players (movement sync + client prediction
    /// cover them; sending would double the jump) and
    /// for non-upward `vy` (ledge fall is not a jump).
    /// Phone-verify mobs need this before landing.
    pub fn mob_jump(
        mob: bool, vy: f32, runtime: i64,
        pos: (f32, f32, f32), dim: i32,
    ) -> Option<EmitCall> {
        if !mob || !vy.is_finite() || vy <= 0.0 {
            return None;
        }
        actor(CueTrigger::Jump, runtime, pos, dim, None)
    }

    /// Goat-horn use with the held stack's real
    /// instrument variant 0..=7 (`None` outside it).
    /// LANDED 2026-12-16: server goat_horn arm sends
    /// this INSTEAD of the UseStart horn cue
    /// (begin_use_cue skips that send), so no double
    /// toot; site() is None, row stays Partial until
    /// EXBY phone-verifies.
    pub fn goat_horn_variant(
        variant: u8, runtime: i64, pos: (f32, f32, f32),
        dim: i32, addr: SocketAddr,
    ) -> Option<EmitCall> {
        if variant > 7 {
            return None;
        }
        actor(CueTrigger::GoatHornVariant { variant },
              runtime, pos, dim, Some(addr))
    }
}

/// Elder-guardian curse cue descriptor: the cursed
/// PLAYER's runtime/pos/dim, with no `SocketAddr`
/// (entities never sees one, and
/// [`emit::elder_guardian_curse`] requires one because
/// both cues are `SelfOnly`). SUPERSEDED as the
/// production path 2026-12-16: entities forwards the
/// raw player-id ActorEvent 35 and server
/// apply_entity_event resolves the player and calls
/// [`emit::elder_guardian_curse`] directly. This
/// validated descriptor + [`elder_curse_coalesce`]
/// stay as tested API only, zero production callers;
/// wiring them beside the landed path would double-
/// ghost. Checklist: [`ELDER_CURSE_PHONE_VERIFY`].
/// Building one sends nothing; row stays Partial.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElderCurseCue {
    player_runtime: i64,
    player_pos: (f32, f32, f32),
    dim: i32,
}

impl ElderCurseCue {
    /// Validated constructor: same guards as
    /// [`emit::elder_guardian_curse`] minus the addr
    /// (player runtime > 0, finite pos inside the
    /// 2^28 wire limit, dim 0..=2). `None` means
    /// forward nothing — never fall back to a raw
    /// ActorEvent on the elder or the player.
    pub fn new(player_runtime: i64,
               player_pos: (f32, f32, f32), dim: i32)
        -> Option<Self>
    {
        const POS_WIRE_LIMIT: f32 = 268_435_456.0;
        if player_runtime <= 0
            || !(0..=2).contains(&dim)
            || !player_pos.0.is_finite()
            || !player_pos.1.is_finite()
            || !player_pos.2.is_finite()
            || player_pos.0.abs() >= POS_WIRE_LIMIT
            || player_pos.1.abs() >= POS_WIRE_LIMIT
            || player_pos.2.abs() >= POS_WIRE_LIMIT {
            return None;
        }
        Some(Self { player_runtime, player_pos, dim })
    }

    /// Entities form: `PlayerView.position` is f64
    /// (`DVec3`); narrow to the f32 cue pos here so
    /// the cast (and its NaN / overflow-to-inf
    /// rejection in [`ElderCurseCue::new`]) lives in
    /// one place, not at every forward site.
    pub fn from_entities(player_runtime: i64,
                         player_pos: [f64; 3], dim: i32)
        -> Option<Self>
    {
        Self::new(player_runtime,
                  (player_pos[0] as f32,
                   player_pos[1] as f32,
                   player_pos[2] as f32), dim)
    }

    pub fn player_runtime(&self) -> i64 {
        self.player_runtime
    }
    pub fn player_pos(&self) -> (f32, f32, f32) {
        self.player_pos
    }
    pub fn dim(&self) -> i32 { self.dim }
    pub fn trigger(&self) -> CueTrigger {
        CueTrigger::ElderGuardianCurse
    }
    /// Runtime whose addr the server must resolve for
    /// the SelfOnly audience: the cursed player.
    pub fn self_player(&self) -> i64 {
        self.player_runtime
    }

    /// Forwarded-cue tuple `(trigger, runtime, pos,
    /// dim, self_player)` for a generic entities ->
    /// server cue variant; `self_player` is how the
    /// server finds the addr entities cannot carry.
    pub fn forwarded(&self)
        -> (CueTrigger, i64, (f32, f32, f32), i32,
            Option<i64>)
    {
        (self.trigger(), self.player_runtime,
         self.player_pos, self.dim,
         Some(self.self_player()))
    }

    /// Server side: attach the resolved player addr
    /// and build the exact `send_cues` call
    /// (ActorEvent 35 + curse sound, both SelfOnly,
    /// on the player — never the elder). Re-validates
    /// through [`emit::elder_guardian_curse`], so a
    /// descriptor that somehow went stale still
    /// cannot form a bogus packet.
    pub fn resolve(&self,
                   player_addr: std::net::SocketAddr)
        -> Option<EmitCall>
    {
        emit::elder_guardian_curse(
            self.player_runtime, self.player_pos,
            self.dim, player_addr)
    }
}

/// Dedupe one tick's elder-curse batch to one ghost
/// per cursed player (first cue wins, order kept):
/// a monument's three elders pulsing in the same tick
/// must not flash the ghost + sound three times.
/// Same-tick ONLY — never coalesce across ticks, each
/// pulse's ghost is the vanilla tell that the curse
/// refreshed. Opt-in at the forward/apply site; the
/// per-player effect refresh is unaffected.
pub fn elder_curse_coalesce(
    cues: impl IntoIterator<Item = ElderCurseCue>,
) -> Vec<ElderCurseCue> {
    let mut out: Vec<ElderCurseCue> = Vec::new();
    for cue in cues {
        if !out.iter().any(|c| c.player_runtime
                               == cue.player_runtime) {
            out.push(cue);
        }
    }
    out
}

/// Landed elder-curse path + phone-verify checklist
/// (BH lane 2026-12-16, entities.rs/server.rs read-only
/// re-grep; this lane owns animations.rs only). The
/// former blocker is resolved: entities pushes
/// `EntityEvent::ActorEvent { id: p.runtime_id,
/// event: 35 }` per cursed player beside
/// mining_fatigue, server `apply_entity_event`
/// resolves that connected player and sends
/// [`emit::elder_guardian_curse`] SelfOnly; the dead
/// elder-64 intercept is deleted. Trigger is in
/// [`WIRED_CUE_TRIGGERS`]; CATALOG row stays Partial
/// until EXBY phone-verifies.
pub const ELDER_CURSE_PHONE_VERIFY: &[&str] = &[
    "1. LANDED path (only one): server.rs apply_entity_event ActorEvent arm, event == 35 and id matches a connected player runtime -> resolve addr/pos/dim, EmitEdgeGate due(player runtime, ElderGuardianCurse, tick), emit::elder_guardian_curse(id, pos, dim, addr) -> send_cues (ActorEvent 35 + GUARDIAN_CURSE sound, both SelfOnly). Never broadcast_to_seers a player id, never elder 64, and never also forward ElderCurseCue/elder_curse_coalesce beside it (double ghost).",
    "2. Dedupe is same-tick per cursed player (gate keyed by player runtime, so two/three elders pulsing one tick ghost once); never coalesce across ticks, each pulse refreshes the ghost. Each cursed player still gets their own ghost.",
    "3. Do NOT special-case mining_fatigue inside the generic PlayerEffect server arm to trigger the ghost: /effect and any future fatigue source would ghost too. The curse-pulse player-id 35 forward is the only ghost trigger; PlayerEffect stays effect-only.",
    "4. Filter parity: entities curses dimension-match + !dead + dist < ELDER_CURSE_RADIUS (no spawned/spectator check today); the server arm adds no re-check, so who ghosts is exactly who entities cursed and effected -- not silently widened/narrowed.",
    "5. Integrator/phone tests: survival player in radius gets PlayerEffect + exactly one SelfOnly ghost (35 + curse sound) naming the player; two players each get only their own; bystander seer of the elder gets neither 35 nor sound; /effect mining_fatigue does not ghost; same-tick triple-elder batch = one ghost per player, next pulse ghosts again; no elder 64 anywhere. Then EXBY phone-verify at a monument: ghost flash + curse sound, Mining Fatigue III, milk clears, re-cursed while staying in range.",
    "6. Only after 5 + phone pass, flip in this file in one change: CATALOG \"elder guardian curse ghost\" Partial -> Wired + note rewrite, delete its PARTIAL_HOOKS entry, counts Wired 19 -> 20 / Partial 57 -> 56. Trigger already in WIRED_CUE_TRIGGERS and already out of SERVER_READY_EMIT_SITES -- do not move it again.",
];

/// Superseded name kept so older lane notes/links
/// resolve; the blocker it described has landed, see
/// [`ELDER_CURSE_PHONE_VERIFY`].
pub const ELDER_CURSE_EMIT_BLOCKER: &[&str] =
    ELDER_CURSE_PHONE_VERIFY;

pub fn catalog_lookup(name: &str) -> Option<&'static AnimSpec> {
    CATALOG.iter().find(|s| s.name == name)
}

pub fn count_by_status(status: Status) -> usize {
    CATALOG.iter().filter(|s| s.status == status).count()
}

pub fn missing() -> impl Iterator<Item = &'static AnimSpec> {
    CATALOG.iter().filter(|s| s.status == Status::Missing)
}

// ---------------------------------------------------------------------------
// Exact integrator wiring list (server.rs / packets.rs / player.rs /
// entities.rs call sites, first audited 2026-12-15). Order =
// priority. NOTE (BH PERSIST-ANIM re-audit): items 0, 1, 5
// and 7 are partly superseded — lib.rs declares animations,
// pose flags are emitted + broadcast, player hurt/death/
// totem reach seers, container lids + heartbeat send. The
// CATALOG status/note per row is the current truth; this
// list remains for the hooks that are still missing, plus
// item 18 for the false-Wired downgrades.
// ---------------------------------------------------------------------------

pub const INTEGRATOR_WIRING: &[&str] = &[
    "0. lib.rs: add `pub mod animations;` (only lib change). packets.rs: add PK_LEVEL_SOUND_EVENT=0x7B and PK_COMPLETED_USING_ITEM=0x8E + completed_using_item_packet (move builder from here, keep one copy); verify LevelSoundEvent 766 layout in gophertunnel before building it — PlaySound names in animations::sound are the safe interim.",
    "1. POSE FLAGS (biggest win): packets::entity_metadata_bytes must take the player's PoseState (using_item = eating.is_some()||bow_draw_tick.is_some()||blocking||spyglass/horn; blocking; sleeping; gliding; swimming; on_fire=fire_ticks>0; riding) and emit flag::USING_ITEM(4), GLIDING(32), SWIMMING(57), ON_FIRE(0), RIDING(2) in key 0 and BLOCKING(72)/SLEEPING(76)/CRAWLING(114) in the extended word (key 92, bit flag-64), plus meta key 25 USING_ITEM byte and key 28 BED_POSITION while sleeping. Cache last-sent FlagSet per player; broadcast SetActorData to seers+self ONLY on change (FlagSet::changed_from). Same in AddPlayer so late joiners see the pose.",
    "2. EAT/DRINK: server::use_item_air food+potion arms — after setting player.eating, broadcast ActorEvent 57 (already) AND pose-flag update (step 1); play random.eat/random.drink loop or LevelSoundEvent eat/drink while eating. server::complete_eating + release_item interrupt path: clear flag, send CompletedUsingItem(held item network id, use-method) to self, random.burp on finish, ActorEvent 78 for milk.",
    "3. BOW/CROSSBOW: use_item_air bow/crossbow arm sets bow_draw_tick — also pose-flag update; crossbow loading sounds at draw_stage transitions, ActorEvent 74 CHARGED_ITEM + crossbow.loading.end at full charge; release_item: clear flag, random.bow / crossbow.shoot sound at shooter. Loaded crossbow keeps USING_ITEM until fired or slot changed.",
    "4. SHIELD: player::set_blocking/clear_blocking must trigger pose-flag broadcast (BLOCKING 72 + USING_ITEM); damage_player_from blocked branch: item.shield.block sound + ActorEvent 81 to seers; axe-disable branch in player_attack_mob: clear flag + item.shield.break.",
    "5. PLAYER HURT/DEATH: damage_player_from dealt>0 branch: broadcast ActorEvent 2 (hurt) to seers+self with health attributes; kill_player: ActorEvent 3 to seers before respawn flow; handle_respawn: ActorEvent 18 to seers. Totem branch: broadcast ActorEvent 65 to seers (today self only) + LevelEvent 1052.",
    "6. CRIT: player_attack_mob (PvP) and entities::player_attack_mob crit branch: Animate 4 (or 5 if weapon enchanted) on the attacker to seers+self; delete the bogus ActorEvent{event:0} in entities::player_attack_mob (server::swing_arm already covers swing).",
    "7. CONTAINER LIDS: do_open_container / forget_open_container / close_current_window: BlockEvent type 1 data=viewer-count at container pos (both halves of a double chest) for chest/trapped/ender/shulker kinds + open/close sound; resend every 20t while viewers>0 (tick loop over open_containers). packets::chest_lid_event_packet + packets::block_event_packet are the labelled duplicate pair (BLOCK_EVENT_BUILDER_DUPLICATE_DELETE): delete them, animations::block_event_packet/container_lid_packet is canonical — never wire both.",
    "8. TNT: server::prime_tnt must spawn a primed-TNT actor (entities tick_primed_tnt already ticks fuse/flash/scale/smoke) instead of only pending_explosions; broadcast LevelEvent 1005 fuse hiss at ignite; keep IGNITED flag + FUSE_LENGTH(55) + SCALE(38) metadata synced (MobMetadataDirty cadence already in tick_primed_tnt). Chain-primed fuse 10..=29.",
    "9. SLEEP/SWIM/GLIDE/CRAWL: begin_sleep/wake_up + damage wake: SLEEPING flag + BED_POSITION, Animate 3 on wake. Auth-input handler: read START/STOP_SWIMMING(29/30), START/STOP_GLIDING(32/33), START/STOP_CRAWLING(40/41) into player state and pose-broadcast on change; ActorEvent 70 on swim start. Elytra jump path sets gliding — pose-broadcast there and on landing.",
    "10. BELL/PISTON/NOTE/JUKEBOX/LEVER: try_hand_block bell arm (add if absent): BlockEvent type1 data=hit direction + block.bell.hit. Redstone piston move: BlockEvent 0/1 data=facing + tile.piston.out/in + piston BE data so head animates. Note block: BlockEvent 0/0 + note sound by instrument/pitch + note particle. Jukebox insert: LevelEvent 1006 data=disc. Lever/button/plate: LevelEvent 1000 click (1001 fail). Door/trapdoor/gate toggles: broadcast door open/close sound with the UpdateBlock.",
    "11. FISHING: cast: swing + sound; hook tick: ActorEvent 11 bubble / 14 tease as fish approaches, 13 on bite; reel: splash particle + sound. Hook entity needs the approach/bite timing state if absent.",
    "12. MOB ONE-SHOTS: audit entities attack paths emit ActorEvent 4 arm-swing on melee; death removal emits 61 death-smoke; tame 6/7, love 26, graze 10, villager 22/23/62, witch 29/30, guardian 28, elder curse 35, golem flower 19/20, squid ink 15, silverfish 27, dragon death 37, arrow shake 39, creeper prime 32 + swell keys 19-21. Server apply_entity_event already forwards ActorEvent generically — most are entities.rs emit-site additions only.",
    "13. ITEM/XP: pickup path sends TakeItemActor(0x11) before RemoveActor + random.pop; XP orb collect LevelEvent 1051; level-up ActorEvent 34 + random.levelup. Hotbar/equip changes broadcast MobEquipment/MobArmorEquipment to seers (verify offhand).",
    "14. BLOCK PLACE SOUND: verify non-placing players hear placement; if not, PlaySound block-place sound at pos to nearby (excluding placer who predicted it). Same check for break sound beyond 2001 particles.",
    "15. Do NOT double-play: where ActorEvent/LevelEvent already makes the client play the sound (hurt, death, fuse 1005, totem 1052, crack chips), do not add PlaySound on top. Pose flags are state, not events — resend on change only, never per tick (except TNT fuse metadata cadence and chest-lid 20t heartbeat).",
    "16. Phone test checklist for EXBY (two clients if possible, else mob/container checks): eat+drink pose & burp, bow draw stages, crossbow charge+loaded, shield raise/block/disable, sleep pose+wake, swim/glide poses, chest/shulker lid + sound, bell swing, piston head, TNT flash+pulse+hiss, totem pop seen by other, player hurt flash seen by other, crit stars, fishing bubbles.",
    "18. TODO(anim18) BH PERSIST-ANIM false-Wired fixes (server.rs; re-audited 2026-12-15: swing_arm exclude=Some(addr), release interrupt/unusable/plugin-cancel CompletedUsingItem + potion burp, 20t heartbeat both double-chest halves deduped, shulker random.shulkerboxopen/closed, knockback_player SetActorMotion to victim+seers — those five CATALOG rows flipped Wired, EXPECTED_WIRED_NOW=19; send_cues triggers are the 40 in WIRED_CUE_TRIGGERS (53 sites)): REMAINING: knockback motion flip only — MobMotion emits + apply_entity_event broadcast_to_seers arm are in tree (KNOCKBACK_MOTION_FLIP_HOOK steps 1-4); row held Partial pending step 5 phone-verify + step 6 flip, sole ANIM18_PENDING_FLIPS row. Wired CueTriggers are exactly WIRED_CUE_TRIGGERS; add send_cues hooks trigger by trigger, updating CATALOG + that list together.",
    "17. BH-lane11 HELD-USE LIFECYCLE (LANDED BH-hooks: UseStart/UseStop/UseTick ~4t eat/drink/brush/UseComplete + CrossbowCharged on charge tick; loading-middle stage sound still pending; Velors UseAnimation/ArmPose): on use start classify once (items::item_use_animation via velors-items use_animation / food_def Eat fallback), pose.apply_use(kind, crossbow_loaded) + broadcast_pose on flag change, send_cues(UseStart{kind, crossbow_loaded}); while using send_cues(UseTick{kind}) throttled (~4t) for eat/drink/brush only; on release/interrupt pose.clear_use() + broadcast_pose + send_cues(UseStop{kind}) (spyglass stop sound; bow/crossbow/trident releases use BowShoot/CrossbowShoot/TridentThrow instead); on eat/drink finish send_cues(UseComplete{kind, item_network_id, use_method}) and do NOT also send Burp/MilkDrink completion duplicates. Crossbow charge->loaded: apply_use(CrossbowCharge, true) (pose CrossbowHold, flags unchanged) + CrossbowCharged cue. Every AnimCue now carries use_kind/arm_pose for logging/asserting against player state; pose-only starts plan zero cues by design.",
];

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    #[test]
    fn animate_actions_match_pmmp() {
        assert_eq!(animate_action::SWING_ARM, 1);
        assert_eq!(animate_action::STOP_SLEEP, 3);
        assert_eq!(animate_action::CRITICAL_HIT, 4);
        assert_eq!(animate_action::MAGIC_CRITICAL_HIT, 5);
        assert_eq!(animate_action::ROW_RIGHT, 128);
        assert_eq!(animate_action::ROW_LEFT, 129);
        assert!(!animate_action::needs_rowing_float(1));
        assert!(animate_action::needs_rowing_float(128));
        assert!(animate_action::needs_rowing_float(129));
        // Bit 0x80 alone is not a rowing action.
        for phantom in [130, 133, 255, -128] {
            assert!(!animate_action::needs_rowing_float(phantom),
                "{phantom}");
        }
    }

    #[test]
    fn actor_event_ids_match_pmmp() {
        assert_eq!(actor_event::HURT, 2);
        assert_eq!(actor_event::DEATH, 3);
        assert_eq!(actor_event::ARM_SWING, 4);
        assert_eq!(actor_event::EAT_GRASS, 10);
        assert_eq!(actor_event::EATING_ITEM, 57);
        assert_eq!(actor_event::CONSUME_TOTEM, 65);
        assert_eq!(actor_event::START_SWIM, 70);
        assert_eq!(actor_event::CHARGED_ITEM, 74);
        assert_eq!(actor_event::DRINK_MILK, 78);
    }

    #[test]
    fn flag_numbering_is_pmmp_not_old_wiki() {
        assert_eq!(flag::USING_ITEM, 4);
        assert_eq!(flag::GLIDING, 32);
        assert_eq!(flag::SWIMMING, 57); // old wiki says 56
        assert_eq!(flag::BLOCKING, 72); // old wiki says 71
        assert_eq!(flag::SLEEPING, 76); // old wiki says 75
        assert_eq!(flag::SHEARED, 31);
        assert_eq!(flag::BREATHING, 35);
        assert_eq!(flag::HAS_COLLISION, 48);
        assert_eq!(flag::AFFECTED_BY_GRAVITY, 49);
    }

    #[test]
    fn flagset_extended_word() {
        let mut f = FlagSet::default();
        f.set(flag::USING_ITEM, true);
        f.set(flag::BLOCKING, true);
        f.set(flag::SLEEPING, true);
        assert!(f.has(flag::USING_ITEM));
        assert!(f.has(flag::BLOCKING));
        assert!(f.has(flag::SLEEPING));
        assert_eq!(f.main, 1 << 4);
        assert_eq!(f.extended, (1 << 8) | (1 << 12)); // 72-64, 76-64
        f.set(flag::BLOCKING, false);
        assert!(!f.has(flag::BLOCKING));
        assert!(f.changed_from(&FlagSet::default()));
    }

    #[test]
    fn pose_state_eating_blocking_sleeping() {
        let mut p = PoseState::living();
        p.using_item = true;
        p.blocking = true;
        let f = p.flags();
        assert!(f.has(flag::USING_ITEM));
        assert!(f.has(flag::BLOCKING));
        assert!(f.has(flag::CAN_SHOW_NAMETAG));
        assert!(f.has(flag::BREATHING));
        assert!(!f.has(flag::SLEEPING));
        p.sleeping = true;
        p.gliding = true;
        p.swimming = true;
        let f = p.flags();
        assert!(f.has(flag::SLEEPING));
        assert!(f.has(flag::GLIDING));
        assert!(f.has(flag::SWIMMING));
    }

    #[test]
    fn pose_flags_branchless_matches_set_oracle() {
        // Every field alone must set exactly its own bit and
        // no other: the oracle is FlagSet::set, the slow path
        // flags() no longer takes.
        let cases: [(fn(&mut PoseState), u32); 55] = [
            (|p| p.on_fire = true, flag::ON_FIRE),
            (|p| p.sneaking = true, flag::SNEAKING),
            (|p| p.riding = true, flag::RIDING),
            (|p| p.sprinting = true, flag::SPRINTING),
            (|p| p.using_item = true, flag::USING_ITEM),
            (|p| p.invisible = true, flag::INVISIBLE),
            (|p| p.in_love = true, flag::IN_LOVE),
            (|p| p.saddled = true, flag::SADDLED),
            (|p| p.ignited = true, flag::IGNITED),
            (|p| p.baby = true, flag::BABY),
            (|p| p.converting = true, flag::CONVERTING),
            (|p| p.can_show_nametag = true, flag::CAN_SHOW_NAMETAG),
            (|p| p.always_show_nametag = true, flag::ALWAYS_SHOW_NAMETAG),
            (|p| p.climbing = true, flag::WALL_CLIMBING),
            (|p| p.can_fly = true, flag::CAN_FLY),
            (|p| p.sitting = true, flag::SITTING),
            (|p| p.angry = true, flag::ANGRY),
            (|p| p.tamed = true, flag::TAMED),
            (|p| p.leashed = true, flag::LEASHED),
            (|p| p.sheared = true, flag::SHEARED),
            (|p| p.gliding = true, flag::GLIDING),
            (|p| p.breathing = true, flag::BREATHING),
            (|p| p.chested = true, flag::CHESTED),
            (|p| p.has_collision = true, flag::HAS_COLLISION),
            (|p| p.affected_by_gravity = true, flag::AFFECTED_BY_GRAVITY),
            (|p| p.charged = true, flag::CHARGED),
            (|p| p.spin_attack = true, flag::SPIN_ATTACK),
            (|p| p.swimming = true, flag::SWIMMING),
            (|p| p.eating_pose = true, flag::EATING),
            (|p| p.blocking = true, flag::BLOCKING),
            (|p| p.transition_blocking = true, flag::TRANSITION_BLOCKING),
            (|p| p.blocked_using_shield = true, flag::BLOCKED_USING_SHIELD),
            (|p| p.sleeping = true, flag::SLEEPING),
            (|p| p.crawling = true, flag::CRAWLING),
            (|p| p.admiring = true, flag::ADMIRING),
            (|p| p.celebrating = true, flag::CELEBRATING),
            (|p| p.sonic_boom = true, flag::SONIC_BOOM),
            (|p| p.emerging = true, flag::EMERGING),
            (|p| p.sniffing = true, flag::SNIFFING),
            (|p| p.digging = true, flag::DIGGING),
            (|p| p.roaring = true, flag::ROARING),
            (|p| p.stunned = true, flag::STUNNED),
            (|p| p.dancing = true, flag::DANCING),
            (|p| p.laying_down = true, flag::LAYING_DOWN),
            (|p| p.sneezing = true, flag::SNEEZING),
            (|p| p.rolling = true, flag::ROLLING),
            (|p| p.scared = true, flag::SCARED),
            (|p| p.ram_attack = true, flag::RAM_ATTACK),
            (|p| p.playing_dead = true, flag::PLAYING_DEAD),
            (|p| p.croaking = true, flag::CROAKING),
            (|p| p.trade_interest = true, flag::TRADE_INTEREST),
            (|p| p.celebrating_special = true, flag::CELEBRATING_SPECIAL),
            (|p| p.powered = true, flag::POWERED),
            (|p| p.blocked_using_damaged_shield = true, flag::BLOCKED_USING_DAMAGED_SHIELD),
            (|p| p.wants_to_wake = true, flag::WANTS_TO_WAKE),
        ];
        for (apply, bit) in cases {
            let mut pose = PoseState::default();
            apply(&mut pose);
            let mut expected = FlagSet::default();
            expected.set(bit, true);
            assert_eq!(pose.flags(), expected, "flag bit {bit}");
        }
        assert_eq!(
            PoseState::default().flags(), FlagSet::default());
        // Baseline plus a mixed main/extended pose: exact
        // popcounts, incl. the bit-63 and bit-114 edges.
        let mut pose = PoseState::living();
        pose.eating_pose = true;
        pose.blocking = true;
        pose.crawling = true;
        let f = pose.flags();
        assert_eq!(f.main.count_ones(), 5);
        assert_eq!(f.extended.count_ones(), 2);
        assert!(f.has(flag::EATING));
        assert!(f.has(flag::BLOCKING));
        assert!(f.has(flag::CRAWLING));
    }

    #[test]
    fn timing_helpers() {
        assert_eq!(crossbow_charge_ticks(0), 25);
        assert_eq!(crossbow_charge_ticks(3), 10);
        assert!(bow_power(0) == 0.0);
        assert!((bow_power(20) - 1.0).abs() < 1e-9);
        assert!(bow_power(10) > 0.4 && bow_power(10) < 0.6);
        assert_eq!(draw_stage(0, 25), 0);
        assert_eq!(draw_stage(25, 25), 3);
        assert!(!shield_ready(4));
        assert!(shield_ready(5));
        assert_eq!(crack_stage(0.0), 0);
        assert_eq!(crack_stage(0.55), 5);
        assert_eq!(crack_stage(1.0), 9);
        assert_eq!(crack_speed_data(0.0), 0);
        assert!(use_completed(100, 108));
        assert!(!use_completed(99, 108));
    }

    #[test]
    fn draw_stage_exact_at_u64_extremes() {
        // Regression: elapsed.saturating_mul(3) pinned
        // at u64::MAX past MAX/3, so this near-complete
        // draw read stage 1 instead of 2.
        assert_eq!(draw_stage(u64::MAX - 1, u64::MAX), 2);
        // u128 oracle for floor(3*elapsed/total) over
        // small, boundary and extreme totals, probing
        // both transition ticks and their neighbours.
        for total in [1u64, 2, 3, 4, 25, 26, 1 << 63,
                      u64::MAX - 1, u64::MAX] {
            let mut probes = vec![0, total - 1];
            for stage in [1u8, 2] {
                let t = crossbow_stage_transition_tick(
                    stage, total);
                probes.push(t);
                if t > 0 {
                    probes.push(t - 1);
                }
            }
            for elapsed in probes {
                let expected = if elapsed >= total {
                    3
                } else {
                    (elapsed as u128 * 3 / total as u128)
                        as u8
                };
                assert_eq!(draw_stage(elapsed, total),
                           expected,
                           "elapsed {elapsed} total {total}");
            }
        }
    }

    #[test]
    fn punch_data_packing() {
        assert_eq!(punch_block_data(123, 1), 123 | (1 << 24));
        // Top-byte face with high bit set wraps to negative i32.
        assert!(punch_block_data(0, 0x80) < 0);
    }

    #[test]
    fn tnt_flash_and_scale() {
        use velors_gameplay::tnt::PrimedTnt;
        assert!(!PrimedTnt::flash_on(0));
        assert!(PrimedTnt::flash_on(80) && !PrimedTnt::flash_on(75));
        assert_eq!(PrimedTnt::anim_scale(80), 1.0);
        assert!(PrimedTnt::anim_scale(0) > 1.2);
        // Flash phase flips over the fuse.
        let phases: Vec<bool> = (0..80).map(PrimedTnt::flash_on).collect();
        assert!(phases.iter().any(|&b| b));
        assert!(phases.iter().any(|&b| !b));
    }

    #[test]
    fn packet_builders_wire_shape() {
        // Swing: id 0x2C, varint 1 -> zigzag 2, runtime 42, no float.
        assert_eq!(animate_packet(42, 1, 0.0), vec![0x2C, 2, 42]);
        // Rowing carries the float.
        let row = animate_packet(42, 128, 0.5);
        assert_eq!(row.len(), 8); // id + action varint(2B) + runtime + float
        assert_eq!(&row[row.len() - 4..], &0.5f32.to_le_bytes());
        // ActorEvent hurt: id 0x1B, runtime, event 2, data 0.
        assert_eq!(actor_event_packet(7, 2, 0), vec![0x1B, 7, 2, 0]);
        // Chest lid open: id 0x1A, pos (1,64,-2), type 1, viewers 1.
        assert_eq!(
            container_lid_packet((1, 64, -2), 1),
            vec![0x1A, 2, 64, 3, 2, 2]
        );
        assert_eq!(
            container_lid_packet((1, 64, -2), 0),
            vec![0x1A, 2, 64, 3, 2, 0]
        );
        // CompletedUsingItem: 0x8E as varuint (142 -> 0x8E 0x01),
        // lei16 id, lei32 method.
        let c = completed_using_item_packet(0x1234, 1);
        assert_eq!(c, vec![0x8E, 0x01, 0x34, 0x12, 1, 0, 0, 0]);
        // LevelEvent crack start at origin.
        let l = level_event_packet(level_event::START_BLOCK_CRACKING, (0.0, 0.0, 0.0), 0);
        assert_eq!(l[0], 0x19);
        assert_eq!(l.len(), 1 + 2 + 12 + 1);
        // Phantom Animate actions fall back to SwingArm
        // with no float tail (packets parity), never an
        // unknown action / unexpected rowing float.
        for phantom in [0, 2, 6, 130, 133, -1, i64::MAX] {
            assert_eq!(animate_packet(42, phantom, 0.5),
                       vec![0x2C, 2, 42], "{phantom}");
        }
        // Row-left carries the float; a NaN/negative row
        // phase sends 0, not a non-finite float.
        let left = animate_packet(42, 129, f32::NAN);
        assert_eq!(&left[..4], &[0x2C, 0x82, 0x02, 42]);
        assert_eq!(&left[4..], &0.0f32.to_le_bytes());
        assert_eq!(animate_packet(42, 128, -1.0),
                   animate_packet(42, 128, 0.0));
        // Varint32 fields clamp to the i32 domain instead
        // of emitting a 6+-byte varuint (broken packet).
        assert_eq!(actor_event_packet(7, 2, i64::MAX),
                   actor_event_packet(7, 2, i32::MAX as i64));
        assert_eq!(actor_event_packet(7, 2, i64::MIN),
                   actor_event_packet(7, 2, i32::MIN as i64));
        assert_eq!(block_event_packet((1, 64, -2), i64::MAX, i64::MIN),
                   block_event_packet((1, 64, -2),
                                      i32::MAX as i64,
                                      i32::MIN as i64));
        assert_eq!(container_lid_packet((1, 64, -2), i64::MAX),
                   container_lid_packet((1, 64, -2),
                                        i32::MAX as i64));
        assert_eq!(level_event_packet(i64::MAX, (0.0, 0.0, 0.0), i64::MIN),
                   level_event_packet(i32::MAX as i64,
                                      (0.0, 0.0, 0.0),
                                      i32::MIN as i64));
        // Emote length is Varuint32 and only flag bits
        // 0/1 exist: truncate + mask (packets parity).
        assert_eq!(emote_packet(9, "wave",
                                u32::MAX as u64 + 41, 0xFF),
                   emote_packet(9, "wave", 40, 0b11));
        // The planner is stricter: past u32::MAX the
        // duration would wrap, so it plans nothing.
        assert!(plan_cues(CueTrigger::Emote {
            emote_id: "wave",
            length_ticks: u32::MAX as u64 + 1 },
            7, (0.5, 64.0, 0.5)).is_empty());
        assert_eq!(plan_cues(CueTrigger::Emote {
            emote_id: "wave",
            length_ticks: u32::MAX as u64 },
            7, (0.5, 64.0, 0.5)).len(), 1);
    }

    #[test]
    fn use_kind_classification() {
        let classify = use_kind_for_vanilla_item_name;
        assert_eq!(classify("minecraft:bow"), UseKind::BowDraw);
        assert_eq!(classify("minecraft:shield"), UseKind::ShieldBlock);
        assert_eq!(classify("minecraft:potion"), UseKind::Drink);
        assert_eq!(classify("minecraft:stone"), UseKind::None);
        assert_eq!(UseKind::Eat.start_actor_event(), Some(57));
        assert_eq!(UseKind::BowDraw.start_actor_event(), None);
        assert!(UseKind::ShieldBlock.arm_pose(false).bedrock_using_item());
    }

    #[test]
    fn catalog_is_complete_and_consistent() {
        assert!(CATALOG.len() >= 70, "catalog too small: {}", CATALOG.len());
        for name in [
            "eat food", "bow draw", "crossbow charge", "shield raise/block",
            "swing arm (attack/mine/place/interact)", "block crack overlay",
            "mob hurt flash", "mob death fall-over", "chest lid open/close",
            "shulker box lid", "bell ring swing", "piston extend/retract",
            "TNT prime + flash + pulse", "totem of undying pop",
            "sleep pose", "swim pose", "elytra glide pose",
            "fishing bobber bubbles",
        ] {
            assert!(catalog_lookup(name).is_some(), "missing catalog entry {name}");
        }
        // No duplicate names.
        let mut names: Vec<&str> = CATALOG.iter().map(|s| s.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), CATALOG.len());
        // The audit must show real gaps, not everything wired.
        assert!(count_by_status(Status::Missing) >= 10);
        assert!(count_by_status(Status::Wired) >= 5);
        assert_eq!(missing().count(), count_by_status(Status::Missing));
        assert!(INTEGRATOR_WIRING.len() >= 12);
        // No false Wired: the exact audited set (BH
        // PERSIST-ANIM). Adding a Wired row requires a real
        // send site in server.rs/packets.rs/entities.rs and
        // updating this list in the same change.
        let mut wired: Vec<&str> = CATALOG.iter()
            .filter(|s| s.status == Status::Wired)
            .map(|s| s.name).collect();
        wired.sort_unstable();
        assert_eq!(wired, EXPECTED_WIRED_NOW);
        assert_eq!(count_by_status(Status::Wired),
                   EXPECTED_WIRED_NOW.len());
        assert_eq!(EXPECTED_WIRED_NOW.len(), 19);
        assert_eq!(WIRED_CUE_TRIGGERS, &[
            "Barrel", "BellRing", "BoatRow", "BowShoot",
            "ConduitPulse", "Crit", "CrossbowCharged",
            "CrossbowShoot", "CrossbowStage",
            "DispenserFire", "DoorToggle",
            "ElderGuardianCurse", "FallLand",
            "FireworkBlast", "FireworkLaunch",
            "FishingCast",
            "FishingReel", "GoatHornVariant",
            "ItemPickupPop", "Jukebox", "LevelUp",
            "MilkComplete", "MobMeleeSwing", "NoteBlock",
            "Piston",
            "PressurePlateClick", "RavagerRoar",
            "RespawnAppear", "RiptideSpin",
            "ShieldBlocked", "ShieldDisabled",
            "Teleport", "TridentThrow", "UseComplete",
            "UseStart", "UseStop", "UseTick",
            "VillagerMood", "WakeUp",
            "XpOrbPickup",
        ]);
    }
    #[test]
    fn anim18_flip_structure_ready() {
        // Pending rows exist, are still Partial (their
        // server condition has not landed), and are not in
        // today's wired set. The five landed anim18 rows
        // are Wired and in EXPECTED_WIRED_NOW.
        let wired: Vec<&str> = CATALOG.iter()
            .filter(|s| s.status == Status::Wired)
            .map(|s| s.name).collect();
        for (row, condition) in ANIM18_PENDING_FLIPS {
            let spec = catalog_lookup(row)
                .unwrap_or_else(|| panic!("anim18 row {row}"));
            assert_eq!(spec.status, Status::Partial,
                "anim18 row {row} flipped before server lane \
                 landed: {condition}");
            assert!(!wired.contains(row), "{row}");
            assert!(EXPECTED_WIRED_AFTER_ANIM18.contains(row),
                "{row}");
        }
        for row in [
            "swing arm (attack/mine/place/interact)",
            "complete using item", "chest lid open/close",
            "trapped chest lid", "shulker box lid",
        ] {
            assert_eq!(catalog_lookup(row).unwrap().status,
                       Status::Wired, "{row}");
            assert!(EXPECTED_WIRED_NOW.contains(&row), "{row}");
        }
        // Post-flip set = today's wired + pending, sorted,
        // no duplicates. A partial flip moves one row
        // pending -> EXPECTED_WIRED_NOW; the end-state
        // EXPECTED_WIRED_AFTER_ANIM18 never changes.
        assert_eq!(ANIM18_PENDING_FLIPS.len(), 1);
        assert_eq!(EXPECTED_WIRED_AFTER_ANIM18.len(), 20);
        assert_eq!(EXPECTED_WIRED_AFTER_ANIM18.len(),
            EXPECTED_WIRED_NOW.len()
                + ANIM18_PENDING_FLIPS.len());
        let mut expected: Vec<&str> =
            EXPECTED_WIRED_NOW.to_vec();
        expected.extend(ANIM18_PENDING_FLIPS.iter()
            .map(|(row, _)| *row));
        expected.sort_unstable();
        expected.dedup();
        assert_eq!(expected.len(),
            EXPECTED_WIRED_NOW.len()
                + ANIM18_PENDING_FLIPS.len());
        assert_eq!(expected, EXPECTED_WIRED_AFTER_ANIM18);
        // WIRED_CUE_TRIGGERS count matches the 40
        // distinct send_cues triggers re-grepped in
        // server.rs (53 call sites, entities.rs 0;
        // elder + mob-melee intercepts landed).
        assert_eq!(WIRED_CUE_TRIGGERS.len(), 40);
    }

    #[test]
    fn knockback_motion_partial_until_mob_motion_hook() {
        // The sole pending row: player half wired
        // (knockback_player), mob half not. It must stay
        // Partial until KNOCKBACK_MOTION_FLIP_HOOK lands
        // in entities.rs/server.rs and is re-grepped.
        let row = catalog_lookup("knockback motion").unwrap();
        assert_eq!(row.status, Status::Partial);
        assert_eq!(row.mechanism, Mechanism::DedicatedPacket);
        assert_eq!(row.packet_id, packet::SET_ACTOR_MOTION);
        assert_eq!(row.packet_id, 0x28);
        assert_eq!(row.audience, Audience::SeersAndSelf);
        assert!(row.note.contains("knockback_player"));
        assert!(row.note.contains("KNOCKBACK_MOTION_FLIP_HOOK"));
        assert!(!EXPECTED_WIRED_NOW.contains(&"knockback motion"));
        assert!(EXPECTED_WIRED_AFTER_ANIM18
            .contains(&"knockback motion"));
        assert_eq!(ANIM18_PENDING_FLIPS.len(), 1);
        assert_eq!(ANIM18_PENDING_FLIPS[0].0, "knockback motion");
        assert!(ANIM18_PENDING_FLIPS[0].1
            .contains("KNOCKBACK_MOTION_FLIP_HOOK"));
        // Hook spec is exact and ordered: entities event
        // + damage_mob emit + explode bypasses come
        // before the server forwarding arm, tests and
        // the flip procedure last. Pin the identifiers
        // an integrator must not paraphrase away.
        assert_eq!(KNOCKBACK_MOTION_FLIP_HOOK.len(), 6);
        let hook = KNOCKBACK_MOTION_FLIP_HOOK.join("\n");
        for needle in [
            "MobMotion { id: i64, velocity: DVec3 }",
            "damage_mob",
            "velocity: e.velocity",
            "post-resistance",
            "iron_golem 0.6",
            "player_attack_mob",
            "apply_cross_mob_events",
            "wind-burst",
            "primed-TNT explosion push",
            "apply_entity_event",
            "broadcast_to_seers(id, set_actor_motion_packet(id,",
            "seen_mobs.contains",
            "do NOT throttle like MobMoved",
            "EXPECTED_WIRED_NOW",
        ] {
            assert!(hook.contains(needle),
                "flip hook missing {needle}");
        }
        let at = |s: &str| hook.find(s).unwrap();
        assert!(at("1. entities.rs EntityEvent")
            < at("2. entities.rs damage_mob"));
        assert!(at("2. entities.rs damage_mob")
            < at("3. entities.rs explode bypasses"));
        assert!(at("3. entities.rs explode bypasses")
            < at("4. server.rs apply_entity_event"));
        // INTEGRATOR_WIRING item 18 points at the same
        // hook, so the two documents cannot drift apart
        // silently.
        let item18 = INTEGRATOR_WIRING.iter()
            .find(|s| s.starts_with("18. TODO(anim18)"))
            .expect("integrator wiring item 18");
        assert!(item18.contains("KNOCKBACK_MOTION_FLIP_HOOK"));
        assert!(item18.contains("broadcast_to_seers"));
    }

    #[test]
    fn wave2_level_sound_event_wire_shape() {
        // 0x7B varuint, sound EAT=31, vec3, extra 0,
        // entity-type "" (len 0), baby 0, relative-volume 0.
        let pkt = level_sound_event_packet(
            sound_event::EAT, (1.0, 64.0, -2.0), 0, "", false);
        assert_eq!(pkt[0], 0x7B);
        assert_eq!(pkt[1], 31);
        assert_eq!(pkt.len(), 1 + 1 + 12 + 1 + 1 + 1 + 1);
        assert_eq!(&pkt[pkt.len() - 3..], &[0, 0, 0]);
        // Ids counted from gophertunnel iota table.
        assert_eq!(sound_event::DRINK, 30);
        assert_eq!(sound_event::CHEST_OPEN, 67);
        assert_eq!(sound_event::SHIELD_BLOCK, 255);
        assert_eq!(sound_event::BELL, 258);
        assert_eq!(sound_event::DOOR_OPEN, 452);
        // PlaySound/StopSound shapes match packets.rs.
        let s = play_sound_packet("note.harp", (0.0, 64.0, 0.0),
                                  3.0, 1.0);
        assert_eq!(s[0], 0x56);
        assert_eq!(stop_sound_packet("", true),
                   vec![0x57, 0, 1, 0]);
    }

    #[test]
    fn wave2_cue_planner_covers_missing_rows() {
        // Every cue names a real catalog row; audiences sane.
        for trigger in [
            CueTrigger::Crit { magic: false },
            CueTrigger::Crit { magic: true },
            CueTrigger::PlayerHurt, CueTrigger::PlayerDeath,
            CueTrigger::RespawnAppear, CueTrigger::ArrowShake,
            CueTrigger::ShieldBlocked,
            CueTrigger::ShieldDisabled, CueTrigger::WakeUp,
            CueTrigger::SwimStart,
            CueTrigger::LeverClick { on: true },
            CueTrigger::NoteBlock { pitch: 12,
                block_below: "minecraft:gold_block" },
            CueTrigger::Jukebox { disc_data: 1 },
            CueTrigger::DispenserFire, CueTrigger::XpOrbPickup,
            CueTrigger::LevelUp, CueTrigger::Bonemeal,
            CueTrigger::ElderGuardianCurse,
            CueTrigger::GolemFlower { offer: true },
            CueTrigger::SquidInk, CueTrigger::SilverfishSpawn,
            CueTrigger::DragonDeath,
            CueTrigger::WolfShake { stop: false },
            CueTrigger::FishingBubble, CueTrigger::FishingTease,
            CueTrigger::FishingBite, CueTrigger::DeathSmoke,
            CueTrigger::TotemPop, CueTrigger::CrossbowCharged,
            CueTrigger::MilkDrink, CueTrigger::EatTick,
            CueTrigger::DrinkTick, CueTrigger::Burp,
        ] {
            let cues = plan_cues(trigger, 42, (0.5, 64.0, 0.5));
            assert!(!cues.is_empty(), "{:?}", trigger);
            for cue in &cues {
                assert!(catalog_lookup(cue.catalog).is_some(),
                    "{:?} -> unknown row {}", trigger,
                    cue.catalog);
                assert!(!cue.packet.is_empty());
            }
        }
        // XP pickup is self-only; crit goes to seers+self.
        assert_eq!(plan_cues(CueTrigger::XpOrbPickup, 1,
                             (0.0, 0.0, 0.0))[0].audience,
                   Audience::SelfOnly);
        // Crossbow stage sounds fire on transition only.
        assert_eq!(crossbow_stage_sound(0, 0), None);
        assert_eq!(crossbow_stage_sound(2, 1), None);
        assert_eq!(crossbow_stage_sound(0, 1),
                   Some(sound_event::CROSSBOW_LOADING_START));
        assert_eq!(crossbow_stage_sound(2, 3),
                   Some(sound_event::CROSSBOW_LOADING_END));
        // Note instrument + pitch curve.
        assert_eq!(note_instrument("minecraft:gold_block"),
                   "note.bell");
        assert_eq!(note_instrument("minecraft:oak_log"),
                   "note.bassattack");
        assert_eq!(note_instrument("minecraft:air"), "note.harp");
        assert!((note_pitch(12) - 1.0).abs() < 1e-6);
        assert!((note_pitch(24) - 2.0).abs() < 1e-6);
        assert!((note_pitch(0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn wave2_mob_pose_flags_extended_word() {
        let mut p = PoseState::living();
        p.admiring = true;
        p.sonic_boom = true;
        p.celebrating = true;
        let f = p.flags();
        assert!(f.has(flag::ADMIRING));
        assert!(f.has(flag::SONIC_BOOM));
        assert!(f.has(flag::CELEBRATING));
        assert_eq!(f.extended,
                   (1 << (94 - 64)) | (1 << (107 - 64))
                   | (1 << (93 - 64)));
    }

}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane17 {
    use super::*;

    #[test]
    fn bh17_new_cues_nonempty_and_catalogued() {
        let pos = (0.5, 64.0, 0.5);
        for trigger in [
            CueTrigger::EatStart,
            CueTrigger::BowShoot,
            CueTrigger::Teleport,
            CueTrigger::BlockDestroy { block_runtime_id: 42 },
            CueTrigger::Jump,
            CueTrigger::WaterSplash,
            CueTrigger::FallLand,
        ] {
            let cues = plan_cues(trigger, 7, pos);
            assert!(!cues.is_empty(), "{trigger:?} produced no cue");
            for cue in &cues {
                assert!(!cue.packet.is_empty());
                assert!(catalog_lookup(cue.catalog).is_some(),
                    "cue catalog row missing: {}", cue.catalog);
            }
        }
        // Teleport = particles + sound, never just one.
        assert_eq!(plan_cues(CueTrigger::Teleport, 7, pos).len(), 2);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_p {
    use super::*;

    #[test]
    fn bh_p_velors_use_animation_round_trip() {
        // Every Velors UseAnimation name (velors-items
        // use_animation.rs) maps to a UseKind and back.
        for name in ["eat", "drink", "block", "bow", "trident",
                     "crossbow", "spyglass", "toot_horn",
                     "brush", "bundle", "spear"] {
            let kind = UseKind::from_velors_name(name);
            assert_ne!(kind, UseKind::None, "{name}");
            assert_eq!(kind.velors_name(), name);
        }
        assert_eq!(UseKind::from_velors_name("bogus"),
                   UseKind::None);
        assert_eq!(UseKind::None.velors_name(), "none");
        // Adapter step 3 folds: "none" resolves through
        // the adapter to the same kind the old local
        // table reached via its `_` arm.
        assert_eq!(UseKind::from_velors_name("none"),
                   UseKind::None);
        assert_eq!(UseKind::from_velors_name(""),
                   UseKind::None);
    }

    #[test]
    fn bh_p_bundle_and_horn_classification() {
        let classify = use_kind_for_vanilla_item_name;
        assert_eq!(classify("minecraft:bundle"),
                   UseKind::Bundle);
        assert_eq!(classify("minecraft:red_bundle"),
                   UseKind::Bundle);
        assert_eq!(classify("minecraft:ominous_bottle"),
                   UseKind::Drink);
        // Bundle: use animation exists, Bedrock pose flag does not.
        // Pose-derived flags: bundle poses as Item (no
        // USING_ITEM from the pose; apply_use adds only
        // eat/drink), spear is a distinct held-use pose.
        assert!(!UseKind::Bundle.arm_pose(false).bedrock_using_item());
        assert!(UseKind::Spear.arm_pose(false).bedrock_using_item());
        assert_eq!(UseKind::GoatHorn.duration_ticks(), 140);
    }

    #[test]
    fn bh_p_arm_pose_matches_velors() {
        assert_eq!(arm_pose_for(UseKind::BowDraw, false, true),
                   ArmPose::Bow);
        assert_eq!(arm_pose_for(UseKind::CrossbowCharge,
                                false, true),
                   ArmPose::CrossbowCharge);
        assert_eq!(arm_pose_for(UseKind::CrossbowCharge,
                                true, true),
                   ArmPose::CrossbowHold);
        assert_eq!(arm_pose_for(UseKind::ShieldBlock, false, true),
                   ArmPose::Block);
        assert_eq!(arm_pose_for(UseKind::Eat, false, true),
                   ArmPose::Item);
        assert_eq!(arm_pose_for(UseKind::None, false, false),
                   ArmPose::Empty);
        // Velors two_handed / affects_offhand truth table.
        for pose in [ArmPose::Bow, ArmPose::CrossbowHold,
                     ArmPose::CrossbowCharge] {
            assert!(pose.two_handed() && pose.affects_offhand());
        }
        assert!(!ArmPose::ThrowTrident.two_handed());
        assert!(ArmPose::ThrowTrident.affects_offhand());
        assert!(!ArmPose::Block.affects_offhand());
        assert!(!ArmPose::Spyglass.affects_offhand());
    }

    #[test]
    fn bh_p_lever_click_no_double_play() {
        for on in [true, false] {
            let cues = plan_cues(CueTrigger::LeverClick { on },
                                 0, (0.5, 64.0, 0.5));
            assert_eq!(cues.len(), 1, "on={on} double-play");
            assert_eq!(cues[0].packet[0], packet::LEVEL_EVENT as u8);
            assert!(catalog_lookup(cues[0].catalog).is_some());
        }
        // On and off emit the identical click (never click-fail).
        let on = plan_cues(CueTrigger::LeverClick { on: true },
                           0, (0.5, 64.0, 0.5));
        let off = plan_cues(CueTrigger::LeverClick { on: false },
                            0, (0.5, 64.0, 0.5));
        assert_eq!(on[0].packet, off[0].packet);
    }

    #[test]
    fn bh_p_elder_curse_self_only() {
        let cues = plan_cues(CueTrigger::ElderGuardianCurse,
                             7, (0.5, 64.0, 0.5));
        assert_eq!(cues.len(), 2);
        assert!(cues.iter()
            .all(|c| c.audience == Audience::SelfOnly));
    }

    #[test]
    fn bh_p_note_instrument_sandstone_is_bd() {
        assert_eq!(note_instrument("minecraft:sandstone"),
                   "note.bd");
        assert_eq!(note_instrument("minecraft:red_sandstone"),
                   "note.bd");
        assert_eq!(note_instrument("minecraft:sand"), "note.snare");
        assert_eq!(note_instrument("minecraft:soul_sand"),
                   "note.cow_bell");
        assert_eq!(note_instrument("minecraft:crimson_stem"),
                   "note.bassattack");
        assert_eq!(note_instrument("minecraft:bamboo_block"),
                   "note.bassattack");
    }

    #[test]
    fn bh_p_crack_speed_and_powered_flag() {
        assert_eq!(crack_speed_data(2.0), 65535);
        assert_eq!(crack_speed_data(-1.0), 0);
        assert_eq!(crack_speed_data(0.5), 32767);
        let mut p = PoseState::living();
        p.powered = true;
        p.blocked_using_damaged_shield = true;
        p.wants_to_wake = true;
        let f = p.flags();
        assert!(f.has(flag::POWERED));
        assert!(!f.has(flag::CHARGED));
        assert!(f.has(flag::BLOCKED_USING_DAMAGED_SHIELD));
        assert!(f.has(flag::WANTS_TO_WAKE));
        assert_eq!(f.main & (1 << flag::POWERED),
                   1 << flag::POWERED);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane11 {
    use super::*;

    const KINDS: [UseKind; 12] = [
        UseKind::Eat, UseKind::Drink, UseKind::BowDraw,
        UseKind::CrossbowCharge, UseKind::ShieldBlock,
        UseKind::TridentCharge, UseKind::Spyglass,
        UseKind::GoatHorn, UseKind::Brush, UseKind::Bundle,
        UseKind::Spear, UseKind::None,
    ];

    #[test]
    fn lane11_every_use_kind_has_catalog_row_and_pose() {
        for kind in KINDS {
            assert!(catalog_lookup(kind.catalog_row()).is_some(),
                "{kind:?} -> {}", kind.catalog_row());
            // Pose folds back to the same kind (eat/drink/
            // bundle keep the plain Item pose, so they fold
            // to None — the documented Velors behaviour).
            let pose = kind.arm_pose(false);
            match kind {
                UseKind::Eat | UseKind::Drink
                | UseKind::Bundle | UseKind::None => {
                    assert_eq!(pose.use_kind(), UseKind::None);
                }
                _ => assert_eq!(pose.use_kind(), kind, "{kind:?}"),
            }
        }
        assert_eq!(UseKind::CrossbowCharge.arm_pose(true),
                   ArmPose::CrossbowHold);
        assert_eq!(UseKind::CrossbowCharge.arm_pose(false),
                   ArmPose::CrossbowCharge);
    }

    #[test]
    fn lane11_arm_pose_velors_names_round_trip() {
        for pose in [ArmPose::Empty, ArmPose::Item,
                     ArmPose::Block, ArmPose::Bow,
                     ArmPose::CrossbowHold,
                     ArmPose::CrossbowCharge,
                     ArmPose::ThrowTrident, ArmPose::TootHorn,
                     ArmPose::Spyglass, ArmPose::Spear,
                     ArmPose::Brush] {
            assert_eq!(
                ArmPose::from_velors_name(pose.velors_name()),
                pose);
        }
        // Velors renames Bow; the use-animation name differs.
        assert_eq!(ArmPose::Bow.velors_name(), "bow_and_arrow");
        assert_eq!(UseKind::BowDraw.velors_name(), "bow");
        assert_eq!(ArmPose::from_velors_name("custom"),
                   ArmPose::Empty);
        // Adapter step 3 folds: "empty" resolves through
        // the adapter, unknown names fold in the wrapper.
        assert_eq!(ArmPose::Empty.velors_name(), "empty");
        assert_eq!(ArmPose::from_velors_name("empty"),
                   ArmPose::Empty);
        assert_eq!(ArmPose::from_velors_name("bogus"),
                   ArmPose::Empty);
    }

    #[test]
    fn lane11_direct_velors_calls_round_trip() {
        // UseKind <-> velors_core UseAnimation, 1:1.
        for kind in KINDS {
            assert_eq!(
                UseKind::from_velors(kind.to_velors()), kind);
        }
        assert_eq!(UseKind::ShieldBlock.to_velors(),
            velors_core::use_animation::UseAnimation::Block);
        assert_eq!(UseKind::GoatHorn.to_velors(),
            velors_core::use_animation::UseAnimation::TootHorn);
        // ArmPose is the velors_core type itself (no local
        // mirror): declaration names round-trip through the
        // Velors inherent API, Custom has no name and folds
        // to Empty only through the Bedrock name wrapper.
        for pose in ArmPose::VANILLA {
            assert_eq!(ArmPose::from_name(pose.name().unwrap()),
                       Some(pose));
            assert_eq!(
                ArmPose::from_velors_name(pose.velors_name()),
                pose);
        }
        let custom = velors_core::arm_pose::ArmPose::Custom {
            slot: 0, both: true, offhand: true,
            angles: [[0; 3]; 2] };
        assert_eq!(custom.name(), None);
        assert!(custom.two_handed() && custom.affects_offhand());
        assert_eq!(custom.velors_name(), "empty");
        assert_eq!(custom.use_kind(), UseKind::None);
    }

    #[test]
    fn lane11_application_order_matches_velors() {
        // Right bow (two-handed): left arm gives way.
        assert_eq!(
            ArmPose::application_order(ArmPose::Bow,
                                       ArmPose::Item),
            [Some(false), Some(true)]);
        // Left crossbow-hold (two-handed): right applied,
        // left omitted only if right affects offhand.
        assert_eq!(
            ArmPose::application_order(ArmPose::Item,
                                       ArmPose::CrossbowHold),
            [Some(true), Some(false)]);
        assert_eq!(
            ArmPose::application_order(ArmPose::ThrowTrident,
                                       ArmPose::CrossbowHold),
            [Some(true), None]);
        // Plain item both hands: left first, then right.
        assert_eq!(
            ArmPose::application_order(ArmPose::Item,
                                       ArmPose::Item),
            [Some(false), Some(true)]);
    }

    #[test]
    fn lane11_apply_use_drives_pose_flags() {
        let mut p = PoseState::living();
        assert_eq!(p.apply_use(UseKind::BowDraw, false),
                   ArmPose::Bow);
        assert!(p.flags().has(flag::USING_ITEM));
        assert!(!p.flags().has(flag::BLOCKING));
        assert_eq!(p.apply_use(UseKind::ShieldBlock, false),
                   ArmPose::Block);
        assert!(p.flags().has(flag::USING_ITEM));
        assert!(p.flags().has(flag::BLOCKING));
        // Bundle: Velors animation, no Bedrock pose flag.
        assert_eq!(p.apply_use(UseKind::Bundle, false),
                   ArmPose::Item);
        assert!(!p.flags().has(flag::USING_ITEM));
        assert!(!p.flags().has(flag::BLOCKING));
        // Crossbow loaded keeps flags, pose becomes Hold.
        p.apply_use(UseKind::CrossbowCharge, false);
        let charging = p.flags();
        assert_eq!(p.apply_use(UseKind::CrossbowCharge, true),
                   ArmPose::CrossbowHold);
        assert_eq!(p.flags(), charging);
        p.clear_use();
        assert!(!p.flags().has(flag::USING_ITEM));
        assert!(!p.flags().has(flag::BLOCKING));
    }

    #[test]
    fn lane11_use_lifecycle_cues_tagged_and_catalogued() {
        let pos = (0.5, 64.0, 0.5);
        // Starts with a one-shot: eat/drink/spyglass/horn/
        // brush/crossbow-loading.
        for kind in [UseKind::Eat, UseKind::Drink,
                     UseKind::Spyglass, UseKind::GoatHorn,
                     UseKind::Brush, UseKind::CrossbowCharge] {
            let cues = plan_cues(
                CueTrigger::UseStart { kind,
                                       crossbow_loaded: false },
                7, pos);
            assert_eq!(cues.len(), 1, "{kind:?} start");
            assert_eq!(cues[0].use_kind, kind);
            assert_eq!(cues[0].arm_pose, kind.arm_pose(false));
            assert_eq!(cues[0].catalog, kind.catalog_row());
            assert!(catalog_lookup(cues[0].catalog).is_some());
            assert!(!cues[0].packet.is_empty());
        }
        // Pose-only starts plan zero cues by design.
        for kind in [UseKind::BowDraw, UseKind::ShieldBlock,
                     UseKind::TridentCharge, UseKind::Spear,
                     UseKind::Bundle, UseKind::None] {
            assert!(plan_cues(
                CueTrigger::UseStart { kind,
                                       crossbow_loaded: false },
                7, pos).is_empty(), "{kind:?} start pose-only");
        }
        // Loaded crossbow raised again: pose-only too.
        assert!(plan_cues(
            CueTrigger::UseStart {
                kind: UseKind::CrossbowCharge,
                crossbow_loaded: true },
            7, pos).is_empty());
        // Spyglass stop sound; other stops flag-clear only.
        let stop = plan_cues(
            CueTrigger::UseStop { kind: UseKind::Spyglass },
            7, pos);
        assert_eq!(stop.len(), 1);
        assert_eq!(stop[0].arm_pose, ArmPose::Item);
        assert!(plan_cues(
            CueTrigger::UseStop { kind: UseKind::BowDraw },
            7, pos).is_empty());
        // Loop ticks only for eat/drink/brush.
        for kind in [UseKind::Eat, UseKind::Drink,
                     UseKind::Brush] {
            let cues = plan_cues(CueTrigger::UseTick { kind },
                                 7, pos);
            assert_eq!(cues.len(), 1, "{kind:?} tick");
            assert_eq!(cues[0].use_kind, kind);
        }
        assert!(plan_cues(
            CueTrigger::UseTick { kind: UseKind::BowDraw },
            7, pos).is_empty());
    }

    #[test]
    fn lane11_use_complete_and_release_cues() {
        let pos = (0.5, 64.0, 0.5);
        for kind in [UseKind::Eat, UseKind::Drink] {
            let cues = plan_cues(
                CueTrigger::UseComplete {
                    kind, item_network_id: 0x1234,
                    use_method: 1 },
                7, pos);
            assert_eq!(cues.len(), 2, "{kind:?} complete");
            // CompletedUsingItem to self first, burp nearby.
            assert_eq!(cues[0].audience, Audience::SelfOnly);
            assert_eq!(cues[0].packet[0], 0x8E);
            assert_eq!(cues[1].audience, Audience::Nearby);
            assert!(cues.iter().all(|c| c.use_kind == kind
                && c.arm_pose == ArmPose::Item
                && catalog_lookup(c.catalog).is_some()));
        }
        assert!(plan_cues(
            CueTrigger::UseComplete {
                kind: UseKind::BowDraw, item_network_id: 1,
                use_method: 0 },
            7, pos).is_empty());
        // Release cues carry post-release Item pose.
        for (trigger, kind) in [
            (CueTrigger::CrossbowShoot,
             UseKind::CrossbowCharge),
            (CueTrigger::TridentThrow,
             UseKind::TridentCharge),
            (CueTrigger::BowShoot, UseKind::BowDraw),
        ] {
            let cues = plan_cues(trigger, 7, pos);
            assert_eq!(cues.len(), 1, "{trigger:?}");
            assert_eq!(cues[0].use_kind, kind);
            assert_eq!(cues[0].arm_pose, ArmPose::Item);
            assert!(catalog_lookup(cues[0].catalog).is_some());
        }
        // Pre-existing use cues are tagged; non-use cues are not.
        let charged = plan_cues(CueTrigger::CrossbowCharged,
                                7, pos);
        assert!(charged.iter().all(|c|
            c.use_kind == UseKind::CrossbowCharge
            && c.arm_pose == ArmPose::CrossbowHold));
        let crit = plan_cues(CueTrigger::Crit { magic: false },
                             7, pos);
        assert_eq!(crit[0].use_kind, UseKind::None);
        assert_eq!(crit[0].arm_pose, ArmPose::Empty);
    }
    #[test]
    fn partial_hooks_cover_every_partial_row() {
        // Provenance (full-suite slot-test-full-1942,
        // 22 FAILED): the villager hook once began
        // "happy wired (...)" and failed the prefix pin
        // below -- a hook must lead with its flip
        // condition (code:/phone-verify/HELD:), not with
        // the already-wired sub-part.
        // BH animations lane re-audit: every Partial row
        // has exactly one exact hook / flip condition, in
        // CATALOG order; no Wired/Missing/ClientDriven row
        // may appear (a flip must delete its entry in the
        // same change that updates EXPECTED_WIRED_NOW).
        let partial: Vec<&str> = CATALOG.iter()
            .filter(|s| s.status == Status::Partial)
            .map(|s| s.name).collect();
        let hooked: Vec<&str> = PARTIAL_HOOKS.iter()
            .map(|(row, _)| *row).collect();
        assert_eq!(hooked, partial);
        assert_eq!(PARTIAL_HOOKS.len(), 57);
        assert_eq!(count_by_status(Status::Partial), 57);
        for (row, hook) in PARTIAL_HOOKS {
            assert!(hook.len() > 40, "{row}: hook too vague");
            assert!(
                hook.starts_with("code:")
                    || hook.starts_with("phone-verify")
                    || hook.starts_with("HELD:"),
                "{row}: hook must name code site, phone \
                 verify, or HELD flip: {hook}");
            assert_eq!(catalog_lookup(row).unwrap().status,
                       Status::Partial, "{row}");
        }
        // Knockback coverage entry must not become a
        // second flip path.
        let kb = PARTIAL_HOOKS.iter()
            .find(|(row, _)| *row == "knockback motion")
            .unwrap();
        assert!(kb.1.contains("KNOCKBACK_MOTION_FLIP_HOOK"));
        assert!(kb.1.contains("not in this lane"));
        assert_eq!(catalog_lookup("knockback motion")
            .unwrap().status, Status::Partial);
    }

    #[test]
    fn partial_reaudit_note_facts_pinned() {
        // Facts established by re-grepping server.rs /
        // entities.rs send sites (2026-12-15); pinning
        // them stops the notes drifting back to the stale
        // "verify / missing" wording they replaced.
        let note = |row: &str| catalog_lookup(row).unwrap().note;
        // Breed emits ActorEvent 21, not 26.
        let breed = catalog_lookup("breed love hearts").unwrap();
        assert_eq!(breed.event_id, actor_event::LOVE_PARTICLES as i64);
        assert_eq!(breed.event_id, 21);
        assert!(note("breed love hearts").contains("ActorEvent 21"));
        // Shield-disable flag clear is wired; sound is not.
        assert!(note("shield disabled (axe)")
            .contains("only item.shield.break sound missing"));
        // Lever/button click wired; plate is the gap, and
        // LevelEvent 1000 would double-play there.
        assert!(note("lever/button/plate click")
            .contains("pressure-plate"));
        assert!(note("lever/button/plate click")
            .contains("double-play"));
        // Note block discards the instrument today.
        assert!(note("note block").contains("note.harp only"));
        // Explosion FX are emitted by entities::explode.
        assert!(note("explosion burst")
            .contains("minecraft:explosion_particle"));
        // Totem broadcast is dimension-wide, not self-only.
        assert!(note("totem of undying pop")
            .contains("dimension-wide"));
        // Pickup order is TakeItemActor before RemoveActor;
        // only the player pop sound is missing.
        assert!(note("item pickup fly-to-player")
            .contains("before RemoveActor"));
        assert!(note("item pickup fly-to-player")
            .contains("random.pop missing"));
        // Mob on-fire flag exists in mob metadata.
        assert!(note("on-fire flames").contains("mob metadata"));
        // Villager/guardian/tame/teleport/splash gaps are
        // emit-site gaps, not "verify" unknowns.
        assert!(note("villager angry/happy/trade")
            .contains("23 happy wired"));
        assert!(note("villager angry/happy/trade")
            .contains("22 angry never emitted"));
        assert!(note("guardian beam/attack")
            .contains("ActorEvent 28 guardian attack never emitted"));
        assert!(note("tame hearts/smoke")
            .contains("never emitted"));
        assert!(note("teleport particles")
            .contains("no LevelEvent 2013"));
        assert!(note("potion splash burst")
            .contains("never LevelEvent 2002"));
        // Held-item broadcast exists (exclude-self).
        assert!(note("held item change")
            .contains("broadcast MobEquipment to others"));
        // Knockback arm is in tree but row held Partial.
        assert!(note("knockback motion").contains("HELD Partial"));
        assert!(note("knockback motion")
            .contains("KNOCKBACK_MOTION_FLIP_HOOK"));
    }

}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_anim_wire {
    use super::*;

    #[test]
    fn bh_wire_new_triggers_plan_catalogued_cues() {
        let pos = (0.5, 64.0, 0.5);
        for trigger in [
            CueTrigger::RiptideSpin { level: 2 },
            CueTrigger::Barrel { open: true },
            CueTrigger::Barrel { open: false },
            CueTrigger::Piston { extend: true, facing: 1 },
            CueTrigger::Piston { extend: false, facing: 5 },
            CueTrigger::TntMinecartPrime,
            CueTrigger::WardenSonicBoom {
                target_eye_millis: (10500, 65620, 500) },
            CueTrigger::Emote {
                emote_id: "wave", length_ticks: 40 },
            CueTrigger::MobMeleeSwing,
            CueTrigger::DoorToggle { open: true, variant: 0 },
            CueTrigger::DoorToggle { open: false, variant: 1 },
            CueTrigger::DoorToggle { open: true, variant: 2 },
            CueTrigger::BellRing { direction: 3 },
            CueTrigger::ConduitPulse { active: true },
            CueTrigger::FireworkLaunch,
            CueTrigger::FireworkBlast,
            CueTrigger::BoatRow {
                right: true, rowing_time_millis: 250 },
            CueTrigger::BoatRow {
                right: false, rowing_time_millis: 0 },
            CueTrigger::FishingCast,
            CueTrigger::FishingReel,
            CueTrigger::ItemPickupPop,
            CueTrigger::PotionSplash { aux: 7 },
            CueTrigger::Tame { success: true },
            CueTrigger::Tame { success: false },
            CueTrigger::VillagerMood { happy: true },
            CueTrigger::VillagerMood { happy: false },
            CueTrigger::GuardianAttack,
            CueTrigger::PressurePlateClick { on: true },
            CueTrigger::CrossbowStage { stage: 2 },
            CueTrigger::GoatHornVariant { variant: 3 },
            CueTrigger::RavagerRoar,
            CueTrigger::BlockPlace { sound: "dig.stone" },
        ] {
            let cues = plan_cues(trigger, 7, pos);
            assert!(!cues.is_empty(), "{trigger:?} no cue");
            for cue in &cues {
                assert!(!cue.packet.is_empty());
                assert!(catalog_lookup(cue.catalog).is_some(),
                    "{trigger:?} -> {}", cue.catalog);
            }
        }
        // Piglin admire is pose-flag state: zero cues, and
        // the flag really lands in the extended word.
        assert!(plan_cues(CueTrigger::PiglinAdmire, 7, pos)
            .is_empty());
        let mut p = PoseState::living();
        p.admiring = true;
        p.spin_attack = true;
        p.sonic_boom = true;
        assert!(p.flags().has(flag::ADMIRING));
        assert!(p.flags().has(flag::SPIN_ATTACK));
        assert!(p.flags().has(flag::SONIC_BOOM));
        // No double-play: single-sound rows plan one cue.
        for trigger in [
            CueTrigger::Barrel { open: true },
            CueTrigger::DoorToggle { open: true, variant: 0 },
            CueTrigger::PressurePlateClick { on: false },
            CueTrigger::ItemPickupPop,
            CueTrigger::CrossbowStage { stage: 2 },
            CueTrigger::GoatHornVariant { variant: 0 },
        ] {
            assert_eq!(plan_cues(trigger, 7, pos).len(), 1,
                "{trigger:?} double-play");
        }
        // Note block now carries its particle (3 cues).
        assert_eq!(plan_cues(
            CueTrigger::NoteBlock {
                pitch: 12,
                block_below: "minecraft:gold_block" },
            0, pos).len(), 3);
        // Boat rowing excludes the predicting rower.
        assert_eq!(plan_cues(
            CueTrigger::BoatRow {
                right: true, rowing_time_millis: 0 },
            7, pos)[0].audience, Audience::SeersNotSelf);
    }

    #[test]
    fn bh_wire_packet_shapes_and_helpers() {
        // Emote 0x8A varuint header + runtime + id + length.
        let e = emote_packet(9, "wave", 40, 1);
        assert_eq!(&e[..2], &[0x8A, 0x01]);
        assert_eq!(e[e.len() - 1], 1); // server-side flag
        // SpawnParticleEffect 0x76 single-byte header.
        let sp = spawn_particle_effect_packet(
            particle::NOTE, (0.0, 64.0, 0.0));
        assert_eq!(sp[0], packet::SPAWN_PARTICLE_EFFECT as u8);
        assert_eq!(sp[1], 0); // dimension
        // Name helpers clamp instead of inventing variants.
        assert_eq!(riptide_sound(0), "item.trident.riptide_1");
        assert_eq!(riptide_sound(9), "item.trident.riptide_3");
        assert_eq!(goat_horn_sound(7),
                   "item.goat_horn.sound.7");
        assert_eq!(goat_horn_sound(99),
                   "item.goat_horn.sound.7");
        // Stage transition ticks agree with draw_stage.
        for total in [10u64, 15, 20, 25] {
            for stage in 1..=3u8 {
                let t = crossbow_stage_transition_tick(
                    stage, total);
                assert!(draw_stage(t, total) >= stage,
                    "total {total} stage {stage} tick {t}");
                if t > 0 {
                    assert!(draw_stage(t - 1, total) < stage,
                        "total {total} stage {stage} early");
                }
            }
        }
        assert_eq!(crossbow_stage_transition_tick(2, 25), 17);
        assert_eq!(crossbow_stage_transition_tick(1, 0), 0);
        // Bell direction: dominant axis, facing ids.
        assert_eq!(bell_direction(2.0, 0.5), 5);
        assert_eq!(bell_direction(-2.0, 0.5), 4);
        assert_eq!(bell_direction(0.5, 2.0), 3);
        assert_eq!(bell_direction(0.5, -2.0), 2);
    }

    #[test]
    fn bh_wire_event_wiring_covers_missing_and_code_rows() {
        // Wave5 dedup: 39 entries; the other 11 rows
        // live only in SERVER_READY_EMIT_SITES.
        assert_eq!(EVENT_WIRING.len(), 39);
        let mut seen: Vec<&str> = Vec::new();
        for (row, trigger, site) in EVENT_WIRING {
            assert!(catalog_lookup(row).is_some(), "{row}");
            assert!(!trigger.is_empty() && !site.is_empty());
            assert!(!seen.contains(row), "dup {row}");
            seen.push(row);
        }
        // Every Missing row is covered exactly once:
        // here, or in SERVER_READY_EMIT_SITES (wave5
        // dedup — never both, never neither).
        for spec in missing() {
            let in_ready = SERVER_READY_EMIT_SITES.iter()
                .any(|s| s.catalog == spec.name);
            assert!(seen.contains(&spec.name) != in_ready,
                "missing row {} coverage duplicated/absent",
                spec.name);
        }
        for site in SERVER_READY_EMIT_SITES {
            assert!(!seen.contains(&site.catalog),
                "{} duplicated in EVENT_WIRING", site.catalog);
        }
        // Planner completeness must not flip any row:
        // CATALOG wired set stays the verified 19 while
        // emit-wired cue triggers are 40 (row flips owed
        // after phone verify, not on grep strength).
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(WIRED_CUE_TRIGGERS.len(), 40);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(count_by_status(Status::Partial), 57);
        // Bonemeal really broadcasts server-side: Wired,
        // and absent from EVENT_WIRING (no double sparkle).
        assert_eq!(catalog_lookup("bonemeal sparkle")
            .unwrap().status, Status::Wired);
        assert!(!seen.contains(&"bonemeal sparkle"));
        // Ravager roar planner: exactly the 2022 particle
        // cue (sound already emits entities-side).
        let pos = (0.5, 64.0, 0.5);
        let roar = plan_cues(CueTrigger::RavagerRoar, 7, pos);
        assert_eq!(roar.len(), 1);
        assert_eq!(roar[0].catalog, "ravager roar");
        // Block-place fallback excludes the placer.
        assert_eq!(plan_cues(
            CueTrigger::BlockPlace { sound: "dig.stone" },
            7, pos)[0].audience, Audience::SeersNotSelf);
    }

    #[test]
    fn bh_server_ready_emit_sites_six() {
        // Exactly 6, unique triggers, real catalog rows,
        // none already claimed wired, every site naming
        // its typed emit constructor + guard/replace.
        assert_eq!(SERVER_READY_EMIT_SITES.len(), 6);
        let mut seen: Vec<&str> = Vec::new();
        for site in SERVER_READY_EMIT_SITES {
            assert!(!seen.contains(&site.trigger),
                    "dup {}", site.trigger);
            seen.push(site.trigger);
            assert!(catalog_lookup(site.catalog).is_some(),
                    "{} row {}", site.trigger, site.catalog);
            assert!(!WIRED_CUE_TRIGGERS
                        .contains(&site.trigger),
                    "{} already wired", site.trigger);
            assert!(site.api.starts_with("emit::"),
                    "{}", site.trigger);
            assert!(!site.guard.is_empty()
                    && !site.replace.is_empty());
            assert_eq!(server_ready_emit_site(site.trigger),
                       Some(site));
        }
        assert!(server_ready_emit_site("Bonemeal").is_none());
        // Reconcile 2026-12-16: Piston and
        // GoatHornVariant landed (now in
        // WIRED_CUE_TRIGGERS), SquidInk still owed.
        assert!(server_ready_emit_site("Piston").is_none());
        assert!(WIRED_CUE_TRIGGERS.contains(&"Piston"));
        assert!(server_ready_emit_site("GoatHornVariant")
                    .is_none());
        assert!(WIRED_CUE_TRIGGERS
                    .contains(&"GoatHornVariant"));
        assert!(server_ready_emit_site("SquidInk").is_some());
        // Landed 2026-12-16 concurrent: DoorToggle +
        // RavagerRoar wired, rows still Partial.
        for name in ["DoorToggle", "RavagerRoar"] {
            assert!(server_ready_emit_site(name).is_none());
            assert!(WIRED_CUE_TRIGGERS.contains(&name));
        }
        assert_eq!(catalog_lookup(
            "door/trapdoor/gate toggle").unwrap().status,
            Status::Partial);
        assert_eq!(catalog_lookup("ravager roar")
                       .unwrap().status, Status::Partial);
        // Landed 2026-12-16: ElderGuardianCurse +
        // MobMeleeSwing wired via apply_entity_event
        // intercepts, rows still Partial (no flip).
        for name in ["ElderGuardianCurse",
                     "MobMeleeSwing"] {
            assert!(server_ready_emit_site(name).is_none());
            assert!(WIRED_CUE_TRIGGERS.contains(&name));
            assert_eq!(emit_class(name),
                       Some(EmitClass::SendCuesWired));
        }
        assert_eq!(catalog_lookup(
            "elder guardian curse ghost").unwrap().status,
            Status::Partial);
        assert_eq!(catalog_lookup("mob melee swing")
                       .unwrap().status, Status::Partial);
        // Duplicate BlockEvent builder stays labelled:
        // canonical here, packets.rs pair marked delete.
        assert_eq!(BLOCK_EVENT_BUILDER_CANONICAL,
                   "animations::block_event_packet");
        assert!(BLOCK_EVENT_BUILDER_DUPLICATE_DELETE
                    .contains("packets::chest_lid_event_packet"));
        // Wrappers delegate to the one encoder: lid and
        // bell at same pos/type differ only in data word.
        assert_eq!(container_lid_packet((1, 64, -2), 2),
                   block_event_packet((1, 64, -2), 1, 2));
        assert_eq!(bell_ring_packet((1, 64, -2), 3),
                   block_event_packet((1, 64, -2), 1, 3));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave5_emit {
    use super::*;
    use std::net::SocketAddr;

    fn addr() -> SocketAddr {
        "127.0.0.1:19132".parse().unwrap()
    }

    #[test]
    fn wave5_six_constructors_match_ready_sites() {
        // Written wave5, NOT run in the no-cargo lane.
        // Every owed constructor builds the trigger its
        // SERVER_READY_EMIT_SITES row names, carries that
        // row, plans non-empty catalogued cues, and none
        // of the 6 is in WIRED_CUE_TRIGGERS. Landed
        // constructors (goat_horn_variant, door_toggle_
        // edge, ravager_roar, elder_guardian_curse,
        // mob_melee_swing): wired, site None, rows
        // still Partial until phone-verify.
        let pos = (0.5, 64.0, 0.5);
        let calls = [
            emit::squid_ink(7, pos, 0).unwrap(),
            emit::tnt_minecart_prime_edge(false, true, 7,
                                          pos, 0).unwrap(),
            emit::guardian_attack_edge(0, 1, 7, pos, 0)
                .unwrap(),
            emit::warden_sonic_boom(7, pos, (10.5, 65.62, 0.5), 0).unwrap(),
            emit::tame_attempt(false, false, true, 7,
                               pos, 0).unwrap(),
            emit::potion_splash(7, pos, 0).unwrap(),
        ];
        assert_eq!(calls.len(), SERVER_READY_EMIT_SITES.len());
        for (call, site) in calls.iter()
            .zip(SERVER_READY_EMIT_SITES.iter()) {
            assert_eq!(cue_trigger_name(call.trigger),
                       site.trigger);
            assert_eq!(call.site, Some(site));
            assert!(!WIRED_CUE_TRIGGERS
                        .contains(&site.trigger),
                    "{} already wired", site.trigger);
            let cues = call.cues();
            assert!(!cues.is_empty(), "{}", site.trigger);
            for cue in &cues {
                assert_eq!(cue.catalog, site.catalog,
                           "{}", site.trigger);
                assert!(!cue.packet.is_empty());
            }
        }
        let goat = emit::goat_horn_variant(3, 7, pos, 0,
                                           addr()).unwrap();
        assert_eq!(goat.site, None);
        assert!(WIRED_CUE_TRIGGERS
                    .contains(&"GoatHornVariant"));
        for landed in [
            emit::door_toggle_edge(false, true, 0,
                                   (1, 64, -2), 0).unwrap(),
            emit::ravager_roar(7, pos, 0).unwrap(),
            emit::elder_guardian_curse(7, pos, 0, addr())
                .unwrap(),
            emit::mob_melee_swing(7, pos, 0).unwrap(),
        ] {
            assert_eq!(landed.site, None);
            assert!(WIRED_CUE_TRIGGERS.contains(
                &cue_trigger_name(landed.trigger)));
            assert!(!landed.cues().is_empty());
        }
        assert_eq!(catalog_lookup("goat horn").unwrap()
                       .status, Status::Partial);
        assert!(!goat.cues().is_empty());
    }

    #[test]
    fn wave5_args_tuple_is_send_cues_order() {
        // (trigger, runtime, pos, dim, self_addr) — the
        // exact server.rs send_cues signature order.
        let pos = (1.5, 64.0, -2.5);
        let (trigger, runtime, p, dim, self_addr) =
            emit::elder_guardian_curse(9, pos, 2, addr())
                .unwrap().args();
        assert_eq!(trigger, CueTrigger::ElderGuardianCurse);
        assert_eq!(runtime, 9);
        assert_eq!(p, pos);
        assert_eq!(dim, 2);
        assert_eq!(self_addr, Some(addr()));
        // SelfOnly cues would be dropped without addr.
        assert!(emit::elder_guardian_curse(9, pos, 2, addr())
            .unwrap().cues().iter()
            .all(|c| c.audience == Audience::SelfOnly));
        // Block/level cues carry runtime 0, no self addr.
        let splash = emit::potion_splash(7, pos, 1).unwrap();
        assert_eq!(splash.runtime, 0);
        assert_eq!(splash.self_addr, None);
        assert_eq!(splash.dim, 1);
    }

    #[test]
    fn wave5_guards_encoded_in_constructors() {
        // Door: no state change or bad variant = no call
        // (per-tick redstone recompute cannot spam).
        assert!(emit::door_toggle_edge(true, true, 0,
                                       (0, 64, 0), 0)
                .is_none());
        assert!(emit::door_toggle_edge(false, false, 1,
                                       (0, 64, 0), 0)
                .is_none());
        assert!(emit::door_toggle_edge(false, true, 3,
                                       (0, 64, 0), 0)
                .is_none());
        let door = emit::door_toggle_edge(false, true, 2,
                                          (1, 64, -2), 0)
            .unwrap();
        assert_eq!(door.runtime, 0);
        assert_eq!(door.pos, block_centre((1, 64, -2)));
        assert_eq!(door.pos, (1.5, 64.5, -1.5));
        // Goat horn: variant range checked, addr kept.
        assert!(emit::goat_horn_variant(8, 7, (0.0, 0.0, 0.0),
                                        0, addr()).is_none());
        assert_eq!(emit::goat_horn_variant(7, 7,
                                           (0.0, 0.0, 0.0),
                                           0, addr())
                   .unwrap().self_addr, Some(addr()));
        // Tame both outcomes plan exactly one cue, and
        // only for an untamed adult attempt: already-
        // tamed (feed-to-heal) and baby form nothing.
        for success in [true, false] {
            assert_eq!(emit::tame_attempt(
                false, false, success, 7, (0.5, 64.0, 0.5),
                0).unwrap().cues().len(), 1);
            assert!(emit::tame_attempt(
                true, false, success, 7, (0.5, 64.0, 0.5),
                0).is_none());
            assert!(emit::tame_attempt(
                false, true, success, 7, (0.5, 64.0, 0.5),
                0).is_none());
        }
    }

    #[test]
    fn wave5_trigger_names_reconcile_tables() {
        // cue_trigger_name strings are the table keys:
        // wired names round-trip, ready names disjoint.
        assert_eq!(cue_trigger_name(CueTrigger::Piston {
            extend: true, facing: 1 }), "Piston");
        assert!(WIRED_CUE_TRIGGERS.contains(&"Piston"));
        for site in SERVER_READY_EMIT_SITES {
            assert_eq!(server_ready_emit_site(site.trigger),
                       Some(site));
            assert!(!WIRED_CUE_TRIGGERS
                        .contains(&site.trigger));
        }
        assert_eq!(WIRED_CUE_TRIGGERS.len(), 40);
        assert_eq!(SERVER_READY_EMIT_SITES.len(), 6);
        assert_eq!(EVENT_WIRING.len(), 39);
    }

    #[test]
    fn emit_rejects_unformable_packets() {
        // Actor runtime <= 0, non-finite pos, dim outside
        // 0..=2 and negative potion aux cannot form a
        // valid packet: None (send nothing), never a
        // sign-extended runtime varuint or NaN vec3.
        let pos = (0.5, 64.0, 0.5);
        assert!(emit::squid_ink(0, pos, 0).is_none());
        assert!(emit::squid_ink(-1, pos, 0).is_none());
        assert!(emit::mob_melee_swing(
            7, (f32::NAN, 64.0, 0.5), 0).is_none());
        assert!(emit::ravager_roar(
            7, (0.5, f32::INFINITY, 0.5), 0).is_none());
        assert!(emit::tame_attempt(false, false, true, 7,
                                   pos, 3).is_none());
        assert!(emit::tame_attempt(false, false, true, 7,
                                   pos, -1).is_none());
        assert!(emit::potion_splash(-1, pos, 0).is_none());
        assert!(emit::door_toggle_edge(
            false, true, 0, (0, 64, 0), 3).is_none());
        assert!(emit::elder_guardian_curse(
            0, pos, 0, addr()).is_none());
        assert!(emit::goat_horn_variant(
            0, -2, pos, 0, addr()).is_none());
        // Accessors mirror the guarded construction.
        let call = emit::squid_ink(7, pos, 1).unwrap();
        assert_eq!(call.trigger(), CueTrigger::SquidInk);
        assert_eq!(call.runtime(), 7);
        assert_eq!(call.pos(), pos);
        assert_eq!(call.dim(), 1);
        assert_eq!(call.self_addr(), None);
        assert_eq!(call.site().unwrap().trigger,
                   "SquidInk");
    }

    #[test]
    fn negative_y_block_pos_is_varuint32_pattern() {
        // Deepslate chest lid (1,-64,-2): y=-64 as u32
        // pattern 0xFFFFFFC0 -> varuint C0 FF FF FF 0F
        // (5 bytes), not the 10-byte sign-extended u64.
        assert_eq!(
            container_lid_packet((1, -64, -2), 1),
            vec![0x1A, 2, 0xC0, 0xFF, 0xFF, 0xFF, 0x0F,
                 3, 2, 2]);
        // PlaySound below y=0 rides the same encoder.
        let snd = play_sound_packet(
            "random.pop", (0.0, -1.0, 0.0), 1.0, 1.0);
        assert!(snd.windows(5).any(
            |w| w == [0xF8, 0xFF, 0xFF, 0xFF, 0x0F]));
    }

    #[test]
    fn plan_cues_rejects_out_of_range_variants() {
        // No silently-wrong sound for caller bugs.
        let pos = (0.5, 64.0, 0.5);
        assert!(plan_cues(CueTrigger::DoorToggle {
            open: true, variant: 3 }, 0, pos).is_empty());
        assert!(plan_cues(CueTrigger::GoatHornVariant {
            variant: 8 }, 7, pos).is_empty());
        assert!(plan_cues(CueTrigger::CrossbowStage {
            stage: 0 }, 7, pos).is_empty());
        assert!(plan_cues(CueTrigger::CrossbowStage {
            stage: 4 }, 7, pos).is_empty());
        assert_eq!(plan_cues(CueTrigger::CrossbowStage {
            stage: 2 }, 7, pos).len(), 1);
        // Transition tick stays exact at the overflow edge.
        assert_eq!(crossbow_stage_transition_tick(
            2, u64::MAX), u64::MAX - u64::MAX / 3);
    }

    #[test]
    fn bh_server_ready_plan_matches_real_emit_sites() {
        // 2026-12-16 re-grep pins: stale replace/guard
        // text must not creep back (see module docs).
        let squid = server_ready_emit_site("SquidInk")
            .unwrap();
        assert!(squid.replace.contains("ink_particle"));
        assert!(!squid.replace.contains("basic_smoke"));
        // RavagerRoar landed via server intercept of
        // both entities 62 sites: no owed row left.
        assert!(server_ready_emit_site("RavagerRoar")
                    .is_none());
        assert!(WIRED_CUE_TRIGGERS
                    .contains(&"RavagerRoar"));
        // Elder + mob-melee landed via intercepts:
        // no owed row, wired, checklist pins traps.
        for name in ["ElderGuardianCurse",
                     "MobMeleeSwing"] {
            assert!(server_ready_emit_site(name).is_none());
            assert!(WIRED_CUE_TRIGGERS.contains(&name));
        }
        assert!(ELDER_CURSE_PHONE_VERIFY[0]
                    .contains("event == 35"));
        assert!(ELDER_CURSE_PHONE_VERIFY[0]
                    .contains("double ghost"));
        assert!(catalog_lookup("elder guardian curse ghost")
                    .unwrap().note.contains("LANDED"));
        assert!(catalog_lookup("mob melee swing")
                    .unwrap().note.contains("LANDED"));
        let warden = server_ready_emit_site(
            "WardenSonicBoom").unwrap();
        assert!(warden.replace.contains("BOTH"));
        assert!(warden.replace
            .contains("warden_sonic_particles"));
        let guard = server_ready_emit_site(
            "GuardianAttack").unwrap();
        assert!(guard.guard.contains("next_charge=1"));
        assert!(guard.api
                    .contains("guardian_attack_edge"));
        assert!(guard.replace.contains("TARGET_EID=6"));
        assert!(!guard.replace.contains("enc(37)"));
        // FireworkBlast landed: no ready-site row, the
        // trigger is send_cues-wired instead.
        assert!(server_ready_emit_site("FireworkBlast")
                    .is_none());
        assert!(WIRED_CUE_TRIGGERS
                    .contains(&"FireworkBlast"));
        // No row flipped on planner strength.
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(WIRED_CUE_TRIGGERS.len(), 40);
    }

    #[test]
    fn squid_ink_blocker_documented_not_wired() {
        // BH lane 2026-12-16: SquidInk is documented as
        // blocked on the entities.rs forwarding hop
        // (SQUID_INK_EMIT_BLOCKER), NOT wired from here.
        // Planner cue is exactly one ActorEvent 15;
        // row stays Partial, trigger stays out of the
        // send_cues list, counts unchanged.
        assert_eq!(SQUID_INK_EMIT_BLOCKER.len(), 5);
        assert!(SQUID_INK_EMIT_BLOCKER[0]
            .contains("damage_mob"));
        assert!(SQUID_INK_EMIT_BLOCKER[1]
            .contains("apply_passive_events"));
        assert!(SQUID_INK_EMIT_BLOCKER[2]
            .contains("broadcasts"));
        assert!(SQUID_INK_EMIT_BLOCKER[4]
            .contains("Do NOT add"));
        let call = emit::squid_ink(7, (0.5, 64.0, 0.5), 0)
            .unwrap();
        let cues = call.cues();
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].catalog, "squid ink cloud");
        assert_eq!(cues[0].packet[0] as u64,
                   packet::ACTOR_EVENT);
        assert!(server_ready_emit_site("SquidInk")
                    .is_some());
        assert!(!WIRED_CUE_TRIGGERS.contains(&"SquidInk"));
        assert_eq!(catalog_lookup("squid ink cloud")
                       .unwrap().status, Status::Partial);
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(count_by_status(Status::ClientDriven),
                   4);
        assert_eq!(CATALOG.len(), 97);
    }

    #[test]
    fn tnt_minecart_prime_edge_documented_not_wired() {
        // BH lane 2026-12-16, written NOT run (no-cargo
        // lane): TntMinecartPrime is blocked on the
        // whole cart fuse state machine
        // (TNT_MINECART_PRIME_BLOCKER), NOT wired from
        // here. Only the unprimed -> primed flip forms
        // a call: a powered activator rail is a
        // per-tick level, so steady primed/unprimed
        // and the burn-out flip must all send nothing
        // (no 80t ActorEvent 31 + hiss spam).
        let pos = (0.5, 64.0, 0.5);
        for (was, now) in [(false, false), (true, true),
                           (true, false)] {
            assert!(emit::tnt_minecart_prime_edge(
                was, now, 7, pos, 0).is_none(),
                "{was} -> {now} must not prime");
        }
        // Invalid actor inputs still rejected on the
        // one real edge.
        assert!(emit::tnt_minecart_prime_edge(
            false, true, 0, pos, 0).is_none());
        assert!(emit::tnt_minecart_prime_edge(
            false, true, 7, pos, 3).is_none());
        let call = emit::tnt_minecart_prime_edge(
            false, true, 7, pos, 0).unwrap();
        assert_eq!(call.trigger(),
                   CueTrigger::TntMinecartPrime);
        assert_eq!(call.site().unwrap().trigger,
                   "TntMinecartPrime");
        assert!(call.site().unwrap().api
                    .contains("tnt_minecart_prime_edge"));
        // Cue pair: ActorEvent 31 + LevelEvent fuse
        // hiss, both catalogued to the Missing row.
        let cues = call.cues();
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].packet[0] as u64,
                   packet::ACTOR_EVENT);
        assert_eq!(cues[1].packet[0] as u64,
                   packet::LEVEL_EVENT);
        for cue in &cues {
            assert_eq!(cue.catalog, "TNT minecart prime");
        }
        // Blocker pins the absent pieces, row stays
        // Missing, trigger stays owed, counts held.
        assert_eq!(TNT_MINECART_PRIME_BLOCKER.len(), 6);
        assert!(TNT_MINECART_PRIME_BLOCKER[0]
                    .contains("is_vehicle"));
        assert!(TNT_MINECART_PRIME_BLOCKER[2]
                    .contains("activator_rail_action"));
        assert!(TNT_MINECART_PRIME_BLOCKER[3]
                    .contains("double-plays"));
        assert!(server_ready_emit_site("TntMinecartPrime")
                    .is_some());
        assert!(!WIRED_CUE_TRIGGERS
                    .contains(&"TntMinecartPrime"));
        assert_eq!(emit_class("TntMinecartPrime"),
                   Some(EmitClass::ServerReadyOwed));
        let row = catalog_lookup("TNT minecart prime")
            .unwrap();
        assert_eq!(row.status, Status::Missing);
        assert!(row.note
                    .contains("TNT_MINECART_PRIME_BLOCKER"));
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(count_by_status(Status::ClientDriven),
                   4);
        assert_eq!(CATALOG.len(), 97);
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
    }

    #[test]
    fn guardian_attack_edge_documented_not_wired() {
        // BH lane 2026-12-16, written NOT run (no-cargo
        // lane): GuardianAttack is blocked on the
        // ActorEvent 28 forwarding hop + beam-start
        // metadata resend
        // (GUARDIAN_ATTACK_EMIT_BLOCKER), NOT wired
        // from here; the TARGET_EID key-6 encoder fix
        // already landed entities-side. Only the
        // charge 0 -> 1 flip forms a call: steady
        // charging, the fire tick and LOS/range reset
        // (next_charge 0) must all send nothing (no
        // 80t/60t ActorEvent 28 spam).
        let pos = (0.5, 64.0, 0.5);
        for (prev, next) in [(0, 0), (1, 2), (40, 41),
                             (79, 0), (59, 0), (0, 2),
                             (-1, 1)] {
            assert!(emit::guardian_attack_edge(
                prev, next, 7, pos, 0).is_none(),
                "{prev} -> {next} must not beam-start");
        }
        // Invalid actor inputs still rejected on the
        // one real edge.
        assert!(emit::guardian_attack_edge(
            0, 1, 0, pos, 0).is_none());
        assert!(emit::guardian_attack_edge(
            0, 1, 7, pos, 3).is_none());
        let call = emit::guardian_attack_edge(
            0, 1, 7, pos, 0).unwrap();
        assert_eq!(call.trigger(),
                   CueTrigger::GuardianAttack);
        assert_eq!(call.site().unwrap().trigger,
                   "GuardianAttack");
        assert!(call.site().unwrap().api
                    .contains("guardian_attack_edge"));
        // Cue is exactly one ActorEvent 28 catalogued
        // to the Partial row.
        let cues = call.cues();
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].packet[0] as u64,
                   packet::ACTOR_EVENT);
        assert_eq!(cues[0].catalog,
                   "guardian beam/attack");
        // Blocker pins the absent hop, stale enc(37)
        // claims are gone from the row/site, trigger
        // stays owed, counts held.
        assert_eq!(GUARDIAN_ATTACK_EMIT_BLOCKER.len(),
                   6);
        assert!(GUARDIAN_ATTACK_EMIT_BLOCKER[0]
                    .contains("MobMetadataDirty"));
        assert!(GUARDIAN_ATTACK_EMIT_BLOCKER[1]
                    .contains("guardian_attack_edge"));
        assert!(GUARDIAN_ATTACK_EMIT_BLOCKER[2]
                    .contains("Do NOT clear e.target"));
        assert!(server_ready_emit_site("GuardianAttack")
                    .is_some());
        assert!(!WIRED_CUE_TRIGGERS
                    .contains(&"GuardianAttack"));
        assert_eq!(emit_class("GuardianAttack"),
                   Some(EmitClass::ServerReadyOwed));
        let row = catalog_lookup("guardian beam/attack")
            .unwrap();
        assert_eq!(row.status, Status::Partial);
        assert!(row.note
                    .contains("GUARDIAN_ATTACK_EMIT_BLOCKER"));
        assert!(!row.note.contains("enc(37)"));
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(count_by_status(Status::ClientDriven),
                   4);
        assert_eq!(CATALOG.len(), 97);
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
    }

    #[test]
    fn warden_sonic_boom_blocker_documented_not_wired() {
        // BH lane 2026-12-16, written NOT run (no-cargo
        // lane): WardenSonicBoom is blocked on charge
        // state + key-92 warden arm + forwarding hop
        // (WARDEN_SONIC_BOOM_EMIT_BLOCKER), NOT wired
        // from here. In-file fix pinned: the cue
        // carries the target eye and forms the beam
        // line, so replacing BOTH entities emits
        // cannot regress it to one point particle.
        let pos = (0.5, 64.0, 0.5);
        let eye = (10.5, 65.62, 0.5);
        // Degenerate / non-finite target: no call.
        assert!(emit::warden_sonic_boom(
            7, pos, (0.5, 65.6, 0.5), 0).is_none());
        // Regression: an eye a fraction of a
        // milliblock off the chest rounds onto the
        // chest in millis; the constructor must
        // refuse like the planner, not return Some
        // for a call whose cues() plan empty. One
        // milliblock past it still forms cues.
        assert!(emit::warden_sonic_boom(
            7, pos, (0.5004, 65.6004, 0.5004), 0)
            .is_none());
        assert!(!emit::warden_sonic_boom(
            7, pos, (0.501, 65.6, 0.5), 0)
            .unwrap().cues().is_empty());
        assert!(emit::warden_sonic_boom(
            7, pos, (f32::NAN, 65.62, 0.5), 0).is_none());
        assert!(emit::warden_sonic_boom(
            0, pos, eye, 0).is_none());
        let call = emit::warden_sonic_boom(7, pos, eye, 0)
            .unwrap();
        assert_eq!(call.trigger(),
                   CueTrigger::WardenSonicBoom {
                       target_eye_millis:
                           (10500, 65620, 500) });
        assert_eq!(call.site().unwrap().trigger,
                   "WardenSonicBoom");
        assert!(call.site().unwrap().api
                    .contains("target_eye"));
        assert!(call.site().unwrap().replace
                    .contains("BOTH"));
        // Sound + 16 beam particles for len ~10
        // (steps 17, points 1..17), all catalogued
        // to the Partial row; far target caps at
        // steps 39 = 38 particles + sound, exactly
        // the warden_sonic_particles cap.
        let cues = call.cues();
        assert_eq!(cues.len(), 17);
        assert!(cues.iter().all(
            |c| c.catalog == "warden sonic boom"));
        let far = emit::warden_sonic_boom(
            7, pos, (100.5, 65.62, 0.5), 0).unwrap();
        assert_eq!(far.cues().len(), 39);
        // Hand-built degenerate trigger plans nothing.
        assert!(plan_cues(
            CueTrigger::WardenSonicBoom {
                target_eye_millis: (500, 65600, 500) },
            7, pos).is_empty());
        // Blocker pins the absent build, trigger
        // stays owed, row Partial, counts held.
        assert_eq!(WARDEN_SONIC_BOOM_EMIT_BLOCKER.len(),
                   6);
        assert!(WARDEN_SONIC_BOOM_EMIT_BLOCKER[0]
                    .contains("60t sonic charge"));
        assert!(WARDEN_SONIC_BOOM_EMIT_BLOCKER[1]
                    .contains("107 - 64"));
        assert!(WARDEN_SONIC_BOOM_EMIT_BLOCKER[2]
                    .contains("replacing BOTH"));
        assert!(server_ready_emit_site("WardenSonicBoom")
                    .is_some());
        assert!(!WIRED_CUE_TRIGGERS
                    .contains(&"WardenSonicBoom"));
        assert_eq!(emit_class("WardenSonicBoom"),
                   Some(EmitClass::ServerReadyOwed));
        let row = catalog_lookup("warden sonic boom")
            .unwrap();
        assert_eq!(row.status, Status::Partial);
        assert!(row.note.contains(
            "WARDEN_SONIC_BOOM_EMIT_BLOCKER"));
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(count_by_status(Status::ClientDriven),
                   4);
        assert_eq!(CATALOG.len(), 97);
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
    }

    #[test]
    fn tame_attempt_guard_documented_not_wired() {
        // BH lane 2026-12-16, written NOT run (no-cargo
        // lane): Tame is blocked on the two entities
        // attempt sites pushing ActorEvent 7/6
        // directly (TAME_EMIT_BLOCKER), NOT wired
        // from here and never via a 21 intercept.
        // Only an untamed adult attempt forms a call:
        // already-tamed feed-to-heal and baby (the
        // mob_passive try_tame Pass rule) send
        // nothing, either outcome.
        let pos = (0.5, 64.0, 0.5);
        for success in [true, false] {
            assert!(emit::tame_attempt(
                true, false, success, 7, pos, 0).is_none());
            assert!(emit::tame_attempt(
                false, true, success, 7, pos, 0).is_none());
            assert!(emit::tame_attempt(
                true, true, success, 7, pos, 0).is_none());
        }
        // Invalid actor inputs still rejected on a
        // real attempt.
        assert!(emit::tame_attempt(
            false, false, true, 0, pos, 0).is_none());
        assert!(emit::tame_attempt(
            false, false, true, 7, pos, 3).is_none());
        // Wire bytes: ActorEvent packet, runtime 7,
        // event 7 success / 6 fail, data 0 -- never
        // the WRONG love event 21 either site sends
        // today.
        for (success, event) in [(true, 7u8), (false, 6)] {
            let call = emit::tame_attempt(
                false, false, success, 7, pos, 0).unwrap();
            assert_eq!(call.trigger(),
                       CueTrigger::Tame { success });
            assert_eq!(call.site().unwrap().trigger,
                       "Tame");
            let cues = call.cues();
            assert_eq!(cues.len(), 1);
            assert_eq!(cues[0].catalog,
                       "tame hearts/smoke");
            assert_eq!(cues[0].audience,
                       Audience::SeersAndSelf);
            assert_eq!(cues[0].packet,
                       vec![packet::ACTOR_EVENT as u8,
                            7, event, 0]);
        }
        let site = server_ready_emit_site("Tame")
            .unwrap();
        assert!(site.api.contains("tame_attempt"));
        assert!(site.guard.contains("was_tamed=false"));
        assert!(site.replace.contains("BOTH"));
        assert!(site.replace
                    .contains("never intercept"));
        // Blocker pins both sites + the 21 trap, row
        // stays Partial, trigger stays owed, counts
        // and partition held.
        assert_eq!(TAME_EMIT_BLOCKER.len(), 6);
        assert!(TAME_EMIT_BLOCKER[0]
                    .contains("wolf/cat/parrot"));
        assert!(TAME_EMIT_BLOCKER[1]
                    .contains("horse-family"));
        assert!(TAME_EMIT_BLOCKER[2]
                    .contains("Do NOT intercept"));
        assert!(TAME_EMIT_BLOCKER[5]
                    .contains("Do NOT add"));
        assert!(!WIRED_CUE_TRIGGERS.contains(&"Tame"));
        assert_eq!(emit_class("Tame"),
                   Some(EmitClass::ServerReadyOwed));
        let row = catalog_lookup("tame hearts/smoke")
            .unwrap();
        assert_eq!(row.status, Status::Partial);
        assert!(row.note
                    .contains("TAME_EMIT_BLOCKER"));
        assert!(row.note.contains("never emitted"));
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(count_by_status(Status::ClientDriven),
                   4);
        assert_eq!(CATALOG.len(), 97);
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
    }

    #[test]
    fn potion_splash_aux_domain_documented_not_wired() {
        // BH lane 2026-12-16, written NOT run (no-cargo
        // lane): PotionSplash is blocked on carrying
        // the thrown aux to both land arms + a
        // LevelEvent channel (POTION_SPLASH_EMIT_
        // BLOCKER), NOT wired from here. Aux domain
        // is the real potion_type table 0..=46:
        // water and infested form, 47 / negative /
        // huge never do, planner and constructor
        // alike.
        let pos = (0.5, 64.0, 0.5);
        assert_eq!(POTION_AUX_MAX, 46);
        for aux in [0, 15, 16, 37, 46] {
            let call = emit::potion_splash(aux, pos, 1)
                .unwrap();
            assert_eq!(call.trigger(),
                       CueTrigger::PotionSplash { aux });
            assert_eq!(call.site().unwrap().trigger,
                       "PotionSplash");
            let cues = call.cues();
            assert_eq!(cues.len(), 1);
            assert_eq!(cues[0].catalog,
                       "potion splash burst");
            assert_eq!(cues[0].audience,
                       Audience::Nearby);
            assert_eq!(cues[0].packet,
                       level_event_packet(2002, pos, aux));
        }
        for aux in [-1, 47, i32::MAX as i64] {
            assert!(emit::potion_splash(aux, pos, 0)
                        .is_none(), "{aux}");
            assert!(plan_cues(
                CueTrigger::PotionSplash { aux }, 0, pos)
                .is_empty(), "{aux}");
        }
        // Invalid pos/dim still rejected on a real aux.
        assert!(emit::potion_splash(
            14, (f32::NAN, 64.0, 0.5), 0).is_none());
        assert!(emit::potion_splash(14, pos, 3).is_none());
        let site = server_ready_emit_site("PotionSplash")
            .unwrap();
        assert!(site.guard.contains("BOTH"));
        assert!(site.guard.contains("never derive"));
        assert!(site.replace.contains("BOTH land"));
        // Blocker pins aux-carry + both arms + the
        // basic_smoke intercept trap; row stays
        // Partial, trigger stays owed, counts held.
        assert_eq!(POTION_SPLASH_EMIT_BLOCKER.len(), 6);
        assert!(POTION_SPLASH_EMIT_BLOCKER[0]
                    .contains("potion_aux"));
        assert!(POTION_SPLASH_EMIT_BLOCKER[1]
                    .contains("BOTH entities land arms"));
        assert!(POTION_SPLASH_EMIT_BLOCKER[2]
                    .contains("Do NOT intercept"));
        assert!(POTION_SPLASH_EMIT_BLOCKER[5]
                    .contains("phone pass"));
        assert!(!WIRED_CUE_TRIGGERS
                    .contains(&"PotionSplash"));
        assert_eq!(emit_class("PotionSplash"),
                   Some(EmitClass::ServerReadyOwed));
        let row = catalog_lookup("potion splash burst")
            .unwrap();
        assert_eq!(row.status, Status::Partial);
        assert!(row.note
                    .contains("POTION_SPLASH_EMIT_BLOCKER"));
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(count_by_status(Status::ClientDriven),
                   4);
        assert_eq!(CATALOG.len(), 97);
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
    }

    #[test]
    fn firework_blast_edge_landed_wired() {
        // BH lane 2026-12-18, written NOT run (no-cargo
        // lane): FireworkBlast LANDED server-side
        // (entities EntityEvent::FireworkBlast +
        // attached-rocket arm, both send_cues); the
        // edge constructor is site-None reference.
        // Only the lifetime crossing forms a call:
        // before, after, no-lifetime and despawn/hit
        // shapes never do.
        let pos = (0.5, 64.0, 0.5);
        let call = emit::firework_blast_edge(
            9, 10, 10, 7, pos, 0).unwrap();
        assert_eq!(call.trigger(),
                   CueTrigger::FireworkBlast);
        assert!(call.site().is_none());
        let cues = call.cues();
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].catalog,
                   "firework launch/blast");
        assert_eq!(cues[0].audience,
                   Audience::SeersAndSelf);
        assert_eq!(cues[0].packet[0] as u64,
                   packet::ACTOR_EVENT);
        assert_eq!(cues[1].audience, Audience::Nearby);
        // Overshoot crossing still forms exactly once.
        assert!(emit::firework_blast_edge(
            9, 25, 10, 7, pos, 0).is_some());
        // Before lifetime, already past it, and the
        // no-lifetime generic-despawn shape: nothing.
        for (prev, life, lifetime) in [
            (0, 9, 10), (10, 11, 10), (25, 26, 10),
            (1200, 1201, 0), (0, 0, 0), (9, 10, -1),
        ] {
            assert!(emit::firework_blast_edge(
                prev, life, lifetime, 7, pos, 0)
                .is_none(), "{prev} {life} {lifetime}");
        }
        // Invalid runtime/pos/dim still rejected on a
        // real crossing.
        assert!(emit::firework_blast_edge(
            9, 10, 10, 0, pos, 0).is_none());
        assert!(emit::firework_blast_edge(
            9, 10, 10, 7, (f32::NAN, 64.0, 0.5), 0)
            .is_none());
        assert!(emit::firework_blast_edge(
            9, 10, 10, 7, pos, 3).is_none());
        assert!(server_ready_emit_site("FireworkBlast")
                    .is_none());
        // Landed checklist pins the expiry edge +
        // send_cues forward + seen_mobs trap; row
        // stays Partial until phone pass, trigger is
        // wired, counts held.
        assert_eq!(FIREWORK_BLAST_EMIT_BLOCKER.len(), 6);
        assert!(FIREWORK_BLAST_EMIT_BLOCKER[1]
                    .contains("EntityEvent::FireworkBlast"));
        assert!(FIREWORK_BLAST_EMIT_BLOCKER[2]
                    .contains("seen_mobs"));
        assert!(FIREWORK_BLAST_EMIT_BLOCKER[5]
                    .contains("phone pass"));
        assert!(WIRED_CUE_TRIGGERS
                    .contains(&"FireworkBlast"));
        assert_eq!(emit_class("FireworkBlast"),
                   Some(EmitClass::SendCuesWired));
        // WaterSplash left send_cues for the direct
        // Velors splash broadcast: bypass, not wired.
        assert!(!WIRED_CUE_TRIGGERS
                    .contains(&"WaterSplash"));
        assert_eq!(emit_class("WaterSplash"),
                   Some(EmitClass::DirectPacketBypass));
        let row = catalog_lookup("firework launch/blast")
            .unwrap();
        assert_eq!(row.status, Status::Partial);
        assert!(row.note
                    .contains("FIREWORK_BLAST_EMIT_BLOCKER"));
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(count_by_status(Status::ClientDriven),
                   4);
        assert_eq!(CATALOG.len(), 97);
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
    }

    #[test]
    fn emit_catalog_partition_is_honest() {
        // BH lane 2026-12-16, written NOT run (no-cargo
        // lane): 73 CueTrigger variants partition into
        // 40 send_cues-wired + 6 server-ready owed +
        // 27 planner-only, pairwise disjoint, and no
        // CATALOG row flips on planner strength.
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
        let (wired, ready, planner) = emit_catalog_counts();
        assert_eq!(wired + ready + planner, 73);
        let mut seen: Vec<&str> = Vec::new();
        for name in WIRED_CUE_TRIGGERS {
            assert!(!seen.contains(name), "dup {name}");
            seen.push(name);
            assert_eq!(emit_class(name),
                       Some(EmitClass::SendCuesWired));
        }
        for site in SERVER_READY_EMIT_SITES {
            assert!(!seen.contains(&site.trigger),
                    "overlap {}", site.trigger);
            seen.push(site.trigger);
            assert_eq!(emit_class(site.trigger),
                       Some(EmitClass::ServerReadyOwed));
        }
        let mut class_counts = [0usize; 6];
        for (name, class, note) in PLANNER_ONLY_TRIGGERS {
            assert!(!seen.contains(name), "overlap {name}");
            seen.push(name);
            assert!(!note.is_empty(), "{name}");
            assert_eq!(emit_class(name), Some(*class));
            assert_ne!(*class, EmitClass::SendCuesWired);
            assert_ne!(*class, EmitClass::ServerReadyOwed);
            class_counts[match class {
                EmitClass::DirectPacketBypass => 0,
                EmitClass::SupersededPlanner => 1,
                EmitClass::EventWiringOwed => 2,
                EmitClass::PoseOnlyZeroCue => 3,
                EmitClass::FallbackOnly => 4,
                EmitClass::ClientDrivenPlanner => 5,
                _ => unreachable!("{name}"),
            }] += 1;
        }
        assert_eq!(seen.len(), 73);
        // 10 bypass + 5 superseded + 9 event-owed +
        // 1 pose + 1 fallback + 1 client (action-owed
        // class deleted: all three landed 2026-12-16).
        assert_eq!(class_counts, [10, 5, 9, 1, 1, 1]);
        assert_eq!(emit_class("NoSuchTrigger"), None);
        // Bypass is real sending, not send_cues wiring:
        // bonemeal row Wired, trigger not in wired list.
        assert_eq!(emit_class("Bonemeal"),
                   Some(EmitClass::DirectPacketBypass));
        assert!(!WIRED_CUE_TRIGGERS.contains(&"Bonemeal"));
        assert_eq!(catalog_lookup("bonemeal sparkle")
                       .unwrap().status, Status::Wired);
        // Owed stays owed; counts unchanged.
        assert_eq!(emit_class("SquidInk"),
                   Some(EmitClass::ServerReadyOwed));
        assert_eq!(emit_class("GoatHornVariant"),
                   Some(EmitClass::SendCuesWired));
        assert_eq!(emit_class("ShieldBlocked"),
                   Some(EmitClass::SendCuesWired));
        assert_eq!(emit_class("MilkComplete"),
                   Some(EmitClass::SendCuesWired));
        // Air swing landed via swing_arm, not send_cues.
        assert_eq!(emit_class("PlayerSwing"),
                   Some(EmitClass::DirectPacketBypass));
        assert!(!WIRED_CUE_TRIGGERS
                    .contains(&"PlayerSwing"));
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(count_by_status(Status::ClientDriven),
                   4);
        assert_eq!(CATALOG.len(), 97);
    }

    #[test]
    fn bh0520_swing_hurt_eat_states() {
        let pos = (0.5, 64.0, 0.5);
        // PlayerSwing: one Animate 1, seers-not-self, no
        // rowing float (packet = id + action + runtime).
        let cues = plan_cues(CueTrigger::PlayerSwing, 7, pos);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].audience, Audience::SeersNotSelf);
        assert_eq!(cues[0].packet,
                   animate_packet(7, animate_action::SWING_ARM,
                                  0.0));
        assert_eq!(cue_trigger_name(CueTrigger::PlayerSwing),
                   "PlayerSwing");
        assert!(!WIRED_CUE_TRIGGERS.contains(&"PlayerSwing"));
        assert_eq!(emit_class("PlayerSwing"),
                   Some(EmitClass::DirectPacketBypass));
        // SwingGate: echo suppressed near a server swing,
        // due for a bare air swing, mining 5t cadence safe.
        let mut gate = SwingGate::default();
        assert!(gate.client_echo_due(100));
        gate.note_server_swing(100);
        assert!(!gate.client_echo_due(100));
        assert!(!gate.client_echo_due(102));
        assert!(gate.client_echo_due(103));
        assert!(gate.client_echo_due(105));
        // HurtAnim mirrors Velors living_hurt rules.
        assert_eq!(hurt_anim(true, 0.0, 4.0, false),
                   HurtAnim::HurtFlash);
        assert_eq!(hurt_anim(false, 0.0, 4.0, false),
                   HurtAnim::None);
        assert_eq!(hurt_anim(true, 4.0, 0.0, false),
                   HurtAnim::ShieldBlocked);
        assert_eq!(hurt_anim(true, 2.0, 2.0, false),
                   HurtAnim::HurtFlash);
        assert_eq!(hurt_anim(true, 0.0, 4.0, true),
                   HurtAnim::None);
        assert_eq!(hurt_anim(true, 0.0, 0.0, false),
                   HurtAnim::None);
        // MilkComplete: completion self-only, 78 seers+self,
        // burp nearby, tagged Drink/Item; catalogued rows.
        let cues = plan_cues(
            CueTrigger::MilkComplete {
                item_network_id: 42, use_method: 0 }, 7, pos);
        assert_eq!(cues.len(), 3);
        assert_eq!(cues[0].audience, Audience::SelfOnly);
        assert_eq!(cues[1].packet,
                   actor_event_packet(7, actor_event::DRINK_MILK,
                                      0));
        assert_eq!(cues[1].audience, Audience::SeersAndSelf);
        assert!(cues.iter().all(|c|
            c.use_kind == UseKind::Drink
            && catalog_lookup(c.catalog).is_some()));
        assert!(WIRED_CUE_TRIGGERS.contains(&"MilkComplete"));
        // Eat tick cadence from start, not global phase.
        assert!(!use_tick_due(10, 10, 42));
        assert!(!use_tick_due(10, 13, 42));
        assert!(use_tick_due(10, 14, 42));
        assert!(use_tick_due(10, 38, 42));
        assert!(!use_tick_due(10, 42, 42));
        assert_eq!(ACTION_ANIM_WIRING.len(), 5);
        // No row flipped on planner strength.
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
    }

    #[test]
    fn landed_action_constructors_site_none_wired() {
        // BH lane 2026-12-16, written NOT run (no-cargo
        // lane): shield_blocked + milk_complete landed
        // server-side (emit:: -> send_cues), so like
        // goat_horn_variant they carry no ready-site row,
        // keep the required addr, plan catalogued cues,
        // and classify SendCuesWired — while their
        // CATALOG rows stay Partial until phone verify.
        // player_swing constructor deleted: air swing
        // relays through swing_arm (DirectPacketBypass),
        // a typed emit would only invite double-swing.
        let pos = (0.5, 64.0, 0.5);
        let calls = [
            emit::shield_blocked(7, pos, 0, addr())
                .unwrap(),
            emit::milk_complete(42, 0, 7, pos, 0, addr())
                .unwrap(),
        ];
        for call in &calls {
            let name = cue_trigger_name(call.trigger());
            assert_eq!(call.site(), None, "{name}");
            assert!(server_ready_emit_site(name).is_none());
            assert!(event_ready_emit_site(name).is_none());
            assert!(conditional_ready_emit_site(name)
                        .is_none());
            assert_eq!(call.self_addr(), Some(addr()));
            assert!(WIRED_CUE_TRIGGERS.contains(&name),
                    "{name} landed, must be wired-listed");
            assert_eq!(emit_class(name),
                       Some(EmitClass::SendCuesWired));
            let cues = call.cues();
            assert!(!cues.is_empty(), "{name}");
            for cue in &cues {
                assert!(catalog_lookup(cue.catalog)
                            .is_some(), "{}", cue.catalog);
                assert!(!cue.packet.is_empty());
            }
        }
        // Audiences the addr protects: shield reaches
        // seers+self (+ nearby sound), milk completion
        // is self-only (78 seers+self, burp nearby).
        assert!(calls[0].cues().iter().all(|c|
            c.audience == Audience::SeersAndSelf
            || c.audience == Audience::Nearby));
        assert_eq!(calls[1].cues().len(), 3);
        assert_eq!(calls[1].cues()[0].audience,
                   Audience::SelfOnly);
        assert_eq!(calls[1].cues()[1].audience,
                   Audience::SeersAndSelf);
        // Unformable inputs still rejected (no weakening
        // on landing).
        assert!(emit::shield_blocked(0, pos, 0, addr())
                    .is_none());
        assert!(emit::shield_blocked(
            7, (f32::NAN, 64.0, 0.5), 0, addr()).is_none());
        assert!(emit::milk_complete(42, 0, 7, pos, 3,
                                    addr()).is_none());
        // Partition + counts honest, no row flipped.
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(catalog_lookup("shield blocks hit")
                       .unwrap().status, Status::Partial);
        assert_eq!(catalog_lookup("drink potion/milk/honey")
                       .unwrap().status, Status::Partial);
        // All five ACTION_ANIM_WIRING items landed;
        // checklist kept for phone verify.
        assert_eq!(ACTION_ANIM_WIRING.len(), 5);
        assert!(ACTION_ANIM_WIRING.iter()
                    .all(|item| item.contains("LANDED")));
    }

    #[test]
    fn event_ready_nine_constructors_match_sites() {
        // BH lane 2026-12-16, written NOT run (no-cargo
        // lane): the 9 EventWiringOwed constructors
        // carry their EVENT_READY_EMIT_SITES row, plan
        // catalogued cues, need no addr (SeersAndSelf /
        // Nearby), and stay planner-only (not wired,
        // rows unflipped, partition unchanged).
        let pos = (0.5, 64.0, 0.5);
        let calls = [
            emit::arrow_shake_edge(0, 1, 7, pos, 0)
                .unwrap(),
            emit::death_smoke_edge(19, 20, false, 7, pos, 0)
                .unwrap(),
            emit::dragon_death(7, pos, 0).unwrap(),
            emit::fishing_bubble_edge(
                39, 40, Some(100), true, 7, pos, 0)
                .unwrap(),
            emit::fishing_tease_edge(
                79, 80, Some(100), true, 7, pos, 0)
                .unwrap(),
            emit::fishing_bite_edge(
                99, 100, Some(100), true, 7, pos, 0)
                .unwrap(),
            emit::golem_flower_edge(false, true, 7, pos, 0)
                .unwrap(),
            emit::silverfish_spawn(7, pos, 0).unwrap(),
            emit::wolf_shake_edge(false, true, 7, pos, 0)
                .unwrap(),
        ];
        assert_eq!(calls.len(),
                   EVENT_READY_EMIT_SITES.len());
        for (call, site) in calls.iter()
            .zip(EVENT_READY_EMIT_SITES.iter()) {
            assert_eq!(cue_trigger_name(call.trigger()),
                       site.trigger);
            assert_eq!(call.site(), Some(site));
            assert_eq!(event_ready_emit_site(site.trigger),
                       Some(site));
            assert!(server_ready_emit_site(site.trigger)
                        .is_none());
            assert_eq!(call.self_addr(), None);
            assert!(!WIRED_CUE_TRIGGERS
                        .contains(&site.trigger),
                    "{} already wired", site.trigger);
            assert_eq!(emit_class(site.trigger),
                       Some(EmitClass::EventWiringOwed));
            assert!(site.api.starts_with("emit::"));
            assert!(!site.guard.is_empty()
                    && !site.replace.is_empty());
            assert!(catalog_lookup(site.catalog).is_some(),
                    "{} row {}", site.trigger,
                    site.catalog);
            let cues = call.cues();
            assert_eq!(cues.len(), 1, "{}", site.trigger);
            assert_eq!(cues[0].catalog, site.catalog);
            assert!(!cues[0].packet.is_empty());
        }
        // Dragon sequence is Nearby; the rest reach
        // seers + self (no addr needed either way).
        assert_eq!(calls[2].cues()[0].audience,
                   Audience::Nearby);
        for (i, call) in calls.iter().enumerate() {
            if i != 2 {
                assert_eq!(call.cues()[0].audience,
                           Audience::SeersAndSelf,
                           "call {i}");
            }
        }
        // ArrowShake edge guard: lodged is a level,
        // only a count increase shakes -- equal,
        // decay, and removal cleanup never do; a
        // second lodged arrow shakes once more.
        for (prev, lodged) in [(0, 0), (1, 1), (2, 1),
                               (1, 0)] {
            assert!(emit::arrow_shake_edge(
                prev, lodged, 7, pos, 0).is_none(),
                "arrow {prev}->{lodged}");
        }
        assert_eq!(
            emit::arrow_shake_edge(1, 2, 7, pos, 0)
                .unwrap().trigger(),
            CueTrigger::ArrowShake);
        assert_eq!(ARROW_SHAKE_EMIT_BLOCKER.len(), 6);
        assert!(ARROW_SHAKE_EMIT_BLOCKER[3]
            .contains("broadcast_to_seers"));
        assert!(event_ready_emit_site("ArrowShake")
            .unwrap().api
            .contains("arrow_shake_edge"));
        // DeathSmoke edge guard: only the non-instant
        // corpse-expiry crossing poofs -- early,
        // already-expired, and instant crystal/
        // despawn removals never do.
        for (prev, now, instant) in
            [(0, 19, false), (19, 19, false),
             (20, 21, false), (0, 20, true),
             (19, 20, true)] {
            assert!(emit::death_smoke_edge(
                prev, now, instant, 7, pos, 0).is_none(),
                "death {prev}->{now} instant={instant}");
        }
        assert_eq!(
            emit::death_smoke_edge(18, 25, false, 7, pos, 0)
                .unwrap().trigger(),
            CueTrigger::DeathSmoke);
        assert_eq!(DEATH_SMOKE_EMIT_BLOCKER.len(), 6);
        assert!(DEATH_SMOKE_EMIT_BLOCKER[0]
            .contains("seen_mobs"));
        assert!(event_ready_emit_site("DeathSmoke")
            .unwrap().api
            .contains("death_smoke_edge"));
        // Edge constructors: no flip, no call; the
        // reverse flip carries the stop/withdraw half.
        assert!(emit::golem_flower_edge(
            true, true, 7, pos, 0).is_none());
        assert!(emit::wolf_shake_edge(
            false, false, 7, pos, 0).is_none());
        assert_eq!(
            emit::golem_flower_edge(true, false, 7, pos, 0)
                .unwrap().trigger(),
            CueTrigger::GolemFlower { offer: false });
        assert_eq!(
            emit::wolf_shake_edge(true, false, 7, pos, 0)
                .unwrap().trigger(),
            CueTrigger::WolfShake { stop: true });
        // FishingBite edge guard: the never-cleared
        // catch_tick level must not re-bite, and a
        // dry/unset/early hook never bites.
        assert!(emit::fishing_bite_edge(
            100, 101, Some(100), true, 7, pos, 0)
            .is_none());
        assert!(emit::fishing_bite_edge(
            98, 99, Some(100), true, 7, pos, 0)
            .is_none());
        assert!(emit::fishing_bite_edge(
            99, 100, None, true, 7, pos, 0).is_none());
        assert!(emit::fishing_bite_edge(
            99, 100, Some(100), false, 7, pos, 0)
            .is_none());
        assert_eq!(
            emit::fishing_bite_edge(
                99, 105, Some(100), true, 7, pos, 0)
                .unwrap().trigger(),
            CueTrigger::FishingBite);
        assert_eq!(FISHING_BITE_EMIT_BLOCKER.len(), 6);
        assert!(FISHING_BITE_EMIT_BLOCKER[1]
            .contains("broadcast_to_seers"));
        assert!(event_ready_emit_site("FishingBite")
            .unwrap().api
            .contains("fishing_bite_edge"));
        // FishingBubble/Tease phase edges (catch 100:
        // bubble [40, 80), tease [80, 100)): inside a
        // window is a level, not an edge -- no spam;
        // dry/unset hooks never approach.
        for (prev, tick) in [(40, 41), (79, 80),
                             (99, 100), (100, 101)] {
            assert!(emit::fishing_bubble_edge(
                prev, tick, Some(100), true, 7, pos, 0)
                .is_none(), "bubble {prev}->{tick}");
        }
        for (prev, tick) in [(39, 40), (80, 81),
                             (99, 100), (100, 101)] {
            assert!(emit::fishing_tease_edge(
                prev, tick, Some(100), true, 7, pos, 0)
                .is_none(), "tease {prev}->{tick}");
        }
        assert!(emit::fishing_bubble_edge(
            39, 40, None, true, 7, pos, 0).is_none());
        assert!(emit::fishing_tease_edge(
            79, 80, Some(100), false, 7, pos, 0)
            .is_none());
        // A jump over the bubble window fires tease
        // only; a jump past catch_tick fires neither
        // approach cue (bite edge owns that tick).
        assert!(emit::fishing_bubble_edge(
            0, 85, Some(100), true, 7, pos, 0)
            .is_none());
        assert_eq!(
            emit::fishing_tease_edge(
                0, 85, Some(100), true, 7, pos, 0)
                .unwrap().trigger(),
            CueTrigger::FishingTease);
        assert!(emit::fishing_bubble_edge(
            0, 100, Some(100), true, 7, pos, 0)
            .is_none());
        assert!(emit::fishing_tease_edge(
            0, 100, Some(100), true, 7, pos, 0)
            .is_none());
        // Lead constants stay ordered inside the
        // 100..600 wait; a catch_tick already inside
        // a window when first observed refuses
        // instead of firing at cast.
        assert!(duration::FISH_TEASE_LEAD
                < duration::FISH_BUBBLE_LEAD);
        assert!(duration::FISH_BUBBLE_LEAD < 100);
        assert!(emit::fishing_bubble_edge(
            0, 1, Some(30), true, 7, pos, 0).is_none());
        assert_eq!(FISHING_APPROACH_EMIT_BLOCKER.len(), 6);
        assert!(FISHING_APPROACH_EMIT_BLOCKER[1]
            .contains("broadcast_to_seers"));
        assert!(event_ready_emit_site("FishingBubble")
            .unwrap().api
            .contains("fishing_bubble_edge"));
        assert!(event_ready_emit_site("FishingTease")
            .unwrap().api
            .contains("fishing_tease_edge"));
        assert_eq!(
            catalog_lookup("fishing bobber bubbles")
                .unwrap().status,
            Status::Missing);
        // Unformable inputs rejected like the 9 + 3.
        assert!(emit::arrow_shake_edge(
            0, 1, 0, pos, 0).is_none());
        assert!(emit::arrow_shake_edge(
            0, 1, 7, pos, 3).is_none());
        assert!(emit::fishing_bite_edge(
            99, 100, Some(100), true, 7,
            (f32::INFINITY, 64.0, 0.5), 0).is_none());
        assert!(emit::fishing_bubble_edge(
            39, 40, Some(100), true, 0, pos, 0)
            .is_none());
        assert!(emit::fishing_tease_edge(
            79, 80, Some(100), true, 7, pos, 3)
            .is_none());
        assert!(emit::dragon_death(7, pos, 3).is_none());
        assert!(emit::wolf_shake_edge(
            false, true, -1, pos, 0).is_none());
        // Partition + counts unchanged, no row flipped:
        // DeathSmoke's row was already Wired (ActorEvent
        // 3), the other eight rows stay Missing.
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(catalog_lookup("mob death fall-over")
                       .unwrap().status, Status::Wired);
        assert_eq!(catalog_lookup("arrow shake in mob")
                       .unwrap().status, Status::Missing);
    }

    #[test]
    fn conditional_three_constructors_and_block_centre() {
        // BH lane 2026-12-16, written NOT run (no-cargo
        // lane): the 3 conditional constructors carry
        // their CONDITIONAL_READY_EMIT_SITES row, refuse
        // to form until the precondition holds, and
        // stay planner-only (not wired, rows unflipped,
        // partition unchanged). block_centre is the
        // velors_adapter form.
        let pos = (0.5, 64.0, 0.5);
        // Adapter swap: exact centres, incl. negative
        // and the |pos| >= 2^23 rounding improvement.
        assert_eq!(block_centre((0, 64, -1)),
                   (0.5, 64.5, -0.5));
        assert_eq!(block_centre((1, 64, -2)),
                   (1.5, 64.5, -1.5));
        assert_eq!(block_centre((16_777_217, 64, 0)).0,
                   16_777_218.0);
        let calls = [
            emit::piglin_admire_edge(false, true, 7, pos, 0)
                .unwrap(),
            emit::block_place_fallback(
                true, "dig.stone", (1, 64, -2), 0, addr())
                .unwrap(),
            emit::mob_jump(true, 0.42, 7, pos, 0).unwrap(),
        ];
        assert_eq!(calls.len(),
                   CONDITIONAL_READY_EMIT_SITES.len());
        for (call, site) in calls.iter()
            .zip(CONDITIONAL_READY_EMIT_SITES.iter()) {
            assert_eq!(cue_trigger_name(call.trigger()),
                       site.trigger);
            assert_eq!(call.site(), Some(site));
            assert_eq!(conditional_ready_emit_site(
                           site.trigger),
                       Some(site));
            assert!(server_ready_emit_site(site.trigger)
                        .is_none());
            assert!(event_ready_emit_site(site.trigger)
                        .is_none());
            assert!(!WIRED_CUE_TRIGGERS
                        .contains(&site.trigger),
                    "{} already wired", site.trigger);
            assert!(site.api.starts_with("emit::"));
            assert!(!site.guard.is_empty()
                    && !site.replace.is_empty());
            assert!(catalog_lookup(site.catalog).is_some(),
                    "{} row {}", site.trigger,
                    site.catalog);
        }
        // Classes stay the honest singleton classes.
        assert_eq!(emit_class("PiglinAdmire"),
                   Some(EmitClass::PoseOnlyZeroCue));
        assert_eq!(emit_class("BlockPlace"),
                   Some(EmitClass::FallbackOnly));
        assert_eq!(emit_class("Jump"),
                   Some(EmitClass::ClientDrivenPlanner));
        // Piglin: zero cues by design, no addr; the
        // reverse flip forms too, no flip does not.
        assert!(calls[0].cues().is_empty());
        assert_eq!(calls[0].self_addr(), None);
        assert!(emit::piglin_admire_edge(
            true, false, 7, pos, 0).is_some());
        assert!(emit::piglin_admire_edge(
            true, true, 7, pos, 0).is_none());
        // BlockPlace: SeersNotSelf at block centre,
        // runtime 0, placer addr kept; unproven or
        // empty-sound forms refuse.
        assert_eq!(calls[1].runtime(), 0);
        assert_eq!(calls[1].pos(), (1.5, 64.5, -1.5));
        assert_eq!(calls[1].self_addr(), Some(addr()));
        assert_eq!(calls[1].cues().len(), 1);
        assert_eq!(calls[1].cues()[0].audience,
                   Audience::SeersNotSelf);
        assert!(emit::block_place_fallback(
            false, "dig.stone", (1, 64, -2), 0, addr())
            .is_none());
        assert!(emit::block_place_fallback(
            true, "", (1, 64, -2), 0, addr()).is_none());
        assert!(emit::block_place_fallback(
            true, "dig.stone", (1, 64, -2), 3, addr())
            .is_none());
        // Jump: mob + upward vy only; players and
        // ledge falls refuse.
        assert_eq!(calls[2].cues().len(), 1);
        assert_eq!(calls[2].cues()[0].catalog, "jump");
        assert!(emit::mob_jump(false, 0.42, 7, pos, 0)
                    .is_none());
        assert!(emit::mob_jump(true, 0.0, 7, pos, 0)
                    .is_none());
        assert!(emit::mob_jump(true, -0.5, 7, pos, 0)
                    .is_none());
        assert!(emit::mob_jump(true, f32::NAN, 7, pos, 0)
                    .is_none());
        // Unformable inputs rejected like the rest.
        assert!(emit::piglin_admire_edge(
            false, true, 0, pos, 0).is_none());
        assert!(emit::mob_jump(true, 0.42, 7, pos, 3)
                    .is_none());
        // Bypass/superseded stay constructor-less by
        // design and out of every ready table.
        for name in ["BlockDestroy", "Bonemeal", "Emote",
                     "LeverClick", "PlayerDeath",
                     "PlayerHurt", "PlayerSwing",
                     "SwimStart",
                     "TotemPop", "Burp", "DrinkTick",
                     "EatStart", "EatTick", "MilkDrink"] {
            assert!(conditional_ready_emit_site(name)
                        .is_none(), "{name}");
            assert!(server_ready_emit_site(name).is_none(),
                    "{name}");
            assert!(matches!(emit_class(name),
                Some(EmitClass::DirectPacketBypass)
                | Some(EmitClass::SupersededPlanner)),
                "{name}");
        }
        // Partition + counts unchanged, no row flipped.
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(count_by_status(Status::ClientDriven),
                   4);
        assert_eq!(catalog_lookup("piglin admire gold")
                       .unwrap().status, Status::Missing);
        assert_eq!(catalog_lookup("block place")
                       .unwrap().status, Status::Partial);
        assert_eq!(catalog_lookup("jump")
                       .unwrap().status,
                   Status::ClientDriven);
    }

    #[test]
    fn plan_cues_central_guard_and_payload_ranges() {
        // BH lane 2026-12-16, written NOT run (no-cargo
        // lane): direct send_cues callers bypass emit
        // validation, so plan_cues guards itself.
        let pos = (0.5, 64.0, 0.5);
        // Negative runtime / non-finite pos: nothing,
        // for actor and block cues alike.
        assert!(plan_cues(CueTrigger::PlayerSwing, -1, pos)
                    .is_empty());
        assert!(plan_cues(CueTrigger::Barrel { open: true },
                          0, (f32::NAN, 64.0, 0.5)).is_empty());
        assert!(plan_cues(CueTrigger::Teleport, 7,
                          (0.5, f32::INFINITY, 0.5))
                    .is_empty());
        // Runtime 0 block cue and normal actor cue
        // still plan (guard is not a weakening).
        assert_eq!(plan_cues(CueTrigger::Barrel {
            open: true }, 0, pos).len(), 1);
        assert_eq!(plan_cues(CueTrigger::PlayerSwing, 7, pos)
                       .len(), 1);
        // Invalid payloads plan nothing, not a clamped
        // or empty-name cue.
        for level in [0, 4, -1] {
            assert!(plan_cues(CueTrigger::RiptideSpin {
                level }, 7, pos).is_empty(), "{level}");
        }
        assert_eq!(plan_cues(CueTrigger::RiptideSpin {
            level: 3 }, 7, pos).len(), 1);
        assert!(plan_cues(CueTrigger::PotionSplash {
            aux: -1 }, 0, pos).is_empty());
        assert_eq!(plan_cues(CueTrigger::PotionSplash {
            aux: 0 }, 0, pos).len(), 1);
        assert!(plan_cues(CueTrigger::Emote {
            emote_id: "", length_ticks: 40 }, 7, pos)
                    .is_empty());
        assert!(plan_cues(CueTrigger::BlockPlace {
            sound: "" }, 0, pos).is_empty());
        // Remaining clamped arms: out-of-range
        // pitch/disc/block/facing/direction plan
        // nothing; edge values still plan.
        for pitch in [-1, 25] {
            assert!(plan_cues(CueTrigger::NoteBlock {
                pitch, block_below: "minecraft:air" },
                0, pos).is_empty(), "{pitch}");
        }
        assert_eq!(plan_cues(CueTrigger::NoteBlock {
            pitch: 24, block_below: "minecraft:air" },
            0, pos).len(), 3);
        assert!(plan_cues(CueTrigger::Jukebox {
            disc_data: -1 }, 0, pos).is_empty());
        assert_eq!(plan_cues(CueTrigger::Jukebox {
            disc_data: 0 }, 0, pos).len(), 1);
        assert!(plan_cues(CueTrigger::BlockDestroy {
            block_runtime_id: -1 }, 0, pos).is_empty());
        assert_eq!(plan_cues(CueTrigger::BlockDestroy {
            block_runtime_id: 0 }, 0, pos).len(), 1);
        for facing in [-1, 6] {
            assert!(plan_cues(CueTrigger::Piston {
                extend: true, facing }, 0, pos)
                    .is_empty(), "{facing}");
            assert!(plan_cues(CueTrigger::BellRing {
                direction: facing }, 0, pos)
                    .is_empty(), "{facing}");
        }
        assert_eq!(plan_cues(CueTrigger::Piston {
            extend: true, facing: 5 }, 0, pos).len(), 2);
        assert_eq!(plan_cues(CueTrigger::BellRing {
            direction: 0 }, 0, pos).len(), 2);
        // Stage sound outside 0..=3 is None, never a
        // replayed loading-end.
        assert_eq!(crossbow_stage_sound(3, 4), None);
        assert_eq!(crossbow_stage_sound(0, 4), None);
        assert_eq!(crossbow_stage_sound(2, 3),
                   Some(sound_event::CROSSBOW_LOADING_END));
        // Actor-encoded cues at runtime 0 plan nothing
        // (entity 0 is a failed lookup, not an actor);
        // the same triggers at a real runtime plan.
        for trigger in [
            CueTrigger::PlayerSwing,
            CueTrigger::Crit { magic: false },
            CueTrigger::WakeUp,
            CueTrigger::ShieldBlocked,
            CueTrigger::LevelUp,
            CueTrigger::FallLand,
            CueTrigger::UseStart {
                kind: UseKind::Eat,
                crossbow_loaded: false },
            CueTrigger::MilkComplete {
                item_network_id: 42, use_method: 1 },
            CueTrigger::Emote {
                emote_id: "wave", length_ticks: 40 },
        ] {
            assert!(trigger_encodes_actor(trigger),
                    "{}", cue_trigger_name(trigger));
            assert!(plan_cues(trigger, 0, pos).is_empty(),
                    "{}", cue_trigger_name(trigger));
            assert!(!plan_cues(trigger, 7, pos).is_empty(),
                    "{}", cue_trigger_name(trigger));
        }
        // Positional cues encode no runtime: 0 stays
        // legal (block cues pass it by design, sounds
        // are correct at pos alone).
        for trigger in [
            CueTrigger::Barrel { open: true },
            CueTrigger::BowShoot,
            CueTrigger::Teleport,
            CueTrigger::WaterSplash,
            CueTrigger::UseStart {
                kind: UseKind::Spyglass,
                crossbow_loaded: false },
            CueTrigger::UseComplete {
                kind: UseKind::Eat,
                item_network_id: 42, use_method: 1 },
        ] {
            assert!(!trigger_encodes_actor(trigger),
                    "{}", cue_trigger_name(trigger));
            assert!(!plan_cues(trigger, 0, pos).is_empty(),
                    "{}", cue_trigger_name(trigger));
        }
        // Note instrument harmonized with redstone:
        // rows that used to fall through to harp.
        for (below, want) in [
            ("minecraft:carved_pumpkin", "note.didgeridoo"),
            ("minecraft:pumpkin", "note.didgeridoo"),
            ("minecraft:sea_lantern", "note.hat"),
            ("minecraft:beacon", "note.hat"),
            ("minecraft:white_concrete_powder",
             "note.snare"),
            ("minecraft:bedrock", "note.bd"),
            ("minecraft:deepslate", "note.bd"),
            ("minecraft:cobbled_deepslate", "note.bd"),
            // Pre-existing rows unchanged (order traps).
            ("minecraft:sandstone", "note.bd"),
            ("minecraft:red_sand", "note.snare"),
            ("minecraft:white_wool", "note.guitar"),
            ("minecraft:oak_log", "note.bassattack"),
            ("minecraft:gold_block", "note.bell"),
            ("minecraft:air", "note.harp"),
            // Bare-needle traps (redstone parity): the
            // stone/glass substrings inside these names
            // are not the stone/glass families, so they
            // stay harp; the real families and the
            // deepslate-ore basedrum row are unchanged.
            ("minecraft:redstone_block", "note.harp"),
            ("minecraft:redstone_lamp", "note.harp"),
            ("minecraft:spyglass", "note.harp"),
            ("minecraft:stone", "note.bd"),
            ("minecraft:deepslate_redstone_ore",
             "note.bd"),
            ("minecraft:glass", "note.hat"),
        ] {
            assert_eq!(note_instrument(below), want,
                       "{below}");
        }
        // Counts unchanged, no row flipped.
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
    }

    #[test]
    fn plan_cues_wire_representability_guards() {
        // BH lane 2026-12-16, written NOT run (no-cargo
        // lane): finite-but-unrepresentable inputs plan
        // nothing instead of a saturated/truncated cue.
        let pos = (0.5, 64.0, 0.5);
        // |component| >= 2^28 saturates the PlaySound
        // pos*8 / block-pos floor i32 casts.
        for bad in [
            (268_435_456.0, 64.0, 0.5),
            (-268_435_456.0, 64.0, 0.5),
            (0.5, 3.0e9, 0.5),
            (0.5, 64.0, -3.0e9),
        ] {
            assert!(plan_cues(CueTrigger::Barrel {
                open: true }, 0, bad).is_empty(), "{bad:?}");
            assert!(plan_cues(CueTrigger::PlayerSwing,
                              7, bad).is_empty(), "{bad:?}");
            assert!(emit::squid_ink(7, bad, 0).is_none(),
                    "{bad:?}");
        }
        // Just inside the limit (and at real world
        // scale) still plans: guard is not weakening.
        assert_eq!(plan_cues(CueTrigger::Barrel {
            open: true }, 0,
            (268_435_440.0, 64.0, 0.5)).len(), 1);
        assert_eq!(plan_cues(CueTrigger::Barrel {
            open: true }, 0,
            (30_000_000.0, 320.0, -30_000_000.0)).len(), 1);
        // LevelEvent data is varint32: disc/aux above
        // i32::MAX plan nothing, edge value plans.
        assert!(plan_cues(CueTrigger::Jukebox {
            disc_data: i32::MAX as i64 + 1 }, 0, pos)
                .is_empty());
        assert_eq!(plan_cues(CueTrigger::Jukebox {
            disc_data: i32::MAX as i64 }, 0, pos).len(), 1);
        // Potion aux domain is 0..=46 (POTION_AUX):
        // 47 and above is no potion, however well it
        // would travel as varint32 LevelEvent data.
        assert!(plan_cues(CueTrigger::PotionSplash {
            aux: POTION_AUX_MAX + 1 }, 0, pos).is_empty());
        assert!(plan_cues(CueTrigger::PotionSplash {
            aux: i32::MAX as i64 }, 0, pos).is_empty());
        assert_eq!(plan_cues(CueTrigger::PotionSplash {
            aux: POTION_AUX_MAX }, 0, pos).len(), 1);
        assert!(emit::potion_splash(
            POTION_AUX_MAX + 1, pos, 0).is_none());
        assert!(emit::potion_splash(0, pos, 0).is_some());
        // Empty block_below is not a harp block; the
        // live representative names still plan.
        assert!(plan_cues(CueTrigger::NoteBlock {
            pitch: 12, block_below: "" }, 0, pos)
                .is_empty());
        assert_eq!(plan_cues(CueTrigger::NoteBlock {
            pitch: 12, block_below: "minecraft:air" },
            0, pos).len(), 3);
        // Negative completion item id plans nothing
        // (planner and landed constructor alike); id
        // 0 (live unwrap_or fallback) still plans.
        assert!(plan_cues(CueTrigger::UseComplete {
            kind: UseKind::Eat, item_network_id: -1,
            use_method: 1 }, 7, pos).is_empty());
        assert_eq!(plan_cues(CueTrigger::UseComplete {
            kind: UseKind::Eat, item_network_id: 0,
            use_method: 1 }, 7, pos).len(), 2);
        assert!(plan_cues(CueTrigger::MilkComplete {
            item_network_id: -1, use_method: 1 },
            7, pos).is_empty());
        assert_eq!(plan_cues(CueTrigger::MilkComplete {
            item_network_id: 0, use_method: 1 },
            7, pos).len(), 3);
        let addr: std::net::SocketAddr =
            "127.0.0.1:19132".parse().unwrap();
        assert!(emit::milk_complete(-1, 1, 7, pos, 0, addr)
                    .is_none());
        assert!(emit::milk_complete(0, 1, 7, pos, 0, addr)
                    .is_some());
        // Counts unchanged, no row flipped.
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(count_by_status(Status::ClientDriven),
                   4);
        assert_eq!(CATALOG.len(), 97);
    }

    #[test]
    fn planner_guard_name_method_and_block_pos_cluster() {
        // BH lane 2026-12-16, written NOT run (no-cargo
        // lane): name payloads, use_method and the two
        // block-pos constructors get the same guards
        // the rest of the planner already had.
        let pos = (0.5, 64.0, 0.5);
        // Whitespace/control names plan nothing; real
        // dotted/namespaced/id forms still plan.
        for bad in ["", " ", "dig stone", "dig.stone\n",
                    "\twave"] {
            assert!(plan_cues(CueTrigger::BlockPlace {
                sound: bad }, 0, pos).is_empty(), "{bad:?}");
            assert!(plan_cues(CueTrigger::Emote {
                emote_id: bad, length_ticks: 40 },
                7, pos).is_empty(), "{bad:?}");
            assert!(plan_cues(CueTrigger::NoteBlock {
                pitch: 12, block_below: bad },
                0, pos).is_empty(), "{bad:?}");
        }
        assert_eq!(plan_cues(CueTrigger::BlockPlace {
            sound: "dig.stone" }, 0, pos).len(), 1);
        assert_eq!(plan_cues(CueTrigger::Emote {
            emote_id: "wave", length_ticks: 40 },
            7, pos).len(), 1);
        assert_eq!(plan_cues(CueTrigger::NoteBlock {
            pitch: 12, block_below: "minecraft:air" },
            0, pos).len(), 3);
        // Negative use_method plans nothing (planner
        // and landed constructor); live value 1 and
        // the 0 used in older tests still plan.
        for method in [-1, i32::MIN] {
            assert!(plan_cues(CueTrigger::UseComplete {
                kind: UseKind::Eat, item_network_id: 42,
                use_method: method }, 7, pos).is_empty());
            assert!(plan_cues(CueTrigger::MilkComplete {
                item_network_id: 42,
                use_method: method }, 7, pos).is_empty());
            assert!(emit::milk_complete(
                42, method, 7, pos, 0, addr()).is_none());
        }
        assert_eq!(plan_cues(CueTrigger::UseComplete {
            kind: UseKind::Eat, item_network_id: 42,
            use_method: 1 }, 7, pos).len(), 2);
        assert!(emit::milk_complete(42, 1, 7, pos, 0,
                                    addr()).is_some());
        // Block-pos constructors validate the centre:
        // extreme pos (past the 2^28 wire limit)
        // refuses, real door/place positions form.
        for extreme in [(i32::MAX, 64, 0),
                        (0, 64, i32::MIN),
                        (268_435_456, 64, 0)] {
            assert!(emit::door_toggle_edge(
                false, true, 0, extreme, 0).is_none(),
                "{extreme:?}");
            assert!(emit::block_place_fallback(
                true, "dig.stone", extreme, 0, addr())
                .is_none(), "{extreme:?}");
        }
        let door = emit::door_toggle_edge(
            false, true, 0, (30_000_000, 64, -30_000_000),
            0).unwrap();
        assert_eq!(door.cues().len(), 1);
        assert!(emit::block_place_fallback(
            true, "dig stone", (1, 64, -2), 0, addr())
            .is_none());
        assert!(emit::block_place_fallback(
            true, "dig.stone", (1, 64, -2), 0, addr())
            .is_some());
        // Counts unchanged, no row flipped, the 9
        // server-ready sites stay owed/unwired.
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
        assert_eq!(SERVER_READY_EMIT_SITES.len(), 6);
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(count_by_status(Status::ClientDriven),
                   4);
        assert_eq!(CATALOG.len(), 97);
    }

    #[test]
    fn emote_id_length_domain_matches_handler() {
        // BH lane 2026-12-18, written NOT run (no-cargo
        // lane): PK_EMOTE handler accepts id <=128
        // bytes; planner must not form a relay cue
        // past that domain. Edge id still plans, real
        // UUID-shaped id unaffected.
        let pos = (0.5, 64.0, 0.5);
        // &'static str payload: leak the generated ids
        // (test-only, two small strings).
        let at_max: &'static str =
            Box::leak("a".repeat(EMOTE_ID_MAX_LEN)
                          .into_boxed_str());
        let over_max: &'static str =
            Box::leak("a".repeat(EMOTE_ID_MAX_LEN + 1)
                          .into_boxed_str());
        assert_eq!(plan_cues(CueTrigger::Emote {
            emote_id: at_max, length_ticks: 40 },
            7, pos).len(), 1);
        assert!(plan_cues(CueTrigger::Emote {
            emote_id: over_max, length_ticks: 40 },
            7, pos).is_empty());
        assert_eq!(plan_cues(CueTrigger::Emote {
            emote_id: "123e4567-e89b-12d3-a456-426614174000",
            length_ticks: 40 }, 7, pos).len(), 1);
        // Bypass classification / counts unchanged:
        // planner guard is not wiring, row stays
        // Missing until phone-verify.
        assert_eq!(emit_class("Emote"),
                   Some(EmitClass::DirectPacketBypass));
        assert_eq!(catalog_lookup("emote").unwrap().status,
                   Status::Missing);
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
        assert_eq!(CATALOG.len(), 97);
    }

    #[test]
    fn warden_sonic_boom_emit_carries_dimension() {
        // BH lane 2026-12-16, written not run (no
        // cargo): the one emit-unwired trigger wired
        // in-file. SpawnParticleEffect's first field
        // is the dimension byte; before this the
        // builder hard-coded 0 and plan_cues had no
        // dim, so a nether/end boom formed an
        // overworld particle packet. Same existing
        // 0x76 packet, real dim threaded emit ->
        // EmitCall::cues -> plan_cues_in_dim.
        let pos = (0.5, 64.0, 0.5);
        let mut sound = None;
        for dim in 0..=2 {
            let call = emit::warden_sonic_boom(
                7, pos, (10.5, 65.62, 0.5), dim).unwrap();
            assert_eq!(call.dim(), dim);
            assert_eq!(call.site().unwrap().trigger,
                       "WardenSonicBoom");
            let cues = call.cues();
            // Sound + beam line: chest (0.5,65.6,0.5)
            // -> eye (10.5,65.62,0.5), len ~10,
            // steps = 10 + 7, points 1..17 = 16
            // particles (warden_sonic_particles
            // geometry), never one point particle.
            assert_eq!(cues.len(), 17);
            // Sound cue is dim-independent.
            match &sound {
                None => sound = Some(cues[0].packet.clone()),
                Some(s) => assert_eq!(&cues[0].packet, s),
            }
            // Particle cue: 0x76, dimension byte, then
            // the unchanged unattached-actor field.
            for beam in &cues[1..] {
                let p = &beam.packet;
                assert_eq!(p[0] as u64,
                           packet::SPAWN_PARTICLE_EFFECT);
                assert_eq!(p[1], dim as u8);
                assert_eq!(beam.catalog,
                           "warden sonic boom");
                assert_eq!(beam.audience,
                           Audience::Nearby);
            }
            // Beam points march toward the target:
            // first != last particle packet.
            assert_ne!(cues[1].packet, cues[16].packet);
        }
        // Legacy plan_cues stays overworld, byte-equal
        // to the dim-0 plan (live callers unchanged).
        let boom = CueTrigger::WardenSonicBoom {
            target_eye_millis: (10500, 65620, 500) };
        assert_eq!(
            plan_cues(boom, 7, pos),
            plan_cues_in_dim(boom, 7, pos, 0));
        // No such dimension: plan/emit nothing, never
        // a clamped dimension byte.
        for dim in [-1, 3] {
            assert!(plan_cues_in_dim(boom, 7, pos, dim)
                .is_empty());
            assert!(emit::warden_sonic_boom(
                7, pos, (10.5, 65.62, 0.5), dim).is_none());
            assert!(spawn_particle_effect_packet_in_dim(
                particle::SONIC_BOOM, pos, dim).is_empty());
        }
        // In-file wiring only: no server/entities emit
        // landed, trigger stays owed, row Partial.
        assert!(!WIRED_CUE_TRIGGERS
                    .contains(&"WardenSonicBoom"));
        assert_eq!(emit_class("WardenSonicBoom"),
                   Some(EmitClass::ServerReadyOwed));
        assert_eq!(catalog_lookup("warden sonic boom")
                       .unwrap().status, Status::Partial);
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
    }

    #[test]
    fn send_cues_plan_adopts_plan_cues_in_dim() {
        // BH lane 2026-12-16, written NOT run
        // (no-cargo lane): the send_cues surface in
        // this file plans in dim. server.rs send_cues
        // still calls dim-less plan_cues (read-only
        // re-grep), so the wired particle cues below
        // stamp overworld in nether/end until the
        // integrator swaps that one call to
        // send_cues_plan(trigger, runtime, pos, dim,
        // self_addr) — this test pins the surface
        // that swap lands on, it is not live wiring.
        let pos = (0.5, 64.0, 0.5);
        // (trigger, runtime, particle cue index):
        // three wired today + the owed warden.
        let particle_triggers = [
            (CueTrigger::NoteBlock {
                pitch: 12, block_below: "minecraft:air" },
             0, 2),
            (CueTrigger::ConduitPulse { active: true },
             0, 0),
            (CueTrigger::FishingReel, 7, 0),
            (CueTrigger::WardenSonicBoom {
                target_eye_millis: (10500, 65620, 500) },
             7, 1),
        ];
        for (trigger, runtime, particle_idx)
            in particle_triggers {
            for dim in 0..=2 {
                let cues = send_cues_plan(
                    trigger, runtime, pos, dim,
                    Some(addr()));
                assert_eq!(cues, plan_cues_in_dim(
                    trigger, runtime, pos, dim),
                    "{trigger:?} dim {dim}");
                let p = &cues[particle_idx].packet;
                assert_eq!(p[0] as u64,
                    packet::SPAWN_PARTICLE_EFFECT);
                assert_eq!(p[1], dim as u8,
                    "{trigger:?} dim {dim}");
                // self_addr routes audience at the
                // send site; it never changes the plan.
                assert_eq!(cues, send_cues_plan(
                    trigger, runtime, pos, dim, None));
            }
            // Dim 0 is byte-identical to legacy
            // plan_cues; dim 1 is not — that byte is
            // exactly the live nether/end defect.
            assert_eq!(send_cues_plan(
                trigger, runtime, pos, 0, None),
                plan_cues(trigger, runtime, pos));
            assert_ne!(send_cues_plan(
                trigger, runtime, pos, 1, None),
                plan_cues(trigger, runtime, pos));
            // No such dimension plans nothing, never
            // a clamped byte.
            for dim in [-1, 3] {
                assert!(send_cues_plan(
                    trigger, runtime, pos, dim,
                    Some(addr())).is_empty());
            }
        }
        // Non-particle cues are byte-identical across
        // dims, and an invalid dim still plans
        // nothing for them (no silent overworld).
        let barrel = CueTrigger::Barrel { open: true };
        for dim in 0..=2 {
            assert_eq!(send_cues_plan(
                barrel, 0, pos, dim, None),
                plan_cues(barrel, 0, pos));
        }
        assert!(send_cues_plan(barrel, 0, pos, 3, None)
                    .is_empty());
        // EmitCall::cues previews through the same
        // surface: args() fed to send_cues_plan is
        // exactly what the call plans, owed and
        // landed constructors alike.
        for call in [
            emit::warden_sonic_boom(7, pos, (10.5, 65.62, 0.5), 2).unwrap(),
            emit::shield_blocked(7, pos, 1, addr())
                .unwrap(),
        ] {
            let (t, r, p, dim, a) = call.args();
            assert_eq!(call.cues(),
                       send_cues_plan(t, r, p, dim, a));
        }
        // Counts unchanged, no row flipped; server.rs
        // send_cues adopted send_cues_plan (snapshot).
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(count_by_status(Status::ClientDriven),
                   4);
        assert_eq!(CATALOG.len(), 97);
    }

    #[test]
    fn emote_ravager_notes_match_landed_code_no_flip() {
        // BH lane 2026-12-16, written NOT run
        // (no-cargo lane): plan-1195 section 6 step 1.
        // Snapshot re-grep: 50 self.send_cues( sites in
        // server.rs (Jukebox x4), 33 literal + 7 via
        // emit:: args = 40 distinct = WIRED_CUE_TRIGGERS;
        // partition 40 + 6 + 27 = 73 unchanged, catalog
        // 97 = 19/57/17/4, zero rows flipped here.
        assert_eq!(emit_catalog_counts(), (40, 6, 27));
        assert_eq!(WIRED_CUE_TRIGGERS.len(), 40);
        assert_eq!(CATALOG.len(), 97);
        assert_eq!(count_by_status(Status::Wired), 19);
        assert_eq!(count_by_status(Status::Partial), 57);
        assert_eq!(count_by_status(Status::Missing), 17);
        assert_eq!(count_by_status(Status::ClientDriven),
                   4);
        // Emote: handler landed server-side, relay is
        // dimension-wide minus sender (not seers),
        // EmoteList owed; row held Missing until EXBY
        // phone-verifies, trigger stays bypass-class
        // planner-only (never send_cues on top).
        let emote = catalog_lookup("emote").unwrap();
        assert_eq!(emote.status, Status::Missing);
        assert!(emote.note.contains("handler LANDED"));
        assert!(emote.note
            .contains("dimension-wide minus sender"));
        assert!(emote.note.contains("EmoteList"));
        assert!(!emote.note.contains("not handled"));
        assert_eq!(emit_class("Emote"),
                   Some(EmitClass::DirectPacketBypass));
        assert!(!WIRED_CUE_TRIGGERS.contains(&"Emote"));
        // Ravager: STUNNED/ROARING key 92 landed
        // entities-side (ravager-only); the old
        // hard-coded-0 claim must not return, row
        // stays Partial, double-sound still owed.
        let rav = catalog_lookup("ravager roar").unwrap();
        assert_eq!(rav.status, Status::Partial);
        assert!(rav.note.contains("STUNNED 83"));
        assert!(rav.note.contains("key 92"));
        assert!(!rav.note.contains("hard-coded 0)"));
        assert!(rav.note.contains("double roar sound"));
        assert!(WIRED_CUE_TRIGGERS
                    .contains(&"RavagerRoar"));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_elder_curse_emit {
    use super::*;
    use std::net::SocketAddr;

    fn addr() -> SocketAddr {
        "127.0.0.1:19132".parse().unwrap()
    }

    #[test]
    fn elder_cue_forwards_player_not_elder() {
        // Entities form: f64 PlayerView pos narrowed,
        // runtime/pos/dim are the cursed player's.
        let cue = ElderCurseCue::from_entities(
            7, [0.5, 64.0, -2.5], 2).unwrap();
        assert_eq!(cue.player_runtime(), 7);
        assert_eq!(cue.player_pos(), (0.5, 64.0, -2.5));
        assert_eq!(cue.dim(), 2);
        assert_eq!(cue.self_player(), 7);
        assert_eq!(cue.forwarded(),
                   (CueTrigger::ElderGuardianCurse, 7,
                    (0.5, 64.0, -2.5), 2, Some(7)));
        // Server resolve = the exact send_cues tuple,
        // SelfOnly addr attached; landed constructor,
        // so no owed site row is carried.
        let call = cue.resolve(addr()).unwrap();
        assert_eq!(call.args(),
                   (CueTrigger::ElderGuardianCurse, 7,
                    (0.5, 64.0, -2.5), 2, Some(addr())));
        assert_eq!(call.site(), None);
        // Wire: ActorEvent 35 on the PLAYER runtime
        // (never 64, never the elder), then the curse
        // LevelSoundEvent; both SelfOnly.
        let cues = call.cues();
        assert_eq!(cues.len(), 2);
        assert!(cues.iter()
            .all(|c| c.audience == Audience::SelfOnly));
        assert_eq!(cues[0].packet,
                   vec![packet::ACTOR_EVENT as u8, 7,
                        actor_event::ELDER_GUARDIAN_CURSE,
                        0]);
        assert_eq!(cues[1].packet[0],
                   packet::LEVEL_SOUND_EVENT as u8);
        assert_eq!(cues[1].packet[1],
                   sound_event::GUARDIAN_CURSE as u8);
        // extra_data 0, empty entity type, baby 0,
        // relative volume on.
        assert_eq!(&cues[1].packet[cues[1].packet.len()
                                   - 4..],
                   &[0, 0, 0, 0]);
        assert!(cues.iter().all(|c| c.catalog
            == "elder guardian curse ghost"));
    }

    #[test]
    fn elder_cue_rejects_unformable() {
        let pos = (0.5, 64.0, 0.5);
        assert!(ElderCurseCue::new(0, pos, 0).is_none());
        assert!(ElderCurseCue::new(-3, pos, 0).is_none());
        assert!(ElderCurseCue::new(7, pos, 3).is_none());
        assert!(ElderCurseCue::new(7, pos, -1).is_none());
        assert!(ElderCurseCue::new(
            7, (f32::NAN, 64.0, 0.5), 0).is_none());
        assert!(ElderCurseCue::new(
            7, (268_435_456.0, 64.0, 0.5), 0).is_none());
        // f64 overflow narrows to inf and is rejected,
        // not clamped to a wrong ghost position.
        assert!(ElderCurseCue::from_entities(
            7, [1e300, 64.0, 0.5], 0).is_none());
        assert!(ElderCurseCue::from_entities(
            7, [f64::NAN, 64.0, 0.5], 0).is_none());
    }

    #[test]
    fn elder_cue_coalesce_same_tick_only() {
        let a = ElderCurseCue::new(7, (0.5, 64.0, 0.5), 0)
            .unwrap();
        // Same player, second elder same tick: dropped,
        // first cue (its pos) wins.
        let a2 = ElderCurseCue::new(7, (9.5, 64.0, 9.5), 0)
            .unwrap();
        let b = ElderCurseCue::new(8, (1.5, 64.0, 1.5), 0)
            .unwrap();
        assert_eq!(elder_curse_coalesce([a, a2, b]),
                   vec![a, b]);
        assert!(elder_curse_coalesce(
            [] as [ElderCurseCue; 0]).is_empty());
        // Honesty: trigger wired server-side, row
        // still Partial until phone-verify; this
        // descriptor itself has no production caller
        // and must not be wired beside the landed path.
        assert!(WIRED_CUE_TRIGGERS
                    .contains(&"ElderGuardianCurse"));
        assert!(server_ready_emit_site("ElderGuardianCurse")
                    .is_none());
        assert_eq!(catalog_lookup(
            "elder guardian curse ghost").unwrap().status,
            Status::Partial);
        assert_eq!(ELDER_CURSE_PHONE_VERIFY.len(), 6);
        assert_eq!(ELDER_CURSE_EMIT_BLOCKER,
                   ELDER_CURSE_PHONE_VERIFY);
        assert!(ELDER_CURSE_PHONE_VERIFY[0]
                    .contains("broadcast_to_seers"));
        assert!(ELDER_CURSE_PHONE_VERIFY[0]
                    .contains("event == 35"));
        assert!(ELDER_CURSE_PHONE_VERIFY[2]
                    .contains("mining_fatigue"));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_f36_note_sound_parity {
    use super::*;

    #[test]
    fn play_and_stop_fold_note_spellings_like_packets() {
        // Plugin play goes through packets::play_sound_packet
        // (harmonized), plugin stop through this file: both
        // builders here must fold every accepted note
        // spelling to the Bedrock name actually played, or
        // the stop silently matches nothing.
        let pos = (0.5, 64.0, -2.5);
        for spelling in [
            "minecraft:block.note_block.basedrum",
            "block.note_block.basedrum",
            "basedrum",
            "bass_drum",
            "base_drum",
            "note.bd",
        ] {
            assert_eq!(
                play_sound_packet(spelling, pos, 1.0, 1.0),
                play_sound_packet("note.bd", pos, 1.0, 1.0),
                "{spelling}");
            assert_eq!(
                play_sound_packet(spelling, pos, 1.0, 1.0),
                crate::packets::play_sound_packet(
                    spelling, pos, 1.0, 1.0),
                "{spelling}");
            assert_eq!(
                stop_sound_packet(spelling, false),
                crate::packets::stop_sound_packet(
                    spelling, false),
                "{spelling}");
        }
        assert_eq!(stop_sound_packet("bass_drum", false),
                   vec![0x57, 7, b'n', b'o', b't', b'e',
                        b'.', b'b', b'd', 0, 0]);
        // bass is the other renamed instrument.
        assert_eq!(
            stop_sound_packet("minecraft:block.note_block.bass",
                              false),
            stop_sound_packet("note.bassattack", false));
        // Non-note names and the empty stop-all pass
        // through byte-identical.
        assert_eq!(
            play_sound_packet("random.pop", pos, 1.0, 1.0),
            crate::packets::play_sound_packet(
                "random.pop", pos, 1.0, 1.0));
        assert_eq!(stop_sound_packet("", true),
                   vec![0x57, 0, 1, 0]);
        // Planner note names are already Bedrock form:
        // the fold must not move a wired NoteBlock cue.
        let cues = plan_cues(
            CueTrigger::NoteBlock {
                pitch: 12,
                block_below: "minecraft:stone",
            }, 0, pos);
        assert!(cues.iter().any(|c| c.packet
            == play_sound_packet("note.bd", pos, 3.0,
                                 note_pitch(12))));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_direct_builder_wire_guards {
    use super::*;

    #[test]
    fn direct_builders_never_sign_extend_or_send_nan() {
        // plan_cues/emit reject negative runtime and
        // non-finite pos, but the direct builders are
        // broadcast as returned (live splash PlaySound
        // + particle, plugin animate/stop-sound), so
        // they must form a valid packet themselves:
        // negative runtime fell through `as u64` into
        // a bogus 10-byte varuint, NaN/inf pos went
        // out as a NaN vec3, and PlaySound pos*8
        // saturated i32 past the 2^28 wire limit.
        assert_eq!(
            animate_packet(-1, animate_action::SWING_ARM, 0.0),
            animate_packet(0, animate_action::SWING_ARM, 0.0));
        assert_eq!(
            actor_event_packet(-7, actor_event::HURT, 0),
            actor_event_packet(0, actor_event::HURT, 0));
        assert_eq!(emote_packet(-1, "emote.test", 20, 1),
                   emote_packet(0, "emote.test", 20, 1));
        // Real ids are byte-identical to before.
        assert_eq!(
            animate_packet(7, animate_action::SWING_ARM, 0.0),
            vec![0x2C, 2, 7]);

        let bad = (f32::NAN, 64.0, f32::INFINITY);
        let zeroed = (0.0, 64.0, 0.0);
        assert_eq!(
            level_event_packet(level_event::SOUND_CLICK, bad, 0),
            level_event_packet(level_event::SOUND_CLICK,
                               zeroed, 0));
        assert_eq!(
            level_sound_event_packet(sound_event::POP, bad,
                                     0, "", false),
            level_sound_event_packet(sound_event::POP, zeroed,
                                     0, "", false));
        assert_eq!(
            spawn_particle_effect_packet_in_dim(
                particle::SPLASH, bad, 1),
            spawn_particle_effect_packet_in_dim(
                particle::SPLASH, zeroed, 1));

        assert_eq!(
            play_sound_packet("random.pop", bad,
                              f32::NAN, f32::INFINITY),
            play_sound_packet("random.pop", zeroed, 1.0, 1.0));
        // Past the wire limit the sound pos clamps to
        // the largest *8 that fits i32 instead of
        // saturating to i32::MAX.
        assert_eq!(
            play_sound_packet("random.pop",
                              (1.0e30, 64.0, -1.0e30), 1.0, 1.0),
            play_sound_packet(
                "random.pop",
                (268_435_424.0, 64.0, -268_435_424.0),
                1.0, 1.0));
        // Valid cues unchanged (packets parity).
        assert_eq!(
            play_sound_packet("random.pop", zeroed, 0.5, 1.25),
            crate::packets::play_sound_packet(
                "random.pop", zeroed, 0.5, 1.25));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_note_pitch_table {
    use super::*;

    #[test]
    fn note_pitch_table_is_bit_exact_powf() {
        // The table replaced a per-cue libm powf; every
        // entry must stay bit-identical to the old
        // 2^((pitch-12)/12) result or the PlaySound
        // pitch bytes on the wire change.
        const BITS: [u32; 25] = [
            0x3f00_0000, 0x3f07_9c7c, 0x3f0f_acd6,
            0x3f18_37f0, 0x3f21_4518, 0x3f2a_dc08,
            0x3f35_04f3, 0x3f3f_c887, 0x3f4b_2ff5,
            0x3f57_44fd, 0x3f64_11f0, 0x3f71_a1bf,
            0x3f80_0000, 0x3f87_9c7d, 0x3f8f_acd6,
            0x3f98_37f0, 0x3fa1_4518, 0x3faa_dc08,
            0x3fb5_04f3, 0x3fbf_c887, 0x3fcb_2ff5,
            0x3fd7_44fd, 0x3fe4_11f0, 0x3ff1_a1bf,
            0x4000_0000,
        ];
        for (pitch, bits) in BITS.iter().enumerate() {
            assert_eq!(note_pitch(pitch as i64).to_bits(),
                       *bits, "pitch {pitch}");
        }
        // Clamped out-of-range inputs keep the old
        // endpoint values, extremes included.
        assert_eq!(note_pitch(-1), note_pitch(0));
        assert_eq!(note_pitch(25), note_pitch(24));
        assert_eq!(note_pitch(i64::MIN), 0.5);
        assert_eq!(note_pitch(i64::MAX), 2.0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_valid_wire_name_byte_fast_path {
    use super::*;

    #[test]
    fn valid_wire_name_matches_char_scan_oracle() {
        // The byte fast path must agree with the old
        // chars() whitespace/control scan on every
        // input, or a BlockPlace/NoteBlock/Emote cue
        // silently appears/vanishes.
        fn oracle(name: &str) -> bool {
            !name.is_empty()
                && !name.chars().any(|c| {
                    c.is_whitespace() || c.is_control()
                })
        }
        // Every single ASCII char, alone and embedded.
        for b in 0u8..=0x7F {
            let c = b as char;
            let alone = c.to_string();
            assert_eq!(valid_wire_name(&alone),
                       oracle(&alone), "alone {b:#04x}");
            let embedded = format!("note.{c}bd");
            assert_eq!(valid_wire_name(&embedded),
                       oracle(&embedded),
                       "embedded {b:#04x}");
        }
        // Real names stay valid; non-ASCII keeps the
        // old verdict via the fallback (accented /
        // emoji / ZWSP accepted, NBSP / NEL /
        // em-space rejected).
        for name in ["", "note.bd", "minecraft:oak_log",
                     "emote.test", "a b", "a\tb",
                     "caf\u{e9}", "\u{1f600}",
                     "a\u{200b}b", "a\u{a0}b",
                     "a\u{85}b", "a\u{2003}b"] {
            assert_eq!(valid_wire_name(name), oracle(name),
                       "{name:?}");
        }
        // Cue-level: a real place sound plans one cue,
        // a whitespace name plans nothing.
        let pos = (0.5, 64.5, 0.5);
        assert_eq!(plan_cues(
            CueTrigger::BlockPlace {
                sound: "block.stone.place" },
            0, pos).len(), 1);
        assert!(plan_cues(
            CueTrigger::BlockPlace { sound: "bad name" },
            0, pos).is_empty());
        assert!(plan_cues(
            CueTrigger::BlockPlace {
                sound: "bad\u{a0}name" },
            0, pos).is_empty());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_wire_sound_name_fast_path {
    use super::*;

    #[test]
    fn wire_sound_name_matches_bedrock_note_fold() {
        // The fast path skips the 27-row instrument
        // scan for dotted non-note names and the 16
        // exact note.* names; it must agree with
        // the single-owner fold on every spelling
        // class or a PlaySound/StopSound pair
        // splits (stop names a sound play never
        // sent, or vice versa).
        // Invariant the dotted-name shortcut rests
        // on: no instrument entry contains a dot.
        for instrument in crate::packets::NOTE_INSTRUMENTS {
            assert!(!instrument.contains('.'),
                    "{instrument}");
        }
        let names = [
            // The 16 exact note.* names
            // note_instrument emits (identity fold).
            "note.harp", "note.bd", "note.snare",
            "note.hat", "note.bassattack",
            "note.flute", "note.bell",
            "note.guitar", "note.chime",
            "note.xylophone", "note.iron_xylophone",
            "note.cow_bell", "note.didgeridoo",
            "note.bit", "note.banjo", "note.pling",
            // Note spellings that must still fold.
            "note.bass", "note.basedrum",
            "note.bass_drum", "note.base_drum",
            "note.HARP", "NOTE.HARP", "Note.harp",
            "block.note_block.basedrum",
            "block.note_block.bass",
            "minecraft:block.note_block.bass_drum",
            "minecraft:block.note_block.imitate.ender_dragon",
            "block.note_block.imitate.creeper",
            // Bare instruments/aliases (no dot).
            "harp", "bell", "bd", "bass_drum",
            "bassattack", "HARP", "trumpet",
            "note", "",
            // Dotted non-note names (fast path).
            "random.pop", "item.shield.break",
            "block.stone.place",
            "item.goat_horn.sound.0",
            "x.note.harp", "a.b.c", ".", "note.",
        ];
        let pos = (1.5, 64.0, -2.5);
        for name in names {
            assert_eq!(
                wire_sound_name(name),
                crate::packets::bedrock_note_sound(name)
                    .unwrap_or(name),
                "{name:?}");
            assert_eq!(
                play_sound_packet(name, pos, 1.0, 1.0),
                crate::packets::play_sound_packet(
                    name, pos, 1.0, 1.0),
                "play {name:?}");
            assert_eq!(
                stop_sound_packet(name, false),
                crate::packets::stop_sound_packet(
                    name, false),
                "stop {name:?}");
        }
        // Folded spellings really do land on the
        // Bedrock name (not just agree on a
        // pass-through both sides got wrong).
        assert_eq!(wire_sound_name("note.bass"),
                   "note.bassattack");
        assert_eq!(
            wire_sound_name(
                "minecraft:block.note_block.basedrum"),
            "note.bd");
        assert_eq!(wire_sound_name("bass_drum"),
                   "note.bd");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_note_instrument_bedrock_rows {
    use super::*;

    #[test]
    fn note_instrument_bedrock_flute_and_bd_materials() {
        // Bedrock-only flute rows beside clay:
        // honeycomb read harp and infested variants
        // read bd (stone/cobble/brick needles)
        // before; vanilla Bedrock plays both flute.
        for block in ["minecraft:clay",
                      "minecraft:honeycomb_block",
                      "minecraft:monster_egg",
                      "minecraft:infested_stone",
                      "minecraft:infested_cobblestone",
                      "minecraft:infested_stone_bricks",
                      "minecraft:infested_mossy_stone_bricks",
                      "minecraft:infested_cracked_stone_bricks",
                      "minecraft:infested_chiseled_stone_bricks"] {
            assert_eq!(note_instrument(block), "note.flute",
                       "{block}");
        }
        // Bass-drum materials that name no stone
        // and read harp before: ores (redstone ore
        // included, via the ore suffix), set
        // concrete, nylium, corals, observer,
        // respawn anchor.
        for block in ["minecraft:coal_ore",
                      "minecraft:iron_ore",
                      "minecraft:redstone_ore",
                      "minecraft:deepslate_diamond_ore",
                      "minecraft:nether_gold_ore",
                      "minecraft:concrete",
                      "minecraft:white_concrete",
                      "minecraft:crimson_nylium",
                      "minecraft:warped_nylium",
                      "minecraft:tube_coral_block",
                      "minecraft:dead_brain_coral_block",
                      "minecraft:observer",
                      "minecraft:respawn_anchor"] {
            assert_eq!(note_instrument(block), "note.bd",
                       "{block}");
        }
        // Neighbours the new needles must not
        // claim: concrete powder stays snare,
        // redstone block/lamp stay harp, and the
        // pre-existing rows are unchanged.
        for (block, want) in [
            ("minecraft:white_concrete_powder", "note.snare"),
            ("minecraft:sand", "note.snare"),
            ("minecraft:soul_sand", "note.cow_bell"),
            ("minecraft:redstone_block", "note.harp"),
            ("minecraft:redstone_lamp", "note.harp"),
            ("minecraft:dirt", "note.harp"),
            ("minecraft:spyglass", "note.harp"),
            ("minecraft:oak_log", "note.bassattack"),
            ("minecraft:white_wool", "note.guitar"),
            ("minecraft:glass", "note.hat"),
            ("minecraft:sandstone", "note.bd"),
            ("minecraft:stone", "note.bd"),
        ] {
            assert_eq!(note_instrument(block), want, "{block}");
        }
        // Cue level: a note block on honeycomb
        // plans the flute PlaySound (pitch 12 =
        // multiplier 1.0), not harp.
        let pos = (0.5, 64.5, 0.5);
        let cues = plan_cues(
            CueTrigger::NoteBlock {
                pitch: 12,
                block_below: "minecraft:honeycomb_block",
            },
            0, pos);
        assert_eq!(cues.len(), 3);
        assert_eq!(cues[1].packet,
                   play_sound_packet("note.flute", pos,
                                     3.0, 1.0));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_note_instrument_single_pass {
    use super::*;

    /// The pre-lane implementation verbatim: exact
    /// arms, then sequential contains/ends_with
    /// guards in precedence order. The single-pass
    /// flag scan must agree with it on every input,
    /// including names carrying several needles at
    /// once (wool over bass suffix, infested over
    /// stone, sandstone over sand, redstone
    /// excluding stone, spyglass excluding glass).
    fn oracle(block_below: &str) -> &'static str {
        match block_below {
            "minecraft:gold_block" => "note.bell",
            "minecraft:clay" | "minecraft:honeycomb_block"
            | "minecraft:monster_egg" => "note.flute",
            "minecraft:packed_ice" => "note.chime",
            "minecraft:bone_block" => "note.xylophone",
            "minecraft:iron_block" => "note.iron_xylophone",
            "minecraft:soul_sand" => "note.cow_bell",
            "minecraft:pumpkin" | "minecraft:carved_pumpkin" =>
                "note.didgeridoo",
            "minecraft:emerald_block" => "note.bit",
            "minecraft:hay_block" => "note.banjo",
            "minecraft:glowstone" => "note.pling",
            "minecraft:sea_lantern" | "minecraft:beacon" =>
                "note.hat",
            b if b.contains("infested_") => "note.flute",
            b if b.contains("wool") => "note.guitar",
            b if b.ends_with("_log") || b.ends_with("_planks")
                || b.ends_with("_wood") || b.ends_with("_stem")
                || b.ends_with("_hyphae")
                || b.contains("bamboo") => "note.bassattack",
            b if b.contains("sandstone") => "note.bd",
            b if b.contains("sand") || b.contains("gravel")
                || b.ends_with("concrete_powder") =>
                "note.snare",
            b if b.contains("glass")
                && !b.ends_with("spyglass") => "note.hat",
            b if (b.contains("stone")
                  && !b.contains("redstone"))
                || b.contains("cobble")
                || b.contains("netherrack")
                || b.contains("obsidian")
                || b.contains("quartz") || b.contains("brick")
                || b.ends_with("bedrock")
                || b.contains("deepslate")
                || b.ends_with("_ore")
                || b.ends_with("_nylium")
                || b.contains("coral")
                || b == "minecraft:concrete"
                || b.ends_with("_concrete")
                || b == "minecraft:observer"
                || b == "minecraft:respawn_anchor" =>
                "note.bd",
            _ => "note.harp",
        }
    }

    #[test]
    fn note_instrument_single_pass_matches_contains_oracle() {
        // Every needle, suffix, exclusion and exact
        // name as a fragment, plus partial needles
        // and a non-ASCII fragment: all triples
        // (110k names) must fold identically.
        let frags = ["minecraft:", "stone", "redstone",
            "sand", "sandstone", "wool", "glass",
            "spyglass", "infested_", "bamboo", "_log",
            "_planks", "_wood", "_stem", "_hyphae",
            "concrete", "_concrete", "concrete_powder",
            "brick", "coral", "_ore", "_nylium",
            "bedrock", "deepslate", "gravel", "cobble",
            "quartz", "obsidian", "netherrack", "dirt",
            "observer", "respawn_anchor", "gold_block",
            "clay", "soul_sand", "\u{e9}", "x", "_", "",
            "s", "st", "san", "wo", "infested", "red",
            "spy", "bamb", "gla"];
        for a in frags {
            for b in frags {
                for c in frags {
                    let name = format!("{a}{b}{c}");
                    assert_eq!(note_instrument(&name),
                               oracle(&name), "{name:?}");
                }
            }
        }
        // Realistic block ids, one per outcome.
        for block in ["minecraft:stone", "minecraft:dirt",
                      "minecraft:oak_log",
                      "minecraft:white_wool",
                      "minecraft:sand",
                      "minecraft:sandstone",
                      "minecraft:glass",
                      "minecraft:gold_block",
                      "minecraft:deepslate_diamond_ore",
                      "minecraft:redstone_block",
                      "minecraft:obsidian",
                      "minecraft:grass_block",
                      "minecraft:cobblestone",
                      "minecraft:infested_stone_bricks",
                      "minecraft:white_concrete_powder",
                      "minecraft:observer",
                      "minecraft:clay"] {
            assert_eq!(note_instrument(block),
                       oracle(block), "{block}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_emit_class_binary_search {
    use super::*;

    #[test]
    fn emit_class_binary_search_matches_linear_oracle() {
        // emit_class now binary-searches
        // WIRED_CUE_TRIGGERS; that is only sound
        // while the table stays strictly sorted, so
        // pin the invariant the search rests on (a
        // future out-of-order insertion must fail
        // here, not silently misclassify a wired
        // trigger as planner-only/unknown).
        for pair in WIRED_CUE_TRIGGERS.windows(2) {
            assert!(pair[0] < pair[1],
                    "WIRED_CUE_TRIGGERS unsorted: \
                     {:?} !< {:?}", pair[0], pair[1]);
        }
        // Every wired name still classifies wired,
        // endpoints included.
        for name in WIRED_CUE_TRIGGERS {
            assert_eq!(emit_class(name),
                       Some(EmitClass::SendCuesWired),
                       "{name}");
        }
        // Near misses of wired names (prefix,
        // suffix, case, empty) are not wired and
        // fall through both later tables to None,
        // exactly as the old linear contains did.
        for name in ["", "Barre", "Barrelx", "barrel",
                     "XpOrbPicku", "XpOrbPickupx",
                     "Use", "UseStartx", "usestart"] {
            assert!(!WIRED_CUE_TRIGGERS.contains(&name),
                    "{name:?}");
            assert_eq!(emit_class(name), None, "{name:?}");
        }
        // Fall-through classes are unchanged: a
        // server-ready site and a planner-only row
        // keep their classes, not SendCuesWired.
        for site in SERVER_READY_EMIT_SITES {
            assert_eq!(emit_class(site.trigger),
                       Some(EmitClass::ServerReadyOwed),
                       "{}", site.trigger);
        }
        for (name, class, _) in PLANNER_ONLY_TRIGGERS {
            assert_eq!(emit_class(name), Some(*class),
                       "{name}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_emit_call_landed_site_fast_path {
    use super::*;

    #[test]
    fn landed_emit_constructors_skip_site_tables() {
        // emit::call now resolves the landed
        // site-None list by match before scanning
        // the ready-site tables; that is only sound
        // while no landed name has a table row, so
        // pin the invariant the fast path rests on
        // (a future row for a landed trigger must
        // fail here, not be silently shadowed).
        for name in ["GoatHornVariant", "ShieldBlocked",
                     "MilkComplete", "DoorToggle",
                     "RavagerRoar", "ElderGuardianCurse",
                     "MobMeleeSwing", "FireworkBlast"] {
            assert!(server_ready_emit_site(name).is_none(),
                    "{name}");
            assert!(event_ready_emit_site(name).is_none(),
                    "{name}");
            assert!(conditional_ready_emit_site(name)
                        .is_none(), "{name}");
        }
        // Every landed constructor still builds with
        // site None, exactly as the old scan-then-
        // assert form produced.
        let addr: std::net::SocketAddr =
            "127.0.0.1:19132".parse().unwrap();
        let pos = (0.5, 64.0, 0.5);
        let landed = [
            emit::goat_horn_variant(0, 7, pos, 0, addr),
            emit::shield_blocked(7, pos, 0, addr),
            emit::milk_complete(1, 1, 7, pos, 0, addr),
            emit::door_toggle_edge(false, true, 0,
                                   (0, 64, 0), 0),
            emit::ravager_roar(7, pos, 0),
            emit::elder_guardian_curse(7, pos, 0, addr),
            emit::mob_melee_swing(7, pos, 0),
            emit::firework_blast_edge(0, 10, 10, 7,
                                      pos, 0),
        ];
        for call in landed {
            let call = call.expect("landed constructor");
            assert!(call.site().is_none(),
                    "{}", cue_trigger_name(call.trigger()));
        }
        // Owed constructors still resolve their row
        // from each of the three tables, trigger
        // name matching the constructor's own.
        let owed = [
            emit::squid_ink(7, pos, 0),
            emit::arrow_shake_edge(0, 1, 7, pos, 0),
            emit::piglin_admire_edge(false, true, 7,
                                     pos, 0),
        ];
        for call in owed {
            let call = call.expect("owed constructor");
            assert_eq!(call.site().map(|s| s.trigger),
                       Some(cue_trigger_name(
                           call.trigger())));
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_swing_gate_monotonic_note {
    use super::*;

    #[test]
    fn stale_note_never_reopens_echo_window() {
        // A stale/out-of-order note after a newer
        // server swing must not move the gate
        // backwards: the echo stays suppressed for
        // the full 2t window after tick 100.
        let mut gate = SwingGate::default();
        gate.note_server_swing(100);
        gate.note_server_swing(90);
        assert!(!gate.client_echo_due(100));
        assert!(!gate.client_echo_due(101));
        assert!(!gate.client_echo_due(102));
        assert!(gate.client_echo_due(103));
        // A newer note still advances the window.
        gate.note_server_swing(110);
        assert!(!gate.client_echo_due(112));
        assert!(gate.client_echo_due(113));
        // Monotonic notes behave exactly as before.
        let mut gate = SwingGate::default();
        assert!(gate.client_echo_due(100));
        gate.note_server_swing(100);
        assert!(!gate.client_echo_due(102));
        assert!(gate.client_echo_due(103));
        assert!(gate.client_echo_due(105));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_flagset_changed_from_fast_path {
    use super::*;

    #[test]
    fn changed_from_matches_bedrock_dirty_ids_oracle() {
        // The identical-words fast path is only sound
        // while Velors's dirty decision agrees that
        // same ids + same values dirty nothing, and
        // that any differing word dirties its key.
        // Pin changed_from against bedrock_dirty_ids
        // itself (the pre-lane implementation) over
        // equal / main-only / extended-only / both /
        // sign-bit / extreme pairs, both directions:
        // a future dirty-semantics change must fail
        // here, not silently skip a pose resend.
        use velors_world::synced_values::{
            bedrock_dirty_ids, DataValue};
        fn oracle(cur: &FlagSet, prev: &FlagSet) -> bool {
            bedrock_dirty_ids(
                &[DataValue { id: 0, value: prev.main },
                  DataValue { id: 92,
                              value: prev.extended }],
                &[DataValue { id: 0, value: cur.main },
                  DataValue { id: 92,
                              value: cur.extended }],
            ).is_some()
        }
        let vals = [0i64, 1, -1, 1 << 4, i64::MIN,
                    i64::MAX, 0x5555_5555_5555_5555];
        for &a in &vals {
            for &b in &vals {
                for &c in &vals {
                    for &d in &vals {
                        let cur = FlagSet {
                            main: a, extended: b };
                        let prev = FlagSet {
                            main: c, extended: d };
                        assert_eq!(
                            cur.changed_from(&prev),
                            oracle(&cur, &prev),
                            "{cur:?} vs {prev:?}");
                        assert_eq!(
                            cur.changed_from(&prev),
                            cur != prev,
                            "{cur:?} vs {prev:?}");
                    }
                }
            }
        }
        // Pose-shaped cases: unchanged living pose
        // needs no resend; one flag flip in either
        // word does.
        let living = PoseState::living().flags();
        assert!(!living.changed_from(&living));
        let mut using = PoseState::living();
        using.using_item = true;
        assert!(using.flags().changed_from(&living));
        let mut blocking = PoseState::living();
        blocking.blocking = true;
        assert!(blocking.flags().changed_from(&living));
    }
}
