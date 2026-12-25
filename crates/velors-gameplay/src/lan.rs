//! Server-side LAN state.
//!
//! Bedrock status (all three parts have production callers; NOT a
//! PASS claim — supervisor PASS needs a green snapshot containing
//! this wiring, and nothing here is phone-proven):
//!
//! - `level_event_targets`: LIVE. The production broadcast path in
//!   `src/server.rs` routes every direct `level_event_packet`
//!   broadcast it makes through `Server::broadcast_level_event`,
//!   which consults [`level_event_exclude`] for the audience; the
//!   per-site hard-coded `None` exclusions that duplicated this
//!   decision were deleted in the same change. Output effect:
//!   included ids (1500, Bedrock 2005 bonemeal, 1052, Bedrock 2001
//!   destroy-block) still reach the acting player, while locally
//!   predicted ids (2014,
//!   3600..=3602) leave the acting player out; hopper/dispenser
//!   sources pass no acting player and exclude nobody. The separate
//!   animation-cue path in `src/animations.rs` also emits
//!   LevelEvent packets, but under its own distance/audience rules,
//!   not this broadcast rule; it is not governed here.
//! - `event_timings`: LIVE via the Bedrock adapter in this file
//!   ([`PacketTimings`] + `bedrock_packet_kind`, over
//!   `EventTimings<SocketAddr, ()>`/`KindTotals`, so the Java
//!   `HostEvent` match in `event_timings::event_kind` is not on the
//!   Bedrock path). Production caller: `Game::handle_game_packet`
//!   in `src/server.rs` times every dispatched packet and records
//!   it; `Game::tick_world` logs `take_burst_notes()` + totals and
//!   resets when the tick was slow or a short-packet burst added up
//!   to the threshold. Output effect: slow steps made of many short
//!   packets now log the packet kind and top sender instead of
//!   naming nobody, and a single packet at or over the threshold —
//!   excluded from bursts, as in the original — is noted on its own
//!   by the same call (packet handling runs outside `tick_world`'s
//!   elapsed test, so without that note a lone slow packet logged
//!   nothing and its totals accumulated silently). No local
//!   duplicate was deleted here because
//!   none existed (the phase profiler in `src/perf.rs` times tick
//!   phases, not packet bursts).
//! - `idle`: LIVE via the Bedrock adapter in this file
//!   ([`BedrockIdleStates`]). The Velors original
//!   (`lan/idle.rs`, `IdleStates::pass`/`bare`) is bound to the Java
//!   LAN host types `velors_client::lan::hub::Hub` /
//!   `velors_client::lan::tracking`, and the local `Hub` shim is an
//!   empty host (`tracking_ticks()` is always `None`, no guests, no
//!   tracking), so it can never produce a pass on Bedrock; it is
//!   therefore no longer compiled (`pub mod idle` removed — the
//!   orphaned `lan/idle.rs` file is the integrator's to delete) and
//!   the adapter below is the sole compiled owner of the algorithm,
//!   copied from it and harmonized: dimension `i32` instead of the
//!   level name, runtime id `i64`, viewers are spawned Bedrock
//!   players (address, velorstal position, view blocks), tracking
//!   ranges still from `velors_client::lan::tracking::settings`.
//!   Production caller: the item-entity movement sync in
//!   `Game::tick_entities` (`src/server.rs`) runs one pass per
//!   dimension per tick; an item described bare (unchanged since
//!   last tick, no passengers, every in-range viewer already
//!   tracks it) sends no `MoveActorAbsolute` that tick. The local
//!   duplicate deleted in the same change is the unconditional
//!   per-tick movement broadcast for every item entity. Named
//!   production limits: the caller's `tracks` closure is always
//!   true (Bedrock item tracking here is dimension-wide —
//!   `AddItemActor` is broadcast on spawn and sent to a newcomer
//!   for every item in the dimension), `has_passengers` is
//!   hardcoded false, and `IdlePlace::rotation` is hardcoded
//!   (0, 0, 0), so in production bareness currently turns on
//!   unchanged position/on-ground/velocity, pass continuity, and
//!   viewer range only. Mobs are not on this pass yet — their
//!   movement still goes through the `MobMoved` throttle
//!   (`last_mob_move`) in `src/server.rs`, which is not deleted.
//! Visibility audit (grep of `src/` + `crates/` outside this file):
//! every remaining `pub` item below has a production caller in
//! `src/server.rs` — `level_event_exclude`, `PacketTimings` with
//! `threshold_ms`/`record`/`totals`/`take_burst_notes`/`reset`
//! (plus `Default`), `IdlePlace`/`BedrockIdleViewer` (fields
//! constructed there), `BedrockIdleStates::pass` (plus `Default`),
//! and `BedrockIdlePass::bare`/`finish`. `BedrockIdlePass` itself
//! is never named outside this file, but must stay `pub` as the
//! return type of the `pub` `pass` (compile-enforced). The
//! vendored submodules below are module-private (grep: no caller
//! outside this file, in this crate or in `src/`); `event_timings`
//! carries `#[allow(dead_code)]` only for its Java-shaped vendored
//! items (`event_kind`/`EventKind`/`UseDetail`, `Burst::detail`),
//! compiled but not on the Bedrock path. No other
//! vendored-only/no-caller `pub` surface remains.
// Vendored submodules are module-private: nothing outside this file
// (in this crate or in `src/`) references them; production reaches
// them only through the adapters in this file (`level_event_exclude`,
// `PacketTimings`), and `level_event_except` is imported privately
// for the adapter, so their Java-shaped surfaces are not API at all.
// The `allow(dead_code)` covers only the vendored Java-shaped items
// named in the header audit; `EventTimings`/`KindTotals` are live
// through `PacketTimings`.
#[allow(dead_code)]
mod event_timings;
mod level_event_targets;

// Private import: production consults the rule only via
// [`level_event_exclude`] (see above); no external caller uses the
// Java-shaped original directly.
use level_event_targets::level_event_except;

/// Bedrock-shaped adapter over `level_event_except` for the production
/// broadcast path, whose types do not match the Java-shaped original:
/// `level_event_packet` takes the event id as `i64`, and
/// `Server::broadcast(packet, exclude, dimension)` excludes an
/// `Option<SocketAddr>`, not an `Option<u32>`. Without this, wiring the
/// rule in would need a lossy `as i32` cast plus a fake numeric id for
/// the acting player at every call site. Generic over the caller's
/// player key (`SocketAddr: Copy` in production). Production caller:
///
/// `Server::broadcast_level_event` in `src/server.rs`, the single
/// production caller for every direct LevelEvent broadcast.
///
/// An id outside `i32` range cannot be one of the included ids, so it
/// falls into the original's else-branch: the acting player is excluded
/// (unless `collateral_break`).
///
/// Bedrock harmonization (the Java id list is NOT the Bedrock wire id
/// list): bonemeal/crop-growth sparkle is Java 1505 (included — the
/// acting player must see their own bonemeal effect) but Bedrock wire
/// id 2005 (`PARTICLE_CROP_GROWTH` in `src/animations.rs`).
/// Delegating 2005 straight to the Java list would exclude the acting
/// player and regress those call sites, so
/// 2005 is translated to its Java counterpart 1505 here. Other
/// production ids need no translation: 1500 (composter) and 1052
/// (totem) are included under the same number in both editions.
/// The mining ids 2001 (destroy), 2014 (punch chips) and
/// 3600..=3602 (block cracking) are Bedrock-included below:
/// Mojang's block-breaking doc lists cracking progress, crack
/// particles and the destroy sound/particles as server-initiated,
/// and PocketMine broadcasts them to chunk viewers including the
/// breaker. Excluding the breaker left them mining in silence. Java ids
/// with no audited Bedrock counterpart (e.g. 1026, 2019, 3000) are
/// passed through untranslated — do not wire a Bedrock call site
/// emitting one of those numbers for a different effect without
/// auditing it here first.
pub fn level_event_exclude<T: Copy>(
    event: i64,
    acting: Option<T>,
    collateral_break: bool,
) -> Option<T> {
    // Bedrock 2005 crop-growth sparkle == Java 1505 bonemeal (included).
    // Bedrock 2001 destroy-block is included too: the Java rule
    // excludes the breaker because the Java client predicts the
    // break and plays its sound/particles locally, but the
    // Bedrock client does not -- excluding the breaker left
    // them with no break sound at all (2021 is the no-sound
    // variant; 2001 carries the sound).
    if matches!(event, 2001 | 2014 | 3600..=3602) {
        return None;
    }
    let event = if event == 2005 { 1505 } else { event };
    match i32::try_from(event) {
        // Reuse the single owner of the id list; `Some(0)` is just a
        // sentinel asking "is anybody excluded at all?".
        Ok(id) => level_event_except(id, Some(0), collateral_break).and(acting),
        Err(_) if collateral_break => None,
        Err(_) => acting,
    }
}


