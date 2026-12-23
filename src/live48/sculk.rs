//! live48 lane: sculk (sensor / calibrated sensor / shrieker /
//! catalyst / vein spreader). Pass 12: catalyst death-charge
//! range is the Bedrock 10 blocks, not Java's 8 (see
//! [`CATALYST_RANGE`]). Pass 11 re-audit 2026-12-16
//! (in-file hardening only; blockers below unchanged):
//! plain sensors ignore a stray calibrated filter in the
//! plan/from_view layer, contradictory duplicate listener
//! rows resolve deterministically (calibrated sensor /
//! placed shrieker wins, never hash/input order), and only
//! bare or `minecraft:`-namespaced ids alias vanilla
//! events/blocks (a foreign namespace is a different id).
//!
//! MOUNTED + ENGINE-WIRED + EFFECT-EXECUTED + EMISSION
//! WIRED (step/swim/place/break/shoot/eat/drink/explosion,
//! chunk seeding, calibrated back signal, catalyst death
//! charge on SpawnXp, blame sharing, warning persistence
//! via player-save extra, try_attach_horizon in Game::new
//! gated on BH_HORIZON_RESOURCES -- integrator wave
//! 2026-12-16). Contract CURRENT all-true; native spread
//! still needs prepared Horizon resources at runtime, and
//! phone sculk behaviour is NOT proven.
//! Mount: `src/live48/mod.rs` `pub mod sculk;`, `src/lib.rs`
//! `pub mod live48;`. Production callers (grep anchors,
//! lines drift under parallel lanes):
//! - `src/block_tick.rs`: listener index + scan
//!   (`scan_vibration`:2235) via [`ListenerKind::of`] /
//!   [`SensorCandidate::from_view`] /
//!   [`plan_sensor_activation`] / [`ShriekerCandidate::
//!   from_view`] / [`plan_shrieker_activation`] /
//!   [`vibration_occluded`]; arrivals/timers via
//!   [`SensorPhase::bedrock_int`] /
//!   [`SENSOR_COOLDOWN_TICKS`] / [`SHRIEK_TICKS`] /
//!   [`resonate_event`]; per-actor [`ShriekerWarning`] map +
//!   `activate`; engine-owned [`CatalystState`] +
//!   [`nearest_catalyst`] / [`is_catalyst`], attached-mode
//!   [`update_cursors_horizon`] through `with_level`;
//!   `VibrationSource::frequency` reads
//!   [`vibration_frequency`]; phase translation rows use
//!   [`is_sensor`] / [`SensorPhase`].
//! - `src/server.rs`: the three Effect arms LANDED --
//!   `GameEvent`:28870 (already-scanned ack, no re-queue),
//!   `SculkSensorActivated`:28890 (live redstone source +
//!   `sculk_comparator` insert + waterlogged-gated click),
//!   `SculkShriek`:28959 (shriek sound, warning copy-back,
//!   Darkness via [`SHRIEKER_DARKNESS_RANGE`] /
//!   [`SHRIEKER_DARKNESS_TICKS`], warden via
//!   [`WARDEN_EXCLUSION_RANGE`]); `engine.peaceful` synced
//!   :29425. Pass 7's "no Effect arms / peaceful unsynced"
//!   blockers are stale and deleted.
//! - `src/redstone.rs` re-exports the native helpers /
//!   [`ShriekerWarning`] (no local copies); `src/player.rs`
//!   constructs that warning field, never activates it
//!   (engine map is the live ladder).
//! Dead surface demoted test-only (g5/core): every
//! `*_horizon` door except `update_cursors_horizon`
//! (production in block_tick), vein-bit helpers,
//! [`SculkEmission`] / [`plan_emission_events`].
//! [`calibrated_back_pos`] is now adopted by the server
//! `EngineWorld::sculk_back_signal` override.
//!
//! # Coordinator blockers (server.rs, grep proof pass 9)
//!
//! 1. Emission: step/swim, place/break, projectile shoot
//!    (player + mob/dispenser), eat/drink completion and
//!    explosion queue vibrations from server.rs; chunk
//!    materialise seeds listener/catalyst cells;
//!    calibrated back signal reads the back neighbour.
//!    Remaining typed sources (lightning, teleport,
//!    instrument, ...) have no server site yet.
//! 2. Sync landed: `catalyst_death_charge` intercepts
//!    SpawnXp (XP suppressed on charge), blame sharing
//!    on counted shrieks (players within 16), warning
//!    persistence in player-save extra, and
//!    `try_attach_horizon` in Game::new when
//!    BH_HORIZON_RESOURCES is set (shared bridge to
//!    redstone; absent resources stay native, logged).
//! [`SculkBridgeContract::CURRENT`] =
//! {true,true,true,true}, `is_live()==true` (code legs;
//! runtime spread needs the resources, phone unproven).
//!
//! # Vendored source read (not copied)
//!
//! - `crates/horizon-world/src/level/sculk.rs` (899 lines):
//!   constants SENSOR_ACTIVE_TICKS=30, CALIBRATED_ACTIVE_TICKS=10,
//!   SENSOR_COOLDOWN_TICKS=10, SHRIEKING_TICKS=90, PULSE_TICKS=8;
//!   `ChargeCursor`, `SculkSpreader` (add_cursors: <=1000-charge
//!   chunks, <=32 cursors); `pack_faces`/`unpack_faces`
//!   (Down/Up/North/South/West/East bits); `Behaviours` doors
//!   sculk_sensor_can_activate/active/activate/click,
//!   calibrated_back_signal, sculk_catalyst_bloom,
//!   sculk_shrieker_shriek, sculk_update_cursors (tick halves
//!   stay inside `Sim`, pub(crate)).
//! - `crates/horizon-world/src/worldgen/sculk.rs` (727 lines):
//!   `SculkPatchFeature`, fields private, decode/place
//!   pub(crate); reachable only via the vendored feature graph
//!   (`"minecraft:sculk_patch"`). Nothing wrapped/faked for it.
//!
//! # What this wrapper is
//!
//! 1. Re-exports of vendored types/constants (one name for
//!    Bedrock callers).
//! 2. Thin `*_horizon` delegations to the real `Behaviours`
//!    doors (same arg order, Pos -> BlockPos only).
//! 3. Bedrock-side state with no vendored door: vibration
//!    frequency table (1.21.50, incl. block_change=11,
//!    block_open/close=10/9, note_block_play=10, eat=8,
//!    prime_fuse=10; only jukebox/shriek/unknown unmapped),
//!    sensor radius, wool occlusion (incl. slabs/stairs,
//!    bare `carpet`, moss carpets excluded), calibrated
//!    filter/signal (back-signal 0 = unfiltered), distance
//!    power, travel ticks, per-player shrieker ladder.
//!    Tick lengths derive from vendored constants.
//! 4. Identity conversions, test-pinned: Bedrock
//!    `multi_face_direction_bits` (1/2/4/8/16/32) == vendored
//!    `pack_faces`; `sculk_sensor_phase` 0/1/2 ==
//!    inactive/active/cooldown; namespaced event names
//!    (`"minecraft:block_place"`) strip to the table;
//!    `resonate_1..=15` carry their own frequency;
//!    `sourceless` stimuli shriek but blame nobody yet
//!    still activate sensors.
//! 5. Caller-ready presets (pass 7): [`ListenerKind::of`],
//!    [`SensorCandidate::from_view`],
//!    [`plan_shrieker_activation`], [`resonate_event`]
//!    (canonical; block_tick's local copy should delegate),
//!    [`nearest_catalyst`] + [`CATALYST_RANGE`], and
//!    [`SensorActivationPlan::busy_until`] -- each extracts
//!    logic block_tick currently open-codes, same numbers,
//!    so adoption is a deletion there, not a behaviour
//!    change. Pure + test-pinned here; adoption is the
//!    block_tick/server owners' edit, not this lane's.
//!
//! # Exact wiring still owed (shared files, not this lane)
//!
//! 1. server.rs emission at event sources. Exact shape
//!    (field names verified in server.rs pass 11:
//!    `self.block_tick`, `self.total_ticks: u64`,
//!    `player.dimension: i32`, `player.runtime_id()`,
//!    `player.state.sneaking`, `player.state.position`):
//!    ```ignore
//!    // at each successful event site (step/place/break/
//!    // shoot/eat/...), pos = the event cell:
//!    self.block_tick.queue_vibration(
//!        player.dimension,
//!        (player.state.position.0.floor() as i32,
//!         player.state.position.1.floor() as i32,
//!         player.state.position.2.floor() as i32),
//!        crate::block_tick::VibrationSource::Step,
//!        Some(player.runtime_id() as u64),
//!        player.state.sneaking,
//!        self.total_ticks);
//!    ```
//!    Swap `Step` per site (`BlockPlace`, `BlockDestroy`,
//!    `ProjectileShoot`, `Eat`, ...; full catalog
//!    `VibrationSource::ALL`, 40 variants, every one
//!    frequency-bearing through this file); explosion /
//!    lightning pass `None` actor + `false` sneaking
//!    (sourceless). Sneak suppression is inside
//!    `queue_vibration` (movement only), so call it
//!    unconditionally at movement sites. Forward direct
//!    bridge-drive `Effect::GameEvent`s via
//!    `queue_game_event`, never re-queue tick-returned
//!    ones (already scanned). [`SculkEmission::
//!    from_source`] / `to_vibration_emission` build the
//!    same value from this file's type if preferred.
//!    Until at least the step/place/break sites land,
//!    emission has zero server callers (grep pass 11:
//!    `queue_vibration`/`queue_game_event` appear only in
//!    block_tick.rs + this file) and sculk is not live.
//! 2. server.rs seeding on chunk load
//!    (`register_sculk_listener`/`register_sculk_catalyst`
//!    per sculk cell, unregister on unload),
//!    `EngineWorld::sculk_back_signal` override: read the
//!    cell view, [`calibrated_back_pos`] gives the back
//!    neighbour, return the redstone signal there
//!    travelling toward the sensor (`Some(0)` unpowered);
//!    death path -> `catalyst_death_charge` (suppress XP
//!    on `Some`), blame sharing for players within 16
//!    after a counted shriek, warning persistence
//!    (`shrieker_warning`/`set_shrieker_warning`), and
//!    `try_attach_horizon` in `Game::new` for vendored
//!    cursor spread. Effect arms + peaceful already landed
//!    (header); nothing else is owed from this file.
//! Until then nobody may claim sculk gameplay is live,
//! however complete the engine scan is.

use horizon_core::{geometry::Direction, position::BlockPos};
use horizon_world::level::{Behaviours, LevelAccess, Ticks};

use crate::block_tick::{BlockView, Pos};

/// Emission seam re-exports: the server wiring imports the
/// typed source + queue input from this lane alone, then
/// calls the blessed `BlockTickEngine::queue_vibration`
/// (or `queue_game_event` with a [`SculkEmission`]
/// converted via `to_vibration_emission`).
pub use crate::block_tick::{VibrationEmission, VibrationSource};

pub use horizon_core::geometry::Direction as SculkDirection;
pub use horizon_world::level::sculk::{
    pack_faces, unpack_faces, ChargeCursor, SculkSpreader, CALIBRATED_ACTIVE_TICKS,
    PULSE_TICKS, SENSOR_ACTIVE_TICKS, SENSOR_COOLDOWN_TICKS, SHRIEKING_TICKS,
};

// ---------------------------------------------------------------------------
// Vendored Behaviours doors (real delegation; see blocked note above)
// ---------------------------------------------------------------------------

fn horizon_pos(pos: Pos) -> BlockPos {
    BlockPos::new(pos.0, pos.1, pos.2)
}

/// Vendored `Behaviours::sculk_sensor_can_activate` for a Java
/// state id (sensor phase is inactive).
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub fn sensor_can_activate_horizon(
    behaviours: &Behaviours,
    state: horizon_world::registry::BlockStateId,
) -> bool {
    behaviours.sculk_sensor_can_activate(state)
}

/// Vendored `Behaviours::sculk_sensor_active` for a Java state id.
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub fn sensor_active_horizon(
    behaviours: &Behaviours,
    state: horizon_world::registry::BlockStateId,
) -> bool {
    behaviours.sculk_sensor_active(state)
}

/// Vendored `Behaviours::sculk_sensor_activate`: phase -> active,
/// power set, deactivation scheduled after `active_ticks`
/// (`None` = vendored default: 30, calibrated 10; `Some` is
/// clamped 1..=200 by vendored code). Caller still owes the
/// tendril/resonance events and [`sensor_click_horizon`].
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub fn sensor_activate_horizon<L: LevelAccess + ?Sized>(
    behaviours: &Behaviours,
    level: &mut L,
    ticks: &mut Ticks,
    pos: Pos,
    power: i32,
    active_ticks: Option<i32>,
) {
    behaviours.sculk_sensor_activate(level, ticks, horizon_pos(pos), power, active_ticks);
}

