//! `WanderingTraderSpawner`'s clock and the `WanderingTraderData` saved with the world.
//!
//! Bedrock status (2026-12-17 EDIT, unrun — not PASS, not
//! phone-proven):
//!
//! LIVE single owner (default AND opt-out builds): this
//! module's clock core (`Spawner`: `load_pair`, `due`,
//! `tick_attempt`, `resolve_attempt`, `spawned`,
//! `save_pair`, `saved`) plus the pure placement core
//! (`spawn_decision`, `spawn_candidate`,
//! `has_space_cells`, `placement`, `spawn_center`,
//! `find_first_poi`). Production caller chain:
//! `src/server.rs` `tick_wandering_trader_spawner` ticks ONE
//! held clock per overworld tick (`DirectVillagerState` in the
//! default build, `TraderSpawnerState` in the opt-out build —
//! both are now thin holders over this `Spawner`, the former
//! local duplicate clock logic in `src/villager.rs` is
//! deleted), persists the `(spawn_delay, spawn_chance)` pair,
//! and on `Attempt` calls `entities::wandering_trader_spawn`,
//! which runs `spawn_decision` (uniform living-player pick,
//! 1-in-10 gate, first bell within 48 via `find_first_poi`
//! over the server `PoiManager` as reference/`home`),
//! `spawn_candidate` (10 columns, radius 48; llamas radius 4),
//! `has_space_cells` (2x3x2 empty-collision box over the
//! Bedrock collision table) and `placement`, then spawns the
//! trader at `spawn_center` + 2 leashed trader llamas into
//! the overworld mob list — the output effect. The
//! `src/villager.rs` `trader_*` names are one-line delegates
//! to this core (adapter surface for its tests), not a second
//! decision. Harmonization limits, not fabricated: the
//! `without_wandering_trader_spawns` biome verdict is still
//! passed `false` (no Bedrock biome-tag table carries it;
//! Java tag is the_void-class), candidate columns are not
//! loaded-checked (`BlockAccess` has no loaded query), and
//! empty-collision reads the Bedrock shape table, not
//! Horizon's registry. The Bedrock `/mobevent` gate is live
//! too: `mob_event_enabled` (this module, single owner of
//! the stored keys) is read by the server tick from the
//! command storage `/mobevent` writes, so
//! `wandering_trader_event=false` or `events_enabled=false`
//! freezes the clock before any roll (the domobspawning
//! gate's shape); the patrol/dragon events are not this
//! module's and stay unwired.
//!
//! Trader trade-xp (LIVE): a wandering trader has no
//! experience bar and no career levels (Minecraft Wiki,
//! Trading: trading rewards the player some experience,
//! the trader has no levels to gain, and its offer table
//! carries no villager-experience column), so
//! [`trader_trade_xp`] is the canonical verdict: trader
//! xp/level never move, no level-up bonus or regeneration
//! is ever paid. Production caller: `src/entities.rs`
//! `execute_trade` branches `wandering_trader` onto
//! `trader_trade_xp` (discarding the offer table's
//! `villager_xp: 1`, normalising a corrupt stored pair
//! with one offer refresh) instead of the villager
//! accumulation — the output effect. Still unrun in this
//! lane: not PASS, not phone-proven.
//!
//! DEMOTED `#[cfg(test)]` (compile-enforced, tnt/cat pattern):
//! the clock getters (`is_dirty`/`tick_delay`/`spawn_delay`/
//! `chance`/`ticks_until_attempt`/`advance`/`attempt_due_roll`)
//! and `SpawnDecision::result`/`Placement::result` — no
//! production caller (the former `src/villager.rs` wrapper
//! delegates and their test-only uses are deleted; tests read
//! the persisted pair / attempt outcomes instead).
//! `SPACE_OFFSETS` is private, reached only through
//! `has_space_cells` inside this module. Also demoted:
//! `Spawner::load`/`to_save` and the `Tag` import they
//! alone used — `load_pair`/`save_pair` now write/read
//! the fields directly, so the compound forms have no
//! production caller left, only the tests pinning the
//! pair forms against them; leaving them compiled was
//! dead code in every non-test build, and the header's
//! former claim that production reached them through
//! the pair forms was stale. `BIOME_TAG` (read only by the
//! demoted `spawn`; it was an unread private const — a
//! dead_code warning in every build — while `spawn`
//! duplicated its literal), `TraderLevel`,
//! `Spawner::attempt_due`, `Spawner::tick`,
//! `spawn`, `spawn_llama`, `find_spawn_near`, `has_space` and
//! the `&World`/`&BlockFacts` `nearest_bell` — the Java-shaped
//! level body. No `src/` type implements `CustomSpawnerLevel`;
//! a stub would be a fake caller, so it was not fabricated.
//! The pure core above is its Bedrock harmonization (same
//! order/rolls/radii), driven by the real caller chain.
//! Unrun until integrator TEST.
#[cfg(test)]
use crate::custom_spawner::CustomSpawnerLevel;
#[cfg(test)]
use horizon_client::{
    blocks::BlockFacts,
    collisions::SceneCollisions,
    mobs::{Species, leash::Holder, spawn_rules, trader},
    world::World,
};
#[cfg(test)]
use horizon_core::nbt::Tag;
use horizon_core::position::BlockPos;
#[cfg(test)]
use horizon_core::{geometry::Vec3, random::RandomSource};
#[cfg(test)]
use horizon_world::{block_collision::BlockCollisionRegistry, collision_context::CollisionContext};

/// `WanderingTraderSpawner` check interval.
const TICK_DELAY: i32 = 1200;
/// Delay between spawn attempts.
const SPAWN_DELAY: i32 = 24000;
/// First-attempt chance; +25 per failed attempt.
const MIN_CHANCE: i32 = 25;
/// Chance cap.
const MAX_CHANCE: i32 = 75;
/// `find_spawn_near` tries before giving up.
pub const ATTEMPTS: i32 = 10;
/// Extra 1-in-10 gate inside `spawn` (`next_int_bound(10)`).
pub const GATE_BOUND: i32 = 10;
/// Bell-reference search radius (`nearest_bell(player, 48)`).
pub const REFERENCE_RADIUS: i32 = 48;
/// Spot search radius around the reference.
pub const SPOT_RADIUS: i32 = 48;
/// Trader llamas spawned with the trader, each leashed to it.
pub const LLAMA_COUNT: usize = 2;
/// Llama spot search radius (`spawn_trader_llama(id, 4)`).
pub const LLAMA_RADIUS: i32 = 4;
/// Biome tag that refuses the spot (`chunk_biome_has`).
/// Test-only: only the demoted Java-shaped `spawn` reads it;
/// the live Bedrock caller passes `placement`'s biome verdict
/// `false` (no Bedrock biome-tag table carries it, see header).
#[cfg(test)]
const BIOME_TAG: &str = "minecraft:without_wandering_trader_spawns";

/// Stored `/mobevent` key for this spawner's event toggle
/// (written by `src/commands.rs` `cmd_mobevent` into the
/// Bedrock command storage; read by the server tick).
pub const MOB_EVENT_STORAGE_KEY: &str =
    "mobevent:minecraft:wandering_trader_event";
/// Stored `/mobevent` key for the master events toggle.
pub const MOB_EVENTS_ENABLED_STORAGE_KEY: &str =
    "mobevent:events_enabled";

/// Bedrock `/mobevent` verdict for this spawner: both
/// toggles default to true, only a stored `"false"`
/// disables (absent/corrupt values keep the default, as
/// the command only ever stores `true`/`false`), and the
/// master `events_enabled=false` refuses regardless of the
/// per-event toggle — re-enabling the master does not
/// clear a per-event `false`. Harmonization of Horizon's
/// `spawn_wandering_traders` gamerule gate onto Bedrock's
/// mob-event toggles, the only switch Bedrock carries.
/// `#[inline]`: the server tick in another crate
/// (`src/server.rs`, see header) reads this every tick,
/// as it does [`Spawner::due`], [`Spawner::tick_attempt`]
/// and [`Spawner::save_pair`]; without it none of these
/// small bodies can cross the crate boundary, so every
/// tick pays plain calls for a decrement, two string
/// compares and a flag test. Semantics unchanged.
#[inline]
pub fn mob_event_enabled(
    events_enabled: Option<&str>,
    trader_event: Option<&str>,
) -> bool {
    events_enabled != Some("false") && trader_event != Some("false")
}

/// Trader xp after any trade: always 0. A wandering trader
/// has no experience bar (see header), so no offer's
/// villager-xp value may accumulate on it — the live offer
/// table's `villager_xp: 1` per trader offer is exactly the
/// non-vanilla input [`trader_trade_xp`] refuses.
pub const TRADER_XP: i32 = 0;
/// Trader level after any trade: always 1, the stored
/// placeholder the Bedrock trade state carries. It is not
/// a career level — the trader cannot level up, unlock
/// offers by trading, or wear a higher badge.
pub const TRADER_LEVEL: i32 = 1;

/// Everything one completed wandering-trader trade rewards,
/// resolved whole by [`trader_trade_xp`]: the caller stores
/// `xp`/`level`, spawns the `player_xp` orb, and refreshes
/// offers only when `needs_offer_refresh` (a corrupt stored
/// pair left by the old villager-path accumulation).
/// `leveled_up`/`regen_ticks` are spelled out, always
/// `false`/`0`, so the integrator branch cannot re-derive
/// a level-up from the normalised pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TraderTradeXp {
    /// Stored trader xp after the trade ([`TRADER_XP`]).
    pub xp: i32,
    /// Stored trader level after the trade ([`TRADER_LEVEL`]).
    pub level: i32,
    /// Player xp orb this trade rewards: the canonical
    /// villager-trade roll with no level-up bonus, ever.
    pub player_xp: i32,
    /// Always `false`: a trader never levels up.
    pub leveled_up: bool,
    /// Always 0: no level-up, no Regeneration.
    pub regen_ticks: i32,
    /// The stored pair was not already ([`TRADER_XP`],
    /// [`TRADER_LEVEL`]), so offers built for a corrupt
    /// level must rebuild once.
    pub needs_offer_refresh: bool,
}

/// Resolve one completed wandering-trader trade's xp.
/// `offer_villager_xp` is accepted only so the caller hands
/// over the offer's stored value and this verdict visibly
/// discards it: whatever it says (the live table says 1),
/// trader xp stays [`TRADER_XP`] and level stays
/// [`TRADER_LEVEL`], even from a corrupt stored pair the
/// old accumulation produced (xp 250 / level 5 normalises
/// back, paying no bonus or regeneration for doing so).
/// The player still gains experience for trading with a
/// wandering trader (Minecraft Wiki, Trading), so
/// `player_xp` is the canonical
/// `villager_level::player_trade_xp` roll clamped to
/// 3..=6 with `leveled_up = false` — never the +5.
pub fn trader_trade_xp(
    stored_xp: i32,
    stored_level: i32,
    offer_villager_xp: i32,
    player_roll: i32,
) -> TraderTradeXp {
    let _ = offer_villager_xp;
    TraderTradeXp {
        xp: TRADER_XP,
        level: TRADER_LEVEL,
        player_xp: crate::villager_level::player_trade_xp(
            player_roll, true, false),
        leveled_up: false,
        regen_ticks: 0,
        needs_offer_refresh: stored_xp != TRADER_XP
            || stored_level != TRADER_LEVEL,
    }
}

/// One tick's spawner decision ([`Spawner::tick_attempt`]),
/// Bedrock harmonization of the `tick` clock+roll half.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnAttempt {
    /// No attempt this tick (still counting down).
    NotDue,
    /// Attempt was due but the roll beat `chance`; the stored
    /// chance has already escalated for the next attempt.
    RollFailed { chance: i32 },
    /// Roll passed: place the trader now, then report back
    /// via [`Spawner::resolve_attempt`].
    Attempt { chance: i32 },
}

/// Outcome of a placement try after `Attempt`, as `spawn`
/// distinguishes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnResult {
    /// Trader (+ llamas) placed: chance resets to the minimum.
    Spawned,
    /// No living player: `spawn` returns true here, so this
    /// also resets the chance — not a failed attempt.
    NoPlayers,
    /// Placement failed (gate, no spot, no space, biome):
    /// the escalated chance stands.
    Failed,
}

/// First half of `spawn` as a pure decision (see
/// [`spawn_decision`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnDecision {
    /// No living player (`SpawnResult::NoPlayers`).
    NoPlayers,
    /// The extra 1-in-10 gate refused (`SpawnResult::Failed`).
    GateFailed,
    /// Place near `reference` (first bell within
    /// [`REFERENCE_RADIUS`] of the picked `player`, else
    /// `player`); `reference` is also the visit anchor
    /// (`trader::start_visit`).
    Place { player: [i32; 3], reference: [i32; 3] },
}
impl SpawnDecision {
    /// Spawner outcome when placement never runs; `Place`
    /// still owes a [`Placement`] verdict, so `None`.
    #[cfg(test)]
    pub fn result(self) -> Option<SpawnResult> {
        match self {
            Self::NoPlayers => Some(SpawnResult::NoPlayers),
            Self::GateFailed => Some(SpawnResult::Failed),
            Self::Place { .. } => None,
        }
    }
}

/// Second half of `spawn`: spot/space/biome verdicts in
/// Horizon order (space before biome).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// Spawn at [`spawn_center`]`(pos)`, then [`LLAMA_COUNT`]
    /// leashed llamas at radius [`LLAMA_RADIUS`].
    Place { pos: [i32; 3] },
    /// No candidate column survived the attempts.
    NoSpot,
    /// The 2x3x2 box is not empty ([`has_space_cells`]).
    NoSpace,
    /// The spot's biome carries the `BIOME_TAG` tag.
    BiomeBlocked,
}
impl Placement {
    /// Spawner outcome for [`Spawner::resolve_attempt`].
    #[cfg(test)]
    pub fn result(self) -> SpawnResult {
        match self {
            Self::Place { .. } => SpawnResult::Spawned,
            Self::NoSpot | Self::NoSpace | Self::BiomeBlocked => SpawnResult::Failed,
        }
    }
}

/// What the spawner calls on its level beyond [`CustomSpawnerLevel`]: the game's own trader
/// methods, which mods target. Each runs the function of this module of the same name.
/// Test-only: no Bedrock production implementor/caller exists (see header).
#[cfg(test)]
pub trait TraderLevel: CustomSpawnerLevel {
    /// `WanderingTraderSpawner.spawn` ([`spawn`]).
    fn spawn_trader(&mut self) -> bool;
    /// `tryToSpawnLlamaFor` ([`spawn_llama`]).
    fn spawn_trader_llama(&mut self, trader: u32, radius: i32);
    /// `findSpawnPositionNear` ([`find_spawn_near`]).
    fn find_trader_spawn_near(&mut self, reference: [i32; 3], radius: i32) -> Option<[i32; 3]>;
    /// `hasEnoughSpace` ([`has_space`]).
    fn trader_has_space(&self, pos: [i32; 3]) -> bool;
    /// `PoiManager.find` of a bell within `range` blocks ([`nearest_bell`]).
    fn nearest_bell(&self, from: [i32; 3], range: i32) -> Option<[i32; 3]>;
}