/// Bedrock packet-kind name for the client-to-server ids the
/// production dispatch (`handle_game_packet` in `src/server.rs`)
/// handles, for [`PacketTimings`] grouping. Ids are protocol 766
/// values as declared in `src/packets.rs` (`ids` module); this table
/// is the harmonization of Velors's `HostEvent` packet naming to
/// Bedrock wire ids. Every dispatch arm must be named here: a handled
/// id left out would merge into `"unknown packet"` with every other
/// unlisted id, so a burst of it would name no kind at all (the test
/// below lists the dispatch arms). The client-to-server ids in the
/// `src/packets.rs` table that the dispatch currently drops (book
/// edit, sub-chunk request, NPC request, command/structure block
/// update, and the rest below) are named too: `record` is fed every
/// inbound packet even when dispatch drops it (the timing wrapper
/// records after `handle_game_packet_inner` returns), so a burst
/// or flood of a dropped kind must name that kind instead of
/// merging into `"unknown packet"` with malformed headers. Two
/// further client-sent ids the dispatch drops are named on the
/// same rule: rider jump (legacy client-authoritative movement,
/// sent when releasing jump on a horse) and tick sync (sent by
/// both sides, the client first). Truly unlisted ids
/// (server-to-client kinds arriving inbound, garbage) group under
/// `"unknown packet"`, and the fixed table keeps the burst table
/// bounded by kind count, as in the original.
fn bedrock_packet_kind(pid: u64) -> &'static str {
    match pid {
        0x01 => "login",
        0x04 => "client_to_server_handshake",
        0x08 => "resource_pack_client_response",
        0x09 => "text",
        0x13 => "move_player",
        0x14 => "rider_jump",
        0x17 => "tick_sync",
        0x1E => "inventory_transaction",
        0x1F => "mob_equipment",
        0x21 => "interact",
        0x22 => "block_pick_request",
        0x23 => "actor_pick_request",
        0x24 => "player_action",
        0x29 => "set_actor_link",
        0x2C => "animate",
        0x2D => "respawn",
        0x2F => "container_close",
        0x30 => "player_hotbar",
        0x36 => "gui_data_pick_item",
        0x38 => "block_actor_data",
        0x40 => "simple_event",
        0x41 => "legacy_telemetry_event",
        0x44 => "map_info_request",
        0x45 => "request_chunk_radius",
        0x4B => "show_credits",
        0x4D => "command_request",
        0x4E => "command_block_update",
        0x54 => "resource_pack_chunk_request",
        0x5A => "structure_block_update",
        0x5C => "purchase_receipt",
        0x5D => "player_skin",
        0x5E => "sub_client_login",
        0x5F => "automation_client_connect",
        0x61 => "book_edit",
        0x62 => "npc_request",
        0x63 => "photo_transfer",
        0x6D => "lab_table",
        0x65 => "modal_form_response",
        0x66 => "server_settings_request",
        0x71 => "set_local_player_as_initialized",
        0x73 => "network_stack_latency",
        0x7D => "lectern_update",
        0x81 => "client_cache_status",
        0x83 => "map_create_locked_copy",
        0x84 => "structure_template_data_request",
        0x87 => "client_cache_blob_status",
        0x88 => "client_cache_miss_response",
        0x8A => "emote",
        0x8B => "multiplayer_settings",
        0x8C => "settings_command",
        0x8D => "anvil_damage",
        0x8E => "completed_using_item",
        0x90 => "player_auth_input",
        0x93 => "item_stack_request",
        0x98 => "emote_list",
        0x9C => "packet_violation_warning",
        0xAF => "sub_chunk_request",
        0xB1 => "script_message",
        0xB3 => "ticking_areas_load_status",
        0xB8 => "request_ability",
        0xB9 => "request_permissions",
        0xC1 => "request_network_settings",
        0x132 => "player_toggle_crafter_slot_request",
        0x133 => "set_player_inventory_options",
        0x138 => "serverbound_loading_screen",
        _ => "unknown packet",
    }
}

/// Bedrock adapter over the hub-free `event_timings` core
/// (`EventTimings`/`KindTotals`): per-packet timings from the
/// RakNet dispatch, grouped by Bedrock packet kind and player
/// address, so a slow step made of many short packets names the
/// kind (and the player who spent most of it) instead of nobody —
/// the original's purpose, without the Java `HostEvent`/`Hub`
/// types. A single packet at or over the threshold is excluded
/// from bursts but noted on its own by [`Self::take_burst_notes`]
/// (as in the original) and still counted in [`Self::totals`];
/// without that note it would log nothing, because packet
/// handling runs outside the caller's slow-tick elapsed test.
///
/// Production caller: `Game::handle_game_packet` records every
/// packet; `Game::tick_world` reports and resets (see module
/// header).
pub struct PacketTimings {
    threshold_ms: f32,
    timings: event_timings::EventTimings<std::net::SocketAddr, ()>,
    totals: event_timings::KindTotals,
    /// Slow packets (at or over the threshold) this step, grouped
    /// by kind and sender: count, total ms, slowest ms. Bounded by
    /// kind count times sender count, like the burst groups.
    slow: Vec<(&'static str, std::net::SocketAddr, u32, f32, f32)>,
    /// Index of the slow group the last slow packet landed in.
    /// A sender whose handler keeps running slow (or a flood of
    /// one slow kind from one connection) otherwise rescans every
    /// group other senders created, on every repeat; the cached
    /// index is revalidated against kind and sender before use,
    /// so a stale index can only miss, never merge two groups.
    /// Reset to 0 whenever `slow` is emptied.
    slow_last: usize,
}

impl Default for PacketTimings {
    /// One Bedrock tick (50 ms) as the slow-step threshold.
    fn default() -> Self {
        Self::new(50.0)
    }
}

impl PacketTimings {
    fn new(threshold_ms: f32) -> Self {
        Self {
            threshold_ms,
            timings: event_timings::EventTimings::new(threshold_ms),
            totals: event_timings::KindTotals::default(),
            slow: Vec::new(),
            slow_last: 0,
        }
    }

    /// The slow-step threshold this adapter was built with, so the
    /// caller's slow-tick test and the burst test cannot drift.
    pub fn threshold_ms(&self) -> f32 {
        self.threshold_ms
    }

    /// Record one handled packet: wire id, sender, handler time.
    /// Non-finite/negative times are broken instrumentation and are
    /// dropped, never clamped (same honesty rule as `src/perf.rs`).
    pub fn record(&mut self, pid: u64, who: std::net::SocketAddr, ms: f32) {
        if !ms.is_finite() || ms < 0.0 {
            return;
        }
        let kind = bedrock_packet_kind(pid);
        self.totals.add(kind, ms);
        if ms >= self.threshold_ms {
            // Noted on its own (the burst core drops it): group by
            // kind and sender so a step full of slow packets still
            // logs a bounded number of notes. The burst core is not
            // fed at all here: `EventTimings::add` returns at once
            // for `ms >= threshold`, and `timings` is only ever
            // built with this same `threshold_ms` (`new`,
            // `take_burst_notes`, `reset`), so feeding it a slow
            // packet was a call and a comparison that could not
            // change any group, on exactly the slow steps.
            // Consecutive repeats of the same kind and sender hit
            // the cached group in O(1) instead of rescanning every
            // group; any other slow packet falls back to the same
            // linear search as before and becomes the cached
            // group. Grouping, first-seen note order, and the
            // counts are unchanged either way.
            let index = match self.slow.get(self.slow_last) {
                Some(s) if s.0 == kind && s.1 == who => Some(self.slow_last),
                _ => self.slow.iter().position(|s| s.0 == kind && s.1 == who),
            };
            match index {
                Some(i) => {
                    self.slow_last = i;
                    let s = &mut self.slow[i];
                    s.2 = s.2.saturating_add(1);
                    s.3 += ms;
                    s.4 = s.4.max(ms);
                }
                None => {
                    self.slow_last = self.slow.len();
                    self.slow.push((kind, who, 1, ms, ms));
                }
            }
        } else {
            self.timings.add(kind, who, None, ms);
        }
    }

