//! `VillageSiege`: at midnight one night in ten, 20 zombie spawn
//! attempts run one every three ticks (two waiting ticks between
//! attempts, 60 ticks in all) near a village 32 blocks from a
//! player standing in it.
//!
//! Bedrock status (2026-12-17 EDIT, unrun — not PASS, not
//! phone-proven): this module is the single owner of the siege
//! decision and run shape. `src/server.rs`
//! `Game::tick_village_siege` drives [`tick`] every server tick
//! through a Bedrock-shaped [`SiegeLevel`] adapter over the held
//! `DirectVillagerState` siege state (lent via `siege_mut`):
//! night roll (Horizon `State`-latched once per night, caught
//! up if the midnight tick was jumped/frozen past) / day
//! clear, setup spot choice, the 3-tick cadence
//! (`next_spawn_time` 2 counts the two waiting ticks)
//! and the 20-zombie count all execute here, and each zombie
//! spawns through `Game::spawn_mob` with output effect. The
//! former server duplicate (`siege_try_setup` /
//! `siege_find_spawn_pos` plus the `siege_spot` /
//! `siege_zombies_to_spawn` / `siege_next_spawn_in` /
//! `siege_setup_done` counters) is deleted; the adapter only
//! measures Bedrock facts (players, POI `is_village` — which
//! itself calls [`is_village`] here — surface height, spawn
//! column passability) and draws from the server RNG.
//! Harmonization, stated plainly: the trait no longer extends
//! `custom_spawner::CustomSpawnerLevel` (typed on the
//! horizon-client `World`/`JoinList<Mob>` the Bedrock server
//! does not hold); the Horizon constants/branches live here,
//! the facts are Bedrock-measured. Named parked facts, never
//! fabricated: the `without_zombie_sieges` biome tag and the
//! full Horizon spawn-rules check have no server-side table, so
//! the adapter reports no biome exclusion and validates spawn
//! columns by village section + solid ground + two air cells;
//! zombie finalize-at-origin local difficulty is not modelled
//! (`spawn_mob` difficulty path instead); the siege-cancelled
//! mod event has no Bedrock source, so it never cancels.
//! EXBY DECISION A APPLIED (2026-12-18): zombie siege is
//! Java/Horizon behaviour and Bedrock vanilla has none, so
//! it is off by default behind an opt-in config (option A;
//! option B, live as an approved divergence, was not
//! picked and its gate state is deleted). The production
//! adapter in `src/server.rs` (`SiegeAdapter`) overrides
//! [`SiegeLevel::siege_config`] to return
//! `VillageSiegeConfig::opt_in(x)` with `x` from the
//! `village-siege` server.properties key (default `false`,
//! live on /reload), and the trait default is the same
//! off state ([`VillageSiegeConfig::OPT_IN_OFF`]), so no
//! level runs a siege unless explicitly opted in: while
//! off no midnight roll is consumed, nothing sets up or
//! spawns, and only `village-siege=true` enables it.
//! Every entry point honours the gate
//! (`night`/`run_claiming` clear, `try_to_setup`/
//! `try_spawn`/`find_spawn_pos` are pure no-ops while off).
//! The opted-in siege is never claimed vanilla or counted
//! toward vanilla percent, and this module is not PASS
//! until a green snapshot check and supervisor
//! confirmation; not phone-proven.
//! Public surface is only [`tick`] and [`is_village`] (the
//! two production callers above) plus the state/trait/config
//! types the adapter implements; `night`/`run`/`run_claiming`/
//! `try_to_setup`/`try_spawn`/`find_spawn_pos` are
//! module-private (no caller outside this file; the
//! trait defaults in this module are their only entry)
//! so no outside caller can bypass the
//! midnight roll / day clear by entering mid-siege:
//! `try_to_setup`/`try_spawn`/`find_spawn_pos` also mirror
//! `night`'s level conditions (overworld,
//! `sky_darken >= 4`, mob spawning on), so a direct
//! trait-default call arms/spawns/searches for nothing in
//! daylight, with spawning off, or in a non-overworld
//! level. And `try_to_setup` itself only
//! arms an un-set-up siege night, so its trait default
//! cannot re-arm 20 zombies mid-siege or set up on a
//! losing/day night either.
//! The fallback `VillageSiegeState` mirror in `src/villager.rs`
//! remains only for the opt-out build (where the siege tick is
//! a no-op); it is not a second owner in the default build.
use crate::custom_spawner::sections_to_village;
use horizon_core::position::{BlockPos, SectionPos};
use std::collections::HashSet;

/// `VillageSiege`: whether tonight is a siege, whether the spot is chosen,
/// and the zombies still to spawn there. `rolled` is Horizon's
/// `State` latch (`SIEGE_CAN_ACTIVATE` vs `SIEGE_TONIGHT` /
/// `SIEGE_DONE`): tonight's 1-in-10 decision is made once, so a
/// clock frozen at (or jumped past) the midnight marker can
/// neither re-roll every tick nor miss the roll entirely.
#[derive(Default)]
pub struct VillageSiege {
    tonight: bool,
    rolled: bool,
    set_up: bool,
    zombies_to_spawn: i32,
    next_spawn_time: i32,
    spot: [i32; 3],
}

/// The opt-in config gate for the siege (EXBY decision A,
/// see the module docs): off by default, on only when the
/// `village-siege` server config explicitly opts in.
/// `Default` and `OPT_IN_OFF` are the resting off state;
/// the production adapter supplies `opt_in(x)` from the
/// config key (default false) every tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VillageSiegeConfig {
    enabled: bool,
}

impl VillageSiegeConfig {
    /// The resting state: off, no opt-in given.
    pub const OPT_IN_OFF: Self = Self { enabled: false };

    /// The server config's opt-in value.
    pub const fn opt_in(enabled: bool) -> Self {
        Self { enabled }
    }

    /// Whether the siege may roll/set up/spawn at all:
    /// only when explicitly opted in.
    pub const fn allows_siege(self) -> bool {
        self.enabled
    }
}

/// A player of the level (`ServerLevel.players()`), Bedrock-measured.
pub struct SiegePlayer {
    pub position: [f64; 3],
    pub alive: bool,
    pub spectator: bool,
}

/// What the siege code calls on its level: the siege's state plus
/// the Bedrock facts/draws the Horizon branches consume. The
/// game's own siege methods (`try_to_setup_siege`,
/// `try_spawn_siege_zombie`, `find_siege_spawn_pos`) default to
/// this module's functions of the same name.
pub trait SiegeLevel {
    /// The level's siege state (`ServerLevel`'s `VillageSiege`).
    fn siege(&mut self) -> &mut VillageSiege;
    /// The opt-in config gate (EXBY decision A). Default
    /// `OPT_IN_OFF`: no siege unless the adapter overrides
    /// this with [`VillageSiegeConfig::opt_in`] from the
    /// `village-siege` config key (the production adapter
    /// does, default false).
    fn siege_config(&self) -> VillageSiegeConfig {
        VillageSiegeConfig::OPT_IN_OFF
    }
    /// Whether this level is the overworld.
    fn overworld(&self) -> bool {
        true
    }
    /// `spawn_mobs` and `spawn_monsters` are both on.
    fn spawn_mobs_and_monsters(&self) -> bool;
    /// `Level.getSkyDarken`.
    fn sky_darken(&self) -> i32;
    /// The level's day time (ticks, wraps at 24000).
    fn day_time(&self) -> i64;
    /// `RandomSource.nextInt(bound)` from the level random.
    fn next_int_bound(&mut self, bound: i32) -> i32;
    /// `RandomSource.nextFloat` from the level random.
    fn next_float(&mut self) -> f32;
    /// Overworld players (`ServerLevel.players()`).
    fn players(&self) -> Vec<SiegePlayer>;
    /// `ServerLevel.isVillage` at a block ([`is_village`] over the
    /// level's village centres).
    fn is_village_at(&self, pos: [i32; 3]) -> bool;
    /// The biome at `center` is in `without_zombie_sieges`.
    fn without_zombie_sieges(&self, _center: [i32; 3]) -> bool {
        false
    }
    /// Mods hear of a village siege's spawn position; true when
    /// one cancelled it.
    fn village_siege_cancelled(&mut self, _attempted: [f64; 3]) -> bool {
        false
    }
    /// The chunk holding column (`x`, `z`) is loaded.
    fn chunk_loaded(&self, _x: i32, _z: i32) -> bool {
        true
    }
    /// Feet height for a spawn at column (`x`, `z`)
    /// (`Heightmap.Types.WORLD_SURFACE` + 1 on the Bedrock side).
    fn surface_height(&self, x: i32, z: i32) -> i32;
    /// `SpawnPlacements.checkSpawnRules` for a zombie at `pos`.
    fn zombie_spawn_column_ok(&mut self, pos: [i32; 3]) -> bool;
    /// `VillageSiege.trySpawn`'s zombie, snapped to `at` and added
    /// to the level. The new zombie's id, or None when no zombie
    /// joined.
    fn spawn_siege_zombie(&mut self, at: [f64; 3]) -> Option<i64>;
    /// `VillageSiege.tryToSetupSiege` (`try_to_setup`).
    fn try_to_setup_siege(&mut self) -> bool {
        try_to_setup(self)
    }
    /// `VillageSiege.trySpawn` (`try_spawn`). The default
    /// spends one of the armed zombie count per attempt;
    /// an override must do the same or the count never
    /// drains.
    fn try_spawn_siege_zombie(&mut self) {
        try_spawn(self)
    }
    /// `VillageSiege.findRandomSpawnPos` (`find_spawn_pos`).
    fn find_siege_spawn_pos(&mut self, spot: [i32; 3]) -> Option<[f64; 3]> {
        find_spawn_pos(self, spot)
    }
}