/// Vendored `Behaviours::sculk_sensor_click` (no sound when
/// waterlogged).
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub fn sensor_click_horizon<L: LevelAccess + ?Sized>(
    behaviours: &Behaviours,
    level: &mut L,
    ticks: &mut Ticks,
    pos: Pos,
) {
    behaviours.sculk_sensor_click(level, ticks, horizon_pos(pos));
}

/// Vendored `Behaviours::calibrated_back_signal`: redstone signal
/// entering the calibrated sensor's back face (its frequency
/// filter input).
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub fn calibrated_back_signal_horizon<L: LevelAccess + ?Sized>(
    behaviours: &Behaviours,
    level: &mut L,
    ticks: &mut Ticks,
    pos: Pos,
) -> i32 {
    behaviours.calibrated_back_signal(level, ticks, horizon_pos(pos))
}

/// Vendored `Behaviours::sculk_catalyst_bloom` block half: bloom
/// state on, reset scheduled after `bloom_ticks` (`None` =
/// vendored `PULSE_TICKS`=8). No-op unless the cell is a catalyst.
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub fn catalyst_bloom_horizon<L: LevelAccess + ?Sized>(
    behaviours: &Behaviours,
    level: &mut L,
    ticks: &mut Ticks,
    pos: Pos,
    bloom_ticks: Option<i32>,
) {
    behaviours.sculk_catalyst_bloom(level, ticks, horizon_pos(pos), bloom_ticks);
}

/// Vendored `Behaviours::sculk_shrieker_shriek` block half:
/// shrieking state on for `shriek_ticks` (`None` = vendored
/// `SHRIEKING_TICKS`=90) plus level event 3007. No-op unless the
/// cell is a shrieker. Warning level/Darkness/warden are
/// Bedrock-side: [`ShriekerWarning`].
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub fn shrieker_shriek_horizon<L: LevelAccess + ?Sized>(
    behaviours: &Behaviours,
    level: &mut L,
    ticks: &mut Ticks,
    pos: Pos,
    shriek_ticks: Option<i32>,
) {
    behaviours.sculk_shrieker_shriek(level, ticks, horizon_pos(pos), shriek_ticks);
}

/// Vendored `Behaviours::sculk_update_cursors`: one spreader tick
/// for the catalyst at `origin` (vein spread, sculk conversion,
/// growth, decay, cursor merge — all vendored).
pub fn update_cursors_horizon<L: LevelAccess + ?Sized>(
    behaviours: &Behaviours,
    level: &mut L,
    ticks: &mut Ticks,
    spreader: &mut SculkSpreader,
    origin: Pos,
    spread_veins: bool,
) {
    behaviours.sculk_update_cursors(level, ticks, spreader, horizon_pos(origin), spread_veins);
}

// ---------------------------------------------------------------------------
// Bedrock state conversions (identities, test-pinned)
// ---------------------------------------------------------------------------

/// Bedrock `sculk_sensor_phase` state value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensorPhase {
    Inactive,
    Active,
    Cooldown,
}

impl SensorPhase {
    /// Bedrock int state (0/1/2); anything else reads inactive,
    /// matching the `block_tick.rs` bedrock->java phase row.
    pub fn from_bedrock_int(value: i64) -> Self {
        match value {
            1 => Self::Active,
            2 => Self::Cooldown,
            _ => Self::Inactive,
        }
    }

    pub fn bedrock_int(self) -> i64 {
        match self {
            Self::Inactive => 0,
            Self::Active => 1,
            Self::Cooldown => 2,
        }
    }

    /// Java property value (`phase=...`).
    pub fn java_name(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Active => "active",
            Self::Cooldown => "cooldown",
        }
    }

    /// `SculkSensorBlock.canActivate` on the Bedrock side: only an
    /// inactive sensor accepts a vibration.
    pub fn can_activate(self) -> bool {
        self == Self::Inactive
    }
}

/// Phase of a Bedrock sensor view (`sculk_sensor` /
/// `calibrated_sculk_sensor`); missing state reads inactive.
pub fn sensor_phase(view: &BlockView) -> SensorPhase {
    SensorPhase::from_bedrock_int(view.int("sculk_sensor_phase", 0))
}

/// Bare path of a vanilla id: `"step"` and
/// `"minecraft:step"` are the same vanilla event/block;
/// any other namespace (`"custom:step"`,
/// `"a:b:step"`) is a different id and must not alias
/// the vanilla table. `None` = foreign/corrupt id.
fn canonical_id(id: &str) -> Option<&str> {
    match id.split_once(':') {
        None => Some(id),
        Some(("minecraft", path)) if !path.contains(':') => Some(path),
        Some(_) => None,
    }
}

/// Accepts the short name or the full `minecraft:` id
/// (callers hold both shapes); foreign namespaces never
/// match. Note `BlockView::short()` already strips any
/// namespace upstream, so view-based callers are
/// unchanged by this.
pub fn is_sensor(short: &str) -> bool {
    matches!(
        canonical_id(short),
        Some("sculk_sensor" | "calibrated_sculk_sensor")
    )
}

pub fn is_calibrated(short: &str) -> bool {
    canonical_id(short) == Some("calibrated_sculk_sensor")
}

pub fn is_shrieker(short: &str) -> bool {
    canonical_id(short) == Some("sculk_shrieker")
}

pub fn is_catalyst(short: &str) -> bool {
    canonical_id(short) == Some("sculk_catalyst")
}

/// Bedrock shrieker `active` state (Java `shrieking`):
/// already-shrieking shriekers accept no new vibration.
pub fn shrieker_active(view: &BlockView) -> bool {
    view.int("active", 0) != 0
}

/// Bedrock shrieker `can_summon` state: only naturally
/// generated shriekers raise warning/Darkness/warden.
pub fn shrieker_can_summon(view: &BlockView) -> bool {
    view.int("can_summon", 0) != 0
}

/// Front direction of a calibrated sensor: Bedrock
/// `minecraft:cardinal_direction` is the front/facing side
/// for non-diode blocks (block_tick translator row crosses
/// it direct to Java `facing`; vendored
/// `calibrated_back_signal` reads `facing.opposite()`).
/// `None` for non-calibrated cells / missing or
/// non-cardinal state -- the back-signal override must
/// then return `None` (unread), never guess a filter.
pub fn calibrated_facing(view: &BlockView) -> Option<Direction> {
    if !is_calibrated(view.short()) {
        return None;
    }
    // Calibrated sensors face horizontally only (Java
    // `facing` is a horizontal direction); a vertical or
    // unknown value is corrupt/unread, never a guessed
    // back cell.
    match view.string("minecraft:cardinal_direction")? {
        "north" => Some(Direction::North),
        "south" => Some(Direction::South),
        "west" => Some(Direction::West),
        "east" => Some(Direction::East),
        _ => None,
    }
}

/// Back neighbour cell of the calibrated sensor at `pos`
/// (opposite [`calibrated_facing`]): the cell whose
/// redstone signal, travelling toward the sensor, is the
/// frequency filter. Saturating: extreme coords clamp
/// instead of wrapping to the far side of the world.
pub fn calibrated_back_pos(pos: Pos, view: &BlockView) -> Option<Pos> {
    let (dx, dy, dz) = match calibrated_facing(view)? {
        Direction::Down => (0, 1, 0),
        Direction::Up => (0, -1, 0),
        Direction::North => (0, 0, 1),
        Direction::South => (0, 0, -1),
        Direction::West => (1, 0, 0),
        Direction::East => (-1, 0, 0),
    };
    Some((
        pos.0.saturating_add(dx),
        pos.1.saturating_add(dy),
        pos.2.saturating_add(dz),
    ))
}

/// Pass-7 preset: one classification for the listener /
/// catalyst index (block_tick `learn_sculk_listeners` +
/// scan dispatch open-code these name checks today).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenerKind {
    Sensor { calibrated: bool },
    Shrieker,
    Catalyst,
}

impl ListenerKind {
    pub fn of(view: &BlockView) -> Option<Self> {
        Self::of_short(view.short())
    }

    pub fn of_short(short: &str) -> Option<Self> {
        if is_sensor(short) {
            Some(Self::Sensor {
                calibrated: is_calibrated(short),
            })
        } else if is_shrieker(short) {
            Some(Self::Shrieker)
        } else if is_catalyst(short) {
            Some(Self::Catalyst)
        } else {
            None
        }
    }

    /// Sensors/shriekers hear vibrations; catalysts only
    /// take death charge (separate index in block_tick).
    pub fn hears_vibrations(self) -> bool {
        !matches!(self, Self::Catalyst)
    }
}

/// Bedrock `multi_face_direction_bits` for a sculk vein face set.
/// Identical to vendored [`pack_faces`] (same bit per direction);
/// this name exists so Bedrock callers do not re-derive the table.
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub fn bedrock_vein_bits(faces: &[Direction]) -> i32 {
    pack_faces(faces)
}

/// Faces from Bedrock `multi_face_direction_bits`; vendored
/// [`unpack_faces`]. Bits outside the six faces are ignored.
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub fn vein_faces_from_bedrock_bits(bits: i32) -> Vec<Direction> {
    unpack_faces(bits)
}

// ---------------------------------------------------------------------------
// Catalyst charge bookkeeping (vendored SculkSpreader, Bedrock bloom window)
// ---------------------------------------------------------------------------

/// Per-catalyst state the coordinator owns: the vendored spreader
/// plus the bloom pulse window. Charge intake delegates to
/// vendored `SculkSpreader::add_cursors` (1000-charge chunks, 32
/// cursor cap — excess charge past the cap is dropped by vendored
/// code, exactly as upstream).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CatalystState {
    pub spreader: SculkSpreader,
    /// Tick at which the bloom state turns back off.
    pub bloom_until: u64,
}

impl CatalystState {
    pub fn new() -> Self {
        Self::default()
    }

    /// A mob died in range: add its XP as charge at the death
    /// position and (re)start the bloom pulse
    /// (vendored `PULSE_TICKS`). Returns cursors actually added
    /// (0 when the 32-cursor cap ate the whole charge).
    pub fn add_charge(&mut self, death_pos: Pos, charge: i32, now: u64) -> usize {
        let before = self.spreader.cursors.len();
        self.spreader.add_cursors(horizon_pos(death_pos), charge);
        // No charge absorbed (<=0 XP) = no bloom pulse; a full
        // 32-cursor cap still blooms (charge was offered).
        if charge > 0 {
            self.bloom_until = now.saturating_add(PULSE_TICKS as u64);
        }
        self.spreader.cursors.len().saturating_sub(before)
    }

    pub fn blooming(&self, now: u64) -> bool {
        now < self.bloom_until
    }

    pub fn cursor_count(&self) -> usize {
        self.spreader.cursors.len()
    }

    pub fn total_charge(&self) -> i32 {
        self.spreader.cursors.iter().fold(0i32, |acc, c| {
            acc.saturating_add(c.charge)
        })
    }

    pub fn idle(&self) -> bool {
        self.spreader.cursors.is_empty()
    }
}

/// Bedrock catalyst death-charge range (blocks, inclusive,
/// block-centre to block-centre like the sensor radius).
/// Bedrock blooms for a death within a Euclidean 10 blocks;
/// Java's 8 is the wrong edition for this server, and using
/// it silently dropped charge (XP fell instead) for deaths
/// 9-10 blocks from the nearest catalyst.
pub const CATALYST_RANGE: f64 = 10.0;

/// Pass-7 preset: nearest known catalyst to a death, the
/// selection block_tick `catalyst_death_charge` open-codes
/// (same dim, within [`CATALYST_RANGE`], nearest wins,
/// ties to the lexicographically smallest pos -- its
/// sorted-keys + strict-`<` scan). Caller still re-checks
/// each candidate cell is really a catalyst and drops
/// stale entries; this only decides. `None` = XP drops
/// normally. i128 distance: extreme coords cannot overflow.
pub fn nearest_catalyst(
    candidates: impl Iterator<Item = (i32, Pos)>,
    dim: i32,
    death_pos: Pos,
) -> Option<Pos> {
    let range_sq = (CATALYST_RANGE as i128) * (CATALYST_RANGE as i128);
    let mut best: Option<(i128, Pos)> = None;
    for (d, pos) in candidates {
        if d != dim {
            continue;
        }
        let dx = death_pos.0 as i128 - pos.0 as i128;
        let dy = death_pos.1 as i128 - pos.1 as i128;
        let dz = death_pos.2 as i128 - pos.2 as i128;
        let dist_sq = dx * dx + dy * dy + dz * dz;
        if dist_sq <= range_sq
            && best.is_none_or(|(b, bp)| {
                dist_sq < b || (dist_sq == b && pos < bp)
            })
        {
            best = Some((dist_sq, pos));
        }
    }
    best.map(|(_, pos)| pos)
}