    /// Per-kind count and total ms since construction/`reset`,
    /// short and slow packets alike, first-seen order.
    pub fn totals(&self) -> &[(&'static str, u32, f32)] {
        self.totals.totals()
    }

    /// Notes for the step just ended — slow packets noted on their
    /// own, then burst notes — and start a fresh step (totals keep
    /// accumulating until `reset`). Empty when no packet reached
    /// the threshold and no kind's short packets added up to it.
    pub fn take_burst_notes(&mut self) -> Vec<String> {
        let timings = std::mem::replace(
            &mut self.timings,
            event_timings::EventTimings::new(self.threshold_ms),
        );
        // Keep `slow`'s allocation for the next step instead of
        // `mem::take`-ing it away: this runs on exactly the slow
        // steps where a fresh allocation (and the regrowth
        // 1, 2, 4, ... as slow senders accumulate) is least
        // welcome, and the next slow step would pay it again.
        // The notes vec is sized from the slow count up front
        // (the slice iterator's exact size hint); burst notes
        // extend it. Order is unchanged: slow notes, then bursts.
        let mut slow = std::mem::take(&mut self.slow);
        let mut notes: Vec<String> = slow
            .iter()
            .map(|&(kind, who, count, total, slowest)| {
                if count == 1 {
                    format!("slow: {kind} packet from {who} took {slowest:.1}ms")
                } else {
                    format!(
                        "slow: {count}x {kind} packets from {who} \
                         {total:.1}ms total, slowest {slowest:.1}ms"
                    )
                }
            })
            .collect();
        notes.extend(timings.bursts().map(|b| match b.top {
            Some((who, count, ms)) => format!(
                "burst: {}x {} short packets {:.1}ms total, top {} {}x {:.1}ms",
                b.count, b.kind, b.ms, who, count, ms
            ),
            None => format!(
                "burst: {}x {} short packets {:.1}ms total",
                b.count, b.kind, b.ms
            ),
        }));
        slow.clear();
        self.slow = slow;
        self.slow_last = 0;
        notes
    }

    /// Drop the current step's timings, slow notes, and the totals
    /// (a step that was not slow reports nothing).
    pub fn reset(&mut self) {
        self.timings = event_timings::EventTimings::new(self.threshold_ms);
        self.totals = event_timings::KindTotals::default();
        self.slow.clear();
        self.slow_last = 0;
    }
}


/// Where an entity is: its position, rotation (yaw, pitch, head
/// yaw), whether it is on the ground, and its velocity. Copied from
/// the Velors original's `idle::Place`.
#[derive(Clone, Copy, PartialEq)]
pub struct IdlePlace {
    pub position: [f64; 3],
    pub rotation: (f32, f32, f32),
    pub on_ground: bool,
    pub velocity: [f64; 3],
}

/// One spawned Bedrock player who could pair with an entity this
/// tick: their address, where they are velorstally, and their view
/// distance in blocks. Harmonization of the original's viewer tuple
/// (guest index, velorstal position, view blocks).
#[derive(Clone, Copy)]
pub struct BedrockIdleViewer {
    pub addr: std::net::SocketAddr,
    pub position: [f64; 2],
    pub view_blocks: i32,
}

/// Per dimension, the idle entities the last pass noted. Bedrock
/// harmonization of Velors's `IdleStates` (see module header for
/// why the Hub-bound original cannot run here): the algorithm —
/// note order with look-ahead, last-pass-only bareness, tracking
/// range scaled by percent and capped by view distance — is copied
/// from `lan/idle.rs`; only the host types are Bedrock's.
#[derive(Default)]
pub struct BedrockIdleStates {
    levels: std::collections::HashMap<i32, IdleKept>,
}

/// One dimension's idle entities as the last pass noted them, in the
/// order it met them, and that pass. The game meets its entities in
/// the same order every tick (its lists keep their order), so a pass
/// finds each one's note at or just past where it found the last
/// one: no lookup by id. One it does not find there is described in
/// full, which is always right.
#[derive(Default)]
struct IdleKept {
    pass: u64,
    ids: Vec<i64>,
    places: Vec<IdlePlace>,
    /// This pass's notes, which replace them when it finishes.
    next_ids: Vec<i64>,
    next_places: Vec<IdlePlace>,
    /// The last type asked about, the percent and registered
    /// template count its range was scaled/resolved under, and
    /// that scaled tracking range. Kept across passes, not per
    /// pass: production asks about one type (`minecraft:item`) at
    /// one percent every tick in every dimension, so a per-pass
    /// cache still paid a `String` allocation and the
    /// `tracking::settings` binary search on the first unchanged
    /// entity of every pass. The percent and template count are
    /// part of the key: a changed broadcast percent, or
    /// content-mod templates registered after this dimension's
    /// first pass (set once per process, but possibly after it),
    /// must not reuse a range from the old inputs.
    last_kind: Option<(String, i32, usize, i32)>,
}

/// How many notes past the last one found a pass looks: entities
/// that left the level since are skipped over. Wider than the
/// Velors original's 4: Bedrock items leave in piles — a stack
/// dropped together despawns on the same tick, a pickup or merge
/// takes several at once — and with a window of 4, four removals
/// in a row hid every survivor after them, so each unchanged item
/// in the dimension sent a `MoveActorAbsolute` that tick. The
/// cost stays bounded: found notes advance the cursor, so a pass
/// scans each note once, and only a miss (a new entity, or more
/// removals than the window) rescans the window — at most 64
/// `i64` compares. A survivor past the window is still described
/// in full that tick, which is always right.
const IDLE_LOOK_AHEAD: usize = 64;

/// The idle entities of one dimension, for one pass.
pub struct BedrockIdlePass<'a> {
    kept: &'a mut IdleKept,
    /// Whether the kept notes are the last pass's.
    last: bool,
    /// Where the next note is looked for.
    cursor: usize,
    /// The dimension's passes so far (the server tick). An entity
    /// noted one pass earlier was in the last pass.
    now: u64,
    /// The players who could pair, sorted by x so an entity looks
    /// only at the ones within its range along x.
    viewers: Vec<BedrockIdleViewer>,
    /// The viewers' bounding box (min x, max x, min z, max z):
    /// the union of each viewer's own position pushed out by its
    /// own view distance plus one block, computed once per pass.
    /// An entity outside it is farther than every viewer's
    /// pairing radius along x or z (that radius is
    /// `min(range, view_blocks)`, never more than that viewer's
    /// view distance), so it can pair with nobody and `unchanged`
    /// answers without the tracking-range lookup and the viewer
    /// scan. `None` when there are no viewers.
    viewer_bounds: Option<(f64, f64, f64, f64)>,
    /// `entity-broadcast-range-percentage`, as the tracker scales
    /// ranges.
    percent: i32,
    /// Registered template count, resolved on this pass's first
    /// range lookup and reused for the rest of the pass. Templates
    /// are set once per process, so the count cannot change
    /// mid-pass in any way a later entity of the same pass should
    /// see; resolving it per entity paid a `templates()` call for
    /// every unchanged entity inside the viewer bounds, every
    /// tick, only to revalidate the kept range cache. Lazy, so a
    /// pass that never looks a range up (no viewers, everything
    /// moved) still pays nothing. A registration between passes
    /// is still seen: the next pass resolves it afresh, which is
    /// what the kept cache's key needs.
    templates: Option<usize>,
}

impl BedrockIdleStates {
    /// One pass over `dimension` at tick `now` for `viewers`.
    /// Unlike the Hub original there is no "viewed from another
    /// level" case and no not-yet-tracking state: the Bedrock
    /// caller runs the pass every tick, and a skipped tick simply
    /// makes the next pass describe everything in full (`last`
    /// below), which is always right.
    pub fn pass(
        &mut self,
        dimension: i32,
        now: u64,
        mut viewers: Vec<BedrockIdleViewer>,
        percent: i32,
    ) -> BedrockIdlePass<'_> {
        // A player somewhere not finite is within no range: the
        // distance test below fails for it. A negative view
        // distance sees nothing either: left as-is it would square
        // into a positive pairing radius in `unchanged`, and
        // clamping it to zero still pairs at the entity's exact
        // position (`0 <= 0`), so such a viewer is dropped here
        // instead of sorted and scanned every pass. A zero view
        // distance keeps the original boundary: it pairs only at
        // that exact position.
        viewers.retain(|v| {
            v.position[0].is_finite() && v.position[1].is_finite() && v.view_blocks >= 0
        });
        // Unstable: the scan below only needs x order (a
        // `partition_point` window plus an `any`), so the relative
        // order of viewers sharing an x cannot change any answer,
        // and the stable sort's scratch allocation is pure cost
        // paid per dimension per tick.
        viewers.sort_unstable_by(|a, b| a.position[0].total_cmp(&b.position[0]));
        // One scan over the viewers (players, so few) buys every
        // far entity in the dimension an answer without the
        // per-entity range lookup and viewer scan in `unchanged`:
        // the production pass walks every item in the dimension
        // each tick, and most sit nowhere near a player. Each
        // side is pushed out by each viewer's own view distance,
        // not the largest one: expanding the extreme positions
        // by the largest view distance left a slack band around
        // every short-view viewer (a player who just joined, at
        // the minimum chunk radius, next to a long-view one)
        // where entities no viewer could pair with still paid
        // the range lookup and the scan every tick. The retained
        // viewers are finite with non-negative view distances,
        // so each reach is finite; a zero view distance still
        // expands by one block, keeping the exact-position
        // pairing boundary on the scan path below. A position
        // near `f64::MAX` can push a side to infinity, which
        // only widens the box back onto the scan path.
        let viewer_bounds = viewers.first().map(|first| {
            let reach = |v: &BedrockIdleViewer| f64::from(v.view_blocks) + 1.0;
            let r = reach(first);
            let (mut min_x, mut max_x) = (first.position[0] - r, first.position[0] + r);
            let (mut min_z, mut max_z) = (first.position[1] - r, first.position[1] + r);
            for viewer in &viewers[1..] {
                let r = reach(viewer);
                min_x = min_x.min(viewer.position[0] - r);
                max_x = max_x.max(viewer.position[0] + r);
                min_z = min_z.min(viewer.position[1] - r);
                max_z = max_z.max(viewer.position[1] + r);
            }
            (min_x, max_x, min_z, max_z)
        });
        let kept = self.levels.entry(dimension).or_default();
        kept.next_ids.clear();
        kept.next_places.clear();
        BedrockIdlePass {
            last: kept.pass.wrapping_add(1) == now,
            kept,
            cursor: 0,
            now,
            viewers,
            viewer_bounds,
            percent,
            templates: None,
        }
    }
}