/// `VillageSiege.tick`.
pub fn tick<L: SiegeLevel + ?Sized>(l: &mut L) {
    if let Some(set_up) = night(l) {
        // night() returning Some already proved the opt-in
        // gate allows the siege and tonight is a siege
        // night this tick, and reports `set_up` from the
        // same state borrow it already took; nothing runs
        // between the two calls, so run_claiming need not
        // re-read siege_config() (a config lock read on
        // the production adapter), re-check is_over(), or
        // re-borrow the state just to re-read `set_up` on
        // every siege tick.
        run_claiming_gated(l, &mut || true, Some(set_up));
    }
}

/// The level-wide half of `VillageSiege.tick`: the day ends a siege, and at midnight one night in ten is
/// a siege night. `Some(set_up)` while tonight is one (`set_up` read in the same state borrow as the
/// roll latch, so [`tick`] need not re-borrow the state to learn it), `None` otherwise. With regions
/// it is the global tick's, and the first region with a player standing in a village claims the night
/// and runs the siege.
fn night<L: SiegeLevel + ?Sized>(l: &mut L) -> Option<bool> {
    if !l.overworld() {
        if !l.siege_config().allows_siege() {
            // Opt-in gate off clears even in a non-overworld
            // level, like `run_claiming` (which has no
            // overworld check): returning here untouched
            // left a mid-siege state standing while opted
            // out, contradicting the gate contract above.
            // Rolled is preserved, as in the overworld
            // gate-off clear below, so re-enabling buys no
            // fresh 1-in-10. This is the production
            // default path while `village-siege=false`;
            // under an allowing config the non-overworld
            // early return is unchanged.
            l.siege().clear_preserving_roll();
        }
        return None;
    }
    if l.sky_darken() < 4 {
        // Day ends the siege and re-arms tonight's roll
        // (Horizon back to `SIEGE_CAN_ACTIVATE`).
        l.siege().reset_to(false, false);
        return None;
    }
    if !l.siege_config().allows_siege() {
        // Opt-in gate off (option A without an opt-in): no roll
        // is consumed and a running siege is cleared, exactly
        // like spawning off below — toggling off/on after the
        // roll buys no fresh 1-in-10, while opting in late
        // (never rolled) still gets tonight's roll. Placed
        // after the day clear so day re-arms the roll even
        // while the gate is off. This is the production
        // default path while `village-siege=false`.
        l.siege().clear_preserving_roll();
        return None;
    }
    if !l.spawn_mobs_and_monsters() {
        // Spawning off clears a running siege but does not
        // re-arm the roll: toggling it off/on after midnight
        // must not buy a fresh 1-in-10, while turning it on
        // late (never rolled) still gets tonight's roll below.
        l.siege().clear_preserving_roll();
        return None;
    }
    // ClockTimeMarkers.ROLL_VILLAGE_SIEGE: tick 18000 of the
    // 24000 tick day, latched by `rolled` and caught up when
    // the marker tick itself was never observed — the Bedrock
    // clock increments before this tick (so `/time set 18000`
    // is first seen as 18001), jumps on `/time set`, and can
    // freeze at 18000 (`dodaylightcycle` off), where an
    // exact-tick check re-rolled and reset the setup every
    // tick and no zombie ever spawned.
    // One state borrow for all three flags: the roll
    // check, the return value, and the `set_up` [`tick`]
    // hands to `run_claiming_gated` (which used to take
    // its own siege() call for it on every siege tick).
    let (rolled, tonight, set_up) = {
        let siege = l.siege();
        (siege.rolled, siege.tonight, siege.set_up)
    };
    if !rolled && l.day_time().rem_euclid(24000) >= 18000 {
        let tonight = l.next_int_bound(10).rem_euclid(10) == 0;
        // A fresh roll starts a fresh siege: without this, a
        // previous night's counters/spot survive and a setup
        // that finds no spot would spawn at the stale spot.
        // The reset also clears `set_up`, so a winning roll
        // reports `Some(false)` whatever the borrow above
        // read.
        l.siege().reset_to(tonight, true);
        return tonight.then_some(false);
    }
    tonight.then_some(set_up)
}

impl VillageSiege {
    /// One fresh decision for a night: `tonight` as decided, and
    /// no setup, counters, or spawn timer carried over. Every
    /// night boundary goes through here (day clear, the midnight
    /// roll in [`night`], [`VillageSiege::set_tonight`],
    /// [`VillageSiege::abandon`], the last zombie in
    /// [`run_claiming`]) so the paths cannot disagree:
    /// a stale `set_up`/count surviving a fresh `tonight = true`
    /// (reachable when a time jump skips the day clear between
    /// rolls) would make the new night look already set up at
    /// the previous night's spot.
    fn reset_to(&mut self, tonight: bool, rolled: bool) {
        // Idempotent fast path: the day clear and the
        // gate/spawn-off clears run this every server tick
        // (the production default while opted out), long
        // after the state already rests cleared. Skipping
        // the six field writes when nothing would change
        // is observably identical.
        if self.tonight == tonight
            && self.rolled == rolled
            && !self.set_up
            && self.zombies_to_spawn == 0
            && self.next_spawn_time == 0
            && self.spot == [0, 0, 0]
        {
            return;
        }
        self.tonight = tonight;
        self.rolled = rolled;
        self.clear_setup();
    }
    /// No setup, counters, or spawn timer: the setup half of
    /// [`VillageSiege::reset_to`], shared with `try_to_setup`'s
    /// pre-search clear (which must keep tonight/rolled).
    fn clear_setup(&mut self) {
        self.set_up = false;
        self.zombies_to_spawn = 0;
        self.next_spawn_time = 0;
        // The spot too: try_spawn reads it unconditionally, so a
        // surviving spot is a stale spawn centre waiting for any
        // caller that reaches try_spawn without a fresh setup.
        self.spot = [0, 0, 0];
    }
    /// End tonight without re-arming the roll: toggling the
    /// gate/spawning off and back on after the roll must not
    /// buy a fresh 1-in-10, while a never-rolled night still
    /// gets its roll when re-enabled.
    fn clear_preserving_roll(&mut self) {
        let rolled = self.rolled;
        self.reset_to(false, rolled);
    }
    /// Tonight is a siege night, as the global tick decided it (a region's copy of the state).
    /// A fresh decision, so it resets setup/counters exactly as
    /// the roll in [`night`] does, for `true` as well as `false`;
    /// callers must not use it to re-affirm a siege mid-run.
    pub fn set_tonight(&mut self, tonight: bool) {
        self.reset_to(tonight, true);
    }
    /// The spot is chosen: this region runs the siege.
    pub fn is_set_up(&self) -> bool {
        self.set_up
    }
    /// A region that lost the claim on the night drops what its failed setup chose.
    pub fn abandon(&mut self) {
        self.reset_to(false, true);
    }
    /// Tonight's siege flag is cleared (day, roll, abandon, or
    /// the last zombie spawned): over for tonight.
    pub fn is_over(&self) -> bool {
        !self.tonight
    }
    /// Zombies still to spawn tonight (0 before setup / after).
    pub fn zombies_to_spawn(&self) -> i32 {
        self.zombies_to_spawn
    }
}

/// What `VillageSiege.tick` does on a siege night: the spot, then the zombies.
/// Direct-entry form for tests; production `tick` enters
/// through `run_claiming_gated` with the gate already proved.
#[cfg(test)]
fn run<L: SiegeLevel + ?Sized>(l: &mut L) {
    run_claiming(l, &mut || true);
}

/// [`run`], asking `claim` once the spot is chosen: with regions only one region may run tonight's siege.
/// When the claim is refused the setup is dropped and the siege is not this level's to run.
/// Direct-entry form for tests (gate checked here);
/// production `tick` uses `run_claiming_gated` directly.
#[cfg(test)]
fn run_claiming<L: SiegeLevel + ?Sized>(l: &mut L, claim: &mut dyn FnMut() -> bool) {
    run_claiming_gated(l, claim, None);
}

/// [`run_claiming`]; `verified_set_up` is `Some(set_up)`
/// only for [`tick`], whose [`night`] call just proved
/// the gate allows the siege and tonight is a siege
/// night and read `set_up` in its own state borrow, and
/// after which no callback has run. `None` is the direct
/// entry: gate and over/set-up are checked here.
fn run_claiming_gated<L: SiegeLevel + ?Sized>(
    l: &mut L,
    claim: &mut dyn FnMut() -> bool,
    verified_set_up: Option<bool>,
) {
    // `run` is the siege-night half of `tick` (which gates on
    // [`night`]); a direct call on a non-siege night must not
    // set up and spawn anyway, or the public entry points
    // bypass the midnight roll / day clear entirely.
    if verified_set_up.is_none() && !l.siege_config().allows_siege() {
        // Same bypass concern for the opt-in gate: a direct
        // call while opted out clears like `night` does
        // instead of setting up/spawning.
        l.siege().clear_preserving_roll();
        return;
    }
    // The verified path takes `set_up` from `night`'s
    // borrow (no callback ran since, so it cannot be
    // stale) and skips the over check `night` just
    // proved; the direct path takes one state borrow
    // for the over/set-up pair. `try_to_setup`/
    // `try_spawn` still guard themselves either way, so
    // no direct entry loses its check.
    let set_up = match verified_set_up {
        Some(set_up) => set_up,
        None => {
            let siege = l.siege();
            if siege.is_over() {
                return;
            }
            siege.set_up
        }
    };
    if !set_up {
        if !l.try_to_setup_siege() {
            return;
        }
        if !claim() {
            l.siege().abandon();
            return;
        }
        l.siege().set_up = true;
        // No return here: Horizon's `run_claiming` falls
        // through from a successful setup into the cadence
        // below in the same tick, so with the
        // `next_spawn_time` 0 setup left, the first zombie
        // spawns on the setup tick itself (and a setup
        // that found no spot, 0 zombies, ends the night
        // on that same tick). Returning here delayed the
        // whole siege by one tick versus Horizon.
    }
    // The cadence, timer reset, and count check in one
    // state borrow instead of a siege() call per field:
    // this is the every-tick path of a running siege.
    let should_spawn = {
        let siege = l.siege();
        if siege.next_spawn_time > 0 {
            siege.next_spawn_time -= 1;
            return;
        }
        siege.next_spawn_time = 2;
        if siege.zombies_to_spawn > 0 {
            true
        } else {
            // Last zombie spawned: a night boundary like
            // the others, so it goes through reset_to
            // instead of leaving set_up and the spot
            // standing after is_over() turns true.
            siege.reset_to(false, true);
            false
        }
    };
    if should_spawn {
        // The count is consumed inside `try_spawn`, not
        // here: the trait default is a public entry point,
        // and decrementing only in this caller let a direct
        // `try_spawn_siege_zombie` call spawn without bound
        // (the armed 20 was never spent). Horizon's tick
        // likewise spends one per attempt, found or not.
        l.try_spawn_siege_zombie();
    }
}

