//! Block-tick engine for velors (Bedrock 1.21.50 /
//! protocol 766; velors-derived core):
//! scheduled ticks, neighbour updates, support/survival rules, random
//! ticks (crops, saplings, leaves, ice/snow, farmland, grass, copper,
//! coral, column plants), fluid flow and fire spread. This is the
//! root engine docs/gaps-070/items-redstone.md §0/§6 asks for; before
//! it, `server::tick_world` ticked nothing block-shaped at all.
//!
//! Design: pure logic over a [`BlockWorld`] trait, std-only, no
//! network/world ownership. The coordinator implements `BlockWorld`
//! over `server::World` (block name + registry states, `set_block`
//! writes + broadcasts `UpdateBlock`), calls
//! [`BlockTickEngine::on_block_changed`] from every `set_block_*`
//! path, and calls [`BlockTickEngine::tick`] once per server tick
//! with the loaded chunk sections near players. Side effects the
//! engine cannot do itself (item drops, falling-block entities, tree
//! growth, sounds, TNT priming, redstone notification) come back as
//! [`Effect`]s for the coordinator to execute.
//!
//! Attribution: architecture (scheduled-tick queue + neighbour-update
//! queue + random-tick sampler owned beside chunk storage, support
//! table, fluid/fire/growth split) adapted from Velors
//! (velors-rust/velors, LGPL-3.0-or-later, same licence as velors)
//! `crates/velors-world/src/level/{ticks,tick,update,survive,fluids,
//! falling,growth}.rs`; values and state names are Bedrock
//! (`liquid_depth`, `growth`, `moisturized_amount`, `persistent_bit`,
//! `rail_direction`, ...) and Java-only behaviour
//! (quasi-connectivity etc.) is not ported. Pumpkin (GPL-3.0) was
//! behaviour reference only.
//!
//! BH-laneM (2026-12-15): the rewrite pieces with a public Velors
//! counterpart now call the vendored crates directly instead of
//! reimplementing them -- direction/position arithmetic
//! (`velors_core::geometry::Direction`, `position::BlockPos`),
//! the random stream (`velors_core::random::LegacyRandom`, the
//! vanilla Java stream Velors ticks with), the scheduled-tick
//! container itself (`velors_core::ticks::LevelTicks` /
//! `ChunkTicks`, one `LevelTicks` per dimension in
//! [`BlockTickEngine`]: schedule, first-wins dedup, due
//! collection and drain order all flow through it; the old
//! local `BinaryHeap` + dedup set are deleted), and fluid
//! state/height
//! (`velors_world::fluid::{FluidState,FluidKind}` via
//! [`FluidInfo::velors`]).
//!
//! BH-lane8 (2026-12-15): the Bedrock<->Java state bridge laneM
//! said was missing now lives at the bottom of this file
//! ([`VelorsBridge`]): Bedrock [`BlockView`] name+states <->
//! Java name+properties <-> Velors `BlockStateId`
//! (`bedrock_to_java` / `java_to_bedrock`, tolerant registry
//! resolution), a `velors_world::level::LevelAccess` adapter
//! over [`BlockWorld`], and direct driving of Velors's public
//! `Behaviours` tick/redstone entry points
//! (`tick_scheduled`, `tick_chunk_random`, `run_block_events`,
//! `tick_block_entities`, `notify_written`, `set_block`,
//! `signals`). `level::Sim` itself stays `pub(crate)`; these
//! are its public doors, so no Velors source was edited.
//! Attach with [`BlockTickEngine::attach_velors`] (same
//! [`SharedVelorsBridge`] to `redstone::RedstoneEngine`);
//! while attached, Velors -- not the native rewrite below --
//! runs scheduled/fluid/random ticks, neighbour updates and
//! piston block events for the tick, and its `LevelEvent`s are
//! mapped back to [`Effect`]s. Unattached (no prepared Velors
//! resources on disk: `facts.json` + `block-behaviours.json` +
//! `gameplay-facts.json` + `block-tags.json` +
//! `cached-collision.nbt`, all five required by
//! [`VelorsBridge::load`]), behaviour is exactly the native
//! engine, so nothing changes until the coordinator loads
//! resources and attaches. Known bridge limits, stated plainly:
//! Java-only states with no Bedrock twin (wire connection
//! shapes `north/south/east/west=side|up|none`, door `half`,
//! stair `shape`, ...) are dropped on the way back and
//! re-derived by Velors from neighbours on the next notify;
//! Bedrock-only states (e.g. `update_bit`) likewise do not
//! cross. Entity sensing (`count_entities`: plates/tripwire)
//! answers 0 through the bridge -- the coordinator still
//! reports occupancy via `RedstoneEngine::plate_update`, which
//! writes the Bedrock signal state the bridge then reads.
//! Comparator container readings cross via
//! `BlockWorld::comparator_input`. Unmapped block names read
//! as Java air and are counted in
//! [`VelorsBridge::unmapped`] instead of silently vanishing.
//!
//! BH per-file lane (2026-12-15): the translator no longer
//! duplicates a partial redstone-only table. `bedrock_to_java`
//! / `java_to_bedrock` delegate first to the shared, validated
//! registry translator (`registry::Registry::
//! bedrock_block_state_to_velors` /
//! `velors_block_state_to_bedrock`, the same one
//! `velors_adapter` and `structures` harmonize on), so every
//! canonical Bedrock state (15162) and every representable
//! Velors state crosses with all of its properties -- chest /
//! furnace `cardinal_direction`, stair `weirdo_direction` +
//! `upside_down_bit`, slab `vertical_half` / double slabs,
//! cauldron liquid+fill scale, snow vs snow_layer, portal,
//! light_block_N, weighted-plate `power`, bell toggle,
//! sculk phase, candles/pickles/charges offsets, wall/vine
//! connection bits, ... -- instead of the old partial rows
//! that dropped or mis-scaled them. The hand table below is
//! now only the tolerant fallback for views/states the strict
//! registry translator refuses (live extra states such as
//! target/sculk `redstone_signal`, which Bedrock carries but
//! the canonical registry does not; aux-colour bed/banner;
//! Bedrock-only blocks; Velors states carrying Java-only
//! connection shapes), and its rows were fixed to agree with
//! the registry (oak_trapdoor -> generic `trapdoor`, not the
//! nonexistent `wooden_trapdoor`; cauldron fill 0..6 <->
//! level 1..3 on `*_cauldron`; `snow` <-> `snow_block`).
//! `chain` stays `chain` both ways (registry convention;
//! Velors's 26.3 `iron_chain` is still accepted on the way
//! back and lands on Bedrock `chain`).
//! `DropResources` now maps to real `Effect::Drop`s
//! via `pop_drops_full`/`pop_drops` (was Custom 2002), note
//! block sounds map to `Effect::NotePlay` with pitch decoded,
//! and non-dispense `BlockEvent` kinds get distinct Custom
//! payloads (2001 brushable, 2003 hatch, 2004 portal_spawn,
//! 2005 golem, 2006 other) instead of one lumped code.
//!
//! BH fluid/scheduled-delay audit (2026-12-15): native fluid tick
//! now mirrors Velors `FlowingFluid.tick` -- non-source cells
//! recompute their level from neighbours every tick
//! (`getNewLiquid`: source formation, falling-from-above,
//! amount = highest neighbour - dropOff, empty at <= 0) and
//! spread in the same tick; lava level rises reschedule at
//! `getSpreadDelay` (3/4 chance of 4x delay); slope search uses
//! vanilla `getSlopeFindDistance` (water/nether-lava 4, overworld
//! lava 2); basalt needs soul soil + blue ice (not water);
//! water flowing sideways into lava converts the lava cell;
//! falling fluid is canonical depth 8 / amount 8; fire's first
//! tick is 30+rand(10) (was flat 20) and gravity blocks fall on
//! a scheduled tick (2, dragon egg 5) instead of instantly on
//! neighbour update. Block ticks (fire) drain before fluid
//! ticks due the same tick, as in vanilla's separate containers.

//! BH block-tick lane (2026-12-16): live native path (server
//! `tick_block_engines` -> `BlockTickEngine::tick`; VelorsBridge
//! still needs prepared resources + coordinator attach, neither
//! in this file's gift) now delegates fluid delay/amount/
//! replace/resistance/random-tick/drip decisions directly to
//! vendored `velors_world::level::fluid_*` + `FluidState`, and
//! random-tick rates were re-synced to vendored
//! `crates/velors-world/src/level/tick.rs::random_tick_block`
//! (sapling/propagule 1/7, cocoa/sweet-berry 1/5, nether wart
//! 1/10, beetroot/torchflower 2/3 gate, bamboo sapling/stalk
//! 1/3, cactus/reeds deterministic age, crop-speed base 1.0,
//! stem one-direction fruit + attached stem, farmland rain
//! hydrate + deterministic revert, leaves distance-7 decay,
//! mushroom 1/25 + density cap, lit redstone ore decay,
//! nether-portal piglin roll). Bedrock boundary kept: names
//! (`reeds`, `lit_*_redstone_ore`, `attached_*_stem`), states
//! (`growth`, `moisturized_amount`, `age_bit`) and particle ids
//! stay Bedrock. `velors_gameplay` has no pure block-tick
//! decision callable without client `Levels`/`BlockEntity`
//! types (block_entity_ticks/cauldron_contents), so none is
//! faked here; its ticking runs only via the bridge's
//! `tick_block_entities` when attached. Checklist BH50/BH56/
//! BH66/BH67 partial; BH52 light: see wave2/3 + current-state
//! note below (live on the engine path, still partial).
//!
//! BH wave2/3 (2026-12-16) + current state, corrected after the
//! coordinator wiring landed (this header previously said
//! "server-READY, not live" and "`src/server.rs` still has zero
//! `LightCache`/`LightWorld` references" -- both stale, do not
//! resurrect them): [`LightCache`] + [`LightWorld`] ARE live on
//! the engine path. `Game` owns `light_cache: LightCache`
//! (`server.rs` field + `LightCache::default()` in `Game::new`)
//! and every `EngineWorld` construction is wrapped in
//! `LightWorld::new(&mut ew, &self.light_cache,
//! self.time_of_day)` -- one wrap per `EngineWorld`
//! construction (grep `LightWorld::new` in `server.rs` for
//! the current count; do not restate a number here, it goes
//! stale): `tick_block_engines` (two wraps: block-tick +
//! redstone tick, pressure-plate updates),
//! `notify_block_changed`, the effect drives (two),
//! trapped-chest signal, jukebox playback signal, container
//! tick, and hand-block lever + note-block click (two).
//! Invalidation:
//! `notify_block_changed` invalidates the changed cell up
//! front, engine changed-cell loops invalidate after the drive,
//! and writes through `LightWorld::set_block` invalidate only
//! on light-class change (opacity/emission), so wire/fluid/fire
//! state churn does not drop up to 27 sections. Separate
//! sky/block channels; End (dim 2) combined light keeps
//! `END_AMBIENT_FLOOR` = 4 (old crude model's floor, combined
//! channel only, not a vanilla ambient claim); nether no floor.
//! `EngineWorld::light` (crude surface/time model, interior 4,
//! no block light) still exists underneath but is bypassed
//! wherever the wrapper is used -- which today is every engine
//! drive; it remains a trap for any future unwrapped
//! `EngineWorld` consumer, not the live value.
//!
//! BH52 stays PARTIAL, documented plainly, even though the
//! engine path is live: (a) the BFS is a LOCAL Bedrock
//! name-table flood fill, not Velors's light engine copied --
//! Velors keeps light in its chunk layer (registry
//! emission/dampening facts), not a callable public door here;
//! opacity is name-approximated (slab/stair/fence/wall/door/
//! trapdoor dampen 1, leaves 1, water 1, ice 3, full cubes 15;
//! no shape/voxel model), sky enters only at the box top where
//! `sky_visible` holds (occlusion above the 15-block margin is
//! not modelled), and there are no incremental relight queues
//! -- a miss recomputes the whole 46^3 box; (b) consumers
//! outside the engine path do not read this light yet --
//! mob-spawn light, undead burn, and the daylight detector
//! (still a pure time triangle in `redstone.rs`) need their
//! own wiring; (c) the allocation-free `light_class`
//! override HAS landed server-side: `EngineWorld` serves
//! each cell from a precomputed runtime-id
//! [`LightClassTable`] (packed-u8, binary-search lookup,
//! built once in a server `OnceLock` from registry
//! `by_hash` rows through [`light_class_with`], the same
//! table code the trait default derives from, so values
//! agree by construction; [`LIGHT_STATE_KEYS`] is the
//! contract for which state keys that build must feed).
//! A cache miss is therefore 97,336 table reads, not
//! allocating `block()` reads -- the allocating derivation
//! survives only as the explicit unknown-runtime-id
//! fallback in the override, never a neighbour entry;
//! (d) none of it is phone-proven. Do not mark BH52 complete on the wiring alone.
//!
//! BH block-tick dead-ring lane (2026-12-16, this file
//! only; `docs/audit-freeze/blocktick-dead.md` executed):
//! the test-only light helper ring is deleted (name-only /
//! state-slice class helpers, table builder/lookup/length
//! conveniences, cache hit/miss + section-count
//! observability with its counters, the one-off light-box
//! wrapper, and the wrapper inner accessor), and
//! `LightCache::new`/`cell` are private. Tests pin the same
//! values through the live API plus a counting test world
//! (one miss = 46^3 `light_class` reads, a hit = 0), so
//! hit/miss, class-change-only invalidation, bounded
//! eviction, and `invalidate_all` stay behaviourally
//! pinned. `invalidate_all` is KEPT for the server lane to
//! wire on reload/reset (still zero production callers --
//! not claimed wired); `LIGHT_STATE_KEYS` stays as the
//! emission-key contract pin. No light values changed.
//! No cargo run in this lane.
//!
//! Bridge, unchanged and separate from light: attach is
//! idempotent for the same handle (parity with `redstone.rs`),
//! [`BlockTickEngine::velors_ready`] reports a poisoned lock,
//! [`BlockTickEngine::detach_velors`] resumes native, and
//! [`BlockTickEngine::try_attach_velors`] is the one-call
//! coordinator path (`Ok(handle)` -> share the same handle with
//! `redstone.attach_velors(handle)`; `Err` -> native queues
//! untouched), failing fast with the missing file names
//! (`NotFound`) before any load attempt. While attached, `tick`
//! no longer lets the native neighbour/scheduled queues grow
//! unbounded: non-custom scheduled entries become Velors
//! neighbour notifies, due `Custom` entries (composter) still
//! fire, future `Custom` entries are retained.
//! [`VelorsBridge::missing_resources`] probes the five
//! required files without attempting a load. Re-verified
//! 2026-12-16: none of the five resource files exists anywhere
//! under `~/workspace/velors`, and `server.rs` never
//! calls `attach_velors`/`VelorsBridge::load`/
//! `try_attach_velors`, so the bridge is attach-ready but NOT
//! attached -- shipping prepared resources under e.g.
//! `cfg.data_dir.join("velors-resources")` plus the
//! `try_attach_velors` call in `Game::new` (bind the `Game`
//! literal, seed `cfg.world_seed`; recipe on
//! `VelorsBridge::load`) is the remaining coordinator step.
//! Light being live does not make the bridge attached.
//! BH block-tick fail/audit lane (2026-12-16): no block_tick
//! test FAILED in /tmp/bh-test-full2.log (all 36 failures are
//! other modules); its three in-file warnings were real bugs
//! and are fixed at root -- duplicate #[test] (ran twice),
//! dead sky assignment, and the unreachable structure_block
//! `mode` arm (shadowed by comparator mode). Production-path
//! audit also fixed: concrete-powder hardening unreachable
//! behind the gravity return; light_block_N opaque/emission
//! 0; unlit redstone_lamp emitting 15; campfire 14 and
//! doused campfires still emitting (now 15/10, extinguished
//! honoured, LIGHT_STATE_KEYS grows to six); tinted_glass
//! transparent via the glass rule; LightCache could cache a
//! pre-write slice when invalidation landed mid-compute
//! (generation guard). Regression test:
//! bh_light_and_powder_root_cause_regressions. No cargo run
//! in this lane; coordinator test run still owed.
//!
//! BH sculk lane (2026-12-16): vibration bridge landed in this
//! file, native path included (not bridge-attach-only).
//! Emission: [`BlockTickEngine::queue_game_event`] is the
//! coordinator door for Bedrock event sources (step/place/
//! shoot/... with sneak suppression at the source), and
//! Velors `LevelEvent::GameEvent` now maps to
//! [`Effect::GameEvent`] in `map_event` instead of `_ => {}`;
//! GameEvents returned by [`BlockTickEngine::tick`] are
//! already scanned by the engine, GameEvents from a direct
//! [`VelorsBridge::notify_changed`] / `set_block` /
//! `with_level` drive must be forwarded by the coordinator
//! through `queue_game_event`. Scan: a vanilla-shaped
//! listener index (sensors/shriekers learned from changed
//! cells in `tick`, seedable via
//! [`BlockTickEngine::register_sculk_listener`] on chunk
//! load) is scanned per emission with
//! `live48::sculk::plan_sensor_activation` (radius/phase/
//! wool occlusion/calibrated filter/distance power/travel
//! ticks) and the shrieker radius-8 gate; arrivals write
//! `sculk_sensor_phase`/`redstone_signal` (active -> cooldown
//! -> inactive timers) and shrieker `active`, and report
//! [`Effect::SculkSensorActivated`] (coordinator:
//! `redstone.set_source(power, active_ticks)` + comparator
//! `signal` + click sound) / [`Effect::SculkShriek`]
//! (warning already activated on the engine's per-actor
//! `ShriekerWarning` map; coordinator applies Darkness /
//! warden from the carried outcome and plays the shriek).
//! [`VelorsBridge::with_level`] is the generic door that
//! makes the `live48::sculk::*_velors` delegations
//! reachable over the real `BridgeLevel` + per-dimension
//! `Ticks`. Still coordinator-owed (other files): emission
//! call sites in server.rs, listener seeding for
//! pre-existing chunk content, `BlockWorld::
//! sculk_back_signal` override (calibrated sensors plan
//! `None` until it is read -- never unfiltered), the three
//! new `Effect` match arms, and `engine.peaceful` sync. No
//! cargo run in this lane.
//!
//! BH sculk/block-tick audit lane (2026-12-16, this file only):
//! production-caller audit (grep, this tree): `tick` /
//! `on_block_changed` / composter / bonemeal / conduit /
//! light doors ARE live from `server.rs`; every sculk door
//! (`queue_game_event`, `register_sculk_listener`,
//! `peaceful`, `BlockWorld::sculk_back_signal`) and the three
//! sculk `Effect` arms still have ZERO production callers --
//! `server.rs::apply_block_effects_depth` matches `Effect`
//! with no wildcard and no GameEvent/SculkSensorActivated/
//! SculkShriek arms, so that match is non-exhaustive until
//! the coordinator lands them (not fixable from this file).
//! Catalyst gap closed here: engine-owned
//! `live48::sculk::CatalystState` per known catalyst cell
//! (learned from changed cells like listeners, seedable via
//! `register_sculk_catalyst`), coordinator death door
//! `catalyst_death_charge` (nearest catalyst within
//! `CATALYST_RANGE` = 10,
//! vendored `add_cursors` charge intake, Bedrock `bloom`
//! pulse written + cleared on engine timers), and -- while
//! the Velors bridge is attached -- per-tick vendored
//! cursor spread via `update_cursors_velors` through
//! `with_level`. Native (unattached) spread is NOT faked:
//! cursors/charge are retained, only bloom runs, until the
//! bridge attaches or a native spreader is copied.
//! Local duplicates deleted: sensor phase ints now go
//! through `SensorPhase::bedrock_int`/`java_name` (engine
//! timers + both translator rows), shrieker radius derives
//! from `sculk_sensor_radius(false)` instead of a typed
//! 64.0, translator target/sensor rows call
//! `live48::sculk::is_sensor`. No cargo run in this lane.
//!
//! BH sculk/block-tick lane (2026-12-16, this file only;
//! supersedes the two paragraphs above where they conflict):
//! coordinator state re-audited by grep. LANDED in server.rs:
//! the three `Effect` arms in `apply_block_effects_depth`
//! (GameEvent = already-scanned acknowledgement, never
//! re-queued; SculkSensorActivated = `sculk_comparator`
//! signal insert + `redstone.set_source(power, active_ticks)`
//! + clicking sound unless waterlogged, comparator read via
//! `EngineWorld::comparator_input` while `now < active_until`;
//! SculkShriek = shriek sound + Darkness within
//! `SHRIEKER_DARKNESS_RANGE` + warden spawn when
//! `outcome.summon_warden && can_summon` and no warden within
//! `WARDEN_EXCLUSION_RANGE`) and `engine.peaceful` sync in
//! `tick_block_engines` (`difficulty == 0`); exactly one
//! copy of each arm in the match (grep-verified). STILL ZERO
//! production callers in server.rs: `queue_game_event`
//! (no step/place/shoot/... emission, sneak suppression
//! likewise), `register_sculk_listener` /
//! `register_sculk_catalyst` seeding (changed-cell learning
//! only, pre-existing chunk content unindexed),
//! `BlockWorld::sculk_back_signal` override (calibrated
//! sensors still plan `None`, inert never unfiltered),
//! `catalyst_death_charge`, `share_shrieker_blame`, and
//! warning seed/persistence (`set_shrieker_warning` /
//! `shrieker_warning`). Until emission lands, no vibration
//! reaches the scan in live play however complete it is.
//! This lane adopts the live48 pass-7 presets instead of
//! open-coding them here: `ListenerKind::of` (learn + scan
//! dispatch), `SensorCandidate::from_view`,
//! `SensorActivationPlan::arrival`/`busy_until`,
//! `ShriekerCandidate::from_view` +
//! `plan_shrieker_activation`, `nearest_catalyst` +
//! `CATALYST_RANGE`, `is_catalyst`/`is_shrieker`/
//! `shrieker_active`/`shrieker_can_summon`, and the local
//! `resonate_event` copy is deleted in favour of a re-export
//! of `live48::sculk::resonate_event` (single owner).
//! Occlusion sampling now runs only after a plan exists
//! (same verdicts, no line sampling for out-of-radius /
//! busy / filter-mismatched listeners). No cargo run.
//!
//! BH block-tick adoption lane (2026-12-16, this file only):
//! fluid bucket item + pickup/empty sounds now delegate to
//! vendored `velors_world::level::{fluid_bucket,
//! fluid_pickup_sound, fluid_empty_sound}` (buckets.rs
//! `Fluid.getBucket`/`getPickupSound`/`playEmptySound`)
//! instead of hard-coded cauldron strings -- water/lava
//! scoop in `CauldronState::use_bucket` consumes
//! [`fluid_bucket_item`]; powder snow stays a local Bedrock
//! row (Velors has no powder-snow fluid kind). Rail shape
//! vocabulary is now vendored `velors_world::level::
//! RailShape` ([`rail_shape`] is the decision, Bedrock
//! `rail_direction` ints are derived from it in one match);
//! the connection decision itself stays local because
//! Velors's `RailState` is `pub(crate)` -- not claimed as
//! copied. No cargo run in this lane.
//!
//! BH block-tick adoption lane, continued (2026-12-16, this
//! file only): facing-name translation now delegates to
//! vendored `velors_world::level::states::{direction_name,
//! direction_from_name}` + `Direction::opposite`/`ALL`
//! (`Direction`'s repr order Down..East is exactly Bedrock's
//! `facing_direction` 0..5; the old east/west fallbacks for
//! out-of-range/unknown input are preserved), and the bridge
//! note-block instrument decode now looks the sound suffix up
//! in vendored `velors_world::level::data::INSTRUMENTS`
//! (all 27 `NoteBlockInstrument` names, incl. trumpet
//! oxidation stages and mob-head `imitate.*`, with
//! `ender_dragon` -> `dragon`) instead of a local substring
//! match -- which also fixes `iron_xylophone` being shadowed
//! by the earlier `xylophone` arm and trumpet/mob-head
//! instruments falling back to `harp`. Unknown suffixes still
//! answer `harp`, the old default. No cargo run in this lane.
//!
//! BH block-tick lane (2026-12-16, this file only): pitcher /
//! torchflower crop completion on the live native random-tick
//! path, harmonized from Velors `pitcher_grow` /
//! `crop_state_for_age` / `crop_max_age` (tick.rs/bonemeal.rs).
//! Pitcher was a plain single-cell crop: it never grew its
//! upper half, and an existing upper half failed `can_survive`
//! (farmland demanded below it) and popped on neighbour
//! update. Now the lower half owns growth (an upper-half
//! sample resolves to it), growth >= 3 writes/repairs the
//! upper half (`upper_block_bit`, same `growth`), the light
//! gate is Velors's >= 8 at the lower half, and support/pop
//! drops treat the halves as one plant. Torchflower max is
//! 2 (was 3) and reaching it transforms the crop into
//! `minecraft:torchflower` instead of sitting as a mature
//! crop forever; a crop already at growth >= 2 (bonemeal
//! writes the state only -- `BonemealAction::Grow` cannot
//! rename, so the immediate bonemeal transform is still a
//! coordinator/server arm owed) transforms on its next
//! random tick, and dry farmland under the flower no longer
//! reverts (`maintains_farmland`). No cargo run in this lane.
//!
//! BH block-tick lane (2026-12-16, this file only):
//! eyeblossom + frosted-ice + melt-light completion on the
//! live native path, harmonized from Velors
//! `timeline.rs::{eyeblossom_tick,potted_eyeblossom_tick}`
//! and `tick.rs::frosted_ice_tick` / `Class::{Ice,SnowLayer}`.
//! Potted eyeblossoms now random-tick (they never did);
//! a plain eyeblossom transform plays the open/close sound
//! and cascade-schedules same-state neighbours in the
//! 7x5x7 box at `dist*5..=dist*10` (new
//! [`TickKind::Eyeblossom`], persistence code 7; the
//! transform cell itself is skipped -- Velors's delay-0
//! self-schedule is an observable no-op). Frosted ice is
//! no longer a random-tick approximation: neighbour update
//! (placement) and a random sample of pre-existing ice
//! schedule [`TickKind::FrostedIce`] (code 8) 20..=40
//! ticks out, and the scheduled tick copies Velors
//! (`rand(3)==0 || fewer than 4 frosted neighbours`, then
//! brightness `> 11 - age - dampening`, slight-melt,
//! neighbours rescheduled, else self rescheduled).
//! Ice/snow-layer melt now reads the BLOCK-light channel
//! (Velors `block_light > 11 - dampening` / `> 11`), not
//! combined light -- daylight no longer melts them -- and
//! ice melting in the nether (dim 1, water evaporates)
//! leaves air instead of water. Bedrock boundary: sound
//! ids are Bedrock `block.eyeblossom.open/close` (the
//! Java `_long` random-tick variants are unverified on
//! Bedrock, so not emitted); melt drops stay none.
//! No cargo run in this lane.
//!
//! BH coral_direction fix (2026-12-16, urgent): the partial
//! translator shared the generic `direction` table
//! (0=south, 1=west, 2=north, 3=east) for Bedrock
//! `coral_direction`, whose real table is 0=west, 1=east,
//! 2=north, 3=south (registry's dedicated
//! `coral_direction_name`/`coral_direction_of`). Both
//! partial rows now use local mirrors of those helpers;
//! generic `direction` (cocoa) unchanged. Regression:
//! `bh_coral_direction_own_table_both_ways`. No cargo run.
//! Re-verified 2026-12-16 against `registry.rs`
//! `coral_direction_name`/`coral_direction_of`: identical
//! 0=west, 1=east, 2=north, 3=south both ways.
//!
//! BH waxed-copper fix (2026-12-16, urgent cross-lane):
//! `waxed_variant` built `waxed_{short}`, inventing the
//! nonexistent Bedrock `waxed_copper_block` for
//! `copper_block`. Plain copper is the one irregular
//! family in `data/block_registry.txt`: `copper_block`
//! waxes to `waxed_copper` (and `exposed_copper` scrapes
//! back to `copper_block`, handled in items.rs, which
//! this now mirrors). Regression:
//! `bh_waxed_variant_plain_copper_irregular`. No cargo run.
//!
//! BH block-tick lane (2026-12-16, this file only):
//! sniffer_egg / frogspawn / creaking_heart scheduled ticks
//! on the live native path (were absent entirely), harmonized
//! from Velors hooks.rs onPlace delays + timeline.rs
//! `sniffer_egg_tick` + creaking.rs `heart_tick`.
//! [`TickKind::Hatch`] (code 9) / [`TickKind::Heart`]
//! (code 10), persistence export/import included; neighbour
//! update schedules (dedupe = placement clock kept).
//! Sniffer: 24000/3 (+rand300) per crack, halved on
//! moss_block; frogspawn 3600..12000, floats on water
//! (`can_survive` fixed -- was solid-below, so it popped);
//! heart: `active` = pale_oak_log both axis ends + night
//! 12600..=23400, 20t recheck. `pale_hanging_moss`
//! support rule added. Hatch spawns = `Effect::Custom`
//! 2003 (bridge payload); server arm (snifflet/tadpoles)
//! still coordinator-owed. No cargo run.
//!
//! BH leaves-irregular fix (2026-12-16, this file only):
//! registry audit (`data/block_registry.txt` drop field).
//! Bedrock flowering azalea leaves are
//! `azalea_leaves_flowered` (Java `flowering_azalea_leaves`
//! only in the translator row): the `_leaves` suffix tests
//! missed it everywhere, so it never decayed, was inert to
//! fire, and read opaque; `flammability` even named the
//! Java block. Decay/break sapling drops built
//! `{base}_sapling`, inventing `azalea_sapling` and
//! `mangrove_sapling` (neither in registry/item table):
//! azalea leaves drop `azalea`, flowering drop
//! `flowering_azalea`, mangrove leaves drop stick only
//! (propagules hang, they are not a leaf drop). One
//! `is_leaves` / `leaf_sapling_drop` pair now owns this.
//! Regression: `bh_leaves_irregular_azalea_mangrove`.
//! No cargo run.
//!
//! BH sculk emission-surface lane (2026-12-16, this file
//! only): typed [`VibrationSource`] (every frequency-bearing
//! 1.21.50 event, names owned here, frequency still read
//! from `live48::sculk::vibration_frequency` -- no second
//! table) + [`VibrationEmission::from_source`] +
//! [`BlockTickEngine::queue_vibration`], so coordinator
//! emission sites are one typed call and sneak suppression
//! (step/swim/flap) lives in this file instead of being
//! re-implemented (or forgotten) at every server call site.
//! `queue_game_event` (raw string) stays the bridge-forward
//! door. Still coordinator-owed: the server.rs call sites
//! themselves -- until they land no live vibration is
//! emitted, however ready this surface is. No cargo run.
//!
//! BH canonical-name audit (2026-12-16, this file only):
//! registry audit (`data/block_registry.txt` name field vs
//! native-path match arms; translator rows excluded). A
//! family of blocks was matched ONLY under its Java name,
//! so the canonical Bedrock spelling fell through every
//! native table: `frog_spawn` (Java `frogspawn`, not even
//! a registered alias) never scheduled its hatch tick,
//! never hatched, and had no float-on-water support rule;
//! `deadbush`, `waterlily`, `web`, `trip_wire`, `portal`,
//! `reeds`, `small_dripleaf_block`, `frame`/`glow_frame`
//! read as solid full cubes (web also opaque, portal and
//! `lit_pumpkin` emitting 0); `melon_block` missed its
//! slice drop while the stem wrote Java `minecraft:melon`;
//! `dirt_with_roots` / `pale_hanging_moss` were not
//! bonemeal-spreadable; `hardened_clay` did not support a
//! dead bush; species standing signs (`acacia_standing_
//! sign`, ...) had no support rule (only generic oak
//! `standing_sign` was listed); coloured `*_carpet` was
//! fire-inert and `*_wool` burned at the wood rate (only
//! the generic Java `carpet`/`wool` rows existed).
//! Canonical names now sit beside the legacy spellings
//! (world storage preserves the writer's spelling, so the
//! Java arms stay as aliases); the stem fruit write is
//! canonical `melon_block`. Regression:
//! `bh_canonical_bedrock_names_native_path`. No cargo run.
//!
//! BH registry drop-field audit (2026-12-16, this file
//! only): `pop_drops_full`/`pop_drops` re-checked against
//! the `data/block_registry.txt` drop field (counts from
//! the plain-break table in items.rs, read-only). Fixed:
//! `kelp` dropped nothing (registry: `kelp`; only
//! seagrass is shears-only), `soul_campfire` dropped
//! charcoal like a campfire (registry: `soul_soil`),
//! `tinted_glass` was grouped with plain glass as
//! no-drop (registry: itself -- note items.rs still
//! groups it no-drop, that lane owns reconciling it),
//! full `snow` read the layer `height` state it does
//! not have and gave 1 snowball (vanilla: 4), and
//! `deadbush`/`dead_bush` gave wheat seeds like grass
//! (registry: `stick`, 0..=2). Missing rows whose
//! identity fallback invented the block as its own
//! drop: `ender_chest` (8 obsidian), `beehive`/
//! `bee_nest`/`glow_lichen`/`vine`/`hanging_roots`/
//! `cave_vines`/`frog_spawn`/`turtle_egg`/`glass_pane`
//! and stained panes (nothing bare), `web`/`cobweb`
//! (string), `chorus_plant` (chorus_fruit),
//! berry cave vines (glow_berries), mature
//! `pitcher_crop` (pitcher_plant, was always the pod),
//! mushroom blocks (0..=2 mushrooms), `creaking_heart`
//! (1..=3 resin_clump) and `gilded_blackstone`
//! (itself, 10% 2..=5 gold_nugget). Regression:
//! `bh_registry_drop_field_audit`. No cargo run.
//!
//! BH cactus_flower removal (2026-12-16, this file only):
//! `column_grow` placed `minecraft:cactus_flower` on a
//! cactus at age 8 (0.1, or 0.25 at height 3) -- a
//! 1.21.70 block with no entry in the 1.21.50 registry
//! this build targets, so the write named a block the
//! client does not know. Placement and its chance roll
//! are removed; cactus keeps the 1.21.50 rule (age++
//! per random tick, new segment at age 15 below height
//! 3). Regression: `bh_cactus_no_flower_1_21_50`.
//! No cargo run in this lane.
//!
//! BH attached-stem exact-name audit (2026-12-16, this
//! file only): the next registry-vs-native-path pass
//! found the mature-stem fruit write still naming the
//! Java split `attached_melon_stem` /
//! `attached_pumpkin_stem`, neither in
//! `data/block_registry.txt` -- Bedrock keeps
//! `melon_stem` / `pumpkin_stem` and encodes attachment
//! as `facing_direction` 2..=5 toward the fruit (0/1 =
//! unattached, `growth` 0..=7; same reading as the
//! registry translator). The write now keeps the
//! canonical stem name + growth and sets the cardinal
//! facing, and `crop_grow` no longer re-fruits an
//! already-attached stem (the old Java name also hid it
//! from the crop dispatch, so this gate is what stops
//! a second fruit once the name is canonical). Legacy
//! stored `attached_*_stem` spellings now read as stems
//! in solidity / farmland support / water-breakable /
//! seed drops instead of solid full cubes dropping
//! themselves. Regression:
//! `bh_attached_stem_canonical_bedrock_name`. No cargo.
//!
//! BH light-emission exact-name audit (2026-12-16, this
//! file only; snapshot md5 2b23487671e1765c8cd04f6883a2539d,
//! 13560 lines, unchanged before this lane; attached-stem
//! canonical + potted-eyeblossom internal-spelling
//! decisions noted, neither reopened): registry-vs-
//! `light_emission_with` pass. `lit_deepslate_redstone_ore`
//! emitted 0 (only `lit_redstone_ore` was listed, though
//! random-tick/translator rows pair them); coloured
//! `*_candle_cake` emitted 0 (the `_candle` suffix test
//! misses `_candle_cake`, only plain `candle_cake` was
//! listed); the whole copper-bulb family emitted 0 lit
//! or not (no row at all; lit = 15/12/8/4 by oxidation
//! stage, waxed included, `lit` state already in
//! `LIGHT_STATE_KEYS`); legacy stored `wall_torch` /
//! `soul_wall_torch` / `redstone_wall_torch` emitted 0
//! though pop-drop/support rows accept those spellings.
//! Lava-filled `cauldron` still emits 0 here: its liquid
//! is the string state `cauldron_liquid`, which the
//! int-only allocation-free accessor + six-key
//! `LIGHT_STATE_KEYS` contract cannot carry -- owed
//! cross-file, not faked. Regression:
//! `bh_light_emission_exact_names`. No cargo run.
//!
//! BH solid/opacity exact-name audit (2026-12-16, this
//! file only; snapshot md5 35da3b1c5bab895a260cf5a2a2614a14,
//! 13680 lines, unchanged before this lane): registry
//! solid field (`data/block_registry.txt`, the flag the
//! live `entities::is_solid_block_name` override serves)
//! vs the [`is_solid_name`] fallback, which also drives
//! [`light_opacity_name`] (non-solid = opacity 0, else
//! slab/stair/fence/wall/door/trapdoor = 1, else 15).
//! 41 canonical registry names are solid=0 there but read
//! solid + opaque 15 here: `blue_orchid` (the `_flower`
//! suffix misses it), the coral plants and wall fans
//! (`contains("coral_fan")` misses `*_coral_wall_fan`),
//! `cave_vines_{body,head}_with_berries`, `chalkboard`,
//! `closed_eyeblossom` / `open_eyeblossom`, the four
//! `colored_torch_*`, `frog_spawn`, `moving_block`,
//! `pale_hanging_moss`, `piston_arm_collision` /
//! `sticky_piston_arm_collision`, `powder_snow`,
//! `resin_clump`, `sculk_vein`, `sea_pickle`,
//! `structure_void`, `underwater_torch`. Legacy stored
//! spellings this file already accepts elsewhere had the
//! same hole: `frogspawn`, `wall_torch` /
//! `soul_wall_torch` / `redstone_wall_torch`,
//! `powered_rail`. All now read non-solid / opacity 0;
//! coral via `_coral` + `_coral_wall_fan` suffixes
//! (`*_coral_block` stays solid). The reverse direction
//! is deliberately NOT forced to the registry flag:
//! carpet/candle/hanging-sign rows are solid=1 there but
//! non-solid here, and partial-shape blocks the registry
//! calls solid (anvil, bed, cake, chest, lantern, ...)
//! still read opaque 15 -- that shape-opacity model is
//! the documented BH52 approximation, owed separately,
//! not an exact-name fix. Regression:
//! `bh_solid_opacity_exact_names`. No cargo run.
//!
//! BH dead-light-ring follow-up (2026-12-16, this file
//! only; snapshot 13,787 lines, sha256 5966737f... before
//! this lane): the dead ring itself was already cut (see
//! the dead-ring note above; re-grep this lane: zero hits
//! for the deleted helpers in `src/`+`tests/`+`examples/`,
//! `LightCache::new`/`cell` private, `invalidate_all` kept
//! with zero production callers, `LIGHT_STATE_KEYS` kept).
//! Next exact audit rows closed here: (1) the wave5 table
//! test still pinned pre-audit sea_pickle opacity 15,
//! contradicting `bh_solid_opacity_exact_names` (0) --
//! now (0, 12), emission unchanged; (2) stale "nine sites"
//! wrap count removed from both doc spots (plan-1197 P0:
//! no restated number; jukebox wrap added to the list,
//! 10 wraps in `server.rs` at this snapshot); (3)
//! supervisor-verify S3 test rows: campfire/soul_campfire
//! (+ light_block_7/lamp/tinted_glass) in the
//! LIGHT_STATE_KEYS panic-accessor list and the
//! view-table agreement cases, and a generation-guard
//! test (`bh_light_cache_mid_compute_invalidation_not_
//! cached`) pinning that a mid-compute invalidation is
//! served once but not cached. No light values changed.
//! No cargo run in this lane.
//!
//! BH flammability canonical exact-name audit
//! (2026-12-16, this file only; snapshot 13,881 lines,
//! sha256 a6667b35... before this lane, sea_pickle
//! opacity pin already fixed, BH52 stays PARTIAL):
//! registry-vs-[`flammability`] pass, one cluster.
//! Bare canonical oak/bed names fell through every
//! `_suffix` arm and read fire-inert: `bed` (the one
//! Bedrock bed, colour is a state), `fence_gate` and
//! `trapdoor` (oak) -- now the existing wood rate
//! (5, 20), no new values. Reverse direction: the
//! whole crimson/warped family read (5, 20) through
//! the generic `_planks`/`_stairs`/`_slab`/`_fence`/
//! `_door`/`_trapdoor`/`_button`/`_pressure_plate`/
//! `_sign`/`_stem`/`_hyphae` suffixes (34 registry
//! names incl. `stripped_crimson_stem`), though
//! nether wood never burns (same rule crafting.rs
//! `fuel_ticks` already guards) -- now (0, 0).
//! Deliberately NOT this cluster: stone/metal suffix
//! overreach (`stone_stairs`, `iron_door`, copper
//! doors/trapdoors, `stone_button`, weighted plates
//! still read (5, 20)) and crop/mushroom `_stem`
//! (`melon_stem`/`pumpkin_stem`/`mushroom_stem`) --
//! owed as their own exact audit, not guessed here.
//! `invalidate_all` still has zero production callers
//! and stays server-lane-owed (reload/reset wiring),
//! not claimed wired. Regression:
//! `bh_flammability_canonical_exact_names`.
//! No cargo run in this lane.
//!
//! BH flammability suffix-overreach audit (2026-12-16,
//! this file only; snapshot 13,978 lines, sha256
//! c06e6de3... before this lane): the owed cluster above
//! is closed. The wood-shape suffix arm now requires a
//! wood species (`is_wood_species`: registry `_planks`
//! families + legacy `wooden_`/`darkoak_`), so the
//! 167 registry names it claimed at the wood rate
//! (5, 20) -- stone/brick/blackstone/deepslate/tuff/
//! quartz/sandstone/prismarine/purpur/end-brick stairs
//! + slabs, cut-copper stairs/slabs (waxed included),
//! iron/copper doors + trapdoors, stone/polished-
//! blackstone buttons, stone/polished-blackstone/
//! weighted pressure plates, `nether_brick_fence`,
//! petrified-oak slabs -- read (0, 0). Moss carpets
//! too: `_carpet` in that arm sat below the
//! moss-excluding carpet arm, so `moss_carpet` read
//! (5, 20) against its own (0, 0) test pin. Kept at
//! the old rate, still owed for lack of a flammability
//! table on disk (Velors facts not prepared): crop/
//! mushroom stems, `chorus_flower`, resin brick --
//! not guessed either way. Regression:
//! `bh_flammability_stone_metal_suffix_overreach`.
//! No cargo run in this lane.
//!
//! BH pop-drop identity audit (2026-12-16, this file
//! only; snapshot 14,116 lines, sha256 57ca1146...
//! before this lane): the registry drop-field pass
//! above fixed `pop_drops_full`, but `pop_drops` (the
//! support-pop / water-wash table, also the bridge
//! DropResources fallback) still invented the block
//! as its own item for canonical poppable names:
//! species `*_standing_sign`/`*_wall_sign` (bare =
//! `oak_sign`, irregular `darkoak_*` = `dark_oak_sign`),
//! `standing_banner`/`wall_banner` -> `banner`,
//! `bamboo_sapling` -> `bamboo`, `reeds` ->
//! `sugar_cane`, `chorus_plant` -> `chorus_fruit`,
//! legacy `redstone_wall_torch`/`powered_rail`, and
//! the empty-drop set (`frog_spawn`, `pale_hanging_
//! moss`, `glow_lichen`, `sculk_vein`, `vine`,
//! `hanging_roots`, `nether_sprouts`,
//! `small_dripleaf_block`, `turtle_egg`, amethyst
//! buds, coral plants/fans/wall fans) dropped
//! themselves. All now follow the registry drop
//! field; `amethyst_cluster` (4 shards) and bed
//! head/foot agree with `pop_drops_full`. Chance
//! drops with no roll parameter here (grass/fern
//! seeds, dead-bush sticks, mature wheat seeds)
//! are deliberately NOT guessed -- owed a roll-
//! carrying pop path. Regression:
//! `bh_pop_drops_registry_identity_audit`. No cargo.
//!
//! BH can-survive shadowed-arm audit (2026-12-16, this
//! file only; snapshot 14,279 lines, sha256 32a5fadb...
//! before this lane): `is_ground_plant`'s `_flower` /
//! `_roots` suffixes claimed `chorus_flower` (its chorus
//! arm below was unreachable, so a flower on end_stone
//! popped), `hanging_roots` and the solid registry
//! blocks `mangrove_roots` / `muddy_mangrove_roots`
//! (soil demanded below; the `_roots` suffix in
//! `is_solid_name` also read both mangrove roots
//! non-solid against the registry solid field), and
//! `spore_blossom` sat in the ground list though it
//! hangs from a ceiling. The precise lantern arm
//! (standing = ground, hanging = ceiling) was shadowed
//! by the hanging-sign arm above it, as were the later
//! hanging-sign / wall-sign / banner / tall-plant /
//! glow-lichen arms -- dead arms deleted, lantern rule
//! now live. `colored_torch_*` / `underwater_torch`
//! had no support rule at all (never popped). No
//! flammability values touched (chorus/stem/resin
//! still owed, no table on disk). Regression:
//! `bh_can_survive_shadowed_arms`. No cargo run.
//! BH amethyst growth lane (2026-12-16, this file only;
//! plan-2018): `amethyst_tick` now writes the growth face as
//! Bedrock `minecraft:block_face` (was stateless, so every bud
//! landed at the registry default `up`) and advances an
//! existing bud only when its `block_face` equals the growth
//! direction (missing state = registry default `up`), matching
//! Velors `budding_amethyst_tick`'s `facing == direction`
//! gate. Waterlogged: NO seam exists to set it correctly --
//! the 1.21.50 registry gives buds/cluster only `block_face`
//! (no `waterlogged`/`waterlogged_bit`), `BlockWorld` is a
//! single-runtime cell with no second liquid layer, and an
//! unknown state key would make `registry().runtime_id` fall
//! back to the default hash, losing the facing just written;
//! so no bogus state is written, buds/cluster join
//! [`is_waterloggable`] (flowing water no longer replaces
//! them), and growth into a water source still consumes that
//! cell until a coordinator second-layer seam lands. Piston:
//! no piston-breakable/immovable list lives in this file
//! (it is `redstone.rs` per plan-2018), so budding-amethyst
//! immovability is NOT fixed here -- owed to that lane.
//! Regression: `bh_amethyst_growth_facing_gate`. No cargo run.
//!
//! BH fluid wash-away audit (2026-12-17, this file only;
//! snapshot 16,249 lines, md5 f161f8d4... before this lane):
//! registry solid=0 rows vs `can_flow_into` -- a non-solid
//! cell that is neither replaceable, waterloggable nor
//! water-breakable is flowed into and overwritten with NO
//! drop (drops only fire for `is_water_breakable`). The
//! named flowers/mushrooms/fungi (no `_flower` suffix:
//! dandelion, poppy, allium, ..., eyeblossoms,
//! pitcher_plant, spore_blossom, twisting/weeping vines,
//! cave vines) vanished silently instead of washing away
//! with their registry drop; cave-vine berries now drop
//! `glow_berries` and plain cave vines nothing (identity
//! fallback invented a `cave_vines` item). The reverse
//! rows -- waterloggable non-solids the fluid replaced
//! outright: coral plants (`*_coral`, dead included;
//! fans/wall fans already matched), `mangrove_propagule`,
//! `small_dripleaf_block`, and the multiface
//! `sculk_vein` / `resin_clump` / `pale_hanging_moss` /
//! `glow_lichen` (the last also `is_replaceable`, so
//! `can_flow_into` now checks waterloggable first; no
//! other name sits in both tables). Regression:
//! `bh_fluid_wash_away_named_plants`. No cargo run.
//!
//! BH pop-drops-full count audit (2026-12-17, this file
//! only; snapshot 16,393 lines, md5 d3ec548c... before
//! this lane): plain-break counts re-checked against the
//! single plain table in `items::block_drops_enchanted`
//! at Fortune 0. `sea_lantern` gave 2..=4 prismarine
//! crystals (the Fortune cap 5 copied as the plain cap;
//! plain is 2..=3), and mature wheat / beetroot seeds
//! gave 1..=3, never the vanilla 0 (plain 0..=3; the
//! bridge DropResources caller already filters count 0).
//! `roll` is now clamped to 0..=0.999999 at entry, as in
//! items.rs, so an inclusive 1.0 cannot push any count
//! past its vanilla maximum. Regression:
//! `bh_pop_drops_full_plain_counts`. No cargo run.
//!
//! BH hand-harvest roll clamp (2026-12-17, this file
//! only; snapshot 16,474 lines, md5 a6bfab56... before
//! this lane): the roll clamp above was not applied to
//! `hand_harvest`, the other count-from-roll table --
//! an inclusive roll of 1.0 gave 4 sweet berries at
//! growth 3 (vanilla 2..=3) and 3 at growth 2 (1..=2),
//! and a negative roll could give 0 or fewer. Same
//! `clamp(0.0, 0.999_999)` at entry. Regression:
//! `bh_hand_harvest_roll_clamp`. No cargo run.
//!
//! BH cauldron no-change lane (2026-12-18, this file only;
//! snapshot 16,573 lines, md5 4f3d523b... before this lane):
//! `CauldronState` is live via `server.rs::plan_cauldron`,
//! which carried its own guard because `use_bucket` spent a
//! water bucket on an already-full plain-water cauldron for
//! no change -- the refusal now lives in this single owner
//! (partial water still fills, full dyed water still resets;
//! the server guard is redundant, not load-bearing, and is
//! that lane's to delete). `drip(&Empty)` also wrote the
//! inconsistent Empty-at-level-1 state; only water/lava/
//! powder-snow drips start a fill now. Regression:
//! `bh_cauldron_full_water_bucket_and_empty_drip`. No cargo
//! run; snapshot check still owed.
//!
//! BH pop-drop growth audit (2026-12-18, this file only;
//! snapshot 16,663 lines, md5 91d3e614... before this lane):
//! `pop_drops` (live support-pop / fluid-wash / sponge /
//! piston-pop table) ignored `growth`/`height` where the
//! deterministic part is already encoded in
//! `pop_drops_full` in this file: an unripe sweet-berry
//! bush (growth < 2) invented a berry, mature beetroot
//! gave seeds instead of the guaranteed beetroot, mature
//! cocoa/nether-wart/sweet-berry gave 1 instead of their
//! exact/minimum 3/2/2, and a snow layer gave 1 snowball
//! at any height. Chance extras (mature beetroot seeds
//! 0..=3, berry/wart roll above the minimum) stay owed a
//! roll-carrying pop path, not guessed. `hand_harvest`
//! likewise gave glow berries for plain `cave_vines`
//! (only the *_with_berries forms carry them).
//! Regression: `bh_pop_drops_growth_deterministic`.
//! No cargo run; snapshot check still owed.
//! BH can-survive lazy-solid lane (2026-12-18, this file
//! only; snapshot 17,362 lines, sha256 237551ce... before
//! this lane): `can_survive` eagerly ran up to six
//! `world.is_solid` reads (below + four sides + above) on
//! every neighbour update, even for fall-through blocks
//! (stone) and name-only arms (crops, cocoa) that never
//! consult solidity; the cocoa arm also block-read each
//! neighbour twice (`contains` then `==`). Solidity is
//! now three lazy closures evaluated only by arms that
//! need them (short-circuit order preserved, values
//! unchanged for pure reads), and cocoa binds each
//! neighbour view once. Regression:
//! `bh_can_survive_lazy_solid_and_cocoa_single_read`.
//! No cargo run; snapshot check still owed.
//!
//! BH column-height cap lane (2026-12-18, this file only;
//! snapshot 18,340 lines, md5 457161e0... before this
//! lane): cactus/sugar-cane/reeds `column_grow` walked
//! the whole contiguous column below on every random
//! tick, though the only height verdict used is
//! `height < 3` at age 15 -- a tall player-built column
//! paid O(height) allocating reads per sampled segment
//! (O(height^2) per column) to learn nothing past 3.
//! Age < 15 now increments without any height read, and
//! age >= 15 stops the walk at height 3 (at most two
//! reads below). Growth/reset/blocked-above outcomes
//! unchanged. Regression:
//! `bh_column_grow_height_walk_capped_at_three`.
//! No cargo run; snapshot check still owed.
use std::borrow::Cow;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::collections::{HashMap, HashSet, VecDeque};
use std::cmp::Ordering;
use std::sync::{Arc, Mutex};

use velors_core::chunk_alias::LevelAlias;
use velors_core::geometry::Direction;
use velors_core::neighbour_update::NeighbourUpdate;
use velors_core::position::{BlockPos, ChunkPos};
use velors_core::random::{LegacyRandom, RandomSource};
use velors_core::ticks::{
    ChunkTicks, LevelTicks, ScheduleResult, ScheduledTick,
    TickPriority, TickTypeId,
};

// Huge-mushroom pattern tables/helpers: canonical shared copy
// in `registry` (`pub(crate)`); no local mirror here.
use crate::registry::{
    huge_mushroom_faces, huge_mushroom_pattern, HUGE_MUSHROOM_FACES,
};

/// Block position (x, y, z), matching `packets::BlockPos`.
pub type Pos = (i32, i32, i32);

/// Neighbour offsets in this engine's historical order, taken from
/// Velors `Direction::normal` (BH-laneM direct logic).
pub const DIRS6: [Pos; 6] = [
    dir_pos(Direction::East), dir_pos(Direction::West),
    dir_pos(Direction::Up), dir_pos(Direction::Down),
    dir_pos(Direction::South), dir_pos(Direction::North),
];
pub const DIRS4: [Pos; 4] = [
    dir_pos(Direction::East), dir_pos(Direction::West),
    dir_pos(Direction::South), dir_pos(Direction::North),
];

/// Velors `Direction` -> Bedrock offset tuple.
pub const fn dir_pos(d: Direction) -> Pos {
    let [x, y, z] = d.normal();
    (x, y, z)
}
/// Bedrock offset tuple -> Velors `Direction` (`None` if not a
/// unit axis step).
pub fn pos_dir(d: Pos) -> Option<Direction> {
    Direction::ALL.into_iter().find(|dir| dir_pos(*dir) == d)
}
/// Pos -> Velors `BlockPos`.
pub const fn velors_pos(p: Pos) -> BlockPos {
    BlockPos::new(p.0, p.1, p.2)
}
pub fn add(p: Pos, d: Pos) -> Pos {
    let q = velors_pos(p).offset(d.0, d.1, d.2);
    (q.x, q.y, q.z)
}
pub fn short_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// One block-state value. The registry encodes booleans as Int(0/1);
/// `Bool` exists so coordinators with a richer source can pass them
/// through unchanged.
#[derive(Clone, Debug, PartialEq)]
pub enum StateVal {
    Int(i64),
    Str(String),
    Bool(bool),
}

/// A block as the engine sees it: full name (`minecraft:wheat`) plus
/// its registry states.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockView {
    pub name: String,
    pub states: Vec<(String, StateVal)>,
}

impl BlockView {
    pub fn new(name: &str) -> Self {
        BlockView { name: name.to_string(), states: Vec::new() }
    }
    pub fn air() -> Self { Self::new("minecraft:air") }
    pub fn short(&self) -> &str { short_name(&self.name) }
    pub fn is_air(&self) -> bool {
        matches!(self.short(), "air" | "cave_air" | "void_air")
    }
    pub fn int(&self, key: &str, default: i64) -> i64 {
        match self.states.iter().find(|(k, _)| k == key) {
            Some((_, StateVal::Int(i))) => *i,
            Some((_, StateVal::Bool(b))) => *b as i64,
            _ => default,
        }
    }
    pub fn boolean(&self, key: &str, default: bool) -> bool {
        match self.states.iter().find(|(k, _)| k == key) {
            Some((_, StateVal::Bool(b))) => *b,
            Some((_, StateVal::Int(i))) => *i != 0,
            _ => default,
        }
    }
    pub fn string(&self, key: &str) -> Option<&str> {
        match self.states.iter().find(|(k, _)| k == key) {
            Some((_, StateVal::Str(s))) => Some(s),
            _ => None,
        }
    }
    pub fn with_int(mut self, key: &str, value: i64) -> Self {
        self.set_int(key, value);
        self
    }
    pub fn set_int(&mut self, key: &str, value: i64) {
        if let Some(slot) = self.states.iter_mut().find(|(k, _)| k == key) {
            slot.1 = StateVal::Int(value);
        } else {
            self.states.push((key.to_string(), StateVal::Int(value)));
        }
    }
    pub fn with_str(mut self, key: &str, value: &str) -> Self {
        if let Some(slot) = self.states.iter_mut().find(|(k, _)| k == key) {
            slot.1 = StateVal::Str(value.to_string());
        } else {
            self.states
                .push((key.to_string(), StateVal::Str(value.to_string())));
        }
        self
    }
    pub fn renamed(mut self, name: &str) -> Self {
        self.name = name.to_string();
        self
    }
}

/// World access the coordinator provides. Only `block`/`set_block`
/// are required; the rest have vanilla-ish defaults the coordinator
/// should override with real data (registry solidity, light engine,
/// biome temperature, container fullness for comparators).
pub trait BlockWorld {
    fn block(&self, dim: i32, pos: Pos) -> BlockView;
    /// Write + broadcast. Called during `tick`; later reads in the
    /// same tick must see the new block.
    fn set_block(&mut self, dim: i32, pos: Pos, view: &BlockView);
    fn is_solid(&self, dim: i32, pos: Pos) -> bool {
        is_solid_name(self.block(dim, pos).short())
    }
    /// Combined light 0..=15 at pos (sky + block, time-adjusted).
    fn light(&self, _dim: i32, _pos: Pos) -> i32 { 15 }
    /// Raw block-light channel 0..=15 (no sky, no time adjust).
    /// Default falls back to combined [`Self::light`] for
    /// coordinators with no channel split; [`LightWorld`]
    /// overrides with the real channel. The Velors bridge reads
    /// this for `LevelAccess::block_light` -- feeding it combined
    /// light made daylight look like block light 15.
    fn block_light(&self, dim: i32, pos: Pos) -> i32 {
        self.light(dim, pos)
    }
    /// Raw sky-light channel 0..=15 (before time darkening).
    /// Same fallback contract as [`Self::block_light`]; the
    /// bridge reads this for `LevelAccess::sky_light` -- feeding
    /// it combined light made a torch underground look like sky.
    fn sky_light(&self, dim: i32, pos: Pos) -> i32 {
        self.light(dim, pos)
    }
    /// Identity of the underlying world, part of every
    /// [`LightCache`] section key: a cache must never serve
    /// one world's section to another world at the same
    /// coordinates. Default 0 = the cache serves a single
    /// world (the live path: one `Game`, one cache, and
    /// `EngineWorld` adapters recreated per tick, so pointer
    /// identity would be wrong there). Distinct worlds
    /// sharing one cache must return distinct nonzero ids,
    /// stable across adapter recreations for the same world.
    fn light_world_id(&self) -> u64 { 0 }
    /// Biome cold enough for water to freeze / snow to fall.
    fn is_cold(&self, _dim: i32, _pos: Pos) -> bool { false }
    /// Java-spelled biome name at `pos` (bare, e.g.
    /// `snowy_plains`), for Velors weather queries
    /// (`level/weather.rs`); None when unknown.
    fn biome_name(&self, _dim: i32, _pos: Pos)
        -> Option<&'static str> { None }
    fn sky_visible(&self, _dim: i32, _pos: Pos) -> bool { true }
    /// (opacity, emission) light class at `pos`, each 0..=15 --
    /// the only per-cell read `compute_light_box` makes (plus
    /// `sky_visible` at the box top). Default derives it from
    /// `block()` + [`light_opacity`]/[`light_emission`], which
    /// allocates a name + states per call. The live adapter
    /// overrides it (landed server-side, spec 5.3.1):
    /// `EngineWorld::light_class` resolves the cell's runtime
    /// id once and serves one binary search in a
    /// [`LightClassTable`] built once (`OnceLock` in
    /// `server.rs`) from registry `by_hash` rows through
    /// [`light_class_with`] with the registry's own state
    /// values, so a 46^3 cache miss is 97,336 table reads,
    /// not allocations, and agreement with the tables is by
    /// construction. Unknown runtime ids fall back explicitly
    /// to the allocating default derivation -- never silently
    /// to a wrong neighbour entry or a guessed class;
    /// [`LightClassTable::get`] returns `None` for exactly
    /// that decision. Any future override must keep that
    /// agreement for every state it serves, or cached light
    /// and gate logic diverge; a name-only accessor
    /// (`light_class_with(name, |_| None)`) is NOT a correct
    /// override: it assumes the state-dependent defaults
    /// (unlit furnace/campfire, candle count 1, light_block
    /// 15, ...).
    fn light_class(&self, dim: i32, pos: Pos) -> (i32, i32) {
        let view = self.block(dim, pos);
        (light_opacity(&view), light_emission(&view))
    }
    /// Comparator reading for container-like blocks (0..=15), if the
    /// coordinator tracks contents there. `None` = not a container.
    fn comparator_input(&self, _dim: i32, _pos: Pos) -> Option<i32> {
        None
    }
    /// Total viewers of the trapped chest at `pos` (both halves),
    /// for the Velors bridge's `block_entity_signal`. Default 0 =
    /// no container store behind this world.
    fn trapped_chest_viewers(&self, _dim: i32, _pos: Pos) -> u32 {
        0
    }
    /// Redstone signal entering a calibrated sculk sensor's
    /// back face (opposite its `minecraft:cardinal_direction`;
    /// vendored `calibrated_back_signal`: signal at the back
    /// neighbour travelling toward the sensor). `None` =
    /// unread: the vibration scan then plans no activation
    /// for that sensor at all (an unread filter must never
    /// degrade into an unfiltered plain sensor). `Some(0)` =
    /// read and unpowered = unfiltered. The coordinator
    /// overrides this from the redstone engine; the default
    /// keeps calibrated sensors inert rather than wrong.
    fn sculk_back_signal(&self, _dim: i32, _pos: Pos)
        -> Option<i32>
    {
        None
    }
}

/// Leaf block by Bedrock name. Every registry leaf ends
/// `_leaves` except `azalea_leaves_flowered` (Java:
/// `flowering_azalea_leaves`), which suffix tests alone
/// miss -- it then never decays and reads fire-inert/opaque.
pub fn is_leaves(short: &str) -> bool {
    short.ends_with("_leaves") || short == "azalea_leaves_flowered"
}

/// Level of a canonical Bedrock `light_block_0..=15` name.
/// Strict on purpose: `parse::<i32>` also accepted
/// `light_block_-1`, `light_block_+7`, `light_block_07` and
/// `light_block_999`, so a nonexistent/unknown name read as
/// a non-solid, replaceable, light-emitting block instead
/// of falling through to the unknown-name defaults (solid,
/// opaque, emission 0). Byte match also avoids the generic
/// integer parser on this name-table path.
fn light_block_level(short: &str) -> Option<i32> {
    match short.strip_prefix("light_block_")?.as_bytes() {
        [d @ b'0'..=b'9'] => Some(i32::from(d - b'0')),
        [b'1', d @ b'0'..=b'5'] => {
            Some(10 + i32::from(d - b'0'))
        }
        _ => None,
    }
}

/// Sapling-class drop of a leaf block, per the registry
/// drop field (`data/block_registry.txt`): regular leaves
/// drop `{base}_sapling`, but `azalea_leaves` drop
/// `azalea`, `azalea_leaves_flowered` drop
/// `flowering_azalea`, and `mangrove_leaves` drop no
/// sapling at all (stick only; `mangrove_propagule` hangs
/// from the tree, it is not a leaf drop). Building
/// `{base}_sapling` unconditionally invents the
/// nonexistent `azalea_sapling` / `mangrove_sapling`.
/// `None` = not leaves, or leaves with no such drop.
pub fn leaf_sapling_drop(short: &str) -> Option<String> {
    match short {
        "azalea_leaves" => Some("azalea".to_string()),
        "azalea_leaves_flowered" => {
            Some("flowering_azalea".to_string())
        }
        "mangrove_leaves" => None,
        _ if short.ends_with("_leaves") => Some(format!(
            "{}_sapling", short.trim_end_matches("_leaves"))),
        _ => None,
    }
}

/// Solidity fallback by name (registry `solid` flag is authoritative
/// when the coordinator overrides `is_solid`).
pub fn is_solid_name(short: &str) -> bool {
    // Bedrock light blocks are light_block_0..=15 (plus the
    // bare light_block view name): non-solid, replaceable.
    if short == "light_block"
        || light_block_level(short).is_some()
    {
        return false;
    }
    if matches!(short, "air" | "cave_air" | "void_air" | "water"
        | "flowing_water" | "lava" | "flowing_lava" | "fire"
        | "soul_fire" | "torch" | "soul_torch" | "redstone_torch"
        | "unlit_redstone_torch" | "wall_torch" | "soul_wall_torch"
        | "redstone_wall_torch" | "underwater_torch"
        | "colored_torch_blue" | "colored_torch_green"
        | "colored_torch_purple" | "colored_torch_red"
        | "lever" | "redstone_wire"
        | "rail" | "golden_rail" | "powered_rail" | "detector_rail"
        | "activator_rail"
        | "snow_layer" | "carpet" | "ladder" | "vine" | "tripwire"
        | "trip_wire" | "tripwire_hook" | "cobweb" | "web"
        | "scaffolding" | "nether_portal" | "portal"
        | "end_portal" | "end_gateway" | "bubble_column" | "kelp"
        | "seagrass" | "tall_seagrass" | "sugar_cane" | "reeds"
        | "bamboo"
        | "cactus" | "wheat" | "carrots" | "potatoes" | "beetroots"
        | "beetroot" | "nether_wart" | "cocoa" | "sweet_berry_bush"
        | "melon_stem" | "pumpkin_stem"
        | "attached_melon_stem" | "attached_pumpkin_stem"
        | "torchflower_crop"
        | "pitcher_crop" | "flower_pot" | "sign" | "standing_sign"
        | "wall_sign" | "hanging_sign" | "lily_pad" | "waterlily"
        | "frame" | "glow_frame" | "item_frame" | "glow_item_frame"
        | "pointed_dripstone"
        | "glow_lichen" | "cave_vines" | "twisting_vines"
        | "weeping_vines" | "hanging_roots" | "spore_blossom"
        | "cave_vines_body_with_berries"
        | "cave_vines_head_with_berries"
        | "frog_spawn" | "frogspawn" | "sea_pickle"
        | "sculk_vein" | "resin_clump" | "pale_hanging_moss"
        | "powder_snow" | "structure_void" | "chalkboard"
        | "moving_block" | "piston_arm_collision"
        | "sticky_piston_arm_collision"
        | "candle" | "banner"
        | "big_dripleaf" | "small_dripleaf" | "small_dripleaf_block"
        | "azalea" | "flowering_azalea"
        | "mangrove_propagule" | "chorus_flower" | "chorus_plant")
    {
        return false;
    }
    if short.ends_with("_button") || short.ends_with("_pressure_plate")
        || short.ends_with("_sapling") || short.ends_with("_flower")
        || short.ends_with("_carpet") || short.ends_with("_sign")
        || short.ends_with("_banner") || short.ends_with("_candle")
        || short.contains("coral_fan") || short.ends_with("_coral")
        || short.ends_with("_coral_wall_fan")
        // No `_roots` suffix: crimson/warped/hanging roots
        // are listed by name, mangrove/muddy roots are
        // solid registry blocks.
        || short.ends_with("_grass") || short.ends_with("_fern")
        || short.ends_with("_tulip") || short == "grass" || short == "fern"
        || short == "dead_bush" || short == "deadbush"
        || short == "dandelion" || short == "poppy"
        || short == "blue_orchid"
        || short == "closed_eyeblossom"
        || short == "open_eyeblossom"
        || short == "allium" || short == "azure_bluet"
        || short == "oxeye_daisy" || short == "cornflower"
        || short == "lily_of_the_valley" || short == "wither_rose"
        || short == "sunflower" || short == "lilac" || short == "rose_bush"
        || short == "peony" || short == "tall_grass" || short == "large_fern"
        || short == "pink_petals" || short == "torchflower"
        || short == "pitcher_plant" || short == "red_mushroom"
        || short == "brown_mushroom" || short == "crimson_fungus"
        || short == "warped_fungus" || short == "crimson_roots"
        || short == "warped_roots" || short == "nether_sprouts"
    {
        return false;
    }
    true
}

/// Blocks a fluid / falling block / fire can replace.
pub fn is_replaceable(short: &str) -> bool {
    matches!(short, "air" | "cave_air" | "void_air" | "fire"
        | "soul_fire" | "snow_layer" | "grass" | "short_grass"
        | "tall_grass" | "fern" | "large_fern" | "dead_bush"
        | "deadbush"
        | "seagrass" | "tall_seagrass" | "kelp" | "vine" | "glow_lichen"
        | "hanging_roots" | "nether_sprouts" | "crimson_roots"
        | "warped_roots" | "light_block" | "structure_void")
        || light_block_level(short).is_some()
        || short.ends_with("_flower") || short.ends_with("_sapling")
}

/// Random stream: Velors `LegacyRandom` directly (BH-laneM) --
/// the vanilla Java 48-bit LCG Velors ticks with, replacing the
/// old xorshift64* rewrite. Seeded by the coordinator; the draw
/// sequence for a given seed therefore changed to Velors's.
#[derive(Clone, Debug)]
pub struct Rng(LegacyRandom);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(LegacyRandom::new(seed as i64))
    }
    /// The underlying Velors generator (coordinator hooks that
    /// need vanilla draws beyond this wrapper).
    pub fn velors(&mut self) -> &mut LegacyRandom { &mut self.0 }
    pub fn next_u64(&mut self) -> u64 {
        self.0.next_long() as u64
    }
    pub fn next_f64(&mut self) -> f64 {
        self.0.next_double()
    }
    /// 0..n (n > 0), Velors `next_int_bound` (vanilla rejection
    /// sampling, not modulo).
    pub fn below(&mut self, n: i32) -> i32 {
        self.0.next_int_bound(n.max(1)).unwrap_or(0)
    }
    pub fn chance(&mut self, p: f64) -> bool { self.next_f64() < p }
}

/// Side effects for the coordinator, in emission order.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Spawn item entities (support pop, leaf decay, fire burn).
    Drop { dim: i32, pos: Pos, item: String, count: i32 },
    /// Replace the (already cleared) cell with a falling-block entity.
    SpawnFalling { dim: i32, pos: Pos, block: String },
    /// Grow a tree/mushroom at a sapling (coordinator runs worldgen;
    /// sapling is left in place until it does).
    GrowTree { dim: i32, pos: Pos, sapling: String },
    /// A block changed here: forward to the redstone engine
    /// (`RedstoneEngine::on_block_changed`) and observers.
    RedstoneNotify { dim: i32, pos: Pos },
    /// Fire reached TNT (or a scheduled prime is due). The
    /// coordinator must spawn the primed-TNT ENTITY (fuse 80,
    /// prime hop, `random.fuse` hiss) — not an invisible timer;
    /// see entities::prime_tnt_entity + PARALLEL_NOTES 072-tnt.
    PrimeTnt { dim: i32, pos: Pos },
    /// Dispenser/dropper/crafter rising edge (from redstone.rs).
    Dispense { dim: i32, pos: Pos },
    /// Note block struck: pitch 0..=24, instrument name.
    NotePlay { dim: i32, pos: Pos, pitch: i32, instrument: &'static str },
    Sound { dim: i32, pos: Pos, name: &'static str },
    /// Comparator/repeater/etc. scheduled redstone re-evaluation is
    /// internal to redstone.rs; this is for coordinator timers.
    Custom { dim: i32, pos: Pos, payload: i32 },
    /// BH sculk lane: a vanilla `GameEvent` (vibration)
    /// emission, from Velors `LevelEvent::GameEvent`
    /// (`map_event`) or resonance. CONTRACT for server.rs:
    /// ones returned by [`BlockTickEngine::tick`] (bridge
    /// drive, catalyst cursor spread, resonance) have
    /// ALREADY been scanned against the sculk listener index
    /// by the engine -- the coordinator arm is an explicit
    /// already-scanned acknowledgement and must NOT re-queue
    /// them (double scan / double activation); sensor and
    /// shrieker outcomes arrive as their own effects below.
    /// Ones from a direct [`VelorsBridge::notify_changed`] /
    /// `set_block` / `with_level` drive have not been
    /// scanned: forward those at the drive call site via
    /// [`BlockTickEngine::queue_game_event`] (never through
    /// the effect arm, which cannot tell the two apart).
    /// `actor` is the coordinator's stable entity/player id
    /// when known (bridge emissions carry `None`: Velors
    /// names no actor); `sourceless` emissions are heard by
    /// sensors but blame nobody (no warning/Darkness/warden).
    /// `event` is namespaced (`"minecraft:block_place"`,
    /// `"minecraft:resonate_13"`); frequency lookup strips
    /// the namespace, frequency-less events scan to nothing.
    GameEvent {
        dim: i32,
        pos: Pos,
        event: &'static str,
        sourceless: bool,
        actor: Option<u64>,
    },
    /// BH sculk lane: a sculk sensor accepted a vibration and
    /// its phase/`redstone_signal` were already written by
    /// the engine (cooldown/inactive transitions follow on
    /// engine timers, each with `RedstoneNotify`; resonance
    /// already queued internally when amethyst-adjacent).
    /// CONTRACT for server.rs: `power` (0..=15, distance
    /// based) is the live redstone source strength for
    /// `active_ticks` (30 plain / 10 calibrated) --
    /// `redstone.set_source(world, dim, pos, power,
    /// active_ticks, now, effects)`; `active_until` is the
    /// ABSOLUTE tick the active window ends (arrival +
    /// `active_ticks`, so `active_until - now` is the
    /// remaining pulse if the arm runs late); comparator
    /// read = `signal` (the vibration frequency 1..=15, NOT
    /// the power) while `now < active_until`, 0 after; play
    /// the clicking sound unless waterlogged. Do not write
    /// phase/`redstone_signal` again -- engine timers own
    /// them. Landed arm does exactly this (see header).
    SculkSensorActivated {
        dim: i32,
        pos: Pos,
        power: i32,
        signal: i32,
        active_ticks: u64,
        active_until: u64,
    },
    /// BH sculk lane: a sculk shrieker started shrieking
    /// (`active` state written by the engine, cleared after
    /// `outcome.shriek_ticks` = 90 on engine timers).
    /// Warning activation already ran on the engine's
    /// per-actor `ShriekerWarning` map when `actor` is known
    /// and the stimulus blames it (can_summon + peaceful +
    /// 200-tick cooldown gates inside `activate`); otherwise
    /// `outcome` is the shriek-only result (`counted` /
    /// `darkness` / `summon_warden` all false). CONTRACT for
    /// server.rs: always play the shriek sound; when
    /// `outcome.darkness`, apply Darkness
    /// (`SHRIEKER_DARKNESS_TICKS`) to survival/adventure
    /// players within `SHRIEKER_DARKNESS_RANGE`; when
    /// `outcome.summon_warden && can_summon`, spawn the
    /// warden unless one is within `WARDEN_EXCLUSION_RANGE`
    /// (both landed in the server arm, see header). Still
    /// owed coordinator-side: warning persistence/copy-back
    /// (`outcome.warning_level` is informational; the engine
    /// map is the live ladder -- seed it via
    /// `set_shrieker_warning`, never advance a second copy)
    /// and blame sharing (`share_shrieker_blame` for players
    /// within 16, called before the blamed emission scans).
    SculkShriek {
        dim: i32,
        pos: Pos,
        can_summon: bool,
        actor: Option<u64>,
        outcome: crate::live48::sculk::ShriekOutcome,
    },
    /// Velors `Block.pushEntitiesUp(old, new, level, pos)`:
    /// the level sim already wrote the new block; `old` is the
    /// replaced block's Bedrock view. CONTRACT for server.rs:
    /// run `velors_world::block_entity_push::
    /// push_entities_up_shapes` with old/new Bedrock collision
    /// shapes over live nonspectator players and mobs in `dim`,
    /// teleporting each selected entity up by the computed
    /// amount. (Was lumped into `Custom` payload 2006, which
    /// the coordinator dropped -- nobody was ever lifted.)
    PushEntitiesUp { dim: i32, pos: Pos, old: BlockView },
}

/// BH sculk emission surface: every frequency-bearing
/// vanilla vibration event (1.21.50), typed so coordinator
/// emission sites cannot typo an event string into a
/// silently frequency-less emission. Names only -- the
/// frequency itself is read from the single owner,
/// `live48::sculk::vibration_frequency`, via
/// [`Self::frequency`]; there is no second table here.
/// Frequency-less events (`jukebox_play`, `shriek`) are
/// deliberately absent: they scan to nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VibrationSource {
    Step, Swim, Flap,
    ProjectileLand, HitGround, Splash,
    ItemInteractFinish, ProjectileShoot, InstrumentPlay,
    EntityAction, ElytraGlide, Unequip,
    EntityDismount, Equip,
    EntityMount, EntityInteract, Shear,
    EntityDamage,
    Drink, Eat,
    ContainerClose, BlockClose, BlockDeactivate,
    BlockDetach,
    ContainerOpen, BlockOpen, BlockActivate, BlockAttach,
    PrimeFuse, NoteBlockPlay,
    BlockChange,
    BlockDestroy, FluidPickup,
    BlockPlace, FluidPlace,
    EntityPlace, LightningStrike, Teleport,
    EntityDie, Explode,
}

impl VibrationSource {
    /// Every variant, for coordinator tables/tests.
    pub const ALL: [VibrationSource; 40] = [
        Self::Step, Self::Swim, Self::Flap,
        Self::ProjectileLand, Self::HitGround, Self::Splash,
        Self::ItemInteractFinish, Self::ProjectileShoot,
        Self::InstrumentPlay,
        Self::EntityAction, Self::ElytraGlide, Self::Unequip,
        Self::EntityDismount, Self::Equip,
        Self::EntityMount, Self::EntityInteract, Self::Shear,
        Self::EntityDamage,
        Self::Drink, Self::Eat,
        Self::ContainerClose, Self::BlockClose,
        Self::BlockDeactivate, Self::BlockDetach,
        Self::ContainerOpen, Self::BlockOpen,
        Self::BlockActivate, Self::BlockAttach,
        Self::PrimeFuse, Self::NoteBlockPlay,
        Self::BlockChange,
        Self::BlockDestroy, Self::FluidPickup,
        Self::BlockPlace, Self::FluidPlace,
        Self::EntityPlace, Self::LightningStrike,
        Self::Teleport,
        Self::EntityDie, Self::Explode,
    ];
    /// Namespaced vanilla identifier carried by the
    /// emission (`"minecraft:block_place"`).
    pub fn event(self) -> &'static str {
        match self {
            Self::Step => "minecraft:step",
            Self::Swim => "minecraft:swim",
            Self::Flap => "minecraft:flap",
            Self::ProjectileLand => "minecraft:projectile_land",
            Self::HitGround => "minecraft:hit_ground",
            Self::Splash => "minecraft:splash",
            Self::ItemInteractFinish =>
                "minecraft:item_interact_finish",
            Self::ProjectileShoot =>
                "minecraft:projectile_shoot",
            Self::InstrumentPlay => "minecraft:instrument_play",
            Self::EntityAction => "minecraft:entity_action",
            Self::ElytraGlide => "minecraft:elytra_glide",
            Self::Unequip => "minecraft:unequip",
            Self::EntityDismount => "minecraft:entity_dismount",
            Self::Equip => "minecraft:equip",
            Self::EntityMount => "minecraft:entity_mount",
            Self::EntityInteract => "minecraft:entity_interact",
            Self::Shear => "minecraft:shear",
            Self::EntityDamage => "minecraft:entity_damage",
            Self::Drink => "minecraft:drink",
            Self::Eat => "minecraft:eat",
            Self::ContainerClose => "minecraft:container_close",
            Self::BlockClose => "minecraft:block_close",
            Self::BlockDeactivate =>
                "minecraft:block_deactivate",
            Self::BlockDetach => "minecraft:block_detach",
            Self::ContainerOpen => "minecraft:container_open",
            Self::BlockOpen => "minecraft:block_open",
            Self::BlockActivate => "minecraft:block_activate",
            Self::BlockAttach => "minecraft:block_attach",
            Self::PrimeFuse => "minecraft:prime_fuse",
            Self::NoteBlockPlay => "minecraft:note_block_play",
            Self::BlockChange => "minecraft:block_change",
            Self::BlockDestroy => "minecraft:block_destroy",
            Self::FluidPickup => "minecraft:fluid_pickup",
            Self::BlockPlace => "minecraft:block_place",
            Self::FluidPlace => "minecraft:fluid_place",
            Self::EntityPlace => "minecraft:entity_place",
            Self::LightningStrike =>
                "minecraft:lightning_strike",
            Self::Teleport => "minecraft:teleport",
            Self::EntityDie => "minecraft:entity_die",
            Self::Explode => "minecraft:explode",
        }
    }
    /// Vibration frequency 1..=15, from the single owner
    /// (`live48::sculk::vibration_frequency`); every variant
    /// has one by construction (test-pinned).
    pub fn frequency(self) -> i32 {
        crate::live48::sculk::vibration_frequency(
            short_name(self.event()))
            .expect("every VibrationSource is frequency-bearing")
    }
    /// Movement events a sneaking actor does not emit
    /// (vanilla: step/swim/flap only -- sneaking while
    /// placing/eating/shooting still vibrates).
    pub fn sneak_suppressed(self) -> bool {
        matches!(self, Self::Step | Self::Swim | Self::Flap)
    }
}

/// BH sculk lane: one vibration emission, the shape both
/// bridge legs carry (coordinator event sources and Velors
/// `LevelEvent::GameEvent`). `event` is the vanilla
/// identifier, namespaced or bare (`"minecraft:block_place"`
/// / `"step"`); frequency lookup strips the namespace
/// (`live48::sculk::VibrationStimulus::frequency`). Sneaking
/// suppresses movement events (step/swim/flap) at the
/// source: the coordinator must not queue those for a
/// sneaking actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VibrationEmission {
    pub dim: i32,
    pub pos: Pos,
    pub event: &'static str,
    /// Coordinator-stable entity/player id to blame, when the
    /// source names one. `None` + `sourceless == false` (the
    /// Velors bridge shape) still activates sensors and
    /// shriekers, but no warning can be charged to anyone.
    pub actor: Option<u64>,
    pub sourceless: bool,
}

impl VibrationEmission {
    /// Emission blamed on `actor` (player step, block place,
    /// projectile shoot, ...).
    pub fn blamed(dim: i32, pos: Pos, event: &'static str,
                  actor: u64) -> Self {
        VibrationEmission {
            dim, pos, event,
            actor: Some(actor), sourceless: false,
        }
    }
    /// Emission with no source entity (neighbour/shape
    /// update, resonance, destroy without an entity): heard,
    /// blames nobody.
    pub fn sourceless(dim: i32, pos: Pos,
                      event: &'static str) -> Self {
        VibrationEmission {
            dim, pos, event, actor: None, sourceless: true,
        }
    }
    /// Typed emission-surface constructor: `None` when a
    /// sneaking actor's movement event is suppressed
    /// ([`VibrationSource::sneak_suppressed`]) -- the caller
    /// queues nothing and need not re-check. `actor: None`
    /// is a sourceless emission (heard, blames nobody);
    /// `Some(id)` blames that actor. Prefer this (or
    /// [`BlockTickEngine::queue_vibration`]) at coordinator
    /// event sites; [`Self::blamed`]/[`Self::sourceless`]
    /// with a raw string remain for bridge forwarding.
    pub fn from_source(dim: i32, pos: Pos,
                       source: VibrationSource,
                       actor: Option<u64>, sneaking: bool)
        -> Option<Self>
    {
        if sneaking && source.sneak_suppressed() {
            return None;
        }
        Some(match actor {
            Some(id) => Self::blamed(dim, pos, source.event(), id),
            None => Self::sourceless(dim, pos, source.event()),
        })
    }
    /// The `live48::sculk` stimulus this emission scans as.
    pub fn stimulus(&self)
        -> crate::live48::sculk::VibrationStimulus
    {
        crate::live48::sculk::VibrationStimulus {
            dim: self.dim,
            pos: self.pos,
            event: self.event,
            sourceless: self.sourceless,
        }
    }
    /// Whether a shriek from this emission may charge a
    /// warning: an actor is named and the emission is not
    /// sourceless (the `can_summon` block half is checked at
    /// the shrieker).
    pub fn blames_actor(&self) -> bool {
        self.actor.is_some() && !self.sourceless
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TickKind {
    Fluid,
    Fire,
    Gravity,
    LeafDecay,
    ButtonReset,
    PlateReset,
    Redstone,
    Eyeblossom,
    FrostedIce,
    Hatch,
    Heart,
    CauldronDrip,
    Custom(i32),
}

impl TickKind {
    /// Velors `TickPriority` for this kind (BH-laneM): redstone
    /// re-evaluation and gravity settle before fluid/fire work due
    /// the same tick, mirroring Velors's diode/piston priorities;
    /// button/plate resets run last. Same-priority entries keep
    /// insertion order via `sub_tick_order` in `drain_cmp`.
    pub fn priority(self) -> TickPriority {
        match self {
            // Fire is a block tick, fluid a fluid tick: vanilla
            // drains the block container first, so fire beats
            // fluid due the same tick.
            TickKind::Redstone | TickKind::Gravity | TickKind::Fire => {
                TickPriority::High
            }
            TickKind::Fluid | TickKind::Eyeblossom
            | TickKind::FrostedIce | TickKind::Hatch
            | TickKind::Heart | TickKind::CauldronDrip
            | TickKind::Custom(_) => {
                TickPriority::Normal
            }
            TickKind::LeafDecay => TickPriority::Low,
            TickKind::ButtonReset | TickKind::PlateReset => {
                TickPriority::VeryLow
            }
        }
    }
    /// Stable type id for the Velors scheduled-tick record.
    pub fn type_id(self) -> TickTypeId {
        TickTypeId(match self {
            TickKind::Fluid => 0,
            TickKind::Fire => 1,
            TickKind::Gravity => 2,
            TickKind::LeafDecay => 3,
            TickKind::ButtonReset => 4,
            TickKind::PlateReset => 5,
            TickKind::Redstone => 6,
            TickKind::Eyeblossom => 7,
            TickKind::FrostedIce => 8,
            TickKind::Hatch => 9,
            TickKind::Heart => 10,
            TickKind::CauldronDrip => 11,
            TickKind::Custom(p) => 100u32.wrapping_add(p as u32),
        })
    }
    /// Inverse of [`Self::type_id`] for ticks drained back out
    /// of the Velors container.
    pub fn from_type_id(id: TickTypeId) -> Self {
        match id.0 {
            0 => TickKind::Fluid,
            1 => TickKind::Fire,
            2 => TickKind::Gravity,
            3 => TickKind::LeafDecay,
            4 => TickKind::ButtonReset,
            5 => TickKind::PlateReset,
            6 => TickKind::Redstone,
            7 => TickKind::Eyeblossom,
            8 => TickKind::FrostedIce,
            9 => TickKind::Hatch,
            10 => TickKind::Heart,
            11 => TickKind::CauldronDrip,
            n => TickKind::Custom(n.wrapping_sub(100) as i32),
        }
    }
    /// Persistence kind code (see `export_scheduled`).
    fn code(self) -> i32 {
        match self {
            TickKind::Fluid => 0,
            TickKind::Fire => 1,
            TickKind::Gravity => 2,
            TickKind::LeafDecay => 3,
            TickKind::ButtonReset => 4,
            TickKind::PlateReset => 5,
            TickKind::Redstone => 6,
            TickKind::Eyeblossom => 7,
            TickKind::FrostedIce => 8,
            TickKind::Hatch => 9,
            TickKind::Heart => 10,
            TickKind::CauldronDrip => 11,
            TickKind::Custom(p) => 100i32.wrapping_add(p),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Scheduled {
    dim: i32,
    pos: Pos,
    kind: TickKind,
    payload: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct TickConfig {
    /// `randomtickspeed` gamerule (Bedrock default 1).
    pub random_tick_speed: i32,
    /// `dofiretick` gamerule.
    pub do_fire_tick: bool,
    pub max_scheduled_per_tick: usize,
    pub max_neighbor_per_tick: usize,
}
impl Default for TickConfig {
    fn default() -> Self {
        TickConfig {
            random_tick_speed: 1,
            do_fire_tick: true,
            max_scheduled_per_tick: 4096,
            max_neighbor_per_tick: 8192,
        }
    }
}

/// Per-tick environment the coordinator supplies.
#[derive(Clone, Copy, Debug)]
pub struct TickCtx {
    pub time_of_day: i64,
    pub raining: bool,
    pub thundering: bool,
}
impl Default for TickCtx {
    fn default() -> Self {
        TickCtx { time_of_day: 6000, raining: false, thundering: false }
    }
}

/// BH sculk lane: a vibration in flight to one listener
/// (scan accepted it; it lands at `arrival`, 1 tick/block).
#[derive(Clone, Copy, Debug)]
struct PendingVibration {
    arrival: u64,
    dim: i32,
    target: Pos,
    kind: PendingVibrationKind,
}

#[derive(Clone, Copy, Debug)]
enum PendingVibrationKind {
    Sensor {
        power: i32,
        signal: i32,
        active_ticks: u64,
        active_until: u64,
    },
    Shrieker {
        actor: Option<u64>,
        sourceless: bool,
    },
}

/// BH sculk lane: phase/state timer for an activated
/// sensor/shrieker (active -> cooldown -> inactive; shriek
/// off). Engine-owned because Bedrock carries no scheduled
/// tick for these in the native path; while the Velors
/// bridge is attached its own ticks also run, and these
/// timers only re-write the same phase values (idempotent
/// state checks at fire time).
#[derive(Clone, Copy, Debug)]
struct SculkTimer {
    due: u64,
    dim: i32,
    pos: Pos,
    action: SculkTimerAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SculkTimerAction {
    SensorCooldown,
    SensorInactive,
    ShriekOff,
}

pub struct BlockTickEngine {
    pub config: TickConfig,
    /// BH sculk lane: peaceful difficulty, synced by the
    /// coordinator like `config` (a `TickConfig` field would
    /// break the coordinator's struct literal). Peaceful
    /// shriekers shriek only: no warning/Darkness/warden.
    pub peaceful: bool,
    rng: Rng,
    /// Velors scheduled-tick containers, one `LevelTicks`
    /// per dimension (vanilla: one per level). This is the
    /// only scheduled block/fluid tick queue in the native
    /// engine; schedule/dedup/drain go through it.
    scheduled: HashMap<i32, LevelTicks>,
    /// Bedrock payload sidecar: Velors's `ScheduledTick`
    /// carries only the type id, so the coordinator payload
    /// (composter/feature custom ticks, persistence export)
    /// is kept beside the container, keyed like its dedup
    /// key. Entries are removed when their tick drains.
    scheduled_payloads: HashMap<(i32, Pos, TickKind), i32>,
    /// `sub_tick_order` source for container ticks.
    seq: u64,
    neighbors: VecDeque<(i32, Pos)>,
    neighbor_set: HashSet<(i32, Pos)>,
    changed: Vec<(i32, Pos)>,
    /// Dedup sidecar for `changed`, mirroring
    /// `neighbor_set`: one entry per cell per tick however
    /// many paths report it. Without it the native tick
    /// emitted one `RedstoneNotify` (and one sculk-learn
    /// `world.block` clone) per duplicate report, and the
    /// queue grew unbounded between ticks under repeated
    /// writes to one cell. Cleared when `tick` takes
    /// `changed`, so a cell changed again during/after
    /// that tick re-queues for the next one.
    changed_set: HashSet<(i32, Pos)>,
    /// BH-lane8: direct Velors tick/redstone bridge. `None` =
    /// native rewrite below (default; no resources loaded).
    velors: Option<SharedVelorsBridge>,
    /// BH sculk lane: queued vibration emissions awaiting
    /// the next tick's scan (emission tick kept for travel
    /// timing).
    vibration_queue: VecDeque<(u64, VibrationEmission)>,
    /// BH sculk lane: listener index (dim, pos) of known
    /// sculk sensors/shriekers, vanilla `GameEventListener`
    /// registry shape. Learned from changed cells each tick
    /// and seeded by the coordinator on chunk load; stale
    /// entries are dropped at scan time.
    sculk_listeners: HashSet<(i32, Pos)>,
    /// Listener cells whose stored sensor state still needs
    /// the one-time missing-key backfill in
    /// `process_vibrations`. Filled only when a cell is
    /// registered or (re)learned from a changed cell, so a
    /// steady listener index costs no per-tick collect/sort
    /// or `world.block` clone per listener.
    sculk_backfill: HashSet<(i32, Pos)>,
    /// Vibrations in flight to listeners.
    pending_vibrations: Vec<PendingVibration>,
    /// Sensor reservation: (dim, pos) -> tick the sensor is
    /// inactive again (active window + cooldown). Gates
    /// re-planning while a vibration is in flight or the
    /// sensor is active/cooling, before the phase state
    /// alone would.
    sensor_busy_until: HashMap<(i32, Pos), u64>,
    sculk_timers: Vec<SculkTimer>,
    /// Per-actor shrieker warning ladder (actor id =
    /// coordinator-stable player id). Seed/restore via
    /// [`BlockTickEngine::set_shrieker_warning`].
    shrieker_warnings:
        HashMap<u64, crate::live48::sculk::ShriekerWarning>,
    /// BH catalyst lane: per-catalyst vendored spreader +
    /// bloom window, keyed like the listener index. Learned
    /// from changed cells, seeded on chunk load via
    /// [`BlockTickEngine::register_sculk_catalyst`]; dropped
    /// when the cell stops holding a catalyst.
    catalysts: HashMap<(i32, Pos),
        crate::live48::sculk::CatalystState>,
    /// Level chunk alias (`chunk_alias`): scheduled ticks,
    /// neighbour/changed queues and sculk keys are kept at
    /// stored positions. Default = no alias (vanilla).
    alias: LevelAlias,
}

impl BlockTickEngine {
    pub fn new(seed: u64) -> Self {
        BlockTickEngine {
            config: TickConfig::default(),
            peaceful: false,
            rng: Rng::new(seed),
            scheduled: HashMap::new(),
            scheduled_payloads: HashMap::new(),
            seq: 0,
            neighbors: VecDeque::new(),
            neighbor_set: HashSet::new(),
            changed: Vec::new(),
            changed_set: HashSet::new(),
            velors: None,
            vibration_queue: VecDeque::new(),
            sculk_listeners: HashSet::new(),
            sculk_backfill: HashSet::new(),
            pending_vibrations: Vec::new(),
            sensor_busy_until: HashMap::new(),
            sculk_timers: Vec::new(),
            shrieker_warnings: HashMap::new(),
            catalysts: HashMap::new(),
            alias: LevelAlias::default(),
        }
    }

    /// Install the level's chunk alias (once, at Game
    /// construction; restart-only like `World`'s). Also
    /// handed to the Velors bridge `Ticks` (block events)
    /// when attached / on attach.
    pub fn set_alias(&mut self, alias: LevelAlias) {
        self.alias = alias;
        if let Some(bridge) = &self.velors {
            if let Ok(mut b) = bridge.lock() {
                b.set_alias(self.alias.clone());
            }
        }
    }

    /// Stored position `pos` names under the alias.
    fn stored(&self, pos: Pos) -> Pos {
        let (x, z) = self.alias.block(pos.0, pos.2);
        (x, pos.1, z)
    }

    /// BH-lane8: attach the direct Velors bridge (share the
    /// same handle with `RedstoneEngine::attach_velors` so
    /// scheduled ticks / piston events have one owner). While
    /// attached, [`Self::tick`] delegates to Velors
    /// `Behaviours` and the native queues below are not run
    /// (pending native entries are dropped on attach: Velors
    /// re-derives its queues from neighbour notifies; the
    /// queued `changed` cells are kept and become the first
    /// attached tick's neighbour notifies).
    ///
    /// Readiness contract (BH wave2, parity with `redstone.rs`):
    /// attaching the handle already attached is a no-op apart
    /// from re-mirroring config (coordinator retry / double-wire
    /// must not drop pending work twice); attaching a different
    /// handle replaces it and drops the native queues as above.
    /// Attach only on `VelorsBridge::load` Ok -- or use
    /// [`Self::try_attach_velors`], which enforces that.
    pub fn attach_velors(&mut self, bridge: SharedVelorsBridge) {
        if let Ok(mut b) = bridge.lock() {
            b.random_tick_speed = self.config.random_tick_speed;
            b.fire_tick = self.config.do_fire_tick;
            b.set_alias(self.alias.clone());
        }
        if let Some(cur) = &self.velors {
            if Arc::ptr_eq(cur, &bridge) {
                return;
            }
        }
        self.velors = Some(bridge);
        self.scheduled.clear();
        self.scheduled_payloads.clear();
        self.neighbors.clear();
        self.neighbor_set.clear();
    }
    pub fn velors_attached(&self) -> bool { self.velors.is_some() }
    /// Attached AND usable: a poisoned bridge lock (a panic
    /// while Velors held it) reads not-ready; [`Self::tick`]
    /// then falls back to the native engine rather than
    /// ticking nothing. Coordinator health check after attach.
    pub fn velors_ready(&self) -> bool {
        match &self.velors {
            Some(bridge) => bridge.lock().is_ok(),
            None => false,
        }
    }
    /// The attached handle, for the coordinator to share with
    /// `RedstoneEngine::attach_velors` (verify one owner via
    /// `Arc::ptr_eq`) and to read bridge `writes()` /
    /// `unmapped()` after some ticks.
    pub fn velors_bridge(&self) -> Option<SharedVelorsBridge> {
        self.velors.clone()
    }
    /// Detach and resume the native engine, returning the
    /// handle (`None` if never attached). Velors's own queues
    /// do not transfer back; native state re-derives from the
    /// next neighbour notifies. Queued `changed` cells, fresh
    /// neighbour entries and retained future `Custom` scheduled
    /// entries (composter) survive, so the first native tick
    /// still notifies/fires them instead of losing them.
    pub fn detach_velors(&mut self)
        -> Option<SharedVelorsBridge>
    {
        self.velors.take()
    }
    /// One-call coordinator attach: load prepared Velors
    /// resources from `resources_dir` and attach, returning the
    /// shared handle to pass to
    /// `RedstoneEngine::attach_velors`. On `Err` (missing /
    /// unreadable resources) nothing changes -- native queues
    /// and any previous attachment stay exactly as they were,
    /// so the caller just logs and stays native. If a usable
    /// bridge is already attached, returns it without reloading
    /// (no queue drop on coordinator retry); a poisoned
    /// attachment is replaced on successful load.
    pub fn try_attach_velors(
        &mut self,
        resources_dir: &std::path::Path,
        seed: i64,
    ) -> std::io::Result<SharedVelorsBridge> {
        if self.velors_ready() {
            return Ok(self.velors.clone()
                .expect("ready implies attached"));
        }
        let missing =
            VelorsBridge::missing_resources(resources_dir);
        if !missing.is_empty() {
            // Fail fast, names included: coordinator logs this
            // and stays native; no partial load is attempted
            // and nothing above has mutated the engine.
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("missing Velors resources in {}: {}",
                        resources_dir.display(),
                        missing.join(", "))));
        }
        let bridge = VelorsBridge::load(resources_dir, seed)?;
        self.attach_velors(bridge.clone());
        Ok(bridge)
    }

    pub fn rng(&mut self) -> &mut Rng { &mut self.rng }
    /// Export pending scheduled ticks as
    /// (due_tick, dim, pos, kind_code, payload) for persistence
    /// across restarts. Kind codes: 0 fluid, 1 fire, 2 gravity,
    /// 3 leaf decay, 4 button, 5 plate, 6 redstone, 100+custom.
    pub fn export_scheduled(&self)
        -> Vec<(u64, i32, Pos, i32, i32)>
    {
        let mut out: Vec<(u64, i32, Pos, i32, i32)> = Vec::new();
        for (dim, level) in &self.scheduled {
            for tick in level.all_queued() {
                let kind = TickKind::from_type_id(tick.kind);
                let pos = (tick.pos.x, tick.pos.y, tick.pos.z);
                let payload = self
                    .scheduled_payloads
                    .get(&(*dim, pos, kind))
                    .copied()
                    .unwrap_or(match kind {
                        TickKind::Custom(p) => p,
                        _ => 0,
                    });
                out.push((tick.trigger_tick as u64, *dim, pos,
                          kind.code(), payload));
            }
        }
        out.sort();
        out
    }
    /// Re-import exported scheduled ticks (due ticks are absolute;
    /// overdue entries fire on the next tick).
    pub fn import_scheduled(&mut self,
                            entries: &[(u64, i32, Pos, i32, i32)]) {
        for (due, dim, pos, code, payload) in entries {
            let kind = match code {
                0 => TickKind::Fluid,
                1 => TickKind::Fire,
                2 => TickKind::Gravity,
                3 => TickKind::LeafDecay,
                4 => TickKind::ButtonReset,
                5 => TickKind::PlateReset,
                6 => TickKind::Redstone,
                7 => TickKind::Eyeblossom,
                8 => TickKind::FrostedIce,
                9 => TickKind::Hatch,
                10 => TickKind::Heart,
                11 => TickKind::CauldronDrip,
                c => TickKind::Custom(c - 100),
            };
            self.schedule_at(*due, *dim, *pos, kind, *payload);
        }
    }
    pub fn pending_scheduled(&self) -> usize {
        self.scheduled.values().map(LevelTicks::count).sum()
    }
    pub fn pending_neighbors(&self) -> usize { self.neighbors.len() }

    /// Insert one tick into the dimension's Velors
    /// `LevelTicks` container. The native engine accepts
    /// ticks for any position (feature/fluid wakeups arrive
    /// outside `tick`, with no chunk load/unload seam), so a
    /// missing chunk container is registered on demand and
    /// pruned once empty after a drain (`take_due`) instead
    /// of vanilla's drop-on-unregistered-chunk. First
    /// schedule wins per (pos, kind), exactly
    /// `ChunkTicks::schedule`.
    fn insert_tick(&mut self, dim: i32, tick: ScheduledTick,
                   kind: TickKind, payload: i32) -> bool {
        let level = self.scheduled.entry(dim).or_default();
        let result = match level.schedule(tick) {
            ScheduleResult::MissingChunk => {
                let _ = level.add_chunk(
                    tick.pos.chunk(), ChunkTicks::default());
                level.schedule(tick)
            }
            result => result,
        };
        if result != ScheduleResult::Added { return false; }
        self.scheduled_payloads.insert(
            (dim, (tick.pos.x, tick.pos.y, tick.pos.z), kind),
            payload);
        true
    }

    /// Schedule at an absolute due tick (import path).
    fn schedule_at(&mut self, due: u64, dim: i32, pos: Pos,
                   kind: TickKind, payload: i32) -> bool {
        let pos = self.stored(pos);
        if self.scheduled.get(&dim).is_some_and(|level| {
            level.has_scheduled(velors_pos(pos), kind.type_id())
        }) {
            return false;
        }
        self.seq += 1;
        self.insert_tick(dim, ScheduledTick {
            kind: kind.type_id(),
            pos: velors_pos(pos),
            trigger_tick: due as i64,
            priority: kind.priority(),
            sub_tick_order: self.seq as i64,
        }, kind, payload)
    }

    /// Collect due ticks from every dimension's Velors
    /// container, in dimension order, under one global
    /// budget. Collection is vanilla `LevelTicks::begin_tick`
    /// (due chunk heads compete by priority/sub-tick order);
    /// ticks scheduled by dispatch wait for the next
    /// collection, as in vanilla.
    fn take_due(&mut self, now: u64, budget: usize)
        -> Vec<Scheduled>
    {
        let mut dims: Vec<i32> =
            self.scheduled.keys().copied().collect();
        dims.sort_unstable();
        let mut out = Vec::new();
        let mut remaining = budget;
        for dim in dims {
            if remaining == 0 { break; }
            let Some(level) = self.scheduled.get_mut(&dim)
            else { continue };
            let maximum =
                remaining.min(i32::MAX as usize) as i32;
            if level.begin_tick(now as i64, maximum, |_| true)
                .is_err()
            {
                continue;
            }
            while let Ok(Some(tick)) = level.next_tick() {
                remaining -= 1;
                let kind = TickKind::from_type_id(tick.kind);
                let pos = (tick.pos.x, tick.pos.y, tick.pos.z);
                let payload = self.scheduled_payloads
                    .remove(&(dim, pos, kind))
                    .unwrap_or(match kind {
                        TickKind::Custom(p) => p,
                        _ => 0,
                    });
                out.push(Scheduled { dim, pos, kind, payload });
            }
            let _ = level.finish_tick();
            // Prune chunk containers emptied by this drain so
            // on-demand registration cannot accumulate.
            let dirty: Vec<ChunkPos> =
                level.drain_dirty_chunks().collect();
            for chunk in dirty {
                if level.chunk(chunk)
                    .is_some_and(|c| c.count() == 0)
                {
                    level.remove_chunk(chunk);
                }
            }
        }
        self.scheduled.retain(|_, level| level.count() > 0);
        out
    }

    /// Schedule a block tick `delay` ticks from `now` into
    /// the dimension's Velors `LevelTicks` container.
    /// Duplicate (dim, pos, kind) entries are dropped (first
    /// schedule wins, irrespective of the later entry's
    /// timing/priority, exactly as Velors/vanilla
    /// `ChunkTicks::schedule`).
    pub fn schedule(&mut self, now: u64, dim: i32, pos: Pos,
                    delay: u64, kind: TickKind, payload: i32) {
        self.schedule_at(now + delay.max(1), dim, pos, kind,
                         payload);
    }

    /// Coordinator hook: a block was placed/broken/changed at `pos`.
    /// Enqueues neighbour checks for the cell and its 6 neighbours
    /// and records a redstone notification for the next `tick`.
    pub fn on_block_changed(&mut self, dim: i32, pos: Pos) {
        let pos = self.stored(pos);
        if self.changed_set.insert((dim, pos)) {
            self.changed.push((dim, pos));
        }
        self.enqueue_neighbor(dim, pos);
        // Velors `NeighbourUpdate::Neighbours` (vanilla
        // `updateNeighborsAt`): the six neighbours are queued in
        // `NeighborUpdater.UPDATE_ORDER`, not the local `DIRS6`
        // historical order.
        for d in NeighbourUpdate::Neighbours.directions() {
            self.enqueue_neighbor(dim, add(pos, dir_pos(*d)));
        }
    }

    fn enqueue_neighbor(&mut self, dim: i32, pos: Pos) {
        if self.neighbor_set.insert((dim, pos)) {
            self.neighbors.push_back((dim, pos));
        }
    }

    /// BH sculk lane: queue one vibration emission for the
    /// next tick's listener scan. This is the coordinator
    /// emission door (step/shoot/place/eat/...; sneak
    /// suppression for movement events is the caller's, see
    /// [`VibrationEmission`]) and the forwarding door for
    /// [`Effect::GameEvent`]s from direct bridge drives.
    /// `now` is the emission tick: travel time and the
    /// active window are measured from it even though the
    /// scan runs in `tick`. Events with no vanilla frequency
    /// (`jukebox_play`, `shriek`, unknown) scan to nothing.
    pub fn queue_game_event(&mut self, emission: VibrationEmission,
                            now: u64) {
        self.vibration_queue.push_back((now, emission));
    }

    /// BH sculk emission surface: the one-call coordinator
    /// door for a typed vibration source. Queues exactly
    /// like [`Self::queue_game_event`] and returns whether
    /// anything was queued: `false` only for a sneaking
    /// actor's suppressed movement event
    /// ([`VibrationSource::sneak_suppressed`]), so movement
    /// code can call this unconditionally every step/swim/
    /// flap and sneaking stays silent. `actor: None` =
    /// sourceless (heard, blames nobody). Recipe for
    /// server.rs sites: step -> `queue_vibration(dim, pos,
    /// VibrationSource::Step, Some(player_id), sneaking,
    /// now)`; place/break/shoot/eat/... likewise with their
    /// source; explosion/lightning with `None`.
    pub fn queue_vibration(&mut self, dim: i32, pos: Pos,
                           source: VibrationSource,
                           actor: Option<u64>, sneaking: bool,
                           now: u64) -> bool {
        match VibrationEmission::from_source(
            dim, pos, source, actor, sneaking)
        {
            Some(emission) => {
                self.queue_game_event(emission, now);
                true
            }
            None => false,
        }
    }

    /// Emissions queued but not yet scanned (the next
    /// `tick` drains them). Coordinator cap/health read.
    pub fn queued_game_events(&self) -> usize {
        self.vibration_queue.len()
    }

    /// BH sculk lane: register a known sculk sensor/shrieker
    /// cell in the listener index (coordinator chunk-load
    /// seeding for pre-existing content; placed/changed
    /// cells are learned automatically in `tick`). Registering
    /// a non-sculk cell is harmless: it is dropped at the
    /// first scan that reads it.
    pub fn register_sculk_listener(&mut self, dim: i32, pos: Pos) {
        let pos = self.stored(pos);
        self.sculk_listeners.insert((dim, pos));
        self.sculk_backfill.insert((dim, pos));
    }

    /// BH sculk lane: drop a listener (chunk unload).
    pub fn unregister_sculk_listener(&mut self, dim: i32,
                                     pos: Pos) {
        let pos = self.stored(pos);
        self.sculk_listeners.remove(&(dim, pos));
        self.sculk_backfill.remove(&(dim, pos));
    }

    pub fn sculk_listener_count(&self) -> usize {
        self.sculk_listeners.len()
    }

    /// BH sculk lane: current warning ladder for `actor`
    /// (default level 0 when never charged).
    pub fn shrieker_warning(&self, actor: u64)
        -> crate::live48::sculk::ShriekerWarning
    {
        self.shrieker_warnings.get(&actor).copied()
            .unwrap_or_default()
    }

    /// BH sculk lane: seed/restore an actor's warning ladder
    /// (persistence load; the coordinator's per-player field
    /// and this map must not both be advanced -- this map is
    /// the one `SculkShriek` outcomes are computed from).
    pub fn set_shrieker_warning(
        &mut self, actor: u64,
        warning: crate::live48::sculk::ShriekerWarning)
    {
        self.shrieker_warnings.insert(actor, warning);
    }

    /// BH sculk lane: multiplayer blame sharing for one
    /// shriek: every actor in `actors` (players within 16
    /// blocks, collected by the coordinator) is raised to
    /// one above the group's highest current level, capped
    /// at 4. Call before the shriek arrival is processed
    /// (i.e. when queueing/forwarding the blamed emission)
    /// only if the coordinator wants the shared level to be
    /// the one the outcome reports; otherwise call after
    /// and read levels back via [`Self::shrieker_warning`].
    pub fn share_shrieker_blame(&mut self, actors: &[u64],
                                now: u64) {
        let group_max = actors.iter()
            .map(|a| self.shrieker_warning(*a).level)
            .max().unwrap_or(0);
        for &actor in actors {
            self.shrieker_warnings.entry(actor)
                .or_default().share_blame(group_max, now);
        }
    }

    /// BH catalyst lane: seed a known catalyst cell on
    /// chunk load (changed cells are learned in `tick`).
    pub fn register_sculk_catalyst(&mut self, dim: i32,
                                   pos: Pos) {
        let pos = self.stored(pos);
        self.catalysts.entry((dim, pos)).or_default();
    }

    pub fn sculk_catalyst_count(&self) -> usize {
        self.catalysts.len()
    }

    /// BH catalyst lane: snapshot of one catalyst's vendored
    /// spreader state (charge/cursors/bloom), if known.
    pub fn catalyst_state(&self, dim: i32, pos: Pos)
        -> Option<crate::live48::sculk::CatalystState>
    {
        self.catalysts.get(&(dim, pos)).cloned()
    }

    /// BH catalyst lane: coordinator death door. A mob died
    /// at `death_pos` worth `xp`: the nearest known catalyst
    /// within `live48::sculk::CATALYST_RANGE` (10; stale
    /// in-range cells re-checked against `world` and
    /// dropped) absorbs it via vendored
    /// `SculkSpreader::add_cursors`, its
    /// Bedrock `bloom` state is written on, and
    /// `Some((catalyst_pos, cursors_added))` tells the
    /// coordinator to suppress the XP drop. `None` = no
    /// catalyst in range, XP drops normally. Cursor spread
    /// itself runs in `tick` while the Velors bridge is
    /// attached (vendored `sculk_update_cursors`); native
    /// ticks retain charge and run only the bloom pulse --
    /// no native spread is faked here.
    pub fn catalyst_death_charge(
        &mut self, world: &mut dyn BlockWorld, dim: i32,
        death_pos: Pos, xp: i32, now: u64,
    ) -> Option<(Pos, usize)> {
        if xp <= 0 {
            return None;
        }
        // Stale cells (broken/replaced since learned) drop
        // first; selection itself is the shared preset
        // (same dim, within CATALYST_RANGE, nearest wins,
        // ties to the smallest pos, i128 distance).
        // Axis prefilter before any `world.block` clone:
        // Euclidean range implies every axis offset is
        // within CATALYST_RANGE, so a catalyst past that
        // on any axis (or in another dimension) can
        // neither absorb this death nor need its stale
        // check on it -- it is re-checked by the first
        // death inside the axis gate. Previously every
        // death collected every known catalyst and
        // block-read every same-dimension one, however
        // far away. The gate derives from the constant
        // itself (10, not Java's 8), so deaths 9-10
        // blocks out still absorb.
        let range =
            crate::live48::sculk::CATALYST_RANGE as i64;
        let candidates: Vec<Pos> = self.catalysts.keys()
            .filter(|(d, pos)| {
                *d == dim
                    && (pos.0 as i64 - death_pos.0 as i64)
                        .abs() <= range
                    && (pos.1 as i64 - death_pos.1 as i64)
                        .abs() <= range
                    && (pos.2 as i64 - death_pos.2 as i64)
                        .abs() <= range
            })
            .map(|(_, pos)| *pos)
            .collect();
        let mut live: Vec<(i32, Pos)> =
            Vec::with_capacity(candidates.len());
        for pos in candidates {
            if !crate::live48::sculk::is_catalyst(
                world.block(dim, pos).short())
            {
                self.catalysts.remove(&(dim, pos));
            } else {
                live.push((dim, pos));
            }
        }
        let pos = crate::live48::sculk::nearest_catalyst(
            live.into_iter(), dim, death_pos)?;
        let added = self.catalysts.entry((dim, pos))
            .or_default().add_charge(death_pos, xp, now);
        let view = world.block(dim, pos);
        if view.int("bloom", 0) == 0 {
            world.set_block(dim, pos,
                &view.with_int("bloom", 1));
        }
        self.on_block_changed(dim, pos);
        Some((pos, added))
    }

    /// BH catalyst lane: clear expired `bloom` pulses
    /// (vendored `PULSE_TICKS` window kept in
    /// `CatalystState::bloom_until`).
    fn process_catalyst_bloom(&mut self,
                              world: &mut dyn BlockWorld,
                              now: u64) {
        let mut expired: Vec<(i32, Pos)> = self.catalysts
            .iter()
            .filter(|(_, st)| !st.blooming(now)
                && st.bloom_until != 0)
            .map(|(k, _)| *k).collect();
        expired.sort_unstable();
        for (dim, pos) in expired {
            if let Some(st) = self.catalysts.get_mut(&(dim, pos))
            {
                st.bloom_until = 0;
            }
            let view = world.block(dim, pos);
            if crate::live48::sculk::is_catalyst(view.short())
                && view.int("bloom", 0) != 0
            {
                world.set_block(dim, pos,
                    &view.with_int("bloom", 0));
                self.on_block_changed(dim, pos);
            }
        }
    }

    /// BH sculk lane: learn/drop listeners from this tick's
    /// changed cells. A changed cell that now holds a sensor
    /// or shrieker joins the index; one that held a listener
    /// and no longer does leaves it (its pending vibrations
    /// and timers re-check the block at fire time).
    fn learn_sculk_listeners(&mut self,
                             world: &dyn BlockWorld,
                             changed: &[(i32, Pos)]) {
        use crate::live48::sculk::ListenerKind;
        for &(dim, pos) in changed {
            let view = world.block(dim, pos);
            match ListenerKind::of(&view) {
                Some(kind) if kind.hears_vibrations() => {
                    self.sculk_listeners.insert((dim, pos));
                    // A rewrite may have stripped the stored
                    // phase/signal keys; re-check this cell
                    // once in `process_vibrations`.
                    self.sculk_backfill.insert((dim, pos));
                    self.catalysts.remove(&(dim, pos));
                }
                Some(_) => {
                    self.sculk_listeners.remove(&(dim, pos));
                    self.sculk_backfill.remove(&(dim, pos));
                    self.catalysts.entry((dim, pos))
                        .or_default();
                }
                None => {
                    self.sculk_listeners.remove(&(dim, pos));
                    self.sculk_backfill.remove(&(dim, pos));
                    self.catalysts.remove(&(dim, pos));
                }
            }
        }
    }

    /// BH sculk lane: wool occlusion verdict for the line
    /// `from` -> `to`: sample cells strictly between the
    /// endpoints (half-block steps, deduplicated) and ask
    /// `live48::sculk::vibration_occluded`. Endpoint cells
    /// never occlude their own vibration.
    fn vibration_occluded(world: &dyn BlockWorld, dim: i32,
                          from: Pos, to: Pos) -> bool {
        let d = ((to.0 - from.0) as f64,
                 (to.1 - from.1) as f64,
                 (to.2 - from.2) as f64);
        let dist = (d.0 * d.0 + d.1 * d.1 + d.2 * d.2).sqrt();
        if dist < 1.5 {
            return false;
        }
        let steps = (dist * 2.0).ceil() as i32;
        let mut last: Option<Pos> = None;
        for i in 1..steps {
            let t = i as f64 / steps as f64;
            let cell = (
                (from.0 as f64 + 0.5 + d.0 * t).floor() as i32,
                (from.1 as f64 + 0.5 + d.1 * t).floor() as i32,
                (from.2 as f64 + 0.5 + d.2 * t).floor() as i32,
            );
            if cell == from || cell == to || Some(cell) == last {
                continue;
            }
            last = Some(cell);
            // Stream the samples: the first occluding cell
            // decides the verdict, so stop there instead of
            // block-reading (and name-cloning) every sampled
            // cell on the line first -- wool beside the
            // source used to cost the full ~2x-distance scan
            // of allocating `world.block` clones. The wool
            // predicate stays owned by
            // `live48::sculk::vibration_occluded`, fed one
            // name at a time; `any` over the same sequence
            // in the same order, so the verdict is unchanged.
            let view = world.block(dim, cell);
            if crate::live48::sculk::vibration_occluded(
                std::iter::once(view.name.as_str()))
            {
                return true;
            }
        }
        false
    }

    /// BH sculk lane: scan one emission against the listener
    /// index; accepted vibrations go in flight
    /// (`pending_vibrations`) with their travel delay.
    fn scan_vibration(&mut self, world: &dyn BlockWorld,
                      emission: VibrationEmission, now: u64) {
        use crate::live48::sculk as sculk;
        let stimulus = emission.stimulus();
        if stimulus.frequency().is_none() {
            return;
        }
        // Deterministic order: HashSet iteration must not
        // decide which listener wins a reservation race.
        // Distance prefilter before the sort and before any
        // `world.block` clone: no listener hears past the
        // calibrated radius (16; plain sensor/shrieker 8),
        // so a far listener can neither plan nor need its
        // stale check on this emission -- it is re-checked
        // by the first emission inside that radius (or by
        // the changed-cell learn path). Previously every
        // emission collected, sorted and block-read every
        // listener in the dimension, however far away.
        let max_radius =
            sculk::sculk_sensor_radius(true) as i64;
        let max_dist_sq = max_radius * max_radius;
        let (ex, ey, ez) = (emission.pos.0 as i64,
                            emission.pos.1 as i64,
                            emission.pos.2 as i64);
        let mut targets: Vec<(i32, Pos)> = self.sculk_listeners
            .iter().copied()
            .filter(|(dim, pos)| {
                if *dim != emission.dim {
                    return false;
                }
                let dx = pos.0 as i64 - ex;
                let dy = pos.1 as i64 - ey;
                let dz = pos.2 as i64 - ez;
                // Axis gate first: keeps the squares far
                // from i64 overflow at extreme coordinates.
                dx.abs() <= max_radius
                    && dy.abs() <= max_radius
                    && dz.abs() <= max_radius
                    && dx * dx + dy * dy + dz * dz
                        <= max_dist_sq
            })
            .collect();
        targets.sort_unstable();
        let mut stale: Vec<(i32, Pos)> = Vec::new();
        for (dim, pos) in targets {
            let view = world.block(dim, pos);
            match sculk::ListenerKind::of(&view) {
                Some(sculk::ListenerKind::Sensor {
                    calibrated,
                }) => {
                    // Calibrated: unread back signal (None)
                    // plans None inside plan_sensor_activation
                    // (inert, never unfiltered).
                    let filter = if calibrated {
                        world.sculk_back_signal(dim, pos)
                    } else {
                        None
                    };
                    let busy = self.sensor_busy_until
                        .get(&(dim, pos)).copied().unwrap_or(0);
                    let Some(candidate) =
                        sculk::SensorCandidate::from_view(
                            dim, pos, &view, filter, busy)
                    else { continue };
                    // Plan first (radius/phase/filter/busy
                    // gates), wool line-sample only for a
                    // plan that would otherwise land.
                    let Some(plan) =
                        sculk::plan_sensor_activation(
                            &stimulus, &candidate, false, now)
                    else { continue };
                    if Self::vibration_occluded(
                        world, dim, emission.pos, pos)
                    {
                        continue;
                    }
                    // Reserve through active + cooldown so a
                    // second emission in flight cannot
                    // double-activate this sensor.
                    self.sensor_busy_until
                        .insert((dim, pos), plan.busy_until());
                    self.pending_vibrations.push(
                        PendingVibration {
                            arrival: plan.arrival(now),
                            dim,
                            target: pos,
                            kind: PendingVibrationKind::Sensor {
                                power: plan.power,
                                signal: plan.signal,
                                active_ticks:
                                    plan.active_ticks as u64,
                                active_until: plan.active_until,
                            },
                        });
                }
                Some(sculk::ListenerKind::Shrieker) => {
                    let Some(candidate) =
                        sculk::ShriekerCandidate::from_view(
                            dim, pos, &view)
                    else { continue };
                    // Radius 8 / not already shrieking /
                    // frequency gates in the shared preset;
                    // occlusion sampled only past them.
                    let Some(plan) =
                        sculk::plan_shrieker_activation(
                            &stimulus, &candidate, false, now)
                    else { continue };
                    if Self::vibration_occluded(
                        world, dim, emission.pos, pos)
                    {
                        continue;
                    }
                    self.pending_vibrations.push(
                        PendingVibration {
                            arrival: now.saturating_add(
                                plan.travel_ticks),
                            dim,
                            target: pos,
                            kind:
                                PendingVibrationKind::Shrieker {
                                    actor: emission.actor,
                                    sourceless:
                                        emission.sourceless,
                                },
                        });
                }
                // Catalysts never hear vibrations; anything
                // else in the index is stale (broken/replaced
                // since learned) and drops here.
                _ => stale.push((dim, pos)),
            }
        }
        for key in stale {
            self.sculk_listeners.remove(&key);
            self.sculk_backfill.remove(&key);
        }
    }

    /// BH sculk lane: one tick of vibration work -- scan
    /// queued emissions, land due vibrations, fire phase
    /// timers. Resonance emissions queued by an activation
    /// scan in the same tick (bounded loop; each activation
    /// flips a sensor out of `inactive`, so chains end).
    fn process_vibrations(&mut self, world: &mut dyn BlockWorld,
                          now: u64, effects: &mut Vec<Effect>) {
        // A sensor cell learned/registered without an
        // explicit `sculk_sensor_phase` state (legacy or
        // bare-name write) reads inactive in
        // `live48::sculk::sensor_phase`; write the
        // registry default (phase 0, signal 0) back so
        // the stored/broadcast state is explicit instead
        // of missing. Only missing keys are filled --
        // an existing phase/signal is never reset here.
        // Only cells queued in `sculk_backfill` (registered
        // or relearned since the last tick) are read: the
        // old whole-index collect/sort plus one owned
        // `world.block` clone per listener ran every tick
        // even with no vibration work at all.
        if !self.sculk_backfill.is_empty() {
            let mut listeners: Vec<(i32, Pos)> =
                std::mem::take(&mut self.sculk_backfill)
                    .into_iter()
                    .filter(|key| {
                        self.sculk_listeners.contains(key)
                    })
                    .collect();
            listeners.sort_unstable();
            for (dim, pos) in listeners {
                let view = world.block(dim, pos);
                if !crate::live48::sculk::is_sensor(
                    view.short())
                {
                    continue;
                }
                let has_phase = view.states.iter()
                    .any(|(k, _)| k == "sculk_sensor_phase");
                let has_signal = view.states.iter()
                    .any(|(k, _)| k == "redstone_signal");
                if has_phase && has_signal {
                    continue;
                }
                let mut next = view;
                if !has_phase {
                    next = next.with_int("sculk_sensor_phase",
                        crate::live48::sculk::SensorPhase::Inactive
                            .bedrock_int());
                }
                if !has_signal {
                    next = next.with_int("redstone_signal", 0);
                }
                world.set_block(dim, pos, &next);
            }
        }
        for _ in 0..64 {
            let mut progressed = false;
            while let Some((emitted, emission)) =
                self.vibration_queue.pop_front()
            {
                progressed = true;
                self.scan_vibration(world, emission, emitted);
            }
            let mut i = 0;
            while i < self.pending_vibrations.len() {
                if self.pending_vibrations[i].arrival <= now {
                    let pending =
                        self.pending_vibrations.remove(i);
                    progressed = true;
                    self.land_vibration(world, now, pending,
                                        effects);
                } else {
                    i += 1;
                }
            }
            if !progressed {
                break;
            }
        }
        let mut i = 0;
        while i < self.sculk_timers.len() {
            if self.sculk_timers[i].due <= now {
                let timer = self.sculk_timers.remove(i);
                self.fire_sculk_timer(world, now, timer, effects);
            } else {
                i += 1;
            }
        }
    }

    /// BH sculk lane: a vibration reached its listener.
    /// The block is re-read: broken/replaced/already-active
    /// listeners drop the vibration (no stale activation).
    fn land_vibration(&mut self, world: &mut dyn BlockWorld,
                      now: u64, pending: PendingVibration,
                      effects: &mut Vec<Effect>) {
        use crate::live48::sculk as sculk;
        let (dim, pos) = (pending.dim, pending.target);
        let view = world.block(dim, pos);
        match pending.kind {
            PendingVibrationKind::Sensor {
                power, signal, active_ticks, active_until,
            } => {
                if !sculk::is_sensor(view.short())
                    || sculk::sensor_phase(&view)
                        != sculk::SensorPhase::Inactive
                {
                    // Dropped arrival releases its reservation
                    // (only its own: a newer plan's later
                    // busy-until must survive).
                    let reserved = active_until.saturating_add(
                        sculk::SENSOR_COOLDOWN_TICKS as u64);
                    if self.sensor_busy_until.get(&(dim, pos))
                        == Some(&reserved)
                    {
                        self.sensor_busy_until.remove(&(dim, pos));
                    }
                    return;
                }
                let next = view.clone()
                    .with_int("sculk_sensor_phase",
                        sculk::SensorPhase::Active
                            .bedrock_int())
                    .with_int("redstone_signal", power as i64);
                world.set_block(dim, pos, &next);
                self.sculk_timers.push(SculkTimer {
                    due: active_until.max(now + 1),
                    dim, pos,
                    action: SculkTimerAction::SensorCooldown,
                });
                effects.push(Effect::SculkSensorActivated {
                    dim, pos, power, signal,
                    active_ticks, active_until,
                });
                effects.push(Effect::RedstoneNotify { dim, pos });
                self.on_block_changed(dim, pos);
                // Resonance: an amethyst block beside the
                // sensor re-emits resonate_<frequency> for
                // calibrated neighbours. Sourceless: it is
                // the block resonating, not the actor.
                let resonating = DIRS6.iter().any(|d| {
                    world.block(dim, add(pos, *d)).short()
                        == "amethyst_block"
                });
                if resonating {
                    if let Some(event) = sculk::resonate_event(signal) {
                        effects.push(Effect::GameEvent {
                            dim, pos, event,
                            sourceless: true, actor: None,
                        });
                        self.queue_game_event(
                            VibrationEmission::sourceless(
                                dim, pos, event),
                            now);
                    }
                }
            }
            PendingVibrationKind::Shrieker {
                actor, sourceless,
            } => {
                if !sculk::is_shrieker(view.short())
                    || sculk::shrieker_active(&view)
                {
                    return;
                }
                let can_summon =
                    sculk::shrieker_can_summon(&view);
                let next = view.clone().with_int("active", 1);
                world.set_block(dim, pos, &next);
                self.sculk_timers.push(SculkTimer {
                    due: now.saturating_add(sculk::SHRIEK_TICKS),
                    dim, pos,
                    action: SculkTimerAction::ShriekOff,
                });
                // Warning activation: only a blamed actor on
                // a can_summon shrieker counts (peaceful and
                // placed shriekers shriek only -- that gate
                // lives in ShriekerWarning::activate).
                let outcome = match actor {
                    Some(actor) if !sourceless => self
                        .shrieker_warnings.entry(actor)
                        .or_default()
                        .activate(can_summon, self.peaceful, now),
                    _ => sculk::ShriekerWarning::new()
                        .activate(false, self.peaceful, now),
                };
                effects.push(Effect::SculkShriek {
                    dim, pos, can_summon, actor, outcome,
                });
                self.on_block_changed(dim, pos);
            }
        }
    }

    fn fire_sculk_timer(&mut self, world: &mut dyn BlockWorld,
                        now: u64, timer: SculkTimer,
                        effects: &mut Vec<Effect>) {
        use crate::live48::sculk as sculk;
        let (dim, pos) = (timer.dim, timer.pos);
        let view = world.block(dim, pos);
        match timer.action {
            SculkTimerAction::SensorCooldown => {
                if sculk::is_sensor(view.short())
                    && sculk::sensor_phase(&view)
                        == sculk::SensorPhase::Active
                {
                    let next = view.clone()
                        .with_int("sculk_sensor_phase",
                            sculk::SensorPhase::Cooldown
                                .bedrock_int())
                        .with_int("redstone_signal", 0);
                    world.set_block(dim, pos, &next);
                    effects.push(Effect::RedstoneNotify {
                        dim, pos });
                    self.on_block_changed(dim, pos);
                }
                self.sculk_timers.push(SculkTimer {
                    due: now.saturating_add(
                        sculk::SENSOR_COOLDOWN_TICKS as u64),
                    dim, pos,
                    action: SculkTimerAction::SensorInactive,
                });
            }
            SculkTimerAction::SensorInactive => {
                if sculk::is_sensor(view.short())
                    && sculk::sensor_phase(&view)
                        == sculk::SensorPhase::Cooldown
                {
                    let next = view.clone()
                        .with_int("sculk_sensor_phase",
                            sculk::SensorPhase::Inactive
                                .bedrock_int());
                    world.set_block(dim, pos, &next);
                    self.on_block_changed(dim, pos);
                }
                if self.sensor_busy_until.get(&(dim, pos))
                    .is_some_and(|until| *until <= now)
                {
                    self.sensor_busy_until.remove(&(dim, pos));
                }
            }
            SculkTimerAction::ShriekOff => {
                if sculk::is_shrieker(view.short())
                    && sculk::shrieker_active(&view)
                {
                    let next = view.clone().with_int("active", 0);
                    world.set_block(dim, pos, &next);
                    self.on_block_changed(dim, pos);
                }
            }
        }
    }

    /// One server tick. `loaded_sections` = (dim, chunk_x,
    /// section_y, chunk_z) for chunks near players (random ticks).
    /// Returns coordinator effects; block writes already happened
    /// through `world.set_block`.
    pub fn tick(&mut self, world: &mut dyn BlockWorld, now: u64,
                ctx: &TickCtx,
                loaded_sections: &[(i32, i32, i32, i32)]) -> Vec<Effect> {
        let mut effects = Vec::new();
        let mut changed = std::mem::take(&mut self.changed);
        self.changed_set.clear();
        // BH sculk lane: listener index learns from changed
        // cells on both paths (placed sensor/shrieker joins,
        // broken one leaves) before any scan this tick.
        self.learn_sculk_listeners(world, &changed);
        // BH-lane8: direct Velors drive. Queued block changes
        // become Velors neighbour/shape updates
        // (`notify_written`), then Velors's own scheduled +
        // fluid ticks, random ticks, piston block events and
        // moving-piston block-entity ticks run in vanilla
        // `ServerLevel.tick` order. Native queues are skipped
        // entirely while attached (no double ticking).
        // `RedstoneNotify` effects are NOT emitted while
        // attached: `bridge.tick` already neighbour-updates
        // every queued change, and the coordinator's
        // `RedstoneEngine::on_block_changed` drove the same
        // change immediately when it happened, so forwarding
        // these would neighbour-update each cell a third time.
        if let Some(bridge) = self.velors.clone() {
            if let Ok(mut bridge) = bridge.lock() {
                bridge.random_tick_speed =
                    self.config.random_tick_speed;
                bridge.fire_tick = self.config.do_fire_tick;
                // BH wave2 queue hygiene: `on_block_changed`
                // and `schedule` keep feeding the native queues
                // while attached (coordinator paths do not
                // branch on attachment), and nothing drained
                // them -- unbounded growth plus stale entries
                // resurfacing on detach. Neighbour entries are
                // redundant with `changed` (Velors notifies
                // the cell and propagates), so they drop.
                // Non-custom scheduled entries (aquifer fluid
                // wakeups, persistence imports) become Velors
                // neighbour notifies at their cell, which is
                // what re-wakes Velors's own fluid/scheduled
                // queues. `Custom` entries have no Velors twin
                // (composter ready tick): due ones fire now,
                // future ones stay queued for their due tick.
                self.neighbors.clear();
                self.neighbor_set.clear();
                if self.pending_scheduled() > 0 {
                    let queued =
                        std::mem::take(&mut self.scheduled);
                    let mut payloads = std::mem::take(
                        &mut self.scheduled_payloads);
                    for (dim, level) in queued {
                        for tick in level.all_queued() {
                            let tick = *tick;
                            let kind = TickKind::from_type_id(
                                tick.kind);
                            let pos = (tick.pos.x, tick.pos.y,
                                       tick.pos.z);
                            let payload = payloads
                                .remove(&(dim, pos, kind))
                                .unwrap_or(match kind {
                                    TickKind::Custom(p) => p,
                                    _ => 0,
                                });
                            match kind {
                                TickKind::Custom(p)
                                    if tick.trigger_tick
                                        <= now as i64 =>
                                {
                                    effects.push(
                                        Effect::Custom {
                                            dim, pos,
                                            payload: p,
                                        });
                                }
                                TickKind::Custom(_) => {
                                    self.insert_tick(
                                        dim, tick, kind,
                                        payload);
                                }
                                _ => changed.push((dim, pos)),
                            }
                        }
                    }
                }
                // One notify per cell, however many paths
                // queued it this tick.
                changed.sort_unstable();
                changed.dedup();
                bridge.tick(world, now, ctx, &changed,
                            loaded_sections, &mut effects);
                // BH sculk lane: Velors GameEvents from this
                // drive are scanned here (the coordinator
                // still sees the Effect::GameEvent records
                // and must not re-queue them). Emissions the
                // coordinator queued natively scan in the
                // same pass.
                for effect in &effects {
                    if let Effect::GameEvent {
                        dim, pos, event, sourceless, actor,
                    } = *effect
                    {
                        self.queue_game_event(VibrationEmission {
                            dim, pos, event, sourceless, actor,
                        }, now);
                    }
                }
                self.process_vibrations(world, now, &mut effects);
                // BH catalyst lane: vendored cursor spread
                // for every non-idle catalyst, through the
                // same BridgeLevel/Ticks (with_level).
                // GameEvents it emits scan in the same tick.
                if self.catalysts.values()
                    .any(|st| !st.idle())
                {
                    let mut catalysts =
                        std::mem::take(&mut self.catalysts);
                    let mut keys: Vec<(i32, Pos)> =
                        catalysts.keys().copied().collect();
                    keys.sort_unstable();
                    let fx_before = effects.len();
                    for (cdim, cpos) in keys {
                        let Some(st) =
                            catalysts.get_mut(&(cdim, cpos))
                        else { continue };
                        if st.idle() {
                            continue;
                        }
                        if !crate::live48::sculk::is_catalyst(
                            world.block(cdim, cpos).short())
                        {
                            st.spreader.cursors.clear();
                            continue;
                        }
                        bridge.with_level(
                            world, cdim, cpos, now, ctx,
                            &mut effects,
                            |behaviours, level, ticks| {
                                crate::live48::sculk::
                                    update_cursors_velors(
                                        behaviours, level,
                                        ticks,
                                        &mut st.spreader,
                                        cpos, true);
                            });
                    }
                    self.catalysts = catalysts;
                    for effect in &effects[fx_before..] {
                        if let Effect::GameEvent {
                            dim, pos, event, sourceless,
                            actor,
                        } = *effect
                        {
                            self.queue_game_event(
                                VibrationEmission {
                                    dim, pos, event,
                                    sourceless, actor,
                                }, now);
                        }
                    }
                    self.process_vibrations(
                        world, now, &mut effects);
                }
                self.process_catalyst_bloom(world, now);
                return effects;
            }
            // Poisoned bridge lock: fall through to the native
            // engine rather than ticking nothing. The native
            // queues were deliberately not drained above, so
            // the fallback still has its neighbour/scheduled
            // work. (`velors_ready` reports this state.)
        }
        for &(dim, pos) in &changed {
            effects.push(Effect::RedstoneNotify { dim, pos });
        }
        // Neighbour updates first (support/gravity/fluid wakeups),
        // bounded per tick; the rest carry over.
        let mut budget = self.config.max_neighbor_per_tick;
        while budget > 0 {
            let Some((dim, pos)) = self.neighbors.pop_front() else { break };
            self.neighbor_set.remove(&(dim, pos));
            budget -= 1;
            self.neighbor_update(world, now, dim, pos, &mut effects);
        }
        // Due scheduled ticks, collected from the Velors
        // `LevelTicks` containers (vanilla collection order).
        for s in self.take_due(
            now, self.config.max_scheduled_per_tick)
        {
            self.run_scheduled(world, now, ctx, s,
                               &mut effects);
        }
        // Random ticks.
        if self.config.random_tick_speed > 0 {
            for &(dim, cx, sy, cz) in loaded_sections {
                for _ in 0..self.config.random_tick_speed {
                    let pos = (cx * 16 + self.rng.below(16),
                               sy * 16 + self.rng.below(16),
                               cz * 16 + self.rng.below(16));
                    self.random_tick(world, now, ctx, dim, pos, &mut effects);
                }
            }
        }
        // BH sculk lane: vibration scan/arrivals/timers run
        // last, so a sensor placed or a block changed this
        // tick is already in its final state when scanned.
        self.process_vibrations(world, now, &mut effects);
        // BH catalyst lane: native bloom pulse expiry
        // (cursor spread needs the attached bridge, above).
        self.process_catalyst_bloom(world, now);
        effects
    }

    fn run_scheduled(&mut self, world: &mut dyn BlockWorld, now: u64,
                     ctx: &TickCtx, s: Scheduled,
                     effects: &mut Vec<Effect>) {
        match s.kind {
            TickKind::Fluid => self.fluid_tick(world, now, s.dim, s.pos, effects),
            TickKind::Fire => self.fire_tick(world, now, ctx, s.dim, s.pos, effects),
            TickKind::Gravity => {
                self.gravity_check(world, s.dim, s.pos, effects)
            }
            TickKind::LeafDecay => {
                self.leaf_decay_check(world, s.dim, s.pos, effects)
            }
            TickKind::ButtonReset | TickKind::PlateReset
            | TickKind::Redstone => {
                effects.push(Effect::RedstoneNotify { dim: s.dim, pos: s.pos });
            }
            TickKind::Eyeblossom => {
                self.eyeblossom_tick(world, now, ctx, s.dim,
                                     s.pos, effects, false)
            }
            TickKind::FrostedIce => {
                self.frosted_ice_tick(world, now, s.dim, s.pos,
                                      effects)
            }
            TickKind::Hatch => {
                self.hatch_tick(world, now, s.dim, s.pos, effects)
            }
            TickKind::Heart => {
                self.heart_tick(world, now, ctx, s.dim, s.pos)
            }
            TickKind::CauldronDrip => {
                self.cauldron_drip_tick(world, s.dim, s.pos)
            }
            TickKind::Custom(_) => {
                effects.push(Effect::Custom {
                    dim: s.dim, pos: s.pos, payload: s.payload,
                });
            }
        }
    }

    /// Neighbour update for one cell: support pop, gravity, fluid /
    /// fire wakeup, rail re-connection, concrete-powder hardening.
    fn neighbor_update(&mut self, world: &mut dyn BlockWorld, now: u64,
                       dim: i32, pos: Pos, effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        // Borrowed, not owned: `view` outlives this call, so
        // the short name needs no heap copy per neighbour
        // update (budget: max_neighbor_per_tick per tick).
        let short = view.short();
        if view.is_air() {
            // Wake fluids/fire around the new gap.
            for d in DIRS6 {
                let n = add(pos, d);
                let nv = world.block(dim, n);
                if fluid_info(&nv).is_some() {
                    self.schedule(now, dim, n, fluid_delay(&nv, dim),
                                  TickKind::Fluid, 0);
                }
                if let Some(delay) =
                    velors_world::level::bedrock_gravity_delay(nv.short())
                {
                    self.schedule(now, dim, n, delay,
                                  TickKind::Gravity, 0);
                }
            }
            return;
        }
        let survives = can_survive(world, dim, pos, &view);
        if short == "bamboo_sapling" {
            // Velors BambooSapling updateShape via
            // `live48::bamboo::bamboo_sapling_neighbor_update`
            // (single owner), before the generic pop below:
            // survival is judged first inside it, so an
            // unsupported sapling still pops (with drops)
            // even with bamboo above; a surviving sapling
            // with bamboo directly above converts in place
            // to the default stalk state (thin/no_leaves/
            // stage 0, no drop); otherwise it is unchanged
            // and falls through to the remaining neighbour
            // handling. Checking the cell above on every
            // neighbour update is outcome-equivalent to
            // Velors's per-direction updateShape: the
            // conversion removes the sapling, so it cannot
            // re-fire.
            use crate::live48::bamboo::{
                bamboo_sapling_neighbor_update,
                BambooSaplingNeighborUpdate,
            };
            if let BambooSaplingNeighborUpdate::Convert(cell) =
                bamboo_sapling_neighbor_update(
                    pos, survives,
                    world.block(dim, add(pos, (0, 1, 0)))
                        .short() == "bamboo")
            {
                let cell_pos = cell.pos;
                world.set_block(dim, cell_pos,
                                &bamboo_cell_view(cell));
                self.on_block_changed(dim, cell_pos);
                return;
            }
        }
        if !survives {
            world.set_block(dim, pos, &BlockView::air());
            for (item, count) in pop_drops(&view) {
                effects.push(Effect::Drop { dim, pos, item, count });
            }
            self.on_block_changed(dim, pos);
            return;
        }
        if short == "sponge" || (short == "wet_sponge" && dim == 1) {
            // Velors hooks `SpongeBlock.onPlace`/`neighborChanged`
            // (tryAbsorbWater) and `WetSpongeBlock.onPlace` (dries
            // where water evaporates): the BFS plan is owned by
            // `velors_world::level::bedrock_sponge_absorb`; this
            // native arm only classifies/applies Bedrock cells.
            // Neighbour updates enqueue the changed cell itself, so
            // placement and a later water neighbour both reach here.
            if short == "wet_sponge" {
                world.set_block(dim, pos,
                                &BlockView::new("minecraft:sponge"));
                effects.push(Effect::Sound {
                    dim, pos, name: "random.fizz",
                });
                self.on_block_changed(dim, pos);
                return;
            }
            let plan = velors_world::level::bedrock_sponge_absorb(
                velors_pos(pos), |cell| {
                    let cell_view = world.block(dim, (cell.x, cell.y, cell.z));
                    velors_world::level::bedrock_sponge_cell(
                        &cell_view.name,
                        cell_view.boolean("waterlogged_bit", false))
                });
            if !plan.is_empty() {
                use velors_world::level::BedrockSpongeAction as Act;
                for (cell, action) in plan {
                    let cell_pos = (cell.x, cell.y, cell.z);
                    match action {
                        Act::RemoveWater => {
                            world.set_block(dim, cell_pos,
                                            &BlockView::air());
                        }
                        Act::DropPlant => {
                            let plant = world.block(dim, cell_pos);
                            for (item, count) in pop_drops(&plant) {
                                effects.push(Effect::Drop {
                                    dim, pos: cell_pos, item, count,
                                });
                            }
                            world.set_block(dim, cell_pos,
                                            &BlockView::air());
                        }
                        Act::DrainWaterlogged => {
                            let drained = world.block(dim, cell_pos)
                                .with_int("waterlogged_bit", 0);
                            world.set_block(dim, cell_pos, &drained);
                        }
                    }
                    self.on_block_changed(dim, cell_pos);
                }
                world.set_block(dim, pos,
                                &BlockView::new("minecraft:wet_sponge"));
                effects.push(Effect::Sound {
                    dim, pos, name: "block.sponge.absorb",
                });
                self.on_block_changed(dim, pos);
                return;
            }
        }
        if short.ends_with("_concrete_powder") {
            // Hardens on contact with water (any side). This
            // must run before the gravity branch below: powder
            // is a gravity block, so the old copy of this arm
            // after that branch's return was unreachable and
            // powder next to water only ever scheduled a fall.
            let wet = DIRS6.iter().any(|d| {
                matches!(world.block(dim, add(pos, *d)).short(),
                         "water" | "flowing_water")
            });
            if wet {
                let concrete =
                    short.trim_end_matches("_powder");
                world.set_block(dim, pos, &BlockView::new(
                    &format!("minecraft:{concrete}")));
                self.on_block_changed(dim, pos);
                return;
            }
        }
        if let Some(delay) =
            velors_world::level::bedrock_gravity_delay(short)
        {
            // Vanilla FallingBlock: neighbour update only
            // schedules the fall (2t, dragon egg 5t); it does
            // not fall in the same tick.
            self.schedule(now, dim, pos, delay,
                          TickKind::Gravity, 0);
            return;
        }
        if matches!(short, "water" | "bubble_column"
                    | "magma" | "soul_sand") {
            self.update_bubble_column(world, dim, pos);
        }
        if let Some(info) = fluid_info(&view) {
            // LiquidBlock.neighborChanged: lava touching water
            // (or soul soil + blue ice) converts immediately,
            // not after its 30t fluid delay.
            if let Some(solid) = fluid_interaction(world, dim, pos, &info) {
                world.set_block(dim, pos, &BlockView::new(solid));
                effects.push(Effect::Sound {
                    dim, pos, name: "random.fizz",
                });
                self.on_block_changed(dim, pos);
                return;
            }
            self.schedule(now, dim, pos, fluid_delay(&view, dim),
                          TickKind::Fluid, 0);
        }
        if matches!(short, "fire" | "soul_fire")
            && self.config.do_fire_tick {
            // FireBlock.onPlace: first tick 30+rand(10), same
            // as every later fire tick (was a flat 20).
            let delay = 30 + self.rng.below(10) as u64;
            self.schedule(now, dim, pos, delay, TickKind::Fire, 0);
        }
        if is_leaves(short)
            && !view.boolean("persistent_bit", false) {
            self.schedule(now, dim, pos, 10, TickKind::LeafDecay, 0);
        }
        if short == "frosted_ice" {
            // FrostedIceBlock.onPlace / neighbour change:
            // the melt tick is scheduled 20..=40 out
            // (Velors frosted_ice_tick reschedule delay).
            let delay = 20 + self.rng.below(21) as u64;
            self.schedule(now, dim, pos, delay,
                          TickKind::FrostedIce, 0);
        }
        if matches!(short,
                    "sniffer_egg" | "frogspawn" | "frog_spawn") {
            // Velors hooks onPlace delays; schedule dedupe
            // keeps the first (placement) entry, neighbour
            // churn does not reset the hatch clock.
            let delay = if matches!(short,
                                    "frogspawn" | "frog_spawn") {
                3600 + self.rng.below(8400) as u64
            } else {
                self.sniffer_delay(world, dim, pos)
            };
            self.schedule(now, dim, pos, delay,
                          TickKind::Hatch, 0);
        }
        if short == "creaking_heart" {
            self.schedule(now, dim, pos, 1, TickKind::Heart, 0);
        }
        if is_rail(short) {
            self.update_rail(world, dim, pos, &view);
        }
    }

    /// Velors `SnifferEggBlock.onPlace` delay: total hatch
    /// 24000t, halved on `#sniffer_egg_hatch_boost` ground
    /// (moss_block), split in thirds (one per crack stage),
    /// plus rand(300) jitter.
    fn sniffer_delay(&mut self, world: &dyn BlockWorld,
                     dim: i32, pos: Pos) -> u64 {
        let boosted = world.block(dim, add(pos, (0, -1, 0)))
            .short() == "moss_block";
        (if boosted { 12000 } else { 24000 } / 3) as u64
            + self.rng.below(300) as u64
    }

    /// Velors `sniffer_egg_tick` / Frogspawn tick. Bedrock
    /// boundary: `cracked_state` strings; hatch spawns are
    /// coordinator entities via `Effect::Custom` 2003 (same
    /// payload the bridge maps `hatch`/`hatch_sniffer` to;
    /// server arm still owed -- snifflet vs 2-5 tadpoles is
    /// decided by the block that was there, gone by then, so
    /// the arm must key off... nothing: coordinator should
    /// treat 2003 as hatch-at-pos and check its own record.
    /// Stated plainly, not faked).
    fn hatch_tick(&mut self, world: &mut dyn BlockWorld,
                  now: u64, dim: i32, pos: Pos,
                  effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        match view.short() {
            "sniffer_egg" => {
                let next = match view.string("cracked_state") {
                    Some("no_cracks") | None => Some("cracked"),
                    Some("cracked") => Some("max_cracked"),
                    _ => None,
                };
                match next {
                    Some(stage) => {
                        world.set_block(dim, pos, &view.clone()
                            .with_str("cracked_state", stage));
                        effects.push(Effect::Sound {
                            dim, pos,
                            name: "block.sniffer_egg.crack",
                        });
                        let delay =
                            self.sniffer_delay(world, dim, pos);
                        self.schedule(now, dim, pos, delay,
                                      TickKind::Hatch, 0);
                    }
                    None => {
                        world.set_block(dim, pos,
                                        &BlockView::air());
                        effects.push(Effect::Sound {
                            dim, pos,
                            name: "block.sniffer_egg.hatch",
                        });
                        effects.push(Effect::Custom {
                            dim, pos, payload: 2003,
                        });
                        self.on_block_changed(dim, pos);
                    }
                }
            }
            "frogspawn" | "frog_spawn" => {
                let survives = can_survive(world, dim, pos, &view);
                world.set_block(dim, pos, &BlockView::air());
                if survives {
                    effects.push(Effect::Custom {
                        dim, pos, payload: 2003,
                    });
                }
                self.on_block_changed(dim, pos);
            }
            _ => {}
        }
    }

    /// Velors `heart_tick`/`heart_has_required_logs`/
    /// `creaking_active`, Bedrock states: `active` +
    /// `pillar_axis` (Java `creaking_heart_state` has no
    /// Bedrock twin; registry drops it). Active = pale oak
    /// logs (same axis) on both ends AND overworld night
    /// 12600..=23400. Rechecks every 20t while present so
    /// dawn/dusk flip it without a neighbour change (the
    /// block-entity tick's job in Velors).
    fn heart_tick(&mut self, world: &mut dyn BlockWorld,
                  now: u64, ctx: &TickCtx, dim: i32, pos: Pos) {
        let view = world.block(dim, pos);
        if view.short() != "creaking_heart" { return; }
        let axis = view.string("pillar_axis").unwrap_or("y");
        let ends: [Pos; 2] = match axis {
            "x" => [(-1, 0, 0), (1, 0, 0)],
            "z" => [(0, 0, -1), (0, 0, 1)],
            _ => [(0, -1, 0), (0, 1, 0)],
        };
        let neighbours = ends.map(|d| world.block(dim, add(pos, d)));
        let active = velors_world::level::bedrock_heart_active(
            axis,
            neighbours.each_ref().map(|n| {
                (n.name.as_str(),
                 n.string("pillar_axis").unwrap_or("y"))
            }),
            dim == 0, ctx.time_of_day, ctx.thundering);
        if view.boolean("active", false) != active {
            world.set_block(dim, pos, &view.clone()
                .with_int("active", active as i64));
            self.on_block_changed(dim, pos);
        }
        self.schedule(now, dim, pos, 20, TickKind::Heart, 0);
    }

    fn gravity_check(&mut self, world: &mut dyn BlockWorld, dim: i32,
                     pos: Pos, effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        let below = add(pos, (0, -1, 0));
        let bv = world.block(dim, below);
        if velors_world::level::bedrock_should_fall(
            view.short(), bv.short(), is_replaceable(bv.short()),
            fluid_info(&bv).is_some(), pos.1, -64) {
            world.set_block(dim, pos, &BlockView::air());
            effects.push(Effect::SpawnFalling {
                dim, pos, block: view.name.clone(),
            });
            self.on_block_changed(dim, pos);
        }
    }

    fn update_rail(&mut self, world: &mut dyn BlockWorld, dim: i32,
                   pos: Pos, view: &BlockView) {
        let mut conn = [false; 4]; // N S W E (same level or one up)
        let mut raised = [false; 4];
        // Solidity of the one cell above this rail, read
        // lazily on the first raised candidate and reused
        // for the rest: the loop writes nothing, so the
        // answer cannot change between directions, yet it
        // was re-read once per raised neighbour (up to
        // four `is_solid` reads of the same cell, each an
        // allocating `world.block` clone under the trait
        // default). Flat rails still pay no read at all.
        let mut above_solid: Option<bool> = None;
        for (i, d) in [(0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)]
            .iter().enumerate() {
            if is_rail(world.block(dim, add(pos, *d)).short()) {
                conn[i] = true;
            } else if is_rail(world.block(dim, add(pos, (d.0, 1, d.2))).short())
                && !*above_solid.get_or_insert_with(
                    || world.is_solid(dim, add(pos, (0, 1, 0))))
            {
                conn[i] = true;
                raised[i] = true;
            }
        }
        let dir = rail_direction(view.short(), conn, raised,
                                 view.int("rail_direction", 0) as i32);
        if dir as i64 != view.int("rail_direction", 0) {
            let nv = view.clone().with_int("rail_direction", dir as i64);
            world.set_block(dim, pos, &nv);
        }
    }
}

/// BH sculk lane: resonance event identifier for a
/// frequency 1..=15 -- canonical copy in `live48::sculk`
/// (single owner); re-exported so existing
/// `block_tick::resonate_event` callers keep working.
pub use crate::live48::sculk::resonate_event;

pub fn is_rail(short: &str) -> bool {
    velors_world::level::bedrock_is_rail(short)
}

/// Velors `RailShape` from Bedrock neighbour connections [N,S,W,E]
/// and raised flags. The decision is owned by
/// `velors_world::level::bedrock_rail_shape` (rails.rs); this is only
/// the existing block-tick boundary name.
pub fn rail_shape(short: &str,
                  conn: [bool; 4], raised: [bool; 4],
                  current: i32)
    -> velors_world::level::RailShape
{
    velors_world::level::bedrock_rail_shape(
        short, conn, raised, current)
}

/// Bedrock `rail_direction` int for a Velors `RailShape`.
pub fn rail_direction_of_shape(
    shape: velors_world::level::RailShape) -> i32
{
    shape.bedrock_direction()
}

/// Bedrock `rail_direction` from connections [N,S,W,E] and
/// raised flags; see [`rail_shape`] for the decision owner.
pub fn rail_direction(short: &str, conn: [bool; 4],
                      raised: [bool; 4], current: i32) -> i32 {
    velors_world::level::bedrock_rail_direction(
        short, conn, raised, current)
}

// ---------------------------------------------------------------------------
// Support / survival rules (Velors level/survive.rs shape, Bedrock set)
// ---------------------------------------------------------------------------

/// Can this block stay where it is? Unknown/full blocks always can;
/// only the attachment-sensitive set is checked.
pub fn can_survive(world: &dyn BlockWorld, dim: i32, pos: Pos,
                   view: &BlockView) -> bool {
    let s = view.short();
    let below_pos = add(pos, (0, -1, 0));
    let below = world.block(dim, below_pos);
    let b = below.short();
    // Lazy solidity: most arms (fall-through blocks,
    // crops, cocoa, soil plants) never consult it, yet
    // the eager form ran up to six `is_solid` reads --
    // each an allocating `block` clone under the trait
    // default -- on every neighbour update. Closures
    // keep the same short-circuit order and values;
    // only arms that need solidity pay for it.
    let solid_below = || world.is_solid(dim, below_pos);
    let side_solid = || DIRS4.iter()
        .any(|d| world.is_solid(dim, add(pos, *d)));
    let any_solid = || solid_below() || side_solid()
        || world.is_solid(dim, add(pos, (0, 1, 0)));

    // Pitcher is two cells from growth 3 (Velors
    // PitcherCropBlock): the upper half survives on its
    // lower half, not on farmland -- demanding farmland
    // below it popped every mature pitcher on neighbour
    // update.
    if s == "pitcher_crop" {
        return if view.boolean("upper_block_bit", false) {
            b == "pitcher_crop"
                && !below.boolean("upper_block_bit", false)
        } else {
            b == "farmland"
        };
    }
    // Crops on farmland (beetroot/wheat/carrot/potato/stems).
    if matches!(s, "wheat" | "carrots" | "potatoes" | "beetroots"
        | "beetroot" | "melon_stem" | "pumpkin_stem"
        | "attached_melon_stem" | "attached_pumpkin_stem"
        | "torchflower_crop") {
        return b == "farmland";
    }
    if s == "nether_wart" { return b == "soul_sand"; }
    if s == "cocoa" {
        // Bind each neighbour once: the old form
        // block-read the same cell twice whenever the
        // first test missed.
        return DIRS4.iter().any(|d| {
            let n = world.block(dim, add(pos, *d));
            let ns = n.short();
            ns.contains("jungle_log") || ns == "jungle_wood"
        });
    }
    if s == "sweet_berry_bush" {
        // Widened to the dirt-tag soils (as bamboo's
        // canonical set, minus its sand/gravel rows):
        // rooted/mycelium/mud/muddy/pale now support.
        // This widening is local to the near arms --
        // cactus/sugar/kelp owners below are untouched
        // (pinned by
        // `bh_widened_soils_no_leak_cactus_sugar_kelp`).
        return matches!(b, "grass_block" | "dirt" | "podzol"
            | "coarse_dirt" | "rooted_dirt" | "dirt_with_roots"
            | "farmland" | "moss_block" | "mycelium" | "mud"
            | "muddy_mangrove_roots" | "pale_moss_block");
    }
    if s == "cactus" {
        // Single owner: live48 `block_column::
        // cactus_survives` (sand/red_sand/cactus below
        // and no solid side neighbour at this y);
        // unknown below fails closed in the owner.
        // Deleted local duplicate list. Adjacency is
        // identical to the owner contract by
        // construction: `is_solid_name` over DIRS4 at
        // own y, NOT `world.is_solid` -- the
        // production override is registry solidity
        // (cactus/carpet/candle solid=1 there), which
        // popped cactus beside cactus/carpet though
        // the owner rule allows both. Pinned by
        // `bh_cactus_can_survive_exhaustive` under an
        // always-solid `is_solid` override world.
        let side = DIRS4.iter().any(|d| {
            is_solid_name(
                world.block(dim, add(pos, *d)).short())
        });
        return crate::live48::block_column::
            cactus_survives(b, side);
    }
    if s == "sugar_cane" || s == "reeds" {
        if matches!(b, "sugar_cane" | "reeds") { return true; }
        // Single owner soil: live48 `block_column::
        // sugar_cane_shore_soil_survives` (the eight
        // vanilla soils: grass_block/dirt/podzol/
        // coarse_dirt/sand/red_sand/mud/moss_block);
        // unknown / non-soil fails closed. Deleted
        // local duplicate list. Wet base cane on
        // podzol/coarse_dirt/moss_block survives via
        // the owner; dry cane still pops on the
        // adjacent-water check below.
        if !crate::live48::block_column::
            sugar_cane_shore_soil_survives(b) {
            return false;
        }
        // Water (or frosted ice) adjacent to the ground block.
        return DIRS4.iter().any(|d| {
            matches!(world.block(dim, add(below_pos, *d)).short(),
                     "water" | "flowing_water" | "frosted_ice")
        });
    }
    if matches!(s, "bamboo" | "bamboo_sapling") {
        // Single owner: live48 `bamboo_survives_on`
        // (own stalk/sapling + canonical SOILS incl.
        // pale_moss_block, muddy_mangrove_roots,
        // suspicious_sand, suspicious_gravel, which the
        // deleted local duplicate list missed). The
        // owner itself folds the Bedrock alias
        // `dirt_with_roots` -> `rooted_dirt`, so pass
        // the bare short name `b` through unnormalised;
        // no second soil list here to drift.
        return crate::live48::bamboo::bamboo_survives_on(b);
    }
    if matches!(s, "kelp" | "seagrass" | "tall_seagrass") {
        // Single owner: live48 `block_column::
        // kelp_survives` (water/kelp support, known
        // non-supports pop, resolved-solid support).
        // Deleted the local duplicate list. Solidity
        // is fail-closed: `Some(def.solid)` only when
        // the real below name resolves in the block
        // registry, `None` when it does not, so an
        // unknown below no longer reads solid via the
        // `is_solid_name` default. DELTA: unknown /
        // unresolved below now pops (was fail-open
        // survive); `kelp_plant` below now supports
        // (owner's stacked form).
        let below_solid = crate::registry::registry()
            .block(&below.name)
            .map(|def| def.solid);
        return crate::live48::block_column::
            kelp_survives(Some(&below.name), below_solid);
    }
    if s == "lily_pad" || s == "waterlily" {
        return matches!(b, "water" | "flowing_water" | "ice"
            | "frosted_ice");
    }
    if s.ends_with("_sapling") || s == "mangrove_propagule" {
        return matches!(b, "dirt" | "grass_block" | "podzol"
            | "coarse_dirt" | "rooted_dirt" | "dirt_with_roots"
            | "moss_block" | "mud" | "mycelium" | "farmland"
            | "muddy_mangrove_roots" | "pale_moss_block"
            | "clay");
    }
    if s == "red_mushroom" || s == "brown_mushroom" {
        return solid_below(); // light rule is placement-only in vanilla
    }
    // Ceiling plants: hanging roots under rooted dirt,
    // spore blossom under a solid block.
    if s == "hanging_roots" || s == "spore_blossom" {
        return world.is_solid(dim, add(pos, (0, 1, 0)))
            || (s == "hanging_roots"
                && world.block(dim, add(pos, (0, 1, 0))).short()
                    == "hanging_roots");
    }
    // Plants on soil-ish ground.
    if is_ground_plant(s) {
        // Two-high plants: upper half sits on lower half.
        if b == s && matches!(s, "tall_grass" | "large_fern"
            | "sunflower" | "lilac" | "rose_bush" | "peony"
            | "pitcher_plant") {
            return true;
        }
        return matches!(b, "dirt" | "grass_block" | "podzol"
            | "coarse_dirt" | "rooted_dirt" | "dirt_with_roots"
            | "moss_block" | "mud" | "mycelium" | "farmland"
            | "sand" | "red_sand"
            | "muddy_mangrove_roots" | "pale_moss_block")
            || (matches!(s, "crimson_roots" | "warped_roots"
                | "crimson_fungus" | "warped_fungus" | "nether_sprouts")
                && matches!(b, "crimson_nylium" | "warped_nylium"
                    | "soul_soil" | "netherrack"));
    }
    if s == "dead_bush" || s == "deadbush" {
        return matches!(b, "sand" | "red_sand" | "dirt" | "terracotta"
            | "hardened_clay"
            | "podzol" | "coarse_dirt")
            || b.ends_with("_terracotta");
    }
    // Flat-on-ground set: rails, plates, wire, carpet, snow, signs...
    if is_rail(s) || s.ends_with("_pressure_plate")
        || s.ends_with("_standing_sign")
        || matches!(s, "redstone_wire" | "snow_layer" | "standing_sign"
            | "sign" | "repeater" | "powered_repeater"
            | "unpowered_repeater" | "comparator" | "powered_comparator"
            | "unpowered_comparator" | "tripwire" | "trip_wire"
            | "flower_pot"
            | "daylight_detector" | "daylight_detector_inverted"
            | "sculk_vein" | "glow_lichen" | "moss_carpet")
        || s.ends_with("_carpet") {
        return solid_below() || (s == "snow_layer"
            && matches!(b, "snow_layer" | "ice" | "packed_ice"));
    }
    if s == "torch" || s == "soul_torch" || s == "redstone_torch"
        || s == "unlit_redstone_torch" || s == "underwater_torch"
        || s.starts_with("colored_torch_") {
        return match view.string("torch_facing_direction") {
            Some("top") | None => solid_below() || side_solid(),
            Some(_) => side_solid(),
        };
    }
    if s == "lever" {
        // Support is the attached block only (lever_direction),
        // not any neighbour: a wall lever whose wall is removed
        // pops even if the floor below is solid (vanilla).
        let off = crate::redstone::lever_attached_offset(
            view.string("lever_direction"));
        return world.is_solid(dim, add(pos, off));
    }
    if s.ends_with("_button") {
        let off = crate::redstone::button_attached_offset(view);
        return world.is_solid(dim, add(pos, off));
    }
    if s == "tripwire_hook" || s == "ladder" || s == "vine"
        || s == "wall_sign" || s.ends_with("_wall_sign")
        || s == "wall_torch" || s.ends_with("_banner")
        || s == "item_frame" || s == "glow_item_frame"
        || s == "frame" || s == "glow_frame"
        || s == "painting" {
        return any_solid();
    }
    if s.ends_with("_door") {
        // Lower half needs ground; upper needs the lower half.
        if view.boolean("upper_block_bit", false) {
            return below.short() == s;
        }
        return solid_below();
    }
    if s == "bed" {
        return solid_below();
    }
    if s == "scaffolding" {
        // Single owner: Velors `ScaffoldingBlock.getDistance`
        // (`level/survive.rs`); Bedrock `stability` is Java
        // `distance`. A merely solid side neighbour does not
        // support scaffolding -- only a sturdy top face below
        // or a velorstal scaffolding chain within distance.
        let stability = |view: &BlockView| {
            (view.short() == "scaffolding")
                .then(|| view.int("stability", 7) as i32)
        };
        let mut neighbours = [None; 4];
        for (slot, d) in neighbours.iter_mut().zip(DIRS4.iter()) {
            *slot = stability(&world.block(dim, add(pos, *d)));
        }
        return velors_world::level::Behaviours::
            bedrock_scaffolding_survives(
                stability(&below), solid_below(), neighbours);
    }
    if s == "pointed_dripstone" {
        return solid_below() || world.is_solid(dim, add(pos, (0, 1, 0)))
            || b == "pointed_dripstone"
            || world.block(dim, add(pos, (0, 1, 0))).short()
                == "pointed_dripstone";
    }
    if s == "hanging_sign" || s.ends_with("_hanging_sign") {
        return solid_below() || world.is_solid(dim, add(pos, (0, 1, 0)));
    }
    if s == "chorus_plant" || s == "chorus_flower" {
        return solid_below() || side_solid() || b == "chorus_plant"
            || b == "end_stone";
    }
    if s.contains("coral") && !s.ends_with("_block") {
        return solid_below() || side_solid();
    }
    if s == "frogspawn" || s == "frog_spawn" {
        // Floats on water (Velors supports_frogspawn fluid),
        // not on solid ground.
        return matches!(b, "water" | "flowing_water"
                        | "bubble_column");
    }
    if s == "pale_hanging_moss" {
        return world.is_solid(dim, add(pos, (0, 1, 0)))
            || world.block(dim, add(pos, (0, 1, 0))).short()
                == "pale_hanging_moss";
    }
    if s.ends_with("_candle") || s == "candle" || s == "sea_pickle"
        || s == "turtle_egg" || s == "sniffer_egg" {
        return solid_below();
    }
    if matches!(s, "small_amethyst_bud" | "medium_amethyst_bud"
                | "large_amethyst_bud" | "amethyst_cluster") {
        return any_solid();
    }
    if s == "end_rod" || s == "chain" {
        return any_solid();
    }
    if s == "lantern" || s == "soul_lantern" {
        // Standing lantern needs ground; hanging needs ceiling.
        return if view.boolean("hanging", false) {
            world.is_solid(dim, add(pos, (0, 1, 0)))
        } else {
            solid_below()
        };
    }
    // (Later hanging-sign / wall-sign / banner /
    // tall-plant / glow-lichen arms that used to sit
    // here were unreachable -- earlier arms own them.)
    true
}

pub fn is_ground_plant(s: &str) -> bool {
    matches!(s, "grass" | "short_grass" | "tall_grass" | "fern"
        | "large_fern" | "dandelion" | "poppy" | "allium"
        | "azure_bluet" | "oxeye_daisy" | "cornflower"
        | "lily_of_the_valley" | "wither_rose" | "sunflower" | "lilac"
        | "rose_bush" | "peony" | "pink_petals" | "torchflower"
        | "open_eyeblossom" | "closed_eyeblossom"
        | "pitcher_plant" | "crimson_roots" | "warped_roots"
        | "crimson_fungus" | "warped_fungus" | "nether_sprouts"
        | "azalea" | "flowering_azalea"
        | "big_dripleaf" | "small_dripleaf"
        | "small_dripleaf_block")
        // `_flower` minus chorus (end-stone plant, own
        // arm in can_survive); no `_roots` suffix --
        // crimson/warped roots are named above, hanging
        // roots hang and mangrove roots are solid blocks.
        || (s.ends_with("_flower") && s != "chorus_flower")
        || s.ends_with("_tulip")
}

/// Drop when support pops (vanilla-ish identity drops).
pub fn pop_drops(view: &BlockView) -> Vec<(String, i32)> {
    let s = view.short();
    let item = match s {
        "redstone_wire" => "minecraft:redstone",
        "wheat" if view.int("growth", 0) < 7 => "minecraft:wheat_seeds",
        "carrots" => "minecraft:carrot",
        "potatoes" => "minecraft:potato",
        "beetroots" | "beetroot" => {
            // Mature: the guaranteed beetroot; seeds are
            // the 0..=3 chance extra (`pop_drops_full`),
            // owed a roll-carrying pop path, not guessed.
            if view.int("growth", 0) >= 3 {
                return vec![("minecraft:beetroot".into(), 1)];
            }
            "minecraft:beetroot_seeds"
        }
        "melon_stem" | "attached_melon_stem" =>
            "minecraft:melon_seeds",
        "pumpkin_stem" | "attached_pumpkin_stem" =>
            "minecraft:pumpkin_seeds",
        "torchflower_crop" => "minecraft:torchflower_seeds",
        // Registry drop field: berries variants drop glow
        // berries, plain cave vines drop nothing (identity
        // fallback invented a `cave_vines` item).
        "cave_vines_body_with_berries"
        | "cave_vines_head_with_berries" =>
            "minecraft:glow_berries",
        "cave_vines" => return Vec::new(),
        // One plant, two cells: only the lower half drops,
        // like doors -- the pod it was planted from while
        // immature, the pitcher plant itself once mature
        // (growth 4), mirroring `pop_drops_full`. The pop
        // path always gave the pod, so a mature pitcher
        // whose support was removed (or that fluid washed
        // away) dropped a pod instead of the plant.
        "pitcher_crop" => {
            if view.boolean("upper_block_bit", false) {
                return Vec::new();
            }
            return vec![(if view.int("growth", 0) >= 4 {
                "minecraft:pitcher_plant".into()
            } else {
                "minecraft:pitcher_pod".into()
            }, 1)];
        }
        "cocoa" => {
            if view.int("growth", 0) >= 2 {
                return vec![("minecraft:cocoa_beans".into(), 3)];
            }
            "minecraft:cocoa_beans"
        }
        "sweet_berry_bush" => {
            // Unripe (growth < 2) drops nothing; ripe
            // minimums are 1 (growth 2) / 2 (growth 3),
            // the roll extra is owed (`pop_drops_full`).
            match view.int("growth", 0) {
                g if g >= 3 => return vec![
                    ("minecraft:sweet_berries".into(), 2)],
                2 => "minecraft:sweet_berries",
                _ => return Vec::new(),
            }
        }
        "nether_wart" => {
            // Mature minimum 2 (range 2..=4 in
            // `pop_drops_full`); immature drops itself.
            if view.int("growth", 0) >= 3 {
                return vec![("minecraft:nether_wart".into(), 2)];
            }
            "minecraft:nether_wart"
        }
        "torch" | "wall_torch" => "minecraft:torch",
        "soul_torch" | "soul_wall_torch" => "minecraft:soul_torch",
        "redstone_torch" | "unlit_redstone_torch" => {
            "minecraft:redstone_torch"
        }
        "snow_layer" => {
            // One snowball per layer, as `pop_drops_full`.
            let layers = view.int("height", 0).clamp(0, 7) + 1;
            return vec![("minecraft:snowball".into(),
                         layers as i32)];
        }
        "tripwire" | "trip_wire" => "minecraft:string",
        // Kelp drops itself (registry drop field); only
        // seagrass is shears-only and drops nothing.
        "kelp" => "minecraft:kelp",
        "seagrass" | "tall_seagrass" => return Vec::new(),
        "fire" | "soul_fire" => return Vec::new(),
        "powered_repeater" | "unpowered_repeater" => "minecraft:repeater",
        "powered_comparator" | "unpowered_comparator" => {
            "minecraft:comparator"
        }
        "daylight_detector_inverted" => "minecraft:daylight_detector",
        // Registry drop field (data/block_registry.txt):
        // support/water-poppable names whose identity
        // fallback invented the block as its own item.
        // Signs/banners drop the item form, not the
        // placed form (`darkoak_*` is the irregular
        // species spelling; bare sign = oak).
        "standing_sign" | "wall_sign" => "minecraft:oak_sign",
        "darkoak_standing_sign" | "darkoak_wall_sign" => {
            "minecraft:dark_oak_sign"
        }
        "standing_banner" | "wall_banner" => "minecraft:banner",
        "bamboo_sapling" => "minecraft:bamboo",
        "reeds" => "minecraft:sugar_cane",
        "chorus_plant" => "minecraft:chorus_fruit",
        // Legacy stored spellings accepted elsewhere in
        // this file (translator/solid/light rows).
        "redstone_wall_torch" => "minecraft:redstone_torch",
        "powered_rail" => "minecraft:golden_rail",
        // Registry drop field is empty: bare pop gives
        // nothing (shears/silk-touch only in vanilla).
        "frog_spawn" | "frogspawn" | "pale_hanging_moss"
        | "glow_lichen" | "sculk_vein" | "vine"
        | "hanging_roots" | "nether_sprouts"
        | "small_dripleaf_block" | "turtle_egg"
        | "small_amethyst_bud" | "medium_amethyst_bud"
        | "large_amethyst_bud" => return Vec::new(),
        // Coral plants/fans/wall fans: empty drop field;
        // `*_coral_block` is a full cube, not in this arm.
        _ if s.contains("coral") && !s.ends_with("_block") => {
            return Vec::new();
        }
        _ if s.ends_with("_standing_sign")
            || s.ends_with("_wall_sign") =>
        {
            let species = s.trim_end_matches("_standing_sign")
                .trim_end_matches("_wall_sign");
            return vec![(format!("minecraft:{species}_sign"), 1)];
        }
        // Agree with pop_drops_full: cluster = 4 shards,
        // bed head half drops nothing (foot drops one).
        "amethyst_cluster" => {
            return vec![("minecraft:amethyst_shard".into(), 4)];
        }
        "bed" => {
            if view.boolean("head_piece_bit", false) {
                return Vec::new();
            }
            return vec![("minecraft:bed".into(), 1)];
        }
        _ if s.ends_with("_door") => {
            if view.boolean("upper_block_bit", false) {
                return Vec::new();
            }
            return vec![(format!("minecraft:{}", s), 1)];
        }
        _ => return vec![(format!("minecraft:{}", s), 1)],
    };
    vec![(item.to_string(), 1)]
}

// ---------------------------------------------------------------------------
// Fluids (Velors level/fluids.rs shape; Bedrock liquid_depth semantics)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluidKind { Water, Lava }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FluidInfo {
    pub kind: FluidKind,
    /// 0 = source/full, 1..=7 flowing levels (higher = shallower).
    pub level: i32,
    pub falling: bool,
}
impl FluidInfo {
    pub fn is_source(&self) -> bool { self.level == 0 && !self.falling }

    /// Velors `FluidState` for this cell (BH-laneM direct logic):
    /// Bedrock `liquid_depth` level L (1..=7 flowing, 0 source) is
    /// Java amount `8 - L`; falling carries over unchanged.
    pub fn velors(&self) -> velors_world::fluid::FluidState {
        use velors_world::fluid::{FluidKind as HKind, FluidState};
        let kind = match (self.kind, self.is_source()) {
            (FluidKind::Water, true) => HKind::Water,
            (FluidKind::Water, false) => HKind::FlowingWater,
            (FluidKind::Lava, true) => HKind::Lava,
            (FluidKind::Lava, false) => HKind::FlowingLava,
        };
        // Falling fluid is amount 8 in vanilla whatever its
        // Bedrock depth byte says (level >= 8 => amount 8).
        let amount = if self.is_source() || self.falling {
            8
        } else {
            (8 - self.level.clamp(1, 7)) as u8
        };
        FluidState::new(kind, amount, self.falling)
    }

    /// Inverse of [`FluidInfo::velors`]; `None` for Velors's
    /// empty/mod fluids (no Bedrock cell in this engine).
    pub fn from_velors(
        state: velors_world::fluid::FluidState,
    ) -> Option<FluidInfo> {
        use velors_world::fluid::FluidKind as HKind;
        let kind = match state.kind() {
            HKind::Water | HKind::FlowingWater => FluidKind::Water,
            HKind::Lava | HKind::FlowingLava => FluidKind::Lava,
            _ => return None,
        };
        if state.is_source() {
            return Some(FluidInfo { kind, level: 0, falling: false });
        }
        Some(FluidInfo {
            kind,
            // Canonical internal falling level is 1 (it spreads
            // sideways at level 1); amount is 8.
            level: if state.falling() {
                1
            } else {
                (8 - i32::from(state.amount())).clamp(1, 7)
            },
            falling: state.falling(),
        })
    }
}

/// Bedrock: `water`/`lava` are sources (depth 0), `flowing_*` carry
/// `liquid_depth` 1..=7, +8 when falling.
pub fn fluid_info(view: &BlockView) -> Option<FluidInfo> {
    let (kind, flowing) = match view.short() {
        "water" => (FluidKind::Water, false),
        "flowing_water" => (FluidKind::Water, true),
        "lava" => (FluidKind::Lava, false),
        "flowing_lava" => (FluidKind::Lava, true),
        _ => return None,
    };
    let depth = view.int("liquid_depth", 0) as i32;
    if !flowing {
        return Some(FluidInfo { kind, level: 0, falling: false });
    }
    Some(FluidInfo {
        kind,
        level: (depth & 7).clamp(1, 7),
        falling: depth >= 8,
    })
}

pub fn fluid_view(kind: FluidKind, level: i32, falling: bool) -> BlockView {
    if level <= 0 && !falling {
        return BlockView::new(match kind {
            FluidKind::Water => "minecraft:water",
            FluidKind::Lava => "minecraft:lava",
        }).with_int("liquid_depth", 0);
    }
    let name = match kind {
        FluidKind::Water => "minecraft:flowing_water",
        FluidKind::Lava => "minecraft:flowing_lava",
    };
    // Canonical falling depth is exactly 8 (amount 8); depths
    // 9..=15 read back as falling too but vanilla never writes
    // them (`getNewLiquid` falling amount is 8).
    BlockView::new(name)
        .with_int("liquid_depth", if falling {
            8
        } else {
            level.clamp(1, 7)
        } as i64)
}

/// Vanilla flow delay: water 5t, lava 30t overworld / 10t nether.
pub fn fluid_delay(view: &BlockView, dim: i32) -> u64 {
    // Direct vendored Velors `Fluid.getTickDelay`: water 5,
    // lava 30 / 10 in the fast-lava dimension (Bedrock nether
    // dim 1). Non-fluid views keep the old 5t default.
    match fluid_info(view) {
        Some(f) => velors_world::level::fluid_tick_delay(
            f.velors().kind(), dim == 1, || None)
            .max(1) as u64,
        None => 5,
    }
}

fn fluid_decay(kind: FluidKind, dim: i32) -> i32 {
    let info = FluidInfo { kind, level: 0, falling: false };
    velors_world::level::fluid_drop_off(info.velors().kind(), dim == 1, || None)
}

/// Vanilla `getSlopeFindDistance`: water 4, lava 4 in the
/// Nether (fast lava) but only 2 elsewhere -- overworld lava
/// does not seek a hole 3-4 cells away.
pub fn fluid_slope_distance(kind: FluidKind, dim: i32) -> i32 {
    let info = FluidInfo { kind, level: 0, falling: false };
    velors_world::level::fluid_slope_find_distance(
        info.velors().kind(), dim == 1, || None)
}

/// Vanilla fluid amount: source and falling are 8, flowing
/// level L is 8-L.
pub fn fluid_amount(info: &FluidInfo) -> i32 {
    // Direct vendored Velors `FluidState::amount`.
    i32::from(info.velors().amount())
}

/// Filled bucket item holding this fluid -- direct vendored
/// Velors `fluid_bucket` (`Fluid.getBucket`, buckets.rs).
/// Source kind is passed; Velors answers the same bucket
/// for the flowing kind (asserted in tests).
pub fn fluid_bucket_item(kind: FluidKind) -> &'static str {
    let info = FluidInfo { kind, level: 0, falling: false };
    velors_world::level::fluid_bucket(info.velors().kind())
        .expect("water/lava always have a bucket in Velors")
}

/// Bucket-fill sound for this fluid -- direct vendored
/// Velors `fluid_pickup_sound` (`Fluid.getPickupSound`).
/// Java sound id; coordinator maps to Bedrock if needed.
pub fn fluid_pickup_sound(kind: FluidKind) -> &'static str {
    let info = FluidInfo { kind, level: 0, falling: false };
    velors_world::level::fluid_pickup_sound(
        info.velors().kind())
        .expect("water/lava always have a pickup sound")
}

/// Bucket-empty sound for this fluid -- direct vendored
/// Velors `fluid_empty_sound`
/// (`BucketItem.playEmptySound`). Java sound id.
pub fn fluid_empty_sound(kind: FluidKind) -> &'static str {
    let info = FluidInfo { kind, level: 0, falling: false };
    velors_world::level::fluid_empty_sound(
        info.velors().kind())
        .expect("water/lava always have an empty sound")
}

impl BlockTickEngine {
    fn fluid_tick(&mut self, world: &mut dyn BlockWorld, now: u64,
                  dim: i32, pos: Pos, effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        let Some(mut info) = fluid_info(&view) else { return };
        // Water evaporates in the Nether when it would flow.
        if dim == 1 && info.kind == FluidKind::Water {
            world.set_block(dim, pos, &BlockView::air());
            effects.push(Effect::Sound {
                dim, pos, name: "random.fizz",
            });
            self.on_block_changed(dim, pos);
            return;
        }
        // Lava/water interaction at this cell (backstop; the
        // neighbour-update path normally resolves it at once).
        if let Some(solid) = fluid_interaction(world, dim, pos, &info) {
            world.set_block(dim, pos, &BlockView::new(solid));
            effects.push(Effect::Sound { dim, pos, name: "random.fizz" });
            self.on_block_changed(dim, pos);
            return;
        }
        // FlowingFluid.tick: a non-source first recomputes its
        // own state from its neighbours (`getNewLiquid`) --
        // strengthening when a stronger feeder appears,
        // receding by dropOff per tick when feeders weaken,
        // becoming a source between two water sources, falling
        // when fed from above, vanishing at amount <= 0 -- then
        // spreads in the same tick. A changed level reschedules
        // at getSpreadDelay (lava rising: 3/4 chance of 4x).
        if !info.is_source() {
            match new_liquid(world, dim, pos, &info) {
                None => {
                    world.set_block(dim, pos, &BlockView::air());
                    self.on_block_changed(dim, pos);
                    return;
                }
                Some(new) if new != info => {
                    let nv = fluid_view(new.kind, new.level,
                                        new.falling);
                    world.set_block(dim, pos, &nv);
                    let above_same_family = fluid_info(
                        &world.block(dim, add(pos, (0, 1, 0))))
                        .map(|f| f.kind == info.kind)
                        .unwrap_or(false);
                    let delay = self.fluid_spread_delay(
                        dim, &info, &new, above_same_family);
                    self.schedule(now, dim, pos, delay,
                                  TickKind::Fluid, 0);
                    self.on_block_changed(dim, pos);
                    info = new;
                }
                Some(_) => {}
            }
        }
        // Flow down first. With 3+ source neighbours vanilla
        // also spreads sideways in the same tick; otherwise
        // the downward flow is the whole spread.
        let below_pos = add(pos, (0, -1, 0));
        let below = world.block(dim, below_pos);
        if can_flow_into(world, dim, below_pos, &below, &info) {
            // Lava falling onto water makes stone; water onto
            // a lava source makes obsidian, onto flowing lava
            // cobblestone (the lava cell converts).
            if let Some(bf) = fluid_info(&below) {
                if bf.kind != info.kind {
                    let solid = match (info.kind, bf.is_source()) {
                        (FluidKind::Lava, _) => "minecraft:stone",
                        (FluidKind::Water, true) => "minecraft:obsidian",
                        (FluidKind::Water, false) => {
                            "minecraft:cobblestone"
                        }
                    };
                    world.set_block(dim, below_pos,
                                    &BlockView::new(solid));
                    effects.push(Effect::Sound {
                        dim, pos: below_pos, name: "random.fizz",
                    });
                    self.on_block_changed(dim, below_pos);
                    return;
                }
            }
            if is_water_breakable(below.short()) {
                for (item, count) in pop_drops(&below) {
                    effects.push(Effect::Drop {
                        dim, pos: below_pos, item, count });
                }
            }
            let nv = fluid_view(info.kind, 1, true);
            world.set_block(dim, below_pos, &nv);
            self.schedule(now, dim, below_pos, fluid_delay(&nv, dim),
                          TickKind::Fluid, 0);
            self.on_block_changed(dim, below_pos);
            let sources = DIRS4.iter().filter(|d| {
                fluid_info(&world.block(dim, add(pos, **d)))
                    .map(|f| f.is_source() && f.kind == info.kind)
                    .unwrap_or(false)
            }).count();
            if sources >= 3 {
                self.fluid_spread_sides(world, now, dim, pos,
                                        &info, effects);
            }
            return;
        }
        // No downward flow: a non-source over a hole (same-kind
        // fluid or a cell it could hold below) does not spread
        // sideways -- it is waiting to fall. Sources always do.
        // `can_flow_into(below)` is known false here: the
        // flow-down branch above returns on every true path
        // and nothing wrote to the world since, so re-asking
        // only repeated its name checks plus an `is_solid`
        // read of the cell below on every fluid tick that
        // spreads sideways over solid ground.
        let hole_below = fluid_info(&below)
            .map(|f| f.kind == info.kind).unwrap_or(false);
        if info.is_source() || !hole_below {
            self.fluid_spread_sides(world, now, dim, pos,
                                    &info, effects);
        }
    }

    /// `LavaFluid.getSpreadDelay`: when lava's level rises
    /// (height increases, neither state falling) the reschedule
    /// is 4x the tick delay with 3/4 probability; everything
    /// else is the plain tick delay.
    fn fluid_spread_delay(&mut self, dim: i32, old: &FluidInfo,
                          new: &FluidInfo, above_same_family: bool)
        -> u64 {
        velors_world::level::fluid_spread_delay(
            new.velors().kind(),
            old.velors(),
            new.velors(),
            above_same_family,
            dim == 1,
            || None,
            || self.rng.below(4) as i32,
        )
        .max(1) as u64
    }

    /// Velorstal spread toward the nearest drop (slope search),
    /// else all reachable sides.
    fn fluid_spread_sides(&mut self, world: &mut dyn BlockWorld,
                          now: u64, dim: i32, pos: Pos,
                          info: &FluidInfo, effects: &mut Vec<Effect>) {
        let next_level = if info.falling { 1 }
            else { info.level + fluid_decay(info.kind, dim) };
        if next_level > 7 { return; }
        let dirs = slope_dirs(world, dim, pos, info);
        for d in dirs {
            let np = add(pos, d);
            let nv_block = world.block(dim, np);
            if !can_flow_into(world, dim, np, &nv_block, info) {
                continue;
            }
            if let Some(nf) = fluid_info(&nv_block) {
                if nf.kind != info.kind {
                    // Side contact converts the LAVA cell:
                    // source lava -> obsidian, flowing lava ->
                    // cobblestone, whichever side the water is
                    // on. (Basalt is soul-soil + blue-ice, in
                    // fluid_interaction, not a water product.)
                    let lava_source = if info.kind == FluidKind::Lava {
                        info.is_source()
                    } else {
                        nf.is_source()
                    };
                    let solid = if lava_source {
                        "minecraft:obsidian"
                    } else {
                        "minecraft:cobblestone"
                    };
                    let target = if info.kind == FluidKind::Lava {
                        pos
                    } else {
                        np
                    };
                    world.set_block(dim, target, &BlockView::new(solid));
                    effects.push(Effect::Sound {
                        dim, pos: target, name: "random.fizz",
                    });
                    self.on_block_changed(dim, target);
                    continue;
                }
                if nf.is_source() || nf.level <= next_level {
                    continue;
                }
            }
            if is_water_breakable(nv_block.short()) {
                for (item, count) in pop_drops(&nv_block) {
                    effects.push(Effect::Drop {
                        dim, pos: np, item, count });
                }
            }
            let nv = fluid_view(info.kind, next_level, false);
            world.set_block(dim, np, &nv);
            self.schedule(now, dim, np, fluid_delay(&nv, dim),
                          TickKind::Fluid, 0);
            self.on_block_changed(dim, np);
        }
    }

    /// Convert a water-source column over magma/soul sand into a
    /// bubble column (drag_down state), and revert bubble columns
    /// whose base block is gone back to water sources.
    pub fn update_bubble_column(&mut self, world: &mut dyn BlockWorld,
                                dim: i32, pos: Pos) {
        let view = world.block(dim, pos);
        let mut base = if matches!(view.short(), "magma" | "soul_sand") {
            add(pos, (0, 1, 0))
        } else {
            pos
        };
        // Find the bottom of the contiguous water/bubble
        // column, keeping the floor view the descent
        // already read and whether it proved `base` is a
        // column cell. The old form re-read both cells
        // (two allocating `world.block` clones) on every
        // call -- and this runs on every neighbour update
        // of water/bubble/magma/soul_sand. Only a descent
        // that never moved still needs the base check
        // (magma/soul_sand caller with air above), and
        // only a descent that exhausts the 256 cap
        // without meeting a floor re-reads below `base`
        // for the drag, exactly as before.
        let mut base_is_column = false;
        let mut floor: Option<BlockView> = None;
        for _ in 0..256 {
            let below = add(base, (0, -1, 0));
            let below_view = world.block(dim, below);
            if matches!(below_view.short(),
                        "water" | "bubble_column") {
                base = below;
                base_is_column = true;
            } else {
                floor = Some(below_view);
                break;
            }
        }
        if !base_is_column
            && !matches!(world.block(dim, base).short(),
                         "water" | "bubble_column") {
            return;
        }
        let drag = match &floor {
            Some(floor) => bubble_column_drag(floor.short()),
            None => bubble_column_drag(
                world.block(dim, add(base, (0, -1, 0)))
                    .short()),
        };
        let mut cur = base;
        for _ in 0..256 {
            let v = world.block(dim, cur);
            if !matches!(v.short(), "water" | "bubble_column") {
                break;
            }
            match drag {
                Some(down) => {
                    if v.short() != "bubble_column"
                        || v.boolean("drag_down", false) != down {
                        world.set_block(dim, cur,
                            &BlockView::new("minecraft:bubble_column")
                                .with_int("drag_down", down as i64));
                    }
                }
                None => {
                    if v.short() == "bubble_column" {
                        world.set_block(dim, cur,
                            &fluid_view(FluidKind::Water, 0, false));
                    }
                }
            }
            cur = add(cur, (0, 1, 0));
        }
    }

}

/// `FlowingFluid.getNewLiquid`: the state a non-source cell at
/// `pos` should have given its neighbours, or `None` for empty.
/// Two+ adjacent water sources over a solid or water-source
/// floor make a source (infinite water; lava source conversion
/// is off by default in vanilla, so lava never does); same-kind
/// fluid above makes it falling; otherwise amount is the
/// highest velorstal neighbour amount minus dropOff.
fn new_liquid(world: &dyn BlockWorld, dim: i32, pos: Pos,
              info: &FluidInfo) -> Option<FluidInfo> {
    let mut highest = 0;
    let mut sources = 0;
    for d in DIRS4 {
        if let Some(f) = fluid_info(&world.block(dim, add(pos, d))) {
            if f.kind == info.kind {
                if f.is_source() { sources += 1; }
                highest = highest.max(fluid_amount(&f));
            }
        }
    }
    if info.kind == FluidKind::Water && sources >= 2 {
        let below_pos = add(pos, (0, -1, 0));
        let below = world.block(dim, below_pos);
        if world.is_solid(dim, below_pos)
            || fluid_info(&below)
                .map(|f| f.is_source()
                    && f.kind == FluidKind::Water)
                .unwrap_or(false) {
            return Some(FluidInfo {
                kind: info.kind, level: 0, falling: false,
            });
        }
    }
    if let Some(above) = fluid_info(
        &world.block(dim, add(pos, (0, 1, 0)))) {
        if above.kind == info.kind {
            return Some(FluidInfo {
                kind: info.kind, level: 1, falling: true,
            });
        }
    }
    let amount = highest - fluid_decay(info.kind, dim);
    if amount <= 0 {
        None
    } else {
        Some(FluidInfo {
            kind: info.kind, level: 8 - amount, falling: false,
        })
    }
}

/// Blocks that can be waterlogged in vanilla. This engine's
/// single-block cell cannot hold a second fluid layer, so fluid
/// must not replace/destroy them; the coordinator needs a
/// waterlogged state / second layer to let water share the cell
/// (documented integrator hook in PARALLEL_NOTES 072-systems).
pub fn is_waterloggable(short: &str) -> bool {
    short.ends_with("_door") || short.ends_with("_trapdoor")
        || short == "trapdoor" || short.ends_with("_fence")
        || short.ends_with("_fence_gate") || short == "fence_gate"
        || short.ends_with("_stairs") || short.ends_with("_slab")
        || short.ends_with("_wall") || short.ends_with("_sign")
        || short.ends_with("_banner") || short.ends_with("_pane")
        || matches!(short, "ladder" | "lantern" | "soul_lantern"
            | "chain" | "iron_bars" | "glass_pane" | "campfire"
            | "soul_campfire" | "sea_pickle" | "conduit"
            | "scaffolding" | "coral_fan" | "dead_coral_fan"
            | "small_amethyst_bud" | "medium_amethyst_bud"
            | "large_amethyst_bud" | "amethyst_cluster"
            // Registry solid=0 waterloggables fluid used to
            // replace outright (see header audit): propagule,
            // small dripleaf, multiface growths.
            | "mangrove_propagule" | "small_dripleaf_block"
            | "sculk_vein" | "resin_clump" | "pale_hanging_moss"
            | "glow_lichen")
        || short.contains("coral_fan")
        // Coral plants (brain/bubble/fire/horn/tube, dead
        // included); `*_coral_block` is a full cube and
        // does not end in `_coral`.
        || short.ends_with("_coral")
}
/// Blocks flowing fluid washes away (dropping their item).
pub fn is_water_breakable(short: &str) -> bool {
    matches!(short, "redstone_wire" | "torch" | "soul_torch"
        | "redstone_torch" | "unlit_redstone_torch" | "lever"
        | "tripwire" | "trip_wire" | "tripwire_hook" | "wheat"
        | "carrots" | "potatoes" | "beetroots" | "beetroot"
        | "melon_stem" | "pumpkin_stem"
        | "attached_melon_stem" | "attached_pumpkin_stem"
        | "nether_wart" | "cocoa"
        | "sugar_cane" | "reeds"
        | "bamboo" | "sweet_berry_bush" | "flower_pot" | "snow_layer"
        | "carpet" | "daylight_detector"
        | "daylight_detector_inverted"
        // Named flowers/mushrooms/fungi with no `_flower`
        // suffix to catch them (registry solid=0; fluid
        // overwrote them with no drop -- header audit).
        | "allium" | "azure_bluet" | "blue_orchid" | "cornflower"
        | "dandelion" | "lilac" | "lily_of_the_valley"
        | "oxeye_daisy" | "peony" | "pink_petals" | "poppy"
        | "rose_bush" | "sunflower" | "torchflower" | "wither_rose"
        | "closed_eyeblossom" | "open_eyeblossom"
        | "brown_mushroom" | "red_mushroom"
        | "crimson_fungus" | "warped_fungus"
        | "pitcher_plant" | "spore_blossom"
        | "twisting_vines" | "weeping_vines"
        | "cave_vines" | "cave_vines_body_with_berries"
        | "cave_vines_head_with_berries")
        || is_rail(short)
        || short.ends_with("_button")
        || short.ends_with("_pressure_plate")
        || short.ends_with("_carpet")
        || short.ends_with("_sapling")
        || short.ends_with("_flower")
        || short.ends_with("_tulip")
}
fn can_flow_into(world: &dyn BlockWorld, dim: i32, pos: Pos,
                 view: &BlockView, info: &FluidInfo) -> bool {
    if view.is_air() { return true; }
    // Waterloggable first: glow_lichen is also replaceable,
    // and vanilla waterlogs it instead of washing it away.
    if is_waterloggable(view.short()) { return false; }
    if is_replaceable(view.short()) { return true; }
    if is_water_breakable(view.short()) { return true; }
    match fluid_info(view) {
        Some(f) => f.kind != info.kind
            || (!f.is_source() && f.level > 1),
        None => !world.is_solid(dim, pos)
            && !matches!(view.short(), "ladder" | "sugar_cane"
                | "reeds" | "nether_portal" | "portal"
                | "end_portal" | "end_gateway"
                | "bubble_column"),
    }
}
/// Bubble-column drag for the block under a water column:
/// magma pulls down, soul sand pushes up.
pub fn bubble_column_drag(below_short: &str) -> Option<bool> {
    match below_short {
        "magma" => Some(true),
        "soul_sand" => Some(false),
        _ => None,
    }
}

/// `LiquidBlock.shouldSpreadLiquid` for a lava cell: water
/// beside or above it converts it (source -> obsidian, flowing
/// -> cobblestone); lava over soul soil beside blue ice makes
/// basalt. Water *below* lava does not convert the lava -- the
/// lava flows down onto it and makes stone there instead.
/// Neighbour order is vanilla POSSIBLE_FLOW_DIRECTIONS seen
/// from the lava cell: up, north, south, west, east.
fn fluid_interaction(world: &dyn BlockWorld, dim: i32, pos: Pos,
                     info: &FluidInfo) -> Option<&'static str> {
    if info.kind != FluidKind::Lava { return None; }
    let over_soul_soil = world.block(dim, add(pos, (0, -1, 0)))
        .short() == "soul_soil";
    for d in [(0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0),
              (1, 0, 0)] {
        let n = world.block(dim, add(pos, d));
        if fluid_info(&n)
            .map(|f| f.kind == FluidKind::Water).unwrap_or(false) {
            return Some(if info.is_source() {
                "minecraft:obsidian"
            } else {
                "minecraft:cobblestone"
            });
        }
        if over_soul_soil && n.short() == "blue_ice" {
            return Some("minecraft:basalt");
        }
    }
    None
}

/// Directions to spread: those leading to a drop within the
/// fluid's slope-find distance if any (vanilla slope search:
/// water 4, overworld lava 2, nether lava 4), else every open
/// side. The search only walks through cells the fluid could
/// actually flow into, not through doors/solids.
fn slope_dirs(world: &dyn BlockWorld, dim: i32, pos: Pos,
              info: &FluidInfo) -> Vec<Pos> {
    let limit = fluid_slope_distance(info.kind, dim);
    let mut open: Vec<Pos> = Vec::new();
    let mut best: Vec<Pos> = Vec::new();
    let mut best_dist = i32::MAX;
    for d in DIRS4 {
        let np = add(pos, d);
        let nv = world.block(dim, np);
        if !can_flow_into(world, dim, np, &nv, info)
            && fluid_info(&nv).map(|f| f.kind != info.kind)
                .unwrap_or(true) {
            continue;
        }
        open.push(d);
        // Walk up to `limit` cells looking for a hole below.
        let mut cur = np;
        for dist in 1..=limit {
            let below_pos = add(cur, (0, -1, 0));
            let below = world.block(dim, below_pos);
            if can_flow_into(world, dim, below_pos, &below, info)
                && fluid_info(&below)
                    .map(|f| f.kind == info.kind).unwrap_or(true) {
                if dist < best_dist {
                    best_dist = dist;
                    best = vec![d];
                } else if dist == best_dist {
                    best.push(d);
                }
                break;
            }
            let next = add(cur, d);
            let nvb = world.block(dim, next);
            // Intermediate cells must be flowable (or same-kind
            // fluid); a solid or waterloggable block ends the
            // search in this direction.
            if !can_flow_into(world, dim, next, &nvb, info)
                && fluid_info(&nvb)
                    .map(|f| f.kind != info.kind).unwrap_or(true) {
                break;
            }
            cur = next;
        }
    }
    if best.is_empty() { open } else { best }
}

// ---------------------------------------------------------------------------
// Fire (Velors level fire tests shape; Bedrock flammability values)
// ---------------------------------------------------------------------------

/// Wood species prefix (registry `_planks` families, crimson/
/// warped excluded by the guard in [`flammability`]), plus the
/// legacy `wooden_`/`darkoak_` spellings this file accepts.
/// `petrified_oak_*` deliberately does not match.
fn is_wood_species(short: &str) -> bool {
    let s = short.strip_prefix("stripped_").unwrap_or(short);
    [
        "acacia_", "bamboo_", "birch_", "cherry_", "dark_oak_",
        "darkoak_", "jungle_", "mangrove_", "oak_", "pale_oak_",
        "spruce_", "wooden_",
    ]
    .iter()
    .any(|p| s.starts_with(p))
}

/// (encouragement, flammability) — vanilla table subset. 0/0 = inert.
pub fn flammability(short: &str) -> (i32, i32) {
    // Nether wood never burns: the generic wood-suffix
    // arms below would claim every crimson/warped
    // planks/stairs/slab/fence/door/trapdoor/button/
    // pressure-plate/sign/stem/hyphae (same guard as
    // crafting.rs `fuel_ticks`, plus stripped stems).
    if short.starts_with("crimson_")
        || short.starts_with("warped_")
        || short.starts_with("stripped_crimson_")
        || short.starts_with("stripped_warped_")
    {
        return (0, 0);
    }
    match short {
        "tnt" => (15, 100),
        "oak_leaves" | "spruce_leaves" | "birch_leaves"
        | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves"
        | "mangrove_leaves" | "cherry_leaves" | "pale_oak_leaves"
        | "azalea_leaves" | "azalea_leaves_flowered" => (30, 60),
        "bookshelf" => (30, 20),
        "hay_block" => (60, 20),
        "target" => (15, 20),
        "dried_kelp_block" => (30, 60),
        "bamboo_block" | "stripped_bamboo_block" => (5, 20),
        "bee_nest" | "beehive" => (30, 20),
        "cobweb" | "web" => (15, 100),
        "vine" | "glow_lichen" => (15, 100),
        "scaffolding" => (30, 60),
        "ladder" => (15, 20),
        "grass" | "short_grass" | "tall_grass" | "fern"
        | "large_fern" | "dead_bush" | "deadbush" => (60, 100),
        "wheat" | "carrots" | "potatoes" | "beetroots" | "beetroot"
            => (60, 100),
        "sugar_cane" | "reeds" | "bamboo" | "cactus" => (60, 100),
        "carpet" => (60, 20),
        "wool" => (30, 60),
        "coal_block" => (5, 5),
        "crafting_table" | "cartography_table" | "fletching_table"
        | "smithing_table" | "loom" | "barrel" | "chest"
        | "trapped_chest" | "lectern" | "jukebox" | "noteblock"
        | "note_block" | "composter" | "chiseled_bookshelf"
        | "daylight_detector" | "daylight_detector_inverted"
        | "bamboo_mosaic" | "bamboo_mosaic_stairs"
        | "bamboo_mosaic_slab"
        // Bare canonical names the `_suffix` arms miss:
        // `bed` is the one Bedrock bed (colour = state),
        // `fence_gate`/`trapdoor` are the oak forms.
        | "bed" | "fence_gate" | "trapdoor" => (5, 20),
        "slime_block" | "slime" | "honey_block" => (30, 60),
        "soul_sand" | "soul_soil" | "netherrack" | "magma" => (0, 0),
        // Coloured carpet/wool are the registry forms; the
        // generic carpet/wool rows above are Java spellings.
        // Moss carpets are not wool carpets (fire-inert).
        _ if short.ends_with("_carpet")
            && !short.contains("moss") => (60, 20),
        _ if short.ends_with("_wool") => (30, 60),
        _ if is_leaves(short) => (30, 60),
        // Wood-shape suffixes burn only for a wood species
        // (registry `_planks` families + legacy `wooden_`/
        // `darkoak_` spellings). The bare suffix test also
        // claimed every stone/metal shape in the registry
        // (stone/copper stairs+slabs, iron/copper doors+
        // trapdoors, stone/polished-blackstone buttons,
        // stone/weighted pressure plates, nether-brick
        // fence, petrified-oak slabs) at the wood rate, and
        // moss carpets via the `_carpet` suffix below the
        // moss-excluding carpet arm above. Legacy bare
        // sign/banner and coloured `*_bed` spellings keep
        // their old rate; crop/mushroom stems, chorus
        // flower and resin brick keep theirs too -- no
        // flammability table on disk proves them either
        // way, so they stay owed, not guessed.
        _ if (short.ends_with("_log") || short.ends_with("_wood")
            || short.ends_with("_stem") || short.ends_with("_hyphae")
            || short.ends_with("_planks") || short.ends_with("_stairs")
            || short.ends_with("_slab") || short.ends_with("_fence")
            || short.ends_with("_fence_gate") || short.ends_with("_door")
            || short.ends_with("_trapdoor")
            || short.ends_with("_pressure_plate")
            || short.ends_with("_button") || short.ends_with("_sign")
            || short.ends_with("_banner") || short.ends_with("_bed")
            || short.ends_with("_sapling") || short.ends_with("_flower"))
            && (is_wood_species(short)
                || matches!(short, "standing_sign" | "wall_sign"
                    | "standing_banner" | "wall_banner"
                    | "melon_stem" | "pumpkin_stem"
                    | "mushroom_stem" | "chorus_flower")
                || short.ends_with("_bed")
                || short.starts_with("resin_brick_")) => {
            (5, 20)
        }
        _ => (0, 0),
    }
}

pub fn is_flammable(short: &str) -> bool {
    flammability(short).1 > 0
}

/// Blocks fire burns forever on (infiniburn).
pub fn is_infiniburn(short: &str, dim: i32) -> bool {
    matches!(short, "netherrack" | "soul_soil" | "soul_sand" | "magma")
        || (dim == 2 && short == "bedrock")
}

impl BlockTickEngine {
    /// Velors `fire_tick` (level/tick.rs:741) adapted to Bedrock:
    /// delay 30+rand(10); rain-out 0.2+age*0.03 when rain is at or
    /// beside the cell; age += rand(3)/2 capped 15; invalid location
    /// dies unless sturdy below and age<=3; age 15 has 1/4 burnout
    /// when the block below cannot burn; checkBurnOut per direction
    /// (sides 300, up/down 250) vs burn odds, replacing with fire
    /// when rand(age+10)<5 and not raining there, else removing
    /// (TNT primes either way); spread over x/z -1..=1, y -1..=4
    /// with rate 100+(y-1)*100 and odds
    /// (ignite+40+difficulty*7)/(age+30), difficulty fixed at
    /// normal=2 until TickCtx carries it (coordinator hook).
    fn fire_tick(&mut self, world: &mut dyn BlockWorld, now: u64,
                 ctx: &TickCtx, dim: i32, pos: Pos,
                 effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        if !matches!(view.short(), "fire" | "soul_fire") { return; }
        if !self.config.do_fire_tick { return; }
        let delay = 30 + self.rng.below(10) as u64;
        self.schedule(now, dim, pos, delay, TickKind::Fire, 0);
        let age = view.int("age", 0) as i32;
        let below = world.block(dim, add(pos, (0, -1, 0)));
        let infiniburn = is_infiniburn(below.short(), dim);
        let near_rain = ctx.raining && (world.sky_visible(dim, pos)
            || DIRS4.iter().any(|d| {
                world.sky_visible(dim, add(pos, *d))
            }));
        if !infiniburn && near_rain
            && self.rng.chance(0.2 + age as f64 * 0.03) {
            world.set_block(dim, pos, &BlockView::air());
            self.on_block_changed(dim, pos);
            return;
        }
        let new_age = 15.min(age + self.rng.below(3) / 2);
        if new_age != age {
            world.set_block(dim, pos,
                &view.clone().with_int("age", new_age as i64));
        }
        // Neighbour views shared by the valid-location
        // scan and checkBurnOut below, in checkBurnOut's
        // (direction, chance) Velors order/values. The
        // two passes used to block-read the same six
        // cells twice -- the cell below up to three
        // times, counting the infiniburn read above --
        // each an allocating owned `BlockView` clone.
        // The cache fills lazily, so the valid scan still
        // short-circuits on the first flammable neighbour
        // (an `any` verdict, so scan order cannot change
        // the outcome, and neither pass draws RNG while
        // reading), checkBurnOut reads only the cells the
        // scan never reached, and the seeded below cell
        // is never re-read. A cached view goes stale only
        // when checkBurnOut itself writes that cell, and
        // each index is consumed once there; the spread
        // pass below re-reads the world as before.
        const BURNOUT: [(Pos, i32); 6] =
            [((1, 0, 0), 300), ((-1, 0, 0), 300),
             ((0, -1, 0), 250), ((0, 1, 0), 250),
             ((0, 0, -1), 300), ((0, 0, 1), 300)];
        let mut neighbours: [Option<BlockView>; 6] =
            std::array::from_fn(|_| None);
        neighbours[2] = Some(below);
        // Valid location: a flammable neighbour or sturdy floor.
        let mut valid = infiniburn;
        if !valid {
            for i in 0..6 {
                if neighbours[i].is_none() {
                    neighbours[i] = Some(world.block(
                        dim, add(pos, BURNOUT[i].0)));
                }
                if is_flammable(
                    neighbours[i].as_ref().unwrap().short()) {
                    valid = true;
                    break;
                }
            }
        }
        if !infiniburn && !valid {
            if !world.is_solid(dim, add(pos, (0, -1, 0))) || age > 3 {
                world.set_block(dim, pos, &BlockView::air());
                self.on_block_changed(dim, pos);
            }
            return;
        }
        if !infiniburn && age == 15 && self.rng.below(4) == 0
            && !is_flammable(
                neighbours[2].as_ref().unwrap().short()) {
            world.set_block(dim, pos, &BlockView::air());
            self.on_block_changed(dim, pos);
            return;
        }
        // checkBurnOut, reusing the cached neighbour views.
        for (i, (d, chance)) in BURNOUT.into_iter().enumerate() {
            let n = add(pos, d);
            if neighbours[i].is_none() {
                neighbours[i] = Some(world.block(dim, n));
            }
            let nv = neighbours[i].as_ref().unwrap();
            let (_, burn) = flammability(nv.short());
            let was_tnt = nv.short() == "tnt";
            if burn == 0 || self.rng.below(chance) >= burn { continue; }
            if self.rng.below(age + 10) < 5 && !near_rain {
                let spread_age = 15.min(age + self.rng.below(5) / 4);
                self.ignite(world, now, dim, n, spread_age);
            } else {
                world.set_block(dim, n, &BlockView::air());
                self.on_block_changed(dim, n);
            }
            if was_tnt {
                effects.push(Effect::PrimeTnt { dim, pos: n });
            }
        }
        // Spread.
        for dx in -1i32..=1 {
            for dz in -1i32..=1 {
                for dy in -1i32..=4 {
                    if dx == 0 && dy == 0 && dz == 0 { continue; }
                    let mut rate = 100;
                    if dy > 1 { rate += (dy - 1) * 100; }
                    let np = (pos.0 + dx, pos.1 + dy, pos.2 + dz);
                    if !world.block(dim, np).is_air() { continue; }
                    let ignite = DIRS6.iter().map(|d| {
                        flammability(world.block(dim, add(np, *d))
                            .short()).0
                    }).max().unwrap_or(0);
                    if ignite == 0 { continue; }
                    let odds = (ignite + 40 + 2 * 7) / (age + 30);
                    if odds > 0 && self.rng.below(rate) <= odds
                        && !near_rain {
                        let spread_age =
                            15.min(age + self.rng.below(5) / 4);
                        self.ignite(world, now, dim, np, spread_age);
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Random tick: growth, decay, melting, hydration (Velors growth.rs shape)
// ---------------------------------------------------------------------------

/// Max `growth`/`age` state per crop (Bedrock state ranges); the table
/// is owned by `velors_world::level::bonemeal`.
pub fn crop_max_growth(short: &str) -> Option<i32> {
    velors_world::level::bedrock_crop_max_growth(short)
}

/// Parse one bamboo cell's exact Bedrock states into a
/// live48 stalk segment; `None` (a missing, mistyped or
/// out-of-range state) is fail-closed for every caller,
/// never a defaulted segment.
fn bamboo_segment_of(
    view: &BlockView,
) -> Option<crate::live48::bamboo::BambooStalkSegment> {
    use crate::registry::StateValue;
    let states: Vec<(String, StateValue)> = view
        .states
        .iter()
        .map(|(key, value)| {
            (key.clone(), match value {
                StateVal::Int(i) => StateValue::Int(*i),
                StateVal::Str(v) =>
                    StateValue::Str(v.clone()),
                // Registry booleans are Int(0/1) here
                // (age_bit); a Bool leaf/thickness stays
                // mistyped and fails parsing.
                StateVal::Bool(b) =>
                    StateValue::Int(*b as i64),
            })
        })
        .collect();
    crate::live48::bamboo::BambooStalkSegment::
        from_bedrock_states(&states)
}

/// One live48 bamboo write as a Bedrock `BlockView`: the
/// single `BambooCell` -> engine-view conversion, shared
/// by the stalk random tick, the sapling neighbour-update
/// conversion and stalk bone meal.
fn bamboo_cell_view(
    cell: crate::live48::bamboo::BambooCell,
) -> BlockView {
    use crate::registry::StateValue;
    BlockView {
        name: cell.name.to_string(),
        states: cell
            .bedrock_states
            .into_iter()
            .map(|(key, value)| {
                (key, match value {
                    StateValue::Int(i) => StateVal::Int(i),
                    StateValue::Str(v) => StateVal::Str(v),
                })
            })
            .collect(),
    }
}

impl BlockTickEngine {
    /// One random-tick sample. Public so the coordinator/tests can
    /// drive specific cells; `tick` samples loaded sections.
    pub fn random_tick(&mut self, world: &mut dyn BlockWorld, now: u64,
                       ctx: &TickCtx, dim: i32, pos: Pos,
                       effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        // Borrowed, not owned: `view` outlives this call, so
        // the short name needs no heap copy per random-tick
        // sample (one per loaded section per tick speed).
        let s = view.short();
        // Crops.
        if let Some(max) = crop_max_growth(s) {
            self.crop_grow(world, dim, pos, &view, max, effects);
            return;
        }
        match s {
            "farmland" => self.farmland_tick(world, ctx, dim, pos, &view),
            "bamboo_sapling" => {
                // Velors BambooSapling: 1/3, air+light>=9 above,
                // grows a bamboo segment above (sapling stays as
                // the base segment's neighbour in vanilla shape:
                // Velors writes bamboo at above only).
                let above = add(pos, (0, 1, 0));
                if self.rng.below(3) == 0
                    && world.block(dim, above).is_air()
                    && world.light(dim, above) >= 9 {
                    world.set_block(dim, above,
                        &BlockView::new("minecraft:bamboo")
                            .with_str("bamboo_leaf_size",
                                      "small_leaves"));
                    self.on_block_changed(dim, above);
                }
            }
            _ if s.ends_with("_sapling")
                || s == "mangrove_propagule" => {
                // Velors Sapling: light>=9 above + 1/7 advance.
                // Propagule: hanging cycles age to 4; planted
                // (not hanging) advances like a sapling at 1/7.
                if s == "mangrove_propagule"
                    && view.boolean("hanging", false) {
                    let stage = view.int("propagule_stage", 0);
                    if stage < 4 {
                        world.set_block(dim, pos, &view.clone()
                            .with_int("propagule_stage", stage + 1));
                    }
                } else if world.light(dim, add(pos, (0, 1, 0))) >= 9
                    && self.rng.below(7) == 0 {
                    if view.boolean("age_bit", false)
                        || s == "mangrove_propagule" {
                        effects.push(Effect::GrowTree {
                            dim, pos, sapling: view.name.clone(),
                        });
                    } else {
                        world.set_block(dim, pos, &view.clone()
                            .with_int("age_bit", 1));
                    }
                }
            }
            _ if is_leaves(s) => {
                if !view.boolean("persistent_bit", false) {
                    self.leaf_decay_check(world, dim, pos, effects);
                }
            }
            "ice" => {
                // Velors Class::Ice: BLOCK light only
                // (daylight does not melt ice), threshold
                // 11 - dampening (this file's opacity: 3).
                if world.block_light(dim, pos)
                    > 11 - light_opacity(&view)
                {
                    if dim == 1 {
                        // Water evaporates in the nether:
                        // melt leaves air, no fluid tick.
                        world.set_block(dim, pos,
                                        &BlockView::air());
                    } else {
                        world.set_block(dim, pos,
                            &fluid_view(FluidKind::Water, 0, false));
                        self.schedule(now, dim, pos, 5,
                                      TickKind::Fluid, 0);
                    }
                    self.on_block_changed(dim, pos);
                }
            }
            "frosted_ice" => {
                // Not a random-ticking block in vanilla:
                // a sample of pre-existing ice (chunk load,
                // no placement neighbour update) only
                // (re)arms the scheduled melt tick.
                let delay = 20 + self.rng.below(21) as u64;
                self.schedule(now, dim, pos, delay,
                              TickKind::FrostedIce, 0);
            }
            "snow_layer" => {
                // Velors Class::SnowLayer: block light
                // > 11 melts; daylight does not.
                if world.block_light(dim, pos) > 11 {
                    world.set_block(dim, pos, &BlockView::air());
                    self.on_block_changed(dim, pos);
                }
            }
            "water" => {
                // Freeze in cold biomes; snow settles on top.
                if world.is_cold(dim, pos)
                    && world.light(dim, add(pos, (0, 1, 0))) < 10
                    && world.block(dim, add(pos, (0, 1, 0))).is_air() {
                    world.set_block(dim, pos,
                        &BlockView::new("minecraft:ice"));
                    self.on_block_changed(dim, pos);
                }
            }
            "air" | "cave_air" => {
                if ctx.raining && world.is_cold(dim, pos)
                    && world.sky_visible(dim, pos) {
                    let below = add(pos, (0, -1, 0));
                    if world.is_solid(dim, below)
                        && world.light(dim, pos) < 10 {
                        world.set_block(dim, pos,
                            &BlockView::new("minecraft:snow_layer")
                                .with_int("height", 0));
                        self.on_block_changed(dim, pos);
                    }
                }
            }
            "grass_block" | "mycelium" => {
                // Spread to nearby dirt in light; die under cover.
                let above = add(pos, (0, 1, 0));
                if world.is_solid(dim, above)
                    && !matches!(world.block(dim, above).short(),
                                 "snow_layer")
                    && world.light(dim, above) < 4 {
                    world.set_block(dim, pos,
                        &BlockView::new("minecraft:dirt"));
                    self.on_block_changed(dim, pos);
                    return;
                }
                for _ in 0..4 {
                    let np = (pos.0 + self.rng.below(3) - 1,
                              pos.1 + self.rng.below(5) - 3,
                              pos.2 + self.rng.below(3) - 1);
                    if world.block(dim, np).short() == "dirt"
                        && world.light(dim, add(np, (0, 1, 0))) >= 9
                        && !world.is_solid(dim, add(np, (0, 1, 0))) {
                        world.set_block(dim, np, &BlockView::new(
                            &format!("minecraft:{}", s)));
                        self.on_block_changed(dim, np);
                    }
                }
            }
            "bamboo" => {
                self.bamboo_random_tick(world, dim, pos);
            }
            "cactus" | "sugar_cane" | "reeds" | "kelp" => {
                self.column_grow(world, dim, pos, &view, effects);
            }
            _ if s.contains("copper") && !s.starts_with("waxed_")
                && !s.contains("ore") && !s.contains("copper_block")
                || (s == "copper_block" || s.ends_with("_copper")
                    || s.contains("cut_copper")) => {
                self.copper_oxidize(world, dim, pos, &view);
            }
            _ if s.contains("coral") && !s.starts_with("dead_") => {
                let wet = DIRS6.iter().any(|d| {
                    let n = world.block(dim, add(pos, *d));
                    matches!(n.short(), "water" | "flowing_water")
                        || n.boolean("waterlogged_bit", false)
                });
                // Bedrock: coral blocks surrounded by
                // non-air blocks do not die.
                let surrounded = s.ends_with("coral_block")
                    && DIRS6.iter().all(|d| {
                        !world.block(dim, add(pos, *d)).is_air()
                    });
                if !wet && !surrounded && self.rng.chance(0.2) {
                    world.set_block(dim, pos, &BlockView::new(
                        &format!("minecraft:dead_{}", s)));
                    self.on_block_changed(dim, pos);
                }
            }
            "red_mushroom" | "brown_mushroom" => {
                // Velors Mushroom: 1/25, density cap (<=4 of
                // the same mushroom in 9x3x9), then a 4-step
                // random walk to a survivable empty cell.
                if self.rng.below(25) == 0 {
                    // Only the <= 4 verdict is used, so stop
                    // at the fifth match: a dense patch
                    // otherwise pays all 243 allocating
                    // `world.block` reads to learn nothing
                    // more. A sparse patch still scans the
                    // whole box, exactly as before.
                    let mut count = 0;
                    'density: for dx in -4..=4 {
                        for dy in -1..=1 {
                            for dz in -4..=4 {
                                if world.block(dim,
                                    (pos.0 + dx, pos.1 + dy,
                                     pos.2 + dz)).short() == s {
                                    count += 1;
                                    if count > 4 {
                                        break 'density;
                                    }
                                }
                            }
                        }
                    }
                    if count <= 4 {
                        let mut cur = pos;
                        for _ in 0..4 {
                            let np = (cur.0 + self.rng.below(3) - 1,
                                      cur.1 + self.rng.below(3) - 1,
                                      cur.2 + self.rng.below(3) - 1);
                            if world.block(dim, np).is_air()
                                && can_survive(world, dim, np,
                                               &view) {
                                cur = np;
                            }
                        }
                        if cur != pos
                            && world.block(dim, cur).is_air() {
                            world.set_block(dim, cur, &view.clone());
                            self.on_block_changed(dim, cur);
                        }
                    }
                }
            }
            "chorus_flower" => {
                let age = view.int("age", 0) as i32;
                let above = add(pos, (0, 1, 0));
                if age < 5 && world.block(dim, above).is_air()
                    && self.rng.chance(0.2) {
                    world.set_block(dim, pos, &BlockView::new(
                        "minecraft:chorus_plant"));
                    world.set_block(dim, above, &view.clone()
                        .with_int("age", (age + 1) as i64));
                    self.on_block_changed(dim, pos);
                }
            }
            "turtle_egg" => {
                // Vanilla: only on sand; random tick cracks
                // with 1/500 chance, guaranteed in the
                // short pre-dawn window.
                let below = world.block(dim, add(pos, (0, -1, 0)));
                let on_sand = matches!(
                    below.short(),
                    "sand" | "red_sand" | "suspicious_sand");
                let tod = ctx.time_of_day.rem_euclid(24000);
                let pre_dawn = (21062..=21904).contains(&tod);
                if on_sand
                    && (pre_dawn || self.rng.below(500) == 0)
                {
                    let next = match view.string("cracked_state") {
                        Some("no_cracks") | None => Some("cracked"),
                        Some("cracked") => Some("max_cracked"),
                        _ => None,
                    };
                    match next {
                        Some(stage) => {
                            world.set_block(dim, pos, &view.clone()
                                .with_str("cracked_state", stage));
                        }
                        None => {
                            world.set_block(dim, pos, &BlockView::air());
                            effects.push(Effect::Custom {
                                dim, pos, payload: 0,
                            });
                            self.on_block_changed(dim, pos);
                        }
                    }
                }
            }
            "lit_redstone_ore" | "lit_deepslate_redstone_ore" => {
                // Velors RedStoneOre random tick: lit -> unlit.
                let unlit = s.trim_start_matches("lit_");
                world.set_block(dim, pos, &BlockView::new(
                    &format!("minecraft:{unlit}")));
                self.on_block_changed(dim, pos);
            }
            "nether_portal" | "portal" => {
                // Velors NetherPortal: overworld only, roll
                // rand(2000) < difficulty (normal=2 here, as
                // fire spread); coordinator spawns the piglin
                // (bridge Custom 2004 = portal_spawn).
                if dim == 0 && self.rng.below(2000) < 2 {
                    effects.push(Effect::Custom {
                        dim, pos, payload: 2004,
                    });
                }
            }
            "lava" | "flowing_lava" => {
                // Velors: lava fluid random-ticks (ignition).
                self.lava_random_tick(world, now, dim, pos, effects);
            }
            "crimson_nylium" | "warped_nylium" => {
                // Velors Class::Nylium: covered nylium -> netherrack.
                let above = add(pos, (0, 1, 0));
                let above_view = world.block(dim, above);
                let above_short = above_view.short();
                if world.is_solid(dim, above)
                    && !matches!(above_short,
                                 "snow_layer" | "carpet")
                    && !above_short.ends_with("_carpet") {
                    world.set_block(dim, pos,
                        &BlockView::new("minecraft:netherrack"));
                    self.on_block_changed(dim, pos);
                }
            }
            "budding_amethyst" => {
                self.amethyst_tick(world, dim, pos);
            }
            "vine" => self.vine_tick(world, dim, pos, &view),
            "cave_vines" | "cave_vines_body_with_berries"
            | "cave_vines_head_with_berries" => {
                self.cave_vine_tick(world, dim, pos, &view);
            }
            "twisting_vines" | "weeping_vines" => {
                self.column_vine_tick(world, dim, pos, &view);
            }
            "pointed_dripstone" => {
                self.speleothem_level_tick(world, now, dim, pos);
            }
            "open_eyeblossom" | "closed_eyeblossom"
            | "potted_open_eyeblossom"
            | "potted_closed_eyeblossom" => {
                self.eyeblossom_tick(world, now, ctx, dim, pos,
                                     effects, true);
            }
            _ => {}
        }
    }

    /// Velors `crop_growth_speed`: base 1.0 + 3x3 farmland
    /// below (centre dry 1 / wet 3, neighbours quartered),
    /// halved when same crop in both axes or diagonally.
    fn crop_speed(&self, world: &dyn BlockWorld, dim: i32,
                  pos: Pos, s: &str) -> f64 {
        let mut points = 1.0f64;
        for dx in -1..=1 {
            for dz in -1..=1 {
                let f = world.block(dim,
                    (pos.0 + dx, pos.1 - 1, pos.2 + dz));
                if f.short() != "farmland" { continue; }
                let wet = f.int("moisturized_amount", 0) > 0;
                let v = if wet { 3.0 } else { 1.0 };
                points += if dx == 0 && dz == 0 { v }
                          else { v / 4.0 };
            }
        }
        let mut same_x = false;
        let mut same_z = false;
        let mut diagonal = false;
        // Stop once halving is decided (a diagonal match, or
        // same-crop in both axes): the remaining neighbour
        // reads cannot un-halve `points`, and each is an
        // allocating `world.block` clone on every crop
        // random tick. Undecided scans read all 8, as before.
        'neighbours: for dx in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dz == 0 { continue; }
                if world.block(dim, (pos.0 + dx, pos.1, pos.2 + dz))
                    .short() != s {
                    continue;
                }
                if dx != 0 && dz != 0 { diagonal = true; }
                else if dx != 0 { same_x = true; }
                else { same_z = true; }
                if diagonal || (same_x && same_z) {
                    break 'neighbours;
                }
            }
        }
        if diagonal || (same_x && same_z) { points /= 2.0; }
        points
    }

    fn crop_grow(&mut self, world: &mut dyn BlockWorld, dim: i32,
                 pos: Pos, view: &BlockView, max: i32,
                 effects: &mut Vec<Effect>) {
        let s = view.short();
        let growth = view.int("growth", 0) as i32;
        // Attached stem (canonical Bedrock form: same
        // melon_stem/pumpkin_stem name, facing_direction
        // 2..=5 toward its fruit) neither ages nor fruits
        // again, even after the fruit is removed.
        if (s == "melon_stem" || s == "pumpkin_stem")
            && (2..=5).contains(
                &view.int("facing_direction", 0)) {
            return;
        }
        // Torchflower at/past max age is the flower, not a
        // crop (Velors crop_state_for_age). Covers the
        // bonemeal path too: bonemeal_use can only write the
        // growth state, so a bonemeal-matured crop lands
        // here on its next random tick.
        if s == "torchflower_crop" && growth >= max {
            world.set_block(dim, pos,
                &BlockView::new("minecraft:torchflower"));
            self.on_block_changed(dim, pos);
            return;
        }
        // Pitcher (Velors pitcher_grow): the lower half
        // owns growth; an upper-half sample resolves to it
        // (never grows independently). Growth >= 3 is two
        // cells tall: write/repair the upper half in the
        // same growth, never overwriting a non-air cell.
        // Light gate is >= 8 at the lower half (not the
        // generic crop >= 9 above), roll is crop-speed.
        if s == "pitcher_crop" {
            let (lower_pos, lower) =
                if view.boolean("upper_block_bit", false) {
                    let below_pos = add(pos, (0, -1, 0));
                    let below = world.block(dim, below_pos);
                    if below.short() != "pitcher_crop"
                        || below.boolean("upper_block_bit", false)
                    {
                        return;
                    }
                    (below_pos, below)
                } else {
                    (pos, view.clone())
                };
            let age = lower.int("growth", 0) as i32;
            let upper_pos = add(lower_pos, (0, 1, 0));
            let write_upper = |world: &mut dyn BlockWorld,
                               age: i32| {
                let upper = world.block(dim, upper_pos);
                if upper.is_air()
                    || (upper.short() == "pitcher_crop"
                        && upper.boolean(
                            "upper_block_bit", false))
                {
                    world.set_block(dim, upper_pos,
                        &BlockView::new("minecraft:pitcher_crop")
                            .with_int("growth", age as i64)
                            .with_int("upper_block_bit", 1));
                    true
                } else {
                    false
                }
            };
            if age >= 3 {
                // Repair a missing/stale upper half (placed,
                // bonemeal-matured, or pre-fix single cell).
                if write_upper(world, age) {
                    self.on_block_changed(dim, upper_pos);
                }
            }
            if age >= max {
                return;
            }
            let speed = self.crop_speed(world, dim, lower_pos, s);
            if self.rng.below((25.0 / speed) as i32 + 1) != 0 {
                return;
            }
            // Velors can_grow, checked after the roll:
            // light >= 8 at the lower half, and the cell
            // above free (or already the upper half) when
            // this step makes the plant two cells tall.
            if world.light(dim, lower_pos) < 8 {
                return;
            }
            let new_age = age + 1;
            if new_age >= 3 {
                let upper = world.block(dim, upper_pos);
                if !upper.is_air()
                    && !(upper.short() == "pitcher_crop"
                        && upper.boolean(
                            "upper_block_bit", false))
                {
                    return;
                }
            }
            world.set_block(dim, lower_pos, &lower
                .with_int("growth", new_age as i64)
                .with_int("upper_block_bit", 0));
            self.on_block_changed(dim, lower_pos);
            if new_age >= 3 && write_upper(world, new_age) {
                self.on_block_changed(dim, upper_pos);
            }
            return;
        }
        if growth >= max {
            // Mature stem: Velors stem_grow under the same
            // crop-speed roll, ONE random direction, fruit on
            // support soil, stem attaches (canonical name
            // kept, facing_direction set toward the fruit).
            if s == "melon_stem" || s == "pumpkin_stem" {
                if world.light(dim, add(pos, (0, 1, 0))) < 9 {
                    return;
                }
                let speed = self.crop_speed(world, dim, pos, s);
                if self.rng.below((25.0 / speed) as i32 + 1) != 0 {
                    return;
                }
                let fruit = if s == "melon_stem" {
                        "minecraft:melon_block"
                    }
                    else { "minecraft:pumpkin" };
                let d = DIRS4[self.rng.below(4) as usize];
                let np = add(pos, d);
                if world.block(dim, np).is_air()
                    && matches!(world.block(dim,
                        add(np, (0, -1, 0))).short(),
                        "farmland" | "dirt" | "grass_block"
                        | "podzol" | "coarse_dirt" | "rooted_dirt"
                        | "dirt_with_roots"
                        | "moss_block" | "mud" | "pale_moss_block") {
                    world.set_block(dim, np, &BlockView::new(fruit));
                    // Bedrock facing_direction: 2=N 3=S 4=W 5=E.
                    // Attachment is this state on the canonical
                    // stem name, never the Java attached_*_stem
                    // name (absent from the registry).
                    let facing = match d {
                        (0, 0, -1) => 2, (0, 0, 1) => 3,
                        (-1, 0, 0) => 4, _ => 5,
                    };
                    world.set_block(dim, pos,
                        &view.clone().with_int(
                            "facing_direction", facing));
                    self.on_block_changed(dim, np);
                    self.on_block_changed(dim, pos);
                }
            }
            return;
        }
        // Velors per-class rates that bypass crop speed.
        match s {
            "cocoa" | "sweet_berry_bush" => {
                if self.rng.below(5) == 0
                    && (s == "cocoa" || world.light(
                        dim, add(pos, (0, 1, 0))) >= 9) {
                    world.set_block(dim, pos, &view.clone()
                        .with_int("growth", (growth + 1) as i64));
                }
                return;
            }
            "nether_wart" => {
                if self.rng.below(10) == 0 {
                    world.set_block(dim, pos, &view.clone()
                        .with_int("growth", (growth + 1) as i64));
                }
                return;
            }
            // Beetroot/torchflower: crop tick only 2/3 samples.
            "beetroots" | "beetroot" | "torchflower_crop"
                if self.rng.below(3) == 0 => return,
            _ => {}
        }
        // Light gate (nether wart / cocoa exempt).
        if !matches!(s, "nether_wart" | "cocoa")
            && world.light(dim, add(pos, (0, 1, 0))) < 9 {
            return;
        }
        let points = self.crop_speed(world, dim, pos, s);
        if self.rng.below((25.0 / points) as i32 + 1) == 0 {
            if s == "torchflower_crop" && growth + 1 >= max {
                // Reaching max age blooms (see top of fn).
                world.set_block(dim, pos,
                    &BlockView::new("minecraft:torchflower"));
                self.on_block_changed(dim, pos);
            } else {
                world.set_block(dim, pos, &view.clone()
                    .with_int("growth", (growth + 1) as i64));
            }
        }
        let _ = effects;
    }

    /// Velors `eyeblossom_tick` / `potted_eyeblossom_tick`
    /// (timeline.rs), harmonized: open at night
    /// ([`eyeblossom_open`]), transform + sound, and for
    /// the unpotted flower a cascade schedule of every
    /// same-state neighbour in the 7x5x7 box at
    /// `dist*5..=dist*10` ticks. Potted flowers transform
    /// alone, no cascade. `_long` (Velors's random-tick
    /// long sound) is not emitted: Bedrock `_long` ids
    /// are unverified, see header.
    fn eyeblossom_tick(&mut self, world: &mut dyn BlockWorld,
                       now: u64, ctx: &TickCtx, dim: i32,
                       pos: Pos, effects: &mut Vec<Effect>,
                       _long: bool) {
        let view = world.block(dim, pos);
        let (open, potted) = match view.short() {
            "open_eyeblossom" => (true, false),
            "closed_eyeblossom" => (false, false),
            "potted_open_eyeblossom" => (true, true),
            "potted_closed_eyeblossom" => (false, true),
            _ => return,
        };
        let want_open = eyeblossom_open(
            (ctx.time_of_day % 24000) as i32);
        if want_open == open { return; }
        let prefix = if potted { "potted_" } else { "" };
        let want = format!("minecraft:{prefix}{}_eyeblossom",
            if want_open { "open" } else { "closed" });
        world.set_block(dim, pos, &BlockView::new(&want));
        effects.push(Effect::Sound {
            dim, pos,
            name: if want_open {
                "block.eyeblossom.open"
            } else {
                "block.eyeblossom.close"
            },
        });
        self.on_block_changed(dim, pos);
        if potted { return; }
        // Cascade: neighbours still in the OLD state get a
        // scheduled tick; the transform cell itself is
        // skipped (Velors's delay-0 self-schedule would
        // re-read the new state and no-op).
        for dx in -3..=3 { for dy in -2..=2 { for dz in -3..=3 {
            if dx == 0 && dy == 0 && dz == 0 { continue; }
            let np = (pos.0 + dx, pos.1 + dy, pos.2 + dz);
            if world.block(dim, np).name != view.name {
                continue;
            }
            let dist = ((dx * dx + dy * dy + dz * dz) as f64)
                .sqrt();
            let lo = (dist * 5.0) as i32;
            let hi = (dist * 10.0) as i32;
            let delay = lo + self.rng.below(hi - lo + 1);
            self.schedule(now, dim, np, delay.max(1) as u64,
                          TickKind::Eyeblossom, 0);
        } } }
    }

    /// Velors `frosted_ice_tick` + `frosted_slightly_melt`
    /// (tick.rs), harmonized: melt a stage when the
    /// brightness gate passes, reschedule neighbours that
    /// did not melt, otherwise reschedule self 20..=40.
    fn frosted_ice_tick(&mut self, world: &mut dyn BlockWorld,
                        now: u64, dim: i32, pos: Pos,
                        _effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        if view.short() != "frosted_ice" { return; }
        let fewer_than = |world: &dyn BlockWorld, at: Pos,
                          limit: i32| {
            let mut count = 0;
            for d in DIRS6 {
                if world.block(dim, add(at, d)).short()
                    == "frosted_ice"
                {
                    count += 1;
                    if count >= limit { return false; }
                }
            }
            true
        };
        if self.rng.below(3) == 0 || fewer_than(world, pos, 4) {
            // End reads block light; elsewhere raw
            // brightness (combined light here).
            let brightness = if dim == 2 {
                world.block_light(dim, pos)
            } else {
                world.light(dim, pos)
            };
            let age = view.int("age", 0) as i32;
            if brightness > 11 - age - light_opacity(&view)
                && self.frosted_slightly_melt(world, dim, pos,
                                              &view)
            {
                for d in DIRS6 {
                    let np = add(pos, d);
                    let nv = world.block(dim, np);
                    if nv.short() == "frosted_ice"
                        && !self.frosted_slightly_melt(
                            world, dim, np, &nv)
                    {
                        let delay = 20
                            + self.rng.below(21) as u64;
                        self.schedule(now, dim, np, delay,
                                      TickKind::FrostedIce, 0);
                    }
                }
                return;
            }
        }
        let delay = 20 + self.rng.below(21) as u64;
        self.schedule(now, dim, pos, delay,
                      TickKind::FrostedIce, 0);
    }

    /// One melt stage; `true` iff the ice fully melted
    /// (Velors `frosted_slightly_melt` -> `ice_melt`:
    /// air in the nether, water source elsewhere).
    fn frosted_slightly_melt(&mut self,
                             world: &mut dyn BlockWorld,
                             dim: i32, pos: Pos,
                             view: &BlockView) -> bool {
        let age = view.int("age", 0) as i32;
        if age < 3 {
            world.set_block(dim, pos, &view.clone()
                .with_int("age", (age + 1) as i64));
            false
        } else {
            if dim == 1 {
                world.set_block(dim, pos, &BlockView::air());
            } else {
                world.set_block(dim, pos,
                    &fluid_view(FluidKind::Water, 0, false));
            }
            self.on_block_changed(dim, pos);
            true
        }
    }

    fn farmland_tick(&mut self, world: &mut dyn BlockWorld,
                     ctx: &TickCtx, dim: i32,
                     pos: Pos, view: &BlockView) {
        let moisture = view.int("moisturized_amount", 0) as i32;
        // Water within 4 velorstally, same level or one above.
        let mut wet = false;
        'scan: for dx in -4..=4 {
            for dz in -4..=4 {
                for dy in 0..=1 {
                    if matches!(world.block(dim,
                        (pos.0 + dx, pos.1 + dy, pos.2 + dz)).short(),
                        "water" | "flowing_water") {
                        wet = true;
                        break 'scan;
                    }
                }
            }
        }
        // Velors FarmlandBlock: rain on the cell above also
        // hydrates; dry+unplanted reverts deterministically.
        let wet = wet || (ctx.raining
            && world.sky_visible(dim, add(pos, (0, 1, 0))));
        if wet {
            if moisture < 7 {
                world.set_block(dim, pos,
                    &view.clone().with_int("moisturized_amount", 7));
            }
        } else if moisture > 0 {
            world.set_block(dim, pos, &view.clone()
                .with_int("moisturized_amount", (moisture - 1) as i64));
        } else {
            // Dry farmland with nothing maintaining it
            // reverts to dirt (Velors maintains_farmland
            // tag: crops, plus the torchflower the crop
            // bloomed into -- it is a flower, not a crop,
            // so crop_max_growth alone would revert the
            // soil out from under it).
            let above = world.block(dim, add(pos, (0, 1, 0)));
            if crop_max_growth(above.short()).is_none()
                && above.short() != "torchflower" {
                world.set_block(dim, pos,
                    &BlockView::new("minecraft:dirt"));
                self.on_block_changed(dim, pos);
            }
        }
    }

    fn leaf_decay_check(&mut self, world: &mut dyn BlockWorld,
                        dim: i32, pos: Pos, effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        if !is_leaves(view.short())
            || view.boolean("persistent_bit", false) {
            return;
        }
        // Velors Leaves: decay iff distance == 7, i.e. no
        // log/wood/stem within 6 leaf-steps (BFS through
        // leaves only; a log behind stone/air does not count),
        // deterministically on the random/scheduled sample.
        {
            let mut seen: HashSet<Pos> = HashSet::new();
            let mut queue: VecDeque<(Pos, i32)> = VecDeque::new();
            seen.insert(pos);
            queue.push_back((pos, 0));
            while let Some((p, dist)) = queue.pop_front() {
                if dist >= 6 { continue; }
                for d in DIRS6 {
                    let n = add(p, d);
                    if !seen.insert(n) { continue; }
                    // Borrow the short name from the owned
                    // view instead of allocating a String per
                    // BFS neighbour; only suffix tests follow.
                    let nview = world.block(dim, n);
                    let bs = nview.short();
                    if bs.ends_with("_log") || bs.ends_with("_wood")
                        || bs.ends_with("_stem")
                        || bs.ends_with("_hyphae") {
                        return;
                    }
                    if is_leaves(bs) {
                        queue.push_back((n, dist + 1));
                    }
                }
            }
        }
        world.set_block(dim, pos, &BlockView::air());
        // Decay drops: sapling 5% (2.5% jungle), apple 0.5% oak,
        // stick 2%.
        let s = view.short();
        let sapling_chance = if s.starts_with("jungle") { 0.025 }
            else { 0.05 };
        // Registry drop field, not `{base}_sapling`
        // arithmetic: azalea/flowering irregular, mangrove
        // none (see leaf_sapling_drop).
        if let Some(sapling) = leaf_sapling_drop(s) {
            if self.rng.chance(sapling_chance) {
                effects.push(Effect::Drop {
                    dim, pos,
                    item: format!("minecraft:{}", sapling),
                    count: 1,
                });
            }
        }
        if (s.starts_with("oak") || s.starts_with("dark_oak"))
            && self.rng.chance(0.005) {
            effects.push(Effect::Drop {
                dim, pos, item: "minecraft:apple".into(), count: 1,
            });
        }
        if self.rng.chance(0.02) {
            effects.push(Effect::Drop {
                dim, pos, item: "minecraft:stick".into(), count: 1,
            });
        }
        self.on_block_changed(dim, pos);
    }

    /// Velors BambooStalk random tick via
    /// `live48::bamboo::bamboo_random_tick_growth` (single
    /// owner of the 1/3 roll and its order -- drawn before
    /// the empty/light/height gates, never for a stage-1
    /// top -- crown demotion, thickness and the stage
    /// roll). This wrapper only gathers the contiguous
    /// stalk bottom..=ticked segment (a sapling below the
    /// bottom segment is not a segment), feeds the
    /// above-empty/light probes and lazy RNG draws (never
    /// pre-rolled), and applies `Some(writes)` in order,
    /// firing `on_block_changed` per written cell.
    /// Fail closed: any contiguous bamboo cell at/below
    /// the ticked segment whose states do not parse
    /// exactly means no growth and no RNG draw (a stated
    /// boundary limit; Velors always has a real state).
    fn bamboo_random_tick(&mut self,
                          world: &mut dyn BlockWorld,
                          dim: i32, pos: Pos) {
        use crate::live48::bamboo::bamboo_random_tick_growth;
        let mut segments = Vec::new();
        let mut bottom_y = pos.1;
        let mut y = pos.1;
        loop {
            let view = world.block(dim, (pos.0, y, pos.2));
            if view.short() != "bamboo" { break; }
            let Some(segment) = bamboo_segment_of(&view)
            else { return };
            segments.push(segment);
            bottom_y = y;
            match y.checked_sub(1) {
                Some(next) => y = next,
                None => break,
            }
        }
        if segments.is_empty() { return; }
        segments.reverse();
        let above = add(pos, (0, 1, 0));
        let above_empty = world.block(dim, above).is_air();
        let above_brightness = world.light(dim, above);
        // Both lazy draws share the one engine RNG stream;
        // live48 decides if/when each closure is called.
        let rng = std::cell::RefCell::new(&mut self.rng);
        let writes = bamboo_random_tick_growth(
            (pos.0, bottom_y, pos.2),
            &segments,
            above_empty,
            above_brightness,
            || rng.borrow_mut().below(3) as u32,
            || rng.borrow_mut().velors().next_float(),
        );
        drop(rng);
        if let Some(writes) = writes {
            for cell in writes {
                let cell_pos = cell.pos;
                world.set_block(dim, cell_pos,
                                &bamboo_cell_view(cell));
                self.on_block_changed(dim, cell_pos);
            }
        }
    }

    fn column_grow(&mut self, world: &mut dyn BlockWorld, dim: i32,
                   pos: Pos, view: &BlockView,
                   _effects: &mut Vec<Effect>) {
        let s = view.short();
        let above = add(pos, (0, 1, 0));
        // Velors SugarCane/Cactus: deterministic age++ per
        // random tick (no chance roll); at age 15 grow a
        // segment if height < 3 and reset age. No cactus
        // flowering: `cactus_flower` is 1.21.70, absent
        // from the 1.21.50 registry this build targets.
        if matches!(s, "cactus" | "sugar_cane" | "reeds") {
            if !world.block(dim, above).is_air() { return; }
            let age = view.int("age", 0) as i32;
            if age < 15 {
                // Height is only consulted at age 15, so
                // the common increment pays no column walk
                // at all (each step is an allocating
                // `world.block` clone).
                world.set_block(dim, pos, &view.clone()
                    .with_int("age", (age + 1) as i64));
                return;
            }
            // Only the `height < 3` verdict is used, so
            // stop the walk at 3: a tall column otherwise
            // pays O(height) reads per sampled segment.
            let mut height = 1;
            while height < 3 && world.block(dim,
                (pos.0, pos.1 - height, pos.2)).short() == s {
                height += 1;
            }
            if height < 3 {
                world.set_block(dim, above,
                    &BlockView::new(&view.name).with_int("age", 0));
                self.on_block_changed(dim, above);
                world.set_block(dim, pos, &view.clone()
                    .with_int("age", 0));
            }
            return;
        }
        // Bamboo split: stalk growth is owned solely by
        // `bamboo_random_tick` (live48, lazy RNG draws,
        // fail-closed state parse); dispatch never routes
        // bamboo here, and this generic tail must not
        // resurrect it as a cap-3 column with age/kelp_age
        // states. Fail closed for bamboo and every other
        // non-kelp name: no write, and no RNG draw (the
        // kelp chance roll below stays lazy, after the
        // height/target gates).
        if s != "kelp" { return; }
        // Kelp-only tail (pinned): column cap 26 and
        // `kelp_age < 25`; every gate above the chance
        // roll returns without drawing RNG, so the 0.25
        // roll is lazy -- drawn only for a kelp top that
        // can actually grow into water above.
        let cap = 26;
        // One read of the cell above serves both the
        // not-the-top gate and the water-target gate
        // below: nothing between them writes that cell
        // (the height walk only reads below `pos`), so
        // re-reading it was a second allocating
        // `world.block` clone per kelp tick.
        let target = world.block(dim, above);
        if target.short() == s { return; }
        let mut height = 1;
        let mut cur = pos;
        while world.block(dim, add(cur, (0, -1, 0))).short() == s {
            height += 1;
            cur = add(cur, (0, -1, 0));
            if height > cap { return; }
        }
        if height >= cap { return; }
        if !matches!(target.short(), "water" | "flowing_water")
            || view.int("kelp_age", 0) >= 25 {
            return;
        }
        if !self.rng.chance(0.25) { return; }
        let nv = BlockView::new(&view.name)
            .with_int("age", 0)
            .with_int("kelp_age", view.int("kelp_age", 0) + 1);
        world.set_block(dim, above, &nv);
        self.on_block_changed(dim, above);
    }

    /// Velors `copper_change_over_time`
    /// (crates/velors-world/src/level/tick.rs:1773), copied
    /// then harmonized to Bedrock names: first roll
    /// `next_float >= 0.05688889` bails; then every
    /// weathering-copper cell within Manhattan distance 4
    /// is counted -- ANY less-oxidized neighbour aborts the
    /// oxidation outright, same/older neighbours set
    /// `chance = (older+1)/(older+same+1)`, and the second
    /// roll is `next_float < chance^2 * modifier`
    /// (modifier 0.75 at stage 0, else 1.0). Waxed copper
    /// does not implement WeatheringCopper in Velors, so
    /// it neither oxidizes nor counts as a neighbour.
    /// `copper_next` naming copied too, incl. the
    /// `copper_block -> exposed_copper` special case the
    /// old flat-chance rewrite got wrong
    /// (`exposed_copper_block` is not a Bedrock block).
    fn copper_oxidize(&mut self, world: &mut dyn BlockWorld, dim: i32,
                      pos: Pos, view: &BlockView) {
        let s = view.short();
        let Some(own) = copper_weather_stage(s) else { return };
        if own >= 3 { return; }
        if self.rng.velors().next_float() >= 0.056_888_89 {
            return;
        }
        let (mut same, mut older) = (0i32, 0i32);
        for x in -4i32..=4 {
            for y in -4i32..=4 {
                for z in -4i32..=4 {
                    if x.abs() + y.abs() + z.abs() > 4
                        || (x == 0 && y == 0 && z == 0) {
                        continue;
                    }
                    let other = world.block(
                        dim, (pos.0 + x, pos.1 + y, pos.2 + z));
                    let Some(stage) =
                        copper_weather_stage(other.short())
                    else { continue };
                    match stage.cmp(&own) {
                        Ordering::Less => return,
                        Ordering::Greater => older += 1,
                        Ordering::Equal => same += 1,
                    }
                }
            }
        }
        let chance = (older + 1) as f32 / (older + same + 1) as f32;
        let modifier = if own == 0 { 0.75 } else { 1.0 };
        if self.rng.velors().next_float()
            < chance * chance * modifier
        {
            if let Some(next) = copper_next_name(s) {
                world.set_block(dim, pos, &view.clone()
                    .renamed(&format!("minecraft:{}", next)));
                self.on_block_changed(dim, pos);
            }
        }
    }
}

/// Weathering stage 0..=3 of a Bedrock copper block name
/// (Velors `WeatheringCopper.getAge` / `data.weather`), or
/// `None` if the block does not weather: waxed copper,
/// copper ore / raw copper, and non-copper names. Every
/// other Bedrock `*copper*` block in 1.21.50 (block, cut,
/// chiseled, grate, bulb, door, trapdoor, slabs, stairs)
/// weathers under the exposed/weathered/oxidized prefix.
pub fn copper_weather_stage(short: &str) -> Option<i32> {
    velors_world::level::BlockMaps::bedrock_weather_stage(short)
}

/// Velors `copper_next` by registry naming, Bedrock names:
/// `copper_block -> exposed_copper` (not
/// `exposed_copper_block`), `exposed_X -> weathered_X`,
/// `weathered_X -> oxidized_X`, anything else weathering
/// `X -> exposed_X`; oxidized/waxed/non-weathering: `None`.
pub fn copper_next_name(short: &str) -> Option<String> {
    velors_world::level::BlockMaps::bedrock_next_oxidation_name(short)
}

/// Waxed variant (honeycomb use), if this is waxable copper.
/// Plain copper is irregular in Bedrock
/// (`data/block_registry.txt`): `copper_block` waxes to
/// `waxed_copper`, NOT `waxed_copper_block` (that is only
/// the Java name, see `velors_items::blocks::bedrock_java_name`); prefix arithmetic
/// alone invents a block the registry does not have.
/// Mirrors the already-fixed `items::waxed_variant`.
pub fn waxed_variant(short: &str) -> Option<String> {
    // The delegate's stage-name table only irregularises
    // the oxidised spellings (`exposed_copper` etc.); at
    // stage 0 it still formats `waxed_copper_block`, the
    // Java name the Bedrock registry does not carry
    // (`data/block_registry.txt`: plain waxed copper is
    // `waxed_copper`). Map that one result back at this
    // Bedrock boundary; every other family is regular.
    match velors_world::level::BlockMaps::
        bedrock_waxed_variant(short)
    {
        Some(name) if name == "minecraft:waxed_copper_block" =>
            Some("minecraft:waxed_copper".to_string()),
        other => other,
    }
}


// ---------------------------------------------------------------------------
// 0.7.1: full block drops + hand-interact state transitions.
// Adapted from Velors (velors-rust/velors @ 350c892, LGPL-3.0-or-later)
// crates/velors-world/src/level/{interact,bonemeal,cake_tests,buckets}.rs
// behaviour and velors-items loot shape; Bedrock block/state names and
// 1.21.50 values. Pure logic: server executes the returned transitions.
// ---------------------------------------------------------------------------

/// Full vanilla drop list for breaking `view` without silk/fortune
/// (use items::block_drops_enchanted first when enchanted; this covers
/// the plain-break table pop_drops could not express: multi-item and
/// no-drop blocks). `roll` 0..1 for chance drops. None = caller falls
/// back to pop_drops / registry default (block drops itself).
pub fn pop_drops_full(view: &BlockView, roll: f64)
    -> Option<Vec<(String, i32)>>
{
    // Same clamp as items::block_drops_enchanted: an
    // inclusive roll of exactly 1.0 must not push a
    // count past its vanilla maximum.
    let roll = roll.clamp(0.0, 0.999_999);
    let s = view.short();
    let one = |n: &str| Some(vec![(format!("minecraft:{}", n), 1)]);
    let none = Some(Vec::new());
    match s {
        // Unbreakable / no-drop blocks.
        "bedrock" | "barrier" | "end_portal" | "end_gateway"
        | "nether_portal" | "portal" | "fire" | "soul_fire"
        | "budding_amethyst" | "reinforced_deepslate" | "cake"
        | "spawner" | "mob_spawner" | "trial_spawner" | "vault"
        | "command_block" | "structure_block" | "jigsaw"
        | "light_block" | "moving_block" | "piston_arm_collision"
        | "seagrass" | "tall_seagrass" | "bubble_column"
        | "beehive" | "bee_nest" | "glow_lichen" | "vine"
        | "hanging_roots" | "cave_vines" | "frog_spawn"
        | "frogspawn" | "turtle_egg" | "glass_pane"
        | "water" | "flowing_water" | "lava" | "flowing_lava" => none,
        "grass_block" | "mycelium" | "podzol" | "farmland"
        | "dirt_path" | "grass_path" => one("dirt"),
        "stone" => one("cobblestone"),
        "deepslate" => one("cobbled_deepslate"),
        "ice" | "packed_ice" | "blue_ice" | "frosted_ice" | "glass"
            => none,
        s if s.ends_with("_stained_glass")
            || s.ends_with("_stained_glass_pane") => none,
        // Registry drop field rows the identity fallback
        // got wrong (see header audit note).
        "tinted_glass" => one("tinted_glass"),
        "kelp" => one("kelp"),
        "ender_chest" => Some(vec![
            ("minecraft:obsidian".into(), 8)]),
        "web" | "cobweb" => one("string"),
        "chorus_plant" => one("chorus_fruit"),
        "cave_vines_body_with_berries"
        | "cave_vines_head_with_berries" => one("glow_berries"),
        "brown_mushroom_block" | "red_mushroom_block" => {
            let n = ((roll * 3.0) as i32).clamp(0, 2);
            if n == 0 { none } else {
                Some(vec![(format!("minecraft:{}",
                    s.trim_end_matches("_block")), n)])
            }
        }
        "creaking_heart" => Some(vec![
            ("minecraft:resin_clump".into(),
             (1 + (roll * 3.0) as i32).clamp(1, 3))]),
        "gilded_blackstone" => if roll < 0.10 {
            Some(vec![("minecraft:gold_nugget".into(),
                2 + ((roll / 0.10) * 4.0) as i32)])
        } else { one("gilded_blackstone") },
        "bookshelf" => Some(vec![("minecraft:book".into(), 3)]),
        "campfire" =>
            Some(vec![("minecraft:charcoal".into(), 2)]),
        // Registry drop field: soul_soil, not charcoal.
        "soul_campfire" => one("soul_soil"),
        "glowstone" => Some(vec![("minecraft:glowstone_dust".into(),
            (2 + (roll * 3.0) as i32).min(4))]),
        // Plain 2..=3 crystals; 5 is the Fortune cap
        // (items::block_drops_enchanted), not plain.
        "sea_lantern" => Some(vec![("minecraft:prismarine_crystals".into(),
            2 + (roll * 2.0) as i32)]),
        "melon" | "melon_block" =>
            Some(vec![("minecraft:melon_slice".into(),
            (3 + (roll * 5.0) as i32).min(9))]),
        "gravel" => if roll < 0.10 { one("flint") } else { one("gravel") },
        "clay" => Some(vec![("minecraft:clay_ball".into(), 4)]),
        "snow_layer" => {
            let layers = view.int("height", 0).clamp(0, 7) + 1;
            Some(vec![("minecraft:snowball".into(), layers as i32)])
        }
        // Full snow block has no `height` state in the
        // registry; vanilla bare drop is 4 snowballs.
        "snow" => Some(vec![("minecraft:snowball".into(), 4)]),
        "amethyst_cluster" => Some(vec![("minecraft:amethyst_shard".into(), 4)]),
        "large_amethyst_bud" | "medium_amethyst_bud"
        | "small_amethyst_bud" => none,
        "sculk" | "sculk_vein" => none, // XP only, no item
        "wheat" => if view.int("growth", 0) >= 7 {
            Some(vec![("minecraft:wheat".into(), 1),
                      ("minecraft:wheat_seeds".into(),
                       (roll * 4.0) as i32)])
        } else { one("wheat_seeds") },
        "carrots" => Some(vec![("minecraft:carrot".into(),
            if view.int("growth", 0) >= 7 {
                1 + (roll * 4.0) as i32 } else { 1 })]),
        "potatoes" => {
            let mut v = vec![("minecraft:potato".into(),
                if view.int("growth", 0) >= 7 {
                    1 + (roll * 4.0) as i32 } else { 1 })];
            if view.int("growth", 0) >= 7 && roll < 0.02 {
                v.push(("minecraft:poisonous_potato".into(), 1));
            }
            Some(v)
        }
        "beetroots" | "beetroot" => if view.int("growth", 0) >= 3 {
            Some(vec![("minecraft:beetroot".into(), 1),
                      ("minecraft:beetroot_seeds".into(),
                       (roll * 4.0) as i32)])
        } else { one("beetroot_seeds") },
        "nether_wart" => Some(vec![("minecraft:nether_wart".into(),
            if view.int("growth", 0) >= 3 {
                2 + (roll * 3.0) as i32 } else { 1 })]),
        "cocoa" => Some(vec![("minecraft:cocoa_beans".into(),
            if view.int("growth", 0) >= 2 { 3 } else { 1 })]),
        "sweet_berry_bush" => match view.int("growth", 0) {
            3 => Some(vec![("minecraft:sweet_berries".into(),
                            2 + (roll * 2.0) as i32)]),
            2 => Some(vec![("minecraft:sweet_berries".into(),
                            1 + (roll * 2.0) as i32)]),
            _ => none,
        },
        "tall_grass" | "large_fern" | "short_grass" | "grass"
        | "fern" => if roll < 0.125 {
            one("wheat_seeds")
        } else { none },
        // Registry drop field: stick (0..=2), never seeds.
        "dead_bush" | "deadbush" => {
            let n = ((roll * 3.0) as i32).clamp(0, 2);
            if n == 0 { none } else {
                Some(vec![("minecraft:stick".into(), n)])
            }
        }
        s if is_leaves(s) => {
            let sapling_chance = if s.starts_with("jungle") {
                0.025 } else { 0.05 };
            // leaf_sapling_drop: azalea/flowering irregular,
            // mangrove none -- its sapling window then falls
            // through to stick/none like a failed roll.
            let sapling = if roll < sapling_chance {
                leaf_sapling_drop(s)
            } else { None };
            if let Some(sapling) = sapling {
                one(&sapling)
            } else if (s.starts_with("oak") || s.starts_with("dark_oak"))
                && roll < sapling_chance + 0.005 {
                one("apple")
            } else if roll < sapling_chance + 0.025 {
                one("stick")
            } else { none }
        }
        // Double blocks: only the lower half drops.
        s if s.ends_with("_door") => {
            if view.boolean("upper_block_bit", false) { none }
            else { one(s) }
        }
        // Registry drops pitcher_plant,pitcher_pod: mature
        // (growth 4) lower half drops the plant, immature
        // the pod; the upper half drops nothing.
        "pitcher_crop" => {
            if view.boolean("upper_block_bit", false) { none }
            else if view.int("growth", 0) >= 4 {
                one("pitcher_plant")
            } else { one("pitcher_pod") }
        }
        "torchflower_crop" => one("torchflower_seeds"),
        "bed" => {
            if view.boolean("head_piece_bit", false) { none }
            else { one("bed") }
        }
        _ => None,
    }
}

/// Cake: bite 0..6; eating returns (new_bite or None=block gone,
/// hunger, saturation). Each slice 2 hunger / 0.4 saturation.
pub fn cake_eat(bite: i32) -> (Option<i32>, f32, f32) {
    if bite >= 6 { (None, 2.0, 0.4) } else { (Some(bite + 1), 2.0, 0.4) }
}
/// Cake comparator signal: (7 - bite) * 2.
pub fn cake_comparator(bite: i32) -> i32 { (7 - bite.clamp(0, 6)) * 2 }

// ---------------------------------------------------------------------------
// BH lane: bone-meal spending + composter fill level (pure logic).
//
// Vanilla split that the old inline server code collapsed, and why
// it mattered:
// * Composter `composter_fill_level` is 0..=7 while filling and 8
//   only once READY. Reaching 7 schedules a 20-tick tick that flips
//   7 -> 8 (Velors interact.rs `composter_layer_effects` +
//   tick.rs Composter arm). Adding an item NEVER writes 8, and at
//   level 7 (full, maturing) a click is Pass: the held item is not
//   spent. The old server arm spent the item at 7 and jumped
//   straight to 8, skipping the ready delay entirely.
// * Bone meal is spent iff the target is a VALID bonemeal target,
//   even when the success roll then fails (sapling/azalea 45%,
//   mushroom/fungus 40%: Velors bonemeal.rs `grow_crop` --
//   "bone meal is consumed even when isBonemealSuccess fails").
//   An invalid or already-mature target is Pass and spends
//   nothing, so placement / the water-plant fallback may proceed.
//   The old server arm ate the click on mature crops, capped
//   sweet-berry at 2 (vanilla 3) and beetroot/nether-wart at 7
//   (vanilla 3), spent grass-block meal only if a plant happened
//   to place, and never grew saplings/mushrooms at all.
//
// SERVER HOOK (coordinator, src/server.rs -- not done by this lane):
// 1. Composter arm (`try_hand_use_block` "composter"): replace the
//    inline level math with
//    `composter_use(level, held.and_then(items::compost_chance),
//    rng roll)`. `Extract` -> write level 0 + drop 1 bone_meal +
//    `block.composter.empty` sound, return true (held item kept,
//    even a compostable one). `Fill{..}` -> `consume_one_held`
//    (already gamemode-gated: creative spends nothing), write
//    `new_level`, level event 1500 with data
//    `outcome.level_event_data()` (1 = layer added, 0 = spent but
//    no layer), and iff `schedule_ready` and the Velors bridge
//    is NOT attached (Velors schedules its own) call
//    `engine.schedule(now, dim, pos, COMPOSTER_READY_DELAY_TICKS,
//    TickKind::Custom(COMPOSTER_READY_TICK_PAYLOAD),
//    COMPOSTER_READY_TICK_PAYLOAD)`. `Pass` -> return false so
//    placement against the composter proceeds. On
//    `Effect::Custom{payload: COMPOSTER_READY_TICK_PAYLOAD}`:
//    re-read the block; only if it is still a composter and
//    `composter_ready_tick(level)` is Some(8), write 8 and play
//    `block.composter.ready` (the re-check guards a composter
//    broken/replaced during the 20 ticks). Hoppers use
//    `composter_hopper_can_insert` / `composter_hopper_can_extract`
//    with the same `composter_use` fill math (insert only < 7,
//    extract only at 8 -> level 0).
// 2. Bone-meal arm (`ItemOnBlock::BoneMeal`): build the clicked
//    `BlockView` + `BonemealCtx` (above_air from the cell above,
//    tree_can_grow from the tree/mushroom placement check,
//    spreadable=false for sea pickle unless waterlogged on a
//    coral block), then `bonemeal_use(&view, &ctx, roll,
//    rng.randint(2, 5))`. `Spend{action, success}` ->
//    `consume_one_held` unconditionally (valid target spends even
//    on `success == false`), emit crop-growth particles/sound
//    (animations::PARTICLE_CROP_GROWTH) at the clicked pos, and
//    execute `action` only when `success` (`Grow` writes
//    state_key=new_value; a matured melon/pumpkin stem then wants
//    a random tick so fruit can place; `ScatterGrass` is the
//    existing grass scatter, now spent even if it places 0;
//    `GrowTree`/`GrowMushroom` call the worldgen growers;
//    `Spread`/`GrowColumn`/`SetBerries` are the per-block
//    placements; `StampBambooCells(cells)` stamps each cell
//    in order at clicked pos + `cell.pos` (name +
//    properties, bounds-checked by the executor, which owns
//    the real pos/dimension). Return true. Bamboo stalk is NOT decided
//    here: clicked `bamboo` is `Pass` in `bonemeal_use`; the
//    single owner is the `bamboo` arm of
//    `server.rs::bonemeal_grow_column` (live48 Velors arm,
//    lazy RNG draws -- spend + particles iff it succeeds,
//    keep the meal otherwise); never pre-draw the generic
//    success/growth rolls for it.
//    `Pass` -> try the water-plant
//    fallback: iff `bonemeal_water_plant_spends(clicked face is
//    sturdy, cell beyond the face is full water)`, spend + grow
//    seagrass/kelp/coral there; otherwise return false and keep
//    the meal. Note sugar_cane/cactus are Pass here -- they are
//    not vanilla bonemeal targets, whatever items::
//    bone_meal_works currently claims.
// ---------------------------------------------------------------------------

/// Highest fill level an added item can write; 8 is ready-only.
/// Owned by `velors_world::level::interact` (the copied Velors
/// composter arms, Bedrock plain-state form); re-exported here for
/// existing callers.
pub const COMPOSTER_MAX_FILL_LEVEL: i32 =
    velors_world::level::BEDROCK_COMPOSTER_MAX_FILL_LEVEL;
/// Fill level meaning "bone meal ready to extract".
pub const COMPOSTER_READY_LEVEL: i32 =
    velors_world::level::BEDROCK_COMPOSTER_READY_LEVEL;
/// Ticks between reaching level 7 and flipping to ready (8).
pub const COMPOSTER_READY_DELAY_TICKS: u64 = 20;
/// `TickKind::Custom` / `Effect::Custom` payload for the ready flip.
pub const COMPOSTER_READY_TICK_PAYLOAD: i32 = 2100;

/// What a click on a composter does; decision owned by
/// `velors_world::level::bedrock_composter_use`.
pub type ComposterUse = velors_world::level::BedrockComposterUse;

/// Composter click decision: delegates to the single owner in
/// `velors_world::level::interact`.
pub fn composter_use(level: i32, chance: Option<f64>, roll: f64)
    -> ComposterUse
{
    velors_world::level::bedrock_composter_use(level, chance, roll)
}

/// The scheduled ready flip: only 7 -> 8.
pub fn composter_ready_tick(level: i32) -> Option<i32> {
    velors_world::level::bedrock_composter_ready_tick(level)
}

/// Hopper above may insert a compostable item only while filling.
pub fn composter_hopper_can_insert(level: i32, chance: Option<f64>)
    -> bool
{
    velors_world::level::bedrock_composter_hopper_can_insert(level, chance)
}

/// Hopper below may extract the bone meal only once ready.
pub fn composter_hopper_can_extract(level: i32) -> bool {
    velors_world::level::bedrock_composter_hopper_can_extract(level)
}

/// Level-only fill math (kept for existing callers/tests).
pub fn composter_add(level: i32, chance: f64, roll: f64) -> i32 {
    velors_world::level::bedrock_composter_add(level, chance, roll)
}
pub fn composter_comparator(level: i32) -> i32 {
    velors_world::level::bedrock_composter_comparator(level)
}

/// World facts the pure bone-meal decision cannot see; owned by
/// `velors_world::level::bonemeal` (Bedrock harmonization of the copied
/// Velors `BoneMealItem.useOn`/`growCrop` decision).
pub type BonemealCtx = velors_world::level::BedrockBonemealCtx;

/// What a successful bone-meal use asks the server to do.
pub type BonemealAction = velors_world::level::BedrockBonemealAction<
    Vec<crate::features::VelorsPlacedCell>>;

/// Bone-meal click decision: spend is decided by target validity
/// alone; `success` only decides whether `action` executes.
pub type BonemealOutcome = velors_world::level::BedrockBonemealOutcome<
    Vec<crate::features::VelorsPlacedCell>>;

/// Decide a bone-meal use on `view`: gathers the plain Bedrock facts and
/// delegates to the single decision owner in
/// `velors_world::level::bonemeal`. Sapling resolution stays with
/// `features::sapling_bonemeal_growth` (pos-less here: synthetic origin,
/// permissive build height, `ctx.above_air` as the empty-above probe;
/// bamboo cells come back as relative offsets for the executor to
/// bounds-check at the absolute pos).
pub fn bonemeal_use(view: &BlockView, ctx: &BonemealCtx,
                    success_roll: f64, growth_roll: i32)
    -> BonemealOutcome
{
    use velors_world::level::BedrockSaplingBonemeal as S;
    let has_age = view.states.iter().any(|(k, _)| k == "age");
    let key = if has_age { "age" } else { "growth" };
    velors_world::level::bedrock_bonemeal_use(
        view.short(),
        has_age,
        view.int(key, 0) as i32,
        view.boolean("hanging", false),
        view.boolean("berries", false),
        ctx,
        success_roll,
        growth_roll,
        || match crate::features::sapling_bonemeal_growth(
            &view.name, (0, 0, 0), (-64, 320), |_| ctx.above_air)
        {
            crate::features::SaplingBonemealGrowth::Bamboo(cells) =>
                S::Bamboo(cells),
            crate::features::SaplingBonemealGrowth::Tree => S::Tree,
            crate::features::SaplingBonemealGrowth::None => S::None,
        },
    )
}

/// Water-plant fallback (`growWaterPlant`); owned by
/// `velors_world::level::bonemeal`.
pub fn bonemeal_water_plant_spends(sturdy_face: bool,
                                   adjacent_full_water: bool) -> bool {
    velors_world::level::bedrock_bonemeal_water_plant_spends(
        sturdy_face, adjacent_full_water)
}

/// Cauldron fill level 0..6 — BEDROCK scale (wiki W24; wave-2 fix:
/// this was the Java 0..3 scale with bottle = 1). Bucket = full 6,
/// bottle = 2 levels; a bottle cannot take the last single level.
///
/// Honesty: these helpers and [`CauldronState`] below are LOCAL
/// Bedrock rules written for this server, NOT Velors code
/// copied/adapted. Velors's cauldron is Java-shaped
/// (`velors-world` layered-cauldron classes, level 1..3;
/// `velors-gameplay::cauldron_contents` only validates a fluid
/// capability against a block's level property) and has no
/// counterpart for Bedrock-only behaviour (potion/dyed-water
/// cauldrons, arrow tipping, mixing-explosion). Do not report
/// this section as Velors-synced. Live status, plainly: of
/// this section only [`cauldron_comparator`] is consumed on the
/// live path (`redstone.rs` comparator reading). The
/// [`CauldronState`] machine has no server caller today;
/// `server.rs::try_cauldron` is a separate inline subset
/// (water/lava bucket in, full-bucket scoop, glass bottle from
/// water, water-bottle pour capped at 6) with no powder-snow
/// bucket, potion/dye/tip/wash, or mixing explosion -- wiring
/// `CauldronState` in (or deleting the duplicate) is
/// coordinator-owned and still owed.
///
/// BH wave5 wire-or-delete contract (in-file, so the choice
/// cannot drift): WIRE it by (1) reading the block through
/// [`CauldronState::from_bedrock_states`]
/// (`fill_level`/`cauldron_liquid` ints), (2) running exactly
/// one `use_bucket`/`use_bottle`/`add_dye`/`dye_armor`/
/// `wash`/`tip_arrows`/`drip` call, (3) writing back through
/// [`CauldronState::to_bedrock_states`], (4) applying
/// [`CauldronOutcome::held`]/[`CauldronOutcome::is_explosion`]
/// to inventory/FX, and (5) deleting the inline
/// `try_cauldron` match in the same change -- keeping both
/// is the bug this contract exists to end. Steps (1)/(3)
/// cover only Empty/Water/Lava/PowderSnow: DyedWater/Potion
/// have no Bedrock block-state encoding, so wiring those
/// arms additionally requires a persisted sidecar (block
/// entity / container-store entry keyed by pos) holding the
/// fluid; `to_bedrock_states` returns `None` there instead
/// of silently downgrading dyed/potion contents to water.
/// Until that sidecar exists, wire only the representable
/// arms and leave dye/potion/tip/wash unreachable, or
/// DELETE `CauldronState` + helpers wholesale and keep
/// `try_cauldron` as the single implementation -- what is
/// not acceptable is a third partial copy. Either way
/// [`cauldron_comparator`] stays: `redstone.rs` reads it
/// live. Plugin bucket events (`player.bucket_fill`/
/// `bucket_empty`) must fire only when the outcome actually
/// replaces the held bucket, as the current inline code
/// gates them; `Exploded`/`None` fire neither.
pub const CAULDRON_MAX_LEVEL: i32 =
    velors_gameplay::cauldron_contents::BEDROCK_MAX_LEVEL as i32;
pub fn cauldron_bucket_fill(level: i32) -> Option<i32> {
    if level >= CAULDRON_MAX_LEVEL { Some(0) } else { None }
}
pub fn cauldron_bucket_empty(level: i32) -> Option<i32> {
    if level == 0 { Some(CAULDRON_MAX_LEVEL) } else { None }
}
/// Glass bottle scooping from the cauldron: -2 levels, needs >= 2.
pub fn cauldron_bottle_fill(level: i32) -> Option<i32> {
    if level >= 2 { Some(level - 2) } else { None }
}
/// Water/potion bottle poured in: +2 levels, needs room for both.
pub fn cauldron_bottle_empty(level: i32) -> Option<i32> {
    if level + 2 <= CAULDRON_MAX_LEVEL { Some(level + 2) } else { None }
}
/// Comparator signal from a cauldron: 0..3 by thirds of the 6-level
/// scale; lava always reads 3 when present.
pub fn cauldron_comparator(level: i32, is_lava: bool) -> i32 {
    if level <= 0 {
        0
    } else if is_lava {
        3
    } else {
        ((level.min(CAULDRON_MAX_LEVEL) + 1) / 2).clamp(1, 3)
    }
}

/// Beehive/bee nest honey level 0..5: bottle at 5 -> 1 honey bottle
/// (one glass bottle is replaced; level back to 0, matching the live
/// server arm); shears at 5 -> 3 honeycomb.
pub fn beehive_harvest(level: i32, with_shears: bool)
    -> Option<(&'static str, i32, i32)>
{
    if level < 5 { return None; }
    if with_shears {
        Some(("minecraft:honeycomb", 3, 0))
    } else {
        Some(("minecraft:honey_bottle", 1, 0))
    }
}

/// Farmland trampling: falling > 0.5 blocks onto farmland has a
/// chance to revert it to dirt (vanilla: fall distance based).
pub fn farmland_tramples(fall_distance: f64, roll: f64) -> bool {
    fall_distance > 0.5 && roll < (fall_distance - 0.5).min(1.0)
}

/// Sweet berry / glow berry / cocoa hand harvest (no break):
/// returns (item, count, new_growth) or None if not ripe.
pub fn hand_harvest(block_name: &str, growth: i32, roll: f64)
    -> Option<(&'static str, i32, i32)>
{
    // Same clamp as pop_drops_full: an inclusive roll of
    // exactly 1.0 gave 4 sweet berries at growth 3 (vanilla
    // max 3) and 3 at growth 2 (max 2); a negative roll
    // could give 0 or fewer.
    let roll = roll.clamp(0.0, 0.999_999);
    match short_name(block_name) {
        "sweet_berry_bush" if growth >= 2 => Some((
            "minecraft:sweet_berries",
            if growth >= 3 { 2 + (roll * 2.0) as i32 }
            else { 1 + (roll * 2.0) as i32 }, 1)),
        // Only the berry forms carry glow berries; plain
        // `cave_vines` has nothing to harvest (same split
        // as `pop_drops` / `pop_drops_full`).
        "cave_vines_body_with_berries"
        | "cave_vines_head_with_berries" =>
            Some(("minecraft:glow_berries", 1, 0)),
        "cocoa" if growth >= 2 =>
            Some(("minecraft:cocoa_beans", 3, 0)),
        _ => None,
    }
}

/// Respawn anchor: charges 0..4 (glowstone), use in Nether sets
/// respawn and consumes 1 charge; use elsewhere explodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorUse { Charge, SetRespawn, Explode, Full, Empty }
pub fn respawn_anchor_use(dimension: i32, charges: i32,
                          holding_glowstone: bool) -> AnchorUse {
    if holding_glowstone {
        return if charges >= 4 { AnchorUse::Full }
               else { AnchorUse::Charge };
    }
    if dimension != 1 { return AnchorUse::Explode; } // not Nether
    if charges <= 0 { AnchorUse::Empty } else { AnchorUse::SetRespawn }
}

/// Dragon egg: click teleports it randomly within 15x7x15 (caller
/// picks the landing spot); never drops from a click.
pub const DRAGON_EGG_TELEPORT_RANGE: (i32, i32, i32) = (15, 7, 15);

#[cfg(all(test, feature = "core-tests"))]
mod tests_071_drops {
    use super::*;
    fn v(name: &str) -> BlockView { BlockView::new(name) }
    #[test]
    fn full_drops_table() {
        assert_eq!(pop_drops_full(&v("minecraft:stone"), 0.5),
                   Some(vec![("minecraft:cobblestone".into(), 1)]));
        assert_eq!(pop_drops_full(&v("minecraft:bedrock"), 0.5),
                   Some(vec![]));
        assert_eq!(pop_drops_full(&v("minecraft:glass"), 0.5),
                   Some(vec![]));
        assert_eq!(pop_drops_full(&v("minecraft:gravel"), 0.05),
                   Some(vec![("minecraft:flint".into(), 1)]));
        assert_eq!(pop_drops_full(&v("minecraft:gravel"), 0.5),
                   Some(vec![("minecraft:gravel".into(), 1)]));
        let wheat = v("minecraft:wheat").with_int("growth", 7);
        let d = pop_drops_full(&wheat, 0.0).unwrap();
        assert_eq!(d[0], ("minecraft:wheat".into(), 1));
        let upper = BlockView::new("minecraft:oak_door")
            .with_int("upper_block_bit", 1);
        // boolean state read: with_int 1 counts as true in this engine
        // only if boolean() accepts it; otherwise lower-half drop.
        let _ = pop_drops_full(&upper, 0.5);
        assert_eq!(pop_drops_full(&v("minecraft:dirt"), 0.5), None);
    }
    #[test]
    fn hand_interact_transitions() {
        assert_eq!(cake_eat(6).0, None);
        assert_eq!(cake_eat(0).0, Some(1));
        assert_eq!(cake_comparator(0), 14);
        assert_eq!(composter_add(0, 0.3, 0.99), 1); // first always
        assert_eq!(composter_add(3, 0.3, 0.99), 3);
        // Fill caps at 7; 8 is the scheduled ready flip, never
        // written by adding (see composter_use tests below).
        assert_eq!(composter_add(6, 1.0, 0.0), 7);
        assert_eq!(composter_add(7, 1.0, 0.0), 7);
        assert_eq!(cauldron_bottle_fill(2), Some(0)); // Bedrock: -2
        assert_eq!(cauldron_bottle_fill(1), None);
        assert_eq!(cauldron_bottle_empty(4), Some(6));
        assert_eq!(cauldron_bottle_empty(5), None);
        assert_eq!(cauldron_comparator(6, false), 3);
        assert_eq!(cauldron_comparator(1, false), 1);
        assert_eq!(cauldron_bucket_empty(1), None);
        assert_eq!(beehive_harvest(5, true),
                   Some(("minecraft:honeycomb", 3, 0)));
        assert_eq!(beehive_harvest(4, true), None);
        // One glass bottle yields exactly one honey bottle
        // (was 3: a duplication bug vs the live server arm).
        assert_eq!(beehive_harvest(5, false),
                   Some(("minecraft:honey_bottle", 1, 0)));
        assert_eq!(beehive_harvest(4, false), None);
        assert_eq!(hand_harvest("minecraft:sweet_berry_bush", 3, 0.0),
                   Some(("minecraft:sweet_berries", 2, 1)));
        assert_eq!(respawn_anchor_use(0, 2, false), AnchorUse::Explode);
        assert_eq!(respawn_anchor_use(1, 2, false),
                   AnchorUse::SetRespawn);
        assert!(farmland_tramples(2.0, 0.1));
        assert!(!farmland_tramples(0.4, 0.0));
    }

    #[test]
    fn bh_hand_harvest_roll_clamp() {
        // Inclusive roll 1.0 must not exceed the vanilla
        // maxima (growth 3: 2..=3, growth 2: 1..=2), and a
        // negative roll must not drop the count below the
        // vanilla minima.
        assert_eq!(hand_harvest("minecraft:sweet_berry_bush", 3, 1.0),
                   Some(("minecraft:sweet_berries", 3, 1)));
        assert_eq!(hand_harvest("minecraft:sweet_berry_bush", 2, 1.0),
                   Some(("minecraft:sweet_berries", 2, 1)));
        assert_eq!(hand_harvest("minecraft:sweet_berry_bush", 3, -1.0),
                   Some(("minecraft:sweet_berries", 2, 1)));
        assert_eq!(hand_harvest("minecraft:sweet_berry_bush", 2, -1.0),
                   Some(("minecraft:sweet_berries", 1, 1)));
        // In-range rolls unchanged.
        assert_eq!(hand_harvest("minecraft:sweet_berry_bush", 3, 0.5),
                   Some(("minecraft:sweet_berries", 3, 1)));
        assert_eq!(hand_harvest("minecraft:sweet_berry_bush", 2, 0.49),
                   Some(("minecraft:sweet_berries", 1, 1)));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bonemeal_composter {
    use super::*;
    fn v(name: &str) -> BlockView { BlockView::new(name) }
    fn grown(name: &str, key: &str, n: i64) -> BlockView {
        v(name).with_int(key, n)
    }

    #[test]
    fn composter_fill_levels() {
        use velors_world::level::BedrockComposterUse::*;
        // Empty: first item always layers, even a 30% one on a
        // losing roll; the item is spent either way once filling.
        assert_eq!(composter_use(0, Some(0.30), 0.99),
                   Fill { new_level: 1, layer_added: true,
                          schedule_ready: false });
        // Later items roll: spent with no layer on a miss.
        let miss = composter_use(3, Some(0.30), 0.99);
        assert_eq!(miss, Fill { new_level: 3, layer_added: false,
                                schedule_ready: false });
        assert!(miss.spends_item());
        assert_eq!(miss.level_event_data(), Some(0));
        assert_eq!(composter_use(3, Some(0.30), 0.29),
                   Fill { new_level: 4, layer_added: true,
                          schedule_ready: false });
        // Boundary roll == chance misses (roll < chance).
        assert_eq!(composter_use(3, Some(0.50), 0.50),
                   Fill { new_level: 3, layer_added: false,
                          schedule_ready: false });
        // Reaching 7 schedules the ready flip; never writes 8.
        assert_eq!(composter_use(6, Some(1.0), 0.0),
                   Fill { new_level: 7, layer_added: true,
                          schedule_ready: true });
        // Level 7 maturing: Pass, item kept, even for cake (100%).
        assert_eq!(composter_use(7, Some(1.0), 0.0), Pass);
        assert!(!composter_use(7, Some(1.0), 0.0).spends_item());
        // Ready: extract whatever is held, item kept.
        assert_eq!(composter_use(8, Some(1.0), 0.0), Extract);
        assert_eq!(composter_use(8, None, 0.0), Extract);
        assert!(!Extract.spends_item());
        assert_eq!(Extract.level_event_data(), None);
        // No compostable item while filling: Pass (placement).
        assert_eq!(composter_use(0, None, 0.0), Pass);
        assert_eq!(composter_use(5, None, 0.0), Pass);
        // Corrupt levels clamp instead of panicking/writing junk.
        assert_eq!(composter_use(99, None, 0.0), Extract);
        assert_eq!(composter_use(-2, Some(0.3), 0.99),
                   Fill { new_level: 1, layer_added: true,
                          schedule_ready: false });
        // Ready flip only from 7; hopper gates; comparator = level.
        assert_eq!(composter_ready_tick(7), Some(8));
        assert_eq!(composter_ready_tick(6), None);
        assert_eq!(composter_ready_tick(8), None);
        assert!(composter_hopper_can_insert(6, Some(0.3)));
        assert!(!composter_hopper_can_insert(7, Some(0.3)));
        assert!(!composter_hopper_can_insert(0, None));
        assert!(composter_hopper_can_extract(8));
        assert!(!composter_hopper_can_extract(7));
        assert_eq!(composter_comparator(7), 7);
        assert_eq!(composter_comparator(8), 8);
        // Legacy level-only helper agrees and caps at 7.
        assert_eq!(composter_add(6, 1.0, 0.0), 7);
        assert_eq!(composter_add(7, 1.0, 0.0), 7);
        assert_eq!(composter_add(8, 1.0, 0.0), 8);
    }

    #[test]
    fn bonemeal_crop_spending() {
        use velors_world::level::BedrockBonemealAction::*;
        let ctx = BonemealCtx::default();
        let grow = |name: &str, cur: i64, roll: i32| {
            bonemeal_use(&grown(name, "growth", cur), &ctx, 0.0, roll)
        };
        // Wheat: +2..=5 capped at 7, always spent + particles.
        assert_eq!(grow("minecraft:wheat", 0, 5),
                   BonemealOutcome::Spend {
                       action: Grow { state_key: "growth",
                                      new_value: 5 },
                       success: true });
        assert_eq!(grow("minecraft:wheat", 6, 5),
                   BonemealOutcome::Spend {
                       action: Grow { state_key: "growth",
                                      new_value: 7 },
                       success: true });
        assert!(grow("minecraft:wheat", 0, 2).particles());
        // Mature crop: Pass, meal kept (old code ate the click).
        assert_eq!(grow("minecraft:wheat", 7, 5),
                   BonemealOutcome::Pass);
        assert!(!grow("minecraft:wheat", 7, 5).spends());
        // Caps the old inline code got wrong: beetroot/nether
        // wart/sweet berry 3 (not 7/7/2), cocoa 2.
        assert_eq!(grow("minecraft:beetroots", 2, 5),
                   BonemealOutcome::Spend {
                       action: Grow { state_key: "growth",
                                      new_value: 3 },
                       success: true });
        // Beetroot increase (2..=5)/3 can be 0: still spent.
        assert_eq!(grow("minecraft:beetroots", 1, 2),
                   BonemealOutcome::Spend {
                       action: Grow { state_key: "growth",
                                      new_value: 1 },
                       success: true });
        assert_eq!(grow("minecraft:nether_wart", 3, 5),
                   BonemealOutcome::Pass);
        assert_eq!(grow("minecraft:sweet_berry_bush", 2, 5),
                   BonemealOutcome::Spend {
                       action: Grow { state_key: "growth",
                                      new_value: 3 },
                       success: true });
        assert_eq!(grow("minecraft:sweet_berry_bush", 3, 5),
                   BonemealOutcome::Pass);
        // Cocoa views carrying `age` write `age`, +1 only.
        assert_eq!(bonemeal_use(&grown("minecraft:cocoa", "age", 1),
                                &ctx, 0.0, 5),
                   BonemealOutcome::Spend {
                       action: Grow { state_key: "age",
                                      new_value: 2 },
                       success: true });
        // Stems cap at 7 like wheat.
        assert_eq!(grow("minecraft:melon_stem", 7, 5),
                   BonemealOutcome::Pass);
    }

    #[test]
    fn bonemeal_valid_target_spends_on_failed_roll() {
        use velors_world::level::BedrockBonemealAction::*;
        let ctx = BonemealCtx::default();
        // Sapling 45%: valid target spends even when it fails.
        let fail = bonemeal_use(&v("minecraft:oak_sapling"), &ctx,
                                0.99, 2);
        assert_eq!(fail, BonemealOutcome::Spend {
            action: GrowTree, success: false });
        assert!(fail.spends() && fail.particles());
        assert_eq!(bonemeal_use(&v("minecraft:oak_sapling"), &ctx,
                                0.44, 2),
                   BonemealOutcome::Spend { action: GrowTree,
                                            success: true });
        // No room to grow: not a valid target, meal kept.
        let blocked = BonemealCtx { tree_can_grow: false, ..ctx };
        assert_eq!(bonemeal_use(&v("minecraft:oak_sapling"),
                                &blocked, 0.0, 2),
                   BonemealOutcome::Pass);
        // `bamboo_sapling` routes through
        // `features::sapling_bonemeal_growth` to stamped
        // bamboo cells -- never generic `GrowTree` (the old
        // shadowing) nor `GrowColumn` -- and spends +
        // succeeds even on a failed 45% roll. Cells are
        // relative: one segment above the sapling.
        match bonemeal_use(&v("minecraft:bamboo_sapling"),
                           &ctx, 0.99, 2) {
            BonemealOutcome::Spend {
                action: StampBambooCells(cells),
                success: true,
            } => {
                // Exact stamp: one relative cell above,
                // small leaves / thin / stage 0, and no
                // extra properties; the sapling cell
                // itself is never in the stamp list.
                assert_eq!(cells.len(), 1);
                assert_eq!(cells[0].pos, (0, 1, 0));
                assert_eq!(cells[0].name, "minecraft:bamboo");
                assert_eq!(cells[0].properties.len(), 3);
                for prop in [("age_bit", "0"),
                             ("bamboo_leaf_size",
                              "small_leaves"),
                             ("bamboo_stalk_thickness",
                              "thin")] {
                    assert!(cells[0].properties
                                .contains(&prop),
                            "{prop:?}");
                }
            }
            other => panic!("bamboo_sapling: {other:?}"),
        }
        // Routing pin: bamboo stamp is not gated by the
        // generic tree arm's `tree_can_grow` (a generic
        // `_sapling` shadow would `Pass` here), while a
        // real tree sapling under the same ctx is `Pass`
        // (asserted above) and potted saplings are never
        // captured by the generic suffix arm at all.
        let no_tree = BonemealCtx {
            tree_can_grow: false, ..ctx };
        match bonemeal_use(&v("minecraft:bamboo_sapling"),
                           &no_tree, 0.99, 2) {
            BonemealOutcome::Spend {
                action: StampBambooCells(cells),
                success: true,
            } => {
                assert_eq!(cells.len(), 1);
                assert_eq!(cells[0].pos, (0, 1, 0));
                assert_eq!(cells[0].name,
                           "minecraft:bamboo");
            }
            other => panic!(
                "bamboo_sapling no-tree: {other:?}"),
        }
        for name in ["minecraft:potted_bamboo_sapling",
                     "minecraft:potted_oak_sapling"] {
            assert_eq!(bonemeal_use(&v(name), &ctx, 0.0, 2),
                       BonemealOutcome::Pass, "{name}");
        }
        // Covered above: `features` returns `None`, meal kept.
        let covered_above =
            BonemealCtx { above_air: false, ..ctx };
        assert_eq!(bonemeal_use(&v("minecraft:bamboo_sapling"),
                                &covered_above, 0.0, 2),
                   BonemealOutcome::Pass);
        // Azalea keeps the tree arm (not a `_sapling` target).
        assert_eq!(bonemeal_use(&v("minecraft:azalea"), &ctx,
                                0.44, 2),
                   BonemealOutcome::Spend { action: GrowTree,
                                            success: true });
        // Mushroom/fungus 40%.
        assert_eq!(bonemeal_use(&v("minecraft:red_mushroom"), &ctx,
                                0.41, 2),
                   BonemealOutcome::Spend { action: GrowMushroom,
                                            success: false });
        assert_eq!(bonemeal_use(&v("minecraft:crimson_fungus"),
                                &ctx, 0.39, 2),
                   BonemealOutcome::Spend { action: GrowMushroom,
                                            success: true });
        // Grass scatter: spent when above is air (even if the
        // server scatter then places nothing), Pass when covered.
        assert_eq!(bonemeal_use(&v("minecraft:grass_block"), &ctx,
                                0.99, 2),
                   BonemealOutcome::Spend { action: ScatterGrass,
                                            success: true });
        let covered = BonemealCtx { above_air: false, ..ctx };
        assert_eq!(bonemeal_use(&v("minecraft:grass_block"),
                                &covered, 0.0, 2),
                   BonemealOutcome::Pass);
        // Hanging propagule ages +1 to 4, then Pass.
        let hanging = grown("minecraft:mangrove_propagule",
                            "growth", 3).with_int("hanging", 1);
        assert_eq!(bonemeal_use(&hanging, &ctx, 0.99, 2),
                   BonemealOutcome::Spend {
                       action: Grow { state_key: "growth",
                                      new_value: 4 },
                       success: true });
        let ripe = grown("minecraft:mangrove_propagule",
                         "growth", 4).with_int("hanging", 1);
        assert_eq!(bonemeal_use(&ripe, &ctx, 0.0, 2),
                   BonemealOutcome::Pass);
    }

    #[test]
    fn bonemeal_non_targets_and_fallback() {
        use velors_world::level::BedrockBonemealAction::*;
        let ctx = BonemealCtx::default();
        // Not vanilla targets: meal kept, placement may proceed.
        for name in ["minecraft:sugar_cane", "minecraft:cactus",
                     "minecraft:tall_grass", "minecraft:stone",
                     "minecraft:oak_log", "minecraft:dirt"] {
            assert_eq!(bonemeal_use(&v(name), &ctx, 0.0, 5),
                       BonemealOutcome::Pass, "{name}");
        }
        // Spread / column / berries targets spend and succeed.
        assert_eq!(bonemeal_use(&v("minecraft:short_grass"), &ctx,
                                0.99, 2),
                   BonemealOutcome::Spend { action: Spread,
                                            success: true });
        assert_eq!(bonemeal_use(&v("minecraft:dandelion"), &ctx,
                                0.99, 2),
                   BonemealOutcome::Spend { action: Spread,
                                            success: true });
        assert_eq!(bonemeal_use(&v("minecraft:kelp"), &ctx,
                                0.99, 2),
                   BonemealOutcome::Spend { action: GrowColumn,
                                            success: true });
        assert_eq!(bonemeal_use(&v("minecraft:cave_vines"), &ctx,
                                0.99, 2),
                   BonemealOutcome::Spend { action: SetBerries,
                                            success: true });
        assert_eq!(bonemeal_use(
                       &v("minecraft:cave_vines_head_with_berries"),
                       &ctx, 0.0, 2),
                   BonemealOutcome::Pass);
        // Context-gated spread (sea pickle off coral) is Pass.
        let dry = BonemealCtx { spreadable: false, ..ctx };
        assert_eq!(bonemeal_use(&v("minecraft:sea_pickle"), &dry,
                                0.0, 2),
                   BonemealOutcome::Pass);
        // Water-plant fallback needs sturdy face AND full water.
        assert!(bonemeal_water_plant_spends(true, true));
        assert!(!bonemeal_water_plant_spends(true, false));
        assert!(!bonemeal_water_plant_spends(false, true));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    // Shared by the sibling test modules below (BH wave3
    // dedup: tests_bh_lane12's near-identical local `W` was
    // deleted in favour of this one).
    #[derive(Default)]
    pub(super) struct TestWorld {
        pub(super) blocks: HashMap<(i32, Pos), BlockView>,
        light: i32,
        block_light: Option<i32>,
        cold: bool,
        /// Unique per instance: two test worlds sharing one
        /// `LightCache` are different worlds (see
        /// `BlockWorld::light_world_id`).
        id: u64,
    }
    impl TestWorld {
        pub(super) fn new() -> Self {
            static NEXT_ID: std::sync::atomic::AtomicU64 =
                std::sync::atomic::AtomicU64::new(1);
            TestWorld {
                light: 15,
                id: NEXT_ID.fetch_add(
                    1, std::sync::atomic::Ordering::Relaxed),
                ..Default::default()
            }
        }
        pub(super) fn put(&mut self, pos: Pos, name: &str) {
            self.put_dim(0, pos, name);
        }
        fn put_dim(&mut self, dim: i32, pos: Pos, name: &str) {
            self.blocks.insert((dim, pos), BlockView::new(name));
        }
        fn putv(&mut self, pos: Pos, view: BlockView) {
            self.blocks.insert((0, pos), view);
        }
        pub(super) fn set_block_light(&mut self, v: i32) {
            self.block_light = Some(v);
        }
        pub(super) fn name(&self, pos: Pos) -> String {
            self.block(0, pos).name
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
        fn light(&self, _dim: i32, _pos: Pos) -> i32 { self.light }
        fn block_light(&self, _dim: i32, _pos: Pos) -> i32 {
            self.block_light.unwrap_or(self.light)
        }
        fn light_world_id(&self) -> u64 { self.id }
        fn is_cold(&self, _dim: i32, _pos: Pos) -> bool { self.cold }
    }

    fn run(engine: &mut BlockTickEngine, world: &mut TestWorld,
           ticks: u64) -> Vec<Effect> {
        let mut all = Vec::new();
        for t in 1..=ticks {
            all.extend(engine.tick(world, t, &TickCtx::default(), &[]));
        }
        all
    }

    #[test]
    fn support_pop_and_gravity() {
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(42);
        // Torch floating -> pops with drop.
        w.put((0, 64, 0), "minecraft:torch");
        e.on_block_changed(0, (0, 64, 0));
        let fx = run(&mut e, &mut w, 3);
        assert_eq!(w.name((0, 64, 0)), "minecraft:air");
        assert!(fx.iter().any(|f| matches!(f,
            Effect::Drop { item, .. } if item == "minecraft:torch")));
        // Sand over air falls; sand on stone stays.
        w.put((5, 64, 0), "minecraft:sand");
        w.put((6, 63, 0), "minecraft:stone");
        w.put((6, 64, 0), "minecraft:sand");
        e.on_block_changed(0, (5, 64, 0));
        e.on_block_changed(0, (6, 64, 0));
        let fx = run(&mut e, &mut w, 3);
        assert_eq!(w.name((5, 64, 0)), "minecraft:air");
        assert_eq!(w.name((6, 64, 0)), "minecraft:sand");
        assert!(fx.iter().any(|f| matches!(f,
            Effect::SpawnFalling { .. })));
        // Crop without farmland pops as seeds.
        w.putv((9, 64, 0), BlockView::new("minecraft:wheat")
            .with_int("growth", 2));
        e.on_block_changed(0, (9, 64, 0));
        let fx = run(&mut e, &mut w, 3);
        assert!(fx.iter().any(|f| matches!(f,
            Effect::Drop { item, .. }
            if item == "minecraft:wheat_seeds")));
    }

    #[test]
    fn pitcher_two_tall_and_torchflower_blooms() {
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(123);
        // Pitcher at growth 2 on wet farmland grows its
        // upper half at growth 3 (same growth, upper bit),
        // and the upper half survives neighbour updates
        // instead of popping for lack of farmland below it.
        w.putv((0, 63, 0), BlockView::new("minecraft:farmland")
            .with_int("moisturized_amount", 7));
        w.putv((0, 64, 0),
               BlockView::new("minecraft:pitcher_crop")
                   .with_int("growth", 2)
                   .with_int("upper_block_bit", 0));
        for _ in 0..2000 {
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut Vec::new());
            if w.block(0, (0, 64, 0)).int("growth", 0) >= 3 {
                break;
            }
        }
        let lower = w.block(0, (0, 64, 0));
        assert!(lower.int("growth", 0) >= 3,
                "pitcher never grew: {:?}", lower);
        let upper = w.block(0, (0, 65, 0));
        assert_eq!(upper.name, "minecraft:pitcher_crop");
        assert_eq!(upper.int("growth", -1),
                   lower.int("growth", -2));
        assert!(upper.boolean("upper_block_bit", false));
        assert!(can_survive(&w, 0, (0, 65, 0), &upper));
        assert!(pop_drops(&upper).is_empty());
        assert_eq!(pop_drops(&lower),
                   vec![("minecraft:pitcher_pod".into(), 1)]);
        e.on_block_changed(0, (0, 65, 0));
        run(&mut e, &mut w, 3);
        assert_eq!(w.name((0, 65, 0)), "minecraft:pitcher_crop");
        // A pre-fix / bonemeal-matured single cell at
        // growth 4 repairs its missing upper half.
        w.putv((4, 63, 0), BlockView::new("minecraft:farmland")
            .with_int("moisturized_amount", 7));
        w.putv((4, 64, 0),
               BlockView::new("minecraft:pitcher_crop")
                   .with_int("growth", 4));
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (4, 64, 0), &mut Vec::new());
        assert_eq!(w.name((4, 65, 0)), "minecraft:pitcher_crop");
        assert_eq!(w.block(0, (4, 65, 0)).int("growth", -1), 4);
        // Torchflower: max growth 2 blooms into the flower,
        // whether reached by random tick or already there
        // (bonemeal state write); dry farmland under the
        // flower does not revert.
        assert_eq!(crop_max_growth("torchflower_crop"), Some(2));
        w.putv((8, 63, 0), BlockView::new("minecraft:farmland")
            .with_int("moisturized_amount", 0));
        w.putv((8, 64, 0),
               BlockView::new("minecraft:torchflower_crop")
                   .with_int("growth", 2));
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (8, 64, 0), &mut Vec::new());
        assert_eq!(w.name((8, 64, 0)), "minecraft:torchflower");
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (8, 63, 0), &mut Vec::new());
        assert_eq!(w.name((8, 63, 0)), "minecraft:farmland");
        w.putv((12, 63, 0), BlockView::new("minecraft:farmland")
            .with_int("moisturized_amount", 7));
        w.putv((12, 64, 0),
               BlockView::new("minecraft:torchflower_crop")
                   .with_int("growth", 1));
        for _ in 0..2000 {
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (12, 64, 0), &mut Vec::new());
            if w.name((12, 64, 0)) == "minecraft:torchflower" {
                break;
            }
        }
        assert_eq!(w.name((12, 64, 0)), "minecraft:torchflower");
    }

    #[test]
    fn water_flows_and_makes_source() {
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        for x in -3..=3 {
            for z in -3..=3 {
                w.put((x, 63, z), "minecraft:stone");
            }
        }
        w.put((0, 64, 0), "minecraft:water");
        e.on_block_changed(0, (0, 64, 0));
        run(&mut e, &mut w, 30);
        // Spread at least 2 cells with decaying depth.
        assert_eq!(w.name((1, 64, 0)), "minecraft:flowing_water");
        assert_eq!(w.block(0, (1, 64, 0)).int("liquid_depth", -1), 1);
        assert_eq!(w.name((3, 64, 0)), "minecraft:flowing_water");
        // Two sources + floor -> middle becomes source.
        let mut w2 = TestWorld::new();
        let mut e2 = BlockTickEngine::new(7);
        for x in -2..=2 { w2.put((x, 63, 0), "minecraft:stone"); }
        w2.put((-1, 64, 0), "minecraft:water");
        w2.put((1, 64, 0), "minecraft:water");
        w2.putv((0, 64, 0), fluid_view(FluidKind::Water, 1, false));
        e2.on_block_changed(0, (0, 64, 0));
        run(&mut e2, &mut w2, 10);
        assert_eq!(w2.name((0, 64, 0)), "minecraft:water");
        // Removing the source recedes the flow.
        w.set_block(0, (0, 64, 0), &BlockView::air());
        e.on_block_changed(0, (0, 64, 0));
        run(&mut e, &mut w, 200);
        assert_eq!(w.name((1, 64, 0)), "minecraft:air");
    }

    #[test]
    fn lava_water_interactions() {
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(9);
        for x in -2..=2 {
            for z in -2..=2 { w.put((x, 63, z), "minecraft:stone"); }
        }
        w.put((0, 64, 0), "minecraft:lava");
        w.put((1, 64, 0), "minecraft:water");
        e.on_block_changed(0, (0, 64, 0));
        run(&mut e, &mut w, 40);
        assert_eq!(w.name((0, 64, 0)), "minecraft:obsidian");
    }

    #[test]
    fn fire_spreads_and_burns_out() {
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(1234);
        // Planks floor, fire on top: should spread or consume.
        for x in -2..=2 {
            for z in -2..=2 { w.put((x, 63, z), "minecraft:oak_planks"); }
        }
        w.put((0, 64, 0), "minecraft:fire");
        e.on_block_changed(0, (0, 64, 0));
        run(&mut e, &mut w, 600);
        let remaining_planks = (-2..=2).flat_map(|x| (-2..=2)
            .map(move |z| (x, z)))
            .filter(|(x, z)| w.name((*x, 63, *z))
                == "minecraft:oak_planks").count();
        assert!(remaining_planks < 25,
            "fire did nothing: {} planks left", remaining_planks);
        // Fire on stone burns out.
        let mut w2 = TestWorld::new();
        let mut e2 = BlockTickEngine::new(5);
        w2.put((0, 63, 0), "minecraft:stone");
        w2.put((0, 64, 0), "minecraft:fire");
        e2.on_block_changed(0, (0, 64, 0));
        run(&mut e2, &mut w2, 600);
        assert_eq!(w2.name((0, 64, 0)), "minecraft:air");
        // dofiretick off: fire stays.
        let mut w3 = TestWorld::new();
        let mut e3 = BlockTickEngine::new(5);
        e3.config.do_fire_tick = false;
        w3.put((0, 63, 0), "minecraft:stone");
        w3.put((0, 64, 0), "minecraft:fire");
        e3.on_block_changed(0, (0, 64, 0));
        run(&mut e3, &mut w3, 100);
        assert_eq!(w3.name((0, 64, 0)), "minecraft:fire");
    }

    #[test]
    fn random_tick_growth_decay_melt_hydrate() {
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(99);
        // Wheat on wet farmland grows eventually.
        w.putv((0, 63, 0), BlockView::new("minecraft:farmland")
            .with_int("moisturized_amount", 7));
        w.putv((0, 64, 0), BlockView::new("minecraft:wheat")
            .with_int("growth", 0));
        w.put((2, 63, 0), "minecraft:water");
        for _ in 0..400 {
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut Vec::new());
        }
        assert!(w.block(0, (0, 64, 0)).int("growth", 0) > 0);
        // Farmland near water hydrates to 7.
        w.putv((5, 63, 0), BlockView::new("minecraft:farmland")
            .with_int("moisturized_amount", 0));
        w.put((6, 63, 0), "minecraft:water");
        e.random_tick(&mut w, 0, &TickCtx::default(), 0, (5, 63, 0),
                      &mut Vec::new());
        assert_eq!(w.block(0, (5, 63, 0))
            .int("moisturized_amount", 0), 7);
        // Leaves without log decay; persistent leaves don't.
        w.putv((10, 64, 0), BlockView::new("minecraft:oak_leaves")
            .with_int("persistent_bit", 0));
        w.putv((12, 64, 0), BlockView::new("minecraft:oak_leaves")
            .with_int("persistent_bit", 1));
        for _ in 0..100 {
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (10, 64, 0), &mut Vec::new());
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (12, 64, 0), &mut Vec::new());
        }
        assert_eq!(w.name((10, 64, 0)), "minecraft:air");
        assert_eq!(w.name((12, 64, 0)), "minecraft:oak_leaves");
        // Ice melts in bright light, water freezes when cold+dark.
        w.put((20, 64, 0), "minecraft:ice");
        e.random_tick(&mut w, 0, &TickCtx::default(), 0, (20, 64, 0),
                      &mut Vec::new());
        assert_eq!(w.name((20, 64, 0)), "minecraft:water");
        w.light = 5;
        w.cold = true;
        e.random_tick(&mut w, 0, &TickCtx::default(), 0, (20, 64, 0),
                      &mut Vec::new());
        assert_eq!(w.name((20, 64, 0)), "minecraft:ice");
        // Sapling ages then asks for a tree.
        w.light = 15;
        w.put((30, 63, 0), "minecraft:dirt");
        w.putv((30, 64, 0), BlockView::new("minecraft:oak_sapling")
            .with_int("age_bit", 0));
        let mut grew = false;
        for _ in 0..200 {
            let mut fx = Vec::new();
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (30, 64, 0), &mut fx);
            if fx.iter().any(|f| matches!(f, Effect::GrowTree { .. })) {
                grew = true;
                break;
            }
        }
        assert!(grew);
    }

    #[test]
    fn rail_connection_shapes() {
        // Straight NS, curve SE, ascending east, powered rail no curve.
        assert_eq!(rail_direction("rail",
            [true, true, false, false], [false; 4], 1), 0);
        assert_eq!(rail_direction("rail",
            [false, true, false, true], [false; 4], 0), 6);
        assert_eq!(rail_direction("rail",
            [true, false, true, false], [false; 4], 0), 8);
        assert_eq!(rail_direction("golden_rail",
            [false, true, false, true], [false; 4], 0), 0);
        assert_eq!(rail_direction("rail",
            [false, false, true, true],
            [false, false, false, true], 1), 2);
        assert_eq!(rail_direction("rail",
            [false; 4], [false; 4], 1), 1);
    }


    #[test]
    fn systems_072_block_tick() {
        // Water does not destroy a waterloggable door, but washes
        // away redstone wire with a drop.
        assert!(is_waterloggable("oak_door"));
        assert!(is_water_breakable("redstone_wire"));
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(3);
        for x in -3..=3 {
            for z in -3..=3 { w.put((x, 63, z), "minecraft:stone"); }
        }
        w.put((0, 64, 0), "minecraft:water");
        w.put((1, 64, 0), "minecraft:redstone_wire");
        w.put((0, 64, 1), "minecraft:oak_door");
        e.on_block_changed(0, (0, 64, 0));
        let fx = run(&mut e, &mut w, 20);
        assert_eq!(w.name((0, 64, 1)), "minecraft:oak_door");
        assert!(fx.iter().any(|f| matches!(f,
            Effect::Drop { item, .. } if item == "minecraft:redstone")));

        // Bubble columns: magma drags down, soul sand pushes up,
        // removing the base reverts to water.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(4);
        w.put((0, 63, 0), "minecraft:magma");
        w.put((0, 64, 0), "minecraft:water");
        w.put((0, 65, 0), "minecraft:water");
        w.put((2, 63, 0), "minecraft:soul_sand");
        w.put((2, 64, 0), "minecraft:water");
        e.on_block_changed(0, (0, 63, 0));
        e.on_block_changed(0, (2, 63, 0));
        run(&mut e, &mut w, 3);
        assert_eq!(w.name((0, 65, 0)), "minecraft:bubble_column");
        assert!(w.block(0, (0, 64, 0)).boolean("drag_down", false));
        assert_eq!(w.name((2, 64, 0)), "minecraft:bubble_column");
        assert!(!w.block(0, (2, 64, 0)).boolean("drag_down", true));
        w.set_block(0, (0, 63, 0), &BlockView::new("minecraft:stone"));
        e.on_block_changed(0, (0, 63, 0));
        run(&mut e, &mut w, 3);
        assert_eq!(w.name((0, 64, 0)), "minecraft:water");

        // Leaf BFS: log behind stone does not support leaves;
        // log through leaves within 4 does.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(11);
        w.putv((0, 64, 0), BlockView::new("minecraft:oak_leaves")
            .with_int("persistent_bit", 0));
        w.put((1, 64, 0), "minecraft:stone");
        w.put((2, 64, 0), "minecraft:oak_log");
        for _ in 0..100 {
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut Vec::new());
        }
        assert_eq!(w.name((0, 64, 0)), "minecraft:air");
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(11);
        for x in 0..=3 {
            w.putv((x, 64, 0), BlockView::new("minecraft:oak_leaves")
                .with_int("persistent_bit", 0));
        }
        w.put((4, 64, 0), "minecraft:oak_log");
        for _ in 0..100 {
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut Vec::new());
        }
        assert_eq!(w.name((0, 64, 0)), "minecraft:oak_leaves");

        // Coral block dies out of water.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(13);
        w.put((0, 64, 0), "minecraft:tube_coral_block");
        for _ in 0..200 {
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut Vec::new());
            if w.name((0, 64, 0)) != "minecraft:tube_coral_block" {
                break;
            }
        }
        assert_eq!(w.name((0, 64, 0)), "minecraft:dead_tube_coral_block");

        // Scheduled export/import round-trip.
        let mut e = BlockTickEngine::new(1);
        e.schedule(100, 0, (1, 64, 2), 5, TickKind::Fluid, 0);
        e.schedule(100, 1, (3, 70, 4), 9, TickKind::Custom(7), 7);
        let exported = e.export_scheduled();
        let mut e2 = BlockTickEngine::new(2);
        e2.import_scheduled(&exported);
        assert_eq!(e2.export_scheduled(), exported);
    }

    #[test]
    fn scheduled_dedupe_and_order() {
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(1);
        e.schedule(0, 0, (0, 64, 0), 5, TickKind::Custom(1), 1);
        e.schedule(0, 0, (0, 64, 0), 5, TickKind::Custom(1), 1);
        e.schedule(0, 0, (1, 64, 0), 3, TickKind::Custom(2), 2);
        assert_eq!(e.pending_scheduled(), 2);
        let fx = run(&mut e, &mut w, 10);
        let payloads: Vec<i32> = fx.iter().filter_map(|f| match f {
            Effect::Custom { payload, .. } => Some(*payload),
            _ => None,
        }).collect();
        assert_eq!(payloads, vec![2, 1]);
    }

    #[test]
    fn bh_borrowed_short_name_paths_unchanged() {
        // Regression for the allocation-free short-name
        // borrow in `neighbor_update` / `random_tick` (was
        // `view.short().to_string()` per call): every arm
        // that matched on the owned copy must behave
        // identically on the borrowed slice.
        // Neighbour arm: concrete powder hardens next to
        // water (trimmed name), leaves arm a decay tick.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(3);
        w.put((0, 63, 0), "minecraft:stone");
        w.put((0, 64, 0), "minecraft:black_concrete_powder");
        w.put((1, 64, 0), "minecraft:water");
        e.on_block_changed(0, (1, 64, 0));
        e.tick(&mut w, 1, &TickCtx::default(), &[]);
        assert_eq!(w.name((0, 64, 0)),
                   "minecraft:black_concrete");
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(3);
        w.put((0, 64, 0), "minecraft:oak_leaves");
        e.on_block_changed(0, (0, 64, 0));
        e.tick(&mut w, 1, &TickCtx::default(), &[]);
        assert!(e.pending_scheduled() >= 1,
                "leaf decay tick armed");
        // Random-tick arms: lit ore unlights (trimmed
        // name), covered nylium reverts (above-cell name).
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(1);
        let mut fx = Vec::new();
        w.put((0, 64, 0), "minecraft:lit_deepslate_redstone_ore");
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (0, 64, 0), &mut fx);
        assert_eq!(w.name((0, 64, 0)),
                   "minecraft:deepslate_redstone_ore");
        w.put((2, 64, 0), "minecraft:warped_nylium");
        w.put((2, 65, 0), "minecraft:stone");
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (2, 64, 0), &mut fx);
        assert_eq!(w.name((2, 64, 0)), "minecraft:netherrack");
    }

    #[test]
    fn bh_random_tick_velors_rates() {
        // Lit redstone ore decays deterministically; dry
        // unplanted farmland reverts; reeds age deterministically.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 64, 0), "minecraft:lit_redstone_ore");
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (0, 64, 0), &mut Vec::new());
        assert_eq!(w.name((0, 64, 0)), "minecraft:redstone_ore");
        w.putv((2, 63, 0), BlockView::new("minecraft:farmland")
            .with_int("moisturized_amount", 0));
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (2, 63, 0), &mut Vec::new());
        assert_eq!(w.name((2, 63, 0)), "minecraft:dirt");
        w.put((4, 63, 0), "minecraft:dirt");
        w.putv((4, 64, 0), BlockView::new("minecraft:reeds")
            .with_int("age", 14));
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (4, 64, 0), &mut Vec::new());
        assert_eq!(w.block(0, (4, 64, 0)).int("age", 0), 15);
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (4, 64, 0), &mut Vec::new());
        assert_eq!(w.name((4, 65, 0)), "minecraft:reeds");
        // Leaves 6 steps from a log survive; 7 decay at once.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(8);
        for x in 0..=5 {
            w.putv((x, 64, 0), BlockView::new("minecraft:oak_leaves")
                .with_int("persistent_bit", 0));
        }
        w.put((6, 64, 0), "minecraft:oak_log");
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (0, 64, 0), &mut Vec::new());
        assert_eq!(w.name((0, 64, 0)), "minecraft:oak_leaves");
        w.put((6, 64, 0), "minecraft:stone");
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (0, 64, 0), &mut Vec::new());
        assert_eq!(w.name((0, 64, 0)), "minecraft:air");
        // Fluid decisions delegate to vendored Velors.
        let lava = FluidInfo { kind: FluidKind::Lava,
                               level: 4, falling: false };
        assert!(fluid_can_be_replaced_with(
            &lava, FluidKind::Water, false));
        assert!(fluid_randomly_ticks(FluidKind::Lava));
        assert!(!fluid_randomly_ticks(FluidKind::Water));
        assert_eq!(fluid_drip_particle(FluidKind::Lava),
                   "minecraft:lava_drip_particle");
    }

    #[test]
    fn bh_cactus_no_flower_1_21_50() {
        // `cactus_flower` is 1.21.70; on this 1.21.50
        // target a cactus at age 8 (the old flowering
        // point, 0.1 / 0.25 at height 3) must place
        // nothing above itself and simply age to 9,
        // whatever the seed. Segment growth at age 15
        // below height 3 is unchanged.
        for seed in 0..200u64 {
            for height in [1i32, 3] {
                let mut w = TestWorld::new();
                let mut e = BlockTickEngine::new(seed);
                w.put((0, 63, 0), "minecraft:sand");
                for y in 0..height {
                    w.putv((0, 64 + y, 0),
                        BlockView::new("minecraft:cactus")
                            .with_int("age", 8));
                }
                let top = 64 + height - 1;
                e.random_tick(&mut w, 0, &TickCtx::default(),
                              0, (0, top, 0), &mut Vec::new());
                assert_eq!(w.name((0, top + 1, 0)),
                           "minecraft:air",
                           "seed {seed} height {height}");
                assert_eq!(w.block(0, (0, top, 0))
                               .int("age", 0), 9);
            }
        }
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(3);
        w.put((0, 63, 0), "minecraft:sand");
        w.putv((0, 64, 0), BlockView::new("minecraft:cactus")
            .with_int("age", 15));
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (0, 64, 0), &mut Vec::new());
        assert_eq!(w.name((0, 65, 0)), "minecraft:cactus");
        assert_eq!(w.block(0, (0, 64, 0)).int("age", 0), 0);
    }

    #[test]
    fn bh_copper_oxidation_velors_neighbour_rule() {
        // copper_next naming, incl. the copper_block special
        // case and waxed/oxidized having no next stage.
        assert_eq!(copper_next_name("copper_block").as_deref(),
                   Some("exposed_copper"));
        assert_eq!(copper_next_name("exposed_cut_copper").as_deref(),
                   Some("weathered_cut_copper"));
        assert_eq!(copper_next_name("weathered_copper_bulb")
                       .as_deref(),
                   Some("oxidized_copper_bulb"));
        assert_eq!(copper_next_name("oxidized_copper"), None);
        // Real Bedrock waxed plain copper (waxed_copper_block
        // is Java-only and does not exist in the registry).
        assert_eq!(copper_next_name("waxed_copper"), None);
        assert_eq!(copper_weather_stage("copper_ore"), None);
        assert_eq!(copper_weather_stage("raw_copper_block"), None);
        // Isolated copper_block oxidizes to exposed_copper
        // (real random_tick caller path, not the helper).
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(11);
        w.put((0, 64, 0), "minecraft:copper_block");
        for _ in 0..2000 {
            if w.name((0, 64, 0)) != "minecraft:copper_block" {
                break;
            }
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut Vec::new());
        }
        assert_eq!(w.name((0, 64, 0)), "minecraft:exposed_copper");
        // A less-oxidized neighbour within Manhattan 4
        // aborts oxidation outright (Velors: return), so
        // weathered beside exposed never advances; the
        // same block beside only waxed copper (not
        // WeatheringCopper) does.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(12);
        w.put((0, 64, 0), "minecraft:weathered_copper");
        w.put((4, 64, 0), "minecraft:exposed_copper");
        for _ in 0..2000 {
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut Vec::new());
        }
        assert_eq!(w.name((0, 64, 0)),
                   "minecraft:weathered_copper");
        w.put((4, 64, 0), "minecraft:waxed_exposed_copper");
        for _ in 0..2000 {
            if w.name((0, 64, 0))
                != "minecraft:weathered_copper" {
                break;
            }
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut Vec::new());
        }
        assert_eq!(w.name((0, 64, 0)),
                   "minecraft:oxidized_copper");
    }

    #[test]
    fn bh_fluid_delays_slope_and_falling_canonical() {
        let water = fluid_view(FluidKind::Water, 0, false);
        let lava = fluid_view(FluidKind::Lava, 0, false);
        assert_eq!(fluid_delay(&water, 0), 5);
        assert_eq!(fluid_delay(&water, 1), 5);
        assert_eq!(fluid_delay(&lava, 0), 30);
        assert_eq!(fluid_delay(&lava, 1), 10);
        assert_eq!(fluid_delay(&lava, 2), 30);
        assert_eq!(fluid_slope_distance(FluidKind::Water, 0), 4);
        assert_eq!(fluid_slope_distance(FluidKind::Lava, 0), 2);
        assert_eq!(fluid_slope_distance(FluidKind::Lava, 1), 4);
        // Falling is canonical depth 8 / amount 8, spreads at 1.
        let falling = fluid_view(FluidKind::Water, 1, true);
        assert_eq!(falling.int("liquid_depth", -1), 8);
        let info = fluid_info(&falling).unwrap();
        assert!(info.falling && info.level == 1);
        assert_eq!(fluid_amount(&info), 8);
        assert_eq!(info.velors().amount(), 8);
        // Block ticks drain before fluid ticks due the same tick.
        assert_eq!(TickKind::Fire.priority(), TickPriority::High);
        assert_eq!(TickKind::Fluid.priority(), TickPriority::Normal);
        assert_eq!(velors_world::level::bedrock_gravity_delay("sand"),
                   Some(2));
        assert_eq!(
            velors_world::level::bedrock_gravity_delay("dragon_egg"),
            Some(5));
    }

    #[test]
    fn bh_fluid_level_recomputes_from_neighbours() {
        // Strengthening: level 7 beside level 2 (amount 6)
        // becomes amount 5 / level 3 on its tick, not stuck at 7.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        for x in -3..=3 {
            for z in -3..=3 { w.put((x, 63, z), "minecraft:stone"); }
        }
        w.putv((-1, 64, 0), fluid_view(FluidKind::Water, 2, false));
        w.putv((0, 64, 0), fluid_view(FluidKind::Water, 7, false));
        e.on_block_changed(0, (0, 64, 0));
        run(&mut e, &mut w, 6);
        assert_eq!(w.block(0, (0, 64, 0)).int("liquid_depth", -1), 3);
        // Receding lava uses dropOff 2: level 3 (amount 5) fed
        // only by level 5 (amount 3) drops to amount 1 / level 7.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        for x in -3..=3 {
            for z in -3..=3 { w.put((x, 63, z), "minecraft:stone"); }
        }
        w.putv((-1, 64, 0), fluid_view(FluidKind::Lava, 5, false));
        w.putv((0, 64, 0), fluid_view(FluidKind::Lava, 3, false));
        e.on_block_changed(0, (0, 64, 0));
        run(&mut e, &mut w, 31);
        assert_eq!(w.block(0, (0, 64, 0)).int("liquid_depth", -1), 7);
        // Source formation needs a solid or WATER-source floor:
        // a lava source below does not count.
        let mut w = TestWorld::new();
        for x in -1..=1 { w.put((x, 63, 0), "minecraft:stone"); }
        w.put((0, 63, 0), "minecraft:lava");
        w.put((-1, 64, 0), "minecraft:water");
        w.put((1, 64, 0), "minecraft:water");
        let info = FluidInfo { kind: FluidKind::Water, level: 1,
                               falling: false };
        let new = new_liquid(&w, 0, (0, 64, 0), &info).unwrap();
        assert!(!new.is_source());
    }

    #[test]
    fn bh_lava_interactions_basalt_and_side_contact() {
        // Basalt: lava over soul soil beside blue ice, resolved
        // on neighbour update, not after the 30t lava delay.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(9);
        w.put((0, 63, 0), "minecraft:soul_soil");
        w.put((0, 64, 0), "minecraft:lava");
        w.put((1, 64, 0), "minecraft:blue_ice");
        e.on_block_changed(0, (0, 64, 0));
        run(&mut e, &mut w, 1);
        assert_eq!(w.name((0, 64, 0)), "minecraft:basalt");
        // Flowing lava over soul soil touching WATER is
        // cobblestone, never basalt.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(9);
        w.put((0, 63, 0), "minecraft:soul_soil");
        w.putv((0, 64, 0), fluid_view(FluidKind::Lava, 1, false));
        w.put((1, 63, 0), "minecraft:stone");
        w.put((1, 64, 0), "minecraft:water");
        e.on_block_changed(0, (0, 64, 0));
        run(&mut e, &mut w, 1);
        assert_eq!(w.name((0, 64, 0)), "minecraft:cobblestone");
        assert_eq!(w.name((1, 64, 0)), "minecraft:water");
    }

    #[test]
    fn bh_slope_search_respects_lava_distance() {
        // Hole 3 cells east: water (distance 4) seeks it,
        // overworld lava (distance 2) spreads all open sides.
        let mut w = TestWorld::new();
        for x in -4..=2 {
            for z in -4..=4 {
                w.put((x, 63, z), "minecraft:stone");
                // Same floor in the Nether (dim 1): `put` alone
                // only fills dim 0, leaving dim 1 empty so every
                // side looks like a hole at distance 1.
                w.put_dim(1, (x, 63, z), "minecraft:stone");
            }
        }
        let water = FluidInfo { kind: FluidKind::Water, level: 0,
                                falling: false };
        assert_eq!(slope_dirs(&w, 0, (0, 64, 0), &water),
                   vec![(1, 0, 0)]);
        let lava = FluidInfo { kind: FluidKind::Lava, level: 0,
                               falling: false };
        assert_eq!(slope_dirs(&w, 0, (0, 64, 0), &lava).len(), 4);
        assert_eq!(slope_dirs(&w, 1, (0, 64, 0), &lava),
                   vec![(1, 0, 0)]);
    }

    #[test]
    fn bh_gravity_and_fire_scheduled_delays() {
        // Sand falls on its scheduled tick (neighbour update at
        // t=1, fall due t=3), not instantly.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(42);
        w.put((0, 64, 0), "minecraft:sand");
        e.on_block_changed(0, (0, 64, 0));
        e.tick(&mut w, 1, &TickCtx::default(), &[]);
        assert_eq!(w.name((0, 64, 0)), "minecraft:sand");
        e.tick(&mut w, 2, &TickCtx::default(), &[]);
        assert_eq!(w.name((0, 64, 0)), "minecraft:sand");
        let fx = e.tick(&mut w, 3, &TickCtx::default(), &[]);
        assert_eq!(w.name((0, 64, 0)), "minecraft:air");
        assert!(fx.iter().any(|f| matches!(f,
            Effect::SpawnFalling { .. })));
        // Fire's first tick is 30+rand(10) out.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(42);
        w.put((0, 63, 0), "minecraft:stone");
        w.put((0, 64, 0), "minecraft:fire");
        e.on_block_changed(0, (0, 64, 0));
        e.tick(&mut w, 1, &TickCtx::default(), &[]);
        let fire_due = e.export_scheduled().iter()
            .find(|(_, _, pos, code, _)| *pos == (0, 64, 0)
                && *code == 1)
            .map(|(due, ..)| *due).unwrap();
        assert!((31..=40).contains(&fire_due), "due {fire_due}");
        // Lava rising level: getSpreadDelay is 30 or 120 (4x),
        // never for falling/water.
        let old = FluidInfo { kind: FluidKind::Lava, level: 5,
                              falling: false };
        let new = FluidInfo { kind: FluidKind::Lava, level: 3,
                              falling: false };
        let mut saw_quad = false;
        for seed in 0..40 {
            let mut e = BlockTickEngine::new(seed);
            let d = e.fluid_spread_delay(0, &old, &new, false);
            assert!(d == 30 || d == 120, "delay {d}");
            saw_quad |= d == 120;
        }
        assert!(saw_quad);
        let mut e = BlockTickEngine::new(1);
        let falling = FluidInfo { falling: true, ..old };
        assert_eq!(e.fluid_spread_delay(0, &falling, &new, false), 30);
        // Lava under lava is full height in both states, so a
        // rising own amount never quadruples.
        assert_eq!(e.fluid_spread_delay(0, &old, &new, true), 30);
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A: Bedrock cauldron contents (W24), conduit (W37),
// pointed dripstone (W30), campfire/eyeblossom details (W25/W02).
// Pure state machines. Cauldron honesty (see CAULDRON_MAX_LEVEL
// docs): LOCAL Bedrock rules, not Velors-copied, and
// CauldronState is not wired into server.rs::try_cauldron yet
// (that inline subset is what runs live); do not claim the
// full machine live or Velors-synced.
// ---------------------------------------------------------------------------

/// What a Bedrock cauldron holds. `Potion` stores the Bedrock
/// potion_type aux + form item so bottles/arrows round-trip it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CauldronFluid {
    Empty,
    Water,
    /// Dyed water, packed RGB (0xRRGGBB).
    DyedWater(u32),
    /// (potion item name, potion_type aux)
    Potion(String, u32),
    Lava,
    PowderSnow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CauldronState {
    pub fluid: CauldronFluid,
    /// 0..=6 (Bedrock scale).
    pub level: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CauldronOutcome {
    /// Nothing happened; held item unchanged.
    None,
    /// Held item becomes this (name, aux). `Cow` so the
    /// common static item names cost no allocation (BH
    /// wave5); only scooping a stored potion clones its
    /// owned item name.
    ReplaceHeld(Cow<'static, str>, u32),
    /// Mixing incompatible fluids: cauldron empties with an
    /// explosion animation/sound (no block damage in vanilla).
    Exploded,
}

impl CauldronOutcome {
    /// Borrowed held-item replacement `(name, aux)`, if any
    /// -- the coordinator applies it without cloning the
    /// outcome (BH wave5 wire contract step 4).
    pub fn held(&self) -> Option<(&str, u32)> {
        match self {
            CauldronOutcome::ReplaceHeld(name, aux) => {
                Some((name.as_ref(), *aux))
            }
            _ => None,
        }
    }
    pub fn is_explosion(&self) -> bool {
        matches!(self, CauldronOutcome::Exploded)
    }
    /// Whether anything happened at all (`None` = leave
    /// inventory, block and plugin events untouched).
    pub fn changed(&self) -> bool {
        !matches!(self, CauldronOutcome::None)
    }
}

impl CauldronState {
    pub fn empty() -> Self {
        Self { fluid: CauldronFluid::Empty, level: 0 }
    }
    fn set(&mut self, fluid: CauldronFluid, level: i32) {
        self.level = level.clamp(0, CAULDRON_MAX_LEVEL);
        self.fluid = if self.level == 0 {
            CauldronFluid::Empty
        } else {
            fluid
        };
    }
    /// Change only the level, keeping the fluid (emptying at
    /// 0). Allocation-free: the old `let f = self.fluid
    /// .clone(); self.set(f, n)` shape cloned a potion's
    /// owned item name on every scoop/dye/tip/drip.
    fn set_level(&mut self, level: i32) {
        self.level = level.clamp(0, CAULDRON_MAX_LEVEL);
        if self.level == 0 {
            self.fluid = CauldronFluid::Empty;
        }
    }
    /// BH wave5 wire adapter, read side: Bedrock block
    /// states (`fill_level` 0..=6, `cauldron_liquid`
    /// 0=water, 1=lava, 2=powder snow -- the encoding
    /// `server.rs::try_cauldron` already writes) ->
    /// [`CauldronState`]. `None` on out-of-range input
    /// (corrupt/foreign state must not invent contents);
    /// level 0 is Empty whatever stale liquid value the
    /// block still carries. Dyed/potion contents cannot be
    /// recovered from block states -- see the wire-or-delete
    /// contract on [`CAULDRON_MAX_LEVEL`].
    pub fn from_bedrock_states(fill_level: i64,
                               cauldron_liquid: i64)
        -> Option<Self>
    {
        if !(0..=CAULDRON_MAX_LEVEL as i64).contains(&fill_level)
        {
            return None;
        }
        let fluid = match cauldron_liquid {
            0 => CauldronFluid::Water,
            1 => CauldronFluid::Lava,
            2 => CauldronFluid::PowderSnow,
            _ => return None,
        };
        let mut state = Self::empty();
        state.set(fluid, fill_level as i32);
        Some(state)
    }
    /// BH wave5 wire adapter, write side: `Some((fill_level,
    /// cauldron_liquid))` for Empty/Water/Lava/PowderSnow,
    /// `None` for DyedWater/Potion, which need a persisted
    /// sidecar -- never downgrade them to plain water here.
    pub fn to_bedrock_states(&self) -> Option<(i64, i64)> {
        let liquid = match self.fluid {
            CauldronFluid::Empty => return Some((0, 0)),
            CauldronFluid::Water => 0,
            CauldronFluid::Lava => 1,
            CauldronFluid::PowderSnow => 2,
            CauldronFluid::DyedWater(_)
            | CauldronFluid::Potion(_, _) => return None,
        };
        Some((self.level as i64, liquid))
    }
    /// Whether block states alone can persist this state.
    pub fn is_block_state_representable(&self) -> bool {
        self.to_bedrock_states().is_some()
    }
    pub fn comparator(&self) -> i32 {
        cauldron_comparator(
            self.level,
            self.fluid == CauldronFluid::Lava,
        )
    }

    /// Bucket interaction. Returns the bucket the player ends with.
    pub fn use_bucket(&mut self, held: &str) -> CauldronOutcome {
        let out = |n: &'static str| {
            CauldronOutcome::ReplaceHeld(Cow::Borrowed(n), 0)
        };
        match short_name(held) {
            "water_bucket" => match &self.fluid {
                // Full plain water: nothing changes, so the
                // bucket is not spent (vanilla does nothing;
                // `server.rs::plan_cauldron` carried a guard
                // for exactly this -- the refusal belongs to
                // this single owner, like lava-into-lava and
                // powder-snow-into-powder-snow below). Partial
                // water still fills and dyed water still
                // resets to plain, even when full.
                CauldronFluid::Water
                    if self.level >= CAULDRON_MAX_LEVEL =>
                {
                    CauldronOutcome::None
                }
                CauldronFluid::Empty | CauldronFluid::Water
                | CauldronFluid::DyedWater(_) => {
                    // Adding plain water resets dye colour.
                    self.set(CauldronFluid::Water, CAULDRON_MAX_LEVEL);
                    out("minecraft:bucket")
                }
                _ => {
                    self.set(CauldronFluid::Empty, 0);
                    CauldronOutcome::Exploded
                }
            },
            "lava_bucket" => match &self.fluid {
                CauldronFluid::Empty => {
                    self.set(CauldronFluid::Lava, CAULDRON_MAX_LEVEL);
                    out("minecraft:bucket")
                }
                CauldronFluid::Lava => CauldronOutcome::None,
                _ => {
                    self.set(CauldronFluid::Empty, 0);
                    CauldronOutcome::Exploded
                }
            },
            "powder_snow_bucket" => match &self.fluid {
                CauldronFluid::Empty => {
                    self.set(CauldronFluid::PowderSnow, CAULDRON_MAX_LEVEL);
                    out("minecraft:bucket")
                }
                _ => CauldronOutcome::None,
            },
            "bucket" => {
                if self.level < CAULDRON_MAX_LEVEL {
                    return CauldronOutcome::None;
                }
                let filled = match &self.fluid {
                    // Velors `Fluid.getBucket` via
                    // `fluid_bucket_item`, not a local string.
                    CauldronFluid::Water
                    | CauldronFluid::DyedWater(_) => {
                        fluid_bucket_item(FluidKind::Water)
                    }
                    CauldronFluid::Lava => {
                        fluid_bucket_item(FluidKind::Lava)
                    }
                    CauldronFluid::PowderSnow => {
                        "minecraft:powder_snow_bucket"
                    }
                    _ => return CauldronOutcome::None,
                };
                self.set(CauldronFluid::Empty, 0);
                out(filled)
            }
            _ => CauldronOutcome::None,
        }
    }

    /// Bottle interaction: glass bottle scoops (-2), water/potion
    /// bottle pours (+2). `held_aux` is the potion_type aux.
    pub fn use_bottle(
        &mut self,
        held: &str,
        held_aux: u32,
    ) -> CauldronOutcome {
        match short_name(held) {
            "glass_bottle" => {
                let Some(level) = cauldron_bottle_fill(self.level)
                else {
                    return CauldronOutcome::None;
                };
                let got = match &self.fluid {
                    CauldronFluid::Water
                    | CauldronFluid::DyedWater(_) => {
                        (Cow::Borrowed("minecraft:potion"), 0)
                    }
                    CauldronFluid::Potion(item, aux) => {
                        (Cow::Owned(item.clone()), *aux)
                    }
                    _ => return CauldronOutcome::None,
                };
                self.set_level(level);
                CauldronOutcome::ReplaceHeld(got.0, got.1)
            }
            "potion" | "splash_potion" | "lingering_potion" => {
                let pouring_water = short_name(held) == "potion"
                    && held_aux == 0;
                if pouring_water {
                    return match &self.fluid {
                        CauldronFluid::Empty
                        | CauldronFluid::Water
                        | CauldronFluid::DyedWater(_) => {
                            match cauldron_bottle_empty(self.level) {
                                Some(level) => {
                                    self.set(
                                        CauldronFluid::Water,
                                        level,
                                    );
                                    CauldronOutcome::ReplaceHeld(
                                        Cow::Borrowed(
                                            "minecraft:glass_bottle",
                                        ),
                                        0,
                                    )
                                }
                                None => CauldronOutcome::None,
                            }
                        }
                        _ => {
                            self.set(CauldronFluid::Empty, 0);
                            CauldronOutcome::Exploded
                        }
                    };
                }
                // Potion bottle: same potion stacks, different
                // fluid explodes and empties (Bedrock rule).
                match &self.fluid {
                    CauldronFluid::Empty => {
                        self.set(
                            CauldronFluid::Potion(
                                held.to_string(),
                                held_aux,
                            ),
                            2,
                        );
                        CauldronOutcome::ReplaceHeld(
                            Cow::Borrowed("minecraft:glass_bottle"),
                            0,
                        )
                    }
                    CauldronFluid::Potion(item, aux)
                        if item == held && *aux == held_aux =>
                    {
                        match cauldron_bottle_empty(self.level) {
                            Some(level) => {
                                self.set_level(level);
                                CauldronOutcome::ReplaceHeld(
                                    Cow::Borrowed(
                                        "minecraft:glass_bottle",
                                    ),
                                    0,
                                )
                            }
                            None => CauldronOutcome::None,
                        }
                    }
                    _ => {
                        self.set(CauldronFluid::Empty, 0);
                        CauldronOutcome::Exploded
                    }
                }
            }
            _ => CauldronOutcome::None,
        }
    }

    /// Add a dye (packed RGB) to water: colours it, mixing with any
    /// existing colour by the exact vanilla dye-mix (channel
    /// average rescaled by average-max / max-average), owned by
    /// `velors_core::color::mix_dye_colors`; the former local
    /// plain-average approximation is deleted.
    #[cfg(test)]
    pub fn add_dye(&mut self, rgb: u32) -> bool {
        match &self.fluid {
            CauldronFluid::Water if self.level > 0 => {
                self.fluid = CauldronFluid::DyedWater(rgb);
                true
            }
            CauldronFluid::DyedWater(cur) => {
                let mixed = velors_core::color::mix_dye_colors(
                    &[*cur, rgb])
                    .expect("two dye colours always mix");
                self.fluid = CauldronFluid::DyedWater(mixed);
                true
            }
            _ => false,
        }
    }

    /// Dye a leather/horse/wolf armor piece in dyed water (-2
    /// levels). Returns the colour to stamp on the item.
    pub fn dye_armor(&mut self) -> Option<u32> {
        if let CauldronFluid::DyedWater(rgb) = self.fluid {
            if self.level >= 2 {
                self.set_level(self.level - 2);
                return Some(rgb);
            }
        }
        None
    }

    /// Wash dyed leather/banner top layer/shulker box in plain
    /// water (-2 levels, the Bedrock equivalent of Java's 1-of-3).
    pub fn wash(&mut self) -> bool {
        if self.fluid == CauldronFluid::Water && self.level >= 2 {
            self.set(CauldronFluid::Water, self.level - 2);
            true
        } else {
            false
        }
    }

    /// Tip arrows in a potion cauldron (Bedrock exclusive): 16
    /// arrows per level, but the bottom half (levels 1-3) counts
    /// as a single level, so a full cauldron tips 64. Returns
    /// (arrows tipped, potion aux) — tipped-arrow duration is 1/8
    /// of the potion (items::potion_duration_ticks).
    pub fn tip_arrows(&mut self, arrows: i32) -> Option<(i32, u32)> {
        let aux = match &self.fluid {
            CauldronFluid::Potion(_, aux) => *aux,
            _ => return None,
        };
        if arrows <= 0 || self.level <= 0 {
            return None;
        }
        let effective = (self.level - 2).max(1);
        let tipped = arrows.min(effective * 16);
        let used = (tipped + 15) / 16;
        if used >= effective {
            self.set(CauldronFluid::Empty, 0);
        } else {
            self.set_level(self.level - used);
        }
        Some((tipped, aux))
    }

    /// One drip from pointed dripstone above (or rain/snowfall
    /// collection): +1 level of the matching fluid. Lava drips
    /// only into empty/lava; water drips reset dye like a bottle.
    pub fn drip(&mut self, fluid: &CauldronFluid) -> bool {
        if self.level >= CAULDRON_MAX_LEVEL {
            return false;
        }
        match (&self.fluid, fluid) {
            // Only real drip/collection fluids start a fill:
            // `Empty` here used to write level 1 with fluid
            // Empty (an inconsistent state `set` cannot
            // normalise, since it only empties at level 0),
            // and dyed/potion contents never arrive by drip.
            (CauldronFluid::Empty, CauldronFluid::Water) => {
                self.set(CauldronFluid::Water, 1);
                true
            }
            (CauldronFluid::Empty, CauldronFluid::Lava) => {
                self.set(CauldronFluid::Lava, 1);
                true
            }
            (
                CauldronFluid::Empty,
                CauldronFluid::PowderSnow,
            ) => {
                self.set(CauldronFluid::PowderSnow, 1);
                true
            }
            (CauldronFluid::Water, CauldronFluid::Water)
            | (CauldronFluid::DyedWater(_), CauldronFluid::Water) => {
                self.set(CauldronFluid::Water, self.level + 1);
                true
            }
            (CauldronFluid::Lava, CauldronFluid::Lava)
            | (
                CauldronFluid::PowderSnow,
                CauldronFluid::PowderSnow,
            ) => {
                self.set_level(self.level + 1);
                true
            }
            _ => false,
        }
    }
}

// --- Conduit (W37) -------------------------------------------------

/// The 42 activation-frame offsets: three 5x5 open squares, one
/// per axis plane through the conduit.
pub fn conduit_frame_offsets() -> Vec<(i32, i32, i32)> {
    let mut out: Vec<(i32, i32, i32)> = Vec::new();
    for a in -2i32..=2 {
        for b in -2i32..=2 {
            if a.abs() != 2 && b.abs() != 2 {
                continue;
            }
            for cell in [(a, b, 0), (a, 0, b), (0, a, b)] {
                if !out.contains(&cell) {
                    out.push(cell);
                }
            }
        }
    }
    out
}

pub fn is_conduit_frame_block(block_name: &str) -> bool {
    matches!(
        short_name(block_name),
        "prismarine" | "prismarine_bricks" | "dark_prismarine"
            | "sea_lantern"
    )
}

/// Conduit Power radius: needs the 3x3x3 water volume AND >= 16
/// frame blocks; radius = 16 * floor(frame/7), max 96 at 42.
/// 0 = inactive.
pub fn conduit_radius(frame_blocks: i32, water_surrounded: bool) -> i32 {
    if !water_surrounded || frame_blocks < 16 {
        0
    } else {
        ((frame_blocks.min(42) / 7) * 16).min(96)
    }
}

/// Full 42-block frame also attacks hostiles in water/rain within
/// 8 blocks: 4 magic damage every 40 ticks. Effect refresh is
/// every 40 ticks with a 260-tick (13 s) duration.
pub const CONDUIT_ATTACK_RANGE: f64 = 8.0;
pub const CONDUIT_ATTACK_DAMAGE: f64 = 4.0;
pub const CONDUIT_REFRESH_TICKS: u64 = 40;
pub const CONDUIT_EFFECT_TICKS: i64 = 260;
pub fn conduit_attacks(frame_blocks: i32, water_surrounded: bool) -> bool {
    water_surrounded && frame_blocks >= 42
}

// --- Pointed dripstone / campfire / eyeblossom ---------------------

/// Falling stalactite damage: 2 per block fallen, capped at 40
/// (falling onto a stalagmite is in player::fall_damage_amount).
pub fn dripstone_fall_damage(fall_blocks: f64) -> i32 {
    if fall_blocks <= 0.0 {
        0
    } else {
        ((fall_blocks * 2.0).ceil() as i32).min(40)
    }
}

/// Campfire cook time 30 s; signal smoke (hay bale below) rises
/// ~24 blocks vs ~10 for a normal campfire.
pub const CAMPFIRE_COOK_TICKS: u64 = 600;
pub fn campfire_smoke_height(hay_bale_below: bool) -> i32 {
    if hay_bale_below { 24 } else { 10 }
}

/// Eyeblossom state: open at night (12541..=23458, the window beds
/// allow sleep in), closed by day, via
/// `velors_world::level::bedrock_eyeblossom_open` — the single owner;
/// the local window copy is deleted. Open eyeblossom poisons bees
/// that touch it for 1.25 s and its stew blinds (Bedrock 7 s);
/// closed eyeblossom stew nauseates (7 s) — see
/// crafting::suspicious_stew_effect.
pub fn eyeblossom_open(time_of_day: i32) -> bool {
    velors_world::level::bedrock_eyeblossom_open(i64::from(time_of_day))
}
pub const EYEBLOSSOM_BEE_POISON_TICKS: i64 = 25;

#[cfg(all(test, feature = "core-tests"))]
mod tests_072_wave2_cauldron_conduit {
    use super::*;

    #[test]
    fn bedrock_cauldron_levels() {
        let mut c = CauldronState::empty();
        // Three potion bottles fill it (2 levels each).
        for want in [2, 4, 6] {
            assert_eq!(
                c.use_bottle("minecraft:potion", 25),
                CauldronOutcome::ReplaceHeld(
                    "minecraft:glass_bottle".into(),
                    0
                )
            );
            assert_eq!(c.level, want);
        }
        // Full: another bottle refused, bucket refused (potion).
        assert_eq!(
            c.use_bottle("minecraft:potion", 25),
            CauldronOutcome::None
        );
        assert_eq!(c.use_bucket("minecraft:bucket"), CauldronOutcome::None);
        // Tip a full stack: 64 arrows, cauldron empties.
        assert_eq!(c.tip_arrows(64), Some((64, 25)));
        assert_eq!(c.level, 0);
        // One bottle in (2 levels) still tips 16 (bottom-half rule).
        c.use_bottle("minecraft:splash_potion", 25);
        assert_eq!(c.tip_arrows(64), Some((16, 25)));
        assert_eq!(c.level, 0);
        // Mixing fluids explodes and empties.
        c.use_bucket("minecraft:water_bucket");
        assert_eq!(c.level, 6);
        assert_eq!(
            c.use_bottle("minecraft:potion", 25),
            CauldronOutcome::Exploded
        );
        assert_eq!(c.level, 0);
        // Bottle cannot take the last single level (drip to 1).
        assert!(c.drip(&CauldronFluid::Water));
        assert_eq!(c.level, 1);
        assert_eq!(
            c.use_bottle("minecraft:glass_bottle", 0),
            CauldronOutcome::None
        );
        assert!(c.drip(&CauldronFluid::Water));
        assert_eq!(
            c.use_bottle("minecraft:glass_bottle", 0),
            CauldronOutcome::ReplaceHeld("minecraft:potion".into(), 0)
        );
        assert_eq!(c.level, 0);
    }

    #[test]
    fn dyed_water_and_wash() {
        let mut c = CauldronState::empty();
        c.use_bucket("minecraft:water_bucket");
        assert!(c.add_dye(0xff0000));
        assert!(c.add_dye(0x0000ff));
        // Exact vanilla dye-mix (average + brightness
        // rescale, velors-core color): pure red + pure blue
        // is magenta, not the plain average 0x7f007f; dyeing
        // armor costs 2 levels.
        assert_eq!(c.dye_armor(), Some(0xff00ff));
        assert_eq!(c.level, 4);
        // Plain water bucket resets colour.
        c.use_bucket("minecraft:water_bucket");
        assert_eq!(c.fluid, CauldronFluid::Water);
        assert!(c.wash());
        assert_eq!(c.level, 4);
        assert_eq!(c.comparator(), 2);
        // Lava comparator is 3; lava drip only into lava/empty.
        let mut l = CauldronState::empty();
        assert!(l.drip(&CauldronFluid::Lava));
        assert_eq!(l.comparator(), 3);
        assert!(!l.drip(&CauldronFluid::Water));
    }

    #[test]
    fn bh_cauldron_full_water_bucket_and_empty_drip() {
        // Full plain water + water bucket: refused, bucket
        // kept, state untouched (the server guard for this
        // is now redundant, not load-bearing).
        let mut c = CauldronState::from_bedrock_states(6, 0)
            .unwrap();
        assert_eq!(
            c.use_bucket("minecraft:water_bucket"),
            CauldronOutcome::None
        );
        assert_eq!(c.fluid, CauldronFluid::Water);
        assert_eq!(c.level, 6);
        // Partial water still fills; full dyed water still
        // resets to plain.
        let mut c = CauldronState::from_bedrock_states(3, 0)
            .unwrap();
        assert_eq!(
            c.use_bucket("minecraft:water_bucket").held(),
            Some(("minecraft:bucket", 0))
        );
        assert_eq!(c.level, 6);
        assert!(c.add_dye(0xff0000));
        assert_eq!(
            c.use_bucket("minecraft:water_bucket").held(),
            Some(("minecraft:bucket", 0))
        );
        assert_eq!(c.fluid, CauldronFluid::Water);
        assert_eq!(c.level, 6);
        // An Empty (or dyed/potion) "drip" starts no fill
        // and leaves no Empty-with-level state behind.
        let mut c = CauldronState::empty();
        assert!(!c.drip(&CauldronFluid::Empty));
        assert!(!c.drip(&CauldronFluid::DyedWater(0xff0000)));
        assert!(!c.drip(&CauldronFluid::Potion(
            "minecraft:potion".into(), 25)));
        assert_eq!(c, CauldronState::empty());
        assert!(c.drip(&CauldronFluid::PowderSnow));
        assert_eq!(c.level, 1);
    }

    #[test]
    fn bh_wave5_cauldron_wire_adapter() {
        // Round-trip every block-state-representable fluid.
        for (fill, liquid, fluid) in [
            (6, 0, CauldronFluid::Water),
            (3, 1, CauldronFluid::Lava),
            (2, 2, CauldronFluid::PowderSnow),
        ] {
            let c = CauldronState::from_bedrock_states(
                fill, liquid).unwrap();
            assert_eq!(c.fluid, fluid);
            assert_eq!(c.level, fill as i32);
            assert!(c.is_block_state_representable());
            assert_eq!(c.to_bedrock_states(),
                       Some((fill, liquid)));
        }
        // Level 0 is Empty even with a stale liquid value;
        // out-of-range input is refused, not invented.
        let c = CauldronState::from_bedrock_states(0, 1)
            .unwrap();
        assert_eq!(c.fluid, CauldronFluid::Empty);
        assert_eq!(c.to_bedrock_states(), Some((0, 0)));
        assert_eq!(CauldronState::from_bedrock_states(7, 0),
                   None);
        assert_eq!(CauldronState::from_bedrock_states(-1, 0),
                   None);
        assert_eq!(CauldronState::from_bedrock_states(3, 3),
                   None);
        // Dyed/potion contents need the sidecar: no silent
        // downgrade to water on write-back.
        let mut c = CauldronState::empty();
        c.use_bucket("minecraft:water_bucket");
        assert!(c.add_dye(0xff0000));
        assert_eq!(c.to_bedrock_states(), None);
        assert!(!c.is_block_state_representable());
        let mut c = CauldronState::empty();
        c.use_bottle("minecraft:potion", 25);
        assert_eq!(c.to_bedrock_states(), None);
        // Wire flow end to end: states in, one interaction,
        // states + borrowed held item out.
        let mut c = CauldronState::from_bedrock_states(6, 0)
            .unwrap();
        let out = c.use_bottle("minecraft:glass_bottle", 0);
        assert!(out.changed() && !out.is_explosion());
        assert_eq!(out.held(), Some(("minecraft:potion", 0)));
        assert_eq!(c.to_bedrock_states(), Some((4, 0)));
        let out = c.use_bucket("minecraft:lava_bucket");
        assert!(out.is_explosion() && out.held().is_none());
        assert_eq!(c.to_bedrock_states(), Some((0, 0)));
        assert!(!CauldronOutcome::None.changed());
    }

    #[test]
    fn conduit_frame_math() {
        assert_eq!(conduit_frame_offsets().len(), 42);
        assert!(is_conduit_frame_block("minecraft:sea_lantern"));
        assert!(!is_conduit_frame_block("minecraft:prismarine_stairs"));
        assert_eq!(conduit_radius(15, true), 0);
        assert_eq!(conduit_radius(16, true), 32);
        assert_eq!(conduit_radius(20, true), 32);
        assert_eq!(conduit_radius(21, true), 48);
        assert_eq!(conduit_radius(28, true), 64);
        assert_eq!(conduit_radius(35, true), 80);
        assert_eq!(conduit_radius(42, true), 96);
        assert_eq!(conduit_radius(42, false), 0);
        assert!(conduit_attacks(42, true));
        assert!(!conduit_attacks(41, true));
        assert_eq!(dripstone_fall_damage(3.0), 6);
        assert_eq!(dripstone_fall_damage(100.0), 40);
        assert_eq!(campfire_smoke_height(true), 24);
        assert!(eyeblossom_open(18000));
        assert!(!eyeblossom_open(6000));
    }
}

// ---------------------------------------------------------------------------
// BH-lane12 (2026-12-15): Velors fluids/fire/growth/light completion.
// Source read first: velors-rust crates/velors-world/src/level/
// {fluids.rs (1287 lines), tick.rs fire_tick/lava_random_tick/
// random_tick_block, growth.rs}. LGPL-3.0-or-later, same licence;
// logic/tables adapted to Bedrock names/states, not verbatim Java-
// shaped transplant. Coordinator hooks are noted per section.
// ---------------------------------------------------------------------------

/// Fluid height via Velors `FluidState::height_at` directly
/// (BH-laneM): own height is amount/9 (source 8/9); a same-family
/// fluid above (`fed_from_above`) makes it full height 1.0, as in
/// Velors/Java -- the old rewrite capped that case at 8/9.
pub fn fluid_height(info: &FluidInfo, fed_from_above: bool) -> f32 {
    struct Above(velors_world::fluid::FluidState);
    impl velors_world::fluid::FluidHeightWorld for Above {
        type Error = std::convert::Infallible;
        fn fluid(
            &mut self,
            _position: [i32; 3],
        ) -> Result<velors_world::fluid::FluidState, Self::Error> {
            Ok(self.0)
        }
        fn sturdy_down(
            &mut self,
            _position: [i32; 3],
        ) -> Result<bool, Self::Error> {
            Ok(false)
        }
    }
    let state = info.velors();
    let above = if fed_from_above {
        state
    } else {
        velors_world::fluid::FluidState::EMPTY
    };
    state
        .height_at(&mut Above(above), [0, 0, 0])
        .unwrap_or_else(|never| match never {})
}

/// Velors `fluid_can_be_replaced_with`: water is only replaced by a
/// different fluid flowing DOWN into it; lava is replaced by water
/// once its height reaches 4/9 (level <= 4). `down` = flow direction
/// of `other` is downward.
pub fn fluid_can_be_replaced_with(fluid: &FluidInfo, other: FluidKind,
                                  down: bool) -> bool {
    // Direct vendored Velors decision; Bedrock boundary only
    // maps kind/direction in.
    let other_state = FluidInfo {
        kind: other, level: 0, falling: false,
    }.velors();
    velors_world::level::fluid_can_be_replaced_with(
        fluid.velors(), other_state.kind(),
        if down { Direction::Down } else { Direction::Up },
        || fluid_height(fluid, false))
}

/// Velors `fluid_explosion_resistance`: any fluid cell is 100.
pub fn fluid_explosion_resistance(view: &BlockView) -> f32 {
    match fluid_info(view) {
        Some(info) => velors_world::level::fluid_explosion_resistance(
            info.velors().kind()),
        None => velors_world::level::fluid_explosion_resistance(
            velors_world::fluid::FluidKind::Empty),
    }
}

/// Velors `fluid_randomly_ticks`: only lava random-ticks (ignition).
pub fn fluid_randomly_ticks(kind: FluidKind) -> bool {
    let info = FluidInfo { kind, level: 0, falling: false };
    velors_world::level::fluid_randomly_ticks(info.velors().kind())
}

/// Velors `fluid_drip_particle` (Bedrock particle ids).
pub fn fluid_drip_particle(kind: FluidKind) -> &'static str {
    // Vendored Velors decides whether/what drips; the id is
    // translated to the Bedrock particle name at the boundary.
    let info = FluidInfo { kind, level: 0, falling: false };
    match velors_world::level::fluid_drip_particle(
        info.velors().kind()) {
        Some("minecraft:dripping_lava") =>
            "minecraft:lava_drip_particle",
        _ => "minecraft:water_drip_particle",
    }
}

impl BlockTickEngine {
    /// Velors `lava_random_tick` (fluids.rs:916): lava ignites
    /// flammable blocks around/above it. `passes = rand(3)`; >0 walks
    /// up diagonally igniting the first air cell touching flammable,
    /// 0 tries 3 same-level cells and ignites above flammable ones.
    /// Gated by dofiretick (Velors can_spread_fire_around).
    pub fn lava_random_tick(&mut self, world: &mut dyn BlockWorld,
                            now: u64, dim: i32, pos: Pos,
                            effects: &mut Vec<Effect>) {
        if !self.config.do_fire_tick { return; }
        let passes = self.rng.below(3);
        if passes > 0 {
            let mut test = pos;
            for _ in 0..passes {
                test = (test.0 + self.rng.below(3) - 1, test.1 + 1,
                        test.2 + self.rng.below(3) - 1);
                let v = world.block(dim, test);
                if v.is_air() {
                    let touches = DIRS6.iter().any(|d| {
                        is_flammable(world.block(dim, add(test, *d))
                            .short())
                    });
                    if touches {
                        self.ignite(world, now, dim, test, 0);
                        return;
                    }
                } else if is_solid_name(v.short())
                    && !is_flammable(v.short()) {
                    // Velors lava_fire_spread tag blocks stop the walk.
                    return;
                }
            }
        } else {
            for _ in 0..3 {
                let test = (pos.0 + self.rng.below(3) - 1, pos.1,
                            pos.2 + self.rng.below(3) - 1);
                let above = add(test, (0, 1, 0));
                if world.block(dim, above).is_air()
                    && is_flammable(world.block(dim, test).short()) {
                    self.ignite(world, now, dim, above, 0);
                }
            }
        }
        let _ = effects;
    }

    /// Place fire (soul fire on soul soil/sand) + schedule its tick.
    pub fn ignite(&mut self, world: &mut dyn BlockWorld, now: u64,
                  dim: i32, pos: Pos, age: i32) {
        let below = world.block(dim, add(pos, (0, -1, 0)));
        let name = if matches!(below.short(), "soul_soil" | "soul_sand") {
            "minecraft:soul_fire"
        } else {
            "minecraft:fire"
        };
        world.set_block(dim, pos, &BlockView::new(name)
            .with_int("age", age.clamp(0, 15) as i64));
        let delay = 30 + self.rng.below(10) as u64;
        self.schedule(now, dim, pos, delay, TickKind::Fire, 0);
        self.on_block_changed(dim, pos);
    }
}

// ---------------------------------------------------------------------------
// BH-lane12 growth completion (Velors tick.rs random_tick_block arms
// that were missing here: BuddingAmethyst, Vine, Nylium, cave/twisting/
// weeping vines, Speleothem, Eyeblossom). Crops/saplings/leaves/ice/
// snow/grass/column/copper/coral/mushroom/chorus/turtle/farmland were
// already present above.
// ---------------------------------------------------------------------------

/// Pure amethyst growth decision (Velors
/// `budding_amethyst_tick`, Bedrock states): air / water source
/// -> small bud with `minecraft:block_face` = growth direction;
/// an existing stage advances only if its `block_face` equals
/// the growth direction (missing state = registry default
/// `up`; an unrecognised stored value never matches). Cluster
/// is the cap. The returned view carries ONLY `block_face`:
/// buds have no Bedrock waterlogged state and an unknown key
/// would default the runtime hash, dropping the facing.
fn amethyst_growth(view: &BlockView, dir: Pos) -> Option<BlockView> {
    use velors_world::level::states::direction_name;
    let facing = direction_name(pos_dir(dir)?);
    let stages = ["small_amethyst_bud", "medium_amethyst_bud",
                  "large_amethyst_bud", "amethyst_cluster"];
    let next = if view.is_air()
        || fluid_info(view).map(|f| f.is_source()
            && f.kind == FluidKind::Water).unwrap_or(false) {
        stages[0]
    } else {
        let i = stages.iter().position(|s| *s == view.short())?;
        if i >= 3
            || view.string("minecraft:block_face").unwrap_or("up")
                != facing {
            return None;
        }
        stages[i + 1]
    };
    Some(BlockView::new(&format!("minecraft:{next}"))
        .with_str("minecraft:block_face", facing))
}

impl BlockTickEngine {
    /// Velors `budding_amethyst_tick`: 1/5, random face; air or a
    /// water source grows a small bud facing along the growth
    /// direction, existing bud stages advance small -> medium ->
    /// large -> cluster only when their facing equals that
    /// direction (facing preserved). Bedrock facing state is
    /// `minecraft:block_face`; no waterlogged state is written
    /// (registry has none for buds and the cell has no second
    /// liquid layer -- see the file-header amethyst note).
    fn amethyst_tick(&mut self, world: &mut dyn BlockWorld,
                     dim: i32, pos: Pos) {
        if self.rng.below(5) != 0 { return; }
        let d = DIRS6[self.rng.below(6) as usize];
        let np = add(pos, d);
        let v = world.block(dim, np);
        if let Some(next) = amethyst_growth(&v, d) {
            world.set_block(dim, np, &next);
            self.on_block_changed(dim, np);
        }
    }

    /// Velors `vine_random_tick` (simplified state model: Bedrock
    /// vine_direction bits are not tracked here, so spread is
    /// cell-to-cell): 1/4, random direction; sideways into air next
    /// to a solid, or down into air (hanging), bounded by a
    /// 5x5x5 density cap like vanilla vine_can_spread.
    fn vine_tick(&mut self, world: &mut dyn BlockWorld,
                 dim: i32, pos: Pos, _view: &BlockView) {
        if self.rng.below(4) != 0 { return; }
        // Density cap: the verdict is lost at the fifth
        // vine, so stop there instead of block-reading
        // the whole 9x3x9 box (243 allocating clones).
        // The scan writes nothing and draws no RNG, and
        // the capped return precedes the direction draw
        // exactly as before, so outcomes are unchanged.
        let mut count = 0;
        for dx in -4..=4 { for dy in -1..=1 { for dz in -4..=4 {
            if world.block(dim, (pos.0 + dx, pos.1 + dy, pos.2 + dz))
                .short() == "vine" {
                count += 1;
                if count >= 5 { return; }
            }
        } } }
        let d = DIRS6[self.rng.below(6) as usize];
        if d == (0, 1, 0) { return; }
        let np = add(pos, d);
        if !world.block(dim, np).is_air() { return; }
        let supported = d == (0, -1, 0)
            || DIRS4.iter().any(|s| {
                world.is_solid(dim, add(np, *s))
            });
        if supported {
            world.set_block(dim, np,
                &BlockView::new("minecraft:vine"));
            self.on_block_changed(dim, np);
        }
    }

    /// Cave vines grow down (11% per random tick, vanilla
    /// grow_probability 0.11) and regrow glow berries on the head.
    fn cave_vine_tick(&mut self, world: &mut dyn BlockWorld,
                      dim: i32, pos: Pos, view: &BlockView) {
        let below = add(pos, (0, -1, 0));
        if world.block(dim, below).is_air() && self.rng.chance(0.11) {
            world.set_block(dim, below,
                &BlockView::new("minecraft:cave_vines"));
            self.on_block_changed(dim, below);
            return;
        }
        if view.short() == "cave_vines" && self.rng.chance(0.11) {
            world.set_block(dim, pos, &BlockView::new(
                "minecraft:cave_vines_head_with_berries"));
            self.on_block_changed(dim, pos);
        }
    }

    /// Twisting vines grow up, weeping vines grow down; vanilla
    /// grow_probability 0.1, max column 26 (age cap is coordinator
    /// state; column length is measured here).
    fn column_vine_tick(&mut self, world: &mut dyn BlockWorld,
                        dim: i32, pos: Pos, view: &BlockView) {
        if !self.rng.chance(0.1) { return; }
        let s = view.short();
        let dir = if s == "twisting_vines" { 1 } else { -1 };
        // Only the tip grows.
        if world.block(dim, add(pos, (0, dir, 0))).short() == s {
            return;
        }
        let mut len = 1;
        let mut cur = pos;
        while world.block(dim, add(cur, (0, -dir, 0))).short() == s
            && len < 26 {
            len += 1;
            cur = add(cur, (0, -dir, 0));
        }
        if len >= 26 { return; }
        let np = add(pos, (0, dir, 0));
        if world.block(dim, np).is_air() {
            world.set_block(dim, np, &view.clone());
            self.on_block_changed(dim, np);
        }
    }

    /// Level speleothem (growth + cauldron/mud fluid
    /// transfer): single owner
    /// `live48::speleothem::speleothem_level_random_tick`
    /// (harmonised Velors level logic). This adapter only
    /// reads Bedrock cells, stamps writes, notifies, and
    /// schedules the cauldron drip tick.
    fn speleothem_level_tick(&mut self,
                             world: &mut dyn BlockWorld,
                             now: u64, dim: i32, pos: Pos) {
        use crate::live48::speleothem::{
            speleothem_level_random_tick, LevelSpeleothemCell,
        };
        use velors_core::position::BlockPos;
        let cell = |p: BlockPos| {
            let p = (p.x, p.y, p.z);
            let view = world.block(dim, p);
            LevelSpeleothemCell {
                name: view.short().to_string(),
                hanging: view.int("hanging", 0) != 0,
                thickness: view.string("dripstone_thickness")
                    .map(str::to_string),
                fill_level: view.int("fill_level", 0),
                cauldron_liquid: view.int("cauldron_liquid", 0),
                solid: world.is_solid(dim, p),
            }
        };
        let rng = std::cell::RefCell::new(&mut self.rng);
        let out = speleothem_level_random_tick(
            &cell, BlockPos::new(pos.0, pos.1, pos.2), dim == 1,
            &mut || rng.borrow_mut().velors().next_float(),
            &mut || rng.borrow_mut().velors().next_boolean(),
        );
        drop(rng);
        if let Some((cauldron, delay)) = out.schedule_cauldron {
            self.schedule(now, dim, (cauldron.x, cauldron.y, cauldron.z),
                          delay,
                          TickKind::CauldronDrip, 0);
        }
        self.apply_speleothem_level(world, dim, out);
    }

    /// Scheduled cauldron drip receipt, single owner
    /// `live48::speleothem::speleothem_level_cauldron_tick`.
    fn cauldron_drip_tick(&mut self,
                          world: &mut dyn BlockWorld,
                          dim: i32, pos: Pos) {
        use crate::live48::speleothem::{
            speleothem_level_cauldron_tick,
            LevelSpeleothemCell,
        };
        use velors_core::position::BlockPos;
        let cell = |p: BlockPos| {
            let p = (p.x, p.y, p.z);
            let view = world.block(dim, p);
            LevelSpeleothemCell {
                name: view.short().to_string(),
                hanging: view.int("hanging", 0) != 0,
                thickness: view.string("dripstone_thickness")
                    .map(str::to_string),
                fill_level: view.int("fill_level", 0),
                cauldron_liquid: view.int("cauldron_liquid", 0),
                solid: world.is_solid(dim, p),
            }
        };
        let out = speleothem_level_cauldron_tick(
            &cell, BlockPos::new(pos.0, pos.1, pos.2), dim == 1);
        self.apply_speleothem_level(world, dim, out);
    }

    fn apply_speleothem_level(
        &mut self, world: &mut dyn BlockWorld, dim: i32,
        out: crate::live48::speleothem::LevelSpeleothemOutcome,
    ) {
        use crate::live48::speleothem::LevelSpeleothemWrite;
        for (pos, write) in out.writes {
            let view = match write {
                LevelSpeleothemWrite::Pointed {
                    hanging, thickness } =>
                    BlockView::new("minecraft:pointed_dripstone")
                        .with_str("dripstone_thickness", thickness)
                        .with_int("hanging", i64::from(hanging)),
                LevelSpeleothemWrite::Block(name) =>
                    BlockView::new(name),
                LevelSpeleothemWrite::Cauldron {
                    fill_level, cauldron_liquid } =>
                    BlockView::new("minecraft:cauldron")
                        .with_int("fill_level", fill_level)
                        .with_int("cauldron_liquid",
                                  cauldron_liquid),
            };
            let pos = (pos.x, pos.y, pos.z);
            world.set_block(dim, pos, &view);
            self.on_block_changed(dim, pos);
        }
    }
}

// ---------------------------------------------------------------------------
// BH-lane12 light engine. Velors keeps light in its chunk layer
// (velors-world chunk.rs block_light/sky accessors + registry
// emission/dampening facts, read in tick.rs ice/snow/crop gates);
// velors had only the BlockWorld::light trait stub (default 15), so
// every light gate above was effectively always-bright unless the
// coordinator supplied real data. This is the missing engine:
// Bedrock 1.21.50 emission/opacity tables + BFS propagation the
// coordinator can run per section and serve through light().
// ---------------------------------------------------------------------------

/// Block-light emission 0..=15 (Bedrock values). State-dependent
/// cases read the view: lit furnace/campfire/candle count, redstone
/// ore lit, respawn anchor charges, light_block level, sea pickle
/// count, glow lichen / sculk sensor are 0 in Bedrock (Java differs).
pub fn light_emission(view: &BlockView) -> i32 {
    light_emission_with(&view.name, |key| {
        view.states.iter().find(|(k, _)| k == key)
            .and_then(|(_, v)| match v {
                StateVal::Int(i) => Some(*i),
                StateVal::Bool(b) => Some(*b as i64),
                StateVal::Str(_) => None,
            })
    })
}

/// Allocation-free [`light_emission`] for the `EngineWorld`
/// `light_class` override: borrowed (full or short) name plus
/// an int/bool state accessor (`None` = state absent, same
/// defaults as [`BlockView::int`]/[`BlockView::boolean`]).
/// Only six state keys are ever read: `cluster_count`,
/// `block_light_level`, `respawn_anchor_charge`, `lit`,
/// `candles`, `extinguished`. This is the single table implementation;
/// `light_emission` delegates to it, so an override built on
/// it cannot diverge from the gate logic.
pub fn light_emission_with<F: Fn(&str) -> Option<i64>>(
    name: &str, state: F,
) -> i32 {
    let s = short_name(name);
    let int = |key: &str, default: i64| {
        state(key).unwrap_or(default)
    };
    let boolean = |key: &str, default: bool| {
        state(key).map(|v| v != 0).unwrap_or(default)
    };
    match s {
        "beacon" | "conduit" | "end_gateway" | "end_portal"
        | "fire" | "glowstone" | "jack_o_lantern" | "lit_pumpkin"
        | "lantern"
        | "lava" | "flowing_lava" | "sea_lantern" | "shroomlight"
        | "ochre_froglight" | "pearlescent_froglight"
        // lit_redstone_lamp only: Bedrock splits the lamp by
        // name, so plain redstone_lamp is the OFF state and
        // must emit 0 (it previously emitted 15).
        | "verdant_froglight" | "lit_redstone_lamp" => 15,
        "crying_obsidian" => 10,
        "soul_lantern" | "soul_fire" | "soul_torch"
        | "soul_wall_torch" => 10,
        // Campfires carry Bedrock `extinguished`; a doused
        // campfire emits nothing. Lit campfire is 15 (soul 10),
        // not torch 14.
        "campfire" => {
            if boolean("extinguished", false) { 0 } else { 15 }
        }
        "soul_campfire" => {
            if boolean("extinguished", false) { 0 } else { 10 }
        }
        // Bedrock-only torches burn like a torch (14);
        // they fell through to 0.
        "torch" | "wall_torch" | "underwater_torch"
        | "colored_torch_blue" | "colored_torch_green"
        | "colored_torch_purple" | "colored_torch_red"
        | "end_rod"
        | "cave_vines_head_with_berries"
        | "cave_vines_body_with_berries" => 14,
        "lit_furnace" | "lit_blast_furnace" | "lit_smoker" => 13,
        "nether_portal" | "portal" => 11,
        "redstone_torch" | "lit_redstone_torch"
        | "redstone_wall_torch"
        | "enchanting_table" | "ender_chest"
        // Glow lichen emits 7; it was missing entirely.
        | "glow_lichen" => 7,
        "magma" => 3,
        "sculk_catalyst" => 6,
        "amethyst_cluster" => 5,
        "large_amethyst_bud" => 4,
        "medium_amethyst_bud" => 2,
        "small_amethyst_bud" | "brewing_stand" | "brown_mushroom"
        | "dragon_egg" | "end_portal_frame" => 1,
        "sea_pickle" => match int("cluster_count", 0) {
            0 => 6, 1 => 9, 2 => 12, _ => 15,
        },
        "light_block" => int("block_light_level", 15)
            .clamp(0, 15) as i32,
        // Production views carry the level in the name
        // (light_block_0..=15, as java_to_bedrock stamps);
        // without this arm they emitted 0.
        _ if light_block_level(s).is_some() =>
        {
            light_block_level(s).unwrap_or(0)
        }
        "respawn_anchor" => {
            int("respawn_anchor_charge", 0).clamp(0, 4) as i32 * 3
        }
        "lit_redstone_ore" | "lit_deepslate_redstone_ore" => 9,
        "furnace" | "blast_furnace" | "smoker" => {
            if boolean("lit", false) { 13 } else { 0 }
        }
        // Coloured candle cakes end `_candle_cake`, so
        // the `_candle` suffix arm below missed every
        // one of them; a cake carries one candle (3).
        _ if s == "candle_cake"
            || s.ends_with("_candle_cake") =>
        {
            if boolean("lit", true) { 3 } else { 0 }
        }
        // Copper bulbs: lit emission falls with
        // oxidation (15/12/8/4), waxed or not; exact
        // registry names only, unlit/absent `lit` = 0.
        "copper_bulb" | "waxed_copper_bulb" => {
            if boolean("lit", false) { 15 } else { 0 }
        }
        "exposed_copper_bulb" | "waxed_exposed_copper_bulb" => {
            if boolean("lit", false) { 12 } else { 0 }
        }
        "weathered_copper_bulb"
        | "waxed_weathered_copper_bulb" => {
            if boolean("lit", false) { 8 } else { 0 }
        }
        "oxidized_copper_bulb"
        | "waxed_oxidized_copper_bulb" => {
            if boolean("lit", false) { 4 } else { 0 }
        }
        _ if s == "candle" || s.ends_with("_candle") =>
        {
            if boolean("lit", true) {
                (int("candles", 0) as i32 + 1).clamp(1, 4) * 3
            } else { 0 }
        }
        _ => 0,
    }
}

/// Light dampening/opacity 0..=15: how much light a cell eats.
/// Full opaque cube 15 (blocks), leaves/water/ice partial (Bedrock:
/// leaves 2? vanilla Java leaves dampen 1, water 1, ice 3, cobweb 1;
/// Bedrock matches these), air/glass/torch-like 0.
pub fn light_opacity(view: &BlockView) -> i32 {
    light_opacity_name(&view.name)
}

/// Allocation-free [`light_opacity`] by (full or short) name;
/// opacity is name-only in this table (no state reads), so
/// this is exact, unlike the emission half, which needs the
/// state accessor of [`light_class_with`].
pub fn light_opacity_name(name: &str) -> i32 {
    let s = short_name(name);
    if matches!(s, "air" | "cave_air" | "void_air") {
        return 0;
    }
    match s {
        // Tinted glass blocks light entirely; it must win
        // over the contains("glass") => 0 rule below.
        "tinted_glass" => 15,
        "water" | "flowing_water" | "bubble_column" => 1,
        "ice" | "frosted_ice" => 3,
        "cobweb" | "web" => 1,
        "lava" | "flowing_lava" => 0,
        _ if is_leaves(s) => 1,
        _ if s.contains("glass") || s.ends_with("_pane") => 0,
        _ if !is_solid_name(s) => 0,
        // Slabs/stairs/fences etc. are not full cubes: light passes
        // with 1 dampening in vanilla's shape-based model; this
        // name-based fallback approximates that.
        _ if s.ends_with("_slab") || s.ends_with("_stairs")
            || s.ends_with("_fence") || s.ends_with("_wall")
            || s.ends_with("_door") || s.ends_with("_trapdoor") => 1,
        _ => 15,
    }
}

/// (opacity, emission) for a borrowed name + state accessor --
/// the exact, allocation-free core of the landed
/// `EngineWorld::light_class` table build (see
/// [`BlockWorld::light_class`] docs). Agrees with
/// `(light_opacity(view), light_emission(view))` for every
/// view whose int/bool states the accessor reports.
pub fn light_class_with<F: Fn(&str) -> Option<i64>>(
    name: &str, state: F,
) -> (i32, i32) {
    (light_opacity_name(name), light_emission_with(name, state))
}

/// The only state keys [`light_emission_with`] ever reads
/// (BH wave5). A coordinator precomputing a
/// [`LightClassTable`] from registry states only has to
/// extract these six; every other state is light-irrelevant
/// in this table. If a future emission row reads a new key,
/// it must be added here -- the wave5 test drives the table
/// with an accessor that panics on any other key.
pub const LIGHT_STATE_KEYS: [&str; 6] = [
    "cluster_count", "block_light_level",
    "respawn_anchor_charge", "lit", "candles", "extinguished",
];

/// Pack (opacity, emission), each clamped 0..=15, into one
/// byte: high nibble opacity, low nibble emission.
pub const fn pack_light_class(opacity: i32, emission: i32)
    -> u8
{
    // `i32::clamp` is not const-callable; this is exactly
    // `clamp(0, 15)` for each input.
    let opacity = if opacity < 0 {
        0
    } else if opacity > 15 {
        15
    } else {
        opacity
    };
    let emission = if emission < 0 {
        0
    } else if emission > 15 {
        15
    } else {
        emission
    };
    ((opacity << 4) | emission) as u8
}
/// Inverse of [`pack_light_class`].
pub const fn unpack_light_class(packed: u8) -> (i32, i32) {
    ((packed >> 4) as i32, (packed & 0x0f) as i32)
}

/// Precomputed runtime-id -> light-class table (BH wave5):
/// the allocation-free `EngineWorld::light_class` override
/// body, landed server-side (see [`BlockWorld::light_class`]
/// docs): built once from the registry, stored in a
/// server-side `OnceLock`, each cell served as one binary
/// search over packed bytes -- a 46^3 cache miss is 97,336
/// table reads instead of 97,336 allocating `block()` calls.
/// Build may allocate; [`Self::get`] never does. Duplicate
/// runtime ids: last entry wins (registry
/// iteration order is the coordinator's to control).
/// Unknown ids return `None` so the caller picks its
/// fallback explicitly instead of inheriting a wrong class.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LightClassTable {
    /// Sorted by runtime id, deduplicated.
    entries: Vec<(i32, u8)>,
}

impl LightClassTable {
    pub fn from_classes<I>(classes: I) -> Self
    where
        I: IntoIterator<Item = (i32, (i32, i32))>,
    {
        let mut entries: Vec<(i32, u8)> = classes
            .into_iter()
            .map(|(runtime, (opacity, emission))| {
                (runtime, pack_light_class(opacity, emission))
            })
            .collect();
        // Stable sort keeps input order within one runtime
        // id, so keeping the last of each run is last-wins.
        entries.sort_by_key(|(runtime, _)| *runtime);
        entries.dedup_by(|later, earlier| {
            if later.0 == earlier.0 {
                *earlier = *later;
                true
            } else {
                false
            }
        });
        LightClassTable { entries }
    }
    /// Allocation-free lookup; `None` = unknown runtime id.
    pub fn get(&self, runtime: i32) -> Option<(i32, i32)> {
        self.entries
            .binary_search_by_key(&runtime, |(id, _)| *id)
            .ok()
            .map(|i| unpack_light_class(self.entries[i].1))
    }
}

/// One cell's computed light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LightCell {
    pub sky: i32,
    pub block: i32,
}
impl LightCell {
    /// Combined brightness with sky darkening (night subtract).
    pub fn combined(&self, sky_darkening: i32) -> i32 {
        (self.sky - sky_darkening).max(self.block).clamp(0, 15)
    }
}

/// BFS light core over an explicit box (`min` corner,
/// `size`^3 cells, index `(x * size + y) * size + z` in local
/// coords). BH wave2: opacity/emission are snapshotted once per
/// cell up front -- the old BFS re-read `world.block` (a fresh
/// name+states allocation on the live adapter) for every
/// neighbour pop, which is what made it unusable per section on
/// the live path. BH wave3: the snapshot reads
/// `world.light_class` (spec 5.3.1), so a coordinator override
/// makes it allocation-free; the trait default still goes
/// through `block()`. `world.light` is never consulted here,
/// only `light_class` + `sky_visible`, so a [`LightWorld`]
/// wrapping the cache cannot recurse into itself.
fn compute_light_box(world: &dyn BlockWorld, dim: i32, min: Pos,
                     size: i32, sky_enabled: bool)
    -> Vec<LightCell>
{
    let n = (size * size * size) as usize;
    let idx = |x: i32, y: i32, z: i32| {
        ((x * size + y) * size + z) as usize
    };
    let mut opacity = vec![0i32; n];
    let mut cells = vec![LightCell::default(); n];
    let mut queue: VecDeque<(i32, i32, i32, bool)> =
        VecDeque::new();
    // Snapshot + block-light seeds.
    for x in 0..size {
        for y in 0..size {
            for z in 0..size {
                let (op, emission) = world.light_class(
                    dim, (min.0 + x, min.1 + y, min.2 + z));
                let i = idx(x, y, z);
                opacity[i] = op.clamp(0, 15);
                let emission = emission.clamp(0, 15);
                if emission > 0 {
                    cells[i].block = emission;
                    queue.push_back((x, y, z, false));
                }
            }
        }
    }
    // Sky columns from the box top.
    if sky_enabled {
        for x in 0..size {
            for z in 0..size {
                let mut sky = if world.sky_visible(
                    dim, (min.0 + x, min.1 + size - 1, min.2 + z))
                {
                    15
                } else {
                    0
                };
                for y in (0..size).rev() {
                    if sky <= 0 { break; }
                    let i = idx(x, y, z);
                    if opacity[i] >= 15 { break; }
                    // Straight-down sky keeps 15 through air,
                    // loses opacity otherwise (vanilla column
                    // rule).
                    cells[i].sky = sky;
                    queue.push_back((x, y, z, true));
                    if opacity[i] > 0 {
                        sky = (sky - opacity[i]).max(0);
                    }
                }
            }
        }
    }
    // Flood fill both channels over the snapshot.
    while let Some((x, y, z, is_sky)) = queue.pop_front() {
        let cur = cells[idx(x, y, z)];
        let level = if is_sky { cur.sky } else { cur.block };
        if level <= 1 { continue; }
        for d in DIRS6 {
            let (nx, ny, nz) = (x + d.0, y + d.1, z + d.2);
            if nx < 0 || ny < 0 || nz < 0
                || nx >= size || ny >= size || nz >= size
            {
                continue;
            }
            let ni = idx(nx, ny, nz);
            if opacity[ni] >= 15 { continue; }
            let next = level - opacity[ni].max(1);
            if next <= 0 { continue; }
            let slot = if is_sky {
                &mut cells[ni].sky
            } else {
                &mut cells[ni].block
            };
            if next > *slot {
                *slot = next;
                queue.push_back((nx, ny, nz, is_sky));
            }
        }
    }
    cells
}

/// End (dim 2) combined-light ambient floor: the old crude
/// server model's interior/night value, kept so wiring real
/// light does not darken the End below today (spec S1).
/// Combined channel only -- raw sky/block stay honest 0-based.
/// A floor, not a vanilla ambient-light claim.
pub const END_AMBIENT_FLOOR: i32 = 4;

/// Bounded per-section light cache: the live-path home for
/// the BFS in `compute_light_box`. One entry per (world id,
/// dim, chunk_x, section_y, chunk_z); a miss computes the
/// 16^3 section inside a 15-block margin box (46^3 snapshot) so every emitter or sky
/// opening that can reach the section is inside the box, then
/// keeps only the section slice (4096 cells). Queries are
/// `&self` (mutex interior, `Sync` so it can live on `Game`
/// wherever `Game` lives) so the coordinator can lend it to
/// per-tick adapters; the cache lock is never held across
/// `world` calls, so a world whose `light` reads this cache
/// cannot deadlock (compute only reads
/// `light_class`/`sky_visible`).
///
/// Cost honesty: a miss is 46^3 = 97,336 `world.light_class`
/// reads (allocation-free table reads on the live adapter;
/// the trait default allocates via `block()`) --
/// gradual as random ticks first touch sections, then hits
/// until invalidation. `max_sections` bounds memory (FIFO
/// eviction); the default 512 sections is ~2M cells. Sky is
/// enabled for dim 0 only (nether/end have no sky channel;
/// combined End light gets [`END_AMBIENT_FLOOR`], nether
/// none).
pub struct LightCache {
    /// Key: (world id, dim, chunk_x, section_y, chunk_z) --
    /// see [`BlockWorld::light_world_id`].
    sections: Mutex<HashMap<(u64, i32, i32, i32, i32),
                            Vec<LightCell>>>,
    order: Mutex<VecDeque<(u64, i32, i32, i32, i32)>>,
    max_sections: usize,
    /// Bumped by every invalidation. `cell` computes outside
    /// the lock; without this, a write invalidating during
    /// that compute (no cached section to drop yet) would be
    /// followed by inserting the pre-write slice, serving
    /// stale light until the next invalidation.
    generation: AtomicU64,
}

impl Default for LightCache {
    fn default() -> Self { Self::new(512) }
}

impl LightCache {
    fn new(max_sections: usize) -> Self {
        LightCache {
            sections: Mutex::new(HashMap::new()),
            order: Mutex::new(VecDeque::new()),
            max_sections: max_sections.max(1),
            generation: AtomicU64::new(0),
        }
    }
    /// Poison-tolerant lock: a panic elsewhere must not turn
    /// every later light query into a panic.
    fn lock_sections(&self)
        -> std::sync::MutexGuard<'_,
            HashMap<(u64, i32, i32, i32, i32), Vec<LightCell>>>
    {
        self.sections.lock()
            .unwrap_or_else(|e| e.into_inner())
    }
    fn lock_order(&self)
        -> std::sync::MutexGuard<'_,
            VecDeque<(u64, i32, i32, i32, i32)>>
    {
        self.order.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn section_key(world_id: u64, dim: i32, pos: Pos)
        -> (u64, i32, i32, i32, i32)
    {
        (world_id, dim, pos.0.div_euclid(16),
         pos.1.div_euclid(16), pos.2.div_euclid(16))
    }
    /// Drop every cached section a change at `pos` can affect:
    /// light travels at most 15 blocks, so sections intersecting
    /// the 31^3 box around `pos` (up to 27). Call on every block
    /// write that bypasses [`LightWorld::set_block`] (direct
    /// server writes); writes through the wrapper invalidate
    /// themselves.
    pub fn invalidate(&self, dim: i32, pos: Pos) {
        self.generation.fetch_add(1, AtomicOrdering::Relaxed);
        let mut sections = self.lock_sections();
        if sections.is_empty() { return; }
        let (cx, sy, cz) = (
            (pos.0 - 15).div_euclid(16)
                ..=(pos.0 + 15).div_euclid(16),
            (pos.1 - 15).div_euclid(16)
                ..=(pos.1 + 15).div_euclid(16),
            (pos.2 - 15).div_euclid(16)
                ..=(pos.2 + 15).div_euclid(16),
        );
        // Every world id: invalidation names a place, and a
        // stale section for any world sharing this cache
        // would be wrong to serve again.
        sections.retain(|key, _| {
            !(key.1 == dim && cx.contains(&key.2)
                && sy.contains(&key.3) && cz.contains(&key.4))
        });
    }
    /// Drop everything (world reload / dimension reset).
    pub fn invalidate_all(&self) {
        self.generation.fetch_add(1, AtomicOrdering::Relaxed);
        self.lock_sections().clear();
        self.lock_order().clear();
    }
    /// Raw sky/block channels at `pos`, computing and caching
    /// its section on a miss.
    fn cell(&self, world: &dyn BlockWorld, dim: i32,
                pos: Pos) -> LightCell
    {
        let key = Self::section_key(world.light_world_id(),
                                    dim, pos);
        let local = (pos.0.rem_euclid(16), pos.1.rem_euclid(16),
                     pos.2.rem_euclid(16));
        let at = |cells: &[LightCell]| {
            cells[((local.0 * 16 + local.1) * 16 + local.2)
                as usize]
        };
        if let Some(cells) = self.lock_sections().get(&key) {
            return at(cells);
        }
        let generation =
            self.generation.load(AtomicOrdering::Relaxed);
        // Compute with no cache lock held (see struct docs).
        let section_min = (key.2 * 16, key.3 * 16, key.4 * 16);
        let box_min = (section_min.0 - 15, section_min.1 - 15,
                       section_min.2 - 15);
        let boxed = compute_light_box(world, dim, box_min, 46,
                                      dim == 0);
        let mut slice = vec![LightCell::default(); 4096];
        for lx in 0..16 {
            for ly in 0..16 {
                for lz in 0..16 {
                    let bi = (((lx + 15) * 46 + (ly + 15)) * 46
                        + (lz + 15)) as usize;
                    slice[((lx * 16 + ly) * 16 + lz) as usize] =
                        boxed[bi];
                }
            }
        }
        let cell = at(&slice);
        let mut sections = self.lock_sections();
        // Another query may have filled it while we computed;
        // keep the first copy either way. An invalidation
        // during the compute means this slice may predate a
        // write: serve the cell once, do not cache it.
        if !sections.contains_key(&key)
            && self.generation.load(AtomicOrdering::Relaxed)
                == generation
        {
            sections.insert(key, slice);
            let mut order = self.lock_order();
            order.push_back(key);
            while sections.len() > self.max_sections {
                match order.pop_front() {
                    Some(old) => { sections.remove(&old); }
                    None => break,
                }
            }
            // Invalidation leaves stale keys in `order`; keep
            // it from growing past a small multiple of the cap.
            if order.len() > self.max_sections * 4 {
                order.retain(|k| sections.contains_key(k));
            }
        }
        cell
    }
    /// Combined light at `pos` for `time_of_day` -- the value
    /// [`BlockWorld::light`] should serve on the live path.
    pub fn light(&self, world: &dyn BlockWorld, dim: i32,
                 pos: Pos, time_of_day: i64) -> i32
    {
        let combined = self.cell(world, dim, pos)
            .combined(sky_darkening(time_of_day));
        if dim == 2 {
            combined.max(END_AMBIENT_FLOOR)
        } else {
            combined
        }
    }
    /// Raw block channel (bridge `block_light`).
    pub fn block_light(&self, world: &dyn BlockWorld, dim: i32,
                       pos: Pos) -> i32
    {
        self.cell(world, dim, pos).block
    }
    /// Raw sky channel, before time darkening (bridge
    /// `sky_light`).
    pub fn sky_light(&self, world: &dyn BlockWorld, dim: i32,
                     pos: Pos) -> i32
    {
        self.cell(world, dim, pos).sky
    }
}

/// Drop-in [`BlockWorld`] wrapper serving real light from a
/// [`LightCache`] over the coordinator's existing adapter:
/// block reads/writes, solidity, sky visibility and comparator
/// input delegate to `inner`; `light`/`block_light`/`sky_light`
/// come from the cache; `set_block` invalidates the cache
/// around the write so later reads in the same tick relight --
/// but only when the write changes the cell's light class
/// (opacity/emission): state churn that cannot change light
/// (redstone wire power, fluid level, fire age) must not drop
/// up to 27 sections per write (spec 5.2.1).
/// Live wiring (the `LightWorld` wraps in `server.rs`) is
/// described in the module docs (BH wave2/3 current state).
pub struct LightWorld<'a> {
    inner: &'a mut dyn BlockWorld,
    cache: &'a LightCache,
    time_of_day: i64,
}

impl<'a> LightWorld<'a> {
    pub fn new(inner: &'a mut dyn BlockWorld,
               cache: &'a LightCache, time_of_day: i64) -> Self
    {
        LightWorld { inner, cache, time_of_day }
    }
}

impl BlockWorld for LightWorld<'_> {
    fn block(&self, dim: i32, pos: Pos) -> BlockView {
        self.inner.block(dim, pos)
    }
    fn set_block(&mut self, dim: i32, pos: Pos,
                 view: &BlockView) {
        // Read the old class before the write; a coordinator
        // `light_class` override makes this allocation-free,
        // the default costs one `block()` read per write.
        let old = self.inner.light_class(dim, pos);
        let new = (light_opacity(view), light_emission(view));
        self.inner.set_block(dim, pos, view);
        if old != new {
            self.cache.invalidate(dim, pos);
        }
    }
    fn light_class(&self, dim: i32, pos: Pos) -> (i32, i32) {
        // Delegate, never derive from `block()` here: the
        // coordinator's override must flow through the wrapper
        // when the cache computes over `LightWorld` itself.
        self.inner.light_class(dim, pos)
    }
    fn is_solid(&self, dim: i32, pos: Pos) -> bool {
        self.inner.is_solid(dim, pos)
    }
    fn light(&self, dim: i32, pos: Pos) -> i32 {
        self.cache.light(&*self.inner, dim, pos,
                         self.time_of_day)
    }
    fn block_light(&self, dim: i32, pos: Pos) -> i32 {
        self.cache.block_light(&*self.inner, dim, pos)
    }
    fn sky_light(&self, dim: i32, pos: Pos) -> i32 {
        self.cache.sky_light(&*self.inner, dim, pos)
    }
    fn is_cold(&self, dim: i32, pos: Pos) -> bool {
        self.inner.is_cold(dim, pos)
    }
    fn sky_visible(&self, dim: i32, pos: Pos) -> bool {
        self.inner.sky_visible(dim, pos)
    }
    fn light_world_id(&self) -> u64 {
        self.inner.light_world_id()
    }
    fn comparator_input(&self, dim: i32, pos: Pos)
        -> Option<i32>
    {
        self.inner.comparator_input(dim, pos)
    }
    fn trapped_chest_viewers(&self, dim: i32, pos: Pos) -> u32 {
        self.inner.trapped_chest_viewers(dim, pos)
    }
    fn sculk_back_signal(&self, dim: i32, pos: Pos)
        -> Option<i32>
    {
        // Delegate: the coordinator's redstone-backed
        // override must flow through the wrapper, or
        // calibrated sensors stay unread (inert) on the
        // live LightWorld path.
        self.inner.sculk_back_signal(dim, pos)
    }
}

/// Sky darkening by time of day (vanilla: 0 at noon, up to 11 at
/// midnight, smooth through dawn/dusk). Coordinator hook for
/// LightCell::combined and mob-spawn light checks.
pub fn sky_darkening(time_of_day: i64) -> i32 {
    let t = ((time_of_day % 24000) + 24000) % 24000;
    // Day 0..12000 bright, night 13000..23000 dark (11), ramps between.
    match t {
        0..=12000 => 0,
        12001..=13000 => ((t - 12000) * 11 / 1000) as i32,
        13001..=23000 => 11,
        _ => 11 - ((t - 23000) * 11 / 1000) as i32,
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane12 {
    use super::*;
    // One shared test world (see `tests::TestWorld`); `new()`
    // serves light 15 like the deleted local copy's default.
    use super::tests::TestWorld as W;
    use std::cell::Cell;

    /// `light_class` reads in one cache-miss section compute
    /// (46^3 snapshot). A hit reads 0, so counting reads pins
    /// hit/miss/eviction behaviourally, with no
    /// production observability ring kept for tests.
    const MISS_READS: usize = 46 * 46 * 46;

    /// Test-local box wrapper over the live BFS (index
    /// math only; the BFS itself is production code).
    fn light_box(w: &dyn BlockWorld, dim: i32, center: Pos,
                 radius: i32, sky: bool)
        -> HashMap<Pos, LightCell>
    {
        let r = radius.clamp(1, 32);
        let min = (center.0 - r, center.1 - r, center.2 - r);
        let size = 2 * r + 1;
        compute_light_box(w, dim, min, size, sky)
            .into_iter().enumerate()
            .map(|(i, c)| {
                let i = i as i32;
                ((min.0 + i / (size * size),
                  min.1 + (i / size) % size,
                  min.2 + i % size), c)
            }).collect()
    }

    /// Delegating world that counts `light_class` reads.
    struct CountingWorld<'a> {
        inner: &'a mut W,
        reads: &'a Cell<usize>,
    }
    impl BlockWorld for CountingWorld<'_> {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            self.inner.block(dim, pos)
        }
        fn set_block(&mut self, dim: i32, pos: Pos,
                     view: &BlockView)
        {
            self.inner.set_block(dim, pos, view)
        }
        fn light(&self, dim: i32, pos: Pos) -> i32 {
            self.inner.light(dim, pos)
        }
        fn block_light(&self, dim: i32, pos: Pos) -> i32 {
            self.inner.block_light(dim, pos)
        }
        fn light_class(&self, dim: i32, pos: Pos)
            -> (i32, i32)
        {
            self.reads.set(self.reads.get() + 1);
            self.inner.light_class(dim, pos)
        }
        fn light_world_id(&self) -> u64 {
            self.inner.light_world_id()
        }
        fn is_cold(&self, dim: i32, pos: Pos) -> bool {
            self.inner.is_cold(dim, pos)
        }
    }

    /// Live table construction (`from_classes` +
    /// `light_class_with`, as `server.rs` builds it) from
    /// `(runtime, name, states)` rows.
    fn table_from_rows(
        rows: &[(i32, &str, &[(&str, i64)])],
    ) -> LightClassTable {
        LightClassTable::from_classes(rows.iter().map(
            |(id, name, states)| {
                (*id, light_class_with(name, |k| {
                    states.iter()
                        .find(|(sk, _)| *sk == k)
                        .map(|(_, v)| *v)
                }))
            }))
    }

    #[test]
    fn bh12_fluid_helpers() {
        let src = fluid_info(&fluid_view(FluidKind::Water, 0, false)).unwrap();
        assert_eq!(fluid_height(&src, false), 8.0 / 9.0);
        let l4 = fluid_info(&fluid_view(FluidKind::Lava, 4, false)).unwrap();
        assert!(fluid_can_be_replaced_with(&l4, FluidKind::Water, false));
        let l7 = fluid_info(&fluid_view(FluidKind::Lava, 7, false)).unwrap();
        assert!(!fluid_can_be_replaced_with(&l7, FluidKind::Water, false));
        assert!(fluid_can_be_replaced_with(&src, FluidKind::Lava, true));
        assert!(!fluid_can_be_replaced_with(&src, FluidKind::Lava, false));
        assert_eq!(fluid_explosion_resistance(
            &fluid_view(FluidKind::Water, 0, false)), 100.0);
        assert!(fluid_randomly_ticks(FluidKind::Lava));
        assert!(!fluid_randomly_ticks(FluidKind::Water));
    }

    #[test]
    fn bh12_lava_ignites_and_fire_burns() {
        // Lava random tick eventually ignites above flammable.
        let mut lit = false;
        for seed in 0..40u64 {
            let mut w = W::new();
            w.put((0, 64, 0), "minecraft:lava");
            for dx in -1..=1 { for dz in -1..=1 {
                w.put((dx, 64, dz), "minecraft:oak_planks");
            } }
            w.put((0, 64, 0), "minecraft:lava");
            let mut e = BlockTickEngine::new(seed + 1);
            let mut fx = Vec::new();
            for t in 0..50 {
                e.random_tick(&mut w, t, &TickCtx::default(), 0,
                              (0, 64, 0), &mut fx);
            }
            if w.blocks.values().any(|b| b.short() == "fire") {
                lit = true;
                break;
            }
        }
        assert!(lit, "lava never ignited planks");
        // Fire on planks spreads/burns over time, TNT primes.
        let mut w = W::new();
        for dx in -2..=2 { for dz in -2..=2 {
            w.put((dx, 63, dz), "minecraft:oak_planks");
        } }
        w.put((1, 64, 0), "minecraft:tnt");
        let mut e = BlockTickEngine::new(7);
        e.ignite(&mut w, 0, 0, (0, 64, 0), 0);
        assert_eq!(w.name((0, 64, 0)), "minecraft:fire");
        let mut fx = Vec::new();
        for t in 1..2000u64 {
            fx.extend(e.tick(&mut w, t, &TickCtx::default(), &[]));
        }
        assert!(fx.iter().any(|f| matches!(f, Effect::PrimeTnt { .. })),
                "fire never primed adjacent TNT: {fx:?}");
    }

    #[test]
    fn bh12_growth_arms() {
        // Amethyst bud grows on a face.
        let mut grew = false;
        for seed in 0..60u64 {
            let mut w = W::new();
            w.put((0, 64, 0), "minecraft:budding_amethyst");
            let mut e = BlockTickEngine::new(seed + 3);
            let mut fx = Vec::new();
            for t in 0..30 {
                e.random_tick(&mut w, t, &TickCtx::default(), 0,
                              (0, 64, 0), &mut fx);
            }
            if w.blocks.values().any(|b| b.short()
                == "small_amethyst_bud") { grew = true; break; }
        }
        assert!(grew);
        // Covered nylium reverts.
        let mut w = W::new();
        w.put((0, 64, 0), "minecraft:crimson_nylium");
        w.put((0, 65, 0), "minecraft:stone");
        let mut e = BlockTickEngine::new(1);
        let mut fx = Vec::new();
        e.random_tick(&mut w, 0, &TickCtx::default(), 0, (0, 64, 0), &mut fx);
        assert_eq!(w.name((0, 64, 0)), "minecraft:netherrack");
        // Eyeblossom follows time.
        let mut w = W::new();
        w.put((0, 64, 0), "minecraft:closed_eyeblossom");
        let ctx = TickCtx { time_of_day: 18000, ..Default::default() };
        e.random_tick(&mut w, 0, &ctx, 0, (0, 64, 0), &mut fx);
        assert_eq!(w.name((0, 64, 0)), "minecraft:open_eyeblossom");
    }

    #[test]
    fn bh_amethyst_growth_facing_gate() {
        // Every growth face: new bud carries that block_face,
        // and only block_face (no bogus waterlogged key, which
        // would default the runtime hash and lose the facing).
        let faces = [((1, 0, 0), "east"), ((-1, 0, 0), "west"),
                     ((0, 1, 0), "up"), ((0, -1, 0), "down"),
                     ((0, 0, 1), "south"), ((0, 0, -1), "north")];
        for (dir, face) in faces {
            let bud = amethyst_growth(&BlockView::air(), dir)
                .expect("air grows a bud");
            assert_eq!(bud.short(), "small_amethyst_bud");
            assert_eq!(bud.string("minecraft:block_face"),
                       Some(face));
            assert_eq!(bud.states.len(), 1, "{bud:?}");
            // Aligned stage advances, facing preserved...
            let mut cur = bud;
            for stage in ["medium_amethyst_bud",
                          "large_amethyst_bud",
                          "amethyst_cluster"] {
                cur = amethyst_growth(&cur, dir)
                    .expect("aligned bud advances");
                assert_eq!(cur.short(), stage);
                assert_eq!(cur.string("minecraft:block_face"),
                           Some(face));
            }
            // ...cluster is the cap.
            assert!(amethyst_growth(&cur, dir).is_none());
            // Misaligned bud (another budding block's) is
            // never advanced by this growth direction.
            let other = if dir == (0, 1, 0) { (1, 0, 0) }
                        else { (0, 1, 0) };
            let stray = BlockView::new(
                "minecraft:small_amethyst_bud")
                .with_str("minecraft:block_face", face);
            assert!(amethyst_growth(&stray, other).is_none());
            assert!(is_waterloggable("small_amethyst_bud"));
        }
        assert!(is_waterloggable("amethyst_cluster"));
        // Missing block_face reads as registry default `up`:
        // advances upward only, and gains the explicit state.
        let bare = BlockView::new("minecraft:medium_amethyst_bud");
        assert!(amethyst_growth(&bare, (1, 0, 0)).is_none());
        let grown = amethyst_growth(&bare, (0, 1, 0)).unwrap();
        assert_eq!(grown.short(), "large_amethyst_bud");
        assert_eq!(grown.string("minecraft:block_face"),
                   Some("up"));
        // Water source grows a bud (facing written; the water
        // cell itself is consumed -- no second-layer seam).
        let water = BlockView::new("minecraft:water");
        let bud = amethyst_growth(&water, (-1, 0, 0)).unwrap();
        assert_eq!(bud.short(), "small_amethyst_bud");
        assert_eq!(bud.string("minecraft:block_face"),
                   Some("west"));
        // Non-bud solids never grow.
        assert!(amethyst_growth(
            &BlockView::new("minecraft:stone"), (0, 1, 0))
            .is_none());
    }

    #[test]
    fn bh12_light_engine() {
        assert_eq!(light_emission(&BlockView::new("minecraft:torch")), 14);
        assert_eq!(light_emission(&BlockView::new("minecraft:glowstone")), 15);
        assert_eq!(light_emission(
            &BlockView::new("minecraft:crying_obsidian")), 10);
        assert_eq!(light_opacity(&BlockView::new("minecraft:stone")), 15);
        assert_eq!(light_opacity(&BlockView::new("minecraft:glass")), 0);
        assert_eq!(sky_darkening(6000), 0);
        assert_eq!(sky_darkening(18000), 11);
        // Torch in a stone box: block light falls off by 1 per cell,
        // stone blocks it, sky is 0 inside.
        let mut w = W::new();
        for dx in -4i32..=4 { for dy in -2i32..=2 { for dz in -4i32..=4 {
            if dy == 2 || dy == -2 || dx.abs() == 4 || dz.abs() == 4 {
                w.put((dx, 64 + dy, dz), "minecraft:stone");
            }
        } } }
        w.put((0, 64, 0), "minecraft:torch");
        let cells = light_box(&w, 0, (0, 64, 0), 4, true);
        assert_eq!(cells[&(0, 64, 0)].block, 14);
        assert_eq!(cells[&(1, 64, 0)].block, 13);
        assert_eq!(cells[&(3, 64, 0)].block, 11);
        assert_eq!(cells.get(&(4, 64, 0)).map(|c| c.block).unwrap_or(0), 0);
        assert_eq!(cells[&(0, 64, 0)].combined(11), 14);
        // Open sky column is 15 down to the ground.
        let mut w2 = W::new();
        w2.put((0, 63, 0), "minecraft:grass_block");
        let cells2 = light_box(&w2, 0, (0, 64, 0), 3, true);
        assert_eq!(cells2[&(0, 64, 0)].sky, 15);
        assert_eq!(cells2[&(0, 64, 0)].combined(sky_darkening(18000)), 4);
    }

        #[test]
    fn bh_light_emission_missing_rows() {
        // Name-only emitters that fell through to 0:
        // glow lichen 7, end portal frame 1, Bedrock
        // underwater/coloured torches 14 like a torch.
        for (name, want) in [
            ("minecraft:glow_lichen", 7),
            ("minecraft:end_portal_frame", 1),
            ("minecraft:underwater_torch", 14),
            ("minecraft:colored_torch_blue", 14),
            ("minecraft:colored_torch_green", 14),
            ("minecraft:colored_torch_purple", 14),
            ("minecraft:colored_torch_red", 14),
        ] {
            assert_eq!(
                light_emission(&BlockView::new(name)), want,
                "{name}");
            assert_eq!(
                light_class_with(name, |_| None).1, want,
                "{name}");
        }
    }

#[test]
    fn bh_light_and_powder_root_cause_regressions() {
        // light_block_N: level in the name, transparent,
        // non-solid, replaceable (was opaque + emission 0).
        let lb = BlockView::new("minecraft:light_block_7");
        assert_eq!(light_emission(&lb), 7);
        assert_eq!(light_opacity(&lb), 0);
        assert!(!is_solid_name("light_block_7"));
        assert!(is_replaceable("light_block_7"));
        // Canonical bounds only: 0 and 15 are light blocks,
        // signed/zero-padded/out-of-range suffixes are
        // unknown names (solid, opaque, no emission), not
        // light blocks via a permissive integer parse.
        for (name, level) in
            [("light_block_0", 0), ("light_block_15", 15)]
        {
            assert!(!is_solid_name(name), "{name}");
            assert!(is_replaceable(name), "{name}");
            assert_eq!(light_emission(
                &BlockView::new(&format!("minecraft:{name}"))),
                level, "{name}");
        }
        for name in ["light_block_16", "light_block_-1",
                     "light_block_+7", "light_block_07",
                     "light_block_999", "light_block_"] {
            assert!(is_solid_name(name), "{name}");
            assert!(!is_replaceable(name), "{name}");
            let view =
                BlockView::new(&format!("minecraft:{name}"));
            assert_eq!(light_emission(&view), 0, "{name}");
            assert_eq!(light_opacity(&view), 15, "{name}");
        }
        // Off-state lamp emits nothing; lit split emits 15.
        assert_eq!(light_emission(
            &BlockView::new("minecraft:redstone_lamp")), 0);
        assert_eq!(light_emission(
            &BlockView::new("minecraft:lit_redstone_lamp")), 15);
        // Campfire 15 / soul 10, doused emits nothing.
        assert_eq!(light_emission(
            &BlockView::new("minecraft:campfire")), 15);
        assert_eq!(light_emission(&BlockView::new(
            "minecraft:campfire").with_int("extinguished", 1)), 0);
        assert_eq!(light_emission(
            &BlockView::new("minecraft:soul_campfire")), 10);
        assert_eq!(light_emission(&BlockView::new(
            "minecraft:soul_campfire")
            .with_int("extinguished", 1)), 0);
        // Tinted glass blocks light despite the glass rule.
        assert_eq!(light_opacity(
            &BlockView::new("minecraft:tinted_glass")), 15);
        // Structure-block mode reaches structure_block_type
        // (was shadowed by the comparator mode arm).
        let sb = java_to_bedrock_partial(
            "minecraft:structure_block",
            &[("mode", "save")]);
        assert_eq!(sb.string("structure_block_type"),
                   Some("save"));
        assert_eq!(sb.int("output_subtract_bit", -1), -1);
        let cmp = java_to_bedrock_partial(
            "minecraft:comparator", &[("mode", "subtract")]);
        assert_eq!(cmp.int("output_subtract_bit", -1), 1);
        // Concrete powder hardens on neighbour update next
        // to water (was unreachable behind the gravity arm).
        let mut w = W::new();
        w.put((0, 63, 0), "minecraft:stone");
        w.put((0, 64, 0), "minecraft:white_concrete_powder");
        w.put((1, 64, 0), "minecraft:water");
        let mut e = BlockTickEngine::new(3);
        e.on_block_changed(0, (1, 64, 0));
        e.tick(&mut w, 1, &TickCtx::default(), &[]);
        assert_eq!(w.name((0, 64, 0)),
                   "minecraft:white_concrete");
    }

    // BH wave2: LightCache / LightWorld live-path preparation.
    #[test]
    fn bh_wave2_light_cache_channels_and_invalidation() {
        // Torch in a sealed stone box: block channel lit, sky
        // channel dark, combined follows block at night.
        let mut w = W::new();
        for dx in -4i32..=4 { for dy in -2i32..=2 {
            for dz in -4i32..=4 {
                if dy == 2 || dy == -2 || dx.abs() == 4
                    || dz.abs() == 4
                {
                    w.put((dx, 64 + dy, dz), "minecraft:stone");
                }
            }
        } }
        w.put((0, 64, 0), "minecraft:torch");
        let cache = LightCache::default();
        let reads = Cell::new(0usize);
        {
            let cw = CountingWorld {
                inner: &mut w, reads: &reads };
            assert_eq!(cache.block_light(&cw, 0, (1, 64, 0)), 13);
            assert_eq!(cache.sky_light(&cw, 0, (1, 64, 0)), 0);
            assert_eq!(cache.light(&cw, 0, (1, 64, 0), 18000), 13);
            // One miss (46^3 reads); later queries in the
            // section are hits and read nothing.
            assert_eq!(reads.get(), MISS_READS);
        }
        // Removing the torch without invalidation serves the
        // stale section (documented contract); invalidating
        // relights to dark (a second miss).
        w.blocks.remove(&(0, (0, 64, 0)));
        {
            let cw = CountingWorld {
                inner: &mut w, reads: &reads };
            assert_eq!(cache.block_light(&cw, 0, (1, 64, 0)), 13);
            assert_eq!(reads.get(), MISS_READS,
                       "stale read recomputed");
            cache.invalidate(0, (0, 64, 0));
            assert_eq!(cache.block_light(&cw, 0, (1, 64, 0)), 0);
            assert_eq!(reads.get(), 2 * MISS_READS);
        }
        // Open surface: sky 15 by day, combined 4 at midnight,
        // block channel stays 0 (no emitter).
        let mut w2 = W::new();
        w2.put((0, 63, 0), "minecraft:grass_block");
        assert_eq!(cache.sky_light(&w2, 0, (0, 64, 0)), 15);
        assert_eq!(cache.block_light(&w2, 0, (0, 64, 0)), 0);
        assert_eq!(cache.light(&w2, 0, (0, 64, 0), 18000), 4);
        // Nether: no sky channel even in the open.
        assert_eq!(cache.sky_light(&w2, 1, (0, 64, 0)), 0);
    }

    #[test]
    fn bh_wave2_light_world_wrapper_relights_on_write() {
        let mut w = W::new();
        w.put((0, 63, 0), "minecraft:grass_block");
        let cache = LightCache::default();
        {
            let mut lw = LightWorld::new(&mut w, &cache, 18000);
            // Night surface, no emitter: combined 4.
            assert_eq!(lw.light(0, (0, 64, 0)), 4);
            assert_eq!(lw.block_light(0, (0, 64, 0)), 0);
            assert_eq!(lw.sky_light(0, (0, 64, 0)), 15);
            // Write through the wrapper invalidates: the torch
            // lights the same tick's later reads.
            lw.set_block(0, (0, 64, 0),
                         &BlockView::new("minecraft:torch"));
            assert_eq!(lw.block_light(0, (1, 64, 0)), 13);
            assert_eq!(lw.light(0, (1, 64, 0)), 13);
        }
        assert_eq!(w.name((0, 64, 0)), "minecraft:torch");
    }

    #[test]
    fn bh_wave2_light_cache_is_bounded() {
        // Cap 2, five sections touched: the two most recent
        // stay cached, the first is evicted -- proven by
        // recompute reads, not internal length.
        let mut w = W::new();
        let reads = Cell::new(0usize);
        let cache = LightCache::new(2);
        {
            let cw = CountingWorld {
                inner: &mut w, reads: &reads };
            for cx in 0..5 {
                cache.cell(&cw, 0, (cx * 16, 64, 0));
            }
            assert_eq!(reads.get(), 5 * MISS_READS);
            // Most recent section: hit, no recompute.
            cache.cell(&cw, 0, (4 * 16, 64, 0));
            assert_eq!(reads.get(), 5 * MISS_READS,
                       "newest section was evicted");
            // First section: evicted, recomputes.
            cache.cell(&cw, 0, (0, 64, 0));
            assert_eq!(reads.get(), 6 * MISS_READS,
                       "oldest section survived cap 2");
            // invalidate_all drops even the newest: the next
            // read recomputes (world-reload contract).
            cache.invalidate_all();
            cache.cell(&cw, 0, (4 * 16, 64, 0));
            assert_eq!(reads.get(), 7 * MISS_READS,
                       "invalidate_all kept a section");
        }
    }

    #[test]
    fn bh_light_cache_mid_compute_invalidation_not_cached() {
        // Generation guard (supervisor verify S3.3): a write
        // invalidating while a section compute is in flight
        // must not let the pre-write slice be cached. The
        // world invalidates the cache from inside its first
        // `light_class` read, i.e. mid-compute.
        struct InvalidatingWorld<'a> {
            cache: &'a LightCache,
            reads: &'a Cell<usize>,
            fired: &'a Cell<bool>,
        }
        impl BlockWorld for InvalidatingWorld<'_> {
            fn block(&self, _d: i32, _p: Pos) -> BlockView {
                BlockView::air()
            }
            fn set_block(&mut self, _d: i32, _p: Pos,
                         _v: &BlockView) {}
            fn light_class(&self, _d: i32, pos: Pos)
                -> (i32, i32)
            {
                self.reads.set(self.reads.get() + 1);
                if !self.fired.get() {
                    self.fired.set(true);
                    self.cache.invalidate(1, (0, 64, 0));
                }
                if pos == (0, 64, 0) { (0, 14) } else { (0, 0) }
            }
        }
        let cache = LightCache::default();
        let reads = Cell::new(0usize);
        let fired = Cell::new(false);
        let w = InvalidatingWorld {
            cache: &cache, reads: &reads, fired: &fired };
        // Served once from the in-flight compute...
        assert_eq!(cache.block_light(&w, 1, (0, 64, 0)), 14);
        assert_eq!(reads.get(), MISS_READS);
        // ...but not cached: the next read recomputes (this
        // compute is not invalidated, so it does cache).
        assert_eq!(cache.block_light(&w, 1, (1, 64, 0)), 13);
        assert_eq!(reads.get(), 2 * MISS_READS,
                   "mid-compute invalidation slice was cached");
        // Third read in the section is a hit.
        assert_eq!(cache.block_light(&w, 1, (2, 64, 0)), 12);
        assert_eq!(reads.get(), 2 * MISS_READS);
    }

    // BH wave2: bridge attach readiness without resources.
    #[test]
    fn bh_wave2_try_attach_missing_resources_keeps_native() {
        let dir = std::path::Path::new(
            "/nonexistent-bh-wave2/velors-resources");
        assert_eq!(VelorsBridge::missing_resources(dir).len(),
                   VelorsBridge::REQUIRED_RESOURCE_FILES.len());
        assert!(!VelorsBridge::resources_ready(dir));
        let mut e = BlockTickEngine::new(7);
        e.schedule(0, 0, (1, 64, 1), 5, TickKind::Fluid, 0);
        e.on_block_changed(0, (1, 64, 1));
        assert!(!e.velors_attached());
        assert!(!e.velors_ready());
        assert!(e.detach_velors().is_none());
        // Failed load: Err, still native, queues untouched.
        // `.err()`, not `unwrap_err()`: the bridge handle is
        // not `Debug`.
        let err = e.try_attach_velors(dir, 42).err()
            .expect("missing resources must error");
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
        assert!(err.to_string().contains("facts.json"),
                "missing names in error: {err}");
        assert!(!e.velors_attached());
        assert_eq!(e.pending_scheduled(), 1);
        assert!(e.pending_neighbors() > 0);
    }

    // BH wave3: spec follow-ups (light_class, class-change
    // invalidation, End floor).
    #[test]
    fn bh_wave3_end_floor_and_raw_channels() {
        let w = W::new();
        let cache = LightCache::default();
        // End, no emitter: combined floored, raw channels 0.
        assert_eq!(cache.light(&w, 2, (0, 64, 0), 6000),
                   END_AMBIENT_FLOOR);
        assert_eq!(cache.block_light(&w, 2, (0, 64, 0)), 0);
        assert_eq!(cache.sky_light(&w, 2, (0, 64, 0)), 0);
        // Nether gets no floor; overworld night surface is 4
        // by sky darkening, not by the floor.
        assert_eq!(cache.light(&w, 1, (0, 64, 0), 6000), 0);
        assert_eq!(cache.light(&w, 0, (0, 64, 0), 18000), 4);
    }

    #[test]
    fn bh_wave3_class_change_only_invalidation() {
        let mut w = W::new();
        w.put((0, 63, 0), "minecraft:grass_block");
        let cache = LightCache::default();
        let reads = Cell::new(0usize);
        {
            let mut cw = CountingWorld {
                inner: &mut w, reads: &reads };
            let mut lw = LightWorld::new(&mut cw, &cache, 6000);
            assert_eq!(lw.light(0, (0, 64, 0)), 15);
            assert_eq!(reads.get(), MISS_READS);
            // Opaque -> opaque, no emission either side: no
            // invalidation, next read is a hit. The +1 is
            // LightWorld::set_block's old-class probe, not a
            // relight.
            lw.set_block(0, (0, 63, 0),
                         &BlockView::new("minecraft:dirt"));
            assert_eq!(lw.light(0, (0, 64, 0)), 15);
            assert_eq!(reads.get(), MISS_READS + 1,
                       "class-unchanged write relit the section");
            // Air -> torch changes emission: relight, same
            // tick (+1 probe, +46^3 recompute).
            lw.set_block(0, (0, 64, 0),
                         &BlockView::new("minecraft:torch"));
            assert_eq!(lw.block_light(0, (1, 64, 0)), 13);
            assert_eq!(reads.get(), 2 * MISS_READS + 2);
        }
    }

    #[test]
    fn bh_wave3_light_class_override_feeds_bfs() {
        // A world whose blocks are all air but whose
        // light_class override reports a torch at the origin:
        // the BFS must read the override, not `block()`.
        struct OverrideWorld;
        impl BlockWorld for OverrideWorld {
            fn block(&self, _d: i32, _p: Pos) -> BlockView {
                BlockView::air()
            }
            fn set_block(&mut self, _d: i32, _p: Pos,
                         _v: &BlockView) {}
            fn light_class(&self, _d: i32, pos: Pos)
                -> (i32, i32)
            {
                if pos == (0, 64, 0) { (0, 14) } else { (0, 0) }
            }
        }
        let cache = LightCache::default();
        assert_eq!(cache.block_light(&OverrideWorld, 0,
                                     (1, 64, 0)), 13);
        // Default light_class agrees with the tables.
        let mut w = W::new();
        w.put((0, 64, 0), "minecraft:torch");
        w.put((1, 64, 0), "minecraft:stone");
        assert_eq!(w.light_class(0, (0, 64, 0)), (0, 14));
        assert_eq!(w.light_class(0, (1, 64, 0)), (15, 0));
        assert_eq!(w.light_class(0, (2, 64, 0)), (0, 0));
    }

    #[test]
    fn bh_light_class_with_matches_view_tables() {
        // The allocation-free override API must agree with the
        // BlockView tables, state-dependent cases included --
        // that agreement is what makes an EngineWorld
        // light_class override safe to land.
        let cases: Vec<BlockView> = vec![
            BlockView::air(),
            BlockView::new("minecraft:stone"),
            BlockView::new("minecraft:torch"),
            BlockView::new("minecraft:oak_leaves"),
            BlockView::new("minecraft:oak_slab"),
            BlockView::new("minecraft:water"),
            BlockView::new("minecraft:furnace"),
            BlockView::new("minecraft:furnace")
                .with_int("lit", 1),
            BlockView::new("minecraft:candle"),
            BlockView::new("minecraft:candle")
                .with_int("lit", 0).with_int("candles", 3),
            BlockView::new("minecraft:sea_pickle")
                .with_int("cluster_count", 2),
            BlockView::new("minecraft:light_block")
                .with_int("block_light_level", 9),
            BlockView::new("minecraft:respawn_anchor")
                .with_int("respawn_anchor_charge", 4),
            // Root-cause rows (supervisor verify S3.2):
            // name-level light block, lamp name split,
            // doused campfire, tinted glass.
            BlockView::new("minecraft:light_block_7"),
            BlockView::new("minecraft:redstone_lamp"),
            BlockView::new("minecraft:lit_redstone_lamp"),
            BlockView::new("minecraft:campfire")
                .with_int("extinguished", 1),
            BlockView::new("minecraft:soul_campfire"),
            BlockView::new("minecraft:tinted_glass"),
        ];
        for view in &cases {
            let via_with = light_class_with(&view.name, |key| {
                view.states.iter().find(|(k, _)| k == key)
                    .and_then(|(_, v)| match v {
                        StateVal::Int(i) => Some(*i),
                        StateVal::Bool(b) => Some(*b as i64),
                        StateVal::Str(_) => None,
                    })
            });
            assert_eq!(
                via_with,
                (light_opacity(view), light_emission(view)),
                "{}", view.name);
        }
        // Name-only defaults (empty accessor) are the
        // documented ones, and the state accessor actually
        // moves the value.
        assert_eq!(light_class_with("minecraft:furnace",
                                    |_| None),
                   (15, 0));
        assert_eq!(
            light_class_with("furnace",
                             |k| (k == "lit").then_some(1)),
            (15, 13));
        assert_eq!(light_class_with("minecraft:torch",
                                    |_| None), (0, 14));
    }

    #[test]
    fn bh_wave5_light_class_table() {
        // Pack/unpack round-trips and clamps.
        for (op, em) in [(0, 0), (15, 0), (0, 14), (1, 15)] {
            assert_eq!(
                unpack_light_class(pack_light_class(op, em)),
                (op, em));
        }
        assert_eq!(pack_light_class(99, -1), 0xf0);
        // Build from states: state-dependent rows land
        // correctly, duplicates are last-wins, unknown ids
        // are None (explicit fallback, never a neighbour).
        let table = table_from_rows(&[
            (10, "minecraft:stone", &[][..]),
            (11, "minecraft:torch", &[][..]),
            (12, "minecraft:furnace", &[][..]),
            (12, "minecraft:furnace", &[("lit", 1)][..]),
            (13, "minecraft:candle",
             &[("lit", 1), ("candles", 3)][..]),
        ]);
        // Dedup is proven by the last-wins get(12) below.
        assert_eq!(table.get(10), Some((15, 0)));
        assert_eq!(table.get(11), Some((0, 14)));
        assert_eq!(table.get(12), Some((15, 13)));
        assert_eq!(table.get(13), Some((0, 12)));
        assert_eq!(table.get(99), None);
        assert_eq!(table.get(99).unwrap_or((0, 0)), (0, 0));
        assert_eq!(LightClassTable::default().get(10), None);
        // Only LIGHT_STATE_KEYS are ever read: an accessor
        // that panics on anything else must survive every
        // state-dependent row.
        for name in ["minecraft:sea_pickle",
                     "minecraft:light_block",
                     "minecraft:light_block_7",
                     "minecraft:respawn_anchor",
                     "minecraft:furnace",
                     "minecraft:red_candle",
                     "minecraft:campfire",
                     "minecraft:soul_campfire",
                     "minecraft:redstone_lamp",
                     "minecraft:tinted_glass",
                     "minecraft:stone"] {
            let _ = light_class_with(name, |key| {
                assert!(LIGHT_STATE_KEYS.contains(&key),
                        "{name} read {key}");
                Some(1)
            });
        }
        // Opacity 0, not 15: sea_pickle is non-solid
        // (solid/opacity exact-name audit above; the
        // registry solid field is 0), so the class is
        // (0, emission) -- this row previously pinned the
        // pre-audit opaque 15 and contradicted
        // `bh_solid_opacity_exact_names`.
        assert_eq!(
            light_class_with(
                "minecraft:sea_pickle",
                |k| (k == "cluster_count").then_some(2)),
            (0, 12));
    }

    #[test]
    fn bh_wave5_table_world_never_calls_block() {
        // EngineWorld stand-in: light_class served from the
        // table by runtime id; block() panics, proving the
        // cache-miss path needs no allocating block read
        // once the coordinator lands the override.
        struct TableWorld(LightClassTable);
        impl BlockWorld for TableWorld {
            fn block(&self, _d: i32, _p: Pos) -> BlockView {
                panic!("table path must not call block()")
            }
            fn set_block(&mut self, _d: i32, _p: Pos,
                         _v: &BlockView) {}
            fn light_class(&self, _d: i32, pos: Pos)
                -> (i32, i32)
            {
                // Runtime id 11 (torch) at the origin, 10
                // (air class here) everywhere else.
                let runtime =
                    if pos == (0, 64, 0) { 11 } else { 10 };
                self.0.get(runtime).unwrap_or((0, 0))
            }
        }
        let world = TableWorld(table_from_rows(&[
            (10, "minecraft:air", &[][..]),
            (11, "minecraft:torch", &[][..]),
        ]));
        let cache = LightCache::default();
        assert_eq!(cache.block_light(&world, 1, (0, 64, 0)),
                   14);
        assert_eq!(cache.block_light(&world, 1, (1, 64, 0)),
                   13);
    }
}

// ---------------------------------------------------------------------------
// BH-laneM tests: Velors direct-logic replacements above.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_m {
    use super::*;

    #[test]
    fn bh_m_dirs_and_add_are_velors_direction() {
        assert_eq!(DIRS6[0], dir_pos(Direction::East));
        assert_eq!(pos_dir((0, -1, 0)), Some(Direction::Down));
        assert_eq!(pos_dir((1, 1, 0)), None);
        assert_eq!(add((i32::MAX, 0, 0), (1, 0, 0)), (i32::MIN, 0, 0));
        for d in Direction::ALL {
            assert_eq!(pos_dir(dir_pos(d)), Some(d));
            assert_eq!(dir_pos(d.opposite()),
                       (-dir_pos(d).0, -dir_pos(d).1, -dir_pos(d).2));
        }
    }

    #[test]
    fn bh_m_rng_is_velors_legacy_stream() {
        // Same seed -> identical draws as a bare Velors generator.
        let mut ours = Rng::new(42);
        let mut velors = LegacyRandom::new(42);
        for _ in 0..16 {
            assert_eq!(ours.below(1000),
                       velors.next_int_bound(1000).unwrap());
        }
        let mut ours = Rng::new(7);
        let mut velors = LegacyRandom::new(7);
        assert_eq!(ours.next_f64(), velors.next_double());
        assert_eq!(ours.next_u64(), velors.next_long() as u64);
    }

    #[test]
    fn bh_m_scheduled_drain_order_is_velors_priority() {
        // The engine's scheduled queue IS Velors `LevelTicks`:
        // same due tick, redstone (High) drains before fluid
        // (Normal) before plate reset (VeryLow), regardless of
        // insertion order; an earlier-due tick still wins
        // overall, and a duplicate (pos, kind) is rejected
        // first-wins by the container.
        let mut level = LevelTicks::default();
        level.add_chunk(ChunkPos::new(0, 0),
                        ChunkTicks::default()).unwrap();
        let mk = |due, seq, kind: TickKind, x| ScheduledTick {
            kind: kind.type_id(),
            pos: velors_pos((x, 0, 0)),
            trigger_tick: due,
            priority: kind.priority(),
            sub_tick_order: seq,
        };
        assert_eq!(level.schedule(mk(10, 1, TickKind::PlateReset, 0)),
                   ScheduleResult::Added);
        assert_eq!(level.schedule(mk(10, 2, TickKind::Fluid, 0)),
                   ScheduleResult::Added);
        assert_eq!(level.schedule(mk(10, 5, TickKind::Fluid, 0)),
                   ScheduleResult::Duplicate);
        assert_eq!(level.schedule(mk(10, 3, TickKind::Redstone, 0)),
                   ScheduleResult::Added);
        assert_eq!(level.schedule(mk(9, 4, TickKind::PlateReset, 1)),
                   ScheduleResult::Added);
        let mut order = Vec::new();
        level.tick(10, 10, |_| true, |_, tick| {
            order.push(TickKind::from_type_id(tick.kind));
        }).unwrap();
        assert_eq!(order, vec![TickKind::PlateReset,
                               TickKind::Redstone, TickKind::Fluid,
                               TickKind::PlateReset]);
        assert_eq!(level.count(), 0);
        assert_eq!(TickKind::Redstone.priority(), TickPriority::High);
    }

    #[test]
    fn bh_m_fluid_state_round_trips_through_velors() {
        for info in [
            FluidInfo { kind: FluidKind::Water, level: 0,
                        falling: false },
            FluidInfo { kind: FluidKind::Water, level: 3,
                        falling: false },
            FluidInfo { kind: FluidKind::Lava, level: 1,
                        falling: true },
        ] {
            assert_eq!(FluidInfo::from_velors(info.velors()),
                       Some(info));
        }
        let src = FluidInfo { kind: FluidKind::Water, level: 0,
                              falling: false };
        assert_eq!(fluid_height(&src, false), 8.0 / 9.0);
        // Velors height_at: same fluid above -> full height.
        assert_eq!(fluid_height(&src, true), 1.0);
        let l4 = FluidInfo { kind: FluidKind::Lava, level: 4,
                             falling: false };
        assert_eq!(fluid_height(&l4, false), 4.0 / 9.0);
        assert!(fluid_randomly_ticks(FluidKind::Lava));
        assert!(!fluid_randomly_ticks(FluidKind::Water));
    }

    #[test]
    fn bh_adoption_fluid_bucket_and_sounds_are_velors() {
        use velors_world::fluid::FluidKind as HKind;
        // Delegation is exact, flowing kinds included: the
        // wrappers answer Velors's own table, and cauldron
        // scoop consumes the same door.
        for (kind, src, flowing) in [
            (FluidKind::Water, HKind::Water,
             HKind::FlowingWater),
            (FluidKind::Lava, HKind::Lava,
             HKind::FlowingLava),
        ] {
            assert_eq!(Some(fluid_bucket_item(kind)),
                       velors_world::level::fluid_bucket(src));
            assert_eq!(Some(fluid_bucket_item(kind)),
                       velors_world::level::fluid_bucket(
                           flowing));
            assert_eq!(Some(fluid_pickup_sound(kind)),
                       velors_world::level::fluid_pickup_sound(
                           flowing));
            assert_eq!(Some(fluid_empty_sound(kind)),
                       velors_world::level::fluid_empty_sound(
                           flowing));
        }
        assert_eq!(fluid_bucket_item(FluidKind::Water),
                   "minecraft:water_bucket");
        assert_eq!(fluid_bucket_item(FluidKind::Lava),
                   "minecraft:lava_bucket");
        assert_eq!(fluid_pickup_sound(FluidKind::Lava),
                   "minecraft:item.bucket.fill_lava");
        assert_eq!(fluid_empty_sound(FluidKind::Water),
                   "minecraft:item.bucket.empty");
        // Consumer: full lava cauldron scooped with an
        // empty bucket yields Velors's lava bucket.
        let mut c = CauldronState::empty();
        c.use_bucket("minecraft:lava_bucket");
        assert_eq!(c.use_bucket("minecraft:bucket").held(),
                   Some((fluid_bucket_item(FluidKind::Lava),
                         0)));
        assert_eq!(c.fluid, CauldronFluid::Empty);
    }

    #[test]
    fn bh_adoption_rail_shape_is_velors_vocab() {
        use velors_world::level::RailShape as Shape;
        // Every shape round-trips through Velors's own
        // name/parse and maps to its Bedrock int.
        for (shape, dir) in [
            (Shape::NorthSouth, 0), (Shape::EastWest, 1),
            (Shape::AscendingEast, 2),
            (Shape::AscendingWest, 3),
            (Shape::AscendingNorth, 4),
            (Shape::AscendingSouth, 5),
            (Shape::SouthEast, 6), (Shape::SouthWest, 7),
            (Shape::NorthWest, 8), (Shape::NorthEast, 9),
        ] {
            assert_eq!(Shape::parse(shape.name()), shape);
            assert_eq!(rail_direction_of_shape(shape), dir);
        }
        // Decision unchanged from the pre-adoption ints:
        // curves only for plain rail, ascending toward a
        // raised neighbour, junction keeps current axis,
        // isolated keeps a straight current else NS.
        let f = [false; 4];
        assert_eq!(rail_shape("rail",
                              [false, true, false, true], f, 0),
                   Shape::SouthEast);
        assert_eq!(rail_direction("golden_rail",
                                  [false, true, false, true],
                                  f, 0), 0);
        assert_eq!(rail_direction("rail",
                                  [true, true, false, true],
                                  [true, false, false, false],
                                  0), 4);
        assert_eq!(rail_direction("rail",
                                  [true, true, true, false],
                                  f, 1), 1);
        assert_eq!(rail_direction("rail", f, f, 1), 1);
        assert_eq!(rail_direction("rail", f, f, 7), 0);
        assert_eq!(rail_direction("detector_rail",
                                  [false, false, true, true],
                                  f, 0), 1);
    }

    #[test]
    fn bh_adoption_facing_names_are_velors_direction() {
        use velors_world::level::states::{
            direction_from_name, direction_name,
        };
        // Bedrock facing_direction 0..5 == Direction repr
        // order; names/parse/opposite are Velors's own.
        for (v, d) in Direction::ALL.into_iter().enumerate() {
            assert_eq!(java_facing_name(v as i64),
                       direction_name(d));
            assert_eq!(bedrock_facing_int(direction_name(d)),
                       v as i64);
            assert_eq!(direction_from_name(
                           java_facing_name(v as i64)),
                       Some(d));
            assert_eq!(opposite_cardinal(direction_name(d)),
                       direction_name(d.opposite()));
        }
        // Old fallbacks preserved exactly.
        assert_eq!(java_facing_name(6), "east");
        assert_eq!(java_facing_name(-1), "east");
        assert_eq!(bedrock_facing_int("bogus"), 5);
        assert_eq!(opposite_cardinal("east"), "west");
        assert_eq!(opposite_cardinal("bogus"), "west");
    }

    #[test]
    fn bh_adoption_note_instrument_is_velors_table() {
        // Every vendored instrument round-trips through the
        // sound id Velors emits for it (mob heads via
        // imitate.*, dragon spelled ender_dragon).
        for (i, name) in velors_world::level::data::INSTRUMENTS
            .iter().enumerate()
        {
            let sound = if *name == "dragon" {
                "minecraft:block.note_block.imitate.ender_dragon"
                    .to_string()
            } else if velors_world::level::data::
                instrument_works_above(i as u8)
            {
                format!("minecraft:block.note_block.imitate.{name}")
            } else {
                format!("minecraft:block.note_block.{name}")
            };
            assert_eq!(note_instrument_from_sound(&sound),
                       *name, "{sound}");
        }
        // Regressions the old substring match got wrong:
        // iron_xylophone was shadowed by xylophone, trumpet
        // stages and mob heads fell back to harp.
        assert_eq!(note_instrument_from_sound(
            "minecraft:block.note_block.iron_xylophone"),
            "iron_xylophone");
        assert_eq!(note_instrument_from_sound(
            "minecraft:block.note_block.trumpet_weathered"),
            "trumpet_weathered");
        assert_eq!(note_instrument_from_sound(
            "minecraft:block.note_block.imitate.creeper"),
            "creeper");
        assert_eq!(note_instrument_from_sound(
            "minecraft:block.note_block.basedrum"),
            "basedrum");
        // Unknown suffix keeps the old harp default.
        assert_eq!(note_instrument_from_sound(
            "minecraft:block.note_block.nope"), "harp");
    }
}

// ---------------------------------------------------------------------------
// BH-lane8: Bedrock<->Java state bridge + direct Velors tick/redstone.
//
// Translation is name+property level (no registry needed), so it is
// unit-testable without prepared resources; `VelorsBridge` then
// resolves the Java side to Velors `BlockStateId`s through the
// vendored registry's tolerant lookup (unknown/invalid properties
// keep Java defaults, exactly like vanilla's tolerant readers).
// ---------------------------------------------------------------------------

/// A Java-edition block state as name + string properties, the
/// shape Velors `BlockRegistry::tolerant_state_id` consumes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JavaState {
    pub name: String,
    pub props: Vec<(String, String)>,
}
impl JavaState {
    pub fn new(short: &str) -> Self {
        JavaState {
            name: format!("minecraft:{short}"),
            props: Vec::new(),
        }
    }
    pub fn short(&self) -> &str { short_name(&self.name) }
    pub fn get(&self, key: &str) -> Option<&str> {
        self.props.iter().find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    pub fn set(&mut self, key: &str, value: &str) {
        if let Some(slot) =
            self.props.iter_mut().find(|(k, _)| k == key)
        {
            slot.1 = value.to_string();
        } else {
            self.props.push((key.to_string(), value.to_string()));
        }
    }
    fn set_bool(&mut self, key: &str, v: bool) {
        self.set(key, if v { "true" } else { "false" });
    }
    fn set_int(&mut self, key: &str, v: i64) {
        self.set(key, &v.to_string());
    }
}

/// Bedrock `facing_direction` int (0 down .. 5 east) -> Java
/// name. Velors `Direction`'s declaration/repr order
/// (Down, Up, North, South, West, East) is exactly that int
/// range, and the name is vendored
/// `level::states::direction_name`; out-of-range input keeps
/// the old east fallback.
pub fn java_facing_name(v: i64) -> &'static str {
    use velors_world::level::states::direction_name;
    usize::try_from(v).ok()
        .and_then(|i| Direction::ALL.get(i).copied())
        .map_or("east", direction_name)
}
/// Java facing name -> Bedrock `facing_direction` int, via
/// vendored `level::states::direction_from_name`; unknown
/// names keep the old east (5) fallback.
pub fn bedrock_facing_int(name: &str) -> i64 {
    velors_world::level::states::direction_from_name(name)
        .map_or(5, |d| d as i64)
}
fn opposite_cardinal(name: &str) -> &'static str {
    use velors_world::level::states::{
        direction_from_name, direction_name,
    };
    direction_from_name(name)
        .map_or("west", |d| direction_name(d.opposite()))
}
/// Bedrock `coral_direction` (wall fans only): 0=west,
/// 1=east, 2=north, 3=south -- deliberately NOT the generic
/// `direction` table (0=south, 1=west, 2=north, 3=east).
/// Mirrors `registry::{coral_direction_name,
/// coral_direction_of}` (private there); the partial
/// translator rows below must use these, never the generic
/// table -- sharing it rotated every wall fan.
fn coral_direction_name(i: i64) -> &'static str {
    match i {
        0 => "west", 1 => "east", 2 => "north", _ => "south",
    }
}
fn coral_direction_of(name: &str) -> i64 {
    match name {
        "west" => 0, "east" => 1, "north" => 2, _ => 3,
    }
}

/// Bedrock [`BlockView`] -> Java state. Redstone/tick states are
/// translated semantically; unrecognised Bedrock states are
/// dropped (they have no Java property; tolerant resolution
/// would ignore them anyway, dropping keeps the pair list
/// honest). Direction conventions (BH translator-fix; registry,
/// block_tick and structures all agree): diode
/// `cardinal_direction` is the Bedrock *output* side, Java
/// `facing` is the *input* side, so diode facing INVERTS
/// (placement stores the placer's look direction in Bedrock;
/// Velors `diode_input_signal` reads `rel(pos, facing)`).
/// Torch `torch_facing_direction` is the lean away from the
/// support and Java wall-torch `facing` is that same lean, so
/// it crosses DIRECT. Head/skull `facing_direction` cardinal
/// becomes Java floor `rotation` (0=south, 4=west, 8=north,
/// 12=east). Other notable inversions: hopper
/// `toggle_bit`=powered/locked, Java `enabled` is its
/// negation; fluid `liquid_depth` 0=source, Java `level`
/// 0=source / 1..7 flowing / 8+ falling.
// Huge-mushroom `huge_mushroom_bits` (0..=15 texture-pattern
// enum, not a face mask) decode/encode uses the canonical
// `crate::registry::{HUGE_MUSHROOM_FACES, huge_mushroom_faces,
// huge_mushroom_pattern}` imported at the top of this file --
// the same tables the registry-first translator path uses, so
// this partial fallback cannot drift from it. (The verbatim
// local mirror that used to sit here was removed in the BH
// dedup lane once the registry helpers became `pub(crate)`.)
fn bedrock_to_java_partial(view: &BlockView) -> JavaState {
    let short = view.short();
    // Wall torches are separate Java blocks; lean = facing.
    let torch_lean = view.string("torch_facing_direction");
    let wall_torch = if matches!(torch_lean,
            Some("east" | "west" | "north" | "south")) {
        match short {
            "torch" => Some("wall_torch"),
            "soul_torch" => Some("soul_wall_torch"),
            "redstone_torch" | "unlit_redstone_torch" =>
                Some("redstone_wall_torch"),
            _ => None,
        }
    } else { None };
    let mut out = if let Some(wall) = wall_torch {
        JavaState::new(wall)
    } else if let Some(full) = crate::registry::registry()
        .bedrock_block_to_velors(&view.name)
    {
        // Shared registry name table (direct call); the local
        // table only covers aux/Bedrock-only/unknown names the
        // registry refuses.
        JavaState::new(short_name(&full))
    } else {
        JavaState::new(velors_items::blocks::bedrock_java_name(short))
    };
    // Name-carrying partial rows the registry path handles
    // canonically; the fallback must not lose them either.
    if short == "cauldron" {
        let fill = view.int("fill_level", 0);
        if fill > 0 {
            let liquid = view.string("cauldron_liquid")
                .unwrap_or("water");
            out.name = format!("minecraft:{liquid}_cauldron");
            out.set_int("level", ((fill + 1) / 2).clamp(1, 3));
        }
    }
    if short == "seagrass" {
        match view.string("sea_grass_type") {
            Some("double_bot") | Some("double_top") => {
                out.name = "minecraft:tall_seagrass".to_string();
                out.set("half",
                    if view.string("sea_grass_type")
                        == Some("double_top") {
                        "upper"
                    } else { "lower" });
            }
            _ => {}
        }
    }
    if let Some(n) = short.strip_prefix("light_block_") {
        if let Ok(level) = n.parse::<i64>() {
            out.set_int("level", level.clamp(0, 15));
        }
    }
    if short.ends_with("_double_slab")
        || short.contains("_double_cut_copper_slab")
        || short == "double_cut_copper_slab"
    {
        out.set("type", "double");
    }
    match short {
        "powered_repeater" | "powered_comparator" => {
            out.set_bool("powered", true)
        }
        "unpowered_repeater" | "unpowered_comparator" => {
            out.set_bool("powered", false)
        }
        "lit_redstone_lamp" => out.set_bool("lit", true),
        "redstone_lamp" => out.set_bool("lit", false),
        "lit_redstone_ore" | "lit_deepslate_redstone_ore"
        | "lit_furnace" | "lit_blast_furnace" | "lit_smoker" =>
            out.set_bool("lit", true),
        "redstone_ore" | "deepslate_redstone_ore" | "furnace"
        | "blast_furnace" | "smoker" =>
            out.set_bool("lit", false),
        "redstone_torch" => out.set_bool("lit", true),
        "unlit_redstone_torch" => out.set_bool("lit", false),
        "daylight_detector" => out.set_bool("inverted", false),
        "daylight_detector_inverted" => {
            out.set_bool("inverted", true)
        }
        _ => {}
    }
    if wall_torch.is_some() {
        if let Some(lean) = torch_lean {
            out.set("facing", lean);
        }
    }
    for (key, val) in &view.states {
        let i = match val {
            StateVal::Int(i) => Some(*i),
            StateVal::Bool(b) => Some(*b as i64),
            StateVal::Str(_) => None,
        };
        let s = match val {
            StateVal::Str(s) => Some(s.as_str()),
            _ => None,
        };
        match (key.as_str(), i, s) {
            // --- redstone core ---
            ("redstone_signal", Some(v), _) => {
                if short == "redstone_wire" {
                    out.set_int("power", v.clamp(0, 15));
                } else if matches!(short,
                    "light_weighted_pressure_plate"
                    | "heavy_weighted_pressure_plate") {
                    // Weighted plates carry Java `power`, not
                    // the boolean `powered` of plain plates.
                    out.set_int("power", v.clamp(0, 15));
                } else if short.ends_with("_pressure_plate")
                    || short == "lectern" {
                    out.set_bool("powered", v > 0);
                } else if short == "target"
                    || crate::live48::sculk::is_sensor(short) {
                    out.set_int("power", v.clamp(0, 15));
                }
                // lever/button/daylight/target signal is
                // derived by Velors from powered/inverted;
                // the Bedrock cache value does not cross.
            }
            ("repeater_delay", Some(v), _) => {
                // Bedrock 0..3, Java delay 1..4.
                out.set_int("delay", (v + 1).clamp(1, 4));
            }
            ("output_subtract_bit", Some(v), _) => {
                out.set("mode",
                        if v != 0 { "subtract" } else { "compare" });
            }
            ("output_lit_bit", Some(v), _) => {
                // Name wins (registry convention): powered_/
                // unpowered_comparator already set `powered`
                // from the name split above; output_lit_bit
                // is its front torch and must not overwrite
                // it for mismatched canonical combos.
                if out.get("powered").is_none() {
                    out.set_bool("powered", v != 0);
                }
            }
            ("minecraft:cardinal_direction", _, Some(v)) => {
                // Diodes: Bedrock cardinal is the output side,
                // Java facing the input (invert). Every other
                // cardinal block (chest, furnace, campfire,
                // lectern, ...) is a front direction in both
                // editions (direct) -- the old partial row
                // dropped those facings entirely.
                if matches!(short, "repeater"
                    | "powered_repeater" | "unpowered_repeater"
                    | "comparator" | "powered_comparator"
                    | "unpowered_comparator")
                {
                    out.set("facing", opposite_cardinal(v));
                } else if out.get("facing").is_none() {
                    out.set("facing", v);
                }
            }
            ("minecraft:block_face", _, Some(v)) => {
                if out.get("facing").is_none() {
                    out.set("facing", v);
                }
            }
            ("weirdo_direction", Some(v), _) => {
                // Stairs: 0 east, 1 west, 2 south, 3 north.
                if out.get("facing").is_none() {
                    out.set("facing", match v {
                        0 => "east", 1 => "west",
                        2 => "south", _ => "north",
                    });
                }
            }
            ("direction", Some(v), _) => {
                // 0 south, 1 west, 2 north, 3 east. Cocoa's
                // direction is the log face; Java facing
                // points at the trunk (opposite).
                if out.get("facing").is_none() {
                    let f = match v {
                        0 => "south", 1 => "west",
                        2 => "north", _ => "east",
                    };
                    out.set("facing", if short == "cocoa" {
                        opposite_cardinal(f)
                    } else { f });
                }
            }
            ("coral_direction", Some(v), _) => {
                // Wall fans only, own table: 0 west, 1 east,
                // 2 north, 3 south (see coral_direction_name;
                // NOT the generic direction table above).
                if out.get("facing").is_none() {
                    out.set("facing", coral_direction_name(v));
                }
            }
            ("minecraft:facing_direction", _, Some(v)) => {
                // Observer: Bedrock value is the observed side,
                // which is Java `facing` unchanged.
                out.set("facing", v);
            }
            ("powered_bit", Some(v), _) => {
                out.set_bool("powered", v != 0);
            }
            ("open_bit", Some(v), _) => {
                if short == "lever" {
                    out.set_bool("powered", v != 0);
                } else {
                    out.set_bool("open", v != 0);
                }
            }
            ("button_pressed_bit", Some(v), _) => {
                out.set_bool("powered", v != 0);
            }
            ("lever_direction", _, Some(v)) => {
                let (face, facing) = match v {
                    "down_east_west" => ("floor", "east"),
                    "down_north_south" => ("floor", "north"),
                    "up_east_west" => ("ceiling", "east"),
                    "up_north_south" => ("ceiling", "north"),
                    "north" => ("wall", "north"),
                    "south" => ("wall", "south"),
                    "west" => ("wall", "west"),
                    _ => ("wall", "east"),
                };
                out.set("face", face);
                out.set("facing", facing);
            }
            ("facing_direction", Some(v), _) => {
                if short.ends_with("_button") {
                    // Bedrock: face the button points out of.
                    let (face, facing) = match v {
                        0 => ("ceiling", "north"),
                        1 => ("floor", "north"),
                        2 => ("wall", "north"),
                        3 => ("wall", "south"),
                        4 => ("wall", "west"),
                        _ => ("wall", "east"),
                    };
                    out.set("face", face);
                    out.set("facing", facing);
                } else if short.ends_with("_head")
                    || short.ends_with("_skull") {
                    // Floor head: cardinal -> Java rotation
                    // (0=south, 4=west, 8=north, 12=east;
                    // down/up have no floor rotation and land
                    // on east, matching registry.rs).
                    out.set_int("rotation", match v {
                        3 => 0, 4 => 4, 2 => 8, _ => 12,
                    });
                } else {
                    out.set("facing", java_facing_name(v));
                }
            }
            ("toggle_bit", Some(v), _) if short == "hopper" => {
                out.set_bool("enabled", v == 0);
            }
            ("toggle_bit", Some(v), _) if short == "bell" => {
                out.set_bool("powered", v != 0);
            }
            ("rail_direction", Some(v), _) => {
                out.set("shape", match v {
                    1 => "east_west",
                    2 => "ascending_east",
                    3 => "ascending_west",
                    4 => "ascending_north",
                    5 => "ascending_south",
                    6 => "south_east",
                    7 => "south_west",
                    8 => "north_west",
                    9 => "north_east",
                    _ => "north_south",
                });
            }
            ("rail_data_bit", Some(v), _) => {
                out.set_bool("powered", v != 0);
            }
            ("triggered_bit", Some(v), _) => {
                out.set_bool("triggered", v != 0);
            }
            ("conditional_bit", Some(v), _) => {
                out.set_bool("conditional", v != 0);
            }
            // --- tick / growth / fluid ---
            ("liquid_depth", Some(v), _) => {
                out.set_int("level", v.clamp(0, 15));
            }
            ("growth", Some(v), _) => {
                if short == "pink_petals" {
                    // Java flower_amount 1..=4, not age;
                    // Bedrock growth 4..=7 is canonical
                    // but unreachable in vanilla, so
                    // saturate at 4 (registry convention).
                    out.set_int("flower_amount",
                                (v + 1).clamp(1, 4));
                } else {
                    out.set_int("age", v);
                }
            }
            ("age", Some(v), _) => out.set_int("age", v),
            ("growing_plant_age", Some(v), _)
            | ("twisting_vines_age", Some(v), _)
            | ("weeping_vines_age", Some(v), _) => {
                out.set_int("age", v);
            }
            ("age_bit", Some(v), _) => {
                // Bamboo included: Bedrock age_bit is
                // Java `stage`; Java `age` is thickness
                // (row below). The old bamboo special
                // mapped age_bit -> age and dropped
                // thickness (round-trip loss).
                out.set_int("stage", v.clamp(0, 1));
            }
            ("kelp_age", Some(v), _) => out.set_int("age", v),
            ("moisturized_amount", Some(v), _) => {
                out.set_int("moisture", v.clamp(0, 7));
            }
            ("persistent_bit", Some(v), _) => {
                out.set_bool("persistent", v != 0);
            }
            ("composter_fill_level", Some(v), _) => {
                out.set_int("level", v.clamp(0, 8));
            }
            ("fill_level", Some(v), _)
                if short.contains("cauldron") =>
            {
                // Bedrock fill is 0..6, Java level 1..3 on the
                // *_cauldron name split (set above); the old
                // row clamped the Bedrock scale into 0..3.
                if v > 0 {
                    out.set_int("level",
                                ((v + 1) / 2).clamp(1, 3));
                }
            }
            ("honey_level", Some(v), _) => {
                out.set_int("honey_level", v.clamp(0, 5));
            }
            ("bite_counter", Some(v), _) => {
                out.set_int("bites", v.clamp(0, 6));
            }
            ("height", Some(v), _) if short == "snow_layer" => {
                out.set_int("layers", (v + 1).clamp(1, 8));
            }
            ("pillar_axis", _, Some(v)) => out.set("axis", v),
            ("upper_block_bit", Some(v), _) => {
                // Pale moss carpet upper is a Java-less
                // layer flag and hanging signs carry no
                // Java half either (registry skips both);
                // the old row invented half=upper/lower
                // for them.
                if short != "pale_moss_carpet"
                    && !short.ends_with("_hanging_sign")
                {
                    out.set("half",
                            if v != 0 { "upper" }
                            else { "lower" });
                }
            }
            ("door_hinge_bit", Some(v), _) => {
                out.set("hinge",
                        if v != 0 { "right" } else { "left" });
            }
            ("head_piece_bit", Some(v), _) => {
                out.set("part",
                        if v != 0 { "head" } else { "foot" });
            }
            ("in_wall_bit", Some(v), _) => {
                out.set_bool("in_wall", v != 0);
            }
            ("attached_bit", Some(v), _) => {
                out.set_bool("attached", v != 0);
            }
            ("disarmed_bit", Some(v), _) => {
                out.set_bool("disarmed", v != 0);
            }
            ("end_portal_eye_bit", Some(v), _) => {
                out.set_bool("eye", v != 0);
            }
            // --- partial rows harmonized with the registry ---
            ("upside_down_bit", Some(v), _) => {
                out.set("half",
                        if v != 0 { "top" } else { "bottom" });
            }
            ("minecraft:vertical_half", _, Some(v)) => {
                if out.get("type").is_none() {
                    out.set("type", v);
                }
            }
            ("portal_axis", _, Some(v)) if v != "unknown" => {
                out.set("axis", v);
            }
            ("ground_sign_direction", Some(v), _) => {
                out.set_int("rotation", v.rem_euclid(16));
            }
            ("occupied_bit", Some(v), _) => {
                out.set_bool("occupied", v != 0);
            }
            ("hanging", Some(v), _)
                if matches!(short, "lantern" | "soul_lantern"
                    | "mangrove_propagule") =>
            {
                out.set_bool("hanging", v != 0);
            }
            ("hanging", Some(v), _)
                if short == "pointed_dripstone" =>
            {
                out.set("vertical_direction",
                        if v != 0 { "down" } else { "up" });
            }
            ("extinguished", Some(v), _) => {
                out.set_bool("lit", v == 0);
            }
            ("lit", Some(v), _) => out.set_bool("lit", v != 0),
            ("active", Some(v), _) => {
                out.set_bool("active", v != 0);
            }
            ("natural", Some(v), _) => {
                out.set_bool("natural", v != 0);
            }
            ("drag_down", Some(v), _) => {
                out.set_bool("drag", v != 0);
            }
            ("bloom", Some(v), _) => {
                out.set_bool("bloom", v != 0);
            }
            ("suspended_bit", Some(v), _) => {
                out.set_bool("suspended", v != 0);
            }
            ("explode_bit", Some(v), _) => {
                out.set_bool("unstable", v != 0);
            }
            ("tip", Some(v), _) => out.set_bool("tip", v != 0),
            ("can_summon", Some(v), _) => {
                out.set_bool("can_summon", v != 0);
            }
            ("ominous", Some(v), _) => {
                out.set_bool("ominous", v != 0);
            }
            ("crafting", Some(v), _) => {
                out.set_bool("crafting", v != 0);
            }
            ("respawn_anchor_charge", Some(v), _) => {
                out.set_int("charges", v.clamp(0, 4));
            }
            ("candles", Some(v), _) => {
                out.set_int("candles", (v + 1).clamp(1, 4));
            }
            ("cluster_count", Some(v), _) => {
                out.set_int("pickles", (v + 1).clamp(1, 4));
            }
            ("brushed_progress", Some(v), _) => {
                out.set_int("dusted", v.clamp(0, 3));
            }
            ("propagule_stage", Some(v), _) => {
                out.set_int("stage", v.clamp(0, 4));
            }
            ("stability", Some(v), _) => {
                out.set_int("distance", v.clamp(0, 7));
            }
            ("sculk_sensor_phase", Some(v), _) => {
                out.set("phase", crate::live48::sculk::
                    SensorPhase::from_bedrock_int(v)
                    .java_name());
            }
            ("attachment", _, Some(v)) => {
                if short == "grindstone" {
                    out.set("face", match v {
                        "standing" => "floor",
                        "hanging" => "ceiling",
                        _ => "wall",
                    });
                } else {
                    out.set("attachment", match v {
                        "standing" => "floor",
                        "hanging" => "ceiling",
                        "side" => "single_wall",
                        _ => "double_wall",
                    });
                }
            }
            ("dripstone_thickness", _, Some(v)) => {
                out.set("thickness",
                        if v == "merge" { "tip_merge" } else { v });
            }
            ("big_dripleaf_tilt", _, Some(v)) => {
                out.set("tilt", v);
            }
            ("turtle_egg_count", _, Some(v)) => {
                out.set_int("eggs", match v {
                    "one_egg" => 1, "two_egg" => 2,
                    "three_egg" => 3, _ => 4,
                });
            }
            ("cracked_state", _, Some(v)) => {
                out.set_int("hatch", match v {
                    "no_cracks" => 0, "cracked" => 1, _ => 2,
                });
            }
            ("bamboo_leaf_size", _, Some(v)) => {
                out.set("leaves", match v {
                    "small_leaves" => "small",
                    "large_leaves" => "large",
                    _ => "none",
                });
            }
            ("bamboo_stalk_thickness", _, Some(v)) => {
                out.set_int("age",
                            if v == "thick" { 1 } else { 0 });
            }
            ("orientation", _, Some(v)) => {
                out.set("orientation", v);
            }
            ("vault_state", _, Some(v)) => {
                out.set("vault_state", v);
            }
            ("structure_block_type", _, Some(v)) => {
                out.set("mode", v);
            }
            ("books_stored", Some(v), _) => {
                // 0..=63 slot bitmask, not a count (see the
                // forward row): 32 is slot_5 alone, 42 is
                // slots 1/3/5. The old partial had no arm
                // and dropped every slot.
                for i in 0..6 {
                    out.set_bool(
                        &format!("slot_{i}_occupied"),
                        v & (1 << i) != 0);
                }
            }
            ("brewing_stand_slot_a_bit", Some(v), _) => {
                out.set_bool("has_bottle_0", v != 0);
            }
            ("brewing_stand_slot_b_bit", Some(v), _) => {
                out.set_bool("has_bottle_1", v != 0);
            }
            ("brewing_stand_slot_c_bit", Some(v), _) => {
                out.set_bool("has_bottle_2", v != 0);
            }
            ("trial_spawner_state", Some(v), _) => {
                out.set("trial_spawner_state", match v {
                    1 => "waiting_for_players",
                    2 => "active",
                    3 => "waiting_for_reward_ejection",
                    4 => "ejecting_reward",
                    5 => "cooldown",
                    _ => "inactive",
                });
            }
            ("wall_post_bit", Some(v), _) => {
                out.set_bool("up", v != 0);
            }
            ("vine_direction_bits", Some(v), _) => {
                for (side, m) in [("north", 1), ("east", 2),
                                  ("south", 4), ("west", 8)] {
                    out.set_bool(side, v & m != 0);
                }
                out.set_bool("up", false);
            }
            ("multi_face_direction_bits", Some(v), _) => {
                // True 6-bit face mask (glow lichen etc.).
                for (side, m) in [("down", 1), ("up", 2),
                                  ("north", 4), ("south", 8),
                                  ("west", 16), ("east", 32)] {
                    out.set_bool(side, v & m != 0);
                }
            }
            ("huge_mushroom_bits", Some(v), _) => {
                // 0..=15 texture-pattern enum, not the mask
                // above (see `huge_mushroom_faces`): pattern
                // 6 is cap on top+east, not up+north, and
                // 14/15 are all-faces, not up+north+south /
                // up+north+south+west.
                for (side, on) in HUGE_MUSHROOM_FACES.iter()
                    .zip(huge_mushroom_faces(v)) {
                    out.set_bool(side, on);
                }
            }
            (k, _, Some(v))
                if k.starts_with("wall_connection_type_") =>
            {
                out.set(&k["wall_connection_type_".len()..],
                        if v == "short" { "low" } else { v });
            }
            (k, _, Some(v))
                if k.starts_with("pale_moss_carpet_side_") =>
            {
                // none/short/tall crosses direct (unlike
                // walls, short is not renamed to low).
                out.set(&k["pale_moss_carpet_side_".len()..], v);
            }
            _ => {}
        }
    }
    out
}

/// Java state -> Bedrock [`BlockView`], the inverse of
/// [`bedrock_to_java`] for the redstone/tick set. Java-only
/// properties (wire connection shapes, stair `shape`, door
/// `half` is kept as `upper_block_bit`, ...) that Bedrock
/// derives client-side are dropped; the coordinator's
/// registry fills Bedrock defaults for anything absent.
fn java_to_bedrock_partial(name: &str, props: &[(&str, &str)])
    -> BlockView
{
    let short = short_name(name);
    let get = |k: &str| props.iter().find(|(pk, _)| *pk == k)
        .map(|(_, v)| *v);
    let powered = get("powered") == Some("true");
    let lit = get("lit") == Some("true");
    let bedrock_short: String = match short {
        "repeater" => if powered { "powered_repeater" }
            else { "unpowered_repeater" }.to_string(),
        "comparator" => if powered { "powered_comparator" }
            else { "unpowered_comparator" }.to_string(),
        "redstone_lamp" => if lit { "lit_redstone_lamp" }
            else { "redstone_lamp" }.to_string(),
        "redstone_ore" if lit => "lit_redstone_ore".to_string(),
        "deepslate_redstone_ore" if lit =>
            "lit_deepslate_redstone_ore".to_string(),
        "furnace" | "blast_furnace" | "smoker" if lit =>
            format!("lit_{short}"),
        "wall_torch" => "torch".to_string(),
        "soul_wall_torch" => "soul_torch".to_string(),
        _ if short.ends_with("_wall_head") =>
            short.replace("_wall_head", "_head"),
        _ if short.ends_with("_wall_skull") =>
            short.replace("_wall_skull", "_skull"),
        "redstone_torch" | "redstone_wall_torch" => {
            // Absent `lit` is a lit torch (Java default);
            // only explicit lit=false is unlit.
            if get("lit") == Some("false") {
                "unlit_redstone_torch"
            } else { "redstone_torch" }.to_string()
        }
        "daylight_detector" => {
            if get("inverted") == Some("true") {
                "daylight_detector_inverted"
            } else { "daylight_detector" }.to_string()
        }
        "water" => {
            if get("level") == Some("0") { "water" }
            else { "flowing_water" }.to_string()
        }
        "lava" => {
            if get("level") == Some("0") { "lava" }
            else { "flowing_lava" }.to_string()
        }
        "short_grass" => "short_grass".to_string(),
        "snow" => "snow_layer".to_string(),
        "beetroots" => "beetroot".to_string(),
        "jack_o_lantern" => "lit_pumpkin".to_string(),
        "melon" => "melon_block".to_string(),
        "oak_door" => "wooden_door".to_string(),
        // Generic Bedrock trapdoor is oak; there is no
        // `wooden_trapdoor` block in the 1.21.50 registry.
        "oak_trapdoor" => "trapdoor".to_string(),
        "oak_fence_gate" => "fence_gate".to_string(),
        "oak_button" => "wooden_button".to_string(),
        "oak_pressure_plate" => {
            "wooden_pressure_plate".to_string()
        }
        "oak_sign" => "standing_sign".to_string(),
        "oak_wall_sign" => "wall_sign".to_string(),
        "note_block" => "noteblock".to_string(),
        "powered_rail" => "golden_rail".to_string(),
        "slime_block" => "slime".to_string(),
        "magma_block" => "magma".to_string(),
        "dirt_path" => "grass_path".to_string(),
        "piston_head" => "piston_arm_collision".to_string(),
        "light" => "light_block".to_string(),
        "iron_chain" => "chain".to_string(),
        "snow_block" => "snow".to_string(),
        "nether_portal" => "portal".to_string(),
        "water_cauldron" | "lava_cauldron"
        | "powder_snow_cauldron" => "cauldron".to_string(),
        "tall_seagrass" => "seagrass".to_string(),
        "attached_melon_stem" => "melon_stem".to_string(),
        "attached_pumpkin_stem" => "pumpkin_stem".to_string(),
        "moving_piston" => "piston_arm_collision".to_string(),
        _ if short.starts_with("potted_") => {
            "flower_pot".to_string()
        }
        // Coloured bed/banner: colour is aux in Bedrock, the
        // generic block is the only name-only landing (never
        // the bogus identity `red_bed` etc.).
        _ if ["white", "orange", "magenta", "light_blue",
              "yellow", "lime", "pink", "gray", "light_gray",
              "cyan", "purple", "blue", "brown", "green",
              "red", "black"].iter().any(|c| {
                  short == format!("{c}_bed")
                      || short == format!("{c}_banner")
                      || short == format!("{c}_wall_banner")
              }) =>
        {
            if short.ends_with("_wall_banner") {
                "wall_banner".to_string()
            } else if short.ends_with("_banner") {
                "standing_banner".to_string()
            } else {
                "bed".to_string()
            }
        }
        _ if short.ends_with("_wall_hanging_sign") => {
            short.replace("_wall_hanging_sign", "_hanging_sign")
        }
        _ if get("type") == Some("double")
            && short.ends_with("_slab") =>
        {
            let base = short.strip_suffix("_slab").unwrap();
            if base == "stone" {
                "normal_stone_double_slab".to_string()
            } else if let Some(pre) =
                base.strip_suffix("_cut_copper")
            {
                if pre.is_empty() {
                    "double_cut_copper_slab".to_string()
                } else {
                    format!("{pre}_double_cut_copper_slab")
                }
            } else if base == "cut_copper" {
                "double_cut_copper_slab".to_string()
            } else {
                format!("{base}_double_slab")
            }
        }
        // Shared registry name table (direct call) before the
        // identity fallthrough: bricks -> brick_block,
        // spawner -> mob_spawner, sugar_cane -> reeds, ...
        other => crate::registry::registry()
            .velors_block_to_bedrock(&format!("minecraft:{other}"))
            .map(|full| short_name(&full).to_string())
            .unwrap_or_else(|| other.to_string()),
    };
    let mut view = BlockView::new(&format!("minecraft:{bedrock_short}"));
    let bs = bedrock_short.as_str();
    for &(k, v) in props {
        let iv: Option<i64> = v.parse().ok();
        match k {
            "power" => {
                if let Some(n) = iv {
                    view.set_int("redstone_signal", n.clamp(0, 15));
                }
            }
            "powered" => {
                if bs == "lever" {
                    view.set_int("open_bit", powered as i64);
                    view.set_int("redstone_signal",
                                 if powered { 15 } else { 0 });
                } else if bs.ends_with("_button") {
                    view.set_int("button_pressed_bit",
                                 powered as i64);
                } else if bs.ends_with("_pressure_plate") {
                    view.set_int("redstone_signal",
                                 if powered { 15 } else { 0 });
                } else if matches!(bs, "powered_comparator"
                    | "unpowered_comparator") {
                    view.set_int("output_lit_bit", powered as i64);
                } else if matches!(bs, "golden_rail"
                    | "activator_rail") {
                    view.set_int("rail_data_bit", powered as i64);
                } else if bs == "bell" {
                    view.set_int("toggle_bit", powered as i64);
                } else if matches!(bs, "observer" | "lectern"
                    | "trip_wire" | "tripwire" | "tripwire_hook")
                    || bs.ends_with("copper_bulb")
                {
                    // Only blocks whose registry keys actually
                    // carry powered_bit. Door/trapdoor/fence
                    // gate powered is derived in Bedrock (no
                    // state key), noteblock has no states at
                    // all, bell is toggle_bit above -- writing
                    // powered_bit for them was bogus.
                    view.set_int("powered_bit", powered as i64);
                }
            }
            "delay" => {
                if let Some(n) = iv {
                    view.set_int("repeater_delay",
                                 (n - 1).clamp(0, 3));
                }
            }
            // Comparator mode vs structure-block mode share the
            // Java key; the old separate structure_block arm sat
            // below this one and was unreachable, so structure
            // blocks got a bogus output_subtract_bit and lost
            // their type.
            "mode" if bs == "structure_block" => {
                view = view.with_str("structure_block_type", v);
            }
            "mode" => view.set_int("output_subtract_bit",
                                   (v == "subtract") as i64),
            "locked" => {
                // No Bedrock lock state; Velors recomputes it
                // from side diodes. Recorded nowhere.
            }
            "facing" => {
                if matches!(bs, "powered_repeater"
                    | "unpowered_repeater" | "powered_comparator"
                    | "unpowered_comparator") {
                    view = view.with_str(
                        "minecraft:cardinal_direction",
                        opposite_cardinal(v));
                } else if bs == "observer" {
                    view = view.with_str(
                        "minecraft:facing_direction", v);
                } else if bs == "lever" || bs.ends_with("_button") {
                    // Handled with `face` below (needs both).
                } else if matches!(bs, "torch" | "soul_torch"
                    | "redstone_torch" | "unlit_redstone_torch")
                    && short.contains("wall") {
                    // Lean = Java facing, direct.
                    view = view.with_str(
                        "torch_facing_direction", v);
                } else {
                    // Write every facing key this block actually
                    // has (registry-filtered shotgun, as in
                    // `velors_block_state_to_bedrock`): chest /
                    // furnace cardinal, stair weirdo, door/bell
                    // direction, observer minecraft:facing --
                    // the old row wrote `facing_direction` for
                    // all of them and lost the real facing.
                    let def = crate::registry::registry()
                        .block(&view.name);
                    let has = |k: &str| def.map(|d| {
                        d.state_keys.iter().any(|x| x == k)
                    }).unwrap_or(false);
                    if def.is_none() {
                        view.set_int("facing_direction",
                                     bedrock_facing_int(v));
                    } else {
                        if has("minecraft:cardinal_direction")
                            && matches!(v, "north" | "south"
                                        | "east" | "west")
                        {
                            view = view.with_str(
                                "minecraft:cardinal_direction", v);
                        }
                        if has("minecraft:facing_direction") {
                            view = view.with_str(
                                "minecraft:facing_direction", v);
                        }
                        if has("minecraft:block_face") {
                            view = view.with_str(
                                "minecraft:block_face", v);
                        }
                        if has("weirdo_direction") {
                            view.set_int("weirdo_direction",
                                match v {
                                    "east" => 0, "west" => 1,
                                    "south" => 2, _ => 3,
                                });
                        }
                        if has("direction")
                            || has("coral_direction")
                        {
                            // Cocoa direction is the log face
                            // (opposite Java facing).
                            let f = if bs == "cocoa" {
                                opposite_cardinal(v)
                            } else { v };
                            let d = match f {
                                "south" => 0, "west" => 1,
                                "north" => 2, _ => 3,
                            };
                            if has("direction") {
                                view.set_int("direction", d);
                            }
                            if has("coral_direction") {
                                // Own table (0 west, 1 east,
                                // 2 north, 3 south), not `d`.
                                view.set_int("coral_direction",
                                    coral_direction_of(f));
                            }
                        }
                        if has("facing_direction") {
                            view.set_int("facing_direction",
                                         bedrock_facing_int(v));
                        }
                        if has("torch_facing_direction")
                            && matches!(v, "north" | "south"
                                        | "east" | "west")
                        {
                            view = view.with_str(
                                "torch_facing_direction", v);
                        }
                    }
                }
            }
            "face" => {
                let facing = get("facing").unwrap_or("north");
                if bs == "lever" {
                    let dir = match (v, facing) {
                        ("floor", "east" | "west") => {
                            "down_east_west"
                        }
                        ("floor", _) => "down_north_south",
                        ("ceiling", "east" | "west") => {
                            "up_east_west"
                        }
                        ("ceiling", _) => "up_north_south",
                        ("wall", "north") => "north",
                        ("wall", "south") => "south",
                        ("wall", "west") => "west",
                        _ => "east",
                    };
                    view = view.with_str("lever_direction", dir);
                } else if bs.ends_with("_button") {
                    let fd = match v {
                        "floor" => 1,
                        "ceiling" => 0,
                        _ => bedrock_facing_int(facing),
                    };
                    view.set_int("facing_direction", fd);
                }
            }
            "rotation" => {
                if !(bs.ends_with("_head")
                    || bs.ends_with("_skull"))
                {
                    if let Some(n) = iv {
                        view.set_int("ground_sign_direction",
                                     n.rem_euclid(16));
                    }
                } else {
                    if let Some(n) = iv {
                        // 0=south, 4=west, 8=north, 12=east.
                        // CARDINALS here is [north, east, south,
                        // west]; south is index 2, +4 rotation
                        // steps +1 index (east/west not swapped).
                        let idx = (2 + n.div_euclid(4))
                            .rem_euclid(4) as usize;
                        view.set_int("facing_direction",
                            bedrock_facing_int(
                                ["north", "east", "south", "west"]
                                    [idx]));
                    }
                }
            }
            "open" => view.set_int("open_bit",
                                   (v == "true") as i64),
            "enabled" if bs == "hopper" => {
                view.set_int("toggle_bit", (v != "true") as i64);
            }
            "shape" if bs.ends_with("_rail") || bs == "rail" => {
                // Shape -> direction owned by rails.rs.
                view.set_int("rail_direction",
                    velors_world::level::RailShape::parse(v)
                        .bedrock_direction() as i64);
            }
            "triggered" => view.set_int("triggered_bit",
                                        (v == "true") as i64),
            "conditional" => view.set_int("conditional_bit",
                                          (v == "true") as i64),
            "level" => {
                if let Some(n) = iv {
                    if matches!(bs, "water" | "flowing_water"
                        | "lava" | "flowing_lava") {
                        view.set_int("liquid_depth", n.clamp(0, 15));
                    } else if bs == "composter" {
                        view.set_int("composter_fill_level",
                                     n.clamp(0, 8));
                    } else if bs.contains("cauldron") {
                        // Java level 1..3 -> Bedrock fill 2/4/6
                        // (old row wrote the Java scale raw).
                        view.set_int("fill_level",
                                     (n * 2).clamp(0, 6));
                    }
                }
            }
            "age" => {
                if let Some(n) = iv {
                    if bs == "bamboo" {
                        // Java age -> thickness only;
                        // stage -> age_bit (row below).
                        view = view.with_str(
                            "bamboo_stalk_thickness",
                            if n != 0 { "thick" }
                            else { "thin" });
                    } else if bs == "kelp" || bs == "kelp_plant" {
                        view.set_int("kelp_age", n);
                    } else if matches!(bs, "reeds" | "sugar_cane"
                        | "cactus" | "chorus_flower") {
                        view.set_int("age", n);
                    } else {
                        view.set_int("growth", n);
                    }
                }
            }
            "stage" => {
                if let Some(n) = iv {
                    if bs == "mangrove_propagule" {
                        view.set_int("propagule_stage",
                                     n.clamp(0, 4));
                    } else {
                        view.set_int("age_bit", n.clamp(0, 1));
                    }
                }
            }
            "moisture" => {
                if let Some(n) = iv {
                    view.set_int("moisturized_amount",
                                 n.clamp(0, 7));
                }
            }
            "persistent" => view.set_int("persistent_bit",
                                         (v == "true") as i64),
            "honey_level" => {
                if let Some(n) = iv {
                    view.set_int("honey_level", n.clamp(0, 5));
                }
            }
            "bites" => {
                if let Some(n) = iv {
                    view.set_int("bite_counter", n.clamp(0, 6));
                }
            }
            "layers" => {
                if let Some(n) = iv {
                    view.set_int("height", (n - 1).clamp(0, 7));
                }
            }
            "axis" => {
                if bs == "portal" {
                    view = view.with_str("portal_axis", v);
                } else {
                    view = view.with_str("pillar_axis", v);
                }
            }
            "half" => {
                match v {
                    // Stairs/trapdoors: upside_down_bit (the
                    // old row dropped trapdoor/stair half).
                    "top" => view.set_int("upside_down_bit", 1),
                    "bottom" => {
                        view.set_int("upside_down_bit", 0)
                    }
                    "upper" => {
                        view.set_int("upper_block_bit", 1);
                        if bs == "seagrass" {
                            view = view.with_str(
                                "sea_grass_type", "double_top");
                        }
                    }
                    "lower" => {
                        view.set_int("upper_block_bit", 0);
                        if bs == "seagrass" {
                            view = view.with_str(
                                "sea_grass_type", "double_bot");
                        }
                    }
                    _ => {}
                }
            }
            "type" => {
                if matches!(v, "top" | "bottom") {
                    view = view.with_str(
                        "minecraft:vertical_half", v);
                }
                // double: name split above; chest single/left/
                // right has no Bedrock state (derived).
            }
            "hinge" => view.set_int("door_hinge_bit",
                                    (v == "right") as i64),
            "part" => view.set_int("head_piece_bit",
                                   (v == "head") as i64),
            "in_wall" => view.set_int("in_wall_bit",
                                      (v == "true") as i64),
            "attached" => view.set_int("attached_bit",
                                       (v == "true") as i64),
            "disarmed" => view.set_int("disarmed_bit",
                                       (v == "true") as i64),
            "eye" => view.set_int("end_portal_eye_bit",
                                  (v == "true") as i64),
            // --- partial rows harmonized with the registry ---
            "occupied" => view.set_int("occupied_bit",
                                       (v == "true") as i64),
            "hanging" => {
                if bs == "pointed_dripstone" {
                    // handled by vertical_direction below
                } else {
                    view.set_int("hanging", (v == "true") as i64);
                }
            }
            "vertical_direction" => {
                view.set_int("hanging", (v == "down") as i64);
            }
            "lit" => {
                if matches!(bs, "campfire" | "soul_campfire") {
                    view.set_int("extinguished",
                                 (v != "true") as i64);
                } else if bs.ends_with("_candle")
                    || bs == "candle"
                {
                    view.set_int("lit", (v == "true") as i64);
                }
                // lit_* name splits already consumed it.
            }
            "active" => view.set_int("active",
                                     (v == "true") as i64),
            "natural" => view.set_int("natural",
                                      (v == "true") as i64),
            "drag" => view.set_int("drag_down",
                                   (v == "true") as i64),
            "bloom" => view.set_int("bloom",
                                    (v == "true") as i64),
            "suspended" => view.set_int("suspended_bit",
                                        (v == "true") as i64),
            "unstable" => view.set_int("explode_bit",
                                       (v == "true") as i64),
            "tip" => view.set_int("tip", (v == "true") as i64),
            "can_summon" => view.set_int("can_summon",
                                         (v == "true") as i64),
            "ominous" => view.set_int("ominous",
                                      (v == "true") as i64),
            "crafting" => view.set_int("crafting",
                                       (v == "true") as i64),
            "charges" => {
                if let Some(n) = iv {
                    view.set_int("respawn_anchor_charge",
                                 n.clamp(0, 4));
                }
            }
            "candles" => {
                if let Some(n) = iv {
                    view.set_int("candles", (n - 1).clamp(0, 3));
                }
            }
            "pickles" => {
                if let Some(n) = iv {
                    view.set_int("cluster_count",
                                 (n - 1).clamp(0, 3));
                }
            }
            "dusted" => {
                if let Some(n) = iv {
                    view.set_int("brushed_progress",
                                 n.clamp(0, 3));
                }
            }
            "distance" if bs == "scaffolding" => {
                if let Some(n) = iv {
                    view.set_int("stability", n.clamp(0, 7));
                }
            }
            "phase" => view.set_int("sculk_sensor_phase",
                match v {
                    "active" => crate::live48::sculk::
                        SensorPhase::Active,
                    "cooldown" => crate::live48::sculk::
                        SensorPhase::Cooldown,
                    _ => crate::live48::sculk::
                        SensorPhase::Inactive,
                }.bedrock_int()),
            "attachment" => {
                view = view.with_str("attachment", match v {
                    "floor" => "standing",
                    "ceiling" => "hanging",
                    "single_wall" => "side",
                    _ => "multiple",
                });
            }
            "thickness" => {
                view = view.with_str("dripstone_thickness",
                    if v == "tip_merge" { "merge" } else { v });
            }
            "tilt" => {
                view = view.with_str("big_dripleaf_tilt", v);
            }
            "eggs" => {
                if let Some(n) = iv {
                    view = view.with_str("turtle_egg_count",
                        match n {
                            1 => "one_egg", 2 => "two_egg",
                            3 => "three_egg", _ => "four_egg",
                        });
                }
            }
            "hatch" => {
                if let Some(n) = iv {
                    view = view.with_str("cracked_state",
                        match n {
                            0 => "no_cracks",
                            1 => "cracked",
                            _ => "max_cracked",
                        });
                }
            }
            "leaves" => {
                view = view.with_str("bamboo_leaf_size",
                    match v {
                        "small" => "small_leaves",
                        "large" => "large_leaves",
                        _ => "no_leaves",
                    });
            }
            "orientation" => {
                view = view.with_str("orientation", v);
            }
            "vault_state" => {
                view = view.with_str("vault_state", v);
            }
            "berries" if v == "true"
                && bs.contains("cave_vines") =>
            {
                view.name = if bs == "cave_vines" {
                    "minecraft:cave_vines_head_with_berries"
                        .to_string()
                } else {
                    "minecraft:cave_vines_body_with_berries"
                        .to_string()
                };
            }
            "has_bottle_0" => view.set_int(
                "brewing_stand_slot_a_bit", (v == "true") as i64),
            "has_bottle_1" => view.set_int(
                "brewing_stand_slot_b_bit", (v == "true") as i64),
            "has_bottle_2" => view.set_int(
                "brewing_stand_slot_c_bit", (v == "true") as i64),
            "flower_amount" => {
                // Pink petals only: Bedrock growth is
                // flower_amount - 1 (the old partial had
                // no arm and dropped the amount).
                if let Some(n) = iv {
                    view.set_int("growth",
                                 (n - 1).clamp(0, 3));
                }
            }
            "trial_spawner_state" => {
                view.set_int("trial_spawner_state", match v {
                    "waiting_for_players" => 1,
                    "active" => 2,
                    "waiting_for_reward_ejection" => 3,
                    "ejecting_reward" => 4,
                    "cooldown" => 5,
                    _ => 0,
                });
            }
            "north" | "east" | "south" | "west"
                if bs == "pale_moss_carpet"
                    && matches!(v, "none" | "short" | "tall") =>
            {
                // Carpet side connections cross direct;
                // guarded to the carpet so a wall's
                // none/tall never lands here.
                view = view.with_str(
                    &format!("pale_moss_carpet_side_{k}"), v);
            }
            "north" | "east" | "south" | "west"
                if matches!(v, "none" | "low" | "tall") =>
            {
                // Wall connection (wire/fence shapes are
                // boolean/side values and stay dropped:
                // Bedrock derives them from neighbours).
                view = view.with_str(
                    &format!("wall_connection_type_{k}"),
                    if v == "low" { "short" } else { v });
            }
            "up" if bs.ends_with("_wall") => {
                view.set_int("wall_post_bit",
                             (v == "true") as i64);
            }
            _ => {}
        }
    }
    if matches!(short, "torch" | "soul_torch" | "redstone_torch") {
        view = view.with_str("torch_facing_direction", "top");
    }
    if matches!(short, "water_cauldron" | "lava_cauldron"
                | "powder_snow_cauldron")
    {
        view = view.with_str("cauldron_liquid",
            if short == "powder_snow_cauldron" {
                "powder_snow"
            } else {
                short.split('_').next().unwrap_or("water")
            });
        if view.states.iter()
            .all(|(k, _)| k != "fill_level")
        {
            view.set_int("fill_level", 2);
        }
    }
    if short == "light" {
        let level = get("level")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(15).clamp(0, 15);
        view.name = format!("minecraft:light_block_{level}");
    }
    // Chiseled bookshelf slots -> books_stored bitmask
    // (0..=63, slot i = bit i), not a count: a lone
    // slot_5_occupied is 32, slots 1/3/5 are 42. Any
    // present slot prop writes the mask (missing slots
    // are Java's default false), so an explicit all-false
    // set is mask 0 rather than a silent default-fill;
    // same convention as the registry-first path.
    if (0..6).any(|i| {
        get(&format!("slot_{i}_occupied")).is_some()
    }) {
        let mask: i64 = (0..6)
            .filter(|i| {
                get(&format!("slot_{i}_occupied"))
                    == Some("true")
            })
            .map(|i| 1i64 << i).sum();
        view.set_int("books_stored", mask);
    }
    // Boolean side props -> vine / multi-face / mushroom bits
    // (only for the blocks that carry those keys).
    if let Some(def) = crate::registry::registry()
        .block(&view.name)
    {
        let has = |k: &str| {
            def.state_keys.iter().any(|x| x == k)
        };
        if has("vine_direction_bits") {
            let mut bits = 0i64;
            for (side, m) in [("north", 1), ("east", 2),
                              ("south", 4), ("west", 8)] {
                if get(side) == Some("true") { bits |= m; }
            }
            view.set_int("vine_direction_bits", bits);
        }
        if has("multi_face_direction_bits") {
            // True 6-bit face mask (glow lichen etc.).
            let mut bits = 0i64;
            for (side, m) in [("down", 1), ("up", 2),
                              ("north", 4), ("south", 8),
                              ("west", 16), ("east", 32)] {
                if get(side) == Some("true") { bits |= m; }
            }
            view.set_int("multi_face_direction_bits", bits);
        }
        if has("huge_mushroom_bits")
            && HUGE_MUSHROOM_FACES.iter()
                .any(|side| get(side).is_some())
        {
            // Pattern enum, not a 6-bit face mask (see
            // `huge_mushroom_pattern`): all faces true is
            // 14/15, never the non-canonical mask 63.
            // Missing face props default to Java's `true`;
            // no face props at all writes nothing, keeping
            // the Bedrock default (14 cap / 15 stem) instead
            // of forcing pores (0). Same convention as the
            // registry-first path.
            let faces = HUGE_MUSHROOM_FACES
                .map(|side| get(side) != Some("false"));
            view.set_int("huge_mushroom_bits",
                huge_mushroom_pattern(
                    short == "mushroom_stem", faces));
        }
    }
    view
}

/// Bedrock [`BlockView`] -> Java state: shared registry
/// translator first (full canonical state, direct call), the
/// tolerant partial table only when the strict translator
/// refuses (extra live states, aux/Bedrock-only names).
/// See the module doc for the harmonization notes.
pub fn bedrock_to_java(view: &BlockView) -> JavaState {
    let plain: Vec<(String, crate::registry::StateValue)> =
        view.states.iter().map(|(k, v)| {
            (k.clone(), match v {
                StateVal::Int(i) =>
                    crate::registry::StateValue::Int(*i),
                StateVal::Bool(b) =>
                    crate::registry::StateValue::Int(*b as i64),
                StateVal::Str(s) =>
                    crate::registry::StateValue::Str(s.clone()),
            })
        }).collect();
    if let Some(state) = crate::registry::registry()
        .bedrock_block_state_to_velors(&view.name, &plain)
    {
        let mut out = JavaState {
            name: state.name, props: state.props,
        };
        // Live signal cache the canonical registry cannot
        // carry (target/sculk have no Bedrock state key):
        // keep it crossing as Java `power`.
        if (view.short() == "target"
            || crate::live48::sculk::is_sensor(view.short()))
            && out.get("power").is_none()
        {
            if let Some((_, v)) = view.states.iter()
                .find(|(k, _)| k == "redstone_signal")
            {
                let n = match v {
                    StateVal::Int(i) => *i,
                    StateVal::Bool(b) => *b as i64,
                    StateVal::Str(_) => 0,
                };
                out.set_int("power", n.clamp(0, 15));
            }
        }
        return out;
    }
    bedrock_to_java_partial(view)
}

/// Java state -> Bedrock [`BlockView`]: shared registry
/// translator first (canonical Bedrock state), tolerant
/// partial table only when it refuses (Java-only connection
/// shapes, aux-colour names, unknown props).
pub fn java_to_bedrock(name: &str, props: &[(&str, &str)])
    -> BlockView
{
    let java_name = if short_name(name) == "iron_chain" {
        "minecraft:chain".to_string()
    } else {
        velors_items::recipe_sources::qualified(name)
    };
    let state = crate::registry::VelorsBlockState {
        name: java_name,
        props: props.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    };
    let mut view = if let Some(bedrock) =
        crate::registry::registry()
            .velors_block_state_to_bedrock(&state)
    {
        BlockView {
            name: bedrock.name,
            states: bedrock.states.into_iter().map(|(k, v)| {
                (k, match v {
                    crate::registry::StateValue::Int(i) =>
                        StateVal::Int(i),
                    crate::registry::StateValue::Str(s) =>
                        StateVal::Str(s),
                })
            }).collect(),
        }
    } else {
        java_to_bedrock_partial(name, props)
    };
    // Two registry-default disagreements the partial table
    // already harmonizes (and `structures` stamps the same
    // way); without this the registry-first path above
    // silently undid both:
    // * Standing torch: the canonical registry default is
    //   `torch_facing_direction=unknown`, but a Java standing
    //   torch (no `facing`) is Bedrock `top` -- attachment
    //   support/rendering treat `unknown` as floating. Wall
    //   torches land on the same Bedrock names with a
    //   cardinal lean and are untouched.
    // * Fluid name follows the level: Java has one
    //   `water`/`lava` name, Bedrock splits source
    //   (`water`, depth 0) from `flowing_water` (depth > 0,
    //   incl. falling). The registry reverse resolves the
    //   identity name at every depth, so a flowing round
    //   trip landed back as source-named `water` (the
    //   registry's own canonical round-trip convention is
    //   the level-follows-name split). Only rename when a
    //   depth is actually present, so the partial table's
    //   depth-less fallback keeps its name.
    if matches!(view.short(), "torch" | "soul_torch"
                | "redstone_torch" | "unlit_redstone_torch")
        && matches!(view.string("torch_facing_direction"),
                    None | Some("unknown"))
    {
        view = view.with_str("torch_facing_direction", "top");
    }
    if matches!(view.short(), "water" | "lava"
                | "flowing_water" | "flowing_lava")
    {
        if let Some((_, depth)) = view.states.iter()
            .find(|(k, _)| k == "liquid_depth")
        {
            let depth = match depth {
                StateVal::Int(i) => *i,
                StateVal::Bool(b) => *b as i64,
                StateVal::Str(_) => 0,
            };
            let base = view.short()
                .strip_prefix("flowing_")
                .unwrap_or(view.short())
                .to_string();
            view.name = if depth == 0 {
                format!("minecraft:{base}")
            } else {
                format!("minecraft:flowing_{base}")
            };
        }
    }
    view
}

/// Shared handle: one bridge, attached to both the block-tick
/// and redstone engines so Velors scheduled ticks, neighbour
/// updates and piston block events have a single owner.
pub type SharedVelorsBridge = Arc<Mutex<VelorsBridge>>;

/// The prepared per-state block facts the shipped attach loaded,
/// installed once by [`VelorsBridge::load`] so the entities
/// shadow level can seed its snapshot cells from the real table
/// (`BlockFacts::intern_bedrock_name_prepared`) instead of only
/// the curated name-known set. `None` until an attach with
/// prepared resources succeeds; never synthesized. A second
/// attach does not replace it (one prepared table per process,
/// like the item catalog).
static PREPARED_BLOCK_FACTS: std::sync::OnceLock<
    Arc<velors_items::blocks::BlockFacts>,
> = std::sync::OnceLock::new();

/// The installed prepared block facts, if the attach loaded any.
pub fn prepared_block_facts(
) -> Option<Arc<velors_items::blocks::BlockFacts>> {
    PREPARED_BLOCK_FACTS.get().cloned()
}

/// Direct Velors tick/redstone driver over a Bedrock
/// [`BlockWorld`]. Owns the Java registry + behaviour tables
/// (loaded once from prepared Velors resources) and one
/// Velors `Ticks` queue set per Bedrock dimension.
pub struct VelorsBridge {
    registry: Arc<velors_world::registry::BlockRegistry>,
    behaviours: Arc<velors_world::level::Behaviours>,
    /// Per-state block facts loaded by the same attach
    /// (`BlockFacts::load`): running that loader here is what makes
    /// `velors_core::background_writes` count a real producer in
    /// the shipped server (its snapshot store spawns through it).
    /// `None` when the facts load failed or the bridge was built
    /// from parts; attach itself stays usable either way.
    block_facts: Option<Arc<velors_items::blocks::BlockFacts>>,
    ticks: HashMap<i32, velors_world::level::Ticks>,
    /// Level chunk alias, handed to each dimension's
    /// Velors `Ticks` (scheduled ticks/block events key
    /// by stored position).
    alias: LevelAlias,
    random: LegacyRandom,
    seed: i32,
    /// Mirrored from `TickConfig` by the engines each tick.
    pub random_tick_speed: i32,
    pub fire_tick: bool,
    /// Bedrock names with no Java registry entry (read as air),
    /// counted so the coordinator can see what is unmapped
    /// instead of it silently vanishing.
    unmapped: HashMap<String, u64>,
    /// Block writes Velors made through the bridge.
    writes: u64,
}

/// Velors note-block sound id -> instrument name, via the
/// vendored `level::data::INSTRUMENTS` table (all 27
/// `NoteBlockInstrument` serialized names). Velors emits
/// `minecraft:block.note_block.<instrument>`, mob heads
/// `...note_block.imitate.<instrument>` with dragon spelled
/// `ender_dragon` (level/redstone.rs `note_trigger_event`);
/// the suffix after the last dot is looked up exactly, so
/// `iron_xylophone` is not shadowed by `xylophone` as the
/// old substring match did. Unknown suffixes answer `harp`,
/// the old default (and `INSTRUMENTS[0]`).
pub fn note_instrument_from_sound(sound: &str) -> &'static str {
    let suffix = sound.rsplit('.').next().unwrap_or(sound);
    let suffix = if suffix == "ender_dragon" {
        "dragon"
    } else {
        suffix
    };
    velors_world::level::data::INSTRUMENTS
        .iter()
        .copied()
        .find(|name| *name == suffix)
        .unwrap_or("harp")
}

impl VelorsBridge {
    /// Load registry + behaviours from a prepared Velors
    /// resources directory. Required files (all five, read by
    /// `level::data::load_registry` / `Behaviours::load`):
    /// `facts.json`, `block-behaviours.json`,
    /// `gameplay-facts.json`, `block-tags.json`,
    /// `cached-collision.nbt`. Optional (missing = empty):
    /// `data/minecraft/tags/item/**`,
    /// `data/*/tags/fluid/**`. These come from Velors's
    /// `velors-prepare` over a Java install (output default
    /// `.local/velors-client/<version>`, vendored
    /// `VANILLA_VERSION` 26.3); they are NOT in this repo, in
    /// velors, or in the Velors clone, and are not bundled
    /// in the APK -- the coordinator must ship/copy the
    /// directory to a path the server can read (e.g. under
    /// `cfg.data_dir`) first.
    ///
    /// Exact server attach steps (coordinator, `src/server.rs`;
    /// docs/LIGHT_INTEGRATOR_SPEC.md Track B -- this replaces
    /// the older engines-into-locals + direct-`load` recipe,
    /// do not resurrect it): bind the `Game { ... }` literal
    /// to `let mut game`, then probe + one-call attach, never
    /// failing startup over the bridge:
    /// `let res_dir = std::env::var_os("BH_VELORS_RESOURCES")`
    /// `.map(PathBuf::from).unwrap_or_else(||`
    /// `cfg.data_dir.join("velors-resources"));`
    /// `let missing = VelorsBridge::missing_resources(&res_dir);`
    /// if empty, `game.block_tick.try_attach_velors(&res_dir,`
    /// `cfg.world_seed)` -> on `Ok(bridge)` share the SAME
    /// handle via `game.redstone.attach_velors(bridge)` (one
    /// owner of Velors scheduled ticks / piston events) and
    /// log attached; on `Err(e)` log it and stay native. If
    /// `missing` is non-empty, log the names + `res_dir` and
    /// stay native -- that is the honest current state: the
    /// five files exist nowhere in this repo (re-verified
    /// 2026-12-16), they are prepared by each player from a
    /// Java 26.3 install + JDK 25, are NOT bundled in the APK
    /// and must not be synthesized. Log before/after attach:
    /// first load over ~70 MB of sources may take seconds on
    /// a phone. Verify after attach: both engines'
    /// `velors_ready()`, then bridge `writes()`/`unmapped()`
    /// after some ticks. Known attached-mode wart, coordinator
    /// decision: double neighbour update (immediate
    /// `RedstoneEngine` drive + queued bridge notify).
    /// Errors (missing resources) leave the caller on the
    /// native engines -- attach only on `Ok`.
    /// The five prepared-resource files [`Self::load`]
    /// requires, in load order.
    pub const REQUIRED_RESOURCE_FILES: [&'static str; 5] =
        velors_world::level::data::REQUIRED_RESOURCE_FILES;

    /// Which required resource files are absent (or not regular
    /// files) under `resources_dir`, without attempting a load.
    /// Coordinator readiness probe: log the missing names and
    /// stay on the native engines instead of failing `load`
    /// opaquely. Empty = [`Self::load`] can be attempted (file
    /// contents are still validated by Velors itself).
    pub fn missing_resources(
        resources_dir: &std::path::Path,
    ) -> Vec<&'static str> {
        velors_world::level::data::missing_resources(resources_dir)
    }

    /// True when every required resource file is present.
    pub fn resources_ready(resources_dir: &std::path::Path)
        -> bool
    {
        Self::missing_resources(resources_dir).is_empty()
    }

    pub fn load(resources_dir: &std::path::Path, seed: i64)
        -> std::io::Result<SharedVelorsBridge>
    {
        let registry = velors_world::level::data::load_registry(
            resources_dir)?;
        let behaviours = velors_world::level::Behaviours::load(
            &registry, resources_dir)?;
        // Run the block-facts loader on this shipped-server attach
        // path: on a source load it stores its cache snapshot on a
        // background thread counted by
        // `velors_core::background_writes`, which the shutdown
        // waits drain. A facts failure does not sink the attach
        // (the tick/redstone bridge does not read facts yet); it
        // leaves `block_facts` empty, never a fabricated table.
        // On success the table is also installed process-wide
        // (`prepared_block_facts`) so the entities shadow level
        // seeds snapshot cells from it -- the loader's output is
        // consumed, not only counted for the log.
        let block_facts =
            velors_items::blocks::BlockFacts::load(
                resources_dir, &registry)
            .ok()
            .map(Arc::new);
        if let Some(facts) = &block_facts {
            let _ = PREPARED_BLOCK_FACTS.set(facts.clone());
        }
        let mut bridge = VelorsBridge::from_parts(
            Arc::new(registry), Arc::new(behaviours), seed);
        bridge.block_facts = block_facts;
        Ok(Arc::new(Mutex::new(bridge)))
    }
    pub fn from_parts(
        registry: Arc<velors_world::registry::BlockRegistry>,
        behaviours: Arc<velors_world::level::Behaviours>,
        seed: i64,
    ) -> Self {
        VelorsBridge {
            registry,
            behaviours,
            block_facts: None,
            ticks: HashMap::new(),
            alias: LevelAlias::default(),
            random: LegacyRandom::new(seed),
            seed: seed as i32,
            random_tick_speed: 1,
            fire_tick: true,
            unmapped: HashMap::new(),
            writes: 0,
        }
    }
    pub fn registry(
        &self,
    ) -> &Arc<velors_world::registry::BlockRegistry> {
        &self.registry
    }
    pub fn behaviours(
        &self,
    ) -> &Arc<velors_world::level::Behaviours> {
        &self.behaviours
    }
    /// The block facts the attach loaded, when it could.
    pub fn block_facts(
        &self,
    ) -> Option<&Arc<velors_items::blocks::BlockFacts>> {
        self.block_facts.as_ref()
    }
    pub fn unmapped(&self) -> &HashMap<String, u64> {
        &self.unmapped
    }
    pub fn writes(&self) -> u64 { self.writes }

    /// Bedrock view -> Velors Java state id (tolerant:
    /// invalid/missing properties keep Java defaults).
    /// `None` = block name unknown to the Java registry.
    pub fn state_id(&self, view: &BlockView)
        -> Option<velors_world::registry::BlockStateId>
    {
        let java = bedrock_to_java(view);
        let props: Vec<(&str, &str)> = java.props.iter()
            .map(|(k, v)| (k.as_str(), v.as_str())).collect();
        self.registry.tolerant_state_id(&java.name, &props)
    }
    /// Velors Java state id -> Bedrock view.
    pub fn view_of(
        &self,
        id: velors_world::registry::BlockStateId,
    ) -> Option<BlockView> {
        let state = self.registry.state(id)?;
        let props: Vec<(&str, &str)> = state.properties.iter()
            .map(|(k, v)| (k.as_str(), v.as_str())).collect();
        Some(java_to_bedrock(&state.name, &props))
    }
    /// Install the level's chunk alias on every
    /// dimension's Velors `Ticks`, present and future.
    pub fn set_alias(&mut self, alias: LevelAlias) {
        self.alias = alias;
        for ticks in self.ticks.values_mut() {
            ticks.set_alias(self.alias.clone());
        }
    }

    fn ensure_ticks(&mut self, dim: i32) {
        if !self.ticks.contains_key(&dim) {
            let seed = self.seed;
            let mut ticks =
                velors_world::level::Ticks::new(seed);
            ticks.set_alias(self.alias.clone());
            self.ticks.insert(dim, ticks);
        }
    }

    /// One full Velors block tick for every dimension touched
    /// by `changed` / `loaded_sections`, in vanilla order:
    /// neighbour/shape updates for queued changes, scheduled
    /// block+fluid ticks, random ticks, piston block events,
    /// moving-piston block-entity ticks. `LevelEvent`s map to
    /// [`Effect`]s appended to `effects`.
    pub fn tick(&mut self, world: &mut dyn BlockWorld, now: u64,
                ctx: &TickCtx, changed: &[(i32, Pos)],
                loaded_sections: &[(i32, i32, i32, i32)],
                effects: &mut Vec<Effect>) {
        let mut dims: Vec<i32> = Vec::new();
        for &(dim, _) in changed {
            if !dims.contains(&dim) { dims.push(dim); }
        }
        for &(dim, ..) in loaded_sections {
            if !dims.contains(&dim) { dims.push(dim); }
        }
        if dims.is_empty() { dims.push(0); }
        for dim in dims {
            self.tick_dim(world, dim, now, ctx, changed,
                          loaded_sections, effects);
        }
    }

    fn tick_dim(&mut self, world: &mut dyn BlockWorld, dim: i32,
                now: u64, ctx: &TickCtx,
                changed: &[(i32, Pos)],
                loaded_sections: &[(i32, i32, i32, i32)],
                effects: &mut Vec<Effect>) {
        use velors_core::position::ChunkPos;
        let behaviours = self.behaviours.clone();
        let registry = self.registry.clone();
        // Register ticking chunks (scheduled ticks in
        // unregistered chunks are dropped by Velors, vanilla
        // `LevelTicks` semantics) and collect random-tick
        // sections per chunk.
        let mut sections: HashMap<(i32, i32), Vec<i32>> =
            HashMap::new();
        for &(d, cx, sy, cz) in loaded_sections {
            if d == dim {
                sections.entry((cx, cz)).or_default().push(sy);
            }
        }
        for &(d, pos) in changed {
            if d == dim {
                sections.entry((pos.0.div_euclid(16),
                                pos.2.div_euclid(16)))
                    .or_default();
            }
        }
        self.ensure_ticks(dim);
        {
            let ticks = self.ticks.get_mut(&dim)
                .expect("ticks just ensured");
            for &(cx, cz) in sections.keys() {
                let _ = ticks.add_empty_chunk(ChunkPos::new(cx, cz));
            }
        }
        let mut events: Vec<velors_world::level::LevelEvent> =
            Vec::new();
        let mut unmapped: Vec<String> = Vec::new();
        let mut writes = 0u64;
        {
            let ticks = self.ticks.get_mut(&dim)
                .expect("ticks just ensured");
            let mut level = BridgeLevel {
                world,
                behaviours: behaviours.clone(),
                dim,
                registry: &registry,
                random: &mut self.random,
                time: now as i64,
                ctx: *ctx,
                random_tick_speed: self.random_tick_speed,
                fire_tick: self.fire_tick,
                events: &mut events,
                unmapped: &mut unmapped,
                writes: &mut writes,
            };
            ticks.begin_handling_tick();
            // Queued Bedrock changes -> Velors neighbour +
            // shape updates (this is what wakes diodes,
            // torches, pistons, fluids, support checks).
            for &(d, pos) in changed {
                if d == dim {
                    behaviours.notify_written(
                        &mut level, ticks, velors_pos(pos),
                        velors_world::level::flags::UPDATE_ALL);
                }
            }
            behaviours.tick_scheduled(&mut level, ticks);
            // Random ticks: only sections the coordinator
            // reported loaded, bottom-up per chunk.
            let mut chunks: Vec<((i32, i32), Vec<i32>)> =
                sections.into_iter().collect();
            chunks.sort();
            for ((cx, cz), mut secs) in chunks {
                if secs.is_empty() { continue; }
                secs.sort_unstable();
                secs.dedup();
                let mins: Vec<i32> =
                    secs.iter().map(|sy| sy * 16).collect();
                behaviours.tick_chunk_random(
                    &mut level, ticks, ChunkPos::new(cx, cz),
                    |_level, from| {
                        mins.iter().copied()
                            .find(|min_y| *min_y >= from)
                    });
            }
            behaviours.run_block_events(&mut level, ticks);
            ticks.end_handling_tick();
            behaviours.tick_block_entities(&mut level, ticks);
        }
        self.writes += writes;
        for name in unmapped {
            *self.unmapped.entry(name).or_insert(0) += 1;
        }
        for event in events {
            self.map_event(dim, event, effects);
        }
    }

    /// Immediate Velors neighbour update for one changed cell
    /// (redstone lane: lever/button/source flips between ticks
    /// must wake diodes/pistons now, not next tick).
    pub fn notify_changed(&mut self, world: &mut dyn BlockWorld,
                          dim: i32, pos: Pos, now: u64,
                          ctx: &TickCtx,
                          effects: &mut Vec<Effect>) {
        use velors_core::position::ChunkPos;
        let behaviours = self.behaviours.clone();
        let registry = self.registry.clone();
        self.ensure_ticks(dim);
        {
            let ticks = self.ticks.get_mut(&dim)
                .expect("ticks just ensured");
            let _ = ticks.add_empty_chunk(ChunkPos::new(
                pos.0.div_euclid(16), pos.2.div_euclid(16)));
        }
        let mut events = Vec::new();
        let mut unmapped = Vec::new();
        let mut writes = 0u64;
        {
            let ticks = self.ticks.get_mut(&dim)
                .expect("ticks just ensured");
            let mut level = BridgeLevel {
                world,
                behaviours: behaviours.clone(),
                dim,
                registry: &registry,
                random: &mut self.random,
                time: now as i64,
                ctx: *ctx,
                random_tick_speed: self.random_tick_speed,
                fire_tick: self.fire_tick,
                events: &mut events,
                unmapped: &mut unmapped,
                writes: &mut writes,
            };
            behaviours.notify_written(
                &mut level, ticks, velors_pos(pos),
                velors_world::level::flags::UPDATE_ALL);
            // A diode/piston scheduled with delay 0..2 by the
            // notify still fires from the normal tick drive;
            // block events queued here (piston extend) run now
            // so a lever flip moves the piston this tick.
            ticks.begin_handling_tick();
            behaviours.run_block_events(&mut level, ticks);
            ticks.end_handling_tick();
        }
        self.writes += writes;
        for name in unmapped {
            *self.unmapped.entry(name).or_insert(0) += 1;
        }
        for event in events {
            self.map_event(dim, event, effects);
        }
    }

    /// Write a Bedrock view through Velors's `set_block`
    /// (vanilla update flags, neighbour propagation included).
    /// False when the name is unmapped or nothing changed.
    pub fn set_block(&mut self, world: &mut dyn BlockWorld,
                     dim: i32, pos: Pos, view: &BlockView,
                     now: u64, ctx: &TickCtx,
                     effects: &mut Vec<Effect>) -> bool {
        let Some(state) = self.state_id(view) else {
            *self.unmapped.entry(view.name.clone())
                .or_insert(0) += 1;
            return false;
        };
        use velors_core::position::ChunkPos;
        let behaviours = self.behaviours.clone();
        let registry = self.registry.clone();
        self.ensure_ticks(dim);
        {
            let ticks = self.ticks.get_mut(&dim)
                .expect("ticks just ensured");
            let _ = ticks.add_empty_chunk(ChunkPos::new(
                pos.0.div_euclid(16), pos.2.div_euclid(16)));
        }
        let mut events = Vec::new();
        let mut unmapped = Vec::new();
        let mut writes = 0u64;
        let changed = {
            let ticks = self.ticks.get_mut(&dim)
                .expect("ticks just ensured");
            let mut level = BridgeLevel {
                world,
                behaviours: behaviours.clone(),
                dim,
                registry: &registry,
                random: &mut self.random,
                time: now as i64,
                ctx: *ctx,
                random_tick_speed: self.random_tick_speed,
                fire_tick: self.fire_tick,
                events: &mut events,
                unmapped: &mut unmapped,
                writes: &mut writes,
            };
            behaviours.set_block(
                &mut level, ticks, velors_pos(pos), state,
                velors_world::level::flags::UPDATE_ALL)
        };
        self.writes += writes;
        for name in unmapped {
            *self.unmapped.entry(name).or_insert(0) += 1;
        }
        for event in events {
            self.map_event(dim, event, effects);
        }
        changed
    }

    /// Velors signal query (`SignalGetter`): best neighbour
    /// signal into `pos`, direct (strong) signal into `pos`,
    /// and the signal `pos` emits toward `dir`. This is the
    /// redstone lane's read path while attached -- Velors's
    /// evaluator over bridged states, not the native graph.
    pub fn signals(&mut self, world: &mut dyn BlockWorld,
                   dim: i32, pos: Pos, dir: Direction,
                   now: u64, ctx: &TickCtx) -> (i32, i32, i32) {
        let behaviours = self.behaviours.clone();
        let registry = self.registry.clone();
        let mut events = Vec::new();
        let mut unmapped = Vec::new();
        let mut writes = 0u64;
        self.ensure_ticks(dim);
        let out = {
            let ticks = self.ticks.get_mut(&dim)
                .expect("ticks just ensured");
            let level = BridgeLevel {
                world,
                behaviours: behaviours.clone(),
                dim,
                registry: &registry,
                random: &mut self.random,
                time: now as i64,
                ctx: *ctx,
                random_tick_speed: self.random_tick_speed,
                fire_tick: self.fire_tick,
                events: &mut events,
                unmapped: &mut unmapped,
                writes: &mut writes,
            };
            let signals = behaviours.signals(&level, ticks);
            let hp = velors_pos(pos);
            (signals.best_neighbor_signal(hp),
             signals.direct_signal_to(hp),
             signals.signal(hp, dir))
        };
        for name in unmapped {
            *self.unmapped.entry(name).or_insert(0) += 1;
        }
        out
    }

    /// BH sculk lane: the generic bridge door. Builds the
    /// same `BridgeLevel` over the real per-dimension
    /// `Ticks` that `notify_changed` does (ensure_ticks +
    /// add_empty_chunk for `pos`'s chunk + events/unmapped/
    /// writes collection + `map_event` into `effects`) and
    /// hands `(&Behaviours, &mut dyn LevelAccess, &mut
    /// Ticks)` to `f`. This is what makes the
    /// `live48::sculk::*_velors` delegations reachable
    /// (sensor activate/click, calibrated back signal,
    /// shrieker shriek, catalyst bloom/cursors) without a
    /// second LevelAccess adapter forking the tick queues:
    /// `live48::sculk::sensor_activate_velors(behaviours,
    /// level, ticks, pos, power, None)` type-checks with
    /// `level: &mut dyn LevelAccess` (`L: ?Sized`).
    /// `LevelEvent`s the closure emits map to `effects`
    /// exactly like a notify drive -- including
    /// `Effect::GameEvent`, which the coordinator forwards
    /// to [`BlockTickEngine::queue_game_event`] (this drive
    /// is not scanned by the engine itself).
    pub fn with_level<R>(
        &mut self, world: &mut dyn BlockWorld, dim: i32,
        pos: Pos, now: u64, ctx: &TickCtx,
        effects: &mut Vec<Effect>,
        f: impl FnOnce(
            &velors_world::level::Behaviours,
            &mut dyn velors_world::level::LevelAccess,
            &mut velors_world::level::Ticks,
        ) -> R,
    ) -> R {
        use velors_core::position::ChunkPos;
        let behaviours = self.behaviours.clone();
        let registry = self.registry.clone();
        self.ensure_ticks(dim);
        {
            let ticks = self.ticks.get_mut(&dim)
                .expect("ticks just ensured");
            let _ = ticks.add_empty_chunk(ChunkPos::new(
                pos.0.div_euclid(16), pos.2.div_euclid(16)));
        }
        let mut events = Vec::new();
        let mut unmapped = Vec::new();
        let mut writes = 0u64;
        let out = {
            let ticks = self.ticks.get_mut(&dim)
                .expect("ticks just ensured");
            let mut level = BridgeLevel {
                world,
                behaviours: behaviours.clone(),
                dim,
                registry: &registry,
                random: &mut self.random,
                time: now as i64,
                ctx: *ctx,
                random_tick_speed: self.random_tick_speed,
                fire_tick: self.fire_tick,
                events: &mut events,
                unmapped: &mut unmapped,
                writes: &mut writes,
            };
            f(&behaviours, &mut level, ticks)
        };
        self.writes += writes;
        for name in unmapped {
            *self.unmapped.entry(name).or_insert(0) += 1;
        }
        for event in events {
            self.map_event(dim, event, effects);
        }
        out
    }

    fn map_event(&mut self, dim: i32,
                 event: velors_world::level::LevelEvent,
                 effects: &mut Vec<Effect>) {
        use velors_world::level::LevelEvent as E;
        let p = |pos: BlockPos| (pos.x, pos.y, pos.z);
        match event {
            E::PrimeTnt { pos, .. } => {
                effects.push(Effect::PrimeTnt { dim, pos: p(pos) });
            }
            E::BlockEvent { pos, state, kind } => {
                if kind == "push_entities_up" {
                    // Block.pushEntitiesUp: carry the replaced
                    // (old) state to the coordinator, which owns
                    // the entities; the new block is already
                    // written in the world.
                    if let Some(old) = self.view_of(state) {
                        effects.push(Effect::PushEntitiesUp {
                            dim, pos: p(pos), old,
                        });
                    }
                } else if kind == "dispense" {
                    effects.push(Effect::Dispense {
                        dim, pos: p(pos) });
                } else {
                    // No Bedrock Effect twin yet; distinct
                    // payload per kind so the coordinator can
                    // tell them apart (was one lumped 2001).
                    let payload = match kind {
                        "brushable" => 2001,
                        "hatch" | "hatch_sniffer" => 2003,
                        "portal_spawn" => 2004,
                        "golem" => 2005,
                        _ => 2006,
                    };
                    effects.push(Effect::Custom {
                        dim, pos: p(pos), payload });
                }
            }
            E::DropResources { pos, state } => {
                // Plain-break loot via this file's own drop
                // tables (direct call): full table first,
                // identity/pop table as the fallback. Roll
                // from the bridge's Velors random stream.
                if let Some(view) = self.view_of(state) {
                    let roll = self.random.next_double();
                    let drops = pop_drops_full(&view, roll)
                        .unwrap_or_else(|| pop_drops(&view));
                    for (item, count) in drops {
                        if count > 0 {
                            effects.push(Effect::Drop {
                                dim, pos: p(pos), item, count,
                            });
                        }
                    }
                }
            }
            E::FallingBlock { pos, state, .. } => {
                let block = self.view_of(state)
                    .map(|v| v.name)
                    .unwrap_or_else(|| "minecraft:sand".into());
                effects.push(Effect::SpawnFalling {
                    dim, pos: p(pos), block });
            }
            E::GrowTree { pos, state, .. } => {
                let sapling = self.view_of(state)
                    .map(|v| v.name)
                    .unwrap_or_else(|| "minecraft:oak_sapling".into());
                effects.push(Effect::GrowTree {
                    dim, pos: p(pos), sapling });
            }
            E::Sound { pos, sound, pitch, .. } => {
                // Effect::Sound carries &'static str; Velors
                // sound ids are owned. Leak-free mapping for
                // the redstone-relevant set, rest dropped
                // (coordinator plays block sounds itself).
                if sound.contains("note_block") {
                    // Vanilla pitch = 2^((note-12)/12);
                    // instrument is the sound-id suffix.
                    let note = if pitch > 0.0 {
                        (12.0 + 12.0 * pitch.log2()).round()
                            as i32
                    } else { 12 };
                    let instrument =
                        note_instrument_from_sound(&sound);
                    effects.push(Effect::NotePlay {
                        dim, pos: p(pos),
                        pitch: note.clamp(0, 24), instrument,
                    });
                }
                let name: Option<&'static str> = match &*sound {
                    s if s.contains("lever") => {
                        Some("random.click")
                    }
                    s if s.contains("button") => {
                        Some("random.click")
                    }
                    s if s.contains("piston") => {
                        Some("tile.piston.out")
                    }
                    s if s.contains("redstone_torch") => {
                        Some("random.fizz")
                    }
                    s if s.contains("dispenser")
                        || s.contains("dropper") => {
                        Some("random.click")
                    }
                    _ => None,
                };
                if let Some(name) = name {
                    effects.push(Effect::Sound {
                        dim, pos: p(pos), name });
                }
            }
            E::LevelEvent { id, pos, .. } => {
                // 1502 redstone torch burnout, 1009 fire
                // extinguished, 1501 lava extinguished: all
                // the Bedrock fizz. Other ids are particles /
                // client events with no Effect twin.
                if matches!(id, 1502 | 1009 | 1501) {
                    effects.push(Effect::Sound {
                        dim, pos: p(pos), name: "random.fizz" });
                }
            }
            E::GameEvent { pos, event, sourceless, .. } => {
                // BH sculk lane: the vibration bridge. The
                // affected-block `state` has no Bedrock
                // consumer and is dropped (add it to
                // VibrationEmission first if one appears);
                // Velors names no actor, so `actor` is
                // None and only sourceless-ness crosses.
                effects.push(Effect::GameEvent {
                    dim, pos: p(pos), event, sourceless,
                    actor: None,
                });
            }
            // ContainerLootTable / PlaceFeature /
            // BlockEntityEvent / Player / TrailParticle: no
            // coordinator Effect twin; block writes
            // themselves already crossed via set_raw.
            // Dropped deliberately, not silently mis-mapped.
            _ => {}
        }
    }
}

/// `LevelAccess` adapter: Velors reads/writes Java state ids,
/// the Bedrock world underneath stores name+states. Every
/// `set_raw` is translated back and written through
/// `BlockWorld::set_block` (broadcast included); every read
/// translates the current Bedrock view (so coordinator writes
/// between ticks are always seen -- no shadow Java world to
/// drift out of sync).
struct BridgeLevel<'a> {
    world: &'a mut dyn BlockWorld,
    behaviours: Arc<velors_world::level::Behaviours>,
    dim: i32,
    registry: &'a velors_world::registry::BlockRegistry,
    random: &'a mut LegacyRandom,
    time: i64,
    ctx: TickCtx,
    random_tick_speed: i32,
    fire_tick: bool,
    events: &'a mut Vec<velors_world::level::LevelEvent>,
    unmapped: &'a mut Vec<String>,
    writes: &'a mut u64,
}

impl BridgeLevel<'_> {
    fn y_range(&self) -> (i32, i32) {
        match self.dim {
            1 => (0, 128),       // nether
            2 => (0, 256),       // end
            _ => (-64, 320),     // overworld
        }
    }
    fn id_of(&self, view: &BlockView)
        -> velors_world::registry::BlockStateId
    {
        let java = bedrock_to_java(view);
        let props: Vec<(&str, &str)> = java.props.iter()
            .map(|(k, v)| (k.as_str(), v.as_str())).collect();
        self.registry.tolerant_state_id(&java.name, &props)
            .unwrap_or_else(|| {
                self.registry.default_state("minecraft:air")
                    .unwrap_or(
                        velors_world::registry::BlockStateId(0))
            })
    }
}

impl velors_world::level::BlockEntityNeighbors
    for BridgeLevel<'_> {}

impl velors_world::level::LevelAccess for BridgeLevel<'_> {
    fn block_state(&self, pos: BlockPos)
        -> velors_world::registry::BlockStateId
    {
        // Unmapped names read as air; the name is recorded on
        // the write path / signal path where &mut is available
        // (this read is &self, so counting here would need
        // interior mutability on a hot path).
        self.id_of(&self.world.block(self.dim,
                                     (pos.x, pos.y, pos.z)))
    }
    fn set_raw(&mut self, pos: BlockPos,
               state: velors_world::registry::BlockStateId)
        -> Option<velors_world::registry::BlockStateId>
    {
        let (min_y, max_y) = self.y_range();
        if pos.y < min_y || pos.y >= max_y {
            return None;
        }
        let p = (pos.x, pos.y, pos.z);
        let old_view = self.world.block(self.dim, p);
        if !old_view.is_air() {
            let java = bedrock_to_java(&old_view);
            let props: Vec<(&str, &str)> = java.props.iter()
                .map(|(k, v)| (k.as_str(), v.as_str())).collect();
            if self.registry.tolerant_state_id(&java.name, &props)
                .is_none()
            {
                self.unmapped.push(old_view.name.clone());
            }
        }
        let old = self.id_of(&old_view);
        let Some(java) = self.registry.state(state) else {
            return None;
        };
        let props: Vec<(&str, &str)> = java.properties.iter()
            .map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let mut view = java_to_bedrock(&java.name, &props);
        // Preserve Bedrock-only states Velors cannot see
        // (e.g. lever_direction axis detail, update_bit) when
        // the block identity did not change: rebuilding from
        // Java props alone is what displaced levers in 0.7.2.
        if view.short() == old_view.short() {
            for (k, v) in &old_view.states {
                if !view.states.iter().any(|(ek, _)| ek == k) {
                    view.states.push((k.clone(), v.clone()));
                }
            }
        }
        if view != old_view {
            *self.writes += 1;
            self.world.set_block(self.dim, p, &view);
        }
        Some(old)
    }
    fn is_loaded(&self, pos: BlockPos) -> bool {
        // BlockWorld has no loaded-chunk query; the
        // coordinator only drives ticks for loaded sections
        // and neighbour updates stay within a cell of them.
        // Y bounds are the real gate here.
        let (min_y, max_y) = self.y_range();
        pos.y >= min_y && pos.y < max_y
    }
    fn min_y(&self) -> i32 { self.y_range().0 }
    fn max_y(&self) -> i32 { self.y_range().1 }
    fn random(&mut self) -> &mut LegacyRandom { self.random }
    fn game_time(&self) -> i64 { self.time }
    fn day_time(&self) -> i64 { self.ctx.time_of_day }
    fn is_raining(&self) -> bool { self.ctx.raining }
    fn is_thundering(&self) -> bool { self.ctx.thundering }
    fn is_raining_at(&self, pos: BlockPos) -> bool {
        // Single owner: Velors `Level.isRainingAt`
        // (level/weather.rs) -- biome precipitation kind,
        // sky light 15 and the motion-blocking top, not
        // just raining + sky-visible.
        self.behaviours.is_raining_at(self, pos)
    }
    fn biome_name(&self, pos: BlockPos) -> Option<&str> {
        self.world.biome_name(self.dim,
                              (pos.x, pos.y, pos.z))
    }
    fn precipitation(&self, pos: BlockPos)
        -> Option<velors_world::level::Precipitation>
    {
        // Single owner: Velors `tickPrecipitation`
        // answers (level/weather.rs); the random-tick
        // driver in level/tick.rs consumes them.
        self.behaviours.precipitation_info(self, pos)
    }
    fn block_light(&self, pos: BlockPos) -> i32 {
        // BH wave2: raw channel, not combined light (daylight
        // is not block light). Falls back to combined only for
        // coordinators that never split channels; `LightWorld`
        // serves the real value.
        self.world.block_light(self.dim, (pos.x, pos.y, pos.z))
            .clamp(0, 15)
    }
    fn sky_light(&self, pos: BlockPos) -> i32 {
        // Raw sky channel (a torch underground is not sky).
        self.world.sky_light(self.dim, (pos.x, pos.y, pos.z))
            .clamp(0, 15)
    }
    fn dimension(&self) -> velors_core::dimension::Dimension {
        // Single owner: core `Dimension`'s Bedrock id table; an
        // unknown id keeps this bridge's overworld fallback.
        velors_core::dimension::Dimension::from_bedrock_id(self.dim)
            .unwrap_or(velors_core::dimension::Dimension::Overworld)
    }
    fn game_rules(&self) -> velors_world::level::GameRules {
        velors_world::level::GameRules {
            random_tick_speed: self.random_tick_speed,
            // Bedrock dofiretick=false: no fire spread radius.
            fire_spread_radius_around_player:
                if self.fire_tick { 128 } else { 0 },
            ..Default::default()
        }
    }
    fn block_entity_analog_signal(
        &mut self, pos: BlockPos,
        _state: velors_world::registry::BlockStateId,
        _direction: Direction,
    ) -> i32 {
        // Comparator container reading crosses from the
        // coordinator's container store.
        self.world.comparator_input(self.dim,
                                    (pos.x, pos.y, pos.z))
            .unwrap_or(0).clamp(0, 15)
    }
    fn block_entity_signal(
        &self, pos: BlockPos,
        _state: velors_world::registry::BlockStateId,
        _direction: Direction,
    ) -> i32 {
        // Trapped chest: viewer count through the single
        // owner in velors-world's signal_access. Other
        // block-entity sources (jukebox) keep 0 here: their
        // live state is a coordinator source override with
        // no queryable store behind BlockWorld.
        let p = (pos.x, pos.y, pos.z);
        if self.world.block(self.dim, p).short()
            == "trapped_chest" {
            velors_world::level::signal_access::
                bedrock_trapped_chest_signal(
                    self.world.trapped_chest_viewers(
                        self.dim, p))
        } else {
            0
        }
    }
    fn emit(&mut self,
            event: velors_world::level::LevelEvent) {
        self.events.push(event);
    }
    // count_entities keeps the trait default (0): entity
    // sensing stays with the coordinator (plate_update /
    // set_source write the Bedrock signal state the bridge
    // reads back as powered). remove/ensure_block_entity keep
    // defaults: Bedrock block entities live coordinator-side
    // and are keyed by position, not by Java state.
}

// ---------------------------------------------------------------------------
// BH-lane8 tests: Bedrock<->Java bridge translation (no resources
// needed; registry resolution is Velors's tolerant lookup).
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane8 {
    use super::*;

    fn rt(view: &BlockView) -> BlockView {
        let java = bedrock_to_java(view);
        let props: Vec<(&str, &str)> = java.props.iter()
            .map(|(k, v)| (k.as_str(), v.as_str())).collect();
        java_to_bedrock(&java.name, &props)
    }

    #[test]
    fn bh8_diode_facing_inverts_output_to_input() {
        // Bedrock cardinal = output east; Java facing = input
        // side west. Delay Bedrock 2 -> Java 3 -> back to 2.
        let v = BlockView::new("minecraft:powered_repeater")
            .with_str("minecraft:cardinal_direction", "east")
            .with_int("repeater_delay", 2);
        let j = bedrock_to_java(&v);
        assert_eq!(j.name, "minecraft:repeater");
        assert_eq!(j.get("facing"), Some("west"));
        assert_eq!(j.get("delay"), Some("3"));
        assert_eq!(j.get("powered"), Some("true"));
        let back = rt(&v);
        assert_eq!(back.short(), "powered_repeater");
        assert_eq!(back.string("minecraft:cardinal_direction"),
                   Some("east"));
        assert_eq!(back.int("repeater_delay", -1), 2);
        // Comparator subtract mode round-trips.
        let c = BlockView::new("minecraft:unpowered_comparator")
            .with_str("minecraft:cardinal_direction", "north")
            .with_int("output_subtract_bit", 1);
        let j = bedrock_to_java(&c);
        assert_eq!(j.get("mode"), Some("subtract"));
        assert_eq!(j.get("facing"), Some("south"));
        assert_eq!(rt(&c).int("output_subtract_bit", -1), 1);
    }

    #[test]
    fn bh8_lever_torch_lamp_wire_hopper_round_trip() {
        let lever = BlockView::new("minecraft:lever")
            .with_str("lever_direction", "up_east_west")
            .with_int("open_bit", 1);
        let j = bedrock_to_java(&lever);
        assert_eq!(j.get("face"), Some("ceiling"));
        assert_eq!(j.get("facing"), Some("east"));
        assert_eq!(j.get("powered"), Some("true"));
        let back = rt(&lever);
        assert_eq!(back.string("lever_direction"),
                   Some("up_east_west"));
        assert_eq!(back.int("open_bit", -1), 1);
        // Wall torch is its own Java block, lean = facing.
        let torch = BlockView::new("minecraft:unlit_redstone_torch")
            .with_str("torch_facing_direction", "west");
        let j = bedrock_to_java(&torch);
        assert_eq!(j.name, "minecraft:redstone_wall_torch");
        assert_eq!(j.get("facing"), Some("west"));
        assert_eq!(j.get("lit"), Some("false"));
        assert_eq!(rt(&torch).short(), "unlit_redstone_torch");
        // Standing torch, lamp, wire power, hopper lock.
        let stand = BlockView::new("minecraft:redstone_torch")
            .with_str("torch_facing_direction", "top");
        assert_eq!(bedrock_to_java(&stand).name,
                   "minecraft:redstone_torch");
        let lamp = BlockView::new("minecraft:lit_redstone_lamp");
        assert_eq!(bedrock_to_java(&lamp).get("lit"), Some("true"));
        assert_eq!(rt(&lamp).short(), "lit_redstone_lamp");
        let wire = BlockView::new("minecraft:redstone_wire")
            .with_int("redstone_signal", 9);
        assert_eq!(bedrock_to_java(&wire).get("power"), Some("9"));
        assert_eq!(rt(&wire).int("redstone_signal", -1), 9);
        let hopper = BlockView::new("minecraft:hopper")
            .with_int("facing_direction", 4)
            .with_int("toggle_bit", 1);
        let j = bedrock_to_java(&hopper);
        assert_eq!(j.get("facing"), Some("west"));
        assert_eq!(j.get("enabled"), Some("false"));
        assert_eq!(rt(&hopper).int("toggle_bit", -1), 1);
    }

    #[test]
    fn bh_translator_fix_torch_ore_head() {
        // Plain/soul wall torches split by name, lean = facing
        // direct (support is the opposite cell).
        for (bedrock, java) in [("torch", "wall_torch"),
            ("soul_torch", "soul_wall_torch")] {
            let v = BlockView::new(&format!("minecraft:{bedrock}"))
                .with_str("torch_facing_direction", "east");
            let j = bedrock_to_java(&v);
            assert_eq!(j.name, format!("minecraft:{java}"));
            assert_eq!(j.get("facing"), Some("east"));
            let back = rt(&v);
            assert_eq!(back.short(), bedrock);
            assert_eq!(back.string("torch_facing_direction"),
                       Some("east"));
        }
        // Standing torches come back with top, not a facing key
        // Bedrock does not have.
        let back = java_to_bedrock("minecraft:torch", &[]);
        assert_eq!(back.string("torch_facing_direction"),
                   Some("top"));
        // Lit redstone ore / furnace carry lit both ways.
        let ore = BlockView::new("minecraft:lit_redstone_ore");
        let j = bedrock_to_java(&ore);
        assert_eq!(j.name, "minecraft:redstone_ore");
        assert_eq!(j.get("lit"), Some("true"));
        assert_eq!(rt(&ore).short(), "lit_redstone_ore");
        let ore = BlockView::new("minecraft:deepslate_redstone_ore");
        assert_eq!(bedrock_to_java(&ore).get("lit"), Some("false"));
        assert_eq!(rt(&ore).short(), "deepslate_redstone_ore");
        let furnace = BlockView::new("minecraft:lit_furnace");
        assert_eq!(bedrock_to_java(&furnace).name,
                   "minecraft:furnace");
        assert_eq!(bedrock_to_java(&furnace).get("lit"),
                   Some("true"));
        assert_eq!(rt(&furnace).short(), "lit_furnace");
        // Head rotation east/west not swapped.
        for (face, rotation) in [(3, "0"), (4, "4"), (2, "8"),
                                 (5, "12")] {
            let v = BlockView::new("minecraft:creeper_head")
                .with_int("facing_direction", face);
            let j = bedrock_to_java(&v);
            assert_eq!(j.get("rotation"), Some(rotation), "{face}");
            assert_eq!(j.get("facing"), None);
            assert_eq!(rt(&v).int("facing_direction", -1), face);
        }
        let wall = java_to_bedrock("minecraft:creeper_wall_head",
                                   &[("facing", "east")]);
        assert_eq!(wall.short(), "creeper_head");
        assert_eq!(wall.int("facing_direction", -1), 5);
    }

    #[test]
    fn bh8_fluid_growth_rail_observer_round_trip() {
        let water = BlockView::new("minecraft:flowing_water")
            .with_int("liquid_depth", 3);
        let j = bedrock_to_java(&water);
        assert_eq!(j.name, "minecraft:water");
        assert_eq!(j.get("level"), Some("3"));
        assert_eq!(rt(&water).short(), "flowing_water");
        let src = BlockView::new("minecraft:water")
            .with_int("liquid_depth", 0);
        assert_eq!(rt(&src).short(), "water");
        let wheat = BlockView::new("minecraft:wheat")
            .with_int("growth", 5);
        assert_eq!(bedrock_to_java(&wheat).get("age"), Some("5"));
        assert_eq!(rt(&wheat).int("growth", -1), 5);
        let rail = BlockView::new("minecraft:golden_rail")
            .with_int("rail_direction", 2)
            .with_int("rail_data_bit", 1);
        let j = bedrock_to_java(&rail);
        assert_eq!(j.get("shape"), Some("ascending_east"));
        assert_eq!(j.get("powered"), Some("true"));
        assert_eq!(rt(&rail).int("rail_direction", -1), 2);
        let obs = BlockView::new("minecraft:observer")
            .with_str("minecraft:facing_direction", "north")
            .with_int("powered_bit", 1);
        let j = bedrock_to_java(&obs);
        assert_eq!(j.get("facing"), Some("north"));
        assert_eq!(j.get("powered"), Some("true"));
        let back = rt(&obs);
        assert_eq!(back.string("minecraft:facing_direction"),
                   Some("north"));
        assert_eq!(back.int("powered_bit", -1), 1);
        // Name-only mappings.
        assert_eq!(velors_items::blocks::bedrock_java_name("grass"), "short_grass");
        assert_eq!(velors_items::blocks::bedrock_java_name("snow_layer"), "snow");
        assert_eq!(velors_items::blocks::bedrock_java_name("stone"), "stone");
    }
}

// ---------------------------------------------------------------------------
// BH translator-audit tests: registry-delegated translator +
// tolerant fallback partial rows (facing families, cauldron
// scale, comparator name-wins, lever north, torch absent lit,
// age_bit stage, double slab, name gaps, bogus powered keys).
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_translator_audit {
    use super::*;

    fn rt(view: &BlockView) -> BlockView {
        let java = bedrock_to_java(view);
        let props: Vec<(&str, &str)> = java.props.iter()
            .map(|(k, v)| (k.as_str(), v.as_str())).collect();
        java_to_bedrock(&java.name, &props)
    }
    fn has(view: &BlockView, key: &str) -> bool {
        view.states.iter().any(|(k, _)| k == key)
    }

    #[test]
    fn bh_audit_facing_families() {
        // Non-diode cardinal crosses direct (chest/furnace).
        for (block, dir) in [("chest", "east"),
                             ("furnace", "south")] {
            let v = BlockView::new(&format!("minecraft:{block}"))
                .with_str("minecraft:cardinal_direction", dir);
            assert_eq!(bedrock_to_java(&v).get("facing"),
                       Some(dir), "{block}");
            let back = rt(&v);
            assert_eq!(back.string(
                "minecraft:cardinal_direction"), Some(dir));
            assert!(!has(&back, "facing_direction"),
                    "{block} bogus facing_direction");
        }
        // Stairs: weirdo + upside_down.
        let stairs = BlockView::new("minecraft:oak_stairs")
            .with_int("weirdo_direction", 0)
            .with_int("upside_down_bit", 1);
        let j = bedrock_to_java(&stairs);
        assert_eq!(j.get("facing"), Some("east"));
        assert_eq!(j.get("half"), Some("top"));
        let back = rt(&stairs);
        assert_eq!(back.int("weirdo_direction", -1), 0);
        assert_eq!(back.int("upside_down_bit", -1), 1);
        // Trapdoor: direction + half beyond doors; generic
        // Bedrock name, never wooden_trapdoor.
        let trap = BlockView::new("minecraft:trapdoor")
            .with_int("direction", 3)
            .with_int("open_bit", 1)
            .with_int("upside_down_bit", 1);
        let j = bedrock_to_java(&trap);
        assert_eq!(j.name, "minecraft:oak_trapdoor");
        assert_eq!(j.get("facing"), Some("east"));
        assert_eq!(j.get("half"), Some("top"));
        let back = rt(&trap);
        assert_eq!(back.short(), "trapdoor");
        assert_eq!(back.int("direction", -1), 3);
        assert_eq!(back.int("upside_down_bit", -1), 1);
        // Cocoa direction is the log face (opposite facing).
        let cocoa = BlockView::new("minecraft:cocoa")
            .with_int("direction", 0).with_int("age", 2);
        assert_eq!(bedrock_to_java(&cocoa).get("facing"),
                   Some("north"));
        assert_eq!(rt(&cocoa).int("direction", -1), 0);
    }

    #[test]
    fn bh_audit_cauldron_comparator_lever_torch() {
        // Cauldron fill 0..6 <-> level=(fill+1)/2, liquid split.
        let c = BlockView::new("minecraft:cauldron")
            .with_str("cauldron_liquid", "lava")
            .with_int("fill_level", 5);
        let j = bedrock_to_java(&c);
        assert_eq!(j.name, "minecraft:lava_cauldron");
        assert_eq!(j.get("level"), Some("3"));
        let back = rt(&c);
        assert_eq!(back.short(), "cauldron");
        assert_eq!(back.int("fill_level", -1), 6);
        assert_eq!(back.string("cauldron_liquid"), Some("lava"));
        let c4 = BlockView::new("minecraft:cauldron")
            .with_str("cauldron_liquid", "water")
            .with_int("fill_level", 4);
        assert_eq!(bedrock_to_java(&c4).get("level"), Some("2"));
        assert_eq!(rt(&c4).int("fill_level", -1), 4);
        // Comparator powered: name wins over output_lit_bit.
        let comp = BlockView::new("minecraft:powered_comparator")
            .with_str("minecraft:cardinal_direction", "east")
            .with_int("output_lit_bit", 0)
            .with_int("output_subtract_bit", 0);
        let j = bedrock_to_java(&comp);
        assert_eq!(j.get("powered"), Some("true"));
        assert_eq!(j.get("facing"), Some("west"));
        let comp = BlockView::new(
            "minecraft:unpowered_comparator")
            .with_str("minecraft:cardinal_direction", "east")
            .with_int("output_lit_bit", 1)
            .with_int("output_subtract_bit", 0);
        assert_eq!(bedrock_to_java(&comp).get("powered"),
                   Some("false"));
        // Lever floor/ceiling north_south -> facing north.
        for (dir, face) in [("down_north_south", "floor"),
                            ("up_north_south", "ceiling")] {
            let lever = BlockView::new("minecraft:lever")
                .with_str("lever_direction", dir)
                .with_int("open_bit", 0);
            let j = bedrock_to_java(&lever);
            assert_eq!(j.get("face"), Some(face));
            assert_eq!(j.get("facing"), Some("north"), "{dir}");
            assert_eq!(rt(&lever).string("lever_direction"),
                       Some(dir));
        }
        // Redstone torch absent lit -> lit.
        assert_eq!(java_to_bedrock("minecraft:redstone_torch",
                                   &[]).short(),
                   "redstone_torch");
        assert_eq!(java_to_bedrock("minecraft:redstone_torch",
                                   &[("lit", "false")]).short(),
                   "unlit_redstone_torch");
        let wall = java_to_bedrock(
            "minecraft:redstone_wall_torch",
            &[("facing", "east")]);
        assert_eq!(wall.short(), "redstone_torch");
        assert_eq!(wall.string("torch_facing_direction"),
                   Some("east"));
    }

    #[test]
    fn bh_audit_age_slab_names() {
        // Sapling age_bit -> stage, not age.
        let sap = BlockView::new("minecraft:oak_sapling")
            .with_int("age_bit", 1);
        let j = bedrock_to_java(&sap);
        assert_eq!(j.get("stage"), Some("1"));
        assert_eq!(j.get("age"), None);
        assert_eq!(rt(&sap).int("age_bit", -1), 1);
        // Age family: reeds age; bamboo thickness ->
        // Java age, age_bit -> Java stage, leaves.
        // Both lossy combos pinned (thick/age_bit=0,
        // thin/age_bit=1): the old rows derived both
        // Bedrock states from Java age alone.
        let reeds = BlockView::new("minecraft:reeds")
            .with_int("age", 5);
        let j = bedrock_to_java(&reeds);
        assert_eq!(j.name, "minecraft:sugar_cane");
        assert_eq!(j.get("age"), Some("5"));
        let back = rt(&reeds);
        assert_eq!(back.short(), "reeds");
        assert_eq!(back.int("age", -1), 5);
        let bamboo = BlockView::new("minecraft:bamboo")
            .with_int("age_bit", 1)
            .with_str("bamboo_leaf_size", "small_leaves")
            .with_str("bamboo_stalk_thickness", "thick");
        let j = bedrock_to_java(&bamboo);
        assert_eq!(j.get("age"), Some("1"));
        assert_eq!(j.get("stage"), Some("1"));
        assert_eq!(j.get("leaves"), Some("small"));
        assert_eq!(rt(&bamboo).int("age_bit", -1), 1);
        assert_eq!(rt(&bamboo).string(
            "bamboo_stalk_thickness"), Some("thick"));
        // All twelve thickness x age_bit x leaves combos,
        // diagonal included, on BOTH paths and in BOTH
        // directions: the registry-first public round
        // trip and the tolerant partial table directly
        // (the public path alone would mask a partial-row
        // regression, and the old diagonal-only rows
        // derived both Bedrock states from Java age
        // alone). Leaves were previously pinned only at
        // small, and the public back-leg never asserted
        // leaf_size at all.
        for (thickness, age_bit, age, stage) in [
            ("thick", 0, "1", "0"),
            ("thin", 1, "0", "1"),
            ("thick", 1, "1", "1"),
            ("thin", 0, "0", "0"),
        ] {
          for (leaf_size, leaves) in [
            ("no_leaves", "none"),
            ("small_leaves", "small"),
            ("large_leaves", "large"),
          ] {
            let bamboo = BlockView::new("minecraft:bamboo")
                .with_int("age_bit", age_bit)
                .with_str("bamboo_leaf_size", leaf_size)
                .with_str("bamboo_stalk_thickness", thickness);
            for j in [bedrock_to_java(&bamboo),
                      bedrock_to_java_partial(&bamboo)] {
                assert_eq!(j.get("age"), Some(age),
                           "{thickness}/{age_bit}/{leaf_size}");
                assert_eq!(j.get("stage"), Some(stage),
                           "{thickness}/{age_bit}/{leaf_size}");
                assert_eq!(j.get("leaves"), Some(leaves),
                           "{thickness}/{age_bit}/{leaf_size}");
            }
            let back = rt(&bamboo);
            assert_eq!(back.int("age_bit", -1), age_bit,
                       "{thickness}/{age_bit}/{leaf_size}");
            assert_eq!(back.string("bamboo_stalk_thickness"),
                       Some(thickness),
                       "{thickness}/{age_bit}/{leaf_size}");
            assert_eq!(back.string("bamboo_leaf_size"),
                       Some(leaf_size),
                       "{thickness}/{age_bit}/{leaf_size}");
            // Reverse direction, public path: Java state
            // -> Bedrock -> Java keeps all three props.
            let fwd = java_to_bedrock(
                "minecraft:bamboo",
                &[("age", age), ("stage", stage),
                  ("leaves", leaves)]);
            assert_eq!(fwd.int("age_bit", -1), age_bit,
                       "java {thickness}/{age_bit}/{leaf_size}");
            assert_eq!(fwd.string("bamboo_stalk_thickness"),
                       Some(thickness),
                       "java {thickness}/{age_bit}/{leaf_size}");
            assert_eq!(fwd.string("bamboo_leaf_size"),
                       Some(leaf_size),
                       "java {thickness}/{age_bit}/{leaf_size}");
            let j = bedrock_to_java(&fwd);
            assert_eq!(j.get("age"), Some(age),
                       "java {thickness}/{age_bit}/{leaf_size}");
            assert_eq!(j.get("stage"), Some(stage),
                       "java {thickness}/{age_bit}/{leaf_size}");
            assert_eq!(j.get("leaves"), Some(leaves),
                       "java {thickness}/{age_bit}/{leaf_size}");
            let back = java_to_bedrock_partial(
                "minecraft:bamboo",
                &[("age", age), ("stage", stage),
                  ("leaves", leaves)]);
            assert_eq!(back.int("age_bit", -1), age_bit,
                       "partial {thickness}/{age_bit}/{leaf_size}");
            assert_eq!(back.string("bamboo_stalk_thickness"),
                       Some(thickness),
                       "partial {thickness}/{age_bit}/{leaf_size}");
            assert_eq!(back.string("bamboo_leaf_size"),
                       Some(leaf_size),
                       "partial {thickness}/{age_bit}/{leaf_size}");
          }
        }
        // Double slab + slab vertical_half.
        let dbl = BlockView::new("minecraft:oak_double_slab")
            .with_str("minecraft:vertical_half", "bottom");
        let j = bedrock_to_java(&dbl);
        assert_eq!(j.name, "minecraft:oak_slab");
        assert_eq!(j.get("type"), Some("double"));
        assert_eq!(rt(&dbl).short(), "oak_double_slab");
        let slab = BlockView::new("minecraft:oak_slab")
            .with_str("minecraft:vertical_half", "top");
        assert_eq!(bedrock_to_java(&slab).get("type"),
                   Some("top"));
        assert_eq!(rt(&slab).string("minecraft:vertical_half"),
                   Some("top"));
        // Name gaps.
        assert_eq!(bedrock_to_java(
            &BlockView::new("minecraft:mob_spawner")).name,
            "minecraft:spawner");
        let sign = BlockView::new(
            "minecraft:darkoak_standing_sign")
            .with_int("ground_sign_direction", 4);
        let j = bedrock_to_java(&sign);
        assert_eq!(j.name, "minecraft:dark_oak_sign");
        assert_eq!(j.get("rotation"), Some("4"));
        assert_eq!(rt(&sign).short(),
                   "darkoak_standing_sign");
        let sign = BlockView::new(
            "minecraft:acacia_standing_sign")
            .with_int("ground_sign_direction", 8);
        assert_eq!(bedrock_to_java(&sign).name,
                   "minecraft:acacia_sign");
        assert_eq!(rt(&sign).short(),
                   "acacia_standing_sign");
        let wire = BlockView::new("minecraft:trip_wire")
            .with_int("attached_bit", 1)
            .with_int("disarmed_bit", 0)
            .with_int("powered_bit", 1)
            .with_int("suspended_bit", 0);
        let j = bedrock_to_java(&wire);
        assert_eq!(j.name, "minecraft:tripwire");
        assert_eq!(j.get("powered"), Some("true"));
        let back = rt(&wire);
        assert_eq!(back.short(), "trip_wire");
        assert_eq!(back.int("powered_bit", -1), 1);
    }

    #[test]
    fn bh_audit_rev_bogus_and_powered() {
        // No bogus grass / snow_block / red_bed landings.
        assert_eq!(java_to_bedrock("minecraft:short_grass",
                                   &[]).short(), "short_grass");
        assert_eq!(bedrock_to_java(
            &BlockView::new("minecraft:short_grass")).name,
            "minecraft:short_grass");
        assert_eq!(java_to_bedrock("minecraft:snow_block",
                                   &[]).short(), "snow");
        assert_eq!(bedrock_to_java(
            &BlockView::new("minecraft:snow")).name,
            "minecraft:snow_block");
        let layer = java_to_bedrock("minecraft:snow",
                                    &[("layers", "3")]);
        assert_eq!(layer.short(), "snow_layer");
        assert_eq!(layer.int("height", -1), 2);
        let bed = java_to_bedrock("minecraft:red_bed",
            &[("facing", "east"), ("part", "head"),
              ("occupied", "true")]);
        assert_eq!(bed.short(), "bed");
        assert_eq!(bed.int("direction", -1), 3);
        assert_eq!(bed.int("head_piece_bit", -1), 1);
        // Chain stays chain both ways.
        let chain = BlockView::new("minecraft:chain")
            .with_str("pillar_axis", "x");
        let j = bedrock_to_java(&chain);
        assert_eq!(j.name, "minecraft:chain");
        assert_eq!(j.get("axis"), Some("x"));
        assert_eq!(rt(&chain).string("pillar_axis"), Some("x"));
        assert_eq!(java_to_bedrock("minecraft:iron_chain",
                                   &[("axis", "y")]).short(),
                   "chain");
        // Powered: bell toggle, door/trapdoor/gate/noteblock
        // get no bogus powered_bit.
        let bell = java_to_bedrock("minecraft:bell",
            &[("facing", "north"), ("attachment", "floor"),
              ("powered", "true")]);
        assert_eq!(bell.int("toggle_bit", -1), 1);
        assert!(!has(&bell, "powered_bit"));
        let door = java_to_bedrock("minecraft:oak_door",
            &[("facing", "east"), ("half", "lower"),
              ("hinge", "left"), ("open", "false"),
              ("powered", "true")]);
        assert_eq!(door.short(), "wooden_door");
        assert!(!has(&door, "powered_bit"));
        let trap = java_to_bedrock("minecraft:oak_trapdoor",
            &[("facing", "east"), ("half", "top"),
              ("open", "true"), ("powered", "true"),
              ("waterlogged", "false")]);
        assert_eq!(trap.short(), "trapdoor");
        assert!(!has(&trap, "powered_bit"));
        assert_eq!(trap.int("upside_down_bit", -1), 1);
        let gate = java_to_bedrock("minecraft:oak_fence_gate",
            &[("facing", "east"), ("open", "true"),
              ("powered", "true"), ("in_wall", "false")]);
        assert_eq!(gate.short(), "fence_gate");
        assert!(!has(&gate, "powered_bit"));
        let note = java_to_bedrock("minecraft:note_block",
                                   &[("powered", "true")]);
        assert_eq!(note.short(), "noteblock");
        assert!(!has(&note, "powered_bit"));
        // Weighted plate power; target/sculk live signal.
        let plate = BlockView::new(
            "minecraft:light_weighted_pressure_plate")
            .with_int("redstone_signal", 7);
        let j = bedrock_to_java(&plate);
        assert_eq!(j.get("power"), Some("7"));
        assert_eq!(j.get("powered"), None);
        assert_eq!(rt(&plate).int("redstone_signal", -1), 7);
        let target = BlockView::new("minecraft:target")
            .with_int("redstone_signal", 12);
        assert_eq!(bedrock_to_java(&target).get("power"),
                   Some("12"));
        let sculk = BlockView::new("minecraft:sculk_sensor")
            .with_int("sculk_sensor_phase", 1)
            .with_int("redstone_signal", 9);
        let j = bedrock_to_java(&sculk);
        assert_eq!(j.get("phase"), Some("active"));
        assert_eq!(j.get("power"), Some("9"));
        // Portal + light name splits.
        let portal = BlockView::new("minecraft:portal")
            .with_str("portal_axis", "x");
        let j = bedrock_to_java(&portal);
        assert_eq!(j.name, "minecraft:nether_portal");
        assert_eq!(j.get("axis"), Some("x"));
        assert_eq!(rt(&portal).short(), "portal");
        let light = BlockView::new("minecraft:light_block_7");
        let j = bedrock_to_java(&light);
        assert_eq!(j.name, "minecraft:light");
        assert_eq!(j.get("level"), Some("7"));
        assert_eq!(rt(&light).short(), "light_block_7");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_huge_mushroom_pattern {
    use super::*;

    fn faces_of(j: &JavaState) -> [bool; 6] {
        HUGE_MUSHROOM_FACES.map(|s| j.get(s) == Some("true"))
    }
    fn decode(block: &str, pattern: i64) -> [bool; 6] {
        // Partial translator directly: the public path tries
        // the registry first and would mask a partial bug.
        let v = BlockView::new(&format!("minecraft:{block}"))
            .with_int("huge_mushroom_bits", pattern);
        faces_of(&bedrock_to_java_partial(&v))
    }
    fn encode(block: &str, faces: [bool; 6]) -> i64 {
        let owned: Vec<(&str, &str)> = HUGE_MUSHROOM_FACES
            .iter().zip(faces.iter())
            .map(|(s, on)| (*s, if *on { "true" } else { "false" }))
            .collect();
        java_to_bedrock_partial(
            &format!("minecraft:{block}"), &owned)
            .int("huge_mushroom_bits", -1)
    }

    #[test]
    fn bh_huge_mushroom_bits_is_pattern_not_mask() {
        // Pattern 6 = cap top+east; the old 6-bit mask read
        // gave up+north.
        assert_eq!(decode("red_mushroom_block", 6),
                   [false, true, false, false, false, true]);
        // 14/15 = all faces; mask read gave only up+north+
        // south (+west for 15).
        assert_eq!(decode("brown_mushroom_block", 14),
                   [true; 6]);
        assert_eq!(decode("mushroom_stem", 15), [true; 6]);
        // 10 = stem sides, pore top/bottom; 0 and the
        // 11..=13 placeholders = pores everywhere.
        assert_eq!(decode("mushroom_stem", 10),
                   [false, false, true, true, true, true]);
        for p in [0, 11, 12, 13] {
            assert_eq!(decode("red_mushroom_block", p),
                       [false; 6], "pattern {p}");
        }
        // 1 = top+north+west, 5 = top only.
        assert_eq!(decode("brown_mushroom_block", 1),
                   [false, true, true, false, true, false]);
        assert_eq!(decode("brown_mushroom_block", 5),
                   [false, true, false, false, false, false]);
        // Non-canonical mask value 63 expands to pores,
        // never all-faces.
        assert_eq!(huge_mushroom_faces(63), [false; 6]);
        // multi_face_direction_bits stays a true mask:
        // 6 = up|north there, east clear.
        let lichen = BlockView::new("minecraft:glow_lichen")
            .with_int("multi_face_direction_bits", 6);
        let j = bedrock_to_java_partial(&lichen);
        assert_eq!(faces_of(&j),
                   [false, true, true, false, false, false]);
    }

    #[test]
    fn bh_huge_mushroom_encode_and_round_trip() {
        // All faces true is 14 (cap) / 15 (stem), never 63.
        assert_eq!(encode("red_mushroom_block", [true; 6]), 14);
        assert_eq!(encode("mushroom_stem", [true; 6]), 15);
        assert_eq!(encode("red_mushroom_block",
            [false, true, false, false, false, true]), 6);
        assert_eq!(encode("mushroom_stem",
            [false, false, true, true, true, true]), 10);
        assert_eq!(encode("brown_mushroom_block",
                           [false; 6]), 0);
        // No face props at all writes nothing (Bedrock
        // default kept), matching the registry path.
        let bare = java_to_bedrock_partial(
            "minecraft:red_mushroom_block", &[]);
        assert_eq!(bare.int("huge_mushroom_bits", -1), -1);
        // Partial round trip is exact for every pattern the
        // block kind can take.
        for (block, patterns) in [
            ("red_mushroom_block",
             &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 14][..]),
            ("mushroom_stem", &[0, 10, 15][..]),
        ] {
            for &p in patterns {
                assert_eq!(encode(block, decode(block, p)), p,
                           "{block} pattern {p}");
            }
        }
    }

    #[test]
    fn bh_huge_mushroom_partial_agrees_with_registry() {
        // Dedup guard: the partial fallback must decode/encode
        // exactly like the canonical registry helpers (same
        // face order, cap-vs-stem selection), for canonical
        // and non-canonical inputs alike -- no local table
        // left to drift.
        for pattern in -1..=63 {
            assert_eq!(decode("red_mushroom_block", pattern),
                       crate::registry::huge_mushroom_faces(pattern),
                       "decode pattern {pattern}");
        }
        for mask in 0..64u32 {
            let faces: [bool; 6] =
                std::array::from_fn(|i| mask & (1 << i) != 0);
            assert_eq!(encode("brown_mushroom_block", faces),
                       crate::registry::huge_mushroom_pattern(
                           false, faces),
                       "cap mask {mask:06b}");
            assert_eq!(encode("mushroom_stem", faces),
                       crate::registry::huge_mushroom_pattern(
                           true, faces),
                       "stem mask {mask:06b}");
        }
    }
}

// ---------------------------------------------------------------------------
// BH sculk lane tests: vibration bridge (emission -> scan ->
// arrival -> phase timers; shrieker warning activation).
// No cargo run in this lane; coordinator build runs these.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_sculk_bridge {
    use super::*;
    use super::tests::TestWorld as W;

    fn put(w: &mut W, pos: Pos, view: BlockView) {
        w.blocks.insert((0, pos), view);
    }
    fn tick(e: &mut BlockTickEngine, w: &mut W, now: u64)
        -> Vec<Effect>
    {
        e.tick(w, now, &TickCtx::default(), &[])
    }
    fn run(e: &mut BlockTickEngine, w: &mut W,
           from: u64, to: u64) -> Vec<Effect> {
        let mut all = Vec::new();
        for now in from..=to {
            all.extend(tick(e, w, now));
        }
        all
    }
    fn phase(w: &W, pos: Pos) -> i64 {
        w.block(0, pos).int("sculk_sensor_phase", -1)
    }

    /// TestWorld + a readable calibrated back signal.
    struct BackSignalWorld {
        inner: W,
        back: Option<i32>,
    }
    impl BlockWorld for BackSignalWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            self.inner.block(dim, pos)
        }
        fn set_block(&mut self, dim: i32, pos: Pos,
                     view: &BlockView) {
            self.inner.set_block(dim, pos, view)
        }
        fn sculk_back_signal(&self, _dim: i32, _pos: Pos)
            -> Option<i32>
        {
            self.back
        }
    }

    #[test]
    fn sculk_backfill_runs_once_per_register_or_change() {
        let mut w = W::new();
        let mut e = BlockTickEngine::new(11);
        put(&mut w, (0, 64, 0),
            BlockView::new("minecraft:sculk_sensor"));
        e.register_sculk_listener(0, (0, 64, 0));
        tick(&mut e, &mut w, 100);
        assert_eq!(phase(&w, (0, 64, 0)), 0);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), 0);
        // Stripped without a change notify / re-register:
        // the steady index is not rescanned every tick.
        put(&mut w, (0, 64, 0),
            BlockView::new("minecraft:sculk_sensor"));
        tick(&mut e, &mut w, 101);
        assert_eq!(phase(&w, (0, 64, 0)), -1);
        // A change notify relearns the cell and re-queues
        // exactly one backfill check.
        e.on_block_changed(0, (0, 64, 0));
        tick(&mut e, &mut w, 102);
        assert_eq!(phase(&w, (0, 64, 0)), 0);
    }

    #[test]
    fn sculk_sensor_travel_power_phase_cycle() {
        let mut w = W::new();
        let mut e = BlockTickEngine::new(1);
        put(&mut w, (0, 64, 0),
            BlockView::new("minecraft:sculk_sensor"));
        // Learned from the changed cell, no explicit register.
        e.on_block_changed(0, (0, 64, 0));
        // block_place (13) 4 blocks away: travel 4, power 8.
        e.queue_game_event(VibrationEmission::blamed(
            0, (4, 64, 0), "minecraft:block_place", 7), 100);
        let fx = run(&mut e, &mut w, 100, 103);
        assert_eq!(e.sculk_listener_count(), 1);
        assert!(!fx.iter().any(|f| matches!(f,
            Effect::SculkSensorActivated { .. })));
        assert_eq!(phase(&w, (0, 64, 0)), 0);
        let fx = tick(&mut e, &mut w, 104);
        assert!(fx.iter().any(|f| matches!(f,
            Effect::SculkSensorActivated {
                pos: (0, 64, 0), power: 8, signal: 13,
                active_ticks: 30, active_until: 134, ..
            })));
        assert_eq!(phase(&w, (0, 64, 0)), 1);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), 8);
        // A second emission while active cannot re-trigger.
        e.queue_game_event(VibrationEmission::blamed(
            0, (1, 64, 0), "minecraft:step", 7), 110);
        let fx = run(&mut e, &mut w, 110, 133);
        assert!(!fx.iter().any(|f| matches!(f,
            Effect::SculkSensorActivated { .. })));
        // Cooldown at active_until, inactive 10 ticks later.
        tick(&mut e, &mut w, 134);
        assert_eq!(phase(&w, (0, 64, 0)), 2);
        assert_eq!(w.block(0, (0, 64, 0))
            .int("redstone_signal", -1), 0);
        run(&mut e, &mut w, 135, 144);
        assert_eq!(phase(&w, (0, 64, 0)), 0);
    }

    #[test]
    fn sculk_wool_occlusion_and_radius() {
        let mut w = W::new();
        let mut e = BlockTickEngine::new(2);
        put(&mut w, (0, 64, 0),
            BlockView::new("minecraft:sculk_sensor"));
        put(&mut w, (2, 64, 0),
            BlockView::new("minecraft:white_wool"));
        e.register_sculk_listener(0, (0, 64, 0));
        // Wool between source and sensor: occluded.
        e.queue_game_event(VibrationEmission::blamed(
            0, (4, 64, 0), "minecraft:block_place", 7), 100);
        // Beyond plain radius 8: never planned.
        e.queue_game_event(VibrationEmission::blamed(
            0, (0, 64, 9), "minecraft:block_place", 7), 100);
        // Frequency-less event: ignored, not an error.
        e.queue_game_event(VibrationEmission::sourceless(
            0, (1, 64, 0), "minecraft:jukebox_play"), 100);
        let fx = run(&mut e, &mut w, 100, 120);
        assert!(!fx.iter().any(|f| matches!(f,
            Effect::SculkSensorActivated { .. })));
        assert_eq!(phase(&w, (0, 64, 0)), 0);
        // Same source, wool removed: activates.
        w.blocks.remove(&(0, (2, 64, 0)));
        e.queue_game_event(VibrationEmission::blamed(
            0, (4, 64, 0), "minecraft:block_place", 7), 200);
        let fx = run(&mut e, &mut w, 200, 204);
        assert!(fx.iter().any(|f| matches!(f,
            Effect::SculkSensorActivated { signal: 13, .. })));
    }

    #[test]
    fn sculk_shrieker_warning_activation() {
        let mut w = W::new();
        let mut e = BlockTickEngine::new(3);
        put(&mut w, (0, 64, 0),
            BlockView::new("minecraft:sculk_shrieker")
                .with_int("can_summon", 1)
                .with_int("active", 0));
        e.on_block_changed(0, (0, 64, 0));
        e.queue_game_event(VibrationEmission::blamed(
            0, (2, 64, 0), "minecraft:step", 42), 100);
        let fx = run(&mut e, &mut w, 100, 102);
        let shriek = fx.iter().find_map(|f| match f {
            Effect::SculkShriek { outcome, can_summon, .. } =>
                Some((*outcome, *can_summon)),
            _ => None,
        }).expect("shriek lands after 2 travel ticks");
        assert!(shriek.1);
        assert!(shriek.0.counted && shriek.0.darkness);
        assert_eq!(shriek.0.warning_level, 1);
        assert!(!shriek.0.summon_warden);
        assert_eq!(e.shrieker_warning(42).level, 1);
        assert_eq!(w.block(0, (0, 64, 0)).int("active", -1), 1);
        // While shrieking, another step does not re-count.
        e.queue_game_event(VibrationEmission::blamed(
            0, (1, 64, 0), "minecraft:step", 42), 110);
        // Provenance: vendored `sculk_shrieker_shriek`
        // (crates/velors-world/src/level/sculk.rs)
        // schedule_tick(SHRIEKING_TICKS=90) from the
        // arrival tick 102, so `active` clears at 192,
        // not 191 (the old pin ran one tick short).
        let fx = run(&mut e, &mut w, 110, 192);
        assert!(!fx.iter().any(|f| matches!(f,
            Effect::SculkShriek { .. })));
        // Shriek state clears after 90 ticks (102 + 90).
        assert_eq!(w.block(0, (0, 64, 0)).int("active", -1), 0);
        // Inside the 200-tick warning cooldown: shrieks,
        // does not count.
        e.queue_game_event(VibrationEmission::blamed(
            0, (1, 64, 0), "minecraft:step", 42), 200);
        let fx = run(&mut e, &mut w, 200, 201);
        let outcome = fx.iter().find_map(|f| match f {
            Effect::SculkShriek { outcome, .. } => Some(*outcome),
            _ => None,
        }).expect("second shriek");
        assert!(!outcome.counted);
        assert_eq!(e.shrieker_warning(42).level, 1);
        // Sourceless: shrieks, blames nobody.
        run(&mut e, &mut w, 202, 291);
        e.queue_game_event(VibrationEmission::sourceless(
            0, (1, 64, 0), "minecraft:block_destroy"), 400);
        let fx = run(&mut e, &mut w, 400, 401);
        let outcome = fx.iter().find_map(|f| match f {
            Effect::SculkShriek { outcome, actor, .. } => {
                assert_eq!(*actor, None);
                Some(*outcome)
            }
            _ => None,
        }).expect("sourceless shriek");
        assert!(!outcome.counted && !outcome.darkness);
        assert_eq!(e.shrieker_warning(42).level, 1);
    }

    #[test]
    fn sculk_placed_shrieker_and_peaceful_never_count() {
        for (can_summon, peaceful) in [(0, false), (1, true)] {
            let mut w = W::new();
            let mut e = BlockTickEngine::new(4);
            e.peaceful = peaceful;
            put(&mut w, (0, 64, 0),
                BlockView::new("minecraft:sculk_shrieker")
                    .with_int("can_summon", can_summon)
                    .with_int("active", 0));
            e.register_sculk_listener(0, (0, 64, 0));
            e.queue_game_event(VibrationEmission::blamed(
                0, (1, 64, 0), "minecraft:step", 9), 100);
            let fx = run(&mut e, &mut w, 100, 101);
            let outcome = fx.iter().find_map(|f| match f {
                Effect::SculkShriek { outcome, .. } =>
                    Some(*outcome),
                _ => None,
            }).expect("shriek still plays");
            assert!(!outcome.counted && !outcome.summon_warden);
            assert_eq!(e.shrieker_warning(9).level, 0);
        }
    }

    #[test]
    fn sculk_calibrated_filter_gate() {
        // Unread back signal (TestWorld default): inert,
        // never unfiltered.
        let mut w = W::new();
        let mut e = BlockTickEngine::new(5);
        put(&mut w, (0, 64, 0),
            BlockView::new("minecraft:calibrated_sculk_sensor"));
        e.register_sculk_listener(0, (0, 64, 0));
        e.queue_game_event(VibrationEmission::blamed(
            0, (4, 64, 0), "minecraft:block_place", 7), 100);
        let fx = run(&mut e, &mut w, 100, 120);
        assert!(!fx.iter().any(|f| matches!(f,
            Effect::SculkSensorActivated { .. })));
        // Read filter 13 matches block_place; 10-tick window.
        let mut bw = BackSignalWorld { inner: w, back: Some(13) };
        e.queue_game_event(VibrationEmission::blamed(
            0, (12, 64, 0), "minecraft:block_place", 7), 200);
        let mut fx = Vec::new();
        for now in 200..=212 {
            fx.extend(e.tick(&mut bw, now,
                             &TickCtx::default(), &[]));
        }
        assert!(fx.iter().any(|f| matches!(f,
            Effect::SculkSensorActivated {
                signal: 13, active_ticks: 10,
                active_until: 222, ..
            })));
        // Mismatched filter plans nothing.
        let mut e2 = BlockTickEngine::new(6);
        e2.register_sculk_listener(0, (0, 64, 0));
        bw.back = Some(3);
        // Reset phase: the sensor above is active/cooldown.
        put(&mut bw.inner, (0, 64, 0),
            BlockView::new("minecraft:calibrated_sculk_sensor"));
        e2.queue_game_event(VibrationEmission::blamed(
            0, (4, 64, 0), "minecraft:block_place", 7), 300);
        let mut fx = Vec::new();
        for now in 300..=320 {
            fx.extend(e2.tick(&mut bw, now,
                              &TickCtx::default(), &[]));
        }
        assert!(!fx.iter().any(|f| matches!(f,
            Effect::SculkSensorActivated { .. })));
    }

    #[test]
    fn sculk_resonance_reaches_calibrated() {
        let mut inner = W::new();
        put(&mut inner, (0, 64, 0),
            BlockView::new("minecraft:sculk_sensor"));
        put(&mut inner, (0, 65, 0),
            BlockView::new("minecraft:amethyst_block"));
        put(&mut inner, (6, 64, 0),
            BlockView::new("minecraft:calibrated_sculk_sensor"));
        let mut bw = BackSignalWorld { inner, back: Some(13) };
        let mut e = BlockTickEngine::new(7);
        e.register_sculk_listener(0, (0, 64, 0));
        e.register_sculk_listener(0, (6, 64, 0));
        // block_place beside the plain sensor. The calibrated
        // sensor is also in direct range with a matching
        // filter, so this pins the resonance emission +
        // both activations, not resonance-only delivery.
        e.queue_game_event(VibrationEmission::blamed(
            0, (-1, 64, 0), "minecraft:block_place", 7), 100);
        let mut fx = Vec::new();
        for now in 100..=120 {
            fx.extend(e.tick(&mut bw, now,
                             &TickCtx::default(), &[]));
        }
        assert!(fx.iter().any(|f| matches!(f,
            Effect::GameEvent {
                event: "minecraft:resonate_13", ..
            })));
        // Both sensors activated: plain from the emission,
        // calibrated from the resonance.
        let activated: Vec<Pos> = fx.iter().filter_map(|f| {
            match f {
                Effect::SculkSensorActivated { pos, .. } =>
                    Some(*pos),
                _ => None,
            }
        }).collect();
        assert!(activated.contains(&(0, 64, 0)));
        assert!(activated.contains(&(6, 64, 0)));
    }

    #[test]
    fn sculk_emission_and_resonate_tables() {
        let blamed = VibrationEmission::blamed(
            1, (1, 2, 3), "minecraft:block_place", 5);
        assert!(blamed.blames_actor());
        assert_eq!(blamed.stimulus().frequency(), Some(13));
        let quiet = VibrationEmission::sourceless(
            0, (0, 0, 0), "minecraft:block_destroy");
        assert!(!quiet.blames_actor());
        assert_eq!(quiet.stimulus().frequency(), Some(12));
        for freq in 1..=15 {
            let event = resonate_event(freq).expect("1..=15");
            assert_eq!(
                crate::live48::sculk::vibration_frequency(
                    event.rsplit(':').next().unwrap()),
                Some(freq));
        }
        assert_eq!(resonate_event(0), None);
        assert_eq!(resonate_event(16), None);
    }

    #[test]
    fn sculk_emission_surface_typed_and_sneak() {
        // Every typed source is frequency-bearing and its
        // frequency is the live48 table's (single owner).
        assert_eq!(VibrationSource::ALL.len(), 40);
        for src in VibrationSource::ALL {
            let bare = src.event().rsplit(':').next().unwrap();
            assert_eq!(Some(src.frequency()),
                crate::live48::sculk::vibration_frequency(bare),
                "{src:?}");
            assert!((1..=15).contains(&src.frequency()));
        }
        assert_eq!(VibrationSource::Step.frequency(), 1);
        assert_eq!(VibrationSource::BlockPlace.frequency(), 13);
        assert_eq!(VibrationSource::Explode.frequency(), 15);
        // Sneak suppresses movement only, at construction.
        for src in [VibrationSource::Step, VibrationSource::Swim,
                    VibrationSource::Flap] {
            assert!(src.sneak_suppressed());
            assert_eq!(VibrationEmission::from_source(
                0, (0, 64, 0), src, Some(7), true), None);
            assert!(VibrationEmission::from_source(
                0, (0, 64, 0), src, Some(7), false).is_some());
        }
        assert!(!VibrationSource::BlockPlace.sneak_suppressed());
        let placed = VibrationEmission::from_source(
            0, (1, 64, 0), VibrationSource::BlockPlace,
            Some(7), true).expect("sneak place still vibrates");
        assert!(placed.blames_actor());
        assert_eq!(placed.event, "minecraft:block_place");
        let boom = VibrationEmission::from_source(
            0, (1, 64, 0), VibrationSource::Explode,
            None, false).expect("sourceless explode");
        assert!(!boom.blames_actor() && boom.sourceless);
        // Engine door: suppressed queues nothing, the rest
        // scans and activates end to end.
        let mut w = W::new();
        let mut e = BlockTickEngine::new(11);
        put(&mut w, (0, 64, 0),
            BlockView::new("minecraft:sculk_sensor"));
        e.register_sculk_listener(0, (0, 64, 0));
        assert!(!e.queue_vibration(0, (1, 64, 0),
            VibrationSource::Step, Some(7), true, 100));
        assert_eq!(e.queued_game_events(), 0);
        assert!(e.queue_vibration(0, (1, 64, 0),
            VibrationSource::BlockPlace, Some(7), true, 100));
        assert_eq!(e.queued_game_events(), 1);
        let fx = run(&mut e, &mut w, 100, 101);
        assert_eq!(e.queued_game_events(), 0);
        assert!(fx.iter().any(|f| matches!(f,
            Effect::SculkSensorActivated {
                pos: (0, 64, 0), signal: 13, .. })));
    }

    // Compile pin (never run): with_level hands the
    // live48 *_velors delegations a real BridgeLevel +
    // Ticks. If this stops type-checking, the door broke.
    #[allow(dead_code)]
    fn with_level_door_typechecks(
        bridge: &mut VelorsBridge,
        world: &mut dyn BlockWorld,
        effects: &mut Vec<Effect>,
    ) {
        let back = bridge.with_level(
            world, 0, (0, 64, 0), 100, &TickCtx::default(),
            effects,
            |behaviours, level, ticks| {
                crate::live48::sculk::sensor_activate_velors(
                    behaviours, level, ticks, (0, 64, 0), 8, None);
                crate::live48::sculk::sensor_click_velors(
                    behaviours, level, ticks, (0, 64, 0));
                crate::live48::sculk::shrieker_shriek_velors(
                    behaviours, level, ticks, (0, 64, 0), None);
                crate::live48::sculk::calibrated_back_signal_velors(
                    behaviours, level, ticks, (0, 64, 0))
            });
        let _ = back;
    }

    #[test]
    fn sculk_preset_adoption_ties_and_stale_kind() {
        // nearest_catalyst preset: equidistant catalysts tie
        // to the smallest pos; other-dim entries never win.
        let mut w = W::new();
        let mut e = BlockTickEngine::new(10);
        for pos in [(4, 64, 0), (-4, 64, 0)] {
            put(&mut w, pos,
                BlockView::new("minecraft:sculk_catalyst"));
            e.register_sculk_catalyst(0, pos);
        }
        e.register_sculk_catalyst(1, (0, 64, 0));
        let got = e.catalyst_death_charge(
            &mut w, 0, (0, 64, 0), 5, 100);
        assert_eq!(got.map(|(pos, _)| pos), Some((-4, 64, 0)));
        // ListenerKind dispatch: a catalyst cell seeded into
        // the listener index is stale there (never hears),
        // and drops at the first scan that reads it.
        e.register_sculk_listener(0, (4, 64, 0));
        e.queue_game_event(VibrationEmission::blamed(
            0, (5, 64, 0), "minecraft:block_place", 7), 200);
        let fx = run(&mut e, &mut w, 200, 210);
        assert_eq!(e.sculk_listener_count(), 0);
        assert!(!fx.iter().any(|f| matches!(f,
            Effect::SculkSensorActivated { .. }
            | Effect::SculkShriek { .. })));
    }

    #[test]
    fn sculk_catalyst_charge_bloom_and_range() {
        let mut w = W::new();
        let mut e = BlockTickEngine::new(9);
        put(&mut w, (0, 64, 0),
            BlockView::new("minecraft:sculk_catalyst"));
        put(&mut w, (20, 64, 0),
            BlockView::new("minecraft:sculk_catalyst"));
        e.on_block_changed(0, (0, 64, 0));
        e.register_sculk_catalyst(0, (20, 64, 0));
        tick(&mut e, &mut w, 100);
        assert_eq!(e.sculk_catalyst_count(), 2);
        // Death 3 blocks away, 10 XP: nearest catalyst
        // absorbs, bloom on, charge in vendored spreader.
        let got = e.catalyst_death_charge(
            &mut w, 0, (3, 64, 0), 10, 100);
        assert_eq!(got.map(|(pos, _)| pos), Some((0, 64, 0)));
        assert!(got.is_some_and(|(_, added)| added >= 1));
        assert_eq!(w.block(0, (0, 64, 0)).int("bloom", -1), 1);
        let st = e.catalyst_state(0, (0, 64, 0)).unwrap();
        assert_eq!(st.total_charge(), 10);
        assert!(st.blooming(100));
        // Bloom pulse (PULSE_TICKS=8) clears on tick.
        run(&mut e, &mut w, 101, 108);
        assert_eq!(w.block(0, (0, 64, 0)).int("bloom", -1), 0);
        // Out of range of both / zero XP: no absorption.
        assert_eq!(e.catalyst_death_charge(
            &mut w, 0, (10, 64, 0), 5, 200), None);
        assert_eq!(e.catalyst_death_charge(
            &mut w, 0, (1, 64, 0), 0, 200), None);
        // Broken catalyst: stale entry dropped at the door.
        w.blocks.remove(&(0, (20, 64, 0)));
        assert_eq!(e.catalyst_death_charge(
            &mut w, 0, (19, 64, 0), 5, 200), None);
        assert_eq!(e.sculk_catalyst_count(), 1);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_eyeblossom_frosted_melt {
    use super::*;
    use super::tests::TestWorld as W;

    fn night() -> TickCtx {
        TickCtx { time_of_day: 18000, ..Default::default() }
    }

    #[test]
    fn potted_eyeblossom_transforms_without_cascade() {
        let mut w = W::new();
        w.put((0, 64, 0), "minecraft:potted_closed_eyeblossom");
        w.put((1, 64, 0), "minecraft:potted_closed_eyeblossom");
        let mut e = BlockTickEngine::new(5);
        let mut fx = Vec::new();
        e.random_tick(&mut w, 0, &night(), 0, (0, 64, 0), &mut fx);
        assert_eq!(w.name((0, 64, 0)),
                   "minecraft:potted_open_eyeblossom");
        // Neighbour untouched and nothing cascade-scheduled.
        assert_eq!(w.name((1, 64, 0)),
                   "minecraft:potted_closed_eyeblossom");
        assert_eq!(e.pending_scheduled(), 0);
        assert!(fx.iter().any(|f| matches!(f,
            Effect::Sound { name, .. }
            if *name == "block.eyeblossom.open")));
        // Daytime closes it again.
        e.random_tick(&mut w, 1, &TickCtx::default(), 0,
                      (0, 64, 0), &mut fx);
        assert_eq!(w.name((0, 64, 0)),
                   "minecraft:potted_closed_eyeblossom");
    }

    #[test]
    fn eyeblossom_cascade_schedules_same_state_neighbours() {
        let mut w = W::new();
        w.put((0, 64, 0), "minecraft:closed_eyeblossom");
        w.put((2, 64, 0), "minecraft:closed_eyeblossom");
        w.put((0, 64, 3), "minecraft:open_eyeblossom");
        w.put((9, 64, 0), "minecraft:closed_eyeblossom");
        for x in [0, 2, 9] { w.put((x, 63, 0), "minecraft:dirt"); }
        w.put((0, 63, 3), "minecraft:dirt");
        let mut e = BlockTickEngine::new(5);
        let mut fx = Vec::new();
        e.random_tick(&mut w, 100, &night(), 0, (0, 64, 0),
                      &mut fx);
        assert_eq!(w.name((0, 64, 0)),
                   "minecraft:open_eyeblossom");
        // Only the in-box same-state neighbour is scheduled
        // (dist 2 -> delay 10..=20); persistence code 7.
        let exported = e.export_scheduled();
        assert_eq!(exported.len(), 1, "{exported:?}");
        let (due, dim, pos, code, _) = exported[0];
        assert_eq!((dim, pos, code), (0, (2, 64, 0), 7));
        assert!((110..=120).contains(&due), "due {due}");
        // The scheduled tick transforms it (no random tick).
        for t in 101..=130 {
            e.tick(&mut w, t, &night(), &[]);
        }
        assert_eq!(w.name((2, 64, 0)),
                   "minecraft:open_eyeblossom");
        assert_eq!(w.name((9, 64, 0)),
                   "minecraft:closed_eyeblossom");
    }

    #[test]
    fn frosted_ice_melts_on_scheduled_ticks_not_random() {
        let mut w = W::new();
        w.put((0, 64, 0), "minecraft:frosted_ice");
        w.put((0, 63, 0), "minecraft:stone");
        let mut e = BlockTickEngine::new(5);
        let mut fx = Vec::new();
        // Random sample only arms the scheduled tick.
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (0, 64, 0), &mut fx);
        assert_eq!(w.name((0, 64, 0)), "minecraft:frosted_ice");
        let exported = e.export_scheduled();
        assert_eq!(exported.len(), 1, "{exported:?}");
        assert_eq!(exported[0].3, 8);
        assert!((20..=40).contains(&exported[0].0));
        // Bright (combined 15): stages advance on schedule
        // and the cell ends as water, never stuck at age<3.
        for t in 1..=2000 {
            e.tick(&mut w, t, &TickCtx::default(), &[]);
            if w.name((0, 64, 0)) != "minecraft:frosted_ice" {
                break;
            }
        }
        assert_eq!(w.name((0, 64, 0)), "minecraft:water");
    }

    #[test]
    fn ice_and_snow_melt_on_block_light_not_daylight() {
        // Daylight (combined 15) with no block light: no melt.
        let mut w = W::new();
        w.set_block_light(0);
        w.put((0, 64, 0), "minecraft:ice");
        w.put((2, 64, 0), "minecraft:snow_layer");
        let mut e = BlockTickEngine::new(5);
        let mut fx = Vec::new();
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (0, 64, 0), &mut fx);
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (2, 64, 0), &mut fx);
        assert_eq!(w.name((0, 64, 0)), "minecraft:ice");
        assert_eq!(w.name((2, 64, 0)), "minecraft:snow_layer");
        // Block light 12: snow melts (>11); ice threshold
        // is 11 - dampening(3) = 8, so 9 already melts it.
        w.set_block_light(9);
        e.random_tick(&mut w, 1, &TickCtx::default(), 0,
                      (0, 64, 0), &mut fx);
        assert_eq!(w.name((0, 64, 0)), "minecraft:water");
        e.random_tick(&mut w, 1, &TickCtx::default(), 0,
                      (2, 64, 0), &mut fx);
        assert_eq!(w.name((2, 64, 0)), "minecraft:snow_layer");
        w.set_block_light(12);
        e.random_tick(&mut w, 2, &TickCtx::default(), 0,
                      (2, 64, 0), &mut fx);
        assert_eq!(w.name((2, 64, 0)), "minecraft:air");
        // Nether ice melts to air (water evaporates).
        w.blocks.insert((1, (0, 64, 0)),
                        BlockView::new("minecraft:ice"));
        e.random_tick(&mut w, 3, &TickCtx::default(), 1,
                      (0, 64, 0), &mut fx);
        assert_eq!(w.block(1, (0, 64, 0)).name, "minecraft:air");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_coral_direction {
    use super::*;

    #[test]
    fn bh_coral_direction_own_table_both_ways() {
        // Bedrock coral_direction: 0=west, 1=east, 2=north,
        // 3=south -- NOT generic direction (0=south...).
        // Partial translator directly (public path tries the
        // registry first and would mask a partial bug).
        for (d, f) in [(0, "west"), (1, "east"),
                       (2, "north"), (3, "south")] {
            let v = BlockView::new(
                "minecraft:brain_coral_wall_fan")
                .with_int("coral_direction", d);
            let j = bedrock_to_java_partial(&v);
            assert_eq!(j.get("facing"), Some(f), "decode {d}");
            let back = java_to_bedrock_partial(
                "minecraft:brain_coral_wall_fan",
                &[("facing", f)]);
            assert_eq!(back.int("coral_direction", -1), d,
                       "encode {f}");
        }
        // Generic direction keeps its own table (cocoa log
        // face inverted): direction 0 = south face, so Java
        // facing north.
        let cocoa = BlockView::new("minecraft:cocoa")
            .with_int("direction", 0);
        assert_eq!(bedrock_to_java_partial(&cocoa)
                       .get("facing"),
                   Some("north"));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_hatch_heart {
    use super::*;
    use super::tests::TestWorld;

    #[test]
    fn bh_sniffer_frogspawn_heart_ticks() {
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        // Sniffer egg on moss (boosted): neighbour update
        // schedules Hatch; drive hatch_tick directly through
        // the scheduled queue by importing a due entry.
        w.put((0, 63, 0), "minecraft:moss_block");
        w.blocks.insert((0, (0, 64, 0)),
            BlockView::new("minecraft:sniffer_egg")
                .with_str("cracked_state", "no_cracks"));
        e.on_block_changed(0, (0, 64, 0));
        let fx = e.tick(&mut w, 1, &TickCtx::default(), &[]);
        assert!(fx.iter().all(|f| !matches!(f,
            Effect::Custom { payload: 2003, .. })));
        assert!(e.export_scheduled().iter()
            .any(|&(_, _, p, code, _)| p == (0, 64, 0)
                 && code == 9));
        // Two cracks then hatch (due entries imported).
        for stage in ["cracked", "max_cracked"] {
            // Drive the tick fn the queue would call (the
            // pending entry above proves scheduling).
            let mut fx = Vec::new();
            e.hatch_tick(&mut w, 2, 0, (0, 64, 0), &mut fx);
            assert_eq!(w.block(0, (0, 64, 0))
                           .string("cracked_state"),
                       Some(stage));
        }
        let mut fx = Vec::new();
        e.hatch_tick(&mut w, 3, 0, (0, 64, 0), &mut fx);
        assert_eq!(w.name((0, 64, 0)), "minecraft:air");
        assert!(fx.contains(&Effect::Custom {
            dim: 0, pos: (0, 64, 0), payload: 2003 }));
        // Frogspawn floats on water, pops on solid.
        w.put((5, 63, 0), "minecraft:water");
        w.put((5, 64, 0), "minecraft:frogspawn");
        assert!(can_survive(&w, 0, (5, 64, 0),
                            &w.block(0, (5, 64, 0))));
        let mut fx = Vec::new();
        e.hatch_tick(&mut w, 4, 0, (5, 64, 0), &mut fx);
        assert_eq!(w.name((5, 64, 0)), "minecraft:air");
        assert!(fx.iter().any(|f| matches!(f,
            Effect::Custom { payload: 2003, .. })));
        // Creaking heart: logs both ends + night = active.
        for y in [63, 65] {
            w.blocks.insert((0, (9, y, 0)),
                BlockView::new("minecraft:pale_oak_log")
                    .with_str("pillar_axis", "y"));
        }
        w.blocks.insert((0, (9, 64, 0)),
            BlockView::new("minecraft:creaking_heart")
                .with_str("pillar_axis", "y")
                .with_int("active", 0));
        let night = TickCtx { time_of_day: 18000,
                              ..TickCtx::default() };
        e.heart_tick(&mut w, 5, &night, 0, (9, 64, 0));
        assert!(w.block(0, (9, 64, 0)).boolean("active", false));
        e.heart_tick(&mut w, 6, &TickCtx::default(), 0, (9, 64, 0));
        assert!(!w.block(0, (9, 64, 0)).boolean("active", true));
        // Pale hanging moss needs ceiling or itself above.
        w.put((12, 64, 0), "minecraft:pale_hanging_moss");
        assert!(!can_survive(&w, 0, (12, 64, 0),
                             &w.block(0, (12, 64, 0))));
        w.put((12, 65, 0), "minecraft:stone");
        assert!(can_survive(&w, 0, (12, 64, 0),
                            &w.block(0, (12, 64, 0))));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_waxed_copper {
    use super::*;

    #[test]
    fn bh_waxed_variant_plain_copper_irregular() {
        // The one irregular family in data/block_registry.txt:
        // copper_block waxes to waxed_copper; there is no
        // Bedrock waxed_copper_block (Java name only).
        assert_eq!(waxed_variant("copper_block").as_deref(),
                   Some("minecraft:waxed_copper"));
        assert_ne!(waxed_variant("copper_block").as_deref(),
                   Some("minecraft:waxed_copper_block"));
        // Java mapping keeps the Java name for that block.
        assert_eq!(velors_items::blocks::bedrock_java_name("waxed_copper"),
                   "waxed_copper_block");
        // Every other weathering form is regular waxed_{short},
        // incl. exposed_copper (which scrapes back to
        // copper_block in items::scraped_variant).
        for (short, want) in [
            ("exposed_copper", "minecraft:waxed_exposed_copper"),
            ("weathered_copper",
             "minecraft:waxed_weathered_copper"),
            ("oxidized_copper", "minecraft:waxed_oxidized_copper"),
            ("cut_copper", "minecraft:waxed_cut_copper"),
            ("exposed_cut_copper",
             "minecraft:waxed_exposed_cut_copper"),
            ("chiseled_copper", "minecraft:waxed_chiseled_copper"),
            ("copper_grate", "minecraft:waxed_copper_grate"),
            ("copper_bulb", "minecraft:waxed_copper_bulb"),
            ("copper_door", "minecraft:waxed_copper_door"),
            ("copper_trapdoor", "minecraft:waxed_copper_trapdoor"),
            ("cut_copper_slab", "minecraft:waxed_cut_copper_slab"),
            ("cut_copper_stairs",
             "minecraft:waxed_cut_copper_stairs"),
            ("double_cut_copper_slab",
             "minecraft:waxed_double_cut_copper_slab"),
            ("oxidized_double_cut_copper_slab",
             "minecraft:waxed_oxidized_double_cut_copper_slab"),
        ] {
            assert_eq!(waxed_variant(short).as_deref(),
                       Some(want), "{short}");
        }
        // Not waxable: already waxed, ore/raw, the ingot item,
        // and non-copper.
        for short in ["waxed_copper", "waxed_exposed_copper",
                      "copper_ore", "deepslate_copper_ore",
                      "raw_copper_block", "copper_ingot",
                      "stone"] {
            assert_eq!(waxed_variant(short), None, "{short}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_leaves_irregular {
    use super::*;

    #[test]
    fn bh_leaves_irregular_azalea_mangrove() {
        // Registry (data/block_registry.txt): the flowering
        // leaf block is azalea_leaves_flowered; the Java
        // name flowering_azalea_leaves is translator-only.
        assert!(is_leaves("azalea_leaves_flowered"));
        assert!(is_leaves("oak_leaves"));
        assert!(!is_leaves("azalea"));
        assert_eq!(velors_items::blocks::bedrock_java_name("azalea_leaves_flowered"),
                   "flowering_azalea_leaves");
        // It decays/burns/dampens like every other leaf.
        assert_eq!(flammability("azalea_leaves_flowered"),
                   (30, 60));
        assert!(is_flammable("azalea_leaves_flowered"));
        assert_eq!(
            light_opacity_name("minecraft:azalea_leaves_flowered"),
            1);
        // Registry drop field: no azalea_sapling /
        // mangrove_sapling exists to drop.
        assert_eq!(leaf_sapling_drop("azalea_leaves").as_deref(),
                   Some("azalea"));
        assert_eq!(
            leaf_sapling_drop("azalea_leaves_flowered").as_deref(),
            Some("flowering_azalea"));
        assert_eq!(leaf_sapling_drop("mangrove_leaves"), None);
        for (short, want) in [
            ("oak_leaves", "oak_sapling"),
            ("jungle_leaves", "jungle_sapling"),
            ("dark_oak_leaves", "dark_oak_sapling"),
            ("pale_oak_leaves", "pale_oak_sapling"),
            ("cherry_leaves", "cherry_sapling"),
        ] {
            assert_eq!(leaf_sapling_drop(short).as_deref(),
                       Some(want), "{short}");
        }
        assert_eq!(leaf_sapling_drop("stone"), None);
        // Break drops follow the same table at a sapling roll.
        let drop = |name: &str, roll: f64| {
            pop_drops_full(&BlockView::new(name), roll)
        };
        assert_eq!(drop("minecraft:azalea_leaves", 0.0),
                   Some(vec![("minecraft:azalea".into(), 1)]));
        assert_eq!(
            drop("minecraft:azalea_leaves_flowered", 0.0),
            Some(vec![("minecraft:flowering_azalea".into(), 1)]));
        // Mangrove: sapling window yields stick, never an
        // invented mangrove_sapling; past it, nothing.
        assert_eq!(drop("minecraft:mangrove_leaves", 0.0),
                   Some(vec![("minecraft:stick".into(), 1)]));
        assert_eq!(drop("minecraft:mangrove_leaves", 0.5),
                   Some(Vec::new()));
        assert_eq!(drop("minecraft:oak_leaves", 0.0),
                   Some(vec![("minecraft:oak_sapling".into(), 1)]));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_canonical_names {
    use super::*;
    use super::tests::TestWorld;

    #[test]
    fn bh_canonical_bedrock_names_native_path() {
        // Registry (data/block_registry.txt) canonical names
        // that were matched only under their Java spelling:
        // none of these is a solid full cube.
        for short in ["deadbush", "waterlily", "web", "trip_wire",
                      "portal", "reeds", "small_dripleaf_block",
                      "frame", "glow_frame"] {
            assert!(!is_solid_name(short), "{short}");
        }
        assert!(is_replaceable("deadbush"));
        assert_eq!(light_opacity_name("minecraft:web"), 1);
        assert_eq!(light_emission(
            &BlockView::new("minecraft:lit_pumpkin")), 15);
        assert_eq!(light_emission(
            &BlockView::new("minecraft:portal")), 11);
        // Flammability: canonical + coloured carpet/wool.
        assert_eq!(flammability("web"), (15, 100));
        assert_eq!(flammability("deadbush"), (60, 100));
        assert_eq!(flammability("beetroot"), (60, 100));
        assert_eq!(flammability("reeds"), (60, 100));
        assert_eq!(flammability("slime"), (30, 60));
        assert_eq!(flammability("white_carpet"), (60, 20));
        assert_eq!(flammability("white_wool"), (30, 60));
        assert_eq!(flammability("moss_carpet"), (0, 0));
        // Drops / water behaviour.
        assert_eq!(pop_drops(&BlockView::new("minecraft:trip_wire")),
                   vec![("minecraft:string".to_string(), 1)]);
        assert_eq!(
            pop_drops_full(&BlockView::new("minecraft:melon_block"),
                           0.0),
            Some(vec![("minecraft:melon_slice".to_string(), 3)]));
        // Registry drop field: deadbush drops sticks
        // 0..=2, never wheat seeds (see drop audit).
        assert_eq!(
            pop_drops_full(&BlockView::new("minecraft:deadbush"),
                           0.99),
            Some(vec![("minecraft:stick".to_string(), 2)]));
        assert!(is_water_breakable("trip_wire"));
        assert!(is_water_breakable("reeds"));
        // Bonemeal spread targets under canonical names.
        let ctx = BonemealCtx::default();
        for name in ["minecraft:dirt_with_roots",
                     "minecraft:pale_hanging_moss"] {
            assert!(bonemeal_use(&BlockView::new(name), &ctx, 0.0, 2)
                        .spends(), "{name}");
        }
        // Support rules.
        let mut w = TestWorld::new();
        let survives = |w: &TestWorld, pos: Pos| {
            can_survive(w, 0, pos, &w.block(0, pos))
        };
        w.put((0, 63, 0), "minecraft:water");
        w.put((0, 64, 0), "minecraft:frog_spawn");
        assert!(survives(&w, (0, 64, 0)));
        w.put((2, 63, 0), "minecraft:water");
        w.put((2, 64, 0), "minecraft:waterlily");
        assert!(survives(&w, (2, 64, 0)));
        w.put((4, 63, 0), "minecraft:dirt");
        w.put((5, 63, 0), "minecraft:water");
        w.put((4, 64, 0), "minecraft:reeds");
        assert!(survives(&w, (4, 64, 0)));
        w.put((6, 63, 0), "minecraft:hardened_clay");
        w.put((6, 64, 0), "minecraft:deadbush");
        assert!(survives(&w, (6, 64, 0)));
        w.put((8, 63, 0), "minecraft:dirt_with_roots");
        w.put((8, 64, 0), "minecraft:small_dripleaf_block");
        assert!(survives(&w, (8, 64, 0)));
        // Species standing sign: floating pops, grounded stays.
        w.put((10, 64, 0), "minecraft:acacia_standing_sign");
        assert!(!survives(&w, (10, 64, 0)));
        w.put((10, 63, 0), "minecraft:stone");
        assert!(survives(&w, (10, 64, 0)));
        w.put((12, 64, 0), "minecraft:stone");
        w.put((13, 64, 0), "minecraft:frame");
        assert!(survives(&w, (13, 64, 0)));
        // Canonical frog_spawn schedules its hatch tick on
        // neighbour update (code 9) and hatches.
        let mut e = BlockTickEngine::new(7);
        let mut fx = Vec::new();
        e.neighbor_update(&mut w, 0, 0, (0, 64, 0), &mut fx);
        assert!(e.export_scheduled().iter()
            .any(|&(_, _, p, code, _)| p == (0, 64, 0)
                 && code == 9));
        e.hatch_tick(&mut w, 1, 0, (0, 64, 0), &mut fx);
        assert_eq!(w.name((0, 64, 0)), "minecraft:air");
        assert!(fx.iter().any(|f| matches!(f,
            Effect::Custom { payload: 2003, .. })));
    }

    #[test]
    fn bh_attached_stem_canonical_bedrock_name() {
        // Legacy stored Java spelling reads as a stem.
        for short in ["attached_melon_stem",
                      "attached_pumpkin_stem"] {
            assert!(!is_solid_name(short), "{short}");
            assert!(is_water_breakable(short), "{short}");
        }
        assert_eq!(
            pop_drops(&BlockView::new(
                "minecraft:attached_melon_stem")),
            vec![("minecraft:melon_seeds".to_string(), 1)]);
        assert_eq!(
            pop_drops(&BlockView::new(
                "minecraft:attached_pumpkin_stem")),
            vec![("minecraft:pumpkin_seeds".to_string(), 1)]);
        let mut w = TestWorld::new();
        w.put((0, 63, 0), "minecraft:farmland");
        w.put((0, 64, 0), "minecraft:attached_melon_stem");
        assert!(can_survive(&w, 0, (0, 64, 0),
                            &w.block(0, (0, 64, 0))));
        w.put((2, 64, 0), "minecraft:attached_pumpkin_stem");
        assert!(!can_survive(&w, 0, (2, 64, 0),
                             &w.block(0, (2, 64, 0))));
        // Mature canonical stem fruits and attaches in
        // place: same name, growth kept, cardinal facing
        // pointing at the fruit cell.
        let mut w = TestWorld::new();
        w.set_block(0, (0, 63, 0),
            &BlockView::new("minecraft:farmland")
                .with_int("moisturized_amount", 7));
        w.set_block(0, (0, 64, 0),
            &BlockView::new("minecraft:melon_stem")
                .with_int("growth", 7)
                .with_int("facing_direction", 0));
        for d in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            w.put((d.0, 63, d.1), "minecraft:dirt");
        }
        let mut e = BlockTickEngine::new(11);
        let mut fx = Vec::new();
        let fruit_at = |w: &TestWorld| {
            [(1, 64, 0), (-1, 64, 0), (0, 64, 1),
             (0, 64, -1)].into_iter()
                .find(|&p| w.name(p) == "minecraft:melon_block")
        };
        for _ in 0..4000 {
            if fruit_at(&w).is_some() { break; }
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut fx);
        }
        let fruit = fruit_at(&w).expect("stem fruited");
        let stem = w.block(0, (0, 64, 0));
        assert_eq!(stem.name, "minecraft:melon_stem");
        assert_eq!(stem.int("growth", -1), 7);
        let want_facing = match fruit {
            (0, 64, -1) => 2, (0, 64, 1) => 3,
            (-1, 64, 0) => 4, _ => 5,
        };
        assert_eq!(stem.int("facing_direction", -1),
                   want_facing);
        // Attached stem never fruits a second time, even
        // with the fruit removed.
        w.set_block(0, fruit, &BlockView::new("minecraft:air"));
        for _ in 0..4000 {
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut fx);
        }
        assert_eq!(fruit_at(&w), None);
        assert_eq!(w.name((0, 64, 0)), "minecraft:melon_stem");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_books_bitmask_audit {
    use super::*;

    // Partial translators directly: the public paths try
    // the registry first and would mask a partial bug.

    #[test]
    fn bh_books_stored_is_bitmask_not_count() {
        // Lone high slot is its mask bit, not count 1.
        let v = java_to_bedrock_partial(
            "minecraft:chiseled_bookshelf",
            &[("slot_5_occupied", "true")]);
        assert_eq!(v.int("books_stored", -1), 32);
        // Slots 1/3/5 are mask 42, not count 3.
        let v = java_to_bedrock_partial(
            "minecraft:chiseled_bookshelf",
            &[("slot_1_occupied", "true"),
              ("slot_3_occupied", "true"),
              ("slot_5_occupied", "true")]);
        assert_eq!(v.int("books_stored", -1), 42);
        // Explicit all-false (even without slot_0) is
        // mask 0 written, not a silent default-fill.
        let v = java_to_bedrock_partial(
            "minecraft:chiseled_bookshelf",
            &[("slot_2_occupied", "false")]);
        assert_eq!(v.int("books_stored", -1), 0);
        // No slot props at all writes nothing.
        let v = java_to_bedrock_partial(
            "minecraft:chiseled_bookshelf", &[]);
        assert_eq!(v.int("books_stored", -1), -1);
        // Reverse: every mask expands to its slots and
        // round-trips exactly through the partial pair.
        for mask in [0i64, 1, 32, 42, 63] {
            let view = BlockView::new(
                "minecraft:chiseled_bookshelf")
                .with_int("books_stored", mask);
            let j = bedrock_to_java_partial(&view);
            let owned: Vec<(String, String)> = (0..6)
                .map(|i| {
                    let k = format!("slot_{i}_occupied");
                    assert_eq!(j.get(&k),
                        Some(if mask & (1 << i) != 0 {
                            "true"
                        } else { "false" }),
                        "mask {mask} slot {i}");
                    (k, j.get(&format!("slot_{i}_occupied"))
                        .unwrap().to_string())
                }).collect();
            let props: Vec<(&str, &str)> = owned.iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let back = java_to_bedrock_partial(
                "minecraft:chiseled_bookshelf", &props);
            assert_eq!(back.int("books_stored", -1), mask,
                       "mask {mask}");
        }
    }

    #[test]
    fn bh_audit_brewing_trial_petals_carpet_partial() {
        // Brewing stand bottle bits decode in reverse
        // (the old partial dropped has_bottle_*).
        let view = BlockView::new("minecraft:brewing_stand")
            .with_int("brewing_stand_slot_a_bit", 1)
            .with_int("brewing_stand_slot_b_bit", 0)
            .with_int("brewing_stand_slot_c_bit", 1);
        let j = bedrock_to_java_partial(&view);
        assert_eq!(j.get("has_bottle_0"), Some("true"));
        assert_eq!(j.get("has_bottle_1"), Some("false"));
        assert_eq!(j.get("has_bottle_2"), Some("true"));
        // Trial spawner state enum both ways (registry
        // table 0..=5), never dropped.
        for (n, name) in [(0, "inactive"),
                          (1, "waiting_for_players"),
                          (2, "active"),
                          (3, "waiting_for_reward_ejection"),
                          (4, "ejecting_reward"),
                          (5, "cooldown")] {
            let view = BlockView::new(
                "minecraft:trial_spawner")
                .with_int("trial_spawner_state", n);
            assert_eq!(bedrock_to_java_partial(&view)
                           .get("trial_spawner_state"),
                       Some(name), "state {n}");
            let back = java_to_bedrock_partial(
                "minecraft:trial_spawner",
                &[("trial_spawner_state", name)]);
            assert_eq!(back.int("trial_spawner_state", -1),
                       n, "state {name}");
        }
        // Pink petals: growth <-> flower_amount, never
        // age; growth saturates at flower_amount 4.
        let view = BlockView::new("minecraft:pink_petals")
            .with_int("growth", 2);
        let j = bedrock_to_java_partial(&view);
        assert_eq!(j.get("flower_amount"), Some("3"));
        assert_eq!(j.get("age"), None);
        let view = BlockView::new("minecraft:pink_petals")
            .with_int("growth", 7);
        assert_eq!(bedrock_to_java_partial(&view)
                       .get("flower_amount"), Some("4"));
        let back = java_to_bedrock_partial(
            "minecraft:pink_petals",
            &[("flower_amount", "3")]);
        assert_eq!(back.int("growth", -1), 2);
        // Pale moss carpet sides cross direct both ways;
        // upper_block_bit invents no Java half.
        let view = BlockView::new(
            "minecraft:pale_moss_carpet")
            .with_str("pale_moss_carpet_side_north", "short")
            .with_str("pale_moss_carpet_side_east", "tall")
            .with_str("pale_moss_carpet_side_south", "none")
            .with_int("upper_block_bit", 1);
        let j = bedrock_to_java_partial(&view);
        assert_eq!(j.get("north"), Some("short"));
        assert_eq!(j.get("east"), Some("tall"));
        assert_eq!(j.get("south"), Some("none"));
        assert_eq!(j.get("half"), None);
        let back = java_to_bedrock_partial(
            "minecraft:pale_moss_carpet",
            &[("north", "short"), ("east", "tall"),
              ("south", "none"), ("west", "none")]);
        assert_eq!(back.string(
            "pale_moss_carpet_side_north"), Some("short"));
        assert_eq!(back.string(
            "pale_moss_carpet_side_east"), Some("tall"));
        assert_eq!(back.string(
            "pale_moss_carpet_side_south"), Some("none"));
        assert_eq!(back.string(
            "pale_moss_carpet_side_west"), Some("none"));
        // A wall's none/tall still lands on the wall
        // keys, never the carpet keys.
        let wall = java_to_bedrock_partial(
            "minecraft:cobblestone_wall",
            &[("north", "tall"), ("east", "low")]);
        assert_eq!(wall.string("wall_connection_type_north"),
                   Some("tall"));
        assert_eq!(wall.string("wall_connection_type_east"),
                   Some("short"));
        assert_eq!(wall.string(
            "pale_moss_carpet_side_north"), None);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_registry_drop_audit {
    use super::*;

    fn full(name: &str, roll: f64)
        -> Option<Vec<(String, i32)>>
    {
        pop_drops_full(&BlockView::new(name), roll)
    }
    fn one(name: &str, n: i32) -> Option<Vec<(String, i32)>> {
        Some(vec![(format!("minecraft:{name}"), n)])
    }

    #[test]
    fn bh_registry_drop_field_audit() {
        // Kelp drops itself; seagrass stays shears-only.
        assert_eq!(full("minecraft:kelp", 0.5), one("kelp", 1));
        assert_eq!(pop_drops(&BlockView::new("minecraft:kelp")),
                   vec![("minecraft:kelp".to_string(), 1)]);
        assert_eq!(full("minecraft:seagrass", 0.5),
                   Some(Vec::new()));
        assert!(pop_drops(&BlockView::new("minecraft:seagrass"))
                    .is_empty());
        // Soul campfire: soul_soil, not charcoal.
        assert_eq!(full("minecraft:campfire", 0.5),
                   one("charcoal", 2));
        assert_eq!(full("minecraft:soul_campfire", 0.5),
                   one("soul_soil", 1));
        // Tinted glass drops itself; plain/stained glass
        // and panes drop nothing bare.
        assert_eq!(full("minecraft:tinted_glass", 0.5),
                   one("tinted_glass", 1));
        for name in ["minecraft:glass",
                     "minecraft:white_stained_glass",
                     "minecraft:glass_pane",
                     "minecraft:white_stained_glass_pane"] {
            assert_eq!(full(name, 0.5), Some(Vec::new()),
                       "{name}");
        }
        // Full snow: 4 snowballs (no height state);
        // layers keep height+1.
        assert_eq!(full("minecraft:snow", 0.5),
                   one("snowball", 4));
        let layer = BlockView::new("minecraft:snow_layer")
            .with_int("height", 2);
        assert_eq!(pop_drops_full(&layer, 0.5),
                   one("snowball", 3));
        // Dead bush: sticks 0..=2 across the roll range.
        assert_eq!(full("minecraft:deadbush", 0.0),
                   Some(Vec::new()));
        assert_eq!(full("minecraft:deadbush", 0.5),
                   one("stick", 1));
        assert_eq!(full("minecraft:dead_bush", 0.99),
                   one("stick", 2));
        // Identity-fallback inventions now explicit.
        assert_eq!(full("minecraft:ender_chest", 0.5),
                   one("obsidian", 8));
        assert_eq!(full("minecraft:web", 0.5),
                   one("string", 1));
        assert_eq!(full("minecraft:cobweb", 0.5),
                   one("string", 1));
        assert_eq!(full("minecraft:chorus_plant", 0.5),
                   one("chorus_fruit", 1));
        for name in ["minecraft:cave_vines_body_with_berries",
                     "minecraft:cave_vines_head_with_berries"] {
            assert_eq!(full(name, 0.5),
                       one("glow_berries", 1), "{name}");
        }
        for name in ["minecraft:beehive", "minecraft:bee_nest",
                     "minecraft:glow_lichen", "minecraft:vine",
                     "minecraft:hanging_roots",
                     "minecraft:cave_vines",
                     "minecraft:frog_spawn",
                     "minecraft:turtle_egg"] {
            assert_eq!(full(name, 0.5), Some(Vec::new()),
                       "{name}");
        }
        // Pitcher: mature plant, immature pod, upper none.
        let mature = BlockView::new("minecraft:pitcher_crop")
            .with_int("growth", 4);
        assert_eq!(pop_drops_full(&mature, 0.5),
                   one("pitcher_plant", 1));
        let young = BlockView::new("minecraft:pitcher_crop")
            .with_int("growth", 1);
        assert_eq!(pop_drops_full(&young, 0.5),
                   one("pitcher_pod", 1));
        let upper = BlockView::new("minecraft:pitcher_crop")
            .with_int("growth", 4)
            .with_int("upper_block_bit", 1);
        assert_eq!(pop_drops_full(&upper, 0.5),
                   Some(Vec::new()));
        // Mushroom blocks 0..=2, heart 1..=3 resin,
        // gilded blackstone gamble band.
        assert_eq!(full("minecraft:brown_mushroom_block", 0.0),
                   Some(Vec::new()));
        assert_eq!(full("minecraft:red_mushroom_block", 0.99),
                   one("red_mushroom", 2));
        assert_eq!(full("minecraft:creaking_heart", 0.0),
                   one("resin_clump", 1));
        assert_eq!(full("minecraft:creaking_heart", 0.99),
                   one("resin_clump", 3));
        assert_eq!(full("minecraft:gilded_blackstone", 0.5),
                   one("gilded_blackstone", 1));
        assert_eq!(full("minecraft:gilded_blackstone", 0.0),
                   one("gold_nugget", 2));
        assert_eq!(full("minecraft:gilded_blackstone", 0.099),
                   one("gold_nugget", 5));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_light_emission_exact_names {
    use super::*;

    fn emit(name: &str) -> i32 {
        light_emission(&BlockView::new(name))
    }
    fn emit_lit(name: &str, lit: i64) -> i32 {
        light_emission(
            &BlockView::new(name).with_int("lit", lit))
    }

    #[test]
    fn bh_light_emission_exact_names() {
        // Lit deepslate ore pairs with lit stone ore;
        // both unlit ores stay dark.
        assert_eq!(emit("minecraft:lit_redstone_ore"), 9);
        assert_eq!(emit("minecraft:lit_deepslate_redstone_ore"), 9);
        assert_eq!(emit("minecraft:redstone_ore"), 0);
        assert_eq!(emit("minecraft:deepslate_redstone_ore"), 0);
        // Plain + coloured candle cakes: one lit candle.
        for name in ["minecraft:candle_cake",
                     "minecraft:white_candle_cake",
                     "minecraft:black_candle_cake",
                     "minecraft:light_blue_candle_cake"] {
            assert_eq!(emit_lit(name, 1), 3, "{name}");
            assert_eq!(emit_lit(name, 0), 0, "{name}");
        }
        // A stray candles count on a cake cannot inflate
        // it past the single-candle value.
        let cake = BlockView::new("minecraft:red_candle_cake")
            .with_int("lit", 1).with_int("candles", 3);
        assert_eq!(light_emission(&cake), 3);
        // Plain/coloured candles keep the count scaling.
        assert_eq!(emit_lit("minecraft:white_candle", 1), 3);
        let four = BlockView::new("minecraft:candle")
            .with_int("lit", 1).with_int("candles", 3);
        assert_eq!(light_emission(&four), 12);
        // Copper bulbs: 15/12/8/4 lit by oxidation stage,
        // waxed twins included; unlit and absent-lit dark.
        for (name, want) in [
            ("minecraft:copper_bulb", 15),
            ("minecraft:waxed_copper_bulb", 15),
            ("minecraft:exposed_copper_bulb", 12),
            ("minecraft:waxed_exposed_copper_bulb", 12),
            ("minecraft:weathered_copper_bulb", 8),
            ("minecraft:waxed_weathered_copper_bulb", 8),
            ("minecraft:oxidized_copper_bulb", 4),
            ("minecraft:waxed_oxidized_copper_bulb", 4),
        ] {
            assert_eq!(emit_lit(name, 1), want, "{name}");
            assert_eq!(emit_lit(name, 0), 0, "{name}");
            assert_eq!(emit(name), 0, "{name}");
        }
        // Legacy stored wall-torch spellings emit like
        // their canonical torch names; unlit stays dark.
        assert_eq!(emit("minecraft:wall_torch"), 14);
        assert_eq!(emit("minecraft:soul_wall_torch"), 10);
        assert_eq!(emit("minecraft:redstone_wall_torch"), 7);
        assert_eq!(emit("minecraft:unlit_redstone_torch"), 0);
        // The allocation-free table path agrees (same
        // `lit` key, already in LIGHT_STATE_KEYS).
        assert_eq!(light_class_with(
            "minecraft:oxidized_copper_bulb",
            |k| (k == "lit").then_some(1)).1, 4);
        assert_eq!(light_class_with(
            "minecraft:lit_deepslate_redstone_ore",
            |_| None).1, 9);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_solid_opacity_exact_names {
    use super::*;

    #[test]
    fn bh_solid_opacity_exact_names() {
        // Every canonical name the registry solid field
        // marks 0 that this fallback used to read solid +
        // opaque 15 (see header audit), plus the legacy
        // stored spellings accepted elsewhere in the file.
        for short in [
            "blue_orchid", "brain_coral", "brain_coral_wall_fan",
            "bubble_coral", "bubble_coral_wall_fan",
            "cave_vines_body_with_berries",
            "cave_vines_head_with_berries", "chalkboard",
            "closed_eyeblossom", "open_eyeblossom",
            "colored_torch_blue", "colored_torch_green",
            "colored_torch_purple", "colored_torch_red",
            "dead_brain_coral", "dead_brain_coral_wall_fan",
            "dead_bubble_coral", "dead_bubble_coral_wall_fan",
            "dead_fire_coral", "dead_fire_coral_wall_fan",
            "dead_horn_coral", "dead_horn_coral_wall_fan",
            "dead_tube_coral", "dead_tube_coral_wall_fan",
            "fire_coral", "fire_coral_wall_fan", "frog_spawn",
            "horn_coral", "horn_coral_wall_fan", "moving_block",
            "pale_hanging_moss", "piston_arm_collision",
            "powder_snow", "resin_clump", "sculk_vein",
            "sea_pickle", "sticky_piston_arm_collision",
            "structure_void", "tube_coral",
            "tube_coral_wall_fan", "underwater_torch",
            // Legacy stored spellings.
            "frogspawn", "wall_torch", "soul_wall_torch",
            "redstone_wall_torch", "powered_rail",
        ] {
            assert!(!is_solid_name(short), "{short}");
            assert_eq!(light_opacity_name(short), 0, "{short}");
            assert_eq!(light_class_with(short, |_| None).0, 0,
                       "{short}");
        }
        // Coral blocks are full cubes: the `_coral` suffix
        // must not swallow `*_coral_block`.
        for short in ["brain_coral_block", "dead_tube_coral_block",
                      "stone", "oak_log", "snow"] {
            assert!(is_solid_name(short), "{short}");
            assert_eq!(light_opacity_name(short), 15, "{short}");
        }
        // Pre-existing partial/opaque rows unchanged.
        assert_eq!(light_opacity_name("oak_slab"), 1);
        assert_eq!(light_opacity_name("oak_leaves"), 1);
        assert_eq!(light_opacity_name("azalea_leaves_flowered"), 1);
        assert_eq!(light_opacity_name("tinted_glass"), 15);
        assert_eq!(light_opacity_name("water"), 1);
        assert_eq!(light_opacity_name("cobweb"), 1);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_flammability_canonical {
    use super::*;

    #[test]
    fn bh_flammability_canonical_exact_names() {
        // Bare canonical names (data/block_registry.txt)
        // the `_suffix` arms cannot reach: the one
        // Bedrock `bed`, oak `fence_gate`/`trapdoor`.
        for short in ["bed", "fence_gate", "trapdoor"] {
            assert_eq!(flammability(short), (5, 20), "{short}");
            assert!(is_flammable(short), "{short}");
        }
        // Prefixed wood forms keep the same rate.
        for short in ["oak_fence_gate", "spruce_trapdoor",
                      "wooden_door", "oak_planks"] {
            assert_eq!(flammability(short), (5, 20), "{short}");
        }
        // Nether wood never burns, however the generic
        // suffix arms spell it (34 registry names).
        for short in [
            "crimson_planks", "crimson_stairs",
            "crimson_slab", "crimson_double_slab",
            "crimson_fence", "crimson_fence_gate",
            "crimson_door", "crimson_trapdoor",
            "crimson_button", "crimson_pressure_plate",
            "crimson_standing_sign", "crimson_wall_sign",
            "crimson_hanging_sign", "crimson_stem",
            "crimson_hyphae", "stripped_crimson_stem",
            "stripped_crimson_hyphae",
            "warped_planks", "warped_stairs",
            "warped_slab", "warped_double_slab",
            "warped_fence", "warped_fence_gate",
            "warped_door", "warped_trapdoor",
            "warped_button", "warped_pressure_plate",
            "warped_standing_sign", "warped_wall_sign",
            "warped_hanging_sign", "warped_stem",
            "warped_hyphae", "stripped_warped_stem",
            "stripped_warped_hyphae",
        ] {
            assert_eq!(flammability(short), (0, 0), "{short}");
            assert!(!is_flammable(short), "{short}");
        }
        // Untouched rows stay pinned.
        assert_eq!(flammability("oak_leaves"), (30, 60));
        assert_eq!(flammability("white_wool"), (30, 60));
        assert_eq!(flammability("white_carpet"), (60, 20));
        assert_eq!(flammability("moss_carpet"), (0, 0));
        assert_eq!(flammability("stone"), (0, 0));
    }

    #[test]
    fn bh_flammability_stone_metal_suffix_overreach() {
        // Stone/metal/brick shapes the bare wood-suffix
        // arm claimed at (5, 20): 167 registry names in
        // all (data/block_registry.txt), sampled per
        // family here. Moss carpets too: the `_carpet`
        // suffix sat below the moss-excluding carpet
        // arm, contradicting its own (0, 0) pin above.
        for short in [
            "stone_stairs", "normal_stone_stairs",
            "stone_brick_stairs", "andesite_stairs",
            "granite_slab", "diorite_double_slab",
            "brick_stairs", "mud_brick_slab",
            "nether_brick_stairs", "nether_brick_fence",
            "red_nether_brick_slab", "blackstone_stairs",
            "polished_blackstone_slab",
            "cobbled_deepslate_stairs",
            "deepslate_tile_slab", "tuff_stairs",
            "polished_tuff_slab", "quartz_stairs",
            "sandstone_slab", "red_sandstone_stairs",
            "prismarine_stairs", "dark_prismarine_slab",
            "purpur_stairs", "end_brick_stairs",
            "mossy_cobblestone_stairs",
            "cut_copper_stairs", "cut_copper_slab",
            "exposed_cut_copper_stairs",
            "weathered_cut_copper_slab",
            "oxidized_cut_copper_stairs",
            "waxed_cut_copper_slab",
            "waxed_oxidized_cut_copper_stairs",
            "double_cut_copper_slab",
            "petrified_oak_slab",
            "petrified_oak_double_slab",
            "iron_door", "iron_trapdoor",
            "copper_door", "copper_trapdoor",
            "exposed_copper_door",
            "weathered_copper_trapdoor",
            "oxidized_copper_door",
            "waxed_copper_trapdoor",
            "waxed_weathered_copper_door",
            "stone_button", "polished_blackstone_button",
            "stone_pressure_plate",
            "polished_blackstone_pressure_plate",
            "heavy_weighted_pressure_plate",
            "light_weighted_pressure_plate",
            "moss_carpet", "pale_moss_carpet",
        ] {
            assert_eq!(flammability(short), (0, 0), "{short}");
            assert!(!is_flammable(short), "{short}");
        }
        // Every wood species keeps the wood rate across
        // the same shapes, stripped and legacy included.
        for short in [
            "oak_stairs", "spruce_slab", "birch_door",
            "jungle_trapdoor", "acacia_fence",
            "dark_oak_fence_gate", "mangrove_button",
            "cherry_pressure_plate", "pale_oak_hanging_sign",
            "pale_oak_standing_sign", "bamboo_stairs",
            "bamboo_mosaic_slab", "oak_log",
            "stripped_oak_log", "stripped_spruce_wood",
            "oak_sapling", "wooden_door",
            "wooden_button", "wooden_pressure_plate",
            "darkoak_standing_sign", "darkoak_wall_sign",
            "standing_sign", "wall_sign",
            "standing_banner", "wall_banner",
        ] {
            assert_eq!(flammability(short), (5, 20), "{short}");
        }
        // Unproven either way (no flammability table on
        // disk): kept at the old rate, still owed.
        for short in [
            "melon_stem", "pumpkin_stem", "mushroom_stem",
            "chorus_flower", "resin_brick_stairs",
            "resin_brick_slab",
        ] {
            assert_eq!(flammability(short), (5, 20), "{short}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_pop_drops_registry_identity {
    use super::*;

    fn pop(name: &str) -> Vec<(String, i32)> {
        pop_drops(&BlockView::new(name))
    }
    fn one(name: &str) -> Vec<(String, i32)> {
        vec![(format!("minecraft:{name}"), 1)]
    }

    #[test]
    fn bh_pop_drops_registry_identity_audit() {
        // Signs drop the item form (registry drop
        // field): bare = oak, darkoak irregular.
        assert_eq!(pop("minecraft:standing_sign"),
                   one("oak_sign"));
        assert_eq!(pop("minecraft:wall_sign"), one("oak_sign"));
        assert_eq!(pop("minecraft:acacia_standing_sign"),
                   one("acacia_sign"));
        assert_eq!(pop("minecraft:acacia_wall_sign"),
                   one("acacia_sign"));
        assert_eq!(pop("minecraft:darkoak_standing_sign"),
                   one("dark_oak_sign"));
        assert_eq!(pop("minecraft:darkoak_wall_sign"),
                   one("dark_oak_sign"));
        assert_eq!(pop("minecraft:pale_oak_wall_sign"),
                   one("pale_oak_sign"));
        // Hanging signs drop themselves (unchanged).
        assert_eq!(pop("minecraft:oak_hanging_sign"),
                   one("oak_hanging_sign"));
        // Banners, bamboo sapling, reeds, chorus.
        assert_eq!(pop("minecraft:standing_banner"),
                   one("banner"));
        assert_eq!(pop("minecraft:wall_banner"), one("banner"));
        assert_eq!(pop("minecraft:bamboo_sapling"),
                   one("bamboo"));
        assert_eq!(pop("minecraft:reeds"), one("sugar_cane"));
        assert_eq!(pop("minecraft:chorus_plant"),
                   one("chorus_fruit"));
        // Legacy stored spellings.
        assert_eq!(pop("minecraft:redstone_wall_torch"),
                   one("redstone_torch"));
        assert_eq!(pop("minecraft:powered_rail"),
                   one("golden_rail"));
        assert_eq!(pop("minecraft:golden_rail"),
                   one("golden_rail"));
        // Empty registry drop field: nothing bare.
        for name in [
            "minecraft:frog_spawn", "minecraft:frogspawn",
            "minecraft:pale_hanging_moss",
            "minecraft:glow_lichen", "minecraft:sculk_vein",
            "minecraft:vine", "minecraft:hanging_roots",
            "minecraft:nether_sprouts",
            "minecraft:small_dripleaf_block",
            "minecraft:turtle_egg",
            "minecraft:small_amethyst_bud",
            "minecraft:medium_amethyst_bud",
            "minecraft:large_amethyst_bud",
            "minecraft:brain_coral", "minecraft:brain_coral_fan",
            "minecraft:brain_coral_wall_fan",
            "minecraft:dead_tube_coral",
            "minecraft:dead_tube_coral_wall_fan",
        ] {
            assert!(pop(name).is_empty(), "{name}");
        }
        // Coral blocks are full cubes, outside the
        // coral-plant arm (identity, as before).
        assert_eq!(pop("minecraft:dead_brain_coral_block"),
                   one("dead_brain_coral_block"));
        // Agree with pop_drops_full counts/halves.
        assert_eq!(pop("minecraft:amethyst_cluster"),
                   vec![("minecraft:amethyst_shard".to_string(),
                         4)]);
        assert_eq!(pop("minecraft:bed"), one("bed"));
        let head = BlockView::new("minecraft:bed")
            .with_int("head_piece_bit", 1);
        assert!(pop_drops(&head).is_empty());
        // Pre-existing rows unchanged.
        assert_eq!(pop("minecraft:kelp"), one("kelp"));
        assert_eq!(pop("minecraft:trip_wire"), one("string"));
        assert_eq!(pop("minecraft:torch"), one("torch"));
        assert_eq!(pop("minecraft:oak_sapling"),
                   one("oak_sapling"));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_can_survive_shadowed {
    use super::*;
    use super::tests::TestWorld;

    #[test]
    fn bh_can_survive_shadowed_arms() {
        let mut w = TestWorld::new();
        let survives = |w: &TestWorld, pos: Pos| {
            can_survive(w, 0, pos, &w.block(0, pos))
        };
        // Chorus flower on end stone / chorus plant:
        // was claimed by is_ground_plant `_flower` and
        // popped (end_stone is not soil).
        assert!(!is_ground_plant("chorus_flower"));
        w.put((0, 63, 0), "minecraft:end_stone");
        w.put((0, 64, 0), "minecraft:chorus_flower");
        assert!(survives(&w, (0, 64, 0)));
        w.put((2, 64, 0), "minecraft:chorus_flower");
        assert!(!survives(&w, (2, 64, 0)));
        // Hanging roots / spore blossom hang: ceiling
        // keeps them, floor alone does not.
        assert!(!is_ground_plant("hanging_roots"));
        assert!(!is_ground_plant("spore_blossom"));
        w.put((4, 65, 0), "minecraft:dirt_with_roots");
        w.put((4, 64, 0), "minecraft:hanging_roots");
        assert!(survives(&w, (4, 64, 0)));
        w.put((6, 63, 0), "minecraft:dirt");
        w.put((6, 64, 0), "minecraft:hanging_roots");
        assert!(!survives(&w, (6, 64, 0)));
        w.put((8, 65, 0), "minecraft:stone");
        w.put((8, 64, 0), "minecraft:spore_blossom");
        assert!(survives(&w, (8, 64, 0)));
        w.put((10, 63, 0), "minecraft:dirt");
        w.put((10, 64, 0), "minecraft:spore_blossom");
        assert!(!survives(&w, (10, 64, 0)));
        // Mangrove roots are solid registry blocks, not
        // ground plants: no soil demanded, solid read.
        for name in ["mangrove_roots", "muddy_mangrove_roots"] {
            assert!(is_solid_name(name), "{name}");
            assert!(!is_ground_plant(name), "{name}");
        }
        assert!(!is_solid_name("crimson_roots"));
        assert!(!is_solid_name("hanging_roots"));
        w.put((12, 64, 0), "minecraft:mangrove_roots");
        assert!(survives(&w, (12, 64, 0)));
        // Lantern precise rule is live: standing needs
        // ground, hanging needs ceiling.
        w.put((14, 65, 0), "minecraft:stone");
        w.put((14, 64, 0), "minecraft:lantern");
        assert!(!survives(&w, (14, 64, 0)));
        w.blocks.insert((0, (14, 64, 0)),
            BlockView::new("minecraft:lantern")
                .with_int("hanging", 1));
        assert!(survives(&w, (14, 64, 0)));
        w.put((16, 63, 0), "minecraft:stone");
        w.blocks.insert((0, (16, 64, 0)),
            BlockView::new("minecraft:soul_lantern")
                .with_int("hanging", 1));
        assert!(!survives(&w, (16, 64, 0)));
        w.put((16, 64, 0), "minecraft:soul_lantern");
        assert!(survives(&w, (16, 64, 0)));
        // Coloured / underwater torches pop unsupported.
        for name in ["colored_torch_blue", "underwater_torch"] {
            w.put((18, 64, 0), &format!("minecraft:{name}"));
            assert!(!survives(&w, (18, 64, 0)), "{name}");
            w.put((18, 63, 0), "minecraft:stone");
            assert!(survives(&w, (18, 64, 0)), "{name}");
            w.blocks.remove(&(0, (18, 63, 0)));
        }
        // Two-high plant upper half on its lower half.
        w.put((20, 63, 0), "minecraft:dirt");
        w.put((20, 64, 0), "minecraft:sunflower");
        w.put((20, 65, 0), "minecraft:sunflower");
        assert!(survives(&w, (20, 64, 0)));
        assert!(survives(&w, (20, 65, 0)));
        // Ordinary ground flower unchanged.
        w.put((22, 63, 0), "minecraft:grass_block");
        w.put((22, 64, 0), "minecraft:poppy");
        assert!(survives(&w, (22, 64, 0)));
        assert!(is_ground_plant("crimson_roots"));
    }
}

// BH bamboo can_survive soil tests: the bamboo arm of
// `can_survive` must agree exhaustively with the single
// owner `live48::bamboo::bamboo_survives_on` -- every
// canonical soil (incl. pale_moss_block,
// muddy_mangrove_roots, suspicious_sand,
// suspicious_gravel, missed by the deleted duplicate
// list), own stalk/sapling, and the Bedrock alias
// `dirt_with_roots` survive for both stalk and sapling;
// near-miss non-soils pop. Explicit lists (not just
// owner equivalence) so a soil dropped from the owner
// also fails here.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_bamboo_can_survive_soils {
    use super::*;
    use super::tests::TestWorld;

    #[test]
    fn bh_bamboo_can_survive_exhaustive_soils() {
        // Canonical SOILS (live48 owner order) + own
        // stalk/sapling + Bedrock alias dirt_with_roots.
        const SURVIVES_ON: &[&str] = &[
            "grass_block", "dirt", "podzol", "coarse_dirt",
            "rooted_dirt", "moss_block", "mycelium", "mud",
            "pale_moss_block", "muddy_mangrove_roots",
            "sand", "red_sand", "suspicious_sand",
            "gravel", "suspicious_gravel",
            "bamboo", "bamboo_sapling", "dirt_with_roots",
        ];
        const POPS_ON: &[&str] = &[
            "air", "stone", "farmland", "grass_path",
            "dirt_path", "clay", "mangrove_roots",
            "moss_carpet", "pale_moss_carpet", "soul_sand",
            "soul_soil", "netherrack", "sandstone",
            "terracotta", "oak_log", "water",
        ];
        for plant in ["bamboo", "bamboo_sapling"] {
            for below in SURVIVES_ON {
                let mut w = TestWorld::new();
                w.put((0, 63, 0),
                      &format!("minecraft:{below}"));
                w.put((0, 64, 0),
                      &format!("minecraft:{plant}"));
                assert!(can_survive(
                    &w, 0, (0, 64, 0), &w.block(0, (0, 64, 0))),
                    "{plant} on {below}");
                assert!(crate::live48::bamboo::
                    bamboo_survives_on(below),
                    "owner {below}");
            }
            for below in POPS_ON {
                let mut w = TestWorld::new();
                w.put((0, 63, 0),
                      &format!("minecraft:{below}"));
                w.put((0, 64, 0),
                      &format!("minecraft:{plant}"));
                assert!(!can_survive(
                    &w, 0, (0, 64, 0), &w.block(0, (0, 64, 0))),
                    "{plant} on {below}");
                assert!(!crate::live48::bamboo::
                    bamboo_survives_on(below),
                    "owner {below}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// BH bamboo growth-state tests: a grown segment carries
// Velors `bamboo_grow` thickness/leaves/stage (Bedrock
// bamboo_stalk_thickness/bamboo_leaf_size/age_bit), not the
// old shared kelp row's bogus `age`/`kelp_age` reset.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_bamboo_growth_state {
    use super::tests::TestWorld;
    use super::*;

    fn seg(thickness: &str, leaf_size: &str) -> BlockView {
        BlockView::new("minecraft:bamboo")
            .with_int("age_bit", 0)
            .with_str("bamboo_leaf_size", leaf_size)
            .with_str("bamboo_stalk_thickness", thickness)
    }
    fn grow_top(w: &mut TestWorld, e: &mut BlockTickEngine,
                top: Pos) -> BlockView {
        let above = (top.0, top.1 + 1, top.2);
        for _ in 0..300 {
            e.random_tick(w, 0, &TickCtx::default(), 0, top,
                          &mut Vec::new());
            if w.name(above) == "minecraft:bamboo" {
                return w.block(0, above);
            }
        }
        panic!("bamboo at {top:?} never grew");
    }
    fn assert_clean(v: &BlockView) {
        assert!(v.states.iter().all(|(k, _)| {
            k != "age" && k != "kelp_age"
        }), "bogus age/kelp_age on grown bamboo: {:?}", v.states);
    }

    #[test]
    fn bh_bamboo_grown_segment_keeps_state() {
        // Height 1, thick parent: thickness inherited,
        // small leaves (nothing below), stage 0.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 63, 0), "minecraft:dirt");
        w.blocks.insert((0, (0, 64, 0)),
                        seg("thick", "small_leaves"));
        let nv = grow_top(&mut w, &mut e, (0, 64, 0));
        assert_eq!(nv.string("bamboo_stalk_thickness"),
                   Some("thick"));
        assert_eq!(nv.string("bamboo_leaf_size"),
                   Some("small_leaves"));
        assert_eq!(nv.int("age_bit", -1), 0);
        assert_clean(&nv);
        // Height 2, thin, below leafless: still thin,
        // small leaves, stage 0.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 63, 0), "minecraft:dirt");
        w.blocks.insert((0, (0, 64, 0)),
                        seg("thin", "no_leaves"));
        w.blocks.insert((0, (0, 65, 0)),
                        seg("thin", "no_leaves"));
        let nv = grow_top(&mut w, &mut e, (0, 65, 0));
        assert_eq!(nv.string("bamboo_stalk_thickness"),
                   Some("thin"));
        assert_eq!(nv.string("bamboo_leaf_size"),
                   Some("small_leaves"));
        assert_eq!(nv.int("age_bit", -1), 0);
        assert_clean(&nv);
        // Height 3, thin top but below carries large
        // leaves: new top large + thick (below-two is
        // bamboo), crown shifts up (below -> small,
        // below-two -> none), top itself untouched.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 63, 0), "minecraft:dirt");
        w.blocks.insert((0, (0, 64, 0)),
                        seg("thin", "small_leaves"));
        w.blocks.insert((0, (0, 65, 0)),
                        seg("thin", "large_leaves"));
        w.blocks.insert((0, (0, 66, 0)),
                        seg("thin", "large_leaves"));
        let nv = grow_top(&mut w, &mut e, (0, 66, 0));
        assert_eq!(nv.string("bamboo_stalk_thickness"),
                   Some("thick"));
        assert_eq!(nv.string("bamboo_leaf_size"),
                   Some("large_leaves"));
        assert_eq!(nv.int("age_bit", -1), 0);
        assert_clean(&nv);
        assert_eq!(w.block(0, (0, 65, 0))
                       .string("bamboo_leaf_size"),
                   Some("small_leaves"));
        assert_eq!(w.block(0, (0, 64, 0))
                       .string("bamboo_leaf_size"),
                   Some("no_leaves"));
        assert_eq!(w.block(0, (0, 66, 0))
                       .string("bamboo_leaf_size"),
                   Some("large_leaves"));
        // Height 15: grown segment is stage 1 (age_bit 1)
        // and thick, whatever the 25% roll says.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 63, 0), "minecraft:dirt");
        for y in 64..=78 {
            w.blocks.insert((0, (0, y, 0)),
                            seg("thin", "no_leaves"));
        }
        let nv = grow_top(&mut w, &mut e, (0, 78, 0));
        assert_eq!(nv.int("age_bit", -1), 1);
        assert_eq!(nv.string("bamboo_stalk_thickness"),
                   Some("thick"));
        assert_eq!(nv.string("bamboo_leaf_size"),
                   Some("small_leaves"));
        assert_clean(&nv);
    }
}

// ---------------------------------------------------------------------------
// BH bamboo stalk bonemeal test: `bonemeal_use` is Pass
// (no unconditional GrowColumn/spend); the single owner
// is the `bamboo` arm of `server.rs::bonemeal_grow_column`.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_bamboo_bonemeal {
    use super::*;

    fn seg(thickness: &str, leaf_size: &str) -> BlockView {
        BlockView::new("minecraft:bamboo")
            .with_int("age_bit", 0)
            .with_str("bamboo_leaf_size", leaf_size)
            .with_str("bamboo_stalk_thickness", thickness)
    }

    #[test]
    fn bh_bamboo_bonemeal_no_unconditional_spend() {
        // The pure decision cannot see the stalk: Pass,
        // never GrowColumn, whatever the rolls.
        let ctx = BonemealCtx::default();
        assert_eq!(
            bonemeal_use(&seg("thick", "large_leaves"),
                         &ctx, 0.0, 5),
            BonemealOutcome::Pass);
    }
}

// ---------------------------------------------------------------------------
// BH bamboo live48 wiring tests: the stalk random-tick arm
// and the sapling neighbour update run through live48
// (single owner), not a local column_grow duplicate.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_bamboo_live48_wiring {
    use super::tests::TestWorld;
    use super::*;

    fn seg(thickness: &str, leaf_size: &str,
           age_bit: i64) -> BlockView {
        BlockView::new("minecraft:bamboo")
            .with_int("age_bit", age_bit)
            .with_str("bamboo_leaf_size", leaf_size)
            .with_str("bamboo_stalk_thickness", thickness)
    }

    #[test]
    fn bh_bamboo_sapling_neighbor_convert_pop_unchanged() {
        // Surviving sapling, bamboo above: converts in
        // place to the DEFAULT stalk (thin/no_leaves/
        // stage 0), inheriting nothing from the segment
        // above, and drops nothing.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 63, 0), "minecraft:dirt");
        w.put((0, 64, 0), "minecraft:bamboo_sapling");
        w.blocks.insert((0, (0, 65, 0)),
                        seg("thick", "large_leaves", 1));
        let mut fx = Vec::new();
        e.neighbor_update(&mut w, 0, 0, (0, 64, 0), &mut fx);
        let v = w.block(0, (0, 64, 0));
        assert_eq!(v.name, "minecraft:bamboo");
        assert_eq!(v.string("bamboo_stalk_thickness"),
                   Some("thin"));
        assert_eq!(v.string("bamboo_leaf_size"),
                   Some("no_leaves"));
        assert_eq!(v.int("age_bit", -1), 0);
        assert!(!fx.iter().any(|f| matches!(f,
            Effect::Drop { .. })));
        // Unsupported sapling with bamboo above: survival
        // is judged first, so the generic pop still wins
        // (air + bamboo drop), no conversion.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 64, 0), "minecraft:bamboo_sapling");
        w.blocks.insert((0, (0, 65, 0)),
                        seg("thick", "large_leaves", 0));
        let mut fx = Vec::new();
        e.neighbor_update(&mut w, 0, 0, (0, 64, 0), &mut fx);
        assert_eq!(w.name((0, 64, 0)), "minecraft:air");
        assert!(fx.iter().any(|f| matches!(f,
            Effect::Drop { item, .. }
            if item == "minecraft:bamboo")));
        // Surviving sapling, nothing above: unchanged.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 63, 0), "minecraft:dirt");
        w.put((0, 64, 0), "minecraft:bamboo_sapling");
        let mut fx = Vec::new();
        e.neighbor_update(&mut w, 0, 0, (0, 64, 0), &mut fx);
        assert_eq!(w.name((0, 64, 0)),
                   "minecraft:bamboo_sapling");
        assert!(!fx.iter().any(|f| matches!(f,
            Effect::Drop { .. })));
        // Survival-first pin: conversion is gated on
        // survival judged BEFORE the bamboo-above
        // check. A sapling on a solid non-soil (not
        // just air below) with bamboo above pops with
        // exactly one bamboo drop and never converts;
        // the segment above is untouched.
        for below in ["stone", "farmland", "clay"] {
            let mut w = TestWorld::new();
            let mut e = BlockTickEngine::new(7);
            w.put((0, 63, 0),
                  &format!("minecraft:{below}"));
            w.put((0, 64, 0), "minecraft:bamboo_sapling");
            w.blocks.insert((0, (0, 65, 0)),
                            seg("thick", "large_leaves", 1));
            let mut fx = Vec::new();
            e.neighbor_update(&mut w, 0, 0, (0, 64, 0),
                              &mut fx);
            assert_eq!(w.name((0, 64, 0)), "minecraft:air",
                       "sapling on {below} must pop");
            assert_eq!(fx.iter().filter(|f| matches!(f,
                Effect::Drop { item, count, .. }
                if item == "minecraft:bamboo"
                    && *count == 1)).count(), 1,
                "sapling on {below} drop");
            let above = w.block(0, (0, 65, 0));
            assert_eq!(above.name, "minecraft:bamboo");
            assert_eq!(above.string(
                "bamboo_stalk_thickness"), Some("thick"));
            assert_eq!(above.int("age_bit", -1), 1);
        }
        // Own-kind support also survives first: a
        // sapling on stalk/sapling below, bamboo
        // above, converts to the default stalk.
        for below in ["bamboo", "bamboo_sapling"] {
            let mut w = TestWorld::new();
            let mut e = BlockTickEngine::new(7);
            w.put((0, 63, 0),
                  &format!("minecraft:{below}"));
            w.put((0, 64, 0), "minecraft:bamboo_sapling");
            w.blocks.insert((0, (0, 65, 0)),
                            seg("thick", "large_leaves", 1));
            let mut fx = Vec::new();
            e.neighbor_update(&mut w, 0, 0, (0, 64, 0),
                              &mut fx);
            let v = w.block(0, (0, 64, 0));
            assert_eq!(v.name, "minecraft:bamboo",
                       "sapling on {below} converts");
            assert_eq!(v.string("bamboo_stalk_thickness"),
                       Some("thin"), "on {below}");
            assert_eq!(v.string("bamboo_leaf_size"),
                       Some("no_leaves"), "on {below}");
            assert_eq!(v.int("age_bit", -1), 0,
                       "on {below}");
            assert!(!fx.iter().any(|f| matches!(f,
                Effect::Drop { .. })), "on {below}");
        }
        // Only a stalk above triggers conversion: a
        // surviving sapling under sapling/stone stays.
        for above in ["bamboo_sapling", "stone"] {
            let mut w = TestWorld::new();
            let mut e = BlockTickEngine::new(7);
            w.put((0, 63, 0), "minecraft:dirt");
            w.put((0, 64, 0), "minecraft:bamboo_sapling");
            w.put((0, 65, 0),
                  &format!("minecraft:{above}"));
            let mut fx = Vec::new();
            e.neighbor_update(&mut w, 0, 0, (0, 64, 0),
                              &mut fx);
            assert_eq!(w.name((0, 64, 0)),
                       "minecraft:bamboo_sapling",
                       "under {above} unchanged");
            assert!(!fx.iter().any(|f| matches!(f,
                Effect::Drop { .. })), "under {above}");
        }
        // First conversion only, no cascade: in a
        // sapling/sapling stack under a stalk, the
        // upper sapling converts on its update, the
        // lower stays sapling until its own update
        // (then converts, stalk now above it), and
        // re-updating a converted stalk is a no-op.
        // No drops at any step.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 62, 0), "minecraft:dirt");
        w.put((0, 63, 0), "minecraft:bamboo_sapling");
        w.put((0, 64, 0), "minecraft:bamboo_sapling");
        w.blocks.insert((0, (0, 65, 0)),
                        seg("thick", "large_leaves", 1));
        let mut fx = Vec::new();
        e.neighbor_update(&mut w, 0, 0, (0, 64, 0), &mut fx);
        assert_eq!(w.name((0, 64, 0)), "minecraft:bamboo");
        assert_eq!(w.name((0, 63, 0)),
                   "minecraft:bamboo_sapling",
                   "conversion must not cascade down");
        e.neighbor_update(&mut w, 0, 0, (0, 64, 0), &mut fx);
        let v = w.block(0, (0, 64, 0));
        assert_eq!(v.string("bamboo_stalk_thickness"),
                   Some("thin"), "converted stalk re-update");
        assert_eq!(v.int("age_bit", -1), 0);
        e.neighbor_update(&mut w, 0, 0, (0, 63, 0), &mut fx);
        assert_eq!(w.name((0, 63, 0)), "minecraft:bamboo");
        let above = w.block(0, (0, 65, 0));
        assert_eq!(above.string("bamboo_stalk_thickness"),
                   Some("thick"), "original stalk untouched");
        assert_eq!(above.int("age_bit", -1), 1);
        assert!(!fx.iter().any(|f| matches!(f,
            Effect::Drop { .. })));
    }

    #[test]
    fn bh_bamboo_sapling_neighbor_cascade_via_tick() {
        // Production cascade pin (not direct
        // `neighbor_update` calls): a stalk appearing
        // above a sapling stack converts the upper
        // sapling through the queued neighbour drain,
        // its `on_block_changed` re-queues the lower
        // sapling, and the lower converts in the SAME
        // tick drain (default stalk, no drops, original
        // stalk untouched).
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        e.config.random_tick_speed = 0;
        w.put((0, 62, 0), "minecraft:dirt");
        w.put((0, 63, 0), "minecraft:bamboo_sapling");
        w.put((0, 64, 0), "minecraft:bamboo_sapling");
        w.blocks.insert((0, (0, 65, 0)),
                        seg("thick", "large_leaves", 1));
        e.on_block_changed(0, (0, 65, 0));
        let fx = e.tick(&mut w, 1, &TickCtx::default(), &[]);
        for y in [63, 64] {
            let v = w.block(0, (0, y, 0));
            assert_eq!(v.name, "minecraft:bamboo",
                       "cascade y={y}");
            assert_eq!(v.string("bamboo_stalk_thickness"),
                       Some("thin"), "cascade y={y}");
            assert_eq!(v.string("bamboo_leaf_size"),
                       Some("no_leaves"), "cascade y={y}");
            assert_eq!(v.int("age_bit", -1), 0,
                       "cascade y={y}");
        }
        let top = w.block(0, (0, 65, 0));
        assert_eq!(top.string("bamboo_stalk_thickness"),
                   Some("thick"));
        assert_eq!(top.int("age_bit", -1), 1);
        assert!(!fx.iter().any(|f| matches!(f,
            Effect::Drop { .. })));
        // Bounded drain: with a 5-entry neighbour
        // budget the first tick reaches only the upper
        // sapling (stalk, E, W, above, upper); the
        // re-queued lower sapling carries over and
        // converts on the next tick, still drop-free.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        e.config.random_tick_speed = 0;
        e.config.max_neighbor_per_tick = 5;
        w.put((0, 62, 0), "minecraft:dirt");
        w.put((0, 63, 0), "minecraft:bamboo_sapling");
        w.put((0, 64, 0), "minecraft:bamboo_sapling");
        w.blocks.insert((0, (0, 65, 0)),
                        seg("thick", "large_leaves", 1));
        e.on_block_changed(0, (0, 65, 0));
        let fx = e.tick(&mut w, 1, &TickCtx::default(), &[]);
        assert_eq!(w.name((0, 64, 0)), "minecraft:bamboo");
        assert_eq!(w.name((0, 63, 0)),
                   "minecraft:bamboo_sapling",
                   "budget carry-over");
        assert!(!fx.iter().any(|f| matches!(f,
            Effect::Drop { .. })));
        e.config.max_neighbor_per_tick = 8192;
        let fx = e.tick(&mut w, 2, &TickCtx::default(), &[]);
        assert_eq!(w.name((0, 63, 0)), "minecraft:bamboo");
        assert!(!fx.iter().any(|f| matches!(f,
            Effect::Drop { .. })));
        // Unsupported lower sapling: the cascade does
        // not convert it -- survival is judged first
        // even though the converted stalk is now above
        // it, so it pops. Provenance for what follows:
        // Velors `can_survive` (crates/velors-world/
        // src/level/survive.rs, BambooSapling |
        // BambooStalk arm) requires a supports_bamboo
        // block below, so once the lower sapling pops
        // to air the converted segment above it -- and
        // then the original stalk above that -- are
        // unsupported and pop in the same neighbour
        // drain (the old pin stopped the cascade at
        // the lower sapling). Three bamboo drops total:
        // sapling, converted segment, original stalk.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        e.config.random_tick_speed = 0;
        w.put((0, 62, 0), "minecraft:stone");
        w.put((0, 63, 0), "minecraft:bamboo_sapling");
        w.put((0, 64, 0), "minecraft:bamboo_sapling");
        w.blocks.insert((0, (0, 65, 0)),
                        seg("thick", "large_leaves", 1));
        e.on_block_changed(0, (0, 65, 0));
        let fx = e.tick(&mut w, 1, &TickCtx::default(), &[]);
        for y in [63, 64, 65] {
            assert_eq!(w.name((0, y, 0)), "minecraft:air",
                       "unsupported cascade y={y}");
        }
        assert_eq!(fx.iter().filter(|f| matches!(f,
            Effect::Drop { item, count, .. }
            if item == "minecraft:bamboo"
                && *count == 1)).count(), 3);
    }

    #[test]
    fn bh_bamboo_random_tick_roll_order_and_fail_closed() {
        // Blocked above, stage-0 top: the 1/3 roll is
        // still drawn (Velors order), nothing grows.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 63, 0), "minecraft:dirt");
        w.blocks.insert((0, (0, 64, 0)),
                        seg("thin", "small_leaves", 0));
        w.put((0, 65, 0), "minecraft:stone");
        let mut expect = e.rng.clone();
        expect.below(3);
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (0, 64, 0), &mut Vec::new());
        assert_eq!(w.name((0, 65, 0)), "minecraft:stone");
        assert_eq!(e.rng.next_u64(), expect.next_u64());
        // Stage-1 top: no roll drawn, never grows.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 63, 0), "minecraft:dirt");
        w.blocks.insert((0, (0, 64, 0)),
                        seg("thin", "small_leaves", 1));
        let mut expect = e.rng.clone();
        e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                      (0, 64, 0), &mut Vec::new());
        assert_eq!(w.name((0, 65, 0)), "minecraft:air");
        assert_eq!(e.rng.next_u64(), expect.next_u64());
        // Unparsable stalk states: fail closed, no roll,
        // no growth, however often it is ticked.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 63, 0), "minecraft:dirt");
        w.put((0, 64, 0), "minecraft:bamboo");
        let mut expect = e.rng.clone();
        for _ in 0..50 {
            e.random_tick(&mut w, 0, &TickCtx::default(),
                          0, (0, 64, 0), &mut Vec::new());
        }
        assert_eq!(w.name((0, 65, 0)), "minecraft:air");
        assert_eq!(e.rng.next_u64(), expect.next_u64());
    }

    #[test]
    fn bh_bamboo_stage1_top_no_draw_multisegment() {
        // Regression: the stage-1 check precedes the 1/3
        // roll, so a stage-1 top draws nothing -- unlike
        // a stage-0 top, whose roll is drawn before the
        // empty/light/height gates (pinned above). The
        // single-segment open case is pinned above; this
        // pins a multi-segment stalk, open and blocked
        // above, ticked repeatedly: no draw, no growth,
        // and no crown demotion of the segments below.
        for blocked in [false, true] {
            let mut w = TestWorld::new();
            let mut e = BlockTickEngine::new(7);
            w.put((0, 63, 0), "minecraft:dirt");
            w.blocks.insert((0, (0, 64, 0)),
                            seg("thin", "no_leaves", 0));
            w.blocks.insert((0, (0, 65, 0)),
                            seg("thick", "small_leaves", 0));
            w.blocks.insert((0, (0, 66, 0)),
                            seg("thick", "large_leaves", 1));
            if blocked {
                w.put((0, 67, 0), "minecraft:stone");
            }
            let mut expect = e.rng.clone();
            for tick in 0..50 {
                e.random_tick(&mut w, 0,
                              &TickCtx::default(), 0,
                              (0, 66, 0), &mut Vec::new());
                // Per tick, not just in aggregate: a
                // stage-1 top draws NOTHING (no below(3),
                // no stage float) on every single tick.
                assert_eq!(e.rng.clone().next_u64(),
                           expect.clone().next_u64(),
                           "stage-1 top drew on tick {tick} \
                            (blocked={blocked})");
            }
            assert_eq!(w.name((0, 67, 0)),
                       if blocked { "minecraft:stone" }
                       else { "minecraft:air" });
            let top = w.block(0, (0, 66, 0));
            assert_eq!(top.name, "minecraft:bamboo");
            assert_eq!(top.int("age_bit", -1), 1);
            assert_eq!(top.string("bamboo_leaf_size"),
                       Some("large_leaves"));
            assert_eq!(w.block(0, (0, 65, 0))
                           .string("bamboo_leaf_size"),
                       Some("small_leaves"));
            assert_eq!(e.rng.next_u64(),
                       expect.next_u64());
        }
    }

    #[test]
    fn bh_bamboo_16_height_roll_consumed_no_growth() {
        // Height exactly 16, stage-0 top, open and lit
        // above (TestWorld light 15): the 1/3 roll is
        // drawn before the height gate, so every tick
        // consumes exactly one `below(3)` -- never the
        // stage float -- yet nothing grows and the
        // crown below is not demoted. Distinct from
        // height 15 (grows stage 1, pinned above) and
        // from a stage-1 top (draws nothing).
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 63, 0), "minecraft:dirt");
        for y in 64..=79 {
            w.blocks.insert((0, (0, y, 0)),
                            seg("thin", "no_leaves", 0));
        }
        w.blocks.insert((0, (0, 77, 0)),
                        seg("thick", "small_leaves", 0));
        w.blocks.insert((0, (0, 78, 0)),
                        seg("thick", "large_leaves", 0));
        w.blocks.insert((0, (0, 79, 0)),
                        seg("thick", "large_leaves", 0));
        let mut expect = e.rng.clone();
        for tick in 0..50 {
            expect.below(3);
            e.random_tick(&mut w, 0, &TickCtx::default(),
                          0, (0, 79, 0), &mut Vec::new());
            // Per tick, not just in aggregate (where a
            // skipped draw could mask a double draw):
            // a 16-segment stage-0 top consumes EXACTLY
            // one below(3) on every tick -- the roll
            // precedes the height gate, and no stage
            // float follows it at the cap.
            assert_eq!(e.rng.clone().next_u64(),
                       expect.clone().next_u64(),
                       "16-segment top draw count on \
                        tick {tick}");
        }
        assert_eq!(w.name((0, 80, 0)), "minecraft:air");
        assert_eq!(w.blocks.len(), 17);
        let top = w.block(0, (0, 79, 0));
        assert_eq!(top.int("age_bit", -1), 0);
        assert_eq!(top.string("bamboo_leaf_size"),
                   Some("large_leaves"));
        assert_eq!(w.block(0, (0, 78, 0))
                       .string("bamboo_leaf_size"),
                   Some("large_leaves"));
        assert_eq!(w.block(0, (0, 77, 0))
                       .string("bamboo_leaf_size"),
                   Some("small_leaves"));
        // No segment was rewritten/defaulted at the
        // height cap: every segment keeps its own
        // thickness and stage, not just the crown.
        for y in 64..=79 {
            let v = w.block(0, (0, y, 0));
            assert_eq!(v.string(
                "bamboo_stalk_thickness"),
                Some(if y >= 77 { "thick" }
                     else { "thin" }), "y {y}");
            assert_eq!(v.int("age_bit", -1), 0, "y {y}");
        }
        assert_eq!(e.rng.next_u64(), expect.next_u64());
    }

    #[test]
    fn bh_bamboo_crown_demotion_preserves_thickness_stage() {
        // Regression (caller conversion): a successful
        // stalk random tick demotes the crown through
        // `bamboo_segment_of` -> live48 ->
        // `bamboo_cell_view`, rewriting only leaf size.
        // Each demoted segment keeps its OWN thickness
        // and stage (distinct per segment here, so a
        // defaulted/swapped/top-copied state fails), and
        // the top segment is never rewritten.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 63, 0), "minecraft:dirt");
        // Below-that: thick/stage 1, small -> no leaves.
        w.blocks.insert((0, (0, 64, 0)),
                        seg("thick", "small_leaves", 1));
        // Below-top: thin/stage 1, large -> small.
        w.blocks.insert((0, (0, 65, 0)),
                        seg("thin", "large_leaves", 1));
        // Top: thin/stage 0, large, untouched.
        w.blocks.insert((0, (0, 66, 0)),
                        seg("thin", "large_leaves", 0));
        // Tick until the 1/3 roll passes; failed rolls
        // write nothing (above is empty, light 15).
        // One-draw pin: at height 3 (< 11) every tick,
        // failed or the growth tick itself, consumes
        // EXACTLY one `below(3)` -- no stage float --
        // so the crown demotion below is that single
        // draw's outcome, and a failed roll must not
        // demote the crown early.
        let mut expect = e.rng.clone();
        for tick in 0..64 {
            expect.below(3);
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 66, 0), &mut Vec::new());
            assert_eq!(e.rng.clone().next_u64(),
                       expect.clone().next_u64(),
                       "bamboo tick {tick} draw count");
            if w.name((0, 67, 0)) == "minecraft:bamboo" {
                break;
            }
            assert_eq!(w.block(0, (0, 65, 0))
                           .string("bamboo_leaf_size"),
                       Some("large_leaves"),
                       "failed roll demoted below-top");
            assert_eq!(w.block(0, (0, 64, 0))
                           .string("bamboo_leaf_size"),
                       Some("small_leaves"),
                       "failed roll demoted below-that");
        }
        let check = |y: i32, thickness: &str,
                     leaf: &str, age: i64| {
            let v = w.block(0, (0, y, 0));
            assert_eq!(v.name, "minecraft:bamboo", "y {y}");
            assert_eq!(v.string("bamboo_stalk_thickness"),
                       Some(thickness), "y {y}");
            assert_eq!(v.string("bamboo_leaf_size"),
                       Some(leaf), "y {y}");
            assert_eq!(v.int("age_bit", -1), age, "y {y}");
        };
        check(64, "thick", "no_leaves", 1);
        check(65, "thin", "small_leaves", 1);
        check(66, "thin", "large_leaves", 0);
        // Grown segment: large (leafy below-top), thick
        // (3-tall stalk under a thin top), stage 0.
        check(67, "thick", "large_leaves", 0);
    }

    #[test]
    fn bh_bamboo_contiguous_lazy_rng_crown_no_dup() {
        // Contiguous stalk only: the sapling below the
        // bottom segment is not a segment, and the
        // separated stalk below it is not counted, so
        // height is 2 -- the grown segment is thin
        // (no below-two segment) with large leaves
        // (leafy below-top) and the crown is NOT
        // demoted. Counting the sapling/separated
        // cells would make it thick and demote y64.
        // Lazy RNG below height 11: exactly one
        // below(3) per tick, never the stage float.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 60, 0), "minecraft:dirt");
        w.blocks.insert((0, (0, 61, 0)),
                        seg("thick", "large_leaves", 0));
        w.blocks.insert((0, (0, 62, 0)),
                        seg("thick", "large_leaves", 0));
        w.put((0, 63, 0), "minecraft:bamboo_sapling");
        w.blocks.insert((0, (0, 64, 0)),
                        seg("thin", "large_leaves", 1));
        w.blocks.insert((0, (0, 65, 0)),
                        seg("thin", "large_leaves", 0));
        let mut expect = e.rng.clone();
        for tick in 0..64 {
            expect.below(3);
            e.random_tick(&mut w, 0, &TickCtx::default(),
                          0, (0, 65, 0), &mut Vec::new());
            assert_eq!(e.rng.clone().next_u64(),
                       expect.clone().next_u64(),
                       "contiguous tick {tick} draws");
            if w.name((0, 66, 0)) == "minecraft:bamboo" {
                break;
            }
            assert_eq!(w.block(0, (0, 64, 0))
                           .string("bamboo_leaf_size"),
                       Some("large_leaves"),
                       "failed roll demoted crown");
        }
        let grown = w.block(0, (0, 66, 0));
        assert_eq!(grown.name, "minecraft:bamboo");
        assert_eq!(grown.string(
            "bamboo_stalk_thickness"), Some("thin"));
        assert_eq!(grown.string("bamboo_leaf_size"),
                   Some("large_leaves"));
        assert_eq!(grown.int("age_bit", -1), 0);
        assert_eq!(w.block(0, (0, 64, 0))
                       .string("bamboo_leaf_size"),
                   Some("large_leaves"));
        assert_eq!(w.name((0, 63, 0)),
                   "minecraft:bamboo_sapling");
        for y in [61, 62] {
            let v = w.block(0, (0, y, 0));
            assert_eq!(v.string(
                "bamboo_stalk_thickness"),
                Some("thick"), "separated y {y}");
            assert_eq!(v.string("bamboo_leaf_size"),
                       Some("large_leaves"),
                       "separated y {y}");
        }
        // An unparsable bamboo cell separated by a
        // gap does not fail-close the contiguous
        // stalk above it (fail-closed is scoped to
        // contiguous cells at/below the ticked one):
        // the single segment grows thin/small.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 60, 0), "minecraft:dirt");
        w.put((0, 61, 0), "minecraft:bamboo");
        w.blocks.insert((0, (0, 63, 0)),
                        seg("thin", "small_leaves", 0));
        let mut expect = e.rng.clone();
        for tick in 0..64 {
            expect.below(3);
            e.random_tick(&mut w, 0, &TickCtx::default(),
                          0, (0, 63, 0), &mut Vec::new());
            assert_eq!(e.rng.clone().next_u64(),
                       expect.clone().next_u64(),
                       "gap tick {tick} draws");
            if w.name((0, 64, 0)) == "minecraft:bamboo" {
                break;
            }
        }
        let grown = w.block(0, (0, 64, 0));
        assert_eq!(grown.name, "minecraft:bamboo");
        assert_eq!(grown.string(
            "bamboo_stalk_thickness"), Some("thin"));
        assert_eq!(grown.string("bamboo_leaf_size"),
                   Some("small_leaves"));
        assert_eq!(grown.int("age_bit", -1), 0);
        assert_eq!(w.block(0, (0, 61, 0))
                       .int("age_bit", -1), -1);
        // Lazy stage float at height 11: a failed
        // 1/3 roll draws nothing more and demotes
        // nothing; only the passing roll draws
        // next_float, and the grown stage follows
        // that exact float (>= 0.25 stage 0, else
        // stage 1). Crown demotes on growth only.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 63, 0), "minecraft:dirt");
        for y in 64..=74 {
            w.blocks.insert((0, (0, y, 0)),
                            seg("thin", "no_leaves", 0));
        }
        w.blocks.insert((0, (0, 72, 0)),
                        seg("thin", "small_leaves", 0));
        w.blocks.insert((0, (0, 73, 0)),
                        seg("thin", "large_leaves", 0));
        w.blocks.insert((0, (0, 74, 0)),
                        seg("thin", "large_leaves", 0));
        let mut expect = e.rng.clone();
        let mut stage_roll = None;
        for tick in 0..64 {
            let roll = expect.clone().below(3);
            expect.below(3);
            if roll == 0 {
                stage_roll = Some(
                    expect.velors().next_float());
            }
            e.random_tick(&mut w, 0, &TickCtx::default(),
                          0, (0, 74, 0), &mut Vec::new());
            assert_eq!(e.rng.clone().next_u64(),
                       expect.clone().next_u64(),
                       "height-11 tick {tick} draws");
            if w.name((0, 75, 0)) == "minecraft:bamboo" {
                break;
            }
            assert!(stage_roll.is_none(),
                    "stage float on failed roll");
            assert_eq!(w.block(0, (0, 73, 0))
                           .string("bamboo_leaf_size"),
                       Some("large_leaves"));
            assert_eq!(w.block(0, (0, 72, 0))
                           .string("bamboo_leaf_size"),
                       Some("small_leaves"));
        }
        let stage_roll = stage_roll
            .expect("height-11 stalk never grew");
        let grown = w.block(0, (0, 75, 0));
        assert_eq!(grown.string(
            "bamboo_stalk_thickness"), Some("thick"));
        assert_eq!(grown.string("bamboo_leaf_size"),
                   Some("large_leaves"));
        assert_eq!(grown.int("age_bit", -1),
                   if stage_roll >= 0.25 { 0 } else { 1 });
        assert_eq!(w.block(0, (0, 73, 0))
                       .string("bamboo_leaf_size"),
                   Some("small_leaves"));
        assert_eq!(w.block(0, (0, 72, 0))
                       .string("bamboo_leaf_size"),
                   Some("no_leaves"));
        assert_eq!(w.block(0, (0, 74, 0))
                       .string("bamboo_leaf_size"),
                   Some("large_leaves"));
        // Duplicate deleted: the generic column_grow
        // tail is not a second bamboo owner. Called
        // directly with bamboo (open, lit above) it
        // writes nothing, emits nothing and draws
        // no RNG, however often it is called; stalk
        // growth is bamboo_random_tick/live48 only.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        w.put((0, 63, 0), "minecraft:dirt");
        w.blocks.insert((0, (0, 64, 0)),
                        seg("thin", "large_leaves", 0));
        let view = w.block(0, (0, 64, 0));
        let mut fx = Vec::new();
        let mut expect = e.rng.clone();
        for _ in 0..50 {
            e.column_grow(&mut w, 0, (0, 64, 0),
                          &view, &mut fx);
        }
        assert_eq!(w.name((0, 65, 0)), "minecraft:air");
        assert!(fx.is_empty());
        assert_eq!(e.rng.next_u64(), expect.next_u64());
        let top = w.block(0, (0, 64, 0));
        assert_eq!(top.string("bamboo_leaf_size"),
                   Some("large_leaves"));
        assert_eq!(top.int("age_bit", -1), 0);
    }
}

// BH column-plant can_survive tests: cactus,
// sugar-cane and kelp/seagrass arms must agree
// exhaustively with their single owners in live48
// `block_column` (`cactus_survives`,
// `sugar_cane_shore_soil_survives`, `kelp_survives`)
// -- explicit lists, not just owner equivalence, so a
// soil/support dropped from an owner also fails here.
// Unknown below names fail closed for all three.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_column_plant_can_survive {
    use super::*;
    use super::tests::TestWorld;

    fn survives(w: &TestWorld, pos: Pos) -> bool {
        can_survive(w, 0, pos, &w.block(0, pos))
    }

    #[test]
    fn bh_cactus_can_survive_exhaustive() {
        use crate::live48::block_column::cactus_survives;
        for below in ["sand", "red_sand", "cactus"] {
            let mut w = TestWorld::new();
            w.put((0, 63, 0), &format!("minecraft:{below}"));
            w.put((0, 64, 0), "minecraft:cactus");
            assert!(survives(&w, (0, 64, 0)),
                    "cactus on {below}");
            assert!(cactus_survives(below, false));
            // Solid side neighbour at own y pops it,
            // every velorstal direction.
            for d in DIRS4 {
                let mut w = TestWorld::new();
                w.put((0, 63, 0),
                      &format!("minecraft:{below}"));
                w.put((0, 64, 0), "minecraft:cactus");
                w.put(add((0, 64, 0), d), "minecraft:stone");
                assert!(!survives(&w, (0, 64, 0)),
                        "cactus on {below} side {d:?}");
            }
            assert!(!cactus_survives(below, true));
            // Non-solid side neighbour (own kind) is fine.
            let mut w = TestWorld::new();
            w.put((0, 63, 0), &format!("minecraft:{below}"));
            w.put((0, 64, 0), "minecraft:cactus");
            w.put((1, 64, 0), "minecraft:cactus");
            assert!(survives(&w, (0, 64, 0)),
                    "cactus on {below} beside cactus");
        }
        for below in ["air", "dirt", "grass_block", "gravel",
                      "clay", "stone", "water", "sandstone",
                      "suspicious_sand", "mud", "moss_block",
                      "podzol", "coarse_dirt",
                      "pale_moss_block", "dirt_path",
                      "not_a_real_block"] {
            let mut w = TestWorld::new();
            w.put((0, 63, 0), &format!("minecraft:{below}"));
            w.put((0, 64, 0), "minecraft:cactus");
            assert!(!survives(&w, (0, 64, 0)),
                    "cactus on {below} must pop");
            assert!(!cactus_survives(below, false),
                    "owner {below}");
        }
        // Adjacency identical to the owner contract:
        // `is_solid_name` over the 4 velorstal
        // neighbours at own y only. Non-solid sides
        // (incl. registry-solid cactus/carpet/candle)
        // never pop it; solid sides do; diagonal and
        // y+-1 stone do not count.
        for side in ["cactus", "dead_bush", "torch",
                     "lava", "water", "white_carpet",
                     "candle", "hanging_sign"] {
            let mut w = TestWorld::new();
            w.put((0, 63, 0), "minecraft:sand");
            w.put((0, 64, 0), "minecraft:cactus");
            w.put((1, 64, 0),
                  &format!("minecraft:{side}"));
            assert!(survives(&w, (0, 64, 0)),
                    "cactus beside {side}");
            assert!(!is_solid_name(side), "{side}");
        }
        for side in ["stone", "oak_leaves",
                     "oak_fence", "glass_pane"] {
            let mut w = TestWorld::new();
            w.put((0, 63, 0), "minecraft:sand");
            w.put((0, 64, 0), "minecraft:cactus");
            w.put((1, 64, 0),
                  &format!("minecraft:{side}"));
            assert!(!survives(&w, (0, 64, 0)),
                    "cactus beside solid {side}");
            assert!(is_solid_name(side), "{side}");
        }
        for at in [(1, 64, 1), (1, 65, 0), (1, 63, 0),
                   (0, 65, 0)] {
            let mut w = TestWorld::new();
            w.put((0, 63, 0), "minecraft:sand");
            w.put((0, 64, 0), "minecraft:cactus");
            w.put(at, "minecraft:stone");
            assert!(survives(&w, (0, 64, 0)),
                    "cactus stone at {at:?} not side");
        }
        // Production `is_solid` override (registry
        // solidity) must not change adjacency: an
        // always-solid override still lets cactus
        // stand beside cactus/carpet, and stone
        // still pops it via `is_solid_name`.
        struct AlwaysSolid(TestWorld);
        impl BlockWorld for AlwaysSolid {
            fn block(&self, dim: i32, pos: Pos)
                -> BlockView { self.0.block(dim, pos) }
            fn set_block(&mut self, dim: i32, pos: Pos,
                         view: &BlockView) {
                self.0.set_block(dim, pos, view)
            }
            fn is_solid(&self, _dim: i32, _pos: Pos)
                -> bool { true }
        }
        for (side, ok) in [("cactus", true),
                           ("white_carpet", true),
                           ("candle", true),
                           ("stone", false)] {
            let mut inner = TestWorld::new();
            inner.put((0, 63, 0), "minecraft:sand");
            inner.put((0, 64, 0), "minecraft:cactus");
            inner.put((1, 64, 0),
                      &format!("minecraft:{side}"));
            let w = AlwaysSolid(inner);
            assert_eq!(
                can_survive(&w, 0, (0, 64, 0),
                            &w.block(0, (0, 64, 0))),
                ok, "override cactus beside {side}");
        }
    }

    #[test]
    fn bh_sugar_cane_can_survive_exhaustive() {
        use crate::live48::block_column::
            sugar_cane_shore_soil_survives;
        // Owner widened to the eight vanilla soils
        // (incl. podzol/coarse_dirt/moss_block): wet
        // cane on each survives, dry cane pops.
        const SOILS: &[&str] = &["grass_block", "dirt",
            "podzol", "coarse_dirt", "sand", "red_sand",
            "mud", "moss_block"];
        // Widened near-arm soils must not leak in:
        // mycelium/rooted_dirt/pale_moss_block/
        // muddy_mangrove_roots/dirt_with_roots all pop
        // wet (owner rejects each; cf. widened-rows
        // pin below), as do clay/farmland/dirt_path.
        const POPS: &[&str] = &["clay", "farmland",
            "mycelium", "rooted_dirt", "dirt_path",
            "pale_moss_block", "muddy_mangrove_roots",
            "dirt_with_roots", "gravel", "stone",
            "air", "suspicious_sand",
            "suspicious_gravel", "not_a_real_block"];
        for plant in ["sugar_cane", "reeds"] {
            for soil in SOILS {
                // Wet shore: water beside the GROUND.
                let mut w = TestWorld::new();
                w.put((0, 63, 0),
                      &format!("minecraft:{soil}"));
                w.put((1, 63, 0), "minecraft:water");
                w.put((0, 64, 0),
                      &format!("minecraft:{plant}"));
                assert!(survives(&w, (0, 64, 0)),
                        "{plant} on wet {soil}");
                assert!(sugar_cane_shore_soil_survives(soil));
                // Dry shore pops.
                let mut w = TestWorld::new();
                w.put((0, 63, 0),
                      &format!("minecraft:{soil}"));
                w.put((0, 64, 0),
                      &format!("minecraft:{plant}"));
                assert!(!survives(&w, (0, 64, 0)),
                        "{plant} on dry {soil}");
                // Water beside the cane, not the
                // ground, does not count.
                w.put((1, 64, 0), "minecraft:water");
                assert!(!survives(&w, (0, 64, 0)),
                        "{plant} water at cane y {soil}");
            }
            for below in POPS {
                let mut w = TestWorld::new();
                w.put((0, 63, 0),
                      &format!("minecraft:{below}"));
                w.put((1, 63, 0), "minecraft:water");
                w.put((0, 64, 0),
                      &format!("minecraft:{plant}"));
                assert!(!survives(&w, (0, 64, 0)),
                        "{plant} on wet {below} must pop");
                assert!(!sugar_cane_shore_soil_survives(
                    below), "owner {below}");
            }
            // Stacked cane survives dry, either name
            // below, either name above.
            for below in ["sugar_cane", "reeds"] {
                let mut w = TestWorld::new();
                w.put((0, 63, 0),
                      &format!("minecraft:{below}"));
                w.put((0, 64, 0),
                      &format!("minecraft:{plant}"));
                assert!(survives(&w, (0, 64, 0)),
                        "{plant} on {below}");
            }
        }
        // Adjacent fluid kinds at ground y: flowing
        // water and frosted ice count, plain ice and
        // lava do not.
        for (adj, ok) in [("water", true),
                          ("flowing_water", true),
                          ("frosted_ice", true),
                          ("ice", false), ("lava", false)] {
            let mut w = TestWorld::new();
            w.put((0, 63, 0), "minecraft:dirt");
            w.put((1, 63, 0), &format!("minecraft:{adj}"));
            w.put((0, 64, 0), "minecraft:reeds");
            assert_eq!(survives(&w, (0, 64, 0)), ok,
                       "cane adj {adj}");
        }
    }

    #[test]
    fn bh_kelp_can_survive_exhaustive() {
        // Non-solid supports + every solid below (the
        // deleted sand/gravel/dirt/magma names are the
        // solid subset, pinned first).
        const SURVIVES_ON: &[&str] = &["water",
            "flowing_water", "kelp", "kelp_plant",
            "sand", "gravel",
            "dirt", "magma", "stone", "grass_block",
            "clay", "sandstone", "oak_log"];
        const POPS_ON: &[&str] = &["air", "cave_air",
            "void_air", "lava", "flowing_lava", "fire",
            "soul_fire", "torch", "sugar_cane",
            "reeds", "seagrass", "tall_seagrass",
            "bubble_column"];
        for plant in ["kelp", "seagrass", "tall_seagrass"] {
            for below in SURVIVES_ON {
                let mut w = TestWorld::new();
                w.put((0, 63, 0),
                      &format!("minecraft:{below}"));
                w.put((0, 64, 0),
                      &format!("minecraft:{plant}"));
                assert!(survives(&w, (0, 64, 0)),
                        "{plant} on {below}");
            }
            for below in POPS_ON {
                let mut w = TestWorld::new();
                w.put((0, 63, 0),
                      &format!("minecraft:{below}"));
                w.put((0, 64, 0),
                      &format!("minecraft:{plant}"));
                assert!(!survives(&w, (0, 64, 0)),
                        "{plant} on {below} must pop");
            }
        }
        // Unknown below name is unresolved in the
        // registry, so solidity is `None` and the
        // owner fails closed: every plant in the arm
        // pops on it (was fail-open survive via the
        // `is_solid_name` solid default).
        for plant in ["kelp", "seagrass",
                      "tall_seagrass"] {
            let mut w = TestWorld::new();
            w.put((0, 63, 0),
                  "minecraft:not_a_real_block");
            w.put((0, 64, 0),
                  &format!("minecraft:{plant}"));
            assert!(!survives(&w, (0, 64, 0)),
                    "{plant} on unknown must pop");
        }
        assert!(!crate::live48::block_column::
            kelp_survives(
                Some("minecraft:not_a_real_block"),
                None));
    }

    #[test]
    fn bh_kelp_sugar_owner_equivalence_exhaustive() {
        use crate::live48::block_column::{
            kelp_survives,
            sugar_cane_shore_soil_survives};
        // Owner equivalence, exhaustively over the
        // below-name categories pinned explicitly by
        // the two tests above (kelp named supports,
        // kelp known non-supports, resolved-solid
        // supports, sugar soils, non-soils, stacked
        // cane, unknown) crossed with every neighbour
        // configuration either arm may read.
        // `can_survive` must be exactly the owner
        // formula -- no local list, side neighbour or
        // extra neighbour may leak in. Explicit
        // `air` below is the absent-below default.
        const BELOW: &[&str] = &[
            "water", "flowing_water", "kelp",
            "kelp_plant",
            "air", "cave_air", "void_air", "lava",
            "flowing_lava", "fire", "soul_fire",
            "torch", "seagrass", "tall_seagrass",
            "sugar_cane", "reeds", "bubble_column",
            "sand", "red_sand", "gravel", "dirt",
            "magma", "stone", "grass_block", "clay",
            "sandstone", "oak_log", "podzol",
            "coarse_dirt", "mud", "moss_block",
            "farmland", "mycelium", "rooted_dirt",
            "dirt_path", "pale_moss_block",
            "suspicious_sand", "suspicious_gravel",
            "cactus", "bamboo", "not_a_real_block",
        ];
        // Kelp arm: exactly `kelp_survives` on the
        // full below name + registry solidity
        // (`None` when unresolved), whatever sits
        // beside the plant.
        for plant in ["kelp", "seagrass",
                      "tall_seagrass"] {
            for &below in BELOW {
                let full = format!("minecraft:{below}");
                let solid = crate::registry::registry()
                    .block(&full).map(|def| def.solid);
                let expect =
                    kelp_survives(Some(&full), solid);
                for side in [None, Some("stone"),
                             Some("water"),
                             Some("sugar_cane")] {
                    let mut w = TestWorld::new();
                    w.put((0, 63, 0), &full);
                    w.put((0, 64, 0),
                          &format!("minecraft:{plant}"));
                    if let Some(side) = side {
                        w.put((1, 64, 0),
                              &format!("minecraft:{side}"));
                    }
                    assert_eq!(survives(&w, (0, 64, 0)),
                               expect,
                               "{plant} on {below} side {side:?} owner");
                }
            }
        }
        // Sugar arm: exactly stacked cane, or owner
        // soil with water / flowing_water /
        // frosted_ice beside the GROUND in any of
        // DIRS4 -- dry, ice/lava, cane-y, diagonal
        // and above-plant neighbours never count.
        for plant in ["sugar_cane", "reeds"] {
            for &below in BELOW {
                let stacked = matches!(
                    below, "sugar_cane" | "reeds");
                let soil =
                    sugar_cane_shore_soil_survives(below);
                let mut cases: Vec<(Pos, &str, bool)> =
                    vec![((1, 63, 0), "air", false),
                         ((1, 64, 0), "water", false),
                         ((1, 63, 1), "water", false),
                         ((0, 65, 0), "water", false)];
                for d in DIRS4 {
                    for (adj, wet) in
                        [("water", true),
                         ("flowing_water", true),
                         ("frosted_ice", true),
                         ("ice", false),
                         ("lava", false)] {
                        cases.push((
                            add((0, 63, 0), d), adj, wet));
                    }
                }
                for (at, adj, wet) in cases {
                    let mut w = TestWorld::new();
                    w.put((0, 63, 0),
                          &format!("minecraft:{below}"));
                    w.put(at,
                          &format!("minecraft:{adj}"));
                    w.put((0, 64, 0),
                          &format!("minecraft:{plant}"));
                    assert_eq!(
                        survives(&w, (0, 64, 0)),
                        stacked || (soil && wet),
                        "{plant} on {below} adj {adj} at {at:?} owner");
                }
            }
        }
    }

    #[test]
    fn bh_widened_soils_no_leak_cactus_sugar_kelp() {
        use crate::live48::block_column::{
            cactus_survives, sugar_cane_shore_soil_survives};
        // Widened near-arm soils (berry/sapling/ground
        // dirt-tag set = bamboo canonical soils minus
        // sand/gravel rows, + dirt_with_roots alias)
        // must NOT leak into the column owners:
        // cactus stays sand/red_sand only, wet sugar
        // stays its eight soils, kelp stays solidity-
        // based (every widened soil is registry-solid
        // except Java-spelled rooted_dirt, unresolved
        // in the Bedrock registry, so kelp pops on it
        // -- no soil-name list rescues it).
        // (soil, berry+sapling, ground, cactus,
        //  wet sugar, kelp)
        const ROWS: &[(&str, bool, bool, bool, bool,
                       bool)] = &[
            ("grass_block", true, true, false, true, true),
            ("dirt", true, true, false, true, true),
            ("podzol", true, true, false, true, true),
            ("coarse_dirt", true, true, false, true, true),
            ("rooted_dirt", true, true, false, false, false),
            ("moss_block", true, true, false, true, true),
            ("mycelium", true, true, false, false, true),
            ("mud", true, true, false, true, true),
            ("pale_moss_block", true, true, false, false,
             true),
            ("muddy_mangrove_roots", true, true, false,
             false, true),
            ("sand", false, true, true, true, true),
            ("red_sand", false, true, true, true, true),
            ("suspicious_sand", false, false, false, false,
             true),
            ("gravel", false, false, false, false, true),
            ("suspicious_gravel", false, false, false,
             false, true),
            ("dirt_with_roots", true, true, false, false,
             true),
        ];
        for &(soil, near, ground, cactus, sugar, kelp)
            in ROWS {
            for (plant, ok) in [
                ("sweet_berry_bush", near),
                ("oak_sapling", near),
                ("dandelion", ground),
                ("cactus", cactus),
                ("sugar_cane", sugar),
                ("kelp", kelp),
            ] {
                let mut w = TestWorld::new();
                w.put((0, 63, 0),
                      &format!("minecraft:{soil}"));
                // Wet shore for sugar; harmless to the
                // other arms (not a cactus side at y64).
                w.put((1, 63, 0), "minecraft:water");
                w.put((0, 64, 0),
                      &format!("minecraft:{plant}"));
                assert_eq!(survives(&w, (0, 64, 0)), ok,
                           "{plant} on {soil}");
            }
            assert_eq!(cactus_survives(soil, false), cactus,
                       "cactus owner {soil}");
            assert_eq!(
                sugar_cane_shore_soil_survives(soil), sugar,
                "sugar owner {soil}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_fluid_wash_away {
    use super::*;
    use super::tests::TestWorld;

    #[test]
    fn bh_fluid_wash_away_named_plants() {
        // Named flowers/mushrooms/fungi wash away with
        // their registry drop, not silently (header audit).
        for short in ["allium", "azure_bluet", "blue_orchid",
                      "cornflower", "dandelion", "lilac",
                      "lily_of_the_valley", "oxeye_daisy",
                      "peony", "pink_petals", "poppy",
                      "rose_bush", "sunflower", "torchflower",
                      "wither_rose", "closed_eyeblossom",
                      "open_eyeblossom", "brown_mushroom",
                      "red_mushroom", "crimson_fungus",
                      "warped_fungus", "pitcher_plant",
                      "spore_blossom", "twisting_vines",
                      "weeping_vines"] {
            assert!(is_water_breakable(short), "{short}");
            assert_eq!(
                pop_drops(&BlockView::new(
                    &format!("minecraft:{short}"))),
                vec![(format!("minecraft:{short}"), 1)],
                "{short}");
        }
        // Cave vines: berries drop glow berries, plain
        // vines drop nothing -- never a `cave_vines` item.
        for short in ["cave_vines",
                      "cave_vines_body_with_berries",
                      "cave_vines_head_with_berries"] {
            assert!(is_water_breakable(short), "{short}");
        }
        assert_eq!(pop_drops(&BlockView::new(
                       "minecraft:cave_vines_head_with_berries")),
                   vec![("minecraft:glow_berries".to_string(), 1)]);
        assert!(pop_drops(&BlockView::new("minecraft:cave_vines"))
                    .is_empty());
        // Waterloggable non-solids fluid must not replace.
        for short in ["brain_coral", "dead_brain_coral",
                      "tube_coral", "dead_horn_coral",
                      "mangrove_propagule",
                      "small_dripleaf_block", "sculk_vein",
                      "resin_clump", "pale_hanging_moss",
                      "glow_lichen"] {
            assert!(is_waterloggable(short), "{short}");
            assert!(!is_water_breakable(short), "{short}");
        }
        assert!(!is_waterloggable("brain_coral_block"));
        // Live path: a water source beside a dandelion on
        // stone washes it away WITH its drop; beside a
        // coral plant it spreads around, coral untouched.
        for (plant, washed) in [("minecraft:dandelion", true),
                                ("minecraft:brain_coral", false)] {
            let mut w = TestWorld::new();
            let mut e = BlockTickEngine::new(7);
            for x in -3..=3 {
                for z in -3..=3 {
                    w.put((x, 63, z), "minecraft:stone");
                }
            }
            w.put((0, 64, 0), "minecraft:water");
            w.put((1, 64, 0), plant);
            e.on_block_changed(0, (0, 64, 0));
            let mut fx = Vec::new();
            for t in 1..=12 {
                fx.extend(e.tick(&mut w, t,
                                 &TickCtx::default(), &[]));
            }
            if washed {
                assert_eq!(w.name((1, 64, 0)),
                           "minecraft:flowing_water");
                assert!(fx.iter().any(|f| matches!(f,
                    Effect::Drop { item, .. }
                        if item == "minecraft:dandelion")),
                    "{fx:?}");
            } else {
                assert_eq!(w.name((1, 64, 0)), plant);
                assert!(!fx.iter().any(|f| matches!(f,
                    Effect::Drop { pos, .. }
                        if *pos == (1, 64, 0))), "{fx:?}");
            }
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_pop_drops_full_counts {
    use super::*;

    fn full(name: &str, roll: f64) -> Vec<(String, i32)> {
        pop_drops_full(&BlockView::new(name), roll).unwrap()
    }
    fn grown(name: &str, growth: i32, roll: f64)
        -> Vec<(String, i32)>
    {
        pop_drops_full(
            &BlockView::new(name).with_int("growth", growth.into()),
            roll).unwrap()
    }

    #[test]
    fn bh_pop_drops_full_plain_counts() {
        // Sea lantern plain: 2..=3 crystals (5 is the
        // Fortune cap in items.rs, never plain).
        for (roll, n) in [(0.0, 2), (0.49, 2), (0.5, 3),
                          (0.999, 3), (1.0, 3)] {
            assert_eq!(
                full("minecraft:sea_lantern", roll),
                vec![("minecraft:prismarine_crystals"
                      .to_string(), n)],
                "roll {roll}");
        }
        // Mature wheat/beetroot seeds: 0..=3, zero
        // included (the bridge caller filters count 0).
        for (roll, n) in [(0.0, 0), (0.24, 0), (0.25, 1),
                          (0.5, 2), (0.75, 3), (0.999, 3),
                          (1.0, 3)] {
            assert_eq!(
                grown("minecraft:wheat", 7, roll),
                vec![("minecraft:wheat".to_string(), 1),
                     ("minecraft:wheat_seeds".to_string(), n)],
                "wheat roll {roll}");
            assert_eq!(
                grown("minecraft:beetroots", 3, roll),
                vec![("minecraft:beetroot".to_string(), 1),
                     ("minecraft:beetroot_seeds".to_string(), n)],
                "beetroot roll {roll}");
        }
        // Immature crops still drop exactly one seed.
        assert_eq!(grown("minecraft:wheat", 6, 0.0),
                   vec![("minecraft:wheat_seeds".to_string(), 1)]);
        assert_eq!(grown("minecraft:beetroots", 2, 0.0),
                   vec![("minecraft:beetroot_seeds".to_string(), 1)]);
        // Inclusive roll 1.0 cannot exceed any plain
        // maximum in the uniform-count family.
        assert_eq!(full("minecraft:glowstone", 1.0),
                   vec![("minecraft:glowstone_dust".to_string(), 4)]);
        assert_eq!(full("minecraft:melon_block", 1.0),
                   vec![("minecraft:melon_slice".to_string(), 7)]);
        assert_eq!(grown("minecraft:carrots", 7, 1.0),
                   vec![("minecraft:carrot".to_string(), 4)]);
        assert_eq!(grown("minecraft:nether_wart", 3, 1.0),
                   vec![("minecraft:nether_wart".to_string(), 4)]);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_pop_drops_growth {
    use super::*;

    fn grown(name: &str, growth: i64) -> Vec<(String, i32)> {
        pop_drops(&BlockView::new(name)
            .with_int("growth", growth))
    }
    fn one(item: &str, n: i32) -> Vec<(String, i32)> {
        vec![(item.to_string(), n)]
    }

    #[test]
    fn bh_pop_drops_growth_deterministic() {
        // Unripe sweet-berry bush drops nothing (was: an
        // invented berry); ripe minimums 1 / 2.
        for g in [0, 1] {
            assert!(grown("minecraft:sweet_berry_bush", g)
                        .is_empty(), "berry growth {g}");
        }
        assert_eq!(grown("minecraft:sweet_berry_bush", 2),
                   one("minecraft:sweet_berries", 1));
        assert_eq!(grown("minecraft:sweet_berry_bush", 3),
                   one("minecraft:sweet_berries", 2));
        // Mature beetroot: guaranteed beetroot, not seeds;
        // immature: one seed. Both spellings.
        for name in ["minecraft:beetroots",
                     "minecraft:beetroot"] {
            assert_eq!(grown(name, 2),
                       one("minecraft:beetroot_seeds", 1),
                       "{name} immature");
            assert_eq!(grown(name, 3),
                       one("minecraft:beetroot", 1),
                       "{name} mature");
        }
        // Mature cocoa is exactly 3; nether wart minimum
        // 2; immature forms drop 1.
        assert_eq!(grown("minecraft:cocoa", 1),
                   one("minecraft:cocoa_beans", 1));
        assert_eq!(grown("minecraft:cocoa", 2),
                   one("minecraft:cocoa_beans", 3));
        assert_eq!(grown("minecraft:nether_wart", 2),
                   one("minecraft:nether_wart", 1));
        assert_eq!(grown("minecraft:nether_wart", 3),
                   one("minecraft:nether_wart", 2));
        // Snow layer: one snowball per layer (height
        // 0..=7), clamped like `pop_drops_full`.
        for (height, n) in [(0, 1), (3, 4), (7, 8),
                            (99, 8)] {
            assert_eq!(
                pop_drops(&BlockView::new(
                    "minecraft:snow_layer")
                    .with_int("height", height)),
                one("minecraft:snowball", n),
                "snow height {height}");
        }
        // Agreement with `pop_drops_full` at roll 0 (its
        // deterministic floor; zero-count chance rows
        // filtered, as the bridge caller does).
        for (name, g) in [("minecraft:sweet_berry_bush", 0),
                          ("minecraft:sweet_berry_bush", 2),
                          ("minecraft:sweet_berry_bush", 3),
                          ("minecraft:beetroots", 2),
                          ("minecraft:beetroots", 3),
                          ("minecraft:cocoa", 1),
                          ("minecraft:cocoa", 2),
                          ("minecraft:nether_wart", 2),
                          ("minecraft:nether_wart", 3)] {
            let view = BlockView::new(name)
                .with_int("growth", g);
            let full: Vec<(String, i32)> =
                pop_drops_full(&view, 0.0).unwrap()
                    .into_iter().filter(|(_, n)| *n > 0)
                    .collect();
            assert_eq!(pop_drops(&view), full,
                       "{name} growth {g} vs full");
        }
        // Plain cave vines carry no berries to harvest.
        assert_eq!(hand_harvest("minecraft:cave_vines",
                                0, 0.0), None);
        for name in ["minecraft:cave_vines_body_with_berries",
                     "minecraft:cave_vines_head_with_berries"] {
            assert_eq!(hand_harvest(name, 0, 0.0),
                       Some(("minecraft:glow_berries", 1, 0)),
                       "{name}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_pitcher_pop_drops {
    use super::*;

    #[test]
    fn bh_pitcher_pop_drops_mature_plant() {
        // Support-pop / fluid-wash path (`pop_drops`) must
        // agree with the plain-break table
        // (`pop_drops_full`): immature lower half drops
        // the pod, mature (growth 4) lower half drops the
        // pitcher plant, upper half drops nothing at any
        // growth. Was: always the pod, so a mature
        // pitcher popped by support removal gave a pod.
        for growth in 0..=5i64 {
            for upper in [0i64, 1] {
                let view = BlockView::new(
                    "minecraft:pitcher_crop")
                    .with_int("growth", growth)
                    .with_int("upper_block_bit", upper);
                let want: Vec<(String, i32)> = if upper == 1 {
                    Vec::new()
                } else if growth >= 4 {
                    vec![("minecraft:pitcher_plant"
                          .to_string(), 1)]
                } else {
                    vec![("minecraft:pitcher_pod"
                          .to_string(), 1)]
                };
                assert_eq!(pop_drops(&view), want,
                           "growth {growth} upper {upper}");
                assert_eq!(
                    pop_drops_full(&view, 0.5),
                    Some(want),
                    "full growth {growth} upper {upper}");
            }
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_changed_dedup_scan_prefilter {
    use super::*;
    use super::tests::TestWorld as W;
    use std::cell::Cell;

    fn redstone_notifies(fx: &[Effect]) -> Vec<Pos> {
        fx.iter().filter_map(|f| match f {
            Effect::RedstoneNotify { dim: 0, pos } => Some(*pos),
            _ => None,
        }).collect()
    }

    #[test]
    fn bh_changed_cell_notifies_once_per_tick() {
        // Regression: repeated `on_block_changed` for one
        // cell queued one `changed` entry per report, so
        // the native tick emitted duplicate
        // `RedstoneNotify`s (the Velors path already
        // deduped). One notify per cell per tick, first-
        // report order kept, and the cell re-queues on a
        // later tick.
        let mut w = W::new();
        let mut e = BlockTickEngine::new(3);
        for _ in 0..5 {
            e.on_block_changed(0, (1, 64, 1));
        }
        e.on_block_changed(0, (2, 64, 2));
        e.on_block_changed(0, (1, 64, 1));
        let fx = e.tick(&mut w, 10, &TickCtx::default(), &[]);
        assert_eq!(redstone_notifies(&fx),
                   vec![(1, 64, 1), (2, 64, 2)]);
        // Same cell changed again after the tick: not
        // swallowed by the dedup set.
        e.on_block_changed(0, (1, 64, 1));
        e.on_block_changed(0, (1, 64, 1));
        let fx = e.tick(&mut w, 11, &TickCtx::default(), &[]);
        assert_eq!(redstone_notifies(&fx), vec![(1, 64, 1)]);
    }

    /// Counts `block` reads at two watched positions.
    struct CountingWorld {
        inner: W,
        far: Pos,
        edge: Pos,
        far_reads: Cell<usize>,
        edge_reads: Cell<usize>,
    }
    impl BlockWorld for CountingWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            if dim == 0 && pos == self.far {
                self.far_reads.set(self.far_reads.get() + 1);
            }
            if dim == 0 && pos == self.edge {
                self.edge_reads.set(self.edge_reads.get() + 1);
            }
            self.inner.block(dim, pos)
        }
        fn set_block(&mut self, dim: i32, pos: Pos,
                     view: &BlockView) {
            self.inner.set_block(dim, pos, view)
        }
    }

    #[test]
    fn bh_vibration_scan_skips_far_listeners() {
        // Regression/speed: every emission block-read
        // every listener in the dimension. A listener
        // past the calibrated radius (16) must not be
        // read at all; one exactly at 16 still is (the
        // radius gate is inclusive), and the near sensor
        // still activates.
        let far = (1000, 64, 0);
        // Exactly 16 from the emission at (4, 64, 0).
        let edge = (20, 64, 0);
        let mut w = CountingWorld {
            inner: W::new(), far, edge,
            far_reads: Cell::new(0),
            edge_reads: Cell::new(0),
        };
        w.inner.blocks.insert((0, (0, 64, 0)),
            BlockView::new("minecraft:sculk_sensor"));
        w.inner.blocks.insert((0, edge),
            BlockView::new(
                "minecraft:calibrated_sculk_sensor"));
        w.inner.blocks.insert((0, far),
            BlockView::new("minecraft:sculk_sensor"));
        let mut e = BlockTickEngine::new(4);
        e.register_sculk_listener(0, (0, 64, 0));
        e.register_sculk_listener(0, edge);
        e.register_sculk_listener(0, far);
        // Flush the one-time backfill reads, then count
        // only the emission scan.
        e.tick(&mut w, 100, &TickCtx::default(), &[]);
        w.far_reads.set(0);
        w.edge_reads.set(0);
        e.queue_game_event(VibrationEmission::blamed(
            0, (4, 64, 0), "minecraft:block_place", 7), 101);
        let mut fx = Vec::new();
        for now in 101..=106 {
            fx.extend(e.tick(&mut w, now,
                             &TickCtx::default(), &[]));
        }
        assert_eq!(w.far_reads.get(), 0,
                   "far listener block-read during scan");
        assert!(w.edge_reads.get() >= 1,
                "listener at radius 16 must still be read");
        assert!(fx.iter().any(|f| matches!(f,
            Effect::SculkSensorActivated {
                pos: (0, 64, 0), .. })));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_catalyst_death_prefilter {
    use super::*;
    use super::tests::TestWorld as W;
    use std::cell::Cell;

    /// Counts `block` reads at one watched position.
    struct CountingWorld {
        inner: W,
        watched: Pos,
        reads: Cell<usize>,
    }
    impl BlockWorld for CountingWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            if dim == 0 && pos == self.watched {
                self.reads.set(self.reads.get() + 1);
            }
            self.inner.block(dim, pos)
        }
        fn set_block(&mut self, dim: i32, pos: Pos,
                     view: &BlockView) {
            self.inner.set_block(dim, pos, view)
        }
    }

    #[test]
    fn bh_catalyst_death_skips_far_catalysts() {
        // Regression/speed: every death block-read every
        // same-dimension catalyst for the stale check,
        // however far away. A catalyst past
        // CATALYST_RANGE (10) on an axis must not be read
        // at all; one exactly 10 away still absorbs (the
        // gate is inclusive and derives from the
        // constant, not Java's 8), and a stale in-range
        // entry still drops at the door.
        let far = (1000, 64, 0);
        let edge = (10, 64, 0);
        let mut w = CountingWorld {
            inner: W::new(), watched: far,
            reads: Cell::new(0),
        };
        w.inner.put(far, "minecraft:sculk_catalyst");
        w.inner.put(edge, "minecraft:sculk_catalyst");
        let mut e = BlockTickEngine::new(5);
        e.register_sculk_catalyst(0, far);
        e.register_sculk_catalyst(0, edge);
        // Death at the origin: edge is exactly at range.
        let got = e.catalyst_death_charge(
            &mut w, 0, (0, 64, 0), 5, 100);
        assert_eq!(got.map(|(pos, _)| pos), Some(edge),
                   "catalyst at range 10 must absorb");
        assert_eq!(w.reads.get(), 0,
                   "far catalyst block-read during death");
        assert_eq!(e.sculk_catalyst_count(), 2,
                   "far catalyst must not drop unread");
        // Stale in-range entry still drops: break the
        // edge catalyst and die beside it.
        w.inner.blocks.remove(&(0, edge));
        assert_eq!(e.catalyst_death_charge(
            &mut w, 0, (9, 64, 0), 5, 200), None);
        assert_eq!(e.sculk_catalyst_count(), 1);
        assert_eq!(w.reads.get(), 0,
                   "far catalyst block-read during death");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_density_scan_early_exit {
    use super::*;
    use super::tests::TestWorld as W;
    use std::cell::Cell;

    /// Counts every `block` read (each is an allocating
    /// owned `BlockView` clone on the live adapter).
    struct CountingWorld {
        inner: W,
        reads: Cell<usize>,
    }
    impl CountingWorld {
        fn new() -> Self {
            CountingWorld { inner: W::new(), reads: Cell::new(0) }
        }
    }
    impl BlockWorld for CountingWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            self.reads.set(self.reads.get() + 1);
            self.inner.block(dim, pos)
        }
        fn set_block(&mut self, dim: i32, pos: Pos,
                     view: &BlockView) {
            self.inner.set_block(dim, pos, view)
        }
    }

    #[test]
    fn bh_crop_speed_stops_once_halving_decided() {
        // Dry 3x3 farmland: 1.0 base + 1.0 centre
        // + 8 * 0.25 = 4.0, halved to 2.0 by a diagonal
        // or both-axes same crop. Reads: 9 farmland +
        // neighbours only until the verdict is decided
        // (was always 9 + 8).
        let e = BlockTickEngine::new(6);
        let pos = (0, 64, 0);
        let base = |w: &mut CountingWorld| {
            for dx in -1..=1 { for dz in -1..=1 {
                w.inner.put((dx, 63, dz),
                            "minecraft:farmland");
            } }
            w.inner.put(pos, "minecraft:wheat");
        };
        // Diagonal match is the first neighbour scanned.
        let mut w = CountingWorld::new();
        base(&mut w);
        w.inner.put((-1, 64, -1), "minecraft:wheat");
        assert_eq!(e.crop_speed(&w, 0, pos, "wheat"), 2.0);
        assert_eq!(w.reads.get(), 10,
                   "diagonal verdict must stop the scan");
        // Both axes: (-1,0) then (0,-1) in scan order,
        // the 4th neighbour read decides.
        let mut w = CountingWorld::new();
        base(&mut w);
        w.inner.put((-1, 64, 0), "minecraft:wheat");
        w.inner.put((0, 64, -1), "minecraft:wheat");
        assert_eq!(e.crop_speed(&w, 0, pos, "wheat"), 2.0);
        assert_eq!(w.reads.get(), 13,
                   "both-axes verdict must stop the scan");
        // One axis only: undecided, full scan, no halving.
        let mut w = CountingWorld::new();
        base(&mut w);
        w.inner.put((-1, 64, 0), "minecraft:wheat");
        w.inner.put((1, 64, 0), "minecraft:wheat");
        assert_eq!(e.crop_speed(&w, 0, pos, "wheat"), 4.0);
        assert_eq!(w.reads.get(), 17,
                   "undecided scan must read all neighbours");
    }

    #[test]
    fn bh_mushroom_density_stops_at_fifth_match() {
        // Regression/speed: the 9x3x9 density scan read
        // all 243 cells even when the cap verdict
        // (count <= 4) was already lost. In a solid
        // mushroom box a triggered sample now reads the
        // sampled cell + 5 density cells and spreads
        // nothing; an untriggered sample reads 1.
        let mut w = CountingWorld::new();
        for dx in -4..=4 { for dy in -1..=1 {
            for dz in -4..=4 {
                w.inner.put((dx, 64 + dy, dz),
                            "minecraft:red_mushroom");
            }
        } }
        let before = w.inner.blocks.len();
        let mut triggered = false;
        for seed in 0..2000u64 {
            w.reads.set(0);
            let mut e = BlockTickEngine::new(seed);
            let mut fx = Vec::new();
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut fx);
            assert!(w.reads.get() <= 6,
                    "seed {seed}: {} block reads in a \
                     capped density scan", w.reads.get());
            triggered |= w.reads.get() == 6;
        }
        assert!(triggered,
                "no seed triggered the 1/25 density scan");
        assert_eq!(w.inner.blocks.len(), before,
                   "capped patch must not spread");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_can_survive_lazy_solid {
    use super::*;
    use super::tests::TestWorld as W;
    use std::cell::Cell;

    /// Counts `block` reads and `is_solid` reads
    /// separately (the trait default derives the
    /// latter from the former; the override here
    /// counts the call, then answers from the inner
    /// world without inflating the block count).
    struct CountingWorld {
        inner: W,
        block_reads: Cell<usize>,
        solid_reads: Cell<usize>,
    }
    impl CountingWorld {
        fn new() -> Self {
            CountingWorld {
                inner: W::new(),
                block_reads: Cell::new(0),
                solid_reads: Cell::new(0),
            }
        }
        fn reset(&self) {
            self.block_reads.set(0);
            self.solid_reads.set(0);
        }
    }
    impl BlockWorld for CountingWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            self.block_reads.set(self.block_reads.get() + 1);
            self.inner.block(dim, pos)
        }
        fn set_block(&mut self, dim: i32, pos: Pos,
                     view: &BlockView) {
            self.inner.set_block(dim, pos, view)
        }
        fn is_solid(&self, dim: i32, pos: Pos) -> bool {
            self.solid_reads.set(self.solid_reads.get() + 1);
            is_solid_name(self.inner.block(dim, pos).short())
        }
    }

    #[test]
    fn bh_can_survive_lazy_solid_and_cocoa_single_read() {
        // Regression/speed: `can_survive` eagerly ran
        // up to six `is_solid` reads for every block,
        // including fall-through and name-only arms,
        // and cocoa block-read each neighbour twice.
        let pos = (0, 64, 0);
        let mut w = CountingWorld::new();
        // Fall-through block: no solidity consulted.
        assert!(can_survive(&w, 0, pos,
                            &BlockView::new("minecraft:stone")));
        assert_eq!(w.solid_reads.get(), 0,
                   "stone must not pay solidity reads");
        // Name-only arm: wheat on farmland.
        w.inner.put((0, 63, 0), "minecraft:farmland");
        w.reset();
        assert!(can_survive(&w, 0, pos,
                            &BlockView::new("minecraft:wheat")));
        assert_eq!(w.solid_reads.get(), 0,
                   "crop arm must not pay solidity reads");
        // Torch on solid ground: below decides, the
        // side/above reads never run.
        w.inner.put((0, 63, 0), "minecraft:stone");
        w.reset();
        assert!(can_survive(&w, 0, pos,
                            &BlockView::new("minecraft:torch")));
        assert_eq!(w.solid_reads.get(), 1,
                   "solid below must short-circuit sides");
        // Ladder on solid ground: any_solid stops at
        // the first read; floating ladder reads all
        // six and still pops.
        w.reset();
        assert!(can_survive(&w, 0, pos,
                            &BlockView::new("minecraft:ladder")));
        assert_eq!(w.solid_reads.get(), 1);
        w.inner.blocks.remove(&(0, (0, 63, 0)));
        w.reset();
        assert!(!can_survive(&w, 0, pos,
                             &BlockView::new("minecraft:ladder")));
        assert_eq!(w.solid_reads.get(), 6,
                   "floating ladder checks below+sides+above");
        // Cocoa: jungle_wood to the east (first
        // DIRS4 neighbour) is read once, not twice;
        // total block reads = below + that neighbour.
        w.inner.put((1, 64, 0), "minecraft:jungle_wood");
        w.reset();
        assert!(can_survive(&w, 0, pos,
                            &BlockView::new("minecraft:cocoa")));
        assert_eq!(w.block_reads.get(), 2,
                   "cocoa neighbour must be read once");
        assert_eq!(w.solid_reads.get(), 0);
        // Cocoa with no jungle neighbour: each of the
        // four neighbours read exactly once.
        w.inner.blocks.remove(&(0, (1, 64, 0)));
        w.reset();
        assert!(!can_survive(&w, 0, pos,
                             &BlockView::new("minecraft:cocoa")));
        assert_eq!(w.block_reads.get(), 5,
                   "below + four neighbours, once each");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_fluid_hole_below_single_solid_read {
    use super::*;
    use super::tests::TestWorld as W;
    use std::cell::Cell;

    /// Counts `is_solid` reads of one watched cell only;
    /// other cells answer through the inner world.
    struct CountingWorld {
        inner: W,
        watch: Pos,
        solid_reads: Cell<usize>,
    }
    impl BlockWorld for CountingWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            self.inner.block(dim, pos)
        }
        fn set_block(&mut self, dim: i32, pos: Pos,
                     view: &BlockView) {
            self.inner.set_block(dim, pos, view)
        }
        fn is_solid(&self, dim: i32, pos: Pos) -> bool {
            if pos == self.watch {
                self.solid_reads
                    .set(self.solid_reads.get() + 1);
            }
            is_solid_name(self.inner.block(dim, pos).short())
        }
    }

    #[test]
    fn bh_fluid_tick_reads_below_solidity_once() {
        // Regression/speed: `fluid_tick` asked
        // `can_flow_into(below)` to decide the downward
        // flow, then asked it again for `hole_below`
        // even though reaching that line proves the
        // first answer was false (the true branch always
        // returns, nothing wrote in between). Every
        // sideways-spreading fluid tick over solid
        // ground paid the name checks plus a second
        // `is_solid` read of the cell below.
        let pos = (0, 64, 0);
        let below = (0, 63, 0);
        // Source over stone: spreads sideways, one
        // solidity read of the cell below.
        let mut w = CountingWorld {
            inner: W::new(),
            watch: below,
            solid_reads: Cell::new(0),
        };
        w.inner.put(pos, "minecraft:water");
        w.inner.put(below, "minecraft:stone");
        let mut e = BlockTickEngine::new(7);
        let mut fx = Vec::new();
        e.fluid_tick(&mut w, 0, 0, pos, &mut fx);
        assert_eq!(w.solid_reads.get(), 1,
                   "below solidity must be read once");
        assert_eq!(w.inner.name((1, 64, 0)),
                   "minecraft:flowing_water",
                   "source must still spread sideways");
        // Non-source (fed by the source to its east,
        // level unchanged) over stone: not a hole, so
        // it also spreads sideways with one read.
        let mut w = CountingWorld {
            inner: W::new(),
            watch: below,
            solid_reads: Cell::new(0),
        };
        w.inner.blocks.insert((0, pos),
            BlockView::new("minecraft:flowing_water")
                .with_int("liquid_depth", 1));
        w.inner.put((1, 64, 0), "minecraft:water");
        w.inner.put(below, "minecraft:stone");
        w.inner.put((1, 63, 0), "minecraft:stone");
        let mut e = BlockTickEngine::new(7);
        let mut fx = Vec::new();
        e.fluid_tick(&mut w, 0, 0, pos, &mut fx);
        assert_eq!(w.solid_reads.get(), 1,
                   "below solidity must be read once");
        assert_eq!(w.inner.name((-1, 64, 0)),
                   "minecraft:flowing_water",
                   "non-source over stone must spread");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_rail_above_solid_single_read {
    use super::*;
    use super::tests::TestWorld as W;
    use std::cell::Cell;

    /// Counts `is_solid` reads of one watched cell only;
    /// other cells answer through the inner world.
    struct CountingWorld {
        inner: W,
        watch: Pos,
        solid_reads: Cell<usize>,
    }
    impl CountingWorld {
        fn new(watch: Pos) -> Self {
            CountingWorld {
                inner: W::new(),
                watch,
                solid_reads: Cell::new(0),
            }
        }
    }
    impl BlockWorld for CountingWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            self.inner.block(dim, pos)
        }
        fn set_block(&mut self, dim: i32, pos: Pos,
                     view: &BlockView) {
            self.inner.set_block(dim, pos, view)
        }
        fn is_solid(&self, dim: i32, pos: Pos) -> bool {
            if pos == self.watch {
                self.solid_reads
                    .set(self.solid_reads.get() + 1);
            }
            is_solid_name(self.inner.block(dim, pos).short())
        }
    }

    #[test]
    fn bh_rail_update_reads_above_solidity_once() {
        // Regression/speed: `update_rail` re-read the
        // solidity of the single cell above the rail for
        // every raised neighbour candidate (up to four
        // `is_solid` reads of the same cell, each an
        // allocating `world.block` clone under the trait
        // default), although the loop writes nothing and
        // the answer cannot change between directions.
        // Now it is read lazily once; flat rails pay no
        // read, and the chosen direction is unchanged.
        let pos = (0, 64, 0);
        let above = (0, 65, 0);
        let raised_at = [(0, 65, -1), (0, 65, 1),
                         (-1, 65, 0), (1, 65, 0)];
        let rail = BlockView::new("minecraft:rail")
            .with_int("rail_direction", 0);
        // Four raised neighbours, air above: all four
        // connect, one solidity read (was four).
        let mut w = CountingWorld::new(above);
        w.inner.blocks.insert((0, pos), rail.clone());
        for p in raised_at {
            w.inner.put(p, "minecraft:rail");
        }
        let mut e = BlockTickEngine::new(8);
        e.update_rail(&mut w, 0, pos, &rail);
        assert_eq!(w.solid_reads.get(), 1,
                   "above solidity must be read once");
        assert_eq!(
            w.inner.block(0, pos).int("rail_direction", -1),
            rail_direction("rail", [true; 4], [true; 4], 0)
                as i64,
            "all-raised direction must be unchanged");
        // Four raised neighbours, solid above: none
        // connect, still one solidity read (was four).
        let mut w = CountingWorld::new(above);
        w.inner.blocks.insert((0, pos), rail.clone());
        w.inner.put(above, "minecraft:stone");
        for p in raised_at {
            w.inner.put(p, "minecraft:rail");
        }
        let mut e = BlockTickEngine::new(8);
        e.update_rail(&mut w, 0, pos, &rail);
        assert_eq!(w.solid_reads.get(), 1,
                   "above solidity must be read once");
        assert_eq!(
            w.inner.block(0, pos).int("rail_direction", -1),
            rail_direction("rail", [false; 4], [false; 4], 0)
                as i64,
            "blocked-raised direction must be unchanged");
        // Flat neighbours only: no raised candidate, so
        // the lazy read never runs.
        let mut w = CountingWorld::new(above);
        w.inner.blocks.insert((0, pos), rail.clone());
        for p in [(0, 64, -1), (0, 64, 1),
                  (-1, 64, 0), (1, 64, 0)] {
            w.inner.put(p, "minecraft:rail");
        }
        let mut e = BlockTickEngine::new(8);
        e.update_rail(&mut w, 0, pos, &rail);
        assert_eq!(w.solid_reads.get(), 0,
                   "flat rail must not pay a solidity read");
        assert_eq!(
            w.inner.block(0, pos).int("rail_direction", -1),
            rail_direction("rail", [true; 4], [false; 4], 0)
                as i64,
            "flat direction must be unchanged");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_bubble_column_floor_single_read {
    use super::*;
    use super::tests::TestWorld as W;
    use std::cell::RefCell;

    /// Counts `block` reads per cell; writes and answers
    /// go through the inner world.
    struct CountingWorld {
        inner: W,
        reads: RefCell<HashMap<Pos, usize>>,
    }
    impl CountingWorld {
        fn new() -> Self {
            CountingWorld {
                inner: W::new(),
                reads: RefCell::new(HashMap::new()),
            }
        }
        fn reads_at(&self, pos: Pos) -> usize {
            self.reads.borrow().get(&pos).copied()
                .unwrap_or(0)
        }
    }
    impl BlockWorld for CountingWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            *self.reads.borrow_mut().entry(pos).or_insert(0)
                += 1;
            self.inner.block(dim, pos)
        }
        fn set_block(&mut self, dim: i32, pos: Pos,
                     view: &BlockView) {
            self.inner.set_block(dim, pos, view)
        }
    }

    #[test]
    fn bh_bubble_column_reads_floor_and_base_once() {
        // Regression/speed: `update_bubble_column`
        // descended to the column base reading every
        // cell below it, then re-read the base cell to
        // prove it was water/bubble and re-read the
        // floor cell under it for the drag -- two
        // allocating `world.block` clones of cells the
        // descent had just read, on every neighbour
        // update of water/bubble/magma/soul_sand.
        let mut e = BlockTickEngine::new(9);
        // Two-high water over magma, called at the top:
        // floor read once (was twice), base read by the
        // descent + the upward pass only (was three
        // times, with the extra base check).
        let mut w = CountingWorld::new();
        w.inner.put((0, 63, 0), "minecraft:magma");
        w.inner.put((0, 64, 0), "minecraft:water");
        w.inner.put((0, 65, 0), "minecraft:water");
        e.update_bubble_column(&mut w, 0, (0, 65, 0));
        assert_eq!(w.reads_at((0, 63, 0)), 1,
                   "floor must be read once");
        assert_eq!(w.reads_at((0, 64, 0)), 2,
                   "base: descent + upward, no re-check");
        for y in [64, 65] {
            assert_eq!(w.inner.name((0, y, 0)),
                       "minecraft:bubble_column");
            assert!(w.inner.block(0, (0, y, 0))
                        .boolean("drag_down", false),
                    "magma drags down at y={y}");
        }
        // Single water over soul sand, called at the
        // water: the descent never moves, so the base
        // check still runs, but the floor is read once.
        let mut w = CountingWorld::new();
        w.inner.put((0, 63, 0), "minecraft:soul_sand");
        w.inner.put((0, 64, 0), "minecraft:water");
        e.update_bubble_column(&mut w, 0, (0, 64, 0));
        assert_eq!(w.reads_at((0, 63, 0)), 1,
                   "floor must be read once");
        assert_eq!(w.inner.name((0, 64, 0)),
                   "minecraft:bubble_column");
        assert!(!w.inner.block(0, (0, 64, 0))
                     .boolean("drag_down", true),
                "soul sand pushes up");
        // Called at the magma itself: initial view +
        // descent floor read, no third drag re-read.
        let mut w = CountingWorld::new();
        w.inner.put((0, 63, 0), "minecraft:magma");
        w.inner.put((0, 64, 0), "minecraft:water");
        e.update_bubble_column(&mut w, 0, (0, 63, 0));
        assert_eq!(w.reads_at((0, 63, 0)), 2,
                   "magma cell: view + floor, no drag re-read");
        assert_eq!(w.inner.name((0, 64, 0)),
                   "minecraft:bubble_column");
        // Bubble column whose base block is gone still
        // reverts to water, floor read once.
        let mut w = CountingWorld::new();
        w.inner.put((0, 63, 0), "minecraft:stone");
        w.inner.blocks.insert((0, (0, 64, 0)),
            BlockView::new("minecraft:bubble_column")
                .with_int("drag_down", 1));
        e.update_bubble_column(&mut w, 0, (0, 64, 0));
        assert_eq!(w.reads_at((0, 63, 0)), 1,
                   "floor must be read once");
        assert_eq!(w.inner.name((0, 64, 0)),
                   "minecraft:water");
        // Magma with air above: no column, nothing
        // written (the unmoved-descent base check is
        // what returns here).
        let mut w = CountingWorld::new();
        w.inner.put((0, 63, 0), "minecraft:magma");
        e.update_bubble_column(&mut w, 0, (0, 63, 0));
        assert_eq!(w.inner.name((0, 64, 0)),
                   "minecraft:air");
        // Descent cap: 257 water cells over magma,
        // called at the top. The descent stops 256
        // cells down without meeting the floor, so the
        // drag still reads below the capped base (once)
        // and only the capped 256-cell upward pass
        // converts; the top cell stays water.
        let mut w = CountingWorld::new();
        w.inner.put((0, 106, 0), "minecraft:magma");
        for y in 107..=363 {
            w.inner.put((0, y, 0), "minecraft:water");
        }
        e.update_bubble_column(&mut w, 0, (0, 363, 0));
        assert_eq!(w.reads_at((0, 106, 0)), 1,
                   "capped descent reads the floor once");
        assert_eq!(w.reads_at((0, 107, 0)), 2,
                   "capped base: descent + upward");
        assert_eq!(w.inner.name((0, 107, 0)),
                   "minecraft:bubble_column");
        assert_eq!(w.inner.name((0, 363, 0)),
                   "minecraft:water",
                   "above the upward cap: untouched");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_fire_neighbour_single_read {
    use super::*;
    use super::tests::TestWorld as W;
    use std::cell::RefCell;

    /// Counts `block` reads per cell; `is_solid` answers
    /// from the inner world without inflating the count
    /// (the production override is registry solidity,
    /// not a `block` clone either).
    struct CountingWorld {
        inner: W,
        reads: RefCell<HashMap<Pos, usize>>,
    }
    impl CountingWorld {
        fn new() -> Self {
            CountingWorld {
                inner: W::new(),
                reads: RefCell::new(HashMap::new()),
            }
        }
        fn reads_at(&self, pos: Pos) -> usize {
            self.reads.borrow().get(&pos).copied()
                .unwrap_or(0)
        }
        /// Fire at the origin boxed in stone over the
        /// whole spread volume, so the spread pass reads
        /// no neighbour cells and the counts isolate the
        /// valid-location + checkBurnOut passes.
        fn boxed_fire() -> Self {
            let mut w = CountingWorld::new();
            for dx in -1..=1 { for dz in -1..=1 {
                for dy in -1..=4 {
                    w.inner.put((dx, 64 + dy, dz),
                                "minecraft:stone");
                }
            } }
            w.inner.put((0, 64, 0), "minecraft:fire");
            w
        }
    }
    impl BlockWorld for CountingWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            *self.reads.borrow_mut().entry(pos).or_insert(0)
                += 1;
            self.inner.block(dim, pos)
        }
        fn set_block(&mut self, dim: i32, pos: Pos,
                     view: &BlockView) {
            self.inner.set_block(dim, pos, view)
        }
        fn is_solid(&self, dim: i32, pos: Pos) -> bool {
            is_solid_name(self.inner.block(dim, pos).short())
        }
    }

    const NEIGHBOURS: [Pos; 6] = [(1, 64, 0), (-1, 64, 0),
        (0, 63, 0), (0, 65, 0), (0, 64, -1), (0, 64, 1)];

    #[test]
    fn bh_fire_tick_reads_each_neighbour_once() {
        // Regression/speed: `fire_tick` block-read the
        // cell below for infiniburn, re-read neighbours
        // in the valid-location scan, then re-read all
        // six in checkBurnOut -- the below cell up to
        // three times, a flammable neighbour twice,
        // each an allocating owned `BlockView` clone on
        // every fire tick. Now one lazy cache serves
        // all three passes; outcomes and RNG draws are
        // unchanged.
        let pos = (0, 64, 0);
        // Flammable east neighbour: the valid scan
        // short-circuits on it, checkBurnOut fills the
        // rest; every neighbour read exactly once
        // (east and below were read twice/thrice).
        let mut w = CountingWorld::boxed_fire();
        w.inner.put((1, 64, 0), "minecraft:oak_planks");
        let mut e = BlockTickEngine::new(10);
        let mut fx = Vec::new();
        e.fire_tick(&mut w, 0, &TickCtx::default(), 0, pos,
                    &mut fx);
        for n in NEIGHBOURS {
            assert_eq!(w.reads_at(n), 1,
                       "neighbour {n:?} read once");
        }
        assert_eq!(w.inner.name(pos), "minecraft:fire",
                   "valid fire must stay");
        // Infiniburn floor: the valid scan is skipped,
        // checkBurnOut reuses the seeded below view.
        let mut w = CountingWorld::boxed_fire();
        w.inner.put((0, 63, 0), "minecraft:netherrack");
        let mut e = BlockTickEngine::new(11);
        let mut fx = Vec::new();
        e.fire_tick(&mut w, 0, &TickCtx::default(), 0, pos,
                    &mut fx);
        for n in NEIGHBOURS {
            assert_eq!(w.reads_at(n), 1,
                       "neighbour {n:?} read once");
        }
        assert_eq!(w.inner.name(pos), "minecraft:fire",
                   "infiniburn fire must stay");
        // No flammable neighbour, sturdy floor, young
        // fire: the valid scan reads all six once and
        // the fire survives to the next tick.
        let mut w = CountingWorld::boxed_fire();
        let mut e = BlockTickEngine::new(12);
        let mut fx = Vec::new();
        e.fire_tick(&mut w, 0, &TickCtx::default(), 0, pos,
                    &mut fx);
        for n in NEIGHBOURS {
            assert_eq!(w.reads_at(n), 1,
                       "neighbour {n:?} read once");
        }
        assert_eq!(w.inner.name(pos), "minecraft:fire",
                   "young fire on stone must stay");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_vine_density_early_exit {
    use super::*;
    use super::tests::TestWorld as W;
    use std::cell::Cell;

    /// Counts every `block` read (each is an allocating
    /// owned `BlockView` clone on the live adapter);
    /// `is_solid` answers from the inner world without
    /// inflating the count.
    struct CountingWorld {
        inner: W,
        reads: Cell<usize>,
    }
    impl CountingWorld {
        fn new() -> Self {
            CountingWorld { inner: W::new(), reads: Cell::new(0) }
        }
    }
    impl BlockWorld for CountingWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            self.reads.set(self.reads.get() + 1);
            self.inner.block(dim, pos)
        }
        fn set_block(&mut self, dim: i32, pos: Pos,
                     view: &BlockView) {
            self.inner.set_block(dim, pos, view)
        }
        fn is_solid(&self, dim: i32, pos: Pos) -> bool {
            is_solid_name(self.inner.block(dim, pos).short())
        }
    }

    #[test]
    fn bh_vine_density_stops_at_fifth_vine() {
        // Regression/speed: the 9x3x9 density scan read
        // all 243 cells even when the cap verdict
        // (count < 5) was already lost. In a solid vine
        // box a triggered sample now reads the sampled
        // cell + 5 density cells and spreads nothing; an
        // untriggered sample reads 1. Just under the cap
        // (4 vines) the full scan still runs and the
        // vine still spreads.
        let pos = (0, 64, 0);
        let mut w = CountingWorld::new();
        for dx in -4..=4 { for dy in -1..=1 {
            for dz in -4..=4 {
                w.inner.put((dx, 64 + dy, dz),
                            "minecraft:vine");
            }
        } }
        let before = w.inner.blocks.len();
        let mut triggered = false;
        for seed in 0..2000u64 {
            w.reads.set(0);
            let mut e = BlockTickEngine::new(seed);
            let mut fx = Vec::new();
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          pos, &mut fx);
            assert!(w.reads.get() <= 6,
                    "seed {seed}: {} block reads in a \
                     capped density scan", w.reads.get());
            triggered |= w.reads.get() == 6;
        }
        assert!(triggered,
                "no seed triggered the 1/4 density scan");
        assert_eq!(w.inner.blocks.len(), before,
                   "capped patch must not spread");
        // Four vines (centre + three far corner cells):
        // under the cap, so some seed spreads. That
        // sample pays the entry read + all 243 scan
        // reads + the target-cell read, proving the
        // early exit did not fire below the cap.
        let mut spread_reads = None;
        for seed in 0..2000u64 {
            let mut w = CountingWorld::new();
            w.inner.put(pos, "minecraft:vine");
            for p in [(-4, 63, -4), (-4, 63, -3),
                      (-4, 63, -2)] {
                w.inner.put(p, "minecraft:vine");
            }
            // Stone supports every sideways target.
            for p in [(2, 64, 0), (-2, 64, 0), (0, 64, -2),
                      (0, 64, 2), (1, 64, 1), (1, 64, -1),
                      (-1, 64, 1), (-1, 64, -1)] {
                w.inner.put(p, "minecraft:stone");
            }
            let vines_before = w.inner.blocks.values()
                .filter(|v| v.short() == "vine").count();
            let mut e = BlockTickEngine::new(seed);
            let mut fx = Vec::new();
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          pos, &mut fx);
            let vines_after = w.inner.blocks.values()
                .filter(|v| v.short() == "vine").count();
            if vines_after > vines_before {
                spread_reads = Some(w.reads.get());
                break;
            }
        }
        assert_eq!(spread_reads, Some(245),
                   "under-cap vine must full-scan and spread");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_vibration_occlusion_early_exit {
    use super::*;
    use super::tests::TestWorld as W;
    use std::cell::Cell;

    /// Counts every `block` read (each is an allocating
    /// owned `BlockView` clone on the live adapter).
    struct CountingWorld {
        inner: W,
        reads: Cell<usize>,
    }
    impl BlockWorld for CountingWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            self.reads.set(self.reads.get() + 1);
            self.inner.block(dim, pos)
        }
        fn set_block(&mut self, dim: i32, pos: Pos,
                     view: &BlockView) {
            self.inner.set_block(dim, pos, view)
        }
    }

    #[test]
    fn bh_vibration_occlusion_stops_at_first_wool() {
        // Regression/speed: the occlusion line-sample
        // block-read and name-cloned every sampled cell
        // before asking `vibration_occluded`, so wool
        // beside the source still paid the full scan.
        // Now the first occluding cell decides; verdicts
        // (including endpoint wool never occluding) are
        // unchanged. Line (0,64,0)->(16,64,0) samples the
        // 15 interior cells x=1..=15 in order.
        let from = (0, 64, 0);
        let to = (16, 64, 0);
        let case = |wool_x: Option<i32>| {
            let mut w = CountingWorld {
                inner: W::new(),
                reads: Cell::new(0),
            };
            if let Some(x) = wool_x {
                w.inner.put((x, 64, 0),
                            "minecraft:white_wool");
            }
            let occluded = BlockTickEngine::vibration_occluded(
                &w, 0, from, to);
            (occluded, w.reads.get())
        };
        assert_eq!(case(Some(1)), (true, 1),
                   "wool at first sample must stop the scan");
        assert_eq!(case(Some(8)), (true, 8),
                   "wool mid-line stops at its own cell");
        assert_eq!(case(Some(15)), (true, 15),
                   "wool at last sample still occludes");
        assert_eq!(case(None), (false, 15),
                   "clear line scans every sample");
        assert_eq!(case(Some(0)), (false, 15),
                   "source-endpoint wool never occludes");
        assert_eq!(case(Some(16)), (false, 15),
                   "listener-endpoint wool never occludes");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_kelp_above_single_read {
    use super::*;
    use super::tests::TestWorld as W;
    use std::cell::Cell;

    /// Counts every `block` read (each is an allocating
    /// owned `BlockView` clone on the live adapter).
    struct CountingWorld {
        inner: W,
        reads: Cell<usize>,
    }
    impl BlockWorld for CountingWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            self.reads.set(self.reads.get() + 1);
            self.inner.block(dim, pos)
        }
        fn set_block(&mut self, dim: i32, pos: Pos,
                     view: &BlockView) {
            self.inner.set_block(dim, pos, view)
        }
    }

    fn kelp_world(above: &str) -> CountingWorld {
        let mut w = CountingWorld {
            inner: W::new(),
            reads: Cell::new(0),
        };
        w.inner.put((0, 64, 0), "minecraft:kelp");
        w.inner.put((0, 65, 0), above);
        w
    }

    #[test]
    fn bh_kelp_reads_cell_above_once() {
        // Regression/speed: the kelp tail read the cell
        // above twice -- once for the not-the-top gate
        // and again as the water target after the height
        // walk, with no write to that cell in between.
        // Now one read serves both gates; verdicts, the
        // lazy RNG (no draw before the chance roll) and
        // the grown cell are unchanged. A lone kelp at
        // y=64 also pays exactly one height-walk read
        // (air at y=63), so a gated tick is 2 reads, not
        // the old 3; kelp above (not the top) is 1.
        let pos = (0, 64, 0);
        for (above, kelp_age, want_reads) in [
            ("minecraft:kelp", 0, 1),
            ("minecraft:stone", 0, 2),
            ("minecraft:water", 25, 2),
        ] {
            let mut w = kelp_world(above);
            let mut e = BlockTickEngine::new(7);
            let view = BlockView::new("minecraft:kelp")
                .with_int("kelp_age", kelp_age);
            let mut expect = e.rng.clone();
            let mut fx = Vec::new();
            e.column_grow(&mut w, 0, pos, &view, &mut fx);
            assert_eq!(w.reads.get(), want_reads,
                       "above={above} kelp_age={kelp_age}");
            assert_eq!(w.inner.name((0, 65, 0)), above,
                       "gated kelp must not write above");
            assert!(fx.is_empty());
            assert_eq!(e.rng.next_u64(), expect.next_u64(),
                       "gated kelp must not draw RNG");
        }
        // Growth still happens into water above, in the
        // same 2 reads, with kelp_age incremented.
        let mut grown = false;
        for seed in 0..200u64 {
            let mut w = kelp_world("minecraft:water");
            let mut e = BlockTickEngine::new(seed);
            let view = BlockView::new("minecraft:kelp")
                .with_int("kelp_age", 3);
            let mut fx = Vec::new();
            e.column_grow(&mut w, 0, pos, &view, &mut fx);
            assert_eq!(w.reads.get(), 2, "seed={seed}");
            let top = w.inner.block(0, (0, 65, 0));
            if top.short() == "kelp" {
                assert_eq!(top.int("kelp_age", -1), 4);
                assert_eq!(top.int("age", -1), 0);
                grown = true;
                break;
            }
            assert_eq!(top.short(), "water",
                       "failed roll leaves water, seed={seed}");
        }
        assert!(grown, "no seed in 0..200 grew kelp");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_column_grow_height_cap {
    use super::*;
    use super::tests::TestWorld as W;
    use std::cell::Cell;

    /// Counts every `block` read (each is an allocating
    /// owned `BlockView` clone on the live adapter).
    struct CountingWorld {
        inner: W,
        reads: Cell<usize>,
    }
    impl BlockWorld for CountingWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            self.reads.set(self.reads.get() + 1);
            self.inner.block(dim, pos)
        }
        fn set_block(&mut self, dim: i32, pos: Pos,
                     view: &BlockView) {
            self.inner.set_block(dim, pos, view)
        }
    }

    /// Column of `name` from y=40..=64, ticked at the top
    /// (0, 64, 0) with the given age; air above.
    fn tall_world(name: &str, age: i64) -> CountingWorld {
        let mut w = CountingWorld {
            inner: W::new(),
            reads: Cell::new(0),
        };
        for y in 40..64 {
            w.inner.put((0, y, 0), name);
        }
        w.inner.blocks.insert((0, (0, 64, 0)),
            BlockView::new(name).with_int("age", age));
        w
    }

    #[test]
    fn bh_column_grow_height_walk_capped_at_three() {
        // Regression/speed: cactus/sugar-cane/reeds walked
        // the whole contiguous column below on every
        // random tick, though only `height < 3` at age 15
        // is ever used. A 25-tall column paid 26 reads
        // (above + 24 matches + the terminating air) per
        // sampled segment. Now age < 15 reads only the
        // cell above, and age >= 15 stops at height 3.
        let pos = (0, 64, 0);
        // Age 14 on a tall column: increment, no walk.
        let mut w = tall_world("minecraft:sugar_cane", 14);
        let mut e = BlockTickEngine::new(7);
        let view = BlockView::new("minecraft:sugar_cane")
            .with_int("age", 14);
        let mut expect = e.rng.clone();
        let mut fx = Vec::new();
        e.column_grow(&mut w, 0, pos, &view, &mut fx);
        assert_eq!(w.reads.get(), 1,
                   "age<15 must not walk the column");
        assert_eq!(w.inner.block(0, pos).int("age", -1), 15);
        assert_eq!(w.inner.name((0, 65, 0)), "minecraft:air");
        assert!(fx.is_empty());
        assert_eq!(e.rng.next_u64(), expect.next_u64(),
                   "column growth must not draw RNG");
        // Age 15 on a tall column: capped walk, no growth,
        // age stays 15 (no write at all).
        let mut w = tall_world("minecraft:cactus", 15);
        let mut e = BlockTickEngine::new(7);
        let view = BlockView::new("minecraft:cactus")
            .with_int("age", 15);
        let mut fx = Vec::new();
        e.column_grow(&mut w, 0, pos, &view, &mut fx);
        assert_eq!(w.reads.get(), 3,
                   "age 15 walk stops at height 3");
        assert_eq!(w.inner.block(0, pos).int("age", -1), 15);
        assert_eq!(w.inner.name((0, 65, 0)), "minecraft:air");
        assert!(fx.is_empty());
        // Height 2 at age 15 still grows and resets age:
        // reads = above + match below + terminating air.
        let mut w = CountingWorld {
            inner: W::new(),
            reads: Cell::new(0),
        };
        w.inner.put((0, 63, 0), "minecraft:sugar_cane");
        w.inner.blocks.insert((0, pos),
            BlockView::new("minecraft:sugar_cane")
                .with_int("age", 15));
        let mut e = BlockTickEngine::new(7);
        let view = BlockView::new("minecraft:sugar_cane")
            .with_int("age", 15);
        let mut fx = Vec::new();
        e.column_grow(&mut w, 0, pos, &view, &mut fx);
        assert_eq!(w.reads.get(), 3);
        let grown = w.inner.block(0, (0, 65, 0));
        assert_eq!(grown.short(), "sugar_cane");
        assert_eq!(grown.int("age", -1), 0);
        assert_eq!(w.inner.block(0, pos).int("age", -1), 0);
        assert!(fx.is_empty());
        // Height 1 at age 15 (reeds alias, name preserved):
        // reads = above + terminating air below.
        let mut w = CountingWorld {
            inner: W::new(),
            reads: Cell::new(0),
        };
        w.inner.blocks.insert((0, pos),
            BlockView::new("minecraft:reeds")
                .with_int("age", 15));
        let mut e = BlockTickEngine::new(7);
        let view = BlockView::new("minecraft:reeds")
            .with_int("age", 15);
        let mut fx = Vec::new();
        e.column_grow(&mut w, 0, pos, &view, &mut fx);
        assert_eq!(w.reads.get(), 2);
        assert_eq!(w.inner.name((0, 65, 0)), "minecraft:reeds");
        assert_eq!(w.inner.block(0, pos).int("age", -1), 0);
        assert!(fx.is_empty());
        // Blocked above: the gate still runs first, so no
        // increment and no walk (exactly one read).
        let mut w = tall_world("minecraft:sugar_cane", 14);
        w.inner.put((0, 65, 0), "minecraft:stone");
        let mut e = BlockTickEngine::new(7);
        let view = BlockView::new("minecraft:sugar_cane")
            .with_int("age", 14);
        let mut fx = Vec::new();
        e.column_grow(&mut w, 0, pos, &view, &mut fx);
        assert_eq!(w.reads.get(), 1);
        assert_eq!(w.inner.block(0, pos).int("age", -1), 14);
        assert_eq!(w.inner.name((0, 65, 0)), "minecraft:stone");
        assert!(fx.is_empty());
    }
}