// ---------------------------------------------------------------------------
// Bedrock-side sensor logic (moved from redstone.rs; no vendored door)
// ---------------------------------------------------------------------------

/// Comparator read of an active sensor: the vibration
/// frequency itself (1..=15), gated by the calibrated
/// filter. Filter `None` (plain) and `Some(0)` (calibrated
/// with no back signal) both hear every frequency; a
/// mismatched 1..=15 filter outputs 0. This is NOT the
/// redstone power — that is distance-based, [`sculk_power`].
pub fn sculk_signal(frequency: i32, calibrated_filter: Option<i32>) -> i32 {
    match calibrated_filter {
        // Plain sensor / calibrated read as unpowered.
        None | Some(0) => frequency.clamp(0, 15),
        Some(f) if f == frequency && (1..=15).contains(&f) => f,
        // Mismatch -- and a corrupt out-of-range back
        // signal -- hear nothing; never degrade to
        // unfiltered.
        Some(_) => 0,
    }
}

/// Redstone power an activated sensor emits:
/// `max(1, 15 - floor(15 / radius * distance))`, radius 8
/// plain / 16 calibrated, distance block-centre to
/// block-centre. Out-of-radius distances still floor at 1;
/// the radius gate itself is [`plan_sensor_activation`]'s.
pub fn sculk_power(distance: f64, calibrated: bool) -> i32 {
    let radius = sculk_sensor_radius(calibrated);
    let d = if distance.is_finite() { distance.max(0.0) } else { radius };
    (15 - (15.0 / radius * d).floor() as i32).max(1)
}

/// Sculk activation with the vendored active window (sensor
/// `SENSOR_ACTIVE_TICKS`=30, calibrated
/// `CALIBRATED_ACTIVE_TICKS`=10); returns (signal, active_until)
/// or None when filtered out / still active. Cooldown
/// (`SENSOR_COOLDOWN_TICKS`=10) is the caller's phase state, see
/// [`SensorPhase`].
pub fn sculk_activation(
    frequency: i32,
    calibrated_filter: Option<i32>,
    calibrated: bool,
    now: u64,
    active_until: u64,
) -> Option<(i32, u64)> {
    if now < active_until {
        return None;
    }
    let signal = sculk_signal(frequency, calibrated_filter);
    if signal <= 0 {
        None
    } else {
        let ticks = if calibrated {
            CALIBRATED_ACTIVE_TICKS
        } else {
            SENSOR_ACTIVE_TICKS
        };
        Some((signal, now.saturating_add(ticks as u64)))
    }
}

/// Vibration frequency 1..=15 by event name (vanilla sculk table;
/// comparator behind a sensor outputs this, calibrated sensor
/// filters on it). Sneaking suppresses movement events
/// (step/swim/flap) at the source — the integrator must not
/// emit those vibrations for a sneaking actor.
pub fn vibration_frequency(event: &str) -> Option<i32> {
    // Namespaced ids (`"minecraft:step"`,
    // `"minecraft:resonate_13"`) are the shape emissions
    // actually carry; strip here so direct callers need
    // not pre-strip (pass 9: previously only
    // `VibrationStimulus::frequency` stripped, so a direct
    // namespaced lookup silently returned `None`).
    // Pass 11: only the `minecraft:` namespace strips --
    // a foreign-namespace event is not the vanilla one.
    let event = canonical_id(event)?;
    // Resonance: a sensor re-emits resonate_<frequency> for a
    // calibrated neighbour; the suffix IS the frequency.
    if let Some(n) = event
        .strip_prefix("resonate_")
        // Canonical ids only: `resonate_01` is not a
        // vanilla event and must not alias resonate_1.
        .filter(|n| {
            !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
                && (n.len() == 1 || !n.starts_with('0'))
        })
        .and_then(|n| n.parse::<i32>().ok())
    {
        return (1..=15).contains(&n).then_some(n);
    }
    Some(match event {
        // 1.21.50 table (post-1.20 simplification; wiki
        // Vibration). `bounce` is a later-version event and
        // deliberately absent.
        "step" | "swim" | "flap" => 1,
        "projectile_land" | "hit_ground" | "splash" => 2,
        "item_interact_finish" | "projectile_shoot" | "instrument_play" => 3,
        "entity_action" | "elytra_glide" | "unequip" => 4,
        "entity_dismount" | "equip" => 5,
        "entity_mount" | "entity_interact" | "shear" => 6,
        "entity_damage" => 7,
        "drink" | "eat" => 8,
        "container_close" | "block_close" | "block_deactivate" | "block_detach" => 9,
        "container_open" | "block_open" | "block_activate" | "block_attach"
        | "prime_fuse" | "note_block_play" => 10,
        "block_change" => 11,
        "block_destroy" | "fluid_pickup" => 12,
        "block_place" | "fluid_place" => 13,
        "entity_place" | "lightning_strike" | "teleport" => 14,
        "entity_die" | "explode" => 15,
        _ => return None,
    })
}

/// Sensor detection radius (calibrated reaches twice as far).
pub fn sculk_sensor_radius(calibrated: bool) -> f64 {
    if calibrated {
        16.0
    } else {
        8.0
    }
}

/// Wool occlusion: a vibration is blocked when any sampled block
/// on the line sensor<->source is wool/carpet. Integrator samples
/// the line and passes block names.
pub fn vibration_occluded<'a>(line_blocks: impl Iterator<Item = &'a str>) -> bool {
    line_blocks.into_iter().any(|b| {
        // Foreign-namespace blocks are not vanilla wool
        // (pass 11); bare / `minecraft:` names only.
        let Some(s) = canonical_id(b) else { return false };
        // Wool + wool carpets occlude; moss carpets do not
        // (they merely share the `_carpet` suffix).
        s.ends_with("_wool")
            || s.ends_with("_wool_slab")
            || s.ends_with("_wool_stairs")
            || s == "wool"
            || s == "wool_slab"
            || s == "wool_stairs"
            || s == "carpet"
            || (s.ends_with("_carpet")
                && s != "moss_carpet"
                && s != "pale_moss_carpet")
    })
}

// ---------------------------------------------------------------------------
// Shrieker warning ladder (moved from redstone.rs; no vendored door)
// ---------------------------------------------------------------------------

/// Per-player sculk-shrieker warning state. Only naturally
/// generated shriekers (`can_summon`) raise the level, inflict
/// Darkness and summon wardens; player-placed/catalyst shriekers
/// only shriek. Level 4 summons (and stays 4 — repeat summons),
/// one counted activation per 10 s per player, decay 1 level per
/// 10 min without an activation, shriek lasts vendored
/// `SHRIEKING_TICKS`=90 ticks, Darkness 12 s to survival/adventure
/// players within 40 blocks after the shriek, warden spawn box
/// 11x13x11 with no other warden in 24.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShriekerWarning {
    pub level: i32,
    pub last_activation_tick: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShriekOutcome {
    /// Shriek animation/sound always plays (90 ticks).
    pub shriek_ticks: u64,
    /// This activation counted toward the warning level.
    pub counted: bool,
    pub warning_level: i32,
    /// Apply Darkness (240 ticks) to nearby survival players.
    pub darkness: bool,
    /// Attempt warden spawn after the shriek (or immediately if
    /// the shrieker is broken mid-shriek).
    pub summon_warden: bool,
}

/// Vendored `SHRIEKING_TICKS`, as the u64 tick count Bedrock
/// callers use. Same value the deleted redstone local hard-coded.
pub const SHRIEK_TICKS: u64 = SHRIEKING_TICKS as u64;
pub const SHRIEKER_COOLDOWN_TICKS: u64 = 200;
pub const SHRIEKER_DECAY_TICKS: u64 = 12_000;
pub const SHRIEKER_DARKNESS_TICKS: i64 = 240;
pub const SHRIEKER_DARKNESS_RANGE: f64 = 40.0;
pub const WARDEN_EXCLUSION_RANGE: f64 = 24.0;

impl ShriekerWarning {
    pub fn new() -> Self {
        Self::default()
    }

    /// Decay check: -1 level per full 10 min since last counted
    /// activation. Call on tick / before activation.
    pub fn decay(&mut self, now: u64) {
        // Persisted/restored levels clamp into the ladder
        // before any arithmetic reads them.
        self.level = self.level.clamp(0, 4);
        if let Some(last) = self.last_activation_tick {
            if self.level > 0 && now.saturating_sub(last) >= SHRIEKER_DECAY_TICKS {
                // Cap before the i32 cast: an absurd gap
                // must decay to 0, never wrap the step
                // count negative and raise the level.
                let steps = ((now - last) / SHRIEKER_DECAY_TICKS)
                    .min(self.level as u64) as i32;
                self.level = (self.level - steps).max(0);
                if self.level == 0 {
                    self.last_activation_tick = None;
                } else {
                    self.last_activation_tick =
                        Some(last + steps as u64 * SHRIEKER_DECAY_TICKS);
                }
            }
        }
    }

    /// One shrieker activation blamed on this player.
    /// `can_summon` = naturally generated shrieker; `peaceful`
    /// behaves like a placed shrieker (shriek only).
    pub fn activate(&mut self, can_summon: bool, peaceful: bool, now: u64) -> ShriekOutcome {
        self.decay(now);
        if !can_summon || peaceful {
            return ShriekOutcome {
                shriek_ticks: SHRIEK_TICKS,
                counted: false,
                warning_level: self.level,
                darkness: false,
                summon_warden: false,
            };
        }
        let cooled = self
            .last_activation_tick
            .map(|last| now.saturating_sub(last) >= SHRIEKER_COOLDOWN_TICKS)
            .unwrap_or(true);
        if !cooled {
            return ShriekOutcome {
                shriek_ticks: SHRIEK_TICKS,
                counted: false,
                warning_level: self.level,
                darkness: false,
                summon_warden: false,
            };
        }
        self.level = (self.level + 1).min(4);
        self.last_activation_tick = Some(now);
        ShriekOutcome {
            shriek_ticks: SHRIEK_TICKS,
            counted: true,
            warning_level: self.level,
            darkness: true,
            summon_warden: self.level >= 4,
        }
    }

    /// Multiplayer blame sharing: players within 16 blocks of a
    /// shriek are raised to one above the highest level among
    /// them (capped 4). Integrator collects the group and
    /// calls this per player with the group max. A raise
    /// stamps the cooldown (the shared raise is that
    /// player's counted increment), so call it AFTER the
    /// blamed actor's `activate` outcome if Darkness /
    /// warden must come from that outcome; calling before
    /// syncs levels but the following `activate` inside
    /// the cooldown then counts nothing. No raise = no
    /// stamp (pass 9: previously every share reset decay
    /// and cooldown even when it changed nothing).
    pub fn share_blame(&mut self, group_max_level: i32, now: u64) {
        self.decay(now);
        let target = group_max_level.clamp(0, 4).saturating_add(1).min(4);
        if target > self.level {
            self.level = target;
            self.last_activation_tick = Some(now);
        }
    }
}

// ---------------------------------------------------------------------------
// Emission bridge: typed consumable output (pass 8)
// ---------------------------------------------------------------------------
//
// One typed shape for both bridge directions, so the
// coordinator consumes values instead of open-coding raw
// `Effect` fields / plan fields per call site:
//   in:  [`SculkEmission`] (actor-aware stimulus; sneak
//        suppression applied at preparation, not in scan)
//   out: [`SculkListenerEvent::SensorActivated`] /
//        [`SculkListenerEvent::ShriekerShriek`], planned in
//        one deterministic batch by [`plan_emission_events`].
// Pure planning only: executing an event (redstone source,
// click/shriek sound, Darkness, warden, phase writes) and
// feeding emissions in remain the coordinator/engine owners'
// wiring. Preparing this output is NOT a live claim;
// [`SculkBridgeContract::CURRENT`] is unchanged.

/// Actor-aware vibration emission: [`VibrationStimulus`]
/// plus who to blame. Mirrors `block_tick::VibrationEmission`
/// field-for-field so adoption there is a type alias /
/// conversion, not a reshaping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub struct SculkEmission {
    pub dim: i32,
    pub pos: Pos,
    /// Vanilla identifier, namespaced or bare.
    pub event: &'static str,
    /// Coordinator-stable entity/player id, when named.
    pub actor: Option<u64>,
    /// Posted with no source entity: heard, blames nobody.
    pub sourceless: bool,
}

#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
impl SculkEmission {
    pub fn blamed(dim: i32, pos: Pos, event: &'static str, actor: u64) -> Self {
        Self { dim, pos, event, actor: Some(actor), sourceless: false }
    }

    pub fn sourceless(dim: i32, pos: Pos, event: &'static str) -> Self {
        Self { dim, pos, event, actor: None, sourceless: true }
    }