impl BedrockIdlePass<'_> {
    /// The type's tracking range in blocks, scaled as the tracker
    /// scales it (Velors `tracking::settings`, chunks to blocks).
    fn range(&mut self, kind: &str) -> i32 {
        let percent = self.percent;
        let templates = *self
            .templates
            .get_or_insert_with(|| velors_client::lan::tracking::templates().len());
        match &mut self.kept.last_kind {
            Some((last, last_percent, last_templates, range))
                if last.as_str() == kind
                    && *last_percent == percent
                    && *last_templates == templates =>
            {
                *range
            }
            slot => {
                // Saturating and floored at zero: an extreme percent
                // must not overflow (a debug-build panic), and a
                // negative one pairs nobody instead of squaring into
                // a positive radius in `unchanged`. Production passes
                // 100, where this is the original formula unchanged.
                let range = (percent
                    .saturating_mul(i32::from(velors_client::lan::tracking::settings(kind).0) * 16)
                    / 100)
                    .max(0);
                match slot {
                    // Reuse the cached kind's buffer instead of
                    // allocating a fresh `String` per kind change.
                    Some((last, last_percent, last_templates, last_range)) => {
                        last.clear();
                        last.push_str(kind);
                        *last_percent = percent;
                        *last_templates = templates;
                        *last_range = range;
                    }
                    None => *slot = Some((kind.to_owned(), percent, templates, range)),
                }
                range
            }
        }
    }

    /// Whether the idle entity `id` of type `kind`, now at `at`, can
    /// be described bare: it was in the last pass at the same place,
    /// carries no passengers (whose ranges widen its own), and every
    /// client within its tracking range already tracks it
    /// (`tracks(addr, id)`). Notes it either way.
    pub fn bare(
        &mut self,
        id: i64,
        kind: &str,
        at: &IdlePlace,
        has_passengers: bool,
        tracks: impl Fn(std::net::SocketAddr, i64) -> bool,
    ) -> bool {
        self.unchanged(id, kind, at, has_passengers, |addr| tracks(addr, id))
            && !has_passengers
    }

    /// The place the last pass noted for `id`, if it is found where
    /// the pass's order says it would be.
    fn noted(&mut self, id: i64) -> Option<IdlePlace> {
        let ids = &self.kept.ids;
        let end = ids.len().min(self.cursor + IDLE_LOOK_AHEAD);
        // Slice scan, not `(cursor..end).find(|&k| ids[k] == id)`:
        // the indexed form pays a bounds check per step of the
        // window (a miss scans all 64), while `position` over the
        // slice is a plain pointer walk the compiler can
        // vectorize. A miss still leaves the cursor where it was.
        let k = self.cursor + ids[self.cursor..end].iter().position(|&x| x == id)?;
        self.cursor = k + 1;
        Some(self.kept.places[k])
    }

    /// [`Self::bare`] but for the passengers, with whether the
    /// player at an address tracks the entity.
    fn unchanged(
        &mut self,
        id: i64,
        kind: &str,
        at: &IdlePlace,
        has_passengers: bool,
        tracks: impl Fn(std::net::SocketAddr) -> bool,
    ) -> bool {
        let noted = if self.last { self.noted(id) } else { None };
        self.kept.next_ids.push(id);
        self.kept.next_places.push(*at);
        // A non-finite place is broken state, never bare: NaN
        // already fails the equality below, but `inf == inf`
        // passes it, and at `x = inf` the viewer scan below is
        // vacuous (every viewer sorts before `inf - reach`), so
        // an entity flung to infinity would be described bare
        // forever. Same honesty rule as the non-finite viewer
        // filter in `pass` and the non-finite ms drop in
        // `PacketTimings::record`. It is still noted, so order
        // tracking and recovery to a finite place work as usual.
        // Only an unchanged place can be bare, so a new or moved
        // entity (the ones described in full) answers here without
        // the nine-value finite scan below; that scan only decides
        // the unchanged case, where `inf == inf` would otherwise
        // pass the equality.
        if noted != Some(*at) {
            return false;
        }
        let finite = at.position.iter().chain(&at.velocity).all(|v| v.is_finite())
            && at.rotation.0.is_finite()
            && at.rotation.1.is_finite()
            && at.rotation.2.is_finite();
        if !finite {
            return false;
        }
        // Nobody can pair with it this pass, so the pairing scan
        // below cannot change the answer: with passengers `bare`
        // is false whatever the scan finds (it used to scan every
        // in-range viewer and consult `tracks` first), with no
        // viewers there is nobody to pair with (the common
        // production case of a dimension with items but no
        // players, where the scan still paid the tracking-range
        // lookup and its kind-string allocation every tick), and
        // a negative percent pairs nobody — `range` clamping it
        // to zero would still pair a viewer at the entity's exact
        // position (`0 <= 0`). A zero percent keeps that original
        // boundary. The entity is noted above either way.
        if has_passengers || self.viewers.is_empty() || self.percent < 0 {
            return true;
        }
        // Outside the viewers' expanded bounding box the entity
        // is farther than each viewer's own view distance along
        // x or z from that viewer, and the pairing radius below
        // is `min(range, view_blocks)`, so no viewer can pair with
        // it whatever the tracking range or percent: skip the
        // range lookup (its `templates()` length check and kind
        // comparison) and the viewer scan. Inside the box —
        // including exactly one view distance away, where pairing
        // is still possible — the scan below decides as before.
        if let Some((min_x, max_x, min_z, max_z)) = self.viewer_bounds {
            let (x, z) = (at.position[0], at.position[2]);
            if x < min_x || x > max_x || z < min_z || z > max_z {
                return true;
            }
        }
        // The tracker's `sees`, but for the chunk it also asks the
        // client to have.
        let range = self.range(kind);
        // Only a client within `range` along x can be within it: a
        // block more spares the rounding of the squares.
        let reach = f64::from(range) + 1.0;
        let (x, z) = (at.position[0], at.position[2]);
        // The pairing radius is `min(range, view_blocks)`: for
        // every viewer whose view covers the range it is the
        // range itself, so its square is a property of this
        // entity, not of the viewer. Squaring it once here spares
        // the `i32`-to-`f64` conversion and multiply the scan
        // used to redo for each such viewer of each unchanged
        // entity inside the bounds, every tick. The value is the
        // same `f64` the per-viewer form computed, and a viewer
        // with a shorter view still squares its own, so no
        // boundary moves and `tracks` is still consulted only
        // for a viewer inside the radius.
        let range_sq = f64::from(range) * f64::from(range);
        // Both window edges by binary search over the x-sorted
        // viewers: the `take_while` form rechecked the upper edge
        // for every viewer the scan visited (all of them, when
        // every in-range viewer tracks the entity). The slice is
        // the same window: `x - reach <= viewer x <= x + reach`.
        // A single viewer (the empty case returned above, and the
        // common one-player pass) is scanned directly instead:
        // the two binary searches would visit that one viewer up
        // to twice more before the `any` below visits it again,
        // for every unchanged entity inside the viewer bounds,
        // every tick. The direct scan runs the same `any` body,
        // whose `dx` prune settles the out-of-window case the
        // searches used to exclude, so no boundary moves and
        // `tracks` is still consulted only inside the radius.
        let window: &[BedrockIdleViewer] = if self.viewers.len() == 1 {
            &self.viewers
        } else {
            let from = self.viewers.partition_point(|v| v.position[0] < x - reach);
            let to = from
                + self.viewers[from..].partition_point(|v| v.position[0] <= x + reach);
            &self.viewers[from..to]
        };
        !window.iter().any(|v| {
            let radius_sq = if range <= v.view_blocks {
                range_sq
            } else {
                let view = f64::from(v.view_blocks);
                view * view
            };
            // `dx` alone past the radius settles it (`dz * dz`
            // cannot pull the sum back under `radius_sq`): a
            // short-view viewer inside the wider x window — the
            // window is sized by `range`, its radius by its view
            // — skips the `dz` load and square. `tracks` is
            // still consulted only inside the radius, as before.
            let dx = v.position[0] - x;
            let dx_sq = dx * dx;
            if dx_sq > radius_sq {
                return false;
            }
            let dz = v.position[1] - z;
            dx_sq + dz * dz <= radius_sq && !tracks(v.addr)
        })
    }

    /// The notes of this pass replace the last one's: the entities
    /// it did not note left, or tick again.
    pub fn finish(self) {
        let kept = self.kept;
        std::mem::swap(&mut kept.ids, &mut kept.next_ids);
        std::mem::swap(&mut kept.places, &mut kept.next_places);
        kept.pass = self.now;
    }
}

#[cfg(test)]
mod tests {
    use super::{level_event_except, level_event_exclude};
    use std::net::SocketAddr;

    const ACTING: Option<u32> = Some(7);

    #[test]
    fn included_event_ids_exclude_nobody() {
        // Every id `ServerLevel.levelEvent` broadcasts to the acting
        // player too; dropping one here would silently stop that
        // player seeing their own fill/bonemeal/portal-style effect.
        for id in [
            2015, 1500, 1501, 1503, 1505, 1026, 1027, 1029, 1030, 1045, 1052, 2019, 2020, 3000,
            3008,
        ] {
            assert_eq!(level_event_except(id, ACTING, false), None, "id {id}");
        }
    }

    #[test]
    fn other_event_ids_exclude_the_acting_player() {
        for id in [2001, 1009, 1031, 1502, 1504, 2009, 3009, 0, -1] {
            assert_eq!(level_event_except(id, ACTING, false), ACTING, "id {id}");
        }
    }

    #[test]
    fn collateral_break_excludes_nobody_even_for_excluded_ids() {
        // Later 2001 from `destroyBlock` with no player, after the
        // breaker's own `playerWillDestroy`: breaker must still get it.
        assert_eq!(level_event_except(2001, ACTING, true), None);
        assert_eq!(level_event_except(1009, ACTING, true), None);
    }

    #[test]
    fn no_acting_player_excludes_nobody() {
        assert_eq!(level_event_except(2001, None, false), None);
        assert_eq!(level_event_except(1500, None, false), None);
    }

    #[test]
    fn exclude_adapter_matches_broadcast_shape() {
        // Production shape: i64 event id, Option<SocketAddr> exclusion.
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        // Included id (composter fill): acting player stays in.
        assert_eq!(level_event_exclude(1500_i64, Some(addr), false), None);
        // Block-break particles+sound reach the breaker too on
        // Bedrock (no client-side break prediction).
        assert_eq!(level_event_exclude(2001_i64, Some(addr), false), None);
        // Collateral break and no acting player exclude nobody.
        assert_eq!(level_event_exclude(2001_i64, Some(addr), true), None);
        assert_eq!(level_event_exclude(2001_i64, None::<SocketAddr>, false), None);
        // Out-of-i32 ids are never included ids: exclude acting, and a
        // truncating cast must not alias one onto an included id
        // (2^32 + 1500 would truncate to 1500).
        assert_eq!(
            level_event_exclude((1_i64 << 32) + 1500, Some(addr), false),
            Some(addr)
        );
        assert_eq!(
            level_event_exclude((1_i64 << 32) + 1500, Some(addr), true),
            None
        );
    }

    #[test]
    fn exclude_adapter_harmonizes_bedrock_production_ids() {
        // Every id the production broadcast path emits today, with the
        // exclusion the Java rule intends for that effect. Wiring the
        // adapter in must not flip any of these.
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        // Included in both editions under the same number.
        for id in [1500_i64, 1052] {
            assert_eq!(level_event_exclude(id, Some(addr), false), None, "id {id}");
        }
        // Bedrock 2005 crop-growth sparkle is Java 1505 bonemeal:
        // the bonemealing player must stay in the broadcast.
        assert_eq!(level_event_exclude(2005, Some(addr), false), None);
        // Destroy, punch chips and cracking all reach the
        // breaker: they are server-initiated on Bedrock
        // (Mojang block-breaking doc; PocketMine broadcasts
        // to chunk viewers including the breaker).
        for id in [2001_i64, 2014, 3600, 3601, 3602] {
            assert_eq!(
                level_event_exclude(id, Some(addr), false),
                None,
                "id {id}"
            );
        }
        // Collateral destroy still reaches the breaker.
        assert_eq!(level_event_exclude(2001, Some(addr), true), None);
    }