/// The spawner's clock and the `WanderingTraderData` saved with the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spawner {
    tick_delay: i32,
    spawn_delay: i32,
    chance: i32,
    loaded: bool,
    dirty: bool,
}
impl Default for Spawner {
    fn default() -> Self {
        Self {
            tick_delay: TICK_DELAY,
            spawn_delay: SPAWN_DELAY,
            chance: MIN_CHANCE,
            loaded: false,
            dirty: false,
        }
    }
}
impl Spawner {
    pub fn is_loaded(&self) -> bool {
        self.loaded
    }
    /// Reads the spawner data (`None` when there is no file).
    /// Accepts both shapes in use: the flat `data` compound the
    /// Bedrock caller builds (`direct_spawner_load` in
    /// src/villager.rs) and the whole saved file `to_save`
    /// writes, whose values nest under its `data` compound beside
    /// `DataVersion` (vanilla's `SavedData` file layout). Reading
    /// only the flat shape made a `to_save` → `load` round-trip
    /// silently reset the clock to the defaults, so a file-backed
    /// integrator would lose the countdown/escalation on every
    /// restart. A nested `data` compound wins per key when it
    /// carries a numeric value; a key it lacks (or holds
    /// non-numerically) falls back to the flat key beside it
    /// before the default — a partial nested compound used to
    /// discard the flat values wholesale and reset the missing
    /// field to its default. A non-compound `data` value is
    /// ignored the same way. Test-only (see header).
    #[cfg(test)]
    fn load(&mut self, data: Option<&Tag>) {
        let nested = match data.and_then(|d| d.get("data")) {
            Some(nested @ Tag::Compound(_)) => Some(nested),
            _ => None,
        };
        // Vanilla `CompoundTag.getInt` reads any numeric tag's
        // int value, not only `Tag::Int`; widen through i64 so a
        // `Long` outside i32 clamps below instead of wrapping.
        // `Float`/`Double` are numeric too: Java's `(int)` cast
        // truncates toward zero, saturates outside i32 and maps
        // NaN to 0 — exactly Rust's float-to-int `as` — so a
        // save carrying them must not fall back to the defaults
        // and silently reset the countdown/escalation.
        let numeric = |tag: Option<&Tag>| match tag {
            Some(Tag::Byte(v)) => Some(i64::from(*v)),
            Some(Tag::Short(v)) => Some(i64::from(*v)),
            Some(Tag::Int(v)) => Some(i64::from(*v)),
            Some(Tag::Long(v)) => Some(*v),
            Some(Tag::Float(v)) => Some(i64::from(f32::from_bits(*v) as i32)),
            Some(Tag::Double(v)) => Some(i64::from(f64::from_bits(*v) as i32)),
            _ => None,
        };
        let get = |k: &str, d: i32| {
            numeric(nested.and_then(|n| n.get(k)))
                .or_else(|| numeric(data.and_then(|flat| flat.get(k))))
                .unwrap_or_else(|| i64::from(d))
        };
        // Clamp to the vanilla ranges here, not only in the
        // Bedrock caller: a corrupt save must not overflow the
        // countdown/escalation arithmetic in `due`. The caller
        // (src/villager.rs `direct_spawner_load`) clamps to the
        // same ranges, so production behaviour is unchanged.
        self.spawn_delay = get("spawn_delay", SPAWN_DELAY).clamp(0, i64::from(SPAWN_DELAY)) as i32;
        self.chance =
            get("spawn_chance", MIN_CHANCE).clamp(i64::from(MIN_CHANCE), i64::from(MAX_CHANCE))
                as i32;
        // Restart the 1200-tick check interval, as the former
        // Bedrock fallback clock did (`TraderSpawnerState::load`
        // in src/villager.rs): without this, a reload (or a
        // `due` before the first load) inherits a partially
        // elapsed interval and the next check subtracts a full
        // TICK_DELAY from the freshly loaded spawn_delay early.
        self.tick_delay = TICK_DELAY;
        self.loaded = true;
        self.dirty = false;
    }
    /// The file to write, `None` unless loaded and changed.
    /// Test-only (see header).
    #[cfg(test)]
    fn to_save(&self) -> Option<Tag> {
        if !self.loaded || !self.dirty {
            return None;
        }
        Some(Tag::compound([
            (
                "data",
                Tag::compound([
                    ("spawn_delay", Tag::Int(self.spawn_delay)),
                    ("spawn_chance", Tag::Int(self.chance)),
                ]),
            ),
            ("DataVersion", Tag::Int(horizon_core::version::DATA_VERSION)),
        ]))
    }
    /// The file was written.
    pub fn saved(&mut self) {
        self.dirty = false;
    }
    /// One tick of the countdowns: the chance to roll against once the spawn delay runs out.
    // `#[inline]`: per-tick cross-crate caller (see
    // `mob_event_enabled`).
    #[inline]
    pub fn due(&mut self) -> Option<i32> {
        // Inert until loaded: an unloaded (default) clock
        // ticking anyway fired attempts whose escalated
        // chance `save_pair`/`to_save` refuse to persist
        // (not loaded), and the eventual `load_pair` then
        // overwrote the countdown the attempt had reset —
        // a spawn the saved state never accounted for.
        // The caller loads first (`is_loaded`); misuse is
        // now a no-op instead of an unpersistable attempt.
        if !self.loaded {
            return None;
        }
        self.tick_delay -= 1;
        if self.tick_delay > 0 {
            return None;
        }
        self.tick_delay = TICK_DELAY;
        self.spawn_delay -= TICK_DELAY;
        self.dirty = true;
        if self.spawn_delay > 0 {
            return None;
        }
        self.spawn_delay = SPAWN_DELAY;
        let chance = self.chance;
        self.chance = chance.saturating_add(25).clamp(MIN_CHANCE, MAX_CHANCE);
        Some(chance)
    }
    /// A trader appeared: the chance starts over. Marks dirty
    /// when it actually changes the chance, matching the live
    /// Bedrock fallback clock in src/villager.rs: `due`'s dirty
    /// flag alone does not cover a persist+`saved` between the
    /// due roll and this reset (or a forced spawn outside a due
    /// attempt), and without it `to_save` would keep returning
    /// `None` and the reset would be lost on restart.
    pub fn spawned(&mut self) {
        // Same inert-until-loaded rule as `due`: a reset
        // before load only dirtied state nothing can
        // persist and the load overwrites anyway.
        if self.loaded && self.chance != MIN_CHANCE {
            self.chance = MIN_CHANCE;
            self.dirty = true;
        }
    }
    /// Changed since the last save (loaded or not).
    #[cfg(test)]
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }
    /// Ticks until the next 1200-tick check.
    #[cfg(test)]
    pub fn tick_delay(&self) -> i32 {
        self.tick_delay
    }
    /// Spawn delay remaining, decremented 1200 per check.
    #[cfg(test)]
    pub fn spawn_delay(&self) -> i32 {
        self.spawn_delay
    }
    /// Chance the next due attempt rolls against.
    #[cfg(test)]
    pub fn chance(&self) -> i32 {
        self.chance
    }
    /// Bedrock pair load: persisted `(spawn_delay,
    /// spawn_chance)` (`None` = fresh world), sanitized by
    /// the same clamps `load` applies. Written straight to
    /// the fields: building `load`'s flat compound (a BTree
    /// map with `JavaString` keys) only for `load` to look
    /// the pair back out and drop the tree was pure
    /// allocation, the mirror of `save_pair`'s direct read.
    /// State reset is `load`'s exactly: check interval
    /// restarted, loaded, clean.
    pub fn load_pair(&mut self, saved: Option<(i32, i32)>) {
        let (delay, chance) = saved.unwrap_or((SPAWN_DELAY, MIN_CHANCE));
        self.spawn_delay = delay.clamp(0, SPAWN_DELAY);
        self.chance = chance.clamp(MIN_CHANCE, MAX_CHANCE);
        self.tick_delay = TICK_DELAY;
        self.loaded = true;
        self.dirty = false;
    }
    /// Bedrock pair to persist, if loaded and changed.
    /// Read straight from the fields: `to_save` is `Some`
    /// exactly when loaded and dirty and stores these two
    /// values as `Int`s, so building its nested compounds
    /// (BTree maps, `JavaString` keys) only to look the
    /// pair back out and drop the tree was pure allocation
    /// — on a path the server polls every tick, and keeps
    /// polling while dirty through a failed write's
    /// backoff. The verdict is unchanged in every state.
    // `#[inline]`: polled every tick from another crate
    // (see `mob_event_enabled`).
    #[inline]
    pub fn save_pair(&self) -> Option<(i32, i32)> {
        (self.loaded && self.dirty).then_some((self.spawn_delay, self.chance))
    }
    /// Ticks from now until the next due attempt roll,
    /// assuming one [`Spawner::due`] call per tick.
    #[cfg(test)]
    pub fn ticks_until_attempt(&self) -> i32 {
        let checks = if self.spawn_delay > 0 {
            (self.spawn_delay + TICK_DELAY - 1) / TICK_DELAY
        } else {
            1
        };
        self.tick_delay.max(1) + (checks - 1) * TICK_DELAY
    }
    /// `ticks` ticks at once; chances of every attempt that
    /// came due, in order. Exactly repeated [`Spawner::due`]
    /// — tests/offline simulation, not lag catch-up.
    #[cfg(test)]
    pub fn advance(&mut self, ticks: u32) -> Vec<i32> {
        (0..ticks).filter_map(|_| self.due()).collect()
    }
    /// One tick plus the caller's roll in `0..100` (Horizon
    /// `attempt_due`: `next_int_bound(100) <= chance`, so
    /// chance 25 succeeds on 26 of 100 rolls — vanilla's
    /// inclusive quirk, kept). Out-of-range rolls refuse:
    /// clamping a corrupt negative roll to 0 guaranteed the
    /// attempt, while the high side already refused (clamped
    /// to 99, past the 75 chance cap) — a failed roll must
    /// fail closed on both sides, like `attempt_due`'s
    /// error fallback. The range test also drops the clamp.
    // `#[inline]`: per-tick cross-crate caller (see
    // `mob_event_enabled`); [`Spawner::due`] is inlined
    // with it, so the whole tick is one body in the caller.
    #[inline]
    pub fn tick_attempt(&mut self, roll_0_to_99: i32) -> SpawnAttempt {
        match self.due() {
            None => SpawnAttempt::NotDue,
            Some(chance)
                if (0..100).contains(&roll_0_to_99) && roll_0_to_99 <= chance =>
            {
                SpawnAttempt::Attempt { chance }
            }
            Some(chance) => SpawnAttempt::RollFailed { chance },
        }
    }
    /// Report a placement outcome after `Attempt`; true when
    /// the chance was reset (`Spawned`/`NoPlayers`).
    pub fn resolve_attempt(&mut self, result: SpawnResult) -> bool {
        match result {
            SpawnResult::Spawned | SpawnResult::NoPlayers => {
                self.spawned();
                true
            }
            SpawnResult::Failed => false,
        }
    }
    /// [`Spawner::tick_attempt`] collapsed to a bool.
    #[cfg(test)]
    pub fn attempt_due_roll(&mut self, roll_0_to_99: i32) -> bool {
        matches!(self.tick_attempt(roll_0_to_99), SpawnAttempt::Attempt { .. })
    }
    /// The level-wide half of `WanderingTraderSpawner.tick`: the clock and the roll against the
    /// chance. True when a spawn attempt is due; the attempt is [`spawn`] on a level that holds
    /// players, and [`Spawner::spawned`] follows when it succeeded.
    /// Test-only: the Bedrock caller rolls against `due` itself
    /// (`direct_spawner_tick_attempt` in `src/villager.rs`), as
    /// this form needs a Horizon `RandomSource` (see header).
    #[cfg(test)]
    pub fn attempt_due(&mut self, random: &mut impl RandomSource) -> bool {
        let Some(chance) = self.due() else {
            return false;
        };
        random.next_int_bound(100).unwrap_or(100) <= chance
    }
    /// `WanderingTraderSpawner.tick` once its data is loaded: the clock,
    /// the chance, then the spawn. Test-only (see header).
    #[cfg(test)]
    pub fn tick(&mut self, l: &mut impl TraderLevel) {
        if self.attempt_due(&mut l.parts().world.random) && l.spawn_trader() {
            self.spawned();
        }
    }
}

/// `spawn` order as a pure decision: empty living-player
/// list first (before any roll), uniform pick among them,
/// the 1-in-10 gate, then bell-or-player reference.
/// `nearest_bell` runs only once the gate passes, with the
/// picked player's position. The pick roll must land inside
/// the player list and the gate passes on exactly 0: a
/// corrupt roll on either refuses (`GateFailed`, the
/// `Failed` outcome) instead of clamping — a clamped pick
/// silently biased every corrupt roll to the first or last
/// player, and a clamped negative gate roll to the one
/// passing value.
/// The caller lists only living, spawned, overworld players
/// (Horizon filters `alive`; dimension is the Bedrock hook's).
pub fn spawn_decision(
    alive_players: &[[i32; 3]],
    pick_roll: i32,
    gate_roll: i32,
    nearest_bell: impl FnOnce([i32; 3]) -> Option<[i32; 3]>,
) -> SpawnDecision {
    if alive_players.is_empty() {
        return SpawnDecision::NoPlayers;
    }
    let Some(&player) = usize::try_from(pick_roll)
        .ok()
        .and_then(|pick| alive_players.get(pick))
    else {
        return SpawnDecision::GateFailed;
    };
    if gate_roll != 0 {
        return SpawnDecision::GateFailed;
    }
    SpawnDecision::Place {
        player,
        reference: nearest_bell(player).unwrap_or(player),
    }
}

