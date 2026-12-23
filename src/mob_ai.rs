//! Mob-AI core for Bedrock Horizon (lane 2): goal selector, brain,
//! memories, sensors, targeting, navigation/pathfinding and controls.
//!
//! Provenance / attribution (LGPL-3.0-or-later, see NOTICE.md): the
//! structure and semantics are copied/adapted from Horizon
//! (horizon-rust, HEAD ae677e67, read as text) —
//! `crates/horizon-client/src/mobs/goals.rs` (`GoalSelector::tick`
//! flag arbitration, `Goal` lifecycle, reduced tick delay),
//! `mobs/brain.rs` (expiring memories/`Ttl`, `Timed` behaviours,
//! `WalkTarget`, `MoveToTargetSink`, nearest-living scan),
//! `mobs/nav.rs` + `mobs/path.rs` (navigation kinds, path types and
//! malus costs, A* with partial paths, stuck/timeout handling),
//! `mobs/villager_brain/hostile_sensor.rs` (acceptable-distance
//! hostiles sensor), `mobs/villager.rs` (activity schedule),
//! `mobs/visibility.rs` (armour/head visibility cover), and
//! `crates/horizon-gameplay/src/{villagers,piglins}.rs` (sensor /
//! activity usage). Horizon is Java-shaped (single-player client
//! world view, `Mob`/`MobWorld` types); this module is harmonized to
//! Bedrock 1.21.50 server use: it is deliberately transport- and
//! entity-free (plain `Vec3`/`BlockPos`, candidate snapshots instead
//! of a world handle, events returned to the caller), so
//! `entities.rs`/`server.rs` wire it in without this file depending
//! on them. It is an adaptation, not a verbatim transplant.
//!
//! Lane B Horizon wiring: the goal/brain/navigation logic above
//! stays adapted (its Horizon originals are in client/gameplay
//! crates that are vendored but not wired, see horizon_adapter.rs);
//! the value types below now convert to/from the wired
//! `horizon-core` geometry/position types and use its Java-exact
//! `jmath::floor_i32` instead of a local floor cast.
//!
//! Wiring summary (BH114 + wave2 + look/sink adoption + wave5
//! goal/brain/navigation): there is NO monolith tick entry. The
//! old `MobAiCore`/`MobTickInput`/`MobTickOutput`/`MoveControl`
//! facade was dead (entities rejected it: not `Clone`,
//! duplicates the components it wrapped) and is deleted;
//! entities ticks the components directly in its own phases.
//! Tick-driven in production today: `GoalSelector` candidate
//! arbitration, `Brain` typed memories, `SensorClock` +
//! nearest-living/villager-hostile sensors, `TargetState`,
//! `Navigation`, pathfinding (`find_path`/`smooth_path`/
//! `classify_column`), `random_pos` / `random_pos_away` /
//! `random_pos_towards`,
//! `turn_toward`, `Schedule::villager` (read directly by
//! entities — see the activity-mirror limit below), and —
//! since the 2026-12-16 adoption
//! (docs/ENTITIES_ADOPTION_GATE.md Gates A/B, Phase A+B) —
//! [`LookControl::tick_bedrock_moving`] /
//! [`LookControl::tick_bedrock_idle`] (head look in
//! `mob_physics`; body yaw stays local) and
//! [`MoveToTargetSink::tick_bedrock`] (repath signal in
//! `move_toward`; Phase B give-up IS effective: the same
//! goal is refused for a cooldown, a `random_pos_towards`
//! partial step is steered to, and a matching wander target
//! is cleared). Wave5 extends the same rule to the remaining
//! three: [`GoalSelector::tick_bedrock`],
//! [`Brain::tick_bedrock`] and [`Navigation::tick_bedrock`]
//! are each component's ONLY public tick entry (entities
//! shapes: `[f64; 3]` positions, `u64` server tick, `i32`
//! `time_of_day`); the former duplicate entries are deleted
//! or private (`GoalSelector::tick`/`tick_candidates`/
//! `sync_candidates`, `Brain::tick`/`forget_outdated`/
//! `update_activity_from_schedule`, `Navigation::tick`) so no
//! second, wrong-shaped or half tick can be wired by mistake
//! — in particular a brain tick can no longer expire memories
//! without advancing the schedule, and a goal tick can no
//! longer sync candidates and discard the stop events.
//! `LookControl`/`MoveToTargetSink` are `Clone` (+
//! `Copy`/`Default` respectively) so `Mob: Clone` survives
//! their `Mob` fields; `Brain`/`Navigation` are `Clone` too.
//!
//! Gate constants are single-sourced HERE as module-level
//! `BEDROCK_*` constants (the `LookControl::BEDROCK_*` /
//! `MoveToTargetSink::DEFAULT_*` associated constants are
//! aliases of them, not second copies). The wave5 call-site
//! debt is PAID in entities (audited 2026-12-16, grep of
//! entities.rs production code): look via the rate-free
//! `tick_bedrock_moving`/`tick_bedrock_idle` wrappers,
//! `SensorClock::bedrock`/`TargetState::bedrock` in
//! `Mob::new`, goal arbitration via `CandidateGoal::new` +
//! `GoalSelector::tick_bedrock` with the real tick/pos/
//! ground/water context (clone/stop-all reuse the last
//! tick's context via `stop_all_bedrock`), `locked` read
//! back from `locked_flags`, brain via `set_villager_schedule`
//! + `Brain::tick_bedrock` exactly once per mob tick inside
//! the entities wrapper, navigation via `set_path_nodes` /
//! `tick_bedrock` / `path_index`. Honest limits of that
//! wiring: the selector is a veto over a candidate set the
//! entities decision chain manufactures (Float + chain goal
//! + LookAt), not a vanilla goal chooser, and its stop
//! events are still discarded (`let _events`); sensors see
//! a pre-filtered candidate set (hostile-category +
//! survival/adventure players, real line-of-sight verdict);
//! brain look/attack memories mirror live state after the
//! selector instead of driving it, and `HurtBy` /
//! `NearestVisibleLivingEntities` /
//! `NearestVisibleAttackablePlayer` are likewise write-only
//! (no production reader; only `NearestHostile`,
//! `NearestVisiblePlayer` and `WalkTarget` are consumed);
//! brain activity/schedule does NOT drive behaviour either
//! — `Brain::tick_bedrock`'s schedule half only mirrors
//! `core.activity` into a wrapper string nobody reads
//! (villager behaviour reads `Schedule::villager` directly
//! elsewhere, the adult schedule is always installed so
//! baby Play is unreachable, and non-villager activity is
//! entities-local), so only its memory-expiry half is live;
//! the loot/equip cores that used to live in this file were
//! deleted as local duplicates — mob looting's single owner
//! is `horizon_gameplay::mob_looting` via
//! `entities::mob_loot_pickup` in every build; the
//! selector's disabled-flag mask IS live since the
//! 2026-12-16 entities adoption: entities `mob_ai`
//! recomputes `e.selector.disabled =
//! disabled_mask_bedrock(tag-inclusive leashed, real
//! holder, sitting, rider-on-rideable, goal.as_str())`
//! every tick before `e.selector.tick(...)`, the wrapper
//! passes `self.disabled` into `tick_bedrock` (clone
//! re-arbitration too), and a masked chain goal returns
//! `Desired::stop()` — goal-shaped, so leash-follow to a
//! holder, panic/flee, fuse, sleep and leashed combat
//! still run while tag-only-leash/sitting/ridden wander,
//! tempt, love and follow-owner are suppressed, and
//! clearing the state clears the mask next tick
//! (entities test `disabled_mask_wired_goal_shaped_in_
//! mob_ai` + the truth-table/tick tests here; NOT
//! phone-proven, and this lane ran no cargo); far/
//! playerless mobs do not tick at all behind
//! `mob_ai_enabled` + the simulation-distance
//! partition. Candidate for EXBY's phone test, not
//! vanilla/fixed/complete. (Corrections per
//! docs/SUPERVISOR_C2_MOB_AI_VERIFY.md §4/§7, audited
//! 2026-12-16.)
//!
//! OWED in entities.rs (this lane owns only this file, so
//! these are documented, not fixed here): (1) PAID
//! 2026-12-16: the look/attack memory writes call
//! `e.brain.core.mirror_look_target_bedrock(..)` /
//! `mirror_attack_target_bedrock(..)` (Option<EntityRef> in,
//! [`BEDROCK_LOOK_TARGET_TTL_TICKS`] /
//! [`BEDROCK_ATTACK_TARGET_TTL_TICKS`] read internally,
//! `None` erases; audited in entities `mob_ai`, no literal
//! TTL arms remain there). (2) `move_toward`
//! still reads the `e.nav.stuck` field — read
//! `e.nav.is_stuck()` like the `path_index()` mirror beside
//! it. (3) brain activity is a mirror, not a driver (see
//! above): either consume `core.activity` in villager
//! behaviour and delete the duplicate direct
//! `Schedule::villager` reads, or keep it labelled mirror
//! (adult schedule only, so Play never reaches it; piglin
//! hunt/rest stays entities-local). (4) PAID 2026-12-16:
//! the one goal-shaped `e.selector.disabled =
//! disabled_mask_bedrock(...)` assignment above is in
//! entities `mob_ai` (tag-inclusive leash, real holder
//! kept separate so tag-only follow-owner is not exempt,
//! sitting, rider only on a rideable) — never replace it
//! with a blanket `leashed||sitting||riding -> FLAG_MOVE`,
//! which would veto leash-follow, panic/flee, leashed
//! combat and the sit/sleep goal itself. Remaining owed
//! here is only (2)-(3) plus the callerless surfaces
//! below; the mask itself still needs EXBY's phone test.
//! Candidate-flag guard (2026-12-16 lane): `CandidateGoal`
//! fields are public, so a struct literal could bypass
//! `CandidateGoal::new`'s `FLAG_ALL` masking and carry
//! stray bits with no lock slot (a stray-only goal reads
//! back flags no mask/lock can ever match), plus a
//! spurious stop on every re-sync once the stored copy is
//! masked (masked != raw candidate flags).
//! The `Goal::flags` read-back now masks, and
//! `sync_candidates` compares masked-to-masked, so every
//! construction shape arbitrates identically; sane flags
//! are unchanged. Test-proven only in this lane (no cargo
//! run); production already constructs via `::new`.
//! Registry/Rng guards (2026-12-16 lane, after the
//! disabled-mask adoption above): `remove_all` now drops
//! removed names from the candidate registry, the same
//! stale-name fix `clear` already had -- without it, a
//! synced candidate removed by hand left its name
//! registered, so a stateful goal re-added under that
//! name was clobbered by the next candidate sync instead
//! of protected by it (the sync's own stale sweep already
//! retained the name away, so the live tick path is
//! unchanged); and `Rng::next_u64` re-seeds a zero state
//! to 1, since the public tuple field bypasses
//! `Rng::new`'s `seed | 1` and xorshift's zero fixed
//! point would draw 0 forever (every stroll/sink/goal
//! roll identical). Sane inputs are bit-identical;
//! production already seeds via `Rng::new`. Test-proven
//! only in this lane (no cargo run), not phone-proven.
//!
//! Internal single-sourcing (2026-12-16 lane): the live
//! ticks now route through their own helpers instead of
//! inline duplicates -- `TargetState::tick` reads its chase
//! position from `chase_pos`, `Navigation::tick_bedrock`
//! returns `waypoint()`, `MoveToTargetSink::stop` clears via
//! `reset()`. Next batch (same lane): `Path::same_as` (was zero
//! callers) now guards `Navigation::set_path` exactly as
//! vanilla `PathNavigation.moveTo` guards on `sameAs` -- an
//! identical repath keeps the waypoint index instead of
//! restarting at node 0 and walking the mob back over
//! nodes it already passed (speed + recompute stamps still
//! update, so the entities repath/token cadence is
//! unchanged; a different route
//! replaces as before, no second path owner; the guard
//! holds only while both paths are unfinished -- a
//! finished path re-issued identically restarts, else
//! `is_done` stuck true and the sink gave up on the fresh
//! repath instead of walking it);
//! `Vec3::dist` routes through `length()`,
//! `LookControl::tick_rates` through `is_active()`, and
//! `MoveToTargetSink` reads/clears its own state through
//! `running()`/`reset()` instead of poking `timed` fields.
//! Still callerless by design (entities-owned, wiring them
//! here would dual-drive): `Brain::set_unit` (no Unit
//! memory is written in production yet),
//! `Navigation::request_recompute`/`take_recompute_due`
//! (entities' `repath_tick`/`path_token` is the live
//! throttle; a second one here would fight it), and
//! `GoalSelector::running_names`,
//! `Brain::get_int`/`get_entities`/`memory_names`,
//! `Navigation::waypoint_array` (read-backs awaiting their
//! entities consumers). Invalid-input guards match the existing
//! `detection_range` rule (non-finite/non-positive follow
//! range holds no target; non-finite turn/look inputs hold
//! the angle instead of panicking in `clamp`/storing NaN
//! yaw; footprint cells clamp to 16 so an infinite width
//! cannot hang `find_path`; `Timed::begin` saturates at the
//! sink's i64::MAX tick clamp; `random_pos` ignores
//! non-finite scores). Public-field bypass batch
//! (2026-12-16 lane, same rule): `SensorClock::due`
//! re-clamps a zeroed public `interval` (was a
//! divide-by-zero panic), `TargetState::tick` clears
//! on an invalid follow range even when the target
//! was not observed (was held forever with
//! `must_see: false`), the speed guard is
//! single-sourced in `Navigation::set_path` so the
//! live `set_path_nodes` install cannot store a
//! NaN/zero modifier either (`set_path_bedrock`'s
//! duplicate guard deleted), a NaN look pitch limit
//! holds +-90 instead of panicking in `clamp`,
//! schedule entry starts normalise into the day like
//! `day_time`, `find_path`'s heuristic uses i64 diffs
//! and `max_fall` clamps to 256 (overflow/hang
//! guards), and `Path::advance` saturates. Sane-input
//! behaviour is unchanged except the `same_as` repath
//! guard above (vanilla);
//! none of this makes the mirror/activity limits above live.
//! Navigation-tick invalid inputs (2026-12-16 lane, same
//! rule, live `tick_bedrock`): a non-finite position
//! holds the current waypoint without advancing, clearing
//! `stuck`, or anchoring the stuck window on NaN/inf
//! (which read as "moved" every window and suppressed
//! the stuck verdict), the waypoint reach clamps the
//! width at the same 16 cells as `width_cells` (a huge
//! finite width ate the whole path in one tick, where
//! only an infinite one was guarded), and the tick
//! re-applies `set_path`'s speed guard to the public
//! `speed_modifier` field. Finite positions and widths
//! up to 16 are bit-identical; test-proven only in this
//! lane (no cargo run), not phone-proven.
//! Target-state invalid positions (2026-12-16 lane, same
//! rule, live `TargetState::acquire`/`tick` in entities):
//! a non-finite mob or seen-target position made the
//! follow-range distance NaN, so `dist > range` never
//! fired, a visible NaN snapshot refreshed the unseen
//! clock every tick, and the NaN was stored/mirrored as
//! the last-known chase position. Now `acquire` stores
//! no last-known position for a non-finite pos (the
//! target itself is kept for the unseen window), a tick
//! with a non-finite mob/seen position neither refreshes
//! the sighting clock nor overwrites last-known nor
//! passes the range check (the must-see window governs,
//! as for an unobserved target; an observed dead/invalid
//! target still clears at once), a non-finite last-known
//! poked through the public fields is dropped on tick,
//! and `chase_pos` never returns a non-finite position.
//! Finite positions are bit-identical; test-proven only
//! in this lane (no cargo run), not phone-proven.
//! Goal flag-change guard (2026-12-16 lane, same rule):
//! `CandidateGoal` flag changes already stop the running
//! goal in `sync_candidates`, but a stateful `Goal` whose
//! `flags()` changed between ticks kept its old flag
//! locks and never took the new ones -- the stale lock
//! blocked candidates for a flag it no longer claimed,
//! while its new flag ran unlocked beside a competitor.
//! `tick_state` now masks every goal's flags to
//! `FLAG_ALL` (the `CandidateGoal` read-back rule, for
//! any `Goal` impl) and stops a running goal whose
//! masked flags no longer match the locks it holds,
//! before arbitration, so it re-arbitrates under its
//! new flags the same tick exactly as a re-synced
//! candidate does; `stop_move_named_bedrock` reads the
//! same masked flags. Fixed-flag goals (all production
//! candidates) are bit-identical; test-proven only in
//! this lane (no cargo run), not phone-proven.
//! Node-evaluator adoption (2026-12-16 watchdog lane):
//! `classify_block` now prices the no-collision blocks
//! worldgen places (weeping/twisting/cave vines, spore
//! blossom, azalea bushes, small dripleaf, sea pickle,
//! frog spawn, propagule, amethyst buds/cluster, redstone
//! wire, unlit redstone torch, saplings, coral plants/
//! fans) OPEN instead of Blocked, and
//! `azalea_leaves_flowered` as Leaves -- live through
//! entities `find_path_wide` -> `find_path` -> adapter
//! `classify_column`, so routes cross vine/coral columns
//! and no longer cross flowering-azalea canopy. Name-only
//! limit unchanged: state-shaped blocks (big dripleaf
//! tilt, open/closed doors) still price by name alone.
//! Goal-stop adoption (2026-12-16 lane):
//! `GoalSelector::stop_named` (was zero production
//! callers) is now the stale-candidate stop inside
//! `sync_candidates`, i.e. inside `tick_bedrock`, whose
//! production caller is entities' `GoalSelector::tick`
//! every mob tick -- when the entities decision chain
//! drops a goal from its candidate set, that goal is
//! stopped and its flag locks freed through
//! `stop_named` before the same tick's arbitration, and
//! entities reads the effect back via `is_running` /
//! `locked_flags`. The duplicate hand-rolled
//! is_running-check + Stopped-event push in the sync is
//! deleted. Honest limits: entities still discards the
//! returned events (`let _events`), and production
//! candidates are `CandidateGoal`s whose `stop` hook is
//! a no-op, so no species stop hook fires today -- the
//! live effect is the stop/lock-freeing decision itself,
//! not a new behaviour. Leash/sit/ride named-stop surface
//! (same lane): `stop_named_bedrock` (entities-shaped
//! `stop_named`) and `stop_move_named_bedrock`
//! (`MoveStopReason::Leashed`/`LeashedToHolder`/
//! `Sitting`/`Riding`) stop, by name through
//! `stop_named`, only the running goals the
//! `disabled_mask_bedrock` truth table suppresses for
//! that reason — NOT every MOVE goal: panic/flee/fuse/
//! sleep and the non-MOVE goals survive every reason,
//! leash-follow survives `LeashedToHolder`, combat
//! survives either leash reason, while tag-only
//! `Leashed` still stops follow-owner (no holder to
//! follow); `FLAG_MOVE` is set in `disabled` until the
//! next tick overwrites it. The tick mask is likewise
//! goal-shaped for the always-exempt names: a mask
//! computed for the chain goal (e.g. sitting wander ->
//! `FLAG_MOVE`) does NOT stop a stale non-interruptable
//! Fuse/Sleep candidate riding in the same candidate
//! set, nor Float/LookAt, even though Fuse/Sleep carry
//! MOVE|LOOK — the one-assignment adoption in owed
//! item (4) is safe for those without entities shaping
//! a second mask. (Follow/combat stay conditional on
//! the state, so only the chain-goal mask decides them;
//! they are never stale candidates.) The named-stop
//! surface itself still has no entities caller and stays
//! test-proven only, but suppression no longer depends
//! on it: the per-tick mask (owed (4), PAID above) stops
//! a running masked goal in the same tick's arbitration
//! and keeps it stopped while the state holds, so the
//! one-shot transition call is optional, not owed.
//! Navigation `set_path` live surface (same lane):
//! `Navigation::set_path_bedrock(Option<&[[f64; 3]]>,
//! speed, now) -> bool` is the entities-shaped install --
//! `None`/empty stops (no route is a verdict, not "keep
//! the old path"), waypoints floor to nodes and install
//! through `set_path` (sameAs progress guard included),
//! non-finite waypoint stops, non-finite/non-positive
//! speed falls back to 1.0. PAID 2026-12-16 (audited
//! in entities `move_toward`'s A* hand-over):
//! `e.nav.set_path_bedrock(e.path.as_deref(), speed_mult,
//! now);` is the live install and the hand node
//! conversion + empty/`None` match are deleted there.
//! `partial`/`cost` stay lost until `find_path_wide`
//! returns the `Path` itself; then entities calls
//! `set_path` directly and the wrapper is deleted.
//! Still no production caller: `sense_nearest_wanted_item`
//! (entities' piglin GoToWantedItem still runs on the
//! string-keyed `wanted_item` brain memory written by the
//! loot pass — adopting the typed sensor must replace that
//! write+read in the same diff, never run beside it as a
//! second owner; 2026-12-16 lane: the sensor now RETURNS
//! `(EntityRef, Vec3)` instead of discarding the position
//! the walk-to behaviour needs, with deterministic
//! distance/id/is_player tie-breaking, so that swap no
//! longer loses the target point — test-proven only in
//! this lane, no cargo run, not live/phone-proven),
//! `MemoryRequirements` (via
//! `Brain::set_activity_if_possible`; no behaviour in
//! entities gates an activity switch on memories yet), and
//! the lane5 tail listed
//! at that section (`finalize_spawn`, `mob_dims`, `can_age_up`,
//! `saved_leash`, `rider_seat`, `SpawnReason`, `MobDamageKind`,
//! `LEASH_*`) — Horizon-copied cores awaiting their entities call
//! sites, kept deliberately, not wired. Deleted as a dead
//! duplicate: the warden anger scalar that used to live on
//! [`Brain`] (`warden_add_anger`/`warden_decay_anger`, zero
//! callers) — `mob_hostile` declares entities' `e.brain.anger`
//! the single anger owner, so a second anger state here could
//! only drift or resurrect spent anger.
//! Baby-Play activity driver (2026-12-16 lane, adoption-
//! ready surface, NOT adopted):
//! `Brain::tick_villager_bedrock(baby, time_of_day)`
//! `-> &'static str` is the
//! one-call villager brain tick entities should swap to
//! (owed swap spelled out on the method): it ensures the
//! installed schedule is exactly `Schedule::villager
//! (baby)` -- installing when absent, swapping on the
//! baby/adult flip, replacing a poked schedule, leaving
//! a correct one unallocated-untouched -- then delegates
//! to `tick_bedrock` exactly once (expiry + schedule in
//! one entry, no second half-tick) and returns the
//! entities activity string with "play" preserved. It
//! exists because entities' current lazy adult-only
//! install + Work/Meet/Rest/`_ => "idle"` match makes
//! baby Play unreachable in the brain mirror and actively
//! mislabels a baby at 3000 as "work" while villager
//! behaviour (`villager_activity(e.baby, ..)`) already
//! plays; the schedule tables are single-sourced in
//! `Schedule` so the installed-check allocates nothing.
//! Until entities threads `e.baby` in and makes the swap,
//! nothing here is live: the mirror limits and owed item
//! (3) above stand unchanged, and behaviour still reads
//! the schedule directly. Test-proven only in this lane
//! (no cargo run), not phone-proven.
//! Look/turn finite recovery (2026-12-16 lane, live
//! `turn_toward` + `LookControl::tick_bedrock` in
//! entities `mob_physics`): a non-finite current angle
//! was "held" by `turn_toward`, but holding NaN/inf is
//! the poison itself -- entities stores the result as
//! body/head yaw, so every later turn read NaN back and
//! held it again; opposite-extreme finite angles also
//! overflowed the raw difference to a NaN wrap. Now a
//! non-finite current recovers to 0 and turns from
//! there, the overflow path wraps the operands first,
//! and `tick_bedrock` recovers a non-finite head
//! yaw/pitch to 0 at its boundary instead of returning
//! it (`inf.rem_euclid(360)` is NaN) for entities to
//! store. Undefined look direction holds too: a target
//! at the mob's own xz (directly above/below) has no
//! yaw, but `atan2(0, 0)` invented due south and the
//! idle head (and body following it) turned there,
//! while a target at the eye itself invented a level
//! pitch; yaw now holds on a negligible horizontal
//! offset (pitch still chases the vertical) and pitch
//! holds when the whole offset is negligible, caller
//! clamp still applied. Finite angles with a real
//! horizontal offset are bit-identical; test-proven
//! only in this lane (no cargo run), not phone-proven.
//! Nearest-attackable invalid range (2026-12-16 lane,
//! live via entities' sensor tick, which passes a
//! sane 24.0 today): `nearest_attackable` now returns
//! `None` for a non-finite/non-positive follow range
//! instead of acquiring a co-located candidate through
//! the collapsed zero detection range (`0 <= 0`), and
//! its equal-distance tie-break gains the `is_player`
//! leg the other sensors already had, so a mob/player
//! runtime-id collision no longer resolves by input
//! order. Sane ranges and distinct ids are unchanged;
//! test-proven only in this lane (no cargo run), not
//! phone-proven.
//! Walk-target invalid inputs (2026-12-16 lane, live
//! via entities' `set_walk_target` + sink tick in
//! `move_toward`, which pass sane values today): a
//! non-finite mob position floored NaN to block 0, so
//! a walk target near the origin read as REACHED and
//! the sink erased it as a false arrival; a negative
//! `close` was never reached even standing on the
//! target (sink ran to timeout/give-up instead of
//! arrival), and a NaN/non-positive `speed` was stored
//! verbatim for the next reader. `WalkTarget::new`
//! and the `Brain::walk_target` read-back (the sink's
//! only read, so a struct literal / raw
//! `MemoryValue::Walk` cannot bypass it) now
//! normalise speed to the navigation fallback 1.0
//! and `close` to >= 0, `reached` is false for a
//! non-finite position, and the sink tick holds its
//! state untouched on a non-finite position (no false
//! arrival erase, no spurious arm/repath -- the
//! `Navigation::tick_bedrock` hold rule). Sane targets
//! and finite positions are bit-identical; test-proven
//! only in this lane (no cargo run), not phone-proven.
//! SameAs stuck window + node-evaluator tail (2026-12-17
//! lane, live via entities `move_toward` ->
//! `set_path_bedrock`/`tick_bedrock`/`is_stuck` and
//! `find_path_wide` -> `classify_column`): an identical
//! repath kept the waypoint index but still cleared the
//! stuck anchor/verdict, so a mob wedged on a route that
//! the sink/entities re-issued inside the 100-tick stuck
//! window re-anchored every repath and `is_stuck` never
//! fired -- the Phase B give-up that reads it was
//! unreachable for exactly the wedged mob, however long
//! it pushed. The sameAs branch now preserves the stuck
//! anchor, window start and verdict (it is the same
//! attempt, like the preserved index); a different route
//! still resets them, and speed/recompute stamps still
//! update on every install. `classify_block` also prices
//! `bamboo` (stalk: no collision, walked through) and
//! `resin_clump` (1.21.50 pale-garden growth on logs, no
//! collision like glow lichen) OPEN instead of Blocked,
//! so routes cross bamboo jungle / resin-clump columns
//! instead of treating them as walls; `bamboo_block`
//! stays solid (exact-name arm). Test-proven in this
//! lane, not phone-proven.
//! Portal node-evaluator tail (2026-12-17 lane, live via
//! entities `find_path_wide` -> `classify_column`):
//! `classify_block` prices the no-collision portal
//! blocks (`portal`/`nether_portal`, `end_portal`,
//! `end_gateway` -- entities' NON_SOLID_BLOCKS already
//! lists all three Bedrock ids) OPEN instead of Blocked,
//! so a route can cross a nether-portal plane instead of
//! treating it as a wall, and air over an end portal /
//! gateway reads Open (a drop in) instead of Walkable
//! ground. The solid `end_portal_frame` stays Blocked
//! at feet / Walkable below. Test-proven in this lane
//! (no cargo run), not phone-proven.

//! A* acceleration (2026-12-18 lane, live via entities
//! `find_path_wide` -> `find_path`): priced-node and
//! resolved-column results are now cached per search
//! beside the existing column-type cache (a cell was
//! re-priced -- footprint + 24-cell neighbour scan -- by
//! every parent and again by the diagonal corner-cut
//! checks), the search maps use a local FxHash-style
//! hasher instead of SipHash, neighbours use a stack
//! buffer instead of a fresh Vec per expansion, profile
//! scalars/malus values are hoisted out of the per-cell
//! closures, and `PathProfile::malus` skips the override
//! hash when no overrides are set. Behaviour-identical:
//! same routes, costs and malus values (pinned by
//! `tests_bh_astar_accel`, which counts sky queries to
//! prove each cell is priced once). Test-proven in this
//! lane (no cargo run), not phone-proven.
//!
//! Goal/brain acceleration (2026-12-18 lane, live via
//! entities' per-mob `GoalSelector::tick_bedrock` +
//! `Brain`): candidate verdicts now refresh the boxed
//! `CandidateGoal` in place instead of freeing and
//! re-boxing every candidate on every tick, the stale
//! sweep and the priority order run without a fresh
//! `Vec` (stack insertion sort up to 16 goals, the old
//! stable sort above that), sync + arbitration share one
//! event `Vec`, and brain memories use the same local
//! FxHash-style hasher as the A* maps instead of SipHash
//! (keys are the closed `MemoryKind` set; iteration
//! order is unobservable -- expiry is order-free and
//! `memory_names` sorts). Behaviour-identical: same
//! starts/stops/events, same stable priority order,
//! same memory semantics (pinned by
//! `tests_bh_goal_accel`, which checks the boxed goal
//! pointer survives a refresh). Test-proven in this
//! lane (no cargo run), not phone-proven.
//!
//! Thin-block column fix (2026-12-18 lane, live via
//! entities `find_path_wide` -> `find_path` ->
//! adapter `classify_column`): a rail, cocoa, trapdoor,
//! lily pad or fence gate at feet sealed its column
//! for every 2-tall mob, because the HEAD cell (air
//! over that thin block) priced Walkable (rail/cocoa/
//! lily pad), Blocked (gate/door) or DangerTrapdoor
//! (trapdoor) and the headroom check read all three
//! as a solid head -- so an open pen gate, a rail
//! crossing and a lily-pad step were walls despite
//! their feet types pricing passable. Air over a thin
//! passable block now keeps that block's type in
//! `classify_column` (malus 0 either way at feet; a
//! door/gate-top node still needs `can_pass_doors`,
//! as the through node does) and DangerTrapdoor joins
//! the passable headroom types. Solid headroom still
//! rejects. Test-proven in this lane (no cargo run),
//! not phone-proven.
//!
//! Bars/pane fence pricing + sensor distance reuse
//! (2026-12-18 lane, live via entities `find_path_wide`
//! -> `find_path` -> adapter `classify_column`, and the
//! sensor tick -> `nearest_attackable`): iron bars and
//! glass panes are FENCE in vanilla's node evaluator
//! (the same thin-barrier family as fences/walls), but
//! `classify_block` had no arm for them, so they fell to
//! Blocked at feet and -- the live defect -- air over
//! them priced Walkable, so a ground mob stepped up and
//! pathed across the top of an iron-bars / glass-pane
//! barrier line exactly as it once crossed fence lines
//! and leaf canopies. `iron_bars` and `*_pane` now price
//! Fence, so the column over them is Fence too (malus
//! -1, no node on top). `nearest_attackable` also
//! computes each candidate's squared distance once and
//! carries it into the `min_by` tie-break instead of
//! recomputing both sides' distances on every
//! comparison (the other sensors already did this);
//! same verdicts, same tie-breaks. Test-proven in this
//! lane (no cargo run), not phone-proven.
//!
//! Classify fast arm + beetroot id (2026-12-18 lane,
//! live via entities `find_path_wide` -> adapter
//! `classify_column` -> `classify_block`, twice per
//! priced cell): the terrain solids that fill almost
//! every priced column (stone/dirt/grass_block and
//! kin) had no arm, so each one fell through the
//! whole ~150-pattern match plus every suffix guard
//! just to reach the Blocked default; they now match
//! one early arm right after air, with the identical
//! Blocked verdict (air over them still Walkable).
//! The crop arm also gains the Bedrock singular
//! `beetroot` beside Java `beetroots` (block_tick
//! already accepts both): a beetroot field priced
//! Blocked at feet, so the live A* treated it as a
//! wall while wheat/carrot/potato fields were
//! walk-through. Test-proven in this lane (no cargo
//! run), not phone-proven.
//!
//! Bedrock bare-id classify tail (2026-12-18 lane,
//! live via entities `find_path_wide` -> adapter
//! `classify_column` -> `classify_block`): the carpet /
//! sapling / coral-plant arms are Java-shaped suffixes
//! (`*_carpet`, `*_sapling`, `*_coral*`), but the
//! Bedrock ids carry the type/colour in block state
//! under the bare names `carpet`, `sapling`, `coral`,
//! `coral_fan` and `coral_wall_fan` -- exactly the
//! `button`/`pressure_plate` shape fixed earlier --
//! so each fell to Blocked at feet and air over it
//! priced Walkable, sealing its column for every
//! 2-tall mob (a village-house carpet, a planted
//! sapling and a reef coral plant were all walls).
//! The bare ids now price Open like their suffixed
//! kin, as does `underwater_torch` (the Bedrock
//! torch-in-water id, missing from the torch list);
//! `coral_block` stays solid. Test-proven in this
//! lane (no cargo run), not phone-proven.
//!
//! Amphibian air-column resolve (2026-12-18 lane,
//! live via entities `find_path_wide` -> `find_path`):
//! the neighbour resolve rejected Open feet (air over
//! air) only for Ground/WallClimber, so an Amphibious
//! profile (frog) resolved the air column over a
//! chasm at the same level and pathed straight across
//! it on floating nodes, even though the vertical
//! move already refuses amphibian air columns on
//! land. Amphibious now joins the Open rejection;
//! Water/WaterBorder/Walkable feet resolve exactly as
//! before, so pond entry/exit and land walking are
//! unchanged, and Flying/Water profiles are untouched.
//! Test-proven in this lane (no cargo run), not
//! phone-proven.
//!
//! Waterlogged-plant node pricing (2026-12-18 lane,
//! live via entities `find_path_wide` -> `find_path`
//! -> adapter `classify_column`): kelp, seagrass and
//! bubble column are permanently waterlogged in
//! vanilla (water fluid state), so the node evaluator
//! prices them WATER, but `classify_block` priced
//! them Open with the dry no-collision decoration --
//! a kelp/seagrass column over sand therefore read
//! Walkable at feet, which a pure water mob's node
//! check rejects, so fish could not path at seabed
//! level through a kelp forest or seagrass bed (a
//! bubble column over magma likewise read
//! DangerOther, not the water node), while a ground
//! mob priced the submerged column at malus 0
//! instead of water's 8. They now price Water (Java
//! `kelp_plant` included); air over them is
//! WaterBorder via `classify_column`, exactly as air
//! over water, and dry decoration is unchanged.
//! Test-proven in this lane (no cargo run), not
//! phone-proven.
//!
//! Drop-scan linearisation (2026-12-18 lane, live via
//! entities `find_path_wide` -> `find_path`): the
//! neighbour resolve's fall-clear check rescanned the
//! whole `p.y + 1..y` range for every drop depth, so
//! one unresolved cliff/chasm column cost
//! O(max_fall^2) type-cache lookups (the 256 clamp
//! still allowed ~32k per column) even though each
//! deeper landing adds exactly one new cell to the
//! fall range. The check is now incremental -- only
//! the newly entered cell is priced, and once a
//! blocking cell is in the range every deeper landing
//! contains it too, so the scan breaks instead of
//! re-proving the same clip at every depth.
//! Behaviour-identical: same landing, same
//! ledge-clip rejection, same `max_fall` boundary
//! (pinned by `tests_bh_drop_scan_linear`).
//! Test-proven in this lane (no cargo run), not
//! phone-proven.
//!
//! Smooth-path in-place compaction (2026-12-18 lane,
//! live via the pathfinding surface above):
//! `smooth_path` built a fresh `Vec` (`to_vec` of the
//! walked prefix plus a push per kept node) and freed
//! the old node buffer on every call, even though the
//! kept nodes are a subsequence of the existing list
//! in the same order. It now compacts in place with a
//! write cursor that never passes the read cursor
//! (kept nodes only move to earlier slots, so no
//! unread node is overwritten) and truncates -- no
//! allocation, same buffer/capacity. Behaviour-
//! identical: same kept nodes, same preserved index,
//! same `partial`/`cost`, same short/empty/finished
//! early return (pinned by
//! `tests_bh_smooth_in_place`, which checks the node
//! buffer pointer survives). Test-proven in this
//! lane (light test), not phone-proven.
//!
//! Legacy aux-plant classify tail (2026-12-18 lane,
//! live via entities `find_path_wide` -> adapter
//! `classify_column` -> `classify_block`): the
//! aux-carrying Bedrock plant ids `double_plant`,
//! `red_flower`, `yellow_flower` and `tallgrass`
//! (registry aux tables: every variant is a plant
//! already priced Open under its Java name) and the
//! dead-coral-fan id `coral_fan_dead` (the
//! `_coral_fan` suffix never matches its `_dead`
//! tail) fell to Blocked at feet, so air over them
//! priced Walkable and the column sealed for every
//! 2-tall mob -- a sunflower/red-flower/tall-grass
//! strip was a wall to the live A*, the same defect
//! the `deadbush`/`reeds`/`grass` lane fixed for the
//! non-aux legacy ids. They now price Open;
//! `coral_block`/`grass_block` stay solid.
//! Test-proven in this lane (light test), not
//! phone-proven.
//!
//! A* stored-heuristic pop (2026-12-18 lane, live via
//! entities `find_path_wide` -> `find_path`): every
//! heap pop recomputed `heuristic(cur)` -- an i64-diff
//! + `sqrt` -- even though that exact value was
//! already computed when the node was pushed (it is
//! half of its `f`). `OpenNode` now carries the `h`
//! it was pushed with and the pop reads it back, so
//! a search pays one heuristic per push instead of
//! one per push plus one per pop (stale pops
//! included). Behaviour-identical: the stored value
//! is bit-for-bit the recomputed one (same closure,
//! same inputs), so stale-entry rejection, the
//! closest-node partial tracking and every path/cost
//! are unchanged (pinned by
//! `tests_bh_astar_stored_h`). Test-proven in this
//! lane (light test), not phone-proven.
use std::collections::{hash_map::Entry, BinaryHeap, HashMap};
use std::cmp::Ordering;

// ---------------------------------------------------------------------------
// Value types: Horizon's own (horizon-core geometry/position), single
// owner. The local Vec3/BlockPos structs that duplicated them are
// deleted; only the mob-specific helper names live on as extension
// traits delegating to the Horizon methods.
// ---------------------------------------------------------------------------

pub use horizon_core::geometry::Vec3;
pub use horizon_core::position::BlockPos;

pub trait Vec3MobExt {
    fn add(self, o: Vec3) -> Vec3;
    fn sub(self, o: Vec3) -> Vec3;
    fn length_sqr(self) -> f64;
    fn dist_sqr(self, o: Vec3) -> f64;
    /// Guarded squared distance (true f64 diffs; Vec3 twin of
    /// the BlockPos trait method, for pos fields now Vec3).
    fn dist_sqr_guarded(self, o: Vec3) -> f64;
    fn dist(self, o: Vec3) -> f64;
    fn horizontal_dist(self, o: Vec3) -> f64;
    fn block_pos(self) -> BlockPos;
    fn from_array(a: [f64; 3]) -> Vec3;
    fn to_array(self) -> [f64; 3];
}
impl Vec3MobExt for Vec3 {
    fn add(self, o: Vec3) -> Vec3 { self.add_vector(o) }
    fn sub(self, o: Vec3) -> Vec3 { self.subtract(o) }
    fn length_sqr(self) -> f64 { self.length_squared() }
    fn dist_sqr(self, o: Vec3) -> f64 { self.distance_squared(o) }
    fn dist_sqr_guarded(self, o: Vec3) -> f64 { self.distance_squared(o) }
    fn dist(self, o: Vec3) -> f64 { self.distance(o) }
    fn horizontal_dist(self, o: Vec3) -> f64 {
        self.subtract(o).horizontal_distance()
    }
    fn block_pos(self) -> BlockPos {
        // Horizon direct call: Java `Mth.floor` semantics.
        BlockPos::new(
            horizon_core::jmath::floor_i32(self.x),
            horizon_core::jmath::floor_i32(self.y),
            horizon_core::jmath::floor_i32(self.z),
        )
    }
    /// entities.rs `DVec3` (`[f64; 3]`) interop, no dependency.
    fn from_array(a: [f64; 3]) -> Vec3 { Vec3::new(a[0], a[1], a[2]) }
    fn to_array(self) -> [f64; 3] { self.components() }
}

pub trait BlockPosMobExt {
    /// Saturating offset: extreme saved coords must not wrap to the
    /// opposite world edge (Horizon's inherent `offset` wraps, Java
    /// style; mob pathing keeps the saturating guard).
    fn offset_saturating(self, dx: i32, dy: i32, dz: i32) -> BlockPos;
    fn manhattan(self, o: BlockPos) -> i32;
    /// Guarded squared distance via true `f64` centre differences:
    /// extreme saved coords stay far apart instead of wrapping to
    /// adjacent. Not named `dist_sqr`: the inherent vanilla
    /// `BlockPos::dist_sqr` (Java wrapping `int` differences) shadows
    /// a same-named trait method at every call site.
    fn dist_sqr_guarded(self, o: BlockPos) -> f64;
}
impl BlockPosMobExt for BlockPos {
    fn offset_saturating(self, dx: i32, dy: i32, dz: i32) -> BlockPos {
        BlockPos::new(
            self.x.saturating_add(dx),
            self.y.saturating_add(dy),
            self.z.saturating_add(dz),
        )
    }
    fn manhattan(self, o: BlockPos) -> i32 {
        let d = (i64::from(self.x) - i64::from(o.x)).abs()
            + (i64::from(self.y) - i64::from(o.y)).abs()
            + (i64::from(self.z) - i64::from(o.z)).abs();
        d.min(i64::from(i32::MAX)) as i32
    }
    fn dist_sqr_guarded(self, o: BlockPos) -> f64 {
        self.bottom_center().dist_sqr(o.bottom_center())
    }
}

/// Deterministic xorshift64* — goals/sensors draw from the mob's own
/// random in vanilla; a seeded value type keeps tests reproducible
/// and avoids a rand dependency. Seed per mob (runtime id ^ world seed).
#[derive(Clone, Copy, Debug)]
pub struct Rng(pub u64);
impl Rng {
    pub fn new(seed: u64) -> Self { Self(seed | 1) }
    pub fn next_u64(&mut self) -> u64 {
        // The tuple field is public, so `Rng(0)` (or a
        // later `rng.0 = 0`) bypasses `new`'s `seed | 1`;
        // zero is xorshift's fixed point and would draw 0
        // forever. Re-seed to 1, exactly `Rng::new(0)`'s
        // state, so the sequence matches the constructor.
        let mut x = if self.0 == 0 { 1 } else { self.0 };
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// `RandomSource.nextInt(bound)`, bound > 0.
    pub fn next_int(&mut self, bound: i32) -> i32 {
        if bound <= 0 { return 0; }
        (self.next_u64() % bound as u64) as i32
    }
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn chance(&mut self, p: f64) -> bool { self.next_f64() < p }
    /// Inclusive duration draw (`Behavior` end time: min..=max).
    pub fn duration(&mut self, min: i32, max: i32) -> i32 {
        if max <= min { min } else { min.saturating_add(self.next_int(max.saturating_sub(min).saturating_add(1))) }
    }
}

/// `Goal.reducedTickDelay`: non-every-tick goals poll at half rate.
pub fn reduced_tick_delay(ticks: i32) -> i32 { let t = ticks.max(0); t / 2 + t % 2 }

// ---------------------------------------------------------------------------
// Goal selector (Horizon goals.rs GoalSelector, adapted)
// ---------------------------------------------------------------------------

pub const FLAG_MOVE: u8 = 1;
pub const FLAG_LOOK: u8 = 2;
pub const FLAG_JUMP: u8 = 4;
pub const FLAG_TARGET: u8 = 8;
/// Number of goal flag locks (`[MOVE, LOOK, JUMP, TARGET]`).
pub const FLAG_COUNT: usize = 4;
/// Every goal flag bit.
pub const FLAG_ALL: u8 = FLAG_MOVE | FLAG_LOOK | FLAG_JUMP | FLAG_TARGET;

// ---------------------------------------------------------------------------
// Bedrock gate constants: the SINGLE SOURCE for the rates/windows
// entities ticks with (docs/ENTITIES_ADOPTION_GATE.md Gates A/B).
// Associated constants on the component types alias these; call
// sites must use these (or the rate-free `tick_bedrock_moving` /
// `tick_bedrock_idle` wrappers), never re-typed literals — a
// literal that drifts from here silently changes mob behaviour
// with no test failing. Owed literal replacements are listed in
// the module header.
// ---------------------------------------------------------------------------

/// Gate A branch B: moving head-yaw step, deg/tick.
pub const BEDROCK_MOVING_YAW_STEP: f64 = 40.0;
/// Gate A branch D: idle head-yaw step, deg/tick.
pub const BEDROCK_IDLE_YAW_STEP: f64 = 30.0;
/// Gate A branches B/D: pitch step, deg/tick (discarded in B).
pub const BEDROCK_PITCH_STEP: f64 = 15.0;
/// Gate A branches B/D: pitch clamp, degrees (+-60, not
/// vanilla +-90).
pub const BEDROCK_PITCH_LIMIT: f64 = 60.0;
/// Look target hold after `set_look_at_array`, ticks.
pub const BEDROCK_LOOK_HOLD_TICKS: i32 = 20;
/// Gate B: vanilla `MoveToTargetSink(150, 250)` duration bounds.
pub const BEDROCK_SINK_MIN_TICKS: i32 = 150;
pub const BEDROCK_SINK_MAX_TICKS: i32 = 250;
/// Brain sensor scan interval entities staggers per mob, ticks.
pub const BEDROCK_SENSOR_INTERVAL_TICKS: u64 = 10;
/// Must-see target unseen-memory window, ticks.
pub const BEDROCK_TARGET_UNSEEN_TICKS: u64 = 60;
/// Navigation recompute throttle window, ticks.
pub const BEDROCK_NAV_RECOMPUTE_TICKS: u64 = 20;
/// Navigation stuck-check window, ticks.
pub const BEDROCK_NAV_STUCK_WINDOW_TICKS: u64 = 100;
/// Ticks per day; `time_of_day` wraps at this (schedule math).
pub const BEDROCK_DAY_TICKS: i64 = 24000;
/// Look-target memory TTL entities writes each tick, ticks.
pub const BEDROCK_LOOK_TARGET_TTL_TICKS: i64 = 20;
/// Attack-target memory TTL entities writes each tick, ticks.
pub const BEDROCK_ATTACK_TARGET_TTL_TICKS: i64 = 40;
/// Vanilla `maxDistanceToWaypoint = width * 0.75` factor.
pub const BEDROCK_NAV_WAYPOINT_REACH_FACTOR: f64 = 0.75;
/// Waypoint reach floor for narrow mobs, blocks.
pub const BEDROCK_NAV_WAYPOINT_MIN_REACH: f64 = 0.5;
/// Waypoint vertical tolerance when advancing, blocks.
pub const BEDROCK_NAV_WAYPOINT_Y_TOLERANCE: f64 = 1.5;
/// Movement under this over the stuck window counts as stuck.
pub const BEDROCK_NAV_STUCK_MIN_MOVE: f64 = 0.5;
/// Nearest-wanted-item sensor radius, blocks.
pub const BEDROCK_WANTED_ITEM_RANGE: f64 = 32.0;
/// Random-position candidate draws per stroll/flee pick.
pub const BEDROCK_RANDOM_POS_ATTEMPTS: usize = 10;

/// What a goal may read during a tick. Species lanes extend behaviour
/// through their own goal structs holding state; the selector only
/// needs this snapshot plus the brain (passed separately by wiring
/// code that owns both — goals that need memories read them in
/// `can_use` via state refreshed by sensors, as in vanilla where
/// goals query the mob/brain directly).
pub struct GoalCx<'a> {
    pub now: u64,
    pub pos: Vec3,
    pub on_ground: bool,
    pub in_water: bool,
    pub rng: &'a mut Rng,
}
impl<'a> GoalCx<'a> {
    /// Entities-shaped context (`[f64; 3]` pos, real server tick).
    /// Call sites should build the context through here instead
    /// of struct literals with placeholder `now: 0`/zero pos, so
    /// goals that read tick/pos (interval polls, stroll origin)
    /// see the mob's actual state and future fields land in one
    /// constructor, not every literal.
    pub fn bedrock(
        now: u64,
        pos: [f64; 3],
        on_ground: bool,
        in_water: bool,
        rng: &'a mut Rng,
    ) -> Self {
        Self { now, pos: Vec3::from_array(pos), on_ground, in_water, rng }
    }
}

pub trait Goal: std::fmt::Debug + Send {
    fn name(&self) -> &'static str;
    fn flags(&self) -> u8;
    fn can_use(&mut self, cx: &mut GoalCx) -> bool;
    fn can_continue(&mut self, cx: &mut GoalCx) -> bool { self.can_use(cx) }
    /// A non-interruptable running goal (creeper swell, guardian
    /// beam) holds its flags against every candidate.
    fn interruptable(&self) -> bool { true }
    /// `requiresUpdateEveryTick`.
    fn every_tick(&self) -> bool { false }
    fn start(&mut self, _cx: &mut GoalCx) {}
    fn stop(&mut self, _cx: &mut GoalCx) {}
    fn tick(&mut self, _cx: &mut GoalCx) {}
    /// `RandomStrollGoal.trigger`: next `can_use` skips its interval draw.
    fn trigger(&mut self) {}
    /// Guardian attack goal triggers stroll when it stops.
    fn strolls_on_stop(&self) -> bool { false }
    /// Absorb this tick's candidate verdict in place,
    /// returning whether it was taken. Only
    /// [`CandidateGoal`] does: the selector syncs fresh
    /// verdicts every mob tick, and replacing its box
    /// each time was a heap alloc + free per candidate
    /// per tick for a plain-data struct. Stateful goals
    /// keep the default `false`, so the selector falls
    /// back to replacing the box exactly as before if
    /// one ever sits under a synced candidate name.
    fn refresh_candidate(&mut self, _cand: CandidateGoal) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalEvent {
    Started(&'static str),
    Stopped(&'static str),
}

/// Why entities asks the selector to stop the mob's movement
/// goals by name (see
/// [`GoalSelector::stop_move_named_bedrock`]): a leashed,
/// sitting or riding mob must not keep wandering/following
/// under its own MOVE goals. The reason selects the row of
/// the [`disabled_mask_bedrock`] truth table the stop is
/// judged by, so the reasons do NOT all stop the same
/// goals: `Leashed` is the tag-only leash (no real holder,
/// so follow-owner stops but combat survives) and
/// `LeashedToHolder` is a real holder (leash-follow and
/// combat both survive); the always-exempt goals
/// (panic/flee/fuse/sleep, non-MOVE) survive every reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveStopReason {
    Leashed,
    LeashedToHolder,
    Sitting,
    Riding,
}
impl MoveStopReason {
    pub fn as_str(self) -> &'static str {
        match self {
            MoveStopReason::Leashed => "leashed",
            MoveStopReason::LeashedToHolder => "leashed_to_holder",
            MoveStopReason::Sitting => "sitting",
            MoveStopReason::Riding => "riding",
        }
    }
    /// `(leashed, leash_holder, sitting, riding)` for
    /// [`disabled_mask_bedrock`]: the single mapping from
    /// reason to truth-table row.
    fn mask_state(self) -> (bool, bool, bool, bool) {
        match self {
            MoveStopReason::Leashed => (true, false, false, false),
            MoveStopReason::LeashedToHolder => (true, true, false, false),
            MoveStopReason::Sitting => (false, false, true, false),
            MoveStopReason::Riding => (false, false, false, true),
        }
    }
}

/// Goals no leash/sit/ride state ever masks (the
/// always-exempt row of [`disabled_mask_bedrock`]):
/// survival (panic/flee), self-state (fuse/sleep) and the
/// non-MOVE concurrent goals (float/look_at/idle).
/// Single-sourced so the mask helper, the tick's
/// effective mask and the named stop cannot drift: a
/// `FLAG_MOVE` mask computed for the chain goal must not
/// stop a stale Fuse/Sleep (MOVE|LOOK) candidate in the
/// same set.
fn disabled_mask_exempt_always(goal_name: &str) -> bool {
    matches!(goal_name,
        "panic" | "flee" | "fuse" | "sleep" | "float"
        | "look_at" | "idle")
}

/// THE selector disabled mask for one tick (owed item (4)
/// in the module header, PAID in entities; single driver
/// for the leash/sit/
/// ride suppression, so entities, `stop_move_named_bedrock`
/// and the tests all read the same truth table instead of
/// re-deriving it): `leashed` is tag-inclusive (holder or
/// the `velors:leashed` tag), `leash_holder` is the real
/// holder alone -- the two differ exactly for a tag-only
/// leash, whose follow-owner goal must stay suppressed
/// (only follow TO a holder is leash-follow). Leashed /
/// sitting / ridden mobs do not
/// run MOVE goals (wander, tempt, love, follow-owner,
/// combat-while-sitting-or-ridden), while Float (JUMP)
/// and LookAt (LOOK) keep running -- disabling MOVE alone
/// leaves a sitting mob bobbing in water and tracking
/// with its head, the vanilla shape. Exemptions are
/// goal-shaped because entities' decision chain has
/// already chosen this tick's goal (`goal_name` is its
/// `Goal::as_str()` name) and several MOVE goals are the
/// CORRECT response to these states: panic/flee (a
/// leashed or sitting mob still panics), fuse (a lead
/// does not defuse a swell), sleep (the sit/sleep goal
/// must not veto itself), follow while held by a real
/// leash holder and nothing else (leash-follow IS the
/// held mob's job; a tag-only leash has no holder to
/// follow, so follow-owner stays masked, and a sitting
/// or ridden mob follows nobody), and combat while merely
/// leashed (a lead constrains position, it does not
/// disable attack AI; sitting/ridden still suppress it).
/// Combined states resolve to the stricter column
/// (sitting+leashed follow and ridden+leashed combat are
/// masked). An unknown goal name is suppressible
/// (fail-closed: the chain's name set is closed, so an
/// unknown name is a wander-like goal this table has not
/// exempted, never a survival goal). No state, no mask.
/// Live caller: entities `mob_ai` recomputes this from
/// live leash/sit/ride state every tick into
/// `e.selector.disabled`, which the wrapper forwards to
/// [`GoalSelector::tick_bedrock`]; a masked chain goal
/// stops movement that tick. Honest limit: code-live and
/// unit-tested on both sides, not phone-proven.
pub fn disabled_mask_bedrock(
    leashed: bool,
    leash_holder: bool,
    sitting: bool,
    riding: bool,
    goal_name: &str,
) -> u8 {
    // A real holder IS a leash even if the caller forgot
    // the tag-inclusive half; never let the two disagree
    // into an unmasked wander.
    let leashed = leashed || leash_holder;
    if !leashed && !sitting && !riding {
        return 0;
    }
    match goal_name {
        // Never vetoed by the mask: survival + self-state
        // goals, and the non-MOVE concurrent goals.
        _ if disabled_mask_exempt_always(goal_name) => 0,
        // Leash-follow only to a real holder, and only
        // while the leash is the ONLY state holding the
        // mob: tag-only follow is follow-owner, masked.
        "follow" if leash_holder && !sitting && !riding => 0,
        // Leashed combat (tag-inclusive) only while the
        // leash is the ONLY state holding the mob.
        "combat" if leashed && !sitting && !riding => 0,
        _ => FLAG_MOVE,
    }
}

struct Wrapped {
    priority: i32,
    goal: Box<dyn Goal>,
    running: bool,
}
impl std::fmt::Debug for Wrapped {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("Wrapped")
            .field("priority", &self.priority)
            .field("goal", &self.goal.name())
            .field("running", &self.running)
            .finish()
    }
}

/// Vanilla/Horizon arbitration: lower priority number wins; a
/// candidate starts only if every flag it needs is free or held by
/// an interruptable goal of strictly lower priority (which it then
/// stops). Running goals whose `can_continue` fails — or whose flags
/// were disabled — stop first, freeing their locks. (The
/// leashed/sitting/riding-disables-MOVE use is live:
/// entities recomputes `disabled` from
/// [`disabled_mask_bedrock`] every tick, see module
/// header; always-exempt goals are spared per-goal in
/// `tick_state`.)
#[derive(Debug, Default)]
pub struct GoalSelector {
    goals: Vec<Wrapped>,
    locked: [Option<usize>; FLAG_COUNT],
    pub disabled: u8,
    /// Names fed through `sync_candidates` (per-tick verdict goals);
    /// only these are auto-removed when absent from a later sync, so
    /// stateful `Goal` impls added with `add` are never swept.
    candidates: Vec<&'static str>,
}
impl GoalSelector {
    pub fn new() -> Self { Self::default() }
    pub fn add(&mut self, priority: i32, goal: impl Goal + 'static) {
        self.add_boxed(priority, Box::new(goal));
    }
    pub fn add_boxed(&mut self, priority: i32, goal: Box<dyn Goal>) {
        self.goals.push(Wrapped { priority, goal, running: false });
    }
    pub fn clear(&mut self, cx: &mut GoalCx) -> Vec<GoalEvent> {
        let ev = self.stop_all_state(cx);
        self.goals.clear();
        // Candidate registry too: a stale name here would let a
        // later sync clobber a stateful goal re-added under it.
        self.candidates.clear();
        ev
    }
    pub fn has(&self, name: &str) -> bool { self.goals.iter().any(|g| g.goal.name() == name) }
    pub fn is_running(&self, name: &str) -> bool {
        self.goals.iter().any(|g| g.running && g.goal.name() == name)
    }
    pub fn running_names(&self) -> Vec<&'static str> {
        self.goals.iter().filter(|g| g.running).map(|g| g.goal.name()).collect()
    }
    pub fn entries(&self) -> Vec<(i32, &'static str, bool)> {
        self.goals.iter().map(|g| (g.priority, g.goal.name(), g.running)).collect()
    }
    fn trigger_stroll(&mut self) {
        for g in &mut self.goals { g.goal.trigger(); }
    }
    fn stop(&mut self, i: usize, cx: &mut GoalCx, ev: &mut Vec<GoalEvent>) {
        if self.goals[i].running {
            self.goals[i].running = false;
            // Free every lock this goal held right away: when a
            // MOVE-only goal pre-empts a MOVE|LOOK goal, a LOOK
            // candidate later in this same tick must not stay
            // blocked by the stopped goal's stale LOOK lock.
            for slot in &mut self.locked {
                if *slot == Some(i) { *slot = None; }
            }
            self.goals[i].goal.stop(cx);
            ev.push(GoalEvent::Stopped(self.goals[i].goal.name()));
            if self.goals[i].goal.strolls_on_stop() { self.trigger_stroll(); }
        }
    }
    /// Arbitration half of [`GoalSelector::tick_bedrock`]
    /// (private: the public tick also syncs candidates, so a
    /// caller can never arbitrate stale verdicts or lose the
    /// sync stop events). Appends start/stop events to
    /// `ev` in order (the caller's one event `Vec`).
    fn tick_state(&mut self, cx: &mut GoalCx, ev: &mut Vec<GoalEvent>) {
        // Effective mask per goal: the caller's mask is
        // computed for the chain goal, but the candidate
        // set also carries stale Fuse/Sleep (MOVE|LOOK)
        // and concurrent Float/LookAt — always-exempt
        // names are never masked (see
        // `disabled_mask_exempt_always`), so a sitting
        // wander mask cannot kill the sleep/fuse it
        // rides beside. Conditional exemptions
        // (follow/combat) are decided by the chain-goal
        // mask itself; they are never stale candidates.
        let effective = |sel: &Self, i: usize| {
            if disabled_mask_exempt_always(sel.goals[i].goal.name()) {
                0
            } else {
                sel.disabled
            }
        };
        for i in 0..self.goals.len() {
            if !self.goals[i].running { continue; }
            // Mask like `CandidateGoal::flags`: stray bits
            // have no lock slot, for any `Goal` impl.
            let flags = self.goals[i].goal.flags() & FLAG_ALL;
            // A running goal whose flags changed since it
            // took its locks (a stateful `Goal` mutating
            // `flags()`; candidates are already stopped
            // for this in `sync_candidates`) would keep
            // the stale locks and run its new flags
            // unlocked. Stop it first so it re-arbitrates
            // under the new flags below, same tick.
            let locked_mask = (0..FLAG_COUNT)
                .filter(|&b| self.locked[b] == Some(i))
                .fold(0u8, |m, b| m | (1 << b));
            if flags != locked_mask
                || flags & effective(self, i) != 0
                || !self.goals[i].goal.can_continue(cx)
            {
                self.stop(i, cx, ev);
            }
        }
        for slot in &mut self.locked {
            if slot.is_some_and(|i| !self.goals[i].running) { *slot = None; }
        }
        // Start phase runs in priority order (vanilla selector
        // order), not insertion order: a non-interruptable
        // low-priority-number goal inserted late must still win
        // its flags over an interruptable goal inserted early,
        // instead of finding them locked by a goal it outranks
        // but may not pre-empt. Stable, so equal priorities keep
        // registration order. The live candidate set is a
        // handful of goals, so the common case orders a stack
        // buffer with a stable insertion sort (strict `>`
        // shift: equal priorities never cross) instead of
        // allocating + sorting a fresh `Vec` every mob tick;
        // larger selectors keep the old heap path unchanged.
        let n = self.goals.len();
        let mut stack = [0usize; 16];
        let mut heap: Vec<usize> = Vec::new();
        let order: &[usize] = if n <= stack.len() {
            for (slot, i) in stack.iter_mut().zip(0..n) { *slot = i; }
            for i in 1..n {
                let key = stack[i];
                let prio = self.goals[key].priority;
                let mut j = i;
                while j > 0 && self.goals[stack[j - 1]].priority > prio {
                    stack[j] = stack[j - 1];
                    j -= 1;
                }
                stack[j] = key;
            }
            &stack[..n]
        } else {
            heap.extend(0..n);
            heap.sort_by_key(|&i| self.goals[i].priority);
            &heap
        };
        for &i in order {
            let flags = self.goals[i].goal.flags() & FLAG_ALL;
            if self.goals[i].running || flags & effective(self, i) != 0 { continue; }
            let replaceable = (0..FLAG_COUNT)
                .filter(|b| flags & (1 << b) != 0)
                .all(|b| match self.locked[b] {
                    None => true,
                    Some(j) => self.goals[j].goal.interruptable()
                        && self.goals[i].priority < self.goals[j].priority,
                });
            if !replaceable || !self.goals[i].goal.can_use(cx) { continue; }
            for b in 0..FLAG_COUNT {
                if flags & (1 << b) != 0 {
                    if let Some(j) = self.locked[b] { self.stop(j, cx, ev); }
                    self.locked[b] = Some(i);
                }
            }
            if !self.goals[i].running {
                self.goals[i].running = true;
                self.goals[i].goal.start(cx);
                ev.push(GoalEvent::Started(self.goals[i].goal.name()));
            }
        }
        self.tick_running(cx);
    }
    /// Feed this tick's candidate verdicts (the entities.rs style:
    /// decision code outside the selector computes can-use /
    /// can-continue per goal). Upserts by name — a running goal
    /// keeps running with the fresh verdict, no start/stop churn —
    /// and stops+removes previously synced candidates absent now.
    /// Flags must be stable per name (vanilla goal flags are fixed);
    /// a flag change on a running goal stops it first so no stale
    /// flag lock survives. A candidate whose name matches a
    /// stateful goal added with `add` (never synced) is ignored:
    /// replacing it would silently destroy that goal's state;
    /// migrate such a goal by removing it first. Call before
    /// [`GoalSelector::tick_bedrock`], which does both in one
    /// entry (private: syncing without arbitrating leaves
    /// stale locks running for a tick).
    fn sync_candidates(
        &mut self,
        cands: &[(i32, CandidateGoal)],
        cx: &mut GoalCx,
        ev: &mut Vec<GoalEvent>,
    ) {
        // Stale sweep in place, in registry order, with
        // no collected `Vec`: a stale name leaves
        // `candidates` via the `retain` below (and via
        // `remove_all`), so the index only advances past
        // names still fed this tick. Same stops, same
        // order, same exactly-one Stopped event per
        // stale running candidate as the collected sweep.
        let mut ci = 0;
        while ci < self.candidates.len() {
            let name = self.candidates[ci];
            if cands.iter().any(|(_, c)| c.name == name) {
                ci += 1;
                continue;
            }
            // Single-source the stale stop in `stop_named`
            // (was a hand-rolled is_running check + event
            // push here, with the actual stop deferred to
            // `remove_all`): the goal's `stop` hook, flag-
            // lock freeing and stroll-on-stop trigger now
            // run through the one named-stop path, before
            // arbitration, so a same-tick candidate can take
            // the freed flags. Exactly one Stopped event per
            // stale running candidate, as before.
            if self.stop_named(name, cx) {
                ev.push(GoalEvent::Stopped(name));
            }
            self.remove_all(|g| g.name() == name, cx);
            self.candidates.retain(|n| *n != name);
        }
        for &(priority, cand) in cands {
            match self.goals.iter().position(|w| w.goal.name() == cand.name) {
                Some(_i) if !self.candidates.contains(&cand.name) => {
                    continue; // stateful `add` goal: never clobber
                }
                Some(i) => {
                    if self.goals[i].running
                        && self.goals[i].goal.flags()
                            != cand.flags & FLAG_ALL
                    {
                        self.stop(i, cx, ev);
                    }
                    self.goals[i].priority = priority;
                    // Refresh the verdict in the existing
                    // box; only a non-candidate goal under
                    // a synced name (never in the live
                    // shape) falls back to the old
                    // free + re-box.
                    if !self.goals[i].goal.refresh_candidate(cand) {
                        self.goals[i].goal = Box::new(cand);
                    }
                }
                None => self.add(priority, cand),
            }
            if !self.candidates.contains(&cand.name) {
                self.candidates.push(cand.name);
            }
        }
    }
    /// Tick every running goal once. (The former `force` flag's
    /// half-rate branch had no caller and contradicted the sole
    /// tick entry always forcing; deleted, not kept as a second
    /// tick shape. `Goal::every_tick` remains the goal's own
    /// declaration for interval-poll goals.)
    fn tick_running(&mut self, cx: &mut GoalCx) {
        for g in &mut self.goals {
            if g.running { g.goal.tick(cx); }
        }
    }
    /// THE goal tick (wave5; sole public tick entry — the
    /// duplicate `tick`/`tick_candidates`/`sync_candidates`
    /// entries are deleted/private): entities-shaped inputs —
    /// this tick's candidate verdicts, the REAL server tick
    /// and mob position (`[f64; 3]`, never placeholder
    /// `now: 0`/zero pos: interval-poll and stroll goals read
    /// them through `GoalCx`), ground/water facts, and the
    /// disabled-flag mask for this tick (overwrites
    /// `self.disabled`, so the caller passes its current
    /// mask instead of poking the field first; production
    /// passes the entities wrapper's `disabled`, recomputed
    /// per tick from [`disabled_mask_bedrock`] — see the
    /// module header). Syncs candidates and arbitrates in
    /// one entry, returning EVERY start/stop event
    /// (stale-candidate stops from the sync plus arbitration
    /// starts/stops) in order for animation/sound/plugin
    /// wiring. Stateful goals added with `add` tick too and
    /// are never swept by the candidate sync, so an empty
    /// `cands` is the stateful-only tick.
    #[allow(clippy::too_many_arguments)]
    pub fn tick_bedrock(
        &mut self,
        cands: &[(i32, CandidateGoal)],
        now: u64,
        pos: [f64; 3],
        on_ground: bool,
        in_water: bool,
        disabled: u8,
        rng: &mut Rng,
    ) -> Vec<GoalEvent> {
        self.disabled = disabled & FLAG_ALL;
        let mut cx = GoalCx::bedrock(now, pos, on_ground, in_water, rng);
        // One event Vec for sync + arbitration (was two
        // allocations and an extend copy per mob tick).
        let mut ev = Vec::new();
        self.sync_candidates(cands, &mut cx, &mut ev);
        self.tick_state(&mut cx, &mut ev);
        ev
    }
    /// Entities-shaped stop-all (death / dimension change):
    /// same facts as [`GoalSelector::tick_bedrock`], no
    /// candidate sync — running goals stop and every flag
    /// lock frees; registered goals stay for a later tick.
    #[allow(clippy::too_many_arguments)]
    pub fn stop_all_bedrock(
        &mut self,
        now: u64,
        pos: [f64; 3],
        on_ground: bool,
        in_water: bool,
        rng: &mut Rng,
    ) -> Vec<GoalEvent> {
        let mut cx = GoalCx::bedrock(now, pos, on_ground, in_water, rng);
        self.stop_all_state(&mut cx)
    }
    /// Flag-lock read-back: holder name per flag bit
    /// (`[MOVE, LOOK, JUMP, TARGET]`), for callers that mirror
    /// locks in their own shape instead of rebuilding them from
    /// the running list (which can misattribute a lock when two
    /// running goals share a flag bit across priorities).
    pub fn locked_flags(&self) -> [Option<&'static str>; FLAG_COUNT] {
        // Single-source the per-flag read-back in `locked_by`
        // (FLAG_MOVE/LOOK/JUMP/TARGET are bits 0..FLAG_COUNT).
        [FLAG_MOVE, FLAG_LOOK, FLAG_JUMP, FLAG_TARGET]
            .map(|flag| self.locked_by(flag))
    }
    /// Holder of one flag (`FLAG_MOVE` etc.), if locked.
    pub fn locked_by(&self, flag: u8) -> Option<&'static str> {
        let bit = flag.trailing_zeros() as usize;
        if flag == 0 || !flag.is_power_of_two() || bit >= FLAG_COUNT {
            return None;
        }
        self.locked[bit].map(|i| self.goals[i].goal.name())
    }
    /// Stop one running goal by name, freeing its flag locks.
    /// Returns whether a running goal was stopped; the goal
    /// stays registered and may start again on a later tick.
    /// Live in the tick decision path: `sync_candidates`
    /// (inside [`GoalSelector::tick_bedrock`], which entities'
    /// `GoalSelector::tick` calls every mob tick) stops each
    /// stale candidate through here before arbitration, so
    /// its flags are free for this tick's candidates. The
    /// leash/sit/ride surface over this is
    /// [`GoalSelector::stop_move_named_bedrock`]; it has
    /// no entities caller yet, but per-tick mask
    /// suppression (module header owed (4), PAID) does
    /// not depend on it.
    pub fn stop_named(&mut self, name: &str, cx: &mut GoalCx) -> bool {
        match self.goals.iter().position(|g| g.running && g.goal.name() == name) {
            Some(i) => {
                let mut ev = Vec::new();
                self.stop(i, cx, &mut ev);
                true
            }
            None => false,
        }
    }
    /// Entities-shaped [`GoalSelector::stop_named`]: same
    /// facts as [`GoalSelector::tick_bedrock`], no candidate
    /// sync — one running goal stops by name (stop hook run,
    /// flag locks freed, goal stays registered) and whether
    /// it was running is returned.
    #[allow(clippy::too_many_arguments)]
    pub fn stop_named_bedrock(
        &mut self,
        name: &str,
        now: u64,
        pos: [f64; 3],
        on_ground: bool,
        in_water: bool,
        rng: &mut Rng,
    ) -> bool {
        let mut cx = GoalCx::bedrock(now, pos, on_ground, in_water, rng);
        self.stop_named(name, &mut cx)
    }
    /// Leash/sit/ride named stops: stop, by name through
    /// [`GoalSelector::stop_named`] (stop hooks run, locks
    /// freed, goals stay registered), every running goal
    /// the [`disabled_mask_bedrock`] truth table
    /// suppresses for `reason`, returning the stopped
    /// names in registration order. Goal-shaped, NOT a
    /// blanket MOVE stop: panic/flee/fuse/sleep and
    /// non-MOVE goals keep running under every reason,
    /// leash-follow keeps running under
    /// `LeashedToHolder` (tag-only `Leashed` stops
    /// follow-owner), and combat keeps running under
    /// either leash reason but stops sitting/ridden.
    /// Also sets `FLAG_MOVE` in `disabled` so the
    /// selector state agrees until the next tick.
    /// One-shot, not persistent suppression: persistence
    /// is the per-tick mask entities now passes to
    /// `tick_bedrock` while the state holds (module header
    /// owed (4), PAID); without that mask a stopped goal
    /// whose verdict still says can-use would restart on
    /// the next tick — which is also how it resumes once
    /// the state clears and the mask returns to 0. No
    /// entities caller yet; test-proven only.
    #[allow(clippy::too_many_arguments)]
    pub fn stop_move_named_bedrock(
        &mut self,
        reason: MoveStopReason,
        now: u64,
        pos: [f64; 3],
        on_ground: bool,
        in_water: bool,
        rng: &mut Rng,
    ) -> Vec<&'static str> {
        let (leashed, holder, sitting, riding) = reason.mask_state();
        // Selector state until the next tick, read from
        // the one mask truth table (wander is the
        // canonical suppressible goal) instead of a
        // second hand-typed FLAG_MOVE rule.
        self.disabled |= disabled_mask_bedrock(
            leashed, holder, sitting, riding, "wander");
        // Collect first: stop_named borrows the selector.
        // Per-goal verdict from the same table: only a
        // goal whose own mask hits its own flags stops.
        let names: Vec<&'static str> = self.goals.iter()
            .filter(|g| g.running
                && g.goal.flags() & FLAG_ALL
                    & disabled_mask_bedrock(
                        leashed, holder, sitting, riding,
                        g.goal.name()) != 0)
            .map(|g| g.goal.name())
            .collect();
        let mut cx = GoalCx::bedrock(now, pos, on_ground, in_water, rng);
        names.into_iter()
            .filter(|name| self.stop_named(name, &mut cx))
            .collect()
    }
    fn stop_all_state(&mut self, cx: &mut GoalCx) -> Vec<GoalEvent> {
        let mut ev = Vec::new();
        for i in 0..self.goals.len() { self.stop(i, cx, &mut ev); }
        self.locked = [None; FLAG_COUNT];
        ev
    }
    /// `removeAllGoals(predicate)`: running matches stop first; flag
    /// locks shift with the list. Returns how many were removed.
    /// Removed names also leave the candidate registry (the
    /// same stale-name fix `clear` has): a synced candidate
    /// removed here must not leave its name registered, or
    /// a stateful goal later re-added under that name would
    /// be clobbered by the next candidate sync instead of
    /// protected from it. (`sync_candidates`' stale sweep
    /// already retained the name away after calling this,
    /// so the live tick path is unchanged.)
    pub fn remove_all(
        &mut self,
        predicate: impl Fn(&dyn Goal) -> bool,
        cx: &mut GoalCx,
    ) -> usize {
        let mut ev = Vec::new();
        let mut removed = 0;
        let mut removed_names: Vec<&'static str> = Vec::new();
        let mut i = 0;
        while i < self.goals.len() {
            if predicate(&*self.goals[i].goal) {
                removed_names.push(self.goals[i].goal.name());
                self.stop(i, cx, &mut ev);
                self.goals.remove(i);
                removed += 1;
                for slot in &mut self.locked {
                    match *slot {
                        Some(j) if j == i => *slot = None,
                        Some(j) if j > i => *slot = Some(j - 1),
                        _ => {}
                    }
                }
            } else {
                i += 1;
            }
        }
        if !removed_names.is_empty() {
            self.candidates
                .retain(|n| !removed_names.contains(n));
        }
        removed
    }
}

/// Ready-made candidate goal for species lanes that decide outside
/// the selector (the current entities.rs style): wraps a fixed
/// can-use/can-continue verdict so existing decision code can be
/// arbitrated by this selector during migration.
#[derive(Clone, Copy, Debug)]
pub struct CandidateGoal {
    pub name: &'static str,
    pub flags: u8,
    pub interruptable: bool,
    pub can_use: bool,
    pub can_continue: bool,
}
impl CandidateGoal {
    pub fn new(
        name: &'static str,
        flags: u8,
        interruptable: bool,
        can_use: bool,
        can_continue: bool,
    ) -> Self {
        // Stray bits outside FLAG_ALL have no lock slot and
        // the (masked) disabled mask could never stop such a
        // goal; drop them at construction, as tick_bedrock
        // already masks the disabled mask.
        Self { name, flags: flags & FLAG_ALL, interruptable,
               can_use, can_continue }
    }
}
impl Goal for CandidateGoal {
    fn name(&self) -> &'static str { self.name }
    // Mask on read-back too: the fields are public, so a
    // struct literal can bypass `new`'s masking; stray
    // bits have no lock slot and no mask can match them.
    fn flags(&self) -> u8 { self.flags & FLAG_ALL }
    fn can_use(&mut self, _cx: &mut GoalCx) -> bool { self.can_use }
    fn can_continue(&mut self, _cx: &mut GoalCx) -> bool { self.can_continue }
    fn interruptable(&self) -> bool { self.interruptable }
    fn refresh_candidate(&mut self, cand: CandidateGoal) -> bool {
        // Plain verdict data, no state to preserve: take
        // the fresh verdict whole, in the existing box.
        *self = cand;
        true
    }
}

// ---------------------------------------------------------------------------
// Brain: memories, activities, schedules (Horizon brain.rs, adapted)
// ---------------------------------------------------------------------------

/// Typed vanilla memory modules (`MemoryModuleType`), the subset the
/// Bedrock roster uses. String names match vanilla ids for NBT/debug.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemoryKind {
    Home,
    JobSite,
    PotentialJobSite,
    MeetingPoint,
    NearestBed,
    WalkTarget,
    LookTarget,
    AttackTarget,
    AttackCoolingDown,
    HurtBy,
    HurtByEntity,
    NearestVisibleLivingEntities,
    NearestVisiblePlayer,
    NearestVisibleAttackablePlayer,
    NearestHostile,
    NearestVisibleWantedItem,
    NearestVisibleAdult,
    VisibleVillagerBabies,
    GolemDetectedRecently,
    LastSlept,
    LastWoken,
    LastWorkedAtPoi,
    InteractedWith,
    BreedTarget,
    TemptingPlayer,
    TemptationCooldownTicks,
    IsTempted,
    IsPanicking,
    IsPregnant,
    HuntedRecently,
    AvoidTarget,
    AdmiringItem,
    AdmiringDisabled,
    TimeTryingToReachAdmireItem,
    DisabledAdmireTicks,
    CelebrateLocation,
    Dancing,
    AngryAt,
    UniversalAnger,
    NearestRepellent,
    VibrationCooldown,
    IsInWater,
    IsEmerging,
    RoarTarget,
    DisturbanceLocation,
    SnifferDigging,
    SnifferHappy,
    LikedPlayer,
    LikedNoteblockPosition,
    LikedNoteblockCooldownTicks,
    ItemPickupCooldownTicks,
    NearestVisibleTargetablePlayer,
    /// Species/plugin extension point; name carried by the value.
    Custom(&'static str),
}
impl MemoryKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Home => "minecraft:home",
            Self::JobSite => "minecraft:job_site",
            Self::PotentialJobSite => "minecraft:potential_job_site",
            Self::MeetingPoint => "minecraft:meeting_point",
            Self::NearestBed => "minecraft:nearest_bed",
            Self::WalkTarget => "minecraft:walk_target",
            Self::LookTarget => "minecraft:look_target",
            Self::AttackTarget => "minecraft:attack_target",
            Self::AttackCoolingDown => "minecraft:attack_cooling_down",
            Self::HurtBy => "minecraft:hurt_by",
            Self::HurtByEntity => "minecraft:hurt_by_entity",
            Self::NearestVisibleLivingEntities => "minecraft:nearest_visible_living_entities",
            Self::NearestVisiblePlayer => "minecraft:nearest_visible_player",
            Self::NearestVisibleAttackablePlayer => "minecraft:nearest_visible_attackable_player",
            Self::NearestHostile => "minecraft:nearest_hostile",
            Self::NearestVisibleWantedItem => "minecraft:nearest_visible_wanted_item",
            Self::NearestVisibleAdult => "minecraft:nearest_visible_adult",
            Self::VisibleVillagerBabies => "minecraft:visible_villager_babies",
            Self::GolemDetectedRecently => "minecraft:golem_detected_recently",
            Self::LastSlept => "minecraft:last_slept",
            Self::LastWoken => "minecraft:last_woken",
            Self::LastWorkedAtPoi => "minecraft:last_worked_at_poi",
            Self::InteractedWith => "minecraft:interacted_with",
            Self::BreedTarget => "minecraft:breed_target",
            Self::TemptingPlayer => "minecraft:tempting_player",
            Self::TemptationCooldownTicks => "minecraft:temptation_cooldown_ticks",
            Self::IsTempted => "minecraft:is_tempted",
            Self::IsPanicking => "minecraft:is_panicking",
            Self::IsPregnant => "minecraft:is_pregnant",
            Self::HuntedRecently => "minecraft:hunted_recently",
            Self::AvoidTarget => "minecraft:avoid_target",
            Self::AdmiringItem => "minecraft:admiring_item",
            Self::AdmiringDisabled => "minecraft:admiring_disabled",
            Self::TimeTryingToReachAdmireItem => "minecraft:time_trying_to_reach_admire_item",
            Self::DisabledAdmireTicks => "minecraft:disabled_admire_ticks",
            Self::CelebrateLocation => "minecraft:celebrate_location",
            Self::Dancing => "minecraft:dancing",
            Self::AngryAt => "minecraft:angry_at",
            Self::UniversalAnger => "minecraft:universal_anger",
            Self::NearestRepellent => "minecraft:nearest_repellent",
            Self::VibrationCooldown => "minecraft:vibration_cooldown",
            Self::IsInWater => "minecraft:is_in_water",
            Self::IsEmerging => "minecraft:is_emerging",
            Self::RoarTarget => "minecraft:roar_target",
            Self::DisturbanceLocation => "minecraft:disturbance_location",
            Self::SnifferDigging => "minecraft:sniffer_digging",
            Self::SnifferHappy => "minecraft:sniffer_happy",
            Self::LikedPlayer => "minecraft:liked_player",
            Self::LikedNoteblockPosition => "minecraft:liked_noteblock_position",
            Self::LikedNoteblockCooldownTicks => "minecraft:liked_noteblock_cooldown_ticks",
            Self::ItemPickupCooldownTicks => "minecraft:item_pickup_cooldown_ticks",
            Self::NearestVisibleTargetablePlayer => "minecraft:nearest_visible_targetable_player",
            Self::Custom(n) => n,
        }
    }
}

/// Entity reference as the server knows it (runtime id; players and
/// mobs share the id space in Bedrock, `is_player` disambiguates).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EntityRef {
    pub runtime_id: i64,
    pub is_player: bool,
}
impl EntityRef {
    pub fn mob(id: i64) -> Self { Self { runtime_id: id, is_player: false } }
    pub fn player(id: i64) -> Self { Self { runtime_id: id, is_player: true } }
}

/// `WalkTarget`: where to go, how fast, how close counts as there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkTarget {
    pub pos: BlockPos,
    pub speed: f64,
    pub close: i32,
}
impl WalkTarget {
    pub fn new(pos: BlockPos, speed: f64, close: i32) -> Self {
        Self { pos, speed, close }.sanitized()
    }
    /// Normalise the public fields the way the live
    /// ticks already guard their own copies: a
    /// non-finite/non-positive speed modifier falls
    /// back to 1.0 (`Navigation::sanitized_speed`'s
    /// rule) and a negative `close` clamps to 0 --
    /// unclamped, even standing on the target
    /// (Manhattan 0) never counted as reached, so the
    /// sink ran to timeout/give-up instead of arrival.
    fn sanitized(self) -> Self {
        Self {
            pos: self.pos,
            speed: if self.speed.is_finite() && self.speed > 0.0 {
                self.speed
            } else {
                1.0
            },
            close: self.close.max(0),
        }
    }
    /// `MoveToTargetSink.reachedTarget`: Manhattan block distance.
    pub fn reached(&self, at: Vec3) -> bool {
        // A non-finite position is not an arrival:
        // flooring NaN yields block 0, so a target near
        // the origin read as reached and the sink
        // erased it. `close` re-clamps here too, since
        // the fields are public and a literal can
        // bypass `new`/`Brain::walk_target`.
        at.is_finite()
            && self.pos.manhattan(at.block_pos()) <= self.close.max(0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MemoryValue {
    Unit,
    Bool(bool),
    Int(i64),
    Entity(EntityRef),
    Entities(Vec<EntityRef>),
    Pos(BlockPos),
    /// GlobalPos: dimension id (Bedrock 0/1/2) + block pos.
    GlobalPos(i32, BlockPos),
    Walk(WalkTarget),
}

/// A memory with expiry (Horizon `Ttl`): present for the tick it was
/// set plus `ttl` more ticks; `ttl = None` never expires.
#[derive(Clone, Debug)]
pub struct MemorySlot {
    pub value: MemoryValue,
    remaining: Option<i64>,
}
impl MemorySlot {
    fn new(value: MemoryValue, ttl: Option<i64>) -> Self {
        Self { value, remaining: ttl.map(|t| t.saturating_add(1).max(0)) }
    }
    pub fn present(&self) -> bool { self.remaining.map_or(true, |r| r > 0) }
    pub fn remaining_ttl(&self) -> Option<i64> { self.remaining.map(|r| r - 1) }
    fn tick(&mut self) {
        if let Some(r) = &mut self.remaining {
            if *r > 0 { *r -= 1; }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Activity {
    Core,
    #[default]
    Idle,
    Work,
    Play,
    Meet,
    Rest,
    Panic,
    Fight,
    Avoid,
    Admire,
    Celebrate,
    Ride,
    Dig,
    Sniff,
    Investigate,
    Roar,
    Emerge,
    Custom(&'static str),
}
impl Activity {
    /// Entities activity string (`e.brain.activity` shape).
    pub fn name(self) -> &'static str {
        match self {
            Activity::Core => "core",
            Activity::Idle => "idle",
            Activity::Work => "work",
            Activity::Play => "play",
            Activity::Meet => "meet",
            Activity::Rest => "rest",
            Activity::Panic => "panic",
            Activity::Fight => "fight",
            Activity::Avoid => "avoid",
            Activity::Admire => "admire",
            Activity::Celebrate => "celebrate",
            Activity::Ride => "ride",
            Activity::Dig => "dig",
            Activity::Sniff => "sniff",
            Activity::Investigate => "investigate",
            Activity::Roar => "roar",
            Activity::Emerge => "emerge",
            Activity::Custom(s) => s,
        }
    }
}

/// One behaviour's entry conditions (`Behavior` entry/exit memory
/// requirements): activity behaviours only start when every required
/// memory is present and every absent-memory is missing.
#[derive(Clone, Debug, Default)]
pub struct MemoryRequirements {
    pub present: Vec<MemoryKind>,
    pub absent: Vec<MemoryKind>,
}
impl MemoryRequirements {
    pub fn new(present: &[MemoryKind], absent: &[MemoryKind]) -> Self {
        Self { present: present.to_vec(), absent: absent.to_vec() }
    }
    pub fn satisfied(&self, brain: &Brain) -> bool {
        self.present.iter().all(|k| brain.has(*k))
            && self.absent.iter().all(|k| !brain.has(*k))
    }
}

/// `Behavior` bookkeeping: running, and until when (random duration).
#[derive(Clone, Copy, Debug)]
pub struct Timed {
    pub running: bool,
    pub end: i64,
    pub min: i32,
    pub max: i32,
}
impl Timed {
    pub fn new(min: i32, max: i32) -> Self {
        Self { running: false, end: 0, min, max }
    }
    pub fn begin(&mut self, rng: &mut Rng, now: i64) {
        self.running = true;
        // Saturating: the sink clamps a u64 tick past
        // i64::MAX to i64::MAX, where `now + duration`
        // overflowed (panic in debug, wrap to a long-past
        // end -- instant timeout -- in release).
        self.end = now.saturating_add(
            rng.duration(self.min, self.max) as i64);
    }
    pub fn timed_out(&self, now: i64) -> bool { now > self.end }
    pub fn stop(&mut self) { self.running = false; }
}

/// Day schedule: activity by day-time tick (0..24000), vanilla
/// `Schedule` (latest entry at or before the time wins).
#[derive(Clone, Debug)]
pub struct Schedule {
    pub default: Activity,
    pub entries: Vec<(i64, Activity)>,
}
impl Schedule {
    pub fn activity_at(&self, day_time: i64) -> Activity {
        let t = day_time.rem_euclid(BEDROCK_DAY_TICKS);
        let mut act = self.default;
        let mut best: Option<i64> = None;
        for &(start, a) in &self.entries {
            // Entries are public: normalise an out-of-day
            // start the same way `day_time` is normalised
            // above, or a 26000 entry never fired and a
            // negative one shadowed every real entry.
            let start = start.rem_euclid(BEDROCK_DAY_TICKS);
            // Greatest start at or before t wins; on a tie the
            // later entry wins, as in vanilla's ordered schedule.
            if t >= start && best.is_none_or(|b| start >= b) {
                best = Some(start);
                act = a;
            }
        }
        act
    }
    /// Villager schedule tables, copied from Horizon
    /// `villager.rs` `activity_at` (adult work/meet/rest,
    /// baby play). Single source for [`Schedule::villager`]
    /// and the installed-schedule check in
    /// [`Brain::tick_villager_bedrock`], so the driver can
    /// tell an already-correct schedule from a stale one
    /// without allocating a fresh schedule every tick.
    const VILLAGER_BABY_ENTRIES: &'static [(i64, Activity)] = &[
        (10, Activity::Idle),
        (3000, Activity::Play),
        (6000, Activity::Idle),
        (10000, Activity::Play),
        (12000, Activity::Rest),
    ];
    const VILLAGER_ADULT_ENTRIES: &'static [(i64, Activity)] = &[
        (10, Activity::Idle),
        (2000, Activity::Work),
        (9000, Activity::Meet),
        (11000, Activity::Idle),
        (12000, Activity::Rest),
    ];
    fn villager_entries(baby: bool) -> &'static [(i64, Activity)] {
        if baby {
            Self::VILLAGER_BABY_ENTRIES
        } else {
            Self::VILLAGER_ADULT_ENTRIES
        }
    }
    /// Villager schedule, copied from Horizon `villager.rs`
    /// `activity_at` (adult work/meet/rest, baby play).
    pub fn villager(baby: bool) -> Self {
        Self {
            default: Activity::Rest,
            entries: Self::villager_entries(baby).to_vec(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Brain {
    // FastMap, not SipHash: keys are the closed
    // `MemoryKind` set (plus caller-chosen `Custom`
    // names, never wire data), read/written several
    // times per mob tick, and iteration order is
    // unobservable (expiry is order-free,
    // `memory_names` sorts) -- the A* maps' hasher
    // rationale, same single definition below.
    memories: FastMap<MemoryKind, MemorySlot>,
    /// CORE is always active; this is the active non-core activity.
    pub activity: Activity,
    pub schedule: Option<Schedule>,
    // No anger scalar here: entities' `e.brain.anger` is the
    // single anger owner (mob_hostile single-owner rule); the
    // duplicate that lived here had zero callers and is deleted.
}
impl Default for Brain {
    fn default() -> Self {
        Self {
            memories: FastMap::default(),
            activity: Activity::Idle,
            schedule: None,
        }
    }
}
impl Brain {
    pub fn new() -> Self { Self::default() }
    pub fn set(&mut self, kind: MemoryKind, value: MemoryValue) {
        self.memories.insert(kind, MemorySlot::new(value, None));
    }
    /// `setMemoryWithExpiry`: present this tick + `ttl` more.
    pub fn set_with_expiry(&mut self, kind: MemoryKind, value: MemoryValue, ttl: i64) {
        self.memories.insert(kind, MemorySlot::new(value, Some(ttl)));
    }
    pub fn set_unit(&mut self, kind: MemoryKind, ttl: Option<i64>) {
        match ttl {
            Some(t) => self.set_with_expiry(kind, MemoryValue::Unit, t),
            None => self.set(kind, MemoryValue::Unit),
        }
    }
    pub fn erase(&mut self, kind: MemoryKind) { self.memories.remove(&kind); }
    pub fn has(&self, kind: MemoryKind) -> bool {
        self.memories.get(&kind).is_some_and(|s| s.present())
    }
    pub fn get(&self, kind: MemoryKind) -> Option<&MemoryValue> {
        self.memories.get(&kind).filter(|s| s.present()).map(|s| &s.value)
    }
    pub fn get_entity(&self, kind: MemoryKind) -> Option<EntityRef> {
        match self.get(kind) {
            Some(MemoryValue::Entity(e)) => Some(*e),
            _ => None,
        }
    }
    pub fn get_pos(&self, kind: MemoryKind) -> Option<BlockPos> {
        match self.get(kind) {
            Some(MemoryValue::Pos(p)) => Some(*p),
            Some(MemoryValue::GlobalPos(_, p)) => Some(*p),
            _ => None,
        }
    }
    pub fn get_bool(&self, kind: MemoryKind) -> Option<bool> {
        match self.get(kind) {
            Some(MemoryValue::Bool(b)) => Some(*b),
            _ => None,
        }
    }
    pub fn get_int(&self, kind: MemoryKind) -> Option<i64> {
        match self.get(kind) {
            Some(MemoryValue::Int(v)) => Some(*v),
            _ => None,
        }
    }
    pub fn get_entities(&self, kind: MemoryKind) -> Option<&[EntityRef]> {
        match self.get(kind) {
            Some(MemoryValue::Entities(list)) => Some(list),
            _ => None,
        }
    }
    /// Ticks of expiry left for a memory (`None` = absent or
    /// never expires; distinguish with `has`). Lets callers read
    /// a countdown (admire/temptation/cooldown) from the typed
    /// core instead of mirroring it in a side map.
    pub fn remaining_ttl(&self, kind: MemoryKind) -> Option<i64> {
        self.memories.get(&kind)
            .filter(|slot| slot.present())
            .and_then(|slot| slot.remaining_ttl())
    }
    pub fn walk_target(&self) -> Option<WalkTarget> {
        match self.get(MemoryKind::WalkTarget) {
            // Sanitise on read-back: this is the sink's
            // only read, so a struct literal or a raw
            // `MemoryValue::Walk` written via `set`
            // cannot hand it a NaN speed / negative
            // `close` that `WalkTarget::new` would have
            // normalised.
            Some(MemoryValue::Walk(w)) => Some(w.sanitized()),
            _ => None,
        }
    }
    pub fn set_walk_target(&mut self, w: WalkTarget) {
        self.set(MemoryKind::WalkTarget, MemoryValue::Walk(w));
    }
    /// Mirror the live look target into the typed memory at
    /// the single-sourced [`BEDROCK_LOOK_TARGET_TTL_TICKS`]
    /// (`None` erases): the one call entities' post-selector
    /// mirror should make instead of re-typing the TTL
    /// literal in a `set_with_expiry` match arm.
    pub fn mirror_look_target_bedrock(&mut self,
                                      target: Option<EntityRef>) {
        match target {
            Some(t) => self.set_with_expiry(
                MemoryKind::LookTarget, MemoryValue::Entity(t),
                BEDROCK_LOOK_TARGET_TTL_TICKS),
            None => self.erase(MemoryKind::LookTarget),
        }
    }
    /// [`Brain::mirror_look_target_bedrock`] for the attack
    /// target, at [`BEDROCK_ATTACK_TARGET_TTL_TICKS`].
    pub fn mirror_attack_target_bedrock(&mut self,
                                        target: Option<EntityRef>) {
        match target {
            Some(t) => self.set_with_expiry(
                MemoryKind::AttackTarget, MemoryValue::Entity(t),
                BEDROCK_ATTACK_TARGET_TTL_TICKS),
            None => self.erase(MemoryKind::AttackTarget),
        }
    }
    /// `Brain.forgetOutdatedMemories` (private half of
    /// [`Brain::tick_bedrock`]: expiring without advancing the
    /// schedule activity is the half-tick this deletes).
    fn forget_outdated(&mut self) {
        for slot in self.memories.values_mut() { slot.tick(); }
        self.memories.retain(|_, s| s.present());
    }
    /// Install the villager day schedule (adult work/meet/
    /// rest, baby play) so [`Brain::tick_bedrock`] advances
    /// `activity` with `time_of_day`; call once at spawn /
    /// age-up, not per tick. Without a schedule the tick
    /// leaves `activity` untouched (forced panic/fight and
    /// non-villager species keep their own activity logic).
    pub fn set_villager_schedule(&mut self, baby: bool) {
        self.schedule = Some(Schedule::villager(baby));
    }
    /// THE brain tick (wave5; sole public tick entry — the
    /// duplicate `tick(i64)` is deleted and its halves are
    /// private): expire outdated memories, then advance the
    /// schedule activity for entities `time_of_day` (`i32`,
    /// wraps at [`BEDROCK_DAY_TICKS`]) when a schedule is set,
    /// returning the resulting activity for the caller's
    /// mirror (`Activity::name`). Call exactly ONCE per mob
    /// tick — twice expires every TTL twice as fast. Callers
    /// forcing panic/fight use `set_activity_if_possible`
    /// after this tick, as vanilla behaviours do.
    pub fn tick_bedrock(&mut self, time_of_day: i32) -> Activity {
        self.forget_outdated();
        self.update_activity_from_schedule(i64::from(time_of_day));
        self.activity
    }
    /// Villager brain tick, entities-shaped: the ONE call
    /// entities' villager branch should make per mob tick
    /// instead of its current lazy adult-only install
    /// (`if schedule.is_none() { set_villager_schedule(false) }`)
    /// plus a Work/Meet/Rest/`_ => "idle"` match. That shape
    /// can never reach baby Play: a baby villager gets the
    /// adult schedule (brain says "work" at 3000 while the
    /// behaviour lane's `villager_activity(e.baby, ..)`
    /// already says Play), the install-once guard never
    /// swaps it on age-up, and the match would drop Play
    /// to "idle" even if it did. This driver first ensures
    /// the installed schedule is exactly
    /// `Schedule::villager(baby)` -- installing it when
    /// absent, swapping it when `baby` flips (spawn as a
    /// baby, age-up), and replacing a poked/custom schedule,
    /// but leaving an already-correct one untouched (no
    /// per-tick allocation) -- then delegates to
    /// [`Brain::tick_bedrock`] exactly once, so typed
    /// memories expire once and the schedule advances in
    /// the same entry, and returns the entities activity
    /// string (`Activity::name`, "play" included) for the
    /// wrapper mirror. Do NOT also call `tick_bedrock` for
    /// the same mob tick (double expiry). OWED in entities
    /// (not done here, this lane owns only this file):
    /// thread `e.baby` into its `Brain::tick` and replace
    /// the villager install+match with
    /// `self.activity = self.core.tick_villager_bedrock(
    /// baby, day_time as i32);` -- until that swap lands
    /// this surface is test-proven only, NOT live, and the
    /// brain activity mirror stays adult-only/wrong for
    /// babies exactly as the module header says. Behaviour
    /// still reads `villager_activity(e.baby, ..)` directly
    /// either way; after the swap `core.activity` agrees
    /// with it every tick, so consuming the core there and
    /// deleting the duplicate read (owed item (3)) becomes
    /// a behaviour-preserving follow-up.
    pub fn tick_villager_bedrock(&mut self, baby: bool,
                                 time_of_day: i32) -> &'static str {
        let entries = Schedule::villager_entries(baby);
        let installed = matches!(&self.schedule, Some(s)
            if s.default == Activity::Rest
                && s.entries.as_slice() == entries);
        if !installed {
            self.schedule = Some(Schedule::villager(baby));
        }
        self.tick_bedrock(time_of_day).name()
    }
    /// `updateActivityFromSchedule` (private half of
    /// [`Brain::tick_bedrock`]).
    fn update_activity_from_schedule(&mut self, day_time: i64) {
        if let Some(s) = &self.schedule {
            self.activity = s.activity_at(day_time);
        }
    }
    /// `setActiveActivityIfPossible`: switch only if the activity's
    /// memory requirements are satisfied.
    pub fn set_activity_if_possible(
        &mut self,
        activity: Activity,
        req: &MemoryRequirements,
    ) -> bool {
        if req.satisfied(self) {
            self.activity = activity;
            true
        } else {
            false
        }
    }
    pub fn memory_names(&self) -> Vec<&'static str> {
        let mut names: Vec<&'static str> = self.memories.iter()
            .filter(|(_, slot)| slot.present())
            .map(|(k, _)| k.name())
            .collect();
        names.sort_unstable();
        names
    }
}

// ---------------------------------------------------------------------------
// Sensors (Horizon brain.rs living_near, hostile_sensor.rs, gameplay)
// ---------------------------------------------------------------------------

/// One sensed entity snapshot, filled by wiring code from the mob /
/// player tables (no world handle crosses into this module).
#[derive(Clone, Debug)]
pub struct Sensed {
    pub who: EntityRef,
    pub kind: &'static str, // e.g. "minecraft:zombie", "minecraft:player"
    pub pos: Vec3,
    pub alive: bool,
    pub baby: bool,
    pub invulnerable: bool,
    pub creative_or_spectator: bool,
    pub invisible: bool,
    /// Line-of-sight verdict from the caller (raycast lives in
    /// entities/server); sensors never re-derive it.
    pub visible: bool,
    /// Armour pieces worn 0..4 + mob-head visibility factor (Horizon
    /// visibility.rs `Cover`): detection range scales by both.
    pub armor_pieces: u8,
    pub head_visibility: f32,
}
impl Sensed {
    pub fn new(who: EntityRef, kind: &'static str, pos: Vec3) -> Self {
        Self {
            who, kind, pos,
            alive: true, baby: false, invulnerable: false,
            creative_or_spectator: false, invisible: false,
            visible: true, armor_pieces: 0, head_visibility: 1.0,
        }
    }
    /// `LivingEntity.getVisibilityPercent` (Bedrock detection
    /// multipliers agree): a worn mob head scales by
    /// `head_visibility` (0.5 for the matching species, resolved by
    /// the caller); armour does NOT hide a visible entity — it only
    /// gives an invisible one away, at 0.7 * armour-cover (cover =
    /// pieces/4, floored at 0.1, so 0 pieces = 0.07 of range and a
    /// full set = 0.7). Sneaking is applied in `detection_range`.
    pub fn visibility_percent(&self) -> f64 {
        let head = f64::from(self.head_visibility);
        let mut v = if head.is_finite() { head.clamp(0.0, 1.0) } else { 1.0 };
        if self.invisible {
            let cover = (f64::from(self.armor_pieces.min(4)) / 4.0).max(0.1);
            v *= 0.7 * cover;
        }
        v.clamp(0.0, 1.0)
    }
}

/// Effective detection range for a target (`TargetGoal` follow range
/// scaled by visibility; sneaking targets are harder to notice).
pub fn detection_range(follow_range: f64, target: &Sensed, sneaking: bool) -> f64 {
    if !follow_range.is_finite() || follow_range <= 0.0 { return 0.0; }
    let mut r = follow_range * target.visibility_percent();
    if sneaking { r *= 0.8; }
    // Vanilla floor: even a naked invisible sneaker is noticed
    // within 2 blocks.
    r.max(2.0)
}

/// `Mob.asValidTarget` facts check (Horizon goals.rs `TargetFacts`).
pub fn valid_target(target: &Sensed) -> bool {
    target.alive && !target.invulnerable && !target.creative_or_spectator
}

/// Sensor cadence: vanilla sensors scan on an interval (commonly 20
/// ticks) staggered per mob so a village does not scan in lockstep.
#[derive(Clone, Copy, Debug)]
pub struct SensorClock {
    pub interval: u64,
    next: u64,
}
impl SensorClock {
    pub fn new(interval: u64, stagger_seed: u64) -> Self {
        let interval = interval.max(1);
        Self { interval, next: stagger_seed % interval }
    }
    /// Entities default cadence ([`BEDROCK_SENSOR_INTERVAL_TICKS`],
    /// staggered by runtime id): `Mob::new` should call this
    /// instead of re-typing the interval literal.
    pub fn bedrock(stagger_seed: u64) -> Self {
        Self::new(BEDROCK_SENSOR_INTERVAL_TICKS, stagger_seed)
    }
    pub fn due(&mut self, now: u64) -> bool {
        // `interval` is public, so a caller can zero it
        // after `new`'s clamp; dividing by it panicked.
        // Normalise here (the one read) like `new` does.
        self.interval = self.interval.max(1);
        if now >= self.next {
            // Advance by whole intervals so a late tick (lag spike,
            // chunk reload) keeps the mob's stagger phase instead
            // of re-phasing every sensor to the recovery tick.
            let missed = (now - self.next) / self.interval + 1;
            self.next = self.next.saturating_add(missed.saturating_mul(self.interval));
            true
        } else {
            false
        }
    }
}

/// `NearestLivingEntitySensor`: living entities within follow range,
/// nearest first, visible ones remembered. Writes
/// NEAREST_VISIBLE_LIVING_ENTITIES + NEAREST_VISIBLE_PLAYER +
/// NEAREST_VISIBLE_ATTACKABLE_PLAYER (non-creative/spectator).
pub fn sense_nearest_living(
    brain: &mut Brain,
    self_pos: Vec3,
    follow_range: f64,
    candidates: &[Sensed],
) {
    // A non-positive/non-finite range senses nothing (as in
    // detection_range); squaring it would resurrect a
    // negative range into a positive scan radius.
    let r2 = if follow_range.is_finite() && follow_range > 0.0 {
        follow_range * follow_range
    } else {
        -1.0
    };
    let mut found: Vec<(&Sensed, f64)> = candidates
        .iter()
        .filter(|c| c.alive && c.visible)
        .map(|c| (c, self_pos.dist_sqr_guarded(c.pos)))
        .filter(|(_, d2)| *d2 <= r2)
        .collect();
    found.sort_by(|a, b| a.1.total_cmp(&b.1)
        .then_with(|| a.0.who.runtime_id.cmp(&b.0.who.runtime_id))
        .then_with(|| a.0.who.is_player.cmp(&b.0.who.is_player)));
    let list: Vec<EntityRef> = found.iter().map(|(c, _)| c.who).collect();
    if list.is_empty() {
        brain.erase(MemoryKind::NearestVisibleLivingEntities);
    } else {
        brain.set(MemoryKind::NearestVisibleLivingEntities, MemoryValue::Entities(list));
    }
    match found.iter().find(|(c, _)| c.who.is_player) {
        Some((c, _)) => brain.set(
            MemoryKind::NearestVisiblePlayer, MemoryValue::Entity(c.who)),
        None => brain.erase(MemoryKind::NearestVisiblePlayer),
    }
    match found.iter().find(|(c, _)| c.who.is_player && valid_target(c)) {
        Some((c, _)) => brain.set(
            MemoryKind::NearestVisibleAttackablePlayer, MemoryValue::Entity(c.who)),
        None => brain.erase(MemoryKind::NearestVisibleAttackablePlayer),
    }
}

/// `VillagerHostilesSensor.ACCEPTABLE_DISTANCE_FROM_HOSTILES` (vanilla
/// table; Horizon reads it from its mob maps). None = not a villager
/// hostile at any distance.
pub fn villager_acceptable_distance(kind: &str) -> Option<f32> {
    // Accept both Bedrock full ids and the short names the species
    // lanes use internally.
    let kind = kind.strip_prefix("minecraft:").unwrap_or(kind);
    Some(match kind {
        "drowned" => 8.0,
        "evoker" => 12.0,
        "husk" => 8.0,
        "illusioner" => 12.0,
        "pillager" => 15.0,
        "ravager" => 12.0,
        "vex" => 8.0,
        "vindicator" => 10.0,
        "zoglin" => 10.0,
        "zombie" => 8.0,
        "zombie_villager" => 8.0,
        // Creaking shipped in Bedrock 1.21.50 (pale garden).
        "creaking" => 8.0,
        _ => return None,
    })
}

/// `VillagerHostilesSensor`: nearest hostile inside its acceptable
/// distance -> NEAREST_HOSTILE (drives villager panic/flee + golem
/// summon checks in the species lane).
pub fn sense_villager_hostiles(
    brain: &mut Brain,
    self_pos: Vec3,
    candidates: &[Sensed],
) {
    let nearest = candidates
        .iter()
        .filter(|c| c.alive && c.visible)
        .filter_map(|c| {
            let d = villager_acceptable_distance(c.kind)?;
            let d2 = self_pos.dist_sqr_guarded(c.pos);
            (d2 <= (d as f64) * (d as f64)).then_some((c, d2))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1)
            .then_with(|| a.0.who.runtime_id.cmp(&b.0.who.runtime_id)));
    match nearest {
        Some((c, _)) => brain.set(MemoryKind::NearestHostile, MemoryValue::Entity(c.who)),
        None => brain.erase(MemoryKind::NearestHostile),
    }
}

/// `HurtBySensor` / hurt-by memory write (damage path calls this;
/// expiry is vanilla's 100-tick hurt-by window by default).
pub fn sense_hurt_by(brain: &mut Brain, attacker: EntityRef, ttl: i64) {
    brain.set_with_expiry(MemoryKind::HurtByEntity, MemoryValue::Entity(attacker), ttl);
    brain.set_with_expiry(MemoryKind::HurtBy, MemoryValue::Entity(attacker), ttl);
}

/// `NearestItemSensor` shape (Horizon gameplay villagers.rs: nearest
/// wanted dropped item within 32 blocks that is seen). Caller filters
/// `wanted` by profession/species pickup rules.
///
/// Returns the nearest wanted item AND its position: the
/// typed memory stores only the entity (vanilla
/// `NEAREST_VISIBLE_WANTED_ITEM` shape), but the behaviour
/// that consumes it (piglin GoToWantedItem) walks to a
/// position, and discarding it here is what kept entities
/// on its string-keyed `wanted_item` pos memory as a
/// second owner. Returning `(who, pos)` lets the adopting
/// call site take the walk target from this one sensor
/// verdict and delete that write+read in the same diff;
/// `None` (nothing wanted+seen in range) erases the
/// memory, exactly as before. A non-finite self/item
/// position senses nothing for that item (NaN distance
/// never passes the range check) instead of storing a
/// garbage target, and equal distances break ties by
/// runtime id then `is_player`, as `sense_nearest_living`
/// does, so the verdict does not depend on input order.
pub fn sense_nearest_wanted_item(
    brain: &mut Brain,
    self_pos: Vec3,
    items: &[(EntityRef, Vec3, bool)], // (item entity, pos, wanted+seen)
) -> Option<(EntityRef, Vec3)> {
    let nearest = items
        .iter()
        .filter(|(_, _, wanted)| *wanted)
        .map(|(who, pos, _)| (*who, *pos, self_pos.dist_sqr_guarded(*pos)))
        .filter(|(_, _, d2)| *d2 <= BEDROCK_WANTED_ITEM_RANGE * BEDROCK_WANTED_ITEM_RANGE)
        .min_by(|a, b| a.2.total_cmp(&b.2)
            .then_with(|| a.0.runtime_id.cmp(&b.0.runtime_id))
            .then_with(|| a.0.is_player.cmp(&b.0.is_player)));
    match nearest {
        Some((who, pos, _)) => {
            brain.set(MemoryKind::NearestVisibleWantedItem,
                      MemoryValue::Entity(who));
            Some((who, pos))
        }
        None => {
            brain.erase(MemoryKind::NearestVisibleWantedItem);
            None
        }
    }
}

// ---------------------------------------------------------------------------
// Targeting state (Horizon goals.rs NearestTarget/HurtByTarget shape)
// ---------------------------------------------------------------------------

/// Target-goal memory: a must-see target is kept through brief LOS
/// loss (`unseen_memory_ticks`, vanilla default 60) chasing the last
/// known position, then forgotten. Hurt-by targets get the longer
/// window the caller passes.
#[derive(Clone, Debug, Default)]
pub struct TargetState {
    pub target: Option<EntityRef>,
    pub last_seen_tick: u64,
    pub last_known_pos: Option<Vec3>,
    pub unseen_memory_ticks: u64,
    pub must_see: bool,
}
impl TargetState {
    /// Entities default: must-see with the
    /// [`BEDROCK_TARGET_UNSEEN_TICKS`] unseen window. `Mob::new`
    /// should call this instead of `TargetState::new(true, 60)`.
    pub fn bedrock() -> Self {
        Self::new(true, BEDROCK_TARGET_UNSEEN_TICKS)
    }
    pub fn new(must_see: bool, unseen_memory_ticks: u64) -> Self {
        Self {
            target: None,
            last_seen_tick: 0,
            last_known_pos: None,
            unseen_memory_ticks,
            must_see,
        }
    }
    pub fn acquire(&mut self, who: EntityRef, pos: Vec3, now: u64) {
        self.target = Some(who);
        self.last_seen_tick = now;
        // A non-finite pos is no position at all: storing
        // it poisoned the chase point (and entities'
        // last-known mirror) with NaN. Keep the target
        // for the unseen window; a finite sighting on a
        // later tick fills the position in.
        self.last_known_pos = pos.is_finite().then_some(pos);
    }
    pub fn clear(&mut self) {
        self.target = None;
        self.last_known_pos = None;
    }
    /// One tick of `canContinueToUse`: refresh on sight, expire when
    /// unseen past the memory window or out of follow range.
    /// `seen` is the target's own snapshot when the caller observed
    /// it this tick (visible or not); `None` — or a snapshot of a
    /// different entity — means "not observed", NOT "dead", so the
    /// unseen-memory window governs. A caller that knows the target
    /// died/was removed must pass its (invalid) snapshot or call
    /// `clear`, as vanilla reads the live target reference.
    /// Returns whether the target is still held.
    pub fn tick(
        &mut self,
        now: u64,
        self_pos: Vec3,
        follow_range: f64,
        seen: Option<&Sensed>,
    ) -> bool {
        let Some(target) = self.target else { return false };
        // Invalid range holds nothing even when the
        // target was not observed this tick: the range
        // check below only ran on a seen snapshot, so
        // `seen: None` + NaN/negative range (and
        // `must_see: false`) held the target forever.
        if !follow_range.is_finite() || follow_range <= 0.0 {
            self.clear();
            return false;
        }
        // The fields are public (entities seeds the
        // restored-target shape directly), so a
        // non-finite last-known can bypass `acquire`;
        // drop it instead of mirroring NaN onward. A
        // finite sighting below refills it this tick.
        if self.last_known_pos.is_some_and(|p| !p.is_finite()) {
            self.last_known_pos = None;
        }
        if let Some(s) = seen.filter(|s| s.who == target) {
            if !valid_target(s) {
                // Target dead/invulnerable/creative: forget now.
                self.clear();
                return false;
            }
            // A non-finite mob/seen position is not a
            // sighting: its NaN distance never exceeded
            // the follow range, yet `visible` refreshed
            // the unseen clock and the NaN overwrote
            // last-known, holding/chasing NaN forever.
            // Skip refresh/overwrite/range exactly as
            // for an unobserved target, so the must-see
            // window below governs expiry.
            if self_pos.is_finite() && s.pos.is_finite() {
                if s.visible {
                    self.last_seen_tick = now;
                }
                // Single-source the chase position in
                // `chase_pos` (live pos when visible,
                // last known otherwise -- exactly the
                // assignment this replaces, so the
                // helper is tick-driven, not a second
                // owner).
                self.last_known_pos = self.chase_pos(Some(s));
                // Out of follow range forgets now, but
                // only on a visible sighting (invalid
                // range already cleared above, before
                // the seen/unseen split). A hidden
                // snapshot's live pos is through-wall
                // knowledge `chase_pos` refuses above;
                // range-checking it forgot the target
                // instantly the tick it stepped behind
                // a wall out of range, bypassing the
                // must-see unseen window below that
                // governs every other hidden tick.
                if s.visible
                    && self_pos.dist_sqr_guarded(s.pos)
                        > follow_range * follow_range {
                    self.clear();
                    return false;
                }
            }
        }
        if self.must_see && now.saturating_sub(self.last_seen_tick) > self.unseen_memory_ticks {
            self.clear();
            return false;
        }
        true
    }
    /// Where to path: live position when seen this tick, else the
    /// last known position (never through-wall tracking).
    pub fn chase_pos(&self, seen: Option<&Sensed>) -> Option<Vec3> {
        match seen {
            // Only the target's own live position, never some other
            // entity the caller happened to snapshot, and never a
            // non-finite one (fall back to last known instead).
            Some(s) if s.visible && Some(s.who) == self.target
                && s.pos.is_finite() => Some(s.pos),
            _ => self.last_known_pos.filter(|p| p.is_finite()),
        }
    }
}

/// Nearest valid candidate of the wanted kinds within detection
/// range (`NearestAttackableTargetGoal` scan, interval-polled by the
/// caller with `reduced_tick_delay`).
pub fn nearest_attackable<'a>(
    self_pos: Vec3,
    follow_range: f64,
    candidates: &'a [Sensed],
    want: impl Fn(&Sensed) -> bool,
) -> Option<&'a Sensed> {
    // An invalid follow range holds no target (the
    // `detection_range`/`TargetState::tick` rule): it
    // collapses the detection range to 0, and a
    // co-located candidate then passed `0 <= 0 * 0`,
    // so a zero/negative/NaN/infinite range still
    // acquired whatever stood exactly on the mob.
    if !follow_range.is_finite() || follow_range <= 0.0 {
        return None;
    }
    candidates
        .iter()
        .filter(|c| valid_target(c) && c.visible && want(c))
        // Carry the squared distance computed for the
        // range check into the tie-break: recomputing
        // both sides' distances inside `min_by` priced
        // every candidate ~3x per scan (the other
        // sensors already carry theirs).
        .filter_map(|c| {
            let r = detection_range(follow_range, c, false);
            let d2 = self_pos.dist_sqr_guarded(c.pos);
            (d2 <= r * r).then_some((c, d2))
        })
        .min_by(|a, b| {
            a.1.total_cmp(&b.1)
                .then_with(|| a.0.who.runtime_id.cmp(&b.0.who.runtime_id))
                // Same runtime id in the mob/player
                // namespaces at equal distance: break
                // the tie as the other sensors do, so
                // the verdict is input-order free
                // (`min_by` alone kept the last equal).
                .then_with(|| a.0.who.is_player.cmp(&b.0.who.is_player))
        })
        .map(|(c, _)| c)
}

// ---------------------------------------------------------------------------
// Navigation & pathfinding (Horizon nav.rs + path.rs, adapted)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKind {
    Ground,
    WallClimber,
    Water { breach: bool },
    Flying,
    Amphibious { prefers_shallow: bool },
}

/// `PathType` with vanilla malus costs (negative = impassable).
/// Per-mob overrides live in `PathProfile` (e.g. undead avoid sun is
/// a navigation flag, striders walk lava, bees fly over water).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PathType {
    Blocked,
    Open,
    Walkable,
    WalkableDoor,
    Trapdoor,
    PowderSnow,
    DangerPowderSnow,
    Fence,
    Lava,
    Water,
    WaterBorder,
    Rail,
    UnpassableRail,
    DangerFire,
    DamageFire,
    DangerOther,
    DamageOther,
    StickyHoney,
    Cocoa,
    DamageCautious,
    DangerTrapdoor,
    Breach,
    Leaves,
    Sticky,
    BigMobsCloseToDanger,
}
impl PathType {
    pub fn malus(self) -> f32 {
        match self {
            Self::Blocked | Self::Fence | Self::Lava | Self::PowderSnow
            | Self::DangerPowderSnow | Self::Leaves => -1.0,
            Self::Water | Self::WaterBorder | Self::DangerFire
            | Self::DangerOther | Self::StickyHoney | Self::Sticky => 8.0,
            Self::DamageFire | Self::DamageOther => 16.0,
            Self::Breach | Self::BigMobsCloseToDanger => 4.0,
            _ => 0.0,
        }
    }
}

/// Per-mob pathfinding profile: footprint + malus overrides + flags
/// (`Mob.getPathfindingMalus`, navigation can-open/pass doors etc.).
#[derive(Clone, Debug)]
pub struct PathProfile {
    pub kind: NavKind,
    pub width: f32,
    pub height: f32,
    pub can_open_doors: bool,
    pub can_pass_doors: bool,
    pub can_float: bool,
    pub avoid_sun: bool,
    pub max_fall: i32,
    overrides: FastMap<PathType, f32>,
}
impl Default for PathProfile {
    fn default() -> Self {
        Self {
            kind: NavKind::Ground,
            width: 0.6,
            height: 1.95,
            can_open_doors: false,
            can_pass_doors: true,
            can_float: true,
            avoid_sun: false,
            max_fall: 3,
            overrides: FastMap::default(),
        }
    }
}
impl PathProfile {
    pub fn set_malus(&mut self, t: PathType, malus: f32) {
        self.overrides.insert(t, malus);
    }
    pub fn malus(&self, t: PathType) -> f32 {
        // Hot path: most profiles carry no overrides, and
        // hashing the type just to miss cost more than the
        // match below on every A* cell priced.
        if !self.overrides.is_empty() {
            if let Some(m) = self.overrides.get(&t) {
                // A NaN override is no price at all:
                // `worst.max(NaN)` in `find_path` ignored
                // it (Rust `f32::max` drops NaN), so the
                // node priced free instead of impassable.
                // Fail closed as vanilla's -1 malus, the
                // same verdict a negative override gets.
                return if m.is_nan() { -1.0 } else { *m };
            }
        }
        match (self.kind, t) {
            // Shallow-preferring amphibians (frog) pay for deep
            // water; the border/shallow node stays free.
            (NavKind::Amphibious { prefers_shallow: true },
             PathType::Water) => 2.0,
            // Water/amphibious mobs treat water as home ground.
            (NavKind::Water { .. } | NavKind::Amphibious { .. },
             PathType::Water | PathType::WaterBorder) => 0.0,
            (NavKind::Flying, PathType::Open | PathType::Walkable) => 0.0,
            _ => t.malus(),
        }
    }
    /// Footprint in whole cells (wide mobs cannot use 1-wide gaps).
    /// Clamped to 1..=16: a non-finite/huge width cast to
    /// `i32::MAX` cells and `find_path`'s footprint loops
    /// would never finish; no Bedrock mob is wider/taller
    /// than 16 cells, so sane profiles are unchanged.
    pub fn width_cells(&self) -> i32 {
        (self.width.ceil() as i32).clamp(1, 16)
    }
    pub fn height_cells(&self) -> i32 {
        (self.height.ceil() as i32).clamp(1, 16)
    }
}

/// World view the pathfinder needs. Wiring implements this over
/// `entities::BlockAccess` (block name -> PathType classification
/// stays with the block lane; a default classifier is provided).
pub trait PathWorld {
    fn path_type(&self, pos: BlockPos) -> PathType;
    /// Sky-exposed (for avoid-sun costing); default: never.
    fn sky_exposed(&self, _pos: BlockPos) -> bool { false }
}

/// Default block-name -> PathType classification for wiring over
/// Bedrock block names (`minecraft:...`). Conservative: unknown
/// solid-looking names are Blocked at feet level and Walkable is
/// decided by the caller checking the block below — see
/// `classify_column`.
pub fn classify_block(name: &str) -> PathType {
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    match n {
        "air" | "cave_air" | "void_air" => PathType::Open,
        // Terrain solids filling almost every priced
        // column (the block below the feet, the head
        // cell's ground): without an arm each fell
        // through the whole match + suffix guards to
        // the Blocked default below, twice per cell
        // the adapter prices. Same Blocked verdict,
        // matched early; none of these names hits a
        // later exact/suffix arm (`snow` the layer and
        // `magma_block` stay on their own arms).
        "stone" | "dirt" | "grass_block" | "gravel" | "sand"
        | "bedrock" | "deepslate" | "netherrack" | "cobblestone"
        | "podzol" | "mycelium" | "coarse_dirt" | "mud" | "clay"
        | "granite" | "diorite" | "andesite" | "tuff" | "calcite"
        | "sandstone" | "red_sand" | "obsidian" | "ice"
        | "packed_ice" | "blue_ice" | "snow_block" | "moss_block"
        | "pale_moss_block" | "rooted_dirt" | "end_stone"
        | "basalt" | "blackstone" | "soul_sand" | "soul_soil"
        | "glowstone" | "farmland" | "dirt_path" | "grass_path"
            => PathType::Blocked,
        // Kelp/seagrass/bubble column are permanently
        // waterlogged in vanilla (their fluid state is
        // water), so the node evaluator prices them
        // WATER, not OPEN. As Open, a kelp column over
        // sand priced Walkable at feet: a pure water
        // mob's node check rejected it, so fish could
        // not path at seabed level through a kelp
        // forest / seagrass bed (and a bubble column
        // over magma read DangerOther instead of the
        // water node a fish rides), while a ground mob
        // priced the same submerged column at malus 0
        // instead of water's 8. `kelp_plant` is the
        // Java stalk id (Bedrock `kelp`, as
        // `snow_layer` above); air over any of them is
        // WaterBorder via `classify_column`, exactly
        // as air over water.
        "water" | "flowing_water" | "kelp" | "kelp_plant"
        | "seagrass" | "tall_seagrass" | "bubble_column"
            => PathType::Water,
        "lava" | "flowing_lava" => PathType::Lava,
        "fire" | "soul_fire" => PathType::DamageFire,
        // Bedrock ids are `magma` / `web` (the Java
        // `magma_block` / `cobweb` kept, as `snow_layer`
        // above): without them magma fell to Blocked, so
        // air over it priced Walkable and mobs pathed
        // across a magma floor at no malus, and a cobweb
        // column priced Blocked at feet and head, sealing
        // it for the live A* instead of Sticky.
        "campfire" | "soul_campfire" | "magma_block" | "magma"
            => PathType::DamageOther,
        "cactus" | "sweet_berry_bush" | "wither_rose" => PathType::DamageOther,
        "powder_snow" => PathType::PowderSnow,
        "honey_block" => PathType::StickyHoney,
        "cobweb" | "web" => PathType::Sticky,
        // Vanilla: lily pad is DANGER_TRAPDOOR, dripstone tip is
        // DAMAGE_CAUTIOUS (both were falling through to Blocked).
        "lily_pad" | "waterlily" => PathType::DangerTrapdoor,
        "pointed_dripstone" => PathType::DamageCautious,
        "rail" | "powered_rail" | "detector_rail" | "activator_rail" => PathType::Rail,
        "cocoa" => PathType::Cocoa,
        // No-collision decoration a mob walks straight through;
        // without these every grass tuft is a wall to the A*.
        "short_grass" | "tall_grass" | "fern" | "large_fern"
        | "dead_bush" | "dandelion" | "poppy" | "blue_orchid"
        | "allium" | "azure_bluet" | "red_tulip" | "orange_tulip"
        | "white_tulip" | "pink_tulip" | "oxeye_daisy" | "cornflower"
        | "lily_of_the_valley" | "sunflower" | "lilac" | "rose_bush"
        | "peony" | "pink_petals" | "torchflower" | "pitcher_plant"
        | "cave_vines" | "glow_lichen" | "hanging_roots" | "vine"
        | "ladder" | "scaffolding" | "snow_layer" | "tripwire"
        | "torch" | "soul_torch" | "redstone_torch" | "wall_torch"
        | "soul_wall_torch" | "redstone_wall_torch"
        | "sugar_cane" | "nether_sprouts" | "crimson_roots"
        | "warped_roots" | "warped_fungus" | "crimson_fungus"
        | "brown_mushroom" | "red_mushroom"
        // Crops and other no-collision plants mobs walk through
        // (farmer paths would otherwise treat a wheat field as
        // a wall), plus small wall/floor decoration. Beetroot
        // carries both ids: Java `beetroots`, Bedrock singular
        // `beetroot` (block_tick accepts both; only the Java
        // form here priced a Bedrock beetroot field Blocked).
        | "wheat" | "carrots" | "potatoes" | "beetroots" | "beetroot"
        | "melon_stem" | "pumpkin_stem" | "nether_wart"
        | "torchflower_crop" | "pitcher_crop" | "sculk_vein"
        | "pale_hanging_moss" | "open_eyeblossom"
        | "closed_eyeblossom" | "lever" | "tripwire_hook"
        | "flower_pot"
        // No-collision blocks worldgen actually places that
        // were falling through to Blocked, so the live A*
        // (entities find_path_wide -> find_path -> adapter
        // classify_column) treated whole vine/coral/azalea
        // columns as walls: nether + cave vines, lush-cave
        // spore blossom / small dripleaf / azalea bushes,
        // sea pickles and frog spawn on water, mangrove
        // propagules, amethyst buds/cluster, redstone wire
        // and unlit redstone torches. Vanilla node
        // evaluator prices all of these OPEN (no collision
        // shape); entities' own non-solid list already
        // agrees for the vine/spore/azalea names, so this
        // single-sources path pricing with it instead of
        // dual-driving. Coral plants/fans and saplings are
        // the suffix arms below (coral BLOCKS stay solid).
        | "weeping_vines" | "twisting_vines"
        | "cave_vines_head_with_berries"
        | "cave_vines_body_with_berries" | "spore_blossom"
        | "azalea" | "flowering_azalea"
        | "small_dripleaf_block" | "small_dripleaf"
        | "sea_pickle" | "frog_spawn" | "mangrove_propagule"
        | "amethyst_cluster" | "small_amethyst_bud"
        | "medium_amethyst_bud" | "large_amethyst_bud"
        | "redstone_wire" | "unlit_redstone_torch"
        // Bamboo stalk and resin clump (1.21.50 pale
        // garden, grows on logs like glow lichen) have
        // no collision and are walked through; both fell
        // to Blocked, so the live A* treated bamboo
        // jungle / resin-clump columns as walls. Exact
        // names only: `bamboo_block`/`resin_block` stay
        // solid below.
        | "bamboo" | "resin_clump"
        // Bedrock ids the Java-shaped arms above miss:
        // the snow LAYER is `minecraft:snow` (worldgen
        // places it as the snowy top block; only the
        // Java `snow_layer` was listed, so feet-in-snow
        // priced Blocked and the live A* treated every
        // snow-covered column as a wall -- `snow_block`
        // stays solid), bare legacy `button` /
        // `pressure_plate` (the suffix arms need the
        // underscore), and the no-collision technical
        // blocks `light_block` / `structure_void`
        // (entities' NON_SOLID_BLOCKS already lists all
        // of these; single-source path pricing with it).
        | "snow" | "button" | "pressure_plate"
        | "light_block" | "structure_void"
        // Same bare-id shape for the suffix arms below:
        // Bedrock carries carpet colour / sapling type /
        // coral kind in block state under the bare
        // `carpet` / `sapling` / `coral` / `coral_fan` /
        // `coral_wall_fan` ids, which `*_carpet` /
        // `*_sapling` / `*_coral*` never match, so each
        // priced Blocked at feet (air over it Walkable)
        // and sealed its column for a 2-tall mob.
        // `coral_block` stays solid below. The torch
        // list above likewise misses the Bedrock
        // torch-in-water id `underwater_torch`.
        | "carpet" | "sapling" | "coral" | "coral_fan"
        | "coral_wall_fan" | "underwater_torch"
        // Bedrock storage ids for plants listed above
        // under their Java names only: worldgen stamps
        // `deadbush` (dead_bush), `reeds` (sugar_cane)
        // and `grass` (short_grass) -- features.rs
        // aliases exactly these three back -- and the
        // Bedrock tripwire/frog-spawn ids are
        // `trip_wire`/`frogspawn`, not the Java
        // `tripwire`/`frog_spawn` above. All five fell
        // to Blocked, so the live A* treated every
        // dead-bush / cane / grass-tuft column in a
        // generated desert, riverbank or plains as a
        // wall (air over it Walkable, head cell
        // rejected). `grass_block` stays solid above.
        | "deadbush" | "reeds" | "grass" | "trip_wire"
        | "frogspawn"
        // Same legacy storage shape, the aux-carrying
        // plant ids: `double_plant` (sunflower/lilac/
        // tall_grass/large_fern/rose_bush/peony by aux),
        // `red_flower` (poppy..lily_of_the_valley),
        // `yellow_flower` (dandelion) and `tallgrass`
        // (short_grass) -- every aux variant already
        // prices Open under its Java name above, so the
        // bare id is Open name-only too; without it a
        // flower/tall-grass column priced Blocked at
        // feet (Walkable on top, headroom-rejected) and
        // sealed for a 2-tall mob. `coral_fan_dead` is
        // the same miss in the coral suffix family
        // (`_coral_fan` never matches the `_dead` tail);
        // `coral_block` stays solid below.
        | "double_plant" | "red_flower" | "yellow_flower"
        | "tallgrass" | "coral_fan_dead"
        // Portal blocks have no collision: feet/head in
        // a nether portal priced Blocked, so the live
        // A* could never route through the portal plane
        // (and the head-cell check rejected it too),
        // while air over an end portal/gateway priced
        // Walkable ground over a hole mobs fall/teleport
        // through. Bedrock id is `portal` (Java/Horizon
        // `nether_portal` kept, as `snow_layer` above);
        // entities' NON_SOLID_BLOCKS lists all three
        // Bedrock ids. `end_portal_frame` is solid and
        // stays Blocked below.
        | "portal" | "nether_portal" | "end_portal"
        | "end_gateway"
        => PathType::Open,
        // Iron doors/trapdoors need redstone; name-only
        // classification cannot see an open state, so they block.
        "iron_door" | "iron_trapdoor" => PathType::Blocked,
        // Bedrock legacy ids without a suffix the arms below catch.
        "fence" => PathType::Fence,
        // Flowering azalea leaves are leaves (LEAVES malus
        // -1): the `_leaves` suffix arm below misses the
        // Bedrock `_flowered` id, so it fell to Blocked --
        // impassable at feet, but classify_column priced
        // air over it Walkable and mobs pathed across the
        // flowering canopy. The azalea BUSH above stays
        // Open (no collision), as in vanilla.
        "leaves" | "leaves2" | "azalea_leaves_flowered"
            => PathType::Leaves,
        // Bedrock legacy log ids are solid trunk: Blocked at
        // feet, Walkable ground below via classify_column —
        // named explicitly so the legacy ids never fall into
        // a suffix arm by accident.
        "log" | "log2" | "wood" => PathType::Blocked,
        "trapdoor" => PathType::Trapdoor,
        _ if n.ends_with("_carpet") || n.ends_with("_button")
            || n.ends_with("_pressure_plate") || n.ends_with("_sign")
            || n.ends_with("_banner") || n.ends_with("_candle")
            || n == "candle" => PathType::Open,
        // Saplings and coral plants/fans (live + dead) have
        // no collision: OPEN. Coral BLOCKS end in
        // `_coral_block`, which none of these suffixes
        // match, so reef structure stays solid ground.
        _ if n.ends_with("_sapling") || n.ends_with("_coral")
            || n.ends_with("_coral_fan")
            || n.ends_with("_coral_wall_fan") => PathType::Open,
        // Fence gates are passable like doors in name-only
        // classification (an open pen gate must not seal the pen;
        // a closed one is the wiring lane's state to refine).
        _ if n == "fence_gate" || n.ends_with("_fence_gate")
            || n.ends_with("_door") => PathType::WalkableDoor,
        _ if n.ends_with("_trapdoor") => PathType::Trapdoor,
        // Iron bars and glass panes are FENCE in vanilla's
        // node evaluator (thin barriers a mob can neither
        // stand in nor on); without an arm they fell to
        // Blocked at feet but air over them priced
        // Walkable, so ground mobs stepped up and pathed
        // across the top of a bars/pane barrier line.
        _ if n == "iron_bars" || n.ends_with("_pane")
            || n.ends_with("_fence") || n.ends_with("_wall")
            => PathType::Fence,
        _ if n.ends_with("_leaves") => PathType::Leaves,
        _ => PathType::Blocked,
    }
}

/// Path type of a feet position given the block there and below:
/// open air over solid ground is Walkable; air over air is Open
/// (a drop the evaluator prices by fall height).
pub fn classify_column(feet: &str, below: &str) -> PathType {
    let f = classify_block(feet);
    if f != PathType::Open { return f; }
    match classify_block(below) {
        PathType::Open => PathType::Open,
        PathType::Water => PathType::WaterBorder,
        PathType::Lava => PathType::Lava,
        PathType::DamageFire => PathType::DangerFire,
        PathType::DamageOther => PathType::DangerOther,
        PathType::PowderSnow => PathType::DangerPowderSnow,
        PathType::Trapdoor => PathType::DangerTrapdoor,
        PathType::StickyHoney => PathType::StickyHoney,
        PathType::Sticky => PathType::Sticky,
        // Standing on leaves/fence is not a path node
        // in vanilla (LEAVES/FENCE malus -1): without this, mobs
        // happily path across tree canopies and fence lines.
        PathType::Leaves => PathType::Leaves,
        PathType::Fence => PathType::Fence,
        // Air over a thin passable block keeps that
        // block's type, not Walkable/Blocked: this same
        // column pricing is read for the HEAD cell above
        // such a block at feet (rail/cocoa/trapdoor/lily
        // pad/fence gate), where Walkable/Blocked read
        // as a solid head and sealed the column for
        // every 2-tall mob -- an open pen gate, a rail
        // crossing and a lily-pad step were all walls.
        // Malus is 0 either way at feet; a door/gate top
        // node still needs `can_pass_doors` in
        // `find_path`, exactly as the through node does.
        PathType::WalkableDoor => PathType::WalkableDoor,
        PathType::Rail => PathType::Rail,
        PathType::Cocoa => PathType::Cocoa,
        PathType::DangerTrapdoor => PathType::DangerTrapdoor,
        PathType::DamageCautious => PathType::DangerOther,
        _ => PathType::Walkable,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub nodes: Vec<BlockPos>,
    pub index: usize,
    /// True when the goal was unreachable and this is the closest
    /// partial path (vanilla returns it; mobs walk it and repath).
    pub partial: bool,
    pub cost: f32,
}
impl Path {
    pub fn is_done(&self) -> bool { self.index >= self.nodes.len() }
    pub fn advance(&mut self) {
        // Public index: saturate instead of overflowing
        // a hand-built finished path at `usize::MAX`.
        self.index = self.index.saturating_add(1);
    }
    pub fn end(&self) -> Option<BlockPos> { self.nodes.last().copied() }
    pub fn next_node(&self) -> Option<BlockPos> { self.nodes.get(self.index).copied() }
    pub fn same_as(&self, other: Option<&Path>) -> bool {
        other.is_some_and(|o| o.nodes == self.nodes)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct OpenNode {
    f: f32,
    /// Heuristic this entry was pushed with (`f` is
    /// `g + h`): the pop's stale check and closest-node
    /// tracking read it back instead of recomputing
    /// `heuristic(pos)` (i64 diffs + `sqrt`) per pop.
    /// Same closure, same inputs, so the stored value
    /// is bit-for-bit the recomputed one; heap order
    /// still reads `f`/pos only.
    h: f32,
    pos: BlockPos,
}
impl Eq for OpenNode {}
impl PartialOrd for OpenNode {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> { Some(self.cmp(o)) }
}
impl Ord for OpenNode {
    // BinaryHeap is a max-heap: reverse so lowest f pops first.
    fn cmp(&self, o: &Self) -> Ordering {
        o.f.total_cmp(&self.f).then_with(|| (self.pos.x, self.pos.y, self.pos.z).cmp(&(o.pos.x, o.pos.y, o.pos.z)))
    }
}

/// FxHash-style hasher for the A* maps and brain
/// memories: keys are small integer tuples (`BlockPos` /
/// `PathType`) hashed thousands of times per search, or
/// the closed `MemoryKind` set hashed several times per
/// mob tick, where the default SipHash costs more than
/// the work it indexes. Not DoS-resistant -- keys come
/// from mob positions / internal kinds, never from the
/// wire -- and hash order is unobservable (the A* maps
/// are not iterated; brain expiry is order-free and
/// `memory_names` sorts).
#[derive(Default)]
struct FastHasher(u64);
impl FastHasher {
    #[inline]
    fn mix(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v)
            .wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}
impl std::hash::Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 { self.0 }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes { self.mix(u64::from(b)); }
    }
    #[inline]
    fn write_u8(&mut self, n: u8) { self.mix(u64::from(n)); }
    #[inline]
    fn write_u16(&mut self, n: u16) { self.mix(u64::from(n)); }
    #[inline]
    fn write_u32(&mut self, n: u32) { self.mix(u64::from(n)); }
    #[inline]
    fn write_u64(&mut self, n: u64) { self.mix(n); }
    #[inline]
    fn write_usize(&mut self, n: usize) { self.mix(n as u64); }
    #[inline]
    fn write_i8(&mut self, n: i8) { self.mix(n as u64); }
    #[inline]
    fn write_i16(&mut self, n: i16) { self.mix(n as u64); }
    #[inline]
    fn write_i32(&mut self, n: i32) { self.mix(n as u64); }
    #[inline]
    fn write_i64(&mut self, n: i64) { self.mix(n as u64); }
    #[inline]
    fn write_isize(&mut self, n: isize) { self.mix(n as u64); }
}
#[derive(Clone, Copy, Default)]
struct FastBuildHasher;
impl std::hash::BuildHasher for FastBuildHasher {
    type Hasher = FastHasher;
    #[inline]
    fn build_hasher(&self) -> FastHasher { FastHasher(0) }
}
type FastMap<K, V> = HashMap<K, V, FastBuildHasher>;

/// A* over block columns (Horizon path.rs `Finder` shape): 8-way
/// horizontal moves with corner-cut prevention, step up 1, drop up
/// to `profile.max_fall`, malus-priced nodes, footprint width check,
/// bounded visited nodes (`follow_range * 16` in vanilla; caller
/// passes the budget), partial path to the closest node when the
/// goal cannot be reached. A Walkable node (air over solid, the
/// vanilla `WalkNodeEvaluator` branch that calls
/// `checkNeighbourBlocks`) also pays the neighbour malus: beside
/// lava/fire it is DANGER_FIRE, beside a damaging block
/// DANGER_OTHER, beside water WATER_BORDER (Horizon path.rs
/// `check_neighbours_with` + data.rs `vanilla_adjacent`; the
/// worst adjacent malus wins, see below) -- without it a
/// ground mob priced the lava shore and the pond edge at 0
/// and hugged hazards whenever
/// that was a step shorter than the safe route. Column types are
/// cached for the search: resolve/footprint/diagonal checks
/// re-query the same cells, and the cache pays for the neighbour
/// scan instead of multiplying adapter block lookups. The
/// priced-node (`walkable`) and resolved-column (`resolve`)
/// results are cached the same way: a cell is re-asked by
/// every parent that can step into it and again by the
/// diagonal corner-cut checks, and re-pricing it meant
/// re-running the footprint + 24-cell neighbour scan each
/// time (the type cache alone did not stop that).
pub fn find_path(
    world: &dyn PathWorld,
    profile: &PathProfile,
    start: BlockPos,
    goal: BlockPos,
    max_visited: usize,
) -> Option<Path> {
    if start == goal {
        return Some(Path { nodes: vec![start], index: 0, partial: false, cost: 0.0 });
    }
    // Per-search column-type cache (see the doc above): the
    // world does not change during one A*, so a cell prices
    // identically every time resolve/footprint/neighbours ask.
    // Bounded pre-size: the production budget is 768 nodes,
    // so this avoids rehash growth on a full search without
    // over-allocating for a caller passing a huge budget.
    let reserve = max_visited.min(512);
    let type_cache: std::cell::RefCell<FastMap<BlockPos, PathType>> =
        std::cell::RefCell::new(
            FastMap::with_capacity_and_hasher(reserve,
                                              FastBuildHasher));
    // Profile scalars are invariant for the whole search;
    // hoist them out of the per-cell closures below.
    let width_cells = profile.width_cells();
    let height_cells = profile.height_cells();
    let max_fall = profile.max_fall.clamp(0, 256);
    // Exactly 0 is free (fire-immune override); the
    // default Lava malus is -1 (impassable), which
    // `<= 0.0` also matched, so every mob priced the
    // lava shore free and hugged it.
    let lava_free = profile.malus(PathType::Lava) == 0.0;
    let danger_fire_malus = profile.malus(PathType::DangerFire);
    let danger_other_malus = profile.malus(PathType::DangerOther);
    let water_border_malus = profile.malus(PathType::WaterBorder);
    let damage_cautious_malus =
        profile.malus(PathType::DamageCautious);
    let path_type = |p: BlockPos| -> PathType {
        if let Some(t) = type_cache.borrow().get(&p) { return *t; }
        let t = world.path_type(p);
        type_cache.borrow_mut().insert(p, t);
        t
    };
    // Vanilla `checkNeighbourBlocks` (Horizon
    // `check_neighbours_with`): 3x3x3 around the node, the
    // node's own column skipped. Neighbour types here are
    // column types (`classify_column` shape), so a lava pool
    // surface reads Lava and air over magma reads DangerOther
    // at the neighbour's feet level already; the dy arms catch
    // a hazard one level up/down beside the node. Lava only
    // endangers a mob lava itself endangers: a profile that
    // prices Lava free (fire-immune, set by the entities
    // caller) walks its shore free too, instead of the
    // DANGER_FIRE malus stranding a strider off its own lake.
    // The WORST adjacent malus prices the node, not the
    // first in dx/dy/dz scan order: first-match let a free
    // hazard scanned early mask a dearer one scanned late
    // (a frog between a pond at dz=-1, WATER_BORDER 0, and
    // lava at dz=+1 priced the shore free and hugged the
    // lava; a DamageCautious neighbour, malus 0, masked
    // every later hazard the same way). Single-hazard
    // nodes price exactly as vanilla. `None` = impassable:
    // a negative/non-finite neighbour malus is vanilla's
    // "never path here" for the derived Danger*/WaterBorder
    // node, but returning it as a price let
    // `worst.max(-1.0)` read the shore as free.
    let neighbour_malus = |p: BlockPos| -> Option<f32> {
        let mut worst = 0.0f32;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if dx == 0 && dz == 0 { continue; }
                    let adjacent = match path_type(
                        p.offset_saturating(dx, dy, dz)) {
                        PathType::DamageFire => Some(danger_fire_malus),
                        PathType::DangerFire if dy >= 0 =>
                            Some(danger_fire_malus),
                        PathType::Lava => {
                            if lava_free {
                                None
                            } else {
                                Some(danger_fire_malus)
                            }
                        }
                        // Danger*/WaterBorder are column
                        // types (air over the hazard), so
                        // the hazard sits one below the
                        // queried cell: at dy=-1 it is two
                        // below the node, outside vanilla's
                        // 3x3x3, and must not price it.
                        PathType::DamageOther => Some(danger_other_malus),
                        PathType::DangerOther if dy >= 0 =>
                            Some(danger_other_malus),
                        PathType::Water => Some(water_border_malus),
                        PathType::WaterBorder if dy >= 0 =>
                            Some(water_border_malus),
                        PathType::DamageCautious =>
                            Some(damage_cautious_malus),
                        _ => None,
                    };
                    if let Some(m) = adjacent {
                        if !m.is_finite() || m < 0.0 {
                            return None;
                        }
                        worst = worst.max(m);
                    }
                }
            }
        }
        Some(worst)
    };
    let walkable_uncached = |p: BlockPos| -> Option<f32> {
        // Footprint: every cell of the width square must be passable
        // at feet and head height.
        let w = width_cells;
        let h = height_cells;
        let mut worst = 0.0f32;
        for dx in 0..w {
            for dz in 0..w {
                for dy in 0..h {
                    let t = path_type(p.offset_saturating(dx, dy, dz));
                    let m = profile.malus(t);
                    // Doors only for mobs that can pass them, water
                    // only for mobs that can float/swim in it.
                    if t == PathType::WalkableDoor && !profile.can_pass_doors {
                        return None;
                    }
                    if matches!(t, PathType::Water | PathType::WaterBorder)
                        && matches!(profile.kind,
                                    NavKind::Ground | NavKind::WallClimber)
                        && !profile.can_float
                    {
                        return None;
                    }
                    if dy == 0 {
                        // Negative is vanilla impassable; a
                        // non-finite override (NaN already
                        // reads -1 in `malus`) must not price
                        // as a walkable node the A* can
                        // never actually enter, or a goal
                        // there stays partial instead of
                        // adjacency-reached.
                        if m < 0.0 || !m.is_finite() {
                            return None;
                        }
                        // A pure water mob's node must be in water:
                        // Open feet were accepted, so fish pathed
                        // through air across land. Breaching mobs
                        // (dolphin) may take an Open node at the
                        // vanilla BREACH malus.
                        if let NavKind::Water { breach } = profile.kind {
                            if !matches!(t, PathType::Water
                                         | PathType::WaterBorder
                                         | PathType::Breach)
                            {
                                if breach && t == PathType::Open {
                                    worst = worst.max(PathType::Breach.malus());
                                } else {
                                    return None;
                                }
                            }
                        }
                        worst = worst.max(m);
                        // Neighbour pricing only on the
                        // branch vanilla prices it: a
                        // Walkable node (air over solid).
                        // A node already in water/on a
                        // door/rail keeps its own type's
                        // malus, exactly as
                        // `walk_path_type` returns it
                        // without `checkNeighbourBlocks`.
                        if t == PathType::Walkable {
                            match neighbour_malus(
                                p.offset_saturating(dx, 0, dz))
                            {
                                Some(m) => {
                                    worst = worst.max(m)
                                }
                                None => return None,
                            }
                        }
                    } else if !matches!(t,
                        PathType::Open | PathType::Water
                        | PathType::WaterBorder | PathType::WalkableDoor
                        | PathType::Trapdoor | PathType::DangerTrapdoor
                        | PathType::Rail
                        | PathType::Cocoa | PathType::Breach
                        | PathType::DangerFire | PathType::DamageFire
                        | PathType::DangerOther | PathType::DamageOther
                        | PathType::Sticky | PathType::StickyHoney)
                    {
                        // Head/body cells must be genuinely passable:
                        // a Walkable/Blocked/Fence cell above the
                        // feet is a solid the mob would clip into.
                        return None;
                    }
                }
            }
        }
        if profile.avoid_sun && world.sky_exposed(p) {
            worst += 8.0;
        }
        // Vanilla BIG_MOBS_CLOSE_TO_DANGER: a mob wider than one
        // block pays malus 4 on nodes beside danger, since its
        // body overhangs the neighbouring cell.
        if profile.width > 1.0 {
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let t = path_type(p.offset_saturating(dx, 0, dz));
                if matches!(t, PathType::Lava | PathType::DamageFire
                            | PathType::DangerFire | PathType::DamageOther
                            | PathType::DangerOther | PathType::PowderSnow
                            | PathType::DangerPowderSnow)
                {
                    worst = worst.max(PathType::BigMobsCloseToDanger.malus());
                    break;
                }
            }
        }
        Some(worst)
    };
    // Priced-node cache (see the doc above): the world and
    // profile do not change during one A*, so a cell prices
    // identically for every parent/corner-check asking.
    let walkable_cache:
        std::cell::RefCell<FastMap<BlockPos, Option<f32>>> =
        std::cell::RefCell::new(
            FastMap::with_capacity_and_hasher(reserve,
                                              FastBuildHasher));
    let walkable = |p: BlockPos| -> Option<f32> {
        if let Some(m) = walkable_cache.borrow().get(&p) {
            return *m;
        }
        let m = walkable_uncached(p);
        walkable_cache.borrow_mut().insert(p, m);
        m
    };
    // Resolve a neighbour column to a feet position: same level
    // first, then step up 1, then drop up to max_fall (which may
    // exceed 4 for e.g. goats/cats). Same-level-first matters: a
    // column walkable at both levels is flat ground, not a step.
    // `max_fall` is clamped once above, like the footprint
    // cells: a huge public `max_fall` made this scan (and
    // the drop-clear scan below) effectively never finish
    // per neighbour; no Bedrock drop exceeds the world
    // height, so sane profiles are unchanged.
    let resolve_uncached =
        |x: i32, y: i32, z: i32| -> Option<(BlockPos, f32)> {
        // Fall-clear state, carried across drop depths:
        // the fall range `p.y + 1..y` grows by exactly
        // one cell (the new `p.y + 1`) per deeper `dy`,
        // so only that cell is priced per depth instead
        // of rescanning the whole range -- the rescan
        // made one unresolved cliff column cost
        // O(max_fall^2) type-cache lookups.
        let mut fall_blocked = false;
        for dy in std::iter::once(0).chain(std::iter::once(1))
            .chain((1..=max_fall).map(|d| -d))
        {
            let p = BlockPos::new(x, y.saturating_add(dy), z);
            // A drop must fall through clear cells: landing two
            // below a ledge block in the same column is not a
            // fall, it is clipping through the ledge. Once a
            // blocking cell is in the fall range, every
            // deeper landing's range still contains it, so
            // no deeper `dy` can resolve either: break
            // instead of re-proving the clip per depth.
            if dy < -1 {
                let entered = p.y.saturating_add(1);
                if entered < y && matches!(
                    path_type(BlockPos::new(x, entered, z)),
                    PathType::Blocked | PathType::Fence
                    | PathType::Leaves | PathType::Lava
                    | PathType::PowderSnow)
                {
                    fall_blocked = true;
                }
                if fall_blocked { break; }
            }
            if let Some(m) = walkable(p) {
                // Must have ground (or water) unless flying/swimming:
                // Open feet over Open below is a longer fall, priced
                // by continuing the scan instead of accepting air.
                // Amphibians walk/swim, they do not fly: without
                // them here a frog resolved the air column over
                // a chasm at the same level and pathed straight
                // across it on floating Open nodes (the vertical
                // move below already refuses amphibian air
                // columns on land; the horizontal resolve must
                // agree). Water/WaterBorder feet still resolve,
                // so pond entry/exit is unchanged.
                let feet = path_type(p);
                if feet == PathType::Open
                    && matches!(profile.kind, NavKind::Ground
                                | NavKind::WallClimber
                                | NavKind::Amphibious { .. })
                {
                    continue;
                }
                return Some((p, m));
            }
        }
        None
    };
    // Resolved-column cache: the diagonal corner-cut checks
    // re-resolve the orthogonal columns the cardinal moves
    // just resolved, and neighbouring parents re-ask the
    // same column at the same level.
    let resolve_cache: std::cell::RefCell<
        FastMap<BlockPos, Option<(BlockPos, f32)>>> =
        std::cell::RefCell::new(
            FastMap::with_capacity_and_hasher(reserve,
                                              FastBuildHasher));
    let resolve = |x: i32, y: i32, z: i32| -> Option<(BlockPos, f32)> {
        let key = BlockPos::new(x, y, z);
        if let Some(r) = resolve_cache.borrow().get(&key) {
            return *r;
        }
        let r = resolve_uncached(x, y, z);
        resolve_cache.borrow_mut().insert(key, r);
        r
    };
    let heuristic = |p: BlockPos| -> f32 {
        // i64 diffs: `p.x - goal.x` overflowed (panic in
        // debug, wrapped heuristic in release) for
        // opposite-extreme start/goal coordinates.
        let dx = (i64::from(p.x) - i64::from(goal.x)) as f32;
        let dy = (i64::from(p.y) - i64::from(goal.y)) as f32;
        let dz = (i64::from(p.z) - i64::from(goal.z)) as f32;
        (dx * dx + dy * dy + dz * dz).sqrt()
    };
    // One map for (g-score, parent), not two: every
    // successful relaxation used to hash the node three
    // times (get + insert here, insert in `came_from`)
    // and the search allocated both maps up front. The
    // entry API below hashes once per neighbour, and
    // the start's parent is itself (reconstruction
    // stops at `start` before reading it).
    let mut g_score: FastMap<BlockPos, (f32, BlockPos)> =
        FastMap::with_capacity_and_hasher(reserve, FastBuildHasher);
    let mut open = BinaryHeap::with_capacity(reserve);
    g_score.insert(start, (0.0, start));
    let start_h = heuristic(start);
    open.push(OpenNode { f: start_h, h: start_h, pos: start });
    // A walkable goal is reached exactly (stopping one node short
    // leaves melee mobs out of reach); adjacency only counts when
    // the goal cell itself cannot be stood in (target's own cell).
    // An Open goal cell prices walkable, but `resolve` never
    // enters an Open feet cell for a ground mob (and ground has
    // no vertical move), so exact reach was impossible and even
    // standing directly under an airborne target stayed partial;
    // count adjacency for that goal instead. Climbers/amphibians
    // keep exact reach: their vertical move can enter Open.
    let goal_walkable = walkable(goal).is_some()
        && !(profile.kind == NavKind::Ground
             && path_type(goal) == PathType::Open);
    let mut visited = 0usize;
    let mut closest = start;
    let mut closest_h = start_h;
    let mut closest_g = 0.0f32;
    let mut reached: Option<BlockPos> = None;
    while let Some(node) = open.pop() {
        let cur = node.pos;
        let g = g_score[&cur].0;
        // Stored at push time (see `OpenNode::h`):
        // identical to `heuristic(cur)`, no recompute.
        let h = node.h;
        if node.f > g + h + 0.001 { continue; } // stale
        visited += 1;
        if visited > max_visited.max(1) { break; }
        // Partial-path end: closest to the goal, cheapest on a
        // tie (vanilla best-node tracking).
        if h < closest_h - 0.001
            || ((h - closest_h).abs() <= 0.001 && g < closest_g)
        {
            closest_h = h;
            closest_g = g;
            closest = cur;
        }
        if cur == goal || (!goal_walkable && cur.manhattan(goal) <= 1) {
            reached = Some(cur);
            break;
        }
        // Stack buffer, not a fresh Vec per expansion: at
        // most 8 horizontal + 2 vertical neighbours.
        let mut neighbours = [(cur, 0.0f32); 10];
        let mut n_neighbours = 0usize;
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1),
                         (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let Some((next, malus)) = resolve(
                cur.x.saturating_add(dx), cur.y, cur.z.saturating_add(dz))
            else { continue };
            if dx != 0 && dz != 0 {
                // No corner cutting: both orthogonal cells must
                // resolve at this level or the diagonal's level
                // (resolving as a drop past a corner is still
                // cutting it).
                let side_ok = |sx: i32, sz: i32| resolve(sx, cur.y, sz)
                    .is_some_and(|(s, _)| s.y == cur.y || s.y == next.y);
                if !side_ok(cur.x.saturating_add(dx), cur.z)
                    || !side_ok(cur.x, cur.z.saturating_add(dz))
                {
                    continue;
                }
            }
            neighbours[n_neighbours] = (next, malus);
            n_neighbours += 1;
        }
        // Flyers, swimmers and wall-climbers also move vertically;
        // without this a bee/fish can never path to a goal above or
        // below its own level.
        if matches!(profile.kind, NavKind::Flying | NavKind::Water { .. }
                    | NavKind::Amphibious { .. } | NavKind::WallClimber)
        {
            for dy in [1, -1] {
                let next = cur.offset_saturating(0, dy, 0);
                // A wall-climber climbs a surface, not thin air:
                // some orthogonal cell at the destination level
                // must be solid to cling to. An amphibian only
                // moves vertically in/out of water, it does not
                // climb air columns on land either.
                let allowed = match profile.kind {
                    NavKind::WallClimber => [(1, 0), (-1, 0), (0, 1), (0, -1)]
                        .iter().any(|&(dx, dz)| matches!(
                            path_type(next.offset_saturating(dx, 0, dz)),
                            PathType::Blocked | PathType::Fence
                            | PathType::Leaves)),
                    NavKind::Amphibious { .. } => [cur, next].iter().any(|&q|
                        matches!(path_type(q), PathType::Water
                                 | PathType::WaterBorder)),
                    _ => true,
                };
                if allowed {
                    if let Some(malus) = walkable(next) {
                        neighbours[n_neighbours] = (next, malus);
                        n_neighbours += 1;
                    }
                }
            }
        }
        for &(next, malus) in &neighbours[..n_neighbours] {
            // Same value as the bottom-centre distance (the
            // +0.5 offsets cancel), from the integer deltas
            // instead of two Vec3 constructions + f64 diffs.
            let dx = (i64::from(next.x) - i64::from(cur.x)) as f64;
            let dy = (i64::from(next.y) - i64::from(cur.y)) as f64;
            let dz = (i64::from(next.z) - i64::from(cur.z)) as f64;
            let step = (dx * dx + dy * dy + dz * dz).sqrt() as f32;
            let tentative = g + step + malus;
            // Same verdict as the old
            // `tentative < get(..).unwrap_or(INFINITY)`
            // (a NaN/inf tentative still never lands),
            // priced with one hash instead of three.
            let better = match g_score.entry(next) {
                Entry::Occupied(mut e) => {
                    if tentative < e.get().0 {
                        *e.get_mut() = (tentative, cur);
                        true
                    } else {
                        false
                    }
                }
                Entry::Vacant(e) => {
                    if tentative < f32::INFINITY {
                        e.insert((tentative, cur));
                        true
                    } else {
                        false
                    }
                }
            };
            if better {
                let h = heuristic(next);
                open.push(OpenNode {
                    f: tentative + h, h, pos: next });
            }
        }
    }
    let end = reached.unwrap_or(closest);
    if end == start && reached.is_none() { return None; }
    let mut nodes = vec![end];
    let mut cur = end;
    while cur != start {
        cur = g_score.get(&cur)?.1;
        nodes.push(cur);
    }
    nodes.reverse();
    Some(Path {
        cost: g_score.get(&end).map_or(0.0, |e| e.0),
        nodes,
        index: 0,
        partial: reached.is_none(),
    })
}

/// LOS path smoothing: drop intermediate nodes the mob can walk
/// straight to (caller supplies the straight-line walkability check,
/// which needs block collision the pathfinder does not own).
pub fn smooth_path(path: &mut Path, can_walk_straight: impl Fn(BlockPos, BlockPos) -> bool) {
    // Only the un-walked tail is smoothed; nodes already passed
    // (and the index into them) are preserved, so smoothing a path
    // mid-follow never rewinds the mob to the start.
    let start = path.index.min(path.nodes.len().saturating_sub(1));
    if path.nodes.len() - start < 3 { return; }
    // Compact in place instead of building a fresh
    // `Vec` and freeing this buffer on every call:
    // kept nodes are a subsequence in the same order,
    // and `write` never passes the read cursor
    // (`write <= i - 1` each iteration, since both
    // advance at most once per step from
    // `write == i - 1`), so a kept node only ever
    // moves to an earlier, already-read slot and no
    // unread node is overwritten. Same kept nodes,
    // same index/`partial`/`cost`; no allocation.
    let last = *path.nodes.last().unwrap();
    let mut anchor = path.nodes[start];
    let mut write = start + 1;
    for i in start + 2..path.nodes.len() {
        if !can_walk_straight(anchor, path.nodes[i]) {
            anchor = path.nodes[i - 1];
            path.nodes[write] = anchor;
            write += 1;
        }
    }
    path.nodes[write] = last;
    path.nodes.truncate(write + 1);
    path.index = start;
}

/// Path follower (`PathNavigation`): waypoint advance, speed
/// modifier, stuck detection (no progress toward the waypoint over
/// the check window) and recompute throttling.
#[derive(Clone, Debug)]
pub struct Navigation {
    pub kind: NavKind,
    pub path: Option<Path>,
    pub speed_modifier: f64,
    pub target_pos: Option<BlockPos>,
    pub can_open_doors: bool,
    pub can_pass_doors: bool,
    pub can_float: bool,
    pub avoid_sun: bool,
    pub stuck: bool,
    last_stuck_check: u64,
    last_stuck_pos: Option<Vec3>,
    time_last_recompute: u64,
    delayed_recompute: bool,
}
impl Default for Navigation {
    fn default() -> Self {
        Self {
            kind: NavKind::Ground,
            path: None,
            speed_modifier: 1.0,
            target_pos: None,
            can_open_doors: false,
            can_pass_doors: true,
            can_float: true,
            avoid_sun: false,
            stuck: false,
            last_stuck_check: 0,
            last_stuck_pos: None,
            time_last_recompute: 0,
            delayed_recompute: false,
        }
    }
}
impl Navigation {
    /// Alias of [`BEDROCK_NAV_RECOMPUTE_TICKS`] (single source).
    pub const RECOMPUTE_TICKS: u64 = BEDROCK_NAV_RECOMPUTE_TICKS;
    /// Alias of [`BEDROCK_NAV_STUCK_WINDOW_TICKS`] (single source).
    pub const STUCK_WINDOW_TICKS: u64 = BEDROCK_NAV_STUCK_WINDOW_TICKS;
    /// Alias of [`BEDROCK_NAV_WAYPOINT_REACH_FACTOR`].
    pub const WAYPOINT_REACH_FACTOR: f64 =
        BEDROCK_NAV_WAYPOINT_REACH_FACTOR;
    /// Alias of [`BEDROCK_NAV_WAYPOINT_MIN_REACH`].
    pub const WAYPOINT_MIN_REACH: f64 = BEDROCK_NAV_WAYPOINT_MIN_REACH;
    /// Alias of [`BEDROCK_NAV_WAYPOINT_Y_TOLERANCE`].
    pub const WAYPOINT_Y_TOLERANCE: f64 =
        BEDROCK_NAV_WAYPOINT_Y_TOLERANCE;
    /// Alias of [`BEDROCK_NAV_STUCK_MIN_MOVE`].
    pub const STUCK_MIN_MOVE: f64 = BEDROCK_NAV_STUCK_MIN_MOVE;
    pub fn new(kind: NavKind) -> Self {
        Self { kind, ..Self::default() }
    }
    pub fn is_done(&self) -> bool {
        self.path.as_ref().map_or(true, |p| p.is_done())
    }
    pub fn stop(&mut self) {
        self.path = None;
        self.target_pos = None;
        self.stuck = false;
        self.last_stuck_pos = None;
    }
    /// The one speed-modifier guard: finite and positive
    /// passes through, anything else falls back to 1.0.
    fn sanitized_speed(speed: f64) -> f64 {
        if speed.is_finite() && speed > 0.0 { speed } else { 1.0 }
    }
    pub fn set_path(&mut self, path: Path, speed: f64, now: u64) {
        // Vanilla `PathNavigation.moveTo` sameAs guard: an
        // identical repath (same node list) keeps the
        // current waypoint index instead of restarting at
        // node 0 and walking the mob back over nodes it
        // already passed. Speed and the recompute/stuck
        // stamps below still update (the A* did run, and
        // entities' repath cadence must not see a stale
        // throttle), and `partial`/`cost` refresh; only
        // progress is preserved, and so is the stuck
        // anchor/window/verdict below: an identical route
        // re-issued inside the stuck window is the same
        // attempt, and clearing the anchor on every such
        // repath re-anchored a wedged mob forever, so
        // `is_stuck` (and the entities give-up reading it)
        // never fired. A different route replaces
        // the path exactly as before -- one path owner --
        // and resets the stuck state.
        // The guard holds only while BOTH paths are
        // unfinished: a finished current path re-issued
        // identically (knockback, partial route walked,
        // goal re-issued) must restart at the incoming
        // index, or `is_done` stays true forever and the
        // sink reads the fresh repath as "path finished"
        // and gives up instead of walking it; an incoming
        // finished path likewise replaces, so an explicit
        // done path still finishes navigation.
        let same_attempt = path.same_as(self.path.as_ref())
            && !path.is_done()
            && !self.is_done();
        if same_attempt {
            if let Some(cur) = &mut self.path {
                cur.partial = path.partial;
                cur.cost = path.cost;
            }
        } else {
            self.path = Some(path);
        }
        self.target_pos = self.path.as_ref().and_then(|p| p.end());
        // Single-source the speed guard here, in the one
        // install every surface routes through (live
        // `set_path_nodes` included): a stored
        // NaN/zero/negative modifier stalls or poisons
        // every later speed read; fall back to 1.0.
        // `tick_state` re-applies the same helper because
        // the field itself is public.
        self.speed_modifier = Self::sanitized_speed(speed);
        if !same_attempt {
            self.stuck = false;
            // A new path must not inherit the old path's
            // stuck anchor, or its first window judges
            // movement from a position on the previous
            // route. An identical repath is the same
            // attempt: anchor, window start and verdict
            // carry over (see above), or periodic
            // identical repaths suppress `is_stuck`
            // forever for a wedged mob.
            self.last_stuck_check = now;
            self.last_stuck_pos = None;
        }
        self.time_last_recompute = now;
        self.delayed_recompute = false;
    }
    /// Vanilla recompute throttle gate: a repath (delayed
    /// request included) only fires once
    /// [`BEDROCK_NAV_RECOMPUTE_TICKS`] passed since
    /// the last one — `request_recompute` is a request, not an
    /// immediate bypass — unless forced.
    pub fn should_recompute(&self, now: u64, force: bool) -> bool {
        force || now.saturating_sub(self.time_last_recompute)
            >= BEDROCK_NAV_RECOMPUTE_TICKS
    }
    pub fn recompute_pending(&self) -> bool { self.delayed_recompute }
    pub fn request_recompute(&mut self) { self.delayed_recompute = true; }
    /// Consume a pending recompute request when the throttle
    /// window has passed (or `force`): the one call a tick loop
    /// makes instead of polling `recompute_pending` +
    /// `should_recompute` and forgetting to clear the request,
    /// which would repath every tick after the window. A
    /// not-yet-due request stays pending.
    pub fn take_recompute_due(&mut self, now: u64, force: bool) -> bool {
        if self.delayed_recompute && self.should_recompute(now, force) {
            self.delayed_recompute = false;
            self.time_last_recompute = now;
            true
        } else {
            false
        }
    }
    /// Hand over a fresh A* node list without the caller
    /// hand-building `Path { index: 0, partial: false, .. }`
    /// (a stale non-zero index or partial flag there walks the
    /// mob to the wrong waypoint).
    pub fn set_path_nodes(&mut self, nodes: Vec<BlockPos>, speed: f64, now: u64) {
        self.set_path(
            Path { nodes, index: 0, partial: false, cost: 0.0 },
            speed, now);
    }
    /// THE entities-shaped path install (live surface for
    /// [`Navigation::set_path`]): entities' A* result is
    /// `Option<Vec<DVec3>>` (`[f64; 3]` feet-centre
    /// waypoints), so the whole install is one call --
    /// `e.nav.set_path_bedrock(e.path.as_deref(),
    /// speed_mult, now)` -- replacing the hand conversion
    /// (`Vec3::from_array(*wp).block_pos()` per waypoint)
    /// plus the `Some(non-empty) => set_path_nodes /
    /// _ => stop()` match at the entities call site, where
    /// a forgotten empty/`None` arm left a stale path
    /// driving the mob after the A* found no route.
    /// Semantics, exactly that match made total: `None` or
    /// empty waypoints stop navigation and return `false`
    /// (no route is a verdict, not "keep the old path");
    /// otherwise the waypoints floor to nodes and install
    /// through [`Navigation::set_path`], so the vanilla
    /// `sameAs` guard applies -- an identical repath keeps
    /// the waypoint index instead of restarting -- and
    /// `true` is returned. A non-finite waypoint
    /// coordinate stops navigation (`false`, a NaN node
    /// would floor to a garbage cell and walk the mob
    /// there); a non-finite/non-positive speed falls
    /// back to `1.0` in `set_path` itself (the single
    /// speed guard, shared with the live
    /// `set_path_nodes` install). Honest limit:
    /// `partial`/`cost` are still lost -- entities'
    /// `find_path_wide` already discarded them returning
    /// `Vec<DVec3>`, and this surface cannot recover what
    /// its input no longer carries; recovering them needs
    /// that wrapper to return the `Path` itself, after
    /// which entities calls `set_path` directly and this
    /// wrapper is deleted, not kept beside it.
    pub fn set_path_bedrock(
        &mut self,
        waypoints: Option<&[[f64; 3]]>,
        speed: f64,
        now: u64,
    ) -> bool {
        let Some(waypoints) = waypoints.filter(|w| !w.is_empty())
        else {
            self.stop();
            return false;
        };
        if waypoints.iter().flatten().any(|c| !c.is_finite()) {
            self.stop();
            return false;
        }
        // Speed guard lives in `set_path` (single
        // source); pass it through unguarded here.
        let nodes = waypoints.iter()
            .map(|wp| Vec3::from_array(*wp).block_pos())
            .collect();
        self.set_path_nodes(nodes, speed, now);
        true
    }
    /// Current waypoint centre, without advancing.
    pub fn waypoint(&self) -> Option<Vec3> {
        self.path.as_ref()?.next_node().map(|n| n.bottom_center())
    }
    /// [`Navigation::waypoint`] in entities `[f64; 3]` shape.
    pub fn waypoint_array(&self) -> Option<[f64; 3]> {
        self.waypoint().map(|wp| wp.to_array())
    }
    /// Index of the current waypoint in the path, for callers
    /// mirroring it in their own shape.
    pub fn path_index(&self) -> Option<usize> {
        self.path.as_ref().map(|p| p.index)
    }
    pub fn is_stuck(&self) -> bool { self.stuck }
    /// THE navigation tick (wave5; sole public tick entry —
    /// the duplicate `tick(Vec3, ..)` is private): entities
    /// `[f64; 3]` pos in, current waypoint centre `[f64; 3]`
    /// out (`None` when done; stale target/stuck cleared).
    /// Advances past reached waypoints (reach =
    /// `max(width * BEDROCK_NAV_WAYPOINT_REACH_FACTOR,
    /// BEDROCK_NAV_WAYPOINT_MIN_REACH)`, vanilla
    /// `maxDistanceToWaypoint`, width clamped to the
    /// same 16 cells as `PathProfile::width_cells` and a
    /// non-finite width reading as the reach floor), then
    /// the stuck check over
    /// [`BEDROCK_NAV_STUCK_WINDOW_TICKS`]: read the verdict
    /// with `is_stuck()` and the mirror index with
    /// `path_index()` instead of poking `path`/`stuck`.
    /// A non-finite position holds the current waypoint
    /// (no advance, no stuck-anchor/verdict change)
    /// instead of poisoning the stuck window; a finished
    /// path still returns `None`.
    pub fn tick_bedrock(
        &mut self,
        pos: [f64; 3],
        width: f32,
        now: u64,
    ) -> Option<[f64; 3]> {
        self.tick_state(Vec3::from_array(pos), width, now)
            .map(|wp| wp.to_array())
    }
    fn tick_state(&mut self, pos: Vec3, width: f32, now: u64)
        -> Option<Vec3>
    {
        // `speed_modifier` is public, so a direct poke can
        // bypass `set_path`'s guard; re-apply it on the
        // live tick (sane values pass through unchanged).
        self.speed_modifier =
            Self::sanitized_speed(self.speed_modifier);
        // Clamp the width like `width_cells` (16): a huge
        // FINITE width made reach huge and the advance
        // loop consumed the whole path in one tick, the
        // same failure the old guard caught only for an
        // infinite width. Non-finite/negative widths keep
        // reading as the reach floor, as before.
        let reach = if width.is_finite() {
            ((width as f64).clamp(0.0, 16.0)
                * BEDROCK_NAV_WAYPOINT_REACH_FACTOR)
                .max(BEDROCK_NAV_WAYPOINT_MIN_REACH)
        } else {
            BEDROCK_NAV_WAYPOINT_MIN_REACH
        };
        if self.is_done() {
            // Already-finished path: clear stale target/stuck
            // instead of leaking them to the next goal.
            self.target_pos = None;
            self.stuck = false;
            return None;
        }
        if !pos.x.is_finite() || !pos.y.is_finite()
            || !pos.z.is_finite() {
            // Hold the current waypoint: advancing on a
            // NaN/inf distance never fires anyway, but the
            // stuck check below would anchor on the bad
            // position and then read every later window as
            // "moved" (`dist` to NaN/inf is NaN, never
            // `< BEDROCK_NAV_STUCK_MIN_MOVE`), clearing a
            // true stuck verdict and suppressing the next
            // one. Returning the waypoint (not `None`)
            // keeps "path finished" false for the sink.
            return self.waypoint();
        }
        loop {
            let node = self.path.as_ref()?.next_node()?;
            let centre = node.bottom_center();
            if pos.horizontal_dist(centre) <= reach
                && (pos.y - centre.y).abs()
                    <= BEDROCK_NAV_WAYPOINT_Y_TOLERANCE
            {
                self.path.as_mut().unwrap().advance();
                if self.is_done() {
                    self.target_pos = None;
                    self.stuck = false;
                    return None;
                }
                continue;
            }
            break;
        }
        // Stuck check per BEDROCK_NAV_STUCK_WINDOW_TICKS:
        // barely moved while pathing. Anchor on the first
        // tick of a path (set_path has no position): waiting
        // a whole window just to anchor delayed every stuck
        // verdict to two windows after the path was set.
        if self.last_stuck_pos.is_none() {
            self.last_stuck_check = now;
            self.last_stuck_pos = Some(pos);
        }
        if now.saturating_sub(self.last_stuck_check)
            >= BEDROCK_NAV_STUCK_WINDOW_TICKS {
            if let Some(anchor) = self.last_stuck_pos {
                if !self.is_done() {
                    // Recomputed each window: moving again clears it.
                    self.stuck = pos.dist(anchor)
                        < BEDROCK_NAV_STUCK_MIN_MOVE;
                }
            }
            self.last_stuck_check = now;
            self.last_stuck_pos = Some(pos);
        }
        // Single-source the waypoint read in `waypoint`
        // (tick-driven now, not a parallel duplicate).
        self.waypoint()
    }
}

/// `MoveToTargetSink(min, max)`: walks to the brain walk target and
/// gives up after a random duration, on arrival, or when no path
/// exists (caller then tries a partial random step toward it).
///
/// WIRED — Gate B, Phase A+B (2026-12-16): `Mob` carries
/// `pub sink: crate::mob_ai::MoveToTargetSink`, init
/// `MoveToTargetSink::default()` ([`BEDROCK_SINK_MIN_TICKS`]..=
/// [`BEDROCK_SINK_MAX_TICKS`]) in `Mob::new` (`Clone`, so
/// `Mob: Clone` holds; no persistence — loaded mob = unarmed
/// sink, same as `nav`). In `move_toward`, after `has_los` is
/// final and before the `if !has_los` branch:
/// `let mut roll = crate::mob_ai::Rng::new(e.rng.next_u64());`
/// `let sink_repath = e.sink.tick_bedrock(&mut e.brain.core,`
/// `    e.nav.is_done() && !has_los, pos, now, &mut roll);`
/// On `sink_repath`: `cached_ok = false;` AND
/// `e.repath_tick = e.repath_tick.min(now);` — `path_token`
/// still respected, no token minted for the sink, A* budget
/// not bypassed. Contract: (a) `nav_done` is exactly
/// `e.nav.is_done() && !has_los`, never `is_done()` alone —
/// LOS steering has no path and would read as "path finished",
/// erasing the walk target every tick; (b) Phase B give-up
/// IS effective in entities: on timeout/finished path with
/// the goal unreached (and a path actually attempted, or LOS
/// steering timed out) `move_toward` refuses the same goal
/// for a 60-tick cooldown, steers to a `random_pos_towards`
/// partial step when one is standable, and clears a matching
/// wander target instead of re-issuing the dead target;
/// (c) chase goals
/// re-set the walk target every tick, so a moved target
/// re-signals repath often — `repath_tick`/`path_token` are
/// the churn control, no second tolerance in entities;
/// (d) `reset()` ONLY where the goal is genuinely invalidated
/// (the teleport sites in entities: enderman, shulker, leash)
/// or inside entities' `sink_give_up` transition, where it is
/// paired with the 60-tick refusal cooldown — NEVER bare at a
/// stuck site: nav stuck (100-tick window) and physics stuck
/// (31 ticks) both fire before the sink's 150..=250-tick
/// timeout, so reset-on-stuck re-armed a fresh timeout every
/// stuck cycle and Phase B give-up was unreachable for exactly
/// the mobs wedged against an obstacle. Stuck instead routes
/// through `sink_give_up` (nav stuck on a path attempted for
/// the goal) or abandons path/nav while keeping the sink armed
/// and `path_goal` retained (physics stuck), letting the next
/// `move_toward` fire the give-up; `stop(&mut brain, &mut nav)`
/// is NOT called from `move_toward`, reserved for goal-stop
/// paths that already clear both.
#[derive(Clone, Debug)]
pub struct MoveToTargetSink {
    timed: Timed,
    last_target: Option<BlockPos>,
}
impl Default for MoveToTargetSink {
    /// Vanilla brain sink duration: `MoveToTargetSink(150, 250)`.
    fn default() -> Self {
        Self::new(Self::DEFAULT_MIN_TICKS, Self::DEFAULT_MAX_TICKS)
    }
}
impl MoveToTargetSink {
    /// Alias of [`BEDROCK_SINK_MIN_TICKS`] (single source).
    pub const DEFAULT_MIN_TICKS: i32 = BEDROCK_SINK_MIN_TICKS;
    /// Alias of [`BEDROCK_SINK_MAX_TICKS`] (single source).
    pub const DEFAULT_MAX_TICKS: i32 = BEDROCK_SINK_MAX_TICKS;
    pub fn new(min: i32, max: i32) -> Self {
        Self { timed: Timed::new(min, max), last_target: None }
    }
    pub fn running(&self) -> bool { self.timed.running }
    /// Walk-target block the sink last armed/repathed toward.
    pub fn last_target(&self) -> Option<BlockPos> { self.last_target }
    pub fn stop(&mut self, brain: &mut Brain, nav: &mut Navigation) {
        // `reset` is the single sink-state clear; stop adds
        // only the nav stop (iff it was running) + walk-target
        // erase, exactly as before.
        let was_running = self.running();
        self.reset();
        if was_running { nav.stop(); }
        brain.erase(MemoryKind::WalkTarget);
    }
    /// Forget sink state only (goal switch / teleport / dimension
    /// change): brain walk target and navigation are the caller's.
    pub fn reset(&mut self) {
        self.timed.stop();
        self.last_target = None;
    }
    /// THE sink tick (Gate B; sole tick entry — the duplicate
    /// `&Navigation`/`Vec3`/`i64` adapter is deleted): entities
    /// positions/tick, `nav_done` caller-resolved as exactly
    /// `e.nav.is_done() && !has_los` (see the type recipe).
    /// Returns true when the caller should (re)compute a path
    /// to the walk target this tick (`sink_repath`).
    pub fn tick_bedrock(
        &mut self,
        brain: &mut Brain,
        nav_done: bool,
        pos: [f64; 3],
        now: u64,
        rng: &mut Rng,
    ) -> bool {
        self.tick_state(
            brain, nav_done, Vec3::from_array(pos),
            i64::try_from(now).unwrap_or(i64::MAX), rng)
    }
    fn tick_state(
        &mut self,
        brain: &mut Brain,
        nav_done: bool,
        pos: Vec3,
        now: i64,
        rng: &mut Rng,
    ) -> bool {
        // A non-finite position holds the sink exactly
        // as it holds navigation: no false arrival
        // erase (NaN floored to block 0), no spurious
        // arm/repath, no timeout verdict from a
        // position that is not a position. The next
        // finite tick resumes from the same state.
        if !pos.is_finite() {
            return false;
        }
        if self.running() {
            // A moved walk target (new POI, flee point, follow
            // target) repaths immediately instead of walking to
            // the stale point until the duration runs out.
            if let Some(w) = brain.walk_target() {
                if self.last_target() != Some(w.pos) && !w.reached(pos) {
                    self.last_target = Some(w.pos);
                    self.timed.begin(rng, now);
                    return true;
                }
            }
            let still = !nav_done
                && brain.walk_target().is_some_and(|w| !w.reached(pos));
            if self.timed.timed_out(now) || !still {
                // `reset` is the single sink-state clear
                // (timed stop + last-target forget).
                self.reset();
                brain.erase(MemoryKind::WalkTarget);
            }
            return false;
        }
        let Some(target) = brain.walk_target() else { return false };
        if target.reached(pos) {
            brain.erase(MemoryKind::WalkTarget);
            return false;
        }
        self.last_target = Some(target.pos);
        self.timed.begin(rng, now);
        true
    }
}

// ---------------------------------------------------------------------------
// Controls + random position (Horizon goals.rs stroll/look shape)
// ---------------------------------------------------------------------------

/// Wrap an angle to -180..180 degrees.
pub fn wrap_degrees(a: f64) -> f64 {
    // O(1) for any finite input (a spin-accumulated yaw must not
    // hang the tick); 180 wraps to -180, as vanilla Mth.wrapDegrees.
    (a + 180.0).rem_euclid(360.0) - 180.0
}
/// Turn `current` toward `target` by at most `max_step` degrees.
pub fn turn_toward(current: f64, target: f64, max_step: f64) -> f64 {
    // A NaN step panicked in `clamp` (NaN bounds) and a
    // non-finite target produced a NaN angle that then
    // poisoned every later yaw; hold position instead.
    // A non-finite CURRENT cannot be held, though: holding
    // NaN/inf is the poison itself, and entities stores
    // this result as body/head yaw, so every later turn
    // read the same NaN back and held it again forever.
    // Recover a non-finite current to 0 and turn from
    // there (a non-finite target/step then holds the
    // recovered 0). Finite inputs are bit-identical.
    let current = if current.is_finite() { current } else { 0.0 };
    if !target.is_finite() || !max_step.is_finite() {
        return current;
    }
    // Opposite-extreme finite angles overflow the raw
    // difference to inf, whose wrap is NaN; wrap the
    // operands first on that path only, so the sane
    // path stays bit-identical.
    let raw_diff = target - current;
    let diff = if raw_diff.is_finite() {
        wrap_degrees(raw_diff)
    } else {
        wrap_degrees(wrap_degrees(target) - wrap_degrees(current))
    };
    // Exact antipode tie-break: `wrap_degrees` maps both +180
    // and -180 to -180 (vanilla range, pinned), so without this
    // a target exactly opposite turned negative — and the sign
    // even depended on atan2's signed zero (`atan2(-0.0, -10)`
    // is -180, `atan2(0.0, -10)` is +180, same direction).
    // Entities convention turns positive at the tie, whichever
    // representation the caller passes.
    let diff = if diff == -180.0 { 180.0 } else { diff };
    current + diff.clamp(-max_step.abs(), max_step.abs())
}

/// `LookControl`: head yaw/pitch chase a look target with vanilla
/// turn-rate caps; body yaw follows head beyond the neck limit.
///
/// WIRED — Gate A (2026-12-16): `Mob` carries
/// `pub look: crate::mob_ai::LookControl`, init
/// `LookControl::default()` in `Mob::new` (`Copy`, so
/// `Mob: Clone` holds); the facing block in `mob_physics`
/// ticks it in branches B/D at the `BEDROCK_*` rates below —
/// nothing stronger claimed; vanilla 10/10/+-90 caps are a
/// separate phone-tested behaviour change (the vanilla-cap
/// `tick` duplicate is deleted; entities calls `tick_bedrock`
/// only). Branches B/D call the rate-free
/// `tick_bedrock_moving`/`tick_bedrock_idle` wrappers (rates
/// read from the constants here, no literals at the call
/// sites — audited 2026-12-16).
/// Geometry identical to the deleted local math: `eye =
/// [pos[0], pos[1] + height * 0.85, pos[2]]`, target eye
/// `[t.position[0], t.position[1] + 1.4, t.position[2]]`,
/// yaw `atan2(-dx, dz)`, pitch `-atan2(dy, dxz)`; only the
/// atan2 look arithmetic in B/D is deleted, the local
/// `turn_toward` shim stays. Per branch:
/// A moving body yaw 35/tick and body-follows-head 15/tick:
/// unchanged, still local (body yaw is not LookControl's job).
/// B moving + LookAt running + target resolves, re-arm EVERY
/// tick: `e.look.set_look_at_array(eye_of(t));`
/// `(e.head_yaw, _) = e.look.tick_bedrock_moving(eye,`
/// `    e.head_yaw, e.pitch);` — pitch result DISCARDED
/// exactly as today (applying it while moving = smuggled
/// behaviour).
/// C moving, LookAt not running or target unresolved: local
/// head turn unchanged, plus `e.look.clear()`.
/// D idle + target resolves, re-arm every tick:
/// `e.look.set_look_at_array(eye_of(t));`
/// `(e.head_yaw, e.pitch) = e.look.tick_bedrock_idle(eye,`
/// `    e.head_yaw, e.pitch);` then the
/// body-follow line unchanged (`turn_toward(e.yaw,
/// e.head_yaw, 15.0)`).
/// E idle, no target: `e.look.clear();` + pitch-decay line
/// unchanged. Missing `clear()` in C/E = stale-target turn
/// up to 20 ticks later. No set-on-change optimisation: the
/// moving target's eye point refreshes every tick.
#[derive(Clone, Copy, Debug, Default)]
pub struct LookControl {
    target: Option<Vec3>,
    look_time: i32,
}
impl LookControl {
    /// Alias of [`BEDROCK_MOVING_YAW_STEP`] (single source).
    pub const BEDROCK_MOVING_YAW_STEP: f64 =
        crate::mob_ai::BEDROCK_MOVING_YAW_STEP;
    /// Alias of [`BEDROCK_IDLE_YAW_STEP`] (single source).
    pub const BEDROCK_IDLE_YAW_STEP: f64 =
        crate::mob_ai::BEDROCK_IDLE_YAW_STEP;
    /// Alias of [`BEDROCK_PITCH_STEP`] (single source).
    pub const BEDROCK_PITCH_STEP: f64 = crate::mob_ai::BEDROCK_PITCH_STEP;
    /// Alias of [`BEDROCK_PITCH_LIMIT`] (single source).
    pub const BEDROCK_PITCH_LIMIT: f64 = crate::mob_ai::BEDROCK_PITCH_LIMIT;
    fn set_look_at(&mut self, pos: Vec3) {
        self.target = Some(pos);
        self.look_time = BEDROCK_LOOK_HOLD_TICKS;
    }
    /// Arm/re-arm the look target for [`BEDROCK_LOOK_HOLD_TICKS`]
    /// ticks (Gate A B/D call
    /// this EVERY tick the target resolves; `DVec3` target eye).
    pub fn set_look_at_array(&mut self, pos: [f64; 3]) {
        self.set_look_at(Vec3::from_array(pos));
    }
    /// Drop the look target (goal stopped / target gone): the next
    /// tick returns the angles unchanged.
    pub fn clear(&mut self) {
        self.target = None;
        self.look_time = 0;
    }
    pub fn is_active(&self) -> bool {
        self.target.is_some() && self.look_time > 0
    }
    /// THE look tick (Gate A; sole tick entry — the duplicate
    /// vanilla 10/10/+-90 `tick` is deleted, entities must
    /// never get those caps by accident): `[f64; 3]` eye,
    /// caller turn caps and pitch clamp (Gate A: B =
    /// 40/15/60 pitch discarded by caller, D = 30/15/60 both
    /// applied; see `BEDROCK_*` constants), returns
    /// `(head_yaw, pitch)` with head yaw normalised to 0..360
    /// like every other Bedrock yaw in entities.
    /// Inactive/expired/cleared: angles returned unchanged
    /// (yaw still normalised), except a non-finite angle
    /// recovers to 0 -- returning it unchanged handed
    /// entities a NaN head yaw/pitch to store
    /// (`inf.rem_euclid(360)` is NaN), which then poisoned
    /// every later look/body turn. Finite angles are
    /// bit-identical to before.
    pub fn tick_bedrock(
        &mut self,
        eye: [f64; 3],
        head_yaw: f64,
        pitch: f64,
        max_yaw_step: f64,
        max_pitch_step: f64,
        pitch_limit: f64,
    ) -> (f64, f64) {
        let head_yaw =
            if head_yaw.is_finite() { head_yaw } else { 0.0 };
        let pitch = if pitch.is_finite() { pitch } else { 0.0 };
        let (yaw, pitch) = self.tick_rates(
            Vec3::from_array(eye), head_yaw, pitch,
            max_yaw_step, max_pitch_step, pitch_limit);
        (yaw.rem_euclid(360.0), pitch)
    }
    /// Gate A branch B tick at the single-sourced rates
    /// ([`BEDROCK_MOVING_YAW_STEP`] yaw, [`BEDROCK_PITCH_STEP`]
    /// pitch, [`BEDROCK_PITCH_LIMIT`] clamp): entities should
    /// call this instead of passing rate literals; the caller
    /// still discards the pitch result while moving.
    pub fn tick_bedrock_moving(
        &mut self,
        eye: [f64; 3],
        head_yaw: f64,
        pitch: f64,
    ) -> (f64, f64) {
        self.tick_bedrock(
            eye, head_yaw, pitch,
            BEDROCK_MOVING_YAW_STEP, BEDROCK_PITCH_STEP,
            BEDROCK_PITCH_LIMIT)
    }
    /// Gate A branch D tick at the single-sourced rates
    /// ([`BEDROCK_IDLE_YAW_STEP`] yaw, [`BEDROCK_PITCH_STEP`]
    /// pitch, [`BEDROCK_PITCH_LIMIT`] clamp); both results
    /// applied by the caller.
    pub fn tick_bedrock_idle(
        &mut self,
        eye: [f64; 3],
        head_yaw: f64,
        pitch: f64,
    ) -> (f64, f64) {
        self.tick_bedrock(
            eye, head_yaw, pitch,
            BEDROCK_IDLE_YAW_STEP, BEDROCK_PITCH_STEP,
            BEDROCK_PITCH_LIMIT)
    }
    fn tick_rates(
        &mut self,
        eye: Vec3,
        head_yaw: f64,
        pitch: f64,
        max_yaw_step: f64,
        max_pitch_step: f64,
        pitch_limit: f64,
    ) -> (f64, f64) {
        // set_look_at arms 20 ticks and all 20 turn (decrementing
        // first and then filtering on > 0 silently gave only 19).
        // `is_active` is the single armed-and-unexpired
        // read; the target is present exactly when it holds.
        if !self.is_active() {
            return (head_yaw, pitch);
        }
        let Some(t) = self.target else {
            return (head_yaw, pitch);
        };
        self.look_time -= 1;
        let d = t.sub(eye);
        // Non-finite eye/target/angles: hold (the hold tick
        // is still consumed, as before) instead of returning
        // a NaN head yaw for entities to store.
        if !d.x.is_finite() || !d.y.is_finite() || !d.z.is_finite()
            || !head_yaw.is_finite() || !pitch.is_finite() {
            return (head_yaw, pitch);
        }
        // Java-exact atan2 from vendored horizon-core, not libm.
        let want_yaw = horizon_core::jmath::atan2(-d.x, d.z).to_degrees();
        let horiz = (d.x * d.x + d.z * d.z).sqrt();
        let want_pitch = horizon_core::jmath::atan2(-d.y, horiz).to_degrees();
        // A NaN limit panicked in `clamp` (NaN bounds);
        // hold the vanilla +-90 cap instead, as
        // `turn_toward` holds on a non-finite step.
        let limit = if pitch_limit.is_finite() {
            pitch_limit.abs().min(90.0)
        } else {
            90.0
        };
        // Undefined direction holds instead of inventing
        // one: a target at the mob's own xz (directly
        // above/below, stacked in the same spot) has no
        // yaw, but `atan2(0, 0)` is 0, so the head turned
        // toward due south at the idle rate and the body
        // followed it; a target at the eye itself has no
        // pitch either, yet read as level and decayed the
        // pitch to 0. Hold yaw while the horizontal
        // offset is negligible (pitch still chases the
        // vertical), and hold pitch too when the whole
        // offset is negligible -- the caller clamp below
        // still applies. Any real horizontal offset turns
        // exactly as before.
        let yaw = if horiz > 1.0e-5 {
            turn_toward(head_yaw, want_yaw, max_yaw_step)
        } else {
            head_yaw
        };
        let pitch = if horiz > 1.0e-5 || d.y.abs() > 1.0e-5 {
            turn_toward(pitch, want_pitch, max_pitch_step)
        } else {
            pitch
        };
        (yaw, pitch.clamp(-limit, limit))
    }
}

/// `DefaultRandomPos.getPos`: sample candidate offsets, keep the
/// best-scoring walkable one (`walkTargetValue` supplied by caller:
/// higher is better, e.g. grass for animals, shade for undead).
pub fn random_pos(
    rng: &mut Rng,
    from: BlockPos,
    horizontal: i32,
    vertical: i32,
    attempts: usize,
    mut score: impl FnMut(BlockPos) -> Option<f64>,
) -> Option<BlockPos> {
    let horizontal = horizontal.clamp(0, 1024);
    let vertical = vertical.clamp(0, 256);
    let mut best: Option<(BlockPos, f64)> = None;
    for _ in 0..attempts.max(1) {
        let cand = from.offset_saturating(
            rng.next_int(horizontal * 2 + 1) - horizontal,
            rng.next_int(vertical * 2 + 1) - vertical,
            rng.next_int(horizontal * 2 + 1) - horizontal,
        );
        // Finite scores only: a NaN score (e.g. distance to
        // a non-finite threat/target in the away/towards
        // wrappers) was accepted as the first best and then
        // no candidate could ever beat it (`s > NaN` is
        // always false); +inf likewise locked the pick.
        if let Some(s) = score(cand).filter(|s| s.is_finite()) {
            if best.is_none_or(|(_, bs)| s > bs) { best = Some((cand, s)); }
        }
    }
    best.map(|(p, _)| p)
}

/// Horizon `random_direction_within` (goals.rs, copied math):
/// one candidate offset in the cone of half-angle `max_rad`
/// around the `(xd, zd)` direction — angle jittered by
/// `(2*nextFloat-1)*max_rad`, distance `sqrt(nextDouble)*max`
/// scaled by sqrt(2) (f32, as Horizon), rejected when either
/// horizontal component exceeds `max`. Harmonized: the local
/// xorshift `Rng` stands in for Java `RandomSource`
/// (`next_f64() as f32` for `nextFloat`), and the caller only
/// has the mob's block position, so Horizon's
/// `floor(pos + offset)` is `from + floor(offset)` (the exact
/// fractional position is lost at this API boundary, as it
/// already was for `random_pos`). No home lean
/// (`generateRandomPosTowardDirection`): no home is carried
/// here, so restricted mobs are the caller's `score` filter.
fn random_direction_within(
    rng: &mut Rng,
    from: BlockPos,
    horizontal: i32,
    vertical: i32,
    xd: f64,
    zd: f64,
    max_rad: f64,
) -> Option<BlockPos> {
    // A non-finite direction made every comparison below
    // false and leaked a NaN-floored candidate; hold instead,
    // as in `detection_range`/`turn_toward`.
    if !xd.is_finite() || !zd.is_finite() {
        return None;
    }
    let max = f64::from(horizontal);
    let center = horizon_core::geometry::trig::atan2(zd, xd)
        - f64::from(std::f32::consts::FRAC_PI_2);
    let yrad = center
        + f64::from(2.0 * (rng.next_f64() as f32) - 1.0) * max_rad;
    let dist = rng.next_f64().sqrt() * max
        * f64::from(std::f32::consts::SQRT_2);
    let xt = -dist * horizon_core::jmath::sin(yrad);
    let zt = dist * horizon_core::jmath::cos(yrad);
    if xt.abs() > max || zt.abs() > max {
        return None;
    }
    let yt = rng.next_int(vertical * 2 + 1) - vertical;
    Some(from.offset_saturating(
        horizon_core::jmath::floor_i32(xt),
        yt,
        horizon_core::jmath::floor_i32(zt),
    ))
}

/// Horizon `pick_best` over directional candidates: 10 draws
/// ([`BEDROCK_RANDOM_POS_ATTEMPTS`]), keep the best-scoring
/// (`score` = caller's `walkTargetValue` + destination check;
/// `None` rejects the candidate). No distance bias term —
/// direction comes from the cone, exactly as Horizon.
fn pick_best_directional(
    rng: &mut Rng,
    from: BlockPos,
    horizontal: i32,
    vertical: i32,
    xd: f64,
    zd: f64,
    mut score: impl FnMut(BlockPos) -> Option<f64>,
) -> Option<BlockPos> {
    let horizontal = horizontal.clamp(0, 1024);
    let vertical = vertical.clamp(0, 256);
    let mut best: Option<(BlockPos, f64)> = None;
    for _ in 0..BEDROCK_RANDOM_POS_ATTEMPTS {
        let Some(cand) = random_direction_within(
            rng, from, horizontal, vertical, xd, zd,
            std::f64::consts::FRAC_PI_2,
        ) else {
            continue;
        };
        // Finite scores only, as in `random_pos`.
        if let Some(s) = score(cand).filter(|s| s.is_finite()) {
            if best.is_none_or(|(_, bs)| s > bs) {
                best = Some((cand, s));
            }
        }
    }
    best.map(|(p, _)| p)
}

/// `DefaultRandomPos.getPosAway` (Horizon goals.rs): flee /
/// avoid destination sampled in the PI/2 cone pointing away
/// from `threat`, within `horizontal` of the mob. Live caller:
/// entities `safe_away` (panic/flee), whose scorer additionally
/// requires standable + at least 2 blocks further from the
/// threat. (Was a uniform-box sample with a distance bias
/// added to the score, which could pick a point beside or
/// even toward the threat when it scored well; the cone
/// cannot.)
pub fn random_pos_away(
    rng: &mut Rng,
    from: BlockPos,
    threat: Vec3,
    horizontal: i32,
    vertical: i32,
    score: impl FnMut(BlockPos) -> Option<f64>,
) -> Option<BlockPos> {
    let (xd, zd) = (f64::from(from.x) - threat.x,
                    f64::from(from.z) - threat.z);
    pick_best_directional(rng, from, horizontal, vertical,
                          xd, zd, score)
}

/// `DefaultRandomPos.getPosTowards` (Horizon goals.rs, sink
/// call in brain.rs at max_rad PI/2): partial step sampled in
/// the PI/2 cone pointing toward `target`. Live caller:
/// entities `sink_give_up` (MoveToTargetSink Phase B fallback),
/// whose scorer requires a standable column. (Was a
/// uniform-box sample biased by closeness, which could step
/// sideways/backward from the goal it gave up on.)
pub fn random_pos_towards(
    rng: &mut Rng,
    from: BlockPos,
    target: Vec3,
    horizontal: i32,
    vertical: i32,
    score: impl FnMut(BlockPos) -> Option<f64>,
) -> Option<BlockPos> {
    let (xd, zd) = (target.x - f64::from(from.x),
                    target.z - f64::from(from.z));
    pick_best_directional(rng, from, horizontal, vertical,
                          xd, zd, score)
}


#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    fn cx<'a>(rng: &'a mut Rng) -> GoalCx<'a> {
        GoalCx { now: 0, pos: Vec3::ZERO, on_ground: true, in_water: false, rng }
    }
    fn cand(name: &'static str, flags: u8, can: bool) -> CandidateGoal {
        CandidateGoal { name, flags, interruptable: true, can_use: can, can_continue: can }
    }
    fn tick_sel(sel: &mut GoalSelector, rng: &mut Rng) -> Vec<GoalEvent> {
        let disabled = sel.disabled;
        sel.tick_bedrock(&[], 0, [0.0; 3], true, false, disabled, rng)
    }

    #[test]
    fn selector_priority_preempts_and_flags_coexist() {
        let mut rng = Rng::new(1);
        let mut sel = GoalSelector::new();
        sel.add(5, cand("wander", FLAG_MOVE, true));
        sel.add(9, cand("look", FLAG_LOOK, true));
        let ev = tick_sel(&mut sel, &mut rng);
        assert!(ev.contains(&GoalEvent::Started("wander")));
        assert!(ev.contains(&GoalEvent::Started("look"))); // LOOK coexists with MOVE
        // Higher-priority MOVE goal appears: wander is pre-empted.
        sel.add(1, cand("panic", FLAG_MOVE, true));
        let ev = tick_sel(&mut sel, &mut rng);
        assert!(ev.contains(&GoalEvent::Stopped("wander")));
        assert!(ev.contains(&GoalEvent::Started("panic")));
        assert!(sel.is_running("look"));
    }

    #[test]
    fn non_interruptable_goal_holds_flags() {
        let mut rng = Rng::new(2);
        let mut sel = GoalSelector::new();
        let mut fuse = cand("fuse", FLAG_MOVE | FLAG_LOOK, true);
        fuse.interruptable = false;
        sel.add(2, fuse);
        tick_sel(&mut sel, &mut rng);
        sel.add(0, cand("panic", FLAG_MOVE, true));
        tick_sel(&mut sel, &mut rng);
        assert!(sel.is_running("fuse"));
        assert!(!sel.is_running("panic"));
    }

    #[test]
    fn disabled_flags_stop_running_goals() {
        let mut rng = Rng::new(3);
        let mut sel = GoalSelector::new();
        sel.add(1, cand("wander", FLAG_MOVE, true));
        tick_sel(&mut sel, &mut rng);
        sel.disabled = FLAG_MOVE; // leashed / sitting / riding
        let ev = tick_sel(&mut sel, &mut rng);
        assert!(ev.contains(&GoalEvent::Stopped("wander")));
        assert!(sel.running_names().is_empty());
    }

    #[test]
    fn remove_all_shifts_locks() {
        let mut rng = Rng::new(4);
        let mut sel = GoalSelector::new();
        sel.add(1, cand("a", FLAG_MOVE, true));
        sel.add(2, cand("b", FLAG_LOOK, true));
        tick_sel(&mut sel, &mut rng);
        assert_eq!(sel.remove_all(|g| g.name() == "a", &mut cx(&mut rng)), 1);
        assert!(sel.is_running("b"));
        sel.add(0, cand("c", FLAG_MOVE, true));
        tick_sel(&mut sel, &mut rng);
        assert!(sel.is_running("c"));
    }

    #[test]
    fn memory_ttl_lasts_set_tick_plus_ttl() {
        let mut brain = Brain::new();
        brain.set_with_expiry(MemoryKind::IsPanicking, MemoryValue::Unit, 2);
        let mut ticks = 0;
        while brain.has(MemoryKind::IsPanicking) {
            ticks += 1;
            brain.tick_bedrock(0);
        }
        assert_eq!(ticks, 3); // Horizon Ttl semantics
        brain.set(MemoryKind::Home, MemoryValue::Pos(BlockPos::new(1, 64, 2)));
        brain.tick_bedrock(0);
        assert_eq!(brain.get_pos(MemoryKind::Home), Some(BlockPos::new(1, 64, 2)));
    }

    #[test]
    fn villager_schedule_matches_horizon() {
        let adult = Schedule::villager(false);
        assert_eq!(adult.activity_at(100), Activity::Idle);
        assert_eq!(adult.activity_at(2000), Activity::Work);
        assert_eq!(adult.activity_at(9000), Activity::Meet);
        assert_eq!(adult.activity_at(11000), Activity::Idle);
        assert_eq!(adult.activity_at(13000), Activity::Rest);
        assert_eq!(adult.activity_at(24000 + 2000), Activity::Work);
        let baby = Schedule::villager(true);
        assert_eq!(baby.activity_at(3000), Activity::Play);
        assert_eq!(baby.activity_at(13000), Activity::Rest);
    }

    #[test]
    fn activity_requirements_gate_switch() {
        let mut brain = Brain::new();
        let req = MemoryRequirements::new(&[MemoryKind::AttackTarget], &[]);
        assert!(!brain.set_activity_if_possible(Activity::Fight, &req));
        brain.set(MemoryKind::AttackTarget, MemoryValue::Entity(EntityRef::player(7)));
        assert!(brain.set_activity_if_possible(Activity::Fight, &req));
        assert_eq!(brain.activity, Activity::Fight);
    }

    #[test]
    fn nearest_living_sensor_writes_memories() {
        let mut brain = Brain::new();
        let mut far = Sensed::new(EntityRef::player(1), "minecraft:player",
                                  Vec3::new(30.0, 64.0, 0.0));
        far.visible = true;
        let near = Sensed::new(EntityRef::mob(2), "minecraft:cow",
                               Vec3::new(3.0, 64.0, 0.0));
        let hidden = {
            let mut h = Sensed::new(EntityRef::player(3), "minecraft:player",
                                    Vec3::new(1.0, 64.0, 0.0));
            h.visible = false;
            h
        };
        sense_nearest_living(&mut brain, Vec3::new(0.0, 64.0, 0.0), 16.0,
                             &[far, near, hidden]);
        assert_eq!(brain.get_entity(MemoryKind::NearestVisiblePlayer), None);
        match brain.get(MemoryKind::NearestVisibleLivingEntities) {
            Some(MemoryValue::Entities(list)) => {
                assert_eq!(list, &vec![EntityRef::mob(2)])
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn villager_hostile_sensor_uses_acceptable_distance() {
        let mut brain = Brain::new();
        // Zombie acceptable distance is 8: at 9 it is ignored,
        // a pillager (15) at 12 is the remembered hostile.
        let zombie = Sensed::new(EntityRef::mob(1), "minecraft:zombie",
                                 Vec3::new(9.0, 64.0, 0.0));
        let pillager = Sensed::new(EntityRef::mob(2), "minecraft:pillager",
                                   Vec3::new(12.0, 64.0, 0.0));
        let cow = Sensed::new(EntityRef::mob(3), "minecraft:cow",
                              Vec3::new(1.0, 64.0, 0.0));
        sense_villager_hostiles(&mut brain, Vec3::new(0.0, 64.0, 0.0),
                                &[zombie, pillager, cow]);
        assert_eq!(brain.get_entity(MemoryKind::NearestHostile),
                   Some(EntityRef::mob(2)));
    }

    #[test]
    fn target_state_unseen_memory_and_chase_pos() {
        let mut st = TargetState::new(true, 60);
        let who = EntityRef::player(9);
        st.acquire(who, Vec3::new(5.0, 64.0, 0.0), 100);
        let mut seen = Sensed::new(who, "minecraft:player",
                                   Vec3::new(6.0, 64.0, 0.0));
        assert!(st.tick(110, Vec3::new(0.0,64.0,0.0), 32.0, Some(&seen)));
        seen.visible = false;
        seen.pos = Vec3::new(20.0, 64.0, 0.0); // moved behind a wall
        assert!(st.tick(150, Vec3::new(0.0,64.0,0.0), 32.0, Some(&seen)));
        // Chases last known (6), not through-wall position (20).
        assert_eq!(st.chase_pos(Some(&seen)), Some(Vec3::new(6.0, 64.0, 0.0)));
        assert!(!st.tick(200, Vec3::new(0.0,64.0,0.0), 32.0, Some(&seen))); // unseen > 60
        assert_eq!(st.target, None);
    }

    #[test]
    fn visibility_shrinks_detection_range() {
        let mut p = Sensed::new(EntityRef::player(1), "minecraft:player", Vec3::ZERO);
        assert_eq!(detection_range(16.0, &p, false), 16.0);
        p.armor_pieces = 4;
        p.head_visibility = 0.5;
        let r = detection_range(16.0, &p, true);
        assert!(r < 16.0 * 0.5, "armoured+head+sneak range {r}");
        assert!(valid_target(&p));
        p.creative_or_spectator = true;
        assert!(!valid_target(&p));
    }

    struct FlatWorld {
        walls: Vec<BlockPos>,
        water: Vec<BlockPos>,
    }
    impl PathWorld for FlatWorld {
        fn path_type(&self, pos: BlockPos) -> PathType {
            if self.walls.contains(&pos) { return PathType::Blocked; }
            if self.water.contains(&pos) { return PathType::Water; }
            if pos.y == 64 { PathType::Walkable } else { PathType::Open }
        }
    }

    #[test]
    fn astar_routes_around_wall_and_partial_when_sealed() {
        let profile = PathProfile::default();
        let start = BlockPos::new(0, 64, 0);
        let goal = BlockPos::new(6, 64, 0);
        let wall: Vec<BlockPos> = (-2..=2).map(|z| BlockPos::new(3, 64, z)).collect();
        let world = FlatWorld { walls: wall, water: vec![] };
        let path = find_path(&world, &profile, start, goal, 4096).unwrap();
        assert!(!path.partial);
        assert!(path.end().unwrap().manhattan(goal) <= 1);
        assert!(path.nodes.iter().all(|n| !world.walls.contains(n)));
        // Sealed goal: partial path toward it, never through walls.
        let mut walls = vec![];
        for dx in -1..=1 {
            for dz in -1..=1 {
                if dx != 0 || dz != 0 {
                    walls.push(BlockPos::new(6 + dx, 64, dz));
                }
            }
        }
        let sealed = FlatWorld { walls, water: vec![] };
        let path = find_path(&sealed, &profile, start, goal, 4096).unwrap();
        assert!(path.partial);
        assert!(path.nodes.iter().all(|n| !sealed.walls.contains(n)));
    }

    #[test]
    fn astar_ground_reaches_adjacent_to_open_goal() {
        // FlatWorld prices y=65 Open: a ground mob can never
        // enter that feet cell, so standing directly under
        // the goal is reached (not partial), while a flyer
        // still reaches the Open goal cell exactly.
        let world = FlatWorld { walls: vec![], water: vec![] };
        let start = BlockPos::new(0, 64, 0);
        let goal = BlockPos::new(6, 65, 0);
        let path = find_path(&world, &PathProfile::default(),
                             start, goal, 4096).unwrap();
        assert!(!path.partial, "ground under open goal: {path:?}");
        assert_eq!(path.end(), Some(BlockPos::new(6, 64, 0)));
        let mut flyer = PathProfile::default();
        flyer.kind = NavKind::Flying;
        let path = find_path(&world, &flyer, start, goal, 4096)
            .unwrap();
        assert!(!path.partial, "flyer to open goal: {path:?}");
        assert_eq!(path.end(), Some(goal));
    }

    #[test]
    fn astar_prefers_land_over_water_malus() {
        let profile = PathProfile::default();
        let water: Vec<BlockPos> = (1..6).map(|x| BlockPos::new(x, 64, 0)).collect();
        let world = FlatWorld { walls: vec![], water };
        let path = find_path(&world, &profile,
                             BlockPos::new(0, 64, 0), BlockPos::new(6, 64, 0),
                             4096).unwrap();
        assert!(!path.partial);
        // Detouring around costs less than 5 water nodes at malus 8.
        assert!(path.nodes.iter().filter(|n| world.water.contains(n)).count() <= 1);
        // A water mob pays no water malus and goes straight.
        let mut swim = PathProfile::default();
        swim.kind = NavKind::Water { breach: false };
        let path = find_path(&world, &swim,
                             BlockPos::new(0, 64, 0), BlockPos::new(6, 64, 0),
                             4096).unwrap();
        assert!(path.cost < 10.0);
    }

    #[test]
    fn astar_prices_hazard_neighbours_like_vanilla() {
        // Vanilla checkNeighbourBlocks: a Walkable node beside
        // lava / a damaging block / water pays DANGER_FIRE /
        // DANGER_OTHER / WATER_BORDER malus 8, so the mob
        // detours one cell farther out instead of hugging the
        // hazard strip at z=1 along the direct z=0 line.
        struct HazardWorld { hazard: PathType }
        impl PathWorld for HazardWorld {
            fn path_type(&self, pos: BlockPos) -> PathType {
                if pos.y == 64 && pos.z == 1 && (1..=5).contains(&pos.x) {
                    self.hazard
                } else if pos.y == 64 {
                    PathType::Walkable
                } else {
                    PathType::Open
                }
            }
        }
        let start = BlockPos::new(0, 64, 0);
        let goal = BlockPos::new(6, 64, 0);
        for hazard in [PathType::Lava, PathType::DamageOther,
                       PathType::Water] {
            let world = HazardWorld { hazard };
            let path = find_path(&world, &PathProfile::default(),
                                 start, goal, 4096).unwrap();
            assert!(!path.partial, "{hazard:?}: {path:?}");
            assert!(path.nodes.iter().all(|n| n.z <= 0
                        && (n.z < 0 || *n == start || *n == goal)),
                    "{hazard:?} shore hugged: {path:?}");
        }
        // A mob lava itself is free for (fire-immune profile,
        // as the entities caller sets it) walks the lava shore
        // straight: neighbour lava is no danger to it.
        let world = HazardWorld { hazard: PathType::Lava };
        let mut immune = PathProfile::default();
        immune.set_malus(PathType::Lava, 0.0);
        let path = find_path(&world, &immune, start, goal, 4096)
            .unwrap();
        assert!(path.nodes.iter().all(|n| n.z == 0),
                "fire-immune detoured off its shore: {path:?}");
        // An amphibian pays no WATER_BORDER malus, so the pond
        // edge is its straight line, not a detour.
        let world = HazardWorld { hazard: PathType::Water };
        let mut frog = PathProfile::default();
        frog.kind = NavKind::Amphibious { prefers_shallow: true };
        let path = find_path(&world, &frog, start, goal, 4096)
            .unwrap();
        assert!(path.nodes.iter().all(|n| n.z == 0),
                "frog detoured off the pond edge: {path:?}");
        // Mixed hazards: the free one must not mask the
        // dearer one. A frog on the z=0 line between a pond
        // strip at z=-1 (WATER_BORDER 0, scanned first) and
        // a lava strip at z=1 (DANGER_FIRE 8) priced the
        // shore free under first-match and hugged the lava;
        // the worst adjacent malus detours it to the pond
        // side instead.
        struct MixedWorld;
        impl PathWorld for MixedWorld {
            fn path_type(&self, pos: BlockPos) -> PathType {
                if pos.y == 64 && (1..=5).contains(&pos.x) {
                    if pos.z == -1 { return PathType::Water; }
                    if pos.z == 1 { return PathType::Lava; }
                }
                if pos.y == 64 {
                    PathType::Walkable
                } else {
                    PathType::Open
                }
            }
        }
        let path = find_path(&MixedWorld, &frog, start, goal, 4096)
            .unwrap();
        assert!(!path.partial, "mixed hazards: {path:?}");
        assert!(path.nodes.iter().all(|n| n.z <= 0
                    && (n.z < 0 || *n == start || *n == goal)),
                "frog hugged lava past the pond: {path:?}");
        // A negative neighbour malus is impassable, not
        // free: a mob that must never stand beside water
        // (WATER_BORDER -1) cannot take the pond shore at
        // all -- `worst.max(-1.0)` priced it 0 -- so it
        // detours and the shore goal itself, beside the
        // pond, is only adjacency-reached.
        let world = HazardWorld { hazard: PathType::Water };
        let mut avoid = PathProfile::default();
        avoid.set_malus(PathType::WaterBorder, -1.0);
        let path = find_path(&world, &avoid, start, goal, 4096)
            .unwrap();
        assert!(!path.partial, "water-avoider: {path:?}");
        assert!(path.nodes[1..].iter().all(|n| n.z < 0),
                "water-avoider took the shore: {path:?}");
        assert_eq!(path.end().unwrap().manhattan(goal), 1,
                   "shore goal entered, not adjacency: {path:?}");
    }

    #[test]
    fn wide_mob_cannot_use_one_wide_gap() {
        // Corridor walls at z=+-1 leave a 1-wide gap along x.
        let mut walls = vec![];
        for x in 0..=6 {
            walls.push(BlockPos::new(x, 64, 1));
            walls.push(BlockPos::new(x, 64, -1));
        }
        let world = FlatWorld { walls, water: vec![] };
        let narrow = PathProfile::default();
        assert!(find_path(&world, &narrow, BlockPos::new(0, 64, 0),
                          BlockPos::new(6, 64, 0), 4096)
                .is_some_and(|p| !p.partial));
        let mut wide = PathProfile::default();
        wide.width = 1.4; // spider / ravager footprint
        let p = find_path(&world, &wide, BlockPos::new(0, 64, 0),
                          BlockPos::new(6, 64, 0), 4096);
        assert!(p.is_none_or(|p| p.partial));
    }

    #[test]
    fn navigation_advances_waypoints_and_detects_stuck() {
        let mut nav = Navigation::new(NavKind::Ground);
        nav.set_path(Path {
            nodes: vec![BlockPos::new(0, 64, 0), BlockPos::new(4, 64, 0)],
            index: 0, partial: false, cost: 4.0,
        }, 1.0, 0);
        let wp = nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 1).unwrap();
        assert_eq!(wp, [4.5, 64.0, 0.5]);
        // No movement for the stuck window.
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 101);
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 201);
        assert!(nav.is_stuck());
        assert!(nav.should_recompute(201, false));
        nav.stop();
        assert!(nav.is_done());
    }

    #[test]
    fn move_to_target_sink_lifecycle() {
        let mut rng = Rng::new(7);
        let mut brain = Brain::new();
        let nav = Navigation::default();
        let mut sink = MoveToTargetSink::new(150, 250);
        brain.set_walk_target(WalkTarget::new(BlockPos::new(10, 64, 0), 0.5, 1));
        assert!(sink.tick_bedrock(&mut brain, nav.is_done(),
            [0.0, 64.0, 0.0], 0, &mut rng));
        assert!(sink.running());
        // Arrived: sink stops and forgets the walk target.
        let mut nav2 = Navigation::default();
        nav2.set_path(Path { nodes: vec![BlockPos::new(10, 64, 0)],
                             index: 0, partial: false, cost: 0.0 }, 0.5, 10);
        sink.tick_bedrock(&mut brain, nav2.is_done(),
            [10.4, 64.0, 0.4], 10, &mut rng);
        assert!(!sink.running());
        assert!(brain.walk_target().is_none());
    }

    #[test]
    fn classify_and_controls_and_random_pos() {
        assert_eq!(classify_block("minecraft:oak_door"), PathType::WalkableDoor);
        assert_eq!(classify_column("minecraft:air", "minecraft:grass_block"),
                   PathType::Walkable);
        assert_eq!(classify_column("minecraft:air", "minecraft:water"),
                   PathType::WaterBorder);
        assert_eq!(turn_toward(170.0, -170.0, 10.0), 180.0);
        // Exact antipode: positive tie-break, either sign of 180.
        assert_eq!(turn_toward(0.0, 180.0, 40.0), 40.0);
        assert_eq!(turn_toward(0.0, -180.0, 40.0), 40.0);
        let mut look = LookControl::default();
        look.set_look_at_array([0.0, 65.6, 10.0]);
        let (yaw, pitch) = look.tick_bedrock(
            [0.0, 65.6, 0.0], 30.0, 0.0, 10.0, 10.0, 90.0);
        assert_eq!(yaw, 20.0); // capped at 10 deg/tick toward 0
        assert_eq!(pitch, 0.0);
        let mut rng = Rng::new(42);
        let p = random_pos_away(&mut rng, BlockPos::new(0, 64, 0),
                                Vec3::new(10.0, 64.0, 0.0), 8, 2,
                                |_| Some(0.0)).unwrap();
        assert!(p.x <= 2, "flee pos {p:?} should bias away from +x threat");
        assert_eq!(reduced_tick_delay(10), 5);
        assert_eq!(reduced_tick_delay(1), 1);
    }

    #[test]
    fn random_pos_cone_direction_matches_horizon() {
        // Horizon getPosAway/getPosTowards sample a PI/2 cone,
        // never the half-plane facing the threat / away from
        // the target, whatever the score says: with a flat
        // score every seed's pick stays on the cone side and
        // inside the horizontal/vertical bounds.
        for seed in 0..64u64 {
            let mut rng = Rng::new(seed);
            let p = random_pos_away(
                &mut rng, BlockPos::new(0, 64, 0),
                Vec3::new(10.0, 64.0, 0.0), 8, 2,
                |_| Some(0.0)).unwrap();
            assert!(p.x <= 0, "seed {seed}: flee pick {p:?} toward +x threat");
            assert!(p.x >= -8 && p.z.abs() <= 8
                    && (62..=66).contains(&p.y),
                    "seed {seed}: flee pick {p:?} out of bounds");
            let mut rng = Rng::new(seed);
            let p = random_pos_towards(
                &mut rng, BlockPos::new(0, 64, 0),
                Vec3::new(10.0, 64.0, 0.0), 8, 2,
                |_| Some(0.0)).unwrap();
            assert!(p.x >= 0, "seed {seed}: towards pick {p:?} away from +x target");
            assert!(p.x <= 8 && p.z.abs() <= 8
                    && (62..=66).contains(&p.y),
                    "seed {seed}: towards pick {p:?} out of bounds");
        }
        // Best score wins among cone candidates (pick_best):
        // a scorer that only accepts x <= -4 still finds one
        // for a flee pick, and rejecting everything is None.
        let mut rng = Rng::new(42);
        let p = random_pos_away(
            &mut rng, BlockPos::new(0, 64, 0),
            Vec3::new(10.0, 64.0, 0.0), 8, 2,
            |c| (c.x <= -4).then_some(0.0));
        assert!(p.is_some_and(|p| p.x <= -4), "filtered flee pick {p:?}");
        let mut rng = Rng::new(42);
        assert!(random_pos_towards(
            &mut rng, BlockPos::new(0, 64, 0),
            Vec3::new(10.0, 64.0, 0.0), 8, 2,
            |_| None).is_none());
        // Non-finite threat/target holds no pick instead of
        // leaking a NaN-floored candidate.
        let mut rng = Rng::new(42);
        assert!(random_pos_away(
            &mut rng, BlockPos::new(0, 64, 0),
            Vec3::new(f64::NAN, 64.0, 0.0), 8, 2,
            |_| Some(0.0)).is_none());
        let mut rng = Rng::new(42);
        assert!(random_pos_towards(
            &mut rng, BlockPos::new(0, 64, 0),
            Vec3::new(10.0, 64.0, f64::INFINITY), 8, 2,
            |_| Some(0.0)).is_none());
    }

    #[test]
    fn bedrock_look_and_sink_adapters_match_entities_conventions() {
        // Gate A/B rates pinned exactly at the single source
        // (module BEDROCK_*; associated constants are aliases,
        // entities calls the rate-free wrappers).
        assert_eq!(LookControl::BEDROCK_MOVING_YAW_STEP, 40.0);
        assert_eq!(LookControl::BEDROCK_IDLE_YAW_STEP, 30.0);
        assert_eq!(LookControl::BEDROCK_PITCH_STEP, 15.0);
        assert_eq!(LookControl::BEDROCK_PITCH_LIMIT, 60.0);
        assert_eq!(MoveToTargetSink::DEFAULT_MIN_TICKS, 150);
        assert_eq!(MoveToTargetSink::DEFAULT_MAX_TICKS, 250);
        assert_eq!(BEDROCK_MOVING_YAW_STEP, 40.0);
        assert_eq!(BEDROCK_IDLE_YAW_STEP, 30.0);
        assert_eq!(BEDROCK_PITCH_STEP, 15.0);
        assert_eq!(BEDROCK_PITCH_LIMIT, 60.0);
        assert_eq!(BEDROCK_SINK_MIN_TICKS,
                   MoveToTargetSink::DEFAULT_MIN_TICKS);
        assert_eq!(BEDROCK_SINK_MAX_TICKS,
                   MoveToTargetSink::DEFAULT_MAX_TICKS);
        assert_eq!(SensorClock::bedrock(3).interval,
                   BEDROCK_SENSOR_INTERVAL_TICKS);
        let ts = TargetState::bedrock();
        assert!(ts.must_see);
        assert_eq!(ts.unseen_memory_ticks, BEDROCK_TARGET_UNSEEN_TICKS);
        // Gate A branch B: moving head turns at most 40/tick
        // toward a target 180 away; branch D idle pitch clamps
        // at +60 as well as -60 (below).
        let mut look = LookControl::default();
        look.set_look_at_array([0.0, 65.6, -10.0]); // want yaw 180
        let (yaw, _) = look.tick_bedrock(
            [0.0, 65.6, 0.0], 0.0, 0.0,
            LookControl::BEDROCK_MOVING_YAW_STEP,
            LookControl::BEDROCK_PITCH_STEP,
            LookControl::BEDROCK_PITCH_LIMIT);
        assert_eq!(yaw, 40.0);
        look.set_look_at_array([0.0, -34.4, 0.0]); // straight below
        let (_, pitch) = look.tick_bedrock(
            [0.0, 65.6, 0.0], 0.0, 55.0,
            LookControl::BEDROCK_IDLE_YAW_STEP,
            LookControl::BEDROCK_PITCH_STEP,
            LookControl::BEDROCK_PITCH_LIMIT);
        assert_eq!(pitch, 60.0);
        // Look: 0..360 yaw out, caller caps/clamp honoured, and an
        // expired control returns angles unchanged (yaw normalised).
        let mut look = LookControl::default();
        assert!(!look.is_active());
        look.set_look_at_array([0.0, 65.6, 10.0]); // due +z: want yaw 0
        assert!(look.is_active());
        let (yaw, pitch) = look.tick_bedrock(
            [0.0, 65.6, 0.0], 350.0, 0.0, 40.0, 15.0, 60.0);
        assert_eq!((yaw, pitch), (0.0, 0.0)); // +10 wrapped, not 360
        look.clear();
        assert!(!look.is_active());
        assert_eq!(look.tick_bedrock([0.0; 3], 370.0, 5.0, 40.0, 15.0, 60.0),
                   (10.0, 5.0));
        // Pitch clamp is the caller's +-60, not vanilla +-90.
        look.set_look_at_array([0.0, 165.6, 0.0]); // straight overhead
        let (_, pitch) = look.tick_bedrock(
            [0.0, 65.6, 0.0], 0.0, -55.0, 40.0, 15.0, 60.0);
        assert_eq!(pitch, -60.0); // -55 - 15 clamped at -60

        // Sink: Default is vanilla 150..250; tick_bedrock takes
        // entities pos/tick and caller-resolved nav_done, so LOS
        // direct steering (nav_done=false, no path) keeps it armed
        // instead of erasing the walk target, while a finished
        // path (nav_done=true) gives up and erases it.
        let mut rng = Rng::new(7);
        let mut brain = Brain::new();
        let mut sink = MoveToTargetSink::default();
        brain.set_walk_target(WalkTarget::new(BlockPos::new(10, 64, 0), 0.5, 1));
        assert!(sink.tick_bedrock(&mut brain, true, [0.0, 64.0, 0.0], 0, &mut rng));
        assert_eq!(sink.last_target(), Some(BlockPos::new(10, 64, 0)));
        assert!(!sink.tick_bedrock(&mut brain, false, [0.0, 64.0, 0.0], 1, &mut rng));
        assert!(sink.running());
        assert!(brain.walk_target().is_some());
        assert!(!sink.tick_bedrock(&mut brain, true, [0.0, 64.0, 0.0], 2, &mut rng));
        assert!(!sink.running());
        assert!(brain.walk_target().is_none());
        // reset(): goal switch forgets sink state only.
        brain.set_walk_target(WalkTarget::new(BlockPos::new(5, 64, 0), 0.5, 1));
        assert!(sink.tick_bedrock(&mut brain, false, [0.0, 64.0, 0.0], 3, &mut rng));
        sink.reset();
        assert!(!sink.running());
        assert_eq!(sink.last_target(), None);
        assert!(brain.walk_target().is_some());
        // stop(): goal-stop hard stop only (Gate B: never from
        // move_toward) — stops nav AND erases the walk target.
        let mut nav = Navigation::default();
        nav.set_path(Path { nodes: vec![BlockPos::new(5, 64, 0)],
                            index: 0, partial: false, cost: 0.0 }, 0.5, 4);
        assert!(sink.tick_bedrock(&mut brain, nav.is_done(),
                                  [0.0, 64.0, 0.0], 4, &mut rng));
        sink.stop(&mut brain, &mut nav);
        assert!(!sink.running());
        assert!(nav.is_done());
        assert!(brain.walk_target().is_none());
    }

    #[test]
    fn selector_priority_order_tick_bedrock_and_locks() {
        let mut rng = Rng::new(11);
        let mut sel = GoalSelector::new();
        // Non-interruptable goal registered FIRST but outranked:
        // priority order, not insertion order, decides who locks.
        let mut fuse = cand("fuse", FLAG_MOVE | FLAG_LOOK, true);
        fuse.interruptable = false;
        sel.add(2, fuse);
        sel.add(0, cand("panic", FLAG_MOVE, true));
        tick_sel(&mut sel, &mut rng);
        assert!(sel.is_running("panic"));
        assert!(!sel.is_running("fuse"));
        assert_eq!(sel.locked_by(FLAG_MOVE), Some("panic"));
        assert_eq!(sel.locked_flags()[0], Some("panic"));
        assert_eq!(sel.locked_by(FLAG_MOVE | FLAG_LOOK), None);
        assert!(sel.stop_named("panic", &mut cx(&mut rng)));
        assert!(!sel.stop_named("panic", &mut cx(&mut rng)));
        assert_eq!(sel.locked_by(FLAG_MOVE), None);

        // tick_bedrock returns sync stops AND arbitration starts.
        let mut sel = GoalSelector::new();
        let ev = sel.tick_bedrock(
            &[(1, CandidateGoal::new("wander", FLAG_MOVE, true, true, true))],
            42, [1.0, 64.0, 2.0], true, false, 0, &mut rng);
        assert!(ev.contains(&GoalEvent::Started("wander")));
        let ev = sel.tick_bedrock(
            &[], 43, [1.0, 64.0, 2.0], true, false, 0, &mut rng);
        assert!(ev.contains(&GoalEvent::Stopped("wander")));
        assert!(!sel.is_running("wander"));

        // Candidate sync never clobbers a stateful `add` goal
        // of the same name.
        let mut sel = GoalSelector::new();
        sel.add(1, cand("stateful", FLAG_MOVE, true));
        tick_sel(&mut sel, &mut rng);
        sel.tick_bedrock(
            &[(0, cand("stateful", FLAG_LOOK, false))],
            1, [0.0; 3], true, false, 0, &mut rng);
        assert!(sel.entries().contains(&(1, "stateful", true)));
    }

    #[test]
    fn brain_tick_and_typed_getters() {
        let mut brain = Brain::new();
        brain.set_villager_schedule(false);
        brain.set_with_expiry(MemoryKind::IsPanicking, MemoryValue::Unit, 1);
        brain.set(MemoryKind::IsTempted, MemoryValue::Bool(true));
        brain.set(MemoryKind::TemptationCooldownTicks, MemoryValue::Int(7));
        brain.set(MemoryKind::NearestVisibleLivingEntities,
                  MemoryValue::Entities(vec![EntityRef::mob(3)]));
        // One tick_bedrock: forget outdated + schedule activity.
        assert_eq!(brain.tick_bedrock(2000), Activity::Work);
        assert_eq!(brain.activity, Activity::Work);
        assert!(brain.has(MemoryKind::IsPanicking));
        assert_eq!(brain.remaining_ttl(MemoryKind::IsPanicking), Some(0));
        assert_eq!(brain.get_bool(MemoryKind::IsTempted), Some(true));
        assert_eq!(brain.get_int(MemoryKind::TemptationCooldownTicks),
                   Some(7));
        assert_eq!(brain.get_entities(
                       MemoryKind::NearestVisibleLivingEntities),
                   Some(&[EntityRef::mob(3)][..]));
        assert_eq!(brain.get_bool(MemoryKind::Home), None);
    }

    #[test]
    fn navigation_bedrock_tick_and_recompute_gate() {
        let mut nav = Navigation::default();
        nav.set_path_nodes(
            vec![BlockPos::new(0, 64, 0), BlockPos::new(4, 64, 0)],
            1.0, 0);
        assert_eq!(nav.path_index(), Some(0));
        assert_eq!(nav.waypoint(), Some(Vec3::new(0.5, 64.0, 0.5)));
        assert_eq!(nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 1),
                   Some([4.5, 64.0, 0.5]));
        assert_eq!(nav.path_index(), Some(1));
        assert!(!nav.is_stuck());
        nav.request_recompute();
        assert!(!nav.take_recompute_due(10, false)); // throttle window
        assert!(nav.recompute_pending());
        assert!(nav.take_recompute_due(BEDROCK_NAV_RECOMPUTE_TICKS, false));
        assert!(!nav.take_recompute_due(100, false)); // consumed once
    }

    #[test]
    fn look_bedrock_wrappers_use_gate_constants() {
        let mut look = LookControl::default();
        look.set_look_at_array([0.0, 65.6, -10.0]); // want yaw 180
        let (yaw, _) = look.tick_bedrock_moving([0.0, 65.6, 0.0], 0.0, 0.0);
        assert_eq!(yaw, BEDROCK_MOVING_YAW_STEP);
        look.set_look_at_array([0.0, -34.4, 0.0]); // straight below
        let (_, pitch) = look.tick_bedrock_idle([0.0, 65.6, 0.0], 0.0, 55.0);
        assert_eq!(pitch, BEDROCK_PITCH_LIMIT);
    }

    #[test]
    fn sensor_clock_staggers() {
        let mut a = SensorClock::new(20, 0);
        let mut b = SensorClock::new(20, 7);
        assert!(a.due(0));
        assert!(!a.due(10));
        assert!(a.due(20));
        assert!(!b.due(0));
        assert!(b.due(7));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane_b {
    use super::*;
    #[test]
    fn horizon_value_type_conversions() {
        let v = Vec3::new(1.5, -2.5, 3.25);
        assert_eq!(v, horizon_core::geometry::Vec3::new(1.5, -2.5, 3.25));
        assert_eq!(v.block_pos(), BlockPos::new(1, -3, 3));
        let p = BlockPos::new(-4, 64, 9);
        assert_eq!(p, horizon_core::position::BlockPos::new(-4, 64, 9));
    }
}

// ---------------------------------------------------------------------------
// BH lane5: Horizon gameplay/client mob logic, direct copy harmonized
// to Bedrock 1.21.50 (LGPL-3.0-or-later, see NOTICE.md). Sources read
// as text from the vendored crates in this repo:
//   crates/horizon-client-lib/src/mobs/mod.rs
//     `finalize::mob_spawn`, `ai::{can_age_up,age_up}`,
//     `leash::{ELASTIC,SNAP,Holder,Pending}`, `riders::seat`,
//     `spawn_rules::Reason`, `DamageKind` bypass flags,
//     `Mob::dims`.
//   crates/horizon-gameplay/src/leads.rs `saved_leash` resolution.
// Harmonization: Horizon `Species` -> Bedrock short name `&str`
// (post-1.21.50 Horizon species such as parched/camel_husk/
// zombie_nautilus/sulfur_cube are excluded, as in mob_passive.rs),
// so this file stays entity/transport-free. Formulas, constants
// and branch order below are Horizon's, not re-derived.
//
// Mob looting is NOT here: the local decision duplicates
// (`equip_decision`, `can_replace_for_species`, and the rest
// of the equip/looting cores this section used to carry) were
// deleted; single owner is `horizon_gameplay::mob_looting`
// over the entities `BedrockHorizonLevel` bridge, in every
// build. What remains below is spawn/age/leash/seat/vocab:
// Horizon-copied, awaiting the call sites listed next, not
// wired. Do not claim otherwise.
// Spawn/age/persistence call sites:
//   - `finalize_spawn(base follow_range from MOB_DEFS, caller
//     triangle(0, 0.11485) draw, rng next_float)` at mob finalize;
//     caller stores the scaled follow range + left-handed flag.
//   - `mob_dims(MOB_DEFS width/height/eye, baby, species baby
//     scale, cube size (slime/magma only, else 0), model-scale
//     attribute (0 or 1 = unset), villager && sleeping)` whenever
//     bounds are (re)computed; caller owns AABB placement.
//   - Feeding a baby: gate on `can_age_up`, then
//     `age_up(age, forced_age, forced_age_timer, seconds, true)`
//     and write all three back; the caller ticks forced_age_timer
//     down and emits hearts — this file does neither.
//   - `saved_leash(...)` on save only: holder/pending from leash
//     state, leash_player = recorded leash player UUID,
//     level_player_uuid = host/first player UUID, mob_uuid closure
//     resolves a runtime id to its persistent UUID. Leash physics
//     (elastic > LEASH_ELASTIC, snap > LEASH_SNAP) is caller-side.
//   - `rider_seat(attachment offset from vehicle def, rider seat
//     offset, vehicle pos, vehicle yaw)`: yaw sign is Horizon's
//     Java convention — entities lane MUST verify against Bedrock
//     yaw on the phone test before trusting side seats.
//   - SpawnReason / MobDamageKind are vocab only: caller maps its
//     Bedrock spawn cause / damage cause onto them; the bypass_*
//     flags are the only behaviour. No post-1.21.50 species or
//     damage kinds (parched, camel_husk, zombie_nautilus,
//     sulfur_cube, spear) exist in this section.
// ---------------------------------------------------------------------------

/// Horizon `finalize::mob_spawn` draws: follow range takes a
/// triangle(0, 0.11485) bonus factor, left-handedness is 5%.
/// `triangle` is the caller's `RandomSource.triangle` draw.
pub fn finalize_spawn(follow_range: f64, triangle: f64, left_roll: f32) -> (f64, bool) {
    (follow_range * (1.0 + triangle), left_roll < 0.05)
}

/// Horizon `Mob::dims` scaling: baby scale, cube size and model
/// scale multiply width/height/eye in that order; a sleeping
/// villager is 0.2^3. Zero/negative size or a model scale of
/// exactly 1 (or unset, passed as 0) does not scale.
pub fn mob_dims(
    width: f64,
    height: f64,
    eye_height: f64,
    baby: bool,
    baby_scale: f64,
    size: i32,
    model_scale: f64,
    sleeping_villager: bool,
) -> (f64, f64, f64) {
    if sleeping_villager {
        return (0.2, 0.2, 0.2);
    }
    let (mut width, mut height, mut eye) = (width, height, eye_height);
    if baby {
        width *= baby_scale;
        height *= baby_scale;
        eye *= baby_scale;
    }
    if size > 0 {
        let scale = f64::from(size);
        width *= scale;
        height *= scale;
        eye *= scale;
    }
    if model_scale > 0.0 && model_scale != 1.0 {
        width *= model_scale;
        height *= model_scale;
        eye *= model_scale;
    }
    (width, height, eye)
}

/// Horizon `ai::can_age_up`: baby, not age-locked, and not a
/// skeleton/zombie horse (Bedrock short names).
pub fn can_age_up(short: &str, baby: bool, age_locked: bool) -> bool {
    baby && !age_locked && !matches!(short, "skeleton_horse" | "zombie_horse")
}

/// Horizon `ai::age_up` arithmetic over (age, forced_age,
/// forced_age_timer): age advances toward 0 and clamps there; a
/// forced grow records the delta and arms the 40-tick timer; on
/// reaching 0 the age becomes the forced age (breed cooldown).
pub fn age_up(age: i32, forced_age: i32, forced_age_timer: i32, seconds: i32, forced: bool) -> (i32, i32, i32) {
    let before = age;
    let grown = (before + seconds.saturating_mul(20)).min(0);
    let mut age = grown;
    let mut forced_age = forced_age;
    let mut forced_age_timer = forced_age_timer;
    if forced {
        forced_age = forced_age.saturating_add(grown.saturating_sub(before));
        if forced_age_timer == 0 {
            forced_age_timer = 40;
        }
    }
    if age == 0 {
        age = forced_age;
    }
    (age, forced_age, forced_age_timer)
}

/// Horizon `leash` distances: the lead stretches past 6 blocks and
/// snaps past 12.
pub const LEASH_ELASTIC: f64 = 6.0;
pub const LEASH_SNAP: f64 = 12.0;

// Saved-leash holder resolution has ONE owner:
// horizon-gameplay `leads::saved_leash`, called from the
// production entity save in server.rs `entity_records`.
// The local duplicate that lived here is deleted.

/// Horizon `riders::seat`: rotate the passenger attachment by
/// -yaw around Y, add the vehicle position, subtract rider offset.
pub fn rider_seat(attachment: Vec3, rider_offset: f64, at: Vec3, yaw_deg: f32) -> Vec3 {
    let angle = f64::from(-yaw_deg * std::f32::consts::PI / 180.0);
    let (sin, cos) = angle.sin_cos();
    // Vec3::rotate_y in horizon-core: x' = x cos + z sin,
    // z' = -x sin + z cos (Java Vec3.yRot).
    let rotated = Vec3::new(
        attachment.x * cos + attachment.z * sin,
        attachment.y,
        -attachment.x * sin + attachment.z * cos,
    );
    Vec3::new(at.x + rotated.x, at.y + rotated.y - rider_offset, at.z + rotated.z)
}

/// Horizon `spawn_rules::Reason` (`MobSpawnType`), verbatim set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpawnReason {
    Natural,
    ChunkGeneration,
    Spawner,
    TrialSpawner,
    Reinforcement,
    Patrol,
    Structure,
    Event,
    Command,
    SpawnItemUse,
    MobSummoned,
    Conversion,
    Breeding,
    Triggered,
    Jockey,
    Dispenser,
    Bucket,
    Load,
    DimensionTravel,
}

/// Horizon client `DamageKind` bypass flags, Bedrock-relevant set
/// (post-1.21.50 kinds such as sulfur-cube hot / spear are omitted
/// entirely; mace smash and wind charge exist in 1.21.50).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MobDamageKind {
    PlayerAttack,
    MaceSmash,
    MobAttack,
    MobAttackNoAggro,
    Arrow,
    Trident,
    Thrown,
    Fireball,
    Explosion,
    Fall,
    FlyIntoWall,
    FallingBlock,
    FallingStalactite,
    OnFire,
    InFire,
    Campfire,
    Lava,
    Drown,
    DryOut,
    Magic,
    IndirectMagic,
    Sting,
    Cactus,
    SweetBerryBush,
    Generic,
    InWall,
    Thorns,
    SonicBoom,
    Freeze,
    OutOfWorld,
    Cramming,
    FallingAnvil,
    Fireworks,
    GenericKill,
    LightningBolt,
    OutsideBorder,
    Spit,
    Stalagmite,
    Starve,
    HotFloor,
    WindCharge,
    Wither,
    WitherSkull,
}
impl MobDamageKind {
    pub fn bypasses_invulnerability(self) -> bool {
        matches!(self, Self::OutOfWorld | Self::GenericKill)
    }
    pub fn bypasses_effects(self) -> bool {
        matches!(self, Self::Starve)
    }
    pub fn bypasses_resistance(self) -> bool {
        // Same kind set as invulnerability bypass (single source).
        self.bypasses_invulnerability()
    }
    pub fn bypasses_wolf_armor(self) -> bool {
        matches!(
            self,
            Self::Cramming
                | Self::Drown
                | Self::DryOut
                | Self::Freeze
                | Self::InWall
                | Self::IndirectMagic
                | Self::Magic
                | Self::OutsideBorder
                | Self::Starve
                | Self::Thorns
                | Self::Wither
        )
    }
    pub fn bypasses_enchantments(self) -> bool {
        matches!(self, Self::SonicBoom)
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane5 {
    use super::*;

    #[test]
    fn age_leash_seat_dims_and_damage_flags() {
        assert!(can_age_up("cow", true, false));
        assert!(!can_age_up("zombie_horse", true, false));
        assert!(!can_age_up("cow", true, true));
        // -24000 + 600s*20 = -12000, forced delta recorded, timer armed.
        assert_eq!(age_up(-24000, 0, 0, 600, true), (-12000, 12000, 40));
        // Reaching 0 turns age into the forced age.
        assert_eq!(age_up(-100, 500, 10, 600, false), (500, 500, 10));
        // Yaw 0: seat is attachment + vehicle pos - rider offset.
        assert_eq!(rider_seat(Vec3::new(0.0, 1.0, 0.5), 0.35, Vec3::new(10.0, 64.0, 10.0), 0.0),
                   Vec3::new(10.0, 64.65, 10.5));
        assert_eq!(mob_dims(0.6, 1.8, 1.62, true, 0.5, 0, 0.0, false), (0.3, 0.9, 0.81));
        assert_eq!(mob_dims(0.52, 0.52, 0.26, false, 0.5, 4, 0.0, false), (2.08, 2.08, 1.04));
        assert_eq!(mob_dims(0.6, 1.95, 1.62, false, 0.5, 0, 1.0, true), (0.2, 0.2, 0.2));
        assert!(MobDamageKind::OutOfWorld.bypasses_invulnerability());
        assert!(MobDamageKind::Starve.bypasses_effects());
        assert!(MobDamageKind::SonicBoom.bypasses_enchantments());
        assert!(MobDamageKind::Wither.bypasses_wolf_armor());
        assert!(!MobDamageKind::PlayerAttack.bypasses_wolf_armor());
        let (range, left) = finalize_spawn(16.0, 0.1, 0.04);
        assert!((range - 17.6).abs() < 1e-9 && left);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_mobai_review {
    use super::*;

    fn cx<'a>(rng: &'a mut Rng) -> GoalCx<'a> {
        GoalCx { now: 0, pos: Vec3::ZERO, on_ground: true, in_water: false, rng }
    }
    fn cand(name: &'static str, flags: u8, can: bool) -> CandidateGoal {
        CandidateGoal { name, flags, interruptable: true, can_use: can, can_continue: can }
    }
    fn tick_sel(sel: &mut GoalSelector, rng: &mut Rng) -> Vec<GoalEvent> {
        let disabled = sel.disabled;
        sel.tick_bedrock(&[], 0, [0.0; 3], true, false, disabled, rng)
    }

    #[test]
    fn preempting_one_flag_frees_the_others_same_tick() {
        let mut rng = Rng::new(11);
        let mut sel = GoalSelector::new();
        sel.add(5, cand("wander_look", FLAG_MOVE | FLAG_LOOK, true));
        tick_sel(&mut sel, &mut rng);
        assert!(sel.is_running("wander_look"));
        // MOVE pre-empts (priority 1 < 5); the LOOK candidate is
        // lower priority than the stopped goal (6 > 5) yet must
        // start in the same tick — its flag is free now.
        sel.add(1, cand("panic", FLAG_MOVE, true));
        sel.add(6, cand("look", FLAG_LOOK, true));
        tick_sel(&mut sel, &mut rng);
        assert!(sel.is_running("panic"));
        assert!(sel.is_running("look"));
        assert!(!sel.is_running("wander_look"));
    }

    #[test]
    fn visibility_armour_only_gives_away_invisible() {
        let mut p = Sensed::new(EntityRef::player(1), "minecraft:player", Vec3::ZERO);
        p.armor_pieces = 4;
        assert_eq!(p.visibility_percent(), 1.0); // visible: armour hides nothing
        p.invisible = true;
        assert!((p.visibility_percent() - 0.7).abs() < 1e-12);
        p.armor_pieces = 0;
        assert!((p.visibility_percent() - 0.07).abs() < 1e-12);
        p.armor_pieces = 2;
        assert!((p.visibility_percent() - 0.35).abs() < 1e-12);
        // Floor of 2 blocks even naked + invisible + sneaking.
        p.armor_pieces = 0;
        assert_eq!(detection_range(16.0, &p, true), 2.0);
        assert_eq!(detection_range(0.0, &p, false), 0.0);
    }

    #[test]
    fn sensor_clock_keeps_stagger_phase_after_lag() {
        let mut a = SensorClock::new(20, 0);
        assert!(a.due(0));
        assert!(a.due(105)); // lag spike: scan once, phase kept
        assert!(!a.due(119));
        assert!(a.due(120));
    }

    #[test]
    fn target_unobserved_uses_unseen_window_not_instant_forget() {
        let mut st = TargetState::new(true, 60);
        let who = EntityRef::player(9);
        st.acquire(who, Vec3::new(5.0, 64.0, 0.0), 100);
        // Caller simply did not observe the target this tick.
        assert!(st.tick(150, Vec3::ZERO, 32.0, None));
        assert_eq!(st.chase_pos(None), Some(Vec3::new(5.0, 64.0, 0.0)));
        // A different entity's snapshot is not the chase position.
        let other = Sensed::new(EntityRef::mob(3), "minecraft:cow",
                                Vec3::new(1.0, 64.0, 0.0));
        assert_eq!(st.chase_pos(Some(&other)), Some(Vec3::new(5.0, 64.0, 0.0)));
        assert!(!st.tick(161, Vec3::ZERO, 32.0, None)); // unseen > 60
        // Observed dead/invalid clears immediately.
        st.acquire(who, Vec3::new(5.0, 64.0, 0.0), 200);
        let mut dead = Sensed::new(who, "minecraft:player", Vec3::new(5.0, 64.0, 0.0));
        dead.alive = false;
        assert!(!st.tick(201, Vec3::ZERO, 32.0, Some(&dead)));
    }

    #[test]
    fn schedule_unsorted_and_memory_names_sorted_present_only() {
        let sched = Schedule {
            default: Activity::Rest,
            entries: vec![(9000, Activity::Meet), (2000, Activity::Work)],
        };
        assert_eq!(sched.activity_at(10000), Activity::Meet);
        assert_eq!(sched.activity_at(3000), Activity::Work);
        assert_eq!(sched.activity_at(100), Activity::Rest);
        let mut brain = Brain::new();
        brain.set(MemoryKind::Custom("zzz"), MemoryValue::Unit);
        brain.set(MemoryKind::Home, MemoryValue::Unit);
        brain.set_with_expiry(MemoryKind::IsPanicking, MemoryValue::Unit, 0);
        brain.tick_bedrock(0); // expiry 0: present set tick only
        assert_eq!(brain.memory_names(), vec!["minecraft:home", "zzz"]);
        assert_eq!(villager_acceptable_distance("zombie"), Some(8.0));
        assert_eq!(villager_acceptable_distance("minecraft:zombie"), Some(8.0));
    }

    struct GridWorld {
        doors: Vec<BlockPos>,
        platform_from_x: Option<i32>,
    }
    impl PathWorld for GridWorld {
        fn path_type(&self, pos: BlockPos) -> PathType {
            if self.doors.contains(&pos) { return PathType::WalkableDoor; }
            if let Some(px) = self.platform_from_x {
                if pos.x >= px {
                    return if pos.y == 65 { PathType::Walkable }
                           else if pos.y == 64 { PathType::Blocked }
                           else { PathType::Open };
                }
            }
            if pos.y == 64 { PathType::Walkable } else { PathType::Open }
        }
    }

    #[test]
    fn path_doors_step_up_flying_and_exact_goal() {
        let start = BlockPos::new(0, 64, 0);
        let goal = BlockPos::new(6, 64, 0);
        let doors: Vec<BlockPos> =
            (-10..=10).map(|z| BlockPos::new(3, 64, z)).collect();
        let world = GridWorld { doors, platform_from_x: None };
        let mut profile = PathProfile::default();
        let path = find_path(&world, &profile, start, goal, 8192).unwrap();
        assert_eq!(path.end(), Some(goal)); // exact, not one short
        assert!(path.nodes.iter().any(|n| world.doors.contains(n)));
        profile.can_pass_doors = false;
        let path = find_path(&world, &profile, start, goal, 8192).unwrap();
        assert!(!path.partial);
        assert!(path.nodes.iter().all(|n| !world.doors.contains(n)));
        // One-block step up onto a platform.
        let world = GridWorld { doors: vec![], platform_from_x: Some(3) };
        let path = find_path(&world, &PathProfile::default(), start,
                             BlockPos::new(6, 65, 0), 8192).unwrap();
        assert_eq!(path.end(), Some(BlockPos::new(6, 65, 0)));
        assert!(!path.partial);
        // Flyer paths vertically to a goal above its level.
        let world = GridWorld { doors: vec![], platform_from_x: None };
        let mut fly = PathProfile::default();
        fly.kind = NavKind::Flying;
        let path = find_path(&world, &fly, start,
                             BlockPos::new(0, 67, 0), 8192).unwrap();
        assert_eq!(path.end(), Some(BlockPos::new(0, 67, 0)));
        assert!(!path.partial);
    }

    #[test]
    fn classify_bedrock_decoration_and_iron_door() {
        assert_eq!(classify_block("minecraft:short_grass"), PathType::Open);
        assert_eq!(classify_block("minecraft:oak_door"), PathType::WalkableDoor);
        assert_eq!(classify_block("minecraft:iron_door"), PathType::Blocked);
        assert_eq!(classify_block("minecraft:iron_trapdoor"), PathType::Blocked);
        assert_eq!(classify_column("minecraft:air", "minecraft:honey_block"),
                   PathType::StickyHoney);
        assert_eq!(PathType::BigMobsCloseToDanger.malus(), 4.0);
    }

    #[test]
    fn smooth_preserves_progress_and_stuck_clears() {
        let mut path = Path {
            nodes: (0..5).map(|x| BlockPos::new(x, 64, 0)).collect(),
            index: 1, partial: false, cost: 4.0,
        };
        smooth_path(&mut path, |_, _| true);
        assert_eq!(path.index, 1);
        assert_eq!(path.nodes, vec![BlockPos::new(0, 64, 0),
                                     BlockPos::new(1, 64, 0),
                                     BlockPos::new(4, 64, 0)]);
        let mut nav = Navigation::new(NavKind::Ground);
        nav.set_path(Path {
            nodes: vec![BlockPos::new(0, 64, 0), BlockPos::new(20, 64, 0)],
            index: 0, partial: false, cost: 20.0,
        }, 1.0, 0);
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 1);
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 101);
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 201);
        assert!(nav.is_stuck());
        nav.tick_bedrock([5.5, 64.0, 0.5], 0.6, 301); // moving again
        assert!(!nav.is_stuck());
    }

    #[test]
    fn sink_repaths_on_moved_target_and_look_turns_full_20() {
        let mut rng = Rng::new(7);
        let mut brain = Brain::new();
        let mut nav = Navigation::default();
        nav.set_path(Path { nodes: vec![BlockPos::new(10, 64, 0)],
                            index: 0, partial: false, cost: 0.0 }, 0.5, 0);
        let mut sink = MoveToTargetSink::new(150, 250);
        brain.set_walk_target(WalkTarget::new(BlockPos::new(10, 64, 0), 0.5, 1));
        assert!(sink.tick_bedrock(&mut brain, nav.is_done(), [0.0; 3], 0, &mut rng));
        assert!(!sink.tick_bedrock(&mut brain, nav.is_done(), [0.0; 3], 1, &mut rng));
        brain.set_walk_target(WalkTarget::new(BlockPos::new(-10, 64, 0), 0.5, 1));
        assert!(sink.tick_bedrock(&mut brain, nav.is_done(), [0.0; 3], 2, &mut rng));

        // A static target cannot prove the 20th tick turns: the
        // shortest wrapped yaw diff is at most 180 deg, i.e. 18
        // ticks at the 10 deg/tick cap (195 -> 0 is only +165 via
        // wrap, reached on tick 17, so ticks 18-20 rightly do not
        // move). Track a moving target instead: keep it 90 deg
        // ahead of the head without re-arming `look_time`, so every
        // armed tick must turn the full cap and the 21st must not
        // turn at all.
        let eye = Vec3::new(0.0, 65.6, 0.0);
        let mut look = LookControl::default();
        look.set_look_at_array([0.0, 65.6, 10.0]);
        assert_eq!(look.look_time, 20);
        let mut yaw: f64 = 195.0;
        for tick in 1..=20 {
            let want = (yaw + 90.0).to_radians();
            look.target = Some(Vec3::new(
                eye.x - 10.0 * want.sin(), eye.y, eye.z + 10.0 * want.cos()));
            let turned = look.tick_bedrock(
                eye.to_array(), yaw, 0.0, 10.0, 10.0, 90.0).0;
            assert_eq!(turned, (yaw + 10.0).rem_euclid(360.0),
                       "tick {tick} must turn");
            yaw = turned;
            if tick == 19 { assert_eq!(look.look_time, 1); }
        }
        assert_eq!(look.look_time, 0);
        // Expired: a further tick does not turn.
        let want = (yaw + 90.0).to_radians();
        look.target = Some(Vec3::new(
            eye.x - 10.0 * want.sin(), eye.y, eye.z + 10.0 * want.cos()));
        assert_eq!(look.tick_bedrock(eye.to_array(), yaw, 0.0,
                                     10.0, 10.0, 90.0).0, yaw);
        assert_eq!(wrap_degrees(540.0), -180.0);
        assert_eq!(wrap_degrees(-270.0), 90.0);
    }

    #[test]
    fn nav_audit_water_climber_leaves_and_classify() {
        // Classification gaps: lily pad, dripstone, crops, gates,
        // Bedrock legacy ids, and no nodes on leaves/fences.
        assert_eq!(classify_block("minecraft:lily_pad"),
                   PathType::DangerTrapdoor);
        assert_eq!(classify_block("minecraft:pointed_dripstone"),
                   PathType::DamageCautious);
        assert_eq!(classify_block("minecraft:wheat"), PathType::Open);
        assert_eq!(classify_block("minecraft:oak_fence_gate"),
                   PathType::WalkableDoor);
        assert_eq!(classify_block("minecraft:fence"), PathType::Fence);
        assert_eq!(classify_block("minecraft:leaves"), PathType::Leaves);
        // Legacy log ids: solid at feet, ground below.
        assert_eq!(classify_block("minecraft:log"), PathType::Blocked);
        assert_eq!(classify_block("minecraft:log2"), PathType::Blocked);
        assert_eq!(classify_block("minecraft:leaves2"), PathType::Leaves);
        assert_eq!(classify_column("minecraft:air", "minecraft:log2"),
                   PathType::Walkable);
        assert_eq!(classify_column("minecraft:air", "minecraft:oak_leaves"),
                   PathType::Leaves);
        assert_eq!(classify_column("minecraft:air", "minecraft:oak_fence"),
                   PathType::Fence);
        // No-collision worldgen blocks are OPEN, not walls:
        // nether/cave vines, lush-cave plants, water-surface
        // pickle/frog spawn, amethyst buds, redstone wire,
        // saplings and coral plants/fans -- while coral
        // blocks stay solid and flowering azalea leaves
        // are leaves (no canopy pathing).
        for name in ["minecraft:weeping_vines",
                     "minecraft:twisting_vines",
                     "minecraft:cave_vines_head_with_berries",
                     "minecraft:spore_blossom",
                     "minecraft:azalea",
                     "minecraft:flowering_azalea",
                     "minecraft:small_dripleaf_block",
                     "minecraft:sea_pickle",
                     "minecraft:frog_spawn",
                     "minecraft:mangrove_propagule",
                     "minecraft:amethyst_cluster",
                     "minecraft:large_amethyst_bud",
                     "minecraft:redstone_wire",
                     "minecraft:unlit_redstone_torch",
                     "minecraft:oak_sapling",
                     "minecraft:bamboo_sapling",
                     "minecraft:brain_coral",
                     "minecraft:dead_tube_coral_fan",
                     "minecraft:horn_coral_wall_fan"] {
            assert_eq!(classify_block(name), PathType::Open,
                       "{name}");
        }
        assert_eq!(classify_block("minecraft:brain_coral_block"),
                   PathType::Blocked);
        assert_eq!(classify_block(
                       "minecraft:azalea_leaves_flowered"),
                   PathType::Leaves);
        assert_eq!(classify_column(
                       "minecraft:air",
                       "minecraft:azalea_leaves_flowered"),
                   PathType::Leaves);
        // Frog spawn / sea pickle float on water: the
        // column prices as water border, not a wall.
        assert_eq!(classify_column("minecraft:frog_spawn",
                                    "minecraft:water"),
                   PathType::WaterBorder);
        // Live-chain shape: a vine column across a corridor
        // (feet + headroom, ground below) no longer seals
        // it -- find_path routes straight through, where
        // Blocked vines forced a partial path.
        struct VineCorridor;
        impl VineCorridor {
            fn block(pos: BlockPos) -> &'static str {
                if pos.y == 63 { "minecraft:grass_block" }
                else if pos.x == 2 && pos.y >= 64 {
                    "minecraft:weeping_vines"
                } else { "minecraft:air" }
            }
        }
        impl PathWorld for VineCorridor {
            fn path_type(&self, pos: BlockPos) -> PathType {
                // Same context-free column pricing the
                // entities adapter uses.
                classify_column(Self::block(pos),
                                Self::block(pos.offset_saturating(0, -1, 0)))
            }
        }
        let p = find_path(&VineCorridor, &PathProfile::default(),
                          BlockPos::new(0, 64, 0),
                          BlockPos::new(4, 64, 0), 4096)
            .expect("vine corridor path");
        assert!(!p.partial, "vine column sealed corridor: {p:?}");
        assert_eq!(p.end(), Some(BlockPos::new(4, 64, 0)));
        // Shallow-preferring amphibian pays for deep water only.
        let mut frog = PathProfile::default();
        frog.kind = NavKind::Amphibious { prefers_shallow: true };
        assert_eq!(frog.malus(PathType::Water), 2.0);
        assert_eq!(frog.malus(PathType::WaterBorder), 0.0);

        // Water column world: water at y=64, air above, land
        // (Walkable) only at x>=4. A fish must not path through
        // air to the land goal; a breaching mob may surface.
        struct Pond;
        impl PathWorld for Pond {
            fn path_type(&self, pos: BlockPos) -> PathType {
                if pos.y == 64 && pos.x < 4 { PathType::Water }
                else if pos.y == 64 { PathType::Walkable }
                else { PathType::Open }
            }
        }
        let start = BlockPos::new(0, 64, 0);
        let goal = BlockPos::new(6, 64, 0);
        let mut fish = PathProfile::default();
        fish.kind = NavKind::Water { breach: false };
        let p = find_path(&Pond, &fish, start, goal, 4096);
        assert!(p.as_ref().is_none_or(|p| p.partial
            && p.nodes.iter().all(|n| n.x < 4 && n.y == 64)),
            "fish left the water: {p:?}");
        let mut dolphin = PathProfile::default();
        dolphin.kind = NavKind::Water { breach: true };
        // Breach nodes are Open above water, still not land nodes.
        let p = find_path(&Pond, &dolphin, start,
                          BlockPos::new(2, 65, 0), 4096).unwrap();
        assert!(!p.partial);
        assert_eq!(p.end(), Some(BlockPos::new(2, 65, 0)));

        // Wall-climber: no climbing thin air, but a wall column
        // beside it is climbable.
        struct Wall { present: bool }
        impl PathWorld for Wall {
            fn path_type(&self, pos: BlockPos) -> PathType {
                if self.present && pos.x == 1 { return PathType::Blocked; }
                if pos.y == 64 { PathType::Walkable } else { PathType::Open }
            }
        }
        let mut spider = PathProfile::default();
        spider.kind = NavKind::WallClimber;
        spider.height = 0.9;
        let up = BlockPos::new(0, 67, 0);
        let p = find_path(&Wall { present: false }, &spider,
                          start, up, 4096);
        assert!(p.as_ref().is_none_or(|p| p.partial && p.end() != Some(up)),
            "spider climbed air: {p:?}");
        let p = find_path(&Wall { present: true }, &spider,
                          start, up, 4096).unwrap();
        assert!(!p.partial);
        assert_eq!(p.end(), Some(up));

        // A drop may not clip through a ledge block in the
        // landing column.
        struct Ledge;
        impl PathWorld for Ledge {
            fn path_type(&self, pos: BlockPos) -> PathType {
                if pos.z != 0 || pos.x < -2 { return PathType::Blocked; }
                match (pos.x, pos.y) {
                    (2, 65) => PathType::Blocked,
                    (x, 63) if x >= 2 => PathType::Walkable,
                    (x, 66) if x <= 1 => PathType::Walkable,
                    _ => PathType::Open,
                }
            }
        }
        let p = find_path(&Ledge, &PathProfile::default(),
                          BlockPos::new(0, 66, 0),
                          BlockPos::new(4, 63, 0), 4096);
        assert!(p.as_ref().is_none_or(|p| p.partial
            && p.nodes.iter().all(|n| n.x <= 1)),
            "mob fell through the ledge: {p:?}");

        // Navigation: delayed recompute respects the 20-tick
        // gate, a fresh path resets the stuck anchor, and a
        // finished path clears its target.
        let mut nav = Navigation::default();
        nav.set_path(Path { nodes: vec![BlockPos::new(0, 64, 0),
                                        BlockPos::new(9, 64, 0)],
                            index: 0, partial: false, cost: 9.0 }, 1.0, 100);
        nav.request_recompute();
        assert!(nav.recompute_pending());
        assert!(!nav.should_recompute(110, false));
        assert!(nav.should_recompute(120, false));
        assert!(nav.should_recompute(101, true));
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 101);
        nav.set_path(Path { nodes: vec![BlockPos::new(0, 64, 0),
                                        BlockPos::new(9, 64, 0)],
                            index: 2, partial: false, cost: 9.0 }, 1.0, 102);
        assert_eq!(nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 103), None);
        assert_eq!(nav.target_pos, None);
        assert!(!nav.is_stuck());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave5 {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn cx<'a>(rng: &'a mut Rng) -> GoalCx<'a> {
        GoalCx { now: 0, pos: Vec3::ZERO, on_ground: true, in_water: false, rng }
    }
    fn cand(name: &'static str, flags: u8, can: bool) -> CandidateGoal {
        CandidateGoal { name, flags, interruptable: true, can_use: can, can_continue: can }
    }
    fn tick_sel(sel: &mut GoalSelector, rng: &mut Rng) -> Vec<GoalEvent> {
        let disabled = sel.disabled;
        sel.tick_bedrock(&[], 0, [0.0; 3], true, false, disabled, rng)
    }

    /// Stateful goal recording the context it was ticked with.
    #[derive(Debug)]
    struct Probe(Arc<Mutex<Option<(u64, [f64; 3], bool, bool)>>>);
    impl Goal for Probe {
        fn name(&self) -> &'static str { "probe" }
        fn flags(&self) -> u8 { FLAG_MOVE }
        fn can_use(&mut self, _cx: &mut GoalCx) -> bool { true }
        fn tick(&mut self, cx: &mut GoalCx) {
            *self.0.lock().unwrap() =
                Some((cx.now, cx.pos.to_array(), cx.on_ground, cx.in_water));
        }
    }

    #[test]
    fn goal_tick_bedrock_real_cx_disabled_and_stop_all() {
        let mut rng = Rng::new(5);
        let seen = Arc::new(Mutex::new(None));
        let mut sel = GoalSelector::new();
        sel.add(1, Probe(seen.clone()));
        // Empty candidates = stateful-only tick; the goal sees
        // the REAL tick/pos/facts, not now:0/zero placeholders.
        let ev = sel.tick_bedrock(
            &[], 777, [3.0, 64.0, -2.0], false, true, 0, &mut rng);
        assert!(ev.contains(&GoalEvent::Started("probe")));
        assert_eq!(*seen.lock().unwrap(),
                   Some((777, [3.0, 64.0, -2.0], false, true)));
        assert_eq!(sel.locked_flags(),
                   [Some("probe"), None, None, None]);
        // Disabled mask is per-tick authoritative (stray bits
        // outside FLAG_ALL are masked off, not stored).
        let ev = sel.tick_bedrock(
            &[], 778, [3.0, 64.0, -2.0], true, false,
            FLAG_MOVE | 0x80, &mut rng);
        assert!(ev.contains(&GoalEvent::Stopped("probe")));
        assert_eq!(sel.disabled, FLAG_MOVE);
        assert!(!sel.is_running("probe"));
        // Re-enable, then stop_all_bedrock frees every lock
        // but keeps the goal registered.
        sel.tick_bedrock(&[], 779, [0.0; 3], true, false, 0, &mut rng);
        assert!(sel.is_running("probe"));
        let ev = sel.stop_all_bedrock(780, [0.0; 3], true, false, &mut rng);
        assert!(ev.contains(&GoalEvent::Stopped("probe")));
        assert_eq!(sel.locked_flags(), [None; FLAG_COUNT]);
        assert!(sel.has("probe"));
        assert_eq!(FLAG_ALL,
                   FLAG_MOVE | FLAG_LOOK | FLAG_JUMP | FLAG_TARGET);
    }

    #[test]
    fn brain_tick_bedrock_schedule_wrap_name_and_no_schedule() {
        let mut brain = Brain::new();
        brain.set_villager_schedule(false);
        brain.set_with_expiry(
            MemoryKind::LookTarget,
            MemoryValue::Entity(EntityRef::player(1)),
            BEDROCK_LOOK_TARGET_TTL_TICKS);
        assert_eq!(brain.tick_bedrock(2000), Activity::Work);
        assert_eq!(brain.activity.name(), "work");
        // time_of_day wraps at BEDROCK_DAY_TICKS, both ways.
        assert_eq!(brain.tick_bedrock(24000 + 9000), Activity::Meet);
        assert_eq!(brain.tick_bedrock(-24000 + 13000), Activity::Rest);
        assert_eq!(Activity::Rest.name(), "rest");
        assert_eq!(Activity::Custom("hunt").name(), "hunt");
        // No schedule: activity is left exactly as forced,
        // memories still expire.
        let mut brain = Brain::new();
        brain.activity = Activity::Fight;
        brain.set_with_expiry(MemoryKind::IsPanicking,
                              MemoryValue::Unit, 0);
        assert_eq!(brain.tick_bedrock(2000), Activity::Fight);
        assert!(!brain.has(MemoryKind::IsPanicking));
        // Single-source constants pinned at entities' values.
        assert_eq!(BEDROCK_DAY_TICKS, 24000);
        assert_eq!(BEDROCK_LOOK_TARGET_TTL_TICKS, 20);
        assert_eq!(BEDROCK_ATTACK_TARGET_TTL_TICKS, 40);
        // Mirror helpers write exactly those TTLs; None erases.
        let mut brain = Brain::new();
        brain.mirror_look_target_bedrock(Some(EntityRef::player(4)));
        brain.mirror_attack_target_bedrock(Some(EntityRef::mob(5)));
        assert_eq!(brain.get_entity(MemoryKind::LookTarget),
                   Some(EntityRef::player(4)));
        assert_eq!(brain.remaining_ttl(MemoryKind::LookTarget),
                   Some(BEDROCK_LOOK_TARGET_TTL_TICKS));
        assert_eq!(brain.remaining_ttl(MemoryKind::AttackTarget),
                   Some(BEDROCK_ATTACK_TARGET_TTL_TICKS));
        brain.mirror_look_target_bedrock(None);
        brain.mirror_attack_target_bedrock(None);
        assert!(!brain.has(MemoryKind::LookTarget));
        assert!(!brain.has(MemoryKind::AttackTarget));
        // A non-positive sensor range senses nothing.
        let near = Sensed::new(EntityRef::player(1),
                               "minecraft:player", Vec3::ZERO);
        sense_nearest_living(&mut brain, Vec3::ZERO, -16.0, &[near]);
        assert!(!brain.has(MemoryKind::NearestVisiblePlayer));
        // Candidate stray flag bits are masked at construction.
        assert_eq!(CandidateGoal::new("x", FLAG_MOVE | 0x80,
                                      true, true, true).flags,
                   FLAG_MOVE);
    }

    #[test]
    fn navigation_tick_bedrock_constants_and_reach() {
        // Associated constants are aliases of the single source.
        assert_eq!(Navigation::RECOMPUTE_TICKS,
                   BEDROCK_NAV_RECOMPUTE_TICKS);
        assert_eq!(Navigation::STUCK_WINDOW_TICKS,
                   BEDROCK_NAV_STUCK_WINDOW_TICKS);
        assert_eq!(Navigation::WAYPOINT_REACH_FACTOR,
                   BEDROCK_NAV_WAYPOINT_REACH_FACTOR);
        assert_eq!(Navigation::WAYPOINT_MIN_REACH,
                   BEDROCK_NAV_WAYPOINT_MIN_REACH);
        assert_eq!(Navigation::WAYPOINT_Y_TOLERANCE,
                   BEDROCK_NAV_WAYPOINT_Y_TOLERANCE);
        assert_eq!(Navigation::STUCK_MIN_MOVE,
                   BEDROCK_NAV_STUCK_MIN_MOVE);
        // Wide mob: reach = 2.0 * 0.75 = 1.5, so standing 1.4
        // blocks from the first centre already advances.
        let mut nav = Navigation::default();
        nav.set_path_nodes(
            vec![BlockPos::new(0, 64, 0), BlockPos::new(4, 64, 0)],
            1.0, 0);
        assert_eq!(nav.waypoint_array(), Some([0.5, 64.0, 0.5]));
        assert_eq!(nav.tick_bedrock([1.9, 64.0, 0.5], 2.0, 1),
                   Some([4.5, 64.0, 0.5]));
        assert_eq!(nav.path_index(), Some(1));
        // Narrow mob: reach floor 0.5, 0.6 away does not advance;
        // y beyond tolerance does not advance either.
        let mut nav = Navigation::default();
        nav.set_path_nodes(
            vec![BlockPos::new(0, 64, 0), BlockPos::new(4, 64, 0)],
            1.0, 0);
        assert_eq!(nav.tick_bedrock([1.1, 64.0, 0.5], 0.6, 1),
                   Some([0.5, 64.0, 0.5]));
        assert_eq!(nav.tick_bedrock([0.5, 66.0, 0.5], 0.6, 2),
                   Some([0.5, 64.0, 0.5]));
        assert_eq!(nav.path_index(), Some(0));
        // Walk both nodes: finished path is None, with
        // target/stuck cleared.
        assert_eq!(nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 3),
                   Some([4.5, 64.0, 0.5]));
        assert_eq!(nav.tick_bedrock([4.5, 64.0, 0.5], 0.6, 4), None);
        assert!(nav.is_done());
        assert_eq!(nav.target_pos, None);
        assert!(!nav.is_stuck());
        // Stuck verdict lands ONE window after the first tick
        // of a path (anchor set then), not two.
        let mut nav = Navigation::default();
        nav.set_path_nodes(
            vec![BlockPos::new(0, 64, 0), BlockPos::new(9, 64, 0)],
            1.0, 0);
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 1);
        assert!(!nav.is_stuck());
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6,
                         1 + BEDROCK_NAV_STUCK_WINDOW_TICKS);
        assert!(nav.is_stuck());
    }

    #[test]
    fn invalid_inputs_hold_instead_of_poisoning_live_ticks() {
        // TargetState: negative/NaN follow range holds
        // nothing (was: squared back to life / held forever);
        // chase_pos is the tick's own last-known source.
        for range in [-16.0, f64::NAN, f64::INFINITY, 0.0] {
            let mut st = TargetState::bedrock();
            st.acquire(EntityRef::player(1), Vec3::new(3.0, 64.0, 0.0), 0);
            let seen = Sensed::new(EntityRef::player(1),
                                   "minecraft:player",
                                   Vec3::new(3.0, 64.0, 0.0));
            assert!(!st.tick(1, Vec3::ZERO, range, Some(&seen)),
                    "range {range} must not hold a target");
            assert_eq!(st.target, None);
        }
        let mut st = TargetState::bedrock();
        st.acquire(EntityRef::player(1), Vec3::new(3.0, 64.0, 0.0), 0);
        let mut hidden = Sensed::new(EntityRef::player(1),
                                     "minecraft:player",
                                     Vec3::new(9.0, 64.0, 0.0));
        hidden.visible = false;
        assert!(st.tick(1, Vec3::ZERO, 16.0, Some(&hidden)));
        assert_eq!(st.last_known_pos, Some(Vec3::new(3.0, 64.0, 0.0)));
        assert_eq!(st.chase_pos(Some(&hidden)), st.last_known_pos);
        // turn_toward: NaN step held instead of clamp panic;
        // sane turn unchanged, antipode still turns positive.
        assert_eq!(turn_toward(10.0, 90.0, f64::NAN), 10.0);
        assert_eq!(turn_toward(10.0, f64::INFINITY, 30.0), 10.0);
        assert_eq!(turn_toward(0.0, 180.0, 30.0), 30.0);
        assert_eq!(turn_toward(0.0, -180.0, 30.0), 30.0);
        // LookControl: non-finite target eye holds angles.
        let mut look = LookControl::default();
        look.set_look_at_array([f64::NAN, 64.0, 0.0]);
        assert_eq!(look.tick_bedrock_idle([0.0, 64.0, 0.0], 45.0, 5.0),
                   (45.0, 5.0));
        // Footprint cells: infinite/huge clamps, sane same.
        let mut profile = PathProfile::default();
        assert_eq!((profile.width_cells(), profile.height_cells()), (1, 2));
        profile.width = f32::INFINITY;
        profile.height = 1.0e9;
        assert_eq!((profile.width_cells(), profile.height_cells()), (16, 16));
        // Malus override: NaN fails closed as impassable
        // (-1), not free (`worst.max(NaN)` dropped it in
        // find_path); sane overrides read back unchanged.
        let mut profile = PathProfile::default();
        profile.set_malus(PathType::WaterBorder, f32::NAN);
        assert_eq!(profile.malus(PathType::WaterBorder), -1.0);
        profile.set_malus(PathType::Lava, 0.0);
        assert_eq!(profile.malus(PathType::Lava), 0.0);
        assert_eq!(profile.malus(PathType::Water), 8.0);
        // Navigation: infinite width does not eat the path.
        let mut nav = Navigation::default();
        nav.set_path_nodes(
            vec![BlockPos::new(4, 64, 0), BlockPos::new(8, 64, 0)],
            1.0, 0);
        assert_eq!(nav.tick_bedrock([0.5, 64.0, 0.5], f32::INFINITY, 1),
                   Some([4.5, 64.0, 0.5]));
        assert_eq!(nav.waypoint(), Some(Vec3::new(4.5, 64.0, 0.5)));
        // Sink/Timed at the i64::MAX tick clamp: no overflow,
        // not instantly timed out.
        let mut brain = Brain::new();
        brain.set_walk_target(WalkTarget::new(
            BlockPos::new(9, 64, 0), 1.0, 0));
        let mut sink = MoveToTargetSink::default();
        let mut rng = Rng::new(3);
        assert!(sink.tick_bedrock(&mut brain, false,
                                  [0.5, 64.0, 0.5], u64::MAX, &mut rng));
        assert!(sink.running());
        // Sink stop via reset: nav + walk target cleared.
        let mut nav = Navigation::default();
        nav.set_path_nodes(vec![BlockPos::new(9, 64, 0)], 1.0, 0);
        sink.stop(&mut brain, &mut nav);
        assert!(!sink.running() && nav.is_done());
        assert!(brain.walk_target().is_none());
        // random_pos: non-finite scores never lock the pick.
        let mut rng = Rng::new(7);
        let mut calls = 0;
        let picked = random_pos(
            &mut rng, BlockPos::new(0, 64, 0), 4, 1, 10, |_| {
                calls += 1;
                if calls == 1 { Some(f64::NAN) } else { Some(1.0) }
            });
        assert!(picked.is_some());
        let mut rng = Rng::new(7);
        assert_eq!(random_pos(&mut rng, BlockPos::new(0, 64, 0),
                              4, 1, 10, |_| Some(f64::INFINITY)),
                   None);
    }

    #[test]
    fn identical_repath_keeps_waypoint_progress() {
        // Vanilla sameAs guard: re-issuing the same node
        // list must not restart at node 0 (mob walking back
        // over passed nodes); speed still updates and the
        // recompute throttle re-stamps.
        let nodes = vec![BlockPos::new(0, 64, 0),
                         BlockPos::new(4, 64, 0),
                         BlockPos::new(8, 64, 0)];
        let mut nav = Navigation::default();
        nav.set_path_nodes(nodes.clone(), 1.0, 0);
        assert_eq!(nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 1),
                   Some([4.5, 64.0, 0.5]));
        assert_eq!(nav.path_index(), Some(1));
        nav.request_recompute();
        nav.set_path_nodes(nodes, 2.0, 50);
        assert_eq!(nav.path_index(), Some(1),
                   "identical repath restarted the path");
        assert_eq!(nav.speed_modifier, 2.0);
        assert_eq!(nav.waypoint(), Some(Vec3::new(4.5, 64.0, 0.5)));
        assert!(!nav.recompute_pending());
        assert!(!nav.should_recompute(50, false));
        assert!(nav.should_recompute(
            50 + BEDROCK_NAV_RECOMPUTE_TICKS, false));
        // A different route replaces and restarts as before.
        nav.set_path_nodes(vec![BlockPos::new(0, 64, 4),
                                BlockPos::new(8, 64, 4)], 1.0, 60);
        assert_eq!(nav.path_index(), Some(0));
        assert_eq!(nav.target_pos, Some(BlockPos::new(8, 64, 4)));
        // same_as itself: node list only, index/partial free.
        let a = Path { nodes: vec![BlockPos::new(1, 64, 1)],
                       index: 1, partial: true, cost: 9.0 };
        let b = Path { nodes: vec![BlockPos::new(1, 64, 1)],
                       index: 0, partial: false, cost: 0.0 };
        assert!(a.same_as(Some(&b)));
        assert!(!a.same_as(None));
        // set_unit pin (no production Unit writer yet):
        // expiry and permanent forms match set_with_expiry/set.
        let mut brain = Brain::new();
        brain.set_unit(MemoryKind::IsPanicking, Some(2));
        assert!(brain.has(MemoryKind::IsPanicking));
        brain.tick_bedrock(0);
        brain.tick_bedrock(0);
        assert!(brain.has(MemoryKind::IsPanicking));
        brain.tick_bedrock(0);
        assert!(!brain.has(MemoryKind::IsPanicking));
        brain.set_unit(MemoryKind::IsPanicking, None);
        brain.tick_bedrock(0);
        assert!(brain.has(MemoryKind::IsPanicking));
        // dist via length: 3-4-5 triangle, exact.
        assert_eq!(Vec3::new(3.0, 4.0, 0.0).dist(Vec3::ZERO), 5.0);
        assert_eq!(Vec3::new(3.0, 4.0, 0.0).length(), 5.0);
    }

    #[test]
    fn identical_repath_after_finish_restarts_path() {
        // Regression: the sameAs guard kept a FINISHED
        // path's index when the identical route was
        // re-issued, so `is_done` stayed true forever --
        // entities' sink read the fresh repath as "path
        // finished" and gave up (60-tick refusal) instead
        // of walking it again after e.g. knockback.
        let nodes = vec![BlockPos::new(0, 64, 0),
                         BlockPos::new(4, 64, 0)];
        let mut nav = Navigation::default();
        nav.set_path_nodes(nodes.clone(), 1.0, 0);
        assert_eq!(nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 1),
                   Some([4.5, 64.0, 0.5]));
        assert_eq!(nav.tick_bedrock([4.5, 64.0, 0.5], 0.6, 2),
                   None);
        assert!(nav.is_done());
        // Identical repath of the finished route restarts.
        nav.set_path_nodes(nodes.clone(), 1.0, 3);
        assert!(!nav.is_done(),
                "finished path stayed done on identical repath");
        assert_eq!(nav.path_index(), Some(0));
        assert_eq!(nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 4),
                   Some([4.5, 64.0, 0.5]));
        // An incoming finished path over the same nodes
        // still finishes navigation (explicit done wins
        // over the progress guard).
        nav.set_path(Path { nodes, index: 2, partial: false,
                            cost: 4.0 }, 1.0, 5);
        assert!(nav.is_done());
        assert_eq!(nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 6),
                   None);
        assert_eq!(nav.target_pos, None);
    }

    #[test]
    fn stale_candidate_stop_routes_through_stop_named() {
        // stop_named adoption: a candidate the decision
        // chain drops is stopped (locks freed) inside
        // tick_bedrock's sync, before arbitration, so a
        // lower-priority same-flag candidate starts the
        // SAME tick instead of waiting for the stale lock.
        let cand = |name, flags| CandidateGoal::new(
            name, flags, true, true, true);
        let mut rng = Rng::new(11);
        let mut sel = GoalSelector::new();
        let ev = sel.tick_bedrock(
            &[(1, cand("panic", FLAG_MOVE)),
              (2, cand("look_at", FLAG_LOOK))],
            100, [0.5, 64.0, 0.5], true, false, 0, &mut rng);
        assert!(ev.contains(&GoalEvent::Started("panic")));
        assert_eq!(sel.locked_flags(),
                   [Some("panic"), Some("look_at"), None, None]);
        // panic + look_at go stale; stroll (MOVE, worse
        // priority) must still start this tick on the
        // freed MOVE lock, with exactly one Stopped each.
        let ev = sel.tick_bedrock(
            &[(5, cand("stroll", FLAG_MOVE))],
            101, [0.5, 64.0, 0.5], true, false, 0, &mut rng);
        for name in ["panic", "look_at"] {
            assert_eq!(ev.iter()
                .filter(|e| **e == GoalEvent::Stopped(name))
                .count(), 1, "one Stopped for stale {name}");
            assert!(!sel.has(name), "stale {name} removed");
        }
        assert!(ev.contains(&GoalEvent::Started("stroll")));
        assert_eq!(sel.running_names(), vec!["stroll"]);
        assert_eq!(sel.locked_flags(),
                   [Some("stroll"), None, None, None]);
        // Re-syncing the same candidate is not stale: no
        // stop/start churn.
        let ev = sel.tick_bedrock(
            &[(5, cand("stroll", FLAG_MOVE))],
            102, [0.5, 64.0, 0.5], true, false, 0, &mut rng);
        assert!(ev.is_empty(), "no churn on re-sync: {ev:?}");
        assert!(sel.is_running("stroll"));
        // A stateful `add` goal is never swept by the
        // candidate sync, even when every candidate goes
        // stale in the same tick.
        let seen = Arc::new(Mutex::new(None));
        let mut sel = GoalSelector::new();
        sel.add(1, Probe(seen));
        sel.tick_bedrock(
            &[(2, cand("look_at", FLAG_LOOK))],
            200, [0.0; 3], true, false, 0, &mut rng);
        assert!(sel.is_running("probe"));
        assert!(sel.is_running("look_at"));
        let ev = sel.tick_bedrock(
            &[], 201, [0.0; 3], true, false, 0, &mut rng);
        assert_eq!(ev, vec![GoalEvent::Stopped("look_at")]);
        assert!(sel.is_running("probe"));
        assert!(sel.has("probe") && !sel.has("look_at"));
        assert_eq!(sel.locked_flags(),
                   [Some("probe"), None, None, None]);
    }

    #[test]
    fn leash_sit_ride_named_stops_stop_move_only() {
        // Leash/sit/ride surface: each reason stops the
        // running MOVE goal by name through stop_named
        // (lock freed, goal stays registered), the LOOK
        // goal keeps running, and the stop only holds
        // while tick_bedrock keeps receiving FLAG_MOVE in
        // its disabled mask — clearing the mask resumes.
        let cand = |name, flags| CandidateGoal::new(
            name, flags, true, true, true);
        let cands = [(5, cand("wander", FLAG_MOVE)),
                     (6, cand("look_at", FLAG_LOOK))];
        let mut rng = Rng::new(12);
        for (i, reason) in [MoveStopReason::Leashed,
                            MoveStopReason::Sitting,
                            MoveStopReason::Riding].into_iter().enumerate() {
            let now = 300 + i as u64 * 10;
            let mut sel = GoalSelector::new();
            sel.tick_bedrock(&cands, now, [0.5, 64.0, 0.5],
                             true, false, 0, &mut rng);
            assert!(sel.is_running("wander"), "{}", reason.as_str());
            assert!(sel.is_running("look_at"), "{}", reason.as_str());
            let stopped = sel.stop_move_named_bedrock(
                reason, now + 1, [0.5, 64.0, 0.5],
                true, false, &mut rng);
            assert_eq!(stopped, vec!["wander"], "{}", reason.as_str());
            assert!(!sel.is_running("wander"), "{}", reason.as_str());
            assert!(sel.has("wander"), "stays registered: {}",
                    reason.as_str());
            assert!(sel.is_running("look_at"), "LOOK untouched: {}",
                    reason.as_str());
            assert_eq!(sel.locked_flags(),
                       [None, Some("look_at"), None, None],
                       "{}", reason.as_str());
            assert_eq!(sel.disabled, FLAG_MOVE, "{}", reason.as_str());
            // Idempotent: nothing MOVE left to stop.
            assert!(sel.stop_move_named_bedrock(
                reason, now + 2, [0.5, 64.0, 0.5],
                true, false, &mut rng).is_empty(), "{}", reason.as_str());
            // State holds: mask keeps wander stopped even
            // though its verdict still says can-use.
            sel.tick_bedrock(&cands, now + 3, [0.5, 64.0, 0.5],
                             true, false, FLAG_MOVE, &mut rng);
            assert!(!sel.is_running("wander"), "{}", reason.as_str());
            assert!(sel.is_running("look_at"), "{}", reason.as_str());
            // State clears: mask 0 lets wander resume.
            let ev = sel.tick_bedrock(&cands, now + 4,
                                      [0.5, 64.0, 0.5],
                                      true, false, 0, &mut rng);
            assert!(ev.contains(&GoalEvent::Started("wander")),
                    "{}", reason.as_str());
            assert!(sel.is_running("wander"), "{}", reason.as_str());
        }
        // Single named stop, entities-shaped: true once,
        // then false; other goals untouched.
        let mut sel = GoalSelector::new();
        sel.tick_bedrock(&cands, 400, [0.5, 64.0, 0.5],
                         true, false, 0, &mut rng);
        assert!(sel.stop_named_bedrock("look_at", 401,
                                       [0.5, 64.0, 0.5],
                                       true, false, &mut rng));
        assert!(!sel.stop_named_bedrock("look_at", 402,
                                        [0.5, 64.0, 0.5],
                                        true, false, &mut rng));
        assert!(!sel.stop_named_bedrock("nope", 403,
                                        [0.5, 64.0, 0.5],
                                        true, false, &mut rng));
        assert!(sel.is_running("wander"));
        assert_eq!(sel.locked_flags(),
                   [Some("wander"), None, None, None]);
    }

    #[test]
    fn set_path_bedrock_installs_stops_and_keeps_progress() {
        // Live surface for set_path in entities shape:
        // Option<&[[f64; 3]]> in, bool verdict out, the
        // tick_bedrock waypoint chain driven from it.
        let route = [[0.5, 64.0, 0.5], [4.5, 64.0, 0.5],
                     [8.5, 64.0, 0.5]];
        let mut nav = Navigation::default();
        // No route yet: None and empty both stop, no
        // stale path is invented.
        assert!(!nav.set_path_bedrock(None, 1.0, 0));
        assert!(nav.is_done());
        assert_eq!(nav.target_pos, None);
        assert!(!nav.set_path_bedrock(Some(&[]), 1.0, 0));
        assert!(nav.is_done());
        // Install: waypoints floor to nodes, target is
        // the last node, speed stamps through set_path.
        assert!(nav.set_path_bedrock(Some(&route), 1.5, 10));
        assert!(!nav.is_done());
        assert_eq!(nav.target_pos, Some(BlockPos::new(8, 64, 0)));
        assert_eq!(nav.speed_modifier, 1.5);
        assert_eq!(nav.waypoint_array(), Some([0.5, 64.0, 0.5]));
        assert_eq!(nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 11),
                   Some([4.5, 64.0, 0.5]));
        assert_eq!(nav.path_index(), Some(1));
        // Identical repath through the surface keeps
        // progress (set_path sameAs guard), speed updates.
        assert!(nav.set_path_bedrock(Some(&route), 2.0, 20));
        assert_eq!(nav.path_index(), Some(1),
                   "identical bedrock repath restarted the path");
        assert_eq!(nav.speed_modifier, 2.0);
        assert_eq!(nav.waypoint_array(), Some([4.5, 64.0, 0.5]));
        // A different route replaces and restarts.
        let other = [[0.5, 64.0, 4.5], [8.5, 64.0, 4.5]];
        assert!(nav.set_path_bedrock(Some(&other), 1.0, 30));
        assert_eq!(nav.path_index(), Some(0));
        assert_eq!(nav.target_pos, Some(BlockPos::new(8, 64, 4)));
        // Route lost (A* found nothing): None stops the
        // live path instead of leaving it driving.
        assert!(!nav.set_path_bedrock(None, 1.0, 40));
        assert!(nav.is_done());
        assert_eq!(nav.target_pos, None);
        assert_eq!(nav.tick_bedrock([0.5, 64.0, 4.5], 0.6, 41),
                   None);
        // Invalid inputs never reach set_path: a NaN
        // waypoint stops, a NaN/zero speed falls back
        // to 1.0 on an otherwise valid install.
        assert!(nav.set_path_bedrock(Some(&route), 1.0, 50));
        let bad = [[0.5, 64.0, 0.5], [f64::NAN, 64.0, 0.5]];
        assert!(!nav.set_path_bedrock(Some(&bad), 1.0, 51));
        assert!(nav.is_done());
        assert_eq!(nav.target_pos, None);
        assert!(nav.set_path_bedrock(Some(&route), f64::NAN, 52));
        assert_eq!(nav.speed_modifier, 1.0);
        assert!(nav.set_path_bedrock(Some(&route), 0.0, 53));
        assert_eq!(nav.speed_modifier, 1.0);
        assert!(!nav.is_done());
    }

    #[test]
    fn disabled_mask_bedrock_truth_table_and_tick() {
        // Owed (4) selector mask (PAID in entities):
        // goal-shaped, NOT blanket.
        // Every entities Goal::as_str() name x state.
        let goals = ["idle", "panic", "fuse", "wander",
                     "combat", "tempt", "love", "flee",
                     "float", "look_at", "follow", "sleep"];
        // No state: never masked, whatever the goal.
        for g in goals {
            assert_eq!(disabled_mask_bedrock(false, false, false, false, g),
                       0, "no state {g}");
        }
        // Leashed only: wander/tempt/love masked;
        // leash-follow, combat, panic/flee/fuse/sleep and
        // the non-MOVE goals exempt (blanket mask would
        // break exactly these).
        for g in ["wander", "tempt", "love"] {
            assert_eq!(disabled_mask_bedrock(true, true, false, false, g),
                       FLAG_MOVE, "leashed {g}");
        }
        for g in ["follow", "combat", "panic", "flee", "fuse",
                  "sleep", "float", "look_at", "idle"] {
            assert_eq!(disabled_mask_bedrock(true, true, false, false, g),
                       0, "leashed exempt {g}");
        }
        // Sitting / ridden: follow and combat join the
        // masked set; survival/self-state/non-MOVE exempt.
        for (leashed, sitting, riding, label) in [
            (false, true, false, "sitting"),
            (false, false, true, "ridden"),
            (true, true, false, "sitting+leashed"),
            (true, false, true, "ridden+leashed"),
            (true, true, true, "all three"),
        ] {
            for g in ["wander", "tempt", "love", "follow",
                      "combat"] {
                assert_eq!(
                    disabled_mask_bedrock(leashed, leashed, sitting, riding, g),
                    FLAG_MOVE, "{label} {g}");
            }
            for g in ["panic", "flee", "fuse", "sleep",
                      "float", "look_at", "idle"] {
                assert_eq!(
                    disabled_mask_bedrock(leashed, leashed, sitting, riding, g),
                    0, "{label} exempt {g}");
            }
        }
        // Unknown goal name fails closed under any state.
        assert_eq!(disabled_mask_bedrock(true, true, false, false, "stroll"),
                   FLAG_MOVE);
        assert_eq!(disabled_mask_bedrock(false, false, false, false, "stroll"),
                   0);
        // Tag-only leash (leashed, NO holder): wander and
        // follow-owner masked -- there is no holder to
        // leash-follow -- while combat keeps the
        // tag-inclusive exemption and panic stays exempt.
        // Holder without the tag half still counts leashed.
        assert_eq!(disabled_mask_bedrock(true, false, false, false, "follow"),
                   FLAG_MOVE, "tag-only follow-owner masked");
        assert_eq!(disabled_mask_bedrock(true, false, false, false, "wander"),
                   FLAG_MOVE, "tag-only wander masked");
        assert_eq!(disabled_mask_bedrock(true, false, false, false, "combat"),
                   0, "tag-only combat exempt");
        assert_eq!(disabled_mask_bedrock(true, false, false, false, "panic"),
                   0, "tag-only panic exempt");
        assert_eq!(disabled_mask_bedrock(false, true, false, false, "follow"),
                   0, "holder alone is leash-follow");
        assert_eq!(disabled_mask_bedrock(false, true, false, false, "wander"),
                   FLAG_MOVE, "holder alone masks wander");
        // Through the live tick entry: the mask the helper
        // returns is the mask tick_bedrock arbitrates with.
        let cand = |name, flags| CandidateGoal::new(
            name, flags, true, true, true);
        let mut rng = Rng::new(13);
        let mut sel = GoalSelector::new();
        let cands = [(5, cand("wander", FLAG_MOVE)),
                     (6, cand("look_at", FLAG_LOOK))];
        sel.tick_bedrock(&cands, 500, [0.5, 64.0, 0.5],
                         true, false, 0, &mut rng);
        assert!(sel.is_running("wander"));
        // Sit flips on: wander stops same tick, look_at
        // (LOOK, unmasked) keeps running.
        let mask = disabled_mask_bedrock(false, false, true, false, "wander");
        sel.tick_bedrock(&cands, 501, [0.5, 64.0, 0.5],
                         true, false, mask, &mut rng);
        assert!(!sel.is_running("wander"), "sitting wander masked");
        assert!(sel.is_running("look_at"), "LOOK not masked");
        assert_eq!(sel.disabled, FLAG_MOVE);
        // Leashed follow is exempt and runs; leashed
        // wander (above table) would not.
        let follow = [(5, cand("follow", FLAG_MOVE))];
        let mask = disabled_mask_bedrock(true, true, false, false, "follow");
        assert_eq!(mask, 0);
        sel.tick_bedrock(&follow, 502, [0.5, 64.0, 0.5],
                         true, false, mask, &mut rng);
        assert!(sel.is_running("follow"), "leash-follow exempt");
        // Tag-only leash: same follow candidate is masked
        // (follow-owner, no holder), stops same tick.
        let mask = disabled_mask_bedrock(true, false, false, false, "follow");
        assert_eq!(mask, FLAG_MOVE);
        sel.tick_bedrock(&follow, 502, [0.5, 64.0, 0.5],
                         true, false, mask, &mut rng);
        assert!(!sel.is_running("follow"), "tag-only follow masked");
        // Panic survives sitting; state clears, wander
        // resumes on mask 0.
        let panic = [(2, cand("panic", FLAG_MOVE))];
        let mask = disabled_mask_bedrock(false, false, true, false, "panic");
        sel.tick_bedrock(&panic, 503, [0.5, 64.0, 0.5],
                         true, false, mask, &mut rng);
        assert!(sel.is_running("panic"), "panic exempt while sitting");
        sel.tick_bedrock(&cands, 504, [0.5, 64.0, 0.5],
                         true, false, 0, &mut rng);
        assert!(sel.is_running("wander"), "mask cleared, wander resumes");
    }

    #[test]
    fn disabled_mask_tick_and_named_stop_spare_exempt_goals() {
        // Adoption shape: entities computes ONE mask for
        // the chain goal, but the candidate set also
        // carries a stale non-interruptable Fuse/Sleep
        // (MOVE|LOOK, can_use false, can_continue true).
        // A sitting/leashed wander mask (FLAG_MOVE) must
        // not kill that stale goal, and wander must not
        // start beside it.
        let cand = |name, flags, can_use, can_continue| {
            CandidateGoal::new(name, flags, true, can_use, can_continue)
        };
        let mut rng = Rng::new(14);
        for stale in ["fuse", "sleep"] {
            let mut sel = GoalSelector::new();
            let mut fuse = cand(stale, FLAG_MOVE | FLAG_LOOK, true, true);
            fuse.interruptable = false;
            sel.tick_bedrock(&[(3, fuse)], 600, [0.5, 64.0, 0.5],
                             true, false, 0, &mut rng);
            assert!(sel.is_running(stale), "{stale} starts");
            let mut stale_cand =
                cand(stale, FLAG_MOVE | FLAG_LOOK, false, true);
            stale_cand.interruptable = false;
            let cands = [(3, stale_cand),
                         (5, cand("wander", FLAG_MOVE, true, true)),
                         (1, cand("float", FLAG_JUMP, true, true))];
            let mask = disabled_mask_bedrock(
                false, false, true, false, "wander");
            assert_eq!(mask, FLAG_MOVE);
            let ev = sel.tick_bedrock(&cands, 601, [0.5, 64.0, 0.5],
                                      true, false, mask, &mut rng);
            assert!(sel.is_running(stale),
                    "stale {stale} survives wander mask");
            assert!(!ev.contains(&GoalEvent::Stopped(stale)),
                    "no stop event for {stale}");
            assert!(!sel.is_running("wander"),
                    "wander masked beside {stale}");
            assert!(sel.is_running("float"), "float exempt");
            // can_continue false still stops it: exemption
            // is from the mask, not from validity.
            let mut dead = cand(stale, FLAG_MOVE | FLAG_LOOK, false, false);
            dead.interruptable = false;
            sel.tick_bedrock(&[(3, dead)], 602, [0.5, 64.0, 0.5],
                             true, false, mask, &mut rng);
            assert!(!sel.is_running(stale),
                    "{stale} stops when it cannot continue");
        }
        // Named stop is goal-shaped too, per reason row:
        // (reason, running goal, stops?)
        for (reason, goal, stops) in [
            (MoveStopReason::Sitting, "panic", false),
            (MoveStopReason::Sitting, "fuse", false),
            (MoveStopReason::Sitting, "sleep", false),
            (MoveStopReason::Sitting, "combat", true),
            (MoveStopReason::Sitting, "follow", true),
            (MoveStopReason::Riding, "panic", false),
            (MoveStopReason::Riding, "combat", true),
            // Tag-only leash: follow-owner stops, combat lives.
            (MoveStopReason::Leashed, "follow", true),
            (MoveStopReason::Leashed, "combat", false),
            (MoveStopReason::Leashed, "wander", true),
            // Real holder: leash-follow and combat live.
            (MoveStopReason::LeashedToHolder, "follow", false),
            (MoveStopReason::LeashedToHolder, "combat", false),
            (MoveStopReason::LeashedToHolder, "wander", true),
            (MoveStopReason::LeashedToHolder, "panic", false),
        ] {
            let mut sel = GoalSelector::new();
            let cands = [(5, cand(goal, FLAG_MOVE, true, true)),
                         (6, cand("look_at", FLAG_LOOK, true, true))];
            sel.tick_bedrock(&cands, 700, [0.5, 64.0, 0.5],
                             true, false, 0, &mut rng);
            assert!(sel.is_running(goal), "{} {goal} starts",
                    reason.as_str());
            let stopped = sel.stop_move_named_bedrock(
                reason, 701, [0.5, 64.0, 0.5], true, false, &mut rng);
            assert_eq!(stopped,
                       if stops { vec![goal] } else { Vec::new() },
                       "{} {goal}", reason.as_str());
            assert_eq!(sel.is_running(goal), !stops,
                       "{} {goal}", reason.as_str());
            assert!(sel.is_running("look_at"),
                    "LOOK untouched: {} {goal}", reason.as_str());
            assert_eq!(sel.disabled, FLAG_MOVE,
                       "{} {goal}", reason.as_str());
        }
    }

    #[test]
    fn disabled_mask_adoption_recomputed_each_tick() {
        // The exact entities adoption shape: ONE mask
        // recomputed from live state for the chain goal
        // every tick (never latched, never blanket), fed
        // to tick_bedrock beside Float/LookAt. State flips
        // must stop/resume the chain goal the same tick
        // while the concurrent goals never blink.
        let cand = |name, flags| CandidateGoal::new(
            name, flags, true, true, true);
        let mut rng = Rng::new(15);
        let mut sel = GoalSelector::new();
        // (leashed, holder, sitting, riding, chain goal)
        let mut tick = |sel: &mut GoalSelector, now: u64,
                        state: (bool, bool, bool, bool),
                        goal: &'static str| {
            let mask = disabled_mask_bedrock(
                state.0, state.1, state.2, state.3, goal);
            let cands = [(1, cand("float", FLAG_JUMP)),
                         (5, cand(goal, FLAG_MOVE)),
                         (6, cand("look_at", FLAG_LOOK))];
            sel.tick_bedrock(&cands, now, [0.5, 64.0, 0.5],
                             true, false, mask, &mut rng);
            mask
        };
        // Held follow runs; sitting on top of the holder
        // masks it same tick (stricter column), Float and
        // LookAt survive; standing resumes it next tick.
        assert_eq!(tick(&mut sel, 800, (true, true, false, false),
                        "follow"), 0);
        assert!(sel.is_running("follow"));
        assert_eq!(tick(&mut sel, 801, (true, true, true, false),
                        "follow"), FLAG_MOVE);
        assert!(!sel.is_running("follow"),
                "sitting held follow masked");
        assert!(sel.is_running("float"));
        assert!(sel.is_running("look_at"));
        assert_eq!(tick(&mut sel, 802, (true, true, false, false),
                        "follow"), 0);
        assert!(sel.is_running("follow"), "mask cleared, resumes");
        // Ridden wander masks; unridden resumes. Tag-only
        // leash: combat (chain goal) runs, but the next
        // tick's wander chain goal is masked -- the mask
        // follows the goal, it is not a mob-wide latch.
        assert_eq!(tick(&mut sel, 803, (false, false, false, true),
                        "wander"), FLAG_MOVE);
        assert!(!sel.is_running("wander"), "ridden wander masked");
        assert_eq!(tick(&mut sel, 804, (false, false, false, false),
                        "wander"), 0);
        assert!(sel.is_running("wander"));
        assert_eq!(tick(&mut sel, 805, (true, false, false, false),
                        "combat"), 0);
        assert!(sel.is_running("combat"),
                "tag-only leashed combat exempt");
        assert_eq!(tick(&mut sel, 806, (true, false, false, false),
                        "wander"), FLAG_MOVE);
        assert!(!sel.is_running("wander"),
                "same state masks wander chain goal");
        assert!(sel.is_running("float"));
        assert!(sel.is_running("look_at"));
    }

    #[test]
    fn candidate_literal_stray_flag_bits_masked_no_churn() {
        // Public fields: a struct literal bypasses
        // `CandidateGoal::new`'s FLAG_ALL masking. The
        // Goal::flags read-back + masked sync compare must
        // make it arbitrate exactly like the ::new shape:
        // MOVE lock only, no spurious stop on re-sync, and
        // the disabled mask still stops it.
        let stray = CandidateGoal {
            name: "wander", flags: FLAG_MOVE | 0xF0,
            interruptable: true, can_use: true,
            can_continue: true,
        };
        assert_eq!(stray.flags(), FLAG_MOVE);
        let mut rng = Rng::new(16);
        let mut sel = GoalSelector::new();
        let cands = [(5, stray)];
        let ev = sel.tick_bedrock(&cands, 900, [0.5, 64.0, 0.5],
                                  true, false, 0, &mut rng);
        assert_eq!(ev, vec![GoalEvent::Started("wander")]);
        assert_eq!(sel.locked_flags(),
                   [Some("wander"), None, None, None]);
        // Identical re-sync: no stop/start churn.
        let ev = sel.tick_bedrock(&cands, 901, [0.5, 64.0, 0.5],
                                  true, false, 0, &mut rng);
        assert!(ev.is_empty(), "re-sync churn: {ev:?}");
        assert!(sel.is_running("wander"));
        // Sitting mask stops it the same tick.
        let mask = disabled_mask_bedrock(
            false, false, true, false, "wander");
        let ev = sel.tick_bedrock(&cands, 902, [0.5, 64.0, 0.5],
                                  true, false, mask, &mut rng);
        assert_eq!(ev, vec![GoalEvent::Stopped("wander")]);
        assert!(!sel.is_running("wander"));
        // Stray-only literal reads back no flags at all.
        let stray_only = CandidateGoal { flags: 0xF0, ..stray };
        assert_eq!(stray_only.flags(), 0);
    }

    #[test]
    fn public_field_bypasses_cannot_panic_or_hold_forever() {
        // SensorClock: zeroing the public interval after
        // construction must not divide by zero in due().
        let mut clock = SensorClock::bedrock(0);
        clock.interval = 0;
        assert!(clock.due(0));
        assert_eq!(clock.interval, 1);
        assert!(clock.due(1));
        assert!(!clock.due(1), "phase kept after re-clamp");

        // TargetState: invalid follow range clears even
        // unobserved, must_see off (was held forever);
        // a sane range still holds unobserved.
        for range in [f64::NAN, f64::INFINITY, 0.0, -16.0] {
            let mut st = TargetState::new(false, 60);
            st.acquire(EntityRef::mob(7), Vec3::new(3.0, 64.0, 0.0), 10);
            assert!(!st.tick(11, Vec3::ZERO, range, None),
                    "range {range} held unobserved target");
            assert!(st.target.is_none(), "range {range}");
            assert!(st.last_known_pos.is_none(), "range {range}");
        }
        let mut st = TargetState::new(false, 60);
        st.acquire(EntityRef::mob(7), Vec3::new(3.0, 64.0, 0.0), 10);
        assert!(st.tick(10_000, Vec3::ZERO, 16.0, None),
                "sane range + must_see off still holds");

        // Navigation speed guard is in set_path itself:
        // the live set_path_nodes install (and a direct
        // set_path) cannot store NaN/zero/negative.
        let nodes = vec![BlockPos::new(0, 64, 0),
                         BlockPos::new(4, 64, 0)];
        for speed in [f64::NAN, f64::INFINITY, 0.0, -1.5] {
            let mut nav = Navigation::default();
            nav.set_path_nodes(nodes.clone(), speed, 10);
            assert_eq!(nav.speed_modifier, 1.0, "speed {speed}");
            assert!(!nav.is_done(), "speed {speed}");
        }
        let mut nav = Navigation::default();
        nav.set_path_nodes(nodes, 1.5, 10);
        assert_eq!(nav.speed_modifier, 1.5, "sane speed kept");

        // LookControl: NaN pitch limit holds +-90
        // instead of panicking in clamp; pitch still
        // turns toward the target below.
        let mut look = LookControl::default();
        look.set_look_at_array([0.0, -34.4, 0.0]);
        let (yaw, pitch) = look.tick_bedrock(
            [0.0, 65.6, 0.0], 0.0, 0.0, 30.0, 15.0, f64::NAN);
        assert!(yaw.is_finite() && pitch.is_finite());
        assert_eq!(pitch, 15.0, "one pitch step toward below");

        // Schedule: out-of-day entry starts normalise
        // into the day like day_time (26000 == 2000,
        // -22000 == 2000); in-day entries unchanged.
        let sched = Schedule {
            default: Activity::Rest,
            entries: vec![(26000, Activity::Work),
                          (9000, Activity::Meet)],
        };
        assert_eq!(sched.activity_at(100), Activity::Rest);
        assert_eq!(sched.activity_at(2000), Activity::Work);
        assert_eq!(sched.activity_at(9000), Activity::Meet);
        let sched = Schedule {
            default: Activity::Rest,
            entries: vec![(-22000, Activity::Work)],
        };
        assert_eq!(sched.activity_at(100), Activity::Rest);
        assert_eq!(sched.activity_at(2000), Activity::Work);

        // Path::advance saturates at a hand-built
        // usize::MAX index instead of overflowing.
        let mut path = Path {
            nodes: vec![BlockPos::new(0, 64, 0)],
            index: usize::MAX, partial: false, cost: 0.0,
        };
        path.advance();
        assert_eq!(path.index, usize::MAX);
        assert!(path.is_done());
    }

    #[test]
    fn navigation_tick_invalid_pos_width_speed_hold() {
        // Non-finite position: hold the waypoint, keep a
        // true stuck verdict, and do not anchor the stuck
        // window on NaN (was: anchor poisoned, every
        // later window read "moved", stuck suppressed).
        let nodes = vec![BlockPos::new(0, 64, 0),
                         BlockPos::new(20, 64, 0)];
        let mut nav = Navigation::default();
        nav.set_path_nodes(nodes.clone(), 1.0, 0);
        assert_eq!(nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 1),
                   Some([20.5, 64.0, 0.5]));
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6,
                         1 + BEDROCK_NAV_STUCK_WINDOW_TICKS);
        assert!(nav.is_stuck());
        for bad in [[f64::NAN, 64.0, 0.5],
                    [0.5, f64::INFINITY, 0.5],
                    [0.5, 64.0, f64::NEG_INFINITY]] {
            assert_eq!(nav.tick_bedrock(bad, 0.6, 201),
                       Some([20.5, 64.0, 0.5]),
                       "bad pos {bad:?} must hold waypoint");
            assert!(nav.is_stuck(), "bad pos {bad:?}");
            assert_eq!(nav.path_index(), Some(1));
            assert_eq!(nav.target_pos,
                       Some(BlockPos::new(20, 64, 0)));
        }
        // Anchor is still the finite one from tick 101:
        // the next finite tick re-judges and stays stuck,
        // then real movement clears it as before.
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 202);
        assert!(nav.is_stuck());
        nav.tick_bedrock([5.5, 64.0, 0.5], 0.6, 302);
        assert!(!nav.is_stuck());
        // A bad position before any anchor does not start
        // the stuck window either: anchoring happens on
        // the first FINITE tick (50), so the verdict
        // lands at 150, not 101.
        let mut nav = Navigation::default();
        nav.set_path_nodes(nodes.clone(), 1.0, 0);
        assert_eq!(nav.tick_bedrock([f64::NAN, 64.0, 0.5],
                                    0.6, 1),
                   Some([0.5, 64.0, 0.5]));
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 50);
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 149);
        assert!(!nav.is_stuck());
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 150);
        assert!(nav.is_stuck());
        // Huge finite width: reach clamps at 16 * 0.75 =
        // 12, so a node 19.5 away is not "reached" (was:
        // the whole path consumed in one tick). A node
        // inside the clamped reach still advances, and
        // sane/non-finite widths are unchanged.
        let mut nav = Navigation::default();
        nav.set_path_nodes(
            vec![BlockPos::new(20, 64, 0),
                 BlockPos::new(40, 64, 0)], 1.0, 0);
        assert_eq!(nav.tick_bedrock([0.5, 64.0, 0.5], 1.0e9, 1),
                   Some([20.5, 64.0, 0.5]));
        assert_eq!(nav.path_index(), Some(0));
        assert_eq!(nav.tick_bedrock([10.5, 64.0, 0.5], 1.0e9, 2),
                   Some([40.5, 64.0, 0.5]));
        for width in [f32::NAN, f32::INFINITY, -2.0] {
            let mut nav = Navigation::default();
            nav.set_path_nodes(nodes.clone(), 1.0, 0);
            assert_eq!(nav.tick_bedrock([1.1, 64.0, 0.5],
                                        width, 1),
                       Some([0.5, 64.0, 0.5]),
                       "width {width} reads as reach floor");
        }
        // Public speed_modifier poke: the live tick
        // re-applies set_path's guard; sane speed kept.
        for speed in [f64::NAN, f64::INFINITY, 0.0, -1.5] {
            let mut nav = Navigation::default();
            nav.set_path_nodes(nodes.clone(), 1.5, 0);
            nav.speed_modifier = speed;
            nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 1);
            assert_eq!(nav.speed_modifier, 1.0,
                       "poked speed {speed}");
        }
        let mut nav = Navigation::default();
        nav.set_path_nodes(nodes, 1.5, 0);
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 1);
        assert_eq!(nav.speed_modifier, 1.5);
    }

    #[test]
    fn find_path_extreme_goal_and_huge_max_fall_bounded() {
        // Heuristic i64 diffs: opposite-extreme goal
        // must not overflow; max_fall clamp: a huge
        // public value must not hang the resolve scan.
        // Flat walkable world, tiny budget: a partial
        // path (or None) either way, but it returns.
        struct Flat;
        impl PathWorld for Flat {
            fn path_type(&self, pos: BlockPos) -> PathType {
                // Walkable feet, open headroom.
                if pos.y <= 64 { PathType::Walkable }
                else { PathType::Open }
            }
        }
        let mut profile = PathProfile::default();
        profile.max_fall = i32::MAX;
        let path = find_path(
            &Flat, &profile,
            BlockPos::new(i32::MIN + 8, 64, 0),
            BlockPos::new(i32::MAX - 8, 64, 0),
            16);
        if let Some(path) = path {
            assert!(path.partial, "extreme goal is partial");
            assert!(!path.nodes.is_empty());
        }
        // Huge max_fall with nowhere to step: the
        // resolve drop scan is clamped, so this returns
        // None instead of scanning i32::MAX levels.
        struct Pillar;
        impl PathWorld for Pillar {
            fn path_type(&self, pos: BlockPos) -> PathType {
                if pos.y > 64 { PathType::Open }
                else if pos.x == 0 && pos.z == 0 {
                    PathType::Walkable
                } else { PathType::Blocked }
            }
        }
        let mut profile = PathProfile::default();
        profile.max_fall = i32::MAX;
        assert!(find_path(
            &Pillar, &profile,
            BlockPos::new(0, 64, 0), BlockPos::new(3, 64, 0),
            4096).is_none());
        // Sane profile/goal still paths exactly.
        let profile = PathProfile::default();
        let path = find_path(
            &Flat, &profile,
            BlockPos::new(0, 64, 0), BlockPos::new(3, 64, 0),
            4096).expect("flat sane path");
        assert!(!path.partial);
        assert_eq!(path.end(), Some(BlockPos::new(3, 64, 0)));
    }

    #[test]
    fn remove_all_clears_candidate_registry_no_clobber() {
        // A synced candidate removed by hand must leave
        // the registry too (the stale-name bug `clear`
        // already fixed): otherwise a stateful goal
        // re-added under the same name is clobbered by
        // the next candidate sync instead of protected.
        let mut rng = Rng::new(17);
        let mut sel = GoalSelector::new();
        let cands = [(5, cand("wander", FLAG_MOVE, true))];
        sel.tick_bedrock(&cands, 1000, [0.5, 64.0, 0.5],
                         true, false, 0, &mut rng);
        assert!(sel.is_running("wander"));
        assert_eq!(
            sel.remove_all(|g| g.name() == "wander",
                           &mut cx(&mut rng)),
            1);
        assert!(!sel.has("wander"));
        // Stateful re-add under the freed name, started.
        sel.add(5, cand("wander", FLAG_MOVE, true));
        tick_sel(&mut sel, &mut rng);
        assert!(sel.is_running("wander"));
        // A same-name candidate with different flags and
        // a false verdict must be ignored, not swapped
        // in (the swap would stop the running goal on
        // the flag change and never restart it).
        let clobber = [(5, cand("wander", FLAG_LOOK, false))];
        sel.tick_bedrock(&clobber, 1001, [0.5, 64.0, 0.5],
                         true, false, 0, &mut rng);
        assert!(sel.is_running("wander"),
                "stateful goal clobbered by stale registry");
        assert_eq!(sel.locked_flags(),
                   [Some("wander"), None, None, None]);
        // Removing a never-synced goal does not block a
        // later candidate of that name from syncing.
        assert_eq!(
            sel.remove_all(|g| g.name() == "wander",
                           &mut cx(&mut rng)),
            1);
        sel.tick_bedrock(&cands, 1002, [0.5, 64.0, 0.5],
                         true, false, 0, &mut rng);
        assert!(sel.is_running("wander"),
                "candidate syncs again after removal");
    }

    #[test]
    fn rng_zero_state_recovers_like_new_zero() {
        // Public tuple field: `Rng(0)` bypasses `new`'s
        // `seed | 1`, and xorshift never leaves zero --
        // every draw was 0 (identical stroll/sink/goal
        // rolls forever). It now re-seeds to 1, so the
        // sequence is exactly `Rng::new(0)`'s.
        let mut zero = Rng(0);
        let mut seeded = Rng::new(0);
        for _ in 0..8 {
            let draw = zero.next_u64();
            assert_ne!(draw, 0);
            assert_eq!(draw, seeded.next_u64());
        }
        // Zeroing mid-stream recovers the same way, and
        // the derived draws are in range, not stuck.
        zero.0 = 0;
        assert!((0..10).contains(&zero.next_int(10)));
        zero.0 = 0;
        let f = zero.next_f64();
        assert!((0.0..1.0).contains(&f) && f > 0.0);
        // Sane seeds are bit-identical to before.
        let mut a = Rng::new(42);
        let mut b = Rng(43); // 42 | 1, new's own state
        assert_eq!(a.next_u64(), b.next_u64());
    }

    #[test]
    fn target_state_nonfinite_positions_hold_not_poison() {
        let who = EntityRef::player(9);
        let home = Vec3::new(0.0, 64.0, 0.0);
        let known = Vec3::new(5.0, 64.0, 0.0);
        for bad in [Vec3::new(f64::NAN, 64.0, 0.0),
                    Vec3::new(5.0, f64::INFINITY, 0.0),
                    Vec3::new(5.0, 64.0, f64::NEG_INFINITY)] {
            // acquire: target kept, no NaN chase point.
            let mut st = TargetState::new(true, 60);
            st.acquire(who, bad, 100);
            assert_eq!(st.target, Some(who), "bad {bad:?}");
            assert_eq!(st.last_known_pos, None, "bad {bad:?}");
            assert_eq!(st.chase_pos(None), None, "bad {bad:?}");
            // A finite visible sighting fills it in.
            let seen = Sensed::new(who, "minecraft:player", known);
            assert!(st.tick(110, home, 32.0, Some(&seen)),
                    "bad {bad:?}");
            assert_eq!(st.last_known_pos, Some(known));
            assert_eq!(st.last_seen_tick, 110);

            // Visible non-finite snapshot: no clock
            // refresh, no last-known overwrite, and the
            // unseen window (from the 100 acquire) still
            // expires the target.
            let mut st = TargetState::new(true, 60);
            st.acquire(who, known, 100);
            let seen = Sensed::new(who, "minecraft:player", bad);
            assert!(st.tick(150, home, 32.0, Some(&seen)),
                    "bad {bad:?}");
            assert_eq!(st.last_seen_tick, 100, "bad {bad:?}");
            assert_eq!(st.last_known_pos, Some(known),
                       "bad {bad:?}");
            assert_eq!(st.chase_pos(Some(&seen)), Some(known),
                       "bad {bad:?}");
            assert!(!st.tick(161, home, 32.0, Some(&seen)),
                    "bad {bad:?} held past unseen window");
            assert_eq!(st.target, None);

            // Non-finite mob position, finite visible
            // target: same hold, no refresh.
            let mut st = TargetState::new(true, 60);
            st.acquire(who, known, 100);
            let seen = Sensed::new(who, "minecraft:player",
                                   Vec3::new(6.0, 64.0, 0.0));
            assert!(st.tick(150, bad, 32.0, Some(&seen)),
                    "bad self {bad:?}");
            assert_eq!(st.last_seen_tick, 100);
            assert_eq!(st.last_known_pos, Some(known));
            assert!(!st.tick(161, bad, 32.0, Some(&seen)),
                    "bad self {bad:?} held past window");
        }
        // Public-field poke: non-finite last-known is
        // dropped on tick and never chased.
        let mut st = TargetState::new(true, 60);
        st.acquire(who, known, 100);
        st.last_known_pos = Some(Vec3::new(f64::NAN, 0.0, 0.0));
        assert_eq!(st.chase_pos(None), None);
        assert!(st.tick(110, home, 32.0, None));
        assert_eq!(st.last_known_pos, None);
        // Observed dead still clears at once, even with
        // a non-finite position.
        let mut dead = Sensed::new(
            who, "minecraft:player",
            Vec3::new(f64::NAN, 64.0, 0.0));
        dead.alive = false;
        assert!(!st.tick(111, home, 32.0, Some(&dead)));
        assert_eq!(st.target, None);
        // Sane path unchanged: visible refresh + range.
        let mut st = TargetState::new(true, 60);
        st.acquire(who, known, 100);
        let seen = Sensed::new(who, "minecraft:player",
                               Vec3::new(6.0, 64.0, 0.0));
        assert!(st.tick(150, home, 32.0, Some(&seen)));
        assert_eq!(st.last_seen_tick, 150);
        assert_eq!(st.last_known_pos,
                   Some(Vec3::new(6.0, 64.0, 0.0)));
        let far = Sensed::new(who, "minecraft:player",
                              Vec3::new(100.0, 64.0, 0.0));
        assert!(!st.tick(151, home, 32.0, Some(&far)));
    }

    #[test]
    fn stateful_goal_flag_change_rearbitrates_locks() {
        // A stateful Goal whose flags() mutates between
        // ticks (candidates already stop on a flag change
        // in sync_candidates): it must not keep the stale
        // locks nor run its new flags unlocked.
        #[derive(Debug)]
        struct Shifting(Arc<Mutex<u8>>);
        impl Goal for Shifting {
            fn name(&self) -> &'static str { "shifting" }
            fn flags(&self) -> u8 { *self.0.lock().unwrap() }
            fn can_use(&mut self, _cx: &mut GoalCx) -> bool { true }
            fn interruptable(&self) -> bool { false }
        }
        let flags = Arc::new(Mutex::new(FLAG_MOVE | 0x80));
        let mut rng = Rng::new(17);
        let mut sel = GoalSelector::new();
        sel.add(5, Shifting(flags.clone()));
        // Stray bit masked for any Goal impl: MOVE lock
        // only, and an unchanged re-tick has no churn.
        let ev = sel.tick_bedrock(&[], 100, [0.0; 3],
                                  true, false, 0, &mut rng);
        assert_eq!(ev, vec![GoalEvent::Started("shifting")]);
        assert_eq!(sel.locked_flags(),
                   [Some("shifting"), None, None, None]);
        let ev = sel.tick_bedrock(&[], 101, [0.0; 3],
                                  true, false, 0, &mut rng);
        assert!(ev.is_empty(), "unchanged churn: {ev:?}");
        // MOVE -> LOOK: stopped and re-arbitrated under
        // LOOK the same tick; the stale MOVE lock is gone.
        *flags.lock().unwrap() = FLAG_LOOK;
        let ev = sel.tick_bedrock(&[], 102, [0.0; 3],
                                  true, false, 0, &mut rng);
        assert_eq!(ev, vec![GoalEvent::Stopped("shifting"),
                            GoalEvent::Started("shifting")]);
        assert_eq!(sel.locked_flags(),
                   [None, Some("shifting"), None, None]);
        // Freed MOVE is takeable; held LOOK is not (the
        // goal is non-interruptable), so no unlocked
        // LOOK runs beside it.
        let cands = [
            (9, CandidateGoal::new("move2", FLAG_MOVE,
                                   true, true, true)),
            (9, CandidateGoal::new("look2", FLAG_LOOK,
                                   true, true, true)),
        ];
        sel.tick_bedrock(&cands, 103, [0.0; 3],
                         true, false, 0, &mut rng);
        assert!(sel.is_running("shifting"));
        assert!(sel.is_running("move2"));
        assert!(!sel.is_running("look2"));
        assert_eq!(sel.locked_flags(),
                   [Some("move2"), Some("shifting"),
                    None, None]);
        // Change back to MOVE under a MOVE mask: stopped
        // for the flag change and not restarted masked.
        *flags.lock().unwrap() = FLAG_MOVE;
        let ev = sel.tick_bedrock(&[], 104, [0.0; 3],
                                  true, false,
                                  FLAG_MOVE | 0x80, &mut rng);
        assert!(ev.contains(&GoalEvent::Stopped("shifting")),
                "{ev:?}");
        assert!(!sel.is_running("shifting"));
        assert_eq!(sel.locked_flags(), [None; FLAG_COUNT]);
        assert_eq!(sel.disabled, FLAG_MOVE);
    }

    #[test]
    fn villager_brain_driver_baby_play_and_age_up_swap() {
        // Fresh baby brain (no schedule installed): Play
        // is reached and named "play", not dropped to
        // "idle" or mislabelled adult "work" at 3000.
        let mut brain = Brain::new();
        assert!(brain.schedule.is_none());
        assert_eq!(brain.tick_villager_bedrock(true, 100),
                   "idle");
        assert_eq!(brain.tick_villager_bedrock(true, 3000),
                   "play");
        assert_eq!(brain.activity, Activity::Play);
        assert_eq!(brain.tick_villager_bedrock(true, 6000),
                   "idle");
        assert_eq!(brain.tick_villager_bedrock(true, 10000),
                   "play");
        assert_eq!(brain.tick_villager_bedrock(true, 12000),
                   "rest");
        // Day wrap both ways, as `activity_at` normalises.
        assert_eq!(
            brain.tick_villager_bedrock(true, 24000 + 3000),
            "play");
        assert_eq!(
            brain.tick_villager_bedrock(true, 3000 - 24000),
            "play");
        // Age-up: the same brain swaps to the adult
        // schedule on the flip tick, no reinstall call
        // from the caller, and the adult table is the
        // sane pre-existing one.
        assert_eq!(brain.tick_villager_bedrock(false, 3000),
                   "work");
        assert_eq!(brain.activity, Activity::Work);
        assert_eq!(brain.tick_villager_bedrock(false, 100),
                   "idle");
        assert_eq!(brain.tick_villager_bedrock(false, 9000),
                   "meet");
        assert_eq!(brain.tick_villager_bedrock(false, 11000),
                   "idle");
        assert_eq!(brain.tick_villager_bedrock(false, 13000),
                   "rest");
        // Entities' current state -- adult schedule lazily
        // installed for a baby -- is repaired on the first
        // driver tick instead of sticking for life.
        let mut brain = Brain::new();
        brain.set_villager_schedule(false);
        assert_eq!(brain.tick_villager_bedrock(true, 3000),
                   "play");
        assert_eq!(brain.activity, Activity::Play);
        // A poked/custom schedule is replaced, and a
        // forced activity does not survive the schedule
        // advance (the driver owns `activity`, as
        // `tick_bedrock` already did).
        brain.schedule = Some(Schedule {
            default: Activity::Fight,
            entries: vec![(0, Activity::Fight)],
        });
        brain.activity = Activity::Panic;
        assert_eq!(brain.tick_villager_bedrock(true, 3000),
                   "play");
        assert_eq!(brain.activity, Activity::Play);
        // An already-correct schedule is left untouched:
        // same entries allocation across ticks (no
        // per-tick reinstall/allocation).
        let ptr = brain.schedule.as_ref().unwrap()
            .entries.as_ptr();
        assert_eq!(brain.tick_villager_bedrock(true, 4000),
                   "play");
        assert_eq!(brain.schedule.as_ref().unwrap()
                       .entries.as_ptr(), ptr);
        // Expiry runs exactly once per driver call: a
        // ttl-1 memory survives one call and is gone
        // after the second (a double `tick_bedrock`
        // delegation would kill it on the first).
        brain.set_with_expiry(MemoryKind::IsPanicking,
                              MemoryValue::Unit, 1);
        brain.tick_villager_bedrock(true, 4000);
        assert!(brain.has(MemoryKind::IsPanicking));
        brain.tick_villager_bedrock(true, 4000);
        assert!(!brain.has(MemoryKind::IsPanicking));
    }

    #[test]
    fn look_turn_nonfinite_recovers_and_undefined_holds() {
        // turn_toward: a non-finite current recovers to 0
        // and turns from there instead of holding the
        // poison (entities stores the result as yaw, so
        // held NaN re-poisoned every later turn); a
        // non-finite target/step holds the recovered 0,
        // and finite holds are unchanged.
        assert_eq!(turn_toward(f64::NAN, 90.0, 30.0), 30.0);
        assert_eq!(turn_toward(f64::INFINITY, -90.0, 30.0),
                   -30.0);
        assert_eq!(turn_toward(f64::NEG_INFINITY, 180.0, 30.0),
                   30.0);
        assert_eq!(turn_toward(f64::NAN, f64::NAN, 30.0), 0.0);
        assert_eq!(turn_toward(f64::NAN, 90.0, f64::NAN), 0.0);
        assert_eq!(turn_toward(10.0, f64::INFINITY, 30.0), 10.0);
        assert_eq!(turn_toward(10.0, 90.0, f64::NAN), 10.0);
        // Opposite-extreme finite angles: the raw
        // difference overflows to inf and wrapped to NaN.
        assert!(turn_toward(-1.0e308, 1.0e308, 30.0).is_finite());
        assert!(turn_toward(1.0e308, -1.0e308, 30.0).is_finite());

        // LookControl inactive: non-finite angles recover
        // to 0 instead of returning NaN for entities to
        // store; finite angles still pass through
        // normalised, exactly as before.
        let mut look = LookControl::default();
        assert_eq!(look.tick_bedrock_idle(
                       [0.0, 65.6, 0.0], f64::NAN, f64::INFINITY),
                   (0.0, 0.0));
        assert_eq!(look.tick_bedrock_idle(
                       [0.0, 65.6, 0.0], -10.0, -5.0),
                   (350.0, -5.0));

        // Active recovery: NaN head yaw/pitch turn from 0
        // toward the target at the idle cap, and the next
        // tick keeps turning from the recovered angle.
        look.set_look_at_array([0.0, 65.6, -10.0]); // want 180
        let (yaw, pitch) = look.tick_bedrock_idle(
            [0.0, 65.6, 0.0], f64::NAN, f64::NAN);
        assert_eq!((yaw, pitch), (30.0, 0.0));
        let (yaw, _) = look.tick_bedrock_idle(
            [0.0, 65.6, 0.0], yaw, pitch);
        assert_eq!(yaw, 60.0);
        // Non-finite eye with non-finite angles holds the
        // recovered angles, not NaN.
        look.set_look_at_array([0.0, 65.6, -10.0]);
        assert_eq!(look.tick_bedrock_idle(
                       [f64::NAN, 65.6, 0.0],
                       f64::INFINITY, f64::NAN),
                   (0.0, 0.0));

        // Undefined yaw holds: a target directly below or
        // above has no yaw (atan2(0, 0) invented due
        // south), but pitch still chases the vertical to
        // the caller clamp.
        look.set_look_at_array([0.0, -34.4, 0.0]); // below
        assert_eq!(look.tick_bedrock_idle(
                       [0.0, 65.6, 0.0], 123.0, 55.0),
                   (123.0, 60.0));
        look.set_look_at_array([-0.0, 165.6, -0.0]); // above
        assert_eq!(look.tick_bedrock_idle(
                       [0.0, 65.6, 0.0], 123.0, -55.0),
                   (123.0, -60.0));
        // A target at the eye itself has no pitch either:
        // hold both angles (clamp still applies) instead
        // of decaying pitch toward an invented level.
        look.set_look_at_array([0.0, 65.6, 0.0]);
        assert_eq!(look.tick_bedrock_idle(
                       [0.0, 65.6, 0.0], 123.0, 30.0),
                   (123.0, 30.0));
        look.set_look_at_array([0.0, 65.6, 0.0]);
        assert_eq!(look.tick_bedrock_idle(
                       [0.0, 65.6, 0.0], 123.0, 80.0),
                   (123.0, 60.0));
        // A real horizontal offset turns exactly as
        // before (want yaw 90, idle cap 30).
        look.set_look_at_array([-10.0, 65.6, 0.0]);
        assert_eq!(look.tick_bedrock_idle(
                       [0.0, 65.6, 0.0], 0.0, 0.0),
                   (30.0, 0.0));
    }

    #[test]
    fn wanted_item_sensor_returns_nearest_pos_and_erases() {
        // Nearest wanted+seen wins over a nearer unwanted
        // item, and the position comes back with the
        // entity (the piglin walk target the typed memory
        // alone cannot carry); the memory holds the same
        // entity.
        let mut brain = Brain::new();
        let at = Vec3::new(0.0, 64.0, 0.0);
        let near_unwanted = (EntityRef::mob(1),
                             Vec3::new(1.0, 64.0, 0.0), false);
        let far_wanted = (EntityRef::mob(2),
                          Vec3::new(10.0, 64.0, 0.0), true);
        let near_wanted = (EntityRef::mob(3),
                           Vec3::new(4.0, 65.0, 0.0), true);
        assert_eq!(
            sense_nearest_wanted_item(
                &mut brain, at,
                &[near_unwanted, far_wanted, near_wanted]),
            Some((EntityRef::mob(3),
                  Vec3::new(4.0, 65.0, 0.0))));
        assert_eq!(
            brain.get_entity(
                MemoryKind::NearestVisibleWantedItem),
            Some(EntityRef::mob(3)));
        // Range boundary is inclusive at exactly 32 and
        // exclusive beyond it; losing the item erases the
        // memory instead of leaving a stale target.
        let edge = (EntityRef::mob(4),
                    Vec3::new(BEDROCK_WANTED_ITEM_RANGE,
                              64.0, 0.0), true);
        assert_eq!(
            sense_nearest_wanted_item(&mut brain, at, &[edge]),
            Some((EntityRef::mob(4), edge.1)));
        let beyond = (EntityRef::mob(5),
                      Vec3::new(BEDROCK_WANTED_ITEM_RANGE + 0.5,
                                64.0, 0.0), true);
        assert_eq!(
            sense_nearest_wanted_item(&mut brain, at, &[beyond]),
            None);
        assert!(!brain.has(
            MemoryKind::NearestVisibleWantedItem));
        // Non-finite positions sense nothing (and erase),
        // never a garbage stored target.
        brain.set(MemoryKind::NearestVisibleWantedItem,
                  MemoryValue::Entity(EntityRef::mob(9)));
        let nan_item = (EntityRef::mob(6),
                        Vec3::new(f64::NAN, 64.0, 0.0), true);
        assert_eq!(
            sense_nearest_wanted_item(&mut brain, at, &[nan_item]),
            None);
        assert!(!brain.has(
            MemoryKind::NearestVisibleWantedItem));
        assert_eq!(
            sense_nearest_wanted_item(
                &mut brain, Vec3::new(f64::INFINITY, 64.0, 0.0),
                &[near_wanted]),
            None);
        // Equal distances: deterministic by runtime id
        // then is_player, independent of input order
        // (min_by alone returned the last equal element).
        let a = (EntityRef::mob(7),
                 Vec3::new(3.0, 64.0, 4.0), true);
        let b = (EntityRef::mob(8),
                 Vec3::new(-3.0, 64.0, -4.0), true);
        assert_eq!(
            sense_nearest_wanted_item(&mut brain, at, &[a, b]),
            Some((a.0, a.1)));
        assert_eq!(
            sense_nearest_wanted_item(&mut brain, at, &[b, a]),
            Some((a.0, a.1)));
        let p = (EntityRef::player(7),
                 Vec3::new(-3.0, 64.0, -4.0), true);
        assert_eq!(
            sense_nearest_wanted_item(&mut brain, at, &[p, a]),
            Some((a.0, a.1)));
        assert_eq!(
            sense_nearest_wanted_item(&mut brain, at, &[a, p]),
            Some((a.0, a.1)));
    }

    #[test]
    fn nearest_attackable_invalid_range_and_tie_break() {
        let at = Vec3::new(0.0, 64.0, 0.0);
        // Co-located candidate: a sane range acquires
        // it, an invalid one must not (the collapsed
        // zero detection range passed `0 <= 0`).
        let here = Sensed::new(
            EntityRef::mob(1), "minecraft:zombie", at);
        assert_eq!(
            nearest_attackable(at, 24.0, &[here.clone()], |_| true)
                .map(|c| c.who),
            Some(EntityRef::mob(1)));
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY,
                    f64::NEG_INFINITY] {
            assert!(nearest_attackable(
                at, bad, &[here.clone()], |_| true).is_none(),
                "follow_range {bad} acquired a target");
        }
        // Nearest valid+seen wins; dead, unseen and
        // unwanted nearer candidates are skipped, and
        // a non-finite position never passes.
        let mut dead = Sensed::new(
            EntityRef::mob(2), "minecraft:zombie",
            Vec3::new(1.0, 64.0, 0.0));
        dead.alive = false;
        let mut unseen = Sensed::new(
            EntityRef::mob(3), "minecraft:zombie",
            Vec3::new(2.0, 64.0, 0.0));
        unseen.visible = false;
        let nan = Sensed::new(
            EntityRef::mob(4), "minecraft:zombie",
            Vec3::new(f64::NAN, 64.0, 0.0));
        let far = Sensed::new(
            EntityRef::mob(5), "minecraft:zombie",
            Vec3::new(10.0, 64.0, 0.0));
        let cands = [dead, unseen, nan, far];
        assert_eq!(
            nearest_attackable(at, 24.0, &cands, |_| true)
                .map(|c| c.who),
            Some(EntityRef::mob(5)));
        assert!(nearest_attackable(
            at, 24.0, &cands, |c| c.who.runtime_id != 5).is_none());
        // Equal distance: runtime id, then is_player,
        // independent of input order (a mob/player id
        // collision resolved by slice order before).
        let mob = Sensed::new(
            EntityRef::mob(7), "minecraft:zombie",
            Vec3::new(3.0, 64.0, 4.0));
        let player = Sensed::new(
            EntityRef::player(7), "minecraft:player",
            Vec3::new(-3.0, 64.0, -4.0));
        for pair in [[mob.clone(), player.clone()],
                     [player, mob]] {
            assert_eq!(
                nearest_attackable(at, 24.0, &pair, |_| true)
                    .map(|c| c.who),
                Some(EntityRef::mob(7)));
        }
    }
    #[test]
    fn walk_target_invalid_inputs_and_sink_nan_hold() {
        // Sane target is bit-identical; invalid speed /
        // close normalise at construction.
        let sane = WalkTarget::new(BlockPos::new(0, 64, 0), 0.5, 1);
        assert_eq!((sane.speed, sane.close), (0.5, 1));
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let w = WalkTarget::new(BlockPos::new(0, 64, 0), bad, -3);
            assert_eq!((w.speed, w.close), (1.0, 0), "speed {bad}");
        }
        // Standing on the target is reached even with a
        // negative close poked through the public
        // fields; one block away is not.
        let mut literal = WalkTarget::new(BlockPos::new(0, 64, 0), 0.5, 0);
        literal.close = -1;
        literal.speed = f64::NAN;
        assert!(literal.reached(Vec3::new(0.4, 64.0, 0.4)));
        assert!(!literal.reached(Vec3::new(1.4, 64.0, 0.4)));
        // A non-finite position is never an arrival,
        // even though NaN floors to the target's own
        // block at the origin.
        for at in [Vec3::new(f64::NAN, 64.0, 0.0),
                   Vec3::new(0.0, f64::INFINITY, 0.0),
                   Vec3::new(0.0, 64.0, f64::NEG_INFINITY)] {
            assert!(!sane.reached(at), "reached at {at:?}");
        }
        // Read-back sanitises a raw memory write that
        // bypassed both constructors.
        let mut brain = Brain::new();
        brain.set(MemoryKind::WalkTarget,
                  MemoryValue::Walk(literal));
        let read = brain.walk_target().unwrap();
        assert_eq!((read.speed, read.close), (1.0, 0));
        // Sink: a NaN tick neither arms a fresh sink
        // nor erases/stops a running one; the next
        // finite tick resumes normally.
        let mut rng = Rng::new(7);
        let mut sink = MoveToTargetSink::default();
        brain.set_walk_target(
            WalkTarget::new(BlockPos::new(0, 64, 0), 0.5, 0));
        assert!(!sink.tick_bedrock(
            &mut brain, false, [f64::NAN, 64.0, 0.0], 0, &mut rng));
        assert!(!sink.running());
        assert!(brain.walk_target().is_some(),
                "NaN tick erased the walk target as arrived");
        assert!(sink.tick_bedrock(
            &mut brain, false, [5.0, 64.0, 0.0], 1, &mut rng));
        assert!(sink.running());
        assert!(!sink.tick_bedrock(
            &mut brain, true, [f64::NAN, 64.0, 0.0], 2, &mut rng));
        assert!(sink.running(),
                "NaN tick stopped a running sink");
        assert!(brain.walk_target().is_some());
        // Finite arrival still stops and erases.
        assert!(!sink.tick_bedrock(
            &mut brain, false, [0.4, 64.0, 0.4], 3, &mut rng));
        assert!(!sink.running());
        assert!(brain.walk_target().is_none());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_sameas_stuck {
    use super::*;

    #[test]
    fn identical_repath_keeps_stuck_window() {
        // Wedged mob, identical route re-issued inside
        // the stuck window (sink repath / entities
        // repath cadence): the anchor/window must carry
        // over with the waypoint index, or every repath
        // re-anchored and `is_stuck` never fired.
        let nodes = vec![BlockPos::new(0, 64, 0),
                         BlockPos::new(8, 64, 0)];
        let mut nav = Navigation::default();
        nav.set_path_nodes(nodes.clone(), 1.0, 0);
        // Anchor at tick 1, wedged at the start cell.
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 1);
        assert!(!nav.is_stuck());
        // Identical repaths at 50 and 90 do not restart
        // the 100-tick window anchored at tick 1.
        nav.set_path_nodes(nodes.clone(), 1.0, 50);
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 50);
        assert!(!nav.is_stuck());
        nav.set_path_nodes(nodes.clone(), 1.0, 90);
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 101);
        assert!(nav.is_stuck(),
                "identical repaths suppressed the stuck verdict");
        // Speed/recompute stamps still update on the
        // identical install.
        nav.set_path_nodes(nodes.clone(), 2.0, 102);
        assert_eq!(nav.speed_modifier, 2.0);
        assert!(!nav.should_recompute(102, false));
        // The verdict itself survives an identical
        // repath until a tick re-judges movement.
        assert!(nav.is_stuck());
        // A different route is a new attempt: verdict
        // and anchor reset, no instant stuck.
        nav.set_path_nodes(vec![BlockPos::new(0, 64, 4),
                                BlockPos::new(8, 64, 4)],
                           1.0, 103);
        assert!(!nav.is_stuck());
        nav.tick_bedrock([0.5, 64.0, 4.5], 0.6, 104);
        nav.tick_bedrock([0.5, 64.0, 4.5], 0.6, 150);
        assert!(!nav.is_stuck(),
                "new route inherited the old stuck window");
        // Moving again inside a preserved window clears
        // the verdict at the window boundary.
        let mut nav = Navigation::default();
        nav.set_path_nodes(nodes.clone(), 1.0, 0);
        nav.tick_bedrock([0.5, 64.0, 0.5], 0.6, 1);
        nav.set_path_nodes(nodes, 1.0, 50);
        nav.tick_bedrock([3.5, 64.0, 0.5], 0.6, 101);
        assert!(!nav.is_stuck(),
                "moved mob still judged stuck from the anchor");
    }

    #[test]
    fn classify_bamboo_and_resin_clump_open() {
        // No-collision growth the live A* priced as
        // walls; the solid block forms stay solid.
        assert_eq!(classify_block("minecraft:bamboo"),
                   PathType::Open);
        assert_eq!(classify_block("minecraft:resin_clump"),
                   PathType::Open);
        assert_eq!(classify_block("minecraft:bamboo_block"),
                   PathType::Blocked);
        assert_eq!(classify_block("minecraft:resin_block"),
                   PathType::Blocked);
        // Feet in bamboo over solid ground is a walkable
        // column, not a wall column.
        assert_eq!(classify_column("minecraft:bamboo",
                                   "minecraft:grass_block"),
                   PathType::Walkable);
        assert_eq!(classify_column("minecraft:air",
                                   "minecraft:bamboo"),
                   PathType::Open);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_f20_snow_layer {
    use super::*;

    #[test]
    fn bedrock_snow_layer_and_bare_legacy_open() {
        // Feet in a snow layer over solid ground is a
        // walkable column (the snowy-plains node), not
        // a wall; the full snow block stays solid.
        assert_eq!(classify_block("minecraft:snow"),
                   PathType::Open);
        assert_eq!(classify_column("minecraft:snow",
                                   "minecraft:grass_block"),
                   PathType::Walkable);
        assert_eq!(classify_block("minecraft:snow_block"),
                   PathType::Blocked);
        assert_eq!(classify_column("minecraft:air",
                                   "minecraft:snow_block"),
                   PathType::Walkable);
        // Bare Bedrock legacy ids + technical blocks.
        for name in ["minecraft:button",
                     "minecraft:pressure_plate",
                     "minecraft:light_block",
                     "minecraft:structure_void"] {
            assert_eq!(classify_block(name), PathType::Open,
                       "{name}");
            assert_eq!(classify_column(name,
                                       "minecraft:stone"),
                       PathType::Walkable, "{name}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_portal_open {
    use super::*;

    #[test]
    fn portal_blocks_open_frame_stays_solid() {
        // No-collision portal planes are crossed, not
        // walls: feet in a nether portal over its
        // obsidian sill is a walkable column.
        for name in ["minecraft:portal",
                     "minecraft:nether_portal",
                     "minecraft:end_portal",
                     "minecraft:end_gateway"] {
            assert_eq!(classify_block(name), PathType::Open,
                       "{name}");
        }
        assert_eq!(classify_column("minecraft:portal",
                                   "minecraft:obsidian"),
                   PathType::Walkable);
        // Air over an end portal/gateway is a drop in,
        // not walkable ground.
        assert_eq!(classify_column("minecraft:air",
                                   "minecraft:end_portal"),
                   PathType::Open);
        assert_eq!(classify_column("minecraft:air",
                                   "minecraft:end_gateway"),
                   PathType::Open);
        // The frame around it stays solid: blocked at
        // feet, walkable ground below.
        assert_eq!(classify_block("minecraft:end_portal_frame"),
                   PathType::Blocked);
        assert_eq!(classify_column("minecraft:air",
                                   "minecraft:end_portal_frame"),
                   PathType::Walkable);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_astar_accel {
    use super::*;
    use std::cell::Cell;

    /// Flat Walkable ground at y=64 that counts the two
    /// world queries `find_path` makes: column types and
    /// (with `avoid_sun`) sky exposure. The type cache
    /// already bounded the first; sky exposure is asked
    /// once per `walkable` pricing, so it exposes any
    /// re-pricing of an already-priced cell.
    struct CountingWorld {
        types: Cell<usize>,
        sky: Cell<usize>,
    }
    impl PathWorld for CountingWorld {
        fn path_type(&self, pos: BlockPos) -> PathType {
            self.types.set(self.types.get() + 1);
            if pos.y == 64 { PathType::Walkable }
            else { PathType::Open }
        }
        fn sky_exposed(&self, _pos: BlockPos) -> bool {
            self.sky.set(self.sky.get() + 1);
            // Counted, but no sun malus: pricing must not
            // distort the route this test pins.
            false
        }
    }

    #[test]
    fn astar_prices_each_cell_once() {
        // Straight 12-step run on flat ground. Every cell
        // the search prices must be priced once: before the
        // walkable/resolve caches, each expansion re-priced
        // its 8 neighbours plus 8 corner-check columns, so
        // sky was asked well over a hundred times here.
        let world = CountingWorld {
            types: Cell::new(0), sky: Cell::new(0) };
        let mut profile = PathProfile::default();
        profile.avoid_sun = true;
        let path = find_path(&world, &profile,
                             BlockPos::new(0, 64, 0),
                             BlockPos::new(12, 64, 0),
                             768).unwrap();
        assert!(!path.partial);
        // Route and cost unchanged by the caches: the
        // straight line at step cost 1 per node.
        assert_eq!(path.nodes.len(), 13);
        assert!(path.nodes.iter().enumerate().all(
            |(i, n)| *n == BlockPos::new(i as i32, 64, 0)),
            "{path:?}");
        assert_eq!(path.cost, 12.0);
        // Distinct priced cells are the columns around
        // the route (x -1..=12, z -1..=1 = 42 cells); one
        // sky query each is the ceiling.
        assert!(world.sky.get() <= 45,
                "sky asked {} times: cells re-priced",
                world.sky.get());
        assert!(world.sky.get() > 0);
    }

    #[test]
    fn fast_map_and_malus_overrides_unchanged() {
        // The fast hasher must keep every key distinct,
        // including negative/extreme coordinates.
        let mut map: FastMap<BlockPos, i32> = FastMap::default();
        let mut keys = Vec::new();
        for x in -40..40 {
            for z in -40..40 {
                let k = BlockPos::new(x, 64, z);
                map.insert(k, x * 100 + z);
                keys.push(k);
            }
        }
        map.insert(BlockPos::new(i32::MIN, -64, i32::MAX), 7);
        assert_eq!(map.len(), keys.len() + 1);
        for k in keys {
            assert_eq!(map.get(&k), Some(&(k.x * 100 + k.z)));
        }
        assert_eq!(
            map.get(&BlockPos::new(i32::MIN, -64, i32::MAX)),
            Some(&7));
        // Empty-override fast path prices exactly as before,
        // and a set override still wins over kind/default.
        let mut profile = PathProfile::default();
        assert_eq!(profile.malus(PathType::Water), 8.0);
        assert_eq!(profile.malus(PathType::Walkable), 0.0);
        assert_eq!(profile.malus(PathType::Lava), -1.0);
        profile.set_malus(PathType::Lava, 0.0);
        assert_eq!(profile.malus(PathType::Lava), 0.0);
        assert_eq!(profile.malus(PathType::Water), 8.0);
        profile.kind = NavKind::Water { breach: false };
        assert_eq!(profile.malus(PathType::Water), 0.0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_goal_accel {
    use super::*;

    fn cand(name: &'static str, flags: u8,
            can_use: bool, can_continue: bool) -> CandidateGoal {
        CandidateGoal::new(name, flags, true, can_use, can_continue)
    }

    fn tick(sel: &mut GoalSelector,
            cands: &[(i32, CandidateGoal)],
            now: u64, rng: &mut Rng) -> Vec<GoalEvent> {
        sel.tick_bedrock(cands, now, [0.5, 64.0, 0.5],
                         true, false, 0, rng)
    }

    #[test]
    fn candidate_refresh_reuses_box_and_stale_sweep_exact() {
        let mut sel = GoalSelector::new();
        let mut rng = Rng::new(7);
        // Both start, priority order (float 1 before
        // wander 5) despite registration order.
        let ev = tick(&mut sel, &[
            (5, cand("wander", FLAG_MOVE, true, true)),
            (1, cand("float", FLAG_JUMP, true, true)),
        ], 1, &mut rng);
        assert_eq!(ev, [GoalEvent::Started("float"),
                        GoalEvent::Started("wander")]);
        let idx = sel.goals.iter()
            .position(|g| g.goal.name() == "wander").unwrap();
        let ptr = &*sel.goals[idx].goal as *const dyn Goal
            as *const ();
        // Fresh verdict + new priority refresh in place:
        // wander stops, float does not churn, and the
        // boxed goal is the same allocation (no per-tick
        // free + re-box).
        let ev = tick(&mut sel, &[
            (9, cand("wander", FLAG_MOVE, false, false)),
            (1, cand("float", FLAG_JUMP, true, true)),
        ], 2, &mut rng);
        assert_eq!(ev, [GoalEvent::Stopped("wander")]);
        assert_eq!(sel.goals[idx].priority, 9);
        assert_eq!(&*sel.goals[idx].goal as *const dyn Goal
                       as *const (), ptr,
                   "candidate box was re-allocated on refresh");
        assert!(sel.is_running("float"));
        // Verdict flips back: same box restarts.
        let ev = tick(&mut sel, &[
            (9, cand("wander", FLAG_MOVE, true, true)),
            (1, cand("float", FLAG_JUMP, true, true)),
        ], 3, &mut rng);
        assert_eq!(ev, [GoalEvent::Started("wander")]);
        assert_eq!(&*sel.goals[idx].goal as *const dyn Goal
                       as *const (), ptr);
        // Stale sweep: wander absent stops exactly once
        // and leaves the registry; the next tick is quiet.
        let ev = tick(&mut sel, &[
            (1, cand("float", FLAG_JUMP, true, true)),
        ], 4, &mut rng);
        assert_eq!(ev, [GoalEvent::Stopped("wander")]);
        assert!(!sel.has("wander"));
        let ev = tick(&mut sel, &[
            (1, cand("float", FLAG_JUMP, true, true)),
        ], 5, &mut rng);
        assert!(ev.is_empty(), "{ev:?}");
        assert!(sel.is_running("float"));
    }

    #[test]
    fn priority_order_stable_stack_and_heap_paths() {
        let mut rng = Rng::new(11);
        // Stack path: lowest priority number wins the
        // flag even registered last; equal priorities
        // keep registration order (first wins).
        let mut sel = GoalSelector::new();
        let ev = tick(&mut sel, &[
            (5, cand("a", FLAG_MOVE, true, true)),
            (5, cand("b", FLAG_MOVE, true, true)),
            (3, cand("c", FLAG_MOVE, true, true)),
        ], 1, &mut rng);
        assert_eq!(ev, [GoalEvent::Started("c")]);
        let mut sel = GoalSelector::new();
        let ev = tick(&mut sel, &[
            (5, cand("a", FLAG_MOVE, true, true)),
            (5, cand("b", FLAG_MOVE, true, true)),
        ], 1, &mut rng);
        assert_eq!(ev, [GoalEvent::Started("a")]);
        // Heap path (>16 goals): same verdict, the
        // priority-1 goal registered last still wins.
        const NAMES: [&str; 20] = [
            "g0", "g1", "g2", "g3", "g4", "g5", "g6", "g7",
            "g8", "g9", "g10", "g11", "g12", "g13", "g14",
            "g15", "g16", "g17", "g18", "g19",
        ];
        let cands: Vec<(i32, CandidateGoal)> = NAMES.iter()
            .enumerate()
            .map(|(i, n)| (if i == 19 { 1 } else { 10 },
                           cand(n, FLAG_MOVE, true, true)))
            .collect();
        let mut sel = GoalSelector::new();
        let ev = tick(&mut sel, &cands, 1, &mut rng);
        assert_eq!(ev, [GoalEvent::Started("g19")]);
        assert!(sel.is_running("g19"));
    }

    #[test]
    fn brain_fast_map_semantics_unchanged() {
        let mut brain = Brain::new();
        brain.set(MemoryKind::Home,
                  MemoryValue::Pos(BlockPos::new(1, 64, 2)));
        brain.set(MemoryKind::Custom("velors:test"),
                  MemoryValue::Bool(true));
        brain.set_with_expiry(
            MemoryKind::NearestHostile,
            MemoryValue::Entity(EntityRef::mob(42)), 0);
        assert_eq!(brain.get_pos(MemoryKind::Home),
                   Some(BlockPos::new(1, 64, 2)));
        assert_eq!(brain.get_bool(
                       MemoryKind::Custom("velors:test")),
                   Some(true));
        assert_eq!(brain.get_entity(MemoryKind::NearestHostile),
                   Some(EntityRef::mob(42)));
        // Sorted read-back regardless of hash order.
        assert_eq!(brain.memory_names(),
                   ["minecraft:home",
                    "minecraft:nearest_hostile",
                    "velors:test"]);
        // Clone keeps every memory (fast hasher clones).
        let cloned = brain.clone();
        assert_eq!(cloned.get_pos(MemoryKind::Home),
                   Some(BlockPos::new(1, 64, 2)));
        // ttl 0 expires on the next brain tick; the
        // never-expiring memories survive it.
        brain.tick_bedrock(1000);
        assert!(!brain.has(MemoryKind::NearestHostile));
        assert!(brain.has(MemoryKind::Home));
        brain.erase(MemoryKind::Custom("velors:test"));
        assert!(!brain.has(MemoryKind::Custom("velors:test")));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_thin_block_columns {
    use super::*;

    /// Corridor on grass (y=63) with one special block at
    /// feet level (x=2, y=64) and air above it, priced
    /// with the same context-free `classify_column` the
    /// entities adapter uses.
    struct Corridor(&'static str);
    impl Corridor {
        fn block(&self, pos: BlockPos) -> &'static str {
            if pos.y == 63 {
                "minecraft:grass_block"
            } else if pos.x == 2 && pos.z == 0 && pos.y == 64 {
                self.0
            } else {
                "minecraft:air"
            }
        }
    }
    impl PathWorld for Corridor {
        fn path_type(&self, pos: BlockPos) -> PathType {
            classify_column(
                self.block(pos),
                self.block(pos.offset_saturating(0, -1, 0)))
        }
    }

    #[test]
    fn thin_block_columns_passable_for_two_tall_mob() {
        // Air over a thin passable block keeps its type
        // (the head-cell pricing), solid/leaves unchanged.
        assert_eq!(classify_column("minecraft:air",
                                    "minecraft:rail"),
                   PathType::Rail);
        assert_eq!(classify_column("minecraft:air",
                                    "minecraft:cocoa"),
                   PathType::Cocoa);
        assert_eq!(classify_column("minecraft:air",
                                    "minecraft:lily_pad"),
                   PathType::DangerTrapdoor);
        assert_eq!(classify_column("minecraft:air",
                                    "minecraft:oak_trapdoor"),
                   PathType::DangerTrapdoor);
        assert_eq!(classify_column("minecraft:air",
                                    "minecraft:oak_fence_gate"),
                   PathType::WalkableDoor);
        assert_eq!(classify_column("minecraft:air",
                                    "minecraft:stone"),
                   PathType::Walkable);
        assert_eq!(classify_column("minecraft:air",
                                    "minecraft:oak_leaves"),
                   PathType::Leaves);
        // Default profile is 1.95 tall (2 cells): before
        // the fix every one of these columns was sealed
        // by its own head cell and the straight route
        // detoured around x=2.
        for special in ["minecraft:rail", "minecraft:cocoa",
                        "minecraft:oak_trapdoor",
                        "minecraft:lily_pad",
                        "minecraft:oak_fence_gate"] {
            let p = find_path(&Corridor(special),
                              &PathProfile::default(),
                              BlockPos::new(0, 64, 0),
                              BlockPos::new(4, 64, 0), 4096)
                .unwrap_or_else(|| panic!("{special}: no path"));
            assert!(!p.partial, "{special}: {p:?}");
            assert_eq!(p.end(), Some(BlockPos::new(4, 64, 0)),
                       "{special}");
            assert!(p.nodes.contains(&BlockPos::new(2, 64, 0)),
                    "{special}: column still sealed: {p:?}");
        }
        // The door guard still applies to a gate: a mob
        // that cannot pass doors routes around the gate
        // column, through neither its feet nor its top.
        let mut no_doors = PathProfile::default();
        no_doors.can_pass_doors = false;
        let p = find_path(&Corridor("minecraft:oak_fence_gate"),
                          &no_doors,
                          BlockPos::new(0, 64, 0),
                          BlockPos::new(4, 64, 0), 4096).unwrap();
        assert!(!p.partial, "{p:?}");
        assert!(p.nodes.iter().all(|n| !(n.x == 2 && n.z == 0)),
                "gate column entered without door pass: {p:?}");
        // A genuinely solid feet block still seals its
        // column at feet level (stepping onto it is a
        // different node, y=65, and stays legal).
        let p = find_path(&Corridor("minecraft:stone"),
                          &PathProfile::default(),
                          BlockPos::new(0, 64, 0),
                          BlockPos::new(4, 64, 0), 4096).unwrap();
        assert!(!p.nodes.contains(&BlockPos::new(2, 64, 0)),
                "solid column entered: {p:?}");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_bars_pane_fence {
    use super::*;

    /// Grass plane (y=63) with one barrier block at feet
    /// level (x=2, y=64, z=0), priced with the same
    /// context-free `classify_column` the entities
    /// adapter uses.
    struct Barrier(&'static str);
    impl Barrier {
        fn block(&self, pos: BlockPos) -> &'static str {
            if pos.y == 63 {
                "minecraft:grass_block"
            } else if pos.x == 2 && pos.z == 0 && pos.y == 64 {
                self.0
            } else {
                "minecraft:air"
            }
        }
    }
    impl PathWorld for Barrier {
        fn path_type(&self, pos: BlockPos) -> PathType {
            classify_column(
                self.block(pos),
                self.block(pos.offset_saturating(0, -1, 0)))
        }
    }

    #[test]
    fn bars_and_panes_price_fence_not_walkable_top() {
        // Vanilla FENCE family: neither stand-in nor
        // stand-on. Before the arm existed the feet
        // priced Blocked but air over them Walkable, so
        // the route stepped onto the barrier top.
        for barrier in ["minecraft:iron_bars",
                        "minecraft:glass_pane",
                        "minecraft:stained_glass_pane"] {
            assert_eq!(classify_block(barrier), PathType::Fence,
                       "{barrier}");
            assert_eq!(classify_column("minecraft:air", barrier),
                       PathType::Fence, "{barrier} top");
            let p = find_path(&Barrier(barrier),
                              &PathProfile::default(),
                              BlockPos::new(0, 64, 0),
                              BlockPos::new(4, 64, 0), 4096)
                .unwrap_or_else(|| panic!("{barrier}: no path"));
            assert!(!p.partial, "{barrier}: {p:?}");
            assert_eq!(p.end(), Some(BlockPos::new(4, 64, 0)),
                       "{barrier}");
            assert!(p.nodes.iter().all(|n| !(n.x == 2 && n.z == 0)),
                    "{barrier}: barrier column entered: {p:?}");
        }
        // Full glass blocks are not panes: still solid
        // ground a mob can stand on.
        assert_eq!(classify_block("minecraft:glass"),
                   PathType::Blocked);
        assert_eq!(classify_column("minecraft:air",
                                    "minecraft:stained_glass"),
                   PathType::Walkable);
    }

    #[test]
    fn nearest_attackable_carried_distance_same_verdict() {
        // Behaviour pin for the carried-distance scan:
        // nearest wins wherever it sits in the slice,
        // equal distances keep the id/is_player order.
        let at = Vec3::new(0.0, 64.0, 0.0);
        let mk = |id: i64, x: f64| Sensed::new(
            EntityRef::mob(id), "minecraft:zombie",
            Vec3::new(x, 64.0, 0.0));
        let cands = [mk(9, 12.0), mk(8, 8.0), mk(7, 5.0),
                     mk(6, -5.0), mk(5, 20.0)];
        // ids 7 (x=5) and 6 (x=-5) tie; lower id wins
        // in either input order.
        assert_eq!(
            nearest_attackable(at, 24.0, &cands, |_| true)
                .map(|c| c.who),
            Some(EntityRef::mob(6)));
        let mut rev = cands.clone();
        rev.reverse();
        assert_eq!(
            nearest_attackable(at, 24.0, &rev, |_| true)
                .map(|c| c.who),
            Some(EntityRef::mob(6)));
        // Out of detection range stays out.
        assert!(nearest_attackable(at, 4.0, &cands, |_| true)
            .is_none());
    }

    /// Flat priced world for the combined-map pins:
    /// feet level Walkable, above Open, below Blocked,
    /// with one optional Blocked cell.
    struct Flat(Option<BlockPos>);
    impl PathWorld for Flat {
        fn path_type(&self, pos: BlockPos) -> PathType {
            if self.0 == Some(pos) {
                PathType::Blocked
            } else if pos.y == 64 {
                PathType::Walkable
            } else if pos.y > 64 {
                PathType::Open
            } else {
                PathType::Blocked
            }
        }
    }

    #[test]
    fn astar_combined_g_parent_map_same_paths() {
        // Behaviour pins for the one-map (g, parent)
        // A*: exact diagonal route/cost (every node on
        // it is relaxed, then re-relaxed cheaper, so a
        // stale parent or g would show), a partial
        // route's parent chain back to the start, and
        // the adjacent-unwalkable-goal edge where the
        // path is the start alone (its parent is
        // itself and must never be followed).
        let world = Flat(None);
        let profile = PathProfile::default();
        let p = find_path(&world, &profile,
                          BlockPos::new(0, 64, 0),
                          BlockPos::new(4, 64, 4), 4096)
            .expect("diagonal path");
        assert!(!p.partial, "{p:?}");
        assert_eq!(p.nodes, vec![
            BlockPos::new(0, 64, 0), BlockPos::new(1, 64, 1),
            BlockPos::new(2, 64, 2), BlockPos::new(3, 64, 3),
            BlockPos::new(4, 64, 4)], "{p:?}");
        assert!((p.cost - 4.0 * std::f32::consts::SQRT_2).abs()
                < 0.001, "cost {}: {p:?}", p.cost);
        // Budget-starved search: partial path still
        // reconstructs to the start through parents.
        let p = find_path(&world, &profile,
                          BlockPos::new(0, 64, 0),
                          BlockPos::new(40, 64, 0), 8)
            .expect("partial path");
        assert!(p.partial, "{p:?}");
        assert_eq!(p.nodes.first(), Some(&BlockPos::new(0, 64, 0)),
                   "{p:?}");
        assert!(p.end().is_some_and(|e| e.x > 0), "{p:?}");
        assert!(p.cost > 0.0, "{p:?}");
        // Goal cell itself unwalkable but adjacent:
        // reached at the start, cost 0, one node.
        let sealed_goal = Flat(Some(BlockPos::new(1, 64, 0)));
        let p = find_path(&sealed_goal, &profile,
                          BlockPos::new(0, 64, 0),
                          BlockPos::new(1, 64, 0), 4096)
            .expect("adjacent unwalkable goal");
        assert!(!p.partial, "{p:?}");
        assert_eq!(p.nodes, vec![BlockPos::new(0, 64, 0)], "{p:?}");
        assert_eq!(p.cost, 0.0, "{p:?}");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_classify_fast_beetroot {
    use super::*;

    /// Farmland plane (y=63) with one crop block at feet
    /// level (x=2, y=64, z=0), priced with the same
    /// context-free `classify_column` the entities
    /// adapter uses.
    struct Field(&'static str);
    impl Field {
        fn block(&self, pos: BlockPos) -> &'static str {
            if pos.y == 63 {
                "minecraft:farmland"
            } else if pos.x == 2 && pos.z == 0 && pos.y == 64 {
                self.0
            } else {
                "minecraft:air"
            }
        }
    }
    impl PathWorld for Field {
        fn path_type(&self, pos: BlockPos) -> PathType {
            classify_column(
                self.block(pos),
                self.block(pos.offset_saturating(0, -1, 0)))
        }
    }

    #[test]
    fn common_solids_blocked_early_arm_same_verdict() {
        // Every name on the early arm keeps the exact
        // verdict the fall-through default gave it:
        // Blocked at feet, Walkable ground from above,
        // prefixed or bare.
        for solid in [
            "stone", "dirt", "grass_block", "gravel", "sand",
            "bedrock", "deepslate", "netherrack", "cobblestone",
            "podzol", "mycelium", "coarse_dirt", "mud", "clay",
            "granite", "diorite", "andesite", "tuff", "calcite",
            "sandstone", "red_sand", "obsidian", "ice",
            "packed_ice", "blue_ice", "snow_block", "moss_block",
            "pale_moss_block", "rooted_dirt", "end_stone",
            "basalt", "blackstone", "soul_sand", "soul_soil",
            "glowstone", "farmland", "dirt_path", "grass_path",
        ] {
            let full = format!("minecraft:{solid}");
            assert_eq!(classify_block(&full), PathType::Blocked,
                       "{full}");
            assert_eq!(classify_block(solid), PathType::Blocked,
                       "{solid}");
            assert_eq!(classify_column("minecraft:air", &full),
                       PathType::Walkable, "{full} top");
        }
        // Near-names the early arm must not swallow:
        // the snow LAYER and short grass stay Open,
        // magma keeps its damage pricing, and the
        // suffix families keep theirs.
        assert_eq!(classify_block("minecraft:snow"),
                   PathType::Open);
        assert_eq!(classify_block("minecraft:short_grass"),
                   PathType::Open);
        assert_eq!(classify_block("minecraft:magma_block"),
                   PathType::DamageOther);
        assert_eq!(classify_block("minecraft:oak_leaves"),
                   PathType::Leaves);
        assert_eq!(classify_block("minecraft:oak_fence"),
                   PathType::Fence);
        assert_eq!(classify_block("minecraft:glass_pane"),
                   PathType::Fence);
        assert_eq!(classify_block("minecraft:red_carpet"),
                   PathType::Open);
        assert_eq!(classify_block("minecraft:air"),
                   PathType::Open);
        assert_eq!(classify_block("minecraft:water"),
                   PathType::Water);
    }

    #[test]
    fn bedrock_beetroot_crop_walk_through() {
        // Bedrock singular and Java plural both price
        // Open like the other crops; before the fix
        // `beetroot` fell to Blocked and sealed its
        // column for the live A*.
        for crop in ["minecraft:beetroot", "minecraft:beetroots",
                     "minecraft:wheat", "minecraft:carrots",
                     "minecraft:potatoes"] {
            assert_eq!(classify_block(crop), PathType::Open,
                       "{crop}");
            let p = find_path(&Field(crop),
                              &PathProfile::default(),
                              BlockPos::new(0, 64, 0),
                              BlockPos::new(4, 64, 0), 4096)
                .unwrap_or_else(|| panic!("{crop}: no path"));
            assert!(!p.partial, "{crop}: {p:?}");
            assert!(p.nodes.contains(&BlockPos::new(2, 64, 0)),
                    "{crop}: crop column sealed: {p:?}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_bedrock_web_magma {
    use super::*;

    /// One-wide corridor along z=0 (stone walls beside
    /// it, stone floor at y=63): the x=2 column carries
    /// `feet` at y=64 over a `floor` block, priced with
    /// the same `classify_column` the entities adapter
    /// uses, so the only route crosses that column.
    struct Corridor { feet: &'static str, floor: &'static str }
    impl Corridor {
        fn block(&self, pos: BlockPos) -> &'static str {
            if pos.y == 63 {
                if pos.x == 2 && pos.z == 0 {
                    self.floor
                } else {
                    "minecraft:stone"
                }
            } else if pos.z != 0 && (64..=65).contains(&pos.y) {
                "minecraft:stone"
            } else if pos.x == 2 && pos.y == 64 {
                self.feet
            } else {
                "minecraft:air"
            }
        }
    }
    impl PathWorld for Corridor {
        fn path_type(&self, pos: BlockPos) -> PathType {
            classify_column(
                self.block(pos),
                self.block(pos.offset_saturating(0, -1, 0)))
        }
    }

    #[test]
    fn bedrock_web_sticky_and_magma_danger() {
        // Bedrock `web`/`magma` price exactly like the
        // Java `cobweb`/`magma_block` forms, prefixed
        // or bare; before the fix both fell to Blocked.
        for web in ["minecraft:web", "web",
                    "minecraft:cobweb", "cobweb"] {
            assert_eq!(classify_block(web), PathType::Sticky,
                       "{web}");
        }
        for magma in ["minecraft:magma", "magma",
                      "minecraft:magma_block", "magma_block"] {
            assert_eq!(classify_block(magma),
                       PathType::DamageOther, "{magma}");
        }
        // Column pricing the adapter reads: air over a
        // magma floor is DangerOther (was Walkable, so
        // the floor cost nothing), air over a web is
        // Sticky.
        assert_eq!(classify_column("minecraft:air",
                                    "minecraft:magma"),
                   PathType::DangerOther);
        assert_eq!(classify_column("minecraft:air",
                                    "minecraft:web"),
                   PathType::Sticky);

        // The corridor's only route crosses the web
        // column: Sticky is passable at its malus, so
        // the path completes through it (Blocked sealed
        // the corridor into a partial path).
        let p = find_path(
            &Corridor { feet: "minecraft:web",
                        floor: "minecraft:stone" },
            &PathProfile::default(),
            BlockPos::new(0, 64, 0),
            BlockPos::new(4, 64, 0), 4096)
            .expect("web corridor: no path");
        assert!(!p.partial, "web corridor: {p:?}");
        assert!(p.nodes.contains(&BlockPos::new(2, 64, 0)),
                "web column sealed: {p:?}");

        // Same corridor over a magma floor patch: the
        // DangerOther node pays its malus over the
        // identical stone-floor route.
        let stone = find_path(
            &Corridor { feet: "minecraft:air",
                        floor: "minecraft:stone" },
            &PathProfile::default(),
            BlockPos::new(0, 64, 0),
            BlockPos::new(4, 64, 0), 4096)
            .expect("stone corridor: no path");
        let magma = find_path(
            &Corridor { feet: "minecraft:air",
                        floor: "minecraft:magma" },
            &PathProfile::default(),
            BlockPos::new(0, 64, 0),
            BlockPos::new(4, 64, 0), 4096)
            .expect("magma corridor: no path");
        assert!(!magma.partial, "magma corridor: {magma:?}");
        assert!(magma.nodes.contains(&BlockPos::new(2, 64, 0)),
                "magma column missing: {magma:?}");
        assert!(magma.cost > stone.cost,
                "magma {} not priced over stone {}",
                magma.cost, stone.cost);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_bedrock_bare_ids {
    use super::*;

    /// One-wide corridor along z=0 (stone walls beside
    /// it, stone floor at y=63): the x=2 column carries
    /// `feet` at y=64, priced with the same
    /// `classify_column` the entities adapter uses, so
    /// the only route crosses that column.
    struct Corridor(&'static str);
    impl Corridor {
        fn block(&self, pos: BlockPos) -> &'static str {
            if pos.y == 63 {
                "minecraft:stone"
            } else if pos.z != 0 && (64..=65).contains(&pos.y) {
                "minecraft:stone"
            } else if pos.x == 2 && pos.y == 64 {
                self.0
            } else {
                "minecraft:air"
            }
        }
    }
    impl PathWorld for Corridor {
        fn path_type(&self, pos: BlockPos) -> PathType {
            classify_column(
                self.block(pos),
                self.block(pos.offset_saturating(0, -1, 0)))
        }
    }

    #[test]
    fn bedrock_bare_carpet_sapling_coral_open() {
        // Bedrock bare ids (type/colour in block state)
        // price Open like their Java suffixed kin,
        // prefixed or bare; before the fix each fell
        // to Blocked.
        for name in ["minecraft:carpet", "carpet",
                     "minecraft:red_carpet",
                     "minecraft:sapling", "sapling",
                     "minecraft:oak_sapling",
                     "minecraft:coral", "coral",
                     "minecraft:coral_fan", "coral_fan",
                     "minecraft:coral_wall_fan",
                     "coral_wall_fan",
                     "minecraft:brain_coral",
                     "minecraft:underwater_torch",
                     "underwater_torch",
                     "minecraft:torch"] {
            assert_eq!(classify_block(name), PathType::Open,
                       "{name}");
        }
        // Coral BLOCKS stay solid ground, bare or
        // suffixed: the bare-id arm must not open reef
        // structure.
        for name in ["minecraft:coral_block", "coral_block",
                     "minecraft:brain_coral_block",
                     "minecraft:dead_coral_block"] {
            assert_eq!(classify_block(name),
                       PathType::Blocked, "{name}");
            assert_eq!(classify_column("minecraft:air", name),
                       PathType::Walkable, "{name}");
        }
        // Column pricing the adapter reads: feet in a
        // bare-id block over stone is Walkable ground
        // and the head cell above it is Open (before
        // the fix: Blocked feet, Walkable head -- a
        // sealed column for a 2-tall mob).
        for name in ["minecraft:carpet", "minecraft:sapling",
                     "minecraft:coral",
                     "minecraft:underwater_torch"] {
            assert_eq!(classify_column(name,
                                        "minecraft:stone"),
                       PathType::Walkable, "{name}");
            assert_eq!(classify_column("minecraft:air", name),
                       PathType::Open, "{name}");
        }
        // The corridor's only route crosses the x=2
        // column: each bare-id block must let the path
        // complete through it, not seal it into a
        // partial path.
        for name in ["minecraft:carpet", "minecraft:sapling",
                     "minecraft:coral",
                     "minecraft:coral_fan",
                     "minecraft:underwater_torch"] {
            let p = find_path(&Corridor(name),
                              &PathProfile::default(),
                              BlockPos::new(0, 64, 0),
                              BlockPos::new(4, 64, 0), 4096)
                .unwrap_or_else(|| panic!("{name}: no path"));
            assert!(!p.partial, "{name}: {p:?}");
            assert!(p.nodes.contains(&BlockPos::new(2, 64, 0)),
                    "{name}: column sealed: {p:?}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_amphibian_air_column {
    use super::*;

    /// Land at y=64 for x<=0 and x>=4, air over air
    /// (Open at every level) for the x=1..=3 chasm.
    struct Chasm;
    impl PathWorld for Chasm {
        fn path_type(&self, pos: BlockPos) -> PathType {
            if pos.y == 64 && (pos.x <= 0 || pos.x >= 4) {
                PathType::Walkable
            } else {
                PathType::Open
            }
        }
    }

    /// One-wide corridor along z=0: land at y=64, a
    /// water strip at x=1..=3, stone walls beside it.
    struct PondCorridor;
    impl PathWorld for PondCorridor {
        fn path_type(&self, pos: BlockPos) -> PathType {
            if pos.z != 0 && (64..=65).contains(&pos.y) {
                PathType::Blocked
            } else if pos.y == 64 && (1..=3).contains(&pos.x) {
                PathType::Water
            } else if pos.y == 64 {
                PathType::Walkable
            } else {
                PathType::Open
            }
        }
    }

    #[test]
    fn amphibian_does_not_path_across_air_chasm() {
        let start = BlockPos::new(0, 64, 0);
        let goal = BlockPos::new(5, 64, 0);
        let mut frog = PathProfile::default();
        frog.kind = NavKind::Amphibious { prefers_shallow: true };
        // Before the fix the frog resolved the Open
        // chasm columns at the same level and returned
        // a complete floating path across them.
        assert!(find_path(&Chasm, &frog, start, goal, 4096)
                .is_none(),
                "frog floated across the chasm");
        // A flyer still crosses the same chasm: only
        // the amphibian resolve changed.
        let mut bee = PathProfile::default();
        bee.kind = NavKind::Flying;
        let p = find_path(&Chasm, &bee, start, goal, 4096)
            .expect("flyer lost the chasm crossing");
        assert!(!p.partial, "{p:?}");
        // Pond entry/exit is unchanged: the frog still
        // paths through the water strip to the far bank.
        let p = find_path(&PondCorridor, &frog, start, goal,
                          4096)
            .expect("frog lost the pond crossing");
        assert!(!p.partial, "{p:?}");
        assert!(p.nodes.contains(&BlockPos::new(2, 64, 0)),
                "frog did not enter the water: {p:?}");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_waterlogged_plants {
    use super::*;

    /// One-wide corridor along z=0 at y=64: open water,
    /// a kelp strip at x=1..=3 over sand, open water
    /// again; walls beside it and a solid ceiling row
    /// above the head cells, so the only route is at
    /// feet level through the kelp. Column types go
    /// through the real `classify_column` adapter, as
    /// the live entities wiring prices them.
    struct KelpCorridor;
    impl PathWorld for KelpCorridor {
        fn path_type(&self, pos: BlockPos) -> PathType {
            let kelp = (1..=3).contains(&pos.x);
            if pos.z != 0 && (64..=65).contains(&pos.y) {
                PathType::Blocked
            } else if pos.y == 64 {
                classify_column(
                    if kelp { "kelp" } else { "water" },
                    "sand")
            } else if pos.y == 65 {
                classify_column(
                    "air",
                    if kelp { "kelp" } else { "water" })
            } else {
                PathType::Blocked
            }
        }
    }

    #[test]
    fn waterlogged_plants_price_as_water() {
        // Permanently waterlogged in vanilla: WATER,
        // not the Open of dry no-collision decoration.
        for name in ["kelp", "kelp_plant", "seagrass",
                     "tall_seagrass", "bubble_column",
                     "minecraft:kelp"] {
            assert_eq!(classify_block(name),
                       PathType::Water, "{name}");
        }
        // Feet in kelp/seagrass over the seabed is a
        // water node (was Walkable, which a pure water
        // mob rejects); air over kelp is the border,
        // as air over water; a bubble column over
        // magma is the water node, not DangerOther.
        assert_eq!(classify_column("kelp", "sand"),
                   PathType::Water);
        assert_eq!(classify_column("seagrass", "sand"),
                   PathType::Water);
        assert_eq!(classify_column("air", "kelp"),
                   PathType::WaterBorder);
        assert_eq!(classify_column("bubble_column",
                                    "magma"),
                   PathType::Water);
        // Dry decoration and solid ground unchanged.
        assert_eq!(classify_block("short_grass"),
                   PathType::Open);
        assert_eq!(classify_column("air", "sand"),
                   PathType::Walkable);
        // A fish paths at seabed level through the
        // kelp strip: before the fix the kelp columns
        // priced Walkable/Open and the search found
        // no route at all.
        let mut fish = PathProfile::default();
        fish.kind = NavKind::Water { breach: false };
        let p = find_path(&KelpCorridor, &fish,
                          BlockPos::new(0, 64, 0),
                          BlockPos::new(5, 64, 0),
                          4096)
            .expect("fish lost the kelp corridor");
        assert!(!p.partial, "{p:?}");
        assert!(p.nodes.contains(&BlockPos::new(2, 64, 0)),
                "fish did not swim the kelp: {p:?}");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_drop_scan_linear {
    use super::*;

    /// One-wide corridor along z=0: a ledge top at
    /// (0, 70), a shaft at x=1 down to the y=64 floor
    /// (x>=1), walls beside and behind. With `fence`,
    /// a fence ledge juts into the shaft at y=67
    /// (air over it prices Fence too, as
    /// `classify_column` does), so the y=64 landing
    /// below it is only reachable by clipping
    /// through the ledge.
    struct Shaft {
        fence: bool,
    }
    impl PathWorld for Shaft {
        fn path_type(&self, pos: BlockPos) -> PathType {
            if (pos.z != 0 || pos.x < 0)
                && (64..=71).contains(&pos.y)
            {
                PathType::Blocked
            } else if self.fence && pos.x == 1
                && (67..=68).contains(&pos.y)
            {
                PathType::Fence
            } else if (pos.x == 0 && pos.y == 70)
                || (pos.x >= 1 && pos.y == 64)
            {
                PathType::Walkable
            } else {
                PathType::Open
            }
        }
    }

    #[test]
    fn drop_scan_landing_clip_and_boundary_unchanged() {
        let start = BlockPos::new(0, 70, 0);
        let goal = BlockPos::new(3, 64, 0);
        let mut profile = PathProfile::default();
        // Exactly the 6-block drop into the shaft.
        profile.max_fall = 6;
        // Clear shaft: the resolve still lands on the
        // shaft floor at the deepest allowed depth.
        let p = find_path(&Shaft { fence: false },
                          &profile, start, goal, 4096)
            .expect("clear drop lost");
        assert!(!p.partial, "{p:?}");
        assert!(p.nodes.contains(&BlockPos::new(1, 64, 0)),
                "did not land in the shaft: {p:?}");
        // One block less of fall budget: the same drop
        // no longer resolves, boundary unchanged.
        profile.max_fall = 5;
        assert!(find_path(&Shaft { fence: false },
                          &profile, start, goal, 4096)
                .is_none(),
                "drop past max_fall resolved");
        // Fence ledge in the shaft: the floor below it
        // must not resolve by clipping through the
        // ledge, however deep the fall budget -- the
        // incremental scan breaks on the ledge cell
        // instead of re-proving it per depth, with the
        // same verdict as the old full-range rescan.
        profile.max_fall = 64;
        assert!(find_path(&Shaft { fence: true },
                          &profile, start, goal, 4096)
                .is_none(),
                "clipped through the fence ledge");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_smooth_in_place {
    use super::*;

    fn row(n: i32, index: usize) -> Path {
        Path {
            nodes: (0..n).map(|x| BlockPos::new(x, 64, 0))
                .collect(),
            index,
            partial: true,
            cost: 7.5,
        }
    }

    #[test]
    fn smooth_compacts_in_place_same_nodes() {
        // Straight only within 2 blocks: from the
        // anchor at x=2 the greedy walk keeps x=4,
        // then x=6, then the last node -- exactly the
        // old fresh-Vec result, walked prefix and
        // index preserved.
        let mut path = row(8, 2);
        let (ptr, cap) =
            (path.nodes.as_ptr(), path.nodes.capacity());
        smooth_path(&mut path,
                    |a, b| (a.x - b.x).abs() <= 2);
        assert_eq!(path.nodes, vec![
            BlockPos::new(0, 64, 0),
            BlockPos::new(1, 64, 0),
            BlockPos::new(2, 64, 0),
            BlockPos::new(4, 64, 0),
            BlockPos::new(6, 64, 0),
            BlockPos::new(7, 64, 0),
        ]);
        assert_eq!(path.index, 2);
        assert!(path.partial);
        assert_eq!(path.cost, 7.5);
        // In place: same buffer, same capacity (the
        // old `to_vec` + push built a second buffer
        // while this one was still alive, so its
        // pointer could not survive).
        assert_eq!(path.nodes.as_ptr(), ptr);
        assert_eq!(path.nodes.capacity(), cap);

        // All straight: prefix + last only.
        let mut path = row(6, 1);
        let ptr = path.nodes.as_ptr();
        smooth_path(&mut path, |_, _| true);
        assert_eq!(path.nodes, vec![
            BlockPos::new(0, 64, 0),
            BlockPos::new(1, 64, 0),
            BlockPos::new(5, 64, 0),
        ]);
        assert_eq!(path.index, 1);
        assert_eq!(path.nodes.as_ptr(), ptr);

        // Nothing straight: every node kept, in
        // order, still the same buffer.
        let mut path = row(6, 0);
        let ptr = path.nodes.as_ptr();
        smooth_path(&mut path, |_, _| false);
        assert_eq!(path.nodes, row(6, 0).nodes);
        assert_eq!(path.index, 0);
        assert_eq!(path.nodes.as_ptr(), ptr);

        // Short / empty / finished paths are the
        // early return: nodes and index untouched.
        for (n, index) in [(0, 0), (1, 0), (2, 0),
                           (5, 4), (5, 9)] {
            let mut path = row(n, index);
            let before = path.nodes.clone();
            smooth_path(&mut path, |_, _| true);
            assert_eq!(path.nodes, before, "n={n}");
            assert_eq!(path.index, index, "n={n}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_bedrock_legacy_plants {
    use super::*;

    /// One-wide corridor along z=0 at y=64: open air
    /// over dirt, a legacy-plant strip at x=1..=3
    /// (deadbush/reeds/grass, the Bedrock storage ids
    /// worldgen stamps), open air again; walls beside
    /// it and a solid ceiling row at y=66, so the
    /// only route is at feet level through the
    /// plants, not stepping up over them. Column
    /// types go through the real `classify_column`
    /// adapter, as the live entities wiring prices
    /// them.
    struct PlantCorridor;
    impl PathWorld for PlantCorridor {
        fn path_type(&self, pos: BlockPos) -> PathType {
            let plant = match pos.x {
                1 => Some("deadbush"),
                2 => Some("reeds"),
                3 => Some("grass"),
                _ => None,
            };
            if (pos.z != 0 && (64..=65).contains(&pos.y))
                || pos.y == 66
            {
                PathType::Blocked
            } else if pos.y == 64 {
                classify_column(plant.unwrap_or("air"),
                                "dirt")
            } else if pos.y == 65 {
                classify_column(
                    "air", plant.unwrap_or("air"))
            } else {
                PathType::Blocked
            }
        }
    }

    #[test]
    fn bedrock_legacy_plant_ids_open() {
        // Bedrock storage ids of no-collision plants
        // the Java-name arms already open.
        for name in ["deadbush", "reeds", "grass",
                     "trip_wire", "frogspawn",
                     "minecraft:deadbush",
                     "minecraft:reeds"] {
            assert_eq!(classify_block(name),
                       PathType::Open, "{name}");
        }
        // Feet in the plant over dirt is a walkable
        // node; air over it is Open headroom, not
        // Walkable ground on top of the plant.
        assert_eq!(classify_column("deadbush", "dirt"),
                   PathType::Walkable);
        assert_eq!(classify_column("air", "reeds"),
                   PathType::Open);
        // Solid ground and the Java names unchanged.
        assert_eq!(classify_block("grass_block"),
                   PathType::Blocked);
        assert_eq!(classify_block("dead_bush"),
                   PathType::Open);
        assert_eq!(classify_column("air", "dirt"),
                   PathType::Walkable);
        // A ground mob paths at feet level through
        // the plant strip: before the fix each plant
        // column priced Blocked at feet (Walkable on
        // top, ceiling-rejected) and the search
        // found no route at all.
        let p = find_path(&PlantCorridor,
                          &PathProfile::default(),
                          BlockPos::new(0, 64, 0),
                          BlockPos::new(5, 64, 0),
                          4096)
            .expect("mob lost the plant corridor");
        assert!(!p.partial, "{p:?}");
        assert!(p.nodes.contains(&BlockPos::new(2, 64, 0)),
                "mob did not walk the plants: {p:?}");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_legacy_aux_plants {
    use super::*;

    /// One-wide corridor along z=0 at y=64: open air
    /// over dirt, an aux-plant strip at x=1..=3
    /// (double_plant/red_flower/yellow_flower, the
    /// Bedrock storage ids whose aux variants are
    /// the Java plants already priced Open), open
    /// air again; walls beside it and a solid
    /// ceiling row at y=66, so the only route is at
    /// feet level through the plants, not stepping
    /// up over them. Column types go through the
    /// real `classify_column` adapter, as the live
    /// entities wiring prices them.
    struct AuxPlantCorridor;
    impl PathWorld for AuxPlantCorridor {
        fn path_type(&self, pos: BlockPos) -> PathType {
            let plant = match pos.x {
                1 => Some("double_plant"),
                2 => Some("red_flower"),
                3 => Some("yellow_flower"),
                _ => None,
            };
            if (pos.z != 0 && (64..=65).contains(&pos.y))
                || pos.y == 66
            {
                PathType::Blocked
            } else if pos.y == 64 {
                classify_column(plant.unwrap_or("air"),
                                "dirt")
            } else if pos.y == 65 {
                classify_column(
                    "air", plant.unwrap_or("air"))
            } else {
                PathType::Blocked
            }
        }
    }

    #[test]
    fn bedrock_legacy_aux_plant_ids_open() {
        // Aux-carrying Bedrock plant ids (every aux
        // variant already Open under its Java name)
        // plus the dead coral fan the `_coral_fan`
        // suffix misses.
        for name in ["double_plant", "red_flower",
                     "yellow_flower", "tallgrass",
                     "coral_fan_dead",
                     "minecraft:double_plant",
                     "minecraft:tallgrass"] {
            assert_eq!(classify_block(name),
                       PathType::Open, "{name}");
        }
        // Feet in the plant over dirt is a walkable
        // node; air over it is Open headroom, not
        // Walkable ground on top of the plant.
        assert_eq!(classify_column("double_plant", "dirt"),
                   PathType::Walkable);
        assert_eq!(classify_column("air", "red_flower"),
                   PathType::Open);
        assert_eq!(classify_column("air", "coral_fan_dead"),
                   PathType::Open);
        // Solid kin and the Java names unchanged.
        assert_eq!(classify_block("coral_block"),
                   PathType::Blocked);
        assert_eq!(classify_block("grass_block"),
                   PathType::Blocked);
        assert_eq!(classify_block("sunflower"),
                   PathType::Open);
        assert_eq!(classify_block("poppy"),
                   PathType::Open);
        assert_eq!(classify_column("air", "dirt"),
                   PathType::Walkable);
        // A ground mob paths at feet level through
        // the plant strip: before the fix each plant
        // column priced Blocked at feet (Walkable on
        // top, ceiling-rejected) and the search
        // found no route at all.
        let p = find_path(&AuxPlantCorridor,
                          &PathProfile::default(),
                          BlockPos::new(0, 64, 0),
                          BlockPos::new(5, 64, 0),
                          4096)
            .expect("mob lost the aux-plant corridor");
        assert!(!p.partial, "{p:?}");
        assert!(p.nodes.contains(&BlockPos::new(2, 64, 0)),
                "mob did not walk the plants: {p:?}");
    }
}
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lava_shore_malus {
    use super::*;

    struct LavaShore;
    impl PathWorld for LavaShore {
        fn path_type(&self, pos: BlockPos) -> PathType {
            if pos.y == 64 && pos.z == 1
                && (1..=5).contains(&pos.x)
            {
                PathType::Lava
            } else if pos.y == 64 {
                PathType::Walkable
            } else {
                PathType::Open
            }
        }
    }

    #[test]
    fn only_zero_lava_malus_walks_the_shore_free() {
        let start = BlockPos::new(0, 64, 0);
        let goal = BlockPos::new(6, 64, 0);
        // Default Lava malus -1 (impassable) and a
        // positive override both endanger the shore:
        // detour to z<0 instead of hugging z=0. The
        // -1 case priced free under `<= 0.0`.
        for malus in [None, Some(8.0)] {
            let mut profile = PathProfile::default();
            if let Some(m) = malus {
                profile.set_malus(PathType::Lava, m);
            }
            let p = find_path(&LavaShore, &profile,
                              start, goal, 4096)
                .expect("lava shore path");
            assert!(!p.partial, "{malus:?}: {p:?}");
            assert!(p.nodes.iter().all(|n| n.z <= 0
                        && (n.z < 0 || *n == start
                            || *n == goal)),
                    "{malus:?} shore hugged: {p:?}");
        }
        // Exactly 0 (fire-immune) stays straight.
        let mut immune = PathProfile::default();
        immune.set_malus(PathType::Lava, 0.0);
        let p = find_path(&LavaShore, &immune,
                          start, goal, 4096)
            .expect("fire-immune shore path");
        assert!(p.nodes.iter().all(|n| n.z == 0),
                "fire-immune detoured: {p:?}");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_astar_stored_h {
    use super::*;

    /// Flat y=64 floor; optionally a sealed wall
    /// plane at x=3 inside a bounded box (partial
    /// search), or a blocked row on z=0, x=1..=4
    /// (detour search). Both searches relax nodes
    /// more than once, so stale heap entries pop and
    /// must be rejected by the stored-`h` stale
    /// check exactly as the recomputed one did.
    struct StoredHWorld {
        wall: bool,
        blocked_row: bool,
    }
    impl PathWorld for StoredHWorld {
        fn path_type(&self, pos: BlockPos) -> PathType {
            if self.wall && (pos.x == 3 || pos.x < -2
                || pos.z.abs() > 4)
            {
                PathType::Blocked
            } else if self.blocked_row && pos.y == 64
                && pos.z == 0 && (1..=4).contains(&pos.x)
            {
                PathType::Blocked
            } else if pos.y == 64 {
                PathType::Walkable
            } else {
                PathType::Open
            }
        }
    }

    #[test]
    fn stored_h_same_paths_costs_and_partial() {
        let profile = PathProfile::default();
        // Flat diagonal optimum: 3 diagonals + 3
        // cardinals, exact cost, reached not partial.
        let flat = StoredHWorld { wall: false,
                                  blocked_row: false };
        let p = find_path(&flat, &profile,
                          BlockPos::new(0, 64, 0),
                          BlockPos::new(6, 64, 3), 4096)
            .expect("flat path");
        assert!(!p.partial, "{p:?}");
        assert_eq!(p.nodes.len(), 7, "{p:?}");
        assert_eq!(p.end(), Some(BlockPos::new(6, 64, 3)));
        let want = 3.0 + 3.0 * std::f32::consts::SQRT_2;
        assert!((p.cost - want).abs() < 1e-4,
                "cost {} want {want}: {p:?}", p.cost);
        for w in p.nodes.windows(2) {
            assert!((w[1].x - w[0].x).abs() <= 1
                && w[1].y == w[0].y
                && (w[1].z - w[0].z).abs() <= 1, "{p:?}");
        }
        // Blocked row: corner-cut rules force the
        // cardinal detour beside it (7 steps), never
        // through the row.
        let row = StoredHWorld { wall: false,
                                 blocked_row: true };
        let p = find_path(&row, &profile,
                          BlockPos::new(0, 64, 0),
                          BlockPos::new(5, 64, 0), 4096)
            .expect("detour path");
        assert!(!p.partial, "{p:?}");
        assert!((p.cost - 7.0).abs() < 1e-4, "{p:?}");
        assert!(p.nodes[1..p.nodes.len() - 1].iter()
                    .all(|n| n.z.abs() == 1), "{p:?}");
        // Sealed wall: partial path ends at the
        // unique closest node (2,64,0) -- the
        // closest-node tracking reads the stored
        // `h`, so a wrong stored value would strand
        // the partial end elsewhere.
        let wall = StoredHWorld { wall: true,
                                  blocked_row: false };
        let p = find_path(&wall, &profile,
                          BlockPos::new(0, 64, 0),
                          BlockPos::new(6, 64, 0), 4096)
            .expect("partial path");
        assert!(p.partial, "{p:?}");
        assert_eq!(p.end(), Some(BlockPos::new(2, 64, 0)),
                   "{p:?}");
        assert!((p.cost - 2.0).abs() < 1e-4, "{p:?}");
    }
}