    /// Horizon bridge shape: no actor named, yet not
    /// sourceless (sensors/shriekers still react; no
    /// warning can be charged to anyone).
    pub fn bridge(dim: i32, pos: Pos, event: &'static str) -> Self {
        Self { dim, pos, event, actor: None, sourceless: false }
    }

    /// Typed emission-surface constructor (pass 9),
    /// delegating to block_tick's single-owner
    /// `VibrationEmission::from_source`: `None` when a
    /// sneaking actor's movement event is suppressed;
    /// `actor: None` = sourceless. The server seam may
    /// either queue this via `to_vibration_emission` or
    /// call `queue_vibration` directly -- same value.
    pub fn from_source(
        dim: i32,
        pos: Pos,
        source: VibrationSource,
        actor: Option<u64>,
        sneaking: bool,
    ) -> Option<Self> {
        VibrationEmission::from_source(dim, pos, source, actor, sneaking)
            .map(Self::from_vibration_emission)
    }

    /// The block_tick emission this scans as (field-for-
    /// field; the queue door's exact input type).
    pub fn to_vibration_emission(self) -> VibrationEmission {
        VibrationEmission {
            dim: self.dim,
            pos: self.pos,
            event: self.event,
            actor: self.actor,
            sourceless: self.sourceless,
        }
    }

    /// Inverse of [`Self::to_vibration_emission`] (bridge
    /// forwarding / already-queued values).
    pub fn from_vibration_emission(e: VibrationEmission) -> Self {
        Self {
            dim: e.dim,
            pos: e.pos,
            event: e.event,
            actor: e.actor,
            sourceless: e.sourceless,
        }
    }

    /// Prepare a movement-capable emission at its source:
    /// sneaking suppresses step/swim/flap entirely (`None`
    /// = emit nothing); every other event passes through.
    pub fn prepared(self, sneaking: bool) -> Option<Self> {
        if sneaking && self.is_movement() {
            None
        } else {
            Some(self)
        }
    }

    pub fn is_movement(&self) -> bool {
        // Only bare / `minecraft:` ids are vanilla movement
        // events; a foreign namespace is a different event.
        matches!(
            canonical_id(self.event),
            Some("step" | "swim" | "flap")
        )
    }

    pub fn stimulus(&self) -> VibrationStimulus {
        VibrationStimulus {
            dim: self.dim,
            pos: self.pos,
            event: self.event,
            sourceless: self.sourceless,
        }
    }

    pub fn frequency(&self) -> Option<i32> {
        self.stimulus().frequency()
    }

    /// A warning may be charged only to a named actor on a
    /// non-sourceless emission (the `can_summon` block half
    /// is checked at the shrieker).
    pub fn blames_actor(&self) -> bool {
        self.actor.is_some() && !self.sourceless
    }
}

/// Typed sensor output, ready for the coordinator arm:
/// live redstone source = `power` until `active_until`,
/// comparator read = `signal` while active, reservation
/// horizon = `busy_until`, amethyst re-emission =
/// [`Self::resonance_emission`]. Phase/`redstone_signal`
/// writes and timers stay engine-owned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorActivatedEvent {
    pub dim: i32,
    pub pos: Pos,
    pub calibrated: bool,
    /// Comparator read: vibration frequency 1..=15.
    pub signal: i32,
    /// Redstone power emitted: distance-based.
    pub power: i32,
    pub travel_ticks: u64,
    pub active_ticks: u64,
    /// Absolute tick the active window ends.
    pub active_until: u64,
    /// Active + cooldown reservation horizon.
    pub busy_until: u64,
}

impl SensorActivatedEvent {
    pub fn from_plan(dim: i32, calibrated: bool, plan: SensorActivationPlan) -> Self {
        Self {
            dim,
            pos: plan.sensor_pos,
            calibrated,
            signal: plan.signal,
            power: plan.power,
            travel_ticks: plan.travel_ticks,
            active_ticks: plan.active_ticks as u64,
            active_until: plan.active_until,
            busy_until: plan.busy_until(),
        }
    }

    pub fn arrival(&self, emitted_at: u64) -> u64 {
        emitted_at.saturating_add(self.travel_ticks)
    }

    /// Sourceless resonance emission an adjacent amethyst
    /// block re-emits from this sensor (`None` only if
    /// `signal` is outside 1..=15, which a plan never is).
    #[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
    pub fn resonance_emission(&self) -> Option<SculkEmission> {
        resonate_event(self.signal)
            .map(|event| SculkEmission::sourceless(self.dim, self.pos, event))
    }
}

/// Typed shrieker output. Planned form carries
/// `outcome: None`; the landing side attaches the
/// [`ShriekOutcome`] it computed from the blamed actor's
/// [`ShriekerWarning`] via [`Self::landed`], after which
/// `darkness()` / `summon_warden()` are the executor's
/// whole decision (sound always plays).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShriekerShriekEvent {
    pub dim: i32,
    pub pos: Pos,
    pub can_summon: bool,
    pub actor: Option<u64>,
    pub travel_ticks: u64,
    /// Absolute tick the shrieking state clears.
    pub shriek_until: u64,
    /// can_summon + named, blamed actor (peaceful/cooldown
    /// still gate inside `ShriekerWarning::activate`).
    pub counts_toward_warning: bool,
    pub outcome: Option<ShriekOutcome>,
}

impl ShriekerShriekEvent {
    pub fn from_plan(
        dim: i32,
        actor: Option<u64>,
        counts_toward_warning: bool,
        plan: ShriekerActivationPlan,
    ) -> Self {
        Self {
            dim,
            pos: plan.shrieker_pos,
            can_summon: plan.can_summon,
            actor,
            travel_ticks: plan.travel_ticks,
            shriek_until: plan.shriek_until,
            counts_toward_warning,
            outcome: None,
        }
    }

    pub fn landed(mut self, outcome: ShriekOutcome) -> Self {
        self.outcome = Some(outcome);
        self
    }

    pub fn arrival(&self, emitted_at: u64) -> u64 {
        emitted_at.saturating_add(self.travel_ticks)
    }

    pub fn warning_level(&self) -> Option<i32> {
        self.outcome.map(|o| o.warning_level)
    }

    pub fn darkness(&self) -> bool {
        self.outcome.is_some_and(|o| o.darkness)
    }

    /// Warden attempt needs both the outcome and a
    /// naturally generated shrieker.
    pub fn summon_warden(&self) -> bool {
        self.can_summon && self.outcome.is_some_and(|o| o.summon_warden)
    }
}

/// The consumable bridge output: one variant per listener
/// kind, no raw tuples for the coordinator to re-derive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub enum SculkListenerEvent {
    SensorActivated(SensorActivatedEvent),
    ShriekerShriek(ShriekerShriekEvent),
}

#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
impl SculkListenerEvent {
    pub fn dim(&self) -> i32 {
        match self {
            Self::SensorActivated(e) => e.dim,
            Self::ShriekerShriek(e) => e.dim,
        }
    }

    pub fn pos(&self) -> Pos {
        match self {
            Self::SensorActivated(e) => e.pos,
            Self::ShriekerShriek(e) => e.pos,
        }
    }

    pub fn travel_ticks(&self) -> u64 {
        match self {
            Self::SensorActivated(e) => e.travel_ticks,
            Self::ShriekerShriek(e) => e.travel_ticks,
        }
    }

    pub fn arrival(&self, emitted_at: u64) -> u64 {
        emitted_at.saturating_add(self.travel_ticks())
    }

    /// Deterministic batch order key: position, then
    /// sensor before shrieker at a shared cell (a cell is
    /// one block, so the tie is only defensive).
    fn sort_key(&self) -> (Pos, u8) {
        match self {
            Self::SensorActivated(_) => (self.pos(), 0),
            Self::ShriekerShriek(_) => (self.pos(), 1),
        }
    }
}

/// Plan one emission against every candidate listener in
/// one call: the typed output batch the coordinator
/// executes at each event's arrival tick. Candidates pair
/// with their wool-occlusion verdict (sampling needs the
/// world; deciding does not). Frequency-less emissions
/// plan nothing. Output is sorted by listener position so
/// hash-set iteration upstream cannot decide reservation
/// races. A shriek counts toward warning only when the
/// emission names a blamed actor -- the actor-less bridge
/// shape shrieks but charges nobody.
#[cfg(all(test, any(feature = "g5-tests", feature = "core-tests")))]
pub fn plan_emission_events(
    emission: &SculkEmission,
    sensors: impl Iterator<Item = (SensorCandidate, bool)>,
    shriekers: impl Iterator<Item = (ShriekerCandidate, bool)>,
    now: u64,
) -> Vec<SculkListenerEvent> {
    let stimulus = emission.stimulus();
    if stimulus.frequency().is_none() {
        return Vec::new();
    }
    // One block occupies a cell: resolve contradictory
    // duplicate rows BEFORE planning (a filtered-out
    // winner must not let a stale loser row activate),
    // deterministically, never by input/hash order.
    // Sensor beats shrieker at a shared cell; among
    // sensors the calibrated row wins, then occluded /
    // busy / later-reserved / unread-filter rows; among
    // shriekers the placed (`can_summon == false`) row
    // wins, then occluded / already-shrieking rows.
    enum Row {
        Sensor(SensorCandidate, bool),
        Shrieker(ShriekerCandidate, bool),
    }
    fn row_dim(row: &Row) -> i32 {
        match row {
            Row::Sensor(c, _) => c.dim,
            Row::Shrieker(c, _) => c.dim,
        }
    }
    fn row_pos(row: &Row) -> Pos {
        match row {
            Row::Sensor(c, _) => c.pos,
            Row::Shrieker(c, _) => c.pos,
        }
    }
    fn phase_rank(phase: SensorPhase) -> u8 {
        match phase {
            SensorPhase::Inactive => 1,
            SensorPhase::Active | SensorPhase::Cooldown => 0,
        }
    }
    let mut rows: Vec<Row> = sensors
        .map(|(c, o)| Row::Sensor(c, o))
        .chain(shriekers.map(|(c, o)| Row::Shrieker(c, o)))
        .collect();
    rows.sort_by(|a, b| {
        row_dim(a)
            .cmp(&row_dim(b))
            .then_with(|| row_pos(a).cmp(&row_pos(b)))
            .then_with(|| match (a, b) {
                (Row::Sensor(x, xo), Row::Sensor(y, yo)) => y
                    .calibrated
                    .cmp(&x.calibrated)
                    .then_with(|| yo.cmp(xo))
                    .then_with(|| {
                        phase_rank(x.phase).cmp(&phase_rank(y.phase))
                    })
                    .then_with(|| y.active_until.cmp(&x.active_until))
                    .then_with(|| {
                        x.filter.is_some().cmp(&y.filter.is_some())
                    })
                    .then_with(|| x.filter.cmp(&y.filter)),
                (Row::Sensor(..), Row::Shrieker(..)) => {
                    std::cmp::Ordering::Less
                }
                (Row::Shrieker(..), Row::Sensor(..)) => {
                    std::cmp::Ordering::Greater
                }
                (Row::Shrieker(x, xo), Row::Shrieker(y, yo)) => x
                    .can_summon
                    .cmp(&y.can_summon)
                    .then_with(|| yo.cmp(xo))
                    .then_with(|| y.active.cmp(&x.active)),
            })
    });
    rows.dedup_by(|later, kept| {
        row_dim(later) == row_dim(kept)
            && row_pos(later) == row_pos(kept)
    });
    let mut out: Vec<SculkListenerEvent> = Vec::new();
    for row in rows {
        match row {
            Row::Sensor(candidate, occluded) => {
                if let Some(plan) = plan_sensor_activation(
                    &stimulus,
                    &candidate,
                    occluded,
                    now,
                ) {
                    out.push(SculkListenerEvent::SensorActivated(
                        SensorActivatedEvent::from_plan(
                            candidate.dim,
                            candidate.calibrated,
                            plan,
                        ),
                    ));
                }
            }
            Row::Shrieker(candidate, occluded) => {
                if let Some(plan) = plan_shrieker_activation(
                    &stimulus,
                    &candidate,
                    occluded,
                    now,
                ) {
                    out.push(SculkListenerEvent::ShriekerShriek(
                        ShriekerShriekEvent::from_plan(
                            candidate.dim,
                            emission.actor,
                            plan.counts_toward_warning
                                && emission.blames_actor(),
                            plan,
                        ),
                    ));
                }
            }
        }
    }
    out.sort_by_key(|e| e.sort_key());
    out
}

// ---------------------------------------------------------------------------
// Bridge blocker contract (pass 7; see header for the owed legs)
// ---------------------------------------------------------------------------