/// One `find_spawn_near` candidate column: `reference + roll
/// - radius` per axis, rolls in `0..radius * 2` (offset range
/// `-radius..radius`, never `+radius`). The caller tries up
/// to [`ATTEMPTS`] fresh roll pairs, skipping unloaded /
/// unstandable columns; the first survivor's
/// `[x, motion_top, z]` is the spot. Corrupt radius/rolls
/// clamp; a non-positive radius yields the reference column.
// `#[inline]`: the cross-crate caller tries up to
// `ATTEMPTS` candidates per placement (trader, then each
// llama), and this body is too large for the compiler's
// automatic cross-crate inlining of small functions.
#[inline]
pub fn spawn_candidate(reference: [i32; 3], radius: i32, roll_x: i32, roll_z: i32) -> (i32, i32) {
    if radius <= 0 {
        return (reference[0], reference[2]);
    }
    let bound = radius.saturating_mul(2);
    // Offset first, in i32: the clamped roll puts the offset
    // in `-radius..radius`, so the subtraction cannot
    // overflow (even at a max radius, where the saturating
    // bound caps the offset at -1), and `saturating_add` is
    // exactly the former i64 widen-add-clamp verdict at the
    // i32 edges. The saturating add-then-subtract this
    // replaces lost the offset there (a reference at
    // i32::MAX with a near-max roll collapsed to 0 instead
    // of i32::MAX - 1 for a max radius); offset-first does
    // not, and pays no i64 widening or clamp per axis.
    let axis = |at: i32, roll: i32| at.saturating_add(roll.clamp(0, bound - 1) - radius);
    (axis(reference[0], roll_x), axis(reference[2], roll_z))
}

/// The 2x3x2 `has_space` box offsets from the spot, in
/// Horizon iteration order: `BlockPos.betweenClosed(pos,
/// pos.offset(1, 2, 1))` advances x fastest, then y, then
/// z slowest (the former dx-outer/dz-inner nesting walked
/// the box in exactly the reverse order, so the
/// short-circuit in [`has_space_cells`] queried — and
/// refused on — cells in an order vanilla never visits).
/// A const table, not a per-call rebuild of the same
/// 12 offsets on every placement try.
const SPACE_OFFSETS: [[i32; 3]; 12] = [
    [0, 0, 0],
    [1, 0, 0],
    [0, 1, 0],
    [1, 1, 0],
    [0, 2, 0],
    [1, 2, 0],
    [0, 0, 1],
    [1, 0, 1],
    [0, 1, 1],
    [1, 1, 1],
    [0, 2, 1],
    [1, 2, 1],
];

/// `has_space` over the caller's collision facts:
/// `empty_collision` answers per block position (empty
/// collision shape in the empty context — a slab, fence,
/// carpet or bed refuses as a full block does).
/// Short-circuits on the first non-empty block. A spot
/// whose box would run past the i32 edge refuses without
/// querying: the former per-cell `saturating_add` folded
/// the out-of-range layer back onto the edge cell, so a
/// corrupt spot clamped to `i32::MAX` (as
/// [`spawn_candidate`] clamps) passed whenever that one
/// cell was empty — the box was never actually checked.
/// The three up-front checks also let the 12 cells use
/// plain adds instead of 36 saturating ones.
pub fn has_space_cells(pos: [i32; 3], mut empty_collision: impl FnMut([i32; 3]) -> bool) -> bool {
    if pos[0].checked_add(1).is_none()
        || pos[1].checked_add(2).is_none()
        || pos[2].checked_add(1).is_none()
    {
        return false;
    }
    SPACE_OFFSETS.into_iter().all(|[dx, dy, dz]| {
        empty_collision([pos[0] + dx, pos[1] + dy, pos[2] + dz])
    })
}

/// Spot/space/biome verdicts in `spawn` order. Facts for a
/// missing spot are ignored, as Horizon never asks them.
pub fn placement(spot: Option<[i32; 3]>, has_space: bool, biome_blocked: bool) -> Placement {
    let Some(pos) = spot else {
        return Placement::NoSpot;
    };
    if !has_space {
        return Placement::NoSpace;
    }
    if biome_blocked {
        return Placement::BiomeBlocked;
    }
    Placement::Place { pos }
}

/// Entity position for a placed trader/llama: block centre
/// on x/z, feet exactly on the spot's y (Horizon `at`).
pub fn spawn_center(pos: [i32; 3]) -> [f64; 3] {
    [
        f64::from(pos[0]) + 0.5,
        f64::from(pos[1]),
        f64::from(pos[2]) + 0.5,
    ]
}

/// `WanderingTraderSpawner.spawn`. Test-only (see header).
#[cfg(test)]
pub fn spawn(l: &mut impl TraderLevel) -> bool {
    // ServerLevel.getRandomPlayer: one of the living players, drawn
    // from the level random.
    let alive: Vec<Vec3> = l
        .players()
        .into_iter()
        .filter(|p| p.alive)
        .map(|p| p.position)
        .collect();
    if alive.is_empty() {
        return true;
    }
    let random = &mut l.parts().world.random;
    let pick = random.next_int_bound(alive.len() as i32).unwrap_or(0);
    let p = alive[pick as usize];
    if random.next_int_bound(10).unwrap_or(1) != 0 {
        return false;
    }
    let player_pos = [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32];
    let reference = l.nearest_bell(player_pos, 48).unwrap_or(player_pos);
    let Some(pos) = l.find_trader_spawn_near(reference, 48) else {
        return false;
    };
    if !l.trader_has_space(pos) {
        return false;
    }
    if l.chunk_biome_has(BIOME_TAG, pos) {
        return false;
    }
    let at = spawn_center(pos);
    // `EntityType.spawn(level, pos, EVENT)` leaves the trader without
    // `PersistenceRequired`: it counts toward the creature cap, stays through
    // `removeWhenFarAway` (false) and leaves through its despawn delay.
    let Some(id) = l.spawn_mob(
        "minecraft:wandering_trader",
        at,
        false,
        spawn_rules::Reason::Event,
    ) else {
        return false;
    };
    for _ in 0..2 {
        l.spawn_trader_llama(id, 4);
    }
    if let Some(m) = l.parts().mobs.iter_mut().find(|m| m.id == id) {
        trader::start_visit(m, reference);
    }
    true
}

/// `tryToSpawnLlamaFor`: a trader llama near the trader, on its lead.
/// Test-only (see header).
#[cfg(test)]
pub fn spawn_llama(l: &mut impl TraderLevel, trader: u32, radius: i32) {
    let Some(at) = l.parts().mobs.iter().find(|m| m.id == trader).map(|m| {
        [
            m.position.x.floor() as i32,
            m.position.y.floor() as i32,
            m.position.z.floor() as i32,
        ]
    }) else {
        return;
    };
    let Some(pos) = l.find_trader_spawn_near(at, radius) else {
        return;
    };
    let spot = spawn_center(pos);
    if let Some(id) = l.spawn_mob(
        "minecraft:trader_llama",
        spot,
        false,
        spawn_rules::Reason::Event,
    ) && let Some(m) = l.parts().mobs.iter_mut().find(|m| m.id == id)
    {
        // EntitySpawnReason.EVENT: grown up.
        m.extra.age = 0;
        m.extra.leash = Some(Holder::Mob(trader));
    }
}

/// `findSpawnPositionNear`: ten tries at a column near the reference
/// where the trader could stand. Test-only (see header).
#[cfg(test)]
pub fn find_spawn_near(
    l: &mut impl CustomSpawnerLevel,
    reference: [i32; 3],
    radius: i32,
) -> Option<[i32; 3]> {
    if radius <= 0 {
        return None;
    }
    for _ in 0..ATTEMPTS {
        let world = l.parts().world;
        let bound = radius.saturating_mul(2);
        // Same candidate column the live Bedrock caller rolls
        // (single owner; the local saturating copy is deleted).
        let roll_x = world.random.next_int_bound(bound).unwrap_or(0);
        let roll_z = world.random.next_int_bound(bound).unwrap_or(0);
        let (x, z) = spawn_candidate(reference, radius, roll_x, roll_z);
        if !world.loaded(x, z) {
            continue;
        }
        let y = l.motion_top(x, z);
        if l.is_spawn_position_ok(
            "minecraft:wandering_trader",
            Species::WanderingTrader,
            [x, y, z],
        ) {
            return Some([x, y, z]);
        }
    }
    None
}

/// `WanderingTraderSpawner.hasEnoughSpace`: every block of the 2 by 3 by 2 box from `pos` has an
/// empty collision shape (`BlockState.getCollisionShape(level, pos)`, the empty context), so a
/// slab, fence, carpet or bed in it refuses the spot as a full block does.
/// Test-only: Bedrock placement uses its own collision table (see header).
#[cfg(test)]
pub fn has_space(world: &World, collision: &BlockCollisionRegistry<'_>, pos: [i32; 3]) -> bool {
    let mut scene = SceneCollisions {
        world,
        binding: collision,
        subject: None,
        exclusions: &horizon_world::collision_exclusions::NONE,
    };
    // The live core's box/order (single owner; the local
    // nested-loop copy is deleted).
    has_space_cells(pos, |cell| {
        let p = BlockPos::new(cell[0], cell[1], cell[2]);
        collision
            .collision_shape_with_context(
                &mut scene,
                world.block(p.x, p.y, p.z),
                p,
                &CollisionContext::empty(false),
            )
            .is_ok_and(|shape| shape.is_empty())
    })
}

/// `PoiManager.find(MEETING, any, from, range, ANY)`, as `WanderingTraderSpawner.spawn` asks it:
/// the first bell [`find_first_poi`] meets within the sphere of `range` blocks, not the closest.
/// Test-only: no Bedrock `&World`/`&BlockFacts` caller exists (see header).
#[cfg(test)]
pub fn nearest_bell(
    world: &World,
    facts: &BlockFacts,
    from: [i32; 3],
    range: i32,
) -> Option<[i32; 3]> {
    find_first_poi(from, range, |qx, qz| {
        world.chunks.get(&(qx, qz)).map_or_else(Vec::new, |chunk| {
            chunk
                .blocks_where(|state| &*facts.get(state).name == "minecraft:bell")
                .into_iter()
                .map(|p| [p.x, p.y, p.z])
                .collect()
        })
    })
}