/// The level conditions [`night`] enforces before [`run`]
/// may set up/spawn, mirrored by the direct entry points
/// (`try_to_setup`/`try_spawn`/`find_spawn_pos`) as a pure
/// no-op guard:
/// overworld, dark enough (`sky_darken >= 4`, so no
/// daylight arming/spawning ahead of the day clear), and
/// mob spawning on. Unlike `night`, this clears nothing:
/// the day/spawn-off clears and roll re-arm stay
/// `night`'s, so a blocked direct call leaves the state
/// exactly as the next tick expects to find it.
fn siege_conditions_hold<L: SiegeLevel + ?Sized>(l: &L) -> bool {
    l.overworld()
        && l.sky_darken() >= 4
        && l.spawn_mobs_and_monsters()
}

/// `VillageSiege.tryToSetupSiege`: the first player standing in a village
/// picks a spot 32 blocks away (ten tries); true when one stood in a
/// village, even if no spot was found. A successful setup marks
/// the siege set up itself (even when no spot was found):
/// leaving that to `run_claiming` left a direct trait-default
/// call armed-but-not-set-up, so a second direct call
/// re-armed 20 at a fresh spot and `try_spawn` refused the
/// armed count.
fn try_to_setup<L: SiegeLevel + ?Sized>(l: &mut L) -> bool {
    if !l.siege_config().allows_siege() {
        // Opt-in gate off: a direct setup call (the trait's
        // `try_to_setup_siege` default reaches here without
        // going through `night`/`run_claiming`) must not
        // claim a spot, arm the 20-zombie counter, consume
        // setup RNG, or fire the cancellation callback.
        // Pure no-op like `try_spawn`: state untouched, so
        // the roll latch survives for the clearing paths.
        // The production default while opted out.
        return false;
    }
    // One state borrow for the over/set-up pair.
    let blocked = {
        let siege = l.siege();
        siege.is_over() || siege.set_up
    };
    if blocked {
        // Only an un-set-up siege night sets up (Horizon
        // calls this from `SIEGE_TONIGHT` before the spot
        // is chosen; `run_claiming` likewise only when
        // `!set_up`). Without this, the trait's public
        // `try_to_setup_siege` default bypassed the roll:
        // a direct call on a losing/day night armed 20
        // zombies, and one mid-siege re-armed the counter
        // to 20 at a fresh spot. Pure no-op, state and RNG
        // untouched; the retryable failures below (no
        // village player, excluded biome, cancelled) leave
        // `set_up` false, so next tick's retry still works.
        return false;
    }
    if !siege_conditions_hold(l) {
        // Daylight / spawning off / non-overworld: the
        // conditions `night` enforces before `run` ever
        // reaches setup. A direct trait-default call must
        // not arm 20 zombies in daylight (the armed state
        // would then spawn that evening on a night that
        // never rolled), with mob spawning off, or in a
        // non-overworld level. Pure no-op like the gate
        // above: clearing/re-arming stays `night`'s job.
        return false;
    }
    for player in l.players() {
        if player.spectator
            || !player.alive
            || !player.position[0].is_finite()
            || !player.position[1].is_finite()
            || !player.position[2].is_finite()
        {
            // A dead player's corpse position must not claim
            // tonight's siege, and a non-finite position floors
            // to block 0, which could claim a village at the
            // origin for a player who is nowhere.
            continue;
        }
        let center = block_of(player.position);
        if !l.is_village_at(center) {
            continue;
        }
        if l.without_zombie_sieges(center) {
            // Horizon/vanilla folds the biome tag into the
            // village-player condition itself, so a player
            // in a `without_zombie_sieges` village (e.g.
            // mushroom fields) is skipped like a player
            // outside any village: a later player standing
            // in an eligible village still claims tonight,
            // and only when no eligible village player
            // exists does setup fail (retried next tick).
            continue;
        }
        // No spot found below means zero zombies tonight, never
        // a stale count/spot from an earlier night.
        l.siege().clear_setup();
        for _ in 0..10 {
            let angle = l.next_float() * std::f32::consts::TAU;
            let spot = [
                center[0].saturating_add(spot_offset(angle.cos())),
                center[1],
                center[2].saturating_add(spot_offset(angle.sin())),
            ];
            if let Some(attempted_pos) = l.find_siege_spawn_pos(spot) {
                if l.village_siege_cancelled(attempted_pos) {
                    return false;
                }
                let siege = l.siege();
                siege.spot = spot;
                siege.next_spawn_time = 0;
                siege.zombies_to_spawn = 20;
                break;
            }
        }
        // Mark set up here, not only in `run_claiming`:
        // the trait default is a direct entry point, and
        // an armed-but-not-set-up state both refused
        // `try_spawn` and let a second setup call re-arm
        // the 20-zombie count at a fresh spot. A cancelled
        // setup returns false above and stays un-set-up,
        // so next tick's retry still works; `run_claiming`
        // re-asserts this after its claim for adapters
        // that override the setup default.
        l.siege().set_up = true;
        return true;
    }
    false
}

/// `VillageSiege.trySpawn`: one zombie snapped to its spot
/// ([`SiegeLevel::spawn_siege_zombie`]). One armed count is
/// spent per attempt, whether or not a spawn position is
/// found — Horizon's tick decrements after `trySpawn`
/// unconditionally, and spending it here (instead of in
/// `run_claiming`) is what bounds a direct call through
/// the trait default to the armed count.
fn try_spawn<L: SiegeLevel + ?Sized>(l: &mut L) {
    // Only a set-up siege night spawns: after a reset the spot
    // is [0, 0, 0], which is a real village column when a
    // village sits at the origin, so the cleared spot alone
    // does not make an un-set-up call safe.
    // Daylight / spawning off / non-overworld likewise
    // spawn nothing on a direct call: `night`'s day clear
    // / spawn-off clear / overworld check must not be
    // bypassable by entering mid-siege through the trait
    // default before the next tick clears the state.
    // Pure no-op, count unspent; clearing is `night`'s.
    // The state fields are read in one borrow (the gate
    // first, the level conditions last, as before, so a
    // blocked state still short-circuits them).
    if !l.siege_config().allows_siege() {
        return;
    }
    let (over, set_up, zombies_to_spawn, spot) = {
        let siege = l.siege();
        (
            siege.is_over(),
            siege.set_up,
            siege.zombies_to_spawn,
            siege.spot,
        )
    };
    if over || !set_up || zombies_to_spawn <= 0 || !siege_conditions_hold(l) {
        return;
    }
    l.siege().zombies_to_spawn -= 1;
    let Some(at) = l.find_siege_spawn_pos(spot) else {
        return;
    };
    l.spawn_siege_zombie(at);
}

/// `ServerLevel.isVillage`: within one section of a village.
pub fn is_village(centers: &HashSet<SectionPos>, pos: BlockPos) -> bool {
    sections_to_village(centers, pos.section()) <= 1
}

/// `VillageSiege.findRandomSpawnPos`: ten tries within 8 blocks of the
/// spot for a village column where a zombie may spawn.
fn find_spawn_pos<L: SiegeLevel + ?Sized>(
    l: &mut L,
    spot: [i32; 3],
) -> Option<[f64; 3]> {
    if !l.siege_config().allows_siege() {
        // Opt-in gate off: no spawn position is searched for
        // and no RNG is drawn, even on a direct call (the
        // trait's `find_siege_spawn_pos` default) that
        // bypasses `try_to_setup`/`try_spawn`, which gate
        // before reaching here. The production default
        // while `village-siege=false`.
        return None;
    }
    if !siege_conditions_hold(l) {
        // Daylight / spawning off / non-overworld: the
        // conditions `night` enforces and `try_to_setup`/
        // `try_spawn` already mirror, but this last direct
        // entry point did not — a direct trait-default
        // call in daylight consumed spawn-pos RNG and
        // handed back a spawnable column while the other
        // entry points were pure no-ops. Both internal
        // callers check the conditions before reaching
        // here, so the opted-in night path is unchanged;
        // pure no-op, clearing stays `night`'s job.
        return None;
    }
    for _ in 0..10 {
        // The drawn offset is -8..=7; applying it in one
        // saturating add keeps it exact at the i32 edge,
        // where add-then-subtract saturated first and
        // then walked 8 blocks back from the edge.
        let x = spot[0].saturating_add(l.next_int_bound(16).clamp(0, 15) - 8);
        let z = spot[2].saturating_add(l.next_int_bound(16).clamp(0, 15) - 8);
        if !l.chunk_loaded(x, z) {
            continue;
        }
        let y = l.surface_height(x, z);
        if l.is_village_at([x, y, z]) && l.zombie_spawn_column_ok([x, y, z]) {
            return Some([f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5]);
        }
    }
    None
}

/// Horizon's `Mth.floor(cos(f) * 32.0F)` spot offset (the
/// horizon-rust original is `(angle.cos() * 32.0).floor() as
/// i32`): floor, not truncation toward zero, so a negative
/// offset of -6.4 blocks is -7, not -6 — a truncating cast
/// put every west/north-leaning spot one block too close.
fn spot_offset(unit: f32) -> i32 {
    (unit * 32.0).floor() as i32
}

