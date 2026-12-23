//! Villager POI / profession / trade / gossip / raid — Bedrock Horizon lane 5.
//!
//! Adapted (not verbatim) from Horizon (LGPL-3.0-or-later, see NOTICE.md):
//! `horizon-world/src/poi.rs` (PoiType table, tickets, validRange, block map),
//! `horizon-client/src/gossip.rs` (GossipType weights/max/decay, container),
//! `horizon-client/src/merchant.rs` + `merchant/offer.rs` (LEVEL_XP, demand,
//! restock timing, special prices), `horizon-client/src/raid.rs` (wave
//! tables, omen, boss-bar health, timeouts). Java-shaped logic harmonized to
//! Bedrock 1.21.50: item/block ids are `minecraft:*` strings, prices clamp
//! 1..=64, reputation discount is positive-only (Bedrock), hero discount
//! 30% + 6.25%/extra level. Std-only and self-contained so the coordinator
//! can wire it with one `pub mod villager;` — this lane touches no other src.
//!
//! BH lane 4 + villager lane: POI classification and merchant price
//! arithmetic call Horizon through `crate::horizon_adapter`
//! (`horizon_poi_for_block`, `modified_cost_count` — vendored
//! `horizon-world`/`horizon-core`, live today); `PoiManager::is_village`
//! and `find_first_poi_fallback` call vendored `horizon-gameplay`
//! (`village_siege::is_village`, `wandering_trader::find_first_poi`)
//! directly in every build; gossip storage/tables delegate to the
//! verbatim-copied `horizon_client_lib::gossip`; profession identity /
//! requested items read the live `ResolvedProfessions::vanilla()` table
//! `horizon-gameplay` itself uses. The bottom section is the
//! `horizon_gameplay` adapter boundary for villagers/trade/POI
//! (`villagers::*`, `wandering_trader::*`, `village_siege::*` direct
//! call sites, cfg-gated like `entities.rs`; see that section's header
//! for honest status). Level/xp/trade-unlock arithmetic is NOT
//! local either: `horizon_gameplay::villager_level` is its one
//! canonical owner, re-exported at the trade section below.
//! Still adapted/Bedrock-boundary, NOT direct
//! Horizon: profession workstation/variant/sound tables,
//! trade demand/restock clock (no merchant module in
//! `horizon-gameplay`), raid wave tables (Bedrock: no bonus wave /
//! enchant odds, BH123), POI ticket registry, birth free-bed scan,
//! and the fallback spawner/siege state mirrors. Wave 2: the
//! direct adapter's spawner/siege state is a carryable
//! `DirectVillagerState` (load/save pair + per-tick attempt
//! contract, so it can live across passes instead of being
//! rebuilt fresh), and the Bedrock raid/trade details BH122-124
//! are pure rules below (cure discount, raid trigger/boss-bar
//! boxes, 30 s raid-omen window, hero = raider killers only,
//! loss bad-omen). None of that is phone-verified.
//!
//! LIVE vs ADOPTION-READY (grep 2026-12-16, corrected — the
//! previous "zero production callers" label was stale):
//! * Trader clock LIVE: server.rs holds ONE
//!   `DirectVillagerState` (default `bedrock_horizon_gameplay`
//!   build), `load_spawner_pair` once, `tick_attempt(roll)` per
//!   overworld tick, `resolve_attempt` on placement,
//!   `spawner_save_pair`/`spawner_saved` persisted; the fallback
//!   `TraderSpawnerState` is idle in that build and is the live
//!   clock only in the opt-out build (never both ticked).
//! * Siege wired, spawning included, but OFF BY DEFAULT
//!   (EXBY option A, decided 2026-12-18; the earlier
//!   "decision owed / live by default" text is superseded):
//!   server.rs `tick_village_siege` (default build, called
//!   per tick) drives the night decision on its held
//!   `DirectVillagerState` (midnight 1-in-10 roll, day /
//!   mob-spawning-off clear) AND spawns 20 zombies 2 ticks
//!   apart near the first non-spectator player standing in
//!   a village (POI registry `is_village`) — but only when
//!   the `village-siege` server.properties opt-in is true
//!   (`VillageSiegeConfig::opt_in` fed by
//!   `Config::village_siege_enabled`, default false, live
//!   on /reload; while off no siege roll is consumed and a
//!   running siege is cleared). This is Java/Horizon
//!   behaviour: Bedrock vanilla has no zombie siege at
//!   all, so never claim it as vanilla or count it toward
//!   vanilla %.
//! * POI registry LIVE: server.rs owns `poi: [PoiManager; 3]`,
//!   `register_block` on block change, `register`+`claim` on
//!   materialise/spawn, `release_all` on mob removal, and
//!   (wave 4/5 refresh) every eviction/release/refused-claim
//!   return is now resolved there (`clear_poi_eviction`
//!   clears bed/workstation/bell + resets unlocked
//!   professions + rebroadcasts). The whole POI mutation
//!   surface is `#[must_use]`: `PoiEviction`/`PoiRelease`
//!   (`.discard()` is the only explicit opt-out),
//!   `PoiManager::claim`/`release`, `PoiRecord::claim`/
//!   `release`, and the atomic acquires
//!   (`acquire_nearest_free`/`acquire_nearest_job`/
//!   `claim_free_birth_bed`, `None` = nothing claimed).
//!   `iter`/`claims_of`/`acquire_*` remain adoption-ready
//!   (no live caller; entities AI still scans blocks, and
//!   the registry is re-derived, not persisted/re-claimed
//!   on load — POI read side is still split).
//! * BH122-124 rules still have ZERO production callers:
//!   `cure_discount_plan`/`apply_cure_discount`,
//!   `RaidOmenWindow`/`raid_omen_on_village_entry`,
//!   `Raid::victory_plan`/`loss_plan`,
//!   `TraderState::execute_detailed`, `trader_despawn_ticks`.
//!   The runtime-id production boundary + exact server/entities
//!   hooks owed are documented at `cure_discount_plan_runtime`
//!   (below `RaidLossPlan`). Live cure/raid behaviour today is
//!   entities.rs/server.rs inline logic, NOT these rules — do
//!   not claim BH122-124 from this file alone. None of this is
//!   phone-verified.
//! * Hero gifts (BH124) + trader drink (BH126), modelled
//!   pure from Horizon brain/trader (`GiveGiftToHero`:
//!   baby/unemployed/profession loot tables, 600 initial
//!   cooldown counting hero-visible ticks only, 100-tick
//!   attempt, throw after >20 ticks within block-dist²<25,
//!   600+roll(6001) cooldown on any stop; `DrinkItem`:
//!   dark+visible potion / bright+invisible milk, fixed-time
//!   dimensions never, 32-tick use, 3600-tick invisibility
//!   or milk clears ALL effects): `Profession::
//!   hero_gift_loot_table{,_for_id}`, `HeroGiftState`,
//!   `TraderDrinkState`. Hero gifts also have the live
//!   runtime surface below `HeroGiftState`:
//!   `HeroGiftRegistry` (per-villager states by runtime id,
//!   save/load, prune), `hero_gift_nearest_hero` (nearest
//!   VISIBLE player must be the hero), weighted
//!   `hero_gift_loot_entries` + `roll_hero_gift{,_for_id}`,
//!   and `HeroGiftRuntimeAction` Approach/Throw plans with
//!   target/speed/origin/velocity/pickup-delay ready to
//!   spawn. Trader drink likewise has
//!   `TraderDrinkRegistry` (per-trader states by runtime
//!   id, save/load, prune, duplicate/phantom/dead/wrong-
//!   kind guards, held-item-loss cancel) with bundled
//!   `TraderDrinkRuntimeAction` plans. Adoption-ready,
//!   ZERO production callers — entities/server still never
//!   throw hero gifts or make the trader drink, so neither
//!   is live; exact owed hooks are documented at each
//!   registry.
//! * Trade/POI/skin caller audit (2026-12-16 refresh; this
//!   lane owns only this file, so owed hooks are named, not
//!   faked — the previous "hero 0 / POI scan not live" text
//!   was stale):
//!   - TRADE: Hero pricing is LIVE server-side: server.rs
//!     `hero_discount` reads `effect_level(
//!     "hero_of_the_village")` once per interaction into
//!     `HeroDiscount`, `trade_peek` reprices every offer via
//!     `bedrock_trade_price` (min-1 hero reduction, level
//!     clamped V, corrupt inputs sanitised), and
//!     `execute_trade_for` charges that same peeked price —
//!     peek and charge share the one read. Entities'
//!     `price_with_hero` still exists underneath (hero 0 in
//!     `trade_ui_data`/`execute_trade`); the server reprice
//!     is what the player sees/pays. Restock still runs
//!     entities' day-counter `restock(day)` (no 2400-tick
//!     second-restock spacing, no new-day demand catch-up,
//!     no linked-bed gate); `TraderState::
//!     should_restock_bedrock` remains the owed swap.
//!   - POI: registry write side live (above), and entities'
//!     `villager_poi_scan` now runs `plan_poi_scan` live —
//!     48 ring, true 3D scoring, bed head/foot neighbour
//!     exclusion, bell 32-ticket cap, locked/employed
//!     same-profession re-claim, `record_claims` folded back
//!     per villager. Remaining split: candidate collection
//!     is still dy+-3 (a workstation/bed 4+ blocks above or
//!     below is never offered to the planner, whose sphere
//!     is the full 48), and the registry acquire side
//!     (`acquire_poi_set`/`claims_of` re-sync, persistence)
//!     still has no production caller — the block scan and
//!     the registry can still disagree. Owed: widen the
//!     entities candidate dy range (or feed candidates from
//!     the registry), then make one side authoritative.
//! * Food/meet (gaps3): fallback now carries Horizon
//!   `Ext::food_level`/`last_gossip_time`, the registry
//!   food table (bread 4, carrot/potato/beetroot 1, apple
//!   0), `eat_and_digest`, excess/wants thresholds (24/12),
//!   `take_half_stack`, the 1200-tick gossip gate, and
//!   meet-time food/wheat/wares sharing (thrown stacks land
//!   as drops at the giver's feet — toss motion is entity
//!   work); birth digests the partner only on success.
//!   Adoption-ready like the rest of the fallback: live
//!   villagers run entities.rs/Horizon state, not this
//!   actor, until the integrator wires it.
//!   - SKINS: profession VARIANT table triplicated
//!     (entities `PROFESSIONS`, packets
//!     `villager_profession_variant`, here `bedrock_variant` —
//!     values agree today, permutation-tested below), and the
//!     entities/packets id parses use `rsplit(':')`, so a
//!     foreign `other:farmer` skins/trades as vanilla farmer
//!     there while `Profession::from_id` rejects it. Owed:
//!     both delegate to `Profession::skin_variant_for_id`
//!     (namespace-strict, `unemployed`=0, wandering_trader /
//!     unknown = None). Biome MARK_VARIANT + SKIN_ID + tier
//!     badge live in packets/entities and are not duplicated
//!     here.
use std::collections::BTreeMap;

// Local array spelling, gated crate-private: single owner is
// `horizon_core::position::BlockPos`; deletion is integrator rewiring.
pub(crate) type BlockPos = [i32; 3];
pub type Uuid = [i32; 4];

fn dist_sqr(a: BlockPos, b: BlockPos) -> i64 {
    // i128: an i32-extreme difference squares past i64::MAX.
    let total: i128 = (0..3)
        .map(|i| (i128::from(a[i]) - i128::from(b[i])).pow(2)).sum();
    total.min(i128::from(i64::MAX)) as i64
}

/// Unit direction `from -> to` scaled by `speed`, overflow-safe:
/// finite-but-huge endpoints (corrupt/restored positions near
/// `f64::MAX`) overflow the naive delta/length to `inf`, and
/// `inf / inf` emitted a NaN velocity for the caller to spawn.
/// Scaling both endpoints by their largest component first
/// keeps every intermediate in `-2..=2`. Non-finite input or
/// `from == to` yields zero velocity. Callers sanitise first
/// if they want a fallback position instead.
fn throw_velocity(from: [f64; 3], to: [f64; 3], speed: f64)
    -> [f64; 3]
{
    let scale = from.iter().chain(to.iter())
        .fold(0.0f64, |m, c| m.max(c.abs()));
    if scale == 0.0 || !scale.is_finite() || !speed.is_finite() {
        return [0.0; 3];
    }
    let d = [to[0] / scale - from[0] / scale,
             to[1] / scale - from[1] / scale,
             to[2] / scale - from[2] / scale];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len == 0.0 { return [0.0; 3]; }
    [d[0] / len * speed, d[1] / len * speed, d[2] / len * speed]
}

// ============================== POI ==============================

/// Vanilla point-of-interest identity (Horizon `PoiType`, registration order).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PoiType {
    Armorer, Butcher, Cartographer, Cleric, Farmer, Fisherman, Fletcher,
    Leatherworker, Librarian, Mason, Shepherd, Toolsmith, Weaponsmith,
    Meeting, Home, Beehive, BeeNest, NetherPortal, Lodestone, TestInstance,
    LightningRod,
}
impl PoiType {
    pub const ALL: [Self; 21] = [
        Self::Armorer, Self::Butcher, Self::Cartographer, Self::Cleric,
        Self::Farmer, Self::Fisherman, Self::Fletcher, Self::Leatherworker,
        Self::Librarian, Self::Mason, Self::Shepherd, Self::Toolsmith,
        Self::Weaponsmith, Self::Meeting, Self::Home, Self::Beehive,
        Self::BeeNest, Self::NetherPortal, Self::Lodestone, Self::TestInstance,
        Self::LightningRod,
    ];
    /// The vendored Horizon POI type this Bedrock type maps to
    /// (registration order is identical; see `horizon_world::poi`).
    pub fn horizon(self) -> horizon_world::poi::PoiType {
        use horizon_world::poi::PoiType as H;
        match self {
            Self::Armorer => H::Armorer,
            Self::Butcher => H::Butcher,
            Self::Cartographer => H::Cartographer,
            Self::Cleric => H::Cleric,
            Self::Farmer => H::Farmer,
            Self::Fisherman => H::Fisherman,
            Self::Fletcher => H::Fletcher,
            Self::Leatherworker => H::Leatherworker,
            Self::Librarian => H::Librarian,
            Self::Mason => H::Mason,
            Self::Shepherd => H::Shepherd,
            Self::Toolsmith => H::Toolsmith,
            Self::Weaponsmith => H::Weaponsmith,
            Self::Meeting => H::Meeting,
            Self::Home => H::Home,
            Self::Beehive => H::Beehive,
            Self::BeeNest => H::BeeNest,
            Self::NetherPortal => H::NetherPortal,
            Self::Lodestone => H::Lodestone,
            Self::TestInstance => H::TestInstance,
            Self::LightningRod => H::LightningRod,
        }
    }
    /// Bedrock type for a Horizon POI type (inverse of [`Self::horizon`]).
    pub fn from_horizon(poi: horizon_world::poi::PoiType) -> Self {
        // Direct match, not a scan of `ALL` calling `horizon()`
        // per entry: `poi_for_block` runs this for every
        // candidate cell of a POI scan, so the old form paid up
        // to 21 match evaluations per block. Exhaustiveness is
        // the same guarantee the old `expect` asserted — a new
        // Horizon variant now fails to compile here instead of
        // panicking at runtime.
        use horizon_world::poi::PoiType as H;
        match poi {
            H::Armorer => Self::Armorer,
            H::Butcher => Self::Butcher,
            H::Cartographer => Self::Cartographer,
            H::Cleric => Self::Cleric,
            H::Farmer => Self::Farmer,
            H::Fisherman => Self::Fisherman,
            H::Fletcher => Self::Fletcher,
            H::Leatherworker => Self::Leatherworker,
            H::Librarian => Self::Librarian,
            H::Mason => Self::Mason,
            H::Shepherd => Self::Shepherd,
            H::Toolsmith => Self::Toolsmith,
            H::Weaponsmith => Self::Weaponsmith,
            H::Meeting => Self::Meeting,
            H::Home => Self::Home,
            H::Beehive => Self::Beehive,
            H::BeeNest => Self::BeeNest,
            H::NetherPortal => Self::NetherPortal,
            H::Lodestone => Self::Lodestone,
            H::TestInstance => Self::TestInstance,
            H::LightningRod => Self::LightningRod,
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        horizon_world::poi::PoiType::from_id(id).map(Self::from_horizon)
    }
    pub fn id(self) -> &'static str {
        self.horizon().id()
    }
    pub fn is_job(self) -> bool { self.horizon().is_job() }
    pub fn job_index(self) -> Option<usize> { self.horizon().job_index() }
    /// `PoiType.maxTickets`: bell gathers 32, non-village POIs unclaimable.
    pub fn max_tickets(self) -> usize { self.horizon().max_tickets() }
    /// `PoiType.validRange`.
    pub fn valid_range(self) -> i32 { self.horizon().valid_range() }
    pub fn profession(self) -> Option<Profession> {
        // Direct match, not a scan of `Profession::ALL`
        // calling `p.poi()` per entry: `job_claim` runs
        // this for every job-site candidate of an
        // acquire/scan pass, and each `poi()` re-ran
        // Horizon's block classification
        // (`poi_for_block` on the workstation id), so one
        // candidate paid up to 13 classifications just to
        // learn its own profession. The 13 job POIs share
        // their profession's name; every other POI grants
        // none. Drift guard: the regression test below
        // round-trips every job POI through
        // `Profession::poi()` (still classification-based),
        // so a Horizon workstation reclassification fails
        // there instead of silently diverging here.
        match self {
            Self::Armorer => Some(Profession::Armorer),
            Self::Butcher => Some(Profession::Butcher),
            Self::Cartographer => Some(Profession::Cartographer),
            Self::Cleric => Some(Profession::Cleric),
            Self::Farmer => Some(Profession::Farmer),
            Self::Fisherman => Some(Profession::Fisherman),
            Self::Fletcher => Some(Profession::Fletcher),
            Self::Leatherworker => Some(Profession::Leatherworker),
            Self::Librarian => Some(Profession::Librarian),
            Self::Mason => Some(Profession::Mason),
            Self::Shepherd => Some(Profession::Shepherd),
            Self::Toolsmith => Some(Profession::Toolsmith),
            Self::Weaponsmith => Some(Profession::Weaponsmith),
            Self::Meeting | Self::Home | Self::Beehive
            | Self::BeeNest | Self::NetherPortal
            | Self::Lodestone | Self::TestInstance
            | Self::LightningRod => None,
        }
    }
}

/// POI type of a block id (`bed_head` = caller checked bed head part, as
/// Horizon checks `part=head`; Bedrock beds are one block + direction).
/// Classification is Horizon's `poi::vanilla_poi` direct call on a
/// synthesized block state; Bedrock aliases are resolved first
/// (`portal` -> nether portal, generic `bed` -> a Java bed id, since
/// Bedrock carries bed colour in aux/meta, not in the block name).
pub fn poi_for_block(block: &str, bed_head: bool) -> Option<PoiType> {
    // BH lane 4: direct Horizon POI classification via the adapter
    // (`horizon_world::poi::vanilla_poi` on a synthesized block state,
    // Bedrock `portal`/`bed` aliases resolved there) instead of a
    // second copy of that alias logic in this file.
    crate::horizon_adapter::horizon_poi_for_block(block, bed_head)
        .map(PoiType::from_horizon)
}

/// One registered POI with its ticket holders (villager entity ids).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoiRecord {
    pub pos: BlockPos,
    pub kind: PoiType,
    pub holders: Vec<u64>,
}
impl PoiRecord {
    /// Distinct real holders: `holders` is a public,
    /// restored field, so a corrupt record can carry
    /// holder 0 (never a mob, see [`poi_holder_id`]) and
    /// the same villager twice. Neither is a second
    /// ticket: counting raw rows let a phantom bed read
    /// as claimed forever (no removal ever releases
    /// holder 0) and 32 copies of one villager fill a
    /// bell. Every count/read below goes through this;
    /// `holders()` stays the raw restored rows.
    fn distinct_holders(&self) -> Vec<u64> {
        let mut seen: Vec<u64> = Vec::new();
        for holder in &self.holders {
            if *holder != 0 && !seen.contains(holder) {
                seen.push(*holder);
            }
        }
        seen
    }
    /// Distinct real holders, counted only up to `cap`
    /// and without allocating: `has_free_ticket` runs
    /// per record inside every nearest/acquire scan, so
    /// building the distinct vec there taxed each
    /// candidate POI with a heap allocation (and the
    /// full dedup) just to answer "any ticket left".
    /// A holder is a duplicate iff it appears in the
    /// rows before it, so the count is exact below
    /// `cap` and stops at `cap`.
    fn distinct_holder_count_capped(&self, cap: usize) -> usize {
        let mut count = 0;
        for (i, holder) in self.holders.iter().enumerate() {
            if *holder == 0
                || self.holders[..i].contains(holder)
            {
                continue;
            }
            count += 1;
            if count >= cap { return count; }
        }
        count
    }
    pub fn free_tickets(&self) -> usize {
        let max = self.kind.max_tickets();
        // Capped at `max`: past that the answer is 0
        // either way (`saturating_sub` before).
        max.saturating_sub(
            self.distinct_holder_count_capped(max))
    }
    pub fn has_free_ticket(&self) -> bool {
        let max = self.kind.max_tickets();
        self.distinct_holder_count_capped(max) < max
    }
    /// Same `#[must_use]` contract as [`PoiManager::claim`]:
    /// a refused ticket the caller ignores leaves the villager
    /// believing it holds a bed/job site it does not.
    #[must_use = "a refused POI ticket claim must not be ignored"]
    pub fn claim(&mut self, villager: u64) -> bool {
        // Holder 0 is never a mob (see `poi_holder_id`: the
        // server's spawn-failure id): a ticket held by nobody
        // would leak the bed/job site forever, since no mob
        // removal ever releases holder 0.
        if villager == 0 { return false; }
        // Self-heal a restored record first: phantom /
        // duplicate rows are dropped, so the claim below
        // (and every later raw `holders` read) sees only
        // real tickets. A refused claim still leaves the
        // record sanitised, never worse.
        self.holders = self.distinct_holders();
        if self.holders.contains(&villager) { return true; }
        // Rows are distinct real holders now, so the
        // length IS the ticket count; `has_free_ticket`
        // would recount the same rows.
        if self.holders.len() >= self.kind.max_tickets() {
            return false;
        }
        self.holders.push(villager);
        true
    }
    #[must_use = "check whether the POI ticket was actually held"]
    pub fn release(&mut self, villager: u64) -> bool {
        let before = self.holders.len();
        self.holders.retain(|h| *h != villager);
        self.holders.len() != before
    }
    /// Still valid: holder within `valid_range` (chebyshev, vanilla
    /// `PoiRecord.isValid` uses the section/pos distance check).
    pub fn holder_in_range(&self, at: BlockPos) -> bool {
        let r = i64::from(self.kind.valid_range());
        (0..3).all(|i| (i64::from(at[i]) - i64::from(self.pos[i])).abs() <= r)
    }
}

/// POI registry: register/remove on block change, nearest-free search
/// (AcquirePoi radius 48), village test for raids/golem summoning.
#[derive(Clone, Debug, Default)]
pub struct PoiManager {
    records: BTreeMap<BlockPos, PoiRecord>,
}
pub const POI_SEARCH_RADIUS: i32 = 48;

/// Server runtime id (`i64`) -> POI holder id (`u64`), checked
/// (POI spec section 2.2): non-positive ids are rejected, never
/// wrapped. A `None` here is a caller bug to log.
pub fn poi_holder_id(runtime_id: i64) -> Option<u64> {
    u64::try_from(runtime_id).ok().filter(|id| *id != 0)
}
/// POI holder id -> server runtime id, checked inverse of
/// [`poi_holder_id`] (holders past `i64::MAX` have no runtime
/// id and must not wrap negative).
pub fn poi_runtime_id(holder: u64) -> Option<i64> {
    i64::try_from(holder).ok().filter(|id| *id > 0)
}

/// Holders evicted by a POI register/remove (POI spec 3.1).
/// `#[must_use]`: the server must clear exactly these
/// villagers' bed/workstation/bell cache fields (and reset
/// unlocked professions on job-site loss) — silently dropping
/// the vec was the old bug, so discarding this is a compiler
/// warning. The only sanctioned ignore is the explicit,
/// greppable [`Self::discard`] (e.g. a test, or a caller that
/// re-derives every field from `claims_of` in the same pass).
#[must_use = "evicted POI holders must have their bed/workstation/bell fields cleared; call .discard() only if re-deriving them"]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PoiEviction {
    holders: Vec<u64>,
}
impl PoiEviction {
    pub fn holders(&self) -> &[u64] { &self.holders }
    pub fn is_empty(&self) -> bool { self.holders.is_empty() }
    pub fn len(&self) -> usize { self.holders.len() }
    pub fn into_holders(self) -> Vec<u64> { self.holders }
    /// Explicitly ignore the eviction (see type docs).
    pub fn discard(self) {}
}
impl PartialEq<Vec<u64>> for PoiEviction {
    fn eq(&self, other: &Vec<u64>) -> bool { &self.holders == other }
}
impl From<Vec<u64>> for PoiEviction {
    fn from(holders: Vec<u64>) -> Self {
        // Evicted rows come from a restored record: holder
        // 0 has no fields to clear (the server resolver
        // would log it as a caller bug) and a duplicated
        // holder must be cleared once, not once per row.
        // Holders past `i64::MAX` are kept: the resolver
        // logs those, they are not silently dropped here.
        let mut seen: Vec<u64> = Vec::new();
        for holder in holders {
            if holder != 0 && !seen.contains(&holder) {
                seen.push(holder);
            }
        }
        Self { holders: seen }
    }
}

/// Tickets released by [`PoiManager::release_all`], same
/// `#[must_use]` contract as [`PoiEviction`]: clear the
/// matching per-villager fields, or `.discard()` explicitly
/// (mob removal, where the fields die with the mob, is the
/// legitimate discard — but it must say so).
#[must_use = "released POI tickets must have their per-villager fields cleared; call .discard() only if the fields die with the mob"]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PoiRelease {
    released: Vec<(BlockPos, PoiType)>,
}
impl PoiRelease {
    pub fn released(&self) -> &[(BlockPos, PoiType)] { &self.released }
    pub fn is_empty(&self) -> bool { self.released.is_empty() }
    pub fn len(&self) -> usize { self.released.len() }
    pub fn into_released(self) -> Vec<(BlockPos, PoiType)> {
        self.released
    }
    /// Explicitly ignore the release (see type docs).
    pub fn discard(self) {}
}
impl PartialEq<Vec<(BlockPos, PoiType)>> for PoiRelease {
    fn eq(&self, other: &Vec<(BlockPos, PoiType)>) -> bool {
        &self.released == other
    }
}

/// Distinct-holder counter for the claimed-count reads:
/// linear `seen` scan while small (the golem gate caps
/// at 3, so no hash allocation on that path), hash
/// mirror past [`REGISTRY_LINEAR_ID_LIMIT`] so the
/// uncapped public counts stop being quadratic in
/// distinct holders — a large village / restored
/// registry taxed every `claimed_count(_near)` call
/// O(H^2) holder comparisons. Membership only; the
/// count is the vec length, so results are unchanged
/// (phantom holder 0 never counts, duplicates once).
struct DistinctHolders {
    seen: Vec<u64>,
    set: Option<std::collections::HashSet<u64>>,
}
impl DistinctHolders {
    fn new() -> Self { Self { seen: Vec::new(), set: None } }
    /// Count `holder` if real and not already counted;
    /// `true` when it was newly counted.
    fn insert(&mut self, holder: u64) -> bool {
        if holder == 0 { return false; }
        let fresh = match &mut self.set {
            Some(set) => set.insert(holder),
            None => !self.seen.contains(&holder),
        };
        if !fresh { return false; }
        self.seen.push(holder);
        if self.set.is_none()
            && self.seen.len() > REGISTRY_LINEAR_ID_LIMIT
        {
            self.set =
                Some(self.seen.iter().copied().collect());
        }
        true
    }
    fn len(&self) -> usize { self.seen.len() }
}

impl PoiManager {
    pub fn new() -> Self { Self::default() }
    pub fn len(&self) -> usize { self.records.len() }
    pub fn is_empty(&self) -> bool { self.records.is_empty() }
    pub fn get(&self, pos: BlockPos) -> Option<&PoiRecord> { self.records.get(&pos) }
    /// Every record, position order (BTreeMap) — persistence /
    /// debug / chunk-scan re-derivation (POI spec section 3.1).
    pub fn iter(&self) -> impl Iterator<Item = &PoiRecord> {
        self.records.values()
    }
    /// Records whose block lies in chunk `(cx, cz)`, position
    /// order — the `find_first_poi_fallback` closure and the
    /// server chunk-load scan read through this, never the
    /// private map.
    pub fn records_in_chunk(&self, cx: i32, cz: i32)
        -> Vec<&PoiRecord>
    {
        // Range-prune on x instead of scanning the whole
        // registry: `find_first_poi_fallback` calls this once
        // per chunk Horizon probes (radius 48 = dozens of
        // chunks), so a full scan made one trader POI search
        // O(chunks * every POI in the world). The BTree key
        // starts with x, so the chunk's x-slab is one range;
        // only the z test remains per record in that slab.
        // A chunk whose x range leaves i32 block coords
        // (`cx` past +/-2^27) holds no record by construction.
        let Some(x0) = cx.checked_mul(16) else {
            return Vec::new();
        };
        self.records
            .range([x0, i32::MIN, i32::MIN]
                   ..=[x0 + 15, i32::MAX, i32::MAX])
            .map(|(_, r)| r)
            .filter(|r| (r.pos[2] >> 4) == cz)
            .collect()
    }
    /// Records that can lie within `radius` of `from`,
    /// position order: the x-slab of the BTree key (same
    /// prune as [`Self::records_in_chunk`]). Every radius
    /// search below used to scan the whole world registry
    /// per villager per pass, so a village far away taxed
    /// every AcquirePoi/golem check here; a record with
    /// `|dx| > radius` cannot satisfy `dist_sqr <= radius^2`,
    /// so the slab is exact, and the callers' distance
    /// filter still decides. Saturating bounds: a radius
    /// or centre at the i32 extremes widens to the whole
    /// slab instead of overflowing. Callers reject a
    /// negative radius before calling.
    fn records_within_x(&self, from: BlockPos, radius: i32)
        -> impl Iterator<Item = &PoiRecord>
    {
        self.records
            .range([from[0].saturating_sub(radius),
                    i32::MIN, i32::MIN]
                   ..=[from[0].saturating_add(radius),
                       i32::MAX, i32::MAX])
            .map(|(_, r)| r)
    }
    /// Raw ticket rows at `pos` (empty slice: no record /
    /// none). Restored rows may carry phantom/duplicate
    /// holders until the next `claim` sanitises them;
    /// counts and village/golem reads already ignore
    /// those, `contains(&id)` with a nonzero id is safe.
    pub fn holders(&self, pos: BlockPos) -> &[u64] {
        self.records.get(&pos).map_or(&[], |r| &r.holders)
    }
    /// Every `(pos, kind)` ticket `villager` holds, position
    /// order — the field re-sync read (POI spec invariant 2:
    /// registry wins, per-villager bed/workstation/bell fields
    /// are a cache of this).
    pub fn claims_of(&self, villager: u64)
        -> Vec<(BlockPos, PoiType)>
    {
        // Holder 0 is never a villager: restored phantom
        // rows are not its claims (`release_all(0)` stays
        // the explicit cleanup for them).
        if villager == 0 { return Vec::new(); }
        self.records.values()
            .filter(|r| r.holders.contains(&villager))
            .map(|r| (r.pos, r.kind))
            .collect()
    }
    /// Block placed/changed: (re)register; same kind keeps
    /// holders and evicts nobody. A kind change drops the old
    /// holders and RETURNS them (POI spec section 3.1: the
    /// server must clear exactly those villagers' fields /
    /// reset unlocked professions — silently dropping them was
    /// the old behaviour). Empty = common case.
    pub fn register(&mut self, pos: BlockPos, kind: PoiType)
        -> PoiEviction
    {
        match self.records.get(&pos) {
            Some(r) if r.kind == kind => PoiEviction::default(),
            _ => PoiEviction::from(
                self.records.insert(pos, PoiRecord {
                    pos, kind, holders: Vec::new() })
                    .map_or_else(Vec::new, |old| old.holders)),
        }
    }
    /// Materialise-boundary conversion (POI spec section 2.2):
    /// `structures::PoiKind::horizon()` in, canonical runtime
    /// type registered; evicted holders as [`Self::register`].
    pub fn register_horizon(&mut self, pos: BlockPos,
                            kind: horizon_world::poi::PoiType)
        -> PoiEviction
    {
        self.register(pos, PoiType::from_horizon(kind))
    }
    /// Single block-mutation funnel (POI spec section 4.1):
    /// reclassify the live cell; a non-POI block removes the
    /// record. Returns evicted holders either way.
    pub fn register_block(&mut self, pos: BlockPos, block: &str,
                          bed_head: bool) -> PoiEviction
    {
        match poi_for_block(block, bed_head) {
            Some(kind) => self.register(pos, kind),
            None => self.remove(pos),
        }
    }
    /// Drop the record at `pos`; returns its evicted holders
    /// (empty if there was no record).
    pub fn remove(&mut self, pos: BlockPos) -> PoiEviction {
        PoiEviction::from(self.records.remove(&pos)
            .map_or_else(Vec::new, |old| old.holders))
    }
    /// Claim a ticket; false = no record / no free ticket.
    /// `#[must_use]`: a refused claim the caller ignores leaves
    /// the villager believing it holds a bed/job site it does
    /// not (the spawn-claim site owed exactly this check).
    #[must_use = "a refused POI claim must not be ignored"]
    pub fn claim(&mut self, pos: BlockPos, villager: u64) -> bool {
        self.records.get_mut(&pos).is_some_and(|r| r.claim(villager))
    }
    #[must_use = "check whether the POI ticket was actually held"]
    pub fn release(&mut self, pos: BlockPos, villager: u64) -> bool {
        self.records.get_mut(&pos).is_some_and(|r| r.release(villager))
    }
    /// Death/despawn/dimension-change release (POI spec
    /// section 4.2): drop every ticket `villager` holds and
    /// return the `(pos, kind)` pairs released, position
    /// order, so the caller can clear the matching fields.
    pub fn release_all(&mut self, villager: u64) -> PoiRelease {
        let mut released = Vec::new();
        for r in self.records.values_mut() {
            if r.release(villager) { released.push((r.pos, r.kind)); }
        }
        PoiRelease { released }
    }
    /// Acquire pass (POI spec section 4.3), atomic: nearest
    /// free `kind` within `radius` claimed for `villager` in
    /// one step, so two villagers in one server pass can never
    /// both believe they hold a 1-ticket POI. A ticket the
    /// villager already holds of this kind is returned as-is
    /// (no second bed/job site). `None` = nothing free in
    /// radius; nothing was claimed.
    #[must_use = "None means no POI was claimed; do not set bed/job fields"]
    pub fn acquire_nearest_free(&mut self, from: BlockPos,
                                kind: PoiType, radius: i32,
                                villager: u64) -> Option<BlockPos>
    {
        if radius < 0 || villager == 0 { return None; }
        if let Some(pos) = self.claimed_by(villager, kind) {
            return Some(pos);
        }
        let pos = self.nearest_free(from, kind, radius)?;
        self.claim(pos, villager).then_some(pos)
    }
    /// Unemployed-villager job acquire: nearest free job site
    /// of ANY of the 13 job types within `radius`, claimed
    /// atomically; returns `(pos, kind)` so the caller sets
    /// the profession from `kind.profession()`. Path-
    /// reachability filtering is the spec's named follow-up,
    /// not done here. Already holding a job site returns it.
    /// UNFILTERED: no profession/lock/baby assignment rule —
    /// production callers use [`Self::acquire_job_for`], or a
    /// locked farmer could be handed a lectern and switch
    /// profession by walking past it.
    #[must_use = "None means no job site was claimed; do not set profession"]
    pub fn acquire_nearest_job(&mut self, from: BlockPos,
                               radius: i32, villager: u64)
        -> Option<(BlockPos, PoiType)>
    {
        if radius < 0 || villager == 0 { return None; }
        if let Some(held) = self.claimed_job(villager) {
            return Some(held);
        }
        let r2 = i64::from(radius).pow(2);
        let best = self.records_within_x(from, radius)
            .filter(|r| r.kind.is_job() && r.has_free_ticket())
            .map(|r| (dist_sqr(from, r.pos), r.pos, r.kind))
            .filter(|(d, _, _)| *d <= r2)
            .min();
        let (_, pos, kind) = best?;
        self.claim(pos, villager).then_some((pos, kind))
    }
    /// Assignment-filtered job acquire: like
    /// [`Self::acquire_nearest_job`] but only sites
    /// [`Profession::job_claim`] allows for this villager —
    /// unemployed-unlocked takes any job site, an employed
    /// villager (locked or not) re-claims only its own
    /// profession's site (the locked-replacement case), baby
    /// / nitwit / locked-unemployed claim nothing. Returns
    /// `(pos, profession)`; the profession is the assignment
    /// result, never re-derived by the caller. Already
    /// holding a job site returns it only if the assignment
    /// rule still allows that kind — a mismatched held site
    /// (corrupt cache) claims no second site and returns
    /// `None` for the caller to re-sync via `claims_of`.
    #[must_use = "None means no job site was claimed; do not set profession"]
    pub fn acquire_job_for(&mut self, from: BlockPos,
                           radius: i32, villager: u64,
                           current: Profession, locked: bool,
                           baby: bool)
        -> Option<(BlockPos, Profession)>
    {
        if radius < 0 || villager == 0 { return None; }
        if let Some((pos, kind)) = self.claimed_job(villager) {
            return Profession::job_claim(
                current, locked, baby, kind)
                .map(|prof| (pos, prof));
        }
        let r2 = i64::from(radius).pow(2);
        let best = self.records_within_x(from, radius)
            .filter(|r| r.kind.is_job() && r.has_free_ticket())
            .filter_map(|r| Profession::job_claim(
                current, locked, baby, r.kind)
                .map(|prof| (dist_sqr(from, r.pos), r.pos, prof)))
            .filter(|(d, _, _)| *d <= r2)
            .min_by_key(|(d, pos, _)| (*d, *pos));
        let (_, pos, prof) = best?;
        self.claim(pos, villager).then_some((pos, prof))
    }
    /// One villager's whole AcquirePoi pass against the
    /// registry, atomic per ticket: job site through
    /// [`Self::acquire_job_for`] (locked re-claim included),
    /// bed = nearest free Home head (1 ticket, so head/foot
    /// double-claim is impossible here), bell = nearest
    /// Meeting with a free ticket (32 cap enforced by the
    /// record). All within [`POI_SEARCH_RADIUS`], true 3D
    /// distance. `needs.has_*` skips that slot (caller cache
    /// already filled; re-sync it from `claims_of` first if
    /// it may be stale). A slot the registry already holds
    /// for this villager is returned as-is, never doubled.
    #[must_use = "apply the plan's bed/workstation/bell fields; None slots claimed nothing"]
    pub fn acquire_poi_set(&mut self, from: BlockPos,
                           villager: u64, needs: PoiScanNeeds)
        -> PoiScanPlan
    {
        if villager == 0 { return PoiScanPlan::default(); }
        PoiScanPlan {
            workstation: needs.seeking_job().then(|| {
                self.acquire_job_for(
                    from, POI_SEARCH_RADIUS, villager,
                    needs.profession, needs.locked, needs.baby)
            }).flatten(),
            bed: (!needs.has_bed).then(|| {
                self.acquire_nearest_free(
                    from, PoiType::Home,
                    POI_SEARCH_RADIUS, villager)
            }).flatten(),
            bell: (!needs.has_bell).then(|| {
                self.acquire_nearest_free(
                    from, PoiType::Meeting,
                    POI_SEARCH_RADIUS, villager)
            }).flatten(),
        }
    }
    pub fn claimed_by(&self, villager: u64, kind: PoiType) -> Option<BlockPos> {
        if villager == 0 { return None; }
        self.records.values()
            .find(|r| r.kind == kind && r.holders.contains(&villager))
            .map(|r| r.pos)
    }
    /// The job site `villager` already holds, if any:
    /// ONE registry pass. Both job acquires used to loop
    /// the 13 job kinds calling `claimed_by` each, i.e.
    /// up to 13 whole-registry scans per villager per
    /// AcquirePoi pass before the actual nearest search.
    /// Winner rule is unchanged: earliest kind in
    /// `PoiType::ALL` order first (kind priority beats
    /// position), then lowest position within that kind
    /// (BTree order, ties keep the first seen).
    fn claimed_job(&self, villager: u64)
        -> Option<(BlockPos, PoiType)>
    {
        if villager == 0 { return None; }
        let mut best: Option<(usize, BlockPos, PoiType)> = None;
        for r in self.records.values() {
            if !r.kind.is_job()
                || !r.holders.contains(&villager)
            {
                continue;
            }
            // Rank only for matched rows (a villager's
            // own tickets), never per record scanned.
            let rank = PoiType::ALL.iter()
                .position(|k| *k == r.kind)
                .unwrap_or(usize::MAX);
            if best.map_or(true, |(br, _, _)| rank < br) {
                best = Some((rank, r.pos, r.kind));
                // Rank 0 at the lowest position of its
                // kind cannot be beaten.
                if rank == 0 { break; }
            }
        }
        best.map(|(_, pos, kind)| (pos, kind))
    }
    /// Nearest POI of `kind` with a free ticket within radius (48 default).
    pub fn nearest_free(&self, from: BlockPos, kind: PoiType, radius: i32)
        -> Option<BlockPos> {
        if radius < 0 { return None; }
        let r2 = i64::from(radius).pow(2);
        self.records_within_x(from, radius)
            .filter(|r| r.kind == kind && r.has_free_ticket())
            .map(|r| (dist_sqr(from, r.pos), r.pos))
            .filter(|(d, _)| *d <= r2)
            // Position tie-break (lowest), like every other
            // nearest search here: `min_by_key` on distance
            // alone returns the LAST equally-near record, so
            // two beds equidistant from a villager resolved
            // to the higher position here but the lower one
            // in `plan_poi_scan`/`free_home_beds` — the
            // registry and the block scan could claim
            // different beds for the same villager.
            .min_by_key(|(d, p)| (*d, *p))
            .map(|(_, p)| p)
    }
    pub fn count(&self, kind: PoiType) -> usize {
        self.records.values().filter(|r| r.kind == kind).count()
    }
    /// Distinct real holders of `kind` (not raw ticket
    /// rows): one villager restored onto three beds, or
    /// duplicated on one, is one claimed villager — the
    /// golem gates below need three villagers, and raw
    /// row sums let a single (or phantom) holder pass.
    pub fn claimed_count(&self, kind: PoiType) -> usize {
        let mut seen = DistinctHolders::new();
        for r in self.records.values().filter(|r| r.kind == kind) {
            // Raw rows + the global dedup is the same
            // distinct count, without a distinct-vec
            // allocation per record.
            for holder in &r.holders {
                seen.insert(*holder);
            }
        }
        seen.len()
    }
    /// Distinct real holders of `kind` within `radius` of
    /// `center` (the manager may span the whole world;
    /// village gates must not count beds in a different
    /// village, nor one villager's beds three times).
    pub fn claimed_count_near(&self, kind: PoiType, center: BlockPos,
                              radius: i32) -> usize {
        self.claimed_count_near_capped(
            kind, center, radius, usize::MAX)
    }
    /// [`Self::claimed_count_near`] counted only up to
    /// `cap`: threshold callers (the golem gate needs
    /// just 3) stop at the cap instead of deduping
    /// every holder in the radius, so a large village
    /// does not tax every gate check for a count
    /// nobody reads past the threshold; past the
    /// linear limit the dedup hashes (see
    /// [`DistinctHolders`]), so the uncapped form is
    /// not quadratic either. Exact below `cap`, `cap`
    /// itself once reached.
    fn claimed_count_near_capped(&self, kind: PoiType,
                                 center: BlockPos,
                                 radius: i32, cap: usize)
        -> usize
    {
        if radius < 0 || cap == 0 { return 0; }
        let r2 = i64::from(radius).pow(2);
        let mut seen = DistinctHolders::new();
        for r in self.records_within_x(center, radius).filter(|r| {
            r.kind == kind && dist_sqr(center, r.pos) <= r2
        }) {
            for holder in &r.holders {
                if seen.insert(*holder)
                    && seen.len() >= cap
                {
                    return seen.len();
                }
            }
        }
        seen.len()
    }
    /// Sections near `center` holding a meeting point or a
    /// claimed bed — the village centres Horizon's
    /// `is_village` tests against. Only the neighbouring
    /// sections can pass its Chebyshev-<=1 section rule
    /// (see [`Self::is_village`]), so only those are
    /// collected: this used to hash every meeting point /
    /// claimed bed in the whole world registry (allocating
    /// a distinct-holders vec per bed) on every call, and
    /// the siege tick / golem gate call it per tick, so a
    /// distant village taxed every check here. A record
    /// one section over is at most 31 blocks away on x
    /// (centre at one edge of its section, record at the
    /// far edge of the next), so the x-slab prune is
    /// exact and the section filter decides the rest;
    /// passing Horizon the subset cannot change its
    /// verdict.
    fn village_centers_near(&self, center: BlockPos)
        -> std::collections::HashSet<horizon_core::position::SectionPos>
    {
        let section = center.map(|c| c.div_euclid(16));
        self.records_within_x(center, 31)
            .filter(|r| (r.kind == PoiType::Meeting
                // A bed held only by phantom holder 0 is
                // not a claimed bed and makes no village
                // (any real holder, no distinct-vec alloc).
                || (r.kind == PoiType::Home
                    && r.holders.iter().any(|h| *h != 0)))
                && (0..3).all(|i| {
                    (i64::from(r.pos[i].div_euclid(16))
                        - i64::from(section[i])).abs() <= 1
                }))
            .map(|r| horizon_core::position::BlockPos::new(r.pos[0], r.pos[1], r.pos[2]).section())
            .collect()
    }
    /// Village for raid/golem purposes: `ServerLevel.isVillage` —
    /// `center`'s section within one section (Chebyshev, all axes)
    /// of a section holding a meeting point or a claimed bed.
    /// This is NOT a 64/96-block radius (that is the raid bounds).
    pub fn is_village(&self, center: BlockPos) -> bool {
        // Live vendored Horizon (`ServerLevel.isVillage`, section
        // rule), same call the direct adapter makes — fallback and
        // direct cannot disagree.
        horizon_gameplay::village_siege::is_village(
            &self.village_centers_near(center),
            horizon_core::position::BlockPos::new(center[0], center[1], center[2]))
    }
    /// Iron-golem summon gate: >=3 villagers who slept / panicked recently
    /// is caller state; here: at least 3 claimed beds + a meeting point.
    /// Registered POIs of `kind` within `radius` of `center`
    /// (claimed or not — a meeting point counts by existing).
    pub fn count_near(&self, kind: PoiType, center: BlockPos,
                      radius: i32) -> usize {
        if radius < 0 { return 0; }
        let r2 = i64::from(radius).pow(2);
        self.records_within_x(center, radius)
            .filter(|r| r.kind == kind
                && dist_sqr(center, r.pos) <= r2)
            .count()
    }
    /// Existence form of [`Self::count_near`]: stops at
    /// the first match instead of counting the whole
    /// radius (the golem gate only asks "a bell?").
    fn has_near(&self, kind: PoiType, center: BlockPos,
                radius: i32) -> bool {
        if radius < 0 { return false; }
        let r2 = i64::from(radius).pow(2);
        self.records_within_x(center, radius)
            .any(|r| r.kind == kind
                && dist_sqr(center, r.pos) <= r2)
    }
    pub fn golem_summon_ready(&self, center: BlockPos) -> bool {
        // Doc above promises a meeting point too: `is_village`
        // alone can pass on claimed beds with no bell at all.
        // Threshold forms only: capped at 3 sleepers and
        // first-bell existence, never the full counts.
        self.is_village(center)
            && self.claimed_count_near_capped(
                PoiType::Home, center, 64, 3) >= 3
            && self.has_near(PoiType::Meeting, center, 64)
    }
}

// ======================= Birth free-bed / POI scan =======================
//
// Vanilla `VillagerMakeLove` may only give birth when an *extra* bed
// POI is free for the child (the parents' own claimed beds do not
// count); Horizon expresses that as `villager_birth(.., child:
// Some((bed, variant)))` and spawns nothing for `child: None` (the
// partner still eats). LIVE (wave 5 refresh): entities'
// `villager_birth_bed` runs this scan on the Bedrock breeding
// path (claimed + reserved beds excluded, 48-radius name-only
// bed scan, `BirthBedScan::default()`); no free extra bed =
// no birth and no food/cooldown spent. Horizon's
// `villager_birth` through the adapter still does not run.
// The scan is pure logic over caller-supplied positions — no
// world, entity, or RNG access — so entities hooks it
// without a registry. The contract it implements, per
// dimension, for each willing adult pair in breeding range:
//   1. `claimed`: every live villager's `VillagerState.bed` in that
//      dimension (parents included), plus each bed already reserved
//      for a baby earlier in the same pass (step 4).
//   2. `candidates`: bed cells found by the caller's block scan
//      (`BlockAccess::block_name(..) == "minecraft:bed"`, the same
//      name-only scan `villager_poi_scan` already runs; widen its
//      16-block ring or reuse a POI snapshot so beds up to
//      `POI_SEARCH_RADIUS` (48) from the parent are covered).
//      Name-only scans cannot tell head from foot (Bedrock carries
//      that in aux data), hence the default neighbour exclusion
//      below; a caller with true head positions (a `PoiManager`)
//      uses `BirthBedScan::poi_heads()` / `claim_free_birth_bed`.
//   3. `let Some(bed) = pick_free_birth_bed(&candidates, &claimed,
//      parent_block_pos, BirthBedScan::default()) else { skip birth
//      this pass }` — do NOT call `adapter.birth(.., None)`: Horizon
//      eats the partner's food and spawns nothing. No free bed also
//      means no food/cooldown spend on the Bedrock path.
//   4. On `Some(bed)`: push `bed` into `claimed` immediately (two
//      pairs in one pass must not pick the same bed), then
//      `adapter.birth(&mut dummy, parent, partner,
//      Some((bed, None)))`, and record `bed` as the spawned baby's
//      `VillagerState.bed` on sync-back — otherwise the next pass
//      sees the bed as free again and double-books it. (Live
//      entities path reserves via `reserved_birth_bed` and the
//      baby claims it in `villager_poi_scan`; the adapter
//      `birth` form above remains the Horizon-side variant.)

/// How [`free_birth_beds`] treats its candidate list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BirthBedScan {
    /// Search radius from the parent, inclusive (vanilla AcquirePoi
    /// / make-love bed search: 48). Negative finds nothing.
    pub radius: i32,
    /// Drop candidates horizontally adjacent to a claimed bed.
    /// For name-only Bedrock scans (`minecraft:bed`, head/foot in
    /// aux data) this stops the foot half of a claimed bed being
    /// picked as the baby's "free" bed. It also drops a genuinely
    /// separate bed whose head touches a claimed bed — the safe
    /// direction (a missed birth, never a stolen bed). Callers
    /// supplying true POI head positions turn it off.
    pub exclude_claimed_neighbours: bool,
}
impl Default for BirthBedScan {
    /// Name-only block scan (the entities hook above).
    fn default() -> Self {
        Self { radius: POI_SEARCH_RADIUS,
               exclude_claimed_neighbours: true }
    }
}
impl BirthBedScan {
    /// Candidates are known bed-head POI positions: adjacency to a
    /// claimed bed is a real neighbouring bed, keep it.
    pub fn poi_heads() -> Self {
        Self { radius: POI_SEARCH_RADIUS,
               exclude_claimed_neighbours: false }
    }
}

fn horizontally_adjacent(a: BlockPos, b: BlockPos) -> bool {
    a[1] == b[1]
        && (i64::from(a[0]) - i64::from(b[0])).abs()
            + (i64::from(a[2]) - i64::from(b[2])).abs() == 1
}

/// Every bed a newborn could claim, nearest first: candidates
/// within `scan.radius` of `from` (inclusive, squared distance, so
/// a bed exactly 48 away counts and a diagonal at 48/48 does not),
/// minus claimed beds (and, per `scan`, their horizontal
/// neighbours), deduplicated. Ties break by position, so the order
/// is deterministic regardless of candidate scan order.
fn birth_bed_candidates<'a>(candidates: &'a [BlockPos],
                            claimed: &'a [BlockPos],
                            from: BlockPos, scan: BirthBedScan)
    -> impl Iterator<Item = (i64, BlockPos)> + 'a
{
    // Distance first: a candidate outside the radius never
    // pays the claimed/neighbour scans (each linear in
    // `claimed`), which the old filter order ran for every
    // candidate in a wider-than-radius scan. Filters commute,
    // so the surviving set is unchanged. Negative radius:
    // `r2` is still positive, so gate on the radius itself.
    let r2 = i64::from(scan.radius).pow(2);
    candidates.iter().copied()
        .map(move |p| (dist_sqr(from, p), p))
        .filter(move |(d, _)| scan.radius >= 0 && *d <= r2)
        .filter(move |(_, p)| !claimed.contains(p))
        .filter(move |(_, p)| !scan.exclude_claimed_neighbours
            || !claimed.iter().any(|c| horizontally_adjacent(*p, *c)))
}

pub fn free_birth_beds(candidates: &[BlockPos], claimed: &[BlockPos],
                       from: BlockPos, scan: BirthBedScan)
    -> Vec<BlockPos>
{
    let mut beds: Vec<(i64, BlockPos)> =
        birth_bed_candidates(candidates, claimed, from, scan).collect();
    beds.sort();
    beds.dedup_by(|a, b| a.1 == b.1);
    beds.into_iter().map(|(_, p)| p).collect()
}

/// The bed a birth should claim: nearest entry of
/// [`free_birth_beds`], or `None` when no extra bed is free —
/// the caller must then not give birth (see the hook above).
pub fn pick_free_birth_bed(candidates: &[BlockPos],
                           claimed: &[BlockPos], from: BlockPos,
                           scan: BirthBedScan) -> Option<BlockPos>
{
    // Min over the same candidate stream instead of
    // collecting + sorting every free bed to keep one:
    // O(candidates), no allocation. `(distance, pos)` order
    // is the sort order of `free_birth_beds`, so the pick is
    // exactly its first entry (duplicates cannot change a min).
    birth_bed_candidates(candidates, claimed, from, scan)
        .min().map(|(_, p)| p)
}

impl PoiManager {
    /// Registered Home POIs with a free ticket within `radius` of
    /// `from`, nearest first (position tie-break) — the registry
    /// form of [`free_birth_beds`]; records are head positions, so
    /// no neighbour exclusion applies.
    pub fn free_home_beds(&self, from: BlockPos, radius: i32)
        -> Vec<BlockPos>
    {
        if radius < 0 { return Vec::new(); }
        let r2 = i64::from(radius).pow(2);
        let mut beds: Vec<(i64, BlockPos)> =
            self.records_within_x(from, radius)
            .filter(|r| r.kind == PoiType::Home && r.has_free_ticket())
            .map(|r| (dist_sqr(from, r.pos), r.pos))
            .filter(|(d, _)| *d <= r2)
            .collect();
        beds.sort();
        beds.into_iter().map(|(_, p)| p).collect()
    }
    /// Scan + claim in one step for a newborn: nearest free Home
    /// POI within [`POI_SEARCH_RADIUS`], claimed for `child_id`
    /// before returning, so a second birth in the same pass picks
    /// a different bed. A stale ticket already held under
    /// `child_id` never counts as the claim (that bed is skipped,
    /// the next free bed is tried). `None` = no extra bed: no
    /// birth, and nothing was claimed.
    #[must_use = "None means no free bed: no birth, nothing claimed"]
    pub fn claim_free_birth_bed(&mut self, from: BlockPos,
                                child_id: u64) -> Option<BlockPos>
    {
        if child_id == 0 { return None; }
        for bed in self.free_home_beds(from, POI_SEARCH_RADIUS) {
            if self.get(bed)
                .is_some_and(|r| r.holders.contains(&child_id))
            {
                continue;
            }
            if self.claim(bed, child_id) { return Some(bed); }
        }
        None
    }
}

// ======================= POI scan plan (name-only) =======================
//
// Drop-in decision for entities' `villager_poi_scan` block
// scan (see header audit): the caller still walks blocks, but
// every claim rule lives here, pure over caller-supplied
// candidates/claimed sets like the birth-bed scan above.
// Fixes vs the live inline scan: radius is vanilla
// AcquirePoi 48 with true 3D scoring (not a 16-ring scored
// dx/dz only), a bed candidate horizontally adjacent to a
// claimed bed is the other half of that bed, never a second
// claim (name-only `minecraft:bed` cannot tell head from
// foot), bells stop at the 32-ticket Meeting cap, and a
// villager with a profession — locked included — re-claims
// a same-profession workstation instead of only
// unemployed-unlocked villagers seeking a job site.
// Caller contract, per dimension and pass:
//   1. candidates: `(pos, block_name)` cells from a scan
//      covering `POI_SEARCH_RADIUS` around the villager
//      (the planner re-checks the 48 sphere in 3D, so a
//      wider scan is safe; a narrower one just finds less).
//   2. claimed_workstations / claimed_beds: other live
//      villagers' workstation / bed (+ newborn-reserved
//      beds) in that dimension; bell_claim_counts: holders
//      per bell pos (duplicate entries sum — the safe
//      direction for the cap).
//   3. Apply the plan, then `record_claims` into those same
//      sets before planning the next villager, or two
//      villagers planned from one snapshot pick the same
//      bed/workstation (the registry form,
//      `PoiManager::acquire_poi_set`, needs no such step).

/// What one villager still needs from a POI scan pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoiScanNeeds {
    pub profession: Profession,
    /// Profession locked by trading (kept on job-site loss).
    pub locked: bool,
    pub baby: bool,
    pub has_workstation: bool,
    pub has_bed: bool,
    pub has_bell: bool,
}
impl PoiScanNeeds {
    /// May seek a job site this pass: adult, no workstation
    /// held, and the assignment rule could grant something
    /// (unemployed-unlocked, or employed re-claiming its own
    /// kind). Nitwit / locked-unemployed never seek.
    pub fn seeking_job(self) -> bool {
        !self.baby && !self.has_workstation && match self.profession {
            Profession::None => !self.locked,
            Profession::Nitwit => false,
            _ => true,
        }
    }
    pub fn needs_any(self) -> bool {
        self.seeking_job() || !self.has_bed || !self.has_bell
    }
}

/// One villager's POI claims from a scan pass. `None` slot =
/// nothing claimable in radius for that slot; set no field.
#[must_use = "apply the plan's bed/workstation/bell fields; None slots claimed nothing"]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PoiScanPlan {
    /// `(pos, profession)` — profession comes from
    /// `Profession::job_claim`, set exactly this.
    pub workstation: Option<(BlockPos, Profession)>,
    pub bed: Option<BlockPos>,
    pub bell: Option<BlockPos>,
}
impl PoiScanPlan {
    pub fn is_empty(self) -> bool {
        self.workstation.is_none() && self.bed.is_none()
            && self.bell.is_none()
    }
    /// Fold this plan into the caller's claimed sets so the
    /// next villager planned in the same pass cannot pick
    /// the same workstation/bed or overfill the bell.
    pub fn record_claims(
        self, claimed_workstations: &mut Vec<BlockPos>,
        claimed_beds: &mut Vec<BlockPos>,
        bell_claim_counts: &mut Vec<(BlockPos, usize)>)
    {
        if let Some((pos, _)) = self.workstation {
            claimed_workstations.push(pos);
        }
        if let Some(pos) = self.bed { claimed_beds.push(pos); }
        if let Some(pos) = self.bell {
            match bell_claim_counts.iter_mut()
                .find(|(p, _)| *p == pos)
            {
                Some((_, n)) => *n = n.saturating_add(1),
                None => bell_claim_counts.push((pos, 1)),
            }
        }
    }
}

/// Plan one villager's POI claims from name-only block-scan
/// candidates (contract above). Nearest wins per slot by
/// true 3D squared distance within [`POI_SEARCH_RADIUS`]
/// inclusive, position tie-break, so the plan is
/// deterministic regardless of candidate scan order.
/// Classification is Horizon's (`poi_for_block`): foreign or
/// non-POI blocks claim nothing, and only Bedrock's
/// `minecraft:bed` counts as a bed (Java `*_bed` ids never
/// occur in a Bedrock world).
pub fn plan_poi_scan(
    from: BlockPos, needs: PoiScanNeeds,
    candidates: &[(BlockPos, &str)],
    claimed_workstations: &[BlockPos],
    claimed_beds: &[BlockPos],
    bell_claim_counts: &[(BlockPos, usize)])
    -> PoiScanPlan
{
    // Nothing to claim: do not walk (or classify) the
    // caller's whole candidate scan for an empty plan.
    if !needs.needs_any() { return PoiScanPlan::default(); }
    let seeking_job = needs.seeking_job();
    let r2 = i64::from(POI_SEARCH_RADIUS).pow(2);
    let bell_cap = PoiType::Meeting.max_tickets();
    let mut plan = PoiScanPlan::default();
    let mut best_ws: Option<(i64, BlockPos, Profession)> = None;
    let mut best_bed: Option<(i64, BlockPos)> = None;
    let mut best_bell: Option<(i64, BlockPos)> = None;
    for &(pos, name) in candidates {
        // Axis prune before squaring: one axis past the
        // radius already puts the candidate outside the
        // sphere, so the i128 `dist_sqr` (built for
        // i32-extreme positions) is never paid for the
        // far cells of a wider-than-radius scan. Survivors
        // have |axis| <= 48, so their squared distance is
        // exact in i64 and identical to `dist_sqr`.
        let dx = i64::from(pos[0]) - i64::from(from[0]);
        let dy = i64::from(pos[1]) - i64::from(from[1]);
        let dz = i64::from(pos[2]) - i64::from(from[2]);
        let r = i64::from(POI_SEARCH_RADIUS);
        if dx.abs() > r || dy.abs() > r || dz.abs() > r {
            continue;
        }
        let d = dx * dx + dy * dy + dz * dz;
        if d > r2 { continue; }
        if name == "minecraft:bed" {
            // Head/foot: the half next to a claimed bed is
            // that same bed. Dropping a genuinely separate
            // bed touching a claimed one is the safe
            // direction (missed claim, never a stolen bed),
            // same rule as `BirthBedScan::default()`.
            // "Beats the current best" is checked BEFORE
            // the claimed scans (linear in claimed beds):
            // a bed that cannot win never pays them, and a
            // claimed bed that would have won still leaves
            // `best_bed` untouched for the next candidate,
            // so the surviving plan is unchanged.
            if !needs.has_bed
                && best_bed.is_none_or(|b| (d, pos) < b)
                && !claimed_beds.contains(&pos)
                && !claimed_beds.iter()
                    .any(|c| horizontally_adjacent(pos, *c))
            {
                best_bed = Some((d, pos));
            }
            continue;
        }
        // A non-bed candidate can only fill the bell or
        // workstation slot; with both settled, classifying
        // it through Horizon is pure waste.
        if needs.has_bell && !seeking_job { continue; }
        let Some(kind) = poi_for_block(name, false) else {
            continue;
        };
        if kind == PoiType::Meeting {
            // Same best-first order: counting this bell's
            // holders scans every bell row, so a bell that
            // cannot beat the current best never pays it.
            if !needs.has_bell
                && best_bell.is_none_or(|b| (d, pos) < b)
            {
                let holders: usize = bell_claim_counts.iter()
                    .filter(|(p, _)| *p == pos)
                    .map(|(_, n)| *n)
                    .fold(0usize, usize::saturating_add);
                if holders < bell_cap {
                    best_bell = Some((d, pos));
                }
            }
        } else if kind.is_job() && seeking_job
            && best_ws.is_none_or(
                |(bd, bp, _)| (d, pos) < (bd, bp))
            && !claimed_workstations.contains(&pos)
        {
            if let Some(prof) = Profession::job_claim(
                needs.profession, needs.locked, needs.baby, kind)
            {
                best_ws = Some((d, pos, prof));
            }
        }
    }
    plan.workstation = best_ws.map(|(_, pos, prof)| (pos, prof));
    plan.bed = best_bed.map(|(_, pos)| pos);
    plan.bell = best_bell.map(|(_, pos)| pos);
    plan
}

// ============================ Profession ============================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Profession {
    None, Armorer, Butcher, Cartographer, Cleric, Farmer, Fisherman,
    Fletcher, Leatherworker, Librarian, Mason, Nitwit, Shepherd,
    Toolsmith, Weaponsmith,
}
impl Profession {
    pub const ALL: [Self; 15] = [
        Self::None, Self::Armorer, Self::Butcher, Self::Cartographer,
        Self::Cleric, Self::Farmer, Self::Fisherman, Self::Fletcher,
        Self::Leatherworker, Self::Librarian, Self::Mason, Self::Nitwit,
        Self::Shepherd, Self::Toolsmith, Self::Weaponsmith,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Self::None => "none", Self::Armorer => "armorer",
            Self::Butcher => "butcher", Self::Cartographer => "cartographer",
            Self::Cleric => "cleric", Self::Farmer => "farmer",
            Self::Fisherman => "fisherman", Self::Fletcher => "fletcher",
            Self::Leatherworker => "leatherworker",
            Self::Librarian => "librarian", Self::Mason => "mason",
            Self::Nitwit => "nitwit", Self::Shepherd => "shepherd",
            Self::Toolsmith => "toolsmith", Self::Weaponsmith => "weaponsmith",
        }
    }
    /// Index in Horizon's live profession table
    /// (`ResolvedProfessions::vanilla()`, the table
    /// `horizon-gameplay` villagers read; registration order is
    /// identical to `ALL`).
    pub fn horizon_index(self) -> usize {
        Self::ALL.into_iter().position(|p| p == self)
            .expect("every Profession is in ALL")
    }
    /// This profession as Horizon mob state carries it.
    pub fn horizon_state(self)
        -> horizon_client_lib::mobs::villager::ProfessionState
    {
        horizon_client_lib::mobs::villager::ProfessionState::from_index(
            self.horizon_index() as u8)
    }
    /// Bedrock profession for Horizon mob state, if vanilla.
    pub fn from_horizon_state(
        state: &horizon_client_lib::mobs::villager::ProfessionState,
    ) -> Option<Self> {
        state.index().and_then(|i| Self::ALL.get(usize::from(i)).copied())
    }
    pub fn from_id(id: &str) -> Option<Self> {
        // Resolved by Horizon's live table, not a second id list.
        // Only the `minecraft:` namespace (or a bare id) is
        // vanilla: stripping every namespace (`rsplit(':')`)
        // silently turned a foreign `other:farmer` into the
        // vanilla farmer, skin variant and trade table included.
        let short = id.strip_prefix("minecraft:").unwrap_or(id);
        // A second namespace (`minecraft:minecraft:farmer`)
        // is not vanilla either: Horizon's `find` strips
        // `minecraft:` again, so without this guard the
        // double-prefixed id resolved to the vanilla farmer.
        if short.contains(':') { return None; }
        // Bedrock names the jobless profession `unemployed`
        // (packets' skin table maps it to variant 0, same as
        // Java/Horizon `none`); it is not an unknown profession.
        if short == "unemployed" { return Some(Self::None); }
        horizon_professions().find(short)
            .and_then(|i| Self::ALL.get(usize::from(i)).copied())
    }
    /// Bedrock metadata variant (matches entities.rs ProfessionDef table).
    pub fn bedrock_variant(self) -> i32 {
        match self {
            Self::None => 0, Self::Farmer => 1, Self::Fisherman => 2,
            Self::Shepherd => 3, Self::Fletcher => 4, Self::Librarian => 5,
            Self::Cartographer => 6, Self::Cleric => 7, Self::Armorer => 8,
            Self::Weaponsmith => 9, Self::Toolsmith => 10, Self::Butcher => 11,
            Self::Leatherworker => 12, Self::Mason => 13, Self::Nitwit => 14,
        }
    }
    /// Canonical skin VARIANT for a profession id — the one
    /// table packets/entities should delegate to (see header
    /// audit): namespace-strict via [`Self::from_id`], so
    /// `other:farmer` / `wandering_trader` / unknown ids get
    /// NO villager clothing overlay (`None`), while Bedrock
    /// `unemployed` is variant 0.
    pub fn skin_variant_for_id(id: &str) -> Option<i32> {
        Self::from_id(id).map(Self::bedrock_variant)
    }
    /// May this villager take `site` as its job site, and as
    /// what profession (skin variant follows from it)?
    /// Vanilla AcquirePoi assignment: babies and nitwits
    /// never; an unemployed unlocked villager takes any job
    /// site; a villager that already has a profession (locked
    /// by trading or not) may only (re-)claim a site of that
    /// same profession — it never switches profession by
    /// walking past another workstation, and a locked
    /// villager whose workstation was destroyed can claim a
    /// replacement of its own kind. Non-job POIs grant
    /// nothing. The caller still claims the ticket
    /// (`PoiManager::acquire_nearest_job`) — this is only the
    /// assignment rule, so a refused ticket sets no profession.
    pub fn job_claim(current: Profession, locked: bool,
                     baby: bool, site: PoiType)
        -> Option<Profession>
    {
        if baby || current == Self::Nitwit { return None; }
        let granted = site.profession()?;
        match current {
            Self::None if !locked => Some(granted),
            p if p == granted => Some(granted),
            _ => None,
        }
    }
    pub fn workstation(self) -> Option<&'static str> {
        Some(match self {
            Self::Armorer => "minecraft:blast_furnace",
            Self::Butcher => "minecraft:smoker",
            Self::Cartographer => "minecraft:cartography_table",
            Self::Cleric => "minecraft:brewing_stand",
            Self::Farmer => "minecraft:composter",
            Self::Fisherman => "minecraft:barrel",
            Self::Fletcher => "minecraft:fletching_table",
            Self::Leatherworker => "minecraft:cauldron",
            Self::Librarian => "minecraft:lectern",
            Self::Mason => "minecraft:stonecutter",
            Self::Shepherd => "minecraft:loom",
            Self::Toolsmith => "minecraft:smithing_table",
            Self::Weaponsmith => "minecraft:grindstone",
            Self::None | Self::Nitwit => return None,
        })
    }
    pub fn poi(self) -> Option<PoiType> {
        self.workstation().and_then(|b| poi_for_block(b, false))
    }
    pub fn can_trade(self) -> bool { !matches!(self, Self::None | Self::Nitwit) }
    pub fn work_sound(self) -> Option<&'static str> {
        self.can_trade().then(|| match self {
            Self::Armorer => "mob.villager.work_armorer",
            Self::Butcher => "mob.villager.work_butcher",
            Self::Cartographer => "mob.villager.work_cartographer",
            Self::Cleric => "mob.villager.work_cleric",
            Self::Farmer => "mob.villager.work_farmer",
            Self::Fisherman => "mob.villager.work_fisherman",
            Self::Fletcher => "mob.villager.work_fletcher",
            Self::Leatherworker => "mob.villager.work_leatherworker",
            Self::Librarian => "mob.villager.work_librarian",
            Self::Mason => "mob.villager.work_mason",
            Self::Shepherd => "mob.villager.work_shepherd",
            Self::Toolsmith => "mob.villager.work_toolsmith",
            _ => "mob.villager.work_weaponsmith",
        })
    }
    /// Requested items (Horizon `requestedItems`): the live
    /// profession table decides who requests anything (farmer
    /// only in vanilla); the item list is Horizon's own.
    pub fn requested_items(self) -> &'static [&'static str] {
        let requests = horizon_professions()
            .entry(self.horizon_index())
            .is_some_and(|p| !p.requested.is_empty());
        if requests {
            horizon_client_lib::mobs::villager::farmer_items()
        } else { &[] }
    }
    /// Horizon `GiveGiftToHero.getLootTableToThrow` table id
    /// (BH124 profession gifts): a baby always throws the
    /// baby table, unemployed AND nitwit adults throw the
    /// unemployed table, every employed profession its own.
    /// This is Horizon's loot-table id — the caller rolls /
    /// maps it to Bedrock loot, this file invents no items.
    pub fn hero_gift_loot_table(self, baby: bool) -> &'static str {
        if baby {
            return "minecraft:gameplay/hero_of_the_village/baby_gift";
        }
        match self {
            Self::None | Self::Nitwit =>
                "minecraft:gameplay/hero_of_the_village/unemployed_gift",
            Self::Armorer =>
                "minecraft:gameplay/hero_of_the_village/armorer_gift",
            Self::Butcher =>
                "minecraft:gameplay/hero_of_the_village/butcher_gift",
            Self::Cartographer =>
                "minecraft:gameplay/hero_of_the_village/cartographer_gift",
            Self::Cleric =>
                "minecraft:gameplay/hero_of_the_village/cleric_gift",
            Self::Farmer =>
                "minecraft:gameplay/hero_of_the_village/farmer_gift",
            Self::Fisherman =>
                "minecraft:gameplay/hero_of_the_village/fisherman_gift",
            Self::Fletcher =>
                "minecraft:gameplay/hero_of_the_village/fletcher_gift",
            Self::Leatherworker =>
                "minecraft:gameplay/hero_of_the_village/leatherworker_gift",
            Self::Librarian =>
                "minecraft:gameplay/hero_of_the_village/librarian_gift",
            Self::Mason =>
                "minecraft:gameplay/hero_of_the_village/mason_gift",
            Self::Shepherd =>
                "minecraft:gameplay/hero_of_the_village/shepherd_gift",
            Self::Toolsmith =>
                "minecraft:gameplay/hero_of_the_village/toolsmith_gift",
            Self::Weaponsmith =>
                "minecraft:gameplay/hero_of_the_village/weaponsmith_gift",
        }
    }
    /// [`Self::hero_gift_loot_table`] for a stored profession
    /// id, namespace-strict like [`Self::skin_variant_for_id`]:
    /// `wandering_trader`, a foreign `other:farmer`, or an
    /// unknown id throws NO hero gift (`None`) — a trader is
    /// not a villager and must not gift as one. Bedrock
    /// `unemployed` is the unemployed table.
    pub fn hero_gift_loot_table_for_id(id: &str, baby: bool)
        -> Option<&'static str>
    {
        Self::from_id(id).map(|p| p.hero_gift_loot_table(baby))
    }
}

/// Horizon's vanilla profession table, built once (the same
/// `ResolvedProfessions` `horizon-gameplay` reads via stations).
fn horizon_professions()
    -> &'static horizon_client_lib::mobs::villager::ResolvedProfessions
{
    static TABLE: std::sync::OnceLock<
        horizon_client_lib::mobs::villager::ResolvedProfessions> =
        std::sync::OnceLock::new();
    TABLE.get_or_init(
        horizon_client_lib::mobs::villager::ResolvedProfessions::vanilla)
}

/// Level/xp thresholds (`VillagerData.NEXT_LEVEL_XP_THRESHOLDS`,
/// Horizon merchant.rs), trade-unlock gating, trade-xp gain
/// and the player orb xp (`player_trade_xp`) have one
/// canonical owner,
/// `horizon_gameplay::villager_level`; re-exported here so
/// existing `villager::` paths keep resolving to that owner
/// (the local duplicate table/functions were deleted, W28;
/// R38 folds the remaining fully-qualified `trade_unlocked` /
/// `apply_trade_xp` call sites below onto this same re-export,
/// so no second spelling of the owner survives in this file).
pub use horizon_gameplay::villager_level::{
    apply_trade_xp, can_level_up, level_for_xp, max_xp, min_xp,
    player_trade_xp, trade_unlocked, villager_willing_to_breed,
    TradeXpGain, LEVEL_XP,
};
/// Profession lock: once traded (xp>0 or level>1) losing the job site
/// keeps the profession; untraded villagers revert to None.
/// Nitwit is exempt: it never held a job site, so a job-loss
/// pass over it must not turn it unemployed (and thus able
/// to claim a workstation and trade — entities' inline scan
/// already special-cases nitwit exactly this way).
pub fn profession_after_job_loss(p: Profession, xp: i32, level: i32) -> Profession {
    if p == Profession::Nitwit || xp > 0 || level > 1 {
        p
    } else {
        Profession::None
    }
}

// ============================== Trade ==============================

/// Hero of the Village discount as ONE read, threaded
/// through a whole trade interaction: the server reads the
/// player's effect level once (`Player::effect_level`
/// semantics: amplifier+1, 0 = absent), wraps it here, and
/// passes the same value to the price peek (trade UI /
/// can-pay check) and to the charge (`execute_*`), so peek
/// and charge can never disagree if the effect expires or
/// is granted between the two. The level is clamped
/// `0..=5` at construction — Hero caps at V (55% cut); the
/// raid grant already caps the amplifier at 4, but
/// `/effect` can set more, and no caller may over-discount
/// by passing a raw level through. `Default` is hero 0
/// (no discount): existing callers that have no effect
/// read yet keep compiling and keep today's prices by
/// passing `HeroDiscount::default()`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeroDiscount {
    level: i32,
}
impl HeroDiscount {
    /// Wrap one effect-level read (1-based, 0 = none),
    /// clamped to the vanilla `0..=5` range.
    pub fn new(effect_level: i32) -> Self {
        Self { level: effect_level.clamp(0, 5) }
    }
    /// The clamped 1-based level (0 = no hero effect).
    pub fn level(self) -> i32 { self.level }
    /// Horizon amplifier form for `update_special_prices`:
    /// `None` when absent, else level-1 (`0..=4`).
    pub fn amplifier(self) -> Option<i32> {
        (self.level > 0).then_some(self.level - 1)
    }
}

/// One merchant offer (Horizon `MerchantOffer`, Bedrock ids/counts).
#[derive(Clone, Debug, PartialEq)]
pub struct TradeOffer {
    pub level: i32,
    pub buy: &'static str,
    pub buy_count: i32,
    pub buy_b: Option<&'static str>,
    pub buy_b_count: i32,
    pub sell: &'static str,
    pub sell_count: i32,
    pub uses: i32,
    pub max_uses: i32,
    pub villager_xp: i32,
    pub reward_exp: bool,
    pub price_multiplier: f32,
    pub demand: i32,
    pub special_price_diff: i32,
}
impl TradeOffer {
    pub fn new(level: i32, buy: &'static str, buy_count: i32,
               sell: &'static str, sell_count: i32,
               max_uses: i32, villager_xp: i32) -> Self {
        Self { level, buy, buy_count, buy_b: None, buy_b_count: 0, sell,
               sell_count, uses: 0, max_uses, villager_xp, reward_exp: true,
               price_multiplier: if buy == "minecraft:emerald" { 0.05 } else { 0.2 },
               demand: 0, special_price_diff: 0 }
    }
    pub fn out_of_stock(&self) -> bool { self.uses >= self.max_uses }
    /// `getModifiedCostCount`: base + max(0,floor(base*demand*mult))
    /// + special, clamped 1..=max_stack (64 Bedrock trade stacks).
    pub fn modified_cost(&self) -> i32 {
        // Horizon direct call via the adapter
        // (`horizon_core::trading::modified_cost_count`): demand
        // adjustment floored at 0, total clamped 1..=64 (Bedrock
        // trade stack limit).
        // Inputs are pub fields (persisted offers): clamp them
        // into the ranges Horizon's i32 arithmetic cannot wrap
        // in. A Bedrock buy stack is at most 64 and vanilla
        // demand stays far below the clamp, so no legitimate
        // price changes; a corrupt demand/base must saturate
        // at the 64 cap, never wrap to a cheap price. A
        // non-finite/negative multiplier is not a vanilla
        // sensitivity and must not invert the surcharge.
        // `special_price_diff` needs the same clamp: it is a
        // pub field, and `update_special_prices` can drive it
        // to `i32::MIN` from a corrupt reputation (the f32
        // discount saturates to `i32::MAX`, then the hero
        // reduction saturates the subtraction) — Horizon's
        // `base + demand_term + special` then underflows
        // (debug panic / release wrap past the 1 floor).
        // With base <= 64 and the demand term <= 64M (64 *
        // 1M * 1.0), clamping special to +-1B keeps every
        // partial sum inside i32 while no vanilla diff
        // (reputation + hero, magnitude in the hundreds)
        // ever reaches the clamp.
        let multiplier = horizon_core::trading::sane_price_multiplier(
            self.price_multiplier);
        crate::horizon_adapter::modified_cost_count(
            self.buy_count.clamp(0, 64),
            self.demand.clamp(-1_000_000, 1_000_000),
            multiplier,
            self.special_price_diff
                .clamp(-1_000_000_000, 1_000_000_000),
        )
    }
    /// Bedrock price for a player: reputation discount positive-only,
    /// hero 30%+6.25%/extra level (hero_level 1-based, 0 = none).
    /// Raw-level convenience wrapper; trade paths that peek
    /// then charge should thread one [`HeroDiscount`] read
    /// through [`Self::price_with`] instead, so both sides
    /// price from the same read.
    pub fn price_for(&self, reputation: i32, hero_level: i32) -> i32 {
        self.price_with(reputation, HeroDiscount::new(hero_level))
    }
    /// [`Self::price_for`] from an already-read
    /// [`HeroDiscount`] (clamped `0..=5` at construction).
    pub fn price_with(&self, reputation: i32,
                      hero: HeroDiscount) -> i32 {
        let mut o = self.clone();
        o.special_price_diff = 0;
        update_special_prices(std::slice::from_mut(&mut o), reputation,
            hero.amplifier());
        o.modified_cost()
    }
    /// `MerchantOffer.updateDemand` on restock.
    pub fn update_demand(&mut self) {
        // Horizon arithmetic single owner; clamps keep its Java
        // wrapping inside i32 for corrupt persisted fields
        // (vanilla demand/uses stay far below the bound).
        self.demand = horizon_core::trading::updated_demand(
            self.demand.clamp(-1_000_000, 1_000_000),
            self.uses.clamp(-1_000_000, 1_000_000),
            self.max_uses.clamp(-1_000_000, 1_000_000));
    }
    pub fn satisfied_by(&self, a: Option<(&str, i32)>, b: Option<(&str, i32)>,
                        reputation: i32, hero_level: i32) -> bool {
        self.satisfied_by_hero(a, b, reputation,
                               HeroDiscount::new(hero_level))
    }
    /// [`Self::satisfied_by`] from the same [`HeroDiscount`]
    /// read the charge will use — the can-pay peek must not
    /// validate against a different hero level than the
    /// price actually charged.
    pub fn satisfied_by_hero(&self, a: Option<(&str, i32)>,
                             b: Option<(&str, i32)>,
                             reputation: i32,
                             hero: HeroDiscount) -> bool {
        let Some((item, count)) = a else { return false };
        if item != self.buy || count < self.price_with(reputation, hero) {
            return false;
        }
        // Vanilla `satisfiedBy`: an empty second cost is satisfied
        // by anything in the second slot; a zero-count second cost
        // is empty too.
        match (self.buy_b, b) {
            (None, _) => true,
            (Some(_), _) if self.buy_b_count <= 0 => true,
            (Some(want), Some((item, count))) =>
                item == want && count >= self.buy_b_count,
            (Some(_), None) => false,
        }
    }
}

/// `Villager.updateSpecialPrices` (Horizon merchant.rs), Bedrock-clamped:
/// negative reputation does not surcharge on Bedrock.
pub fn update_special_prices(offers: &mut [TradeOffer], reputation: i32,
                             hero_amplifier: Option<i32>) {
    // Horizon arithmetic single owner
    // (`horizon_core::trading::special_price_diff`); Bedrock
    // boundary clamps stay here: negative reputation does not
    // surcharge, hero amplifier 0..=4, buy stack 0..=64, and
    // the same multiplier sanitation as `modified_cost` so a
    // corrupt sensitivity cannot invert the discount. With
    // those bounds Horizon's wrapping subtraction cannot wrap.
    let hero_amplifier = hero_amplifier.map(|a| a.clamp(0, 4));
    for offer in offers {
        offer.special_price_diff =
            horizon_core::trading::special_price_diff(
                offer.buy_count.clamp(0, 64) as u32,
                horizon_core::trading::sane_price_multiplier(
                    offer.price_multiplier),
                reputation.clamp(0, 1_000_000),
                hero_amplifier);
    }
}

/// Production price bridge for entities' offer shape
/// (`buy_count`/`demand`/`price_multiplier: f64`, no
/// `special_price_diff` field): the exact Bedrock price
/// [`TradeOffer::price_with`] computes — demand surcharge,
/// positive-only reputation discount, hero 30%+6.25%/level
/// with vanilla's minimum 1 reduction, clamped 1..=64,
/// corrupt inputs sanitised. Entities'
/// `price_with_hero(reputation, hero_level)` delegates in
/// one line as `bedrock_trade_price(self.buy_count,
/// self.demand, self.price_multiplier, reputation,
/// HeroDiscount::new(hero_level))`; the server threads ONE
/// `HeroDiscount` read through peek and charge (header
/// audit: today both live call sites pass hero 0).
pub fn bedrock_trade_price(buy_count: i32, demand: i32,
                           price_multiplier: f64,
                           reputation: i32,
                           hero: HeroDiscount) -> i32 {
    let mut offer = TradeOffer::new(
        1, "minecraft:emerald", buy_count,
        "minecraft:emerald", 1, 1, 0);
    // f64 -> f32: huge finite values cast to infinity and
    // are sanitised to 0 by `sane_price_multiplier`; values inside
    // f32 range are capped there. Either way no overflow.
    offer.price_multiplier = price_multiplier as f32;
    offer.demand = demand;
    offer.price_with(reputation, hero)
}

/// Trading state + restock clock (Horizon `Trader`): restock at most
/// twice a day, second >=2400 ticks after first, new-day catch-up demand.
#[derive(Clone, Debug, PartialEq)]
pub struct TraderState {
    pub xp: i32,
    pub offers: Vec<TradeOffer>,
    pub last_restock: i64,
    pub restocks_today: i32,
    /// Last day `should_restock` checked; `i64::MIN` = never
    /// checked (the `Default`). Day 0 is a real checked day,
    /// so it must not double as the never-checked sentinel.
    pub check_day: i64,
    /// True until the first `should_restock` check.
    pub unset: bool,
}
impl Default for TraderState {
    fn default() -> Self {
        Self { xp: 0, offers: Vec::new(), last_restock: 0,
               restocks_today: 0, check_day: i64::MIN,
               unset: true }
    }
}
impl TraderState {
    pub fn level(&self) -> i32 { level_for_xp(self.xp) }
    fn update_demand(&mut self) {
        for o in &mut self.offers { o.update_demand(); }
    }
    pub fn restock_is_new_day(&self, game_time: i64, day: i64) -> bool {
        // Saturating: a persisted `last_restock` near i64::MAX
        // must not overflow the comparison (debug panic /
        // release wrap to a spurious new day).
        // `check_day == i64::MIN` is never-checked, not a
        // day: a fresh trader first checked on day 5 gets no
        // missed-restock catch-up, but one checked on day 0
        // must see day 1 as a new day (the old `check_day > 0`
        // guard made day 0 indistinguishable from unchecked
        // and skipped that reset whenever the 12000-tick gap
        // had not also elapsed).
        game_time > self.last_restock.saturating_add(12000)
            || (self.check_day != i64::MIN && day > self.check_day)
    }
    pub fn allowed_to_restock(&self, game_time: i64) -> bool {
        // Exactly 0 is the first restock; a corrupt negative
        // counter is not "first" forever (that allowed
        // unlimited same-day restocks until it counted up).
        self.restocks_today == 0
            || self.restocks_today == 1
                && game_time > self.last_restock.saturating_add(2400)
    }
    pub fn should_restock(&mut self, game_time: i64, day: i64) -> bool {
        let new_day = self.restock_is_new_day(game_time, day);
        self.check_day = day;
        self.unset = false;
        if new_day {
            self.last_restock = game_time;
            // Vanilla catch-up: demand updates for the restocks
            // missed yesterday, computed from the CURRENT uses.
            // Uses are NOT cleared here — `restock()` clears them,
            // and the needs-to-restock check below must still see
            // them or a new day would restock for free (uncounted)
            // with demand plunging by max_uses per missed restock.
            let missed = (2 - self.restocks_today).clamp(0, 2);
            for _ in 0..missed { self.update_demand(); }
            self.restocks_today = 0;
        }
        self.allowed_to_restock(game_time)
            && self.offers.iter().any(|o| o.uses > 0)
    }
    /// Bedrock restock gate (BH121): restock also requires a
    /// linked bed (Horizon/Java has no bed rule — Bedrock boundary
    /// rule, applied before the clock so a bedless day does not
    /// consume the new-day demand catch-up). Workstation presence
    /// stays the caller's gate, as with `should_restock`.
    pub fn should_restock_bedrock(&mut self, game_time: i64, day: i64,
                                  linked_bed: bool) -> bool {
        linked_bed && self.should_restock(game_time, day)
    }
    pub fn restock(&mut self, game_time: i64) {
        self.update_demand();
        for o in &mut self.offers { o.uses = 0; }
        self.last_restock = game_time;
        self.restocks_today = self.restocks_today.saturating_add(1);
    }
    /// The one execute path: returns (villager_xp,
    /// player_orb_xp, gain) or None if out of stock / level
    /// locked. The level transition comes from the canonical
    /// owner's [`TradeXpGain`] instead of being re-derived
    /// here by diffing `level()` before/after (R38): this
    /// state stores only xp, so the level fed to
    /// `apply_trade_xp` is `level_for_xp(self.xp)` in 1..=5
    /// and its `level_after` is exactly the post-trade
    /// `level()` (xp only grows, saturating; corrupt negative
    /// xp stays level 1 on both sides). `orb_roll` is the
    /// caller's uniform draw for the player orb (vanilla
    /// 3..=6, as with this file's other caller rolls); the
    /// orb itself is the canonical owner's
    /// `TradeXpGain::player_xp_willing` (roll clamped
    /// 3..=6, +5 when this gain levelled the villager OR
    /// `willing_to_breed` — the same +5, never stacked, so
    /// a willing trade pays 8..=11; 0 when the offer
    /// rewards no experience) — the old local deterministic
    /// orb formula, which paid no level-up bonus, is
    /// deleted and must not return. `TraderState` itself
    /// carries no food state: the verdict is the caller's
    /// (`VillagerActor::willing_to_breed` over its food
    /// pool on the actor path below).
    fn execute_gain(&mut self, idx: usize, orb_roll: i32,
                    willing_to_breed: bool)
        -> Option<(i32, i32, TradeXpGain)>
    {
        let level = self.level();
        let o = self.offers.get_mut(idx)?;
        // Offer levels are 1..=5: a corrupt level <= 0 must not
        // be visible/executable at novice, and a corrupt
        // negative `uses` must not grant extra trades past
        // `max_uses` (normalize before the stock check).
        if !trade_unlocked(o.level, level) { return None; }
        o.uses = o.uses.max(0);
        if o.out_of_stock() { return None; }
        o.uses = o.uses.saturating_add(1);
        let xp = o.villager_xp.max(0);
        let reward_exp = o.reward_exp;
        let gain = apply_trade_xp(self.xp, level, xp);
        let orb = gain.player_xp_willing(
            orb_roll, reward_exp, willing_to_breed);
        self.xp = gain.xp;
        Some((xp, orb, gain))
    }
    /// Execute trade `idx`: returns (villager_xp, player_orb_xp) or None
    /// if out of stock / level locked. `orb_roll` is the
    /// caller's uniform 3..=6 draw for the player orb (see
    /// `execute_gain`). Caller moves items + gossip.
    /// Assumes NOT willing to breed — `TraderState` has no
    /// food pool; a caller holding one (the actor path)
    /// must use [`Self::execute_detailed_willing`] so a
    /// willing trade pays its 8..=11 orb.
    pub fn execute(&mut self, idx: usize, orb_roll: i32)
        -> Option<(i32, i32)>
    {
        self.execute_gain(idx, orb_roll, false)
            .map(|(xp, orb, _gain)| (xp, orb))
    }
    /// [`Self::execute`] plus the level transition, so the
    /// caller can unlock the new level's offers (and play the
    /// level-up particles/sound) exactly when xp crosses a
    /// `LEVEL_XP` threshold instead of diffing levels itself.
    pub fn execute_detailed(&mut self, idx: usize,
                            orb_roll: i32)
        -> Option<TradeExecution>
    {
        self.execute_detailed_willing(idx, orb_roll, false)
    }
    /// [`Self::execute_detailed`] with the villager's
    /// willing-to-breed verdict
    /// ([`villager_willing_to_breed`] over its food pool,
    /// e.g. [`VillagerActor::willing_to_breed`]): a willing
    /// trade's orb is 8..=11, the +5 never stacking with
    /// the level-up bonus.
    pub fn execute_detailed_willing(&mut self, idx: usize,
                            orb_roll: i32,
                            willing_to_breed: bool)
        -> Option<TradeExecution>
    {
        let (villager_xp, orb_xp, gain) =
            self.execute_gain(idx, orb_roll, willing_to_breed)?;
        Some(TradeExecution { villager_xp, orb_xp,
            level_before: gain.level_before,
            level_after: gain.level_after })
    }
    /// Price peek for offer `idx` (trade UI / can-pay check)
    /// from one [`HeroDiscount`] read. `None` only when the
    /// offer does not exist; stock/level gating stays with
    /// [`Self::execute_priced`], mirroring how the live UI
    /// lists out-of-stock offers with their price.
    pub fn peek_price(&self, idx: usize, reputation: i32,
                      hero: HeroDiscount) -> Option<i32> {
        Some(self.offers.get(idx)?.price_with(reputation, hero))
    }
    /// [`Self::execute_detailed`] plus the charged price,
    /// priced from the SAME [`HeroDiscount`] read the
    /// caller peeked with ([`Self::peek_price`] /
    /// `satisfied_by_hero`): pass one read to both, never
    /// re-read the effect between peek and charge. The
    /// price is taken before `execute` mutates uses, and
    /// `None` (out of stock / level locked / no offer)
    /// charges nothing.
    pub fn execute_priced(&mut self, idx: usize, reputation: i32,
                          hero: HeroDiscount, orb_roll: i32)
        -> Option<PricedTradeExecution>
    {
        let price = self.peek_price(idx, reputation, hero)?;
        let execution = self.execute_detailed(idx, orb_roll)?;
        Some(PricedTradeExecution { price, execution })
    }
    pub fn visible_offers(&self) -> Vec<&TradeOffer> {
        let level = self.level();
        self.offers.iter()
            .filter(|o| trade_unlocked(o.level, level)).collect()
    }
}

/// One executed trade with its level transition
/// ([`TraderState::execute_detailed`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TradeExecution {
    pub villager_xp: i32,
    pub orb_xp: i32,
    pub level_before: i32,
    pub level_after: i32,
}
impl TradeExecution {
    pub fn leveled_up(&self) -> bool {
        self.level_after > self.level_before
    }
}

/// One executed trade with its charged price
/// ([`TraderState::execute_priced`]): `price` is what the
/// caller removes from the player's inventory, priced
/// from the same hero read as the peek.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PricedTradeExecution {
    pub price: i32,
    pub execution: TradeExecution,
}

// ============================== Gossip ==============================
//
// Storage, tables, decay and transfer are LIVE vendored Horizon:
// `horizon_client_lib::gossip` is copied verbatim from Horizon
// `horizon-client/src/gossip.rs` (its header says so) and is the
// same container `horizon-gameplay` villagers carry. The types
// below are only the Bedrock boundary (stable names/ids for
// callers); every rule delegates.

pub const REPUTATION_CHANGE_PER_EVENT: i32 =
    horizon_client_lib::gossip::REPUTATION_CHANGE_PER_EVENT;
pub const REPUTATION_CHANGE_PER_TRADE: i32 =
    horizon_client_lib::gossip::REPUTATION_CHANGE_PER_TRADE;

/// `GossipType` (Horizon gossip.rs), Bedrock boundary enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GossipType {
    MajorNegative, MinorNegative, MinorPositive, MajorPositive, Trading,
}
impl GossipType {
    pub const ALL: [Self; 5] = [
        Self::MajorNegative, Self::MinorNegative, Self::MinorPositive,
        Self::MajorPositive, Self::Trading,
    ];
    /// The vendored Horizon gossip type (same registration order).
    pub fn horizon(self) -> horizon_client_lib::gossip::GossipType {
        use horizon_client_lib::gossip::GossipType as H;
        match self {
            Self::MajorNegative => H::MajorNegative,
            Self::MinorNegative => H::MinorNegative,
            Self::MinorPositive => H::MinorPositive,
            Self::MajorPositive => H::MajorPositive,
            Self::Trading => H::Trading,
        }
    }
    pub fn from_horizon(kind: horizon_client_lib::gossip::GossipType)
        -> Self
    {
        Self::ALL.into_iter().find(|k| k.horizon() == kind)
            .expect("every Horizon GossipType has a Bedrock counterpart")
    }
    pub fn id(self) -> &'static str { self.horizon().id() }
    pub fn from_id(id: &str) -> Option<Self> {
        horizon_client_lib::gossip::GossipType::from_id(id)
            .map(Self::from_horizon)
    }
    pub fn weight(self) -> i32 { self.horizon().weight() }
    pub fn max(self) -> i32 { self.horizon().max() }
    pub fn decay_per_day(self) -> i32 { self.horizon().decay_per_day() }
    pub fn decay_per_transfer(self) -> i32 {
        self.horizon().decay_per_transfer()
    }
}

/// Reputation events -> gossip (vanilla `ReputationEventType` mapping).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReputationEvent {
    VillagerKilled, VillagerHurt, ZombieVillagerCured,
    ZombieVillagerCuredNearby, VillagerTraded, GolemKilled,
}
impl ReputationEvent {
    pub fn gossip(self) -> (GossipType, i32) {
        match self {
            Self::VillagerKilled => (GossipType::MajorNegative, REPUTATION_CHANGE_PER_EVENT),
            Self::VillagerHurt | Self::GolemKilled =>
                (GossipType::MinorNegative, REPUTATION_CHANGE_PER_EVENT),
            Self::ZombieVillagerCured =>
                (GossipType::MajorPositive, REPUTATION_CHANGE_PER_EVENT),
            // Bedrock BH122: villagers near a cure discount too,
            // one gossip step weaker than the cured villager.
            Self::ZombieVillagerCuredNearby =>
                (GossipType::MinorPositive, REPUTATION_CHANGE_PER_EVENT),
            Self::VillagerTraded => (GossipType::Trading, REPUTATION_CHANGE_PER_TRADE),
        }
    }
}

/// `GossipContainer`: per-player values, decay, transfer, reputation
/// — Horizon's container itself, behind the Bedrock boundary types.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gossips {
    inner: horizon_client_lib::gossip::Gossips,
}
impl Gossips {
    pub fn is_empty(&self) -> bool { self.inner.is_empty() }
    pub fn len(&self) -> usize { self.inner.len() }
    pub fn clear(&mut self) { self.inner.clear(); }
    pub fn get(&self, target: Uuid, kind: GossipType) -> i32 {
        self.inner.get(target, kind.horizon())
    }
    pub fn reputation(&self, target: Uuid) -> i32 {
        self.inner.reputation(target)
    }
    pub fn entries(&self) -> Vec<(Uuid, GossipType, i32)> {
        self.inner.entries()
            .map(|(t, k, v)| (t, GossipType::from_horizon(k), v))
            .collect()
    }
    pub fn add(&mut self, target: Uuid, kind: GossipType, amount: i32) {
        self.inner.add(target, kind.horizon(), amount);
    }
    pub fn add_event(&mut self, target: Uuid, event: ReputationEvent) {
        let (kind, amount) = event.gossip();
        self.add(target, kind, amount);
    }
    pub fn remove(&mut self, target: Uuid, kind: GossipType) {
        self.inner.remove(target, kind.horizon());
    }
    /// Daily decay (once per day), Horizon rules.
    pub fn decay(&mut self) { self.inner.decay(); }
    /// Hear gossip from another villager: Horizon's weighted-random
    /// selection + transfer decay. This boundary carries no mob RNG
    /// (the direct path's `villager_meet` uses the mob's), so the
    /// draw is seeded deterministically from the source entries —
    /// same source, same picks; selection/decay rules are
    /// Horizon's either way. Returns entries actually taken in
    /// (a picked entry decayed below the discard threshold is not
    /// a transfer), matching this API's long-standing contract.
    pub fn transfer_from(&mut self, source: &Gossips, max_count: usize) -> usize {
        let before = self.entries();
        let mut seed: i64 = 0x2545_F491_4F6C_DD1D;
        // Seed from the RECEIVER too: seeding from the source
        // alone made every repeat meet with an unchanged
        // source pick the identical entry, so one gossip
        // could be farmed to its cap meet after meet. The
        // receiver's entries change on each take-in, so the
        // next draw differs (still deterministic per state).
        for (target, kind, value) in before.iter().copied()
            .chain(source.entries())
        {
            for part in target {
                seed = seed.wrapping_mul(31).wrapping_add(i64::from(part));
            }
            seed = seed.wrapping_mul(31)
                .wrapping_add(i64::from(value))
                .wrapping_add(kind as i64);
        }
        let mut random = horizon_core::random::LegacyRandom::new(seed);
        self.inner.transfer_from(&source.inner, &mut random, max_count);
        self.entries().into_iter()
            .filter(|(t, k, v)| {
                before.iter().find(|(bt, bk, _)| bt == t && bk == k)
                    .map_or(*v > 0, |(_, _, bv)| v > bv)
            })
            .count()
    }
    /// Iron-golem hostility / price gate helpers.
    pub fn is_hostile_to(&self, target: Uuid) -> bool {
        self.reputation(target) <= -15
    }
}

/// Bedrock cure discount radius (BH122): villagers this close
/// to a cured zombie villager also discount for the curer.
pub const CURE_DISCOUNT_RADIUS: i32 = 16;
/// At most this many nearby villagers get the cure discount.
pub const CURE_DISCOUNT_MAX_NEARBY: usize = 10;

/// Nearby cure-discount targets: nearest villagers within
/// [`CURE_DISCOUNT_RADIUS`] of the cured villager (Euclidean,
/// inclusive), at most [`CURE_DISCOUNT_MAX_NEARBY`], the cured
/// villager itself excluded, duplicate ids kept once (nearest
/// occurrence). Order is nearest-first, ties by id, so the
/// caller and tests see a deterministic set.
pub fn cure_nearby_targets(cured_id: u64, cured: BlockPos,
                           villagers: &[(u64, BlockPos)])
    -> Vec<u64>
{
    let r2 = i64::from(CURE_DISCOUNT_RADIUS).pow(2);
    let mut near: Vec<(i64, u64)> = villagers.iter()
        // Id 0 is never a villager (cf. `poi_holder_id`): a
        // roster row for nobody must not eat one of the ten
        // nearby slots or take gossip under a phantom id.
        .filter(|(id, _)| *id != cured_id && *id != 0)
        .map(|(id, pos)| (dist_sqr(cured, *pos), *id))
        .filter(|(d, _)| *d <= r2)
        .collect();
    near.sort_unstable();
    let mut out: Vec<u64> = Vec::new();
    for (_, id) in near {
        if !out.contains(&id) { out.push(id); }
        if out.len() == CURE_DISCOUNT_MAX_NEARBY { break; }
    }
    out
}

/// BH122 cure discount as plain data for the live server
/// path (which holds gossip on entities, not a
/// [`VillagerWorld`]): the cured villager takes major-positive
/// gossip toward the curer, `nearby` (nearest-first, capped)
/// minor-positive. Wire-ready, no production caller yet.
#[must_use = "apply the cure discount plan or the BH122 gossip is lost"]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CureDiscountPlan {
    pub cured_id: u64,
    pub nearby: Vec<u64>,
}
impl CureDiscountPlan {
    /// Gossip event this plan grants `villager`, if any.
    pub fn gossip_for(&self, villager: u64)
        -> Option<ReputationEvent>
    {
        if villager == self.cured_id {
            Some(ReputationEvent::ZombieVillagerCured)
        } else if self.nearby.contains(&villager) {
            Some(ReputationEvent::ZombieVillagerCuredNearby)
        } else { None }
    }
    /// Villagers taking a discount (cured + neighbours).
    pub fn granted(&self) -> usize { 1 + self.nearby.len() }
}
/// Build the BH122 plan from a live roster of
/// `(villager_id, block_pos)`; `None` if `cured_id` is not in
/// the roster (a stale cure event discounts nobody).
pub fn cure_discount_plan(cured_id: u64,
                          roster: &[(u64, BlockPos)])
    -> Option<CureDiscountPlan>
{
    if cured_id == 0 { return None; }
    let cured = roster.iter()
        .find(|(id, _)| *id == cured_id).map(|(_, pos)| *pos)?;
    Some(CureDiscountPlan {
        cured_id,
        nearby: cure_nearby_targets(cured_id, cured, roster),
    })
}

/// Apply a cure's discounts over the fallback world: the cured
/// villager remembers the curer major-positive, up to
/// [`CURE_DISCOUNT_MAX_NEARBY`] neighbours within
/// [`CURE_DISCOUNT_RADIUS`] minor-positive (BH122). Returns how
/// many villagers (cured + neighbours) took the discount; 0 if
/// the cured id is unknown (nothing is granted then, so a stale
/// cure event cannot discount a whole village).
pub fn apply_cure_discount(world: &mut VillagerWorld, cured_id: u64,
                           curer: Uuid) -> usize
{
    let roster: Vec<(u64, BlockPos)> = world.villagers.iter()
        .map(|v| (v.id, v.pos)).collect();
    let Some(plan) = cure_discount_plan(cured_id, &roster)
    else { return 0 };
    let mut granted = 0;
    let mut seen: Vec<u64> = Vec::new();
    for v in &mut world.villagers {
        // A duplicated actor row (corrupt/restored world)
        // is one villager: grant and count it once, or the
        // same cure stacks gossip twice under one id.
        if seen.contains(&v.id) { continue; }
        seen.push(v.id);
        if let Some(event) = plan.gossip_for(v.id) {
            v.gossips.add_event(curer, event);
            granted += 1;
        }
    }
    granted
}

/// Wandering trader despawn window (BH126): 40-60 minutes.
pub const TRADER_DESPAWN_MIN_TICKS: i64 = 48_000;
pub const TRADER_DESPAWN_MAX_TICKS: i64 = 72_000;
/// Despawn delay for a uniform roll in `0.0..1.0` (clamped;
/// NaN rolls the minimum instead of poisoning the timer).
pub fn trader_despawn_ticks(roll: f64) -> i64 {
    let roll = if roll.is_nan() { 0.0 } else { roll.clamp(0.0, 1.0) };
    TRADER_DESPAWN_MIN_TICKS
        + ((TRADER_DESPAWN_MAX_TICKS - TRADER_DESPAWN_MIN_TICKS)
            as f64 * roll) as i64
}

/// Wandering-trader drink use time (BH126): Horizon's
/// `Consumables.DEFAULT_DRINK` is 1.6 s = 32 ticks for both
/// the invisibility potion and the milk bucket; the effect
/// lands on the tick the use completes, not at start.
pub const TRADER_DRINK_TICKS: i32 = 32;
/// Invisibility the night potion grants (Horizon trader
/// `add_effect(invisibility, 3600, 0)`: 3 minutes, amplifier
/// 0, replacing any invisibility already present).
pub const TRADER_INVISIBILITY_TICKS: i32 = 3600;

/// Which drink a wandering trader is using (Horizon
/// `DrinkItem` goals, priority 0, both registered).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraderDrink {
    /// Dark outside and not invisible: drink invisibility.
    InvisibilityPotion,
    /// Bright outside and invisible: drink milk, clearing
    /// ALL effects (Horizon `retain_effects(|_| false)`),
    /// not just the invisibility.
    Milk,
}
impl TraderDrink {
    /// Item the trader holds while drinking. The potion
    /// keeps its contents — see [`Self::potion_contents`].
    pub fn held_item(self) -> &'static str {
        match self {
            Self::InvisibilityPotion => "minecraft:potion",
            Self::Milk => "minecraft:milk_bucket",
        }
    }
    /// Potion contents id for the held stack (`None` for
    /// milk): the item model tints by them in Horizon.
    pub fn potion_contents(self) -> Option<&'static str> {
        match self {
            Self::InvisibilityPotion => Some("minecraft:invisibility"),
            Self::Milk => None,
        }
    }
    /// Horizon consume (gulp) sound id; the Bedrock caller
    /// maps it, this file invents no Bedrock sound name.
    pub fn consume_sound(self) -> &'static str {
        match self {
            Self::InvisibilityPotion =>
                "entity.wandering_trader.drink_potion",
            Self::Milk => "entity.wandering_trader.drink_milk",
        }
    }
    /// Horizon finish sound id, played when the use stops
    /// (completed OR interrupted — `UseItemGoal.stop`).
    pub fn finish_sound(self) -> &'static str {
        match self {
            Self::InvisibilityPotion =>
                "entity.wandering_trader.disappeared",
            Self::Milk => "entity.wandering_trader.reappeared",
        }
    }
}

/// Effect a completed trader drink applies. `#[must_use]`:
/// ignoring the finish leaves the trader visible all night
/// (or invisible all day) while the state thinks it drank.
#[must_use = "apply the completed drink's effect or BH126 is lost"]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraderDrinkEffect {
    /// Replace invisibility with a fresh 3600-tick grant.
    ApplyInvisibility { ticks: i32, amplifier: i32 },
    /// Milk: remove every effect, not only invisibility.
    ClearAllEffects,
}

/// One tick of [`TraderDrinkState::tick`].
#[must_use = "act on the trader drink action (held item / effect)"]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraderDrinkAction {
    /// Nothing to drink this tick.
    None,
    /// Start drinking: put `drink.held_item()` (with its
    /// potion contents) in the trader's hand.
    Start { drink: TraderDrink },
    /// Still drinking; `ticks_left` counts down to the
    /// finish tick (the hand stays occupied).
    Drinking { drink: TraderDrink, ticks_left: i32 },
    /// Use completed this tick: empty the hand, play
    /// `drink.finish_sound()`, apply `effect`.
    Finish { drink: TraderDrink, effect: TraderDrinkEffect },
}

/// Wandering-trader night/morning drink state (BH126),
/// pure: Horizon `DrinkItem.can_use` + `update_using_item`
/// as plain data. Adoption-ready — ZERO production callers
/// today (entities/server never make the trader drink), so
/// do not claim BH126 invisibility live from this file.
/// Caller contract, once per tick per trader:
///   * `fixed_time`: dimension has fixed time (Nether/End)
///     — neither drink ever starts there.
///   * `daylight`: bright outside (`isBrightOutside`); dark
///     is its negation, exactly Horizon's `!daylight` test.
///   * `invisible`: the shared invisibility FLAG
///     (`isInvisible`, flipped from effects at sync), not
///     merely "has the effect" — Horizon gates on the flag.
/// A started drink runs to completion regardless of the
/// light changing (`can_continue` is only `using_item > 0`);
/// if the held item is removed mid-drink the caller calls
/// [`Self::cancel`] and plays the finish sound with no
/// effect, as Horizon's goal stop does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TraderDrinkState {
    active: Option<(TraderDrink, i32)>,
}
impl TraderDrinkState {
    pub fn new() -> Self { Self::default() }
    /// Drink in progress, if any.
    pub fn active(&self) -> Option<TraderDrink> {
        self.active.map(|(drink, _)| drink)
    }
    pub fn tick(&mut self, fixed_time: bool, daylight: bool,
                invisible: bool) -> TraderDrinkAction
    {
        if let Some((drink, elapsed)) = self.active {
            let elapsed = elapsed.saturating_add(1);
            if elapsed >= TRADER_DRINK_TICKS {
                self.active = None;
                let effect = match drink {
                    TraderDrink::InvisibilityPotion =>
                        TraderDrinkEffect::ApplyInvisibility {
                            ticks: TRADER_INVISIBILITY_TICKS,
                            amplifier: 0,
                        },
                    TraderDrink::Milk =>
                        TraderDrinkEffect::ClearAllEffects,
                };
                return TraderDrinkAction::Finish { drink, effect };
            }
            self.active = Some((drink, elapsed));
            return TraderDrinkAction::Drinking {
                drink, ticks_left: TRADER_DRINK_TICKS - elapsed };
        }
        if fixed_time { return TraderDrinkAction::None; }
        let drink = match (daylight, invisible) {
            (false, false) => TraderDrink::InvisibilityPotion,
            (true, true) => TraderDrink::Milk,
            // Dark + already invisible, or bright + visible:
            // the matching goal's can_use is false.
            _ => return TraderDrinkAction::None,
        };
        self.active = Some((drink, 0));
        TraderDrinkAction::Start { drink }
    }
    /// Held item removed / trader interrupted mid-drink:
    /// stops the use with NO effect and returns the drink
    /// so the caller empties the hand and plays its finish
    /// sound (Horizon goal stop). `None` = was not drinking.
    #[must_use = "play the interrupted drink's finish sound"]
    pub fn cancel(&mut self) -> Option<TraderDrink> {
        self.active.take().map(|(drink, _)| drink)
    }
    /// Ticks of the current drink already elapsed
    /// (`None` = not drinking).
    pub fn elapsed(&self) -> Option<i32> {
        self.active.map(|(_, elapsed)| elapsed)
    }
    /// Persistable snapshot `(drink_code, elapsed)`:
    /// code 0 = not drinking, 1 = invisibility potion,
    /// 2 = milk. Restore with [`Self::from_save`], so a
    /// drink interrupted by a restart resumes instead of
    /// silently vanishing (or restarting from zero).
    pub fn to_save(&self) -> (i32, i32) {
        match self.active {
            None => (0, 0),
            Some((TraderDrink::InvisibilityPotion, e)) => (1, e),
            Some((TraderDrink::Milk, e)) => (2, e),
        }
    }
    /// Restore [`Self::to_save`], sanitised: an unknown
    /// code restores idle (never invents a drink), and
    /// elapsed clamps to `0..TRADER_DRINK_TICKS` — a
    /// corrupt at/past-finish value finishes on the next
    /// tick through the normal path, it does not apply
    /// its effect at load time or stick forever.
    pub fn from_save(saved: (i32, i32)) -> Self {
        let drink = match saved.0 {
            1 => TraderDrink::InvisibilityPotion,
            2 => TraderDrink::Milk,
            _ => return Self::default(),
        };
        Self { active: Some((drink,
            saved.1.clamp(0, TRADER_DRINK_TICKS - 1))) }
    }
}

// ===== Trader drink live surface (runtime ids, BH126) =====
//
// Production-shaped entry points over `TraderDrinkState`,
// the same shape as `HeroGiftRegistry` below: before this,
// hero gifts had a per-villager registry but the trader
// drink was a bare state the caller had to hand-key by
// trader — a duplicated trader row ticked twice per tick
// (drink finishing in half the time, effect applied
// twice), a phantom/dead/villager row could drink, and a
// mid-drink restart lost the use. STILL ZERO production
// callers (grep 2026-12-16) — the trader does not drink
// live until the integrator lands the hooks named after
// `TraderDrinkRegistry`. Do not claim otherwise.

/// Live wandering-trader row for
/// [`TraderDrinkRegistry::tick_one`], copied from the mob
/// each tick. `kind_id` is the mob short id
/// (`wandering_trader`, optionally `minecraft:`-prefixed;
/// a foreign `other:wandering_trader` is NOT this trader,
/// namespace-strict like [`Profession::from_id`]).
/// `fixed_time` / `daylight` / `invisible` are the
/// [`TraderDrinkState::tick`] inputs for THIS trader's
/// dimension, sampled this tick. `held_drink_present`:
/// the trader's hand currently holds the active drink's
/// item — sample AFTER applying last tick's action, so a
/// `Start` the caller failed to apply (or an item removed
/// mid-drink) cancels with no effect next tick instead of
/// granting invisibility from an empty hand; ignored
/// while idle, when the hand is legitimately empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TraderDrinkRow<'a> {
    pub runtime_id: i64,
    pub kind_id: &'a str,
    pub alive: bool,
    pub fixed_time: bool,
    pub daylight: bool,
    pub invisible: bool,
    pub held_drink_present: bool,
}

/// One tick of [`TraderDrinkRegistry`] in live runtime
/// ids, with the held item / sounds bundled so the caller
/// cannot pair one drink's effect with another's item.
#[must_use = "apply the trader drink action or BH126 is lost"]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraderDrinkRuntimeAction {
    /// Nothing to drink, or the row was invalid
    /// (non-positive id, dead, wrong/foreign kind —
    /// held state dropped, no finish sound for a trader
    /// who is not there to make one).
    Idle { trader_id: i64 },
    /// Start drinking: put `held_item` (with
    /// `potion_contents`) in the trader's hand and play
    /// `consume_sound`.
    Start {
        trader_id: i64,
        drink: TraderDrink,
        held_item: &'static str,
        potion_contents: Option<&'static str>,
        consume_sound: &'static str,
    },
    /// Still drinking; the hand stays occupied.
    Drinking {
        trader_id: i64,
        drink: TraderDrink,
        ticks_left: i32,
    },
    /// Use completed: empty the hand, play
    /// `finish_sound`, apply `effect`. Fires exactly once
    /// per drink.
    Finish {
        trader_id: i64,
        drink: TraderDrink,
        effect: TraderDrinkEffect,
        finish_sound: &'static str,
    },
    /// Held item lost mid-drink: empty the hand, play
    /// `finish_sound`, apply NO effect.
    Cancelled {
        trader_id: i64,
        drink: TraderDrink,
        finish_sound: &'static str,
    },
}

/// Membership set for one registry pass (`tick_all`
/// duplicate guard + `prune` live set), shared by the
/// trader-drink and hero-gift registries. Both passes
/// used a plain `Vec::contains` per row/state, so a
/// village of N villagers paid O(N^2) id comparisons
/// every tick before any gift/drink logic ran. Small
/// passes stay linear (no allocation beyond the id
/// vec the caller already needed for `prune`); past
/// [`REGISTRY_LINEAR_ID_LIMIT`] ids a hash set mirrors
/// the vec. Membership only -- the vec keeps row order,
/// so duplicate/prune outcomes are unchanged.
const REGISTRY_LINEAR_ID_LIMIT: usize = 64;

struct SeenIds {
    ids: Vec<i64>,
    set: Option<std::collections::HashSet<i64>>,
}
impl SeenIds {
    fn new() -> Self { Self { ids: Vec::new(), set: None } }
    /// `true` the first time `id` is seen.
    fn insert(&mut self, id: i64) -> bool {
        let fresh = match &mut self.set {
            Some(set) => set.insert(id),
            None => !self.ids.contains(&id),
        };
        if !fresh { return false; }
        self.ids.push(id);
        if self.set.is_none()
            && self.ids.len() > REGISTRY_LINEAR_ID_LIMIT
        {
            self.set = Some(self.ids.iter().copied().collect());
        }
        true
    }
    fn as_slice(&self) -> &[i64] { &self.ids }
}

/// Drop registry states whose id is not live; returns
/// how many were pruned. Same threshold rule as
/// [`SeenIds`]: hash membership only when both sides
/// are past the linear limit (building a set for a
/// handful of states would cost more than scanning).
fn prune_registry_states<V>(
    states: &mut BTreeMap<i64, V>, live_ids: &[i64],
) -> usize {
    let before = states.len();
    if live_ids.len() > REGISTRY_LINEAR_ID_LIMIT
        && states.len() > REGISTRY_LINEAR_ID_LIMIT
    {
        let live: std::collections::HashSet<i64> =
            live_ids.iter().copied().collect();
        states.retain(|id, _| live.contains(id));
    } else {
        states.retain(|id, _| live_ids.contains(id));
    }
    before - states.len()
}

/// Per-trader drink states keyed by runtime id, held by
/// the server across ticks (one registry, all
/// dimensions). States are created lazily on a trader's
/// first valid tick.
#[derive(Clone, Debug, Default)]
pub struct TraderDrinkRegistry {
    states: BTreeMap<i64, TraderDrinkState>,
}
impl TraderDrinkRegistry {
    pub fn new() -> Self { Self::default() }
    pub fn len(&self) -> usize { self.states.len() }
    pub fn is_empty(&self) -> bool { self.states.is_empty() }
    pub fn state(&self, trader_id: i64)
        -> Option<&TraderDrinkState>
    {
        self.states.get(&trader_id)
    }
    /// Drop a trader's state (removal / despawn / death).
    /// Returns whether one was held; a trader reappearing
    /// under the same id starts idle.
    pub fn remove(&mut self, trader_id: i64) -> bool {
        self.states.remove(&trader_id).is_some()
    }
    /// Drop every state whose id is not in `live_ids`.
    /// Returns how many were pruned.
    pub fn prune(&mut self, live_ids: &[i64]) -> usize {
        prune_registry_states(&mut self.states, live_ids)
    }
    /// Persistable snapshot, ascending runtime id:
    /// `(trader_id, drink_code, elapsed)` rows for
    /// [`Self::load`].
    pub fn save(&self) -> Vec<(i64, i32, i32)> {
        self.states.iter().map(|(id, state)| {
            let (code, elapsed) = state.to_save();
            (*id, code, elapsed)
        }).collect()
    }
    /// Restore [`Self::save`] rows (sanitised per state;
    /// non-positive ids skipped, later duplicates win —
    /// the same rule as `HeroGiftRegistry::load`).
    pub fn load(&mut self, rows: &[(i64, i32, i32)]) {
        for (id, code, elapsed) in rows {
            if *id > 0 {
                self.states.insert(*id,
                    TraderDrinkState::from_save((*code, *elapsed)));
            }
        }
    }
    /// Interrupt a trader's drink from outside the tick
    /// (goal pre-empted, hand cleared by another system):
    /// the `Cancelled` action to apply, or `None` when
    /// that trader was not drinking / is unknown. The
    /// state itself is kept (idle), as after a finish.
    #[must_use = "apply the cancelled drink action (finish sound)"]
    pub fn cancel(&mut self, trader_id: i64)
        -> Option<TraderDrinkRuntimeAction>
    {
        let drink = self.states.get_mut(&trader_id)?.cancel()?;
        Some(TraderDrinkRuntimeAction::Cancelled {
            trader_id, drink,
            finish_sound: drink.finish_sound() })
    }
    /// Tick ONE trader. Invalid rows (see
    /// [`TraderDrinkRuntimeAction::Idle`]) drop held state
    /// and never create one, so a villager ticked by
    /// mistake cannot accumulate drink state.
    pub fn tick_one(&mut self, row: &TraderDrinkRow<'_>)
        -> TraderDrinkRuntimeAction
    {
        let trader_id = row.runtime_id;
        let idle = TraderDrinkRuntimeAction::Idle { trader_id };
        if trader_id <= 0 || !row.alive
            || !matches!(row.kind_id,
                         "wandering_trader"
                         | "minecraft:wandering_trader")
        {
            self.states.remove(&trader_id);
            return idle;
        }
        let state = self.states.entry(trader_id)
            .or_insert_with(TraderDrinkState::new);
        // Hand emptied mid-drink (or last tick's Start
        // never applied): goal stop, no effect.
        if state.active().is_some() && !row.held_drink_present {
            let drink = state.cancel()
                .expect("active checked above");
            return TraderDrinkRuntimeAction::Cancelled {
                trader_id, drink,
                finish_sound: drink.finish_sound() };
        }
        match state.tick(row.fixed_time, row.daylight,
                         row.invisible)
        {
            TraderDrinkAction::None => idle,
            TraderDrinkAction::Start { drink } =>
                TraderDrinkRuntimeAction::Start {
                    trader_id, drink,
                    held_item: drink.held_item(),
                    potion_contents: drink.potion_contents(),
                    consume_sound: drink.consume_sound() },
            TraderDrinkAction::Drinking { drink, ticks_left } =>
                TraderDrinkRuntimeAction::Drinking {
                    trader_id, drink, ticks_left },
            TraderDrinkAction::Finish { drink, effect } =>
                TraderDrinkRuntimeAction::Finish {
                    trader_id, drink, effect,
                    finish_sound: drink.finish_sound() },
        }
    }
    /// Tick every trader row once, in row order, then
    /// prune states for ids absent from `rows` (removed /
    /// unloaded traders lose any drink — pass every live
    /// trader, or use [`Self::tick_one`] +
    /// [`Self::remove`] if the caller ticks a subset).
    /// Duplicate trader ids: the first row ticks, later
    /// duplicates are `Idle` and do not advance the drink
    /// a second time in the same tick.
    #[must_use = "apply every trader drink action or BH126 is lost"]
    pub fn tick_all(&mut self, rows: &[TraderDrinkRow<'_>])
        -> Vec<TraderDrinkRuntimeAction>
    {
        let mut seen = SeenIds::new();
        let mut actions = Vec::with_capacity(rows.len());
        for row in rows {
            if !seen.insert(row.runtime_id) {
                actions.push(TraderDrinkRuntimeAction::Idle {
                    trader_id: row.runtime_id });
                continue;
            }
            actions.push(self.tick_one(row));
        }
        self.prune(seen.as_slice());
        actions
    }
}

// Trader drink production boundary (exact owed hooks;
// this lane owns villager.rs only, the integrator
// applies):
//
// server.rs:
// 1. Hold ONE `trader_drinks: TraderDrinkRegistry`
//    beside the POI managers; `save()`/`load()` with the
//    world save if a mid-drink restart must resume the
//    use (optional: dropping it only delays the drink
//    to the next dark/bright transition check, which
//    re-fires immediately while the condition holds).
// 2. Per tick (after entity tick, all dimensions): build
//    `TraderDrinkRow`s for every live `wandering_trader`
//    mob — `fixed_time` from the dimension, `daylight`
//    from bright-outside at the trader, `invisible` from
//    the shared invisibility flag (not merely the
//    effect), `held_drink_present` from the hand AFTER
//    last tick's action was applied. Call `tick_all`.
//    Traders in unloaded chunks must either be included
//    or ticked via `tick_one`, else `tick_all` prunes
//    them (harmless: they re-drink on reload if the
//    light condition still holds).
// 3. Apply actions: Start -> held item + potion contents
//    + consume sound, and do not let lower-priority
//    goals clear the hand mid-drink (brain/goal priority
//    is the integrator's call, name it in the commit);
//    Drinking -> keep the hand occupied; Finish -> empty
//    hand + finish sound + effect (invisibility 3600/0
//    replacing, or milk clearing ALL effects);
//    Cancelled -> empty hand + finish sound, no effect;
//    Idle -> nothing.
// 4. On mob removal/death the next `tick_all` prunes;
//    if a subset is ticked, call `remove(runtime_id)`
//    there. Trader llamas never drink — never row them.
//
// Named limits, do not assume: sound ids are Horizon's
// Java ids (the Bedrock caller maps them; no Bedrock
// sound name is invented here), bright-outside and the
// invisibility-flag sync are the caller's reads, and
// drink-vs-trading/panic goal priority is unproven
// until wired and phone-tested. None of this is
// phone-verified.

// ============================== Raid ==============================

pub const MAX_OMEN_LEVEL: i32 = 5;
/// Effect amplifier for an omen level (BH124): omen I..=V ->
/// amplifier 0..=4. Out-of-range levels (corrupt save, hand-set
/// pub field, `i32::MIN`/`MAX`) clamp instead of overflowing
/// the `- 1`; every victory/loss plan, plain and runtime,
/// goes through this one helper so they cannot disagree.
pub fn omen_amplifier(omen_level: i32) -> i32 {
    omen_level.clamp(1, MAX_OMEN_LEVEL) - 1
}
pub const RAID_TIMEOUT_TICKS: i64 = 48_000;
pub const PRE_RAID_TICKS: i32 = 300;
pub const CELEBRATION_TICKS: i32 = 600;
pub const MAX_NO_ACTION_TIME: i32 = 2400;
pub const VALID_RAID_RADIUS_SQR: f64 = 9216.0; // 96 blocks
pub const RAID_REMOVAL_THRESHOLD_SQR: f64 = 12544.0; // 112 blocks
pub const HERO_DURATION: i32 = 48_000;
pub const BAD_OMEN_DURATION: i32 = 120_000;
/// Raid Omen window (BH123): Bad Omen converts on village
/// entry and the raid starts 30 s later unless milk cancels it.
pub const RAID_OMEN_TICKS: i32 = 600;
/// Raid trigger box half-extents (BH123: 64x23x64 around the
/// village centre, inclusive on each axis).
pub const RAID_TRIGGER_HALF: BlockPos = [32, 11, 32];
/// Boss-bar visibility box half-extents (BH123: 128x88x128).
pub const RAID_BOSSBAR_HALF: BlockPos = [64, 44, 64];

fn in_box(center: BlockPos, pos: BlockPos, half: BlockPos) -> bool {
    (0..3).all(|i| (i64::from(pos[i]) - i64::from(center[i])).abs()
        <= i64::from(half[i]))
}
/// Player inside the raid trigger box of a village centre:
/// only here does Bad Omen convert / a raid omen start a raid.
pub fn raid_trigger_contains(center: BlockPos, pos: BlockPos) -> bool {
    in_box(center, pos, RAID_TRIGGER_HALF)
}
/// Player inside the boss-bar box: the raid bar shows to them.
pub fn raid_bossbar_contains(center: BlockPos, pos: BlockPos) -> bool {
    in_box(center, pos, RAID_BOSSBAR_HALF)
}
/// BH123 village entry, wire-ready: a Bad Omen player inside
/// the trigger box converts to a 30 s [`RaidOmenWindow`]
/// (amplifier preserved, clamped); outside the box nothing
/// converts and Bad Omen simply continues. Caller removes the
/// Bad Omen effect and applies Raid Omen when this is `Some`,
/// ticks the window per server tick, and on expiry starts the
/// raid only if the player is still in a village (re-check
/// `raid_trigger_contains` / `PoiManager::is_village`).
pub fn raid_omen_on_village_entry(center: BlockPos, pos: BlockPos,
                                  bad_omen_amplifier: i32)
    -> Option<RaidOmenWindow>
{
    raid_trigger_contains(center, pos)
        .then(|| RaidOmenWindow::new(bad_omen_amplifier))
}

/// The 30 s Raid Omen countdown (BH123), pure state: the caller
/// starts it when a Bad Omen player enters the trigger box,
/// ticks it once per server tick, and starts the raid when
/// [`Self::tick`] reports expiry. Drinking milk cancels it
/// ([`Self::milk_cancel`]); leaving the village does not pause
/// it here - whether an expired omen outside the box still
/// raids is the caller's village check at expiry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RaidOmenWindow {
    pub amplifier: i32,
    pub ticks_left: i32,
}
impl RaidOmenWindow {
    pub fn new(bad_omen_amplifier: i32) -> Self {
        Self { amplifier: bad_omen_amplifier.clamp(0, MAX_OMEN_LEVEL - 1),
               ticks_left: RAID_OMEN_TICKS }
    }
    pub fn active(&self) -> bool { self.ticks_left > 0 }
    /// Omen level this window will absorb into the raid (1..=5).
    pub fn omen_level(&self) -> i32 {
        raid_omen_level(self.amplifier)
    }
    /// One tick; true exactly on the tick the window expires
    /// (the raid-start tick), false before and after.
    #[must_use = "true is the raid-start tick; ignoring it loses the raid"]
    pub fn tick(&mut self) -> bool {
        if self.ticks_left <= 0 { return false; }
        self.ticks_left -= 1;
        self.ticks_left == 0
    }
    /// Milk bucket: cancels the omen; true if one was active.
    #[must_use = "check whether an omen was actually cancelled"]
    pub fn milk_cancel(&mut self) -> bool {
        let was = self.active();
        self.ticks_left = 0;
        was
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaidStatus { Ongoing, Victory, Loss, Stopped }
impl RaidStatus {
    pub fn name(self) -> &'static str {
        match self { Self::Ongoing => "ongoing", Self::Victory => "victory",
            Self::Loss => "loss", Self::Stopped => "stopped" }
    }
    pub fn from_name(s: &str) -> Option<Self> {
        [Self::Ongoing, Self::Victory, Self::Loss, Self::Stopped]
            .into_iter().find(|v| v.name() == s)
    }
}

/// Raider identity is owned by the LIVE raid path:
/// `entities::RaiderType` (server.rs runs `entities::Raid` /
/// `tick_raid`; grep 2026-12-16: no production caller of a
/// villager-side raider type). The duplicate enum that lived
/// here is deleted; this re-export keeps `villager::RaiderType`
/// resolving to the one live type, so the two can never drift.
/// Rename correctness lives in that type's `entity()` (Bedrock
/// `minecraft:evocation_illager`, never Java `minecraft:evoker`)
/// plus the two boundary helpers below.
pub use crate::entities::RaiderType;

/// Java/Horizon entity id for a raider (inverse rename of
/// `RaiderType::entity`): only the evoker differs. For
/// Horizon-side tables/logs only — never send to a Bedrock
/// client or the Bedrock mob table.
pub fn raider_horizon_entity(kind: RaiderType) -> &'static str {
    match kind {
        RaiderType::Evoker => "minecraft:evoker",
        other => other.entity(),
    }
}

/// Parse either naming side, namespaced or bare: `evoker` and
/// `evocation_illager` both mean [`RaiderType::Evoker`];
/// anything else is not a raider type.
pub fn raider_from_entity_id(id: &str) -> Option<RaiderType> {
    let bare = id.strip_prefix("minecraft:").unwrap_or(id);
    RaiderType::ALL.into_iter().find(|kind| {
        kind.entity().strip_prefix("minecraft:") == Some(bare)
            || raider_horizon_entity(*kind)
                .strip_prefix("minecraft:") == Some(bare)
    })
}

/// `spawnsPerWaveBeforeBonus`, index = wave (0 unused).
/// entities.rs keeps its copy private (`RaiderType::spawns`);
/// this is the same Horizon raid.rs table for the fallback
/// [`Raid`] below — if entities ever makes `spawns` pub,
/// delete this and call it.
fn raider_spawns_per_wave(kind: RaiderType) -> [i32; 8] {
    match kind {
        RaiderType::Vindicator => [0, 0, 2, 0, 1, 4, 2, 5],
        RaiderType::Evoker => [0, 0, 0, 0, 0, 1, 1, 2],
        RaiderType::Pillager => [0, 4, 3, 3, 4, 4, 4, 2],
        RaiderType::Witch => [0, 0, 0, 0, 3, 0, 0, 1],
        RaiderType::Ravager => [0, 0, 0, 1, 0, 1, 0, 2],
    }
}

/// Waves per difficulty (0 peaceful,1 easy,2 normal,3 hard).
pub fn raid_num_groups(difficulty: i32) -> i32 {
    match difficulty { 1 => 3, 2 => 5, 3 => 7, _ => 0 }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RaidSpawn {
    pub kind: RaiderType,
    pub leader: bool,
    pub rider: Option<RaiderType>,
}

/// Deterministic xorshift for wave-count rolls (caller seeds per raid;
/// Horizon uses LegacyRandom — counts distribution, not sequence, kept).
#[derive(Clone, Debug)]
pub struct RaidRng(pub u64);
impl RaidRng {
    pub fn next_bound(&mut self, bound: i32) -> i32 {
        if bound <= 0 { return 0; }
        let mut x = if self.0 == 0 { 0x9E37_79B9_7F4A_7C15 } else { self.0 };
        x ^= x << 13; x ^= x >> 7; x ^= x << 17;
        self.0 = x;
        (x % bound as u64) as i32
    }
}

#[derive(Clone, Debug)]
pub struct Raid {
    pub center: BlockPos,
    pub status: RaidStatus,
    pub omen_level: i32,
    pub groups_spawned: i32,
    pub num_groups: i32,
    pub cooldown_ticks: i32,
    pub ticks_active: i64,
    pub celebration_ticks: i32,
    pub total_health: f32,
    pub bar_progress: f32,
    pub started: bool,
    heroes: Vec<Uuid>,
    killers: Vec<Uuid>,
    leaders: BTreeMap<i32, u64>,
    rng: RaidRng,
}
impl Raid {
    pub fn new(center: BlockPos, difficulty: i32, seed: u64) -> Self {
        Self { center, status: RaidStatus::Ongoing, omen_level: 0,
            groups_spawned: 0, num_groups: raid_num_groups(difficulty),
            cooldown_ticks: PRE_RAID_TICKS, ticks_active: 0,
            celebration_ticks: 0, total_health: 0.0, bar_progress: 1.0,
            started: false, heroes: Vec::new(), killers: Vec::new(),
            leaders: BTreeMap::new(),
            rng: RaidRng(seed) }
    }
    pub fn is_over(&self) -> bool { self.status != RaidStatus::Ongoing }
    // Wave counters are pub/restored: vanilla raids have at
    // most 7 groups (hard), so a corrupt `num_groups` past
    // that (or negative) and a `groups_spawned` outside
    // `0..=num_groups` must not invent waves 8.. or wave
    // -4 (`tick` returned `Some(-4)` for a negative count
    // with an elapsed cooldown, and a huge count sat
    // Ongoing spawning table-clamped waves forever).
    fn sane_num_groups(&self) -> i32 { self.num_groups.clamp(0, 7) }
    fn sane_groups_spawned(&self) -> i32 {
        self.groups_spawned.clamp(0, self.sane_num_groups())
    }
    pub fn has_first_wave_spawned(&self) -> bool {
        self.sane_groups_spawned() > 0
    }
    pub fn is_between_waves(&self, raiders_alive: usize) -> bool {
        self.has_first_wave_spawned() && raiders_alive == 0
            && self.cooldown_ticks > 0
    }
    pub fn stop(&mut self) { self.status = RaidStatus::Stopped; }
    /// Bedrock (BH123): omen level never adds a bonus wave —
    /// waves are difficulty-only (3/5/7). Java/Horizon's bonus
    /// wave is deliberately NOT taken across this boundary.
    pub fn has_bonus_wave(&self) -> bool { false }
    pub fn is_final_wave(&self) -> bool {
        // Peaceful/corrupt `num_groups <= 0` has no waves at
        // all: 0 spawned == 0 groups is not a final wave.
        self.sane_num_groups() > 0
            && self.sane_groups_spawned() >= self.sane_num_groups()
    }
    pub fn has_more_waves(&self) -> bool {
        self.sane_num_groups() > 0 && !self.is_final_wave()
    }
    /// `absorbRaidOmen`: true when this omen triggers the raid.
    /// Saturating: a corrupt/huge amplifier (or a hand-set
    /// `omen_level`) clamps to omen V, never overflows.
    #[must_use = "true means this omen starts the raid"]
    pub fn absorb_omen(&mut self, amplifier: i32) -> bool {
        // A finished raid absorbs nothing: mutating
        // `omen_level` after victory/loss would rewrite the
        // amplifier its already-decided plan grants.
        if self.is_over() { return false; }
        self.omen_level = self.omen_level
            .saturating_add(amplifier.max(0))
            .saturating_add(1)
            .clamp(0, MAX_OMEN_LEVEL);
        !self.has_first_wave_spawned()
    }
    /// Bedrock (BH123): raid omen does not raise raider enchant
    /// odds (Java-only); always 0 here.
    pub fn enchant_odds(&self) -> f32 { 0.0 }
    pub fn add_hero(&mut self, uuid: Uuid) {
        // The all-zero UUID is nobody (cf. POI holder 0): a
        // phantom hero/killer would be granted Hero of the
        // Village at victory for a player who does not exist.
        if uuid != [0; 4] && !self.heroes.contains(&uuid) {
            self.heroes.push(uuid);
        }
    }
    pub fn heroes(&self) -> &[Uuid] { &self.heroes }
    /// A player killed a raider of this raid. Bedrock BH124:
    /// Hero of the Village goes to raider killers only, not to
    /// everyone standing nearby - record kills here, grant
    /// from [`Self::victory_reward_killers`]. Killing also
    /// registers the player as a hero candidate.
    pub fn record_raider_kill(&mut self, uuid: Uuid) {
        if uuid != [0; 4] && !self.killers.contains(&uuid) {
            self.killers.push(uuid);
        }
        self.add_hero(uuid);
    }
    pub fn killers(&self) -> &[Uuid] { &self.killers }
    pub fn set_leader(&mut self, wave: i32, id: u64) {
        // Waves are 1..=7 and leader 0 is no mob: storing
        // either let a caller read back a phantom banner
        // carrier for a wave that never spawns.
        if (1..=7).contains(&wave) && id != 0 {
            self.leaders.insert(wave, id);
        }
    }
    pub fn leader(&self, wave: i32) -> Option<u64> {
        self.leaders.get(&wave).copied().filter(|id| *id != 0)
    }
    pub fn remove_leader(&mut self, wave: i32) { self.leaders.remove(&wave); }
    pub fn update_bossbar(&mut self, living_health: f32) {
        // Non-finite health (corrupt mob state) must not
        // poison the bar to NaN forever: it reads as empty.
        self.bar_progress = if self.total_health > 0.0
            && self.total_health.is_finite()
            && living_health.is_finite()
        {
            (living_health / self.total_health).clamp(0.0, 1.0)
        } else { 0.0 };
    }
    pub fn add_wave_mob(&mut self, health: f32, living_health: f32) {
        if health.is_finite() && health > 0.0 {
            self.total_health =
                (self.total_health + health).max(0.0);
            if !self.total_health.is_finite() {
                self.total_health = f32::MAX;
            }
        }
        self.update_bossbar(living_health);
    }
    pub fn remove_from_raid(&mut self, health: f32, living_health: f32) {
        if health.is_finite() && health > 0.0 {
            // Removing more than was added (double-remove)
            // floors at 0, never a negative total that a
            // later wave would have to climb out of.
            self.total_health =
                (self.total_health - health).max(0.0);
        }
        self.update_bossbar(living_health);
    }
    fn wave_count(&mut self, kind: RaiderType, wave: i32,
                  difficulty: i32, bonus: bool) -> i32 {
        let wave = wave.clamp(1, 7);
        // Bonus index goes through the same sane clamp as
        // every other wave read: a corrupt `num_groups`
        // (negative / past hard's 7) must not index the
        // table as wave 0 or past its end if a bonus wave
        // is ever composed again.
        let index = if bonus { self.sane_num_groups() }
                    else { wave } as usize;
        let base = raider_spawns_per_wave(kind)[index.min(7)];
        let easy = difficulty == 1;
        let normal = difficulty == 2;
        let extra = match kind {
            RaiderType::Vindicator | RaiderType::Pillager => {
                // Easy is an early return in vanilla/Horizon
                // (`base + nextInt(2)`, one roll — entities'
                // `wave_count` too): routing it through the
                // `extra` roll below rolled twice and skewed
                // easy waves to +0 three times in four.
                if easy { return base + self.rng.next_bound(2); }
                if normal { 1 } else { 2 }
            }
            RaiderType::Evoker => return base,
            RaiderType::Witch => {
                if easy || wave <= 2 || wave == 4 { return base; }
                1
            }
            RaiderType::Ravager => i32::from(!easy && bonus),
        };
        base + if extra > 0 { self.rng.next_bound(extra + 1) } else { 0 }
    }
    /// Compose one wave: first leader-capable raider leads (banner),
    /// ravagers carry pillager (wave 5) / evoker+vindicators (wave 7+).
    pub fn compose_wave(&mut self, wave: i32, difficulty: i32, bonus: bool)
        -> Vec<RaidSpawn> {
        // Bedrock boundary (BH123): no bonus wave exists, so a
        // caller asking for one gets the normal wave composition.
        let _ = bonus;
        let bonus = false;
        // One clamped wave for both the spawn table and
        // the ravager-rider rule: raw wave <= 0 composed
        // wave 1 but with no rider logic, wave 99 composed
        // wave 7 while reading as a later wave.
        let wave = wave.clamp(1, 7);
        let mut out = Vec::new();
        let mut leader_set = false;
        for kind in RaiderType::ALL {
            let count = self.wave_count(kind, wave, difficulty, bonus);
            let mut ravagers = 0;
            for _ in 0..count {
                let leader = !leader_set && kind.can_be_leader();
                leader_set |= leader;
                let mut rider = None;
                if kind == RaiderType::Ravager {
                    if wave == raid_num_groups(2) {
                        rider = Some(RaiderType::Pillager);
                    } else if wave >= raid_num_groups(3) {
                        rider = Some(if ravagers == 0 {
                            RaiderType::Evoker
                        } else { RaiderType::Vindicator });
                    }
                    ravagers += 1;
                }
                out.push(RaidSpawn { kind, leader, rider });
            }
        }
        out
    }
    /// Advance one tick. Returns wave to spawn now, if any.
    /// `village_alive=false` (all villagers/beds gone) => Loss.
    pub fn tick(&mut self, raiders_alive: usize, village_alive: bool)
        -> Option<i32> {
        if self.is_over() {
            if self.status == RaidStatus::Victory {
                self.celebration_ticks =
                    self.celebration_ticks.saturating_add(1);
            }
            return None;
        }
        // Heal restored counters in place so public reads
        // agree with the gates above; a raid restored
        // mid-wave (`groups_spawned > 0`, `started` lost)
        // has started, or clearing its final wave could
        // never reach Victory. Negative clocks read as 0,
        // not as extra timeout/cooldown time.
        self.num_groups = self.sane_num_groups();
        self.groups_spawned = self.sane_groups_spawned();
        self.started |= self.groups_spawned > 0;
        self.cooldown_ticks = self.cooldown_ticks.max(0);
        self.ticks_active = self.ticks_active.max(0);
        if self.num_groups <= 0 {
            // Peaceful: no waves exist; never sit Ongoing to timeout.
            self.status = RaidStatus::Stopped;
            return None;
        }
        self.ticks_active = self.ticks_active.saturating_add(1);
        if self.ticks_active >= RAID_TIMEOUT_TICKS {
            self.status = RaidStatus::Stopped;
            return None;
        }
        if !village_alive && self.has_first_wave_spawned() {
            self.status = RaidStatus::Loss;
            return None;
        }
        if raiders_alive == 0 && self.has_more_waves() {
            if self.cooldown_ticks > 0 {
                self.cooldown_ticks -= 1;
                return None;
            }
            self.started = true;
            self.groups_spawned =
                self.groups_spawned.saturating_add(1);
            self.cooldown_ticks = PRE_RAID_TICKS;
            return Some(self.groups_spawned);
        }
        if self.started && !self.has_more_waves() && raiders_alive == 0 {
            self.status = RaidStatus::Victory;
            self.celebration_ticks = 0;
        }
        None
    }
    /// BH124 victory as plain data for the live server path:
    /// Hero of the Village to raider killers only, plus the
    /// celebration fireworks flag. Profession gifts are the
    /// separate per-villager [`HeroGiftState`] below (gift
    /// table + timing modelled, adoption-ready with zero
    /// production callers — the caller still has to run it
    /// per villager while the hero effect lasts and throw
    /// the rolled loot); not claimed live from this plan.
    pub fn victory_plan(&self) -> Option<RaidVictoryPlan> {
        self.victory_reward_killers().map(
            |(killers, amplifier, duration_ticks)| RaidVictoryPlan {
                killers, amplifier, duration_ticks,
                fireworks: true,
            })
    }
    /// BH124 loss as plain data: Bad Omen left behind for
    /// players in the trigger box (caller filters by
    /// `raid_trigger_contains`).
    pub fn loss_plan(&self) -> Option<RaidLossPlan> {
        self.loss_penalty().map(|(amplifier, duration_ticks)| {
            RaidLossPlan { amplifier, duration_ticks,
                           trigger_box_only: true }
        })
    }
    /// Hero reward on victory: (heroes, amplifier, duration ticks).
    /// `heroes` is every registered candidate; Bedrock grants
    /// the effect to killers only - prefer
    /// [`Self::victory_reward_killers`] for the effect itself.
    pub fn victory_reward(&self) -> Option<(Vec<Uuid>, i32, i32)> {
        (self.status == RaidStatus::Victory).then(|| {
            (self.heroes.clone(), omen_amplifier(self.omen_level),
             HERO_DURATION)
        })
    }
    /// BH124 victory reward: (raider killers only, amplifier,
    /// duration). A bystander hero candidate who killed nothing
    /// gets no effect, no gifts, no fireworks.
    pub fn victory_reward_killers(&self)
        -> Option<(Vec<Uuid>, i32, i32)>
    {
        (self.status == RaidStatus::Victory).then(|| {
            (self.killers.clone(),
             omen_amplifier(self.omen_level), HERO_DURATION)
        })
    }
    /// BH124 loss penalty: on village destruction the raid
    /// leaves Bad Omen behind - (amplifier, duration ticks) for
    /// the caller to apply to players in the trigger box.
    /// None unless the raid was actually lost.
    pub fn loss_penalty(&self) -> Option<(i32, i32)> {
        (self.status == RaidStatus::Loss).then(|| {
            (omen_amplifier(self.omen_level), BAD_OMEN_DURATION)
        })
    }
    pub fn in_raid_bounds(&self, pos: BlockPos) -> bool {
        dist_sqr(self.center, pos) as f64 <= VALID_RAID_RADIUS_SQR
    }
    pub fn raider_too_far(&self, pos: BlockPos) -> bool {
        dist_sqr(self.center, pos) as f64 > RAID_REMOVAL_THRESHOLD_SQR
    }
}

/// BH124 victory reward plan ([`Raid::victory_plan`]).
#[must_use = "grant the victory plan (killers only) or BH124 is lost"]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RaidVictoryPlan {
    /// Raider killers only — bystanders get nothing.
    pub killers: Vec<Uuid>,
    pub amplifier: i32,
    pub duration_ticks: i32,
    /// Celebration fireworks over the village.
    pub fireworks: bool,
}
/// BH124 loss penalty plan ([`Raid::loss_plan`]).
#[must_use = "apply the loss plan or BH124 bad omen is lost"]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RaidLossPlan {
    pub amplifier: i32,
    pub duration_ticks: i32,
    /// Apply only inside the raid trigger box.
    pub trigger_box_only: bool,
}

/// `GiveGiftToHero` initial cooldown (Horizon brain
/// `gift()`: `until_next: 600`): a fresh villager waits
/// this many hero-visible ticks before its first gift.
pub const HERO_GIFT_INITIAL_COOLDOWN: i32 = 600;
/// `GiveGiftToHero` behaviour duration (`timed(100, 100)`):
/// the attempt times out when `now > started + 100`.
pub const HERO_GIFT_DURATION_TICKS: i64 = 100;
/// Throw delay inside the behaviour: only once
/// `now - started > 20` and the hero is close (below).
pub const HERO_GIFT_THROW_AFTER_TICKS: i64 = 20;
/// Close enough to throw: BLOCK-position squared distance
/// strictly below 25 (Horizon floors both positions first;
/// exactly 5 blocks away on one axis is NOT close).
pub const HERO_GIFT_CLOSE_DIST_SQR: i64 = 25;
/// Cooldown after any stop (given, timed out, or hero
/// lost): `600 + next_int_bound(6001)`, i.e. 600..=6600.
pub const HERO_GIFT_COOLDOWN_MIN: i32 = 600;
pub const HERO_GIFT_COOLDOWN_ROLL_BOUND: i32 = 6001;
/// Walk speed toward a far hero (`WalkTarget` speed 0.5,
/// close distance 5) for the caller's movement code.
pub const HERO_GIFT_APPROACH_SPEED: f64 = 0.5;
pub const HERO_GIFT_APPROACH_CLOSE: i32 = 5;

/// One tick of [`HeroGiftState::tick`].
#[must_use = "act on the hero gift action (approach / throw)"]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeroGiftAction {
    /// Cooldown running, no hero visible, or the attempt
    /// just stopped (cooldown already re-rolled).
    Idle,
    /// Hero visible but not close (or close but the throw
    /// delay has not passed): look at the hero and walk to
    /// within [`HERO_GIFT_APPROACH_CLOSE`] at
    /// [`HERO_GIFT_APPROACH_SPEED`].
    Approach,
    /// Throw the gift NOW: roll `loot_table`
    /// ([`Profession::hero_gift_loot_table`]) and toss the
    /// result toward the hero. Fires exactly once per
    /// attempt; the next tick stops and re-rolls cooldown.
    Throw { loot_table: &'static str },
}

/// Per-villager `GiveGiftToHero` state (BH124), pure:
/// Horizon brain behaviour as plain data. Adoption-ready —
/// ZERO production callers today, so hero gifts are not
/// live from this file alone. Caller contract, once per
/// tick per villager (including babies / unemployed /
/// nitwits — all gift):
///   * `hero_visible`: the nearest visible player HAS Hero
///     of the Village (`isHeroVisible`); a hero the villager
///     cannot see, or a visible non-hero, is `false`. The
///     cooldown only counts down on hero-visible ticks.
///   * `villager_block` / `hero_block`: floored block
///     positions (the close test is on blocks, not feet).
///   * `cooldown_roll`: fresh uniform roll in
///     `0..6001`, consumed only on the tick an attempt
///     stops; clamped, never trusted raw.
/// A clock behind `started` (reload) never throws early
/// and never times out until it catches up past the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeroGiftState {
    until_next: i32,
    started: Option<i64>,
    given: bool,
}
impl Default for HeroGiftState {
    fn default() -> Self {
        Self { until_next: HERO_GIFT_INITIAL_COOLDOWN,
               started: None, given: false }
    }
}
impl HeroGiftState {
    pub fn new() -> Self { Self::default() }
    /// Hero-visible ticks until the next attempt may start
    /// (0 while an attempt is running).
    pub fn until_next(&self) -> i32 { self.until_next }
    pub fn is_running(&self) -> bool { self.started.is_some() }
    fn stop(&mut self, cooldown_roll: i32) -> HeroGiftAction {
        self.started = None;
        self.given = false;
        self.until_next = HERO_GIFT_COOLDOWN_MIN
            + cooldown_roll.clamp(0, HERO_GIFT_COOLDOWN_ROLL_BOUND - 1);
        HeroGiftAction::Idle
    }
    pub fn tick(&mut self, now: i64, profession: Profession,
                baby: bool, hero_visible: bool,
                villager_block: BlockPos, hero_block: BlockPos,
                cooldown_roll: i32) -> HeroGiftAction
    {
        let Some(started) = self.started else {
            // can_start: no hero, no countdown (Horizon
            // returns before decrementing).
            if !hero_visible { return HeroGiftAction::Idle; }
            if self.until_next > 0 {
                self.until_next -= 1;
                return HeroGiftAction::Idle;
            }
            self.started = Some(now);
            self.given = false;
            return HeroGiftAction::Approach;
        };
        if self.given || !hero_visible
            || now > started.saturating_add(HERO_GIFT_DURATION_TICKS)
        {
            return self.stop(cooldown_roll);
        }
        let close = dist_sqr(villager_block, hero_block)
            < HERO_GIFT_CLOSE_DIST_SQR;
        if close
            && now.saturating_sub(started)
                > HERO_GIFT_THROW_AFTER_TICKS
        {
            self.given = true;
            return HeroGiftAction::Throw {
                loot_table: profession.hero_gift_loot_table(baby),
            };
        }
        HeroGiftAction::Approach
    }
    /// Persistable snapshot `(until_next, started, given)`
    /// for the caller's save record; restore with
    /// [`Self::from_save`]. A running attempt restored after
    /// a restart keeps its start tick, so the 100-tick
    /// timeout still applies from the original start.
    pub fn to_save(&self) -> (i32, Option<i64>, bool) {
        (self.until_next, self.started, self.given)
    }
    /// Restore [`Self::to_save`], sanitised: cooldown clamps
    /// to `0..=6600` (the re-roll range), and a running
    /// attempt carries no cooldown (it is re-rolled on stop).
    pub fn from_save(saved: (i32, Option<i64>, bool)) -> Self {
        let (until_next, started, given) = saved;
        Self {
            until_next: if started.is_some() { 0 } else {
                until_next.clamp(0, HERO_GIFT_COOLDOWN_MIN
                    + HERO_GIFT_COOLDOWN_ROLL_BOUND - 1)
            },
            started,
            given: given && started.is_some(),
        }
    }
}

// ===== Hero gift live surface (runtime ids, BH124) =====
//
// Production-shaped entry points over `HeroGiftState`, the
// same shape as the BH122/BH124 runtime plans below: the
// caller feeds plain rows copied from live mobs/players and
// applies the returned action, no translation layer needed.
// STILL ZERO production callers (grep 2026-12-16) — hero
// gifts are NOT live until the integrator lands the hooks
// named after `HeroGiftRegistry`. Do not claim otherwise.

/// One weighted entry of a hero-gift loot table (the table
/// behind [`Profession::hero_gift_loot_table`], harmonised
/// from the Horizon/Java `gameplay/hero_of_the_village/*`
/// tables: one roll, uniform weight 1 unless noted).
/// `potion` is set only for fletcher tipped arrows, whose
/// count is uniform `0..=1` — a rolled 0 throws nothing
/// (vanilla empty stack), modelled by `may_be_empty`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeroGiftLootEntry {
    pub item: &'static str,
    pub weight: u32,
    pub potion: Option<&'static str>,
    pub may_be_empty: bool,
}
const fn gift_entry(item: &'static str) -> HeroGiftLootEntry {
    HeroGiftLootEntry { item, weight: 1, potion: None,
                        may_be_empty: false }
}
const fn gift_tipped(potion: &'static str) -> HeroGiftLootEntry {
    HeroGiftLootEntry { item: "minecraft:tipped_arrow",
                        weight: 1, potion: Some(potion),
                        may_be_empty: true }
}

// Tables are `static`, not `&[...]` literals in the
// function: array literals built by `gift_entry` /
// `gift_tipped` calls are not const-promoted (function
// calls never are), so returning them as `&'static`
// is E0515 (reference to a temporary).
static HERO_GIFT_BABY: &[HeroGiftLootEntry] =
    &[gift_entry("minecraft:poppy")];
static HERO_GIFT_NONE_NITWIT: &[HeroGiftLootEntry] =
    &[gift_entry("minecraft:wheat_seeds")];
static HERO_GIFT_ARMORER: &[HeroGiftLootEntry] =
    &[
            gift_entry("minecraft:chainmail_helmet"),
            gift_entry("minecraft:chainmail_chestplate"),
            gift_entry("minecraft:chainmail_leggings"),
            gift_entry("minecraft:chainmail_boots")];
static HERO_GIFT_BUTCHER: &[HeroGiftLootEntry] =
    &[
            gift_entry("minecraft:cooked_rabbit"),
            gift_entry("minecraft:cooked_chicken"),
            gift_entry("minecraft:cooked_porkchop"),
            gift_entry("minecraft:cooked_beef"),
            gift_entry("minecraft:cooked_mutton")];
static HERO_GIFT_CARTOGRAPHER: &[HeroGiftLootEntry] =
    &[
            gift_entry("minecraft:map"),
            gift_entry("minecraft:paper")];
static HERO_GIFT_CLERIC: &[HeroGiftLootEntry] =
    &[
            gift_entry("minecraft:redstone"),
            gift_entry("minecraft:lapis_lazuli")];
static HERO_GIFT_FARMER: &[HeroGiftLootEntry] =
    &[
            gift_entry("minecraft:bread"),
            gift_entry("minecraft:pumpkin_pie"),
            gift_entry("minecraft:cookie")];
static HERO_GIFT_FISHERMAN: &[HeroGiftLootEntry] =
    &[
            gift_entry("minecraft:cod"),
            gift_entry("minecraft:salmon")];
// Arrow weight 26 against 13 tipped arrows (one per
// potion, count uniform 0..=1): total weight 39.
static HERO_GIFT_FLETCHER: &[HeroGiftLootEntry] =
    &[
            HeroGiftLootEntry { item: "minecraft:arrow",
                                weight: 26, potion: None,
                                may_be_empty: false },
            gift_tipped("minecraft:swiftness"),
            gift_tipped("minecraft:slowness"),
            gift_tipped("minecraft:strength"),
            gift_tipped("minecraft:healing"),
            gift_tipped("minecraft:harming"),
            gift_tipped("minecraft:leaping"),
            gift_tipped("minecraft:regeneration"),
            gift_tipped("minecraft:fire_resistance"),
            gift_tipped("minecraft:water_breathing"),
            gift_tipped("minecraft:invisibility"),
            gift_tipped("minecraft:night_vision"),
            gift_tipped("minecraft:weakness"),
            gift_tipped("minecraft:poison")];
static HERO_GIFT_LEATHERWORKER: &[HeroGiftLootEntry] =
    &[gift_entry("minecraft:leather")];
static HERO_GIFT_LIBRARIAN: &[HeroGiftLootEntry] =
    &[gift_entry("minecraft:book")];
static HERO_GIFT_MASON: &[HeroGiftLootEntry] =
    &[gift_entry("minecraft:clay")];
static HERO_GIFT_SHEPHERD: &[HeroGiftLootEntry] =
    &[
            gift_entry("minecraft:white_wool"),
            gift_entry("minecraft:orange_wool"),
            gift_entry("minecraft:magenta_wool"),
            gift_entry("minecraft:light_blue_wool"),
            gift_entry("minecraft:yellow_wool"),
            gift_entry("minecraft:lime_wool"),
            gift_entry("minecraft:pink_wool"),
            gift_entry("minecraft:gray_wool"),
            gift_entry("minecraft:light_gray_wool"),
            gift_entry("minecraft:cyan_wool"),
            gift_entry("minecraft:purple_wool"),
            gift_entry("minecraft:blue_wool"),
            gift_entry("minecraft:brown_wool"),
            gift_entry("minecraft:green_wool"),
            gift_entry("minecraft:red_wool"),
            gift_entry("minecraft:black_wool")];
static HERO_GIFT_TOOLSMITH: &[HeroGiftLootEntry] =
    &[
            gift_entry("minecraft:stone_pickaxe"),
            gift_entry("minecraft:stone_axe"),
            gift_entry("minecraft:stone_hoe"),
            gift_entry("minecraft:stone_shovel")];
static HERO_GIFT_WEAPONSMITH: &[HeroGiftLootEntry] =
    &[
            gift_entry("minecraft:stone_axe"),
            gift_entry("minecraft:golden_axe"),
            gift_entry("minecraft:iron_axe")];

/// Weighted entries for a profession's hero gift (baby
/// always the baby table). Item ids are the Horizon table
/// ids; Bedrock id verification (e.g. cartographer
/// `minecraft:map`) is owed before claiming vanilla loot.
pub fn hero_gift_loot_entries(profession: Profession,
                              baby: bool)
    -> &'static [HeroGiftLootEntry]
{
    if baby { return HERO_GIFT_BABY; }
    match profession {
        Profession::None | Profession::Nitwit => HERO_GIFT_NONE_NITWIT,
        Profession::Armorer => HERO_GIFT_ARMORER,
        Profession::Butcher => HERO_GIFT_BUTCHER,
        Profession::Cartographer => HERO_GIFT_CARTOGRAPHER,
        Profession::Cleric => HERO_GIFT_CLERIC,
        Profession::Farmer => HERO_GIFT_FARMER,
        Profession::Fisherman => HERO_GIFT_FISHERMAN,
        Profession::Fletcher => HERO_GIFT_FLETCHER,
        Profession::Leatherworker => HERO_GIFT_LEATHERWORKER,
        Profession::Librarian => HERO_GIFT_LIBRARIAN,
        Profession::Mason => HERO_GIFT_MASON,
        Profession::Shepherd => HERO_GIFT_SHEPHERD,
        Profession::Toolsmith => HERO_GIFT_TOOLSMITH,
        Profession::Weaponsmith => HERO_GIFT_WEAPONSMITH,
    }
}

/// One rolled hero-gift stack, ready to spawn as a dropped
/// item. `count` is 1 for every table today (the fletcher
/// 0-count case rolls to `None`, never a 0-count stack).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeroGiftStack {
    pub item: &'static str,
    pub count: i32,
    pub potion: Option<&'static str>,
}

/// Roll a hero gift deterministically from caller RNG:
/// `loot_roll` picks the weighted entry (`% total weight`),
/// `count_roll` decides only the fletcher tipped-arrow
/// `0..=1` count (even = empty = `None`, odd = 1). Every
/// other entry ignores `count_roll` and yields count 1.
pub fn roll_hero_gift(profession: Profession, baby: bool,
                      loot_roll: u32, count_roll: u32)
    -> Option<HeroGiftStack>
{
    let entries = hero_gift_loot_entries(profession, baby);
    let total: u32 = entries.iter().map(|e| e.weight).sum();
    // Same loot_roll % total; choice via live48::weighted
    // (vendored Horizon WeightedList), fall-through None.
    let at = crate::live48::weighted::pick_index_with_u32(
        entries.len(), |i| entries[i].weight,
        loot_roll % total.max(1))?;
    let entry = &entries[at];
    if entry.may_be_empty && count_roll % 2 == 0 {
        return None;
    }
    Some(HeroGiftStack {
        item: entry.item, count: 1, potion: entry.potion })
}

/// [`roll_hero_gift`] for a stored profession id,
/// namespace-strict like
/// [`Profession::hero_gift_loot_table_for_id`]: wandering
/// trader / foreign / unknown ids roll NO gift (`None`
/// outer), distinct from a rolled-empty fletcher stack
/// (`Some(None)` inner).
pub fn roll_hero_gift_for_id(id: &str, baby: bool,
                             loot_roll: u32, count_roll: u32)
    -> Option<Option<HeroGiftStack>>
{
    Profession::from_id(id)
        .map(|p| roll_hero_gift(p, baby, loot_roll, count_roll))
}

/// Live villager row for [`HeroGiftRegistry::tick_one`],
/// copied from the mob each tick. `profession_id` is the
/// stored id (`VillagerState::profession`); an id that does
/// not resolve (wandering trader, foreign, unknown) never
/// gifts and drops any held state. `eye_height` is the
/// mob's eye offset (caller: `height * 0.9`); non-finite or
/// out-of-range values fall back to the adult 1.62.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeroGiftVillager<'a> {
    pub runtime_id: i64,
    pub profession_id: &'a str,
    pub baby: bool,
    pub position: [f64; 3],
    pub eye_height: f64,
    pub dimension: i32,
    pub alive: bool,
}

/// Live player row for hero selection. Pass EVERY player
/// the villager can currently see (`visible` = the sensor /
/// line-of-sight verdict, range folded in by the caller),
/// not only heroes: Horizon reads the NEAREST visible
/// player and gifts only if THAT player has Hero of the
/// Village — a nearer visible non-hero blocks the gift
/// even with a hero behind them. `hero_level` is
/// `effect_level("hero_of_the_village")` (0 = no effect).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeroGiftPlayer {
    pub runtime_id: i64,
    pub position: [f64; 3],
    pub dimension: i32,
    pub hero_level: i32,
    pub visible: bool,
    pub spectator: bool,
}

/// Caller RNG for one villager tick: `cooldown` uniform in
/// `0..6001` (consumed only when an attempt stops, clamped
/// inside), `loot` / `count` consumed only on a throw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeroGiftRolls {
    pub cooldown: i32,
    pub loot: u32,
    pub count: u32,
}

/// Throw speed toward the hero (Horizon `throw_item`:
/// normalised villager->hero direction x 0.3, spawned at
/// eye height - 0.3).
pub const HERO_GIFT_THROW_SPEED: f64 = 0.3;
/// Dropped-item pickup delay for a thrown gift (the
/// entities drop convention).
pub const HERO_GIFT_PICKUP_DELAY: i32 = 10;

/// One tick of [`HeroGiftRegistry`] in live runtime ids.
#[must_use = "apply the hero gift action (approach / throw) or gifts never happen"]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HeroGiftRuntimeAction {
    /// Cooldown running, no hero is the nearest visible
    /// player, attempt just stopped, or the row was
    /// invalid (non-positive id, dead, non-finite position,
    /// unresolvable profession — state dropped).
    Idle { villager_id: i64 },
    /// Look at the hero; walk toward `target` at `speed`
    /// stopping `close` blocks out only when `walk` (hero
    /// not yet within throwing distance — when close, the
    /// throw delay is still running and the villager must
    /// not walk into the hero).
    Approach {
        villager_id: i64,
        hero_id: i64,
        target: [f64; 3],
        speed: f64,
        close: i32,
        walk: bool,
    },
    /// Throw NOW, exactly once per attempt: spawn `stack`
    /// (if `Some`; a rolled-empty fletcher gift is `None`
    /// and spawns nothing, attempt still consumed) as a
    /// dropped item at `origin` with `velocity` in
    /// `dimension`, `pickup_delay` ticks, thrower =
    /// `villager_id`. `loot_table` is the table rolled, for
    /// logging / datapack override checks.
    Throw {
        villager_id: i64,
        hero_id: i64,
        dimension: i32,
        loot_table: &'static str,
        stack: Option<HeroGiftStack>,
        origin: [f64; 3],
        velocity: [f64; 3],
        pickup_delay: i32,
    },
}

/// Nearest visible player who could be the gift hero:
/// same dimension, `visible`, not spectator, positive id,
/// finite position; nearest by feet distance (overflow-safe
/// length, so corrupt huge positions still order), ties
/// to the lowest runtime id. Returns the player only when
/// that nearest visible player actually has Hero of the
/// Village (`hero_level > 0`) — see [`HeroGiftPlayer`].
/// An invalid villager row (non-positive id, dead, or a
/// profession id that does not resolve — wandering trader,
/// foreign, unknown) has no hero: the same invalid-row rule
/// `tick_one` applies, so a direct caller cannot gift for
/// a phantom/dead/trader row either.
pub fn hero_gift_nearest_hero<'a>(villager: &HeroGiftVillager<'_>,
                                  players: &'a [HeroGiftPlayer])
    -> Option<&'a HeroGiftPlayer>
{
    if villager.runtime_id <= 0 || !villager.alive
        || Profession::from_id(villager.profession_id).is_none()
        || !villager.position.iter().all(|c| c.is_finite())
    {
        return None;
    }
    // Quartering (exact power-of-two scale) when any
    // eligible position is huge: the subtraction itself
    // overflows (`1e308 - -1e308 = inf`) before `hypot`
    // can scale, so every opposite-extreme player tied
    // at `inf` and the lowest runtime id won instead of
    // the nearest. Quartered differences stay within
    // `MAX/2` per axis, so the 3D length stays finite;
    // ordinary positions keep unscaled exact arithmetic
    // (no subnormal underflow, exact ties unchanged).
    let huge = villager.position.iter().any(|c| c.abs() > 1e150)
        || players.iter().any(|player| {
            player.visible && !player.spectator
                && player.runtime_id > 0
                && player.dimension == villager.dimension
                && player.position.iter().all(|c| c.is_finite())
                && player.position.iter().any(|c| c.abs() > 1e150)
        });
    let f = if huge { 0.25 } else { 1.0 };
    let mut best: Option<(&HeroGiftPlayer, f64)> = None;
    for player in players {
        if !player.visible || player.spectator
            || player.runtime_id <= 0
            || player.dimension != villager.dimension
            || !player.position.iter().all(|c| c.is_finite())
        {
            continue;
        }
        // Overflow-safe length, not squared distance:
        // finite-but-huge positions (corrupt/restored,
        // ~1e200 apart) squared to `inf` for EVERY player,
        // so the tie-break handed the gift to the lowest
        // runtime id instead of the nearest visible player
        // — and a nearer non-hero no longer blocked it.
        // `hypot` scales internally; ordering (and exact
        // ties at ordinary distances) is unchanged.
        let dx = player.position[0] * f - villager.position[0] * f;
        let dy = player.position[1] * f - villager.position[1] * f;
        let dz = player.position[2] * f - villager.position[2] * f;
        let dist = dx.hypot(dy).hypot(dz);
        let better = match best {
            None => true,
            Some((held, held_dist)) => dist < held_dist
                || (dist == held_dist
                    && player.runtime_id < held.runtime_id),
        };
        if better { best = Some((player, dist)); }
    }
    best.map(|(player, _)| player)
        .filter(|player| player.hero_level > 0)
}

fn hero_gift_block(position: [f64; 3]) -> BlockPos {
    [position[0].floor() as i32, position[1].floor() as i32,
     position[2].floor() as i32]
}

/// Per-villager hero-gift states keyed by runtime id, held
/// by the server across ticks (one registry, all
/// dimensions). States are created lazily on a villager's
/// first valid tick with the 600-tick initial cooldown.
#[derive(Clone, Debug, Default)]
pub struct HeroGiftRegistry {
    states: BTreeMap<i64, HeroGiftState>,
}
impl HeroGiftRegistry {
    pub fn new() -> Self { Self::default() }
    pub fn len(&self) -> usize { self.states.len() }
    pub fn is_empty(&self) -> bool { self.states.is_empty() }
    pub fn state(&self, villager_id: i64)
        -> Option<&HeroGiftState>
    {
        self.states.get(&villager_id)
    }
    /// Drop a villager's state (removal / despawn / death).
    /// Returns whether one was held. A villager who later
    /// reappears under the same id starts a fresh cooldown.
    pub fn remove(&mut self, villager_id: i64) -> bool {
        self.states.remove(&villager_id).is_some()
    }
    /// Drop every state whose id is not in `live_ids`.
    /// Returns how many were pruned.
    pub fn prune(&mut self, live_ids: &[i64]) -> usize {
        prune_registry_states(&mut self.states, live_ids)
    }
    /// Persistable snapshot, ascending runtime id:
    /// `(villager_id, until_next, started, given)` rows for
    /// [`Self::load`].
    pub fn save(&self) -> Vec<(i64, i32, Option<i64>, bool)> {
        self.states.iter().map(|(id, state)| {
            let (until_next, started, given) = state.to_save();
            (*id, until_next, started, given)
        }).collect()
    }
    /// Restore [`Self::save`] rows (sanitised per state;
    /// non-positive ids skipped, later duplicates win).
    pub fn load(&mut self,
                rows: &[(i64, i32, Option<i64>, bool)]) {
        for (id, until_next, started, given) in rows {
            if *id > 0 {
                self.states.insert(*id, HeroGiftState::from_save(
                    (*until_next, *started, *given)));
            }
        }
    }
    /// Tick ONE villager. Invalid rows (see
    /// [`HeroGiftRuntimeAction::Idle`]) drop held state and
    /// never create one, so a wandering trader ticked by
    /// mistake cannot accumulate gift state.
    pub fn tick_one(&mut self, now: i64,
                    villager: &HeroGiftVillager<'_>,
                    players: &[HeroGiftPlayer],
                    rolls: HeroGiftRolls)
        -> HeroGiftRuntimeAction
    {
        let villager_id = villager.runtime_id;
        let idle = HeroGiftRuntimeAction::Idle { villager_id };
        let Some(profession) =
            Profession::from_id(villager.profession_id)
        else {
            self.states.remove(&villager_id);
            return idle;
        };
        if villager_id <= 0 || !villager.alive
            || !villager.position.iter().all(|c| c.is_finite())
        {
            self.states.remove(&villager_id);
            return idle;
        }
        let hero = hero_gift_nearest_hero(villager, players);
        let villager_block = hero_gift_block(villager.position);
        let hero_block = hero
            .map(|h| hero_gift_block(h.position))
            .unwrap_or(villager_block);
        let state = self.states.entry(villager_id)
            .or_insert_with(HeroGiftState::new);
        match state.tick(now, profession, villager.baby,
                         hero.is_some(), villager_block,
                         hero_block, rolls.cooldown)
        {
            HeroGiftAction::Idle => idle,
            HeroGiftAction::Approach => {
                // Approach only fires with a hero visible.
                let Some(hero) = hero else { return idle };
                HeroGiftRuntimeAction::Approach {
                    villager_id,
                    hero_id: hero.runtime_id,
                    target: hero.position,
                    speed: HERO_GIFT_APPROACH_SPEED,
                    close: HERO_GIFT_APPROACH_CLOSE,
                    walk: dist_sqr(villager_block, hero_block)
                        >= HERO_GIFT_CLOSE_DIST_SQR,
                }
            }
            HeroGiftAction::Throw { loot_table } => {
                let Some(hero) = hero else { return idle };
                let eye = if villager.eye_height.is_finite()
                    && (0.1..=3.0).contains(&villager.eye_height)
                { villager.eye_height } else { 1.62 };
                let origin = [villager.position[0],
                              villager.position[1] + eye - 0.3,
                              villager.position[2]];
                // Overflow-safe: both block positions can
                // saturate to i32::MAX (passing the close
                // test) while the feet are ~1e308 apart, and
                // the naive delta/length then gave inf/inf.
                let velocity = throw_velocity(
                    villager.position, hero.position,
                    HERO_GIFT_THROW_SPEED);
                HeroGiftRuntimeAction::Throw {
                    villager_id,
                    hero_id: hero.runtime_id,
                    dimension: villager.dimension,
                    loot_table,
                    stack: roll_hero_gift(profession,
                                          villager.baby,
                                          rolls.loot, rolls.count),
                    origin,
                    velocity,
                    pickup_delay: HERO_GIFT_PICKUP_DELAY,
                }
            }
        }
    }
    /// Tick every villager row once, in row order, then
    /// prune states for ids absent from `villagers` (dead /
    /// removed / unloaded villagers lose their cooldown —
    /// pass every live villager, or use
    /// [`Self::tick_one`] + [`Self::remove`] if the caller
    /// ticks a subset). Duplicate villager ids: the first
    /// row ticks, later duplicates are `Idle` and do not
    /// double-count the cooldown. `rolls` is called once
    /// per ticked villager with its runtime id, so each
    /// villager draws independent RNG.
    #[must_use = "apply every hero gift action or gifts never happen"]
    pub fn tick_all(&mut self, now: i64,
                    villagers: &[HeroGiftVillager<'_>],
                    players: &[HeroGiftPlayer],
                    mut rolls: impl FnMut(i64) -> HeroGiftRolls)
        -> Vec<HeroGiftRuntimeAction>
    {
        let mut seen = SeenIds::new();
        let mut actions = Vec::with_capacity(villagers.len());
        for villager in villagers {
            if !seen.insert(villager.runtime_id) {
                actions.push(HeroGiftRuntimeAction::Idle {
                    villager_id: villager.runtime_id });
                continue;
            }
            let villager_rolls = rolls(villager.runtime_id);
            actions.push(self.tick_one(now, villager, players,
                                       villager_rolls));
        }
        self.prune(seen.as_slice());
        actions
    }
}

// Hero gift production boundary (exact owed hooks; this
// lane owns villager.rs only, the integrator applies):
//
// server.rs:
// 1. Hold ONE `hero_gifts: HeroGiftRegistry` beside the POI
//    managers; `save()`/`load()` with the world save if
//    cooldowns must survive restart (optional: dropping
//    them only delays first gifts by <=600 hero-visible
//    ticks).
// 2. Per tick (after entity tick, all dimensions): build
//    `HeroGiftVillager` rows for every live `villager` mob
//    (runtime_id, `villager.profession`, baby, position,
//    eye_height = height*0.9, dimension, alive = !dead) and
//    `HeroGiftPlayer` rows per dimension — `hero_level` from
//    `Player::effect_level("hero_of_the_village")` (PlayerView
//    does not carry it today: add the field or read players
//    directly), `visible` from the villager sensor / LOS
//    verdict (NOT every online player: visible folds in the
//    sensor range), spectator from gamemode. Call
//    `tick_all(now, &rows, &players, |_| rolls_from_rng())`.
//    Villagers in unloaded chunks must either be included
//    or ticked via `tick_one`, else tick_all prunes them.
// 3. Apply actions: Approach -> look at hero + walk target
//    (speed/close from the action) only when `walk`, and do
//    not let it override panic/sleep/trading goals (brain
//    priority is the integrator's call, name it in the
//    commit); Throw -> spawn the stack as an ItemEntity at
//    origin/velocity/dimension/pickup_delay with thrower =
//    villager, applying `potion` for tipped arrows (skip
//    spawn when stack is None). Idle -> nothing.
// 4. On mob removal/death the next tick_all prunes; if a
//    subset is ticked, call `remove(runtime_id)` there.
//
// Named limits, do not assume: loot ids are the Horizon/
// Java tables (Bedrock `minecraft:map`, wool ids, tipped-
// arrow potion aux all need BDS verification); the visible
// sensor range/LOS rule is the caller's and decides who
// counts as nearest visible; approach movement vs the
// existing villager goal stack is unproven until wired and
// phone-tested. None of this is phone-verified.

// ===== Hero discount production boundary (exact patch spec) =====
//
// Villager side is DONE above: `HeroDiscount` (one clamped
// `0..=5` read, `Default` = hero 0), `price_with` /
// `satisfied_by_hero` / `TraderState::peek_price` +
// `execute_priced` (peek and charge from the same read).
// LANDED server-side in a different shape than the spec
// below (2026-12-16 refresh): server.rs `hero_discount` +
// `trade_peek` reprice via `bedrock_trade_price` from one
// read and `execute_trade_for` charges the peeked price,
// so Hero DOES move prices live. The spec below is kept
// as the entities-side cleanup still owed (its
// `price_with_hero` is still unclamped underneath the
// server reprice); it is no longer the live-price blocker.
// This lane owns villager.rs only; the integrator applies:
//
// entities.rs:
// 1. `TradeOffer::price_with_hero`: clamp first line —
//    `let hero_level =
//    crate::villager::HeroDiscount::new(hero_level).level();`
//    (today unclamped: hero 99 over-discounts to the 1
//    floor; vanilla caps at V/55%). Keep `price()` as the
//    hero-0 wrapper.
// 2. Thread the read, old signatures kept as default
//    wrappers so every existing caller compiles unchanged:
//    `trade_ui_data_with_hero(e: &Mob, player: i64, hero:
//    HeroDiscount)` = today's `trade_ui_data` body with
//    `o.price(reputation)` -> `o.price_with_hero(
//    reputation, hero.level())`; `trade_ui_data(e, player)`
//    becomes `trade_ui_data_with_hero(e, player,
//    HeroDiscount::default())`. Same shape for
//    `execute_trade_with_hero(state, index, player, hero)`
//    (`paid = offer.price_with_hero(reputation,
//    hero.level())`) + `execute_trade` default wrapper.
//    `villager_can_trade` unchanged (existence check only,
//    hero 0 via the wrapper). After: grep `\.price(` —
//    zero live trade-path callers may remain (tests only).
//
// server.rs:
// 3. Import: add `HeroDiscount` to the existing
//    `use crate::villager::{...}` list.
// 4. `open_trade`: read ONCE before the mob search —
//    `let hero = HeroDiscount::new(self.players.get(&addr)
//    .map(|p| p.effect_level("hero_of_the_village"))
//    .unwrap_or(0));` (`effect_level` is amplifier+1,
//    0 absent — exactly `HeroDiscount::new` semantics) —
//    and call `entities::trade_ui_data_with_hero(m,
//    player_id, hero)`.
// 5. `execute_trade_for`: read `hero` the same way ONCE,
//    pass that same value to BOTH the peek
//    `trade_ui_data_with_hero` (can-pay check) and
//    `execute_trade_with_hero` (charge). This is the one
//    correctness trap: peek and charge must agree, or a
//    player whose effect expires between UI open and
//    click is charged a different price than the can-pay
//    check validated. The trailing `open_trade` refresh
//    re-reads, so the refreshed window shows post-trade
//    prices at the then-current level.
// 6. Tests (entities.rs): 24-count fixture reads 17 @hero
//    I and 11 @hero V in `trade_ui_data_with_hero`;
//    `execute_trade_with_hero` @V charges `paid == 11`;
//    hero 0/default unchanged; hero 99 == hero V price.
//
// Named limits, do not assume: whether Hero discount
// applies to wandering-trader offers is unverified
// against BDS (`trade_ui_data` serves both; if BDS says
// no, gate at the server read — `hero =
// HeroDiscount::default()` for `wandering_trader` — not
// in the formula). Effect expiring/granted while the
// window is open leaves the UI stale until reopen/
// refresh; the charge is always the live read (step 5).
// Bystander heroes (BH124, below) mean the wrong players
// currently hold the effect; wiring the discount makes
// that player-visible — do not claim raid pricing
// vanilla until both land. None of this is
// phone-verified.
//
// ============ BH122-124 production boundary (runtime ids) ============
//
// The plans above speak this file's plain-data ids (`u64`
// villagers, `Uuid` players); the live server/entities path
// speaks runtime ids (`i64` mob/player, gossip keyed by player
// runtime id in `entities::VillagerState::add_gossip`). The
// adapters below are the production-shaped entry points, so
// adopting BH122-124 is a call-site change, not a translation
// layer in server.rs. STILL ZERO production callers (grep
// 2026-12-16) — exact owed hooks, by lane:
//
// BH122 (cure discount): entities' golden-apple cure start
//   does not record WHO cured, and `conversion_tick` cure
//   completion emits no cure event (its comment says the
//   gossip is "the server's to grant"). Owed: store the curer
//   runtime id at apple use, surface (cured runtime, curer
//   runtime) on completion; server builds the same-dimension
//   villager roster `(runtime_id, floor pos)`, calls
//   `cure_discount_plan_runtime`, and for each grant calls
//   `add_gossip(curer, Major/MinorPositive, 25)`
//   (`REPUTATION_CHANGE_PER_EVENT`) on that villager.
// BH123 (raid omen): server.rs `tick_raids` inlines its own
//   version — trigger is 64x23x64 around ANY villager (not a
//   village centre / `PoiManager::is_village`), 1 s poll,
//   expiry inferred from `raid_omen` effect remaining <= 20,
//   boss bar shown dimension-wide (`raid_bossbar_contains`
//   unused). Owed: drive conversion/expiry through
//   `raid_omen_on_village_entry` + `RaidOmenWindow` (or keep
//   the effect timer and adopt only the box checks), gate the
//   boss bar per player with `raid_bossbar_contains`, verify
//   milk clear-all really removes `raid_omen`.
// BH124 (victory/loss): live `entities::tick_raid` registers
//   EVERY player within 64 blocks as a hero and server grants
//   Hero of the Village to all of them — bystanders included,
//   the opposite of BH124; `RaidAction::Loss` only broadcasts
//   text (no Bad Omen left behind, no fireworks/gifts).
//   Owed: entities tracks raider killers (player runtime id
//   on tagged-raider death), victory grants via
//   `raid_victory_plan_runtime(killers, omen_level)` +
//   fireworks + profession gifts, loss applies
//   `raid_loss_plan_runtime(omen_level)` Bad Omen to players
//   inside `raid_trigger_contains(center, pos)`.

/// BH122 grant list in live runtime ids: `(villager runtime
/// id, gossip event)` — cured first (major-positive), then
/// nearby nearest-first (minor-positive). Apply each with
/// `add_gossip(curer_runtime, event kind, 25)`.
#[must_use = "apply every BH122 grant or the cure discount is lost"]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CureDiscountRuntimePlan {
    pub cured_id: i64,
    pub grants: Vec<(i64, ReputationEvent)>,
}
/// Build the BH122 plan from the live roster of
/// `(villager runtime id, block pos)`. Non-positive runtime
/// ids are rejected (never wrapped, cf. [`poi_holder_id`]);
/// `None` if the cured id is invalid or not in the roster.
pub fn cure_discount_plan_runtime(cured_id: i64,
                                  roster: &[(i64, BlockPos)])
    -> Option<CureDiscountRuntimePlan>
{
    let cured = poi_holder_id(cured_id)?;
    let roster_u64: Vec<(u64, BlockPos)> = roster.iter()
        .filter_map(|(id, pos)| poi_holder_id(*id).map(|id| (id, *pos)))
        .collect();
    let plan = cure_discount_plan(cured, &roster_u64)?;
    let mut grants = vec![(cured_id,
                            ReputationEvent::ZombieVillagerCured)];
    grants.extend(plan.nearby.iter().filter_map(|id| {
        poi_runtime_id(*id).map(|id| {
            (id, ReputationEvent::ZombieVillagerCuredNearby)
        })
    }));
    Some(CureDiscountRuntimePlan { cured_id, grants })
}

/// BH124 victory in live runtime ids (see boundary docs).
#[must_use = "grant hero to these killers only, plus fireworks"]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RaidVictoryRuntimePlan {
    /// Raider killers only, deduped, positive runtime ids.
    pub killers: Vec<i64>,
    pub amplifier: i32,
    pub duration_ticks: i32,
    pub fireworks: bool,
}
/// Victory plan from the live raid's killer list + omen level
/// (entities `Raid::omen_level`); bystanders are the caller's
/// to exclude — pass killers, not heroes/nearby players.
pub fn raid_victory_plan_runtime(killers: &[i64], omen_level: i32)
    -> RaidVictoryRuntimePlan
{
    let mut deduped: Vec<i64> = Vec::new();
    for id in killers.iter().copied().filter(|id| *id > 0) {
        if !deduped.contains(&id) { deduped.push(id); }
    }
    RaidVictoryRuntimePlan {
        killers: deduped,
        amplifier: omen_amplifier(omen_level),
        duration_ticks: HERO_DURATION,
        fireworks: true,
    }
}
/// BH124 loss plan from the live raid's omen level; apply
/// Bad Omen only to players inside the trigger box
/// ([`raid_trigger_contains`]).
pub fn raid_loss_plan_runtime(omen_level: i32) -> RaidLossPlan {
    RaidLossPlan {
        amplifier: omen_amplifier(omen_level),
        duration_ticks: BAD_OMEN_DURATION,
        trigger_box_only: true,
    }
}

/// Horn position: 13 blocks from player toward centre, heard <=64 or in raid.
pub fn raid_horn_at(player: [f64; 3], center: BlockPos, in_raid: bool)
    -> Option<[f64; 3]> {
    // Non-finite player position is corrupt caller state:
    // NaN distance passes both gates below (`> 64` and
    // `== 0` are false) and would emit a NaN horn position
    // for the caller to play a sound at.
    if !player.iter().all(|c| c.is_finite()) { return None; }
    let dx = f64::from(center[0]) - player[0];
    let dz = f64::from(center[2]) - player[2];
    let distance = (dx * dx + dz * dz).sqrt();
    if distance > 64.0 && !in_raid { return None; }
    if distance == 0.0 { return Some(player); }
    // Scaled unit step, not `13.0 / distance`: a subnormal
    // distance (player a hair off centre) makes that ratio
    // inf and `inf * dx` an infinite horn position, while a
    // huge distance overflows `dx * dx` to inf above (the
    // gate still reads correctly: inf > 64, and in-raid the
    // 13-block step is below f64 resolution at that range).
    let step = throw_velocity(
        [player[0], 0.0, player[2]],
        [f64::from(center[0]), 0.0, f64::from(center[2])],
        13.0);
    Some([player[0] + step[0], player[1],
          player[2] + step[2]])
}

/// Bad Omen -> Raid Omen conversion on entering a village (1.21):
/// amplifier preserved, duration 30s raid omen window in Bedrock terms
/// is caller effect state; here just the level math.
pub fn raid_omen_level(bad_omen_amplifier: i32) -> i32 {
    // Clamp before the +1: i32::MAX must give omen V, not overflow.
    bad_omen_amplifier.clamp(0, MAX_OMEN_LEVEL - 1) + 1
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;
    const P: Uuid = [1, 2, 3, 4];

    #[test]
    fn poi_block_map_and_tickets() {
        assert_eq!(poi_for_block("minecraft:blast_furnace", false), Some(PoiType::Armorer));
        assert_eq!(poi_for_block("minecraft:bell", false), Some(PoiType::Meeting));
        // Bedrock bed is minecraft:bed (colour in aux/meta), head
        // part only; Java coloured ids are not Bedrock blocks.
        assert_eq!(poi_for_block("minecraft:bed", true), Some(PoiType::Home));
        assert_eq!(poi_for_block("minecraft:bed", false), None);
        assert_eq!(poi_for_block("minecraft:red_bed", true), None);
        assert_eq!(poi_for_block("minecraft:stone", false), None);
        assert_eq!(PoiType::Meeting.max_tickets(), 32);
        assert_eq!(PoiType::Meeting.valid_range(), 6);
        assert_eq!(PoiType::Beehive.max_tickets(), 0);
        assert_eq!(PoiType::from_id("minecraft:home"), Some(PoiType::Home));
        assert!(PoiType::Farmer.is_job() && !PoiType::Home.is_job());
    }

    #[test]
    fn poi_claim_nearest_village() {
        let mut m = PoiManager::new();
        let _ = m.register_block([0, 64, 0], "minecraft:composter", false);
        let _ = m.register_block([10, 64, 0], "minecraft:composter", false);
        let _ = m.register_block([2, 64, 0], "minecraft:bell", false);
        for i in 0..3 {
            let _ = m.register_block([i, 64, 5], "minecraft:bed", true);
            assert!(m.claim([i, 64, 5], 100 + i as u64));
        }
        assert_eq!(m.nearest_free([1, 64, 0], PoiType::Farmer, POI_SEARCH_RADIUS),
                   Some([0, 64, 0]));
        assert!(m.claim([0, 64, 0], 7));
        assert!(!m.claim([0, 64, 0], 8), "job site single ticket");
        assert_eq!(m.nearest_free([1, 64, 0], PoiType::Farmer, 48), Some([10, 64, 0]));
        assert!(m.is_village([0, 64, 0]));
        assert!(m.golem_summon_ready([0, 64, 0]));
        let _ = m.release_all(7);
        assert_eq!(m.claimed_by(7, PoiType::Farmer), None);
        let _ = m.register_block([0, 64, 0], "minecraft:stone", false);
        assert_eq!(m.get([0, 64, 0]), None, "block removed clears POI");
    }

    #[test]
    fn profession_tables() {
        assert_eq!(Profession::ALL.len(), 15);
        assert_eq!(Profession::Farmer.bedrock_variant(), 1);
        assert_eq!(Profession::Nitwit.bedrock_variant(), 14);
        assert_eq!(Profession::Librarian.workstation(), Some("minecraft:lectern"));
        assert_eq!(Profession::Librarian.poi(), Some(PoiType::Librarian));
        assert_eq!(PoiType::Librarian.profession(), Some(Profession::Librarian));
        assert!(!Profession::Nitwit.can_trade() && Profession::Cleric.can_trade());
        // `level_for_xp` thresholds are pinned by the canonical
        // owner's tests (`villager_level`), not restated here.
        assert_eq!(profession_after_job_loss(Profession::Farmer, 0, 1), Profession::None);
        assert_eq!(profession_after_job_loss(Profession::Farmer, 5, 1), Profession::Farmer);
    }

    #[test]
    fn trade_price_demand_reputation_hero() {
        let mut o = TradeOffer::new(1, "minecraft:wheat", 20, "minecraft:emerald", 1, 16, 2);
        assert_eq!(o.price_multiplier, 0.2);
        assert_eq!(o.price_for(0, 0), 20);
        o.demand = 10; // floor(20*10*0.2)=40 surcharge, clamp 64
        assert_eq!(o.price_for(0, 0), 60);
        o.demand = 0;
        assert_eq!(o.price_for(100, 0), 1, "floor(100*0.2)=20 discount");
        assert_eq!(o.price_for(-100, 0), 20, "Bedrock: no negative surcharge");
        assert_eq!(o.price_for(0, 1), 14, "hero I: floor(20*0.3)=6");
        assert_eq!(o.price_for(0, 5), 9, "hero V: floor(20*0.55)=11");
        let e = TradeOffer::new(1, "minecraft:emerald", 1, "minecraft:bread", 6, 16, 1);
        assert_eq!(e.price_for(0, 1), 1, "never below 1");
    }

    #[test]
    fn trade_execute_restock_demand() {
        let mut t = TraderState { unset: false, ..Default::default() };
        t.offers.push(TradeOffer::new(1, "minecraft:wheat", 20,
                                      "minecraft:emerald", 1, 2, 10));
        assert!(t.execute(0, 4).is_some());
        assert!(t.execute(0, 4).is_some());
        assert!(t.execute(0, 4).is_none(), "out of stock");
        assert_eq!(t.level(), 2);
        assert!(t.should_restock(1000, 1));
        t.restock(1000);
        assert_eq!(t.offers[0].uses, 0);
        assert_eq!(t.offers[0].demand, 2, "demand += uses-(max-uses)=2");
        assert!(!t.allowed_to_restock(2000), "second restock waits 2400");
        assert!(t.allowed_to_restock(3401));
    }

    #[test]
    fn gossip_reputation_decay_transfer() {
        let mut g = Gossips::default();
        g.add_event(P, ReputationEvent::ZombieVillagerCured); // 25->cap20, w5
        assert_eq!(g.get(P, GossipType::MajorPositive), 20);
        assert_eq!(g.reputation(P), 100);
        g.add_event(P, ReputationEvent::VillagerTraded);
        assert_eq!(g.reputation(P), 102);
        g.decay(); // major_positive 0/day, trading 2->0 discarded
        assert_eq!(g.reputation(P), 100);
        let mut other = Gossips::default();
        assert_eq!(other.transfer_from(&g, 5), 0,
                   "decayed-away entry is not a transfer");
        assert_eq!(other.get(P, GossipType::MajorPositive), 0,
                   "20-20 transfer decay discarded");
        let mut bad = Gossips::default();
        bad.add_event(P, ReputationEvent::VillagerKilled);
        assert_eq!(bad.reputation(P), -125);
        assert!(bad.is_hostile_to(P));
        bad.decay();
        assert_eq!(bad.get(P, GossipType::MajorNegative), 15);
    }

    #[test]
    fn raid_waves_omen_victory() {
        assert_eq!(raid_num_groups(1), 3);
        assert_eq!(raid_num_groups(2), 5);
        assert_eq!(raid_num_groups(3), 7);
        assert_eq!(raid_num_groups(0), 0);
        let mut r = Raid::new([0, 64, 0], 2, 42);
        assert!(r.absorb_omen(1)); // omen level 2
        assert_eq!(r.omen_level, 2);
        // Bedrock BH123: no bonus wave, no enchant odds.
        assert!(!r.has_bonus_wave());
        assert_eq!(r.enchant_odds(), 0.0);
        let wave1 = r.compose_wave(1, 2, false);
        assert!(wave1.iter().all(|s| s.kind == RaiderType::Pillager));
        assert_eq!(wave1.iter().filter(|s| s.leader).count(), 1);
        assert!((4..=6).contains(&wave1.len()), "4 + normal extra roll");
        let wave5 = r.compose_wave(5, 2, false);
        assert!(wave5.iter().any(|s| s.kind == RaiderType::Ravager
            && s.rider == Some(RaiderType::Pillager)));
        // Drive to victory: spawn all waves, clear each.
        r.add_hero(P);
        let mut spawned = 0;
        for _ in 0..100_000 {
            if r.tick(0, true).is_some() { spawned += 1; }
            if r.status == RaidStatus::Victory { break; }
        }
        assert_eq!(spawned, 5, "5 normal waves, Bedrock has no bonus");
        let (heroes, amp, dur) = r.victory_reward().unwrap();
        assert_eq!(heroes, vec![P]);
        assert_eq!((amp, dur), (1, HERO_DURATION));
        assert!(r.in_raid_bounds([96, 64, 0]));
        assert!(!r.in_raid_bounds([97, 64, 0]));
        assert!(raid_horn_at([100.0, 64.0, 0.0], [0, 64, 0], false).is_none());
        assert!(raid_horn_at([100.0, 64.0, 0.0], [0, 64, 0], true).is_some());
    }

    #[test]
    fn raid_loss_and_timeout() {
        let mut r = Raid::new([0, 64, 0], 1, 7);
        assert!(r.absorb_omen(0));
        for _ in 0..PRE_RAID_TICKS + 1 { r.tick(0, true); }
        assert_eq!(r.groups_spawned, 1);
        r.tick(3, false);
        assert_eq!(r.status, RaidStatus::Loss);
        let mut r2 = Raid::new([0, 64, 0], 3, 7);
        r2.ticks_active = RAID_TIMEOUT_TICKS - 1;
        r2.tick(5, true);
        assert_eq!(r2.status, RaidStatus::Stopped);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane_b {
    use super::*;
    #[test]
    fn horizon_poi_and_trade_price() {
        for poi in PoiType::ALL {
            assert_eq!(PoiType::from_horizon(poi.horizon()), poi);
            assert_eq!(PoiType::from_id(poi.id()), Some(poi));
        }
        assert_eq!(poi_for_block("minecraft:portal", false),
            Some(PoiType::NetherPortal));
        assert_eq!(poi_for_block("minecraft:bed", true), Some(PoiType::Home));
        assert_eq!(poi_for_block("minecraft:bed", false), None);
        assert_eq!(poi_for_block("minecraft:cauldron", false),
            Some(PoiType::Leatherworker));
        let mut offer = TradeOffer::new(1, "minecraft:emerald", 10,
            "minecraft:bread", 1, 12, 2);
        offer.demand = 3;
        offer.price_multiplier = 0.2;
        assert_eq!(offer.modified_cost(), 16);
        offer.special_price_diff = -30;
        assert_eq!(offer.modified_cost(), 1);
    }

    #[test]
    fn horizon_live_gossip_profession_poi_raid_bedrock() {
        // Profession identity/requested items from Horizon's table.
        for prof in Profession::ALL {
            assert_eq!(Profession::from_id(prof.id()), Some(prof));
            assert_eq!(Profession::from_id(
                &format!("minecraft:{}", prof.id())), Some(prof));
            assert_eq!(Profession::from_horizon_state(
                &prof.horizon_state()), Some(prof));
        }
        assert_eq!(Profession::from_id("minecraft:dragon"), None);
        assert_eq!(Profession::Farmer.requested_items(),
            horizon_client_lib::mobs::villager::farmer_items());
        assert!(Profession::Librarian.requested_items().is_empty());
        // Gossip container is Horizon's: same values both sides.
        let mut g = Gossips::default();
        g.add_event([9, 9, 9, 9], ReputationEvent::ZombieVillagerCured);
        assert_eq!(g.reputation([9, 9, 9, 9]), 100);
        assert_eq!(GossipType::from_id("major_positive"),
            Some(GossipType::MajorPositive));
        // POI village/find-first go through horizon-gameplay.
        let mut m = PoiManager::new();
        let _ = m.register_block([0, 64, 0], "minecraft:bell", false);
        assert!(m.is_village([31, 64, 0]));
        assert!(!m.is_village([32, 64, 0]));
        assert_eq!(find_first_poi_fallback(&m, [40, 64, 0], 48,
            PoiType::Meeting), Some([0, 64, 0]));
        // Bedrock restock bed rule (BH121): no bed, no restock,
        // and the clock/demand are not consumed by the refusal.
        let mut t = TraderState::default();
        t.offers.push(TradeOffer::new(1, "minecraft:wheat", 20,
            "minecraft:emerald", 1, 16, 2));
        assert!(t.execute(0, 4).is_some());
        assert!(!t.should_restock_bedrock(1000, 1, false));
        assert_eq!(t.offers[0].demand, 0);
        assert!(t.should_restock_bedrock(1000, 1, true));
    }
}

// ---------------------------------------------------------------------------
// BH lane 4 + ENTITIES-LIVE: horizon-gameplay adapter boundary
// for villagers / trade / POI.
//
// HONEST STATUS — read before claiming anything is "wired":
// * `build.rs` sets `--cfg bedrock_horizon_gameplay` by default
//   (opt-out BH_NO_HORIZON_GAMEPLAY=1), so `DirectVillagerGameplay`
//   compiles in. It is instantiated live in exactly one place:
//   entities.rs' 200-tick villager social pass
//   (`horizon_villager_social_tick`), over `BedrockHorizonLevel`,
//   calling ONLY `reputation_tick`, `meet` in both directions
//   per pair (Horizon meet is one-way: a hears b), farmer
//   `work_at_composter` (bread+compost inside Horizon), and
//   `golem_check(id, 5)`. The server tick does not call this
//   trait anywhere else. Two villager systems are ALSO live but
//   bypass this adapter entirely: entities.rs'
//   `horizon_mob_loot_tick` calls `villagers::villager_pickups`
//   and `villager_reputation_tick` directly on its own level —
//   so adapter `pickups`/`reputation_tick` counts (always 0
//   direct) are not the live pickup/reputation path's counts.
// * NOT run through the adapter, exact blockers: birth (the
//   free-bed gate IS live, but on the Bedrock path:
//   entities' `villager_birth_bed` calls this file's
//   `pick_free_birth_bed` over a name-only bed scan, so no
//   free extra bed = no birth; Horizon's `villager_birth`
//   itself still does not run through the adapter),
//   wandering-trader spawner (the trader clock is LIVE:
//   server.rs holds one `DirectVillagerState`, loads/ticks/
//   resolves/persists it per overworld tick in the default
//   build, fallback `TraderSpawnerState` idle there and live
//   only opt-out; there is still no `TraderLevel` impl, but
//   placement is adopted: entities' `wandering_trader_spawn`
//   runs this file's trader spawn plan live, bell closure
//   over the threaded server `PoiManager` — see the
//   spawner hook at `TraderSpawnerState`. Siege:
//   decision AND zombie spawning are wired server-side
//   (`tick_village_siege` on the held state, 20 zombies —
//   see file header; Java/Horizon only, Bedrock vanilla
//   has no zombie siege, EXBY option A: off by default
//   behind the `village-siege` opt-in)), bonemeal
//   (no crop position in the
//   pass), and by signature `villager_throw`/
//   `wandering_trader::nearest_bell` (horizon-client `&Mob` /
//   `ItemStack` / `&World` types the Bedrock side does not carry;
//   `villager_murdered` is wired in entities.rs over a
//   witness-filtered shadow level, bypassing this adapter);
//   direct `nearest_bell` here is gameplay's pure `find_first_poi`
//   over this file's POI records, itself uncalled live).
// * Live in every build: POI classification and merchant price
//   arithmetic above call vendored Horizon through
//   `crate::horizon_adapter`. There is no merchant/trade module
//   in `horizon-gameplay`; offers/prices live in
//   `horizon-core::trading`, so the direct trade hook is
//   `villager_trade_pending` + reputation, not an offer table.
// * The fallback (`BedrockVillagerAdapter` over `VillagerWorld`)
//   is adapted logic from the sections above — NOT a Horizon
//   copy — and runs only in opt-out builds / tests; entities.rs
//   has its own Bedrock social fallback for that mode.
// ---------------------------------------------------------------------------

/// True in a default build (`build.rs` emits the cfg;
/// BH_NO_HORIZON_GAMEPLAY=1 makes it false). Scope is the header
/// above: social-pass systems + trader clock live, siege
/// decision + zombie spawning wired server-side on the held
/// state but off by default (Java/Horizon only, not Bedrock
/// vanilla — EXBY option A opt-in, see header).
#[allow(unexpected_cfgs)]
pub const VILLAGER_GAMEPLAY_WIRED: bool = cfg!(bedrock_horizon_gameplay);

/// Villager inventory slots (Horizon `Ext::can_add`/`add_item`:
/// `inventory.len() < 8`, existing non-full stacks still fill).
pub const VILLAGER_INVENTORY_SLOTS: usize = 8;

/// One villager as plain Bedrock data (the fallback's entity; the
/// direct path runs on Horizon's own mob state instead).
#[derive(Clone, Debug, PartialEq)]
pub struct VillagerActor {
    pub id: u64,
    pub pos: BlockPos,
    pub profession: Profession,
    pub trader: TraderState,
    pub gossips: Gossips,
    pub bed: Option<BlockPos>,
    pub job_site: Option<BlockPos>,
    pub sleeping: bool,
    /// Attacker UUIDs queued since the last reputation tick
    /// (`villagers::villager_reputation_tick` drains Horizon's queue).
    pub pending_hurt_by: Vec<Uuid>,
    pub last_traded_player: Option<Uuid>,
    pub inventory: Vec<(&'static str, i32)>,
    /// Horizon `Ext::food_level`: digested food points (see
    /// [`VillagerActor::eat_and_digest`]); may go negative.
    pub food_level: i32,
    /// Horizon `Ext::last_gossip_time`: gossip transfers are
    /// gated to once per 1200 ticks (see `can_gossip`). A
    /// fresh actor starts at -1200 (Horizon's ext defaults to
    /// 0, but its clock is already past 1200 when villagers
    /// meet; the fallback clock starts at 0, so -1200 keeps a
    /// fresh pair able to gossip at t=0 exactly once).
    pub last_gossip_time: i64,
}
impl VillagerActor {
    pub fn new(id: u64, pos: BlockPos, profession: Profession) -> Self {
        Self { id, pos, profession, trader: TraderState::default(),
            gossips: Gossips::default(), bed: None, job_site: None,
            sleeping: false, pending_hurt_by: Vec::new(),
            last_traded_player: None, inventory: Vec::new(),
            food_level: 0, last_gossip_time: -1200 }
    }
    pub fn count_item(&self, item: &str) -> i32 {
        // Saturating, corrupt non-positive slots count as empty:
        // a restored count must not overflow the bread gate.
        self.inventory.iter().filter(|(i, _)| *i == item)
            .fold(0i32, |total, (_, c)| {
                total.saturating_add((*c).max(0))
            })
    }
    /// Horizon `Ext::can_add` harmonized (64-stack Bedrock
    /// boundary): a free slot, or a same-item stack with room.
    /// A full 8-slot inventory takes nothing new, however
    /// wanted the item is.
    pub fn can_add(&self, item: &str) -> bool {
        // Occupied slots, not raw length: a corrupt
        // non-positive slot is empty everywhere else in
        // this impl (count/food/eat), so it must not hold
        // one of the 8 slots forever against a different
        // item. `add_item` reuses such a slot in place.
        self.inventory.iter().filter(|(_, c)| *c > 0).count()
            < VILLAGER_INVENTORY_SLOTS
            || self.inventory.iter()
                .any(|(i, c)| *i == item && *c < 64)
    }
    /// Horizon `Ext::add_item` harmonized: fill same-item
    /// stacks first, then new slots up to
    /// [`VILLAGER_INVENTORY_SLOTS`]; returns the leftover that
    /// did not fit (the caller keeps it in the world — a
    /// pickup must not delete the un-fitted remainder).
    pub fn add_item(&mut self, item: &'static str, mut count: i32) -> i32 {
        if count <= 0 { return 0; }
        for (i, c) in &mut self.inventory {
            if *i == item && *c < 64 {
                // Corrupt non-positive slot = empty slot.
                *c = (*c).max(0);
                let take = (64 - *c).min(count);
                *c += take;
                count -= take;
                if count == 0 { return 0; }
            }
        }
        // New stacks count against occupied slots (see
        // `can_add`): push while there is raw room, else
        // reuse the first corrupt non-positive slot in
        // place, preserving slot order for eat/share.
        let mut occupied = self.inventory.iter()
            .filter(|(_, c)| *c > 0).count();
        while count > 0 && occupied < VILLAGER_INVENTORY_SLOTS {
            let take = count.min(64);
            if self.inventory.len() < VILLAGER_INVENTORY_SLOTS {
                self.inventory.push((item, take));
            } else if let Some(slot) = self.inventory.iter_mut()
                .find(|(_, c)| *c <= 0)
            {
                *slot = (item, take);
            } else {
                break;
            }
            occupied += 1;
            count -= take;
        }
        count
    }
    pub fn remove_item(&mut self, item: &str, mut count: i32) -> i32 {
        if count <= 0 { return 0; }
        let mut removed = 0;
        for (i, c) in &mut self.inventory {
            if *i == item && *c > 0 && count > 0 {
                let take = (*c).min(count);
                *c -= take;
                count -= take;
                removed += take;
            }
        }
        self.inventory.retain(|(_, c)| *c > 0);
        removed
    }
    /// `Villager.wantsToPickUp` (Horizon item-sense/pickup):
    /// profession-requested items plus villager food
    /// (`food_points > 0`), and only when the 8-slot
    /// inventory can take it. Wheat/bone meal reach a farmer
    /// through requested items, not the food table; apple
    /// and emerald are NOT picked up (Horizon's registry
    /// gives apple no `villager_food` component).
    pub fn wants_to_pick_up(&self, item: &str) -> bool {
        self.can_add(item)
            && (self.profession.requested_items().contains(&item)
                || food_points(item) > 0)
    }
    /// Horizon `Ext::food_in_inventory`: total villager-food
    /// points held (corrupt non-positive slots count empty,
    /// saturating so a restored stack cannot overflow).
    pub fn food_in_inventory(&self) -> i32 {
        self.inventory.iter().fold(0i32, |total, (item, count)| {
            total.saturating_add(
                food_points(item).saturating_mul((*count).max(0)))
        })
    }
    /// Horizon `Ext::has_excess_food` (>= 24 points: shares).
    pub fn has_excess_food(&self) -> bool {
        self.food_in_inventory() >= 24
    }
    /// Horizon `Ext::wants_more_food` (< 12 points).
    pub fn wants_more_food(&self) -> bool {
        self.food_in_inventory() < 12
    }
    /// Total food points held: digested `food_level` plus
    /// food still in inventory — the same pool the live
    /// entities path maintains as `VillagerState.food_level`
    /// (`ext.food_level + inv_food` at sync-in) and keys
    /// breeding willingness on. Saturating; a corrupt
    /// negative `food_level` (post-digest debt) subtracts,
    /// exactly as that pool would.
    pub fn food_points_pool(&self) -> i32 {
        self.food_level
            .saturating_add(self.food_in_inventory())
    }
    /// Willing to breed (food half): the canonical owner's
    /// [`villager_willing_to_breed`] over
    /// [`Self::food_points_pool`] (>= 12: 3 bread, or 12
    /// carrots/potatoes/beetroots, digested or held).
    /// Age/cooldown gate mating itself, not this verdict,
    /// which is what the trade orb keys on.
    pub fn willing_to_breed(&self) -> bool {
        villager_willing_to_breed(self.food_points_pool())
    }
    /// Horizon `Ext::eat_and_digest`, verbatim order: eat
    /// food in slot order (bulk per stack, same result as
    /// Horizon's one-at-a-time inner loop) until
    /// `food_level` reaches 12, then digest 12 points
    /// (the level may go negative — a hungry partner still
    /// digests, exactly as Horizon/vanilla).
    pub fn eat_and_digest(&mut self) {
        if self.food_level < 12 {
            let mut i = 0;
            while self.food_level < 12 && i < self.inventory.len() {
                let points = food_points(self.inventory[i].0);
                if points <= 0 {
                    i += 1;
                    continue;
                }
                if self.inventory[i].1 <= 0 {
                    // Horizon removes a food slot whose count
                    // reached 0 (its inner eat loop exits on
                    // an already-empty stack, then removes
                    // it); a corrupt non-positive slot is
                    // empty, so it goes too instead of
                    // holding one of the 8 slots forever.
                    self.inventory.remove(i);
                    continue;
                }
                // Eat this stack in bulk, exactly as
                // Horizon's inner `while count > 0 &&
                // hungry` would one item at a time: same
                // slot until full or empty, only then
                // advance (advancing after one item ate at
                // most one per slot — 2 bread + 10 carrots
                // digested to -7, not 0). One-by-one was a
                // hang on restored state: a very negative
                // `food_level` (public field, digests go
                // negative) against a corrupt huge stack
                // looped hundreds of millions of times in
                // one birth. `needed` is the item count
                // that first reaches 12; i64 throughout, so
                // `i32::MIN` level / `i32::MAX` stack and
                // the points product cannot overflow.
                let deficit = 12i64 - i64::from(self.food_level);
                let needed = (deficit + i64::from(points) - 1)
                    / i64::from(points);
                let eat = needed.min(i64::from(self.inventory[i].1));
                self.food_level = (i64::from(self.food_level)
                    + i64::from(points) * eat) as i32;
                self.inventory[i].1 -= eat as i32;
                if self.inventory[i].1 == 0 {
                    self.inventory.remove(i);
                } else {
                    // Stack remains only because `needed`
                    // was reached: full, loop exits.
                    i += 1;
                }
            }
        }
        self.food_level = self.food_level.saturating_sub(12);
    }
    /// Horizon `Ext::take_half_stack` (64-stack boundary):
    /// first matching stack over 24 gives up half when over
    /// 32, else everything above 24. `None` = nothing to
    /// share; the taken stack is the caller's to throw.
    pub fn take_half_stack(
        &mut self, wanted: impl Fn(&str) -> bool,
    ) -> Option<(&'static str, i32)> {
        let i = self.inventory.iter().position(|(item, count)| {
            wanted(item) && *count > 24
        })?;
        let (item, count) = self.inventory[i];
        // Cap at one Bedrock stack: a corrupt/restored slot
        // over 128 would otherwise throw a >64 stack the
        // caller spawns as a single invalid drop; the rest
        // stays in the slot for the next share.
        let taken = (if count > 32 { count / 2 }
                     else { count - 24 }).min(64);
        self.inventory[i].1 -= taken;
        if self.inventory[i].1 == 0 {
            self.inventory.remove(i);
        }
        Some((item, taken))
    }
    /// Horizon `Ext::can_gossip`: at most one gossip
    /// transfer per 1200 ticks (a clock behind the stamp,
    /// e.g. after a reload, also passes — Horizon's rule).
    pub fn can_gossip(&self, now: i64) -> bool {
        now < self.last_gossip_time
            || now >= self.last_gossip_time.saturating_add(1200)
    }
}

/// Villager-food nutrition: Horizon
/// `horizon_items::items::Items::villager_food_points` over
/// the live Route B catalog (bread 4, carrot/potato/beetroot
/// 1, everything else 0 — apple included). The local table
/// that restated those values is deleted; this is the single
/// owner now.
pub fn food_points(item: &str) -> i32 {
    crate::inventory::items::item_catalog()
        .villager_food_points(item)
}

/// A dropped stack on the ground (fallback pickup/sense input).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DroppedItem {
    pub item: &'static str,
    pub count: i32,
    pub pos: [f64; 3],
}

/// `BehaviorUtils.throwItem` result: spawn position + velocity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThrownItem {
    pub item: &'static str,
    pub count: i32,
    pub at: [f64; 3],
    pub velocity: [f64; 3],
}


/// One tick's spawner decision — Horizon
/// `wandering_trader::SpawnAttempt` (single owner there).
pub type TraderSpawnAttempt =
    horizon_gameplay::wandering_trader::SpawnAttempt;
/// Placement outcome — Horizon
/// `wandering_trader::SpawnResult`.
pub type TraderSpawnResult =
    horizon_gameplay::wandering_trader::SpawnResult;

/// Wandering-trader spawner clock holder: a thin wrapper
/// over Horizon `wandering_trader::Spawner` in EVERY build
/// (the former local duplicate clock logic is deleted; the
/// opt-out build runs this same Horizon clock, only
/// `DirectVillagerState`'s siege half differs there).
/// Server hook: hold ONE instance per session, `load` the
/// persisted `(spawn_delay, spawn_chance)` pair once, call
/// `tick_attempt(roll)` once per overworld tick while mob
/// spawning is enabled (no lag catch-up burst), place via
/// `entities::wandering_trader_spawn(force = true)` on
/// `Attempt`, `resolve_attempt` the outcome the same tick
/// (`NoPlayers` resets the chance, `Failed` never does),
/// and persist whenever `to_save()` is `Some` (then
/// `saved()`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TraderSpawnerState {
    inner: horizon_gameplay::wandering_trader::Spawner,
}
impl TraderSpawnerState {
    pub fn is_loaded(&self) -> bool { self.inner.is_loaded() }
    /// Load persisted pair (`None` = fresh); corrupt values
    /// clamp into the vanilla ranges in Horizon `load`.
    pub fn load(&mut self, saved: Option<(i32, i32)>) {
        self.inner.load_pair(saved);
    }
    pub fn to_save(&self) -> Option<(i32, i32)> {
        self.inner.save_pair()
    }
    pub fn saved(&mut self) { self.inner.saved(); }
    pub fn due(&mut self) -> Option<i32> { self.inner.due() }
    pub fn spawned(&mut self) { self.inner.spawned(); }
    pub fn tick_attempt(&mut self, roll_0_to_99: i32)
        -> TraderSpawnAttempt
    {
        self.inner.tick_attempt(roll_0_to_99)
    }
    pub fn resolve_attempt(&mut self,
                           result: TraderSpawnResult) -> bool
    {
        self.inner.resolve_attempt(result)
    }
}

/// Placement constants: Horizon `wandering_trader` values
/// (single owner there; names kept for this file's tests).
pub const TRADER_SPAWN_GATE_BOUND: i32 =
    horizon_gameplay::wandering_trader::GATE_BOUND;
pub const TRADER_SPAWN_REFERENCE_RADIUS: i32 =
    horizon_gameplay::wandering_trader::REFERENCE_RADIUS;
pub const TRADER_SPAWN_SPOT_RADIUS: i32 =
    horizon_gameplay::wandering_trader::SPOT_RADIUS;
pub const TRADER_SPAWN_ATTEMPTS: i32 =
    horizon_gameplay::wandering_trader::ATTEMPTS;
pub const TRADER_LLAMA_COUNT: usize =
    horizon_gameplay::wandering_trader::LLAMA_COUNT;
pub const TRADER_LLAMA_RADIUS: i32 =
    horizon_gameplay::wandering_trader::LLAMA_RADIUS;

/// Placement decision/verdict types: Horizon
/// `wandering_trader` (single owner there).
pub type TraderSpawnDecision =
    horizon_gameplay::wandering_trader::SpawnDecision;
pub type TraderPlacement =
    horizon_gameplay::wandering_trader::Placement;

/// Delegate to Horizon `wandering_trader::spawn_decision`
/// (production caller `entities::wandering_trader_spawn`
/// calls Horizon directly; this name serves this file's
/// tests). Duplicate decision logic deleted.
pub fn trader_spawn_decision(
    alive_players: &[BlockPos], pick_roll: i32, gate_roll: i32,
    nearest_bell: impl FnOnce(BlockPos) -> Option<BlockPos>)
    -> TraderSpawnDecision
{
    horizon_gameplay::wandering_trader::spawn_decision(
        alive_players, pick_roll, gate_roll, nearest_bell)
}
/// Delegate to Horizon `wandering_trader::spawn_candidate`.
pub fn trader_spawn_candidate(reference: BlockPos, radius: i32,
                              roll_x: i32, roll_z: i32)
    -> (i32, i32)
{
    horizon_gameplay::wandering_trader::spawn_candidate(
        reference, radius, roll_x, roll_z)
}
/// Delegate to Horizon `wandering_trader::has_space_cells`.
pub fn trader_has_space(pos: BlockPos,
                        empty_collision: impl FnMut(BlockPos)
                            -> bool)
    -> bool
{
    horizon_gameplay::wandering_trader::has_space_cells(
        pos, empty_collision)
}
/// Delegate to Horizon `wandering_trader::placement`.
pub fn trader_placement(spot: Option<BlockPos>, has_space: bool,
                        biome_blocked: bool)
    -> TraderPlacement
{
    horizon_gameplay::wandering_trader::placement(
        spot, has_space, biome_blocked)
}
/// Delegate to Horizon `wandering_trader::spawn_center`.
pub fn trader_spawn_center(pos: BlockPos) -> [f64; 3] {
    horizon_gameplay::wandering_trader::spawn_center(pos)
}

/// Fallback village-siege flags, mirroring
/// `horizon_gameplay::village_siege::VillageSiege` state
/// accessors. FLAGS ONLY: Horizon's counters
/// (`zombies_to_spawn`/`next_spawn_time`/`spot`) are private
/// to the direct type and deliberately not mirrored here, so
/// this fallback can decide/hold a siege night but can never
/// spawn one. That does NOT match the default build: there
/// the server decides the night on the held
/// `DirectVillagerState` AND spawns the zombies itself
/// (`tick_village_siege`, 20 zombies — wired, but off by
/// default behind the `village-siege` opt-in, EXBY
/// option A; see file header).
/// Bedrock vanilla has no Java-style zombie siege, so this
/// is a Java/Horizon divergence, never a "vanilla" import.
/// Contract: `set_tonight(false)` and `abandon()` clear
/// `set_up` too; write the fields only through these
/// methods or the flags can disagree (`set_up` without
/// `tonight` is not a state Horizon reaches).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VillageSiegeState {
    pub tonight: bool,
    pub set_up: bool,
}
impl VillageSiegeState {
    pub fn set_tonight(&mut self, tonight: bool) {
        self.tonight = tonight;
        if !tonight { self.set_up = false; }
    }
    pub fn is_set_up(&self) -> bool { self.set_up }
    pub fn abandon(&mut self) {
        self.tonight = false;
        self.set_up = false;
    }
    pub fn is_over(&self) -> bool { !self.tonight }
}

/// Everything the fallback boundary operates on. The direct
/// implementation ignores this and runs on its Horizon level (see
/// the section header), except POI records, which it searches with
/// gameplay's pure `find_first_poi`.
#[derive(Clone, Debug, Default)]
pub struct VillagerWorld {
    pub poi: PoiManager,
    pub villagers: Vec<VillagerActor>,
    pub dropped: Vec<DroppedItem>,
    pub spawner: TraderSpawnerState,
    pub siege: VillageSiegeState,
    pub game_time: i64,
    pub day: i64,
    pub host_uuid: Option<Uuid>,
}
impl VillagerWorld {
    pub fn index(&self, id: u64) -> Option<usize> {
        self.villagers.iter().position(|v| v.id == id)
    }
    pub fn get(&self, id: u64) -> Option<&VillagerActor> {
        self.villagers.iter().find(|v| v.id == id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut VillagerActor> {
        self.villagers.iter_mut().find(|v| v.id == id)
    }
}

/// Result of one executed trade (caller moves the actual items).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TradeOutcome {
    pub price: i32,
    pub villager_xp: i32,
    pub orb_xp: i32,
}

/// First POI of `kind` in `PoiManager.find` order within `radius`,
/// via live Horizon `wandering_trader::find_first_poi` (name kept
/// for API stability; it is no longer a reimplementation).
pub fn find_first_poi_fallback(poi: &PoiManager, center: BlockPos,
                               radius: i32, kind: PoiType)
    -> Option<BlockPos>
{
    if radius < 0 { return None; }
    // Live vendored Horizon search (`PoiManager.find` chunk/section/
    // HashSet order) over this file's POI records — the same call
    // the direct adapter's `nearest_bell` makes, for any kind.
    horizon_gameplay::wandering_trader::find_first_poi(
        center, radius, |qx, qz| {
            let mut in_chunk: Vec<BlockPos> = poi
                .records_in_chunk(qx, qz).into_iter()
                .filter(|r| r.kind == kind)
                .map(|r| r.pos)
                .collect();
            in_chunk.sort_by_key(|p| p[1] >> 4);
            in_chunk
        })
}

/// The one boundary server code should call for villager / trade /
/// POI rules, whichever implementation is behind it. Default methods
/// are the Bedrock fallback rules over [`VillagerWorld`];
/// [`BedrockVillagerAdapter`] uses them as-is, and the cfg-gated
/// `DirectVillagerGameplay` overrides them with direct
/// `horizon_gameplay::*` calls. Counts the direct path cannot
/// surface (Horizon mutates its own level) return 0 there — see the
/// per-method notes.
pub trait VillagerGameplayAdapter {
    /// True only for the direct `horizon_gameplay::*` implementation.
    fn is_direct_horizon(&self) -> bool { false }

    // --- villagers (horizon_gameplay::villagers) ---
    /// `villagers::villager_reputation_tick`: queued hurt-by gossip
    /// becomes minor-negative gossip; returns angry-villager events.
    fn reputation_tick(&mut self, world: &mut VillagerWorld) -> usize {
        // A duplicated actor row (corrupt/restored world) is
        // ONE villager, as in `murdered`/`apply_cure_discount`:
        // the same (villager, attacker) hurt queued on two
        // rows is one event, not two minor-negative steps,
        // and id 0 is never a villager. Every queue is still
        // drained (a phantom/duplicate queue left behind
        // would fire on a later tick), and the gossip lands
        // on the first row of the id — the row `world.get`
        // reads — whichever duplicate queued it. Distinct
        // attackers queued on duplicate rows are distinct
        // hurt events and both land.
        let mut events: Vec<(u64, Uuid)> = Vec::new();
        for v in &mut world.villagers {
            for attacker in std::mem::take(&mut v.pending_hurt_by) {
                if v.id != 0 && !events.contains(&(v.id, attacker)) {
                    events.push((v.id, attacker));
                }
            }
        }
        let angry = events.len();
        for (id, attacker) in events {
            if let Some(v) = world.get_mut(id) {
                v.gossips.add_event(attacker,
                                    ReputationEvent::VillagerHurt);
            }
        }
        angry
    }
    /// `villagers::villager_pickups`: take wanted drops within a
    /// block; returns stacks taken.
    fn pickups(&mut self, world: &mut VillagerWorld) -> usize {
        // Only the first row of each nonzero id may take: a
        // duplicated actor row is one villager with one
        // inventory (its second row taking drops would be a
        // second, phantom inventory), and id 0 is never a
        // villager, however awake and hungry its row looks.
        let mut seen: Vec<u64> = Vec::new();
        let eligible: Vec<usize> = world.villagers.iter()
            .enumerate()
            .filter_map(|(i, v)| {
                if v.id == 0 || seen.contains(&v.id) {
                    None
                } else {
                    seen.push(v.id);
                    Some(i)
                }
            })
            .collect();
        let mut taken = 0;
        let mut i = 0;
        while i < world.dropped.len() {
            let drop = world.dropped[i];
            if drop.count <= 0 { i += 1; continue; }
            let taker = eligible.iter().copied().find(|&vi| {
                let v = &world.villagers[vi];
                !v.sleeping && v.wants_to_pick_up(drop.item)
                    && (0..3).all(|axis| {
                        (drop.pos[axis] - (f64::from(v.pos[axis]) + 0.5))
                            .abs() <= 1.5
                    })
            });
            match taker {
                Some(v) => {
                    // Horizon `villager_pickups`: only the part
                    // that fits leaves the ground; the rest
                    // stays as a smaller drop, never deleted.
                    let leftover = world.villagers[v]
                        .add_item(drop.item, drop.count);
                    if leftover <= 0 {
                        world.dropped.remove(i);
                    } else {
                        world.dropped[i].count = leftover;
                        i += 1;
                    }
                    taken += 1;
                }
                None => i += 1,
            }
        }
        taken
    }
    /// `villagers::villager_item_sense` for one villager: nearest
    /// wanted drop in Horizon's sensor box (fallback has no
    /// line-of-sight). Horizon intersects the drop's own bounds
    /// (0.25 cube at its position) with the villager's bounds
    /// (0.6 wide, 1.95 tall, feet at its position) inflated
    /// 32/16/32, then requires squared distance from the
    /// villager's FEET position < 32^2. It is not a +-16 slab
    /// around the block centre: vertically a drop is sensed
    /// from just above feet-16.25 to just below feet+17.95
    /// (item height below, villager height above), so drops
    /// 16 below or 17.5 overhead count while 31 overhead does
    /// not. The actor carries no baby flag, so adult bounds
    /// are assumed. Ties keep the FIRST drop in scan order,
    /// as Horizon's strict `d >= best` skip does (`min_by`
    /// kept the last).
    fn item_sense(&self, world: &VillagerWorld, id: u64)
        -> Option<[f64; 3]>
    {
        if id == 0 { return None; }
        let v = world.get(id)?;
        if v.sleeping { return None; }
        // Feet position: x/z block centre, y at the block's
        // base (Horizon `m.position`), not the block centre.
        let feet = [f64::from(v.pos[0]) + 0.5,
                    f64::from(v.pos[1]),
                    f64::from(v.pos[2]) + 0.5];
        // Sensor box: villager bounds inflated 32/16/32.
        let lo = [feet[0] - 0.3 - 32.0, feet[1] - 16.0,
                  feet[2] - 0.3 - 32.0];
        let hi = [feet[0] + 0.3 + 32.0, feet[1] + 1.95 + 16.0,
                  feet[2] + 0.3 + 32.0];
        let mut best: Option<(f64, [f64; 3])> = None;
        for d in &world.dropped {
            // Empty/corrupt stacks are not wanted items, and
            // `wants_to_pick_up` already requires inventory
            // room (Horizon item-sense `fits` check).
            if d.count <= 0 || !v.wants_to_pick_up(d.item) {
                continue;
            }
            // Drop bounds (0.25 cube) vs sensor box, strict
            // on every axis as Horizon's `Aabb::intersects`.
            let in_box = (0..3).all(|axis| {
                let half = if axis == 1 { 0.0 } else { 0.125 };
                let top = if axis == 1 { 0.25 } else { 0.125 };
                d.pos[axis] - half < hi[axis]
                    && d.pos[axis] + top > lo[axis]
            });
            if !in_box {
                continue;
            }
            let dist: f64 = (0..3).map(|axis| {
                (d.pos[axis] - feet[axis]).powi(2)
            }).sum();
            if dist < 32.0 * 32.0
                && best.is_none_or(|(held, _)| dist < held)
            {
                best = Some((dist, d.pos));
            }
        }
        best.map(|(_, pos)| pos)
    }
    /// `villagers::villager_meet`: ONE-WAY, as in Horizon — `a`
    /// hears `b`'s gossip and tosses food/wares to `b`; the
    /// caller calls `meet(b, a)` for the other direction,
    /// exactly as entities.rs' social pass does. Returns
    /// gossip entries `a` took in. Horizon order: gossip
    /// (both sides inside the 1200-tick gate, both stamped),
    /// then excess-food sharing, farmer wheat, and wares `b`
    /// requests that `a` does not — each a `take_half_stack`
    /// throw. Fallback divergence: thrown stacks land as
    /// drops at `a`'s feet (no throw velocity/target state
    /// here); the caller/entity layer owns the toss motion.
    fn meet(&mut self, world: &mut VillagerWorld, a: u64, b: u64)
        -> usize
    {
        // Id 0 is never a villager (the direct path's
        // `horizon_villager_id` rejects it, as do `murdered`,
        // `pickups` and `reputation_tick` here): a phantom
        // row must not hear gossip, stamp the real villager's
        // 1200-tick gossip gate, or take half its food/wares
        // as thrown drops — in either direction.
        if a == 0 || b == 0 { return 0; }
        let (Some(ia), Some(ib)) = (world.index(a), world.index(b))
        else { return 0 };
        if ia == ib { return 0; }
        let now = world.game_time;
        let mut taken_in = 0;
        if world.villagers[ia].can_gossip(now)
            && world.villagers[ib].can_gossip(now)
        {
            let gb = world.villagers[ib].gossips.clone();
            taken_in = world.villagers[ia].gossips
                .transfer_from(&gb, 10);
            world.villagers[ia].last_gossip_time = now;
            world.villagers[ib].last_gossip_time = now;
        }
        // Sharing (Horizon `villager::meet`): a farmer shares
        // excess food with anyone, others only with the hungry.
        let a_farmer = world.villagers[ia].profession
            == Profession::Farmer;
        let a_excess = world.villagers[ia].has_excess_food();
        let b_wants = world.villagers[ib].wants_more_food();
        let mut thrown: Vec<(&'static str, i32)> = Vec::new();
        if a_excess && (a_farmer || b_wants) {
            if let Some(stack) = world.villagers[ia]
                .take_half_stack(|item| food_points(item) > 0)
            {
                thrown.push(stack);
            }
        }
        if a_farmer
            && world.villagers[ia].count_item("minecraft:wheat") > 32
        {
            if let Some(stack) = world.villagers[ia]
                .take_half_stack(|item| item == "minecraft:wheat")
            {
                thrown.push(stack);
            }
        }
        let b_requested = world.villagers[ib].profession
            .requested_items();
        let a_requested = world.villagers[ia].profession
            .requested_items();
        if let Some(stack) = world.villagers[ia].take_half_stack(
            |item| b_requested.contains(&item)
                && !a_requested.contains(&item))
        {
            thrown.push(stack);
        }
        let pos = world.villagers[ia].pos;
        for (item, count) in thrown {
            world.dropped.push(DroppedItem {
                item, count,
                pos: [f64::from(pos[0]) + 0.5,
                      f64::from(pos[1]) + 0.5,
                      f64::from(pos[2]) + 0.5] });
        }
        taken_in
    }
    /// `villagers::villager_golem_check`. DIVERGENCE: direct
    /// Horizon spawns the golem itself when `needed` nearby
    /// villagers want one and this returns false (not surfaced);
    /// the fallback has no slept/panic state, so `needed` is
    /// read as claimed beds near a village and the bool is the
    /// caller's spawn gate. Do not read the two bools alike.
    fn golem_check(&mut self, world: &mut VillagerWorld, id: u64,
                   needed: usize) -> bool
    {
        if needed == 0 || id == 0 { return false; }
        let Some(v) = world.get(id) else { return false };
        // Threshold form only, like `golem_summon_ready`:
        // the full count dedups every distinct holder in
        // the radius (quadratic `seen` scan) for a verdict
        // that only reads `>= needed`; capped at `needed`
        // it stops at the threshold, exact below it, so
        // the bool is identical.
        world.poi.is_village(v.pos)
            && world.poi.claimed_count_near_capped(
                PoiType::Home, v.pos, 64, needed)
                >= needed
    }
    /// `villagers::try_spawn_iron_golem` gate at `start` (the spawn
    /// itself is server/entity work on the Bedrock side).
    fn try_spawn_iron_golem(&mut self, world: &mut VillagerWorld,
                            start: BlockPos) -> bool
    {
        world.poi.golem_summon_ready(start)
    }
    /// `villagers::villager_birth`: claim a free bed within 48 for
    /// the child (`child` = caller-chosen bed/variant, as Horizon
    /// takes it) and add the baby; returns the child's bed.
    fn birth(&mut self, world: &mut VillagerWorld, parent: u64,
             partner: u64, child: Option<(BlockPos, Option<u8>)>)
        -> Option<BlockPos>
    {
        // Id 0 is never a villager: a phantom parent/partner
        // must not claim a bed, digest, or spawn a baby (the
        // direct path rejects 0 in `horizon_villager_id`).
        if parent == 0 || partner == 0 || parent == partner {
            return None;
        }
        let from = world.get(parent)?.pos;
        world.get(partner)?;
        // Checked: a corrupt u64::MAX villager id must refuse
        // the birth, not overflow (panic/wrap to holder 0).
        let child_id = world.villagers.iter().map(|v| v.id).max()
            .unwrap_or(0).checked_add(1)?;
        // A stale POI ticket under the fresh id (a removed
        // villager whose tickets were never released) would
        // be inherited by the baby — a workstation/bell it
        // never claimed. Refuse until the caller releases
        // it (`PoiManager::release_all(child_id)`); a missed
        // birth beats a stolen job site.
        if !world.poi.claims_of(child_id).is_empty() {
            return None;
        }
        // DIVERGENCE: direct Horizon births only with a caller-
        // supplied claimed bed (`child: None` = no baby, partner
        // still eats); the fallback owns a POI registry, so
        // `None` scans + claims the nearest free bed itself
        // (`claim_free_birth_bed`, the pure scan above).
        let bed = match child {
            Some((bed, _)) => {
                // The bed must be within the make-love search
                // radius of the parent: a caller-supplied bed
                // across the world is not this birth's bed,
                // however free its ticket is.
                if dist_sqr(from, bed)
                    > i64::from(POI_SEARCH_RADIUS).pow(2)
                {
                    return None;
                }
                // The bed must be a Home POI: claiming a job-site
                // POI ticket for the baby would steal a
                // workstation.
                if world.poi.get(bed).map(|r| r.kind)
                    != Some(PoiType::Home)
                {
                    return None;
                }
                // A pre-existing ticket under the fresh id (stale
                // holder) would make `claim` succeed without a
                // free ticket.
                if world.poi.get(bed).is_some_and(|r| {
                    r.holders.contains(&child_id)
                        || !r.has_free_ticket()
                }) {
                    return None;
                }
                if !world.poi.claim(bed, child_id) { return None; }
                bed
            }
            None => world.poi.claim_free_birth_bed(from, child_id)?,
        };
        // Horizon `villager_birth`: the partner eats and
        // digests for the birth. Fallback order divergence:
        // Horizon eats before the bed is known (even on a
        // failed/no-bed attempt); here a refused birth must
        // not eat the partner's food, so digestion happens
        // only once the bed is claimed.
        if let Some(partner_actor) = world.get_mut(partner) {
            partner_actor.eat_and_digest();
        }
        let mut baby = VillagerActor::new(child_id, from,
                                          Profession::None);
        baby.bed = Some(bed);
        world.villagers.push(baby);
        Some(bed)
    }
    /// `villagers::villager_bonemeal`: consume one bone meal for a
    /// crop at `pos` (caller grows the crop / picks the next one).
    fn bonemeal(&mut self, world: &mut VillagerWorld, id: u64,
                _pos: BlockPos) -> bool
    {
        if id == 0 { return false; }
        world.get_mut(id)
            .is_some_and(|v| v.remove_item("minecraft:bone_meal", 1) == 1)
    }
    /// `villagers::villager_work_at_composter` at a composter POI.
    fn work_at_composter(&mut self, world: &mut VillagerWorld,
                         id: u64, pos: BlockPos) -> bool
    {
        if id == 0 { return false; }
        if world.poi.get(pos).map(|r| r.kind) != Some(PoiType::Farmer) {
            return false;
        }
        // Only a known farmer works a composter; an unknown id or
        // another profession at the POI is not a success. The
        // registry wins over the cached job-site field: the
        // farmer must actually hold this composter's ticket,
        // not merely stand at somebody else's job site.
        if world.get(id).map(|v| v.profession)
            != Some(Profession::Farmer)
            || !world.poi.holders(pos).contains(&id)
        {
            return false;
        }
        self.make_bread(world, id);
        true
    }
    /// `villagers::villager_make_bread`: up to three loaves from
    /// nine wheat while holding at most 36 bread; returns loaves.
    /// Loaves that do not fit the 8-slot inventory drop at the
    /// villager's feet (Horizon: `spawnAtLocation`), never vanish.
    fn make_bread(&mut self, world: &mut VillagerWorld, id: u64)
        -> i32
    {
        if id == 0 { return 0; }
        let (loaves, leftover, pos) = {
            let Some(v) = world.get_mut(id) else { return 0 };
            if v.count_item("minecraft:bread") > 36 { return 0; }
            let loaves = (v.count_item("minecraft:wheat") / 3).min(3);
            if loaves == 0 { return 0; }
            v.remove_item("minecraft:wheat", loaves * 3);
            let leftover = v.add_item("minecraft:bread", loaves);
            (loaves, leftover, v.pos)
        };
        if leftover > 0 {
            world.dropped.push(DroppedItem {
                item: "minecraft:bread", count: leftover,
                pos: [f64::from(pos[0]) + 0.5,
                      f64::from(pos[1]) + 0.5,
                      f64::from(pos[2]) + 0.5] });
        }
        loaves
    }
    /// `villagers::villager_throw` math (`BehaviorUtils.throwItem`):
    /// hand drop at eye-0.3, velocity 0.3 toward the target. Pure;
    /// the direct Horizon fn needs an `ItemStack` + level, so both
    /// implementations share this arithmetic (see section header).
    fn throw_item(&self, from: [f64; 3], eye: f64, to: [f64; 3],
                  item: &'static str, count: i32) -> ThrownItem
    {
        let k = f64::from(0.3_f32);
        // Non-finite coordinates/counts are corrupt caller
        // state: never emit a NaN spawn position/velocity or
        // a non-positive stack for the caller to spawn.
        let sane = |x: f64| if x.is_finite() { x } else { 0.0 };
        let from = [sane(from[0]), sane(from[1]), sane(from[2])];
        let to = [sane(to[0]), sane(to[1]), sane(to[2])];
        // Finite-but-huge endpoints overflowed the naive
        // delta to inf and emitted NaN velocity despite the
        // sanitation above; `throw_velocity` scales first.
        // Count caps at one stack, like `take_half_stack`:
        // a corrupt >64 count must not spawn an invalid drop.
        let velocity = throw_velocity(from, to, k);
        ThrownItem { item, count: count.clamp(0, 64),
            at: [from[0], sane(eye) - k, from[2]], velocity }
    }
    /// `villagers::villager_murdered`: witnesses within `radius`
    /// remember the killer (major-negative). Fallback-only: the
    /// direct fn takes a horizon-client `&Mob` victim. Caller
    /// must remove the victim from `world.villagers` first — the
    /// fallback only has a position, so a victim still listed
    /// would witness its own murder.
    fn murdered(&mut self, world: &mut VillagerWorld,
                victim_pos: BlockPos, killer: Uuid, radius: i32)
        -> usize
    {
        if radius < 0 { return 0; }
        let r2 = i64::from(radius).pow(2);
        // A duplicated actor row (corrupt/restored world)
        // is one villager: witness and count it once, as
        // `apply_cure_discount` already does, or one murder
        // stacks major-negative twice under one id. Id 0 is
        // never a villager (cf. `poi_holder_id`). Any row
        // in radius makes the villager a witness (a far
        // first row must not block its in-radius duplicate),
        // but the gossip lands on the FIRST row of the id —
        // the row `world.get`/`reputation_of` reads, as in
        // `reputation_tick` — or the counted witness's
        // major-negative is invisible to every price read.
        let mut witnesses: Vec<u64> = Vec::new();
        for v in &world.villagers {
            if v.id != 0 && !witnesses.contains(&v.id)
                && dist_sqr(v.pos, victim_pos) <= r2
            {
                witnesses.push(v.id);
            }
        }
        let count = witnesses.len();
        for id in witnesses {
            if let Some(v) = world.get_mut(id) {
                v.gossips.add_event(killer,
                                    ReputationEvent::VillagerKilled);
            }
        }
        count
    }
    /// `villagers::villager_trade_pending`: remember who traded.
    fn trade_pending(&mut self, world: &mut VillagerWorld, id: u64,
                     player: Uuid)
    {
        if id == 0 { return; }
        if let Some(v) = world.get_mut(id) {
            v.last_traded_player = Some(player);
        }
    }
    /// `villagers::villager_reputation` (host player).
    fn reputation(&self, world: &VillagerWorld, id: u64) -> i32 {
        world.host_uuid.map_or(0, |uuid| {
            self.reputation_of(world, id, uuid)
        })
    }
    /// `villagers::villager_reputation_of` for one player UUID.
    fn reputation_of(&self, world: &VillagerWorld, id: u64,
                     uuid: Uuid) -> i32
    {
        if id == 0 { return 0; }
        world.get(id).map_or(0, |v| v.gossips.reputation(uuid))
    }
    /// `villagers::kick_villager_out_of_bed` at bed head block.
    fn kick_out_of_bed(&mut self, world: &mut VillagerWorld,
                       head: BlockPos) -> bool
    {
        // Only the first row of each nonzero id is the
        // villager (as in `pickups`): a phantom id-0 row
        // sleeping in the bed must not absorb the kick and
        // report success while the real occupant stays
        // asleep, and waking a duplicate row leaves the
        // row `world.get` reads still sleeping.
        let mut seen: Vec<u64> = Vec::new();
        for v in &mut world.villagers {
            if v.id == 0 || seen.contains(&v.id) { continue; }
            seen.push(v.id);
            if v.sleeping && v.bed == Some(head) {
                v.sleeping = false;
                return true;
            }
        }
        false
    }

    // --- trade (horizon-core trading via horizon_adapter; the
    // gameplay-side hook is villager_trade_pending above) ---
    /// Bedrock price of an offer for a player: reputation discount
    /// (positive-only) + hero discount over Horizon's modified-cost
    /// arithmetic, via `horizon_adapter`.
    fn trade_price(&self, offer: &TradeOffer, reputation: i32,
                   hero: HeroDiscount) -> i32
    {
        offer.price_with(reputation, hero)
    }
    /// Execute offer `idx` for `player`: price, uses/XP, trading
    /// gossip. `orb_roll` is the caller's uniform 3..=6 draw
    /// for the player orb xp. Caller checks/moves the actual
    /// item stacks.
    /// NOTE: even the direct impl runs this (and `trade_price`/
    /// `restock`) on the fallback `VillagerWorld`, not its
    /// Horizon level — there is no merchant module in
    /// horizon-gameplay; live Bedrock trading is entities.rs'.
    fn execute_trade(&mut self, world: &mut VillagerWorld, id: u64,
                     idx: usize, player: Uuid, hero: HeroDiscount,
                     orb_roll: i32)
        -> Option<TradeOutcome>
    {
        if id == 0 { return None; }
        let v = world.get_mut(id)?;
        // Unemployed/nitwit villagers never trade, even if a
        // corrupt/restored offer list is attached to them;
        // a sleeping villager trades with nobody either
        // (the caller wakes it first, as the live path does).
        if v.sleeping || !v.profession.can_trade() { return None; }
        let reputation = v.gossips.reputation(player);
        // Same single hero read the caller peeked with.
        let price = self.trade_price(v.trader.offers.get(idx)?,
                                     reputation, hero);
        // Willing verdict from the actor's own food pool,
        // read before the trade (trading spends no food):
        // a willing villager's orb is 8..=11, not 3..=6.
        let willing = v.willing_to_breed();
        let execution = v.trader
            .execute_detailed_willing(idx, orb_roll, willing)?;
        let (villager_xp, orb_xp) =
            (execution.villager_xp, execution.orb_xp);
        v.gossips.add_event(player, ReputationEvent::VillagerTraded);
        v.last_traded_player = Some(player);
        Some(TradeOutcome { price, villager_xp, orb_xp })
    }
    /// Restock gate + restock (`TraderState` clock) for one
    /// villager. Caller gates profession/workstation/time-of-day;
    /// the Bedrock linked-bed rule (BH121) is applied here from
    /// the villager's claimed bed.
    fn restock(&mut self, world: &mut VillagerWorld, id: u64) -> bool {
        if id == 0 { return false; }
        let (game_time, day) = (world.game_time, world.day);
        // Linked bed = a Home POI ticket this villager actually
        // holds (registry wins, as in `work_at_composter`):
        // the cached `bed` field is neither sufficient (a
        // stale cache pointing at a removed or somebody
        // else's bed must not satisfy BH121) nor necessary
        // (a ticket claimed through the registry whose
        // cache write was missed/lost still links the bed —
        // requiring the cache too left such a villager
        // unable to restock forever despite holding it).
        let linked_bed = world.get(id)
            .is_some_and(|v| v.profession.can_trade())
            && world.poi.claimed_by(id, PoiType::Home).is_some();
        let Some(v) = world.get_mut(id) else { return false };
        if !v.trader.should_restock_bedrock(game_time, day, linked_bed) {
            return false;
        }
        v.trader.restock(game_time);
        true
    }
    /// Wandering-trader spawner tick (`wandering_trader::Spawner`):
    /// `Some(chance)` when a spawn attempt is due to roll.
    fn trader_spawner_due(&mut self, world: &mut VillagerWorld)
        -> Option<i32>
    {
        world.spawner.due()
    }
    fn trader_spawned(&mut self, world: &mut VillagerWorld) {
        world.spawner.spawned();
    }

    // --- POI (horizon-world poi via horizon_adapter;
    // wandering_trader / village_siege search rules) ---
    /// POI type of a Bedrock block, direct Horizon via the adapter.
    fn poi_for_block(&self, block: &str, bed_head: bool)
        -> Option<PoiType>
    {
        poi_for_block(block, bed_head)
    }
    /// Nearest free POI of `kind` (AcquirePoi radius 48 default).
    fn nearest_poi(&self, poi: &PoiManager, from: BlockPos,
                   kind: PoiType, radius: i32) -> Option<BlockPos>
    {
        poi.nearest_free(from, kind, radius)
    }
    /// `wandering_trader::nearest_bell`: first bell in
    /// `PoiManager.find` chunk order within `range`, not closest.
    fn nearest_bell(&self, poi: &PoiManager, from: BlockPos,
                    range: i32) -> Option<BlockPos>
    {
        find_first_poi_fallback(poi, from, range, PoiType::Meeting)
    }
    /// Village test for raids/sieges/golem summoning.
    fn is_village(&self, poi: &PoiManager, center: BlockPos) -> bool {
        poi.is_village(center)
    }
    /// Village-siege tonight flag (`village_siege::VillageSiege`).
    fn siege_set_tonight(&mut self, world: &mut VillagerWorld,
                         tonight: bool)
    {
        world.siege.set_tonight(tonight);
    }
    fn siege_is_over(&self, world: &VillagerWorld) -> bool {
        world.siege.is_over()
    }
}

/// Working fallback behind [`VillagerGameplayAdapter`]: this file's
/// Bedrock villager/trade/POI logic. Adapted/rewrite logic —
/// explicitly NOT direct Horizon gameplay calls and NOT a verbatim
/// copy. (POI classification + price arithmetic inside it do call
/// vendored Horizon through `horizon_adapter`.)
#[derive(Clone, Copy, Debug, Default)]
pub struct BedrockVillagerAdapter;

impl VillagerGameplayAdapter for BedrockVillagerAdapter {}

/// Direct `horizon_gameplay::*` implementation, compiled only
/// under `--cfg bedrock_horizon_gameplay` (root deps have landed;
/// see section header). `L` is a Horizon level bridge owning
/// horizon-client mob/item/world state and implementing
/// `VillagerLevel` (`entities.rs`' `BedrockHorizonLevel`, which
/// instantiates this in its social pass). Mixed-state warning:
/// `trade_price`/`execute_trade`/`restock`/`poi_for_block`/
/// `nearest_poi`/`murdered`/`throw_item` keep the trait defaults
/// even here, i.e. they operate on the fallback [`VillagerWorld`],
/// NOT on `level` (no merchant module in horizon-gameplay;
/// `&Mob`/`ItemStack` signatures — see section header). Likewise
/// `spawner`/`siege` are this adapter's own state, separate from
/// any `TraderLevel`/`SiegeLevel` state inside `level` — tick one
/// or the other, not both.
/// Bedrock u64 id -> Horizon u32 id. A truncating cast would wrap,
/// letting id 2^32+5 act on villager 5; 0 is never a Horizon id.
#[cfg(bedrock_horizon_gameplay)]
#[allow(unexpected_cfgs)]
fn horizon_villager_id(id: u64) -> Option<u32> {
    u32::try_from(id).ok().filter(|id| *id != 0)
}

#[cfg(bedrock_horizon_gameplay)]
#[allow(unexpected_cfgs)]
pub struct DirectVillagerGameplay<L> {
    pub level: L,
    /// The ONE owner of spawner/siege state: moved in via
    /// `with_state`, moved back out via `into_state`, never
    /// copied or split into adapter-owned duplicates.
    state: DirectVillagerState,
}

/// The direct adapter's persistent state: Horizon's own
/// wandering-trader `Spawner` clock + `VillageSiege` flags,
/// held by the caller across passes/ticks instead of rebuilt
/// fresh inside every `DirectVillagerGameplay::new` (wave 2).
/// One instance per world/session; tick/load/save contract is
/// the same shape as the fallback [`TraderSpawnerState`] hook
/// server.rs already runs live, over Horizon's real clock.
/// SERVER-READY SINGLE OWNER: fields are private, the state
/// is not `Clone`, load is once-only, and the adapter moves
/// it in/out whole (`with_state`/`into_state`) — the server
/// holds exactly one in its world state, loads the pair once
/// at start, ticks `tick_attempt` per overworld tick,
/// resolves placement, persists `spawner_save_pair`, and
/// lends it to the entities social pass per pass. The type
/// exists in BOTH builds (fallback clocks under opt-out), so
/// that server field needs no cfg. LIVE (wave 5 refresh):
/// server.rs holds one of these (default build), loads the
/// pair once, ticks/resolves/persists the trader clock, and
/// drives the siege on it (`tick_village_siege`): night
/// decision AND zombie spawning (20 zombies) are wired
/// server-side in the default build but off by default
/// behind the `village-siege` opt-in (EXBY option A).
/// Java/Horizon feature, not Bedrock vanilla — do not
/// claim it vanilla (see file header).
#[cfg(bedrock_horizon_gameplay)]
#[allow(unexpected_cfgs)]
#[derive(Default)]
pub struct DirectVillagerState {
    spawner: horizon_gameplay::wandering_trader::Spawner,
    siege: horizon_gameplay::village_siege::VillageSiege,
}

/// Opt-out build (`BH_NO_HORIZON_GAMEPLAY=1`): the same
/// server-held state over the fallback clocks, with the
/// identical load/save/tick/resolve/siege API, so server code
/// holds ONE `DirectVillagerState` field unconditionally and
/// never cfg-branches on which clock is inside. Only the
/// spawner/siege implementation differs (adapted fallback,
/// not Horizon — see `TraderSpawnerState`).
#[cfg(not(bedrock_horizon_gameplay))]
#[allow(unexpected_cfgs)]
#[derive(Default)]
pub struct DirectVillagerState {
    spawner: TraderSpawnerState,
    siege: VillageSiegeState,
    loaded: bool,
}
#[cfg(not(bedrock_horizon_gameplay))]
#[allow(unexpected_cfgs)]
impl DirectVillagerState {
    pub fn new() -> Self { Self::default() }
    /// Load once; a second load is rejected (`false`, state
    /// untouched) — same single-owner contract as the direct
    /// build.
    pub fn load_spawner_pair(&mut self, saved: Option<(i32, i32)>)
        -> bool
    {
        if self.loaded { return false; }
        self.loaded = true;
        self.spawner.load(saved);
        true
    }
    pub fn spawner_save_pair(&self) -> Option<(i32, i32)> {
        self.spawner.to_save()
    }
    pub fn spawner_saved(&mut self) { self.spawner.saved(); }
    pub fn spawner_is_loaded(&self) -> bool { self.loaded }
    pub fn tick_attempt(&mut self, roll_0_to_99: i32)
        -> TraderSpawnAttempt
    {
        self.spawner.tick_attempt(roll_0_to_99)
    }
    pub fn resolve_attempt(&mut self, result: TraderSpawnResult)
        -> bool
    {
        self.spawner.resolve_attempt(result)
    }
    pub fn siege_set_tonight(&mut self, tonight: bool) {
        self.siege.set_tonight(tonight);
    }
    pub fn siege_is_over(&self) -> bool { self.siege.is_over() }
    pub fn siege_is_set_up(&self) -> bool { self.siege.is_set_up() }
    pub fn siege_abandon(&mut self) { self.siege.abandon(); }
}

#[cfg(bedrock_horizon_gameplay)]
#[allow(unexpected_cfgs)]
fn direct_spawner_load(
    spawner: &mut horizon_gameplay::wandering_trader::Spawner,
    saved: Option<(i32, i32)>,
) {
    spawner.load_pair(saved);
}

#[cfg(bedrock_horizon_gameplay)]
#[allow(unexpected_cfgs)]
fn direct_spawner_save_pair(
    spawner: &horizon_gameplay::wandering_trader::Spawner,
) -> Option<(i32, i32)> {
    spawner.save_pair()
}

#[cfg(bedrock_horizon_gameplay)]
#[allow(unexpected_cfgs)]
fn direct_spawner_tick_attempt(
    spawner: &mut horizon_gameplay::wandering_trader::Spawner,
    roll_0_to_99: i32,
) -> TraderSpawnAttempt {
    spawner.tick_attempt(roll_0_to_99)
}

#[cfg(bedrock_horizon_gameplay)]
#[allow(unexpected_cfgs)]
impl DirectVillagerState {
    pub fn new() -> Self { Self::default() }
    /// Load the persisted `(spawn_delay, spawn_chance)` pair
    /// once, on a fresh state (`None` = fresh world). Values
    /// are sanitized; Horizon's clock does not reset its
    /// 1200-tick check interval on load, so load before the
    /// first tick, never mid-session. Single-owner guard: a
    /// second load is rejected (`false`, clock untouched)
    /// instead of silently resetting a live session's clock —
    /// the server loads exactly once at world start.
    pub fn load_spawner_pair(&mut self, saved: Option<(i32, i32)>)
        -> bool
    {
        if self.spawner.is_loaded() { return false; }
        direct_spawner_load(&mut self.spawner, saved);
        true
    }
    /// Pair to persist, if loaded and changed since last save.
    pub fn spawner_save_pair(&self) -> Option<(i32, i32)> {
        direct_spawner_save_pair(&self.spawner)
    }
    pub fn spawner_saved(&mut self) { self.spawner.saved(); }
    pub fn spawner_is_loaded(&self) -> bool {
        self.spawner.is_loaded()
    }
    /// One server tick of the trader clock (overworld, mob
    /// spawning on, one call per tick - no lag catch-up burst).
    pub fn tick_attempt(&mut self, roll_0_to_99: i32)
        -> TraderSpawnAttempt
    {
        direct_spawner_tick_attempt(&mut self.spawner, roll_0_to_99)
    }
    /// Placement outcome after `Attempt`; true when the chance
    /// reset (`Spawned`/`NoPlayers`, as Horizon `spawn`).
    pub fn resolve_attempt(&mut self, result: TraderSpawnResult)
        -> bool
    {
        match result {
            TraderSpawnResult::Spawned
            | TraderSpawnResult::NoPlayers => {
                self.spawner.spawned();
                true
            }
            TraderSpawnResult::Failed => false,
        }
    }
    pub fn siege_set_tonight(&mut self, tonight: bool) {
        self.siege.set_tonight(tonight);
    }
    pub fn siege_is_over(&self) -> bool { self.siege.is_over() }
    pub fn siege_is_set_up(&self) -> bool { self.siege.is_set_up() }
    pub fn siege_abandon(&mut self) { self.siege.abandon(); }
    /// Lend the held Horizon siege state whole to the
    /// `village_siege::tick` adapter (single owner; the tick
    /// drives night/setup/counters on this state, no copy).
    pub fn siege_mut(
        &mut self,
    ) -> &mut horizon_gameplay::village_siege::VillageSiege {
        &mut self.siege
    }
}

#[cfg(bedrock_horizon_gameplay)]
#[allow(unexpected_cfgs)]
impl<L> DirectVillagerGameplay<L> {
    pub fn new(level: L) -> Self {
        Self::with_state(level, DirectVillagerState::new())
    }
    /// Adapter over caller-held persistent state: the spawner
    /// clock and siege flags survive the pass instead of
    /// restarting (the wave-2 live-state hook; pair with
    /// [`Self::into_state`]).
    pub fn with_state(level: L, state: DirectVillagerState) -> Self {
        Self { level, state }
    }
    /// Hand the persistent state back after the pass — the
    /// same single owner that was moved in, clock and siege
    /// flags intact.
    pub fn into_state(self) -> (L, DirectVillagerState) {
        (self.level, self.state)
    }
    /// Borrow the carried state (save-pair / siege reads
    /// without ending the pass).
    pub fn state(&self) -> &DirectVillagerState { &self.state }
    pub fn state_mut(&mut self) -> &mut DirectVillagerState {
        &mut self.state
    }
    /// Tick the direct trader clock one server tick; same
    /// contract as [`DirectVillagerState::tick_attempt`].
    pub fn tick_trader_spawner(&mut self, roll_0_to_99: i32)
        -> TraderSpawnAttempt
    {
        self.state.tick_attempt(roll_0_to_99)
    }
    pub fn resolve_trader_attempt(&mut self,
                                  result: TraderSpawnResult) -> bool
    {
        self.state.resolve_attempt(result)
    }
}

#[cfg(bedrock_horizon_gameplay)]
#[allow(unexpected_cfgs)]
impl<L> VillagerGameplayAdapter for DirectVillagerGameplay<L>
where
    L: horizon_gameplay::villager_level::VillagerLevel,
{
    fn is_direct_horizon(&self) -> bool { true }

    fn reputation_tick(&mut self, _world: &mut VillagerWorld) -> usize {
        horizon_gameplay::villagers::villager_reputation_tick(
            &mut self.level);
        0 // angry-event count is not surfaced by Horizon
    }
    fn pickups(&mut self, _world: &mut VillagerWorld) -> usize {
        horizon_gameplay::villagers::villager_pickups(&mut self.level);
        0 // stacks taken are not surfaced by Horizon
    }
    fn item_sense(&self, _world: &VillagerWorld, _id: u64)
        -> Option<[f64; 3]>
    {
        // Sense is a whole-level pass in Horizon and writes the
        // wanted item into each villager's brain; nothing to return
        // across this boundary, and it needs `&mut` level access the
        // shared trait signature does not grant. The bridge level's
        // tick calls `villager_item_sense` itself.
        None
    }
    fn meet(&mut self, _world: &mut VillagerWorld, a: u64, b: u64)
        -> usize
    {
        let (Some(a), Some(b)) =
            (horizon_villager_id(a), horizon_villager_id(b))
        else { return 0 };
        horizon_gameplay::villagers::villager_meet(
            &mut self.level, a, b)
    }
    fn golem_check(&mut self, _world: &mut VillagerWorld, id: u64,
                   needed: usize) -> bool
    {
        if let Some(id) = horizon_villager_id(id) {
            horizon_gameplay::villagers::villager_golem_check(
                &mut self.level, id, needed);
        }
        false // whether a golem spawned is not surfaced by Horizon
    }
    fn try_spawn_iron_golem(&mut self, _world: &mut VillagerWorld,
                            start: BlockPos) -> bool
    {
        horizon_gameplay::villagers::try_spawn_iron_golem(
            &mut self.level, start)
    }
    /// Returns "villager known", not "composter worked": Horizon
    /// no-ops on a non-composter `pos` without surfacing it.
    fn work_at_composter(&mut self, _world: &mut VillagerWorld,
                         id: u64, pos: BlockPos) -> bool
    {
        let Some(id) = horizon_villager_id(id) else { return false };
        let known = horizon_gameplay::villagers::villager_index(
            &self.level, id).is_some();
        horizon_gameplay::villagers::villager_work_at_composter(
            &mut self.level, id, pos);
        known
    }
    fn make_bread(&mut self, _world: &mut VillagerWorld, id: u64)
        -> i32
    {
        if let Some(i) = horizon_villager_id(id).and_then(|id| {
            horizon_gameplay::villagers::villager_index(&self.level, id)
        }) {
            horizon_gameplay::villagers::villager_make_bread(
                &mut self.level, i);
        }
        0 // loaves made are not surfaced by Horizon
    }
    /// Direct Horizon `UseBonemeal` tick: grow + level event
    /// 1505 + reservoir repick over the level's seeded crop
    /// snapshot. The fallback trait default (consume-only,
    /// caller grows) no longer runs on the direct path.
    /// `birth` deliberately keeps the fallback default here:
    /// Horizon's `villager_birth` is test-only in gameplay
    /// because Bedrock breeding (`villager_birth_bed`) is
    /// the live path; wiring both would double-breed, so
    /// finalizeSpawn-for-birth stays honest-parked, not faked.
    fn bonemeal(&mut self, _world: &mut VillagerWorld, id: u64,
                pos: BlockPos) -> bool
    {
        let Some(id) = horizon_villager_id(id) else { return false };
        horizon_gameplay::villagers::villager_bonemeal(
            &mut self.level,
            id,
            horizon_core::position::BlockPos::new(
                pos[0], pos[1], pos[2]));
        true // grown/not is not surfaced by Horizon
    }
    fn trader_spawner_due(&mut self, _world: &mut VillagerWorld)
        -> Option<i32>
    {
        self.state.spawner.due()
    }
    fn trader_spawned(&mut self, _world: &mut VillagerWorld) {
        self.state.spawner.spawned();
    }
    fn nearest_bell(&self, poi: &PoiManager, from: BlockPos,
                    range: i32) -> Option<BlockPos>
    {
        // Live Horizon `find_first_poi` over this file's POI
        // records (the &World/&BlockFacts form,
        // `wandering_trader::nearest_bell`, needs bridge state).
        find_first_poi_fallback(poi, from, range, PoiType::Meeting)
    }
    fn is_village(&self, poi: &PoiManager, center: BlockPos) -> bool {
        // Same live Horizon call as `PoiManager::is_village`.
        poi.is_village(center)
    }
    fn siege_set_tonight(&mut self, _world: &mut VillagerWorld,
                         tonight: bool)
    {
        self.state.siege.set_tonight(tonight);
    }
    fn siege_is_over(&self, _world: &VillagerWorld) -> bool {
        self.state.siege.is_over()
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane4 {
    use super::*;
    const P: Uuid = [1, 2, 3, 4];

    fn world_with_village() -> VillagerWorld {
        let mut world = VillagerWorld { host_uuid: Some(P),
            ..Default::default() };
        let _ = world.poi.register_block([0, 64, 0], "minecraft:bell", false);
        let _ = world.poi.register_block([1, 64, 0], "minecraft:composter", false);
        for i in 0..3 {
            let _ = world.poi.register_block([i, 64, 5],
                                     "minecraft:bed", true);
            assert!(world.poi.claim([i, 64, 5], 100 + i as u64));
        }
        let mut farmer = VillagerActor::new(1, [1, 64, 1],
                                            Profession::Farmer);
        farmer.bed = Some([0, 64, 5]);
        farmer.sleeping = true;
        farmer.add_item("minecraft:wheat", 9);
        farmer.add_item("minecraft:bone_meal", 1);
        farmer.trader.offers.push(TradeOffer::new(
            1, "minecraft:wheat", 20, "minecraft:emerald", 1, 16, 2));
        world.villagers.push(farmer);
        world.villagers.push(VillagerActor::new(
            2, [2, 64, 1], Profession::Librarian));
        world
    }

    #[test]
    fn lane4_fallback_villagers_trade_poi() {
        let mut a = BedrockVillagerAdapter;
        assert!(!a.is_direct_horizon());
        // Must hold in BOTH builds (this test also runs under
        // --cfg bedrock_horizon_gameplay, where the const is true).
        // (No #[allow(unexpected_cfgs)] here: on a statement it
        // was an unused-attribute warning in log2; the item-level
        // allow on the const is the effective one.)
        assert_eq!(VILLAGER_GAMEPLAY_WIRED,
                   cfg!(bedrock_horizon_gameplay));
        let mut world = world_with_village();

        // POI via horizon_adapter classification + find order.
        assert_eq!(a.poi_for_block("minecraft:blast_furnace", false),
                   Some(PoiType::Armorer));
        assert_eq!(a.nearest_bell(&world.poi, [40, 64, 0], 48),
                   Some([0, 64, 0]));
        assert_eq!(a.nearest_poi(&world.poi, [1, 64, 1],
                                 PoiType::Farmer, POI_SEARCH_RADIUS),
                   Some([1, 64, 0]));
        assert!(a.is_village(&world.poi, [0, 64, 0]));
        assert!(a.golem_check(&mut world, 1, 3));
        assert!(a.try_spawn_iron_golem(&mut world, [0, 64, 0]));

        // Trade: price via adapter arithmetic, gossip on execute.
        let offer = world.villagers[0].trader.offers[0].clone();
        assert_eq!(a.trade_price(&offer, 0, HeroDiscount::default()), 20);
        let outcome = a.execute_trade(&mut world, 1, 0, P,
                                      HeroDiscount::default(), 4).unwrap();
        assert_eq!(outcome.price, 20);
        assert_eq!(a.reputation_of(&world, 1, P), 2, "trading gossip");
        assert_eq!(a.reputation(&world, 1), 2, "host reputation");
        assert_eq!(world.villagers[0].last_traded_player, Some(P));
        // Link the farmer in the registry (bed + job site
        // tickets actually held): restock/work read the
        // registry, not the cached fields alone.
        assert!(world.poi.release([0, 64, 5], 100));
        assert!(world.poi.claim([0, 64, 5], 1));
        assert!(world.poi.claim([1, 64, 0], 1));
        world.game_time = 1000;
        world.day = 1;
        assert!(a.restock(&mut world, 1));
        assert_eq!(world.villagers[0].trader.offers[0].uses, 0);

        // Reputation tick drains hurt queue; meet transfers gossip.
        world.villagers[1].pending_hurt_by.push(P);
        assert_eq!(a.reputation_tick(&mut world), 1);
        assert_eq!(a.reputation_of(&world, 2, P), -25);
        assert!(a.meet(&mut world, 1, 2) >= 1);
        assert_eq!(a.murdered(&mut world, [1, 64, 1], P, 16), 2);
        assert!(a.reputation_of(&world, 1, P) < 0);

        // Work: bread from wheat at the composter POI, bonemeal use.
        assert!(a.work_at_composter(&mut world, 1, [1, 64, 0]));
        assert_eq!(world.villagers[0].count_item("minecraft:bread"), 3);
        assert_eq!(world.villagers[0].count_item("minecraft:wheat"), 0);
        assert!(a.bonemeal(&mut world, 1, [2, 64, 2]));
        assert!(!a.bonemeal(&mut world, 1, [2, 64, 2]));

        // Pickups/sense/throw/kick/birth.
        world.dropped.push(DroppedItem { item: "minecraft:wheat",
            count: 4, pos: [1.5, 64.5, 1.5] });
        world.dropped.push(DroppedItem { item: "minecraft:stone",
            count: 1, pos: [1.5, 64.5, 1.5] });
        assert_eq!(a.item_sense(&world, 1), Some([1.5, 64.5, 1.5]));
        assert_eq!(a.pickups(&mut world), 1, "stone not wanted");
        assert_eq!(world.dropped.len(), 1);
        let thrown = a.throw_item([0.0, 64.0, 0.0], 65.62,
                                  [3.0, 64.0, 4.0],
                                  "minecraft:bread", 1);
        assert!((thrown.velocity[0] - 0.18).abs() < 1e-6);
        assert!(a.kick_out_of_bed(&mut world, [0, 64, 5]));
        assert!(!world.villagers[0].sleeping);
        let _ = world.poi.register_block([4, 64, 5], "minecraft:bed", true);
        assert_eq!(a.birth(&mut world, 1, 2, None), Some([4, 64, 5]));
        assert_eq!(world.villagers.len(), 3);
        assert_eq!(world.villagers[2].bed, Some([4, 64, 5]));
    }

    #[test]
    fn lane4_spawner_clock_and_siege() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        // 24000-tick spawn delay, checked every 1200 ticks.
        let mut due = None;
        for _ in 0..24_000 {
            due = a.trader_spawner_due(&mut world).or(due);
        }
        assert_eq!(due, Some(25), "first chance roll is 25");
        a.trader_spawned(&mut world);
        assert!(!world.siege.is_over() || world.siege.tonight == false);
        a.siege_set_tonight(&mut world, true);
        assert!(!a.siege_is_over(&world));
        a.siege_set_tonight(&mut world, false);
        assert!(a.siege_is_over(&world));
        // Save/load round trip of the fallback clock.
        let mut spawner = TraderSpawnerState::default();
        spawner.load(Some((12000, 50)));
        assert!(spawner.is_loaded());
        assert_eq!(spawner.to_save(), None, "not dirty yet");
        for _ in 0..1200 { spawner.due(); }
        assert_eq!(spawner.to_save(), Some((10800, 50)));
        spawner.saved();
        assert_eq!(spawner.to_save(), None);
    }

    #[test]
    fn lane4_restock_new_day_demand_and_poi_locality() {
        // New day: missed-restock demand uses CURRENT uses, uses
        // survive until restock(), and the restock is counted.
        let mut t = TraderState::default();
        t.offers.push(TradeOffer::new(1, "minecraft:wheat", 20,
                                      "minecraft:emerald", 1, 2, 10));
        assert!(t.execute(0, 4).is_some() && t.execute(0, 4).is_some());
        t.check_day = 1;
        assert!(t.should_restock(24_000, 2), "new day needs restock");
        assert_eq!(t.offers[0].uses, 2, "not cleared by the gate");
        assert_eq!(t.offers[0].demand, 4,
                   "2 missed * (uses-(max-uses)) = 2*2");
        t.restock(24_000);
        assert_eq!(t.offers[0].uses, 0);
        assert_eq!(t.offers[0].demand, 6, "restock demand update");
        assert_eq!(t.restocks_today, 1, "counted, not free");
        // Claimed beds in a far village do not ready a golem here.
        let mut m = PoiManager::new();
        let _ = m.register_block([0, 64, 0], "minecraft:bell", false);
        for i in 0..3 {
            let _ = m.register_block([1000 + i, 64, 5],
                             "minecraft:bed", true);
            assert!(m.claim([1000 + i, 64, 5], 100 + i as u64));
        }
        assert_eq!(m.claimed_count(PoiType::Home), 3);
        assert_eq!(m.claimed_count_near(PoiType::Home, [0, 64, 0], 64), 0);
        assert!(!m.golem_summon_ready([0, 64, 0]));
        assert!(m.golem_summon_ready([1000, 64, 0]),
                "the far beds do ready their own village");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_lane {
    use super::*;
    const P: Uuid = [1, 2, 3, 4];

    #[test]
    fn village_is_section_rule_not_radius() {
        let mut m = PoiManager::new();
        let _ = m.register_block([0, 64, 0], "minecraft:bell", false);
        assert!(m.is_village([31, 64, 0]), "one section over");
        assert!(!m.is_village([32, 64, 0]),
                "two sections over: old 64-block radius said yes");
        assert!(!m.is_village([0, 96, 0]), "y sections count too");
        assert_eq!(m.nearest_free([0, 64, 0], PoiType::Meeting, -1), None);
        assert_eq!(find_first_poi_fallback(&m, [0, 64, 0], -1,
                                           PoiType::Meeting), None);
        let rec = PoiRecord { pos: [i32::MIN, 0, 0],
                              kind: PoiType::Home, holders: vec![1] };
        assert!(!rec.holder_in_range([i32::MAX, 0, 0]),
                "extreme coords must not overflow-panic");
    }

    #[test]
    fn village_centers_prune_keeps_section_edges() {
        // `is_village` now collects only neighbouring
        // sections (x-slab radius 31) instead of hashing
        // the whole world registry per call; the verdict
        // must stay the section rule at every edge.
        let claimed_bed = |pos: BlockPos| {
            let mut m = PoiManager::new();
            m.register(pos, PoiType::Home).discard();
            m.records.get_mut(&pos).unwrap().holders = vec![7];
            m
        };
        // Slab edges: one section over at dx = +/-31
        // (centre/record at opposite section edges).
        assert!(claimed_bed([31, 64, 0]).is_village([0, 64, 0]));
        assert!(claimed_bed([-16, 64, 0]).is_village([15, 64, 0]));
        // Two sections over on x/z/y never counts, however
        // close the block distance looks on other axes.
        assert!(!claimed_bed([32, 64, 0]).is_village([0, 64, 0]));
        assert!(!claimed_bed([0, 64, 32]).is_village([0, 64, 0]));
        assert!(claimed_bed([0, 64, 31]).is_village([0, 64, 0]));
        assert!(claimed_bed([0, 80, 0]).is_village([0, 64, 0]));
        assert!(!claimed_bed([0, 96, 0]).is_village([0, 64, 0]));
        // Negative coordinates use floor sections.
        assert!(claimed_bed([-1, 64, -1]).is_village([-16, 64, -16]));
        assert!(!claimed_bed([-1, 64, 0]).is_village([-33, 64, 0]));
        // A far village plus a local phantom bed: neither
        // makes the origin a village, the far one still is.
        let mut m = claimed_bed([10_000, 64, 10_000]);
        m.register([10_002, 64, 10_000], PoiType::Meeting)
            .discard();
        m.register([0, 64, 0], PoiType::Home).discard();
        m.records.get_mut(&[0, 64, 0]).unwrap().holders =
            vec![0];
        assert!(!m.is_village([0, 64, 0]),
                "phantom bed + far village is no village");
        assert!(m.is_village([10_000, 64, 10_000]));
    }

    #[test]
    fn trade_satisfied_hero_clamp_xp_table() {
        let mut o = TradeOffer::new(1, "minecraft:wheat", 20,
                                    "minecraft:emerald", 1, 16, 2);
        assert!(o.satisfied_by(Some(("minecraft:wheat", 20)),
                               Some(("minecraft:stone", 1)), 0, 0),
                "empty second cost accepts anything in slot B");
        o.buy_b = Some("minecraft:book");
        o.buy_b_count = 0;
        assert!(o.satisfied_by(Some(("minecraft:wheat", 20)), None, 0, 0),
                "zero-count second cost is empty");
        o.buy_b_count = 1;
        assert!(!o.satisfied_by(Some(("minecraft:wheat", 20)), None, 0, 0));
        assert!(o.satisfied_by(Some(("minecraft:wheat", 20)),
                               Some(("minecraft:book", 1)), 0, 0));
        assert_eq!(o.price_for(0, 99), o.price_for(0, 5),
                   "hero discount caps at level V");
        let mut offers = vec![o.clone()];
        update_special_prices(&mut offers, 0, Some(-3));
        assert_eq!(offers[0].special_price_diff,
                   { let mut v = vec![o.clone()];
                     update_special_prices(&mut v, 0, Some(0));
                     v[0].special_price_diff },
                   "negative amplifier clamps to hero I, not less");
        // `min_xp`/`max_xp` bounds are pinned by the canonical
        // owner's tests (`villager_level`), not restated here.
    }

    #[test]
    fn hero_discount_clamp_default_amplifier() {
        assert_eq!(HeroDiscount::default().level(), 0);
        assert_eq!(HeroDiscount::default().amplifier(), None);
        assert_eq!(HeroDiscount::new(-3).level(), 0,
                   "negative read is no hero, never a surcharge");
        assert_eq!(HeroDiscount::new(1).amplifier(), Some(0));
        assert_eq!(HeroDiscount::new(5).amplifier(), Some(4));
        assert_eq!(HeroDiscount::new(99).level(), 5,
                   "/effect past V clamps to the 55% cap");
        assert_eq!(HeroDiscount::new(i32::MAX).level(), 5);
        assert_eq!(HeroDiscount::new(i32::MIN).level(), 0);
    }

    #[test]
    fn hero_peek_charge_same_read() {
        // 24-count fixture (supervisor §1): 24 -> 17 @I -> 11 @V.
        let mut t = TraderState::default();
        t.offers.push(TradeOffer::new(1, "minecraft:wheat", 24,
                                      "minecraft:emerald", 1, 16, 2));
        let offer = t.offers[0].clone();
        assert_eq!(offer.price_with(0, HeroDiscount::default()), 24);
        assert_eq!(offer.price_with(0, HeroDiscount::new(1)), 17);
        assert_eq!(offer.price_with(0, HeroDiscount::new(5)), 11);
        assert_eq!(offer.price_with(0, HeroDiscount::new(99)), 11,
                   "clamped read prices as hero V");
        assert_eq!(offer.price_for(0, 99), 11,
                   "raw-level wrapper clamps the same way");
        // One read threaded peek -> can-pay -> charge: all
        // three agree, charge is the peeked price.
        let hero = HeroDiscount::new(5);
        let peek = t.peek_price(0, 0, hero).unwrap();
        assert_eq!(peek, 11);
        assert!(offer.satisfied_by_hero(
            Some(("minecraft:wheat", peek)), None, 0, hero));
        assert!(!offer.satisfied_by_hero(
            Some(("minecraft:wheat", peek - 1)), None, 0, hero),
            "can-pay validates the charged price, not base");
        let charged = t.execute_priced(0, 0, hero, 4).unwrap();
        assert_eq!(charged.price, peek, "charge == peek, same read");
        assert_eq!(t.offers[0].uses, 1);
        // A fresh read at a different level reprices both
        // sides together (effect expired between trades).
        let hero = HeroDiscount::new(1);
        assert_eq!(t.peek_price(0, 0, hero), Some(17));
        assert_eq!(t.execute_priced(0, 0, hero, 4).unwrap().price, 17);
        assert_eq!(t.peek_price(9, 0, hero), None, "no such offer");
        assert!(t.execute_priced(9, 0, hero, 4).is_none());
    }

    #[test]
    fn hero_execute_priced_out_of_stock_charges_nothing() {
        let mut t = TraderState::default();
        t.offers.push(TradeOffer::new(1, "minecraft:wheat", 24,
                                      "minecraft:emerald", 1, 1, 2));
        let hero = HeroDiscount::new(5);
        assert_eq!(t.execute_priced(0, 0, hero, 4).unwrap().price, 11);
        // Peek still lists the price (UI shows out-of-stock
        // offers priced); the charge refuses and uses stay.
        assert_eq!(t.peek_price(0, 0, hero), Some(11));
        assert!(t.execute_priced(0, 0, hero, 4).is_none());
        assert_eq!(t.offers[0].uses, 1, "no charge on refusal");
    }

    #[test]
    fn restock_corrupt_counter_clamped() {
        let mut t = TraderState::default();
        t.offers.push(TradeOffer::new(1, "minecraft:wheat", 20,
                                      "minecraft:emerald", 1, 2, 10));
        assert!(t.execute(0, 4).is_some());
        t.restocks_today = 99;
        t.check_day = 1;
        assert!(t.should_restock(24_000, 2));
        assert_eq!(t.offers[0].demand, 0,
                   "missed restocks clamp to 0..=2, never negative");
        assert_eq!(t.restocks_today, 0);
    }

    #[test]
    fn fallback_meet_one_way_birth_and_composter_gates() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        let _ = world.poi.register_block([1, 64, 0], "minecraft:composter", false);
        let _ = world.poi.register_block([4, 64, 5], "minecraft:bed", true);
        world.villagers.push(VillagerActor::new(
            1, [1, 64, 1], Profession::Farmer));
        world.villagers.push(VillagerActor::new(
            2, [2, 64, 1], Profession::Librarian));
        world.villagers[1].gossips
            .add_event(P, ReputationEvent::VillagerHurt);
        assert!(a.meet(&mut world, 1, 2) >= 1, "a hears b");
        assert_eq!(a.reputation_of(&world, 1, P), -5, "25-20 transfer");
        assert_eq!(a.reputation_of(&world, 2, P), -25, "b unchanged");
        assert_eq!(a.meet(&mut world, 2, 1), 0,
                   "reverse meet inside the 1200-tick gossip gate");
        // Composter: only a known farmer holding its ticket
        // (registry wins; unclaimed is not success).
        assert!(!a.work_at_composter(&mut world, 1, [1, 64, 0]),
                "farmer without the composter ticket cannot work it");
        assert!(world.poi.claim([1, 64, 0], 1));
        assert!(!a.work_at_composter(&mut world, 99, [1, 64, 0]));
        assert!(!a.work_at_composter(&mut world, 2, [1, 64, 0]));
        assert!(a.work_at_composter(&mut world, 1, [1, 64, 0]));
        // Birth guards.
        assert_eq!(a.birth(&mut world, 1, 1, None), None,
                   "parent == partner");
        assert_eq!(a.birth(&mut world, 1, 2, Some(([1, 64, 0], None))),
                   None, "composter POI is not a bed");
        assert_eq!(a.birth(&mut world, 1, 2, Some(([4, 64, 5], None))),
                   Some([4, 64, 5]));
        assert_eq!(world.villagers.len(), 3);
        // Zero-count drops are not pickups.
        world.dropped.push(DroppedItem { item: "minecraft:wheat",
            count: 0, pos: [1.5, 64.5, 1.5] });
        assert_eq!(a.pickups(&mut world), 0);
        assert_eq!(world.dropped.len(), 1);
        assert!(!a.golem_check(&mut world, 1, 0));
    }

    #[test]
    fn raid_peaceful_and_negative_omen() {
        let mut r = Raid::new([0, 64, 0], 0, 7);
        assert_eq!(r.tick(0, true), None);
        assert_eq!(r.status, RaidStatus::Stopped,
                   "peaceful raid ends, not Ongoing to timeout");
        let mut r2 = Raid::new([0, 64, 0], 2, 7);
        assert!(r2.absorb_omen(-3));
        assert_eq!(r2.omen_level, 1, "negative amplifier = level I");
    }

    #[test]
    fn birth_bed_scan_claimed_neighbours_radius() {
        let from = [0, 64, 0];
        // Parents' claimed beds never count for the child, and
        // (name-only scan) neither does the foot half next to one.
        let claimed = [[2, 64, 0], [3, 64, 3]];
        let candidates = [[2, 64, 0], [3, 64, 0], [3, 64, 3],
                          [6, 64, 0], [6, 64, 0], [0, 64, 6]];
        assert_eq!(
            free_birth_beds(&candidates, &claimed, from,
                            BirthBedScan::default()),
            vec![[0, 64, 6], [6, 64, 0]],
            "claimed + foot halves out, dupes out, tie by position");
        // True head positions: a bed touching a claimed bed is a
        // real neighbouring bed and stays eligible.
        assert_eq!(
            pick_free_birth_bed(&candidates, &claimed, from,
                                BirthBedScan::poi_heads()),
            Some([3, 64, 0]));
        // No extra bed at all => no birth.
        assert_eq!(pick_free_birth_bed(&claimed, &claimed, from,
                                       BirthBedScan::default()), None);
        assert_eq!(pick_free_birth_bed(&[], &[], from,
                                       BirthBedScan::default()), None);
        // Radius is inclusive and Euclidean: 48 counts, 49 and
        // the 48/48 diagonal do not; negative radius finds none.
        let edge = [[48, 64, 0], [49, 64, 0], [48, 64, 48]];
        assert_eq!(free_birth_beds(&edge, &[], from,
                                   BirthBedScan::default()),
                   vec![[48, 64, 0]]);
        assert!(free_birth_beds(&edge, &[], from, BirthBedScan {
            radius: -1, exclude_claimed_neighbours: true }).is_empty());
        // Extreme coordinates must not overflow-panic.
        assert_eq!(pick_free_birth_bed(
            &[[i32::MAX, 64, 0]], &[[i32::MIN, 64, 0]],
            [i32::MAX, 64, 0], BirthBedScan::default()),
            Some([i32::MAX, 64, 0]));
    }

    #[test]
    fn birth_bed_claim_atomic_and_stale_holder() {
        let mut m = PoiManager::new();
        for x in [2, 5, 9] {
            let _ = m.register_block([x, 64, 0], "minecraft:bed", true);
        }
        let _ = m.register_block([1, 64, 0], "minecraft:composter", false);
        assert!(m.claim([2, 64, 0], 100), "parent's bed");
        // Nearest free bed is claimed for the child in the same
        // step; the job site at x=1 is never a birth bed.
        assert_eq!(m.claim_free_birth_bed([0, 64, 0], 101),
                   Some([5, 64, 0]));
        assert_eq!(m.claimed_by(101, PoiType::Home),
                   Some([5, 64, 0]));
        // A second birth in the same pass gets a different bed.
        assert_eq!(m.claim_free_birth_bed([0, 64, 0], 102),
                   Some([9, 64, 0]));
        // All beds claimed => None, and nothing extra claimed.
        assert_eq!(m.claim_free_birth_bed([0, 64, 0], 103), None);
        assert_eq!(m.claimed_by(103, PoiType::Home), None);
        // Stale ticket under the fresh child id: that bed is
        // skipped (its ticket was never free for this birth),
        // the next free bed is claimed instead.
        let mut m2 = PoiManager::new();
        for x in [2, 5] {
            let _ = m2.register_block([x, 64, 0], "minecraft:bed", true);
        }
        m2.records.get_mut(&[2, 64, 0]).unwrap().holders.push(7);
        // Home has one ticket, so the stale-holder bed is not
        // free at all and must not be re-claimed as the birth bed.
        assert_eq!(m2.free_home_beds([0, 64, 0], POI_SEARCH_RADIUS),
                   vec![[5, 64, 0]]);
        assert_eq!(m2.claim_free_birth_bed([0, 64, 0], 7),
                   Some([5, 64, 0]));
        // Out-of-radius beds do not ready a birth.
        let mut m3 = PoiManager::new();
        let _ = m3.register_block([49, 64, 0], "minecraft:bed", true);
        assert_eq!(m3.claim_free_birth_bed([0, 64, 0], 1), None);
    }

    #[test]
    fn fallback_birth_scans_and_claims_free_bed() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        // Two claimed parent beds + exactly one extra bed.
        for x in [2, 4, 8] {
            let _ = world.poi.register_block([x, 64, 0],
                                     "minecraft:bed", true);
        }
        assert!(world.poi.claim([2, 64, 0], 1));
        assert!(world.poi.claim([4, 64, 0], 2));
        world.villagers.push(VillagerActor::new(
            1, [0, 64, 0], Profession::Farmer));
        world.villagers.push(VillagerActor::new(
            2, [1, 64, 0], Profession::Librarian));
        // `child: None` scans: baby claims the extra bed.
        assert_eq!(a.birth(&mut world, 1, 2, None), Some([8, 64, 0]));
        assert_eq!(world.villagers.len(), 3);
        assert_eq!(world.villagers[2].bed, Some([8, 64, 0]));
        // No extra bed left: no second baby, no stolen bed.
        assert_eq!(a.birth(&mut world, 1, 2, None), None);
        assert_eq!(world.villagers.len(), 3);
        assert_eq!(world.poi.claimed_by(1, PoiType::Home),
                   Some([2, 64, 0]));
    }

    #[test]
    fn trader_spawner_escalation_cap_roll_boundary() {
        let mut sp = TraderSpawnerState::default();
        sp.load(None);
        // 23_999 ticks: no attempt due yet (due() is the
        // production clock; getters are test-only in Horizon).
        assert!((0..23_999).all(|_| sp.due().is_none()));
        // Inclusive roll: 25 succeeds at chance 25 (26/100 rolls).
        assert_eq!(sp.tick_attempt(25),
                   TraderSpawnAttempt::Attempt { chance: 25 });
        assert_eq!(sp.to_save(), Some((24_000, 50)),
                   "escalates before placement");
        assert!(!sp.resolve_attempt(TraderSpawnResult::Failed));
        assert_eq!(sp.to_save(), Some((24_000, 50)),
                   "failed placement keeps it");
        // Failed rolls escalate 50 -> 75 -> capped 75.
        assert!((0..23_999).all(|_| sp.due().is_none()));
        assert_eq!(sp.tick_attempt(51),
                   TraderSpawnAttempt::RollFailed { chance: 50 });
        assert_eq!(sp.to_save(), Some((24_000, 75)));
        let due: Vec<i32> = (0..24_000).filter_map(|_| sp.due()).collect();
        assert_eq!(due, vec![75]);
        assert_eq!(sp.to_save(), Some((24_000, 75)), "cap, not 100");
        // Spawned resets and persists via dirty.
        sp.saved();
        assert!(sp.resolve_attempt(TraderSpawnResult::Spawned));
        assert_eq!(sp.to_save(), Some((24_000, 25)),
                   "reset is dirty, so a save is offered");
        // Out-of-range rolls clamp instead of auto pass/fail raw.
        let mut hi = TraderSpawnerState::default();
        hi.load(Some((0, 75)));
        assert!((0..1199).all(|_| hi.due().is_none()));
        assert_eq!(hi.tick_attempt(1000),
                   TraderSpawnAttempt::RollFailed { chance: 75 },
                   "clamps to 99 > 75");
        let mut lo = TraderSpawnerState::default();
        lo.load(Some((0, 25)));
        assert!((0..1199).all(|_| lo.due().is_none()));
        assert_eq!(lo.tick_attempt(-5),
                   TraderSpawnAttempt::Attempt { chance: 25 },
                   "clamps to 0 <= 25");
    }

    #[test]
    fn trader_spawner_no_players_resets_like_horizon() {
        let mut sp = TraderSpawnerState::default();
        sp.load(Some((0, 50)));
        assert!((0..1199).all(|_| sp.due().is_none()));
        assert_eq!(sp.tick_attempt(0),
                   TraderSpawnAttempt::Attempt { chance: 50 });
        assert_eq!(sp.to_save(), Some((24_000, 75)));
        // Horizon spawn() returns true with no living players.
        assert!(sp.resolve_attempt(TraderSpawnResult::NoPlayers));
        assert_eq!(sp.to_save(),
                   Some((24_000, 25)));
    }

    #[test]
    fn trader_spawner_corrupt_save_and_persistence_gate() {
        // Unloaded state never offers a save, even once dirty.
        let mut sp = TraderSpawnerState::default();
        assert!((0..1200).all(|_| sp.due().is_none()));
        assert!(!sp.is_loaded());
        assert_eq!(sp.to_save(), None);
        // Corrupt extremes sanitize, never overflow-panic:
        // (0, 75) after clamping, proven by the due roll.
        sp.load(Some((i32::MIN, i32::MAX)));
        assert_eq!(sp.to_save(), None, "load clears dirty");
        let due: Vec<i32> = (0..1200).filter_map(|_| sp.due()).collect();
        assert_eq!(due, vec![75]);
        assert_eq!(sp.to_save(), Some((24_000, 75)));
        // (24_000, 25) after clamping; reload restarts the
        // 1200-tick check, so the attempt lands at tick 24_000.
        sp.load(Some((i32::MAX, -100)));
        assert!((0..23_999).all(|_| sp.due().is_none()));
        assert_eq!(sp.tick_attempt(0),
                   TraderSpawnAttempt::Attempt { chance: 25 });
        // due() chances over two full delays, in order.
        let mut a = TraderSpawnerState::default();
        let due: Vec<i32> = (0..48_000)
            .filter_map(|_| a.due()).collect();
        assert_eq!(due, vec![25, 50]);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave2 {
    use super::*;
    const P: Uuid = [1, 2, 3, 4];
    const Q: Uuid = [5, 6, 7, 8];

    #[test]
    fn cure_discount_nearby_cap_radius() {
        // 12 neighbours inside 16, one at exactly 16, one at 17,
        // a duplicate id, and the cured villager itself.
        let mut roster: Vec<(u64, BlockPos)> = vec![(1, [0, 64, 0])];
        for i in 0..12u64 {
            roster.push((10 + i, [i as i32 + 1, 64, 0]));
        }
        roster.push((99, [17, 64, 0]));
        roster.push((10, [16, 64, 0])); // dupe id, farther
        let targets = cure_nearby_targets(1, [0, 64, 0], &roster);
        assert_eq!(targets.len(), CURE_DISCOUNT_MAX_NEARBY);
        assert_eq!(targets[0], 10, "nearest first");
        assert!(!targets.contains(&99), "17 blocks is outside");
        assert!(!targets.contains(&1), "cured excluded");
        assert_eq!(targets.iter().filter(|id| **id == 10).count(), 1);
        // Exactly 16 counts (inclusive radius).
        assert_eq!(cure_nearby_targets(1, [0, 64, 0],
            &[(2, [16, 64, 0]), (3, [0, 80, 0])]), vec![2, 3]);

        let mut world = VillagerWorld::default();
        world.villagers.push(VillagerActor::new(
            1, [0, 64, 0], Profession::Farmer));
        world.villagers.push(VillagerActor::new(
            2, [8, 64, 0], Profession::Librarian));
        world.villagers.push(VillagerActor::new(
            3, [40, 64, 0], Profession::Cleric));
        assert_eq!(apply_cure_discount(&mut world, 1, P), 2);
        assert_eq!(world.villagers[0].gossips.reputation(P), 100,
                   "cured: major-positive");
        assert_eq!(world.villagers[1].gossips.reputation(P), 25,
                   "neighbour: minor-positive");
        assert_eq!(world.villagers[2].gossips.reputation(P), 0,
                   "far villager: nothing");
        assert_eq!(apply_cure_discount(&mut world, 42, P), 0,
                   "unknown cured id grants nothing");
    }

    #[test]
    fn trade_execute_detailed_level_up() {
        let mut t = TraderState::default();
        t.offers.push(TradeOffer::new(1, "minecraft:wheat", 20,
                                      "minecraft:emerald", 1, 16, 10));
        let ex = t.execute_detailed(0, 4).unwrap();
        assert_eq!((ex.level_before, ex.level_after), (1, 2));
        assert!(ex.leveled_up());
        // Canonical player_trade_xp: roll 4 + 5 level-up
        // bonus (the deleted local formula paid 5 here).
        assert_eq!(ex.orb_xp, 9);
        let ex2 = t.execute_detailed(0, 4).unwrap();
        assert!(!ex2.leveled_up());
        assert_eq!(ex2.orb_xp, 4, "no bonus without level-up");
        assert_eq!(trader_despawn_ticks(0.0), TRADER_DESPAWN_MIN_TICKS);
        assert_eq!(trader_despawn_ticks(1.0), TRADER_DESPAWN_MAX_TICKS);
        assert_eq!(trader_despawn_ticks(f64::NAN),
                   TRADER_DESPAWN_MIN_TICKS);
        assert_eq!(trader_despawn_ticks(99.0),
                   TRADER_DESPAWN_MAX_TICKS);
    }

    #[test]
    fn trade_orb_xp_canonical_roll_bonus_and_reward_gate() {
        // reward_exp=false pays no orb at all, level-up or not.
        let mut t = TraderState::default();
        let mut offer = TradeOffer::new(1, "minecraft:wheat", 20,
                                        "minecraft:emerald", 1, 16, 10);
        offer.reward_exp = false;
        t.offers.push(offer);
        let ex = t.execute_detailed(0, 6).unwrap();
        assert!(ex.leveled_up());
        assert_eq!(ex.orb_xp, 0);
        // A corrupt roll is clamped by the owner into 3..=6,
        // with the +5 bonus on top only on a genuine level-up.
        let mut hi = TraderState::default();
        hi.offers.push(TradeOffer::new(1, "minecraft:wheat", 20,
                                       "minecraft:emerald", 1, 16, 10));
        assert_eq!(hi.execute_detailed(0, 99).unwrap().orb_xp, 11);
        let mut lo = TraderState::default();
        lo.offers.push(TradeOffer::new(1, "minecraft:wheat", 20,
                                       "minecraft:emerald", 1, 16, 2));
        assert_eq!(lo.execute(0, -5).unwrap().1, 3);
        // The re-export resolves to the same canonical owner.
        assert_eq!(player_trade_xp(4, true, true), 9);
        assert_eq!(player_trade_xp(4, false, true), 0);
    }

    #[test]
    fn trade_willing_orb_from_actor_food_pool() {
        // Actor path (`execute_trade`): the willing verdict
        // comes from the actor's food pool (digested
        // food_level + inventory food) through the canonical
        // `villager_willing_to_breed`, roll fixed at 4.
        let orb = |food_level: i32, bread: i32,
                   villager_xp: i32, reward_exp: bool| -> i32 {
            let mut world = VillagerWorld::default();
            let mut v = VillagerActor::new(
                1, [0, 64, 0], Profession::Farmer);
            let mut offer = TradeOffer::new(
                1, "minecraft:wheat", 20,
                "minecraft:emerald", 1, 16, villager_xp);
            offer.reward_exp = reward_exp;
            v.trader.offers.push(offer);
            v.food_level = food_level;
            if bread > 0 {
                assert_eq!(v.add_item("minecraft:bread", bread), 0);
            }
            world.villagers.push(v);
            let mut a = BedrockVillagerAdapter;
            a.execute_trade(&mut world, 1, 0, P,
                            HeroDiscount::default(), 4)
                .unwrap().orb_xp
        };
        // 2 bread = 8 points: not willing, plain roll.
        assert_eq!(orb(0, 2, 2, true), 4);
        // 3 bread = 12 points held: willing, 8..=11 orb.
        assert_eq!(orb(0, 3, 2, true), 9);
        // Digested pool alone: 11 not willing, 12 willing.
        assert_eq!(orb(11, 0, 2, true), 4);
        assert_eq!(orb(12, 0, 2, true), 9);
        // Pool is the sum: 4 digested + 2 bread (8) = 12.
        assert_eq!(orb(4, 2, 2, true), 9);
        // Willing + level-up: same +5, never stacked to 14.
        assert_eq!(orb(0, 3, 10, true), 9);
        // No-reward offer pays no orb, willing or not.
        assert_eq!(orb(0, 3, 2, false), 0);
        // Verdict boundary on the actor itself.
        let mut v = VillagerActor::new(
            1, [0, 64, 0], Profession::Farmer);
        assert!(!v.willing_to_breed());
        assert_eq!(v.add_item("minecraft:bread", 3), 0);
        assert_eq!(v.food_points_pool(), 12);
        assert!(v.willing_to_breed());
    }

    #[test]
    fn raid_boxes_omen_window_killers_loss() {
        let c = [0, 64, 0];
        assert!(raid_trigger_contains(c, [32, 75, -32]));
        assert!(!raid_trigger_contains(c, [33, 64, 0]));
        assert!(!raid_trigger_contains(c, [0, 76, 0]), "23 tall");
        assert!(raid_bossbar_contains(c, [64, 108, 64]));
        assert!(!raid_bossbar_contains(c, [65, 64, 0]));
        assert!(!raid_bossbar_contains(c, [0, 109, 0]), "88 tall");
        assert_eq!(RaiderType::Evoker.entity(),
                   "minecraft:evocation_illager");

        let mut w = RaidOmenWindow::new(4);
        assert_eq!(w.omen_level(), 5);
        for _ in 0..RAID_OMEN_TICKS - 1 { assert!(!w.tick()); }
        assert!(w.tick(), "expires exactly at 30 s");
        assert!(!w.tick(), "expiry reported once");
        let mut w2 = RaidOmenWindow::new(99);
        assert_eq!(w2.amplifier, 4, "amplifier clamps to omen V");
        assert!(w2.milk_cancel());
        assert!(!w2.active() && !w2.milk_cancel());

        // Hero = killers only (BH124); bystander gets nothing.
        let mut r = Raid::new(c, 1, 7);
        assert!(r.absorb_omen(1)); // omen level 2
        r.add_hero(Q);
        r.record_raider_kill(P);
        r.record_raider_kill(P); // dupe kill, one entry
        assert_eq!(r.killers(), &[P]);
        assert_eq!(r.victory_reward_killers(), None, "not won yet");
        for _ in 0..100_000 {
            r.tick(0, true);
            if r.status == RaidStatus::Victory { break; }
        }
        let (killers, amp, dur) = r.victory_reward_killers().unwrap();
        assert_eq!(killers, vec![P]);
        assert_eq!((amp, dur), (1, HERO_DURATION));
        assert_eq!(r.loss_penalty(), None, "won, no penalty");

        let mut lost = Raid::new(c, 2, 7);
        assert!(lost.absorb_omen(2)); // omen level 3
        for _ in 0..PRE_RAID_TICKS + 1 { lost.tick(0, true); }
        lost.tick(3, false);
        assert_eq!(lost.status, RaidStatus::Loss);
        assert_eq!(lost.loss_penalty(),
                   Some((2, BAD_OMEN_DURATION)));
    }

    #[cfg(bedrock_horizon_gameplay)]
    #[allow(unexpected_cfgs)]
    #[test]
    fn direct_state_survives_passes_and_persists() {
        // State carried across adapter constructions keeps the
        // spawner clock and siege flags (not fresh per pass).
        let mut state = DirectVillagerState::new();
        assert!(state.load_spawner_pair(Some((0, 50))));
        assert!(!state.load_spawner_pair(Some((24_000, 25))),
                "second load rejected, live clock untouched");
        assert!(state.spawner_is_loaded());
        assert_eq!(state.spawner_save_pair(), None, "not dirty");
        state.siege_set_tonight(true);
        let adapter = DirectVillagerGameplay::with_state((), state);
        let ((), mut state) = adapter.into_state();
        assert!(!state.siege_is_over(), "siege tonight survived");
        // 1200 ticks to the first check; inclusive roll at 50.
        let mut attempt = TraderSpawnAttempt::NotDue;
        for _ in 0..1200 { attempt = state.tick_attempt(50); }
        assert_eq!(attempt, TraderSpawnAttempt::Attempt { chance: 50 });
        assert_eq!(state.spawner_save_pair(),
                   Some((24_000, 75)),
                   "chance escalated before placement, persisted");
        assert!(!state.resolve_attempt(TraderSpawnResult::Failed));
        state.spawner_saved();
        assert_eq!(state.spawner_save_pair(), None);
        // Corrupt pair sanitizes instead of overflowing Horizon.
        let mut corrupt = DirectVillagerState::new();
        assert!(corrupt.load_spawner_pair(Some((i32::MIN, i32::MAX))));
        for _ in 0..1200 { corrupt.tick_attempt(99); }
        assert_eq!(corrupt.spawner_save_pair(),
                   Some((24_000, 75)));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_wire {
    use super::*;
    const P: Uuid = [1, 2, 3, 4];
    const Q: Uuid = [5, 6, 7, 8];

    #[test]
    fn poi_unification_eviction_iter_acquire() {
        let mut m = PoiManager::new();
        assert_eq!(m.register([0, 64, 0], PoiType::Farmer), Vec::<u64>::new());
        assert!(m.claim([0, 64, 0], 7));
        // Same kind re-register (lit/unlit, re-materialise):
        // holders kept, nobody evicted.
        assert_eq!(m.register([0, 64, 0], PoiType::Farmer), Vec::<u64>::new());
        assert_eq!(m.holders([0, 64, 0]), &[7]);
        // Kind change evicts and reports exactly the holders.
        assert_eq!(m.register([0, 64, 0], PoiType::Butcher), vec![7]);
        assert_eq!(m.holders([0, 64, 0]), &[] as &[u64]);
        assert!(m.claim([0, 64, 0], 8));
        // Block break (non-POI) evicts; absent record evicts none.
        assert_eq!(m.register_block([0, 64, 0], "minecraft:stone", false),
                   vec![8]);
        assert_eq!(m.remove([0, 64, 0]), Vec::<u64>::new());
        // Horizon-boundary registration + iter/chunk reads.
        assert_eq!(m.register_horizon([20, 64, 20],
                   PoiType::Meeting.horizon()), Vec::<u64>::new());
        let _ = m.register([1, 64, 1], PoiType::Home);
        assert_eq!(m.iter().count(), 2);
        assert_eq!(m.records_in_chunk(1, 1).len(), 1);
        assert_eq!(m.records_in_chunk(0, 0)[0].kind, PoiType::Home);
        assert!(m.records_in_chunk(9, 9).is_empty());
        // Meeting 32-ticket cap, Other 0-ticket refusal.
        for id in 0..32u64 { assert!(m.claim([20, 64, 20], 100 + id)); }
        assert!(!m.claim([20, 64, 20], 999), "33rd meeting ticket refused");
        let _ = m.register([2, 64, 2], PoiType::Beehive);
        assert!(!m.claim([2, 64, 2], 7), "0-ticket POI unclaimable");
        // Atomic acquire: nearest free claimed once, second
        // villager gets the next, holder re-acquire is itself.
        let mut a = PoiManager::new();
        for x in [3, 6] { let _ = a.register([x, 64, 0], PoiType::Home); }
        assert_eq!(a.acquire_nearest_free([0, 64, 0], PoiType::Home, 48, 1),
                   Some([3, 64, 0]));
        assert_eq!(a.acquire_nearest_free([0, 64, 0], PoiType::Home, 48, 1),
                   Some([3, 64, 0]), "already holds one");
        assert_eq!(a.acquire_nearest_free([0, 64, 0], PoiType::Home, 48, 2),
                   Some([6, 64, 0]));
        assert_eq!(a.acquire_nearest_free([0, 64, 0], PoiType::Home, 48, 3),
                   None);
        // Job acquire across types + claims_of + release_all report.
        let _ = a.register([4, 64, 0], PoiType::Librarian);
        let _ = a.register([2, 64, 0], PoiType::Farmer);
        assert_eq!(a.acquire_nearest_job([0, 64, 0], 48, 9),
                   Some(([2, 64, 0], PoiType::Farmer)));
        assert_eq!(a.acquire_nearest_job([0, 64, 0], 48, 9),
                   Some(([2, 64, 0], PoiType::Farmer)), "keeps its job");
        assert_eq!(a.claims_of(9), vec![([2, 64, 0], PoiType::Farmer)]);
        assert_eq!(a.release_all(9), vec![([2, 64, 0], PoiType::Farmer)]);
        assert_eq!(a.claims_of(9), Vec::new());
        // Checked holder-id conversion, never wraps.
        assert_eq!(poi_holder_id(42), Some(42));
        assert_eq!(poi_holder_id(0), None);
        assert_eq!(poi_holder_id(-1), None);
        assert_eq!(poi_runtime_id(42), Some(42));
        assert_eq!(poi_runtime_id(0), None);
        assert_eq!(poi_runtime_id(u64::MAX), None);
        // must_use eviction/release: holders readable, discard
        // is the explicit opt-out.
        let mut e = PoiManager::new();
        e.register([0, 64, 0], PoiType::Home).discard();
        assert!(e.claim([0, 64, 0], 5));
        let evicted = e.remove([0, 64, 0]);
        assert_eq!(evicted.holders(), &[5]);
        assert_eq!(evicted.len(), 1);
        assert_eq!(evicted.into_holders(), vec![5]);
        e.register([1, 64, 0], PoiType::Home).discard();
        assert!(e.claim([1, 64, 0], 6));
        let released = e.release_all(6);
        assert_eq!(released.released(), &[([1, 64, 0], PoiType::Home)]);
        released.discard();
    }

    #[test]
    fn bh122_124_wire_ready_plans_and_evoker_rename() {
        // BH122 plan from a plain roster; stale cured = None.
        let roster = [(1, [0, 64, 0]), (2, [8, 64, 0]), (3, [40, 64, 0])];
        let plan = cure_discount_plan(1, &roster).unwrap();
        assert_eq!(plan.nearby, vec![2]);
        assert_eq!(plan.granted(), 2);
        assert_eq!(plan.gossip_for(1),
                   Some(ReputationEvent::ZombieVillagerCured));
        assert_eq!(plan.gossip_for(2),
                   Some(ReputationEvent::ZombieVillagerCuredNearby));
        assert_eq!(plan.gossip_for(3), None);
        assert_eq!(cure_discount_plan(99, &roster), None);
        // BH123 entry gate: inside converts, outside does not.
        let c = [0, 64, 0];
        let w = raid_omen_on_village_entry(c, [32, 64, 0], 4).unwrap();
        assert_eq!(w.omen_level(), 5);
        assert!(raid_omen_on_village_entry(c, [33, 64, 0], 4).is_none());
        // Evoker rename both directions, bare + namespaced.
        assert_eq!(RaiderType::Evoker.entity(),
                   "minecraft:evocation_illager");
        assert_eq!(raider_horizon_entity(RaiderType::Evoker),
                   "minecraft:evoker");
        for id in ["evoker", "minecraft:evoker", "evocation_illager",
                   "minecraft:evocation_illager"] {
            assert_eq!(raider_from_entity_id(id),
                       Some(RaiderType::Evoker), "{id}");
        }
        assert_eq!(raider_from_entity_id("minecraft:zombie"), None);
        for kind in RaiderType::ALL {
            assert_eq!(raider_from_entity_id(kind.entity()), Some(kind));
            assert_eq!(raider_from_entity_id(
                           raider_horizon_entity(kind)),
                       Some(kind));
        }
        // BH124 plans: killers only + fireworks; loss bad omen.
        let mut r = Raid::new(c, 1, 7);
        assert!(r.absorb_omen(1));
        r.add_hero(Q);
        r.record_raider_kill(P);
        assert_eq!(r.victory_plan(), None, "not won yet");
        for _ in 0..100_000 {
            r.tick(0, true);
            if r.status == RaidStatus::Victory { break; }
        }
        let vp = r.victory_plan().unwrap();
        assert_eq!(vp.killers, vec![P]);
        assert_eq!((vp.amplifier, vp.duration_ticks, vp.fireworks),
                   (1, HERO_DURATION, true));
        assert_eq!(r.loss_plan(), None);
        let mut lost = Raid::new(c, 2, 7);
        assert!(lost.absorb_omen(2));
        for _ in 0..PRE_RAID_TICKS + 1 { lost.tick(0, true); }
        lost.tick(3, false);
        assert_eq!(lost.loss_plan(), Some(RaidLossPlan {
            amplifier: 2, duration_ticks: BAD_OMEN_DURATION,
            trigger_box_only: true }));
        // Runtime-id production boundary: invalid ids rejected,
        // grants cured-first, killers deduped/filtered.
        let roster = [(10, [0, 64, 0]), (11, [8, 64, 0]),
                      (12, [40, 64, 0]), (-3, [1, 64, 0])];
        let rp = cure_discount_plan_runtime(10, &roster).unwrap();
        assert_eq!(rp.grants, vec![
            (10, ReputationEvent::ZombieVillagerCured),
            (11, ReputationEvent::ZombieVillagerCuredNearby)]);
        assert_eq!(cure_discount_plan_runtime(-3, &roster), None);
        assert_eq!(cure_discount_plan_runtime(99, &roster), None);
        let vp = raid_victory_plan_runtime(&[7, 7, -1, 9], 3);
        assert_eq!(vp.killers, vec![7, 9]);
        assert_eq!((vp.amplifier, vp.duration_ticks, vp.fireworks),
                   (2, HERO_DURATION, true));
        assert_eq!(raid_loss_plan_runtime(1).amplifier, 0);
        assert_eq!(raid_loss_plan_runtime(99).amplifier, 4);
    }

    #[test]
    fn direct_state_single_owner_both_builds() {
        // Same API whichever clock is inside (direct Horizon /
        // opt-out fallback): load once, second load rejected,
        // attempt after the 1200-tick check, save pair dirty.
        let mut state = DirectVillagerState::new();
        assert!(!state.spawner_is_loaded());
        assert!(state.load_spawner_pair(Some((0, 50))));
        assert!(state.spawner_is_loaded());
        assert!(!state.load_spawner_pair(Some((24_000, 25))));
        assert_eq!(state.spawner_save_pair(), None, "not dirty");
        state.siege_set_tonight(true);
        assert!(!state.siege_is_over());
        let mut attempt = TraderSpawnAttempt::NotDue;
        for _ in 0..1200 { attempt = state.tick_attempt(50); }
        assert_eq!(attempt, TraderSpawnAttempt::Attempt { chance: 50 });
        assert_eq!(state.spawner_save_pair(),
                   Some((24_000, 75)));
        assert!(state.resolve_attempt(TraderSpawnResult::Spawned));
        state.siege_abandon();
        assert!(state.siege_is_over());
    }

    #[test]
    fn wave5_poi_must_use_surface_refusals_claim_nothing() {
        // PoiRecord-level claim/release (wave 5 must_use):
        // 1-ticket Home refuses the second holder, release
        // reports only a ticket actually held.
        let mut rec = PoiRecord { pos: [0, 64, 0],
            kind: PoiType::Home, holders: Vec::new() };
        assert!(rec.claim(1));
        assert!(rec.claim(1), "re-claim by holder is itself");
        assert!(!rec.claim(2), "second holder refused");
        assert_eq!(rec.holders, vec![1]);
        assert!(!rec.release(2), "never held");
        assert!(rec.release(1));
        assert!(rec.claim(2), "ticket free again");
        // Atomic acquires: None = nothing claimed, no fields
        // for the caller to set.
        let mut m = PoiManager::new();
        assert_eq!(m.acquire_nearest_free([0, 64, 0],
                   PoiType::Home, 48, 7), None);
        assert_eq!(m.acquire_nearest_job([0, 64, 0], 48, 7), None);
        assert_eq!(m.claim_free_birth_bed([0, 64, 0], 7), None);
        assert!(m.claims_of(7).is_empty(), "None claimed nothing");
        assert_eq!(m.acquire_nearest_free([0, 64, 0],
                   PoiType::Home, -1, 7), None,
                   "negative radius finds nothing");
    }

    #[test]
    fn wave5_bh122_124_extreme_omen_and_cure_cap() {
        // BH123/124: corrupt/huge amplifiers clamp, never
        // overflow (debug panic / release wrap) — plain and
        // runtime plans agree through omen_amplifier.
        assert_eq!(raid_omen_level(i32::MAX), MAX_OMEN_LEVEL);
        assert_eq!(raid_omen_level(i32::MIN), 1);
        assert_eq!(omen_amplifier(i32::MAX), 4);
        assert_eq!(omen_amplifier(i32::MIN), 0);
        assert_eq!(omen_amplifier(0), 0);
        assert_eq!(omen_amplifier(5), 4);
        let mut r = Raid::new([0, 64, 0], 2, 7);
        assert!(r.absorb_omen(i32::MAX));
        assert_eq!(r.omen_level, MAX_OMEN_LEVEL);
        r.omen_level = i32::MAX; // hand-set pub field
        r.status = RaidStatus::Victory;
        assert_eq!(r.victory_plan().unwrap().amplifier, 4);
        r.omen_level = i32::MIN;
        r.status = RaidStatus::Loss;
        assert_eq!(r.loss_plan().unwrap().amplifier, 0);
        assert_eq!(raid_victory_plan_runtime(&[7], i32::MAX)
                   .amplifier, 4);
        assert_eq!(raid_victory_plan_runtime(&[7], i32::MIN)
                   .amplifier, 0);
        assert_eq!(raid_loss_plan_runtime(i32::MIN).amplifier, 0);
        assert_eq!(raid_loss_plan_runtime(i32::MAX).amplifier, 4);
        // BH122: radius 16 inclusive, 17 out; cap 10 nearest;
        // duplicate roster ids grant once.
        let mut roster: Vec<(u64, BlockPos)> =
            vec![(1, [0, 64, 0]), (2, [16, 64, 0]),
                 (3, [17, 64, 0]), (2, [1, 64, 0])];
        for id in 10..25u64 {
            roster.push((id, [2, 64, 0]));
        }
        let plan = cure_discount_plan(1, &roster).unwrap();
        assert_eq!(plan.nearby.len(), CURE_DISCOUNT_MAX_NEARBY);
        assert!(!plan.nearby.contains(&3), "17 blocks: outside");
        assert_eq!(plan.nearby.iter().filter(|id| **id == 2).count(),
                   1, "duplicate id granted once");
        let rp = cure_discount_plan_runtime(
            1, &[(1, [0, 64, 0]), (2, [16, 64, 0]),
                 (0, [1, 64, 0])]).unwrap();
        assert_eq!(rp.grants.len(), 2, "runtime id 0 rejected");
    }

    #[test]
    fn wave5_siege_flags_contract() {
        // Fallback flags mirror Horizon accessors: clearing
        // tonight (day / spawning off) or abandoning also
        // clears set_up; no state has set_up without tonight
        // when written through the methods.
        let mut s = VillageSiegeState::default();
        assert!(s.is_over() && !s.is_set_up());
        s.set_tonight(true);
        s.set_up = true; // setup claimed the night
        assert!(!s.is_over() && s.is_set_up());
        s.set_tonight(false);
        assert!(s.is_over() && !s.is_set_up() && !s.tonight);
        s.set_tonight(true);
        s.set_up = true;
        s.abandon();
        assert!(s.is_over() && !s.is_set_up() && !s.tonight);
        // Same contract on the server-held state, both builds
        // (direct Horizon flags / opt-out fallback).
        let mut state = DirectVillagerState::new();
        assert!(state.siege_is_over());
        state.siege_set_tonight(true);
        assert!(!state.siege_is_over());
        state.siege_set_tonight(false);
        assert!(state.siege_is_over() && !state.siege_is_set_up());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_audit {
    use super::*;
    const P: Uuid = [1, 2, 3, 4];

    #[test]
    fn poi_holder_zero_and_negative_radius_claim_nothing() {
        // Holder 0 is the spawn-failure id, never a mob: it
        // must not take (and leak) a bed/job ticket through
        // any entry point, record-level or atomic acquire.
        let mut m = PoiManager::new();
        let _ = m.register([0, 64, 0], PoiType::Home);
        let _ = m.register([1, 64, 0], PoiType::Farmer);
        assert!(!m.claim([0, 64, 0], 0));
        assert_eq!(m.acquire_nearest_free(
            [0, 64, 0], PoiType::Home, 48, 0), None);
        assert_eq!(m.acquire_nearest_job([0, 64, 0], 48, 0), None);
        assert_eq!(m.claim_free_birth_bed([0, 64, 0], 0), None);
        assert!(m.claims_of(0).is_empty(), "holder 0 claimed nothing");
        // Negative radius refuses even a villager who already
        // holds the kind (acquire_nearest_job already did;
        // acquire_nearest_free returned the held POI).
        assert!(m.claim([0, 64, 0], 7));
        assert_eq!(m.acquire_nearest_free(
            [0, 64, 0], PoiType::Home, -1, 7), None);
        assert_eq!(m.acquire_nearest_free(
            [0, 64, 0], PoiType::Home, 48, 7), Some([0, 64, 0]),
            "held POI still returned at a real radius");
    }

    #[test]
    fn profession_skin_variant_table_and_id_namespace() {
        // Skin surface in this file: bedrock_variant is the
        // VARIANT metadata value (packets/entities tables carry
        // the same 15 values). It must be a permutation of
        // 0..=14, and every trading profession's workstation
        // must classify back to its own POI/profession.
        let mut variants: Vec<i32> = Profession::ALL.iter()
            .map(|p| p.bedrock_variant()).collect();
        variants.sort_unstable();
        assert_eq!(variants, (0..=14).collect::<Vec<_>>());
        for prof in Profession::ALL {
            if prof.can_trade() {
                let poi = prof.poi().expect("workstation POI");
                assert_eq!(poi.profession(), Some(prof),
                           "{prof:?} workstation round-trips");
                assert!(poi.is_job());
            } else {
                assert_eq!(prof.workstation(), None);
                assert_eq!(prof.poi(), None);
            }
        }
        // Id parsing: bare + minecraft: only. A foreign
        // namespace is not the vanilla profession (skin/trade
        // included); Bedrock `unemployed` is `none`, variant 0.
        assert_eq!(Profession::from_id("farmer"),
                   Some(Profession::Farmer));
        assert_eq!(Profession::from_id("minecraft:farmer"),
                   Some(Profession::Farmer));
        assert_eq!(Profession::from_id("other:farmer"), None);
        assert_eq!(Profession::from_id("a:b:farmer"), None);
        assert_eq!(Profession::from_id("unemployed"),
                   Some(Profession::None));
        assert_eq!(Profession::from_id("minecraft:unemployed"),
                   Some(Profession::None));
        assert_eq!(Profession::None.bedrock_variant(), 0);
    }

    #[test]
    fn poi_profession_direct_match_matches_classification() {
        // Regression for the direct-match `profession()`:
        // it must agree with the classification path it
        // replaced for EVERY POI type — a job POI grants
        // exactly the profession whose workstation
        // classifies (`Profession::poi`, Horizon
        // `poi_for_block`) back to that POI, and a
        // non-job POI grants none. (The old scan also
        // returned `None` for non-jobs only after paying
        // all 13 workstation classifications.)
        for kind in PoiType::ALL {
            assert_eq!(kind.profession().is_some(), kind.is_job(),
                       "{kind:?} grants a profession iff job POI");
            match kind.profession() {
                Some(prof) => assert_eq!(prof.poi(), Some(kind),
                    "{kind:?} -> {prof:?} workstation round-trips"),
                None => assert!(!Profession::ALL.iter()
                    .any(|p| p.poi() == Some(kind)),
                    "{kind:?} is no profession's workstation"),
            }
        }
    }

    #[test]
    fn trade_corrupt_fields_never_wrap_or_overgrant() {
        // Corrupt multiplier: no surcharge, no overflow, the
        // reputation discount simply does not apply.
        for mult in [f32::INFINITY, f32::NAN, -1.0] {
            let mut o = TradeOffer::new(
                1, "minecraft:wheat", 20, "minecraft:emerald", 1, 16, 2);
            o.price_multiplier = mult;
            assert_eq!(o.price_for(100, 0), 20, "mult {mult}");
            assert_eq!(o.modified_cost(), 20, "mult {mult}");
        }
        // Corrupt demand/base saturate at the 64 cap instead
        // of wrapping Horizon's i32 product to a cheap price.
        let mut o = TradeOffer::new(
            1, "minecraft:wheat", 20, "minecraft:emerald", 1, 16, 2);
        o.demand = i32::MAX;
        assert_eq!(o.price_for(0, 0), 64);
        o.demand = 0;
        o.buy_count = i32::MAX;
        assert_eq!(o.modified_cost(), 64);
        // Corrupt offer level / uses: level <= 0 is neither
        // visible nor executable; negative uses grant no
        // trades past max_uses.
        let mut t = TraderState::default();
        t.offers.push(TradeOffer::new(
            0, "minecraft:wheat", 20, "minecraft:emerald", 1, 2, 2));
        assert!(t.visible_offers().is_empty());
        assert!(t.execute(0, 4).is_none());
        t.offers[0].level = 1;
        t.offers[0].uses = -5;
        assert!(t.execute(0, 4).is_some());
        assert!(t.execute(0, 4).is_some());
        assert!(t.execute(0, 4).is_none(), "max_uses still caps");
        // Corrupt restock clock/counter: no overflow, and a
        // negative counter is not a permanent first restock.
        t.restocks_today = -3;
        assert!(!t.allowed_to_restock(1_000_000));
        t.restocks_today = 1;
        t.last_restock = i64::MAX;
        assert!(!t.restock_is_new_day(0, 0));
        assert!(!t.allowed_to_restock(i64::MAX));
        t.restocks_today = i32::MAX;
        t.restock(0);
        assert_eq!(t.restocks_today, i32::MAX, "saturating, no wrap");
        // XP saturates at the cap instead of wrapping negative
        // (which would drop the villager back to novice).
        let mut rich = TraderState { xp: i32::MAX,
                                     ..Default::default() };
        rich.offers.push(TradeOffer::new(
            1, "minecraft:wheat", 20, "minecraft:emerald", 1, 16, 10));
        assert!(rich.execute(0, 4).is_some());
        assert_eq!(rich.xp, i32::MAX);
        assert_eq!(rich.level(), 5);
    }

    #[test]
    fn adapter_trade_restock_work_require_real_links() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        let _ = world.poi.register([0, 64, 5], PoiType::Home);
        let _ = world.poi.register([1, 64, 0], PoiType::Farmer);
        // Bed ticket held by somebody else; the farmer's
        // cached bed field alone must not enable restock.
        assert!(world.poi.claim([0, 64, 5], 99));
        let mut farmer = VillagerActor::new(
            1, [1, 64, 1], Profession::Farmer);
        farmer.bed = Some([0, 64, 5]);
        farmer.add_item("minecraft:wheat", 9);
        farmer.trader.offers.push(TradeOffer::new(
            1, "minecraft:wheat", 20, "minecraft:emerald", 1, 16, 2));
        farmer.trader.offers[0].uses = 1;
        world.villagers.push(farmer);
        world.game_time = 1000;
        world.day = 1;
        assert!(!a.restock(&mut world, 1),
                "stale/unheld bed does not restock");
        assert_eq!(world.villagers[0].trader.offers[0].uses, 1);
        // Work at an unclaimed composter is not success; once
        // the ticket is his, it is.
        assert!(!a.work_at_composter(&mut world, 1, [1, 64, 0]));
        assert!(world.poi.claim([1, 64, 0], 1));
        assert!(a.work_at_composter(&mut world, 1, [1, 64, 0]));
        // Transfer the bed ticket: restock now linked.
        assert!(world.poi.release([0, 64, 5], 99));
        assert!(world.poi.claim([0, 64, 5], 1));
        assert!(a.restock(&mut world, 1));
        assert_eq!(world.villagers[0].trader.offers[0].uses, 0);
        // Nitwit with a restored offer list still never trades
        // or restocks through the villager adapter.
        let mut nitwit = VillagerActor::new(
            2, [2, 64, 1], Profession::Nitwit);
        nitwit.trader.offers.push(TradeOffer::new(
            1, "minecraft:wheat", 20, "minecraft:emerald", 1, 16, 2));
        nitwit.trader.offers[0].uses = 1;
        world.villagers.push(nitwit);
        assert!(a.execute_trade(&mut world, 2, 0, P,
                                HeroDiscount::default(), 4).is_none());
        assert!(!a.restock(&mut world, 2));
        // Birth with a corrupt max id refuses instead of
        // overflowing into holder 0.
        world.villagers.push(VillagerActor::new(
            u64::MAX, [0, 64, 0], Profession::None));
        assert_eq!(a.birth(&mut world, 1, 2, None), None);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_caller_audit {
    use super::*;

    #[test]
    fn trade_price_bridge_matches_offer_and_fixes_hero() {
        // Parity with TradeOffer::price_with on the live
        // entities shape, incl. its pinned values (24 paper,
        // mult 0.2: hero I -> 17, hero V -> 11).
        assert_eq!(bedrock_trade_price(
            24, 0, 0.2, 0, HeroDiscount::new(1)), 17);
        assert_eq!(bedrock_trade_price(
            24, 0, 0.2, 0, HeroDiscount::new(5)), 11);
        assert_eq!(bedrock_trade_price(
            24, 0, 0.2, 0, HeroDiscount::default()), 24);
        assert_eq!(bedrock_trade_price(
            24, 0, 0.2, -100, HeroDiscount::default()), 24,
            "Bedrock: negative reputation never surcharges");
        // Divergences fixed vs entities' inline formula:
        // hero reduction is at least 1 even on a 3-emerald
        // offer (floor(0.3*3)=0 there), and hero past V
        // clamps instead of over-discounting.
        assert_eq!(bedrock_trade_price(
            3, 0, 0.05, 0, HeroDiscount::new(1)), 2);
        assert_eq!(bedrock_trade_price(
            24, 0, 0.2, 0, HeroDiscount::new(99)),
                   bedrock_trade_price(
            24, 0, 0.2, 0, HeroDiscount::new(5)));
        // Corrupt inputs saturate/sanitise, never wrap cheap.
        assert_eq!(bedrock_trade_price(
            20, i32::MAX, 0.2, 0, HeroDiscount::default()), 64);
        for mult in [f64::INFINITY, f64::NAN, -1.0] {
            assert_eq!(bedrock_trade_price(
                20, 5, mult, 100, HeroDiscount::default()), 20,
                "mult {mult}");
        }
        // Huge finite multiplier caps at 1.0 (sane_multiplier)
        // instead of overflowing Horizon's i32 demand term:
        // 20 + floor(20*1*1.0) = 40, never a wrapped price.
        assert_eq!(bedrock_trade_price(
            20, 1, 1e30, 0, HeroDiscount::default()), 40);
        let mut huge = TradeOffer::new(
            1, "minecraft:wheat", 20, "minecraft:emerald", 1, 16, 2);
        huge.price_multiplier = 1e30;
        huge.demand = 1;
        assert_eq!(huge.modified_cost(), 40);
    }

    #[test]
    fn trade_price_extreme_special_diff_never_wraps() {
        // `special_price_diff` is a pub/persisted field: an
        // extreme value must saturate at the 1..=64 price
        // clamp, not overflow Horizon's i32
        // `base + demand_term + special` (debug panic /
        // release wrap). Demand at its own clamp too, so
        // the demand term is maximal in both directions.
        let mut offer = TradeOffer::new(
            1, "minecraft:wheat", 64, "minecraft:emerald",
            1, 16, 2);
        offer.price_multiplier = 1.0;
        offer.demand = i32::MAX;
        offer.special_price_diff = i32::MIN;
        assert_eq!(offer.modified_cost(), 1,
                   "64 + 64M demand - 1B clamped special < 1");
        offer.special_price_diff = i32::MAX;
        assert_eq!(offer.modified_cost(), 64);
        // The live bridge reaches the same state without a
        // hand-set field: corrupt reputation at multiplier
        // 1.0 saturates the f32 discount to i32::MAX and
        // the hero reduction then saturates the diff to
        // i32::MIN; the price is the 1 floor, never a wrap.
        assert_eq!(bedrock_trade_price(
            20, 0, 1.0, i32::MAX, HeroDiscount::new(5)), 1);
        assert_eq!(bedrock_trade_price(
            20, 0, 1.0, i32::MAX, HeroDiscount::default()), 1);
        // A vanilla-magnitude diff is untouched by the
        // clamp: 20 - 5 reputation (25 * 0.2) - 6 hero I
        // (floor(0.3 * 20)) = 9.
        assert_eq!(bedrock_trade_price(
            20, 0, 0.2, 25, HeroDiscount::new(1)), 9);
    }

    #[test]
    fn skin_variant_for_id_is_namespace_strict() {
        assert_eq!(Profession::skin_variant_for_id("farmer"),
                   Some(1));
        assert_eq!(Profession::skin_variant_for_id(
            "minecraft:farmer"), Some(1));
        assert_eq!(Profession::skin_variant_for_id(
            "unemployed"), Some(0));
        assert_eq!(Profession::skin_variant_for_id("nitwit"),
                   Some(14));
        // No villager clothing overlay for these — the
        // entities/packets rsplit(':') parses wrongly skin
        // the foreign-namespace one as a farmer today.
        assert_eq!(Profession::skin_variant_for_id(
            "other:farmer"), None);
        assert_eq!(Profession::skin_variant_for_id(
            "wandering_trader"), None);
        assert_eq!(Profession::skin_variant_for_id(""), None);
        for prof in Profession::ALL {
            assert_eq!(
                Profession::skin_variant_for_id(prof.id()),
                Some(prof.bedrock_variant()), "{prof:?}");
        }
    }

    #[test]
    fn job_claim_assignment_rule() {
        use Profession as P;
        // Unemployed + unlocked takes any job site.
        assert_eq!(P::job_claim(P::None, false, false,
                                PoiType::Farmer),
                   Some(P::Farmer));
        // Locked unemployed / baby / nitwit never.
        assert_eq!(P::job_claim(P::None, true, false,
                                PoiType::Farmer), None);
        assert_eq!(P::job_claim(P::None, false, true,
                                PoiType::Farmer), None);
        assert_eq!(P::job_claim(P::Nitwit, false, false,
                                PoiType::Farmer), None);
        // Employed (locked or not) re-claims only its own
        // kind — the locked-replacement case the live
        // block scan cannot do — and never switches.
        assert_eq!(P::job_claim(P::Farmer, true, false,
                                PoiType::Farmer),
                   Some(P::Farmer));
        assert_eq!(P::job_claim(P::Farmer, false, false,
                                PoiType::Farmer),
                   Some(P::Farmer));
        assert_eq!(P::job_claim(P::Farmer, true, false,
                                PoiType::Librarian), None);
        assert_eq!(P::job_claim(P::Farmer, false, false,
                                PoiType::Librarian), None);
        // Non-job POIs grant no profession.
        for site in [PoiType::Home, PoiType::Meeting,
                     PoiType::Beehive] {
            assert_eq!(P::job_claim(P::None, false, false, site),
                       None, "{site:?}");
        }
        // Every job site grants exactly its profession, and
        // the skin variant follows that profession.
        for site in PoiType::ALL.into_iter()
            .filter(|s| s.is_job())
        {
            let granted = P::job_claim(
                P::None, false, false, site).unwrap();
            assert_eq!(Some(granted), site.profession());
            assert_eq!(Profession::skin_variant_for_id(
                granted.id()), Some(granted.bedrock_variant()));
        }
    }

    #[test]
    fn golem_gate_requires_meeting_point() {
        let mut m = PoiManager::new();
        for x in [0, 2, 4] {
            m.register([x, 64, 0], PoiType::Home).discard();
            assert!(m.claim([x, 64, 0], (x + 1) as u64));
        }
        // 3 claimed beds, village by section rule, but no
        // bell: not ready (the old gate passed here).
        assert!(m.is_village([0, 64, 0]));
        assert!(!m.golem_summon_ready([0, 64, 0]));
        m.register([1, 64, 0], PoiType::Meeting).discard();
        assert!(m.golem_summon_ready([0, 64, 0]));
        assert_eq!(m.count_near(PoiType::Meeting,
                                [0, 64, 0], 64), 1);
        assert_eq!(m.count_near(PoiType::Meeting,
                                [0, 64, 0], -1), 0);
        // A far-away bell does not count for this village.
        let mut far = PoiManager::new();
        for x in [0, 2, 4] {
            far.register([x, 64, 0], PoiType::Home).discard();
            assert!(far.claim([x, 64, 0], (x + 1) as u64));
        }
        far.register([200, 64, 0], PoiType::Meeting).discard();
        assert!(!far.golem_summon_ready([0, 64, 0]));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_poi_scan {
    use super::*;

    fn needs(profession: Profession, locked: bool)
        -> PoiScanNeeds
    {
        PoiScanNeeds { profession, locked, baby: false,
                       has_workstation: false, has_bed: false,
                       has_bell: false }
    }

    #[test]
    fn poi_scan_radius_is_48_and_scored_in_3d() {
        let from = [0, 64, 0];
        // Exactly 48 counts (the old 16-ring never saw it);
        // 49 and the 30/30/30 diagonal (dx/dz score 1800
        // would have passed a 48 check) do not.
        let cands = [
            ([49, 64, 0], "minecraft:composter"),
            ([30, 94, 30], "minecraft:composter"),
            ([48, 64, 0], "minecraft:composter"),
            ([0, 64, 49], "minecraft:bed"),
            ([0, 112, 0], "minecraft:bed"),
        ];
        let plan = plan_poi_scan(from, needs(Profession::None, false),
                                 &cands, &[], &[], &[]);
        assert_eq!(plan.workstation,
                   Some(([48, 64, 0], Profession::Farmer)));
        assert_eq!(plan.bed, Some([0, 112, 0]));
        // dy counts: dx=9,dy=9 (old dx/dz score 81) loses to
        // dx=10,dy=0 (100) in true 3D (162 vs 100).
        let cands = [
            ([9, 73, 0], "minecraft:bed"),
            ([10, 64, 0], "minecraft:bed"),
        ];
        let plan = plan_poi_scan(from, needs(Profession::None, false),
                                 &cands, &[], &[], &[]);
        assert_eq!(plan.bed, Some([10, 64, 0]));
        // Deterministic tie-break regardless of scan order.
        let cands = [
            ([5, 64, 0], "minecraft:bed"),
            ([-5, 64, 0], "minecraft:bed"),
        ];
        let plan = plan_poi_scan(from, needs(Profession::None, false),
                                 &cands, &[], &[], &[]);
        assert_eq!(plan.bed, Some([-5, 64, 0]));
    }

    #[test]
    fn poi_scan_bed_head_foot_never_double_claimed() {
        let from = [0, 64, 0];
        // Claimed bed at x=5: its other half x=6 is nearer
        // than the free bed x=10 but is the same bed.
        let cands = [
            ([6, 64, 0], "minecraft:bed"),
            ([10, 64, 0], "minecraft:bed"),
            ([11, 64, 0], "minecraft:bed"),
        ];
        let plan = plan_poi_scan(from, needs(Profession::None, false),
                                 &cands, &[], &[[5, 64, 0]], &[]);
        assert_eq!(plan.bed, Some([10, 64, 0]));
        // Only the foot half on offer: no bed, never stolen.
        let plan = plan_poi_scan(from, needs(Profession::None, false),
                                 &cands[..1], &[], &[[5, 64, 0]], &[]);
        assert_eq!(plan.bed, None);
        // Java *_bed ids are not Bedrock beds.
        let cands = [([3, 64, 0], "minecraft:red_bed")];
        let plan = plan_poi_scan(from, needs(Profession::None, false),
                                 &cands, &[], &[], &[]);
        assert_eq!(plan.bed, None);
        // record_claims: the next villager in the same pass
        // gets neither the same bed nor its other half.
        let cands = [
            ([4, 64, 0], "minecraft:bed"),
            ([5, 64, 0], "minecraft:bed"),
            ([9, 64, 0], "minecraft:bed"),
        ];
        let (mut ws, mut beds, mut bells) =
            (Vec::new(), Vec::new(), Vec::new());
        let first = plan_poi_scan(from, needs(Profession::None, false),
                                  &cands, &ws, &beds, &bells);
        assert_eq!(first.bed, Some([4, 64, 0]));
        first.record_claims(&mut ws, &mut beds, &mut bells);
        let second = plan_poi_scan(from, needs(Profession::None, false),
                                   &cands, &ws, &beds, &bells);
        assert_eq!(second.bed, Some([9, 64, 0]));
    }

    #[test]
    fn poi_scan_bell_ticket_cap_32() {
        let from = [0, 64, 0];
        let cands = [
            ([3, 64, 0], "minecraft:bell"),
            ([8, 64, 0], "minecraft:bell"),
        ];
        // Near bell full at 32: take the farther one.
        let plan = plan_poi_scan(
            from, needs(Profession::None, false), &cands,
            &[], &[], &[([3, 64, 0], 32), ([8, 64, 0], 31)]);
        assert_eq!(plan.bell, Some([8, 64, 0]));
        // Both full: no bell (old scan claimed regardless).
        let plan = plan_poi_scan(
            from, needs(Profession::None, false), &cands,
            &[], &[], &[([3, 64, 0], 32), ([8, 64, 0], 99)]);
        assert_eq!(plan.bell, None);
        // Duplicate count entries sum toward the cap.
        let plan = plan_poi_scan(
            from, needs(Profession::None, false), &cands[..1],
            &[], &[], &[([3, 64, 0], 20), ([3, 64, 0], 12)]);
        assert_eq!(plan.bell, None);
        // record_claims increments: 31 + this villager = cap,
        // so the next villager in the pass gets no bell.
        let (mut ws, mut beds) = (Vec::new(), Vec::new());
        let mut bells = vec![([3, 64, 0], 31usize)];
        let first = plan_poi_scan(
            from, needs(Profession::None, false), &cands[..1],
            &ws, &beds, &bells);
        assert_eq!(first.bell, Some([3, 64, 0]));
        first.record_claims(&mut ws, &mut beds, &mut bells);
        assert_eq!(bells, vec![([3, 64, 0], 32)]);
        let second = plan_poi_scan(
            from, needs(Profession::None, false), &cands[..1],
            &ws, &beds, &bells);
        assert_eq!(second.bell, None);
    }

    #[test]
    fn poi_scan_locked_villager_reclaims_own_profession() {
        let from = [0, 64, 0];
        // Lectern nearer, composter farther: a locked (or
        // merely employed) farmer re-claims the composter
        // and never switches to librarian.
        let cands = [
            ([2, 64, 0], "minecraft:lectern"),
            ([6, 64, 0], "minecraft:composter"),
        ];
        for locked in [true, false] {
            let plan = plan_poi_scan(
                from, needs(Profession::Farmer, locked),
                &cands, &[], &[], &[]);
            assert_eq!(plan.workstation,
                       Some(([6, 64, 0], Profession::Farmer)),
                       "locked={locked}");
        }
        // No same-profession site: no workstation at all.
        let plan = plan_poi_scan(
            from, needs(Profession::Farmer, true),
            &cands[..1], &[], &[], &[]);
        assert_eq!(plan.workstation, None);
        // Unemployed-unlocked takes the nearest of any kind;
        // claimed workstations are excluded.
        let plan = plan_poi_scan(
            from, needs(Profession::None, false),
            &cands, &[[2, 64, 0]], &[], &[]);
        assert_eq!(plan.workstation,
                   Some(([6, 64, 0], Profession::Farmer)));
        // Locked-unemployed, nitwit and baby seek nothing;
        // a villager already holding a workstation neither.
        for n in [needs(Profession::None, true),
                  needs(Profession::Nitwit, false),
                  PoiScanNeeds { baby: true,
                                 ..needs(Profession::None, false) },
                  PoiScanNeeds { has_workstation: true,
                                 ..needs(Profession::Farmer, true) }]
        {
            assert!(!n.seeking_job(), "{n:?}");
            let plan = plan_poi_scan(from, n, &cands, &[], &[], &[]);
            assert_eq!(plan.workstation, None, "{n:?}");
        }
        // Filled bed/bell slots claim nothing new.
        let n = PoiScanNeeds { has_bed: true, has_bell: true,
                               ..needs(Profession::None, false) };
        let cands = [
            ([3, 64, 0], "minecraft:bed"),
            ([4, 64, 0], "minecraft:bell"),
        ];
        let plan = plan_poi_scan(from, n, &cands, &[], &[], &[]);
        assert!(plan.is_empty());
    }

    #[test]
    fn poi_registry_acquire_set_enforces_same_rules() {
        let from = [0, 64, 0];
        let mut m = PoiManager::new();
        m.register([2, 64, 0], PoiType::Librarian).discard();
        m.register([6, 64, 0], PoiType::Farmer).discard();
        m.register([4, 64, 0], PoiType::Home).discard();
        m.register([3, 64, 0], PoiType::Meeting).discard();
        m.register([9, 64, 0], PoiType::Meeting).discard();
        // Locked farmer: composter, not the nearer lectern.
        let plan = m.acquire_poi_set(
            from, 7, needs(Profession::Farmer, true));
        assert_eq!(plan.workstation,
                   Some(([6, 64, 0], Profession::Farmer)));
        assert_eq!(plan.bed, Some([4, 64, 0]));
        assert_eq!(plan.bell, Some([3, 64, 0]));
        // Same villager again: held tickets returned, no
        // second bed/job site (has_* still false in needs).
        let again = m.acquire_poi_set(
            from, 7, needs(Profession::Farmer, true));
        assert_eq!(again, plan);
        // Another villager: bed and composter are single-
        // ticket, so only the bell (shared) is claimable;
        // unemployed takes the free lectern.
        let other = m.acquire_poi_set(
            from, 8, needs(Profession::None, false));
        assert_eq!(other.workstation,
                   Some(([2, 64, 0], Profession::Librarian)));
        assert_eq!(other.bed, None);
        assert_eq!(other.bell, Some([3, 64, 0]));
        // Bell cap: fill the near bell to 32 holders, the
        // next villager is routed to the farther bell.
        for id in 100..130u64 {
            assert!(m.claim([3, 64, 0], id));
        }
        assert_eq!(m.holders([3, 64, 0]).len(), 32);
        let routed = m.acquire_poi_set(
            from, 9, PoiScanNeeds { has_workstation: true,
                                    has_bed: true,
                                    ..needs(Profession::None, false) });
        assert_eq!(routed.bell, Some([9, 64, 0]));
        // Holder 0 claims nothing; out-of-radius job site
        // is not claimed by the filtered acquire either.
        assert!(m.acquire_poi_set(
            from, 0, needs(Profession::None, false)).is_empty());
        let mut far = PoiManager::new();
        far.register([49, 64, 0], PoiType::Farmer).discard();
        assert_eq!(far.acquire_job_for(
            from, POI_SEARCH_RADIUS, 7,
            Profession::None, false, false), None);
        assert!(far.holders([49, 64, 0]).is_empty());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_inventory {
    use super::*;

    #[test]
    fn inventory_is_eight_slots_like_horizon() {
        let mut v = VillagerActor::new(1, [0, 64, 0],
                                       Profession::Farmer);
        // Eight distinct full stacks fill the inventory.
        for item in ["minecraft:stone", "minecraft:dirt",
                     "minecraft:sand", "minecraft:gravel",
                     "minecraft:oak_log", "minecraft:iron_ingot",
                     "minecraft:gold_ingot", "minecraft:diamond"]
        {
            assert_eq!(v.add_item(item, 64), 0);
        }
        assert_eq!(v.inventory.len(), VILLAGER_INVENTORY_SLOTS);
        // A ninth item fits nowhere: all of it is leftover,
        // and the villager no longer wants it off the ground.
        assert!(!v.can_add("minecraft:wheat"));
        assert!(!v.wants_to_pick_up("minecraft:wheat"));
        assert_eq!(v.add_item("minecraft:wheat", 10), 10);
        assert_eq!(v.count_item("minecraft:wheat"), 0);
        assert_eq!(v.inventory.len(), VILLAGER_INVENTORY_SLOTS);
        // A same-item stack with room still fills at 8 slots.
        assert_eq!(v.remove_item("minecraft:stone", 4), 4);
        assert!(v.can_add("minecraft:stone"));
        assert_eq!(v.add_item("minecraft:stone", 10), 6);
        assert_eq!(v.count_item("minecraft:stone"), 64);
        // Bulk add stops at 8 stacks and reports the rest.
        let mut fresh = VillagerActor::new(2, [0, 64, 0],
                                           Profession::Farmer);
        assert_eq!(fresh.add_item("minecraft:wheat", 64 * 9), 64);
        assert_eq!(fresh.inventory.len(), VILLAGER_INVENTORY_SLOTS);
        assert_eq!(fresh.count_item("minecraft:wheat"), 64 * 8);
    }

    #[test]
    fn empty_restored_slot_does_not_block_other_items() {
        // Seven full stacks plus a corrupt non-positive
        // slot of another item: that slot is empty (as
        // count/food/eat already treat it), so a wanted
        // item is sensed and fits by reusing it in place.
        let mut v = VillagerActor::new(1, [0, 64, 0],
                                       Profession::Farmer);
        for item in ["minecraft:stone", "minecraft:dirt",
                     "minecraft:sand", "minecraft:gravel",
                     "minecraft:oak_log", "minecraft:iron_ingot",
                     "minecraft:gold_ingot"]
        {
            assert_eq!(v.add_item(item, 64), 0);
        }
        v.inventory.push(("minecraft:obsidian", -3));
        assert_eq!(v.inventory.len(), VILLAGER_INVENTORY_SLOTS);
        assert!(v.can_add("minecraft:wheat"));
        assert!(v.wants_to_pick_up("minecraft:wheat"));
        assert_eq!(v.add_item("minecraft:wheat", 10), 0);
        assert_eq!(v.count_item("minecraft:wheat"), 10);
        assert_eq!(v.inventory.len(), VILLAGER_INVENTORY_SLOTS);
        assert_eq!(v.inventory[VILLAGER_INVENTORY_SLOTS - 1],
                   ("minecraft:wheat", 10),
                   "empty slot reused in place, order kept");
        // Cap still binds on occupied slots: eight full
        // stacks plus an extra empty slot take nothing new.
        let mut over = VillagerActor::new(2, [0, 64, 0],
                                          Profession::Farmer);
        for item in ["minecraft:stone", "minecraft:dirt",
                     "minecraft:sand", "minecraft:gravel",
                     "minecraft:oak_log", "minecraft:iron_ingot",
                     "minecraft:gold_ingot", "minecraft:diamond"]
        {
            assert_eq!(over.add_item(item, 64), 0);
        }
        over.inventory.push(("minecraft:obsidian", 0));
        assert!(!over.can_add("minecraft:wheat"));
        assert_eq!(over.add_item("minecraft:wheat", 10), 10);
        assert_eq!(over.count_item("minecraft:wheat"), 0);
    }

    #[test]
    fn pickup_keeps_unfitted_remainder_on_ground() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        let mut full = VillagerActor::new(1, [0, 64, 0],
                                          Profession::Farmer);
        for item in ["minecraft:stone", "minecraft:dirt",
                     "minecraft:sand", "minecraft:gravel",
                     "minecraft:oak_log", "minecraft:iron_ingot",
                     "minecraft:gold_ingot"]
        {
            assert_eq!(full.add_item(item, 64), 0);
        }
        assert_eq!(full.add_item("minecraft:wheat", 60), 0);
        world.villagers.push(full);
        world.dropped.push(DroppedItem {
            item: "minecraft:wheat", count: 10,
            pos: [0.5, 64.5, 0.5] });
        // Sensed while 4 wheat still fit; pickup takes only
        // those 4 and leaves 6 on the ground.
        assert_eq!(a.item_sense(&world, 1), Some([0.5, 64.5, 0.5]));
        assert_eq!(a.pickups(&mut world), 1);
        assert_eq!(world.villagers[0].count_item("minecraft:wheat"),
                   64);
        assert_eq!(world.dropped.len(), 1);
        assert_eq!(world.dropped[0].count, 6);
        // Now full: neither sensed nor picked up again, and a
        // zero-count drop is never sensed either.
        assert_eq!(a.item_sense(&world, 1), None);
        assert_eq!(a.pickups(&mut world), 0);
        world.dropped[0].count = 0;
        // Neighbour is a farmer: wheat is a farmer-requested
        // item, so a librarian neighbour would neither sense
        // nor pick it up (`wants_to_pick_up` — the old fixture
        // used a librarian and could never take the drop).
        world.villagers.push(VillagerActor::new(
            2, [0, 64, 0], Profession::Farmer));
        assert_eq!(a.item_sense(&world, 2), None);
        // The full villager does not block a neighbour with
        // room from taking a real drop.
        world.dropped[0].count = 6;
        assert_eq!(a.pickups(&mut world), 1);
        assert!(world.dropped.is_empty());
        assert_eq!(world.villagers[1].count_item("minecraft:wheat"),
                   6);
    }

    #[test]
    fn make_bread_drops_loaves_that_do_not_fit() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        let mut farmer = VillagerActor::new(1, [0, 64, 0],
                                            Profession::Farmer);
        for item in ["minecraft:stone", "minecraft:dirt",
                     "minecraft:sand", "minecraft:gravel",
                     "minecraft:oak_log", "minecraft:iron_ingot",
                     "minecraft:gold_ingot"]
        {
            assert_eq!(farmer.add_item(item, 64), 0);
        }
        // Wheat slot survives the 9-wheat spend, so the
        // inventory stays at 8 slots with no bread stack.
        assert_eq!(farmer.add_item("minecraft:wheat", 64), 0);
        world.villagers.push(farmer);
        assert_eq!(a.make_bread(&mut world, 1), 3);
        assert_eq!(world.villagers[0].count_item("minecraft:wheat"),
                   55);
        assert_eq!(world.villagers[0].count_item("minecraft:bread"),
                   0);
        assert_eq!(world.dropped.len(), 1);
        assert_eq!(world.dropped[0].item, "minecraft:bread");
        assert_eq!(world.dropped[0].count, 3);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_gaps2 {
    use super::*;
    const P: Uuid = [9, 8, 7, 6];

    #[test]
    fn nitwit_survives_job_loss_pass() {
        assert_eq!(profession_after_job_loss(
            Profession::Nitwit, 0, 1), Profession::Nitwit);
        assert_eq!(profession_after_job_loss(
            Profession::None, 0, 1), Profession::None);
        assert_eq!(profession_after_job_loss(
            Profession::Farmer, 0, 1), Profession::None);
    }

    #[test]
    fn cure_discount_ignores_phantom_and_duplicate_ids() {
        // Id 0 in the roster eats no nearby slot.
        let roster = [(1, [0, 64, 0]), (0, [1, 64, 0]),
                      (2, [2, 64, 0])];
        assert_eq!(cure_nearby_targets(1, [0, 64, 0], &roster),
                   vec![2]);
        assert_eq!(cure_discount_plan(0, &roster), None);
        // Duplicate actor rows grant/count once.
        let mut world = VillagerWorld::default();
        for id in [1, 1, 2] {
            world.villagers.push(VillagerActor::new(
                id, [0, 64, 0], Profession::Farmer));
        }
        assert_eq!(apply_cure_discount(&mut world, 1, P), 2);
        let major = world.villagers[0].gossips
            .get(P, GossipType::MajorPositive);
        assert_eq!(world.villagers[1].gossips
            .get(P, GossipType::MajorPositive), 0,
            "duplicate row took no second grant");
        assert!(major > 0);
    }

    #[test]
    fn raid_health_and_finished_omen_are_sanitised() {
        let mut r = Raid::new([0, 64, 0], 0, 7);
        assert!(!r.is_final_wave(), "peaceful has no waves");
        assert!(!r.has_more_waves());
        r.add_wave_mob(f32::NAN, f32::NAN);
        assert_eq!(r.total_health, 0.0);
        assert_eq!(r.bar_progress, 0.0);
        r.add_wave_mob(20.0, 10.0);
        assert_eq!(r.bar_progress, 0.5);
        r.remove_from_raid(999.0, 0.0);
        assert_eq!(r.total_health, 0.0, "double-remove floors");
        // Finished raid absorbs no further omen.
        let mut won = Raid::new([0, 64, 0], 2, 7);
        assert!(won.absorb_omen(0));
        won.status = RaidStatus::Victory;
        assert!(!won.absorb_omen(4));
        assert_eq!(won.omen_level, 1);
        assert_eq!(won.victory_plan().unwrap().amplifier, 0);
    }

    #[test]
    fn birth_refuses_far_bed_and_stale_child_tickets() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        world.villagers.push(VillagerActor::new(
            1, [0, 64, 0], Profession::Farmer));
        world.villagers.push(VillagerActor::new(
            2, [1, 64, 0], Profession::Farmer));
        world.poi.register([100, 64, 0], PoiType::Home).discard();
        assert_eq!(a.birth(&mut world, 1, 2,
                           Some(([100, 64, 0], None))), None,
                   "bed beyond the 48 search radius");
        assert!(world.poi.holders([100, 64, 0]).is_empty());
        // Stale ticket under the fresh child id (3): refuse
        // until released, then the same birth succeeds.
        world.poi.register([4, 64, 0], PoiType::Home).discard();
        world.poi.register([5, 64, 0], PoiType::Farmer).discard();
        assert!(world.poi.claim([5, 64, 0], 3));
        assert_eq!(a.birth(&mut world, 1, 2,
                           Some(([4, 64, 0], None))), None);
        world.poi.release_all(3).discard();
        assert_eq!(a.birth(&mut world, 1, 2,
                           Some(([4, 64, 0], None))),
                   Some([4, 64, 0]));
    }

    #[test]
    fn sleeping_villager_neither_trades_nor_picks_up() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        let mut v = VillagerActor::new(
            1, [0, 64, 0], Profession::Farmer);
        v.trader.offers.push(TradeOffer::new(
            1, "minecraft:wheat", 20, "minecraft:emerald", 1,
            16, 2));
        v.sleeping = true;
        world.villagers.push(v);
        world.dropped.push(DroppedItem {
            item: "minecraft:wheat", count: 4,
            pos: [0.5, 64.5, 0.5] });
        assert_eq!(a.execute_trade(
            &mut world, 1, 0, P, HeroDiscount::default(), 4), None);
        assert_eq!(world.villagers[0].trader.offers[0].uses, 0);
        assert_eq!(a.item_sense(&world, 1), None);
        assert_eq!(a.pickups(&mut world), 0);
        assert_eq!(world.dropped.len(), 1);
        world.villagers[0].sleeping = false;
        assert!(a.execute_trade(
            &mut world, 1, 0, P, HeroDiscount::default(), 4).is_some());
        assert_eq!(a.pickups(&mut world), 1);
    }

    #[test]
    fn throw_item_sanitises_corrupt_input() {
        let a = BedrockVillagerAdapter;
        let t = a.throw_item([f64::NAN, 64.0, 0.0], f64::INFINITY,
                             [3.0, 64.0, 4.0], "minecraft:bread", -2);
        assert_eq!(t.count, 0);
        assert!(t.at.iter().all(|x| x.is_finite()));
        assert!(t.velocity.iter().all(|x| x.is_finite()));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_gaps3 {
    use super::*;
    const P: Uuid = [9, 8, 7, 6];

    #[test]
    fn food_table_and_pickup_match_horizon_registry() {
        assert_eq!(food_points("minecraft:bread"), 4);
        for item in ["minecraft:carrot", "minecraft:potato",
                     "minecraft:beetroot"] {
            assert_eq!(food_points(item), 1);
        }
        // Apple/wheat/emerald carry no villager_food component.
        for item in ["minecraft:apple", "minecraft:wheat",
                     "minecraft:emerald", "minecraft:stone"] {
            assert_eq!(food_points(item), 0);
        }
        let farmer = VillagerActor::new(1, [0, 64, 0],
                                        Profession::Farmer);
        let librarian = VillagerActor::new(2, [0, 64, 0],
                                           Profession::Librarian);
        assert!(farmer.wants_to_pick_up("minecraft:wheat"),
                "farmer requested item");
        assert!(farmer.wants_to_pick_up("minecraft:bone_meal"));
        assert!(!librarian.wants_to_pick_up("minecraft:wheat"));
        assert!(librarian.wants_to_pick_up("minecraft:bread"));
        assert!(!librarian.wants_to_pick_up("minecraft:apple"));
        assert!(!farmer.wants_to_pick_up("minecraft:emerald"));
    }

    #[test]
    fn eat_and_digest_horizon_order() {
        let mut v = VillagerActor::new(1, [0, 64, 0],
                                       Profession::Farmer);
        assert_eq!(v.add_item("minecraft:bread", 3), 0);
        assert!(!v.wants_more_food() && !v.has_excess_food(),
                "12 points: neither hungry nor excess");
        v.eat_and_digest();
        assert_eq!(v.food_level, 0);
        assert_eq!(v.count_item("minecraft:bread"), 0);
        // Slot order, one at a time: 2 bread (8) + 4 carrots.
        assert_eq!(v.add_item("minecraft:bread", 2), 0);
        assert_eq!(v.add_item("minecraft:carrot", 10), 0);
        v.eat_and_digest();
        assert_eq!(v.food_level, 0);
        assert_eq!(v.count_item("minecraft:carrot"), 6);
        // Already full: eats nothing, still digests 12.
        v.food_level = 20;
        v.eat_and_digest();
        assert_eq!(v.food_level, 8);
        assert_eq!(v.count_item("minecraft:carrot"), 6);
        // Hungry with no food digests into negative (vanilla).
        let mut hungry = VillagerActor::new(2, [0, 64, 0],
                                            Profession::None);
        hungry.eat_and_digest();
        assert_eq!(hungry.food_level, -12);
        // Excess threshold is 24 points.
        assert_eq!(v.add_item("minecraft:bread", 6), 0);
        assert!(v.has_excess_food());
    }

    #[test]
    fn eat_and_digest_stays_on_one_stack_until_full() {
        // Horizon inner loop: same slot until hungry is
        // false or the stack empties — not one per slot.
        let mut v = VillagerActor::new(3, [0, 64, 0],
                                       Profession::Farmer);
        assert_eq!(v.add_item("minecraft:bread", 10), 0);
        v.eat_and_digest();
        assert_eq!(v.food_level, 0, "3 bread = 12, digest 12");
        assert_eq!(v.count_item("minecraft:bread"), 7);
        // A partly-eaten first stack shields later slots.
        let mut w = VillagerActor::new(4, [0, 64, 0],
                                       Profession::Farmer);
        assert_eq!(w.add_item("minecraft:bread", 5), 0);
        assert_eq!(w.add_item("minecraft:carrot", 10), 0);
        w.eat_and_digest();
        assert_eq!(w.food_level, 0);
        assert_eq!(w.count_item("minecraft:bread"), 2);
        assert_eq!(w.count_item("minecraft:carrot"), 10,
                   "later slot untouched while bread remains");
        // Negative level eats past 12 before digesting.
        let mut n = VillagerActor::new(5, [0, 64, 0],
                                       Profession::None);
        n.food_level = -5;
        assert_eq!(n.add_item("minecraft:bread", 10), 0);
        n.eat_and_digest();
        assert_eq!(n.food_level, 3, "-5 + 5*4 - 12");
        assert_eq!(n.count_item("minecraft:bread"), 5);
        // Non-food slots are skipped, not eaten or dropped;
        // an empty food slot is removed (Horizon), freeing
        // one of the 8 slots.
        let mut c = VillagerActor::new(6, [0, 64, 0],
                                       Profession::Farmer);
        c.inventory.push(("minecraft:wheat", 5));
        c.inventory.push(("minecraft:bread", 0));
        c.inventory.push(("minecraft:carrot", 20));
        c.eat_and_digest();
        assert_eq!(c.food_level, 0, "12 carrots = 12");
        assert_eq!(c.inventory,
                   vec![("minecraft:wheat", 5),
                        ("minecraft:carrot", 8)]);
    }

    #[test]
    fn take_half_stack_horizon_amounts() {
        let mut v = VillagerActor::new(1, [0, 64, 0],
                                       Profession::Farmer);
        assert_eq!(v.add_item("minecraft:bread", 64), 0);
        assert_eq!(v.take_half_stack(|i| food_points(i) > 0),
                   Some(("minecraft:bread", 32)));
        assert_eq!(v.count_item("minecraft:bread"), 32);
        // 25..=32: everything above 24.
        assert_eq!(v.take_half_stack(|i| food_points(i) > 0),
                   Some(("minecraft:bread", 8)));
        assert_eq!(v.count_item("minecraft:bread"), 24);
        assert_eq!(v.take_half_stack(|i| food_points(i) > 0), None);
    }

    #[test]
    fn meet_gossip_gate_and_food_sharing() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        let mut farmer = VillagerActor::new(1, [0, 64, 0],
                                            Profession::Farmer);
        assert_eq!(farmer.add_item("minecraft:bread", 64), 0);
        world.villagers.push(farmer);
        world.villagers.push(VillagerActor::new(
            2, [1, 64, 0], Profession::Librarian));
        world.villagers[1].gossips
            .add_event(P, ReputationEvent::VillagerHurt);
        assert!(a.meet(&mut world, 1, 2) >= 1, "fresh pair gossips");
        // Farmer shares excess food: half the 64-stack thrown.
        assert_eq!(world.villagers[0].count_item("minecraft:bread"),
                   32);
        assert_eq!(world.dropped.len(), 1);
        assert_eq!(world.dropped[0].count, 32);
        // Inside 1200 ticks: no gossip either direction.
        world.game_time = 600;
        world.villagers[1].gossips
            .add_event(P, ReputationEvent::VillagerHurt);
        assert_eq!(a.meet(&mut world, 1, 2), 0);
        assert_eq!(a.meet(&mut world, 2, 1), 0);
        // At +1200 the gate opens again.
        world.game_time = 1200;
        assert!(a.meet(&mut world, 1, 2) >= 1);
    }

    #[test]
    fn meet_farmer_wheat_and_requested_wares() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        let mut farmer = VillagerActor::new(1, [0, 64, 0],
                                            Profession::Farmer);
        assert_eq!(farmer.add_item("minecraft:wheat", 40), 0);
        world.villagers.push(farmer);
        let mut fed = VillagerActor::new(2, [1, 64, 0],
                                         Profession::Librarian);
        assert_eq!(fed.add_item("minecraft:bread", 3), 0);
        world.villagers.push(fed);
        a.meet(&mut world, 1, 2);
        // Wheat is not food; the >32 farmer rule throws half.
        assert_eq!(world.villagers[0].count_item("minecraft:wheat"),
                   20);
        assert_eq!(world.dropped.len(), 1);
        assert_eq!(world.dropped[0].item, "minecraft:wheat");
        // Requested wares: librarian gives wheat to a farmer.
        let mut world = VillagerWorld::default();
        let mut holder = VillagerActor::new(1, [0, 64, 0],
                                            Profession::Librarian);
        assert_eq!(holder.add_item("minecraft:wheat", 40), 0);
        world.villagers.push(holder);
        world.villagers.push(VillagerActor::new(
            2, [1, 64, 0], Profession::Farmer));
        a.meet(&mut world, 1, 2);
        assert_eq!(world.villagers[0].count_item("minecraft:wheat"),
                   20);
        assert_eq!(world.dropped[0].count, 20);
    }

    #[test]
    fn birth_partner_digests_only_on_success() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        world.villagers.push(VillagerActor::new(
            1, [0, 64, 0], Profession::Farmer));
        let mut partner = VillagerActor::new(2, [1, 64, 0],
                                             Profession::Farmer);
        assert_eq!(partner.add_item("minecraft:bread", 3), 0);
        world.villagers.push(partner);
        // No bed: refused, partner keeps its food.
        assert_eq!(a.birth(&mut world, 1, 2, None), None);
        assert_eq!(world.villagers[1].count_item("minecraft:bread"),
                   3);
        assert_eq!(world.villagers[1].food_level, 0);
        world.poi.register([4, 64, 0], PoiType::Home).discard();
        assert_eq!(a.birth(&mut world, 1, 2, None),
                   Some([4, 64, 0]));
        assert_eq!(world.villagers[1].count_item("minecraft:bread"),
                   0);
        assert_eq!(world.villagers[1].food_level, 0);
        assert_eq!(world.villagers[0].food_level, 0,
                   "parent does not digest in villager_birth");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod trader_spawn_plan_tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn decision_order_no_players_then_gate_then_bell() {
        let bell_calls = Cell::new(0);
        let bell = |_: BlockPos| {
            bell_calls.set(bell_calls.get() + 1);
            Some([9, 64, 9])
        };
        // No living player beats even a passing gate, and
        // the bell is never looked up (Horizon order).
        assert_eq!(trader_spawn_decision(&[], 0, 0, bell),
                   TraderSpawnDecision::NoPlayers);
        assert_eq!(bell_calls.get(), 0);
        // Gate refusal also skips the bell lookup.
        assert_eq!(trader_spawn_decision(
                       &[[1, 64, 1]], 0, 1, bell),
                   TraderSpawnDecision::GateFailed);
        assert_eq!(bell_calls.get(), 0);
        // Gate passes: bell becomes the reference.
        assert_eq!(trader_spawn_decision(
                       &[[1, 64, 1], [2, 64, 2]], 1, 0, bell),
                   TraderSpawnDecision::Place {
                       player: [2, 64, 2],
                       reference: [9, 64, 9] });
        assert_eq!(bell_calls.get(), 1);
        // No bell in range: the picked player is the
        // reference; corrupt rolls clamp, never wrap.
        assert_eq!(trader_spawn_decision(
                       &[[1, 64, 1], [2, 64, 2]],
                       i32::MAX, i32::MIN, |_| None),
                   TraderSpawnDecision::Place {
                       player: [2, 64, 2],
                       reference: [2, 64, 2] });
        assert_eq!(trader_spawn_decision(
                       &[[1, 64, 1]], 0, i32::MAX, |_| None),
                   TraderSpawnDecision::GateFailed);
    }

    #[test]
    fn candidate_offsets_are_minus_radius_to_radius_exclusive() {
        let reference = [100, 64, -100];
        assert_eq!(trader_spawn_candidate(
                       reference, TRADER_SPAWN_SPOT_RADIUS, 0, 0),
                   (52, -148));
        assert_eq!(trader_spawn_candidate(
                       reference, TRADER_SPAWN_SPOT_RADIUS,
                       95, 95),
                   (147, -53), "never reference + radius");
        assert_eq!(trader_spawn_candidate(
                       reference, TRADER_LLAMA_RADIUS, 4, 4),
                   (100, -100));
        // Corrupt rolls/radius clamp or fall back, and
        // extreme references saturate instead of wrapping.
        assert_eq!(trader_spawn_candidate(
                       reference, 48, i32::MIN, i32::MAX),
                   (52, -53));
        assert_eq!(trader_spawn_candidate(reference, 0, 5, 5),
                   (100, -100));
        // Saturation applies to the final column, not to an
        // intermediate add: roll 95 is offset +47, so x is
        // i32::MAX + 47 clamped to i32::MAX (never the
        // i32::MAX - 48 a saturating add-then-subtract
        // would lose the offset to), and z is i32::MIN - 48
        // clamped to i32::MIN. One roll lower keeps the
        // offset exact at the boundary.
        assert_eq!(trader_spawn_candidate(
                       [i32::MAX, 64, i32::MIN], 48, 95, 0),
                   (i32::MAX, i32::MIN));
        assert_eq!(trader_spawn_candidate(
                       [i32::MAX, 64, i32::MIN], 48, 47, 48),
                   (i32::MAX - 1, i32::MIN));
    }

    #[test]
    fn space_box_is_2x3x2_and_short_circuits() {
        // The 2x3x2 box: 12 cells checked (offsets themselves
        // are private in Horizon, covered by its own tests).
        let mut checked = 0;
        assert!(trader_has_space([10, 64, 10], |_| {
            checked += 1;
            true
        }));
        assert_eq!(checked, 12);
        // First non-empty block refuses and stops the scan.
        let mut checked = 0;
        assert!(!trader_has_space([10, 64, 10], |pos| {
            checked += 1;
            pos != [10, 65, 11]
        }));
        assert_eq!(checked, 4);
        // Extreme spot saturates, never wraps to a far cell.
        assert!(trader_has_space(
            [i32::MAX, i32::MAX, i32::MAX],
            |pos| pos[0] == i32::MAX));
    }

    #[test]
    fn placement_order_and_spawner_result_mapping() {
        assert_eq!(trader_placement(None, true, false),
                   TraderPlacement::NoSpot);
        // Space is judged before biome (Horizon order).
        assert_eq!(trader_placement(
                       Some([1, 64, 1]), false, true),
                   TraderPlacement::NoSpace);
        assert_eq!(trader_placement(
                       Some([1, 64, 1]), true, true),
                   TraderPlacement::BiomeBlocked);
        let place = trader_placement(Some([1, 64, 1]),
                                     true, false);
        assert_eq!(place, TraderPlacement::Place {
            pos: [1, 64, 1] });
        assert_eq!(trader_spawn_center([1, 64, -2]),
                   [1.5, 64.0, -1.5]);
        // NoPlayers resets the escalated chance; every
        // placement failure keeps it (resolve_attempt).
        let mut spawner = TraderSpawnerState::default();
        spawner.load(None);
        let due: Vec<i32> = (0..24_000)
            .filter_map(|_| spawner.due()).collect();
        assert_eq!(due, vec![25]);
        assert_eq!(spawner.to_save(),
                   Some((24_000,
                         25 + 25)));
        assert!(spawner.resolve_attempt(TraderSpawnResult::NoPlayers));
        assert_eq!(spawner.to_save(),
                   Some((24_000, 25)));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod hero_gift_trader_drink_tests {
    use super::*;

    #[test]
    fn hero_gift_tables_baby_unemployed_professions() {
        // Baby overrides every profession, nitwit included.
        for p in Profession::ALL {
            assert_eq!(p.hero_gift_loot_table(true),
                "minecraft:gameplay/hero_of_the_village/baby_gift");
        }
        assert_eq!(Profession::None.hero_gift_loot_table(false),
            "minecraft:gameplay/hero_of_the_village/unemployed_gift");
        assert_eq!(Profession::Nitwit.hero_gift_loot_table(false),
            "minecraft:gameplay/hero_of_the_village/unemployed_gift");
        // Every employed profession has its own distinct table.
        let mut tables: Vec<&str> = Profession::ALL.into_iter()
            .filter(|p| p.can_trade())
            .map(|p| p.hero_gift_loot_table(false)).collect();
        assert_eq!(tables.len(), 13);
        tables.sort();
        tables.dedup();
        assert_eq!(tables.len(), 13, "no two professions share a gift");
        assert_eq!(Profession::Farmer.hero_gift_loot_table(false),
            "minecraft:gameplay/hero_of_the_village/farmer_gift");
        // Stored-id form is namespace-strict: the wandering
        // trader and foreign ids gift nothing.
        assert_eq!(Profession::hero_gift_loot_table_for_id(
            "minecraft:farmer", false),
            Some("minecraft:gameplay/hero_of_the_village/farmer_gift"));
        assert_eq!(Profession::hero_gift_loot_table_for_id(
            "unemployed", false),
            Some("minecraft:gameplay/hero_of_the_village/unemployed_gift"));
        assert_eq!(Profession::hero_gift_loot_table_for_id(
            "wandering_trader", false), None);
        assert_eq!(Profession::hero_gift_loot_table_for_id(
            "other:farmer", false), None);
        assert_eq!(Profession::hero_gift_loot_table_for_id(
            "minecraft:unknown", true), None);
    }

    #[test]
    fn hero_gift_cooldown_counts_only_hero_visible_ticks() {
        let mut s = HeroGiftState::new();
        assert_eq!(s.until_next(), HERO_GIFT_INITIAL_COOLDOWN);
        // No hero: cooldown frozen, however long.
        for now in 0..10_000 {
            assert_eq!(s.tick(now, Profession::Farmer, false,
                false, [0, 64, 0], [1, 64, 0], 0),
                HeroGiftAction::Idle);
        }
        assert_eq!(s.until_next(), HERO_GIFT_INITIAL_COOLDOWN);
        // 600 hero-visible ticks count down to 0 without
        // starting; the next tick starts the attempt.
        for now in 10_000..10_600 {
            assert_eq!(s.tick(now, Profession::Farmer, false,
                true, [0, 64, 0], [1, 64, 0], 0),
                HeroGiftAction::Idle);
        }
        assert_eq!(s.until_next(), 0);
        assert!(!s.is_running());
        assert_eq!(s.tick(10_600, Profession::Farmer, false,
            true, [0, 64, 0], [1, 64, 0], 0),
            HeroGiftAction::Approach);
        assert!(s.is_running());
    }

    #[test]
    fn hero_gift_throw_timing_distance_and_cooldown_reroll() {
        let mut s = HeroGiftState::new();
        // Burn the initial cooldown with a far hero.
        for now in 0..600 {
            let _ = s.tick(now, Profession::Librarian, false,
                true, [0, 64, 0], [100, 64, 0], 0);
        }
        // Attempt starts at t=600, hero far: approach only.
        assert_eq!(s.tick(600, Profession::Librarian, false,
            true, [0, 64, 0], [100, 64, 0], 0),
            HeroGiftAction::Approach);
        // Exactly 5 blocks on one axis: dist-sqr 25 is NOT
        // close, even after the throw delay.
        assert_eq!(s.tick(621, Profession::Librarian, false,
            true, [0, 64, 0], [5, 64, 0], 0),
            HeroGiftAction::Approach);
        // Close but delay not passed (started 600, >20 needed):
        // a fresh attempt proves the boundary at exactly 20.
        let mut s2 = HeroGiftState::new();
        for now in 0..600 {
            let _ = s2.tick(now, Profession::Farmer, true,
                true, [0, 64, 0], [1, 64, 0], 0);
        }
        let _ = s2.tick(600, Profession::Farmer, true,
            true, [0, 64, 0], [1, 64, 0], 0);
        assert_eq!(s2.tick(620, Profession::Farmer, true,
            true, [0, 64, 0], [1, 64, 0], 0),
            HeroGiftAction::Approach, "20 ticks is not >20");
        assert_eq!(s2.tick(621, Profession::Farmer, true,
            true, [0, 64, 0], [1, 64, 0], 0),
            HeroGiftAction::Throw {
                loot_table:
                    "minecraft:gameplay/hero_of_the_village/baby_gift" });
        // Exactly one throw: next tick stops, cooldown is
        // 600 + clamped roll (corrupt roll clamps to 6000).
        assert_eq!(s2.tick(622, Profession::Farmer, true,
            true, [0, 64, 0], [1, 64, 0], i32::MAX),
            HeroGiftAction::Idle);
        assert!(!s2.is_running());
        assert_eq!(s2.until_next(), 6600);
        // Hero lost mid-attempt also stops + re-rolls.
        let mut s3 = HeroGiftState::new();
        for now in 0..600 {
            let _ = s3.tick(now, Profession::Cleric, false,
                true, [0, 64, 0], [100, 64, 0], 0);
        }
        let _ = s3.tick(600, Profession::Cleric, false,
            true, [0, 64, 0], [100, 64, 0], 0);
        assert_eq!(s3.tick(601, Profession::Cleric, false,
            false, [0, 64, 0], [100, 64, 0], -5),
            HeroGiftAction::Idle);
        assert_eq!(s3.until_next(), 600, "negative roll clamps to 0");
        // Timeout: still running at started+100, stopped after.
        let mut s4 = HeroGiftState::new();
        for now in 0..600 {
            let _ = s4.tick(now, Profession::Mason, false,
                true, [0, 64, 0], [100, 64, 0], 0);
        }
        let _ = s4.tick(600, Profession::Mason, false,
            true, [0, 64, 0], [100, 64, 0], 0);
        assert_eq!(s4.tick(700, Profession::Mason, false,
            true, [0, 64, 0], [100, 64, 0], 0),
            HeroGiftAction::Approach);
        assert_eq!(s4.tick(701, Profession::Mason, false,
            true, [0, 64, 0], [100, 64, 0], 0),
            HeroGiftAction::Idle);
        assert!(!s4.is_running());
    }

    fn gift_villager(id: i64, profession_id: &'static str)
        -> HeroGiftVillager<'static>
    {
        HeroGiftVillager {
            runtime_id: id, profession_id, baby: false,
            position: [0.5, 64.0, 0.5], eye_height: 1.62,
            dimension: 0, alive: true }
    }
    fn gift_player(id: i64, x: f64, hero_level: i32)
        -> HeroGiftPlayer
    {
        HeroGiftPlayer {
            runtime_id: id, position: [x, 64.0, 0.5],
            dimension: 0, hero_level, visible: true,
            spectator: false }
    }

    #[test]
    fn hero_gift_loot_roll_weights_and_empty_tipped() {
        // Farmer: uniform over 3, roll wraps modulo total.
        assert_eq!(roll_hero_gift(Profession::Farmer, false, 0, 0)
            .map(|s| s.item), Some("minecraft:bread"));
        assert_eq!(roll_hero_gift(Profession::Farmer, false, 3, 0)
            .map(|s| s.item), Some("minecraft:bread"));
        assert_eq!(roll_hero_gift(Profession::Farmer, true, 7, 0)
            .map(|s| s.item), Some("minecraft:poppy"),
            "baby table overrides profession");
        // Fletcher: rolls 0..26 arrow, 26..39 tipped; a
        // tipped roll with even count roll is empty.
        assert_eq!(roll_hero_gift(Profession::Fletcher, false,
            25, 0).map(|s| s.item), Some("minecraft:arrow"));
        let tipped = roll_hero_gift(Profession::Fletcher, false,
            26, 1).expect("odd count roll keeps the arrow");
        assert_eq!(tipped.item, "minecraft:tipped_arrow");
        assert_eq!(tipped.potion, Some("minecraft:swiftness"));
        assert_eq!(tipped.count, 1);
        assert_eq!(roll_hero_gift(Profession::Fletcher, false,
            26, 0), None, "count uniform 0..=1 rolled 0");
        assert_eq!(roll_hero_gift(Profession::Fletcher, false,
            38, 3).and_then(|s| s.potion),
            Some("minecraft:poison"));
        // Stored-id form: trader/foreign roll nothing at all.
        assert_eq!(roll_hero_gift_for_id(
            "wandering_trader", false, 0, 1), None);
        assert_eq!(roll_hero_gift_for_id(
            "other:farmer", false, 0, 1), None);
        assert_eq!(roll_hero_gift_for_id(
            "minecraft:farmer", false, 0, 0)
            .and_then(|s| s).map(|s| s.item),
            Some("minecraft:bread"));
        // Every profession table is non-empty, weights sane.
        for p in Profession::ALL {
            let entries = hero_gift_loot_entries(p, false);
            assert!(!entries.is_empty());
            assert!(entries.iter().all(|e| e.weight > 0));
        }
        assert_eq!(hero_gift_loot_entries(
            Profession::Shepherd, false).len(), 16);
    }

    #[test]
    fn hero_gift_registry_nearest_visible_must_be_hero() {
        let villager = gift_villager(10, "minecraft:farmer");
        // Nearer visible non-hero blocks the farther hero.
        let players = [gift_player(1, 1.5, 0),
                       gift_player(2, 3.5, 1)];
        assert_eq!(hero_gift_nearest_hero(&villager, &players),
                   None);
        // Hero nearest: selected. Spectator / invisible /
        // other-dimension nearer players do not block.
        let mut spectator = gift_player(1, 1.5, 0);
        spectator.spectator = true;
        let mut unseen = gift_player(3, 1.5, 0);
        unseen.visible = false;
        let mut elsewhere = gift_player(4, 1.5, 0);
        elsewhere.dimension = 1;
        let players = [spectator, unseen, elsewhere,
                       gift_player(2, 3.5, 5)];
        assert_eq!(hero_gift_nearest_hero(&villager, &players)
            .map(|p| p.runtime_id), Some(2));
        // Tie on distance: lowest runtime id wins, and if
        // that player is no hero the gift is blocked.
        let players = [gift_player(9, 2.5, 1),
                       gift_player(3, -1.5, 0)];
        assert_eq!(hero_gift_nearest_hero(&villager, &players),
                   None);
    }

    #[test]
    fn hero_gift_registry_throw_plan_and_invalid_rows() {
        let mut registry = HeroGiftRegistry::new();
        let villager = gift_villager(10, "minecraft:farmer");
        let hero = [gift_player(2, 2.5, 1)];
        let rolls = HeroGiftRolls {
            cooldown: 0, loot: 1, count: 0 };
        // 600 hero-visible ticks of cooldown, then approach
        // (close already: look only, no walk into the hero).
        for now in 0..600 {
            assert_eq!(registry.tick_one(now, &villager, &hero,
                rolls),
                HeroGiftRuntimeAction::Idle { villager_id: 10 });
        }
        match registry.tick_one(600, &villager, &hero, rolls) {
            HeroGiftRuntimeAction::Approach {
                hero_id, walk, speed, close, .. } => {
                assert_eq!(hero_id, 2);
                assert!(!walk, "within throwing distance");
                assert_eq!(speed, HERO_GIFT_APPROACH_SPEED);
                assert_eq!(close, HERO_GIFT_APPROACH_CLOSE);
            }
            other => panic!("expected approach, got {other:?}"),
        }
        // Throw after >20 ticks: full spawn plan.
        match registry.tick_one(621, &villager, &hero, rolls) {
            HeroGiftRuntimeAction::Throw {
                villager_id, hero_id, dimension, loot_table,
                stack, origin, velocity, pickup_delay } => {
                assert_eq!((villager_id, hero_id, dimension),
                           (10, 2, 0));
                assert_eq!(loot_table,
                    "minecraft:gameplay/hero_of_the_village/farmer_gift");
                assert_eq!(stack.map(|s| s.item),
                           Some("minecraft:pumpkin_pie"));
                assert_eq!(origin, [0.5, 64.0 + 1.62 - 0.3, 0.5]);
                assert_eq!(velocity, [HERO_GIFT_THROW_SPEED,
                                      0.0, 0.0]);
                assert_eq!(pickup_delay, HERO_GIFT_PICKUP_DELAY);
            }
            other => panic!("expected throw, got {other:?}"),
        }
        // Next tick stops and re-rolls the cooldown.
        assert_eq!(registry.tick_one(622, &villager, &hero,
            rolls),
            HeroGiftRuntimeAction::Idle { villager_id: 10 });
        assert_eq!(registry.state(10).map(|s| s.until_next()),
                   Some(HERO_GIFT_COOLDOWN_MIN));
        // Trader / dead / bad id rows never hold state.
        let trader = gift_villager(11, "wandering_trader");
        assert_eq!(registry.tick_one(700, &trader, &hero, rolls),
            HeroGiftRuntimeAction::Idle { villager_id: 11 });
        assert!(registry.state(11).is_none());
        let mut dead = gift_villager(10, "minecraft:farmer");
        dead.alive = false;
        let _ = registry.tick_one(701, &dead, &hero, rolls);
        assert!(registry.state(10).is_none(),
                "dead villager state dropped");
        let bad = gift_villager(0, "minecraft:farmer");
        assert_eq!(registry.tick_one(702, &bad, &hero, rolls),
            HeroGiftRuntimeAction::Idle { villager_id: 0 });
        assert!(registry.is_empty());
    }

    #[test]
    fn hero_gift_registry_far_hero_walks_and_tick_all_prunes() {
        let mut registry = HeroGiftRegistry::new();
        let near = gift_villager(10, "minecraft:cleric");
        let far_hero = [gift_player(2, 30.5, 1)];
        // Pre-load a zero cooldown so the attempt starts now.
        registry.load(&[(10, 0, None, false),
                        (99, 5, None, false),
                        (0, 5, None, false)]);
        assert_eq!(registry.len(), 2, "id 0 row skipped");
        match registry.tick_one(0, &near, &far_hero,
            HeroGiftRolls::default())
        {
            HeroGiftRuntimeAction::Approach { walk, .. } =>
                assert!(walk, "far hero: walk toward them"),
            other => panic!("expected approach, got {other:?}"),
        }
        // tick_all: duplicate row idles, absent id 99 pruned.
        let actions = registry.tick_all(1, &[near, near],
            &far_hero, |_| HeroGiftRolls::default());
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[1],
            HeroGiftRuntimeAction::Idle { villager_id: 10 });
        assert_eq!(registry.len(), 1);
        assert!(registry.state(99).is_none());
        // Save/load round-trips a running attempt, sanitised.
        let saved = registry.save();
        let mut restored = HeroGiftRegistry::new();
        restored.load(&saved);
        assert_eq!(restored.save(), saved);
        assert!(restored.state(10)
            .is_some_and(|s| s.is_running()));
        let corrupt = HeroGiftState::from_save(
            (i32::MAX, None, true));
        assert_eq!(corrupt.until_next(), 6600);
        assert!(!corrupt.is_running());
    }

    #[test]
    fn trader_drink_night_potion_day_milk_fixed_time_never() {
        let mut s = TraderDrinkState::new();
        // Fixed-time dimension: neither drink ever starts.
        assert_eq!(s.tick(true, false, false),
            TraderDrinkAction::None);
        assert_eq!(s.tick(true, true, true),
            TraderDrinkAction::None);
        // Dark + already invisible / bright + visible: none.
        assert_eq!(s.tick(false, false, true),
            TraderDrinkAction::None);
        assert_eq!(s.tick(false, true, false),
            TraderDrinkAction::None);
        // Dark + visible: start the potion, 32-tick use,
        // light flipping mid-drink does not cancel it.
        assert_eq!(s.tick(false, false, false),
            TraderDrinkAction::Start {
                drink: TraderDrink::InvisibilityPotion });
        assert_eq!(s.active(),
            Some(TraderDrink::InvisibilityPotion));
        for left in (1..TRADER_DRINK_TICKS).rev() {
            assert_eq!(s.tick(false, true, false),
                TraderDrinkAction::Drinking {
                    drink: TraderDrink::InvisibilityPotion,
                    ticks_left: left });
        }
        assert_eq!(s.tick(false, true, false),
            TraderDrinkAction::Finish {
                drink: TraderDrink::InvisibilityPotion,
                effect: TraderDrinkEffect::ApplyInvisibility {
                    ticks: TRADER_INVISIBILITY_TICKS,
                    amplifier: 0 } });
        assert_eq!(s.active(), None);
        // Bright + invisible: milk, clearing ALL effects.
        assert_eq!(s.tick(false, true, true),
            TraderDrinkAction::Start { drink: TraderDrink::Milk });
        for _ in 1..TRADER_DRINK_TICKS {
            let _ = s.tick(false, true, true);
        }
        assert_eq!(s.tick(false, true, true),
            TraderDrinkAction::Finish {
                drink: TraderDrink::Milk,
                effect: TraderDrinkEffect::ClearAllEffects });
        // Held items / contents / sounds per drink.
        assert_eq!(TraderDrink::InvisibilityPotion.held_item(),
            "minecraft:potion");
        assert_eq!(TraderDrink::InvisibilityPotion.potion_contents(),
            Some("minecraft:invisibility"));
        assert_eq!(TraderDrink::Milk.held_item(),
            "minecraft:milk_bucket");
        assert_eq!(TraderDrink::Milk.potion_contents(), None);
        assert_eq!(TraderDrink::InvisibilityPotion.finish_sound(),
            "entity.wandering_trader.disappeared");
        assert_eq!(TraderDrink::Milk.finish_sound(),
            "entity.wandering_trader.reappeared");
    }

    #[test]
    fn trader_drink_cancel_applies_no_effect() {
        let mut s = TraderDrinkState::new();
        assert_eq!(s.cancel(), None, "not drinking");
        let _ = s.tick(false, false, false);
        let _ = s.tick(false, false, false);
        assert_eq!(s.cancel(),
            Some(TraderDrink::InvisibilityPotion));
        assert_eq!(s.active(), None);
        // After a cancel the goal can start again at once
        // (still dark, still visible): no hidden cooldown.
        assert_eq!(s.tick(false, false, false),
            TraderDrinkAction::Start {
                drink: TraderDrink::InvisibilityPotion });
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_lane_wave6 {
    use super::*;
    const P: Uuid = [1, 2, 3, 4];

    #[test]
    fn nearest_free_tie_breaks_to_lowest_position() {
        // Equidistant beds: registry must agree with
        // `plan_poi_scan`/`free_home_beds` (lowest position),
        // not `min_by_key`'s last-minimum.
        let mut poi = PoiManager::new();
        poi.register([5, 64, 0], PoiType::Home).discard();
        poi.register([-5, 64, 0], PoiType::Home).discard();
        assert_eq!(poi.nearest_free([0, 64, 0], PoiType::Home, 48),
                   Some([-5, 64, 0]));
        assert_eq!(poi.free_home_beds([0, 64, 0], 48)[0],
                   [-5, 64, 0]);
    }

    #[test]
    fn raid_horn_rejects_non_finite_player() {
        assert_eq!(raid_horn_at([f64::NAN, 64.0, 0.0],
                                [0, 64, 0], true), None);
        assert_eq!(raid_horn_at([0.0, f64::INFINITY, 0.0],
                                [0, 64, 0], true), None);
        assert!(raid_horn_at([10.0, 64.0, 0.0],
                             [0, 64, 0], false).is_some());
    }

    #[test]
    fn take_half_stack_caps_at_one_stack() {
        // Corrupt/restored mega-slot: never throw >64.
        let mut v = VillagerActor::new(1, [0, 64, 0],
                                       Profession::Farmer);
        v.inventory.push(("minecraft:bread", 200));
        assert_eq!(v.take_half_stack(|i| food_points(i) > 0),
                   Some(("minecraft:bread", 64)));
        assert_eq!(v.count_item("minecraft:bread"), 136);
    }

    #[test]
    fn murdered_duplicate_rows_witness_once() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        // Id 1 duplicated in radius, id 0 phantom in radius,
        // id 2 first far then duplicated in radius.
        for (id, pos) in [(1, [1, 64, 0]), (1, [1, 64, 0]),
                          (0, [1, 64, 0]), (2, [100, 64, 0]),
                          (2, [2, 64, 0])] {
            world.villagers.push(VillagerActor::new(
                id, pos, Profession::Farmer));
        }
        assert_eq!(a.murdered(&mut world, [0, 64, 0], P, 16), 2);
        assert!(world.villagers[0].gossips.reputation(P) < 0);
        assert_eq!(world.villagers[1].gossips.reputation(P), 0,
                   "duplicate row takes no second gossip");
        assert_eq!(world.villagers[2].gossips.reputation(P), 0);
        // Id 2 witnessed via its in-radius duplicate row,
        // but the gossip lands on its first row (the row
        // `reputation_of` reads), not the duplicate.
        assert!(world.villagers[3].gossips.reputation(P) < 0);
        assert_eq!(world.villagers[4].gossips.reputation(P), 0);
        assert!(a.reputation_of(&world, 2, P) < 0);
    }

    #[test]
    fn easy_wave_vindicator_pillager_rolls_once() {
        // Vanilla/Horizon easy: `base + nextInt(2)`, ONE roll
        // (entities' `wave_count` early-returns the same).
        // Seed 3's first `next_bound(2)` is 1 and its second
        // is 0, so the old double-roll through `extra`
        // returned base+0 here; the single roll gives base+1.
        let mut r = Raid::new([0, 64, 0], 1, 3);
        assert_eq!(r.wave_count(RaiderType::Pillager, 1, 1, false),
                   5, "wave-1 easy pillagers: base 4 + one roll of 1");
        // Normal/hard keep the `extra` roll: +0..=1 / +0..=2.
        for seed in 0..64u64 {
            let mut r = Raid::new([0, 64, 0], 2, seed);
            assert!((4..=5).contains(
                &r.wave_count(RaiderType::Pillager, 1, 2, false)));
            let mut r = Raid::new([0, 64, 0], 3, seed);
            assert!((4..=6).contains(
                &r.wave_count(RaiderType::Pillager, 1, 3, false)));
            let mut r = Raid::new([0, 64, 0], 1, seed);
            assert!((4..=5).contains(
                &r.wave_count(RaiderType::Pillager, 1, 1, false)));
        }
    }

    #[test]
    fn profession_from_id_rejects_double_namespace() {
        // Horizon's `find` strips `minecraft:` itself, so a
        // double-prefixed id used to resolve as vanilla.
        assert_eq!(Profession::from_id("minecraft:minecraft:farmer"),
                   None);
        assert_eq!(Profession::skin_variant_for_id(
                       "minecraft:minecraft:farmer"), None);
        assert_eq!(Profession::hero_gift_loot_table_for_id(
                       "minecraft:minecraft:farmer", false), None);
        // The legitimate forms still resolve.
        assert_eq!(Profession::from_id("minecraft:farmer"),
                   Some(Profession::Farmer));
        assert_eq!(Profession::from_id("farmer"),
                   Some(Profession::Farmer));
        assert_eq!(Profession::from_id("minecraft:unemployed"),
                   Some(Profession::None));
        assert_eq!(Profession::from_id("other:farmer"), None);
    }

    #[test]
    fn restock_new_day_after_day_zero() {
        // Day 0 is a real checked day, not "never checked":
        // a trader checked/restocked late on day 0 must get
        // the new-day reset + missed-restock demand catch-up
        // on day 1 even when 12000 ticks have not elapsed
        // since the last restock (13000 - 1000 = 12000, not
        // more). The old `check_day > 0` guard skipped it.
        let mut t = TraderState::default();
        t.offers.push(TradeOffer::new(1, "minecraft:wheat", 20,
                                      "minecraft:emerald", 1, 2, 10));
        assert!(t.execute(0, 4).is_some() && t.execute(0, 4).is_some());
        assert!(t.should_restock(1_000, 0));
        assert_eq!(t.check_day, 0);
        assert!(!t.unset);
        t.restock(1_000);
        assert_eq!(t.offers[0].demand, 2);
        assert_eq!(t.restocks_today, 1);
        assert!(t.execute(0, 4).is_some() && t.execute(0, 4).is_some());
        assert!(t.should_restock(13_000, 1), "day 1 is a new day");
        assert_eq!(t.offers[0].demand, 4,
                   "1 missed restock * (uses-(max-uses)) = 2");
        assert_eq!(t.restocks_today, 0, "daily counter reset");
        // A fresh trader first checked on a later day gets
        // no catch-up: never-checked is not day -infinity.
        let mut fresh = TraderState::default();
        fresh.offers.push(TradeOffer::new(1, "minecraft:wheat", 20,
                                          "minecraft:emerald", 1, 2, 10));
        assert!(fresh.execute(0, 4).is_some());
        assert!(fresh.should_restock(1_000, 5));
        assert_eq!(fresh.offers[0].demand, 0, "no missed catch-up");
        assert_eq!(fresh.check_day, 5);
    }

    #[test]
    fn item_sense_sensor_box_and_first_tie() {
        // Horizon `villager_item_sense`: bounds inflated
        // 32/16/32 AND squared distance < 32^2, strict
        // improvement only (first equidistant drop wins).
        // The fallback used a plain 32 sphere + `min_by`
        // (last tie), so it sensed drops far overhead and
        // picked the opposite equidistant drop.
        let a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        world.villagers.push(VillagerActor::new(
            1, [0, 64, 0], Profession::Librarian));
        let bread = |pos: [f64; 3]| DroppedItem {
            item: "minecraft:bread", count: 1, pos };
        // 31 overhead: inside the 32 sphere (31^2 < 32^2),
        // outside the +-16 vertical sensor box.
        world.dropped.push(bread([0.5, 95.5, 0.5]));
        assert_eq!(a.item_sense(&world, 1), None);
        // The box is the villager's bounds (feet y=64,
        // height 1.95) inflated 16, intersected with the
        // drop's 0.25 bounds — not a +-16 slab around the
        // block centre (64.5). So 16.5 below the centre
        // (y=48, top 48.25 > box floor 48) and 17.5 above
        // the feet (y=81.5 < box ceiling 81.95) are both
        // sensed; the old slab missed both.
        world.dropped[0] = bread([0.5, 48.0, 0.5]);
        assert_eq!(a.item_sense(&world, 1),
                   Some([0.5, 48.0, 0.5]));
        world.dropped[0] = bread([0.5, 81.5, 0.5]);
        assert_eq!(a.item_sense(&world, 1),
                   Some([0.5, 81.5, 0.5]));
        // Strict edges: a drop whose top exactly touches
        // the box floor (47.75 + 0.25 = 48) does not
        // intersect, and neither does one at/above the
        // ceiling.
        world.dropped[0] = bread([0.5, 47.75, 0.5]);
        assert_eq!(a.item_sense(&world, 1), None);
        world.dropped[0] = bread([0.5, 47.5, 0.5]);
        assert_eq!(a.item_sense(&world, 1), None);
        world.dropped[0] = bread([0.5, 81.96, 0.5]);
        assert_eq!(a.item_sense(&world, 1), None);
        world.dropped[0] = bread([0.5, 80.5, 0.5]);
        assert_eq!(a.item_sense(&world, 1),
                   Some([0.5, 80.5, 0.5]));
        // Horizontal boundary stays the sphere: 31 away
        // sensed, exactly 32 not (strict <).
        world.dropped[0] = bread([31.5, 64.5, 0.5]);
        assert_eq!(a.item_sense(&world, 1),
                   Some([31.5, 64.5, 0.5]));
        world.dropped[0] = bread([32.5, 64.5, 0.5]);
        assert_eq!(a.item_sense(&world, 1), None);
        // Equidistant pair: first in scan order wins, in
        // either order (Horizon's `d >= best` skip).
        world.dropped = vec![bread([2.5, 64.5, 0.5]),
                             bread([-1.5, 64.5, 0.5])];
        assert_eq!(a.item_sense(&world, 1),
                   Some([2.5, 64.5, 0.5]));
        world.dropped.reverse();
        assert_eq!(a.item_sense(&world, 1),
                   Some([-1.5, 64.5, 0.5]));
        // A nearer drop still beats an earlier farther one.
        world.dropped.push(bread([0.5, 64.5, 0.5]));
        assert_eq!(a.item_sense(&world, 1),
                   Some([0.5, 64.5, 0.5]));
        // Distance is from the feet (y=64), not the block
        // centre (64.5): the side drop is 2 away (d2=4),
        // the overhead one 2.5 (d2=6.25); measured from
        // the centre the overhead drop (d2=4) would have
        // beaten the side one (d2=4.25).
        world.dropped = vec![bread([0.5, 66.5, 0.5]),
                             bread([2.5, 64.0, 0.5])];
        assert_eq!(a.item_sense(&world, 1),
                   Some([2.5, 64.0, 0.5]));
        // Corrupt positions are never sensed.
        world.dropped = vec![bread([f64::NAN, 64.5, 0.5]),
                             bread([0.5, f64::INFINITY, 0.5])];
        assert_eq!(a.item_sense(&world, 1), None);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_lane_wave7 {
    use super::*;
    const P: Uuid = [1, 2, 3, 4];
    const Q: Uuid = [5, 6, 7, 8];

    #[test]
    fn reputation_tick_duplicate_and_phantom_rows_once() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        // Id 1 duplicated, both rows queue P (one hurt, two
        // rows) and the duplicate also queues Q (a distinct
        // hurt); id 0 phantom queues P; id 2 queues P.
        for (id, queue) in [(1, vec![P]), (1, vec![P, Q]),
                            (0, vec![P]), (2, vec![P])] {
            let mut v = VillagerActor::new(
                id, [0, 64, 0], Profession::Farmer);
            v.pending_hurt_by = queue;
            world.villagers.push(v);
        }
        assert_eq!(a.reputation_tick(&mut world), 3,
                   "(1,P), (1,Q), (2,P) — not 5");
        // Gossip lands on the first row of id 1 (the row
        // `world.get`/`reputation_of` reads), for both
        // attackers; the duplicate and phantom rows get none.
        assert!(a.reputation_of(&world, 1, P) < 0);
        assert!(a.reputation_of(&world, 1, Q) < 0);
        assert_eq!(world.villagers[1].gossips.reputation(P), 0);
        assert_eq!(world.villagers[2].gossips.reputation(P), 0);
        assert!(a.reputation_of(&world, 2, P) < 0);
        // Every queue drained: nothing fires again next tick.
        assert!(world.villagers.iter()
            .all(|v| v.pending_hurt_by.is_empty()));
        assert_eq!(a.reputation_tick(&mut world), 0);
    }

    #[test]
    fn pickups_phantom_and_duplicate_rows_never_take() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        // Awake phantom id 0 and an awake duplicate of the
        // sleeping id 1, all standing on the drop: nobody
        // may take it (one villager, one inventory).
        world.villagers.push(VillagerActor::new(
            0, [0, 64, 0], Profession::Farmer));
        let mut sleeper = VillagerActor::new(
            1, [0, 64, 0], Profession::Farmer);
        sleeper.sleeping = true;
        world.villagers.push(sleeper);
        world.villagers.push(VillagerActor::new(
            1, [0, 64, 0], Profession::Farmer));
        world.dropped.push(DroppedItem {
            item: "minecraft:bread", count: 4,
            pos: [0.5, 64.5, 0.5] });
        assert_eq!(a.pickups(&mut world), 0);
        assert_eq!(world.dropped.len(), 1);
        // Wake the real (first) row: it takes, the phantom
        // and duplicate inventories stay empty.
        world.villagers[1].sleeping = false;
        assert_eq!(a.pickups(&mut world), 1);
        assert_eq!(world.villagers[1].count_item("minecraft:bread"), 4);
        assert_eq!(world.villagers[0].count_item("minecraft:bread"), 0);
        assert_eq!(world.villagers[2].count_item("minecraft:bread"), 0);
        assert!(world.dropped.is_empty());
    }

    #[test]
    fn throw_velocity_huge_finite_endpoints_not_nan() {
        let a = BedrockVillagerAdapter;
        // Opposite huge endpoints: the naive delta is inf
        // and inf/inf was a NaN velocity, despite both
        // endpoints passing the finite sanitation.
        let t = a.throw_item([-1e308, 0.0, 0.0], 1.62,
                             [1e308, 0.0, 0.0],
                             "minecraft:bread", 200);
        assert!(t.velocity.iter().all(|x| x.is_finite()));
        assert!((t.velocity[0] - 0.3).abs() < 1e-12);
        assert_eq!(t.velocity[1], 0.0);
        assert_eq!(t.count, 64, "one stack, like take_half_stack");
        // Diagonal huge-to-huge keeps its direction.
        let t = a.throw_item([1e308, 1e308, 0.0], 1.62,
                             [-1e308, -1e308, 0.0],
                             "minecraft:bread", 1);
        let diag = -0.3 / 2.0f64.sqrt();
        assert!((t.velocity[0] - diag).abs() < 1e-12);
        assert!((t.velocity[1] - diag).abs() < 1e-12);
        // Ordinary throws are unchanged; same point is zero.
        let t = a.throw_item([0.0, 64.0, 0.0], 65.62,
                             [3.0, 64.0, 4.0],
                             "minecraft:bread", 1);
        assert!((t.velocity[0] - 0.18).abs() < 1e-12);
        assert!((t.velocity[2] - 0.24).abs() < 1e-12);
        let t = a.throw_item([1.0, 64.0, 1.0], 65.62,
                             [1.0, 64.0, 1.0],
                             "minecraft:bread", 1);
        assert_eq!(t.velocity, [0.0; 3]);
    }

    #[test]
    fn hero_gift_throw_velocity_huge_positions_not_nan() {
        // Both feet saturate to block x = i32::MAX, so the
        // close test passes while the feet are ~2e307 apart;
        // the naive delta/length gave inf/inf velocity.
        let mut registry = HeroGiftRegistry::new();
        registry.load(&[(10, 0, None, false)]);
        let villager = HeroGiftVillager {
            runtime_id: 10, profession_id: "minecraft:farmer",
            baby: false, position: [1e308, 64.0, 0.5],
            eye_height: 1.62, dimension: 0, alive: true };
        let hero = [HeroGiftPlayer {
            runtime_id: 2, position: [8e307, 64.0, 0.5],
            dimension: 0, hero_level: 1, visible: true,
            spectator: false }];
        let rolls = HeroGiftRolls::default();
        let _ = registry.tick_one(0, &villager, &hero, rolls);
        match registry.tick_one(21, &villager, &hero, rolls) {
            HeroGiftRuntimeAction::Throw { velocity, .. } => {
                assert!(velocity.iter().all(|x| x.is_finite()));
                assert!((velocity[0]
                    + HERO_GIFT_THROW_SPEED).abs() < 1e-12);
                assert_eq!(velocity[1], 0.0);
            }
            other => panic!("expected throw, got {other:?}"),
        }
    }

    #[test]
    fn meet_phantom_id_zero_neither_gossips_nor_takes() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        // Phantom farmer id 0 and real farmer id 1, both with
        // excess bread; the real villager also holds gossip.
        let mut phantom = VillagerActor::new(
            0, [0, 64, 0], Profession::Farmer);
        assert_eq!(phantom.add_item("minecraft:bread", 64), 0);
        world.villagers.push(phantom);
        let mut real = VillagerActor::new(
            1, [1, 64, 0], Profession::Farmer);
        assert_eq!(real.add_item("minecraft:bread", 64), 0);
        real.gossips.add_event(P, ReputationEvent::VillagerHurt);
        world.villagers.push(real);
        // Neither direction: no gossip taken in, no half-stack
        // thrown, and the real villager's gossip gate is not
        // stamped shut by a phantom meeting.
        assert_eq!(a.meet(&mut world, 0, 1), 0);
        assert_eq!(a.meet(&mut world, 1, 0), 0);
        assert!(world.dropped.is_empty());
        assert_eq!(world.villagers[0].count_item("minecraft:bread"),
                   64);
        assert_eq!(world.villagers[1].count_item("minecraft:bread"),
                   64);
        assert_eq!(world.villagers[0].gossips.reputation(P), 0);
        assert_eq!(world.villagers[1].last_gossip_time, -1200);
        // A real pair still meets normally afterwards.
        world.villagers.push(VillagerActor::new(
            2, [2, 64, 0], Profession::Librarian));
        assert!(a.meet(&mut world, 2, 1) >= 1);
        assert_eq!(world.villagers[1].last_gossip_time, 0);
    }

    #[test]
    fn raid_horn_subnormal_distance_stays_finite() {
        // Player a subnormal hair off centre: `13.0 / dist`
        // was inf and the horn position infinite. The scaled
        // step still lands 13 blocks toward the centre.
        let hair = f64::MIN_POSITIVE / 2.0;
        let horn = raid_horn_at([hair, 64.0, 0.0],
                                [0, 64, 0], false)
            .expect("inside 64, horn sounds");
        assert!(horn.iter().all(|c| c.is_finite()), "{horn:?}");
        assert!((horn[0] + 13.0).abs() < 1e-9, "{horn:?}");
        assert_eq!(horn[1], 64.0);
        assert_eq!(horn[2], 0.0);
        // Normal geometry unchanged: 26 out, horn 13 in.
        assert_eq!(raid_horn_at([26.0, 64.0, 0.0],
                                [0, 64, 0], false),
                   Some([13.0, 64.0, 0.0]));
    }

    #[test]
    fn fallback_phantom_id_zero_never_acts() {
        // Id 0 is never a villager (direct path rejects it in
        // `horizon_villager_id`): a phantom farmer row must
        // not birth, trade, work, sense, or read reputation
        // through the fallback adapter either.
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        world.poi.register([4, 64, 5], PoiType::Home).discard();
        world.poi.register([2, 64, 0], PoiType::Farmer)
            .discard();
        let mut phantom = VillagerActor::new(
            0, [0, 64, 0], Profession::Farmer);
        assert_eq!(phantom.add_item("minecraft:bone_meal", 1), 0);
        assert_eq!(phantom.add_item("minecraft:wheat", 9), 0);
        phantom.trader.offers.push(TradeOffer::new(
            1, "minecraft:emerald", 1, "minecraft:bread", 1,
            12, 1));
        phantom.gossips.add_event(
            P, ReputationEvent::VillagerHurt);
        world.villagers.push(phantom);
        world.villagers.push(VillagerActor::new(
            1, [1, 64, 0], Profession::Farmer));
        world.dropped.push(DroppedItem {
            item: "minecraft:bread", count: 1,
            pos: [0.5, 64.0, 0.5] });

        assert_eq!(a.birth(&mut world, 0, 1, None), None);
        assert_eq!(a.birth(&mut world, 1, 0, None), None);
        assert_eq!(world.villagers.len(), 2, "no phantom baby");
        assert!(world.poi.holders([4, 64, 5]).is_empty(),
                "bed not claimed by a phantom birth");
        assert!(!a.bonemeal(&mut world, 0, [2, 64, 2]));
        assert_eq!(a.make_bread(&mut world, 0), 0);
        assert!(!a.work_at_composter(&mut world, 0, [2, 64, 0]));
        assert_eq!(a.execute_trade(
            &mut world, 0, 0, P, HeroDiscount::default(), 4), None);
        assert_eq!(a.item_sense(&world, 0), None);
        assert!(!a.golem_check(&mut world, 0, 1));
        assert!(!a.restock(&mut world, 0));
        a.trade_pending(&mut world, 0, P);
        assert_eq!(a.reputation_of(&world, 0, P), 0);
        let phantom = &world.villagers[0];
        assert_eq!(phantom.count_item("minecraft:bone_meal"), 1);
        assert_eq!(phantom.count_item("minecraft:wheat"), 9);
        assert_eq!(phantom.trader.offers[0].uses, 0);
        assert_eq!(phantom.last_traded_player, None);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_lane_wave8 {
    use super::*;
    const P: Uuid = [1, 2, 3, 4];

    #[test]
    fn kick_out_of_bed_phantom_and_duplicate_never_absorb() {
        let mut a = BedrockVillagerAdapter;
        let head = [0, 64, 5];
        let sleeper = |id: u64| {
            let mut v = VillagerActor::new(
                id, [0, 64, 0], Profession::Farmer);
            v.bed = Some(head);
            v.sleeping = true;
            v
        };
        // Phantom id 0 sleeping in the bed first, real
        // id 1 behind it: the kick wakes the real villager,
        // not nobody-reported-as-success.
        let mut world = VillagerWorld::default();
        world.villagers.push(sleeper(0));
        world.villagers.push(sleeper(1));
        assert!(a.kick_out_of_bed(&mut world, head));
        assert!(world.villagers[0].sleeping,
                "phantom row untouched");
        assert!(!world.villagers[1].sleeping);
        // Only a phantom in the bed: nobody to kick.
        let mut world = VillagerWorld::default();
        world.villagers.push(sleeper(0));
        assert!(!a.kick_out_of_bed(&mut world, head));
        assert!(world.villagers[0].sleeping);
        // Duplicate: id 2's first row is awake, its
        // duplicate sleeps in the bed, id 3 really sleeps
        // there. The first row is the villager (as in
        // `pickups`), so the kick reaches id 3 and the
        // duplicate row is not woken in its place.
        let mut world = VillagerWorld::default();
        let mut awake = sleeper(2);
        awake.sleeping = false;
        world.villagers.push(awake);
        world.villagers.push(sleeper(2));
        world.villagers.push(sleeper(3));
        assert!(a.kick_out_of_bed(&mut world, head));
        assert!(world.villagers[1].sleeping,
                "duplicate row untouched");
        assert!(!world.villagers[2].sleeping);
        // Nobody left sleeping in that bed (first rows).
        assert!(!a.kick_out_of_bed(&mut world, head));
    }

    #[test]
    fn murdered_witness_gossip_visible_to_reputation_of() {
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        // Id 1: first row far away, duplicate in radius.
        // Id 0 phantom in radius; id 2 plainly in radius.
        for (id, pos) in [(1, [100, 64, 0]), (1, [1, 64, 0]),
                          (0, [1, 64, 0]), (2, [2, 64, 0])] {
            world.villagers.push(VillagerActor::new(
                id, pos, Profession::Farmer));
        }
        assert_eq!(a.murdered(&mut world, [0, 64, 0], P, 16), 2);
        // The counted witness id 1 actually reads as
        // major-negative through the price-facing read;
        // before, its gossip sat on the duplicate row and
        // `reputation_of` returned 0 for a counted witness.
        assert!(a.reputation_of(&world, 1, P) < 0);
        assert!(a.reputation_of(&world, 2, P) < 0);
        assert_eq!(world.villagers[1].gossips.reputation(P), 0,
                   "duplicate row takes no gossip");
        assert_eq!(world.villagers[2].gossips.reputation(P), 0,
                   "phantom row takes no gossip");
        // A second murder stacks once more per witness,
        // still on the first rows only.
        let before = a.reputation_of(&world, 1, P);
        assert_eq!(a.murdered(&mut world, [0, 64, 0], P, 16), 2);
        assert!(a.reputation_of(&world, 1, P) < before);
        assert_eq!(world.villagers[1].gossips.reputation(P), 0);
    }

    #[test]
    fn hero_gift_nearest_hero_invalid_villager_row_none() {
        let hero = [HeroGiftPlayer {
            runtime_id: 2, position: [1.5, 64.0, 0.5],
            dimension: 0, hero_level: 1, visible: true,
            spectator: false }];
        let row = |runtime_id: i64,
                   profession_id: &'static str,
                   alive: bool| HeroGiftVillager {
            runtime_id, profession_id, baby: false,
            position: [0.5, 64.0, 0.5], eye_height: 1.62,
            dimension: 0, alive };
        // Phantom / negative id, dead, wandering trader and
        // foreign profession rows have no hero, however
        // close and heroic the player is — the invalid-row
        // rule `tick_one` already applies.
        for villager in [row(0, "minecraft:farmer", true),
                         row(-1, "minecraft:farmer", true),
                         row(10, "minecraft:farmer", false),
                         row(10, "wandering_trader", true),
                         row(10, "other:farmer", true)] {
            assert_eq!(hero_gift_nearest_hero(&villager, &hero),
                       None, "{villager:?}");
        }
        // A valid row still finds the same hero.
        let villager = row(10, "minecraft:farmer", true);
        assert_eq!(hero_gift_nearest_hero(&villager, &hero)
            .map(|p| p.runtime_id), Some(2));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_lane_wave9 {
    use super::*;

    fn trader(id: i64) -> TraderDrinkRow<'static> {
        // Dark + visible + empty hand: starts the potion.
        TraderDrinkRow {
            runtime_id: id, kind_id: "wandering_trader",
            alive: true, fixed_time: false, daylight: false,
            invisible: false, held_drink_present: false }
    }
    fn holding(mut row: TraderDrinkRow<'static>)
        -> TraderDrinkRow<'static>
    {
        row.held_drink_present = true;
        row
    }

    #[test]
    fn trader_drink_registry_duplicate_row_ticks_once() {
        let mut registry = TraderDrinkRegistry::new();
        // Same trader twice in one tick_all: first row
        // starts the drink, the duplicate idles and does
        // not advance it (bare per-caller state ticked
        // twice here, finishing in half the time).
        let actions = registry.tick_all(&[trader(7), trader(7)]);
        assert_eq!(actions[0],
            TraderDrinkRuntimeAction::Start {
                trader_id: 7,
                drink: TraderDrink::InvisibilityPotion,
                held_item: "minecraft:potion",
                potion_contents: Some("minecraft:invisibility"),
                consume_sound:
                    "entity.wandering_trader.drink_potion" });
        assert_eq!(actions[1],
            TraderDrinkRuntimeAction::Idle { trader_id: 7 });
        assert_eq!(registry.state(7).and_then(|s| s.elapsed()),
                   Some(0), "duplicate did not advance elapsed");
        // Exactly one Finish after the full use, bundled
        // with its effect and finish sound.
        let mut finishes = 0;
        for _ in 0..TRADER_DRINK_TICKS {
            if let TraderDrinkRuntimeAction::Finish {
                trader_id, drink, effect, finish_sound } =
                registry.tick_one(&holding(trader(7)))
            {
                finishes += 1;
                assert_eq!(trader_id, 7);
                assert_eq!(drink,
                           TraderDrink::InvisibilityPotion);
                assert_eq!(effect,
                    TraderDrinkEffect::ApplyInvisibility {
                        ticks: TRADER_INVISIBILITY_TICKS,
                        amplifier: 0 });
                assert_eq!(finish_sound,
                    "entity.wandering_trader.disappeared");
            }
        }
        assert_eq!(finishes, 1);
        assert_eq!(registry.state(7).map(|s| s.active()),
                   Some(None));
    }

    #[test]
    fn trader_drink_registry_phantom_dead_wrong_kind_never_drink() {
        let mut registry = TraderDrinkRegistry::new();
        let mut dead = trader(10);
        dead.alive = false;
        let mut villager = trader(11);
        villager.kind_id = "villager";
        let mut foreign = trader(12);
        foreign.kind_id = "other:wandering_trader";
        let mut llama = trader(13);
        llama.kind_id = "trader_llama";
        for row in [trader(0), trader(-1), dead, villager,
                    foreign, llama] {
            assert_eq!(registry.tick_one(&row),
                TraderDrinkRuntimeAction::Idle {
                    trader_id: row.runtime_id },
                "{row:?}");
        }
        assert!(registry.is_empty(),
                "invalid rows never create state");
        // The namespaced id is the same trader and drinks.
        let mut named = trader(14);
        named.kind_id = "minecraft:wandering_trader";
        assert!(matches!(registry.tick_one(&named),
            TraderDrinkRuntimeAction::Start { .. }));
        // Dying mid-drink drops the state silently: no
        // finish, no effect, no resurrection next tick
        // under a still-dead row.
        let mut corpse = holding(trader(14));
        corpse.alive = false;
        assert_eq!(registry.tick_one(&corpse),
            TraderDrinkRuntimeAction::Idle { trader_id: 14 });
        assert!(registry.state(14).is_none());
        assert!(registry.is_empty());
    }

    #[test]
    fn trader_drink_registry_held_item_loss_cancels_no_effect() {
        let mut registry = TraderDrinkRegistry::new();
        assert!(matches!(registry.tick_one(&trader(7)),
            TraderDrinkRuntimeAction::Start { .. }));
        let _ = registry.tick_one(&holding(trader(7)));
        // Hand emptied mid-drink: Cancelled, no effect,
        // and the goal may restart at once (still dark).
        assert_eq!(registry.tick_one(&trader(7)),
            TraderDrinkRuntimeAction::Cancelled {
                trader_id: 7,
                drink: TraderDrink::InvisibilityPotion,
                finish_sound:
                    "entity.wandering_trader.disappeared" });
        assert_eq!(registry.state(7).map(|s| s.active()),
                   Some(None));
        assert!(matches!(registry.tick_one(&trader(7)),
            TraderDrinkRuntimeAction::Start { .. }),
            "restart after cancel, no hidden cooldown");
        // External cancel (goal pre-empted) bundles the
        // same action; unknown / idle traders cancel to
        // None and create no state.
        assert!(matches!(registry.cancel(7),
            Some(TraderDrinkRuntimeAction::Cancelled { .. })));
        assert_eq!(registry.cancel(7), None, "already idle");
        assert_eq!(registry.cancel(99), None);
        assert!(registry.state(99).is_none());
        // Bright + invisible through the registry: milk
        // start bundles the bucket, no potion contents.
        let mut morning = trader(8);
        morning.daylight = true;
        morning.invisible = true;
        assert_eq!(registry.tick_one(&morning),
            TraderDrinkRuntimeAction::Start {
                trader_id: 8, drink: TraderDrink::Milk,
                held_item: "minecraft:milk_bucket",
                potion_contents: None,
                consume_sound:
                    "entity.wandering_trader.drink_milk" });
    }

    #[test]
    fn trader_drink_registry_save_load_prune_sanitised() {
        let mut registry = TraderDrinkRegistry::new();
        let _ = registry.tick_one(&trader(7));
        let _ = registry.tick_one(&holding(trader(7)));
        let _ = registry.tick_one(&holding(trader(7)));
        // Mid-drink snapshot resumes at the same elapsed.
        let saved = registry.save();
        assert_eq!(saved, vec![(7, 1, 2)]);
        let mut restored = TraderDrinkRegistry::new();
        restored.load(&saved);
        assert_eq!(restored.save(), saved);
        assert_eq!(restored.state(7).and_then(|s| s.elapsed()),
                   Some(2));
        // Corrupt rows: phantom id skipped, unknown code
        // idle, past-finish elapsed clamps to finish on
        // the NEXT tick (not at load), negative to zero,
        // later duplicate wins.
        restored.load(&[(0, 1, 5), (8, 99, 5),
                         (9, 2, i32::MAX), (10, 1, -5),
                         (10, 2, 3)]);
        assert!(restored.state(0).is_none());
        assert_eq!(restored.state(8).map(|s| s.active()),
                   Some(None), "unknown code invents no drink");
        assert_eq!(restored.state(9).and_then(|s| s.elapsed()),
                   Some(TRADER_DRINK_TICKS - 1));
        assert_eq!(restored.state(10).map(|s| s.active()),
                   Some(Some(TraderDrink::Milk)),
                   "later duplicate wins");
        let mut milk = holding(trader(9));
        milk.daylight = true;
        milk.invisible = true;
        assert!(matches!(restored.tick_one(&milk),
            TraderDrinkRuntimeAction::Finish {
                effect: TraderDrinkEffect::ClearAllEffects,
                .. }),
            "clamped corrupt drink finishes next tick");
        // tick_all prunes absent traders; remove reports.
        let actions = restored.tick_all(&[holding(trader(7))]);
        assert_eq!(actions.len(), 1);
        assert_eq!(restored.len(), 1);
        assert!(restored.remove(7));
        assert!(!restored.remove(7));
        assert!(restored.is_empty());
        // Bare state round-trip agrees with the registry.
        let mut bare = TraderDrinkState::new();
        let _ = bare.tick(false, true, true);
        assert_eq!(TraderDrinkState::from_save(bare.to_save()),
                   bare);
        assert_eq!(TraderDrinkState::from_save((0, 31)),
                   TraderDrinkState::new());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_lane_wave10 {
    use super::*;

    fn manager_with(pos: BlockPos, kind: PoiType,
                    holders: Vec<u64>) -> PoiManager {
        let mut m = PoiManager::new();
        m.register(pos, kind).discard();
        m.records.get_mut(&pos).unwrap().holders = holders;
        m
    }

    #[test]
    fn poi_phantom_holder_never_blocks_or_counts() {
        // A restored bed held only by holder 0: nobody
        // real claims it, so it makes no village, counts
        // for no golem, and stays claimable — before, the
        // raw row filled its one ticket forever.
        let bed = [0, 64, 0];
        let mut m = manager_with(bed, PoiType::Home, vec![0]);
        assert!(!m.is_village(bed));
        assert_eq!(m.claimed_count(PoiType::Home), 0);
        assert_eq!(m.claimed_count_near(PoiType::Home, bed, 64), 0);
        assert_eq!(m.nearest_free(bed, PoiType::Home, 48),
                   Some(bed));
        assert_eq!(m.free_home_beds(bed, 48), vec![bed]);
        assert!(m.claim(bed, 7), "real villager takes the bed");
        assert_eq!(m.holders(bed), &[7],
                   "claim sanitised the phantom row");
        assert!(m.is_village(bed));
        assert_eq!(m.claimed_count(PoiType::Home), 1);
        // Phantom + duplicate rows on a bell eat no extra
        // tickets: one real holder of 32.
        let bell = [2, 64, 0];
        let m = manager_with(bell, PoiType::Meeting,
                             vec![0, 7, 7]);
        let rec = m.get(bell).unwrap();
        assert_eq!(rec.free_tickets(), 31);
        assert_eq!(m.claimed_count(PoiType::Meeting), 1);
    }

    #[test]
    fn poi_duplicate_rows_never_fill_a_bell() {
        // 32 copies of one villager filled the bell cap
        // under raw counting; it is one ticket, and the
        // next claim self-heals the record.
        let bell = [0, 64, 0];
        let mut m = manager_with(bell, PoiType::Meeting,
                                 vec![7; 32]);
        assert!(m.get(bell).unwrap().has_free_ticket());
        assert!(m.claim(bell, 8));
        assert_eq!(m.holders(bell), &[7, 8]);
        // Re-claiming an already-held ticket still reads
        // as held, exactly once in the rows.
        assert!(m.claim(bell, 7));
        assert_eq!(m.holders(bell), &[7, 8]);
        assert_eq!(m.claimed_count(PoiType::Meeting), 2);
    }

    #[test]
    fn poi_golem_needs_three_villagers_not_three_rows() {
        // One villager restored onto three beds plus a
        // bell passed both golem gates under raw sums.
        let mut m = PoiManager::new();
        m.register([1, 64, 0], PoiType::Meeting).discard();
        for x in [0, 2, 4] {
            m.register([x, 64, 0], PoiType::Home).discard();
            m.records.get_mut(&[x, 64, 0]).unwrap()
                .holders = vec![7, 7];
        }
        assert_eq!(m.claimed_count(PoiType::Home), 1);
        assert_eq!(m.claimed_count_near(
            PoiType::Home, [0, 64, 0], 64), 1);
        assert!(!m.golem_summon_ready([0, 64, 0]));
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        world.poi = m.clone();
        world.villagers.push(VillagerActor::new(
            7, [0, 64, 0], Profession::Farmer));
        assert!(!a.golem_check(&mut world, 7, 3));
        assert!(a.golem_check(&mut world, 7, 1));
        // Three distinct villagers on the same beds do
        // ready the golem, through both gates.
        for (x, id) in [(0, 7), (2, 8), (4, 9)] {
            m.records.get_mut(&[x, 64, 0]).unwrap()
                .holders = vec![id];
        }
        assert_eq!(m.claimed_count_near(
            PoiType::Home, [0, 64, 0], 64), 3);
        assert!(m.golem_summon_ready([0, 64, 0]));
        world.poi = m;
        assert!(a.golem_check(&mut world, 7, 3));
    }

    #[test]
    fn poi_eviction_and_phantom_reads_sanitised() {
        let bed = [0, 64, 0];
        let mut m = manager_with(bed, PoiType::Home,
                                 vec![0, 7, 7, 8]);
        // Phantom reads claim nothing, however many rows.
        assert!(m.claims_of(0).is_empty());
        assert_eq!(m.claimed_by(0, PoiType::Home), None);
        assert_eq!(m.claims_of(7), vec![(bed, PoiType::Home)]);
        // Eviction reports each real holder once, never
        // the phantom the server resolver would log as a
        // caller bug; kind change evicts the same way.
        let evicted = m.register(bed, PoiType::Farmer);
        assert_eq!(evicted.holders(), &[7, 8]);
        m.records.get_mut(&bed).unwrap().holders =
            vec![0, 9, 9];
        assert_eq!(m.remove(bed).into_holders(), vec![9]);
        // `release_all(0)` stays the explicit phantom
        // cleanup: it frees the bed it reports.
        let mut m = manager_with(bed, PoiType::Home, vec![0]);
        let released = m.release_all(0);
        assert_eq!(released.released(), &[(bed, PoiType::Home)]);
        assert!(m.holders(bed).is_empty());
        assert!(m.claim(bed, 7));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_lane_wave11 {
    use super::*;

    #[test]
    fn raid_negative_wave_count_spawns_wave_one_not_minus_four() {
        // Restored counters: negative spawned + elapsed
        // cooldown returned Some(-4) before.
        let mut r = Raid::new([0, 64, 0], 2, 7);
        r.groups_spawned = -5;
        r.cooldown_ticks = -10;
        r.ticks_active = -999;
        assert!(!r.has_first_wave_spawned());
        assert!(r.has_more_waves());
        assert_eq!(r.tick(0, true), Some(1));
        assert_eq!(r.groups_spawned, 1);
        assert_eq!(r.ticks_active, 1);
    }

    #[test]
    fn raid_huge_wave_count_caps_at_hard_seven_and_can_win() {
        let mut r = Raid::new([0, 64, 0], 3, 7);
        r.num_groups = i32::MAX;
        r.groups_spawned = i32::MAX;
        r.started = false; // lost on restore
        assert!(r.is_final_wave());
        assert!(!r.has_more_waves());
        assert_eq!(r.tick(0, true), None);
        assert_eq!(r.num_groups, 7);
        assert_eq!(r.groups_spawned, 7);
        assert_eq!(r.status, RaidStatus::Victory,
                   "restored final wave cleared = victory");
        // Negative total is peaceful/stopped, never waves.
        let mut p = Raid::new([0, 64, 0], 2, 7);
        p.num_groups = -3;
        p.groups_spawned = 2;
        assert!(!p.is_final_wave());
        assert_eq!(p.tick(0, true), None);
        assert_eq!(p.status, RaidStatus::Stopped);
        assert_eq!(p.groups_spawned, 0);
    }

    #[test]
    fn raid_phantom_hero_killer_and_leader_never_recorded() {
        let mut r = Raid::new([0, 64, 0], 2, 7);
        r.add_hero([0; 4]);
        r.record_raider_kill([0; 4]);
        r.record_raider_kill([1, 2, 3, 4]);
        r.set_leader(1, 0);
        r.set_leader(0, 9);
        r.set_leader(8, 9);
        r.set_leader(2, 9);
        assert_eq!(r.heroes(), &[[1, 2, 3, 4]]);
        assert_eq!(r.killers(), &[[1, 2, 3, 4]]);
        assert_eq!(r.leader(1), None);
        assert_eq!(r.leader(0), None);
        assert_eq!(r.leader(8), None);
        assert_eq!(r.leader(2), Some(9));
        r.status = RaidStatus::Victory;
        let plan = r.victory_plan().unwrap();
        assert_eq!(plan.killers, vec![[1, 2, 3, 4]]);
    }

    #[test]
    fn raid_compose_wave_clamps_wave_for_table_and_rider() {
        // Wave 99 composes exactly wave 7 (evoker rider on
        // the first ravager), wave -2 exactly wave 1; same
        // seed, so the rolls must match too.
        let mut a = Raid::new([0, 64, 0], 3, 42);
        let mut b = Raid::new([0, 64, 0], 3, 42);
        assert_eq!(a.compose_wave(99, 3, false),
                   b.compose_wave(7, 3, false));
        let mut a = Raid::new([0, 64, 0], 3, 42);
        let mut b = Raid::new([0, 64, 0], 3, 42);
        assert_eq!(a.compose_wave(-2, 3, false),
                   b.compose_wave(1, 3, false));
    }

    #[test]
    fn hero_gift_nearest_orders_huge_finite_positions() {
        // Corrupt/restored positions ~1e200 apart: squared
        // distance overflowed to `inf` for every player, so
        // the lowest runtime id won the tie instead of the
        // nearest visible player — a nearer non-hero must
        // still block the gift, and a nearer hero must win
        // over a farther hero with a lower id.
        let villager = HeroGiftVillager {
            runtime_id: 10, profession_id: "minecraft:farmer",
            baby: false, position: [0.0, 64.0, 0.0],
            eye_height: 1.62, dimension: 0, alive: true };
        let player = |runtime_id: i64, x: f64, hero_level: i32| {
            HeroGiftPlayer {
                runtime_id, position: [x, 64.0, 0.0],
                dimension: 0, hero_level, visible: true,
                spectator: false }
        };
        // Farther hero has the lower id; nearer hero wins.
        let players = [player(2, 3.0e200, 1),
                       player(3, 1.0e200, 1)];
        assert_eq!(hero_gift_nearest_hero(&villager, &players)
            .map(|p| p.runtime_id), Some(3));
        // Nearer visible non-hero blocks the farther hero.
        let players = [player(2, 3.0e200, 1),
                       player(3, 1.0e200, 0)];
        assert_eq!(hero_gift_nearest_hero(&villager, &players),
                   None);
        // Opposite extremes: the raw subtraction itself
        // overflowed to `inf` for BOTH players
        // (`1.0e308 - -1.7e308`), tying them so the
        // farther hero's lower id won. The nearer
        // non-hero must block, and the nearer hero win.
        let villager = HeroGiftVillager {
            position: [-1.7e308, 64.0, 0.0], ..villager };
        let players = [player(2, 1.7e308, 1),
                       player(3, 1.0e308, 0)];
        assert_eq!(hero_gift_nearest_hero(&villager, &players),
                   None);
        let players = [player(2, 1.7e308, 1),
                       player(3, 1.0e308, 1)];
        assert_eq!(hero_gift_nearest_hero(&villager, &players)
            .map(|p| p.runtime_id), Some(3));
        // Ordinary distances unchanged: exact tie still
        // goes to the lowest runtime id.
        let villager = HeroGiftVillager {
            position: [0.0, 64.0, 0.0], ..villager };
        let players = [player(3, 5.0, 1), player(2, -5.0, 1)];
        assert_eq!(hero_gift_nearest_hero(&villager, &players)
            .map(|p| p.runtime_id), Some(2));
    }

    #[test]
    fn restock_linked_bed_reads_registry_not_bed_cache() {
        // BH121 linked bed is the Home ticket actually held:
        // a cached `bed` with no ticket must not restock,
        // and a held ticket with a missing cache must —
        // before, the second villager could never restock.
        let mut a = BedrockVillagerAdapter;
        let mut world = VillagerWorld::default();
        let _ = world.poi.register_block(
            [0, 64, 5], "minecraft:bed", true);
        let mut farmer = VillagerActor::new(
            1, [1, 64, 1], Profession::Farmer);
        farmer.bed = Some([0, 64, 5]); // cache only, no ticket
        farmer.trader.offers.push(TradeOffer::new(
            1, "minecraft:wheat", 20, "minecraft:emerald",
            1, 16, 2));
        farmer.trader.offers[0].uses = 1;
        world.villagers.push(farmer);
        world.game_time = 1000;
        world.day = 1;
        assert!(!a.restock(&mut world, 1),
                "stale bed cache alone is not a linked bed");
        assert_eq!(world.villagers[0].trader.offers[0].uses, 1,
                   "refused restock clears nothing");
        // Claim the ticket, lose the cache: registry wins.
        assert!(world.poi.claim([0, 64, 5], 1));
        world.villagers[0].bed = None;
        assert!(a.restock(&mut world, 1),
                "held Home ticket restocks without the cache");
        assert_eq!(world.villagers[0].trader.offers[0].uses, 0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_lane_wave12 {
    use super::*;

    #[test]
    fn records_in_chunk_range_prune_matches_full_scan() {
        // The x-slab range must return exactly the old
        // full-scan result (same records, position order)
        // at chunk edges, negative chunks, and i32-extreme
        // positions, and an out-of-range chunk coordinate
        // is empty rather than an overflow panic.
        let mut m = PoiManager::new();
        for pos in [[0, 64, 0], [15, 64, 15], [16, 64, 0],
                    [0, 64, 16], [-1, 64, -1], [-16, 64, -16],
                    [-17, 64, 0], [3, -64, 3], [3, 320, 3],
                    [i32::MIN, 64, i32::MIN],
                    [i32::MAX, 64, i32::MAX]] {
            let _ = m.register(pos, PoiType::Home);
        }
        for (cx, cz) in [(0, 0), (1, 0), (0, 1), (-1, -1),
                         (-2, 0), (9, 9),
                         (-134_217_728, -134_217_728),
                         (134_217_727, 134_217_727),
                         (134_217_728, 0), (-134_217_729, 0),
                         (i32::MAX, i32::MIN)] {
            let want: Vec<BlockPos> = m.iter()
                .filter(|r| (r.pos[0] >> 4) == cx
                    && (r.pos[2] >> 4) == cz)
                .map(|r| r.pos).collect();
            let got: Vec<BlockPos> = m.records_in_chunk(cx, cz)
                .into_iter().map(|r| r.pos).collect();
            assert_eq!(got, want, "chunk ({cx}, {cz})");
        }
        assert_eq!(m.records_in_chunk(0, 0).len(), 4,
                   "x/z slab neighbours excluded, y span kept");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_lane_wave13 {
    use super::*;

    #[test]
    fn eat_and_digest_extreme_level_and_stack_is_bulk() {
        // Restored extremes: `food_level` at i32::MIN
        // against an i32::MAX bread stack ate one item
        // per loop turn — 536,870,915 turns in one birth.
        // Bulk eating must land exactly where the
        // one-by-one Horizon loop lands: deficit
        // 2,147,483,660 points, ceil(/4) bread reaches
        // exactly 12, digest 12 -> 0, rest stays stacked.
        let mut v = VillagerActor::new(1, [0, 64, 0],
                                       Profession::Farmer);
        v.food_level = i32::MIN;
        v.inventory.push(("minecraft:bread", i32::MAX));
        v.eat_and_digest();
        assert_eq!(v.food_level, 0);
        assert_eq!(v.inventory,
                   vec![("minecraft:bread", 1_610_612_732)]);
        // A stack that runs out mid-deficit is eaten
        // whole, then the next slot continues: all
        // i32::MAX carrots (1 point) lift i32::MIN to
        // -1, then 4 bread (deficit 13, ceil(/4)) reach
        // 15, digest -> 3; wheat slot never touched.
        let mut w = VillagerActor::new(2, [0, 64, 0],
                                       Profession::Farmer);
        w.food_level = i32::MIN;
        w.inventory.push(("minecraft:carrot", i32::MAX));
        w.inventory.push(("minecraft:bread", 10));
        w.inventory.push(("minecraft:wheat", 5));
        w.eat_and_digest();
        assert_eq!(w.food_level, 3);
        assert_eq!(w.inventory,
                   vec![("minecraft:bread", 6),
                        ("minecraft:wheat", 5)]);
        // Ordinary amounts unchanged: -5 + 5 bread = 15,
        // digest -> 3, 5 of 10 bread left.
        let mut n = VillagerActor::new(3, [0, 64, 0],
                                       Profession::None);
        n.food_level = -5;
        n.inventory.push(("minecraft:bread", 10));
        n.eat_and_digest();
        assert_eq!(n.food_level, 3);
        assert_eq!(n.inventory, vec![("minecraft:bread", 5)]);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_lane_wave14 {
    use super::*;

    #[test]
    fn radius_search_x_slab_prune_matches_full_scan() {
        // The x-slab prune in every radius search must
        // return exactly the old whole-registry result:
        // slab edge (|dx| == radius) kept, one past it
        // dropped, diagonal past the sphere dropped by
        // the distance filter, negative/extreme centres
        // and radii saturating instead of overflowing.
        let mut m = PoiManager::new();
        for (pos, kind) in [
            ([0, 64, 0], PoiType::Home),
            ([48, 64, 0], PoiType::Home),
            ([-48, 64, 0], PoiType::Farmer),
            ([49, 64, 0], PoiType::Home),
            ([-49, 64, 0], PoiType::Farmer),
            ([34, 64, 34], PoiType::Home),
            ([0, 64, 48], PoiType::Meeting),
            ([10_000, 64, 0], PoiType::Home),
            ([-10_000, 64, 0], PoiType::Librarian),
            ([i32::MAX, 64, 0], PoiType::Home),
            ([i32::MIN, 64, 0], PoiType::Home),
        ] {
            let _ = m.register(pos, kind);
        }
        assert!(m.claim([48, 64, 0], 7));
        assert!(m.claim([0, 64, 48], 7));
        assert!(m.claim([0, 64, 48], 8));
        for (from, radius) in [
            ([0, 64, 0], 48), ([0, 64, 0], 0),
            ([0, 64, 0], -1), ([-40, 64, 0], 48),
            ([i32::MAX, 64, 0], 48),
            ([i32::MIN, 64, 0], 48),
            ([0, 64, 0], i32::MAX),
            ([i32::MAX, 64, 0], i32::MAX),
        ] {
            let r2 = i64::from(radius).pow(2);
            for kind in [PoiType::Home, PoiType::Farmer,
                         PoiType::Meeting] {
                let want_near = (radius >= 0).then(|| m.iter()
                    .filter(|r| r.kind == kind
                        && r.has_free_ticket())
                    .map(|r| (dist_sqr(from, r.pos), r.pos))
                    .filter(|(d, _)| *d <= r2)
                    .min_by_key(|(d, p)| (*d, *p))
                    .map(|(_, p)| p)).flatten();
                assert_eq!(m.nearest_free(from, kind, radius),
                           want_near, "nearest {kind:?} {from:?} {radius}");
                let want_count = if radius < 0 { 0 } else {
                    m.iter().filter(|r| r.kind == kind
                        && dist_sqr(from, r.pos) <= r2).count()
                };
                assert_eq!(m.count_near(kind, from, radius),
                           want_count, "count {kind:?} {from:?} {radius}");
            }
            let mut want_beds: Vec<(i64, BlockPos)> =
                if radius < 0 { Vec::new() } else {
                    m.iter()
                        .filter(|r| r.kind == PoiType::Home
                            && r.has_free_ticket())
                        .map(|r| (dist_sqr(from, r.pos), r.pos))
                        .filter(|(d, _)| *d <= r2).collect()
                };
            want_beds.sort();
            assert_eq!(m.free_home_beds(from, radius),
                       want_beds.into_iter()
                           .map(|(_, p)| p).collect::<Vec<_>>(),
                       "beds {from:?} {radius}");
        }
        // Claimed counts and both job acquires (mutating,
        // so on clones) agree with the unpruned rule too:
        // the far librarian must not be handed out at
        // radius 48, the slab-edge farmer must.
        assert_eq!(m.claimed_count_near(PoiType::Home,
                                        [0, 64, 0], 48), 1);
        assert_eq!(m.claimed_count_near(PoiType::Meeting,
                                        [0, 64, 0], 48), 2);
        let mut a = m.clone();
        assert_eq!(a.acquire_nearest_job([0, 64, 0], 48, 9),
                   Some(([-48, 64, 0], PoiType::Farmer)));
        let mut b = m.clone();
        assert_eq!(b.acquire_job_for([0, 64, 0], 48, 9,
                                     Profession::None,
                                     false, false),
                   Some(([-48, 64, 0], Profession::Farmer)));
    }

    #[test]
    fn pick_birth_bed_min_matches_sorted_scan_and_poi_match() {
        // `pick_free_birth_bed` is a min over the candidate
        // stream (no collect/sort) and the distance filter
        // runs before the claimed scans; both must agree
        // with the sorted `free_birth_beds` head on every
        // shape: duplicates, claimed + foot halves, ties,
        // radius edge, negative radius, extreme coords.
        let cases: &[(&[BlockPos], &[BlockPos], BlockPos,
                      BirthBedScan)] = &[
            (&[[6, 64, 0], [0, 64, 6], [6, 64, 0], [2, 64, 0]],
             &[[2, 64, 0]], [0, 64, 0], BirthBedScan::default()),
            (&[[3, 64, 0], [9, 64, 0]], &[[2, 64, 0]],
             [0, 64, 0], BirthBedScan::default()),
            (&[[3, 64, 0], [9, 64, 0]], &[[2, 64, 0]],
             [0, 64, 0], BirthBedScan::poi_heads()),
            (&[[48, 64, 0], [49, 64, 0], [48, 64, 48],
              [-48, 64, 0]], &[], [0, 64, 0],
             BirthBedScan::default()),
            (&[[1, 64, 0]], &[], [0, 64, 0], BirthBedScan {
                radius: -1, exclude_claimed_neighbours: true }),
            (&[[1, 64, 0]], &[], [0, 64, 0], BirthBedScan {
                radius: 0, exclude_claimed_neighbours: false }),
            (&[[i32::MAX, 64, 0], [i32::MIN, 64, 0]],
             &[[i32::MIN, 64, 0]], [i32::MAX, 64, 0],
             BirthBedScan::default()),
            (&[], &[[0, 64, 0]], [0, 64, 0],
             BirthBedScan::default()),
        ];
        for (candidates, claimed, from, scan) in cases {
            assert_eq!(
                pick_free_birth_bed(candidates, claimed, *from, *scan),
                free_birth_beds(candidates, claimed, *from, *scan)
                    .into_iter().next(),
                "pick vs sorted head {candidates:?} {claimed:?}");
        }
        // Direct-match `from_horizon` must stay the exact
        // inverse of `horizon()` for every variant (a swapped
        // arm would silently reclassify a workstation).
        for poi in PoiType::ALL {
            assert_eq!(PoiType::from_horizon(poi.horizon()), poi);
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_lane_wave15 {
    use super::*;

    #[test]
    fn claimed_job_one_pass_keeps_kind_then_position_order() {
        // The single-pass `claimed_job` must return
        // exactly what the old 13x `claimed_by` loop
        // did: earliest job kind in `PoiType::ALL`
        // order wins over a lower position, lowest
        // position wins within a kind, and a held site
        // is returned regardless of search radius.
        let mut m = PoiManager::new();
        for (pos, kind) in [
            ([0, 64, 0], PoiType::Weaponsmith),
            ([100, 64, 0], PoiType::Armorer),
            ([90, 64, 0], PoiType::Armorer),
            ([-5, 64, 0], PoiType::Home),
        ] {
            let _ = m.register(pos, kind);
        }
        for pos in [[0, 64, 0], [100, 64, 0], [-5, 64, 0]] {
            assert!(m.claim(pos, 7));
        }
        // Armorer (kind rank 0) beats the nearer
        // Weaponsmith; the held Home is not a job.
        let mut a = m.clone();
        assert_eq!(a.acquire_nearest_job([0, 64, 0], 48, 7),
                   Some(([100, 64, 0], PoiType::Armorer)));
        let mut b = m.clone();
        assert_eq!(b.acquire_job_for([0, 64, 0], 48, 7,
                                     Profession::None,
                                     false, false),
                   Some(([100, 64, 0], Profession::Armorer)));
        // Same kind twice: lowest position, and a
        // mismatched current profession still claims
        // no second site through the held one.
        let mut c = PoiManager::new();
        let _ = c.register([90, 64, 0], PoiType::Armorer);
        let _ = c.register([100, 64, 0], PoiType::Armorer);
        assert!(c.claim([100, 64, 0], 8));
        // Second Armorer record for the same villager
        // (corrupt restore shape): inject the row the
        // 1-ticket claim above would refuse elsewhere.
        c.records.get_mut(&[90, 64, 0]).unwrap()
            .holders = vec![8];
        assert_eq!(c.acquire_nearest_job([0, 64, 0], 48, 8),
                   Some(([90, 64, 0], PoiType::Armorer)));
        assert_eq!(c.acquire_job_for([0, 64, 0], 48, 8,
                                     Profession::Farmer,
                                     false, false),
                   None);
    }

    #[test]
    fn ticket_count_capped_matches_distinct_rule() {
        // Alloc-free capped counting must agree with
        // the distinct-holder rule on corrupt rows:
        // phantom 0 and duplicates are not tickets,
        // a full bell stays full, 0-ticket kinds never
        // read as free.
        let rec = |kind, holders| PoiRecord {
            pos: [0, 64, 0], kind, holders };
        let bell = rec(PoiType::Meeting, vec![0, 7, 7, 8]);
        assert_eq!(bell.free_tickets(), 30);
        assert!(bell.has_free_ticket());
        let phantom_bed = rec(PoiType::Home, vec![0, 0]);
        assert_eq!(phantom_bed.free_tickets(), 1);
        assert!(phantom_bed.has_free_ticket());
        let dup_bed = rec(PoiType::Home, vec![7, 7]);
        assert_eq!(dup_bed.free_tickets(), 0);
        assert!(!dup_bed.has_free_ticket());
        let hive = rec(PoiType::Beehive, vec![]);
        assert_eq!(hive.free_tickets(), 0);
        assert!(!hive.has_free_ticket());
        // 32 distinct holders + duplicate/phantom rows:
        // no 33rd ticket, existing holder re-claims.
        let mut full = rec(PoiType::Meeting,
                           (1..=32).collect::<Vec<u64>>());
        full.holders.extend([0, 1, 32]);
        assert_eq!(full.free_tickets(), 0);
        assert!(!full.claim(99));
        assert!(full.claim(1));
        assert_eq!(full.holders.len(), 32);
        // Claimed counts: one villager on three beds
        // (with duplicate/phantom rows) counts once.
        let mut m = PoiManager::new();
        for x in [0, 2, 4] {
            let _ = m.register([x, 64, 0], PoiType::Home);
            m.records.get_mut(&[x, 64, 0]).unwrap()
                .holders = vec![0, 7, 7];
        }
        let _ = m.register([6, 64, 0], PoiType::Home);
        m.records.get_mut(&[6, 64, 0]).unwrap()
            .holders = vec![8];
        assert_eq!(m.claimed_count(PoiType::Home), 2);
        assert_eq!(m.claimed_count_near(PoiType::Home,
                                        [0, 64, 0], 3), 1);
        assert_eq!(m.claimed_count_near(PoiType::Home,
                                        [0, 64, 0], 64), 2);
    }

    #[test]
    fn poi_scan_best_first_prune_keeps_plan() {
        // Best-first pruning in `plan_poi_scan` (axis
        // prune, best check before the claimed/bell
        // scans, no classification when bell+job slots
        // are settled, empty plan when nothing is
        // needed) must not change the plan: a nearer
        // claimed/full/unclaimable candidate never
        // blocks the farther free one, in either scan
        // order, and ties still break by position.
        let from = [0, 64, 0];
        let needs = PoiScanNeeds {
            profession: Profession::Farmer, locked: true,
            baby: false, has_workstation: false,
            has_bed: false, has_bell: false };
        // Nearer lectern is unclaimable for a locked
        // farmer, nearer composter is claimed, nearer
        // bed is claimed (its neighbour too), nearer
        // bell is full (duplicate rows sum to the cap):
        // every slot must fall through to the farther
        // free candidate.
        let cands = [
            ([2, 64, 0], "minecraft:lectern"),
            ([3, 64, 0], "minecraft:composter"),
            ([4, 64, 0], "minecraft:bed"),
            ([5, 64, 0], "minecraft:bed"),
            ([6, 64, 0], "minecraft:bell"),
            ([10, 64, 0], "minecraft:composter"),
            ([12, 64, 0], "minecraft:bed"),
            ([14, 64, 0], "minecraft:bell"),
            // Outside the 48 sphere on one axis, and on
            // the diagonal: never candidates.
            ([49, 64, 0], "minecraft:composter"),
            ([48, 64, 48], "minecraft:bed"),
        ];
        let claimed_ws = [[3, 64, 0]];
        let claimed_beds = [[4, 64, 0]];
        let bell_counts = [([6, 64, 0], 20), ([6, 64, 0], 12)];
        let want = PoiScanPlan {
            workstation: Some(([10, 64, 0],
                               Profession::Farmer)),
            bed: Some([12, 64, 0]),
            bell: Some([14, 64, 0]) };
        assert_eq!(plan_poi_scan(from, needs, &cands,
                                 &claimed_ws, &claimed_beds,
                                 &bell_counts), want);
        // Reversed scan order: same plan (the farther
        // free candidates are seen first and the nearer
        // blocked ones must not displace them).
        let mut rev = cands;
        rev.reverse();
        assert_eq!(plan_poi_scan(from, needs, &rev,
                                 &claimed_ws, &claimed_beds,
                                 &bell_counts), want);
        // Equidistant free beds: lowest position wins
        // regardless of order.
        let tie = [([5, 64, 0], "minecraft:bed"),
                   ([-5, 64, 0], "minecraft:bed")];
        for c in [tie, [tie[1], tie[0]]] {
            assert_eq!(plan_poi_scan(from, needs, &c,
                                     &[], &[], &[]).bed,
                       Some([-5, 64, 0]));
        }
        // Bell + workstation settled: only the bed slot
        // is planned, nearer bell/composter ignored.
        let settled = PoiScanNeeds {
            has_workstation: true, has_bell: true, ..needs };
        let plan = plan_poi_scan(from, settled, &cands,
                                 &[], &[], &[]);
        assert_eq!(plan, PoiScanPlan {
            workstation: None, bed: Some([4, 64, 0]),
            bell: None });
        // Nothing needed: empty plan even with free
        // candidates on offer.
        let full = PoiScanNeeds { has_bed: true, ..settled };
        assert_eq!(plan_poi_scan(from, full, &cands,
                                 &[], &[], &[]),
                   PoiScanPlan::default());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_villager_lane_wave16 {
    use super::*;

    #[test]
    fn registry_tick_all_past_linear_limit_keeps_rules() {
        // 200 unique ids crosses the `SeenIds` hash
        // threshold and the `prune` set path in both
        // registries: duplicates of the first and last
        // id (one seen before the threshold, one after)
        // must still idle without ticking twice, an
        // absent pre-loaded id must still be pruned by
        // `tick_all`, and a direct `prune` past the
        // threshold keeps exactly the live half.
        let n = 200i64;
        let row = |id| TraderDrinkRow {
            runtime_id: id,
            kind_id: "minecraft:wandering_trader",
            alive: true, fixed_time: false,
            daylight: false, invisible: false,
            held_drink_present: true };
        let mut traders = TraderDrinkRegistry::new();
        traders.load(&[(999, 1, 7)]);
        let mut rows: Vec<_> = (1..=n).map(row).collect();
        rows.push(row(1));
        rows.push(row(n));
        let actions = traders.tick_all(&rows);
        assert_eq!(actions.len(), (n + 2) as usize);
        assert!(matches!(actions[0],
            TraderDrinkRuntimeAction::Start {
                trader_id: 1, .. }));
        assert_eq!(actions[n as usize],
            TraderDrinkRuntimeAction::Idle { trader_id: 1 });
        assert_eq!(actions[(n + 1) as usize],
            TraderDrinkRuntimeAction::Idle { trader_id: n });
        assert_eq!(traders.len(), n as usize);
        assert!(traders.state(999).is_none());
        // Duplicate rows did not advance either drink.
        assert_eq!(traders.state(1).unwrap().elapsed(),
                   Some(0));
        assert_eq!(traders.state(n).unwrap().elapsed(),
                   Some(0));
        let evens: Vec<i64> =
            (1..=n).filter(|i| i % 2 == 0).collect();
        assert_eq!(traders.prune(&evens), (n / 2) as usize);
        assert_eq!(traders.len(), (n / 2) as usize);
        assert!(traders.state(1).is_none());
        assert!(traders.state(2).is_some());

        let villager = |id| HeroGiftVillager {
            runtime_id: id,
            profession_id: "minecraft:farmer",
            baby: false, position: [0.5, 64.0, 0.5],
            eye_height: 1.62, dimension: 0, alive: true };
        let hero = [HeroGiftPlayer {
            runtime_id: 10_000,
            position: [1.5, 64.0, 0.5], dimension: 0,
            hero_level: 1, visible: true,
            spectator: false }];
        let mut gifts = HeroGiftRegistry::new();
        gifts.load(&[(999, 5, None, false)]);
        let mut villagers: Vec<_> =
            (1..=n).map(villager).collect();
        villagers.push(villager(1));
        villagers.push(villager(n));
        let actions = gifts.tick_all(
            0, &villagers, &hero,
            |_| HeroGiftRolls::default());
        assert_eq!(actions.len(), (n + 2) as usize);
        assert_eq!(actions[n as usize],
            HeroGiftRuntimeAction::Idle { villager_id: 1 });
        assert_eq!(actions[(n + 1) as usize],
            HeroGiftRuntimeAction::Idle { villager_id: n });
        assert_eq!(gifts.len(), n as usize);
        assert!(gifts.state(999).is_none());
        // Cooldown counted once per villager, duplicate
        // rows included: 600 - 1, never 600 - 2.
        for id in [1, n] {
            assert_eq!(gifts.state(id).unwrap().until_next(),
                       HERO_GIFT_INITIAL_COOLDOWN - 1);
        }
        let odds: Vec<i64> =
            (1..=n).filter(|i| i % 2 == 1).collect();
        assert_eq!(gifts.prune(&odds), (n / 2) as usize);
        assert_eq!(gifts.len(), (n / 2) as usize);
        assert!(gifts.state(1).is_some());
        assert!(gifts.state(2).is_none());
    }

    #[test]
    fn golem_gate_capped_count_keeps_threshold_rule() {
        // The capped/existence forms behind
        // `golem_summon_ready` must agree with the full
        // counts they replace: exact below the cap,
        // the cap once reached, phantom/duplicate rows
        // never a sleeper, and the gate itself still
        // needs village + 3 distinct sleepers + a bell
        // inside 64 (a far bell does not count).
        let mut m = PoiManager::new();
        for x in [0, 2, 4, 6, 8] {
            let _ = m.register([x, 64, 0], PoiType::Home);
        }
        // Holders 7 (x3 rows + phantom), 8, 9, 10:
        // 4 distinct sleepers, not 6 rows.
        m.records.get_mut(&[0, 64, 0]).unwrap()
            .holders = vec![0, 7, 7];
        m.records.get_mut(&[2, 64, 0]).unwrap()
            .holders = vec![7];
        m.records.get_mut(&[4, 64, 0]).unwrap()
            .holders = vec![8];
        m.records.get_mut(&[6, 64, 0]).unwrap()
            .holders = vec![9];
        m.records.get_mut(&[8, 64, 0]).unwrap()
            .holders = vec![10];
        let c = [0, 64, 0];
        assert_eq!(m.claimed_count_near(PoiType::Home, c, 64), 4);
        for (cap, want) in [(0, 0), (1, 1), (3, 3), (4, 4),
                            (99, 4)] {
            assert_eq!(m.claimed_count_near_capped(
                PoiType::Home, c, 64, cap), want, "cap {cap}");
        }
        assert_eq!(m.claimed_count_near_capped(
            PoiType::Home, c, -1, 3), 0);
        // No bell yet: village + sleepers alone fail.
        assert!(!m.has_near(PoiType::Meeting, c, 64));
        assert!(!m.golem_summon_ready(c));
        // A bell past 64 exists but is out of range.
        let _ = m.register([65, 64, 0], PoiType::Meeting);
        assert_eq!(m.count_near(PoiType::Meeting, c, 64), 0);
        assert!(!m.has_near(PoiType::Meeting, c, 64));
        assert!(!m.golem_summon_ready(c));
        // Bell at exactly 64: gate passes.
        let _ = m.register([64, 64, 0], PoiType::Meeting);
        assert!(m.has_near(PoiType::Meeting, c, 64));
        assert!(m.golem_summon_ready(c));
        // Drop to 2 distinct sleepers (7 + 8): the
        // capped count must not invent a third.
        m.records.get_mut(&[6, 64, 0]).unwrap()
            .holders = vec![7];
        m.records.get_mut(&[8, 64, 0]).unwrap()
            .holders = vec![0];
        assert_eq!(m.claimed_count_near(PoiType::Home, c, 64), 2);
        assert!(!m.golem_summon_ready(c));
        // `golem_check` reads the same threshold through
        // the capped count: 2 distinct sleepers meet
        // `needed == 2`, never 3, and the phantom /
        // unknown / zero-needed rows stay refused.
        let mut world = VillagerWorld {
            poi: m.clone(),
            villagers: vec![VillagerActor::new(
                1, c, Profession::Farmer)],
            ..Default::default() };
        let mut a = BedrockVillagerAdapter;
        assert!(a.golem_check(&mut world, 1, 2));
        assert!(!a.golem_check(&mut world, 1, 3));
        assert!(!a.golem_check(&mut world, 1, 0));
        assert!(!a.golem_check(&mut world, 0, 1));
        assert!(!a.golem_check(&mut world, 99, 1));
    }

    #[test]
    fn claimed_counts_past_linear_limit_keep_rules() {
        // 2000 distinct holders crosses the
        // `DistinctHolders` hash threshold: duplicates
        // of an early holder (seen before the
        // threshold) and a late one (after it), plus
        // phantom 0 rows, must not inflate either
        // public count, a meeting holder is not a
        // sleeper, and the capped forms stay exact
        // below the cap / at the cap past it.
        let n = 2000u64;
        let mut m = PoiManager::new();
        for i in 0..n {
            let pos = [i as i32, 64, 0];
            let _ = m.register(pos, PoiType::Home);
            m.records.get_mut(&pos).unwrap().holders =
                vec![0, i + 1, i + 1];
        }
        let _ = m.register([5000, 64, 0], PoiType::Home);
        m.records.get_mut(&[5000, 64, 0]).unwrap()
            .holders = vec![1, n];
        let _ = m.register([5001, 64, 0], PoiType::Meeting);
        m.records.get_mut(&[5001, 64, 0]).unwrap()
            .holders = vec![n + 1];
        assert_eq!(m.claimed_count(PoiType::Home),
                   n as usize);
        assert_eq!(m.claimed_count(PoiType::Meeting), 1);
        let c = [0, 64, 0];
        assert_eq!(m.claimed_count_near(
            PoiType::Home, c, 10_000), n as usize);
        // Radius 9 covers exactly beds x = 0..=9.
        assert_eq!(m.claimed_count_near(
            PoiType::Home, c, 9), 10);
        for (cap, want) in [(0, 0), (3, 3), (64, 64),
                            (65, 65), (2000, 2000),
                            (9999, 2000)] {
            assert_eq!(m.claimed_count_near_capped(
                PoiType::Home, c, 10_000, cap), want,
                "cap {cap}");
        }
    }
}