/// `PoiManager.find` over `getInRange`: the chunks of `getInSquare`
/// (`ChunkPos.rangeClosed`, from the north-west, z fastest: vanilla's
/// stream ranges over x in the outer stream and flat-maps each x to
/// the z range, so a whole west column is searched before the next
/// column east — the former z-outer/x-inner loop picked a bell in an
/// earlier z row of a later x column first), each chunk's sections
/// from the bottom up (`getInChunk`), each section's records in its
/// `HashSet`'s order ([`hash_set_order`]); the first with
/// `distSqr(center) <= radius²`. `chunk_pois` may list a chunk's
/// POIs in any order: the section order is enforced here, not
/// left to every closure — vanilla's `getInChunk` walks sections
/// bottom-up and stops at the first section holding an in-sphere
/// record, so only the lowest such section can win; it is
/// selected in one pass over the listing (no sort of the whole
/// chunk), and when its `HashSet` order must decide, its records
/// are taken in their listed insertion order. An interleaved
/// listing therefore cannot let a higher section's POI win over
/// a lower section's. Chunk
/// membership is enforced here too: a vanilla `PoiRecord` lives in
/// exactly one `PoiChunk`, so a record listed under a chunk it
/// does not belong to (a closure listing every record for every
/// chunk, or a stale duplicate) is ignored there and only counts
/// when its own chunk is reached — otherwise an east bell listed
/// under the westmost chunk column won before a west bell's chunk
/// was ever searched, inverting `PoiManager.find` order. Live
/// via the bell closure (see header).
pub fn find_first_poi(
    center: [i32; 3],
    radius: i32,
    mut chunk_pois: impl FnMut(i32, i32) -> Vec<[i32; 3]>,
) -> Option<[i32; 3]> {
    // A negative radius matches nothing (the Bedrock caller
    // guards this too); without the guard `radius²` would
    // wrongly admit POIs within `|radius|`.
    if radius < 0 {
        return None;
    }
    // Sphere test without squaring past i64: a POI near the
    // opposite i32 extreme from `center` (a closure returning
    // records outside its chunk) squares past i64::MAX, which
    // panicked in debug builds and wrapped to a small/negative
    // distance in release — a far POI could then wrongly win
    // the search. Vanilla's `distSqr` is double-based and
    // never wraps; the i128 `dist_sqr` that fixed this paid
    // i128 `pow` per axis, twice per record. Here the y gap
    // past `radius` refuses before squaring (the other axes
    // only add distance), the x/z gaps are bounded by chunk
    // membership (see `in_sphere` below), and the running
    // total is checked against what is left of `r2` instead
    // of summed past it — no i128 arithmetic on the
    // per-record path.
    let radius64 = i64::from(radius);
    let r2 = radius64 * radius64;
    // `dz2` is the scanned chunk's nearest z gap squared
    // (computed once per chunk below): every record the
    // callers pass here belongs to that chunk, so its z
    // term is at least `dz2`. Charging that lower bound up
    // front lets the x/y terms refuse against `r2 - dz2` —
    // a record whose x (or x+y) already spends what the z
    // gap must still spend is refused without computing
    // the remaining axis gap or its square, where the
    // plain running total only refused it on the z term.
    // The exact z term is still checked last against the
    // full remainder (`left + dz2` restores the charged
    // bound), so `dz2` is never double-counted and the
    // verdict is exactly `distSqr <= r2`.
    // Centre widened once, axes unrolled: the former
    // `for i in 0..2` loop re-widened `center[i]` and
    // indexed both arrays per record, on top of the
    // per-chunk closure rescan this test gates.
    let (cx64, cy64, cz64) = (
        i64::from(center[0]),
        i64::from(center[1]),
        i64::from(center[2]),
    );
    // Lowest/highest section an in-sphere record can sit
    // in: its y is within `center[1] ± radius`, and flooring
    // to a section is monotone, so no section outside
    // `min_section..=max_section` can hold a record the
    // sphere test accepts. The chunk scan below refuses
    // such records on the section alone — before chunk
    // membership and the sphere test, whose gaps and
    // squares a deep or high bell in the column would
    // otherwise pay for a verdict its section already
    // decides — and stops early once `min_section` is
    // contested: nothing later in the listing can then
    // change the verdict. The range test is one unsigned
    // compare against the span. i64: `cy64 ± radius64`
    // leaves i32 at the extremes, and the arithmetic shift
    // floors like the records' own `p[1] >> 4`.
    let min_section = (cy64 - radius64) >> 4;
    let section_span = (((cy64 + radius64) >> 4) - min_section) as u64;
    // Only the y gap needs the past-`radius` refusal before
    // squaring: both call sites pass only this chunk's own
    // records (the scan's membership test, the contested
    // path's filter), and a queried chunk's nearest x/z gap
    // is at most `radius` (the corner skip below), so an
    // own record's x/z gap is at most `radius + 15` — its
    // square fits i64 even at `radius = i32::MAX`, and a
    // gap past `radius` squares past `r2`, hence past the
    // budget it is checked against, so the budget compare
    // alone refuses it exactly as an explicit gap compare
    // did. Two compares/branches per record are gone; the
    // y gap is unbounded (a record at the opposite i32
    // extreme), so its refusal stays.
    let in_sphere = |p: [i32; 3], dz2: i64| {
        let mut left = r2 - dz2;
        let gap = (i64::from(p[0]) - cx64).abs();
        let term = gap * gap;
        if term > left {
            return false;
        }
        left -= term;
        let gap = (i64::from(p[1]) - cy64).abs();
        if gap > radius64 {
            return false;
        }
        let term = gap * gap;
        if term > left {
            return false;
        }
        left -= term;
        let gap = (i64::from(p[2]) - cz64).abs();
        gap * gap <= left + dz2
    };
    // Vanilla's square reaches `radius / 16 + 1` chunks out,
    // but its outer ring can never hold an in-sphere record
    // when `radius` is a multiple of 16 (production: 48):
    // the nearest block of a chunk that far out is already
    // `radius + 1` blocks from any centre in this chunk, so
    // every record there fails the sphere test (and the
    // chunk-membership check below keeps a record listed
    // there from counting for an inner chunk). Querying
    // those chunks — 32 of the 81 at radius 48 — only made
    // the caller's closure rescan its registry for nothing.
    // The exact bound per axis is the chunk range holding
    // `center - radius ..= center + radius`: a chunk outside
    // it has its nearest block past `radius` on that axis
    // alone. The former `ceil(radius / 16)` square around
    // the centre chunk still walked such a column/row when
    // the centre sat near a chunk edge (radius 47 from
    // x = 15: the whole west column, refused row by row, and
    // the north row re-refused in every column); the exact
    // range never iterates them, so the per-column/row
    // `gap > radius` refusals below are gone too — every
    // gap here is at most `radius`, hence its square fits
    // i64. i64: `center ± radius` overflows i32 at the
    // extremes, and the chunk quotient still fits i32.
    // Order and result over the remaining chunks unchanged.
    let chunk_lo = |at: i32| ((i64::from(at) - radius64).div_euclid(16)) as i32;
    let chunk_hi = |at: i32| ((i64::from(at) + radius64).div_euclid(16)) as i32;
    // The square's corner chunks are impossible too: their
    // nearest block is already outside the sphere on x/z
    // alone (at radius 48, 6 of the 49 chunks), yet the
    // caller's closure rescans its whole POI registry per
    // queried chunk (`records_in_chunk` filters every
    // record). Skip a chunk whose nearest block's x/z gap
    // alone beats the radius; y can only add distance, so
    // no in-sphere record is ever skipped and the search
    // order/result are unchanged. i64: a chunk beside the
    // i32 extreme has no i32 block range to measure.
    let axis_gap = |at: i32, chunk: i32| {
        let lo = i64::from(chunk) * 16;
        let at = i64::from(at);
        if at < lo {
            lo - at
        } else if at > lo + 15 {
            at - lo - 15
        } else {
            0
        }
    };
    let (qx_lo, qx_hi) = (chunk_lo(center[0]), chunk_hi(center[0]));
    let (qz_lo, qz_hi) = (chunk_lo(center[2]), chunk_hi(center[2]));
    // A row's `dz2` depends only on `qz`, yet the column
    // loop below re-derived it (an i64 multiply, two
    // compares and a square) once per column — 49 times
    // for the 7 distinct rows at radius 48. Cache the
    // rows on the stack when they fit (radius 48 needs 7;
    // 16 rows cover radius ~120); a wider search keeps
    // the per-cell derivation instead of allocating.
    // Queried chunks, order and `dz2` values are exactly
    // the re-derived ones either way.
    let mut dz2_rows = [0i64; 16];
    let cached_rows = usize::try_from(i64::from(qz_hi) - i64::from(qz_lo) + 1)
        .ok()
        .filter(|&rows| rows <= dz2_rows.len());
    if let Some(rows) = cached_rows {
        for (slot, qz) in dz2_rows[..rows].iter_mut().zip(qz_lo..=qz_hi) {
            let dz = axis_gap(center[2], qz);
            *slot = dz * dz;
        }
    }
    for qx in qx_lo..=qx_hi {
        let dx = axis_gap(center[0], qx);
        // `x_left` is what the z gap may still spend,
        // computed once per column.
        let x_left = r2 - dx * dx;
        for (row, qz) in (qz_lo..=qz_hi).enumerate() {
            // `dz2` is reused as every own record's z lower
            // bound in `in_sphere`, not re-squared per record.
            let dz2 = match cached_rows {
                Some(_) => dz2_rows[row],
                None => {
                    let dz = axis_gap(center[2], qz);
                    dz * dz
                }
            };
            if dz2 > x_left {
                continue;
            }
            let pois = chunk_pois(qx, qz);
            // Bottom section first, whatever order the closure
            // listed, without sorting the whole chunk: only the
            // lowest section holding an in-sphere record can
            // win (see above), so one pass tracks that section,
            // its first in-sphere record, and whether a second
            // distinct one makes the `HashSet` order decide.
            // The former form paid a `retain` pass plus a
            // stable sort (O(n log n), with its scratch buffer)
            // for every queried chunk — 43 at radius 48, most
            // holding zero or one bell — to order sections
            // vanilla never reaches past the first winner.
            // Only this chunk's own records count here (see
            // above); a record counts in its own chunk's turn.
            // Records above the winning section, further
            // records of an already-contested section, and
            // records outside the in-sphere section range
            // cannot change the verdict, so they skip the
            // sphere test (the scan still looks for a lower
            // section) — and the chunk-membership test too,
            // which is therefore asked only of records that
            // could still win or contest: membership decides
            // nothing for a record
            // already refused on section alone, and the
            // contested path below re-checks it when building
            // the winning section's set. The production
            // listing is section-sorted, so once a winner is
            // found every later record of a higher section
            // takes this cheaper refusal.
            let mut best: Option<(i32, [i32; 3], bool)> = None;
            for &p in &pois {
                let section = p[1] >> 4;
                if matches!(best, Some((s, _, contested))
                    if section > s || (section == s && contested))
                {
                    continue;
                }
                if (i64::from(section) - min_section) as u64 > section_span {
                    continue;
                }
                if (p[0] >> 4, p[2] >> 4) != (qx, qz) {
                    continue;
                }
                if !in_sphere(p, dz2) {
                    continue;
                }
                match best {
                    None => best = Some((section, p, false)),
                    Some((s, _, _)) if section < s => {
                        best = Some((section, p, false));
                    }
                    Some((s, winner, _)) if section == s && winner != p => {
                        if let Some((_, _, contested)) = &mut best {
                            *contested = true;
                        }
                    }
                    Some(_) => {}
                }
                // A contested lowest-possible section is
                // final: no later record can sit in a lower
                // in-sphere section (`min_section`), a higher
                // section cannot win, and this section's
                // verdict is already the `HashSet` order's —
                // which the contested path below still builds
                // from the whole listing, records past this
                // break included, so their bucket effect is
                // kept. The scan has no other side effect to
                // lose. An uncontested section must keep
                // scanning: a second distinct record of it
                // would still contest it.
                if matches!(best, Some((s, _, true))
                    if i64::from(s) == min_section)
                {
                    break;
                }
            }
            let Some((section, winner, contested)) = best else {
                continue;
            };
            // One distinct in-sphere record (the usual bell
            // section: zero or one) wins whatever the Java
            // `HashSet` order, so do not build that order — a
            // set allocation plus hashing every record of the
            // section — at all; duplicates of it collapse to
            // the same position in the set.
            if !contested {
                return Some(winner);
            }
            // Only two distinct in-sphere records make the
            // iteration order decide, and then the full
            // section still goes through the `HashSet`
            // (out-of-sphere records affect its buckets), in
            // listed insertion order — exactly the order the
            // former stable sort preserved within a section.
            // The filtered records feed the set directly and
            // the winner is found by iterating it: the former
            // form collected the section into a `Vec`, drained
            // the set through `into_entries` (further `Vec`
            // allocations inside the drain) and collected the
            // mapped order into another `Vec`, all to read
            // its first in-sphere entry. `JavaHashSet::iter`
            // walks the same Java iteration order
            // `into_entries` drains, so the winner is
            // unchanged; only those allocations are gone.
            if let Some(p) = hash_set_first(
                pois.into_iter().filter(|p| {
                    (p[0] >> 4, p[2] >> 4) == (qx, qz) && p[1] >> 4 == section
                }),
                |p| in_sphere(p, dz2),
            ) {
                return Some(p);
            }
        }
    }
    None
}

/// A `java.util.HashSet` of one section's `PoiRecord`s (`PoiSection`'s
/// `byType` sets, hashed by `BlockPos.hashCode`), records added in the
/// order given (vanilla's insertion order, which this can't know).
/// Thin adapter over the sole owner,
/// `horizon_core::java_hash_map::JavaHashSet` — tree bins and duplicate
/// records behave as vanilla's set does; the former local bucket sort
/// (no tree bins) is deleted.
fn hash_set(
    records: impl IntoIterator<Item = [i32; 3]>,
) -> horizon_core::java_hash_map::JavaHashSet<BlockPos> {
    let mut set = horizon_core::java_hash_map::JavaHashSet::default();
    for p in records {
        set.add(BlockPos::new(p[0], p[1], p[2]));
    }
    set
}

/// The first record `accept` takes, in the set's Java iteration
/// order, without collecting that order: [`hash_set`]'s `iter`
/// walks the same order `into_entries` drains.
fn hash_set_first(
    records: impl IntoIterator<Item = [i32; 3]>,
    mut accept: impl FnMut([i32; 3]) -> bool,
) -> Option<[i32; 3]> {
    hash_set(records)
        .iter()
        .map(|p| [p.x, p.y, p.z])
        .find(|&p| accept(p))
}