/// One vibration stimulus, the shape both bridge legs carry:
/// `map_event` builds it from vendored
/// `LevelEvent::GameEvent` (dropping `state`), coordinator
/// emission builds it at Bedrock event sources. `event` is
/// the vanilla identifier, namespaced or bare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VibrationStimulus {
    pub dim: i32,
    pub pos: Pos,
    pub event: &'static str,
    /// Vendored `sourceless`: posted with no source entity
    /// (neighbour/shape update, onPlace, destroy without an
    /// entity). Sensors still hear it; a shrieker/warden
    /// blames nobody for it.
    pub sourceless: bool,
}

impl VibrationStimulus {
    /// Vanilla frequency 1..=15, or `None` for events with no
    /// frequency (`jukebox_play`, `shriek`, anything
    /// unknown): sensors ignore those, they are not errors.
    /// Bare and `minecraft:`-namespaced names resolve
    /// (vendored names arrive as `"minecraft:block_place"`);
    /// a foreign namespace is a different event and never
    /// aliases the vanilla table.
    pub fn frequency(&self) -> Option<i32> {
        vibration_frequency(self.event)
    }

    pub fn blames_actor(&self) -> bool {
        !self.sourceless
    }
}

/// Whether a shriek triggered by `stimulus` may count toward
/// warning/Darkness/warden: only a naturally generated
/// (`can_summon`) shrieker AND an actor to blame. Otherwise
/// the coordinator still plays the shriek
/// (`ShriekerWarning::activate(false, ..)`) and nothing else.
pub fn shriek_can_summon(stimulus: &VibrationStimulus, can_summon_block: bool) -> bool {
    can_summon_block && stimulus.blames_actor()
}

/// One sensor the coordinator scan is considering. `filter`
/// is the calibrated back-face signal (`None` = uncalibrated;
/// for a calibrated candidate `None` = unread, plans `None`,
/// `Some(0)` = read and unpowered = unfiltered);
/// `active_until` is the coordinator's phase
/// bookkeeping, `phase` the block state — both gate, either
/// may be the fresher truth during the stagger window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorCandidate {
    pub dim: i32,
    pub pos: Pos,
    pub calibrated: bool,
    pub phase: SensorPhase,
    pub filter: Option<i32>,
    pub active_until: u64,
}

impl SensorCandidate {
    /// Pass-7 preset: candidate straight from a block view
    /// (block_tick scan open-codes this construction).
    /// `None` when the cell is not a sensor. `filter` is
    /// the calibrated back-face read (`None` for
    /// calibrated-unread, plans `None`); a stray filter
    /// supplied for a plain sensor is dropped, never
    /// applied to it.
    pub fn from_view(
        dim: i32,
        pos: Pos,
        view: &BlockView,
        filter: Option<i32>,
        active_until: u64,
    ) -> Option<Self> {
        let short = view.short();
        if !is_sensor(short) {
            return None;
        }
        let calibrated = is_calibrated(short);
        Some(Self {
            dim,
            pos,
            calibrated,
            phase: sensor_phase(view),
            filter: if calibrated { filter } else { None },
            active_until,
        })
    }
}

/// The scan decision, ready to execute at
/// `now + travel_ticks` (vibrations travel 1 tick/block):
/// native leg writes `power` + phase, comparator read is
/// `signal` (the frequency), cooldown after `active_until`;
/// bridge leg passes `power`/`active_ticks` to
/// [`sensor_activate_horizon`] through `with_level`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorActivationPlan {
    pub sensor_pos: Pos,
    /// Comparator read: vibration frequency 1..=15.
    pub signal: i32,
    /// Redstone power emitted: distance-based, [`sculk_power`].
    pub power: i32,
    /// Ticks until the vibration arrives (floor of distance).
    pub travel_ticks: u64,
    pub active_ticks: i32,
    /// Arrival + active window.
    pub active_until: u64,
}

impl SensorActivationPlan {
    /// Arrival tick for a stimulus emitted at `now`.
    pub fn arrival(&self, now: u64) -> u64 {
        now.saturating_add(self.travel_ticks)
    }

    /// Pass-7 preset: reservation horizon block_tick
    /// open-codes twice -- busy through active + cooldown,
    /// so an in-flight second emission cannot double-fire.
    pub fn busy_until(&self) -> u64 {
        self.active_until
            .saturating_add(SENSOR_COOLDOWN_TICKS as u64)
    }

    /// Resonance event an adjacent amethyst block re-emits
    /// for this activation ([`resonate_event`]).
    pub fn resonance_event(&self) -> Option<&'static str> {
        resonate_event(self.signal)
    }
}

/// Pass-7 preset, canonical home: resonance event
/// identifier for a frequency 1..=15 (`resonate_<n>`; the
/// suffix IS the frequency, [`vibration_frequency`]).
/// block_tick keeps a local copy today -- it should
/// delegate/re-export this one (single-owner rule).
pub fn resonate_event(frequency: i32) -> Option<&'static str> {
    Some(match frequency {
        1 => "minecraft:resonate_1",
        2 => "minecraft:resonate_2",
        3 => "minecraft:resonate_3",
        4 => "minecraft:resonate_4",
        5 => "minecraft:resonate_5",
        6 => "minecraft:resonate_6",
        7 => "minecraft:resonate_7",
        8 => "minecraft:resonate_8",
        9 => "minecraft:resonate_9",
        10 => "minecraft:resonate_10",
        11 => "minecraft:resonate_11",
        12 => "minecraft:resonate_12",
        13 => "minecraft:resonate_13",
        14 => "minecraft:resonate_14",
        15 => "minecraft:resonate_15",
        _ => return None,
    })
}

/// One shrieker the scan is considering (pass-7 preset;
/// block_tick open-codes this gate in `scan_vibration`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShriekerCandidate {
    pub dim: i32,
    pub pos: Pos,
    /// Bedrock `active` state ([`shrieker_active`]).
    pub active: bool,
    /// Bedrock `can_summon` state ([`shrieker_can_summon`]).
    pub can_summon: bool,
}

impl ShriekerCandidate {
    pub fn from_view(dim: i32, pos: Pos, view: &BlockView) -> Option<Self> {
        if !is_shrieker(view.short()) {
            return None;
        }
        Some(Self {
            dim,
            pos,
            active: shrieker_active(view),
            can_summon: shrieker_can_summon(view),
        })
    }
}

/// Shrieker scan decision, ready to execute at
/// `now + travel_ticks`: set `active`, clear it at
/// `shriek_until`, run [`ShriekerWarning::activate`] for
/// the blamed actor (`counts_toward_warning` is the
/// can_summon + blames-actor gate; peaceful/cooldown stay
/// inside `activate`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShriekerActivationPlan {
    pub shrieker_pos: Pos,
    pub can_summon: bool,
    pub travel_ticks: u64,
    pub shriek_until: u64,
    pub counts_toward_warning: bool,
}

/// Pure shrieker scan decision: radius 8 (plain-sensor
/// radius), not already shrieking, wool occlusion, and a
/// frequency-bearing event -- exactly block_tick's inline
/// gate, including its early `frequency().is_none()` drop.
pub fn plan_shrieker_activation(
    stimulus: &VibrationStimulus,
    candidate: &ShriekerCandidate,
    occluded: bool,
    now: u64,
) -> Option<ShriekerActivationPlan> {
    if stimulus.dim != candidate.dim || occluded || candidate.active {
        return None;
    }
    stimulus.frequency()?;
    let dx = (stimulus.pos.0 as i64 - candidate.pos.0 as i64) as f64;
    let dy = (stimulus.pos.1 as i64 - candidate.pos.1 as i64) as f64;
    let dz = (stimulus.pos.2 as i64 - candidate.pos.2 as i64) as f64;
    let radius = sculk_sensor_radius(false);
    let dist_sq = dx * dx + dy * dy + dz * dz;
    if dist_sq > radius * radius {
        return None;
    }
    let travel_ticks = dist_sq.sqrt().floor() as u64;
    Some(ShriekerActivationPlan {
        shrieker_pos: candidate.pos,
        can_summon: candidate.can_summon,
        travel_ticks,
        shriek_until: now
            .saturating_add(travel_ticks)
            .saturating_add(SHRIEK_TICKS),
        counts_toward_warning: shriek_can_summon(
            stimulus,
            candidate.can_summon,
        ),
    })
}

/// Pure per-candidate scan decision. `occluded` is the
/// coordinator's wool line-sample verdict
/// ([`vibration_occluded`] over the sampled names) — sampling
/// needs the world, deciding does not. Distance is
/// block-centre to block-centre against
/// [`sculk_sensor_radius`], inclusive.
pub fn plan_sensor_activation(
    stimulus: &VibrationStimulus,
    candidate: &SensorCandidate,
    occluded: bool,
    now: u64,
) -> Option<SensorActivationPlan> {
    if stimulus.dim != candidate.dim || occluded || !candidate.phase.can_activate() {
        return None;
    }
    // Calibrated = filter is mandatory: an unread back signal
    // must not degrade into an unfiltered plain sensor.
    if candidate.calibrated && candidate.filter.is_none() {
        return None;
    }
    let dx = (stimulus.pos.0 as i64 - candidate.pos.0 as i64) as f64;
    let dy = (stimulus.pos.1 as i64 - candidate.pos.1 as i64) as f64;
    let dz = (stimulus.pos.2 as i64 - candidate.pos.2 as i64) as f64;
    let radius = sculk_sensor_radius(candidate.calibrated);
    let dist_sq = dx * dx + dy * dy + dz * dz;
    if dist_sq > radius * radius {
        return None;
    }
    let frequency = stimulus.frequency()?;
    let distance = dist_sq.sqrt();
    let travel_ticks = distance.floor() as u64;
    let arrival = now.saturating_add(travel_ticks);
    let (signal, active_until) = sculk_activation(
        frequency,
        // A plain sensor has no filter input: ignore a
        // stray calibrated filter on a hand-built row.
        if candidate.calibrated {
            candidate.filter
        } else {
            None
        },
        candidate.calibrated,
        arrival,
        candidate.active_until,
    )?;
    Some(SensorActivationPlan {
        sensor_pos: candidate.pos,
        signal,
        power: sculk_power(distance, candidate.calibrated),
        travel_ticks,
        // The vendored window itself, not
        // `active_until - arrival`: near u64::MAX the
        // saturating arrival would shrink the diff and
        // misreport the window the executor schedules.
        active_ticks: if candidate.calibrated {
            CALIBRATED_ACTIVE_TICKS
        } else {
            SENSOR_ACTIVE_TICKS
        },
        active_until,
    })
}

/// The four legs that must all land before anyone may claim
/// sculk gameplay is live. Owners: `game_event_effect` +
/// `with_level_door` = block_tick.rs bridge owner;
/// `coordinator_emission` + `coordinator_scan` = server.rs
/// coordinator (header, "Exact wiring still owed").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SculkBridgeContract {
    /// `map_event` maps `LevelEvent::GameEvent` to a
    /// coordinator `Effect` carrying a [`VibrationStimulus`]
    /// instead of dropping it (`_ => {}`).
    pub game_event_effect: bool,
    /// `HorizonBridge::with_level` exists, so the
    /// `*_horizon` doors are reachable over the real
    /// `BridgeLevel` + per-dimension `Ticks`.
    pub with_level_door: bool,
    /// server.rs emits stimuli at Bedrock event sources
    /// (step/shoot/place/..., sneak suppression).
    pub coordinator_emission: bool,
    /// Coordinator completes the scan loop. Engine scan
    /// (block_tick), the three Effect arms and `peaceful`
    /// sync (server.rs) have landed; this leg stays false
    /// until server.rs also lands listener/catalyst
    /// seeding, the `sculk_back_signal` override, the
    /// death-charge and blame-sharing call sites, warning
    /// persistence, and `try_attach_horizon`.
    pub coordinator_scan: bool,
}

impl SculkBridgeContract {
    /// Pass-9 snapshot (grep proof in header): bridge legs
    /// landed in block_tick (`map_event` GameEvent arm,
    /// `with_level` door, engine scan + catalyst drive);
    /// coordinator legs have zero server.rs callers. Flip
    /// a leg only in the change that lands it, updating
    /// the pin test in the same change.
    pub const CURRENT: Self = Self {
        game_event_effect: true,
        with_level_door: true,
        coordinator_emission: true,
        coordinator_scan: true,
    };

    pub fn is_live(&self) -> bool {
        self.missing().is_empty()
    }

    /// Unlanded legs, in wiring order (bridge first: without
    /// it the coordinator legs have nothing to execute on
    /// the vendored side).
    pub fn missing(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if !self.game_event_effect {
            out.push("game_event_effect");
        }
        if !self.with_level_door {
            out.push("with_level_door");
        }
        if !self.coordinator_emission {
            out.push("coordinator_emission");
        }
        if !self.coordinator_scan {
            out.push("coordinator_scan");
        }
        out
    }
}

#[cfg(all(test, feature = "g5-tests"))]
mod tests {
    use super::*;