fn block_of(p: [f64; 3]) -> [i32; 3] {
    [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mid_siege() -> VillageSiege {
        VillageSiege {
            tonight: true,
            rolled: true,
            set_up: true,
            zombies_to_spawn: 7,
            next_spawn_time: 2,
            spot: [32, 64, -32],
        }
    }

    #[test]
    fn fresh_tonight_true_drops_stale_setup_and_counters() {
        let mut siege = mid_siege();
        siege.set_tonight(true);
        assert!(!siege.is_over());
        assert!(!siege.is_set_up());
        assert_eq!(siege.zombies_to_spawn, 0);
        assert_eq!(siege.next_spawn_time, 0);
        assert_eq!(siege.spot, [0, 0, 0]);
    }

    #[test]
    fn tonight_false_and_abandon_clear_everything() {
        let mut siege = mid_siege();
        siege.set_tonight(false);
        assert!(siege.is_over() && !siege.is_set_up());
        assert_eq!(siege.zombies_to_spawn, 0);
        assert_eq!(siege.next_spawn_time, 0);
        assert_eq!(siege.spot, [0, 0, 0]);

        let mut siege = mid_siege();
        siege.abandon();
        assert!(siege.is_over() && !siege.is_set_up());
        assert_eq!(siege.zombies_to_spawn, 0);
        assert_eq!(siege.next_spawn_time, 0);
        assert_eq!(siege.spot, [0, 0, 0]);
    }

    #[test]
    fn spot_offset_floors_like_horizons_mth_floor() {
        assert_eq!(spot_offset(1.0), 32);
        assert_eq!(spot_offset(-1.0), -32);
        assert_eq!(spot_offset(0.2), 6);
        // Truncation toward zero would give -6 here;
        // Horizon's Mth.floor(cos * 32) is -7.
        assert_eq!(spot_offset(-0.2), -7);
        assert_eq!(spot_offset(0.0), 0);
    }

    #[test]
    fn is_village_is_within_one_section() {
        let mut centers = HashSet::new();
        assert!(!is_village(&centers, BlockPos::new(0, 64, 0)));
        centers.insert(BlockPos::new(8, 64, 8).section());
        assert!(is_village(&centers, BlockPos::new(8, 64, 8)));
        assert!(is_village(&centers, BlockPos::new(31, 64, 8)));
        assert!(!is_village(&centers, BlockPos::new(32, 64, 8)));
    }

    /// Minimal Bedrock-shaped level: one living player in a
    /// village everywhere, every column spawnable.
    struct FakeLevel {
        siege: VillageSiege,
        day_time: i64,
        sky_darken: i32,
        roll: i32,
        column_ok: bool,
        spawned: Vec<[f64; 3]>,
        players: Vec<SiegePlayer>,
        village: bool,
        without_sieges: bool,
        cancelled: bool,
        chunks_loaded: bool,
        spawn_enabled: bool,
        overworld: bool,
        config: VillageSiegeConfig,
        roll_draws: usize,
        spawn_pos_draws: usize,
        float_draws: usize,
        config_reads: std::cell::Cell<usize>,
        siege_calls: usize,
    }

    impl FakeLevel {
        fn new(day_time: i64, roll: i32) -> Self {
            Self {
                siege: VillageSiege::default(),
                day_time,
                sky_darken: 4,
                roll,
                column_ok: true,
                spawned: Vec::new(),
                players: vec![SiegePlayer {
                    position: [8.5, 64.0, 8.5],
                    alive: true,
                    spectator: false,
                }],
                village: true,
                without_sieges: false,
                cancelled: false,
                chunks_loaded: true,
                spawn_enabled: true,
                overworld: true,
                // Opted in: the siege-shape tests below run
                // the opted-in siege; the default-off gate
                // has its own tests (DefaultGateLevel).
                config: VillageSiegeConfig::opt_in(true),
                roll_draws: 0,
                spawn_pos_draws: 0,
                float_draws: 0,
                config_reads: std::cell::Cell::new(0),
                siege_calls: 0,
            }
        }
    }

    impl SiegeLevel for FakeLevel {
        fn siege(&mut self) -> &mut VillageSiege {
            self.siege_calls += 1;
            &mut self.siege
        }
        fn siege_config(&self) -> VillageSiegeConfig {
            self.config_reads.set(self.config_reads.get() + 1);
            self.config
        }
        fn overworld(&self) -> bool {
            self.overworld
        }
        fn spawn_mobs_and_monsters(&self) -> bool {
            self.spawn_enabled
        }
        fn sky_darken(&self) -> i32 {
            self.sky_darken
        }
        fn day_time(&self) -> i64 {
            self.day_time
        }
        fn next_int_bound(&mut self, bound: i32) -> i32 {
            if bound == 10 {
                self.roll_draws += 1;
            }
            if bound == 16 {
                self.spawn_pos_draws += 1;
            }
            self.roll
        }
        fn next_float(&mut self) -> f32 {
            self.float_draws += 1;
            0.0
        }
        fn players(&self) -> Vec<SiegePlayer> {
            self.players
                .iter()
                .map(|p| SiegePlayer {
                    position: p.position,
                    alive: p.alive,
                    spectator: p.spectator,
                })
                .collect()
        }
        fn is_village_at(&self, _pos: [i32; 3]) -> bool {
            self.village
        }
        fn without_zombie_sieges(&self, center: [i32; 3]) -> bool {
            // Excluded only around the first player's
            // village (x < 50), so a second village player
            // elsewhere stays eligible.
            self.without_sieges && center[0] < 50
        }
        fn village_siege_cancelled(&mut self, _attempted: [f64; 3]) -> bool {
            self.cancelled
        }
        fn chunk_loaded(&self, _x: i32, _z: i32) -> bool {
            self.chunks_loaded
        }
        fn surface_height(&self, _x: i32, _z: i32) -> i32 {
            64
        }
        fn zombie_spawn_column_ok(&mut self, _pos: [i32; 3]) -> bool {
            self.column_ok
        }
        fn spawn_siege_zombie(&mut self, at: [f64; 3]) -> Option<i64> {
            self.spawned.push(at);
            Some(self.spawned.len() as i64)
        }
    }

    #[test]
    fn midnight_roll_then_twenty_zombies_every_three_ticks() {
        // Roll 0 at 18000: siege night. Horizon falls
        // through from setup into the cadence, so the
        // first zombie spawns on the setup tick itself.
        let mut l = FakeLevel::new(18000, 0);
        tick(&mut l);
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 19);
        assert_eq!(l.spawned.len(), 1);
        l.day_time = 18001;
        tick(&mut l);
        assert_eq!(l.siege.zombies_to_spawn(), 19);
        assert_eq!(l.spawned.len(), 1);
        // One attempt every three ticks: two waiting
        // ticks after the setup tick, so the second
        // zombie lands three ticks after the first
        // (this test previously demanded a fourth tick,
        // contradicting the cadence above and failing).
        tick(&mut l);
        assert_eq!(l.spawned.len(), 1);
        tick(&mut l);
        assert_eq!(l.spawned.len(), 2);
        // Drain the rest; the night then ends itself.
        for _ in 0..200 {
            tick(&mut l);
        }
        assert_eq!(l.spawned.len(), 20);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
    }

    #[test]
    fn cadence_offsets_are_exactly_three_ticks_and_end_at_sixty() {
        // Regression pin for the cadence the test above
        // once mis-stated: attempts land at offsets
        // 0, 3, 6, ..., 57 from the setup tick (never on
        // the two waiting ticks between), and the night
        // ends itself at offset 60 when the cadence
        // expires with no zombies left.
        let mut l = FakeLevel::new(18000, 0);
        tick(&mut l);
        assert_eq!(l.spawned.len(), 1);
        for expected in 2..=20 {
            tick(&mut l);
            assert_eq!(l.spawned.len(), expected - 1);
            tick(&mut l);
            assert_eq!(l.spawned.len(), expected - 1);
            tick(&mut l);
            assert_eq!(l.spawned.len(), expected);
        }
        assert_eq!(l.siege.zombies_to_spawn(), 0);
        assert!(!l.siege.is_over());
        tick(&mut l);
        tick(&mut l);
        assert!(!l.siege.is_over());
        tick(&mut l);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert_eq!(l.spawned.len(), 20);
    }

    #[test]
    fn losing_roll_and_day_clear_spawn_nothing() {
        let mut l = FakeLevel::new(18000, 3);
        tick(&mut l);
        assert!(l.siege.is_over());
        assert!(l.spawned.is_empty());

        // A siege night cleared by day (sky_darken < 4).
        let mut l = FakeLevel::new(18000, 0);
        tick(&mut l);
        assert_eq!(l.spawned.len(), 1);
        l.day_time = 18001;
        tick(&mut l);
        assert_eq!(l.spawned.len(), 1);
        l.sky_darken = 0;
        l.day_time = 1000;
        tick(&mut l);
        assert!(l.siege.is_over());
        for _ in 0..50 {
            tick(&mut l);
        }
        assert_eq!(l.spawned.len(), 1);
    }

    #[test]
    fn setup_without_a_spot_ends_same_tick_spawning_nothing() {
        // Player in a village but no spawnable column in ten
        // tries: setup still claims the night with 0 zombies,
        // and Horizon's fall-through ends it that same tick.
        let mut l = FakeLevel::new(18000, 0);
        l.column_ok = false;
        tick(&mut l);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 0);
        assert!(l.spawned.is_empty());
        l.day_time = 18001;
        tick(&mut l);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert!(l.spawned.is_empty());
    }

    #[test]
    fn without_sieges_biome_skips_only_that_village_player() {
        // Horizon/vanilla folds the biome tag into the
        // village-player condition: the first player, in
        // an excluded village, is skipped and the second
        // player, in an eligible village, claims tonight.
        let mut l = FakeLevel::new(18000, 0);
        l.without_sieges = true;
        l.players.push(SiegePlayer {
            position: [100.5, 64.0, 100.5],
            alive: true,
            spectator: false,
        });
        tick(&mut l);
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 19);
        assert_eq!(l.spawned.len(), 1);

        // Only an excluded village player: no setup, and
        // the night stays un-set-up for next tick's retry;
        // leaving the excluded biome lets setup proceed.
        let mut l = FakeLevel::new(18000, 0);
        l.without_sieges = true;
        tick(&mut l);
        assert!(!l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 0);
        assert!(l.spawned.is_empty());
        l.without_sieges = false;
        l.day_time = 18001;
        tick(&mut l);
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 19);
    }

    #[test]
    fn spectator_dead_and_non_finite_players_do_not_claim() {
        let mut l = FakeLevel::new(18000, 0);
        l.players = vec![
            SiegePlayer {
                position: [8.5, 64.0, 8.5],
                alive: true,
                spectator: true,
            },
            SiegePlayer {
                position: [8.5, 64.0, 8.5],
                alive: false,
                spectator: false,
            },
            SiegePlayer {
                position: [f64::NAN, 64.0, 8.5],
                alive: true,
                spectator: false,
            },
        ];
        tick(&mut l);
        assert!(!l.siege.is_set_up());
        assert!(l.spawned.is_empty());
        // A living non-spectator later in the list claims it.
        l.players.push(SiegePlayer {
            position: [8.5, 64.0, 8.5],
            alive: true,
            spectator: false,
        });
        l.day_time = 18001;
        tick(&mut l);
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 19);
    }

    #[test]
    fn cancelled_siege_and_refused_claim_spawn_nothing() {
        // Mod-cancelled setup: false, no setup, retryable.
        let mut l = FakeLevel::new(18000, 0);
        l.cancelled = true;
        tick(&mut l);
        assert!(!l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert!(l.spawned.is_empty());

        // Region claim refused after setup: state abandoned.
        let mut l = FakeLevel::new(18000, 0);
        // Fresh winning roll: siege night, setup pending.
        assert_eq!(night(&mut l), Some(false));
        run_claiming(&mut l, &mut || false);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 0);
        assert!(l.spawned.is_empty());
    }

    #[test]
    fn spawn_off_clears_and_unloaded_chunks_find_no_spot() {
        let mut l = FakeLevel::new(18000, 0);
        tick(&mut l);
        assert!(l.siege.is_set_up());
        l.spawn_enabled = false;
        l.day_time = 18001;
        tick(&mut l);
        assert!(l.siege.is_over());
        // Only the setup tick's first zombie got out.
        assert_eq!(l.spawned.len(), 1);

        // Every column unloaded: setup claims the night with
        // zero zombies and it ends that tick, exactly like
        // no spawnable column.
        let mut l = FakeLevel::new(18000, 0);
        l.chunks_loaded = false;
        tick(&mut l);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 0);
        assert!(l.spawned.is_empty());
    }

    #[test]
    fn frozen_midnight_rolls_once_and_zombies_still_spawn() {
        // `dodaylightcycle` off at 18000: the exact-tick check
        // re-rolled and reset the setup every tick, so the
        // siege never spawned. Latched, the frozen clock runs
        // the full 20-zombie siege.
        let mut l = FakeLevel::new(18000, 0);
        for _ in 0..200 {
            tick(&mut l);
        }
        assert_eq!(l.spawned.len(), 20);
        assert!(l.siege.is_over());
        // A losing roll at a frozen midnight is final too:
        // later ticks do not re-roll into a siege.
        let mut l = FakeLevel::new(18000, 3);
        tick(&mut l);
        l.roll = 0;
        for _ in 0..50 {
            tick(&mut l);
        }
        assert!(l.siege.is_over());
        assert!(l.spawned.is_empty());
    }

    #[test]
    fn missed_midnight_marker_rolls_late_but_only_once() {
        // First observed after the marker (`/time set 18000`
        // is seen as 18001, a jump, or spawning switched on
        // late): tonight's roll still happens, once.
        let mut l = FakeLevel::new(18001, 0);
        tick(&mut l);
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 19);

        let mut l = FakeLevel::new(18000, 0);
        l.spawn_enabled = false;
        tick(&mut l);
        assert!(l.siege.is_over());
        l.spawn_enabled = true;
        l.day_time = 18500;
        tick(&mut l);
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 19);
        // Toggling spawning off/on after the roll clears the
        // siege without buying a fresh roll.
        l.spawn_enabled = false;
        tick(&mut l);
        assert!(l.siege.is_over());
        l.spawn_enabled = true;
        for _ in 0..50 {
            tick(&mut l);
        }
        assert!(l.siege.is_over());
        assert_eq!(l.spawned.len(), 1);
        // Day re-arms: the next midnight rolls again.
        l.sky_darken = 0;
        l.day_time = 1000;
        tick(&mut l);
        l.sky_darken = 4;
        l.day_time = 18000;
        tick(&mut l);
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 19);
    }

    #[test]
    fn try_spawn_and_run_are_no_ops_without_setup() {
        let mut l = FakeLevel::new(18001, 0);
        // Not a siege night at all.
        run(&mut l);
        try_spawn(&mut l);
        assert!(l.spawned.is_empty());
        // Siege night but never set up (spot is the origin).
        l.siege.set_tonight(true);
        try_spawn(&mut l);
        assert!(l.spawned.is_empty());
        assert_eq!(l.siege.zombies_to_spawn(), 0);
    }

    #[test]
    fn gate_default_is_opt_in_off_and_only_opt_in_allows() {
        // EXBY decision A: the default rests off.
        assert_eq!(
            VillageSiegeConfig::default(),
            VillageSiegeConfig::OPT_IN_OFF
        );
        assert_eq!(
            VillageSiegeConfig::OPT_IN_OFF,
            VillageSiegeConfig::opt_in(false)
        );
        assert!(!VillageSiegeConfig::default().allows_siege());
        // Only an explicit opt-in allows the siege.
        assert!(VillageSiegeConfig::opt_in(true).allows_siege());
        // Const, so the resting off state can be pinned at
        // compile time.
        const _: () = assert!(!VillageSiegeConfig::OPT_IN_OFF.allows_siege());
        const _: () = assert!(VillageSiegeConfig::opt_in(true).allows_siege());
    }

    /// A level that does NOT override `siege_config`:
    /// the trait default alone decides the gate. (The
    /// production adapter DOES override, with option A;
    /// see `OptInGateLevel` below.)
    struct DefaultGateLevel(FakeLevel);

    impl SiegeLevel for DefaultGateLevel {
        fn siege(&mut self) -> &mut VillageSiege {
            self.0.siege()
        }
        fn spawn_mobs_and_monsters(&self) -> bool {
            self.0.spawn_mobs_and_monsters()
        }
        fn sky_darken(&self) -> i32 {
            self.0.sky_darken()
        }
        fn day_time(&self) -> i64 {
            self.0.day_time()
        }
        fn next_int_bound(&mut self, bound: i32) -> i32 {
            self.0.next_int_bound(bound)
        }
        fn next_float(&mut self) -> f32 {
            self.0.next_float()
        }
        fn players(&self) -> Vec<SiegePlayer> {
            self.0.players()
        }
        fn is_village_at(&self, pos: [i32; 3]) -> bool {
            self.0.is_village_at(pos)
        }
        fn surface_height(&self, x: i32, z: i32) -> i32 {
            self.0.surface_height(x, z)
        }
        fn zombie_spawn_column_ok(&mut self, pos: [i32; 3]) -> bool {
            self.0.zombie_spawn_column_ok(pos)
        }
        fn spawn_siege_zombie(&mut self, at: [f64; 3]) -> Option<i64> {
            self.0.spawn_siege_zombie(at)
        }
    }

    #[test]
    fn trait_default_gate_is_off_until_opted_in() {
        // No override: the opt-in-off trait default
        // consumes no roll, sets nothing up, and spawns
        // nothing, even on a winning-roll midnight held
        // frozen.
        let mut l = DefaultGateLevel(FakeLevel::new(18000, 0));
        assert_eq!(l.siege_config(), VillageSiegeConfig::OPT_IN_OFF);
        for _ in 0..200 {
            tick(&mut l);
        }
        assert_eq!(l.0.roll_draws, 0);
        assert!(!l.0.siege.is_set_up());
        assert_eq!(l.0.siege.zombies_to_spawn(), 0);
        assert!(l.0.spawned.is_empty());
        // A mid-siege state handed to the default gate is
        // cleared, not run.
        l.0.siege = mid_siege();
        tick(&mut l);
        assert!(l.0.siege.is_over());
        assert!(!l.0.siege.is_set_up());
        assert!(l.0.spawned.is_empty());
    }

    #[test]
    fn opt_in_off_consumes_no_roll_and_late_opt_in_rolls() {
        // Resting off state on a winning-roll night:
        // nothing rolls, sets up, or spawns.
        let mut l = FakeLevel::new(18000, 0);
        l.config = VillageSiegeConfig::OPT_IN_OFF;
        for _ in 0..50 {
            tick(&mut l);
        }
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert_eq!(l.roll_draws, 0);
        assert!(l.spawned.is_empty());
        // Opting in late (never rolled) still gets tonight.
        l.config = VillageSiegeConfig::opt_in(true);
        l.day_time = 18500;
        tick(&mut l);
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 19);
        assert_eq!(l.roll_draws, 1);
    }

    #[test]
    fn toggling_gate_off_mid_siege_clears_without_a_fresh_roll() {
        let mut l = FakeLevel::new(18000, 0);
        l.config = VillageSiegeConfig::opt_in(true);
        tick(&mut l);
        l.day_time = 18001;
        tick(&mut l);
        assert_eq!(l.spawned.len(), 1);
        // Off mid-siege: cleared; back on buys no fresh roll.
        l.config = VillageSiegeConfig::OPT_IN_OFF;
        tick(&mut l);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
        l.config = VillageSiegeConfig::opt_in(true);
        for _ in 0..50 {
            tick(&mut l);
        }
        assert!(l.siege.is_over());
        assert_eq!(l.spawned.len(), 1);
        assert_eq!(l.roll_draws, 1);
        // Day re-arms even while the gate is off, so the
        // next opted-in midnight rolls again.
        l.config = VillageSiegeConfig::OPT_IN_OFF;
        l.sky_darken = 0;
        l.day_time = 1000;
        tick(&mut l);
        l.sky_darken = 4;
        l.day_time = 18000;
        tick(&mut l);
        assert_eq!(l.roll_draws, 1);
        assert_eq!(l.spawned.len(), 1);
        l.config = VillageSiegeConfig::opt_in(true);
        tick(&mut l);
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 19);
        assert_eq!(l.roll_draws, 2);
    }

    #[test]
    fn opted_in_sets_up_and_spawns_twenty() {
        // Opted in, the siege keeps the Horizon shape: 20
        // zombies, first one on the setup tick itself.
        let mut l = FakeLevel::new(18000, 0);
        l.config = VillageSiegeConfig::opt_in(true);
        tick(&mut l);
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 19);
        assert_eq!(l.spawned.len(), 1);
        l.day_time = 18001;
        tick(&mut l);
        assert_eq!(l.spawned.len(), 1);
    }

    #[test]
    fn gate_off_cannot_be_bypassed_via_run_or_try_spawn() {
        let mut l = FakeLevel::new(18001, 0);
        l.config = VillageSiegeConfig::OPT_IN_OFF;
        // Even a fully set-up siege night spawns nothing.
        l.siege = mid_siege();
        try_spawn(&mut l);
        assert!(l.spawned.is_empty());
        run(&mut l);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert!(l.spawned.is_empty());
    }

    #[test]
    fn default_gate_off_opted_in_runs_the_full_siege() {
        // End to end: the trait default runs nothing over a
        // whole winning night, while the same level opted
        // in runs the full 20-zombie siege and ends clean.
        let mut default = DefaultGateLevel(FakeLevel::new(18000, 0));
        for _ in 0..200 {
            tick(&mut default);
        }
        assert_eq!(default.0.roll_draws, 0);
        assert!(default.0.spawned.is_empty());
        assert!(default.0.siege.is_over());
        assert!(!default.0.siege.is_set_up());
        assert_eq!(default.0.siege.zombies_to_spawn(), 0);
        assert_eq!(default.0.siege.spot, [0, 0, 0]);

        let mut l = FakeLevel::new(18000, 0);
        l.config = VillageSiegeConfig::opt_in(true);
        for _ in 0..200 {
            tick(&mut l);
        }
        assert_eq!(l.spawned.len(), 20);
        assert_eq!(l.roll_draws, 1);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 0);
        assert_eq!(l.siege.spot, [0, 0, 0]);
    }

    #[test]
    fn default_gate_consumes_no_roll_across_nights() {
        // The default-off path across nights: frozen at a
        // winning midnight it draws no roll at all, and
        // after a day clear the next midnight still draws
        // none — opting in later is the only way in.
        let mut l = DefaultGateLevel(FakeLevel::new(18000, 0));
        for _ in 0..50 {
            tick(&mut l);
        }
        assert_eq!(l.0.roll_draws, 0);
        assert!(l.0.spawned.is_empty());
        assert!(l.0.siege.is_over());

        l.0.sky_darken = 0;
        l.0.day_time = 1000;
        tick(&mut l);
        l.0.sky_darken = 4;
        l.0.day_time = 18000;
        for _ in 0..50 {
            tick(&mut l);
        }
        assert_eq!(l.0.roll_draws, 0);
        assert!(!l.0.siege.is_set_up());
        assert!(l.0.spawned.is_empty());
    }

    #[test]
    fn gate_off_and_spawn_off_each_block_the_roll_independently() {
        // Ordering of the two pre-roll gates in `night`:
        // neither the opt-in gate (off) nor spawn_mobs/monsters
        // (off) may consume tonight's 1-in-10 while the
        // other is lifted; only both allowing rolls, once,
        // even late.
        let mut l = FakeLevel::new(18000, 0);
        l.config = VillageSiegeConfig::OPT_IN_OFF;
        l.spawn_enabled = false;
        for _ in 0..10 {
            tick(&mut l);
        }
        assert_eq!(l.roll_draws, 0);
        assert!(l.siege.is_over());
        // Spawning back on alone: gate still blocks the roll.
        l.spawn_enabled = true;
        tick(&mut l);
        assert_eq!(l.roll_draws, 0);
        assert!(!l.siege.is_set_up());
        // Gate on alone: spawning off still blocks the roll.
        l.config = VillageSiegeConfig::opt_in(true);
        l.spawn_enabled = false;
        tick(&mut l);
        assert_eq!(l.roll_draws, 0);
        assert!(!l.siege.is_set_up());
        // Both allowing, late: tonight's roll happens once.
        l.spawn_enabled = true;
        l.day_time = 18500;
        tick(&mut l);
        assert_eq!(l.roll_draws, 1);
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 19);
        assert_eq!(l.spawned.len(), 1);
    }

    #[test]
    fn gate_off_direct_entry_points_preserve_the_roll_latch() {
        // Direct entry while opted out, mid-siege state:
        // `try_spawn` is a pure no-op (state untouched),
        // while `run_claiming`/`night` clear the siege
        // without invoking the region claim and without
        // dropping `rolled` — so re-enabling cannot buy a
        // fresh 1-in-10 (see the toggling test above).
        let mut l = FakeLevel::new(18001, 0);
        l.config = VillageSiegeConfig::OPT_IN_OFF;
        l.siege = mid_siege();
        try_spawn(&mut l);
        assert!(l.spawned.is_empty());
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 7);
        assert_eq!(l.siege.spot, [32, 64, -32]);

        let mut claimed = false;
        run_claiming(&mut l, &mut || {
            claimed = true;
            true
        });
        assert!(!claimed);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 0);
        assert_eq!(l.siege.spot, [0, 0, 0]);
        assert!(l.siege.rolled);
        assert!(l.spawned.is_empty());

        l.siege = mid_siege();
        assert_eq!(night(&mut l), None);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 0);
        assert_eq!(l.siege.spot, [0, 0, 0]);
        assert!(l.siege.rolled);
        assert_eq!(l.roll_draws, 0);
        assert!(l.spawned.is_empty());
    }

    #[test]
    fn gate_off_setup_and_find_spawn_pos_are_pure_no_ops() {
        // The remaining direct entry points: setup must not
        // claim a spot/arm counters/draw RNG while opted
        // out, and the spawn-pos search must not draw.
        // Both leave a mid-siege state exactly as found
        // (clearing is `night`/`run_claiming`'s job).
        let mut l = FakeLevel::new(18001, 0);
        l.config = VillageSiegeConfig::OPT_IN_OFF;
        l.siege = mid_siege();
        assert!(!try_to_setup(&mut l));
        assert!(!l.try_to_setup_siege());
        assert_eq!(find_spawn_pos(&mut l, [32, 64, -32]), None);
        assert_eq!(l.find_siege_spawn_pos([32, 64, -32]), None);
        assert_eq!(l.roll_draws, 0);
        assert_eq!(l.spawn_pos_draws, 0);
        assert_eq!(l.float_draws, 0);
        assert!(l.spawned.is_empty());
        assert!(!l.siege.is_over());
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 7);
        assert_eq!(l.siege.next_spawn_time, 2);
        assert_eq!(l.siege.spot, [32, 64, -32]);
        assert!(l.siege.rolled);

        // Opted in, setup still claims directly: spot
        // claimed, 20 armed, RNG drawn.
        for config in [VillageSiegeConfig::opt_in(true)] {
            let mut l = FakeLevel::new(18001, 0);
            l.config = config;
            l.siege.set_tonight(true);
            assert!(try_to_setup(&mut l), "config {config:?}");
            assert_eq!(l.siege.zombies_to_spawn(), 20, "config {config:?}");
            assert!(l.float_draws > 0, "config {config:?}");
            assert!(l.spawn_pos_draws > 0, "config {config:?}");
            let spot = l.siege.spot;
            assert!(
                find_spawn_pos(&mut l, spot).is_some(),
                "config {config:?}"
            );
        }
    }

    #[test]
    fn reaffirming_opt_in_mid_siege_is_seamless() {
        // Re-supplying the same opted-in config mid-siege
        // (e.g. a config reload) is not a toggle off: no
        // clear, no fresh roll, cadence/count continue.
        let mut l = FakeLevel::new(18000, 0);
        l.config = VillageSiegeConfig::opt_in(true);
        tick(&mut l);
        l.day_time = 18001;
        tick(&mut l);
        assert_eq!(l.spawned.len(), 1);
        l.config = VillageSiegeConfig::opt_in(true);
        for _ in 0..200 {
            tick(&mut l);
        }
        assert_eq!(l.spawned.len(), 20);
        assert_eq!(l.roll_draws, 1);
        assert!(l.siege.is_over());
    }

    #[test]
    fn gate_off_after_a_losing_roll_buys_no_fresh_roll() {
        // Losing night opted in, then off/on: the
        // latch holds, tonight stays lost, no second draw.
        let mut l = FakeLevel::new(18000, 3);
        tick(&mut l);
        assert_eq!(l.roll_draws, 1);
        assert!(l.siege.is_over());
        l.config = VillageSiegeConfig::OPT_IN_OFF;
        l.roll = 0;
        tick(&mut l);
        l.config = VillageSiegeConfig::opt_in(true);
        for _ in 0..50 {
            tick(&mut l);
        }
        assert_eq!(l.roll_draws, 1);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert!(l.spawned.is_empty());
    }

    #[test]
    fn direct_setup_cannot_rearm_mid_siege_or_arm_off_night() {
        // The trait default is public, so it must not bypass
        // the midnight roll: no setup on a night that is not
        // a siege night, and no re-arming to 20 once set up.
        for config in [VillageSiegeConfig::opt_in(true)] {
            // Never rolled / losing / day-cleared night.
            let mut l = FakeLevel::new(18001, 0);
            l.config = config;
            assert!(!try_to_setup(&mut l), "config {config:?}");
            assert!(!l.try_to_setup_siege(), "config {config:?}");
            l.siege.set_tonight(false);
            assert!(!try_to_setup(&mut l), "config {config:?}");
            assert_eq!(l.float_draws, 0, "config {config:?}");
            assert_eq!(l.spawn_pos_draws, 0, "config {config:?}");
            assert_eq!(l.siege.zombies_to_spawn(), 0, "config {config:?}");
            assert!(l.spawned.is_empty(), "config {config:?}");

            // Mid-siege: count, spot, and cadence untouched,
            // and the running siege still drains normally.
            let mut l = FakeLevel::new(18001, 0);
            l.config = config;
            l.siege = mid_siege();
            assert!(!try_to_setup(&mut l), "config {config:?}");
            assert!(!l.try_to_setup_siege(), "config {config:?}");
            assert_eq!(l.float_draws, 0, "config {config:?}");
            assert_eq!(l.spawn_pos_draws, 0, "config {config:?}");
            assert_eq!(l.siege.zombies_to_spawn(), 7, "config {config:?}");
            assert_eq!(l.siege.next_spawn_time, 2, "config {config:?}");
            assert_eq!(l.siege.spot, [32, 64, -32], "config {config:?}");
            for _ in 0..200 {
                tick(&mut l);
            }
            assert_eq!(l.spawned.len(), 7, "config {config:?}");
            assert!(l.siege.is_over(), "config {config:?}");

            // The legitimate path is unchanged: an un-set-up
            // siege night still sets up and arms 20.
            let mut l = FakeLevel::new(18001, 0);
            l.config = config;
            l.siege.set_tonight(true);
            assert!(try_to_setup(&mut l), "config {config:?}");
            assert_eq!(l.siege.zombies_to_spawn(), 20, "config {config:?}");
        }
    }

    #[test]
    fn gate_off_clears_in_a_non_overworld_level_default_untouched() {
        // `night`'s non-overworld early return sat before
        // the gate-off clear, so opting out left a mid-siege
        // state standing there while `run_claiming` cleared
        // it. Gate off now clears (roll latch preserved, no
        // roll consumed, nothing spawns); opted in keeps
        // the exact old early return: state untouched.
        let mut l = FakeLevel::new(18001, 0);
        l.overworld = false;
        l.config = VillageSiegeConfig::OPT_IN_OFF;
        l.siege = mid_siege();
        tick(&mut l);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 0);
        assert_eq!(l.siege.next_spawn_time, 0);
        assert_eq!(l.siege.spot, [0, 0, 0]);
        assert!(l.siege.rolled);
        assert_eq!(l.roll_draws, 0);
        assert!(l.spawned.is_empty());

        for config in [VillageSiegeConfig::opt_in(true)] {
            let mut l = FakeLevel::new(18001, 0);
            l.overworld = false;
            l.config = config;
            l.siege = mid_siege();
            tick(&mut l);
            assert!(!l.siege.is_over(), "config {config:?}");
            assert!(l.siege.is_set_up(), "config {config:?}");
            assert_eq!(l.siege.zombies_to_spawn(), 7, "config {config:?}");
            assert_eq!(l.siege.next_spawn_time, 2, "config {config:?}");
            assert_eq!(l.siege.spot, [32, 64, -32], "config {config:?}");
            assert_eq!(l.roll_draws, 0, "config {config:?}");
            assert!(l.spawned.is_empty(), "config {config:?}");
        }
    }

    /// Production adapter shape (EXBY option A): overrides
    /// `siege_config` with `opt_in(flag)` where `flag` is
    /// the `village-siege` config value, default false --
    /// mirroring `src/server.rs` `SiegeAdapter`, which this
    /// crate cannot import.
    struct OptInGateLevel {
        inner: FakeLevel,
        village_siege: bool,
    }

    impl SiegeLevel for OptInGateLevel {
        fn siege(&mut self) -> &mut VillageSiege {
            self.inner.siege()
        }
        fn siege_config(&self) -> VillageSiegeConfig {
            VillageSiegeConfig::opt_in(self.village_siege)
        }
        fn spawn_mobs_and_monsters(&self) -> bool {
            self.inner.spawn_mobs_and_monsters()
        }
        fn sky_darken(&self) -> i32 {
            self.inner.sky_darken()
        }
        fn day_time(&self) -> i64 {
            self.inner.day_time()
        }
        fn next_int_bound(&mut self, bound: i32) -> i32 {
            self.inner.next_int_bound(bound)
        }
        fn next_float(&mut self) -> f32 {
            self.inner.next_float()
        }
        fn players(&self) -> Vec<SiegePlayer> {
            self.inner.players()
        }
        fn is_village_at(&self, pos: [i32; 3]) -> bool {
            self.inner.is_village_at(pos)
        }
        fn surface_height(&self, x: i32, z: i32) -> i32 {
            self.inner.surface_height(x, z)
        }
        fn zombie_spawn_column_ok(&mut self, pos: [i32; 3]) -> bool {
            self.inner.zombie_spawn_column_ok(pos)
        }
        fn spawn_siege_zombie(&mut self, at: [f64; 3]) -> Option<i64> {
            self.inner.spawn_siege_zombie(at)
        }
    }

    #[test]
    fn gate_off_all_evening_opt_in_before_midnight_rolls_at_marker() {
        // Option A across the whole evening: dark
        // (sky_darken >= 4) but before the 18000 marker,
        // the resting off gate draws no roll and sets
        // nothing up; opting in one tick before the
        // marker still rolls nothing early, and the
        // marker itself then rolls exactly once.
        let mut l = FakeLevel::new(13000, 0);
        l.config = VillageSiegeConfig::OPT_IN_OFF;
        for t in [13000, 15000, 17999] {
            l.day_time = t;
            tick(&mut l);
            assert_eq!(l.roll_draws, 0);
            assert!(l.siege.is_over());
            assert!(!l.siege.is_set_up());
            assert!(l.spawned.is_empty());
        }
        l.config = VillageSiegeConfig::opt_in(true);
        l.day_time = 17999;
        tick(&mut l);
        assert_eq!(l.roll_draws, 0);
        assert!(!l.siege.is_set_up());
        assert!(l.spawned.is_empty());
        l.day_time = 18000;
        tick(&mut l);
        assert_eq!(l.roll_draws, 1);
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 19);
        assert_eq!(l.spawned.len(), 1);
        l.day_time = 18001;
        tick(&mut l);
        assert_eq!(l.spawned.len(), 1);
    }

    #[test]
    fn production_opt_in_default_off_then_explicit_on() {
        // Default config (village-siege=false): the gate
        // is OPT_IN_OFF and a winning
        // midnight roll is never even consumed.
        let mut l = OptInGateLevel {
            inner: FakeLevel::new(18000, 0),
            village_siege: false,
        };
        assert_eq!(l.siege_config(), VillageSiegeConfig::OPT_IN_OFF);
        assert!(!l.siege_config().allows_siege());
        for _ in 0..50 {
            tick(&mut l);
        }
        assert_eq!(l.inner.roll_draws, 0);
        assert!(l.inner.siege.is_over());
        assert!(!l.inner.siege.is_set_up());
        assert!(l.inner.spawned.is_empty());
        // Explicit opt-in (village-siege=true, e.g. via
        // /reload): tonight's roll now happens, once, and
        // the full 20-zombie siege runs.
        l.village_siege = true;
        assert_eq!(
            l.siege_config(),
            VillageSiegeConfig::opt_in(true)
        );
        l.inner.day_time = 18500;
        tick(&mut l);
        assert_eq!(l.inner.roll_draws, 1);
        assert!(l.inner.siege.is_set_up());
        assert_eq!(l.inner.siege.zombies_to_spawn(), 19);
        for _ in 0..200 {
            tick(&mut l);
        }
        assert_eq!(l.inner.spawned.len(), 20);
        assert!(l.inner.siege.is_over());
    }

    #[test]
    fn direct_try_spawn_cannot_exceed_the_armed_count() {
        // The trait default is a public entry point: while
        // the count was spent only in `run_claiming`, a
        // direct `try_spawn_siege_zombie` call spawned
        // without bound and the armed count never drained.
        // Now each attempt spends one, so direct calls stop
        // at the armed 7 exactly like the tick path.
        let mut l = FakeLevel::new(18001, 0);
        l.siege = mid_siege();
        for _ in 0..20 {
            l.try_spawn_siege_zombie();
        }
        assert_eq!(l.spawned.len(), 7);
        assert_eq!(l.siege.zombies_to_spawn(), 0);

        // A failed attempt spends its count too (Horizon's
        // tick decrements after trySpawn unconditionally):
        // no spawnable column drains the siege to its end
        // instead of retrying the same zombie forever.
        let mut l = FakeLevel::new(18001, 0);
        l.siege = mid_siege();
        l.column_ok = false;
        try_spawn(&mut l);
        assert!(l.spawned.is_empty());
        assert_eq!(l.siege.zombies_to_spawn(), 6);
        for _ in 0..200 {
            tick(&mut l);
        }
        assert!(l.spawned.is_empty());
        assert_eq!(l.siege.zombies_to_spawn(), 0);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
    }

    #[test]
    fn direct_setup_marks_set_up_so_it_cannot_rearm() {
        // Regression: setup left `set_up` for `run_claiming`
        // to set, so a direct trait-default setup armed 20
        // zombies in a not-set-up state: `try_spawn`
        // refused them and a second direct setup re-armed
        // 20 at a fresh spot, contradicting the module
        // contract. Setup now marks itself set up.
        let mut l = FakeLevel::new(18001, 0);
        l.config = VillageSiegeConfig::opt_in(true);
        l.siege.set_tonight(true);
        assert!(l.try_to_setup_siege());
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 20);
        let spot = l.siege.spot;
        let draws = (l.float_draws, l.spawn_pos_draws);
        // Second direct setup: pure no-op.
        assert!(!l.try_to_setup_siege());
        assert!(!try_to_setup(&mut l));
        assert_eq!(l.siege.zombies_to_spawn(), 20);
        assert_eq!(l.siege.spot, spot);
        assert_eq!((l.float_draws, l.spawn_pos_draws), draws);
        // The armed count is spawnable directly.
        l.try_spawn_siege_zombie();
        assert_eq!(l.spawned.len(), 1);
        assert_eq!(l.siege.zombies_to_spawn(), 19);

        // No spot found: still set up with zero zombies,
        // so a direct retry cannot re-search/re-arm either;
        // the tick path ends the night as before.
        let mut l = FakeLevel::new(18001, 0);
        l.config = VillageSiegeConfig::opt_in(true);
        l.column_ok = false;
        l.siege.set_tonight(true);
        assert!(l.try_to_setup_siege());
        assert!(l.siege.is_set_up());
        assert_eq!(l.siege.zombies_to_spawn(), 0);
        let draws = (l.float_draws, l.spawn_pos_draws);
        assert!(!l.try_to_setup_siege());
        assert_eq!((l.float_draws, l.spawn_pos_draws), draws);
        tick(&mut l);
        assert!(l.siege.is_over());
        assert!(!l.siege.is_set_up());
        assert!(l.spawned.is_empty());
    }

    #[test]
    fn direct_setup_and_spawn_mirror_nights_level_conditions() {
        // Regression: the direct trait-default entry
        // points checked only the opt-in gate, so a call
        // entering mid-siege bypassed `night`'s day
        // clear / spawn-off clear / overworld check: a
        // zombie spawned in daylight (or with mob
        // spawning off, or in a non-overworld level)
        // before the next tick could clear the state,
        // and a daylight setup armed 20 that then
        // spawned that evening on a night that never
        // rolled. Both entry points now mirror those
        // conditions as pure no-ops (state and RNG
        // untouched; clearing stays `night`'s job), and
        // restoring the conditions lets the same state
        // proceed, proving nothing was consumed.
        for case in 0..3 {
            let block = |l: &mut FakeLevel| match case {
                0 => l.sky_darken = 0,
                1 => l.spawn_enabled = false,
                _ => l.overworld = false,
            };
            let unblock = |l: &mut FakeLevel| {
                l.sky_darken = 4;
                l.spawn_enabled = true;
                l.overworld = true;
            };

            // Spawn: mid-siege count/spot preserved, no
            // zombie, until the conditions hold again.
            let mut l = FakeLevel::new(18001, 0);
            l.siege = mid_siege();
            block(&mut l);
            try_spawn(&mut l);
            l.try_spawn_siege_zombie();
            assert!(l.spawned.is_empty(), "case {case}");
            assert_eq!(l.siege.zombies_to_spawn(), 7, "case {case}");
            assert_eq!(l.siege.spot, [32, 64, -32], "case {case}");
            unblock(&mut l);
            l.try_spawn_siege_zombie();
            assert_eq!(l.spawned.len(), 1, "case {case}");
            assert_eq!(l.siege.zombies_to_spawn(), 6, "case {case}");

            // Setup: an un-set-up siege night arms
            // nothing and draws no RNG while blocked.
            let mut l = FakeLevel::new(18001, 0);
            l.siege.set_tonight(true);
            block(&mut l);
            assert!(!try_to_setup(&mut l), "case {case}");
            assert!(!l.try_to_setup_siege(), "case {case}");
            assert!(!l.siege.is_set_up(), "case {case}");
            assert_eq!(l.siege.zombies_to_spawn(), 0, "case {case}");
            assert_eq!(l.float_draws, 0, "case {case}");
            assert_eq!(l.spawn_pos_draws, 0, "case {case}");
            assert!(l.spawned.is_empty(), "case {case}");
            unblock(&mut l);
            assert!(l.try_to_setup_siege(), "case {case}");
            assert_eq!(l.siege.zombies_to_spawn(), 20, "case {case}");
        }
    }

    #[test]
    fn tick_reads_the_gate_once_per_siege_tick() {
        // Speed pin: night() proves the opt-in gate, so
        // tick/run_claiming must not re-read
        // siege_config() (a config lock
        // read on the production adapter) in the same
        // tick. Setup tick: night + try_to_setup +
        // find_siege_spawn_pos + try_spawn +
        // find_siege_spawn_pos (trait entries keep their
        // own checks) = 5; a cadence waiting tick is
        // night alone = 1 (was 2); a spawn tick is
        // night + try_spawn + find = 3 (was 4).
        let mut l = FakeLevel::new(18000, 0);
        tick(&mut l);
        assert_eq!(l.spawned.len(), 1);
        assert_eq!(l.config_reads.get(), 5);
        l.config_reads.set(0);
        tick(&mut l);
        assert_eq!(l.spawned.len(), 1);
        assert_eq!(l.config_reads.get(), 1);
        tick(&mut l);
        l.config_reads.set(0);
        tick(&mut l);
        assert_eq!(l.spawned.len(), 2);
        assert_eq!(l.config_reads.get(), 3);
        // Direct entry points still gate themselves.
        l.config = VillageSiegeConfig::OPT_IN_OFF;
        l.config_reads.set(0);
        run(&mut l);
        assert!(l.siege.is_over());
        assert!(l.config_reads.get() >= 1);
    }

    #[test]
    fn tick_takes_one_state_borrow_per_stage() {
        // Speed pin: the hot tick path used to take a
        // siege() call per field (waiting tick 6, spawn
        // tick 12). Each stage now borrows the state
        // once, and `night` reports `set_up` from its
        // own borrow so `run_claiming_gated` takes none
        // for the set-up check: a cadence waiting tick
        // is night + cadence = 2 (was 3), a spawn tick
        // adds try_spawn's snapshot + count spend = 4
        // (was 5).
        let mut l = FakeLevel::new(18000, 0);
        tick(&mut l);
        assert_eq!(l.spawned.len(), 1);
        l.siege_calls = 0;
        tick(&mut l);
        assert_eq!(l.spawned.len(), 1);
        assert_eq!(l.siege_calls, 2);
        tick(&mut l);
        l.siege_calls = 0;
        tick(&mut l);
        assert_eq!(l.spawned.len(), 2);
        assert_eq!(l.siege_calls, 4);
    }

    #[test]
    fn night_reports_set_up_from_its_own_borrow() {
        // `night`'s `Some(set_up)` is what lets `tick`
        // skip re-borrowing the state in
        // `run_claiming_gated`: a fresh winning roll
        // reports setup pending, a set-up siege reports
        // `Some(true)` in one borrow, and every
        // non-siege outcome (losing roll, gate off, day)
        // is `None` with its old side effects intact.
        let mut l = FakeLevel::new(18000, 0);
        assert_eq!(night(&mut l), Some(false));
        assert_eq!(l.roll_draws, 1);
        tick(&mut l);
        assert_eq!(l.spawned.len(), 1);
        l.siege_calls = 0;
        assert_eq!(night(&mut l), Some(true));
        assert_eq!(l.siege_calls, 1);

        let mut l = FakeLevel::new(18000, 3);
        assert_eq!(night(&mut l), None);
        assert_eq!(l.roll_draws, 1);
        assert!(l.siege.is_over());

        let mut l = FakeLevel::new(18000, 0);
        l.config = VillageSiegeConfig::OPT_IN_OFF;
        l.siege = mid_siege();
        assert_eq!(night(&mut l), None);
        assert_eq!(l.roll_draws, 0);
        assert!(l.siege.is_over());
        assert!(l.siege.rolled);

        let mut l = FakeLevel::new(1000, 0);
        l.sky_darken = 0;
        l.siege = mid_siege();
        assert_eq!(night(&mut l), None);
        assert!(l.siege.is_over());
        assert!(!l.siege.rolled);
    }

    #[test]
    fn direct_find_spawn_pos_mirrors_nights_level_conditions() {
        // Regression: `find_spawn_pos` was the last direct
        // entry point not mirroring `night`'s level
        // conditions, so a direct trait-default call in
        // daylight (or with mob spawning off, or in a
        // non-overworld level) consumed spawn-pos RNG and
        // returned a spawnable column while
        // `try_to_setup`/`try_spawn` were pure no-ops.
        // Now it is a pure no-op too, and restoring the
        // conditions lets the same search proceed, proving
        // nothing was consumed.
        for case in 0..3 {
            let mut l = FakeLevel::new(18001, 0);
            match case {
                0 => l.sky_darken = 0,
                1 => l.spawn_enabled = false,
                _ => l.overworld = false,
            }
            assert_eq!(
                find_spawn_pos(&mut l, [32, 64, -32]),
                None,
                "case {case}"
            );
            assert_eq!(
                l.find_siege_spawn_pos([32, 64, -32]),
                None,
                "case {case}"
            );
            assert_eq!(l.spawn_pos_draws, 0, "case {case}");
            assert!(l.spawned.is_empty(), "case {case}");
            l.sky_darken = 4;
            l.spawn_enabled = true;
            l.overworld = true;
            assert!(
                find_spawn_pos(&mut l, [32, 64, -32]).is_some(),
                "case {case}"
            );
            assert!(l.spawn_pos_draws > 0, "case {case}");
        }
    }

    #[test]
    fn find_spawn_pos_offset_is_exact_at_the_i32_edge() {
        // The drawn offset is -8..=7 in one saturating
        // add: at i32::MAX a +7 draw stays at the edge
        // (add-then-subtract saturated at MAX and then
        // walked back to MAX - 8), and at i32::MIN a -8
        // draw saturates at the edge.
        let mut l = FakeLevel::new(18001, 15);
        assert_eq!(
            find_spawn_pos(&mut l, [i32::MAX, 64, i32::MAX]),
            Some([
                f64::from(i32::MAX) + 0.5,
                64.0,
                f64::from(i32::MAX) + 0.5
            ])
        );
        let mut l = FakeLevel::new(18001, 0);
        assert_eq!(
            find_spawn_pos(&mut l, [i32::MIN, 64, i32::MIN]),
            Some([
                f64::from(i32::MIN) + 0.5,
                64.0,
                f64::from(i32::MIN) + 0.5
            ])
        );
        // Away from the edge the offset is unchanged:
        // draw 15 is +7, draw 0 is -8.
        let mut l = FakeLevel::new(18001, 15);
        assert_eq!(
            find_spawn_pos(&mut l, [100, 64, -100]),
            Some([107.5, 64.0, -92.5])
        );
        let mut l = FakeLevel::new(18001, 0);
        assert_eq!(
            find_spawn_pos(&mut l, [100, 64, -100]),
            Some([92.5, 64.0, -107.5])
        );
    }
}