    #[test]
    fn bedrock_packet_kind_names_inbound_ids() {
        assert_eq!(super::bedrock_packet_kind(0x90), "player_auth_input");
        assert_eq!(super::bedrock_packet_kind(0x1E), "inventory_transaction");
        assert_eq!(super::bedrock_packet_kind(0xC1), "request_network_settings");
        assert_eq!(super::bedrock_packet_kind(0x138), "serverbound_loading_screen");
        // Server-to-client and unlisted ids are not inbound kinds.
        assert_eq!(super::bedrock_packet_kind(0x0B), "unknown packet");
        assert_eq!(super::bedrock_packet_kind(u64::MAX), "unknown packet");
        // Every arm of the production dispatch
        // (`handle_game_packet_inner` in `src/server.rs`) is named:
        // a handled id missing here merges into "unknown packet", so
        // its burst/totals name no kind. Keep in step with the arms.
        for pid in [
            0xC1, 0x01, 0x08, 0x8A, 0x45, 0x71, 0x09, 0x13, 0x90, 0xB8, 0x4D, 0x65, 0x93, 0x1E,
            0x30, 0x1F, 0x2D, 0x21, 0x22, 0x2F, 0x24, 0x2C, 0x81, 0x73, 0xB9, 0x132, 0x23, 0x44,
            0x138,
        ] {
            assert_ne!(
                super::bedrock_packet_kind(pid),
                "unknown packet",
                "dispatch id {pid:#x} must be named"
            );
        }
        // The arms once missing from the table keep their own names,
        // distinct from each other and from the unknown bucket.
        assert_eq!(super::bedrock_packet_kind(0x8A), "emote");
        assert_eq!(super::bedrock_packet_kind(0x65), "modal_form_response");
        assert_eq!(super::bedrock_packet_kind(0x81), "client_cache_status");
        assert_eq!(super::bedrock_packet_kind(0x73), "network_stack_latency");
        assert_eq!(super::bedrock_packet_kind(0xB9), "request_permissions");
        assert_eq!(
            super::bedrock_packet_kind(0x132),
            "player_toggle_crafter_slot_request"
        );
        assert_eq!(super::bedrock_packet_kind(0x44), "map_info_request");
        // Client-to-server ids the dispatch drops are still fed to
        // `record` inbound, so each keeps its own kind: a burst of
        // one must not merge into "unknown packet" with malformed
        // headers. Ids are the `src/packets.rs` table values.
        for pid in [
            0x29, 0x40, 0x4B, 0x4E, 0x54, 0x5A, 0x5C, 0x5E, 0x5F, 0x61, 0x62, 0x63, 0x66, 0x6D,
            0x7D, 0x83, 0x84, 0x87, 0x88, 0x8B, 0x8C, 0x8D, 0x98, 0x9C, 0xAF, 0xB1, 0xB3, 0x133,
        ] {
            assert_ne!(
                super::bedrock_packet_kind(pid),
                "unknown packet",
                "dropped inbound id {pid:#x} must be named"
            );
        }
        // Purchase receipts are client-to-server only, and photo
        // transfer / lab table are sent by the client too (the
        // server also sends both): all three are in the
        // `src/packets.rs` table and dropped by dispatch, so they
        // must not merge into "unknown packet" either.
        assert_eq!(super::bedrock_packet_kind(0x5C), "purchase_receipt");
        assert_eq!(super::bedrock_packet_kind(0x63), "photo_transfer");
        assert_eq!(super::bedrock_packet_kind(0x6D), "lab_table");
        // SimpleEvent is client-to-server (the client sends it when
        // flipping the commands/world-template switch in settings;
        // Mojang protocol docs, id 64): in the `src/packets.rs`
        // table and dropped by dispatch, so it must name its kind
        // instead of merging into "unknown packet".
        assert_eq!(super::bedrock_packet_kind(0x40), "simple_event");
        // ShowCredits is bidirectional: the server sends Start
        // (leaving the End), the client answers with the same
        // packet and Finished. It is in the `src/packets.rs`
        // table (`PK_SHOW_CREDITS`) and dropped by dispatch, so
        // the client's Finished answer — or a flood of it — must
        // name its kind instead of merging into "unknown packet".
        assert_eq!(super::bedrock_packet_kind(0x4B), "show_credits");
        assert_eq!(super::bedrock_packet_kind(0xAF), "sub_chunk_request");
        assert_eq!(super::bedrock_packet_kind(0x61), "book_edit");
        assert_eq!(
            super::bedrock_packet_kind(0x133),
            "set_player_inventory_options"
        );
        // The client sends its equipped-emote list inbound (the
        // server relays it on; sync is still owed in dispatch),
        // and a packet-violation warning when it detects a
        // malformed packet from the server: both are in the
        // `src/packets.rs` table and dropped by dispatch, so a
        // burst of either must name its kind, not "unknown".
        assert_eq!(super::bedrock_packet_kind(0x98), "emote_list");
        assert_eq!(
            super::bedrock_packet_kind(0x9C),
            "packet_violation_warning"
        );
        // SetActorLink is sent by both client and server (Mojang
        // protocol docs), and AnvilDamage is sent by the client
        // requesting an anvil be damaged after use: both are in
        // the `src/packets.rs` table and dropped by dispatch, so
        // a burst of either must name its kind instead of merging
        // into "unknown packet" with malformed headers.
        assert_eq!(super::bedrock_packet_kind(0x29), "set_actor_link");
        assert_eq!(super::bedrock_packet_kind(0x8D), "anvil_damage");
        // Rider jump is sent by the client in legacy
        // client-authoritative movement (releasing jump on a
        // horse), and tick sync is sent by both sides with the
        // client first: both arrive inbound and are dropped by
        // dispatch, so each must name its kind instead of
        // merging into "unknown packet" with malformed headers.
        assert_eq!(super::bedrock_packet_kind(0x14), "rider_jump");
        assert_eq!(super::bedrock_packet_kind(0x17), "tick_sync");
    }