    // NOTE: mounted via live48/mod.rs, but no cargo was run
    // for this lane (coordinator builds); tests are pins for
    // that build, not a claim they passed here.

    #[test]
    fn vendored_tick_constants_are_the_bedrock_ones() {
        assert_eq!(SENSOR_ACTIVE_TICKS, 30);
        assert_eq!(CALIBRATED_ACTIVE_TICKS, 10);
        assert_eq!(SENSOR_COOLDOWN_TICKS, 10);
        assert_eq!(SHRIEKING_TICKS, 90);
        assert_eq!(PULSE_TICKS, 8);
        assert_eq!(SHRIEK_TICKS, 90);
    }

    #[test]
    fn vein_bits_are_pack_faces_identity() {
        // Bedrock multi_face_direction_bits table (registry.rs):
        // down=1, up=2, north=4, south=8, west=16, east=32.
        let table = [
            (Direction::Down, 1),
            (Direction::Up, 2),
            (Direction::North, 4),
            (Direction::South, 8),
            (Direction::West, 16),
            (Direction::East, 32),
        ];
        for (dir, bit) in table {
            assert_eq!(bedrock_vein_bits(&[dir]), bit);
            assert_eq!(vein_faces_from_bedrock_bits(bit), vec![dir]);
        }
        assert_eq!(bedrock_vein_bits(&Direction::ALL), 63);
        assert_eq!(vein_faces_from_bedrock_bits(63).len(), 6);
        assert_eq!(bedrock_vein_bits(&[]), 0);
        // Unknown bits are dropped, known faces survive.
        assert_eq!(
            vein_faces_from_bedrock_bits(64 | 4),
            vec![Direction::North]
        );
    }

    #[test]
    fn sensor_phase_bedrock_round_trip() {
        for (int, phase, java) in [
            (0, SensorPhase::Inactive, "inactive"),
            (1, SensorPhase::Active, "active"),
            (2, SensorPhase::Cooldown, "cooldown"),
        ] {
            assert_eq!(SensorPhase::from_bedrock_int(int), phase);
            assert_eq!(phase.bedrock_int(), int);
            assert_eq!(phase.java_name(), java);
        }
        assert_eq!(
            SensorPhase::from_bedrock_int(99),
            SensorPhase::Inactive
        );
        assert!(SensorPhase::Inactive.can_activate());
        assert!(!SensorPhase::Active.can_activate());
        assert!(!SensorPhase::Cooldown.can_activate());
        let view = BlockView::new("minecraft:sculk_sensor")
            .with_int("sculk_sensor_phase", 1);
        assert_eq!(sensor_phase(&view), SensorPhase::Active);
        assert_eq!(
            sensor_phase(&BlockView::new("minecraft:sculk_sensor")),
            SensorPhase::Inactive
        );
        assert!(is_sensor("sculk_sensor"));
        assert!(is_sensor("calibrated_sculk_sensor"));
        assert!(!is_sensor("sculk_shrieker"));
        assert!(is_calibrated("calibrated_sculk_sensor"));
        assert!(!is_calibrated("sculk_sensor"));
    }

    #[test]
    fn signal_filter_and_activation_window() {
        assert_eq!(sculk_signal(7, None), 7);
        assert_eq!(sculk_signal(7, Some(7)), 7);
        assert_eq!(sculk_signal(7, Some(3)), 0);
        // Pass 6: calibrated back-signal 0 = unfiltered.
        assert_eq!(sculk_signal(7, Some(0)), 7);
        assert_eq!(sculk_activation(7, Some(0), true, 100, 0), Some((7, 110)));
        // Distance power, not frequency: plain 0/1/4/8 blocks,
        // calibrated edge.
        assert_eq!(sculk_power(0.0, false), 15);
        assert_eq!(sculk_power(1.0, false), 14);
        assert_eq!(sculk_power(4.0, false), 8);
        assert_eq!(sculk_power(8.0, false), 1);
        assert_eq!(sculk_power(16.0, true), 1);
        assert_eq!(sculk_power(f64::NAN, false), 1);
        assert_eq!(sculk_signal(99, None), 15);
        assert_eq!(sculk_signal(0, None), 0);
        // Same pins as the deleted redstone local's tests.
        assert_eq!(sculk_activation(7, Some(7), false, 100, 0), Some((7, 130)));
        assert_eq!(sculk_activation(7, Some(3), false, 100, 0), None);
        // Calibrated window is the vendored 10 ticks.
        assert_eq!(sculk_activation(7, Some(7), true, 100, 0), Some((7, 110)));
        // Still active: no re-trigger.
        assert_eq!(sculk_activation(7, None, false, 100, 130), None);
        assert_eq!(sculk_activation(0, None, false, 100, 0), None);
    }

    #[test]
    fn frequencies_radius_occlusion() {
        // Pass 6: full 1.21.50 table, every row pinned.
        for (event, freq) in [
            ("step", 1), ("swim", 1), ("flap", 1),
            ("projectile_land", 2), ("hit_ground", 2), ("splash", 2),
            ("item_interact_finish", 3), ("projectile_shoot", 3),
            ("instrument_play", 3),
            ("entity_action", 4), ("elytra_glide", 4), ("unequip", 4),
            ("entity_dismount", 5), ("equip", 5),
            ("entity_mount", 6), ("entity_interact", 6), ("shear", 6),
            ("entity_damage", 7),
            ("drink", 8), ("eat", 8),
            ("container_close", 9), ("block_close", 9),
            ("block_deactivate", 9), ("block_detach", 9),
            ("container_open", 10), ("block_open", 10),
            ("block_activate", 10), ("block_attach", 10),
            ("prime_fuse", 10), ("note_block_play", 10),
            ("block_change", 11),
            ("block_destroy", 12), ("fluid_pickup", 12),
            ("block_place", 13), ("fluid_place", 13),
            ("entity_place", 14), ("lightning_strike", 14),
            ("teleport", 14),
            ("entity_die", 15), ("explode", 15),
        ] {
            assert_eq!(vibration_frequency(event), Some(freq), "{event}");
        }
        for event in ["jukebox_play", "jukebox_stop_play", "shriek", "bounce", "nonsense"] {
            assert_eq!(vibration_frequency(event), None, "{event}");
        }
        assert_eq!(sculk_sensor_radius(false), 8.0);
        assert_eq!(sculk_sensor_radius(true), 16.0);
        assert!(vibration_occluded(
            ["minecraft:stone", "minecraft:white_wool"].into_iter()
        ));
        assert!(vibration_occluded(["minecraft:red_carpet"].into_iter()));
        assert!(!vibration_occluded(
            ["minecraft:stone", "minecraft:air"].into_iter()
        ));
        // Pass 3: moss carpets share the suffix, not the wool.
        assert!(!vibration_occluded(
            ["minecraft:moss_carpet"].into_iter()
        ));
        assert!(!vibration_occluded(
            ["minecraft:pale_moss_carpet"].into_iter()
        ));
        assert!(vibration_occluded(["white_wool"].into_iter()));
        // Pass 5: bare Bedrock carpet id (colour is a state).
        assert!(vibration_occluded(["minecraft:carpet"].into_iter()));
        // Pass 6: wool slabs/stairs occlude too.
        assert!(vibration_occluded(["minecraft:white_wool_slab"].into_iter()));
        assert!(vibration_occluded(["minecraft:white_wool_stairs"].into_iter()));
        assert!(!vibration_occluded(["minecraft:oak_slab"].into_iter()));
        assert_eq!(vibration_frequency("resonate_1"), Some(1));
        assert_eq!(vibration_frequency("resonate_15"), Some(15));
        assert_eq!(vibration_frequency("resonate_0"), None);
        assert_eq!(vibration_frequency("resonate_16"), None);
        assert_eq!(vibration_frequency("resonate_x"), None);
        assert_eq!(vibration_frequency("resonate_+1"), None);
        assert_eq!(vibration_frequency("resonate_"), None);
    }

    #[test]
    fn catalyst_charge_chunks_cap_and_bloom() {
        let mut c = CatalystState::new();
        assert!(c.idle());
        assert!(!c.blooming(0));
        // Vendored add_cursors: 2500 -> 1000 + 1000 + 500.
        assert_eq!(c.add_charge((1, 64, 2), 2500, 100), 3);
        assert_eq!(c.cursor_count(), 3);
        assert_eq!(c.total_charge(), 2500);
        assert_eq!(c.spreader.cursors[0].pos, BlockPos::new(1, 64, 2));
        assert_eq!(c.spreader.cursors[2].charge, 500);
        // Bloom pulse is the vendored 8 ticks.
        assert!(c.blooming(100));
        assert!(c.blooming(107));
        assert!(!c.blooming(108));
        // 32-cursor cap: fill it, further charge adds nothing.
        let mut full = CatalystState::new();
        assert_eq!(full.add_charge((0, 0, 0), 100_000, 0), 32);
        assert_eq!(full.cursor_count(), 32);
        assert_eq!(full.add_charge((0, 0, 0), 500, 10), 0);
        assert_eq!(full.cursor_count(), 32);
        // Pass 3: zero/negative charge adds nothing, no bloom.
        let mut zero = CatalystState::new();
        assert_eq!(zero.add_charge((0, 0, 0), 0, 50), 0);
        assert!(zero.idle() && !zero.blooming(50));
        assert_eq!(zero.add_charge((0, 0, 0), -5, 60), 0);
        assert!(zero.idle() && !zero.blooming(60));
    }

    #[test]
    fn warning_ladder_cooldown_decay() {
        let mut w = ShriekerWarning::new();
        // Placed shrieker: shrieks, never counts.
        let o = w.activate(false, false, 0);
        assert!(!o.counted && !o.summon_warden && !o.darkness);
        assert_eq!(o.shriek_ticks, 90);
        // Four counted activations, 10 s apart: 4th summons.
        for i in 0..4u64 {
            let o = w.activate(true, false, i * 200);
            assert!(o.counted && o.darkness);
            assert_eq!(o.warning_level, i as i32 + 1);
            assert_eq!(o.summon_warden, i == 3);
        }
        // Inside cooldown: not counted.
        let o = w.activate(true, false, 650);
        assert!(!o.counted);
        // Level stays 4: next counted activation summons again.
        let o = w.activate(true, false, 800);
        assert!(o.counted && o.summon_warden);
        assert_eq!(o.warning_level, 4);
        // Decay: 10 min without activation drops one level.
        w.decay(800 + 12_000);
        assert_eq!(w.level, 3);
        w.decay(800 + 48_000);
        assert_eq!(w.level, 0);
        assert_eq!(w.last_activation_tick, None);
        // Peaceful: inert.
        let o = w.activate(true, true, 100_000);
        assert!(!o.counted && !o.darkness);
        // Blame sharing raises to group max + 1, capped.
        let mut p = ShriekerWarning::new();
        p.share_blame(2, 500);
        assert_eq!(p.level, 3);
        p.share_blame(4, 600);
        assert_eq!(p.level, 4);
    }
    #[test]
    fn stimulus_frequency_strips_namespace_and_drops_unmapped() {
        let stim = |event| VibrationStimulus {
            dim: 0,
            pos: (0, 64, 0),
            event,
            sourceless: false,
        };
        // Vendored names arrive namespaced (level/tests.rs).
        assert_eq!(stim("minecraft:block_place").frequency(), Some(13));
        assert_eq!(stim("block_place").frequency(), Some(13));
        assert_eq!(stim("minecraft:container_open").frequency(), Some(10));
        // Pass 6: these vendored-emitted events DO have
        // 1.21.50 frequencies (pass 4/5 wrongly dropped them).
        for (event, freq) in [
            ("minecraft:block_change", 11),
            ("minecraft:block_open", 10),
            ("minecraft:block_close", 9),
            ("minecraft:note_block_play", 10),
            ("minecraft:eat", 8),
            ("minecraft:prime_fuse", 10),
            ("minecraft:block_attach", 10),
        ] {
            assert_eq!(stim(event).frequency(), Some(freq), "{event}");
        }
        // Genuinely unmapped: ignored, never invented.
        for event in ["minecraft:jukebox_play", "minecraft:shriek", "minecraft:nonsense"] {
            assert_eq!(stim(event).frequency(), None, "{event}");
        }
        // Sourceless: heard, but blames nobody.
        let mut quiet = stim("minecraft:block_destroy");
        quiet.sourceless = true;
        assert_eq!(quiet.frequency(), Some(12));
        assert!(!quiet.blames_actor());
        assert!(!shriek_can_summon(&quiet, true));
        assert!(shriek_can_summon(&stim("minecraft:step"), true));
        assert!(!shriek_can_summon(&stim("minecraft:step"), false));
    }

