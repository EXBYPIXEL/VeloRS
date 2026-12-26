//! velors Plugin API (Phase B, v0.5.0) — see docs/PLUGINS.md.
//!
//! One typed-by-convention API, two transports sharing identical JSON
//! payloads (docs/PLUGIN_API_DESIGN.md §5, with the WASM transport
//! replaced by the native one for this release — wasmtime is a lower
//! support tier on Android and would bloat the APK; the design doc's
//! §10 spike has not been run on a phone):
//!
//! * **subprocess JSON-RPC over stdio** — Python / PHP / Go (real
//!   interpreters/binaries, crash-isolated by the OS). Desktop only:
//!   the Android APK has no Python/PHP interpreter to spawn and
//!   Android restricts exec; such plugins are reported as failed to
//!   load there, the server keeps running.
//! * **native cdylib, versioned C ABI** (`libloading`) — the Rust
//!   (recommended) path, also usable from C. TRUSTED ONLY: a native
//!   plugin shares the server address space, a segfault/panic in it
//!   kills velors (`panic = "abort"`), and it cannot be unloaded —
//!   disable marks it inactive, reload needs a server restart.
//!
//! Core model (Bukkit/Paper/PocketMine/Endstone shape): manifest
//! `velors-plugin.toml`, load → enable → disable lifecycle with
//! dependency ordering, before (cancellable, mutable, priority
//! ordered, `ignore_cancelled`) / after (observe-only) events,
//! plugin commands in AvailableCommands, per-plugin tick/async
//! scheduler, permission nodes, services registry, per-plugin
//! config.toml + data/ folder + persisted KV store, tagged logger.
//!
//! Threading: everything here runs on the tick thread. Host calls
//! that mutate the world are *queued* as actions and applied by
//! `server.rs` after dispatch (the design's re-entrancy rule), so a
//! handler can never mutate the world mid-event. Reads
//! (`players.list`, `player.has_permission`, `config.get`, `kv.get`,
//! `server.info`, `world.get_block`, `player.health`, `player.xp`,
//! `world.get_time`, `world.get_weather`, `entity.get`, …) answer
//! from host callbacks registered by `server.rs`
//! ([`PluginManager::set_host_callbacks`]) when present, else from
//! the snapshot data the server refreshes before dispatch
//! ([`PluginManager::set_snapshot`] /
//! [`PluginManager::set_world_snapshot`]). A read with neither
//! source fails with a stable `not_available:` error — it never
//! invents an air block / full health / clear weather.
//!
//! Deadlines: every handler (subprocess *and* native) is timed
//! against the manifest deadline (default 250 ms, hard server cap
//! [`MAX_DEADLINE_MS`]); a whole before-event dispatch is capped at
//! [`EVENT_BUDGET_MS`] across all listeners. Subprocess handlers are
//! cut off at the deadline; native handlers cannot be killed safely
//! (trusted in-process code), so a watchdog thread logs the stuck
//! plugin/event while it runs and the overrun is struck (mutation
//! discarded) when it returns. 3 strikes auto-disable.
//!
//! Android/WASM: subprocess plugins cannot run on Android (no
//! interpreter, exec restricted) and native `.so` loading from app
//! storage is restricted, so both are guarded off there with a
//! clear log line (see [`platform_plugin_support`]). The `wasm`
//! runtime kind is recognised in manifests but has no transport
//! yet — it fails to load honestly instead of pretending. WASM is
//! the intended Android path (fuel/epoch deadlines, memory caps,
//! same host-call surface); feasibility notes are in
//! docs/PLUGINS.md.
//!
//! BH lane7 (Velors wiring): `velors-mod-vocab` (lib `mod_vocab`, dep alias `mod_api`)
//! is called directly — a Bedrock [`Manifest`] converts to its
//! `PackageInfo`, player/block records carry its `DimensionKey` /
//! `GlobalPos` / `BlockPos`, block/item ids validate through its
//! `Identifier` ([`normalize_item_id`]), and bossbar colour/overlay
//! names resolve through its `BossBarColor` / `BossBarOverlay`
//! vocabularies. Only the Bedrock-side mappings vocab cannot know
//! (numeric dimension ids, subprocess runtime) stay here; no
//! mirrored record types remain. `mod_api` is a vocabulary shim
//! (records + pure helpers, no mod host/dispatch), so these calls
//! share Velors's names/shapes — they do not load Velors mods.
//!
//! Event-catalog honesty (re-audited 2026-12-16 against every
//! `fire_plugin_before/after` + `fire_next_wave_before/after`
//! call site in `server.rs` plus the internal fires in this
//! file): 223 catalog events, 103 wired (57 before|after,
//! 9 before-only, 37 after-only — see [`WIRED_PHASES`]).
//! The 25 promotions are the server.rs wave-2 hooks verified
//! at their trigger sites (18 before|after, 7 after-only);
//! 5 snapshot-after events also gained a server before phase,
//! and 3 more (entity.lightning / entity.item_spawn /
//! entity.motion) are wired at their plugins.rs host-call
//! triggers only, natural paths named NOT fired per row.
//! `cancellable`/`mutable` describe the
//! catalog contract; they are only honoured today when the
//! before phase is wired, which `events.info`/`events.list`
//! expose as `cancellable_today` alongside `wired_phases`
//! (`events.counts` exposes the derived totals + phase
//! split + queued X names, plus unwired 120,
//! before/after-wired 66/94, cancellable 189 catalog /
//! 65 today / 124 not honoured, mutable 144 catalog
//! events (194 fields) / 59 before-wired (88 fields) /
//! 53 today (72 fields), with the 14 events / 16 fields
//! whose rewrite is named not-honoured despite a wired
//! before phase in [`MUTABLE_REWRITE_NOT_HONOURED`]
//! (per-event `mutable_today` /
//! `mutable_rewrite_not_honoured` in `events.info`), and
//! per-category catalog/wired/unwired with zero-wired
//! vehicle/hanging kept visible), and
//! each wired row's `wiring` text names what is NOT honoured yet
//! (pinned by unit test). Registering an unwired phase warns at
//! load instead of silently never firing.
//!
//! Next-wave readiness (docs/PLUGIN_WAVE_PLAN.md, 2026-12-16):
//! only the 5 X-class events remain queued in
//! [`NEXT_WAVE_HOOKS`] (wave 3, `cancellable_before=false`):
//! their decision points live in entities.rs/containers.rs
//! tick code, so a cancellable before phase needs a
//! gate/effect channel out of those files first — the
//! plugins.rs side is ready (see [`NEXT_WAVE_X_EVENTS`]).
//! Dispatch-ready is NOT wired: counts stay 101/223 until a
//! verified hook lands and its row moves into
//! [`WIRED_PHASES`] in that same merge. Promoted events keep
//! dispatching through `fire_next_wave_before/after` (the
//! name is historical; [`next_wave_dispatchable`] also
//! accepts wired phases, so server.rs call sites did not
//! need renaming in the promotion merge).
//! BH wave5 (2026-12-16, plugins.rs only): the 5 X
//! channels are now a machine-readable contract
//! ([`X_CHANNEL_CONTRACTS`], exposed in `events.info` as
//! `next_wave_hook.channel`) with payload validation
//! ([`x_channel_payload`]) and an explicit promotion rule
//! ([`x_promotable_phases`]): no row moves into
//! [`WIRED_PHASES`] and the 101/223 count does not move
//! until server.rs actually fires that phase at a verified
//! trigger site — dispatch-readiness in this file, or a
//! test dispatching an X event, changes nothing. Re-audit
//! this wave: none of the 5 names occur in server.rs,
//! entities.rs or containers.rs yet, so all five stay
//! unwired, `cancellable_today=false`. Host-call wave
//! (2026-12-16, this file only): `world.time_change`
//! promoted before|after at the `world.set_time` gate
//! (97 -> 98 wired) and `world.weather_change` /
//! `world.explosion` gained their before phase at the
//! `world.set_weather` / `world.create_explosion` gates
//! (after-only -> before|after, total unchanged by those
//! two); natural-cycle/TNT/daylight befores stay NOT
//! fired, named per row. The
//! BH core-wiring (2026-12-16, plugins.rs only):
//! `velors_core::json_nbt` is the plugin data boundary —
//! `data.json_to_nbt` / `data.snbt_to_json` host calls convert
//! through it (512-container bound, nested JSON null refused,
//! non-finite/unpaired-surrogate NBT refused, never replaced),
//! and an `nbt` field on queued item actions
//! (`player.give`, `inventory.set_item`, `world.drop_item`)
//! is validated/normalised through it before queueing, so bad
//! NBT is refused instead of silently dropped downstream.
//! Honest limit: server.rs item appliers do not apply the
//! queued `nbt` to the stack yet; the normalised value rides
//! the action for that lane. Conversion is lossy by design
//! (JSON has no tag widths: `true` -> byte 1 -> `1`).
//! Snapshot wave (2026-12-16, this file only):
//! `entity.swim_toggle` promoted after-only from the
//! snapshot `pose.swimming` edge (server.rs
//! `plugin_player_record` already feeds it; auth-flag
//! swim start/stop in handle_auth_input), exactly like
//! `entity.gliding_toggle` before it — wired 99 -> 100,
//! split 54/10/36. Before phase (cancel / swimming
//! rewrite) and mob swim edges stay NOT fired, named in
//! the catalog row; brief toggles between snapshot
//! refreshes coalesce. The
//! duplicate-after guard (plan §5) lives in
//! `PluginManager::guard_after`: one action, one after,
//! whichever of snapshot-diff / server funnel fires first;
//! `PluginManager::claim_server_after` is documented there
//! and deliberately NOT claimed by server.rs yet. Swap
//! wave (2026-12-16, this file only):
//! `player.swap_hand_items` promoted after-only from the
//! snapshot inventory hand diff (selected-slot stack and
//! offhand stack exchange exactly, both occupied; the
//! right-click shield/totem equip in server.rs and manual
//! inventory swaps both land there) — wired 100 -> 101,
//! split 54/10/37. Before phase (cancel / hand rewrites),
//! swaps with an empty hand, identical stacks and brief
//! double-swaps between refreshes stay NOT fired, named
//! in the catalog row. Dimension wave (2026-12-16, this
//! file only): `player.dimension_change` gained its after
//! phase from the snapshot `dimension` diff in
//! `set_snapshot` (server.rs `plugin_player_record` feeds
//! it, refreshed every 4 ticks while plugins run; the
//! before phase stays the server.rs change_dimension /
//! portal gate) — wired total stays 101, split
//! 54/10/37 -> 55/9/37. First sighting (join/restore in
//! another dimension), a missing/out-of-range dimension
//! on either side and brief double-hops between refreshes
//! fire nothing/coalesce, named in the catalog row; mob
//! dimension travel (`entity.level_change`) stays NOT
//! fired. Vitals wave (2026-12-16, this file only):
//! `player.exp_change` / `player.food_change` gained
//! their natural after from the snapshot `xp_total` /
//! `food`+`saturation` diff in `set_snapshot` (orb/
//! command XP gains and eating/survival food changes,
//! the gaps their catalog rows named; before phases stay
//! the host-call gates, so natural cancel/rewrite is
//! still NOT honoured) — wired total stays 101, split
//! 55/9/37. The duplicate-after guard now also records
//! host-call queued afters for snapshot-after events, so
//! a plugin `add_xp`/`set_food` delivers one after, not
//! the queued one plus its snapshot echo. Rejected this
//! wave (would never fire in production, verified
//! read-only): `world.chunk_unload` (materialised_chunks
//! is insert-only), `entity.transform` (convert_mob
//! spawns a new runtime id), `entity.level_change`
//! (mobs never change dimension in place). Host-call
//! hardening wave (2026-12-16, this file only): the legacy
//! queued writes that predated the validated set
//! (`player.give`/`send_message`/`send_title`/`kick`/
//! `teleport`/`set_gamemode`, `world.set_block`) now
//! validate player ref, text caps, count 1..2304,
//! gamemode 0..3, teleport/block position + dimension
//! ranges before queueing (`validate_legacy_write`), and
//! `broadcast`/`command.dispatch` cap the original
//! message/command (2000/512) not just the rewrite —
//! refused calls queue nothing and fire nothing, so the
//! wired total stays an honest 101/223.
//! Stateful host-call
//! hardening wave (2026-12-16, this file only): the
//! non-queued calls that mutate host state or spawn work
//! (`log`, `kv.*`, `permissions.grant`/`revoke`,
//! `scheduler.run_*`, `services.register`/`call`,
//! `events.fire_custom`) now bound text/JSON sizes and
//! per-plugin counts and refuse present-but-wrong-type
//! fields instead of silently defaulting them (a string
//! `delay_ticks` used to become 1, a missing `kv.set`
//! value overwrote the key with null, an unbounded
//! `kv.set` rewrote an ever-growing `kv.json` on every
//! call, each async task spawned a thread with no cap).
//! Refused calls mutate nothing and fire nothing, so the
//! wired total stays an honest 101/223.
//! Validated-write
//! hardening wave (2026-12-16, this file only): the
//! 072 validated queued writes now also refuse
//! present-but-wrong-type/unbounded fields instead of
//! queueing actions server.rs would silently drop,
//! truncate (`count as i32`) or land at a default
//! (entity.teleport with no position queued a teleport
//! to 0,0,0; a string effect duration became 600; an
//! unbounded actionbar/motd/name/team/sound queued
//! as-is; any junk field rode the queued action
//! unbounded). `validate_validated_write` bounds text,
//! counts, positions, dimension, volume/pitch and the
//! whole args object (64 KiB), and requires a real
//! player/entity ref; documented defaults and idioms
//! stay (absent drop/lightning/sound position, empty
//! set_item item / count<=0 clears the slot, empty
//! set_name clears the name, drop count still clamps
//! to 64 at the gate). Refused calls queue nothing and
//! fire nothing — the 5 X events still have no
//! production caller in this file's scope, so the
//! wired total stays an honest 101/223.
//! UI-state
//! hardening wave (2026-12-16, this file only): the two
//! remaining stateful UI surfaces are bounded like the
//! bossbar mirror — `player.send_form` caps pending
//! forms per plugin (they never expire until answered
//! or the plugin disables), button/element/option text
//! and the whole args object, and refuses present-but-
//! wrong-type type/title/content/buttons/elements/
//! form_id instead of silently defaulting them (a string
//! form_id used to auto-allocate a different id than the
//! plugin then waited on); `scoreboard.*` caps objectives
//! and scores per objective in the mirror, bounds entry
//! and display_name, keeps score inside the i32 the
//! server applier casts to, requires a real entry for
//! remove_score, and lets clear_display omit the
//! objective its applier never read (slot validated
//! instead). Refused calls mutate nothing, queue
//! nothing and fire nothing — wired stays 101/223.
//! Vitals/entity
//! hardening wave (2026-12-16, this file only): the last
//! queued writes outside the validated sets
//! (`entity.spawn`/`remove`/`damage`/`heal`,
//! `player.set_health`/`set_food`/`set_xp`/`add_xp`) now
//! refuse present-but-wrong-type/unbounded fields instead
//! of queueing actions server.rs silently dropped, landed
//! at a default or truncated: `{"player": null}` /
//! `{"id": "x"}` queued as no-ops, a float XP level/amount
//! passed the f64 gate then read as 0 by the i64 applier
//! (set_xp reset the player to level 0), a string
//! saturation was ignored while the raw value rode the
//! action, spawn dimension cast `as i32` unbounded and a
//! partial/wrong-type spawn position fell back per-axis
//! to world spawn. `validate_vitals_write` bounds the
//! whole args object (64 KiB), requires a real player/
//! entity ref, integer XP fields, finite in-range vitals
//! and spawn position/dimension, and bounded type/reason/
//! cause text. Two applier idioms the gate used to break
//! now work: `player.set_xp` with `total` only, and
//! negative `player.add_xp` amount/level (XP removal,
//! matching the applier and the exp_change rewrite
//! range). Absent spawn position still means world
//! spawn. Refused calls queue nothing and fire nothing —
//! wired stays an honest 101/223. Animation/sound
//! hardening wave (2026-12-16, this file only): the last
//! queued writes outside the validated sets
//! (`player`/`entity.play_animation`,
//! `world`/`player.stop_sound`) now refuse
//! present-but-wrong-type/unbounded fields instead of
//! queueing actions server.rs silently dropped:
//! `{"player": null}` / `{"id": "x"}` queued as no-ops
//! (presence-only ref checks), an entity record
//! `{"id": {"id": 7}}` queued but the applier reads only
//! a bare i64 id, entity `dimension` cast `as i32`
//! unbounded (wrong type landed in dimension 0), and an
//! unbounded `sound`/junk field rode the queued action.
//! `validate_animation_write` bounds the whole args
//! object (64 KiB), requires a real player ref / bare
//! entity runtime id, dimension 0..2 and bounded
//! animation/sound text; `known_animation` and the
//! player.animation gate stay as before. Refused calls
//! queue nothing and fire nothing — wired stays 101/223.
//! Gated-write
//! hardening wave (2026-12-16, this file only): the four
//! event-gated queued writes outside the validated sets
//! (`broadcast`, `command.dispatch`, `world.set_time`,
//! `world.set_weather`) now refuse present-but-wrong-type/
//! unbounded fields instead of cloning them into the
//! queued action and the before/after payloads:
//! `recipients` was arbitrary unbounded JSON fanned out
//! to every listener (its rewrite stays NOT honoured,
//! server.rs broadcast is global), a junk `player` on
//! `command.dispatch` queued and the applier fell through
//! to CONSOLE execution, an unbounded `weather` string
//! was echoed in the error, and a non-zero `dimension`
//! on set_time/set_weather queued but applied globally.
//! `validate_gated_write` bounds the whole args object
//! (64 KiB), message/command/weather text, recipient
//! refs and dimension (0 only, the honoured value); a
//! command.dispatch player who is not in a non-empty
//! snapshot/callback record refuses instead of running
//! as console (an empty snapshot cannot prove that, so
//! that case still queues — named limit). Refused calls
//! queue nothing and fire nothing — wired stays 101/223.
//! Permission-check
//! hardening wave (2026-12-16, this file only): the last
//! authorization host call outside the validated sets,
//! `player.has_permission`, trusted a caller-supplied
//! `op` flag (the SDKs pass `op` from the event record,
//! which an earlier before-handler can mutate, and any
//! caller could simply send `{"op": true}`), so it
//! answered true for every node regardless of the real
//! player; unbounded/wrong-type `player`/`node` also
//! fell through `s()` to empty strings. It now bounds
//! player (64) and node (128, grant charset), refuses
//! wrong-type refs, resolves id/record refs strictly
//! against one snapshot record (name and id must agree),
//! and derives `op` only from the authoritative
//! callback/snapshot record — a supplied `op` is
//! ignored, never trusted (SDK shape keeps working).
//! An offline name still answers from grants/defaults
//! with op=false. Refused calls mutate/queue/fire
//! nothing — wired stays an honest 101/223.
//! Player-identity
//! hardening wave (2026-12-16, this file only): the
//! caller-supplied player record elsewhere trusted its
//! identity/trust fields — `player_record` matched name
//! OR id (first snapshot row wins), so
//! `{"name":"Ghost","id":<online>}` passed the
//! `command.dispatch` online check while server.rs
//! resolves name-first, missed, and fell through to
//! CONSOLE execution; `{"name":"","id":<online>}` did
//! the same (empty name short-circuits the applier's
//! id fallback), and forged `op`/`console`/`uuid`
//! fields rode queued actions, dispatch `sender` and
//! broadcast `recipients` to listeners/appliers.
//! `player_record` now requires name and id, when both
//! present, to agree on ONE authoritative record
//! (callback records must agree too; wrong-type
//! name/id never falls back to the other field), and
//! queued actions / sender / recipients carry only a
//! canonical single-field ref (`{"name":…}` or
//! `{"id":…}`, name wins exactly as the applier
//! resolves) with trust fields stripped. A dispatch
//! record carrying both name and id that no snapshot
//! record proves agree is refused instead of becoming
//! console; the empty-snapshot single-name limit stays
//! named in that branch. Refused calls queue/fire
//! nothing — wired stays an honest 101/223.
//! Read-query
//! hardening wave (2026-12-16, this file only): the read
//! calls outside the validated sets silently widened or
//! retargeted a query on present-but-wrong-type fields —
//! `entity.list` with `dimension: "0"` or `type: 5`
//! dropped the filter and returned every player/entity,
//! `world.get_block`/`world.get_biome` with a string
//! dimension answered from dimension 0, `plugin.stats`
//! with a numeric `plugin` answered the caller's own
//! stats, `bossbar.get` with a numeric `id` returned all
//! of the caller's bars, `events.info` echoed an
//! unbounded/missing event as a custom one, and
//! `world.get_block` at `x = i64::MIN` overflowed
//! `abs()` before the range check. Query fields are now
//! refused when present-but-wrong-type/unbounded (empty
//! filter = no filter stays the SDK idiom), dimensions
//! are strict 0..2, biome/block coords share the world
//! border, and `entity.get`/`entity.effects` share one
//! strict entity ref (id and entity must agree when
//! both are present; forged record fields are ignored,
//! the authoritative record answers). Refused reads
//! mutate/queue/fire nothing — wired stays 101/223.
//! UI canonicalisation
//! hardening wave (2026-12-16, this file only): the UI
//! mirrors/pending state could disagree with what the
//! server.rs applier would do with the queued action —
//! `scoreboard.set_score` with `entry: ""` + a player
//! mirrored the score under the player while the applier
//! read the empty entry and no-oped, an empty
//! slot/display_name mirrored as sidebar/objective but
//! queued raw, a form addressed to an unbounded/
//! whitespace player name bound a pending responder who
//! could never answer, a button `image` was forwarded
//! to the client verbatim unchecked, and a bossbar
//! audience record's wrong-type/disagreeing name+id
//! silently fell back to whichever field resolved.
//! Queued UI actions now carry only the canonical
//! resolved fields the applier reads (entry/slot/
//! display_name, the form's resolved responder name,
//! validated button image), bossbar args are bounded
//! like the other UI calls, and wrong-type or
//! snapshot-disproven identity fields refuse. Refused
//! calls mutate/queue/fire nothing — wired stays
//! an honest 101/223.
//! Registration
//! hardening wave (2026-12-16, this file only): the
//! load-time registration surfaces silently defaulted
//! present-but-wrong-type fields, some fail-open — a
//! listener `phase: "aftr"` (or `"AFTER"`) became a
//! cancellable/mutable before handler, priority 99
//! clamped to monitor, `ignore_cancelled: "true"`
//! became false, a manifest/code command with
//! `permission: 5` lost its permission node entirely
//! (unrestricted, advertised at level 0) and
//! `console: "false"` allowed console execution, a
//! capability `world_read = "false"` was granted, and
//! listener/command/alias/param lists were unbounded
//! (aliases also kept their case, so `Starter` could
//! never match the lowercased lookup). Manifest
//! registration fields now refuse wrong types instead
//! of defaulting (absent keeps its documented
//! default), code-registered listeners/commands that
//! fail validation are logged and skipped, counts and
//! text are bounded, command names/aliases are
//! canonicalised lowercase with name/alias collisions
//! and the reserved `plugins`/`pl` names refused, and
//! exact duplicate listeners register once. No event
//! wiring changes — wired stays an honest 101/223.
//! Command-execution
//! hardening wave (2026-12-16, this file only):
//! `execute_plugin_command` dispatched whatever name it
//! was handed — an undeclared command (or a declared one
//! typed in upper case, which missed the exact-match spec
//! lookup) ran with no typed-arg validation, no
//! `console = false` gate and no permission check at
//! all, and a disabled plugin's command still ran if the
//! caller skipped `find_command`. Execution now fails
//! closed in this file: plugin must be Enabled, the
//! name/alias must resolve (case-insensitively, handler
//! receives the canonical name) to a registered spec,
//! and a spec permission node is authorised here via
//! `has_permission` against the server-supplied sender
//! record (console/op pass, grants/defaults/children as
//! before) instead of trusting the caller to have
//! checked. `parse_typed_args` bounds the raw line
//! (512 tokens / 8192 chars), string/player/target and
//! message text, and coordinates to the same ranges the
//! host-call validators use (x/z ±30M, y -512..8192) —
//! a blockpos of 9999999999 used to saturate silently
//! to i32::MAX, and a `~` coordinate with no sender
//! position silently meant 0. Refused commands never
//! reach the handler — wired stays an honest 101/223.
//! Permission-wildcard
//! wave (2026-12-17, this file only):
//! `permissions.grant` accepted and persisted a
//! `demo.*` node (its own comment said
//! `has_permission` honours it), but the grant check
//! only matched the exact node or bare `*`, so a
//! wildcard grant silently authorised nothing and a
//! malformed one (`demo.*.admin`, `demo*`) was stored
//! forever matching nothing. `has_permission` now
//! honours a trailing `.*` grant for nodes under that
//! prefix (never the bare prefix or a lookalike
//! `demo2.…`), and grant refuses a `*` anywhere else;
//! revoke still accepts any stored node so legacy bad
//! grants can be cleaned. Wired stays 101/223.

use crate::packets::{
    CommandDef, CommandParam, CommandParamKind, ARG_FLOAT, ARG_INT,
    ARG_INT_POSITION, ARG_MESSAGE, ARG_POSITION, ARG_STRING, ARG_TARGET,
};
use crate::entities::PluginAiProfile;
use crate::server::log_line;
use serde_json::{json, Value as Json};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_void, CStr, CString};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const PLUGIN_API_VERSION: &str = "0.1";
pub const NATIVE_ABI_VERSION: u32 = 1;
const DEFAULT_DEADLINE_MS: u64 = 250;
/// Hard server-side cap: a manifest may ask for less, never more.
/// (Was 5000 ms — one plugin could stall a tick for 5 s legally.)
pub const MAX_DEADLINE_MS: u64 = 1000;
/// Total wall-clock budget for one before-event dispatch across
/// *all* listeners, so N slow plugins cannot stack N deadlines.
pub const EVENT_BUDGET_MS: u64 = 250;
const MAX_STRIKES: u32 = 3;

/// Capability names a manifest may declare in `[capabilities]`.
/// When the section is present, sensitive host calls not declared
/// are denied (`permission_denied:`); when absent the plugin is
/// legacy/unrestricted (pre-capability plugins keep working, and
/// the load log says so). This gates the *host API*; it is not an
/// OS sandbox — subprocess/native code is still trusted.
pub const KNOWN_CAPABILITIES: &[&str] = &[
    "world.read", "world.write", "entity.read", "entity.write",
    "player.read", "player.write", "chat.send", "ui.forms",
    "ui.scoreboard", "ui.bossbar", "ui.custom", "entity.ai",
    "command.dispatch",
    "permissions.admin", "services", "scheduler", "kv", "config",
    "network", "filesystem.data", "filesystem.full",
];

fn normalize_capability(raw: &str) -> Option<String> {
    let c = raw.trim().to_lowercase().replace('_', ".");
    let c = match c.as_str() {
        "world" => "world.read".to_string(),
        "forms" | "ui.form" => "ui.forms".to_string(),
        "scoreboard" => "ui.scoreboard".to_string(),
        "bossbar" | "boss.bar" => "ui.bossbar".to_string(),
        "custom_ui" | "ui.json" | "json_ui" => "ui.custom".to_string(),
        "ai" | "mob_ai" | "mob.ai" => "entity.ai".to_string(),
        "permissions" => "permissions.admin".to_string(),
        "filesystem" => "filesystem.data".to_string(),
        "*" => return Some("*".into()),
        _ => c,
    };
    if KNOWN_CAPABILITIES.contains(&c.as_str()) {
        Some(c)
    } else {
        None
    }
}

/// Does a manifest `api` spec accept this host? Accepts an exact
/// version (`"0.1"`), a caret/tilde range (`"^0.1"`, `"~0.1"`), a
/// wildcard (`"0.1.x"`, `"*"`), or comma comparators
/// (`">=0.1, <0.3"`). Replaces exact-match-or-skip so an API bump
/// does not break every plugin at once.
pub fn api_compatible(spec: &str) -> bool {
    // (version, components written) — precision matters:
    // `0.x` / `^0` / `~0` name a whole major line, while
    // `0.1.x` / `^0.1` pin the minor. A fourth component
    // (`0.1.0.4`) used to be silently ignored.
    fn parse(v: &str) -> Option<((u64, u64, u64), usize)> {
        let parts: Vec<&str> =
            v.trim().trim_start_matches('v').split('.').collect();
        if parts.is_empty() || parts.len() > 3 {
            return None;
        }
        let mut nums = [0u64; 3];
        for (i, part) in parts.iter().enumerate() {
            if part.is_empty()
                || !part.chars().all(|c| c.is_ascii_digit())
            {
                return None;
            }
            nums[i] = part.parse().ok()?;
        }
        Some(((nums[0], nums[1], nums[2]), parts.len()))
    }
    let host = parse(PLUGIN_API_VERSION)
        .map(|(v, _)| v).unwrap_or((0, 1, 0));
    let spec = spec.trim();
    if spec.is_empty() || spec == "*" {
        return true;
    }
    if let Some(rest) = spec.strip_suffix(".x").or_else(|| spec.strip_suffix(".*")) {
        return match parse(rest) {
            Some(((maj, _, _), 1)) => host.0 == maj,
            Some(((maj, min, _), 2)) => {
                host.0 == maj && host.1 == min
            }
            _ => false,
        };
    }
    if let Some(rest) = spec.strip_prefix('^') {
        // Caret: same major (same minor while major is 0,
        // unless only the major was written: `^0` = 0.x).
        return match parse(rest) {
            Some((v, prec)) => host >= v
                && match (v.0, prec) {
                    (0, 1) => host.0 == 0,
                    (0, _) => host.0 == 0 && host.1 == v.1,
                    _ => host.0 == v.0,
                },
            None => false,
        };
    }
    if let Some(rest) = spec.strip_prefix('~') {
        return match parse(rest) {
            Some((v, 1)) => host >= v && host.0 == v.0,
            Some((v, _)) => {
                host >= v && host.0 == v.0 && host.1 == v.1
            }
            None => false,
        };
    }
    // Comma comparators, or one exact version.
    spec.split(',').all(|part| {
        let part = part.trim();
        let (op, ver) = ["<=", ">=", "!=", "==", "<", ">", "="]
            .iter()
            .find_map(|op| part.strip_prefix(op).map(|v| (*op, v)))
            .unwrap_or(("==", part));
        match parse(ver) {
            Some((v, _)) => match op {
                "<" => host < v,
                "<=" => host <= v,
                ">" => host > v,
                ">=" => host >= v,
                "!=" => host != v,
                _ => host == v,
            },
            None => false,
        }
    })
}

// ---------------------------------------------------------------------------
// Manifest
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct PluginCommand {
    pub name: String,
    pub description: String,
    pub usage: String,
    pub aliases: Vec<String>,
    /// Permission node gating execution (`None` = unrestricted).
    /// The node's declared default also determines the
    /// AvailableCommands permission level this command is
    /// advertised at — see
    /// `PluginManager::command_visible_at_level_zero`.
    pub permission: Option<String>,
    /// (name, type, optional) — type: string|int|float|bool|player|
    /// position|blockpos|message|block|item|entity|enum(a|b|c).
    /// Args are parsed/validated against these types by the server
    /// before the handler runs (see `parse_typed_args`).
    pub params: Vec<(String, String, bool)>,
    /// May the server console run this command? (default true;
    /// set `console = false` in the manifest for player-only)
    pub console: bool,
}

/// Parse one `"name:type[:optional]"` param spec. The type may
/// itself contain `:`-free payloads like `enum(survival|creative)`.
pub fn parse_param_spec(spec: &str) -> (String, String, bool) {
    let (name, rest) = match spec.split_once(':') {
        Some((n, r)) => (n.to_string(), r),
        None => (spec.to_string(), "string"),
    };
    let (ty, optional) = match rest.strip_suffix(":optional") {
        Some(t) => (t, true),
        None => (rest, false),
    };
    (
        if name.is_empty() { "arg".into() } else { name },
        if ty.is_empty() { "string".into() } else { ty.to_string() },
        optional,
    )
}

#[derive(Clone, Debug)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: String,
    pub authors: Vec<String>,
    pub description: String,
    pub load: String, // startup | postworld
    pub runtime_kind: String, // subprocess | native
    pub entry: String,
    pub command: Option<Vec<String>>,
    pub deadline_ms: u64,
    pub dependencies: Vec<(String, bool)>, // (id, required)
    pub provides: Vec<String>,
    pub commands: Vec<PluginCommand>,
    /// node -> (default: everyone|op|nobody, children)
    pub permissions: Vec<(String, String, Vec<String>)>,
    /// Declared `[capabilities]`; `None` = section absent (legacy
    /// unrestricted), `Some(set)` = only these sensitive host
    /// calls are allowed. See [`KNOWN_CAPABILITIES`].
    pub capabilities: Option<Vec<String>>,
}

impl Manifest {
    pub fn has_capability(&self, cap: &str) -> bool {
        match &self.capabilities {
            None => true,
            Some(caps) => caps.iter().any(|c| c == "*" || c == cap),
        }
    }
}

fn s(v: &Json, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

/// Canonical single-field player ref for queued actions and
/// event payloads: a valid name wins (exactly how server.rs
/// `addr_by_plugin_ref` resolves a record), else a bare id.
/// Caller-supplied trust fields on the record (`op`,
/// `console`, `uuid`, `gamemode`, a second disagreeing
/// identity field, …) are stripped, never forwarded: an
/// empty/wrong-type `name` beside a valid `id` used to
/// short-circuit the applier's name lookup and miss the id
/// entirely (a `command.dispatch` then ran as console).
/// Bare name/id refs and non-refs pass through unchanged
/// (validators refuse junk refs before queueing).
fn canonical_player_ref(v: &Json) -> Json {
    if let Some(obj) = v.as_object() {
        if let Some(name) = obj.get("name").and_then(|n| n.as_str())
            .filter(|n| !n.trim().is_empty() && n.len() <= 64
                && !n.chars().any(|c| c.is_control()))
        {
            return json!({"name": name});
        }
        if let Some(id) = obj.get("id").and_then(|i| i.as_i64()) {
            return json!({"id": id});
        }
    }
    v.clone()
}
fn str_list(v: Option<&Json>) -> Vec<String> {
    v.and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

/// Registration text field: absent is `None` (the caller
/// applies its documented default), but a present
/// wrong-type / over-long / control-carrying value is an
/// error instead of silently defaulting — `permission: 5`
/// used to drop a command's permission node entirely and
/// `console: "false"` used to allow console execution.
fn reg_text(v: &Json, key: &str, max: usize, required: bool)
    -> Result<Option<String>, String>
{
    match v.get(key) {
        None => Ok(None),
        Some(Json::String(t))
            if t.len() <= max
                && !t.chars().any(|c| c.is_control())
                && (!required || !t.trim().is_empty()) =>
            Ok(Some(t.clone())),
        Some(_) => Err(format!(
            "{} must be a string of at most {} bytes{} \
             with no control characters",
            key, max,
            if required { ", non-empty" } else { "" })),
    }
}

/// Registration string list: absent is empty, but a
/// present non-array, a non-string entry, or an
/// over-long list/entry is an error instead of the
/// entry silently vanishing (`str_list` dropped it).
fn reg_str_list(v: &Json, key: &str, max_items: usize,
                max_len: usize)
    -> Result<Vec<String>, String>
{
    match v.get(key) {
        None => Ok(Vec::new()),
        Some(Json::Array(list)) if list.len() <= max_items => {
            let mut out = Vec::new();
            for item in list {
                match item {
                    Json::String(t)
                        if !t.trim().is_empty()
                            && t.len() <= max_len
                            && !t.chars()
                                .any(|c| c.is_control()) =>
                        out.push(t.clone()),
                    _ => return Err(format!(
                        "{} entries must be non-empty strings \
                         of at most {} bytes with no control \
                         characters", key, max_len)),
                }
            }
            Ok(out)
        }
        Some(_) => Err(format!(
            "{} must be a list of at most {} strings",
            key, max_items)),
    }
}

/// A command name/alias the lookup can actually reach:
/// `find_command` lowercases the typed name and splits
/// a `plugin:command` namespace on ':', and console
/// input splits on whitespace, so spaces, '/' and ':'
/// in a registered name made it unreachable or
/// ambiguous. Canonical form is trimmed lowercase.
fn canonical_command_name(raw: &str) -> Option<String> {
    let name = raw.trim().to_lowercase();
    let ok = !name.is_empty() && name.len() <= 64
        && name.chars().next()
            .map(|c| c.is_ascii_alphanumeric() || c == '_')
            .unwrap_or(false)
        && name.chars().all(|c| {
            c.is_ascii_alphanumeric() || "_-.".contains(c)
        })
        // Builtin /plugins (alias /pl) wins console
        // routing, so a plugin command with that name
        // could never run as registered.
        && name != "plugins" && name != "pl";
    if ok { Some(name) } else { None }
}

/// Parse one manifest/code command registration.
/// Shared by both surfaces so they cannot drift: the
/// manifest path turns an error into a load failure,
/// the code path logs and skips the command. Absent
/// fields keep their documented defaults (no
/// permission = unrestricted, console = true); a
/// present wrong-type field refuses instead of
/// failing open. Explicit `permission: null` is the
/// JSON SDKs' spelling of "no node".
fn parse_plugin_command(c: &Json)
    -> Result<PluginCommand, String>
{
    if !c.is_object() {
        return Err("command must be a table/object".into());
    }
    let raw_name = reg_text(c, "name", 64, true)?
        .ok_or("command needs a name")?;
    let name = canonical_command_name(&raw_name)
        .ok_or_else(|| format!(
            "bad command name {:?} (want 1..64 of \
             [a-z0-9_.-], not plugins/pl)", raw_name))?;
    let mut aliases: Vec<String> = Vec::new();
    for raw in reg_str_list(c, "aliases", 16, 64)? {
        let alias = canonical_command_name(&raw)
            .ok_or_else(|| format!(
                "bad alias {:?} for /{}", raw, name))?;
        if alias == name {
            return Err(format!(
                "alias {:?} duplicates /{} itself",
                raw, name));
        }
        if !aliases.contains(&alias) {
            aliases.push(alias);
        }
    }
    let permission = match c.get("permission") {
        None | Some(Json::Null) => None,
        Some(_) => {
            let node = reg_text(c, "permission", 128, true)?
                .unwrap_or_default();
            if !node.chars().all(|ch| {
                ch.is_ascii_alphanumeric()
                    || "._-*".contains(ch)
            }) {
                return Err(format!(
                    "bad permission node {:?} for /{} \
                     (want [A-Za-z0-9._-*])", node, name));
            }
            Some(node)
        }
    };
    let specs = reg_str_list(c, "params", 32, 128)?;
    let mut params: Vec<(String, String, bool)> = Vec::new();
    for (i, spec) in specs.iter().enumerate() {
        let (pname, ty, optional) = parse_param_spec(spec);
        if pname.len() > 64
            || !pname.chars().all(|ch| {
                ch.is_ascii_alphanumeric() || "_-".contains(ch)
            })
        {
            return Err(format!(
                "bad param name {:?} for /{}", pname, name));
        }
        if params.iter().any(|(n, _, _)| n == &pname) {
            // Typed args land in a map keyed by name:
            // a duplicate silently overwrote the first.
            return Err(format!(
                "duplicate param {:?} for /{}", pname, name));
        }
        if ty == "message" && i + 1 != specs.len() {
            // A message param consumes the rest of the
            // line; anything after it could never bind.
            return Err(format!(
                "message param {:?} must be last for /{}",
                pname, name));
        }
        params.push((pname, ty, optional));
    }
    let console = match c.get("console") {
        None => true,
        Some(v) => v.as_bool().ok_or_else(|| format!(
            "console for /{} must be true/false", name))?,
    };
    Ok(PluginCommand {
        name,
        description: reg_text(c, "description", 512, false)?
            .unwrap_or_default(),
        usage: reg_text(c, "usage", 512, false)?
            .unwrap_or_default(),
        aliases,
        permission,
        params,
        console,
    })
}

pub fn parse_manifest(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join("velors-plugin.toml");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("{}: {}", path.display(), e))?;
    let toml_v: toml::Value = text
        .parse()
        .map_err(|e| format!("{}: {}", path.display(), e))?;
    let v: Json = serde_json::to_value(toml_v)
        .map_err(|e| format!("{}: {}", path.display(), e))?;
    let folder = dir.file_name().map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    // Present-but-wrong-type registration fields are a
    // manifest error, never a silent default: `id = 5`
    // used to fall back to the folder name, `kind = 5`
    // to entry-extension inference, `load = 5` to
    // postworld (below), and a string capability value
    // was granted. Absent fields keep their defaults.
    let bad = |what: String| -> String {
        format!("{}: {}", path.display(), what)
    };
    let id = {
        let id = reg_text(&v, "id", 64, false)
            .map_err(bad)?.unwrap_or_default();
        if id.is_empty() { folder.clone() } else { id }
    };
    if id.is_empty() || id.len() > 64
        || !id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
    {
        return Err(format!("{}: bad plugin id {:?}", path.display(), id));
    }
    let runtime = match v.get("runtime") {
        None => json!({}),
        Some(r) if r.is_object() => r.clone(),
        Some(_) => return Err(format!(
            "plugin {}: [runtime] must be a table", id)),
    };
    let kind_raw = reg_text(&runtime, "kind", 32, false)
        .map_err(bad)?.unwrap_or_default();
    let entry = reg_text(&runtime, "entry", 512, false)
        .map_err(bad)?.unwrap_or_default();
    let kind = match kind_raw.as_str() {
        "" => {
            if entry.ends_with(".so") || entry.ends_with(".dll")
                || entry.ends_with(".dylib")
            {
                "native".into()
            } else if entry.ends_with(".wasm") {
                "wasm".into()
            } else {
                "subprocess".into()
            }
        }
        "rust" | "native" | "cdylib" => "native".into(),
        "subprocess" | "python" | "php" | "go" => "subprocess".into(),
        // Recognised so the failure is honest ("no WASM transport
        // yet") instead of "unknown runtime.kind".
        "wasm" | "wasi" => "wasm".into(),
        other => return Err(format!("plugin {}: unknown runtime.kind {:?}", id, other)),
    };
    if entry.is_empty() && runtime.get("command").is_none() {
        return Err(format!("plugin {}: runtime.entry is required", id));
    }
    let mut dependencies = Vec::new();
    match v.get("dependencies") {
        None => {}
        Some(Json::Object(deps)) if deps.len() <= 128 => {
            for (dep_id, spec) in deps {
                if dep_id.is_empty() || dep_id.len() > 64
                    || !dep_id.chars().all(|c| {
                        c.is_ascii_alphanumeric()
                            || "-_".contains(c)
                    })
                {
                    return Err(format!(
                        "plugin {}: bad dependency id {:?}",
                        id, dep_id));
                }
                // `dep = true/false` and
                // `dep = { required = false }` both
                // spell it; `required = "false"` used
                // to read as required=true.
                let required = match spec {
                    Json::Bool(b) => *b,
                    Json::Object(_) => match spec.get("required") {
                        None => true,
                        Some(r) => r.as_bool().ok_or_else(|| {
                            format!(
                                "plugin {}: dependency {} \
                                 required must be true/false",
                                id, dep_id)
                        })?,
                    },
                    _ => return Err(format!(
                        "plugin {}: dependency {} must be \
                         true/false or a table",
                        id, dep_id)),
                };
                dependencies.push((dep_id.clone(), required));
            }
        }
        Some(_) => return Err(format!(
            "plugin {}: [dependencies] must be a table \
             of at most 128 entries", id)),
    }
    let mut commands: Vec<PluginCommand> = Vec::new();
    match v.get("commands") {
        None => {}
        Some(Json::Array(cmds)) if cmds.len() <= 256 => {
            for c in cmds {
                let cmd = parse_plugin_command(c)
                    .map_err(|e| format!(
                        "plugin {}: {}", id, e))?;
                // One name/alias, one command: a second
                // registration used to shadow the first
                // in find_command's first-match scan.
                for taken in std::iter::once(&cmd.name)
                    .chain(cmd.aliases.iter())
                {
                    if commands.iter().any(|old| {
                        &old.name == taken
                            || old.aliases.contains(taken)
                    }) {
                        return Err(format!(
                            "plugin {}: command name/alias \
                             {:?} registered twice",
                            id, taken));
                    }
                }
                commands.push(cmd);
            }
        }
        Some(_) => return Err(format!(
            "plugin {}: [[commands]] must be a list of \
             at most 256 tables", id)),
    }
    // [capabilities] world_read = true …  — or
    // capabilities = ["world.read", "ui.forms"]. Absent = legacy
    // unrestricted. Unknown names are a manifest error (typo =
    // silently denied call later is worse).
    let capabilities: Option<Vec<String>> = match v.get("capabilities") {
        None => None,
        Some(Json::Array(list)) => {
            let mut caps = Vec::new();
            // Non-string entries used to vanish via
            // str_list, silently narrowing the grant.
            let raws = reg_str_list(
                &json!({"capabilities": list}),
                "capabilities", 64, 64)
                .map_err(|e| format!("plugin {}: {}", id, e))?;
            for raw in raws {
                match normalize_capability(&raw) {
                    Some(c) => {
                        if !caps.contains(&c) {
                            caps.push(c);
                        }
                    }
                    None => return Err(format!(
                        "plugin {}: unknown capability {:?} (known: {})",
                        id, raw, KNOWN_CAPABILITIES.join(", "))),
                }
            }
            Some(caps)
        }
        Some(Json::Object(map)) => {
            // Flatten nested tables (ui.forms = true parses as
            // {ui: {forms: true}}) into dotted names.
            fn flatten(
                prefix: &str,
                map: &serde_json::Map<String, Json>,
                out: &mut Vec<(String, Json)>,
            ) {
                for (k, v) in map {
                    let key = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{}.{}", prefix, k)
                    };
                    match v {
                        Json::Object(inner) => flatten(&key, inner, out),
                        _ => out.push((key, v.clone())),
                    }
                }
            }
            let mut flat = Vec::new();
            flatten("", map, &mut flat);
            let mut caps = Vec::new();
            for (raw, val) in &flat {
                let raw = raw.as_str();
                // filesystem = "data" | "full" | "none"
                if raw == "filesystem" {
                    // A non-string used to grant "data".
                    match val.as_str() {
                        Some("none") => {}
                        Some("data") => {
                            if !caps.contains(
                                &"filesystem.data".to_string())
                            {
                                caps.push(
                                    "filesystem.data".into());
                            }
                        }
                        Some("full") => {
                            if !caps.contains(
                                &"filesystem.full".to_string())
                            {
                                caps.push(
                                    "filesystem.full".into());
                            }
                        }
                        _ => return Err(format!(
                            "plugin {}: capabilities.filesystem {:?} \
                             (want none|data|full)", id, val)),
                    }
                    continue;
                }
                match normalize_capability(raw) {
                    Some(c) => {
                        // `world_read = "false"` used to
                        // grant the capability: only a
                        // real boolean decides now.
                        let granted = val.as_bool()
                            .ok_or_else(|| format!(
                                "plugin {}: capability {:?} \
                                 must be true/false",
                                id, raw))?;
                        if granted && !caps.contains(&c) {
                            caps.push(c);
                        }
                    }
                    None => return Err(format!(
                        "plugin {}: unknown capability {:?} (known: {})",
                        id, raw, KNOWN_CAPABILITIES.join(", "))),
                }
            }
            Some(caps)
        }
        Some(_) => return Err(format!(
            "plugin {}: [capabilities] must be a table or a list", id)),
    };
    let mut permissions = Vec::new();
    match v.get("permissions") {
        None => {}
        Some(Json::Object(perms)) if perms.len() <= 1024 => {
            for (node, spec) in perms {
                let node_ok = |n: &str| {
                    !n.is_empty() && n.len() <= 128
                        && n.chars().all(|c| {
                            c.is_ascii_alphanumeric()
                                || "._-*".contains(c)
                        })
                };
                if !node_ok(node) || !spec.is_object() {
                    return Err(format!(
                        "plugin {}: bad permission node {:?} \
                         (want [A-Za-z0-9._-*] table)",
                        id, node));
                }
                // A typo'd default used to fail closed
                // silently in has_permission; name it at
                // load like unknown capabilities.
                let default = match reg_text(
                    spec, "default", 16, false)
                    .map_err(|e| format!(
                        "plugin {}: permission {} {}",
                        id, node, e))?
                {
                    None => "op".to_string(),
                    Some(d) if matches!(d.as_str(),
                        "everyone" | "op" | "nobody") => d,
                    Some(d) => return Err(format!(
                        "plugin {}: permission {} default \
                         {:?} (want everyone|op|nobody)",
                        id, node, d)),
                };
                let mut children: Vec<String> = Vec::new();
                for child in reg_str_list(
                    spec, "children", 64, 128)
                    .map_err(|e| format!(
                        "plugin {}: permission {} {}",
                        id, node, e))?
                {
                    if !node_ok(&child) {
                        return Err(format!(
                            "plugin {}: permission {} bad \
                             child node {:?}", id, node, child));
                    }
                    if !children.contains(&child) {
                        children.push(child);
                    }
                }
                permissions.push((
                    node.clone(), default, children));
            }
        }
        Some(_) => return Err(format!(
            "plugin {}: [permissions] must be a table \
             of at most 1024 nodes", id)),
    }
    // Descriptive/identity text is bounded and
    // control-free: name/version/entry ride log lines,
    // and a wrong-type api used to default to the
    // compatible host version.
    let name = reg_text(&v, "name", 128, false)
        .map_err(bad)?.unwrap_or_default();
    let version = reg_text(&v, "version", 64, false)
        .map_err(bad)?.unwrap_or_default();
    let api = reg_text(&v, "api", 64, false)
        .map_err(bad)?.unwrap_or_default();
    let authors = reg_str_list(&v, "authors", 32, 128)
        .map_err(|e| format!("plugin {}: {}", id, e))?;
    let description = reg_text(&v, "description", 1024, false)
        .map_err(bad)?.unwrap_or_default();
    let load_raw = reg_text(&v, "load", 16, false)
        .map_err(bad)?.unwrap_or_default();
    let command = match runtime.get("command") {
        None => None,
        Some(_) => {
            let list = reg_str_list(
                &runtime, "command", 16, 512)
                .map_err(|e| format!(
                    "plugin {}: runtime {}", id, e))?;
            if list.is_empty() {
                return Err(format!(
                    "plugin {}: runtime.command must not \
                     be empty", id));
            }
            Some(list)
        }
    };
    let deadline_ms = match runtime.get("event_deadline_ms") {
        None => DEFAULT_DEADLINE_MS,
        Some(d) => d.as_u64().ok_or_else(|| format!(
            "plugin {}: runtime.event_deadline_ms must \
             be an unsigned integer", id))?,
    }.clamp(10, MAX_DEADLINE_MS);
    let mut provides: Vec<String> = Vec::new();
    for raw in reg_str_list(&v, "provides", 64, 64)
        .map_err(|e| format!("plugin {}: {}", id, e))?
    {
        if !raw.chars().all(|c| {
            c.is_ascii_alphanumeric() || "-_".contains(c)
        }) {
            return Err(format!(
                "plugin {}: bad provides id {:?}", id, raw));
        }
        if !provides.contains(&raw) {
            provides.push(raw);
        }
    }
    Ok(Manifest {
        name: if name.is_empty() { id.clone() } else { name },
        version: if version.is_empty() {
            "0.1.0".into()
        } else {
            version
        },
        api: if api.is_empty() {
            PLUGIN_API_VERSION.into()
        } else {
            api
        },
        authors,
        description,
        load: {
            // Ordering hint only today (all plugins load after the
            // world exists); validated so authors don't depend on
            // a typo silently meaning something else.
            match load_raw.as_str() {
                "" | "postworld" => "postworld".into(),
                "startup" => "startup".into(),
                other => return Err(format!(
                    "plugin {}: load {:?} (want startup|postworld)",
                    id, other)),
            }
        },
        runtime_kind: kind,
        entry,
        command,
        deadline_ms,
        dependencies,
        provides,
        commands,
        permissions,
        capabilities,
        id,
    })
}


/// Bedrock numeric dimension id -> upstream `mod_api::DimensionKey`
/// (BH lane7, direct type). Custom ids are not interned here (no
/// mod host); an unknown Bedrock id answers the overworld key,
/// matching `commands::dimension_name`'s fallback.
pub fn dimension_key_from_bedrock(dim: i32) -> mod_api::DimensionKey {
    // Single owner: velors-gameplay `dim::Dim` owns the Bedrock
    // id <-> vocab key mapping; no local duplicate match here.
    velors_gameplay::dim::Dim::from_bedrock_id(dim)
        .unwrap_or(velors_gameplay::dim::Dim::Overworld)
        .key()
}

/// Inverse of [`dimension_key_from_bedrock`] for vanilla's three.
pub fn bedrock_id_from_dimension_key(key: mod_api::DimensionKey) -> i32 {
    // Single owner: `dim::Dim` (a vanilla key held as `Extra`
    // canonicalizes; a true extra has no Bedrock id and keeps the
    // documented overworld fallback here).
    velors_gameplay::dim::Dim::Extra(key)
        .bedrock_id()
        .unwrap_or(velors_core::dimension::Dimension::OVERWORLD_BEDROCK_ID)
}

/// The velors-core dimension a vocab key names (direct call).
pub fn velors_dimension_from_key(
    key: mod_api::DimensionKey,
) -> velors_core::dimension::Dimension {
    use velors_core::dimension::Dimension;
    // Single owner: `dim::Dim::level`; a custom key keeps this
    // caller's documented overworld fallback (no mod host here).
    match velors_gameplay::dim::Dim::Extra(key).level() {
        Dimension::Nether => Dimension::Nether,
        Dimension::End => Dimension::End,
        Dimension::Overworld | Dimension::Custom(_) => Dimension::Overworld,
    }
}

/// Bedrock dimension id + block coords as the upstream
/// `mod_api::GlobalPos` record (direct construction: dimension
/// `Identifier` from the vocab key, position `BlockPos`).
/// Unknown Bedrock ids fall back to the overworld key, matching
/// [`dimension_key_from_bedrock`] — custom dimensions are not
/// interned here because there is no mod host to own them.
pub fn global_pos_from_bedrock(
    dim: i32,
    pos: (i32, i32, i32),
) -> mod_api::GlobalPos {
    let key = dimension_key_from_bedrock(dim);
    // The three vanilla key ids are valid identifiers by
    // construction; parse cannot fail for them.
    let dimension = mod_api::Identifier::parse(key.id())
        .expect("vanilla dimension key id is a valid identifier");
    mod_api::GlobalPos::new(
        dimension,
        mod_api::BlockPos::new(pos.0, pos.1, pos.2),
    )
}

/// Inverse of [`global_pos_from_bedrock`] for vanilla's three
/// dimensions; any other dimension identifier answers 0
/// (overworld), the same fallback as the forward mapping.
pub fn bedrock_id_from_global_pos(pos: &mod_api::GlobalPos) -> i32 {
    // Single owner: velors-gameplay `dim::Dim` owns the dimension
    // id <-> Bedrock id mapping; no local duplicate match here. An
    // unknown/extra dimension keeps the documented overworld fallback.
    velors_gameplay::dim::Dim::from_id(&pos.dimension.to_string())
        .bedrock_id()
        .unwrap_or(velors_core::dimension::Dimension::OVERWORLD_BEDROCK_ID)
}

/// Validate + namespace a block/item id through velors-core
/// `identifier` (`"stone"` -> `"minecraft:stone"`): its borrowed
/// parse split/charset is the one owner (the local charset copy
/// is deleted), so a lone `..` namespace is refused exactly as
/// vanilla `Identifier.parse` refuses it. Only the Bedrock
/// plugin-API constraints stay here: no `/` in the path, an
/// explicit namespace when `:` is written (no leading `:`), and
/// a nonempty path (no trailing `:`; empty/blank ids are
/// refused because vanilla `parse("")` accepts an empty path).
/// Returns the canonical `namespace:path` without building an
/// owned `Identifier`.
pub fn normalize_item_id(raw: &str) -> Option<String> {
    let raw_id = raw.trim().to_lowercase();
    if raw_id.is_empty()
        || raw_id.starts_with(':')
        || raw_id.ends_with(':')
    {
        return None;
    }
    let (namespace, path) =
        velors_core::identifier::Identifier::borrowed_parse_parts(
            &raw_id)?;
    if path.contains('/') {
        return None;
    }
    Some(format!("{namespace}:{path}"))
}

/// Bossbar colour name -> upstream `mod_api::BossBarColor`
/// (direct vocab lookup over `ALL`, case-insensitive). The
/// vocab is the Java colour set: Bedrock's extra `grey` has no
/// variant and is refused here exactly as before this helper
/// existed — it is not silently mapped to another colour.
pub fn bossbar_color(raw: &str) -> Option<mod_api::BossBarColor> {
    let name = raw.trim().to_lowercase();
    mod_api::BossBarColor::ALL
        .into_iter()
        .find(|c| c.name() == name)
}

/// Bossbar overlay name -> upstream `mod_api::BossBarOverlay`.
/// Accepts the canonical vocab names (`progress`, `notched_6`,
/// …) plus the numeric shorthands the Bedrock BossEvent applier
/// already understood (`"6"`, `"10"`, `"12"`, `"20"`); anything
/// else is refused instead of being stored verbatim and
/// silently rendered as `progress` downstream.
pub fn bossbar_overlay(raw: &str) -> Option<mod_api::BossBarOverlay> {
    let name = raw.trim().to_lowercase().replace('-', "_");
    let canonical = match name.as_str() {
        "6" | "notched6" => "notched_6",
        "10" | "notched10" => "notched_10",
        "12" | "notched12" => "notched_12",
        "20" | "notched20" => "notched_20",
        other => other,
    };
    mod_api::BossBarOverlay::ALL
        .into_iter()
        .find(|o| o.name() == canonical)
}

/// Plugin bossbar surface limits: bars per plugin and named
/// audience members per bar. The server applier
/// (`server.rs` bossbar.show/update/hide arm) understands one
/// target player per queued action and an empty target list as
/// "everyone", so a multi-player audience is fanned out here
/// into one queued leg per player under a derived id
/// (`<id>\u{1}<player-lowercase>`; control chars are refused in
/// plugin-chosen ids, so legs can never collide with a bar a
/// plugin named itself). A broadcast bar keeps the bare id.
/// Every queued leg carries the full merged state (title /
/// health / colour / overlay / player): the applier keeps the
/// old value for anything omitted, so partial actions would
/// leave the client showing stale fields.
pub const MAX_BOSSBARS_PER_PLUGIN: usize = 32;
const MAX_BOSSBAR_AUDIENCE: usize = 100;
/// Pending forms one plugin may hold open. A pending
/// entry lives until the addressed player answers or the
/// plugin disables — there is no expiry — so an uncapped
/// send loop grew `pending_forms` (and queued a form
/// packet per call) without bound.
pub const MAX_PENDING_FORMS_PER_PLUGIN: usize = 64;
/// Scoreboard mirror caps: objectives are global (the
/// mirror carries no per-plugin attribution), scores are
/// per objective. Generous vs vanilla use; they exist so
/// a set_score loop cannot grow the mirror (cloned whole
/// by every `scoreboard.get`) without bound.
pub const MAX_SCOREBOARD_OBJECTIVES: usize = 512;
pub const MAX_SCORES_PER_OBJECTIVE: usize = 4096;

fn bossbar_leg_id(id: &str, player: Option<&str>) -> String {
    match player {
        None => id.to_string(),
        Some(name) => format!("{}\u{1}{}", id, name.to_lowercase()),
    }
}

/// Queued legs for an audience: `None` = broadcast (bare id),
/// `Some(names)` = one targeted leg per name (empty = nobody,
/// no legs at all).
fn bossbar_legs(
    id: &str,
    audience: &Option<Vec<String>>,
) -> Vec<(String, Option<String>)> {
    match audience {
        None => vec![(id.to_string(), None)],
        Some(names) => names
            .iter()
            .map(|n| {
                (bossbar_leg_id(id, Some(n)), Some(n.clone()))
            })
            .collect(),
    }
}

/// Audience stored in a mirror bar: `players: null` (or a
/// legacy bar with no audience fields) = broadcast,
/// `players: [...]` = targeted (possibly empty = nobody).
fn bossbar_mirror_audience(bar: &Json) -> Option<Vec<String>> {
    match bar.get("players") {
        Some(Json::Array(names)) => Some(
            names
                .iter()
                .filter_map(|n| n.as_str().map(str::to_string))
                .collect(),
        ),
        Some(_) => None,
        None => match bar.get("player").and_then(|v| v.as_str()) {
            Some(name) if !name.is_empty() => {
                Some(vec![name.to_string()])
            }
            _ => None,
        },
    }
}

/// One full-state queued leg action for the server applier.
#[allow(clippy::too_many_arguments)]
fn bossbar_leg_action(
    plugin_id: &str,
    action: &str,
    leg_id: &str,
    player: Option<&str>,
    title: &str,
    frac: f64,
    color: &str,
    overlay: &str,
) -> Json {
    json!({
        "action": action,
        "plugin": plugin_id,
        "id": leg_id,
        "title": title,
        "health": frac,
        "color": color,
        "overlay": overlay,
        "player": player,
    })
}

/// Resolve one bossbar audience member (name string, runtime
/// id number, or `{name}` / `{id}` object) to a player name.
/// An id that the snapshot cannot name is refused: queueing it
/// unresolved would make the applier treat the bar as
/// broadcast. A name matching an online player is canonicalised
/// to the snapshot casing (the applier matches usernames
/// exactly); an unknown name is kept as given (offline target).
fn bossbar_resolve_player(
    snapshot: &Json,
    v: &Json,
) -> Result<String, String> {
    // Borrow the snapshot rows: audience parsing resolves
    // up to MAX_BOSSBAR_AUDIENCE entries one by one, and
    // each resolve used to deep-clone the whole player
    // snapshot (every record) only to read name/id.
    let online: &[Json] = snapshot.as_array()
        .map(|rows| rows.as_slice()).unwrap_or(&[]);
    let by_name = |name: &str| -> Result<String, String> {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > 64
            || name.chars().any(|c| c.is_control())
        {
            return Err(
                "invalid_argument: bossbar player name".into());
        }
        // `name` is non-empty here, so a missing/wrong-type
        // snapshot name (which `s(..)` read as "") could
        // never match; comparing the borrowed &str keeps
        // that exact outcome without allocating a String
        // for every non-matching online player.
        Ok(online
            .iter()
            .find_map(|pl| {
                pl.get("name").and_then(|n| n.as_str())
                    .filter(|n| {
                        n.eq_ignore_ascii_case(name)
                    })
            })
            .map(str::to_string)
            .unwrap_or_else(|| name.to_string()))
    };
    let by_id = |id: i64| -> Result<String, String> {
        online
            .iter()
            .find(|pl| {
                pl.get("id").and_then(|i| i.as_i64()) == Some(id)
            })
            .map(|pl| s(pl, "name"))
            .filter(|n| !n.is_empty())
            .ok_or_else(|| {
                format!(
                    "not_found: bossbar player id {} is not \
                     online (refusing to broadcast instead)",
                    id)
            })
    };
    match v {
        Json::String(name) => by_name(name),
        Json::Number(n) => match n.as_i64() {
            Some(id) => by_id(id),
            None => Err(
                "invalid_argument: bossbar player id".into()),
        },
        Json::Object(_) => {
            // Wrong-type name/id never fall back to the
            // other field, and a name+id pair the snapshot
            // proves disagree refuses instead of silently
            // targeting the name. An empty name beside a
            // valid id keeps the canonical-ref idiom, and
            // an id the snapshot cannot resolve beside a
            // valid name keeps the offline-name idiom
            // (the leg carries the name either way).
            let name = match v.get("name") {
                None => None,
                Some(Json::String(n))
                    if !n.trim().is_empty() =>
                    Some(n.clone()),
                Some(Json::String(_)) => None,
                Some(_) => return Err(
                    "invalid_argument: bossbar player name \
                     must be a string".into()),
            };
            let id = match v.get("id") {
                None => None,
                Some(i) => Some(i.as_i64().ok_or(
                    "invalid_argument: bossbar player id \
                     must be an integer")?),
            };
            match (name, id) {
                (Some(n), Some(id)) => {
                    if let Ok(resolved) = by_id(id) {
                        if !resolved
                            .eq_ignore_ascii_case(n.trim())
                        {
                            return Err(format!(
                                "invalid_argument: bossbar \
                                 player name {:?} and id {} \
                                 disagree (id is {:?})",
                                n.trim(), id, resolved));
                        }
                    }
                    by_name(&n)
                }
                (Some(n), None) => by_name(&n),
                (None, Some(id)) => by_id(id),
                (None, None) => Err(
                    "invalid_argument: bossbar player needs \
                     name or id".into()),
            }
        }
        _ => Err(
            "invalid_argument: bossbar player must be a name, \
             id, or {name}/{id}"
                .into()),
    }
}

/// Parse the audience argument: outer `None` = omitted (keep
/// the previous audience), `Some(None)` = everyone
/// (`player: null`), `Some(Some(names))` = exactly these
/// players (`players: []` = nobody).
fn bossbar_parse_audience(
    args: &Json,
    snapshot: &Json,
) -> Result<Option<Option<Vec<String>>>, String> {
    if args.get("player").is_some()
        && args.get("players").is_some()
    {
        return Err(
            "invalid_argument: bossbar player and players are \
             mutually exclusive"
                .into());
    }
    if let Some(list) = args.get("players") {
        let list = list.as_array().ok_or(
            "invalid_argument: bossbar players must be an array",
        )?;
        if list.len() > MAX_BOSSBAR_AUDIENCE {
            return Err(format!(
                "invalid_argument: bossbar players > {}",
                MAX_BOSSBAR_AUDIENCE));
        }
        let mut names: Vec<String> = Vec::new();
        for entry in list {
            let name = bossbar_resolve_player(snapshot, entry)?;
            if !names
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&name))
            {
                names.push(name);
            }
        }
        return Ok(Some(Some(names)));
    }
    match args.get("player") {
        None => Ok(None),
        Some(Json::Null) => Ok(Some(None)),
        Some(v) => Ok(Some(Some(vec![bossbar_resolve_player(
            snapshot, v)?]))),
    }
}

impl Manifest {
    /// This Bedrock manifest as the upstream `mod_api::PackageInfo`
    /// record. Server-side code package; a subprocess runtime has
    /// no vocab equivalent (`runtime()` is `None`, honestly, not
    /// Native). Manifest license/homepage/issues/icon are not
    /// Bedrock manifest fields and stay empty/`None`, never invented.
    pub fn to_velors_package(&self) -> mod_api::PackageInfo {
        use mod_api::{
            DependencyKind, DependencyOrder, PackageDependency,
            PackageDetails, PackageInfo, PackageKind, PackageRuntime,
            PropertyValue, Side,
        };
        let runtime = match self.runtime_kind.as_str() {
            "native" => Some(PackageRuntime::Native),
            "wasm" => Some(PackageRuntime::Wasm),
            _ => None,
        };
        let dependencies = self
            .dependencies
            .iter()
            .map(|(id, required)| {
                PackageDependency::new(
                    id.clone(),
                    String::new(),
                    if *required {
                        DependencyKind::Required
                    } else {
                        DependencyKind::Optional
                    },
                    DependencyOrder::After,
                    Side::Server,
                    None,
                    None,
                )
            })
            .collect();
        let mut properties = std::collections::BTreeMap::new();
        properties.insert(
            "api".to_string(),
            PropertyValue::String(self.api.clone()),
        );
        properties.insert(
            "load".to_string(),
            PropertyValue::String(self.load.clone()),
        );
        properties.insert(
            "runtime_kind".to_string(),
            PropertyValue::String(self.runtime_kind.clone()),
        );
        // PackageDetails is #[non_exhaustive] upstream: build via
        // Default + field assignment, not a struct literal.
        let mut details = PackageDetails::default();
        details.name = self.name.clone();
        details.description = self.description.clone();
        details.authors = self.authors.clone();
        details.runtime = runtime;
        details.properties = properties;
        PackageInfo::new(
            self.id.clone(),
            self.version.clone(),
            PackageKind::Code,
            Side::Server,
            vec![self.id.clone()],
            dependencies,
        )
        .with_details(details)
    }
}

// ---------------------------------------------------------------------------
// Event bus types
// ---------------------------------------------------------------------------

/// Bukkit/Paper priority order: lowest runs first, highest last
/// (wins), monitor observes the final result and cannot mutate.
/// Numeric strings "0".."5" and earliest/latest are accepted so
/// every SDK surface means the same thing.
pub fn priority_rank(p: &str) -> u8 {
    match p.trim().to_lowercase().as_str() {
        "lowest" | "earliest" | "0" => 0,
        "low" | "1" => 1,
        "normal" | "medium" | "2" => 2,
        "high" | "3" => 3,
        "highest" | "latest" | "4" => 4,
        "monitor" | "5" => 5,
        _ => 2,
    }
}

pub fn priority_name(rank: u8) -> &'static str {
    match rank {
        0 => "lowest", 1 => "low", 3 => "high",
        4 => "highest", 5 => "monitor", _ => "normal",
    }
}

/// One builtin event in the canonical catalog. `wired` = server.rs
/// already fires it today; `wiring` is the exact integrator hook
/// for the rest (also in docs/PLUGINS.md + PARALLEL_NOTES 072).
/// Payloads always carry `_event`, `_phase`, `cancelled` plus the
/// fields named in `payload`; only `mutable` fields (+ `cancelled`
/// when `cancellable`) may be changed by before-handlers — every
/// other field is restored after each handler, so a plugin cannot
/// rewrite the player/entity record the server passed in.
#[derive(Clone, Copy, Debug)]
pub struct EventDef {
    pub name: &'static str,
    pub category: &'static str,
    /// "before" | "after" | "before|after"
    pub phases: &'static str,
    pub cancellable: bool,
    pub mutable: &'static [&'static str],
    pub payload: &'static str,
    /// Paper/Bukkit + PocketMine-MP equivalents.
    pub equivalent: &'static str,
    pub wired: bool,
    pub wiring: &'static str,
}

const fn ev(
    name: &'static str, category: &'static str, phases: &'static str,
    cancellable: bool, mutable: &'static [&'static str],
    payload: &'static str, equivalent: &'static str, wired: bool,
    wiring: &'static str,
) -> EventDef {
    EventDef { name, category, phases, cancellable, mutable, payload,
               equivalent, wired, wiring }
}

/// Canonical event catalog (Paper + PocketMine + Pumpkin audit,
/// 072). Names are `category.action`; Paper class names and
/// PocketMine names resolve through [`normalize_event_name`].
/// Registering a name outside the catalog is a custom event: it
/// only fires via `events.fire_custom` (which refuses builtin
/// names, so plugins cannot spoof e.g. `player.join`).
pub const EVENT_CATALOG: &[EventDef] = &[
    // -- player -------------------------------------------------
    ev("player.pre_login","player","before",true,&["kick_message"],
       "player{name,uuid,address}, kick_message",
       "AsyncPlayerPreLoginEvent / PlayerPreLoginEvent",true,
       "WIRED(before only) server.rs handle_login before accept; cancelled=kick; after phase NOT fired yet"),
    ev("player.login","player","before|after",true,&["kick_message"],
       "player, kick_message","PlayerLoginEvent",true,
       "WIRED(after only) server.rs handle_login after pre_login passes, before spawn packets; before phase NOT fired yet, so cancel/kick_message rewrite NOT honoured today (use player.pre_login to kick)"),
    ev("player.join","player","before|after",true,&["join_message"],
       "player, join_message","PlayerJoinEvent",true,
       "WIRED server.rs spawn path; before cancelled=kick, after observe"),
    ev("player.quit","player","after",false,&["quit_message"],
       "player, reason, quit_message","PlayerQuitEvent",true,
       "WIRED server.rs disconnect; after only (quit_message advisory until broadcast hook reads it)"),
    ev("player.kick","player","before|after",true,&["reason","kick_message"],
       "player, reason, kick_message, source","PlayerKickEvent",true,
       "WIRED server.rs disconnect()/kick paths + apply_plugin_action player.kick before+after: cancelled=do not disconnect (except shutdown)"),
    ev("player.chat","player","before|after",true,&["message","format","recipients"],
       "player, message, format, recipients","AsyncChatEvent/AsyncPlayerChatEvent / PlayerChatEvent",true,
       "WIRED server.rs handle_chat; message rewrite + cancelled honoured"),
    ev("player.command","player","before|after",true,&["command"],
       "player, command","PlayerCommandPreprocessEvent / PlayerCommandPreprocessEvent",true,
       "WIRED server.rs handle_command_request before+after; cancelled=do not run, command rewrite"),
    ev("player.move","player","before|after",true,&["to_position"],
       "player, from_position, to_position, on_ground","PlayerMoveEvent / PlayerMoveEvent",true,
       "WIRED(before only) server.rs handle_move/handle_auth_input: gate has_listeners (hot path), fires when block coords change, cancelled=snap back to from (teleport packet), to_position rewrite=redirect; after phase NOT fired yet"),
    ev("player.teleport","player","before|after",true,&["to_position","cause"],
       "player, from_position, to_position, cause","PlayerTeleportEvent / EntityTeleportEvent",true,
       "WIRED server.rs teleport() + portal travel + apply_plugin_action player.teleport before+after: cancelled=stay, to_position rewrite=retarget"),
    ev("player.dimension_change","player","before|after",true,&["to_dimension","to_position"],
       "player, from_dimension, to_dimension, to_position","PlayerChangedWorldEvent / PlayerDimensionChangeEvent",true,
       "WIRED server.rs change_dimension/travel_*_portal before dimension packets (cancelled=abort travel; stagger heavy packets, black-screen rule) + plugins.rs snapshot dimension diff after (from_dimension/to_dimension/to_position, source=snapshot; first sighting, missing/out-of-range dimension and brief double-hops between refreshes fire nothing/coalesce; cause is NOT in the snapshot payload)"),
    ev("player.gamemode_change","player","before|after",true,&["gamemode"],
       "player, from_gamemode, gamemode, cause","PlayerGameModeChangeEvent / PlayerGameModeChangeEvent",true,
       "WIRED server.rs set_gamemode + apply_plugin_action player.set_gamemode before+after; cancelled=keep old mode, gamemode rewrite"),
    ev("player.death","player","before|after",true,
       &["death_message","keep_inventory","keep_level","drops","xp_drop"],
       "player, cause, killer, death_message, keep_inventory, keep_level, drops, xp_drop",
       "PlayerDeathEvent / PlayerDeathEvent",true,
       "WIRED server.rs kill_player before+after; cancelled=survive, honour keep_*/drops/death_message"),
    ev("player.respawn","player","before|after",true,&["position","dimension"],
       "player, position, dimension, bed_spawn","PlayerRespawnEvent / PlayerRespawnEvent",true,
       "WIRED(after only) server.rs handle_respawn; before phase NOT fired yet, so position/dimension rewrite and cancel NOT honoured today"),
    ev("player.interact","player","before|after",true,&["item"],
       "player, action, block, position, face, item, hand",
       "PlayerInteractEvent / PlayerInteractEvent",true,
       "WIRED(before only) server.rs interact_block/try_hand_block/handle_block_action (use + attack air/block): cancelled=no interaction; gate has_listeners; after phase NOT fired yet"),
    ev("player.interact_entity","player","before|after",true,&[],
       "player, entity, position, hand","PlayerInteractEntityEvent / PlayerInteractEntityEvent",true,
       "WIRED(before only) server.rs interact_mob (trade/mount/feed/shear/leash entry); cancelled=no interact; after phase NOT fired yet"),
    ev("player.item_use","player","before|after",true,&["item"],
       "player, item, hand","PlayerItemConsumeEvent(pre)/PlayerUseItemEvent",true,
       "WIRED(before only) server.rs use_item_air/handle_use_item_data start; cancelled=do not start use; after phase NOT fired yet"),
    ev("player.item_consume","player","before|after",true,&["item"],
       "player, item","PlayerItemConsumeEvent / PlayerItemConsumeEvent",true,
       "WIRED(before only) server.rs complete_eating + potion drink finish; cancelled=no effect, item kept; after phase NOT fired yet"),
    ev("player.item_drop","player","before|after",true,&["item","count"],
       "player, item, count","PlayerDropItemEvent / PlayerDropItemEvent",true,
       "WIRED(after only) server.rs drop_item (Q + inventory drop); before phase NOT fired yet, so cancel/item/count rewrite NOT honoured today"),
    ev("player.item_pickup","player","before|after",true,&["count"],
       "player, item, count, entity_id","EntityPickupItemEvent / EntityItemPickupEvent",true,
       "WIRED(after only) server.rs try_pickup_item after merge into inventory; before phase NOT fired yet, so cancel/count rewrite NOT honoured today"),
    ev("player.held_item_change","player","before|after",true,&["slot"],
       "player, from_slot, slot","PlayerItemHeldEvent / PlayerItemHeldEvent",true,
       "WIRED server.rs set_selected_slot (MobEquipment packet) before+after; cancelled=resync old slot"),
    ev("player.bed_enter","player","before|after",true,&[],
       "player, position","PlayerBedEnterEvent",true,
       "WIRED server.rs bed interact before begin_sleep (cancelled=no sleep; respawn point already set) + after; plugins.rs snapshot pose.sleeping edge also fires after, duplicate-after guard delivers one (server wrapper snapshots first, so the snapshot payload may win until claim_server_after is justified)"),
    ev("player.bed_leave","player","after",false,&[],
       "player, position","PlayerBedLeaveEvent",true,
       "WIRED(after only) server.rs wake_player + damage wake (position=bed, reason) and plugins.rs snapshot pose.sleeping edge for wake causes outside those funnels; duplicate-after guard delivers one per wake"),
    ev("player.sneak_toggle","player","before|after",true,&["sneaking"],
       "player, sneaking","PlayerToggleSneakEvent / PlayerToggleSneakEvent",true,
       "WIRED server.rs handle_auth_input sneak edge before+after (cancelled/rewrite back restores old state + resync); plugins.rs snapshot pose.sneaking edge also fires after, duplicate-after guard delivers one"),
    ev("player.sprint_toggle","player","before|after",true,&["sprinting"],
       "player, sprinting","PlayerToggleSprintEvent / PlayerToggleSprintEvent",true,
       "WIRED server.rs handle_auth_input sprint edge before+after (cancelled/rewrite back restores old state + resync); plugins.rs snapshot pose.sprinting edge also fires after, duplicate-after guard delivers one"),
    ev("player.flight_toggle","player","before|after",true,&["flying"],
       "player, flying","PlayerToggleFlightEvent / PlayerToggleFlightEvent",true,
       "WIRED server.rs set_flying after flight_allowed gate, before assign; cancelled/flying rewrite to current state=keep state + resend abilities; after with final state"),
    ev("player.exp_change","player","before|after",true,&["amount"],
       "player, amount","PlayerExpChangeEvent / PlayerExperienceChangeEvent",true,
       "WIRED plugins.rs player.add_xp host call (amount/value XP points only; level-form add_xp before NOT fired) + snapshot xp_total diff after (orb/command/enchant/death-reset gains and losses, amount=observed delta, cause NOT in the snapshot payload, brief gain+spend between refreshes coalesces, duplicate-after guard delivers one vs the host-call after); amount rewrite + cancelled honoured at the host-call gate only, natural before NOT fired, host-call after=queued not yet applied"),
    ev("player.level_change","player","after",false,&[],
       "player, old_level, new_level","PlayerLevelChangeEvent",true,
       "WIRED(after only) plugins.rs set_snapshot xp_level diff (player_json_full feed; covers orb/command/plugin gains once the snapshot refreshes, intermediate levels between snapshots coalesce, join/restore first sighting NOT fired); a direct server.rs xp funnel hook is NOT fired yet"),
    ev("player.food_change","player","before|after",true,&["food","saturation"],
       "player, food, saturation, cause","FoodLevelChangeEvent / PlayerExhaustionEvent",true,
       "WIRED plugins.rs player.set_food + player.set_saturation host calls + snapshot food/saturation diff after (eating/survival/respawn changes, cause=snapshot, food is the rounded hunger the record carries, brief changes between refreshes coalesce, duplicate-after guard delivers one vs the host-call after); food/saturation rewrite + cancelled honoured at the host-call gates only, natural before NOT fired, host-call after=queued"),
    ev("player.fish","player","before|after",true,&["catch","xp"],
       "player, state, catch, xp, hook_position","PlayerFishEvent",true,
       "WIRED server.rs reel_fishing after loot roll, before spawn; cancelled=no catch (hook removal + rod damage still happen), catch rewrite honoured when it names an item, xp rewrite NOT honoured yet"),
    ev("player.enchant","player","before|after",true,&["enchants","cost"],
       "player, item, enchants, cost, position","EnchantItemEvent",true,
       "WIRED server.rs handle_station_request enchanting arm before consume/deduct; cancelled=no enchant + resync, cost rewrite honoured, enchants rewrite NOT honoured yet"),
    ev("player.trade","player","before|after",true,&["result","cost"],
       "player, villager, result, cost","VillagerTradeEvent/PlayerTradeEvent",true,
       "WIRED server.rs execute_trade_for after can_pay, before execute_trade; cancelled=refuse trade, result/cost rewrites NOT honoured yet (v1 cancel-only)"),
    ev("player.sign_edit","player","before|after",true,&["lines"],
       "player, position, lines, side","SignChangeEvent / SignChangeEvent",false,
       "server.rs sign block-actor update packet handler; lines rewrite (filter), cancelled=keep old text"),
    ev("player.book_edit","player","before|after",true,&["title","pages"],
       "player, item, title, pages, signing","PlayerEditBookEvent",false,
       "server.rs book edit packet handler; cancelled=discard edit"),
    ev("player.bucket_fill","player","before|after",true,&["item"],
       "player, block, position, item","PlayerBucketFillEvent",true,
       "WIRED server.rs try_item_on_block BucketFill arm + try_cauldron fill arm before set_block/replace_held; cancelled=no fill, item rewrite honoured at the item-on-block site only"),
    ev("player.bucket_empty","player","before|after",true,&["block"],
       "player, block, position, item","PlayerBucketEmptyEvent",true,
       "WIRED server.rs BucketEmpty/mob-bucket arm + fluid placement + try_cauldron empty arm before place/replace_held; cancelled=no place, block rewrite honoured at the mob-bucket site only"),
    ev("player.portal","player","before|after",true,&["to_position","to_dimension"],
       "player, from_position, to_position, to_dimension, portal_type","PlayerPortalEvent",true,
       "WIRED server.rs gate_portal before change_dimension (fires before player.dimension_change, sends no packets so heavy-packet stagger is untouched); cancelled=stay + portal cooldown, to_position/to_dimension rewrites honoured (dimension clamped 0..=2); after via fire_portal_after"),
    ev("player.animation","player","before|after",true,&["animation"],
       "player, animation","PlayerAnimationEvent / PlayerAnimationEvent",true,
       "WIRED(before only) server.rs swing_arm + animate packet + plugins.rs player.play_animation host call (cancelled=do not queue/broadcast, animation rewrite honoured at the host-call site when revalidated as a known animation); after phase NOT fired yet"),
    ev("player.velocity","player","before|after",true,&["velocity"],
       "player, velocity, cause","PlayerVelocityEvent",true,
       "WIRED plugins.rs player.set_velocity host call; velocity rewrite (clamped +-100) + cancelled honoured before queueing, after=queued; knockback_player path NOT fired yet"),
    ev("player.resource_pack_status","player","after",false,&[],
       "player, status, pack_id","PlayerResourcePackStatusEvent / PlayerResourcePackResponseEvent",true,
       "WIRED(after only) server.rs resource-pack response dispatch after the status match (pack_id=null, no packs served; never delays send_pre_spawn/heavy stagger)"),
    ev("player.input","player","after",false,&[],
       "player, input_flags","PlayerInputEvent (PocketMine)",false,
       "server.rs handle_auth_input after apply; after-only, gate has_listeners (per-tick hot path)"),
    // -- block --------------------------------------------------
    ev("block.break","block","before|after",true,&["drop_items","xp_drop"],
       "player, block, position, dimension, drop_items, xp_drop, tool",
       "BlockBreakEvent / BlockBreakEvent",true,
       "WIRED server.rs break_block; cancelled + drop_items honoured"),
    ev("block.place","block","before|after",true,&["block"],
       "player, block, position, dimension, against, face, item",
       "BlockPlaceEvent / BlockPlaceEvent",true,
       "WIRED server.rs place path before+after; cancelled honoured, block rewrite NOT honoured yet (integrator TODO)"),
    ev("block.damage","block","before|after",true,&["progress"],
       "player, block, position, progress","BlockDamageEvent / BlockDamageEvent",true,
       "WIRED server.rs attack_block start only (progress 0, never per tick); cancelled=stop_break + crack resync, progress rewrite clamped 0..1 as initial progress; after with final progress"),
    ev("block.interact","block","before|after",true,&[],
       "player, block, position, face, item","PlayerInteractEvent(block) / PlayerInteractEvent",true,
       "WIRED(after only) server.rs interact_block entry (doors/buttons/containers); cannot cancel today (before phase NOT fired; player.interact before can). Fires alongside player.interact"),
    ev("block.form","block","before|after",true,&["block"],
       "block, position, dimension, cause","BlockFormEvent",false,
       "server.rs tick_weather_cycle snow/ice + concrete powder water; cancelled=no form"),
    ev("block.fade","block","before|after",true,&[],
       "block, position, dimension","BlockFadeEvent",false,
       "server.rs ice/snow melt in tick_block_engines; cancelled=keep block"),
    ev("block.grow","block","before|after",true,&["block"],
       "block, position, dimension, cause","BlockGrowEvent / BlockGrowEvent",false,
       "server.rs crop/sapling growth + grow_tree_at; cancelled=no growth"),
    ev("block.spread","block","before|after",true,&["block"],
       "block, source, position, dimension","BlockSpreadEvent / BlockSpreadEvent",false,
       "server.rs grass/mycelium/fire spread in block tick; cancelled=no spread"),
    ev("block.burn","block","before|after",true,&[],
       "block, position, dimension","BlockBurnEvent",false,
       "server.rs fire tick destroying block; cancelled=block survives"),
    ev("block.ignite","block","before|after",true,&["cause"],
       "block, position, dimension, cause, player","BlockIgniteEvent",false,
       "server.rs try_ignite_portal/fire aspect/lava ignite; cancelled=no fire"),
    ev("block.explode","block","before|after",true,&["blocks","yield"],
       "block, position, dimension, blocks, yield","BlockExplodeEvent / BlockExplodeEvent",false,
       "server.rs explode() for bed/anchor/respawn explosion; blocks rewrite=protected set, cancelled=no block damage"),
    ev("block.piston_extend","block","before|after",true,&["blocks"],
       "position, direction, blocks, dimension","BlockPistonExtendEvent",false,
       "redstone.rs piston push via server.rs tick_block_engines; cancelled=piston stalls"),
    ev("block.piston_retract","block","before|after",true,&["blocks"],
       "position, direction, blocks, dimension","BlockPistonRetractEvent",false,
       "redstone.rs piston pull (sticky) via server.rs; cancelled=stall"),
    ev("block.dispense","block","before|after",true,&["item"],
       "block, position, item, velocity","BlockDispenseEvent",true,
       "WIRED(after only) server.rs dispense_from after dispense_one committed; before phase NOT fired yet, so cancel/item rewrite NOT honoured today (needs containers.rs peek-then-commit)"),
    ev("block.redstone_change","block","before|after",true,&["new_current"],
       "block, position, old_current, new_current","BlockRedstoneEvent",false,
       "redstone.rs power change notify via server.rs; new_current rewrite; gate has_listeners (hot)"),
    ev("block.leaves_decay","block","before|after",true,&[],
       "block, position, dimension","LeavesDecayEvent",false,
       "server.rs leaf decay in block tick; cancelled=keep leaves"),
    ev("block.fertilize","block","before|after",true,&[],
       "player, block, position, item","BlockFertilizeEvent",true,
       "WIRED server.rs bonemeal arm in try_item_on_block before bonemeal_use (pass targets never fire); cancelled=no growth, item kept"),
    ev("block.fluid_flow","block","before|after",true,&["block"],
       "block, from_position, to_position, dimension","BlockFromToEvent / LiquidFlowEvent",false,
       "server.rs fluid tick; cancelled=no flow; gate has_listeners (very hot)"),
    ev("block.physics","block","before|after",true,&[],
       "block, position, dimension","BlockPhysicsEvent",false,
       "server.rs notify_block_changed gravity/support checks; cancelled=skip physics; gate has_listeners (very hot)"),
    ev("block.drop_item","block","before|after",true,&["drops"],
       "block, position, dimension, drops, player","BlockDropItemEvent",true,
       "WIRED server.rs break_block drop loop (full list known, after block.break before, before spawning); cancelled=no drops, drops rewrite=item names at count 1 each (unchanged list keeps original counts); other drop sources NOT fired yet"),
    ev("block.container_open","block","before|after",true,&[],
       "player, block, position, container_type","InventoryOpenEvent(container)",true,
       "WIRED(after only) server.rs open_container; cannot cancel today (before phase NOT fired; inventory.open before can)"),
    // -- entity -------------------------------------------------
    ev("entity.spawn","entity","before|after",true,&["position","entity_type"],
       "entity, entity_type, position, dimension, reason",
       "EntitySpawnEvent/CreatureSpawnEvent / EntitySpawnEvent",true,
       "WIRED server.rs spawn_mob; cancelled honoured"),
    ev("entity.despawn","entity","before|after",true,&["reason"],
       "entity, reason","EntityRemoveEvent / EntityDespawnEvent",true,
       "WIRED server.rs remove_mob/despawn tick after + plugins.rs entity.remove host call before (cancelled=do not queue removal; known-player ids queue ungated as the applier refuses them; reason rewrite rides the queued action but the applier does NOT honour it yet); natural despawn before phase NOT fired yet"),
    ev("entity.death","entity","before|after",true,&["drops","xp_drop"],
       "entity, cause, killer, drops, xp_drop","EntityDeathEvent / EntityDeathEvent",true,
       "WIRED(after only) server.rs mob death; before phase NOT fired yet, so cancel/drops/xp_drop rewrite NOT honoured today"),
    ev("entity.damage","entity","before|after",true,&["amount","cause"],
       "entity, player, amount, cause, damager, projectile",
       "EntityDamageByEntityEvent/EntityDamageEvent / EntityDamageEvent",true,
       "WIRED server.rs player_attack_mob + damage_player before+after (player-involved damage only); mob-on-mob damage NOT fired yet (needs event queue out of mob tick)"),
    ev("entity.regain_health","entity","before|after",true,&["amount"],
       "entity, amount, cause","EntityRegainHealthEvent / EntityRegainHealthEvent",true,
       "WIRED plugins.rs entity.heal host call; amount rewrite + cancelled honoured before queueing, after=queued; regen/natural heal paths NOT fired yet"),
    ev("entity.target","entity","before|after",true,&["target"],
       "entity, target, cause","EntityTargetEvent / EntityTargetEvent",false,
       "entities.rs AI target acquire -> server.rs event queue; cancelled=no aggro, target rewrite"),
    ev("entity.teleport","entity","before|after",true,&["to_position"],
       "entity, from_position, to_position, cause","EntityTeleportEvent / EntityTeleportEvent",true,
       "WIRED plugins.rs entity.teleport host call (skipped for a snapshot-known player id, whose entity.* action server.rs refuses); to_position rewrite + cancelled honoured before queueing, after=queued; enderman/chorus/portal mob teleports NOT fired yet"),
    ev("entity.portal","entity","before|after",true,&["to_position","to_dimension"],
       "entity, from_position, to_position, to_dimension","EntityPortalEvent",false,
       "server.rs tick_portals for mobs/items; cancelled=stay"),
    ev("entity.explode","entity","before|after",true,&["blocks","yield","radius"],
       "entity, position, dimension, blocks, radius, yield",
       "EntityExplodeEvent / EntityExplodeEvent",false,
       "server.rs explode()/prime_tnt detonation; blocks rewrite, cancelled=no block damage"),
    ev("entity.projectile_launch","entity","before|after",true,&["velocity","projectile_type"],
       "entity, shooter, projectile_type, velocity","ProjectileLaunchEvent / ProjectileLaunchEvent",true,
       "WIRED server.rs throw_projectile (player-thrown) + mob/dispenser SpawnProjectile site before push; cancelled=no launch (sentinel id 0, callers audited), velocity/projectile_type rewrites honoured at the player site"),
    ev("entity.projectile_hit","entity","before|after",true,&[],
       "entity, shooter, hit_entity, hit_block, position","ProjectileHitEvent / ProjectileHitEvent",false,
       "server.rs projectile collision in tick_entities; cancelled=no hit effect"),
    ev("entity.shoot_bow","entity","before|after",true,&["force","arrow"],
       "entity, bow, arrow, force","EntityShootBowEvent",true,
       "WIRED server.rs release_item bow arm (crossbow excluded) before arrow consumption/throw_projectile; cancelled=arrow kept, force rewrite clamped 0..1, arrow rewrite NOT honoured yet"),
    ev("entity.tame","entity","before|after",true,&["owner"],
       "entity, owner, player","EntityTameEvent",true,
       "WIRED(after only) server.rs interact_mob owner pre/post diff; before phase NOT fired yet, so cancel/owner rewrite NOT honoured today (decision inside entities::interact_mob, needs entities gate channel)"),
    ev("entity.breed","entity","before|after",true,&["baby"],
       "entity, mother, father, breeder, baby, xp","EntityBreedEvent",false,
       "entities.rs breeding -> server.rs spawn baby; cancelled=no baby"),
    ev("entity.transform","entity","before|after",true,&[],
       "entity, from_type, to_type, cause","EntityTransformEvent",false,
       "server.rs convert_mob (zombify/cure/lightning); cancelled=no convert"),
    ev("entity.potion_effect","entity","before|after",true,&["effect","duration","amplifier"],
       "entity, effect, duration, amplifier, cause, action",
       "EntityPotionEffectEvent / EntityEffectEvent",true,
       "WIRED plugins.rs player/entity add_effect+remove_effect and player.clear_effects host calls (entity.* skipped for a snapshot-known player id); effect/duration/amplifier rewrite + cancelled honoured before queueing (clear: effect rewrite NOT honoured), after=queued; natural apply_potion_effect paths NOT fired yet"),
    ev("entity.combust","entity","before|after",true,&["duration"],
       "entity, duration, cause","EntityCombustEvent",true,
       "WIRED server.rs ignite_player funnel (players only, gate only when the burn would extend; duration rewrite clamped, cancelled=no ignite) + after; plugins.rs snapshot on_fire edge also fires after, duplicate-after guard delivers one; mob ignition NOT fired yet (entities.rs fire_ticks, X class)"),
    ev("entity.mount","entity","before|after",true,&[],
       "entity, vehicle, player","EntityMountEvent / EntityMountEvent",true,
       "WIRED(after only) server.rs mount_vehicle; before phase NOT fired yet, so cancel NOT honoured today"),
    ev("entity.dismount","entity","before|after",true,&[],
       "entity, vehicle, player","EntityDismountEvent",true,
       "WIRED(after only) server.rs dismount_vehicle; before phase NOT fired yet, so cancel NOT honoured today"),
    ev("entity.leash","entity","before|after",true,&[],
       "entity, holder, player","PlayerLeashEntityEvent",true,
       "WIRED(after only) server.rs interact_mob leashed_by pre/post diff; before phase NOT fired yet, so cancel NOT honoured today (decision inside entities::interact_mob, needs entities gate channel)"),
    ev("entity.unleash","entity","before|after",true,&["reason"],
       "entity, holder, reason","EntityUnleashEvent",true,
       "WIRED(after only) server.rs interact_mob detach diff (reason=interact); before phase NOT fired yet, so cancel/reason rewrite NOT honoured today; tick leash-break + death detach paths NOT fired yet (needs entities channel)"),
    ev("entity.pickup_item","entity","before|after",true,&["count"],
       "entity, item, count","EntityPickupItemEvent",false,
       "server.rs mob pickup (zombie/villager) in tick_entities; cancelled=leave item"),
    ev("entity.drop_item","entity","before|after",true,&["item","count"],
       "entity, item, count, cause","EntityDropItemEvent",false,
       "server.rs mob death/held drop paths; cancelled=no drop"),
    ev("entity.interact","entity","before|after",true,&[],
       "entity, player, item","PlayerInteractEntityEvent / EntityInteractEvent",false,
       "server.rs interact_mob entry; mirror of player.interact_entity from entity side"),
    ev("entity.villager_trade","entity","before|after",true,&["result"],
       "entity, player, result, cost","VillagerAcquireTradeEvent/TradeSelectEvent",false,
       "server.rs execute_trade_for (entity side of player.trade); cancelled=refuse"),
    ev("entity.villager_profession","entity","before|after",true,&["profession"],
       "entity, profession, position","VillagerCareerChangeEvent",false,
       "entities.rs profession claim/loss -> server.rs queue; cancelled=keep profession"),
    ev("entity.raid","entity","before|after",true,&["wave"],
       "position, dimension, wave, state","RaidTriggerEvent/RaidSpawnWaveEvent",false,
       "server.rs tick_raids start/wave; cancelled=skip wave/raid"),
    ev("entity.lightning","entity","before|after",true,&["position"],
       "position, dimension, cause","LightningStrikeEvent",true,
       "WIRED plugins.rs world.strike_lightning host call; position rewrite + cancelled honoured before queueing, after=queued not yet applied; weather/channeling natural strikes NOT fired yet"),
    // -- inventory ----------------------------------------------
    ev("inventory.click","inventory","before|after",true,&["result_item"],
       "player, slot, item, cursor, result_item, action, container_type, raw",
       "InventoryClickEvent / InventoryTransactionEvent",true,
       "WIRED(before only) server.rs handle_inventory_transaction/item_stack_request; cancelled=resync; after phase NOT fired yet and slot/item/cursor not yet decoded into payload"),
    ev("inventory.drag","inventory","before|after",true,&[],
       "player, slots, item, container_type","InventoryDragEvent",false,
       "server.rs stack-request drag handling; cancelled=resync inventory"),
    ev("inventory.open","inventory","before|after",true,&[],
       "player, container_type, position, title","InventoryOpenEvent / InventoryOpenEvent",true,
       "WIRED(before only) server.rs open_container/open_main_inventory/open_trade; cancelled=do not open; after phase NOT fired yet"),
    ev("inventory.close","inventory","after",false,&[],
       "player, container_type, position","InventoryCloseEvent / InventoryCloseEvent",true,
       "WIRED(after only) server.rs handle_container_close/close_current_window after close"),
    ev("inventory.craft","inventory","before|after",true,&["result","count"],
       "player, result, count, recipe, grid","CraftItemEvent / CraftItemEvent",true,
       "WIRED server.rs take_result_output crafting arm (src 14), once per take before the repeat loop; cancelled=no craft, count rewrite clamped 0..64, result rewrite NOT honoured yet; after with delivered count"),
    ev("inventory.prepare_craft","inventory","after",false,&["result"],
       "player, result, grid","PrepareItemCraftEvent",true,
       "WIRED(after only) server.rs set_craft_grid_cell grid-change site; result advisory (rewrite NOT honoured, after-only)"),
    ev("inventory.smelt","inventory","before|after",true,&["result","xp"],
       "position, input, result, xp, dimension","FurnaceSmeltEvent",false,
       "server.rs tick_containers furnace finish; cancelled=stall, result rewrite"),
    ev("inventory.brew","inventory","before|after",true,&["results"],
       "position, ingredient, results, dimension","BrewEvent",false,
       "server.rs tick_containers brewing finish; cancelled=no brew"),
    ev("inventory.anvil","inventory","before|after",true,&["result","cost","rename"],
       "player, result, cost, rename, position","PrepareAnvilEvent",true,
       "WIRED server.rs take_result_output station arm + handle_station_request anvil arm before consume/deduct; cancelled=no output, cost rewrite clamped >=0, result/rename rewrites NOT honoured yet"),
    ev("inventory.grindstone","inventory","before|after",true,&["result","xp"],
       "player, result, xp, position","GrindstoneEvent",true,
       "WIRED server.rs take_result_output station arm + handle_station_request grindstone arm before consume; cancelled=no take, xp rewrite=orbs spawned, result rewrite NOT honoured yet"),
    ev("inventory.smithing","inventory","before|after",true,&["result"],
       "player, result, position","SmithItemEvent",true,
       "WIRED server.rs take_result_output smithing arm (src 5), once per take before consuming inputs; cancelled=no take, result rewrite NOT honoured yet"),
    ev("inventory.move_item","inventory","before|after",true,&["count","item"],
       "from_position, to_position, item, count, cause","InventoryMoveItemEvent / InventoryMoveItemEvent",false,
       "server.rs hopper/dropper transfer in tick_containers; cancelled=no transfer; gate has_listeners"),
    ev("inventory.item_break","inventory","after",false,&[],
       "player, item, slot","PlayerItemBreakEvent",true,
       "WIRED(after only) server.rs damage_held when the held slot empties; armor breakage bypasses damage_held and is NOT fired yet"),
    ev("inventory.item_damage","inventory","before|after",true,&["damage"],
       "player, item, slot, damage","PlayerItemDamageEvent",true,
       "WIRED server.rs damage_held before applying (creative/no-durability held items skip); cancelled=amount 0, damage rewrite clamped >=0 (0=unbreakable)"),
    ev("inventory.armor_change","inventory","before|after",true,&["new_item"],
       "player, slot, old_item, new_item","PlayerArmorChangeEvent",true,
       "WIRED server.rs before at right-click equip + plugin inventory.set_item armor sites only (cancelled=no equip/set + resync; new_item rewrite NOT honoured yet; inventory click/drag/death armor changes have no before phase yet) + after from sync_inventory armor diff (death clears silent) and plugins.rs snapshot armor diff (any cause, slot=36+armor_slot); duplicate-after guard delivers one per slot change"),
    // -- world --------------------------------------------------
    ev("world.load","world","after",false,&[],
       "world, dimension, seed","WorldLoadEvent / WorldLoadEvent",true,
       "WIRED(after only) plugins.rs load_all completion, once per preallocated dimension 0/1/2 (seed/world from snapshot when fed, else null/default) + multiworld: worlds.load host call and server.rs autoload/teleport auto-load of an extra world (world=name, generator, players, main=false); main-world first-chunk load NOT fired"),
    ev("world.unload","world","before|after",true,&[],
       "world, dimension","WorldUnloadEvent / WorldUnloadEvent",true,
       "WIRED multiworld worlds.unload host call (before cancellable=keep loaded; force unload with players queues to server.rs which moves them to the main world, unloads, then fires after) + server.rs force-unload apply; shutdown unload NOT fired"),
    ev("world.save","world","before|after",true,&[],
       "world, dimension, cause","WorldSaveEvent / WorldSaveEvent",true,
       "WIRED plugins.rs server.save host call; cancelled=do not queue the save, after=queued; autosave/save_all_players/shutdown saves NOT fired yet"),
    ev("world.chunk_load","world","after",false,&[],
       "chunk, dimension, new_chunk","ChunkLoadEvent / ChunkLoadEvent",true,
       "WIRED(after only) server.rs materialise_chunk/chunk first generated; after only, gate has_listeners"),
    ev("world.chunk_unload","world","before|after",true,&[],
       "chunk, dimension","ChunkUnloadEvent / ChunkUnloadEvent",false,
       "server.rs chunk eviction; cancelled=keep loaded"),
    ev("world.weather_change","world","before|after",true,&["weather"],
       "weather, previous_weather, dimension","WeatherChangeEvent / WeatherChangeEvent",true,
       "WIRED plugins.rs world.set_weather host call before+after (after=queued; weather rewrite/cancel honoured, then the thunder_change gate may upgrade/downgrade on a thunder edge) + server.rs tick_weather_cycle after for natural changes; natural-cycle before NOT fired yet, so cancel/rewrite NOT honoured there"),
    ev("world.thunder_change","world","before|after",true,&["thundering"],
       "thundering, dimension","ThunderChangeEvent",true,
       "WIRED plugins.rs world.set_weather host call only on a thunder edge vs the snapshot weather (unknown previous weather = NOT fired); thundering rewrite upgrades to thunder / downgrades to rain, cancelled=keep state, after=queued; natural weather cycle NOT fired yet"),
    ev("world.time_skip","world","before|after",true,&["skip_amount","reason"],
       "skip_amount, reason, time_of_day","TimeSkipEvent",true,
       "WIRED plugins.rs world.set_time host call; skip_amount rewrite retargets time_of_day when previous time is in the snapshot (else NOT honoured), cancelled=do not queue, after=queued; sleep/try_skip_night NOT fired yet"),
    ev("world.portal_create","world","before|after",true,&[],
       "position, dimension, portal_type, player","PortalCreateEvent",true,
       "WIRED(after only) server.rs try_ignite_portal success; before phase NOT fired yet, so cancel NOT honoured today"),
    ev("world.structure_grow","world","before|after",true,&[],
       "position, dimension, species, player","StructureGrowEvent",true,
       "WIRED server.rs grow_tree_at entry (bonemeal + sapling callers, player null on sapling path); cancelled=return without growing"),
    ev("world.explosion","world","before|after",true,&["blocks","radius"],
       "position, dimension, blocks, radius, cause","ExplosionPrimeEvent/EntityExplodeEvent",true,
       "WIRED plugins.rs world.create_explosion host call before (cancel=no queue, radius rewrite; blocks rewrite NOT honoured, the block set is unknown before detonation) + server.rs explode() after (any cause, incl. plugin-created); TNT/creeper/natural before NOT fired yet"),
    // -- server / plugin / ui -----------------------------------
    ev("server.load","server","after",false,&[],
       "version, motd","ServerLoadEvent",true,
       "WIRED(after only) plugins.rs load_all completion after all plugins enabled, once (version/motd from snapshot when fed, else null; api_version always present); server.rs run() post-restore/pre-join point NOT fired yet"),
    ev("server.shutdown","server","before|after",false,&["reason"],
       "reason","ServerShutdownEvent (PocketMine)",true,
       "WIRED plugins.rs server.shutdown host call only (not cancellable; reason rewrite rides the queued action but server.rs applier does NOT honour it yet, after=queued); console/process shutdown entry NOT fired yet"),
    ev("server.tick","server","after",false,&[],
       "tick, tps, mspt","ServerTickEvent (Endstone/PocketMine-ish)",true,
       "WIRED(after only) server.rs tick_world end; gate has_listeners (every tick)"),
    ev("server.command","server","before|after",true,&["command"],
       "sender, command, source","ServerCommandEvent / ServerCommandEvent",true,
       "WIRED plugins.rs command.dispatch host call; command rewrite + cancelled honoured before queueing, after=queued; real console_command entry NOT fired yet"),
    ev("server.ping","server","before|after",true,&["motd","max_players","online_players"],
       "address, motd, online_players, max_players, version",
       "ServerListPingEvent / QueryRegenerateEvent",false,
       "raknet.rs unconnected ping reply builder via server.rs callback; motd/count rewrite"),
    ev("server.broadcast","server","before|after",true,&["message","recipients"],
       "message, recipients, source","BroadcastMessageEvent",true,
       "WIRED plugins.rs broadcast host call; message rewrite + cancelled honoured before queueing, recipients rewrite NOT honoured (server.rs broadcast is global), after=queued; internal server.rs broadcast() NOT fired yet"),
    ev("plugin.load","plugin","after",false,&[],
       "plugin","PluginLoadEvent (PocketMine-ish)",true,
       "WIRED plugins.rs load_one success fire_after"),
    ev("plugin.enable","plugin","after",false,&[],
       "plugin","PluginEnableEvent / PluginEnableEvent",true,
       "WIRED plugins.rs enable()"),
    ev("plugin.disable","plugin","after",false,&[],
       "plugin","PluginDisableEvent / PluginDisableEvent",true,
       "WIRED plugins.rs disable()"),
    ev("plugin.reload","plugin","after",false,&[],
       "plugin, rolled_back","(velors) plugin reload",true,
       "WIRED plugins.rs reload()"),
    ev("form.response","form","after",false,&[],
       "player, form_id, response, closed","(Bedrock) ModalFormResponse",true,
       "WIRED plugins.rs handle_form_response, owning plugin \
        only, responder must be the addressed player"),
    ev("permission.grant","permission","after",false,&[],
       "player, node, source","(velors) permission grant",true,
       "WIRED plugins.rs permissions.grant host call after save_grants"),
    ev("permission.revoke","permission","after",false,&[],
       "player, node, source","(velors) permission revoke",true,
       "WIRED plugins.rs permissions.revoke host call after save_grants"),
    ev("service.register","service","after",false,&[],
       "service, plugin, version, priority","ServiceRegisterEvent",true,
       "WIRED plugins.rs services.register success"),
    ev("service.unregister","service","after",false,&[],
       "service, plugin","ServiceUnregisterEvent",true,
       "WIRED plugins.rs cleanup_registrations service drop"),    // -- BH lane19: Paper/PocketMine completeness additions ----
    ev("player.advancement_done","player","after",false,&[],
       "player, advancement","PlayerAdvancementDoneEvent",false,
       "server.rs advancement award path after grant"),
    ev("player.statistic_increment","player","before|after",true,&["amount"],
       "player, statistic, amount, previous_value","PlayerStatisticIncrementEvent",false,
       "server.rs statistic increment paths; cancelled=no increment, amount rewrite"),
    ev("player.recipe_discover","player","before|after",true,&[],
       "player, recipe","PlayerRecipeDiscoverEvent",false,
       "server.rs recipe unlock (craft/pickup) before unlock packet; cancelled=stay locked"),
    ev("player.egg_throw","player","before|after",true,&["num_hatches", "hatching_type"],
       "player, egg, num_hatches, hatching_type","PlayerEggThrowEvent",false,
       "server.rs egg projectile hit in tick_entities; cancelled=no hatch"),
    ev("player.shear_entity","player","before|after",true,&[],
       "player, entity, item","PlayerShearEntityEvent",false,
       "server.rs interact_mob shear entry; cancelled=no shear, item kept"),
    ev("player.riptide","player","before|after",true,&["velocity"],
       "player, item, velocity","PlayerRiptideEvent",false,
       "server.rs trident riptide release; velocity rewrite, cancelled=no launch"),
    ev("player.swap_hand_items","player","before|after",true,&["main_hand", "off_hand"],
       "player, main_hand, off_hand","PlayerSwapHandItemsEvent",true,
       "WIRED(after only) plugins.rs snapshot inventory hand diff (selected-slot stack and offhand stack exchange exactly, both occupied, same selected slot; covers right-click shield/totem equip + manual inventory swaps once the snapshot refreshes); before phase NOT fired yet, so cancel/main_hand/off_hand rewrites NOT honoured today, and empty-hand swaps, identical stacks and double-swaps between refreshes are NOT fired"),
    ev("player.item_mend","player","before|after",true,&["repair_amount"],
       "player, item, repair_amount, xp_orb","PlayerItemMendEvent",false,
       "server.rs xp orb pickup mending path; cancelled=xp to bar instead"),
    ev("player.harvest_block","player","before|after",true,&["items"],
       "player, block, position, items","PlayerHarvestBlockEvent",false,
       "server.rs crop harvest (right-click ripe crop); items rewrite, cancelled=no harvest"),
    ev("player.spawn_change","player","before|after",true,&["spawn_position", "dimension"],
       "player, spawn_position, dimension, cause","PlayerSpawnChangeEvent",false,
       "server.rs bed/anchor spawn set + set_spawn action; cancelled=keep old spawn"),
    ev("player.allow_flight_change","player","before|after",true,&["allowed"],
       "player, allowed, cause","PlayerAllowFlightChangeEvent",false,
       "server.rs gamemode/ability allow-flight edge before abilities packet; cancelled=keep"),
    ev("player.locale_change","player","after",false,&[],
       "player, locale","PlayerLocaleChangeEvent",false,
       "server.rs login/client-settings locale after apply"),
    ev("player.chunk_load","player","after",false,&[],
       "player, chunk, dimension","PlayerChunkLoadEvent",false,
       "server.rs chunk send to player (join/move streaming); after only, gate has_listeners"),
    ev("player.chunk_unload","player","after",false,&[],
       "player, chunk, dimension","PlayerChunkUnloadEvent",false,
       "server.rs chunk forget packet to player; after only, gate has_listeners"),
    ev("player.spectate_entity","player","before|after",true,&["target"],
       "player, target","PlayerStartSpectatingEntityEvent",false,
       "server.rs spectator target set; cancelled=stay free, target rewrite"),
    ev("player.stop_spectating","player","before|after",true,&[],
       "player, target","PlayerStopSpectatingEntityEvent",false,
       "server.rs spectator target clear; cancelled=keep spectating"),
    ev("player.hide_entity","player","before|after",true,&[],
       "player, entity","PlayerHideEntityEvent",false,
       "server.rs per-player entity hide (vanish) before remove packet; cancelled=stay visible"),
    ev("player.show_entity","player","before|after",true,&[],
       "player, entity","PlayerShowEntityEvent",false,
       "server.rs per-player entity show before add packet; cancelled=stay hidden"),
    ev("player.transfer","player","before|after",true,&["address", "port"],
       "player, address, port","PlayerTransferEvent (PocketMine)",false,
       "server.rs transfer packet send (proxy move); cancelled=stay, address/port rewrite"),
    ev("player.creation","player","before|after",true,&["display_name"],
       "player, display_name","PlayerCreationEvent (PocketMine)",false,
       "server.rs handle_login player record creation; display_name rewrite"),
    ev("player.data_save","player","after",false,&[],
       "player","PlayerDataSaveEvent (PocketMine)",false,
       "server.rs save_all_players per-player write after save"),
    ev("player.exhaustion","player","before|after",true,&["amount"],
       "player, amount, cause","PlayerExhaustionEvent (PocketMine)",false,
       "server.rs survival exhaustion add (sprint/jump/damage); amount rewrite"),
    ev("player.armor_stand_manipulate","player","before|after",true,&["item"],
       "player, entity, slot, item","PlayerArmorStandManipulateEvent",false,
       "server.rs interact_mob armor-stand equip/take; cancelled=no swap"),
    ev("block.can_build","block","before|after",true,&["buildable"],
       "player, block, position, buildable","BlockCanBuildEvent",false,
       "server.rs place path buildability check; buildable rewrite (protection plugins)"),
    ev("block.multi_place","block","before|after",true,&["blocks"],
       "player, blocks, position, item","BlockMultiPlaceEvent",false,
       "server.rs bed/door/tall-plant two-block place; cancelled=no part placed"),
    ev("block.cauldron_level_change","block","before|after",true,&["level"],
       "block, position, dimension, level, cause, player","CauldronLevelChangeEvent",false,
       "server.rs try_cauldron fill/drain + rain drip; level rewrite"),
    ev("block.note_play","block","before|after",true,&["note"],
       "block, position, dimension, note, instrument","NotePlayEvent",false,
       "server.rs note block play (interact/redstone); note rewrite, cancelled=silent"),
    ev("block.furnace_burn","block","before|after",true,&["burn_time"],
       "position, dimension, fuel, burn_time","FurnaceBurnEvent",false,
       "server.rs tick_containers furnace fuel consume; burn_time rewrite, cancelled=no burn"),
    ev("block.furnace_extract","block","before|after",true,&["xp"],
       "player, position, dimension, item, xp","FurnaceExtractEvent",false,
       "server.rs furnace result take; xp rewrite, cancelled=no take"),
    ev("block.furnace_start_smelt","block","before|after",true,&["total_cook_time"],
       "position, dimension, input, total_cook_time","FurnaceStartSmeltEvent",false,
       "server.rs tick_containers smelt start; total_cook_time rewrite"),
    ev("block.cook","block","before|after",true,&["result"],
       "position, dimension, input, result","BlockCookEvent",false,
       "server.rs tick_containers cook finish (furnace/campfire/smoker); result rewrite"),
    ev("block.bell_ring","block","before|after",true,&[],
       "block, position, dimension, player, direction","BellRingEvent",false,
       "server.rs bell interact/projectile hit; cancelled=no ring"),
    ev("block.flower_pot_manipulate","block","before|after",true,&["item"],
       "player, block, position, item, placing","PlayerFlowerPotManipulateEvent",false,
       "server.rs flower pot interact; cancelled=no insert/take"),
    ev("block.beacon_effect","block","before|after",true,&["effect", "duration", "amplifier"],
       "block, position, dimension, player, effect, duration, amplifier","BeaconEffectEvent",false,
       "server.rs beacon effect apply tick; effect/duration rewrite"),
    ev("block.sponge_absorb","block","before|after",true,&["blocks"],
       "block, position, dimension, blocks","SpongeAbsorbEvent",false,
       "server.rs sponge place water absorb; blocks rewrite=kept water"),
    ev("block.crafter_craft","block","before|after",true,&["result"],
       "position, dimension, result, recipe","CrafterCraftEvent",false,
       "server.rs crafter redstone craft; result rewrite, cancelled=no craft"),
    ev("block.update","block","before|after",true,&[],
       "block, position, dimension","BlockUpdateEvent (PocketMine)",false,
       "server.rs notify_block_changed entry; cancelled=skip neighbour update; gate has_listeners (very hot)"),
    ev("block.sculk_bloom","block","before|after",true,&[],
       "block, position, dimension, charge","SculkBloomEvent",false,
       "server.rs sculk catalyst bloom; cancelled=no spread"),
    ev("entity.air_change","entity","before|after",true,&["amount"],
       "entity, amount","EntityAirChangeEvent",false,
       "server.rs drowning air tick + air restore; amount rewrite"),
    ev("entity.break_door","entity","before|after",true,&[],
       "entity, block, position, dimension","EntityBreakDoorEvent",false,
       "entities.rs zombie door-break goal -> server.rs queue; cancelled=door holds"),
    ev("entity.change_block","entity","before|after",true,&["block"],
       "entity, block, position, dimension, cause","EntityChangeBlockEvent",false,
       "server.rs mob block change (enderman/ravager/sheep-eat/falling land); block rewrite"),
    ev("entity.dye","entity","before|after",true,&["color"],
       "entity, player, color, item","EntityDyeEvent",false,
       "server.rs interact_mob dye sheep/wolf collar; color rewrite"),
    ev("entity.enter_block","entity","before|after",true,&[],
       "entity, block, position, dimension","EntityEnterBlockEvent",false,
       "server.rs mob enters portal/cobweb/powder-snow block; cancelled=no enter effect"),
    ev("entity.enter_love_mode","entity","before|after",true,&[],
       "entity, player, item","EntityEnterLoveModeEvent",false,
       "server.rs interact_mob feed-to-breed; cancelled=no love mode"),
    ev("entity.exhaustion","entity","before|after",true,&["amount"],
       "entity, amount, cause","EntityExhaustionEvent",false,
       "server.rs entity exhaustion add; amount rewrite"),
    ev("entity.gliding_toggle","entity","before|after",true,&["gliding"],
       "entity, gliding","EntityToggleGlideEvent",true,
       "WIRED(after only) plugins.rs snapshot pose.gliding edge (players only; server.rs plugin_player_record feeds pose.gliding, brief toggles between refreshes coalesce); before phase NOT fired yet, so cancel/gliding rewrite NOT honoured today, and mob glide edges are NOT fired yet"),
    ev("entity.swim_toggle","entity","before|after",true,&["swimming"],
       "entity, swimming","EntityToggleSwimEvent",true,
       "WIRED(after only) plugins.rs snapshot pose.swimming edge (players only; server.rs plugin_player_record feeds pose.swimming, brief toggles between refreshes coalesce); before phase NOT fired yet, so cancel/swimming rewrite NOT honoured today, and mob swim edges are NOT fired yet"),
    ev("entity.horse_jump","entity","before|after",true,&["power"],
       "entity, player, power","HorseJumpEvent",false,
       "server.rs mount jump charge release; power rewrite"),
    ev("entity.item_merge","entity","before|after",true,&[],
       "entity, target, item, count","ItemMergeEvent",false,
       "server.rs dropped-item merge in tick_entities; cancelled=stay separate"),
    ev("entity.item_spawn","entity","before|after",true,&["item", "count"],
       "entity, item, count, position, dimension","ItemSpawnEvent",true,
       "WIRED plugins.rs world.drop_item host call (entity=null until server.rs spawns it); item/count rewrite + cancelled honoured before queueing, after=queued; natural drop_at_block/mob/player drops NOT fired yet"),
    ev("entity.item_despawn","entity","before|after",true,&[],
       "entity, item, count","ItemDespawnEvent",false,
       "server.rs item entity age despawn; cancelled=keep (reset age)"),
    ev("entity.jump","entity","before|after",true,&["velocity"],
       "entity, velocity","EntityJumpEvent",false,
       "server.rs mob/player jump velocity apply; velocity rewrite, cancelled=no jump"),
    ev("entity.knockback","entity","before|after",true,&["velocity"],
       "entity, velocity, cause, damager","EntityKnockbackByEntityEvent",false,
       "server.rs knockback paths (entity side of player.velocity); velocity rewrite"),
    ev("entity.pickup_arrow","entity","before|after",true,&[],
       "entity, arrow, item","PlayerPickupArrowEvent",false,
       "server.rs arrow pickup in try_pickup_item; cancelled=leave arrow"),
    ev("entity.place","entity","before|after",true,&[],
       "entity, player, block, position, face","EntityPlaceEvent",false,
       "server.rs hanging/boat/minecart place; cancelled=no place"),
    ev("entity.resurrect","entity","before|after",true,&[],
       "entity, hand, item","EntityResurrectEvent",false,
       "server.rs totem of undying trigger in damage path; cancelled=die anyway"),
    ev("entity.slime_split","entity","before|after",true,&["count"],
       "entity, count","SlimeSplitEvent",false,
       "server.rs slime/magma death split spawn; count rewrite, cancelled=no split"),
    ev("entity.spell_cast","entity","before|after",true,&["spell"],
       "entity, spell, target","EntitySpellCastEvent",false,
       "entities.rs evoker/illusioner cast -> server.rs queue; cancelled=no cast"),
    ev("entity.villager_replenish_trade","entity","before|after",true,&["result"],
       "entity, result, cost","VillagerReplenishTradeEvent",false,
       "server.rs villager restock tick; cancelled=no restock"),
    ev("entity.creeper_power","entity","before|after",true,&["cause"],
       "entity, cause, lightning","CreeperPowerEvent",false,
       "server.rs lightning creeper charge; cancelled=stay uncharged"),
    ev("entity.pig_lightning","entity","before|after",true,&[],
       "entity, lightning","PigZapEvent",false,
       "server.rs lightning pig->zombified piglin convert; cancelled=stay pig"),
    ev("entity.sheep_regrow_wool","entity","before|after",true,&[],
       "entity","SheepRegrowWoolEvent",false,
       "server.rs sheep grass-eat wool regrow; cancelled=stay sheared"),
    ev("entity.uncollar","entity","before|after",true,&["owner"],
       "entity, owner, player","EntityUncollarEvent",false,
       "server.rs wolf collar remove path; cancelled=keep collar"),
    ev("entity.level_change","entity","before|after",true,&["to_dimension", "to_position"],
       "entity, from_dimension, to_dimension, to_position","EntityLevelChangeEvent (PocketMine)",false,
       "server.rs mob dimension travel (entity side of dimension_change); cancelled=stay"),
    ev("entity.motion","entity","before|after",true,&["velocity"],
       "entity, velocity","EntityMotionEvent (PocketMine)",true,
       "WIRED plugins.rs entity.set_velocity host call (non-player mobs; known-player ids queue ungated as server.rs applies velocity to mobs only); velocity rewrite + cancelled honoured before queueing, after=queued; explosion/knockback/AI motion NOT fired yet"),
    ev("vehicle.create","vehicle","before|after",true,&[],
       "entity, player, position, dimension","VehicleCreateEvent",false,
       "server.rs boat/minecart place create; cancelled=no vehicle"),
    ev("vehicle.destroy","vehicle","before|after",true,&[],
       "entity, attacker","VehicleDestroyEvent",false,
       "server.rs vehicle break/despawn; cancelled=keep vehicle (not on chunk unload)"),
    ev("vehicle.enter","vehicle","before|after",true,&[],
       "entity, vehicle, player","VehicleEnterEvent",false,
       "server.rs mount_vehicle vehicle side; cancelled=no enter"),
    ev("vehicle.exit","vehicle","before|after",true,&[],
       "entity, vehicle, player","VehicleExitEvent",false,
       "server.rs dismount_vehicle vehicle side; cancelled=stay seated"),
    ev("vehicle.move","vehicle","before|after",true,&["to_position"],
       "entity, from_position, to_position","VehicleMoveEvent",false,
       "server.rs vehicle tick move; gate has_listeners (per-tick hot)"),
    ev("vehicle.collide_entity","vehicle","before|after",true,&[],
       "entity, vehicle, hit_entity","VehicleEntityCollisionEvent",false,
       "server.rs vehicle entity collision; cancelled=no push/pickup"),
    ev("vehicle.collide_block","vehicle","before|after",true,&[],
       "entity, vehicle, block, position","VehicleBlockCollisionEvent",false,
       "server.rs minecart/boat block collision; cancelled=no bounce"),
    ev("vehicle.damage","vehicle","before|after",true,&["amount"],
       "entity, vehicle, attacker, amount","VehicleDamageEvent",false,
       "server.rs vehicle hit damage; amount rewrite, cancelled=no damage"),
    ev("hanging.place","hanging","before|after",true,&[],
       "entity, player, block, position, face","HangingPlaceEvent",false,
       "server.rs painting/item-frame place; cancelled=no place"),
    ev("hanging.break","hanging","before|after",true,&[],
       "entity, player, cause","HangingBreakByEntityEvent/HangingBreakEvent",false,
       "server.rs painting/item-frame break; cancelled=keep hanging"),
    ev("inventory.creative","inventory","before|after",true,&["result_item"],
       "player, slot, item, result_item, action","InventoryCreativeEvent",false,
       "server.rs creative inventory transaction; cancelled=resync"),
    ev("inventory.hopper_pickup","inventory","before|after",true,&["count"],
       "position, dimension, item, count, entity_id","InventoryPickupItemEvent",false,
       "server.rs hopper item-entity pickup in tick_containers; count rewrite"),
    ev("inventory.prepare_smithing","inventory","after",false,&["result"],
       "player, result, position","PrepareSmithingEvent",false,
       "server.rs smithing output recompute; result advisory"),
    ev("inventory.prepare_grindstone","inventory","after",false,&["result", "xp"],
       "player, result, xp, position","PrepareGrindstoneEvent",false,
       "server.rs grindstone output recompute; result/xp advisory"),
    ev("inventory.trade_select","inventory","before|after",true,&["trade_index"],
       "player, villager, trade_index","TradeSelectEvent",false,
       "server.rs trade UI selection packet; trade_index rewrite"),
    ev("world.init","world","after",false,&[],
       "world, dimension, seed","WorldInitEvent",false,
       "server.rs Game::new before world.load (generator ready)"),
    ev("world.spawn_change","world","before|after",true,&["spawn_position"],
       "dimension, spawn_position","SpawnChangeEvent",true,
       "WIRED server.rs /setworldspawn command + plugins.rs world.set_spawn host call; cancelled=keep spawn, rewrite uses validated coordinates; plugin after=queued; command after=applied"),
    ev("world.chunk_populate","world","after",false,&[],
       "chunk, dimension","ChunkPopulateEvent (PocketMine)",false,
       "server.rs chunk decoration/populate finish; after only, gate has_listeners"),
    ev("world.entities_load","world","after",false,&[],
       "chunk, dimension, entities","EntitiesLoadEvent",false,
       "server.rs chunk entity load from storage; after only"),
    ev("world.entities_unload","world","after",false,&[],
       "chunk, dimension, entities","EntitiesUnloadEvent",false,
       "server.rs chunk entity unload to storage; after only"),
    ev("world.loot_generate","world","before|after",true,&["loot"],
       "position, dimension, loot_table, loot, player","LootGenerateEvent",false,
       "server.rs structure/container loot roll; loot rewrite, cancelled=empty"),
    ev("world.time_change","world","before|after",true,&["time"],
       "dimension, time, previous_time","TimeChangeEvent (PocketMine-ish)",true,
       "WIRED plugins.rs world.set_time host call before+after (after=queued, gated after world.time_skip; time rewrite/cancel honoured); daylight tick, sleep and command paths NOT fired yet"),
    ev("server.tab_complete","server","before|after",true,&["completions"],
       "sender, buffer, completions, position","TabCompleteEvent/AsyncTabCompleteEvent",false,
       "server.rs command autocomplete packet; completions rewrite"),
    ev("server.map_initialize","server","after",false,&[],
       "map_id, dimension","MapInitializeEvent",false,
       "server.rs filled-map creation; after only"),
    ev("server.remote_command","server","before|after",true,&["command"],
       "sender, command, source","RemoteServerCommandEvent",false,
       "server.rs RCON/remote console entry; cancelled=do not run"),
    ev("server.whitelist_toggle","server","before|after",true,&["enabled"],
       "enabled","WhitelistToggleEvent",false,
       "server.rs whitelist on/off command+reload; cancelled=keep state"),
    ev("server.data_packet_receive","server","before|after",true,&[],
       "player, packet, packet_id","DataPacketReceiveEvent (PocketMine)",false,
       "server.rs packet dispatch entry; cancelled=drop packet; gate has_listeners (very hot)"),
    ev("server.data_packet_send","server","before|after",true,&[],
       "player, packet, packet_id","DataPacketSendEvent (PocketMine)",false,
       "server.rs packet send path; cancelled=drop packet; gate has_listeners (very hot)"),
];

pub fn event_def(name: &str) -> Option<&'static EventDef> {
    event_def_canonical(&normalize_event_name(name))
}

/// `event_def` for a name already run through
/// [`normalize_event_name`]: skips the second lowercase
/// allocation + catalog rescan the hot dispatch paths
/// (`fire_before`/`fire_after`) used to pay per event.
///
/// The catalog is grouped by category, not sorted by
/// name, and the very-hot packet events
/// (`server.data_packet_receive`/`_send`) sit at its
/// tail — a linear `find` paid up to a full 223-row
/// scan of string compares on every `has_listeners`
/// gate / dispatch, even with no listener registered.
/// A sorted index into the catalog is built once
/// (first lookup) and binary-searched after that
/// (~8 compares); catalog names are unique, pinned by
/// test, so the row found is the row `find` returned.
fn event_def_canonical(name: &str) -> Option<&'static EventDef> {
    static ORDER: OnceLock<Box<[usize]>> = OnceLock::new();
    let order = ORDER.get_or_init(|| {
        let mut idx: Vec<usize> =
            (0..EVENT_CATALOG.len()).collect();
        idx.sort_unstable_by(|&a, &b| {
            EVENT_CATALOG[a].name.cmp(EVENT_CATALOG[b].name)
        });
        idx.into_boxed_slice()
    });
    order
        .binary_search_by(|&i| EVENT_CATALOG[i].name.cmp(name))
        .ok()
        .map(|pos| &EVENT_CATALOG[order[pos]])
}

/// Resolve a dispatch event name to its canonical form
/// plus catalog def in one catalog scan. Canonical names
/// (what server.rs passes on the hot paths) normalise to
/// themselves — pinned for every catalog row by test — so
/// they borrow with no lowercase allocation and no second
/// scan for the def; aliases / case variants / custom
/// names still take the full [`normalize_event_name`]
/// path into `owned`. `fire_before`/`fire_after` used to
/// pay the allocation plus two catalog scans per event
/// even when no listener was registered.
fn canonical_event_name<'a>(
    event: &'a str,
    owned: &'a mut Option<String>,
) -> (&'a str, Option<&'static EventDef>) {
    if let Some(def) = event_def_canonical(event) {
        return (event, Some(def));
    }
    let normalized = normalize_event_name(event);
    let def = event_def_canonical(&normalized);
    *owned = Some(normalized);
    (owned.as_deref().unwrap_or(event), def)
}

/// Canonical form as a `Cow`: catalog names (what
/// server.rs passes on dispatch paths) borrow with no
/// lowercase allocation; aliases / case variants /
/// custom names still take the full
/// [`normalize_event_name`] path. The next-wave / X /
/// claim entry points below used to call
/// `normalize_event_name` and then hand the result to
/// helpers that normalised it again
/// (`next_wave_dispatchable` -> `phase_wired` ->
/// `wired_phases`, plus `event_def`) — up to four
/// lowercase allocations and catalog/wired rescans per
/// dispatch, even with no listener registered, on
/// hopper-rate rows like `inventory.move_item`.
fn canonical_event_cow(event: &str) -> Cow<'_, str> {
    if event_def_canonical(event).is_some() {
        Cow::Borrowed(event)
    } else {
        Cow::Owned(normalize_event_name(event))
    }
}

pub fn is_builtin_event(name: &str) -> bool {
    event_def(name).is_some()
}

/// Paper/PocketMine class-name aliases -> canonical velors name.
/// Lowercased keys, `event` suffix already stripped by caller
/// variants below; both forms are listed where ambiguous.
const EVENT_ALIASES: &[(&str, &str)] = &[
    ("asyncplayerchat", "player.chat"), ("asyncchat", "player.chat"),
    ("playerchat", "player.chat"), ("chat", "player.chat"),
    ("asyncplayerprelogin", "player.pre_login"),
    ("playerprelogin", "player.pre_login"),
    ("playerlogin", "player.login"), ("playerjoin", "player.join"),
    ("playerquit", "player.quit"), ("playerkick", "player.kick"),
    ("playercommandpreprocess", "player.command"),
    ("playercommand", "player.command"),
    ("servercommand", "server.command"),
    ("playermove", "player.move"),
    ("playerteleport", "player.teleport"),
    ("entityteleport", "entity.teleport"),
    ("playerchangedworld", "player.dimension_change"),
    ("playerdimensionchange", "player.dimension_change"),
    ("playergamemodechange", "player.gamemode_change"),
    ("playerdeath", "player.death"),
    ("playerrespawn", "player.respawn"),
    ("playerinteract", "player.interact"),
    ("playerinteractentity", "player.interact_entity"),
    ("playeritemconsume", "player.item_consume"),
    ("playeruseitem", "player.item_use"),
    ("playerdropitem", "player.item_drop"),
    ("entitypickupitem", "player.item_pickup"),
    ("playerpickupitem", "player.item_pickup"),
    ("playeritemheld", "player.held_item_change"),
    ("playerbedenter", "player.bed_enter"),
    ("playerbedleave", "player.bed_leave"),
    ("playertogglesneak", "player.sneak_toggle"),
    ("playertogglesprint", "player.sprint_toggle"),
    ("playertoggleflight", "player.flight_toggle"),
    ("playerexpchange", "player.exp_change"),
    ("playerexperiencechange", "player.exp_change"),
    ("playerlevelchange", "player.level_change"),
    ("foodlevelchange", "player.food_change"),
    ("playerfish", "player.fish"),
    ("enchantitem", "player.enchant"),
    ("signchange", "player.sign_edit"),
    ("playereditbook", "player.book_edit"),
    ("playerbucketfill", "player.bucket_fill"),
    ("playerbucketempty", "player.bucket_empty"),
    ("playerportal", "player.portal"),
    ("playeranimation", "player.animation"),
    ("playervelocity", "player.velocity"),
    ("playerresourcepackstatus", "player.resource_pack_status"),
    ("blockbreak", "block.break"), ("blockplace", "block.place"),
    ("blockdamage", "block.damage"), ("blockform", "block.form"),
    ("blockfade", "block.fade"), ("blockgrow", "block.grow"),
    ("blockspread", "block.spread"), ("blockburn", "block.burn"),
    ("blockignite", "block.ignite"),
    ("blockexplode", "block.explode"),
    ("blockpistonextend", "block.piston_extend"),
    ("blockpistonretract", "block.piston_retract"),
    ("blockdispense", "block.dispense"),
    ("blockredstone", "block.redstone_change"),
    ("leavesdecay", "block.leaves_decay"),
    ("blockfertilize", "block.fertilize"),
    ("blockfromto", "block.fluid_flow"),
    ("liquidflow", "block.fluid_flow"),
    ("blockphysics", "block.physics"),
    ("blockdropitem", "block.drop_item"),
    ("entityspawn", "entity.spawn"),
    ("creaturespawn", "entity.spawn"),
    ("entitydespawn", "entity.despawn"),
    ("entityremove", "entity.despawn"),
    ("entitydeath", "entity.death"),
    ("entitydamage", "entity.damage"),
    ("entitydamagebyentity", "entity.damage"),
    ("entitydamagebyblock", "entity.damage"),
    ("entityregainhealth", "entity.regain_health"),
    ("entitytarget", "entity.target"),
    ("entitytargetlivingentity", "entity.target"),
    ("entityportal", "entity.portal"),
    ("entityexplode", "entity.explode"),
    ("explosionprime", "world.explosion"),
    ("projectilelaunch", "entity.projectile_launch"),
    ("projectilehit", "entity.projectile_hit"),
    ("entityshootbow", "entity.shoot_bow"),
    ("entitytame", "entity.tame"), ("entitybreed", "entity.breed"),
    ("entitytransform", "entity.transform"),
    ("entitypotioneffect", "entity.potion_effect"),
    ("entityeffect", "entity.potion_effect"),
    ("entitycombust", "entity.combust"),
    ("entitymount", "entity.mount"),
    ("entitydismount", "entity.dismount"),
    ("playerleashentity", "entity.leash"),
    ("entityunleash", "entity.unleash"),
    ("entitydropitem", "entity.drop_item"),
    ("entityinteract", "entity.interact"),
    ("villageracquiretrade", "entity.villager_trade"),
    ("villagercareerchange", "entity.villager_profession"),
    ("raidtrigger", "entity.raid"), ("raidspawnwave", "entity.raid"),
    ("lightningstrike", "entity.lightning"),
    ("inventoryclick", "inventory.click"),
    ("inventorytransaction", "inventory.click"),
    ("inventorydrag", "inventory.drag"),
    ("inventoryopen", "inventory.open"),
    ("inventoryclose", "inventory.close"),
    ("craftitem", "inventory.craft"),
    ("prepareitemcraft", "inventory.prepare_craft"),
    ("furnacesmelt", "inventory.smelt"),
    ("brew", "inventory.brew"),
    ("prepareanvil", "inventory.anvil"),
    ("inventorymoveitem", "inventory.move_item"),
    ("playeritembreak", "inventory.item_break"),
    ("playeritemdamage", "inventory.item_damage"),
    ("playerarmorchange", "inventory.armor_change"),
    ("worldload", "world.load"), ("worldunload", "world.unload"),
    ("worldsave", "world.save"), ("chunkload", "world.chunk_load"),
    ("chunkunload", "world.chunk_unload"),
    ("weatherchange", "world.weather_change"),
    ("thunderchange", "world.thunder_change"),
    ("timeskip", "world.time_skip"),
    ("portalcreate", "world.portal_create"),
    ("structuregrow", "world.structure_grow"),
    ("serverload", "server.load"),
    ("servershutdown", "server.shutdown"),
    ("servertick", "server.tick"),
    ("serverlistping", "server.ping"),
    ("queryregenerate", "server.ping"),
    ("broadcastmessage", "server.broadcast"),
    ("pluginenable", "plugin.enable"),
    ("plugindisable", "plugin.disable"),
    ("serviceregister", "service.register"),
    ("serviceunregister", "service.unregister"),    // BH lane19 aliases
    ("playertrade", "player.trade"),
    ("playerinput", "player.input"),
    ("blockinteract", "block.interact"),
    ("containeropen", "block.container_open"),
    ("entityitempickup", "entity.pickup_item"),
    ("grindstone", "inventory.grindstone"),
    ("smithitem", "inventory.smithing"),
    ("pluginload", "plugin.load"),
    ("pluginreload", "plugin.reload"),
    ("formresponse", "form.response"),
    ("permissiongrant", "permission.grant"),
    ("permissionrevoke", "permission.revoke"),
    ("playeradvancementdone", "player.advancement_done"),
    ("playerstatisticincrement", "player.statistic_increment"),
    ("playerrecipediscover", "player.recipe_discover"),
    ("playereggthrow", "player.egg_throw"),
    ("playershearentity", "player.shear_entity"),
    ("playerriptide", "player.riptide"),
    ("playerswaphanditems", "player.swap_hand_items"),
    ("playeritemmend", "player.item_mend"),
    ("playerharvestblock", "player.harvest_block"),
    ("playerspawnchange", "player.spawn_change"),
    ("playerallowflightchange", "player.allow_flight_change"),
    ("playerlocalechange", "player.locale_change"),
    ("playerchunkload", "player.chunk_load"),
    ("playerchunkunload", "player.chunk_unload"),
    ("playerstartspectatingentity", "player.spectate_entity"),
    ("playerstopspectatingentity", "player.stop_spectating"),
    ("playerhideentity", "player.hide_entity"),
    ("playershowentity", "player.show_entity"),
    ("playertransfer", "player.transfer"),
    ("playercreation", "player.creation"),
    ("playerdatasave", "player.data_save"),
    ("playerexhaustion", "player.exhaustion"),
    ("playerarmorstandmanipulate", "player.armor_stand_manipulate"),
    ("blockcanbuild", "block.can_build"),
    ("blockmultiplace", "block.multi_place"),
    ("cauldronlevelchange", "block.cauldron_level_change"),
    ("noteplay", "block.note_play"),
    ("furnaceburn", "block.furnace_burn"),
    ("furnaceextract", "block.furnace_extract"),
    ("furnacestartsmelt", "block.furnace_start_smelt"),
    ("blockcook", "block.cook"),
    ("bellring", "block.bell_ring"),
    ("playerflowerpotmanipulate", "block.flower_pot_manipulate"),
    ("beaconeffect", "block.beacon_effect"),
    ("spongeabsorb", "block.sponge_absorb"),
    ("craftercraft", "block.crafter_craft"),
    ("blockupdate", "block.update"),
    ("sculkbloom", "block.sculk_bloom"),
    ("entityairchange", "entity.air_change"),
    ("entitybreakdoor", "entity.break_door"),
    ("entitychangeblock", "entity.change_block"),
    ("entitydye", "entity.dye"),
    ("entityenterblock", "entity.enter_block"),
    ("entityenterlovemode", "entity.enter_love_mode"),
    ("entityexhaustion", "entity.exhaustion"),
    ("entitytoggleglide", "entity.gliding_toggle"),
    ("entitytoggleswim", "entity.swim_toggle"),
    ("horsejump", "entity.horse_jump"),
    ("itemmerge", "entity.item_merge"),
    ("itemspawn", "entity.item_spawn"),
    ("itemdespawn", "entity.item_despawn"),
    ("entityjump", "entity.jump"),
    ("entityknockbackbyentity", "entity.knockback"),
    ("playerpickuparrow", "entity.pickup_arrow"),
    ("entityplace", "entity.place"),
    ("entityresurrect", "entity.resurrect"),
    ("slimesplit", "entity.slime_split"),
    ("entityspellcast", "entity.spell_cast"),
    ("villagerreplenishtrade", "entity.villager_replenish_trade"),
    ("creeperpower", "entity.creeper_power"),
    ("pigzap", "entity.pig_lightning"),
    ("sheepregrowwool", "entity.sheep_regrow_wool"),
    ("entityuncollar", "entity.uncollar"),
    ("entitylevelchange", "entity.level_change"),
    ("entitymotion", "entity.motion"),
    ("vehiclecreate", "vehicle.create"),
    ("vehicledestroy", "vehicle.destroy"),
    ("vehicleenter", "vehicle.enter"),
    ("vehicleexit", "vehicle.exit"),
    ("vehiclemove", "vehicle.move"),
    ("vehicleentitycollision", "vehicle.collide_entity"),
    ("vehicleblockcollision", "vehicle.collide_block"),
    ("vehicledamage", "vehicle.damage"),
    ("hangingplace", "hanging.place"),
    ("hangingbreakbyentity", "hanging.break"),
    ("hangingbreak", "hanging.break"),
    ("inventorycreative", "inventory.creative"),
    ("inventorypickupitem", "inventory.hopper_pickup"),
    ("preparesmithing", "inventory.prepare_smithing"),
    ("preparegrindstone", "inventory.prepare_grindstone"),
    ("tradeselect", "inventory.trade_select"),
    ("worldinit", "world.init"),
    ("spawnchange", "world.spawn_change"),
    ("chunkpopulate", "world.chunk_populate"),
    ("entitiesload", "world.entities_load"),
    ("entitiesunload", "world.entities_unload"),
    ("lootgenerate", "world.loot_generate"),
    ("timechange", "world.time_change"),
    ("tabcomplete", "server.tab_complete"),
    ("asynctabcomplete", "server.tab_complete"),
    ("mapinitialize", "server.map_initialize"),
    ("remoteservercommand", "server.remote_command"),
    ("whitelisttoggle", "server.whitelist_toggle"),
    ("datapacketreceive", "server.data_packet_receive"),
    ("datapacketsend", "server.data_packet_send"),
];

/// Canonicalise an event name from any SDK surface: trims,
/// lowercases, maps Paper/PocketMine class names
/// (`PlayerMoveEvent`, `AsyncPlayerChatEvent`), `player_move` /
/// `player-move` forms and bare aliases to the catalog name.
/// Wildcards (`player.*`, `*`) and custom names pass through
/// lowercased. This is what makes the Rust/Python/Go/PHP
/// surfaces consistent: the same string means the same event.
pub fn normalize_event_name(raw: &str) -> String {
    let name = raw.trim().to_lowercase();
    if name == "*" || name.ends_with(".*") {
        return name;
    }
    if event_def_canonical(&name).is_some() {
        return name;
    }
    // player_move / player-move -> player.move when in catalog.
    for cand in [name.replace('_', "."), name.replace('-', ".")] {
        if event_def_canonical(&cand).is_some() {
            return cand;
        }
    }
    // Class-name form: strip namespace, separators, Event suffix.
    let bare = name.rsplit(['\\', '/', '.']).next().unwrap_or(&name);
    let squashed: String = bare.chars()
        .filter(|c| c.is_ascii_alphanumeric()).collect();
    let key = squashed.strip_suffix("event").unwrap_or(&squashed);
    if let Some((_, canonical)) =
        EVENT_ALIASES.iter().find(|(a, _)| *a == key)
    {
        return canonical.to_string();
    }
    // Separator/case variants of the canonical name itself:
    // `player.heldItemChange`, `player-held-item-change` and
    // `player_held_item_change` all squash to the catalog
    // name with separators removed (unique across the
    // catalog, pinned by test). Without this they fell
    // through as custom events that no builtin listener —
    // and no `events.fire_custom` spoof check — recognised.
    let full: String = name.chars()
        .filter(|c| c.is_ascii_alphanumeric()).collect();
    let full = full.strip_suffix("event").unwrap_or(&full);
    if let Some(e) = EVENT_CATALOG.iter().find(|e| {
        e.name.chars().filter(|c| c.is_ascii_alphanumeric())
            .eq(full.chars())
    }) {
        return e.name.to_string();
    }
    name
}

/// Why `name` (already normalised) may not be fired as a
/// custom event, or `None` when it may. Wildcards are
/// listener patterns, not events; a name under a builtin
/// category (`player.my_event`, `player.join.extra`) would
/// reach `player.*` listeners indistinguishable from a
/// server event, so builtin categories are reserved for
/// the catalog; malformed segments (empty, leading/trailing
/// separators, spaces, `*`) can never be registered or
/// matched reliably. Custom names belong in the plugin's
/// own namespace, e.g. `myplugin.my_event`.
pub fn custom_event_name_error(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("event name is empty".into());
    }
    if is_builtin_event(name) {
        return Some(format!(
            "{:?} is a builtin event; plugins cannot spoof \
             it via events.fire_custom (use a namespaced \
             custom name like \"myplugin.my_event\")", name));
    }
    if name.contains('*') {
        return Some(format!(
            "{:?} is a wildcard listener pattern, not an \
             event that can be fired", name));
    }
    let mut segments = name.split('.');
    let first = segments.next().unwrap_or("");
    if EVENT_CATALOG.iter().any(|e| e.category == first) {
        return Some(format!(
            "{:?} is under the builtin {:?} category, which \
             is reserved for catalog events (use a \
             namespaced custom name like \
             \"myplugin.my_event\")", name, first));
    }
    for seg in std::iter::once(first).chain(segments) {
        if seg.is_empty() || seg.len() > 64
            || !seg.chars().next()
                .map(|c| c.is_ascii_alphanumeric())
                .unwrap_or(false)
            || !seg.chars().all(|c| c.is_ascii_alphanumeric()
                || c == '_' || c == '-')
        {
            return Some(format!(
                "{:?} is not a valid custom event name \
                 (dot-separated [a-z0-9_-] segments, each \
                 starting alphanumeric)", name));
        }
    }
    None
}

/// Does a registered listener pattern match a fired event?
/// Exact canonical name, `category.*`, or `*`.
pub fn event_matches(pattern: &str, event: &str) -> bool {
    if event.is_empty() || event.contains('*') {
        // A wildcard is a listener pattern, never a fired
        // event, so it matches nothing (not even itself).
        return false;
    }
    pattern == "*"
        || pattern == event
        || pattern.strip_suffix(".*")
            .map(|cat| {
                // Remainder must be a real action segment:
                // `player.*` matches `player.move`, never
                // `player.` / `player..move`.
                !cat.is_empty()
                    && event.strip_prefix(cat)
                        .and_then(|r| r.strip_prefix('.'))
                        .map(|action| action.chars().next()
                            .map(|c| c.is_ascii_alphanumeric()
                                || c == '_')
                            .unwrap_or(false))
                        .unwrap_or(false)
            })
            .unwrap_or(false)
}

/// Can a handler actually cancel `name` on this server today?
/// `EventDef.cancellable` is the catalog contract; cancellation
/// is only honoured when the before phase is wired
/// ([`WIRED_PHASES`]). After-only events (e.g. `entity.death`)
/// and unwired events answer `false` even when the catalog
/// marks them cancellable, so plugin authors are not misled
/// into registering a cancel that can never run. Mutable-field
/// rewrites have the same before-phase requirement; per-event
/// exceptions are named in the row's `wiring` text.
pub fn cancellable_today(name: &str) -> bool {
    event_def(name)
        .map(|e| e.cancellable && phase_wired(e.name, "before"))
        .unwrap_or(false)
}

/// Mutable fields whose rewrite is NOT honoured today even
/// though the before phase is wired (2026-12-16 re-audit of
/// every before-wired row's `wiring` text; a unit test pins
/// each row's text as still naming the gap, so this table
/// cannot silently drift from the catalog). 14 events /
/// 16 fields. Conditional/path limits (e.g.
/// `entity.potion_effect` effect on the clear path,
/// `world.time_skip` skip_amount without a snapshot
/// previous time, `world.weather_change` on the natural
/// cycle whose before phase is not fired) are NOT listed
/// here: those rewrites are honoured on the wired trigger
/// path, and the limit stays named in the row's `wiring`.
pub const MUTABLE_REWRITE_NOT_HONOURED: &[(&str, &[&str])] = &[
    ("player.fish", &["xp"]),
    ("player.enchant", &["enchants"]),
    ("player.trade", &["result", "cost"]),
    ("block.place", &["block"]),
    ("entity.despawn", &["reason"]),
    ("entity.shoot_bow", &["arrow"]),
    ("inventory.craft", &["result"]),
    ("inventory.anvil", &["result", "rename"]),
    ("inventory.grindstone", &["result"]),
    ("inventory.smithing", &["result"]),
    ("inventory.armor_change", &["new_item"]),
    ("world.explosion", &["blocks"]),
    ("server.shutdown", &["reason"]),
    ("server.broadcast", &["recipients"]),
];

/// Mutable fields of `name` whose rewrite is named
/// not-honoured today ([`MUTABLE_REWRITE_NOT_HONOURED`];
/// empty for every other event, wired or not).
pub fn mutable_rewrite_not_honoured(
    name: &str,
) -> &'static [&'static str] {
    let canonical = normalize_event_name(name);
    MUTABLE_REWRITE_NOT_HONOURED.iter()
        .find(|(n, _)| *n == canonical)
        .map(|(_, fields)| *fields)
        .unwrap_or(&[])
}

/// Mutable fields a handler may actually rewrite today:
/// the catalog `mutable` list, only when the before phase
/// is wired, minus [`mutable_rewrite_not_honoured`].
/// Empty for after-only/unwired/unknown events even when
/// the catalog declares mutable fields — the mutable
/// analogue of [`cancellable_today`], exposed per event
/// in `events.info`/`events.list` as `mutable_today`
/// alongside `mutable_rewrite_not_honoured`.
pub fn mutable_today(name: &str) -> Vec<&'static str> {
    match event_def(name) {
        Some(e) if phase_wired(e.name, "before") => {
            let denied = mutable_rewrite_not_honoured(e.name);
            e.mutable.iter().copied()
                .filter(|f| !denied.contains(f)).collect()
        }
        _ => Vec::new(),
    }
}

pub fn event_def_json(e: &EventDef) -> Json {
    json!({
        "name": e.name, "category": e.category,
        "phases": e.phases.split('|').collect::<Vec<_>>(),
        "cancellable": e.cancellable,
        "cancellable_today": cancellable_today(e.name),
        "mutable": e.mutable,
        "mutable_today": mutable_today(e.name),
        "mutable_rewrite_not_honoured":
            mutable_rewrite_not_honoured(e.name),
        "payload": e.payload, "equivalent": e.equivalent,
        "wired": e.wired, "wired_phases": wired_phases(e.name)
            .split('|').filter(|p| !p.is_empty()).collect::<Vec<_>>(),
        "wiring": e.wiring,
        // Additive: exact integrator hook for a remaining
        // next-wave event, null once wired/not queued.
        "next_wave_hook": next_wave_hook(e.name).map(|h| json!({
            "class": h.class, "hook": h.hook, "wave": h.wave,
            "cancellable_before": h.cancellable_before,
            // BH wave5: exact gate/effect channel the owner
            // file must add before this row may be promoted;
            // null is impossible for a queued X row (pinned
            // by test), kept Option-honest regardless.
            "channel": x_channel_contract(e.name).map(|c| json!({
                "owner": c.owner, "channel": c.channel,
                "intent": c.intent, "commit": c.commit,
                "cancel_effect": c.cancel_effect,
                "mutable": c.mutable,
                "hot_path_gate": c.hot_path_gate,
                "dedup_key": c.dedup_key,
            })),
        })),
    })
}

pub fn event_catalog_json(category: Option<&str>) -> Json {
    // Category filters arrive from plugin JSON: case and
    // surrounding whitespace must not silently widen/narrow
    // to an empty catalog (`"Player"` used to match none).
    let category = category.map(|c| c.trim().to_lowercase())
        .filter(|c| !c.is_empty());
    Json::Array(EVENT_CATALOG.iter()
        .filter(|e| category.as_deref()
            .map(|c| e.category == c).unwrap_or(true))
        .map(event_def_json).collect())
}

/// BH lane19 audit (2026-12-15), reconciled 2026-12-16
/// against every server.rs `fire_plugin_*` /
/// `fire_next_wave_*` call site: which phases *actually
/// fire today*, per event. `EventDef.wired` alone
/// overclaimed: e.g. `player.move` fires before-only and
/// `entity.death` after-only, so an after-handler for the
/// former (or before-handler for the latter) would silently
/// never run. Registration warns per phase,
/// `events.info`/`events.list` expose `wired_phases`, and a
/// unit test pins `wired == !wired_phases.is_empty()` plus
/// phase subset and the 57/9/37 split. Only verified rows
/// move here: the 2026-12-16 promotion is the 25 server.rs
/// wave-2 hooks checked at their trigger sites (18
/// before|after, 7 after-only — tame/leash/unleash/dispense
/// are after-observe only, their before phase is still
/// owed), plus 5 snapshot-after events whose server funnel
/// now also fires before. Coordinator: when you add a
/// server.rs hook, add/extend the row here in the same
/// change — that is the wired claim.
pub const WIRED_PHASES: &[(&str, &str)] = &[
    // before|after (57)
    ("block.break", "before|after"), ("block.place", "before|after"),
    ("entity.damage", "before|after"), ("entity.spawn", "before|after"),
    ("player.chat", "before|after"), ("player.command", "before|after"),
    ("player.death", "before|after"),
    ("player.gamemode_change", "before|after"),
    ("player.held_item_change", "before|after"),
    ("player.join", "before|after"), ("player.kick", "before|after"),
    ("player.teleport", "before|after"),
    // before|after via plugins.rs host-call gates (host-call
    // path only; natural server.rs paths named in wiring text)
    ("entity.potion_effect", "before|after"),
    ("entity.regain_health", "before|after"),
    ("entity.teleport", "before|after"),
    ("player.exp_change", "before|after"),
    ("player.food_change", "before|after"),
    ("player.velocity", "before|after"),
    ("server.broadcast", "before|after"),
    ("server.command", "before|after"),
    ("server.shutdown", "before|after"),
    ("world.save", "before|after"),
    ("world.spawn_change", "before|after"),
    // before|after via multiworld worlds.unload host call
    // (before cancellable) + server.rs force-unload apply
    ("world.unload", "before|after"),
    ("world.thunder_change", "before|after"),
    ("world.time_skip", "before|after"),
    // before|after completed 2026-12-16 in this file:
    // time_change is new (set_time host-call gate);
    // weather_change/explosion already had a server.rs
    // after, their before now gates the host call that
    // queues the action (natural before NOT fired, named
    // in each wiring text) — wired total 97 -> 98, the
    // other two only move after-only -> before|after.
    ("world.time_change", "before|after"),
    ("world.weather_change", "before|after"),
    ("world.explosion", "before|after"),
    // before|after via host-call gates added 2026-12-16
    // (strike_lightning / drop_item / entity.set_velocity;
    // natural paths named NOT fired in each wiring text)
    ("entity.lightning", "before|after"),
    ("entity.item_spawn", "before|after"),
    ("entity.motion", "before|after"),
    // before|after completed 2026-12-16 in this file:
    // entity.despawn before gates the entity.remove host
    // call (cancel = do not queue; after stays server.rs
    // remove_mob, natural-despawn before NOT fired) —
    // after-only -> before|after, wired total stays 98.
    ("entity.despawn", "before|after"),
    // before|after promoted 2026-12-16: verified server.rs
    // wave-2 trigger sites (gaps named in each wiring text)
    ("block.damage", "before|after"),
    ("block.drop_item", "before|after"),
    ("block.fertilize", "before|after"),
    ("entity.projectile_launch", "before|after"),
    ("entity.shoot_bow", "before|after"),
    ("inventory.anvil", "before|after"),
    ("inventory.craft", "before|after"),
    ("inventory.grindstone", "before|after"),
    ("inventory.item_damage", "before|after"),
    ("inventory.smithing", "before|after"),
    ("player.bucket_empty", "before|after"),
    ("player.bucket_fill", "before|after"),
    ("player.enchant", "before|after"),
    ("player.fish", "before|after"),
    ("player.flight_toggle", "before|after"),
    ("player.portal", "before|after"),
    ("player.trade", "before|after"),
    ("world.structure_grow", "before|after"),
    // before|after: snapshot-after events whose server.rs
    // funnel now fires before too (after still also fires
    // from the snapshot diff; guard delivers one, claim
    // not taken — see claim_server_after docs)
    ("entity.combust", "before|after"),
    ("inventory.armor_change", "before|after"),
    ("player.bed_enter", "before|after"),
    ("player.sneak_toggle", "before|after"),
    ("player.sprint_toggle", "before|after"),
    // before|after completed 2026-12-16 (plugins.rs only):
    // player.dimension_change before is the server.rs
    // change_dimension/portal gate; after now fires from
    // the snapshot dimension diff in set_snapshot — wired
    // total stays 101, split 54/10/37 -> 55/9/37.
    ("player.dimension_change", "before|after"),
    // before only (9) — after-handlers do not fire yet
    ("inventory.click", "before"), ("inventory.open", "before"),
    ("player.animation", "before"),
    ("player.interact", "before"),
    ("player.interact_entity", "before"),
    ("player.item_consume", "before"), ("player.item_use", "before"),
    ("player.move", "before"), ("player.pre_login", "before"),
    // after only (37) — before-handlers cannot cancel yet
    ("block.container_open", "after"), ("block.interact", "after"),
    ("entity.death", "after"),
    ("entity.dismount", "after"), ("entity.mount", "after"),
    ("form.response", "after"), ("inventory.close", "after"),
    ("permission.grant", "after"), ("permission.revoke", "after"),
    ("player.item_drop", "after"), ("player.item_pickup", "after"),
    ("player.level_change", "after"),
    ("player.login", "after"), ("player.quit", "after"),
    ("player.respawn", "after"), ("plugin.disable", "after"),
    ("plugin.enable", "after"), ("plugin.load", "after"),
    ("plugin.reload", "after"), ("server.load", "after"),
    ("server.tick", "after"),
    ("service.register", "after"), ("service.unregister", "after"),
    ("world.chunk_load", "after"), ("world.load", "after"),
    ("world.portal_create", "after"),
    // after only promoted 2026-12-16 (before still owed:
    // dispense peek-then-commit, tame/leash/unleash
    // entities gate; resource_pack/prepare_craft/item_break
    // are after-only in the catalog)
    ("block.dispense", "after"),
    ("entity.leash", "after"), ("entity.tame", "after"),
    ("entity.unleash", "after"),
    ("inventory.item_break", "after"),
    ("inventory.prepare_craft", "after"),
    ("player.resource_pack_status", "after"),
    // after only, snapshot diff + server wake funnels
    ("player.bed_leave", "after"),
    // after only promoted 2026-12-16 (plugins.rs only):
    // entity.gliding_toggle from the snapshot pose.gliding
    // edge in set_snapshot; before phase + mob edges NOT
    // fired (named in the catalog wiring text) — wired
    // total 98 -> 99, split 54/10/35.
    ("entity.gliding_toggle", "after"),
    // after only promoted 2026-12-16 (plugins.rs only):
    // entity.swim_toggle from the snapshot pose.swimming
    // edge in set_snapshot; before phase + mob edges NOT
    // fired (named in the catalog wiring text) — wired
    // total 99 -> 100, split 54/10/36.
    ("entity.swim_toggle", "after"),
    // after only promoted 2026-12-16 (plugins.rs only):
    // player.swap_hand_items from the snapshot inventory
    // hand diff in set_snapshot; before phase + empty-hand
    // swaps NOT fired (named in the catalog wiring text)
    // — wired total 100 -> 101, split 54/10/37.
    ("player.swap_hand_items", "after"),
];

/// Phases actually fired today for `name` ("" = not wired).
pub fn wired_phases(name: &str) -> &'static str {
    wired_phases_canonical(&canonical_event_cow(name))
}

/// [`wired_phases`] for a name already canonicalised:
/// no re-normalisation on dispatch paths that resolved
/// the name once at entry. The table is grouped by
/// phase split, not sorted by name, and the X rows
/// (`inventory.move_item`, hopper-rate) are absent from
/// it — a linear `find` paid a full 101-row scan of
/// string compares on every next-wave dispatch check
/// for exactly the events that can never match. A
/// sorted index is built once (first lookup, mirroring
/// [`event_def_canonical`]) and binary-searched after
/// that (~7 compares); names are unique, pinned by
/// test, so the row found is the row `find` returned.
fn wired_phases_canonical(name: &str) -> &'static str {
    static ORDER: OnceLock<Box<[usize]>> = OnceLock::new();
    let order = ORDER.get_or_init(|| {
        let mut idx: Vec<usize> =
            (0..WIRED_PHASES.len()).collect();
        idx.sort_unstable_by(|&a, &b| {
            WIRED_PHASES[a].0.cmp(WIRED_PHASES[b].0)
        });
        idx.into_boxed_slice()
    });
    order
        .binary_search_by(|&i| WIRED_PHASES[i].0.cmp(name))
        .ok()
        .map(|pos| WIRED_PHASES[order[pos]].1)
        .unwrap_or("")
}

fn phase_wired_canonical(name: &str, phase: &str) -> bool {
    wired_phases_canonical(name).split('|')
        .any(|p| p == phase)
}

/// Is `phase` ("before"|"after") of `name` fired today?
pub fn phase_wired(name: &str, phase: &str) -> bool {
    wired_phases(name).split('|').any(|p| p == phase)
}

/// Events whose after phase fires today from the
/// `set_snapshot` diff in this file (pose/armor/level/
/// dimension/vitals edges), already counted in the
/// wired 101. Since the 2026-12-16 reconciliation
/// every one except `player.level_change`,
/// `entity.gliding_toggle`, `entity.swim_toggle`,
/// `player.swap_hand_items` and
/// `player.dimension_change` (whose server.rs side is
/// the before gate only, no after funnel) also has a
/// second after source (bed_leave after-only; the
/// other five before|after; `player.exp_change` /
/// `player.food_change` second source is the host-call
/// queued after in this file, not a server.rs funnel).
/// The duplicate-after guard suppresses whichever after
/// arrives second for the same action, and
/// [`PluginManager::claim_server_after`] retires the
/// snapshot edge entirely once the integrator has verified
/// the funnel covers every cause. It is deliberately NOT
/// claimed yet: armor death/respawn clears are silent in
/// the server diff, combust is player-only, bed_leave has
/// non-funnel wake causes, and level_change /
/// dimension_change have no server after funnel at all —
/// claiming any of those today would lose afters the
/// snapshot currently delivers.
pub const SNAPSHOT_AFTER_EVENTS: &[&str] = &[
    "player.bed_enter", "player.bed_leave",
    "player.sneak_toggle", "player.sprint_toggle",
    "player.level_change", "entity.combust",
    "inventory.armor_change", "entity.gliding_toggle",
    "entity.swim_toggle", "player.swap_hand_items",
    "player.dimension_change",
    "player.exp_change", "player.food_change",
];

/// Honest event counts, derived from the tables (never
/// hand-typed): `(catalog, wired, next_wave, unqueued)`.
/// Today `(223, 103, 5, 115)`; wired only moves when the
/// integrator lands a verified hook + [`WIRED_PHASES`] row
/// in the same merge (plan §2/§6 was 69 -> 80 -> 91 -> 99;
/// waves 1+2 landed together in server.rs, so the count
/// went 69 -> 94, then +3 host-call gates -> 97, then
/// +1 host-call gate (world.time_change; weather_change/
/// explosion only completed their before phase) -> 98,
/// +1 snapshot gliding edge -> 99, +1 snapshot swimming
/// edge -> 100, +1 snapshot hand-swap diff -> 101,
/// +1 world.spawn_change -> 102,
/// +1 world.unload (multiworld) -> 103, and
/// only the 5 X events remain queued).
pub fn event_counts() -> (usize, usize, usize, usize) {
    let catalog = EVENT_CATALOG.len();
    let wired = WIRED_PHASES.len();
    let next = NEXT_WAVE_EVENTS.len();
    (catalog, wired, next, catalog - wired - next)
}

/// [`event_counts`] as the `events.counts` host-call payload:
/// a plugin can read the honest wired total itself instead of
/// trusting docs. Every number is derived from the tables
/// above (phase split included), `next_wave_events` names
/// the queued-but-unwired X events, and `unqueued` is the
/// catalog remainder with no hook queued at all — dispatch
/// readiness in this file never counts as wired here.
/// `cancellable_today` is the subset whose cancel is actually
/// honoured (catalog-cancellable AND before phase wired);
/// `cancellable_not_honoured` is the rest of the catalog
/// contract, named so the gap is a number a plugin can read,
/// not fine print. `by_category` is derived per catalog
/// category in first-seen order (a category with wired=0,
/// e.g. vehicle/hanging today, stays visible instead of
/// being omitted). Mutable counts follow the same rule:
/// `mutable_catalog`/`mutable_catalog_fields` are the
/// catalog contract (events declaring >= 1 mutable field /
/// total fields), `mutable_before_wired(_fields)` the
/// subset whose before phase fires today,
/// `mutable_today(_fields)` what remains after removing
/// [`MUTABLE_REWRITE_NOT_HONOURED`], and
/// `mutable_not_before_wired` +
/// `mutable_rewrite_not_honoured(_fields)` name the gap.
/// Today: unwired 120, before_wired 66, after_wired 94,
/// cancellable 189 catalog / 65 today / 124 not honoured,
/// mutable 144 catalog events (194 fields) / 59
/// before-wired (88 fields) / 53 today (72 fields) /
/// 85 not before-wired / 14 rewrite-not-honoured events
/// (16 fields) — all pinned by unit test, none of them
/// hand-typed into the payload.
pub fn event_counts_json() -> Json {
    let (catalog, wired, next, unqueued) = event_counts();
    let split = |phases: &str| {
        WIRED_PHASES.iter().filter(|(_, p)| *p == phases).count()
    };
    let phase_total = |phase: &str| {
        WIRED_PHASES.iter()
            .filter(|(_, p)| p.split('|').any(|x| x == phase))
            .count()
    };
    let cancellable_catalog = EVENT_CATALOG.iter()
        .filter(|e| e.cancellable).count();
    let canc_today = EVENT_CATALOG.iter()
        .filter(|e| cancellable_today(e.name)).count();
    // Mutable honesty, derived like cancellable above:
    // catalog contract vs before-wired vs actually
    // rewritable today (not-honoured fields removed).
    let mutable_catalog = EVENT_CATALOG.iter()
        .filter(|e| !e.mutable.is_empty()).count();
    let mutable_catalog_fields: usize = EVENT_CATALOG.iter()
        .map(|e| e.mutable.len()).sum();
    let mutable_before_wired = EVENT_CATALOG.iter()
        .filter(|e| !e.mutable.is_empty()
            && phase_wired(e.name, "before")).count();
    let mutable_before_wired_fields: usize =
        EVENT_CATALOG.iter()
            .filter(|e| phase_wired(e.name, "before"))
            .map(|e| e.mutable.len()).sum();
    let mutable_today_events = EVENT_CATALOG.iter()
        .filter(|e| !mutable_today(e.name).is_empty()).count();
    let mutable_today_fields: usize = EVENT_CATALOG.iter()
        .map(|e| mutable_today(e.name).len()).sum();
    let mutable_not_honoured_fields: usize =
        MUTABLE_REWRITE_NOT_HONOURED.iter()
            .map(|(_, fields)| fields.len()).sum();
    // Per-category catalog/wired/unwired, first-seen order.
    let mut categories: Vec<&str> = Vec::new();
    for e in EVENT_CATALOG {
        if !categories.contains(&e.category) {
            categories.push(e.category);
        }
    }
    let by_category: Vec<Json> = categories.iter().map(|cat| {
        let total = EVENT_CATALOG.iter()
            .filter(|e| e.category == *cat).count();
        let wired_in = EVENT_CATALOG.iter()
            .filter(|e| e.category == *cat && e.wired).count();
        json!({
            "category": cat, "catalog": total,
            "wired": wired_in, "unwired": total - wired_in,
        })
    }).collect();
    json!({
        "catalog": catalog, "wired": wired,
        "unwired": catalog - wired,
        "next_wave": next, "unqueued": unqueued,
        "wired_before_after": split("before|after"),
        "wired_before_only": split("before"),
        "wired_after_only": split("after"),
        "before_wired": phase_total("before"),
        "after_wired": phase_total("after"),
        "cancellable_catalog": cancellable_catalog,
        "cancellable_today": canc_today,
        "cancellable_not_honoured":
            cancellable_catalog - canc_today,
        "mutable_catalog": mutable_catalog,
        "mutable_catalog_fields": mutable_catalog_fields,
        "mutable_before_wired": mutable_before_wired,
        "mutable_before_wired_fields":
            mutable_before_wired_fields,
        "mutable_today": mutable_today_events,
        "mutable_today_fields": mutable_today_fields,
        "mutable_not_before_wired":
            mutable_catalog - mutable_before_wired,
        "mutable_rewrite_not_honoured":
            MUTABLE_REWRITE_NOT_HONOURED.len(),
        "mutable_rewrite_not_honoured_fields":
            mutable_not_honoured_fields,
        "by_category": by_category,
        "next_wave_events": NEXT_WAVE_EVENTS,
    })
}

/// Wired total if waves `1..=wave` all land verified.
/// Waves 1 (S) and 2 (M) already landed (101 today, which
/// also counts the 3 X-class after-observe promotions
/// tame/leash/unleash plus the snapshot hand-swap edge);
/// wave 3 (the 5 remaining X events) -> 106. A target,
/// not a claim.
pub fn wave_wired_target(wave: u8) -> usize {
    WIRED_PHASES.len() + NEXT_WAVE_HOOKS.iter()
        .filter(|h| h.wave <= wave).count()
}

/// May `fire_next_wave_before/after` dispatch this phase?
/// Three sources, in order: (1) a phase already wired in
/// [`WIRED_PHASES`] — promoted events keep dispatching
/// through the historical next-wave entry points, so
/// server.rs call sites needed no rename when their row
/// moved; (2) a remaining [`NEXT_WAVE_EVENTS`] row (the 5
/// X events, dispatch-ready but NOT wired); (3) a
/// [`SNAPSHOT_AFTER_EVENTS`] partial-phase completion.
/// The catalog must declare the phase, and an after-only
/// wired event's before phase stays refused (fail-closed):
/// dispatchable never implies a phase fires that
/// [`WIRED_PHASES`] does not claim, except the explicitly
/// queued X/snapshot completions in (2)/(3).
pub fn next_wave_dispatchable(event: &str, phase: &str) -> bool {
    next_wave_dispatchable_canonical(
        &canonical_event_cow(event), phase)
}

/// [`next_wave_dispatchable`] for a name already
/// canonicalised at dispatch entry: wired/catalog
/// lookups only, no repeated normalisation.
fn next_wave_dispatchable_canonical(
    canonical: &str, phase: &str,
) -> bool {
    (phase_wired_canonical(canonical, phase)
        || NEXT_WAVE_EVENTS.contains(&canonical)
        || SNAPSHOT_AFTER_EVENTS.contains(&canonical))
        && event_def_canonical(canonical)
            .map(|d| d.phases.split('|').any(|p| p == phase))
            .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// 072-wave2-C: wire-ready next events (beyond the wired set).
// The catalog above already names every event + its exact hook;
// this section gives the integrator one-call payload builders and
// outcome appliers so each remaining server.rs hook is 3-6 lines:
//   if mgr.has_listeners("inventory.smelt", "before") {
//       let ev = mgr.fire_next_wave_before("inventory.smelt",
//           plugins::inventory_event_payload(player_json,
//               json!({"result": result, "xp": xp})));
//       let Some(ev) = ev else { /* cancelled: stall */ };
//       let out = plugins::event_outcome("inventory.smelt", &ev);
//       result = out.str_or("result", &result);
//       xp = out.i64_or("xp", xp, 0, 100000);
//   }
//   mgr.fire_next_wave_after("inventory.smelt", finals);
// Mutation whitelist / priorities / deadlines stay in the bus;
// outcome extraction only *validates* what a handler rewrote, so a
// plugin cannot push NaN velocity, a 10^9 count, or a gamemode 99
// into the server through a mutable field.
// ---------------------------------------------------------------------------

/// Remaining wiring queue: only the 5 X-class events
/// (2026-12-16; the other 25 of the original 30 were
/// verified in server.rs and promoted to [`WIRED_PHASES`]).
/// Every name is in EVENT_CATALOG, currently unwired, and
/// dispatch-ready from this file: `has_listeners` gate,
/// `fire_next_wave_before/after`, payload builders and
/// [`event_outcome`] all work today — what is missing is
/// the gate/effect channel out of entities.rs/
/// containers.rs tick code (see [`NEXT_WAVE_X_EVENTS`]).
/// Hot-path rows (move_item is hopper-rate) must keep the
/// `has_listeners` gate before building payloads; pass the
/// bool into the tick fn, never build a payload per hopper
/// tick when nobody listens.
pub const NEXT_WAVE_EVENTS: &[&str] = &[
    "entity.projectile_hit", "entity.transform",
    "inventory.smelt", "inventory.brew",
    "inventory.move_item",
];

/// The 5 X events and the exact channel each one needs
/// before its row may move to [`WIRED_PHASES`] — the
/// plugins.rs API is ready, the decision point is not:
///
/// * `entity.projectile_hit` — entities::tick_projectiles
///   collision. Needs a hit-intent gate: tick collects
///   `(projectile, hit_entity|hit_block, position)` intents,
///   server.rs fires before (cancel = no hit effect,
///   projectile flies on / is removed per vanilla), then
///   applies surviving hits and fires after. Payload:
///   `entity_event_payload` with entity/shooter/hit_*.
///   No mutable fields; outcome is cancel-only.
/// * `entity.transform` — entities::convert_mob inside
///   tick/interact. Needs an `EntityEvent::Transformed`
///   (after, with from_type/to_type/cause) plus a tick
///   gate for before (cancel = stay unconverted; the
///   cure/zombify timer must not immediately re-fire).
/// * `inventory.smelt` / `inventory.brew` — containers.rs
///   furnace/brewing tick. Needs a `ContainerEffect` queue:
///   tick emits `Smelt{pos, input, result, xp}` /
///   `Brew{pos, ingredient, results}` intents instead of
///   committing, server.rs fires before (cancel = stall
///   this tick, result/xp/results rewrites via
///   [`event_outcome`] `str_or`/`i64_or`/`str_list_or`),
///   then commits and fires after. One queue serves both.
/// * `inventory.move_item` — containers.rs hopper/dropper
///   tick, hopper-rate. Same `ContainerEffect` queue with
///   `MoveItem{from, to, item, count}`; the tick takes a
///   `has_listeners` bool so the no-plugin path allocates
///   nothing. Cancel/count/item rewrites apply at commit;
///   multi-site duplicates dedup via
///   `PluginManager::fire_after_once` / `_dedup_key`.
///
/// Until that channel lands, `cancellable_before` stays
/// false for all five and no server.rs-only claim is
/// honest: firing after from a diff would repeat the
/// tame/leash after-observe pattern, which is exactly how
/// those three were promoted (after-only, before owed) —
/// an integrator may do the same here, but must move the
/// row as after-only and keep the before gap in the
/// wiring text, never as before|after.
pub const NEXT_WAVE_X_EVENTS: &[&str] = NEXT_WAVE_EVENTS;

/// Is `event` a remaining X event whose plugins.rs side
/// (gate + dispatch + outcome) is ready, pending only the
/// entities/containers channel? False once promoted.
pub fn next_wave_x_ready(event: &str) -> bool {
    let canonical = canonical_event_cow(event);
    NEXT_WAVE_X_EVENTS.contains(&&*canonical)
        && next_wave_hook(&canonical)
            .map(|h| h.class == "X" && h.wave == 3
                && !h.cancellable_before)
            .unwrap_or(false)
        && next_wave_dispatchable_canonical(
            &canonical, "before")
        && next_wave_dispatchable_canonical(
            &canonical, "after")
        && !event_def_canonical(&canonical)
            .map(|d| d.wired).unwrap_or(true)
}

/// Duplicate-after guard, claim side — guidance for the
/// server.rs integrator, per [`SNAPSHOT_AFTER_EVENTS`]
/// event: what the server funnel covers today and what
/// must be verified before calling
/// `PluginManager::claim_server_after`. `None` for
/// non-snapshot events (nothing to claim). As of the
/// 2026-12-16 reconciliation server.rs claims NONE of
/// them, which is correct: the guard already delivers
/// exactly one after per action, and every funnel below
/// still misses a cause the snapshot diff catches.
/// Claiming is an optimisation for payload richness
/// (server payloads carry bed position / reason / slot
/// names the snapshot lacks), never a correctness fix —
/// note the server wrapper snapshots immediately before
/// firing its after, so today the snapshot payload usually
/// wins the guard race and the richer server after is the
/// one suppressed. Claim only after auditing every write
/// to the underlying state, then call once at startup:
///
/// ```ignore
/// // server.rs, after PluginManager::new + load_all:
/// assert!(game.plugins.claim_server_after(
///     "player.sneak_toggle"));
/// ```
///
/// `release_server_after` undoes a claim at runtime;
/// `server_after_claimed` reports current state. A claim
/// never affects the before phase.
pub fn snapshot_after_claim_guidance(event: &str)
    -> Option<&'static str>
{
    Some(match normalize_event_name(event).as_str() {
        "player.bed_enter" =>
            "DO NOT CLAIM YET: funnel = bed interact before \
             begin_sleep; first verify no other path sets \
             sleeping=true (command/plugin/dimension), \
             which only the snapshot edge would catch",
        "player.bed_leave" =>
            "DO NOT CLAIM YET: funnels = wake_player + \
             damage wake; night-skip/death/quit/dimension \
             wakes outside those funnels still rely on \
             the snapshot edge",
        "player.sneak_toggle" | "player.sprint_toggle" =>
            "DO NOT CLAIM YET: funnel = handle_auth_input \
             flag edges; verify no plugin/command/vehicle \
             path writes the pose state directly before \
             claiming (closest to claimable of them)",
        "player.level_change" =>
            "DO NOT CLAIM: no server.rs funnel exists; \
             snapshot xp_level diff is the only source",
        "entity.combust" =>
            "DO NOT CLAIM: funnel = ignite_player, players \
             only; mob ignition (entities.rs fire_ticks) \
             and direct fire_ticks writes are owed",
        "entity.gliding_toggle" =>
            "DO NOT CLAIM: no server.rs funnel exists; \
             snapshot pose.gliding diff (players only) is \
             the only source, mob glide edges are owed",
        "entity.swim_toggle" =>
            "DO NOT CLAIM: no server.rs funnel exists; \
             snapshot pose.swimming diff (players only) is \
             the only source, mob swim edges are owed",
        "player.swap_hand_items" =>
            "DO NOT CLAIM: no server.rs funnel exists; \
             snapshot inventory hand diff (both hands \
             occupied, exact exchange) is the only source, \
             empty-hand swaps are owed",
        "player.dimension_change" =>
            "DO NOT CLAIM: no server.rs after funnel \
             exists (server side is the before gate in \
             change_dimension/portal travel); snapshot \
             dimension diff is the only after source",
        "inventory.armor_change" =>
            "DO NOT CLAIM: server diff is silent on death \
             clears and first sighting, and click/drag \
             armor changes have no before phase yet; \
             death/respawn/restore afters come from the \
             snapshot diff",
        "player.exp_change" =>
            "DO NOT CLAIM: the only other after is the \
             player.add_xp host-call queued after in this \
             file; orb/command/enchant/death XP changes \
             are seen only by the snapshot xp_total diff",
        "player.food_change" =>
            "DO NOT CLAIM: the only other afters are the \
             player.set_food/set_saturation host-call \
             queued afters in this file; eating/survival \
             food changes are seen only by the snapshot \
             food/saturation diff",
        _ => return None,
    })
}

/// Exact integrator hook for one remaining
/// [`NEXT_WAVE_EVENTS`] event (mirrored here so the claim
/// table and the hook plan cannot drift apart silently —
/// a unit test pins this table to `NEXT_WAVE_EVENTS`
/// exactly). All five are class X: decision point inside
/// entities.rs/containers.rs tick code, so a cancellable
/// before phase needs a new gate/effect channel there
/// first (see [`NEXT_WAVE_X_EVENTS`]); claiming one from
/// server.rs alone would be false. None of the five fire
/// yet. When a hook lands, move the row out of
/// `NEXT_WAVE_EVENTS`/`NEXT_WAVE_HOOKS` and into
/// [`WIRED_PHASES`] in the same change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NextWaveHook {
    pub event: &'static str,
    pub class: &'static str,
    /// Plan wave: 1 = S, 2 = M (both landed, 101 wired
    /// with the snapshot hand-swap edge),
    /// 3 = X (101->106, needs entities/containers channel).
    pub wave: u8,
    /// Can the planned hook honestly cancel before the
    /// action applies? False for all 5 remaining rows:
    /// every one is X-class with no gate/effect channel
    /// yet. Derived per row, pinned by test.
    pub cancellable_before: bool,
    pub hook: &'static str,
}

pub const NEXT_WAVE_HOOKS: &[NextWaveHook] = &[
    NextWaveHook { event: "entity.projectile_hit", class: "X", wave: 3, cancellable_before: false,
        hook: "entities::tick_projectiles collision; cancellable before needs a hit-intent gate channel out of entities.rs (cancel=no hit effect)" },
    NextWaveHook { event: "entity.transform", class: "X", wave: 3, cancellable_before: false,
        hook: "entities::convert_mob inside tick/interact; needs EntityEvent::Transformed for after, tick gate for before (cancel=stay unconverted)" },
    NextWaveHook { event: "inventory.smelt", class: "X", wave: 3, cancellable_before: false,
        hook: "containers.rs furnace tick; cancellable before needs ContainerEffect queue out of containers.rs (cancel=stall, result/xp rewrite at commit)" },
    NextWaveHook { event: "inventory.brew", class: "X", wave: 3, cancellable_before: false,
        hook: "containers.rs brewing tick; same ContainerEffect queue as inventory.smelt (cancel=no brew, results rewrite at commit)" },
    NextWaveHook { event: "inventory.move_item", class: "X", wave: 3, cancellable_before: false,
        hook: "containers.rs hopper/dropper tick (hot: pass has_listeners bool in); cancel/count/item rewrite only via ContainerEffect queue" },
];

/// Integrator hook row for a remaining next-wave event.
pub fn next_wave_hook(event: &str) -> Option<&'static NextWaveHook> {
    let canonical = canonical_event_cow(event);
    NEXT_WAVE_HOOKS.iter().find(|h| h.event == &*canonical)
}

/// Plan wave (1/2/3) of a remaining next-wave event.
pub fn next_wave_wave(event: &str) -> Option<u8> {
    next_wave_hook(event).map(|h| h.wave)
}

/// Honest cancellable-before for a remaining next-wave
/// event (see [`NextWaveHook::cancellable_before`]);
/// false for wired/unqueued/unknown names.
pub fn next_wave_cancellable_before(event: &str) -> bool {
    next_wave_hook(event)
        .map(|h| h.cancellable_before).unwrap_or(false)
}

/// BH wave5: machine-readable gate/effect channel contract
/// for one remaining X event — what the owner file
/// (entities.rs / containers.rs, NOT this file) must add
/// so server.rs can fire before, apply/cancel, then fire
/// after. This table is a contract, not wiring: adding a
/// row here, dispatching through `fire_next_wave_*`, or a
/// passing unit test never moves the 101/223 wired count.
/// Promotion requires the channel to exist AND server.rs
/// to actually fire the phase at a verified trigger site,
/// with the row moving into [`WIRED_PHASES`] in that same
/// merge (see [`x_promotable_phases`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XChannelContract {
    pub event: &'static str,
    /// File whose tick code owns the decision point.
    pub owner: &'static str,
    /// Intent/effect type that file must emit instead of
    /// committing inline (one shared queue per owner).
    pub channel: &'static str,
    /// What the intent carries (catalog payload fields).
    pub intent: &'static str,
    /// What server.rs does with a surviving (non-cancelled)
    /// intent, incl. which rewrites it applies via
    /// [`event_outcome`], before firing after.
    pub commit: &'static str,
    /// Exact effect of a cancelled before phase; the
    /// owner must leave world state as stated here.
    pub cancel_effect: &'static str,
    /// Mutable fields honoured at commit; pinned by test
    /// to the catalog row, in catalog order.
    pub mutable: &'static [&'static str],
    /// True only for hopper-rate rows: the tick fn takes a
    /// `has_listeners` bool and allocates/builds nothing
    /// when nobody listens.
    pub hot_path_gate: bool,
    /// `_dedup_key` shape for one-action-one-after when
    /// several sites could fire the same action.
    pub dedup_key: &'static str,
}

/// The 5 X contracts, in [`NEXT_WAVE_EVENTS`] order
/// (pinned by test). Owners: 2 entities, 3 containers
/// sharing one `ContainerEffect` queue.
pub const X_CHANNEL_CONTRACTS: &[XChannelContract] = &[
    XChannelContract {
        event: "entity.projectile_hit", owner: "entities.rs",
        channel: "ProjectileHitIntent",
        intent: "tick_projectiles collects {entity, shooter, \
            hit_entity, hit_block, position} per collision \
            instead of applying damage/effects inline; \
            exactly one of hit_entity/hit_block is non-null",
        commit: "server.rs fires before, applies surviving \
            hits (damage/effects/projectile removal as \
            vanilla), then fires after with final values; \
            cancel-only, no mutable rewrites",
        cancel_effect: "no hit effect at all (no damage, no \
            status effect, no block interaction); the \
            projectile flies on or is removed exactly as \
            the vanilla miss path for that projectile type",
        mutable: &[], hot_path_gate: false,
        dedup_key: "projectile_hit:{entity_id}:{tick}",
    },
    XChannelContract {
        event: "entity.transform", owner: "entities.rs",
        channel: "EntityTransformIntent (+ EntityEvent::Transformed for after)",
        intent: "convert_mob callers (tick cure/zombify, \
            lightning, interact) emit {entity, from_type, \
            to_type, cause} before mutating the mob",
        commit: "server.rs fires before, runs the existing \
            conversion for surviving intents, then fires \
            after from EntityEvent::Transformed with the \
            resulting entity; cancel-only, no rewrites",
        cancel_effect: "mob stays unconverted and the \
            cure/zombify timer is suppressed/restarted so \
            the same conversion does not re-fire next tick",
        mutable: &[], hot_path_gate: false,
        dedup_key: "transform:{entity_id}:{cause}:{tick}",
    },
    XChannelContract {
        event: "inventory.smelt", owner: "containers.rs",
        channel: "ContainerEffect::Smelt",
        intent: "furnace tick emits {position, input, \
            result, xp, dimension} when a smelt would \
            finish, instead of consuming input/committing",
        commit: "server.rs fires before, applies result/xp \
            rewrites via event_outcome (str_or/i64_or, \
            clamped), commits output+xp, fires after",
        cancel_effect: "stall this tick only: input and \
            fuel untouched, no output, no xp, progress \
            not reset (a later tick may retry)",
        mutable: &["result", "xp"], hot_path_gate: false,
        dedup_key: "smelt:{dimension}:{x},{y},{z}:{tick}",
    },
    XChannelContract {
        event: "inventory.brew", owner: "containers.rs",
        channel: "ContainerEffect::Brew (same queue as Smelt)",
        intent: "brewing tick emits {position, ingredient, \
            results, dimension} when a brew would finish, \
            instead of consuming ingredient/committing",
        commit: "server.rs fires before, applies results \
            rewrite via event_outcome str_list_or, commits \
            bottles, fires after with final results",
        cancel_effect: "no brew: ingredient and fuel \
            untouched, bottles unchanged, no partial \
            result set is ever committed",
        mutable: &["results"], hot_path_gate: false,
        dedup_key: "brew:{dimension}:{x},{y},{z}:{tick}",
    },
    XChannelContract {
        event: "inventory.move_item", owner: "containers.rs",
        channel: "ContainerEffect::MoveItem (same queue as Smelt)",
        intent: "hopper/dropper tick emits {from_position, \
            to_position, item, count, cause} per transfer \
            instead of moving items inline; tick takes a \
            has_listeners bool (hopper-rate hot path)",
        commit: "server.rs fires before, applies count/item \
            rewrites via event_outcome (i64_or clamped to \
            stack size, str_or), moves exactly that many, \
            fires after; no-listener path allocates nothing",
        cancel_effect: "no transfer at all: source and \
            destination stacks byte-identical, no partial \
            move, cooldown behaviour unchanged",
        mutable: &["count", "item"], hot_path_gate: true,
        dedup_key: "move_item:{from}->{to}:{tick}",
    },
];

/// Channel contract for a remaining X event; `None` for
/// wired, unqueued or unknown names (alias-aware).
pub fn x_channel_contract(
    event: &str,
) -> Option<&'static XChannelContract> {
    let canonical = canonical_event_cow(event);
    X_CHANNEL_CONTRACTS.iter()
        .find(|c| c.event == &*canonical)
}

/// BH wave5 promotion rule, the only honest way an X row
/// leaves the queue: `server_fires_before/after` must be
/// verified server.rs trigger sites (not dispatch
/// readiness, not a test, not this contract table).
/// Neither phase fired -> `None`, count stays 101/223.
/// After-only is promotable as `"after"` (the
/// tame/leash/unleash pattern) with the before gap kept
/// in the wiring text; `"before|after"` requires both.
pub fn x_promotable_phases(
    event: &str,
    server_fires_before: bool,
    server_fires_after: bool,
) -> Option<&'static str> {
    x_channel_contract(event)?;
    match (server_fires_before, server_fires_after) {
        (true, true) => Some("before|after"),
        (true, false) => Some("before"),
        (false, true) => Some("after"),
        (false, false) => None,
    }
}

/// Outcome of [`PluginManager::gate_x_intent`]: the three
/// ways an X intent can end, kept distinct so the owner
/// channel never mistakes its own bug for a plugin cancel.
#[derive(Clone, Debug, PartialEq)]
pub enum XGate {
    /// Commit this payload's rewrites (via [`event_outcome`]).
    Proceed(Json),
    /// A handler cancelled: apply the contract
    /// `cancel_effect`, commit nothing.
    Cancelled,
    /// Non-X event or intent missing catalog fields:
    /// commit nothing; the channel has a bug.
    Invalid,
}

/// Build a contract-conforming X payload: `extra` must be
/// an object carrying every catalog payload field for the
/// event (a field may be null where the contract says so,
/// e.g. `hit_block` on an entity hit, but the key must be
/// present so handlers never guess). Returns `None` for
/// non-X events, non-objects, or a missing field — the
/// integrator must not fire a half-shaped payload.
/// `cancelled:false` is inserted when absent.
pub fn x_channel_payload(event: &str, extra: Json)
    -> Option<Json>
{
    let contract = x_channel_contract(event)?;
    let def = event_def_canonical(contract.event)?;
    if !extra.is_object()
        || def.payload.split(", ")
            .any(|field| extra.get(field).is_none())
    {
        return None;
    }
    Some(merge_payload(json!({}), extra))
}

/// How long a delivered after suppresses its duplicate
/// from the other source. The server wrapper snapshots
/// immediately before firing its after, so duplicates land
/// within one call; 3 s also covers a periodic snapshot
/// refresh racing the funnel, without eating a legitimate
/// same-state repeat much later.
const AFTER_GUARD_TTL_SECS: u64 = 3;

/// Guard key `actor|signature` for one after payload, or
/// None when the payload cannot be keyed honestly. Actor:
/// player/entity record id, else name (lowercased).
/// Signature is the resulting state both sources agree on
/// despite different payload shapes (snapshot armor
/// `slot=36+idx` + item record vs server `slot=idx` + item
/// name string; snapshot combust `duration=null` vs server
/// ticks — duration therefore excluded). An explicit
/// string `_dedup_key` keys any event as `actor|dedup:key`
/// (actor may be empty then; the key itself must already
/// be unique per action).
fn after_guard_key(event: &str, payload: &Json) -> Option<String> {
    let actor = ["player", "entity"].iter()
        .find_map(|k| payload.get(k))
        .and_then(|rec| {
            rec.get("id").and_then(|v| v.as_i64())
                .map(|id| format!("id:{}", id))
                .or_else(|| rec.get("name")
                    .and_then(|v| v.as_str())
                    .filter(|n| !n.is_empty())
                    .map(|n| format!(
                        "name:{}", n.to_lowercase())))
        })
        .unwrap_or_default();
    if let Some(key) = payload.get("_dedup_key")
        .and_then(|v| v.as_str()).filter(|k| !k.is_empty())
    {
        return Some(format!("{}|dedup:{}", actor, key));
    }
    if actor.is_empty()
        || !SNAPSHOT_AFTER_EVENTS.contains(&event)
    {
        return None;
    }
    let flag = |field: &str| payload.get(field)
        .and_then(|v| v.as_bool());
    let sig = match event {
        "player.bed_enter" => "sleeping=true".to_string(),
        "player.bed_leave" => "sleeping=false".to_string(),
        "player.sneak_toggle" =>
            format!("sneaking={}", flag("sneaking")?),
        "player.sprint_toggle" =>
            format!("sprinting={}", flag("sprinting")?),
        "entity.combust" => "on_fire=true".to_string(),
        "entity.gliding_toggle" =>
            format!("gliding={}", flag("gliding")?),
        "entity.swim_toggle" =>
            format!("swimming={}", flag("swimming")?),
        "player.dimension_change" => format!(
            "to_dimension={}",
            payload.get("to_dimension")
                .and_then(|v| v.as_i64())?),
        "player.level_change" => format!(
            "new_level={}",
            payload.get("new_level")
                .and_then(|v| v.as_i64())?),
        "player.exp_change" => {
            let total = payload.get("xp_total")
                .and_then(|v| v.as_i64())
                .or_else(|| {
                    let old = payload.get("player")?
                        .get("xp_total")?.as_i64()?;
                    let amount = payload.get("amount")?
                        .as_i64()?;
                    Some(old + amount)
                })?;
            format!("xp_total={}", total)
        }
        "player.food_change" => {
            // Saturation excluded: a set_food host call
            // may omit it (null) while the snapshot
            // payload always carries the real value.
            let food = payload.get("food")
                .and_then(|v| v.as_f64())?;
            if food.fract() == 0.0 {
                format!("food={}", food as i64)
            } else {
                format!("food={}", food)
            }
        }
        "player.swap_hand_items" => {
            let item = |field: &str| match payload.get(field) {
                Some(Json::String(name)) => name.clone(),
                Some(rec) => rec.get("item")
                    .and_then(|v| v.as_str())
                    .unwrap_or("null").to_string(),
                None => "null".to_string(),
            };
            format!("main={};off={}",
                item("main_hand"), item("off_hand"))
        }
        "inventory.armor_change" => {
            let slot = payload.get("slot")
                .and_then(|v| v.as_i64())?;
            let slot = if (36..40).contains(&slot) {
                slot - 36
            } else {
                slot
            };
            let item = match payload.get("new_item") {
                Some(Json::String(name)) => name.clone(),
                Some(rec) => rec.get("item")
                    .and_then(|v| v.as_str())
                    .unwrap_or("null").to_string(),
                None => "null".to_string(),
            };
            format!("slot={};new={}", slot, item)
        }
        _ => return None,
    };
    Some(format!("{}|{}", actor, sig))
}

/// `player.level_change` payloads from one snapshot refresh:
/// diff `xp_level` (player_json_full feed; `level`/
/// `experience_level` aliases accepted, same as the
/// `player.xp` read) per player identity (id, else name
/// case-insensitive). First sighting (join/restore) and
/// records without a level on either side fire nothing —
/// never invent a level. Intermediate levels between two
/// snapshots coalesce into one old->new payload.
/// Same player across two snapshots: id when both records
/// carry one, else name case-insensitive (never empty).
fn same_snapshot_player(a: &Json, b: &Json) -> bool {
    match (a.get("id").and_then(|v| v.as_i64()),
           b.get("id").and_then(|v| v.as_i64())) {
        (Some(x), Some(y)) => x == y,
        _ => {
            // Borrow, don't allocate: this runs per
            // old×new pair in the snapshot diffs, and
            // `s()` cloned both names on every compare.
            let na = a.get("name").and_then(|v| v.as_str())
                .unwrap_or("");
            let nb = b.get("name").and_then(|v| v.as_str())
                .unwrap_or("");
            !na.is_empty() && na.eq_ignore_ascii_case(nb)
        }
    }
}

/// First-match identity lookup over the old snapshot for
/// the two diffs below. They each scanned old×new with
/// [`same_snapshot_player`] on every snapshot refresh
/// (twice per refresh when both level and edge listeners
/// exist), so a large player list paid quadratic compares
/// even when nothing changed. Above a small product the
/// old records are indexed once and each new record is
/// one hash lookup; below it the linear scan stays (no
/// hashmap/lowercase allocations for a handful of
/// players). The index preserves first-match exactly:
/// a new record with an id matches the earlier of the
/// first old record with that id and the first id-less
/// old record with its name (both-id records match on id
/// alone, an id-less old record falls back to name); a
/// new record without an id matches the first old record
/// with its name, id or not. Empty names never match.
/// `to_ascii_lowercase` keys are equality-equivalent to
/// the `eq_ignore_ascii_case` name compare.
struct SnapshotPlayerIndex<'a> {
    old: &'a [Json],
    by_id: HashMap<i64, usize>,
    by_name: HashMap<String, usize>,
    by_name_no_id: HashMap<String, usize>,
    indexed: bool,
}

impl<'a> SnapshotPlayerIndex<'a> {
    fn new(old: &'a [Json], new_len: usize) -> Self {
        let indexed =
            old.len().saturating_mul(new_len) > 4096;
        let mut index = SnapshotPlayerIndex {
            old,
            by_id: HashMap::new(),
            by_name: HashMap::new(),
            by_name_no_id: HashMap::new(),
            indexed,
        };
        if indexed {
            for (pos, rec) in old.iter().enumerate() {
                let id = rec.get("id")
                    .and_then(|v| v.as_i64());
                if let Some(id) = id {
                    index.by_id.entry(id).or_insert(pos);
                }
                let name = rec.get("name")
                    .and_then(|v| v.as_str()).unwrap_or("");
                if !name.is_empty() {
                    let key = name.to_ascii_lowercase();
                    index.by_name
                        .entry(key.clone()).or_insert(pos);
                    if id.is_none() {
                        index.by_name_no_id
                            .entry(key).or_insert(pos);
                    }
                }
            }
        }
        index
    }

    fn find(&self, rec: &Json) -> Option<&'a Json> {
        if !self.indexed {
            return self.old.iter()
                .find(|o| same_snapshot_player(o, rec));
        }
        let name = rec.get("name")
            .and_then(|v| v.as_str()).unwrap_or("");
        let key = (!name.is_empty())
            .then(|| name.to_ascii_lowercase());
        let pos = match rec.get("id")
            .and_then(|v| v.as_i64())
        {
            Some(id) => [
                self.by_id.get(&id).copied(),
                key.as_ref().and_then(|k| {
                    self.by_name_no_id.get(k).copied()
                }),
            ].into_iter().flatten().min(),
            None => key.as_ref().and_then(|k| {
                self.by_name.get(k).copied()
            }),
        };
        pos.map(|pos| &self.old[pos])
    }
}

pub fn level_change_payloads(old_players: &Json, new_players: &Json)
    -> Vec<Json>
{
    let level = |rec: &Json| ["xp_level", "level", "experience_level"]
        .iter().find_map(|k| rec.get(k).and_then(|v| v.as_i64()));
    let (Some(old), Some(new)) =
        (old_players.as_array(), new_players.as_array())
    else {
        return Vec::new();
    };
    let index = SnapshotPlayerIndex::new(old, new.len());
    new.iter().filter_map(|rec| {
        let new_level = level(rec)?;
        let prev = index.find(rec)?;
        let old_level = level(prev)?;
        (old_level != new_level).then(|| {
            player_event_payload(rec.clone(), json!({
                "old_level": old_level, "new_level": new_level,
                "xp_total": rec.get("xp_total").cloned()
                    .unwrap_or_else(|| json!(null)),
                "source": "snapshot",
            }))
        })
    }).collect()
}

/// Snapshot-diff after payloads from one snapshot refresh:
/// pose edges (`sleeping` -> bed_enter/bed_leave, `sneaking`,
/// `sprinting`, `gliding`, `swimming`, rising `on_fire` ->
/// entity.combust, players only), the vitals diffs
/// (`xp_total` -> player.exp_change amount=observed delta,
/// `food`/`saturation` -> player.food_change; both after
/// only, natural before/cancel stays unwired), the
/// `dimension` diff
/// (player.dimension_change after; its before phase is the
/// server.rs gate), `inventory.armor`
/// slot diffs (armor_change) and the exact main/offhand
/// stack exchange (player.swap_hand_items, both hands
/// occupied, same selected slot — an empty-hand equip is
/// not a swap and identical stacks are indistinguishable),
/// per player identity ([`same_snapshot_player`]). The pose/
/// armor feed is server.rs `plugin_player_record`; a record
/// missing the field on either side, and first sighting
/// (join/restore), fire nothing — never invent a state.
/// Snapshot cadence bounds honesty: brief toggles between
/// refreshes coalesce/miss and armor diffs carry no cause
/// (death/respawn/restore/plugin set look the same), which
/// each catalog row's wiring text names. Before phases stay
/// unwired: nothing here can cancel or rewrite the action.
pub fn snapshot_edge_payloads(old_players: &Json, new_players: &Json)
    -> Vec<(&'static str, Json)>
{
    let pose = |rec: &Json, field: &str| {
        rec.get("pose").and_then(|p| p.get(field))
            .and_then(|v| v.as_bool())
    };
    let (Some(old), Some(new)) =
        (old_players.as_array(), new_players.as_array())
    else {
        return Vec::new();
    };
    let index = SnapshotPlayerIndex::new(old, new.len());
    let mut out: Vec<(&'static str, Json)> = Vec::new();
    for rec in new {
        let Some(prev) = index.find(rec) else {
            continue;
        };
        // Borrowed: cloned only into a payload that
        // actually fires, not for every matched player
        // on every snapshot refresh.
        static NULL: Json = Json::Null;
        let position = rec.get("position").unwrap_or(&NULL);
        if let (Some(was), Some(now)) =
            (pose(prev, "sleeping"), pose(rec, "sleeping"))
        {
            if was != now {
                out.push((
                    if now { "player.bed_enter" }
                    else { "player.bed_leave" },
                    player_event_payload(rec.clone(), json!({
                        "position": position.clone(),
                        "sleeping": now,
                        "source": "snapshot",
                    })),
                ));
            }
        }
        for (field, event) in [
            ("sneaking", "player.sneak_toggle"),
            ("sprinting", "player.sprint_toggle"),
        ] {
            if let (Some(was), Some(now)) =
                (pose(prev, field), pose(rec, field))
            {
                if was != now {
                    let mut extra = json!({"source": "snapshot"});
                    extra[field] = json!(now);
                    out.push((event, player_event_payload(
                        rec.clone(), extra)));
                }
            }
        }
        for (field, event) in [
            ("gliding", "entity.gliding_toggle"),
            ("swimming", "entity.swim_toggle"),
        ] {
            if let (Some(was), Some(now)) =
                (pose(prev, field), pose(rec, field))
            {
                if was != now {
                    let mut extra =
                        json!({"source": "snapshot"});
                    extra[field] = json!(now);
                    out.push((event, entity_event_payload(
                        rec.clone(), extra)));
                }
            }
        }
        if let (Some(false), Some(true)) =
            (pose(prev, "on_fire"), pose(rec, "on_fire"))
        {
            out.push(("entity.combust", entity_event_payload(
                // duration null: fire_ticks not in snapshot.
                rec.clone(), json!({
                    "duration": null,
                    "cause": "snapshot",
                    "on_fire": true,
                    "source": "snapshot",
                }))));
        }
        // Dimension change: both records must carry a real
        // Bedrock dimension (0..=2); first sighting never
        // reaches here (no prev), and a missing/out-of-range
        // value fires nothing rather than inventing a hop.
        // Cause (portal/command/respawn/plugin) is not in
        // the snapshot, so it is absent, not guessed.
        let dim = |r: &Json| r.get("dimension")
            .and_then(|v| v.as_i64())
            .filter(|d| (0..=2).contains(d));
        if let (Some(was), Some(now)) = (dim(prev), dim(rec)) {
            if was != now {
                out.push((
                    "player.dimension_change",
                    player_event_payload(rec.clone(), json!({
                        "from_dimension": was,
                        "to_dimension": now,
                        "to_position": position.clone(),
                        "position": position.clone(),
                        "source": "snapshot",
                    })),
                ));
            }
        }
        // Borrowed arrays/items: both armor arrays and
        // every slot used to be deep-cloned per player
        // per refresh even when nothing changed; now
        // only a changed slot clones into its payload
        // (a missing slot still reads as null there).
        fn armor<'a>(r: &'a Json) -> Option<&'a Vec<Json>> {
            r.get("inventory").and_then(|i| i.get("armor"))
                .and_then(|a| a.as_array())
        }
        if let (Some(old_armor), Some(new_armor)) =
            (armor(prev), armor(rec))
        {
            for idx in 0..old_armor.len().max(new_armor.len()) {
                let old_item = old_armor.get(idx)
                    .unwrap_or(&NULL);
                let new_item = new_armor.get(idx)
                    .unwrap_or(&NULL);
                if old_item != new_item {
                    out.push((
                        "inventory.armor_change",
                        // slot: set_item numbering, armor 36..40.
                        inventory_event_payload(rec.clone(), json!({
                            "slot": 36 + idx,
                            "armor_slot": idx,
                            "old_item": old_item,
                            "new_item": new_item,
                            "source": "snapshot",
                        })),
                    ));
                }
            }
        }
        // Vitals: XP total delta (orb/command/enchant/
        // death-reset/plugin all land here; the host-call
        // after for add_xp is duplicate-guarded against
        // this echo). Cause is not in the snapshot, so it
        // is absent, not guessed; a gain and spend between
        // refreshes coalesce into the net delta.
        let xp_total = |r: &Json| {
            ["xp_total", "experience_total"].iter()
                .find_map(|k| r.get(k).and_then(|v| v.as_i64()))
        };
        if let (Some(was), Some(now)) =
            (xp_total(prev), xp_total(rec))
        {
            if was != now {
                out.push((
                    "player.exp_change",
                    player_event_payload(rec.clone(), json!({
                        "amount": now - was,
                        "old_xp_total": was,
                        "xp_total": now,
                        "source": "snapshot",
                    })),
                ));
            }
        }
        // Food/saturation: food is the rounded hunger
        // the record carries (player_json_full feed), so
        // sub-point hunger moves fire nothing; saturation
        // is exact. Either moving fires one payload with
        // both resulting values (saturation null only
        // when the record never carried it).
        let food = |r: &Json| {
            ["food", "hunger"].iter()
                .find_map(|k| r.get(k).and_then(|v| v.as_f64()))
        };
        let saturation = |r: &Json| {
            r.get("saturation").and_then(|v| v.as_f64())
        };
        if let (Some(old_food), Some(new_food)) =
            (food(prev), food(rec))
        {
            let (old_sat, new_sat) =
                (saturation(prev), saturation(rec));
            let sat_moved = match (old_sat, new_sat) {
                (Some(a), Some(b)) => (a - b).abs() > 1e-6,
                _ => false,
            };
            if old_food != new_food || sat_moved {
                out.push((
                    "player.food_change",
                    player_event_payload(rec.clone(), json!({
                        "food": new_food,
                        "old_food": old_food,
                        "saturation": new_sat,
                        "old_saturation": old_sat,
                        "cause": "snapshot",
                        "source": "snapshot",
                    })),
                ));
            }
        }
        // Hand swap: the selected-slot stack and the
        // offhand stack exchange exactly. Both hands must
        // be occupied (right-click equip into an empty
        // offhand is an equip, not a swap), the stacks
        // must differ (identical stacks are
        // indistinguishable from no swap) and the
        // selected slot must not move (a held-slot change
        // plus an offhand edit is not a swap). Count/meta
        // ride the record equality, so a stack that also
        // changed size between refreshes fires nothing.
        // Borrowed stacks (same no-clone-unless-firing
        // rule as armor above): the four stack clones
        // per player per refresh only happen inside
        // the swap payload now.
        fn hands<'a>(r: &'a Json)
            -> Option<(&'a Json, &'a Json, i64)>
        {
            let inv = r.get("inventory")?;
            let slot = inv.get("selected_slot")?
                .as_i64()?.rem_euclid(9);
            let main = inv.get("slots")?.as_array()?
                .get(slot as usize)?;
            let off = inv.get("offhand")?.as_array()?
                .first()?;
            Some((main, off, slot))
        }
        if let (Some((old_main, old_off, old_slot)),
                Some((new_main, new_off, new_slot))) =
            (hands(prev), hands(rec))
        {
            if old_slot == new_slot
                && !old_main.is_null() && !old_off.is_null()
                && old_main != old_off
                && old_main == new_off && old_off == new_main
            {
                out.push((
                    "player.swap_hand_items",
                    player_event_payload(rec.clone(), json!({
                        "main_hand": new_main,
                        "off_hand": new_off,
                        "old_main_hand": old_main,
                        "old_off_hand": old_off,
                        "selected_slot": new_slot,
                        "source": "snapshot",
                    })),
                ));
            }
        }
    }
    out
}

/// `server.load` payload at load_all completion. Version/motd
/// come from the server snapshot when server.rs fed them
/// before load_all, else null — never invented; the plugin
/// API version is always real.
pub fn server_load_payload(server_snapshot: &Json, plugins_enabled: usize)
    -> Json
{
    server_event_payload(json!({
        "version": server_snapshot.get("version").cloned()
            .unwrap_or_else(|| json!(null)),
        "motd": server_snapshot.get("motd").cloned()
            .unwrap_or_else(|| json!(null)),
        "api_version": PLUGIN_API_VERSION,
        "plugins_enabled": plugins_enabled,
        "source": "plugins.load_all",
    }))
}

/// `world.load` payloads at load_all completion: dimensions
/// are preallocated, so one payload per dimension 0/1/2.
/// Seed/world name from the snapshots when fed, else
/// null/"world" (the world.save host-call default).
pub fn world_load_payloads(server_snapshot: &Json, world_snapshot: &Json)
    -> Vec<Json>
{
    let seed = world_snapshot.get("seed")
        .or_else(|| server_snapshot.get("seed")).cloned()
        .unwrap_or_else(|| json!(null));
    let world = world_snapshot.get("world")
        .or_else(|| server_snapshot.get("world"))
        .and_then(|w| w.as_str()).unwrap_or("world").to_string();
    (0..=2).map(|dimension| {
        world_event_payload(dimension, json!({
            "world": world, "seed": seed,
            "source": "plugins.load_all",
        }))
    }).collect()
}

pub fn pos_json(x: f64, y: f64, z: f64) -> Json {
    json!({"x": x, "y": y, "z": z})
}

pub fn block_pos_json(pos: (i32, i32, i32)) -> Json {
    // Built through the upstream vocab record so the shape has
    // one owner (mod_api::BlockPos, re-exported from velors-core).
    let pos = mod_api::BlockPos::new(pos.0, pos.1, pos.2);
    json!({"x": pos.x, "y": pos.y, "z": pos.z})
}

/// Item stack shape used by every payload/snapshot in this API:
/// `{"item": "minecraft:…", "count": n, "meta": m}` or null.
/// The id is validated/namespaced through
/// [`normalize_item_id`] (upstream `mod_api::Identifier`): a
/// bare `"stick"` answers `"minecraft:stick"`, and an id that
/// cannot be an identifier answers null instead of echoing a
/// phantom item into plugin payloads.
pub fn item_json(name: &str, count: i64, meta: i64) -> Json {
    if count <= 0 {
        return Json::Null;
    }
    match normalize_item_id(name) {
        Some(id) => json!({"item": id, "count": count, "meta": meta}),
        None => Json::Null,
    }
}

/// Plugin JSON -> Velors NBT tag (`velors_core::json_nbt`,
/// Java JsonOps->NbtOps rules). Errors are stable
/// `invalid_argument:` strings; nothing is lossily repaired
/// (nested null / >512 containers are refused outright).
pub fn plugin_json_to_nbt_tag(
    value: &Json,
) -> Result<velors_core::nbt::Tag, String> {
    velors_core::json_nbt::json_to_tag(value)
        .map_err(|e| format!("invalid_argument: nbt: {e}"))
}

/// Velors NBT tag -> plugin JSON (`velors_core::json_nbt`,
/// NbtOps->JsonOps). Non-finite numbers and unpaired UTF-16
/// surrogates are refused, never replaced with null/U+FFFD.
pub fn plugin_nbt_tag_to_json(
    tag: &velors_core::nbt::Tag,
) -> Result<Json, String> {
    velors_core::json_nbt::tag_to_json(tag)
        .map_err(|e| format!("invalid_argument: nbt: {e}"))
}

/// Normalise one plugin-supplied `nbt` value through
/// Velors. With `snbt_string`, a string is SNBT (parsed
/// whole, trailing junk refused) — the item-`nbt` and
/// `data.snbt_to_json` shapes; without it a string is a
/// plain JSON string tag (`data.json_to_nbt`). Anything
/// else is JSON converted to a tag and back. Returns
/// `(tag_id, normalised_json)`; the tag itself is
/// discarded iteratively (deep trees, no recursive drop).
fn normalize_plugin_nbt(
    value: &Json, snbt_string: bool,
) -> Result<(u8, Json), String> {
    let tag = match value {
        Json::String(text) if snbt_string => {
            // Single SNBT owner (`velors_command::snbt`):
            // parse_fully is TagParser.parseFully, trailing
            // junk included; the former local parse_snbt +
            // trailing-scan duplicate is deleted.
            velors_command::snbt::parse_fully(text).map_err(|e| {
                format!(
                    "invalid_argument: nbt snbt: {} at {}",
                    e.key, e.cursor
                )
            })?
        }
        _ => plugin_json_to_nbt_tag(value)?,
    };
    let tag_id = tag.id();
    let out = plugin_nbt_tag_to_json(&tag);
    velors_core::nbt::discard_tag(tag);
    Ok((tag_id, out?))
}

/// Clone queued-action args with a present `nbt` field
/// validated/normalised via [`normalize_plugin_nbt`].
/// Absent `nbt` is untouched (existing plugins unchanged).
fn normalize_nbt_arg(args: &Json) -> Result<Json, String> {
    let Some(nbt) = args.get("nbt") else {
        return Ok(args.clone());
    };
    let (_, normalised) = normalize_plugin_nbt(nbt, true)?;
    let mut out = args.clone();
    out["nbt"] = normalised;
    Ok(out)
}

fn merge_payload(base: Json, extra: Json) -> Json {
    let mut out = match base {
        Json::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    if let Json::Object(map) = extra {
        for (k, v) in map {
            out.insert(k, v);
        }
    }
    out.entry("cancelled".to_string())
        .or_insert(json!(false));
    Json::Object(out)
}

/// `{"player": <record>, ...extra, "cancelled": false}`.
pub fn player_event_payload(player: Json, extra: Json) -> Json {
    merge_payload(json!({"player": player}), extra)
}

/// Block payload: name + position + dimension are identity
/// fields (restored by the bus); `extra` carries the mutable
/// fields for the specific event (drop_items, progress, …).
pub fn block_event_payload(
    block: &str, pos: (i32, i32, i32), dimension: i32, extra: Json,
) -> Json {
    // Numeric Bedrock dimension stays for current plugins; the
    // vocab dimension_key/global_pos ride alongside (additive).
    let global = global_pos_from_bedrock(dimension, pos);
    merge_payload(json!({
        "block": block, "position": block_pos_json(pos),
        "dimension": dimension,
        "dimension_key": global.dimension.to_string(),
        "global_pos": {
            "dimension": global.dimension.to_string(),
            "position": block_pos_json(
                (global.pos.x, global.pos.y, global.pos.z)),
        },
    }), extra)
}

pub fn entity_event_payload(entity: Json, extra: Json) -> Json {
    merge_payload(json!({"entity": entity}), extra)
}

pub fn inventory_event_payload(player: Json, extra: Json) -> Json {
    player_event_payload(player, extra)
}

pub fn world_event_payload(dimension: i32, extra: Json) -> Json {
    merge_payload(json!({
        "dimension": dimension,
        "dimension_key": dimension_key_from_bedrock(dimension).id(),
    }), extra)
}

pub fn server_event_payload(extra: Json) -> Json {
    merge_payload(json!({}), extra)
}

/// Overworld spawn position accepted by both the plugin host and command gate.
/// Unlike a generic teleport, a world spawn needs a valid build-height Y.
pub(crate) fn world_spawn_position(pos: &Json) -> Option<(f64, f64, f64)> {
    let axis = |key: &str, lo: f64, hi: f64| pos.get(key)
        .and_then(|v| v.as_f64())
        .filter(|n| n.is_finite() && (lo..=hi).contains(n));
    Some((axis("x", -30_000_000.0, 30_000_000.0)?,
          axis("y", -64.0, 319.0)?,
          axis("z", -30_000_000.0, 30_000_000.0)?))
}

/// Validated view of a before-event result. Only fields the
/// catalog lists as mutable for `event` are readable; anything
/// else falls back to the caller's default, so an integrator
/// cannot accidentally honour a non-mutable rewrite even if the
/// bus whitelist changes.
#[derive(Clone, Debug)]
pub struct EventOutcome {
    pub cancelled: bool,
    event: String,
    data: Json,
}

pub fn event_outcome(event: &str, data: &Json) -> EventOutcome {
    let def = event_def(event);
    EventOutcome {
        cancelled: def.map(|d| d.cancellable).unwrap_or(false)
            && data.get("cancelled")
                .and_then(|c| c.as_bool()).unwrap_or(false),
        event: normalize_event_name(event),
        data: data.clone(),
    }
}

impl EventOutcome {
    fn mutable_value(&self, field: &str) -> Option<&Json> {
        let def = event_def(&self.event)?;
        if def.mutable.contains(&field) {
            self.data.get(field)
        } else {
            None
        }
    }

    pub fn bool_or(&self, field: &str, default: bool) -> bool {
        self.mutable_value(field)
            .and_then(|v| v.as_bool()).unwrap_or(default)
    }

    /// Clamped integer rewrite (count/slot/cost/damage/…).
    pub fn i64_or(
        &self, field: &str, default: i64, min: i64, max: i64,
    ) -> i64 {
        self.mutable_value(field)
            .and_then(|v| v.as_i64())
            .map(|v| v.clamp(min, max))
            .unwrap_or(default)
    }

    /// Finite, clamped float rewrite (amount/velocity axis/…).
    /// NaN/inf from a handler falls back to the default.
    pub fn f64_or(
        &self, field: &str, default: f64, min: f64, max: f64,
    ) -> f64 {
        self.mutable_value(field)
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(min, max))
            .unwrap_or(default)
    }

    pub fn str_or<'a>(&'a self, field: &str, default: &'a str)
        -> &'a str
    {
        self.mutable_value(field)
            .and_then(|v| v.as_str())
            .filter(|v| !v.is_empty() && v.len() <= 256)
            .unwrap_or(default)
    }

    /// Position rewrite (`to_position`/`position`): all three
    /// axes must be finite numbers inside the Bedrock world
    /// border, else the whole rewrite is rejected.
    pub fn pos_or(
        &self, field: &str, default: (f64, f64, f64),
    ) -> (f64, f64, f64) {
        let Some(p) = self.mutable_value(field) else {
            return default;
        };
        let axis = |k: &str| p.get(k).and_then(|v| v.as_f64())
            .filter(|v| v.is_finite() && v.abs() <= 30_000_000.0);
        match (axis("x"), axis("y"), axis("z")) {
            (Some(x), Some(y), Some(z)) => (x, y, z),
            _ => default,
        }
    }

    /// Velocity rewrite: per-axis clamp to the same ±100 the
    /// `player.set_velocity` host call enforces. Parsed
    /// directly, not via [`Self::pos_or`]: a finite axis past
    /// the world border (a handler asking for 1e9) is a clamp
    /// case, not a rejected rewrite — routing through the
    /// position validator silently restored the default
    /// velocity instead. A missing/non-numeric/non-finite
    /// axis still rejects the whole rewrite to the default.
    pub fn velocity_or(
        &self, field: &str, default: (f64, f64, f64),
    ) -> (f64, f64, f64) {
        let clamp = |(x, y, z): (f64, f64, f64)| {
            (x.clamp(-100.0, 100.0), y.clamp(-100.0, 100.0),
             z.clamp(-100.0, 100.0))
        };
        let Some(p) = self.mutable_value(field) else {
            return clamp(default);
        };
        let axis = |k: &str| p.get(k).and_then(|v| v.as_f64())
            .filter(|v| v.is_finite());
        match (axis("x"), axis("y"), axis("z")) {
            (Some(x), Some(y), Some(z)) => clamp((x, y, z)),
            _ => clamp(default),
        }
    }

    /// String-list rewrite (drops/recipients/lines): bounded
    /// length + entry size, non-strings dropped.
    pub fn str_list_or(
        &self, field: &str, default: &[String],
    ) -> Vec<String> {
        match self.mutable_value(field)
            .and_then(|v| v.as_array())
        {
            Some(list) => list.iter().take(64)
                .filter_map(|v| v.as_str())
                .filter(|v| v.len() <= 256)
                .map(|v| v.to_string()).collect(),
            None => default.to_vec(),
        }
    }
}

/// Snapshot-feed key for one chunk's biome. server.rs feeds
/// `biomes: {"<dim>:<cx>,<cz>": "minecraft:…"}` (chunk coords);
/// `world.get_biome` takes block coords and must convert — the
/// wave-1 feed and the wave-1 reader disagreed on this, so the
/// read only answered when a caller passed chunk coords by luck.
pub fn biome_snapshot_key(
    dimension: i64, block_x: i64, block_z: i64,
) -> String {
    format!("{}:{},{}", dimension,
            block_x.div_euclid(16), block_z.div_euclid(16))
}

/// Merge one snapshot feed section into the stored world
/// snapshot without dropping the others, so server.rs can feed
/// biomes at 1 Hz, entities on demand, and chunks on load
/// independently instead of rebuilding the whole object (and
/// accidentally wiping a section another feed just wrote).
pub fn merge_snapshot_section(
    snapshot: &mut Json, section: &str, value: Json,
) {
    if !snapshot.is_object() {
        *snapshot = json!({});
    }
    snapshot[section] = value;
}

#[derive(Clone, Debug)]
struct Listener {
    plugin_id: String,
    /// Canonical catalog name (or wildcard/custom pattern).
    event: String,
    /// Name exactly as the SDK registered it. Subprocess SDKs
    /// dispatch locally by (event, phase), so the wire `event`
    /// must be this string or an alias/wildcard handler would
    /// never run; the canonical name rides in data._event.
    registered_event: String,
    phase: String, // before | after
    priority: u8,
    ignore_cancelled: bool,
    order: u64,
    /// SDK-side handler identifier (method name / index), so a
    /// plugin with several handlers for one event runs exactly the
    /// one this listener represents, in priority order.
    handler: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PluginState {
    Loaded,
    Enabled,
    Disabled,
    Failed,
}

struct Task {
    id: u64,
    plugin_id: String,
    name: String,
    due_tick: u64,
    period_ticks: Option<u64>,
    /// Async repeat period (`run_async_timer` only);
    /// `None` on an async task = one-shot, removed from
    /// `tasks` once its completion is delivered, exactly
    /// like a sync one-shot. Without this the tick drain
    /// could not tell the two apart and every completed
    /// `run_async_later` stayed listed/live forever,
    /// eating the 128-async-task cap until the plugin
    /// could schedule no more async work at all.
    async_period_ms: Option<u64>,
    cancelled: Arc<AtomicBool>,
}

struct Service {
    plugin_id: String,
    version: String,
    priority: i64,
}

/// Due tick for a plugin-supplied delay/period. The values
/// come straight from plugin JSON, so `now + delay` must
/// never overflow (panic in debug, wrap-to-immediate in
/// release — and this crate ships `panic = "abort"`): an
/// absurd delay saturates to effectively-never instead of
/// crashing the server or firing at once. `u64::MAX` itself
/// stays reserved as the async-task sentinel
/// (`scheduler.list` reports it as `async: true`), so a
/// saturated sync task lands on `MAX - 1` and still lists
/// as the sync task it is. Clamping (not just the
/// overflow fallback) matters: an exact landing
/// (`now == 0, delay == MAX`, or `delay == MAX - now`)
/// does not overflow, so it used to sit on the sentinel
/// itself — listing as `async: true` with a null
/// `due_tick` and eating the 128-async-task cap.
fn scheduler_due_tick(now: u64, delay_ticks: u64) -> u64 {
    now.saturating_add(delay_ticks).min(u64::MAX - 1)
}

/// Ticks -> milliseconds for the async scheduler, same
/// plugin-supplied-overflow rule as [`scheduler_due_tick`]:
/// saturate, never wrap a huge delay into a short one.
fn scheduler_ticks_to_ms(ticks: u64) -> u64 {
    ticks.saturating_mul(50)
}

// ---------------------------------------------------------------------------
// Platform support (Android / WASM guards) + handler watchdog/stats
// ---------------------------------------------------------------------------

/// What plugin transports can actually run on this platform.
/// Headline honesty: on Android today the answer is "none" —
/// subprocess has no interpreter/exec, native `.so` loading from
/// app storage is restricted, and WASM has no transport yet.
pub fn platform_plugin_support() -> Json {
    let android = cfg!(target_os = "android");
    json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "subprocess": !android,
        "native": !android
            || std::env::var_os("VELORS_ALLOW_NATIVE_ANDROID").is_some(),
        "wasm": false,
        "api": PLUGIN_API_VERSION,
        "notes": if android {
            "Android: subprocess plugins cannot run (no interpreter, \
             exec restricted); native .so loading from app storage \
             is restricted (set VELORS_ALLOW_NATIVE_ANDROID=1 only \
             for a verified sideload); WASM transport not yet \
             implemented — plugins are desktop-only for now."
        } else {
            "Desktop: subprocess (Python/PHP/Go) and native Rust \
             plugins run; WASM transport not yet implemented."
        },
    })
}

/// Per-plugin handler timing (all transports). Surfaced in
/// `/plugins info <id>` and the `plugin.stats` host call so a slow
/// plugin is named with numbers, not vibes.
#[derive(Clone, Copy, Default, Debug)]
struct HandlerStats {
    calls: u64,
    total_us: u64,
    max_us: u64,
    overruns: u64,
}

impl HandlerStats {
    fn record(&mut self, elapsed: Duration, deadline_ms: u64) -> bool {
        let us = elapsed.as_micros() as u64;
        self.calls += 1;
        self.total_us += us;
        self.max_us = self.max_us.max(us);
        let over = elapsed > Duration::from_millis(deadline_ms);
        if over {
            self.overruns += 1;
        }
        over
    }
    fn to_json(&self, deadline_ms: u64, strikes: u32) -> Json {
        json!({
            "calls": self.calls,
            "avg_us": if self.calls > 0 {
                self.total_us / self.calls } else { 0 },
            "max_us": self.max_us,
            "overruns": self.overruns,
            "deadline_ms": deadline_ms,
            "strikes": strikes,
            "max_strikes": MAX_STRIKES,
        })
    }
}

/// One in-flight native handler, watched by the watchdog thread.
/// Native code cannot be killed safely, so the watchdog's job is
/// to *name* the stuck plugin/event in the log while the tick is
/// frozen (Paper-watchdog shape); the strike lands on return.
#[derive(Clone)]
struct WatchdogSlot {
    generation: u64,
    plugin_id: String,
    what: String,
    started: Instant,
    deadline_ms: u64,
    warned: bool,
}

#[derive(Clone, Default)]
struct Watchdog {
    slot: Arc<Mutex<Option<WatchdogSlot>>>,
    stop: Arc<AtomicBool>,
    generation: Arc<std::sync::atomic::AtomicU64>,
}

impl Watchdog {
    /// Spawn the watcher thread (lazily, first native call).
    fn ensure_thread(&self, started_flag: &mut bool) {
        if *started_flag {
            return;
        }
        *started_flag = true;
        let slot = self.slot.clone();
        let stop = self.stop.clone();
        let _ = std::thread::Builder::new()
            .name("velors-plugin-watchdog".into())
            .spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(10));
                    if let Ok(mut guard) = slot.lock() {
                        if let Some(s) = guard.as_mut() {
                            let elapsed = s.started.elapsed();
                            if !s.warned
                                && elapsed
                                    > Duration::from_millis(s.deadline_ms)
                            {
                                s.warned = true;
                                log_line(format!(
                                    "[plugins] WATCHDOG: tick thread \
                                     stuck in native plugin {} ({}) \
                                     for {} ms (deadline {} ms) — \
                                     native code cannot be killed; \
                                     it will be struck on return, \
                                     3 strikes auto-disable",
                                    s.plugin_id, s.what,
                                    elapsed.as_millis(), s.deadline_ms));
                            }
                        }
                    }
                }
            });
    }
    fn begin(&self, plugin_id: &str, what: &str, deadline_ms: u64) -> u64 {
        let generation = self.generation
            .fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut guard) = self.slot.lock() {
            *guard = Some(WatchdogSlot {
                generation,
                plugin_id: plugin_id.to_string(),
                what: what.to_string(),
                started: Instant::now(),
                deadline_ms,
                warned: false,
            });
        }
        generation
    }
    fn end(&self, generation: u64) {
        if let Ok(mut guard) = self.slot.lock() {
            if guard.as_ref().map(|s| s.generation) == Some(generation) {
                *guard = None;
            }
        }
    }
}

/// Live read callbacks `server.rs` may register so host reads
/// answer from the real world instead of snapshot data. Each
/// returns the same JSON shape the snapshot uses (documented in
/// docs/PLUGINS.md); `None` = not found / not available, which the
/// host call turns into a stable error, never invented data.
/// Closures must be cheap and must not call back into the plugin
/// manager (they run on the tick thread inside a handler).
#[derive(Default, Clone)]
pub struct HostCallbacks {
    /// (dimension, x, y, z) -> {"block": "minecraft:stone", …}
    pub get_block: Option<Arc<dyn Fn(i32, i32, i32, i32) -> Option<Json>
        + Send + Sync>>,
    /// (dimension, block x, block z) ->
    /// {"biome": "minecraft:plains",
    ///  "position": {"x": …, "z": …}, "dimension": …} —
    /// the same shape the snapshot branch of
    /// `world.get_biome` returns. Block coords, not chunk
    /// coords (the snapshot feed is chunk-keyed; converting
    /// is the callback's/server.rs's job, as with
    /// `biome_snapshot_key`). `None` = unknown/unloaded:
    /// falls through to the snapshot, then `not_available`
    /// — never an invented biome.
    pub get_biome: Option<Arc<dyn Fn(i32, i32, i32) -> Option<Json>
        + Send + Sync>>,
    /// (entity id) -> entity record
    pub get_entity: Option<Arc<dyn Fn(i64) -> Option<Json> + Send + Sync>>,
    /// (player name) -> player record (health/xp/food/…)
    pub get_player: Option<Arc<dyn Fn(&str) -> Option<Json> + Send + Sync>>,
    /// () -> {"time_of_day": …, "weather": …, "tick": …}
    pub world_info: Option<Arc<dyn Fn() -> Json + Send + Sync>>,
}

// ---------------------------------------------------------------------------
// Subprocess transport
// ---------------------------------------------------------------------------

struct Proc {
    child: Child,
    writer: Arc<Mutex<ChildStdin>>,
    lines: flume::Receiver<String>,
    next_id: u64,
}

/// One subprocess RPC line may be at most this large.
/// `BufRead::lines` buffered a line with no newline
/// forever, so a buggy/chatty plugin printing without
/// newlines (or flooding lines into the unbounded
/// channel faster than the 64-per-tick poll drains)
/// grew server memory without bound — defeating the
/// crash isolation subprocess plugins exist for. An
/// over-long line is truncated (its JSON then fails to
/// parse and the handler times out/strikes as usual),
/// the rest of that line is discarded, and the stdout
/// queue is bounded so the reader thread applies pipe
/// backpressure instead of queueing without limit.
const MAX_PLUGIN_RPC_LINE_BYTES: usize = 1024 * 1024;
const MAX_PLUGIN_STDERR_LINE_BYTES: usize = 8192;
const PLUGIN_STDOUT_QUEUE: usize = 128;
/// Async scheduler completions queue + per-tick drain cap,
/// same bounded-queue rule as plugin stdout above. The
/// channel was unbounded and `tick` drained it with a
/// `while let Ok(..) = try_recv()` loop: a timer may repeat
/// every 1 ms (`period_ms` floor) and a plugin may hold 128
/// async tasks, so completions could be produced faster
/// than the tick delivers them — the queue grew without
/// bound between ticks and the drain loop itself need not
/// terminate while producers keep refilling it, stalling
/// the tick thread (each delivery can block on a handler
/// deadline). Bounded, the sleeper threads take the
/// backpressure instead (their period drifts under
/// overload rather than bursting stale completions; a
/// blocked sender wakes when the queue drains or the
/// manager drops), and one tick delivers at most
/// [`MAX_ASYNC_COMPLETIONS_PER_TICK`], mirroring `poll`'s
/// 64-line drain; the rest deliver on later ticks.
const PLUGIN_ASYNC_QUEUE: usize = 1024;
const MAX_ASYNC_COMPLETIONS_PER_TICK: usize = 64;

/// Read one `\n`-terminated line keeping at most `max`
/// bytes; bytes past the cap up to the newline are
/// discarded so the next line stays in sync. Invalid
/// UTF-8 is lossy (the old `lines()` loop killed the
/// reader thread on it, wedging every later RPC).
/// `Ok(None)` is a clean EOF with nothing pending.
fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    max: usize,
) -> std::io::Result<Option<String>> {
    let mut kept: Vec<u8> = Vec::new();
    let mut truncated = false;
    let mut saw_any = false;
    loop {
        let chunk = match reader.fill_buf() {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {
                continue;
            }
            Err(e) => return Err(e),
        };
        if chunk.is_empty() {
            if !saw_any {
                return Ok(None);
            }
            break;
        }
        saw_any = true;
        let (take, consume, done) =
            match chunk.iter().position(|b| *b == b'\n') {
                Some(pos) => (pos, pos + 1, true),
                None => (chunk.len(), chunk.len(), false),
            };
        let room = max.saturating_sub(kept.len());
        if take > room {
            truncated = true;
        }
        kept.extend_from_slice(&chunk[..take.min(room)]);
        reader.consume(consume);
        if done {
            break;
        }
    }
    if !truncated && kept.last() == Some(&b'\r') {
        kept.pop();
    }
    let mut line = String::from_utf8_lossy(&kept).into_owned();
    if truncated {
        line.push_str("…[truncated]");
    }
    Ok(Some(line))
}

/// Log a non-protocol stdout line, capped: the line may
/// be a whole truncated RPC frame, and logging it whole
/// would just move the flood into the log buffer/file.
fn log_plugin_stdout_line(plugin_id: &str, line: &str) {
    let capped: String = line.chars().take(512).collect();
    log_line(format!("[plugin:{}] {}", plugin_id, capped));
}

fn spawn_subprocess(m: &Manifest, dir: &Path) -> Result<Proc, String> {
    if cfg!(target_os = "android") {
        return Err(format!(
            "plugin {}: subprocess plugins cannot run on Android \
             (no Python/PHP/Go interpreter in the APK, exec \
             restricted) — desktop only; WASM is the planned \
             Android transport (not yet implemented)", m.id));
    }
    let argv: Vec<String> = if let Some(cmd) = &m.command {
        cmd.clone()
    } else if m.entry.ends_with(".py") {
        vec![python_exe(), m.entry.clone()]
    } else if m.entry.ends_with(".php") {
        vec!["php".into(), m.entry.clone()]
    } else if m.entry.ends_with(".go") {
        vec!["go".into(), "run".into(), m.entry.clone()]
    } else {
        vec![format!("./{}", m.entry)]
    };
    if argv.is_empty() {
        return Err("empty runtime command".into());
    }
    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .current_dir(dir)
        .env("VELORS_PLUGIN_ID", &m.id)
        .env("VELORS_PLUGIN_DIR", dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!(
            "spawn {:?} failed: {} (subprocess plugins need the \
             interpreter/binary present; on Android there is none)",
            argv, e))?;
    let stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let stderr = child.stderr.take().ok_or("no stderr")?;
    let (tx, rx) = flume::bounded::<String>(PLUGIN_STDOUT_QUEUE);
    let out_thread = std::thread::Builder::new()
        .name(format!("velors-plugin-{}-out", m.id))
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                match read_bounded_line(
                    &mut reader, MAX_PLUGIN_RPC_LINE_BYTES)
                {
                    // Bounded queue: a flooding plugin
                    // blocks here on pipe backpressure
                    // instead of queueing lines forever.
                    Ok(Some(l)) => {
                        if tx.send(l).is_err() {
                            return;
                        }
                    }
                    _ => return,
                }
            }
        });
    if let Err(e) = out_thread {
        // Do not leave the child running ownerless.
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.to_string());
    }
    let id = m.id.clone();
    let err_thread = std::thread::Builder::new()
        .name(format!("velors-plugin-{}-err", m.id))
        .spawn(move || {
            let mut reader = BufReader::new(stderr);
            loop {
                match read_bounded_line(
                    &mut reader, MAX_PLUGIN_STDERR_LINE_BYTES)
                {
                    Ok(Some(l)) => {
                        log_line(format!("[plugin:{}] {}", id, l))
                    }
                    _ => return,
                }
            }
        });
    if let Err(e) = err_thread {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.to_string());
    }
    Ok(Proc {
        child,
        writer: Arc::new(Mutex::new(stdin)),
        lines: rx,
        next_id: 1,
    })
}

fn python_exe() -> String {
    if cfg!(windows) { "python".into() } else { "python3".into() }
}

fn proc_write(writer: &Arc<Mutex<ChildStdin>>, value: &Json) -> Result<(), String> {
    let mut w = writer.lock().map_err(|_| "stdin lock poisoned")?;
    writeln!(w, "{}", value).map_err(|e| format!("write to plugin: {}", e))?;
    w.flush().map_err(|e| format!("flush to plugin: {}", e))
}

// ---------------------------------------------------------------------------
// Native (cdylib C ABI) transport — trusted plugins only
// ---------------------------------------------------------------------------

type NativeFn = unsafe extern "C" fn(*mut c_void) -> *const c_char;
type NativeEventFn =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char) -> *const c_char;
type NativeCommandFn =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char) -> *const c_char;
type NativeTaskFn = unsafe extern "C" fn(*mut c_void, u64, *const c_char);
type NativeVoidFn = unsafe extern "C" fn(*mut c_void);
type NativeFreeFn = unsafe extern "C" fn(*mut c_void, *const c_char);

#[repr(C)]
struct HostApi {
    abi_version: u32,
    log: unsafe extern "C" fn(*const c_char, *const c_char),
    host_call: unsafe extern "C" fn(*const c_char, *const c_char) -> *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VTable {
    abi_version: u32,
    on_load: Option<NativeFn>,
    on_enable: Option<NativeVoidFn>,
    on_disable: Option<NativeVoidFn>,
    handle_event: Option<NativeEventFn>,
    handle_command: Option<NativeCommandFn>,
    handle_task: Option<NativeTaskFn>,
    handle_service: Option<NativeCommandFn>,
    free_string: Option<NativeFreeFn>,
    destroy: Option<NativeVoidFn>,
}

struct Native {
    _lib: libloading::Library,
    vtable: VTable,
    self_ptr: *mut c_void,
}

thread_local! {
    static CURRENT_MANAGER: Cell<*mut PluginManager> = const { Cell::new(std::ptr::null_mut()) };
    static CURRENT_PLUGIN: RefCell<String> = const { RefCell::new(String::new()) };
    static HOST_RESULT: RefCell<Option<CString>> = const { RefCell::new(None) };
}

unsafe extern "C" fn native_host_log(level: *const c_char, msg: *const c_char) {
    let level = if level.is_null() { "info" } else {
        CStr::from_ptr(level).to_str().unwrap_or("info")
    };
    let msg = if msg.is_null() { "" } else {
        CStr::from_ptr(msg).to_str().unwrap_or("")
    };
    let plugin = CURRENT_PLUGIN.with(|p| p.borrow().clone());
    log_line(format!("[plugin:{}] [{}] {}", plugin, level, msg));
}

/// Returns a host-owned NUL-terminated JSON string, valid until the
/// next host_call on this thread (the SDK copies it immediately).
unsafe extern "C" fn native_host_call(
    call: *const c_char,
    args_json: *const c_char,
) -> *const c_char {
    let call = if call.is_null() { "" } else {
        CStr::from_ptr(call).to_str().unwrap_or("")
    }.to_string();
    let args: Json = if args_json.is_null() {
        json!({})
    } else {
        serde_json::from_str(CStr::from_ptr(args_json).to_str().unwrap_or("{}"))
            .unwrap_or_else(|_| json!({}))
    };
    let mgr_ptr = CURRENT_MANAGER.with(|c| c.get());
    let plugin = CURRENT_PLUGIN.with(|p| p.borrow().clone());
    let result = if mgr_ptr.is_null() {
        json!({"error": "no plugin context"})
    } else {
        match (*mgr_ptr).handle_host_call(&plugin, &call, &args) {
            Ok(v) => v,
            Err(e) => json!({"error": e}),
        }
    };
    let text = result.to_string();
    HOST_RESULT.with(|cell| {
        let mut slot = cell.borrow_mut();
        *slot = CString::new(text).ok();
        slot.as_ref().map(|c| c.as_ptr()).unwrap_or(std::ptr::null())
    })
}

fn load_native(m: &Manifest, dir: &Path) -> Result<(Native, Json), String> {
    if cfg!(target_os = "android")
        && std::env::var_os("VELORS_ALLOW_NATIVE_ANDROID").is_none()
    {
        return Err(format!(
            "plugin {}: native plugins are disabled on Android \
             (loading a .so from app storage is restricted and \
             unverified on device) — desktop only for now; set \
             VELORS_ALLOW_NATIVE_ANDROID=1 only for a verified \
             sideload. WASM is the planned Android transport \
             (not yet implemented)", m.id));
    }
    let path = dir.join(&m.entry);
    let lib = unsafe { libloading::Library::new(&path) }.map_err(|e| {
        format!("load native plugin {}: {} (native plugins are \
                 per-platform builds; on Android loading a .so from \
                 app storage is restricted)", path.display(), e)
    })?;
    type InitFn = unsafe extern "C" fn(
        *const HostApi, *mut VTable, *mut *mut c_void,
    ) -> i32;
    let init: libloading::Symbol<InitFn> = unsafe {
        lib.get(b"velors_plugin_init\0")
    }.map_err(|e| format!("{}: missing velors_plugin_init: {}", path.display(), e))?;
    // The plugin stores this pointer for its whole lifetime
    // (PluginBox in the SDK), so it must be 'static, not a stack
    // local — a dangling host pointer segfaults on first host call.
    static HOST_API: HostApi = HostApi {
        abi_version: NATIVE_ABI_VERSION,
        log: native_host_log,
        host_call: native_host_call,
    };
    let host = &HOST_API;
    let mut vtable = VTable {
        abi_version: 0,
        on_load: None,
        on_enable: None,
        on_disable: None,
        handle_event: None,
        handle_command: None,
        handle_task: None,
        handle_service: None,
        free_string: None,
        destroy: None,
    };
    let mut self_ptr: *mut c_void = std::ptr::null_mut();
    let rc = unsafe { init(host, &mut vtable, &mut self_ptr) };
    if rc != 0 {
        return Err(format!("plugin {}: velors_plugin_init returned {}", m.id, rc));
    }
    if vtable.abi_version != NATIVE_ABI_VERSION {
        return Err(format!(
            "plugin {}: native ABI {} != host {} (rebuild against the \
             current SDK)", m.id, vtable.abi_version, NATIVE_ABI_VERSION));
    }
    log_line(format!(
        "[plugins] WARNING: native plugin {} loaded — trusted code, \
         shares the server address space, cannot be unloaded/reloaded \
         without a restart", m.id));
    Ok((Native { _lib: lib, vtable, self_ptr }, json!({})))
}

enum Runtime {
    None,
    Subprocess(Box<Proc>),
    Native(Box<Native>),
}

struct Plugin {
    manifest: Manifest,
    dir: PathBuf,
    state: PluginState,
    runtime: Runtime,
    strikes: u32,
    config: Json,
    kv: serde_json::Map<String, Json>,
    last_error: String,
    stats: HandlerStats,
    /// Manifest+entry fingerprint at load, for `reload_changed`.
    fingerprint: String,
    /// Staged copy of the plugin folder taken at load time, so
    /// transactional reload can roll back to the *running* code
    /// even though the files on disk have already changed.
    rollback_dir: Option<PathBuf>,
}

// ---------------------------------------------------------------------------
// PluginManager
// ---------------------------------------------------------------------------

pub struct PluginManager {
    data_dir: PathBuf,
    enabled: bool,
    plugins: Vec<Plugin>,
    listeners: Vec<Listener>,
    next_order: u64,
    tasks: Vec<Task>,
    next_task_id: u64,
    /// Async scheduler completions: (plugin_id, task_id, name).
    async_tx: flume::Sender<(String, u64, String)>,
    async_rx: flume::Receiver<(String, u64, String)>,
    services: HashMap<String, Service>,
    /// node -> (default, children), merged from all manifests.
    perm_defaults: HashMap<String, (String, Vec<String>)>,
    /// player name (lowercase) -> granted nodes, persisted.
    grants: HashMap<String, HashSet<String>>,
    /// Queued world-mutating host actions for server.rs to apply.
    actions: Vec<Json>,
    /// Snapshot for read host calls (refreshed by server.rs).
    snapshot_players: Json,
    snapshot_server: Json,
    /// World snapshot data: {"time_of_day", "weather", "tick",
    /// "blocks": {"dim:x,y,z": {"block": …}}, "entities": […]}.
    snapshot_world: Json,
    /// Multiworld registry shared with server.rs Game
    /// (worlds.* host calls answer synchronously from it;
    /// teleport/force-unload queue actions for Game, which
    /// owns the players). None in unit tests / before
    /// Game::new installs it: worlds.* then refuse with
    /// not_available instead of inventing a registry.
    multiworld: Option<Arc<Mutex<crate::multiworld::Multiworld>>>,
    /// Live read callbacks (preferred over snapshot data).
    host_callbacks: HostCallbacks,
    watchdog: Watchdog,
    watchdog_started: bool,
    /// Pending forms: form_id -> (plugin_id, player name).
    /// The name is the only allowed responder (enforced in
    /// `handle_form_response`); the id alone proves nothing.
    pending_forms: HashMap<u64, (String, String)>,
    next_form_id: u64,
    /// Plugin-set scoreboard/bossbar mirror (server is
    /// authoritative; this is what plugins set, for readback).
    scoreboard_state: Json,
    bossbar_state: Json,
    /// Plugin AI profiles: (plugin_id, lowercase name) -> shared
    /// profile. Mobs hold an `Arc` clone, so unregister/disable
    /// stops new spawns but never yanks AI from a live mob.
    ai_profiles: HashMap<(String, String), Arc<PluginAiProfile>>,
    /// Per-player sidebar mirror: plugin -> player -> {title, lines}.
    sidebar_state: Json,
    current_tick: u64,
    service_depth: u32,
    /// Recursion guard for host-call event gates and
    /// `events.fire_custom`: a handler that itself calls
    /// a gated host call (or fires a custom event)
    /// re-enters here.
    host_event_depth: u32,
    /// world.load/server.load fire once, at the first
    /// load_all completion; a later rescan/reload must not
    /// re-announce a server load that already happened.
    load_events_fired: bool,
    /// Snapshot-after events whose after source the
    /// integrator claimed for the server funnel
    /// ([`Self::claim_server_after`]): snapshot diff no
    /// longer fires them. Empty until claimed.
    claimed_server_after: HashSet<String>,
    /// Duplicate-after guard tokens: (event, guard key,
    /// source, delivered-at). A second after for the same
    /// action from the *other* source (snapshot vs server)
    /// inside the TTL is suppressed and consumes the token;
    /// explicit `_dedup_key` payloads suppress any source
    /// (multi-site events traversing two hooked sites).
    recent_after: Vec<(String, String, &'static str, Instant)>,
}

impl Drop for PluginManager {
    fn drop(&mut self) {
        self.watchdog.stop.store(true, Ordering::SeqCst);
    }
}

impl PluginManager {
    pub fn new(data_dir: PathBuf, enabled: bool) -> Self {
        let (async_tx, async_rx) =
            flume::bounded(PLUGIN_ASYNC_QUEUE);
        let mut mgr = PluginManager {
            data_dir,
            enabled,
            plugins: Vec::new(),
            listeners: Vec::new(),
            next_order: 1,
            tasks: Vec::new(),
            next_task_id: 1,
            async_tx,
            async_rx,
            services: HashMap::new(),
            perm_defaults: HashMap::new(),
            grants: HashMap::new(),
            actions: Vec::new(),
            snapshot_players: json!([]),
            snapshot_server: json!({}),
            snapshot_world: json!({}),
            multiworld: None,
            host_callbacks: HostCallbacks::default(),
            watchdog: Watchdog::default(),
            watchdog_started: false,
            pending_forms: HashMap::new(),
            next_form_id: 1,
            scoreboard_state: json!({"objectives": {}}),
            bossbar_state: json!({"bars": {}}),
            ai_profiles: HashMap::new(),
            sidebar_state: json!({}),
            current_tick: 0,
            service_depth: 0,
            host_event_depth: 0,
            load_events_fired: false,
            claimed_server_after: HashSet::new(),
            recent_after: Vec::new(),
        };
        mgr.load_grants();
        mgr
    }

    pub fn plugins_dir(&self) -> PathBuf {
        self.data_dir.join("plugins")
    }

    pub fn set_snapshot(&mut self, players: Json, server: Json) {
        // After-only snapshot-diff events (player.level_change
        // plus pose/armor edges: bed_enter/bed_leave,
        // sneak_toggle, sprint_toggle, entity.combust,
        // inventory.armor_change, entity.gliding_toggle,
        // entity.swim_toggle, player.swap_hand_items,
        // player.dimension_change, player.exp_change,
        // player.food_change after):
        // the trigger that lives in
        // this file is the snapshot refresh itself. Gate first
        // so the diff costs nothing when nobody listens;
        // payloads are built from the old snapshot before it
        // is replaced, fired after the new snapshot is stored
        // so handlers read current data.
        let level_changes =
            if self.has_listeners("player.level_change", "after") {
                level_change_payloads(&self.snapshot_players, &players)
            } else {
                Vec::new()
            };
        let edge_events = [
            "player.bed_enter", "player.bed_leave",
            "player.sneak_toggle", "player.sprint_toggle",
            "entity.combust", "inventory.armor_change",
            "entity.gliding_toggle", "entity.swim_toggle",
            "player.swap_hand_items",
            "player.dimension_change",
            "player.exp_change", "player.food_change",
        ];
        let edges = if edge_events.iter()
            .any(|e| self.has_listeners(e, "after"))
        {
            snapshot_edge_payloads(&self.snapshot_players, &players)
                .into_iter()
                .filter(|(event, _)| {
                    self.has_listeners(event, "after")
                })
                .collect()
        } else {
            Vec::new()
        };
        self.snapshot_players = players;
        self.snapshot_server = server;
        // Duplicate-after guard (plan §5): claimed events
        // belong to the server funnel alone; unclaimed ones
        // still fire exactly once per action even when the
        // server funnel also fires its after.
        if !self.claimed_server_after
            .contains("player.level_change")
        {
            for payload in level_changes {
                if self.guard_after(
                    "player.level_change", &payload, "snapshot")
                {
                    self.fire_after(
                        "player.level_change", payload);
                }
            }
        }
        for (event, payload) in edges {
            if self.claimed_server_after.contains(event) {
                continue;
            }
            if self.guard_after(event, &payload, "snapshot") {
                self.fire_after(event, payload);
            }
        }
    }

    /// World/entity snapshot data for read host calls. Shape:
    /// `{"time_of_day": 6000, "weather": "clear", "tick": 123,
    ///   "blocks": {"0:10,64,-3": {"block": "minecraft:stone"}},
    ///   "entities": [{"id": 7, "type": "minecraft:zombie",
    ///                 "dimension": 0, "position": {"x":…},
    ///                 "health": 20, "max_health": 20}]}`.
    /// `time_of_day`/`weather`/`tick` may also ride in the server
    /// snapshot (they already do); world snapshot wins when set.
    pub fn set_world_snapshot(&mut self, world: Json) {
        self.snapshot_world = world;
    }

    /// Feed one world-snapshot section (`biomes`, `entities`,
    /// `chunks`, …) without wiping the others. server.rs feeds
    /// biomes/entities at 1 Hz today; chunk/height feeds can
    /// land independently through here (072-wave2-C).
    pub fn feed_world_snapshot_section(
        &mut self, section: &str, value: Json,
    ) {
        merge_snapshot_section(
            &mut self.snapshot_world, section, value);
    }

    /// Register live read callbacks (preferred over snapshots).
    /// server.rs hook: call once after constructing the manager
    /// with closures over shared world state, or keep feeding
    /// snapshots — either makes the read API answer real data.
    pub fn set_host_callbacks(&mut self, callbacks: HostCallbacks) {
        self.host_callbacks = callbacks;
    }

    /// Install the shared multiworld registry (server.rs
    /// Game::new). The same Arc lives in Game; neither
    /// side holds the lock across plugin dispatch, so a
    /// handler calling worlds.* cannot deadlock.
    pub fn set_multiworld(
        &mut self,
        multiworld: Arc<Mutex<crate::multiworld::Multiworld>>,
    ) {
        self.multiworld = Some(multiworld);
    }

    fn multiworld_registry(
        &self,
    ) -> Result<Arc<Mutex<crate::multiworld::Multiworld>>, String>
    {
        self.multiworld.clone().ok_or_else(|| {
            "not_available: multiworld registry is not              installed (server not started)".to_string()
        })
    }

    /// Players per world name, from the player snapshot
    /// (`world` field fed by server.rs). At most one
    /// snapshot refresh stale; Game rechecks on apply.
    fn world_player_counts(
        &self,
    ) -> std::collections::HashMap<String, usize> {
        let mut counts = std::collections::HashMap::new();
        if let Some(list) = self.snapshot_players.as_array() {
            for pl in list {
                if let Some(w) = pl.get("world")
                    .and_then(|w| w.as_str())
                {
                    *counts.entry(w.to_string()).or_insert(0) += 1;
                }
            }
        }
        counts
    }

    /// True when any plugin could receive a form response etc.
    /// (cheap gate for server.rs packet paths).
    pub fn has_pending_forms(&self) -> bool {
        !self.pending_forms.is_empty()
    }

    pub fn drain_actions(&mut self) -> Vec<Json> {
        // Background world imports complete here, on the
        // tick drain, never inside a plugin handler.
        if let Some(mw) = &self.multiworld {
            if let Ok(mut mw) = mw.lock() {
                let done = mw.poll_pending_imports();
                self.actions.extend(done);
            }
        }
        std::mem::take(&mut self.actions)
    }

    pub fn has_listeners(&self, event: &str, phase: &str) -> bool {
        if !self.enabled || self.listeners.is_empty() {
            return false;
        }
        // Very-hot gate (per packet / per tick): a phase no
        // listener registered for must not pay event
        // normalisation (lowercase allocation + catalog
        // scan) just to answer false.
        if !self.listeners.iter().any(|l| l.phase == phase) {
            return false;
        }
        // Canonical catalog names (what server.rs passes)
        // normalise to themselves, so borrow instead of
        // allocating the lowercase copy `normalize_event_name`
        // would build; aliases / case / custom names still
        // take the full normalisation path.
        let normalized;
        let event = if event_def_canonical(event).is_some() {
            event
        } else {
            normalized = normalize_event_name(event);
            &normalized
        };
        self.listeners.iter().any(|l| {
            l.phase == phase && event_matches(&l.event, event)
                && self.plugin_enabled(&l.plugin_id)
        })
    }

    fn plugin_enabled(&self, id: &str) -> bool {
        self.plugins.iter().any(|p| {
            p.manifest.id == id && p.state == PluginState::Enabled
        })
    }

    fn plugin_index(&self, id: &str) -> Option<usize> {
        self.plugins.iter().position(|p| p.manifest.id == id)
    }

    // -- discovery / lifecycle -------------------------------------------

    /// Scan plugins/, resolve dependencies, load + enable everything.
    pub fn load_all(&mut self) {
        if !self.enabled {
            log_line("[plugins] plugins-enabled=false; plugin runtime off");
            return;
        }
        let dir = self.plugins_dir();
        let mut manifests: Vec<(Manifest, PathBuf)> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            let mut paths: Vec<PathBuf> = entries.flatten()
                .map(|e| e.path()).filter(|p| p.is_dir()).collect();
            paths.sort();
            for path in paths {
                if !path.join("velors-plugin.toml").exists() {
                    continue;
                }
                match parse_manifest(&path) {
                    Ok(m) => {
                        if !api_compatible(&m.api) {
                            log_line(format!(
                                "[plugins] {}: api {:?} does not accept \
                                 host {} — skipped (rebuild against \
                                 plugin API {})",
                                m.id, m.api, PLUGIN_API_VERSION,
                                PLUGIN_API_VERSION));
                            continue;
                        }
                        // One id, one plugin entry: a second
                        // folder with the same id (or a rescan
                        // via reload of an unknown id, which
                        // re-runs load_all) used to load a
                        // duplicate entry — plugin_index,
                        // listeners, commands and tasks are
                        // all keyed by id, so the copies
                        // shadowed/confused each other. The
                        // already-known entry (sorted path
                        // order) wins, like load_all_new.
                        if self.plugin_index(&m.id).is_some()
                            || manifests.iter()
                                .any(|(old, _)| old.id == m.id)
                        {
                            log_line(format!(
                                "[plugins] {}: duplicate plugin \
                                 id at {} — skipped (first \
                                 entry wins)",
                                m.id, path.display()));
                            continue;
                        }
                        if m.capabilities.is_none() {
                            log_line(format!(
                                "[plugins] {}: no [capabilities] in \
                                 manifest — legacy unrestricted host \
                                 API (declare capabilities to gate \
                                 sensitive calls)", m.id));
                        }
                        manifests.push((m, path));
                    }
                    Err(e) => log_line(format!("[plugins] [!] {}", e)),
                }
            }
        }
        // Dependency order: repeated passes, required deps first.
        // Already-loaded plugins (rescan) count as known and
        // placed: a newly dropped plugin may depend on one,
        // and it must not read as a missing dependency just
        // because its entry was skipped above as a duplicate.
        let mut known: HashSet<String> = manifests.iter()
            .flat_map(|(m, _)| {
                let mut ids = vec![m.id.clone()];
                ids.extend(m.provides.clone());
                ids
            })
            .collect();
        let mut placed: HashSet<String> = HashSet::new();
        for p in &self.plugins {
            known.insert(p.manifest.id.clone());
            placed.insert(p.manifest.id.clone());
            for provided in &p.manifest.provides {
                known.insert(provided.clone());
                placed.insert(provided.clone());
            }
        }
        let mut ordered: Vec<(Manifest, PathBuf)> = Vec::new();
        let mut remaining = manifests;
        loop {
            let mut progress = false;
            let mut i = 0;
            while i < remaining.len() {
                let (m, _) = &remaining[i];
                let missing_required: Vec<&str> = m.dependencies.iter()
                    .filter(|(d, req)| *req && !known.contains(d))
                    .map(|(d, _)| d.as_str()).collect();
                if !missing_required.is_empty() {
                    log_line(format!(
                        "[plugins] {}: missing required dependencies {:?} — skipped",
                        m.id, missing_required));
                    remaining.remove(i);
                    progress = true;
                    continue;
                }
                let ready = m.dependencies.iter().all(|(d, _)| {
                    placed.contains(d) || !known.contains(d)
                });
                if ready {
                    let (m, path) = remaining.remove(i);
                    placed.insert(m.id.clone());
                    for p in &m.provides {
                        placed.insert(p.clone());
                    }
                    ordered.push((m, path));
                    progress = true;
                } else {
                    i += 1;
                }
            }
            if remaining.is_empty() || !progress {
                break;
            }
        }
        for (m, _) in &remaining {
            log_line(format!(
                "[plugins] {}: dependency cycle — skipped", m.id));
        }
        if ordered.is_empty() && self.plugins.is_empty() {
            log_line("[plugins] no plugins found in plugins/ \
                      (see docs/PLUGINS.md, examples/plugins/)");
            // Fall through: load_all still completed, so the
            // once-only world.load/server.load announcement
            // below is consumed here, not by a later rescan.
        }
        for (manifest, path) in ordered {
            self.load_one(manifest, path);
        }
        // Enable phase (all on_load first, Bukkit order).
        let ids: Vec<String> = self.plugins.iter()
            .filter(|p| p.state == PluginState::Loaded)
            .map(|p| p.manifest.id.clone()).collect();
        for id in ids {
            let _ = self.enable(&id);
        }
        let enabled = self.plugins.iter()
            .filter(|p| p.state == PluginState::Enabled).count();
        log_line(format!(
            "[plugins] {} plugin(s) enabled, {} listener(s), {} command(s)",
            enabled, self.listeners.len(),
            self.all_commands().len()));
        self.fire_load_events_once(enabled);
    }

    /// world.load (once per preallocated dimension 0/1/2)
    /// then server.load, at the first load_all completion
    /// with every plugin enabled — the load trigger that
    /// lives in this file. The server.rs run() post-restore
    /// point named in docs/PLUGIN_EVENTS_NEXT.md is not
    /// fired yet; catalog wiring text says so.
    fn fire_load_events_once(&mut self, plugins_enabled: usize) {
        if self.load_events_fired {
            return;
        }
        self.load_events_fired = true;
        if self.has_listeners("world.load", "after") {
            for payload in world_load_payloads(
                &self.snapshot_server, &self.snapshot_world)
            {
                self.fire_after("world.load", payload);
            }
        }
        if self.has_listeners("server.load", "after") {
            let payload = server_load_payload(
                &self.snapshot_server, plugins_enabled);
            self.fire_after("server.load", payload);
        }
    }

    fn load_one(&mut self, manifest: Manifest, dir: PathBuf) {
        let id = manifest.id.clone();
        // Per-plugin config.toml + data/ (created from defaults).
        let _ = std::fs::create_dir_all(dir.join("data"));
        let config_path = dir.join("config.toml");
        if !config_path.exists() {
            // Velors no_follow: a link planted at config.toml
            // (dangling, so `exists()` is false) is replaced,
            // never written through -- `fs::copy` would follow
            // it outside the plugin dir. Plugin dir is the
            // trusted root, so a linked parent below it is
            // refused too.
            let default = dir.join("config.default.toml");
            // Read the default no-follow too: a linked
            // config.default.toml must not pull an outside
            // file into the plugin's config.
            let mut read_options = std::fs::OpenOptions::new();
            read_options.read(true);
            let bytes = velors_core::no_follow::open(
                    &read_options, &default)
                .and_then(|mut f| {
                    use std::io::Read;
                    let mut b = Vec::new();
                    f.read_to_end(&mut b).map(|_| b)
                })
                .unwrap_or_else(|_|
                    format!("# {} configuration (velors plugin)\n", id)
                        .into_bytes());
            let _ = velors_core::no_follow::write_in(
                &config_path, &bytes, false, &dir);
        }
        let config = read_toml_json(&config_path);
        let kv = std::fs::read_to_string(dir.join("data").join("kv.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Json>(&t).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        for (node, default, children) in &manifest.permissions {
            self.perm_defaults.insert(
                node.clone(), (default.clone(), children.clone()));
        }
        let fingerprint = plugin_fingerprint(&dir, &manifest.entry);
        self.plugins.push(Plugin {
            manifest,
            dir,
            state: PluginState::Loaded,
            runtime: Runtime::None,
            strikes: 0,
            config,
            kv,
            last_error: String::new(),
            stats: HandlerStats::default(),
            fingerprint,
            rollback_dir: None,
        });
        let idx = self.plugins.len() - 1;
        match self.start_runtime(idx) {
            Ok(registration) => {
                self.register_listeners(&id, &registration);
                // Stage the running code for transactional
                // reload rollback (subprocess only; native
                // cannot reload). Copy is code+config, no data/.
                if self.plugins[idx].manifest.runtime_kind
                    == "subprocess"
                {
                    static STAGE_SEQ: std::sync::atomic::AtomicU64 =
                        std::sync::atomic::AtomicU64::new(0);
                    let stage = std::env::temp_dir().join(format!(
                        "velors-plugin-stage-{}-{}-{}", id,
                        std::process::id(),
                        STAGE_SEQ.fetch_add(1, Ordering::SeqCst)));
                    let src = self.plugins[idx].dir.clone();
                    if copy_plugin_dir(&src, &stage).is_ok() {
                        self.plugins[idx].rollback_dir = Some(stage);
                    }
                }
                let p = &self.plugins[idx];
                log_line(format!(
                    "[plugins] loaded {} v{} ({}, {})",
                    p.manifest.name, p.manifest.version,
                    p.manifest.runtime_kind, p.manifest.entry));
                self.fire_after("plugin.load", json!({"plugin": id}));
            }
            Err(e) => {
                self.plugins[idx].state = PluginState::Failed;
                self.plugins[idx].last_error = e.clone();
                log_line(format!("[plugins] [!] {} failed to load: {}", id, e));
            }
        }
    }

    /// Spawn/load the runtime and run the hello/on_load handshake.
    /// Returns the registration JSON {listeners:[...], commands:[...]}.
    fn start_runtime(&mut self, idx: usize) -> Result<Json, String> {
        let (kind, manifest, dir) = {
            let p = &self.plugins[idx];
            (p.manifest.runtime_kind.clone(), p.manifest.clone(), p.dir.clone())
        };
        if kind == "wasm" {
            return Err(format!(
                "plugin {}: WASM transport is not implemented yet \
                 (manifest/entry recognised; feasibility + spike \
                 criteria in docs/PLUGINS.md) — use subprocess \
                 (desktop) or native Rust for now", manifest.id));
        }
        if kind == "native" {
            let (native, _) = load_native(&manifest, &dir)?;
            self.plugins[idx].runtime = Runtime::Native(Box::new(native));
            let reg = self.native_call_json(
                idx, "on_load", &[],
                manifest.deadline_ms.max(1000))?;
            return Ok(reg);
        }
        let proc = spawn_subprocess(&manifest, &dir)?;
        self.plugins[idx].runtime = Runtime::Subprocess(Box::new(proc));
        let hello = json!({
            "api": PLUGIN_API_VERSION,
            "plugin": {
                "id": manifest.id, "name": manifest.name,
                "version": manifest.version,
                "dir": dir.to_string_lossy(),
                "data_dir": dir.join("data").to_string_lossy(),
                "config": self.plugins[idx].config.clone(),
            },
            "server": self.snapshot_server.clone(),
        });
        let reg = self.rpc_request(
            idx, "lifecycle.hello", hello, 5000)?;
        // on_load is a *request*, not a notification: host calls
        // inside on_load are serviced inline and on_enable can
        // never interleave before on_load returns. An on_load
        // error/timeout fails the load (transactional reload
        // relies on this to roll back).
        let deadline = manifest.deadline_ms.max(1000);
        self.rpc_request(idx, "lifecycle.load", json!({}), deadline)?;
        Ok(reg)
    }

    fn register_listeners(&mut self, plugin_id: &str, reg: &Json) {
        // Registration is plugin-supplied JSON: a
        // present-but-wrong-type field is logged and the
        // entry skipped, never silently defaulted — a
        // typo'd phase used to become a cancellable/
        // mutable before handler, priority 99 clamped
        // to monitor, and `ignore_cancelled: "true"`
        // became false. Absent fields keep their
        // defaults (before / normal / false).
        if !reg.is_object() {
            log_line(format!(
                "[plugins] {}: registration is not an \
                 object — no listeners/commands registered",
                plugin_id));
            return;
        }
        match reg.get("listeners") {
            None => {}
            Some(Json::Array(list)) => {
            for l in list {
                let owned = self.listeners.iter()
                    .filter(|x| x.plugin_id == plugin_id)
                    .count();
                if owned >= 1024 {
                    log_line(format!(
                        "[plugins] {}: listener limit 1024 \
                         reached — further listeners skipped",
                        plugin_id));
                    break;
                }
                let parsed = (|| -> Result<
                    (String, String, u8, bool, String), String>
                {
                    if !l.is_object() {
                        return Err(
                            "listener must be an object".into());
                    }
                    let event = reg_text(l, "event", 128, true)?
                        .ok_or("listener needs an event")?;
                    let phase = match reg_text(
                        l, "phase", 16, false)?
                    {
                        None => "before".to_string(),
                        Some(p) => match p.trim()
                            .to_lowercase().as_str()
                        {
                            "before" => "before".to_string(),
                            "after" => "after".to_string(),
                            _ => return Err(format!(
                                "phase {:?} (want \
                                 before|after)", p)),
                        },
                    };
                    let priority = match l.get("priority") {
                        None => 2,
                        Some(Json::Number(n)) => match n.as_u64() {
                            Some(v) if v <= 5 => v as u8,
                            _ => return Err(format!(
                                "priority {} (want integer \
                                 0..5 or a priority name)", n)),
                        },
                        Some(Json::String(p)) => {
                            let key = p.trim().to_lowercase();
                            match key.as_str() {
                                "lowest" | "earliest" | "0"
                                | "low" | "1" | "normal"
                                | "medium" | "2" | "high" | "3"
                                | "highest" | "latest" | "4"
                                | "monitor" | "5" =>
                                    priority_rank(&key),
                                _ => return Err(format!(
                                    "priority {:?} (want \
                                     lowest..monitor or 0..5)",
                                    p)),
                            }
                        }
                        Some(_) => return Err(
                            "priority must be a name or \
                             integer 0..5".into()),
                    };
                    let ignore_cancelled =
                        match l.get("ignore_cancelled") {
                            None => false,
                            Some(v) => v.as_bool()
                                .ok_or(
                                    "ignore_cancelled must \
                                     be true/false")?,
                        };
                    // Handler is a method name or an
                    // index: a numeric index canonicalises
                    // to its string form (dispatch sends
                    // it as a string) instead of collapsing
                    // every numeric handler to "".
                    let handler = match l.get("handler") {
                        None => String::new(),
                        Some(Json::Number(n)) => match n.as_u64() {
                            Some(i) => i.to_string(),
                            None => return Err(
                                "handler index must be an \
                                 unsigned integer".into()),
                        },
                        Some(_) => reg_text(
                            l, "handler", 128, false)?
                            .unwrap_or_default(),
                    };
                    Ok((event, phase, priority,
                        ignore_cancelled, handler))
                })();
                let (registered_event, phase, priority,
                     ignore_cancelled, handler) = match parsed {
                    Ok(v) => v,
                    Err(e) => {
                        log_line(format!(
                            "[plugins] {}: listener skipped: {}",
                            plugin_id, e));
                        continue;
                    }
                };
                let event = normalize_event_name(&registered_event);
                // Exact re-registration (same named
                // handler, phase, priority) would deliver
                // every event twice; register it once.
                // An empty handler names no single
                // callback, so those are never deduped.
                if !handler.is_empty()
                    && self.listeners.iter().any(|x| {
                    x.plugin_id == plugin_id
                        && x.event == event
                        // Canonical event, not the spelling:
                        // registering the same handler as both
                        // `PlayerMoveEvent` and `player.move`
                        // is one listener, not two deliveries.
                        && x.phase == phase
                        && x.priority == priority
                        && x.ignore_cancelled
                            == ignore_cancelled
                        && x.handler == handler
                }) {
                    log_line(format!(
                        "[plugins] {}: duplicate listener \
                         {} ({}) skipped",
                        plugin_id, registered_event, phase));
                    continue;
                }
                // Honest registration warnings (never silent
                // dead handlers): wrong phase for a catalog
                // event, or a name outside the catalog (custom
                // event — fires only via events.fire_custom, or
                // a typo of a builtin).
                match event_def(&event) {
                    Some(def) => {
                        if !def.phases.split('|').any(|p| p == phase) {
                            log_line(format!(
                                "[plugins] {}: {} is {}-only, handler \
                                 registered as {} will not fire — \
                                 use phase={:?}",
                                plugin_id, event, def.phases, phase,
                                def.phases.split('|').next().unwrap_or("before")));
                        }
                        if !phase_wired(&event, &phase) {
                            // Per-phase honesty (BH lane19): an
                            // event wired before-only must warn
                            // its after-handlers too.
                            log_line(format!(
                                "[plugins] {}: {} ({}) registered; \
                                 server.rs does not fire that phase \
                                 yet (wired phases: {}; wiring: {})",
                                plugin_id, event, phase,
                                if wired_phases(&event).is_empty() {
                                    "none"
                                } else {
                                    wired_phases(&event)
                                },
                                def.wiring));
                        }
                    }
                    None if event != "*" && !event.ends_with(".*") => {
                        log_line(format!(
                            "[plugins] {}: {:?} is not a builtin event \
                             (custom event: fires via \
                             events.fire_custom only; see \
                             events.list for the catalog)",
                            plugin_id, registered_event));
                    }
                    None => {}
                }
                self.listeners.push(Listener {
                    plugin_id: plugin_id.to_string(),
                    event,
                    registered_event,
                    phase,
                    priority,
                    ignore_cancelled,
                    order: self.next_order,
                    handler,
                });
                self.next_order += 1;
            }
            }
            Some(_) => log_line(format!(
                "[plugins] {}: listeners must be a list — \
                 none registered", plugin_id)),
        }
        // Commands registered in code merge with manifest commands
        // (manifest wins on name conflict; code-only commands are
        // added so AvailableCommands still advertises them).
        // Same validation as manifest commands
        // (parse_plugin_command): an invalid code command
        // is logged and skipped, never registered with a
        // dropped permission node or console allowed by
        // a wrong-type field.
        match reg.get("commands") {
            None => {}
            Some(Json::Array(cmds)) => {
                if let Some(idx) = self.plugin_index(plugin_id) {
                    for c in cmds {
                        if self.plugins[idx].manifest
                            .commands.len() >= 256
                        {
                            log_line(format!(
                                "[plugins] {}: command limit \
                                 256 reached — further \
                                 commands skipped", plugin_id));
                            break;
                        }
                        let cmd = match parse_plugin_command(c) {
                            Ok(cmd) => cmd,
                            Err(e) => {
                                log_line(format!(
                                    "[plugins] {}: command \
                                     skipped: {}",
                                    plugin_id, e));
                                continue;
                            }
                        };
                        // Manifest (or an earlier code
                        // command) wins every name/alias:
                        // a colliding alias used to shadow
                        // the earlier command in
                        // find_command's first-match scan.
                        let collision = std::iter::once(
                            &cmd.name)
                            .chain(cmd.aliases.iter())
                            .find(|taken| {
                                self.plugins[idx].manifest
                                    .commands.iter().any(|mc| {
                                        &mc.name == *taken
                                            || mc.aliases
                                                .contains(taken)
                                    })
                            }).cloned();
                        if let Some(taken) = collision {
                            log_line(format!(
                                "[plugins] {}: command /{} \
                                 skipped: name/alias {:?} \
                                 already registered",
                                plugin_id, cmd.name, taken));
                            continue;
                        }
                        self.plugins[idx].manifest
                            .commands.push(cmd);
                    }
                }
            }
            Some(_) => log_line(format!(
                "[plugins] {}: commands must be a list — \
                 none registered", plugin_id)),
        }
    }

    pub fn enable(&mut self, id: &str) -> Result<(), String> {
        let idx = self.plugin_index(id)
            .ok_or_else(|| format!("unknown plugin {}", id))?;
        match self.plugins[idx].state {
            PluginState::Enabled => return Ok(()),
            PluginState::Failed => {
                return Err(format!("{} failed to load: {}",
                                   id, self.plugins[idx].last_error));
            }
            PluginState::Disabled => {
                // Re-start runtime (native: cannot unload, so a
                // disabled native plugin just becomes active again;
                // its listeners were kept on disable, gated by
                // state, so re-enable does not lose them).
                if matches!(self.plugins[idx].runtime, Runtime::None) {
                    let reg = self.start_runtime(idx)?;
                    self.register_listeners(id, &reg);
                }
            }
            PluginState::Loaded => {}
        }
        // Enabled *before* on_enable so host calls / listener
        // checks inside it see a live plugin; an on_enable
        // error/timeout then fails the enable honestly (state
        // Failed, registrations cleaned) instead of leaving a
        // half-enabled plugin — transactional reload needs this.
        self.plugins[idx].state = PluginState::Enabled;
        self.plugins[idx].strikes = 0;
        if let Err(e) = self.call_lifecycle(idx, "enable") {
            self.plugins[idx].state = PluginState::Failed;
            self.plugins[idx].last_error = e.clone();
            self.cleanup_registrations(id, false);
            log_line(format!("[plugins] [!] {} on_enable failed: {}", id, e));
            return Err(format!("{} on_enable failed: {}", id, e));
        }
        self.fire_after("plugin.enable", json!({"plugin": id}));
        log_line(format!("[plugins] enabled {}", id));
        Ok(())
    }

    /// Drop a plugin's tasks/services (and listeners unless
    /// `keep_native_listeners`), pending forms. Shared by
    /// disable / failed enable / failed reload cleanup.
    fn cleanup_registrations(&mut self, id: &str, keep_native_listeners: bool) {
        for t in self.tasks.iter().filter(|t| t.plugin_id == id) {
            t.cancelled.store(true, Ordering::SeqCst);
        }
        self.tasks.retain(|t| t.plugin_id != id);
        let is_native = self.plugin_index(id)
            .map(|i| self.plugins[i].manifest.runtime_kind == "native")
            .unwrap_or(false);
        if !(keep_native_listeners && is_native) {
            self.listeners.retain(|l| l.plugin_id != id);
        }
        let dropped_services: Vec<String> = self.services.iter()
            .filter(|(_, svc)| svc.plugin_id == id)
            .map(|(name, _)| name.clone()).collect();
        self.services.retain(|_, svc| svc.plugin_id != id);
        for name in dropped_services {
            self.fire_after("service.unregister",
                json!({"service": name, "plugin": id}));
        }
        self.pending_forms.retain(|_, (pid, _)| pid != id);
        self.ai_profiles.retain(|(pid, _), _| pid != id);
        if let Some(players) = self.sidebar_state
            .as_object_mut().and_then(|m| m.remove(id))
        {
            if let Some(players) = players.as_object() {
                for player in players.keys() {
                    self.actions.push(json!({
                        "action": "ui.clear_sidebar",
                        "plugin": id,
                        "player": player,
                    }));
                }
            }
        }
        // Boss bars are live client UI owned by this plugin:
        // queue a hide for every visible leg and drop the
        // mirror, so disable/reload never leaves a bar stuck
        // on players' screens with nobody able to update it.
        // The server applier drains these on its next pass.
        if let Some(bars) = self.bossbar_state["bars"]
            .as_object_mut()
            .and_then(|m| m.remove(id))
        {
            if let Some(bars) = bars.as_object() {
                for (bar_id, bar) in bars {
                    let visible = bar
                        .get("visible")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    if visible {
                        for (leg, _) in bossbar_legs(
                            bar_id,
                            &bossbar_mirror_audience(bar),
                        ) {
                            self.actions.push(json!({
                                "action": "bossbar.hide",
                                "plugin": id,
                                "id": leg,
                            }));
                        }
                    }
                }
            }
        }
    }

    pub fn disable(&mut self, id: &str) -> Result<(), String> {
        let idx = self.plugin_index(id)
            .ok_or_else(|| format!("unknown plugin {}", id))?;
        if self.plugins[idx].state != PluginState::Enabled
            && self.plugins[idx].state != PluginState::Loaded
        {
            return Ok(());
        }
        let _ = self.call_lifecycle(idx, "disable");
        self.plugins[idx].state = PluginState::Disabled;
        // Cancel tasks, drop services. Listeners: subprocess
        // listeners go (re-registered on restart); native
        // listeners stay registered but gated by state in
        // dispatch, so disable -> enable keeps working (the
        // library cannot be unloaded/re-registered anyway).
        self.cleanup_registrations(id, true);
        self.save_kv(idx);
        // Subprocess: graceful shutdown then kill. Native: mark
        // inactive only — the library stays mapped (documented).
        if let Runtime::Subprocess(proc) = &mut self.plugins[idx].runtime {
            let _ = proc_write(&proc.writer, &json!({
                "jsonrpc": "2.0", "method": "lifecycle.shutdown",
                "params": {},
            }));
            std::thread::sleep(Duration::from_millis(50));
            let _ = proc.child.kill();
            let _ = proc.child.wait();
        }
        if matches!(self.plugins[idx].runtime, Runtime::Subprocess(_)) {
            self.plugins[idx].runtime = Runtime::None;
        }
        log_line(format!("[plugins] disabled {}", id));
        self.fire_after("plugin.disable", json!({"plugin": id}));
        Ok(())
    }

    /// Remove a plugin entry entirely (kill subprocess, drop
    /// registrations). Used by transactional reload; not a
    /// public uninstall (files stay on disk).
    fn remove_plugin_entry(&mut self, id: &str) {
        let Some(idx) = self.plugin_index(id) else { return };
        if self.plugins[idx].state == PluginState::Enabled
            || self.plugins[idx].state == PluginState::Loaded
        {
            let _ = self.disable(id);
        }
        self.cleanup_registrations(id, false);
        if let Some(idx) = self.plugin_index(id) {
            if let Runtime::Subprocess(proc) =
                &mut self.plugins[idx].runtime
            {
                let _ = proc.child.kill();
                let _ = proc.child.wait();
            }
            if let Some(stage) = self.plugins[idx].rollback_dir.take() {
                let _ = std::fs::remove_dir_all(stage);
            }
            self.plugins.remove(idx);
        }
    }

    /// Transactional hot reload (subprocess plugins): the new
    /// manifest is parsed/validated *before* the old plugin is
    /// touched, the old folder is staged to a temp backup, and
    /// if the new code fails to load/enable the old version is
    /// reloaded from the backup (config/KV still point at the
    /// real folder) instead of vanishing mid-game. Native/WASM:
    /// reported honestly, old plugin untouched.
    pub fn reload(&mut self, id: Option<&str>) -> String {
        match id {
            Some(id) => {
                let Some(idx) = self.plugin_index(id) else {
                    // Maybe a newly dropped folder: rescan.
                    self.load_all();
                    return format!("rescanned plugins/ ({} not previously known)", id);
                };
                let kind = self.plugins[idx].manifest.runtime_kind.clone();
                if kind == "native" {
                    return format!(
                        "{} is a native plugin: reload needs a server \
                         restart (library cannot be unloaded)", id);
                }
                if kind == "wasm" {
                    return format!(
                        "{} is a WASM plugin: no WASM transport yet, \
                         nothing to reload", id);
                }
                let dir = self.plugins[idx].dir.clone();
                let old_manifest = self.plugins[idx].manifest.clone();
                let old_stats = self.plugins[idx].stats;
                // 1) Validate the new manifest first — a typo
                //    must not take the running plugin down.
                let new_manifest = match parse_manifest(&dir) {
                    Ok(m) => m,
                    Err(e) => return format!(
                        "reload {} aborted, old version still \
                         running: {}", id, e),
                };
                if new_manifest.id != id {
                    return format!(
                        "reload {} aborted, old version still \
                         running: manifest id changed to {}",
                        id, new_manifest.id);
                }
                if !api_compatible(&new_manifest.api) {
                    return format!(
                        "reload {} aborted, old version still \
                         running: api {:?} does not accept host {}",
                        id, new_manifest.api, PLUGIN_API_VERSION);
                }
                if new_manifest.runtime_kind != "subprocess" {
                    return format!(
                        "reload {} aborted, old version still \
                         running: runtime kind changed to {} \
                         (restart to switch transports)",
                        id, new_manifest.runtime_kind);
                }
                if new_manifest.command.is_none()
                    && !dir.join(&new_manifest.entry).exists()
                {
                    return format!(
                        "reload {} aborted, old version still \
                         running: entry {:?} not found",
                        id, new_manifest.entry);
                }
                // 2) The rollback copy was staged at load time
                //    (files on disk are already the new code).
                let backup = self.plugins[idx].rollback_dir.take()
                    .unwrap_or_default();
                let staged = !backup.as_os_str().is_empty()
                    && backup.join(&old_manifest.entry).exists();
                // 3) Swap.
                self.remove_plugin_entry(id);
                self.load_one(new_manifest, dir.clone());
                let new_ok = self.plugin_index(id)
                    .map(|i| self.plugins[i].state != PluginState::Failed)
                    .unwrap_or(false)
                    && self.enable(id).is_ok();
                if new_ok {
                    if let Some(i) = self.plugin_index(id) {
                        self.plugins[i].stats = old_stats;
                    }
                    let _ = std::fs::remove_dir_all(&backup);
                    self.fire_after("plugin.reload",
                        json!({"plugin": id, "rolled_back": false}));
                    return format!("reloaded {}", id);
                }
                let why = self.plugin_index(id)
                    .map(|i| self.plugins[i].last_error.clone())
                    .unwrap_or_else(|| "load failed".into());
                // 4) Roll back to the staged old version. The
                //    new (broken) files stay on disk for fixing;
                //    the running process comes from the backup,
                //    config/KV/data_dir point at the real folder.
                self.remove_plugin_entry(id);
                if staged {
                    self.load_one(old_manifest, backup.clone());
                    match self.enable(id) {
                        Ok(()) => {
                            if let Some(i) = self.plugin_index(id) {
                                self.plugins[i].stats = old_stats;
                                self.plugins[i].dir = dir.clone();
                                self.plugins[i].fingerprint =
                                    plugin_fingerprint(
                                        &dir,
                                        &self.plugins[i].manifest
                                            .entry.clone());
                            }
                            self.fire_after("plugin.reload",
                                json!({"plugin": id,
                                       "rolled_back": true}));
                            format!(
                                "reload {} failed ({}); rolled back \
                                 to previous version", id, why)
                        }
                        Err(e) => format!(
                            "reload {} failed ({}); rollback also \
                             failed: {}", id, why, e),
                    }
                } else {
                    format!(
                        "reload {} failed ({}); no rollback staged \
                         (backup copy failed)", id, why)
                }
            }
            None => {
                let ids: Vec<String> = self.plugins.iter()
                    .map(|p| p.manifest.id.clone()).collect();
                let mut out = Vec::new();
                for id in ids {
                    out.push(self.reload(Some(&id)));
                }
                // Pick up newly added plugin folders too.
                let before = self.plugins.len();
                self.load_all_new();
                if self.plugins.len() > before {
                    out.push(format!(
                        "loaded {} new plugin(s)",
                        self.plugins.len() - before));
                }
                if out.is_empty() {
                    "no plugins to reload".into()
                } else {
                    out.join("; ")
                }
            }
        }
    }

    /// Reload subprocess plugins whose manifest/entry changed on
    /// disk since load (file-watcher without a watcher thread).
    /// server.rs hook: call ~1/s from the tick loop (cheap stat
    /// per plugin) or on `/plugins reload`. Returns summaries.
    pub fn reload_changed(&mut self) -> Vec<String> {
        let changed: Vec<String> = self.plugins.iter()
            .filter(|p| {
                p.state == PluginState::Enabled
                    && p.manifest.runtime_kind == "subprocess"
                    && plugin_fingerprint(&p.dir, &p.manifest.entry)
                        != p.fingerprint
            })
            .map(|p| p.manifest.id.clone())
            .collect();
        changed.iter().map(|id| self.reload(Some(id))).collect()
    }

    fn load_all_new(&mut self) {
        let dir = self.plugins_dir();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            let mut paths: Vec<PathBuf> = entries.flatten()
                .map(|e| e.path()).filter(|p| p.is_dir()).collect();
            paths.sort();
            for path in paths {
                if !path.join("velors-plugin.toml").exists() {
                    continue;
                }
                if let Ok(m) = parse_manifest(&path) {
                    if self.plugin_index(&m.id).is_none()
                        && api_compatible(&m.api)
                    {
                        let id = m.id.clone();
                        self.load_one(m, path);
                        let _ = self.enable(&id);
                    }
                }
            }
        }
    }

    fn call_lifecycle(&mut self, idx: usize, what: &str) -> Result<(), String> {
        match &self.plugins[idx].runtime {
            Runtime::Subprocess(_) => {
                let method = if what == "enable" {
                    "lifecycle.enable"
                } else {
                    "lifecycle.disable"
                };
                // Request (not notify) so host calls made inside
                // on_enable/on_disable are serviced synchronously.
                let deadline = self.plugins[idx].manifest.deadline_ms.max(1000);
                self.rpc_request(idx, method, json!({}), deadline)?;
                Ok(())
            }
            Runtime::Native(_) => {
                let deadline =
                    self.plugins[idx].manifest.deadline_ms.max(1000);
                self.native_call_void(idx, what, deadline)
            }
            Runtime::None => Ok(()),
        }
    }

    fn save_kv(&self, idx: usize) {
        let p = &self.plugins[idx];
        let path = p.dir.join("data").join("kv.json");
        // Velors no_follow: plugin data may come from an
        // untrusted tree; a link at kv.json is replaced,
        // never written through, and a linked `data/` below
        // the plugin dir (trusted root) is refused.
        let _ = velors_core::no_follow::write_in(
            &path, Json::Object(p.kv.clone()).to_string().as_bytes(),
            false, &p.dir);
    }

    // -- subprocess RPC ---------------------------------------------------

    fn rpc_notify(&mut self, idx: usize, method: &str, params: Json)
        -> Result<(), String>
    {
        let writer = match &self.plugins[idx].runtime {
            Runtime::Subprocess(proc) => proc.writer.clone(),
            _ => return Err("not a subprocess plugin".into()),
        };
        proc_write(&writer, &json!({
            "jsonrpc": "2.0", "method": method, "params": params,
        }))
    }

    /// Synchronous request/response. While waiting, `host.call`
    /// requests from the plugin are serviced inline (full-duplex
    /// pipe), which is what lets a before-handler call
    /// `player.send_message(...)` and then return the mutated event.
    fn rpc_request(
        &mut self,
        idx: usize,
        method: &str,
        params: Json,
        deadline_ms: u64,
    ) -> Result<Json, String> {
        // Handler timing stats (event/command/task/service only;
        // lifecycle/hello are not handler latency).
        let started = Instant::now();
        let result = self.rpc_request_inner(idx, method, params, deadline_ms);
        if method.starts_with("event.")
            || method.starts_with("command.")
            || method.starts_with("task.")
            || method.starts_with("service.")
        {
            self.record_handler(idx, started.elapsed(), deadline_ms);
        }
        result
    }

    fn rpc_request_inner(
        &mut self,
        idx: usize,
        method: &str,
        params: Json,
        deadline_ms: u64,
    ) -> Result<Json, String> {
        let plugin_id = self.plugins[idx].manifest.id.clone();
        let (writer, lines, req_id) = match &mut self.plugins[idx].runtime {
            Runtime::Subprocess(proc) => {
                let id = proc.next_id;
                proc.next_id += 1;
                (proc.writer.clone(), proc.lines.clone(), id)
            }
            _ => return Err("not a subprocess plugin".into()),
        };
        proc_write(&writer, &json!({
            "jsonrpc": "2.0", "id": req_id, "method": method,
            "params": params,
        }))?;
        let deadline = Instant::now() + Duration::from_millis(deadline_ms);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(format!(
                    "plugin {} timed out on {} ({} ms)",
                    plugin_id, method, deadline_ms));
            }
            let line = match lines.recv_timeout(remaining) {
                Ok(l) => l,
                Err(_) => {
                    return Err(format!(
                        "plugin {} timed out / exited on {}",
                        plugin_id, method));
                }
            };
            let msg: Json = match serde_json::from_str(&line) {
                Ok(v) => v,
                Err(_) => {
                    // SDKs must keep stdout protocol-only; anything
                    // else is treated as a log line, not a crash.
                    log_plugin_stdout_line(&plugin_id, &line);
                    continue;
                }
            };
            if msg.get("method").and_then(|m| m.as_str()) == Some("host.call") {
                let call_id = msg.get("id").cloned().unwrap_or(json!(null));
                let p = msg.get("params").cloned().unwrap_or_else(|| json!({}));
                let call = s(&p, "call");
                let args = p.get("args").cloned().unwrap_or_else(|| json!({}));
                let reply = match self.handle_host_call(&plugin_id, &call, &args) {
                    Ok(v) => json!({"jsonrpc": "2.0", "id": call_id, "result": v}),
                    Err(e) => json!({"jsonrpc": "2.0", "id": call_id,
                        "error": {"code": -32000, "message": e}}),
                };
                proc_write(&writer, &reply)?;
                continue;
            }
            if msg.get("id").and_then(|i| i.as_u64()) == Some(req_id) {
                if let Some(err) = msg.get("error") {
                    return Err(format!(
                        "plugin {} error on {}: {}",
                        plugin_id, method,
                        err.get("message").and_then(|m| m.as_str())
                            .unwrap_or("unknown")));
                }
                return Ok(msg.get("result").cloned().unwrap_or(json!(null)));
            }
            // Stale/late response or notification: ignore.
        }
    }

    /// Drain unsolicited host.call requests (from after-event /
    /// task / background-thread code in subprocess plugins).
    pub fn poll(&mut self) {
        if !self.enabled {
            return;
        }
        for idx in 0..self.plugins.len() {
            if self.plugins[idx].state != PluginState::Enabled {
                continue;
            }
            let (writer, lines, plugin_id) = match &self.plugins[idx].runtime {
                Runtime::Subprocess(proc) => (
                    proc.writer.clone(), proc.lines.clone(),
                    self.plugins[idx].manifest.id.clone(),
                ),
                _ => continue,
            };
            // Bounded drain so one chatty plugin cannot eat the tick.
            for _ in 0..64 {
                let Ok(line) = lines.try_recv() else { break };
                let Ok(msg) = serde_json::from_str::<Json>(&line) else {
                    log_plugin_stdout_line(&plugin_id, &line);
                    continue;
                };
                if msg.get("method").and_then(|m| m.as_str())
                    == Some("host.call")
                {
                    let call_id = msg.get("id").cloned().unwrap_or(json!(null));
                    let p = msg.get("params").cloned()
                        .unwrap_or_else(|| json!({}));
                    let reply = match self.handle_host_call(
                        &plugin_id, &s(&p, "call"),
                        &p.get("args").cloned().unwrap_or_else(|| json!({})),
                    ) {
                        Ok(v) => json!({"jsonrpc": "2.0", "id": call_id,
                                        "result": v}),
                        Err(e) => json!({"jsonrpc": "2.0", "id": call_id,
                            "error": {"code": -32000, "message": e}}),
                    };
                    let _ = proc_write(&writer, &reply);
                }
            }
            // Reap dead subprocesses.
            if let Runtime::Subprocess(proc) = &mut self.plugins[idx].runtime {
                if let Ok(Some(status)) = proc.child.try_wait() {
                    log_line(format!(
                        "[plugins] [!] {} process exited ({}) — disabled",
                        plugin_id, status));
                    self.plugins[idx].state = PluginState::Failed;
                    self.plugins[idx].last_error =
                        format!("process exited {}", status);
                    self.plugins[idx].runtime = Runtime::None;
                    self.listeners.retain(|l| l.plugin_id != plugin_id);
                }
            }
        }
    }

    // -- native calls ------------------------------------------------------

    fn with_native_context<R>(
        &mut self,
        idx: usize,
        f: impl FnOnce(&Native) -> R,
    ) -> Option<R> {
        let plugin_id = self.plugins[idx].manifest.id.clone();
        CURRENT_MANAGER.with(|c| c.set(self as *mut PluginManager));
        CURRENT_PLUGIN.with(|p| *p.borrow_mut() = plugin_id);
        let out = match &self.plugins[idx].runtime {
            Runtime::Native(native) => Some(f(native)),
            _ => None,
        };
        CURRENT_MANAGER.with(|c| c.set(std::ptr::null_mut()));
        CURRENT_PLUGIN.with(|p| p.borrow_mut().clear());
        out
    }

    fn native_take_string(&mut self, idx: usize, ptr: *const c_char)
        -> Option<String>
    {
        if ptr.is_null() {
            return None;
        }
        let text = unsafe { CStr::from_ptr(ptr) }
            .to_str().map(str::to_string).ok();
        // Let the plugin free its allocation.
        let _ = self.with_native_context(idx, |native| unsafe {
            if let Some(free) = native.vtable.free_string {
                free(native.self_ptr, ptr);
            }
        });
        text
    }

    /// Record one handler timing; returns true on deadline overrun.
    fn record_handler(&mut self, idx: usize, elapsed: Duration,
                      deadline_ms: u64) -> bool {
        if idx < self.plugins.len() {
            self.plugins[idx].stats.record(elapsed, deadline_ms)
        } else {
            elapsed > Duration::from_millis(deadline_ms)
        }
    }

    /// Native handler call with deadline accounting + watchdog.
    /// Native code cannot be preempted/killed safely, so an
    /// overrun is detected on return: the result is discarded
    /// (Err) and the caller strikes the plugin. The watchdog
    /// thread logs the stuck plugin/event *while* it runs.
    fn native_call_json(
        &mut self,
        idx: usize,
        what: &str,
        args: &[&str],
        deadline_ms: u64,
    ) -> Result<Json, String> {
        let plugin_id = self.plugins[idx].manifest.id.clone();
        let label = if what == "event" && !args.is_empty() {
            format!("event {} ({})", args[0],
                    args.get(1).copied().unwrap_or(""))
        } else {
            what.to_string()
        };
        self.watchdog.ensure_thread(&mut self.watchdog_started);
        let generation = self.watchdog.begin(&plugin_id, &label, deadline_ms);
        let started = Instant::now();
        let cargs: Vec<CString> = args.iter()
            .map(|a| CString::new(*a).unwrap_or_default()).collect();
        let ptr = self.with_native_context(idx, |native| unsafe {
            match what {
                "on_load" => native.vtable.on_load
                    .map(|f| f(native.self_ptr)),
                "event" => native.vtable.handle_event.map(|f| {
                    f(native.self_ptr, cargs[0].as_ptr(),
                      cargs[1].as_ptr(), cargs[2].as_ptr())
                }),
                "command" | "service" => {
                    let f = if what == "command" {
                        native.vtable.handle_command
                    } else {
                        native.vtable.handle_service
                    };
                    f.map(|f| f(native.self_ptr, cargs[0].as_ptr(),
                                cargs[1].as_ptr(), cargs[2].as_ptr()))
                }
                _ => None,
            }
        }).flatten();
        let result = match ptr {
            Some(p) => match self.native_take_string(idx, p) {
                Some(text) => serde_json::from_str(&text)
                    .map_err(|e| format!("native plugin bad JSON: {}", e)),
                None => Ok(json!(null)),
            },
            None => Ok(json!(null)),
        };
        let elapsed = started.elapsed();
        self.watchdog.end(generation);
        if self.record_handler(idx, elapsed, deadline_ms) {
            log_line(format!(
                "[plugins] WATCHDOG: native plugin {} {} took {} ms \
                 (deadline {} ms) — result discarded",
                plugin_id, label, elapsed.as_millis(), deadline_ms));
            return Err(format!(
                "native handler {} exceeded deadline ({} ms > {} ms)",
                label, elapsed.as_millis(), deadline_ms));
        }
        result
    }

    fn native_call_void(&mut self, idx: usize, what: &str,
                        deadline_ms: u64) -> Result<(), String> {
        let plugin_id = self.plugins[idx].manifest.id.clone();
        self.watchdog.ensure_thread(&mut self.watchdog_started);
        let generation = self.watchdog.begin(
            &plugin_id, &format!("lifecycle.{}", what), deadline_ms);
        let started = Instant::now();
        let _ = self.with_native_context(idx, |native| unsafe {
            let f = if what == "enable" {
                native.vtable.on_enable
            } else {
                native.vtable.on_disable
            };
            if let Some(f) = f {
                f(native.self_ptr);
            }
        });
        let elapsed = started.elapsed();
        self.watchdog.end(generation);
        if self.record_handler(idx, elapsed, deadline_ms) {
            log_line(format!(
                "[plugins] WATCHDOG: native plugin {} lifecycle.{} \
                 took {} ms (deadline {} ms)",
                plugin_id, what, elapsed.as_millis(), deadline_ms));
            return Err(format!(
                "native lifecycle.{} exceeded deadline ({} ms > {} ms)",
                what, elapsed.as_millis(), deadline_ms));
        }
        Ok(())
    }

    fn native_call_task(&mut self, idx: usize, task_id: u64, name: &str)
        -> Result<(), String>
    {
        let plugin_id = self.plugins[idx].manifest.id.clone();
        let deadline_ms = self.plugins[idx].manifest.deadline_ms;
        self.watchdog.ensure_thread(&mut self.watchdog_started);
        let generation = self.watchdog.begin(
            &plugin_id, &format!("task {}", name), deadline_ms);
        let started = Instant::now();
        let cname = CString::new(name).unwrap_or_default();
        let _ = self.with_native_context(idx, |native| unsafe {
            if let Some(f) = native.vtable.handle_task {
                f(native.self_ptr, task_id, cname.as_ptr());
            }
        });
        let elapsed = started.elapsed();
        self.watchdog.end(generation);
        if self.record_handler(idx, elapsed, deadline_ms) {
            return Err(format!(
                "native task {} exceeded deadline ({} ms > {} ms)",
                name, elapsed.as_millis(), deadline_ms));
        }
        Ok(())
    }

    // -- events ------------------------------------------------------------

    /// `event` must already be normalised (all callers
    /// normalise once at dispatch entry); re-normalising
    /// here cost an allocation + catalog scan per event.
    fn sorted_listeners(&self, event: &str, phase: &str) -> Vec<Listener> {
        let mut list: Vec<Listener> = self.listeners.iter()
            .filter(|l| {
                l.phase == phase && event_matches(&l.event, event)
                    && self.plugin_enabled(&l.plugin_id)
            })
            .cloned().collect();
        list.sort_by_key(|l| (l.priority, l.order));
        list
    }

    fn strike(&mut self, plugin_id: &str, why: &str) {
        if let Some(idx) = self.plugin_index(plugin_id) {
            self.plugins[idx].strikes += 1;
            let strikes = self.plugins[idx].strikes;
            log_line(format!(
                "[plugins] [!] {} handler error (strike {}/{}): {}",
                plugin_id, strikes, MAX_STRIKES, why));
            if strikes >= MAX_STRIKES {
                log_line(format!(
                    "[plugins] [!] {} auto-disabled after {} strikes",
                    plugin_id, strikes));
                let _ = self.disable(plugin_id);
            }
        }
    }

    /// Before-event: cancellable + mutable, priority ordered.
    /// Returns the (possibly mutated) event object; check
    /// `cancelled`. Monitor-priority mutations are ignored.
    pub fn fire_before(&mut self, event: &str, mut data: Json) -> Json {
        if !self.enabled {
            return data;
        }
        let mut event_owned = None;
        let (event, def) =
            canonical_event_name(event, &mut event_owned);
        if !data.is_object() {
            data = json!({"value": data});
        }
        // `cancelled` is a bool contract: a non-bool seed
        // (or handler rewrite below) must not ride through
        // to callers that read it as truthy/falsy by type.
        data["cancelled"] = json!(data.get("cancelled")
            .and_then(|c| c.as_bool()).unwrap_or(false));
        data["_event"] = json!(event);
        data["_phase"] = json!("before");
        // Custom events are cancellable by their firer;
        // stamp it too, so a handler cannot inject its own
        // `_cancellable` claim into the payload.
        data["_cancellable"] =
            json!(def.map(|d| d.cancellable).unwrap_or(true));
        if let Some(def) = def {
            if !def.cancellable {
                data["cancelled"] = json!(false);
            }
        }
        // Global per-event budget: N listeners cannot stack N
        // deadlines into one tick stall. Each handler gets
        // min(its manifest deadline, remaining budget).
        let budget_end = Instant::now()
            + Duration::from_millis(EVENT_BUDGET_MS);
        for listener in self.sorted_listeners(event, "before") {
            // Re-check per listener: a strike earlier in this
            // dispatch may have auto-disabled this plugin.
            if !self.plugin_enabled(&listener.plugin_id) {
                continue;
            }
            let cancelled = data.get("cancelled")
                .and_then(|c| c.as_bool()).unwrap_or(false);
            if cancelled && listener.ignore_cancelled {
                continue;
            }
            let remaining = budget_end
                .saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                log_line(format!(
                    "[plugins] {} before-event budget ({} ms) \
                     exhausted; skipping {} and later listeners",
                    event, EVENT_BUDGET_MS, listener.plugin_id));
                break;
            }
            let Some(idx) = self.plugin_index(&listener.plugin_id) else {
                continue;
            };
            let deadline = self.plugins[idx].manifest.deadline_ms
                .min(remaining.as_millis() as u64).max(1);
            let result = match &self.plugins[idx].runtime {
                Runtime::Subprocess(_) => self.rpc_request(
                    idx, "event.before",
                    json!({"event": listener.registered_event,
                           "data": data.clone(),
                           "handler": listener.handler}),
                    deadline),
                Runtime::Native(_) => self.native_call_json(
                    idx, "event",
                    &[event, "before", &data.to_string()], deadline),
                Runtime::None => continue,
            };
            match result {
                Ok(mutated) if mutated.is_object() => {
                    if listener.priority >= 5 {
                        // MONITOR: observe-only.
                        continue;
                    }
                    match def {
                        // Builtin event: only declared mutable
                        // fields (+ cancelled when cancellable)
                        // may change; identity fields (player,
                        // entity, position, ...) are restored so
                        // a handler cannot spoof the record the
                        // server passed in. Custom events keep
                        // the free-form payload contract.
                        Some(def) => {
                            for field in def.mutable {
                                if let Some(v) = mutated.get(*field) {
                                    data[*field] = v.clone();
                                }
                            }
                            if def.cancellable {
                                if let Some(c) = mutated
                                    .get("cancelled")
                                    .and_then(|c| c.as_bool())
                                {
                                    data["cancelled"] = json!(c);
                                }
                            } else {
                                data["cancelled"] = json!(false);
                            }
                        }
                        None => {
                            data = mutated;
                            data["cancelled"] = json!(data
                                .get("cancelled")
                                .and_then(|c| c.as_bool())
                                .unwrap_or(false));
                            data["_event"] = json!(event);
                            data["_phase"] = json!("before");
                            data["_cancellable"] = json!(true);
                        }
                    }
                }
                Ok(_) => {}
                // Includes native deadline overruns: mutation
                // discarded, strike counted (3 = auto-disable).
                Err(e) => self.strike(&listener.plugin_id, &e),
            }
        }
        data
    }

    /// After-event: observe-only, cannot cancel. Subprocess
    /// notifications are fire-and-forget; host calls they make are
    /// serviced by `poll()` on the next tick. Native after
    /// handlers are timed/watchdogged like before handlers.
    pub fn fire_after(&mut self, event: &str, mut data: Json) {
        if !self.enabled {
            return;
        }
        let mut event_owned = None;
        let (event, def) =
            canonical_event_name(event, &mut event_owned);
        if !data.is_object() {
            data = json!({"value": data});
        }
        data["_event"] = json!(event);
        data["_phase"] = json!("after");
        data["_cancellable"] = json!(def
            .map(|d| d.cancellable).unwrap_or(true));
        data["cancelled"] = json!(data.get("cancelled")
            .and_then(|c| c.as_bool()).unwrap_or(false));
        for listener in self.sorted_listeners(event, "after") {
            if !self.plugin_enabled(&listener.plugin_id) {
                continue;
            }
            let Some(idx) = self.plugin_index(&listener.plugin_id) else {
                continue;
            };
            match &self.plugins[idx].runtime {
                Runtime::Subprocess(_) => {
                    let _ = self.rpc_notify(idx, "event.after",
                        json!({"event": listener.registered_event,
                               "data": data.clone(),
                               "handler": listener.handler}));
                }
                Runtime::Native(_) => {
                    let deadline =
                        self.plugins[idx].manifest.deadline_ms;
                    if let Err(e) = self.native_call_json(
                        idx, "event",
                        &[event, "after", &data.to_string()], deadline)
                    {
                        self.strike(&listener.plugin_id, &e);
                    }
                }
                Runtime::None => {}
            }
        }
    }

    /// Deliver an after-event to one plugin only (form responses).
    fn fire_after_to(&mut self, plugin_id: &str, event: &str,
                     mut data: Json) {
        if !self.enabled || !self.plugin_enabled(plugin_id) {
            return;
        }
        let mut event_owned = None;
        let (event, def) =
            canonical_event_name(event, &mut event_owned);
        if !data.is_object() {
            data = json!({"value": data});
        }
        data["_event"] = json!(event);
        data["_phase"] = json!("after");
        data["_cancellable"] = json!(def
            .map(|d| d.cancellable).unwrap_or(true));
        data["cancelled"] = json!(data.get("cancelled")
            .and_then(|c| c.as_bool()).unwrap_or(false));
        let mut delivered = false;
        for listener in self.sorted_listeners(event, "after") {
            if listener.plugin_id != plugin_id
                || !self.plugin_enabled(plugin_id)
            {
                continue;
            }
            delivered = true;
            let Some(idx) = self.plugin_index(plugin_id) else {
                return;
            };
            match &self.plugins[idx].runtime {
                Runtime::Subprocess(_) => {
                    let _ = self.rpc_notify(idx, "event.after",
                        json!({"event": listener.registered_event,
                               "data": data.clone(),
                               "handler": listener.handler}));
                }
                Runtime::Native(_) => {
                    let deadline =
                        self.plugins[idx].manifest.deadline_ms;
                    if let Err(e) = self.native_call_json(
                        idx, "event",
                        &[event, "after", &data.to_string()], deadline)
                    {
                        self.strike(plugin_id, &e);
                    }
                }
                Runtime::None => {}
            }
        }
        // Owner-targeted form answers must reach the plugin
        // that sent the form even when it registered no
        // form.response listener (SDK on_response callbacks
        // rely on this; PocketMine forms work the same way).
        if !delivered && event == "form.response"
            && self.plugin_enabled(plugin_id)
        {
            if let Some(idx) = self.plugin_index(plugin_id) {
                match &self.plugins[idx].runtime {
                    Runtime::Subprocess(_) => {
                        let _ = self.rpc_notify(
                            idx, "event.after",
                            json!({"event": event, "data": data,
                                   "handler": ""}));
                    }
                    Runtime::Native(_) => {
                        let deadline = self.plugins[idx]
                            .manifest.deadline_ms;
                        let _ = self.native_call_json(
                            idx, "event",
                            &[event, "after", &data.to_string()],
                            deadline);
                    }
                    Runtime::None => {}
                }
            }
        }
    }

    /// Integrator dispatch for a wired phase, a remaining
    /// next-wave X event (see [`NEXT_WAVE_X_EVENTS`]), or a
    /// [`SNAPSHOT_AFTER_EVENTS`] partial-phase completion.
    /// The name is historical: the 25 events promoted on
    /// 2026-12-16 keep their server.rs call sites through
    /// this entry point (see [`next_wave_dispatchable`]).
    /// Before phase: returns the final payload to apply
    /// rewrites from via [`event_outcome`], or `None` when
    /// a handler cancelled — the caller must then abort and
    /// resync whatever the client predicted. No listeners =
    /// payload unchanged (gate first, no dispatch cost).
    /// Fail-closed: an unwired, unqueued event, an
    /// after-only event's before phase, or a phase the
    /// catalog does not declare also returns `None` (and
    /// logs) rather than silently proceeding ungated.
    /// Dispatching an X event here does not move the wired
    /// count; that is the integrator's verified merge.
    pub fn fire_next_wave_before(
        &mut self, event: &str, payload: Json,
    ) -> Option<Json> {
        let canonical = canonical_event_cow(event);
        if !next_wave_dispatchable_canonical(
            &canonical, "before")
        {
            log_line(format!(
                "[plugins] fire_next_wave_before({:?}): not a \
                 dispatchable wired/next-wave/snapshot before \
                 event; refusing (fail-closed)", event));
            return None;
        }
        // X rows: half-shaped payloads refuse here too, not
        // only via gate_x_intent — an owner channel must
        // never dispatch an intent missing catalog fields.
        let payload = if NEXT_WAVE_EVENTS
            .contains(&&*canonical)
        {
            match x_channel_payload(&canonical, payload) {
                Some(p) => p,
                None => {
                    log_line(format!(
                        "[plugins] fire_next_wave_before({:?}): \
                         X payload missing catalog fields; \
                         refusing (fail-closed)", event));
                    return None;
                }
            }
        } else {
            payload
        };
        self.gate_host_event(&canonical, payload)
    }

    /// After phase of [`Self::fire_next_wave_before`]: fire
    /// with final values once the action applied. Returns
    /// true when dispatched to the bus (listeners exist and
    /// the duplicate-after guard let it through), false when
    /// nobody listens, the event/phase is not dispatchable,
    /// or this action's after already fired from the
    /// snapshot diff. Multi-site events may carry a string
    /// `_dedup_key` (unique per action, e.g. actor+tick) in
    /// the payload: a second site firing the same key is
    /// suppressed (plan §5 one-action-one-fire).
    pub fn fire_next_wave_after(
        &mut self, event: &str, payload: Json,
    ) -> bool {
        let canonical = canonical_event_cow(event);
        if !next_wave_dispatchable_canonical(
            &canonical, "after")
        {
            log_line(format!(
                "[plugins] fire_next_wave_after({:?}): not a \
                 dispatchable wired/next-wave/snapshot after \
                 event; not fired", event));
            return false;
        }
        let payload = if NEXT_WAVE_EVENTS
            .contains(&&*canonical)
        {
            match x_channel_payload(&canonical, payload) {
                Some(p) => p,
                None => {
                    log_line(format!(
                        "[plugins] fire_next_wave_after({:?}): \
                         X payload missing catalog fields; \
                         not fired (fail-closed)", event));
                    return false;
                }
            }
        } else {
            payload
        };
        self.dispatch_after_guarded(&canonical, payload)
    }

    /// Typed before-gate for one X intent from the owner
    /// channel (entities.rs / containers.rs): validates the
    /// intent against [`X_CHANNEL_CONTRACTS`] via
    /// [`x_channel_payload`], then dispatches before.
    /// Unlike [`Self::fire_next_wave_before`], whose `None`
    /// conflates cancel with refusal, the owner can tell
    /// [`XGate::Cancelled`] (apply the contract
    /// `cancel_effect`, leave world state untouched) from
    /// [`XGate::Invalid`] (a bug in the channel: non-X
    /// event or missing catalog fields — also do not
    /// commit, and log upstream). On [`XGate::Proceed`]
    /// the payload carries handler rewrites; extract them
    /// only via [`event_outcome`] clamped accessors, commit
    /// exactly that, then call [`Self::fire_x_after`] with
    /// the final values. No listeners = Proceed unchanged.
    /// Dispatching here does NOT wire the event: the row
    /// leaves [`NEXT_WAVE_EVENTS`] only when the owner
    /// channel + server.rs trigger land verified
    /// ([`x_promotable_phases`]).
    pub fn gate_x_intent(
        &mut self, event: &str, intent: Json,
    ) -> XGate {
        let canonical = canonical_event_cow(event);
        let Some(payload) =
            x_channel_payload(&canonical, intent)
        else {
            log_line(format!(
                "[plugins] gate_x_intent({:?}): not an X \
                 event or intent missing catalog fields; \
                 refusing (fail-closed)", event));
            return XGate::Invalid;
        };
        match self.gate_host_event(&canonical, payload) {
            Some(final_payload) => XGate::Proceed(final_payload),
            None => XGate::Cancelled,
        }
    }

    /// After phase of [`Self::gate_x_intent`]: validate the
    /// final-values payload the same way, stamp the
    /// contract dedup key when the owner supplies one
    /// (shape per [`XChannelContract::dedup_key`], unique
    /// per action), and dispatch through the duplicate-
    /// after guard. Returns false when invalid, nobody
    /// listens, or this action's after already fired.
    pub fn fire_x_after(
        &mut self, event: &str, finals: Json,
        dedup_key: Option<&str>,
    ) -> bool {
        let canonical = canonical_event_cow(event);
        let Some(mut payload) =
            x_channel_payload(&canonical, finals)
        else {
            log_line(format!(
                "[plugins] fire_x_after({:?}): not an X \
                 event or payload missing catalog fields; \
                 not fired (fail-closed)", event));
            return false;
        };
        if let Some(key) = dedup_key.filter(|k| !k.is_empty()) {
            payload["_dedup_key"] = json!(key);
        }
        self.dispatch_after_guarded(&canonical, payload)
    }

    /// Fire an after phase exactly once per `dedup_key`
    /// (any catalog event with an after phase; the key must
    /// be unique per action — actor + tick/action id — or
    /// a later legitimate repeat inside the guard TTL is
    /// suppressed too). For multi-site funnels
    /// (`bucket_empty` x3, `projectile_launch` x3,
    /// `prepare_craft` grid syncs) where sites are
    /// alternatives, not layers.
    pub fn fire_after_once(
        &mut self, dedup_key: &str, event: &str,
        mut payload: Json,
    ) -> bool {
        let canonical = canonical_event_cow(event);
        let ok = event_def_canonical(&canonical)
            .map(|d| d.phases.split('|').any(|p| p == "after"))
            .unwrap_or(false);
        if !ok {
            log_line(format!(
                "[plugins] fire_after_once({:?}): no catalog \
                 after phase; not fired", event));
            return false;
        }
        if !payload.is_object() {
            payload = json!({"value": payload});
        }
        payload["_dedup_key"] = json!(dedup_key);
        self.dispatch_after_guarded(&canonical, payload)
    }

    fn dispatch_after_guarded(
        &mut self, event: &str, payload: Json,
    ) -> bool {
        if !self.has_listeners(event, "after") {
            return false;
        }
        if self.host_event_depth >= 8 {
            log_line(format!(
                "[plugins] {} after dispatch recursion cap \
                 hit; not fired", event));
            return false;
        }
        if !self.guard_after(event, &payload, "server") {
            return false;
        }
        self.host_event_depth += 1;
        self.fire_after(event, payload);
        self.host_event_depth -= 1;
        true
    }

    /// Claim the after source of a [`SNAPSHOT_AFTER_EVENTS`]
    /// event for the server funnel: the snapshot diff stops
    /// firing it (plan §5 exactly-one-after-source, server
    /// preferred for its richer payload). Integrator-only
    /// judgement: claim only when the funnel covers every
    /// cause, else causes it misses (death armor, mob
    /// combust, non-funnel wakes) silently lose their after
    /// — the token guard alone already prevents duplicates
    /// without that risk. Per-event coverage/owed causes
    /// and the startup call pattern for server.rs are in
    /// [`snapshot_after_claim_guidance`]; as of 2026-12-16
    /// server.rs claims none of them, deliberately.
    /// Returns false for non-snapshot events. Idempotent;
    /// does not affect the before phase.
    pub fn claim_server_after(&mut self, event: &str) -> bool {
        let canonical = canonical_event_cow(event);
        if !SNAPSHOT_AFTER_EVENTS.contains(&&*canonical) {
            return false;
        }
        self.claimed_server_after
            .insert(canonical.into_owned());
        true
    }

    /// Undo [`Self::claim_server_after`] (snapshot diff
    /// resumes firing the event, guard still applies).
    pub fn release_server_after(&mut self, event: &str) -> bool {
        let canonical = canonical_event_cow(event);
        self.claimed_server_after.remove(&*canonical)
    }

    pub fn server_after_claimed(&self, event: &str) -> bool {
        self.claimed_server_after
            .contains(&*canonical_event_cow(event))
    }

    /// Duplicate-after guard: true = deliver this after,
    /// false = same action already delivered from the other
    /// source (or same `_dedup_key`) inside the TTL.
    /// Payloads the guard cannot key (no actor identity, no
    /// state signature, no `_dedup_key`) always deliver and
    /// record nothing — never suppress on a guess.
    fn guard_after(
        &mut self, event: &str, payload: &Json,
        source: &'static str,
    ) -> bool {
        let Some(key) = after_guard_key(event, payload) else {
            return true;
        };
        let now = Instant::now();
        self.recent_after.retain(|(_, _, _, at)| {
            now.duration_since(*at)
                < Duration::from_secs(AFTER_GUARD_TTL_SECS)
        });
        let dedup = key.contains("|dedup:");
        if let Some(pos) = self.recent_after.iter().position(
            |(e, k, src, _)| {
                e == event && *k == key && (dedup || *src != source)
            })
        {
            self.recent_after.remove(pos);
            return false;
        }
        // Toggle/level state moved on: an older token for
        // this actor+event can no longer be the duplicate of
        // a future opposite edge, so drop it (rapid
        // sneak on->off->on each deliver once). Armor slots
        // are independent, so they keep their tokens.
        if event != "inventory.armor_change" && !dedup {
            if let Some((actor, _)) = key.split_once('|') {
                let prefix = format!("{}|", actor);
                self.recent_after.retain(|(e, k, _, _)| {
                    !(e == event && k.starts_with(prefix.as_str()))
                });
            }
        }
        self.recent_after
            .push((event.to_string(), key, source, now));
        true
    }

    /// A Bedrock form response came back. server.rs hook: call
    /// from the ModalFormResponse packet handler with the player
    /// record/name, the form_id from the queued
    /// `player.send_form` action, and the decoded response
    /// (button index / array / null when closed). Delivers
    /// `form.response` (after) to the owning plugin only.
    /// Returns false for unknown/stale form ids and for any
    /// responder other than the player the form was sent to:
    /// form ids are sequential and guessable, so the id alone
    /// is not identity. A wrong responder does not consume
    /// the pending entry — the addressed player can still
    /// answer (no answer-stealing, no consume-DoS).
    pub fn handle_form_response(
        &mut self,
        player: Json,
        form_id: u64,
        response: Json,
    ) -> bool {
        let Some((plugin_id, expected)) =
            self.pending_forms.get(&form_id).cloned()
        else {
            return false;
        };
        let responder = match &player {
            Json::String(n) => n.clone(),
            obj => s(obj, "name"),
        };
        if expected.is_empty() || responder.is_empty()
            || !expected.eq_ignore_ascii_case(&responder)
        {
            return false;
        }
        self.pending_forms.remove(&form_id);
        self.fire_after_to(&plugin_id, "form.response", json!({
            "player": player,
            "form_id": form_id,
            "response": response,
            "closed": response.is_null(),
        }));
        true
    }

    // -- commands ------------------------------------------------------------

    pub fn all_commands(&self) -> Vec<(String, PluginCommand)> {
        let mut out = Vec::new();
        for p in &self.plugins {
            if p.state != PluginState::Enabled {
                continue;
            }
            for c in &p.manifest.commands {
                out.push((p.manifest.id.clone(), c.clone()));
            }
        }
        out
    }

    /// May AvailableCommands advertise `cmd` at permission
    /// level 0 (normal/everyone), or must it be level 1
    /// (operator)? The node's declared default is encoded
    /// into the def itself:
    ///
    /// * no permission node -> level 0 (unrestricted, as
    ///   before);
    /// * node default `everyone` -> level 0;
    /// * node default `op` or `nobody` -> level 1. `nobody`
    ///   is still 1, not higher: [`Self::has_permission`]
    ///   passes every op unconditionally, so the default
    ///   only ever distinguishes non-op access;
    /// * node never declared, or a default string other
    ///   than the exact `everyone` -> level 1, mirroring
    ///   `has_permission` (a non-op is denied) so a def is
    ///   never advertised as public when running it would
    ///   be refused. Fail closed, never fail open.
    ///
    /// The lookup uses the merged `perm_defaults` — the
    /// same table `has_permission` authorises against — so
    /// advertisement and execution cannot drift apart when
    /// another plugin redeclares the node. Per-player
    /// grants and parent/children implication are *not*
    /// encoded: a coarse client level cannot express them,
    /// so a granted non-op may not see the command in
    /// autocomplete even though `has_permission` (still
    /// authoritative at execution) would let them run it.
    ///
    /// Because each plugin def now carries its own correct
    /// level, the merge in `commands.rs` no longer needs
    /// its floor raising plugin defs to hide op commands;
    /// that floor can be removed without exposing
    /// `op`/`nobody` commands at level 0 — and until it is
    /// removed, it will keep hiding `everyone`/unrestricted
    /// plugin commands from non-op clients.
    fn command_visible_at_level_zero(&self, cmd: &PluginCommand)
        -> bool
    {
        match cmd.permission.as_deref() {
            None => true,
            Some(node) => matches!(
                self.perm_defaults.get(node),
                Some((default, _)) if default == "everyone"),
        }
    }

    /// AvailableCommands entries for plugin commands (+ /plugins).
    /// Each plugin command's permission level encodes its
    /// permission node's default (everyone -> 0, op/nobody
    /// -> 1; see `command_visible_at_level_zero`),
    /// so callers merging these defs must not re-floor them.
    pub fn command_defs(&self) -> Vec<CommandDef> {
        let mut defs = vec![CommandDef {
            name: "plugins".into(),
            description: "List/manage velors plugins".into(),
            permission: 1,
            aliases: vec!["pl".into()],
            overloads: vec![
                vec![],
                vec![CommandParam::new(
                    "action", CommandParamKind::Type(ARG_STRING), true)],
                vec![
                    CommandParam::new(
                        "action", CommandParamKind::Type(ARG_STRING), false),
                    CommandParam::new(
                        "plugin", CommandParamKind::Type(ARG_STRING), false),
                ],
            ],
        }];
        for (_, c) in self.all_commands() {
            let overload = c.params.iter().map(|(name, ty, optional)| {
                let kind = match ty.as_str() {
                    "int" | "bool" => CommandParamKind::Type(ARG_INT),
                    "float" => CommandParamKind::Type(ARG_FLOAT),
                    "player" | "entity" | "target" =>
                        CommandParamKind::Type(ARG_TARGET),
                    "position" => CommandParamKind::Type(ARG_POSITION),
                    "blockpos" => CommandParamKind::Type(ARG_INT_POSITION),
                    "message" => CommandParamKind::Type(ARG_MESSAGE),
                    "block" => CommandParamKind::SoftEnum("Block".into()),
                    "item" => CommandParamKind::SoftEnum("Item".into()),
                    _ => CommandParamKind::Type(ARG_STRING),
                };
                CommandParam::new(name.clone(), kind, *optional)
            }).collect::<Vec<_>>();
            defs.push(CommandDef {
                name: c.name.clone(),
                description: if c.description.is_empty() {
                    format!("Plugin command /{}", c.name)
                } else {
                    c.description.clone()
                },
                permission: if self.command_visible_at_level_zero(&c) {
                    0
                } else {
                    1
                },
                aliases: c.aliases.clone(),
                overloads: vec![overload],
            });
        }
        defs
    }

    pub fn find_command(&self, name: &str)
        -> Option<(String, PluginCommand)>
    {
        let name = name.to_lowercase();
        // Namespaced form /pluginid:command always works.
        let (ns, bare) = match name.split_once(':') {
            Some((ns, bare)) => (Some(ns.to_string()), bare.to_string()),
            None => (None, name.clone()),
        };
        self.all_commands().into_iter().find(|(pid, c)| {
            (ns.is_none() || ns.as_deref() == Some(pid.as_str()))
                && (c.name == bare || c.aliases.iter().any(|a| a == &bare))
        })
    }

    pub fn execute_plugin_command(
        &mut self,
        plugin_id: &str,
        command: &str,
        sender: Json,
        args: Vec<String>,
    ) -> Result<String, String> {
        let idx = self.plugin_index(plugin_id)
            .ok_or_else(|| format!("unknown plugin {}", plugin_id))?;
        // Fail closed here, not only in find_command: a
        // disabled plugin's command must not run, and an
        // undeclared name must not dispatch unvalidated
        // (no typed args, no console gate, no permission
        // node). Names/aliases are canonical lowercase at
        // registration, so resolve case-insensitively —
        // "/KIT" used to miss the spec and skip every
        // check below while still reaching the handler.
        if self.plugins[idx].state != PluginState::Enabled {
            return Err(format!(
                "plugin {} is not enabled", plugin_id));
        }
        let wanted = command.trim().trim_start_matches('/')
            .to_lowercase();
        // Typed args: parse/validate against the declared params
        // *before* the handler runs. Invalid input is a usage
        // error to the sender, never garbage into the handler.
        let spec = self.plugins[idx].manifest.commands.iter()
            .find(|c| c.name == wanted
                || c.aliases.iter().any(|a| a == &wanted))
            .cloned()
            .ok_or_else(|| format!(
                "unknown plugin command /{} for plugin {}",
                wanted, plugin_id))?;
        let mut sender = sender;
        let is_console = sender.get("console")
            .and_then(|c| c.as_bool()).unwrap_or(false);
        if sender.get("console").is_none() {
            sender["console"] = json!(false);
        }
        let typed = {
            let cmd = &spec;
            if is_console && !cmd.console {
                return Err(format!(
                    "/{} is player-only (console = false)", cmd.name));
            }
            // Permission is authorised at execution, in
            // this file, against the server-supplied
            // sender record — never assumed checked by
            // the caller. Console is op; a player passes
            // via op, a grant, a children-implying
            // parent, or an `everyone` default, exactly
            // has_permission's table (the same one the
            // AvailableCommands level encodes).
            if let Some(node) = &cmd.permission {
                let name = s(&sender, "name");
                let is_op = is_console || sender.get("op")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if !self.has_permission(&name, node, is_op) {
                    return Err(format!(
                        "You do not have permission to use \
                         /{} (needs {})", cmd.name, node));
                }
            }
            let typed = parse_typed_args(cmd, &args, &sender)?;
            // player/entity params must resolve online when
            // we have a player snapshot to check against.
            if let Some(players) = self.snapshot_players.as_array() {
                if !players.is_empty() {
                    for (name, ty, _) in &cmd.params {
                        if matches!(ty.as_str(),
                                    "player" | "entity" | "target")
                        {
                            if let Some(who) = typed.get(name)
                                .and_then(|v| v.as_str())
                            {
                                let known = who.starts_with('@')
                                    || players.iter().any(|pl| {
                                        s(pl, "name")
                                            .eq_ignore_ascii_case(who)
                                    });
                                if !known {
                                    return Err(format!(
                                        "player {:?} not found \
                                         (online: {})", who,
                                        players.iter()
                                            .map(|pl| s(pl, "name"))
                                            .collect::<Vec<_>>()
                                            .join(", ")));
                                }
                            }
                        }
                    }
                }
            }
            typed
        };
        let deadline = self.plugins[idx].manifest.deadline_ms.max(1000);
        // Native SDK compat: args stay a string array; typed
        // values ride in sender.typed_args (subprocess handlers
        // get params.typed_args). SDK surfacing is a follow-up.
        let mut native_sender = sender.clone();
        native_sender["typed_args"] = typed.clone();
        // Handler receives the canonical spec name, not the
        // alias/case the sender typed (SDKs register by name).
        let result = match &self.plugins[idx].runtime {
            Runtime::Subprocess(_) => self.rpc_request(
                idx, "command.execute",
                json!({"command": spec.name, "sender": sender,
                       "args": args, "typed_args": typed}),
                deadline),
            Runtime::Native(_) => self.native_call_json(
                idx, "command",
                &[&spec.name, &native_sender.to_string(),
                  &Json::Array(args.iter().map(|a| json!(a)).collect())
                      .to_string()], deadline),
            Runtime::None => Err("plugin not running".into()),
        };
        let result = match result {
            Ok(r) => r,
            Err(e) => {
                if e.contains("exceeded deadline") {
                    self.strike(plugin_id, &e);
                }
                return Err(e);
            }
        };
        if let Some(err) = result.get("error").and_then(|e| e.as_str()) {
            return Err(err.to_string());
        }
        Ok(result.get("message").and_then(|m| m.as_str())
            .unwrap_or("").to_string())
    }

    /// Run a plugin command as the server console. server.rs
    /// hook: route console input here when `find_command(head)`
    /// matches (before the vanilla console handler), print the
    /// returned message. Console is op; `console = false`
    /// commands and typed-arg validation still apply.
    pub fn execute_console_command(&mut self, line: &str)
        -> Result<String, String>
    {
        let trimmed = line.trim().trim_start_matches('/');
        let mut parts = split_command_args(trimmed).into_iter();
        let head = parts.next().unwrap_or_default().to_lowercase();
        if head.is_empty() {
            return Err("empty command".into());
        }
        if head == "plugins" || head == "pl" {
            let rest: Vec<String> = parts.collect();
            let rest: Vec<&str> =
                rest.iter().map(String::as_str).collect();
            return Ok(self.plugins_command(&rest));
        }
        let (plugin_id, cmd) = self.find_command(&head)
            .ok_or_else(|| format!("unknown plugin command /{}", head))?;
        let args: Vec<String> = parts.collect();
        self.execute_plugin_command(
            &plugin_id, &cmd.name, console_sender(), args)
    }

    // -- scheduler -----------------------------------------------------------

    /// Called once per server tick from tick_world.
    pub fn tick(&mut self, current_tick: u64) {
        if !self.enabled {
            return;
        }
        self.current_tick = current_tick;
        self.poll();
        // Async completions (real-time delays, delivered on
        // tick). Bounded drain (see PLUGIN_ASYNC_QUEUE): a
        // 1 ms timer refilling the queue during delivery
        // must not keep this loop — and the tick — alive
        // indefinitely; leftovers deliver next tick.
        for _ in 0..MAX_ASYNC_COMPLETIONS_PER_TICK {
            let Ok((plugin_id, task_id, name)) =
                self.async_rx.try_recv() else { break };
            // One-shot async tasks end at delivery (sync
            // parity below): leaving the entry in `tasks`
            // kept it listed/live and counted against the
            // per-plugin caps forever. Read `repeat` before
            // delivery — the handler may cancel itself or
            // schedule new work (new id, never removed here).
            let repeat = self.tasks.iter().any(|t| {
                t.id == task_id && t.plugin_id == plugin_id
                    && matches!(t.async_period_ms, Some(p) if p > 0)
            });
            self.deliver_task(&plugin_id, task_id, &name);
            if !repeat {
                self.tasks.retain(|t| !(t.id == task_id
                    && t.plugin_id == plugin_id));
            }
        }
        let due: Vec<(u64, String, String, Option<u64>)> = self.tasks.iter()
            .filter(|t| t.due_tick <= current_tick
                && !t.cancelled.load(Ordering::SeqCst))
            .map(|t| (t.id, t.plugin_id.clone(), t.name.clone(),
                      t.period_ticks))
            .collect();
        for (task_id, plugin_id, name, period) in due {
            self.deliver_task(&plugin_id, task_id, &name);
            match period {
                Some(period) if period > 0 => {
                    // Reschedule only a still-live owned task:
                    // a handler that cancelled itself (or was
                    // disabled) during delivery must not be
                    // revived by the snapshot taken above.
                    if let Some(t) = self.tasks.iter_mut()
                        .find(|t| t.id == task_id
                            && t.plugin_id == plugin_id
                            && !t.cancelled.load(Ordering::SeqCst))
                    {
                        t.due_tick =
                            scheduler_due_tick(current_tick, period);
                    }
                }
                _ => self.tasks.retain(|t| !(t.id == task_id
                    && t.plugin_id == plugin_id)),
            }
        }
    }

    /// Is this exact task still live? Delivery re-checks
    /// this because both delivery queues are snapshots: an
    /// async completion can sit in `async_rx` after its
    /// owner cancelled it, and a due sync task can be
    /// cancelled by an earlier handler in the same tick.
    /// Without the re-check a cancelled task still ran.
    fn task_is_live(&self, plugin_id: &str, task_id: u64,
                    name: &str) -> bool {
        self.tasks.iter().any(|t| t.id == task_id
            && t.plugin_id == plugin_id && t.name == name
            && !t.cancelled.load(Ordering::SeqCst))
    }

    fn deliver_task(&mut self, plugin_id: &str, task_id: u64, name: &str) {
        if !self.task_is_live(plugin_id, task_id, name) {
            return;
        }
        let Some(idx) = self.plugin_index(plugin_id) else { return };
        if self.plugins[idx].state != PluginState::Enabled {
            return;
        }
        match &self.plugins[idx].runtime {
            Runtime::Subprocess(_) => {
                // Request so host calls inside the task are serviced
                // synchronously; deadline from the manifest.
                let deadline = self.plugins[idx].manifest.deadline_ms;
                if let Err(e) = self.rpc_request(
                    idx, "task.run",
                    json!({"task_id": task_id, "name": name}), deadline)
                {
                    self.strike(plugin_id, &e);
                }
            }
            Runtime::Native(_) => {
                if let Err(e) = self.native_call_task(idx, task_id, name) {
                    self.strike(plugin_id, &e);
                }
            }
            Runtime::None => {}
        }
    }

    fn schedule(
        &mut self,
        plugin_id: &str,
        name: &str,
        delay_ticks: u64,
        period_ticks: Option<u64>,
        async_ms: Option<(u64, Option<u64>)>,
    ) -> u64 {
        let id = self.next_task_id;
        self.next_task_id += 1;
        let cancelled = Arc::new(AtomicBool::new(false));
        if let Some((delay_ms, period_ms)) = async_ms {
            // Async: a sleeper thread waits in real time, then the
            // callback is delivered on the tick thread (safe API
            // access, Folia-style). The plugin's own background work
            // (HTTP/DB) belongs in its process/threads.
            let tx = self.async_tx.clone();
            let flag = cancelled.clone();
            let (pid, tname) = (plugin_id.to_string(), name.to_string());
            std::thread::Builder::new()
                .name(format!("velors-plugin-{}-async", plugin_id))
                .spawn(move || {
                    std::thread::sleep(Duration::from_millis(delay_ms));
                    loop {
                        if flag.load(Ordering::SeqCst) {
                            return;
                        }
                        if tx.send((pid.clone(), id, tname.clone())).is_err() {
                            return;
                        }
                        match period_ms {
                            Some(p) if p > 0 => {
                                std::thread::sleep(Duration::from_millis(p));
                            }
                            _ => return,
                        }
                    }
                })
                .ok();
            self.tasks.push(Task {
                id,
                plugin_id: plugin_id.to_string(),
                name: name.to_string(),
                due_tick: u64::MAX, // async tasks are not tick-driven
                period_ticks: None,
                async_period_ms: period_ms,
                cancelled,
            });
        } else {
            self.tasks.push(Task {
                id,
                plugin_id: plugin_id.to_string(),
                name: name.to_string(),
                due_tick: scheduler_due_tick(
                    self.current_tick, delay_ticks.max(1)),
                period_ticks,
                async_period_ms: None,
                cancelled,
            });
        }
        id
    }

    // -- permissions ---------------------------------------------------------

    fn load_grants(&mut self) {
        let path = self.plugins_dir().join("permissions.json");
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(Json::Object(map)) = serde_json::from_str::<Json>(&text) {
                for (player, nodes) in map {
                    self.grants.insert(
                        player.to_lowercase(),
                        str_list(Some(&nodes)).into_iter().collect());
                }
            }
        }
    }

    fn save_grants(&self) {
        let map: serde_json::Map<String, Json> = self.grants.iter()
            .map(|(p, nodes)| {
                (p.clone(), Json::Array(
                    nodes.iter().map(|n| json!(n)).collect()))
            })
            .collect();
        let _ = std::fs::create_dir_all(self.plugins_dir());
        // Velors no_follow (see save_kv); plugins dir is
        // the trusted root.
        let root = self.plugins_dir();
        let _ = velors_core::no_follow::write_in(
            &root.join("permissions.json"),
            Json::Object(map).to_string().as_bytes(), false, &root);
    }

    pub fn has_permission(&self, player: &str, node: &str, is_op: bool)
        -> bool
    {
        if is_op {
            return true;
        }
        let granted = self.grants.get(&player.to_lowercase());
        // Exact node, bare `*`, or a trailing `.*`
        // wildcard (`demo.*` covers `demo.kit` and
        // `demo.kit.sub`, never bare `demo` or the
        // lookalike `demo2.kit`): grant accepts and
        // persists `demo.*`, so it must authorise here
        // or the grant is a silent no-op. A `*` in any
        // other position matches nothing (fail closed;
        // grant now refuses to store such nodes).
        let has_grant = |n: &str| granted
            .map(|g| g.iter().any(|grant| {
                grant == "*" || grant == n
                    || grant.strip_suffix('*')
                        .map(|prefix| {
                            prefix.len() > 1
                                && prefix.ends_with('.')
                                && n.len() > prefix.len()
                                && n.starts_with(prefix)
                        })
                        .unwrap_or(false)
            }))
            .unwrap_or(false);
        if has_grant(node) {
            return true;
        }
        // Children: a granted/default parent node implies children.
        for (parent, (default, children)) in &self.perm_defaults {
            if children.iter().any(|c| c == node)
                && (has_grant(parent) || default == "everyone")
            {
                return true;
            }
        }
        match self.perm_defaults.get(node) {
            Some((default, _)) => default == "everyone",
            None => false,
        }
    }

    // -- host calls ------------------------------------------------------------


    /// Registered profile lookup for the server's tag-based
    /// restore (`velors:plugin_ai=<plugin>/<name>` on a mob
    /// loaded from disk re-attaches after the plugin registers
    /// the same name again).
    pub fn ai_registry_len(&self) -> usize {
        self.ai_profiles.len()
    }

    pub fn ai_profile(&self, plugin_id: &str, name: &str)
        -> Option<Arc<PluginAiProfile>>
    {
        self.ai_profiles.get(&(
            plugin_id.to_string(), name.to_lowercase())).cloned()
    }

    /// Resolve any `ai` spec a plugin may write into the
    /// canonical queued form `{mode, profile?, tag}`:
    ///
    /// * `"own"` / absent — the mob's own vanilla AI
    /// * `"none"` — no AI (body physics only)
    /// * `"vanilla:zombie"` — donor mob's behaviour template
    /// * `"guard"` / `"profile:guard"` — a profile this plugin
    ///   registered with `ai.register`
    /// * `["wander", "look_at_player"]` — inline goal list
    /// * `{goals: […]}` — inline profile
    /// * `{base: "zombie", add: […], remove: ["wander"],
    ///   speed_mult: 1.2}` — donor/registered base, composed
    ///
    /// Validation is total here: a bad spec refuses the host
    /// call instead of queueing a mob that silently gets
    /// vanilla AI.
    fn resolve_ai_spec(&self, plugin_id: &str, spec: &Json)
        -> Result<Json, String>
    {
        let bad = |m: String| format!("invalid_argument: ai {}", m);
        let profile_json = |p: &PluginAiProfile, tag: String| {
            json!({
                "mode": "plugin",
                "profile": p.to_json(),
                "tag": tag,
            })
        };
        match spec {
            Json::String(raw) => {
                let s = raw.trim().to_lowercase();
                match s.as_str() {
                    "" | "own" | "vanilla" | "default" =>
                        Ok(json!({"mode": "own", "tag": ""})),
                    "none" | "off" | "disabled" =>
                        Ok(json!({"mode": "none",
                                  "tag": "velors:plugin_ai=none"})),
                    _ => {
                        if let Some(donor) = s.strip_prefix("vanilla:")
                            .or_else(|| s.strip_prefix("donor:"))
                        {
                            let p = PluginAiProfile::donor(donor)
                                .ok_or_else(|| bad(format!(
                                    "unknown donor mob {:?}",
                                    donor)))?;
                            return Ok(profile_json(&p, format!(
                                "velors:plugin_ai=vanilla:{}", donor)));
                        }
                        let name = s.strip_prefix("profile:")
                            .unwrap_or(&s);
                        match self.ai_profile(plugin_id, name) {
                            Some(p) => Ok(profile_json(&p, format!(
                                "velors:plugin_ai={}/{}",
                                plugin_id, name))),
                            None => Err(bad(format!(
                                "unknown ai profile {:?} (register \
                                 it with ai.register first, or use \
                                 \"vanilla:<mob>\", \"none\", \
                                 \"own\", or an inline goal list)",
                                raw))),
                        }
                    }
                }
            }
            Json::Array(_) => {
                let p = PluginAiProfile::from_json("inline", spec)
                    .map_err(bad)?;
                Ok(profile_json(&p, String::new()))
            }
            Json::Object(_) => {
                if let Some(base) = spec.get("base")
                    .and_then(|b| b.as_str())
                {
                    let base_l = base.trim().to_lowercase();
                    let donor = base_l.strip_prefix("vanilla:")
                        .or_else(|| base_l.strip_prefix("donor:"))
                        .unwrap_or(&base_l);
                    let mut p = match PluginAiProfile::donor(donor) {
                        Some(p) => p,
                        None => match self.ai_profile(
                            plugin_id,
                            base_l.strip_prefix("profile:")
                                .unwrap_or(&base_l))
                        {
                            Some(p) => (*p).clone(),
                            None => return Err(bad(format!(
                                "unknown ai base {:?}", base))),
                        },
                    };
                    let add: Vec<Json> = spec.get("add")
                        .and_then(|a| a.as_array()).cloned()
                        .unwrap_or_default();
                    let remove: Vec<String> = spec.get("remove")
                        .and_then(|a| a.as_array())
                        .map(|a| a.iter()
                            .filter_map(|v| v.as_str()
                                .map(str::to_string))
                            .collect())
                        .unwrap_or_default();
                    p = p.compose(&add, &remove).map_err(bad)?;
                    if let Some(m) = spec.get("speed_mult")
                        .and_then(|v| v.as_f64())
                    {
                        if !(0.0..=8.0).contains(&m) {
                            return Err(bad(
                                "speed_mult must be 0..8".into()));
                        }
                        p.speed_mult = m;
                    }
                    if let Some(m) = spec.get("damage_mult")
                        .and_then(|v| v.as_f64())
                    {
                        if !(0.0..=8.0).contains(&m) {
                            return Err(bad(
                                "damage_mult must be 0..8".into()));
                        }
                        p.damage_mult = m;
                    }
                    p.name = format!("{}+composed", p.name);
                    return Ok(profile_json(&p, String::new()));
                }
                let name = spec.get("name")
                    .and_then(|n| n.as_str()).unwrap_or("inline");
                let p = PluginAiProfile::from_json(name, spec)
                    .map_err(bad)?;
                Ok(profile_json(&p, String::new()))
            }
            _ => Err(bad(
                "must be a string, goal array, or profile object"
                    .into())),
        }
    }

    fn queue_action(&mut self, plugin_id: &str, call: &str, args: &Json)
        -> Json
    {
        let mut action = args.clone();
        action["action"] = json!(call);
        action["plugin"] = json!(plugin_id);
        // Identity is single-field and trust-free on the
        // wire to server.rs (see canonical_player_ref);
        // broadcast recipients get the same treatment.
        if let Some(player) = action.get("player").cloned() {
            action["player"] = canonical_player_ref(&player);
        }
        if let Some(recipients) = action.get("recipients")
            .and_then(|r| r.as_array()).cloned()
        {
            action["recipients"] = Json::Array(recipients.iter()
                .map(canonical_player_ref).collect());
        }
        self.actions.push(action);
        json!({"ok": true, "queued": true})
    }

    /// Before-gate for an event fired from inside this file
    /// (host-call triggers, plus integrator dispatch via
    /// `fire_next_wave_before`). Returns the final
    /// payload, or `None` when a handler cancelled — the caller
    /// must then not queue the action. No listeners = payload
    /// unchanged (fast path, no payload cost beyond the call
    /// site's). Recursion is capped: a handler re-entering a
    /// gated host call past the cap is refused (cancelled),
    /// never dispatched ungated.
    fn gate_host_event(
        &mut self, event: &str, payload: Json,
    ) -> Option<Json> {
        if !self.has_listeners(event, "before") {
            return Some(payload);
        }
        if self.host_event_depth >= 8 {
            log_line(format!(
                "[plugins] {} host-call event gate recursion \
                 cap hit; refusing nested gated host call", event));
            return None;
        }
        self.host_event_depth += 1;
        let ev = self.fire_before(event, payload);
        self.host_event_depth -= 1;
        if event_outcome(event, &ev).cancelled {
            None
        } else {
            Some(ev)
        }
    }

    /// Queue `call` and fire the after phase. After means
    /// "queued for server.rs to apply", not "applied" — the
    /// payload says so (`queued: true`) and each catalog
    /// row's wiring text repeats it. For snapshot-after
    /// events (exp_change/food_change) the after passes
    /// the duplicate-after guard as the "server" source,
    /// so the snapshot echo of the applied action does
    /// not deliver a second after for one action.
    fn queue_and_fire_after(
        &mut self, plugin_id: &str, call: &str, args: &Json,
        event: &str, payload: Json,
    ) -> Json {
        self.queue_and_fire_afters(
            plugin_id, call, args, vec![(event, payload)])
    }

    /// [`Self::queue_and_fire_after`] for one queued action
    /// that honestly fires several after events (set_time:
    /// time_skip + time_change; set_weather on a thunder
    /// edge: weather_change + thunder_change). The action
    /// is queued exactly once; each after carries
    /// `queued: true` and the same recursion cap applies.
    fn queue_and_fire_afters(
        &mut self, plugin_id: &str, call: &str, args: &Json,
        events: Vec<(&str, Json)>,
    ) -> Json {
        let out = self.queue_action(plugin_id, call, args);
        for (event, mut payload) in events {
            if self.has_listeners(event, "after")
                && self.host_event_depth < 8
                && self.guard_after(event, &payload, "server")
            {
                payload["queued"] = json!(true);
                self.host_event_depth += 1;
                self.fire_after(event, payload);
                self.host_event_depth -= 1;
            }
        }
        out
    }

    fn cancelled_json() -> Json {
        json!({"ok": true, "queued": false, "cancelled": true})
    }

    /// Is `id` a snapshot-known player? server.rs refuses
    /// entity.teleport/add_effect/remove_effect on players
    /// (logs "use the player.* action"), so gating those
    /// would claim an event for an action that never applies.
    fn snapshot_is_player(&self, id: i64) -> bool {
        self.snapshot_players.as_array().map(|list| {
            list.iter().any(|pl| {
                pl.get("id").and_then(|i| i.as_i64()) == Some(id)
            })
        }).unwrap_or(false)
    }

    /// Validated-queued writes, with NEXT_WAVE gates for the
    /// calls whose event trigger lives here: player.velocity,
    /// entity.potion_effect, entity.teleport, world.save,
    /// server.shutdown, entity.motion (entity.set_velocity),
    /// entity.item_spawn (world.drop_item), entity.lightning
    /// (world.strike_lightning), player.food_change
    /// (player.set_saturation), world.explosion before
    /// (world.create_explosion; its after is server.rs
    /// explode(), so no queued after fires here).
    /// Everything else queues as before.
    fn queue_validated_action(
        &mut self, plugin_id: &str, call: &str, args: &Json,
    ) -> Json {
        let entity_id = args.get("id")
            .or_else(|| args.get("entity"))
            .and_then(|v| v.as_i64()
                .or_else(|| v.get("id").and_then(|i| i.as_i64())));
        match call {
            "player.set_velocity" => {
                let v = args.get("velocity").cloned()
                    .unwrap_or_else(|| json!({}));
                let vel = (
                    v.get("x").and_then(|n| n.as_f64()).unwrap_or(0.0),
                    v.get("y").and_then(|n| n.as_f64()).unwrap_or(0.0),
                    v.get("z").and_then(|n| n.as_f64()).unwrap_or(0.0));
                let player = self.player_record(args)
                    .unwrap_or_else(|| args.get("player")
                        .map(canonical_player_ref)
                        .unwrap_or_else(|| json!(null)));
                let payload = player_event_payload(player, json!({
                    "velocity": pos_json(vel.0, vel.1, vel.2),
                    "cause": "plugin", "source": plugin_id}));
                let Some(ev) = self.gate_host_event(
                    "player.velocity", payload) else {
                    return Self::cancelled_json();
                };
                let (x, y, z) = event_outcome("player.velocity", &ev)
                    .velocity_or("velocity", vel);
                let mut a = args.clone();
                a["velocity"] = pos_json(x, y, z);
                let mut payload = ev;
                payload["velocity"] = pos_json(x, y, z);
                self.queue_and_fire_after(plugin_id, call, &a,
                    "player.velocity", payload)
            }
            "player.add_effect" | "player.remove_effect"
            | "player.clear_effects" | "entity.add_effect"
            | "entity.remove_effect" => {
                // entity.* on a known player never applies in
                // server.rs: queue as before, fire nothing.
                if call.starts_with("entity.")
                    && entity_id.map(|id| self.snapshot_is_player(id))
                        .unwrap_or(false)
                {
                    return self.queue_action(plugin_id, call, args);
                }
                let action = if call.contains("add_effect") {
                    "add"
                } else if call.contains("remove_effect") {
                    "remove"
                } else {
                    "clear"
                };
                let entity = if call.starts_with("player.") {
                    self.player_record(args)
                        .unwrap_or_else(|| args.get("player")
                            .map(canonical_player_ref)
                            .unwrap_or_else(|| json!(null)))
                } else {
                    entity_id.and_then(|id| self.entity_record(id))
                        .unwrap_or_else(|| json!({"id": entity_id}))
                };
                let effect = s(args, "effect");
                let duration = args.get("duration")
                    .and_then(|d| d.as_i64())
                    .unwrap_or(if action == "add" { 600 } else { 0 });
                let amplifier = args.get("amplifier")
                    .and_then(|d| d.as_i64()).unwrap_or(0);
                let payload = entity_event_payload(entity, json!({
                    "effect": if action == "clear" {
                        json!(null)
                    } else {
                        json!(effect)
                    },
                    "duration": duration, "amplifier": amplifier,
                    "cause": "plugin", "action": action,
                    "source": plugin_id}));
                let Some(ev) = self.gate_host_event(
                    "entity.potion_effect", payload) else {
                    return Self::cancelled_json();
                };
                let out = event_outcome("entity.potion_effect", &ev);
                let mut a = args.clone();
                let mut payload = ev;
                if action != "clear" {
                    let eff = out.str_or("effect", &effect).to_string();
                    a["effect"] = json!(eff);
                    payload["effect"] = json!(eff);
                }
                if action == "add" {
                    let dur = out.i64_or(
                        "duration", duration, 0, 1_000_000);
                    let amp = out.i64_or(
                        "amplifier", amplifier, 0, 255);
                    a["duration"] = json!(dur);
                    a["amplifier"] = json!(amp);
                    payload["duration"] = json!(dur);
                    payload["amplifier"] = json!(amp);
                }
                self.queue_and_fire_after(plugin_id, call, &a,
                    "entity.potion_effect", payload)
            }
            "entity.teleport" => {
                if entity_id.map(|id| self.snapshot_is_player(id))
                    .unwrap_or(false)
                {
                    return self.queue_action(plugin_id, call, args);
                }
                let entity = entity_id
                    .and_then(|id| self.entity_record(id))
                    .unwrap_or_else(|| json!({"id": entity_id}));
                let from = entity.get("position").cloned()
                    .unwrap_or_else(|| json!(null));
                let pos = args.get("position").cloned()
                    .unwrap_or_else(|| args.clone());
                let to = (
                    pos.get("x").and_then(|n| n.as_f64())
                        .unwrap_or(0.0),
                    pos.get("y").and_then(|n| n.as_f64())
                        .unwrap_or(0.0),
                    pos.get("z").and_then(|n| n.as_f64())
                        .unwrap_or(0.0));
                let payload = entity_event_payload(entity, json!({
                    "from_position": from,
                    "to_position": pos_json(to.0, to.1, to.2),
                    "cause": "plugin", "source": plugin_id}));
                let Some(ev) = self.gate_host_event(
                    "entity.teleport", payload) else {
                    return Self::cancelled_json();
                };
                let (x, y, z) = event_outcome("entity.teleport", &ev)
                    .pos_or("to_position", to);
                let mut a = args.clone();
                a["position"] = pos_json(x, y, z);
                let mut payload = ev;
                payload["to_position"] = pos_json(x, y, z);
                self.queue_and_fire_after(plugin_id, call, &a,
                    "entity.teleport", payload)
            }
            "server.save" => {
                let payload = world_event_payload(0, json!({
                    "world": "world", "cause": "plugin",
                    "source": plugin_id}));
                let Some(ev) = self.gate_host_event(
                    "world.save", payload) else {
                    return Self::cancelled_json();
                };
                self.queue_and_fire_after(plugin_id, call, args,
                    "world.save", ev)
            }
            "server.shutdown" => {
                // Not cancellable (catalog contract): gate only
                // collects the reason rewrite.
                let reason = s(args, "reason");
                let payload = server_event_payload(json!({
                    "reason": reason, "source": plugin_id}));
                let Some(ev) = self.gate_host_event(
                    "server.shutdown", payload) else {
                    return Self::cancelled_json();
                };
                let reason = event_outcome("server.shutdown", &ev)
                    .str_or("reason", &reason).to_string();
                let mut a = args.clone();
                a["reason"] = json!(reason);
                let mut payload = ev;
                payload["reason"] = json!(reason);
                self.queue_and_fire_after(plugin_id, call, &a,
                    "server.shutdown", payload)
            }
            // Host-call gates added 2026-12-16: the trigger
            // lives here, server.rs only applies the queued
            // action (natural paths stay NOT fired, named in
            // each catalog wiring text).
            "entity.set_velocity" => {
                // server.rs applies velocity to mobs only; a
                // known-player id never applies, so queue as
                // before and fire nothing (entity.teleport
                // pattern above).
                if entity_id.map(|id| self.snapshot_is_player(id))
                    .unwrap_or(false)
                {
                    return self.queue_action(plugin_id, call, args);
                }
                let v = args.get("velocity").cloned()
                    .unwrap_or_else(|| json!({}));
                let vel = (
                    v.get("x").and_then(|n| n.as_f64()).unwrap_or(0.0),
                    v.get("y").and_then(|n| n.as_f64()).unwrap_or(0.0),
                    v.get("z").and_then(|n| n.as_f64()).unwrap_or(0.0));
                let entity = entity_id
                    .and_then(|id| self.entity_record(id))
                    .unwrap_or_else(|| json!({"id": entity_id}));
                let payload = entity_event_payload(entity, json!({
                    "velocity": pos_json(vel.0, vel.1, vel.2),
                    "cause": "plugin", "source": plugin_id}));
                let Some(ev) = self.gate_host_event(
                    "entity.motion", payload) else {
                    return Self::cancelled_json();
                };
                let (x, y, z) = event_outcome("entity.motion", &ev)
                    .velocity_or("velocity", vel);
                let mut a = args.clone();
                a["velocity"] = pos_json(x, y, z);
                let mut payload = ev;
                payload["velocity"] = pos_json(x, y, z);
                self.queue_and_fire_after(plugin_id, call, &a,
                    "entity.motion", payload)
            }
            "world.drop_item" => {
                let item = s(args, "item");
                let count = args.get("count")
                    .and_then(|c| c.as_i64()).unwrap_or(1);
                let pos = args.get("position").cloned()
                    .unwrap_or_else(|| args.clone());
                let at = (
                    pos.get("x").and_then(|n| n.as_f64())
                        .unwrap_or(0.0),
                    pos.get("y").and_then(|n| n.as_f64())
                        .unwrap_or(0.0),
                    pos.get("z").and_then(|n| n.as_f64())
                        .unwrap_or(0.0));
                let dimension = args.get("dimension")
                    .and_then(|d| d.as_i64()).unwrap_or(0);
                // entity is null: the item entity does not
                // exist until server.rs applies the queue.
                let payload = merge_payload(json!({
                    "entity": null, "item": item, "count": count,
                    "position": pos_json(at.0, at.1, at.2),
                    "dimension": dimension,
                    "cause": "plugin", "source": plugin_id,
                }), json!({}));
                let Some(ev) = self.gate_host_event(
                    "entity.item_spawn", payload) else {
                    return Self::cancelled_json();
                };
                let out = event_outcome("entity.item_spawn", &ev);
                let item = out.str_or("item", &item).to_string();
                let count = out.i64_or("count", count, 1, 64);
                let mut a = args.clone();
                a["item"] = json!(item);
                a["count"] = json!(count);
                let mut payload = ev;
                payload["item"] = json!(item);
                payload["count"] = json!(count);
                self.queue_and_fire_after(plugin_id, call, &a,
                    "entity.item_spawn", payload)
            }
            "world.strike_lightning" => {
                let pos = args.get("position").cloned()
                    .unwrap_or_else(|| args.clone());
                let at = (
                    pos.get("x").and_then(|n| n.as_f64())
                        .unwrap_or(0.0),
                    pos.get("y").and_then(|n| n.as_f64())
                        .unwrap_or(0.0),
                    pos.get("z").and_then(|n| n.as_f64())
                        .unwrap_or(0.0));
                let dimension = args.get("dimension")
                    .and_then(|d| d.as_i64()).unwrap_or(0);
                let payload = merge_payload(json!({
                    "position": pos_json(at.0, at.1, at.2),
                    "dimension": dimension,
                    "cause": "plugin", "source": plugin_id,
                }), json!({}));
                let Some(ev) = self.gate_host_event(
                    "entity.lightning", payload) else {
                    return Self::cancelled_json();
                };
                let (x, y, z) = event_outcome(
                    "entity.lightning", &ev)
                    .pos_or("position", at);
                let mut a = args.clone();
                a["position"] = pos_json(x, y, z);
                let mut payload = ev;
                payload["position"] = pos_json(x, y, z);
                self.queue_and_fire_after(plugin_id, call, &a,
                    "entity.lightning", payload)
            }
            "player.set_saturation" => {
                let saturation = args.get("saturation")
                    .or_else(|| args.get("value"))
                    .and_then(|v| v.as_f64()).unwrap_or(0.0);
                let player = self.player_record(args)
                    .unwrap_or_else(|| args.get("player")
                        .map(canonical_player_ref)
                        .unwrap_or_else(|| json!(null)));
                // food mirrors the snapshot record when fed
                // (null = unknown, never invented); only the
                // saturation rewrite is applied to the queue.
                let food = ["food", "hunger"].iter()
                    .find_map(|k| player.get(k).cloned())
                    .unwrap_or_else(|| json!(null));
                let payload = player_event_payload(player, json!({
                    "food": food, "saturation": saturation,
                    "cause": "plugin", "source": plugin_id}));
                let Some(ev) = self.gate_host_event(
                    "player.food_change", payload) else {
                    return Self::cancelled_json();
                };
                let saturation = event_outcome(
                    "player.food_change", &ev)
                    .f64_or("saturation", saturation, 0.0, 20.0);
                let mut a = args.clone();
                a["saturation"] = json!(saturation);
                let mut payload = ev;
                payload["saturation"] = json!(saturation);
                self.queue_and_fire_after(plugin_id, call, &a,
                    "player.food_change", payload)
            }
            "world.create_explosion" => {
                let radius = args.get("radius")
                    .and_then(|r| r.as_f64()).unwrap_or(4.0);
                let pos = args.get("position").cloned()
                    .unwrap_or_else(|| args.clone());
                let at = (
                    pos.get("x").and_then(|n| n.as_f64())
                        .unwrap_or(0.0),
                    pos.get("y").and_then(|n| n.as_f64())
                        .unwrap_or(0.0),
                    pos.get("z").and_then(|n| n.as_f64())
                        .unwrap_or(0.0));
                let dimension = args.get("dimension")
                    .and_then(|d| d.as_i64()).unwrap_or(0);
                // blocks is null: the affected set is only
                // known at detonation in server.rs, so the
                // catalog blocks rewrite is NOT honoured
                // here (named in the wiring text); radius
                // rewrite + cancel are.
                let payload = world_event_payload(
                    dimension as i32, json!({
                    "position": pos_json(at.0, at.1, at.2),
                    "blocks": null, "radius": radius,
                    "cause": "plugin", "source": plugin_id}));
                let Some(ev) = self.gate_host_event(
                    "world.explosion", payload) else {
                    return Self::cancelled_json();
                };
                let radius = event_outcome(
                    "world.explosion", &ev)
                    .f64_or("radius", radius, 0.0, 64.0);
                let mut a = args.clone();
                a["radius"] = json!(radius);
                // No after here: server.rs explode() fires
                // world.explosion after for every cause,
                // including this queued action once applied.
                self.queue_action(plugin_id, call, &a)
            }
            _ => self.queue_action(plugin_id, call, args),
        }
    }

    /// Player record from callback (live) or snapshot (data).
    /// `player` arg may be a name, an id, or a player record.
    /// Identity is strict, mirroring `player.has_permission`:
    /// name and id, when both present, must agree on ONE
    /// authoritative record — the old name-OR-id match let
    /// `{"name":"Ghost","id":<online>}` resolve to the
    /// online player here while server.rs resolves the
    /// name, misses, and (for command.dispatch) falls
    /// through to console. A present-but-wrong-type/empty
    /// name or id never falls back to the other field, and
    /// a callback record that disagrees with either field
    /// lends nothing. Forged record fields (`op`, …) are
    /// ignored: only name/id are read.
    fn player_record(&self, args: &Json) -> Option<Json> {
        let who = args.get("player").cloned()
            .unwrap_or_else(|| json!(s(args, "name")));
        let valid_name = |n: &str| {
            !n.trim().is_empty() && n.len() <= 64
                && !n.chars().any(|c| c.is_control())
        };
        let (name, id): (Option<String>, Option<i64>) =
            match &who {
                Json::String(n) if valid_name(n) =>
                    (Some(n.clone()), None),
                Json::Number(_) => (None, Some(who.as_i64()?)),
                Json::Object(obj) => {
                    let name = match obj.get("name") {
                        None => None,
                        Some(Json::String(n)) if valid_name(n) =>
                            Some(n.clone()),
                        Some(_) => return None,
                    };
                    let id = match obj.get("id") {
                        None => None,
                        Some(i) => Some(i.as_i64()?),
                    };
                    if name.is_none() && id.is_none() {
                        return None;
                    }
                    (name, id)
                }
                _ => return None,
            };
        if let Some(name) = &name {
            if let Some(cb) = &self.host_callbacks.get_player {
                if let Some(rec) = cb(name) {
                    let agrees = s(&rec, "name")
                        .eq_ignore_ascii_case(name)
                        && id.map(|i| rec.get("id")
                            .and_then(|v| v.as_i64()) == Some(i))
                            .unwrap_or(true);
                    if agrees {
                        return Some(rec);
                    }
                }
            }
        }
        self.snapshot_players.as_array()?.iter().find(|pl| {
            name.as_ref().map(|n| s(pl, "name")
                .eq_ignore_ascii_case(n)).unwrap_or(true)
                && id.map(|i| pl.get("id")
                    .and_then(|v| v.as_i64()) == Some(i))
                    .unwrap_or(true)
        }).cloned()
    }

    fn entity_record(&self, id: i64) -> Option<Json> {
        if let Some(cb) = &self.host_callbacks.get_entity {
            if let Some(rec) = cb(id) {
                return Some(rec);
            }
        }
        // Players are entities too.
        if let Some(pl) = self.snapshot_players.as_array()
            .and_then(|list| list.iter().find(|pl| {
                pl.get("id").and_then(|i| i.as_i64()) == Some(id)
            }).cloned())
        {
            return Some(pl);
        }
        self.snapshot_world.get("entities")?.as_array()?.iter()
            .find(|e| e.get("id").and_then(|i| i.as_i64()) == Some(id))
            .cloned()
    }

    /// Merged world info: callback > world snapshot > server
    /// snapshot (which already carries time/weather/tick).
    fn world_info(&self) -> Json {
        let mut info = json!({});
        for src in [&self.snapshot_server, &self.snapshot_world] {
            for key in ["time_of_day", "weather", "tick", "spawn_position"] {
                if let Some(v) = src.get(key) {
                    info[key] = v.clone();
                }
            }
        }
        if let Some(cb) = &self.host_callbacks.world_info {
            let live = cb();
            if let Some(obj) = live.as_object() {
                for (k, v) in obj {
                    info[k] = v.clone();
                }
            }
        }
        info
    }

    /// Bounded text arg for the stateful host calls below.
    /// Present-but-wrong-type, oversized, blank (when
    /// required) or control-character text is refused with
    /// `invalid_argument:` instead of falling through `s()`
    /// to an empty-string default that then mutated state
    /// (empty kv key, empty permission node, log-line
    /// forging through an embedded newline in a name).

    /// Resolve `rel` inside the plugin's own data folder.
    /// Absolute paths, `..`, and empty components are refused,
    /// so a plugin can never escape its data dir (issue #18
    /// file loading, sandboxed).
    fn plugin_data_path(&self, plugin_id: &str, rel: &str)
        -> Result<std::path::PathBuf, String>
    {
        let idx = self.plugin_index(plugin_id)
            .ok_or("unknown plugin")?;
        let base = self.plugins[idx].dir.join("data");
        let mut out = base.clone();
        for part in rel.split('/') {
            if part.is_empty() || part == "." || part == ".."
                || part.contains('\\') || part.contains('\0')
            {
                return Err(format!(
                    "invalid_argument: bad plugin data path {:?}",
                    rel));
            }
            out.push(part);
        }
        if !out.starts_with(&base) {
            return Err("permission_denied: path escapes                         plugin data dir".into());
        }
        Ok(out)
    }

    fn host_text(call: &str, args: &Json, key: &str,
                 max: usize, required: bool)
        -> Result<String, String>
    {
        match args.get(key) {
            None if required => Err(format!(
                "invalid_argument: {} needs {} string",
                call, key)),
            None => Ok(String::new()),
            Some(v) => match v.as_str() {
                Some(t) if t.len() <= max
                    && (!required || !t.trim().is_empty())
                    && !t.chars().any(|c| c.is_control()) =>
                    Ok(t.to_string()),
                _ => Err(format!(
                    "invalid_argument: {} {} must be a \
                     string of at most {} bytes{} with no \
                     control characters", call, key, max,
                    if required { ", non-empty" } else { "" })),
            },
        }
    }

    /// Optional unsigned-integer arg: absent is `None`, but
    /// a present negative/float/string value is refused
    /// instead of silently defaulting (a string
    /// `delay_ticks` used to schedule 1 tick out, a string
    /// `period_ticks` turned a timer into a one-shot).
    /// Magnitude is NOT capped: huge delays saturate in
    /// `scheduler_due_tick`/`scheduler_ticks_to_ms`.
    fn host_u64(call: &str, args: &Json, key: &str)
        -> Result<Option<u64>, String>
    {
        match args.get(key) {
            None => Ok(None),
            Some(v) => v.as_u64().map(Some).ok_or_else(|| {
                format!("invalid_argument: {} {} must be an \
                         unsigned integer", call, key)
            }),
        }
    }

    /// Serialised size of a plugin-supplied JSON value, for
    /// the kv / service-payload / custom-event caps below.
    fn host_json_size(v: &Json) -> usize {
        v.to_string().len()
    }

    /// Strict entity ref for the read calls: `id` and/or
    /// `entity`, each a bare runtime id or a record
    /// carrying one. A present-but-wrong-type field never
    /// falls back to the other field, and two refs that
    /// disagree refuse instead of one silently winning —
    /// the caller asked about one entity and must not be
    /// answered about another. Forged record fields are
    /// ignored; only `id` is read.
    fn entity_ref_id(call: &str, args: &Json)
        -> Result<Option<i64>, String>
    {
        let one = |key: &str| -> Result<Option<i64>, String> {
            match args.get(key) {
                None => Ok(None),
                Some(v) => v.as_i64()
                    .or_else(|| v.get("id")
                        .and_then(|i| i.as_i64()))
                    .map(Some)
                    .ok_or_else(|| format!(
                        "invalid_argument: {} {} must be a \
                         runtime id or a record carrying one",
                        call, key)),
            }
        };
        match (one("id")?, one("entity")?) {
            (Some(a), Some(b)) if a != b => Err(format!(
                "invalid_argument: {} id and entity \
                 disagree ({} vs {})", call, a, b)),
            (a, b) => Ok(a.or(b)),
        }
    }

    /// Strict optional dimension for the read calls:
    /// absent is the overworld idiom, but a present
    /// string/float/out-of-range dimension refuses
    /// instead of silently answering from dimension 0
    /// (or, for `entity.list`, dropping the filter).
    fn read_dimension(call: &str, args: &Json)
        -> Result<Option<i64>, String>
    {
        match args.get("dimension") {
            None => Ok(None),
            Some(v) => match v.as_i64() {
                Some(d) if (0..=2).contains(&d) => Ok(Some(d)),
                _ => Err(format!(
                    "invalid_argument: {} dimension must \
                     be an integer 0..2", call)),
            },
        }
    }

    /// Validate the legacy queued writes that predate the
    /// validated-write set below (`player.give` and friends).
    /// They used to queue raw args and report `queued: true`
    /// for calls server.rs would silently drop or truncate
    /// (`count`/`gamemode`/block coords are cast `as i32`
    /// there, a missing teleport position lands at 0,0,0, a
    /// missing block id defaults to air). Refuse here with
    /// `invalid_argument:` instead; shapes mirror the SDKs
    /// and `addr_by_plugin_ref` (name, runtime id, or a
    /// record carrying either). This queues nothing and
    /// fires no event — wired counts do not move.
    fn validate_legacy_write(call: &str, args: &Json)
        -> Result<(), String>
    {
        let bad = |what: &str| -> String {
            format!("invalid_argument: {} {}", call, what)
        };
        let player_ok = match args.get("player") {
            Some(Json::String(n)) => {
                !n.trim().is_empty() && n.len() <= 64
            }
            Some(v) if v.as_i64().is_some() => true,
            Some(v) => v.get("name").and_then(|n| n.as_str())
                .map(|n| !n.trim().is_empty() && n.len() <= 64)
                .unwrap_or(false)
                || v.get("id").and_then(|i| i.as_i64()).is_some(),
            None => false,
        };
        if call.starts_with("player.") && !player_ok {
            return Err(bad(
                "needs player (name, runtime id, or record)"));
        }
        // Present-but-wrong-type text must not fall through
        // to server.rs defaults (empty message / air / …).
        let text = |key: &str, max: usize, required: bool|
            -> Result<(), String>
        {
            match args.get(key) {
                None if required => Err(bad(&format!(
                    "needs {} string", key))),
                None => Ok(()),
                Some(v) => match v.as_str() {
                    Some(t) if t.len() <= max
                        && (!required || !t.is_empty()) => Ok(()),
                    _ => Err(bad(&format!(
                        "{} must be a string of at most {} \
                         bytes{}", key, max,
                        if required { ", non-empty" } else { "" }))),
                },
            }
        };
        match call {
            "player.give" => {
                text("item", 128, true)?;
                if let Some(c) = args.get("count") {
                    // 64 x 36 inventory slots; more only
                    // becomes a dropped-stack flood.
                    match c.as_i64() {
                        Some(n) if (1..=2304).contains(&n) => {}
                        _ => return Err(bad(
                            "count must be an integer 1..2304")),
                    }
                }
            }
            "player.send_message" => text("message", 2000, true)?,
            "player.send_title" => {
                text("title", 512, false)?;
                text("subtitle", 512, false)?;
                if s(args, "title").is_empty()
                    && s(args, "subtitle").is_empty()
                {
                    return Err(bad(
                        "needs a non-empty title or subtitle"));
                }
            }
            "player.kick" => text("reason", 512, false)?,
            "player.teleport" => {
                let pos = args.get("position")
                    .ok_or_else(|| bad("needs position {x,y,z}"))?;
                for (axis, lo, hi) in [
                    ("x", -30_000_000.0, 30_000_000.0),
                    ("y", -512.0, 8192.0),
                    ("z", -30_000_000.0, 30_000_000.0),
                ] {
                    match pos.get(axis).and_then(|v| v.as_f64()) {
                        Some(n) if n.is_finite()
                            && (lo..=hi).contains(&n) => {}
                        _ => return Err(bad(&format!(
                            "position.{} must be a finite \
                             number {}..{}", axis, lo, hi))),
                    }
                }
            }
            "player.set_gamemode" => {
                // Missing/wrong-type used to default to
                // survival (0) in server.rs.
                match args.get("gamemode").and_then(|g| g.as_i64()) {
                    Some(0..=3) => {}
                    _ => return Err(bad(
                        "gamemode must be an integer 0..3 \
                         (survival|creative|adventure|\
                         spectator)")),
                }
            }
            "world.set_block" => {
                text("block", 128, true)?;
                let pos = args.get("position")
                    .ok_or_else(|| bad("needs position {x,y,z}"))?;
                for (axis, lo, hi) in [
                    ("x", -30_000_000_i64, 30_000_000_i64),
                    ("y", -64, 319),
                    ("z", -30_000_000, 30_000_000),
                ] {
                    match pos.get(axis).and_then(|v| v.as_i64()) {
                        Some(n) if (lo..=hi).contains(&n) => {}
                        _ => return Err(bad(&format!(
                            "position.{} must be an integer \
                             {}..{}", axis, lo, hi))),
                    }
                }
                if let Some(d) = args.get("dimension") {
                    match d.as_i64() {
                        Some(0..=2) => {}
                        _ => return Err(bad(
                            "dimension must be an integer 0..2")),
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Validate the 072 validated queued writes beyond the
    /// per-call checks in `handle_host_call` (which stay):
    /// present-but-wrong-type or unbounded fields used to
    /// queue actions server.rs silently dropped, truncated
    /// (`count as i32` in the set_item/remove_item
    /// appliers) or landed at a default (entity.teleport
    /// with no position queued a teleport to 0,0,0 through
    /// `queue_validated_action`; a string effect duration
    /// became the 600 default there; `"id": "x"` queued an
    /// entity action with no resolvable id; unbounded
    /// actionbar/motd/name/team/sound text and arbitrary
    /// junk fields rode the queued action). Refuse with
    /// `invalid_argument:` instead. Documented defaults
    /// and idioms are preserved: absent position on
    /// drop_item/strike_lightning/play_sound/
    /// spawn_particle (applier/gate default), empty
    /// set_item item or count<=0 clears the slot, empty
    /// set_name clears the name, drop_item count still
    /// clamps to 64 at the item_spawn gate, set_op
    /// defaults to true. Queues nothing, fires nothing.
    fn validate_validated_write(call: &str, args: &Json)
        -> Result<(), String>
    {
        let bad = |what: &str| -> String {
            format!("invalid_argument: {} {}", call, what)
        };
        if !args.is_object() {
            return Err(bad("needs an args object"));
        }
        // The whole args object is cloned into the queued
        // action (and again by server.rs); cap it like the
        // kv/service/custom-event payloads.
        if Self::host_json_size(args) > 65_536 {
            return Err(bad(
                "args serialise to over 65536 bytes"));
        }
        // Real refs, mirroring validate_legacy_write /
        // addr_by_plugin_ref shapes: presence alone used
        // to queue `{"player": null}` / `{"id": "x"}`.
        if call.starts_with("player.")
            || call.starts_with("inventory.")
        {
            let ok = match args.get("player") {
                Some(Json::String(n)) => {
                    !n.trim().is_empty() && n.len() <= 64
                }
                Some(v) if v.as_i64().is_some() => true,
                Some(v) => v.get("name")
                    .and_then(|n| n.as_str())
                    .map(|n| {
                        !n.trim().is_empty() && n.len() <= 64
                    })
                    .unwrap_or(false)
                    || v.get("id")
                        .and_then(|i| i.as_i64()).is_some(),
                None => false,
            };
            if !ok {
                return Err(bad(
                    "needs player (name, runtime id, or \
                     record)"));
            }
        }
        if call.starts_with("entity.") {
            let ok = args.get("id")
                .or_else(|| args.get("entity"))
                .map(|v| {
                    v.as_i64().is_some()
                        || v.get("id")
                            .and_then(|i| i.as_i64()).is_some()
                })
                .unwrap_or(false);
            if !ok {
                return Err(bad(
                    "needs entity id (runtime id or record)"));
            }
        }
        // Present-but-wrong-type text must not fall
        // through to server.rs empty-string defaults.
        // No control-char ban here (unlike host_text):
        // motd/message text may legitimately carry
        // newlines and section-sign codes.
        let text = |key: &str, max: usize, required: bool|
            -> Result<(), String>
        {
            match args.get(key) {
                None if required => Err(bad(&format!(
                    "needs {} string", key))),
                None => Ok(()),
                Some(v) => match v.as_str() {
                    Some(t) if t.len() <= max
                        && (!required || !t.is_empty()) =>
                        Ok(()),
                    _ => Err(bad(&format!(
                        "{} must be a string of at most {} \
                         bytes{}", key, max,
                        if required { ", non-empty" }
                        else { "" }))),
                },
            }
        };
        let int = |key: &str, lo: i64, hi: i64|
            -> Result<(), String>
        {
            match args.get(key) {
                None => Ok(()),
                Some(v) => match v.as_i64() {
                    Some(n) if (lo..=hi).contains(&n) => Ok(()),
                    _ => Err(bad(&format!(
                        "{} must be an integer {}..{}",
                        key, lo, hi))),
                },
            }
        };
        let num = |key: &str, lo: f64, hi: f64|
            -> Result<(), String>
        {
            match args.get(key) {
                None => Ok(()),
                Some(v) => match v.as_f64() {
                    Some(n) if n.is_finite()
                        && (lo..=hi).contains(&n) => Ok(()),
                    _ => Err(bad(&format!(
                        "{} must be a finite number {}..{}",
                        key, lo, hi))),
                },
            }
        };
        let position = |required: bool| -> Result<(), String> {
            let pos = match args.get("position") {
                None if required => {
                    return Err(bad("needs position {x,y,z}"));
                }
                None => return Ok(()),
                Some(p) => p,
            };
            for (axis, lo, hi) in [
                ("x", -30_000_000.0, 30_000_000.0),
                ("y", -512.0, 8192.0),
                ("z", -30_000_000.0, 30_000_000.0),
            ] {
                match pos.get(axis).and_then(|v| v.as_f64()) {
                    Some(n) if n.is_finite()
                        && (lo..=hi).contains(&n) => {}
                    _ => return Err(bad(&format!(
                        "position.{} must be a finite \
                         number {}..{}", axis, lo, hi))),
                }
            }
            Ok(())
        };
        // Dimension is optional everywhere here (default
        // 0), but a present wrong-type/out-of-range value
        // used to default or cast `as i32` downstream.
        int("dimension", 0, 2)?;
        match call {
            "player.send_actionbar" => {
                text("message", 2000, true)?;
            }
            "player.add_effect" | "entity.add_effect" => {
                text("effect", 128, true)?;
                int("duration", 0, 1_000_000)?;
                int("amplifier", 0, 255)?;
            }
            "player.remove_effect" | "entity.remove_effect" => {
                text("effect", 128, true)?;
            }
            "player.set_op" => {
                for key in ["op", "value"] {
                    if let Some(v) = args.get(key) {
                        if !v.is_boolean() {
                            return Err(bad(&format!(
                                "{} must be a boolean", key)));
                        }
                    }
                }
            }
            "player.close_form" => {
                if let Some(v) = args.get("form_id") {
                    if v.as_u64().is_none() {
                        return Err(bad(
                            "form_id must be an unsigned \
                             integer"));
                    }
                }
            }
            "inventory.set_item" => {
                // Empty/absent item or count<=0 clears
                // the slot (server.rs applier idiom);
                // count>64 is not a vanilla stack and
                // truncated `as i32` there.
                text("item", 128, false)?;
                int("count", -64, 64)?;
            }
            "inventory.remove_item" => {
                text("item", 128, true)?;
                int("count", 1, 2304)?;
            }
            "entity.teleport" => position(true)?,
            "entity.set_name" => {
                // Empty/absent name clears the custom
                // name (server.rs applier idiom).
                text("name", 256, false)?;
            }
            "world.drop_item" => {
                text("item", 128, true)?;
                // Positive counts still clamp to 64 at
                // the item_spawn gate; wrong-type/zero
                // used to default/clamp to a real drop.
                int("count", 1, 1_000_000)?;
                position(false)?;
            }
            "world.create_explosion" => position(true)?,
            "world.strike_lightning" => position(false)?,
            "world.play_sound" => {
                text("sound", 128, true)?;
                num("volume", 0.0, 100.0)?;
                num("pitch", 0.0, 10.0)?;
                position(false)?;
            }
            "world.spawn_particle" => {
                text("particle", 128, true)?;
                int("count", 1, 10_000)?;
                position(false)?;
            }
            "server.shutdown" => text("reason", 512, false)?,
            "server.set_motd" => text("motd", 512, true)?,
            "scoreboard.team_create" => {
                text("team", 64, true)?;
                text("display", 256, false)?;
                text("prefix", 256, false)?;
                text("suffix", 256, false)?;
            }
            "scoreboard.team_remove" => {
                text("team", 64, true)?;
            }
            "scoreboard.team_add_member"
            | "scoreboard.team_remove_member" => {
                text("team", 64, true)?;
                // Applier reads member, else player, as a
                // name string or a record carrying one;
                // anything else queued a no-op.
                let member = args.get("member")
                    .or_else(|| args.get("player"));
                let ok = match member {
                    Some(Json::String(n)) => {
                        !n.trim().is_empty() && n.len() <= 64
                    }
                    Some(v) => v.get("name")
                        .and_then(|n| n.as_str())
                        .map(|n| {
                            !n.trim().is_empty()
                                && n.len() <= 64
                        })
                        .unwrap_or(false),
                    None => false,
                };
                if !ok {
                    return Err(bad(
                        "needs member (name or record)"));
                }
            }
            _ => {}
        }
        Ok(())
    }


    /// Validate the vitals/entity queued writes that sat
    /// outside the legacy/validated sets (`entity.spawn`
    /// and friends, `player.set_health` and friends).
    /// Presence-only ref checks queued `{"player": null}` /
    /// `{"id": "x"}` no-ops, float XP fields passed the
    /// f64 range gate then read as 0 by the server.rs i64
    /// applier, wrong-type saturation/baby/persistent were
    /// silently ignored, spawn dimension cast `as i32`
    /// unbounded, and a wrong-type spawn position fell
    /// back per-axis to world spawn. Refuse with
    /// `invalid_argument:` instead. Idioms preserved:
    /// absent spawn position = world spawn (partial
    /// top-level x/y/z keep the per-axis spawn fallback,
    /// but present axes must be real numbers), absent
    /// saturation/baby/persistent/size stay absent,
    /// `set_xp` `total` form and negative `add_xp`
    /// amount/level (XP removal) are honoured by the
    /// applier. Queues nothing, fires nothing.
    fn validate_vitals_write(call: &str, args: &Json)
        -> Result<(), String>
    {
        let bad = |what: &str| -> String {
            format!("invalid_argument: {} {}", call, what)
        };
        if !args.is_object() {
            return Err(bad("needs an args object"));
        }
        if Self::host_json_size(args) > 65_536 {
            return Err(bad(
                "args serialise to over 65536 bytes"));
        }
        if call.starts_with("player.") {
            let ok = match args.get("player") {
                Some(Json::String(n)) => {
                    !n.trim().is_empty() && n.len() <= 64
                }
                Some(v) if v.as_i64().is_some() => true,
                Some(v) => v.get("name")
                    .and_then(|n| n.as_str())
                    .map(|n| {
                        !n.trim().is_empty() && n.len() <= 64
                    })
                    .unwrap_or(false)
                    || v.get("id")
                        .and_then(|i| i.as_i64()).is_some(),
                None => false,
            };
            if !ok {
                return Err(bad(
                    "needs player (name, runtime id, or \
                     record)"));
            }
        }
        if call.starts_with("entity.")
            && call != "entity.spawn"
        {
            let ok = args.get("id")
                .or_else(|| args.get("entity"))
                .map(|v| {
                    v.as_i64().is_some()
                        || v.get("id")
                            .and_then(|i| i.as_i64()).is_some()
                })
                .unwrap_or(false);
            if !ok {
                return Err(bad(
                    "needs entity id (runtime id or record)"));
            }
        }
        let text = |key: &str, max: usize|
            -> Result<(), String>
        {
            match args.get(key) {
                None => Ok(()),
                Some(v) => match v.as_str() {
                    Some(t) if t.len() <= max
                        && !t.is_empty() => Ok(()),
                    _ => Err(bad(&format!(
                        "{} must be a non-empty string of \
                         at most {} bytes", key, max))),
                },
            }
        };
        let num = |key: &str, lo: f64, hi: f64|
            -> Result<(), String>
        {
            match args.get(key) {
                None => Ok(()),
                Some(v) => match v.as_f64() {
                    Some(n) if n.is_finite()
                        && (lo..=hi).contains(&n) => Ok(()),
                    _ => Err(bad(&format!(
                        "{} must be a finite number {}..{}",
                        key, lo, hi))),
                },
            }
        };
        // XP fields are read as i64 by the applier: a
        // float here used to become 0 there.
        let int = |key: &str, lo: i64, hi: i64|
            -> Result<(), String>
        {
            match args.get(key) {
                None => Ok(()),
                Some(v) => match v.as_i64() {
                    Some(n) if (lo..=hi).contains(&n) =>
                        Ok(()),
                    _ => Err(bad(&format!(
                        "{} must be an integer {}..{}",
                        key, lo, hi))),
                },
            }
        };
        match call {
            "player.set_health" => {
                for key in ["health", "value", "amount"] {
                    num(key, 0.0, 100.0)?;
                }
            }
            "player.set_food" => {
                for key in ["food", "value", "amount"] {
                    num(key, 0.0, 20.0)?;
                }
                num("saturation", 0.0, 20.0)?;
            }
            "player.set_xp" => {
                for key in ["level", "value", "amount"] {
                    int(key, 0, 10_000)?;
                }
                int("total", 0, i32::MAX as i64)?;
            }
            "player.add_xp" => {
                // Negative = XP removal (applier clamps
                // the resulting total at 0; exp_change
                // rewrite range is -1_000_000..1_000_000).
                int("level", -10_000, 10_000)?;
                for key in ["value", "amount"] {
                    int(key, -1_000_000, 1_000_000)?;
                }
            }
            "entity.spawn" => {
                for key in ["type", "entity_type", "kind"] {
                    text(key, 128)?;
                }
                int("dimension", 0, 2)?;
                int("size", 0, 255)?;
                text("name", 128)?;
                num("health", 0.0, 100000.0)?;
                for key in ["baby", "persistent"] {
                    if let Some(v) = args.get(key) {
                        if !v.is_boolean() {
                            return Err(bad(&format!(
                                "{} must be a boolean", key)));
                        }
                    }
                }
                // Present position must be complete and
                // real; absent = world spawn. Top-level
                // axes (applier idiom) keep their
                // per-axis spawn fallback, validated.
                let axes = [
                    ("x", -30_000_000.0, 30_000_000.0),
                    ("y", -512.0, 8192.0),
                    ("z", -30_000_000.0, 30_000_000.0),
                ];
                match args.get("position") {
                    Some(pos) => {
                        for (axis, lo, hi) in axes {
                            match pos.get(axis)
                                .and_then(|v| v.as_f64())
                            {
                                Some(n) if n.is_finite()
                                    && (lo..=hi)
                                        .contains(&n) => {}
                                _ => return Err(bad(
                                    &format!(
                                        "position.{} must \
                                         be a finite number \
                                         {}..{}",
                                        axis, lo, hi))),
                            }
                        }
                    }
                    None => {
                        for (axis, lo, hi) in axes {
                            num(axis, lo, hi)?;
                        }
                    }
                }
            }
            "entity.remove" => text("reason", 512)?,
            "entity.damage" => text("cause", 128)?,
            _ => {}
        }
        Ok(())
    }

    /// Validate the animation/stop-sound queued writes,
    /// the last queued set outside the legacy/validated/
    /// vitals sets. Presence-only ref checks queued
    /// `{"player": null}` / `{"id": "x"}` no-ops, an
    /// entity record queued but the server.rs applier
    /// reads only a bare i64 `id`/`entity`, entity
    /// `dimension` cast `as i32` unbounded (a wrong type
    /// silently landed in dimension 0), and unbounded
    /// `sound`/junk fields rode the queued action.
    /// Refuse with `invalid_argument:` instead; the
    /// `known_animation` check and the player.animation
    /// gate in the caller stay as the second layer.
    /// Queues nothing, fires nothing.
    fn validate_animation_write(call: &str, args: &Json)
        -> Result<(), String>
    {
        let bad = |what: &str| -> String {
            format!("invalid_argument: {} {}", call, what)
        };
        if !args.is_object() {
            return Err(bad("needs an args object"));
        }
        if Self::host_json_size(args) > 65_536 {
            return Err(bad(
                "args serialise to over 65536 bytes"));
        }
        if call.starts_with("player.") {
            // Same ref forms addr_by_plugin_ref reads:
            // name, runtime id, or a record carrying one.
            let ok = match args.get("player") {
                Some(Json::String(n)) => {
                    !n.trim().is_empty() && n.len() <= 64
                }
                Some(v) if v.as_i64().is_some() => true,
                Some(v) => v.get("name")
                    .and_then(|n| n.as_str())
                    .map(|n| {
                        !n.trim().is_empty() && n.len() <= 64
                    })
                    .unwrap_or(false)
                    || v.get("id")
                        .and_then(|i| i.as_i64()).is_some(),
                None => false,
            };
            if !ok {
                return Err(bad(
                    "needs player (name, runtime id, or \
                     record)"));
            }
        }
        if call.starts_with("entity.") {
            // Bare runtime id only: unlike the other
            // entity writes, this applier never unwraps
            // a record, so one queued a silent no-op.
            let ok = args.get("id")
                .or_else(|| args.get("entity"))
                .map(|v| v.as_i64().is_some())
                .unwrap_or(false);
            if !ok {
                return Err(bad(
                    "needs entity id (bare runtime id)"));
            }
            if let Some(d) = args.get("dimension") {
                match d.as_i64() {
                    Some(n) if (0..=2).contains(&n) => {}
                    _ => return Err(bad(
                        "dimension must be an integer \
                         0..2")),
                }
            }
        }
        let (key, max) = if call.ends_with("play_animation") {
            ("animation", 256)
        } else {
            // Same bound as validated world.play_sound.
            ("sound", 128)
        };
        match args.get(key).and_then(|v| v.as_str()) {
            Some(t) if !t.is_empty() && t.len() <= max => Ok(()),
            _ => Err(bad(&format!(
                "{} must be a non-empty string of at \
                 most {} bytes", key, max))),
        }
    }

    /// Validate the event-gated queued writes outside the
    /// legacy/validated/vitals/animation sets (`broadcast`
    /// and friends). Their message/command/time/weather
    /// cores were already capped in the caller (that stays
    /// as the second layer), but the whole args object was
    /// cloned unbounded into the queued action, arbitrary
    /// `recipients` JSON rode the broadcast payload to
    /// every listener, a junk `command.dispatch` player
    /// fell through to console execution in server.rs, and
    /// a non-zero set_time/set_weather dimension applied
    /// globally. Refuse with `invalid_argument:` instead.
    /// Idioms preserved: absent recipients (global
    /// broadcast), absent player (console dispatch),
    /// `time` alias for `time_of_day`, weather aliases,
    /// dimension 0. Queues nothing, fires nothing.
    fn validate_gated_write(call: &str, args: &Json)
        -> Result<(), String>
    {
        let bad = |what: &str| -> String {
            format!("invalid_argument: {} {}", call, what)
        };
        if !args.is_object() {
            return Err(bad("needs an args object"));
        }
        if Self::host_json_size(args) > 65_536 {
            return Err(bad(
                "args serialise to over 65536 bytes"));
        }
        // Player-ref forms addr_by_plugin_ref reads: name,
        // runtime id, or a record carrying either.
        let player_ref = |v: &Json| -> bool {
            match v {
                Json::String(n) => {
                    !n.trim().is_empty() && n.len() <= 64
                }
                v if v.as_i64().is_some() => true,
                v => v.get("name")
                    .and_then(|n| n.as_str())
                    .map(|n| {
                        !n.trim().is_empty() && n.len() <= 64
                    })
                    .unwrap_or(false)
                    || v.get("id")
                        .and_then(|i| i.as_i64()).is_some(),
            }
        };
        let text = |key: &str, max: usize|
            -> Result<(), String>
        {
            match args.get(key).and_then(|v| v.as_str()) {
                Some(t) if !t.is_empty() && t.len() <= max =>
                    Ok(()),
                _ => Err(bad(&format!(
                    "{} must be a non-empty string of at \
                     most {} bytes", key, max))),
            }
        };
        // set_time/set_weather are global in server.rs:
        // dimension 0 is the only honoured value, anything
        // else used to queue and apply everywhere.
        let dimension_zero = || -> Result<(), String> {
            match args.get("dimension") {
                None => Ok(()),
                Some(d) if d.as_i64() == Some(0) => Ok(()),
                _ => Err(bad(
                    "dimension must be the integer 0 \
                     (this write is global)")),
            }
        };
        match call {
            "broadcast" => {
                text("message", 2000)?;
                if let Some(r) = args.get("recipients") {
                    // Fanned out in the event payload;
                    // the rewrite stays NOT honoured
                    // (global broadcast, wiring text).
                    let list = r.as_array().ok_or_else(|| {
                        bad("recipients must be an array \
                             of player refs")
                    })?;
                    if list.len() > 1024
                        || !list.iter().all(|v| player_ref(v))
                    {
                        return Err(bad(
                            "recipients must be at most \
                             1024 player refs (name, \
                             runtime id, or record)"));
                    }
                }
            }
            "command.dispatch" => {
                text("command", 512)?;
                // Absent player = console dispatch (the
                // documented idiom); a present junk ref
                // used to reach the same console path by
                // falling through addr_by_plugin_ref.
                if let Some(p) = args.get("player") {
                    if !player_ref(p) {
                        return Err(bad(
                            "needs player (name, runtime \
                             id, or record) or no player \
                             for console dispatch"));
                    }
                }
            }
            "world.set_time" => {
                dimension_zero()?;
                // Both spellings validated when present:
                // a wrong-type twin used to ride the
                // queued action unbounded.
                let mut seen = false;
                for key in ["time_of_day", "time"] {
                    if let Some(v) = args.get(key) {
                        seen = true;
                        match v.as_i64() {
                            Some(n)
                                if (0..24000).contains(&n) =>
                                {}
                            _ => return Err(bad(&format!(
                                "{} must be an integer \
                                 0..24000", key))),
                        }
                    }
                }
                if !seen {
                    return Err(bad(
                        "needs time_of_day integer 0..24000"));
                }
                if let Some(r) = args.get("reason") {
                    match r.as_str() {
                        Some(t) if t.len() <= 128 => {}
                        _ => return Err(bad(
                            "reason must be a string of \
                             at most 128 bytes")),
                    }
                }
            }
            "world.set_weather" => {
                dimension_zero()?;
                // Alias match in the caller stays; this
                // bounds the string it echoes in errors.
                text("weather", 32)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// One host API call from a plugin. World-mutating calls queue an
    /// action for server.rs; reads answer from the snapshot/config/KV.
    pub fn handle_host_call(
        &mut self,
        plugin_id: &str,
        call: &str,
        args: &Json,
    ) -> Result<Json, String> {
        let arg_s = |k: &str| s(args, k);
        // Capability gate: only when the manifest declared
        // [capabilities] (absent = legacy unrestricted). Unknown
        // plugin ids (internal/test calls) are not gated; real
        // transports always pass a loaded plugin's id.
        if let Some(cap) = required_capability(call) {
            if let Some(idx) = self.plugin_index(plugin_id) {
                if !self.plugins[idx].manifest.has_capability(cap) {
                    return Err(format!(
                        "permission_denied: plugin {} did not declare                          capability {:?} in [capabilities] (needed                          for {})", plugin_id, cap, call));
                }
            }
        }
        match call {
            "log" => {
                // Bounded, single-line, known level: an
                // unbounded message or an arbitrary level
                // string (newlines included) used to write
                // straight into the server log, forging
                // host log lines and flooding the file.
                let level = Self::host_text(
                    call, args, "level", 16, false)?;
                let level = match level.to_lowercase().as_str() {
                    "" | "info" => "info",
                    "debug" => "debug",
                    "warn" | "warning" => "warn",
                    "error" => "error",
                    other => return Err(format!(
                        "invalid_argument: log level {:?} \
                         (want debug|info|warn|error)", other)),
                };
                let message = match args.get("message") {
                    None => String::new(),
                    Some(v) => match v.as_str() {
                        Some(m) if m.len() <= 4000
                            && !m.contains(['\n', '\r']) =>
                            m.to_string(),
                        _ => return Err(
                            "invalid_argument: log message \
                             must be a single-line string of \
                             at most 4000 bytes".into()),
                    },
                };
                log_line(format!(
                    "[plugin:{}] [{}] {}", plugin_id, level,
                    message));
                Ok(json!({"ok": true}))
            }
            "server.info" => Ok(self.snapshot_server.clone()),
            "server.capabilities" | "plugin.platform" => {
                let mut out = platform_plugin_support();
                if let Some(idx) = self.plugin_index(plugin_id) {
                    out["declared_capabilities"] =
                        match &self.plugins[idx].manifest.capabilities {
                            Some(caps) => json!(caps),
                            None => json!(null),
                        };
                }
                Ok(out)
            }
            "plugin.stats" => {
                // Wrong-type `plugin` used to fall through
                // s() to empty and answer the caller's own
                // stats for a query about someone else.
                let asked = Self::host_text(
                    call, args, "plugin", 128, false)?;
                let who = if asked.is_empty() {
                    plugin_id.to_string()
                } else {
                    asked
                };
                match self.plugin_index(&who) {
                    Some(idx) => Ok(self.plugins[idx].stats.to_json(
                        self.plugins[idx].manifest.deadline_ms,
                        self.plugins[idx].strikes)),
                    None => Err(format!("not_found: plugin {:?}", who)),
                }
            }
            "players.list" => Ok(self.snapshot_players.clone()),
            // -- multiworld (worlds.*) ----------------------
            // Registry ops answer synchronously (real errors,
            // no queued guesswork); only teleport and
            // force-unload queue for server.rs Game, which
            // owns the players. The registry lock is never
            // held across event dispatch.
            "worlds.list" => {
                let registry = self.multiworld_registry()?;
                let counts = self.world_player_counts();
                let mw = registry.lock().unwrap();
                let mut worlds = Vec::new();
                if let Some(main) = mw.world_json(
                    &mw.main.name.clone(),
                    counts.get(&mw.main.name).copied()
                        .unwrap_or(0))
                {
                    worlds.push(main);
                }
                for (settings, _) in mw.list() {
                    if let Some(doc) = mw.world_json(
                        &settings.name,
                        counts.get(&settings.name).copied()
                            .unwrap_or(0))
                    {
                        worlds.push(doc);
                    }
                }
                Ok(json!({"worlds": worlds}))
            }
            "worlds.get" | "worlds.info" => {
                let name = Self::host_text(
                    call, args, "name", 64, true)?;
                let registry = self.multiworld_registry()?;
                let counts = self.world_player_counts();
                let mw = registry.lock().unwrap();
                let mut doc = mw.world_json(
                    &name,
                    counts.get(&name).copied().unwrap_or(0))
                    .ok_or_else(|| format!(
                        "not_found: world {name:?}"))?;
                let dimension = if mw.is_main(&name) {
                    mw.main.generator.dimension()
                } else {
                    mw.settings(&name)
                        .map(|s| s.generator.dimension())
                        .unwrap_or(0)
                };
                doc["dimension"] = json!(dimension);
                Ok(doc)
            }
            "worlds.create" => {
                let settings = crate::multiworld::
                    settings_from_create_args(args)?;
                let registry = self.multiworld_registry()?;
                let counts = self.world_player_counts();
                let name = settings.name.clone();
                let doc = {
                    let mut mw = registry.lock().unwrap();
                    mw.create(settings)?;
                    mw.world_json(&name, 0)
                };
                let _ = counts;
                Ok(doc.unwrap_or_else(|| json!({"name": name})))
            }
            "worlds.load" => {
                let name = Self::host_text(
                    call, args, "name", 64, true)?;
                let registry = self.multiworld_registry()?;
                let (doc, was_loaded) = {
                    let mut mw = registry.lock().unwrap();
                    let was_loaded = mw.is_loaded(&name)
                        && !mw.is_main(&name);
                    mw.load(&name)?;
                    (mw.world_json(&name, 0), was_loaded)
                };
                let doc = doc.ok_or_else(|| format!(
                    "not_found: world {name:?}"))?;
                if !was_loaded {
                    self.fire_after("world.load", json!({
                        "world": name,
                        "dimension": doc["generator"]
                            .as_str()
                            .and_then(crate::multiworld::
                                Generator::parse)
                            .map(|g| g.dimension())
                            .unwrap_or(0),
                        "seed": doc["seed"],
                        "generator": doc["generator"],
                        "main": false,
                        "source": plugin_id,
                    }));
                }
                Ok(doc)
            }
            "worlds.unload" => {
                let name = Self::host_text(
                    call, args, "name", 64, true)?;
                let force = match args.get("force") {
                    None | Some(Json::Null) => false,
                    Some(v) => v.as_bool().ok_or(
                        "invalid_argument: force must be a                          boolean")?,
                };
                let registry = self.multiworld_registry()?;
                let counts = self.world_player_counts();
                let players =
                    counts.get(&name).copied().unwrap_or(0);
                {
                    let mw = registry.lock().unwrap();
                    if mw.is_main(&name) {
                        return Err(format!(
                            "invalid_argument: the main world                              {name:?} cannot be unloaded"));
                    }
                    if mw.settings(&name).is_none() {
                        return Err(format!(
                            "not_found: world {name:?}"));
                    }
                    if !mw.is_loaded(&name) {
                        return Err(format!(
                            "invalid_argument: world {name:?}                              is not loaded"));
                    }
                }
                if players > 0 && !force {
                    return Err(format!(
                        "invalid_argument: world {name:?} has                          {players} player(s) inside; pass                          force:true to move them to the main                          world and unload"));
                }
                // world.unload before (cancellable).
                let payload = json!({
                    "world": name, "players": players,
                    "force": force, "main": false,
                    "source": plugin_id,
                });
                if self.gate_host_event(
                    "world.unload", payload.clone()).is_none()
                {
                    return Ok(Self::cancelled_json());
                }
                if players > 0 {
                    // Game moves the players to the main
                    // world, unloads, fires the after phase.
                    return Ok(self.queue_action(
                        plugin_id, call, args));
                }
                let doc = {
                    let mut mw = registry.lock().unwrap();
                    mw.unload(&name)?;
                    mw.world_json(&name, 0)
                };
                self.fire_after("world.unload", payload);
                Ok(doc.unwrap_or_else(|| json!({"name": name})))
            }
            "worlds.delete" => {
                let name = Self::host_text(
                    call, args, "name", 64, true)?;
                let registry = self.multiworld_registry()?;
                let counts = self.world_player_counts();
                let players =
                    counts.get(&name).copied().unwrap_or(0);
                if players > 0 {
                    return Err(format!(
                        "invalid_argument: world {name:?} has                          {players} player(s) inside; teleport                          them out or force-unload first"));
                }
                let mut mw = registry.lock().unwrap();
                mw.delete(&name)?;
                Ok(json!({"ok": true, "deleted": name}))
            }
            "worlds.clone" => {
                let from = Self::host_text(
                    call, args, "from", 64, true)?;
                let to = Self::host_text(
                    call, args, "to", 64, true)?;
                let registry = self.multiworld_registry()?;
                let doc = {
                    let mut mw = registry.lock().unwrap();
                    mw.clone_world(&from, &to)?;
                    mw.world_json(&to, 0)
                };
                Ok(doc.unwrap_or_else(|| json!({"name": to})))
            }
            "worlds.import" => {
                // Convert a Bedrock source (bare name under
                // worlds/ or imports/ only; the registry
                // refuses absolute/traversal sources) into
                // an extra world, registered unloaded.
                let name = Self::host_text(
                    call, args, "name", 64, true)?;
                let source = Self::host_text(
                    call, args, "source", 255, false)?;
                let registry = self.multiworld_registry()?;
                let mut mw = registry.lock().unwrap();
                mw.import_world(
                    &name,
                    if source.trim().is_empty() {
                        None
                    } else {
                        Some(source.trim())
                    })
            }
            "worlds.import_main" => {
                // Stage a main-world replacement; without
                // confirm:true nothing is converted and the
                // answer carries the warning. The swap +
                // old-main backup happen at next boot.
                let source = Self::host_text(
                    call, args, "source", 255, true)?;
                let confirm = match args.get("confirm") {
                    None | Some(Json::Null) => false,
                    Some(v) => v.as_bool().ok_or(
                        "invalid_argument: confirm must be a \
                         boolean")?,
                };
                let registry = self.multiworld_registry()?;
                let mut mw = registry.lock().unwrap();
                mw.stage_import_main(source.trim(), confirm)
            }
            "worlds.set" => {
                let name = Self::host_text(
                    call, args, "name", 64, true)?;
                let key = Self::host_text(
                    call, args, "key", 32, true)?;
                let Some(value) = args.get("value") else {
                    return Err(
                        "invalid_argument: worlds.set needs a \"value\" (null clears gamemode/difficulty/pvp)"
                            .into());
                };
                let registry = self.multiworld_registry()?;
                let doc = {
                    let mut mw = registry.lock().unwrap();
                    mw.set(&name, &key, value)?;
                    mw.world_json(&name, 0)
                };
                // Occupants get the new gamemode/difficulty/
                // pvp immediately, not only on next entry.
                let _ = self.queue_action(
                    plugin_id, "worlds.refresh_players",
                    &json!({"name": name}));
                Ok(doc.unwrap_or_else(|| json!({"name": name})))
            }
            "worlds.teleport" => {
                let world = Self::host_text(
                    call, args, "world", 64, true)?;
                if args.get("player").is_none() {
                    return Err(
                        "invalid_argument: worlds.teleport needs a \"player\"".into());
                }
                for axis in ["x", "y", "z"] {
                    if let Some(v) = args.get(axis) {
                        let n = v.as_f64().filter(
                            |n| n.is_finite());
                        let (lo, hi) = if axis == "y" {
                            (-512.0, 8192.0)
                        } else {
                            (-30_000_000.0, 30_000_000.0)
                        };
                        match n {
                            Some(n) if (lo..=hi).contains(&n) => {}
                            _ => return Err(format!(
                                "invalid_argument: {axis} must                                  be a finite number {lo}..{hi}")),
                        }
                    }
                }
                let registry = self.multiworld_registry()?;
                {
                    let mw = registry.lock().unwrap();
                    if !mw.is_main(&world)
                        && mw.settings(&world).is_none()
                    {
                        return Err(format!(
                            "not_found: world {world:?}"));
                    }
                }
                // A named player who is not online must not
                // silently queue into nothing (empty snapshot
                // cannot prove absence, mirroring
                // command.dispatch).
                if self.snapshot_players.as_array()
                    .map(|list| !list.is_empty())
                    .unwrap_or(false)
                    && self.player_record(args).is_none()
                {
                    return Err(
                        "invalid_argument: worlds.teleport                          player is not online".into());
                }
                Ok(self.queue_action(plugin_id, call, args))
            }
            "player.give" => {
                Self::validate_legacy_write(call, args)?;
                // Optional `nbt` (JSON or SNBT string) is
                // validated through velors_core::json_nbt
                // before queueing; bad NBT refuses the call.
                let args = normalize_nbt_arg(args)?;
                Ok(self.queue_action(plugin_id, call, &args))
            }
            "player.send_message" | "player.send_title"
            | "player.kick" | "player.teleport"
            | "player.set_gamemode" | "world.set_block" => {
                Self::validate_legacy_write(call, args)?;
                Ok(self.queue_action(plugin_id, call, args))
            }
            // NEXT_WAVE gates: trigger is this host call.
            "broadcast" => {
                // Bounds + wrong-type refusal first
                // (validate_gated_write); the caps below
                // stay as the second layer.
                Self::validate_gated_write(call, args)?;
                let message = arg_s("message");
                // Cap the original too: the rewrite filter
                // below falls back to it, so an oversized
                // original used to queue unbounded.
                if message.is_empty() || message.len() > 2000 {
                    return Err("invalid_argument: broadcast \
                                message must be 1..2000 bytes"
                        .into());
                }
                let payload = server_event_payload(json!({
                    "message": message,
                    "recipients": args.get("recipients")
                        .and_then(|r| r.as_array())
                        .map(|list| Json::Array(list.iter()
                            .map(canonical_player_ref).collect()))
                        .unwrap_or_else(|| json!([])),
                    "source": plugin_id}));
                let Some(ev) = self.gate_host_event(
                    "server.broadcast", payload) else {
                    return Ok(Self::cancelled_json());
                };
                // Message may exceed EventOutcome::str_or's cap;
                // the bus whitelist already limits mutation to
                // mutable fields, so validate length here.
                let message = ev.get("message")
                    .and_then(|m| m.as_str())
                    .filter(|m| m.len() <= 2000)
                    .unwrap_or(&message).to_string();
                let mut a = args.clone();
                a["message"] = json!(message);
                let mut payload = ev;
                payload["message"] = json!(message);
                Ok(self.queue_and_fire_after(plugin_id, call, &a,
                    "server.broadcast", payload))
            }
            "command.dispatch" => {
                Self::validate_gated_write(call, args)?;
                // A named player who is not online must
                // not silently become a console dispatch
                // in the applier. An empty snapshot cannot
                // prove absence (not fed yet vs nobody
                // online), so only a non-empty snapshot
                // with no matching record refuses.
                if args.get("player").is_some()
                    && self.snapshot_players.as_array()
                        .map(|list| !list.is_empty())
                        .unwrap_or(false)
                    && self.player_record(args).is_none()
                {
                    return Err(
                        "invalid_argument: command.dispatch \
                         player is not online (refusing \
                         console fallback; omit player for \
                         console dispatch)".into());
                }
                // A record carrying BOTH name and id that no
                // authoritative record proves agree (empty
                // snapshot included) is ambiguous identity:
                // server.rs would resolve the name alone and
                // a miss becomes console execution. Refuse
                // it; a single-field ref keeps the named
                // empty-snapshot limit above.
                if let Some(obj) = args.get("player")
                    .and_then(|p| p.as_object())
                {
                    if obj.contains_key("name")
                        && obj.contains_key("id")
                        && self.player_record(args).is_none()
                    {
                        return Err(
                            "invalid_argument: \
                             command.dispatch player name+id \
                             do not agree on an online player \
                             (refusing console fallback; pass \
                             one field, or omit player for \
                             console dispatch)".into());
                    }
                }
                let command = arg_s("command");
                if command.is_empty() || command.len() > 512 {
                    return Err("invalid_argument: \
                                command.dispatch command must \
                                be 1..512 bytes".into());
                }
                // Sender identity is authoritative or
                // canonical, never the raw caller record:
                // a forged {"op":true,"console":true} on it
                // used to fan out to every listener.
                let sender = match args.get("player") {
                    None => json!("console"),
                    Some(_) => self.player_record(args)
                        .unwrap_or_else(|| canonical_player_ref(
                            args.get("player").unwrap())),
                };
                let payload = server_event_payload(json!({
                    "sender": sender,
                    "command": command, "source": plugin_id}));
                let Some(ev) = self.gate_host_event(
                    "server.command", payload) else {
                    return Ok(Self::cancelled_json());
                };
                let command = ev.get("command")
                    .and_then(|c| c.as_str())
                    .filter(|c| !c.is_empty() && c.len() <= 512)
                    .unwrap_or(&command).to_string();
                let mut a = args.clone();
                a["command"] = json!(command);
                let mut payload = ev;
                payload["command"] = json!(command);
                Ok(self.queue_and_fire_after(plugin_id, call, &a,
                    "server.command", payload))
            }
            "player.has_permission" => {
                // Authorization check: `op` must come from
                // the authoritative callback/snapshot
                // record, never from the caller. The SDKs
                // pass `op` from the event record (which an
                // earlier before-handler can mutate) and any
                // caller could send {"op": true}, which used
                // to answer true for every node. A supplied
                // `op` is therefore ignored, not refused, so
                // the SDK shape keeps working. Player/node
                // are bounded like permissions.grant instead
                // of falling through s() to empty strings.
                let node = Self::host_text(
                    call, args, "node", 128, true)?;
                if !node.chars().all(|c| {
                    c.is_ascii_alphanumeric()
                        || "._-*".contains(c)
                }) {
                    return Err(format!(
                        "invalid_argument: {} node {:?} \
                         (want [A-Za-z0-9._-*])", call, node));
                }
                let snapshot_rec = |name: Option<&str>,
                                    id: Option<i64>| {
                    self.snapshot_players.as_array()
                        .and_then(|list| list.iter().find(|p| {
                            name.map(|n| s(p, "name")
                                .eq_ignore_ascii_case(n))
                                .unwrap_or(true)
                                && id.map(|i| p.get("id")
                                    .and_then(|v| v.as_i64())
                                    == Some(i))
                                    .unwrap_or(true)
                        }).cloned())
                };
                let (player, is_op) = match args.get("player") {
                    Some(Json::String(_)) => {
                        let name = Self::host_text(
                            call, args, "player", 64, true)?;
                        // Live callback first, but only a
                        // record for this player (a mismatched
                        // record must not lend its op flag);
                        // then the snapshot. No record =
                        // offline name: grants/defaults still
                        // answer, op is false.
                        let rec = self.host_callbacks.get_player
                            .as_ref()
                            .and_then(|cb| cb(&name))
                            .filter(|r| {
                                let rn = s(r, "name");
                                rn.is_empty() || rn
                                    .eq_ignore_ascii_case(&name)
                            })
                            .or_else(|| snapshot_rec(
                                Some(&name), None));
                        let is_op = rec.as_ref()
                            .and_then(|r| r.get("op"))
                            .and_then(|o| o.as_bool())
                            .unwrap_or(false);
                        (name, is_op)
                    }
                    Some(v @ (Json::Number(_)
                              | Json::Object(_))) => {
                        // Id / record ref: name and id, when
                        // both present, must agree on ONE
                        // snapshot record — a record naming
                        // one player with another's id (or a
                        // forged op field) resolves to
                        // nothing, never to the other player.
                        let id = match v.get("id") {
                            _ if v.is_number() => v.as_i64(),
                            None => None,
                            Some(i) => i.as_i64(),
                        };
                        let name = match v.get("name") {
                            None => None,
                            Some(Json::String(n))
                                if !n.trim().is_empty()
                                    && n.len() <= 64
                                    && !n.chars().any(
                                        |c| c.is_control()) =>
                                Some(n.clone()),
                            Some(_) => None,
                        };
                        let malformed = (v.is_object()
                            && ((v.get("id").is_some()
                                 && id.is_none())
                                || (v.get("name").is_some()
                                    && name.is_none())))
                            || (v.is_number() && id.is_none());
                        if malformed
                            || (id.is_none() && name.is_none())
                        {
                            return Err(
                                "invalid_argument: \
                                 player.has_permission player \
                                 must be a name, a runtime id, \
                                 or a record carrying either"
                                    .into());
                        }
                        match snapshot_rec(
                            name.as_deref(), id)
                        {
                            Some(rec) => {
                                let is_op = rec.get("op")
                                    .and_then(|o| o.as_bool())
                                    .unwrap_or(false);
                                (s(&rec, "name"), is_op)
                            }
                            None => return Err(
                                "not_found: player (id/record \
                                 ref not in the snapshot; use \
                                 a name for offline grants)"
                                    .into()),
                        }
                    }
                    _ => return Err(
                        "invalid_argument: \
                         player.has_permission needs player \
                         (name, runtime id, or record)"
                            .into()),
                };
                Ok(json!({"result":
                    self.has_permission(&player, &node, is_op)}))
            }
            "permissions.grant" | "permissions.revoke" => {
                // Bounded player/node: grants persist to
                // permissions.json on every call, so an
                // unbounded node/player was unbounded
                // on-disk state. Node charset mirrors the
                // manifest nodes plus the `*`/`demo.*`
                // wildcards `has_permission` honours.
                let player = Self::host_text(
                    call, args, "player", 64, true)?
                    .to_lowercase();
                let node = Self::host_text(
                    call, args, "node", 128, true)?;
                if !node.chars().all(|c| {
                    c.is_ascii_alphanumeric()
                        || "._-*".contains(c)
                }) {
                    return Err(format!(
                        "invalid_argument: {} node {:?} \
                         (want [A-Za-z0-9._-*])", call, node));
                }
                // A `*` only ever means bare `*` or a
                // trailing `.*` in has_permission; any
                // other placement (`demo.*.admin`,
                // `demo*`, `**`) would persist forever
                // matching nothing. Revoke skips this so
                // a legacy bad grant can still be removed.
                if call == "permissions.grant"
                    && node.contains('*')
                    && node != "*"
                    && !(node.ends_with(".*")
                        && node.matches('*').count() == 1
                        && node.len() > 2)
                {
                    return Err(format!(
                        "invalid_argument: {} node {:?} (wildcard is * or a trailing .*)",
                        call, node));
                }
                if call == "permissions.grant"
                    && self.grants.get(&player)
                        .map(|g| !g.contains(&node)
                            && g.len() >= 1024)
                        .unwrap_or(false)
                {
                    return Err(format!(
                        "limit_exceeded: {} player already \
                         holds 1024 permission nodes", call));
                }
                if call == "permissions.grant" {
                    self.grants.entry(player.clone())
                        .or_default().insert(node.clone());
                } else if let Some(g) = self.grants.get_mut(&player) {
                    g.remove(&node);
                }
                self.save_grants();
                self.fire_after(
                    if call == "permissions.grant" {
                        "permission.grant"
                    } else {
                        "permission.revoke"
                    },
                    json!({"player": player, "node": node,
                           "source": plugin_id}));
                Ok(json!({"ok": true}))
            }
            "config.get" => {
                let idx = self.plugin_index(plugin_id)
                    .ok_or("unknown plugin")?;
                // Re-read so /plugins reload + hand edits apply.
                let path = self.plugins[idx].dir.join("config.toml");
                self.plugins[idx].config = read_toml_json(&path);
                Ok(self.plugins[idx].config.clone())
            }
            "data_dir" => {
                let idx = self.plugin_index(plugin_id)
                    .ok_or("unknown plugin")?;
                Ok(json!({"path": self.plugins[idx].dir.join("data")
                    .to_string_lossy()}))
            }
            "kv.get" => {
                let key = Self::host_text(
                    call, args, "key", 256, true)?;
                let idx = self.plugin_index(plugin_id)
                    .ok_or("unknown plugin")?;
                Ok(json!({"value": self.plugins[idx].kv
                    .get(&key).cloned().unwrap_or(json!(null))}))
            }
            "kv.set" => {
                // `value` is required (explicit null still
                // stores null): a missing field used to
                // silently overwrite the key with null.
                // Key/value/store are capped because every
                // set rewrites the whole kv.json; bigger
                // blobs belong in the plugin data dir.
                let key = Self::host_text(
                    call, args, "key", 256, true)?;
                let value = args.get("value").cloned()
                    .ok_or("invalid_argument: kv.set needs \
                            value (explicit null is allowed)")?;
                if Self::host_json_size(&value) > 65_536 {
                    return Err(
                        "invalid_argument: kv.set value \
                         serialises to over 65536 bytes \
                         (use the plugin data dir for blobs)"
                            .into());
                }
                let idx = self.plugin_index(plugin_id)
                    .ok_or("unknown plugin")?;
                {
                    let kv = &self.plugins[idx].kv;
                    if !kv.contains_key(&key)
                        && kv.len() >= 4096
                    {
                        return Err(
                            "limit_exceeded: kv.set plugin \
                             already holds 4096 keys".into());
                    }
                    let kept: usize = kv.iter()
                        .filter(|(k, _)| *k != &key)
                        .map(|(k, v)| {
                            k.len() + Self::host_json_size(v)
                        })
                        .sum();
                    if kept + key.len()
                        + Self::host_json_size(&value)
                        > 4 * 1024 * 1024
                    {
                        return Err(
                            "limit_exceeded: kv.set store \
                             would exceed 4 MiB serialised"
                                .into());
                    }
                }
                self.plugins[idx].kv.insert(key, value);
                self.save_kv(idx);
                Ok(json!({"ok": true}))
            }
            "kv.delete" => {
                let key = Self::host_text(
                    call, args, "key", 256, true)?;
                let idx = self.plugin_index(plugin_id)
                    .ok_or("unknown plugin")?;
                self.plugins[idx].kv.remove(&key);
                self.save_kv(idx);
                Ok(json!({"ok": true}))
            }
            "kv.has" => {
                let key = Self::host_text(
                    call, args, "key", 256, true)?;
                let idx = self.plugin_index(plugin_id)
                    .ok_or("unknown plugin")?;
                Ok(json!({"has":
                    self.plugins[idx].kv.contains_key(&key)}))
            }
            "kv.clear" => {
                let idx = self.plugin_index(plugin_id)
                    .ok_or("unknown plugin")?;
                let n = self.plugins[idx].kv.len();
                self.plugins[idx].kv.clear();
                self.save_kv(idx);
                Ok(json!({"ok": true, "cleared": n}))
            }
            // Sandboxed plugin data files (issue #18): text
            // files inside the plugin's own data/ folder only,
            // capped so a handler cannot stall the tick thread.
            "files.read" => {
                let rel = Self::host_text(
                    call, args, "path", 512, true)?;
                let path = self.plugin_data_path(plugin_id, &rel)?;
                let meta = std::fs::metadata(&path).map_err(|e|
                    format!("not_found: files.read {}: {}", rel, e))?;
                if !meta.is_file() || meta.len() > 262_144 {
                    return Err("invalid_argument: files.read                                 needs a file of at most 262144                                 bytes".into());
                }
                let content = std::fs::read_to_string(&path)
                    .map_err(|e| format!(
                        "invalid_argument: files.read {} is                          not UTF-8 text: {}", rel, e))?;
                Ok(json!({"path": rel, "content": content}))
            }
            "files.write" => {
                let rel = Self::host_text(
                    call, args, "path", 512, true)?;
                let content = args.get("content")
                    .and_then(|v| v.as_str()).ok_or(
                        "invalid_argument: files.write needs                          content string")?;
                if content.len() > 262_144 {
                    return Err("invalid_argument: files.write                                 content over 262144 bytes".into());
                }
                let path = self.plugin_data_path(plugin_id, &rel)?;
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e|
                        format!("io_error: files.write {}: {}",
                                rel, e))?;
                }
                std::fs::write(&path, content).map_err(|e|
                    format!("io_error: files.write {}: {}", rel, e))?;
                Ok(json!({"ok": true, "path": rel,
                          "bytes": content.len()}))
            }
            "files.list" => {
                let rel = Self::host_text(
                    call, args, "path", 512, false)?;
                let path = if rel.is_empty() {
                    let idx = self.plugin_index(plugin_id)
                        .ok_or("unknown plugin")?;
                    self.plugins[idx].dir.join("data")
                } else {
                    self.plugin_data_path(plugin_id, &rel)?
                };
                let mut entries = Vec::new();
                if let Ok(rd) = std::fs::read_dir(&path) {
                    for e in rd.flatten().take(1024) {
                        let is_dir = e.file_type()
                            .map(|t| t.is_dir()).unwrap_or(false);
                        entries.push(json!({
                            "name": e.file_name()
                                .to_string_lossy(),
                            "dir": is_dir,
                            "bytes": e.metadata()
                                .map(|m| m.len()).unwrap_or(0),
                        }));
                    }
                }
                entries.sort_by(|a, b| a["name"].as_str()
                    .cmp(&b["name"].as_str()));
                Ok(json!({"path": rel, "entries": entries}))
            }
            "files.exists" => {
                let rel = Self::host_text(
                    call, args, "path", 512, true)?;
                let path = self.plugin_data_path(plugin_id, &rel)?;
                Ok(json!({"exists": path.exists(),
                          "dir": path.is_dir()}))
            }
            "files.delete" => {
                let rel = Self::host_text(
                    call, args, "path", 512, true)?;
                let path = self.plugin_data_path(plugin_id, &rel)?;
                if path.is_dir() {
                    return Err("invalid_argument: files.delete                                 refuses directories".into());
                }
                let existed = path.exists();
                if existed {
                    std::fs::remove_file(&path).map_err(|e|
                        format!("io_error: files.delete {}: {}",
                                rel, e))?;
                }
                Ok(json!({"ok": true, "existed": existed}))
            }
            // Plugin data boundary (velors_core::json_nbt):
            // pure conversion, gated under `kv` like the rest
            // of the data surface. `value` is required so a
            // missing field cannot masquerade as NBT End;
            // explicit JSON null is End (tag_id 0).
            "data.json_to_nbt" => {
                let value = args.get("value").ok_or(
                    "invalid_argument: data.json_to_nbt \
                     needs value")?;
                let (tag_id, normalised) =
                    normalize_plugin_nbt(value, false)?;
                Ok(json!({"tag_id": tag_id,
                          "value": normalised}))
            }
            "data.snbt_to_json" => {
                let text = args.get("snbt")
                    .and_then(|v| v.as_str())
                    .ok_or("invalid_argument: \
                            data.snbt_to_json needs snbt \
                            string")?;
                let (tag_id, value) = normalize_plugin_nbt(
                    &Json::String(text.to_string()), true)?;
                Ok(json!({"tag_id": tag_id, "value": value}))
            }
            "scheduler.run_later" | "scheduler.run_timer"
            | "scheduler.run_async_later" | "scheduler.run_async_timer" => {
                let name = Self::host_text(
                    call, args, "name", 128, true)?;
                // Present-but-wrong-type timing fields are
                // refused (see host_u64); magnitudes stay
                // uncapped and saturate downstream.
                let delay = Self::host_u64(
                    call, args, "delay_ticks")?.unwrap_or(1);
                let period = Self::host_u64(
                    call, args, "period_ticks")?;
                let delay_ms_arg = Self::host_u64(
                    call, args, "delay_ms")?;
                let period_ms_arg = Self::host_u64(
                    call, args, "period_ms")?;
                let is_async = call.contains("async");
                if call.ends_with("timer") {
                    // A timer with no/zero period used to
                    // silently become a one-shot.
                    let period_ok = if is_async {
                        period_ms_arg
                            .or_else(|| period
                                .map(scheduler_ticks_to_ms))
                    } else {
                        period
                    };
                    if !matches!(period_ok, Some(p) if p >= 1) {
                        return Err(format!(
                            "invalid_argument: {} needs a \
                             period of at least 1 ({}), got \
                             missing/zero", call,
                            if is_async {
                                "period_ms or period_ticks"
                            } else {
                                "period_ticks"
                            }));
                    }
                }
                // Per-plugin caps: every async task spawns
                // a sleeper thread, so unbounded scheduling
                // was unbounded threads/memory. Owner-scoped
                // like scheduler.cancel/list.
                let owned = self.tasks.iter()
                    .filter(|t| t.plugin_id == plugin_id)
                    .count();
                if owned >= 1024 {
                    return Err(format!(
                        "limit_exceeded: {} plugin already \
                         holds 1024 scheduled tasks", call));
                }
                if is_async {
                    let async_owned = self.tasks.iter()
                        .filter(|t| t.plugin_id == plugin_id
                            && t.due_tick == u64::MAX)
                        .count();
                    if async_owned >= 128 {
                        return Err(format!(
                            "limit_exceeded: {} plugin \
                             already holds 128 async tasks \
                             (one thread each)", call));
                    }
                }
                let id = if is_async {
                    let delay_ms = delay_ms_arg
                        .unwrap_or_else(|| {
                            scheduler_ticks_to_ms(delay)
                        });
                    // Timer only, like the sync branch
                    // below: a stray period on
                    // `run_async_later` used to turn the
                    // one-shot into a repeating timer.
                    let period_ms = if call.ends_with("timer") {
                        period_ms_arg.or_else(|| {
                            period.map(scheduler_ticks_to_ms)
                        })
                    } else {
                        None
                    };
                    self.schedule(plugin_id, &name, 0, None,
                                  Some((delay_ms, period_ms)))
                } else {
                    self.schedule(plugin_id, &name, delay,
                                  if call.ends_with("timer") { period }
                                  else { None },
                                  None)
                };
                Ok(json!({"task_id": id}))
            }
            "scheduler.cancel" => {
                // Owner-scoped: task ids are sequential and
                // guessable, so cancelling must never remove
                // another plugin's task. (The cancelled flag
                // was owner-filtered but the retain was not,
                // letting any plugin kill any sync task by id.)
                // `cancelled` reports whether an owned task
                // was actually cancelled; a foreign/unknown id
                // is a no-op, not an error, so ids of other
                // plugins are not confirmable through errors.
                let task_id = args.get("task_id")
                    .and_then(|d| d.as_u64()).unwrap_or(0);
                let mut cancelled = false;
                for t in self.tasks.iter()
                    .filter(|t| t.id == task_id && t.plugin_id == plugin_id)
                {
                    t.cancelled.store(true, Ordering::SeqCst);
                    cancelled = true;
                }
                if cancelled {
                    self.tasks.retain(|t| !(t.id == task_id
                        && t.plugin_id == plugin_id));
                }
                Ok(json!({"ok": true, "cancelled": cancelled}))
            }
            "services.register" => {
                let name = Self::host_text(
                    call, args, "name", 128, true)?;
                let version = Self::host_text(
                    call, args, "version", 64, false)?;
                // Bounded priority: an i64::MAX registration
                // could never be outbid, permanently
                // hijacking the service name.
                let priority = match args.get("priority") {
                    None => 0,
                    Some(v) => match v.as_i64() {
                        Some(p) if (-1000..=1000).contains(&p) =>
                            p,
                        _ => return Err(
                            "invalid_argument: \
                             services.register priority must \
                             be an integer -1000..1000"
                                .into()),
                    },
                };
                if !self.services.contains_key(&name)
                    && self.services.len() >= 1024
                {
                    return Err(
                        "limit_exceeded: services.register \
                         1024 services already registered"
                            .into());
                }
                let replace = self.services.get(&name)
                    .map(|svc| priority >= svc.priority
                        || svc.plugin_id == plugin_id)
                    .unwrap_or(true);
                if replace {
                    self.services.insert(name.clone(), Service {
                        plugin_id: plugin_id.to_string(),
                        version: version.clone(),
                        priority,
                    });
                    self.fire_after("service.register", json!({
                        "service": name, "plugin": plugin_id,
                        "version": version,
                        "priority": priority}));
                }
                Ok(json!({"ok": replace}))
            }
            "services.call" => {
                if self.service_depth >= 8 {
                    return Err("service call depth exceeded".into());
                }
                let name = Self::host_text(
                    call, args, "name", 128, true)?;
                let method = Self::host_text(
                    call, args, "method", 128, true)?;
                if let Some(payload) = args.get("payload") {
                    if Self::host_json_size(payload) > 65_536 {
                        return Err(
                            "invalid_argument: services.call \
                             payload serialises to over \
                             65536 bytes".into());
                    }
                }
                let provider = self.services.get(&name)
                    .map(|svc| svc.plugin_id.clone())
                    .ok_or_else(|| format!("no service {:?}", name))?;
                let idx = self.plugin_index(&provider)
                    .ok_or("service provider gone")?;
                let deadline = self.plugins[idx].manifest.deadline_ms
                    .max(1000);
                self.service_depth += 1;
                let result = match &self.plugins[idx].runtime {
                    Runtime::Subprocess(_) => self.rpc_request(
                        idx, "service.call",
                        json!({"name": name, "method": method,
                               "payload": args.get("payload").cloned()
                                   .unwrap_or(json!(null)),
                               "caller": plugin_id}),
                        deadline),
                    Runtime::Native(_) => self.native_call_json(
                        idx, "service",
                        &[&method,
                          &args.get("payload").cloned()
                              .unwrap_or(json!(null)).to_string(),
                          plugin_id], deadline),
                    Runtime::None => Err("provider not running".into()),
                };
                self.service_depth -= 1;
                result
            }
            "events.fire_custom" => {
                let event = normalize_event_name(
                    &Self::host_text(
                        call, args, "event", 128, true)?);
                if event.is_empty() {
                    return Err("invalid_argument: event required".into());
                }
                // Builtin names, wildcards, builtin-category
                // names (`player.my_event` reaching
                // `player.*` listeners as if server-fired)
                // and malformed names are all refused; see
                // `custom_event_name_error`.
                if let Some(why) = custom_event_name_error(&event) {
                    return Err(format!(
                        "permission_denied: {}", why));
                }
                let data = args.get("data").cloned()
                    .unwrap_or_else(|| json!({}));
                // Fanned out to every listener; cap it like
                // the kv/service payloads.
                if Self::host_json_size(&data) > 65_536 {
                    return Err(
                        "invalid_argument: events.fire_custom \
                         data serialises to over 65536 bytes"
                            .into());
                }
                // Same recursion cap as the gated host
                // calls (`gate_host_event`): a handler that
                // fires a custom event from inside a custom
                // event re-enters here on the tick thread
                // (native handlers directly, subprocess
                // handlers via the inline host.call service
                // in `rpc_request_inner`), so an uncapped
                // self-firing handler recursed until the
                // stack overflowed instead of erroring.
                if self.host_event_depth >= 8 {
                    return Err(
                        "events.fire_custom recursion cap \
                         hit; not fired".into());
                }
                self.host_event_depth += 1;
                let before = self.fire_before(&event, data);
                let cancelled = before.get("cancelled")
                    .and_then(|c| c.as_bool()).unwrap_or(false);
                if !cancelled {
                    self.fire_after(&event, before.clone());
                }
                self.host_event_depth -= 1;
                Ok(before)
            }

            // -- world / entity / player reads -------------------
            // Callback (live) first, snapshot data second, stable
            // not_available error last — never invented data.
            "world.get_block" => {
                let pos = args.get("position").cloned()
                    .unwrap_or_else(|| args.clone());
                let coord = |k: &str| pos.get(k)
                    .and_then(|v| v.as_i64());
                let (Some(x), Some(y), Some(z)) =
                    (coord("x"), coord("y"), coord("z"))
                else {
                    return Err("invalid_argument: world.get_block \
                                needs x, y, z".into());
                };
                let dim = Self::read_dimension(call, args)?
                    .unwrap_or(0);
                // Range-contains, not abs(): x = i64::MIN
                // overflowed abs() before this check.
                if !(-64..=319).contains(&y)
                    || !(-30_000_000..=30_000_000).contains(&x)
                    || !(-30_000_000..=30_000_000).contains(&z)
                {
                    return Err(format!(
                        "invalid_argument: block position \
                         ({}, {}, {}) dimension {} out of range",
                        x, y, z, dim));
                }
                if let Some(cb) = &self.host_callbacks.get_block {
                    if let Some(rec) = cb(dim as i32, x as i32,
                                          y as i32, z as i32)
                    {
                        return Ok(rec);
                    }
                }
                let key = format!("{}:{},{},{}", dim, x, y, z);
                if let Some(rec) = self.snapshot_world.get("blocks")
                    .and_then(|b| b.get(&key))
                {
                    let mut rec = rec.clone();
                    if rec.get("position").is_none() {
                        rec["position"] =
                            json!({"x": x, "y": y, "z": z});
                        rec["dimension"] = json!(dim);
                    }
                    return Ok(rec);
                }
                Err("not_available: world.get_block needs a host \
                     callback (set_host_callbacks) or world snapshot \
                     block data from server.rs".into())
            }
            "world.get_spawn" => {
                if Self::read_dimension(call, args)?.unwrap_or(0) != 0 {
                    return Err("invalid_argument: world spawn is Overworld only".into());
                }
                let info = self.world_info();
                let pos = info.get("spawn_position")
                    .filter(|p| world_spawn_position(p).is_some())
                    .ok_or("not_available: no spawn_position in world/server snapshot")?;
                Ok(json!({"dimension": 0, "position": pos}))
            }
            "world.set_spawn" => {
                if Self::read_dimension(call, args)?.unwrap_or(0) != 0 {
                    return Err("invalid_argument: world spawn is Overworld only".into());
                }
                let pos = args.get("position")
                    .and_then(world_spawn_position)
                    .ok_or("invalid_argument: world.set_spawn needs finite position {x,y,z} with x/z ±30000000 and y -64..319")?;
                let payload = world_event_payload(0, json!({
                    "spawn_position": {"x": pos.0, "y": pos.1, "z": pos.2},
                    "source": plugin_id}));
                let Some(mut ev) = self.gate_host_event("world.spawn_change", payload) else {
                    return Ok(Self::cancelled_json());
                };
                // Reject an invalid rewrite as a whole; never apply partial coordinates.
                let pos = ev.get("spawn_position").and_then(world_spawn_position)
                    .unwrap_or(pos);
                let position = json!({"x": pos.0, "y": pos.1, "z": pos.2});
                ev["spawn_position"] = position.clone();
                let a = json!({"dimension": 0, "position": position});
                Ok(self.queue_and_fire_after(plugin_id, call, &a,
                    "world.spawn_change", ev))
            }
            "world.get_time" | "world.time" => {
                let info = self.world_info();
                match info.get("time_of_day") {
                    Some(t) => Ok(json!({
                        "time_of_day": t,
                        "tick": info.get("tick").cloned()
                            .unwrap_or(json!(null)),
                    })),
                    None => Err("not_available: no time_of_day in \
                                 world/server snapshot".into()),
                }
            }
            "world.get_weather" | "world.weather" => {
                let info = self.world_info();
                match info.get("weather") {
                    Some(w) => Ok(json!({"weather": w})),
                    None => Err("not_available: no weather in \
                                 world/server snapshot".into()),
                }
            }
            "world.set_time" => {
                Self::validate_gated_write(call, args)?;
                let time = args.get("time_of_day")
                    .or_else(|| args.get("time"))
                    .and_then(|v| v.as_i64())
                    .ok_or("invalid_argument: time_of_day required")?;
                if !(0..24000).contains(&time) {
                    return Err("invalid_argument: time_of_day \
                                must be 0..24000".into());
                }
                let previous = self.world_info()
                    .get("time_of_day").and_then(|v| v.as_i64());
                let skip = previous
                    .map(|prev| (time - prev).rem_euclid(24000));
                let payload = world_event_payload(0, json!({
                    "skip_amount": skip,
                    "reason": "plugin",
                    "time_of_day": time,
                    "previous_time_of_day": previous,
                    "source": plugin_id}));
                let Some(ev) = self.gate_host_event(
                    "world.time_skip", payload) else {
                    return Ok(Self::cancelled_json());
                };
                // skip_amount rewrite retargets only when the
                // previous time is known (snapshot/callback).
                let (time, skip) = match (previous, skip) {
                    (Some(prev), Some(skip)) => {
                        let skip = event_outcome(
                            "world.time_skip", &ev)
                            .i64_or("skip_amount", skip, 0, 23999);
                        ((prev + skip).rem_euclid(24000), Some(skip))
                    }
                    _ => (time, skip),
                };
                let reason = event_outcome("world.time_skip", &ev)
                    .str_or("reason", "plugin").to_string();
                // world.time_change gates the same host call
                // second, on the time_skip outcome: cancel
                // queues nothing, a time rewrite retargets
                // the queued action (previous_time is the
                // snapshot value, null when unknown — never
                // invented). Daylight/sleep/command paths do
                // not pass here and stay NOT fired.
                let change_payload = world_event_payload(0, json!({
                    "time": time, "previous_time": previous,
                    "source": plugin_id}));
                let Some(change_ev) = self.gate_host_event(
                    "world.time_change", change_payload) else {
                    return Ok(Self::cancelled_json());
                };
                let time = event_outcome(
                    "world.time_change", &change_ev)
                    .i64_or("time", time, 0, 23999);
                let mut a = args.clone();
                a["time_of_day"] = json!(time);
                a["reason"] = json!(reason);
                let mut payload = ev;
                payload["time_of_day"] = json!(time);
                payload["skip_amount"] = json!(skip);
                payload["reason"] = json!(reason);
                let mut change_payload = change_ev;
                change_payload["time"] = json!(time);
                Ok(self.queue_and_fire_afters(plugin_id, call, &a,
                    vec![("world.time_skip", payload),
                         ("world.time_change", change_payload)]))
            }
            "world.set_weather" => {
                Self::validate_gated_write(call, args)?;
                let weather = match arg_s("weather").to_lowercase()
                    .as_str()
                {
                    "clear" | "sunny" | "sun" => "clear",
                    "rain" | "raining" => "rain",
                    "thunder" | "thunderstorm" | "storm" => "thunder",
                    other => return Err(format!(
                        "invalid_argument: weather {:?} \
                         (want clear|rain|thunder)", other)),
                };
                let previous = self.world_info().get("weather")
                    .and_then(|w| w.as_str()).map(str::to_string);
                // world.weather_change gates every plugin
                // weather set (previous_weather null when the
                // snapshot has none — never invented): cancel
                // queues nothing, a weather rewrite is
                // normalised to clear|rain|thunder or ignored.
                // The natural cycle's before does not pass
                // here and stays NOT fired (its after is
                // server.rs tick_weather_cycle).
                let payload = world_event_payload(0, json!({
                    "weather": weather,
                    "previous_weather": previous.clone(),
                    "source": plugin_id}));
                let Some(change_ev) = self.gate_host_event(
                    "world.weather_change", payload) else {
                    return Ok(Self::cancelled_json());
                };
                let weather = match event_outcome(
                    "world.weather_change", &change_ev)
                    .str_or("weather", weather)
                    .to_lowercase().as_str()
                {
                    "clear" | "sunny" | "sun" => "clear",
                    "rain" | "raining" => "rain",
                    "thunder" | "thunderstorm" | "storm" =>
                        "thunder",
                    _ => weather,
                };
                let edge = previous.as_deref().map(|prev| {
                    (prev == "thunder") != (weather == "thunder")
                }).unwrap_or(false);
                let mut afters: Vec<(&str, Json)> = Vec::new();
                let weather = if edge {
                    // Thunder edge vs the snapshot weather:
                    // thunder_change gates second and may
                    // upgrade/downgrade the weather_change
                    // outcome (its wiring text says so).
                    let payload = world_event_payload(0, json!({
                        "thundering": weather == "thunder",
                        "weather": weather,
                        "previous_weather": previous,
                        "source": plugin_id}));
                    let Some(ev) = self.gate_host_event(
                        "world.thunder_change", payload) else {
                        return Ok(Self::cancelled_json());
                    };
                    let thundering = event_outcome(
                        "world.thunder_change", &ev)
                        .bool_or("thundering",
                                 weather == "thunder");
                    let weather = if thundering {
                        "thunder"
                    } else if weather == "thunder" {
                        "rain"
                    } else {
                        weather
                    };
                    let mut payload = ev;
                    payload["thundering"] = json!(thundering);
                    payload["weather"] = json!(weather);
                    afters.push(("world.thunder_change", payload));
                    weather
                } else {
                    weather
                };
                let mut a = args.clone();
                a["weather"] = json!(weather);
                let mut change_payload = change_ev;
                change_payload["weather"] = json!(weather);
                // weather_change after first (queued), then
                // thunder_change when it gated.
                let mut events: Vec<(&str, Json)> =
                    vec![("world.weather_change", change_payload)];
                events.extend(afters);
                Ok(self.queue_and_fire_afters(
                    plugin_id, call, &a, events))
            }
            "entity.get" => {
                let id = Self::entity_ref_id(call, args)?
                    .ok_or("invalid_argument: entity id required")?;
                self.entity_record(id)
                    .ok_or_else(|| format!(
                        "not_found: entity {} (no callback/snapshot \
                         record)", id))
            }
            "entity.list" => {
                // Present-but-wrong-type filters refuse:
                // they used to drop the filter entirely
                // and return every player/entity. An empty
                // type stays the no-filter idiom.
                let dim = Self::read_dimension(call, args)?;
                let ty = Self::host_text(
                    call, args, "type", 128, false)?;
                let mut out: Vec<Json> = Vec::new();
                if let Some(players) = self.snapshot_players.as_array() {
                    out.extend(players.iter().cloned());
                }
                if let Some(entities) = self.snapshot_world
                    .get("entities").and_then(|e| e.as_array())
                {
                    out.extend(entities.iter().cloned());
                }
                out.retain(|e| {
                    (dim.is_none()
                        || e.get("dimension").and_then(|d| d.as_i64())
                            == dim)
                        && (ty.is_empty()
                            || s(e, "type") == ty
                            || s(e, "entity_type") == ty)
                });
                Ok(json!(out))
            }
            "entity.spawn" | "entity.remove" | "entity.damage"
            | "entity.heal" => {
                Self::validate_vitals_write(call, args)?;
                if call == "entity.spawn" && arg_s("type").is_empty()
                    && arg_s("kind").is_empty()
                    && arg_s("entity_type").is_empty()
                {
                    return Err("invalid_argument: entity.spawn \
                                needs type".into());
                }
                if call != "entity.spawn"
                    && args.get("id").is_none()
                    && args.get("entity").is_none()
                {
                    return Err("invalid_argument: entity id \
                                required".into());
                }
                if (call == "entity.damage" || call == "entity.heal")
                    && args.get("amount")
                        .and_then(|a| a.as_f64())
                        .map(|a| !(0.0..=1000.0).contains(&a))
                        .unwrap_or(true)
                {
                    return Err("invalid_argument: amount must be \
                                0..1000".into());
                }
                if call == "entity.remove" {
                    // entity.despawn before gate (host-call
                    // trigger): cancel = do not queue the
                    // removal. No after here: server.rs
                    // remove_mob fires despawn after when it
                    // applies the queue, and natural-despawn
                    // before stays NOT fired (wiring text).
                    // A known-player id never applies (the
                    // applier refuses it: use player.kick),
                    // so it queues ungated and fires nothing.
                    let id = args.get("id")
                        .or_else(|| args.get("entity"))
                        .and_then(|v| v.as_i64().or_else(|| {
                            v.get("id").and_then(|i| i.as_i64())
                        }));
                    if id.map(|id| self.snapshot_is_player(id))
                        .unwrap_or(false)
                    {
                        return Ok(self.queue_action(
                            plugin_id, call, args));
                    }
                    let entity = id
                        .and_then(|id| self.entity_record(id))
                        .unwrap_or_else(|| json!({"id": id}));
                    let reason = {
                        let r = arg_s("reason");
                        if r.is_empty() {
                            "plugin".to_string()
                        } else {
                            r
                        }
                    };
                    let payload = entity_event_payload(
                        entity, json!({
                            "reason": reason,
                            "source": plugin_id}));
                    let Some(ev) = self.gate_host_event(
                        "entity.despawn", payload) else {
                        return Ok(Self::cancelled_json());
                    };
                    // Reason rewrite rides the queued action;
                    // the server.rs applier does NOT honour
                    // it yet (named in the wiring text).
                    let reason = event_outcome(
                        "entity.despawn", &ev)
                        .str_or("reason", &reason).to_string();
                    let mut a = args.clone();
                    a["reason"] = json!(reason);
                    return Ok(self.queue_action(
                        plugin_id, call, &a));
                }
                if call == "entity.spawn"
                    && args.get("ai").is_some()
                {
                    let resolved = self.resolve_ai_spec(
                        plugin_id,
                        args.get("ai").unwrap())?;
                    let mut a = args.clone();
                    a["ai_resolved"] = resolved;
                    return Ok(self.queue_action(
                        plugin_id, call, &a));
                }
                if call != "entity.heal" {
                    return Ok(self.queue_action(
                        plugin_id, call, args));
                }
                let amount = args.get("amount")
                    .and_then(|a| a.as_f64()).unwrap_or(0.0);
                let id = args.get("id").or_else(|| args.get("entity"))
                    .and_then(|v| v.as_i64().or_else(|| {
                        v.get("id").and_then(|i| i.as_i64())
                    }));
                let entity = id
                    .and_then(|id| self.entity_record(id))
                    .unwrap_or_else(|| json!({"id": id}));
                let payload = entity_event_payload(entity, json!({
                    "amount": amount, "cause": "plugin",
                    "source": plugin_id}));
                let Some(ev) = self.gate_host_event(
                    "entity.regain_health", payload) else {
                    return Ok(Self::cancelled_json());
                };
                let amount = event_outcome(
                    "entity.regain_health", &ev)
                    .f64_or("amount", amount, 0.0, 1000.0);
                let mut a = args.clone();
                a["amount"] = json!(amount);
                let mut payload = ev;
                payload["amount"] = json!(amount);
                Ok(self.queue_and_fire_after(plugin_id, call, &a,
                    "entity.regain_health", payload))
            }
            "player.get" => {
                self.player_record(args).ok_or_else(|| {
                    "not_found: player (not online / no snapshot \
                     record)".to_string()
                })
            }
            "player.health" | "player.food" | "player.xp"
            | "player.inventory" => {
                let rec = self.player_record(args).ok_or_else(|| {
                    "not_found: player (not online / no snapshot \
                     record)".to_string()
                })?;
                let field = |keys: &[&str]| keys.iter()
                    .find_map(|k| rec.get(k).cloned());
                match call {
                    "player.health" => match field(&["health"]) {
                        Some(h) => Ok(json!({
                            "health": h,
                            "max_health": field(&["max_health"])
                                .unwrap_or(json!(20)),
                        })),
                        None => Err("not_available: player record \
                                     has no health (server.rs must \
                                     include it in the snapshot)"
                            .into()),
                    },
                    "player.food" => {
                        match field(&["food", "hunger", "food_level"]) {
                            Some(f) => Ok(json!({
                                "food": f,
                                "saturation": field(&["saturation"])
                                    .unwrap_or(json!(null)),
                            })),
                            None => Err("not_available: player \
                                         record has no food/hunger \
                                         (server.rs snapshot must \
                                         include it)".into()),
                        }
                    }
                    "player.xp" => {
                        match field(&["xp_level", "level",
                                      "experience_level"]) {
                            Some(level) => Ok(json!({
                                "level": level,
                                "xp_level": level,
                                "progress": field(
                                    &["xp_progress",
                                      "experience_progress"])
                                    .unwrap_or(json!(null)),
                                "total": field(
                                    &["xp_total",
                                      "experience_total"])
                                    .unwrap_or(json!(null)),
                            })),
                            None => Err("not_available: player \
                                         record has no xp_level \
                                         (server.rs snapshot must \
                                         include it)".into()),
                        }
                    }
                    _ => match field(&["inventory"]) {
                        Some(inv) => Ok(json!({"inventory": inv})),
                        None => Err("not_available: player record \
                                     has no inventory (server.rs \
                                     snapshot must include it)"
                            .into()),
                    },
                }
            }
            "player.set_health" | "player.set_food"
            | "player.set_xp" | "player.add_xp" => {
                Self::validate_vitals_write(call, args)?;
                let (key, lo, hi) = match call {
                    "player.set_health" => ("health", 0.0, 100.0),
                    "player.set_food" => ("food", 0.0, 20.0),
                    // add_xp amount/value are XP points
                    // (negative removes XP); its level
                    // form is checked as an integer in
                    // validate_vitals_write and queues
                    // below via the same range.
                    "player.add_xp"
                        if args.get("level").is_none() =>
                        ("amount", -1_000_000.0, 1_000_000.0),
                    "player.add_xp" =>
                        ("level", -10000.0, 10000.0),
                    _ => ("level", 0.0, 10000.0),
                };
                // set_xp `total` form: the applier reads
                // total first; it used to fail here for
                // lack of level/value/amount.
                let value = if call == "player.set_xp"
                    && args.get("total").is_some()
                {
                    Some(0.0)
                } else {
                    args.get(key)
                        .or_else(|| args.get("value"))
                        .or_else(|| args.get("amount"))
                        .and_then(|v| v.as_f64())
                };
                match value {
                    Some(v) if (lo..=hi).contains(&v) => {
                        // NEXT_WAVE gates (host-call triggers):
                        // set_food -> player.food_change;
                        // add_xp amount/value -> player.exp_change
                        // (level-form add_xp is not an amount).
                        if call == "player.set_food" {
                            let saturation = args.get("saturation")
                                .and_then(|x| x.as_f64());
                            let player = self.player_record(args)
                                .unwrap_or_else(|| {
                                    args.get("player")
                                        .map(canonical_player_ref)
                                        .unwrap_or_else(
                                            || json!(null))
                                });
                            let payload = player_event_payload(
                                player, json!({
                                    "food": v,
                                    "saturation": saturation,
                                    "cause": "plugin",
                                    "source": plugin_id}));
                            let Some(ev) = self.gate_host_event(
                                "player.food_change", payload)
                            else {
                                return Ok(Self::cancelled_json());
                            };
                            let out = event_outcome(
                                "player.food_change", &ev);
                            let food = out.f64_or(
                                "food", v, 0.0, 20.0);
                            let mut a = args.clone();
                            a["food"] = json!(food);
                            let mut payload = ev;
                            payload["food"] = json!(food);
                            if let Some(sat) = saturation {
                                let sat = out.f64_or(
                                    "saturation", sat, 0.0, 20.0);
                                a["saturation"] = json!(sat);
                                payload["saturation"] = json!(sat);
                            }
                            return Ok(self.queue_and_fire_after(
                                plugin_id, call, &a,
                                "player.food_change", payload));
                        }
                        if call == "player.add_xp"
                            && args.get("level").is_none()
                        {
                            let amount = args.get("amount")
                                .or_else(|| args.get("value"))
                                .and_then(|x| x.as_i64())
                                .unwrap_or(0);
                            let player = self.player_record(args)
                                .unwrap_or_else(|| {
                                    args.get("player")
                                        .map(canonical_player_ref)
                                        .unwrap_or_else(
                                            || json!(null))
                                });
                            let payload = player_event_payload(
                                player, json!({
                                    "amount": amount,
                                    "source": plugin_id}));
                            let Some(ev) = self.gate_host_event(
                                "player.exp_change", payload)
                            else {
                                return Ok(Self::cancelled_json());
                            };
                            let amount = event_outcome(
                                "player.exp_change", &ev)
                                .i64_or("amount", amount,
                                        -1_000_000, 1_000_000);
                            let mut a = args.clone();
                            a["amount"] = json!(amount);
                            if let Some(m) = a.as_object_mut() {
                                m.remove("value");
                            }
                            let mut payload = ev;
                            payload["amount"] = json!(amount);
                            return Ok(self.queue_and_fire_after(
                                plugin_id, call, &a,
                                "player.exp_change", payload));
                        }
                        Ok(self.queue_action(plugin_id, call, args))
                    }
                    _ => Err(format!(
                        "invalid_argument: {} must be {}..{}",
                        key, lo, hi)),
                }
            }
            // -- Bedrock UI: forms / scoreboard / bossbar -------
            // Validated + queued as actions for server.rs packet
            // hooks; scoreboard/bossbar keep a plugin-set mirror
            // for readback (server remains authoritative).
            "player.send_form" => {
                // Whole args are cloned into the queued
                // action; cap like the validated writes.
                // Present-but-wrong-type fields refuse
                // instead of defaulting through `arg_s`
                // (a numeric title queued an empty one, a
                // non-array buttons queued a buttonless
                // form, a string form_id auto-allocated).
                if !args.is_object()
                    || Self::host_json_size(args) > 65_536
                {
                    return Err("invalid_argument: \
                                player.send_form needs an args \
                                object of at most 65536 bytes"
                        .into());
                }
                for key in ["type", "title", "content",
                            "button1", "button2"] {
                    if let Some(v) = args.get(key) {
                        if !v.is_string() {
                            return Err(format!(
                                "invalid_argument: \
                                 player.send_form {} must be \
                                 a string", key));
                        }
                    }
                }
                for key in ["buttons", "elements"] {
                    if let Some(v) = args.get(key) {
                        if !v.is_array() {
                            return Err(format!(
                                "invalid_argument: \
                                 player.send_form {} must be \
                                 an array", key));
                        }
                    }
                }
                if let Some(v) = args.get("form_id") {
                    if v.as_u64().is_none() {
                        return Err("invalid_argument: \
                                    player.send_form form_id \
                                    must be an unsigned integer"
                            .into());
                    }
                }
                if args.get("player").is_none() {
                    return Err("invalid_argument: player required"
                        .into());
                }
                let form_type = {
                    let t = arg_s("type");
                    if t.is_empty() { "simple".to_string() } else { t }
                };
                if !matches!(form_type.as_str(),
                             "simple" | "modal" | "custom")
                {
                    return Err(format!(
                        "invalid_argument: form type {:?} \
                         (want simple|modal|custom)", form_type));
                }
                let title = arg_s("title");
                if title.chars().count() > 200
                    || arg_s("content").chars().count() > 2000
                {
                    return Err("invalid_argument: form title/content \
                                too long".into());
                }
                let buttons = args.get("buttons")
                    .and_then(|b| b.as_array()).cloned()
                    .unwrap_or_default();
                if buttons.len() > 100 {
                    return Err("invalid_argument: form buttons \
                                > 100".into());
                }
                // Canonical buttons: only text + a
                // validated image reach the queued form.
                // The applier forwards `image` to the
                // client verbatim, so an unchecked image
                // (wrong type, unbounded data, junk keys)
                // used to ride straight into the packet.
                let mut canonical_buttons: Vec<Json> =
                    Vec::new();
                for b in &buttons {
                    let text = b.as_str().map(str::to_string)
                        .unwrap_or_else(|| s(b, "text"));
                    if text.is_empty()
                        || text.chars().count() > 512
                    {
                        return Err("invalid_argument: form button \
                                    needs text of at most 512 \
                                    characters".into());
                    }
                    let mut btn = json!({"text": text});
                    if let Some(img) = b.get("image") {
                        let ty = img.get("type")
                            .and_then(|t| t.as_str());
                        let data = img.get("data")
                            .and_then(|d| d.as_str());
                        match (ty, data) {
                            (Some(ty @ ("path" | "url")),
                             Some(data))
                                if !data.trim().is_empty()
                                    && data.chars().count()
                                        <= 1024
                                    && !data.chars().any(
                                        |c| c.is_control()) =>
                            {
                                btn["image"] = json!({
                                    "type": ty, "data": data});
                            }
                            _ => return Err(
                                "invalid_argument: form \
                                 button image must be \
                                 {type: path|url, data: \
                                 string of at most 1024 \
                                 characters}".into()),
                        }
                    }
                    canonical_buttons.push(btn);
                }
                let elements = args.get("elements")
                    .and_then(|b| b.as_array()).cloned()
                    .unwrap_or_default();
                if elements.len() > 50 {
                    return Err("invalid_argument: form elements \
                                > 50".into());
                }
                for el in &elements {
                    if !matches!(s(el, "type").as_str(),
                                 "label" | "input" | "toggle"
                                 | "slider" | "dropdown"
                                 | "step_slider")
                    {
                        return Err(format!(
                            "invalid_argument: form element type \
                             {:?} (want label|input|toggle|slider|\
                             dropdown|step_slider)", s(el, "type")));
                    }
                    // Fields server.rs copies into the
                    // client form JSON verbatim: bound the
                    // text and option lists it forwards.
                    for key in ["text", "label", "placeholder"] {
                        if let Some(v) = el.get(key) {
                            match v.as_str() {
                                Some(t) if t.chars().count()
                                    <= 512 => {}
                                _ => return Err(format!(
                                    "invalid_argument: form \
                                     element {} must be a string \
                                     of at most 512 characters",
                                    key)),
                            }
                        }
                    }
                    for key in ["min", "max", "step"] {
                        if let Some(v) = el.get(key) {
                            match v.as_f64() {
                                Some(n) if n.is_finite() => {}
                                _ => return Err(format!(
                                    "invalid_argument: form \
                                     element {} must be a finite \
                                     number", key)),
                            }
                        }
                    }
                    if let Some(v) = el.get("default") {
                        let ok = v.is_boolean()
                            || v.as_f64()
                                .map(|n| n.is_finite())
                                .unwrap_or(false)
                            || v.as_str()
                                .map(|t| t.chars().count() <= 512)
                                .unwrap_or(false);
                        if !ok {
                            return Err("invalid_argument: form \
                                        element default must be a \
                                        boolean, finite number or \
                                        string of at most 512 \
                                        characters".into());
                        }
                    }
                    for key in ["options", "steps"] {
                        if let Some(v) = el.get(key) {
                            let Some(list) = v.as_array() else {
                                return Err(format!(
                                    "invalid_argument: form \
                                     element {} must be an array",
                                    key));
                            };
                            if list.len() > 100
                                || list.iter().any(|o| {
                                    o.as_str().map(|t| {
                                        t.chars().count() > 256
                                    }).unwrap_or_else(|| {
                                        o.as_f64().map(|n| {
                                            !n.is_finite()
                                        }).unwrap_or(true)
                                    })
                                })
                            {
                                return Err(format!(
                                    "invalid_argument: form \
                                     element {} wants at most 100 \
                                     string/number options of at \
                                     most 256 characters", key));
                            }
                        }
                    }
                }
                // Responder identity is bound at send time:
                // pending_forms records who may answer and
                // handle_form_response enforces it. An
                // id-only player ref is resolved to a name
                // through the snapshot; a form whose
                // addressee cannot be named is refused here
                // instead of queued answerable by whoever
                // guesses its (sequential) form_id. The
                // name is bounded/trimmed like every other
                // player ref (an unbounded or whitespace
                // name bound a pending responder who could
                // never answer), wrong-type name/id never
                // fall back to the other field, and a
                // name+id pair the snapshot proves disagree
                // refuses. The queued action carries the
                // resolved name, so the applier sends to
                // exactly the bound responder.
                let valid_name = |n: &str| {
                    !n.trim().is_empty() && n.len() <= 64
                        && !n.chars().any(|c| c.is_control())
                };
                let name_by_id = |id: i64| {
                    self.snapshot_players.as_array()
                        .and_then(|list| list.iter().find(|pl| {
                            pl.get("id")
                                .and_then(|i| i.as_i64())
                                == Some(id)
                        }).map(|pl| s(pl, "name")))
                        .filter(|n| !n.is_empty())
                };
                let player_name = match args.get("player") {
                    Some(Json::String(n)) if valid_name(n) =>
                        n.trim().to_string(),
                    Some(Json::Number(_)) => args
                        .get("player")
                        .and_then(|p| p.as_i64())
                        .and_then(name_by_id)
                        .unwrap_or_default(),
                    Some(obj @ Json::Object(_)) => {
                        let name = match obj.get("name") {
                            None => None,
                            Some(Json::String(n))
                                if valid_name(n) =>
                                Some(n.trim().to_string()),
                            Some(Json::String(n))
                                if n.trim().is_empty() => None,
                            Some(_) => return Err(
                                "invalid_argument: \
                                 player.send_form player \
                                 name must be a string of \
                                 at most 64 bytes".into()),
                        };
                        let id = match obj.get("id") {
                            None => None,
                            Some(i) => Some(
                                i.as_i64().ok_or(
                                    "invalid_argument: \
                                     player.send_form player \
                                     id must be an integer")?),
                        };
                        match (name, id) {
                            (Some(n), Some(id)) => {
                                if let Some(resolved) =
                                    name_by_id(id)
                                {
                                    if !resolved
                                        .eq_ignore_ascii_case(&n)
                                    {
                                        return Err(format!(
                                            "invalid_argument: \
                                             player.send_form \
                                             player name {:?} \
                                             and id {} disagree \
                                             (id is {:?})",
                                            n, id, resolved));
                                    }
                                }
                                n
                            }
                            (Some(n), None) => n,
                            (None, Some(id)) => name_by_id(id)
                                .unwrap_or_default(),
                            (None, None) => String::new(),
                        }
                    }
                    _ => String::new(),
                };
                if player_name.is_empty() {
                    return Err("invalid_argument: \
                                player.send_form player must \
                                name an online player \
                                (responder identity)".into());
                }
                // Pending cap, checked before any
                // allocation so a refusal moves neither
                // the allocator nor the pending map.
                if self.pending_forms.values()
                    .filter(|(pid, _)| pid == plugin_id)
                    .count() >= MAX_PENDING_FORMS_PER_PLUGIN
                {
                    return Err(format!(
                        "invalid_argument: plugin {} already \
                         has {} pending forms (cap)",
                        plugin_id, MAX_PENDING_FORMS_PER_PLUGIN));
                }
                // A pending entry is the ownership +
                // responder binding for its form_id, so an
                // explicit id that is already pending is
                // refused, never overwritten: replacing it
                // would let another plugin (or the same one
                // naming a different player) hijack the
                // original form's response and consume-DoS
                // its addressee. Refusal leaves the original
                // entry and the allocator untouched.
                // Overflow: u64::MAX is reserved (refused
                // explicitly, never handed out automatically)
                // and every advance is checked, so the
                // allocator errors when exhausted instead of
                // wrapping around and reissuing a live id.
                let form_id = match args.get("form_id")
                    .and_then(|f| f.as_u64())
                {
                    Some(id) => {
                        if self.pending_forms.contains_key(&id) {
                            return Err(format!(
                                "invalid_argument: form_id {} \
                                 already pending", id));
                        }
                        let Some(next) = id.checked_add(1) else {
                            return Err("invalid_argument: \
                                        form_id overflow \
                                        (u64::MAX is reserved)"
                                        .into());
                        };
                        if next > self.next_form_id {
                            self.next_form_id = next;
                        }
                        id
                    }
                    None => {
                        let mut id = self.next_form_id;
                        loop {
                            let Some(next) = id.checked_add(1)
                            else {
                                return Err(
                                    "invalid_argument: form_id \
                                     space exhausted".into());
                            };
                            if !self.pending_forms
                                .contains_key(&id)
                            {
                                self.next_form_id = next;
                                break id;
                            }
                            id = next;
                        }
                    }
                };
                self.pending_forms.insert(
                    form_id,
                    (plugin_id.to_string(), player_name.clone()));
                let mut a = args.clone();
                a["player"] = json!(player_name);
                a["form_id"] = json!(form_id);
                a["form"] = json!({
                    "type": form_type,
                    "title": title,
                    "content": arg_s("content"),
                    "buttons": canonical_buttons,
                    "button1": arg_s("button1"),
                    "button2": arg_s("button2"),
                    "elements": elements,
                });
                let mut out = self.queue_action(plugin_id, call, &a);
                out["form_id"] = json!(form_id);
                Ok(out)
            }
            "scoreboard.set_objective" | "scoreboard.set_score"
            | "scoreboard.remove_score"
            | "scoreboard.remove_objective"
            | "scoreboard.clear_display" => {
                if !args.is_object()
                    || Self::host_json_size(args) > 65_536
                {
                    return Err(format!(
                        "invalid_argument: {} needs an args \
                         object of at most 65536 bytes", call));
                }
                if call == "scoreboard.clear_display" {
                    // The applier reads only `slot`
                    // (default sidebar) and ignores any
                    // objective; requiring one here refused
                    // the documented clear. Validate the
                    // slot it actually uses instead, and
                    // queue only that canonical slot.
                    let slot = match args.get("slot") {
                        None => "sidebar",
                        Some(v) => match v.as_str() {
                            Some(s @ ("sidebar" | "list"
                                      | "belowname")) => s,
                            _ => return Err(
                                "invalid_argument: scoreboard \
                                 slot (want \
                                 sidebar|list|belowname)"
                                    .into()),
                        },
                    };
                    return Ok(self.queue_action(
                        plugin_id, call,
                        &json!({"slot": slot})));
                }
                // Present-but-wrong-type entry refuses
                // instead of falling back to `player`
                // (the mirror and applier resolved that
                // fallback differently for `entry: ""`).
                if matches!(call, "scoreboard.set_score"
                            | "scoreboard.remove_score")
                    && matches!(args.get("entry"),
                                Some(v) if !v.is_string())
                {
                    return Err(format!(
                        "invalid_argument: {} entry must \
                         be a string", call));
                }
                // Canonical queued action: only the
                // resolved fields the applier reads, so
                // mirror and applier cannot disagree on
                // defaults (empty slot/display_name/entry
                // used to mirror resolved but queue raw).
                let mut queued = json!({});
                let objective = arg_s("objective");
                if objective.is_empty()
                    || objective.chars().count() > 64
                    || !objective.chars().all(|c| {
                        c.is_ascii_alphanumeric() || "._-".contains(c)
                    })
                {
                    return Err("invalid_argument: scoreboard \
                                objective name".into());
                }
                if call == "scoreboard.set_objective" {
                    for key in ["slot", "display_name"] {
                        if let Some(v) = args.get(key) {
                            if !v.is_string() {
                                return Err(format!(
                                    "invalid_argument: \
                                     scoreboard {} must be a \
                                     string", key));
                            }
                        }
                    }
                    if arg_s("display_name").chars().count()
                        > 256
                    {
                        return Err("invalid_argument: \
                                    scoreboard display_name \
                                    over 256 characters".into());
                    }
                    let is_new = self.scoreboard_state
                        ["objectives"][&objective].is_null();
                    if is_new
                        && self.scoreboard_state["objectives"]
                            .as_object()
                            .map(|o| o.len())
                            .unwrap_or(0)
                            >= MAX_SCOREBOARD_OBJECTIVES
                    {
                        return Err(format!(
                            "invalid_argument: scoreboard \
                             already has {} objectives (cap)",
                            MAX_SCOREBOARD_OBJECTIVES));
                    }
                    let slot = {
                        let sl = arg_s("slot");
                        if sl.is_empty() { "sidebar".into() } else { sl }
                    };
                    if !matches!(slot.as_str(),
                                 "sidebar" | "list" | "belowname")
                    {
                        return Err(format!(
                            "invalid_argument: scoreboard slot {:?} \
                             (want sidebar|list|belowname)", slot));
                    }
                    let display_name = {
                        let d = arg_s("display_name");
                        if d.is_empty() { objective.clone() } else { d }
                    };
                    let prev_scores = self.scoreboard_state
                        ["objectives"][&objective]["scores"].clone();
                    self.scoreboard_state["objectives"][&objective] =
                        json!({
                            "display_name": display_name,
                            "slot": slot,
                            "scores": prev_scores,
                        });
                    if self.scoreboard_state["objectives"]
                        [&objective]["scores"].is_null()
                    {
                        self.scoreboard_state["objectives"]
                            [&objective]["scores"] = json!({});
                    }
                    queued = json!({
                        "objective": objective,
                        "display_name": display_name,
                        "slot": slot,
                    });
                } else if call == "scoreboard.set_score" {
                    let entry = {
                        let e = arg_s("entry");
                        if e.is_empty() {
                            match args.get("player") {
                                Some(Json::String(n)) => n.clone(),
                                Some(obj) => s(obj, "name"),
                                _ => String::new(),
                            }
                        } else { e }
                    };
                    let score = args.get("score")
                        .and_then(|v| v.as_i64());
                    if entry.is_empty()
                        || entry.chars().count() > 128
                        || score.is_none()
                    {
                        return Err("invalid_argument: set_score \
                                    needs entry/player (at most \
                                    128 characters) and score"
                            .into());
                    }
                    // The applier casts `as i32`; a wider
                    // score truncated silently there while
                    // the mirror kept the full value.
                    let score = score.unwrap();
                    if i32::try_from(score).is_err() {
                        return Err("invalid_argument: set_score \
                                    score must fit i32".into());
                    }
                    if self.scoreboard_state["objectives"]
                        [&objective].is_null()
                    {
                        if self.scoreboard_state["objectives"]
                            .as_object()
                            .map(|o| o.len())
                            .unwrap_or(0)
                            >= MAX_SCOREBOARD_OBJECTIVES
                        {
                            return Err(format!(
                                "invalid_argument: scoreboard \
                                 already has {} objectives \
                                 (cap)",
                                MAX_SCOREBOARD_OBJECTIVES));
                        }
                        self.scoreboard_state["objectives"]
                            [&objective] = json!({
                                "display_name": objective,
                                "slot": "sidebar", "scores": {}});
                    }
                    let scores = &self.scoreboard_state
                        ["objectives"][&objective]["scores"];
                    if scores.get(&entry).is_none()
                        && scores.as_object()
                            .map(|s| s.len())
                            .unwrap_or(0)
                            >= MAX_SCORES_PER_OBJECTIVE
                    {
                        return Err(format!(
                            "invalid_argument: objective {} \
                             already has {} scores (cap)",
                            objective,
                            MAX_SCORES_PER_OBJECTIVE));
                    }
                    self.scoreboard_state["objectives"][&objective]
                        ["scores"][&entry] = json!(score);
                    queued = json!({
                        "objective": objective,
                        "entry": entry,
                        "score": score,
                    });
                } else if call == "scoreboard.remove_score" {
                    // Entry or player, mirroring the
                    // applier; an empty holder queued a
                    // no-op removal there.
                    let entry = {
                        let e = arg_s("entry");
                        if e.is_empty() {
                            match args.get("player") {
                                Some(Json::String(n)) => n.clone(),
                                Some(obj) => s(obj, "name"),
                                _ => String::new(),
                            }
                        } else { e }
                    };
                    if entry.is_empty()
                        || entry.chars().count() > 128
                    {
                        return Err("invalid_argument: \
                                    remove_score needs \
                                    entry/player (at most 128 \
                                    characters)".into());
                    }
                    if let Some(scores) = self.scoreboard_state
                        ["objectives"][&objective]["scores"]
                        .as_object_mut()
                    {
                        scores.remove(&entry);
                    }
                    queued = json!({
                        "objective": objective,
                        "entry": entry,
                    });
                } else if call == "scoreboard.remove_objective" {
                    if let Some(objs) = self.scoreboard_state
                        ["objectives"].as_object_mut()
                    {
                        objs.remove(&objective);
                    }
                    queued = json!({"objective": objective});
                }
                Ok(self.queue_action(plugin_id, call, &queued))
            }
            "scoreboard.get" => Ok(self.scoreboard_state.clone()),
            // Live bossbar surface. The mirror is scoped per
            // plugin (bars["<plugin>"]["<id>"]) exactly like
            // the server's namespaced bar keys, so two plugins
            // using the same bar id never see or clobber each
            // other; bossbar.get returns only the caller's bars
            // in the historical {"bars": {id: bar}} shape.
            // show/update merge with the previous bar: omitted
            // fields keep their old values instead of resetting
            // to full/purple/progress/broadcast. Audience,
            // visible, value/max and the leg fan-out are
            // documented on MAX_BOSSBARS_PER_PLUGIN.
            "bossbar.show" | "bossbar.create" | "bossbar.update"
            | "bossbar.hide" | "bossbar.remove"
            | "bossbar.delete" => {
                // Bounded like the other UI calls: junk
                // fields are ignored by the mirror/legs,
                // but an unbounded args object was still
                // cloned/parsed whole on every call.
                if !args.is_object()
                    || Self::host_json_size(args) > 65_536
                {
                    return Err(format!(
                        "invalid_argument: {} needs an args \
                         object of at most 65536 bytes", call));
                }
                let hiding = matches!(
                    call,
                    "bossbar.hide" | "bossbar.remove"
                        | "bossbar.delete");
                let showing = matches!(
                    call, "bossbar.show" | "bossbar.create");
                let id = match args.get("id") {
                    None | Some(Json::Null) => {
                        plugin_id.to_string()
                    }
                    Some(Json::String(i))
                        if !i.trim().is_empty() =>
                    {
                        i.trim().to_string()
                    }
                    Some(Json::String(_)) => {
                        plugin_id.to_string()
                    }
                    Some(_) => {
                        return Err(
                            "invalid_argument: bossbar id must \
                             be a string"
                                .into())
                    }
                };
                if id.chars().count() > 128
                    || id.chars().any(|c| c.is_control())
                {
                    return Err(
                        "invalid_argument: bossbar id must be \
                         1..128 chars, no control chars"
                            .into());
                }
                // Java bossbar flags with no Bedrock BossEvent
                // field here (darkening is hardcoded 0 in the
                // packet builder): refuse `true` honestly
                // instead of storing a flag nothing renders.
                for flag in [
                    "darken_screen", "darken", "create_fog",
                    "play_music",
                ] {
                    match args.get(flag) {
                        None | Some(Json::Null)
                        | Some(Json::Bool(false)) => {}
                        Some(Json::Bool(true)) => {
                            return Err(format!(
                                "not_supported: bossbar {} has \
                                 no Bedrock BossEvent equivalent \
                                 in this server",
                                flag))
                        }
                        Some(_) => {
                            return Err(format!(
                                "invalid_argument: bossbar {} \
                                 must be a boolean",
                                flag))
                        }
                    }
                }
                let prev = self.bossbar_state["bars"][plugin_id]
                    [&id]
                    .clone();
                let prev_exists = prev.is_object();
                let prev_visible = !prev_exists
                    || prev
                        .get("visible")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                let prev_audience = if prev_exists {
                    bossbar_mirror_audience(&prev)
                } else {
                    None
                };
                let prev_title = s(&prev, "title");
                let prev_frac = prev
                    .get("health")
                    .and_then(|v| v.as_f64())
                    .filter(|f| f.is_finite())
                    .unwrap_or(1.0)
                    .clamp(0.0, 1.0);
                let prev_color = {
                    let c = s(&prev, "color");
                    if c.is_empty() { "purple".into() } else { c }
                };
                let prev_overlay = {
                    let o = s(&prev, "overlay");
                    if o.is_empty() { "progress".into() } else { o }
                };
                let audience_arg = bossbar_parse_audience(
                    args, &self.snapshot_players)?;
                let mut queued: Vec<Json> = Vec::new();
                let hide_leg = |queued: &mut Vec<Json>,
                                leg: &str| {
                    queued.push(json!({
                        "action": "bossbar.hide",
                        "plugin": plugin_id,
                        "id": leg,
                    }));
                };
                if hiding {
                    match audience_arg {
                        // Full hide (no audience, or
                        // player: null): remove the bar.
                        None | Some(None) => {
                            if prev_exists {
                                if prev_visible {
                                    for (leg, _) in bossbar_legs(
                                        &id, &prev_audience)
                                    {
                                        hide_leg(
                                            &mut queued, &leg);
                                    }
                                }
                            } else {
                                // Unknown bar: queue the bare
                                // hide anyway (idempotent
                                // cleanup if the server holds a
                                // bar this mirror lost).
                                hide_leg(&mut queued, &id);
                            }
                            if let Some(bars) =
                                self.bossbar_state["bars"]
                                    [plugin_id]
                                    .as_object_mut()
                            {
                                bars.remove(&id);
                            }
                            let n = queued.len();
                            self.actions.extend(queued);
                            return Ok(json!({
                                "ok": true, "queued": n > 0,
                                "actions_queued": n, "id": id,
                                "bar": null,
                            }));
                        }
                        // Scoped hide: drop these players from
                        // the audience, keep the bar for the
                        // rest. On a broadcast bar the
                        // remaining audience is the currently
                        // online players minus the excluded
                        // ones, re-shown as targeted legs.
                        Some(Some(exclude)) => {
                            if exclude.is_empty() {
                                return Err(
                                    "invalid_argument: bossbar \
                                     hide players must name who \
                                     to hide from (omit players \
                                     to hide for everyone)"
                                        .into());
                            }
                            if !prev_exists {
                                return Err(format!(
                                    "not_found: bossbar {:?} \
                                     (plugin {})",
                                    id, plugin_id));
                            }
                            let remaining: Vec<String> =
                                match &prev_audience {
                                    Some(list) => list
                                        .iter()
                                        .filter(|n| {
                                            !exclude.iter().any(
                                                |e| {
                                                    e.eq_ignore_ascii_case(n)
                                                })
                                        })
                                        .cloned()
                                        .collect(),
                                    None => {
                                        let online: Vec<String> =
                                            self.snapshot_players
                                                .as_array()
                                                .map(|list| {
                                                    list.iter()
                                                        .map(|pl| {
                                                            s(pl, "name")
                                                        })
                                                        .filter(|n| {
                                                            !n.is_empty()
                                                        })
                                                        .collect()
                                                })
                                                .unwrap_or_default();
                                        if online.is_empty() {
                                            return Err(
                                                "not_available: \
                                                 scoped hide of a \
                                                 broadcast bossbar \
                                                 needs the online \
                                                 player snapshot"
                                                    .into());
                                        }
                                        online
                                            .into_iter()
                                            .filter(|n| {
                                                !exclude
                                                    .iter()
                                                    .any(|e| {
                                                        e.eq_ignore_ascii_case(n)
                                                    })
                                            })
                                            .collect()
                                    }
                                };
                            if prev_visible {
                                let new_legs = bossbar_legs(
                                    &id,
                                    &Some(remaining.clone()));
                                for (leg, _) in bossbar_legs(
                                    &id, &prev_audience)
                                {
                                    if !new_legs
                                        .iter()
                                        .any(|(l, _)| l == &leg)
                                    {
                                        hide_leg(
                                            &mut queued, &leg);
                                    }
                                }
                                if prev_audience.is_none() {
                                    for (leg, player) in
                                        &new_legs
                                    {
                                        queued.push(
                                            bossbar_leg_action(
                                                plugin_id,
                                                "bossbar.show",
                                                leg,
                                                player.as_deref(),
                                                &prev_title,
                                                prev_frac,
                                                &prev_color,
                                                &prev_overlay,
                                            ));
                                    }
                                }
                            }
                            let mut bar = prev.clone();
                            bar["player"] = json!(remaining
                                .first()
                                .cloned());
                            bar["players"] = json!(remaining);
                            self.bossbar_state["bars"]
                                [plugin_id][&id] = bar.clone();
                            let n = queued.len();
                            self.actions.extend(queued);
                            return Ok(json!({
                                "ok": true, "queued": n > 0,
                                "actions_queued": n, "id": id,
                                "bar": bar,
                            }));
                        }
                    }
                }
                // show / update (merge with prev).
                if !prev_exists {
                    let count = self.bossbar_state["bars"]
                        [plugin_id]
                        .as_object()
                        .map(|m| m.len())
                        .unwrap_or(0);
                    if count >= MAX_BOSSBARS_PER_PLUGIN {
                        return Err(format!(
                            "invalid_argument: bossbar limit {} \
                             bars per plugin (hide one first)",
                            MAX_BOSSBARS_PER_PLUGIN));
                    }
                }
                let title = match args
                    .get("title")
                    .or_else(|| args.get("name"))
                {
                    None | Some(Json::Null) => prev_title.clone(),
                    Some(Json::String(t)) => t.clone(),
                    Some(_) => {
                        return Err(
                            "invalid_argument: bossbar title \
                             must be a string"
                                .into())
                    }
                };
                if title.chars().count() > 256
                    || title.contains('\0')
                {
                    return Err(
                        "invalid_argument: bossbar title must \
                         be <= 256 chars"
                            .into());
                }
                // Fill: value/max (vanilla pair) wins, then
                // health/percent (0..1 or 0..100), then
                // progress (0..1 only). A non-number is
                // refused, never silently read as full.
                let prev_max = prev
                    .get("max")
                    .and_then(|v| v.as_f64())
                    .filter(|m| m.is_finite() && *m > 0.0)
                    .unwrap_or(100.0);
                let prev_value = prev
                    .get("value")
                    .and_then(|v| v.as_f64())
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .unwrap_or(prev_frac * prev_max);
                let num_arg = |key: &str|
                 -> Result<Option<f64>, String> {
                    match args.get(key) {
                        None | Some(Json::Null) => Ok(None),
                        Some(v) => v
                            .as_f64()
                            .filter(|f| f.is_finite())
                            .map(Some)
                            .ok_or_else(|| {
                                format!(
                                    "invalid_argument: bossbar \
                                     {} must be a number",
                                    key)
                            }),
                    }
                };
                let (frac, value, max) =
                    if args.get("value").is_some()
                        || args.get("max").is_some()
                    {
                        let value = num_arg("value")?
                            .unwrap_or(prev_value);
                        let max =
                            num_arg("max")?.unwrap_or(prev_max);
                        if value < 0.0 || max <= 0.0 {
                            return Err(
                                "invalid_argument: bossbar \
                                 value must be >= 0 and max \
                                 > 0"
                                    .into());
                        }
                        ((value / max).clamp(0.0, 1.0), value, max)
                    } else if let Some(raw) =
                        num_arg("health")?.or(num_arg("percent")?)
                    {
                        if !(0.0..=100.0).contains(&raw) {
                            return Err(
                                "invalid_argument: bossbar \
                                 health must be 0..1 or 0..100"
                                    .into());
                        }
                        let frac = if raw > 1.0 {
                            raw / 100.0
                        } else {
                            raw
                        };
                        (frac, frac * prev_max, prev_max)
                    } else if let Some(raw) = num_arg("progress")?
                    {
                        if !(0.0..=1.0).contains(&raw) {
                            return Err(
                                "invalid_argument: bossbar \
                                 progress must be 0..1"
                                    .into());
                        }
                        (raw, raw * prev_max, prev_max)
                    } else {
                        (prev_frac, prev_value, prev_max)
                    };
                // Colour: upstream vocab, plus Bedrock's own
                // grey/gray (BossEvent colour 0) which the
                // Java vocab has no variant for — canonical
                // queued name "grey", which the applier maps.
                let color = match args.get("color") {
                    None | Some(Json::Null) => prev_color.clone(),
                    Some(Json::String(c))
                        if c.trim().is_empty() =>
                    {
                        prev_color.clone()
                    }
                    Some(Json::String(c)) => {
                        let c = c.trim().to_lowercase();
                        if c == "grey" || c == "gray" {
                            "grey".to_string()
                        } else {
                            match bossbar_color(&c) {
                                Some(col) => {
                                    col.name().to_string()
                                }
                                None => {
                                    return Err(format!(
                                        "invalid_argument: \
                                         bossbar color {:?}",
                                        c))
                                }
                            }
                        }
                    }
                    Some(_) => {
                        return Err(
                            "invalid_argument: bossbar color \
                             must be a string"
                                .into())
                    }
                };
                let overlay = match args
                    .get("overlay")
                    .or_else(|| args.get("style"))
                {
                    None | Some(Json::Null) => {
                        prev_overlay.clone()
                    }
                    Some(Json::String(o))
                        if o.trim().is_empty() =>
                    {
                        prev_overlay.clone()
                    }
                    Some(Json::String(o)) => {
                        match bossbar_overlay(o) {
                            Some(ov) => ov.name().to_string(),
                            None => {
                                return Err(format!(
                                    "invalid_argument: bossbar \
                                     overlay {:?}",
                                    o))
                            }
                        }
                    }
                    Some(Json::Number(n)) => {
                        match n
                            .as_i64()
                            .and_then(|i| {
                                bossbar_overlay(&i.to_string())
                            }) {
                            Some(ov) => ov.name().to_string(),
                            None => {
                                return Err(format!(
                                    "invalid_argument: bossbar \
                                     overlay {}",
                                    n))
                            }
                        }
                    }
                    Some(_) => {
                        return Err(
                            "invalid_argument: bossbar overlay \
                             must be a string"
                                .into())
                    }
                };
                let visible = match args.get("visible") {
                    None | Some(Json::Null) => {
                        showing || !prev_exists || prev_visible
                    }
                    Some(Json::Bool(b)) => *b,
                    Some(_) => {
                        return Err(
                            "invalid_argument: bossbar visible \
                             must be a boolean"
                                .into())
                    }
                };
                let audience = match audience_arg {
                    Some(a) => a,
                    None => {
                        if prev_exists {
                            prev_audience.clone()
                        } else {
                            None
                        }
                    }
                };
                // Leg diff: hide legs that left the audience
                // (their clients would otherwise keep a stale
                // bar forever — the applier only packets the
                // bar's current players), show new legs,
                // update surviving legs with full state. A
                // cleared title forces hide+show: the applier
                // ignores an empty title on update.
                let title_cleared =
                    !prev_title.is_empty() && title.is_empty();
                let prev_legs = if prev_exists && prev_visible {
                    bossbar_legs(&id, &prev_audience)
                } else {
                    Vec::new()
                };
                let new_legs = if visible {
                    bossbar_legs(&id, &audience)
                } else {
                    Vec::new()
                };
                for (leg, _) in &prev_legs {
                    if title_cleared
                        || !new_legs.iter().any(|(l, _)| l == leg)
                    {
                        hide_leg(&mut queued, leg);
                    }
                }
                for (leg, player) in &new_legs {
                    let action = if title_cleared
                        || !prev_legs.iter().any(|(l, _)| l == leg)
                    {
                        "bossbar.show"
                    } else {
                        "bossbar.update"
                    };
                    queued.push(bossbar_leg_action(
                        plugin_id,
                        action,
                        leg,
                        player.as_deref(),
                        &title,
                        frac,
                        &color,
                        &overlay,
                    ));
                }
                let bar = json!({
                    "id": id.clone(),
                    "plugin": plugin_id,
                    "title": title,
                    "health": frac,
                    "value": value,
                    "max": max,
                    "color": color,
                    "overlay": overlay,
                    "visible": visible,
                    "player": audience
                        .as_ref()
                        .and_then(|names| names.first().cloned()),
                    "players": audience,
                });
                self.bossbar_state["bars"][plugin_id][&id] =
                    bar.clone();
                let n = queued.len();
                self.actions.extend(queued);
                Ok(json!({
                    "ok": true, "queued": n > 0,
                    "actions_queued": n, "id": id, "bar": bar,
                }))
            }
            "bossbar.get" | "bossbar.list" => {
                // Only the caller's own bars, historical shape;
                // optional id filters to that one bar.
                let bars = self.bossbar_state["bars"][plugin_id]
                    .clone();
                let bars = if bars.is_object() {
                    bars
                } else {
                    json!({})
                };
                // Wrong-type id used to widen to all of
                // the caller's bars; empty stays no-filter.
                let asked = Self::host_text(
                    call, args, "id", 128, false)?;
                match Some(asked.trim())
                    .filter(|i| !i.is_empty())
                {
                    Some(id) => {
                        let mut out = json!({});
                        if !bars[id].is_null() {
                            out[id] = bars[id].clone();
                        }
                        Ok(json!({"bars": out}))
                    }
                    None => Ok(json!({"bars": bars})),
                }
            }
            // -- plugin AI profiles -----------------------------
            // Register once, spawn many: the profile is data the
            // entity tick executes directly (no per-tick plugin
            // round-trip), and it runs even when the server-wide
            // mob AI toggle is off.
            "ai.goals" => Ok(json!({
                "goals": crate::entities::PLUGIN_GOAL_TYPES,
                "targets": ["players", "hostile_mobs",
                            "passive_mobs", "mobs", "all"],
            })),
            "ai.register" => {
                if !args.is_object()
                    || Self::host_json_size(args) > 65_536
                {
                    return Err("invalid_argument: ai.register \
                                needs an args object of at most \
                                65536 bytes".into());
                }
                let name = Self::host_text(
                    call, args, "name", 64, true)?;
                if !name.chars().all(|c| c.is_ascii_alphanumeric()
                    || "._-".contains(c))
                {
                    return Err("invalid_argument: ai profile \
                                name (letters, digits, . _ -)"
                        .into());
                }
                // Accept {name, goals:[…]} and {name, profile:{…}}
                // and {name, base:"zombie", add:[…]} alike.
                let profile = if args.get("base").is_some() {
                    let resolved = self.resolve_ai_spec(
                        plugin_id, args)?;
                    let pj = resolved.get("profile").cloned()
                        .unwrap_or_else(|| json!({}));
                    PluginAiProfile::from_json(&name, &pj)
                        .map_err(|e| format!(
                            "invalid_argument: ai {}", e))?
                } else {
                    let spec = args.get("profile")
                        .cloned().unwrap_or_else(|| args.clone());
                    PluginAiProfile::from_json(&name, &spec)
                        .map_err(|e| format!(
                            "invalid_argument: ai {}", e))?
                };
                let key = (plugin_id.to_string(),
                           name.to_lowercase());
                let replaced = self.ai_profiles.contains_key(&key);
                if !replaced
                    && self.ai_profiles.keys()
                        .filter(|(pid, _)| pid == plugin_id)
                        .count() >= 128
                {
                    return Err("invalid_argument: ai.register \
                                profile cap (128 per plugin)"
                        .into());
                }
                let out = profile.to_json();
                self.ai_profiles.insert(key, Arc::new(profile));
                Ok(json!({"ok": true, "replaced": replaced,
                          "profile": out}))
            }
            "ai.unregister" => {
                let name = Self::host_text(
                    call, args, "name", 64, true)?;
                let removed = self.ai_profiles.remove(&(
                    plugin_id.to_string(), name.to_lowercase()))
                    .is_some();
                Ok(json!({"ok": true, "removed": removed}))
            }
            "ai.list" => Ok(json!({
                "profiles": self.ai_profiles.iter()
                    .filter(|((pid, _), _)| pid == plugin_id)
                    .map(|(_, p)| p.to_json())
                    .collect::<Vec<_>>(),
            })),
            "ai.get" => {
                let name = Self::host_text(
                    call, args, "name", 64, true)?;
                match self.ai_profile(plugin_id, &name) {
                    Some(p) => Ok(p.to_json()),
                    None => Err(format!(
                        "not_found: ai profile {:?}", name)),
                }
            }
            "entity.set_ai" => {
                Self::validate_vitals_write(call, args)?;
                let spec = args.get("ai").cloned()
                    .unwrap_or_else(|| json!("own"));
                let resolved = self.resolve_ai_spec(
                    plugin_id, &spec)?;
                let mut a = args.clone();
                a["ai_resolved"] = resolved;
                Ok(self.queue_action(plugin_id, call, &a))
            }
            // -- per-player sidebar (one call, diffed server-side)
            "ui.sidebar" => {
                if !args.is_object()
                    || Self::host_json_size(args) > 65_536
                    || args.get("player").is_none()
                {
                    return Err("invalid_argument: ui.sidebar \
                                needs player, title, lines[]"
                        .into());
                }
                let title = Self::host_text(
                    call, args, "title", 256, false)?;
                let lines_v = args.get("lines")
                    .and_then(|l| l.as_array())
                    .ok_or("invalid_argument: ui.sidebar \
                            lines must be an array")?;
                if lines_v.len() > 15 {
                    return Err("invalid_argument: ui.sidebar \
                                lines > 15 (Bedrock sidebar cap)"
                        .into());
                }
                let mut lines: Vec<String> = Vec::new();
                for l in lines_v {
                    match l.as_str() {
                        Some(s) if s.chars().count() <= 256 =>
                            lines.push(s.to_string()),
                        _ => return Err(
                            "invalid_argument: ui.sidebar line \
                             must be a string of at most 256 \
                             characters".into()),
                    }
                }
                let player_key = match args.get("player") {
                    Some(Json::String(n)) => n.clone(),
                    Some(v) => s(v, "name"),
                    None => String::new(),
                };
                if !player_key.is_empty() {
                    self.sidebar_state[plugin_id][&player_key] =
                        json!({"title": title, "lines": lines});
                }
                let mut a = args.clone();
                a["title"] = json!(title);
                a["lines"] = json!(lines);
                Ok(self.queue_action(plugin_id, call, &a))
            }
            "ui.clear_sidebar" => {
                if args.get("player").is_none() {
                    return Err("invalid_argument: \
                                ui.clear_sidebar needs player"
                        .into());
                }
                let player_key = match args.get("player") {
                    Some(Json::String(n)) => n.clone(),
                    Some(v) => s(v, "name"),
                    None => String::new(),
                };
                if let Some(players) = self.sidebar_state
                    [plugin_id].as_object_mut()
                {
                    players.remove(&player_key);
                }
                Ok(self.queue_action(plugin_id, call, args))
            }
            "ui.get_sidebar" => Ok(
                self.sidebar_state[plugin_id].clone()),
            // -- custom JSON UI data channel + toast -------------
            // Bedrock renders custom screens from a resource
            // pack's JSON UI; the server-side channel every such
            // pack binds to is the title/actionbar text. We send
            // a namespaced, versioned payload there (see
            // examples/plugins/showcase-python/ui-pack) — without
            // the pack the client shows nothing extra, with it
            // the pack's screen renders `data`.
            "ui.custom" | "ui.clear_custom" => {
                if args.get("player").is_none() {
                    return Err(format!(
                        "invalid_argument: {} needs player", call));
                }
                if call == "ui.custom" {
                    let screen = Self::host_text(
                        call, args, "screen", 64, true)?;
                    if !screen.chars().all(|c|
                        c.is_ascii_alphanumeric()
                        || "._-".contains(c))
                    {
                        return Err("invalid_argument: ui.custom \
                                    screen name".into());
                    }
                    let data = args.get("data")
                        .cloned().unwrap_or_else(|| json!({}));
                    if Self::host_json_size(&data) > 4096 {
                        return Err("invalid_argument: ui.custom \
                                    data over 4096 bytes".into());
                    }
                    let mut a = args.clone();
                    a["screen"] = json!(screen);
                    a["data"] = data;
                    Ok(self.queue_action(plugin_id, call, &a))
                } else {
                    Ok(self.queue_action(plugin_id, call, args))
                }
            }
            "player.send_toast" => {
                if args.get("player").is_none() {
                    return Err("invalid_argument: \
                                player.send_toast needs player"
                        .into());
                }
                let title = Self::host_text(
                    call, args, "title", 128, false)?;
                let message = Self::host_text(
                    call, args, "message", 512, false)?;
                let mut a = args.clone();
                a["title"] = json!(title);
                a["message"] = json!(message);
                Ok(self.queue_action(plugin_id, call, &a))
            }
            // -- catalog / introspection (072) -------------------
            "events.list" => {
                // Wrong-type category used to widen to the
                // whole catalog; empty stays no-filter.
                let cat = Self::host_text(
                    call, args, "category", 64, false)?;
                Ok(event_catalog_json(
                    if cat.is_empty() { None } else { Some(&cat) }))
            }
            "events.counts" => Ok(event_counts_json()),
            "events.info" => {
                // Missing/wrong-type/unbounded event used
                // to answer as a custom event (echoing the
                // unbounded name back).
                let name = normalize_event_name(
                    &Self::host_text(
                        call, args, "event", 128, true)?);
                match event_def(&name) {
                    Some(def) => Ok(event_def_json(def)),
                    None => Ok(json!({
                        "name": name, "builtin": false,
                        "note": "custom event: fires only via \
                                 events.fire_custom; see \
                                 events.list for builtin events"})),
                }
            }
            "plugin.list" => Ok(Json::Array(self.plugins.iter()
                .map(|p| json!({
                    "id": p.manifest.id, "name": p.manifest.name,
                    "version": p.manifest.version,
                    "runtime": p.manifest.runtime_kind,
                    "state": format!("{:?}", p.state).to_lowercase(),
                    "listeners": self.listeners.iter()
                        .filter(|l| l.plugin_id == p.manifest.id)
                        .map(|l| json!({
                            "event": l.event, "phase": l.phase,
                            "priority": priority_name(l.priority),
                            "ignore_cancelled": l.ignore_cancelled,
                        })).collect::<Vec<_>>(),
                    "commands": p.manifest.commands.iter()
                        .map(|c| c.name.clone()).collect::<Vec<_>>(),
                })).collect())),
            "scheduler.list" => Ok(Json::Array(self.tasks.iter()
                .filter(|t| t.plugin_id == plugin_id)
                .map(|t| json!({
                    "task_id": t.id, "name": t.name,
                    "due_tick": if t.due_tick == u64::MAX {
                        json!(null)
                    } else {
                        json!(t.due_tick)
                    },
                    "period_ticks": t.period_ticks,
                    "period_ms": t.async_period_ms,
                    "async": t.due_tick == u64::MAX,
                })).collect())),
            "scheduler.cancel_all" => {
                let mut n = 0;
                for t in self.tasks.iter()
                    .filter(|t| t.plugin_id == plugin_id)
                {
                    t.cancelled.store(true, Ordering::SeqCst);
                    n += 1;
                }
                self.tasks.retain(|t| t.plugin_id != plugin_id);
                Ok(json!({"ok": true, "cancelled": n}))
            }
            "permissions.list" => Ok(json!({
                "defaults": self.perm_defaults.iter()
                    .map(|(node, (default, children))| json!({
                        "node": node, "default": default,
                        "children": children}))
                    .collect::<Vec<_>>(),
                "grants": self.grants.iter()
                    .map(|(player, nodes)| json!({
                        "player": player,
                        "nodes": nodes.iter().collect::<Vec<_>>()}))
                    .collect::<Vec<_>>(),
            })),
            "kv.list" => {
                let idx = self.plugin_index(plugin_id)
                    .ok_or("unknown plugin")?;
                Ok(json!({
                    "keys": self.plugins[idx].kv.keys()
                        .cloned().collect::<Vec<_>>(),
                    "values": Json::Object(
                        self.plugins[idx].kv.clone()),
                }))
            }
            "world.get_biome" => {
                let pos = args.get("position").cloned()
                    .unwrap_or_else(|| args.clone());
                let (Some(x), Some(z)) = (
                    pos.get("x").and_then(|v| v.as_i64()),
                    pos.get("z").and_then(|v| v.as_i64()),
                ) else {
                    return Err("invalid_argument: world.get_biome \
                                needs x, z".into());
                };
                let dim = Self::read_dimension(call, args)?
                    .unwrap_or(0);
                if !(-30_000_000..=30_000_000).contains(&x)
                    || !(-30_000_000..=30_000_000).contains(&z)
                {
                    return Err(format!(
                        "invalid_argument: biome position \
                         ({}, {}) out of range", x, z));
                }
                // Callback (live) first, snapshot second,
                // not_available last — mirroring world.get_block.
                if let Some(cb) = &self.host_callbacks.get_biome {
                    if let Some(rec) = cb(dim as i32, x as i32,
                                          z as i32)
                    {
                        return Ok(rec);
                    }
                }
                // Feed keys are chunk coords (biome_snapshot_key);
                // callers pass block coords. No exact block-coord
                // fallback: "dim:x,z" collides with another
                // chunk's key (block 1,0 vs chunk 1,0), so it
                // would answer with a neighbouring chunk's biome.
                let key = biome_snapshot_key(dim, x, z);
                match self.snapshot_world.get("biomes")
                    .and_then(|b| b.get(&key))
                {
                    Some(biome) => Ok(json!({
                        "biome": biome,
                        "position": {"x": x, "z": z},
                        "dimension": dim})),
                    None => Err("not_available: world.get_biome \
                                 needs a host callback \
                                 (set_host_callbacks) or biome \
                                 data in the world snapshot \
                                 from server.rs".into()),
                }
            }
            "player.effects" => {
                let rec = self.player_record(args).ok_or_else(|| {
                    "not_found: player (not online / no snapshot \
                     record)".to_string()
                })?;
                match rec.get("effects") {
                    Some(effects) => Ok(json!({"effects": effects})),
                    None => Err("not_available: player record has \
                                 no effects (server.rs snapshot \
                                 must include it)".into()),
                }
            }
            // -- validated queued writes (072) -------------------
            // Same contract as the original write set: validate
            // here, queue an action, server.rs applies it after
            // dispatch (wiring per action in docs/PLUGINS.md).
            "player.send_actionbar" | "player.set_velocity"
            | "player.add_effect" | "player.remove_effect"
            | "player.clear_effects" | "player.set_saturation"
            | "player.clear_inventory" | "player.set_op"
            | "player.close_form"
            | "inventory.set_item" | "inventory.clear"
            | "inventory.remove_item"
            | "entity.teleport" | "entity.set_health"
            | "entity.set_velocity" | "entity.add_effect"
            | "entity.remove_effect" | "entity.set_name"
            | "world.drop_item" | "world.create_explosion"
            | "world.strike_lightning" | "world.play_sound"
            | "world.spawn_particle"
            | "server.save" | "server.shutdown" | "server.set_motd"
            | "scoreboard.team_create" | "scoreboard.team_remove"
            | "scoreboard.team_add_member"
            | "scoreboard.team_remove_member" => {
                // Bounds + wrong-type refusal first
                // (validate_validated_write); the per-call
                // checks below stay as the second layer.
                // Refused calls queue/fire nothing.
                Self::validate_validated_write(call, args)?;
                let need_player = call.starts_with("player.")
                    || call.starts_with("inventory.");
                if need_player && args.get("player").is_none() {
                    return Err("invalid_argument: player required"
                        .into());
                }
                if call.starts_with("entity.")
                    && args.get("id").is_none()
                    && args.get("entity").is_none()
                {
                    return Err("invalid_argument: entity id \
                                required".into());
                }
                match call {
                    "player.send_actionbar"
                        if arg_s("message").is_empty() =>
                    {
                        return Err("invalid_argument: message \
                                    required".into());
                    }
                    "player.add_effect" | "entity.add_effect" => {
                        if arg_s("effect").is_empty() {
                            return Err("invalid_argument: effect \
                                        required".into());
                        }
                        if let Some(d) = args.get("duration")
                            .and_then(|d| d.as_i64())
                        {
                            if !(0..=1_000_000).contains(&d) {
                                return Err("invalid_argument: \
                                            duration ticks \
                                            0..1000000".into());
                            }
                        }
                        if let Some(a) = args.get("amplifier")
                            .and_then(|d| d.as_i64())
                        {
                            if !(0..=255).contains(&a) {
                                return Err("invalid_argument: \
                                            amplifier 0..255".into());
                            }
                        }
                    }
                    "player.remove_effect"
                    | "entity.remove_effect"
                        if arg_s("effect").is_empty() =>
                    {
                        return Err("invalid_argument: effect \
                                    required".into());
                    }
                    "player.set_velocity" | "entity.set_velocity" => {
                        let v = args.get("velocity")
                            .cloned().unwrap_or_else(|| json!({}));
                        for axis in ["x", "y", "z"] {
                            match v.get(axis).and_then(|n| n.as_f64())
                            {
                                Some(n) if n.is_finite()
                                    && n.abs() <= 100.0 => {}
                                _ => return Err(format!(
                                    "invalid_argument: velocity.{} \
                                     must be a number -100..100",
                                    axis)),
                            }
                        }
                    }
                    "player.set_saturation" => {
                        match args.get("saturation")
                            .or_else(|| args.get("value"))
                            .and_then(|v| v.as_f64())
                        {
                            Some(v) if (0.0..=20.0).contains(&v) => {}
                            _ => return Err("invalid_argument: \
                                             saturation 0..20"
                                             .into()),
                        }
                    }
                    "inventory.set_item" => {
                        if args.get("slot")
                            .and_then(|s| s.as_i64())
                            .map(|s| !(0..=200).contains(&s))
                            .unwrap_or(true)
                        {
                            return Err("invalid_argument: slot \
                                        0..200 required".into());
                        }
                    }
                    "inventory.remove_item" | "world.drop_item"
                        if arg_s("item").is_empty() =>
                    {
                        return Err("invalid_argument: item \
                                    required".into());
                    }
                    "entity.set_health" => {
                        match args.get("health")
                            .or_else(|| args.get("value"))
                            .and_then(|v| v.as_f64())
                        {
                            Some(v) if (0.0..=10000.0).contains(&v) =>
                                {}
                            _ => return Err("invalid_argument: \
                                             health 0..10000"
                                             .into()),
                        }
                    }
                    "world.create_explosion" => {
                        match args.get("radius")
                            .and_then(|v| v.as_f64())
                        {
                            Some(r) if (0.0..=64.0).contains(&r) => {}
                            _ => return Err("invalid_argument: \
                                             radius 0..64 required"
                                             .into()),
                        }
                        if args.get("position").is_none() {
                            return Err("invalid_argument: position \
                                        required".into());
                        }
                    }
                    "world.play_sound" if arg_s("sound").is_empty() =>
                    {
                        return Err("invalid_argument: sound \
                                    required".into());
                    }
                    "world.spawn_particle"
                        if arg_s("particle").is_empty() =>
                    {
                        return Err("invalid_argument: particle \
                                    required".into());
                    }
                    "server.set_motd" if arg_s("motd").is_empty() => {
                        return Err("invalid_argument: motd \
                                    required".into());
                    }
                    c if c.starts_with("scoreboard.team_")
                        && arg_s("team").is_empty() =>
                    {
                        return Err("invalid_argument: team \
                                    required".into());
                    }
                    _ => {}
                }
                // Item actions carrying `nbt` get it
                // validated/normalised through
                // velors_core::json_nbt before queueing
                // (refused, never silently dropped).
                let args = if matches!(call,
                    "inventory.set_item" | "world.drop_item")
                {
                    normalize_nbt_arg(args)?
                } else {
                    args.clone()
                };
                Ok(self.queue_validated_action(
                    plugin_id, call, &args))
            }
            // -- 072-wave2-C reads + animation writes -------------
            "server.tps" => {
                // Snapshot-fed (server snapshot tick/tps/mspt);
                // honest not_available until server.rs feeds
                // tps/mspt alongside tick.
                let info = self.world_info();
                match (self.snapshot_server.get("tps"),
                       self.snapshot_server.get("mspt")) {
                    (Some(tps), Some(mspt)) => Ok(json!({
                        "tps": tps, "mspt": mspt,
                        "tick": info.get("tick").cloned()
                            .unwrap_or(json!(null)),
                    })),
                    _ => Err("not_available: server.tps needs \
                              tps/mspt in the server snapshot \
                              from server.rs".into()),
                }
            }
            "world.list_chunks" => {
                // From a `chunks` feed when present, else the
                // biome feed's keys (chunks around players).
                if let Some(chunks) =
                    self.snapshot_world.get("chunks")
                {
                    return Ok(json!({"chunks": chunks}));
                }
                match self.snapshot_world.get("biomes")
                    .and_then(|b| b.as_object())
                {
                    Some(biomes) => Ok(json!({"chunks":
                        biomes.keys().cloned()
                            .collect::<Vec<_>>()})),
                    None => Err("not_available: world.list_chunks \
                                 needs a chunks/biomes feed in \
                                 the world snapshot".into()),
                }
            }
            "player.pose" | "entity.effects" => {
                // Snapshot-fed pose/effects (player record
                // `pose`/`effects`, entity record `effects`).
                let rec = if call == "player.pose" {
                    self.player_record(args)
                } else {
                    // Same strict ref as entity.get: a
                    // record form used to read as missing,
                    // a wrong-type id as not_found.
                    Self::entity_ref_id(call, args)?
                        .and_then(|id| self.entity_record(id))
                };
                let rec = rec.ok_or_else(|| {
                    "not_found: no snapshot record".to_string()
                })?;
                let field = if call == "player.pose" {
                    "pose"
                } else {
                    "effects"
                };
                match rec.get(field) {
                    Some(v) => Ok(json!({field: v})),
                    None => Err(format!(
                        "not_available: record has no {} \
                         (server.rs snapshot must include it)",
                        field)),
                }
            }
            // Bedrock /playanimation (wiki W110) as a host call:
            // validate here, queue, server.rs applier sends
            // Animate (swing/crit/…) or AnimateEntity 0x9E for a
            // named addon animation. Unknown names are refused,
            // never queued as a silent no-op.
            "player.play_animation" | "entity.play_animation"
            | "world.stop_sound" | "player.stop_sound" => {
                // Bounds + wrong-type refusal first
                // (validate_animation_write); the
                // known_animation check below stays as
                // the second layer. Refused calls
                // queue/fire nothing.
                Self::validate_animation_write(call, args)?;
                if call.ends_with("play_animation") {
                    let name = arg_s("animation");
                    if !known_animation(&name) {
                        return Err(format!(
                            "invalid_argument: unknown animation \
                             {:?} (swing|crit|wake|row_left|\
                             row_right, a catalog name, or a \
                             namespaced addon animation)",
                            name));
                    }
                } else if arg_s("sound").is_empty() {
                    return Err("invalid_argument: sound \
                                required".into());
                }
                if call == "player.play_animation" {
                    // player.animation before gate (host-call
                    // trigger; server.rs swing/animate packet
                    // path already fires before, the queued
                    // applier does not): cancel = do not
                    // queue, animation rewrite honoured only
                    // when revalidated known. After phase
                    // stays NOT fired (wiring text).
                    // entity.play_animation has no catalog
                    // event and queues ungated below.
                    let name = arg_s("animation");
                    let player = self.player_record(args)
                        .unwrap_or_else(|| args.get("player")
                            .map(canonical_player_ref)
                            .unwrap_or_else(|| json!(null)));
                    let payload = player_event_payload(
                        player, json!({
                            "animation": name,
                            "source": plugin_id}));
                    let Some(ev) = self.gate_host_event(
                        "player.animation", payload) else {
                        return Ok(Self::cancelled_json());
                    };
                    let rewritten = event_outcome(
                        "player.animation", &ev)
                        .str_or("animation", &name).to_string();
                    let mut a = args.clone();
                    if known_animation(&rewritten) {
                        a["animation"] = json!(rewritten);
                    }
                    return Ok(self.queue_action(
                        plugin_id, call, &a));
                }
                Ok(self.queue_action(plugin_id, call, args))
            }
            "services.list" => {
                let list: Vec<Json> = self.services.iter()
                    .map(|(name, svc)| json!({
                        "name": name, "plugin": svc.plugin_id,
                        "version": svc.version,
                        "priority": svc.priority,
                    })).collect();
                Ok(json!(list))
            }
            "services.get" | "services.exists" => {
                let name = Self::host_text(
                    call, args, "name", 128, true)?;
                match self.services.get(&name) {
                    Some(svc) => Ok(json!({
                        "exists": true, "name": name,
                        "plugin": svc.plugin_id,
                        "version": svc.version,
                        "priority": svc.priority})),
                    None => Ok(json!({"exists": false,
                                      "name": name})),
                }
            }
            "services.unregister" => {
                let name = Self::host_text(
                    call, args, "name", 128, true)?;
                match self.services.get(&name) {
                    Some(svc) if svc.plugin_id != plugin_id => Err(
                        "permission_denied: services.unregister                          only the owning plugin may unregister"
                            .into()),
                    Some(_) => {
                        self.services.remove(&name);
                        self.fire_after("service.unregister",
                            json!({"service": name,
                                   "plugin": plugin_id}));
                        Ok(json!({"ok": true}))
                    }
                    None => Ok(json!({"ok": false,
                                      "exists": false})),
                }
            }
            "scheduler.get" => {
                let id = Self::host_u64(call, args, "task_id")?
                    .ok_or("invalid_argument: scheduler.get                             needs task_id")?;
                match self.tasks.iter().find(|t|
                    t.id == id && t.plugin_id == plugin_id)
                {
                    Some(t) => Ok(json!({
                        "exists": true, "task_id": t.id,
                        "name": t.name,
                        "due_tick": if t.due_tick == u64::MAX {
                            json!(null)
                        } else { json!(t.due_tick) },
                        "period_ticks": t.period_ticks,
                        "period_ms": t.async_period_ms,
                        "async": t.due_tick == u64::MAX})),
                    None => Ok(json!({"exists": false,
                                      "task_id": id})),
                }
            }
            "plugin.get" => {
                let id = Self::host_text(
                    call, args, "id", 128, true)?;
                match self.plugins.iter()
                    .find(|p| p.manifest.id == id
                        || p.manifest.name == id)
                {
                    Some(p) => Ok(json!({
                        "exists": true, "id": p.manifest.id,
                        "name": p.manifest.name,
                        "version": p.manifest.version,
                        "runtime": p.manifest.runtime_kind,
                        "state": format!("{:?}", p.state)
                            .to_lowercase(),
                        "commands": p.manifest.commands.iter()
                            .map(|c| c.name.clone())
                            .collect::<Vec<_>>()})),
                    None => Ok(json!({"exists": false,
                                      "id": id})),
                }
            }
            other => Err(format!(
                "unknown host call {:?} (see docs/PLUGINS.md host API)",
                other)),
        }
    }

    // -- /plugins command ------------------------------------------------------

    pub fn plugins_command(&mut self, args: &[&str]) -> String {
        match args.first().copied().unwrap_or("list") {
            "list" | "" => {
                if self.plugins.is_empty() {
                    return "No plugins loaded (plugins/ is empty or \
                            plugins-enabled=false). See docs/PLUGINS.md."
                        .into();
                }
                let mut lines = vec![format!(
                    "Plugins ({}):", self.plugins.len())];
                for p in &self.plugins {
                    lines.push(format!(
                        "  {} {} v{} [{}] {}",
                        match p.state {
                            PluginState::Enabled => "§a●",
                            PluginState::Failed => "§c●",
                            _ => "§7●",
                        },
                        p.manifest.id, p.manifest.version,
                        p.manifest.runtime_kind,
                        match p.state {
                            PluginState::Enabled => "enabled",
                            PluginState::Loaded => "loaded",
                            PluginState::Disabled => "disabled",
                            PluginState::Failed => "failed",
                        }));
                }
                lines.join("\n")
            }
            "info" => {
                let Some(id) = args.get(1) else {
                    return "Usage: /plugins info <id>".into();
                };
                match self.plugin_index(id) {
                    Some(idx) => {
                        let p = &self.plugins[idx];
                        format!(
                            "{} v{} ({}) by {}\n{}\nstate: {:?}, \
                             listeners: {}, commands: {}, tasks: {}\n\
                             deadline: {} ms, handler calls: {}, \
                             avg: {} us, max: {} us, overruns: {}, \
                             strikes: {}/{}\ncapabilities: {}{}",
                            p.manifest.name, p.manifest.version,
                            p.manifest.runtime_kind,
                            if p.manifest.authors.is_empty() {
                                "unknown".into()
                            } else {
                                p.manifest.authors.join(", ")
                            },
                            p.manifest.description, p.state,
                            self.listeners.iter()
                                .filter(|l| l.plugin_id == *id).count(),
                            p.manifest.commands.len(),
                            self.tasks.iter()
                                .filter(|t| t.plugin_id == *id).count(),
                            p.manifest.deadline_ms, p.stats.calls,
                            if p.stats.calls > 0 {
                                p.stats.total_us / p.stats.calls
                            } else { 0 },
                            p.stats.max_us, p.stats.overruns,
                            p.strikes, MAX_STRIKES,
                            match &p.manifest.capabilities {
                                Some(caps) => caps.join(", "),
                                None => "legacy unrestricted \
                                         (no [capabilities])".into(),
                            },
                            if p.last_error.is_empty() {
                                String::new()
                            } else {
                                format!("\nlast error: {}", p.last_error)
                            })
                    }
                    None => format!("Unknown plugin {}", id),
                }
            }
            "enable" => match args.get(1) {
                Some(id) => match self.enable(id) {
                    Ok(()) => format!("Enabled {}", id),
                    Err(e) => format!("Enable {}: {}", id, e),
                },
                None => "Usage: /plugins enable <id>".into(),
            },
            "disable" => match args.get(1) {
                Some(id) => match self.disable(id) {
                    Ok(()) => format!("Disabled {}", id),
                    Err(e) => format!("Disable {}: {}", id, e),
                },
                None => "Usage: /plugins disable <id>".into(),
            },
            "reload" => self.reload(args.get(1).copied()),
            "events" => {
                let cat = args.get(1).copied();
                let mut lines = vec![format!(
                    "Builtin events ({} total, {} wired in \
                     server.rs/plugins.rs; rest fire once their \
                     wiring in docs/PLUGINS.md lands):",
                    EVENT_CATALOG.len(),
                    EVENT_CATALOG.iter().filter(|e| e.wired).count())];
                for e in EVENT_CATALOG.iter()
                    .filter(|e| cat.map(|c| e.category == c)
                        .unwrap_or(true))
                {
                    lines.push(format!(
                        "  {} [{}]{} {}{}",
                        e.name, e.phases,
                        if e.cancellable { " cancellable" } else { "" },
                        if e.wired {
                            // wired:before / wired:after /
                            // wired:before|after (BH lane19)
                            format!("wired:{}", wired_phases(e.name))
                        } else { "NOT WIRED".to_string() },
                        if e.mutable.is_empty() {
                            String::new()
                        } else {
                            format!(" mutable: {}", e.mutable.join(","))
                        }));
                }
                lines.join("\n")
            }
            other => format!(
                "Unknown /plugins action {:?}. Usage: /plugins \
                 [list|info <id>|enable <id>|disable <id>|\
                 reload [id]|events [category]]",
                other),
        }
    }
}


/// Is `name` a play_animation name this file will queue?
/// Animate actions, a catalog name, or a namespaced addon
/// animation; anything else is refused, never queued as a
/// silent no-op. Also revalidates a `player.animation`
/// before-handler rewrite, so a handler cannot smuggle an
/// unknown animation past the host-call validation.
fn known_animation(name: &str) -> bool {
    matches!(name,
        "swing" | "swing_arm" | "stop_sleep" | "wake"
        | "critical_hit" | "crit" | "magic_critical_hit"
        | "row_left" | "row_right")
        || crate::animations::catalog_lookup(name).is_some()
        || ((name.contains(':')
            || name.starts_with("animation."))
            && name.len() <= 128
            && name.chars().all(|c| {
                c.is_ascii_alphanumeric()
                    || matches!(c, '_' | ':' | '.' | '/' | '-')
            }))
}

/// Capability a host call needs, if any. `None` = always allowed
/// (log, stats, platform info, custom events).
pub(crate) fn required_capability(call: &str) -> Option<&'static str> {
    Some(match call {
        "world.get_block" | "world.get_time" | "world.time"
        | "world.get_spawn" | "world.get_weather" | "world.weather"
        | "world.get_biome" | "world.list_chunks"
        | "worlds.list" | "worlds.get" | "worlds.info" =>
            "world.read",
        "world.set_block" | "world.set_spawn" | "world.set_time"
        | "world.set_weather" | "world.drop_item"
        | "world.create_explosion" | "world.strike_lightning"
        | "world.play_sound" | "world.spawn_particle"
        | "world.stop_sound"
        | "worlds.create" | "worlds.load" | "worlds.unload"
        | "worlds.delete" | "worlds.clone" | "worlds.set"
        | "worlds.import" | "worlds.import_main" =>
            "world.write",
        "entity.get" | "entity.list" | "entity.effects"
        | "ai.list" | "ai.get" | "ai.goals" => "entity.read",
        "ai.register" | "ai.unregister" | "entity.set_ai" =>
            "entity.ai",
        "entity.spawn" | "entity.remove" | "entity.damage"
        | "entity.heal" | "entity.teleport"
        | "entity.set_health" | "entity.set_velocity"
        | "entity.add_effect" | "entity.remove_effect"
        | "entity.set_name" | "entity.play_animation" =>
            "entity.write",
        "players.list" | "player.get" | "player.health"
        | "player.food" | "player.xp" | "player.inventory"
        | "player.effects" | "player.pose"
        | "player.has_permission" => "player.read",
        "player.kick" | "player.teleport" | "player.give"
        | "player.set_gamemode" | "player.set_health"
        | "player.set_food" | "player.set_xp"
        | "player.add_xp" | "player.set_velocity"
        | "player.add_effect" | "player.remove_effect"
        | "player.clear_effects" | "player.set_saturation"
        | "player.clear_inventory"
        | "inventory.set_item" | "inventory.clear"
        | "inventory.remove_item" | "player.play_animation"
        | "player.stop_sound" | "worlds.teleport" =>
            "player.write",
        "broadcast" | "player.send_message"
        | "player.send_title" | "player.send_actionbar" =>
            "chat.send",
        "player.send_form" | "player.close_form" => "ui.forms",
        "scoreboard.set_objective" | "scoreboard.set_score"
        | "scoreboard.remove_score"
        | "scoreboard.remove_objective"
        | "scoreboard.clear_display" | "scoreboard.get"
        | "scoreboard.team_create" | "scoreboard.team_remove"
        | "scoreboard.team_add_member"
        | "scoreboard.team_remove_member" =>
            "ui.scoreboard",
        "ui.sidebar" | "ui.clear_sidebar" | "ui.get_sidebar" =>
            "ui.scoreboard",
        "ui.custom" | "ui.clear_custom" | "player.send_toast" =>
            "ui.custom",
        "bossbar.show" | "bossbar.create" | "bossbar.update"
        | "bossbar.hide" | "bossbar.remove" | "bossbar.delete"
        | "bossbar.get" | "bossbar.list" => "ui.bossbar",
        "command.dispatch" | "server.save" | "server.shutdown"
        | "server.set_motd" => "command.dispatch",
        "permissions.grant" | "permissions.revoke"
        | "permissions.list" | "player.set_op" =>
            "permissions.admin",
        "services.register" | "services.call"
        | "services.list" | "services.get"
        | "services.exists" | "services.unregister" =>
            "services",
        "scheduler.run_later" | "scheduler.run_timer"
        | "scheduler.run_async_later"
        | "scheduler.run_async_timer"
        | "scheduler.cancel" | "scheduler.cancel_all"
        | "scheduler.list" | "scheduler.get" =>
            "scheduler",
        "kv.get" | "kv.set" | "kv.delete" | "kv.list"
        | "kv.has" | "kv.clear"
        | "data.json_to_nbt" | "data.snbt_to_json" => "kv",
        "config.get" => "config",
        "data_dir" | "files.read" | "files.write"
        | "files.list" | "files.exists"
        | "files.delete" => "filesystem.data",
        _ => return None,
    })
}

/// The server console as a command sender (op, not a player).
pub fn console_sender() -> Json {
    json!({
        "id": 0, "name": "CONSOLE", "uuid": "", "op": true,
        "console": true, "gamemode": -1, "dimension": 0,
        "position": {"x": 0, "y": 0, "z": 0}, "health": 20,
    })
}

pub fn is_console_sender(sender: &Json) -> bool {
    sender.get("console").and_then(|c| c.as_bool()).unwrap_or(false)
}

fn command_usage(cmd: &PluginCommand) -> String {
    if !cmd.usage.is_empty() {
        return cmd.usage.clone();
    }
    let mut out = format!("/{}", cmd.name);
    for (name, ty, optional) in &cmd.params {
        if *optional {
            out += &format!(" [{}:{}]", name, ty);
        } else {
            out += &format!(" <{}:{}>", name, ty);
        }
    }
    out
}

/// Split a command line into tokens, honouring double quotes so
/// a player name with a space stays one argument:
/// `givemoney "Zahra 00" 10000` -> [givemoney, Zahra 00, 10000].
/// Inside quotes `\"` and `\\` are escapes; an unterminated
/// quote takes the rest of the line as one token.
pub fn split_command_args(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut has_token = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => { in_quotes = !in_quotes; has_token = true; }
            '\\' if in_quotes
                && matches!(chars.peek(), Some('"' | '\\')) => {
                cur.push(chars.next().unwrap());
                has_token = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_token {
                    out.push(std::mem::take(&mut cur));
                    has_token = false;
                }
            }
            c => { cur.push(c); has_token = true; }
        }
    }
    if has_token { out.push(cur); }
    out
}

/// Parse raw command tokens against a command's declared typed
/// params. Returns `{param_name: typed_value}` (missing optional
/// = null). Types: string, int, float, bool, player/entity/
/// target (name), position (3 floats, `~` relative to sender),
/// blockpos (3 ints, `~` relative), message (rest joined),
/// block/item (namespaced id, `minecraft:` added), enum(a|b|c).
/// Errors are usage strings for the sender.
pub fn parse_typed_args(
    cmd: &PluginCommand,
    raw: &[String],
    sender: &Json,
) -> Result<Json, String> {
    let usage = command_usage(cmd);
    let err = |msg: String| format!("{} — usage: {}", msg, usage);
    // Bound the raw line before joining/cloning any of it:
    // params are capped at registration (32), so only a
    // message tail can legitimately be long.
    if raw.len() > 512
        || raw.iter().map(|t| t.chars().count()).sum::<usize>()
            > 8192
    {
        return Err(err(
            "command line too long (512 tokens / 8192 chars max)"
                .into()));
    }
    let sender_pos = sender.get("position").cloned()
        .unwrap_or_else(|| json!({}));
    let coord = |tok: &str, axis: &str, int: bool|
        -> Result<f64, String>
    {
        // Upstream velors_command::args owns the token parse
        // (Java number syntax, `~` relative to the sender);
        // the checked form keeps the three usage errors this
        // caller reports distinct. Relative needs a real
        // sender position: a missing/non-finite base used to
        // mean 0, so "~ ~ ~" silently targeted the origin.
        // Same ranges as the host-call position validators:
        // an unbounded blockpos saturated silently to
        // i32::MAX in the cast below instead of refusing.
        let (lo, hi) = if axis == "y" {
            (-512.0, 8192.0)
        } else {
            (-30_000_000.0, 30_000_000.0)
        };
        let base = sender_pos.get(axis)
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite());
        use velors_command::args::BedrockCoordF64;
        let value = match velors_command::args::
            bedrock_coord_f64_checked(tok, base)
        {
            BedrockCoordF64::Value(value) => value,
            BedrockCoordF64::MissingBase => {
                return Err(err(format!(
                    "relative coordinate {:?} needs a sender \
                     position", tok)));
            }
            BedrockCoordF64::Invalid => {
                return Err(err(if tok.starts_with('~') {
                    format!("bad relative coordinate {:?}", tok)
                } else {
                    format!("expected a number, got {:?}", tok)
                }));
            }
            BedrockCoordF64::NonFinite => {
                return Err(err(format!(
                    "coordinate {:?} out of range ({} {}..{})",
                    tok, axis, lo, hi)));
            }
        };
        if !(lo..=hi).contains(&value) {
            return Err(err(format!(
                "coordinate {:?} out of range ({} {}..{})",
                tok, axis, lo, hi)));
        }
        Ok(if int { value.floor() } else { value })
    };
    let mut out = serde_json::Map::new();
    let mut i = 0usize;
    for (name, ty, optional) in &cmd.params {
        if ty == "message" {
            if i >= raw.len() {
                if *optional {
                    out.insert(name.clone(), json!(null));
                } else {
                    return Err(err(format!("missing {}", name)));
                }
            } else {
                let message = raw[i..].join(" ");
                if message.chars().count() > 4096 {
                    return Err(err(format!(
                        "{} too long (4096 chars max)", name)));
                }
                out.insert(name.clone(), json!(message));
                i = raw.len();
            }
            continue;
        }
        let need = if matches!(ty.as_str(), "position" | "blockpos") {
            3
        } else {
            1
        };
        if i + need > raw.len() {
            if *optional {
                out.insert(name.clone(), json!(null));
                continue;
            }
            return Err(err(format!("missing {} ({})", name, ty)));
        }
        let value: Json = match ty.as_str() {
            "string" | "player" | "entity" | "target" => {
                let v = raw[i].clone();
                i += 1;
                // Player/entity/target are names (or @-selectors);
                // a free string gets the wider cap.
                let cap = if ty == "string" { 1024 } else { 64 };
                if v.chars().count() > cap {
                    return Err(err(format!(
                        "{} too long ({} chars max)", name, cap)));
                }
                json!(v)
            }
            "int" => {
                // Upstream bedrock_long (ArgType::Integer +
                // Java long fallback); local parse::<i64> deleted.
                let v = velors_command::args::bedrock_long(&raw[i])
                    .ok_or_else(|| {
                        err(format!("{} must be an integer, got {:?}",
                                    name, raw[i]))
                    })?;
                i += 1;
                json!(v)
            }
            "float" => {
                // Upstream bedrock_double (Java number syntax,
                // finite only); a non-finite spelling keeps
                // its own error, junk is "must be a number".
                let v = match velors_command::args::
                    bedrock_double(&raw[i], f64::MIN, f64::MAX)
                {
                    Some(v) => v,
                    None if velors_command::args::
                        java_parse_double(&raw[i])
                        .is_some_and(|v| !v.is_finite()) =>
                    {
                        return Err(err(format!(
                            "{} must be finite", name)));
                    }
                    None => {
                        return Err(err(format!(
                            "{} must be a number, got {:?}",
                            name, raw[i])));
                    }
                };
                i += 1;
                json!(v)
            }
            "bool" => {
                // Upstream bedrock_bool_aliases (ArgType::Bool +
                // plugin aliases); local alias match deleted.
                let v = match velors_command::args::
                    bedrock_bool_aliases(&raw[i])
                {
                    Some(v) => v,
                    None => return Err(err(format!(
                        "{} must be true/false, got {:?}", name, raw[i]))),
                };
                i += 1;
                json!(v)
            }
            "position" | "blockpos" => {
                let int = ty == "blockpos";
                let x = coord(&raw[i], "x", int)?;
                let y = coord(&raw[i + 1], "y", int)?;
                let z = coord(&raw[i + 2], "z", int)?;
                i += 3;
                if int {
                    // Through the upstream vocab record.
                    let pos = mod_api::BlockPos::new(
                        x as i32, y as i32, z as i32);
                    json!({"x": pos.x, "y": pos.y, "z": pos.z})
                } else {
                    json!({"x": x, "y": y, "z": z})
                }
            }
            "block" | "item" => {
                let raw_id = raw[i].clone();
                i += 1;
                // Upstream mod_api::Identifier validates and
                // namespaces the id (see normalize_item_id).
                match normalize_item_id(&raw_id) {
                    Some(id) => json!(id),
                    None => return Err(err(format!(
                        "{} must be a {} id like minecraft:stone, \
                         got {:?}", name, ty, raw_id))),
                }
            }
            other if other.starts_with("enum(")
                && other.ends_with(')') =>
            {
                let choices: Vec<&str> = other[5..other.len() - 1]
                    .split('|').collect();
                let v = raw[i].clone();
                i += 1;
                // Upstream bedrock_enum: Bedrock enum tokens
                // are case-insensitive, canonical spelling out.
                match velors_command::args::
                    bedrock_enum(&choices, &v)
                {
                    Some(canonical) => json!(canonical),
                    None => {
                        return Err(err(format!(
                            "{} must be one of {}, got {:?}",
                            name, choices.join("|"), v)));
                    }
                }
            }
            // Unknown declared type: pass the token through as a
            // string rather than failing the command outright.
            _ => {
                let v = raw[i].clone();
                i += 1;
                if v.chars().count() > 1024 {
                    return Err(err(format!(
                        "{} too long (1024 chars max)", name)));
                }
                json!(v)
            }
        };
        out.insert(name.clone(), value);
    }
    if i < raw.len() {
        let extra: String = raw[i].chars().take(64).collect();
        return Err(err(format!(
            "too many arguments ({:?}…)", extra)));
    }
    Ok(Json::Object(out))
}

/// Manifest+entry fingerprint (mtime+size) for reload_changed.
fn plugin_fingerprint(dir: &Path, entry: &str) -> String {
    let stamp = |path: PathBuf| {
        std::fs::metadata(&path).map(|m| {
            let mtime = m.modified().ok()
                .and_then(|t| t.duration_since(
                    std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos()).unwrap_or(0);
            format!("{}:{}", mtime, m.len())
        }).unwrap_or_else(|_| "missing".into())
    };
    format!("{}|{}", stamp(dir.join("velors-plugin.toml")),
            stamp(dir.join(entry)))
}

/// Copy a plugin folder for transactional-reload rollback.
/// Skips the top-level `data/` (state lives in the real
/// folder — every data path in this file is
/// `<plugin>/data`) and build output dirs; everything else
/// (code, SDK copy, config, a nested `assets/data/`
/// resource dir) is staged so the old version can run
/// again verbatim.
fn copy_plugin_dir(src: &Path, dst: &Path) -> Result<(), String> {
    copy_plugin_dir_inner(src, dst, 0)
}

fn copy_plugin_dir_inner(src: &Path, dst: &Path, depth: usize)
    -> Result<(), String>
{
    if depth > 32 {
        return Err(format!(
            "plugin folder nested too deep: {}", src.display()));
    }
    // Never stage through a symlink: the stage path is in
    // the shared temp dir, and a pre-planted link would
    // redirect the whole copy outside it.
    if std::fs::symlink_metadata(dst)
        .map(|m| m.file_type().is_symlink()).unwrap_or(false)
    {
        return Err(format!(
            "rollback stage is a symlink: {}", dst.display()));
    }
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let name_s = name.to_string_lossy();
        // Only the top-level `data/` is plugin state; a
        // nested `data/` is a shipped resource and must
        // stage, or the rollback copy runs without it.
        // `target`/`.git` are build/VCS output at any depth.
        if matches!(name_s.as_ref(), "target" | ".git")
            || (depth == 0 && name_s.as_ref() == "data")
        {
            continue;
        }
        // DirEntry::metadata does not follow symlinks.
        // Following them (path().is_dir() + fs::copy) made
        // a `loop -> .` link recurse until stack overflow
        // at load, copied files from outside the plugin
        // folder into the stage, and blocked forever on a
        // FIFO. Only real dirs and regular files stage.
        let ft = entry.metadata().map_err(|e| e.to_string())?
            .file_type();
        let from = entry.path();
        let to = dst.join(&name);
        if ft.is_dir() {
            copy_plugin_dir_inner(&from, &to, depth + 1)?;
        } else if ft.is_file() {
            std::fs::copy(&from, &to).map_err(|e| e.to_string())?;
        }
    }
    if depth == 0 {
        // Rollback runtime expects data/ to exist for kv
        // writes before dir is redirected to the real folder.
        let _ = std::fs::create_dir_all(dst.join("data"));
    }
    Ok(())
}

fn read_toml_json(path: &Path) -> Json {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| t.parse::<toml::Value>().ok())
        .and_then(|v| serde_json::to_value(v).ok())
        .unwrap_or_else(|| json!({}))
}

/// Player record shared by events/snapshots/commands.
pub fn player_json(
    id: i64,
    name: &str,
    uuid: &str,
    op: bool,
    gamemode: i32,
    dimension: i32,
    position: (f32, f32, f32),
    health: f32,
) -> Json {
    json!({
        "id": id, "name": name, "uuid": uuid, "op": op,
        "gamemode": gamemode, "dimension": dimension,
        // Velors vocab names alongside the Bedrock ids (additive;
        // existing numeric fields unchanged for current plugins).
        "gamemode_name": velors_core::game_mode::GameMode::from_id(gamemode)
            .map(|mode| mode.name()),
        "dimension_key": dimension_key_from_bedrock(dimension).id(),
        "position": {"x": position.0, "y": position.1, "z": position.2},
        "health": health,
    })
}

/// Full player record for snapshots/events: everything the read
/// API (`player.health/food/xp/inventory`) needs. server.rs hook:
/// prefer this over `player_json` when building the snapshot so
/// those host calls answer real data instead of not_available.
#[allow(clippy::too_many_arguments)]
pub fn player_json_full(
    id: i64,
    name: &str,
    uuid: &str,
    op: bool,
    gamemode: i32,
    dimension: i32,
    position: (f32, f32, f32),
    health: f32,
    max_health: f32,
    food: i32,
    saturation: f32,
    xp_level: i32,
    xp_progress: f32,
    xp_total: i32,
    inventory: Json,
) -> Json {
    let mut rec = player_json(
        id, name, uuid, op, gamemode, dimension, position, health);
    rec["console"] = json!(false);
    rec["max_health"] = json!(max_health);
    rec["food"] = json!(food);
    rec["saturation"] = json!(saturation);
    rec["xp_level"] = json!(xp_level);
    rec["xp_progress"] = json!(xp_progress);
    rec["xp_total"] = json!(xp_total);
    rec["inventory"] = inventory;
    rec
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "velors-plugins-test-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("plugins")).unwrap();
        dir
    }

    #[test]
    fn snapshot_diff_borrowed_items_keep_semantics() {
        // Regression for the borrow-only snapshot diff
        // (no per-refresh deep clones of position /
        // armor / hand stacks, no name allocation in
        // identity compares): every payload value and
        // no-fire case must read exactly as before.
        // Identity: id wins when both carry one, else
        // non-empty name case-insensitive.
        assert!(same_snapshot_player(
            &json!({"id": 1, "name": "A"}),
            &json!({"id": 1, "name": "B"})));
        assert!(!same_snapshot_player(
            &json!({"id": 1, "name": "A"}),
            &json!({"id": 2, "name": "A"})));
        assert!(same_snapshot_player(
            &json!({"id": 1, "name": "Steve"}),
            &json!({"name": "sTEVE"})));
        assert!(!same_snapshot_player(
            &json!({"name": ""}), &json!({"name": ""})));
        assert!(!same_snapshot_player(
            &json!({"name": 7}), &json!({"name": 7})));
        // Armor arrays of unequal length: the missing
        // slot still diffs against null in the payload.
        let helmet = json!({"item": "minecraft:iron_helmet",
            "count": 1});
        let chest = json!({"item": "minecraft:iron_chestplate",
            "count": 1});
        let old = json!([{"id": 1, "name": "Steve",
            "inventory": {"armor": [helmet.clone()]}}]);
        let new = json!([{"id": 1, "name": "Steve",
            "inventory": {"armor": [helmet, chest.clone()]}}]);
        let edges = snapshot_edge_payloads(&old, &new);
        assert_eq!(edges.len(), 1, "{:?}", edges);
        assert_eq!(edges[0].0, "inventory.armor_change");
        assert_eq!(edges[0].1["slot"], 37);
        assert_eq!(edges[0].1["armor_slot"], 1);
        assert_eq!(edges[0].1["old_item"], Json::Null);
        assert_eq!(edges[0].1["new_item"], chest);
        assert!(snapshot_edge_payloads(&new, &new).is_empty());
        // Missing position still rides as null.
        let bed_old = json!([{"id": 1, "name": "Steve",
            "pose": {"sleeping": false}}]);
        let bed_new = json!([{"id": 1, "name": "Steve",
            "pose": {"sleeping": true}}]);
        let edges = snapshot_edge_payloads(&bed_old, &bed_new);
        assert_eq!(edges.len(), 1, "{:?}", edges);
        assert_eq!(edges[0].0, "player.bed_enter");
        assert_eq!(edges[0].1["position"], Json::Null);
    }

    #[test]
    fn load_all_skips_duplicate_ids_and_rescan() {
        // Regression: load_all had no duplicate-id check,
        // so two folders declaring the same id both loaded
        // (every id-keyed lookup then saw two entries),
        // and a rescan — reload of an unknown id re-runs
        // load_all — loaded every existing plugin again.
        // WASM manifests keep this spawn-free: load_one
        // records the entry, start_runtime refuses.
        let dir = temp_dir("dup-id");
        let write = |folder: &str, id: &str, extra: &str| {
            let pdir = dir.join("plugins").join(folder);
            std::fs::create_dir_all(&pdir).unwrap();
            std::fs::write(pdir.join("velors-plugin.toml"),
                format!(
                    "id = \"{}\"\napi = \"0.1\"\n{}\n\
                     [runtime]\nkind = \"wasm\"\n\
                     entry = \"main.wasm\"\n",
                    id, extra)).unwrap();
        };
        write("aaa", "demo", "");
        write("bbb", "demo", "");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.load_all();
        assert_eq!(mgr.plugins.len(), 1,
            "duplicate id loaded twice");
        assert_eq!(mgr.plugins[0].manifest.id, "demo");
        assert!(mgr.plugins[0].dir.ends_with("aaa"),
            "first entry in sorted path order wins");
        // Rescan: existing entries are not loaded again.
        mgr.load_all();
        assert_eq!(mgr.plugins.len(), 1,
            "rescan duplicated the existing plugin");
        // A newly dropped plugin depending on the
        // already-loaded one still loads on rescan: the
        // existing entry counts as a placed dependency,
        // not a missing one.
        write("ccc", "dependent",
              "[dependencies]\ndemo = true");
        mgr.load_all();
        assert_eq!(mgr.plugins.len(), 2);
        assert!(mgr.plugin_index("dependent").is_some(),
            "dependent on existing plugin was skipped");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manifest_parse_and_permissions() {
        let dir = temp_dir("manifest");
        let pdir = dir.join("plugins").join("demo");
        std::fs::create_dir_all(&pdir).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
name = "Demo"
version = "1.2.3"
api = "0.1"
authors = ["EXBY"]
[runtime]
kind = "subprocess"
entry = "main.py"
[[commands]]
name = "kit"
description = "Kit"
aliases = ["starter"]
permission = "demo.kit"
params = ["message:message:optional"]
[permissions."demo.kit"]
default = "everyone"
[permissions."demo.admin"]
default = "op"
children = ["demo.kit"]
"#).unwrap();
        let m = parse_manifest(&pdir).unwrap();
        assert_eq!(m.id, "demo");
        assert_eq!(m.commands[0].params[0].1, "message");
        let mut mgr = PluginManager::new(dir.clone(), true);
        for (node, default, children) in &m.permissions {
            mgr.perm_defaults.insert(
                node.clone(), (default.clone(), children.clone()));
        }
        assert!(mgr.has_permission("Steve", "demo.kit", false));
        assert!(!mgr.has_permission("Steve", "demo.admin", false));
        assert!(mgr.has_permission("Steve", "demo.admin", true));
        mgr.handle_host_call("demo", "permissions.grant",
            &json!({"player": "Steve", "node": "demo.admin"})).unwrap();
        assert!(mgr.has_permission("steve", "demo.admin", false));
        // Wildcard grant: `demo.*` is accepted and
        // persisted, so it must actually authorise nodes
        // under the prefix — and only those.
        mgr.handle_host_call("demo", "permissions.grant",
            &json!({"player": "Alex", "node": "demo.*"})).unwrap();
        assert!(mgr.has_permission("Alex", "demo.admin", false));
        assert!(mgr.has_permission("Alex", "demo.kit.sub", false));
        assert!(!mgr.has_permission("Alex", "demo", false));
        assert!(!mgr.has_permission("Alex", "demo2.admin", false));
        assert!(!mgr.has_permission("Alex", "other.admin", false));
        // A misplaced `*` would match nothing forever:
        // grant refuses it, revoke still cleans legacy.
        assert!(mgr.handle_host_call("demo", "permissions.grant",
            &json!({"player": "Alex", "node": "demo.*.admin"})).is_err());
        assert!(mgr.handle_host_call("demo", "permissions.grant",
            &json!({"player": "Alex", "node": "demo*"})).is_err());
        mgr.handle_host_call("demo", "permissions.revoke",
            &json!({"player": "Alex", "node": "demo.*"})).unwrap();
        assert!(!mgr.has_permission("Alex", "demo.admin", false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn event_def_canonical_index_matches_catalog() {
        // Regression for the sorted-index binary search
        // in event_def_canonical (was a linear find over
        // the category-grouped catalog, full scan for
        // the tail packet events): every row must
        // resolve to itself, names must stay unique
        // (the binary search's precondition), and
        // non-canonical spellings must still miss —
        // this lookup is canonical-only by contract.
        let mut seen = HashSet::new();
        for (i, def) in EVENT_CATALOG.iter().enumerate() {
            assert!(seen.insert(def.name),
                "duplicate catalog name {}", def.name);
            let found = event_def_canonical(def.name)
                .unwrap_or_else(|| panic!(
                    "catalog row {} not found", def.name));
            assert!(std::ptr::eq(found, &EVENT_CATALOG[i]),
                "{} resolved to {}", def.name, found.name);
        }
        // Very-hot tail rows, first row, and misses.
        assert_eq!(event_def_canonical(
            "server.data_packet_receive").map(|d| d.name),
            Some("server.data_packet_receive"));
        assert_eq!(event_def_canonical(
            "server.data_packet_send").map(|d| d.name),
            Some("server.data_packet_send"));
        assert_eq!(event_def_canonical(
            EVENT_CATALOG[0].name).map(|d| d.name),
            Some(EVENT_CATALOG[0].name));
        for miss in ["", "*", "player.*", "PlayerMoveEvent",
                     "PLAYER.MOVE", "player_move",
                     "demo.my_event", "player.move.extra"] {
            assert!(event_def_canonical(miss).is_none(),
                "{miss:?} must not resolve canonically");
        }
        // normalize_event_name now probes the same index:
        // canonical and separator variants still resolve.
        assert_eq!(normalize_event_name(
            "server.data_packet_send"),
            "server.data_packet_send");
        assert_eq!(normalize_event_name("player_move"),
            "player.move");
        assert_eq!(normalize_event_name("player-move"),
            "player.move");
    }

    #[test]
    fn wired_phases_canonical_index_matches_table() {
        // Regression for the sorted-index binary search
        // in wired_phases_canonical (was a linear find
        // over the phase-grouped table, full 101-row
        // scan for absent X rows like the hopper-rate
        // inventory.move_item): every catalog name must
        // answer exactly what the linear find answered,
        // table names must stay unique (the binary
        // search's precondition), and non-canonical /
        // unknown spellings must still miss — this
        // lookup is canonical-only by contract.
        let mut seen = HashSet::new();
        for (name, _) in WIRED_PHASES {
            assert!(seen.insert(*name),
                "duplicate wired name {}", name);
        }
        for def in EVENT_CATALOG {
            let linear = WIRED_PHASES.iter()
                .find(|(n, _)| *n == def.name)
                .map(|(_, phases)| *phases)
                .unwrap_or("");
            assert_eq!(wired_phases_canonical(def.name),
                linear, "{}", def.name);
            assert_eq!(phase_wired_canonical(
                def.name, "before"),
                linear.split('|').any(|p| p == "before"),
                "{}", def.name);
            assert_eq!(phase_wired_canonical(
                def.name, "after"),
                linear.split('|').any(|p| p == "after"),
                "{}", def.name);
        }
        // Absent X rows and misses stay "" / false.
        for miss in NEXT_WAVE_EVENTS.iter().copied()
            .chain(["", "*", "player.*", "PlayerMoveEvent",
                    "PLAYER.MOVE", "player_move",
                    "demo.my_event", "player.move.extra"])
        {
            assert_eq!(wired_phases_canonical(miss), "",
                "{miss:?} must not resolve canonically");
            assert!(!phase_wired_canonical(miss, "before"));
            assert!(!phase_wired_canonical(miss, "after"));
        }
        // Public entry still normalises aliases/case.
        assert_eq!(wired_phases("PlayerMoveEvent"), "before");
        assert!(phase_wired("PLAYER.MOVE", "before"));
        assert!(!phase_wired("player_move", "after"));
    }

    #[test]
    fn has_listeners_gate_fast_paths_keep_semantics() {
        // Regression for the has_listeners fast paths
        // (phase pre-check + canonical-name borrow):
        // canonical, alias, upper-case and custom names
        // must answer exactly as full normalisation did,
        // and a phase with no listener stays false.
        let dir = temp_dir("has-listeners-gate");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.plugins.push(Plugin {
            manifest: Manifest {
                id: "demo".into(),
                name: "Demo".into(),
                version: "0.1.0".into(),
                api: PLUGIN_API_VERSION.into(),
                authors: Vec::new(),
                description: String::new(),
                load: "postworld".into(),
                runtime_kind: "subprocess".into(),
                entry: "main.py".into(),
                command: None,
                deadline_ms: 250,
                dependencies: Vec::new(),
                provides: Vec::new(),
                commands: Vec::new(),
                permissions: Vec::new(),
                capabilities: None,
            },
            dir: dir.clone(),
            state: PluginState::Enabled,
            runtime: Runtime::None,
            strikes: 0,
            config: json!({}),
            kv: Default::default(),
            last_error: String::new(),
            stats: HandlerStats::default(),
            fingerprint: String::new(),
            rollback_dir: None,
        });
        let listener = |event: &str, phase: &str, order: u64| {
            Listener {
                plugin_id: "demo".into(),
                event: event.into(),
                registered_event: event.into(),
                phase: phase.into(),
                priority: 2,
                ignore_cancelled: false,
                order,
                handler: "h".into(),
            }
        };
        mgr.listeners.push(listener("player.move", "before", 1));
        mgr.listeners.push(listener("block.*", "after", 2));
        mgr.listeners.push(listener("demo.my_event", "before", 3));
        // Canonical name (borrow fast path).
        assert!(mgr.has_listeners("player.move", "before"));
        // Alias / case variants still normalise.
        assert!(mgr.has_listeners("PlayerMoveEvent", "before"));
        assert!(mgr.has_listeners("PLAYER.MOVE", "before"));
        assert!(mgr.has_listeners("player_move", "before"));
        // Wildcard + custom names.
        assert!(mgr.has_listeners("block.break", "after"));
        assert!(mgr.has_listeners("demo.my_event", "before"));
        // Wrong phase / unlistened event stay false.
        assert!(!mgr.has_listeners("player.move", "after"));
        assert!(!mgr.has_listeners("block.break", "before"));
        assert!(!mgr.has_listeners("player.chat", "before"));
        assert!(!mgr.has_listeners("player.*", "before"));
        // Disabled plugin's listeners never gate open.
        mgr.plugins[0].state = PluginState::Disabled;
        assert!(!mgr.has_listeners("player.move", "before"));
        assert!(!mgr.has_listeners("block.break", "after"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fire_dispatch_canonical_fast_path_keep_semantics() {
        // Regression for canonical_event_name in
        // fire_before/fire_after/fire_after_to: a
        // canonical name borrows with its def from one
        // scan, while alias / case / custom names still
        // normalise — stamps and the non-cancellable
        // cancelled=false forcing must match the old
        // normalize-then-lookup path exactly.
        let dir = temp_dir("fire-canonical-fast-path");
        let mut mgr = PluginManager::new(dir.clone(), true);
        // Canonical cancellable: seed cancelled survives.
        let out = mgr.fire_before("player.chat",
            json!({"message": "hi", "cancelled": true}));
        assert_eq!(out["_event"], "player.chat");
        assert_eq!(out["_phase"], "before");
        assert_eq!(out["_cancellable"], true);
        assert_eq!(out["cancelled"], true);
        // Canonical non-cancellable: def found on the
        // fast path still forces cancelled=false.
        let out = mgr.fire_before("server.shutdown",
            json!({"reason": "stop", "cancelled": true}));
        assert_eq!(out["_event"], "server.shutdown");
        assert_eq!(out["_cancellable"], false);
        assert_eq!(out["cancelled"], false);
        // Alias / case variants still normalise to the
        // same canonical name and def.
        for alias in ["PlayerChatEvent", "PLAYER.CHAT",
                      "player_chat"] {
            let out = mgr.fire_before(alias,
                json!({"message": "hi", "cancelled": true}));
            assert_eq!(out["_event"], "player.chat", "{alias}");
            assert_eq!(out["_cancellable"], true, "{alias}");
            assert_eq!(out["cancelled"], true, "{alias}");
        }
        // Custom names lowercase and stay cancellable
        // by their firer (no catalog def).
        let out = mgr.fire_before("Demo.My_Event",
            json!({"cancelled": true}));
        assert_eq!(out["_event"], "demo.my_event");
        assert_eq!(out["_cancellable"], true);
        assert_eq!(out["cancelled"], true);
        // After paths take the same resolution; with no
        // listeners they must simply not panic and must
        // not queue anything.
        mgr.fire_after("player.chat", json!({"message": "hi"}));
        mgr.fire_after("PlayerChatEvent",
            json!({"message": "hi"}));
        mgr.fire_after("demo.my_event", json!({}));
        assert!(mgr.drain_actions().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_diff_index_keeps_first_match_semantics() {
        // Regression for SnapshotPlayerIndex: above the
        // 4096-pair threshold the diffs index the old
        // snapshot instead of scanning old×new, and the
        // index must return the same first match
        // same_snapshot_player's linear scan did —
        // including mixed id/id-less records, duplicates,
        // both-id name lookalikes and empty names.
        let mut old: Vec<Json> = vec![
            // Id-less name match sits BEFORE the id match:
            // the linear scan picks this one (level 5).
            json!({"name": "Mixed", "xp_level": 5,
                   "pose": {"sneaking": false}}),
            json!({"id": 7, "name": "Other", "xp_level": 9,
                   "pose": {"sneaking": false}}),
            // Duplicate id: first wins (level 2).
            json!({"id": 8, "name": "Dup", "xp_level": 2}),
            json!({"id": 8, "name": "Dup2", "xp_level": 3}),
            // Duplicate name, new record id-less: first
            // old record with the name wins (level 10),
            // even though it carries an id.
            json!({"id": 9, "name": "NoId", "xp_level": 10}),
            json!({"name": "noid", "xp_level": 11}),
            // Both-id name lookalike: never a match.
            json!({"id": 10, "name": "Same", "xp_level": 20}),
            // Empty name: never a match.
            json!({"name": "", "xp_level": 30}),
        ];
        let mut new: Vec<Json> = vec![
            json!({"id": 7, "name": "mixed", "xp_level": 6,
                   "pose": {"sneaking": true}}),
            json!({"id": 8, "name": "Dup", "xp_level": 4}),
            json!({"name": "NOID", "xp_level": 12}),
            json!({"id": 11, "name": "same", "xp_level": 21}),
            json!({"name": "", "xp_level": 31}),
        ];
        // Fillers push old×new past the index threshold;
        // unchanged, so they must fire nothing.
        for i in 0..80 {
            old.push(json!({"id": 1000 + i,
                "name": format!("P{}", i), "xp_level": 1,
                "pose": {"sneaking": false}}));
            new.push(json!({"id": 1000 + i,
                "name": format!("P{}", i), "xp_level": 1,
                "pose": {"sneaking": false}}));
        }
        assert!(old.len() * new.len() > 4096);
        let levels = level_change_payloads(
            &Json::Array(old.clone()),
            &Json::Array(new.clone()));
        let got: Vec<(&str, i64)> = levels.iter().map(|p| (
            p["player"]["name"].as_str().unwrap_or(""),
            p["old_level"].as_i64().unwrap_or(-1),
        )).collect();
        assert_eq!(got,
            [("mixed", 5), ("Dup", 2), ("NOID", 10)],
            "{:?}", levels);
        // Edge diff takes the same indexed lookup: only
        // Mixed sneaks, against the id-less first match.
        let edges = snapshot_edge_payloads(
            &Json::Array(old), &Json::Array(new));
        assert_eq!(edges.len(), 1, "{:?}", edges);
        assert_eq!(edges[0].0, "player.sneak_toggle");
        assert_eq!(edges[0].1["player"]["name"], "mixed");
        assert_eq!(edges[0].1["sneaking"], true);
    }

    #[test]
    fn next_wave_dispatch_canonical_cow_keep_semantics() {
        // Regression for canonical_event_cow +
        // *_canonical helpers: dispatch entry points
        // used to normalise the name, then helpers
        // normalised it again (up to four lowercase
        // allocations per dispatch). Canonical names
        // must now borrow; alias / case / spaced /
        // custom names must resolve exactly as the
        // old normalize-everywhere path did.
        assert!(matches!(
            canonical_event_cow("inventory.move_item"),
            Cow::Borrowed("inventory.move_item")));
        assert!(matches!(
            canonical_event_cow("InventoryMoveItemEvent"),
            Cow::Owned(ref n) if n == "inventory.move_item"));
        assert!(matches!(
            canonical_event_cow(" PLAYER.CHAT "),
            Cow::Owned(ref n) if n == "player.chat"));
        assert!(matches!(
            canonical_event_cow("Demo.My_Event"),
            Cow::Owned(ref n) if n == "demo.my_event"));
        // Dispatchability: wired, X-queued, after-only
        // (before refused), unknown and custom names.
        for name in ["player.chat", "PlayerChatEvent",
                     "PLAYER.CHAT", "player_chat"] {
            assert!(next_wave_dispatchable(name, "before"),
                "{name}");
            assert_eq!(wired_phases(name), "before|after",
                "{name}");
        }
        assert!(next_wave_dispatchable(
            "inventory.move_item", "before"));
        assert!(next_wave_dispatchable(
            "InventoryMoveItemEvent", "after"));
        assert!(!next_wave_dispatchable(
            "entity.death", "before"));
        assert!(next_wave_dispatchable(
            "entity.death", "after"));
        assert!(!next_wave_dispatchable(
            "no.such_event", "before"));
        assert!(!next_wave_dispatchable(
            "demo.my_event", "before"));
        assert!(next_wave_x_ready("inventory.move_item"));
        assert!(next_wave_x_ready("InventoryMoveItemEvent"));
        assert!(!next_wave_x_ready("player.chat"));

        let dir = temp_dir("next-wave-canonical-cow");
        let mut mgr = PluginManager::new(dir.clone(), true);
        // No listeners: wired before proceeds unchanged,
        // alias spelling included; after-only / unknown
        // before still refuses fail-closed.
        assert_eq!(mgr.fire_next_wave_before(
            "player.chat", json!({"message": "hi"})),
            Some(json!({"message": "hi"})));
        assert!(mgr.fire_next_wave_before(
            "PlayerChatEvent", json!({"message": "hi"}))
            .is_some());
        assert!(mgr.fire_next_wave_before(
            "entity.death", json!({})).is_none());
        assert!(mgr.fire_next_wave_before(
            "no.such_event", json!({})).is_none());
        assert!(!mgr.fire_next_wave_after(
            "player.chat", json!({"message": "hi"})),
            "no listeners = not dispatched");
        // X gate: full payload proceeds (canonical and
        // alias), half-shaped / non-X stays Invalid.
        let full = json!({
            "from_position": {"x": 0, "y": 64, "z": 0},
            "to_position": {"x": 1, "y": 64, "z": 0},
            "item": "minecraft:stone", "count": 1,
            "cause": "hopper"});
        assert!(matches!(mgr.gate_x_intent(
            "inventory.move_item", full.clone()),
            XGate::Proceed(_)));
        assert!(matches!(mgr.gate_x_intent(
            "InventoryMoveItemEvent", full),
            XGate::Proceed(_)));
        assert_eq!(mgr.gate_x_intent(
            "inventory.move_item", json!({"count": 1})),
            XGate::Invalid);
        assert_eq!(mgr.gate_x_intent(
            "player.chat", json!({"message": "hi"})),
            XGate::Invalid);
        // Claim/release/claimed agree across spellings.
        assert!(mgr.claim_server_after("player.sneak_toggle"));
        assert!(mgr.server_after_claimed(
            "PlayerToggleSneakEvent"));
        assert!(mgr.release_server_after("PLAYER.SNEAK_TOGGLE"));
        assert!(!mgr.server_after_claimed(
            "player.sneak_toggle"));
        assert!(!mgr.claim_server_after("player.chat"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn command_defs_encode_permission_node_default() {
        // AvailableCommands level per command, from the
        // permission node's declared default: unrestricted
        // and `everyone` -> 0, `op`/`nobody` -> 1. This is
        // what lets the commands.rs merge drop its floor
        // for plugin defs without exposing op commands.
        let dir = temp_dir("command-def-permissions");
        let mut mgr = PluginManager::new(dir.clone(), true);
        for (node, default, children) in [
            ("demo.public", "everyone", Vec::new()),
            ("demo.admin", "op", Vec::new()),
            ("demo.secret", "nobody", Vec::new()),
            // Unrecognised default: fail closed, like
            // has_permission, never advertise as public.
            ("demo.bogus", "sometimes", Vec::new()),
            // Parent/children implication is not encoded
            // (coarse client level); see below.
            ("demo.parent", "everyone",
             vec!["demo.child".to_string()]),
            ("demo.child", "op", Vec::new()),
        ] {
            mgr.perm_defaults.insert(
                node.to_string(),
                (default.to_string(), children));
        }
        // Advertisement mirrors authorisation for defaults.
        assert!(mgr.has_permission("Steve", "demo.public", false));
        assert!(!mgr.has_permission("Steve", "demo.admin", false));
        assert!(!mgr.has_permission("Steve", "demo.secret", false));
        assert!(!mgr.has_permission("Steve", "demo.bogus", false));
        assert!(!mgr.has_permission("Steve", "demo.undeclared", false));
        // `nobody` still encodes 1: ops pass has_permission
        // unconditionally, so level 1 is the exact gate.
        assert!(mgr.has_permission("Steve", "demo.secret", true));
        // Grants/children let a non-op run the command but
        // cannot be expressed in the def level: execution
        // stays authoritative, only visibility is coarse.
        assert!(mgr.has_permission("Steve", "demo.child", false));
        mgr.grants.insert(
            "steve".to_string(),
            vec!["demo.admin".to_string()].into_iter().collect());
        assert!(mgr.has_permission("Steve", "demo.admin", false));

        fn cmd(name: &str, permission: Option<&str>)
            -> PluginCommand
        {
            PluginCommand {
                name: name.to_string(),
                description: String::new(),
                usage: String::new(),
                aliases: Vec::new(),
                permission: permission.map(|p| p.to_string()),
                params: Vec::new(),
                console: true,
            }
        }
        mgr.plugins.push(Plugin {
            manifest: Manifest {
                id: "demo".into(),
                name: "Demo".into(),
                version: "0.1.0".into(),
                api: PLUGIN_API_VERSION.into(),
                authors: Vec::new(),
                description: String::new(),
                load: "postworld".into(),
                runtime_kind: "subprocess".into(),
                entry: "main.py".into(),
                command: None,
                deadline_ms: 250,
                dependencies: Vec::new(),
                provides: Vec::new(),
                commands: vec![
                    cmd("open", None),
                    cmd("public", Some("demo.public")),
                    cmd("admin", Some("demo.admin")),
                    cmd("secret", Some("demo.secret")),
                    cmd("bogus", Some("demo.bogus")),
                    cmd("ghost", Some("demo.undeclared")),
                    cmd("child", Some("demo.child")),
                ],
                // Defs read the merged perm_defaults (the
                // has_permission table), not this list.
                permissions: Vec::new(),
                capabilities: None,
            },
            dir: dir.clone(),
            state: PluginState::Enabled,
            runtime: Runtime::None,
            strikes: 0,
            config: json!({}),
            kv: Default::default(),
            last_error: String::new(),
            stats: HandlerStats::default(),
            fingerprint: String::new(),
            rollback_dir: None,
        });
        let defs = mgr.command_defs();
        let level = |name: &str| {
            defs.iter().find(|d| d.name == name)
                .unwrap_or_else(|| panic!("no def for /{}", name))
                .permission
        };
        assert_eq!(level("plugins"), 1, "builtin /plugins stays op");
        assert_eq!(level("open"), 0, "no permission node");
        assert_eq!(level("public"), 0, "default everyone");
        assert_eq!(level("admin"), 1, "default op (grant not encoded)");
        assert_eq!(level("secret"), 1, "default nobody");
        assert_eq!(level("bogus"), 1, "unrecognised default");
        assert_eq!(level("ghost"), 1, "undeclared node");
        assert_eq!(level("child"), 1, "children implication not encoded");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn command_execution_fails_closed_and_typed_args_bounded() {
        // Command-execution hardening wave: execution
        // authorises in this file (Enabled + registered
        // spec + permission node), and parse_typed_args
        // bounds coordinates/text instead of saturating
        // or defaulting. Runtime::None means an authorised
        // command reaches dispatch and reports "plugin not
        // running" — proof the gate passed, no handler ran.
        // No event wiring changes: wired stays 101/223.
        assert_eq!(event_counts(), (223, 103, 5, 115));
        let dir = temp_dir("command-execution-gate");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.perm_defaults.insert(
            "demo.admin".to_string(), ("op".to_string(), Vec::new()));
        mgr.perm_defaults.insert(
            "demo.public".to_string(),
            ("everyone".to_string(), Vec::new()));
        let cmd = |name: &str, permission: Option<&str>,
                   params: Vec<(String, String, bool)>|
            -> PluginCommand
        {
            PluginCommand {
                name: name.to_string(),
                description: String::new(),
                usage: String::new(),
                aliases: vec![format!("{}-alias", name)],
                permission: permission.map(|p| p.to_string()),
                params,
                console: true,
            }
        };
        mgr.plugins.push(Plugin {
            manifest: Manifest {
                id: "demo".into(),
                name: "Demo".into(),
                version: "0.1.0".into(),
                api: PLUGIN_API_VERSION.into(),
                authors: Vec::new(),
                description: String::new(),
                load: "postworld".into(),
                runtime_kind: "subprocess".into(),
                entry: "main.py".into(),
                command: None,
                deadline_ms: 250,
                dependencies: Vec::new(),
                provides: Vec::new(),
                commands: vec![
                    cmd("admin", Some("demo.admin"), Vec::new()),
                    cmd("public", Some("demo.public"), Vec::new()),
                    cmd("open", None, Vec::new()),
                    cmd("warp", None, vec![
                        ("pos".into(), "blockpos".into(), false),
                        ("who".into(), "player".into(), true),
                        ("note".into(), "message".into(), true),
                    ]),
                ],
                permissions: Vec::new(),
                capabilities: None,
            },
            dir: dir.clone(),
            state: PluginState::Enabled,
            runtime: Runtime::None,
            strikes: 0,
            config: json!({}),
            kv: Default::default(),
            last_error: String::new(),
            stats: HandlerStats::default(),
            fingerprint: String::new(),
            rollback_dir: None,
        });
        let steve = json!({"name": "Steve", "op": false,
                           "position": {"x": 10, "y": 64, "z": -5}});
        let run = |mgr: &mut PluginManager, command: &str,
                   sender: Json, args: Vec<String>| {
            mgr.execute_plugin_command("demo", command, sender, args)
        };
        // Permission node enforced at execution: non-op
        // refused (also via alias / upper case, which used
        // to miss the spec and dispatch unvalidated), op,
        // grant and console pass the gate.
        for name in ["admin", "ADMIN", "/Admin-Alias"] {
            let e = run(&mut mgr, name, steve.clone(), vec![])
                .unwrap_err();
            assert!(e.contains("do not have permission"),
                    "{}: {}", name, e);
        }
        let op = json!({"name": "Steve", "op": true});
        assert!(run(&mut mgr, "admin", op, vec![])
            .unwrap_err().contains("plugin not running"));
        mgr.grants.insert(
            "steve".to_string(),
            vec!["demo.admin".to_string()].into_iter().collect());
        assert!(run(&mut mgr, "admin", steve.clone(), vec![])
            .unwrap_err().contains("plugin not running"));
        mgr.grants.clear();
        assert!(run(&mut mgr, "admin", console_sender(), vec![])
            .unwrap_err().contains("plugin not running"));
        // everyone / no node: non-op passes.
        assert!(run(&mut mgr, "public", steve.clone(), vec![])
            .unwrap_err().contains("plugin not running"));
        assert!(run(&mut mgr, "open", steve.clone(), vec![])
            .unwrap_err().contains("plugin not running"));
        // Undeclared name never dispatches.
        assert!(run(&mut mgr, "backdoor", steve.clone(), vec![])
            .unwrap_err().contains("unknown plugin command"));
        // Disabled plugin: even an open command refuses.
        mgr.plugins[0].state = PluginState::Disabled;
        assert!(run(&mut mgr, "open", steve.clone(), vec![])
            .unwrap_err().contains("not enabled"));
        mgr.plugins[0].state = PluginState::Enabled;

        // Typed-arg bounds, direct and through execution.
        let warp = mgr.plugins[0].manifest.commands[3].clone();
        let ok = parse_typed_args(&warp,
            &["~".into(), "~2".into(), "~-1".into()],
            &steve).unwrap();
        assert_eq!(ok["pos"], json!({"x": 10, "y": 66, "z": -6}));
        // Blockpos past the world border refuses instead
        // of saturating to i32::MAX; y has its own range.
        for bad in [
            vec!["9999999999", "64", "0"],
            vec!["0", "99999", "0"],
            vec!["0", "-9999", "0"],
            vec!["1e308", "64", "0"],
        ] {
            let args: Vec<String> =
                bad.iter().map(|s| s.to_string()).collect();
            assert!(parse_typed_args(&warp, &args, &steve)
                .unwrap_err().contains("out of range"),
                "{:?}", bad);
        }
        // Relative coordinate with no sender position
        // refuses instead of silently meaning the origin.
        let no_pos = json!({"name": "Steve", "op": false});
        assert!(parse_typed_args(&warp,
            &["~".into(), "64".into(), "0".into()], &no_pos)
            .unwrap_err().contains("needs a sender position"));
        // Player name / message / whole-line caps.
        let long_name = "x".repeat(65);
        assert!(parse_typed_args(&warp,
            &["0".into(), "64".into(), "0".into(), long_name],
            &steve).unwrap_err().contains("too long"));
        let long_note = "x".repeat(4097);
        assert!(parse_typed_args(&warp,
            &["0".into(), "64".into(), "0".into(),
              "Steve".into(), long_note],
            &steve).unwrap_err().contains("too long"));
        let many: Vec<String> =
            (0..513).map(|_| "x".to_string()).collect();
        assert!(parse_typed_args(&warp, &many, &steve)
            .unwrap_err().contains("too long"));
        // Through execution: bad coords are a usage error,
        // never reach dispatch.
        assert!(run(&mut mgr, "warp", steve.clone(),
                    vec!["9999999999".into(), "64".into(),
                         "0".into()])
            .unwrap_err().contains("out of range"));
        let _ = std::fs::remove_dir_all(&dir);
    }


    /// cargo test --release bench_plugin_api -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bench_plugin_api() {
        let dir = temp_dir("bench-api");
        let mut mgr = PluginManager::new(dir, true);
        mgr.handle_host_call("bench", "ai.register",
            &json!({"name": "guard", "base": "zombie",
                    "add": [{"type": "guard", "priority": 1}]}))
            .unwrap();
        let n = 20_000;
        let t = Instant::now();
        for _ in 0..n {
            mgr.handle_host_call("bench", "entity.spawn",
                &json!({"type": "pig", "ai": "guard",
                        "position": {"x": 0, "y": 64, "z": 0}}))
                .unwrap();
        }
        println!("BENCH entity.spawn+ai resolve: {:.0} ns/op",
                 t.elapsed().as_nanos() as f64 / n as f64);
        mgr.drain_actions();
        let t = Instant::now();
        for _ in 0..n {
            mgr.handle_host_call("bench", "ui.sidebar",
                &json!({"player": "Zuri", "title": "Stats",
                        "lines": ["a", "b", "c"]})).unwrap();
        }
        println!("BENCH ui.sidebar queue: {:.0} ns/op",
                 t.elapsed().as_nanos() as f64 / n as f64);
        mgr.drain_actions();
        let t = Instant::now();
        for _ in 0..n {
            mgr.handle_host_call("bench", "player.send_form",
                &json!({"player": "Zuri", "type": "simple",
                        "title": "Menu", "content": "",
                        "buttons": ["a", "b"]})).unwrap();
            // Pending-form cap: clear between iterations.
            mgr.pending_forms.clear();
        }
        println!("BENCH player.send_form queue: {:.0} ns/op",
                 t.elapsed().as_nanos() as f64 / n as f64);
    }

    /// Dispatch benchmark (not a correctness test):
    #[test]
    fn plugin_ai_register_spawn_set_ai_and_ui_queue() {
        let dir = temp_dir("plugin-ai");
        let mut mgr = PluginManager::new(dir, true);
        // Register a composed profile in one call.
        let out = mgr.handle_host_call("test", "ai.register",
            &json!({"name": "guard", "base": "zombie",
                    "add": [{"type": "guard", "priority": 1}],
                    "remove": ["wander"]})).unwrap();
        assert_eq!(out["ok"], true);
        assert!(mgr.ai_profile("test", "guard").is_some());
        let list = mgr.handle_host_call(
            "test", "ai.list", &json!({})).unwrap();
        assert_eq!(list["profiles"].as_array().unwrap().len(), 1);
        // Bad goal refuses, registers nothing.
        assert!(mgr.handle_host_call("test", "ai.register",
            &json!({"name": "bad", "goals": ["teleport_home"]}))
            .is_err());
        assert!(mgr.ai_profile("test", "bad").is_none());
        // Spawn forms: registered, donor, none, inline, composed.
        for ai in [json!("guard"), json!("vanilla:skeleton"),
                   json!("none"), json!(["wander"]),
                   json!({"base": "pig",
                          "add": ["melee_attack"]})] {
            mgr.handle_host_call("test", "entity.spawn",
                &json!({"type": "pig", "ai": ai,
                        "position": {"x": 0, "y": 64, "z": 0}}))
                .unwrap();
        }
        // Unknown profile refuses instead of vanilla fallback.
        assert!(mgr.handle_host_call("test", "entity.spawn",
            &json!({"type": "pig", "ai": "nope"})).is_err());
        mgr.handle_host_call("test", "entity.set_ai",
            &json!({"id": 42, "ai": "none"})).unwrap();
        // UI: sidebar/custom/toast queue canonical actions.
        mgr.handle_host_call("test", "ui.sidebar",
            &json!({"player": "Zuri", "title": "Stats",
                    "lines": ["Coins: 5", "Level: 2"]})).unwrap();
        assert!(mgr.handle_host_call("test", "ui.sidebar",
            &json!({"player": "Zuri", "title": "x",
                    "lines": vec!["a"; 16]})).is_err());
        mgr.handle_host_call("test", "ui.custom",
            &json!({"player": "Zuri", "screen": "shop",
                    "data": {"coins": 5}})).unwrap();
        mgr.handle_host_call("test", "player.send_toast",
            &json!({"player": "Zuri", "title": "Hi",
                    "message": "there"})).unwrap();
        let actions = mgr.drain_actions();
        let kinds: Vec<&str> = actions.iter()
            .filter_map(|a| a["action"].as_str()).collect();
        assert_eq!(kinds.iter()
            .filter(|k| **k == "entity.spawn").count(), 5);
        for want in ["entity.set_ai", "ui.sidebar", "ui.custom",
                     "player.send_toast"] {
            assert!(kinds.contains(&want), "{want} queued");
        }
        // Every spawn carried a resolved AI spec.
        for a in actions.iter()
            .filter(|a| a["action"] == "entity.spawn")
        {
            assert!(a["ai_resolved"]["mode"].is_string(),
                    "resolved: {a}");
        }
        let donor = actions.iter()
            .find(|a| a["ai"] == "vanilla:skeleton").unwrap();
        assert_eq!(donor["ai_resolved"]["tag"],
                   "velors:plugin_ai=vanilla:skeleton");
    }

    /// cargo test --release bench_dispatch -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bench_dispatch() {
        fn stats(mut samples: Vec<f64>) -> (f64, f64) {
            samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let avg = samples.iter().sum::<f64>() / samples.len() as f64;
            let p95 = samples[(samples.len() as f64 * 0.95) as usize];
            (avg, p95)
        }
        // 1) No listeners: has_listeners fast path + fire_before.
        let dir = temp_dir("bench");
        let mut mgr = PluginManager::new(dir.clone(), true);
        let n = 100_000;
        let t = Instant::now();
        for _ in 0..n {
            assert!(!mgr.has_listeners("player.chat", "before"));
        }
        println!("BENCH has_listeners(no listeners): {:.0} ns/op",
                 t.elapsed().as_nanos() as f64 / n as f64);
        let t = Instant::now();
        for _ in 0..n {
            let _ = mgr.fire_before("player.chat",
                json!({"message": "ping", "cancelled": false}));
        }
        println!("BENCH fire_before(no listeners): {:.0} ns/op",
                 t.elapsed().as_nanos() as f64 / n as f64);

        // 2) Python subprocess handler round-trip (real SDK plugin).
        let pdir = dir.join("plugins").join("benchpy");
        std::fs::create_dir_all(&pdir).unwrap();
        let sdk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("sdk/python/velors.py");
        std::fs::copy(&sdk, pdir.join("velors.py")).unwrap();
        std::fs::write(pdir.join("main.py"), r#"
from velors import Plugin, on
class Bench(Plugin):
    @on("player.chat")
    def chat(self, e):
        if e.message == "ping":
            e.message = "pong"
if __name__ == "__main__":
    Bench().run()
"#).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "benchpy"
name = "BenchPy"
version = "1.0.0"
api = "0.1"
[runtime]
kind = "subprocess"
entry = "main.py"
"#).unwrap();
        mgr.load_all();
        assert!(mgr.has_listeners("player.chat", "before"),
                "bench plugin did not load");
        let n = 2_000;
        let mut samples = Vec::with_capacity(n);
        for _ in 0..n {
            let t = Instant::now();
            let out = mgr.fire_before("player.chat", json!({
                "player": {"id": 1, "name": "Bench", "op": true},
                "message": "ping", "cancelled": false}));
            samples.push(t.elapsed().as_nanos() as f64 / 1000.0);
            assert_eq!(out["message"], "pong");
        }
        let (avg, p95) = stats(samples);
        println!("BENCH fire_before(python handler): avg {:.1} us, p95 {:.1} us",
                 avg, p95);
        let _ = mgr.disable("benchpy");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn python_plugin_lifecycle_events_commands_scheduler_services() {
        if Command::new(python_exe()).arg("--version")
            .output().is_err()
        {
            eprintln!("python3 missing; skipping subprocess plugin test");
            return;
        }
        let dir = temp_dir("lifecycle");
        let pdir = dir.join("plugins").join("demo");
        std::fs::create_dir_all(&pdir).unwrap();
        let sdk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("sdk/python/velors.py");
        std::fs::copy(&sdk, pdir.join("velors.py")).unwrap();
        std::fs::write(pdir.join("main.py"), r#"
from velors import Plugin, on, command
class Demo(Plugin):
    def on_enable(self):
        self.register_service("demo.echo", lambda m, p: {"echo": p})
        self.scheduler.run_later(
            lambda: self.broadcast("task-ran"), delay_ticks=1)
    @on("player.chat", priority="low")
    def chat_low(self, e):
        e.message = e.message + "-low"
    @on("player.chat", priority="high", ignore_cancelled=True)
    def chat_high(self, e):
        if "block" in e.message:
            e.cancelled = True
        e.message = e.message + "-high"
    @on("block.break")
    def protect(self, e):
        if e.block == "minecraft:diamond_ore":
            e.cancelled = True
            e.player.send_message("protected")
    @command("demo", description="Demo command")
    def demo(self, sender, args):
        svc = self.call_service("demo.echo", "ping", {"n": 1})
        return f"demo {sender.name} {svc}"
if __name__ == "__main__":
    Demo().run()
"#).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
name = "Demo"
version = "1.0.0"
api = "0.1"
[runtime]
kind = "subprocess"
entry = "main.py"
[[commands]]
name = "demo"
description = "Demo command"
"#).unwrap();
        std::fs::write(pdir.join("config.default.toml"),
                       "greeting = \"hi\"\n").unwrap();
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.load_all();
        assert!(mgr.has_listeners("player.chat", "before"));
        assert!(pdir.join("config.toml").exists());
        assert!(pdir.join("data").is_dir());
        // Priority order low -> high, mutation chains.
        let out = mgr.fire_before("player.chat", json!({
            "player": {"id": 1, "name": "Steve", "op": false},
            "message": "hi", "cancelled": false}));
        assert_eq!(out["message"], "hi-low-high");
        assert_eq!(out["cancelled"], false);
        // Cancel + ignore_cancelled semantics.
        let out = mgr.fire_before("block.break", json!({
            "player": {"id": 1, "name": "Steve", "op": false},
            "block": "minecraft:diamond_ore", "cancelled": false,
            "drop_items": true}));
        assert_eq!(out["cancelled"], true);
        let actions = mgr.drain_actions();
        assert!(actions.iter().any(|a| {
            a["action"] == "player.send_message"
                && a["message"] == "protected"
        }), "actions: {:?}", actions);
        // Custom command + service round-trip.
        let msg = mgr.execute_plugin_command(
            "demo", "demo",
            json!({"id": 1, "name": "Steve", "op": false}), vec![])
            .unwrap();
        assert!(msg.contains("demo Steve"), "msg: {}", msg);
        assert!(msg.contains("echo"), "msg: {}", msg);
        // Scheduler task fires on tick and queues broadcast.
        mgr.tick(1);
        mgr.tick(2);
        let actions = mgr.drain_actions();
        assert!(actions.iter().any(|a| {
            a["action"] == "broadcast" && a["message"] == "task-ran"
        }), "actions: {:?}", actions);
        // /plugins list + hot reload (subprocess).
        assert!(mgr.plugins_command(&["list"]).contains("demo"));
        let out = mgr.reload(Some("demo"));
        assert!(out.contains("reloaded"), "reload: {}", out);
        assert!(mgr.has_listeners("player.chat", "before"));
        // Disable unregisters everything.
        mgr.disable("demo").unwrap();
        assert!(!mgr.has_listeners("player.chat", "before"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn api_compat_ranges() {
        assert!(api_compatible("0.1"));
        assert!(api_compatible("^0.1"));
        assert!(api_compatible("~0.1.0"));
        assert!(api_compatible("0.1.x"));
        assert!(api_compatible(">=0.1, <0.3"));
        assert!(api_compatible("*"));
        assert!(!api_compatible("0.2"));
        assert!(!api_compatible("^0.2"));
        assert!(!api_compatible(">=0.2"));
        assert!(!api_compatible("banana"));
        // Major-only forms name the whole 0.x line (`0.x`
        // used to demand minor 0 and refuse this host),
        // and a fourth component is not silently ignored.
        assert!(api_compatible("0.x"));
        assert!(api_compatible("0.*"));
        assert!(api_compatible("^0"));
        assert!(api_compatible("~0"));
        assert!(!api_compatible("1.x"));
        assert!(!api_compatible("0.2.x"));
        assert!(!api_compatible("0.1.0.4"));
        assert!(!api_compatible("0.1.0.x"));
        assert!(!api_compatible(">=0.1.0.4"));
    }

    #[test]
    fn bounded_plugin_lines_truncate_and_resync() {
        // Over-long line: kept prefix is capped/marked,
        // the tail is discarded, the next line is intact.
        let mut r = std::io::Cursor::new(
            b"abcdefghij\nnext\r\nlast".to_vec());
        assert_eq!(read_bounded_line(&mut r, 4).unwrap(),
                   Some("abcd…[truncated]".to_string()));
        assert_eq!(read_bounded_line(&mut r, 64).unwrap(),
                   Some("next".to_string()));
        assert_eq!(read_bounded_line(&mut r, 64).unwrap(),
                   Some("last".to_string()));
        assert_eq!(read_bounded_line(&mut r, 64).unwrap(), None);
        // Invalid UTF-8 is lossy, not a dead reader.
        let mut r = std::io::Cursor::new(
            vec![0xff, b'\n', b'o', b'k', b'\n']);
        assert!(read_bounded_line(&mut r, 64).unwrap()
            .unwrap().contains('\u{fffd}'));
        assert_eq!(read_bounded_line(&mut r, 64).unwrap(),
                   Some("ok".to_string()));
        // Empty line is a line; empty input is EOF.
        let mut r = std::io::Cursor::new(b"\n".to_vec());
        assert_eq!(read_bounded_line(&mut r, 64).unwrap(),
                   Some(String::new()));
        let mut r = std::io::Cursor::new(Vec::new());
        assert_eq!(read_bounded_line(&mut r, 64).unwrap(), None);
    }

    #[test]
    fn manifest_capabilities_deadline_cap_and_wasm() {
        let dir = temp_dir("caps");
        let pdir = dir.join("plugins").join("demo");
        std::fs::create_dir_all(&pdir).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
api = ">=0.1, <0.3"
[runtime]
kind = "subprocess"
entry = "main.py"
event_deadline_ms = 5000
[capabilities]
world_read = true
ui.forms = true
filesystem = "data"
[[commands]]
name = "ponly"
console = false
params = ["mode:enum(easy|hard):optional"]
"#).unwrap();
        let m = parse_manifest(&pdir).unwrap();
        assert_eq!(m.deadline_ms, MAX_DEADLINE_MS);
        assert!(m.has_capability("world.read"));
        assert!(m.has_capability("ui.forms"));
        assert!(m.has_capability("filesystem.data"));
        assert!(!m.has_capability("world.write"));
        assert!(!m.commands[0].console);
        assert_eq!(m.commands[0].params[0].1, "enum(easy|hard)");
        assert!(m.commands[0].params[0].2);
        // Unknown capability = manifest error, not silent denial.
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
[runtime]
entry = "main.py"
[capabilities]
world_red = true
"#).unwrap();
        assert!(parse_manifest(&pdir).is_err());
        // WASM kind recognised (honest load failure later).
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
[runtime]
entry = "demo.wasm"
"#).unwrap();
        assert_eq!(parse_manifest(&pdir).unwrap().runtime_kind, "wasm");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn typed_command_args() {
        let cmd = PluginCommand {
            name: "kit".into(), description: String::new(),
            usage: String::new(), aliases: vec![], permission: None,
            console: true,
            params: vec![
                ("count".into(), "int".into(), false),
                ("ratio".into(), "float".into(), false),
                ("flag".into(), "bool".into(), false),
                ("mode".into(), "enum(easy|hard)".into(), true),
                ("pos".into(), "blockpos".into(), true),
                ("item".into(), "item".into(), true),
                ("msg".into(), "message".into(), true),
            ],
        };
        let sender = json!({"name": "Steve",
            "position": {"x": 10, "y": 64, "z": -3}});
        let raw: Vec<String> = ["3", "1.5", "yes", "hard",
            "~", "~2", "~-1", "diamond", "hello", "world"]
            .iter().map(|s| s.to_string()).collect();
        let typed = parse_typed_args(&cmd, &raw, &sender).unwrap();
        assert_eq!(typed["count"], 3);
        assert_eq!(typed["ratio"], 1.5);
        assert_eq!(typed["flag"], true);
        assert_eq!(typed["mode"], "hard");
        assert_eq!(typed["pos"], json!({"x": 10, "y": 66, "z": -4}));
        assert_eq!(typed["item"], "minecraft:diamond");
        assert_eq!(typed["msg"], "hello world");
        // Missing optional = null; bad int / enum / extra = usage.
        let typed = parse_typed_args(
            &cmd, &["1".into(), "2".into(), "true".into()], &sender)
            .unwrap();
        assert_eq!(typed["mode"], json!(null));
        assert!(parse_typed_args(
            &cmd, &["x".into(), "2".into(), "true".into()], &sender)
            .unwrap_err().contains("usage: /kit"));
        assert!(parse_typed_args(
            &cmd, &["1".into(), "2".into(), "true".into(),
                    "medium".into()], &sender).is_err());
        // Upstream args adapters: enum canonicalises case,
        // float takes Java spellings, non-finite keeps its
        // own errors (finite / out of range, never success).
        let typed = parse_typed_args(
            &cmd, &["1".into(), "0x1.8p1".into(), "true".into(),
                    "HARD".into()], &sender).unwrap();
        assert_eq!(typed["ratio"], 3.0);
        assert_eq!(typed["mode"], "hard");
        assert!(parse_typed_args(
            &cmd, &["1".into(), "NaN".into(), "true".into()],
            &sender).unwrap_err().contains("must be finite"));
        assert!(parse_typed_args(
            &cmd, &["1".into(), "2".into(), "true".into(),
                    "hard".into(), "Infinity".into(),
                    "64".into(), "0".into()], &sender)
            .unwrap_err().contains("out of range"));
        assert!(parse_typed_args(&cmd, &[], &sender).is_err());
        assert!(is_console_sender(&console_sender()));
        // Quoted player name with a space stays one argument.
        assert_eq!(
            split_command_args(
                "givemoney \"Zahra 00\" 10000"),
            vec!["givemoney", "Zahra 00", "10000"]);
        assert_eq!(
            split_command_args("say \"a \\\"b\\\" c\""),
            vec!["say", "a \"b\" c"]);
    }

    #[test]
    fn world_spawn_api_validates_and_queues() {
        let dir = temp_dir("world-spawn-api");
        let mut mgr = PluginManager::new(dir.clone(), true);
        assert!(mgr.handle_host_call("demo", "world.get_spawn", &json!({}))
            .unwrap_err().starts_with("not_available:"));
        mgr.set_snapshot(json!([]), json!({"spawn_position": {
            "x": 1.5, "y": 64.0, "z": -2.5}}));
        assert_eq!(mgr.handle_host_call("demo", "world.get_spawn", &json!({}))
            .unwrap()["position"], json!({"x": 1.5, "y": 64.0, "z": -2.5}));
        for args in [json!({}), json!({"position": {"x": 0, "y": 64}}),
            json!({"position": {"x": 30_000_001, "y": 64, "z": 0}}),
            json!({"position": {"x": 0, "y": 320, "z": 0}}),
            json!({"dimension": 1, "position": {"x": 0, "y": 64, "z": 0}})] {
            assert!(mgr.handle_host_call("demo", "world.set_spawn", &args)
                .unwrap_err().starts_with("invalid_argument:"));
        }
        assert!(mgr.drain_actions().is_empty());
        assert_eq!(mgr.handle_host_call("demo", "world.set_spawn", &json!({
            "position": {"x": 5.5, "y": 70.0, "z": -4.5}})).unwrap()["queued"], true);
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0]["action"], "world.set_spawn");
        assert_eq!(actions[0]["position"], json!({"x": 5.5, "y": 70.0, "z": -4.5}));
        // A queued write must not fabricate a new live snapshot.
        assert_eq!(mgr.handle_host_call("demo", "world.get_spawn", &json!({}))
            .unwrap()["position"]["x"], 1.5);
        assert_eq!(wired_phases("world.spawn_change"), "before|after");
        assert_eq!(required_capability("world.get_spawn"), Some("world.read"));
        assert_eq!(required_capability("world.set_spawn"), Some("world.write"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn host_reads_forms_scoreboard_bossbar_and_capability_gate() {
        let dir = temp_dir("hostreads");
        let mut mgr = PluginManager::new(dir.clone(), true);
        // Snapshot data path (server.rs hook shape).
        mgr.set_snapshot(json!([{
            "id": 1, "name": "Steve", "op": false, "health": 17.5,
            "max_health": 20, "food": 18, "saturation": 5.0,
            "xp_level": 12, "xp_progress": 0.5, "xp_total": 300,
            "inventory": [{"slot": 0, "item": "minecraft:bread"}],
        }]), json!({"time_of_day": 6000, "weather": "rain",
                    "tick": 42}));
        mgr.set_world_snapshot(json!({
            "blocks": {"0:1,64,2": {"block": "minecraft:stone"}},
            "entities": [{"id": 7, "type": "minecraft:zombie",
                          "dimension": 0, "health": 20}],
        }));
        let call = |mgr: &mut PluginManager, c: &str, a: Json| {
            mgr.handle_host_call("demo", c, &a)
        };
        assert_eq!(call(&mut mgr, "world.get_block",
            json!({"x": 1, "y": 64, "z": 2})).unwrap()["block"],
            "minecraft:stone");
        // Unknown block: not_available, never invented air.
        assert!(call(&mut mgr, "world.get_block",
            json!({"x": 9, "y": 64, "z": 9})).unwrap_err()
            .starts_with("not_available:"));
        assert_eq!(call(&mut mgr, "world.get_time", json!({}))
            .unwrap()["time_of_day"], 6000);
        assert_eq!(call(&mut mgr, "world.get_weather", json!({}))
            .unwrap()["weather"], "rain");
        assert_eq!(call(&mut mgr, "player.health",
            json!({"player": "Steve"})).unwrap()["health"], 17.5);
        assert_eq!(call(&mut mgr, "player.xp",
            json!({"player": "Steve"})).unwrap()["level"], 12);
        assert_eq!(call(&mut mgr, "player.food",
            json!({"player": "Steve"})).unwrap()["food"], 18);
        assert_eq!(call(&mut mgr, "entity.get", json!({"id": 7}))
            .unwrap()["type"], "minecraft:zombie");
        assert!(call(&mut mgr, "world.set_weather",
            json!({"weather": "banana"})).is_err());
        // Callback (live) path wins over snapshot.
        mgr.set_host_callbacks(HostCallbacks {
            get_block: Some(Arc::new(|dim, x, y, z| Some(json!({
                "block": "minecraft:dirt", "dimension": dim,
                "position": {"x": x, "y": y, "z": z}})))),
            ..Default::default()
        });
        assert_eq!(call(&mut mgr, "world.get_block",
            json!({"x": 9, "y": 64, "z": 9})).unwrap()["block"],
            "minecraft:dirt");
        // Forms: validated, queued with form_id, response routed.
        let form = call(&mut mgr, "player.send_form", json!({
            "player": "Steve", "title": "Shop",
            "content": "Pick", "buttons": ["Bread", {"text": "Cake"}],
        })).unwrap();
        let form_id = form["form_id"].as_u64().unwrap();
        assert!(mgr.has_pending_forms());
        assert!(call(&mut mgr, "player.send_form", json!({
            "player": "Steve", "type": "banana"})).is_err());
        assert!(mgr.handle_form_response(
            json!({"name": "Steve"}), form_id, json!(0)));
        assert!(!mgr.handle_form_response(
            json!({"name": "Steve"}), form_id, json!(0)));
        // Scoreboard + bossbar mirror + queued actions.
        call(&mut mgr, "scoreboard.set_objective", json!({
            "objective": "coins", "display_name": "Coins",
            "slot": "sidebar"})).unwrap();
        call(&mut mgr, "scoreboard.set_score", json!({
            "objective": "coins", "entry": "Steve", "score": 42}))
            .unwrap();
        assert_eq!(call(&mut mgr, "scoreboard.get", json!({}))
            .unwrap()["objectives"]["coins"]["scores"]["Steve"], 42);
        call(&mut mgr, "bossbar.show", json!({
            "id": "raid", "title": "Raid", "health": 50,
            "color": "red"})).unwrap();
        assert_eq!(call(&mut mgr, "bossbar.get", json!({}))
            .unwrap()["bars"]["raid"]["health"], 0.5);
        let actions = mgr.drain_actions();
        for want in ["player.send_form", "scoreboard.set_objective",
                     "scoreboard.set_score", "bossbar.show"] {
            assert!(actions.iter().any(|a| a["action"] == want),
                    "missing queued {} in {:?}", want, actions);
        }
        // Capability gate: declared set denies undeclared calls.
        let pdir = dir.join("plugins").join("gated");
        std::fs::create_dir_all(&pdir).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "gated"
[runtime]
entry = "main.py"
[capabilities]
world_read = true
"#).unwrap();
        let manifest = parse_manifest(&pdir).unwrap();
        mgr.plugins.push(Plugin {
            manifest, dir: pdir, state: PluginState::Enabled,
            runtime: Runtime::None, strikes: 0, config: json!({}),
            kv: Default::default(), last_error: String::new(),
            stats: HandlerStats::default(), fingerprint: String::new(),
            rollback_dir: None,
        });
        assert!(mgr.handle_host_call("gated", "world.get_time",
            &json!({})).is_ok());
        let denied = mgr.handle_host_call("gated", "world.set_block",
            &json!({"block": "minecraft:tnt"})).unwrap_err();
        assert!(denied.starts_with("permission_denied:"), "{}", denied);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bossbar_resolve_player_borrowed_snapshot_semantics() {
        // Regression for borrowing the snapshot rows in
        // bossbar_resolve_player (was a deep clone of the
        // whole player snapshot per audience entry, plus
        // a name String allocated per non-matching row):
        // every resolution outcome must read as before,
        // including wrong-type/missing snapshot names.
        let snapshot = json!([
            {"id": 9, "name": 7},
            {"id": 3},
            {"id": 2, "name": "Alex"},
            {"id": 1, "name": "Steve"},
        ]);
        // Name: trimmed, case-insensitive, snapshot
        // casing wins; unknown names stay as given.
        assert_eq!(
            bossbar_resolve_player(&snapshot, &json!(" aLeX ")),
            Ok("Alex".to_string()));
        assert_eq!(
            bossbar_resolve_player(&snapshot, &json!("Offline")),
            Ok("Offline".to_string()));
        // Id: bare number and {id}; a row whose name is
        // wrong-type/missing cannot name the id, and an
        // unknown id refuses instead of broadcasting.
        assert_eq!(
            bossbar_resolve_player(&snapshot, &json!(2)),
            Ok("Alex".to_string()));
        assert_eq!(
            bossbar_resolve_player(
                &snapshot, &json!({"id": 1})),
            Ok("Steve".to_string()));
        for bad_id in [9, 3, 99] {
            assert!(bossbar_resolve_player(
                &snapshot, &json!(bad_id))
                .unwrap_err().contains("not_found:"),
                "id {}", bad_id);
        }
        // {name,id}: agreeing pair resolves, disagreeing
        // pair refuses, empty name beside a valid id
        // keeps the canonical-ref idiom, wrong-type
        // name never falls back to the id.
        assert_eq!(
            bossbar_resolve_player(&snapshot,
                &json!({"name": "alex", "id": 2})),
            Ok("Alex".to_string()));
        assert!(bossbar_resolve_player(&snapshot,
            &json!({"name": "Steve", "id": 2})).is_err());
        assert_eq!(
            bossbar_resolve_player(&snapshot,
                &json!({"name": "", "id": 2})),
            Ok("Alex".to_string()));
        assert!(bossbar_resolve_player(&snapshot,
            &json!({"name": 7, "id": 2})).is_err());
        // Non-array snapshot = nobody online: names stay
        // offline targets, ids refuse.
        let empty = json!({});
        assert_eq!(
            bossbar_resolve_player(&empty, &json!("Steve")),
            Ok("Steve".to_string()));
        assert!(bossbar_resolve_player(&empty, &json!(1))
            .unwrap_err().contains("not_found:"));
        // Audience parse over the same borrowed rows:
        // order kept, case-insensitive duplicates (here
        // the same player by name then by id) collapse.
        assert_eq!(
            bossbar_parse_audience(
                &json!({"players": ["alex", {"id": 2},
                                    "Steve"]}),
                &snapshot),
            Ok(Some(Some(vec![
                "Alex".to_string(),
                "Steve".to_string(),
            ]))));
    }

    #[test]
    fn bossbar_live_surface_merge_audience_isolation() {
        let dir = temp_dir("bossbar-live");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.set_snapshot(json!([
            {"id": 1, "name": "Steve"},
            {"id": 2, "name": "Alex"},
            {"id": 3, "name": "Zuri"},
        ]), json!({}));
        let call = |mgr: &mut PluginManager,
                    who: &str, c: &str, a: Json| {
            mgr.handle_host_call(who, c, &a)
        };
        // Multi-player audience fans out to one targeted leg
        // per player (id resolved + casing canonicalised);
        // grey is Bedrock colour 0, style aliases overlay.
        let out = call(&mut mgr, "demo", "bossbar.create", json!({
            "id": "raid", "title": "Raid", "value": 30,
            "max": 60, "color": "gray", "style": "notched_10",
            "players": [{"id": 1}, "alex"],
        })).unwrap();
        assert_eq!(out["bar"]["health"], 0.5);
        assert_eq!(out["bar"]["color"], "grey");
        assert_eq!(out["bar"]["players"],
                   json!(["Steve", "Alex"]));
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 2);
        assert!(actions.iter().all(|a|
            a["action"] == "bossbar.show"
                && a["color"] == "grey"
                && a["overlay"] == "notched_10"));
        assert_eq!(actions[0]["player"], "Steve");
        assert_eq!(actions[1]["player"], "Alex");
        // Partial update merges: omitted colour/overlay/
        // audience survive, only health changes; surviving
        // legs get full-state updates, the dropped player a
        // hide, the added player a show.
        call(&mut mgr, "demo", "bossbar.update", json!({
            "id": "raid", "health": 25,
            "players": ["Alex", "Zuri"],
        })).unwrap();
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 3, "{:?}", actions);
        assert_eq!(actions[0]["action"], "bossbar.hide");
        assert_eq!(actions[1]["action"], "bossbar.update");
        assert_eq!(actions[1]["player"], "Alex");
        assert_eq!(actions[1]["color"], "grey");
        assert_eq!(actions[1]["title"], "Raid");
        assert_eq!(actions[1]["health"], 0.25);
        assert_eq!(actions[2]["action"], "bossbar.show");
        assert_eq!(actions[2]["player"], "Zuri");
        // Cross-plugin isolation: same id, separate mirror;
        // the other plugin's hide cannot touch demo's bar.
        call(&mut mgr, "other", "bossbar.show", json!({
            "id": "raid", "title": "Other"})).unwrap();
        mgr.drain_actions();
        assert_eq!(call(&mut mgr, "other", "bossbar.get",
            json!({})).unwrap()["bars"]["raid"]["title"],
            "Other");
        call(&mut mgr, "other", "bossbar.remove",
             json!({"id": "raid"})).unwrap();
        mgr.drain_actions();
        assert_eq!(call(&mut mgr, "demo", "bossbar.list",
            json!({"id": "raid"})).unwrap()
            ["bars"]["raid"]["title"], "Raid");
        // Refusals instead of silent broadcast/reset.
        for (args, why) in [
            (json!({"id": "x", "player": {"id": 99}}), "id"),
            (json!({"id": "x", "health": "half"}), "health"),
            (json!({"id": "x", "darken_screen": true}), "dark"),
            (json!({"id": "bad\u{1}id"}), "control"),
            (json!({"id": "x", "player": "Steve",
                    "players": ["Alex"]}), "both"),
        ] {
            assert!(call(&mut mgr, "demo", "bossbar.show", args)
                .is_err(), "{}", why);
        }
        assert!(mgr.drain_actions().is_empty());
        // visible:false hides legs but keeps the bar; updates
        // while invisible queue nothing; show re-shows.
        call(&mut mgr, "demo", "bossbar.update", json!({
            "id": "raid", "visible": false})).unwrap();
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 2);
        assert!(actions.iter()
            .all(|a| a["action"] == "bossbar.hide"));
        call(&mut mgr, "demo", "bossbar.update", json!({
            "id": "raid", "title": "Raid 2"})).unwrap();
        assert!(mgr.drain_actions().is_empty());
        let out = call(&mut mgr, "demo", "bossbar.show",
            json!({"id": "raid"})).unwrap();
        assert_eq!(out["bar"]["title"], "Raid 2");
        assert_eq!(out["bar"]["visible"], true);
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 2);
        assert!(actions.iter()
            .all(|a| a["action"] == "bossbar.show"));
        // Scoped hide on a broadcast bar converts the rest of
        // the online audience to targeted legs.
        call(&mut mgr, "demo", "bossbar.show", json!({
            "id": "all", "title": "All"})).unwrap();
        mgr.drain_actions();
        let out = call(&mut mgr, "demo", "bossbar.hide", json!({
            "id": "all", "player": "Steve"})).unwrap();
        assert_eq!(out["bar"]["players"],
                   json!(["Alex", "Zuri"]));
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 3, "{:?}", actions);
        assert_eq!(actions[0]["action"], "bossbar.hide");
        assert_eq!(actions[0]["id"], "all");
        assert!(actions[1..].iter()
            .all(|a| a["action"] == "bossbar.show"));
        // Disable cleanup hides every visible leg and drops
        // the mirror (no stuck bars).
        mgr.cleanup_registrations("demo", false);
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 4, "{:?}", actions);
        assert!(actions.iter()
            .all(|a| a["action"] == "bossbar.hide"));
        assert_eq!(call(&mut mgr, "demo", "bossbar.get",
            json!({})).unwrap()["bars"], json!({}));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn form_response_requires_the_addressed_player() {
        let dir = temp_dir("formresponder");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.set_snapshot(json!([
            {"id": 1, "name": "Steve"},
            {"id": 2, "name": "Mallory"},
        ]), json!({}));
        let send = |mgr: &mut PluginManager, player: Json| {
            mgr.handle_host_call("demo", "player.send_form", &json!({
                "player": player, "title": "Shop",
                "buttons": ["Bread"],
            }))
        };
        // Form addressed to Steve: Mallory guessing the
        // (sequential) form_id cannot answer it, and her
        // attempt does not consume Steve's pending form.
        let form_id = send(&mut mgr, json!("Steve")).unwrap()
            ["form_id"].as_u64().unwrap();
        assert!(!mgr.handle_form_response(
            json!({"name": "Mallory"}), form_id, json!(0)));
        assert!(mgr.has_pending_forms(),
                "wrong responder must not consume the form");
        // Nameless responder record: also refused, kept.
        assert!(!mgr.handle_form_response(
            json!({"id": 2}), form_id, json!(0)));
        assert!(mgr.has_pending_forms());
        // The addressed player answers (name match is
        // case-insensitive, as elsewhere for players);
        // a replay of the same id is then stale.
        assert!(mgr.handle_form_response(
            json!({"name": "steve"}), form_id, json!(0)));
        assert!(!mgr.has_pending_forms());
        assert!(!mgr.handle_form_response(
            json!({"name": "Steve"}), form_id, json!(0)));
        // Id-only addressee resolves through the snapshot
        // and is bound the same way.
        let form_id = send(&mut mgr, json!({"id": 1})).unwrap()
            ["form_id"].as_u64().unwrap();
        assert!(!mgr.handle_form_response(
            json!({"name": "Mallory"}), form_id, json!(0)));
        assert!(mgr.handle_form_response(
            json!({"name": "Steve"}), form_id, json!(0)));
        // Unidentifiable addressee: refused at send time,
        // never queued answerable-by-anyone.
        assert!(send(&mut mgr, json!({"id": 999})).is_err());
        assert!(send(&mut mgr, json!("")).is_err());
        assert!(!mgr.has_pending_forms());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn explicit_form_id_collision_and_overflow_refused() {
        let dir = temp_dir("formidcollision");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.set_snapshot(json!([
            {"id": 1, "name": "Steve"},
            {"id": 2, "name": "Mallory"},
        ]), json!({}));
        let send = |mgr: &mut PluginManager, plugin: &str,
                    player: &str, form_id: Option<u64>| {
            let mut args = json!({
                "player": player, "title": "Shop",
                "buttons": ["Bread"],
            });
            if let Some(id) = form_id {
                args["form_id"] = json!(id);
            }
            mgr.handle_host_call(plugin, "player.send_form", &args)
        };
        // Explicit id accepted and bound to its owner/player.
        let sent = send(&mut mgr, "demo", "Steve", Some(100))
            .unwrap();
        assert_eq!(sent["form_id"], 100);
        // Another plugin naming a different player cannot
        // overwrite the pending binding (response hijack /
        // consume-DoS), and neither can the owning plugin
        // rebind it to someone else.
        for (plugin, player) in
            [("other", "Mallory"), ("demo", "Mallory")]
        {
            let err = send(&mut mgr, plugin, player, Some(100))
                .unwrap_err();
            assert!(err.contains("already pending"), "{}", err);
        }
        assert_eq!(
            mgr.pending_forms.get(&100),
            Some(&("demo".to_string(), "Steve".to_string())),
            "collision must leave the original binding intact");
        assert!(!mgr.handle_form_response(
            json!({"name": "Mallory"}), 100, json!(0)));
        assert!(mgr.handle_form_response(
            json!({"name": "Steve"}), 100, json!(0)));
        // Refusals did not move the allocator: the next
        // automatic id follows the accepted explicit one.
        let sent = send(&mut mgr, "demo", "Steve", None).unwrap();
        assert_eq!(sent["form_id"], 101);
        assert!(mgr.handle_form_response(
            json!({"name": "Steve"}), 101, json!(0)));
        // Automatic allocation never reissues a pending id,
        // even if the allocator is pointed at one.
        send(&mut mgr, "demo", "Steve", Some(7)).unwrap();
        mgr.next_form_id = 7;
        let sent = send(&mut mgr, "demo", "Steve", None).unwrap();
        assert_eq!(sent["form_id"], 8);
        // Overflow: u64::MAX is reserved and refused, with
        // no pending entry created and no allocator wrap.
        let err = send(&mut mgr, "demo", "Steve", Some(u64::MAX))
            .unwrap_err();
        assert!(err.contains("overflow"), "{}", err);
        assert!(!mgr.pending_forms.contains_key(&u64::MAX));
        // The largest usable explicit id still works; after
        // it the automatic allocator is exhausted and
        // refuses instead of wrapping to a reused id, while
        // the pending form stays answerable by its player.
        send(&mut mgr, "demo", "Steve", Some(u64::MAX - 1))
            .unwrap();
        let err = send(&mut mgr, "demo", "Steve", None)
            .unwrap_err();
        assert!(err.contains("exhausted"), "{}", err);
        assert!(!mgr.handle_form_response(
            json!({"name": "Mallory"}), u64::MAX - 1, json!(0)));
        assert!(mgr.handle_form_response(
            json!({"name": "Steve"}), u64::MAX - 1, json!(0)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn watchdog_stats_and_platform_support() {
        let mut stats = HandlerStats::default();
        assert!(!stats.record(Duration::from_millis(5), 250));
        assert!(stats.record(Duration::from_millis(300), 250));
        assert_eq!(stats.calls, 2);
        assert_eq!(stats.overruns, 1);
        let watchdog = Watchdog::default();
        let mut started = false;
        watchdog.ensure_thread(&mut started);
        assert!(started);
        let gen = watchdog.begin("demo", "event player.chat", 10);
        std::thread::sleep(Duration::from_millis(30));
        watchdog.end(gen);
        watchdog.stop.store(true, Ordering::SeqCst);
        let support = platform_plugin_support();
        assert_eq!(support["wasm"], false);
        assert_eq!(support["api"], PLUGIN_API_VERSION);
        if !cfg!(target_os = "android") {
            assert_eq!(support["subprocess"], true);
            assert_eq!(support["native"], true);
        }
    }

    #[test]
    fn python_typed_console_and_transactional_reload() {
        if Command::new(python_exe()).arg("--version")
            .output().is_err()
        {
            eprintln!("python3 missing; skipping subprocess plugin test");
            return;
        }
        let dir = temp_dir("txreload");
        let pdir = dir.join("plugins").join("demo");
        std::fs::create_dir_all(&pdir).unwrap();
        let sdk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("sdk/python/velors.py");
        std::fs::copy(&sdk, pdir.join("velors.py")).unwrap();
        let good = r#"
from velors import Plugin, on, command
class Demo(Plugin):
    @on("player.chat")
    def chat(self, e):
        if e.message == "ping":
            e.message = "pong-v1"
    @command("kit", description="Kit",
             params=["count:int", "mode:enum(easy|hard):optional"])
    def kit(self, sender, args):
        return f"kit {sender.name} {args}"
    @command("ponly", description="Player only")
    def ponly(self, sender, args):
        return "ponly ok"
if __name__ == "__main__":
    Demo().run()
"#;
        std::fs::write(pdir.join("main.py"), good).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
name = "Demo"
version = "1.0.0"
api = "^0.1"
[runtime]
kind = "subprocess"
entry = "main.py"
[[commands]]
name = "kit"
description = "Kit"
params = ["count:int", "mode:enum(easy|hard):optional"]
[[commands]]
name = "ponly"
description = "Player only"
console = false
"#).unwrap();
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.load_all();
        assert!(mgr.has_listeners("player.chat", "before"));
        // Typed validation happens before the handler.
        assert!(mgr.execute_plugin_command(
            "demo", "kit", json!({"name": "Steve"}),
            vec!["banana".into()]).unwrap_err().contains("usage"));
        let msg = mgr.execute_plugin_command(
            "demo", "kit", json!({"name": "Steve"}),
            vec!["3".into(), "hard".into()]).unwrap();
        assert!(msg.contains("kit Steve"), "msg: {}", msg);
        // Console sender + player-only gate.
        let msg = mgr.execute_console_command("kit 2 easy").unwrap();
        assert!(msg.contains("CONSOLE"), "msg: {}", msg);
        assert!(mgr.execute_console_command("ponly").unwrap_err()
            .contains("player-only"));
        // Broken manifest: reload aborts, old version keeps running.
        std::fs::write(pdir.join("velors-plugin.toml"),
                       "this is [not toml").unwrap();
        let out = mgr.reload(Some("demo"));
        assert!(out.contains("aborted"), "reload: {}", out);
        assert!(mgr.has_listeners("player.chat", "before"));
        // Restore manifest, break on_enable: rollback to old code.
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
name = "Demo"
version = "2.0.0"
api = "^0.1"
[runtime]
kind = "subprocess"
entry = "main.py"
[[commands]]
name = "kit"
description = "Kit"
params = ["count:int", "mode:enum(easy|hard):optional"]
"#).unwrap();
        std::fs::write(pdir.join("main.py"), r#"
from velors import Plugin, on
class Demo(Plugin):
    def on_enable(self):
        raise RuntimeError("boom-v2")
    @on("player.chat")
    def chat(self, e):
        e.message = "pong-v2-broken"
if __name__ == "__main__":
    Demo().run()
"#).unwrap();
        let out = mgr.reload(Some("demo"));
        assert!(out.contains("rolled back"), "reload: {}", out);
        assert!(mgr.has_listeners("player.chat", "before"));
        let ev = mgr.fire_before("player.chat", json!({
            "player": {"id": 1, "name": "Steve"},
            "message": "ping", "cancelled": false}));
        assert_eq!(ev["message"], "pong-v1");
        // Fix the code: reload succeeds with new behaviour.
        std::fs::write(pdir.join("main.py"),
                       good.replace("pong-v1", "pong-v3")).unwrap();
        let out = mgr.reload(Some("demo"));
        assert!(out.contains("reloaded"), "reload: {}", out);
        let ev = mgr.fire_before("player.chat", json!({
            "player": {"id": 1, "name": "Steve"},
            "message": "ping", "cancelled": false}));
        assert_eq!(ev["message"], "pong-v3");
        // Stats recorded for handler calls.
        let stats = mgr.handle_host_call(
            "demo", "plugin.stats", &json!({})).unwrap();
        assert!(stats["calls"].as_u64().unwrap() >= 2);
        mgr.disable("demo").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn event_name_variants_custom_spoof_and_cancelled_types() {
        // Separator/case variants of a canonical name are
        // that builtin event, not a custom lookalike.
        for (alias, canonical) in [
            ("player.heldItemChange", "player.held_item_change"),
            ("player-held-item-change", "player.held_item_change"),
            ("player_held_item_change", "player.held_item_change"),
            ("blockBreak", "block.break"),
            ("myplugin.custom_thing", "myplugin.custom_thing"),
        ] {
            assert_eq!(normalize_event_name(alias), canonical,
                "alias {}", alias);
        }
        // Squashed catalog names are unique, so the variant
        // mapping above can never be ambiguous.
        let mut squashed = HashSet::new();
        for e in EVENT_CATALOG {
            let key: String = e.name.chars()
                .filter(|c| c.is_ascii_alphanumeric()).collect();
            assert!(squashed.insert(key), "squash clash {}", e.name);
        }
        // Wildcards match real actions only, never a fired
        // wildcard or an empty action segment.
        assert!(event_matches("player.*", "player.move"));
        assert!(event_matches("demo.*", "demo.custom.thing"));
        assert!(!event_matches("player.*", "player."));
        assert!(!event_matches("player.*", "player..move"));
        assert!(!event_matches("*", "*"));
        assert!(!event_matches("player.*", "player.*"));
        assert!(!event_matches("*", ""));
        // Custom-event names: own namespace only.
        assert!(custom_event_name_error("demo.custom").is_none());
        assert!(custom_event_name_error("demo").is_none());
        for bad in ["player.join", "player.my_event",
                    "player.join.extra", "block.custom", "*",
                    "player.*", "demo.*", "demo..x", ".demo.x",
                    "demo. x", "-demo.x", ""] {
            assert!(custom_event_name_error(
                &normalize_event_name(bad)).is_some(),
                "{:?} must be refused as custom", bad);
        }
        // Category filter is case/whitespace tolerant.
        let player = event_catalog_json(Some(" Player "));
        assert!(player.as_array().unwrap().iter()
            .all(|e| e["category"] == "player"));
        assert!(!player.as_array().unwrap().is_empty());
        assert_eq!(event_catalog_json(Some("nope"))
            .as_array().unwrap().len(), 0);
        // fire_custom refuses spoof shapes end-to-end and
        // stamps a bool cancelled/_cancellable on success.
        let dir = temp_dir("evspoof");
        let mut mgr = PluginManager::new(dir.clone(), true);
        for bad in ["player.my_event", "*", "demo.*",
                    "player.heldItemChange"] {
            assert!(mgr.handle_host_call("demo",
                "events.fire_custom",
                &json!({"event": bad, "data": {}})).is_err(),
                "fire_custom {:?} must refuse", bad);
        }
        let out = mgr.handle_host_call("demo",
            "events.fire_custom",
            &json!({"event": "demo.custom",
                    "data": {"cancelled": "yes",
                             "_cancellable": false}})).unwrap();
        assert_eq!(out["cancelled"], false);
        assert_eq!(out["_cancellable"], true);
        assert_eq!(out["_event"], "demo.custom");
        // Builtin before with a non-bool cancelled seed is
        // normalised, and _cancellable is the catalog truth.
        let ev = mgr.fire_before("player.chat",
            json!({"message": "hi", "cancelled": "yes"}));
        assert_eq!(ev["cancelled"], false);
        assert_eq!(ev["_cancellable"], true);
        let ev = mgr.fire_before("player.quit",
            json!({"reason": "left", "cancelled": true}));
        assert_eq!(ev["cancelled"], false);
        assert_eq!(ev["_cancellable"], false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn event_catalog_complete_and_consistent() {
        // Paper/PocketMine audit (072): every category present,
        // names unique + canonical, aliases resolve, wired set
        // is exactly what server.rs fires today.
        let mut seen = HashSet::new();
        for e in EVENT_CATALOG {
            assert!(seen.insert(e.name), "duplicate {}", e.name);
            assert_eq!(normalize_event_name(e.name), e.name);
            assert!(e.name.starts_with(&format!("{}.", e.category)),
                "{} not in category {}", e.name, e.category);
            assert!(matches!(e.phases,
                "before" | "after" | "before|after"), "{}", e.name);
            if e.cancellable {
                assert!(e.phases.contains("before"),
                    "{} cancellable but no before phase", e.name);
            }
            assert!(!e.payload.is_empty() && !e.wiring.is_empty()
                && !e.equivalent.is_empty(), "{}", e.name);
        }
        for cat in ["player", "block", "entity", "inventory",
                    "world", "server", "plugin"] {
            assert!(EVENT_CATALOG.iter()
                .filter(|e| e.category == cat).count() >= 3,
                "category {} too thin", cat);
        }
        assert!(EVENT_CATALOG.len() >= 90,
            "catalog shrank: {}", EVENT_CATALOG.len());
        let wired: Vec<&str> = EVENT_CATALOG.iter()
            .filter(|e| e.wired).map(|e| e.name).collect();
        for want in ["player.pre_login", "player.join",
                     "player.quit", "player.chat", "player.command",
                     "player.death", "player.respawn", "block.break",
                     "block.place", "entity.spawn", "entity.damage",
                     "entity.death", "inventory.click",
                     "form.response", "plugin.enable"] {
            assert!(wired.contains(&want), "{} should be wired", want);
        }
        // Paper/PocketMine names from any SDK mean the same event.
        for (alias, canonical) in [
            ("PlayerMoveEvent", "player.move"),
            ("AsyncPlayerChatEvent", "player.chat"),
            ("org.bukkit.event.block.BlockBreakEvent", "block.break"),
            ("EntityDamageByEntityEvent", "entity.damage"),
            ("InventoryClickEvent", "inventory.click"),
            ("player_move", "player.move"),
            ("PlayerInteractEvent", "player.interact"),
            ("ChunkLoadEvent", "world.chunk_load"),
            ("ServerListPingEvent", "server.ping"),
            ("player.*", "player.*"), ("*", "*"),
            ("myplugin.custom_thing", "myplugin.custom_thing"),
        ] {
            assert_eq!(normalize_event_name(alias), canonical,
                "alias {}", alias);
        }
        assert!(event_matches("player.*", "player.move"));
        assert!(!event_matches("player.*", "block.break"));
        assert!(event_matches("*", "block.break"));
        assert!(!event_matches("player.move", "player.chat"));
        assert_eq!(priority_rank("monitor"), 5);
        assert_eq!(priority_rank("0"), 0);
        assert_eq!(priority_name(4), "highest");
    }

    #[test]
    fn new_events_dispatch_alias_wildcard_mutation_rules() {
        if Command::new(python_exe()).arg("--version")
            .output().is_err()
        {
            eprintln!("python3 missing; skipping subprocess test");
            return;
        }
        let dir = temp_dir("events072");
        let pdir = dir.join("plugins").join("demo");
        std::fs::create_dir_all(&pdir).unwrap();
        let sdk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("sdk/python/velors.py");
        std::fs::copy(&sdk, pdir.join("velors.py")).unwrap();
        std::fs::write(pdir.join("main.py"), r#"
from velors import Plugin, on
class Demo(Plugin):
    @on("PlayerMoveEvent", priority="high")
    def move(self, e):
        # Mutable: to_position. Identity fields must be restored.
        e.to_position = {"x": 1, "y": 64, "z": 1}
        e.player = {"name": "Hacked", "op": True}
        e.from_pos = {"x": 9, "y": 9, "z": 9}
    @on("player.*", phase="after")
    def any_player_after(self, e):
        self.host_call("kv.set", key="wild",
                       value=e.data.get("_event"))
    @on("inventory.craft")
    def craft(self, e):
        e.result = "minecraft:diamond"
        e.cancelled = True
    @on("player.quit")
    def quit_before(self, e):
        e.cancelled = True
    @on("demo.custom")
    def custom(self, e):
        e.answer = 42
if __name__ == "__main__":
    Demo().run()
"#).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
name = "Demo"
version = "1.0.0"
api = "^0.1"
[runtime]
kind = "subprocess"
entry = "main.py"
"#).unwrap();
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.load_all();
        // Alias registration is canonical server-side.
        assert!(mgr.has_listeners("player.move", "before"));
        assert!(mgr.has_listeners("PlayerMoveEvent", "before"));
        assert!(mgr.has_listeners("player.chat", "after"),
            "wildcard player.* should match");
        assert!(!mgr.has_listeners("block.break", "after"));
        // New (not yet server-wired) event dispatches end-to-end:
        // mutable field honoured, identity fields restored.
        let ev = mgr.fire_before("player.move", json!({
            "player": {"id": 1, "name": "Steve", "op": false},
            "from_position": {"x": 0, "y": 64, "z": 0},
            "from_pos": {"x": 0, "y": 64, "z": 0},
            "to_position": {"x": 5, "y": 64, "z": 5}}));
        assert_eq!(ev["to_position"]["x"], 1);
        assert_eq!(ev["player"]["name"], "Steve",
            "identity field must be restored: {}", ev);
        assert_eq!(ev["from_pos"]["x"], 0);
        assert_eq!(ev["_event"], "player.move");
        assert_eq!(ev["_cancellable"], true);
        // Cancellable new event.
        let ev = mgr.fire_before("inventory.craft", json!({
            "player": {"name": "Steve"},
            "result": "minecraft:stick", "count": 4}));
        assert_eq!(ev["result"], "minecraft:diamond");
        assert_eq!(ev["cancelled"], true);
        assert_eq!(ev["count"], 4);
        // Non-cancellable: handler cannot cancel a quit.
        let ev = mgr.fire_before("player.quit", json!({
            "player": {"name": "Steve"}, "reason": "left"}));
        assert_eq!(ev["cancelled"], false);
        // Wildcard after-handler ran (kv side effect via poll).
        mgr.fire_after("player.chat", json!({
            "player": {"name": "Steve"}, "message": "hi"}));
        for _ in 0..50 {
            mgr.poll();
            let v = mgr.handle_host_call("demo", "kv.get",
                &json!({"key": "wild"})).unwrap();
            if v["value"] == "player.chat" {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let v = mgr.handle_host_call("demo", "kv.get",
            &json!({"key": "wild"})).unwrap();
        assert_eq!(v["value"], "player.chat");
        // Custom events: free-form mutation, builtin spoof refused.
        let out = mgr.handle_host_call("demo", "events.fire_custom",
            &json!({"event": "demo.custom", "data": {}})).unwrap();
        assert_eq!(out["answer"], 42);
        assert!(mgr.handle_host_call("demo", "events.fire_custom",
            &json!({"event": "player.join", "data": {}}))
            .unwrap_err().contains("builtin"));
        assert!(mgr.handle_host_call("demo", "events.fire_custom",
            &json!({"event": "PlayerJoinEvent", "data": {}}))
            .unwrap_err().contains("builtin"));
        // Catalog introspection host calls.
        let list = mgr.handle_host_call("demo", "events.list",
            &json!({"category": "player"})).unwrap();
        assert!(list.as_array().unwrap().len() >= 30);
        let info = mgr.handle_host_call("demo", "events.info",
            &json!({"event": "PlayerMoveEvent"})).unwrap();
        assert_eq!(info["name"], "player.move");
        assert_eq!(info["wired"], true); // 072 integrator wired player.move
        assert!(info["wiring"].as_str().unwrap()
            .contains("handle_move"));
        // events.counts: derived, never hand-typed; the
        // split must sum to wired and the queue stays named.
        let counts = mgr.handle_host_call("demo", "events.counts",
            &json!({})).unwrap();
        let (catalog, wired, next, unqueued) = event_counts();
        assert_eq!(counts["catalog"].as_u64().unwrap(),
            catalog as u64);
        assert_eq!(counts["wired"].as_u64().unwrap(),
            wired as u64);
        assert_eq!(counts["next_wave"].as_u64().unwrap(),
            next as u64);
        assert_eq!(counts["unqueued"].as_u64().unwrap(),
            unqueued as u64);
        assert_eq!(counts["wired_before_after"].as_u64().unwrap()
            + counts["wired_before_only"].as_u64().unwrap()
            + counts["wired_after_only"].as_u64().unwrap(),
            wired as u64);
        assert_eq!(counts["next_wave_events"],
            json!(NEXT_WAVE_EVENTS));
        // Derived honesty breakdown (2026-12-16 re-audit):
        // exact pins, so a promotion must move them in the
        // same change; identities must hold regardless.
        assert_eq!(counts["unwired"], 120);
        assert_eq!(counts["before_wired"], 66);
        assert_eq!(counts["after_wired"], 94);
        assert_eq!(counts["cancellable_catalog"], 189);
        assert_eq!(counts["cancellable_today"], 65);
        assert_eq!(counts["cancellable_not_honoured"], 124);
        // Mutable honesty (2026-12-16): catalog contract
        // vs before-wired vs rewritable today; the
        // not-honoured table is the only subtraction, and
        // identities must hold regardless of the pins.
        assert_eq!(counts["mutable_catalog"], 144);
        assert_eq!(counts["mutable_catalog_fields"], 194);
        assert_eq!(counts["mutable_before_wired"], 59);
        assert_eq!(counts["mutable_before_wired_fields"], 88);
        assert_eq!(counts["mutable_today"], 53);
        assert_eq!(counts["mutable_today_fields"], 72);
        assert_eq!(counts["mutable_not_before_wired"], 85);
        assert_eq!(counts["mutable_rewrite_not_honoured"], 14);
        assert_eq!(
            counts["mutable_rewrite_not_honoured_fields"], 16);
        assert_eq!(counts["mutable_before_wired"].as_u64()
                .unwrap()
            + counts["mutable_not_before_wired"].as_u64()
                .unwrap(),
            counts["mutable_catalog"].as_u64().unwrap());
        assert_eq!(counts["mutable_today_fields"].as_u64()
                .unwrap()
            + counts["mutable_rewrite_not_honoured_fields"]
                .as_u64().unwrap(),
            counts["mutable_before_wired_fields"].as_u64()
                .unwrap());
        // Per-event mutable_today: fully denied rows are
        // empty, partial rows keep only honoured fields,
        // after-only/unwired/unknown are empty.
        assert!(mutable_today("block.place").is_empty());
        assert!(mutable_today("player.trade").is_empty());
        assert_eq!(mutable_today("player.fish"),
            vec!["catch"]);
        assert_eq!(mutable_today("inventory.craft"),
            vec!["count"]);
        assert_eq!(mutable_rewrite_not_honoured(
            "inventory.anvil"),
            vec!["result", "rename"].as_slice());
        assert!(mutable_today("entity.death").is_empty());
        assert!(mutable_today("inventory.smelt").is_empty());
        assert!(mutable_today("no.such_event").is_empty());
        // Table <-> catalog wiring text cannot drift:
        // every denied row is before-wired, denies only
        // declared mutable fields, and its wiring text
        // still names the gap; every catalog row splits
        // mutable into today + denied exactly when its
        // before phase is wired.
        for (name, fields) in MUTABLE_REWRITE_NOT_HONOURED {
            let def = event_def(name)
                .unwrap_or_else(|| panic!("{} missing", name));
            assert!(phase_wired(name, "before"), "{}", name);
            for f in *fields {
                assert!(def.mutable.contains(f),
                    "{} {}", name, f);
            }
            assert!(def.wiring.contains("NOT honoured")
                || def.wiring.contains("does NOT honour"),
                "{} wiring: {}", name, def.wiring);
        }
        for e in EVENT_CATALOG {
            let today = mutable_today(e.name);
            let denied = mutable_rewrite_not_honoured(e.name);
            if phase_wired(e.name, "before") {
                assert_eq!(today.len() + denied.len(),
                    e.mutable.len(), "{}", e.name);
            } else {
                assert!(today.is_empty(), "{}", e.name);
                assert!(denied.is_empty(), "{}", e.name);
            }
            for f in &today {
                assert!(e.mutable.contains(f), "{}", e.name);
                assert!(!denied.contains(f), "{}", e.name);
            }
        }
        assert_eq!(counts["wired"].as_u64().unwrap()
            + counts["unwired"].as_u64().unwrap(),
            catalog as u64);
        assert_eq!(counts["cancellable_today"].as_u64().unwrap()
            + counts["cancellable_not_honoured"]
                .as_u64().unwrap(),
            counts["cancellable_catalog"].as_u64().unwrap());
        // before_wired = both + before-only (57 + 9);
        // the one before-wired non-cancellable event is
        // server.shutdown, hence 66 vs 65 cancellable.
        assert_eq!(counts["before_wired"].as_u64().unwrap(),
            counts["wired_before_after"].as_u64().unwrap()
            + counts["wired_before_only"].as_u64().unwrap());
        assert!(phase_wired("server.shutdown", "before"));
        assert!(!cancellable_today("server.shutdown"));
        // Per-category rows sum to the totals and keep
        // zero-wired categories visible (vehicle/hanging).
        let cats = counts["by_category"].as_array().unwrap();
        let sum = |key: &str| cats.iter()
            .map(|c| c[key].as_u64().unwrap()).sum::<u64>();
        assert_eq!(sum("catalog"), catalog as u64);
        assert_eq!(sum("wired"), wired as u64);
        assert_eq!(sum("unwired"), 120);
        for (cat, total, wired_in) in [
            ("player", 63, 38), ("entity", 55, 19),
            ("block", 36, 8), ("inventory", 20, 11),
            ("world", 18, 12), ("server", 12, 5),
            ("vehicle", 8, 0), ("hanging", 2, 0),
        ] {
            let row = cats.iter()
                .find(|c| c["category"] == cat)
                .unwrap_or_else(|| panic!("{} row missing", cat));
            assert_eq!(row["catalog"], total, "{}", cat);
            assert_eq!(row["wired"], wired_in, "{}", cat);
            assert_eq!(row["unwired"].as_u64().unwrap(),
                total - wired_in, "{}", cat);
        }
        let plugins = mgr.handle_host_call("demo", "plugin.list",
            &json!({})).unwrap();
        assert_eq!(plugins[0]["id"], "demo");
        // /plugins events surface.
        let text = mgr.plugins_command(&["events", "player"]);
        assert!(text.contains("player.move"), "{}", text);
        assert!(text.contains("NOT WIRED"), "{}", text);
        mgr.disable("demo").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_host_calls_validate_queue_and_capabilities() {
        let dir = temp_dir("host072");
        let mut mgr = PluginManager::new(dir.clone(), true);
        let call = |mgr: &mut PluginManager, name: &str, args: Json| {
            mgr.handle_host_call("demo", name, &args)
        };
        // Valid queued writes land in the action queue.
        for (name, args) in [
            ("player.send_actionbar",
             json!({"player": "Steve", "message": "hi"})),
            ("player.add_effect",
             json!({"player": "Steve", "effect": "speed",
                    "duration": 200, "amplifier": 1})),
            ("player.set_velocity",
             json!({"player": "Steve",
                    "velocity": {"x": 0, "y": 1, "z": 0}})),
            ("inventory.set_item",
             json!({"player": "Steve", "slot": 0,
                    "item": "minecraft:diamond", "count": 1})),
            ("entity.teleport",
             json!({"id": 7, "position": {"x": 0, "y": 64, "z": 0}})),
            ("world.create_explosion",
             json!({"position": {"x": 0, "y": 64, "z": 0},
                    "radius": 4})),
            ("world.play_sound",
             json!({"sound": "random.levelup",
                    "position": {"x": 0, "y": 64, "z": 0}})),
            ("scoreboard.team_create",
             json!({"team": "red", "prefix": "[R] "})),
            ("server.save", json!({})),
        ] {
            let out = call(&mut mgr, name, args)
                .unwrap_or_else(|e| panic!("{}: {}", name, e));
            assert_eq!(out["queued"], true, "{}", name);
        }
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 9);
        assert!(actions.iter()
            .any(|a| a["action"] == "world.create_explosion"));
        // Invalid writes are refused, not queued.
        for (name, args) in [
            ("player.add_effect", json!({"player": "Steve"})),
            ("player.set_velocity",
             json!({"player": "Steve",
                    "velocity": {"x": 999, "y": 0, "z": 0}})),
            ("inventory.set_item",
             json!({"player": "Steve", "slot": 999})),
            ("world.create_explosion",
             json!({"position": {"x": 0, "y": 0, "z": 0},
                    "radius": 999})),
            ("entity.teleport", json!({})),
        ] {
            assert!(call(&mut mgr, name, args).is_err(),
                "{} should be invalid", name);
        }
        assert!(mgr.drain_actions().is_empty());
        // Reads without snapshot data fail honestly.
        assert!(call(&mut mgr, "world.get_biome",
            json!({"x": 0, "z": 0})).unwrap_err()
            .contains("not_available"));
        mgr.set_world_snapshot(json!({
            "biomes": {"0:0,0": "minecraft:plains"}}));
        let biome = call(&mut mgr, "world.get_biome",
            json!({"x": 0, "z": 0})).unwrap();
        assert_eq!(biome["biome"], "minecraft:plains");
        // Scheduler/permissions/kv introspection.
        let task = call(&mut mgr, "scheduler.run_later",
            json!({"name": "t1", "delay_ticks": 5})).unwrap();
        assert!(task["task_id"].as_u64().unwrap() >= 1);
        let tasks = call(&mut mgr, "scheduler.list", json!({}))
            .unwrap();
        assert_eq!(tasks.as_array().unwrap().len(), 1);
        let cancelled = call(&mut mgr, "scheduler.cancel_all",
            json!({})).unwrap();
        assert_eq!(cancelled["cancelled"], 1);
        call(&mut mgr, "permissions.grant",
            json!({"player": "Steve", "node": "demo.admin"}))
            .unwrap();
        let perms = call(&mut mgr, "permissions.list", json!({}))
            .unwrap();
        assert!(perms["grants"].as_array().unwrap().iter()
            .any(|g| g["player"] == "steve"));
        // Every new call has a capability gate (except pure
        // introspection), so [capabilities] cannot be bypassed
        // through the new surface.
        for name in ["player.add_effect", "inventory.set_item",
                     "entity.teleport", "world.create_explosion",
                     "scoreboard.team_create", "server.shutdown",
                     "player.set_op", "scheduler.cancel_all",
                     "permissions.list", "kv.list",
                     "world.get_biome", "player.effects"] {
            assert!(required_capability(name).is_some(),
                "{} missing capability gate", name);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fire_custom_recursion_is_capped_and_depth_restored() {
        // Regression: `events.fire_custom` dispatched
        // before+after with no depth guard, unlike
        // `gate_host_event`/`services.call` (cap 8). A
        // handler firing a custom event from inside a
        // custom event re-enters on the tick thread
        // (native directly, subprocess via the inline
        // host.call service), so a self-firing handler
        // recursed until stack overflow. At the cap the
        // call must error without dispatching, and a
        // normal dispatch must restore the depth so
        // later fires are not falsely capped.
        let dir = temp_dir("fire-custom-depth");
        let mut mgr = PluginManager::new(dir.clone(), true);
        let fire = |mgr: &mut PluginManager| {
            mgr.handle_host_call("demo", "events.fire_custom",
                &json!({"event": "demo.custom", "data": {}}))
        };
        // Normal dispatch (no listeners) succeeds and
        // leaves the depth exactly where it started.
        assert!(fire(&mut mgr).is_ok());
        assert_eq!(mgr.host_event_depth, 0);
        // At the cap: refused, depth untouched.
        mgr.host_event_depth = 8;
        let err = fire(&mut mgr).unwrap_err();
        assert!(err.contains("recursion cap"), "{}", err);
        assert_eq!(mgr.host_event_depth, 8);
        // One below the cap still dispatches (the nested
        // level a handler at depth 7 legitimately uses)
        // and restores the depth afterwards.
        mgr.host_event_depth = 7;
        assert!(fire(&mut mgr).is_ok());
        assert_eq!(mgr.host_event_depth, 7);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scheduler_huge_plugin_delay_saturates_not_overflows() {
        // Regression: delay/period come from plugin JSON.
        // `current_tick + delay` / `delay * 50` overflowed
        // on u64::MAX (panic = abort in this crate, or a
        // wrap to fire-immediately in release). Huge values
        // must saturate to effectively-never, and a saturated
        // sync task must not list as async (MAX sentinel).
        assert_eq!(scheduler_due_tick(10, 5), 15);
        assert_eq!(scheduler_due_tick(10, u64::MAX),
                   u64::MAX - 1);
        // Exact landings on the sentinel do not overflow,
        // so the overflow fallback alone missed them: a
        // sync task due exactly at MAX listed as async.
        // (The run_later below is this case end to end —
        // current_tick starts at 0, delay is MAX.)
        assert_eq!(scheduler_due_tick(0, u64::MAX),
                   u64::MAX - 1);
        assert_eq!(scheduler_due_tick(1, u64::MAX - 1),
                   u64::MAX - 1);
        assert_eq!(scheduler_due_tick(u64::MAX - 2, 1),
                   u64::MAX - 1);
        assert_eq!(scheduler_ticks_to_ms(20), 1000);
        assert_eq!(scheduler_ticks_to_ms(u64::MAX), u64::MAX);
        let dir = temp_dir("sched-overflow");
        let mut mgr = PluginManager::new(dir.clone(), true);
        let call = |mgr: &mut PluginManager, name: &str,
                    args: Json| {
            mgr.handle_host_call("demo", name, &args)
        };
        call(&mut mgr, "scheduler.run_later", json!({
            "name": "far", "delay_ticks": u64::MAX})).unwrap();
        call(&mut mgr, "scheduler.run_timer", json!({
            "name": "slow", "delay_ticks": 1,
            "period_ticks": u64::MAX})).unwrap();
        // Tick past the timer's first due tick: rescheduling
        // with the huge period saturates the same way, and
        // neither task is dropped or fires early.
        mgr.tick(1);
        let tasks = call(&mut mgr, "scheduler.list", json!({}))
            .unwrap();
        let tasks = tasks.as_array().unwrap();
        assert_eq!(tasks.len(), 2);
        for t in tasks {
            assert_eq!(t["due_tick"], json!(u64::MAX - 1),
                "{}", t);
            assert_eq!(t["async"], false, "{}", t);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scheduler_cancel_is_owner_scoped_and_stale_delivery_skipped() {
        // Regression: scheduler.cancel set the cancelled flag
        // only on the caller's own task but retained by id
        // alone, so any plugin could delete another plugin's
        // sync task by guessing its sequential id. Delivery
        // also never re-checked liveness, so an async
        // completion queued before cancellation (or a due
        // task cancelled by an earlier same-tick handler)
        // still ran.
        let dir = temp_dir("sched-cancel-owner");
        let mut mgr = PluginManager::new(dir.clone(), true);
        let victim = mgr.handle_host_call("demo",
            "scheduler.run_later",
            &json!({"name": "victim", "delay_ticks": 5}))
            .unwrap();
        let victim_id = victim["task_id"].as_u64().unwrap();
        assert!(mgr.task_is_live("demo", victim_id, "victim"));
        // Foreign plugin guessing the id: no-op, task lives.
        let out = mgr.handle_host_call("other",
            "scheduler.cancel",
            &json!({"task_id": victim_id})).unwrap();
        assert_eq!(out["ok"], true);
        assert_eq!(out["cancelled"], false);
        assert!(mgr.task_is_live("demo", victim_id, "victim"));
        let tasks = mgr.handle_host_call("demo",
            "scheduler.list", &json!({})).unwrap();
        assert_eq!(tasks.as_array().unwrap().len(), 1);
        // Liveness is exact: wrong owner or name is not live.
        assert!(!mgr.task_is_live("other", victim_id, "victim"));
        assert!(!mgr.task_is_live("demo", victim_id, "nope"));
        // Owner cancel works once; repeat/unknown is a no-op.
        let out = mgr.handle_host_call("demo",
            "scheduler.cancel",
            &json!({"task_id": victim_id})).unwrap();
        assert_eq!(out["cancelled"], true);
        assert!(!mgr.task_is_live("demo", victim_id, "victim"));
        let out = mgr.handle_host_call("demo",
            "scheduler.cancel",
            &json!({"task_id": victim_id})).unwrap();
        assert_eq!(out["cancelled"], false);
        // A stale async completion for the cancelled task is
        // drained by tick without resurrecting the task.
        mgr.async_tx.send(("demo".to_string(), victim_id,
                           "victim".to_string())).unwrap();
        mgr.tick(10);
        assert!(!mgr.task_is_live("demo", victim_id, "victim"));
        let tasks = mgr.handle_host_call("demo",
            "scheduler.list", &json!({})).unwrap();
        assert_eq!(tasks.as_array().unwrap().len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scheduler_async_one_shot_ends_at_delivery() {
        // Regression: the async drain in `tick` delivered
        // completions but never removed one-shot tasks
        // (sync one-shots are removed), so every finished
        // `run_async_later` stayed listed/live and counted
        // against the 128-async cap forever; a stray
        // `period_ms` on it also made it repeat, unlike
        // sync `run_later`. Completions are injected via
        // `async_tx` (the sleeper delay is an hour) so the
        // test is deterministic, not timing-based.
        let dir = temp_dir("sched-async-oneshot");
        let mut mgr = PluginManager::new(dir.clone(), true);
        let once = mgr.handle_host_call("demo",
            "scheduler.run_async_later",
            &json!({"name": "once", "delay_ms": 3_600_000,
                    "period_ms": 1}))
            .unwrap();
        let once_id = once["task_id"].as_u64().unwrap();
        let timer = mgr.handle_host_call("demo",
            "scheduler.run_async_timer",
            &json!({"name": "repeat", "delay_ms": 3_600_000,
                    "period_ms": 60_000}))
            .unwrap();
        let timer_id = timer["task_id"].as_u64().unwrap();
        // Deliver both completions on one tick.
        mgr.async_tx.send(("demo".to_string(), once_id,
                           "once".to_string())).unwrap();
        mgr.async_tx.send(("demo".to_string(), timer_id,
                           "repeat".to_string())).unwrap();
        mgr.tick(1);
        // One-shot is gone (not live, not listed, period
        // ignored); the timer survives with its period.
        assert!(!mgr.task_is_live("demo", once_id, "once"));
        assert!(mgr.task_is_live("demo", timer_id, "repeat"));
        let tasks = mgr.handle_host_call("demo",
            "scheduler.list", &json!({})).unwrap();
        let tasks = tasks.as_array().unwrap();
        assert_eq!(tasks.len(), 1, "{:?}", tasks);
        assert_eq!(tasks[0]["task_id"], json!(timer_id));
        assert_eq!(tasks[0]["async"], true);
        assert_eq!(tasks[0]["period_ms"], json!(60_000));
        // A duplicate stale completion cannot resurrect
        // or re-deliver the finished one-shot.
        mgr.async_tx.send(("demo".to_string(), once_id,
                           "once".to_string())).unwrap();
        mgr.tick(2);
        assert!(!mgr.task_is_live("demo", once_id, "once"));
        let _ = mgr.handle_host_call("demo",
            "scheduler.cancel_all", &json!({}));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scheduler_async_drain_is_bounded_per_tick() {
        // Regression: the async completion channel was
        // unbounded and `tick` drained it with `while let
        // Ok(..) = try_recv()`. A `period_ms = 1` timer
        // (the accepted floor; up to 128 async tasks per
        // plugin) produces completions faster than a tick
        // delivers them, so the queue grew without bound
        // and the drain loop need not terminate while
        // producers refill it. The queue is now bounded
        // (sleeper threads take backpressure) and one tick
        // delivers at most MAX_ASYNC_COMPLETIONS_PER_TICK,
        // mirroring `poll`'s 64-line drain. Completions are
        // injected via `async_tx` like the one-shot test
        // above, so this is deterministic, not timing-based.
        let dir = temp_dir("sched-async-drain-cap");
        let mut mgr = PluginManager::new(dir.clone(), true);
        let timer = mgr.handle_host_call("demo",
            "scheduler.run_async_timer",
            &json!({"name": "repeat", "delay_ms": 3_600_000,
                    "period_ms": 1}))
            .unwrap();
        let timer_id = timer["task_id"].as_u64().unwrap();
        let injected = MAX_ASYNC_COMPLETIONS_PER_TICK + 136;
        assert!(injected < PLUGIN_ASYNC_QUEUE);
        for _ in 0..injected {
            mgr.async_tx.send(("demo".to_string(), timer_id,
                               "repeat".to_string())).unwrap();
        }
        mgr.tick(1);
        // Exactly one tick's cap was delivered; the rest
        // stay queued for later ticks instead of being
        // drained (or produced) without limit in this one.
        let remaining = std::iter::from_fn(
            || mgr.async_rx.try_recv().ok()).count();
        assert_eq!(remaining, injected
            - MAX_ASYNC_COMPLETIONS_PER_TICK);
        // The repeating task itself survives the capped
        // drain (only one-shots end at delivery).
        assert!(mgr.task_is_live("demo", timer_id, "repeat"));
        let _ = mgr.handle_host_call("demo",
            "scheduler.cancel_all", &json!({}));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn json_nbt_data_host_calls_and_item_nbt_gate() {
        // velors_core::json_nbt wired into the plugin data
        // path: conversion host calls + `nbt` validation on
        // queued item actions. No cargo claim here; the
        // assertions pin the contract for the build lane.
        let dir = temp_dir("jsonnbt");
        let mut mgr = PluginManager::new(dir.clone(), true);
        let call = |mgr: &mut PluginManager, name: &str,
                    args: Json| {
            mgr.handle_host_call("demo", name, &args)
        };
        // JSON -> NBT -> JSON: compound tag_id 10, bool
        // becomes byte 1 (documented lossy JsonOps rule).
        let out = call(&mut mgr, "data.json_to_nbt", json!({
            "value": {"custom": {"enabled": true},
                      "lore": ["a", "b"], "n": 32768}}))
            .unwrap();
        assert_eq!(out["tag_id"], 10);
        assert_eq!(out["value"]["custom"]["enabled"], 1);
        assert_eq!(out["value"]["lore"], json!(["a", "b"]));
        assert_eq!(out["value"]["n"], 32768);
        // Explicit null is End; missing value is refused.
        let out = call(&mut mgr, "data.json_to_nbt",
                       json!({"value": null})).unwrap();
        assert_eq!(out["tag_id"], 0);
        assert!(call(&mut mgr, "data.json_to_nbt", json!({}))
            .is_err());
        // A JSON string value stays a string tag (8), it is
        // not reinterpreted as SNBT.
        let out = call(&mut mgr, "data.json_to_nbt",
                       json!({"value": "123"})).unwrap();
        assert_eq!(out["tag_id"], 8);
        assert_eq!(out["value"], "123");
        // Nested null is refused, never turned into End.
        assert!(call(&mut mgr, "data.json_to_nbt",
                     json!({"value": {"x": null}})).is_err());
        // SNBT -> JSON keeps typed values; trailing junk and
        // non-string snbt are refused.
        let out = call(&mut mgr, "data.snbt_to_json", json!({
            "snbt": "{Damage:3,Name:\"x\",Tags:[1b,2b]}"}))
            .unwrap();
        assert_eq!(out["tag_id"], 10);
        assert_eq!(out["value"]["Damage"], 3);
        assert_eq!(out["value"]["Tags"], json!([1, 2]));
        assert!(call(&mut mgr, "data.snbt_to_json",
                     json!({"snbt": "{a:1} junk"})).is_err());
        assert!(call(&mut mgr, "data.snbt_to_json",
                     json!({"snbt": 3})).is_err());
        // Both data calls sit behind the kv capability.
        for name in ["data.json_to_nbt", "data.snbt_to_json"] {
            assert_eq!(required_capability(name), Some("kv"));
        }
        // Item actions: valid nbt queues normalised (SNBT
        // string becomes JSON), invalid nbt refuses and
        // queues nothing, absent nbt is unchanged.
        let out = call(&mut mgr, "inventory.set_item", json!({
            "player": "Steve", "slot": 0,
            "item": "minecraft:diamond_sword", "count": 1,
            "nbt": "{Damage:5}"})).unwrap();
        assert_eq!(out["queued"], true);
        let out = call(&mut mgr, "player.give", json!({
            "player": "Steve", "item": "minecraft:apple",
            "count": 1, "nbt": {"custom": true}})).unwrap();
        assert_eq!(out["queued"], true);
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0]["nbt"], json!({"Damage": 5}));
        assert_eq!(actions[1]["nbt"],
                   json!({"custom": 1}));
        assert!(call(&mut mgr, "world.drop_item", json!({
            "item": "minecraft:apple",
            "nbt": {"x": null}})).is_err());
        assert!(mgr.drain_actions().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn priority_order() {
        assert!(priority_rank("lowest") < priority_rank("normal"));
        assert!(priority_rank("highest") < priority_rank("monitor"));
    }
    #[test]
    fn lane19_paper_pocketmine_catalog_and_wired_phases() {
        // BH lane19: catalog covers the Paper + PocketMine-MP
        // event surface (incl. vehicle/hanging), every event has
        // a class-name alias, and wired claims are per-phase.
        assert!(EVENT_CATALOG.len() >= 220,
            "catalog shrank: {}", EVENT_CATALOG.len());
        for cat in ["player", "block", "entity", "inventory",
                    "world", "server", "vehicle", "hanging"] {
            assert!(EVENT_CATALOG.iter()
                .filter(|e| e.category == cat).count() >= 2,
                "category {} missing/thin", cat);
        }
        // Every builtin resolves from its Paper/PM class name:
        // alias table targets cover the whole catalog.
        for e in EVENT_CATALOG {
            assert!(EVENT_ALIASES.iter().any(|(_, c)| *c == e.name),
                "{} has no Paper/PocketMine alias", e.name);
            // Mutable fields are payload fields (no phantom
            // rewrites a handler can never see).
            for field in e.mutable {
                assert!(e.payload.contains(field),
                    "{} mutable {} not in payload {:?}",
                    e.name, field, e.payload);
            }
        }
        for (alias, canonical) in [
            ("PlayerSwapHandItemsEvent", "player.swap_hand_items"),
            ("PlayerTransferEvent", "player.transfer"),
            ("DataPacketReceiveEvent", "server.data_packet_receive"),
            ("VehicleEnterEvent", "vehicle.enter"),
            ("HangingBreakEvent", "hanging.break"),
            ("FurnaceBurnEvent", "block.furnace_burn"),
            ("EntityResurrectEvent", "entity.resurrect"),
            ("InventoryCreativeEvent", "inventory.creative"),
            ("ChunkPopulateEvent", "world.chunk_populate"),
            ("TabCompleteEvent", "server.tab_complete"),
            ("pocketmine\\event\\player\\PlayerJoinEvent",
             "player.join"),
        ] {
            assert_eq!(normalize_event_name(alias), canonical,
                "alias {}", alias);
        }
        // Wired honesty: flag == table, phases are a subset of
        // the catalog phases, counts match the 2026-12-16
        // reconciliation of server.rs fire_plugin_* /
        // fire_next_wave_* + plugins.rs internal fires.
        let mut both = 0; let mut before = 0; let mut after = 0;
        for e in EVENT_CATALOG {
            let wp = wired_phases(e.name);
            assert_eq!(e.wired, !wp.is_empty(),
                "{} wired flag vs WIRED_PHASES {:?}", e.name, wp);
            for phase in wp.split('|').filter(|s| !s.is_empty()) {
                assert!(e.phases.split('|').any(|p| p == phase),
                    "{} wired phase {} not in {}", e.name, phase,
                    e.phases);
            }
            match wp {
                "before|after" => both += 1,
                "before" => before += 1,
                "after" => after += 1,
                "" => {}
                other => panic!("{} bad wired_phases {:?}", e.name, other),
            }
        }
        // 57/9/37 = 103 wired: world.unload (multiworld) + world.spawn_change are now wired; previously dimension_change completed
        // before|after via the snapshot dimension diff
        // (2026-12-16); total unchanged, split re-pinned,
        // not loosened.
        assert_eq!((both, before, after), (57, 9, 37),
            "wired-phase audit drifted; update WIRED_PHASES + docs");
        assert_eq!(both + before + after, WIRED_PHASES.len());
        assert!(phase_wired("player.move", "before"));
        assert!(!phase_wired("player.move", "after"),
            "player.move after is NOT fired yet");
        assert!(!phase_wired("entity.death", "before"));
        assert!(phase_wired("entity.death", "after"));
        // Promoted 2026-12-16 (verified server.rs sites):
        // craft before|after, tame after-only (before owed),
        // smelt still queued X (neither phase wired).
        assert!(phase_wired("inventory.craft", "before"));
        assert!(phase_wired("inventory.craft", "after"));
        assert!(!phase_wired("entity.tame", "before"));
        assert!(phase_wired("entity.tame", "after"));
        assert!(!phase_wired("inventory.smelt", "before"));
        assert!(!phase_wired("inventory.smelt", "after"));
        // Introspection exposes the per-phase truth.
        let info = event_def_json(event_def("player.move").unwrap());
        assert_eq!(info["wired"], true);
        assert_eq!(info["wired_phases"], json!(["before"]));
        let info = event_def_json(
            event_def("vehicle.enter").unwrap());
        assert_eq!(info["wired"], false);
        assert_eq!(info["wired_phases"], json!([]));
    }

    #[test]
    fn wave2_next_events_payloads_and_outcomes() {
        // Remaining batch is catalog-real, unwired, unique:
        // only the 5 X events (25 of the original 30 were
        // verified in server.rs and promoted 2026-12-16).
        let mut seen = HashSet::new();
        for name in NEXT_WAVE_EVENTS {
            assert!(seen.insert(*name), "dup {}", name);
            let def = event_def(name)
                .unwrap_or_else(|| panic!("{} not in catalog", name));
            assert!(!def.wired, "{} already wired", name);
        }
        assert_eq!(NEXT_WAVE_EVENTS.len(), 5);
        // Internal events really fire in plugins.rs: wired.
        for name in ["plugin.load", "permission.grant",
                     "permission.revoke", "service.register",
                     "service.unregister"] {
            assert!(event_def(name).unwrap().wired, "{}", name);
        }
        // Payload builders: identity + mutable + cancelled.
        let p = inventory_event_payload(
            json!({"name": "Steve"}),
            json!({"result": "minecraft:stick", "count": 4}));
        assert_eq!(p["player"]["name"], "Steve");
        assert_eq!(p["cancelled"], false);
        let b = block_event_payload(
            "minecraft:stone", (1, 64, -2), 0,
            json!({"drop_items": true}));
        assert_eq!(b["position"]["z"], -2);
        assert_eq!(item_json("", 1, 0), Json::Null);
        assert_eq!(item_json("minecraft:stick", 0, 0), Json::Null);
        // Outcome appliers validate rewrites.
        let ev = json!({"cancelled": true, "count": 9999,
                        "result": "minecraft:diamond",
                        "player": {"name": "Hacked"}});
        let out = event_outcome("inventory.craft", &ev);
        assert!(out.cancelled);
        assert_eq!(out.i64_or("count", 1, 0, 64), 64);
        assert_eq!(out.str_or("result", "x"),
                   "minecraft:diamond");
        // Non-mutable field is never honoured.
        assert_eq!(out.str_or("player", "Steve"), "Steve");
        // NaN velocity / bad position fall back, good clamps.
        let ev = json!({"velocity":
            {"x": 500.0, "y": 1.0, "z": 0.0}});
        let out = event_outcome("player.velocity", &ev);
        assert_eq!(out.velocity_or("velocity", (0.0, 0.0, 0.0)),
                   (100.0, 1.0, 0.0));
        // Finite axis past the world border clamps like
        // any other overshoot; it must not reject the
        // whole rewrite back to the default velocity
        // (velocity_or used to route through pos_or).
        let ev = json!({"velocity":
            {"x": 1_000_000_000.0, "y": -1_000_000_000.0,
             "z": 2.0}});
        let out = event_outcome("player.velocity", &ev);
        assert_eq!(out.velocity_or("velocity", (0.0, 0.0, 0.0)),
                   (100.0, -100.0, 2.0));
        // Missing axis still rejects the whole rewrite.
        let ev = json!({"velocity": {"x": 5.0, "y": 1.0}});
        let out = event_outcome("player.velocity", &ev);
        assert_eq!(out.velocity_or("velocity", (1.0, 2.0, 3.0)),
                   (1.0, 2.0, 3.0));
        let ev = json!({"to_position": {"x": "east"}});
        let out = event_outcome("player.teleport", &ev);
        assert_eq!(out.pos_or("to_position", (1.0, 2.0, 3.0)),
                   (1.0, 2.0, 3.0));
        // Non-cancellable outcome cannot cancel.
        let out = event_outcome("player.quit",
                                &json!({"cancelled": true}));
        assert!(!out.cancelled);
    }

    #[test]
    fn wave2_snapshot_feeds_and_animation_calls() {
        let dir = temp_dir("wave2c");
        let mut mgr = PluginManager::new(dir.clone(), true);
        // Biome feed is chunk-keyed; reader takes block coords.
        assert_eq!(biome_snapshot_key(0, 100, -20), "0:6,-2");
        mgr.feed_world_snapshot_section("biomes",
            json!({"0:6,-2": "minecraft:desert"}));
        mgr.feed_world_snapshot_section("entities", json!([]));
        let biome = mgr.handle_host_call("demo",
            "world.get_biome", &json!({"x": 100, "z": -20}))
            .unwrap();
        assert_eq!(biome["biome"], "minecraft:desert");
        // No block-coord fallback: block (6,-2) is chunk
        // (0,-1), not chunk (6,-2); the legacy exact key
        // "0:6,-2" must not leak that chunk's biome here.
        assert!(mgr.handle_host_call("demo", "world.get_biome",
            &json!({"x": 6, "z": -2})).is_err());
        // Feeding entities did not wipe biomes (merge, not set).
        let chunks = mgr.handle_host_call("demo",
            "world.list_chunks", &json!({})).unwrap();
        assert_eq!(chunks["chunks"][0], "0:6,-2");
        // Live callback mirrors world.get_block: it wins over
        // the snapshot, receives block (not chunk) coords,
        // and its None falls through to the snapshot, then
        // to not_available — never an invented biome.
        mgr.set_host_callbacks(HostCallbacks {
            get_biome: Some(Arc::new(|dim, x, z| {
                if (dim, x, z) == (0, 100, -20) {
                    Some(json!({
                        "biome": "minecraft:badlands",
                        "position": {"x": x, "z": z},
                        "dimension": dim}))
                } else {
                    None
                }
            })),
            ..Default::default()
        });
        let live = mgr.handle_host_call("demo",
            "world.get_biome", &json!({"x": 100, "z": -20}))
            .unwrap();
        assert_eq!(live["biome"], "minecraft:badlands");
        assert_eq!(live["position"], json!({"x": 100, "z": -20}));
        // Callback None + snapshot hit (same chunk, other
        // block): snapshot answers.
        assert_eq!(mgr.handle_host_call("demo",
            "world.get_biome", &json!({"x": 101, "z": -20}))
            .unwrap()["biome"], "minecraft:desert");
        // Callback None + no snapshot: honest not_available.
        assert!(mgr.handle_host_call("demo",
            "world.get_biome", &json!({"x": 5000, "z": 5000}))
            .unwrap_err().starts_with("not_available:"));
        // Out-of-range coords are refused before the callback.
        assert!(mgr.handle_host_call("demo",
            "world.get_biome",
            &json!({"x": 30_000_001, "z": -20})).is_err());
        // tps/pose/effects: honest until fed, then answer.
        assert!(mgr.handle_host_call("demo", "server.tps",
            &json!({})).unwrap_err().contains("not_available"));
        mgr.set_snapshot(json!([{"name": "Steve",
            "pose": {"using_item": true},
            "effects": []}]),
            json!({"tps": 19.8, "mspt": 12.0, "tick": 7}));
        let tps = mgr.handle_host_call("demo", "server.tps",
            &json!({})).unwrap();
        assert_eq!(tps["tick"], 7);
        let pose = mgr.handle_host_call("demo", "player.pose",
            &json!({"player": "Steve"})).unwrap();
        assert_eq!(pose["pose"]["using_item"], true);
        // play_animation validates + queues; junk refused.
        for (name, args) in [
            ("player.play_animation",
             json!({"player": "Steve", "animation": "crit"})),
            ("entity.play_animation",
             json!({"id": 7,
                    "animation": "animation.warden.sonic_boom"})),
            ("world.stop_sound",
             json!({"sound": "random.eat"})),
        ] {
            let out = mgr.handle_host_call("demo", name, &args)
                .unwrap_or_else(|e| panic!("{}: {}", name, e));
            assert_eq!(out["queued"], true, "{}", name);
        }
        assert_eq!(mgr.drain_actions().len(), 3);
        assert!(mgr.handle_host_call("demo",
            "player.play_animation",
            &json!({"player": "Steve",
                    "animation": "not a real anim!!"})).is_err());
        for name in ["player.play_animation",
                     "entity.play_animation", "world.stop_sound",
                     "player.stop_sound", "world.list_chunks",
                     "player.pose", "entity.effects"] {
            assert!(required_capability(name).is_some(),
                "{} missing capability gate", name);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lane7_velors_vocab_direct() {
        use mod_api::{
            DependencyKind, DimensionKey, PackageKind, PackageRuntime,
            PropertyValue, Side,
        };
        let manifest = Manifest {
            id: "demo".into(),
            name: "Demo".into(),
            version: "1.2.3".into(),
            api: "0.1".into(),
            authors: vec!["EXBY".into()],
            description: "d".into(),
            load: "postworld".into(),
            runtime_kind: "native".into(),
            entry: "libdemo.so".into(),
            command: None,
            deadline_ms: 250,
            dependencies: vec![
                ("core".into(), true),
                ("extra".into(), false),
            ],
            provides: vec![],
            commands: vec![],
            permissions: vec![],
            capabilities: None,
        };
        let pkg = manifest.to_velors_package();
        assert_eq!(pkg.id(), "demo");
        assert_eq!(pkg.version(), "1.2.3");
        assert_eq!(pkg.kind(), PackageKind::Code);
        assert_eq!(pkg.side(), Side::Server);
        assert_eq!(pkg.namespaces().collect::<Vec<_>>(), vec!["demo"]);
        assert!(pkg.depends_on("core") && !pkg.depends_on("nope"));
        assert_eq!(pkg.dependencies()[0].kind(), DependencyKind::Required);
        assert_eq!(pkg.dependencies()[1].kind(), DependencyKind::Optional);
        assert_eq!(pkg.name(), "Demo");
        assert_eq!(pkg.authors().len(), 1);
        assert_eq!(pkg.authors()[0], "EXBY");
        assert_eq!(pkg.runtime(), Some(PackageRuntime::Native));
        assert_eq!(pkg.license(), "");
        assert_eq!(pkg.homepage(), None);
        assert_eq!(
            pkg.property("api"),
            Some(&PropertyValue::String("0.1".into()))
        );
        // Subprocess has no vocab runtime: honest None, not Native.
        let mut sub = manifest.clone();
        sub.runtime_kind = "subprocess".into();
        assert_eq!(sub.to_velors_package().runtime(), None);
        sub.runtime_kind = "wasm".into();
        assert_eq!(
            sub.to_velors_package().runtime(),
            Some(PackageRuntime::Wasm)
        );
        // Dimension keys round-trip with Bedrock ids.
        for (dim, key) in [
            (0, DimensionKey::OVERWORLD),
            (1, DimensionKey::NETHER),
            (2, DimensionKey::END),
        ] {
            assert_eq!(dimension_key_from_bedrock(dim), key);
            assert_eq!(bedrock_id_from_dimension_key(key), dim);
        }
        assert_eq!(DimensionKey::NETHER.id(), "minecraft:the_nether");
        assert_eq!(
            velors_dimension_from_key(DimensionKey::END),
            velors_core::dimension::Dimension::End
        );
        // Identifier validation/namespacing (upstream mod_api).
        assert_eq!(
            mod_api::Identifier::parse("stone")
                .map(|id| id.to_string())
                .as_deref(),
            Ok("minecraft:stone")
        );
        assert_eq!(
            mod_api::Identifier::parse("foo:bar")
                .map(|id| id.to_string())
                .as_deref(),
            Ok("foo:bar")
        );
        assert!(mod_api::Identifier::parse("Bad Id!").is_err());
        // Typed block/item args still accept/reject as before.
        let cmd = PluginCommand {
            name: "x".into(),
            description: String::new(),
            usage: String::new(),
            aliases: vec![],
            permission: None,
            params: vec![("b".into(), "block".into(), false)],
            console: true,
        };
        let sender = console_sender();
        assert_eq!(
            parse_typed_args(&cmd, &["stone".into()], &sender)
                .unwrap()["b"],
            "minecraft:stone"
        );
        assert!(parse_typed_args(&cmd, &["a/b".into()], &sender).is_err());
        assert!(parse_typed_args(&cmd, &["a:b:c".into()], &sender).is_err());
        // Player record carries vocab names, ids unchanged.
        let rec = player_json(1, "Steve", "", false, 1, 1, (0.0, 64.0, 0.0), 20.0);
        assert_eq!(rec["gamemode"], 1);
        assert_eq!(rec["gamemode_name"], "creative");
        assert_eq!(rec["dimension"], 1);
        assert_eq!(rec["dimension_key"], "minecraft:the_nether");
    }

    #[test]
    fn bh_mod_api_direct_helpers_and_catalog_honesty() {
        // Direct mod_api records: GlobalPos round-trips the
        // Bedrock dimension ids, unknown ids fall back honestly.
        for (dim, key) in [
            (0, "minecraft:overworld"),
            (1, "minecraft:the_nether"),
            (2, "minecraft:the_end"),
        ] {
            let global = global_pos_from_bedrock(dim, (3, 64, -5));
            assert_eq!(global.dimension.to_string(), key);
            assert_eq!(
                (global.pos.x, global.pos.y, global.pos.z),
                (3, 64, -5));
            assert_eq!(bedrock_id_from_global_pos(&global), dim);
        }
        let fallback = global_pos_from_bedrock(99, (0, 0, 0));
        assert_eq!(fallback.dimension.to_string(),
                   "minecraft:overworld");
        // Identifier normalisation is the one owner for item ids.
        assert_eq!(normalize_item_id("stick").as_deref(),
                   Some("minecraft:stick"));
        assert_eq!(normalize_item_id(" Foo:Bar ").as_deref(),
                   Some("foo:bar"));
        for bad in ["", " ", "a/b", "a:b:c", ":stone", "stone:",
                    "bad id!", "..:stone", "foo:bar/baz"] {
            assert_eq!(normalize_item_id(bad), None, "{:?}", bad);
        }
        // Dotted namespace/path spellings vanilla accepts stay
        // accepted through the velors-core identifier owner.
        assert_eq!(normalize_item_id("my.mod:item.v2").as_deref(),
                   Some("my.mod:item.v2"));
        assert_eq!(item_json("stick", 2, 0)["item"],
                   "minecraft:stick");
        assert_eq!(item_json("bad id!", 2, 0), Json::Null);
        // Block payload carries vocab dimension alongside the
        // numeric Bedrock id (additive, nothing renamed).
        let payload = block_event_payload(
            "minecraft:stone", (1, 64, -2), 1, json!({}));
        assert_eq!(payload["dimension"], 1);
        assert_eq!(payload["dimension_key"],
                   "minecraft:the_nether");
        assert_eq!(payload["global_pos"]["position"]["z"], -2);
        assert_eq!(world_event_payload(2, json!({}))
                       ["dimension_key"],
                   "minecraft:the_end");
        // Bossbar vocab: canonical names, aliases, refusals.
        assert_eq!(bossbar_color("Red").map(|c| c.name()),
                   Some("red"));
        assert_eq!(bossbar_color("grey"), None,
                   "grey has no mod_api variant; not remapped");
        assert_eq!(bossbar_overlay("6").map(|o| o.name()),
                   Some("notched_6"));
        assert_eq!(bossbar_overlay("notched-20").map(|o| o.name()),
                   Some("notched_20"));
        assert_eq!(bossbar_overlay("sparkly"), None);
        // Host call: unknown overlay refused, alias stored and
        // queued under its canonical vocab name.
        let dir = temp_dir("bh-bossbar");
        let mut mgr = PluginManager::new(dir.clone(), true);
        assert!(mgr.handle_host_call("demo", "bossbar.show",
            &json!({"id": "x", "overlay": "sparkly"})).is_err());
        mgr.handle_host_call("demo", "bossbar.show",
            &json!({"id": "x", "color": "RED", "overlay": "10"}))
            .unwrap();
        let bars = mgr.handle_host_call("demo", "bossbar.get",
            &json!({})).unwrap();
        assert_eq!(bars["bars"]["x"]["color"], "red");
        assert_eq!(bars["bars"]["x"]["overlay"], "notched_10");
        let actions = mgr.drain_actions();
        assert_eq!(actions[0]["overlay"], "notched_10");
        assert_eq!(actions[0]["action"], "bossbar.show");
        let _ = std::fs::remove_dir_all(&dir);

        // Catalog honesty, exact audit numbers (2026-12-16
        // reconciliation): changing either count means
        // re-auditing server.rs fire sites and updating
        // WIRED_PHASES in the same change.
        assert_eq!(EVENT_CATALOG.len(), 223);
        assert_eq!(WIRED_PHASES.len(), 103);
        assert_eq!(EVENT_CATALOG.iter().filter(|e| e.wired).count(),
                   103);
        for e in EVENT_CATALOG {
            // cancellable_today is exactly the before-wired
            // subset of the catalog contract.
            assert_eq!(cancellable_today(e.name),
                       e.cancellable && phase_wired(e.name, "before"),
                       "{}", e.name);
            if !e.wired {
                continue;
            }
            // Wired rows say so, and a phase that is not wired
            // is named as NOT honoured/fired — the wiring text
            // must never imply a cancel/rewrite/observe that
            // cannot run today.
            assert!(e.wiring.starts_with("WIRED"),
                    "{} wiring must start WIRED: {}", e.name,
                    e.wiring);
            if !phase_wired(e.name, "before") {
                assert!(!e.wiring.contains("cancelled="),
                        "{} after-only but wiring implies cancel: {}",
                        e.name, e.wiring);
                assert!(e.wiring.contains("NOT honoured")
                        || e.wiring.contains("cannot cancel")
                        || e.wiring.contains("advisory")
                        || !e.cancellable,
                        "{} after-only honesty: {}", e.name,
                        e.wiring);
            }
            if !phase_wired(e.name, "after") {
                assert!(e.wiring.contains("after phase NOT fired"),
                        "{} before-only honesty: {}", e.name,
                        e.wiring);
            }
        }
        // Introspection: contract vs today, side by side.
        let death = event_def_json(event_def("entity.death").unwrap());
        assert_eq!(death["cancellable"], true);
        assert_eq!(death["cancellable_today"], false);
        assert_eq!(death["wired_phases"], json!(["after"]));
        let mv = event_def_json(event_def("player.move").unwrap());
        assert_eq!(mv["cancellable_today"], true);
        let vehicle = event_def_json(
            event_def("vehicle.enter").unwrap());
        assert_eq!(vehicle["cancellable"], true);
        assert_eq!(vehicle["cancellable_today"], false);
        assert_eq!(vehicle["wired"], false);
        assert!(!cancellable_today("no.such_event"));
    }

    #[test]
    fn next_wave_in_file_wiring_and_hooks() {
        // Hook table mirrors the remaining queue exactly, in
        // order, with a difficulty class and a real hook text.
        assert_eq!(NEXT_WAVE_HOOKS.len(), NEXT_WAVE_EVENTS.len());
        for (hook, name) in
            NEXT_WAVE_HOOKS.iter().zip(NEXT_WAVE_EVENTS.iter())
        {
            assert_eq!(hook.event, *name);
            assert_eq!(hook.class, "X",
                    "{} class {}", name, hook.class);
            assert!(next_wave_x_ready(name),
                    "{} X API not ready", name);
            assert!(hook.hook.len() > 40, "{} hook", name);
            assert_eq!(next_wave_hook(name), Some(hook));
        }
        // Promoted events left the queue: no hook row.
        assert_eq!(next_wave_hook("PlayerFishEvent"), None);
        assert_eq!(next_wave_hook("FurnaceSmeltEvent")
            .map(|h| h.event), Some("inventory.smelt"));
        // The three events whose trigger lives in this file
        // are wired after-only and left the queue.
        for name in ["player.level_change", "world.load",
                     "server.load"] {
            assert!(event_def(name).unwrap().wired, "{}", name);
            assert_eq!(wired_phases(name), "after", "{}", name);
            assert!(!NEXT_WAVE_EVENTS.contains(&name), "{}", name);
            assert_eq!(next_wave_hook(name), None, "{}", name);
            assert_eq!(event_def_json(event_def(name).unwrap())
                ["next_wave_hook"], Json::Null, "{}", name);
        }
        let craft = event_def_json(
            event_def("inventory.craft").unwrap());
        assert_eq!(craft["next_wave_hook"], Json::Null);
        assert_eq!(craft["wired"], true);
        assert_eq!(craft["wired_phases"],
                   json!(["before", "after"]));
        let smelt = event_def_json(
            event_def("inventory.smelt").unwrap());
        assert_eq!(smelt["next_wave_hook"]["class"], "X");
        assert_eq!(smelt["next_wave_hook"]["wave"], 3);
        assert_eq!(smelt["next_wave_hook"]
            ["cancellable_before"], false);
        // Snapshot-after events: bed_leave after-only, the
        // other five gained a server before phase in the
        // 2026-12-16 reconciliation (cancellable today).
        for name in ["player.bed_enter",
                     "player.sneak_toggle",
                     "player.sprint_toggle", "entity.combust",
                     "inventory.armor_change"] {
            assert!(event_def(name).unwrap().wired, "{}", name);
            assert_eq!(wired_phases(name), "before|after",
                       "{}", name);
            assert!(!NEXT_WAVE_EVENTS.contains(&name), "{}", name);
            assert_eq!(next_wave_hook(name), None, "{}", name);
            assert!(cancellable_today(name), "{}", name);
        }
        assert_eq!(wired_phases("player.bed_leave"), "after");
        assert!(!cancellable_today("player.bed_leave"));
        // Edge payloads: only known players with the field on
        // both sides; first sighting / missing pose fire none.
        let old = json!([
            {"id": 1, "name": "Steve",
             "position": {"x": 0, "y": 64, "z": 0},
             "pose": {"sleeping": false, "sneaking": false,
                      "sprinting": true, "on_fire": false},
             "inventory": {"armor": [null, null, null, null]}},
            {"id": 2, "name": "Alex"},
        ]);
        let new = json!([
            {"id": 1, "name": "Steve",
             "position": {"x": 1, "y": 64, "z": 0},
             "pose": {"sleeping": true, "sneaking": true,
                      "sprinting": true, "on_fire": true},
             "inventory": {"armor": [
                 {"item": "minecraft:iron_helmet", "count": 1},
                 null, null, null]}},
            {"id": 2, "name": "Alex",
             "pose": {"sleeping": true}},
            {"id": 3, "name": "New",
             "pose": {"sleeping": true, "on_fire": true}},
        ]);
        let edges = snapshot_edge_payloads(&old, &new);
        let names: Vec<&str> =
            edges.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["player.bed_enter",
                           "player.sneak_toggle",
                           "entity.combust",
                           "inventory.armor_change"],
                   "{:?}", edges);
        assert_eq!(edges[0].1["sleeping"], true);
        assert_eq!(edges[0].1["position"]["x"], 1);
        assert_eq!(edges[1].1["sneaking"], true);
        assert_eq!(edges[2].1["duration"], Json::Null);
        assert_eq!(edges[2].1["entity"]["name"], "Steve");
        assert_eq!(edges[3].1["slot"], 36);
        assert_eq!(edges[3].1["armor_slot"], 0);
        assert_eq!(edges[3].1["old_item"], Json::Null);
        assert_eq!(edges[3].1["new_item"]["item"],
                   "minecraft:iron_helmet");
        // Reverse edges: wake + unsneak, no combust on the
        // falling on_fire edge, armor removal diffs too.
        let back = snapshot_edge_payloads(&new, &old);
        let names: Vec<&str> =
            back.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["player.bed_leave",
                           "player.sneak_toggle",
                           "inventory.armor_change"],
                   "{:?}", back);
        // Gliding edge (2026-12-16): pose.gliding diff fires
        // entity.gliding_toggle after-only, both directions;
        // missing field / first sighting fire nothing.
        let g_old = json!([{"id": 1, "name": "Steve",
            "pose": {"gliding": false}}]);
        let g_new = json!([{"id": 1, "name": "Steve",
            "pose": {"gliding": true}}]);
        let g = snapshot_edge_payloads(&g_old, &g_new);
        assert_eq!(g.len(), 1, "{:?}", g);
        assert_eq!(g[0].0, "entity.gliding_toggle");
        assert_eq!(g[0].1["gliding"], true);
        assert_eq!(g[0].1["entity"]["name"], "Steve");
        let g = snapshot_edge_payloads(&g_new, &g_old);
        assert_eq!(g.len(), 1, "{:?}", g);
        assert_eq!(g[0].1["gliding"], false);
        assert!(snapshot_edge_payloads(
            &json!([{"id": 1, "name": "Steve", "pose": {}}]),
            &g_new).is_empty());
        assert_eq!(wired_phases("entity.gliding_toggle"),
            "after");
        assert!(!cancellable_today("entity.gliding_toggle"));
        // Swimming edge (2026-12-16): pose.swimming diff
        // fires entity.swim_toggle after-only, both
        // directions; missing field / first sighting and a
        // gliding-only record fire nothing for it.
        let s_old = json!([{"id": 1, "name": "Steve",
            "pose": {"swimming": false}}]);
        let s_new = json!([{"id": 1, "name": "Steve",
            "pose": {"swimming": true}}]);
        let sw = snapshot_edge_payloads(&s_old, &s_new);
        assert_eq!(sw.len(), 1, "{:?}", sw);
        assert_eq!(sw[0].0, "entity.swim_toggle");
        assert_eq!(sw[0].1["swimming"], true);
        assert_eq!(sw[0].1["entity"]["name"], "Steve");
        let sw = snapshot_edge_payloads(&s_new, &s_old);
        assert_eq!(sw.len(), 1, "{:?}", sw);
        assert_eq!(sw[0].1["swimming"], false);
        assert!(snapshot_edge_payloads(
            &json!([{"id": 1, "name": "Steve", "pose": {}}]),
            &s_new).is_empty());
        assert!(snapshot_edge_payloads(&json!([]), &s_new)
            .is_empty());
        assert_eq!(wired_phases("entity.swim_toggle"),
            "after");
        assert!(!phase_wired("entity.swim_toggle", "before"));
        assert!(!cancellable_today("entity.swim_toggle"));
        assert!(mutable_today("entity.swim_toggle").is_empty());
        assert!(event_def("entity.swim_toggle").unwrap()
            .wiring.contains("NOT honoured"));
        assert!(SNAPSHOT_AFTER_EVENTS
            .contains(&"entity.swim_toggle"));
        assert!(snapshot_after_claim_guidance(
            "entity.swim_toggle").is_some());
        // Hand-swap diff (2026-12-16): exact main/offhand
        // stack exchange fires player.swap_hand_items
        // after-only, both directions; empty-hand equip,
        // identical stacks, a moved selected slot, a
        // count change and first sighting fire nothing.
        let hand = |main: Json, off: Json, slot: i64| {
            let mut slots = vec![json!(null); 9];
            slots[slot as usize] = main;
            json!([{"id": 1, "name": "Steve",
                "inventory": {"slots": slots,
                    "offhand": [off],
                    "selected_slot": slot}}])
        };
        let sword = json!({"item": "minecraft:iron_sword",
            "count": 1, "meta": 0});
        let shield = json!({"item": "minecraft:shield",
            "count": 1, "meta": 0});
        let h_old = hand(sword.clone(), shield.clone(), 0);
        let h_new = hand(shield.clone(), sword.clone(), 0);
        let h = snapshot_edge_payloads(&h_old, &h_new);
        assert_eq!(h.len(), 1, "{:?}", h);
        assert_eq!(h[0].0, "player.swap_hand_items");
        assert_eq!(h[0].1["main_hand"]["item"],
            "minecraft:shield");
        assert_eq!(h[0].1["off_hand"]["item"],
            "minecraft:iron_sword");
        assert_eq!(h[0].1["old_main_hand"]["item"],
            "minecraft:iron_sword");
        assert_eq!(h[0].1["player"]["name"], "Steve");
        let h = snapshot_edge_payloads(&h_new, &h_old);
        assert_eq!(h.len(), 1, "{:?}", h);
        assert_eq!(h[0].1["main_hand"]["item"],
            "minecraft:iron_sword");
        // Empty-hand equip is not a swap.
        assert!(snapshot_edge_payloads(
            &hand(shield.clone(), json!(null), 0),
            &hand(json!(null), shield.clone(), 0)).is_empty());
        // Identical stacks: indistinguishable, no fire.
        assert!(snapshot_edge_payloads(
            &hand(shield.clone(), shield.clone(), 0),
            &hand(shield.clone(), shield.clone(), 0))
            .is_empty());
        // Selected slot moved: not a swap.
        assert!(snapshot_edge_payloads(&h_old,
            &hand(shield.clone(), sword.clone(), 1))
            .is_empty());
        // Count changed alongside: no exact exchange.
        let two_shields = json!({"item": "minecraft:shield",
            "count": 2, "meta": 0});
        assert!(snapshot_edge_payloads(&h_old,
            &hand(two_shields, sword.clone(), 0)).is_empty());
        assert!(snapshot_edge_payloads(&json!([]), &h_new)
            .is_empty());
        assert_eq!(wired_phases("player.swap_hand_items"),
            "after");
        assert!(!phase_wired("player.swap_hand_items",
            "before"));
        assert!(!cancellable_today("player.swap_hand_items"));
        assert!(mutable_today("player.swap_hand_items")
            .is_empty());
        assert!(event_def("player.swap_hand_items").unwrap()
            .wiring.contains("NOT honoured"));
        assert!(SNAPSHOT_AFTER_EVENTS
            .contains(&"player.swap_hand_items"));
        assert!(snapshot_after_claim_guidance(
            "player.swap_hand_items").is_some());
        // Dimension diff (2026-12-16): snapshot dimension
        // change fires player.dimension_change after (the
        // before phase is the server.rs gate), both
        // directions; same dimension, missing/out-of-range
        // dimension and first sighting fire nothing.
        let d_old = json!([{"id": 1, "name": "Steve",
            "dimension": 0,
            "position": {"x": 0, "y": 64, "z": 0}}]);
        let d_new = json!([{"id": 1, "name": "Steve",
            "dimension": 1,
            "position": {"x": 5, "y": 70, "z": -3}}]);
        let d = snapshot_edge_payloads(&d_old, &d_new);
        assert_eq!(d.len(), 1, "{:?}", d);
        assert_eq!(d[0].0, "player.dimension_change");
        assert_eq!(d[0].1["from_dimension"], 0);
        assert_eq!(d[0].1["to_dimension"], 1);
        assert_eq!(d[0].1["to_position"]["x"], 5);
        assert_eq!(d[0].1["source"], "snapshot");
        assert_eq!(d[0].1["player"]["name"], "Steve");
        let d = snapshot_edge_payloads(&d_new, &d_old);
        assert_eq!(d.len(), 1, "{:?}", d);
        assert_eq!(d[0].1["from_dimension"], 1);
        assert_eq!(d[0].1["to_dimension"], 0);
        assert!(snapshot_edge_payloads(&d_old, &d_old)
            .is_empty());
        assert!(snapshot_edge_payloads(
            &json!([{"id": 1, "name": "Steve"}]),
            &d_new).is_empty());
        assert!(snapshot_edge_payloads(&d_old,
            &json!([{"id": 1, "name": "Steve",
                     "dimension": 7}])).is_empty());
        assert!(snapshot_edge_payloads(&json!([]), &d_new)
            .is_empty());
        assert_eq!(wired_phases("player.dimension_change"),
            "before|after");
        assert!(cancellable_today("player.dimension_change"));
        assert!(SNAPSHOT_AFTER_EVENTS
            .contains(&"player.dimension_change"));
        assert!(snapshot_after_claim_guidance(
            "player.dimension_change").is_some());
        // Vitals diffs (2026-12-16): xp_total delta fires
        // player.exp_change after (amount=observed delta,
        // losses included), food/saturation move fires
        // player.food_change after; unchanged, missing
        // fields and first sighting fire nothing. Both
        // stay before|after wired (host-call before gate),
        // count unchanged.
        let v_old = json!([{"id": 1, "name": "Steve",
            "xp_total": 100, "food": 10, "saturation": 2.0}]);
        let v_new = json!([{"id": 1, "name": "Steve",
            "xp_total": 137, "food": 14, "saturation": 8.0}]);
        let v = snapshot_edge_payloads(&v_old, &v_new);
        assert_eq!(v.len(), 2, "{:?}", v);
        assert_eq!(v[0].0, "player.exp_change");
        assert_eq!(v[0].1["amount"], 37);
        assert_eq!(v[0].1["old_xp_total"], 100);
        assert_eq!(v[0].1["xp_total"], 137);
        assert_eq!(v[0].1["source"], "snapshot");
        assert_eq!(v[1].0, "player.food_change");
        assert_eq!(v[1].1["food"], 14.0);
        assert_eq!(v[1].1["old_food"], 10.0);
        assert_eq!(v[1].1["saturation"], 8.0);
        assert_eq!(v[1].1["cause"], "snapshot");
        // XP loss (enchant/death reset) is a delta too;
        // saturation-only move fires food_change alone.
        let v = snapshot_edge_payloads(&v_new, &json!(
            [{"id": 1, "name": "Steve", "xp_total": 0,
              "food": 14, "saturation": 7.0}]));
        assert_eq!(v.len(), 2, "{:?}", v);
        assert_eq!(v[0].1["amount"], -137);
        assert_eq!(v[1].0, "player.food_change");
        assert_eq!(v[1].1["food"], 14.0);
        assert!(snapshot_edge_payloads(&v_old, &v_old)
            .is_empty());
        assert!(snapshot_edge_payloads(
            &json!([{"id": 1, "name": "Steve"}]),
            &v_new).is_empty());
        assert!(snapshot_edge_payloads(&json!([]), &v_new)
            .is_empty());
        assert_eq!(wired_phases("player.exp_change"),
            "before|after");
        assert_eq!(wired_phases("player.food_change"),
            "before|after");
        assert!(SNAPSHOT_AFTER_EVENTS
            .contains(&"player.exp_change"));
        assert!(SNAPSHOT_AFTER_EVENTS
            .contains(&"player.food_change"));
        assert!(snapshot_after_claim_guidance(
            "player.exp_change").is_some());
        assert!(snapshot_after_claim_guidance(
            "player.food_change").is_some());
        assert!(event_def("player.exp_change").unwrap()
            .wiring.contains("NOT fired"));
        assert!(event_def("player.food_change").unwrap()
            .wiring.contains("NOT fired"));
        assert!(snapshot_edge_payloads(&old, &old).is_empty());
        assert!(snapshot_edge_payloads(&json!({}), &new)
            .is_empty());
        // Snapshot diff: only a known player whose known
        // level actually changed fires; join/first sighting
        // and level-less records never invent a change.
        let old = json!([
            {"id": 1, "name": "Steve", "xp_level": 5},
            {"id": 2, "name": "Alex", "xp_level": 3},
            {"name": "NoId", "level": 1},
        ]);
        let new = json!([
            {"id": 1, "name": "Steve", "xp_level": 7,
             "xp_total": 400},
            {"id": 2, "name": "Alex", "xp_level": 3},
            {"name": "noid", "level": 2},
            {"id": 3, "name": "New", "xp_level": 10},
            {"id": 4, "name": "NoLevel"},
        ]);
        let payloads = level_change_payloads(&old, &new);
        assert_eq!(payloads.len(), 2, "{:?}", payloads);
        assert_eq!(payloads[0]["player"]["name"], "Steve");
        assert_eq!(payloads[0]["old_level"], 5);
        assert_eq!(payloads[0]["new_level"], 7);
        assert_eq!(payloads[0]["xp_total"], 400);
        assert_eq!(payloads[1]["old_level"], 1);
        assert_eq!(payloads[1]["new_level"], 2);
        assert!(level_change_payloads(&json!({}), &new).is_empty());
        assert!(level_change_payloads(&old, &old).is_empty());
        // Load payloads: snapshot values when fed, honest
        // nulls otherwise; one world payload per dimension.
        let server = server_load_payload(
            &json!({"version": "0.7.2", "motd": "hi"}), 2);
        assert_eq!(server["version"], "0.7.2");
        assert_eq!(server["motd"], "hi");
        assert_eq!(server["api_version"], PLUGIN_API_VERSION);
        assert_eq!(server["plugins_enabled"], 2);
        let server = server_load_payload(&json!({}), 0);
        assert_eq!(server["version"], Json::Null);
        assert_eq!(server["motd"], Json::Null);
        let worlds = world_load_payloads(
            &json!({}), &json!({"seed": 42, "world": "w"}));
        assert_eq!(worlds.len(), 3);
        for (dim, payload) in worlds.iter().enumerate() {
            assert_eq!(payload["dimension"], dim as i64);
            assert_eq!(payload["seed"], 42);
            assert_eq!(payload["world"], "w");
        }
        assert_eq!(worlds[1]["dimension_key"],
                   "minecraft:the_nether");
        // Dispatch: no listeners = proceed/false; wrong
        // event or phase fails closed, never ungated.
        let dir = temp_dir("nextwave");
        let mut mgr = PluginManager::new(dir.clone(), true);
        let payload = inventory_event_payload(
            json!({"name": "Steve"}), json!({"count": 1}));
        assert!(mgr.fire_next_wave_before(
            "inventory.craft", payload.clone()).is_some());
        assert!(!mgr.fire_next_wave_after(
            "inventory.craft", payload));
        assert!(mgr.fire_next_wave_before(
            "player.level_change", json!({})).is_none(),
            "after-only catalog event has no before phase");
        // Promoted wired phases dispatch through the same
        // entry points (server.rs call sites unchanged);
        // an after-only promotion's before still refuses.
        assert!(mgr.fire_next_wave_before(
            "player.fish", json!({})).is_some());
        assert!(mgr.fire_next_wave_before(
            "entity.tame", json!({})).is_none(),
            "tame before owed (entities gate), fail-closed");
        assert!(mgr.fire_next_wave_before(
            "inventory.smelt", json!({
                "position": {"x": 1, "y": 64, "z": 2},
                "input": "minecraft:iron_ore",
                "result": "minecraft:iron_ingot",
                "xp": 1, "dimension": 0})).is_some(),
            "X dispatch-ready, not wired");
        assert!(mgr.fire_next_wave_before(
            "inventory.smelt", json!({})).is_none(),
            "half-shaped X payload refuses, fail-closed");
        assert!(mgr.fire_next_wave_before(
            "inventory.prepare_craft", json!({})).is_none(),
            "after-only catalog event has no before phase");
        assert!(mgr.fire_next_wave_before(
            "player.bed_leave", json!({})).is_none(),
            "after-only catalog event has no before phase");
        // Snapshot-after events with a server funnel dispatch
        // before through the same entry points (no listeners
        // = proceed).
        assert!(mgr.fire_next_wave_before(
            "player.bed_enter", json!({})).is_some());
        assert!(mgr.fire_next_wave_before(
            "player.sneak_toggle", json!({})).is_some());
        assert_eq!(event_counts(), (223, 103, 5, 115));
        assert!(!mgr.fire_next_wave_after("no.such_event",
                                          json!({})));
        // Load announcement is consumed once, even with no
        // plugins, and a rescan does not re-fire it.
        assert!(!mgr.load_events_fired);
        mgr.load_all();
        assert!(mgr.load_events_fired);
        mgr.load_all();
        assert!(mgr.load_events_fired);
        // Snapshot refresh with no listeners stays a plain
        // store (level diff gated off).
        mgr.set_snapshot(new, json!({}));
        assert_eq!(mgr.snapshot_players.as_array().unwrap().len(), 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wave5_x_channel_contracts_and_no_count_move() {
        // Contracts mirror the queue exactly, in order, and
        // agree with the catalog (mutable, phases) + hooks.
        assert_eq!(X_CHANNEL_CONTRACTS.len(), 5);
        assert_eq!(event_counts(), (223, 103, 5, 115));
        for (contract, name) in X_CHANNEL_CONTRACTS.iter()
            .zip(NEXT_WAVE_EVENTS.iter())
        {
            assert_eq!(contract.event, *name);
            assert_eq!(x_channel_contract(name), Some(contract));
            let def = event_def(name).unwrap();
            assert!(!def.wired, "{} wired?!", name);
            assert_eq!(def.phases, "before|after", "{}", name);
            assert!(def.cancellable, "{}", name);
            assert_eq!(contract.mutable, def.mutable,
                "{} mutable drift vs catalog", name);
            assert!(!cancellable_today(name),
                "{} cancellable today without a channel", name);
            assert_eq!(wired_phases(name), "", "{}", name);
            for text in [contract.owner, contract.channel,
                         contract.intent, contract.commit,
                         contract.cancel_effect,
                         contract.dedup_key] {
                assert!(text.len() > 10,
                    "{} contract text too thin: {:?}", name, text);
            }
            // Promotion rule: no server firing, no move.
            assert_eq!(x_promotable_phases(name, false, false),
                       None, "{}", name);
            assert_eq!(x_promotable_phases(name, false, true),
                       Some("after"), "{}", name);
            assert_eq!(x_promotable_phases(name, true, false),
                       Some("before"), "{}", name);
            assert_eq!(x_promotable_phases(name, true, true),
                       Some("before|after"), "{}", name);
            // Introspection carries the channel contract.
            let info = event_def_json(def);
            assert_eq!(info["wired"], false, "{}", name);
            assert_eq!(info["cancellable_today"], false,
                       "{}", name);
            assert_eq!(info["next_wave_hook"]["channel"]
                ["owner"], contract.owner, "{}", name);
            assert_eq!(info["next_wave_hook"]["channel"]
                ["channel"], contract.channel, "{}", name);
            assert_eq!(info["next_wave_hook"]["channel"]
                ["hot_path_gate"], contract.hot_path_gate,
                "{}", name);
        }
        // Owners/channels: 2 entities + 3 containers sharing
        // one ContainerEffect queue; only move_item is hot.
        let owners: Vec<&str> = X_CHANNEL_CONTRACTS.iter()
            .map(|c| c.owner).collect();
        assert_eq!(owners, ["entities.rs", "entities.rs",
                            "containers.rs", "containers.rs",
                            "containers.rs"]);
        for contract in &X_CHANNEL_CONTRACTS[2..] {
            assert!(contract.channel.contains("ContainerEffect"),
                "{} must share the queue", contract.event);
        }
        let hot: Vec<&str> = X_CHANNEL_CONTRACTS.iter()
            .filter(|c| c.hot_path_gate)
            .map(|c| c.event).collect();
        assert_eq!(hot, ["inventory.move_item"]);
        // Alias resolves; wired/unqueued/unknown have none.
        assert_eq!(x_channel_contract("FurnaceSmeltEvent")
            .map(|c| c.event), Some("inventory.smelt"));
        for name in ["inventory.craft", "entity.tame",
                     "vehicle.enter", "no.such_event"] {
            assert_eq!(x_channel_contract(name), None, "{}", name);
            assert_eq!(x_promotable_phases(name, true, true),
                       None, "{}", name);
        }
        // Payload contract: every catalog field present
        // (null allowed), cancelled inserted, junk refused.
        let smelt = x_channel_payload("inventory.smelt", json!({
            "position": {"x": 1, "y": 64, "z": 2},
            "input": "minecraft:iron_ore",
            "result": "minecraft:iron_ingot",
            "xp": 1, "dimension": 0,
        })).unwrap();
        assert_eq!(smelt["cancelled"], false);
        assert_eq!(smelt["result"], "minecraft:iron_ingot");
        let hit = x_channel_payload("entity.projectile_hit",
            json!({"entity": {"id": 7}, "shooter": null,
                   "hit_entity": {"id": 9},
                   "hit_block": null,
                   "position": {"x": 0.0, "y": 64.0, "z": 0.0}}))
            .unwrap();
        assert_eq!(hit["hit_block"], Json::Null);
        assert!(x_channel_payload("inventory.smelt",
            json!({"result": "minecraft:iron_ingot"})).is_none(),
            "missing catalog fields must refuse");
        assert!(x_channel_payload("inventory.brew",
            json!(["not", "an", "object"])).is_none());
        assert!(x_channel_payload("inventory.craft",
            json!({})).is_none(), "non-X has no X payload");
        // Dispatch-readiness is NOT wiring: firing all five
        // through the integrator entry points (no listeners)
        // moves no count, wires no phase, enables no cancel.
        let dir = temp_dir("wave5x");
        let mut mgr = PluginManager::new(dir.clone(), true);
        // One contract-valid intent per X event.
        let intents: [(&str, Json); 5] = [
            ("entity.projectile_hit", json!({
                "entity": {"id": 7}, "shooter": null,
                "hit_entity": {"id": 9}, "hit_block": null,
                "position": {"x": 0.0, "y": 64.0, "z": 0.0}})),
            ("entity.transform", json!({
                "entity": {"id": 8},
                "from_type": "minecraft:zombie_villager",
                "to_type": "minecraft:villager",
                "cause": "cure"})),
            ("inventory.smelt", json!({
                "position": {"x": 1, "y": 64, "z": 2},
                "input": "minecraft:iron_ore",
                "result": "minecraft:iron_ingot",
                "xp": 1, "dimension": 0})),
            ("inventory.brew", json!({
                "position": {"x": 1, "y": 64, "z": 2},
                "ingredient": "minecraft:nether_wart",
                "results": ["minecraft:awkward_potion"],
                "dimension": 0})),
            ("inventory.move_item", json!({
                "from_position": {"x": 1, "y": 65, "z": 2},
                "to_position": {"x": 1, "y": 64, "z": 2},
                "item": "minecraft:iron_ingot",
                "count": 1, "cause": "hopper"})),
        ];
        for (name, intent) in &intents {
            assert!(NEXT_WAVE_EVENTS.contains(name), "{}", name);
            assert!(mgr.fire_next_wave_before(
                name, intent.clone()).is_some(), "{}", name);
            assert!(!mgr.fire_next_wave_after(
                name, intent.clone()),
                "{} after with no listeners", name);
            // Typed gate: valid intent proceeds unchanged
            // with no listeners; half-shaped is Invalid,
            // never confused with a plugin cancel.
            assert!(matches!(
                mgr.gate_x_intent(name, intent.clone()),
                XGate::Proceed(_)), "{}", name);
            assert_eq!(mgr.gate_x_intent(name, json!({})),
                XGate::Invalid, "{}", name);
            assert!(!mgr.fire_x_after(name, json!({}), None),
                "{} half-shaped after refuses", name);
            assert!(!event_def(name).unwrap().wired, "{}", name);
            assert_eq!(wired_phases(name), "", "{}", name);
            assert!(!cancellable_today(name), "{}", name);
        }
        assert_eq!(mgr.gate_x_intent(
            "inventory.craft", json!({})), XGate::Invalid,
            "non-X event has no X gate");
        assert_eq!(event_counts(), (223, 103, 5, 115),
            "X dispatch must not move the wired count");
        assert_eq!(wave_wired_target(3), 106,
            "106 stays a target, not a claim");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn host_call_gates_lightning_item_spawn_motion_food() {
        // 2026-12-16 host-call promotions: trigger lives in
        // this file, so before|after is honest for the
        // host-call path (natural paths NOT fired, named in
        // each wiring text). No listeners = queue unchanged.
        for name in ["entity.lightning", "entity.item_spawn",
                     "entity.motion"] {
            assert!(event_def(name).unwrap().wired, "{}", name);
            assert_eq!(wired_phases(name), "before|after",
                "{}", name);
            assert!(cancellable_today(name), "{}", name);
            assert!(!NEXT_WAVE_EVENTS.contains(&name),
                "{}", name);
            assert!(event_def(name).unwrap().wiring
                .contains("NOT fired yet"), "{}", name);
        }
        assert_eq!(event_counts(), (223, 103, 5, 115));
        let dir = temp_dir("hostgates2");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.set_snapshot(
            json!([{"id": 1, "name": "Steve", "food": 18}]),
            json!({}));
        let call = |mgr: &mut PluginManager, name: &str,
                    args: Json| {
            mgr.handle_host_call("demo", name, &args).unwrap()
        };
        assert_eq!(call(&mut mgr, "world.strike_lightning",
            json!({"position": {"x": 1, "y": 64, "z": 2},
                   "dimension": 0}))["queued"], true);
        assert_eq!(call(&mut mgr, "world.drop_item",
            json!({"item": "minecraft:stick", "count": 3,
                   "position": {"x": 1, "y": 64, "z": 2}}))
            ["queued"], true);
        assert_eq!(call(&mut mgr, "entity.set_velocity",
            json!({"id": 42,
                   "velocity": {"x": 1, "y": 2, "z": 3}}))
            ["queued"], true);
        // Known-player id: queues ungated (mob-only applier).
        assert_eq!(call(&mut mgr, "entity.set_velocity",
            json!({"id": 1,
                   "velocity": {"x": 0, "y": 1, "z": 0}}))
            ["queued"], true);
        assert_eq!(call(&mut mgr, "player.set_saturation",
            json!({"player": "Steve", "saturation": 5.0}))
            ["queued"], true);
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 5, "{:?}", actions);
        assert_eq!(actions[0]["action"],
            "world.strike_lightning");
        assert_eq!(actions[0]["position"]["x"], 1.0);
        assert_eq!(actions[1]["action"], "world.drop_item");
        assert_eq!(actions[1]["count"], 3);
        assert_eq!(actions[2]["action"],
            "entity.set_velocity");
        assert_eq!(actions[2]["velocity"]["y"], 2.0);
        assert_eq!(actions[4]["action"],
            "player.set_saturation");
        assert_eq!(actions[4]["saturation"], 5.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn host_call_gates_time_weather_explosion() {
        // 2026-12-16 host-call wave, this file only:
        // world.time_change is the +1 wired event (97 -> 98);
        // weather_change/explosion only completed their
        // before phase (server.rs already fired their after).
        // Natural befores stay NOT fired, named per row; the
        // 5 X events are untouched and still unwired.
        for name in ["world.time_change",
                     "world.weather_change",
                     "world.explosion"] {
            assert!(event_def(name).unwrap().wired, "{}", name);
            assert_eq!(wired_phases(name), "before|after",
                "{}", name);
            assert!(cancellable_today(name), "{}", name);
            assert!(!NEXT_WAVE_EVENTS.contains(&name),
                "{}", name);
            assert!(event_def(name).unwrap().wiring
                .contains("NOT fired yet"), "{}", name);
        }
        assert_eq!(event_counts(), (223, 103, 5, 115));
        assert_eq!(wave_wired_target(3), 106);
        // Phase split: 55 before|after / 9 before / 37 after
        // (gliding/swim/swap_hand after-only snapshot edges
        // took the total 98 -> 99 -> 100 -> 101, then the
        // dimension_change snapshot after completed its
        // before|after: 54/10/37 -> 55/9/37).
        let split = |phases: &str| WIRED_PHASES.iter()
            .filter(|(_, p)| *p == phases).count();
        assert_eq!((split("before|after"), split("before"),
                    split("after")), (55, 9, 37));
        let dir = temp_dir("hostgates3");
        let mut mgr = PluginManager::new(dir.clone(), true);
        // Snapshot weather clear: set_weather rain is no
        // thunder edge, thunder is; both queue exactly once
        // (no listeners = gates pass the payload through).
        mgr.set_world_snapshot(json!({
            "time_of_day": 1000, "weather": "clear"}));
        let call = |mgr: &mut PluginManager, name: &str,
                    args: Json| {
            mgr.handle_host_call("demo", name, &args).unwrap()
        };
        assert_eq!(call(&mut mgr, "world.set_time",
            json!({"time_of_day": 6000}))["queued"], true);
        assert_eq!(call(&mut mgr, "world.set_weather",
            json!({"weather": "rain"}))["queued"], true);
        assert_eq!(call(&mut mgr, "world.set_weather",
            json!({"weather": "thunder"}))["queued"], true);
        assert_eq!(call(&mut mgr, "world.create_explosion",
            json!({"position": {"x": 1, "y": 64, "z": 2},
                   "radius": 4.0, "dimension": 0}))["queued"],
            true);
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 4, "{:?}", actions);
        assert_eq!(actions[0]["action"], "world.set_time");
        assert_eq!(actions[0]["time_of_day"], 6000);
        assert_eq!(actions[1]["weather"], "rain");
        assert_eq!(actions[2]["weather"], "thunder");
        assert_eq!(actions[3]["action"],
            "world.create_explosion");
        assert_eq!(actions[3]["radius"], 4.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn host_call_gates_despawn_and_animation() {
        // 2026-12-16 host-call wave, this file only:
        // entity.despawn before gates entity.remove (after
        // stays server.rs remove_mob; natural-despawn before
        // NOT fired, reason rewrite NOT honoured by the
        // applier — both named in the wiring text), and
        // player.animation before also gates the
        // player.play_animation host call (after still NOT
        // fired). Wired total stays 98; only the phase split
        // moves 53/10/35 -> 54/10/34.
        assert_eq!(wired_phases("entity.despawn"),
            "before|after");
        assert_eq!(wired_phases("player.animation"), "before");
        for name in ["entity.despawn", "player.animation"] {
            assert!(event_def(name).unwrap().wired, "{}", name);
            assert!(cancellable_today(name), "{}", name);
            assert!(!NEXT_WAVE_EVENTS.contains(&name),
                "{}", name);
            assert!(event_def(name).unwrap().wiring
                .contains("NOT fired yet"), "{}", name);
        }
        assert!(event_def("entity.despawn").unwrap().wiring
            .contains("does NOT honour it yet"));
        assert_eq!(event_counts(), (223, 103, 5, 115));
        let dir = temp_dir("hostgates4");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.set_snapshot(
            json!([{"id": 1, "name": "Steve"}]), json!({}));
        let call = |mgr: &mut PluginManager, name: &str,
                    args: Json| {
            mgr.handle_host_call("demo", name, &args).unwrap()
        };
        // No listeners = gates pass through, queue unchanged.
        assert_eq!(call(&mut mgr, "entity.remove",
            json!({"id": 42}))["queued"], true);
        // Known-player id: queues ungated (applier refuses).
        assert_eq!(call(&mut mgr, "entity.remove",
            json!({"id": 1}))["queued"], true);
        assert_eq!(call(&mut mgr, "player.play_animation",
            json!({"player": "Steve",
                   "animation": "swing"}))["queued"], true);
        // entity.play_animation: no catalog event, ungated.
        assert_eq!(call(&mut mgr, "entity.play_animation",
            json!({"id": 42,
                   "animation": "crit"}))["queued"], true);
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 4, "{:?}", actions);
        assert_eq!(actions[0]["action"], "entity.remove");
        assert_eq!(actions[0]["id"], 42);
        assert_eq!(actions[0]["reason"], "plugin");
        assert_eq!(actions[1]["action"], "entity.remove");
        assert_eq!(actions[2]["action"],
            "player.play_animation");
        assert_eq!(actions[2]["animation"], "swing");
        assert_eq!(actions[3]["action"],
            "entity.play_animation");
        assert_eq!(actions[3]["animation"], "crit");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wave_plan_counts_and_duplicate_after_guard() {
        // Waves 1 (S) + 2 (M) landed in server.rs, +1 host-call
        // gate in this file + snapshot gliding/swimming
        // edges: 103 wired today; only wave 3 (5 X
        // events) -> 106.
        for (wave, n, target) in
            [(1u8, 0usize, 101usize), (2, 0, 101), (3, 5, 106)]
        {
            assert_eq!(NEXT_WAVE_HOOKS.iter()
                .filter(|h| h.wave == wave).count(), n);
            assert_eq!(wave_wired_target(wave), target);
        }
        assert_eq!(event_counts(), (223, 103, 5, 115));
        // Honest cancellable-before: 0/5 — every remaining
        // row is X-class with no channel yet.
        assert_eq!(NEXT_WAVE_HOOKS.iter()
            .filter(|h| h.cancellable_before).count(), 0);
        for h in NEXT_WAVE_HOOKS {
            assert_eq!(h.wave, 3, "{}", h.event);
            assert_eq!(h.class, "X", "{}", h.event);
            if h.class == "X" {
                assert!(!h.cancellable_before, "{}", h.event);
            }
            assert_eq!(next_wave_wave(h.event), Some(h.wave));
            assert_eq!(next_wave_cancellable_before(h.event),
                       h.cancellable_before);
            let j = event_def_json(
                event_def(h.event).unwrap());
            assert_eq!(j["next_wave_hook"]["wave"], h.wave);
            assert_eq!(j["next_wave_hook"]
                ["cancellable_before"], h.cancellable_before);
            assert_eq!(j["wired"], false, "{}", h.event);
        }
        for name in ["block.dispense",
                     "player.resource_pack_status",
                     "inventory.prepare_craft",
                     "inventory.item_break",
                     "entity.tame", "inventory.smelt"] {
            assert!(!next_wave_cancellable_before(name),
                    "{}", name);
        }
        // Promoted: no longer a next-wave row at all.
        assert!(!next_wave_cancellable_before("player.fish"));
        assert!(cancellable_today("player.fish"));
        assert!(!next_wave_cancellable_before("player.join"));
        // Dispatchable = wired phase OR remaining X queue
        // OR snapshot-after completion; catalog phase must
        // exist; after-only before stays refused.
        assert!(next_wave_dispatchable(
            "inventory.craft", "before")); // promoted wired
        assert!(next_wave_dispatchable(
            "inventory.smelt", "before")); // queued X
        assert!(next_wave_dispatchable(
            "player.bed_enter", "before"));
        assert!(!next_wave_dispatchable(
            "player.bed_leave", "before"));
        assert!(next_wave_dispatchable(
            "player.level_change", "after"));
        assert!(!next_wave_dispatchable(
            "entity.tame", "before")); // after-only, owed
        assert!(next_wave_dispatchable(
            "player.join", "after")); // wired phase
        assert!(!next_wave_dispatchable(
            "player.move", "after")); // before-only wired
        assert!(!next_wave_dispatchable("no.such", "after"));
        assert!(!next_wave_x_ready("inventory.craft"));
        assert!(next_wave_x_ready("inventory.move_item"));

        // Duplicate-after guard, both orders, exactly one.
        let dir = temp_dir("dupafter");
        let mut mgr = PluginManager::new(dir.clone(), true);
        let snap = json!({"player": {"id": 1, "name": "Steve"},
                          "sneaking": true, "source": "snapshot"});
        let serv = json!({"player": {"id": 1, "name": "Steve"},
                          "sneaking": true});
        // Snapshot first (wrapper order), server suppressed.
        assert!(mgr.guard_after(
            "player.sneak_toggle", &snap, "snapshot"));
        assert!(!mgr.guard_after(
            "player.sneak_toggle", &serv, "server"));
        // Rapid off->on: each edge delivers once.
        let off = json!({"player": {"id": 1},
                         "sneaking": false});
        assert!(mgr.guard_after(
            "player.sneak_toggle", &off, "server"));
        assert!(mgr.guard_after(
            "player.sneak_toggle", &serv, "server"));
        assert!(!mgr.guard_after(
            "player.sneak_toggle", &snap, "snapshot"));
        // Same source repeats are not duplicates (combust
        // re-ignition extending a burn).
        let burn = json!({"entity": {"id": 1},
                          "duration": 100, "cause": "ignite"});
        assert!(mgr.guard_after(
            "entity.combust", &burn, "server"));
        assert!(mgr.guard_after(
            "entity.combust", &burn, "server"));
        // Armor shapes differ per source, key must match:
        // snapshot slot 36 + item record vs server slot 0 +
        // item name.
        let a_snap = json!({"player": {"name": "Steve"},
            "slot": 36, "armor_slot": 0, "old_item": null,
            "new_item": {"item": "minecraft:iron_helmet",
                         "count": 1}});
        let a_serv = json!({"player": {"name": "steve"},
            "slot": 0, "old_item": null,
            "new_item": "minecraft:iron_helmet"});
        assert!(mgr.guard_after(
            "inventory.armor_change", &a_snap, "snapshot"));
        assert!(!mgr.guard_after(
            "inventory.armor_change", &a_serv, "server"));
        // Other slot independent.
        let a2 = json!({"player": {"name": "Steve"},
            "slot": 1, "new_item": "minecraft:iron_chestplate"});
        assert!(mgr.guard_after(
            "inventory.armor_change", &a2, "server"));
        // Unkeyable payloads never suppress.
        assert!(mgr.guard_after("player.sneak_toggle",
            &json!({"sneaking": true}), "snapshot"));
        assert!(mgr.guard_after("player.sneak_toggle",
            &json!({"sneaking": true}), "server"));
        // Vitals shapes differ per source, key must
        // match: host add_xp amount + record xp_total
        // predicts the snapshot xp_total; host set_food
        // food=14.0 matches snapshot food=14.
        let xp_host = json!({"player":
                {"id": 1, "name": "Steve", "xp_total": 100},
            "amount": 37, "queued": true});
        let xp_snap = json!({"player":
                {"id": 1, "name": "Steve", "xp_total": 137},
            "amount": 37, "xp_total": 137,
            "source": "snapshot"});
        assert!(mgr.guard_after(
            "player.exp_change", &xp_host, "server"));
        assert!(!mgr.guard_after(
            "player.exp_change", &xp_snap, "snapshot"));
        // A later, different total delivers again.
        let xp_next = json!({"player": {"id": 1},
            "amount": 5, "xp_total": 142,
            "source": "snapshot"});
        assert!(mgr.guard_after(
            "player.exp_change", &xp_next, "snapshot"));
        let food_host = json!({"player": {"id": 1},
            "food": 14.0, "saturation": null,
            "cause": "plugin", "queued": true});
        let food_snap = json!({"player": {"id": 1},
            "food": 14, "saturation": 8.0,
            "cause": "snapshot", "source": "snapshot"});
        assert!(mgr.guard_after(
            "player.food_change", &food_host, "server"));
        assert!(!mgr.guard_after(
            "player.food_change", &food_snap, "snapshot"));
        // Explicit dedup key suppresses any source (two
        // hooked sites, one action).
        let d = json!({"player": {"id": 1},
                       "_dedup_key": "bucket:1:42"});
        assert!(mgr.guard_after(
            "player.bucket_empty", &d, "server"));
        assert!(!mgr.guard_after(
            "player.bucket_empty", &d, "server"));
        // Claim guidance: every snapshot event says do not
        // claim yet (funnel misses a cause); non-snapshot
        // has no guidance. Nothing claimed by default.
        for name in SNAPSHOT_AFTER_EVENTS {
            let g = snapshot_after_claim_guidance(name)
                .unwrap_or_else(|| panic!("{} guidance", name));
            assert!(g.starts_with("DO NOT CLAIM"),
                    "{} guidance: {}", name, g);
            assert!(!mgr.server_after_claimed(name), "{}", name);
        }
        assert_eq!(snapshot_after_claim_guidance(
            "inventory.craft"), None);
        // Claim: only snapshot-after events, reversible.
        assert!(mgr.claim_server_after("player.bed_enter"));
        assert!(mgr.server_after_claimed("PlayerBedEnterEvent"));
        assert!(!mgr.claim_server_after("inventory.craft"));
        assert!(mgr.release_server_after("player.bed_enter"));
        assert!(!mgr.server_after_claimed("player.bed_enter"));
        // fire_after_once refuses phase-less/unknown events.
        assert!(!mgr.fire_after_once(
            "k", "no.such_event", json!({})));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn host_call_next_wave_events_gate_queue() {
        // 12 NEXT_WAVE events wired at their plugins.rs
        // host-call triggers: before cancel/rewrite decides
        // what queues, after observes the queued action.
        if Command::new(python_exe()).arg("--version")
            .output().is_err()
        {
            eprintln!("python3 missing; skipping subprocess test");
            return;
        }
        let dir = temp_dir("hostwave");
        let pdir = dir.join("plugins").join("demo");
        std::fs::create_dir_all(&pdir).unwrap();
        let sdk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("sdk/python/velors.py");
        std::fs::copy(&sdk, pdir.join("velors.py")).unwrap();
        std::fs::write(pdir.join("main.py"), r#"
from velors import Plugin, on
class Demo(Plugin):
    @on("server.broadcast")
    def bc(self, e):
        if "block" in e.message:
            e.cancelled = True
        elif e.message == "hi":
            e.message = "hello"
    @on("server.broadcast", phase="after")
    def bc_after(self, e):
        self.host_call("kv.set", key="last_bc",
                       value=e.data.get("message"))
    @on("server.command")
    def cmd(self, e):
        if e.command.strip() == "stop":
            e.cancelled = True
    @on("world.time_skip")
    def ts(self, e):
        e.skip_amount = 100
    @on("world.thunder_change")
    def th(self, e):
        e.thundering = False
    @on("entity.regain_health")
    def heal(self, e):
        e.amount = 5
    @on("player.velocity")
    def vel(self, e):
        e.velocity = {"x": 1, "y": 2, "z": 3}
    @on("entity.potion_effect")
    def pot(self, e):
        if e.effect == "poison":
            e.cancelled = True
    @on("player.food_change")
    def food(self, e):
        e.food = 10
    @on("player.exp_change")
    def xp(self, e):
        e.amount = 7
    @on("entity.teleport")
    def tp(self, e):
        e.to_position = {"x": 9, "y": 70, "z": 9}
    @on("world.save")
    def save(self, e):
        e.cancelled = True
    @on("world.spawn_change")
    def spawn(self, e):
        if e.spawn_position["x"] < 0:
            e.cancelled = True
        elif e.spawn_position["x"] == 5:
            e.spawn_position = {"x": 9, "y": 70, "z": 9}
        else:
            e.spawn_position = {"x": 0, "y": 500, "z": 0}
    @on("world.spawn_change", phase="after")
    def spawn_after(self, e):
        self.host_call("kv.set", key="last_spawn", value=e.spawn_position)

if __name__ == "__main__":
    Demo().run()
"#).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
name = "Demo"
version = "1.0.0"
api = "^0.1"
[runtime]
kind = "subprocess"
entry = "main.py"
"#).unwrap();
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.load_all();
        mgr.set_snapshot(
            json!([{"id": 1, "name": "Steve"}]),
            json!({"time_of_day": 1000, "weather": "clear"}));
        for name in ["server.broadcast", "server.command",
                     "world.time_skip", "world.thunder_change",
                     "entity.regain_health", "player.velocity",
                     "entity.potion_effect", "player.food_change",
                     "player.exp_change", "entity.teleport",
                     "world.save", "world.spawn_change", "server.shutdown"] {
            assert!(event_def(name).unwrap().wired, "{}", name);
            assert_eq!(wired_phases(name), "before|after", "{}", name);
            assert!(!NEXT_WAVE_EVENTS.contains(&name), "{}", name);
        }
        let call = |mgr: &mut PluginManager, name: &str, args: Json| {
            mgr.handle_host_call("demo", name, &args).unwrap()
        };
        // Rewrite queues the rewritten value; cancel queues none.
        assert_eq!(call(&mut mgr, "broadcast",
            json!({"message": "hi"}))["queued"], true);
        assert_eq!(call(&mut mgr, "broadcast",
            json!({"message": "block this"}))["cancelled"], true);
        assert_eq!(call(&mut mgr, "command.dispatch",
            json!({"command": "stop"}))["cancelled"], true);
        assert_eq!(call(&mut mgr, "command.dispatch",
            json!({"command": "say x"}))["queued"], true);
        // skip_amount rewrite retargets from snapshot time.
        call(&mut mgr, "world.set_time", json!({"time_of_day": 7000}));
        // Thunder edge vs snapshot clear; handler downgrades.
        call(&mut mgr, "world.set_weather",
             json!({"weather": "thunder"}));
        call(&mut mgr, "entity.heal",
             json!({"id": 7, "amount": 2}));
        call(&mut mgr, "player.set_velocity", json!({
            "player": "Steve",
            "velocity": {"x": 0, "y": 0, "z": 0}}));
        assert_eq!(call(&mut mgr, "player.add_effect", json!({
            "player": "Steve", "effect": "poison"}))["cancelled"],
            true);
        call(&mut mgr, "player.add_effect", json!({
            "player": "Steve", "effect": "speed"}));
        call(&mut mgr, "player.set_food", json!({
            "player": "Steve", "food": 18, "saturation": 4}));
        call(&mut mgr, "player.add_xp", json!({
            "player": "Steve", "amount": 3}));
        call(&mut mgr, "entity.teleport", json!({
            "id": 7, "position": {"x": 0, "y": 64, "z": 0}}));
        // world.save cancelled by handler: nothing queued.
        assert_eq!(call(&mut mgr, "server.save",
            json!({}))["cancelled"], true);
        assert_eq!(call(&mut mgr, "world.set_spawn", json!({
            "position": {"x": -1, "y": 64, "z": 0}}))["cancelled"], true);
        assert_eq!(call(&mut mgr, "world.set_spawn", json!({
            "position": {"x": 5, "y": 64, "z": 1}}))["queued"], true);
        assert_eq!(call(&mut mgr, "world.set_spawn", json!({
            "position": {"x": 6, "y": 65, "z": 2}}))["queued"], true);
        let actions = mgr.drain_actions();
        let by = |kind: &str| actions.iter()
            .find(|a| a["action"] == kind)
            .unwrap_or_else(|| panic!("no {} in {:?}", kind, actions))
            .clone();
        assert_eq!(actions.len(), 12, "{:?}", actions);
        assert_eq!(by("broadcast")["message"], "hello");
        assert_eq!(by("command.dispatch")["command"], "say x");
        assert_eq!(by("world.set_time")["time_of_day"], 1100);
        assert_eq!(by("world.set_weather")["weather"], "rain");
        assert_eq!(by("entity.heal")["amount"], 5.0);
        assert_eq!(by("player.set_velocity")["velocity"]["y"], 2.0);
        assert_eq!(by("player.add_effect")["effect"], "speed");
        assert_eq!(by("player.set_food")["food"], 10.0);
        assert_eq!(by("player.add_xp")["amount"], 7);
        assert_eq!(by("entity.teleport")["position"]["x"], 9.0);
        let spawn: Vec<_> = actions.iter().filter(|a| a["action"] == "world.set_spawn").collect();
        assert_eq!(spawn.len(), 2);
        assert_eq!(spawn[0]["position"], json!({"x": 9.0, "y": 70.0, "z": 9.0}));
        assert_eq!(spawn[1]["position"], json!({"x": 6.0, "y": 65.0, "z": 2.0}));
        // After phase observed the queued broadcast (kv poll).
        for _ in 0..50 {
            mgr.poll();
            let v = mgr.handle_host_call("demo", "kv.get",
                &json!({"key": "last_bc"})).unwrap();
            if v["value"] == "hello" {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let v = mgr.handle_host_call("demo", "kv.get",
            &json!({"key": "last_bc"})).unwrap();
        assert_eq!(v["value"], "hello");
        mgr.disable("demo").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_queued_writes_validate_before_queueing() {
        // Host-call hardening: player.give & friends used to
        // queue raw args (server.rs then truncated casts /
        // defaulted missing fields / dropped silently while
        // the plugin saw queued:true). Bad shapes now refuse
        // with invalid_argument and queue nothing; SDK-shaped
        // calls still queue. No event fires here, so the
        // honest wired count stays 101/223.
        assert_eq!(event_counts(), (223, 103, 5, 115));
        let dir = temp_dir("legacy-write-validation");
        let mut mgr = PluginManager::new(dir.clone(), true);
        let bad: &[(&str, Json)] = &[
            ("player.give", json!({"item": "minecraft:apple"})),
            ("player.give", json!({"player": "Steve",
                "item": "", "count": 1})),
            ("player.give", json!({"player": "Steve",
                "item": "minecraft:apple", "count": 0})),
            ("player.give", json!({"player": "Steve",
                "item": "minecraft:apple",
                "count": 4_294_967_297_i64})),
            ("player.give", json!({"player": "Steve",
                "item": "minecraft:apple", "count": 1.5})),
            ("player.send_message", json!({"player": "Steve"})),
            ("player.send_message", json!({"player": "Steve",
                "message": "x".repeat(2001)})),
            ("player.send_title", json!({"player": "Steve",
                "title": "", "subtitle": ""})),
            ("player.kick", json!({"player": "Steve",
                "reason": 42})),
            ("player.teleport", json!({"player": "Steve"})),
            ("player.teleport", json!({"player": "Steve",
                "position": {"x": 0, "y": 100_000, "z": 0}})),
            ("player.teleport", json!({"player": "",
                "position": {"x": 0, "y": 64, "z": 0}})),
            ("player.set_gamemode", json!({"player": "Steve"})),
            ("player.set_gamemode", json!({"player": "Steve",
                "gamemode": 4})),
            ("player.set_gamemode", json!({"player": "Steve",
                "gamemode": "creative"})),
            ("world.set_block", json!({
                "position": {"x": 0, "y": 64, "z": 0}})),
            ("world.set_block", json!({"block": "minecraft:tnt",
                "position": {"x": 0, "y": 320, "z": 0}})),
            ("world.set_block", json!({"block": "minecraft:tnt",
                "position": {"x": 0, "y": 64, "z": 0},
                "dimension": 3})),
            ("broadcast", json!({"message": ""})),
            ("broadcast", json!({
                "message": "x".repeat(2001)})),
            ("command.dispatch", json!({"command": ""})),
            ("command.dispatch", json!({
                "command": "x".repeat(513)})),
        ];
        for (call, args) in bad {
            let err = mgr.handle_host_call("demo", call, args)
                .unwrap_err();
            assert!(err.starts_with("invalid_argument:"),
                "{} {:?} -> {}", call, args, err);
        }
        assert!(mgr.drain_actions().is_empty(),
            "refused calls must queue nothing");
        // SDK-shaped calls still queue, incl. player as
        // runtime id / record and omitted optional fields.
        for (call, args) in [
            ("player.give", json!({"player": "Steve",
                "item": "minecraft:apple", "count": 64})),
            ("player.send_message", json!({"player": 7,
                "message": "hi"})),
            ("player.send_title", json!({
                "player": {"name": "Steve"}, "title": "Hi"})),
            ("player.kick", json!({"player": "Steve"})),
            ("player.teleport", json!({"player": "Steve",
                "position": {"x": 1.5, "y": 64, "z": -2}})),
            ("player.set_gamemode", json!({"player": "Steve",
                "gamemode": 1})),
            ("world.set_block", json!({
                "block": "minecraft:air",
                "position": {"x": 0, "y": -64, "z": 0},
                "dimension": 2})),
            ("broadcast", json!({"message": "hi"})),
            ("command.dispatch", json!({"command": "say hi"})),
        ] {
            let out = mgr.handle_host_call("demo", call, &args)
                .unwrap_or_else(|e| panic!("{}: {}", call, e));
            assert_eq!(out["queued"], true, "{}", call);
        }
        assert_eq!(mgr.drain_actions().len(), 9);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn validated_writes_bound_and_refuse_wrong_types() {
        // Validated-write hardening: the 072 queued
        // writes used to queue present-but-wrong-type /
        // unbounded fields that server.rs dropped,
        // truncated or landed at defaults (teleport to
        // 0,0,0, string duration -> 600). Bad shapes now
        // refuse and queue nothing; documented defaults
        // and clear-slot/clear-name idioms still queue.
        // No event wiring changes: honest count stays,
        // the 5 X events remain unwired.
        assert_eq!(event_counts(), (223, 103, 5, 115));
        for name in NEXT_WAVE_EVENTS {
            assert!(!event_def(name).unwrap().wired, "{}", name);
            assert!(!cancellable_today(name), "{}", name);
        }
        let dir = temp_dir("validated-host-validation");
        let mut mgr = PluginManager::new(dir.clone(), true);
        let call = |mgr: &mut PluginManager, name: &str,
                    args: Json| {
            mgr.handle_host_call("demo", name, &args)
        };
        // SDK-shaped calls and preserved idioms queue.
        for (name, args) in [
            ("player.send_actionbar",
             json!({"player": "Steve", "message": "hi"})),
            ("player.add_effect",
             json!({"player": "Steve", "effect": "speed",
                    "duration": 200, "amplifier": 1})),
            ("inventory.set_item",
             json!({"player": "Steve", "slot": 0,
                    "item": "minecraft:diamond", "count": 64})),
            // Clear-slot idiom: empty item + count 0.
            ("inventory.set_item",
             json!({"player": "Steve", "slot": 1,
                    "item": "", "count": 0})),
            ("inventory.remove_item",
             json!({"player": "Steve",
                    "item": "minecraft:dirt", "count": 2304})),
            ("entity.teleport",
             json!({"id": 7,
                    "position": {"x": 0, "y": 64, "z": 0}})),
            // Clear-name idiom.
            ("entity.set_name", json!({"id": 7, "name": ""})),
            // Absent position keeps the gate default;
            // count still clamps to 64 there.
            ("world.drop_item",
             json!({"item": "minecraft:stick", "count": 999})),
            ("world.strike_lightning",
             json!({"position": {"x": 1, "y": 64, "z": 2},
                    "dimension": 0})),
            ("world.play_sound",
             json!({"sound": "random.levelup",
                    "volume": 1.0, "pitch": 1.0})),
            ("world.spawn_particle",
             json!({"particle": "minecraft:basic_flame",
                    "count": 10})),
            ("server.set_motd", json!({"motd": "hello\nworld"})),
            ("scoreboard.team_create",
             json!({"team": "red", "prefix": "[R] "})),
            ("scoreboard.team_add_member",
             json!({"team": "red", "member": "Steve"})),
            ("player.set_op",
             json!({"player": "Steve", "op": true})),
            ("player.close_form",
             json!({"player": "Steve", "form_id": 3})),
        ] {
            let out = call(&mut mgr, name, args)
                .unwrap_or_else(|e| panic!("{}: {}", name, e));
            assert_eq!(out["queued"], true, "{}", name);
        }
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 16, "{:?}", actions);
        let drop = actions.iter()
            .find(|a| a["action"] == "world.drop_item")
            .unwrap();
        assert_eq!(drop["count"], 64);
        // Wrong-type / unbounded / unresolvable shapes
        // refuse and queue nothing.
        for (name, args) in [
            ("player.send_actionbar",
             json!({"player": null, "message": "hi"})),
            ("player.send_actionbar",
             json!({"player": "Steve",
                    "message": "x".repeat(2001)})),
            ("player.add_effect",
             json!({"player": "Steve", "effect": "speed",
                    "duration": "200"})),
            ("player.add_effect",
             json!({"player": "Steve", "effect": "speed",
                    "amplifier": 256})),
            ("inventory.set_item",
             json!({"player": "Steve", "slot": 0,
                    "item": "minecraft:diamond", "count": 65})),
            ("inventory.set_item",
             json!({"player": "Steve", "slot": 0,
                    "item": 3, "count": 1})),
            ("inventory.remove_item",
             json!({"player": "Steve",
                    "item": "minecraft:dirt", "count": 0})),
            // No position used to queue a teleport to
            // 0,0,0; a string id queued a dead action.
            ("entity.teleport", json!({"id": 7})),
            ("entity.teleport",
             json!({"id": "7",
                    "position": {"x": 0, "y": 64, "z": 0}})),
            ("entity.set_name",
             json!({"id": 7, "name": "x".repeat(257)})),
            ("world.drop_item",
             json!({"item": "minecraft:stick", "count": 0})),
            ("world.drop_item",
             json!({"item": "minecraft:stick",
                    "dimension": 3})),
            ("world.strike_lightning",
             json!({"position": {"x": "1", "y": 64, "z": 2}})),
            ("world.play_sound",
             json!({"sound": "random.levelup",
                    "volume": -1.0})),
            ("world.play_sound",
             json!({"sound": "random.levelup",
                    "pitch": "high"})),
            ("world.spawn_particle",
             json!({"particle": "minecraft:basic_flame",
                    "count": 0})),
            ("server.set_motd",
             json!({"motd": "x".repeat(513)})),
            ("server.shutdown",
             json!({"reason": "x".repeat(513)})),
            ("scoreboard.team_create",
             json!({"team": "x".repeat(65)})),
            ("scoreboard.team_add_member",
             json!({"team": "red"})),
            ("player.set_op",
             json!({"player": "Steve", "op": "yes"})),
            ("player.close_form",
             json!({"player": "Steve", "form_id": -1})),
            // Junk fields ride the queued action: the
            // whole args object is capped.
            ("server.save",
             json!({"junk": "x".repeat(70_000)})),
        ] {
            assert!(call(&mut mgr, name, args).is_err(),
                "{} should be invalid", name);
        }
        assert!(mgr.drain_actions().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stateful_host_calls_bound_and_refuse_wrong_types() {
        // Stateful host-call hardening: log / kv /
        // permissions / scheduler / services /
        // events.fire_custom used to accept unbounded
        // text/JSON and silently default wrong-typed
        // fields while mutating persisted state or
        // spawning threads. Bad shapes now refuse and
        // mutate nothing; SDK-shaped calls still work.
        // No event wiring changes: honest count stays.
        assert_eq!(event_counts(), (223, 103, 5, 115));
        let dir = temp_dir("stateful-host-validation");
        std::fs::create_dir_all(dir.join("data")).unwrap();
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.plugins.push(Plugin {
            manifest: Manifest {
                id: "demo".into(),
                name: "Demo".into(),
                version: "0.1.0".into(),
                api: PLUGIN_API_VERSION.into(),
                authors: Vec::new(),
                description: String::new(),
                load: "postworld".into(),
                runtime_kind: "subprocess".into(),
                entry: "main.py".into(),
                command: None,
                deadline_ms: 250,
                dependencies: Vec::new(),
                provides: Vec::new(),
                commands: Vec::new(),
                permissions: Vec::new(),
                capabilities: None,
            },
            dir: dir.clone(),
            state: PluginState::Enabled,
            runtime: Runtime::None,
            strikes: 0,
            config: json!({}),
            kv: Default::default(),
            last_error: String::new(),
            stats: HandlerStats::default(),
            fingerprint: String::new(),
            rollback_dir: None,
        });
        let bad: &[(&str, Json)] = &[
            ("log", json!({"level": "shout", "message": "x"})),
            ("log", json!({"level": "info\n[host] forged",
                "message": "x"})),
            ("log", json!({"message": "a\nb"})),
            ("log", json!({"message": "x".repeat(4001)})),
            ("log", json!({"message": 42})),
            ("kv.set", json!({"key": "k"})), // missing value
            ("kv.set", json!({"key": "", "value": 1})),
            ("kv.set", json!({"key": "k".repeat(257),
                "value": 1})),
            ("kv.set", json!({"key": "big",
                "value": "x".repeat(65_537)})),
            ("kv.get", json!({})),
            ("kv.delete", json!({"key": 7})),
            ("permissions.grant",
             json!({"player": "Steve", "node": "bad node!"})),
            ("permissions.grant",
             json!({"player": "", "node": "demo.admin"})),
            ("permissions.revoke",
             json!({"player": "Steve",
                    "node": "n".repeat(129)})),
            ("scheduler.run_later",
             json!({"name": "t", "delay_ticks": "5"})),
            ("scheduler.run_later",
             json!({"name": "t", "delay_ticks": -1})),
            ("scheduler.run_timer",
             json!({"name": "t", "delay_ticks": 1})),
            ("scheduler.run_timer",
             json!({"name": "t", "period_ticks": 0})),
            ("scheduler.run_async_timer",
             json!({"name": "t", "period_ms": "100"})),
            ("scheduler.run_later",
             json!({"name": "n".repeat(129)})),
            ("services.register",
             json!({"name": "svc", "priority": i64::MAX})),
            ("services.register",
             json!({"name": "svc", "priority": "high"})),
            ("services.register",
             json!({"name": "svc", "version": 3})),
            ("services.call",
             json!({"name": "svc", "method": ""})),
            ("services.call",
             json!({"name": "svc", "method": "m",
                    "payload": "x".repeat(65_537)})),
            ("events.fire_custom",
             json!({"event": "demo.big",
                    "data": "x".repeat(65_537)})),
            ("events.fire_custom",
             json!({"event": "e".repeat(129), "data": {}})),
        ];
        for (call, args) in bad {
            let err = mgr.handle_host_call("demo", call, args)
                .unwrap_err();
            assert!(err.starts_with("invalid_argument:"),
                "{} {:?} -> {}", call, args, err);
        }
        // Nothing mutated: no kv keys, grants, tasks,
        // services, or queued actions from refused calls.
        let kv = mgr.handle_host_call("demo", "kv.list",
            &json!({})).unwrap();
        assert_eq!(kv["keys"].as_array().unwrap().len(), 0);
        assert!(mgr.grants.is_empty());
        assert!(mgr.tasks.is_empty());
        assert!(mgr.services.is_empty());
        assert!(mgr.drain_actions().is_empty());
        // SDK-shaped calls still work, incl. explicit
        // kv null, wildcard node, timer period, and a
        // huge (saturating, uncapped) delay.
        let ok = |mgr: &mut PluginManager, name: &str,
                  args: Json| {
            mgr.handle_host_call("demo", name, &args)
                .unwrap_or_else(|e| panic!("{}: {}", name, e))
        };
        ok(&mut mgr, "log",
           json!({"level": "warn", "message": "careful"}));
        ok(&mut mgr, "kv.set",
           json!({"key": "k", "value": {"a": 1}}));
        ok(&mut mgr, "kv.set",
           json!({"key": "nul", "value": null}));
        assert_eq!(ok(&mut mgr, "kv.get", json!({"key": "k"}))
            ["value"]["a"], 1);
        ok(&mut mgr, "permissions.grant",
           json!({"player": "Steve", "node": "demo.*"}));
        assert!(mgr.has_permission("steve", "demo.admin",
            false) || mgr.grants["steve"].contains("demo.*"));
        let task = ok(&mut mgr, "scheduler.run_timer",
            json!({"name": "t", "delay_ticks": u64::MAX,
                   "period_ticks": 20}));
        assert!(task["task_id"].as_u64().unwrap() >= 1);
        let svc = ok(&mut mgr, "services.register",
            json!({"name": "svc", "version": "1",
                   "priority": 10}));
        assert_eq!(svc["ok"], true);
        ok(&mut mgr, "events.fire_custom",
           json!({"event": "demo.ping", "data": {"n": 1}}));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ui_state_host_calls_bounded() {
        let dir = temp_dir("uistate");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.set_snapshot(json!([{"id": 1, "name": "Steve"}]),
                         json!({}));
        let call = |mgr: &mut PluginManager, name: &str,
                    args: Json| {
            mgr.handle_host_call("demo", name, &args)
        };
        // Wrong-type form fields refuse, queue nothing.
        for args in [
            json!({"player": "Steve", "title": 5}),
            json!({"player": "Steve", "buttons": "Bread"}),
            json!({"player": "Steve", "form_id": "7"}),
            json!({"player": "Steve",
                   "buttons": ["x".repeat(513)]}),
            json!({"player": "Steve", "type": "custom",
                   "elements": [{"type": "dropdown",
                                 "text": "Pick",
                                 "options": "a"}]}),
            json!({"player": "Steve", "type": "custom",
                   "elements": [{"type": "slider",
                                 "text": "N", "min": "0"}]}),
        ] {
            assert!(call(&mut mgr, "player.send_form", args)
                .is_err());
        }
        assert!(!mgr.has_pending_forms());
        assert!(mgr.drain_actions().is_empty());
        // Pending cap: 64 open, the 65th refuses and the
        // allocator/pending map stay put; another plugin
        // is unaffected.
        for _ in 0..MAX_PENDING_FORMS_PER_PLUGIN {
            call(&mut mgr, "player.send_form", json!({
                "player": "Steve", "title": "Shop",
                "buttons": ["Bread"]})).unwrap();
        }
        let err = call(&mut mgr, "player.send_form", json!({
            "player": "Steve", "title": "Shop",
            "buttons": ["Bread"]})).unwrap_err();
        assert!(err.contains("pending forms"), "{}", err);
        assert_eq!(mgr.pending_forms.len(),
                   MAX_PENDING_FORMS_PER_PLUGIN);
        mgr.handle_host_call("other", "player.send_form",
            &json!({"player": "Steve", "title": "Shop",
                    "buttons": ["Bread"]})).unwrap();
        mgr.drain_actions();
        // Scoreboard: i32 score, entry/display bounds,
        // remove_score entry, clear_display slot-only.
        call(&mut mgr, "scoreboard.set_objective", json!({
            "objective": "coins", "display_name": "Coins"}))
            .unwrap();
        assert!(call(&mut mgr, "scoreboard.set_score", json!({
            "objective": "coins", "entry": "Steve",
            "score": 3_000_000_000_i64})).is_err());
        assert!(call(&mut mgr, "scoreboard.set_score", json!({
            "objective": "coins",
            "entry": "x".repeat(129), "score": 1})).is_err());
        call(&mut mgr, "scoreboard.set_score", json!({
            "objective": "coins", "entry": "Steve",
            "score": i32::MAX})).unwrap();
        assert_eq!(call(&mut mgr, "scoreboard.get", json!({}))
            .unwrap()["objectives"]["coins"]["scores"]
            ["Steve"], i32::MAX);
        assert!(call(&mut mgr, "scoreboard.remove_score",
            json!({"objective": "coins"})).is_err());
        call(&mut mgr, "scoreboard.remove_score", json!({
            "objective": "coins", "player": "Steve"}))
            .unwrap();
        assert!(call(&mut mgr, "scoreboard.set_objective",
            json!({"objective": "gems",
                   "display_name": "x".repeat(257)})).is_err());
        assert!(call(&mut mgr, "scoreboard.set_objective",
            json!({"objective": "gems", "slot": 3})).is_err());
        // clear_display needs no objective; bad slot refuses.
        call(&mut mgr, "scoreboard.clear_display",
             json!({"slot": "list"})).unwrap();
        call(&mut mgr, "scoreboard.clear_display", json!({}))
            .unwrap();
        assert!(call(&mut mgr, "scoreboard.clear_display",
            json!({"slot": "banana"})).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vitals_entity_writes_bound_and_refuse_wrong_types() {
        // 2026-12-16 vitals/entity hardening wave, this
        // file only: refused calls queue/fire nothing,
        // wired stays 101/223.
        assert_eq!(event_counts(), (223, 103, 5, 115));
        let dir = temp_dir("vitals");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.set_snapshot(
            json!([{"id": 1, "name": "Steve"}]), json!({}));
        let call = |mgr: &mut PluginManager, name: &str,
                    args: Json| {
            mgr.handle_host_call("demo", name, &args)
        };
        // Presence-only refs / wrong types refuse.
        for (name, args) in [
            ("player.set_health",
             json!({"player": null, "health": 10})),
            ("player.set_health",
             json!({"player": "Steve", "health": "10"})),
            ("player.set_food", json!({"player": "Steve",
                "food": 10, "saturation": "4"})),
            // Float XP used to pass the f64 gate and
            // read as level 0 in the i64 applier.
            ("player.set_xp",
             json!({"player": "Steve", "level": 1.5})),
            ("player.add_xp",
             json!({"player": "Steve", "amount": 2.5})),
            ("player.set_xp",
             json!({"player": "Steve", "total": -1})),
            ("entity.remove", json!({"id": "x"})),
            ("entity.damage",
             json!({"id": 7, "amount": 2, "cause": 5})),
            ("entity.spawn", json!({"type": "zombie",
                "dimension": "1"})),
            ("entity.spawn", json!({"type": "zombie",
                "dimension": 3})),
            ("entity.spawn", json!({"type": "zombie",
                "position": {"x": 0, "y": 64}})),
            ("entity.spawn", json!({"type": "zombie",
                "position": {"x": "0", "y": 64, "z": 0}})),
            ("entity.spawn",
             json!({"type": "zombie", "baby": "yes"})),
            ("entity.spawn",
             json!({"type": "x".repeat(129)})),
            ("entity.remove", json!({"id": 7,
                "reason": "x".repeat(513)})),
            ("player.set_health", json!({"player": "Steve",
                "health": 10, "junk": "x".repeat(70_000)})),
        ] {
            assert!(call(&mut mgr, name, args).is_err(),
                    "{}", name);
        }
        assert!(mgr.drain_actions().is_empty());
        // Idioms still queue: absent spawn position
        // (world spawn), top-level axes, set_xp total
        // form, negative add_xp (XP removal).
        for (name, args) in [
            ("entity.spawn", json!({"type": "zombie"})),
            ("entity.spawn", json!({"kind": "zombie",
                "x": 1, "y": 64, "z": 2, "baby": true})),
            ("entity.spawn", json!({"type": "zombie",
                "position": {"x": 0, "y": 64, "z": 0},
                "dimension": 1, "size": 3})),
            ("player.set_xp",
             json!({"player": "Steve", "total": 50_000})),
            ("player.add_xp",
             json!({"player": "Steve", "amount": -5})),
            ("player.add_xp",
             json!({"player": "Steve", "level": -1})),
            ("player.set_health",
             json!({"player": "Steve", "health": 10})),
            ("entity.damage",
             json!({"id": 7, "amount": 2, "cause": "fall"})),
        ] {
            assert_eq!(call(&mut mgr, name, args).unwrap()
                ["queued"], true, "{}", name);
        }
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 8, "{:?}", actions);
        assert_eq!(actions[3]["total"], 50_000);
        assert_eq!(actions[4]["amount"], -5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn animation_sound_writes_bound_and_refuse_wrong_types() {
        // 2026-12-16 animation/sound hardening wave, this
        // file only: refused calls queue/fire nothing,
        // wired stays 101/223.
        assert_eq!(event_counts(), (223, 103, 5, 115));
        let dir = temp_dir("animsound");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.set_snapshot(
            json!([{"id": 1, "name": "Steve"}]), json!({}));
        let call = |mgr: &mut PluginManager, name: &str,
                    args: Json| {
            mgr.handle_host_call("demo", name, &args)
        };
        // Presence-only refs / wrong types refuse; an
        // entity record queued a no-op (applier reads a
        // bare i64), dimension cast unbounded there.
        for (name, args) in [
            ("player.play_animation",
             json!({"player": null, "animation": "swing"})),
            ("player.play_animation",
             json!({"player": "", "animation": "swing"})),
            ("player.stop_sound",
             json!({"player": "Steve", "sound": 5})),
            ("player.stop_sound",
             json!({"player": "Steve",
                    "sound": "x".repeat(129)})),
            ("entity.play_animation",
             json!({"id": "7", "animation": "crit"})),
            ("entity.play_animation",
             json!({"id": {"id": 7}, "animation": "crit"})),
            ("entity.play_animation",
             json!({"id": 7, "animation": "crit",
                    "dimension": "1"})),
            ("entity.play_animation",
             json!({"id": 7, "animation": "crit",
                    "dimension": 3})),
            ("entity.play_animation",
             json!({"id": 7, "animation": 5})),
            ("world.stop_sound", json!({"sound": ""})),
            ("world.stop_sound",
             json!({"sound": "random.eat",
                    "junk": "x".repeat(70_000)})),
        ] {
            assert!(call(&mut mgr, name, args).is_err(),
                    "{}", name);
        }
        assert!(mgr.drain_actions().is_empty());
        // Idioms still queue: name/runtime-id/record
        // player refs, bare entity id (+ dimension),
        // namespaced addon animation, world stop_sound.
        for (name, args) in [
            ("player.play_animation",
             json!({"player": "Steve",
                    "animation": "swing"})),
            ("player.play_animation",
             json!({"player": 1, "animation": "crit"})),
            ("player.stop_sound",
             json!({"player": {"name": "Steve"},
                    "sound": "random.eat"})),
            ("entity.play_animation",
             json!({"id": 7, "dimension": 1,
                    "animation":
                        "animation.warden.sonic_boom"})),
            ("world.stop_sound",
             json!({"sound": "random.eat"})),
        ] {
            assert_eq!(call(&mut mgr, name, args).unwrap()
                ["queued"], true, "{}", name);
        }
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 5, "{:?}", actions);
        assert_eq!(actions[3]["dimension"], 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gated_writes_bound_and_refuse_wrong_types() {
        // 2026-12-16 gated-write hardening wave, this
        // file only: refused calls queue/fire nothing,
        // wired stays 101/223.
        assert_eq!(event_counts(), (223, 103, 5, 115));
        let dir = temp_dir("gatedwrites");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.set_snapshot(
            json!([{"id": 1, "name": "Steve"}]),
            json!({"time_of_day": 1000, "weather": "clear"}));
        let call = |mgr: &mut PluginManager, name: &str,
                    args: Json| {
            mgr.handle_host_call("demo", name, &args)
        };
        // Junk/unbounded fields used to ride the queued
        // action and event payloads; a junk or offline
        // command player fell through to console in the
        // applier; non-zero dimension applied globally.
        for (name, args) in [
            ("broadcast", json!({"message": 5})),
            ("broadcast", json!({"message": "hi",
                "recipients": "Steve"})),
            ("broadcast", json!({"message": "hi",
                "recipients": [null]})),
            ("broadcast", json!({"message": "hi",
                "recipients": [{"name": ""}]})),
            ("broadcast", json!({"message": "hi",
                "junk": "x".repeat(70_000)})),
            ("command.dispatch", json!({"command": 5})),
            ("command.dispatch", json!({
                "command": "say hi", "player": null})),
            ("command.dispatch", json!({
                "command": "say hi", "player": {}})),
            // Valid form, not online (snapshot non-empty):
            // refuse instead of console fallback.
            ("command.dispatch", json!({
                "command": "say hi", "player": "Alex"})),
            ("command.dispatch", json!({
                "command": "say hi", "player": 99})),
            ("world.set_time", json!({"time_of_day": 1.5})),
            ("world.set_time", json!({
                "time_of_day": 6000, "time": "noon"})),
            ("world.set_time", json!({
                "time_of_day": 6000, "dimension": 1})),
            ("world.set_time", json!({
                "time_of_day": 6000, "reason": 5})),
            ("world.set_weather", json!({"weather": 5})),
            ("world.set_weather", json!({
                "weather": "x".repeat(33)})),
            ("world.set_weather", json!({
                "weather": "rain", "dimension": "1"})),
            ("world.set_weather", json!({
                "weather": "rain",
                "junk": "x".repeat(70_000)})),
        ] {
            assert!(call(&mut mgr, name, args).is_err(),
                    "{}", name);
        }
        assert!(mgr.drain_actions().is_empty());
        // Idioms still queue: absent recipients/player
        // (global broadcast / console dispatch), online
        // player by name/id/record, time alias, weather
        // alias, dimension 0.
        for (name, args) in [
            ("broadcast", json!({"message": "hi"})),
            ("broadcast", json!({"message": "hi",
                "recipients": ["Steve", 1]})),
            ("command.dispatch",
             json!({"command": "say hi"})),
            ("command.dispatch", json!({
                "command": "say hi", "player": "Steve"})),
            ("command.dispatch", json!({
                "command": "say hi", "player": 1})),
            ("world.set_time", json!({"time": 6000})),
            ("world.set_time", json!({
                "time_of_day": 7000, "dimension": 0})),
            ("world.set_weather",
             json!({"weather": "sunny"})),
        ] {
            assert_eq!(call(&mut mgr, name, args).unwrap()
                ["queued"], true, "{}", name);
        }
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 8, "{:?}", actions);
        assert_eq!(actions[5]["time_of_day"], 6000);
        assert_eq!(actions[7]["weather"], "clear");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn has_permission_never_trusts_caller_op() {
        // 2026-12-16 permission-check hardening wave, this
        // file only: a caller-supplied op flag (SDKs pass
        // it from the mutable event record) used to answer
        // true for every node. Refused calls queue/fire
        // nothing, wired stays 101/223.
        assert_eq!(event_counts(), (223, 103, 5, 115));
        let dir = temp_dir("hasperm");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.set_snapshot(
            json!([
                {"id": 1, "name": "Steve", "op": false},
                {"id": 2, "name": "Alex", "op": true},
            ]),
            json!({}));
        let call = |mgr: &mut PluginManager, args: Json| {
            mgr.handle_host_call(
                "demo", "player.has_permission", &args)
        };
        let result = |mgr: &mut PluginManager, args: Json| {
            call(mgr, args).unwrap()["result"].as_bool()
                .unwrap()
        };
        // Spoofed op: ignored, non-op Steve is denied an
        // ungranted node; real op Alex passes even when
        // the caller claims op=false.
        assert!(!result(&mut mgr, json!({
            "player": "Steve", "node": "demo.admin",
            "op": true})));
        assert!(result(&mut mgr, json!({
            "player": "Alex", "node": "demo.admin",
            "op": false})));
        // Grant still answers by name, online or offline.
        mgr.handle_host_call("demo", "permissions.grant",
            &json!({"player": "Steve",
                    "node": "demo.kit"})).unwrap();
        assert!(result(&mut mgr, json!({
            "player": "steve", "node": "demo.kit"})));
        assert!(!result(&mut mgr, json!({
            "player": "Offline", "node": "demo.kit",
            "op": true})));
        // Id and agreeing record refs resolve strictly;
        // a forged record op / mismatched name+id pair
        // never lends Alex's op to Steve.
        assert!(result(&mut mgr, json!({
            "player": 2, "node": "demo.admin"})));
        assert!(!result(&mut mgr, json!({
            "player": {"id": 1, "name": "Steve",
                       "op": true},
            "node": "demo.admin"})));
        assert!(call(&mut mgr, json!({
            "player": {"id": 2, "name": "Steve"},
            "node": "demo.admin"})).is_err());
        assert!(call(&mut mgr, json!({
            "player": 99, "node": "demo.admin"})).is_err());
        // Wrong-type / unbounded / missing fields refuse
        // instead of defaulting to empty player/node.
        for args in [
            json!({"node": "demo.kit"}),
            json!({"player": null, "node": "demo.kit"}),
            json!({"player": true, "node": "demo.kit"}),
            json!({"player": "", "node": "demo.kit"}),
            json!({"player": "x".repeat(65),
                   "node": "demo.kit"}),
            json!({"player": {"id": "2"},
                   "node": "demo.admin"}),
            json!({"player": {"name": 5},
                   "node": "demo.admin"}),
            json!({"player": {}}),
            json!({"player": "Steve"}),
            json!({"player": "Steve", "node": 5}),
            json!({"player": "Steve", "node": ""}),
            json!({"player": "Steve",
                   "node": "demo kit"}),
            json!({"player": "Steve",
                   "node": "x".repeat(129)}),
        ] {
            assert!(call(&mut mgr, args).is_err());
        }
        assert!(mgr.drain_actions().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn player_identity_never_trusts_caller_record() {
        // 2026-12-16 player-identity hardening wave, this
        // file only: name-OR-id resolution let a forged
        // record pass command.dispatch's online check and
        // fall through to console in server.rs, and forged
        // op/console fields rode queued actions. Refused
        // calls queue/fire nothing, wired stays 101/223.
        assert_eq!(event_counts(), (223, 103, 5, 115));
        let dir = temp_dir("player-identity");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.set_snapshot(
            json!([
                {"id": 1, "name": "Steve", "op": false},
                {"id": 2, "name": "Alex", "op": true},
            ]),
            json!({}));
        let call = |mgr: &mut PluginManager, name: &str,
                    args: Json| {
            mgr.handle_host_call("demo", name, &args)
        };
        // Reads: name+id must agree on one record;
        // wrong-type/empty fields never fall back.
        for player in [
            json!({"name": "Ghost", "id": 1}),
            json!({"name": "Steve", "id": 2}),
            json!({"name": "", "id": 1}),
            json!({"name": 5, "id": 1}),
            json!({"name": "Steve", "id": "1"}),
            json!({"op": true, "console": true}),
        ] {
            assert!(call(&mut mgr, "player.get",
                json!({"player": player})).is_err());
        }
        // Agreeing record resolves to the authoritative
        // row: forged op on it is ignored.
        let rec = call(&mut mgr, "player.get", json!({
            "player": {"name": "steve", "id": 1,
                       "op": true, "console": true}}))
            .unwrap();
        assert_eq!(rec["name"], "Steve");
        assert_eq!(rec["op"], false);
        // Dispatch: mismatched identity refuses instead
        // of becoming console; nothing queues.
        for player in [
            json!({"name": "Ghost", "id": 1}),
            json!({"name": "Steve", "id": 2}),
            json!({"name": "Ghost", "op": true}),
        ] {
            assert!(call(&mut mgr, "command.dispatch",
                json!({"player": player,
                       "command": "say hi"})).is_err(),
                "{}", player);
        }
        assert!(mgr.drain_actions().is_empty());
        // Empty name + valid id canonicalises to id-only
        // (the applier's name lookup no longer misses it
        // into console); forged trust fields strip.
        call(&mut mgr, "command.dispatch", json!({
            "player": {"name": "", "id": 1, "op": true},
            "command": "say hi"})).unwrap();
        call(&mut mgr, "command.dispatch", json!({
            "player": {"name": "Steve", "op": true,
                       "console": true, "uuid": "forged"},
            "command": "say hi"})).unwrap();
        // Omitted player is still console dispatch.
        call(&mut mgr, "command.dispatch",
            json!({"command": "say hi"})).unwrap();
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 3);
        assert_eq!(actions[0]["player"], json!({"id": 1}));
        assert_eq!(actions[1]["player"],
                   json!({"name": "Steve"}));
        assert!(actions[2].get("player").is_none());
        // Legacy writes canonicalise the same way: name
        // wins (applier order), empty name yields id.
        call(&mut mgr, "player.kick", json!({
            "player": {"name": "Steve", "id": 2,
                       "op": true},
            "reason": "x"})).unwrap();
        call(&mut mgr, "player.give", json!({
            "player": {"name": "", "id": 1,
                       "console": true},
            "item": "minecraft:stone"})).unwrap();
        // Broadcast recipients strip trust fields too.
        call(&mut mgr, "broadcast", json!({
            "message": "hi",
            "recipients": [
                {"name": "Steve", "op": true,
                 "console": true},
                {"name": "", "id": 2},
            ]})).unwrap();
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 3);
        assert_eq!(actions[0]["player"],
                   json!({"name": "Steve"}));
        assert_eq!(actions[1]["player"], json!({"id": 1}));
        assert_eq!(actions[2]["recipients"], json!([
            {"name": "Steve"}, {"id": 2}]));
        // Empty snapshot: an unprovable name+id pair is
        // still refused; a single id queues id-only.
        let dir2 = temp_dir("player-identity-empty");
        let mut mgr2 = PluginManager::new(dir2.clone(), true);
        assert!(call(&mut mgr2, "command.dispatch", json!({
            "player": {"name": "Ghost", "id": 1},
            "command": "say hi"})).is_err());
        assert!(mgr2.drain_actions().is_empty());
        call(&mut mgr2, "command.dispatch", json!({
            "player": {"name": "", "id": 1},
            "command": "say hi"})).unwrap();
        let actions = mgr2.drain_actions();
        assert_eq!(actions[0]["player"], json!({"id": 1}));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn read_queries_never_widen_or_default() {
        // 2026-12-16 read-query hardening wave, this file
        // only: present-but-wrong-type query fields used
        // to widen (entity.list/bossbar.get/events.list),
        // retarget to dimension 0 / the caller's own
        // stats, or echo unbounded. Refused reads mutate/
        // queue/fire nothing, wired stays 101/223.
        assert_eq!(event_counts(), (223, 103, 5, 115));
        let dir = temp_dir("read-query");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.set_snapshot(json!([
            {"id": 1, "name": "Steve", "dimension": 0},
            {"id": 2, "name": "Alex", "dimension": 1},
        ]), json!({}));
        mgr.set_world_snapshot(json!({
            "blocks": {
                "0:1,64,2": {"block": "minecraft:stone"},
                "1:1,64,2": {"block": "minecraft:netherrack"},
            },
            "biomes": {
                "0:6,-2": "minecraft:desert",
                "1:6,-2": "minecraft:nether_wastes",
            },
            "entities": [
                {"id": 7, "type": "minecraft:zombie",
                 "dimension": 0,
                 "effects": [{"effect": "speed"}]},
                {"id": 8, "type": "minecraft:skeleton",
                 "dimension": 1, "effects": []},
            ],
        }));
        let call = |mgr: &mut PluginManager, name: &str,
                    args: Json| {
            mgr.handle_host_call("demo", name, &args)
        };
        // Dimension is strict: a string dimension no
        // longer answers from dimension 0.
        assert_eq!(call(&mut mgr, "world.get_block", json!({
            "x": 1, "y": 64, "z": 2, "dimension": 1}))
            .unwrap()["block"], "minecraft:netherrack");
        for args in [
            json!({"x": 1, "y": 64, "z": 2,
                   "dimension": "1"}),
            json!({"x": 1, "y": 64, "z": 2,
                   "dimension": 3}),
            json!({"x": 1, "y": 64, "z": 2,
                   "dimension": 1.0}),
            // i64::MIN overflowed abs() before the check.
            json!({"x": i64::MIN, "y": 64, "z": 2}),
            json!({"x": 1, "y": 64, "z": i64::MIN}),
        ] {
            assert!(call(&mut mgr, "world.get_block", args)
                .is_err());
        }
        assert_eq!(call(&mut mgr, "world.get_biome", json!({
            "x": 100, "z": -20, "dimension": 1}))
            .unwrap()["biome"], "minecraft:nether_wastes");
        for args in [
            json!({"x": 100, "z": -20, "dimension": "1"}),
            json!({"x": 100, "z": -20, "dimension": 99}),
            json!({"x": 30_000_001, "z": -20}),
            json!({"x": i64::MIN, "z": -20}),
        ] {
            assert!(call(&mut mgr, "world.get_biome", args)
                .is_err());
        }
        // entity.list filters never silently drop.
        let all = call(&mut mgr, "entity.list", json!({}))
            .unwrap();
        assert_eq!(all.as_array().unwrap().len(), 4);
        let all = call(&mut mgr, "entity.list",
            json!({"type": ""})).unwrap();
        assert_eq!(all.as_array().unwrap().len(), 4);
        let dim1 = call(&mut mgr, "entity.list",
            json!({"dimension": 1})).unwrap();
        assert_eq!(dim1.as_array().unwrap().len(), 2);
        let zombies = call(&mut mgr, "entity.list",
            json!({"type": "minecraft:zombie"})).unwrap();
        assert_eq!(zombies.as_array().unwrap().len(), 1);
        for args in [
            json!({"dimension": "0"}),
            json!({"dimension": 3}),
            json!({"type": 5}),
            json!({"type": "x".repeat(129)}),
        ] {
            assert!(call(&mut mgr, "entity.list", args)
                .is_err());
        }
        // One strict entity ref for get/effects: refs
        // must agree, wrong types never fall back, and
        // forged record fields lend nothing.
        let rec = call(&mut mgr, "entity.get", json!({
            "entity": {"id": 7, "op": true}})).unwrap();
        assert_eq!(rec["type"], "minecraft:zombie");
        assert!(rec.get("op").is_none());
        assert_eq!(call(&mut mgr, "entity.get",
            json!({"id": 7, "entity": {"id": 7}}))
            .unwrap()["id"], 7);
        assert_eq!(call(&mut mgr, "entity.effects",
            json!({"entity": {"id": 7}}))
            .unwrap()["effects"][0]["effect"], "speed");
        for (name, args) in [
            ("entity.get", json!({"id": 7, "entity": 8})),
            ("entity.get", json!({"id": "7"})),
            ("entity.get", json!({"entity": {"id": "7"}})),
            ("entity.get", json!({"id": null})),
            ("entity.get", json!({})),
            ("entity.effects", json!({"id": "7"})),
            ("entity.effects", json!({"id": 7,
                                     "entity": 8})),
            ("entity.effects", json!({})),
        ] {
            assert!(call(&mut mgr, name, args.clone())
                    .is_err(), "{} {}", name, args);
        }
        // Introspection queries: wrong-type/unbounded
        // refuse instead of widening/echoing; the empty
        // no-filter idioms keep working.
        for (name, args) in [
            ("plugin.stats", json!({"plugin": 5})),
            ("plugin.stats",
             json!({"plugin": "x".repeat(129)})),
            ("bossbar.get", json!({"id": 5})),
            ("bossbar.get", json!({"id": "x".repeat(129)})),
            ("events.list", json!({"category": 5})),
            ("events.info", json!({"event": 5})),
            ("events.info", json!({})),
            ("events.info",
             json!({"event": "x".repeat(129)})),
        ] {
            assert!(call(&mut mgr, name, args.clone())
                    .is_err(), "{} {}", name, args);
        }
        assert!(call(&mut mgr, "plugin.stats",
            json!({"plugin": "ghost"})).unwrap_err()
            .starts_with("not_found:"));
        assert_eq!(call(&mut mgr, "bossbar.get",
            json!({"id": ""})).unwrap()["bars"], json!({}));
        assert!(!call(&mut mgr, "events.list",
            json!({"category": "player"})).unwrap()
            .as_array().unwrap().is_empty());
        assert_eq!(call(&mut mgr, "events.info",
            json!({"event": "demo.custom"}))
            .unwrap()["builtin"], false);
        assert!(mgr.drain_actions().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ui_canonicalisation_mirror_matches_applier() {
        // 2026-12-16 UI canonicalisation hardening wave,
        // this file only: queued UI actions carry the
        // resolved fields the server.rs applier reads,
        // so mirror/pending and applier cannot disagree
        // on defaults or identity. Refused calls mutate/
        // queue/fire nothing, wired stays 101/223.
        assert_eq!(event_counts(), (223, 103, 5, 115));
        let dir = temp_dir("ui-canonical");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.set_snapshot(json!([
            {"id": 1, "name": "Steve"},
            {"id": 2, "name": "Alex"},
        ]), json!({}));
        let call = |mgr: &mut PluginManager, name: &str,
                    args: Json| {
            mgr.handle_host_call("demo", name, &args)
        };
        // Refusals first: nothing queues, no pending
        // form, no mirror entry.
        for (name, args) in [
            ("player.send_form", json!({
                "player": {"name": "Steve", "id": 2},
                "title": "Shop"})),
            ("player.send_form", json!({
                "player": {"name": 5, "id": 1},
                "title": "Shop"})),
            ("player.send_form", json!({
                "player": {"name": "Steve", "id": "1"},
                "title": "Shop"})),
            ("player.send_form", json!({
                "player": "x".repeat(65), "title": "Shop"})),
            ("player.send_form", json!({
                "player": "  ", "title": "Shop"})),
            ("player.send_form", json!({
                "player": true, "title": "Shop"})),
            ("player.send_form", json!({
                "player": "Steve", "title": "Shop",
                "buttons": [{"text": "Cake",
                             "image": "cake.png"}]})),
            ("player.send_form", json!({
                "player": "Steve", "title": "Shop",
                "buttons": [{"text": "Cake", "image": {
                    "type": "banana", "data": "x"}}]})),
            ("player.send_form", json!({
                "player": "Steve", "title": "Shop",
                "buttons": [{"text": "Cake", "image": {
                    "type": "url",
                    "data": "x".repeat(1025)}}]})),
            ("scoreboard.set_score", json!({
                "objective": "coins", "entry": 5,
                "player": "Steve", "score": 1})),
            ("bossbar.show", json!({
                "id": "raid", "title": "Raid",
                "player": {"name": 5, "id": 1}})),
            ("bossbar.show", json!({
                "id": "raid", "title": "Raid",
                "player": {"name": "Steve", "id": 2}})),
            ("bossbar.show", json!({
                "id": "raid", "title": "Raid",
                "junk": "x".repeat(70_000)})),
        ] {
            assert!(call(&mut mgr, name, args).is_err(),
                    "{}", name);
        }
        assert!(!mgr.has_pending_forms());
        assert!(mgr.drain_actions().is_empty());
        assert_eq!(call(&mut mgr, "bossbar.get", json!({}))
            .unwrap()["bars"], json!({}));
        // Empty-name + id form: pending responder and
        // queued player are both the resolved name;
        // button image is canonical, junk keys dropped.
        let form = call(&mut mgr, "player.send_form", json!({
            "player": {"name": "", "id": 1, "op": true},
            "title": "Shop",
            "buttons": [{"text": "Cake", "junk": [1, 2],
                         "image": {"type": "url",
                                   "data": "https://x/y.png",
                                   "junk": true}}],
        })).unwrap();
        let form_id = form["form_id"].as_u64().unwrap();
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0]["player"], json!("Steve"));
        assert_eq!(actions[0]["form"]["buttons"], json!([
            {"text": "Cake",
             "image": {"type": "url",
                       "data": "https://x/y.png"}}]));
        assert!(mgr.handle_form_response(
            json!({"name": "Steve"}), form_id, json!(0)));
        // Scoreboard defaults resolve in the queued
        // action exactly as in the mirror.
        call(&mut mgr, "scoreboard.set_objective", json!({
            "objective": "coins", "slot": "",
            "display_name": "", "junk": true})).unwrap();
        call(&mut mgr, "scoreboard.set_score", json!({
            "objective": "coins", "entry": "",
            "player": "Steve", "score": 7})).unwrap();
        call(&mut mgr, "scoreboard.remove_score", json!({
            "objective": "coins",
            "player": {"name": "Alex"}})).unwrap();
        call(&mut mgr, "scoreboard.clear_display",
             json!({"objective": "coins"})).unwrap();
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 4);
        assert_eq!(actions[0]["slot"], "sidebar");
        assert_eq!(actions[0]["display_name"], "coins");
        assert!(actions[0].get("junk").is_none());
        assert_eq!(actions[1]["entry"], "Steve");
        assert!(actions[1].get("player").is_none());
        assert_eq!(actions[2]["entry"], "Alex");
        assert_eq!(actions[3]["slot"], "sidebar");
        assert!(actions[3].get("objective").is_none());
        assert_eq!(call(&mut mgr, "scoreboard.get", json!({}))
            .unwrap()["objectives"]["coins"]["scores"]
            ["Steve"], 7);
        // Bossbar audience idioms keep working: empty
        // name + id, and an agreeing name+id pair, both
        // target the resolved name.
        call(&mut mgr, "bossbar.show", json!({
            "id": "raid", "title": "Raid",
            "player": {"name": "", "id": 1}})).unwrap();
        call(&mut mgr, "bossbar.show", json!({
            "id": "raid2", "title": "Raid",
            "player": {"name": "steve", "id": 1}})).unwrap();
        let actions = mgr.drain_actions();
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0]["player"], "Steve");
        assert_eq!(actions[1]["player"], "Steve");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn registration_wrong_types_never_default_or_fail_open() {
        // 2026-12-16 registration hardening wave, this
        // file only: load-time listener/command/manifest
        // fields refuse present-but-wrong-type values
        // instead of silently defaulting (some fail-open:
        // dropped permission node, console allowed,
        // capability granted). Wired stays 101/223.
        assert_eq!(event_counts(), (223, 103, 5, 115));
        let dir = temp_dir("registration");
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.plugins.push(Plugin {
            manifest: Manifest {
                id: "demo".into(),
                name: "Demo".into(),
                version: "0.1.0".into(),
                api: PLUGIN_API_VERSION.into(),
                authors: Vec::new(),
                description: String::new(),
                load: "postworld".into(),
                runtime_kind: "subprocess".into(),
                entry: "main.py".into(),
                command: None,
                deadline_ms: 250,
                dependencies: Vec::new(),
                provides: Vec::new(),
                commands: vec![PluginCommand {
                    name: "kit".into(),
                    description: String::new(),
                    usage: String::new(),
                    aliases: vec!["starter".into()],
                    permission: Some("demo.kit".into()),
                    params: Vec::new(),
                    console: true,
                }],
                permissions: Vec::new(),
                capabilities: None,
            },
            dir: dir.clone(),
            state: PluginState::Enabled,
            runtime: Runtime::None,
            strikes: 0,
            config: json!({}),
            kv: Default::default(),
            last_error: String::new(),
            stats: HandlerStats::default(),
            fingerprint: String::new(),
            rollback_dir: None,
        });
        // Valid shapes keep working: case/trim phase,
        // named + numeric priority, alias canonicalised
        // to the lowercase lookup form.
        mgr.register_listeners("demo", &json!({
            "listeners": [
                {"event": "player.chat", "phase": " AFTER ",
                 "priority": "high",
                 "ignore_cancelled": true,
                 "handler": "on_chat"},
                {"event": "player.join", "priority": 0,
                 "handler": "on_join"},
                // Exact duplicate: registered once.
                {"event": "player.join", "priority": 0,
                 "handler": "on_join"},
            ],
            "commands": [
                {"name": "Heal", "aliases": ["Cure"],
                 "permission": "demo.heal",
                 "console": false,
                 "params": ["target:player"]},
                {"name": "open", "permission": null},
            ],
        }));
        assert_eq!(mgr.listeners.len(), 2);
        assert_eq!(mgr.listeners[0].phase, "after");
        assert_eq!(mgr.listeners[0].priority, 3);
        assert!(mgr.listeners[0].ignore_cancelled);
        assert_eq!(mgr.listeners[1].phase, "before");
        let cmds = &mgr.plugins[0].manifest.commands;
        assert_eq!(cmds.len(), 3);
        assert_eq!(cmds[1].name, "heal");
        assert_eq!(cmds[1].aliases, vec!["cure".to_string()]);
        assert!(!cmds[1].console);
        assert_eq!(cmds[2].permission, None);
        // Every invalid entry is skipped, none defaults:
        // typo phase (was before), priority 99 (was
        // monitor) / "urgent" / 1.5 (were normal),
        // string ignore_cancelled (was false), numeric
        // event, over-long handler; commands with a
        // numeric permission (was unrestricted), string
        // console (was allowed), reserved/colliding
        // names and aliases, duplicate/message params.
        mgr.register_listeners("demo", &json!({
            "listeners": [
                {"event": "player.chat", "phase": "aftr"},
                {"event": "player.chat", "priority": 99},
                {"event": "player.chat",
                 "priority": "urgent"},
                {"event": "player.chat", "priority": 1.5},
                {"event": "player.chat",
                 "ignore_cancelled": "true"},
                {"event": 5},
                {"event": "player.chat",
                 "handler": "x".repeat(129)},
                "player.chat",
            ],
            "commands": [
                {"name": "admin", "permission": 5},
                {"name": "ponly", "console": "false"},
                {"name": "plugins"},
                {"name": "kit"},
                {"name": "other", "aliases": ["starter"]},
                {"name": "dup",
                 "params": ["a:int", "a:string"]},
                {"name": "msg",
                 "params": ["m:message", "n:int"]},
                {"name": "bad name"},
                {"name": "long",
                 "description": "x".repeat(513)},
            ],
        }));
        assert_eq!(mgr.listeners.len(), 2);
        assert_eq!(
            mgr.plugins[0].manifest.commands.len(), 3);
        // Non-object registration / non-list fields
        // register nothing instead of half-applying.
        mgr.register_listeners("demo", &json!([1, 2]));
        mgr.register_listeners("demo", &json!({
            "listeners": {"event": "player.chat"},
            "commands": {"name": "nope"},
        }));
        assert_eq!(mgr.listeners.len(), 2);
        assert_eq!(
            mgr.plugins[0].manifest.commands.len(), 3);

        // Manifest side: same fields are a load error.
        let pdir = dir.join("plugins").join("demo");
        std::fs::create_dir_all(&pdir).unwrap();
        let write = |body: &str| {
            std::fs::write(
                pdir.join("velors-plugin.toml"), body)
                .unwrap();
        };
        let base = "id = \"demo\"\n[runtime]\n\
                    entry = \"main.py\"\n";
        write(&format!("{}[[commands]]\nname = \"Kit\"\n\
            aliases = [\"Starter\"]\n\
            permission = \"demo.kit\"\n\
            console = false\n", base));
        let m = parse_manifest(&pdir).unwrap();
        assert_eq!(m.commands[0].name, "kit");
        assert_eq!(m.commands[0].aliases,
                   vec!["starter".to_string()]);
        assert!(!m.commands[0].console);
        for body in [
            // permission dropped -> unrestricted.
            format!("{}[[commands]]\nname = \"a\"\n\
                     permission = 5\n", base),
            // console "false" -> console allowed.
            format!("{}[[commands]]\nname = \"a\"\n\
                     console = \"false\"\n", base),
            // Duplicate name/alias shadowing.
            format!("{}[[commands]]\nname = \"a\"\n\
                     [[commands]]\nname = \"b\"\n\
                     aliases = [\"a\"]\n", base),
            // Capability "false" -> granted.
            format!("{}[capabilities]\n\
                     world_read = \"false\"\n", base),
            format!("{}[capabilities]\n\
                     filesystem = 5\n", base),
            "id = \"demo\"\ncapabilities = [5]\n\
             [runtime]\nentry = \"main.py\"\n".to_string(),
            // Dependency required "false" -> required.
            format!("{}[dependencies]\n\
                     other = {{ required = \"false\" }}\n",
                    base),
            // Typo'd permission default.
            format!("{}[permissions.\"demo.kit\"]\n\
                     default = \"everyonee\"\n", base),
            // Wrong-type identity/load/deadline.
            "id = 5\n[runtime]\nentry = \"main.py\"\n"
                .to_string(),
            "id = \"demo\"\nload = 5\n[runtime]\n\
             entry = \"main.py\"\n".to_string(),
            "id = \"demo\"\n[runtime]\n\
             entry = \"main.py\"\n\
             event_deadline_ms = \"fast\"\n".to_string(),
            "id = \"demo\"\n[runtime]\nkind = 5\n\
             entry = \"main.py\"\n".to_string(),
        ] {
            write(&body);
            assert!(parse_manifest(&pdir).is_err(),
                    "{}", body);
        }
        // Bool dependency + false capability still parse
        // as written.
        write(&format!("{}[dependencies]\nother = false\n\
            [capabilities]\nworld_read = false\n\
            ui_forms = true\n", base));
        let m = parse_manifest(&pdir).unwrap();
        assert_eq!(m.dependencies,
                   vec![("other".to_string(), false)]);
        assert!(!m.has_capability("world.read"));
        assert!(m.has_capability("ui.forms"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn copy_plugin_dir_never_follows_symlinks() {
        // Rollback staging: a symlink loop must not recurse
        // forever, a link outside the plugin folder must
        // not be copied in, and a pre-planted stage symlink
        // must refuse instead of redirecting the copy.
        let dir = temp_dir("copylink");
        let src = dir.join("plugins").join("demo");
        std::fs::create_dir_all(src.join("sub")).unwrap();
        std::fs::write(src.join("main.py"), "x = 1\n").unwrap();
        std::fs::write(src.join("sub").join("a.txt"), "a").unwrap();
        let outside = dir.join("outside.txt");
        std::fs::write(&outside, "secret").unwrap();
        std::os::unix::fs::symlink(&src, src.join("loop"))
            .unwrap();
        std::os::unix::fs::symlink(&outside, src.join("leak.txt"))
            .unwrap();
        std::os::unix::fs::symlink(&outside,
            src.join("sub").join("leak2.txt")).unwrap();
        let stage = dir.join("stage");
        copy_plugin_dir(&src, &stage).unwrap();
        assert_eq!(std::fs::read_to_string(
            stage.join("main.py")).unwrap(), "x = 1\n");
        assert!(stage.join("sub").join("a.txt").is_file());
        assert!(stage.join("data").is_dir());
        for leaked in ["loop", "leak.txt"] {
            assert!(std::fs::symlink_metadata(stage.join(leaked))
                .is_err(), "{} must not be staged", leaked);
        }
        assert!(std::fs::symlink_metadata(
            stage.join("sub").join("leak2.txt")).is_err());
        // Pre-planted stage symlink: refuse, write nothing
        // through it.
        let victim = dir.join("victim");
        std::fs::create_dir_all(&victim).unwrap();
        let planted = dir.join("planted");
        std::os::unix::fs::symlink(&victim, &planted).unwrap();
        assert!(copy_plugin_dir(&src, &planted).is_err());
        assert!(!victim.join("main.py").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_plugin_dir_stages_nested_data_resources() {
        // Only the top-level `data/` is state (kv.json
        // lives there and must not stage); a nested
        // `assets/data/` is a shipped resource — dropping
        // it made the rollback copy run without its files.
        let dir = temp_dir("copynested");
        let src = dir.join("plugins").join("demo");
        std::fs::create_dir_all(src.join("data")).unwrap();
        std::fs::create_dir_all(
            src.join("assets").join("data")).unwrap();
        std::fs::create_dir_all(
            src.join("assets").join("target")).unwrap();
        std::fs::write(src.join("main.py"), "x = 1\n").unwrap();
        std::fs::write(src.join("data").join("kv.json"), "{}")
            .unwrap();
        std::fs::write(
            src.join("assets").join("data").join("table.json"),
            "[1]").unwrap();
        std::fs::write(
            src.join("assets").join("target").join("junk"),
            "junk").unwrap();
        let stage = dir.join("stage");
        copy_plugin_dir(&src, &stage).unwrap();
        assert_eq!(std::fs::read_to_string(
            stage.join("assets").join("data")
                .join("table.json")).unwrap(), "[1]");
        // Top-level state not staged (empty data/ is
        // recreated for rollback kv writes).
        assert!(stage.join("data").is_dir());
        assert!(!stage.join("data").join("kv.json").exists());
        assert!(!stage.join("assets").join("target").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn issue18_kv_files_services_scheduler_plugin_get() {
        let dir = temp_dir("issue18");
        let pdir = dir.join("plugins").join("demo");
        std::fs::create_dir_all(pdir.join("data")).unwrap();
        std::fs::write(pdir.join("velors-plugin.toml"), r#"
id = "demo"
name = "Demo"
version = "1.0.0"
[runtime]
entry = "main.py"
[capabilities]
kv = true
services = true
scheduler = true
filesystem = "data"
"#).unwrap();
        let manifest = parse_manifest(&pdir).unwrap();
        let mut mgr = PluginManager::new(dir.clone(), true);
        mgr.plugins.push(Plugin {
            manifest, dir: pdir, state: PluginState::Enabled,
            runtime: Runtime::None, strikes: 0, config: json!({}),
            kv: Default::default(), last_error: String::new(),
            stats: HandlerStats::default(), fingerprint: String::new(),
            rollback_dir: None,
        });
        let call = |mgr: &mut PluginManager, c: &str, a: Json| {
            mgr.handle_host_call("demo", c, &a)
        };
        // kv.has / kv.clear
        assert_eq!(call(&mut mgr, "kv.has", json!({"key": "a"}))
            .unwrap()["has"], false);
        call(&mut mgr, "kv.set", json!({"key": "a", "value": 1}))
            .unwrap();
        assert_eq!(call(&mut mgr, "kv.has", json!({"key": "a"}))
            .unwrap()["has"], true);
        assert_eq!(call(&mut mgr, "kv.clear", json!({}))
            .unwrap()["cleared"], 1);
        assert_eq!(call(&mut mgr, "kv.has", json!({"key": "a"}))
            .unwrap()["has"], false);
        // Sandboxed data files: write/read/list/exists/delete,
        // traversal refused.
        call(&mut mgr, "files.write", json!({
            "path": "cfg/settings.json",
            "content": "{\"x\":1}"})).unwrap();
        assert_eq!(call(&mut mgr, "files.read", json!({
            "path": "cfg/settings.json"})).unwrap()["content"],
            "{\"x\":1}");
        assert_eq!(call(&mut mgr, "files.exists", json!({
            "path": "cfg/settings.json"})).unwrap()["exists"], true);
        let list = call(&mut mgr, "files.list",
            json!({"path": "cfg"})).unwrap();
        assert_eq!(list["entries"][0]["name"], "settings.json");
        for bad in ["../escape.txt", "/abs.txt", "a/../../b"] {
            assert!(call(&mut mgr, "files.read",
                json!({"path": bad})).is_err(), "{}", bad);
            assert!(call(&mut mgr, "files.write",
                json!({"path": bad, "content": "x"})).is_err(),
                "{}", bad);
        }
        assert_eq!(call(&mut mgr, "files.delete", json!({
            "path": "cfg/settings.json"})).unwrap()["existed"], true);
        // services.get/exists/unregister (owner only)
        call(&mut mgr, "services.register", json!({
            "name": "economy", "version": "1"})).unwrap();
        assert_eq!(call(&mut mgr, "services.exists",
            json!({"name": "economy"})).unwrap()["exists"], true);
        assert_eq!(call(&mut mgr, "services.get",
            json!({"name": "economy"})).unwrap()["plugin"], "demo");
        call(&mut mgr, "services.unregister",
            json!({"name": "economy"})).unwrap();
        assert_eq!(call(&mut mgr, "services.exists",
            json!({"name": "economy"})).unwrap()["exists"], false);
        // scheduler.get + plugin.get
        assert_eq!(call(&mut mgr, "scheduler.get",
            json!({"task_id": 999})).unwrap()["exists"], false);
        assert_eq!(call(&mut mgr, "plugin.get",
            json!({"id": "demo"})).unwrap()["name"], "Demo");
        assert_eq!(call(&mut mgr, "plugin.get",
            json!({"id": "nope"})).unwrap()["exists"], false);
        for (name, cap) in [
            ("kv.has", "kv"), ("kv.clear", "kv"),
            ("files.read", "filesystem.data"),
            ("files.write", "filesystem.data"),
            ("services.unregister", "services"),
            ("scheduler.get", "scheduler"),
        ] {
            assert_eq!(required_capability(name), Some(cap), "{}", name);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