/// The set's full Java iteration order, for tests pinning it
/// against known `java.util.HashSet` orders; production reads
/// only the first accepted entry ([`hash_set_first`]).
#[cfg(test)]
fn hash_set_order(records: &[[i32; 3]]) -> Vec<[i32; 3]> {
    hash_set(records.iter().copied())
        .iter()
        .map(|p| [p.x, p.y, p.z])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticks_until_due(s: &mut Spawner, n: u32) -> Vec<(u32, i32)> {
        (1..=n).filter_map(|t| s.due().map(|c| (t, c))).collect()
    }

    /// A table of three states: air (no shape), stone (a full block) and a bottom slab.
    fn collision_fixture() -> BlockCollisionRegistry<'static> {
        use horizon_core::geometry::{Aabb, Axis, VoxelShape};
        use horizon_world::{collision::CachedCollisionRegistry, registry::BlockRegistry};
        fn shape_tag(shape: &VoxelShape) -> Tag {
            let sizes = shape.sizes();
            let mut bits = Vec::new();
            for z in 0..sizes[2] {
                for y in 0..sizes[1] {
                    for x in 0..sizes[0] {
                        bits.push(u8::from(shape.is_full(x as i32, y as i32, z as i32)));
                    }
                }
            }
            let (min, max) = shape.discrete_bounds();
            let axes = shape.cube_coordinate_axes();
            let mut fields = vec![
                ("occupied", Tag::ByteArray(bits)),
                ("cube", Tag::Byte(i8::from(shape.is_cube()))),
                (
                    "cube_axes",
                    Tag::Byte((0..3).fold(0, |m, i| m | (i8::from(axes[i]) << i))),
                ),
                ("discrete_min", Tag::IntArray(min.to_vec())),
                ("discrete_max", Tag::IntArray(max.to_vec())),
            ];
            for (axis, name) in [(Axis::X, "x"), (Axis::Y, "y"), (Axis::Z, "z")] {
                let coords = shape.coordinates(axis).iter();
                fields.push((
                    name,
                    Tag::LongArray(coords.map(|v| v.to_bits() as i64).collect()),
                ));
            }
            Tag::compound(fields)
        }
        let names = ["minecraft:air", "minecraft:stone", "minecraft:oak_slab"];
        let states = || Tag::List(names.iter().map(|n| Tag::String((*n).into())).collect());
        // The collision table borrows the registry for the test's life.
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
                ("states", states()),
                (
                    "defaults",
                    Tag::Compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(i, n)| ((*n).into(), Tag::Int(i as i32)))
                            .collect(),
                    ),
                ),
            ]))
            .unwrap(),
        ));
        let slab = VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1.0, 0.5, 1.0))).unwrap();
        let table = Tag::compound([
            ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
            ("states", states()),
            (
                "shapes",
                Tag::List(
                    [VoxelShape::empty(), VoxelShape::block(), slab]
                        .iter()
                        .map(shape_tag)
                        .collect(),
                ),
            ),
            ("cached_shapes", Tag::IntArray(vec![0, 1, 2])),
        ]);
        let cached = CachedCollisionRegistry::from_nbt(&table, registry).unwrap();
        BlockCollisionRegistry::new(std::sync::Arc::new(cached)).unwrap()
    }

    #[test]
    fn a_slab_in_the_box_refuses_the_spot_as_a_full_block_does() {
        use horizon_client::chunk::Chunk;
        use horizon_world::registry::BlockStateId;
        let collision = collision_fixture();
        let with = |cell: Option<([i32; 3], u32)>| {
            let mut world = World::new(BlockStateId(0), 0);
            world
                .chunks
                .insert((0, 0), std::sync::Arc::new(Chunk::empty(0, 0)));
            if let Some((p, state)) = cell {
                world.set(p[0], p[1], p[2], BlockStateId(state)).unwrap();
            }
            has_space(&world, &collision, [4, 64, 4])
        };
        assert!(with(None));
        // The top layer of the box, two blocks up, and the far corner of it.
        assert!(!with(Some(([5, 66, 5], 2))), "slab");
        assert!(!with(Some(([4, 64, 4], 1))), "stone");
        // Outside the box.
        assert!(with(Some(([6, 64, 4], 1))));
    }

    #[test]
    fn the_chance_grows_by_25_each_delay_up_to_75_and_a_spawn_resets_it() {
        let mut s = Spawner::default();
        s.load(Some(&Tag::compound([
            ("spawn_delay", Tag::Int(1200)),
            ("spawn_chance", Tag::Int(75)),
        ])));
        assert_eq!(ticks_until_due(&mut s, 1200), vec![(1200, 75)]);
        assert_eq!(s.chance, 75);
        s.spawned();
        assert_eq!(s.chance, 25);
        // 24000 ticks to the next roll, 25 then 50.
        assert_eq!(ticks_until_due(&mut s, 24000), vec![(24000, 25)]);
        assert_eq!(s.chance, 50);
    }

    #[test]
    fn only_a_loaded_and_changed_spawner_saves() {
        let mut s = Spawner::default();
        assert!(s.to_save().is_none());
        s.load(None);
        assert!(s.to_save().is_none());
        ticks_until_due(&mut s, 1200);
        let saved = s.to_save().expect("changed");
        let data = saved.get("data").expect("data");
        assert_eq!(data.get("spawn_delay"), Some(&Tag::Int(22800)));
        assert_eq!(data.get("spawn_chance"), Some(&Tag::Int(25)));
        s.saved();
        assert!(s.to_save().is_none());
    }

    #[test]
    fn a_spawn_reset_after_a_save_still_persists() {
        let mut s = Spawner::default();
        s.load(Some(&Tag::compound([
            ("spawn_delay", Tag::Int(1200)),
            ("spawn_chance", Tag::Int(50)),
        ])));
        // The due roll returns 50, escalates to 75, and is
        // persisted first.
        assert_eq!(ticks_until_due(&mut s, 1200), vec![(1200, 50)]);
        s.saved();
        assert!(s.to_save().is_none());
        // The reset that follows must dirty the spawner again,
        // or a restart would resurrect the escalated chance.
        s.spawned();
        let saved = s.to_save().expect("reset is dirty");
        let data = saved.get("data").expect("data");
        assert_eq!(data.get("spawn_chance"), Some(&Tag::Int(25)));
        // A no-op reset at the floor does not dirty a clean save.
        s.saved();
        s.spawned();
        assert!(s.to_save().is_none());
    }

    #[test]
    fn save_pair_matches_the_saved_file_in_every_state() {
        // `save_pair` reads the fields directly instead of
        // building `to_save`'s compounds and looking the
        // pair back out; it must agree with that file (and
        // its `None`) in every state the clock can be in.
        let pair_of = |s: &Spawner| {
            s.to_save().map(|tag| {
                let data = tag.get("data").expect("data");
                match (data.get("spawn_delay"), data.get("spawn_chance")) {
                    (Some(Tag::Int(delay)), Some(Tag::Int(chance))) => (*delay, *chance),
                    other => panic!("saved pair shape: {other:?}"),
                }
            })
        };
        let mut s = Spawner::default();
        // Not loaded: inert. A whole spawn delay of
        // pre-load ticks fires no attempt and dirties
        // nothing (the former clock advanced, dirtied and
        // could attempt while `save_pair` refused to
        // persist any of it), and a pre-load spawn reset
        // is likewise a no-op — nothing to persist.
        assert_eq!(s.save_pair(), pair_of(&s));
        assert_eq!(s.save_pair(), None);
        assert!(ticks_until_due(&mut s, SPAWN_DELAY as u32).is_empty());
        s.chance = MAX_CHANCE;
        s.spawned();
        assert_eq!(s.chance(), MAX_CHANCE, "pre-load reset is a no-op");
        assert!(!s.is_dirty() && !s.is_loaded());
        assert_eq!(s.tick_delay(), TICK_DELAY);
        assert_eq!(s.save_pair(), pair_of(&s));
        assert_eq!(s.save_pair(), None);
        // Loaded and clean.
        s.load_pair(Some((1200, 50)));
        assert_eq!(s.save_pair(), pair_of(&s));
        assert_eq!(s.save_pair(), None);
        // Loaded and dirty (due roll escalated the chance):
        // the pair is the file's pair, not the loaded one.
        assert_eq!(ticks_until_due(&mut s, 1200), vec![(1200, 50)]);
        assert_eq!(s.save_pair(), pair_of(&s));
        assert_eq!(s.save_pair(), Some((SPAWN_DELAY, 75)));
        // Saved, then dirtied again by the spawn reset alone.
        s.saved();
        assert_eq!(s.save_pair(), pair_of(&s));
        assert_eq!(s.save_pair(), None);
        s.spawned();
        assert_eq!(s.save_pair(), pair_of(&s));
        assert_eq!(s.save_pair(), Some((SPAWN_DELAY, MIN_CHANCE)));
    }

    #[test]
    fn load_pair_matches_the_tag_load_it_no_longer_builds() {
        // `load_pair` writes the fields directly instead of
        // building `load`'s compound and looking the pair
        // back out; it must land in exactly the state that
        // compound load produced — clamps, restarted check
        // interval, loaded/clean — even over a spawner that
        // was mid-interval and dirty, and for a fresh world.
        for saved in [
            None,
            Some((1200, 50)),
            Some((0, MIN_CHANCE)),
            Some((SPAWN_DELAY, MAX_CHANCE)),
            Some((i32::MAX, i32::MIN)),
            Some((i32::MIN, i32::MAX)),
            Some((-1, 24)),
            Some((SPAWN_DELAY + 1, MAX_CHANCE + 1)),
        ] {
            let mut direct = Spawner::default();
            let mut via_tag = Spawner::default();
            // Dirty both identically first: a partially
            // elapsed interval and a pending save must not
            // survive either load.
            for s in [&mut direct, &mut via_tag] {
                s.load_pair(Some((1200, 75)));
                assert!(ticks_until_due(s, 1199).is_empty());
                s.spawned();
                assert!(s.is_dirty());
            }
            direct.load_pair(saved);
            let tag = saved.map(|(delay, chance)| {
                Tag::compound([
                    ("spawn_delay", Tag::Int(delay)),
                    ("spawn_chance", Tag::Int(chance)),
                ])
            });
            via_tag.load(tag.as_ref());
            assert_eq!(direct, via_tag, "saved {saved:?}");
            assert!(direct.is_loaded() && !direct.is_dirty());
            assert_eq!(direct.tick_delay(), TICK_DELAY);
            assert_eq!(direct.save_pair(), None);
            assert_eq!(direct.to_save(), via_tag.to_save());
        }
    }

    #[test]
    fn reloading_restarts_the_check_interval() {
        let mut s = Spawner::default();
        let data = Tag::compound([
            ("spawn_delay", Tag::Int(1200)),
            ("spawn_chance", Tag::Int(50)),
        ]);
        s.load(Some(&data));
        // One tick short of the check, then reload the same
        // save: the interval restarts instead of firing on
        // the next tick and decrementing spawn_delay early.
        assert!(ticks_until_due(&mut s, 1199).is_empty());
        assert_eq!(s.tick_delay, 1);
        s.load(Some(&data));
        assert_eq!(s.tick_delay, TICK_DELAY);
        assert!(s.to_save().is_none(), "reload clears dirty");
        assert_eq!(ticks_until_due(&mut s, 1200), vec![(1200, 50)]);
    }

    #[test]
    fn the_saved_file_loads_back_without_resetting_the_clock() {
        // Dirty a spawner into a non-default state, save the
        // whole file, and feed that file straight back to
        // `load`: the nested `data` compound must be read, not
        // silently replaced by the 24000/25 defaults.
        let mut s = Spawner::default();
        s.load(Some(&Tag::compound([
            ("spawn_delay", Tag::Int(1200)),
            ("spawn_chance", Tag::Int(50)),
        ])));
        assert_eq!(ticks_until_due(&mut s, 1200), vec![(1200, 50)]);
        // One more check interval: spawn_delay 24000 -> 22800,
        // distinct from the load default a flat-only read gives.
        assert!(ticks_until_due(&mut s, 1200).is_empty());
        let file = s.to_save().expect("changed");
        let mut restored = Spawner::default();
        restored.load(Some(&file));
        assert_eq!(restored.spawn_delay, 22800);
        assert_eq!(restored.chance, 75, "escalated chance survives");
        assert!(restored.to_save().is_none(), "clean after load");
        // The flat shape the Bedrock caller builds still loads,
        // and a nested compound wins over flat keys beside it.
        let mut flat = Spawner::default();
        flat.load(Some(&Tag::compound([
            ("spawn_delay", Tag::Int(6000)),
            ("spawn_chance", Tag::Int(50)),
            (
                "data",
                Tag::compound([
                    ("spawn_delay", Tag::Int(1200)),
                    ("spawn_chance", Tag::Int(75)),
                ]),
            ),
        ])));
        assert_eq!((flat.spawn_delay, flat.chance), (1200, 75));
        // A corrupt non-compound `data` falls back to flat keys
        // instead of discarding them.
        let mut corrupt = Spawner::default();
        corrupt.load(Some(&Tag::compound([
            ("spawn_delay", Tag::Int(6000)),
            ("spawn_chance", Tag::Int(50)),
            ("data", Tag::Int(7)),
        ])));
        assert_eq!((corrupt.spawn_delay, corrupt.chance), (6000, 50));
        // A partial nested compound fills its gaps from the
        // flat keys instead of resetting them to the defaults,
        // and a non-numeric nested value does the same.
        let mut partial = Spawner::default();
        partial.load(Some(&Tag::compound([
            ("spawn_delay", Tag::Int(6000)),
            ("spawn_chance", Tag::Int(50)),
            ("data", Tag::compound([("spawn_delay", Tag::Int(1200))])),
        ])));
        assert_eq!((partial.spawn_delay, partial.chance), (1200, 50));
        let mut non_numeric = Spawner::default();
        non_numeric.load(Some(&Tag::compound([
            ("spawn_delay", Tag::Int(6000)),
            ("spawn_chance", Tag::Int(50)),
            (
                "data",
                Tag::compound([
                    ("spawn_delay", Tag::String("soon".into())),
                    ("spawn_chance", Tag::Int(75)),
                ]),
            ),
        ])));
        assert_eq!((non_numeric.spawn_delay, non_numeric.chance), (6000, 75));
    }

    #[test]
    fn numeric_tag_variants_load_and_clamp_like_vanilla_get_int() {
        let mut s = Spawner::default();
        s.load(Some(&Tag::compound([
            ("spawn_delay", Tag::Short(1200)),
            ("spawn_chance", Tag::Byte(50)),
        ])));
        assert_eq!((s.spawn_delay, s.chance), (1200, 50));
        // An out-of-i32 Long clamps to the vanilla range rather
        // than wrapping into it or falling back to the default.
        s.load(Some(&Tag::compound([
            ("spawn_delay", Tag::Long(i64::MAX)),
            ("spawn_chance", Tag::Long(i64::MIN)),
        ])));
        assert_eq!((s.spawn_delay, s.chance), (SPAWN_DELAY, MIN_CHANCE));
        // Float/Double are numeric tags too: Java's `(int)` cast
        // truncates toward zero instead of the load falling back
        // to the 24000/25 defaults and resetting the clock.
        s.load(Some(&Tag::compound([
            ("spawn_delay", Tag::Double(1200.9f64.to_bits())),
            ("spawn_chance", Tag::Float(50.9f32.to_bits())),
        ])));
        assert_eq!((s.spawn_delay, s.chance), (1200, 50));
        // NaN casts to 0 in Java, then clamps to the floor.
        s.load(Some(&Tag::compound([
            ("spawn_delay", Tag::Float(f32::NAN.to_bits())),
            ("spawn_chance", Tag::Double(f64::NAN.to_bits())),
        ])));
        assert_eq!((s.spawn_delay, s.chance), (0, MIN_CHANCE));
    }

    /// The POIs of the chunk at `(qx, qz)` among `bells`, sections from the bottom.
    fn bells_in(bells: &[[i32; 3]], qx: i32, qz: i32) -> Vec<[i32; 3]> {
        let mut found: Vec<_> = bells
            .iter()
            .copied()
            .filter(|p| (p[0] >> 4, p[2] >> 4) == (qx, qz))
            .collect();
        found.sort_by_key(|p| p[1] >> 4);
        found
    }

    #[test]
    fn the_first_bell_in_chunk_order_wins_over_a_nearer_one() {
        let player = [8, 64, 8];
        // 10 blocks south, and about 40 north-west in a chunk further north.
        let bells = [[8, 64, 18], [-20, 64, -20]];
        assert_eq!(
            find_first_poi(player, 48, |x, z| bells_in(&bells, x, z)),
            Some([-20, 64, -20])
        );
    }

    #[test]
    fn chunk_columns_are_searched_west_to_east_not_rows_north_to_south() {
        // `ChunkPos.rangeClosed` ranges x in the outer stream and
        // z inside it: the west column (chunk x = -1) is searched
        // whole before chunk x = 1, so the west-south bell wins
        // over the east-north one even though the latter sits in
        // an earlier (more northern) chunk row. Both are the same
        // distance from the player, so only the order decides.
        let player = [8, 64, 8];
        let bells = [[24, 64, -8], [-8, 64, 24]];
        assert_eq!(
            find_first_poi(player, 48, |x, z| bells_in(&bells, x, z)),
            Some([-8, 64, 24])
        );
    }

    #[test]
    fn a_bell_in_the_cube_but_outside_the_sphere_is_skipped() {
        let player = [8, 64, 8];
        // 40 east and 40 up: √3200 ≈ 56.6 blocks, though within 48 on each axis.
        let far = [[48, 104, 8]];
        assert_eq!(
            find_first_poi(player, 48, |x, z| bells_in(&far, x, z)),
            None
        );
        // It doesn't hide a bell inside the sphere in a later chunk.
        let both = [[48, 104, 8], [8, 64, 40]];
        assert_eq!(
            find_first_poi(player, 48, |x, z| bells_in(&both, x, z)),
            Some([8, 64, 40])
        );
    }

    #[test]
    fn chunk_z_budget_refuses_early_without_double_counting_the_z_gap() {
        // `in_sphere` charges the chunk's nearest z gap
        // squared (`dz2`) against the x/y terms, then checks
        // the exact z term against the full remainder. The
        // charged bound must not be spent twice: this bell
        // is 40 south in chunk z = 3 (`dz` = 40, so `dz2`
        // alone leaves only 704 of 48²), yet its whole
        // distance is 40 and it must still win.
        let center = [8, 64, 8];
        let bells = [[8, 64, 48]];
        assert_eq!(
            find_first_poi(center, 48, |x, z| bells_in(&bells, x, z)),
            Some([8, 64, 48])
        );
        // Exactly on the sphere with a charged bound in
        // play: gaps (32, 16, 32) sum to 48², in chunk
        // (2, 2) where `dz` = 24.
        let bells = [[40, 80, 40]];
        assert_eq!(
            find_first_poi(center, 48, |x, z| bells_in(&bells, x, z)),
            Some([40, 80, 40])
        );
        // Gaps (32, 32, 32) are each within 48 but sum past
        // 48²: the x/y terms already spend what the chunk's
        // z gap must still spend, so it refuses — and does
        // not hide the bell exactly 48 east in the next
        // chunk column searched.
        let bells = [[40, 96, 40], [56, 64, 8]];
        assert_eq!(
            find_first_poi(center, 48, |x, z| bells_in(&bells, x, z)),
            Some([56, 64, 8])
        );
        // A charged bound does not weaken the extreme-y
        // refusal: the gap past `radius` refuses before
        // any squaring, charged budget or not.
        let bells = [[8, i32::MAX, 48]];
        assert_eq!(
            find_first_poi(center, 48, |x, z| bells_in(&bells, x, z)),
            None
        );
    }

    #[test]
    fn sphere_terms_are_counted_per_axis_without_swapping_them() {
        // The unrolled x/y/z terms must each spend from the
        // same budget: exactly `radius` on any single axis
        // is in, one extra block on any other axis is out,
        // whichever axis carries the 48.
        let center = [8, 64, 8];
        for bell in [[56, 64, 8], [8, 112, 8], [8, 64, 56]] {
            assert_eq!(
                find_first_poi(center, 48, |x, z| bells_in(&[bell], x, z)),
                Some(bell),
                "exact axis {bell:?}"
            );
        }
        for bell in [[56, 65, 8], [9, 112, 8], [8, 65, 56], [57, 64, 8]] {
            assert_eq!(
                find_first_poi(center, 48, |x, z| bells_in(&[bell], x, z)),
                None,
                "past sphere {bell:?}"
            );
        }
    }

    #[test]
    fn a_poi_at_the_opposite_i32_extreme_neither_overflows_nor_wins() {
        // dist_sqr in i64 overflowed here (panic in debug, wrap
        // to a winning small distance in release).
        let far = [[i32::MAX, i32::MAX, i32::MAX]];
        assert_eq!(
            find_first_poi([i32::MIN, i32::MIN, i32::MIN], 48, |_, _| far.to_vec()),
            None
        );
        // An in-range POI in its own chunk still wins; the far
        // record listed beside it belongs to another chunk and
        // is ignored there (chunk membership, see below).
        let center = [8, 64, 8];
        let both = [[i32::MAX, 64, 8], [8, 64, 20]];
        assert_eq!(
            find_first_poi(center, 48, |x, z| {
                if (x, z) == (0, 1) { both.to_vec() } else { Vec::new() }
            }),
            Some([8, 64, 20])
        );
    }

    #[test]
    fn a_lower_section_wins_even_when_listed_after_a_higher_one() {
        // Vanilla `getInChunk` walks sections bottom-up; the
        // closure listing section 5 (y 80) before section 4
        // (y 64) must not let the higher bell win.
        let center = [8, 64, 8];
        let listed = [[8, 80, 8], [8, 64, 12], [8, 96, 8]];
        assert_eq!(
            find_first_poi(center, 48, |x, z| {
                if (x, z) == (0, 0) { listed.to_vec() } else { Vec::new() }
            }),
            Some([8, 64, 12])
        );
    }

    #[test]
    fn lowest_in_sphere_section_is_selected_without_sorting_the_chunk() {
        // The winning section is picked in one pass over the
        // listing (no whole-chunk sort), so an interleaved
        // listing must still resolve bottom-up: a contested
        // higher section listed first does not contest the
        // lower section's single (duplicated) winner listed
        // after it, and the wrong-chunk record beside them
        // counts for nothing here.
        let center = [8, 64, 8];
        let listed = [[5, 80, 0], [0, 80, 1], [40, 64, 8], [8, 64, 12], [8, 64, 12]];
        assert_eq!(
            find_first_poi(center, 48, |x, z| {
                if (x, z) == (0, 0) {
                    listed.to_vec()
                } else {
                    Vec::new()
                }
            }),
            Some([8, 64, 12])
        );
        // A contested lowest section interleaved with a
        // higher in-sphere record: the section's records keep
        // their listed order for the `HashSet`, so the known
        // pair order decides (`[0, 64, 1]` before `[5, 64, 0]`,
        // see `bells_of_one_section_come_in_java_hash_set_order`)
        // and the higher record neither wins nor contests.
        let listed = [[5, 64, 0], [5, 80, 5], [0, 64, 1]];
        assert_eq!(
            find_first_poi([5, 64, 5], 48, |x, z| {
                if (x, z) == (0, 0) {
                    listed.to_vec()
                } else {
                    Vec::new()
                }
            }),
            Some([0, 64, 1])
        );
        // The lowest section present holds only an
        // out-of-sphere record (√353 ≈ 18.8 > 17): the higher
        // section's in-sphere record (16 away) wins — the
        // selection is the lowest in-sphere section, not the
        // lowest listed or present one.
        let listed = [[0, 79, 0], [8, 80, 8]];
        assert_eq!(
            find_first_poi(center, 17, |x, z| {
                if (x, z) == (0, 0) {
                    listed.to_vec()
                } else {
                    Vec::new()
                }
            }),
            Some([8, 80, 8])
        );
    }

    #[test]
    fn a_poi_listed_under_the_wrong_chunk_does_not_win_early() {
        // A vanilla PoiRecord lives in exactly one PoiChunk.
        // Listing every record for every chunk must not let the
        // east bell (chunk x = 2) win in the westmost chunk
        // column, before the west bell's chunk (x = -2) is
        // searched: chunk membership is enforced here, as
        // section order already was.
        let center = [8, 64, 8];
        let bells = [[40, 64, 8], [-20, 64, -20]];
        assert_eq!(
            find_first_poi(center, 48, |_, _| bells.to_vec()),
            Some([-20, 64, -20])
        );
        // A bell listed only under a chunk it does not belong
        // to, and never under its own, is not found at all.
        assert_eq!(
            find_first_poi(center, 48, |x, z| {
                if (x, z) == (0, 0) {
                    vec![[40, 64, 8]]
                } else {
                    Vec::new()
                }
            }),
            None
        );
    }

    #[test]
    fn section_refusal_before_membership_keeps_wrong_chunk_records_out() {
        // The scan refuses records above the winning
        // section (and further records of a contested one)
        // before asking chunk membership, since membership
        // cannot change their verdict. That reorder must
        // not let a wrong-chunk record in through the
        // records that still reach the membership test: a
        // same-section one must not contest the winner, a
        // lower-section one must not replace it, and a
        // higher-section one stays refused either way.
        // All three wrong-chunk records are in sphere and
        // listed after the winner in chunk (0, 0) only.
        let center = [8, 64, 8];
        let listed = [
            [8, 64, 12],  // winner, section 4
            [40, 80, 8],  // wrong chunk, section 5
            [40, 64, 8],  // wrong chunk, section 4
            [40, 48, 8],  // wrong chunk, section 3
        ];
        assert_eq!(
            find_first_poi(center, 48, |x, z| {
                if (x, z) == (0, 0) {
                    listed.to_vec()
                } else {
                    Vec::new()
                }
            }),
            Some([8, 64, 12])
        );
        // An own-chunk lower section listed after the same
        // wrong-chunk records still replaces the winner:
        // the membership test still gates exactly the
        // records that can win.
        let listed = [
            [8, 64, 12],
            [40, 64, 8],
            [40, 48, 8],
            [8, 48, 12], // own chunk, section 3
        ];
        assert_eq!(
            find_first_poi(center, 48, |x, z| {
                if (x, z) == (0, 0) {
                    listed.to_vec()
                } else {
                    Vec::new()
                }
            }),
            Some([8, 48, 12])
        );
    }

    #[test]
    fn impossible_outer_ring_and_corner_chunks_are_not_queried() {
        use std::cell::Cell;
        // Radius 48 (production): vanilla's square is 9x9
        // chunks, but the outer ring's nearest block is 49+
        // blocks from any centre in the middle chunk, so no
        // record there can pass the sphere test. Only the
        // inner 7x7 may be queried, minus its 6 corner
        // chunks whose nearest block is already outside the
        // sphere on x/z alone (43 queried), and a bell
        // exactly 48 away in the last possible chunk is
        // still found.
        let calls = Cell::new(0);
        let bells = [[56, 64, 8]];
        assert_eq!(
            find_first_poi([8, 64, 8], 48, |x, z| {
                calls.set(calls.get() + 1);
                bells_in(&bells, x, z)
            }),
            Some([56, 64, 8])
        );
        // Columns -3..=2 with impossible corners skipped
        // (4+6+7+7+7+7), then z -2..=0 of column 3 (its
        // z=-3 corner skipped), where the bell's chunk
        // stops the search.
        assert_eq!(calls.get(), 41);
        // No match: 43 of the 7x7 inner square (6 corners
        // skipped), not the vanilla 9x9.
        calls.set(0);
        assert_eq!(
            find_first_poi([8, 64, 8], 48, |_, _| {
                calls.set(calls.get() + 1);
                Vec::new()
            }),
            None
        );
        assert_eq!(calls.get(), 43);
        // Radius 0 queries only the centre chunk; a radius
        // that is not a multiple of 16 still reaches as far
        // as vanilla's square (47 reaches 3 chunks out, 39
        // queried after corner skips), because its outer
        // ring can hold a match.
        for (radius, expected) in [(0, 1), (47, 39), (16, 9)] {
            calls.set(0);
            assert_eq!(
                find_first_poi([8, 64, 8], radius, |_, _| {
                    calls.set(calls.get() + 1);
                    Vec::new()
                }),
                None
            );
            assert_eq!(calls.get(), expected, "radius {radius}");
        }
    }

    #[test]
    fn an_impossible_chunk_column_is_skipped_whole_without_changing_the_search() {
        use std::cell::Cell;
        // Centre on the chunk's east/south edge, radius 47:
        // the west column (chunk x = -3, nearest block
        // x = -33) is 48 away on x alone, so no row of it
        // can hold an in-sphere record. The column is now
        // refused once, before its rows, instead of the
        // same `dx > radius` check (and `dx` re-squared)
        // per row; the queried chunks, their order and the
        // result must be exactly what the per-row refusal
        // produced: 36 queries on a miss (the 7x7 square
        // minus the west column and the north row), none
        // of them in column -3.
        let calls = Cell::new(0);
        let westmost = Cell::new(i32::MAX);
        assert_eq!(
            find_first_poi([15, 64, 15], 47, |x, _| {
                calls.set(calls.get() + 1);
                westmost.set(westmost.get().min(x));
                Vec::new()
            }),
            None
        );
        assert_eq!(calls.get(), 36);
        assert_eq!(westmost.get(), -2);
        // A bell exactly 47 west, in the first possible
        // column, is still found — third query: column -2,
        // rows -2, -1, then its row 0.
        let bells = [[-32, 64, 15]];
        calls.set(0);
        assert_eq!(
            find_first_poi([15, 64, 15], 47, |x, z| {
                calls.set(calls.get() + 1);
                bells_in(&bells, x, z)
            }),
            Some([-32, 64, 15])
        );
        assert_eq!(calls.get(), 3);
        // The bell one block further west sits in the
        // skipped column and outside the sphere (48 > 47):
        // never queried, never found.
        let bells = [[-33, 64, 15]];
        calls.set(0);
        assert_eq!(
            find_first_poi([15, 64, 15], 47, |x, z| {
                calls.set(calls.get() + 1);
                bells_in(&bells, x, z)
            }),
            None
        );
        assert_eq!(calls.get(), 36);
    }

    #[test]
    fn exact_chunk_bounds_query_no_impossible_column_or_row() {
        // Centre on the chunk's east/south edge, radius 47:
        // the exact chunk range is -2..=3 on both axes (the
        // chunks holding 15 - 47 ..= 15 + 47), so the west
        // column -3 and north row -3 — nearest block 48 away
        // on one axis alone — are never even iterated, and
        // every chunk of the 6x6 range is queried exactly
        // once, column by column, z fastest (no corner of
        // this range is impossible: the largest x/z gaps,
        // 33 and 32, square-sum inside 47²). The former
        // centre-chunk square walked the -3 column/row and
        // refused them per row/column; the queried sequence
        // and result must be exactly this.
        let mut queried = Vec::new();
        assert_eq!(
            find_first_poi([15, 64, 15], 47, |x, z| {
                queried.push((x, z));
                Vec::new()
            }),
            None
        );
        let expected: Vec<(i32, i32)> = (-2..=3)
            .flat_map(|x| (-2..=3).map(move |z| (x, z)))
            .collect();
        assert_eq!(queried, expected);
        // A bell on the exact west edge of the range (47
        // away, first possible column) is still found.
        let bells = [[-32, 64, 15]];
        assert_eq!(
            find_first_poi([15, 64, 15], 47, |x, z| bells_in(&bells, x, z)),
            Some([-32, 64, 15])
        );
    }

    #[test]
    fn cached_row_gaps_query_the_same_chunks_as_rederiving_them() {
        // Each row's `dz2` is cached on the stack (16 rows
        // or fewer) instead of re-derived per column, and
        // a wider search falls back to re-deriving it. The
        // queried sequence must equal the naive per-cell
        // derivation — exact chunk range, corner skip by
        // `dx² + dz² > radius²`, x outer / z inner — for
        // edge centres (asymmetric row gaps, so a cache
        // indexed from the wrong row shows) and for a
        // radius past the cache (200: 26 rows).
        let naive = |center: [i32; 3], radius: i32| {
            let gap = |at: i32, chunk: i32| {
                let lo = i64::from(chunk) * 16;
                let at = i64::from(at);
                if at < lo {
                    lo - at
                } else if at > lo + 15 {
                    at - lo - 15
                } else {
                    0
                }
            };
            let lo = |at: i32| ((i64::from(at) - i64::from(radius)).div_euclid(16)) as i32;
            let hi = |at: i32| ((i64::from(at) + i64::from(radius)).div_euclid(16)) as i32;
            let r2 = i64::from(radius) * i64::from(radius);
            let mut queried = Vec::new();
            for qx in lo(center[0])..=hi(center[0]) {
                let dx = gap(center[0], qx);
                for qz in lo(center[2])..=hi(center[2]) {
                    let dz = gap(center[2], qz);
                    if dx * dx + dz * dz <= r2 {
                        queried.push((qx, qz));
                    }
                }
            }
            queried
        };
        for (center, radius) in [
            ([8, 64, 8], 48),
            ([15, 64, 15], 47),
            ([0, 64, 0], 48),
            ([-1, 64, -16], 33),
            ([15, 64, 0], 0),
            ([8, 64, 8], 200),
            ([15, 64, 15], 121),
        ] {
            let mut queried = Vec::new();
            assert_eq!(
                find_first_poi(center, radius, |x, z| {
                    queried.push((x, z));
                    Vec::new()
                }),
                None,
                "center {center:?} radius {radius}"
            );
            assert_eq!(
                queried,
                naive(center, radius),
                "center {center:?} radius {radius}"
            );
        }
        // The cached `dz2` still decides the sphere test,
        // not just the corner skip: from z = 15 the south
        // row gaps are 1/17/33 against the north rows'
        // 16/32, so a bell exactly 47 south (chunk z = 3)
        // and one exactly 47 north (chunk z = -2) are both
        // in, and one block further either way is out.
        for bell in [[15, 64, 62], [15, 64, -32]] {
            assert_eq!(
                find_first_poi([15, 64, 15], 47, |x, z| bells_in(&[bell], x, z)),
                Some(bell),
                "exact edge {bell:?}"
            );
        }
        for bell in [[15, 64, 63], [15, 64, -33]] {
            assert_eq!(
                find_first_poi([15, 64, 15], 47, |x, z| bells_in(&[bell], x, z)),
                None,
                "past edge {bell:?}"
            );
        }
    }

    #[test]
    fn one_distinct_in_sphere_poi_wins_without_hash_order_deciding() {
        // A section whose only distinct in-sphere record is
        // listed between out-of-sphere records (and duplicated)
        // returns that record: the `HashSet` order cannot pick
        // anything else, so the fast path that skips building
        // it must agree. Radius 10 around [8, 64, 8]: the
        // corners are out (8²+8² and 7²+15²+7² past 100), the
        // duplicated [8, 64, 12] is 4 away.
        let center = [8, 64, 8];
        let listed = [[0, 64, 0], [8, 64, 12], [15, 79, 15], [8, 64, 12]];
        assert_eq!(
            find_first_poi(center, 10, |x, z| {
                if (x, z) == (0, 0) {
                    listed.to_vec()
                } else {
                    Vec::new()
                }
            }),
            Some([8, 64, 12])
        );
        // No in-sphere record in the section: still `None`,
        // and a later chunk's bell is not hidden by it.
        let bells = [[0, 64, 0], [8, 64, 20]];
        assert_eq!(
            find_first_poi(center, 48, |x, z| bells_in(&bells, x, z)),
            Some([0, 64, 0]),
            "first chunk in order wins when both are in sphere"
        );
        assert_eq!(
            find_first_poi(center, 10, |x, z| bells_in(&bells, x, z)),
            None
        );
    }

    #[test]
    fn bells_of_one_section_come_in_java_hash_set_order() {
        // Expected orders from java.util.HashSet over records hashed like BlockPos (jshell, JDK 25).
        let pair = [[5, 64, 0], [0, 64, 1]];
        assert_eq!(
            find_first_poi([5, 64, 5], 48, |x, z| bells_in(&pair, x, z)),
            Some([0, 64, 1])
        );
        let section: Vec<[i32; 3]> = (0..14).map(|i| [i * 3 % 16, 64 + i / 5, i % 4]).collect();
        assert_eq!(
            hash_set_order(&section),
            vec![
                [0, 64, 0],
                [1, 66, 3],
                [4, 66, 0],
                [2, 65, 2],
                [3, 64, 1],
                [7, 66, 1],
                [5, 65, 3],
                [8, 65, 0],
                [6, 64, 2],
                [11, 65, 1],
                [9, 64, 3],
                [12, 64, 0],
                [14, 66, 2],
                [15, 65, 1],
            ]
        );
    }

    #[test]
    fn contested_section_winner_matches_hash_order_without_collecting_it() {
        // The contested path feeds the section's records
        // straight into the set and finds the winner by
        // iterating it, instead of collecting the section,
        // draining the set and collecting the mapped order.
        // That must not change which records reach the set:
        // the section's out-of-sphere record still affects
        // its buckets, while the wrong-chunk record listed
        // beside it and the higher section's in-sphere
        // record never enter it. Radius 17 around
        // [5, 64, 5]: the pair is in sphere, [15, 79, 15]
        // (same section) is out (10² + 15² + 10² > 17²),
        // [5, 80, 5] is in sphere but a section up, and
        // [40, 64, 8] belongs to chunk x = 2.
        let center = [5, 64, 5];
        let listed = [
            [5, 64, 0],
            [40, 64, 8],
            [15, 79, 15],
            [5, 80, 5],
            [0, 64, 1],
        ];
        // Exactly the winning section's own records, in
        // listed insertion order.
        let section = [[5, 64, 0], [15, 79, 15], [0, 64, 1]];
        let expected = hash_set_order(&section).into_iter().find(|p| {
            (0..3)
                .map(|i| {
                    let gap = i64::from(p[i]) - i64::from(center[i]);
                    gap * gap
                })
                .sum::<i64>()
                <= 17 * 17
        });
        assert!(
            matches!(expected, Some([5, 64, 0]) | Some([0, 64, 1])),
            "winner is one of the contested pair: {expected:?}"
        );
        assert_eq!(
            find_first_poi(center, 17, |x, z| {
                if (x, z) == (0, 0) {
                    listed.to_vec()
                } else {
                    Vec::new()
                }
            }),
            expected
        );
        // The allocation-free first-entry read agrees with
        // collecting the full order and finding in it, for
        // an accept predicate that refuses the head entries.
        let order = hash_set_order(&section);
        assert_eq!(
            hash_set_first(section, |p| p == order[order.len() - 1]),
            Some(order[order.len() - 1])
        );
        assert_eq!(hash_set_first(section, |_| false), None);
    }

    #[test]
    fn mob_event_gate_defaults_on_and_either_false_refuses() {
        assert!(mob_event_enabled(None, None));
        assert!(mob_event_enabled(Some("true"), Some("true")));
        assert!(!mob_event_enabled(Some("false"), Some("true")));
        assert!(!mob_event_enabled(Some("true"), Some("false")));
        assert!(!mob_event_enabled(Some("false"), None));
        // Corrupt stored values keep the Bedrock default.
        assert!(mob_event_enabled(Some("maybe"), Some("")));
        assert_eq!(
            MOB_EVENT_STORAGE_KEY,
            "mobevent:minecraft:wandering_trader_event"
        );
        assert_eq!(
            MOB_EVENTS_ENABLED_STORAGE_KEY,
            "mobevent:events_enabled"
        );
    }

    #[test]
    fn bedrock_pair_and_attempt_roll_drive_the_same_clock() {
        let mut s = Spawner::default();
        s.load_pair(Some((1200, 50)));
        assert_eq!((s.spawn_delay(), s.chance()), (1200, 50));
        assert_eq!(s.ticks_until_attempt(), 1200);
        // Inclusive roll: 50 <= chance 50 attempts, escalates.
        for _ in 0..1199 {
            assert_eq!(s.tick_attempt(50), SpawnAttempt::NotDue);
        }
        assert_eq!(s.tick_attempt(50), SpawnAttempt::Attempt { chance: 50 });
        assert_eq!(s.chance(), 75);
        assert_eq!(s.save_pair(), Some((SPAWN_DELAY, 75)));
        // Failed placement keeps the escalated chance;
        // NoPlayers/Spawned reset it (Horizon `spawn` true).
        assert!(!s.resolve_attempt(SpawnResult::Failed));
        assert_eq!(s.chance(), 75);
        assert!(s.resolve_attempt(SpawnResult::NoPlayers));
        assert_eq!(s.chance(), MIN_CHANCE);
        // Corrupt pair clamps into the vanilla ranges.
        s.load_pair(Some((i32::MAX, i32::MIN)));
        assert_eq!((s.spawn_delay(), s.chance()), (SPAWN_DELAY, MIN_CHANCE));
        assert_eq!(s.advance(SPAWN_DELAY as u32), vec![MIN_CHANCE]);
    }

    #[test]
    fn spawn_decision_order_no_players_then_gate_then_bell() {
        use std::cell::Cell;
        let bell_calls = Cell::new(0);
        let bell = |_: [i32; 3]| {
            bell_calls.set(bell_calls.get() + 1);
            Some([9, 64, 9])
        };
        assert_eq!(spawn_decision(&[], 0, 0, bell), SpawnDecision::NoPlayers);
        assert_eq!(bell_calls.get(), 0);
        assert_eq!(
            spawn_decision(&[[1, 64, 1]], 0, 1, bell),
            SpawnDecision::GateFailed
        );
        assert_eq!(bell_calls.get(), 0);
        assert_eq!(
            spawn_decision(&[[1, 64, 1], [2, 64, 2]], 1, 0, bell),
            SpawnDecision::Place {
                player: [2, 64, 2],
                reference: [9, 64, 9]
            }
        );
        assert_eq!(bell_calls.get(), 1);
        assert_eq!(
            spawn_decision(&[[1, 64, 1]], 0, i32::MAX, |_| None),
            SpawnDecision::GateFailed
        );
    }

    #[test]
    fn candidate_space_and_placement_match_horizon_order() {
        let reference = [100, 64, -100];
        assert_eq!(spawn_candidate(reference, SPOT_RADIUS, 0, 0), (52, -148));
        assert_eq!(spawn_candidate(reference, SPOT_RADIUS, 95, 95), (147, -53));
        assert_eq!(spawn_candidate(reference, 0, 5, 5), (100, -100));
        // Extreme reference/radius: the offset survives
        // (saturating add-then-subtract collapsed this to 0),
        // and a result past i32 clamps instead of wrapping.
        assert_eq!(
            spawn_candidate([i32::MAX, 64, i32::MIN], i32::MAX, i32::MAX - 1, 0),
            (i32::MAX - 1, i32::MIN)
        );
        assert_eq!(
            spawn_candidate([i32::MAX, 64, 0], 48, 95, 0),
            (i32::MAX, -48)
        );
        // Offset-first saturating arithmetic keeps the
        // former i64 clamp verdict at both edges: outward
        // offsets saturate, inward offsets survive whole,
        // a max radius reaches exactly 0 from i32::MAX, and
        // a radius past the saturating bound still offsets
        // by the clamped roll minus the radius.
        assert_eq!(
            spawn_candidate([i32::MIN, 64, i32::MAX], 48, 0, 95),
            (i32::MIN, i32::MAX)
        );
        assert_eq!(
            spawn_candidate([i32::MAX, 64, i32::MIN], 48, 0, 95),
            (i32::MAX - 48, i32::MIN + 47)
        );
        assert_eq!(
            spawn_candidate([i32::MAX, 64, 0], i32::MAX, 0, 0),
            (0, -i32::MAX)
        );
        assert_eq!(
            spawn_candidate([0, 64, 0], 1 << 30, i32::MAX - 1, 0),
            (1_073_741_822, -(1 << 30))
        );
        // Corrupt rolls still clamp to the offset range.
        assert_eq!(spawn_candidate(reference, 48, -5, 1000), (52, -53));
        let offsets = SPACE_OFFSETS;
        assert_eq!((offsets[0], offsets[11]), ([0, 0, 0], [1, 2, 1]));
        let mut checked = 0;
        assert!(!has_space_cells([10, 64, 10], |pos| {
            checked += 1;
            pos != [10, 65, 11]
        }));
        // betweenClosed order (x fastest, z slowest): the
        // whole z=10 layer (6 cells) and [10..=11, 64, 11]
        // are queried before [10, 65, 11] refuses.
        assert_eq!(checked, 9, "short-circuits");
        assert_eq!(placement(None, true, false), Placement::NoSpot);
        assert_eq!(placement(Some([1, 64, 1]), false, true), Placement::NoSpace);
        assert_eq!(
            placement(Some([1, 64, 1]), true, true),
            Placement::BiomeBlocked
        );
        assert_eq!(spawn_center([1, 64, -2]), [1.5, 64.0, -1.5]);
        assert_eq!(Placement::BiomeBlocked.result(), SpawnResult::Failed);
    }

    #[test]
    fn space_box_is_queried_in_between_closed_order() {
        // `BlockPos.betweenClosed(pos, pos.offset(1, 2, 1))`
        // advances x fastest, then y, then z: the full z=0
        // layer is queried before any z=1 cell. The former
        // dx-outer nesting queried [0, 0, 1] second instead
        // of seventh, so a refusal short-circuited on cells
        // vanilla had not reached yet (and skipped cells it
        // had already checked).
        let mut queried = Vec::new();
        assert!(has_space_cells([10, 64, 20], |pos| {
            queried.push(pos);
            true
        }));
        assert_eq!(
            queried,
            vec![
                [10, 64, 20],
                [11, 64, 20],
                [10, 65, 20],
                [11, 65, 20],
                [10, 66, 20],
                [11, 66, 20],
                [10, 64, 21],
                [11, 64, 21],
                [10, 65, 21],
                [11, 65, 21],
                [10, 66, 21],
                [11, 66, 21],
            ]
        );
        assert_eq!(SPACE_OFFSETS[1], [1, 0, 0]);
    }

    #[test]
    fn space_box_past_the_i32_edge_refuses_without_querying() {
        // A spot clamped to the i32 edge (as `spawn_candidate`
        // clamps a corrupt reference) has no representable
        // 2x3x2 box: the out-of-range layer must refuse, not
        // fold back onto the edge cell and pass on its empty
        // collision alone. No cell is queried — there is no
        // box to ask about.
        for pos in [
            [i32::MAX, 64, 0],
            [0, i32::MAX - 1, 0],
            [0, i32::MAX, 0],
            [0, 64, i32::MAX],
        ] {
            let mut queried = 0;
            assert!(
                !has_space_cells(pos, |_| {
                    queried += 1;
                    true
                }),
                "pos {pos:?}"
            );
            assert_eq!(queried, 0, "pos {pos:?}");
        }
        // Just inside the edge the whole box is real: all 12
        // cells are queried, ending at the corner cell, and
        // the i32::MIN corner is likewise a real box.
        let mut queried = Vec::new();
        assert!(has_space_cells(
            [i32::MAX - 1, i32::MAX - 2, i32::MAX - 1],
            |pos| {
                queried.push(pos);
                true
            }
        ));
        assert_eq!(queried.len(), 12);
        assert_eq!(queried[11], [i32::MAX, i32::MAX, i32::MAX]);
        assert!(has_space_cells([i32::MIN, i32::MIN, i32::MIN], |_| true));
    }

    #[test]
    fn trader_trade_xp_never_levels_the_trader() {
        // Ten trades at the live table's villager_xp 1 would
        // level a villager to 2 (threshold 10) with +5 orb
        // and Regeneration; the trader must not move at all.
        let (mut xp, mut level) = (TRADER_XP, TRADER_LEVEL);
        for _ in 0..10 {
            let gain = trader_trade_xp(xp, level, 1, 6);
            assert_eq!((gain.xp, gain.level), (0, 1));
            assert!(!gain.leveled_up);
            assert_eq!(gain.regen_ticks, 0);
            // Player orb: the 3..=6 roll, never +5.
            assert_eq!(gain.player_xp, 6);
            assert!(!gain.needs_offer_refresh);
            xp = gain.xp;
            level = gain.level;
        }
        // Corrupt pair from the old accumulation normalises
        // in one trade, refresh owed, still no bonus/regen.
        let gain = trader_trade_xp(250, 5, 1, 99);
        assert_eq!((gain.xp, gain.level), (0, 1));
        assert!(gain.needs_offer_refresh);
        assert!(!gain.leveled_up);
        assert_eq!((gain.player_xp, gain.regen_ticks), (6, 0));
        // Roll clamps into 3..=6; a negative offer xp is
        // discarded like any other, never a debt.
        assert_eq!(trader_trade_xp(0, 1, -5, -5).player_xp, 3);
        assert_eq!(trader_trade_xp(-9, 0, i32::MAX, 4).xp, 0);
    }

    #[test]
    fn corrupt_negative_rolls_refuse_instead_of_guaranteeing_a_spawn() {
        use std::cell::Cell;
        // A roll below its bound is corrupt (a failed RNG
        // mapped to a sentinel, say): clamping it to 0 made
        // both success rolls pass for certain — the attempt
        // roll at any chance and the 1-in-10 gate — while
        // rolls past the bound already refused. Both must
        // fail closed; valid rolls are unchanged.
        let due_attempt = |chance: i32, roll: i32| {
            let mut s = Spawner::default();
            s.load_pair(Some((TICK_DELAY, chance)));
            for _ in 0..TICK_DELAY - 1 {
                assert_eq!(s.tick_attempt(roll), SpawnAttempt::NotDue);
            }
            let verdict = s.tick_attempt(roll);
            (verdict, s)
        };
        for roll in [-1, -100, i32::MIN] {
            let (verdict, s) = due_attempt(MAX_CHANCE, roll);
            assert_eq!(
                verdict,
                SpawnAttempt::RollFailed {
                    chance: MAX_CHANCE
                },
                "roll {roll}"
            );
            // The refusal is a failed roll: the escalated
            // chance stands and persists, no reset is owed.
            assert_eq!(s.save_pair(), Some((SPAWN_DELAY, MAX_CHANCE)));
        }
        // Past the bound still refuses, at the cap too.
        for roll in [100, i32::MAX] {
            let (verdict, _) = due_attempt(MAX_CHANCE, roll);
            assert_eq!(
                verdict,
                SpawnAttempt::RollFailed {
                    chance: MAX_CHANCE
                },
                "roll {roll}"
            );
        }
        // Valid rolls keep the inclusive verdict: 0 and the
        // chance itself attempt, one past it fails.
        let (verdict, _) = due_attempt(MIN_CHANCE, 0);
        assert_eq!(
            verdict,
            SpawnAttempt::Attempt {
                chance: MIN_CHANCE
            }
        );
        let (verdict, _) = due_attempt(MAX_CHANCE, MAX_CHANCE);
        assert_eq!(
            verdict,
            SpawnAttempt::Attempt {
                chance: MAX_CHANCE
            }
        );
        let (verdict, _) = due_attempt(MAX_CHANCE, MAX_CHANCE + 1);
        assert_eq!(
            verdict,
            SpawnAttempt::RollFailed {
                chance: MAX_CHANCE
            }
        );
        // The gate: only exactly 0 places, and a refused
        // gate never runs the bell search.
        let bell_calls = Cell::new(0);
        let bell = |_: [i32; 3]| {
            bell_calls.set(bell_calls.get() + 1);
            Some([9, 64, 9])
        };
        for gate in [-1, i32::MIN, 1, GATE_BOUND - 1, GATE_BOUND, i32::MAX] {
            assert_eq!(
                spawn_decision(&[[1, 64, 1]], 0, gate, bell),
                SpawnDecision::GateFailed,
                "gate {gate}"
            );
        }
        assert_eq!(bell_calls.get(), 0);
        assert_eq!(
            spawn_decision(&[[1, 64, 1]], 0, 0, bell),
            SpawnDecision::Place {
                player: [1, 64, 1],
                reference: [9, 64, 9]
            }
        );
        assert_eq!(bell_calls.get(), 1);
    }

    #[test]
    fn corrupt_pick_roll_refuses_instead_of_biasing_to_an_edge_player() {
        use std::cell::Cell;
        // The pick roll is `next_int_bound(len)`: outside
        // `0..len` it is corrupt (a failed RNG mapped to a
        // sentinel, say). Clamping it picked the first
        // player for every negative roll and the last for
        // every overshoot, so a broken roll still spawned
        // the trader — always beside an edge player. Like
        // the attempt and gate rolls, it must fail closed:
        // `GateFailed` (the `Failed` outcome, escalated
        // chance stands) and the bell search never runs.
        let bell_calls = Cell::new(0);
        let bell = |_: [i32; 3]| {
            bell_calls.set(bell_calls.get() + 1);
            Some([9, 64, 9])
        };
        let players = [[1, 64, 1], [2, 64, 2]];
        for pick in [-1, i32::MIN, 2, 100, i32::MAX] {
            assert_eq!(
                spawn_decision(&players, pick, 0, bell),
                SpawnDecision::GateFailed,
                "pick {pick}"
            );
        }
        assert_eq!(bell_calls.get(), 0);
        // Valid picks still place beside the picked player
        // (no bell: the player is the reference).
        for (pick, player) in [(0, players[0]), (1, players[1])] {
            assert_eq!(
                spawn_decision(&players, pick, 0, |_| None),
                SpawnDecision::Place {
                    player,
                    reference: player
                }
            );
        }
        // Order preserved: no players is still `NoPlayers`
        // (chance resets), even with a corrupt pick roll —
        // the empty list is judged before any roll.
        assert_eq!(
            spawn_decision(&[], -1, 0, bell),
            SpawnDecision::NoPlayers
        );
        assert_eq!(bell_calls.get(), 0);
    }

    #[test]
    fn contested_lowest_section_stops_the_scan_without_dropping_late_records() {
        // Centre y 64, radius 48: the lowest section an
        // in-sphere record can sit in is (64 - 48) >> 4 = 1.
        // The first two records contest it (y 31 is 33 below
        // the centre, both inside the sphere), so the scan
        // stops there — but the verdict must still be the
        // Java `HashSet` order over the section's whole
        // listing, the same-section record listed after the
        // stop point included (it affects the buckets and
        // can itself win), while the higher section's record
        // at the centre and the lower section's record
        // (y 0, 64 below: outside the sphere, as every
        // section below the minimum must be) never win.
        let center = [8, 64, 8];
        let listed = [
            [8, 31, 8],
            [9, 31, 8],
            [0, 31, 0],
            [8, 64, 8],
            [8, 0, 8],
        ];
        // All three section-1 records are in sphere
        // (33², 1 + 33² and 8² + 33² + 8², all <= 48²), so
        // the winner is the hash order's first entry.
        let section = [[8, 31, 8], [9, 31, 8], [0, 31, 0]];
        let expected = hash_set_order(&section)[0];
        assert_eq!(
            find_first_poi(center, 48, |x, z| {
                if (x, z) == (0, 0) {
                    listed.to_vec()
                } else {
                    Vec::new()
                }
            }),
            Some(expected)
        );
        assert_eq!(expected[1] >> 4, 1, "lowest section wins");
        // A shorter radius lifts the minimum section to
        // (64 - 32) >> 4 = 2 and puts every section-1
        // record outside the sphere (33 > 32): the centre
        // record wins instead, so the early stop is bound
        // to the radius, not to the section alone.
        assert_eq!(
            find_first_poi(center, 32, |x, z| {
                if (x, z) == (0, 0) {
                    listed.to_vec()
                } else {
                    Vec::new()
                }
            }),
            Some([8, 64, 8])
        );
    }

    #[test]
    fn out_of_section_and_far_edge_records_refuse_without_hiding_the_bell() {
        // The scan refuses records outside the in-sphere
        // section range on the section alone, and
        // `in_sphere` refuses an own record's x/z gap past
        // `radius` on its square alone (no explicit gap
        // compare). Neither refusal may admit, contest or
        // hide a bell. Centre y 64, radius 48: sections
        // 1..=7 can hold an in-sphere record.
        let center = [8, 64, 8];
        // Deep (section 0) and high (section 8) bells in
        // the centre chunk do not hide the next chunk's.
        let bells = [[8, 15, 8], [8, 128, 8], [8, 64, 20]];
        assert_eq!(
            find_first_poi(center, 48, |x, z| bells_in(&bells, x, z)),
            Some([8, 64, 20])
        );
        // The boundary sections themselves can win at
        // exactly `radius`; one block past them cannot,
        // and an in-range section past the sphere (y 127,
        // section 7) is still refused by the sphere test.
        for bell in [[8, 16, 8], [8, 112, 8]] {
            assert_eq!(
                find_first_poi(center, 48, |x, z| bells_in(&[bell], x, z)),
                Some(bell),
                "boundary section {bell:?}"
            );
        }
        for bell in [[8, 15, 8], [8, 128, 8], [8, 127, 8]] {
            assert_eq!(
                find_first_poi(center, 48, |x, z| bells_in(&[bell], x, z)),
                None,
                "past sphere {bell:?}"
            );
        }
        // Far edge of a queried chunk: gap `radius + 15`
        // on x (chunk x = 3 from centre x = 0) and on z
        // (chunk z = 3 from centre z = 0, its `dz2`
        // charged in full) refuses on the square alone,
        // and the exact-`radius` bell beside it in the
        // same chunk still wins.
        let bells = [[63, 64, 8], [48, 64, 8]];
        assert_eq!(
            find_first_poi([0, 64, 8], 48, |x, z| bells_in(&bells, x, z)),
            Some([48, 64, 8])
        );
        assert_eq!(
            find_first_poi([0, 64, 8], 48, |x, z| bells_in(&bells[..1], x, z)),
            None
        );
        let bells = [[8, 64, 63], [8, 64, 48]];
        assert_eq!(
            find_first_poi([8, 64, 0], 48, |x, z| bells_in(&bells, x, z)),
            Some([8, 64, 48])
        );
        assert_eq!(
            find_first_poi([8, 64, 0], 48, |x, z| bells_in(&bells[..1], x, z)),
            None
        );
        // Out-of-range records interleaved with a contested
        // lowest section neither contest it nor enter its
        // `HashSet`: the pair's hash order still decides.
        let listed = [[8, 0, 8], [8, 31, 8], [9, 31, 8], [8, 128, 8]];
        let pair = [[8, 31, 8], [9, 31, 8]];
        assert_eq!(
            find_first_poi(center, 48, |x, z| {
                if (x, z) == (0, 0) {
                    listed.to_vec()
                } else {
                    Vec::new()
                }
            }),
            Some(hash_set_order(&pair)[0])
        );
        // The section range follows the radius: at 17 the
        // sections are 2..=5, so y 47/81 win at exactly
        // the radius and y 31/96 are out of range.
        for bell in [[8, 47, 8], [8, 81, 8]] {
            assert_eq!(
                find_first_poi(center, 17, |x, z| bells_in(&[bell], x, z)),
                Some(bell),
                "radius 17 boundary {bell:?}"
            );
        }
        for bell in [[8, 31, 8], [8, 96, 8]] {
            assert_eq!(
                find_first_poi(center, 17, |x, z| bells_in(&[bell], x, z)),
                None,
                "radius 17 out of range {bell:?}"
            );
        }
    }

    #[test]
    fn per_tick_hot_path_keeps_its_exact_sequence_over_four_cycles() {
        // `mob_event_enabled`, `due` (through
        // `tick_attempt`) and `save_pair` are `#[inline]`
        // for the per-tick cross-crate caller; inlining
        // must not move a single tick of the sequence the
        // caller polls: the gate table whole, four daily
        // attempts at the escalating chance under a roll
        // that always fails, and a persist owed exactly
        // at each 1200-tick check — never between checks,
        // and with the escalated chance already in the
        // pair on the attempt tick itself.
        for (events, trader, expected) in [
            (None, None, true),
            (None, Some("true"), true),
            (None, Some("false"), false),
            (Some("true"), None, true),
            (Some("true"), Some("true"), true),
            (Some("true"), Some("false"), false),
            (Some("false"), None, false),
            (Some("false"), Some("true"), false),
            (Some("false"), Some("false"), false),
        ] {
            assert_eq!(
                mob_event_enabled(events, trader),
                expected,
                "events {events:?} trader {trader:?}"
            );
        }
        let mut s = Spawner::default();
        s.load_pair(Some((SPAWN_DELAY, MIN_CHANCE)));
        let mut attempts = Vec::new();
        let mut saves = Vec::new();
        for tick in 1..=4 * SPAWN_DELAY {
            if let SpawnAttempt::RollFailed { chance } = s.tick_attempt(99) {
                attempts.push((tick, chance));
            }
            if let Some(pair) = s.save_pair() {
                saves.push((tick, pair));
                s.saved();
            }
        }
        assert_eq!(
            attempts,
            vec![
                (SPAWN_DELAY, 25),
                (2 * SPAWN_DELAY, 50),
                (3 * SPAWN_DELAY, 75),
                (4 * SPAWN_DELAY, 75),
            ]
        );
        // One persist per check interval, the first with
        // one interval already subtracted, the attempt
        // tick's pair carrying the reset delay and the
        // escalated chance, the last at the cap.
        assert_eq!(saves.len(), 80);
        assert_eq!(saves[0], (TICK_DELAY, (SPAWN_DELAY - TICK_DELAY, 25)));
        assert_eq!(saves[19], (SPAWN_DELAY, (SPAWN_DELAY, 50)));
        assert_eq!(saves[79], (4 * SPAWN_DELAY, (SPAWN_DELAY, 75)));
        assert!(saves.iter().all(|(tick, _)| tick % TICK_DELAY == 0));
        // A passing roll at the cap, persisted and then
        // resolved as spawned: the reset dirties the pair
        // again on its own, exactly once.
        s.load_pair(Some((TICK_DELAY, MAX_CHANCE)));
        for _ in 0..TICK_DELAY - 1 {
            assert_eq!(s.tick_attempt(0), SpawnAttempt::NotDue);
            assert_eq!(s.save_pair(), None);
        }
        assert_eq!(
            s.tick_attempt(0),
            SpawnAttempt::Attempt { chance: MAX_CHANCE }
        );
        assert_eq!(s.save_pair(), Some((SPAWN_DELAY, MAX_CHANCE)));
        s.saved();
        assert_eq!(s.save_pair(), None);
        assert!(s.resolve_attempt(SpawnResult::Spawned));
        assert_eq!(s.save_pair(), Some((SPAWN_DELAY, MIN_CHANCE)));
    }
}