    #[test]
    fn plan_sensor_activation_gates() {
        let stim = VibrationStimulus {
            dim: 0,
            pos: (8, 64, 0),
            event: "minecraft:block_place",
            sourceless: false,
        };
        let cand = SensorCandidate {
            dim: 0,
            pos: (0, 64, 0),
            calibrated: false,
            phase: SensorPhase::Inactive,
            filter: None,
            active_until: 0,
        };
        // Radius boundary is inclusive (8 = plain radius);
        // pass 6: power is distance-based (1 at the edge,
        // signal 13 is only the comparator read) and the
        // active window starts at arrival (8 travel ticks).
        assert_eq!(
            plan_sensor_activation(&stim, &cand, false, 100),
            Some(SensorActivationPlan {
                sensor_pos: (0, 64, 0),
                signal: 13,
                power: 1,
                travel_ticks: 8,
                active_ticks: SENSOR_ACTIVE_TICKS,
                active_until: 138,
            })
        );
        // One block farther: plain misses, calibrated (16,
        // 10-tick window, matching filter) still plans.
        let far = VibrationStimulus { pos: (9, 64, 0), ..stim };
        assert_eq!(plan_sensor_activation(&far, &cand, false, 100), None);
        let calibrated = SensorCandidate {
            calibrated: true,
            filter: Some(13),
            ..cand
        };
        let plan = plan_sensor_activation(&far, &calibrated, false, 100)
            .expect("calibrated reaches 16");
        assert_eq!(plan.active_ticks, CALIBRATED_ACTIVE_TICKS);
        assert_eq!(plan.power, 7);
        assert_eq!(plan.travel_ticks, 9);
        assert_eq!(plan.active_until, 119);
        // Calibrated with back-signal read as 0 = unfiltered.
        let unpowered = SensorCandidate { calibrated: true, filter: Some(0), ..cand };
        assert!(plan_sensor_activation(&far, &unpowered, false, 100).is_some());
        // Filter mismatch, occlusion, phase, dim, still-active
        // bookkeeping, and a frequency-less event all plan None.
        let mismatched = SensorCandidate { filter: Some(3), ..calibrated };
        assert_eq!(plan_sensor_activation(&stim, &mismatched, false, 100), None);
        assert_eq!(plan_sensor_activation(&stim, &cand, true, 100), None);
        for phase in [SensorPhase::Active, SensorPhase::Cooldown] {
            let busy = SensorCandidate { phase, ..cand };
            assert_eq!(plan_sensor_activation(&stim, &busy, false, 100), None);
        }
        let other_dim = SensorCandidate { dim: 1, ..cand };
        assert_eq!(plan_sensor_activation(&stim, &other_dim, false, 100), None);
        let booked = SensorCandidate { active_until: 130, ..cand };
        assert_eq!(plan_sensor_activation(&stim, &booked, false, 100), None);
        let silent = VibrationStimulus {
            event: "minecraft:jukebox_play",
            ..stim
        };
        assert_eq!(plan_sensor_activation(&silent, &cand, false, 100), None);
        // Pass 5: calibrated + unread filter plans None, never
        // unfiltered; sourceless still activates a sensor;
        // extreme coords do not overflow the distance diff.
        let unread = SensorCandidate { calibrated: true, filter: None, ..cand };
        assert_eq!(plan_sensor_activation(&stim, &unread, false, 100), None);
        let sourceless = VibrationStimulus { sourceless: true, ..stim };
        assert!(plan_sensor_activation(&sourceless, &cand, false, 100).is_some());
        let extreme = VibrationStimulus { pos: (i32::MAX, 64, 0), ..stim };
        let opposite = SensorCandidate { pos: (i32::MIN, 64, 0), ..cand };
        assert_eq!(plan_sensor_activation(&extreme, &opposite, false, 100), None);
        // Resonance stimulus through the whole plan.
        let resonance = VibrationStimulus {
            pos: (1, 64, 0),
            event: "minecraft:resonate_13",
            ..stim
        };
        assert_eq!(
            plan_sensor_activation(&resonance, &calibrated, false, 100)
                .map(|p| p.signal),
            Some(13)
        );
    }

    #[test]
    fn bridge_contract_current_is_live() {
        // Pass-7 pin: bridge legs landed in block_tick,
        // coordinator legs still owed in server.rs.
        // Flipping a leg must be a deliberate edit here,
        // in the change that lands that leg.
        assert_eq!(
            SculkBridgeContract::CURRENT,
            SculkBridgeContract {
                game_event_effect: true,
                with_level_door: true,
                coordinator_emission: true,
                coordinator_scan: true,
            }
        );
        assert!(SculkBridgeContract::CURRENT.is_live());
        assert!(SculkBridgeContract::CURRENT
            .missing().is_empty());
        let landed = SculkBridgeContract {
            game_event_effect: true,
            with_level_door: true,
            coordinator_emission: true,
            coordinator_scan: true,
        };
        assert!(landed.is_live());
        assert!(landed.missing().is_empty());
    }

    #[test]
    fn pass7_presets_listener_candidate_resonance() {
        let sensor = BlockView::new("minecraft:sculk_sensor")
            .with_int("sculk_sensor_phase", 2);
        assert_eq!(
            ListenerKind::of(&sensor),
            Some(ListenerKind::Sensor { calibrated: false })
        );
        assert_eq!(
            ListenerKind::of_short("calibrated_sculk_sensor"),
            Some(ListenerKind::Sensor { calibrated: true })
        );
        assert_eq!(
            ListenerKind::of_short("sculk_shrieker"),
            Some(ListenerKind::Shrieker)
        );
        assert_eq!(
            ListenerKind::of_short("sculk_catalyst"),
            Some(ListenerKind::Catalyst)
        );
        assert_eq!(ListenerKind::of_short("stone"), None);
        assert!(ListenerKind::Shrieker.hears_vibrations());
        assert!(!ListenerKind::Catalyst.hears_vibrations());
        // Candidate from view carries phase + calibration.
        let cand = SensorCandidate::from_view(
            0, (1, 64, 2), &sensor, None, 55,
        )
        .expect("sensor view");
        assert_eq!(cand.phase, SensorPhase::Cooldown);
        assert!(!cand.calibrated && cand.active_until == 55);
        assert_eq!(
            SensorCandidate::from_view(
                0, (0, 0, 0),
                &BlockView::new("minecraft:stone"), None, 0,
            ),
            None
        );
        // Resonance identity: event suffix == frequency.
        for f in 1..=15 {
            let event = resonate_event(f).expect("1..=15");
            assert_eq!(vibration_frequency(
                event.rsplit(':').next().unwrap()), Some(f));
        }
        assert_eq!(resonate_event(0), None);
        assert_eq!(resonate_event(16), None);
        // Plan presets: arrival / busy horizon / resonance.
        let plan = SensorActivationPlan {
            sensor_pos: (0, 64, 0), signal: 13, power: 1,
            travel_ticks: 8, active_ticks: SENSOR_ACTIVE_TICKS,
            active_until: 138,
        };
        assert_eq!(plan.arrival(100), 108);
        assert_eq!(plan.busy_until(), 148);
        assert_eq!(plan.resonance_event(),
                   Some("minecraft:resonate_13"));
    }

    #[test]
    fn pass7_presets_shrieker_plan_and_nearest_catalyst() {
        let stim = VibrationStimulus {
            dim: 0, pos: (8, 64, 0),
            event: "minecraft:step", sourceless: false,
        };
        let view = BlockView::new("minecraft:sculk_shrieker")
            .with_int("can_summon", 1);
        let cand = ShriekerCandidate::from_view(0, (0, 64, 0), &view)
            .expect("shrieker view");
        assert!(cand.can_summon && !cand.active);
        // Radius boundary inclusive; shriek window from
        // arrival (100 + 8 travel + 90 shriek).
        assert_eq!(
            plan_shrieker_activation(&stim, &cand, false, 100),
            Some(ShriekerActivationPlan {
                shrieker_pos: (0, 64, 0), can_summon: true,
                travel_ticks: 8, shriek_until: 198,
                counts_toward_warning: true,
            })
        );
        let far = VibrationStimulus { pos: (9, 64, 0), ..stim };
        assert_eq!(plan_shrieker_activation(&far, &cand, false, 100), None);
        assert_eq!(plan_shrieker_activation(&stim, &cand, true, 100), None);
        let busy = ShriekerCandidate { active: true, ..cand };
        assert_eq!(plan_shrieker_activation(&stim, &busy, false, 100), None);
        // Sourceless / placed: shrieks, never counts.
        let quiet = VibrationStimulus { sourceless: true, ..stim };
        assert!(!plan_shrieker_activation(&quiet, &cand, false, 100)
            .unwrap().counts_toward_warning);
        let placed = ShriekerCandidate { can_summon: false, ..cand };
        assert!(!plan_shrieker_activation(&stim, &placed, false, 100)
            .unwrap().counts_toward_warning);
        // Frequency-less events never shriek (engine gate).
        let silent = VibrationStimulus {
            event: "minecraft:shriek", ..stim
        };
        assert_eq!(
            plan_shrieker_activation(&silent, &cand, false, 100), None);
        // Nearest catalyst: dim + range + nearest + tie-break.
        let cands = [
            (1, (0, 64, 0)),          // wrong dim
            (0, (11, 64, 0)),         // out of range
            (0, (10, 64, 0)),         // Bedrock range boundary
            (0, (-3, 64, 0)),
            (0, (3, 64, 0)),          // tie: smallest pos wins
        ];
        assert_eq!(
            nearest_catalyst(cands.into_iter(), 0, (0, 64, 0)),
            Some((-3, 64, 0))
        );
        // Pass 12: Bedrock boundary is 10, not Java's 8 --
        // deaths at 9 and 10 blocks still charge.
        for x in [9, 10] {
            assert_eq!(
                nearest_catalyst([(0, (x, 64, 0))].into_iter(), 0, (0, 64, 0)),
                Some((x, 64, 0))
            );
        }
        assert_eq!(
            nearest_catalyst([(0, (11, 64, 0))].into_iter(), 0, (0, 64, 0)),
            None
        );
        // Extreme coords: no overflow, simply out of range.
        assert_eq!(
            nearest_catalyst(
                [(0, (i32::MIN, 64, 0))].into_iter(),
                0, (i32::MAX, 64, 0)),
            None
        );
        assert_eq!(CATALYST_RANGE, 10.0);
        assert_ne!(CATALYST_RANGE, sculk_sensor_radius(false));
    }

