//! Redstone graph engine for velors 0.7.0 (Bedrock 1.21.50).
//! Replaces the 0.6.5 `redstone_trigger` box scan (lever-on/button
//! only, wire state never written, lever-off dead) with a real power
//! model: strong/weak power, wire decay + `redstone_signal` state,
//! torch inversion + burnout, repeater delay + locking, comparator
//! compare/subtract + container readings, piston push/pull with
//! slime/honey adhesion, observer pulses, pressure plates, lamp /
//! door / trapdoor / gate / powered-rail / hopper-lock outputs,
//! dispenser/dropper/crafter/note rising edges, daylight detector,
//! target/tripwire/detector-rail external sources.
//!
//! Pure logic over [`crate::block_tick::BlockWorld`], std-only.
//! Coordinator wiring: forward every `Effect::RedstoneNotify` (and
//! every direct block change) to [`RedstoneEngine::on_block_changed`],
//! call [`RedstoneEngine::tick`] each server tick, report plate
//! occupancy via [`RedstoneEngine::plate_update`], lever/button/
//! target/tripwire/detector changes via
//! [`RedstoneEngine::set_source`] (or just flip the block state and
//! notify — lever/button/plate/daylight state is read back), and
//! execute returned [`Effect`]s (Dispense / PrimeTnt / NotePlay).
//!
//! Attribution: graph shape (signal relaxation over a collected
//! network, scheduled device outputs, torch toggle history) adapted
//! from Horizon (horizon-rust/horizon, LGPL-3.0-or-later)
//! `crates/horizon-world/src/level/{redstone,signals,signal_access,
//! pistons,piston_push}.rs`. Bedrock rules
//! throughout: **no quasi-connectivity** (Java-only), Bedrock state
//! names (`redstone_signal`, `rail_data_bit`, `toggle_bit`,
//! `output_subtract_bit`, `repeater_delay`, `powered_bit`), piston
//! head = `piston_arm_collision`. Pumpkin (GPL-3.0) behaviour
//! reference only.
//!
//! 072 lever round (2026-12-15, EXBY: lever moves/displaces when
//! toggled): placement never set `lever_direction`, so every lever
//! kept the registry default `down_east_west` (floor, east-west
//! axis) whatever face was clicked — the client predicted a wall/
//! ceiling lever, then the server UpdateBlock snapped it to the
//! floor orientation. [`lever_direction_for_placement`] /
//! [`lever_attached_offset`] / [`lever_toggled`] are the canonical
//! state logic; strong power now goes only to the attached block
//! (was: every adjacent solid). Server/packet hooks (placement
//! states + priority UpdateBlock on toggle): PARALLEL_NOTES
//! 072-tnt.
//!
//! BH-lane11 round (2026-12-15, Horizon level/redstone.rs +
//! pistons.rs re-read): dispenser/dropper/crafter fire 4 ticks
//! after the rising edge and a lit lamp turns off 4 ticks after
//! power loss (Horizon dispenser/crafter/lamp neighbour rules);
//! weighted plates hold 10 ticks, plain plates 20; comparator
//! side inputs are control
//! inputs only (wire / diode / redstone block / attached-face
//! strong source, Horizon `control_input_signal`); a piston is
//! not powered from its front face; a locked repeater freezes
//! even an already-scheduled output; torch burnout counts
//! switch-offs (>=8 in 60 ticks, Horizon `torch_tick`) and
//! retries after 160 ticks instead of sticking off; target /
//! sculk / detector-rail / trapped-chest strong-power faces;
//! command-block rising/repeat trigger effects; candle-cake
//! comparator reading. Bedrock divergences kept: NO
//! quasi-connectivity (dispenser does not read the cell above,
//! piston does not read above itself), sticky-piston short pulse
//! pulls the block back. (Wire pointing / weak power
//! and the wire above/below direction were corrected
//! in BH wave20 below; the lane11 reading of Horizon
//! `wire_signal`'s direction convention was backwards.)
//!
//! Facing conventions (verify on EXBY's phone, flagged in report):
//! `facing_direction` int 0=down 1=up 2=north 3=south 4=west 5=east;
//! repeater/comparator `minecraft:cardinal_direction` = output side;
//! observer `minecraft:facing_direction` = observed side (output is
//! the back); torch side-facing = lean direction, attached block is
//! opposite; hopper `toggle_bit`=1 means powered/locked.
//!
//! BH-laneM (2026-12-15): pieces with a public Horizon counterpart
//! now call the vendored crates directly instead of the rewrite --
//! direction arithmetic (`horizon_core::geometry::{Direction,Vec3}`),
//! pending-output drain ordering
//! (`horizon_core::ticks::ScheduledTick::drain_cmp` with Horizon's
//! diode `TickPriority` values), and piston entity push/bounce/
//! movement-limit (`horizon_world::{piston_push,piston_movement}`,
//! see [`piston_entity_push_amount`] / [`PistonEntityLimiter`]).
//! BH-lane8 (2026-12-15): the Bedrock<->Java state bridge
//! laneM said was missing now exists in `block_tick`
//! (`HorizonBridge`: Bedrock name+states <-> Java
//! name+properties <-> Horizon `BlockStateId`, `LevelAccess`
//! adapter over `BlockWorld`). Attach the same
//! `SharedHorizonBridge` here and to `BlockTickEngine`
//! ([`RedstoneEngine::attach_horizon`]) and this engine stops
//! running its native signal graph: block changes, source
//! flips and plate updates become Horizon neighbour updates
//! (`Behaviours::notify_written` + piston block events), diode
//! / torch / piston / lamp timing runs from Horizon's own
//! scheduled ticks (driven once per tick by
//! `BlockTickEngine::tick`, the single owner -- this engine's
//! `tick` deliberately does not re-drive them), and signal
//! reads come from Horizon's `SignalGetter` evaluator
//! (`Behaviours::signals`) over bridged states. Bedrock
//! divergences the bridge must not lose: NO quasi-connectivity
//! is a Java behaviour Horizon *does* implement -- while
//! attached, quasi-connectivity therefore follows Java, not
//! Bedrock; that is the honest cost of direct Horizon logic
//! and the coordinator decides by attaching or not. Unattached
//! (default, no prepared Horizon resources -- the five files
//! listed on `HorizonBridge::load`, absent from this repo),
//! the native Bedrock graph below runs exactly as before.
//!
//! BH redstone lane (2026-12-15): attach readiness is explicit
//! -- `attach_horizon` is idempotent for the same shared handle
//! (re-attaching it no longer drops pending work a second
//! time), `horizon_bridge` / `horizon_ready` let the
//! coordinator verify both engines hold the same live bridge
//! (a poisoned bridge lock reads not-ready and `tick` falls
//! back to the native graph instead of going dead), and
//! `detach_horizon` returns the handle and resumes native
//! operation; attach/detach clear the native signal caches so
//! `wire_power` / `input_power` never report stale pre-attach
//! values as Horizon truth. Bedrock diode semantics: a
//! comparator's pending output is latest-wins (value updated
//! in place, original 2-tick due kept; cancelled when the
//! desired output returns to the current one, so a stale
//! strength never fires), while a repeater keeps its scheduled
//! turn-on when the input drops early (vanilla pulse
//! extension); a pending diode output whose block was broken
//! or replaced is dropped instead of renaming the new block;
//! and `diode_out` is seeded/synced from the Bedrock powered /
//! unpowered block name before wire relaxation, so a
//! structure-placed `powered_repeater` feeds its wire on the
//! first recompute instead of reading 0 forever. Translator
//! audit: for a comparator the NAME is canonical and wins over
//! `output_lit_bit` (the front torch, synced from the output
//! when a diode output fires, never a seeding input), so a
//! mismatched `unpowered_comparator` + `output_lit_bit=1`
//! seeds 0 and `powered_comparator` + `output_lit_bit=0`
//! seeds the 15 placeholder. Target / sculk-sensor power is
//! live-only: the Bedrock state table gives target no states
//! and sculk no power state (only `sculk_sensor_phase`, which
//! is not a strength), so `set_source` carries their signal
//! in the in-memory `source_signal` / expiry maps and must
//! not materialise a `redstone_signal` state for them -- such
//! a state is unreadable back from canonical storage and
//! claims a persistence that does not exist. Their power is
//! therefore lost on reload / restart / engine drop and the
//! coordinator must re-report it; while the Horizon bridge
//! is attached it likewise has no Bedrock state to read this
//! power from, so carrying it there needs an out-of-band
//! bridge channel, not an invented state here.
//!
//! BH piston/diode lane (2026-12-15, Horizon pistons.rs /
//! redstone.rs + Bedrock piston table re-read): slime/honey
//! adhesion is perpendicular-axis branching PLUS the sticky
//! chain behind a sticky block (blocks below and behind a
//! sticky block come along; an immovable/breakable/glazed
//! neighbour simply does not stick instead of jamming the
//! piston, while a movable neighbour whose destination is
//! blocked still jams it); analog/container readings are
//! comparator-only (a repeater behind a cake/copper bulb/
//! chest reads no signal from it) and a comparator reads
//! analog state through one conductor only -- never wire
//! power through a solid, and never over a full-strength
//! input; a repeater turn-off pending is cancelled when the
//! input returns before it fires (turn-on pulse extension
//! is kept); a pending diode output is tagged with its diode
//! kind so replacing a repeater with a comparator (or vice
//! versa) drops it; piston extended state re-syncs from the
//! arm-collision head on recompute (chunk reload / fresh
//! engine no longer leaves an extended piston stuck); the
//! Bedrock immovable/breakable sets match the piston table
//! (crafter and daylight detector are pushable in Bedrock,
//! shulker boxes break, beacon/sculk/grindstone/jukebox/
//! trial spawner/vault are immovable).
//!
//! BH piston-delay LIVE lane (2026-12-16, docs/PISTON_DELAY.md
//! SS4 applied in this file only): [`PistonDelayScheduler`]
//! is now owned by [`RedstoneEngine`] and wired into the
//! native path -- `recompute_depth`'s piston arm requests
//! unconditionally (level-driven, so a reversal inside the
//! 2-tick window queues behind the pending move and a
//! sticky 1-tick pulse still extends then retracts/pulls),
//! native `tick` drains due moves last (snapshot; anything
//! queued by a fired move's recompute is due +2, never
//! same-tick, so piston chains cascade one 2-tick step at a
//! time), a blocked-but-still-powered extension re-requests
//! a fresh 2-tick retry, breaking/replacing a piston
//! forgets its queue, and attach/detach clear it via
//! `clear_native_signal_state`. While the Horizon bridge is
//! attached+ready, Horizon's own scheduled ticks own
//! piston/diode timing and this scheduler stays empty; a
//! poisoned bridge falls back to this native path. Motion
//! at the due tick is still an instant block teleport (no
//! `moving_block` entity/animation) and the piston sound
//! fires with the move. Candidate only: vanilla phase
//! alignment is EXBY's phone round (PISTON_DELAY.md SS7),
//! not claimed here. Checklist BH141 (piston timing) /
//! BH142 (repeater lock, comparator table): repeater and
//! comparator outputs stay live on both paths -- native
//! diode delay/lock/compare/subtract below, Horizon
//! `diode_check_tick_on_neighbor` priorities for drain
//! order (comparator Normal, repeater-off VeryHigh,
//! repeater-on High) -- Bedrock boundary kept throughout:
//! no quasi-connectivity, sticky short pulse pulls back.
//!
//! BH wave2 moving-block/facing lane (2026-12-16): queued
//! piston moves now carry a normalised `facing` tag (a
//! same-kind replacement facing another way inside the
//! 2-tick window drops the old queue and re-schedules
//! fresh; the fire guard also re-checks facing), head
//! matching requires the right arm kind AND facing (a
//! retract no longer deletes another piston's arm), and
//! every native extend/retract records Horizon-shaped
//! [`MovingBlock`] descriptors (pushed blocks
//! `source=false`, extending head / retracting base
//! `source=true`, progress 0 -> 0.5 -> 1 over
//! [`PISTON_MOVE_TICKS`]) for the coordinator via
//! [`RedstoneEngine::take_moving_blocks`]. Honest limit:
//! the world write is still an instant teleport at the
//! due tick -- no `minecraft:moving_block` is written
//! (its registry row carries no states, and the server
//! has no moving-block block-entity sync yet, so writing
//! it would hide the carried block on the phone). The
//! descriptors are the exact data that sync needs;
//! landed descriptors are pruned in `tick` so an
//! unclaimed queue cannot grow. Phone verification of
//! the animation itself is still pending.
//!
//! BH wave3 server-ready lane (2026-12-16, this file
//! only): the coordinator no longer assembles piston
//! sync by hand -- [`MovingBlock::sync_at`] /
//! [`RedstoneEngine::take_moving_block_syncs`] hand it
//! one [`MovingBlockSync`] per descriptor (carried
//! view, head view, facing + movement
//! facing, progress pair, landing tick; wire NBT names
//! stay capture-needed, docs/MOVING_BLOCK_SYNC_SPEC.md
//! SS3, so nothing here invents them), and lever flips
//! are edge-triggered through
//! [`RedstoneEngine::set_lever`] /
//! [`RedstoneEngine::toggle_lever`] (same-state calls
//! write nothing and recompute nothing; a real edge
//! flips only `open_bit`, preserving `lever_direction`,
//! then notifies once -- on the Horizon path that one
//! notify is the neighbour update Horizon wakes
//! diodes/pistons from, on the native path the graph
//! recompute). Local duplicates deleted: facing
//! normalisation now derives from the one
//! [`horizon_direction`] table, head matching reuses
//! [`piston_head_view`], landed-descriptor pruning is
//! one helper, and the six identical test `lever`
//! builders collapse into one shared fixture.
//!
//! BH wave4 production-API lane (2026-12-16, this file
//! only; NOT live -- server.rs has not swapped yet, see
//! owed list below, and no phone claim is made):
//! sculk has ONE owner now. The local copies of
//! `sculk_signal` / `sculk_activation` /
//! `vibration_frequency` / `sculk_sensor_radius` /
//! `vibration_occluded` / `ShriekerWarning` /
//! `ShriekOutcome` + the `SHRIEK*` / `WARDEN_*` consts
//! are deleted; they are re-exported from
//! `crate::live48::sculk` (mounted: `live48/mod.rs`
//! `pub mod sculk;`, `lib.rs` `pub mod live48;`), whose
//! signatures/values are identical (active ticks now
//! derive from the vendored Horizon constants 30/10/90,
//! same numbers), so `crate::redstone::ShriekerWarning`
//! (player.rs) and every other caller compile unchanged.
//! The superseded `tests_072_wave2_sculk` module is gone
//! (its sculk cases live in live48::sculk::tests; the
//! copper-bulb/observer asserts stay here). What stays
//! in this file is only the redstone-graph sculk
//! behaviour: sensor strong-power face, live-only
//! `set_source` power, piston-immovable rows. Still
//! owed elsewhere for sculk gameplay (live48::sculk
//! header SS3-4): the generic `HorizonBridge` level door
//! in block_tick.rs and server vibration emission /
//! sensor scan / shrieker+catalyst call sites -- none
//! of that is claimed here.
//!
//! BH wave5 sync-contract lane (2026-12-16, this file
//! only; still NOT live, no phone claim): the lever ->
//! piston chain is one contract -- a real [`LeverEdge`]
//! (same-state calls produce none) is the only lever
//! broadcast/click/TNT trigger, and the piston move it
//! causes is claimed once via
//! [`RedstoneEngine::take_moving_block_syncs`], exactly
//! one record carrying a cue key. The moving-block BE
//! wire is capture-needed and now type-enforced:
//! [`MovingBlockSync`] carries
//! `be_wire: MovingBlockBeWire::CaptureNeeded` and NO
//! placeholder view (`placeholder_view()` is `None`,
//! no placeholder constructor exists in this module),
//! so the coordinator cannot write
//! `minecraft:moving_block` -- and hide the carried
//! block -- before the BE shape is captured
//! (MOVING_BLOCK_SYNC_SPEC SS3). Capturing it means
//! adding a payload variant to [`MovingBlockBeWire`]
//! with the captured field names, never inventing them.
//! Sculk stays single-owner: re-exports from
//! `crate::live48::sculk` only, pinned by a type-identity
//! test below; no local sculk definitions return.
//!
//! BH wave6 production-path audit (2026-12-16, this
//! file only; log2 = /tmp/bh-test-full2.log: all 67
//! `redstone::` tests pass there, the 36 failures are
//! other files -- nothing to fix here from that log,
//! and no test was weakened). Production today runs
//! the NATIVE graph (no `attach_horizon` call in
//! server.rs; the bridge is attach-ready only), lever
//! placement uses `lever_direction_for_placement`,
//! repeater/comparator clicks flip state +
//! `notify_block_changed` -> `on_block_changed` ->
//! diode delay/lock, and `tick_block_engines` calls
//! `redstone.tick` every tick, so piston moves fire
//! from the delay scheduler in production. Three
//! in-file production bugs fixed: (a) repeater
//! turn-off was cancelled on input return, so a
//! fall-return-fall inside the delay turned off a
//! full delay late -- now Horizon fire-time re-read
//! via `repeater_want`; (b) a sticky<->plain piston
//! swap at the same facing inside the 2-tick window
//! coalesced onto the old kind's queued move and the
//! fire guard dropped it, leaving the replacement
//! unmoved until a later notify -- the sticky tag now
//! drops the queue like the facing tag; (c) lever
//! `set_source` carried an asymmetric override
//! (15 powered an off lever past a hand toggle-off,
//! 0 could not turn an on lever off, pulse expiry
//! never flipped `open_bit`) -- `open_bit` is now
//! canonical on both paths and expiry flips it.
//! BH wave7 production-caller audit (2026-12-16, this
//! file only, NO cargo run in this lane, no phone
//! claim): the wave6 owed server swap HAS landed --
//! re-read in server.rs, not assumed. Live callers:
//! lever placement `lever_direction_for_placement`,
//! lever click `toggle_lever` (edge drain + priority
//! UpdateBlock + `random.click` at `click_center` /
//! `click_pitch` + TNT prime on rising only, no
//! second notify), repeater click flips
//! `repeater_delay` and comparator click flips
//! `output_subtract_bit`, both via
//! `set_block_state_int` -> `notify_block_changed`
//! -> `on_block_changed` (diode delay/lock/mode),
//! diode/piston placement facing in the placement
//! states, `notify_block_changed` ->
//! `redstone.on_block_changed`, `RedstoneNotify`
//! effect -> same, `tick_block_engines` ->
//! `redstone.tick` every tick then
//! `take_moving_block_syncs(now)` same-tick (cue
//! deduped on `cue_key`, non-source records read
//! for `placeholder_view`, still `None`), plate
//! occupancy -> `plate_update`, trapped-chest lid
//! -> `set_source`, note click -> `note_click`,
//! hopper lock reads `input_power`, and
//! block_tick support checks call
//! `lever_attached_offset` / `button_attached_offset`.
//! Production still runs the NATIVE graph: no
//! production `attach_horizon` / `try_attach_horizon`
//! call exists outside tests, so Horizon diode /
//! piston timing is attach-ready, not live.
//! Gaps found and fixed in this file: (a) container
//! CONTENTS changing (chest/hopper/furnace item
//! moves, inventory stack requests) never notified
//! redstone -- server's dirty-container drain only
//! re-syncs viewers -- so a comparator behind a
//! container kept its stale output until an
//! unrelated block notify. Discovered comparators
//! with a container/analog input are now tracked
//! (`comparator_analog`) and polled in `tick` /
//! `tick_horizon`: a changed reading recomputes
//! that comparator, so its output follows contents
//! within one tick + the 2-tick comparator delay,
//! direct or through one conductor.
//! [`RedstoneEngine::on_container_changed`] is the
//! immediate-notify entry point for the coordinator
//! (owed below); the poll is the safety net for
//! every contents path that does not call it.
//! Undiscovered comparators (never recomputed /
//! notified since engine start, e.g. chunk-load
//! bulk) are not polled -- same discovery limit as
//! `daylight_cells`. (b) `LeverEdge::click_pitch`
//! was 0.8/0.6 (old server values); Horizon
//! `lever_pull` is 0.6 on / 0.5 off, volume 0.3 --
//! now Horizon values, Bedrock `random.click` name
//! kept at the caller. (c) breaking/replacing a
//! piston left `is_piston_extended` reporting the
//! old extended state for a non-piston cell; the
//! cache is now cleared on that notify.
//!
//! BH wave8 never-fires reconciliation (2026-12-16,
//! this file only, NO cargo in this lane): TEST4 tail
//! panicked in `bh_live_broken_or_replaced_piston_
//! never_fires` -- its sticky->plain half still pinned
//! the pre-wave6 behaviour (replacement never moves),
//! contradicting wave6 (b) + the facing-replacement
//! tests (identity-tag drop + fresh schedule from the
//! replacement tick). No code change and no weakening:
//! the test now pins strictly more -- broken piston
//! queue dropped, old sticky move dead at its t=2 due
//! tick, exactly one fresh plain move due t=3 extending
//! with the plain arm and one sound, and a SILENT
//! (un-notified) sticky->plain swap still never firing
//! via the fire guard's sticky tag.
//!
//! BH wave9 entity-push lane (2026-12-16, this file
//! only, NO cargo, no phone claim): the wave8 test
//! reconciliation above already landed from a
//! parallel lane and is kept as-is. Entity push
//! moved one step closer to live: a claimed
//! [`MovingBlockSync`] now answers
//! `progress_at` / `entity_push_amount_at` /
//! `entity_displacement_at` (limiter-capped vector)
//! / slime `bounce_velocity` for the ticks AFTER
//! the claim, recomputing progress from
//! `started_tick` -- before, the claim drained the
//! descriptors and the frozen claim-time progress
//! pair left the coordinator nothing to push with
//! on ticks +1/+2, which is when the push happens.
//! Still owed in server.rs: retaining syncs and
//! applying the displacement (owed 4 below).
//!
//! BH wave10 entity-push continuation (2026-12-16,
//! this file only, NO cargo, no phone claim): the
//! coordinator loop wave9 left manual is now one
//! call -- [`piston_entity_push`] over the retained
//! syncs (dim-filtered, one limiter across every
//! record, slime bounce only from a record that
//! actually displaced the entity, so a clear or
//! limiter-exhausted slime cannot bounce a bystander)
//! plus [`retain_active_moving_block_syncs`] for the
//! retain-until-landing bookkeeping (kept through
//! the landing tick, which still pushes; dropped
//! after). [`MovingBlockSync::offset_at`] recomputes
//! the interpolation corner past claim time like
//! `progress_at` already did, and the raw
//! [`MovingBlock::entity_push_amount`] gained the
//! sync record's time guard (zero at/before start
//! and after landing; before, it asked Horizon with
//! progress == previous_progress outside the move
//! window). `bh_live_broken_or_replaced_piston_
//! never_fires` re-verified by hand trace this lane:
//! broken -> forget drops queue; sticky->plain WITH
//! notify -> identity drop + fresh plain move due
//! replacement+2, old move dead at its due tick;
//! silent swap -> fire-guard sticky tag, never
//! fires. No test weakened, no code change needed
//! there. Still owed: server.rs retaining + applying
//! (owed 4) and the captured moving-block BE wire.
//!
//! BH wave11 honey/base entity lane (2026-12-16,
//! this file only, NO cargo, no phone claim): the
//! two Horizon entity paths wave9/10 still lacked
//! are wired into the batch -- honey
//! `moveStuckEntities` (standing, push-pull
//! entities dragged the progress delta via
//! Horizon `sticky_area` / `sticky_entity_selected`,
//! honey top 15/16) and retracting-source
//! `fixEntityWithinPistonBase` (entity stuck
//! inside the base cell dragged out along the
//! facing when the collided sweep missed it), both
//! through the one per-entity limiter.
//! [`piston_entity_push_ctx`] takes the
//! [`PistonEntityContext`] (on-ground / supported
//! / push-pull) honey needs; the wave10
//! [`piston_entity_push`] delegates with an
//! airborne context, so its behaviour is
//! unchanged. The batch now also shifts the
//! entity box by each displacement before the
//! next record/phase reads it (vanilla moves the
//! entity between moving blocks; re-reading the
//! stale box double-counted grazes). Still owed:
//! server retaining + applying (owed 4, now with
//! context) and the captured BE wire.
//!
//! BH wave12 piston neighbour/state lane (2026-12-16,
//! this file only, NO cargo, no phone claim): a piston
//! move now notifies EVERY changed cell, not just each
//! moved block's destination -- vacated from-cells,
//! destroyed breakable cells, the arm cell and the
//! piston base itself (its extended state changed) --
//! deduped, after the container-move `Custom` effects,
//! so an observer watching the cell a block left (or
//! the base/head) pulses and devices beside a vacated
//! cell recompute instead of keeping stale power.
//! Engine state that belongs to a moved block follows
//! it (live-only source signal + pulse expiry -- the
//! `SourceOff` pending retargets too -- note pitch,
//! daylight registration, previous input power for
//! edge detection, piston-extended cache), snapshotted
//! before any cell is cleared so a pushed chain cannot
//! clobber the next block's state; destroyed cells and
//! stale destination state are cleared so a replacement
//! block never inherits them. Observer pulse state is
//! deliberately NOT transferred: a moved observer
//! pulses fresh via its destination notify. Position-
//! based scheduled ticks (dispenser/lamp) stay at their
//! cell, vanilla-style. The vacated-cell notify no
//! longer deletes a pushed piston's own unclaimed
//! moving-block descriptors (it moved, it was not
//! broken).
//!
//! BH wave13 piston build-limit lane (2026-12-16,
//! this file only, NO cargo, no phone claim): the
//! native resolver had no Y bound, so a piston at
//! the build limit extended its arm out of the
//! world (overworld y=319 facing up wrote the head
//! at y=320, y=-64 facing down at y=-65) and a
//! block pushed across the limit was deleted from
//! its cell and written out of range. Horizon
//! `is_pushable` (pistons.rs) refuses cells
//! outside `min_y..max_y` and a push across either
//! limit; harmonised here in `collect_push` with
//! the Bedrock dimension ranges the bridge already
//! uses (overworld -64..320, nether 0..128, end
//! 0..256): the arm cell / a destination cell out
//! of range jams the move (blocked-extension retry
//! in `fire_due_piston_moves` then applies as for
//! any immovable), an adhesion neighbour out of
//! range simply does not stick, and a sticky pull
//! whose target is out of range pulls nothing
//! while the retract itself still fires. Live
//! caller unchanged: server `tick_block_engines`
//! -> `redstone.tick` -> `fire_due_piston_moves`
//! -> `piston_set` -> `collect_push`.
//!
//! BH wave14 door-half lane (2026-12-16, this file
//! only, NO cargo, no phone claim): a door is one
//! device over two cells and vanilla powers it when
//! EITHER half receives power, but each half was
//! evaluated on its own input -- the unpowered half
//! could close what the powered half opened (iron
//! doors, level-driven, on any recompute where node
//! order ran the powered half first), and cutting
//! power to one half closed a wooden door still
//! powered through the other. The edge/level test
//! now uses both halves' combined input and combined
//! previous input, writes from a fresh view (the
//! other half may have synced this cell already this
//! recompute), and finds the other half by opposite
//! `upper_block_bit` with a same-kind vertical
//! fallback for corrupt bits. [`is_door`] also stops
//! `*_trapdoor` matching the `_door` suffix, which
//! synced a stacked same-kind trapdoor as a door
//! half. Live caller unchanged: server
//! `notify_block_changed` -> `on_block_changed` ->
//! `recompute_depth` device arm.
//!
//! BH wave15 adapter facing/AABB lane (2026-12-16,
//! this file only, NO cargo, no phone claim):
//! docs/ADAPTER_ADOPTION_MAP.md SS4 applied after
//! re-verifying exactness against both bodies, not
//! the map's word -- `horizon_direction` ->
//! `bedrock_facing_direction` (negative / >=6 / >i32
//! all fold east in both), `horizon_direction_id` ->
//! `bedrock_facing_id` (discriminant = `Direction::ALL`
//! index, declaration order checked in horizon-core),
//! `facing_int_from_dir` inner lookup and
//! `normalize_facing_int` likewise, lane names kept
//! for their many callers. The three production
//! `Aabb::new(Vec3::new(min), Vec3::new(max))` sites
//! (honey drag, fix-within-base, collided amount --
//! the map listed one, line drift hid two) ->
//! `bedrock_aabb`, whose body is that constructor
//! verbatim; `Aabb::unit_cube` has no adapter form
//! and stays, as does the `Aabb`/`Vec3` import.
//! `horizon_aabb_bounds` / `HorizonAabb` re-export:
//! no redstone site, not force-fitted. Pinning test
//! strengthened with corrupt-id extremes (i64::MIN/
//! MAX, >i32) -- nothing weakened.
//!
//! BH wave16 powered-rail axis lane (2026-12-16,
//! this file only, NO cargo, no phone claim): rail
//! power propagation leaked to all four horizontal
//! directions at dy -1/0/+1, so a golden/activator
//! rail powered perpendicular rails beside the line
//! and rails floating a block above the track.
//! Horizon `powered_rail_find` (rails.rs) searches
//! only the two exits of the rail's own shape: flat
//! exits check same level + one below, an ascending
//! rail's high exit checks one up with NO below
//! check, and a neighbour whose axis is perpendicular
//! (NS/ascN/ascS vs EW/ascE/ascW) never conducts.
//! [`rail_power_exits`] is that table in Bedrock
//! `rail_direction` ids (0 NS, 1 EW, 2 ascE, 3 ascW,
//! 4 ascN, 5 ascS; curve/corrupt ids have no exits --
//! powered rails cannot curve, so they conduct
//! nowhere instead of leaking). The 8-rail reach and
//! same-type-only rule are unchanged. Network
//! collection now also follows rail exits, so a
//! slope chain's diagonal next rail is collected
//! (before, it was only reached if some other node
//! happened to neighbour it). Live caller unchanged:
//! server `notify_block_changed` ->
//! `on_block_changed` -> `recompute_depth` rail arm.
//!
//! BH wave17 cardinal-name adapter lane (2026-12-16,
//! this file only, NO cargo, no phone claim): the
//! step-4 residual wave15 left is closed --
//! [`direction_from_cardinal`]'s local name match is
//! swapped to the adapter's strict
//! `horizon_direction_from_name` plus the east fold
//! kept in the lane wrapper, after re-verifying
//! exactness against both bodies (adapter name table
//! is down/up/north/south/west/east; `east`, `None`,
//! bogus, upper-case and empty all folded east before
//! and still do). Live callers unchanged:
//! `dir_from_cardinal` (repeater/comparator output,
//! observer/dispenser facing reads), `torch_attached`,
//! `lever_attached_offset`. Pinning test strengthened
//! with the full name table + corrupt spellings --
//! nothing weakened. `horizon_adapter.rs`'s header
//! still calls this helper not-swapped / zero-caller;
//! that doc update is the adapter lane's, not edited
//! here.
//!
//! BH wave18 cell-identity lane (2026-12-16, this
//! file only, NO cargo, no phone claim): per-cell
//! engine state no longer outlives its block kind.
//! A live `source_signal` (target/sculk/trapped
//! chest/...) used to be returned by `source_out`
//! for ANY block later sitting at the cell, so
//! breaking a powered target and putting stone
//! there left the stone emitting 15 until (or, for
//! a held source with no pulse, past) expiry;
//! [`source_signal_owner`] now gates the override
//! to the kinds `set_source` legitimately drives.
//! `on_block_changed` likewise drops the caches
//! whose owner kind is gone (source signal +
//! SourceOff, torch on/want + toggle, LampOff,
//! plate signal, observer pulse, diode output,
//! wire power, daylight/repeat registration, note
//! pitch) -- torch burnout history stays, it is
//! position-based in vanilla (wave12) -- and the
//! tick fire guards re-check kind for silent swaps
//! (torch/source/plate expiry never write state
//! onto a replacement block). Two edge truths
//! fixed with it: a lit lamp that regains power
//! cancels its pending LampOff, so a second power
//! loss gets the full 4 ticks instead of inheriting
//! the first loss's deadline; and dispenser/
//! dropper/crafter rising edges read the canonical
//! `triggered_bit`, so a fresh engine recomputing
//! an already-triggered powered dispenser (chunk
//! reload / structure) does not refire it.
//!
//! BH wave19 edge-identity lane (2026-12-16, this
//! file only, NO cargo, no phone claim): the cached
//! previous input had no owner, so a powered lamp
//! broken and replaced (direct swap, or via an air
//! notify wave18 deliberately kept the cache
//! through) by a dispenser / TNT / note block /
//! bell / impulse command block read prev > 0 and
//! never fired, although Horizon fires all of
//! those on placement into power
//! (`dispenser_neighbor_changed`: trigger &&
//! !triggered; `tnt_check`: level; note/bell:
//! powered-bit edge). `input_power` now carries
//! its owner kind ([`input_power_owner`], lit/
//! unlit and powered/unpowered renames normalised
//! to one family), the previous-input read is 0
//! for any other kind, `on_block_changed` drops a
//! mismatched cache, and the owner follows piston
//! moves / clears with the value. The dispenser
//! arm also drops the cached-edge gate entirely:
//! canonical `triggered_bit` alone decides (wave18
//! already made it the truth), so a fresh
//! untriggered dispenser swapped in for a triggered
//! one at a powered cell fires at +4, while an
//! already-triggered one still never refires.
//!
//! BH wave20 wire-pointing lane (2026-12-16, this
//! file only, NO cargo, no phone claim): the known
//! limit carried since lane11 is closed, and the
//! vertical rule it rested on was inverted -- wire
//! weakly powers the block BELOW it (dust on top of
//! a lamp/piston/hopper now drives it) and never
//! the block above (a lamp floating over dust stays
//! dark); Horizon `wire_signal`'s Direction::Down
//! runs from receiver toward wire, lane11 read it
//! backwards. Horizontally wire powers only the
//! directions it points into
//! ([`wire_points_toward`]: Horizon
//! `wire_connecting_side` / extension rules
//! harmonised with Bedrock's bend toward mechanism
//! components, repeater axis / observer output
//! faces kept, unconnected wire points all four
//! ways -- no Java dot). A conductor wire points
//! into or sits on is WEAKLY powered (the old
//! header said "strongly", also wrong): it now
//! activates adjacent mechanism components and
//! diode inputs through the new weak map in the
//! relaxation, but never powers wire and never
//! chains conductor-to-conductor, so dust into a
//! block lights the lamp beyond it while dust
//! beyond that block stays dark. A straight line
//! beside a plain block no longer leaks into it
//! (a repeater behind that block stays off), while
//! a lamp/piston beside the line still powers via
//! the Bedrock bend. `cell_input` of an air cell is
//! 0, so a diode no longer reads wire through an
//! air gap. Comparator side (control) reading is
//! unchanged: a weakly powered side conductor does
//! not subtract, per Horizon
//! `control_input_signal`. Live caller unchanged:
//! server `notify_block_changed` ->
//! `on_block_changed` -> `recompute_depth`.
//!
//! BH wave21 canonical-device-state lane
//! (2026-12-16, this file only, NO cargo, no phone
//! claim): devices whose Bedrock state already
//! carries their powered truth now read and sync
//! that state instead of the cached previous input
//! alone, the same rule wave18 applied to the
//! dispenser's `triggered_bit`. A bell's
//! `toggle_bit` is its powered state (the bridge
//! maps it to Horizon `powered`): the bell arm
//! syncs it every recompute and rings only on the
//! toggle_bit 0->1 edge, so a structure/chunk-
//! loaded powered bell no longer re-rings on a
//! fresh engine and a powered bell's state no
//! longer stays 0 on the wire. An observer's
//! `powered_bit` syncs to its live pulse window
//! in recompute, so a stale powered_bit on a
//! structure-placed observer clears instead of
//! sticking at 1 with no output. Tripwire-hook
//! and detector-rail arms read `source_out`
//! (override or flipped-state fallback) instead
//! of only `source_signal`, so a coordinator
//! flipping `powered_bit` / `rail_data_bit`
//! directly is no longer overwritten back to 0
//! by the same recompute that should honour it.
//! Daylight detectors refresh their
//! `redstone_signal` from the last tick's time
//! during network collection, before wire
//! relaxation, so a freshly placed detector
//! drives its wire on the placement recompute
//! instead of up to 20 ticks later at the
//! periodic refresh (which stays, for time
//! moving under an untouched detector).
//!
//! BH wave22 comparator-schedule lane
//! (2026-12-16, this file only, NO cargo, no phone
//! claim): piston/rail/comparator re-audited
//! against Horizon `pistons.rs` / `rails.rs` /
//! `redstone.rs` -- piston collect/adhesion/pull
//! and powered-rail exits/reach already match;
//! the comparator's pending output did not. It
//! was cancelled outright when the desired output
//! returned to the current one, so an input that
//! dropped and returned inside the 2-tick delay
//! restarted the full delay from the return.
//! Horizon never cancels a scheduled diode tick:
//! `diode_check_tick_on_neighbor` simply does not
//! schedule when output already matches, the
//! tick queue's first schedule for a
//! type/position wins irrespective of timing, and
//! `comparator_refresh` recalculates at fire
//! time -- so the return still fires on the
//! ORIGINAL due tick, and a drop that stays
//! dropped fires a no-op refresh, never a
//! phantom pulse. The pending value is now
//! rewritten latest-wins even when it equals the
//! current output (the same rule wave6 gave the
//! repeater's scheduled turn-off); only a
//! comparator with nothing scheduled and nothing
//! to change stays unscheduled. Live caller
//! unchanged: server `notify_block_changed` ->
//! `on_block_changed` -> `recompute_depth` ->
//! `diode_update`, fired by `redstone.tick`.
//!
//! BH wave23 target-rehit lane (2026-12-16, this
//! file only, NO cargo, no phone claim): the
//! supervisor's B9 failing test
//! (`bh_live_broken_or_replaced_piston_never_fires`,
//! full4) is no longer true on disk -- wave8
//! reconciled it and wave10 hand-traced it (see
//! above); re-traced this lane, no code change
//! needed there and the test was not weakened.
//! The one real bug fixed instead: a target
//! re-hit inside its pulse window. Horizon
//! `target_projectile_hit` only calls
//! `setOutputPower` when no reset tick is
//! scheduled, so a second hit changes neither
//! strength nor reset tick; `set_source`'s
//! generic re-press path did both (latest signal
//! won, expiry extended). A pulsed re-hit on a
//! still-live target is now swallowed whole in
//! `set_source`; explicit clear / non-pulsed set
//! still apply, buttons keep re-press-extends.
//! Live caller unchanged: whoever reports target
//! hits via `set_source` (signal/pulse from
//! [`target_signal`] / [`target_pulse_ticks`]).
//!
//! BH wave24 piston container-relocate lane
//! (2026-12-16, this file only, NO cargo, no phone
//! claim): a pushed chest/furnace/hopper moved its
//! BLOCK but nothing owned moving its CONTENTS --
//! `apply_moves` emitted an untyped
//! `Effect::Custom { pos: from, payload: facing }`
//! for EVERY moved block (stone included) and
//! server.rs's `Custom` arm handles only the
//! composter payload, so payloads 0..=5 (and the
//! command-block 1001) fell through silently: the
//! container entity stayed keyed at the vacated
//! cell, its contents stranded / re-opened under
//! whatever landed there. The relocate surface is
//! now typed and container-only:
//! [`is_piston_container_block`] (the pushable
//! subset of containers.rs `ContainerKind::
//! from_block`; immovable ender chest / beacon /
//! jukebox / grindstone / enchanting table and
//! breakable shulker / sign / bed / banner /
//! decorated pot / campfire never relocate, they
//! jam or break as before), one
//! [`PistonContainerRelocate`] per moved container
//! recorded in a claimable queue
//! ([`RedstoneEngine::take_piston_container_relocates`],
//! batch-tagged per piston move, NEVER pruned or
//! cleared on attach/detach -- dropping one
//! strands contents, unlike a landed moving-block
//! descriptor), and the `Custom` effect now fires
//! only for those blocks, still before the
//! changed-cell `RedstoneNotify`s, decodable via
//! [`PistonContainerRelocate::from_effect`] /
//! [`piston_container_relocate_batches`] for a
//! coordinator that only sees effects.
//! [`apply_piston_container_relocates`] is the
//! chain-safe rekey: snapshot-remove every source
//! before inserting any destination, so two
//! chests in a pushed chain cannot overwrite each
//! other, a missing source materialises nothing,
//! and a stale destination entity is returned to
//! the caller instead of being silently dropped.
//! NOT live until server.rs wires owed 5 below;
//! contents following a piston is not claimed.
//! Native path only, like the moving-block
//! descriptors: while the Horizon bridge owns
//! piston events no relocate is recorded here, so
//! attaching it needs the same rekey fed from
//! Horizon's piston move, not silence.
//!
//! BH wave25 plate-check-cadence lane
//! (2026-12-16, this file only, NO cargo, no phone
//! claim): a pressure plate's re-check was anchored
//! to the LAST occupancy report, not the press.
//! Horizon `entity_inside` calls
//! `plate_check_pressed` only when the plate signal
//! is 0 (the press), which schedules the re-check
//! 20 ticks out (10 weighted); the scheduled tick
//! re-reads occupancy and only then reschedules.
//! The coordinator here re-reports occupancy EVERY
//! tick while occupied, and `plate_update` pushed
//! `plate_until` to report+20 each time -- so
//! stepping off 19 ticks after pressing kept the
//! plate powered ~19 ticks too long, and a weighted
//! plate's strength changed instantly mid-window
//! instead of at the 10-tick check. `plate_until`
//! is now the anchored check tick: reports inside
//! the window only record occupancy
//! (`plate_last_report`), a report at/after the
//! check applies the latest signal and re-anchors,
//! and tick expiry at the check clears a plate
//! whose last report predates the window's end.
//! One honest boundary: the coordinator runs
//! `redstone.tick` BEFORE the same tick's occupancy
//! report, so a plate reported occupied on the
//! tick before its check is not cleared at the
//! check (that would flicker off/on and refire
//! edge devices if still occupied) -- it clears
//! one tick later if the check tick brought no
//! report. Live caller unchanged: server occupancy
//! scan -> `plate_update`, `tick_block_engines` ->
//! `redstone.tick`.
//!
//! BH wave26 attached-face strong-power lane
//! (2026-12-16, this file only, NO cargo, no phone
//! claim): `strong_into` knew the attached face of
//! lever/button/plate and the strong faces of
//! target/sculk/detector/trapped-chest, but not
//! tripwire hook or lightning rod -- both weakly
//! powered every neighbour through `power_into`
//! yet strongly powered nothing, so a conductor
//! on their attached face never fed the wire
//! behind it (and a comparator beside that face
//! read no control input). Horizon notifies
//! exactly that attached cell for both
//! (`tripwire_hook_notify`: hook cell + the cell
//! opposite its facing; `lightning_rod_update_
//! neighbors`: the cell opposite its facing),
//! the same attached-cell pattern as
//! `attached_update_neighbours` for lever/button,
//! whose direct signal is the attached face only.
//! Both now strongly power only their attached
//! cell ([`tripwire_hook_attached_offset`] from
//! Bedrock `direction` 0=south/1=west/2=north/
//! 3=east facing, support opposite;
//! [`lightning_rod_attached_offset`] opposite
//! `facing_direction`); every other face stays
//! weak-only, so no new through-wall leak. Live
//! caller unchanged: `on_block_changed` /
//! `set_source` -> `recompute_depth` relaxation
//! -> `strong_into`.
//!
//! BH wave27 note-block above-cell lane
//! (2026-12-16, this file only, NO cargo, no phone
//! claim): Horizon `note_play` sounds only when the
//! instrument works above the block (a mob/custom
//! head sitting on it) or the cell above is AIR --
//! any other block above muffles it, solid or not.
//! The native arm muffled only on a SOLID block
//! above, so wire / a torch / carpet / water over a
//! note block still played, and a head above merely
//! unblocked the below-block instrument instead of
//! supplying its own (zombie head over stone played
//! basedrum, never zombie). [`note_play_instrument`]
//! is now the single rule (head above wins, else
//! air above -> instrument from below, else
//! muffled) for the redstone rising edge and the
//! click path; `note_blocked_above` keeps its
//! signature for callers but solidity no longer
//! decides. The click path gains
//! `try_note_click` (pitch still cycles when
//! muffled, Horizon tune-then-play; `None` = silent)
//! -- the legacy `note_click` keeps returning an
//! effect for the current server caller, so a
//! muffled hand click still sounds until owed 6
//! below lands; the redstone edge is fixed live.
//!
//! BH wave28 jukebox-source lane (2026-12-16, this
//! file only, NO cargo, no phone claim): a playing
//! jukebox is a redstone power source (strength 15
//! to adjacent wire / repeaters / mechanism
//! components, off when the track ends or the disc
//! is ejected; Horizon `vanilla_signal` routes
//! Class::Jukebox through `block_entity_signal`
//! like a trapped chest, and Bedrock had it first).
//! It was absent here entirely -- not in
//! [`is_source`], so wire never redirected toward
//! it and the network collect skipped it, and
//! `set_source` on it stored an override
//! `source_out` never returned, so even a
//! coordinator reporting playback powered nothing.
//! It is now a weak-only source (no `strong_into`
//! arm: a conductor beside it does not feed wire
//! behind that conductor, and it is no comparator
//! control input) carried live-only like target /
//! sculk -- Bedrock jukebox has no power state to
//! persist, playing-ness is the coordinator's
//! container/track truth ([`jukebox_signal`]).
//! The comparator disc reading is untouched: it
//! still comes from `BlockWorld::comparator_input`
//! and wins over the playing 15 in `reading_at`,
//! so a comparator reads the disc strength even
//! after playback stops, while a repeater behind
//! the jukebox reads the playing 15. The server
//! feeder (owed 7 below) has since landed, so
//! playback powers wire in production; phone
//! verification is still owed, no claim here.
//!
//! BH wave29 set-source lifecycle lane
//! (2026-12-16, this file only, NO cargo, no phone
//! claim): a pulsed `set_source` left its
//! `SourceOff` armed past a later held set or an
//! explicit clear, so the old expiry killed a
//! source the coordinator had since told to stay
//! on (target/jukebox/sculk eject-then-reinsert
//! shape; the lever branch already cancelled, the
//! generic path did not). A held set and a clear
//! (negative signal clamps to a clear) now cancel
//! the pending expiry; a pulsed re-press still
//! extends via `source_until`. Button and observer
//! also sync their canonical truth here, like the
//! lever's `open_bit`: `set_source` flips
//! `button_pressed_bit` on the native path too
//! (before, only the Horizon materialisation did,
//! so an explicit clear left a pressed button
//! powering from its state fallback), and an
//! observer set/clear drives `observer_pulse_until`
//! + `powered_bit` (before, a set powered the wire
//! with `powered_bit` 0 and a clear could not end
//! a watched pulse). The explicit-0 override
//! deliberately still loses to a later hand press
//! / watched pulse for those two kinds: their
//! state, not the override, is canonical.
//!
//! BH wave30 set-source identity lane
//! (2026-12-16, this file only, NO cargo, no phone
//! claim): `set_source` on a cell that is not a
//! [`source_signal_owner`] (air after a trapped
//! chest / jukebox break -- the production
//! break-clear feeder shape -- stone, a torch, a
//! diode) stored an override + kind for that cell,
//! armed a `SourceOff` for a pulsed call, and on
//! the Horizon path materialised a
//! `redstone_signal` state onto the non-source.
//! It is now clear-only there: drop any stale
//! override/kind/expiry (and observer pulse
//! window), write no state, recompute so
//! neighbours depower. The trapped-chest /
//! lectern / jukebox fallback arms in
//! `source_out` also read `source_signal` with no
//! kind check, bypassing the wave18 identity gate
//! on a silent swap (target held, trapped chest
//! put in its place with no notify, wire stayed
//! powered); those arms are now 0 -- a matching
//! kind already returned through the gate above.
//! Daylight detectors leave the owner table:
//! their signal is time-derived and recompute
//! rewrites it from the clock, so a `set_source`
//! clear could never hold (the override 0 lost
//! to the refreshed state) and a held set fought
//! the refresh; the call is clear-only there too
//! and the clock truth reasserts. Pressure
//! plates stay drivable but sync their canonical
//! `plate_signal` + `redstone_signal` state here
//! and at pulse expiry, like the button bit: an
//! explicit clear used to lose to the occupancy
//! fallback and keep the wire powered, and a
//! pulsed set's expiry revived the stale plate
//! signal. Occupancy reports still re-press
//! after a clear, and the anchored plate check
//! does not clear a plate a held `set_source`
//! is driving.
//!
//! BH wave31 live-only identity lane
//! (2026-12-16, this file only, NO cargo, no phone
//! claim): the lightning rod was the one
//! [`source_signal_owner`] with no Bedrock power
//! state (its only state is `facing_direction`)
//! missing from [`source_power_is_live_only`], so
//! `set_source` on the Horizon path materialised
//! an invented `redstone_signal` onto it (and the
//! Horizon pulse expiry wrote `redstone_signal=0`
//! back), while the native path never stripped a
//! stale one -- exactly the target / sculk /
//! jukebox shape waves 18/28/30 closed for those
//! kinds. It is classified live-only now: the
//! override + expiry are the whole carry, a stale
//! `redstone_signal` is stripped on set and on
//! expiry (both tick paths), and no signal value
//! is invented for canonical storage. The
//! live-only kinds also had no `source_out`
//! fallback arm (target / sculk / calibrated /
//! rod returned `None` with no matching override,
//! unlike the trapped-chest / lectern / jukebox
//! 0 arms wave30 pinned): they now read a plain
//! 0 -- a matching kind still returns through
//! the identity gate above, and a sculk phase or
//! a rod facing carries no strength to invent
//! one from.
//!
//! BH wave32 note-family lane (2026-12-16, this
//! file only, NO cargo, no phone claim): the
//! wool -> guitar row and the glass / sandstone /
//! quartz / brick / bamboo family suffixes in
//! [`note_instrument`] (see its inline note).
//!
//! BH wave33 piston canonical-name lane
//! (2026-12-16, this file only, NO cargo, no
//! phone claim): the piston breakable/immovable
//! tables were keyed on Java/legacy spellings
//! the Bedrock registry never emits, so a piston
//! PUSHED blocks vanilla breaks -- `melon` was
//! listed but the canonical name is
//! `melon_block` (piston melon farms moved the
//! melon instead of harvesting it), and the
//! single-name flowers (poppy, dandelion,
//! allium, ...), tall flowers, torchflower /
//! pitcher plant, eyeblossoms, kelp, seagrass,
//! crimson/warped fungus, mangrove propagule,
//! sniffer egg, end rod, resin clump and pale
//! hanging moss matched no `_flower`/`_sapling`
//! suffix and rode the piston intact.
//! `dragon_egg` was missing from the immovable
//! table entirely, so a piston shoved it like
//! stone. Bedrock divergences already pinned
//! stay: candles are pushable here (the wave
//! table test asserts it), shulker boxes break,
//! block-entity blocks push. Live caller
//! unchanged: `fire_due_piston_moves` ->
//! `piston_set` -> `collect_push`.
//!
//! BH wave34 lever lifecycle lane (2026-12-17, this
//! file only, no phone claim): a same-state
//! [`RedstoneEngine::set_lever`] is a held set, so it
//! now disarms an earlier `set_source` pulse expiry
//! (and drops the stale override) even though it
//! still writes/notifies nothing and returns no edge
//! -- before, pulse-on then `set_lever(true)` flipped
//! back off at the pulse due tick, contradicting the
//! wave29 held-set rule. [`lever_with_state`] strips
//! the invented `redstone_signal` mirror (the bridge
//! reads `open_bit`, block_tick lever rows; the
//! mirror is re-added only on the Horizon
//! `set_source`/expiry writes, normalised to the
//! binary 15/0 a lever actually emits -- a partial
//! `set_source(lever, 7)` used to mirror 7 while the
//! native graph powered 15). Native pulse expiry
//! now cleans a lever that is already off (direct
//! state flip inside the window): stale mirror
//! stripped, no 0 override left for a silent
//! replacement to inherit; Horizon expiry likewise
//! drops the override instead of leaving 0. Live
//! caller unchanged: server lever click ->
//! `toggle_lever`, placement ->
//! `lever_direction_for_placement`.
//!
//! BH wave35 analog-clamp lane (2026-12-17, this
//! file only, no phone claim): [`analog_reading`]
//! cast each Bedrock state `i64` to `i32` BEFORE
//! clamping, so a corrupt / out-of-range state
//! wrapped instead of saturating -- a cake with
//! `bite_counter = 2^32` read as uneaten (14), a
//! composter / beehive / respawn anchor / cauldron
//! at `i64::MAX` read 0, and a negative bite read
//! 15, above the uneaten-cake maximum of 14. Each
//! state now clamps in the `i64` domain to its
//! vanilla range before the cast. Live caller
//! unchanged: comparator `reading_at` (and the
//! wave7 input signature) -> [`analog_reading`].
//!
//! BH wave38 diode source-cell lane (2026-12-18,
//! this file only, no phone claim): `reading_at`
//! returned a back-cell source's output only when
//! it was positive; at 0 it fell through to
//! `cell_input`, so the source cell's neighbours
//! leaked into the diode -- an off lever behind a
//! repeater/comparator with a redstone block beside
//! the lever (diagonal to the diode) read 15 and
//! powered it, as if the lever conducted. A source
//! cell is not a conductor in this graph (relevant
//! kinds never enter the strong/weak maps), so its
//! own output, 0 included, is now the reading.
//! Live caller unchanged: `on_block_changed` ->
//! `recompute_depth` -> `diode_update`.
//!
//! Exact server.rs owed (coordinator file, not edited
//! here; grep the anchors, lines drift):
//! 1. Container contents: in the dirty-container
//!    drain (anchor `containers.entities.values()`
//!    `.filter(|e| e.dirty)`) and any contents path
//!    that bypasses it, call
//!    `redstone.on_container_changed(&mut lw,
//!    cpos.dimension, (cpos.x, cpos.y, cpos.z),
//!    total_ticks, &mut effects)` with the usual
//!    EngineWorld+LightWorld, drain `ew.changed`
//!    like `notify_block_changed`, then
//!    `apply_block_effects`. Until then the tick
//!    poll above covers discovered comparators
//!    one tick later; do not remove the poll when
//!    wiring this, it also covers analog state
//!    changes with no notify.
//! 2. Comparator click sound: the comparator arm
//!    of BlockInteract::Redstone flips the mode
//!    silently. Horizon `interact.rs` comparator
//!    use plays the click at volume 0.3, pitch
//!    [`comparator_click_pitch`] of the NEW mode
//!    (subtract 0.55, compare 0.5). Repeater click
//!    has NO sound in Horizon (delay cycle only) --
//!    do not add one. Bedrock sound name is the
//!    caller's existing `random.click` convention.
//! 3. Duplicate lever interact: `toggle_lever` is
//!    always an edge, so a duplicated interact
//!    packet flips twice (two clicks, TNT prime on
//!    the first on-edge). Dedup belongs at the
//!    interact layer (per-player identity /
//!    position+tick window, fully silent drop);
//!    do not add a same-tick guard inside
//!    `toggle_lever` -- two players / a fast legit
//!    re-toggle in one tick must not be swallowed.
//! 4. Piston animation + entity push: moving-block
//!    BE wire is still capture-needed
//!    (`placeholder_view()` is `None` by type; the
//!    world write is an instant teleport + cue).
//!    Entity push is coordinator-ready in-file
//!    (BH wave9): in `tick_block_engines`' moving-
//!    block claim (anchor
//!    `take_moving_block_syncs(now)`), RETAIN every
//!    claimed record (source and pushed alike, not
//!    just cue sources) in a server list, prune it
//!    each tick with
//!    `retain_active_moving_block_syncs(&mut list,
//!    now)`, and for every entity call
//!    `piston_entity_push_ctx(&list, entity_dim,
//!    now, box_min, box_max, vel,
//!    PistonEntityContext { on_ground,
//!    supported_by_piston, push_pull },
//!    &mut entity_limiter)` (wave11: honey drag
//!    needs the context; plain
//!    `piston_entity_push` is the airborne form,
//!    superseding the wave10 call)
//!    with one `PistonEntityLimiter` stored per
//!    entity; add `push.displacement` to the entity
//!    position (players included -- Bedrock pistons
//!    push players) and set velocity from
//!    `push.velocity` when `Some`. Until that lands
//!    pistons do
//!    not push entities; the BE half still needs
//!    the captured wire shape first.
//! 5. Piston container relocate (BH wave24): in
//!    `apply_block_effects_depth`'s `Custom` arm
//!    (anchor `COMPOSTER_READY_TICK_PAYLOAD`), a
//!    payload in 0..=5 is a piston container
//!    relocate -- but do NOT rekey one effect at
//!    a time: a pushed chain's destinations are
//!    the next block's source, so sequential
//!    rekeying overwrites the next container.
//!    Collect the consecutive run first
//!    (`piston_container_relocate_batches` over
//!    the effect slice, or claim the typed queue
//!    with `take_piston_container_relocates` in
//!    `tick_block_engines` beside the moving-
//!    block claim and group by `batch`), then
//!    snapshot-remove all sources from
//!    `containers.entities`, update each moved
//!    entity's own pos field to `to`, insert at
//!    `to`, and close/refresh viewers: an open
//!    container follows its block or closes --
//!    it must not keep editing the vacated cell
//!    -- a displaced stale destination entity is
//!    dropped/closed, never merged, and a double
//!    chest re-pairs at the destination
//!    (`try_pair_chest`) after BOTH halves land.
//!    Relocates precede the changed-cell
//!    `RedstoneNotify`s in the effect stream, so
//!    applying in stream order recomputes
//!    comparators against the moved contents.
//!    Until this lands a pushed container's
//!    contents stay at the old cell (wave24
//!    header); the queue growing unclaimed is
//!    the visible symptom, by design.
//! 6. Note click muffle (BH wave27): switch the
//!    note-block interact arm from `note_click`
//!    (always an effect) to `try_note_click` and
//!    apply the effect only on `Some` -- pitch
//!    cycling already happened inside either way.
//!    Until then a hand click on a muffled note
//!    block (anything but air / a mob head above)
//!    still sounds; redstone-driven notes are
//!    already muffled correctly in-file.
//! 7. Jukebox playback power (BH wave28): LANDED
//!    in server.rs (verified by grep/read
//!    2026-12-16, this lane did not edit it):
//!    `jukebox_playback_signal` drives
//!    `set_source(jukebox_signal(playing),
//!    track_ticks)` and drains changed cells +
//!    effects like `trapped_chest_signal`; hand
//!    insert/eject, dropper insert, the hopper
//!    automation transition snapshot, and the
//!    break clears all call it. Number kept so
//!    older owed-7 references still resolve.
//!    Still owed: EXBY phone verification that a
//!    playing disc powers wire/repeater/hopper
//!    and stops on eject/track end -- no phone
//!    claim is made in this file.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::block_tick::{
    add, dir_pos, horizon_pos, is_rail, pos_dir, BlockView,
    BlockWorld, Effect, Pos, SharedHorizonBridge, TickCtx,
    DIRS4, DIRS6,
};
use horizon_core::geometry::{Aabb, Direction, Vec3};
use horizon_core::neighbour_update::NeighbourUpdate;
use horizon_core::ticks::{ScheduledTick, TickPriority, TickTypeId};

/// Sculk single owner is `crate::live48::sculk` (BH
/// wave4): these re-exports keep the historical
/// `crate::redstone::...` paths (player.rs
/// `ShriekerWarning`, tests) working with no local
/// duplicate definitions left in this file.
pub use crate::live48::sculk::{
    sculk_activation, sculk_sensor_radius, sculk_signal,
    vibration_frequency, vibration_occluded, ShriekOutcome,
    ShriekerWarning, SHRIEKER_COOLDOWN_TICKS,
    SHRIEKER_DARKNESS_RANGE, SHRIEKER_DARKNESS_TICKS,
    SHRIEKER_DECAY_TICKS, SHRIEK_TICKS,
    WARDEN_EXCLUSION_RANGE,
};

/// Bedrock `facing_direction` ids are Horizon `Direction::ALL`
/// order (down, up, north, south, west, east); unknown ids keep
/// the historical east fallback. BH wave15: body swapped to the
/// adapter (docs/ADAPTER_ADOPTION_MAP.md SS4) after exactness
/// was verified against both bodies -- local `ALL.get(v as
/// usize)` + `0..6` filter vs adapter `i32::try_from` +
/// `ALL.get` agree on every `i64` (negative, >=6 and >i32 all
/// fold to east); lane name kept, many callers.
pub fn horizon_direction(v: i64) -> Direction {
    crate::horizon_adapter::bedrock_facing_direction(v)
}
pub fn dir_from_facing_int(v: i64) -> Pos {
    dir_pos(horizon_direction(v))
}
/// Bedrock facing id of a Horizon direction (inverse
/// of [`horizon_direction`]; east = 5 is the fallback
/// id every corrupt-state path here shares). BH wave15
/// adapter swap: `bedrock_facing_id` is the discriminant,
/// and Horizon's declaration order is `Direction::ALL`
/// order (crates/horizon-core geometry), so it equals
/// the old `ALL.iter().position(..)` on all six variants
/// (whose `unwrap_or(5)` was unreachable).
pub fn horizon_direction_id(dir: Direction) -> i64 {
    crate::horizon_adapter::bedrock_facing_id(dir)
}
pub fn facing_int_from_dir(d: Pos) -> i64 {
    // Takes a `Pos`, not a `Direction`, so only the inner
    // lookup swaps to the adapter (BH wave15).
    pos_dir(d)
        .map(crate::horizon_adapter::bedrock_facing_id)
        .unwrap_or(5)
}
/// Cardinal/facing name -> direction, east on anything
/// unknown. BH wave17 adapter swap (the step-4 residual
/// wave15 left): exactness re-verified against both
/// bodies, not the adoption map's word -- the local match
/// mapped north/south/west/down/up to their variants and
/// folded everything else (`east`, `None`, bogus,
/// upper-case, empty) to east; the adapter's strict
/// `horizon_direction_from_name` finds a direction in
/// `Direction::ALL` iff `bedrock_direction_name` equals
/// the input (down/up/north/south/west/east, one name
/// table), so it is `Some` for exactly those six
/// spellings and `None` otherwise, and the east fold
/// stays here in the lane wrapper. Same result for
/// every `Option<&str>`; lane name kept, callers in
/// torch/lever/diode facing paths unchanged.
pub fn direction_from_cardinal(s: Option<&str>) -> Direction {
    s.and_then(crate::horizon_adapter::horizon_direction_from_name)
        .unwrap_or(Direction::East)
}
pub fn dir_from_cardinal(s: Option<&str>) -> Pos {
    dir_pos(direction_from_cardinal(s))
}
pub fn opposite(d: Pos) -> Pos {
    match pos_dir(d) {
        Some(dir) => dir_pos(dir.opposite()),
        None => (-d.0, -d.1, -d.2),
    }
}
fn left(d: Pos) -> Pos {
    // Horizon Vec3 cross: up x d.
    let v = Vec3::new(0.0, 1.0, 0.0)
        .cross(Vec3::new(d.0 as f64, d.1 as f64, d.2 as f64));
    (v.x as i32, v.y as i32, v.z as i32)
}
fn right(d: Pos) -> Pos { opposite(left(d)) }

pub fn is_wire(short: &str) -> bool { short == "redstone_wire" }
pub fn is_torch(short: &str) -> bool {
    matches!(short, "redstone_torch" | "unlit_redstone_torch")
}
pub fn is_repeater(short: &str) -> bool {
    matches!(short, "repeater" | "powered_repeater"
        | "unpowered_repeater")
}
pub fn is_comparator(short: &str) -> bool {
    matches!(short, "comparator" | "powered_comparator"
        | "unpowered_comparator")
}
/// A vanilla piston base by full Bedrock name (bare or
/// `minecraft:`-prefixed): a foreign-namespace block that
/// merely shares the short name is not a piston, so callers
/// pass the view's name, never its short form.
pub fn is_piston(name: &str) -> bool {
    horizon_world::level::pistons::bedrock_piston_sticky(name).is_some()
}
pub fn is_piston_head(name: &str) -> bool {
    horizon_world::level::pistons::bedrock_piston_head_sticky(name).is_some()
}
pub fn is_moving_block(short: &str) -> bool {
    short == "moving_block"
}
/// Normalise a Bedrock `facing_direction` id: 0=down
/// 1=up 2=north 3=south 4=west 5=east; anything else
/// keeps the historical east fallback (same rule as
/// [`horizon_direction`], so tag, head and push
/// direction can never disagree on a corrupt state).
pub fn normalize_facing_int(v: i64) -> i64 {
    // BH wave15: direct adapter pair, exact per
    // [`horizon_direction`] / [`horizon_direction_id`].
    crate::horizon_adapter::bedrock_facing_id(
        crate::horizon_adapter::bedrock_facing_direction(v))
}
/// Facing id of a piston / piston-head view, normalised.
pub fn piston_facing(view: &BlockView) -> i64 {
    normalize_facing_int(view.int("facing_direction", 5))
}
/// Push direction of a piston view (its facing).
pub fn piston_dir(view: &BlockView) -> Pos {
    dir_from_facing_int(piston_facing(view))
}
/// The arm-collision head a piston of this kind/facing
/// extends into the cell in front of it.
pub fn piston_head_view(sticky: bool, facing: i64) -> BlockView {
    BlockView::new(
        horizon_world::level::pistons::bedrock_piston_head_name(sticky),
    )
    .with_int("facing_direction", normalize_facing_int(facing))
}
/// Does `head` belong to `piston`? Horizon
/// `piston_head_fitting_base`: arm kind must match the
/// base kind (sticky arm on a sticky base) AND facings
/// must agree -- either arm facing the same way used to
/// count, so a plain piston read a sticky arm (or a
/// neighbour's arm) as its own extended head.
pub fn piston_head_matches(piston: &BlockView,
                           head: &BlockView) -> bool {
    horizon_world::level::pistons::bedrock_piston_head_matches(
        &piston.name,
        piston_facing(piston),
        &head.name,
        piston_facing(head),
    )
}
/// Sticky kind of a piston / piston-head view.
pub fn piston_sticky(view: &BlockView) -> bool {
    horizon_world::level::pistons::bedrock_piston_sticky(&view.name)
        .or_else(|| {
            horizon_world::level::pistons::bedrock_piston_head_sticky(
                &view.name,
            )
        })
        .unwrap_or(false)
}
/// Cell a piston's arm occupies when extended (the
/// head cell, one step along its facing).
pub fn piston_head_cell(pos: Pos, view: &BlockView) -> Pos {
    add(pos, piston_dir(view))
}
/// Head view belonging to this piston view (kind +
/// facing), for a coordinator syncing the arm cell
/// without re-deriving either.
pub fn piston_head_view_of(piston: &BlockView) -> BlockView {
    piston_head_view(piston_sticky(piston),
                     piston_facing(piston))
}
/// No `moving_block` placeholder constructor exists
/// (BH wave5): its registry row carries no states, the
/// carried data lives in the [`MovingBlock`] descriptor
/// / block entity, and the BE wire is capture-needed
/// ([`MovingBlockBeWire::CaptureNeeded`]) -- constructing
/// a placeholder to write before capture would hide the
/// carried block. Capture re-adds it with the payload.
pub fn is_copper_bulb(short: &str) -> bool {
    short.ends_with("copper_bulb")
}
/// A two-cell door (NOT a trapdoor: `*_trapdoor` also
/// ends with `_door`, BH wave14 -- the old suffix test
/// synced a stacked same-kind trapdoor above/below as
/// if it were the door's other half).
pub fn is_door(short: &str) -> bool {
    short.ends_with("_door") && !short.ends_with("_trapdoor")
}
/// Exits a powered/activator rail conducts power through. The table is
/// owned by `horizon_world::level::bedrock_rail_power_exits` (rails.rs),
/// the Bedrock form of Horizon `powered_rail_find`.
pub fn rail_power_exits(rail_direction: i64)
    -> &'static [(Pos, bool)]
{
    horizon_world::level::bedrock_rail_power_exits(rail_direction)
}
/// Axis of a Bedrock `rail_direction`; owned by rails.rs.
pub fn rail_direction_axis(rail_direction: i64)
    -> Option<bool>
{
    horizon_world::level::bedrock_rail_direction_axis(rail_direction)
}
/// Can power conduct between two rail directions? Owned by rails.rs.
pub fn rail_directions_conduct(a: i64, b: i64) -> bool {
    horizon_world::level::bedrock_rail_directions_conduct(a, b)
}
/// Blocks that emit power on their own (state/external driven).
pub fn is_source(short: &str) -> bool {
    matches!(short, "lever" | "redstone_block" | "daylight_detector"
        | "daylight_detector_inverted" | "target" | "tripwire_hook"
        | "sculk_sensor" | "calibrated_sculk_sensor" | "observer"
        | "detector_rail" | "lightning_rod" | "trapped_chest"
        | "lectern" | "jukebox")
        || short.ends_with("_button")
        || short.ends_with("_pressure_plate")
        || is_torch(short) || is_repeater(short) || is_comparator(short)
}
/// Blocks that react to power, by full Bedrock name. The
/// piston arm of the test is namespace-exact (see
/// [`is_piston`]); the rest still read the short form.
pub fn is_device(name: &str) -> bool {
    let short = name.rsplit(':').next().unwrap_or(name);
    matches!(short, "redstone_lamp" | "lit_redstone_lamp" | "hopper"
        | "dispenser" | "dropper" | "tnt" | "noteblock" | "crafter"
        | "bell" | "golden_rail" | "activator_rail"
        | "command_block" | "chain_command_block"
        | "repeating_command_block" | "dragon_head"
        | "piglin_head")
        || is_piston(name) || is_copper_bulb(short)
        || short.ends_with("_door") || short.ends_with("_trapdoor")
        || short == "trapdoor" || short.ends_with("_fence_gate")
        || short == "fence_gate"
}
/// `Effect::Custom` payload for a command-block execution
/// request (impulse rising edge, repeating every powered tick;
/// chain blocks are triggered by their predecessor, not power,
/// so the coordinator drives those). Piston moves use payload
/// 0..=5 (facing), so this cannot collide.
pub const COMMAND_BLOCK_TRIGGER: i32 = 1001;

/// Blocks whose container / block-entity data must
/// follow them when a piston moves them (BH
/// wave24): the pushable subset of containers.rs
/// `ContainerKind::from_block`, mirrored here so
/// the redstone graph needs no containers
/// dependency. Deliberately absent: immovable
/// kinds (ender_chest, enchanting_table, beacon,
/// grindstone, jukebox -- `piston_immovable`
/// jams the move) and breakable kinds (shulker
/// boxes, signs, beds, banners, decorated_pot,
/// campfires -- destroyed with drops, never
/// relocated). Stations with no vanilla block
/// entity (anvil, loom, crafting table, ...) are
/// included: containers.rs still keys an entity
/// for them, and rekeying an absent entity is a
/// no-op, while missing a present one strands it.
pub fn is_piston_container_block(short: &str) -> bool {
    matches!(short, "chest" | "trapped_chest" | "barrel"
        | "furnace" | "lit_furnace"
        | "blast_furnace" | "lit_blast_furnace"
        | "smoker" | "lit_smoker" | "brewing_stand"
        | "hopper" | "dispenser" | "dropper"
        | "anvil" | "chipped_anvil" | "damaged_anvil"
        | "stonecutter" | "stonecutter_block"
        | "cartography_table" | "loom"
        | "smithing_table" | "lectern"
        | "chiseled_bookshelf" | "crafter"
        | "crafting_table")
}

/// One container block a piston move relocated
/// (BH wave24): the coordinator rekeys its
/// container entity `from` -> `to` (same `dim`;
/// pistons never cross dimensions) and updates
/// the entity's own position field. All records
/// of one piston move share `batch` and MUST be
/// applied as a batch (see
/// [`apply_piston_container_relocates`]): in a
/// pushed chain each destination is the next
/// container's source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PistonContainerRelocate {
    pub dim: i32,
    pub from: Pos,
    pub to: Pos,
    /// Travel direction (pull = opposite the
    /// piston facing).
    pub dir: Pos,
    /// Travel facing id 0..=5, the `Custom`
    /// payload this record was / would be emitted
    /// with.
    pub facing: i64,
    /// Moved block short name; `None` when decoded
    /// from a bare effect, which carries no kind.
    pub block: Option<String>,
    /// Piston-move batch id (monotonic per engine;
    /// 0 = decoded from effects, batch unknown --
    /// group consecutive effects instead, see
    /// [`piston_container_relocate_batches`]).
    pub batch: u64,
}

impl PistonContainerRelocate {
    /// Decode the `Effect::Custom` form: payload
    /// 0..=5 is a relocate from `pos` along that
    /// facing. Every other payload (command-block
    /// 1001, composter, ...) and every other
    /// effect is `None`.
    pub fn from_effect(effect: &Effect) -> Option<Self> {
        let Effect::Custom { dim, pos, payload } = effect
        else { return None };
        if !(0..=5).contains(payload) { return None; }
        let facing = *payload as i64;
        let dir = dir_from_facing_int(facing);
        Some(Self {
            dim: *dim, from: *pos, to: add(*pos, dir),
            dir, facing, block: None, batch: 0,
        })
    }
    /// The effect form of this record.
    pub fn to_effect(&self) -> Effect {
        Effect::Custom {
            dim: self.dim, pos: self.from,
            payload: self.facing as i32,
        }
    }
}

/// Group an effect stream's relocates into piston
/// batches (BH wave24): `apply_moves` emits one
/// move's `Custom`s consecutively, before its
/// sound + changed-cell notifies, so a maximal
/// consecutive run of payload-0..=5 `Custom`s is
/// one batch. A coordinator that only sees
/// effects applies each returned batch whole;
/// interleaving other effects ends the batch.
pub fn piston_container_relocate_batches(
    effects: &[Effect],
) -> Vec<Vec<PistonContainerRelocate>> {
    let mut batches: Vec<Vec<PistonContainerRelocate>> =
        Vec::new();
    let mut open = false;
    for effect in effects {
        match PistonContainerRelocate::from_effect(effect) {
            Some(rec) => {
                if !open {
                    batches.push(Vec::new());
                    open = true;
                }
                batches.last_mut().expect("batch just pushed")
                    .push(rec);
            }
            None => open = false,
        }
    }
    batches
}

/// Chain-safe container rekey for one piston batch
/// (BH wave24), over any `(dim, pos)`-keyed map:
/// snapshot-remove EVERY source before inserting
/// ANY destination, so a chain of containers
/// shifts intact instead of each insert
/// overwriting the next source. A source with no
/// entity materialises nothing (its contents were
/// never created; inventing an empty entity would
/// shadow a later real one). A destination still
/// holding an entity that is not itself a source
/// in this batch is stale (its block was pushed
/// away / replaced): it is returned, in batch
/// order, for the caller to close/drop -- never
/// silently merged or leaked. `fix` runs on each
/// moved value with its record before insert, for
/// the entity's own position field.
pub fn apply_piston_container_relocates_with<V>(
    map: &mut HashMap<(i32, Pos), V>,
    batch: &[PistonContainerRelocate],
    mut fix: impl FnMut(&mut V, &PistonContainerRelocate),
) -> Vec<((i32, Pos), V)> {
    let sources: HashSet<(i32, Pos)> = batch.iter()
        .map(|r| (r.dim, r.from)).collect();
    let moved: Vec<(&PistonContainerRelocate, Option<V>)> =
        batch.iter()
            .map(|r| (r, map.remove(&(r.dim, r.from))))
            .collect();
    let mut displaced = Vec::new();
    for (rec, value) in moved {
        let Some(mut value) = value else { continue };
        fix(&mut value, rec);
        let key = (rec.dim, rec.to);
        if let Some(stale) = map.insert(key, value) {
            if !sources.contains(&key) {
                displaced.push((key, stale));
            }
            // A source key overwritten here was
            // already snapshot-removed above, so
            // `stale` can only be a duplicate-
            // destination insert from this same
            // batch -- impossible from collect_push
            // (destinations are distinct), dropped.
        }
    }
    displaced
}

/// [`apply_piston_container_relocates_with`]
/// without a position-field fixup.
pub fn apply_piston_container_relocates<V>(
    map: &mut HashMap<(i32, Pos), V>,
    batch: &[PistonContainerRelocate],
) -> Vec<((i32, Pos), V)> {
    apply_piston_container_relocates_with(map, batch, |_, _| {})
}
fn is_relevant(name: &str) -> bool {
    let short = name.rsplit(':').next().unwrap_or(name);
    is_wire(short) || is_source(short) || is_device(name)
}

/// Does the wire at `pos` point toward horizontal
/// neighbour direction `dir` (BH wave20)? Bedrock
/// pointing, harmonised from Horizon
/// `wire_connecting_side` / `wire_connection_state`
/// with the Bedrock divergence kept: wire bends
/// toward adjacent mechanism components (lamp,
/// piston, dispenser, door, ...) as well as power /
/// transmission components, where Java wire does
/// not. Directional components keep their faces: a
/// repeater connects only on its axis, an observer
/// only on its output side; a comparator connects
/// on every side (back, front and control sides).
/// Plain blocks and air never attract a connection.
/// After the raw connections, Horizon's extension
/// rules apply: with no north/south connection the
/// wire also points east and west, with no
/// east/west connection it also points north and
/// south -- so a single connection forms a straight
/// line through the wire, a corner points only its
/// two arms, and an unconnected wire points all
/// four ways (Bedrock has no Java dot toggle).
/// Slope connections (wire one up/down diagonally,
/// not cut by a solid above the lower wire) count
/// as connections for the extension test.
pub fn wire_points_toward(world: &dyn BlockWorld, dim: i32,
                          pos: Pos, dir: Pos) -> bool {
    if dir.1 != 0 || (dir.0 == 0 && dir.2 == 0) {
        return false;
    }
    let connects = |d: Pos| -> bool {
        let n = add(pos, d);
        let nv = world.block(dim, n);
        let ns = nv.short();
        if is_wire(ns) {
            return true;
        }
        // Diagonal slope wire, Horizon
        // `wire_connecting_side` up/down arms.
        if is_wire(world.block(dim, add(n, (0, 1, 0))).short())
            && !world.is_solid(dim, add(pos, (0, 1, 0))) {
            return true;
        }
        if is_wire(world.block(dim, add(n, (0, -1, 0))).short())
            && !world.is_solid(dim, n) {
            return true;
        }
        if ns == "observer" {
            // Output side only: the wire sits behind
            // the observer, opposite its facing.
            let facing = dir_from_cardinal(
                nv.string("minecraft:facing_direction"));
            return d == facing;
        }
        if is_repeater(ns) {
            let out = diode_output_dir(&nv);
            return d == out || d == opposite(out);
        }
        is_source(ns) || is_device(&nv.name)
    };
    if connects(dir) {
        return true;
    }
    // BH wave39 speed: the extension test needs
    // only the axis perpendicular to `dir` -- an
    // east/west query is decided by north/south
    // connections and vice versa. The old form
    // probed both axes, rechecking `dir` itself
    // on the way; every probe clones up to three
    // `BlockView`s out of the world (neighbour
    // plus both slope cells), and this runs on
    // the wire-to-block power path, so the dead
    // axis was pure per-call waste. Result is
    // identical for every admitted `dir`.
    if dir.0 != 0 {
        !(connects((0, 0, 1)) || connects((0, 0, -1)))
    } else {
        !(connects((1, 0, 0)) || connects((-1, 0, 0)))
    }
}

/// Output direction of a repeater/comparator (cardinal = output).
pub fn diode_output_dir(view: &BlockView) -> Pos {
    dir_from_cardinal(view.string("minecraft:cardinal_direction"))
}
/// Input (back) direction of a repeater/comparator: the cell
/// behind the output side is the only main input.
pub fn diode_input_dir(view: &BlockView) -> Pos {
    opposite(diode_output_dir(view))
}
/// Side directions of a repeater/comparator (comparator
/// control inputs / repeater locking inputs).
pub fn diode_side_dirs(view: &BlockView) -> [Pos; 2] {
    let out = diode_output_dir(view);
    [left(out), right(out)]
}
/// Bedrock `repeater_delay` state, clamped to its 0..=3 range.
pub fn repeater_delay_setting(view: &BlockView) -> i64 {
    view.int("repeater_delay", 0).clamp(0, 3)
}
/// Repeater delay in game ticks: Bedrock setting 0..=3 is
/// 1..4 redstone ticks = 2..8 game ticks.
pub fn repeater_delay_game_ticks(setting: i64) -> u64 {
    2 * (setting.clamp(0, 3) as u64 + 1)
}
/// Comparator delay: 1 redstone tick = 2 game ticks, both modes.
pub const COMPARATOR_DELAY_GAME_TICKS: u64 = 2;
/// Comparator mode: `output_subtract_bit`=1 is subtract,
/// 0 is compare (Bedrock front-torch state).
pub fn comparator_subtract(view: &BlockView) -> bool {
    view.boolean("output_subtract_bit", false)
}
/// Comparator mode-click pitch (Horizon
/// `interact.rs` comparator use: volume 0.3, pitch
/// 0.55 entering subtract, 0.5 entering compare).
/// Pass the NEW mode after the flip. The repeater
/// delay click has no sound in Horizon.
pub fn comparator_click_pitch(subtract: bool) -> f32 {
    if subtract { 0.55 } else { 0.5 }
}
/// Analog (comparator-only) reading of a block's own
/// state, Horizon analog table: copper bulb lit,
/// cake bites, candle cake, cauldron, composter,
/// beehive honey, end-portal eye, respawn anchor
/// charges. `None` = not analog-readable (container
/// contents are separate: `BlockWorld::comparator_input`).
/// Single owner for `reading_at` and the comparator
/// input signature polled in `tick` (BH wave7), so
/// the two can never disagree on what changed.
pub fn analog_reading(view: &BlockView) -> Option<i32> {
    let s = view.short();
    Some(if is_copper_bulb(s) {
        if view.boolean("lit", false) { 15 } else { 0 }
    } else if s == "cake" {
        // BH wave35: clamp the bite count in the
        // i64 domain first -- casting first wrapped
        // 2^32 bites to an uneaten cake, and a
        // negative bite read 15, above the 14 an
        // uneaten cake actually emits.
        let bites = view.int("bite_counter", 0).clamp(0, 7);
        ((7 - bites as i32) * 2).clamp(0, 15)
    } else if s == "candle_cake"
        || s.ends_with("_candle_cake") {
        // Horizon analog table: candle cake reads 14.
        14
    } else if s == "cauldron" {
        // Bedrock 6-level scale -> comparator 0..3
        // (lava 3).
        crate::block_tick::cauldron_comparator(
            // BH wave35: i64-domain clamp (see cake).
            view.int("fill_level", 0).clamp(0, 6) as i32,
            view.string("cauldron_liquid") == Some("lava")
                || view.int("cauldron_liquid", 0) == 1,
        )
    } else if s == "composter" {
        // BH wave35: i64-domain clamp (see cake).
        view.int("composter_fill_level", 0).clamp(0, 8)
            as i32
    } else if s == "beehive" || s == "bee_nest" {
        view.int("honey_level", 0).clamp(0, 5) as i32
    } else if s == "end_portal_frame" {
        if view.boolean("end_portal_eye_bit", false) {
            15
        } else { 0 }
    } else if s == "respawn_anchor" {
        // Vanilla: charges 0..4 -> 0,3,7,11,15.
        // BH wave35: i64-domain clamp (see cake).
        let c = view.int("respawn_anchor_charge", 0)
            .clamp(0, 4) as i32;
        (4 * c - 1).max(0)
    } else {
        return None;
    })
}
/// Output a diode block name already claims, used to seed
/// `diode_out` for structure/chunk-loaded diodes the engine
/// has never ticked. The powered/unpowered NAME is canonical
/// (registry convention) and wins over every state bit: a
/// comparator's `output_lit_bit` is only its front torch,
/// synced FROM the output when a diode output fires, so a
/// mismatched `unpowered_comparator` + `output_lit_bit=1`
/// seeds 0 and `powered_comparator` + `output_lit_bit=0`
/// still seeds powered. A repeater is exact (0 or 15); a
/// powered comparator's strength is not in its Bedrock state,
/// so 15 is a placeholder the first `diode_update` corrects
/// within one comparator delay if the real output differs.
pub fn diode_initial_output(view: &BlockView) -> i32 {
    match view.short() {
        "powered_repeater" | "powered_comparator" => 15,
        _ => 0,
    }
}
/// Pending-output tag for a diode block (see `Pending::aux`).
fn diode_kind_aux(view: &BlockView) -> i32 {
    if is_repeater(view.short()) {
        1
    } else if is_comparator(view.short()) {
        2
    } else {
        0
    }
}
/// Sources whose power has no Bedrock state to persist in:
/// target and jukebox carry no states at all in the state
/// table, a sculk sensor's only signal-adjacent state is
/// `sculk_sensor_phase` (inactive/active/cooldown, not a
/// strength), and a lightning rod's only state is
/// `facing_direction` (BH wave31: it was missing here, so
/// the Horizon path invented a `redstone_signal` for it).
/// Their power lives only in this engine's
/// in-memory `source_signal` / `source_until` maps (see
/// [`RedstoneEngine::set_source`]); writing a
/// `redstone_signal` state onto them would invent a state
/// canonical storage cannot read back.
pub fn source_power_is_live_only(short: &str) -> bool {
    matches!(short, "target" | "sculk_sensor"
        | "calibrated_sculk_sensor" | "jukebox"
        | "lightning_rod")
}
/// Kinds whose output may be carried by the
/// in-memory `source_signal` override (BH wave18):
/// exactly the external sources `set_source`
/// legitimately drives. Anything else at the cell
/// (stone where a powered target was broken, a
/// torch/diode with its own output state, air)
/// must never inherit the override -- before this
/// gate `source_out` returned it for every kind,
/// so a replacement block emitted the dead
/// source's signal. Lever is listed for the
/// pulse-expiry invalidation in `on_block_changed`;
/// its output truth stays `open_bit` (wave6).
/// Daylight detectors are NOT owners (BH wave30):
/// their signal is time-derived and recompute
/// rewrites `redstone_signal` from the clock, so
/// an override could neither hold a set nor a
/// clear against the refresh.
pub fn source_signal_owner(short: &str) -> bool {
    matches!(short, "lever" | "target" | "tripwire_hook"
        | "detector_rail" | "sculk_sensor"
        | "calibrated_sculk_sensor" | "lightning_rod"
        | "trapped_chest" | "lectern" | "observer"
        | "jukebox")
        || short.ends_with("_button")
        || short.ends_with("_pressure_plate")
}
/// Owner family of a cached previous-input reading
/// (BH wave19): the kind whose edge the reading
/// describes. In-place renames are one family (lit
/// lamp, unlit torch, powered/unpowered diode), so
/// their own state flips keep the previous input;
/// every other kind is its own owner, so a
/// replacement device at a powered cell reads
/// previous input 0 and its placement edge fires.
pub fn input_power_owner(short: &str) -> &str {
    match short {
        "lit_redstone_lamp" => "redstone_lamp",
        "unlit_redstone_torch" => "redstone_torch",
        "powered_repeater" | "unpowered_repeater" => {
            "repeater"
        }
        "powered_comparator" | "unpowered_comparator" => {
            "comparator"
        }
        other => other,
    }
}
/// Block a torch is attached to (its input cell).
pub fn torch_attached(pos: Pos, view: &BlockView) -> Pos {
    // Attached block is opposite the lean; top/unknown = standing.
    let lean = match view.string("torch_facing_direction") {
        Some(s @ ("east" | "west" | "north" | "south")) => {
            direction_from_cardinal(Some(s))
        }
        _ => Direction::Up,
    };
    add(pos, dir_pos(lean.opposite()))
}

/// Canonical Bedrock `lever_direction` for a placement click.
/// `face` is the clicked block face (0 down, 1 up, 2 north,
/// 3 south, 4 west, 5 east — the face the lever sits on, pointing
/// away from its support); `player_facing` is the placer's
/// horizontal facing face id (2..=5), which picks the handle axis
/// for floor/ceiling levers. Vanilla: wall lever direction = the
/// face it points out of; floor = down_<axis>, ceiling =
/// up_<axis>, axis east_west when the placer faces east/west.
pub fn lever_direction_for_placement(face: i64,
                                     player_facing: i64)
    -> &'static str
{
    let east_west = matches!(player_facing, 4 | 5);
    match face {
        0 => if east_west { "up_east_west" } else { "up_north_south" },
        1 => if east_west { "down_east_west" }
             else { "down_north_south" },
        2 => "north",
        3 => "south",
        4 => "west",
        _ => "east",
    }
}

/// Offset from the lever cell to the block it is attached to
/// (its support + the only block it strongly powers).
pub fn lever_attached_offset(direction: Option<&str>) -> Pos {
    // Support is opposite the way the lever points out.
    let out = match direction {
        Some(s @ ("north" | "south" | "west" | "east")) => {
            direction_from_cardinal(Some(s))
        }
        Some("up_east_west") | Some("up_north_south") => {
            Direction::Down
        }
        // down_* and unknown/default: floor lever.
        _ => Direction::Up,
    };
    dir_pos(out.opposite())
}
pub fn lever_attached(pos: Pos, view: &BlockView) -> Pos {
    add(pos, lever_attached_offset(view.string("lever_direction")))
}
/// Lever state read back from its view (`open_bit`).
pub fn lever_on(view: &BlockView) -> bool {
    view.boolean("open_bit", false)
}
/// Lever view at a given state: set ONLY `open_bit`,
/// preserve `lever_direction` (and every other
/// canonical state) exactly -- rebuilding the view
/// from defaults is what displaced the lever (072).
/// The one state dropped is the invented
/// `redstone_signal` mirror (BH wave34): a lever has
/// no such Bedrock state, the bridge reads
/// `open_bit`, and preserving a stale mirror let an
/// off lever keep carrying `redstone_signal=15`
/// (or an on lever 0) into canonical storage. The
/// Horizon `set_source`/expiry writes re-add the
/// mirror explicitly where that path wants it.
pub fn lever_with_state(view: &BlockView, on: bool)
    -> BlockView
{
    let mut out = view.clone();
    out.states.retain(|(k, _)| k != "redstone_signal");
    out.set_int("open_bit", on as i64);
    out
}
/// Toggle a lever (see [`lever_with_state`]).
pub fn lever_toggled(view: &BlockView) -> BlockView {
    lever_with_state(view, !lever_on(view))
}
/// One real lever edge, as returned by
/// [`RedstoneEngine::set_lever`] /
/// [`RedstoneEngine::toggle_lever`]: the coordinator
/// broadcasts the priority UpdateBlock + click sound
/// (pitch by `on`) and primes TNT on the rising edge
/// only, exactly once per edge -- a same-state call
/// returns `None` and produces no edge to broadcast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeverEdge {
    pub dim: i32,
    pub pos: Pos,
    /// State after the edge (true = powered).
    pub on: bool,
    /// Attached (strongly powered) cell.
    pub attached: Pos,
    pub tick: u64,
}
impl LeverEdge {
    pub fn rising(&self) -> bool { self.on }
    pub fn signal(&self) -> i32 { if self.on { 15 } else { 0 } }
    /// Click pitch for this edge: Horizon
    /// `lever_pull` (volume 0.3, pitch 0.6 turning
    /// on, 0.5 turning off), harmonised to the
    /// Bedrock `random.click` name at the caller.
    /// The old 0.8/0.6 pair was pre-Horizon server
    /// values (BH wave7).
    pub fn click_pitch(&self) -> f32 {
        if self.on { 0.6 } else { 0.5 }
    }
    /// Click sound position: lever cell centre.
    pub fn click_center(&self) -> (f32, f32, f32) {
        (self.pos.0 as f32 + 0.5, self.pos.1 as f32 + 0.5,
         self.pos.2 as f32 + 0.5)
    }
}
/// Offset from a button cell to its attached block
/// (`facing_direction` = face the button points out of).
pub fn button_attached_offset(view: &BlockView) -> Pos {
    opposite(dir_from_facing_int(view.int("facing_direction", 1)))
}
/// Offset from a tripwire hook cell to its attached
/// (strongly powered) block (BH wave26). Bedrock
/// `direction` is the hook's facing -- the way the
/// string runs: 0=south, 1=west, 2=north, 3=east
/// (registry `direction_of`); the support it hangs
/// on, and the only cell it strongly powers, is
/// opposite. Unknown ids keep the registry-default
/// south facing.
pub fn tripwire_hook_attached_offset(view: &BlockView) -> Pos {
    opposite(match view.int("direction", 0) {
        1 => (-1, 0, 0),
        2 => (0, 0, -1),
        3 => (1, 0, 0),
        _ => (0, 0, 1),
    })
}
/// Offset from a lightning rod cell to its attached
/// (strongly powered) block (BH wave26): opposite
/// `facing_direction`, the way the rod points away
/// from its support (Horizon
/// `lightning_rod_update_neighbors` notifies that
/// cell). Default facing is up, support below.
pub fn lightning_rod_attached_offset(view: &BlockView) -> Pos {
    opposite(dir_from_facing_int(
        view.int("facing_direction", 1)))
}
/// Daylight detector signal (smooth triangle, noon peak).
pub fn daylight_signal(time_of_day: i64, inverted: bool) -> i32 {
    let t = time_of_day.rem_euclid(24000) as f64;
    let day = (1.0 - ((t - 6000.0).abs() / 6000.0)).clamp(0.0, 1.0);
    let s = (day * 15.0).round() as i32;
    if inverted { 15 - s } else { s }
}
/// Note-block instrument by block below (Bedrock set).
/// The returned name is always the canonical spelling
/// from [`crate::packets::NOTE_INSTRUMENTS`] -- in
/// particular stone-like blocks are `basedrum`, never
/// the old local `bass_drum` spelling, which matched
/// nothing in that table. The lookup below enforces
/// it: a non-canonical arm falls back to `harp`
/// instead of leaking a name no consumer recognises
/// (the dedicated test pins every arm, so such a
/// drift fails loudly there rather than silently).
pub fn note_instrument(below_short: &str) -> &'static str {
    // BH wave32: the wool -> guitar row was missing
    // here (animations::note_instrument and the
    // packets guitar sound both name it; a note
    // block on wool fell back to harp), and the
    // family suffixes stopped at one representative
    // each -- glass panes / tinted glass, every
    // sandstone but the plain one, mossy
    // cobblestone, quartz and brick variants, and
    // the bamboo wood blocks all read harp. Suffix
    // forms only, never bare needles: `soul_sand`
    // must stay cow_bell (not snare), `red_sand`
    // snare vs `red_sandstone` basedrum, and
    // `redstone_block` / `spyglass` must not match
    // the stone / glass families they contain.
    let name = match below_short {
        "sand" | "red_sand" | "gravel" | "suspicious_sand"
        | "suspicious_gravel" | "concrete_powder" => "snare",
        s if s.ends_with("_concrete_powder") => "snare",
        "glass" | "glass_pane" | "sea_lantern" | "beacon" => {
            "hat"
        }
        s if s.ends_with("_glass")
            || s.ends_with("_glass_pane") => "hat",
        "wool" => "guitar",
        s if s.ends_with("_wool") => "guitar",
        // Before the `_stone` suffix below: glowstone
        // is pling, and its old arm after that guard
        // was unreachable (it read basedrum).
        "glowstone" => "pling",
        "stone" | "obsidian" | "netherrack" | "bedrock"
        | "quartz_block" | "smooth_quartz" | "quartz_pillar"
        | "brick_block" | "bricks" => "basedrum",
        s if s.ends_with("_stone") || s.ends_with("sandstone")
            || s.ends_with("cobblestone")
            || s.contains("deepslate")
            || s.contains("blackstone")
            || s.ends_with("_bricks") || s.ends_with("_brick")
            || s.ends_with("_quartz_block")
            || s.ends_with("quartz_ore") => {
            "basedrum"
        }
        "gold_block" => "bell",
        "clay" => "flute",
        "packed_ice" => "chime",
        "bone_block" => "xylophone",
        "iron_block" => "iron_xylophone",
        "soul_sand" => "cow_bell",
        "pumpkin" | "carved_pumpkin" => "didgeridoo",
        "emerald_block" => "bit",
        "hay_block" => "banjo",
        "bamboo_mosaic" => "bass",
        s if s.ends_with("_log") || s.ends_with("_wood")
            || s.ends_with("_planks") || s.ends_with("_stem")
            || s.ends_with("_hyphae")
            || s.ends_with("bamboo_block") => "bass",
        "air" | "cave_air" => "harp",
        _ => "harp",
    };
    crate::packets::NOTE_INSTRUMENTS
        .iter()
        .copied()
        .find(|canonical| *canonical == name)
        .unwrap_or("harp")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingKind {
    TorchToggle,
    DiodeOutput,
    ObserverOff,
    SourceOff,
    /// Dispenser/dropper/crafter firing, 4 ticks after the edge.
    DispenseFire,
    /// Lit lamp turning off, 4 ticks after power loss.
    LampOff,
}
#[derive(Clone, Copy, Debug)]
struct Pending {
    due: u64,
    dim: i32,
    pos: Pos,
    kind: PendingKind,
    value: i32,
    /// DiodeOutput only: which diode scheduled it
    /// (1 = repeater, 2 = comparator, 0 = anything else), so
    /// a pending output never fires into a different diode
    /// kind placed at the same cell meanwhile.
    aux: i32,
}
impl Pending {
    /// Horizon `TickPriority` (BH-laneM): diode outputs use
    /// Horizon's `diode_check_tick_on_neighbor` values --
    /// repeater turning off VeryHigh, turning on High,
    /// comparator Normal (its High prioritised case needs
    /// diode-behind-diode facing context this queue does
    /// not carry, same limit as repeater ExtremelyHigh);
    /// lamp-off is Low, the rest Normal.
    fn priority(&self) -> TickPriority {
        match self.kind {
            // aux 2 = comparator (see Pending::aux).
            PendingKind::DiodeOutput if self.aux == 2 => {
                TickPriority::Normal
            }
            PendingKind::DiodeOutput if self.value == 0 => {
                TickPriority::VeryHigh
            }
            PendingKind::DiodeOutput => TickPriority::High,
            PendingKind::LampOff => TickPriority::Low,
            _ => TickPriority::Normal,
        }
    }
    fn horizon(&self, sub_tick_order: i64) -> ScheduledTick {
        ScheduledTick {
            kind: TickTypeId(self.kind as u32),
            pos: horizon_pos(self.pos),
            trigger_tick: self.due as i64,
            priority: self.priority(),
            sub_tick_order,
        }
    }
}

pub struct RedstoneEngine {
    /// Last computed wire power per cell.
    wire_power: HashMap<(i32, Pos), i32>,
    /// Last computed input power per device/conductor cell.
    input_power: HashMap<(i32, Pos), i32>,
    /// Owner family of each `input_power` reading
    /// (BH wave19, [`input_power_owner`]): a previous
    /// input only describes an edge for the kind
    /// that recorded it, never for a replacement
    /// device at the same cell.
    input_kind: HashMap<(i32, Pos), String>,
    /// External source signals (button pulse, target, tripwire,
    /// detector rail, sculk, plate override).
    source_signal: HashMap<(i32, Pos), i32>,
    /// Block kind that set each `source_signal`
    /// (BH wave18): the override only reads back
    /// while that exact kind still sits at the
    /// cell, so a direct source->source swap
    /// (target broken, tripwire hook placed, no
    /// air notify between) cannot inherit it.
    source_kind: HashMap<(i32, Pos), String>,
    /// Latest pulse expiry per external source (re-press extends).
    source_until: HashMap<(i32, Pos), u64>,
    torch_on: HashMap<(i32, Pos), bool>,
    /// Latest desired torch state (stale scheduled toggles skip).
    torch_want: HashMap<(i32, Pos), bool>,
    torch_history: HashMap<(i32, Pos), VecDeque<u64>>,
    torch_burnout_until: HashMap<(i32, Pos), u64>,
    /// Current repeater/comparator output strength.
    diode_out: HashMap<(i32, Pos), i32>,
    /// Latest desired repeater output (BH wave6): the
    /// scheduled diode tick is NOT cancelled when the
    /// input returns -- Horizon `diode_tick` re-reads
    /// `diode_should_turn_on` at fire time, so a turn-off
    /// tick whose input came back (and stayed) is dropped
    /// at fire, while one whose input fell again before
    /// the due tick still fires at the ORIGINAL due tick
    /// instead of a fresh delay after the second fall.
    /// Updated on every `diode_update`, locked or not
    /// (the lock freezes the output, not the reading).
    repeater_want: HashMap<(i32, Pos), bool>,
    piston_extended: HashMap<(i32, Pos), bool>,
    /// Native-path 2-tick piston start delay (PISTON_DELAY.md).
    /// Empty while the Horizon bridge owns piston timing.
    piston_delay: PistonDelayScheduler,
    /// Moving-block descriptors recorded by the last
    /// native piston moves (BH wave2), for the
    /// coordinator's animation / block-entity sync.
    /// Landed entries are pruned in `tick`.
    moving_blocks: Vec<MovingBlock>,
    /// Container relocates recorded by native
    /// piston moves (BH wave24), for the
    /// coordinator's container rekey. Never pruned
    /// and never cleared on attach/detach:
    /// dropping one strands a container's contents
    /// at its vacated cell.
    piston_relocates: Vec<PistonContainerRelocate>,
    /// Next relocate batch id (BH wave24).
    next_relocate_batch: u64,
    /// Last tick stamp seen (tick/notify/recompute), so
    /// `piston_set` can stamp descriptor start ticks.
    last_now: u64,
    observer_pulse_until: HashMap<(i32, Pos), u64>,
    observer_known: HashSet<(i32, Pos)>,
    plate_signal: HashMap<(i32, Pos), i32>,
    /// Anchored re-check tick (BH wave25): press +
    /// 20 (10 weighted), re-anchored only by a
    /// report at/after the check, never refreshed
    /// by reports inside the window.
    plate_until: HashMap<(i32, Pos), u64>,
    /// Last tick occupancy was reported (BH
    /// wave25), so tick expiry can tell "left
    /// mid-window" from "reported last tick, this
    /// tick's report not seen yet".
    plate_last_report: HashMap<(i32, Pos), u64>,
    note_pitch: HashMap<(i32, Pos), i32>,
    daylight_cells: HashSet<(i32, Pos)>,
    /// Discovered comparators with a container/analog
    /// main input, last seen input signature (BH
    /// wave7): (back container, behind-conductor
    /// container, back analog, behind analog).
    /// Container contents change with no block notify
    /// in production, so `tick` polls these and
    /// recomputes on a changed signature. Kept across
    /// attach/detach like daylight/plate tracking:
    /// `tick_horizon` polls the same set.
    comparator_analog: HashMap<(i32, Pos),
        (Option<i32>, Option<i32>, Option<i32>,
         Option<i32>)>,
    /// Powered repeating command blocks (fire every tick).
    repeat_command_blocks: HashSet<(i32, Pos)>,
    pending: Vec<Pending>,
    last_daylight_check: u64,
    /// BH-lane8: direct Horizon bridge (shared with
    /// BlockTickEngine). `None` = native graph below.
    horizon: Option<SharedHorizonBridge>,
    /// Last tick context seen (notify paths take no ctx).
    horizon_ctx: TickCtx,
}

impl Default for RedstoneEngine {
    fn default() -> Self { Self::new() }
}

impl RedstoneEngine {
    pub fn new() -> Self {
        RedstoneEngine {
            wire_power: HashMap::new(),
            input_power: HashMap::new(),
            input_kind: HashMap::new(),
            source_signal: HashMap::new(),
            source_kind: HashMap::new(),
            source_until: HashMap::new(),
            torch_on: HashMap::new(),
            torch_want: HashMap::new(),
            torch_history: HashMap::new(),
            torch_burnout_until: HashMap::new(),
            diode_out: HashMap::new(),
            repeater_want: HashMap::new(),
            piston_extended: HashMap::new(),
            piston_delay: PistonDelayScheduler::new(),
            moving_blocks: Vec::new(),
            piston_relocates: Vec::new(),
            next_relocate_batch: 1,
            last_now: 0,
            observer_pulse_until: HashMap::new(),
            observer_known: HashSet::new(),
            plate_signal: HashMap::new(),
            plate_until: HashMap::new(),
            plate_last_report: HashMap::new(),
            note_pitch: HashMap::new(),
            daylight_cells: HashSet::new(),
            comparator_analog: HashMap::new(),
            repeat_command_blocks: HashSet::new(),
            pending: Vec::new(),
            last_daylight_check: 0,
            horizon: None,
            horizon_ctx: TickCtx::default(),
        }
    }

    /// BH-lane8: attach the direct Horizon bridge. Share the
    /// same handle with `BlockTickEngine::attach_horizon`:
    /// that engine drives Horizon's scheduled ticks / piston
    /// events once per tick; this engine forwards changes and
    /// reads signals through Horizon. Native pending device
    /// outputs are dropped (Horizon re-derives its queues from
    /// neighbour notifies); source-pulse expiries are kept.
    ///
    /// Readiness contract (BH redstone lane): attaching the
    /// handle already attached is a no-op (coordinator retry /
    /// double-wire must not drop pending work twice); attaching
    /// a different handle replaces it. Either way the native
    /// signal caches are cleared, so `wire_power` /
    /// `input_power` / piston / torch reads report 0 until
    /// Horizon drives them, never stale pre-attach values.
    /// Source/plate/daylight/repeat-command tracking is kept:
    /// `tick_horizon` still owns those expiries. Attach only
    /// on `HorizonBridge::load` Ok; on Err stay native.
    pub fn attach_horizon(&mut self,
                          bridge: SharedHorizonBridge) {
        if let Some(cur) = &self.horizon {
            if std::sync::Arc::ptr_eq(cur, &bridge) {
                return;
            }
        }
        self.horizon = Some(bridge);
        self.clear_native_signal_state();
    }
    /// Attach with the coordinator's current tick context, so
    /// a neighbour notify before the first `tick` (which is
    /// what normally refreshes the context) does not run
    /// Horizon daylight/time logic on the default context.
    pub fn attach_horizon_with_ctx(&mut self,
                                   bridge: SharedHorizonBridge,
                                   ctx: &TickCtx) {
        self.horizon_ctx = *ctx;
        self.attach_horizon(bridge);
    }
    pub fn horizon_attached(&self) -> bool {
        self.horizon.is_some()
    }
    /// The attached handle, for the coordinator to verify
    /// both engines share one bridge (`Arc::ptr_eq` against
    /// `BlockTickEngine::horizon_bridge`) and to read bridge
    /// `writes()` / `unmapped()` after some ticks.
    pub fn horizon_bridge(&self) -> Option<SharedHorizonBridge> {
        self.horizon.clone()
    }
    /// Attached AND usable: a poisoned bridge lock (a panic
    /// while Horizon held it) reads not-ready, and the tick /
    /// recompute paths fall back to the native graph rather
    /// than silently never firing device outputs again.
    pub fn horizon_ready(&self) -> bool {
        match &self.horizon {
            Some(bridge) => bridge.lock().is_ok(),
            None => false,
        }
    }
    /// Detach and resume the native graph, returning the
    /// handle (`None` if never attached). Native caches are
    /// cleared and pending native device outputs dropped --
    /// Horizon owned them while attached and its queues do
    /// not transfer back; the next neighbour notify /
    /// recompute re-derives native state from block states
    /// (diode outputs re-seed from powered/unpowered names).
    /// Source-pulse expiries are kept so a button pressed
    /// while attached still releases on schedule.
    pub fn detach_horizon(&mut self)
        -> Option<SharedHorizonBridge>
    {
        let bridge = self.horizon.take()?;
        self.clear_native_signal_state();
        Some(bridge)
    }
    fn clear_native_signal_state(&mut self) {
        self.pending.retain(|p| matches!(
            p.kind, PendingKind::SourceOff));
        self.wire_power.clear();
        self.input_power.clear();
        self.input_kind.clear();
        self.diode_out.clear();
        self.repeater_want.clear();
        self.torch_on.clear();
        self.torch_want.clear();
        self.torch_history.clear();
        self.torch_burnout_until.clear();
        self.piston_extended.clear();
        self.piston_delay.clear();
        self.moving_blocks.clear();
        self.observer_pulse_until.clear();
        self.observer_known.clear();
    }

    /// Forward one changed cell to Horizon (neighbour/shape
    /// update + piston block events) and refresh the
    /// wire/input caches from Horizon's signal evaluator, so
    /// `wire_power` / `input_power` readers stay truthful
    /// while attached. False = not attached / lock poisoned,
    /// caller runs the native graph.
    fn horizon_drive(&mut self, world: &mut dyn BlockWorld,
                     dim: i32, pos: Pos, now: u64,
                     effects: &mut Vec<Effect>) -> bool {
        let Some(bridge) = self.horizon.clone() else {
            return false;
        };
        let Ok(mut bridge) = bridge.lock() else {
            return false;
        };
        let ctx = self.horizon_ctx;
        bridge.notify_changed(world, dim, pos, now, &ctx,
                              effects);
        let (best, direct, emit) = bridge.signals(
            world, dim, pos, Direction::Up, now, &ctx);
        drop(bridge);
        self.input_power.insert((dim, pos), best.max(direct));
        // BH wave43 speed: one cell read, not three
        // (owner + wire test re-read the same cell),
        // and no owner String allocation when the
        // recorded family is already this one.
        let view = world.block(dim, pos);
        self.record_input_kind(dim, pos, view.short());
        if is_wire(view.short()) {
            self.wire_power.insert((dim, pos), emit);
        }
        true
    }

    /// Horizon signal read for one cell: (best neighbour
    /// input, strong/direct input, emitted toward `dir`).
    /// `None` when unattached (native caches are the answer).
    pub fn horizon_signals(&mut self,
                           world: &mut dyn BlockWorld,
                           dim: i32, pos: Pos, dir: Direction,
                           now: u64) -> Option<(i32, i32, i32)> {
        let bridge = self.horizon.clone()?;
        let mut bridge = bridge.lock().ok()?;
        let ctx = self.horizon_ctx;
        Some(bridge.signals(world, dim, pos, dir, now, &ctx))
    }

    /// Record the owner family of the input just
    /// cached for this cell (BH wave19). BH wave43
    /// speed: in steady state the family is already
    /// recorded, so this is one map probe with no
    /// `String` allocation and no re-insert; only a
    /// genuine family change (replacement device,
    /// first sight) allocates. The device loop runs
    /// this per device per recompute, so the old
    /// unconditional `to_string` + insert allocated
    /// once per device even when nothing changed.
    fn record_input_kind(&mut self, dim: i32, pos: Pos,
                         short: &str) {
        let owner = input_power_owner(short);
        if self.input_kind.get(&(dim, pos))
            .map(|k| k.as_str()) != Some(owner)
        {
            self.input_kind
                .insert((dim, pos), owner.to_string());
        }
    }

    /// Previous input recorded FOR this kind at the
    /// cell (BH wave19): 0 when the cache belongs to
    /// a different owner family (or nothing), so a
    /// replacement device's placement into power is
    /// the rising edge Horizon fires on.
    fn prev_input(&self, dim: i32, pos: Pos,
                  short: &str) -> i32 {
        if self.input_kind.get(&(dim, pos))
            .map(|k| k == input_power_owner(short))
            .unwrap_or(false)
        {
            self.input_power.get(&(dim, pos)).copied()
                .unwrap_or(0)
        } else {
            0
        }
    }
    pub fn wire_power(&self, dim: i32, pos: Pos) -> i32 {
        self.wire_power.get(&(dim, pos)).copied().unwrap_or(0)
    }
    pub fn input_power(&self, dim: i32, pos: Pos) -> i32 {
        self.input_power.get(&(dim, pos)).copied().unwrap_or(0)
    }
    pub fn is_piston_extended(&self, dim: i32, pos: Pos) -> bool {
        self.piston_extended.get(&(dim, pos)).copied().unwrap_or(false)
    }
    /// Queued native piston moves for one cell, firing order
    /// (diagnostics/QA; empty while Horizon owns timing).
    /// `is_piston_extended` stays world truth (actual head),
    /// so during the delay window it reports pre-move state.
    pub fn piston_pending_moves(&self, dim: i32, pos: Pos)
        -> Vec<PistonMove>
    {
        self.piston_delay.pending(dim, pos)
    }
    /// Moving-block descriptors not yet claimed by the
    /// coordinator (still-moving or just-landed since
    /// the last `tick` prune).
    pub fn moving_blocks(&self) -> &[MovingBlock] {
        &self.moving_blocks
    }
    /// Claim every recorded descriptor raw. Superseded
    /// by [`Self::take_moving_block_syncs`] (BH wave3/4;
    /// server.rs swapped to it, BH wave7 audit).
    /// Unclaimed
    /// descriptors are pruned once landed, so calling
    /// this late loses the animation, never memory.
    #[deprecated(note = "use take_moving_block_syncs(now):         server-ready MovingBlockSync records, landed         dropped; see redstone module header owed list")]
    pub fn take_moving_blocks(&mut self) -> Vec<MovingBlock> {
        std::mem::take(&mut self.moving_blocks)
    }
    /// Claim every descriptor as a server-ready sync
    /// record at `now` (see [`MovingBlockSync`]): the
    /// one call `tick_block_engines` makes after
    /// `tick`, instead of pairing `take_moving_blocks`
    /// with hand-built head views and
    /// progress maths. Landed descriptors are dropped,
    /// not synced -- their landing write already
    /// reached the client through the changed-block
    /// broadcast.
    pub fn take_moving_block_syncs(&mut self, now: u64)
        -> Vec<MovingBlockSync>
    {
        self.prune_landed_moving_blocks(now);
        std::mem::take(&mut self.moving_blocks)
            .iter().map(|mb| mb.sync_at(now)).collect()
    }
    fn prune_landed_moving_blocks(&mut self, now: u64) {
        self.moving_blocks.retain(|mb| !mb.is_landed(now));
    }

    /// Container relocates not yet claimed by the
    /// coordinator (BH wave24), oldest first,
    /// grouped by `batch`. Unlike moving-block
    /// descriptors these never expire: an unclaimed
    /// record means a pushed container's contents
    /// still sit at its old cell.
    pub fn pending_piston_container_relocates(
        &self,
    ) -> &[PistonContainerRelocate] {
        &self.piston_relocates
    }
    /// Claim every recorded container relocate
    /// (BH wave24): the one call the coordinator
    /// makes beside `take_moving_block_syncs`,
    /// applying each `batch` whole via
    /// [`apply_piston_container_relocates`] (or its
    /// own snapshot-remove rekey) before the
    /// changed-cell notifies recompute.
    pub fn take_piston_container_relocates(
        &mut self,
    ) -> Vec<PistonContainerRelocate> {
        std::mem::take(&mut self.piston_relocates)
    }

    /// Edge-triggered lever set (BH wave3): if the
    /// lever at `pos` already reads `on`, write
    /// nothing, notify nothing, return `None` -- a
    /// duplicated interact packet / coordinator retry
    /// must not re-fire dispenser/piston edges or
    /// re-broadcast the click. It is still a held
    /// set (BH wave34, wave29 rule): even same-state
    /// it disarms an earlier `set_source` pulse
    /// expiry and drops the stale override, or
    /// pulse-on then `set_lever(true)` flipped back
    /// off at the pulse due tick. On a real edge,
    /// flip only `open_bit` ([`lever_with_state`],
    /// direction preserved), clear any stale
    /// `source_signal` override for the cell (the
    /// block state is the truth a lever reads back
    /// from), notify once (Horizon neighbour update
    /// while attached, native recompute otherwise)
    /// and return the edge for the coordinator's
    /// priority UpdateBlock + sound. `None` also
    /// when the cell is not a lever.
    pub fn set_lever(&mut self, world: &mut dyn BlockWorld,
                     dim: i32, pos: Pos, on: bool, now: u64,
                     effects: &mut Vec<Effect>)
        -> Option<LeverEdge>
    {
        let view = world.block(dim, pos);
        if view.short() != "lever" {
            return None;
        }
        // Held set disarms the pulse on BOTH paths
        // (BH wave34): a pulse expiry queued by an
        // earlier `set_source(lever, .., pulse)` must
        // not flip this hand-set state back off when
        // it comes due (BH wave6: removing
        // `source_until` alone left the pending
        // SourceOff armed; wave34: the same-state
        // early return left both armed).
        self.source_signal.remove(&(dim, pos));
        self.source_kind.remove(&(dim, pos));
        self.source_until.remove(&(dim, pos));
        self.pending.retain(|pd| !(
            pd.kind == PendingKind::SourceOff
                && pd.dim == dim && pd.pos == pos));
        if lever_on(&view) == on {
            return None;
        }
        let attached = lever_attached(pos, &view);
        world.set_block(dim, pos, &lever_with_state(&view, on));
        self.on_block_changed(world, dim, pos, now, effects);
        Some(LeverEdge { dim, pos, on, attached, tick: now })
    }
    /// Edge-triggered lever toggle: [`Self::set_lever`]
    /// to the opposite of the current state. Always an
    /// edge when the cell is a lever, `None` otherwise.
    pub fn toggle_lever(&mut self, world: &mut dyn BlockWorld,
                        dim: i32, pos: Pos, now: u64,
                        effects: &mut Vec<Effect>)
        -> Option<LeverEdge>
    {
        let view = world.block(dim, pos);
        if view.short() != "lever" {
            return None;
        }
        self.set_lever(world, dim, pos, !lever_on(&view),
                       now, effects)
    }

    /// External source change: button press (with pulse length),
    /// target hit, tripwire, detector rail, sculk sensor, lever.
    /// `pulse_ticks > 0` auto-resets to 0; a held set
    /// (`pulse_ticks == 0`, signal > 0) and an explicit
    /// clear (signal <= 0) both cancel any expiry an
    /// earlier pulse left armed (BH wave29). A cell
    /// that is not a [`source_signal_owner`] (air
    /// after a break, stone, a torch/diode, a
    /// daylight detector whose signal is
    /// time-derived) is clear-only (BH wave30):
    /// stale override/expiry dropped, no state
    /// written, neighbours recomputed.
    ///
    /// Lever (BH wave6): `open_bit` is the canonical truth
    /// on BOTH paths, exactly as in [`Self::set_lever`] --
    /// this call writes it (direction preserved) instead
    /// of carrying a `source_signal` override. The old
    /// override was asymmetric: `set_source(lever, 15)`
    /// powered a lever whose `open_bit` read off (and a
    /// later hand toggle-off could not unpower it, the
    /// override still won in `source_out`), while
    /// `set_source(lever, 0)` could not turn an on lever
    /// off at all (a 0 override fell through to the
    /// state), and a lever pulse expiry cleared only the
    /// override, never `open_bit`. A pulse here still
    /// auto-resets: the SourceOff expiry flips `open_bit`
    /// back off (both tick paths).
    ///
    /// Persistence, honestly: for target / sculk sensors
    /// ([`source_power_is_live_only`]) there is NO Bedrock
    /// power state to write (target: no states; sculk: only
    /// `sculk_sensor_phase`), so this call does not persist
    /// their signal anywhere -- it is carried solely by the
    /// in-memory `source_signal` + `source_until` expiry
    /// below, which the native graph reads in `source_out`.
    /// It is lost on chunk/world reload, restart, or engine
    /// drop; the coordinator must re-report a still-live
    /// pulse after any of those. A stale `redstone_signal`
    /// found on such a block is stripped rather than left to
    /// be misread as stored power, and while the Horizon
    /// bridge is attached this power is invisible to it (no
    /// state for it to read) until the bridge grows an
    /// out-of-band channel for `source_signal`.
    pub fn set_source(&mut self, world: &mut dyn BlockWorld, dim: i32,
                      pos: Pos, signal: i32, pulse_ticks: u64, now: u64,
                      effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        // BH wave29: clamp once, up front -- a
        // negative signal is a clear everywhere
        // below, not a third state that stores 0
        // but leaves an armed expiry behind.
        let signal = signal.clamp(0, 15);
        if view.short() == "lever" {
            // Canonical lever write (see doc above): no
            // override is carried, and any stale one (or
            // stale pulse expiry from an earlier call)
            // is dropped so it cannot outlive this state.
            self.source_signal.remove(&(dim, pos));
            self.source_kind.remove(&(dim, pos));
            self.pending.retain(|pd| !(
                pd.kind == PendingKind::SourceOff
                    && pd.dim == dim && pd.pos == pos));
            if pulse_ticks > 0 && signal > 0 {
                self.source_until.insert(
                    (dim, pos),
                    now.saturating_add(pulse_ticks));
                self.pending.push(Pending {
                    due: now.saturating_add(pulse_ticks),
                    dim, pos,
                    kind: PendingKind::SourceOff,
                    value: 0, aux: 0,
                });
            } else {
                self.source_until.remove(&(dim, pos));
            }
            let mut out = lever_with_state(&view, signal > 0);
            if self.horizon_attached() {
                // Binary mirror (BH wave34): a lever
                // emits 15 or 0 (`source_out`); mirroring
                // a partial signal (7) made the Horizon
                // path disagree with the native graph.
                out.set_int("redstone_signal",
                            if signal > 0 { 15 } else { 0 });
            }
            if out != view {
                world.set_block(dim, pos, &out);
            }
            self.recompute(world, dim, pos, now, effects);
            return;
        }
        // BH wave30 identity: a non-owner cell
        // cannot carry a source. The production
        // shape is the break-clear feeder (trapped
        // chest / jukebox broken, cell already air,
        // coordinator clears the source); a stale
        // feeder reporting a pulse for a cell whose
        // source is gone is the same call. Before,
        // this stored an override + kind for the
        // air/stone/torch, armed a `SourceOff` a
        // replacement could inherit the timing of,
        // and on the Horizon path materialised a
        // `redstone_signal` state onto the
        // non-source. Clear-only now: drop the
        // stale identity, write nothing, recompute
        // so neighbours depower. Daylight detectors
        // land here too -- their clock-derived
        // signal reasserts in that recompute.
        if !source_signal_owner(view.short()) {
            self.source_signal.remove(&(dim, pos));
            self.source_kind.remove(&(dim, pos));
            self.source_until.remove(&(dim, pos));
            self.observer_pulse_until.remove(&(dim, pos));
            self.pending.retain(|pd| !(
                pd.kind == PendingKind::SourceOff
                    && pd.dim == dim && pd.pos == pos));
            self.recompute(world, dim, pos, now, effects);
            return;
        }
        // Target re-hit (BH wave23): Horizon
        // `target_projectile_hit` calls `setOutputPower`
        // only when no reset tick is already scheduled
        // for the target -- a second projectile landing
        // inside the pulse window neither changes the
        // strength nor extends the reset, whatever it
        // hit with. The generic re-press path below did
        // both (latest signal won, expiry pushed out),
        // so a weak late hit could downgrade and prolong
        // a strong early one. A still-live target pulse
        // therefore swallows a pulsed re-hit whole; an
        // explicit clear (`signal == 0`) and a non-pulsed
        // manual set still apply, and buttons keep the
        // re-press-extends rule below.
        if view.short() == "target" && signal > 0
            && pulse_ticks > 0
            && self.source_until.get(&(dim, pos))
                .map(|until| now < *until).unwrap_or(false)
            && self.source_signal.get(&(dim, pos))
                .map(|s| *s > 0).unwrap_or(false)
        {
            return;
        }
        self.source_signal.insert((dim, pos), signal);
        self.source_kind.insert((dim, pos),
                                view.short().to_string());
        if pulse_ticks > 0 && signal > 0 {
            // Re-pressing extends the pulse; the earlier SourceOff
            // sees a later expiry and skips (button held by arrow).
            self.source_until.insert(
                (dim, pos), now.saturating_add(pulse_ticks));
            self.pending.push(Pending {
                due: now.saturating_add(pulse_ticks),
                dim, pos,
                kind: PendingKind::SourceOff, value: 0, aux: 0,
            });
        } else {
            // BH wave29: a held set or an explicit
            // clear cancels the expiry an earlier
            // pulse left armed. Before, only the
            // clear removed `source_until` and
            // neither removed the pending
            // `SourceOff`, so it fired at the old
            // due tick and killed a source since
            // told to stay on (pulse -> held, or
            // pulse -> clear -> held reinsert).
            // The lever branch above already
            // cancelled; this is the same rule for
            // every other source kind.
            self.source_until.remove(&(dim, pos));
            self.pending.retain(|pd| !(
                pd.kind == PendingKind::SourceOff
                    && pd.dim == dim && pd.pos == pos));
        }
        // BH wave29 canonical state, both paths
        // (the lever rule): a button's truth is
        // `button_pressed_bit` and an observer's
        // is its pulse window + `powered_bit`, so
        // a set/clear here must move them, not
        // only the override. Before, the native
        // path wrote neither: an explicit clear
        // left a pressed button powering from
        // `source_out`'s state fallback, a set
        // observer powered its wire with
        // `powered_bit` 0, and a clear could not
        // end a watched observer pulse. The
        // explicit-0 override still loses to a
        // later hand press / watched pulse --
        // neither kind is in `source_out`'s
        // explicit-0 list, so the flipped state
        // reads back as the truth it is.
        if view.short().ends_with("_button") {
            let on = signal > 0;
            if view.boolean("button_pressed_bit", false) != on {
                world.set_block(dim, pos, &view.clone()
                    .with_int("button_pressed_bit",
                              on as i64));
            }
        } else if view.short() == "observer" {
            // The expiry that ends this set is the
            // `SourceOff` above (its recompute syncs
            // `powered_bit` off); a watched pulse's
            // `ObserverOff` must not cut it short,
            // and a clear ends the pulse now.
            self.pending.retain(|pd| !(
                pd.kind == PendingKind::ObserverOff
                    && pd.dim == dim && pd.pos == pos));
            if signal > 0 {
                self.observer_pulse_until.insert(
                    (dim, pos),
                    if pulse_ticks > 0 {
                        now.saturating_add(pulse_ticks)
                    } else {
                        u64::MAX
                    });
            } else {
                self.observer_pulse_until
                    .remove(&(dim, pos));
            }
            let on = signal > 0;
            if view.boolean("powered_bit", false) != on {
                world.set_block(dim, pos, &view.clone()
                    .with_int("powered_bit", on as i64));
            }
        } else if view.short().ends_with("_pressure_plate") {
            // BH wave30: a plate's canonical truth
            // is `plate_signal` + its
            // `redstone_signal` state (the occupancy
            // feeder writes both), so a set/clear
            // here must move them too. Before, an
            // explicit clear lost to the occupancy
            // fallback in `source_out` (plates are
            // not in its explicit-0 list) and the
            // wire stayed powered, and a pulsed
            // set's expiry revived the stale plate
            // signal. A clear also disarms the
            // anchored occupancy check; the next
            // occupancy report re-presses from 0.
            self.plate_signal.insert((dim, pos), signal);
            if signal == 0 {
                self.plate_until.remove(&(dim, pos));
                self.plate_last_report.remove(&(dim, pos));
            }
            self.write_signal_state(world, dim, pos,
                                    &view, signal);
        }
        if source_power_is_live_only(view.short()) {
            // No Bedrock power state exists for target/sculk/
            // jukebox/lightning rod (see the doc above):
            // do NOT materialise a
            // `redstone_signal` canonical storage cannot read
            // back. `source_signal` above is the whole carry;
            // strip any stale invented state so nothing later
            // mistakes it for persisted power.
            let mut out = view.clone();
            out.states.retain(|(k, _)| k != "redstone_signal");
            if out != view {
                world.set_block(dim, pos, &out);
            }
        } else if self.horizon_attached() {
            // Horizon reads block state, not `source_signal`:
            // materialise the source into the real Bedrock
            // states the bridge translates (button/plate/
            // detector/observer powered forms; lever is
            // handled canonically above on both paths).
            let mut out = view.clone();
            let on = signal > 0;
            if view.short().ends_with("_button") {
                out.set_int("button_pressed_bit", on as i64);
            } else if matches!(view.short(), "observer"
                | "tripwire_hook" | "detector_rail" | "lectern")
            {
                out.set_int("powered_bit", on as i64);
            }
            out.set_int("redstone_signal",
                        signal.clamp(0, 15) as i64);
            if out != view {
                world.set_block(dim, pos, &out);
            }
        }
        self.recompute(world, dim, pos, now, effects);
    }

    /// Pressure-plate occupancy report from the entity tick.
    /// `entities` = all entities on the plate, `living` = mobs/
    /// players only (stone plates ignore items/arrows; wooden
    /// plates count everything; weighted scale by count).
    pub fn plate_update(&mut self, world: &mut dyn BlockWorld,
                        dim: i32, pos: Pos, entities: i32, living: i32,
                        now: u64, effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        let s = view.short();
        if !s.ends_with("_pressure_plate") {
            // BH wave18: occupancy reported for a
            // cell whose plate is gone must not
            // write `redstone_signal` onto the
            // replacement block; drop the stale
            // signal and depower once.
            let stale = self.plate_signal
                .remove(&(dim, pos)).unwrap_or(0);
            self.plate_until.remove(&(dim, pos));
            self.plate_last_report.remove(&(dim, pos));
            if stale > 0 {
                self.recompute(world, dim, pos, now, effects);
            }
            return;
        }
        let signal = if s.contains("weighted") {
            let max = if s.contains("light") { 15 } else { 150 };
            if entities <= 0 { 0 } else {
                ((entities as f64 / max as f64) * 15.0)
                    .ceil().clamp(1.0, 15.0) as i32
            }
        } else if s == "stone_pressure_plate"
            || s == "polished_blackstone_pressure_plate" {
            if living > 0 { 15 } else { 0 }
        } else if entities > 0 { 15 } else { 0 };
        let prev = self.plate_signal.get(&(dim, pos)).copied().unwrap_or(0);
        if signal > 0 {
            self.plate_last_report.insert((dim, pos), now);
            // Horizon plate_check_pressed: weighted
            // plates re-check after 10 ticks, plain
            // plates after 20 -- anchored at the
            // press (entity_inside only checks a
            // signal-0 plate), then at each check
            // that still finds it pressed (BH
            // wave25). A report inside the window
            // neither extends the check nor changes
            // a weighted plate's strength early.
            let hold = if s.contains("weighted") { 10 } else { 20 };
            let check = self.plate_until.get(&(dim, pos))
                .copied().unwrap_or(0);
            if prev == 0 || now >= check {
                self.plate_signal.insert((dim, pos), signal);
                self.plate_until.insert((dim, pos), now.saturating_add(hold));
                if signal != prev {
                    self.write_signal_state(world, dim, pos,
                                            &view, signal);
                    self.recompute(world, dim, pos, now, effects);
                }
            }
        } else if (prev > 0
            // BH wave36: a structure/chunk-loaded plate
            // can carry its signal only in the
            // `redstone_signal` state (`source_out`
            // reads it back), with no `plate_signal`
            // entry yet. `prev` then defaults to 0 and
            // an empty occupancy report never cleared
            // it -- no `plate_until` entry exists for
            // the tick expiry either, so the plate
            // powered its wire forever. The state is
            // the previous signal when the map has no
            // entry; a held `set_source` plate keeps
            // its signal against empty reports
            // (wave30).
            || (!self.plate_signal.contains_key(&(dim, pos))
                && !self.plate_held_by_set_source(&(dim, pos))
                // BH wave37: `!= 0`, not `> 0` -- a
                // negative corrupt state is not power,
                // but an empty report must still
                // normalise it to 0 instead of leaving
                // it in canonical storage forever.
                && view.int("redstone_signal", 0) != 0))
            && now >= self.plate_until.get(&(dim, pos)).copied().unwrap_or(0) {
            self.plate_signal.insert((dim, pos), 0);
            self.plate_last_report.remove(&(dim, pos));
            self.write_signal_state(world, dim, pos, &view, 0);
            self.recompute(world, dim, pos, now, effects);
        }
    }

    /// Is a plate's anchored re-check due to clear
    /// it at `now` (BH wave25)? Due at/after the
    /// check tick, except exactly AT the check when
    /// occupancy was reported the tick before: the
    /// coordinator ticks redstone before reporting
    /// that tick's occupancy, so clearing then
    /// would flicker a still-occupied plate off/on
    /// (refiring edge devices) -- it clears next
    /// tick instead if no report arrives.
    fn plate_check_clears(&self, key: &(i32, Pos),
                          check: u64, now: u64) -> bool {
        now >= check
            && !(now == check
                 && self.plate_last_report.get(key)
                     .map(|t| t + 1 == check)
                     .unwrap_or(false))
    }

    /// Is this plate currently driven by a held /
    /// pulsed `set_source` (BH wave30)? The
    /// anchored occupancy check must not clear a
    /// plate the coordinator is holding on -- the
    /// wave29 rule that an older expiry never
    /// kills a later held set, for the plate's
    /// own check timer.
    fn plate_held_by_set_source(&self, key: &(i32, Pos))
        -> bool
    {
        self.source_signal.get(key).copied().unwrap_or(0) > 0
            && self.source_kind.get(key)
                .map(|k| k.ends_with("_pressure_plate"))
                .unwrap_or(false)
    }

    fn write_signal_state(&self, world: &mut dyn BlockWorld, dim: i32,
                          pos: Pos, view: &BlockView, signal: i32) {
        if view.int("redstone_signal", -1) != signal as i64 {
            world.set_block(dim, pos,
                &view.clone().with_int("redstone_signal", signal as i64));
        }
    }

    /// Input signature of a comparator cell (BH
    /// wave7): container + analog readings at its
    /// back cell, and -- only when the back cell is
    /// a solid conductor with no reading of its own,
    /// mirroring `diode_update`'s through-conductor
    /// rule -- at the cell behind that conductor.
    /// All-`None` = nothing contents-driven to poll.
    fn comparator_signature(&self, world: &dyn BlockWorld,
                            dim: i32, pos: Pos,
                            view: &BlockView)
        -> (Option<i32>, Option<i32>, Option<i32>,
            Option<i32>)
    {
        let input_dir = diode_input_dir(view);
        let back = add(pos, input_dir);
        let back_view = world.block(dim, back);
        let back_container = world.comparator_input(dim, back);
        let back_analog = analog_reading(&back_view);
        let (behind_container, behind_analog) =
            if back_container.is_none()
                && back_analog.is_none()
                && world.is_solid(dim, back) {
                let behind = add(back, input_dir);
                (world.comparator_input(dim, behind),
                 analog_reading(&world.block(dim, behind)))
            } else {
                (None, None)
            };
        (back_container, behind_container,
         back_analog, behind_analog)
    }

    /// Track (or stop tracking) one comparator cell
    /// for contents-driven input changes. Only
    /// comparators whose signature has a reading are
    /// tracked: an analog/container input can only
    /// appear at the back/behind cell via a block
    /// change, and that notify re-registers here.
    fn register_comparator(&mut self, world: &dyn BlockWorld,
                           dim: i32, pos: Pos) {
        let view = world.block(dim, pos);
        if !is_comparator(view.short()) {
            self.comparator_analog.remove(&(dim, pos));
            return;
        }
        let sig = self.comparator_signature(
            world, dim, pos, &view);
        if sig == (None, None, None, None) {
            self.comparator_analog.remove(&(dim, pos));
        } else {
            self.comparator_analog.insert((dim, pos), sig);
        }
    }

    /// Register every comparator at `pos` or beside
    /// it (a container/analog block placed or changed
    /// at `pos` is the back input of a neighbouring
    /// comparator; the through-conductor case is
    /// registered when the conductor/comparator
    /// itself is notified or recomputed).
    fn register_comparators_around(
        &mut self, world: &dyn BlockWorld, dim: i32,
        pos: Pos)
    {
        self.register_comparator(world, dim, pos);
        for d in DIRS6 {
            self.register_comparator(
                world, dim, add(pos, d));
        }
    }

    /// Container contents changed at `pos` (BH
    /// wave7): the immediate-notify entry point the
    /// coordinator calls from its dirty-container
    /// drain, vanilla `updateNeighbourForOutputSignal`
    /// shape -- every comparator reading this cell
    /// directly or through one conductor recomputes
    /// now (its output still lands after the 2-tick
    /// comparator delay). Returns how many
    /// comparators were notified. Contents paths
    /// that never call this are covered one tick
    /// later by the `tick` signature poll for
    /// discovered comparators.
    pub fn on_container_changed(
        &mut self, world: &mut dyn BlockWorld, dim: i32,
        pos: Pos, now: u64, effects: &mut Vec<Effect>)
        -> usize
    {
        self.last_now = now;
        // The four-horizontal-side comparator walk (direct reader, or
        // reader through one conductor) is owned by
        // `horizon_world::level::bedrock_comparator_targets`, the
        // Bedrock form of `updateNeighbourForOutputSignal`; this
        // caller only supplies the stored-block facts. A comparator
        // above/below the container is not notified.
        let targets = horizon_world::level::bedrock_comparator_targets(
            pos,
            |cell_pos, source| {
                let view = world.block(dim, cell_pos);
                horizon_world::level::BedrockOutputSignalCell {
                    comparator: is_comparator(view.short()),
                    comparator_reads_source: is_comparator(view.short())
                        && add(cell_pos, diode_input_dir(&view)) == source,
                    conductor: world.is_solid(dim, cell_pos),
                }
            },
        );
        for t in &targets {
            self.register_comparator(world, dim, *t);
        }
        let count = targets.len();
        for t in targets {
            self.recompute(world, dim, t, now, effects);
        }
        count
    }

    /// Poll tracked comparators for a contents-driven
    /// input change (BH wave7, both tick paths): a
    /// changed signature recomputes that comparator
    /// exactly like a neighbour notify would.
    /// Bounded by discovered comparators with a
    /// container/analog input; unchanged signatures
    /// cost one container lookup + analog read each
    /// and recompute nothing.
    fn poll_comparator_inputs(
        &mut self, world: &mut dyn BlockWorld, now: u64,
        effects: &mut Vec<Effect>)
    {
        if self.comparator_analog.is_empty() {
            return;
        }
        let cells: Vec<(i32, Pos)> = self.comparator_analog
            .keys().copied().collect();
        let mut changed: Vec<(i32, Pos)> = Vec::new();
        for (dim, pos) in cells {
            let view = world.block(dim, pos);
            if !is_comparator(view.short()) {
                self.comparator_analog.remove(&(dim, pos));
                continue;
            }
            let sig = self.comparator_signature(
                world, dim, pos, &view);
            if self.comparator_analog.get(&(dim, pos))
                != Some(&sig) {
                if sig == (None, None, None, None) {
                    self.comparator_analog
                        .remove(&(dim, pos));
                } else {
                    self.comparator_analog
                        .insert((dim, pos), sig);
                }
                changed.push((dim, pos));
            }
        }
        for (dim, pos) in changed {
            self.recompute(world, dim, pos, now, effects);
        }
    }

    /// Note-block right-click (BH wave27): cycle
    /// pitch, then play -- Horizon interact tunes
    /// first and `note_play` decides audibility, so
    /// the pitch cycles even when muffled. `None`
    /// when the cell above muffles it (anything but
    /// air or a mob/custom head, which supplies
    /// the instrument itself).
    pub fn try_note_click(&mut self, world: &dyn BlockWorld,
                          dim: i32, pos: Pos)
        -> Option<Effect>
    {
        let pitch = (self.note_pitch.get(&(dim, pos)).copied()
            .unwrap_or(0) + 1) % 25;
        self.note_pitch.insert((dim, pos), pitch);
        let above = world.block(dim, add(pos, (0, 1, 0)));
        let below = world.block(dim, add(pos, (0, -1, 0)));
        note_play_instrument(above.short(), below.short())
            .map(|instrument| Effect::NotePlay {
                dim, pos, pitch, instrument,
            })
    }
    /// Legacy always-an-effect click for the current
    /// server caller (owed 6 in the module header):
    /// identical to [`Self::try_note_click`] when
    /// audible, but a muffled click still returns a
    /// `NotePlay` (head/below instrument) instead of
    /// silence until the caller switches.
    pub fn note_click(&mut self, world: &dyn BlockWorld, dim: i32,
                      pos: Pos) -> Effect {
        let pitch_before = self.note_pitch(dim, pos);
        if let Some(effect) =
            self.try_note_click(world, dim, pos) {
            return effect;
        }
        let above = world.block(dim, add(pos, (0, 1, 0)));
        let below = world.block(dim, add(pos, (0, -1, 0)));
        Effect::NotePlay {
            dim, pos,
            pitch: (pitch_before + 1) % 25,
            instrument: note_head_instrument(above.short())
                .unwrap_or_else(||
                    note_instrument(below.short())),
        }
    }
    pub fn note_pitch(&self, dim: i32, pos: Pos) -> i32 {
        self.note_pitch.get(&(dim, pos)).copied().unwrap_or(0)
    }

    /// A block changed at `pos` (place/break/state). Observer check
    /// + network recompute around it.
    pub fn on_block_changed(&mut self, world: &mut dyn BlockWorld,
                            dim: i32, pos: Pos, now: u64,
                            effects: &mut Vec<Effect>) {
        self.last_now = now;
        // Comparator contents tracking (BH wave7):
        // a block placed/changed here may be the
        // container/analog back input of a neighbour
        // comparator (or the comparator itself).
        self.register_comparators_around(world, dim, pos);
        // BH wave18 cell identity: caches whose owner
        // kind is no longer at this cell are dropped
        // before either path recomputes, so a broken
        // source/torch/lamp/plate/diode cannot power
        // or rewrite its replacement. Kind families
        // that rename in place (lit/unlit torch and
        // lamp, powered/unpowered diode) keep their
        // state; `input_power` is kept only while
        // its owner family still sits here (BH
        // wave19 -- wave12 carried it across piston
        // moves to this notify, and the destination
        // owner matches; a replacement device must
        // not inherit the old block's edge), and
        // torch burnout history is position-based.
        {
            let short = world.block(dim, pos).short()
                .to_string();
            let key = (dim, pos);
            if !source_signal_owner(&short)
                || self.source_kind.get(&key)
                    .map(|k| k != &short).unwrap_or(false) {
                self.source_signal.remove(&key);
                self.source_kind.remove(&key);
                self.source_until.remove(&key);
                self.pending.retain(|pd| !(
                    pd.kind == PendingKind::SourceOff
                        && pd.dim == dim && pd.pos == pos));
            }
            if !is_torch(&short) {
                self.torch_on.remove(&key);
                self.torch_want.remove(&key);
                self.pending.retain(|pd| !(
                    pd.kind == PendingKind::TorchToggle
                        && pd.dim == dim && pd.pos == pos));
            }
            if !matches!(short.as_str(), "redstone_lamp"
                         | "lit_redstone_lamp") {
                self.pending.retain(|pd| !(
                    pd.kind == PendingKind::LampOff
                        && pd.dim == dim && pd.pos == pos));
            }
            if !short.ends_with("_pressure_plate") {
                self.plate_signal.remove(&key);
                self.plate_until.remove(&key);
                self.plate_last_report.remove(&key);
            }
            if short != "observer" {
                self.observer_pulse_until.remove(&key);
            }
            if !is_repeater(&short) && !is_comparator(&short) {
                self.diode_out.remove(&key);
                self.repeater_want.remove(&key);
            }
            if !is_wire(&short) {
                self.wire_power.remove(&key);
            }
            if !matches!(short.as_str(), "daylight_detector"
                         | "daylight_detector_inverted") {
                self.daylight_cells.remove(&key);
            }
            if short != "repeating_command_block" {
                self.repeat_command_blocks.remove(&key);
            }
            if short != "noteblock" {
                self.note_pitch.remove(&key);
            }
            if self.input_kind.get(&key)
                .map(|k| k != input_power_owner(&short))
                .unwrap_or(false)
            {
                self.input_power.remove(&key);
                self.input_kind.remove(&key);
            }
        }
        // BH-lane8: Horizon neighbour/shape update wakes
        // observers, diodes, torches and pistons itself.
        if self.horizon_attached() {
            // Daylight cells are still tracked here so the
            // attached tick can re-notify them as time moves;
            // repeating command blocks likewise (native path
            // populates the set in `recompute_depth`, which
            // never runs while attached, so without this the
            // attached tick's repeat firing is dead code).
            let placed = world.block(dim, pos);
            if matches!(placed.short(), "daylight_detector"
                | "daylight_detector_inverted") {
                self.daylight_cells.insert((dim, pos));
            }
            if placed.short() == "repeating_command_block" {
                self.repeat_command_blocks.insert((dim, pos));
            }
            if self.horizon_drive(world, dim, pos, now, effects) {
                return;
            }
        }
        // An observer that newly appears at `pos` (placed, or moved
        // here by a piston) pulses once, vanilla-style. The known
        // set stops its own powered_bit writes / later notifies
        // from retriggering it; removing it forgets the cell.
        // Integrator: do not call this for chunk-load bulk state.
        let placed = world.block(dim, pos);
        if !is_piston(&placed.name) {
            // Broken/replaced: drop queued moves so a
            // replacement piston at this cell gets a fresh
            // schedule instead of inheriting the old queue.
            // Engine writes from piston_set do not re-enter
            // here, so a firing piston cannot forget itself.
            // The extended cache goes too (BH wave7):
            // `is_piston_extended` must not report the
            // old piston's state for a non-piston cell.
            self.piston_extended.remove(&(dim, pos));
            self.piston_delay.forget(dim, pos);
            // A piston pushed AWAY from `pos` by another
            // piston (BH wave12 vacated-cell notify) is
            // not a broken piston: its own unclaimed
            // moving-block descriptors survive. The
            // pushing move's descriptor (moved piston,
            // from == pos) is the evidence.
            let pushed_away = self.moving_blocks.iter()
                .any(|mb| mb.dim == dim && mb.from == pos
                    && is_piston(&mb.moved.name));
            if !pushed_away {
                self.moving_blocks.retain(|mb| {
                    mb.dim != dim || mb.piston_pos != pos
                });
            }
        }
        if placed.short() == "observer" {
            if self.observer_known.insert((dim, pos))
                && now >= self.observer_pulse_until
                    .get(&(dim, pos)).copied().unwrap_or(0) {
                self.observer_pulse_until.insert((dim, pos), now.saturating_add(2));
                if !placed.boolean("powered_bit", false) {
                    world.set_block(dim, pos,
                        &placed.clone().with_int("powered_bit", 1));
                }
                self.pending.push(Pending {
                    due: now.saturating_add(2), dim, pos,
                    kind: PendingKind::ObserverOff, value: 0, aux: 0,
                });
            }
        } else {
            self.observer_known.remove(&(dim, pos));
        }
        // Observers watching this cell pulse for 2 ticks. An
        // observer hears the watched cell through `updateShape`,
        // so observers around it start in Horizon
        // `NeighbourUpdate::shape_directions` order
        // (`UPDATE_SHAPE_ORDER`), not local `DIRS6` order.
        for d in NeighbourUpdate::shape_directions() {
            let op = add(pos, dir_pos(*d));
            let ov = world.block(dim, op);
            if ov.short() == "observer" {
                let facing = dir_from_cardinal(
                    ov.string("minecraft:facing_direction"));
                if add(op, facing) == pos
                    && now >= self.observer_pulse_until
                        .get(&(dim, op)).copied().unwrap_or(0) {
                    self.observer_pulse_until
                        .insert((dim, op), now.saturating_add(2));
                    if !ov.boolean("powered_bit", false) {
                        world.set_block(dim, op,
                            &ov.clone().with_int("powered_bit", 1));
                    }
                    self.pending.push(Pending {
                        due: now.saturating_add(2), dim, pos: op,
                        kind: PendingKind::ObserverOff, value: 0, aux: 0,
                    });
                    self.recompute(world, dim, op, now, effects);
                }
            }
        }
        self.recompute(world, dim, pos, now, effects);
    }

    /// Per-tick: fire due device outputs, plate expiry, daylight.
    pub fn tick(&mut self, world: &mut dyn BlockWorld, now: u64,
                ctx: &TickCtx, effects: &mut Vec<Effect>) {
        self.last_now = now;
        // Landed moving-block descriptors expire: the
        // coordinator had its chance to claim them.
        self.prune_landed_moving_blocks(now);
        self.horizon_ctx = *ctx;
        // Attached but not ready (poisoned bridge lock): fall
        // through to the native tick so source/plate/daylight
        // expiries keep firing instead of the engine going
        // dead; `horizon_drive` already falls back the same
        // way on the notify paths.
        if self.horizon_ready() {
            self.tick_horizon(world, now, ctx, effects);
            return;
        }
        let mut due: Vec<Pending> = Vec::new();
        self.pending.retain(|p| {
            if p.due <= now { due.push(*p); false } else { true }
        });
        // Horizon drain order (BH-laneM): due tick, then
        // TickPriority, then insertion order -- diode outputs
        // due this tick now fire before torch/source/lamp work
        // queued earlier for the same tick.
        let mut indexed: Vec<(usize, Pending)> =
            due.into_iter().enumerate().collect();
        indexed.sort_by(|(ai, a), (bi, b)| {
            a.horizon(*ai as i64).drain_cmp(b.horizon(*bi as i64))
        });
        for (_, p) in indexed {
            match p.kind {
                PendingKind::TorchToggle => {
                    // BH wave18 silent-swap guard: a
                    // toggle scheduled by a torch that
                    // is gone must not seed torch state
                    // (or burnout history) for whatever
                    // replaced it.
                    if !is_torch(world.block(p.dim, p.pos)
                                     .short()) {
                        self.torch_on.remove(&(p.dim, p.pos));
                        self.torch_want.remove(&(p.dim, p.pos));
                        self.recompute(world, p.dim, p.pos,
                                       now, effects);
                        continue;
                    }
                    let want = p.value != 0;
                    // Stale toggle: input reversed again before the
                    // 2-tick delay elapsed (Horizon torch_tick
                    // re-reads the neighbour signal at fire time).
                    let stale = self.torch_want
                        .get(&(p.dim, p.pos)).copied()
                        .map(|w| w != want).unwrap_or(false);
                    let burned = now < self.torch_burnout_until
                        .get(&(p.dim, p.pos)).copied().unwrap_or(0);
                    if !burned && !stale {
                        self.torch_on.insert((p.dim, p.pos), want);
                        let view = world.block(p.dim, p.pos);
                        if is_torch(view.short()) {
                            let name = if want {
                                "minecraft:redstone_torch"
                            } else {
                                "minecraft:unlit_redstone_torch"
                            };
                            if view.name != name {
                                world.set_block(p.dim, p.pos,
                                    &view.clone().renamed(name));
                            }
                        }
                        // Burnout (Horizon torch_tick): only
                        // switch-offs are recorded; >=8 in 60
                        // ticks burns out for 160 ticks.
                        let hist = self.torch_history
                            .entry((p.dim, p.pos)).or_default();
                        if !want { hist.push_back(now); }
                        while hist.front()
                            .map(|t| now.saturating_sub(*t) > 60).unwrap_or(false) {
                            hist.pop_front();
                        }
                        if !want && hist.len() >= 8 {
                            self.torch_burnout_until
                                .insert((p.dim, p.pos), now.saturating_add(160));
                            self.torch_on.insert((p.dim, p.pos), false);
                            let view = world.block(p.dim, p.pos);
                            if is_torch(view.short())
                                && view.short() != "unlit_redstone_torch" {
                                world.set_block(p.dim, p.pos, &view
                                    .clone().renamed(
                                        "minecraft:unlit_redstone_torch"));
                            }
                            effects.push(Effect::Sound {
                                dim: p.dim, pos: p.pos,
                                name: "random.fizz",
                            });
                            // Horizon schedules a torch tick 160
                            // later so it can relight on its own
                            // once burnout ends (recompute then
                            // re-checks the attached block).
                            self.pending.push(Pending {
                                due: now.saturating_add(160), dim: p.dim,
                                pos: p.pos,
                                kind: PendingKind::TorchToggle,
                                value: 1, aux: 0,
                            });
                            self.torch_want
                                .insert((p.dim, p.pos), true);
                        }
                    }
                    self.recompute(world, p.dim, p.pos, now, effects);
                }
                PendingKind::DiodeOutput => {
                    let view = world.block(p.dim, p.pos);
                    // Broken/replaced while the output was
                    // pending: drop it and forget the cell's
                    // output instead of renaming whatever block
                    // now sits there to a powered diode.
                    if !is_repeater(view.short())
                        && !is_comparator(view.short())
                        || (p.aux == 1
                            && !is_repeater(view.short()))
                        || (p.aux == 2
                            && !is_comparator(view.short())) {
                        self.diode_out.remove(&(p.dim, p.pos));
                        self.repeater_want
                            .remove(&(p.dim, p.pos));
                        self.recompute(world, p.dim, p.pos, now,
                                       effects);
                        continue;
                    }
                    // A repeater locked after this output was
                    // scheduled freezes: the pending change is
                    // dropped, unlock re-evaluates (Horizon
                    // diode_tick returns early when locked).
                    if is_repeater(view.short())
                        && self.repeater_locked(world, p.dim, p.pos,
                                                &view) {
                        continue;
                    }
                    // Fire-time re-read (BH wave6, Horizon
                    // `diode_tick`): a scheduled turn-off
                    // whose input returned and stayed is
                    // dropped here, not cancelled at the
                    // return -- so if the input had fallen
                    // again before this due tick, this same
                    // tick would have turned it off on the
                    // original schedule. A scheduled
                    // turn-on is never dropped this way
                    // (pulse extension); the recompute
                    // after it schedules the turn-off.
                    if is_repeater(view.short()) && p.value == 0
                        && self.repeater_want
                            .get(&(p.dim, p.pos)).copied()
                            == Some(true)
                    {
                        self.recompute(world, p.dim, p.pos, now,
                                       effects);
                        continue;
                    }
                    // Bedrock diode outputs: repeater is a
                    // clean 0/15, comparator an analog 0..=15.
                    let value = if is_repeater(view.short()) {
                        if p.value > 0 { 15 } else { 0 }
                    } else {
                        p.value.clamp(0, 15)
                    };
                    self.diode_out.insert((p.dim, p.pos), value);
                    // Powered/unpowered block swap for visuals.
                    let want = if is_repeater(view.short()) {
                        if p.value > 0 { "minecraft:powered_repeater" }
                        else { "minecraft:unpowered_repeater" }
                    } else if is_comparator(view.short()) {
                        if p.value > 0 { "minecraft:powered_comparator" }
                        else { "minecraft:unpowered_comparator" }
                    } else { "" };
                    if !want.is_empty() && view.name != want {
                        world.set_block(p.dim, p.pos,
                            &view.clone().renamed(want));
                    }
                    // Comparator front-torch state follows the
                    // output (name above is canonical; this bit
                    // is synced from it, never seeded from).
                    if is_comparator(view.short()) {
                        let cur = world.block(p.dim, p.pos);
                        if cur.boolean("output_lit_bit", false)
                            != (p.value > 0) {
                            world.set_block(p.dim, p.pos, &cur
                                .with_int("output_lit_bit",
                                          (p.value > 0) as i64));
                        }
                    }
                    self.recompute(world, p.dim, p.pos, now, effects);
                }
                PendingKind::DispenseFire => {
                    // Fires even if power dropped meanwhile
                    // (Horizon scheduled dispenser/crafter tick
                    // is unconditional), if the block is still
                    // a dispenser/dropper/crafter.
                    let view = world.block(p.dim, p.pos);
                    if matches!(view.short(),
                        "dispenser" | "dropper" | "crafter") {
                        effects.push(Effect::Dispense {
                            dim: p.dim, pos: p.pos,
                        });
                    }
                }
                PendingKind::LampOff => {
                    // Only if still unpowered at fire time.
                    if self.input_power(p.dim, p.pos) == 0 {
                        let view = world.block(p.dim, p.pos);
                        if view.short() == "lit_redstone_lamp" {
                            world.set_block(p.dim, p.pos, &view
                                .clone()
                                .renamed("minecraft:redstone_lamp"));
                        }
                    }
                }
                PendingKind::ObserverOff => {
                    let view = world.block(p.dim, p.pos);
                    if view.short() == "observer"
                        && view.boolean("powered_bit", false) {
                        world.set_block(p.dim, p.pos,
                            &view.clone().with_int("powered_bit", 0));
                    }
                    self.recompute(world, p.dim, p.pos, now, effects);
                }
                PendingKind::SourceOff => {
                    // A later re-press extended the pulse.
                    if now < self.source_until
                        .get(&(p.dim, p.pos)).copied().unwrap_or(0) {
                        continue;
                    }
                    self.source_until.remove(&(p.dim, p.pos));
                    self.source_signal.insert((p.dim, p.pos), 0);
                    let view = world.block(p.dim, p.pos);
                    if !source_signal_owner(view.short())
                        || self.source_kind.get(&(p.dim, p.pos))
                            .map(|k| k != view.short())
                            .unwrap_or(false) {
                        // BH wave18: the pulsed source
                        // is gone (or swapped kind);
                        // expiry clears only the
                        // in-memory signal, never flips
                        // or writes state on the
                        // replacement.
                        self.source_signal
                            .remove(&(p.dim, p.pos));
                        self.source_kind
                            .remove(&(p.dim, p.pos));
                    } else if view.short().ends_with("_button")
                        && view.boolean("button_pressed_bit", false) {
                        world.set_block(p.dim, p.pos, &view.clone()
                            .with_int("button_pressed_bit", 0));
                    } else if view.short() == "lever" {
                        // Lever pulse expiry (BH wave6):
                        // `open_bit` is canonical, so the
                        // expiry flips it off -- clearing
                        // only the override left the lever
                        // visibly on and still powering.
                        // BH wave34: run even when already
                        // off (direct state flip inside
                        // the window) so the stale
                        // `redstone_signal` mirror is
                        // stripped, and drop the 0
                        // override inserted above -- a
                        // lever carries none, and a silent
                        // replacement must not inherit it.
                        self.source_signal
                            .remove(&(p.dim, p.pos));
                        self.source_kind
                            .remove(&(p.dim, p.pos));
                        let out = lever_with_state(&view, false);
                        if out != view {
                            world.set_block(p.dim, p.pos, &out);
                        }
                    } else if view.short()
                        .ends_with("_pressure_plate") {
                        // BH wave30: expiry ends the
                        // plate's canonical signal too,
                        // or the occupancy fallback
                        // revives the pulsed set at the
                        // due tick (see `set_source`).
                        self.plate_signal
                            .insert((p.dim, p.pos), 0);
                        self.plate_until
                            .remove(&(p.dim, p.pos));
                        self.plate_last_report
                            .remove(&(p.dim, p.pos));
                        self.write_signal_state(
                            world, p.dim, p.pos, &view, 0);
                    } else if source_power_is_live_only(view.short()) {
                        // Expiry is just the in-memory signal
                        // dropping to 0 (lightning rod
                        // included, BH wave31); never write
                        // a fake
                        // `redstone_signal` state (strip a
                        // stale one if present).
                        let mut out = view.clone();
                        out.states.retain(
                            |(k, _)| k != "redstone_signal");
                        if out != view {
                            world.set_block(p.dim, p.pos, &out);
                        }
                    }
                    self.recompute(world, p.dim, p.pos, now, effects);
                }
            }
        }
        // Repeating command blocks execute every tick while
        // powered (impulse/chain fire from recompute edges).
        if !self.repeat_command_blocks.is_empty() {
            let cells: Vec<(i32, Pos)> = self.repeat_command_blocks
                .iter().copied().collect();
            for (dim, pos) in cells {
                if world.block(dim, pos).short()
                    != "repeating_command_block"
                    || self.input_power(dim, pos) == 0 {
                    self.repeat_command_blocks.remove(&(dim, pos));
                    continue;
                }
                effects.push(Effect::Custom {
                    dim, pos, payload: COMMAND_BLOCK_TRIGGER,
                });
            }
        }
        // Plate re-check expiry (BH wave25): the
        // check is anchored at the press / last
        // check, so expiry = not reported occupied
        // at the check, however recently before it
        // the entity stepped off. A plate held by
        // `set_source` is exempt (BH wave30).
        let expired: Vec<(i32, Pos)> = self.plate_until.iter()
            .filter(|(k, until)| self.plate_check_clears(k, **until, now)
                && self.plate_signal.get(k).copied().unwrap_or(0) > 0
                && !self.plate_held_by_set_source(k))
            .map(|(k, _)| *k).collect();
        for (dim, pos) in expired {
            self.plate_signal.insert((dim, pos), 0);
            self.plate_last_report.remove(&(dim, pos));
            let view = world.block(dim, pos);
            // BH wave18: only a plate still at the
            // cell gets its signal state written;
            // a replacement block must not gain a
            // `redstone_signal` state.
            if view.short().ends_with("_pressure_plate") {
                self.write_signal_state(world, dim, pos,
                                        &view, 0);
            } else {
                self.plate_signal.remove(&(dim, pos));
                self.plate_until.remove(&(dim, pos));
            }
            self.recompute(world, dim, pos, now, effects);
        }
        // Daylight detectors refresh every 20 ticks.
        if now.saturating_sub(self.last_daylight_check) >= 20
            && !self.daylight_cells.is_empty() {
            self.last_daylight_check = now;
            let cells: Vec<(i32, Pos)> =
                self.daylight_cells.iter().copied().collect();
            for (dim, pos) in cells {
                let view = world.block(dim, pos);
                let inverted = view.short()
                    == "daylight_detector_inverted";
                if !matches!(view.short(), "daylight_detector"
                    | "daylight_detector_inverted") {
                    self.daylight_cells.remove(&(dim, pos));
                    continue;
                }
                let signal = daylight_signal(ctx.time_of_day, inverted);
                if view.int("redstone_signal", -1) != signal as i64 {
                    self.write_signal_state(world, dim, pos, &view,
                                            signal);
                    self.recompute(world, dim, pos, now, effects);
                }
            }
        }
        // Comparator container/analog inputs that
        // changed with no block notify (BH wave7).
        self.poll_comparator_inputs(world, now, effects);
        // Piston moves due this tick fire last (PISTON_DELAY
        // SS3.4): diode/torch/source/plate/daylight work due
        // at `now` recomputes first and queues any reversal
        // due now+2; the move itself still fires at `now`.
        // NOT in tick_horizon: Horizon owns timing there.
        self.fire_due_piston_moves(world, now, effects);
    }
}

// ---------------------------------------------------------------------------
// Network recompute: collect, relax wire/strong power, apply devices
// ---------------------------------------------------------------------------

impl RedstoneEngine {
    /// Recompute the redstone network around `seed`. Public for the
    /// coordinator (e.g. after bulk edits); normally driven by
    /// `on_block_changed` / `tick` / `set_source`.
    pub fn recompute(&mut self, world: &mut dyn BlockWorld, dim: i32,
                     seed: Pos, now: u64, effects: &mut Vec<Effect>) {
        self.last_now = now;
        // BH-lane8: attached, "recompute" is a Horizon
        // neighbour update at the seed; the signal graph,
        // diode delays and piston events are Horizon's.
        if self.horizon_attached() {
            self.register_comparators_around(world, dim, seed);
            if self.horizon_drive(world, dim, seed, now, effects)
            {
                return;
            }
        }
        self.recompute_depth(world, dim, seed, now, effects, 0);
    }

    /// Attached per-tick work that is NOT Horizon's scheduled
    /// ticks (BlockTickEngine drives those once): source-pulse
    /// expiry, plate hold expiry, daylight re-notify, and
    /// repeating-command-block firing from Horizon signals.
    fn tick_horizon(&mut self, world: &mut dyn BlockWorld,
                    now: u64, ctx: &TickCtx,
                    effects: &mut Vec<Effect>) {
        let mut due: Vec<Pending> = Vec::new();
        self.pending.retain(|p| {
            if p.due <= now { due.push(*p); false } else { true }
        });
        for p in due {
            if !matches!(p.kind, PendingKind::SourceOff) {
                continue; // native device outputs: Horizon's now
            }
            if now < self.source_until
                .get(&(p.dim, p.pos)).copied().unwrap_or(0) {
                continue; // re-press extended the pulse
            }
            self.source_until.remove(&(p.dim, p.pos));
            self.source_signal.insert((p.dim, p.pos), 0);
            let view = world.block(p.dim, p.pos);
            if !source_signal_owner(view.short())
                || self.source_kind.get(&(p.dim, p.pos))
                    .map(|k| k != view.short())
                    .unwrap_or(false) {
                // BH wave18: pulsed source gone /
                // swapped -- never write
                // `redstone_signal=0` onto the
                // replacement block.
                self.source_signal.remove(&(p.dim, p.pos));
                self.source_kind.remove(&(p.dim, p.pos));
                self.horizon_drive(world, p.dim, p.pos,
                                   now, effects);
                continue;
            }
            let mut out = view.clone();
            if view.short().ends_with("_button") {
                out.set_int("button_pressed_bit", 0);
            }
            if view.short() == "observer" {
                // BH wave29: expiry ends the pulse
                // window `set_source` opened, bit
                // included -- `redstone_signal=0`
                // alone left `powered_bit` 1.
                self.observer_pulse_until
                    .remove(&(p.dim, p.pos));
                out.set_int("powered_bit", 0);
            }
            if view.short() == "lever" {
                // Lever pulse expiry (BH wave6): flip
                // the canonical `open_bit` off too --
                // `redstone_signal=0` alone left Horizon
                // reading a powered lever. BH wave34:
                // drop the 0 override inserted above,
                // as native -- a lever carries none.
                self.source_signal.remove(&(p.dim, p.pos));
                self.source_kind.remove(&(p.dim, p.pos));
                out = lever_with_state(&out, false);
            }
            if view.short().ends_with("_pressure_plate") {
                // BH wave30: canonical plate signal
                // ends with the pulse, as native.
                self.plate_signal.insert((p.dim, p.pos), 0);
                self.plate_until.remove(&(p.dim, p.pos));
                self.plate_last_report
                    .remove(&(p.dim, p.pos));
            }
            if source_power_is_live_only(view.short()) {
                // Target/sculk/jukebox/lightning rod have
                // no Bedrock power state: expiry clears
                // only the in-memory signal
                // (above); strip a stale invented state
                // instead of writing `redstone_signal=0`.
                out.states.retain(|(k, _)| k != "redstone_signal");
            } else {
                out.set_int("redstone_signal", 0);
            }
            if out != view {
                world.set_block(p.dim, p.pos, &out);
            }
            self.horizon_drive(world, p.dim, p.pos, now, effects);
        }
        // Plate re-check expiry (BH wave25, same
        // anchored check as the native tick; held
        // `set_source` plates exempt, BH wave30).
        let expired: Vec<(i32, Pos)> = self.plate_until.iter()
            .filter(|(k, until)| self.plate_check_clears(k, **until, now)
                && self.plate_signal.get(k).copied()
                    .unwrap_or(0) > 0
                && !self.plate_held_by_set_source(k))
            .map(|(k, _)| *k).collect();
        for (dim, pos) in expired {
            self.plate_signal.insert((dim, pos), 0);
            self.plate_last_report.remove(&(dim, pos));
            let view = world.block(dim, pos);
            if view.short().ends_with("_pressure_plate") {
                self.write_signal_state(world, dim, pos,
                                        &view, 0);
            } else {
                self.plate_signal.remove(&(dim, pos));
                self.plate_until.remove(&(dim, pos));
            }
            self.horizon_drive(world, dim, pos, now, effects);
        }
        // Daylight detectors: Horizon derives power from sky
        // light/time on notify; re-notify as time moves.
        if now.saturating_sub(self.last_daylight_check) >= 20
            && !self.daylight_cells.is_empty() {
            self.last_daylight_check = now;
            let cells: Vec<(i32, Pos)> =
                self.daylight_cells.iter().copied().collect();
            for (dim, pos) in cells {
                if !matches!(world.block(dim, pos).short(),
                    "daylight_detector"
                    | "daylight_detector_inverted") {
                    self.daylight_cells.remove(&(dim, pos));
                    continue;
                }
                self.horizon_drive(world, dim, pos, now, effects);
            }
        }
        // Comparator container/analog inputs that
        // changed with no block notify (BH wave7):
        // recompute routes to the Horizon neighbour
        // update while attached.
        self.poll_comparator_inputs(world, now, effects);
        // Repeating command blocks fire while Horizon says
        // they are powered.
        if !self.repeat_command_blocks.is_empty() {
            let cells: Vec<(i32, Pos)> = self
                .repeat_command_blocks.iter().copied().collect();
            for (dim, pos) in cells {
                if world.block(dim, pos).short()
                    != "repeating_command_block" {
                    self.repeat_command_blocks.remove(&(dim, pos));
                    continue;
                }
                let powered = self.horizon_signals(
                    world, dim, pos, Direction::Up, now)
                    .map(|(best, direct, _)| best.max(direct) > 0)
                    .unwrap_or(false);
                if powered {
                    effects.push(Effect::Custom {
                        dim, pos,
                        payload: COMMAND_BLOCK_TRIGGER });
                }
            }
        }
        let _ = ctx;
    }

    /// BH wave47 speed: one-shot index of this
    /// dimension's scheduled lamp-offs (by position)
    /// and torch toggles (by position + value), so
    /// the device loop below stops retain/any-
    /// scanning the whole pending queue for every
    /// lamp/torch node -- O((lamps + torches) x
    /// pending) per recompute in a large circuit,
    /// now O(pending + lamps + torches). Membership
    /// is exactly the old predicates: kind,
    /// dimension and position must match, plus the
    /// toggle value for torches. The caller keeps
    /// the index exact on every push/cancel it
    /// makes; the other device arms push other
    /// kinds and `diode_update` retains only
    /// `DiodeOutput`, so neither can stale it.
    fn device_pending_index(pending: &[Pending], dim: i32)
        -> (HashSet<Pos>, HashSet<(Pos, i32)>)
    {
        let mut lamp_off = HashSet::new();
        let mut torch_toggle = HashSet::new();
        for pd in pending {
            if pd.dim != dim { continue; }
            match pd.kind {
                PendingKind::LampOff => {
                    lamp_off.insert(pd.pos);
                }
                PendingKind::TorchToggle => {
                    torch_toggle.insert((pd.pos, pd.value));
                }
                _ => {}
            }
        }
        (lamp_off, torch_toggle)
    }

    fn recompute_depth(&mut self, world: &mut dyn BlockWorld, dim: i32,
                       seed: Pos, now: u64, effects: &mut Vec<Effect>,
                       depth: u32) {
        if depth > 4 { return; }
        // --- collect network ---
        let mut nodes: HashSet<Pos> = HashSet::new();
        let mut views: HashMap<Pos, BlockView> = HashMap::new();
        // BH wave49 speed: cells a relevant node
        // probed and proved neither relevant nor
        // solid (air and friends). No source can
        // ever accept such a cell, yet every wire
        // beside/above/below it re-probed it --
        // the cell above a straight wire run was
        // read six times (block + solidity, from
        // three wires) per recompute. The world
        // does not change during collect (wave40),
        // so remembering the rejection is exact.
        // A non-relevant cell probed from a solid
        // node is NOT remembered: solidity was
        // never tested there, and a relevant node
        // may still accept it as a conductor.
        let mut rejected: HashSet<Pos> = HashSet::new();
        let mut queue: VecDeque<Pos> = VecDeque::new();
        let push = |p: Pos, nodes: &mut HashSet<Pos>,
                        queue: &mut VecDeque<Pos>| {
            if nodes.insert(p) { queue.push_back(p); }
        };
        push(seed, &mut nodes, &mut queue);
        for d in DIRS6 { push(add(seed, d), &mut nodes, &mut queue); }
        while let Some(p) = queue.pop_front() {
            if nodes.len() > 8192 { break; }
            // BH wave40 speed: an accepted candidate's
            // probe view is cached in `views` below, so
            // popping it must not read the cell again
            // (the world does not change during collect);
            // only the seed and its six neighbours, which
            // were pushed unprobed, read here. Relevant
            // nodes are never solid conductors, so the
            // solidity probe -- a second world read under
            // the default `is_solid` -- is skipped for
            // them instead of running and being masked.
            // The short-name flags are read off the view
            // before it moves, dropping the per-node
            // `to_string` allocation.
            let view = match views.remove(&p) {
                Some(v) => v,
                None => world.block(dim, p),
            };
            let wire_node = is_wire(view.short());
            let rail_node = matches!(view.short(),
                "golden_rail" | "activator_rail");
            let relevant = is_relevant(&view.name);
            views.insert(p, view);
            let solid = !relevant && world.is_solid(dim, p);
            if !relevant && !solid { continue; }
            // Relevant nodes expand to relevant + solid conductors;
            // solid conductors expand only back to relevant nodes
            // (otherwise the BFS floods all terrain).
            // BH wave41 speed: neighbours go in a stack
            // buffer, not a fresh Vec per collected node
            // (up to 8192 allocations per recompute).
            // Capacity: 6 face neighbours + 8 wire
            // diagonals; a rail node is never a wire
            // node, and its <=4 exit cells fit the same
            // buffer. Order is unchanged.
            let mut neigh = [(0, 0, 0); 14];
            let mut neigh_len = 0;
            for d in DIRS6 {
                neigh[neigh_len] = add(p, d);
                neigh_len += 1;
            }
            if wire_node {
                for d in DIRS4 {
                    neigh[neigh_len] = add(p, (d.0, 1, d.2));
                    neigh[neigh_len + 1] =
                        add(p, (d.0, -1, d.2));
                    neigh_len += 2;
                }
            }
            if rail_node {
                // Slope exits are diagonal: without this
                // the next rail up the slope is collected
                // only if another node neighbours it, so
                // a slope chain could stop mid-climb
                // (BH wave16).
                for (off, below) in rail_power_exits(
                    views[&p].int("rail_direction", 0)) {
                    neigh[neigh_len] = add(p, *off);
                    neigh_len += 1;
                    if *below {
                        neigh[neigh_len] =
                            add(add(p, *off), (0, -1, 0));
                        neigh_len += 1;
                    }
                }
            }
            for n in neigh[..neigh_len].iter().copied() {
                if (n.0 - seed.0).abs() > 96
                    || (n.1 - seed.1).abs() > 32
                    || (n.2 - seed.2).abs() > 96 {
                    continue;
                }
                if nodes.contains(&n)
                    || rejected.contains(&n) {
                    continue;
                }
                let nv = world.block(dim, n);
                if is_relevant(&nv.name) {
                    // BH wave40: keep the probe view;
                    // the pop reuses it (see above)
                    // instead of reading the cell a
                    // second time.
                    views.insert(n, nv);
                    push(n, &mut nodes, &mut queue);
                } else if relevant {
                    if world.is_solid(dim, n) {
                        views.insert(n, nv);
                        push(n, &mut nodes, &mut queue);
                    } else {
                        // BH wave49: proven
                        // uncollectable (see
                        // `rejected` above); later
                        // neighbours skip the probe.
                        rejected.insert(n);
                    }
                }
            }
        }
        for p in &nodes {
            views.entry(*p).or_insert_with(|| world.block(dim, *p));
            if matches!(views[p].short(), "daylight_detector"
                | "daylight_detector_inverted") {
                self.daylight_cells.insert((dim, *p));
                // BH wave21: refresh the signal from
                // the last tick's time BEFORE wire
                // relaxation reads it, so a freshly
                // placed detector (registry default
                // signal 0) drives its wire on the
                // placement recompute instead of up
                // to 20 ticks later at the periodic
                // tick refresh. The snapshot view is
                // updated with the world write so
                // `source_out` and the device arm
                // see the same value this recompute.
                let inverted = views[p].short()
                    == "daylight_detector_inverted";
                let signal = daylight_signal(
                    self.horizon_ctx.time_of_day, inverted);
                if views[p].int("redstone_signal", -1)
                    != signal as i64 {
                    let view = views[p].clone();
                    self.write_signal_state(
                        world, dim, *p, &view, signal);
                    views.insert(*p, world.block(dim, *p));
                }
            }
            if is_comparator(views[p].short()) {
                // Contents-driven input tracking (BH
                // wave7): this recompute already
                // evaluates the comparator, so the
                // signature stored is the one just read.
                self.register_comparator(world, dim, *p);
            }
        }
        // Seed/sync diode outputs from the Bedrock powered /
        // unpowered block name BEFORE wire relaxation: a
        // structure-placed powered_repeater the engine has
        // never ticked otherwise reads diode_out=0, feeds its
        // wire 0, and -- desired == current in diode_update --
        // never schedules a correction. With a pending output
        // the name legitimately lags the output, so only sync
        // cells with nothing scheduled.
        // BH wave45 speed: index this dimension's
        // scheduled diode outputs once (lazily, on
        // the first diode met) instead of scanning
        // the whole pending queue for every diode
        // node -- O(diodes x pending) per recompute
        // in a large circuit, now O(pending +
        // diodes). Membership is exactly the old
        // predicate: kind, dimension, position and
        // diode-kind tag must all match.
        let mut scheduled_diodes:
            Option<HashSet<(Pos, i32)>> = None;
        for p in &nodes {
            let view = &views[p];
            if is_repeater(view.short())
                || is_comparator(view.short()) {
                let initial = diode_initial_output(view);
                let scheduled = scheduled_diodes
                    .get_or_insert_with(|| {
                        self.pending.iter()
                            .filter(|pd| {
                                pd.kind
                                    == PendingKind::DiodeOutput
                                    && pd.dim == dim
                            })
                            .map(|pd| (pd.pos, pd.aux))
                            .collect()
                    })
                    .contains(&(*p, diode_kind_aux(view)));
                let entry = self.diode_out
                    .entry((dim, *p)).or_insert(initial);
                if !scheduled && (initial > 0) != (*entry > 0) {
                    *entry = initial;
                }
            }
        }

        // --- wire power + strong/weak power ---
        // Exact fixed point of the old 128-round
        // relaxation, without rescanning every node
        // (and re-running `wire_points_toward` for
        // every solid) up to ~16 times: strong power
        // reads only source/diode/torch/observer
        // state, all fixed during a recompute, so it
        // is computed once; weak power never feeds
        // wire or strong power, so it is computed
        // once from the final wire map; and
        // wire-to-wire power decays by exactly 1 per
        // step, so seeding each wire from its
        // non-wire neighbours and then propagating
        // in descending power buckets (15 down to 2)
        // reaches the same values the relaxation
        // converged to -- an upgrade to level L can
        // only come from level L + 1, already drained.
        let mut wire: HashMap<Pos, i32> = HashMap::new();
        let mut strong: HashMap<Pos, i32> = HashMap::new();
        // BH wave20: weak power a conductor receives
        // from wire pointing into it or sitting on
        // top of it. A weakly powered conductor
        // activates adjacent mechanism components
        // and diode inputs, but never powers wire
        // (that is what strong power is for) and
        // never chains into the next conductor:
        // only direct wire neighbours feed this map.
        let mut weak: HashMap<Pos, i32> = HashMap::new();
        let mut wires: Vec<Pos> = Vec::new();
        let mut solids: Vec<Pos> = Vec::new();
        for p in &nodes {
            let view = &views[p];
            if is_wire(view.short()) {
                wires.push(*p);
            } else if !is_relevant(&view.name)
                && world.is_solid(dim, *p) {
                // BH wave40: relevance first, as in
                // collect -- a relevant non-wire node
                // (lever, torch, diode, lamp) is never
                // a solid conductor, so its solidity
                // probe was a wasted world read.
                solids.push(*p);
                let mut best = 0;
                for d in DIRS6 {
                    let n = add(*p, d);
                    if let Some(nv) = views.get(&n) {
                        best = best.max(self.strong_into(
                            dim, *p, n, nv, now));
                    }
                }
                strong.insert(*p, best);
            }
        }
        // Seed wires from non-wire neighbours only
        // (empty wire map: a wire neighbour would
        // contribute seed - 1, which the bucket
        // propagation below supplies exactly).
        let no_wire: HashMap<Pos, i32> = HashMap::new();
        let mut buckets: [Vec<Pos>; 16] =
            std::array::from_fn(|_| Vec::new());
        for p in &wires {
            let mut best = 0;
            for d in DIRS6.iter().copied().chain(
                DIRS4.iter().flat_map(|d| {
                    [(d.0, 1, d.2), (d.0, -1, d.2)]
                })) {
                let n = add(*p, d);
                if let Some(nv) = views.get(&n) {
                    if !is_wire(nv.short()) {
                        best = best.max(self.power_into(
                            world, dim, *p, true, n, nv,
                            &no_wire, &strong, &weak, now));
                    }
                }
            }
            let best = best.clamp(0, 15);
            wire.insert(*p, best);
            if best > 1 {
                buckets[best as usize].push(*p);
            }
        }
        for level in (2..=15usize).rev() {
            while let Some(p) = buckets[level].pop() {
                // Stale bucket entry: this wire was
                // upgraded past `level` after seeding.
                if wire.get(&p).copied().unwrap_or(0)
                    != level as i32 {
                    continue;
                }
                let cand = level as i32 - 1;
                for d in DIRS6.iter().copied().chain(
                    DIRS4.iter().flat_map(|d| {
                        [(d.0, 1, d.2), (d.0, -1, d.2)]
                    })) {
                    let n = add(p, d);
                    // BH wave48 speed: one mutable
                    // lookup per neighbour instead of
                    // contains + index + insert (three
                    // hashes of the same cell on the
                    // hottest propagation loop, up to
                    // 14 neighbours per wire). The
                    // slope probe below borrows only
                    // `world`, never `wire`, so holding
                    // the entry across it is exact: a
                    // blocked climb leaves the value
                    // untouched, as the old insert
                    // simply never ran.
                    let Some(cur) = wire.get_mut(&n) else {
                        continue;
                    };
                    if *cur >= cand {
                        continue;
                    }
                    // Slope cut-off, same rule as the
                    // wire arm of `power_into`: a solid
                    // above the lower wire blocks the
                    // diagonal climb.
                    if n.1 != p.1 {
                        let lower = if p.1 < n.1 { p } else { n };
                        let above = add(lower, (0, 1, 0));
                        if above != p && above != n
                            && world.is_solid(dim, above)
                            && world.block(dim, above).short()
                                != "redstone_wire" {
                            continue;
                        }
                    }
                    *cur = cand;
                    if cand > 1 {
                        buckets[cand as usize].push(n);
                    }
                }
            }
        }
        for p in &solids {
            let mut best_weak = 0;
            for d in DIRS6 {
                let n = add(*p, d);
                if let Some(nv) = views.get(&n) {
                    if is_wire(nv.short()) {
                        best_weak = best_weak.max(
                            self.power_into(
                                world, dim, *p, false,
                                n, nv, &wire, &strong,
                                &weak, now));
                    }
                }
            }
            weak.insert(*p, best_weak);
        }

        // --- apply wire state ---
        for (p, power) in &wire {
            self.wire_power.insert((dim, *p), *power);
            // BH wave40: the collect snapshot is the
            // wire's current view -- nothing between
            // collect and here writes a wire cell
            // (daylight refresh writes detectors only,
            // diode seeding writes nothing) -- so
            // re-reading every wire from the world
            // was one wasted read per wire per
            // recompute.
            let view = &views[p];
            if is_wire(view.short()) {
                self.write_signal_state(
                    world, dim, *p, view, *power);
            }
        }

        // Powered/activator rails: a rail receiving power directly
        // powers same-type rails up to 8 cells away along the line
        // (including one-block slopes), vanilla propagation.
        let mut rail_powered: HashSet<Pos> = HashSet::new();
        {
            let mut queue: VecDeque<(Pos, i32)> = VecDeque::new();
            for p in &nodes {
                let short = views[p].short();
                if matches!(short, "golden_rail" | "activator_rail")
                    && self.cell_input(world, dim, *p, &views,
                                       &wire, &strong, &weak, now) > 0 {
                    rail_powered.insert(*p);
                    queue.push_back((*p, 0));
                }
            }
            while let Some((p, dist)) = queue.pop_front() {
                if dist >= 8 { continue; }
                // BH wave41 speed: borrow the short
                // name instead of allocating a String
                // per rail popped from the queue.
                let short = views[&p].short();
                let dir = views[&p].int("rail_direction", 0);
                // Horizon `powered_rail_find` (BH
                // wave16): only this rail's own shape
                // exits conduct -- flat/low exits also
                // check one below, the ascending high
                // exit does not -- and a perpendicular-
                // axis neighbour never conducts. The old
                // all-directions dy -1/0/+1 flood powered
                // rails beside and above the track.
                for (off, below) in rail_power_exits(dir) {
                    // BH wave41 speed: at most two
                    // candidates per exit, so a stack
                    // pair replaces the per-exit Vec.
                    let cands = [Some(add(p, *off)),
                        below.then(|| add(add(p, *off),
                                          (0, -1, 0)))];
                    for n in cands.into_iter().flatten() {
                        if rail_powered.contains(&n) { continue; }
                        if views.get(&n)
                            .map(|v| v.short() == short
                                && rail_directions_conduct(
                                    dir,
                                    v.int("rail_direction", 0)))
                            .unwrap_or(false) {
                            rail_powered.insert(n);
                            queue.push_back((n, dist + 1));
                        }
                    }
                }
            }
        }

        // --- devices, diodes, torches ---
        // BH wave47: built lazily on the first
        // lamp/torch that needs it (see
        // `device_pending_index`); a recompute with
        // neither never scans the queue for it.
        let mut device_pending:
            Option<(HashSet<Pos>, HashSet<(Pos, i32)>)> = None;
        for p in &nodes {
            // BH wave42 speed: borrow the collect
            // snapshot instead of cloning the
            // BlockView (and allocating a String
            // for its short name) for every node
            // on every recompute -- wires, the
            // majority of a large network, were
            // cloned only to be skipped below.
            // Nothing in this loop mutates
            // `views`; arms that write the world
            // already cloned from the snapshot
            // (or re-read the cell, door arm).
            let view = &views[p];
            let short = view.short();
            if is_wire(short) { continue; }
            // A piston is not powered from its front face
            // (Horizon piston_neighbor_signal skips push dir;
            // Bedrock has no quasi-connectivity above either).
            let input = if is_piston(&view.name) {
                self.piston_input(world, dim, *p, view, &views,
                                  &wire, &strong, &weak, now)
            } else {
                self.cell_input(world, dim, *p, &views,
                                &wire, &strong, &weak, now)
            };
            let prev = self.prev_input(dim, *p, short);
            if is_device(&view.name) || is_torch(short)
                || is_repeater(short) || is_comparator(short) {
                self.input_power.insert((dim, *p), input);
                self.record_input_kind(dim, *p, short);
            }
            let rising = prev == 0 && input > 0;
            match short {
                "redstone_lamp" | "lit_redstone_lamp"
                    if input > 0 => {
                    // BH wave18: power returned before
                    // the 4-tick LampOff fired -- cancel
                    // it, or the NEXT power loss inherits
                    // this deadline and the lamp turns
                    // off early (the dedup below would
                    // not schedule a fresh one).
                    // BH wave47: the retain (a full
                    // queue walk) runs only when the
                    // index says a lamp-off for this
                    // cell is actually scheduled.
                    let index = device_pending
                        .get_or_insert_with(|| {
                            Self::device_pending_index(
                                &self.pending, dim)
                        });
                    if index.0.remove(p) {
                        self.pending.retain(|pd| !(
                            pd.kind == PendingKind::LampOff
                                && pd.dim == dim
                                && pd.pos == *p));
                    }
                    if short == "redstone_lamp" {
                        world.set_block(dim, *p, &view.clone()
                            .renamed(
                                "minecraft:lit_redstone_lamp"));
                    }
                }
                "lit_redstone_lamp" if input == 0 => {
                    // Horizon lamp_neighbor_changed: turning on
                    // is instant, turning off takes 4 ticks.
                    let index = device_pending
                        .get_or_insert_with(|| {
                            Self::device_pending_index(
                                &self.pending, dim)
                        });
                    if index.0.insert(*p) {
                        self.pending.push(Pending {
                            due: now.saturating_add(4), dim, pos: *p,
                            kind: PendingKind::LampOff, value: 0, aux: 0,
                        });
                    }
                }
                "hopper" => {
                    let locked = input > 0;
                    if view.boolean("toggle_bit", false) != locked {
                        world.set_block(dim, *p, &view.clone()
                            .with_int("toggle_bit", locked as i64));
                    }
                }
                "golden_rail" | "activator_rail" => {
                    let powered = rail_powered.contains(p);
                    if view.boolean("rail_data_bit", false) != powered {
                        world.set_block(dim, *p, &view.clone()
                            .with_int("rail_data_bit", powered as i64));
                    }
                }
                _ if is_copper_bulb(short) => {
                    // Toggle `lit` on the rising power edge only;
                    // `powered_bit` tracks current input so a
                    // recompute/reload while powered does not
                    // re-toggle. Comparator reads lit as 15.
                    let powered = input > 0;
                    let was_powered =
                        view.boolean("powered_bit", false);
                    let mut lit = view.boolean("lit", false);
                    if powered && !was_powered {
                        lit = !lit;
                    }
                    if was_powered != powered
                        || view.boolean("lit", false) != lit {
                        world.set_block(dim, *p, &view.clone()
                            .with_int("powered_bit", powered as i64)
                            .with_int("lit", lit as i64));
                    }
                }
                "dispenser" | "dropper" | "crafter" => {
                    // BH wave18: `triggered_bit` is the
                    // canonical edge truth (vanilla
                    // `triggered`), not only the cached
                    // previous input -- a fresh engine
                    // recomputing an already-triggered
                    // powered dispenser (chunk reload /
                    // structure placement) read prev=0
                    // and refired it with no real edge.
                    let was_triggered =
                        view.boolean("triggered_bit", false);
                    if was_triggered != (input > 0) {
                        world.set_block(dim, *p, &view.clone()
                            .with_int("triggered_bit",
                                      (input > 0) as i64));
                    }
                    // BH wave19: canonical triggered_bit
                    // alone decides (Horizon
                    // `dispenser_neighbor_changed`:
                    // trigger && !triggered) -- the
                    // cached previous input must not
                    // suppress a fresh untriggered
                    // dispenser placed/swapped into
                    // power, and wave18's triggered
                    // truth still stops refires.
                    if input > 0 && !was_triggered {
                        // Horizon dispenser/crafter neighbour
                        // rule: fire 4 ticks after the edge.
                        // Bedrock: no quasi-connectivity, the
                        // cell above is NOT read.
                        self.pending.push(Pending {
                            due: now.saturating_add(4), dim, pos: *p,
                            kind: PendingKind::DispenseFire,
                            value: 0, aux: 0,
                        });
                    }
                }
                "command_block" => {
                    if rising {
                        effects.push(Effect::Custom {
                            dim, pos: *p,
                            payload: COMMAND_BLOCK_TRIGGER,
                        });
                    }
                }
                "repeating_command_block" => {
                    if input > 0 {
                        self.repeat_command_blocks
                            .insert((dim, *p));
                    } else {
                        self.repeat_command_blocks
                            .remove(&(dim, *p));
                    }
                }
                // Chain command blocks are triggered by the
                // preceding command block, never by power.
                "detector_rail" => {
                    // BH wave21: `source_out`, not only
                    // the `source_signal` override -- a
                    // coordinator flipping
                    // `rail_data_bit` directly (the
                    // state fallback `source_out`
                    // honours) was overwritten back
                    // to 0 by this arm in the same
                    // recompute. An override, including
                    // an explicit 0, still wins there.
                    let on = self.source_out(dim, *p, view, now)
                        .unwrap_or(0) > 0;
                    if view.boolean("rail_data_bit", false) != on {
                        world.set_block(dim, *p, &view.clone()
                            .with_int("rail_data_bit", on as i64));
                    }
                }
                "tripwire_hook" => {
                    // BH wave21: same `source_out`
                    // rule as the detector rail above
                    // for a directly flipped
                    // `powered_bit`.
                    let on = self.source_out(dim, *p, view, now)
                        .unwrap_or(0) > 0;
                    if view.boolean("powered_bit", false) != on {
                        world.set_block(dim, *p, &view.clone()
                            .with_int("powered_bit", on as i64));
                    }
                }
                "observer" => {
                    // BH wave21: `powered_bit` mirrors
                    // the live pulse window. The pulse
                    // paths write it themselves, but a
                    // structure-placed observer carrying
                    // a stale powered_bit=1 (no pulse
                    // scheduled, output 0) kept the bit
                    // forever; syncing here clears it
                    // on the first recompute and keeps
                    // a live pulse's bit set.
                    let on = now < self.observer_pulse_until
                        .get(&(dim, *p)).copied().unwrap_or(0);
                    if view.boolean("powered_bit", false) != on {
                        world.set_block(dim, *p, &view.clone()
                            .with_int("powered_bit", on as i64));
                    }
                }
                "tnt" if rising => {
                    effects.push(Effect::PrimeTnt { dim, pos: *p });
                }
                "noteblock" if rising => {
                    // BH wave27: Horizon `note_play`
                    // sounds only with air above, or a
                    // mob/custom head above supplying
                    // its own instrument; ANY other
                    // block above (wire, torch, carpet,
                    // water, stone) muffles it.
                    let above = world.block(dim, add(*p, (0, 1, 0)));
                    let below =
                        world.block(dim, add(*p, (0, -1, 0)));
                    if let Some(instrument) =
                        note_play_instrument(above.short(),
                                             below.short()) {
                        effects.push(Effect::NotePlay {
                            dim, pos: *p,
                            pitch: self.note_pitch(dim, *p),
                            instrument,
                        });
                    }
                }
                "bell" => {
                    // BH wave21: Bedrock `toggle_bit`
                    // is the bell's powered state (the
                    // bridge maps it to Horizon
                    // `powered`, bell_neighbor_changed
                    // syncs it and rings on the rising
                    // edge). It was never written here
                    // and the ring read only the cached
                    // previous input, so a powered bell
                    // kept toggle_bit=0 on the wire and
                    // a fresh engine recomputing an
                    // already-powered bell re-rang it.
                    // The canonical bit now decides the
                    // edge, like the dispenser's
                    // `triggered_bit` (wave18).
                    let was_powered =
                        view.boolean("toggle_bit", false);
                    let powered = input > 0;
                    if was_powered != powered {
                        world.set_block(dim, *p, &view.clone()
                            .with_int("toggle_bit",
                                      powered as i64));
                    }
                    if powered && !was_powered {
                        effects.push(Effect::Sound {
                            dim, pos: *p,
                            name: "block.bell.hit",
                        });
                    }
                }
                _ if is_piston(&view.name) => {
                    // Extended state lives in the world (the
                    // arm-collision head), not only in this
                    // engine's map: re-sync on every recompute
                    // so a chunk-reloaded / structure-placed
                    // extended piston retracts when unpowered
                    // (and does not try to extend through its
                    // own head when powered), and a piston
                    // whose head was broken re-extends.
                    let extended = piston_head_extended(
                        world, dim, *p, view);
                    self.piston_extended
                        .insert((dim, *p), extended);
                    // Level-driven, UNCONDITIONAL: request()
                    // compares against the last queued target,
                    // so a reversal inside the delay window
                    // queues behind the pending move (short
                    // pulse). Gating on `extended` here would
                    // swallow that reversal (PISTON_DELAY SS4.2).
                    self.piston_delay.request(
                        dim, *p, piston_sticky(view),
                        piston_facing(view),
                        input > 0, extended, now);
                }
                _ if is_door(short)
                    || short.ends_with("_trapdoor")
                    || short == "trapdoor"
                    || short.ends_with("_fence_gate")
                    || short == "fence_gate" => {
                    // Vanilla: redstone drives doors/trapdoors/gates
                    // only on a power EDGE. Forcing open=input>0 on
                    // every notify undid hand toggles (EXBY phone:
                    // trapdoor opens, never closes / vice versa).
                    // Iron variants cannot be hand-toggled, so they
                    // stay level-driven.
                    //
                    // BH wave14: a door is ONE device over two
                    // cells -- vanilla powers it when EITHER
                    // half receives power. Evaluating each half
                    // on its own input (the old code) let the
                    // unpowered half close the door the powered
                    // half had just opened, depending on node
                    // iteration order (iron doors, level-driven,
                    // hit this on every recompute), and removing
                    // power from one half closed a wooden door
                    // still powered through the other. So the
                    // edge/level test uses the combined input
                    // and combined previous input of both
                    // halves. `input_power` still stores each
                    // cell's own input (inserted above); the
                    // other half's stored value is its previous
                    // input, or its current one if it was
                    // already evaluated this recompute -- either
                    // way the combined edge is the same (a half
                    // evaluated first already applied the
                    // combined result, the second then sees no
                    // new edge and writes nothing).
                    let other = if is_door(short) {
                        // Prefer the same-kind half with the
                        // opposite `upper_block_bit`; fall back
                        // to any same-kind neighbour vertically
                        // so a corrupt/missing bit cannot leave
                        // one half evaluating alone.
                        let upper = view
                            .boolean("upper_block_bit", false);
                        let mut fallback = None;
                        let mut found = None;
                        for dy in [1, -1] {
                            let cand = add(*p, (0, dy, 0));
                            let cv = world.block(dim, cand);
                            if cv.short() != short { continue; }
                            if cv.boolean("upper_block_bit", false)
                                != upper {
                                found = Some(cand);
                                break;
                            }
                            if fallback.is_none() {
                                fallback = Some(cand);
                            }
                        }
                        found.or(fallback)
                    } else {
                        None
                    };
                    let (input, prev) = match other {
                        Some(other) => {
                            let other_input = self.cell_input(
                                world, dim, other, &views,
                                &wire, &strong, &weak, now);
                            let other_prev = self.prev_input(
                                dim, other, short);
                            (input.max(other_input),
                             prev.max(other_prev))
                        }
                        None => (input, prev),
                    };
                    let edge = (prev > 0) != (input > 0);
                    let open = input > 0;
                    // Fresh view: the other half may already
                    // have synced this cell this recompute;
                    // the snapshot `view` would rewrite from
                    // stale state.
                    let cur = world.block(dim, *p);
                    let cur = if cur.short() == short {
                        cur
                    } else {
                        view.clone()
                    };
                    if (edge || short.starts_with("iron_"))
                        && cur.boolean("open_bit", false) != open {
                        world.set_block(dim, *p, &cur
                            .with_int("open_bit", open as i64));
                        if let Some(other) = other {
                            let ov = world.block(dim, other);
                            if ov.short() == short
                                && ov.boolean("open_bit", false)
                                    != open {
                                world.set_block(dim, other, &ov
                                    .with_int("open_bit",
                                              open as i64));
                            }
                        }
                    }
                }
                _ if is_torch(short) => {
                    let attached = torch_attached(*p, view);
                    let attached_power = self.cell_input(
                        world, dim, attached, &views, &wire, &strong, &weak,
                        now);
                    let want_on = attached_power == 0;
                    self.torch_want.insert((dim, *p), want_on);
                    let on = self.torch_on.get(&(dim, *p)).copied()
                        .unwrap_or(short == "redstone_torch");
                    self.torch_on.entry((dim, *p)).or_insert(on);
                    if want_on != on {
                        let index = device_pending
                            .get_or_insert_with(|| {
                                Self::device_pending_index(
                                    &self.pending, dim)
                            });
                        if index.1.insert(
                            (*p, want_on as i32)) {
                            self.pending.push(Pending {
                                due: now.saturating_add(2), dim, pos: *p,
                                kind: PendingKind::TorchToggle,
                                value: want_on as i32, aux: 0,
                            });
                        }
                    }
                }
                _ if is_repeater(short) || is_comparator(short) => {
                    self.diode_update(world, dim, *p, view, &views,
                                      &wire, &strong, &weak, now);
                }
                _ => {}
            }
        }

        // No instant piston loop: moves fire from native
        // tick at edge+2 (fire_due_piston_moves), each with
        // its own recompute; chains cascade +2 per piston.
        let _ = depth; // cap kept; no same-tick recursion left
    }

    /// `redstone_signal` state as a signal strength
    /// (BH wave37): clamp in the i64 domain first,
    /// like the wave35 analog states. Casting first
    /// wrapped a corrupt/structure state -- 2^32+9
    /// read as a live 9 and powered the wire,
    /// i64::MAX read as -1 and a full plate /
    /// detector read dead, and 16+ leaked above
    /// the vanilla 15 ceiling.
    fn state_signal(view: &BlockView) -> i32 {
        view.int("redstone_signal", 0).clamp(0, 15) as i32
    }

    /// Signal a source block emits (before direction rules).
    fn source_out(&self, dim: i32, pos: Pos, view: &BlockView,
                  now: u64) -> Option<i32> {
        // Lever truth is `open_bit` (BH wave6): a stale
        // `source_signal` override -- left by an earlier
        // source at this cell, or an old set_source --
        // must never power a lever that reads off, nor
        // keep one powered after a hand toggle-off.
        if view.short() == "lever" {
            return Some(if lever_on(view) { 15 } else { 0 });
        }
        if let Some(s) = self.source_signal.get(&(dim, pos)) {
            // BH wave18: the override belongs to the
            // source kind that set it, never to a
            // replacement block at the same cell.
            if source_signal_owner(view.short())
                && self.source_kind.get(&(dim, pos))
                    .map(|k| k == view.short())
                    .unwrap_or(true)
                && (*s > 0 || matches!(view.short(), "target"
                    | "tripwire_hook" | "detector_rail"
                    | "sculk_sensor" | "calibrated_sculk_sensor"
                    | "lightning_rod" | "trapped_chest"
                    | "lectern" | "jukebox")) {
                return Some(*s);
            }
        }
        Some(match view.short() {
            "lever" => if lever_on(view) { 15 } else { 0 },
            s if s.ends_with("_button") => {
                if view.boolean("button_pressed_bit", false) { 15 }
                else { 0 }
            }
            s if s.ends_with("_pressure_plate") => self.plate_signal
                .get(&(dim, pos)).copied()
                .unwrap_or_else(|| Self::state_signal(view)),
            "redstone_block" => 15,
            // BH wave30: trapped chest / lectern /
            // jukebox have no state fallback -- their
            // signal is the override, and a matching
            // kind already returned through the
            // identity gate above. Reading
            // `source_signal` here again bypassed
            // that gate on a silent kind swap.
            "trapped_chest" => 0,
            // State fallbacks when the coordinator flips the
            // block state instead of calling set_source.
            "tripwire_hook" => {
                if view.boolean("powered_bit", false) { 15 } else { 0 }
            }
            "detector_rail" => {
                if view.boolean("rail_data_bit", false) { 15 }
                else { 0 }
            }
            "lectern" => 0,
            // BH wave28: playing jukebox, live-only
            // override (see `jukebox_signal`); no
            // state fallback exists to read back
            // (BH wave30 gate note above).
            "jukebox" => 0,
            // BH wave31: the other live-only kinds
            // likewise have no state fallback -- a
            // matching override already returned
            // through the identity gate above, and
            // neither a sculk phase nor a lightning
            // rod's facing carries a strength, so
            // the honest fallback is a plain 0
            // (before, these fell through to
            // `None`, the only owners that did).
            "target" | "sculk_sensor"
            | "calibrated_sculk_sensor"
            | "lightning_rod" => 0,
            "daylight_detector" | "daylight_detector_inverted" => {
                Self::state_signal(view)
            }
            "observer" => {
                if now < self.observer_pulse_until
                    .get(&(dim, pos)).copied().unwrap_or(0) { 15 }
                else { 0 }
            }
            s if is_torch(s) => {
                let on = self.torch_on.get(&(dim, pos)).copied()
                    .unwrap_or(s == "redstone_torch");
                if on { 15 } else { 0 }
            }
            s if is_repeater(s) || is_comparator(s) => self.diode_out
                .get(&(dim, pos)).copied().unwrap_or(0),
            _ => return None,
        })
    }

    /// Power flowing from neighbour `from` into cell `target`.
    #[allow(clippy::too_many_arguments)]
    fn power_into(&self, world: &dyn BlockWorld, dim: i32,
                  target: Pos, target_is_wire: bool, from: Pos,
                  from_view: &BlockView, wire: &HashMap<Pos, i32>,
                  strong: &HashMap<Pos, i32>,
                  weak: &HashMap<Pos, i32>, now: u64) -> i32 {
        let fs = from_view.short();
        if is_wire(fs) {
            let p = wire.get(&from).copied().unwrap_or(0);
            if target_is_wire {
                // Slope rules: wire climbs one block if the cell
                // above the lower wire is not solid.
                if from.1 != target.1 {
                    let lower = if from.1 < target.1 { from } else { target };
                    if world.is_solid(dim, add(lower, (0, 1, 0)))
                        && add(lower, (0, 1, 0)) != target
                        && add(lower, (0, 1, 0)) != from {
                        // Cut-off slope: still allow if the solid
                        // is not between them horizontally... keep
                        // simple: blocked.
                        let above_lower = add(lower, (0, 1, 0));
                        if world.block(dim, above_lower).short()
                            != "redstone_wire" {
                            return 0;
                        }
                    }
                }
                return (p - 1).max(0);
            }
            // BH wave20: wire weakly powers the block
            // BELOW it (dust on top of a lamp lights
            // it) and never the block above it.
            // Horizon `wire_signal` returns 0 for
            // Direction::Down, where the direction
            // runs from the receiving cell toward the
            // wire -- i.e. wire below the receiver;
            // lane11 read that convention backwards.
            if target == add(from, (0, 1, 0)) { return 0; }
            if target == add(from, (0, -1, 0)) { return p; }
            // Horizontally, wire powers only the
            // directions it points into
            // ([`wire_points_toward`]): a straight
            // line no longer leaks into the plain
            // block beside it, while Bedrock's bend
            // toward mechanism components keeps a
            // lamp/piston beside the line powered.
            let dir = (target.0 - from.0, 0,
                       target.2 - from.2);
            if (dir.0.abs() + dir.2.abs()) == 1
                && target.1 == from.1
                && wire_points_toward(world, dim, from, dir) {
                return p;
            }
            return 0;
        }
        if fs == "lectern" {
            // Page-turn pulse: weak power to the block below only.
            if target == add(from, (0, -1, 0)) {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        if is_repeater(fs) || is_comparator(fs) {
            let out_dir = diode_output_dir(from_view);
            if add(from, out_dir) == target {
                return self.diode_out.get(&(dim, from)).copied()
                    .unwrap_or(0);
            }
            return 0;
        }
        if is_torch(fs) {
            if torch_attached(from, from_view) == target {
                return 0;
            }
            // Adjacent cells only, like every other
            // source arm below: the wire-seeding loop
            // also probes the eight diagonal slope
            // neighbours, and without this gate a
            // torch diagonally above/below a wire
            // (dx=1, dy=+-1, not touching it) seeded
            // that wire at full 15.
            let manhattan = (from.0 - target.0).abs()
                + (from.1 - target.1).abs()
                + (from.2 - target.2).abs();
            if manhattan != 1 { return 0; }
            return self.source_out(dim, from, from_view, now)
                .unwrap_or(0);
        }
        if fs == "observer" {
            let facing = dir_from_cardinal(
                from_view.string("minecraft:facing_direction"));
            if add(from, opposite(facing)) == target {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        if let Some(s) = self.source_out(dim, from, from_view, now) {
            // Only adjacent (not diagonal) sources feed a cell.
            let manhattan = (from.0 - target.0).abs()
                + (from.1 - target.1).abs()
                + (from.2 - target.2).abs();
            if manhattan == 1 { return s; }
            return 0;
        }
        // Solid conductor: powered blocks re-emit to
        // adjacent cells only (no diagonal leak).
        // Strong power also feeds wire; weak power
        // (BH wave20, wire pointing into / on top of
        // the conductor) activates mechanism
        // components and diode inputs but must never
        // power wire, or dust would jump through a
        // block it merely points into.
        let manhattan = (from.0 - target.0).abs()
            + (from.1 - target.1).abs()
            + (from.2 - target.2).abs();
        if manhattan == 1 {
            let s = strong.get(&from).copied().unwrap_or(0);
            // BH wave46 speed: the target cell only
            // decides whether weak power may raise
            // the result, so read it only when weak
            // could actually win. The old form read
            // (and cloned) the target BlockView --
            // plus a solidity probe -- on every
            // conductor neighbour, including every
            // wire-seeding probe, where
            // `target_is_wire` already forced `s`,
            // and every probe whose weak power did
            // not beat the strong power.
            let w = weak.get(&from).copied().unwrap_or(0);
            if target_is_wire || w <= s {
                return s;
            }
            // Weak power never chains into another
            // plain conductor (BH wave20): the block
            // beside a weakly powered block is not
            // itself powered, so a diode/torch reading
            // that second block must not see the first
            // block's weak power through it. Mechanism
            // components (relevant kinds) still read
            // the weak power directly.
            let target_name = world.block(dim, target).name;
            if !is_relevant(&target_name)
                && world.is_solid(dim, target) {
                s
            } else {
                w
            }
        } else {
            0
        }
    }

    /// Strong power into a solid cell from a neighbour.
    fn strong_into(&self, dim: i32, target: Pos, from: Pos,
                   from_view: &BlockView, now: u64) -> i32 {
        let fs = from_view.short();
        if is_repeater(fs) || is_comparator(fs) {
            if add(from, diode_output_dir(from_view)) == target {
                return self.diode_out.get(&(dim, from)).copied()
                    .unwrap_or(0);
            }
            return 0;
        }
        if is_torch(fs) {
            // Torch strongly powers the block above it.
            if add(from, (0, 1, 0)) == target {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        if fs == "observer" {
            let facing = dir_from_cardinal(
                from_view.string("minecraft:facing_direction"));
            if add(from, opposite(facing)) == target {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        // Lever/button/plate strongly power ONLY their attached
        // block (vanilla direct signal); every adjacent cell still
        // gets weak power via power_into. The old all-adjacent
        // strong power let a lever drive redstone through walls
        // on all six sides.
        if fs == "lever" {
            if lever_attached(from, from_view) == target {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        if fs.ends_with("_button") {
            if add(from, button_attached_offset(from_view)) == target {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        if fs.ends_with("_pressure_plate") {
            if add(from, (0, -1, 0)) == target {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        // BH wave26: tripwire hook and lightning rod
        // strongly power ONLY their attached block,
        // like lever/button above (Horizon
        // `tripwire_hook_notify` /
        // `lightning_rod_update_neighbors` notify
        // exactly that cell). They were missing here,
        // so the conductor on the attached face
        // never fed wire behind it; other faces stay
        // weak-only via `power_into`.
        if fs == "tripwire_hook" {
            if add(from, tripwire_hook_attached_offset(from_view))
                == target {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        if fs == "lightning_rod" {
            if add(from, lightning_rod_attached_offset(from_view))
                == target {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        // Target strongly powers every adjacent block; sculk
        // sensors, detector rails and trapped chests strongly
        // power the block below them.
        if fs == "target" {
            return self.source_out(dim, from, from_view, now)
                .unwrap_or(0);
        }
        if matches!(fs, "sculk_sensor" | "calibrated_sculk_sensor"
            | "detector_rail" | "trapped_chest")
            && add(from, (0, -1, 0)) == target {
            return self.source_out(dim, from, from_view, now)
                .unwrap_or(0);
        }
        0
    }

    /// Is this repeater locked by a powered diode from a side?
    /// (Horizon diode_is_locked / alternate signal, diodes only:
    /// a lever/wire/redstone block beside a repeater never
    /// locks it, in Bedrock or Java.) The locking diode's
    /// output is seeded from its powered name first, so a
    /// structure-placed powered repeater/comparator locks its
    /// neighbour even before either has ticked.
    fn repeater_locked(&mut self, world: &dyn BlockWorld, dim: i32,
                       pos: Pos, view: &BlockView) -> bool {
        diode_side_dirs(view).iter().any(|d| {
            let n = add(pos, *d);
            let nv = world.block(dim, n);
            if !(is_repeater(nv.short())
                || is_comparator(nv.short()))
                || diode_output_dir(&nv) != opposite(*d) {
                return false;
            }
            let initial = diode_initial_output(&nv);
            *self.diode_out.entry((dim, n)).or_insert(initial) > 0
        })
    }

    /// Piston input: every face except the front (push) face.
    #[allow(clippy::too_many_arguments)]
    fn piston_input(&self, world: &dyn BlockWorld, dim: i32,
                    pos: Pos, view: &BlockView,
                    views: &HashMap<Pos, BlockView>,
                    wire: &HashMap<Pos, i32>,
                    strong: &HashMap<Pos, i32>,
                  weak: &HashMap<Pos, i32>, now: u64) -> i32 {
        let front = add(pos, piston_dir(view));
        let mut best = strong.get(&pos).copied().unwrap_or(0);
        for d in DIRS6 {
            let n = add(pos, d);
            if n == front { continue; }
            // BH wave44 speed: borrow the collect
            // snapshot; only an uncollected neighbour
            // is read (owned) from the world. The old
            // form cloned every neighbour BlockView
            // (name String + states Vec) per device
            // per recompute, then dropped it.
            let owned;
            let nv = match views.get(&n) {
                Some(v) => v,
                None => { owned = world.block(dim, n); &owned }
            };
            best = best.max(self.power_into(world, dim, pos, false,
                                            n, nv, wire, strong, weak, now));
        }
        best.clamp(0, 15)
    }

    /// Total input power at a cell (device/diode/torch-attachment).
    fn cell_input(&self, world: &dyn BlockWorld, dim: i32, pos: Pos,
                  views: &HashMap<Pos, BlockView>,
                  wire: &HashMap<Pos, i32>,
                  strong: &HashMap<Pos, i32>,
                  weak: &HashMap<Pos, i32>, now: u64) -> i32 {
        // Air holds no power (BH wave20): a diode
        // whose back cell is air must not read the
        // wire on the far side of the gap through
        // this cell, and a torch whose attachment
        // was broken reads an unpowered attachment.
        // BH wave44 speed: air test borrows the
        // snapshot (see piston_input); no clone.
        let here_air = match views.get(&pos) {
            Some(v) => v.is_air(),
            None => world.block(dim, pos).is_air(),
        };
        if here_air {
            return 0;
        }
        let mut best = strong.get(&pos).copied().unwrap_or(0)
            .max(weak.get(&pos).copied().unwrap_or(0));
        for d in DIRS6 {
            let n = add(pos, d);
            let owned;
            let nv = match views.get(&n) {
                Some(v) => v,
                None => { owned = world.block(dim, n); &owned }
            };
            best = best.max(self.power_into(world, dim, pos, false,
                                            n, nv, wire, strong, weak, now));
        }
        best.clamp(0, 15)
    }

    /// Power reading at a specific cell for diode inputs: wire
    /// power, source output facing it, strong conductor, or --
    /// comparator readers only -- a comparator-readable block
    /// state. Analog/container readings are comparator-only in
    /// vanilla (Horizon `diode_input_signal` gates them on
    /// Comparator): a repeater behind a cake, lit copper bulb
    /// or full chest reads no signal from it.
    #[allow(clippy::too_many_arguments)]
    fn reading_at(&self, world: &dyn BlockWorld, dim: i32, pos: Pos,
                  reader: Pos, reader_is_comparator: bool,
                  views: &HashMap<Pos, BlockView>,
                  wire: &HashMap<Pos, i32>,
                  strong: &HashMap<Pos, i32>,
                  weak: &HashMap<Pos, i32>, now: u64) -> i32 {
        // BH wave44 speed: borrow the snapshot
        // (see piston_input); owned only on a miss.
        let owned;
        let view = match views.get(&pos) {
            Some(v) => v,
            None => { owned = world.block(dim, pos); &owned }
        };
        if is_wire(view.short()) {
            return wire.get(&pos).copied().unwrap_or(0);
        }
        if reader_is_comparator {
            if let Some(c) = world.comparator_input(dim, pos) {
                return c.clamp(0, 15);
            }
            if let Some(v) = analog_reading(view) {
                return v;
            }
        }
        // A source block directly behind/beside the diode
        // (lever, redstone block, button...) reads as its own
        // output; cell_input alone misses it (comparator
        // subtract test: main was 0 with lever behind).
        if let Some(out) = self.source_out(dim, pos, view, now) {
            // Directional sources only read when they actually
            // output toward the reading diode (a repeater facing
            // sideways behind a comparator reads 0).
            let toward_reader = if is_repeater(view.short())
                || is_comparator(view.short()) {
                let d = diode_output_dir(view);
                add(pos, d) == reader
                    || add(pos, (d.0 * 2, d.1 * 2, d.2 * 2)) == reader
            } else if view.short() == "observer" {
                let f = dir_from_cardinal(
                    view.string("minecraft:facing_direction"));
                add(pos, opposite(f)) == reader
            } else if is_torch(view.short()) {
                torch_attached(pos, view) != reader
            } else if view.short() == "lectern" {
                reader == add(pos, (0, -1, 0))
            } else {
                true
            };
            if toward_reader {
                // BH wave38: the source's own output is
                // the reading even when it is 0. Falling
                // through to `cell_input` on a 0 leaked
                // the source cell's neighbours into the
                // diode: an OFF lever behind a repeater
                // with a redstone block beside the lever
                // (diagonal to the repeater) read 15 and
                // powered it, as if the lever conducted.
                // A source cell is not a conductor in
                // this graph (relevant kinds never enter
                // the strong/weak maps), and a positive
                // output already returned here without
                // consulting `cell_input`, so 0 must too.
                return out.clamp(0, 15);
            }
            // Not cell_input: that would leak the source's
            // own input (e.g. lever behind a sideways
            // repeater) into the reading.
            return 0;
        }
        self.cell_input(world, dim, pos, views, wire, strong, weak, now)
    }

    /// Comparator side (control) input, Horizon
    /// `control_input_signal`: only wire, a diode facing the
    /// comparator, a redstone block, or a source strongly
    /// powering the comparator cell count. A lever beside a
    /// comparator does NOT subtract unless attached to it.
    fn control_reading_at(&self, world: &dyn BlockWorld, dim: i32,
                          pos: Pos, reader: Pos,
                          views: &HashMap<Pos, BlockView>,
                          wire: &HashMap<Pos, i32>,
                          _strong: &HashMap<Pos, i32>, now: u64)
        -> i32
    {
        let owned;
        let view = match views.get(&pos) {
            Some(v) => v,
            None => { owned = world.block(dim, pos); &owned }
        };
        if is_wire(view.short()) {
            return wire.get(&pos).copied().unwrap_or(0);
        }
        if view.short() == "redstone_block" { return 15; }
        if is_repeater(view.short()) || is_comparator(view.short()) {
            if add(pos, diode_output_dir(view)) == reader {
                return self.diode_out.get(&(dim, pos)).copied()
                    .unwrap_or(0);
            }
            return 0;
        }
        self.strong_into(dim, reader, pos, view, now)
    }

    fn diode_update(&mut self, world: &dyn BlockWorld, dim: i32,
                    pos: Pos, view: &BlockView,
                    views: &HashMap<Pos, BlockView>,
                    wire: &HashMap<Pos, i32>,
                    strong: &HashMap<Pos, i32>,
                  weak: &HashMap<Pos, i32>, now: u64) {
        // A pending output scheduled by a different diode
        // kind at this cell (block replaced meanwhile) is
        // stale: drop it now so it cannot block or rewrite
        // this diode's own scheduling below.
        let aux = diode_kind_aux(view);
        self.pending.retain(|pd| !(
            pd.kind == PendingKind::DiodeOutput
                && pd.dim == dim && pd.pos == pos
                && pd.aux != aux));
        let out_dir = diode_output_dir(view);
        let back = add(pos, opposite(out_dir));
        let mut main = self.reading_at(
            world, dim, back, pos, is_comparator(view.short()),
            views, wire, strong, weak, now);
        if is_comparator(view.short()) {
            // Vanilla (Horizon `diode_input_signal`): a
            // comparator reads analog/container state through
            // one conductor behind it -- never wire power
            // through a solid, and the analog reading does
            // not override a full-strength (15) input.
            let readable = |v: &BlockView, pos: Pos| {
                world.comparator_input(dim, pos).is_some()
                    || analog_reading(v).is_some()
            };
            let back_view = views.get(&back).cloned()
                .unwrap_or_else(|| world.block(dim, back));
            if main < 15 && !readable(&back_view, back)
                && world.is_solid(dim, back) {
                let behind = add(back, opposite(out_dir));
                let behind_view = views.get(&behind).cloned()
                    .unwrap_or_else(|| world.block(dim, behind));
                if readable(&behind_view, behind) {
                    main = self.reading_at(
                        world, dim, behind, pos, true,
                        views, wire, strong, weak, now);
                }
            }
        }
        let (desired, delay) = if is_repeater(view.short()) {
            // Record the reading even while locked (BH
            // wave6): the lock freezes the output, but a
            // tick scheduled before the lock re-reads the
            // input at fire time (Horizon `diode_tick`),
            // so the want must track the latest input or
            // an unlock-then-fire applies a stale value.
            self.repeater_want.insert((dim, pos), main > 0);
            // Locking: powered repeater/comparator from either
            // side freezes the output.
            if self.repeater_locked(world, dim, pos, view) {
                return;
            }
            (if main > 0 { 15 } else { 0 },
             repeater_delay_game_ticks(
                 repeater_delay_setting(view)))
        } else {
            self.repeater_want.remove(&(dim, pos));
            let side = diode_side_dirs(view).iter()
                .map(|d| self.control_reading_at(
                        world, dim, add(pos, *d), pos,
                        views, wire, strong, now))
                .max().unwrap_or(0);
            let out = comparator_output(
                main, side, comparator_subtract(view));
            (out, COMPARATOR_DELAY_GAME_TICKS)
        };
        let current = self.diode_out.get(&(dim, pos)).copied()
            .unwrap_or(0);
        if is_comparator(view.short()) {
            // Comparator pending output is latest-wins: update
            // the scheduled value in place, keeping the
            // original due tick (Horizon scheduled-tick
            // dedup: first schedule for a type/position
            // wins irrespective of timing). Queueing a
            // second output instead fired the stale
            // strength first (e.g. 10, then 6 two ticks
            // later). BH wave22: do NOT cancel when the
            // desired output returns to the current one
            // either -- Horizon never cancels a scheduled
            // diode tick, it just does not schedule a new
            // one when the output already matches, and
            // `comparator_refresh` recalculates at fire
            // time. Cancelling here made an input that
            // dropped and returned inside the delay
            // restart the full 2 ticks from the return;
            // rewriting the pending value to the current
            // output instead fires a no-op refresh on the
            // original due tick if the drop stays, and
            // the returned value on that same tick if it
            // comes back -- never a phantom pulse.
            if let Some(pd) = self.pending.iter_mut()
                .find(|pd| pd.kind == PendingKind::DiodeOutput
                    && pd.dim == dim && pd.pos == pos)
            {
                pd.value = desired;
            } else if desired != current {
                self.pending.push(Pending {
                    due: now.saturating_add(delay), dim, pos,
                    kind: PendingKind::DiodeOutput, value: desired,
                    aux: diode_kind_aux(view),
                });
            }
        } else if desired == 15 && current == 15 {
            // Input returned before a scheduled turn-off
            // fired: do NOT cancel it (BH wave6). Horizon
            // `diode_check_tick_on_neighbor` schedules once
            // and `diode_tick` re-reads the input at fire
            // time: if the input stayed, the tick drops
            // there (see the DiodeOutput arm in `tick`);
            // if it fell again before the due tick, the
            // turn-off still fires at the ORIGINAL due
            // tick. Cancelling here and re-scheduling on
            // the second fall pushed the turn-off a full
            // delay late. `repeater_want` above is the
            // fire-time reading.
        } else if desired != current
            && !self.pending.iter().any(|pd| {
                pd.kind == PendingKind::DiodeOutput && pd.dim == dim
                    && pd.pos == pos && pd.value == desired
            })
        {
            // Repeater: deliberately NOT cancelled when the
            // input drops back before the delay elapses --
            // vanilla pulse extension turns the output on for
            // at least the delay, then the fire-time recompute
            // schedules the turn-off.
            self.pending.push(Pending {
                due: now.saturating_add(delay), dim, pos,
                kind: PendingKind::DiodeOutput, value: desired,
                aux: diode_kind_aux(view),
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Pistons (Horizon level/pistons.rs + piston_push.rs shape, Bedrock set)
// ---------------------------------------------------------------------------

/// Bedrock piston start delay: a powered/unpowered edge
/// starts moving the piston 2 game ticks later (the consume
/// tick), for extension and retraction alike.
pub const PISTON_DELAY_GAME_TICKS: u64 = 2;

/// Tick at which a piston edge observed at `now` starts
/// moving. Saturating: a clock at the `u64` ceiling stays
/// there instead of wrapping into the distant past.
pub fn piston_due_tick(now: u64) -> u64 {
    now.saturating_add(PISTON_DELAY_GAME_TICKS)
}

/// One queued piston move. `sticky` and `facing` tag the
/// piston that queued it (like `Pending::aux` tags diode
/// kind), so the firing side can drop a move whose piston
/// was broken and replaced meanwhile -- by the other
/// kind, or by the same kind facing another way (BH
/// wave2; `facing` is normalised 0..=5). `seq` is a
/// monotone insertion counter: same-tick moves fire in
/// the order they were queued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PistonMove {
    pub dim: i32,
    pub pos: Pos,
    /// True = extend, false = retract.
    pub extend: bool,
    pub sticky: bool,
    pub facing: i64,
    pub due: u64,
    pub seq: u64,
}

/// Result of [`PistonDelayScheduler::request`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PistonScheduleOutcome {
    /// A new move was queued for `due = now + 2`.
    Scheduled(PistonMove),
    /// The desired state is already the last queued target
    /// for this piston; nothing was queued and the original
    /// due tick is kept (repeated recomputes at the same
    /// power level must not postpone the move).
    AlreadyQueued(PistonMove),
    /// The desired state is already the piston's current
    /// state and nothing is queued for it.
    NoChange,
}
impl PistonScheduleOutcome {
    /// The queued move, if this request queued or found one.
    pub fn queued(self) -> Option<PistonMove> {
        match self {
            Self::Scheduled(mv) | Self::AlreadyQueued(mv) => {
                Some(mv)
            }
            Self::NoChange => None,
        }
    }
    pub fn is_scheduled(self) -> bool {
        matches!(self, Self::Scheduled(_))
    }
}

/// Pure 2-tick piston scheduling: no world, no engine, no
/// I/O -- the caller feeds it desired states and drains due
/// moves. WIRED LIVE (2026-12-16, docs/PISTON_DELAY.md SS4):
/// `RedstoneEngine` owns one for the native path; see the
/// as-built wiring below. Phone verification still pending,
/// so this is candidate timing, not vanilla-proven.
///
/// Semantics, chosen to preserve current Bedrock behaviour
/// once the delay is switched on:
/// - Every desired-state edge queues one move due
///   `now + PISTON_DELAY_GAME_TICKS`; extension and
///   retraction are delayed alike.
/// - A reversal before the move fires does NOT cancel it,
///   it queues behind it. A 1-tick pulse therefore still
///   extends then retracts (due +2, then +3), so a sticky
///   piston still pulls its block back -- the Bedrock
///   short-pulse behaviour this engine already has.
/// - Requests are level-driven and idempotent: asking for
///   the state the piston is already in, or already queued
///   to reach last, queues nothing and never moves an
///   existing due tick. `recompute` may call `request` on
///   every neighbour update safely.
/// - Per-piston FIFO is absolute: a move is never due
///   before an earlier queued move for the same piston,
///   even if the caller's clock goes backwards (its due
///   clamps up to the previous move's due and `seq` breaks
///   the tie). Different pistons/dimensions are independent
///   and drain in `(due, seq)` order.
/// - Nothing is persisted. A queued move lost to a restart
///   or engine drop is recovered by the existing head
///   re-sync: on the next recompute the extended state is
///   read from the arm-collision head and a power mismatch
///   simply re-requests (at most one extra 2-tick delay).
///
/// As-built wiring (PISTON_DELAY.md SS4, this file only; no
/// server.rs change -- the existing `redstone.tick(...)`
/// call inside `tick_block_engines` is the hook, so delayed
/// moves ride the same changed-block broadcast + effects):
/// 1. `RedstoneEngine::piston_delay`, native path only.
///    While the Horizon bridge is attached+ready, Horizon's
///    scheduled ticks own piston timing and this stays
///    empty; attach/detach clear it in
///    `clear_native_signal_state`. A poisoned bridge falls
///    back to native tick/recompute, scheduler included.
/// 2. `recompute_depth`'s piston arm requests
///    UNCONDITIONALLY on every recompute (head re-sync
///    supplies `currently_extended`); gating on the head
///    state would swallow a reversal queued inside the
///    delay window and kill the sticky short pulse.
/// 3. Native `tick` drains last via
///    `fire_due_piston_moves`: snapshot drain, per-move
///    guard (still a piston, same sticky kind, head not
///    already in target state -- redundant retraction
///    would still emit `tile.piston.in`), `piston_set`,
///    then `recompute` at the same `now` (anything queued
///    from it is due now+2, so no same-tick recursion and
///    chains step +2 per piston). Sound delays with move.
/// 4. Blocked extension (`piston_set` false) while still
///    powered re-requests a fresh 2-tick retry, so it
///    extends <=2 ticks after the obstruction clears even
///    with no new neighbour update; power dropped = no
///    retry, queued retraction behind it still fires.
/// 5. `on_block_changed` forgets the cell when the new
///    block is not a piston. BH wave2: moves carry a
///    facing tag -- a request whose facing differs from
///    the queued moves for the cell drops that queue
///    (same-kind replacement facing another way inside
///    the window) and schedules fresh, and the fire
///    guard re-checks facing. Known gaps kept (SS3): a
///    piston pushed by another piston is keyed by old
///    position, world motion is instant at the due tick
///    (moving-block descriptors are recorded, the
///    `moving_block` block itself is not written -- see
///    [`MovingBlock`]), no chunk-unload hook exists.
#[derive(Clone, Debug, Default)]
pub struct PistonDelayScheduler {
    queue: VecDeque<PistonMove>,
    next_seq: u64,
}
impl PistonDelayScheduler {
    pub fn new() -> Self { Self::default() }

    pub fn len(&self) -> usize { self.queue.len() }
    pub fn is_empty(&self) -> bool { self.queue.is_empty() }

    /// Earliest due tick in the queue, if any (for a
    /// coordinator that wants to skip idle ticks).
    pub fn next_due(&self) -> Option<u64> {
        self.queue.iter().map(|mv| mv.due).min()
    }

    /// Moves queued for one piston, in firing order.
    pub fn pending(&self, dim: i32, pos: Pos) -> Vec<PistonMove> {
        // No sort: `request` clamps each new due up to
        // the last queued due for the same piston and
        // stamps a monotone `seq`, so one piston's
        // moves already sit in the queue in
        // `(due, seq)` order (even under a backwards
        // clock, and at the `seq` saturation ceiling
        // equal keys keep queue order, exactly what
        // the old stable sort preserved). Filtering
        // preserves that order; `drain_due` still
        // sorts because it merges across pistons.
        self.queue.iter()
            .copied()
            .filter(|mv| mv.dim == dim && mv.pos == pos)
            .collect()
    }

    /// Ask for `desired_extend` at `now`.
    /// `currently_extended` is the world truth (arm-collision
    /// head), used only when nothing is queued for this
    /// piston; with a queue, the last queued target is the
    /// state the next request is compared against.
    pub fn request(&mut self, dim: i32, pos: Pos, sticky: bool,
                   facing: i64, desired_extend: bool,
                   currently_extended: bool, now: u64)
        -> PistonScheduleOutcome
    {
        let facing = normalize_facing_int(facing);
        // Facing tag (BH wave2): queued moves for this
        // cell facing another way belong to a piston
        // that was replaced inside the delay window.
        // Drop them; this request then schedules (or
        // no-ops) fresh for the piston actually here,
        // instead of the new piston inheriting the old
        // schedule -- or a reversal being swallowed as
        // AlreadyQueued against the old facing's target.
        // BH wave6: the sticky tag is the same identity
        // -- a sticky<->plain swap at the same facing
        // inside the window otherwise coalesced onto
        // the old kind's move, the fire guard then
        // dropped it on the sticky mismatch, and the
        // replacement piston never moved until some
        // later neighbour update re-requested it.
        if self.queue.iter().any(|mv| {
            mv.dim == dim && mv.pos == pos
                && (mv.facing != facing || mv.sticky != sticky)
        }) {
            self.queue.retain(|mv| {
                mv.dim != dim || mv.pos != pos
            });
        }
        let last = self.queue.iter().rev()
            .find(|mv| mv.dim == dim && mv.pos == pos)
            .copied();
        match last {
            Some(mv) if mv.extend == desired_extend => {
                return PistonScheduleOutcome::AlreadyQueued(mv);
            }
            None if currently_extended == desired_extend => {
                return PistonScheduleOutcome::NoChange;
            }
            _ => {}
        }
        // Per-piston FIFO even under a backwards clock.
        let due = piston_due_tick(now)
            .max(last.map(|mv| mv.due).unwrap_or(0));
        let mv = PistonMove {
            dim, pos, extend: desired_extend, sticky, facing,
            due, seq: self.next_seq,
        };
        self.next_seq = self.next_seq.saturating_add(1);
        self.queue.push_back(mv);
        PistonScheduleOutcome::Scheduled(mv)
    }

    /// Remove and return every move due at or before `now`,
    /// in `(due, seq)` firing order. Moves not yet due stay
    /// queued; draining early or twice is harmless.
    pub fn drain_due(&mut self, now: u64) -> Vec<PistonMove> {
        let mut due: Vec<PistonMove> = Vec::new();
        self.queue.retain(|mv| {
            if mv.due <= now { due.push(*mv); false } else { true }
        });
        due.sort_by_key(|mv| (mv.due, mv.seq));
        due
    }

    /// Drop every queued move for one piston (broken /
    /// replaced / unloaded). Returns how many were dropped.
    pub fn forget(&mut self, dim: i32, pos: Pos) -> usize {
        let before = self.queue.len();
        self.queue.retain(|mv| mv.dim != dim || mv.pos != pos);
        before - self.queue.len()
    }

    /// Drop the whole queue (attach/detach/engine reset).
    /// `seq` keeps counting so a move queued after a clear
    /// never ties with one drained before it.
    pub fn clear(&mut self) { self.queue.clear(); }
}

/// Ticks a piston move takes once it starts (Horizon
/// `PistonMovingBlockEntity`: progress += 0.5 per tick).
/// Distinct from [`PISTON_DELAY_GAME_TICKS`], the delay
/// before motion starts.
pub const PISTON_MOVE_TICKS: u64 = 2;

/// One moving block of a native piston move, Horizon
/// `MovingPiston` shape adapted to Bedrock views (BH
/// wave2). Recorded by `piston_set` for every pushed /
/// pulled block plus the piston piece itself, and
/// claimed by the coordinator via
/// [`RedstoneEngine::take_moving_blocks`] to drive the
/// client animation / moving-block block entity and
/// entity pushing.
///
/// Honest boundary: this engine does NOT write
/// `minecraft:moving_block` into the world and does not
/// hold the carried block back -- the world write is
/// still the instant teleport at the due tick, because
/// the Bedrock `moving_block` registry row has no
/// states and the server has no moving-block
/// block-entity sync yet (writing the placeholder now
/// would render the carried block invisible on the
/// phone for the whole move). When that sync lands,
/// `cell` is where the placeholder + block entity go,
/// `moved` is the carried state, and the world write
/// moves from the due tick to [`Self::landing_tick`].
#[derive(Clone, Debug, PartialEq)]
pub struct MovingBlock {
    pub dim: i32,
    /// Piston that owns this move.
    pub piston_pos: Pos,
    /// Cell the `moving_block` placeholder occupies
    /// during the move: destination cell for a pushed /
    /// pulled block, arm cell for an extending head,
    /// base cell for a retracting piston (Horizon
    /// `set_moving_piston` positions).
    pub cell: Pos,
    /// Cell the carried block travels from / to.
    pub from: Pos,
    pub to: Pos,
    /// Carried block state (head view for an extending
    /// head, piston view for a retracting base).
    pub moved: BlockView,
    /// Piston facing id, normalised 0..=5. Horizon
    /// `direction`: the piston's facing, NOT the travel
    /// direction of a pull (see [`Self::movement_dir`]).
    pub facing: i64,
    pub extending: bool,
    /// True for the piston piece itself (extending head
    /// / retracting base), false for pushed/pulled
    /// blocks. Horizon `source`.
    pub source: bool,
    pub started_tick: u64,
}
impl MovingBlock {
    /// Travel direction: facing when extending, opposite
    /// when retracting (Horizon `movement_direction`).
    pub fn movement_dir(&self) -> Pos {
        let dir = dir_from_facing_int(self.facing);
        if self.extending { dir } else { opposite(dir) }
    }
    /// Facing id of the travel direction (opposite the
    /// piston facing on a pull): the `data` a piston
    /// BlockEvent / cue planner keys on, distinct from
    /// [`Self::facing`] which the carried state keeps.
    pub fn movement_facing(&self) -> i64 {
        facing_int_from_dir(self.movement_dir())
    }
    /// Arm-collision head view for this move when it is
    /// the piston piece extending, else `None` (pushed
    /// blocks and the retracting base have no head).
    pub fn head_view(&self) -> Option<BlockView> {
        (self.source && self.extending).then(|| {
            piston_head_view(piston_sticky(&self.moved),
                             self.facing)
        })
    }
    /// Server-ready sync record at `now` (BH wave3):
    /// everything the coordinator needs to emit the
    /// placeholder + block-entity + cue for this move
    /// in one pass, with no re-derivation. Wire field
    /// names are NOT invented here -- they stay
    /// capture-needed (MOVING_BLOCK_SYNC_SPEC SS3);
    /// this is the exact server-side data that fills
    /// them once captured.
    pub fn sync_at(&self, now: u64) -> MovingBlockSync {
        MovingBlockSync {
            dim: self.dim,
            piston_pos: self.piston_pos,
            cell: self.cell,
            be_wire: MovingBlockBeWire::CaptureNeeded,
            carried: self.moved.clone(),
            head: self.head_view(),
            from: self.from,
            to: self.to,
            facing: normalize_facing_int(self.facing),
            movement_facing: self.movement_facing(),
            extending: self.extending,
            source: self.source,
            progress: self.progress_at(now),
            previous_progress: self.previous_progress_at(now),
            offset: self.offset_at(now),
            started_tick: self.started_tick,
            landing_tick: self.landing_tick(),
        }
    }
    pub fn landing_tick(&self) -> u64 {
        self.started_tick.saturating_add(PISTON_MOVE_TICKS)
    }
    pub fn is_landed(&self, now: u64) -> bool {
        now >= self.landing_tick()
    }
    /// Travel progress at `now`: 0 at the start tick,
    /// 0.5 one tick later, 1.0 landed (Horizon
    /// progress/progress_o stepping).
    pub fn progress_at(&self, now: u64) -> f32 {
        let elapsed = now.saturating_sub(self.started_tick);
        (elapsed as f32 / PISTON_MOVE_TICKS as f32).min(1.0)
    }
    /// Progress one tick before `now` (Horizon
    /// `progress_o`, for interpolation / entity push).
    pub fn previous_progress_at(&self, now: u64) -> f32 {
        self.progress_at(now.saturating_sub(1))
    }
    /// Interpolated block position (cell corner) at
    /// `now`, from `from` to `to` by progress.
    pub fn offset_at(&self, now: u64) -> (f64, f64, f64) {
        let t = f64::from(self.progress_at(now));
        let lerp = |a: i32, b: i32| {
            f64::from(a) + (f64::from(b) - f64::from(a)) * t
        };
        (lerp(self.from.0, self.to.0),
         lerp(self.from.1, self.to.1),
         lerp(self.from.2, self.to.2))
    }
    /// How far this moving block pushes an entity box
    /// during the tick ending at `now` (Horizon
    /// `piston_push::collided_amount` with the correct
    /// state direction vs movement direction split --
    /// they differ on a sticky pull). Apply along
    /// [`Self::movement_dir`], capped per tick by
    /// [`PistonEntityLimiter`]; slime faces use
    /// [`piston_bounce_velocity`].
    pub fn entity_push_amount(
        &self, now: u64,
        entity_min: (f64, f64, f64),
        entity_max: (f64, f64, f64),
    ) -> f64 {
        // Same window as the sync record (BH wave10):
        // no push at/before the start tick or after
        // landing, where progress == previous_progress
        // and Horizon would be asked outside the move.
        if now <= self.started_tick
            || now > self.landing_tick() {
            return 0.0;
        }
        piston_entity_push_amount_dirs(
            self.cell, dir_from_facing_int(self.facing),
            self.movement_dir(), self.extending, self.source,
            self.previous_progress_at(now),
            self.progress_at(now), entity_min, entity_max)
    }
}

/// BE wire state of a [`MovingBlockSync`] (BH wave5).
/// The Bedrock moving-block block-entity shape is
/// capture-needed (MOVING_BLOCK_SYNC_SPEC SS3): field
/// names must come from a captured packet, never be
/// invented here. Until then this enum has exactly one
/// variant and hands out no placeholder view, so
/// writing `minecraft:moving_block` (which would
/// render the carried block invisible) is impossible
/// through the sync contract. Capture lands as a new
/// payload variant carrying the captured fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovingBlockBeWire {
    CaptureNeeded,
}
impl MovingBlockBeWire {
    pub fn is_capture_needed(&self) -> bool {
        matches!(self, Self::CaptureNeeded)
    }
    /// Placeholder view to write at the sync cell:
    /// `None` while capture-needed (no placeholder,
    /// ever, before capture).
    pub fn placeholder_view(&self) -> Option<BlockView> {
        match self {
            Self::CaptureNeeded => None,
        }
    }
}

/// One piston move as the server syncs it (BH wave3,
/// [`MovingBlock::sync_at`]): `be_wire` is the
/// capture-needed BE state (no placeholder view --
/// see [`MovingBlockBeWire`]), `carried` the block
/// state it will animate (states
/// preserved exactly, piston facing included), `head`
/// the arm-collision view when this record is the
/// extending piston piece. `facing` is the piston
/// facing the carried state keeps; `movement_facing`
/// is where it actually travels (opposite on a pull)
/// -- conflating the two is what made a sticky pull
/// animate backwards. Claim via
/// [`RedstoneEngine::take_moving_block_syncs`] the
/// same tick the move fires; landed records are
/// dropped there, never synced late.
#[derive(Clone, Debug, PartialEq)]
pub struct MovingBlockSync {
    pub dim: i32,
    pub piston_pos: Pos,
    /// Placeholder cell (see [`MovingBlock::cell`]):
    /// where the placeholder + BE go once captured;
    /// nothing is written there before capture.
    pub cell: Pos,
    pub be_wire: MovingBlockBeWire,
    pub carried: BlockView,
    pub head: Option<BlockView>,
    pub from: Pos,
    pub to: Pos,
    pub facing: i64,
    pub movement_facing: i64,
    pub extending: bool,
    pub source: bool,
    /// Travel progress at claim time, 0 / 0.5 / 1.
    pub progress: f32,
    pub previous_progress: f32,
    /// Interpolated carried-block corner at claim time.
    pub offset: (f64, f64, f64),
    pub started_tick: u64,
    pub landing_tick: u64,
}
impl MovingBlockSync {
    /// Placeholder view for `cell`: `None` while the BE
    /// wire is capture-needed -- the coordinator syncs
    /// the cue + carried/head data only and writes no
    /// `moving_block` (BH wave5 contract).
    pub fn placeholder_view(&self) -> Option<BlockView> {
        self.be_wire.placeholder_view()
    }
    pub fn is_landed(&self, now: u64) -> bool {
        now >= self.landing_tick
    }
    /// BlockEvent/cue kind for the piston piece:
    /// 0 extend, 1 retract (animations.rs constants,
    /// phone-unverified); `None` for pushed blocks,
    /// which get no piston cue of their own.
    pub fn piston_event_kind(&self) -> Option<i32> {
        self.source.then_some(if self.extending { 0 } else { 1 })
    }
    /// Dedupe key for the once-per-piston cue: `Some`
    /// only for the piston piece (`source`), keyed
    /// exactly as server.rs hand-dedupes today
    /// (dim, piston cell, extending). Pushed/pulled
    /// records return `None` -- they carry the
    /// placeholder/BE payload, no cue of their own.
    pub fn cue_key(&self) -> Option<(i32, Pos, bool)> {
        self.source.then_some(
            (self.dim, self.piston_pos, self.extending))
    }
    /// Piston cue position (piston cell centre); `None`
    /// for non-source records, matching [`Self::cue_key`].
    pub fn cue_center(&self) -> Option<(f32, f32, f32)> {
        self.source.then_some((
            self.piston_pos.0 as f32 + 0.5,
            self.piston_pos.1 as f32 + 0.5,
            self.piston_pos.2 as f32 + 0.5))
    }
    /// Travel progress at `now`, recomputed from
    /// `started_tick` (the stored `progress` pair is
    /// frozen at claim time, usually the start tick).
    /// The coordinator claims syncs the tick the move
    /// fires but must push entities on the FOLLOWING
    /// ticks too, so the claimed record -- not the
    /// drained descriptor queue -- has to answer for
    /// `started_tick + 1` and `+ 2` (landing).
    pub fn progress_at(&self, now: u64) -> f32 {
        let elapsed = now.saturating_sub(self.started_tick);
        (elapsed as f32 / PISTON_MOVE_TICKS as f32).min(1.0)
    }
    pub fn previous_progress_at(&self, now: u64) -> f32 {
        self.progress_at(now.saturating_sub(1))
    }
    /// Travel direction (opposite `facing` on a pull).
    pub fn movement_dir(&self) -> Pos {
        dir_from_facing_int(self.movement_facing)
    }
    /// Interpolated carried-block corner at `now`,
    /// recomputed from `started_tick` (BH wave10;
    /// the stored `offset` is frozen at claim time,
    /// usually the start tick, so a retained record
    /// animating ticks +1/+2 needs this).
    pub fn offset_at(&self, now: u64) -> (f64, f64, f64) {
        let t = f64::from(self.progress_at(now));
        let lerp = |a: i32, b: i32| {
            f64::from(a) + (f64::from(b) - f64::from(a)) * t
        };
        (lerp(self.from.0, self.to.0),
         lerp(self.from.1, self.to.1),
         lerp(self.from.2, self.to.2))
    }
    /// How far this move pushes an entity box during
    /// the tick ending at `now` (Horizon
    /// `collided_amount`, same split as
    /// [`MovingBlock::entity_push_amount`]: state
    /// direction = piston `facing`, travel =
    /// `movement_facing`, opposite on a sticky pull).
    /// Zero at/before the start tick and after landing.
    pub fn entity_push_amount_at(
        &self, now: u64,
        entity_min: (f64, f64, f64),
        entity_max: (f64, f64, f64),
    ) -> f64 {
        if now <= self.started_tick || now > self.landing_tick {
            return 0.0;
        }
        piston_entity_push_amount_dirs(
            self.cell, dir_from_facing_int(self.facing),
            dir_from_facing_int(self.movement_facing),
            self.extending, self.source,
            self.previous_progress_at(now),
            self.progress_at(now), entity_min, entity_max)
    }
    /// Entity displacement vector for the tick ending
    /// at `now`: push amount along the travel
    /// direction, capped through the entity's
    /// per-tick [`PistonEntityLimiter`] (Horizon
    /// 0.51/tick across ALL pistons pushing it).
    /// Coordinator: retain claimed syncs until
    /// `landing_tick`, call this per entity per tick
    /// with that entity's limiter, apply the result
    /// to its position. Zero vector = no contact.
    pub fn entity_displacement_at(
        &self, now: u64,
        entity_min: (f64, f64, f64),
        entity_max: (f64, f64, f64),
        limiter: &mut PistonEntityLimiter,
    ) -> (f64, f64, f64) {
        let amount = self.entity_push_amount_at(
            now, entity_min, entity_max);
        if amount == 0.0 {
            return (0.0, 0.0, 0.0);
        }
        let dir = dir_from_facing_int(self.movement_facing);
        limiter.limit(
            (dir.0 as f64 * amount, dir.1 as f64 * amount,
             dir.2 as f64 * amount),
            now as i64)
    }
    /// Slime-face bounce for an entity this move is
    /// pushing: `Some` only when the carried block
    /// is slime (Horizon `bounce_velocity` along the
    /// travel direction, other axes kept); `None`
    /// for every other carried block, honey included
    /// (honey sticks, it does not bounce).
    pub fn bounce_velocity(
        &self, velocity: (f64, f64, f64),
    ) -> Option<(f64, f64, f64)> {
        matches!(self.carried.short(), "slime" | "slime_block")
            .then(|| piston_bounce_velocity(
                dir_from_facing_int(self.movement_facing),
                velocity))
    }
    /// Honey `moveStuckEntities` displacement for
    /// the tick ending at `now` (BH wave11): a
    /// standing push-pull entity on a carried honey
    /// block is dragged the progress delta along
    /// the travel direction, selected by Horizon
    /// `sticky_area` + `sticky_entity_selected`
    /// (entity position = box feet centre). Zero
    /// for non-honey, airborne / non-push-pull
    /// entities, and outside the move window.
    /// Limiter-capped like every piston push, so a
    /// honey block that also collided with the
    /// entity still totals Horizon's 0.51/tick.
    pub fn stuck_displacement_at(
        &self, now: u64,
        entity_min: (f64, f64, f64),
        entity_max: (f64, f64, f64),
        ctx: PistonEntityContext,
        limiter: &mut PistonEntityLimiter,
    ) -> (f64, f64, f64) {
        if now <= self.started_tick || now > self.landing_tick
            || self.carried.short() != "honey_block"
            || !ctx.on_ground || !ctx.push_pull {
            return (0.0, 0.0, 0.0);
        }
        let state = moving_piston_state(
            horizon_direction(self.facing), self.extending,
            self.source, self.previous_progress_at(now));
        let area = horizon_world::piston_push::sticky_area(
            horizon_pos(self.cell), state, HONEY_STICKY_TOP);
        // BH wave15: adapter `bedrock_aabb` is literally
        // `Aabb::new(Vec3::new(min), Vec3::new(max))`.
        let bounds = crate::horizon_adapter::bedrock_aabb(
            [entity_min.0, entity_min.1, entity_min.2],
            [entity_max.0, entity_max.1, entity_max.2]);
        let position = Vec3::new(
            (entity_min.0 + entity_max.0) / 2.0,
            entity_min.1,
            (entity_min.2 + entity_max.2) / 2.0);
        let selected =
            horizon_world::piston_push::sticky_entity_selected(
                area, bounds,
                horizon_world::level::PushReaction::PushPull,
                ctx.on_ground, ctx.supported_by_piston,
                position);
        if !selected {
            return (0.0, 0.0, 0.0);
        }
        let delta = f64::from(
            self.progress_at(now)
                - self.previous_progress_at(now));
        let dir = dir_from_facing_int(self.movement_facing);
        limiter.limit(
            (dir.0 as f64 * delta, dir.1 as f64 * delta,
             dir.2 as f64 * delta),
            now as i64)
    }
    /// Retracting-source `fixEntityWithinPistonBase`
    /// displacement for the tick ending at `now`
    /// (BH wave11): an entity stuck inside the
    /// piston base cell is dragged out along the
    /// piston facing (opposite the travel
    /// direction), Horizon `fix_within_piston_base`
    /// amount, limiter-capped. Zero for every
    /// non-source / extending record and outside
    /// the move window. The batch applies this
    /// only when the collided sweep missed the
    /// entity, so the two never fight over one
    /// record in one tick.
    pub fn fix_within_base_displacement_at(
        &self, now: u64,
        entity_min: (f64, f64, f64),
        entity_max: (f64, f64, f64),
        limiter: &mut PistonEntityLimiter,
    ) -> (f64, f64, f64) {
        if now <= self.started_tick || now > self.landing_tick
            || !self.source || self.extending {
            return (0.0, 0.0, 0.0);
        }
        let bounds = crate::horizon_adapter::bedrock_aabb(
            [entity_min.0, entity_min.1, entity_min.2],
            [entity_max.0, entity_max.1, entity_max.2]);
        let delta = f64::from(
            self.progress_at(now)
                - self.previous_progress_at(now));
        let Some(amount) =
            horizon_world::piston_push::fix_within_piston_base(
                horizon_pos(self.cell), bounds,
                horizon_direction(self.movement_facing), delta)
        else {
            return (0.0, 0.0, 0.0);
        };
        let dir = dir_from_facing_int(self.facing);
        limiter.limit(
            (dir.0 as f64 * amount, dir.1 as f64 * amount,
             dir.2 as f64 * amount),
            now as i64)
    }
}

/// Entity facts the honey drag needs that the box
/// alone cannot say (BH wave11). `supported_by_piston`
/// is vanilla's standing-on-the-piston-block flag
/// (it waives the honey area's x/z position test,
/// never the box-intersection test); `push_pull` is
/// the entity's push reaction being PushPull (most
/// entities; boats/minecarts/players included,
/// immovable-reaction entities excluded).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PistonEntityContext {
    pub on_ground: bool,
    pub supported_by_piston: bool,
    pub push_pull: bool,
}
impl Default for PistonEntityContext {
    /// Airborne push-pull entity: collided push and
    /// slime bounce apply, honey drag does not --
    /// the wave10 `piston_entity_push` behaviour.
    fn default() -> Self {
        PistonEntityContext {
            on_ground: false,
            supported_by_piston: false,
            push_pull: true,
        }
    }
}

/// Result of [`piston_entity_push`] for one entity
/// in one tick: total limiter-capped displacement to
/// add to its position, and the velocity to set when
/// a slime record actually displaced it (`None` =
/// keep current velocity).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PistonEntityPush {
    pub displacement: (f64, f64, f64),
    pub velocity: Option<(f64, f64, f64)>,
}

/// Apply every retained moving-block record to one
/// entity for the tick ending at `now` (BH wave10):
/// the coordinator loop owed-4 used to spell out by
/// hand. Records in other dimensions are skipped;
/// all records share the entity's one
/// [`PistonEntityLimiter`], so head + pushed blocks
/// together still cap at Horizon's 0.51/tick; a
/// slime bounce is taken only from a record whose
/// post-limiter displacement is non-zero (a slime
/// the entity merely stands near, or one arriving
/// after the limiter is exhausted, must not bounce
/// it), applied in record order. Zero displacement
/// + `None` velocity = no contact this tick.
#[allow(clippy::too_many_arguments)]
pub fn piston_entity_push(
    syncs: &[MovingBlockSync], dim: i32, now: u64,
    entity_min: (f64, f64, f64),
    entity_max: (f64, f64, f64),
    velocity: (f64, f64, f64),
    limiter: &mut PistonEntityLimiter,
) -> PistonEntityPush {
    piston_entity_push_ctx(
        syncs, dim, now, entity_min, entity_max, velocity,
        PistonEntityContext::default(), limiter)
}

/// [`piston_entity_push`] with the entity context
/// honey drag needs (BH wave11). Per record, in
/// vanilla order: collided sweep (slime bounce on
/// a real displacement), else retracting-base fix,
/// then honey stuck drag -- every phase through
/// the one limiter, and the entity box shifted by
/// each displacement before the next phase/record
/// reads it, as vanilla moves the entity between
/// moving blocks.
#[allow(clippy::too_many_arguments)]
pub fn piston_entity_push_ctx(
    syncs: &[MovingBlockSync], dim: i32, now: u64,
    entity_min: (f64, f64, f64),
    entity_max: (f64, f64, f64),
    velocity: (f64, f64, f64),
    ctx: PistonEntityContext,
    limiter: &mut PistonEntityLimiter,
) -> PistonEntityPush {
    let mut out = PistonEntityPush::default();
    let mut vel = velocity;
    let (mut lo, mut hi) = (entity_min, entity_max);
    let apply = |out: &mut PistonEntityPush,
                     lo: &mut (f64, f64, f64),
                     hi: &mut (f64, f64, f64),
                     d: (f64, f64, f64)| {
        out.displacement.0 += d.0;
        out.displacement.1 += d.1;
        out.displacement.2 += d.2;
        lo.0 += d.0; lo.1 += d.1; lo.2 += d.2;
        hi.0 += d.0; hi.1 += d.1; hi.2 += d.2;
    };
    for mv in syncs.iter().filter(|mv| mv.dim == dim) {
        let d = mv.entity_displacement_at(now, lo, hi, limiter);
        if d != (0.0, 0.0, 0.0) {
            apply(&mut out, &mut lo, &mut hi, d);
            if let Some(bounced) = mv.bounce_velocity(vel) {
                vel = bounced;
                out.velocity = Some(vel);
            }
        } else {
            let d = mv.fix_within_base_displacement_at(
                now, lo, hi, limiter);
            if d != (0.0, 0.0, 0.0) {
                apply(&mut out, &mut lo, &mut hi, d);
            }
        }
        let d = mv.stuck_displacement_at(
            now, lo, hi, ctx, limiter);
        if d != (0.0, 0.0, 0.0) {
            apply(&mut out, &mut lo, &mut hi, d);
        }
    }
    out
}

/// Prune a retained sync list in place (BH wave10):
/// records are kept through their `landing_tick`
/// (that tick still pushes entities) and dropped
/// after it. Returns how many were dropped.
pub fn retain_active_moving_block_syncs(
    syncs: &mut Vec<MovingBlockSync>, now: u64,
) -> usize {
    let before = syncs.len();
    syncs.retain(|mv| now <= mv.landing_tick);
    before - syncs.len()
}

/// Drops of a broken `moving_block` (Horizon
/// `MovingPistonBlock.getDrops`): the carried block, or
/// nothing when its descriptor is already gone.
pub fn moving_block_drops(
    moving: Option<&MovingBlock>,
) -> Vec<(String, i32)> {
    match moving {
        Some(mb) => crate::block_tick::pop_drops(&mb.moved),
        None => Vec::new(),
    }
}

/// Blocks a piston cannot move. One owner: Horizon's
/// `bedrock_piston_reaction` (the Bedrock piston table,
/// including its divergences from Java -- pushable
/// block-entity blocks, breaking shulker boxes).
pub fn piston_immovable(short: &str) -> bool {
    horizon_world::level::bedrock_piston_reaction(short)
        == horizon_world::level::PushReaction::Immoveable
}
/// Blocks destroyed (dropped) instead of pushed; same owner.
pub fn piston_breakable(short: &str) -> bool {
    horizon_world::level::bedrock_piston_reaction(short)
        == horizon_world::level::PushReaction::Popped
}
pub fn is_sticky_block(short: &str) -> bool {
    matches!(short, "slime" | "slime_block" | "honey_block")
}
/// How far a moving piston block pushes an entity box, Horizon
/// `piston_push::collided_amount` directly (BH-laneM).
/// Coordinator hook: entity tick calls this for entities in the
/// swept cell during the 2-tick piston move and applies the
/// amount along `facing` (capped per tick by
/// [`PistonEntityLimiter`]); slime faces use
/// [`piston_bounce_velocity`]. Boxes are world-space
/// `(min, max)` corners; `moved_pos` is the destination cell of
/// the moved block, `progress`/`new_progress` its travel 0..=1.
#[allow(clippy::too_many_arguments)]
pub fn piston_entity_push_amount(
    moved_pos: Pos,
    facing: Pos,
    extending: bool,
    progress: f32,
    new_progress: f32,
    entity_min: (f64, f64, f64),
    entity_max: (f64, f64, f64),
) -> f64 {
    // Historical shape: `facing` is both the moving
    // state's direction and the travel direction (true
    // for a push). A sticky pull differs -- use
    // [`MovingBlock::entity_push_amount`] there.
    piston_entity_push_amount_dirs(
        moved_pos, facing, facing, extending, false,
        progress, new_progress, entity_min, entity_max)
}

/// Horizon moving-piston state for one record at
/// `progress` (previous = progress: the push
/// helpers read the delta from the explicit new
/// progress). `moved_state` is a placeholder id --
/// none of `collided_amount` / `sticky_area` /
/// `fix_within_piston_base` reads it (shape choice
/// is the caller's unit cube, see below).
fn moving_piston_state(
    direction: Direction, extending: bool, source: bool,
    progress: f32,
) -> horizon_world::piston_shape::MovingPistonState {
    horizon_world::piston_shape::MovingPistonState {
        moved_state: horizon_world::registry::BlockStateId(0),
        direction,
        extending,
        source,
        progress,
        previous_progress: progress,
    }
}

/// Honey collision top (15/16 inset cube), the
/// `sticky_top` Horizon `sticky_area` builds the
/// drag box from. Phone-unverified on Bedrock.
pub const HONEY_STICKY_TOP: f64 = 15.0 / 16.0;

/// [`piston_entity_push_amount`] with Horizon's split:
/// `state_dir` is the piston facing carried by the
/// moving state, `movement_dir` where the block
/// actually travels (opposite on a pull).
#[allow(clippy::too_many_arguments)]
fn piston_entity_push_amount_dirs(
    moved_pos: Pos,
    state_dir: Pos,
    movement_dir: Pos,
    extending: bool,
    source: bool,
    progress: f32,
    new_progress: f32,
    entity_min: (f64, f64, f64),
    entity_max: (f64, f64, f64),
) -> f64 {
    use horizon_world::piston_push::collided_amount;
    let (Some(direction), Some(movement)) =
        (pos_dir(state_dir), pos_dir(movement_dir))
    else { return 0.0 };
    let piston = moving_piston_state(
        direction, extending, source, progress);
    let unit = Aabb::unit_cube(Vec3::ZERO);
    // BH wave15 adapter swap (exact, see honey site);
    // `unit_cube` has no adapter form and stays.
    let entity = crate::horizon_adapter::bedrock_aabb(
        [entity_min.0, entity_min.1, entity_min.2],
        [entity_max.0, entity_max.1, entity_max.2]);
    collided_amount(
        &[unit],
        horizon_pos(moved_pos),
        piston,
        new_progress,
        movement,
        entity,
    )
}

/// Slime-face bounce velocity, Horizon
/// `piston_push::bounce_velocity` directly: the movement axis
/// becomes the direction step, other axes are kept.
pub fn piston_bounce_velocity(
    facing: Pos,
    velocity: (f64, f64, f64),
) -> (f64, f64, f64) {
    let Some(direction) = pos_dir(facing) else { return velocity };
    let v = horizon_world::piston_push::bounce_velocity(
        direction,
        Vec3::new(velocity.0, velocity.1, velocity.2),
    );
    (v.x, v.y, v.z)
}

/// Per-entity per-tick piston displacement limiter, Horizon
/// `piston_movement::PistonMovement` directly (0.51/tick cap).
/// Coordinator hook: one per entity, `limit` every piston push.
#[derive(Clone, Copy, Debug, Default)]
pub struct PistonEntityLimiter(
    horizon_world::piston_movement::PistonMovement,
);
impl PistonEntityLimiter {
    pub fn new() -> Self { Self::default() }
    pub fn limit(
        &mut self,
        movement: (f64, f64, f64),
        game_time: i64,
    ) -> (f64, f64, f64) {
        self.0.plain_limit(movement, game_time)
    }
}

/// Is the piston at `pos` extended in the world (its own
/// arm-collision head in front: right arm kind, same
/// facing -- [`piston_head_matches`])? The world is
/// canonical; the engine map is only a cache of this.
fn piston_head_extended(world: &dyn BlockWorld, dim: i32,
                        pos: Pos, view: &BlockView) -> bool {
    let head = world.block(dim, add(pos, piston_dir(view)));
    piston_head_matches(view, &head)
}

/// Bedrock build-height range `[min_y, max_y)` per
/// dimension, the same table the Horizon bridge
/// uses (`BridgeLevel::y_range` in block_tick.rs):
/// overworld -64..320, nether 0..128, end 0..256.
fn piston_y_range(dim: i32) -> (i32, i32) {
    match dim {
        1 => (0, 128),
        2 => (0, 256),
        _ => (-64, 320),
    }
}

/// Horizon `is_pushable` Y gate (BH wave13): a cell
/// outside the dimension's build height can neither
/// hold a moved block nor be a move destination.
fn piston_cell_in_bounds(dim: i32, pos: Pos) -> bool {
    let (min_y, max_y) = piston_y_range(dim);
    pos.1 >= min_y && pos.1 < max_y
}

pub fn piston_pullable(short: &str) -> bool {
    // Glazed terracotta is Push (never pulled); air is
    // PushPull by default but holds nothing to pull.
    horizon_world::level::bedrock_piston_reaction(short)
        == horizon_world::level::PushReaction::PushPull
        && !matches!(short, "air" | "cave_air" | "void_air")
}

impl RedstoneEngine {
    /// Fire native piston moves due at `now` (end of native
    /// `tick` only; Horizon owns timing while attached).
    /// Snapshot semantics: every due move fires even if an
    /// earlier move in this drain cut its power -- its
    /// reversal queues due now+2. Re-checking power at fire
    /// time would break short pulses (PISTON_DELAY SS3.5).
    fn fire_due_piston_moves(&mut self, world: &mut dyn BlockWorld,
                             now: u64, effects: &mut Vec<Effect>) {
        for mv in self.piston_delay.drain_due(now) {
            let view = world.block(mv.dim, mv.pos);
            if !is_piston(&view.name)
                || piston_sticky(&view) != mv.sticky
                || piston_facing(&view) != mv.facing
                || piston_head_extended(world, mv.dim, mv.pos,
                                        &view) == mv.extend {
                continue;
            }
            if self.piston_set(world, mv.dim, mv.pos, &view,
                               mv.extend, effects) {
                self.recompute(world, mv.dim, mv.pos, now,
                               effects);
            } else if mv.extend
                && self.input_power(mv.dim, mv.pos) > 0 {
                // Blocked but still powered: fresh retry.
                // Coalesces onto any reversal already queued.
                self.piston_delay.request(
                    mv.dim, mv.pos, mv.sticky, mv.facing,
                    true, false, now);
            }
        }
    }

    /// Drop every per-cell engine cache for `pos`
    /// (BH wave12): a destroyed block's state and a
    /// destination cell's stale state must not be
    /// inherited by whatever lands there next. Torch
    /// burnout history is position-based in vanilla
    /// and pending scheduled ticks are position-based
    /// too, so both deliberately survive.
    fn clear_cell_state(&mut self, dim: i32, pos: Pos) {
        let key = (dim, pos);
        self.wire_power.remove(&key);
        self.input_power.remove(&key);
        self.input_kind.remove(&key);
        self.source_signal.remove(&key);
        self.source_kind.remove(&key);
        self.source_until.remove(&key);
        self.torch_on.remove(&key);
        self.torch_want.remove(&key);
        self.diode_out.remove(&key);
        self.repeater_want.remove(&key);
        self.piston_extended.remove(&key);
        self.observer_pulse_until.remove(&key);
        self.observer_known.remove(&key);
        self.plate_signal.remove(&key);
        self.plate_until.remove(&key);
        self.plate_last_report.remove(&key);
        self.note_pitch.remove(&key);
        self.daylight_cells.remove(&key);
        self.comparator_analog.remove(&key);
        self.repeat_command_blocks.remove(&key);
    }

    fn push_changed(changed: &mut Vec<Pos>, pos: Pos) {
        if !changed.contains(&pos) {
            changed.push(pos);
        }
    }

    /// Break the breakable cells a piston move
    /// destroys: drops, state cleared (BH wave12),
    /// cell recorded for the neighbour notify.
    fn destroy_breakable(&mut self, world: &mut dyn BlockWorld,
                         dim: i32, destroyed: &[Pos],
                         changed: &mut Vec<Pos>,
                         effects: &mut Vec<Effect>) {
        for p in destroyed {
            let dv = world.block(dim, *p);
            world.set_block(dim, *p, &BlockView::air());
            self.clear_cell_state(dim, *p);
            Self::push_changed(changed, *p);
            for (item, count) in crate::block_tick::pop_drops(&dv) {
                effects.push(Effect::Drop {
                    dim, pos: *p, item, count,
                });
            }
        }
    }

    /// One deduped neighbour notify per changed cell
    /// (BH wave12), emitted after the container-move
    /// `Custom` effects so the coordinator moves
    /// block-entity data before recomputing.
    fn emit_changed(dim: i32, changed: &[Pos],
                    effects: &mut Vec<Effect>) {
        for pos in changed {
            effects.push(Effect::RedstoneNotify {
                dim, pos: *pos,
            });
        }
    }

    /// Extend/retract one piston. Returns true if the world changed.
    /// Moved CONTAINER blocks ([`is_piston_container_block`],
    /// BH wave24) emit `Effect::Custom { pos: from, payload:
    /// facing_int }` and record a [`PistonContainerRelocate`]
    /// so the coordinator can move container / block-entity
    /// data along (Bedrock pistons push chests etc.); plain
    /// blocks emit neither.
    /// Every moved block plus the piston piece is also
    /// recorded as a [`MovingBlock`] descriptor (BH
    /// wave2; world write stays instant -- see there).
    /// Every changed cell (from, dest, destroyed, arm,
    /// base) emits one `Effect::RedstoneNotify` (BH
    /// wave12); the coordinator forwards each to
    /// `on_block_changed` as before.
    pub fn piston_set(&mut self, world: &mut dyn BlockWorld, dim: i32,
                      pos: Pos, view: &BlockView, extend: bool,
                      effects: &mut Vec<Effect>) -> bool {
        let facing = piston_facing(view);
        let dir = dir_from_facing_int(facing);
        let sticky = piston_sticky(view);
        let head_pos = piston_head_cell(pos, view);
        // Expire landed descriptors even on direct calls
        // that never pass through `tick`.
        let now = self.last_now;
        self.prune_landed_moving_blocks(now);
        if extend {
            if piston_head_extended(world, dim, pos, view) {
                // Already extended (reload / direct call):
                // sync the cache, do not push through the head.
                self.piston_extended.insert((dim, pos), true);
                return false;
            }
            let Some((moved, destroyed)) =
                self.collect_push(world, dim, pos, head_pos, dir)
            else {
                return false; // blocked / immovable / >12
            };
            let mut changed: Vec<Pos> = Vec::new();
            self.destroy_breakable(world, dim, &destroyed,
                                   &mut changed, effects);
            self.apply_moves(world, dim, pos, facing, true,
                             &moved, dir, &mut changed, effects);
            let head = piston_head_view(sticky, facing);
            world.set_block(dim, head_pos, &head);
            // Extending head piece (Horizon: moving state
            // at the arm cell, moved = head, source).
            self.moving_blocks.push(MovingBlock {
                dim, piston_pos: pos, cell: head_pos,
                from: pos, to: head_pos, moved: head,
                facing, extending: true, source: true,
                started_tick: now,
            });
            self.piston_extended.insert((dim, pos), true);
            Self::push_changed(&mut changed, head_pos);
            Self::push_changed(&mut changed, pos);
            effects.push(Effect::Sound {
                dim, pos, name: "tile.piston.out",
            });
            Self::emit_changed(dim, &changed, effects);
            true
        } else {
            let head = world.block(dim, head_pos);
            // Only this piston's own arm comes off: a
            // mismatched arm in front belongs to another
            // piston (or a structure) and stays -- and
            // blocks the sticky pull below via
            // collect_push's immovable destination.
            let mut changed: Vec<Pos> = Vec::new();
            if piston_head_matches(view, &head) {
                world.set_block(dim, head_pos, &BlockView::air());
                Self::push_changed(&mut changed, head_pos);
            }
            // Retracting base piece (Horizon: moving
            // state at the base cell, moved = piston with
            // its facing, source, extending=false).
            let mut base = view.clone();
            base.set_int("facing_direction", facing);
            self.moving_blocks.push(MovingBlock {
                dim, piston_pos: pos, cell: pos,
                from: head_pos, to: pos, moved: base,
                facing, extending: false, source: true,
                started_tick: now,
            });
            self.piston_extended.insert((dim, pos), false);
            effects.push(Effect::Sound {
                dim, pos, name: "tile.piston.in",
            });
            if sticky {
                let target = add(pos, (dir.0 * 2, dir.1 * 2, dir.2 * 2));
                let tv = world.block(dim, target);
                if piston_pullable(tv.short()) {
                    if let Some((moved, destroyed)) =
                        self.collect_push(world, dim, pos, target,
                                          opposite(dir)) {
                        // Pull only if the branch actually includes
                        // the target and fits. Breakable cells a
                        // pulled branch moves into break with
                        // drops, exactly as on extension.
                        if moved.contains(&target) {
                            self.destroy_breakable(
                                world, dim, &destroyed,
                                &mut changed, effects);
                            self.apply_moves(
                                world, dim, pos, facing, false,
                                &moved, opposite(dir),
                                &mut changed, effects);
                        }
                    }
                }
            }
            Self::push_changed(&mut changed, pos);
            Self::emit_changed(dim, &changed, effects);
            true
        }
    }

    /// Collect blocks that must move when pushing from `start`
    /// along `dir` (piston at `piston_pos` excluded). None = cannot
    /// move (immovable or >12). Breakable cells in the path are
    /// returned as destroyed.
    fn collect_push(&self, world: &dyn BlockWorld, dim: i32,
                    piston_pos: Pos, start: Pos, dir: Pos)
        -> Option<(Vec<Pos>, Vec<Pos>)> {
        let mut moved: Vec<Pos> = Vec::new();
        let mut moved_set: HashSet<Pos> = HashSet::new();
        let mut destroyed: Vec<Pos> = Vec::new();
        // (cell, via_adhesion). A cell reached as a destination
        // MUST clear: breakable breaks, immovable jams. A cell
        // reached only by slime/honey adhesion that cannot be
        // moved (immovable, breakable, glazed, extended
        // piston) simply does not stick -- Horizon
        // `add_branching_blocks` / sticky chain in
        // `add_block_line` return success without it, so a
        // slime block slides past obsidian instead of jamming.
        let mut work: VecDeque<(Pos, bool)> = VecDeque::new();
        work.push_back((start, false));
        while let Some((p, via_adhesion)) = work.pop_front() {
            if moved_set.contains(&p)
                || destroyed.contains(&p) {
                continue;
            }
            if p == piston_pos {
                // A moved block whose destination is the piston
                // itself (e.g. head replaced by stone, then a
                // sticky pull) jams instead of overwriting the
                // piston base. Adhesion never enqueues it.
                return None;
            }
            if !piston_cell_in_bounds(dim, p) {
                // Horizon `is_pushable` Y gate (BH
                // wave13): the arm cell, a pushed
                // block's destination, or a sticky
                // pull target outside the build height
                // jams the move instead of writing the
                // head / block out of the world; an
                // adhesion neighbour out of range
                // simply does not stick.
                if via_adhesion {
                    continue;
                }
                return None;
            }
            let view = world.block(dim, p);
            let short = view.short();
            if view.is_air()
                || crate::block_tick::fluid_info(&view).is_some() {
                continue;
            }
            // Breakable before replaceable: snow layers, tall
            // grass, flowers etc. are both, and vanilla breaks
            // them with drops instead of silently vanishing.
            if piston_breakable(short) {
                if !via_adhesion {
                    destroyed.push(p);
                }
                continue;
            }
            // Immovable before replaceable: light_block /
            // structure_void are both, and Bedrock pistons
            // cannot move them.
            if piston_immovable(short)
                || (is_piston(&view.name)
                    && piston_head_extended(world, dim, p, &view)) {
                if via_adhesion {
                    continue; // does not stick; piston still moves
                }
                return None;
            }
            if crate::block_tick::is_replaceable(short) {
                continue;
            }
            moved.push(p);
            moved_set.insert(p);
            if moved.len() > 12 { return None; }
            // Destination cell must clear (chain push).
            work.push_back((add(p, dir), false));
            // Slime/honey adhesion (Horizon pistons.rs):
            // perpendicular-axis branching neighbours PLUS the
            // block behind the sticky block (sticky chain) --
            // so blocks below and behind a sticky block come
            // along, and a slime block resting on movable
            // ground drags/jams on the floor instead of
            // sliding over it. The front neighbour is the
            // destination chain above. Glazed terracotta and
            // the slime/honey pair never stick.
            if is_sticky_block(short) {
                for d in DIRS6 {
                    if d == dir { continue; }
                    let n = add(p, d);
                    if n == piston_pos
                        || moved_set.contains(&n) {
                        continue;
                    }
                    let nv = world.block(dim, n);
                    if nv.is_air()
                        || nv.short().contains("glazed_terracotta")
                        || (short.contains("slime")
                            && nv.short() == "honey_block")
                        || (short == "honey_block"
                            && nv.short().contains("slime")) {
                        continue;
                    }
                    work.push_back((n, true));
                }
            }
        }
        Some((moved, destroyed))
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_moves(&mut self, world: &mut dyn BlockWorld, dim: i32,
                   piston_pos: Pos, facing: i64, extending: bool,
                   moved: &[Pos], dir: Pos,
                   changed: &mut Vec<Pos>,
                   effects: &mut Vec<Effect>) {
        // Snapshot views AND the engine state that
        // belongs to each moved block (BH wave12)
        // before clearing anything: in a pushed chain
        // every destination is the next block's
        // from-cell, so transferring cell-by-cell
        // would clobber the next block's state.
        // Observer pulse state is excluded on purpose
        // (a moved observer pulses fresh at its
        // destination); position-based scheduled
        // ticks (dispenser/lamp) stay at their cell.
        struct Carried {
            source_signal: Option<i32>,
            source_kind: Option<String>,
            source_until: Option<u64>,
            input_power: Option<i32>,
            input_kind: Option<String>,
            note_pitch: Option<i32>,
            daylight: bool,
            piston_extended: Option<bool>,
        }
        let snapshot: Vec<(Pos, BlockView, Carried)> =
            moved.iter().map(|p| {
                let key = (dim, *p);
                (*p, world.block(dim, *p), Carried {
                    source_signal:
                        self.source_signal.get(&key).copied(),
                    source_kind:
                        self.source_kind.get(&key).cloned(),
                    source_until:
                        self.source_until.get(&key).copied(),
                    input_power:
                        self.input_power.get(&key).copied(),
                    input_kind:
                        self.input_kind.get(&key).cloned(),
                    note_pitch:
                        self.note_pitch.get(&key).copied(),
                    daylight: self.daylight_cells.contains(&key),
                    piston_extended:
                        self.piston_extended.get(&key).copied(),
                })
            }).collect();
        // The live-only source pulse follows its block:
        // retarget its expiry, or the moved target /
        // trapped chest would stay powered forever and
        // the expiry would clear a replacement at the
        // old cell. A moved observer's old pulse-off
        // must not cut its fresh destination pulse.
        // Single pass over the pending queue keyed on
        // ORIGINAL positions: in a chain, retargeting
        // cell-by-cell would move the first block's
        // expiry twice (2 -> 3 -> 4).
        let dest_of: HashMap<Pos, Pos> = snapshot.iter()
            .map(|(p, _, _)| (*p, add(*p, dir))).collect();
        // One batch id per piston move that actually
        // relocates a container (BH wave24); a
        // container-free move consumes no id.
        let batch = if snapshot.iter().any(|(_, v, _)| {
            is_piston_container_block(v.short())
        }) {
            let batch = self.next_relocate_batch;
            self.next_relocate_batch += 1;
            batch
        } else { 0 };
        for pd in self.pending.iter_mut() {
            if pd.dim == dim
                && pd.kind == PendingKind::SourceOff {
                if let Some(dest) = dest_of.get(&pd.pos) {
                    pd.pos = *dest;
                }
            }
        }
        self.pending.retain(|pd| !(
            pd.kind == PendingKind::ObserverOff
                && pd.dim == dim
                && (dest_of.contains_key(&pd.pos)
                    || dest_of.values().any(|d| *d == pd.pos))));
        for (p, _, _) in &snapshot {
            // Queued moves belong to the cell's old
            // occupant: a pushed piston re-queues from
            // its destination notify if still powered.
            self.piston_delay.forget(dim, *p);
            self.piston_delay.forget(dim, add(*p, dir));
        }
        for (p, _, _) in &snapshot {
            self.clear_cell_state(dim, *p);
            self.clear_cell_state(dim, add(*p, dir));
            world.set_block(dim, *p, &BlockView::air());
        }
        for (p, view, carried) in &snapshot {
            let dest = add(*p, dir);
            world.set_block(dim, dest, view);
            let key = (dim, dest);
            if let Some(v) = carried.source_signal {
                self.source_signal.insert(key, v);
            }
            if let Some(v) = &carried.source_kind {
                self.source_kind.insert(key, v.clone());
            }
            if let Some(v) = carried.source_until {
                self.source_until.insert(key, v);
            }
            if let Some(v) = carried.input_power {
                self.input_power.insert(key, v);
            }
            if let Some(v) = &carried.input_kind {
                self.input_kind.insert(key, v.clone());
            }
            if let Some(v) = carried.note_pitch {
                self.note_pitch.insert(key, v);
            }
            if carried.daylight {
                self.daylight_cells.insert(key);
            }
            if let Some(v) = carried.piston_extended {
                self.piston_extended.insert(key, v);
            }
            // Moving-block descriptor: placeholder cell
            // is the destination, carried state is the
            // block as it was (states preserved exactly,
            // facing included for a pushed piston).
            self.moving_blocks.push(MovingBlock {
                dim, piston_pos, cell: dest,
                from: *p, to: dest, moved: view.clone(),
                facing, extending, source: false,
                started_tick: self.last_now,
            });
            // Container data follows its block (BH
            // wave24): typed record for the claim
            // queue + the Custom effect for an
            // effects-only coordinator, container
            // blocks only. Emitted here, inside the
            // move, so both precede the changed-cell
            // RedstoneNotify stream.
            if is_piston_container_block(view.short()) {
                let rec = PistonContainerRelocate {
                    dim, from: *p, to: dest, dir,
                    facing: facing_int_from_dir(dir),
                    block: Some(view.short().to_string()),
                    batch,
                };
                effects.push(rec.to_effect());
                self.piston_relocates.push(rec);
            }
            Self::push_changed(changed, *p);
            Self::push_changed(changed, dest);
        }
    }
}

/// Comparator output, Horizon `comparator_calculate_output`
/// shape: no input -> 0; side stronger than input -> 0 (both
/// modes); subtract -> input - side; compare -> input.
pub fn comparator_output(input: i32, side: i32, subtract: bool)
    -> i32
{
    horizon_world::level::bedrock_comparator_output(
        input, side, subtract)
}

// Detector-rail / container comparator pure decisions:
// horizon_gameplay::minecarts::detector_signal single owner
// (live: server tick_one_vehicle drives set_source from it;
// rail_data_bit below is the state fallback).
// Local duplicates deleted.
/// Target block signal from hit offset from centre (0 = dead
/// centre -> 15, 0.5 = edge -> 1; a miss is handled by caller).
pub fn target_signal(centre_offset: f64) -> i32 {
    // Horizon target_projectile_hit: ceil(15 * (0.5-d)/0.5), min 1.
    let offset = centre_offset.clamp(0.0, 0.5);
    ((15.0 * ((0.5 - offset) / 0.5)).ceil() as i32).clamp(1, 15)
}
/// Target pulse length: arrows hold 20 ticks, other projectiles 8.
pub fn target_pulse_ticks(arrow: bool) -> u64 {
    if arrow { 20 } else { 8 }
}
/// Button pulse length: wooden buttons 30 ticks, stone/metal 20.
pub fn button_pulse_ticks(short: &str) -> u64 {
    if is_wooden_button(short) { 30 } else { 20 }
}
pub fn is_wooden_button(short: &str) -> bool {
    short.ends_with("_button")
        && !matches!(short, "stone_button"
            | "polished_blackstone_button")
}
/// Only wooden buttons are held pressed by a stuck arrow
/// (Horizon button_check_pressed arrows flag).
pub fn button_arrow_pressable(short: &str) -> bool {
    is_wooden_button(short)
}
/// Note block muffled by any non-air block above except a
/// mob/custom head on top (their own instrument, BH wave27).
pub fn note_blocked_above(above_short: &str, _above_solid: bool)
    -> bool
{
    // BH wave27: solidity does not decide (Horizon
    // `note_play`: works-above head or air above,
    // else silent); the parameter stays only so
    // existing callers keep compiling.
    note_head_instrument(above_short).is_none()
        && !matches!(above_short,
                     "air" | "cave_air" | "void_air")
}
/// Instrument a note block actually plays, or
/// `None` when muffled (BH wave27, Horizon
/// `note_play` + `instrument_works_above`): a
/// mob/custom head above supplies its own
/// instrument and sounds over any block below;
/// otherwise the cell above must be air and the
/// instrument comes from the block below; any
/// other block above -- solid or not -- muffles.
pub fn note_play_instrument(above_short: &str,
                            below_short: &str)
    -> Option<&'static str>
{
    if let Some(head) = note_head_instrument(above_short) {
        return Some(head);
    }
    if matches!(above_short, "air" | "cave_air" | "void_air") {
        Some(note_instrument(below_short))
    } else {
        None
    }
}
pub fn note_head_instrument(head_short: &str) -> Option<&'static str> {
    Some(match head_short {
        "zombie_head" | "zombie_wall_head" => "zombie",
        "skeleton_skull" | "skeleton_wall_skull" => "skeleton",
        "wither_skeleton_skull" | "wither_skeleton_wall_skull" => {
            "wither_skeleton"
        }
        "creeper_head" | "creeper_wall_head" => "creeper",
        "dragon_head" | "dragon_wall_head" => "dragon",
        "piglin_head" | "piglin_wall_head" => "piglin",
        "player_head" | "player_wall_head" => "custom_head",
        _ => return None,
    })
}
/// Bell rings only when struck on the bell proper (Horizon
/// bell_hit): horizontal face, click height <= 0.8124, and the
/// attachment/facing axis rule. `attachment` is the Bedrock
/// bell `attachment` state (standing/hanging/side/multiple).
pub fn bell_hit_rings(attachment: &str, facing_axis_x: bool,
                      face_axis_x: bool, face_horizontal: bool,
                      click_y: f64) -> bool {
    if !face_horizontal || click_y > 0.8124 { return false; }
    match attachment {
        "standing" => facing_axis_x == face_axis_x,
        "side" | "multiple" => facing_axis_x != face_axis_x,
        "hanging" => true,
        _ => false,
    }
}
/// Lectern comparator signal from page position: no book = 0,
/// otherwise 1..15 scaled across the book's pages.
pub fn lectern_signal(has_book: bool, page: i32, pages: i32) -> i32 {
    if !has_book || pages <= 0 { return 0; }
    let page = page.clamp(0, pages - 1);
    if pages == 1 { return 15; }
    (1 + (page as f64 / (pages - 1) as f64 * 14.0).floor() as i32)
        .clamp(1, 15)
}
/// Item-frame comparator signal: empty = 0, else rotation+1.
pub fn item_frame_signal(has_item: bool, rotation: i32) -> i32 {
    if has_item { rotation.rem_euclid(8) + 1 } else { 0 }
}
/// Daylight detector from real sky light (Horizon
/// daylight_detector_update_signal): effective sky light minus
/// sky darken, sun-angle shaped unless inverted. `sun_cos` is
/// cos of the adjusted sun angle (1 at noon). Use when the
/// coordinator has a light engine; `daylight_signal` is the
/// time-only approximation.
pub fn daylight_signal_from_sky(sky_light: i32, sky_darken: i32,
                                inverted: bool, sun_cos: f64) -> i32 {
    // BH wave51: clamp the effective sky light to
    // its 0..=15 domain BEFORE shaping, saturating
    // the subtraction -- the old plain
    // `sky_light - sky_darken` panicked in debug
    // (wrapped in release) on extreme inputs, and
    // shaping before the final clamp let a corrupt
    // sky light above 15 (or a `sun_cos` outside
    // -1..=1, which no real cosine takes) saturate
    // the output to 15 instead of scaling the
    // clamped light. NaN cos keeps the old result
    // 0. Every in-range input is unchanged.
    let effective = sky_light.saturating_sub(sky_darken)
        .clamp(0, 15);
    if inverted {
        return 15 - effective;
    }
    if effective == 0 {
        return 0;
    }
    let cos = if sun_cos.is_nan() {
        0.0
    } else {
        sun_cos.clamp(-1.0, 1.0)
    };
    ((effective as f64 * cos + 0.5).floor() as i32)
        .clamp(0, 15)
}
/// Slime-block bounce: landing velocity reflected at full
/// magnitude unless sneaking (Horizon piston_push
/// bounce_velocity shape for the entity coordinator).
pub fn slime_bounce_velocity(vy: f64, sneaking: bool) -> f64 {
    if sneaking || vy >= 0.0 { 0.0 } else { -vy }
}
/// Lightning rod pulse signal while struck.
pub fn lightning_rod_signal(struck: bool) -> i32 {
    if struck { 15 } else { 0 }
}
/// Jukebox power while a disc is playing (BH
/// wave28): strength 15 to adjacent wire,
/// repeaters and mechanism components, off when
/// the track ends or the disc is ejected. This is
/// NOT the comparator disc reading (that varies
/// per disc, persists while the disc is merely
/// stored, and arrives via
/// `BlockWorld::comparator_input`). Report it via
/// `RedstoneEngine::set_source` with the track
/// length as the pulse, and clear it on eject.
pub fn jukebox_signal(playing: bool) -> i32 {
    // Single owner: horizon-world signal_access (the same
    // block-entity source Horizon's evaluator reads).
    horizon_world::level::signal_access::
        bedrock_jukebox_signal(playing)
}

/// Tripwire line signal: hooks powered when string disturbed/cut.
pub fn tripwire_signal(disturbed: bool, cut_with_shears: bool) -> i32 {
    if disturbed && !cut_with_shears { 15 } else { 0 }
}

/// Shared test fixture (BH wave3): the six identical
/// per-module `lever` builders collapsed into one;
/// every test module below reaches it via `super::*`.
#[cfg(test)]
fn lever(on: bool) -> BlockView {
    BlockView::new("minecraft:lever")
        .with_int("open_bit", on as i64)
        .with_str("lever_direction", "up_east_west")
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;
    use crate::block_tick::BlockTickEngine;

    #[derive(Default)]
    struct TestWorld {
        blocks: HashMap<(i32, Pos), BlockView>,
    }
    impl TestWorld {
        fn put(&mut self, pos: Pos, name: &str) {
            self.blocks.insert((0, pos), BlockView::new(name));
        }
        fn putv(&mut self, pos: Pos, view: BlockView) {
            self.blocks.insert((0, pos), view);
        }
        fn name(&self, pos: Pos) -> String { self.block(0, pos).name }
        fn floor(&mut self, y: i32) {
            for x in -4..=20 {
                for z in -4..=4 {
                    self.put((x, y, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for TestWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            self.blocks.get(&(dim, pos)).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, dim: i32, pos: Pos, view: &BlockView) {
            if view.is_air() {
                self.blocks.remove(&(dim, pos));
            } else {
                self.blocks.insert((dim, pos), view.clone());
            }
        }
    }


    #[test]
    fn lever_wire_lamp_on_and_off() {
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(true));
        for x in 1..=5 { w.put((x, 64, 0), "minecraft:redstone_wire"); }
        w.put((6, 64, 0), "minecraft:redstone_lamp");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        assert_eq!(rs.wire_power(0, (5, 64, 0)), 11);
        assert_eq!(w.block(0, (5, 64, 0))
            .int("redstone_signal", 0), 11);
        assert_eq!(w.name((6, 64, 0)), "minecraft:lit_redstone_lamp");
        // Lever off: everything dies (the 0.6.5 dead path).
        w.putv((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        // Lamp turn-off lags 4 ticks (Horizon lamp rule).
        assert_eq!(w.name((6, 64, 0)), "minecraft:lit_redstone_lamp");
        rs.tick(&mut w, 14, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((6, 64, 0)), "minecraft:redstone_lamp");
        // Breaking wire mid-line cuts the far side.
        w.putv((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 20, &mut fx);
        assert_eq!(w.name((6, 64, 0)), "minecraft:lit_redstone_lamp");
        w.set_block(0, (3, 64, 0), &BlockView::air());
        rs.on_block_changed(&mut w, 0, (3, 64, 0), 30, &mut fx);
        rs.tick(&mut w, 34, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((6, 64, 0)), "minecraft:redstone_lamp");
    }

    #[test]
    fn wire_decay_buckets_long_run_and_slope_cut() {
        // Long straight run: 15 at the lever, then
        // -1 per wire, dead from the 16th wire on.
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(true));
        for x in 1..=20 {
            w.put((x, 64, 0), "minecraft:redstone_wire");
        }
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        assert_eq!(rs.wire_power(0, (15, 64, 0)), 1);
        assert_eq!(rs.wire_power(0, (16, 64, 0)), 0);
        assert_eq!(rs.wire_power(0, (20, 64, 0)), 0);

        // Diagonal climb onto a block conducts at
        // seed - 1 when the cell above the lower
        // wire is open...
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        w.putv((0, 64, 0), lever(true));
        w.put((1, 64, 0), "minecraft:redstone_wire");
        w.put((2, 64, 0), "minecraft:stone");
        w.put((2, 65, 0), "minecraft:redstone_wire");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 65, 0)), 14);
        // ...and a solid above the lower wire cuts
        // the climb off entirely.
        w.put((1, 65, 0), "minecraft:stone");
        rs.on_block_changed(&mut w, 0, (1, 65, 0), 10, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        assert_eq!(rs.wire_power(0, (2, 65, 0)), 0);
    }

    #[test]
    fn torch_does_not_power_diagonal_wire() {
        // Regression: the wire-seeding loop probes
        // diagonal slope neighbours, and the torch
        // arm of `power_into` had no adjacency gate,
        // so a torch diagonally above a wire seeded
        // it at 15 without touching it.
        let mut fx = Vec::new();
        // Torch at (0,64), wire up-diagonal at
        // (1,65) on its own stone support.
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        w.putv((0, 64, 0),
            BlockView::new("minecraft:redstone_torch")
                .with_str("torch_facing_direction", "top"));
        w.put((1, 64, 0), "minecraft:stone");
        w.put((1, 65, 0), "minecraft:redstone_wire");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 65, 0)), 0);
        assert_eq!(w.block(0, (1, 65, 0))
            .int("redstone_signal", 0), 0);

        // Same leak downward: torch at (0,65),
        // wire down-diagonal at (1,64).
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        w.put((0, 64, 0), "minecraft:stone");
        w.putv((0, 65, 0),
            BlockView::new("minecraft:redstone_torch")
                .with_str("torch_facing_direction", "top"));
        w.put((1, 64, 0), "minecraft:redstone_wire");
        rs.on_block_changed(&mut w, 0, (0, 65, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);

        // Adjacent wire still gets full power.
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        w.putv((0, 64, 0),
            BlockView::new("minecraft:redstone_torch")
                .with_str("torch_facing_direction", "top"));
        w.put((1, 64, 0), "minecraft:redstone_wire");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
    }

    #[test]
    fn torch_inverts_with_delay() {
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        // Torch on stone, wire out the side to a lamp.
        w.put((0, 64, 0), "minecraft:stone");
        w.putv((0, 65, 0), BlockView::new("minecraft:redstone_torch")
            .with_str("torch_facing_direction", "top"));
        w.put((1, 65, 0), "minecraft:redstone_wire");
        w.put((2, 65, 0), "minecraft:redstone_lamp");
        // Lever powering the stone under the torch (adjacent).
        w.putv((-1, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 65, 0), 0, &mut fx);
        assert_eq!(w.name((2, 65, 0)), "minecraft:lit_redstone_lamp");
        w.putv((-1, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (-1, 64, 0), 10, &mut fx);
        // Still on until the 2-tick delay fires.
        assert_eq!(w.name((2, 65, 0)), "minecraft:lit_redstone_lamp");
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((0, 65, 0)),
                   "minecraft:unlit_redstone_torch");
        rs.tick(&mut w, 16, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((2, 65, 0)), "minecraft:redstone_lamp");
    }

    #[test]
    fn repeater_delay_and_comparator_modes() {
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(true));
        w.put((1, 64, 0), "minecraft:redstone_wire");
        // Repeater facing east, delay setting 1 (4 game ticks).
        w.putv((2, 64, 0),
            BlockView::new("minecraft:unpowered_repeater")
                .with_str("minecraft:cardinal_direction", "east")
                .with_int("repeater_delay", 1));
        for x in 3..=8 { w.put((x, 64, 0), "minecraft:redstone_wire"); }
        w.put((9, 64, 0), "minecraft:redstone_lamp");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(w.name((9, 64, 0)), "minecraft:redstone_lamp");
        rs.tick(&mut w, 4, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((9, 64, 0)), "minecraft:lit_redstone_lamp");
        assert_eq!(rs.wire_power(0, (3, 64, 0)), 15);
        assert_eq!(w.name((2, 64, 0)), "minecraft:powered_repeater");

        // Comparator subtract: main 15 (lever), side wire power.
        let mut w2 = TestWorld::default();
        w2.floor(63);
        let mut rs2 = RedstoneEngine::new();
        w2.putv((0, 64, 0), lever(true));
        w2.putv((1, 64, 0),
            BlockView::new("minecraft:unpowered_comparator")
                .with_str("minecraft:cardinal_direction", "east")
                .with_int("output_subtract_bit", 1));
        w2.put((2, 64, 0), "minecraft:redstone_wire");
        w2.put((3, 64, 0), "minecraft:redstone_lamp");
        // Side input: redstone block north of comparator via wire.
        w2.put((1, 64, -2), "minecraft:redstone_block");
        w2.put((1, 64, -1), "minecraft:redstone_wire");
        rs2.on_block_changed(&mut w2, 0, (0, 64, 0), 0, &mut fx);
        rs2.tick(&mut w2, 2, &TickCtx::default(), &mut fx);
        // main 15 - side 15 = 0.
        assert_eq!(rs2.wire_power(0, (2, 64, 0)), 0);
        assert_eq!(w2.name((3, 64, 0)), "minecraft:redstone_lamp");
        // Remove side: output 15.
        w2.set_block(0, (1, 64, -2), &BlockView::air());
        rs2.on_block_changed(&mut w2, 0, (1, 64, -2), 10, &mut fx);
        rs2.tick(&mut w2, 12, &TickCtx::default(), &mut fx);
        assert_eq!(rs2.wire_power(0, (2, 64, 0)), 15);
        assert_eq!(w2.name((3, 64, 0)), "minecraft:lit_redstone_lamp");
    }

    #[test]
    fn piston_push_pull_and_limits() {
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        // Sticky piston facing east, lever behind (west), stone+slime.
        w.putv((0, 64, 0), lever(false));
        w.putv((1, 64, 0), BlockView::new("minecraft:sticky_piston")
            .with_int("facing_direction", 5));
        w.put((2, 64, 0), "minecraft:stone");
        w.put((3, 64, 0), "minecraft:slime_block");
        w.put((3, 65, 0), "minecraft:dirt"); // stuck to slime top
        // Immovable footing: slime does not stick to obsidian,
        // so it slides over it (on the stone floor it would
        // drag/jam on the floor block below it).
        w.put((3, 63, 0), "minecraft:obsidian");
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 0, &mut fx);
        w.putv((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        // 2-tick start delay: not at +0/+1, extended at +2.
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
        rs.tick(&mut w, 11, &TickCtx::default(), &mut fx);
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert!(rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(w.name((2, 64, 0)),
                   "minecraft:sticky_piston_arm_collision");
        assert_eq!(w.name((3, 64, 0)), "minecraft:stone");
        assert_eq!(w.name((4, 64, 0)), "minecraft:slime_block");
        assert_eq!(w.name((4, 65, 0)), "minecraft:dirt");
        // Retract pulls the stone back (slime stays: adhesion
        // is unilateral, a non-sticky block does not drag it).
        w.putv((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 20, &mut fx);
        assert!(rs.is_piston_extended(0, (1, 64, 0)));
        rs.tick(&mut w, 22, &TickCtx::default(), &mut fx);
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(w.name((2, 64, 0)), "minecraft:stone");
        // 13-block push fails, 12 succeeds.
        let mut w2 = TestWorld::default();
        w2.floor(63);
        let mut rs2 = RedstoneEngine::new();
        w2.putv((0, 64, 0), BlockView::new("minecraft:piston")
            .with_int("facing_direction", 5));
        for x in 1..=13 { w2.put((x, 64, 0), "minecraft:stone"); }
        let view = w2.block(0, (0, 64, 0));
        assert!(!rs2.piston_set(&mut w2, 0, (0, 64, 0), &view,
                                true, &mut fx));
        w2.set_block(0, (13, 64, 0), &BlockView::air());
        assert!(rs2.piston_set(&mut w2, 0, (0, 64, 0), &view,
                               true, &mut fx));
        assert_eq!(w2.name((13, 64, 0)), "minecraft:stone");
        // Obsidian blocks the push.
        let mut w3 = TestWorld::default();
        let mut rs3 = RedstoneEngine::new();
        w3.putv((0, 64, 0), BlockView::new("minecraft:piston")
            .with_int("facing_direction", 5));
        w3.put((1, 64, 0), "minecraft:obsidian");
        let view3 = w3.block(0, (0, 64, 0));
        assert!(!rs3.piston_set(&mut w3, 0, (0, 64, 0), &view3,
                                true, &mut fx));
    }

    #[test]
    fn observer_pulse_and_plate_and_dispenser_edge() {
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        // Observer facing west (watching x=0), output east to lamp.
        w.putv((1, 64, 0), BlockView::new("minecraft:observer")
            .with_str("minecraft:facing_direction", "west")
            .with_int("powered_bit", 0));
        w.put((2, 64, 0), "minecraft:redstone_wire");
        w.put((3, 64, 0), "minecraft:redstone_lamp");
        w.put((0, 64, 0), "minecraft:dirt");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 100, &mut fx);
        assert_eq!(w.name((3, 64, 0)), "minecraft:lit_redstone_lamp");
        rs.tick(&mut w, 102, &TickCtx::default(), &mut fx);
        rs.tick(&mut w, 106, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((3, 64, 0)), "minecraft:redstone_lamp");

        // Stone plate ignores items, counts living; dispenser edge
        // fires once per press.
        let mut w2 = TestWorld::default();
        w2.floor(63);
        let mut rs2 = RedstoneEngine::new();
        let mut fx2 = Vec::new();
        w2.putv((0, 64, 0),
            BlockView::new("minecraft:stone_pressure_plate")
                .with_int("redstone_signal", 0));
        w2.put((1, 64, 0), "minecraft:redstone_wire");
        w2.putv((2, 64, 0), BlockView::new("minecraft:dispenser")
            .with_int("facing_direction", 5)
            .with_int("triggered_bit", 0));
        rs2.plate_update(&mut w2, 0, (0, 64, 0), 1, 0, 0, &mut fx2);
        assert_eq!(rs2.wire_power(0, (1, 64, 0)), 0);
        rs2.plate_update(&mut w2, 0, (0, 64, 0), 1, 1, 10, &mut fx2);
        assert_eq!(rs2.wire_power(0, (1, 64, 0)), 15);
        // Dispenser fires 4 ticks after the rising edge.
        assert_eq!(fx2.iter()
            .filter(|f| matches!(f, Effect::Dispense { .. })).count(), 0);
        rs2.tick(&mut w2, 14, &TickCtx::default(), &mut fx2);
        let dispenses = fx2.iter()
            .filter(|f| matches!(f, Effect::Dispense { .. })).count();
        assert_eq!(dispenses, 1);
        // Hold: no re-fire. Release after hold, press again: refire.
        rs2.plate_update(&mut w2, 0, (0, 64, 0), 1, 1, 15, &mut fx2);
        rs2.tick(&mut w2, 40, &TickCtx::default(), &mut fx2);
        assert_eq!(rs2.wire_power(0, (1, 64, 0)), 0);
        rs2.plate_update(&mut w2, 0, (0, 64, 0), 1, 1, 50, &mut fx2);
        rs2.tick(&mut w2, 54, &TickCtx::default(), &mut fx2);
        let dispenses = fx2.iter()
            .filter(|f| matches!(f, Effect::Dispense { .. })).count();
        assert_eq!(dispenses, 2);
        let _ = BlockTickEngine::new(0);
    }

    #[test]
    fn daylight_and_note_and_door_rail_hopper() {
        assert_eq!(daylight_signal(6000, false), 15);
        assert_eq!(daylight_signal(18000, false), 0);
        assert_eq!(daylight_signal(18000, true), 15);
        assert_eq!(note_instrument("oak_log"), "bass");
        assert_eq!(note_instrument("sand"), "snare");
        assert_eq!(note_instrument("gold_block"), "bell");
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(true));
        w.put((1, 64, 0), "minecraft:redstone_wire");
        w.putv((2, 64, 0), BlockView::new("minecraft:iron_door")
            .with_int("open_bit", 0)
            .with_int("upper_block_bit", 0));
        w.putv((2, 65, 0), BlockView::new("minecraft:iron_door")
            .with_int("open_bit", 0)
            .with_int("upper_block_bit", 1));
        w.putv((1, 64, 1), BlockView::new("minecraft:golden_rail")
            .with_int("rail_data_bit", 0)
            .with_int("rail_direction", 1));
        w.putv((1, 64, -1), BlockView::new("minecraft:hopper")
            .with_int("facing_direction", 0)
            .with_int("toggle_bit", 0));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(w.block(0, (2, 64, 0)).boolean("open_bit", false));
        assert!(w.block(0, (2, 65, 0)).boolean("open_bit", false));
        assert!(w.block(0, (1, 64, 1)).boolean("rail_data_bit", false));
        assert!(w.block(0, (1, 64, -1)).boolean("toggle_bit", false));
    }


    #[test]
    fn note_instrument_basedrum_canonical_via_packets() {
        // Stone-like blocks: canonical `basedrum` from
        // packets::NOTE_INSTRUMENTS, never `bass_drum`.
        for below in ["stone", "cobblestone", "obsidian",
                      "netherrack", "bedrock", "sandstone",
                      "quartz_block", "smooth_stone",
                      "deepslate", "polished_blackstone",
                      "stone_bricks"] {
            assert_eq!(note_instrument(below), "basedrum",
                       "{below}");
            assert_ne!(note_instrument(below), "bass_drum",
                       "{below}");
        }
        assert!(crate::packets::NOTE_INSTRUMENTS
            .contains(&"basedrum"));
        assert!(!crate::packets::NOTE_INSTRUMENTS
            .contains(&"bass_drum"));
        // Every arm of note_instrument (one representative
        // block each, plus the harp fallback) returns a
        // name that exists verbatim in the canonical
        // packets table -- no local spellings leak out.
        for below in ["sand", "red_concrete_powder", "glass",
                      "white_stained_glass", "stone",
                      "gold_block", "clay", "packed_ice",
                      "bone_block", "iron_block", "soul_sand",
                      "pumpkin", "emerald_block", "hay_block",
                      "glowstone", "oak_log", "air", "dirt"] {
            let name = note_instrument(below);
            assert!(crate::packets::NOTE_INSTRUMENTS
                        .contains(&name),
                    "{below} -> {name} not in NOTE_INSTRUMENTS");
        }
    }

    #[test]
    fn systems_072_redstone() {
        // Copper bulb toggles lit on rising edges only.
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(false));
        w.putv((1, 64, 0), BlockView::new("minecraft:copper_bulb")
            .with_int("lit", 0).with_int("powered_bit", 0));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(!w.block(0, (1, 64, 0)).boolean("lit", false));
        w.putv((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert!(w.block(0, (1, 64, 0)).boolean("lit", false));
        assert!(w.block(0, (1, 64, 0)).boolean("powered_bit", false));
        // Recompute while still powered: no re-toggle.
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 11, &mut fx);
        assert!(w.block(0, (1, 64, 0)).boolean("lit", false));
        w.putv((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 20, &mut fx);
        assert!(w.block(0, (1, 64, 0)).boolean("lit", false));
        w.putv((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 30, &mut fx);
        assert!(!w.block(0, (1, 64, 0)).boolean("lit", false));

        // Powered rail propagation: 8 rails from the powered one.
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        w.putv((0, 64, 0), lever(true));
        for x in 1..=12 {
            w.putv((x, 64, 0), BlockView::new("minecraft:golden_rail")
                .with_int("rail_data_bit", 0)
                .with_int("rail_direction", 1));
        }
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(w.block(0, (9, 64, 0)).boolean("rail_data_bit", false));
        assert!(!w.block(0, (10, 64, 0)).boolean("rail_data_bit", false));

        // TNT primes once per rising edge, not per recompute.
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(true));
        w.put((1, 64, 0), "minecraft:tnt");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1, &mut fx);
        rs.recompute(&mut w, 0, (1, 64, 0), 2, &mut fx);
        assert_eq!(fx.iter()
            .filter(|f| matches!(f, Effect::PrimeTnt { .. })).count(), 1);

        // Observer pulses when it appears (placement/move).
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((1, 64, 0), BlockView::new("minecraft:observer")
            .with_str("minecraft:facing_direction", "west")
            .with_int("powered_bit", 0));
        w.put((2, 64, 0), "minecraft:redstone_wire");
        w.put((3, 64, 0), "minecraft:redstone_lamp");
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 100, &mut fx);
        assert_eq!(w.name((3, 64, 0)), "minecraft:lit_redstone_lamp");
        rs.tick(&mut w, 102, &TickCtx::default(), &mut fx);
        rs.tick(&mut w, 106, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((3, 64, 0)), "minecraft:redstone_lamp");

        // Helpers.
        assert_eq!(sculk_activation(7, Some(7), false, 100, 0),
            Some((7, 130)));
        assert_eq!(sculk_activation(7, Some(3), false, 100, 0), None);
        assert_eq!(target_signal(0.0), 15);
        assert_eq!(lightning_rod_signal(true), 15);
    }

    #[test]
    fn hand_toggled_trapdoor_survives_unpowered_notify() {
        // EXBY phone bug: trapdoor opened by hand, next click
        // could not close it because the engine forced
        // open=input>0 on every notify.
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), BlockView::new("minecraft:oak_trapdoor")
            .with_int("open_bit", 1));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(w.block(0, (0, 64, 0)).boolean("open_bit", false),
            "hand-opened trapdoor must stay open unpowered");
        // Hand-close, notify again: stays closed.
        let v = w.block(0, (0, 64, 0)).clone().with_int("open_bit", 0);
        w.putv((0, 64, 0), v);
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1, &mut fx);
        assert!(!w.block(0, (0, 64, 0)).boolean("open_bit", false));
        // Lever edge still drives it both ways.
        w.putv((1, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 2, &mut fx);
        assert!(w.block(0, (0, 64, 0)).boolean("open_bit", false));
        w.putv((1, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 3, &mut fx);
        assert!(!w.block(0, (0, 64, 0)).boolean("open_bit", false));
    }

    #[test]
    fn lever_072_placement_direction_and_toggle_preserves_it() {
        // Wall faces point out of the support; floor/ceiling axis
        // follows the placer's facing. (Regression: placement left
        // the default down_east_west for every lever, displacing
        // wall/ceiling levers on the client.)
        assert_eq!(lever_direction_for_placement(2, 3), "north");
        assert_eq!(lever_direction_for_placement(3, 2), "south");
        assert_eq!(lever_direction_for_placement(4, 5), "west");
        assert_eq!(lever_direction_for_placement(5, 4), "east");
        assert_eq!(lever_direction_for_placement(1, 5),
                   "down_east_west");
        assert_eq!(lever_direction_for_placement(1, 2),
                   "down_north_south");
        assert_eq!(lever_direction_for_placement(0, 4),
                   "up_east_west");
        assert_eq!(lever_direction_for_placement(0, 3),
                   "up_north_south");
        // Attached block per direction.
        assert_eq!(lever_attached_offset(Some("north")), (0, 0, 1));
        assert_eq!(lever_attached_offset(Some("east")), (-1, 0, 0));
        assert_eq!(lever_attached_offset(Some("down_east_west")),
                   (0, -1, 0));
        assert_eq!(lever_attached_offset(Some("up_north_south")),
                   (0, 1, 0));
        // Toggle flips only open_bit, direction untouched.
        let v = BlockView::new("minecraft:lever")
            .with_int("open_bit", 0)
            .with_str("lever_direction", "north");
        let on = lever_toggled(&v);
        assert!(on.boolean("open_bit", false));
        assert_eq!(on.string("lever_direction"), Some("north"));
        let off = lever_toggled(&on);
        assert!(!off.boolean("open_bit", true));
        assert_eq!(off.string("lever_direction"), Some("north"));
    }

    #[test]
    fn lever_072_strong_power_only_attached_block() {
        // Wall lever (direction east, attached stone to its west)
        // strongly powers that stone, so wire on the far side of
        // the stone lights; a stone on another side is only weak
        // powered and does not re-emit through itself.
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.put((0, 64, 0), "minecraft:stone"); // attached
        w.putv((1, 64, 0), BlockView::new("minecraft:lever")
            .with_int("open_bit", 1)
            .with_str("lever_direction", "east"));
        w.put((-1, 64, 0), "minecraft:redstone_wire");
        w.put((-2, 64, 0), "minecraft:redstone_lamp");
        // Non-attached side: stone north of lever, wire beyond it.
        w.put((1, 64, -1), "minecraft:stone");
        w.put((1, 64, -2), "minecraft:redstone_wire");
        w.put((1, 64, -3), "minecraft:redstone_lamp");
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 0, &mut fx);
        assert_eq!(w.name((-2, 64, 0)), "minecraft:lit_redstone_lamp",
                   "through attached stone");
        assert_eq!(w.name((1, 64, -3)), "minecraft:redstone_lamp",
                   "no strong power through non-attached stone");
        // Toggle off via lever_toggled: network dies, direction kept.
        let cur = w.block(0, (1, 64, 0));
        w.putv((1, 64, 0), lever_toggled(&cur));
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 10, &mut fx);
        rs.tick(&mut w, 14, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((-2, 64, 0)), "minecraft:redstone_lamp");
        assert_eq!(w.block(0, (1, 64, 0))
            .string("lever_direction"), Some("east"));
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A remainder: copper-bulb comparator + Bedrock observer
// semantics note (W82). The sculk half of this section (vibration
// frequencies, sensor radius, wool occlusion, shrieker warning
// ladder) moved to its single owner `crate::live48::sculk` in BH
// wave4 and is re-exported at the top of this file; do not
// re-add local copies here.
// ---------------------------------------------------------------------------

/// Copper bulb comparator reading: lit = 15, unlit = 0 (the toggle
/// itself is rising-edge in the recompute above).
pub fn copper_bulb_signal(lit: bool) -> i32 {
    if lit { 15 } else { 0 }
}

/// Bedrock observer semantics (W82): pulses 2 ticks on a block
/// UPDATE in front of it, not on every state change like Java —
/// e.g. crop/stem growth that only changes state without an update
/// is missed. Integrator: feed `on_block_changed` for real updates
/// only; do not synthesise observer pulses from random-tick growth.
pub const OBSERVER_PULSE_TICKS_BEDROCK: u64 = 2;

#[cfg(all(test, feature = "core-tests"))]
mod tests_copper_bulb_observer {
    use super::*;

    // Sculk cases that used to live here are covered by
    // live48::sculk::tests (single owner, BH wave4);
    // only the non-sculk asserts stay.
    #[test]
    fn copper_bulb_and_observer_pulse() {
        assert_eq!(copper_bulb_signal(true), 15);
        assert_eq!(copper_bulb_signal(false), 0);
        assert_eq!(OBSERVER_PULSE_TICKS_BEDROCK, 2);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane11 {
    use super::*;

    // TestWorld/lever helpers are private to `tests`; rebuild the
    // minimal fixtures here via the public engine surface.
    #[derive(Default)]
    struct W {
        blocks: HashMap<(i32, Pos), BlockView>,
    }
    impl W {
        fn put(&mut self, pos: Pos, name: &str) {
            self.blocks.insert((0, pos), BlockView::new(name));
        }
        fn putv(&mut self, pos: Pos, view: BlockView) {
            self.blocks.insert((0, pos), view);
        }
        fn name(&self, pos: Pos) -> String { self.block(0, pos).name }
        fn floor(&mut self) {
            for x in -4..=20 {
                for z in -4..=4 {
                    self.put((x, 63, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            self.blocks.get(&(dim, pos)).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, dim: i32, pos: Pos, view: &BlockView) {
            if view.is_air() {
                self.blocks.remove(&(dim, pos));
            } else {
                self.blocks.insert((dim, pos), view.clone());
            }
        }
    }

    #[test]
    fn wire_powers_below_not_above_and_piston_front_is_dead() {
        // BH wave20: lane11 had the vertical rule
        // backwards. Dust weakly powers the block
        // below it, never the block above; beside
        // the line a lamp still lights via Bedrock's
        // bend toward mechanism components.
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.put((0, 64, 0), "minecraft:redstone_block");
        w.put((1, 64, 0), "minecraft:redstone_wire");
        w.put((2, 64, 0), "minecraft:redstone_wire");
        w.put((2, 63, 0), "minecraft:redstone_lamp"); // below wire
        w.put((2, 64, 1), "minecraft:redstone_lamp"); // beside wire
        w.put((2, 65, 0), "minecraft:redstone_lamp"); // above wire
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 14);
        assert_eq!(w.name((2, 63, 0)), "minecraft:lit_redstone_lamp");
        assert_eq!(w.name((2, 64, 1)), "minecraft:lit_redstone_lamp");
        assert_eq!(w.name((2, 65, 0)), "minecraft:redstone_lamp");

        // Piston facing east: lever on the front face does not
        // extend it; lever behind does.
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        w.putv((1, 64, 0), BlockView::new("minecraft:piston")
            .with_int("facing_direction", 5));
        w.putv((2, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (2, 64, 0), 0, &mut fx);
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
        w.set_block(0, (2, 64, 0), &BlockView::air());
        w.putv((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert!(rs.is_piston_extended(0, (1, 64, 0)));
    }

    #[test]
    fn comparator_side_is_control_only_and_reads_are_directional() {
        // Lever beside a subtract comparator does not subtract.
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(true));
        w.putv((1, 64, 0),
            BlockView::new("minecraft:unpowered_comparator")
                .with_str("minecraft:cardinal_direction", "east")
                .with_int("output_subtract_bit", 1));
        w.putv((1, 64, -1), lever(true)); // side lever
        w.put((2, 64, 0), "minecraft:redstone_wire");
        w.put((3, 64, 0), "minecraft:redstone_lamp");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        assert_eq!(w.name((3, 64, 0)), "minecraft:lit_redstone_lamp");
        assert!(w.block(0, (1, 64, 0))
            .boolean("output_lit_bit", false));

        // Sideways repeater behind a comparator reads 0.
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        w.putv((0, 64, 1), lever(true));
        w.putv((0, 64, 0),
            BlockView::new("minecraft:unpowered_repeater")
                .with_str("minecraft:cardinal_direction", "north")
                .with_int("repeater_delay", 0));
        w.putv((1, 64, 0),
            BlockView::new("minecraft:unpowered_comparator")
                .with_str("minecraft:cardinal_direction", "east")
                .with_int("output_subtract_bit", 0));
        w.put((2, 64, 0), "minecraft:redstone_wire");
        rs.on_block_changed(&mut w, 0, (0, 64, 1), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        rs.tick(&mut w, 4, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);

        // Candle cake reads 14 through a comparator.
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        w.put((0, 64, 0), "minecraft:white_candle_cake");
        w.putv((1, 64, 0),
            BlockView::new("minecraft:unpowered_comparator")
                .with_str("minecraft:cardinal_direction", "east")
                .with_int("output_subtract_bit", 0));
        w.put((2, 64, 0), "minecraft:redstone_wire");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 14);
    }

    #[test]
    fn dispenser_delay_weighted_plate_and_strong_faces() {
        // Dispenser fires at +4 even if power drops at +1.
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(true));
        w.putv((1, 64, 0), BlockView::new("minecraft:dispenser")
            .with_int("facing_direction", 5)
            .with_int("triggered_bit", 0));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        w.putv((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1, &mut fx);
        rs.tick(&mut w, 3, &TickCtx::default(), &mut fx);
        assert_eq!(fx.iter()
            .filter(|f| matches!(f, Effect::Dispense { .. })).count(), 0);
        rs.tick(&mut w, 4, &TickCtx::default(), &mut fx);
        assert_eq!(fx.iter()
            .filter(|f| matches!(f, Effect::Dispense { .. })).count(), 1);

        // Weighted plate holds 10 ticks, not 20.
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        w.putv((0, 64, 0),
            BlockView::new("minecraft:light_weighted_pressure_plate")
                .with_int("redstone_signal", 0));
        w.put((1, 64, 0), "minecraft:redstone_wire");
        rs.plate_update(&mut w, 0, (0, 64, 0), 15, 15, 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        rs.tick(&mut w, 9, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        rs.tick(&mut w, 10, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);

        // Target strongly powers through the stone behind it.
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        w.put((0, 64, 0), "minecraft:target");
        w.put((1, 64, 0), "minecraft:stone");
        w.put((2, 64, 0), "minecraft:redstone_wire");
        w.put((3, 64, 0), "minecraft:redstone_lamp");
        rs.set_source(&mut w, 0, (0, 64, 0), 10, 8, 0, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 10);
        assert_eq!(w.name((3, 64, 0)), "minecraft:lit_redstone_lamp");

        // Sculk sensor strongly powers the block below it.
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        w.put((0, 65, 0), "minecraft:sculk_sensor");
        w.put((0, 64, 0), "minecraft:stone");
        w.put((1, 64, 0), "minecraft:redstone_wire");
        rs.set_source(&mut w, 0, (0, 65, 0), 7, 30, 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 7);
    }

    #[test]
    fn repeater_lock_freezes_scheduled_output() {
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(false));
        w.put((1, 64, 0), "minecraft:redstone_wire");
        // Main repeater, delay setting 3 (8 ticks).
        w.putv((2, 64, 0),
            BlockView::new("minecraft:unpowered_repeater")
                .with_str("minecraft:cardinal_direction", "east")
                .with_int("repeater_delay", 3));
        w.put((3, 64, 0), "minecraft:redstone_wire");
        w.put((4, 64, 0), "minecraft:redstone_lamp");
        // Locking repeater from the north, delay 0.
        w.putv((2, 64, -1),
            BlockView::new("minecraft:unpowered_repeater")
                .with_str("minecraft:cardinal_direction", "south")
                .with_int("repeater_delay", 0));
        w.putv((2, 64, -2), lever(false));
        rs.on_block_changed(&mut w, 0, (2, 64, 0), 0, &mut fx);
        // Power main input and lock at the same time: lock lands
        // at +2, main output was due at +8 and must freeze.
        w.putv((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        w.putv((2, 64, -2), lever(true));
        rs.on_block_changed(&mut w, 0, (2, 64, -2), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        rs.tick(&mut w, 8, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (3, 64, 0)), 0);
        assert_eq!(w.name((4, 64, 0)), "minecraft:redstone_lamp");
        // Unlock: output re-evaluates and lands after its delay.
        w.putv((2, 64, -2), lever(false));
        rs.on_block_changed(&mut w, 0, (2, 64, -2), 10, &mut fx);
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        rs.tick(&mut w, 20, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((4, 64, 0)), "minecraft:lit_redstone_lamp");
    }

    #[test]
    fn torch_burnout_counts_offs_and_relights() {
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.put((0, 64, 0), "minecraft:stone");
        w.putv((0, 65, 0), BlockView::new("minecraft:redstone_torch")
            .with_str("torch_facing_direction", "top"));
        w.putv((-1, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 65, 0), 0, &mut fx);
        // 8 switch-offs inside 60 ticks.
        for i in 0..8u64 {
            let t = i * 4;
            w.putv((-1, 64, 0), lever(true));
            rs.on_block_changed(&mut w, 0, (-1, 64, 0), t, &mut fx);
            rs.tick(&mut w, t + 2, &TickCtx::default(), &mut fx);
            assert_eq!(w.name((0, 65, 0)),
                       "minecraft:unlit_redstone_torch");
            w.putv((-1, 64, 0), lever(false));
            rs.on_block_changed(&mut w, 0, (-1, 64, 0), t + 2, &mut fx);
            if i < 7 {
                rs.tick(&mut w, t + 4, &TickCtx::default(), &mut fx);
                assert_eq!(w.name((0, 65, 0)),
                           "minecraft:redstone_torch");
            }
        }
        // Burned out at t=30: lever is off but torch stays unlit
        // until the 160-tick retry relights it.
        rs.tick(&mut w, 100, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((0, 65, 0)),
                   "minecraft:unlit_redstone_torch");
        rs.tick(&mut w, 190, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((0, 65, 0)), "minecraft:redstone_torch");
    }

    #[test]
    fn command_blocks_and_note_muffle_and_helpers() {
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(true));
        w.put((1, 64, 0), "minecraft:command_block");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1, &mut fx);
        assert_eq!(fx.iter().filter(|f| matches!(f,
            Effect::Custom { payload, .. }
                if *payload == COMMAND_BLOCK_TRIGGER)).count(), 1);

        // Repeating: one trigger per powered tick.
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(true));
        w.put((1, 64, 0), "minecraft:repeating_command_block");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        for t in 1..=3 {
            rs.tick(&mut w, t, &TickCtx::default(), &mut fx);
        }
        assert_eq!(fx.iter().filter(|f| matches!(f,
            Effect::Custom { payload, .. }
                if *payload == COMMAND_BLOCK_TRIGGER)).count(), 3);
        w.putv((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 4, &mut fx);
        rs.tick(&mut w, 5, &TickCtx::default(), &mut fx);
        assert_eq!(fx.iter().filter(|f| matches!(f,
            Effect::Custom { payload, .. }
                if *payload == COMMAND_BLOCK_TRIGGER)).count(), 3);

        // Note block muffled by stone above, sounds when clear.
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(true));
        w.put((1, 64, 0), "minecraft:noteblock");
        w.put((1, 65, 0), "minecraft:stone");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(fx.iter()
            .filter(|f| matches!(f, Effect::NotePlay { .. })).count(), 0);
        w.set_block(0, (1, 65, 0), &BlockView::air());
        w.putv((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        w.putv((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 20, &mut fx);
        assert_eq!(fx.iter()
            .filter(|f| matches!(f, Effect::NotePlay { .. })).count(), 1);

        // Pure helpers (Horizon tables).
        assert_eq!(button_pulse_ticks("oak_button"), 30);
        assert_eq!(button_pulse_ticks("stone_button"), 20);
        assert!(button_arrow_pressable("birch_button"));
        assert!(!button_arrow_pressable("polished_blackstone_button"));
        assert_eq!(target_signal(0.0), 15);
        assert_eq!(target_signal(0.1), 12);
        assert_eq!(target_signal(0.5), 1);
        assert_eq!(target_pulse_ticks(true), 20);
        assert_eq!(target_pulse_ticks(false), 8);
        assert_eq!(lectern_signal(false, 0, 10), 0);
        assert_eq!(lectern_signal(true, 0, 10), 1);
        assert_eq!(lectern_signal(true, 9, 10), 15);
        assert_eq!(item_frame_signal(true, 0), 1);
        assert_eq!(item_frame_signal(true, 7), 8);
        assert_eq!(item_frame_signal(false, 7), 0);
        assert!(bell_hit_rings("hanging", true, false, true, 0.5));
        assert!(!bell_hit_rings("standing", true, false, true, 0.5));
        assert!(!bell_hit_rings("hanging", true, false, true, 0.9));
        assert_eq!(daylight_signal_from_sky(15, 0, false, 1.0), 15);
        assert_eq!(daylight_signal_from_sky(15, 0, true, 1.0), 0);
        assert_eq!(daylight_signal_from_sky(10, 4, false, 0.5), 3);
        assert_eq!(slime_bounce_velocity(-0.8, false), 0.8);
        assert_eq!(slime_bounce_velocity(-0.8, true), 0.0);
        assert!(piston_breakable("powered_repeater"));
        assert!(piston_breakable("oak_door"));
        assert!(!piston_breakable("observer"));
        assert!(piston_immovable("end_gateway"));
    }
}

// ---------------------------------------------------------------------------
// BH-laneM tests: Horizon direct-logic replacements above.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_m {
    use super::*;

    #[test]
    fn bh_m_direction_helpers_are_horizon() {
        for v in 0..6 {
            assert_eq!(facing_int_from_dir(dir_from_facing_int(v)), v);
            assert_eq!(horizon_direction(v), Direction::ALL[v as usize]);
        }
        assert_eq!(dir_from_facing_int(99), (1, 0, 0));
        assert_eq!(dir_from_facing_int(-1), (1, 0, 0));
        // BH wave15 adapter swap: lane wrappers equal the
        // adapter on the full corrupt-id range, incl.
        // >i32 and i64 extremes (all fold to east = 5),
        // and id<->direction round-trips on 0..=5.
        for v in [i64::MIN, -99, -1, 0, 1, 2, 3, 4, 5, 6,
                  99, i64::from(i32::MAX) + 1, i64::MAX] {
            assert_eq!(horizon_direction(v),
                crate::horizon_adapter::bedrock_facing_direction(v));
            assert_eq!(normalize_facing_int(v),
                if (0..6).contains(&v) { v } else { 5 });
        }
        for (i, dir) in Direction::ALL.into_iter().enumerate() {
            assert_eq!(horizon_direction_id(dir), i as i64);
            assert_eq!(horizon_direction(i as i64), dir);
        }
        // BH wave17 cardinal-name swap: full name table
        // plus every corrupt spelling the old local match
        // folded to east (`None`, upper-case, empty,
        // padded, namespaced, lever-axis spellings) --
        // the strict adapter helper plus the lane east
        // fold must agree on all of them, and
        // `dir_from_cardinal` keeps the Pos values the
        // diode/torch/lever callers read.
        for (name, want, pos) in [
            (Some("down"), Direction::Down, (0, -1, 0)),
            (Some("up"), Direction::Up, (0, 1, 0)),
            (Some("north"), Direction::North, (0, 0, -1)),
            (Some("south"), Direction::South, (0, 0, 1)),
            (Some("west"), Direction::West, (-1, 0, 0)),
            (Some("east"), Direction::East, (1, 0, 0)),
            (Some("East"), Direction::East, (1, 0, 0)),
            (Some("NORTH"), Direction::East, (1, 0, 0)),
            (Some("bogus"), Direction::East, (1, 0, 0)),
            (Some(""), Direction::East, (1, 0, 0)),
            (Some(" north"), Direction::East, (1, 0, 0)),
            (Some("north "), Direction::East, (1, 0, 0)),
            (Some("minecraft:north"), Direction::East, (1, 0, 0)),
            (Some("up_east_west"), Direction::East, (1, 0, 0)),
            (Some("down_north_south"), Direction::East, (1, 0, 0)),
            (None, Direction::East, (1, 0, 0)),
        ] {
            assert_eq!(direction_from_cardinal(name), want,
                       "cardinal {name:?}");
            assert_eq!(dir_from_cardinal(name), pos,
                       "cardinal pos {name:?}");
            assert_eq!(
                direction_from_cardinal(name),
                name.and_then(
                    crate::horizon_adapter::horizon_direction_from_name)
                    .unwrap_or(Direction::East),
                "cardinal adapter {name:?}");
        }
        assert_eq!(opposite((1, 0, 0)), (-1, 0, 0));
        assert_eq!(left((1, 0, 0)), (0, 0, -1));
        assert_eq!(right((1, 0, 0)), (0, 0, 1));
        assert_eq!(lever_attached_offset(Some("north")), (0, 0, 1));
        assert_eq!(lever_attached_offset(Some("up_east_west")),
                   (0, 1, 0));
        assert_eq!(lever_attached_offset(None), (0, -1, 0));
    }

    #[test]
    fn bh_m_pending_priority_is_horizon_diode_order() {
        let mk = |kind, value| Pending {
            due: 10, dim: 0, pos: (0, 0, 0), kind, value, aux: 0,
        };
        let off = mk(PendingKind::DiodeOutput, 0);
        let on = mk(PendingKind::DiodeOutput, 15);
        let torch = mk(PendingKind::TorchToggle, 1);
        assert_eq!(off.priority(), TickPriority::VeryHigh);
        assert_eq!(on.priority(), TickPriority::High);
        // drain_cmp: diode-off before diode-on before torch,
        // whatever the insertion (sub-tick) order.
        assert_eq!(
            off.horizon(9).drain_cmp(on.horizon(0)),
            std::cmp::Ordering::Less
        );
        assert_eq!(
            on.horizon(9).drain_cmp(torch.horizon(0)),
            std::cmp::Ordering::Less
        );
    }

    #[test]
    fn bh_m_comparator_output_horizon_shape() {
        assert_eq!(comparator_output(0, 0, false), 0);
        assert_eq!(comparator_output(10, 11, false), 0);
        assert_eq!(comparator_output(10, 11, true), 0);
        assert_eq!(comparator_output(10, 4, true), 6);
        assert_eq!(comparator_output(10, 4, false), 10);
        assert_eq!(comparator_output(10, 10, false), 10);
    }

    #[test]
    fn bh_m_piston_entity_push_is_horizon() {
        // Entity hanging into the swept slab east of the moved
        // block's destination: pushed the progress delta + offset.
        let amount = piston_entity_push_amount(
            (1, 0, 0), (1, 0, 0), true, 0.0, 0.5,
            (0.9, 0.0, 0.2), (1.5, 1.8, 0.8),
        );
        assert!((amount - 0.51).abs() < 1e-12, "{amount}");
        // Clear of the block: no push. Bad facing: no push.
        assert_eq!(piston_entity_push_amount(
            (1, 0, 0), (1, 0, 0), true, 0.0, 0.5,
            (3.0, 0.0, 0.2), (3.6, 1.8, 0.8)), 0.0);
        assert_eq!(piston_entity_push_amount(
            (1, 0, 0), (1, 1, 0), true, 0.0, 0.5,
            (0.9, 0.0, 0.2), (1.5, 1.8, 0.8)), 0.0);
        assert_eq!(piston_bounce_velocity((1, 0, 0), (0.2, -0.5, 0.3)),
                   (1.0, -0.5, 0.3));
        // Horizon limiter caps cumulative push at 0.51 per tick.
        let mut limiter = PistonEntityLimiter::new();
        assert_eq!(limiter.limit((0.4, 0.0, 0.0), 100).0, 0.4);
        let second = limiter.limit((0.4, 0.0, 0.0), 100).0;
        assert!((second - 0.11).abs() < 1e-12, "{second}");
        assert_eq!(limiter.limit((0.4, 0.0, 0.0), 101).0, 0.4);
    }
}

// ---------------------------------------------------------------------------
// BH-lane8 tests: bridge attachment surface (translation itself is
// tested in block_tick::tests_bh_lane8; driving Horizon needs
// prepared resources, so here only the unattached contract).
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane8 {
    use super::*;
    use crate::block_tick::{bedrock_to_java, java_to_bedrock};
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            self.cells.insert(pos, view.clone());
        }
    }

    #[test]
    fn bh8_unattached_engine_keeps_native_graph() {
        let mut engine = RedstoneEngine::new();
        assert!(!engine.horizon_attached());
        let mut world = W::default();
        // No bridge: signal read is None, native recompute runs.
        assert_eq!(engine.horizon_signals(
            &mut world, 0, (0, 64, 0), Direction::East, 0), None);
        world.set_block(0, (0, 64, 0),
            &BlockView::new("minecraft:lever")
                .with_str("lever_direction", "down_east_west")
                .with_int("open_bit", 1));
        world.set_block(0, (1, 64, 0),
            &BlockView::new("minecraft:redstone_wire"));
        let mut effects = Vec::new();
        engine.on_block_changed(&mut world, 0, (0, 64, 0), 0,
                                &mut effects);
        assert!(engine.wire_power(0, (1, 64, 0)) > 0,
                "native graph still powers the wire");
    }

    #[test]
    fn bh8_bridge_translation_covers_redstone_sources() {
        // Every source/device name the native graph knows must
        // at least name-map to a Java block (identity or table)
        // and round-trip its powered form.
        for (bedrock, java) in [
            ("lever", "lever"),
            ("redstone_block", "redstone_block"),
            ("observer", "observer"),
            ("piston", "piston"),
            ("sticky_piston", "sticky_piston"),
            ("dispenser", "dispenser"),
            ("dropper", "dropper"),
            ("hopper", "hopper"),
            ("tnt", "tnt"),
            ("noteblock", "note_block"),
            ("target", "target"),
            ("sculk_sensor", "sculk_sensor"),
            ("detector_rail", "detector_rail"),
            ("golden_rail", "powered_rail"),
            ("activator_rail", "activator_rail"),
            ("tripwire_hook", "tripwire_hook"),
            ("daylight_detector_inverted", "daylight_detector"),
        ] {
            let _ = java; // documented Java twin (see below)
            let view = BlockView::new(
                &format!("minecraft:{bedrock}"));
            let j = bedrock_to_java(&view);
            assert!(j.name.starts_with("minecraft:"));
            let props: Vec<(&str, &str)> = j.props.iter()
                .map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let back = java_to_bedrock(&j.name, &props);
            assert!(!back.short().is_empty());
        }
        // Target/sculk signal crosses as Java `power`.
        let target = BlockView::new("minecraft:target")
            .with_int("redstone_signal", 12);
        assert_eq!(bedrock_to_java(&target).get("power"),
                   Some("12"));
    }
}

// ---------------------------------------------------------------------------
// BH redstone lane tests: attach readiness + Bedrock diode
// semantics (comparator latest-wins vs repeater pulse
// extension, powered-name seeding, broken-diode pending drop).
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_redstone_lane {
    use super::*;
    use crate::block_tick::HorizonBridge;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn name(&self, pos: Pos) -> String {
            self.block(0, pos).name
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -12..=4 {
                    self.put((x, 63, z),
                             BlockView::new("minecraft:stone"));
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    fn repeater(powered: bool, delay: i64) -> BlockView {
        BlockView::new(if powered {
            "minecraft:powered_repeater"
        } else {
            "minecraft:unpowered_repeater"
        })
        .with_str("minecraft:cardinal_direction", "east")
        .with_int("repeater_delay", delay)
    }
    fn comparator(subtract: bool) -> BlockView {
        BlockView::new("minecraft:unpowered_comparator")
            .with_str("minecraft:cardinal_direction", "east")
            .with_int("output_subtract_bit", subtract as i64)
    }

    #[test]
    fn bh_attach_readiness_without_resources() {
        let mut engine = RedstoneEngine::new();
        assert!(!engine.horizon_attached());
        assert!(!engine.horizon_ready());
        assert!(engine.horizon_bridge().is_none());
        // Detach before attach is a harmless no-op.
        assert!(engine.detach_horizon().is_none());
        // Missing prepared resources: load errs and the
        // coordinator contract is to stay on the native graph.
        let missing = std::env::temp_dir()
            .join("bh-redstone-lane-no-such-resources");
        assert!(HorizonBridge::load(&missing, 0).is_err());
        assert!(!engine.horizon_ready());
    }

    #[test]
    fn bh_bedrock_diode_helpers() {
        // repeater_delay 0..=3 -> 2/4/6/8 game ticks, clamped.
        assert_eq!(repeater_delay_game_ticks(0), 2);
        assert_eq!(repeater_delay_game_ticks(1), 4);
        assert_eq!(repeater_delay_game_ticks(2), 6);
        assert_eq!(repeater_delay_game_ticks(3), 8);
        assert_eq!(repeater_delay_game_ticks(99), 8);
        assert_eq!(repeater_delay_game_ticks(-1), 2);
        assert_eq!(repeater_delay_setting(&repeater(false, 2)), 2);
        assert_eq!(COMPARATOR_DELAY_GAME_TICKS, 2);
        // East-facing diode: input west, sides north/south.
        let view = repeater(false, 0);
        assert_eq!(diode_output_dir(&view), (1, 0, 0));
        assert_eq!(diode_input_dir(&view), (-1, 0, 0));
        let sides = diode_side_dirs(&view);
        assert!(sides.contains(&(0, 0, -1)));
        assert!(sides.contains(&(0, 0, 1)));
        assert!(comparator_subtract(&comparator(true)));
        assert!(!comparator_subtract(&comparator(false)));
        // Powered-name seeding values.
        assert_eq!(diode_initial_output(&repeater(true, 0)), 15);
        assert_eq!(diode_initial_output(&repeater(false, 0)), 0);
        assert_eq!(diode_initial_output(&comparator(false)), 0);
        assert_eq!(diode_initial_output(
            &BlockView::new("minecraft:powered_comparator")), 15);
        // Name wins over `output_lit_bit` in both mismatched
        // directions (and for the plain comparator name):
        // the bit is the front torch, never a seeding input.
        assert_eq!(diode_initial_output(
            &BlockView::new("minecraft:unpowered_comparator")
                .with_int("output_lit_bit", 1)), 0);
        assert_eq!(diode_initial_output(
            &BlockView::new("minecraft:powered_comparator")
                .with_int("output_lit_bit", 0)), 15);
        assert_eq!(diode_initial_output(
            &BlockView::new("minecraft:comparator")
                .with_int("output_lit_bit", 1)), 0);
        // Live-only source classification (no Bedrock power
        // state): target/sculk yes, ordinary sources no.
        assert!(source_power_is_live_only("target"));
        assert!(source_power_is_live_only("sculk_sensor"));
        assert!(source_power_is_live_only(
            "calibrated_sculk_sensor"));
        assert!(!source_power_is_live_only("lever"));
        assert!(!source_power_is_live_only("detector_rail"));
    }

    #[test]
    fn bh_powered_repeater_seeds_wire_on_first_recompute() {
        // Structure-placed powered repeater, engine never
        // ticked it: its output wire must read 15 immediately,
        // not 0 with no correction ever scheduled.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), repeater(true, 0));
        w.put((2, 64, 0), BlockView::new("minecraft:redstone_wire"));
        w.put((3, 64, 0), BlockView::new("minecraft:redstone_lamp"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        assert_eq!(w.name((3, 64, 0)), "minecraft:lit_redstone_lamp");
    }

    #[test]
    fn bh_repeater_extends_short_pulse() {
        // Input pulse (2 ticks) shorter than the delay setting
        // 3 (8 ticks): output still turns on at t=8 and only
        // turns off one delay later.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), repeater(false, 3));
        w.put((2, 64, 0), BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 2, &mut fx);
        rs.tick(&mut w, 8, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((1, 64, 0)), "minecraft:powered_repeater");
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        rs.tick(&mut w, 16, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:unpowered_repeater");
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
    }

    #[test]
    fn bh_comparator_pending_output_is_latest_wins() {
        // Subtract comparator, main 15 from the lever. Side
        // chain (redstone block 8 north, wire between) puts 9
        // on the side cell: desired 6, scheduled for t=2.
        // Removing the side source at t=1 must rewrite that
        // pending output to 15 at the SAME due tick, not fire
        // the stale 6 first.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), comparator(true));
        w.put((2, 64, 0), BlockView::new("minecraft:redstone_wire"));
        for z in -7..=-1 {
            w.put((1, 64, z),
                  BlockView::new("minecraft:redstone_wire"));
        }
        w.put((1, 64, -8),
              BlockView::new("minecraft:redstone_block"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        w.set_block(0, (1, 64, -8), &BlockView::air());
        rs.on_block_changed(&mut w, 0, (1, 64, -8), 1, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:powered_comparator");
        assert!(w.block(0, (1, 64, 0))
            .boolean("output_lit_bit", false));
    }

    #[test]
    fn bh_comparator_pending_cancels_when_input_drops_back() {
        // Desired 15 scheduled at t=0; lever off at t=1 makes
        // desired == current (0), so nothing may fire at t=2.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), comparator(false));
        w.put((2, 64, 0), BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:unpowered_comparator");
    }

    #[test]
    fn bh_pending_diode_output_dropped_when_block_replaced() {
        // Repeater output pending, block replaced by stone
        // before it fires: the stone must not be renamed to a
        // powered repeater and the cell output is forgotten.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), repeater(false, 0));
        w.put((2, 64, 0), BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        w.put((1, 64, 0), BlockView::new("minecraft:stone"));
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((1, 64, 0)), "minecraft:stone");
        assert!(!rs.diode_out.contains_key(&(0, (1, 64, 0))));
    }

    #[test]
    fn bh_comparator_name_wins_over_output_lit_bit_seeding() {
        // Structure-placed powered comparator whose front
        // torch bit lags at 0: the name seeds the wire.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0),
              BlockView::new("minecraft:powered_comparator")
                  .with_str("minecraft:cardinal_direction", "east")
                  .with_int("output_lit_bit", 0));
        w.put((2, 64, 0), BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);

        // Unpowered comparator with a stale lit bit and no
        // input: the bit must not seed power.
        let mut w = W::default();
        w.floor();
        w.put((1, 64, 0),
              BlockView::new("minecraft:unpowered_comparator")
                  .with_str("minecraft:cardinal_direction", "east")
                  .with_int("output_lit_bit", 1));
        w.put((2, 64, 0), BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:unpowered_comparator");
    }

    #[test]
    fn bh_target_sculk_power_is_live_only_not_a_state() {
        // Target: no Bedrock states, so a stale invented
        // `redstone_signal` is stripped and never read as
        // power; the in-memory source signal carries the
        // pulse and its expiry.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), BlockView::new("minecraft:target")
            .with_int("redstone_signal", 15));
        w.put((1, 64, 0), BlockView::new("minecraft:stone"));
        w.put((2, 64, 0), BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (0, 64, 0), 0, 0, 0, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), -1);
        rs.set_source(&mut w, 0, (0, 64, 0), 10, 8, 0, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 10);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), -1);
        rs.tick(&mut w, 8, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), -1);

        // Sculk: `sculk_sensor_phase` is real but is not a
        // strength -- it survives untouched while the power
        // rides the in-memory signal only.
        let mut w = W::default();
        w.floor();
        w.put((0, 65, 0), BlockView::new("minecraft:sculk_sensor")
            .with_int("sculk_sensor_phase", 1)
            .with_int("redstone_signal", 15));
        w.put((0, 64, 0), BlockView::new("minecraft:stone"));
        w.put((1, 64, 0), BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        rs.set_source(&mut w, 0, (0, 65, 0), 7, 30, 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 7);
        let sensor = w.block(0, (0, 65, 0));
        assert_eq!(sensor.int("sculk_sensor_phase", -1), 1);
        assert_eq!(sensor.int("redstone_signal", -1), -1);
        rs.tick(&mut w, 30, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        assert_eq!(w.block(0, (0, 65, 0))
            .int("redstone_signal", -1), -1);
    }

    #[test]
    fn bh_wave23_target_rehit_inside_pulse_is_ignored() {
        // Horizon `target_projectile_hit`: while the
        // reset tick is scheduled, a re-hit changes
        // neither strength nor reset tick. First hit
        // 10 for 8 ticks at t=0; a stronger arrow hit
        // (15, 20 ticks) at t=4 and a weaker hit at
        // t=6 must both be swallowed -- wire stays 10
        // and still dies at t=8, not t=24/t=14.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), BlockView::new("minecraft:target"));
        w.put((1, 64, 0), BlockView::new("minecraft:stone"));
        w.put((2, 64, 0), BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (0, 64, 0), 10, 8, 0, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 10);
        rs.set_source(&mut w, 0, (0, 64, 0), 15, 20, 4, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 10);
        rs.set_source(&mut w, 0, (0, 64, 0), 3, 8, 6, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 10);
        rs.tick(&mut w, 7, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 10);
        rs.tick(&mut w, 8, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        // After expiry a fresh hit applies normally.
        rs.set_source(&mut w, 0, (0, 64, 0), 15, 20, 9, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        rs.tick(&mut w, 29, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        // An explicit clear inside a pulse still applies.
        rs.set_source(&mut w, 0, (0, 64, 0), 12, 8, 30, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 12);
        rs.set_source(&mut w, 0, (0, 64, 0), 0, 0, 32, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
    }
}

// ---------------------------------------------------------------------------
// BH piston/diode lane tests: adhesion branching + sticky
// chain, Bedrock piston table, extended-head re-sync,
// comparator-only analog readings, through-conductor rules,
// repeater turn-off cancellation, pending diode-kind drop.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_piston_diode_lane {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
        analog: Map<Pos, i32>,
    }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn name(&self, pos: Pos) -> String {
            self.block(0, pos).name
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
        fn comparator_input(&self, _dim: i32, pos: Pos)
            -> Option<i32>
        {
            self.analog.get(&pos).copied()
        }
    }

    fn repeater(delay: i64) -> BlockView {
        BlockView::new("minecraft:unpowered_repeater")
            .with_str("minecraft:cardinal_direction", "east")
            .with_int("repeater_delay", delay)
    }
    fn comparator() -> BlockView {
        BlockView::new("minecraft:unpowered_comparator")
            .with_str("minecraft:cardinal_direction", "east")
            .with_int("output_subtract_bit", 0)
    }
    fn piston(sticky: bool) -> BlockView {
        BlockView::new(if sticky {
            "minecraft:sticky_piston"
        } else {
            "minecraft:piston"
        })
        .with_int("facing_direction", 5)
    }

    #[test]
    fn bh_repeater_turn_off_cancelled_when_input_returns() {
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), repeater(0));
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:powered_repeater");
        // Input drops (turn-off due t=12), returns at t=11:
        // output must stay on, no flicker.
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        w.put((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 11, &mut fx);
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:powered_repeater");
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        rs.tick(&mut w, 20, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);

        // BH wave6, the other half: input falls, returns,
        // and falls AGAIN before the scheduled turn-off
        // fires. Horizon keeps the original tick, so the
        // output turns off at the first fall + delay --
        // not a full delay after the second fall (the old
        // cancel-on-return pushed it to t=20 here).
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), repeater(3)); // 8 game ticks
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 8, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:powered_repeater");
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        w.put((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 11, &mut fx);
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 12, &mut fx);
        rs.tick(&mut w, 17, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:powered_repeater");
        rs.tick(&mut w, 18, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:unpowered_repeater");
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
    }

    #[test]
    fn bh_analog_readings_are_comparator_only() {
        // Cake (14) behind a repeater: no signal. Behind a
        // comparator: 14.
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:cake");
        w.put((1, 64, 0), repeater(0));
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        w.put((1, 64, 0), comparator());
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 10, &mut fx);
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 14);

        // Full container (coordinator analog 15) behind a
        // repeater: no signal; comparator reads it.
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:chest");
        w.analog.insert((0, 64, 0), 15);
        w.put((1, 64, 0), repeater(0));
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        w.put((1, 64, 0), comparator());
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 10, &mut fx);
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);

        // Lit copper bulb behind a repeater: no signal.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), BlockView::new("minecraft:copper_bulb")
            .with_int("lit", 1).with_int("powered_bit", 1));
        w.put((1, 64, 0), repeater(0));
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
    }

    #[test]
    fn bh_comparator_through_conductor_rules() {
        // Cake through one stone: 14.
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:cake");
        w.putn((1, 64, 0), "minecraft:stone");
        w.put((2, 64, 0), comparator());
        w.putn((3, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (3, 64, 0)), 14);

        // Full-strength input at the conductor is not
        // overwritten by the analog reading behind it.
        w.putn((1, 64, -1), "minecraft:redstone_block");
        rs.on_block_changed(&mut w, 0, (1, 64, -1), 10, &mut fx);
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (3, 64, 0)), 15);

        // Wire power behind a sideways repeater does not
        // leak through it into the comparator.
        let mut w = W::default();
        w.floor();
        w.putn((-1, 64, 0), "minecraft:redstone_block");
        w.putn((0, 64, 0), "minecraft:redstone_wire");
        w.put((1, 64, 0),
              BlockView::new("minecraft:unpowered_repeater")
                  .with_str("minecraft:cardinal_direction",
                            "north")
                  .with_int("repeater_delay", 0));
        w.put((2, 64, 0), comparator());
        w.putn((3, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        rs.on_block_changed(&mut w, 0, (-1, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 4, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (3, 64, 0)), 0);
    }

    #[test]
    fn bh_pending_output_dropped_on_diode_kind_swap() {
        // Repeater pending, swapped for a comparator: the
        // repeater's due tick must not fire the comparator;
        // the comparator schedules its own output.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), repeater(0));
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        w.put((1, 64, 0), comparator());
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 1, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        rs.tick(&mut w, 3, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:powered_comparator");
    }

    #[test]
    fn bh_piston_adhesion_below_behind_and_immovable() {
        let mut fx = Vec::new();
        // Below: dirt under the slime block comes along.
        let mut w = W::default();
        w.put((0, 64, 0), piston(false));
        w.putn((1, 64, 0), "minecraft:slime_block");
        w.putn((1, 63, 0), "minecraft:dirt");
        let mut rs = RedstoneEngine::new();
        let view = w.block(0, (0, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (0, 64, 0), &view,
                              true, &mut fx));
        assert_eq!(w.name((2, 64, 0)), "minecraft:slime_block");
        assert_eq!(w.name((2, 63, 0)), "minecraft:dirt");
        assert_eq!(w.name((1, 63, 0)), "minecraft:air");

        // Behind: dirt west of a branch slime block (sticky
        // chain) comes along east.
        let mut w = W::default();
        w.put((0, 64, 0), piston(false));
        w.putn((1, 64, 0), "minecraft:slime_block");
        w.putn((1, 64, -1), "minecraft:slime_block");
        w.putn((0, 64, -1), "minecraft:dirt");
        let mut rs = RedstoneEngine::new();
        let view = w.block(0, (0, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (0, 64, 0), &view,
                              true, &mut fx));
        assert_eq!(w.name((2, 64, -1)), "minecraft:slime_block");
        assert_eq!(w.name((1, 64, -1)), "minecraft:dirt");

        // Immovable neighbours do not stick and do not jam.
        let mut w = W::default();
        w.put((0, 64, 0), piston(false));
        w.putn((1, 64, 0), "minecraft:slime_block");
        w.putn((1, 64, -1), "minecraft:obsidian");
        w.putn((1, 63, 0), "minecraft:obsidian");
        w.putn((1, 64, 1), "minecraft:beacon");
        let mut rs = RedstoneEngine::new();
        let view = w.block(0, (0, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (0, 64, 0), &view,
                              true, &mut fx));
        assert_eq!(w.name((2, 64, 0)), "minecraft:slime_block");
        assert_eq!(w.name((1, 64, -1)), "minecraft:obsidian");
        assert_eq!(w.name((1, 64, 1)), "minecraft:beacon");

        // Movable floor: slime drags the floor block below,
        // whose destination chain jams past the 12 limit.
        let mut w = W::default();
        w.put((0, 64, 0), piston(false));
        w.putn((1, 64, 0), "minecraft:slime_block");
        for x in -2..=20 {
            w.putn((x, 63, 0), "minecraft:stone");
        }
        let mut rs = RedstoneEngine::new();
        let view = w.block(0, (0, 64, 0));
        assert!(!rs.piston_set(&mut w, 0, (0, 64, 0), &view,
                               true, &mut fx));
        assert_eq!(w.name((1, 64, 0)), "minecraft:slime_block");

        // Movable branch block whose destination is
        // immovable jams the whole piston.
        let mut w = W::default();
        w.put((0, 64, 0), piston(false));
        w.putn((1, 64, 0), "minecraft:slime_block");
        w.putn((1, 64, -1), "minecraft:dirt");
        w.putn((2, 64, -1), "minecraft:obsidian");
        let mut rs = RedstoneEngine::new();
        let view = w.block(0, (0, 64, 0));
        assert!(!rs.piston_set(&mut w, 0, (0, 64, 0), &view,
                               true, &mut fx));
    }

    #[test]
    fn bh_piston_bedrock_table() {
        for immovable in ["beacon", "grindstone", "jukebox",
                          "sculk_sensor",
                          "calibrated_sculk_sensor",
                          "sculk_catalyst", "sculk_shrieker",
                          "trial_spawner", "vault", "obsidian"] {
            assert!(piston_immovable(immovable), "{immovable}");
        }
        // Bedrock-pushable block-entity blocks.
        for pushable in ["crafter", "daylight_detector",
                         "daylight_detector_inverted", "chest",
                         "hopper", "lectern", "beehive"] {
            assert!(!piston_immovable(pushable), "{pushable}");
            assert!(!piston_breakable(pushable), "{pushable}");
        }
        for breakable in ["red_shulker_box", "oak_leaves",
                          "cake", "campfire", "wheat", "bed",
                          "amethyst_cluster", "chorus_plant"] {
            assert!(piston_breakable(breakable), "{breakable}");
            assert!(!piston_immovable(breakable), "{breakable}");
        }
        assert!(!piston_breakable("candle"));
        assert!(!piston_breakable("white_candle"));

        let mut fx = Vec::new();
        // Crafter + daylight detector actually move.
        let mut w = W::default();
        w.put((0, 64, 0), piston(false));
        w.putn((1, 64, 0), "minecraft:crafter");
        w.putn((2, 64, 0), "minecraft:daylight_detector");
        let mut rs = RedstoneEngine::new();
        let view = w.block(0, (0, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (0, 64, 0), &view,
                              true, &mut fx));
        assert_eq!(w.name((2, 64, 0)), "minecraft:crafter");
        assert_eq!(w.name((3, 64, 0)),
                   "minecraft:daylight_detector");

        // Shulker box breaks (does not move, does not jam).
        let mut w = W::default();
        w.put((0, 64, 0), piston(false));
        w.putn((1, 64, 0), "minecraft:red_shulker_box");
        let mut rs = RedstoneEngine::new();
        let view = w.block(0, (0, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (0, 64, 0), &view,
                              true, &mut fx));
        assert_eq!(w.name((2, 64, 0)), "minecraft:air");

        // Replaceable-but-breakable destination drops.
        let mut w = W::default();
        w.put((0, 64, 0), piston(false));
        w.putn((1, 64, 0), "minecraft:stone");
        w.putn((2, 64, 0), "minecraft:snow_layer");
        let mut rs = RedstoneEngine::new();
        let view = w.block(0, (0, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (0, 64, 0), &view,
                              true, &mut fx));
        assert_eq!(w.name((2, 64, 0)), "minecraft:stone");
        assert!(fx.iter().any(|f| matches!(f,
            Effect::Drop { item, .. }
                if item.as_str() == "minecraft:snowball")));

        // Light block (replaceable AND immovable) jams.
        let mut w = W::default();
        w.put((0, 64, 0), piston(false));
        w.putn((1, 64, 0), "minecraft:stone");
        w.putn((2, 64, 0), "minecraft:light_block");
        let mut rs = RedstoneEngine::new();
        let view = w.block(0, (0, 64, 0));
        assert!(!rs.piston_set(&mut w, 0, (0, 64, 0), &view,
                               true, &mut fx));
    }

    #[test]
    fn bh_extended_piston_resyncs_from_head() {
        // Fresh engine (chunk reload): extended sticky
        // piston, lever off -> retracts and pulls the stone.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(false));
        w.put((1, 64, 0), piston(true));
        w.put((2, 64, 0),
              BlockView::new(
                  "minecraft:sticky_piston_arm_collision")
                  .with_int("facing_direction", 5));
        w.putn((3, 64, 0), "minecraft:stone");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        // Still extended inside the delay window.
        assert!(rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(w.name((3, 64, 0)), "minecraft:stone");
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(w.name((2, 64, 0)), "minecraft:stone");
        assert_eq!(w.name((3, 64, 0)), "minecraft:air");

        // Same, lever on: stays extended, stone unmoved;
        // lever off then retracts normally.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), piston(true));
        w.put((2, 64, 0),
              BlockView::new(
                  "minecraft:sticky_piston_arm_collision")
                  .with_int("facing_direction", 5));
        w.putn((3, 64, 0), "minecraft:stone");
        let mut rs = RedstoneEngine::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(w.name((3, 64, 0)), "minecraft:stone");
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert_eq!(w.name((3, 64, 0)), "minecraft:stone");
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((2, 64, 0)), "minecraft:stone");
    }
}

// BH piston-delay lane tests: pure 2-tick scheduling only
// (no world, no engine) -- due boundary, dedup, short
// pulse, ordering, forget/clear, clock edges.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_piston_delay_lane {
    use super::*;

    #[test]
    fn bh_piston_move_due_exactly_two_ticks_later() {
        assert_eq!(PISTON_DELAY_GAME_TICKS, 2);
        assert_eq!(piston_due_tick(10), 12);
        let mut s = PistonDelayScheduler::new();
        let out = s.request(0, (1, 64, 0), false, 5, true, false, 10);
        assert!(out.is_scheduled());
        let mv = out.queued().unwrap();
        assert_eq!((mv.dim, mv.pos, mv.extend, mv.sticky, mv.due),
                   (0, (1, 64, 0), true, false, 12));
        assert_eq!(s.len(), 1);
        assert_eq!(s.next_due(), Some(12));
        // Not same tick, not one tick later; fires at +2.
        assert!(s.drain_due(10).is_empty());
        assert!(s.drain_due(11).is_empty());
        assert_eq!(s.drain_due(12), vec![mv]);
        assert!(s.is_empty());
        assert_eq!(s.next_due(), None);
        // Draining again is harmless.
        assert!(s.drain_due(99).is_empty());
    }

    #[test]
    fn bh_piston_retraction_is_delayed_the_same() {
        let mut s = PistonDelayScheduler::new();
        // Extended and now unpowered: retract due +2.
        let out = s.request(0, (0, 64, 0), true, 5, false, true, 7);
        let mv = out.queued().unwrap();
        assert!(!mv.extend && mv.sticky && mv.due == 9);
        assert!(s.drain_due(8).is_empty());
        assert_eq!(s.drain_due(9), vec![mv]);
    }

    #[test]
    fn bh_piston_no_change_and_duplicate_never_postpones() {
        let mut s = PistonDelayScheduler::new();
        // Already retracted, asked to retract: nothing queued.
        assert_eq!(s.request(0, (0, 64, 0), false, 5, false, false, 0),
                   PistonScheduleOutcome::NoChange);
        // Already extended, asked to extend: nothing queued.
        assert_eq!(s.request(0, (0, 64, 0), false, 5, true, true, 0),
                   PistonScheduleOutcome::NoChange);
        assert!(s.is_empty());
        // Level-driven repeats (every recompute while powered)
        // coalesce onto the first due tick.
        let first = s.request(0, (0, 64, 0), false, 5, true, false, 10)
            .queued().unwrap();
        for now in [10, 11, 11] {
            let out = s.request(0, (0, 64, 0), false, 5, true,
                                false, now);
            assert_eq!(out,
                       PistonScheduleOutcome::AlreadyQueued(first));
            assert!(!out.is_scheduled());
        }
        assert_eq!(s.len(), 1);
        assert_eq!(s.drain_due(12), vec![first]);
    }

    #[test]
    fn bh_piston_short_pulse_extends_then_retracts() {
        // Bedrock sticky short pulse pulls the block back:
        // the reversal queues behind the extension instead
        // of cancelling it.
        let mut s = PistonDelayScheduler::new();
        let ext = s.request(0, (1, 64, 0), true, 5, true, false, 0)
            .queued().unwrap();
        let ret = s.request(0, (1, 64, 0), true, 5, false, false, 1)
            .queued().unwrap();
        assert_eq!((ext.due, ret.due), (2, 3));
        assert_eq!(s.pending(0, (1, 64, 0)), vec![ext, ret]);
        assert_eq!(s.drain_due(2), vec![ext]);
        // Re-asking for the queued retraction coalesces.
        assert_eq!(s.request(0, (1, 64, 0), true, 5, false, true, 2),
                   PistonScheduleOutcome::AlreadyQueued(ret));
        assert_eq!(s.drain_due(3), vec![ret]);
        // A later pulse is a fresh pair, not a stale queue.
        let ext2 = s.request(0, (1, 64, 0), true, 5, true, false, 10)
            .queued().unwrap();
        assert_eq!(ext2.due, 12);
        assert!(ext2.seq > ret.seq);
    }

    #[test]
    fn bh_piston_ordering_across_pistons_and_dimensions() {
        let mut s = PistonDelayScheduler::new();
        // Same pos, different dimension: independent pistons.
        let a = s.request(0, (0, 64, 0), false, 5, true, false, 5)
            .queued().unwrap();
        let b = s.request(1, (0, 64, 0), false, 5, true, false, 5)
            .queued().unwrap();
        let c = s.request(0, (9, 64, 0), true, 5, true, false, 4)
            .queued().unwrap();
        assert_eq!(s.len(), 3);
        assert_eq!(s.next_due(), Some(6));
        // (due, seq): c due 6 first, then a before b at due 7
        // in queueing order, even drained in one late call.
        assert_eq!(s.drain_due(100), vec![c, a, b]);
    }

    #[test]
    fn bh_piston_forget_and_clear_drop_only_their_moves() {
        let mut s = PistonDelayScheduler::new();
        s.request(0, (0, 64, 0), true, 5, true, false, 0);
        s.request(0, (0, 64, 0), true, 5, false, false, 1);
        let keep = s.request(0, (5, 64, 0), false, 5, true, false, 0)
            .queued().unwrap();
        // Broken/replaced piston: both its moves go.
        assert_eq!(s.forget(0, (0, 64, 0)), 2);
        assert_eq!(s.forget(0, (0, 64, 0)), 0);
        assert_eq!(s.pending(0, (0, 64, 0)), Vec::new());
        assert_eq!(s.drain_due(2), vec![keep]);
        // Clear (attach/detach) empties but seq keeps rising.
        let before = s.request(0, (0, 64, 0), false, 5, true,
                               false, 10).queued().unwrap();
        s.clear();
        assert!(s.is_empty() && s.next_due().is_none());
        let after = s.request(0, (0, 64, 0), false, 5, true,
                              false, 10).queued().unwrap();
        assert!(after.seq > before.seq);
    }

    #[test]
    fn bh_piston_backwards_clock_keeps_per_piston_fifo() {
        let mut s = PistonDelayScheduler::new();
        let ext = s.request(0, (0, 64, 0), false, 5, true, false, 100)
            .queued().unwrap();
        // Clock jumps backwards before the retraction edge:
        // its due clamps up to the extension's, never before.
        let ret = s.request(0, (0, 64, 0), false, 5, false, false, 0)
            .queued().unwrap();
        assert_eq!((ext.due, ret.due), (102, 102));
        // A second reversal under the same backwards
        // clock also clamps to 102; `pending` must
        // report queue order, which is firing order
        // here (equal dues, rising seq) -- the
        // invariant that lets it skip re-sorting.
        let ext2 = s.request(0, (0, 64, 0), false, 5, true, false, 0)
            .queued().unwrap();
        assert_eq!(ext2.due, 102);
        assert_eq!(s.pending(0, (0, 64, 0)),
                   vec![ext, ret, ext2]);
        assert!(s.drain_due(101).is_empty());
        assert_eq!(s.drain_due(102), vec![ext, ret, ext2]);
    }

    #[test]
    fn bh_piston_due_saturates_and_blocked_retry_requeues() {
        assert_eq!(piston_due_tick(u64::MAX), u64::MAX);
        assert_eq!(piston_due_tick(u64::MAX - 1), u64::MAX);
        let mut s = PistonDelayScheduler::new();
        let mv = s.request(0, (0, 64, 0), false, 5, true, false,
                           u64::MAX - 1).queued().unwrap();
        assert_eq!(mv.due, u64::MAX);
        assert!(s.drain_due(u64::MAX - 1).is_empty());
        assert_eq!(s.drain_due(u64::MAX), vec![mv]);

        // Blocked extension fired and failed (piston_set
        // false) while still powered: re-requesting queues a
        // fresh 2-tick retry instead of reading as duplicate.
        let mut s = PistonDelayScheduler::new();
        let first = s.request(0, (0, 64, 0), false, 5, true, false, 0)
            .queued().unwrap();
        assert_eq!(s.drain_due(2), vec![first]);
        let retry = s.request(0, (0, 64, 0), false, 5, true, false, 2);
        assert!(retry.is_scheduled());
        assert_eq!(retry.queued().unwrap().due, 4);
    }

    #[test]
    fn bh_piston_sticky_tag_rides_the_move() {
        // The firing side compares this tag against the
        // block now at the cell and drops a mismatch
        // (sticky replaced by plain or vice versa).
        let mut s = PistonDelayScheduler::new();
        let sticky = s.request(0, (0, 64, 0), true, 5, true,
                               false, 0).queued().unwrap();
        let plain = s.request(0, (1, 64, 0), false, 5, true,
                              false, 0).queued().unwrap();
        assert!(sticky.sticky && !plain.sticky);
        assert_eq!(s.drain_due(2), vec![sticky, plain]);
    }
}

// BH piston-delay LIVE lane tests: engine-level wiring
// (PISTON_DELAY.md SS6) -- +2 fire, short pulse, blocked
// retry, break/replace, redundant retract, chain,
// repeater->piston total delay, clear-on-attach funnel,
// Horizon diode drain priorities.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_piston_delay_live {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn name(&self, pos: Pos) -> String {
            self.block(0, pos).name
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }
    fn piston(sticky: bool) -> BlockView {
        BlockView::new(if sticky {
            "minecraft:sticky_piston"
        } else {
            "minecraft:piston"
        })
        .with_int("facing_direction", 5)
    }
    fn sounds(fx: &[Effect], name: &str) -> usize {
        fx.iter().filter(|f| matches!(f,
            Effect::Sound { name: n, .. } if *n == name)).count()
    }
    fn rig(sticky: bool) -> (W, RedstoneEngine) {
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(false));
        w.put((1, 64, 0), piston(sticky));
        (w, RedstoneEngine::new())
    }

    #[test]
    fn bh_live_piston_fires_exactly_at_plus_two() {
        let (mut w, mut rs) = rig(false);
        let mut fx = Vec::new();
        w.put((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert_eq!(rs.piston_pending_moves(0, (1, 64, 0)).len(), 1);
        assert_eq!(sounds(&fx, "tile.piston.out"), 0);
        rs.tick(&mut w, 11, &TickCtx::default(), &mut fx);
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert!(rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(sounds(&fx, "tile.piston.out"), 1);
        // Steady power never re-queues / re-fires.
        rs.tick(&mut w, 20, &TickCtx::default(), &mut fx);
        assert_eq!(sounds(&fx, "tile.piston.out"), 1);
        assert!(rs.piston_pending_moves(0, (1, 64, 0)).is_empty());
    }

    #[test]
    fn bh_live_sticky_short_pulse_pulls_back() {
        // SS4.2 regression: reversal inside the window must
        // queue behind the extension, not be swallowed.
        let (mut w, mut rs) = rig(true);
        w.putn((2, 64, 0), "minecraft:stone");
        let mut fx = Vec::new();
        w.put((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1, &mut fx);
        assert_eq!(rs.piston_pending_moves(0, (1, 64, 0)).len(), 2);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert!(rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(w.name((3, 64, 0)), "minecraft:stone");
        rs.tick(&mut w, 3, &TickCtx::default(), &mut fx);
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(w.name((2, 64, 0)), "minecraft:stone");
        assert_eq!(sounds(&fx, "tile.piston.out"), 1);
        assert_eq!(sounds(&fx, "tile.piston.in"), 1);
    }

    #[test]
    fn bh_live_blocked_piston_retries_without_notify() {
        let (mut w, mut rs) = rig(false);
        w.putn((2, 64, 0), "minecraft:obsidian");
        let mut fx = Vec::new();
        w.put((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
        // Obstruction clears silently; retry due t=4 fires.
        w.set_block(0, (2, 64, 0), &BlockView::air());
        rs.tick(&mut w, 3, &TickCtx::default(), &mut fx);
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
        rs.tick(&mut w, 4, &TickCtx::default(), &mut fx);
        assert!(rs.is_piston_extended(0, (1, 64, 0)));
    }

    #[test]
    fn bh_live_broken_or_replaced_piston_never_fires() {
        // Broken during the window: forget drops the queue.
        let (mut w, mut rs) = rig(true);
        let mut fx = Vec::new();
        w.put((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        w.set_block(0, (1, 64, 0), &BlockView::air());
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 1, &mut fx);
        assert!(rs.piston_pending_moves(0, (1, 64, 0)).is_empty());
        rs.tick(&mut w, 5, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((2, 64, 0)), "minecraft:air");
        assert_eq!(sounds(&fx, "tile.piston.out"), 0);
        // Sticky replaced by plain WITH notify (BH
        // wave6 identity rule, same as the facing tag):
        // the OLD sticky move never fires -- not at its
        // t=2 due tick, not as a sticky arm -- and the
        // plain replacement, still lever-powered,
        // schedules fresh from the replacement tick.
        // (Pre-wave6 this asserted the replacement
        // never moved at all: the coalesced old move
        // died on the fire guard and nothing re-queued
        // it, contradicting the facing-replacement and
        // wave6 sticky-swap tests.)
        let (mut w, mut rs) = rig(true);
        let mut fx = Vec::new();
        w.put((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        w.put((1, 64, 0), piston(false));
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 1, &mut fx);
        let pending = rs.piston_pending_moves(0, (1, 64, 0));
        assert_eq!(pending.len(), 1);
        assert!(!pending[0].sticky && pending[0].extend);
        assert_eq!(pending[0].due, 3);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(w.name((2, 64, 0)), "minecraft:air");
        assert_eq!(sounds(&fx, "tile.piston.out"), 0);
        rs.tick(&mut w, 3, &TickCtx::default(), &mut fx);
        assert!(rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(w.name((2, 64, 0)),
                   "minecraft:piston_arm_collision");
        assert_eq!(sounds(&fx, "tile.piston.out"), 1);
        // Sticky replaced by plain WITHOUT a notify
        // (silent chunk edit): the fire guard's sticky
        // tag drops the old move and nothing re-queues
        // it -- the replacement never fires.
        let (mut w, mut rs) = rig(true);
        let mut fx = Vec::new();
        w.put((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        w.put((1, 64, 0), piston(false));
        rs.tick(&mut w, 5, &TickCtx::default(), &mut fx);
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(w.name((2, 64, 0)), "minecraft:air");
        assert_eq!(sounds(&fx, "tile.piston.out"), 0);
    }

    #[test]
    fn bh_live_redundant_retraction_is_silent() {
        let (mut w, mut rs) = rig(true);
        w.put((2, 64, 0), BlockView::new(
            "minecraft:sticky_piston_arm_collision")
            .with_int("facing_direction", 5));
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        // Head broken manually before the retract fires.
        w.set_block(0, (2, 64, 0), &BlockView::air());
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(sounds(&fx, "tile.piston.in"), 0);
    }

    #[test]
    fn bh_live_piston_chain_steps_two_ticks_each() {
        // A pushes a redstone block behind B: B extends 2
        // ticks after A's move, not the same tick.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), piston(false));
        w.putn((2, 64, 0), "minecraft:redstone_block");
        w.put((4, 64, 0), piston(false));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert!(rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(w.name((3, 64, 0)),
                   "minecraft:redstone_block");
        assert!(!rs.is_piston_extended(0, (4, 64, 0)));
        rs.tick(&mut w, 3, &TickCtx::default(), &mut fx);
        assert!(!rs.is_piston_extended(0, (4, 64, 0)));
        rs.tick(&mut w, 4, &TickCtx::default(), &mut fx);
        assert!(rs.is_piston_extended(0, (4, 64, 0)));
    }

    #[test]
    fn bh_live_repeater_then_piston_total_delay() {
        // Repeater delay 0 = 2 game ticks, then piston +2.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0),
              BlockView::new("minecraft:unpowered_repeater")
                  .with_str("minecraft:cardinal_direction", "east")
                  .with_int("repeater_delay", 0));
        w.put((2, 64, 0), piston(false));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:powered_repeater");
        assert!(!rs.is_piston_extended(0, (2, 64, 0)));
        rs.tick(&mut w, 4, &TickCtx::default(), &mut fx);
        assert!(rs.is_piston_extended(0, (2, 64, 0)));
    }

    #[test]
    fn bh_live_clear_native_state_drops_queue() {
        // Attach/detach funnel: no stale fire afterwards.
        let (mut w, mut rs) = rig(false);
        let mut fx = Vec::new();
        w.put((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.clear_native_signal_state();
        assert!(rs.piston_pending_moves(0, (1, 64, 0)).is_empty());
        rs.tick(&mut w, 5, &TickCtx::default(), &mut fx);
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(sounds(&fx, "tile.piston.out"), 0);
    }

    #[test]
    fn bh_diode_drain_priorities_are_horizon() {
        let mk = |value: i32, aux: i32| Pending {
            due: 0, dim: 0, pos: (0, 64, 0),
            kind: PendingKind::DiodeOutput, value, aux,
        };
        // Horizon diode_check_tick_on_neighbor: comparator
        // Normal, repeater off VeryHigh, repeater on High.
        assert_eq!(mk(15, 2).priority(), TickPriority::Normal);
        assert_eq!(mk(0, 2).priority(), TickPriority::Normal);
        assert_eq!(mk(0, 1).priority(), TickPriority::VeryHigh);
        assert_eq!(mk(15, 1).priority(), TickPriority::High);
    }
}

// BH wave2 moving-block/facing tests: facing tag +
// replacement, exact head matching, MovingBlock
// descriptors (progress/source/cell), prune/claim,
// mismatched-arm retract, moving-block drops.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_moving_block_facing {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn name(&self, pos: Pos) -> String {
            self.block(0, pos).name
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }
    fn piston(sticky: bool, facing: i64) -> BlockView {
        BlockView::new(if sticky {
            "minecraft:sticky_piston"
        } else {
            "minecraft:piston"
        })
        .with_int("facing_direction", facing)
    }

    #[test]
    fn bh_facing_normalises_and_head_matches_exactly() {
        assert_eq!(normalize_facing_int(0), 0);
        assert_eq!(normalize_facing_int(5), 5);
        assert_eq!(normalize_facing_int(6), 5);
        assert_eq!(normalize_facing_int(-1), 5);
        // Corrupt/missing facing reads east everywhere.
        assert_eq!(piston_facing(&BlockView::new(
            "minecraft:piston")), 5);
        assert_eq!(piston_dir(&piston(false, 0)), (0, -1, 0));
        assert_eq!(piston_dir(&piston(false, 2)), (0, 0, -1));
        let sticky_east = piston(true, 5);
        assert!(piston_head_matches(
            &sticky_east, &piston_head_view(true, 5)));
        // Wrong arm kind or wrong facing: not its head.
        assert!(!piston_head_matches(
            &sticky_east, &piston_head_view(false, 5)));
        assert!(!piston_head_matches(
            &sticky_east, &piston_head_view(true, 4)));
        assert!(!piston_head_matches(
            &sticky_east, &BlockView::air()));
        assert_eq!(piston_head_view(false, 99)
            .int("facing_direction", -1), 5);
        // No placeholder constructor pre-capture (wave5).
        assert_eq!(MovingBlockBeWire::CaptureNeeded
            .placeholder_view(), None);
        assert!(is_moving_block("moving_block"));
        assert!(is_piston_head("sticky_piston_arm_collision"));
    }

    #[test]
    fn bh_facing_replacement_drops_old_queue() {
        let mut s = PistonDelayScheduler::new();
        let east = s.request(0, (1, 64, 0), false, 5,
                             true, false, 0).queued().unwrap();
        assert_eq!(east.facing, 5);
        // Same kind, now facing west, unpowered and
        // retracted: old extension must not fire.
        assert_eq!(s.request(0, (1, 64, 0), false, 4,
                             false, false, 1),
                   PistonScheduleOutcome::NoChange);
        assert!(s.is_empty());
        assert!(s.drain_due(2).is_empty());
        // Facing west and powered: fresh schedule from
        // the replacement tick, not the old due tick.
        s.request(0, (1, 64, 0), false, 5, true, false, 10);
        let west = s.request(0, (1, 64, 0), false, 4,
                             true, false, 11).queued().unwrap();
        assert_eq!((west.facing, west.due), (4, 13));
        assert_eq!(s.pending(0, (1, 64, 0)), vec![west]);
        // Same-facing repeats still coalesce.
        assert_eq!(s.request(0, (1, 64, 0), false, 4,
                             true, false, 12),
                   PistonScheduleOutcome::AlreadyQueued(west));
    }

    #[test]
    fn bh_live_facing_guard_drops_silent_replacement() {
        // Replaced without a notify (chunk edit): the
        // fire guard's facing tag stops the old move.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), piston(false, 5));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        w.put((1, 64, 0), piston(false, 4));
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((2, 64, 0)), "minecraft:air");
        assert!(!fx.iter().any(|f| matches!(f,
            Effect::Sound { name, .. }
                if *name == "tile.piston.out")));
    }

    #[test]
    #[allow(deprecated)] // raw descriptor claim coverage
    fn bh_moving_blocks_recorded_with_progress() {
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), piston(true, 5));
        w.putn((2, 64, 0), "minecraft:stone");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        // World write is instant (honest limit): stone
        // already landed, no moving_block written.
        assert_eq!(w.name((3, 64, 0)), "minecraft:stone");
        assert_eq!(w.name((2, 64, 0)),
                   "minecraft:sticky_piston_arm_collision");
        let mbs = rs.take_moving_blocks();
        assert_eq!(mbs.len(), 2);
        let stone = &mbs[0];
        assert_eq!((stone.cell, stone.from, stone.to),
                   ((3, 64, 0), (2, 64, 0), (3, 64, 0)));
        assert_eq!(stone.moved.short(), "stone");
        assert!(!stone.source && stone.extending);
        assert_eq!(stone.facing, 5);
        assert_eq!(stone.movement_dir(), (1, 0, 0));
        assert_eq!(stone.started_tick, 2);
        assert_eq!(stone.progress_at(2), 0.0);
        assert_eq!(stone.progress_at(3), 0.5);
        assert_eq!(stone.progress_at(4), 1.0);
        assert_eq!(stone.previous_progress_at(3), 0.0);
        assert!(stone.is_landed(4) && !stone.is_landed(3));
        assert_eq!(stone.offset_at(3), (2.5, 64.0, 0.0));
        let head = &mbs[1];
        assert!(head.source && head.extending);
        assert_eq!(head.cell, (2, 64, 0));
        assert_eq!(head.moved.short(),
                   "sticky_piston_arm_collision");
        assert_eq!(head.moved.int("facing_direction", -1), 5);
        // Claimed: queue drained.
        assert!(rs.moving_blocks().is_empty());
        // Broken moving block drops the carried block;
        // a gone descriptor drops nothing.
        assert_eq!(moving_block_drops(Some(stone)),
                   vec![("minecraft:stone".to_string(), 1)]);
        assert!(moving_block_drops(None).is_empty());
    }

    #[test]
    #[allow(deprecated)] // raw descriptor claim coverage
    fn bh_moving_blocks_prune_and_retract_records() {
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), piston(true, 5));
        w.putn((2, 64, 0), "minecraft:stone");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.moving_blocks().len(), 2);
        // Unclaimed descriptors expire once landed.
        rs.tick(&mut w, 4, &TickCtx::default(), &mut fx);
        assert!(rs.moving_blocks().is_empty());
        // Retract: base piece (source, cell = base) +
        // pulled stone travelling west while the piston
        // facing stays east.
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((2, 64, 0)), "minecraft:stone");
        let mbs = rs.take_moving_blocks();
        assert_eq!(mbs.len(), 2);
        let base = &mbs[0];
        assert!(base.source && !base.extending);
        assert_eq!(base.cell, (1, 64, 0));
        assert_eq!(base.moved.short(), "sticky_piston");
        assert_eq!(base.movement_dir(), (-1, 0, 0));
        let stone = &mbs[1];
        assert!(!stone.source && !stone.extending);
        assert_eq!((stone.from, stone.to, stone.cell),
                   ((3, 64, 0), (2, 64, 0), (2, 64, 0)));
        assert_eq!(stone.facing, 5);
        assert_eq!(stone.movement_dir(), (-1, 0, 0));
    }

    #[test]
    fn bh_retract_keeps_mismatched_arm_and_block() {
        // Plain piston, sticky arm in front (not its
        // head), stone behind the arm: retract must not
        // delete the arm or pull through it.
        let mut w = W::default();
        w.floor();
        w.put((1, 64, 0), piston(false, 5));
        w.put((2, 64, 0), piston_head_view(true, 5));
        w.putn((3, 64, 0), "minecraft:stone");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        let view = w.block(0, (1, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (1, 64, 0), &view,
                              false, &mut fx));
        assert_eq!(w.name((2, 64, 0)),
                   "minecraft:sticky_piston_arm_collision");
        assert_eq!(w.name((3, 64, 0)), "minecraft:stone");
        // Matching arm retracts normally.
        let mut w = W::default();
        w.floor();
        w.put((1, 64, 0), piston(true, 5));
        w.put((2, 64, 0), piston_head_view(true, 5));
        w.putn((3, 64, 0), "minecraft:stone");
        let mut rs = RedstoneEngine::new();
        let view = w.block(0, (1, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (1, 64, 0), &view,
                              false, &mut fx));
        assert_eq!(w.name((2, 64, 0)), "minecraft:stone");
        assert_eq!(w.name((3, 64, 0)), "minecraft:air");
    }

    #[test]
    fn bh_lever_edge_trigger_only_on_real_flip() {
        let mut w = W::default();
        w.floor();
        // Wall lever facing east, attached stone west,
        // wire + lamp east of the lever cell.
        w.putn((0, 64, 0), "minecraft:stone");
        w.put((1, 64, 0), BlockView::new("minecraft:lever")
            .with_int("open_bit", 0)
            .with_str("lever_direction", "east"));
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        w.putn((3, 64, 0), "minecraft:redstone_lamp");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        // Same-state set: no edge, no write, no power.
        assert_eq!(rs.set_lever(&mut w, 0, (1, 64, 0),
                                false, 0, &mut fx), None);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        // Rising edge: direction preserved, network live.
        let edge = rs.toggle_lever(&mut w, 0, (1, 64, 0),
                                   1, &mut fx).unwrap();
        assert!(edge.rising() && edge.signal() == 15);
        assert_eq!(edge.click_pitch(), 0.6);
        assert_eq!(edge.click_center(), (1.5, 64.5, 0.5));
        assert_eq!(edge.attached, (0, 64, 0));
        assert_eq!(w.block(0, (1, 64, 0))
            .string("lever_direction"), Some("east"));
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        assert_eq!(w.name((3, 64, 0)),
                   "minecraft:lit_redstone_lamp");
        // Duplicate rising call (retry / double packet):
        // swallowed, lamp/wire untouched, no new edge.
        assert_eq!(rs.set_lever(&mut w, 0, (1, 64, 0),
                                true, 2, &mut fx), None);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        // Falling edge unpowers both ways (072 dead path).
        let edge = rs.set_lever(&mut w, 0, (1, 64, 0),
                                false, 3, &mut fx).unwrap();
        assert!(!edge.rising() && edge.signal() == 0);
        assert_eq!(edge.click_pitch(), 0.5);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        assert_eq!(w.block(0, (1, 64, 0))
            .string("lever_direction"), Some("east"));
        // Not a lever: no edge either way.
        assert_eq!(rs.toggle_lever(&mut w, 0, (3, 64, 0),
                                   4, &mut fx), None);
        assert_eq!(rs.set_lever(&mut w, 0, (9, 64, 0),
                                true, 4, &mut fx), None);
    }

    #[test]
    fn bh_moving_block_syncs_server_ready() {
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), piston(true, 5));
        w.putn((2, 64, 0), "minecraft:stone");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        let syncs = rs.take_moving_block_syncs(2);
        assert_eq!(syncs.len(), 2);
        let stone = &syncs[0];
        assert_eq!(stone.be_wire,
                   MovingBlockBeWire::CaptureNeeded);
        assert!(stone.be_wire.is_capture_needed());
        assert_eq!(stone.placeholder_view(), None);
        assert_eq!(stone.carried.short(), "stone");
        assert_eq!(stone.head, None);
        assert_eq!((stone.facing, stone.movement_facing),
                   (5, 5));
        assert_eq!(stone.piston_event_kind(), None);
        assert_eq!(stone.cue_key(), None);
        assert_eq!(stone.cue_center(), None);
        assert_eq!((stone.progress, stone.landing_tick),
                   (0.0, 4));
        let head = &syncs[1];
        assert_eq!(head.head.as_ref().unwrap().short(),
                   "sticky_piston_arm_collision");
        assert_eq!(head.head.as_ref().unwrap()
            .int("facing_direction", -1), 5);
        assert_eq!(head.piston_event_kind(), Some(0));
        assert_eq!(head.cue_key(),
                   Some((0, (1, 64, 0), true)));
        assert_eq!(head.cue_center(),
                   Some((1.5, 64.5, 0.5)));
        assert_eq!(head.cell,
                   piston_head_cell((1, 64, 0), &piston(true, 5)));
        // Claimed once: second claim is empty.
        assert!(rs.take_moving_block_syncs(2).is_empty());
        // Retract pull: facing stays east, travel west.
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        let syncs = rs.take_moving_block_syncs(13);
        assert_eq!(syncs.len(), 2);
        assert_eq!(syncs[0].piston_event_kind(), Some(1));
        assert_eq!(syncs[0].head, None);
        assert_eq!((syncs[1].facing,
                    syncs[1].movement_facing), (5, 4));
        assert_eq!(syncs[1].progress, 0.5);
        assert_eq!(syncs[1].previous_progress, 0.0);
        // Landed records are dropped, never synced late.
        w.put((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 20, &mut fx);
        rs.tick(&mut w, 22, &TickCtx::default(), &mut fx);
        assert!(rs.take_moving_block_syncs(24).is_empty());
    }

    #[test]
    fn bh_wave5_lever_piston_sync_contract_no_placeholder() {
        // One contract end to end: a real LeverEdge is
        // the only trigger, the piston move it causes is
        // claimed once with exactly one cue, and no
        // record hands out a moving_block placeholder
        // while the BE wire is capture-needed.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(false));
        w.put((1, 64, 0), piston(true, 5));
        w.putn((2, 64, 0), "minecraft:stone");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        let edge = rs.toggle_lever(&mut w, 0, (0, 64, 0),
                                   0, &mut fx).unwrap();
        assert!(edge.rising() && edge.tick == 0);
        // Duplicate interact: no edge, no second move.
        assert_eq!(rs.set_lever(&mut w, 0, (0, 64, 0),
                                true, 0, &mut fx), None);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        let syncs = rs.take_moving_block_syncs(2);
        assert_eq!(syncs.len(), 2);
        assert_eq!(syncs.iter()
            .filter(|s| s.cue_key().is_some()).count(), 1);
        assert!(syncs.iter().all(|s| s.extending
            && s.be_wire == MovingBlockBeWire::CaptureNeeded
            && s.placeholder_view().is_none()));
        // Carried data survives for the future BE
        // payload; the world itself holds no placeholder.
        assert!(syncs.iter()
            .any(|s| s.carried.short() == "stone"));
        assert!(!w.cells.values()
            .any(|v| is_moving_block(v.short())));
        assert!(rs.take_moving_block_syncs(2).is_empty());
        // Falling edge retracts under the same contract.
        let edge = rs.toggle_lever(&mut w, 0, (0, 64, 0),
                                   10, &mut fx).unwrap();
        assert!(!edge.rising());
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        let syncs = rs.take_moving_block_syncs(12);
        assert_eq!(syncs.len(), 2);
        assert_eq!(syncs.iter()
            .filter_map(|s| s.piston_event_kind())
            .collect::<Vec<_>>(), vec![1]);
        assert!(syncs.iter().all(|s| !s.extending
            && s.placeholder_view().is_none()));
        assert!(!w.cells.values()
            .any(|v| is_moving_block(v.short())));
    }

    #[test]
    fn bh_wave6_sticky_swap_drops_old_queue() {
        // Plain -> sticky at the same facing inside the
        // delay window: the replacement schedules fresh
        // (old code coalesced onto the plain move, the
        // fire guard dropped it, nothing ever moved).
        let mut s = PistonDelayScheduler::new();
        s.request(0, (1, 64, 0), false, 5, true, false, 0);
        let sticky = s.request(0, (1, 64, 0), true, 5,
                               true, false, 1)
            .queued().unwrap();
        assert!(sticky.sticky);
        assert_eq!(sticky.due, 3);
        assert_eq!(s.pending(0, (1, 64, 0)), vec![sticky]);
        // Same kind + facing repeats still coalesce.
        assert_eq!(s.request(0, (1, 64, 0), true, 5,
                             true, false, 2),
                   PistonScheduleOutcome::AlreadyQueued(sticky));
        // Live: lever-powered plain piston swapped for a
        // sticky one (with notify) extends on the fresh
        // schedule and pulls the stone back on release.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), piston(false, 5));
        w.putn((2, 64, 0), "minecraft:stone");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        w.put((1, 64, 0), piston(true, 5));
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 1, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        // Old plain due tick: nothing has moved yet.
        assert_eq!(w.name((2, 64, 0)), "minecraft:stone");
        rs.tick(&mut w, 3, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((3, 64, 0)), "minecraft:stone");
        assert_eq!(w.name((2, 64, 0)),
                   "minecraft:sticky_piston_arm_collision");
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((2, 64, 0)), "minecraft:stone");
    }

    #[test]
    fn bh_wave6_lever_set_source_is_canonical() {
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:stone");
        w.put((1, 64, 0), BlockView::new("minecraft:lever")
            .with_int("open_bit", 0)
            .with_str("lever_direction", "east"));
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        // set_source on: open_bit itself flips (direction
        // preserved), wire powers; hand toggle-off then
        // really unpowers (no override left winning).
        rs.set_source(&mut w, 0, (1, 64, 0), 15, 0, 0, &mut fx);
        assert!(lever_on(&w.block(0, (1, 64, 0))));
        assert_eq!(w.block(0, (1, 64, 0))
            .string("lever_direction"), Some("east"));
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        assert!(rs.toggle_lever(&mut w, 0, (1, 64, 0),
                                1, &mut fx).is_some());
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        // set_source 0 turns an on lever off (old code:
        // a 0 override fell through to the state).
        rs.set_source(&mut w, 0, (1, 64, 0), 15, 0, 2, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        rs.set_source(&mut w, 0, (1, 64, 0), 0, 0, 3, &mut fx);
        assert!(!lever_on(&w.block(0, (1, 64, 0))));
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        // Pulse: expiry flips open_bit back off.
        rs.set_source(&mut w, 0, (1, 64, 0), 15, 4, 10,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        rs.tick(&mut w, 14, &TickCtx::default(), &mut fx);
        assert!(!lever_on(&w.block(0, (1, 64, 0))));
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        // A hand set inside a pulse window disarms the
        // expiry: it must not flip the lever later.
        rs.set_source(&mut w, 0, (1, 64, 0), 15, 4, 20,
                      &mut fx);
        assert!(rs.set_lever(&mut w, 0, (1, 64, 0),
                             false, 21, &mut fx).is_some());
        assert!(rs.set_lever(&mut w, 0, (1, 64, 0),
                             true, 22, &mut fx).is_some());
        rs.tick(&mut w, 24, &TickCtx::default(), &mut fx);
        assert!(lever_on(&w.block(0, (1, 64, 0))));
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
    }

    #[test]
    fn bh_wave5_sculk_single_owner_reexport_identity() {
        // Type identity, not a copy: the redstone paths
        // ARE the live48::sculk types/consts (BH wave4/5
        // single owner). A reintroduced local duplicate
        // would fail these assignments.
        let _: crate::live48::sculk::ShriekerWarning =
            ShriekerWarning::default();
        let outcome: crate::live48::sculk::ShriekOutcome =
            ShriekOutcome {
                shriek_ticks: SHRIEK_TICKS,
                counted: false,
                warning_level: 0,
                darkness: false,
                summon_warden: false,
            };
        assert_eq!(outcome.shriek_ticks,
                   crate::live48::sculk::SHRIEK_TICKS);
        assert_eq!(SHRIEKER_COOLDOWN_TICKS,
                   crate::live48::sculk::SHRIEKER_COOLDOWN_TICKS);
        assert_eq!(WARDEN_EXCLUSION_RANGE,
                   crate::live48::sculk::WARDEN_EXCLUSION_RANGE);
        // Behaviour comes from the owner, via re-export.
        assert_eq!(sculk_signal(7, Some(3)), 0);
        assert_eq!(sculk_sensor_radius(true), 16.0);
        // This file keeps only graph-side sculk rows.
        assert!(source_power_is_live_only("sculk_sensor"));
        assert!(piston_immovable("sculk_shrieker"));
        assert!(piston_immovable("sculk_catalyst"));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave7_caller_audit {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
        analog: Map<Pos, i32>,
    }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn name(&self, pos: Pos) -> String {
            self.block(0, pos).name
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
        fn comparator_input(&self, _dim: i32, pos: Pos)
            -> Option<i32>
        {
            self.analog.get(&pos).copied()
        }
    }

    fn comparator() -> BlockView {
        BlockView::new("minecraft:unpowered_comparator")
            .with_str("minecraft:cardinal_direction", "east")
            .with_int("output_subtract_bit", 0)
    }

    #[test]
    fn bh_wave7_container_contents_drive_comparator() {
        // Production gap: contents change with NO
        // block notify (server dirty-container drain
        // only re-syncs viewers). The tick poll must
        // follow it: output lands poll tick + 2.
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:chest");
        w.analog.insert((0, 64, 0), 0);
        w.put((1, 64, 0), comparator());
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        // Items put in the chest: no notify at all.
        w.analog.insert((0, 64, 0), 7);
        rs.tick(&mut w, 3, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0,
                   "comparator delay still applies");
        rs.tick(&mut w, 5, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 7);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:powered_comparator");
        // Emptied again, still no notify.
        w.analog.insert((0, 64, 0), 0);
        rs.tick(&mut w, 6, &TickCtx::default(), &mut fx);
        rs.tick(&mut w, 8, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:unpowered_comparator");
        // Unchanged contents: repeated ticks are
        // stable, no phantom pulse.
        rs.tick(&mut w, 20, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
    }

    #[test]
    fn bh_wave7_container_through_conductor_and_notify() {
        // Chest -> stone -> comparator -> wire.
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:chest");
        w.analog.insert((0, 64, 0), 0);
        w.putn((1, 64, 0), "minecraft:stone");
        w.put((2, 64, 0), comparator());
        w.putn((3, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (2, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (3, 64, 0)), 0);
        // Poll path through the conductor.
        w.analog.insert((0, 64, 0), 9);
        rs.tick(&mut w, 3, &TickCtx::default(), &mut fx);
        rs.tick(&mut w, 5, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (3, 64, 0)), 9);
        // Immediate-notify path (coordinator owed
        // call): one comparator, output at +2, and
        // an unrelated cell notifies nobody.
        w.analog.insert((0, 64, 0), 4);
        assert_eq!(rs.on_container_changed(
            &mut w, 0, (9, 64, 9), 10, &mut fx), 0);
        assert_eq!(rs.on_container_changed(
            &mut w, 0, (0, 64, 0), 10, &mut fx), 1);
        rs.tick(&mut w, 11, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (3, 64, 0)), 9);
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (3, 64, 0)), 4);
    }

    #[test]
    fn bh_wave7_lever_comparator_click_pitches() {
        // Horizon lever_pull / comparator use.
        let on = LeverEdge {
            dim: 0, pos: (0, 64, 0), on: true,
            attached: (0, 63, 0), tick: 0,
        };
        assert_eq!(on.click_pitch(), 0.6);
        assert_eq!(LeverEdge { on: false, ..on }
            .click_pitch(), 0.5);
        assert_eq!(comparator_click_pitch(true), 0.55);
        assert_eq!(comparator_click_pitch(false), 0.5);
    }

    #[test]
    fn bh_wave7_broken_piston_clears_extended() {
        let mut w = W::default();
        w.floor();
        w.put((1, 64, 0),
              BlockView::new("minecraft:piston")
                  .with_int("facing_direction", 5));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        let view = w.block(0, (1, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (1, 64, 0),
                              &view, true, &mut fx));
        assert!(rs.is_piston_extended(0, (1, 64, 0)));
        // Base broken (head cell left behind): the
        // cache must not keep reporting extended.
        w.putn((1, 64, 0), "minecraft:air");
        w.cells.remove(&(1, 64, 0));
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 10,
                            &mut fx);
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
    }

    #[test]
    fn bh_wave9_claimed_sync_pushes_entities_after_claim() {
        // Claimed at the start tick (progress frozen
        // at 0), the record must still push on ticks
        // +1/+2 and stop after landing. Geometry is
        // bh_m_piston_entity_push_is_horizon's, lifted
        // to y=64: amount 0.51 on the 0 -> 0.5 step.
        let mb = MovingBlock {
            dim: 0, piston_pos: (0, 64, 0),
            cell: (1, 64, 0), from: (0, 64, 0),
            to: (1, 64, 0),
            moved: BlockView::new("minecraft:slime_block"),
            facing: 5, extending: true, source: false,
            started_tick: 10,
        };
        let sync = mb.sync_at(10);
        assert_eq!(sync.progress, 0.0);
        let lo = (0.9, 64.0, 0.2);
        let hi = (1.5, 65.8, 0.8);
        // Start tick and after landing: no push.
        assert_eq!(sync.entity_push_amount_at(10, lo, hi), 0.0);
        assert_eq!(sync.entity_push_amount_at(13, lo, hi), 0.0);
        // Tick +1: full Horizon amount, east vector,
        // limiter-capped at 0.51.
        let amount = sync.entity_push_amount_at(11, lo, hi);
        assert!((amount - 0.51).abs() < 1e-12, "{amount}");
        let mut limiter = PistonEntityLimiter::new();
        let d = sync.entity_displacement_at(
            11, lo, hi, &mut limiter);
        assert!((d.0 - 0.51).abs() < 1e-12 && d.1 == 0.0
                && d.2 == 0.0, "{d:?}");
        // Clear of the swept cell: zero, limiter unused.
        assert_eq!(sync.entity_displacement_at(
            11, (3.0, 64.0, 0.2), (3.6, 65.8, 0.8),
            &mut limiter), (0.0, 0.0, 0.0));
        // Slime carried: bounce east, other axes kept.
        assert_eq!(sync.bounce_velocity((0.2, -0.5, 0.3)),
                   Some((1.0, -0.5, 0.3)));
        // Stone carried: no bounce.
        let stone = MovingBlock {
            moved: BlockView::new("minecraft:stone"),
            ..mb
        }.sync_at(10);
        assert_eq!(stone.bounce_velocity((0.2, -0.5, 0.3)),
                   None);
        // Progress recomputes past the frozen pair.
        assert_eq!(sync.progress_at(11), 0.5);
        assert_eq!(sync.progress_at(12), 1.0);
        assert_eq!(sync.previous_progress_at(12), 0.5);
    }

    #[test]
    fn bh_wave10_batch_entity_push_and_retain() {
        // Wave9 geometry: slime travelling east into
        // cell (1,64,0), started t=10, lands t=12.
        let mb = MovingBlock {
            dim: 0, piston_pos: (0, 64, 0),
            cell: (1, 64, 0), from: (0, 64, 0),
            to: (1, 64, 0),
            moved: BlockView::new("minecraft:slime_block"),
            facing: 5, extending: true, source: false,
            started_tick: 10,
        };
        // Raw descriptor shares the sync time guard.
        let lo = (0.9, 64.0, 0.2);
        let hi = (1.5, 65.8, 0.8);
        assert_eq!(mb.entity_push_amount(10, lo, hi), 0.0);
        assert_eq!(mb.entity_push_amount(13, lo, hi), 0.0);
        assert!((mb.entity_push_amount(11, lo, hi) - 0.51)
            .abs() < 1e-12);
        let sync = mb.sync_at(10);
        // Offset recomputes past the frozen claim pair.
        assert_eq!(sync.offset, (0.0, 64.0, 0.0));
        assert_eq!(sync.offset_at(11), (0.5, 64.0, 0.0));
        assert_eq!(sync.offset_at(12), (1.0, 64.0, 0.0));
        assert_eq!(sync.movement_dir(), (1, 0, 0));
        // Two identical records, one limiter: total
        // still caps at 0.51, bounce from the record
        // that actually displaced the entity.
        let syncs = vec![sync.clone(), sync.clone()];
        let mut limiter = PistonEntityLimiter::new();
        let push = piston_entity_push(
            &syncs, 0, 11, lo, hi, (0.2, -0.5, 0.3),
            &mut limiter);
        assert!((push.displacement.0 - 0.51).abs() < 1e-12
                && push.displacement.1 == 0.0
                && push.displacement.2 == 0.0, "{push:?}");
        assert_eq!(push.velocity, Some((1.0, -0.5, 0.3)));
        // Other dimension: skipped entirely.
        let mut limiter = PistonEntityLimiter::new();
        assert_eq!(piston_entity_push(
            &syncs, -1, 11, lo, hi, (0.2, -0.5, 0.3),
            &mut limiter), PistonEntityPush::default());
        // Clear of the swept cell: no displacement and
        // NO slime bounce for a bystander.
        let mut limiter = PistonEntityLimiter::new();
        assert_eq!(piston_entity_push(
            &syncs, 0, 11, (3.0, 64.0, 0.2),
            (3.6, 65.8, 0.8), (0.2, -0.5, 0.3),
            &mut limiter), PistonEntityPush::default());
        // Stone record: displacement, velocity kept.
        let stone = MovingBlock {
            moved: BlockView::new("minecraft:stone"),
            ..mb
        }.sync_at(10);
        let mut limiter = PistonEntityLimiter::new();
        let push = piston_entity_push(
            &[stone], 0, 11, lo, hi, (0.2, -0.5, 0.3),
            &mut limiter);
        assert!((push.displacement.0 - 0.51).abs() < 1e-12);
        assert_eq!(push.velocity, None);
        // Retain through the landing tick (still
        // pushes), drop after it.
        let mut retained = syncs;
        assert_eq!(retain_active_moving_block_syncs(
            &mut retained, 12), 0);
        assert_eq!(retained.len(), 2);
        assert_eq!(retain_active_moving_block_syncs(
            &mut retained, 13), 2);
        assert!(retained.is_empty());
    }

    #[test]
    fn bh_wave11_honey_drag_and_base_fix() {
        // Honey travelling east into (1,64,0) from
        // (0,64,0), started t=10. At t=11 the sticky
        // area sits over the from-cell (progress_o
        // 0): x 0..1, y 64.9375..65.500001.
        let honey = MovingBlock {
            dim: 0, piston_pos: (-1, 64, 0),
            cell: (1, 64, 0), from: (0, 64, 0),
            to: (1, 64, 0),
            moved: BlockView::new("minecraft:honey_block"),
            facing: 5, extending: true, source: false,
            started_tick: 10,
        }.sync_at(10);
        // Standing on the honey, clear of its
        // collided sweep (slab x 1..1.5): dragged
        // the full 0.5 progress delta east.
        let lo = (0.2, 64.0 + HONEY_STICKY_TOP, 0.2);
        let hi = (0.8, 66.0 + HONEY_STICKY_TOP, 0.8);
        let standing = PistonEntityContext {
            on_ground: true,
            supported_by_piston: false,
            push_pull: true,
        };
        let mut limiter = PistonEntityLimiter::new();
        let push = piston_entity_push_ctx(
            &[honey.clone()], 0, 11, lo, hi,
            (0.0, 0.0, 0.0), standing, &mut limiter);
        assert_eq!(push.displacement, (0.5, 0.0, 0.0),
                   "{push:?}");
        assert_eq!(push.velocity, None);
        // Airborne (wave10 entry point): no drag.
        let mut limiter = PistonEntityLimiter::new();
        assert_eq!(piston_entity_push(
            &[honey.clone()], 0, 11, lo, hi,
            (0.0, 0.0, 0.0), &mut limiter),
            PistonEntityPush::default());
        // Non-push-pull reaction: no drag either.
        let mut limiter = PistonEntityLimiter::new();
        assert_eq!(honey.stuck_displacement_at(
            11, lo, hi,
            PistonEntityContext {
                push_pull: false, ..standing },
            &mut limiter), (0.0, 0.0, 0.0));
        // Outside the move window: no drag.
        let mut limiter = PistonEntityLimiter::new();
        assert_eq!(honey.stuck_displacement_at(
            10, lo, hi, standing, &mut limiter),
            (0.0, 0.0, 0.0));
        assert_eq!(honey.stuck_displacement_at(
            13, lo, hi, standing, &mut limiter),
            (0.0, 0.0, 0.0));
        // Feet centre beside the area (box still
        // overlaps it): only supported-by-piston
        // waives the x/z position test.
        let elo = (0.9, 64.0 + HONEY_STICKY_TOP, 0.2);
        let ehi = (1.5, 66.0 + HONEY_STICKY_TOP, 0.8);
        let mut limiter = PistonEntityLimiter::new();
        assert_eq!(honey.stuck_displacement_at(
            11, elo, ehi, standing, &mut limiter),
            (0.0, 0.0, 0.0));
        let mut limiter = PistonEntityLimiter::new();
        assert_eq!(honey.stuck_displacement_at(
            11, elo, ehi,
            PistonEntityContext {
                supported_by_piston: true, ..standing },
            &mut limiter), (0.5, 0.0, 0.0));

        // Retracting sticky base at (0,64,0) facing
        // east, started t=10: entity wholly inside
        // the base cell, west of the head sweep
        // (slab x 0.5..1), is dragged east out of
        // the base, limiter-capped at 0.51.
        let base = MovingBlock {
            dim: 0, piston_pos: (0, 64, 0),
            cell: (0, 64, 0), from: (1, 64, 0),
            to: (0, 64, 0),
            moved: BlockView::new(
                "minecraft:sticky_piston")
                .with_int("facing_direction", 5),
            facing: 5, extending: false, source: true,
            started_tick: 10,
        }.sync_at(10);
        let mut limiter = PistonEntityLimiter::new();
        let push = piston_entity_push_ctx(
            &[base.clone()], 0, 11,
            (0.1, 64.0, 0.2), (0.4, 65.8, 0.8),
            (0.0, 0.0, 0.0), standing, &mut limiter);
        assert!((push.displacement.0 - 0.51).abs() < 1e-12
                && push.displacement.1 == 0.0
                && push.displacement.2 == 0.0, "{push:?}");
        // Horizon geometry: entity hanging 0.25 into
        // the base from the east is owed 0.27 east
        // by the fix alone.
        let mut limiter = PistonEntityLimiter::new();
        let d = base.fix_within_base_displacement_at(
            11, (0.75, 64.0, 0.2), (1.35, 65.8, 0.8),
            &mut limiter);
        assert!((d.0 - 0.27).abs() < 1e-12
                && d.1 == 0.0 && d.2 == 0.0, "{d:?}");
        // Free entity / extending record: no fix.
        let mut limiter = PistonEntityLimiter::new();
        assert_eq!(base.fix_within_base_displacement_at(
            11, (2.0, 64.0, 0.2), (2.6, 65.8, 0.8),
            &mut limiter), (0.0, 0.0, 0.0));
        let mut limiter = PistonEntityLimiter::new();
        assert_eq!(honey.fix_within_base_displacement_at(
            11, (0.1, 64.0, 0.2), (0.4, 65.8, 0.8),
            &mut limiter), (0.0, 0.0, 0.0));
    }
    fn notify_positions(fx: &[Effect]) -> Vec<Pos> {
        fx.iter().filter_map(|e| match e {
            Effect::RedstoneNotify { pos, .. } => Some(*pos),
            _ => None,
        }).collect()
    }

    #[test]
    fn bh_wave12_piston_notifies_every_changed_cell() {
        // Piston east at x=1 pushes stone x=3 -> x=4
        // (arm lands x=2). Observers watch the base
        // and the vacated stone cell from above: both
        // must pulse when the coordinator drains the
        // notifies -- before wave12 only the
        // destination was notified, so neither did.
        let mut w = W::default();
        w.floor();
        let piston = BlockView::new("minecraft:piston")
            .with_int("facing_direction", 5);
        w.put((1, 64, 0), piston.clone());
        w.putn((3, 64, 0), "minecraft:stone");
        let observer = BlockView::new("minecraft:observer")
            .with_str("minecraft:facing_direction", "down");
        w.put((1, 65, 0), observer.clone());
        w.put((3, 65, 0), observer);
        let mut rs = RedstoneEngine::new();
        rs.observer_known.insert((0, (1, 65, 0)));
        rs.observer_known.insert((0, (3, 65, 0)));
        rs.last_now = 10;
        let mut fx = Vec::new();
        assert!(rs.piston_set(&mut w, 0, (1, 64, 0),
                              &piston, true, &mut fx));
        let notified = notify_positions(&fx);
        for cell in [(3, 64, 0), (4, 64, 0), (2, 64, 0),
                     (1, 64, 0)] {
            assert_eq!(notified.iter()
                .filter(|p| **p == cell).count(), 1,
                "{cell:?} in {notified:?}");
        }
        // Coordinator drain, as production does.
        for pos in notified {
            rs.on_block_changed(&mut w, 0, pos, 10, &mut fx);
        }
        assert!(w.block(0, (1, 65, 0))
            .boolean("powered_bit", false),
            "observer watching the base pulses");
        assert!(w.block(0, (3, 65, 0))
            .boolean("powered_bit", false),
            "observer watching the vacated cell pulses");
        // Retract notifies arm + base exactly once
        // each (no moved block: plain piston, stone
        // stays at x=4).
        let mut fx = Vec::new();
        rs.last_now = 20;
        assert!(rs.piston_set(&mut w, 0, (1, 64, 0),
                              &piston, false, &mut fx));
        assert_eq!(notify_positions(&fx),
                   vec![(2, 64, 0), (1, 64, 0)]);
        assert_eq!(w.name((4, 64, 0)), "minecraft:stone");
    }

    #[test]
    fn bh_wave12_moved_block_state_follows_chain() {
        // Chain pushed east: target(5) x=2,
        // target(9) x=3, noteblock x=4. Live-only
        // signals, expiries and note pitch follow
        // their own block -- a cell-by-cell transfer
        // would land the first target's signal and
        // expiry on x=4.
        let mut w = W::default();
        w.floor();
        let piston = BlockView::new("minecraft:piston")
            .with_int("facing_direction", 5);
        w.put((1, 64, 0), piston.clone());
        w.putn((2, 64, 0), "minecraft:target");
        w.putn((3, 64, 0), "minecraft:target");
        w.putn((4, 64, 0), "minecraft:noteblock");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (2, 64, 0), 5, 10, 0,
                      &mut fx);
        rs.set_source(&mut w, 0, (3, 64, 0), 9, 20, 0,
                      &mut fx);
        rs.note_pitch.insert((0, (4, 64, 0)), 7);
        rs.last_now = 1;
        assert!(rs.piston_set(&mut w, 0, (1, 64, 0),
                              &piston, true, &mut fx));
        assert_eq!(w.name((3, 64, 0)), "minecraft:target");
        assert_eq!(rs.source_signal.get(&(0, (3, 64, 0))),
                   Some(&5));
        assert_eq!(rs.source_signal.get(&(0, (4, 64, 0))),
                   Some(&9));
        assert!(!rs.source_signal
            .contains_key(&(0, (2, 64, 0))));
        assert_eq!(rs.source_until.get(&(0, (3, 64, 0))),
                   Some(&10));
        assert_eq!(rs.source_until.get(&(0, (4, 64, 0))),
                   Some(&20));
        assert_eq!(rs.note_pitch(0, (5, 64, 0)), 7);
        assert!(!rs.note_pitch
            .contains_key(&(0, (4, 64, 0))));
        // Expiry fires at the moved cell, not the
        // vacated one: at t=10 only the 5-signal
        // target turns off.
        rs.tick(&mut w, 10, &TickCtx::default(), &mut fx);
        assert_eq!(rs.source_signal.get(&(0, (3, 64, 0))),
                   Some(&0));
        assert_eq!(rs.source_signal.get(&(0, (4, 64, 0))),
                   Some(&9));
    }

    #[test]
    fn bh_wave12_destroyed_state_cleared_and_pushed_piston_keeps_descriptors() {
        // Wire destroyed by the arm: its cached power
        // must not be inherited by a replacement, and
        // the destroyed cell is notified.
        let mut w = W::default();
        w.floor();
        let piston = BlockView::new("minecraft:piston")
            .with_int("facing_direction", 5);
        w.put((1, 64, 0), piston.clone());
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        rs.wire_power.insert((0, (2, 64, 0)), 15);
        rs.source_signal.insert((0, (2, 64, 0)), 15);
        let mut fx = Vec::new();
        assert!(rs.piston_set(&mut w, 0, (1, 64, 0),
                              &piston, true, &mut fx));
        assert_eq!(w.name((2, 64, 0)),
                   "minecraft:piston_arm_collision");
        assert!(!rs.wire_power.contains_key(&(0, (2, 64, 0))));
        assert!(!rs.source_signal
            .contains_key(&(0, (2, 64, 0))));
        assert!(notify_positions(&fx)
            .contains(&(2, 64, 0)));

        // A piston pushed away from its cell: the
        // vacated-cell notify must not delete its own
        // unclaimed moving-block descriptors (it
        // moved, it was not broken).
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        let own = MovingBlock {
            dim: 0, piston_pos: (5, 64, 0),
            cell: (6, 64, 0), from: (5, 64, 0),
            to: (6, 64, 0),
            moved: BlockView::new(
                "minecraft:piston_arm_collision")
                .with_int("facing_direction", 5),
            facing: 5, extending: true, source: true,
            started_tick: 0,
        };
        let pushed = MovingBlock {
            dim: 0, piston_pos: (4, 64, 0),
            cell: (6, 64, 0), from: (5, 64, 0),
            to: (6, 64, 0),
            moved: BlockView::new("minecraft:piston")
                .with_int("facing_direction", 5),
            facing: 5, extending: true, source: false,
            started_tick: 0,
        };
        rs.moving_blocks.push(own);
        rs.moving_blocks.push(pushed);
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (5, 64, 0), 1,
                            &mut fx);
        assert_eq!(rs.moving_blocks().len(), 2);
    }

    #[test]
    fn bh_wave13_piston_build_limit() {
        // Horizon is_pushable Y gate: no arm or moved
        // block is ever written outside the build
        // height. Before wave13 the y=319 piston
        // extended its head to y=320 and the stone
        // at y=319 was deleted into y=320.
        fn piston(facing: i64, sticky: bool) -> BlockView {
            BlockView::new(if sticky {
                "minecraft:sticky_piston"
            } else {
                "minecraft:piston"
            })
            .with_int("facing_direction", facing)
        }
        fn sounds(fx: &[Effect]) -> usize {
            fx.iter().filter(|e| matches!(
                e, Effect::Sound { .. })).count()
        }
        // Arm cell out of range, both limits.
        for (pos, facing, head) in [
            ((0, 319, 0), 1, (0, 320, 0)),
            ((0, -64, 0), 0, (0, -65, 0)),
        ] {
            let mut w = W::default();
            let mut rs = RedstoneEngine::new();
            let mut fx = Vec::new();
            assert!(!rs.piston_set(
                &mut w, 0, pos, &piston(facing, false),
                true, &mut fx), "{pos:?}");
            assert_eq!(w.name(head), "minecraft:air");
            assert!(!rs.is_piston_extended(0, pos));
            assert_eq!(sounds(&fx), 0);
            assert!(rs.moving_blocks().is_empty());
        }
        // Destination out of range jams: the block
        // at the limit stays exactly where it was.
        for (pos, facing, stone) in [
            ((0, 318, 0), 1, (0, 319, 0)),
            ((0, -63, 0), 0, (0, -64, 0)),
        ] {
            let mut w = W::default();
            w.putn(stone, "minecraft:stone");
            let mut rs = RedstoneEngine::new();
            let mut fx = Vec::new();
            assert!(!rs.piston_set(
                &mut w, 0, pos, &piston(facing, false),
                true, &mut fx), "{pos:?}");
            assert_eq!(w.name(stone), "minecraft:stone");
            assert_eq!(sounds(&fx), 0);
        }
        // Nether / end limits are their own ranges.
        for (dim, pos) in [(1, (0, 127, 0)),
                           (2, (0, 255, 0))] {
            let mut w = W::default();
            let mut rs = RedstoneEngine::new();
            let mut fx = Vec::new();
            assert!(!rs.piston_set(
                &mut w, dim, pos, &piston(1, false),
                true, &mut fx), "dim {dim}");
            assert_eq!(sounds(&fx), 0);
        }
        // Just inside the limit still moves: stone
        // 318 -> 319, arm lands at 318.
        let mut w = W::default();
        w.putn((0, 318, 0), "minecraft:stone");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        assert!(rs.piston_set(
            &mut w, 0, (0, 317, 0), &piston(1, false),
            true, &mut fx));
        assert_eq!(w.name((0, 319, 0)), "minecraft:stone");
        assert_eq!(w.name((0, 318, 0)),
                   "minecraft:piston_arm_collision");
        // Horizontal move AT the limit still works,
        // slime adhesion included: slime and the
        // stone below it both travel east at y=319.
        let mut w = W::default();
        w.putn((1, 319, 0), "minecraft:slime");
        w.putn((1, 318, 0), "minecraft:stone");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        assert!(rs.piston_set(
            &mut w, 0, (0, 319, 0), &piston(5, false),
            true, &mut fx));
        assert_eq!(w.name((2, 319, 0)), "minecraft:slime");
        assert_eq!(w.name((2, 318, 0)), "minecraft:stone");
        // Sticky retract at the limit: arm comes off,
        // the out-of-range pull target pulls nothing,
        // and the retract itself still fires.
        let mut w = W::default();
        w.put((0, 319, 0), piston_head_view(true, 1));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        assert!(rs.piston_set(
            &mut w, 0, (0, 318, 0), &piston(1, true),
            false, &mut fx));
        assert_eq!(w.name((0, 319, 0)), "minecraft:air");
        assert_eq!(sounds(&fx), 1);
    }

    #[test]
    fn bh_wave14_door_powered_through_either_half() {
        // Vanilla: a door is one device; power into
        // EITHER half powers it. Before wave14 each
        // half evaluated alone, so the unpowered
        // half could close the door in the same
        // recompute (iron, level-driven) and cutting
        // one half's power closed a wooden door the
        // other half still powered.
        assert!(is_door("oak_door"));
        assert!(is_door("iron_door"));
        assert!(!is_door("oak_trapdoor"));
        assert!(!is_door("iron_trapdoor"));
        assert!(!is_door("trapdoor"));

        fn door(name: &str, upper: bool) -> BlockView {
            BlockView::new(name)
                .with_int("open_bit", 0)
                .with_int("upper_block_bit", upper as i64)
        }
        fn open(w: &W, pos: Pos) -> bool {
            w.block(0, pos).boolean("open_bit", false)
        }

        // Iron door, power into the BOTTOM half only
        // (lever west of it): opens, and repeated
        // recomputes while powered never let the
        // unpowered top half close it again.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), door("minecraft:iron_door", false));
        w.put((1, 65, 0), door("minecraft:iron_door", true));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        for t in [0, 1, 2, 3] {
            rs.on_block_changed(&mut w, 0, (0, 64, 0), t,
                                &mut fx);
            assert!(open(&w, (1, 64, 0)), "bottom t={t}");
            assert!(open(&w, (1, 65, 0)), "top t={t}");
        }
        // Power cut: iron closes both halves.
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert!(!open(&w, (1, 64, 0)));
        assert!(!open(&w, (1, 65, 0)));

        // Iron door, power into the TOP half only.
        let mut w = W::default();
        w.floor();
        w.put((0, 65, 0), lever(true));
        w.put((1, 64, 0), door("minecraft:iron_door", false));
        w.put((1, 65, 0), door("minecraft:iron_door", true));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        for t in [0, 1, 2] {
            rs.on_block_changed(&mut w, 0, (0, 65, 0), t,
                                &mut fx);
            assert!(open(&w, (1, 64, 0)), "bottom t={t}");
            assert!(open(&w, (1, 65, 0)), "top t={t}");
        }

        // Wooden door powered through BOTH halves:
        // cutting one half leaves it open; cutting
        // the second closes it (one falling edge).
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((0, 65, 0), lever(true));
        w.put((1, 64, 0), door("minecraft:oak_door", false));
        w.put((1, 65, 0), door("minecraft:oak_door", true));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(open(&w, (1, 64, 0)) && open(&w, (1, 65, 0)));
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert!(open(&w, (1, 64, 0)),
                "top half still powers the door");
        assert!(open(&w, (1, 65, 0)));
        w.put((0, 65, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 65, 0), 20, &mut fx);
        assert!(!open(&w, (1, 64, 0)));
        assert!(!open(&w, (1, 65, 0)));
        // Hand-open while unpowered survives a notify
        // (edge-only wooden door, unchanged).
        let mut hand = w.block(0, (1, 64, 0));
        hand.set_int("open_bit", 1);
        w.put((1, 64, 0), hand);
        let mut hand = w.block(0, (1, 65, 0));
        hand.set_int("open_bit", 1);
        w.put((1, 65, 0), hand);
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 30, &mut fx);
        assert!(open(&w, (1, 64, 0)) && open(&w, (1, 65, 0)));

        // Stacked same-kind trapdoors are NOT door
        // halves: powering the lower one must not
        // sync the upper one open.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0),
              BlockView::new("minecraft:oak_trapdoor")
                  .with_int("open_bit", 0));
        w.put((1, 65, 0),
              BlockView::new("minecraft:oak_trapdoor")
                  .with_int("open_bit", 0));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(open(&w, (1, 64, 0)));
        assert!(!open(&w, (1, 65, 0)),
                "upper trapdoor is its own device");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave16_rail {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.put((x, 63, z),
                             BlockView::new("minecraft:stone"));
                }
            }
        }
        fn rail(&mut self, pos: Pos, name: &str, dir: i64) {
            self.put(pos, BlockView::new(name)
                .with_int("rail_data_bit", 0)
                .with_int("rail_direction", dir));
        }
        fn powered(&self, pos: Pos) -> bool {
            self.block(0, pos).boolean("rail_data_bit", false)
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave16_rail_exits_table() {
        // Horizon powered_rail_find exits, Bedrock ids.
        assert_eq!(rail_power_exits(0),
                   &[((0, 0, -1), true), ((0, 0, 1), true)][..]);
        assert_eq!(rail_power_exits(1),
                   &[((-1, 0, 0), true), ((1, 0, 0), true)][..]);
        // Ascending: high exit one up, NO below check.
        assert_eq!(rail_power_exits(2),
                   &[((-1, 0, 0), true), ((1, 1, 0), false)][..]);
        assert_eq!(rail_power_exits(3),
                   &[((1, 0, 0), true), ((-1, 1, 0), false)][..]);
        assert_eq!(rail_power_exits(4),
                   &[((0, 0, 1), true), ((0, 1, -1), false)][..]);
        assert_eq!(rail_power_exits(5),
                   &[((0, 0, -1), true), ((0, 1, 1), false)][..]);
        // Curves/corrupt conduct nowhere, never leak.
        for dir in [6, 7, 8, 9, -1, 99] {
            assert!(rail_power_exits(dir).is_empty(), "dir {dir}");
            assert!(!rail_directions_conduct(1, dir));
            assert!(!rail_directions_conduct(dir, 0));
        }
        assert!(rail_directions_conduct(1, 2));
        assert!(rail_directions_conduct(3, 1));
        assert!(rail_directions_conduct(0, 5));
        assert!(!rail_directions_conduct(1, 0));
        assert!(!rail_directions_conduct(2, 4));
    }

    #[test]
    fn bh_wave16_rail_power_stays_on_its_axis() {
        // EW line x=1..3 powered by the lever; NS rails
        // beside the line and an activator beside a
        // golden rail must stay unpowered (the old
        // all-directions flood powered all of them).
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        for x in 1..=3 {
            w.rail((x, 64, 0), "minecraft:golden_rail", 1);
        }
        w.rail((2, 64, 1), "minecraft:golden_rail", 0);
        w.rail((2, 64, -1), "minecraft:golden_rail", 0);
        w.rail((3, 64, 1), "minecraft:activator_rail", 0);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        for x in 1..=3 {
            assert!(w.powered((x, 64, 0)), "line x={x}");
        }
        assert!(!w.powered((2, 64, 1)), "perpendicular north");
        assert!(!w.powered((2, 64, -1)), "perpendicular south");
        assert!(!w.powered((3, 64, 1)), "activator beside golden");
        // Lever off: the whole line drops, nothing stuck.
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        for x in 1..=3 {
            assert!(!w.powered((x, 64, 0)), "off x={x}");
        }
    }

    #[test]
    fn bh_wave16_rail_axis_mismatch_breaks_the_chain() {
        // A north-south rail sitting IN an east-west
        // line does not conduct, and the EW rail beyond
        // it gets nothing through it.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.rail((1, 64, 0), "minecraft:golden_rail", 1);
        w.rail((2, 64, 0), "minecraft:golden_rail", 1);
        w.rail((3, 64, 0), "minecraft:golden_rail", 0);
        w.rail((4, 64, 0), "minecraft:golden_rail", 1);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(w.powered((1, 64, 0)) && w.powered((2, 64, 0)));
        assert!(!w.powered((3, 64, 0)), "perpendicular in line");
        assert!(!w.powered((4, 64, 0)), "beyond the break");
    }

    #[test]
    fn bh_wave16_rail_slope_chain_and_no_float_leak() {
        // Flat -> ascending east -> flat one up -> flat:
        // the diagonal slope step must conduct (and be
        // collected), while a rail floating one above
        // the upper track stays unpowered.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.rail((1, 64, 0), "minecraft:golden_rail", 1);
        w.rail((2, 64, 0), "minecraft:golden_rail", 2);
        w.rail((3, 65, 0), "minecraft:golden_rail", 1);
        w.rail((4, 65, 0), "minecraft:golden_rail", 1);
        w.rail((4, 66, 0), "minecraft:golden_rail", 1);
        w.rail((5, 66, 0), "minecraft:golden_rail", 1);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(w.powered((1, 64, 0)), "flat seed");
        assert!(w.powered((2, 64, 0)), "ascending");
        assert!(w.powered((3, 65, 0)), "top of slope");
        assert!(w.powered((4, 65, 0)), "upper flat");
        assert!(!w.powered((4, 66, 0)), "floating above track");
        assert!(!w.powered((5, 66, 0)), "floating chain");
    }

    #[test]
    fn bh_wave41_stack_neighbours_keep_rail_and_wire_reach() {
        // Regression for the allocation-free collect /
        // rail-propagation buffers: the exact reach of
        // both paths must be unchanged. A directly fed
        // rail chain powers 8 rails beyond the seed
        // and stops; a wire still climbs diagonally
        // onto a block at seed - 1.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        for x in 1..=11 {
            w.rail((x, 64, 0), "minecraft:golden_rail", 1);
        }
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        for x in 1..=9 {
            assert!(w.powered((x, 64, 0)), "rail x={x}");
        }
        assert!(!w.powered((10, 64, 0)), "past the 8-step reach");
        assert!(!w.powered((11, 64, 0)), "past the 8-step reach");

        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0),
              BlockView::new("minecraft:redstone_wire"));
        w.put((2, 64, 0), BlockView::new("minecraft:stone"));
        w.put((2, 65, 0),
              BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        assert_eq!(rs.wire_power(0, (2, 65, 0)), 14);
    }

    #[test]
    fn bh_wave18_source_signal_dies_with_its_block() {
        // Owner table: only set_source kinds carry
        // the override, never stone/torch/diode.
        assert!(source_signal_owner("target"));
        assert!(source_signal_owner("stone_button"));
        assert!(source_signal_owner(
            "light_weighted_pressure_plate"));
        assert!(!source_signal_owner("stone"));
        assert!(!source_signal_owner("redstone_torch"));
        assert!(!source_signal_owner("powered_repeater"));
        assert!(!source_signal_owner("air"));
        // Powered target feeds the wire; breaking it
        // and putting stone there must not leave the
        // stone emitting the target's signal (the
        // old source_out returned the override for
        // every kind, held sources forever).
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), BlockView::new("minecraft:target"));
        w.put((1, 64, 0),
              BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (0, 64, 0), 10, 0, 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 10);
        w.put((0, 64, 0), BlockView::new("minecraft:stone"));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0,
                   "stone must not inherit target signal");
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), -1);
        // Direct source->source swap (no air notify
        // between): the tripwire hook must not
        // inherit the target's held signal either.
        w.put((0, 64, 0), BlockView::new("minecraft:target"));
        rs.set_source(&mut w, 0, (0, 64, 0), 10, 0, 2, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 10);
        w.put((0, 64, 0),
              BlockView::new("minecraft:tripwire_hook"));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 3, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0,
                   "tripwire must not inherit target signal");
    }

    #[test]
    fn bh_wave18_lamp_off_gets_full_delay_after_repower() {
        // Drop at t=10 (off due 14), power back at
        // 12, drop again at 13: the lamp must stay
        // lit until 17, not inherit the t=14
        // deadline from the first drop.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0),
              BlockView::new("minecraft:redstone_lamp"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(w.block(0, (1, 64, 0)).name,
                   "minecraft:lit_redstone_lamp");
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        w.put((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 12, &mut fx);
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 13, &mut fx);
        rs.tick(&mut w, 14, &TickCtx::default(), &mut fx);
        assert_eq!(w.block(0, (1, 64, 0)).name,
                   "minecraft:lit_redstone_lamp",
                   "first drop's deadline must be dead");
        rs.tick(&mut w, 16, &TickCtx::default(), &mut fx);
        assert_eq!(w.block(0, (1, 64, 0)).name,
                   "minecraft:lit_redstone_lamp");
        rs.tick(&mut w, 17, &TickCtx::default(), &mut fx);
        assert_eq!(w.block(0, (1, 64, 0)).name,
                   "minecraft:redstone_lamp",
                   "full 4 ticks after the second drop");
    }

    #[test]
    fn bh_wave18_triggered_dispenser_does_not_refire() {
        // Already-triggered powered dispenser, fresh
        // engine (chunk reload): no refire. A real
        // off->on edge afterwards fires at +4.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0),
              BlockView::new("minecraft:dispenser")
                  .with_int("triggered_bit", 1));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 10, &TickCtx::default(), &mut fx);
        assert_eq!(fx.iter().filter(|e| matches!(
            e, Effect::Dispense { .. })).count(), 0,
            "already triggered: no phantom fire");
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 20, &mut fx);
        assert!(!w.block(0, (1, 64, 0))
            .boolean("triggered_bit", false));
        w.put((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 30, &mut fx);
        rs.tick(&mut w, 33, &TickCtx::default(), &mut fx);
        assert_eq!(fx.iter().filter(|e| matches!(
            e, Effect::Dispense { .. })).count(), 0);
        rs.tick(&mut w, 34, &TickCtx::default(), &mut fx);
        assert_eq!(fx.iter().filter(|e| matches!(
            e, Effect::Dispense { .. })).count(), 1,
            "real edge fires exactly once at +4");
    }

    #[test]
    fn bh_wave18_plate_expiry_never_writes_replacement() {
        // Plate powered, then silently replaced by
        // stone: hold expiry must not write a
        // `redstone_signal` state onto the stone,
        // and the wire depowers.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), BlockView::new(
            "minecraft:stone_pressure_plate"));
        w.put((1, 64, 0),
              BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.plate_update(&mut w, 0, (0, 64, 0), 1, 1, 0,
                        &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        w.put((0, 64, 0), BlockView::new("minecraft:stone"));
        rs.tick(&mut w, 25, &TickCtx::default(), &mut fx);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), -1,
            "replacement stone gains no signal state");
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        // Occupancy reported for the stone cell is
        // likewise inert.
        rs.plate_update(&mut w, 0, (0, 64, 0), 1, 1, 30,
                        &mut fx);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), -1);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
    }
    #[test]
    fn bh_wave19_replacement_device_edge_fires() {
        // Owner families: in-place renames keep the
        // previous input, other kinds do not.
        assert_eq!(input_power_owner("lit_redstone_lamp"),
                   "redstone_lamp");
        assert_eq!(input_power_owner("unlit_redstone_torch"),
                   "redstone_torch");
        assert_eq!(input_power_owner("powered_repeater"),
                   "repeater");
        assert_eq!(input_power_owner("unpowered_comparator"),
                   "comparator");
        assert_eq!(input_power_owner("dispenser"), "dispenser");
        assert_eq!(input_power_owner("tnt"), "tnt");
        // Powered lamp replaced directly by an
        // untriggered dispenser: Horizon
        // dispenser_neighbor_changed fires on
        // trigger && !triggered at +4. The old
        // cached prev>0 (the lamp's) suppressed it.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0),
              BlockView::new("minecraft:redstone_lamp"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(w.block(0, (1, 64, 0)).name,
                   "minecraft:lit_redstone_lamp");
        w.put((1, 64, 0),
              BlockView::new("minecraft:dispenser")
                  .with_int("triggered_bit", 0));
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 10, &mut fx);
        assert!(w.block(0, (1, 64, 0))
            .boolean("triggered_bit", false));
        rs.tick(&mut w, 13, &TickCtx::default(), &mut fx);
        assert_eq!(fx.iter().filter(|e| matches!(
            e, Effect::Dispense { .. })).count(), 0);
        rs.tick(&mut w, 14, &TickCtx::default(), &mut fx);
        assert_eq!(fx.iter().filter(|e| matches!(
            e, Effect::Dispense { .. })).count(), 1,
            "replacement dispenser fires at +4");
        // Same-kind swap: fresh untriggered dispenser
        // for the triggered one, still powered --
        // canonical triggered_bit decides, fires again.
        w.put((1, 64, 0),
              BlockView::new("minecraft:dispenser")
                  .with_int("triggered_bit", 0));
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 20, &mut fx);
        rs.tick(&mut w, 24, &TickCtx::default(), &mut fx);
        assert_eq!(fx.iter().filter(|e| matches!(
            e, Effect::Dispense { .. })).count(), 2,
            "fresh untriggered dispenser fires again");
        // No re-notify refire while it stays triggered.
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 30, &mut fx);
        rs.tick(&mut w, 40, &TickCtx::default(), &mut fx);
        assert_eq!(fx.iter().filter(|e| matches!(
            e, Effect::Dispense { .. })).count(), 2);
        // Powered lamp -> TNT (via an air notify):
        // Horizon tnt_check is level-driven on
        // placement, so it primes exactly once; a
        // repeat notify of the same TNT does not
        // prime again (owner matches, prev > 0).
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0),
              BlockView::new("minecraft:redstone_lamp"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        w.put((1, 64, 0), BlockView::air());
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 5, &mut fx);
        w.put((1, 64, 0), BlockView::new("minecraft:tnt"));
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 10, &mut fx);
        assert_eq!(fx.iter().filter(|e| matches!(
            e, Effect::PrimeTnt { .. })).count(), 1,
            "TNT placed into power primes");
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 11, &mut fx);
        assert_eq!(fx.iter().filter(|e| matches!(
            e, Effect::PrimeTnt { .. })).count(), 1,
            "same TNT does not re-prime");
        // Powered lamp -> note block / impulse
        // command block: placement edge fires once.
        for (name, is_note) in [
            ("minecraft:noteblock", true),
            ("minecraft:command_block", false),
        ] {
            let mut w = W::default();
            w.floor();
            w.put((0, 64, 0), lever(true));
            w.put((1, 64, 0),
                  BlockView::new("minecraft:redstone_lamp"));
            let mut rs = RedstoneEngine::new();
            let mut fx = Vec::new();
            rs.on_block_changed(&mut w, 0, (0, 64, 0), 0,
                                &mut fx);
            w.put((1, 64, 0), BlockView::new(name));
            rs.on_block_changed(&mut w, 0, (1, 64, 0), 10,
                                &mut fx);
            let count = if is_note {
                fx.iter().filter(|e| matches!(
                    e, Effect::NotePlay { .. })).count()
            } else {
                fx.iter().filter(|e| matches!(
                    e, Effect::Custom {
                        payload: COMMAND_BLOCK_TRIGGER, ..
                    })).count()
            };
            assert_eq!(count, 1, "{name} placement edge");
            rs.on_block_changed(&mut w, 0, (1, 64, 0), 11,
                                &mut fx);
            let count2 = if is_note {
                fx.iter().filter(|e| matches!(
                    e, Effect::NotePlay { .. })).count()
            } else {
                fx.iter().filter(|e| matches!(
                    e, Effect::Custom {
                        payload: COMMAND_BLOCK_TRIGGER, ..
                    })).count()
            };
            assert_eq!(count2, 1, "{name} no refire");
        }
    }

}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave20_wire {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
        fn name(&self, pos: Pos) -> String {
            self.block(0, pos).name
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave20_wire_pointing_table() {
        // Straight line: points along its axis only;
        // the plain stone beside it attracts nothing.
        let mut w = W::default();
        w.floor();
        for x in 1..=3 {
            w.putn((x, 64, 0), "minecraft:redstone_wire");
        }
        w.putn((2, 64, 1), "minecraft:stone");
        assert!(wire_points_toward(&w, 0, (2, 64, 0), (1, 0, 0)));
        assert!(wire_points_toward(&w, 0, (2, 64, 0), (-1, 0, 0)));
        assert!(!wire_points_toward(&w, 0, (2, 64, 0), (0, 0, 1)),
                "no leak into plain side block");
        assert!(!wire_points_toward(&w, 0, (2, 64, 0), (0, 0, -1)));
        // Bedrock bend: lamp / piston beside the line
        // DO attract a connection (Java wire would not).
        w.putn((2, 64, 1), "minecraft:redstone_lamp");
        assert!(wire_points_toward(&w, 0, (2, 64, 0), (0, 0, 1)),
                "bedrock bend toward lamp");
        w.put((2, 64, -1), BlockView::new("minecraft:piston")
            .with_int("facing_direction", 5));
        assert!(wire_points_toward(&w, 0, (2, 64, 0), (0, 0, -1)),
                "bedrock bend toward piston");
        // Repeater side attracts nothing; its axis does.
        w.put((2, 64, 1),
              BlockView::new("minecraft:unpowered_repeater")
                  .with_str("minecraft:cardinal_direction",
                            "east"));
        assert!(!wire_points_toward(&w, 0, (2, 64, 0), (0, 0, 1)),
                "repeater side is not a connection");
        w.put((2, 64, 1),
              BlockView::new("minecraft:unpowered_repeater")
                  .with_str("minecraft:cardinal_direction",
                            "south"));
        assert!(wire_points_toward(&w, 0, (2, 64, 0), (0, 0, 1)),
                "repeater axis connects");
        // Observer: output side connects, observed
        // side does not.
        w.put((2, 64, 1), BlockView::new("minecraft:observer")
            .with_str("minecraft:facing_direction", "south"));
        assert!(wire_points_toward(&w, 0, (2, 64, 0), (0, 0, 1)),
                "observer output side");
        w.put((2, 64, 1), BlockView::new("minecraft:observer")
            .with_str("minecraft:facing_direction", "north"));
        assert!(!wire_points_toward(&w, 0, (2, 64, 0), (0, 0, 1)),
                "observer observed side");

        // End of line: one connection forms a straight
        // line through the wire, pointing into the
        // plain block ahead, not sideways.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 0), "minecraft:stone");
        assert!(wire_points_toward(&w, 0, (1, 64, 0), (1, 0, 0)));
        assert!(wire_points_toward(&w, 0, (1, 64, 0), (-1, 0, 0)));
        assert!(!wire_points_toward(&w, 0, (1, 64, 0), (0, 0, 1)));
        assert!(!wire_points_toward(&w, 0, (1, 64, 0), (0, 0, -1)));

        // Corner: only its two arms.
        let mut w = W::default();
        w.floor();
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 1), "minecraft:redstone_wire");
        assert!(wire_points_toward(&w, 0, (2, 64, 0), (-1, 0, 0)));
        assert!(wire_points_toward(&w, 0, (2, 64, 0), (0, 0, 1)));
        assert!(!wire_points_toward(&w, 0, (2, 64, 0), (1, 0, 0)));
        assert!(!wire_points_toward(&w, 0, (2, 64, 0), (0, 0, -1)));

        // Unconnected wire points all four ways
        // (Bedrock plus; no Java dot toggle).
        let mut w = W::default();
        w.floor();
        w.putn((5, 64, 0), "minecraft:redstone_wire");
        for d in DIRS4 {
            assert!(wire_points_toward(&w, 0, (5, 64, 0), d),
                    "plus arm {d:?}");
        }
        assert!(!wire_points_toward(&w, 0, (5, 64, 0), (0, 1, 0)));
    }

    #[test]
    fn bh_wave20_weak_through_conductor_not_into_wire() {
        // Dust pointing into stone weakly powers it:
        // the lamp beyond lights, and dies with the
        // lever (weak power is not sticky).
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        w.putn((3, 64, 0), "minecraft:stone");
        w.putn((4, 64, 0), "minecraft:redstone_lamp");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(w.name((4, 64, 0)),
                   "minecraft:lit_redstone_lamp",
                   "lamp beyond weakly powered stone");
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        rs.tick(&mut w, 14, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((4, 64, 0)), "minecraft:redstone_lamp");

        // But weak power never feeds wire: dust on
        // the far side of the stone stays dark, and
        // so does the lamp after it.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        w.putn((3, 64, 0), "minecraft:stone");
        w.putn((4, 64, 0), "minecraft:redstone_wire");
        w.putn((5, 64, 0), "minecraft:redstone_lamp");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 14);
        assert_eq!(rs.wire_power(0, (4, 64, 0)), 0,
                   "weak power does not jump into wire");
        assert_eq!(w.name((5, 64, 0)), "minecraft:redstone_lamp");

        // Weak power does not chain conductor to
        // conductor: dust points into stone A, stone
        // B beside A is not powered, so the repeater
        // behind B stays off.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        w.putn((3, 64, 0), "minecraft:stone");
        w.putn((3, 64, 1), "minecraft:stone");
        w.put((3, 64, 2),
              BlockView::new("minecraft:unpowered_repeater")
                  .with_str("minecraft:cardinal_direction",
                            "south")
                  .with_int("repeater_delay", 0));
        w.putn((3, 64, 3), "minecraft:redstone_lamp");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((3, 64, 2)),
                   "minecraft:unpowered_repeater",
                   "weak power does not chain through stone");
        assert_eq!(w.name((3, 64, 3)), "minecraft:redstone_lamp");
    }

    #[test]
    fn bh_wave20_side_block_no_leak_end_block_reads() {
        // Straight line beside a plain stone: a
        // repeater behind that stone reads nothing.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        for x in 1..=3 {
            w.putn((x, 64, 0), "minecraft:redstone_wire");
        }
        w.putn((2, 64, 1), "minecraft:stone");
        w.put((2, 64, 2),
              BlockView::new("minecraft:unpowered_repeater")
                  .with_str("minecraft:cardinal_direction",
                            "south")
                  .with_int("repeater_delay", 0));
        w.putn((2, 64, 3), "minecraft:redstone_lamp");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((2, 64, 2)),
                   "minecraft:unpowered_repeater",
                   "no side leak through plain block");
        assert_eq!(w.name((2, 64, 3)), "minecraft:redstone_lamp");

        // End of line pointing into the stone: the
        // repeater behind it reads the weak power.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 0), "minecraft:stone");
        w.put((3, 64, 0),
              BlockView::new("minecraft:unpowered_repeater")
                  .with_str("minecraft:cardinal_direction",
                            "east")
                  .with_int("repeater_delay", 0));
        w.putn((4, 64, 0), "minecraft:redstone_lamp");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((3, 64, 0)),
                   "minecraft:powered_repeater");
        assert_eq!(w.name((4, 64, 0)),
                   "minecraft:lit_redstone_lamp");
    }

    #[test]
    fn bh_wave20_dust_on_block_and_hopper_below() {
        // Dust on top of stone weakly powers the
        // stone: lamp beside the stone lights, lamp
        // above the dust does not.
        let mut w = W::default();
        w.floor();
        w.put((0, 65, 0), lever(true));
        w.putn((1, 65, 0), "minecraft:redstone_wire");
        w.putn((2, 65, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 0), "minecraft:stone");
        w.putn((3, 64, 0), "minecraft:redstone_lamp");
        w.putn((2, 66, 0), "minecraft:redstone_lamp");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 65, 0), 0, &mut fx);
        assert_eq!(w.name((3, 64, 0)),
                   "minecraft:lit_redstone_lamp",
                   "lamp beside dust-topped stone");
        assert_eq!(w.name((2, 66, 0)), "minecraft:redstone_lamp",
                   "lamp above dust stays dark");

        // Hopper directly under powered dust locks;
        // lever off unlocks it.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((1, 63, 0), "minecraft:hopper");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(w.block(0, (1, 63, 0))
            .boolean("toggle_bit", false),
            "hopper under dust locks");
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert!(!w.block(0, (1, 63, 0))
            .boolean("toggle_bit", false),
            "hopper unlocks with the lever");
    }

    #[test]
    fn bh_wave20_diode_does_not_read_through_air() {
        // Wire, air gap, repeater: the back cell is
        // air and holds no power, however hard the
        // wire points at the gap.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.put((3, 64, 0),
              BlockView::new("minecraft:unpowered_repeater")
                  .with_str("minecraft:cardinal_direction",
                            "east")
                  .with_int("repeater_delay", 0));
        w.putn((4, 64, 0), "minecraft:redstone_lamp");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        // Notify the repeater itself so its input is
        // actually evaluated against the air gap.
        rs.on_block_changed(&mut w, 0, (3, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        assert_eq!(w.name((3, 64, 0)),
                   "minecraft:unpowered_repeater");
        assert_eq!(w.name((4, 64, 0)), "minecraft:redstone_lamp");
    }
}

// BH wave21 canonical-device-state tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave21_device_state {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
        fn name(&self, pos: Pos) -> String {
            self.block(0, pos).name
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }
    fn bell_rings(fx: &[Effect]) -> usize {
        fx.iter().filter(|f| matches!(f,
            Effect::Sound { name, .. }
                if *name == "block.bell.hit")).count()
    }

    #[test]
    fn bh_wave21_bell_toggle_bit_is_canonical() {
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), BlockView::new("minecraft:bell")
            .with_int("toggle_bit", 0));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(w.block(0, (1, 64, 0))
            .boolean("toggle_bit", false),
            "powered bell syncs toggle_bit");
        assert_eq!(bell_rings(&fx), 1);
        // Recompute while still powered: no re-ring.
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1, &mut fx);
        assert_eq!(bell_rings(&fx), 1);
        // Power off clears the bit silently; the next
        // rising edge rings again.
        w.put((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert!(!w.block(0, (1, 64, 0))
            .boolean("toggle_bit", false));
        assert_eq!(bell_rings(&fx), 1);
        w.put((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 20, &mut fx);
        assert_eq!(bell_rings(&fx), 2);
        // Fresh engine, already-powered bell
        // (toggle_bit=1): no phantom ring.
        let mut rs2 = RedstoneEngine::new();
        let mut fx2 = Vec::new();
        rs2.recompute(&mut w, 0, (1, 64, 0), 30, &mut fx2);
        assert_eq!(bell_rings(&fx2), 0);
        assert!(w.block(0, (1, 64, 0))
            .boolean("toggle_bit", false));
    }

    #[test]
    fn bh_wave21_observer_powered_bit_syncs_to_pulse() {
        // Stale powered_bit=1, no pulse: clears on
        // recompute and drives nothing.
        let mut w = W::default();
        w.floor();
        w.put((1, 64, 0), BlockView::new("minecraft:observer")
            .with_str("minecraft:facing_direction", "west")
            .with_int("powered_bit", 1));
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        w.putn((3, 64, 0), "minecraft:redstone_lamp");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.recompute(&mut w, 0, (1, 64, 0), 0, &mut fx);
        assert!(!w.block(0, (1, 64, 0))
            .boolean("powered_bit", false),
            "stale observer powered_bit clears");
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        assert_eq!(w.name((3, 64, 0)), "minecraft:redstone_lamp");
        // A live placement pulse keeps its bit until
        // the pulse-off tick.
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 100, &mut fx);
        assert!(w.block(0, (1, 64, 0))
            .boolean("powered_bit", false));
        assert_eq!(w.name((3, 64, 0)),
                   "minecraft:lit_redstone_lamp");
        rs.tick(&mut w, 102, &TickCtx::default(), &mut fx);
        assert!(!w.block(0, (1, 64, 0))
            .boolean("powered_bit", false));
        rs.tick(&mut w, 106, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((3, 64, 0)), "minecraft:redstone_lamp");
    }

    #[test]
    fn bh_wave21_hook_and_detector_state_flip_honoured() {
        // Tripwire hook powered_bit flipped directly.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0),
              BlockView::new("minecraft:tripwire_hook")
                  .with_int("powered_bit", 1));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 0), "minecraft:redstone_lamp");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(w.block(0, (0, 64, 0))
            .boolean("powered_bit", false),
            "flipped hook bit is not overwritten to 0");
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        assert_eq!(w.name((2, 64, 0)),
                   "minecraft:lit_redstone_lamp");
        w.put((0, 64, 0),
              BlockView::new("minecraft:tripwire_hook")
                  .with_int("powered_bit", 0));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        rs.tick(&mut w, 14, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((2, 64, 0)), "minecraft:redstone_lamp");

        // Detector rail rail_data_bit flipped
        // directly, then an explicit set_source(0)
        // override still wins and clears it.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0),
              BlockView::new("minecraft:detector_rail")
                  .with_int("rail_data_bit", 1));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 0), "minecraft:redstone_lamp");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(w.block(0, (0, 64, 0))
            .boolean("rail_data_bit", false),
            "flipped detector bit is not overwritten");
        assert_eq!(w.name((2, 64, 0)),
                   "minecraft:lit_redstone_lamp");
        rs.set_source(&mut w, 0, (0, 64, 0), 0, 0, 10, &mut fx);
        assert!(!w.block(0, (0, 64, 0))
            .boolean("rail_data_bit", false));
        rs.tick(&mut w, 14, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((2, 64, 0)), "minecraft:redstone_lamp");
    }

    #[test]
    fn bh_wave21_daylight_drives_wire_on_placement() {
        // Noon: a just-placed detector (default
        // signal 0) lights its lamp on the placement
        // recompute, not at the 20-tick refresh.
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.tick(&mut w, 0, &TickCtx::default(), &mut fx);
        w.put((0, 64, 0),
              BlockView::new("minecraft:daylight_detector")
                  .with_int("redstone_signal", 0));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 0), "minecraft:redstone_lamp");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1, &mut fx);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), 15);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        assert_eq!(w.name((2, 64, 0)),
                   "minecraft:lit_redstone_lamp");
        // Midnight, inverted detector: same, from
        // the last tick's time.
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.tick(&mut w, 0, &TickCtx {
            time_of_day: 18000,
            raining: false,
            thundering: false,
        }, &mut fx);
        w.put((0, 64, 0), BlockView::new(
            "minecraft:daylight_detector_inverted")
            .with_int("redstone_signal", 0));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 0), "minecraft:redstone_lamp");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1, &mut fx);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), 15);
        assert_eq!(w.name((2, 64, 0)),
                   "minecraft:lit_redstone_lamp");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave22_comparator_schedule {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
        fn name(&self, pos: Pos) -> String {
            self.block(0, pos).name
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }
    fn comparator() -> BlockView {
        BlockView::new("minecraft:unpowered_comparator")
            .with_str("minecraft:cardinal_direction", "east")
            .with_int("output_subtract_bit", 0)
    }
    fn rig() -> (W, RedstoneEngine, Vec<Effect>) {
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.put((1, 64, 0), comparator());
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        (w, RedstoneEngine::new(), Vec::new())
    }
    fn flip(w: &mut W, rs: &mut RedstoneEngine,
            on: bool, now: u64, fx: &mut Vec<Effect>) {
        w.put((0, 64, 0), lever(on));
        rs.on_block_changed(w, 0, (0, 64, 0), now, fx);
    }

    #[test]
    fn bh_wave22_drop_and_return_fires_on_original_due() {
        // Rise scheduled at t=0 (due t=2); input drops
        // at t=1 and returns at t=1. Horizon keeps the
        // first scheduled tick, so the output lands at
        // t=2 -- cancelling on the drop restarted the
        // full delay and landed it at t=3.
        let (mut w, mut rs, mut fx) = rig();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        flip(&mut w, &mut rs, false, 1, &mut fx);
        flip(&mut w, &mut rs, true, 1, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15,
                   "return inside the delay fires at t=2");
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:powered_comparator");
    }

    #[test]
    fn bh_wave22_return_and_drop_fires_on_original_due() {
        // Symmetric fall: powered by t=2, turn-off
        // scheduled at t=10 (due t=12), input returns
        // and drops again at t=11. The turn-off still
        // fires at t=12, not a fresh delay later.
        let (mut w, mut rs, mut fx) = rig();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        flip(&mut w, &mut rs, false, 10, &mut fx);
        flip(&mut w, &mut rs, true, 11, &mut fx);
        flip(&mut w, &mut rs, false, 11, &mut fx);
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0,
                   "second drop fires at the original t=12");
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:unpowered_comparator");
    }

    #[test]
    fn bh_wave22_drop_that_stays_is_no_phantom_pulse() {
        // Rise scheduled at t=0, dropped at t=1 and
        // stays dropped: the t=2 refresh is a no-op,
        // and a later rise gets its own full delay
        // (no stale schedule left to fire early).
        let (mut w, mut rs, mut fx) = rig();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        flip(&mut w, &mut rs, false, 1, &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:unpowered_comparator");
        flip(&mut w, &mut rs, true, 3, &mut fx);
        rs.tick(&mut w, 4, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0,
                   "fresh rise still waits its delay");
        rs.tick(&mut w, 5, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:powered_comparator");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave24_relocate {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn name(&self, pos: Pos) -> String {
            self.block(0, pos).name
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }
    fn piston(sticky: bool) -> BlockView {
        BlockView::new(if sticky {
            "minecraft:sticky_piston"
        } else {
            "minecraft:piston"
        })
        .with_int("facing_direction", 5)
    }
    fn customs(fx: &[Effect]) -> Vec<&Effect> {
        fx.iter().filter(|e| matches!(
            e, Effect::Custom { .. })).collect()
    }

    #[test]
    fn bh_wave24_container_table_is_pushable_subset() {
        for yes in ["chest", "trapped_chest", "barrel",
                    "furnace", "lit_furnace",
                    "blast_furnace", "smoker",
                    "brewing_stand", "hopper",
                    "dispenser", "dropper", "anvil",
                    "chipped_anvil", "stonecutter",
                    "cartography_table", "loom",
                    "smithing_table", "lectern",
                    "chiseled_bookshelf", "crafter",
                    "crafting_table"] {
            assert!(is_piston_container_block(yes), "{yes}");
            assert!(!piston_immovable(yes), "{yes}");
            assert!(!piston_breakable(yes), "{yes}");
        }
        // Immovable / breakable container kinds and
        // plain blocks never relocate.
        for no in ["ender_chest", "enchanting_table",
                   "beacon", "grindstone", "jukebox",
                   "shulker_box", "red_shulker_box",
                   "oak_sign", "bed", "red_banner",
                   "decorated_pot", "campfire", "stone",
                   "piston", "observer", "air"] {
            assert!(!is_piston_container_block(no), "{no}");
        }
    }

    #[test]
    fn bh_wave24_chest_chain_relocates_as_one_batch() {
        // Piston -> chest -> chest -> stone, east.
        let mut w = W::default();
        w.put((0, 64, 0), piston(false));
        w.putn((1, 64, 0), "minecraft:chest");
        w.putn((2, 64, 0), "minecraft:trapped_chest");
        w.putn((3, 64, 0), "minecraft:stone");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        let view = w.block(0, (0, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (0, 64, 0),
                              &view, true, &mut fx));
        assert_eq!(w.name((2, 64, 0)), "minecraft:chest");
        assert_eq!(w.name((3, 64, 0)),
                   "minecraft:trapped_chest");
        // Stone emits no relocate; both chests do,
        // one batch, before any RedstoneNotify.
        let recs = rs.pending_piston_container_relocates();
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].batch, recs[1].batch);
        assert_ne!(recs[0].batch, 0);
        assert_eq!((recs[0].from, recs[0].to),
                   ((1, 64, 0), (2, 64, 0)));
        assert_eq!((recs[1].from, recs[1].to),
                   ((2, 64, 0), (3, 64, 0)));
        assert_eq!(recs[0].block.as_deref(), Some("chest"));
        assert_eq!(recs[1].block.as_deref(),
                   Some("trapped_chest"));
        assert_eq!(customs(&fx).len(), 2);
        let last_custom = fx.iter().rposition(|e| matches!(
            e, Effect::Custom { .. })).unwrap();
        let first_notify = fx.iter().position(|e| matches!(
            e, Effect::RedstoneNotify { .. })).unwrap();
        assert!(last_custom < first_notify,
                "relocate precedes recompute notifies");
        // Effects-only decode sees the same batch.
        let batches = piston_container_relocate_batches(&fx);
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].len(), 2);
        assert_eq!(batches[0][0].to, (2, 64, 0));
        assert_eq!(batches[0][0].block, None);
        // Chain-safe rekey: contents shift intact,
        // neither chest overwrites the other.
        let mut map: Map<(i32, Pos), &str> = Map::new();
        map.insert((0, (1, 64, 0)), "chest-contents");
        map.insert((0, (2, 64, 0)), "trapped-contents");
        let taken = rs.take_piston_container_relocates();
        assert!(rs.pending_piston_container_relocates()
            .is_empty());
        let displaced =
            apply_piston_container_relocates(&mut map, &taken);
        assert!(displaced.is_empty());
        assert_eq!(map.get(&(0, (2, 64, 0))),
                   Some(&"chest-contents"));
        assert_eq!(map.get(&(0, (3, 64, 0))),
                   Some(&"trapped-contents"));
        assert!(!map.contains_key(&(0, (1, 64, 0))));
    }

    #[test]
    fn bh_wave24_pull_and_blocked_and_no_expiry() {
        // Container-free move consumes no batch id.
        let mut w = W::default();
        w.put((0, 64, 0), piston(true));
        w.putn((1, 64, 0), "minecraft:stone");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        let view = w.block(0, (0, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (0, 64, 0),
                              &view, true, &mut fx));
        assert!(rs.pending_piston_container_relocates()
            .is_empty());
        assert!(customs(&fx).is_empty());
        // Sticky pull of a furnace two cells out:
        // travel west (facing 4), batch 1.
        w.putn((2, 64, 0), "minecraft:furnace");
        let view = w.block(0, (0, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (0, 64, 0),
                              &view, false, &mut fx));
        assert_eq!(w.name((1, 64, 0)), "minecraft:furnace");
        let recs = rs.pending_piston_container_relocates();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].batch, 1);
        assert_eq!((recs[0].from, recs[0].to, recs[0].dir),
                   ((2, 64, 0), (1, 64, 0), (-1, 0, 0)));
        assert_eq!(recs[0].facing, 4);
        // Unclaimed relocates never expire in tick.
        rs.tick(&mut w, 10_000, &TickCtx::default(),
                &mut fx);
        assert_eq!(rs.pending_piston_container_relocates()
            .len(), 1);
        // Blocked: chest against obsidian, and an
        // immovable ender chest -- no move, no
        // record, no Custom.
        for front in ["minecraft:chest",
                      "minecraft:ender_chest"] {
            let mut w = W::default();
            w.put((0, 64, 0), piston(false));
            w.putn((1, 64, 0), front);
            w.putn((2, 64, 0), "minecraft:obsidian");
            let mut rs = RedstoneEngine::new();
            let mut fx = Vec::new();
            let view = w.block(0, (0, 64, 0));
            assert!(!rs.piston_set(&mut w, 0, (0, 64, 0),
                                   &view, true, &mut fx),
                    "{front}");
            assert!(rs.pending_piston_container_relocates()
                .is_empty(), "{front}");
            assert!(customs(&fx).is_empty(), "{front}");
        }
    }

    #[test]
    fn bh_wave24_decode_batches_and_stale_destination() {
        // Only payload 0..=5 decodes; command-block
        // and out-of-range payloads do not.
        for payload in [COMMAND_BLOCK_TRIGGER, 6, -1] {
            assert!(PistonContainerRelocate::from_effect(
                &Effect::Custom {
                    dim: 0, pos: (0, 64, 0), payload,
                }).is_none(), "{payload}");
        }
        let rec = PistonContainerRelocate::from_effect(
            &Effect::Custom {
                dim: 1, pos: (3, 70, 3), payload: 1,
            }).unwrap();
        assert_eq!((rec.to, rec.dir), ((3, 71, 3), (0, 1, 0)));
        assert_eq!(rec.to_effect(), Effect::Custom {
            dim: 1, pos: (3, 70, 3), payload: 1,
        });
        // A non-relocate effect ends the batch.
        let fx = vec![
            Effect::Custom { dim: 0, pos: (1, 64, 0),
                             payload: 5 },
            Effect::Custom { dim: 0, pos: (2, 64, 0),
                             payload: 5 },
            Effect::Sound { dim: 0, pos: (0, 64, 0),
                            name: "tile.piston.out" },
            Effect::Custom { dim: 0, pos: (5, 64, 0),
                             payload: 5 },
        ];
        let batches = piston_container_relocate_batches(&fx);
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0].len(), 2);
        assert_eq!(batches[1].len(), 1);
        // Stale destination is returned, missing
        // source materialises nothing, fixup runs.
        let batch = vec![
            PistonContainerRelocate {
                dim: 0, from: (1, 64, 0), to: (2, 64, 0),
                dir: (1, 0, 0), facing: 5,
                block: Some("chest".into()), batch: 7,
            },
            PistonContainerRelocate {
                dim: 0, from: (9, 64, 0), to: (10, 64, 0),
                dir: (1, 0, 0), facing: 5,
                block: Some("hopper".into()), batch: 7,
            },
        ];
        let mut map: Map<(i32, Pos), (Pos, &str)> =
            Map::new();
        map.insert((0, (1, 64, 0)),
                   ((1, 64, 0), "moved"));
        map.insert((0, (2, 64, 0)),
                   ((2, 64, 0), "stale"));
        let displaced = apply_piston_container_relocates_with(
            &mut map, &batch,
            |v, rec| v.0 = rec.to);
        assert_eq!(displaced,
                   vec![((0, (2, 64, 0)),
                         ((2, 64, 0), "stale"))]);
        assert_eq!(map.get(&(0, (2, 64, 0))),
                   Some(&((2, 64, 0), "moved")));
        assert!(!map.contains_key(&(0, (10, 64, 0))),
                "missing source invents no entity");
    }
}

// BH wave25 plate-check-cadence tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave25_plate_cadence {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }
    fn rig(plate: &str) -> (W, RedstoneEngine, Vec<Effect>) {
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), BlockView::new(plate)
            .with_int("redstone_signal", 0));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        (w, RedstoneEngine::new(), Vec::new())
    }

    #[test]
    fn bh_wave25_step_off_mid_window_clears_at_press_check() {
        // Press at t=0, occupancy re-reported every
        // tick to t=18, then the entity steps off.
        // Horizon clears at the t=20 check; the old
        // report-anchored hold kept it powered to
        // t=38.
        let (mut w, mut rs, mut fx) =
            rig("minecraft:stone_pressure_plate");
        for t in 0..=18 {
            rs.plate_update(&mut w, 0, (0, 64, 0),
                            1, 1, t, &mut fx);
        }
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        rs.tick(&mut w, 19, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15,
                   "still inside the press window");
        rs.tick(&mut w, 20, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0,
                   "clears at the anchored t=20 check");
    }

    #[test]
    fn bh_wave25_held_plate_reanchors_without_flicker() {
        // Occupied through the check: tick runs
        // before the t=20 report (coordinator
        // order), so the plate must not clear at
        // t=20; the t=20 report re-anchors to t=40,
        // and stepping off at t=25 clears at t=40.
        let (mut w, mut rs, mut fx) =
            rig("minecraft:stone_pressure_plate");
        for t in 0..=19 {
            rs.plate_update(&mut w, 0, (0, 64, 0),
                            1, 1, t, &mut fx);
        }
        rs.tick(&mut w, 20, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15,
                   "no flicker before the t=20 report");
        for t in 20..=25 {
            rs.plate_update(&mut w, 0, (0, 64, 0),
                            1, 1, t, &mut fx);
        }
        rs.tick(&mut w, 39, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        rs.tick(&mut w, 40, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0,
                   "second window anchored at t=20");
    }

    #[test]
    fn bh_wave25_weighted_strength_waits_for_check() {
        // Light weighted plate: 1 entity = signal 1
        // at the press; 15 entities arriving at t=5
        // do not raise it until the t=10 check,
        // where the latest count applies and the
        // next check anchors at t=20.
        let (mut w, mut rs, mut fx) =
            rig("minecraft:light_weighted_pressure_plate");
        rs.plate_update(&mut w, 0, (0, 64, 0),
                        1, 1, 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 1);
        for t in 5..=9 {
            rs.plate_update(&mut w, 0, (0, 64, 0),
                            15, 15, t, &mut fx);
        }
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 1,
                   "mid-window count does not apply early");
        rs.tick(&mut w, 10, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 1,
                   "no flicker before the t=10 report");
        rs.plate_update(&mut w, 0, (0, 64, 0),
                        15, 15, 10, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15,
                   "check applies the latest count");
        rs.tick(&mut w, 20, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0,
                   "empty at the t=20 check clears");
    }
}

// BH wave26 attached-face strong-power tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave26_attached_strong {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave26_hook_strongly_powers_attached_wall_only() {
        // Hook facing east (direction=3, string runs
        // east), wall/conductor west, wire behind
        // the wall: strong power feeds it 15. The
        // old strong_into had no hook arm, so this
        // wire read 0.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0),
              BlockView::new("minecraft:tripwire_hook")
                  .with_int("direction", 3)
                  .with_int("powered_bit", 1));
        w.putn((-1, 64, 0), "minecraft:stone");
        w.putn((-2, 64, 0), "minecraft:redstone_wire");
        // String-side conductor + wire beyond it:
        // weak only, must stay 0 (no through leak).
        w.putn((1, 64, 0), "minecraft:stone");
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (-2, 64, 0)), 15,
                   "attached wall is strongly powered");
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0,
                   "string side is weak only");
        // Unpowered hook: attached wire drops.
        w.put((0, 64, 0),
              BlockView::new("minecraft:tripwire_hook")
                  .with_int("direction", 3)
                  .with_int("powered_bit", 0));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1, &mut fx);
        assert_eq!(rs.wire_power(0, (-2, 64, 0)), 0);
        // Offset table: facing -> support opposite.
        for (dir, want) in [(0, (0, 0, -1)),
                            (1, (1, 0, 0)),
                            (2, (0, 0, 1)),
                            (3, (-1, 0, 0))] {
            let v = BlockView::new("minecraft:tripwire_hook")
                .with_int("direction", dir);
            assert_eq!(tripwire_hook_attached_offset(&v),
                       want, "direction {dir}");
        }
    }

    #[test]
    fn bh_wave26_lightning_rod_strongly_powers_support_only() {
        // Rod pointing up (facing_direction=1),
        // support stone below, wire beside the
        // support: struck pulse (Horizon 8 ticks)
        // strongly powers the support, wire reads
        // 15, then expiry drops it.
        let mut w = W::default();
        w.floor();
        w.put((0, 65, 0),
              BlockView::new("minecraft:lightning_rod")
                  .with_int("facing_direction", 1));
        w.putn((0, 64, 0), "minecraft:stone");
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (0, 65, 0), 15, 8, 0,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15,
                   "support is strongly powered");
        rs.tick(&mut w, 8, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0,
                   "pulse expiry depowers the support");
        // Rod pointing east: attached face is west;
        // a conductor east of it is weak only.
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0),
              BlockView::new("minecraft:lightning_rod")
                  .with_int("facing_direction", 5));
        w.putn((-1, 64, 0), "minecraft:stone");
        w.putn((-2, 64, 0), "minecraft:redstone_wire");
        w.putn((1, 64, 0), "minecraft:stone");
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (0, 64, 0), 15, 8, 0,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (-2, 64, 0)), 15,
                   "west support strongly powered");
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0,
                   "pointing side is weak only");
        let v = BlockView::new("minecraft:lightning_rod")
            .with_int("facing_direction", 1);
        assert_eq!(lightning_rod_attached_offset(&v),
                   (0, -1, 0));
    }
}

// BH wave27 note-block above-cell tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave27_note_above {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }
    fn notes(fx: &[Effect]) -> Vec<&'static str> {
        fx.iter().filter_map(|e| match e {
            Effect::NotePlay { instrument, .. } =>
                Some(*instrument),
            _ => None,
        }).collect()
    }
    fn rig(above: Option<&str>)
        -> (W, RedstoneEngine, Vec<Effect>)
    {
        let mut w = W::default();
        w.floor();
        w.put((0, 64, 0), lever(true));
        w.putn((1, 64, 0), "minecraft:noteblock");
        if let Some(name) = above {
            w.putn((1, 65, 0), name);
        }
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0,
                            &mut fx);
        (w, rs, fx)
    }

    #[test]
    fn bh_wave27_non_solid_above_still_muffles() {
        // Horizon note_play: air above or a head,
        // else silent -- solidity never decides.
        for above in ["minecraft:stone",
                      "minecraft:redstone_wire",
                      "minecraft:redstone_torch",
                      "minecraft:white_carpet",
                      "minecraft:water",
                      "minecraft:snow_layer"] {
            let (_w, _rs, fx) = rig(Some(above));
            assert!(notes(&fx).is_empty(),
                    "{above} above muffles");
        }
        // Air above: instrument from below (stone
        // floor = basedrum), exactly once.
        let (_w, _rs, fx) = rig(None);
        assert_eq!(notes(&fx), vec!["basedrum"]);
    }

    #[test]
    fn bh_wave27_head_above_supplies_instrument() {
        // Head wins over the stone floor below: the
        // old arm played basedrum here.
        for (above, want) in [
            ("minecraft:zombie_head", "zombie"),
            ("minecraft:skeleton_skull", "skeleton"),
            ("minecraft:creeper_head", "creeper"),
            ("minecraft:dragon_head", "dragon"),
            ("minecraft:piglin_head", "piglin"),
            ("minecraft:player_head", "custom_head"),
        ] {
            let (_w, _rs, fx) = rig(Some(above));
            assert_eq!(notes(&fx), vec![want], "{above}");
        }
    }

    #[test]
    fn bh_wave27_click_cycles_pitch_even_muffled() {
        let (mut w, mut rs, _fx) =
            rig(Some("minecraft:stone"));
        // Muffled: silent, but the tune still cycles
        // (Horizon interact tunes, then note_play
        // decides audibility).
        assert!(rs.try_note_click(&w, 0, (1, 64, 0))
            .is_none());
        assert_eq!(rs.note_pitch(0, (1, 64, 0)), 1);
        // Head above: sounds with the head's own
        // instrument at the next pitch.
        w.putn((1, 65, 0), "minecraft:zombie_head");
        match rs.try_note_click(&w, 0, (1, 64, 0)) {
            Some(Effect::NotePlay {
                pitch, instrument, ..
            }) => assert_eq!((pitch, instrument),
                             (2, "zombie")),
            other => panic!("expected NotePlay, {other:?}"),
        }
        // Legacy click keeps its always-an-effect
        // contract (owed 6) with the same pitch /
        // instrument when audible.
        w.set_block(0, (1, 65, 0), &BlockView::air());
        match rs.note_click(&w, 0, (1, 64, 0)) {
            Effect::NotePlay { pitch, instrument, .. } =>
                assert_eq!((pitch, instrument),
                           (3, "basedrum")),
            other => panic!("expected NotePlay, {other:?}"),
        }
    }

    #[test]
    fn bh_wave27_note_play_instrument_table() {
        assert_eq!(note_play_instrument("air", "stone"),
                   Some("basedrum"));
        assert_eq!(note_play_instrument("cave_air",
                                        "oak_planks"),
                   Some("bass"));
        assert_eq!(note_play_instrument("zombie_head",
                                        "stone"),
                   Some("zombie"));
        assert_eq!(note_play_instrument("redstone_wire",
                                        "stone"),
                   None);
        assert!(!note_blocked_above("air", false));
        assert!(!note_blocked_above("zombie_head", true));
        assert!(note_blocked_above("white_carpet", false));
        assert!(note_blocked_above("stone", true));
    }
}

// BH wave28 jukebox-source tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave28_jukebox {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
        disc: Option<i32>,
    }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
        fn comparator_input(&self, _dim: i32, pos: Pos)
            -> Option<i32>
        {
            if pos == (0, 64, 0) { self.disc } else { None }
        }
    }
    fn diode(name: &str) -> BlockView {
        BlockView::new(name)
            .with_str("minecraft:cardinal_direction", "east")
    }

    #[test]
    fn bh_wave28_playing_powers_wire_weak_only() {
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:jukebox");
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        // Conductor west + wire behind it: weak only,
        // no through-block leak.
        w.putn((-1, 64, 0), "minecraft:stone");
        w.putn((-2, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (0, 64, 0),
                      jukebox_signal(true), 8, 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15,
                   "playing jukebox powers adjacent wire");
        assert_eq!(rs.wire_power(0, (-2, 64, 0)), 0,
                   "weak only: nothing through the stone");
        // Live-only: no invented power state written.
        assert_eq!(w.block(0, (0, 64, 0))
                       .int("redstone_signal", -1), -1);
        // Track ends: pulse expiry depowers.
        rs.tick(&mut w, 8, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        // Replay, then eject clears early.
        rs.set_source(&mut w, 0, (0, 64, 0),
                      jukebox_signal(true), 100, 10, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        rs.set_source(&mut w, 0, (0, 64, 0),
                      jukebox_signal(false), 0, 11, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0,
                   "eject clears the playing signal");
        // Hopper below a playing jukebox is locked
        // (mechanism component reads the weak 15).
        let mut w = W::default();
        w.floor();
        w.putn((0, 65, 0), "minecraft:jukebox");
        w.putn((0, 64, 0), "minecraft:hopper");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (0, 65, 0), 15, 100, 0,
                      &mut fx);
        assert_eq!(rs.input_power(0, (0, 64, 0)), 15);
    }

    #[test]
    fn bh_wave28_repeater_reads_playing_comparator_disc() {
        // Repeater behind the jukebox reads the
        // playing 15 (and drops after eject + delay).
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:jukebox");
        w.put((1, 64, 0),
              diode("minecraft:unpowered_repeater"));
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (0, 64, 0), 15, 100, 0,
                      &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        rs.set_source(&mut w, 0, (0, 64, 0), 0, 0, 3,
                      &mut fx);
        rs.tick(&mut w, 5, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        // Comparator reads the stored disc's strength
        // (3), before and during playback -- never
        // the playing 15.
        let mut w = W::default();
        w.floor();
        w.disc = Some(3);
        w.putn((0, 64, 0), "minecraft:jukebox");
        w.put((1, 64, 0),
              diode("minecraft:unpowered_comparator"));
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0,
                            &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 3,
                   "stored disc reads even when silent");
        rs.set_source(&mut w, 0, (0, 64, 0), 15, 100, 3,
                      &mut fx);
        rs.tick(&mut w, 5, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 3,
                   "playing 15 never overrides disc reading");
    }

    #[test]
    fn bh_wave28_jukebox_source_tables_and_wire_bend() {
        assert!(is_source("jukebox"));
        assert!(source_signal_owner("jukebox"));
        assert!(source_power_is_live_only("jukebox"));
        assert_eq!(jukebox_signal(true), 15);
        assert_eq!(jukebox_signal(false), 0);
        // Wire bends toward the jukebox (power
        // component); with a north-south line through
        // it, the east arm stays unpointed.
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:jukebox");
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((1, 64, -1), "minecraft:redstone_wire");
        w.putn((1, 64, 1), "minecraft:redstone_wire");
        assert!(wire_points_toward(&w, 0, (1, 64, 0),
                                   (-1, 0, 0)));
        assert!(!wire_points_toward(&w, 0, (1, 64, 0),
                                    (1, 0, 0)));
    }
}

// BH wave29 set-source lifecycle tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave29_set_source {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
    }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave29_held_and_clear_cancel_stale_expiry() {
        // Pulse, then held: the old due tick must
        // not kill the held source.
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:target");
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (0, 64, 0), 10, 8, 0,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 10);
        rs.set_source(&mut w, 0, (0, 64, 0), 10, 0, 2,
                      &mut fx);
        rs.tick(&mut w, 8, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 10,
                   "held set survives the old expiry");
        // Pulse, clear, held reinsert (jukebox
        // eject shape): same rule.
        rs.set_source(&mut w, 0, (0, 64, 0), 12, 8, 20,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 12);
        rs.set_source(&mut w, 0, (0, 64, 0), 0, 0, 22,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        rs.set_source(&mut w, 0, (0, 64, 0), 9, 0, 23,
                      &mut fx);
        rs.tick(&mut w, 28, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 9,
                   "clear-then-held survives old expiry");
        // A negative signal is a clear, and arms
        // no expiry of its own.
        rs.set_source(&mut w, 0, (0, 64, 0), -5, 8, 30,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        rs.set_source(&mut w, 0, (0, 64, 0), 7, 0, 31,
                      &mut fx);
        rs.tick(&mut w, 40, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 7);
    }

    #[test]
    fn bh_wave29_button_bit_is_canonical() {
        let button = |pressed: i64| {
            BlockView::new("minecraft:stone_button")
                .with_int("facing_direction", 5)
                .with_int("button_pressed_bit", pressed)
        };
        let mut w = W::default();
        w.floor();
        w.putn((-1, 64, 0), "minecraft:stone");
        w.put((0, 64, 0), button(1));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0,
                            &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        // Explicit clear flips the bit and depowers
        // (before: state fallback kept it at 15).
        rs.set_source(&mut w, 0, (0, 64, 0), 0, 0, 1,
                      &mut fx);
        assert_eq!(w.block(0, (0, 64, 0))
                       .int("button_pressed_bit", -1), 0);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        // A later hand press wins over the stale
        // explicit-0 override.
        w.put((0, 64, 0), button(1));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 2,
                            &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15,
                   "hand press beats stale clear");
        // Pulsed set, then held: bit and wire stay
        // past the old due tick.
        rs.set_source(&mut w, 0, (0, 64, 0), 15, 4, 5,
                      &mut fx);
        rs.set_source(&mut w, 0, (0, 64, 0), 15, 0, 6,
                      &mut fx);
        rs.tick(&mut w, 9, &TickCtx::default(), &mut fx);
        assert_eq!(w.block(0, (0, 64, 0))
                       .int("button_pressed_bit", -1), 1);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
    }

    #[test]
    fn bh_wave29_observer_window_is_canonical() {
        let mut w = W::default();
        w.floor();
        // Faces east (observed side), output west.
        w.put((0, 64, 0),
              BlockView::new("minecraft:observer")
                  .with_str("minecraft:facing_direction",
                            "east")
                  .with_int("powered_bit", 0));
        w.putn((-1, 64, 0), "minecraft:redstone_wire");
        w.putn((1, 64, 0), "minecraft:stone");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        // Pulsed set: bit and wire on, both off at
        // the due tick.
        rs.set_source(&mut w, 0, (0, 64, 0), 15, 4, 0,
                      &mut fx);
        assert_eq!(w.block(0, (0, 64, 0))
                       .int("powered_bit", -1), 1);
        assert_eq!(rs.wire_power(0, (-1, 64, 0)), 15);
        rs.tick(&mut w, 4, &TickCtx::default(), &mut fx);
        assert_eq!(w.block(0, (0, 64, 0))
                       .int("powered_bit", -1), 0);
        assert_eq!(rs.wire_power(0, (-1, 64, 0)), 0);
        // Held set has no expiry; clear ends it.
        rs.set_source(&mut w, 0, (0, 64, 0), 15, 0, 10,
                      &mut fx);
        rs.tick(&mut w, 100, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (-1, 64, 0)), 15);
        assert_eq!(w.block(0, (0, 64, 0))
                       .int("powered_bit", -1), 1);
        rs.set_source(&mut w, 0, (0, 64, 0), 0, 0, 101,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (-1, 64, 0)), 0);
        assert_eq!(w.block(0, (0, 64, 0))
                       .int("powered_bit", -1), 0);
        // A watched pulse after the clear still
        // fires (stale explicit 0 must not win),
        // and a clear ends that pulse early.
        w.putn((1, 64, 0), "minecraft:dirt");
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 110,
                            &mut fx);
        assert_eq!(rs.wire_power(0, (-1, 64, 0)), 15,
                   "watched pulse beats stale clear");
        rs.set_source(&mut w, 0, (0, 64, 0), 0, 0, 111,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (-1, 64, 0)), 0,
                   "clear ends a watched pulse");
        assert_eq!(w.block(0, (0, 64, 0))
                       .int("powered_bit", -1), 0);
        rs.tick(&mut w, 112, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (-1, 64, 0)), 0);
    }
}

// BH wave30 set-source identity tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave30_set_source_identity {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
    }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave30_non_owner_set_source_is_clear_only() {
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:target");
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (0, 64, 0), 10, 0, 0,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 10);
        // Break-clear feeder shape: the block is
        // already air when the clear arrives. It
        // depowers and stores no identity for air.
        w.put((0, 64, 0), BlockView::air());
        rs.set_source(&mut w, 0, (0, 64, 0), 0, 0, 1,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        assert!(!rs.source_signal
            .contains_key(&(0, (0, 64, 0))));
        assert!(!rs.source_kind
            .contains_key(&(0, (0, 64, 0))));
        // A jukebox placed there inherits nothing;
        // its own feeder set still works.
        w.putn((0, 64, 0), "minecraft:jukebox");
        rs.recompute(&mut w, 0, (0, 64, 0), 2, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        rs.set_source(&mut w, 0, (0, 64, 0),
                      jukebox_signal(true), 0, 3, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        // A pulsed report for a stone cell arms
        // nothing and writes no invented state.
        w.putn((0, 64, 0), "minecraft:stone");
        rs.set_source(&mut w, 0, (0, 64, 0), 15, 8, 10,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), -1);
        assert!(!rs.source_signal
            .contains_key(&(0, (0, 64, 0))));
        assert!(!rs.pending.iter().any(|p|
            p.kind == PendingKind::SourceOff
                && p.pos == (0, 64, 0)),
            "no expiry armed for a non-source");
        rs.tick(&mut w, 18, &TickCtx::default(), &mut fx);
        w.putn((0, 64, 0), "minecraft:target");
        rs.recompute(&mut w, 0, (0, 64, 0), 19, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0,
                   "replacement inherits no pulse");
    }

    #[test]
    fn bh_wave30_fallback_arms_keep_kind_identity() {
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:target");
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (0, 64, 0), 10, 0, 0,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 10);
        // Silent kind swap, no notify: the trapped
        // chest must not emit the target's signal
        // through its fallback arm.
        w.putn((0, 64, 0), "minecraft:trapped_chest");
        rs.recompute(&mut w, 0, (0, 64, 0), 1, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0,
                   "trapped chest inherits no target signal");
        for name in ["minecraft:lectern",
                     "minecraft:jukebox"] {
            let view = BlockView::new(name);
            assert_eq!(
                rs.source_out(0, (0, 64, 0), &view, 1),
                Some(0), "{name} inherits no target signal");
        }
        // The matching kind still drives normally.
        rs.set_source(&mut w, 0, (0, 64, 0), 6, 0, 2,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 6);
        rs.set_source(&mut w, 0, (0, 64, 0), 0, 0, 3,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
    }

    #[test]
    fn bh_wave30_daylight_is_clock_owned_not_set_source() {
        assert!(!source_signal_owner("daylight_detector"));
        assert!(!source_signal_owner(
            "daylight_detector_inverted"));
        let mut w = W::default();
        w.floor();
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        // Default tick context is noon (wave21 rig).
        rs.tick(&mut w, 0, &TickCtx::default(), &mut fx);
        w.put((0, 64, 0),
              BlockView::new("minecraft:daylight_detector")
                  .with_int("redstone_signal", 0));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1,
                            &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        // A clear cannot hold against the clock,
        // and stores no override pretending it can.
        rs.set_source(&mut w, 0, (0, 64, 0), 0, 0, 2,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), 15);
        assert!(!rs.source_signal
            .contains_key(&(0, (0, 64, 0))));
        rs.set_source(&mut w, 0, (0, 64, 0), 3, 8, 3,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        assert!(!rs.pending.iter().any(|p|
            p.kind == PendingKind::SourceOff
                && p.pos == (0, 64, 0)));
    }

    #[test]
    fn bh_wave30_plate_set_source_syncs_canonical() {
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:stone_pressure_plate");
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.plate_update(&mut w, 0, (0, 64, 0), 1, 1, 0,
                        &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        // Explicit clear beats the occupancy
        // fallback (before: wire stayed at 15).
        rs.set_source(&mut w, 0, (0, 64, 0), 0, 0, 1,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), 0);
        // Occupancy re-presses after the clear.
        rs.plate_update(&mut w, 0, (0, 64, 0), 1, 1, 2,
                        &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        // A held set survives the anchored
        // occupancy check (due at 22) untouched.
        rs.set_source(&mut w, 0, (0, 64, 0), 9, 0, 3,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 9);
        rs.tick(&mut w, 30, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 9,
                   "held plate survives occupancy check");
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), 9);
        rs.set_source(&mut w, 0, (0, 64, 0), 0, 0, 31,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        // A pulsed set expires to 0, canonical
        // plate signal included -- no revival.
        rs.set_source(&mut w, 0, (0, 64, 0), 12, 8, 40,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 12);
        rs.tick(&mut w, 48, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), 0);
        assert_eq!(rs.plate_signal
            .get(&(0, (0, 64, 0))), Some(&0));
    }
}

// BH wave31 live-only identity tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave31_live_only_identity {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
    }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave31_live_only_tables_and_fallback() {
        // The rod joins target/sculk/jukebox: no
        // Bedrock power state to persist in.
        for yes in ["target", "sculk_sensor",
                    "calibrated_sculk_sensor", "jukebox",
                    "lightning_rod"] {
            assert!(source_power_is_live_only(yes), "{yes}");
            assert!(source_signal_owner(yes), "{yes}");
        }
        // Owners with a canonical state / container
        // truth stay out of the live-only table.
        for no in ["lever", "tripwire_hook",
                   "detector_rail", "trapped_chest",
                   "lectern", "observer", "stone_button",
                   "stone_pressure_plate"] {
            assert!(!source_power_is_live_only(no), "{no}");
        }
        // No override at all: a plain 0 fallback,
        // never `None` (the only owners that did).
        let rs = RedstoneEngine::new();
        for name in ["minecraft:target",
                     "minecraft:sculk_sensor",
                     "minecraft:calibrated_sculk_sensor",
                     "minecraft:lightning_rod",
                     "minecraft:jukebox"] {
            let view = BlockView::new(name);
            assert_eq!(
                rs.source_out(0, (0, 64, 0), &view, 0),
                Some(0), "{name} with no override");
        }
        // A held target silently swapped for any
        // live-only kind: none inherits its signal
        // through a fallback arm.
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:target");
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (0, 64, 0), 10, 0, 0,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 10);
        for name in ["minecraft:sculk_sensor",
                     "minecraft:calibrated_sculk_sensor",
                     "minecraft:lightning_rod",
                     "minecraft:jukebox"] {
            let view = BlockView::new(name);
            assert_eq!(
                rs.source_out(0, (0, 64, 0), &view, 1),
                Some(0), "{name} inherits no target signal");
        }
        w.putn((0, 64, 0), "minecraft:lightning_rod");
        rs.recompute(&mut w, 0, (0, 64, 0), 1, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0,
                   "rod inherits no target signal");
    }

    #[test]
    fn bh_wave31_lightning_rod_is_live_only() {
        // Rod pointing up on a stone support, wire
        // beside the support (wave26 geometry), with
        // a stale invented `redstone_signal` on it.
        let mut w = W::default();
        w.floor();
        w.put((0, 65, 0),
              BlockView::new("minecraft:lightning_rod")
                  .with_int("facing_direction", 1)
                  .with_int("redstone_signal", 9));
        w.putn((0, 64, 0), "minecraft:stone");
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (0, 65, 0),
                      lightning_rod_signal(true), 8, 0,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15,
                   "struck rod strongly powers support");
        // Stale invented state stripped, canonical
        // facing preserved, nothing written back.
        assert_eq!(w.block(0, (0, 65, 0))
            .int("redstone_signal", -1), -1);
        assert_eq!(w.block(0, (0, 65, 0))
            .int("facing_direction", -1), 1);
        // Pulse expiry depowers and writes no state.
        rs.tick(&mut w, 8, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        assert_eq!(w.block(0, (0, 65, 0))
            .int("redstone_signal", -1), -1);
        // Held set, then explicit clear: same rule.
        rs.set_source(&mut w, 0, (0, 65, 0), 15, 0, 10,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        rs.set_source(&mut w, 0, (0, 65, 0),
                      lightning_rod_signal(false), 0, 11,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        assert_eq!(w.block(0, (0, 65, 0))
            .int("redstone_signal", -1), -1);
        assert_eq!(w.block(0, (0, 65, 0))
            .int("facing_direction", -1), 1);
    }

    #[test]
    fn bh_wave31_sculk_kinds_still_drive_wire() {
        // Matching-kind sets still drive normally;
        // only the no-override / wrong-kind
        // fallback changed.
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:sculk_sensor");
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (0, 64, 0), 7, 8, 0,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 7);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), -1);
        rs.tick(&mut w, 8, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0,
                   "sculk pulse expiry depowers");
        w.putn((0, 64, 0),
               "minecraft:calibrated_sculk_sensor");
        rs.set_source(&mut w, 0, (0, 64, 0), 4, 0, 10,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 4);
        rs.set_source(&mut w, 0, (0, 64, 0), 0, 0, 11,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
    }
}

// BH wave32 note-instrument family tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave32_note_families {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
    }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave32_wool_is_guitar() {
        // The missing row: every wool colour (and
        // the legacy bare name) is guitar, never
        // the harp fallback; the name is canonical
        // in the packets table.
        for below in ["wool", "white_wool", "black_wool",
                      "light_blue_wool", "pink_wool"] {
            assert_eq!(note_instrument(below), "guitar",
                       "{below}");
        }
        assert!(crate::packets::NOTE_INSTRUMENTS
            .contains(&"guitar"));
        assert_eq!(note_play_instrument("air", "red_wool"),
                   Some("guitar"));
        // A head above still supplies its own
        // instrument over wool.
        assert_eq!(
            note_play_instrument("zombie_head", "red_wool"),
            Some("zombie"));
    }

    #[test]
    fn bh_wave32_family_suffixes_and_traps() {
        for (below, want) in [
            // Glass family beyond plain/stained.
            ("glass_pane", "hat"),
            ("white_stained_glass_pane", "hat"),
            ("tinted_glass", "hat"),
            ("hard_glass", "hat"),
            // Loose suspicious blocks are snare.
            ("suspicious_sand", "snare"),
            ("suspicious_gravel", "snare"),
            // Every sandstone is stone, not sand.
            ("red_sandstone", "basedrum"),
            ("smooth_sandstone", "basedrum"),
            ("smooth_red_sandstone", "basedrum"),
            ("cut_sandstone", "basedrum"),
            ("chiseled_red_sandstone", "basedrum"),
            ("mossy_cobblestone", "basedrum"),
            // Quartz / brick variants.
            ("smooth_quartz", "basedrum"),
            ("quartz_pillar", "basedrum"),
            ("chiseled_quartz_block", "basedrum"),
            ("nether_quartz_ore", "basedrum"),
            ("brick_block", "basedrum"),
            ("bricks", "basedrum"),
            ("nether_brick", "basedrum"),
            ("red_nether_brick", "basedrum"),
            // Bamboo wood blocks are bass.
            ("bamboo_block", "bass"),
            ("stripped_bamboo_block", "bass"),
            ("bamboo_mosaic", "bass"),
            ("bamboo_planks", "bass"),
            // Traps: needles must not leak.
            ("glowstone", "pling"),
            ("soul_sand", "cow_bell"),
            ("red_sand", "snare"),
            ("redstone_block", "harp"),
            ("redstone_lamp", "harp"),
            ("spyglass", "harp"),
            ("dirt", "harp"),
            ("air", "harp"),
        ] {
            assert_eq!(note_instrument(below), want,
                       "{below}");
            assert!(crate::packets::NOTE_INSTRUMENTS
                        .contains(&want),
                    "{want} not canonical");
        }
    }

    #[test]
    fn bh_wave32_powered_and_clicked_note_on_wool() {
        // Live path (wave27 rig shape): lever powers
        // a note block standing on wool -- the
        // emitted NotePlay is guitar, and a direct
        // click agrees.
        let mut w = W::default();
        for x in -2..=4 {
            for z in -2..=2 {
                w.putn((x, 63, z), "minecraft:stone");
            }
        }
        w.putn((1, 63, 0), "minecraft:white_wool");
        w.put((0, 64, 0), lever(true));
        w.putn((1, 64, 0), "minecraft:noteblock");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0,
                            &mut fx);
        let notes: Vec<&'static str> = fx.iter()
            .filter_map(|e| match e {
                Effect::NotePlay { instrument, .. } =>
                    Some(*instrument),
                _ => None,
            })
            .collect();
        assert_eq!(notes, vec!["guitar"]);
        match rs.try_note_click(&w, 0, (1, 64, 0)) {
            Some(Effect::NotePlay { instrument, .. }) =>
                assert_eq!(instrument, "guitar"),
            other => panic!("expected NotePlay, {other:?}"),
        }
    }
}

// BH wave33 piston canonical-name tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave33_piston_names {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
    }
    impl W {
        fn putn(&mut self, pos: Pos, name: &str) {
            self.cells.insert(pos, BlockView::new(name));
        }
        fn name(&self, pos: Pos) -> String {
            self.block(0, pos).name
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    fn east_piston() -> BlockView {
        BlockView::new("minecraft:piston")
            .with_int("facing_direction", 5)
    }

    #[test]
    fn bh_wave33_canonical_names_break() {
        for breakable in [
            // Canonical melon (was Java `melon`).
            "melon_block",
            // Single-name flowers / tall flowers.
            "poppy", "dandelion", "blue_orchid",
            "allium", "azure_bluet", "oxeye_daisy",
            "cornflower", "lily_of_the_valley",
            "wither_rose", "lilac", "rose_bush",
            "peony", "torchflower", "pitcher_plant",
            "open_eyeblossom", "closed_eyeblossom",
            // Water / nether / pale-garden plants.
            "kelp", "seagrass", "crimson_fungus",
            "warped_fungus", "mangrove_propagule",
            "sniffer_egg", "end_rod", "resin_clump",
            "pale_hanging_moss",
        ] {
            assert!(piston_breakable(breakable),
                    "{breakable}");
            assert!(!piston_immovable(breakable),
                    "{breakable}");
            assert!(!piston_pullable(breakable),
                    "{breakable}");
        }
        // Dragon egg jams, never rides or pulls.
        assert!(piston_immovable("dragon_egg"));
        assert!(!piston_breakable("dragon_egg"));
        assert!(!piston_pullable("dragon_egg"));
        // Traps / pinned Bedrock divergences stay:
        // candles push, melon stem was already
        // breakable, plain stone still rides.
        assert!(!piston_breakable("candle"));
        assert!(!piston_breakable("white_candle"));
        assert!(piston_breakable("melon_stem"));
        assert!(!piston_breakable("stone"));
        assert!(!piston_immovable("stone"));
    }

    #[test]
    fn bh_wave33_piston_breaks_melon_and_poppy() {
        // Melon farm shape: piston east, melon in
        // front -- it breaks (drop effect at its
        // cell; the exact drop table is
        // block_tick's `pop_drops`) and the arm
        // takes its cell; the melon does not land
        // intact one cell east.
        let mut w = W::default();
        w.cells.insert((0, 64, 0), east_piston());
        w.putn((1, 64, 0), "minecraft:melon_block");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        let view = w.block(0, (0, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (0, 64, 0),
                              &view, true, &mut fx));
        assert_eq!(w.name((2, 64, 0)), "minecraft:air");
        assert!(fx.iter().any(|f| matches!(f,
            Effect::Drop { pos, .. }
                if *pos == (1, 64, 0))),
            "{fx:?}");
        // Poppy destination of a pushed stone:
        // breaks with its own drop, stone lands.
        let mut w = W::default();
        w.cells.insert((0, 64, 0), east_piston());
        w.putn((1, 64, 0), "minecraft:stone");
        w.putn((2, 64, 0), "minecraft:poppy");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        let view = w.block(0, (0, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (0, 64, 0),
                              &view, true, &mut fx));
        assert_eq!(w.name((2, 64, 0)),
                   "minecraft:stone");
        assert_eq!(w.name((3, 64, 0)), "minecraft:air");
        assert!(fx.iter().any(|f| matches!(f,
            Effect::Drop { item, .. }
                if item.as_str() == "minecraft:poppy")),
            "{fx:?}");
    }

    #[test]
    fn bh_wave33_dragon_egg_jams_piston() {
        let mut w = W::default();
        w.cells.insert((0, 64, 0), east_piston());
        w.putn((1, 64, 0), "minecraft:dragon_egg");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        let view = w.block(0, (0, 64, 0));
        assert!(!rs.piston_set(&mut w, 0, (0, 64, 0),
                               &view, true, &mut fx));
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:dragon_egg");
        assert_eq!(w.name((2, 64, 0)), "minecraft:air");
        // Candle still rides (Bedrock table pin).
        let mut w = W::default();
        w.cells.insert((0, 64, 0), east_piston());
        w.putn((1, 64, 0), "minecraft:white_candle");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        let view = w.block(0, (0, 64, 0));
        assert!(rs.piston_set(&mut w, 0, (0, 64, 0),
                              &view, true, &mut fx));
        assert_eq!(w.name((2, 64, 0)),
                   "minecraft:white_candle");
    }
}

// BH wave34 lever lifecycle tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave34_lever {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
    }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.cells.insert(pos, BlockView::new(name));
        }
        fn floor(&mut self) {
            for x in -4..=8 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    fn wall_lever(on: bool) -> BlockView {
        BlockView::new("minecraft:lever")
            .with_int("open_bit", on as i64)
            .with_str("lever_direction", "east")
    }
    fn rig() -> W {
        let mut w = W::default();
        w.floor();
        w.putn((0, 64, 0), "minecraft:stone");
        w.put((1, 64, 0), wall_lever(false));
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        w
    }

    #[test]
    fn bh_wave34_same_state_set_lever_disarms_pulse() {
        let mut w = rig();
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        // Pulse on, then a same-state held set: no
        // edge, but the expiry must be disarmed
        // (before: flipped off at the due tick).
        rs.set_source(&mut w, 0, (1, 64, 0), 15, 4, 10,
                      &mut fx);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        assert_eq!(rs.set_lever(&mut w, 0, (1, 64, 0),
                                true, 11, &mut fx), None);
        rs.tick(&mut w, 14, &TickCtx::default(), &mut fx);
        assert!(lever_on(&w.block(0, (1, 64, 0))),
                "held set must survive pulse due tick");
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        // Same-state off after a direct flip inside a
        // pulse window also disarms: re-on by toggle
        // is not flipped back by the old expiry.
        rs.set_source(&mut w, 0, (1, 64, 0), 0, 0, 20,
                      &mut fx);
        rs.set_source(&mut w, 0, (1, 64, 0), 15, 4, 21,
                      &mut fx);
        w.put((1, 64, 0), wall_lever(false));
        assert_eq!(rs.set_lever(&mut w, 0, (1, 64, 0),
                                false, 22, &mut fx), None);
        assert!(rs.toggle_lever(&mut w, 0, (1, 64, 0),
                                23, &mut fx).is_some());
        rs.tick(&mut w, 25, &TickCtx::default(), &mut fx);
        assert!(lever_on(&w.block(0, (1, 64, 0))));
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
    }

    #[test]
    fn bh_wave34_lever_state_strips_signal_mirror() {
        // Pure helper: direction preserved, invented
        // mirror dropped either way.
        let v = wall_lever(true)
            .with_int("redstone_signal", 15);
        let off = lever_with_state(&v, false);
        assert!(!lever_on(&off));
        assert_eq!(off.string("lever_direction"),
                   Some("east"));
        assert_eq!(off.int("redstone_signal", -1), -1);
        let on = lever_toggled(
            &wall_lever(false)
                .with_int("redstone_signal", 0));
        assert!(lever_on(&on));
        assert_eq!(on.int("redstone_signal", -1), -1);
        // Engine toggle strips a stale mirror live.
        let mut w = rig();
        w.put((1, 64, 0), v);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        assert!(rs.toggle_lever(&mut w, 0, (1, 64, 0),
                                0, &mut fx).is_some());
        let cur = w.block(0, (1, 64, 0));
        assert!(!lever_on(&cur));
        assert_eq!(cur.int("redstone_signal", -1), -1);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        // Partial set_source is binary: 7 powers the
        // wire at 15 and writes no mirror natively.
        rs.set_source(&mut w, 0, (1, 64, 0), 7, 0, 1,
                      &mut fx);
        assert!(lever_on(&w.block(0, (1, 64, 0))));
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 15);
        assert_eq!(w.block(0, (1, 64, 0))
            .int("redstone_signal", -1), -1);
    }

    #[test]
    fn bh_wave34_pulse_expiry_cleans_off_lever() {
        let mut w = rig();
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.set_source(&mut w, 0, (1, 64, 0), 15, 4, 10,
                      &mut fx);
        // Direct state flip off inside the window,
        // carrying a stale mirror; expiry must
        // still clean it and leave no 0 override.
        w.put((1, 64, 0), wall_lever(false)
            .with_int("redstone_signal", 15));
        rs.tick(&mut w, 14, &TickCtx::default(), &mut fx);
        let cur = w.block(0, (1, 64, 0));
        assert!(!lever_on(&cur));
        assert_eq!(cur.int("redstone_signal", -1), -1);
        assert_eq!(cur.string("lever_direction"),
                   Some("east"));
        assert!(!rs.source_signal
            .contains_key(&(0, (1, 64, 0))));
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
        // Normal on-expiry likewise leaves no
        // override behind.
        rs.set_source(&mut w, 0, (1, 64, 0), 15, 4, 20,
                      &mut fx);
        rs.tick(&mut w, 24, &TickCtx::default(), &mut fx);
        assert!(!lever_on(&w.block(0, (1, 64, 0))));
        assert!(!rs.source_signal
            .contains_key(&(0, (1, 64, 0))));
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave35_analog_clamp {
    use super::*;

    fn reading(name: &str, state: &str, value: i64)
        -> Option<i32>
    {
        analog_reading(
            &BlockView::new(name).with_int(state, value))
    }

    #[test]
    fn bh_wave35_analog_states_clamp_not_wrap() {
        // Vanilla ranges unchanged.
        assert_eq!(reading("minecraft:cake",
                           "bite_counter", 0), Some(14));
        assert_eq!(reading("minecraft:cake",
                           "bite_counter", 7), Some(0));
        assert_eq!(reading("minecraft:composter",
                           "composter_fill_level", 8),
                   Some(8));
        assert_eq!(reading("minecraft:beehive",
                           "honey_level", 5), Some(5));
        assert_eq!(reading("minecraft:respawn_anchor",
                           "respawn_anchor_charge", 4),
                   Some(15));
        assert_eq!(reading("minecraft:cauldron",
                           "fill_level", 6), Some(3));
        // Corrupt states saturate at the vanilla
        // range instead of wrapping through the
        // i32 cast (before: 2^32 bites read as an
        // uneaten cake, i64::MAX read 0, a negative
        // bite read 15).
        assert_eq!(reading("minecraft:cake",
                           "bite_counter", 1 << 32),
                   Some(0));
        assert_eq!(reading("minecraft:cake",
                           "bite_counter", -1), Some(14));
        assert_eq!(reading("minecraft:cake",
                           "bite_counter", i64::MIN),
                   Some(14));
        assert_eq!(reading("minecraft:composter",
                           "composter_fill_level",
                           i64::MAX),
                   Some(8));
        assert_eq!(reading("minecraft:composter",
                           "composter_fill_level",
                           i64::MIN),
                   Some(0));
        assert_eq!(reading("minecraft:bee_nest",
                           "honey_level", i64::MAX),
                   Some(5));
        assert_eq!(reading("minecraft:respawn_anchor",
                           "respawn_anchor_charge",
                           i64::MAX),
                   Some(15));
        assert_eq!(reading("minecraft:cauldron",
                           "fill_level", i64::MAX),
                   Some(3));
        assert_eq!(reading("minecraft:cauldron",
                           "fill_level", i64::MIN),
                   Some(0));
    }
}

// BH wave36 state-only plate clear tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave36_plate_state_clear {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl W {
        fn put(&mut self, pos: Pos, view: BlockView) {
            self.cells.insert(pos, view);
        }
        fn putn(&mut self, pos: Pos, name: &str) {
            self.put(pos, BlockView::new(name));
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave36_empty_report_clears_state_only_plate() {
        // Structure/chunk-loaded weighted plate: the
        // signal lives only in `redstone_signal`, a
        // fresh engine has no `plate_signal` entry,
        // and `source_out` reads the state back, so
        // the wire lights at 9 on notify. An empty
        // occupancy report is the truth that nobody
        // stands on it and must clear it (before:
        // `prev` defaulted to 0, the clear arm never
        // ran, no `plate_until` entry existed for
        // tick expiry, and the wire stayed at 9
        // forever).
        let mut w = W::default();
        for x in -4..=12 {
            for z in -4..=4 {
                w.putn((x, 63, z), "minecraft:stone");
            }
        }
        w.put((0, 64, 0),
              BlockView::new(
                  "minecraft:light_weighted_pressure_plate")
                  .with_int("redstone_signal", 9));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0,
                            &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 9,
                   "state-only signal drives the wire");
        rs.plate_update(&mut w, 0, (0, 64, 0), 0, 0, 5,
                        &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0,
                   "empty report clears the plate");
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), 0);
        // Still empty later: stays clear, no revival
        // from the old state.
        rs.tick(&mut w, 100, &TickCtx::default(), &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        // And a real press afterwards works normally.
        rs.plate_update(&mut w, 0, (0, 64, 0), 3, 3, 110,
                        &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 3);
    }
}

// BH wave37 corrupt redstone_signal state tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave37_state_signal_clamp {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    /// Weighted plate carrying only a (possibly
    /// corrupt) `redstone_signal` state, wire east.
    /// Returns (world, engine) after the notify
    /// recompute, mirroring the wave36 fixture.
    fn plate_with_state(state: i64)
        -> (W, RedstoneEngine)
    {
        let mut w = W::default();
        for x in -4..=12 {
            for z in -4..=4 {
                w.cells.insert((x, 63, z),
                    BlockView::new("minecraft:stone"));
            }
        }
        w.cells.insert((0, 64, 0),
            BlockView::new(
                "minecraft:light_weighted_pressure_plate")
                .with_int("redstone_signal", state));
        w.cells.insert((1, 64, 0),
            BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0,
                            &mut fx);
        (w, rs)
    }

    #[test]
    fn bh_wave37_corrupt_state_clamps_not_wraps() {
        // Vanilla range unchanged.
        let (_w, rs) = plate_with_state(9);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 9);
        // 2^32+9 wrapped to a live 9 before; it is
        // above the vanilla ceiling and saturates.
        let (_w, rs) = plate_with_state((1 << 32) + 9);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        // i64::MAX cast to -1 before: a saturated
        // plate read dead.
        let (_w, rs) = plate_with_state(i64::MAX);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        // Negative is no power, and an empty
        // occupancy report normalises the stored
        // state to 0 (before: the wave36 clear arm
        // required `> 0`, so -9 stayed forever).
        let (mut w, mut rs) = plate_with_state(-9);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        let mut fx = Vec::new();
        rs.plate_update(&mut w, 0, (0, 64, 0), 0, 0, 5,
                        &mut fx);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), 0);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
    }
}

// BH wave38 diode source-cell tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave38_diode_source_cell {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    /// Off lever directly behind an east-facing
    /// diode, a redstone block beside the lever
    /// (diagonal to the diode), wire at the output.
    /// Returns (world, engine) after the notify
    /// recompute and the diode delay tick.
    fn diode_behind_off_lever(diode: &str)
        -> (W, RedstoneEngine)
    {
        let mut w = W::default();
        for x in -4..=12 {
            for z in -4..=4 {
                w.cells.insert((x, 63, z),
                    BlockView::new("minecraft:stone"));
            }
        }
        w.cells.insert((-1, 64, 0), lever(false));
        w.cells.insert((-1, 64, 1),
            BlockView::new("minecraft:redstone_block"));
        w.cells.insert((0, 64, 0),
            BlockView::new(diode)
                .with_str("minecraft:cardinal_direction",
                          "east"));
        w.cells.insert((1, 64, 0),
            BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (-1, 64, 0), 0,
                            &mut fx);
        rs.tick(&mut w, 2, &TickCtx::default(), &mut fx);
        (w, rs)
    }

    #[test]
    fn bh_wave38_off_source_behind_diode_reads_zero() {
        // Before: `reading_at` fell through to
        // `cell_input(lever)` at output 0, the
        // diagonal redstone block read as 15, and
        // both diodes powered after their delay.
        let (w, rs) = diode_behind_off_lever(
            "minecraft:unpowered_repeater");
        assert_eq!(w.block(0, (0, 64, 0)).name,
                   "minecraft:unpowered_repeater");
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        let (w, rs) = diode_behind_off_lever(
            "minecraft:unpowered_comparator");
        assert_eq!(w.block(0, (0, 64, 0)).name,
                   "minecraft:unpowered_comparator");
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        // Positive control: the same lever switched
        // on still drives the repeater and its wire.
        let (mut w, mut rs) = diode_behind_off_lever(
            "minecraft:unpowered_repeater");
        let mut fx = Vec::new();
        rs.set_lever(&mut w, 0, (-1, 64, 0), true, 10,
                     &mut fx);
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert_eq!(w.block(0, (0, 64, 0)).name,
                   "minecraft:powered_repeater");
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
    }
}

// BH wave39 wire-pointing probe-count tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave39_wire_probe_count {
    use super::*;
    use std::cell::Cell;
    use std::collections::HashMap as Map;

    /// World that counts `block` reads: each
    /// `connects` probe in `wire_points_toward`
    /// clones the neighbour view plus both slope
    /// cells (3 reads), stopping at 1 when the
    /// neighbour itself is wire. No slope wire
    /// exists in these fixtures, so `is_solid`
    /// (which would read again) never runs.
    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
        reads: Cell<usize>,
    }
    impl W {
        fn putn(&mut self, pos: Pos, name: &str) {
            self.cells.insert(pos, BlockView::new(name));
        }
        fn floor(&mut self) {
            for x in -4..=12 {
                for z in -4..=4 {
                    self.putn((x, 63, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.reads.set(self.reads.get() + 1);
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave39_extension_probes_perpendicular_axis_only() {
        // Straight east-west line, plain stone to
        // the south: the south query fails its own
        // probe (3 reads), then the extension test
        // needs only east/west, and east is wire
        // (1 read) -- 4 total. Before wave39 both
        // axes were probed and the south probe ran
        // twice: 3 + 1 + 3 + 3 = 10 reads for the
        // same `false`.
        let mut w = W::default();
        w.floor();
        for x in 1..=3 {
            w.putn((x, 64, 0), "minecraft:redstone_wire");
        }
        w.putn((2, 64, 1), "minecraft:stone");
        assert!(!wire_points_toward(&w, 0, (2, 64, 0),
                                    (0, 0, 1)));
        assert_eq!(w.reads.get(), 4,
                   "south query probes east/west only");

        // End of line pointing east into plain
        // stone: own probe 3 reads, extension
        // probes south then north (3 + 3), neither
        // connects, so the wire points east -- 9
        // total. Before wave39 the east probe ran
        // twice and the lever behind was probed
        // too: 15 reads for the same `true`.
        let mut w = W::default();
        w.floor();
        w.cells.insert((0, 64, 0), lever(true));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 0), "minecraft:stone");
        assert!(wire_points_toward(&w, 0, (1, 64, 0),
                                   (1, 0, 0)));
        assert_eq!(w.reads.get(), 9,
                   "east query probes north/south only");
    }
}

// BH wave40 recompute read-count tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave40_recompute_reads {
    use super::*;
    use std::cell::Cell;
    use std::collections::HashMap as Map;

    /// World that counts `block` reads (the default
    /// `is_solid` reads through `block`, so solidity
    /// probes count too).
    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
        reads: Cell<usize>,
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.reads.set(self.reads.get() + 1);
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave40_recompute_skips_dead_world_reads() {
        // On lever + one wire, seed at the lever.
        // Before wave40 this recompute read the
        // world 52 times: collect probed solidity
        // for the lever and the wire even though
        // relevant nodes are never solid conductors
        // (2), the solids pass probed the lever
        // again (1), and applying the wire state
        // re-read the wire cell the collect
        // snapshot already held (1). The same
        // recompute now reads 48 times and the
        // result is unchanged.
        let mut w = W::default();
        w.cells.insert((0, 64, 0), lever(true));
        w.cells.insert((1, 64, 0),
            BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.recompute(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(w.reads.get(), 48,
                   "lever+wire recompute read count");
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        assert_eq!(w.block(0, (1, 64, 0))
                       .int("redstone_signal", -1), 15);

        // A second wire is an accepted collect
        // candidate: its probe view is cached and
        // reused on pop (before wave40 the probe
        // view was dropped and the cell read again
        // when popped). Power still decays by one.
        let mut w = W::default();
        w.cells.insert((0, 64, 0), lever(true));
        w.cells.insert((1, 64, 0),
            BlockView::new("minecraft:redstone_wire"));
        w.cells.insert((2, 64, 0),
            BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.recompute(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 14);
        assert_eq!(w.block(0, (2, 64, 0))
                       .int("redstone_signal", -1), 14);
    }
}

// BH wave42 borrowed-snapshot device-loop tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave42_borrowed_device_loop {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
    }
    impl W {
        fn putn(&mut self, pos: Pos, name: &str) {
            self.cells.insert(pos, BlockView::new(name));
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave42_borrowed_snapshot_keeps_device_arms() {
        // Wave42 borrows the collect snapshot in the
        // devices loop instead of cloning every node
        // (wires included) plus a String per node.
        // The arms that write from that snapshot --
        // lamp rename, hopper lock, iron-door pair --
        // and the wire skip must behave exactly as
        // the cloned version did, on and off.
        let mut w = W::default();
        for x in -2..=6 {
            for z in -2..=2 {
                w.putn((x, 63, z), "minecraft:stone");
            }
        }
        w.cells.insert((0, 64, 0), lever(true));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 1), "minecraft:redstone_lamp");
        w.cells.insert((1, 64, -1),
            BlockView::new("minecraft:hopper")
                .with_int("toggle_bit", 0));
        w.cells.insert((3, 64, 0),
            BlockView::new("minecraft:iron_door")
                .with_int("open_bit", 0)
                .with_int("upper_block_bit", 0));
        w.cells.insert((3, 65, 0),
            BlockView::new("minecraft:iron_door")
                .with_int("open_bit", 0)
                .with_int("upper_block_bit", 1));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        assert_eq!(rs.wire_power(0, (2, 64, 0)), 14);
        assert_eq!(w.block(0, (2, 64, 1)).name,
                   "minecraft:lit_redstone_lamp");
        assert!(w.block(0, (1, 64, -1))
            .boolean("toggle_bit", false),
            "hopper locks from borrowed snapshot");
        assert!(w.block(0, (3, 64, 0))
            .boolean("open_bit", false));
        assert!(w.block(0, (3, 65, 0))
            .boolean("open_bit", false));

        w.cells.insert((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        assert!(!w.block(0, (1, 64, -1))
            .boolean("toggle_bit", true),
            "hopper unlocks from borrowed snapshot");
        assert!(!w.block(0, (3, 64, 0))
            .boolean("open_bit", true));
        assert!(!w.block(0, (3, 65, 0))
            .boolean("open_bit", true));
        // Lamp off still lags 4 ticks.
        assert_eq!(w.block(0, (2, 64, 1)).name,
                   "minecraft:lit_redstone_lamp");
        rs.tick(&mut w, 14, &TickCtx::default(), &mut fx);
        assert_eq!(w.block(0, (2, 64, 1)).name,
                   "minecraft:redstone_lamp");
    }
}

#[cfg(test)]
mod tests_bh_wave43_input_kind_alloc {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
    }
    impl W {
        fn putn(&mut self, pos: Pos, name: &str) {
            self.cells.insert(pos, BlockView::new(name));
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave43_steady_owner_reuses_buffer() {
        // Wave43: recording the input-owner family
        // must not allocate a fresh String when the
        // family is unchanged (the lit/unlit lamp
        // rename is one family), and must still
        // switch family when the device at the cell
        // is replaced, so the wave19 previous-input
        // gate keeps working.
        let mut w = W::default();
        for x in -2..=4 {
            for z in -2..=2 {
                w.putn((x, 63, z), "minecraft:stone");
            }
        }
        w.cells.insert((0, 64, 0), lever(true));
        w.putn((1, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 0), "minecraft:redstone_wire");
        w.putn((2, 64, 1), "minecraft:redstone_lamp");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(w.block(0, (2, 64, 1)).name,
                   "minecraft:lit_redstone_lamp");
        let buf = rs.input_kind.get(&(0, (2, 64, 1)))
            .expect("lamp owner recorded").as_ptr();
        assert_eq!(rs.input_kind.get(&(0, (2, 64, 1)))
            .map(|k| k.as_str()), Some("redstone_lamp"));

        // Steady-state recompute: same family, so
        // the recorded String buffer is reused, not
        // reallocated, and the previous input still
        // reads back for the lit rename.
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1, &mut fx);
        assert_eq!(rs.input_kind.get(&(0, (2, 64, 1)))
            .expect("lamp owner kept").as_ptr(), buf,
            "unchanged owner family must not reallocate");
        assert!(rs.prev_input(0, (2, 64, 1),
                              "lit_redstone_lamp") > 0);
        assert_eq!(w.block(0, (2, 64, 1)).name,
                   "minecraft:lit_redstone_lamp");

        // Replacement device at the same powered
        // cell: family switches, the old family's
        // previous input no longer reads back, and
        // the hopper locks from the live wire.
        w.cells.insert((2, 64, 1),
            BlockView::new("minecraft:hopper")
                .with_int("toggle_bit", 0));
        rs.on_block_changed(&mut w, 0, (2, 64, 1), 2, &mut fx);
        assert_eq!(rs.input_kind.get(&(0, (2, 64, 1)))
            .map(|k| k.as_str()), Some("hopper"));
        assert_eq!(rs.prev_input(0, (2, 64, 1),
                                 "redstone_lamp"), 0);
        assert!(w.block(0, (2, 64, 1))
            .boolean("toggle_bit", false),
            "replacement hopper locks from wire");
    }
}

// BH wave44 borrowed-neighbour input tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave44_borrowed_inputs {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave44_borrowed_and_owned_inputs_agree() {
        // Wave44 borrows neighbour views from the
        // collect snapshot in cell_input /
        // piston_input / reading_at /
        // control_reading_at instead of cloning
        // every BlockView; only a snapshot miss
        // reads (owned) from the world. Both paths
        // must give identical readings.
        let rs = RedstoneEngine::new();
        let wire: Map<Pos, i32> =
            [((1, 64, 0), 14)].into_iter().collect();
        let empty: Map<Pos, i32> = Map::new();
        let mut w = W::default();
        w.cells.insert((1, 64, 0),
            BlockView::new("minecraft:redstone_wire"));
        w.cells.insert((2, 64, 0),
            BlockView::new("minecraft:redstone_lamp"));
        // Snapshot hit and miss: lamp reads wire 14.
        assert_eq!(rs.cell_input(&w, 0, (2, 64, 0),
            &w.cells, &wire, &empty, &empty, 0), 14);
        assert_eq!(rs.cell_input(&w, 0, (2, 64, 0),
            &Map::new(), &wire, &empty, &empty, 0), 14);
        // Air holds no power even with a strong
        // entry, borrowed or owned.
        let strong: Map<Pos, i32> =
            [((5, 64, 0), 15)].into_iter().collect();
        assert_eq!(rs.cell_input(&w, 0, (5, 64, 0),
            &w.cells, &empty, &strong, &empty, 0), 0);
        assert_eq!(rs.cell_input(&w, 0, (5, 64, 0),
            &Map::new(), &empty, &strong, &empty, 0), 0);

        // Piston facing east: front redstone block
        // never powers it; a live lever behind does.
        let piston = BlockView::new("minecraft:piston")
            .with_int("facing_direction", 5);
        w.cells.insert((2, 64, 2), piston.clone());
        w.cells.insert((3, 64, 2),
            BlockView::new("minecraft:redstone_block"));
        w.cells.insert((1, 64, 2), lever(false));
        for views in [&w.cells, &Map::new()] {
            assert_eq!(rs.piston_input(&w, 0, (2, 64, 2),
                &piston, views, &empty, &empty, &empty, 0), 0);
        }
        w.cells.insert((1, 64, 2), lever(true));
        for views in [&w.cells, &Map::new()] {
            assert_eq!(rs.piston_input(&w, 0, (2, 64, 2),
                &piston, views, &empty, &empty, &empty, 0), 15);
        }

        // Diode main reading: on lever behind reads
        // 15; off lever reads 0 even with a redstone
        // block beside it (wave38, borrowed/owned).
        w.cells.insert((0, 64, 5), lever(true));
        for views in [&w.cells, &Map::new()] {
            assert_eq!(rs.reading_at(&w, 0, (0, 64, 5),
                (1, 64, 5), false, views, &empty,
                &empty, &empty, 0), 15);
        }
        w.cells.insert((0, 64, 5), lever(false));
        w.cells.insert((0, 64, 6),
            BlockView::new("minecraft:redstone_block"));
        for views in [&w.cells, &Map::new()] {
            assert_eq!(rs.reading_at(&w, 0, (0, 64, 5),
                (1, 64, 5), false, views, &empty,
                &empty, &empty, 0), 0);
        }

        // Comparator control reading: redstone block
        // side counts, unattached lever side does not.
        w.cells.insert((0, 64, 8),
            BlockView::new("minecraft:redstone_block"));
        w.cells.insert((1, 64, 9), lever(true));
        for views in [&w.cells, &Map::new()] {
            assert_eq!(rs.control_reading_at(&w, 0,
                (0, 64, 8), (1, 64, 8), views, &empty,
                &empty, 0), 15);
            assert_eq!(rs.control_reading_at(&w, 0,
                (1, 64, 9), (1, 64, 8), views, &empty,
                &empty, 0), 0);
        }
    }
}

// BH wave45 scheduled-diode index tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave45_scheduled_diode_index {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    fn powered_repeater() -> BlockView {
        BlockView::new("minecraft:powered_repeater")
            .with_str("minecraft:cardinal_direction", "east")
            .with_int("repeater_delay", 0)
    }

    fn pending(dim: i32, pos: Pos, kind: PendingKind,
               aux: i32) -> Pending {
        Pending { due: 100, dim, pos, kind, value: 0, aux }
    }

    #[test]
    fn bh_wave45_scheduled_index_keeps_exact_predicate() {
        // Wave45 replaces the per-diode pending scan
        // with a one-shot (pos, aux) index for this
        // dimension. Only a DiodeOutput entry in the
        // same dimension with the matching diode-kind
        // tag may block the name->output sync; a
        // wrong tag, wrong dimension or wrong kind
        // must not, however many unrelated entries
        // the queue holds.
        let mut w = W::default();
        for x in 0..3 {
            w.cells.insert((x, 64, 0), powered_repeater());
        }
        let mut rs = RedstoneEngine::new();
        for x in 0..3 {
            rs.diode_out.insert((0, (x, 64, 0)), 0);
        }
        // x=0: genuinely scheduled repeater output.
        rs.pending.push(pending(0, (0, 64, 0),
            PendingKind::DiodeOutput, 1));
        // x=1: comparator tag on a repeater cell, plus
        // a same-cell entry of another kind.
        rs.pending.push(pending(0, (1, 64, 0),
            PendingKind::DiodeOutput, 2));
        rs.pending.push(pending(0, (1, 64, 0),
            PendingKind::TorchToggle, 1));
        // x=2: scheduled, but in another dimension.
        rs.pending.push(pending(1, (2, 64, 0),
            PendingKind::DiodeOutput, 1));
        // Unrelated queue bulk the old scan walked
        // once per diode.
        for i in 0..64 {
            rs.pending.push(pending(0, (100 + i, 64, 0),
                PendingKind::DiodeOutput, 1));
        }
        let mut fx = Vec::new();
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        // Scheduled: the powered name legitimately
        // lags, output stays 0.
        assert_eq!(rs.diode_out[&(0, (0, 64, 0))], 0);
        // Not scheduled under the exact predicate:
        // both sync from the powered name to 15.
        assert_eq!(rs.diode_out[&(0, (1, 64, 0))], 15);
        assert_eq!(rs.diode_out[&(0, (2, 64, 0))], 15);
    }
}

// BH wave46 conductor-target read tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave46_conductor_target_read {
    use super::*;
    use std::cell::Cell;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
        reads: Cell<usize>,
        solid_probes: Cell<usize>,
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.reads.set(self.reads.get() + 1);
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
        fn is_solid(&self, _dim: i32, pos: Pos) -> bool {
            self.solid_probes
                .set(self.solid_probes.get() + 1);
            self.cells.get(&pos)
                .map(|v| !v.is_air()).unwrap_or(false)
        }
    }

    #[test]
    fn bh_wave46_conductor_reads_target_only_if_weak_wins() {
        // Wave46: a solid conductor's weak power can
        // only raise the result when it beats the
        // strong power and the target is not wire,
        // so only then may `power_into` read (clone)
        // the target cell and probe its solidity.
        // Values must stay exactly the wave20 ones:
        // weak never feeds wire, never chains into
        // a plain conductor, and still reaches a
        // mechanism component directly.
        let rs = RedstoneEngine::new();
        let from = (0, 64, 0);
        let target = (1, 64, 0);
        let stone = BlockView::new("minecraft:stone");
        let empty: Map<Pos, i32> = Map::new();
        let mut w = W::default();
        w.cells.insert(target, stone.clone());
        let probe = |w: &W, is_wire: bool,
                     strong: i32, weak: i32| {
            let strong_map: Map<Pos, i32> =
                [(from, strong)].into_iter().collect();
            let weak_map: Map<Pos, i32> =
                [(from, weak)].into_iter().collect();
            rs.power_into(w, 0, target, is_wire, from,
                          &stone, &empty, &strong_map,
                          &weak_map, 0)
        };

        // Wire target: strong only, no target read
        // even though weak is higher.
        assert_eq!(probe(&w, true, 7, 15), 7);
        assert_eq!(w.reads.get(), 0,
            "wire target must not read the target cell");
        assert_eq!(w.solid_probes.get(), 0);
        // Weak does not beat strong: result is
        // already decided, still no read.
        assert_eq!(probe(&w, false, 10, 4), 10);
        assert_eq!(probe(&w, false, 10, 10), 10);
        assert_eq!(w.reads.get(), 0,
            "losing weak power must not read target");
        assert_eq!(w.solid_probes.get(), 0);

        // Weak would win, but a plain solid target
        // does not chain weak power (wave20).
        assert_eq!(probe(&w, false, 7, 15), 7);
        assert!(w.reads.get() > 0,
            "deciding case still reads the target");
        // A mechanism component reads weak directly,
        // and relevance is decided before solidity,
        // so no solidity probe is spent on it.
        w.cells.insert(target,
            BlockView::new("minecraft:redstone_lamp"));
        let probes_before = w.solid_probes.get();
        assert_eq!(probe(&w, false, 7, 15), 15);
        assert_eq!(w.solid_probes.get(), probes_before,
            "relevant target needs no solidity probe");
    }
}

// BH wave47 device pending-index tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave47_device_pending_index {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    fn pending(dim: i32, pos: Pos, kind: PendingKind,
               value: i32) -> Pending {
        Pending { due: 100, dim, pos, kind, value, aux: 0 }
    }

    fn bulk(rs: &mut RedstoneEngine) {
        // Unrelated queue bulk the old per-device
        // retain/any scans walked once per lamp/torch.
        for i in 0..64 {
            let kind = if i % 2 == 0 {
                PendingKind::LampOff
            } else {
                PendingKind::TorchToggle
            };
            rs.pending.push(pending(0, (100 + i, 64, 0),
                                    kind, 1));
        }
    }

    fn count(rs: &RedstoneEngine, dim: i32, pos: Pos,
             kind: PendingKind) -> usize {
        rs.pending.iter()
            .filter(|pd| pd.dim == dim && pd.pos == pos
                && pd.kind == kind)
            .count()
    }

    #[test]
    fn bh_wave47_index_keeps_exact_predicates() {
        // Wave47 replaces the per-lamp/torch pending
        // scans with a one-shot index for this
        // dimension. Only an exact kind + dimension
        // + position (+ toggle value) match may
        // cancel or dedup a schedule, however many
        // unrelated entries the queue holds, and
        // pushes/cancels inside one recompute must
        // stay visible to the next device in it.
        let mut fx = Vec::new();

        // Two powered lamps in one recompute: both
        // exact lamp-offs (duplicates included) are
        // cancelled; wrong-dimension, wrong-kind
        // and unrelated entries survive.
        let mut w = W::default();
        w.cells.insert((0, 64, 0),
            BlockView::new("minecraft:redstone_lamp"));
        w.cells.insert((1, 64, 0),
            BlockView::new("minecraft:redstone_block"));
        w.cells.insert((2, 64, 0),
            BlockView::new("minecraft:redstone_lamp"));
        let mut rs = RedstoneEngine::new();
        bulk(&mut rs);
        for pos in [(0, 64, 0), (2, 64, 0)] {
            rs.pending.push(pending(0, pos,
                PendingKind::LampOff, 0));
            rs.pending.push(pending(0, pos,
                PendingKind::LampOff, 0));
            rs.pending.push(pending(1, pos,
                PendingKind::LampOff, 0));
            rs.pending.push(pending(0, pos,
                PendingKind::TorchToggle, 1));
        }
        let before = rs.pending.len();
        rs.recompute(&mut w, 0, (1, 64, 0), 10, &mut fx);
        assert_eq!(rs.pending.len(), before - 4);
        for pos in [(0, 64, 0), (2, 64, 0)] {
            assert_eq!(count(&rs, 0, pos,
                PendingKind::LampOff), 0);
            assert_eq!(count(&rs, 1, pos,
                PendingKind::LampOff), 1);
            assert_eq!(count(&rs, 0, pos,
                PendingKind::TorchToggle), 1);
            assert_eq!(w.cells[&pos].name,
                "minecraft:lit_redstone_lamp");
        }

        // Two lit unpowered lamps in one recompute:
        // each schedules exactly one lamp-off; a
        // wrong-dimension or wrong-kind entry at
        // the same cell does not dedup it, and a
        // second recompute adds none.
        let mut w = W::default();
        for x in 0..2 {
            w.cells.insert((x, 64, 0),
                BlockView::new("minecraft:lit_redstone_lamp"));
        }
        let mut rs = RedstoneEngine::new();
        bulk(&mut rs);
        rs.pending.push(pending(1, (0, 64, 0),
            PendingKind::LampOff, 0));
        rs.pending.push(pending(0, (0, 64, 0),
            PendingKind::TorchToggle, 0));
        rs.recompute(&mut w, 0, (0, 64, 0), 10, &mut fx);
        rs.recompute(&mut w, 0, (0, 64, 0), 10, &mut fx);
        for x in 0..2 {
            assert_eq!(count(&rs, 0, (x, 64, 0),
                PendingKind::LampOff), 1);
        }
        assert!(rs.pending.iter().any(|pd| {
            pd.kind == PendingKind::LampOff && pd.dim == 0
                && pd.pos == (0, 64, 0) && pd.due == 14
        }));

        // Torch wanting off: a same-cell toggle
        // with the wrong value, one in another
        // dimension and a lamp-off do not dedup
        // the value-0 schedule; a second recompute
        // adds none.
        let mut w = W::default();
        w.cells.insert((0, 64, 0),
            BlockView::new("minecraft:stone"));
        w.cells.insert((0, 65, 0),
            BlockView::new("minecraft:redstone_torch")
                .with_str("torch_facing_direction", "top"));
        w.cells.insert((-1, 64, 0), lever(true));
        let mut rs = RedstoneEngine::new();
        bulk(&mut rs);
        rs.pending.push(pending(0, (0, 65, 0),
            PendingKind::TorchToggle, 1));
        rs.pending.push(pending(1, (0, 65, 0),
            PendingKind::TorchToggle, 0));
        rs.pending.push(pending(0, (0, 65, 0),
            PendingKind::LampOff, 0));
        rs.recompute(&mut w, 0, (0, 65, 0), 10, &mut fx);
        rs.recompute(&mut w, 0, (0, 65, 0), 10, &mut fx);
        let offs: Vec<&Pending> = rs.pending.iter()
            .filter(|pd| pd.kind == PendingKind::TorchToggle
                && pd.dim == 0 && pd.pos == (0, 65, 0)
                && pd.value == 0)
            .collect();
        assert_eq!(offs.len(), 1);
        assert_eq!(offs[0].due, 12);
    }
}

// BH wave48 wire-bucket single-lookup tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave48_wire_bucket_lookup {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
    }
    impl W {
        fn putn(&mut self, pos: Pos, name: &str) {
            self.cells.insert(pos, BlockView::new(name));
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave48_bucket_propagation_unchanged() {
        // Wave48 folds the bucket neighbour test
        // and upgrade into one `get_mut` lookup.
        // Decay, upgrade-past-seed (stale bucket
        // entry), and the diagonal slope cut-off
        // must all read exactly as before.
        let mut fx = Vec::new();

        // Straight run: 15 at the source-adjacent
        // wire, -1 per step, 1 at distance 15,
        // 0 beyond (level 1 never propagates).
        let mut w = W::default();
        w.putn((0, 64, 0), "minecraft:redstone_block");
        for x in 1..=17 {
            w.putn((x, 64, 0), "minecraft:redstone_wire");
        }
        let mut rs = RedstoneEngine::new();
        rs.recompute(&mut w, 0, (0, 64, 0), 10, &mut fx);
        for x in 1..=17 {
            assert_eq!(rs.wire_power(0, (x, 64, 0)),
                       (16 - x).max(0), "x={x}");
        }

        // Upgrade past a weak seed: the branch
        // wire seeds at the plate's 3, then the
        // main run upgrades it to 9; its stale
        // level-3 bucket entry must not drag the
        // downstream wire back to 2.
        let mut w = W::default();
        w.putn((0, 64, 0), "minecraft:redstone_block");
        for x in 1..=6 {
            w.putn((x, 64, 0), "minecraft:redstone_wire");
        }
        w.putn((6, 64, 1), "minecraft:redstone_wire");
        w.putn((7, 64, 1), "minecraft:redstone_wire");
        w.cells.insert((6, 64, 2),
            BlockView::new(
                "minecraft:light_weighted_pressure_plate")
                .with_int("redstone_signal", 3));
        let mut rs = RedstoneEngine::new();
        rs.recompute(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert_eq!(rs.wire_power(0, (6, 64, 0)), 10);
        assert_eq!(rs.wire_power(0, (6, 64, 1)), 9);
        assert_eq!(rs.wire_power(0, (7, 64, 1)), 8);

        // Slope cut-off: a solid above the lower
        // wire blocks the diagonal climb (the
        // held entry stays 0); without it the
        // upper wire reads one below the lower.
        for blocked in [true, false] {
            let mut w = W::default();
            w.putn((0, 64, 0), "minecraft:redstone_block");
            w.putn((1, 64, 0), "minecraft:redstone_wire");
            w.putn((2, 65, 0), "minecraft:redstone_wire");
            if blocked {
                w.putn((1, 65, 0), "minecraft:stone");
            }
            let mut rs = RedstoneEngine::new();
            rs.recompute(&mut w, 0, (1, 64, 0), 10,
                         &mut fx);
            assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
            assert_eq!(rs.wire_power(0, (2, 65, 0)),
                       if blocked { 0 } else { 14 },
                       "blocked={blocked}");
        }
    }
}

// BH wave49 collect rejected-cell cache tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave49_collect_rejected {
    use super::*;
    use std::cell::Cell;
    use std::collections::HashMap as Map;

    /// World counting `block` reads of one watched
    /// cell (the default `is_solid` reads through
    /// `block`, so a collect probe of the watched
    /// cell counts twice: view + solidity).
    #[derive(Default)]
    struct W {
        cells: Map<Pos, BlockView>,
        watch: Pos,
        reads: Cell<usize>,
    }
    impl W {
        fn putn(&mut self, pos: Pos, name: &str) {
            self.cells.insert(pos, BlockView::new(name));
        }
    }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            if pos == self.watch {
                self.reads.set(self.reads.get() + 1);
            }
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave49_rejected_air_probed_once() {
        // Straight wire run east of a redstone
        // block. The air cell above the middle
        // wire is a collect neighbour of three
        // wires (face of its own, diagonals of
        // both adjacent wires); before wave49
        // each probed it (block + solidity = 6
        // reads), now the first rejection is
        // remembered and it is probed once (2
        // reads). No later phase reads that cell:
        // it is in no snapshot, is no solid, and
        // the flat bucket propagation never
        // slope-probes. Power decay is unchanged.
        let mut w = W {
            watch: (3, 65, 0),
            ..W::default()
        };
        w.putn((0, 64, 0), "minecraft:redstone_block");
        for x in 1..=5 {
            w.putn((x, 64, 0), "minecraft:redstone_wire");
        }
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.recompute(&mut w, 0, (0, 64, 0), 10, &mut fx);
        for x in 1..=5 {
            assert_eq!(rs.wire_power(0, (x, 64, 0)),
                       16 - x, "x={x}");
        }
        assert_eq!(w.reads.get(), 2,
                   "air above middle wire probed once");

        // A solid conductor is never rejected:
        // lever (pointing west, attached east)
        // strongly powers the stone, and the lamp
        // behind the stone still lights, exactly
        // as before the cache.
        let mut w = W::default();
        w.cells.insert((0, 64, 0),
            BlockView::new("minecraft:lever")
                .with_int("open_bit", 1)
                .with_str("lever_direction", "west"));
        w.putn((1, 64, 0), "minecraft:stone");
        w.putn((2, 64, 0), "minecraft:redstone_lamp");
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.recompute(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert_eq!(w.block(0, (2, 64, 0)).short(),
                   "lit_redstone_lamp");
    }
}

// BH wave50 tick-ceiling saturation tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave50_tick_saturation {
    use super::*;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct W { cells: Map<Pos, BlockView> }
    impl BlockWorld for W {
        fn block(&self, _dim: i32, pos: Pos) -> BlockView {
            self.cells.get(&pos).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, _dim: i32, pos: Pos,
                     view: &BlockView) {
            if view.is_air() {
                self.cells.remove(&pos);
            } else {
                self.cells.insert(pos, view.clone());
            }
        }
    }

    #[test]
    fn bh_wave50_plate_hold_saturates_at_tick_ceiling() {
        // Every other scheduler in this file already
        // saturates (`set_source`, `piston_due_tick`,
        // moving-block landing); the plate hold,
        // observer pulse, torch-burnout retry,
        // dispenser/lamp delay and diode delay still
        // used plain `now + delay`, which panics in
        // debug builds and wraps into the distant
        // past in release at the u64 ceiling -- a
        // wrapped due tick fires immediately instead
        // of holding. The torch-burnout window check
        // likewise used plain `now - t`.
        let mut w = W::default();
        w.cells.insert((0, 64, 0),
            BlockView::new("minecraft:stone_pressure_plate")
                .with_int("redstone_signal", 0));
        w.cells.insert((1, 64, 0),
            BlockView::new("minecraft:redstone_wire"));
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        rs.plate_update(&mut w, 0, (0, 64, 0), 1, 1,
                        u64::MAX - 5, &mut fx);
        assert_eq!(rs.plate_until.get(&(0, (0, 64, 0))),
                   Some(&u64::MAX),
                   "20-tick hold saturates, never wraps");
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);

        // Ordinary time is unchanged: press at t=0
        // still anchors the check at t=20.
        let mut rs = RedstoneEngine::new();
        rs.plate_update(&mut w, 0, (0, 64, 0), 1, 1,
                        0, &mut fx);
        assert_eq!(rs.plate_until.get(&(0, (0, 64, 0))),
                   Some(&20));
    }
}

// BH wave51 daylight-from-sky clamp tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave51_daylight_from_sky {
    use super::*;

    #[test]
    fn bh_wave51_daylight_from_sky_clamps_before_shaping() {
        // Extreme inputs saturated instead of the
        // old plain subtraction (debug panic /
        // release wrap).
        assert_eq!(daylight_signal_from_sky(
            i32::MAX, -1, false, 1.0), 15);
        assert_eq!(daylight_signal_from_sky(
            i32::MIN, i32::MAX, true, 1.0), 15);
        // Corrupt sky light above 15 clamps first,
        // then scales: 15 * 0.5 rounds to 8, not a
        // saturated 15.
        assert_eq!(daylight_signal_from_sky(
            100, 0, false, 0.5), 8);
        // A cosine outside -1..=1 (incl. infinity)
        // clamps; NaN keeps the old 0.
        assert_eq!(daylight_signal_from_sky(
            10, 0, false, 2.0), 10);
        assert_eq!(daylight_signal_from_sky(
            10, 0, false, f64::INFINITY), 10);
        assert_eq!(daylight_signal_from_sky(
            10, 0, false, f64::NAN), 0);
        assert_eq!(daylight_signal_from_sky(
            10, 0, false, f64::NEG_INFINITY), 0);
        // In-range behaviour unchanged.
        assert_eq!(daylight_signal_from_sky(
            15, 0, false, 1.0), 15);
        assert_eq!(daylight_signal_from_sky(
            15, 0, true, 1.0), 0);
        assert_eq!(daylight_signal_from_sky(
            0, 0, true, 0.0), 15);
        assert_eq!(daylight_signal_from_sky(
            10, 3, false, 0.5), 4);
        assert_eq!(daylight_signal_from_sky(
            5, 9, false, 1.0), 0);
    }
}