    #[test]
    fn packet_timings_name_a_short_packet_burst_and_reset() {
        let a: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let b: SocketAddr = "127.0.0.1:19133".parse().unwrap();
        let mut t = super::PacketTimings::new(50.0);
        // 20 short auth-input packets from a (60 ms) + 2 from b:
        // individually under the threshold, together a slow step.
        for _ in 0..20 {
            t.record(0x90, a, 3.0);
        }
        for _ in 0..2 {
            t.record(0x90, b, 3.0);
        }
        // One slow packet: counted in totals, excluded from the
        // burst, but noted on its own (packet handling runs
        // outside the caller's slow-tick test, so this note is the
        // only output a lone slow packet ever gets).
        t.record(0x1E, a, 80.0);
        // Broken instrumentation is dropped, not clamped.
        t.record(0x90, a, f32::NAN);
        t.record(0x90, a, -1.0);
        assert_eq!(
            t.totals(),
            &[("player_auth_input", 22, 66.0), ("inventory_transaction", 1, 80.0)]
        );
        let notes = t.take_burst_notes();
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(
            notes[0].contains("slow: inventory_transaction packet from 127.0.0.1:19132 took 80.0ms"),
            "{}",
            notes[0]
        );
        assert!(notes[1].contains("22x player_auth_input"), "{}", notes[1]);
        assert!(notes[1].contains("top 127.0.0.1:19132 20x"), "{}", notes[1]);
        // Fresh step: no note repeats; totals survive until reset.
        assert!(t.take_burst_notes().is_empty());
        t.reset();
        assert!(t.totals().is_empty());
        // A lone slow packet with no burst still notes (and a
        // second one from the same sender groups into one note);
        // reset drops a pending slow note.
        t.record(0x90, a, 60.0);
        t.record(0x90, a, 90.0);
        let notes = t.take_burst_notes();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].contains("slow: 2x player_auth_input packets from 127.0.0.1:19132 150.0ms total, slowest 90.0ms"),
            "{}",
            notes[0]
        );
        t.record(0x90, a, 60.0);
        t.reset();
        assert!(t.take_burst_notes().is_empty());
    }

    #[test]
    fn packet_timings_slow_notes_keep_capacity_across_steps() {
        // `take_burst_notes` used to `mem::take` the slow groups,
        // dropping their allocation on every slow step so the
        // next one regrew it from zero. The capacity must survive
        // the take (emptied, not freed), and the notes themselves
        // — slow first, then bursts — must not change.
        let a: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let b: SocketAddr = "127.0.0.1:19133".parse().unwrap();
        let c: SocketAddr = "127.0.0.1:19134".parse().unwrap();
        let mut t = super::PacketTimings::new(50.0);
        t.record(0x90, a, 60.0);
        t.record(0x90, b, 70.0);
        t.record(0x1E, c, 80.0);
        let capacity = t.slow.capacity();
        assert!(capacity >= 3, "slow groups allocated: {capacity}");
        let notes = t.take_burst_notes();
        assert_eq!(notes.len(), 3, "{notes:?}");
        assert!(t.slow.is_empty());
        assert_eq!(t.slow.capacity(), capacity, "capacity kept across the take");
        // Next step reuses it: a grouped slow note, then a burst
        // note after it, in the original order.
        t.record(0x90, a, 60.0);
        t.record(0x90, a, 90.0);
        for _ in 0..20 {
            t.record(0x13, b, 3.0);
        }
        let notes = t.take_burst_notes();
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(
            notes[0].contains("slow: 2x player_auth_input packets from 127.0.0.1:19132"),
            "{}",
            notes[0]
        );
        assert!(notes[1].contains("20x move_player"), "{}", notes[1]);
        assert_eq!(t.slow.capacity(), capacity);
    }

    #[test]
    fn packet_timings_threshold_boundary_slow_or_burst_not_both() {
        // `record` no longer feeds a slow packet to the burst
        // core at all (it dropped it on entry anyway): exactly
        // at the threshold a packet is noted slow and forms no
        // burst, while packets just under it still feed the
        // core and burst when they add up to the threshold.
        let a: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let mut t = super::PacketTimings::new(50.0);
        t.record(0x90, a, 50.0);
        let notes = t.take_burst_notes();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("slow: player_auth_input"), "{}", notes[0]);
        t.record(0x90, a, 25.0);
        t.record(0x90, a, 25.0);
        let notes = t.take_burst_notes();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("burst: 2x player_auth_input"), "{}", notes[0]);
        // Totals counted every packet, slow and short alike.
        assert_eq!(t.totals(), &[("player_auth_input", 3, 100.0)]);
    }

    #[test]
    fn packet_timings_slow_group_cache_keeps_grouping_and_order() {
        // `record` caches the slow group the last slow packet
        // landed in, so consecutive repeats of one kind+sender
        // skip the linear group search. The cache must never
        // merge distinct groups or move a note: interleaved
        // senders, repeats that hit the cache, a new group
        // created after repeats, and the first groups of the
        // next step (after `take_burst_notes` emptied `slow`
        // and reset the cached index) all keep the grouping,
        // counts, totals, slowest, and first-seen order the
        // plain search produced.
        let a: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let b: SocketAddr = "127.0.0.1:19133".parse().unwrap();
        let c: SocketAddr = "127.0.0.1:19134".parse().unwrap();
        let mut t = super::PacketTimings::new(50.0);
        // a, b, then a again (cache miss, search), a once more
        // (cache hit), b, then c created after the repeats and
        // repeated (hit), finally a again (miss, search).
        for (who, ms) in [
            (a, 60.0),
            (b, 70.0),
            (a, 90.0),
            (a, 50.0),
            (b, 80.0),
            (c, 100.0),
            (c, 100.0),
            (a, 60.0),
        ] {
            t.record(0x90, who, ms);
        }
        assert_eq!(t.totals(), &[("player_auth_input", 8, 610.0)]);
        assert_eq!(
            t.take_burst_notes(),
            [
                "slow: 4x player_auth_input packets from 127.0.0.1:19132 \
                 260.0ms total, slowest 90.0ms",
                "slow: 2x player_auth_input packets from 127.0.0.1:19133 \
                 150.0ms total, slowest 80.0ms",
                "slow: 2x player_auth_input packets from 127.0.0.1:19134 \
                 200.0ms total, slowest 100.0ms",
            ]
        );
        // Next step: b's group is created first this time and
        // repeated, then a's; the emptied cache must not merge
        // b into the group that sat at its index last step.
        t.record(0x90, b, 60.0);
        t.record(0x90, b, 90.0);
        t.record(0x90, a, 70.0);
        assert_eq!(
            t.take_burst_notes(),
            [
                "slow: 2x player_auth_input packets from 127.0.0.1:19133 \
                 150.0ms total, slowest 90.0ms",
                "slow: player_auth_input packet from 127.0.0.1:19132 took 70.0ms",
            ]
        );
        // After `reset` the same holds, and totals start over.
        t.reset();
        t.record(0x90, a, 60.0);
        t.record(0x90, a, 60.0);
        assert_eq!(t.totals(), &[("player_auth_input", 2, 120.0)]);
        assert_eq!(
            t.take_burst_notes(),
            ["slow: 2x player_auth_input packets from 127.0.0.1:19132 \
              120.0ms total, slowest 60.0ms"]
        );
    }

    fn idle_place(x: f64) -> super::IdlePlace {
        super::IdlePlace {
            position: [x, 64.0, 0.0],
            rotation: (0.0, 0.0, 0.0),
            on_ground: true,
            velocity: [0.0; 3],
        }
    }

    /// One Bedrock pass `now` over `entities` (id, type, place) in
    /// dimension 0, each answered with whether the viewer at an
    /// address tracks it; what each could be described as. Viewers:
    /// one at the origin, one 400 blocks away, both seeing 10
    /// chunks — the Velors original's test setup, harmonized.
    fn idle_pass(
        states: &mut super::BedrockIdleStates,
        now: u64,
        entities: &[(i64, &str, super::IdlePlace)],
        tracks: impl Fn(i64, SocketAddr) -> bool,
    ) -> Vec<bool> {
        let near: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let far: SocketAddr = "127.0.0.1:19133".parse().unwrap();
        let viewers = vec![
            super::BedrockIdleViewer { addr: far, position: [400.0, 0.0], view_blocks: 160 },
            super::BedrockIdleViewer { addr: near, position: [0.0, 0.0], view_blocks: 160 },
        ];
        let mut pass = states.pass(0, now, viewers, 100);
        let bare = entities
            .iter()
            .map(|(id, kind, at)| pass.bare(*id, kind, at, false, |addr, id| tracks(id, addr)))
            .collect();
        pass.finish();
        bare
    }

    #[test]
    fn bedrock_idle_bare_until_pairing_move_or_gap() {
        let near: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let far: SocketAddr = "127.0.0.1:19133".parse().unwrap();
        let mut states = super::BedrockIdleStates::default();
        let cow = |at| [(7, "minecraft:cow", at)];
        let at = idle_place(100.0);
        // First pass describes it in full.
        assert_eq!(idle_pass(&mut states, 5, &cow(at), |_, _| true), [false]);
        // Tracked by the viewer in range; the far one can't pair.
        let tracked = |_, addr| addr == near;
        assert_eq!(idle_pass(&mut states, 6, &cow(at), tracked), [true]);
        // The viewer in range doesn't track it yet: it could pair.
        assert_eq!(idle_pass(&mut states, 7, &cow(at), |_, _| false), [false]);
        // 100 blocks is past an item's 6 chunks: nobody could pair.
        let item = [(7, "minecraft:item", at)];
        assert_eq!(idle_pass(&mut states, 8, &item, |_, _| false), [true]);
        // It moved.
        assert_eq!(idle_pass(&mut states, 9, &cow(idle_place(100.5)), tracked), [false]);
        // A pass went by without it (tick gap).
        assert_eq!(idle_pass(&mut states, 11, &cow(idle_place(100.5)), tracked), [false]);
        // The far viewer is in range of a cow next to it.
        let far_cow = [(7, "minecraft:cow", idle_place(300.0))];
        idle_pass(&mut states, 12, &far_cow, |_, _| true);
        assert_eq!(idle_pass(&mut states, 13, &far_cow, |_, addr| addr == near), [false]);
        assert_eq!(idle_pass(&mut states, 14, &far_cow, |_, addr| addr == far), [true]);
        // Passengers always describe in full, even unchanged.
        let mut pass = states.pass(0, 15, Vec::new(), 100);
        assert!(!pass.bare(7, "minecraft:cow", &idle_place(300.0), true, |_, _| true));
        pass.finish();
        // Another dimension has its own notes: first pass there is full.
        let mut pass = states.pass(1, 16, Vec::new(), 100);
        assert!(!pass.bare(7, "minecraft:cow", &idle_place(300.0), false, |_, _| true));
        pass.finish();
    }

    #[test]
    fn bedrock_idle_negative_view_or_percent_pairs_nobody() {
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let viewer = |view_blocks| {
            vec![super::BedrockIdleViewer { addr, position: [0.0, 0.0], view_blocks }]
        };
        let mut states = super::BedrockIdleStates::default();
        let at = idle_place(10.0);
        // Note it, then: a viewer 10 blocks away who does not track
        // it, but whose view distance is negative, cannot pair.
        let mut pass = states.pass(0, 1, Vec::new(), 100);
        assert!(!pass.bare(7, "minecraft:cow", &at, false, |_, _| false));
        pass.finish();
        let mut pass = states.pass(0, 2, viewer(-160), 100);
        assert!(pass.bare(7, "minecraft:cow", &at, false, |_, _| false));
        pass.finish();
        // A negative broadcast percent scales the range to zero.
        let mut pass = states.pass(0, 3, viewer(160), -100);
        assert!(pass.bare(7, "minecraft:cow", &at, false, |_, _| false));
        pass.finish();
        // An extreme percent saturates instead of overflowing; the
        // in-view untracked viewer still pairs, so not bare.
        let mut pass = states.pass(0, 4, viewer(160), i32::MAX);
        assert!(!pass.bare(7, "minecraft:cow", &at, false, |_, _| false));
        pass.finish();
    }

    #[test]
    fn bedrock_idle_negative_view_or_percent_pairs_nobody_at_exact_position() {
        // Clamping a negative view/percent to a zero range still
        // paired a viewer standing exactly on the entity
        // (`0 <= 0`), so an unchanged item at that viewer's feet
        // was described in full every tick despite the negative
        // input meaning "sees/pairs nobody".
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let viewer = |view_blocks| {
            vec![super::BedrockIdleViewer { addr, position: [0.0, 0.0], view_blocks }]
        };
        let mut states = super::BedrockIdleStates::default();
        let at = idle_place(0.0);
        let mut pass = states.pass(0, 1, Vec::new(), 100);
        assert!(!pass.bare(7, "minecraft:cow", &at, false, |_, _| false));
        pass.finish();
        // Negative view distance, exactly on the cow, untracked.
        let mut pass = states.pass(0, 2, viewer(-160), 100);
        assert!(pass.bare(7, "minecraft:cow", &at, false, |_, _| false));
        pass.finish();
        // Negative broadcast percent, same spot, untracked.
        let mut pass = states.pass(0, 3, viewer(160), -100);
        assert!(pass.bare(7, "minecraft:cow", &at, false, |_, _| false));
        pass.finish();
        // Zero is not negative: the original zero-range boundary
        // still pairs at the exact position, for both inputs.
        let mut pass = states.pass(0, 4, viewer(0), 100);
        assert!(!pass.bare(7, "minecraft:cow", &at, false, |_, _| false));
        pass.finish();
        let mut pass = states.pass(0, 5, viewer(160), 0);
        assert!(!pass.bare(7, "minecraft:cow", &at, false, |_, _| false));
        pass.finish();
    }

    #[test]
    fn bedrock_idle_non_finite_place_never_bare() {
        let mut states = super::BedrockIdleStates::default();
        // Two consecutive passes at the same place, no viewers:
        // the second is bare only if the place may be bare at all.
        let twice = |states: &mut super::BedrockIdleStates, now: u64, at| {
            let mut bare = [true; 2];
            for (i, tick) in [now, now + 1].into_iter().enumerate() {
                let mut pass = states.pass(0, tick, Vec::new(), 100);
                bare[i] = pass.bare(7, "minecraft:item", &at, false, |_, _| true);
                pass.finish();
            }
            bare
        };
        // `inf == inf` passes the noted-place equality and the
        // viewer scan is vacuous at infinite x, so without the
        // finite gate the second pass would wrongly be bare.
        let mut at = idle_place(f64::INFINITY);
        assert_eq!(twice(&mut states, 1, at), [false, false]);
        // Infinite velocity / rotation at a finite position too.
        at = idle_place(10.0);
        at.velocity = [f64::NEG_INFINITY, 0.0, 0.0];
        assert_eq!(twice(&mut states, 3, at), [false, false]);
        at = idle_place(10.0);
        at.rotation = (f32::INFINITY, 0.0, 0.0);
        assert_eq!(twice(&mut states, 5, at), [false, false]);
        // Recovery: back at a finite place it is described in
        // full once (the place changed), then bare as usual.
        assert_eq!(twice(&mut states, 7, idle_place(10.0)), [false, true]);
    }

    #[test]
    fn bedrock_idle_notes_found_in_last_pass_order() {
        let mut states = super::BedrockIdleStates::default();
        let item = |id: i64| (id, "minecraft:item", idle_place(1000.0 + id as f64));
        let all = |ids: &[i64]| ids.iter().map(|&id| item(id)).collect::<Vec<_>>();
        idle_pass(&mut states, 1, &all(&(1..=20).collect::<Vec<_>>()), |_, _| false);
        // 2 to 4 left, 30 joined in the middle, 12 to 14 left.
        let ids = [1, 5, 6, 30, 7, 8, 9, 10, 11, 15, 16, 17, 18, 19, 20];
        let bare = idle_pass(&mut states, 2, &all(&ids), |_, _| false);
        let full: Vec<i64> = ids
            .iter()
            .zip(&bare)
            .filter(|(_, b)| !**b)
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(full, [30]);
    }

    #[test]
    fn bedrock_idle_survivors_bare_after_a_pile_left() {
        // Items leave in piles (same-tick despawn of a stack
        // dropped together, pickup, merge): with the original
        // look-ahead of 4, four removals in a row hid every
        // survivor after them — the cursor never advanced past
        // the removed notes — so every unchanged item in the
        // dimension was described in full that tick.
        let mut states = super::BedrockIdleStates::default();
        let item = |id: i64| (id, "minecraft:item", idle_place(1000.0 + id as f64));
        let all = |ids: &[i64]| ids.iter().map(|&id| item(id)).collect::<Vec<_>>();
        idle_pass(&mut states, 1, &all(&(1..=20).collect::<Vec<_>>()), |_, _| false);
        // 2 to 11 left together; the survivors did not move and
        // no viewer is in range, so every one is bare.
        let ids: Vec<i64> = std::iter::once(1).chain(12..=20).collect();
        assert_eq!(
            idle_pass(&mut states, 2, &all(&ids), |_, _| false),
            vec![true; ids.len()]
        );
        // Past the look-ahead window a survivor is still
        // described in full once (always right), then bare on
        // the next pass, whose notes are its own order.
        let mut states = super::BedrockIdleStates::default();
        idle_pass(&mut states, 1, &all(&(1..=80).collect::<Vec<_>>()), |_, _| false);
        let ids: Vec<i64> = std::iter::once(1).chain(70..=80).collect();
        let bare = idle_pass(&mut states, 2, &all(&ids), |_, _| false);
        assert!(bare[0], "the survivor before the pile is bare");
        assert!(
            bare[1..].iter().all(|b| !b),
            "survivors past the window describe in full once: {bare:?}"
        );
        assert_eq!(
            idle_pass(&mut states, 3, &all(&ids), |_, _| false),
            vec![true; ids.len()]
        );
    }

    #[test]
    fn bedrock_idle_passengers_skip_the_pairing_scan_but_still_note() {
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let viewer = || {
            vec![super::BedrockIdleViewer {
                addr,
                position: [0.0, 0.0],
                view_blocks: 160,
            }]
        };
        let mut states = super::BedrockIdleStates::default();
        let at = idle_place(10.0);
        // Note the cow at this place.
        let mut pass = states.pass(0, 1, viewer(), 100);
        assert!(!pass.bare(7, "minecraft:cow", &at, false, |_, _| true));
        pass.finish();
        // Unchanged and in the viewer's range, but carrying
        // passengers: never bare, and the pairing scan must not
        // run at all — its answer cannot change `bare`, so
        // consulting `tracks` is wasted work every tick.
        let consulted = std::cell::Cell::new(0);
        let mut pass = states.pass(0, 2, viewer(), 100);
        assert!(!pass.bare(7, "minecraft:cow", &at, true, |_, _| {
            consulted.set(consulted.get() + 1);
            false
        }));
        pass.finish();
        assert_eq!(consulted.get(), 0);
        // It was still noted: without passengers the next pass is
        // bare when the in-range viewer tracks it, and the scan
        // does run then (the viewer is consulted).
        let mut pass = states.pass(0, 3, viewer(), 100);
        assert!(pass.bare(7, "minecraft:cow", &at, false, |_, _| {
            consulted.set(consulted.get() + 1);
            true
        }));
        pass.finish();
        assert_eq!(consulted.get(), 1);
        // No viewers at all: unchanged is bare (nobody can pair),
        // the other production case the early exit covers.
        let mut pass = states.pass(0, 4, Vec::new(), 100);
        assert!(pass.bare(7, "minecraft:cow", &at, false, |_, _| false));
        pass.finish();
    }

    #[test]
    fn bedrock_idle_range_cache_revalidates_percent_and_kind_across_passes() {
        // The scaled-range cache now lives in the dimension's kept
        // state, across passes (a per-pass cache allocated a kind
        // `String` and re-ran the settings binary search on the
        // first unchanged entity of every tick). It must still
        // revalidate its inputs: a range cached under one percent
        // or kind must never answer for another.
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let viewer = || {
            vec![super::BedrockIdleViewer {
                addr,
                position: [0.0, 0.0],
                view_blocks: 160,
            }]
        };
        let mut states = super::BedrockIdleStates::default();
        // 100 blocks from the untracked viewer: inside a cow's
        // 160-block range at 100%, outside it at 10% (16 blocks)
        // and outside an item's 96-block range at 100%.
        let at = idle_place(100.0);
        let mut bare = |states: &mut super::BedrockIdleStates, now, kind, percent| {
            let mut pass = states.pass(0, now, viewer(), percent);
            let bare = pass.bare(7, kind, &at, false, |_, _| false);
            pass.finish();
            bare
        };
        // First pass notes it in full; the second is the cache hit
        // that must still pair the in-range untracked viewer.
        assert!(!bare(&mut states, 1, "minecraft:cow", 100));
        assert!(!bare(&mut states, 2, "minecraft:cow", 100));
        // Percent dropped: the cached 160 must not answer for 10%.
        assert!(bare(&mut states, 3, "minecraft:cow", 10));
        // Percent back up, then kind changes at the same percent:
        // the cow's 160 must not answer for the item's 96, nor
        // the item's range for the cow again.
        assert!(!bare(&mut states, 4, "minecraft:cow", 100));
        assert!(bare(&mut states, 5, "minecraft:item", 100));
        assert!(!bare(&mut states, 6, "minecraft:cow", 100));
    }

    #[test]
    fn bedrock_idle_outside_viewer_bounds_bare_boundary_still_pairs() {
        // The pass precomputes the viewers' bounding box expanded
        // by each viewer's own view distance, and an unchanged
        // entity outside it is bare without the range lookup or
        // viewer scan. That shortcut must not move any boundary:
        // exactly one view distance away an untracked viewer
        // still pairs, one block farther it cannot, the z side
        // behaves like the x side, a zero view distance still
        // pairs at the exact position, and a short-view viewer
        // does not shrink the box inside a long-view viewer's
        // reach.
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let far_addr: SocketAddr = "127.0.0.1:19133".parse().unwrap();
        let mut states = super::BedrockIdleStates::default();
        // One untracked viewer at the origin; each place is noted
        // in full on its first pass, then answered on the second.
        let bare = |states: &mut super::BedrockIdleStates, now, at, view_blocks| {
            let viewers = vec![super::BedrockIdleViewer {
                addr,
                position: [0.0, 0.0],
                view_blocks,
            }];
            let mut pass = states.pass(0, now, viewers, 100);
            let bare = pass.bare(7, "minecraft:cow", &at, false, |_, _| false);
            pass.finish();
            bare
        };
        // Far along x: outside the box, bare.
        assert!(!bare(&mut states, 1, idle_place(1000.0), 160));
        assert!(bare(&mut states, 2, idle_place(1000.0), 160));
        // Exactly one view distance (a cow's range too): pairs.
        assert!(!bare(&mut states, 3, idle_place(160.0), 160));
        assert!(!bare(&mut states, 4, idle_place(160.0), 160));
        // One block farther: nobody can pair, bare.
        assert!(!bare(&mut states, 5, idle_place(161.0), 160));
        assert!(bare(&mut states, 6, idle_place(161.0), 160));
        // Far along z with x aligned, then the z boundary itself.
        let mut at = idle_place(0.0);
        at.position[2] = 1000.0;
        assert!(!bare(&mut states, 7, at, 160));
        assert!(bare(&mut states, 8, at, 160));
        at.position[2] = 160.0;
        assert!(!bare(&mut states, 9, at, 160));
        assert!(!bare(&mut states, 10, at, 160));
        // Zero view distance at the exact position still pairs:
        // the box expands by one block, so this stays on the scan.
        assert!(!bare(&mut states, 11, idle_place(0.0), 0));
        assert!(!bare(&mut states, 12, idle_place(0.0), 0));
        // Each viewer expands the box by its own view distance:
        // a zero-view viewer far west must not shrink the box so
        // the cow 150 blocks east of the 160-view viewer at the
        // origin falls outside it and goes bare while that
        // viewer is untracked and in pairing range.
        let viewers = || {
            vec![
                super::BedrockIdleViewer { addr, position: [0.0, 0.0], view_blocks: 160 },
                super::BedrockIdleViewer {
                    addr: far_addr,
                    position: [-1000.0, 0.0],
                    view_blocks: 0,
                },
            ]
        };
        let mut pass = states.pass(0, 13, viewers(), 100);
        assert!(!pass.bare(7, "minecraft:cow", &idle_place(150.0), false, |_, _| false));
        pass.finish();
        let mut pass = states.pass(0, 14, viewers(), 100);
        assert!(!pass.bare(7, "minecraft:cow", &idle_place(150.0), false, |_, _| false));
        pass.finish();
    }

    #[test]
    fn bedrock_idle_equal_x_viewers_and_repeated_range_lookup_in_one_pass() {
        // The viewer sort is unstable and the template count is
        // resolved once per pass: neither may change an answer.
        // Three viewers share x = 0 (only the middle one's z puts
        // it in pairing range of the cows), handed over in a
        // different order each pass, and two unchanged cows in
        // one pass both need the range — the second reuses the
        // pass's template snapshot and the kept range cache.
        let a: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let b: SocketAddr = "127.0.0.1:19133".parse().unwrap();
        let c: SocketAddr = "127.0.0.1:19134".parse().unwrap();
        let v = |addr, z| super::BedrockIdleViewer {
            addr,
            position: [0.0, z],
            view_blocks: 160,
        };
        let cows = [(7, idle_place(100.0)), (8, idle_place(150.0)), (9, idle_place(1000.0))];
        let mut states = super::BedrockIdleStates::default();
        let run = |states: &mut super::BedrockIdleStates,
                   now,
                   viewers,
                   tracks: &dyn Fn(SocketAddr) -> bool| {
            let mut pass = states.pass(0, now, viewers, 100);
            let bare: Vec<bool> = cows
                .iter()
                .map(|(id, at)| pass.bare(*id, "minecraft:cow", at, false, |addr, _| tracks(addr)))
                .collect();
            pass.finish();
            bare
        };
        // First pass notes all three in full.
        assert_eq!(
            run(&mut states, 1, vec![v(b, 500.0), v(a, 0.0), v(c, -500.0)], &|_| true),
            [false, false, false]
        );
        // The in-range viewer does not track them: both near cows
        // pair (100 and 150 blocks, inside the 160 range) however
        // the equal-x viewers were ordered, and the far cow is
        // outside the viewer bounds and bare.
        assert_eq!(
            run(&mut states, 2, vec![v(c, -500.0), v(b, 500.0), v(a, 0.0)], &|addr| addr != a),
            [false, false, true]
        );
        // Tracked by the in-range viewer: all bare, same answers
        // on the repeated in-pass range lookups.
        assert_eq!(
            run(&mut states, 3, vec![v(a, 0.0), v(c, -500.0), v(b, 500.0)], &|_| true),
            [true, true, true]
        );
    }

    #[test]
    fn bedrock_idle_new_moved_and_non_finite_still_note_for_next_pass() {
        // Guards the slice-scan `noted` and the finite scan moving
        // behind the unchanged check: a new entity's miss must not
        // advance the cursor past the survivors after it, a moved
        // entity answers full without the finite scan but is
        // still noted at its new place, and an unchanged
        // non-finite place (`inf == inf`) is still never bare.
        let mut states = super::BedrockIdleStates::default();
        let item = |id: i64, x: f64| (id, "minecraft:item", idle_place(x));
        // Items far from both viewers: bareness turns only on
        // noted/moved/non-finite here.
        let first = [item(1, 1000.0), item(2, 1001.0), item(3, 1002.0)];
        assert_eq!(
            idle_pass(&mut states, 1, &first, |_, _| false),
            [false, false, false]
        );
        // New 9 first (miss), 1 unchanged, 2 moved, 3 unchanged,
        // 4 new at a non-finite place.
        let second = [
            item(9, 1009.0),
            item(1, 1000.0),
            item(2, 1001.5),
            item(3, 1002.0),
            item(4, f64::INFINITY),
        ];
        assert_eq!(
            idle_pass(&mut states, 2, &second, |_, _| false),
            [false, true, false, true, false]
        );
        // Same again: the new and moved ones were noted, so they
        // are bare now; the non-finite one never is.
        assert_eq!(
            idle_pass(&mut states, 3, &second, |_, _| false),
            [true, true, true, true, false]
        );
    }

    #[test]
    fn bedrock_idle_hoisted_radius_square_keeps_both_boundaries() {
        // The scan squares the tracking range once per entity
        // and reuses it for every viewer whose view covers the
        // range; a viewer with a shorter view squares its own.
        // Both branches must keep the exact pairing boundary,
        // and `tracks` must still be consulted only for a
        // viewer inside the radius. One untracked viewer at the
        // origin; entities are noted in full on the first pass
        // and answered on the second.
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let run = |view_blocks: i32, entities: &[(i64, &str, f64)]| {
            let consulted = std::cell::Cell::new(0);
            let mut states = super::BedrockIdleStates::default();
            let mut bare = Vec::new();
            for now in [1, 2] {
                let viewers = vec![super::BedrockIdleViewer {
                    addr,
                    position: [0.0, 0.0],
                    view_blocks,
                }];
                let mut pass = states.pass(0, now, viewers, 100);
                bare = entities
                    .iter()
                    .map(|(id, kind, x)| {
                        pass.bare(*id, kind, &idle_place(*x), false, |_, _| {
                            consulted.set(consulted.get() + 1);
                            false
                        })
                    })
                    .collect();
                pass.finish();
            }
            (bare, consulted.get())
        };
        // Range inside the view (an item's 96 blocks, view 160):
        // exactly 96 away pairs, 97 does not, and only the
        // pairing viewer is consulted.
        let (bare, consulted) = run(
            160,
            &[(1, "minecraft:item", 96.0), (2, "minecraft:item", 97.0)],
        );
        assert_eq!(bare, [false, true]);
        assert_eq!(consulted, 1);
        // View inside the range (a cow's 160 blocks, view 100):
        // exactly 100 away pairs on the view's own square, 101
        // does not; an item in the same pass still pairs at its
        // 96, which the view covers. Two consultations, for the
        // two pairing entities only.
        let (bare, consulted) = run(
            100,
            &[
                (1, "minecraft:cow", 100.0),
                (2, "minecraft:cow", 101.0),
                (3, "minecraft:item", 96.0),
            ],
        );
        assert_eq!(bare, [false, true, false]);
        assert_eq!(consulted, 2);
    }

    #[test]
    fn bedrock_idle_tight_viewer_bounds_keep_pairing_boundaries() {
        // The bounding box is each viewer's position expanded by
        // its own view distance, not the extreme positions
        // expanded by the largest view distance: with a zero-view
        // viewer at the origin and a 160-view viewer 1000 blocks
        // east, a cow 100 blocks west of the origin is outside
        // the tight box (min x = -1) and bare with nobody
        // consulted, where the largest-view expansion (min
        // x = -161) put it inside and paid the range lookup and
        // viewer scan every tick. The tighter box must not move
        // any pairing boundary: the zero-view viewer still pairs
        // at its exact position, the long-view viewer still
        // pairs exactly 160 blocks away and not 161, and the z
        // side tightens the same way.
        let a: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let b: SocketAddr = "127.0.0.1:19133".parse().unwrap();
        let consulted = std::cell::Cell::new(0);
        let mut states = super::BedrockIdleStates::default();
        let run = |states: &mut super::BedrockIdleStates,
                   now,
                   at: super::IdlePlace,
                   viewers: Vec<super::BedrockIdleViewer>| {
            let mut pass = states.pass(0, now, viewers, 100);
            let bare = pass.bare(7, "minecraft:cow", &at, false, |_, _| {
                consulted.set(consulted.get() + 1);
                false
            });
            pass.finish();
            bare
        };
        let east = || {
            vec![
                super::BedrockIdleViewer { addr: a, position: [0.0, 0.0], view_blocks: 0 },
                super::BedrockIdleViewer {
                    addr: b,
                    position: [1000.0, 0.0],
                    view_blocks: 160,
                },
            ]
        };
        // West slack band: noted in full, then bare, and the
        // pairing scan never consulted anybody.
        assert!(!run(&mut states, 1, idle_place(-100.0), east()));
        assert!(run(&mut states, 2, idle_place(-100.0), east()));
        assert_eq!(consulted.get(), 0);
        // The zero-view viewer's exact position still pairs.
        assert!(!run(&mut states, 3, idle_place(0.0), east()));
        assert!(!run(&mut states, 4, idle_place(0.0), east()));
        // Exactly the long view (and the cow's range) from the
        // eastern viewer pairs; one block farther is bare.
        assert!(!run(&mut states, 5, idle_place(840.0), east()));
        assert!(!run(&mut states, 6, idle_place(840.0), east()));
        assert!(!run(&mut states, 7, idle_place(839.0), east()));
        assert!(run(&mut states, 8, idle_place(839.0), east()));
        // Same slack band on the z side.
        let north = || {
            vec![
                super::BedrockIdleViewer { addr: a, position: [0.0, 0.0], view_blocks: 0 },
                super::BedrockIdleViewer {
                    addr: b,
                    position: [0.0, 1000.0],
                    view_blocks: 160,
                },
            ]
        };
        let mut at = idle_place(0.0);
        at.position[2] = -100.0;
        assert!(!run(&mut states, 9, at, north()));
        assert!(run(&mut states, 10, at, north()));
    }

    #[test]
    fn bedrock_idle_scan_window_and_dx_pruning_keep_boundaries() {
        // The viewer scan now slices its x window with a second
        // `partition_point` instead of a per-viewer `take_while`
        // check, and a viewer whose `dx` alone is past its
        // radius is pruned before the `dz` square. Neither may
        // move a pairing boundary or consult `tracks` for a
        // viewer outside its radius. One cow at the origin
        // (range 160), noted in full on the first pass and
        // answered on the second; every viewer below keeps the
        // cow inside the pass's viewer bounds, so the scan —
        // not the bounds shortcut — decides.
        let run = |view_blocks: i32, positions: &[(f64, f64)], tracks: bool| {
            let consulted = std::cell::Cell::new(0);
            let mut states = super::BedrockIdleStates::default();
            let mut bare = false;
            for now in [1, 2] {
                let viewers = positions
                    .iter()
                    .enumerate()
                    .map(|(i, &(x, z))| super::BedrockIdleViewer {
                        addr: format!("127.0.0.1:{}", 19132 + i).parse().unwrap(),
                        position: [x, z],
                        view_blocks,
                    })
                    .collect();
                let mut pass = states.pass(0, now, viewers, 100);
                bare = pass.bare(7, "minecraft:cow", &idle_place(0.0), false, |_, _| {
                    consulted.set(consulted.get() + 1);
                    tracks
                });
                pass.finish();
            }
            (bare, consulted.get())
        };
        // View 100 inside the cow's 160 range: exactly 100 away
        // on either side pairs (consulted, tracked, so bare);
        // 101 away is inside the x window (`reach` 161) but
        // pruned by `dx` alone, and 200 is past the window's
        // upper edge — neither is consulted.
        assert_eq!(
            run(
                100,
                &[(-101.0, 0.0), (-100.0, 0.0), (100.0, 0.0), (101.0, 0.0), (200.0, 0.0)],
                true,
            ),
            (true, 2)
        );
        // The same pruned/windowed-out viewers untracked still
        // pair nobody, so the cow is bare with no consultation.
        assert_eq!(
            run(100, &[(-101.0, 0.0), (101.0, 0.0), (200.0, 0.0)], false),
            (true, 0)
        );
        // Exactly the view distance untracked pairs.
        assert_eq!(run(100, &[(100.0, 0.0)], false), (false, 1));
        // `dx` inside the radius but `dz` pushing the sum past
        // it (60² + 81² > 100²) pairs nobody; 60² + 80² is
        // exactly the radius and pairs.
        assert_eq!(run(100, &[(60.0, 81.0)], false), (true, 0));
        assert_eq!(run(100, &[(60.0, 80.0)], false), (false, 1));
        // View covering the range: a viewer exactly `reach`
        // (161) away is in the window and pruned by `dx`
        // against the range's own square; exactly 160 pairs.
        assert_eq!(run(160, &[(161.0, 0.0)], false), (true, 0));
        assert_eq!(run(160, &[(160.0, 0.0)], false), (false, 1));
    }

    #[test]
    fn bedrock_idle_single_viewer_direct_scan_keeps_boundaries() {
        // A lone viewer is scanned directly, without the two
        // `partition_point` window searches that visited it up to
        // twice more per unchanged in-bounds entity. The direct
        // scan must keep every boundary the window kept: exactly
        // the item range (96) pairs on either side and along z,
        // one block past it is pruned by `dx`/`dz` alone, and an
        // entity inside the viewer bounds (view 160) but outside
        // the x window (reach 97) on either side pairs nobody.
        // `tracks` is consulted only for the pairing entities.
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let consulted = std::cell::Cell::new(0);
        let mut states = super::BedrockIdleStates::default();
        let entities = [
            (1, 96.0, 0.0),
            (2, 97.0, 0.0),
            (3, 150.0, 0.0),
            (4, -150.0, 0.0),
            (5, 0.0, 96.0),
            (6, 0.0, 97.0),
            (7, -96.0, 0.0),
        ];
        let mut bare = Vec::new();
        for now in [1, 2] {
            let viewers = vec![super::BedrockIdleViewer {
                addr,
                position: [0.0, 0.0],
                view_blocks: 160,
            }];
            let mut pass = states.pass(0, now, viewers, 100);
            bare = entities
                .iter()
                .map(|(id, x, z)| {
                    let mut at = idle_place(*x);
                    at.position[2] = *z;
                    pass.bare(*id, "minecraft:item", &at, false, |_, _| {
                        consulted.set(consulted.get() + 1);
                        false
                    })
                })
                .collect();
            pass.finish();
        }
        assert_eq!(bare, [false, true, true, true, false, true, false]);
        assert_eq!(consulted.get(), 3);
    }
}