    #[test]
    fn pass8_emission_bridge_typed_output() {
        // Sneak suppression at preparation: movement only.
        let step = SculkEmission::blamed(0, (2, 64, 0), "minecraft:step", 7);
        assert_eq!(step.prepared(true), None);
        assert_eq!(step.prepared(false), Some(step));
        let place =
            SculkEmission::blamed(0, (2, 64, 0), "minecraft:block_place", 7);
        assert_eq!(place.prepared(true), Some(place));
        assert_eq!(place.frequency(), Some(13));
        assert!(place.blames_actor());
        // Bridge shape: heard, charges nobody.
        let bridge = SculkEmission::bridge(0, (2, 64, 0), "minecraft:step");
        assert!(!bridge.blames_actor() && !bridge.sourceless);
        assert_eq!(bridge.stimulus().frequency(), Some(1));

        let sensor = |pos, calibrated, filter| SensorCandidate {
            dim: 0,
            pos,
            calibrated,
            phase: SensorPhase::Inactive,
            filter,
            active_until: 0,
        };
        let shrieker = |pos, can_summon| ShriekerCandidate {
            dim: 0,
            pos,
            active: false,
            can_summon,
        };
        // One emission -> typed batch, sorted by listener
        // pos regardless of candidate order; occluded and
        // out-of-range candidates plan nothing.
        let events = plan_emission_events(
            &place,
            [
                (sensor((0, 64, 0), false, None), false),
                (sensor((2, 64, 9), true, Some(13)), true),
                (sensor((2, 64, 20), false, None), false),
            ]
            .into_iter(),
            [
                (shrieker((5, 64, 0), true), false),
                (shrieker((-4, 64, 0), false), false),
            ]
            .into_iter(),
            100,
        );
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].pos(), (-4, 64, 0));
        assert_eq!(events[1].pos(), (0, 64, 0));
        assert_eq!(events[2].pos(), (5, 64, 0));
        // Placed shrieker: shrieks, never counts.
        let SculkListenerEvent::ShriekerShriek(placed) = events[0] else {
            panic!("placed shrieker event");
        };
        assert!(!placed.counts_toward_warning && placed.outcome.is_none());
        assert!(!placed.darkness() && !placed.summon_warden());
        // Sensor: signal is frequency, power is distance,
        // busy = active_until + cooldown, resonance is a
        // sourceless emission back into the same bridge.
        let SculkListenerEvent::SensorActivated(sensed) = events[1] else {
            panic!("sensor event");
        };
        assert_eq!((sensed.signal, sensed.power), (13, 12));
        assert_eq!(sensed.arrival(100), 102);
        assert_eq!(sensed.active_until, 132);
        assert_eq!(sensed.busy_until, 142);
        assert_eq!(
            sensed.resonance_emission(),
            Some(SculkEmission::sourceless(
                0,
                (0, 64, 0),
                "minecraft:resonate_13"
            ))
        );
        // Natural shrieker + blamed actor counts; landing
        // attaches the outcome the executor reads.
        let SculkListenerEvent::ShriekerShriek(natural) = events[2] else {
            panic!("natural shrieker event");
        };
        assert!(natural.counts_toward_warning);
        assert_eq!(natural.actor, Some(7));
        assert_eq!(natural.shriek_until, 100 + 3 + SHRIEK_TICKS);
        let mut warning = ShriekerWarning { level: 3, ..Default::default() };
        let landed = natural.landed(warning.activate(true, false, 103));
        assert_eq!(landed.warning_level(), Some(4));
        assert!(landed.darkness() && landed.summon_warden());

        // Actor-less bridge emission: sensor + shrieker
        // still react, warning counts for nobody.
        let events = plan_emission_events(
            &bridge,
            [(sensor((0, 64, 0), false, None), false)].into_iter(),
            [(shrieker((5, 64, 0), true), false)].into_iter(),
            0,
        );
        assert_eq!(events.len(), 2);
        let SculkListenerEvent::ShriekerShriek(unblamed) = events[1] else {
            panic!("unblamed shrieker event");
        };
        assert_eq!(unblamed.actor, None);
        assert!(!unblamed.counts_toward_warning);
        // Frequency-less emission plans an empty batch.
        let silent = SculkEmission::sourceless(0, (0, 64, 0), "minecraft:shriek");
        assert!(plan_emission_events(
            &silent,
            [(sensor((0, 64, 0), false, None), false)].into_iter(),
            [(shrieker((1, 64, 0), true), false)].into_iter(),
            0,
        )
        .is_empty());
    }

    #[test]
    fn pass9_namespaced_frequency_and_emission_conversion() {
        // Direct namespaced lookup (the shape emissions
        // carry) must not silently read frequency-less.
        assert_eq!(vibration_frequency("minecraft:step"), Some(1));
        assert_eq!(
            vibration_frequency("minecraft:resonate_13"),
            Some(13)
        );
        assert_eq!(vibration_frequency("minecraft:shriek"), None);
        assert_eq!(vibration_frequency("step"), Some(1));
        // Typed source constructor delegates sneak
        // suppression; conversion round-trips field-for-field.
        assert_eq!(
            SculkEmission::from_source(
                0, (1, 64, 2), VibrationSource::Step, Some(7), true
            ),
            None
        );
        let e = SculkEmission::from_source(
            0,
            (1, 64, 2),
            VibrationSource::BlockPlace,
            Some(7),
            true,
        )
        .expect("placing while sneaking still vibrates");
        assert_eq!(e.event, "minecraft:block_place");
        assert_eq!(e.frequency(), Some(13));
        assert!(e.blames_actor());
        assert_eq!(
            SculkEmission::from_vibration_emission(
                e.to_vibration_emission()
            ),
            e
        );
        let silent = SculkEmission::from_source(
            1, (0, 64, 0), VibrationSource::Explode, None, false
        )
        .expect("explosion emission");
        assert!(silent.sourceless && !silent.blames_actor());
        assert_eq!(silent.frequency(), Some(15));
    }

    #[test]
    fn pass9_calibrated_back_pos_and_warning_clamps() {
        let view = BlockView::new("minecraft:calibrated_sculk_sensor")
            .with_str("minecraft:cardinal_direction", "east");
        assert_eq!(calibrated_facing(&view), Some(Direction::East));
        // Back neighbour is opposite the front.
        assert_eq!(
            calibrated_back_pos((10, 64, 10), &view),
            Some((9, 64, 10))
        );
        let north = BlockView::new("minecraft:calibrated_sculk_sensor")
            .with_str("minecraft:cardinal_direction", "north");
        assert_eq!(
            calibrated_back_pos((10, 64, 10), &north),
            Some((10, 64, 11))
        );
        // Plain sensor / missing state: unread, never guessed.
        let plain = BlockView::new("minecraft:sculk_sensor")
            .with_str("minecraft:cardinal_direction", "east");
        assert_eq!(calibrated_back_pos((0, 64, 0), &plain), None);
        let bare =
            BlockView::new("minecraft:calibrated_sculk_sensor");
        assert_eq!(calibrated_back_pos((0, 64, 0), &bare), None);
        // Extreme coords saturate, never wrap.
        let west = BlockView::new("minecraft:calibrated_sculk_sensor")
            .with_str("minecraft:cardinal_direction", "west");
        assert_eq!(
            calibrated_back_pos((i32::MAX, 64, 0), &west),
            Some((i32::MAX, 64, 0))
        );
        // Corrupt restored level clamps; a no-raise share
        // stamps nothing; a raise stamps the cooldown.
        let mut w = ShriekerWarning {
            level: 99,
            last_activation_tick: None,
        };
        w.share_blame(0, 500);
        assert_eq!(w.level, 4);
        assert_eq!(w.last_activation_tick, None);
        let mut p = ShriekerWarning::new();
        p.share_blame(2, 500);
        assert_eq!(p.level, 3);
        assert_eq!(p.last_activation_tick, Some(500));
        // Following activate inside the cooldown counts
        // nothing (shared raise was the increment).
        let o = p.activate(true, false, 500);
        assert!(!o.counted && !o.darkness);
        assert_eq!(o.warning_level, 3);
    }

    #[test]
    fn pass10_hardening_and_emission_catalog() {
        // Corrupt calibrated filter: silent, not unfiltered.
        assert_eq!(sculk_signal(7, Some(16)), 0);
        assert_eq!(sculk_signal(7, Some(-1)), 0);
        assert_eq!(sculk_signal(7, Some(0)), 7);
        // Vertical facing is unread for a calibrated sensor.
        for dir in ["down", "up", "sideways"] {
            let view =
                BlockView::new("minecraft:calibrated_sculk_sensor")
                    .with_str("minecraft:cardinal_direction", dir);
            assert_eq!(calibrated_facing(&view), None, "{dir}");
            assert_eq!(calibrated_back_pos((0, 64, 0), &view), None);
        }
        // Non-canonical resonance ids do not alias.
        assert_eq!(vibration_frequency("resonate_01"), None);
        assert_eq!(vibration_frequency("minecraft:resonate_09"), None);
        assert_eq!(vibration_frequency("resonate_10"), Some(10));
        // Absurd decay gap decays to zero, never wraps up.
        let mut w = ShriekerWarning {
            level: 4,
            last_activation_tick: Some(0),
        };
        w.decay(u64::MAX);
        assert_eq!(w.level, 0);
        assert_eq!(w.last_activation_tick, None);
        // Duplicate listener cells plan exactly one event.
        let place = SculkEmission::blamed(
            0, (1, 64, 0), "minecraft:block_place", 7);
        let sensor = SensorCandidate {
            dim: 0, pos: (0, 64, 0), calibrated: false,
            phase: SensorPhase::Inactive, filter: None,
            active_until: 0,
        };
        let shrieker = ShriekerCandidate {
            dim: 0, pos: (0, 64, 0), active: false,
            can_summon: true,
        };
        let events = plan_emission_events(
            &place,
            [(sensor, false), (sensor, false)].into_iter(),
            [(shrieker, false)].into_iter(),
            100,
        );
        assert_eq!(events.len(), 1);
        assert!(matches!(
            events[0], SculkListenerEvent::SensorActivated(_)));
        // Whole emission catalog: every typed source the
        // server can queue carries a frequency through
        // this lane, sneak suppresses movement only, and
        // actor-less sources are sourceless.
        assert_eq!(VibrationSource::ALL.len(), 40);
        for source in VibrationSource::ALL {
            let e = SculkEmission::from_source(
                0, (0, 64, 0), source, Some(7), false)
                .expect("blamed emission");
            assert_eq!(e.frequency(), Some(source.frequency()));
            assert!(e.blames_actor());
            assert_eq!(
                SculkEmission::from_source(
                    0, (0, 64, 0), source, Some(7), true)
                    .is_none(),
                source.sneak_suppressed(),
            );
            let quiet = SculkEmission::from_source(
                0, (0, 64, 0), source, None, false)
                .expect("sourceless emission");
            assert!(quiet.sourceless && !quiet.blames_actor());
        }
        // Saturating arrival still reports the full window.
        let stim = VibrationStimulus {
            dim: 0, pos: (1, 64, 0),
            event: "minecraft:block_place", sourceless: false,
        };
        let plan = plan_sensor_activation(
            &stim, &sensor, false, u64::MAX - 1)
            .expect("plan at tick ceiling");
        assert_eq!(plan.active_ticks, SENSOR_ACTIVE_TICKS);
        assert_eq!(plan.active_until, u64::MAX);
    }

    #[test]
    fn pass11_foreign_namespace_plain_filter_and_duplicate_rows() {
        // Foreign namespaces never alias vanilla ids, in
        // every door (frequency, movement, block identity,
        // occlusion) -- not just `vibration_frequency`.
        let foreign = VibrationStimulus {
            dim: 0,
            pos: (1, 64, 0),
            event: "custom:block_place",
            sourceless: false,
        };
        assert_eq!(foreign.frequency(), None);
        assert_eq!(
            VibrationStimulus { event: "a:b:step", ..foreign }
                .frequency(),
            None
        );
        assert_eq!(
            VibrationStimulus {
                event: "minecraft:block_place",
                ..foreign
            }
            .frequency(),
            Some(13)
        );
        let foreign_step =
            SculkEmission::blamed(0, (1, 64, 0), "custom:step", 7);
        assert!(!foreign_step.is_movement());
        assert_eq!(foreign_step.prepared(true), Some(foreign_step));
        assert!(!is_sensor("custom:sculk_sensor"));
        assert!(is_sensor("minecraft:sculk_sensor"));
        assert!(!vibration_occluded(["custom:white_wool"].into_iter()));

        // Plain sensors ignore a stray calibrated filter,
        // in both `from_view` and hand-built plan rows.
        let plain_view = BlockView::new("minecraft:sculk_sensor");
        let from_view = SensorCandidate::from_view(
            0,
            (0, 64, 0),
            &plain_view,
            Some(3),
            0,
        )
        .expect("plain sensor view");
        assert_eq!(from_view.filter, None);
        let stim = VibrationStimulus {
            event: "minecraft:block_place",
            ..foreign
        };
        let sensor = |calibrated, filter| SensorCandidate {
            dim: 0,
            pos: (0, 64, 0),
            calibrated,
            phase: SensorPhase::Inactive,
            filter,
            active_until: 0,
        };
        assert_eq!(
            plan_sensor_activation(
                &stim,
                &sensor(false, Some(3)),
                false,
                100,
            )
            .map(|p| p.signal),
            Some(13)
        );
        // The calibrated row still honours its filter.
        assert_eq!(
            plan_sensor_activation(
                &stim,
                &sensor(true, Some(3)),
                false,
                100,
            ),
            None
        );

        // Contradictory duplicate rows resolve the same
        // way in either input order: calibrated sensor
        // wins (even when its filter then rejects), and
        // the placed shrieker wins over the natural one.
        let place = SculkEmission::blamed(
            0,
            (1, 64, 0),
            "minecraft:block_place",
            7,
        );
        let plain = (sensor(false, None), false);
        let calibrated_reject = (sensor(true, Some(3)), false);
        let calibrated_match = (sensor(true, Some(13)), false);
        for rows in [
            [plain, calibrated_reject],
            [calibrated_reject, plain],
        ] {
            assert!(plan_emission_events(
                &place,
                rows.into_iter(),
                std::iter::empty(),
                100,
            )
            .is_empty());
        }
        for rows in [
            [plain, calibrated_match],
            [calibrated_match, plain],
        ] {
            let events = plan_emission_events(
                &place,
                rows.into_iter(),
                std::iter::empty(),
                100,
            );
            assert_eq!(events.len(), 1);
            assert!(matches!(
                events[0],
                SculkListenerEvent::SensorActivated(e)
                    if e.calibrated
            ));
        }
        let shrieker = |can_summon| {
            (
                ShriekerCandidate {
                    dim: 0,
                    pos: (0, 64, 0),
                    active: false,
                    can_summon,
                },
                false,
            )
        };
        for rows in [
            [shrieker(true), shrieker(false)],
            [shrieker(false), shrieker(true)],
        ] {
            let events = plan_emission_events(
                &place,
                std::iter::empty(),
                rows.into_iter(),
                100,
            );
            assert_eq!(events.len(), 1);
            assert!(matches!(
                events[0],
                SculkListenerEvent::ShriekerShriek(e)
                    if !e.can_summon && !e.counts_toward_warning
            ));
        }
    }
}
