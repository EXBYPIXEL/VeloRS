//! What villagers do with each other and with the player: gossip and
//! reputation, sharing food and wares, picking up dropped items, making
//! babies, calling iron golems and the prices they ask.
//! Bedrock status (honest demotion, not a live claim): only the
//! slice with a real production caller in the default build is
//! live — reputation tick and pickups (loot pass), meet,
//! composter/bread (only at the composter, `WorkAtPoi` reach)
//! and golem check (200-tick social pass), and
//! murdered witness gossip (cross-mob events), all via
//! src/entities.rs / src/villager.rs adapters. Bed kick,
//! reputation reads and trade-pending have adapter and test
//! callers only; no production caller reaches them today, so
//! they are not live however complete their code looks.
//! villager_item_sense runs from villager_pickups (the live
//! loot pass), which arms its scan flag on Horizon's 20-tick
//! sensor cadence; the sensed wanted item now syncs out in
//! src/entities.rs apply_back to brain `wanted_item` (seeded
//! back into ext at sync-in so non-scan passes preserve it,
//! a due scan clears it) and mob_ai_inner's villager
//! GoToWantedItem branch walks to it when awake, not Rest
//! and not trading — pickup itself stays villager_pickups.
//! Birth and bonemeal still do not run through the adapter
//! on the live Bedrock path today. Compile-enforced demotes
//! landed for the surfaces with no external caller at all:
//! `item_max_stack`/`villager_throw` are `pub(crate)` (only
//! the villager_level trait defaults call them) and
//! `villager_item_sense` is private (only `villager_pickups`
//! calls it). Birth/bonemeal/bed-kick/reputation-read/
//! trade-pending are `#[cfg(test)]` compile-enforced
//! demotes: the dead `DirectVillagerGameplay` overrides
//! in src/villager.rs and `DirectHorizonGameplay` kick/
//! reputation overrides in src/entities.rs were deleted
//! (only test callers ever reached them; trait defaults
//! remain for the fallback adapter tests), so no
//! production caller names these six functions (their
//! birth/bonemeal-only helpers are likewise `#[cfg(test)]`,
//! so no dead-code warning in the default build). This
//! module is therefore not completely fully live and must not be
//! counted PASS until those paths run with output effect,
//! duplicates are deleted, tests pass, a supervisor confirms,
//! and EXBY phone-tests it.
use crate::{item_areas::ItemAreas, mob_level::MobLevel, villager_level::VillagerLevel};
use horizon_client::{
    entities::ItemEntity,
    fast_hash::{FxHashMap, FxHashSet},
    gossip::{self, GossipType},
    items::{ItemStack, Items},
    mobs::{Mob, Species, Who, villager, villager_brain},
};
use horizon_core::{geometry::Vec3, position::BlockPos};
#[cfg(test)]
use horizon_client::mobs::spawning;

fn block_of(p: Vec3) -> [i32; 3] {
    [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32]
}

/// `WorkAtPoi.isCloseToPoi`: the villager's block position is
/// closer than 2 to the job-site block (`BlockPos.closerThan`).
/// The live social pass lists a farmer by its claimed composter
/// workstation wherever the farmer currently stands, so without
/// this gate bread-making and composting happen remotely, from
/// the fields or the bell, instead of at the composter.
fn composter_in_reach(m: &Mob, pos: [i32; 3]) -> bool {
    // A non-finite position floors/casts to a bogus block
    // (NaN to 0): never "at" a composter near the origin.
    if !m.position.is_finite() {
        return false;
    }
    // Axis differences in f64, not via `block_of`: a finite
    // position past the i32 range (x = 3e9) saturates its
    // block cast to i32::MAX, so a composter there read as
    // distance 0 and the farmer worked it from ~850M blocks
    // away. The floored difference is integer-valued and
    // exact at any magnitude that can pass (< 2 per axis);
    // a huge one squares to a huge/infinite sum, never < 4.
    let at = [m.position.x, m.position.y, m.position.z];
    let dist_sqr: f64 = (0..3)
        .map(|axis| (at[axis].floor() - f64::from(pos[axis])).powi(2))
        .sum();
    dist_sqr < 4.0
}

/// Row `hint` while it still holds a matching entry, else
/// the first matching row, else none. Hosts may reorder or
/// shrink a list between snapshot and use; verifying the
/// hint first keeps the common unmoved case O(1) instead of
/// rescanning every mob/drop per villager/item (the pickup
/// pass re-resolves both per drop), and it keeps acting on
/// the very row that was snapshotted or taken from when a
/// duplicate id exists elsewhere — a first-match scan would
/// stamp gossip on, or discard, that other row while the
/// real one kept its state (a taken drop left on the ground
/// to be picked up again). A stale hint (another entry slid
/// into it, or the list shrank past it) falls back to the
/// first match, exactly the old scan.
fn hinted_row<T>(rows: &[T], hint: usize, matches: impl Fn(&T) -> bool) -> Option<usize> {
    if rows.get(hint).is_some_and(&matches) {
        return Some(hint);
    }
    rows.iter().position(matches)
}

/// The row villager `id` acts on after a host ran: its
/// snapshotted row while it still holds that villager, else
/// the villager's current first row, else none (see
/// `hinted_row`). Trusting a stale index unverified would
/// stamp gossip (and create a villager extension) on
/// whatever row slid into it, or panic past the end.
fn villager_row(mobs: &[Mob], hint: usize, id: u32) -> Option<usize> {
    hinted_row(mobs, hint, |m| m.id == id && m.species() == Species::Villager)
}

/// First-row-per-id dedup for the villager passes: whether an
/// id is seen for the first time, recording it. Every pass
/// that visits villagers once each (reputation, golem quorum,
/// item sense, pickup — the pickup pass alone twice per
/// loot tick: sense, candidates) deduped with a
/// `Vec::contains` scan, so a village of thousands of
/// villagers (the scale `villager_pickups` is written for)
/// paid O(V^2) id comparisons per pass. Hashing is therefore
/// needed at village scale, but only once that many distinct
/// ids have actually been seen: `expected` is the row count
/// about to be scanned (every mob, not just villagers), so
/// choosing the hash from it alone paid a hash-set allocation
/// and hashed inserts twice per loot tick in the common
/// scene of a hundred mobs and a handful of villagers. The
/// ids start in the allocation-light Vec scan and promote to
/// the hash on the 65th distinct id, so few-villager scenes
/// never hash and a village still dedups in O(V) after a
/// bounded 64-id warm-up. `expected` then only sizes the
/// promoted set, capped so a huge mob list with barely more
/// than 64 villagers does not over-allocate; growth past the
/// cap is amortized.
struct SeenIds {
    small: Vec<u32>,
    large: Option<FxHashSet<u32>>,
    expected: usize,
}

impl SeenIds {
    fn new(expected: usize) -> Self {
        Self {
            small: Vec::new(),
            large: None,
            expected,
        }
    }

    fn insert(&mut self, id: u32) -> bool {
        if let Some(seen) = &mut self.large {
            return seen.insert(id);
        }
        if self.small.contains(&id) {
            return false;
        }
        if self.small.len() < 64 {
            self.small.push(id);
            return true;
        }
        let mut seen = FxHashSet::with_capacity_and_hasher(
            self.expected.clamp(128, 1024),
            Default::default(),
        );
        seen.extend(self.small.drain(..));
        seen.insert(id);
        self.large = Some(seen);
        true
    }
}

/// The row a bred child is initialized on: the last villager
/// row carrying the spawned id. `spawn_mob_raw` pushes the
/// child last, so a pre-existing row that already carried the
/// id (a stale entity counter) must not be re-aged into a baby
/// with the child's variant and bed while the real child
/// spawns uninitialized.
#[cfg(test)]
fn bred_child_row(mobs: &[Mob], id: u32) -> Option<usize> {
    mobs.iter()
        .rposition(|m| m.id == id && m.species() == Species::Villager)
}

/// Entity-event targets for a failed birth: the parent ids
/// themselves, parent first. Reading them back through the
/// pre-event row indices (`mobs()[ib].id` after the first
/// event) trusted rows the `mob_event_particles` host may
/// have reordered or shrunk under us: the second event
/// panicked past a shrunk list, or landed on whatever mob
/// slid into the partner's row while the partner showed
/// nothing.
#[cfg(test)]
fn birth_failure_event_ids(parent: u32, partner: u32) -> [u32; 2] {
    [parent, partner]
}

/// The entity id a summoned golem may take: one past the last
/// handed out, refused at the counter's end or when an entity
/// already carries it (a duplicate id would make every later
/// by-id sync land on the wrong row). `taken` is every live
/// entity id, mobs and dropped items alike: the counter hands
/// out entity ids, not mob ids, so checking mobs alone let a
/// stale counter reissue a drop's id to the golem, and later
/// take/discard/sync by that id could land on the golem (or
/// the drop) instead of its owner. Refusing spawns nothing,
/// plays no sound and advances no counter.
fn golem_spawn_id(next_entity: u32, mut taken: impl Iterator<Item = u32>) -> Option<u32> {
    let id = next_entity.checked_add(1)?;
    taken.all(|taken| taken != id).then_some(id)
}

/// A golem start the ±8 candidate search can offset without
/// overflowing i32 (a summoner at a corrupt world edge must
/// refuse, not panic/wrap the golem across the world).
fn golem_start_in_range(start: [i32; 3]) -> bool {
    [start[0], start[2]]
        .iter()
        .all(|&axis| axis.checked_add(8).is_some() && axis.checked_sub(8).is_some())
}

/// The golem quorum: a `needed` of zero is no quorum at all,
/// however many villagers want one.
fn golem_quorum_met(wanting: usize, needed: usize) -> bool {
    needed > 0 && wanting >= needed
}

/// The villager whose brain runs `SpawnGolemIfNeeded`: an
/// awake adult. The live social pass lists villagers by
/// `!dead` alone, babies included, so gating on awake alone
/// let a quorum of babies (each wanting a golem after
/// sleeping) summon one with no adult brain ever running the
/// behaviour. Babies still count toward the quorum itself,
/// as vanilla's nearby-villager query counts them; they just
/// cannot initiate the summon.
fn golem_initiator(m: &Mob) -> bool {
    adult_awake_villager(m)
}

/// A caller-supplied birth variant is a villager type
/// (0..=6, `spawning::villager_type`); anything else falls
/// back to the biome type instead of stamping a corrupt
/// variant the client cannot render.
#[cfg(test)]
fn valid_birth_variant(variant: Option<u8>) -> Option<u8> {
    variant.filter(|&v| v <= 6)
}

/// Whether a dropped stack is still the one pickup took
/// from, after the take host ran: the whole stack, damage
/// and components included. A host that swapped or resized
/// it owns it now — even for the same item and count, e.g.
/// a renamed or patched stack — and writing the remainder
/// over it (or discarding it) would destroy that stack
/// while the villager keeps the original's components.
fn pickup_writeback_ok(current: &ItemStack, before: &ItemStack) -> bool {
    current == before
}

/// The row pickup may discard/write its remainder back to
/// after the take host ran, or none: the hinted row while
/// it still carries the taken entity, else the first row
/// that does — same id, same position and whole stack
/// unchanged, all three. Id and stack alone are not
/// enough, at the hint or past it: a duplicate id carrying
/// an equal stack that slid into the hinted row, or sits
/// elsewhere after the host already removed the taken
/// drop, is a different drop, and the old id-only resolve
/// discarded (or resized) that duplicate while the
/// villager kept what it took — one drop destroyed for
/// nothing. Position is the discriminator the snapshot
/// carries; a duplicate at the very same position with the
/// same stack is indistinguishable from the taken drop,
/// and discarding it leaves the same ground state.
fn pickup_writeback_row(
    dropped: &[ItemEntity],
    hint: usize,
    before: &ItemEntity,
) -> Option<usize> {
    let is_taken = |e: &ItemEntity| {
        e.id == before.id
            && e.position == before.position
            && pickup_writeback_ok(&e.stack, &before.stack)
    };
    if dropped.get(hint).is_some_and(&is_taken) {
        return Some(hint);
    }
    dropped.iter().position(is_taken)
}

/// Villager ids with queued hurt-by gossip at pass start,
/// first row per id (the `villager_index` row), each with
/// that row as a `villager_row` hint. Snapshotting ids up
/// front means a `hurt_by_uuid` host that reorders or
/// shrinks `mobs` cannot slide an unprocessed villager
/// behind the loop index and skip its gossip for the tick;
/// carrying the row this scan already found keeps resolving
/// each pending villager O(1) while its row is unmoved
/// instead of a fresh `villager_index` scan per pending
/// villager — O(V) each, so a village-wide hurt (raid,
/// explosion) paid O(V^2) before any gossip landed.
fn pending_reputation_ids(mobs: &[Mob]) -> Vec<(u32, usize)> {
    let mut seen = SeenIds::new(mobs.len());
    let mut ids = Vec::new();
    for (row, m) in mobs.iter().enumerate() {
        if m.species() != Species::Villager || !seen.insert(m.id) {
            continue;
        }
        if !m.removed
            && villager::ext(m).is_some_and(|e| !e.pending_hurt_by.is_empty())
        {
            ids.push((m.id, row));
        }
    }
    ids
}

/// `VillagerMakeLove`'s free-bed search radius around the
/// parent: true 3D distance between block positions, at most
/// 48 (the fallback adapter's `POI_SEARCH_RADIUS` scan).
#[cfg(test)]
fn birth_bed_in_range(parent: Vec3, bed: [i32; 3]) -> bool {
    // Axis differences in f64, not via `block_of`: a finite
    // parent past the i32 range (x = 3e9) saturates its block
    // cast to i32::MAX, so a bed there read as distance 0 and
    // the child claimed a bed ~850M blocks away (the same
    // saturation `composter_in_reach` refuses). A difference
    // that can pass is at most 48, hence exact; anything
    // larger refuses before squaring.
    if !parent.is_finite() {
        return false;
    }
    let at = [parent.x, parent.y, parent.z];
    let mut dist_sqr = 0.0_f64;
    for axis in 0..3 {
        let d = at[axis].floor() - f64::from(bed[axis]);
        if d.abs() > 48.0 {
            return false;
        }
        dist_sqr += d * d;
    }
    dist_sqr <= 48.0 * 48.0
}

pub fn villager_index<L: MobLevel + ?Sized>(l: &L, id: u32) -> Option<usize> {
    l.mobs()
        .iter()
        .position(|m| m.id == id && m.species() == Species::Villager)
}

pub(crate) fn item_max_stack(items: &Items, item: &str) -> u32 {
    // The eight-slot inventory caps every slot at 64, and a
    // catalog `max_stack` of 0 would split an added stack
    // into zero-count slots (`add_item` moves 0 per slot)
    // and throw it whole: floor at 1, as in piglins.rs.
    items.get(item).map_or(64, |i| i.max_stack).clamp(1, 64)
}

/// `ItemStack.getMaxStackSize` as the villager's inventory
/// sees it: the stack's own `max_stack_size` component (a
/// patched size, or 1 for a `!minecraft:max_stack_size`
/// removal) beats the catalog item's, capped at the
/// container's 64. Reading the catalog size alone merged a
/// patched drop past its own limit on pickup (and the item
/// sensor's `can_add` promised room the stack's component
/// had already closed).
fn stack_max_stack(stack: &ItemStack, catalog: u32) -> u32 {
    stack.own_max_stack_size().unwrap_or(catalog).clamp(1, 64)
}

/// The `minecraft:villager_picks_up` tag as `wants_item` reads
/// it: the member set, or none when the tag is not loaded.
type PicksUpTag = Option<std::collections::HashSet<String>>;

/// The pass's picks-up tag, built on first need and shared by
/// the item sensor and ground pickup after it. Building it
/// clones every tag member string into a fresh `HashSet`
/// (`villager_picks_up`), and both phases of one loot pass
/// built it — sense first, then pickup again — so a village
/// with a due sensor paid that allocation and hashing twice
/// per loot tick for the same immutable tag. The cache's
/// outer `None` is "not built yet this pass" (sense with no
/// due villager, or pickup returning on empty drops/griefing,
/// builds nothing); `Some(None)` is a built answer — the tag
/// is absent — and is reused, not rebuilt. No host runs
/// between the two phases' builds, and the pickup phase
/// already snapshotted the tag before its grief/take hosts,
/// so sharing the sense phase's set changes no answer.
fn picks_up_tag<'a>(
    cache: &'a mut Option<PicksUpTag>,
    build: impl FnOnce() -> PicksUpTag,
) -> &'a PicksUpTag {
    cache.get_or_insert_with(build)
}

/// A pass snapshot built on first need and reused after:
/// the pickup phase's picks-up tag and professions list.
/// Both were built eagerly at pass start, so a loot tick
/// with drops on the ground but no awake, ticked villager
/// to pick them up — a village asleep at night, or every
/// candidate dead/unticked — still cloned every tag member
/// string into a fresh `HashSet` and cloned the professions
/// list, every tick, for nobody. The first awake, ticked
/// candidate builds each snapshot once, still before any
/// grief/take host runs, so the snapshot-before-hosts
/// answers are exactly the eager build's.
fn lazy_snapshot<'a, T>(slot: &'a mut Option<T>, build: impl FnOnce() -> T) -> &'a T {
    slot.get_or_insert_with(build)
}

/// `Villager.wantsToPickUp` item half, shared by the item sensor
/// and ground pickup so the two cannot drift: food, the
/// `minecraft:villager_picks_up` tag, or a profession request.
fn wants_item(
    items: &Items,
    picks_up: &PicksUpTag,
    requested: &[String],
    item: &str,
) -> bool {
    villager::food_points(items, item) > 0
        || picks_up.as_ref().is_some_and(|t| t.contains(item))
        || requested.iter().any(|key| key == item)
}

/// Whether a scanned drop is one pickup may take: in reach,
/// pickup delay elapsed, live, and wanted. `live` and `wants`
/// are lazy: resolving the profession requests and the
/// food/tag lookups in `wants_item` ran for every drop in the
/// scan cells — far, delayed and dead ones included — before
/// the cheap reach gate rejected them, and the pickup pass
/// scans the cells around every villager every loot tick, so
/// most scanned drops paid that resolution for nothing. The
/// live check was likewise evaluated eagerly at the call
/// site: `live_drop` parses and validates the stack's item
/// identifier (`is_present`), yet the scan cells are 8 blocks
/// wide against a ~1-block reach, so most scanned drops are
/// far or still delayed and paid that parse for nothing.
fn pickup_drop_wanted(
    near: bool,
    pickup_delay: i64,
    live: impl FnOnce() -> bool,
    wants: impl FnOnce() -> bool,
) -> bool {
    near && pickup_delay <= 0 && live() && wants()
}

/// A drop the item sensor and ground pickup may take:
/// `getEntitiesOfClass(ItemEntity.class, ...)` returns live
/// entities only, and an empty stack (`ItemStack.EMPTY`:
/// count 0 or air) discards itself in vanilla — the same
/// predicate the piglin, fox and mob-looting pickup scans
/// apply. Without it a burnt/expired drop (health <= 0, not
/// yet swept) was sensed, walked to and picked up whole,
/// resurrecting an item vanilla had already destroyed.
fn live_drop(e: &ItemEntity) -> bool {
    e.health > 0 && horizon_items::equipment::is_present(&e.stack)
}

/// Horizon `NearestItemSensor` scan rate is 20 ticks with a
/// per-villager random initial offset; the Bedrock shadow level
/// is rebuilt per loot pass and carries no sensor countdown, so
/// the bridge staggers deterministically by villager id instead
/// of inventing a stored offset.
fn item_scan_due(game_time: i64, id: u32) -> bool {
    // Reduce both sides first: `game_time + id` overflows
    // (panic in debug, wrap in release) at the i64 extremes
    // a corrupt/restored world clock can carry.
    (game_time.rem_euclid(20) + i64::from(id % 20)).rem_euclid(20) == 0
}

/// Consume villager `m`'s armed item scan, but only while
/// it ticked. `ticked` is lazy: peeking the armed flag
/// first (a field read, no extension minted) skips the
/// hash-set lookup for every villager with no scan armed
/// — all but the due one in twenty. An armed scan on an
/// unticked villager stays armed for its next ticked
/// pass, exactly as when the lookup ran first and
/// short-circuited the take.
fn item_scan_take(m: &mut Mob, ticked: impl FnOnce() -> bool) -> bool {
    villager::ext(m).is_some_and(|e| e.scan_items)
        && ticked()
        && villager_brain::take_item_scan(m)
}

/// Arm villager `m`'s item scan if it is due this tick,
/// then consume the armed scan, in the one visit the
/// sensor pass already makes. Arming used to be its own
/// full `mobs` scan (with its own first-row dedup) ahead
/// of the sensor's scan, although no host runs between
/// the two and each villager's arm/take is independent
/// of every other row — so every loot tick paid two
/// scans and two dedups to visit the same villagers.
/// Sleeping villagers are armed too: the sensor pass
/// consumes a sleeper's scan and clears its wanted item,
/// and nothing else ever arms one, so excluding sleepers
/// here left a pre-sleep wanted item stale in the ext
/// for the whole night. A dead/removed villager is not
/// armed, but a scan armed before death is still
/// consumed (and cleared by the caller) exactly as the
/// separate passes did. `ticked` stays lazy — it is a
/// hash-set lookup only the due-or-armed villager in
/// twenty can need — and a due villager resolves it
/// once: unticked, its previously armed scan stays armed
/// for the next ticked pass, as the old arm-then-take
/// pair left it.
fn item_scan_arm_and_take(m: &mut Mob, now: i64, ticked: impl Fn() -> bool) -> bool {
    if m.alive() && !m.removed && item_scan_due(now, m.id) {
        if !ticked() {
            return false;
        }
        villager::ext_mut(m).scan_items = true;
        return villager_brain::take_item_scan(m);
    }
    item_scan_take(m, ticked)
}

/// Awake-work gate shared by the live passes: gossip/food
/// exchange (`TradeWithVillager`), composter work and ground
/// pickup are brain behaviours of the awake activities, never
/// of SLEEP, and a dead villager does none of them. The live
/// social pass pairs and lists villagers by `!dead` alone (no
/// sleeping filter), so the gate must live here, not in the
/// caller, or a villager gossips, throws food and bakes bread
/// from its bed.
fn awake_villager(m: &Mob) -> bool {
    // `alive()` is health alone: a removed villager keeps its
    // health, so without `!removed` it gossips, bakes, breeds,
    // trades and summons from outside the level.
    // A non-finite position is outside the level in effect:
    // block casts would place it at the origin and throws,
    // drops and spawns would inherit NaN coordinates.
    m.species() == Species::Villager
        && m.alive()
        && !m.removed
        && m.position.is_finite()
        && !villager::sleeping(m)
}

/// Adult-brain gate: gossip/meet, composter and bonemeal work,
/// breeding, trading and golem summoning (`SpawnGolemIfNeeded`
/// sits in the adult meet package) are behaviours of the adult
/// villager brain; a baby (play brain) does none of them,
/// however awake. Pickup/item sense stay baby-legal and use
/// `awake_villager`.
fn adult_awake_villager(m: &Mob) -> bool {
    awake_villager(m) && !m.is_baby()
}

/// Slot to write a bonemeal stack back to after the grow host
/// ran: the original slot if it still holds that stack, else
/// the first slot still holding it whole, else none (the host
/// changed the inventory under us). The whole stack, damage
/// and components included, as in `pickup_writeback_ok`:
/// matching bone meal by item and count alone let a host that
/// swapped in a renamed/patched stack of the same count have
/// it overwritten (or removed at count 1) by the decremented
/// pre-grow clone, destroying the host's stack.
fn bonemeal_writeback_slot(
    inventory: &[ItemStack],
    slot: usize,
    original: &ItemStack,
) -> Option<usize> {
    if inventory.get(slot).is_some_and(|s| s == original) {
        return Some(slot);
    }
    inventory.iter().position(|s| s == original)
}

/// `UseBonemeal.tick`'s `BoneMealItem.growCrop`: villager `id`'s first
/// bone meal on `pos`, with level event 1505 and the next crop to work
/// on when it grew.
pub fn villager_bonemeal<L: VillagerLevel + ?Sized>(l: &mut L, id: u32, pos: BlockPos) {
    let Some(i) = l.villager_index(id) else {
        return;
    };
    // UseBonemeal is a farmer-brain behaviour: no crop work
    // asleep, dead, as a baby, or by another profession that
    // merely carries bone meal.
    if !adult_awake_villager(&l.mobs()[i]) || !villager::is_farmer(&l.mobs()[i]) {
        return;
    }
    let p = l.parts();
    let inventory = &villager::ext_mut(&mut p.mobs[i]).inventory;
    let Some(slot) = inventory
        .iter()
        .position(|s| s.count > 0 && &*s.item == "minecraft:bone_meal")
    else {
        return;
    };
    let mut stack = inventory[slot].clone();
    let original = stack.clone();
    let (grown, crop) = l.bonemeal_grow(pos, &mut stack);
    // A canceled `BonemealEvent` that succeeded uses none of the meal.
    if grown && crop != Some(true) {
        stack.count = stack.count.saturating_sub(1);
    }
    // The event's host may have moved the villager in `mobs`.
    let Some(i) = l.villager_index(id) else {
        return;
    };
    // A farmer the grow host killed/removed takes no writeback,
    // level event or next-crop target from outside the level.
    if !l.mobs()[i].alive() || l.mobs()[i].removed {
        return;
    }
    let p = l.parts();
    let m = &mut p.mobs[i];
    let inventory = &mut villager::ext_mut(m).inventory;
    // The grow host may have reordered or shrunk the inventory:
    // write back only to a slot still holding the pre-grow
    // stack whole (the original slot preferred). A stale
    // index must never overwrite an unrelated stack or resurrect
    // meal the host already spent.
    if let Some(slot) = bonemeal_writeback_slot(inventory, slot, &original) {
        if stack.count == 0 {
            inventory.remove(slot);
        } else {
            inventory[slot] = stack;
        }
    }
    if grown {
        // Vanilla's tick order: the level event, then the repick over the
        // grown level, then the target and the next work cycle.
        let now = p.world.game_time;
        l.level_event(horizon_world::level::LevelEvent::LevelEvent {
            id: 1505,
            pos,
            data: 15,
            source: None,
        });
        let crop = l.bonemeal_pick(id);
        let Some(i) = l.villager_index(id) else {
            return;
        };
        // The level-event/pick hosts may have killed, removed,
        // slept or re-professioned the farmer: no next-crop
        // target or work-cycle stamp lands on it then.
        if !adult_awake_villager(&l.mobs()[i]) || !villager::is_farmer(&l.mobs()[i]) {
            return;
        }
        let p = l.parts();
        villager_brain::bonemeal_grown(&mut p.mobs[i], now, crop);
    }
}

/// `WorkAtComposter.useWorkstation`: at a composter the farmer makes
/// bread, then composts seeds.
pub fn villager_work_at_composter<L: VillagerLevel + ?Sized>(l: &mut L, id: u32, pos: [i32; 3]) {
    let Some(i) = l.villager_index(id) else {
        return;
    };
    // The social pass lists a farmer by its composter
    // workstation, which it keeps while asleep in its bed:
    // no bread or composting from sleep (or death), and none
    // remotely either — `WorkAtPoi` only works the job site
    // the farmer actually stands at (`composter_in_reach`).
    if !adult_awake_villager(&l.mobs()[i])
        || !villager::is_farmer(&l.mobs()[i])
        || !composter_in_reach(&l.mobs()[i], pos)
    {
        return;
    }
    if l.composter_level(pos).is_none() {
        return;
    }
    l.villager_make_bread(i);
    // Bread overflow drops through a spawn host that may move
    // or remove the farmer: compost by re-resolved id, never
    // the pre-bread index (a stale row would compost another
    // villager's seeds at this composter), and only while the
    // farmer still stands at the composter.
    let Some(i) = l.villager_index(id) else {
        return;
    };
    // The bread-overflow spawn host may also have replaced
    // the composter itself: compost only into a composter
    // that is still there.
    if adult_awake_villager(&l.mobs()[i])
        && villager::is_farmer(&l.mobs()[i])
        && composter_in_reach(&l.mobs()[i], pos)
        && l.composter_level(pos).is_some()
    {
        l.compost_items(i, pos);
    }
}

/// `WorkAtComposter.makeBread`: up to three loaves from nine wheat while
/// the villager holds at most 36 bread; what does not fit drops.
pub fn villager_make_bread<L: VillagerLevel + ?Sized>(l: &mut L, i: usize) {
    // A stale index or a non-villager row must not panic or
    // gain a villager extension just to bake; bread is adult
    // awake work (the composter caller gates farmer itself).
    if !l.mobs().get(i).is_some_and(adult_awake_villager) {
        return;
    }
    let max_stack = l.item_max_stack("minecraft:bread");
    let p = l.parts();
    let e = villager::ext_mut(&mut p.mobs[i]);
    if e.count_item("minecraft:bread") > 36 {
        return;
    }
    let loaves = (e.count_item("minecraft:wheat") / 3).min(3);
    if loaves == 0 {
        return;
    }
    e.remove_item("minecraft:wheat", loaves * 3);
    let left = e.add_item(ItemStack::new("minecraft:bread", loaves), max_stack);
    if let Some(rest) = left {
        // spawnAtLocation(level, stack, 0.5F): ItemEntity's constructor
        // gives the drop a small random horizontal scatter, not a straight
        // drop at the villager's feet.
        let p = l.mobs()[i].position;
        l.spawn_item_own(rest, [p.x, p.y + 0.5, p.z], 10);
    }
}

/// `BehaviorUtils.throwItem` velocity: the whole delta to
/// the target scaled by 0.3F, plus a lift of 0.05F times
/// the horizontal distance — not a normalized direction.
/// Normalizing gave every throw the same 0.3 speed with no
/// lift, so food tossed to a partner a few blocks away
/// fell short at the thrower's feet (and was re-taken
/// there) instead of arcing over to them; the farther the
/// partner, the faster vanilla throws. `hypot` keeps the
/// lift finite for a merely huge finite delta whose
/// squared length would overflow; a delta so large the
/// velocity itself is non-finite (opposite extremes)
/// refuses the spawn, as a non-finite endpoint does.
fn throw_velocity(from: Vec3, to: Vec3) -> Option<Vec3> {
    let d = Vec3::new(to.x - from.x, to.y - from.y, to.z - from.z);
    let k = f64::from(0.3_f32);
    let lift = f64::from(0.05_f32) * d.x.hypot(d.z);
    let v = Vec3::new(d.x * k, d.y * k + lift, d.z * k);
    v.is_finite().then_some(v)
}

/// `BehaviorUtils.throwItem` spawn arguments: hand position,
/// velocity, pickup delay and thrower. The thrower is the throwing
/// villager (`ItemEntity.setThrower`, saved as the item's
/// `Thrower` NBT, as the piglin/allay throws already stamp
/// it); dropping it here left every food/wares stack a
/// villager tossed in a meet with no thrower, so pickup
/// credit and the saved item could not name who threw it.
fn throw_spawn(
    from: Vec3,
    eye: f64,
    to: Vec3,
    thrower: Option<[i32; 4]>,
) -> Option<([f64; 3], [f64; 3], i64, Option<[i32; 4]>)> {
    // A non-finite hand, eye or target would spawn the stack
    // at NaN coordinates with NaN velocity, lost to the level.
    if !from.is_finite() || !eye.is_finite() || !to.is_finite() {
        return None;
    }
    // The hand drop is the float 0.3F, widened.
    let at = [from.x, eye - f64::from(0.3_f32), from.z];
    let v = throw_velocity(from, to)?;
    // `setPickUpDelay(40)`: the 10-tick default of a plain
    // drop let the thrower (or a bystander) re-take the
    // stack mid-arc, before the partner it was tossed to.
    Some((at, [v.x, v.y, v.z], 40, thrower))
}

/// `BehaviorUtils.throwItem`: toss a stack from a villager's hand toward
/// a point, stamped with `thrower` when the caller knows it.
fn villager_throw_with<L: VillagerLevel + ?Sized>(
    l: &mut L,
    thrower: Option<[i32; 4]>,
    from: Vec3,
    eye: f64,
    to: Vec3,
    stack: ItemStack,
) {
    if let Some((at, velocity, delay, thrower)) = throw_spawn(from, eye, to, thrower) {
        l.spawn_item(stack, at, velocity, delay.max(0) as u32, thrower);
    }
}

/// The trait-default seam (`villager_level`): it carries no
/// thrower id, so it cannot stamp one. The live meet path
/// below knows the thrower and goes through
/// `villager_throw_with` instead.
pub(crate) fn villager_throw<L: VillagerLevel + ?Sized>(
    l: &mut L,
    from: Vec3,
    eye: f64,
    to: Vec3,
    stack: ItemStack,
) {
    villager_throw_with(l, None, from, eye, to, stack);
}

/// `TradeWithVillager.tick` for one pair: gossip (at most once in 1200
/// ticks for both), then surplus food and wanted wares tossed over.
pub fn villager_meet<L: VillagerLevel + ?Sized>(l: &mut L, a: u32, b: u32) -> usize {
    // A villager does not gossip with or throw food to itself;
    // the Bedrock social pass only pairs distinct villagers.
    if a == b {
        return 0;
    }
    let (Some(ia), Some(ib)) = (l.villager_index(a), l.villager_index(b)) else {
        return 0;
    };
    // Neither side gossips or throws food asleep or dead; the
    // social pass pairs by distance and `!dead` alone, so a
    // sleeping adult in range would otherwise meet from bed.
    if !adult_awake_villager(&l.mobs()[ia]) || !adult_awake_villager(&l.mobs()[ib]) {
        return 0;
    }
    let professions = l.stations().professions.clone();
    let p = l.parts();
    let now = p.world.game_time;
    let meeting = villager::meet(p.mobs, ia, ib, now, p.items, &professions);
    if !meeting.thrown.is_empty() {
        // `BehaviorUtils.throwItem` stamps the thrower: villager
        // `a` tossed these stacks. Resolved once, before the
        // spawn host runs, so a host that moves or removes `a`
        // between stacks cannot rename the thrower of the rest.
        let thrower = Some(l.mob_uuid(a));
        for stack in meeting.thrown {
            villager_throw_with(l, thrower, meeting.from, meeting.eye, meeting.to, stack);
        }
    }
    if meeting.gossiped {
        l.villager_golem_check(a, 5);
    }
    meeting.new_gossip
}

/// Living villagers near row `i` that want a golem, one id
/// each: the quorum and, after a spawn, the stamp list.
/// `villager::golem_summoners` counts every nearby row whose
/// extension wants one — dead villagers and duplicated rows
/// included — so one awake villager beside four corpses (or
/// four copies of itself) met the quorum and summoned; and
/// the rows it hands back are only the first five nearby,
/// wanting or not, so in a village of ten wanting villagers
/// (or behind five dead/non-wanting rows) the rest took no
/// `golem_detected` stamp and met the quorum again on the
/// next pass, summoning golem after golem. The stamp pass
/// below already refuses dead/removed rows; the quorum and
/// the stamp list must refuse them too, untruncated.
fn golem_summoner_ids(mobs: &[Mob], i: usize, now: i64) -> Vec<(u32, usize)> {
    let area = mobs[i].bounds().inflate(Vec3::new(10.0, 10.0, 10.0));
    let mut seen = SeenIds::new(mobs.len());
    mobs.iter()
        .enumerate()
        .filter(|(_, m)| {
            // Only a living, present villager consumes its id:
            // marking seen before the alive/removed checks let
            // a dead, removed or non-finite row ahead of a
            // living duplicate hide that villager from the
            // quorum and the stamp list (the initiator itself,
            // when it was the living duplicate, took no stamp
            // and summoned again next pass). The first living
            // present row is the canonical one, as in
            // `murder_witness_rows`; a later duplicate, wanting
            // or not, still counts no second time, and the
            // stamp hint below lands on the row counted here.
            m.species() == Species::Villager
                && m.alive()
                && !m.removed
                && m.position.is_finite()
                && seen.insert(m.id)
                // Wants before bounds: `bounds()` walks `dims()`
                // (sleeping/baby/scale checks) for every living
                // villager in the scan, yet most do not want a
                // golem on a given pass and the ext/time gate
                // rejects them first. Both predicates are pure
                // and `seen` keeps its place ahead of them, so
                // the canonical row still consumes its id and
                // the summoner set is exactly the old scan's.
                && villager::ext(m).is_some_and(|e| e.wants_golem(now))
                && m.bounds().intersects(area)
        })
        // The row rides along as the stamp pass's verified
        // `villager_row` hint, so re-resolving each summoner
        // after the spawn is O(1) while its row is unmoved
        // instead of a fresh `villager_index` scan per stamp.
        .map(|(row, m)| (m.id, row))
        .collect()
}

/// The summoners when row `i` may summon now: this villager
/// itself wants a golem and the living distinct quorum is
/// met. This is the whole gate in one scan — the check used
/// to call `villager::golem_summoners` first (a second full
/// `mobs` scan plus a row-list allocation) only for its
/// initiator-wants gate and a quorum count that dead and
/// duplicated rows inflate, then rescan with
/// `golem_summoner_ids` and apply the stricter quorum over
/// that list anyway. The stricter list is a subset of the
/// helper's count, so meeting it already implies the
/// helper's count was met; only the initiator-wants gate
/// had to be kept, here, or five wanting neighbours would
/// summon through a villager that wants no golem itself.
fn golem_summon_ready(
    mobs: &[Mob],
    i: usize,
    now: i64,
    needed: usize,
) -> Option<Vec<(u32, usize)>> {
    if !villager::ext(&mobs[i]).is_some_and(|e| e.wants_golem(now)) {
        return None;
    }
    let near = golem_summoner_ids(mobs, i, now);
    golem_quorum_met(near.len(), needed).then_some(near)
}

/// `Villager.spawnGolemIfNeeded`: when enough villagers nearby that
/// slept recently and saw no golem agree, an iron golem appears.
pub fn villager_golem_check<L: VillagerLevel + ?Sized>(l: &mut L, id: u32, needed: usize) {
    let Some(i) = l.villager_index(id) else {
        return;
    };
    // The summoning villager acts as an awake adult; the
    // social pass lists villagers by `!dead` alone, so
    // without this a sleeper summons from its bed and a baby
    // summons with its play brain (see `golem_initiator`).
    if !golem_initiator(&l.mobs()[i]) {
        return;
    }
    let now = l.parts().world.game_time;
    // One scan for the initiator-wants gate and the strict
    // quorum together (see `golem_summon_ready`).
    let Some(near_ids) = golem_summon_ready(l.mobs(), i, now, needed) else {
        return;
    };
    let start = block_of(l.mobs()[i].position);
    // The spawn host (`mob_joined`) may reorder `mobs`, so the
    // summoners are re-resolved by id after the spawn instead of
    // trusting pre-spawn indices (same pattern as the
    // bonemeal/birth hosts): a stale index would stamp
    // `golem_detected` on an unrelated mob and leave a real
    // summoner free to summon again.
    if l.try_spawn_iron_golem(start) {
        for (id, hint) in near_ids {
            if let Some(j) = villager_row(l.mobs(), hint, id) {
                // Only a living, present villager that still
                // wants the golem takes the detected stamp (a
                // villager the spawn host killed/removed, or
                // one already stamped, is skipped).
                let m = &l.mobs()[j];
                if m.alive()
                    && !m.removed
                    && villager::ext(m).is_some_and(|e| e.wants_golem(now))
                {
                    villager_brain::golem_detected(&mut l.parts().mobs[j], now);
                }
            }
        }
    }
}

/// `SpawnUtil.trySpawnMob(IRON_GOLEM, ...)`: a golem near `start`, with
/// the ambient sound `trySpawnMob` plays.
pub fn try_spawn_iron_golem<L: VillagerLevel + ?Sized>(l: &mut L, start: [i32; 3]) -> bool {
    if !golem_start_in_range(start) {
        return false;
    }
    let Some(kind) = l.mob_type("minecraft:iron_golem") else {
        return false;
    };
    let next_entity = l.parts().next_entity;
    // Mobs and drops share the entity-id counter (see
    // `golem_spawn_id`): a drop already carrying the next id
    // refuses the summon exactly as a mob carrying it does.
    let taken = l
        .mobs()
        .iter()
        .map(|m| m.id)
        .chain(l.dropped().iter().map(|e| e.id));
    let Some(id) = golem_spawn_id(next_entity, taken) else {
        return false;
    };
    let mut random = l.parts().world.random.clone();
    let golem = villager::summon_golem(&l.mob_world(), start, &mut random, |random, at, yaw| {
        let mut m = Mob::new(id, kind.clone(), at, yaw);
        villager::finalize_summoned_golem(&mut m, random);
        m
    });
    l.parts().world.random = random;
    let Some(golem) = golem else {
        return false;
    };
    l.set_next_entity(id);
    let sound = golem.kind.sounds[0];
    if !sound.is_empty() {
        let at = golem.center();
        l.play_sound(&format!("minecraft:{sound}"), at, 1.0, 1.0);
    }
    l.parts().mobs.push(golem);
    let joined = l.mobs().len() - 1;
    l.mob_joined(joined, false);
    true
}

/// `VillagerMakeLove.tryToGiveBirth`: both eat, a free bed within 48
/// blocks is taken for the child, who is a baby villager of one of
/// three villager types.
#[cfg(test)]
pub fn villager_birth<L: VillagerLevel + ?Sized>(
    l: &mut L,
    parent: u32,
    partner: u32,
    child: Option<([i32; 3], Option<u8>)>,
) {
    // No self-breeding: the fallback adapter rejects
    // `parent == partner` outright, and the direct path must
    // not eat, age, or spawn a baby from one villager alone.
    if parent == partner {
        return;
    }
    let (Some(ia), Some(ib)) = (l.villager_index(parent), l.villager_index(partner)) else {
        return;
    };
    // VillagerMakeLove is adult awake work for both parents:
    // no baby, sleeping or dead parent eats, ages or spawns.
    if !adult_awake_villager(&l.mobs()[ia]) || !adult_awake_villager(&l.mobs()[ib]) {
        return;
    }
    let from = l.mobs()[ia].position;
    // The child's bed is claimed from the POI search around the
    // parent (48 blocks, `VillagerMakeLove`): a caller-supplied
    // bed beyond that radius is not this birth's bed, however
    // free, and the attempt fails exactly like no free bed —
    // no baby claiming a bed across the world, no eating.
    let child = child.filter(|(bed, _)| birth_bed_in_range(from, *bed));
    let Some((bed, variant)) = child else {
        // VillagerMakeLove with no free bed: entity event 13 for
        // both, and neither eats — digestion is part of a birth
        // that happened, not of the attempt. By id, never by
        // the pre-event rows (see `birth_failure_event_ids`).
        for id in birth_failure_event_ids(parent, partner) {
            l.mob_event_particles(id, 13);
        }
        return;
    };
    let variant = valid_birth_variant(variant).unwrap_or_else(|| {
        let facts = l.biome_facts(
            from.x.floor() as i32,
            from.y.floor() as i32,
            from.z.floor() as i32,
        );
        spawning::villager_type(&facts)
    });
    let Some(id) = l.spawn_mob_raw("minecraft:villager", [from.x, from.y, from.z], true) else {
        // `VillagerMakeLove.tryToGiveBirth` releases the child's bed
        // and broadcasts entity event 13 for both when `breed`
        // fails. Here POI tickets derive from resident villagers'
        // beds: selection has not claimed one, and a rejected join
        // leaves no child to own it. Neither parent eats or takes
        // the breeding age for a birth that did not happen.
        // By id, never by the pre-spawn rows: the spawn host
        // may have reordered or shrunk `mobs`, and the first
        // event's host may do the same again before the second.
        for id in birth_failure_event_ids(parent, partner) {
            l.mob_event_particles(id, 13);
        }
        return;
    };
    // `breed` succeeded: both parents take the 6000-tick breeding
    // age and eat and digest, parent first, then partner. The
    // spawn host may have moved the parents in `mobs` (as the
    // bonemeal host may), so re-resolve both by id instead of
    // trusting the pre-spawn indices. A parent the host removed
    // outright is skipped, but the child that did join is still
    // initialized and announced below — returning early here
    // left a spawned baby with no variant/bed/finalized data
    // and no entity event 12.
    let parents = [l.villager_index(parent), l.villager_index(partner)];
    let p = l.parts();
    for i in parents.into_iter().flatten() {
        // A parent the spawn host killed/removed does not take
        // the breeding age or eat from outside the level.
        if !p.mobs[i].alive() || p.mobs[i].removed {
            continue;
        }
        p.mobs[i].extra.age = 6000;
        villager::ext_mut(&mut p.mobs[i]).eat_and_digest(p.items);
    }
    if let Some(i) = bred_child_row(l.mobs(), id) {
        init_bred_child(&mut l.parts().mobs[i], variant, bed);
    }
    // VillagerMakeLove.giveBirth: entity event 12 for the child.
    l.mob_event_particles(id, 12);
}

/// Whether a dropped item in the sensor box can beat the best
/// sensed so far. `NearestItemSensor` searches the villager's
/// box inflated by (32, 16, 32) — a box, not a 32-block sphere
/// (the allay sensor in allays.rs states the same) — so a wanted
/// drop toward a corner, e.g. (25, 0, 25) at distance ~35, is
/// sensed; only a nearer-or-equal best already found rejects it.
fn sense_candidate(dist_sqr: f64, best: Option<f64>) -> bool {
    best.is_none_or(|b| dist_sqr < b)
}

/// Whether an accepted sensed drop ends the scan: a drop at
/// the villager's exact position has distance squared 0, the
/// floor for any drop, and `sense_candidate` is strict, so no
/// later drop can replace it (a tie keeps the first found).
/// Without this the due sensor still walked every remaining
/// drop — the whole drop list unindexed — computing each
/// distance only to reject it against the unbeatable best.
fn sense_best_final(dist_sqr: f64) -> bool {
    dist_sqr == 0.0
}

/// Whether a scanned drop is a live candidate that can beat
/// the best sensed so far: nearer than the best, inside the
/// sensor box, and live. `in_box` and `live` are lazy, in
/// that order: the live check ran for every scanned drop
/// before the distance/box gates — `live_drop` parses and
/// validates the stack's item identifier (`is_present`) —
/// yet an unindexed due sensor scans the whole drop list,
/// so drops far outside the (32, 16, 32) box, or already
/// beaten by a nearer best, paid that parse for nothing.
/// All three predicates are pure, so the accepted set and
/// the best it leaves are exactly the old scan's.
fn sense_candidate_live(
    dist_sqr: f64,
    best: Option<f64>,
    in_box: impl FnOnce() -> bool,
    live: impl FnOnce() -> bool,
) -> bool {
    sense_candidate(dist_sqr, best) && in_box() && live()
}

/// Whether a sensed drop is the wanted one: wanted, fits the
/// inventory, and seen. `fits` and `visible` are lazy: the
/// sensor box is (32, 16, 32), so most drops a due sensor
/// scans are unwanted, yet the fit check — a catalog
/// `item_max_stack` lookup plus a `can_add` inventory scan —
/// ran for every one of them before the `wants && fits`
/// gate rejected it, and the line-of-sight ray likewise
/// must not run for a wanted drop that does not fit.
fn sense_drop_accepted(
    wants: bool,
    fits: impl FnOnce() -> bool,
    visible: impl FnOnce() -> bool,
) -> bool {
    wants && fits() && visible()
}

/// `NearestItemSensor.doTick` for the villagers whose sensor is due: the
/// nearest dropped item in the (32, 16, 32)-inflated sensor box that
/// `Villager.wantsToPickUp` accepts and the villager sees, or none.
fn villager_item_sense<L: VillagerLevel + ?Sized>(
    l: &mut L,
    now: i64,
    picks_up_cache: &mut Option<PicksUpTag>,
) {
    if l.dropped().is_empty() {
        // Only the first row of each id is the villager (the
        // `villager_index` row); a duplicated row must not
        // consume a scan or clear/set wanted state of its own.
        let mut seen = SeenIds::new(l.mobs().len());
        let p = l.parts();
        for m in p.mobs.iter_mut() {
            if m.species() != Species::Villager || !seen.insert(m.id) {
                continue;
            }
            let id = m.id;
            if item_scan_arm_and_take(m, now, || p.ticked.contains(&id)) {
                villager_brain::set_wanted_item(m, None);
            }
        }
        return;
    }
    let mut due = Vec::new();
    let mut clear = Vec::new();
    let mut seen = SeenIds::new(l.mobs().len());
    let p = l.parts();
    for (i, m) in p.mobs.iter_mut().enumerate() {
        if m.species() != Species::Villager || !seen.insert(m.id) {
            continue;
        }
        let id = m.id;
        if item_scan_arm_and_take(m, now, || p.ticked.contains(&id)) {
            // A sleeping villager does not sense items (the
            // fallback `item_sense` returns none asleep): its
            // scan is consumed and any wanted item from before
            // it slept is cleared, not refreshed from the bed.
            // A dead one likewise: arming gates `alive`, but a
            // scan armed before death must clear, not sense.
            if villager::sleeping(m) || !m.alive() || m.removed || !m.position.is_finite() {
                clear.push(i);
            } else {
                due.push(i);
            }
        }
    }
    for i in clear {
        villager_brain::set_wanted_item(&mut l.parts().mobs[i], None);
    }
    if due.is_empty() {
        return;
    }
    // Reuse the existing item-cell index only for large, spread-out item
    // sets with many due sensors. Small and clustered scenes retain the
    // original full scan without building an index.
    let indexed = ItemAreas::worthwhile(l.dropped(), due.len());
    // The level's retained cells, taken out for this pass (`mob_world` below
    // borrows the level shared, so the scans cannot reach them through
    // `parts`) and put back after: rebuilt from the items as they lie now.
    let mut retained = indexed.then(|| {
        let p = l.parts();
        p.item_areas.invalidate();
        std::mem::take(&mut *p.item_areas)
    });
    // Built only once a sensor is due (see `picks_up_tag`):
    // the pickup phase after this reuses the same set.
    let picks_up = picks_up_tag(picks_up_cache, || l.villager_picks_up());
    let next_entity = l.parts().next_entity;
    let professions = l.stations().professions.clone();
    let w = l.mob_world();
    let mut found = Vec::new();
    for i in due {
        let m = &l.mobs()[i];
        let area = m.bounds().inflate(Vec3::new(32.0, 16.0, 32.0));
        let requested = villager::requested_items(m, &professions);
        let eye = Vec3::new(m.position.x, m.eye_y(), m.position.z);
        let mut best: Option<(f64, Vec3)> = None;
        let mut scan = retained
            .as_mut()
            .map(|index| index.scan(l.dropped(), next_entity, area));
        let mut j = 0;
        loop {
            if let Some(indexed) = &mut scan {
                j = indexed.next_from(j, l.dropped().len());
            }
            let Some(e) = l.dropped().get(j) else {
                break;
            };
            j += 1;
            if !e.position.is_finite() {
                continue;
            }
            let d = e.position.distance_squared(m.position);
            // Distance/box gates before the live check (see
            // `sense_candidate_live`): a far or beaten drop
            // pays no identifier parse.
            if !sense_candidate_live(
                d,
                best.map(|(b, _)| b),
                || e.bounds().intersects(area),
                || live_drop(e),
            ) {
                continue;
            }
            let item = &e.stack.item;
            let wants = wants_item(l.items(), picks_up, requested, item);
            // Fit and sight only for a wanted drop (see
            // `sense_drop_accepted`): an unwanted drop in the
            // sensor box pays neither the inventory scan nor
            // the ray.
            let accepted = sense_drop_accepted(
                wants,
                || {
                    villager::ext(m).is_none_or(|x| {
                        x.can_add(
                            &e.stack,
                            stack_max_stack(&e.stack, l.item_max_stack(item)),
                        )
                    })
                },
                || {
                    // ItemEntity's eye height is 0.2125.
                    let at = Vec3::new(
                        e.position.x,
                        e.position.y + ItemEntity::EYE_HEIGHT,
                        e.position.z,
                    );
                    w.line_of_sight(eye, at)
                },
            );
            if accepted {
                best = Some((d, e.position));
                if sense_best_final(d) {
                    break;
                }
            }
        }
        found.push((i, best.map(|(_, p)| [p.x, p.y, p.z])));
    }
    if let Some(areas) = retained.take() {
        *l.parts().item_areas = areas;
    }
    for (i, at) in found {
        villager_brain::set_wanted_item(&mut l.parts().mobs[i], at);
    }
}

/// Villagers the pickup pass visits, first row per id (the
/// `villager_index` row), snapshotted with that row as a
/// `hinted_row` hint before any host runs. The grief/take
/// hosts may reorder or shrink `mobs` mid-pass; walking a
/// fixed index range then slides an unvisited villager
/// behind the loop index and skips its pickup for the tick.
/// Resolving each id as its turn comes visits every
/// villager present at pass start exactly once, wherever
/// the hosts moved it, and the verified hint keeps that
/// resolve O(1) while the row is unmoved instead of a full
/// `mobs` scan per villager (and again per drop below).
fn pickup_candidates(mobs: &[Mob]) -> Vec<(u32, usize)> {
    let mut seen = SeenIds::new(mobs.len());
    let mut candidates = Vec::new();
    for (row, m) in mobs.iter().enumerate() {
        if m.species() != Species::Villager || !seen.insert(m.id) {
            continue;
        }
        candidates.push((m.id, row));
    }
    candidates
}

/// Whether a villager may pick up under the griefing rule,
/// and whether the `entity_grief` host ran to answer it.
/// `grief` is lazy: unhooked, no mod listens and the host's
/// answer is the rule itself (the `grief_hooked` contract),
/// so asking it per awake ticked villager per loot tick —
/// and then re-resolving the row and re-running the
/// awake/ticked gate against a host that cannot have moved
/// anything — paid a row verify, an awake gate and a
/// `ticked` hash lookup for every villager, every tick, in
/// the default build where nothing overrides either hook.
/// Hooked, the host answers (it may deny despite the rule,
/// or allow despite it) and the caller re-resolves exactly
/// as before.
fn pickup_grief_gate(
    griefing: bool,
    hooked: bool,
    grief: impl FnOnce() -> bool,
) -> (bool, bool) {
    if hooked {
        (grief(), true)
    } else {
        (griefing, false)
    }
}

/// Whether the pickup loop must re-resolve the villager's
/// row, re-run its awake/ticked gate and re-measure its
/// position and size before the next drop. Only the take
/// and discard hosts can move, kill, remove, sleep or
/// resize the villager mid-loop; between hosts nothing in
/// the loop mutates the mob (the extension inventory add
/// touches neither row, position, size nor sleep), so the
/// row/position/size measured after the grief host — or
/// after the last take/discard — stay exact for every
/// drop scanned in between. Re-checking unconditionally
/// paid a row verify, an awake gate, a `ticked` hash
/// lookup and two `dims()` walks (width and height) for
/// every scanned drop, most of them rejected unwanted or
/// unfit without any host ever running.
#[derive(Default)]
struct PickupRecheck {
    host_ran: bool,
}

impl PickupRecheck {
    fn host_ran(&mut self) {
        self.host_ran = true;
    }

    /// Consume the pending recheck: true exactly once
    /// after a host ran, however many ran since the last
    /// drop, and never before the first host.
    fn take(&mut self) -> bool {
        std::mem::take(&mut self.host_ran)
    }
}

/// `Mob.aiStep` item pickup for villagers (`InventoryCarrier`): food,
/// seeds and what their profession wants, from within a block.
pub fn villager_pickups<L: VillagerLevel + ?Sized>(l: &mut L) {
    // Live Bedrock caller chain: horizon_mob_loot_tick ->
    // DirectHorizonGameplay::villager_pickups -> here. Arm and
    // run the Horizon item sensor on its 20-tick cadence before
    // the pickup gates: sensing is brain work, not griefing,
    // and an empty drop list must clear a stale wanted item.
    // The sensed position lands in villager ext `wanted_item`;
    // src/entities.rs seeds ext from brain `wanted_item` at
    // sync-in, writes it back in apply_back, and mob_ai_inner
    // walks the villager to it (GoToWantedItem, see header).
    let now = l.parts().world.game_time;
    // One picks-up tag for both phases of this pass (see
    // `picks_up_tag`): sense builds it if a sensor is due,
    // pickup reuses it instead of cloning the tag again.
    // Arming rides the sensor pass's own scan (see
    // `item_scan_arm_and_take`); pickup itself still
    // gates sleep below.
    let mut picks_up_cache = None;
    villager_item_sense(l, now, &mut picks_up_cache);
    let griefing = l.mob_griefing();
    if l.dropped().is_empty() {
        return;
    }
    // Asked once per pass, not per villager: unhooked, the
    // per-villager grief gate is the rule alone and no host
    // runs to re-resolve against (see `pickup_grief_gate`).
    let hooked = l.grief_hooked();
    if !griefing && !hooked {
        return;
    }
    // Snapshots on first need (see `lazy_snapshot`): the
    // sense phase's built tag, if any, is taken over as-is
    // (`Some(None)` — tag absent — is reused, not rebuilt);
    // otherwise neither snapshot is built until an awake,
    // ticked candidate actually reaches the grief gate.
    let mut picks_up: Option<PicksUpTag> = picks_up_cache.take();
    let mut professions = None;
    // A villager with no item near skips its scan; one near an item scans
    // the items of the cells it meets as before, testing the cheap reach
    // first: a server's villagers and dropped items each run into the
    // hundreds or thousands.
    // The level's retained cells, rebuilt from the items as they lie now.
    l.parts().item_areas.invalidate();
    // Candidates snapshotted first (see
    // `pickup_candidates`): each villager is re-resolved by
    // id from its verified row hint, so a grief/take host
    // that reorders or shrinks `mobs` mid-pass skips nobody,
    // a duplicated row never picks up a second copy of the
    // drops, and an unmoved row costs no full scan.
    for (id, hint) in pickup_candidates(l.mobs()) {
        let Some(mut i) = villager_row(l.mobs(), hint, id) else {
            continue;
        };
        let p = l.parts();
        let m = &p.mobs[i];
        // Sleeping villagers neither sense (above) nor pick
        // up: the shadow level syncs `state.sleeping` into
        // `extra.ints[1]` and ticks sleeping villagers, so
        // without this gate bread dropped on the bed is
        // taken in its sleep, unlike the fallback `pickups`.
        if !awake_villager(m) || !p.ticked.contains(&id) {
            continue;
        }
        // First awake, ticked candidate builds the pass
        // snapshots, before the grief host below can run
        // (see `lazy_snapshot`); later candidates reuse them.
        let picks_up = lazy_snapshot(&mut picks_up, || l.villager_picks_up());
        let professions = lazy_snapshot(&mut professions, || l.stations().professions.clone());
        let (may_grief, grief_host_ran) =
            pickup_grief_gate(griefing, hooked, || l.entity_grief(id, griefing));
        if !may_grief {
            continue;
        }
        // The grief host may have reordered, shrunk, killed,
        // removed or put to sleep the villager (the take host
        // below may do the same between drops): re-resolve its
        // row and re-gate after each host, and measure reach
        // from where it stands now, never the pre-host index or
        // position — a stale index panics past a shrunk list or
        // reads another villager's profession requests, and a
        // dead/sleeping villager kept taking the rest of the
        // drops at its old spot. Between hosts the measured
        // row/position/size cannot change (see
        // `PickupRecheck`), so rejected drops skip the
        // re-resolve, gate and re-measure entirely. Unhooked
        // no grief host ran at all (see `pickup_grief_gate`),
        // so the row/gate just checked above stand as they are.
        if grief_host_ran {
            let Some(row) = villager_row(l.mobs(), i, id) else {
                continue;
            };
            i = row;
            if !awake_villager(&l.mobs()[i]) || !l.parts().ticked.contains(&id) {
                continue;
            }
        }
        let (mut pos, mut half, mut top) = {
            let m = &l.mobs()[i];
            (
                m.position,
                f64::from(m.width()) / 2.0 + 1.0,
                f64::from(m.height()),
            )
        };
        let reach = horizon_core::geometry::Aabb::new(
            Vec3::new(pos.x - half, pos.y - 0.25, pos.z - half),
            Vec3::new(pos.x + half, pos.y + top, pos.z + half),
        );
        let mut scan = {
            let p = l.parts();
            p.item_areas.scan(p.dropped, p.next_entity, reach)
        };
        if scan.is_empty() {
            continue;
        }
        let mut j = 0;
        // No host has run since the grief-host re-gate and
        // measure above, so the first drops reuse them; a
        // take/discard host arms the recheck for the next.
        let mut recheck = PickupRecheck::default();
        loop {
            if recheck.take() {
                // The take/discard host may have moved this
                // villager in `mobs`: items land in its
                // current row, never whatever row slid into
                // the stale index, and reach is measured
                // from where it stands now.
                let Some(row) = villager_row(l.mobs(), i, id) else {
                    break;
                };
                i = row;
                if !awake_villager(&l.mobs()[i]) || !l.parts().ticked.contains(&id) {
                    break;
                }
                let m = &l.mobs()[i];
                pos = m.position;
                half = f64::from(m.width()) / 2.0 + 1.0;
                top = f64::from(m.height());
            }
            j = scan.next_from(j, l.dropped().len());
            let Some(e) = l.dropped().get(j) else {
                break;
            };
            let near = (e.position.x - pos.x).abs() <= half
                && (e.position.z - pos.z).abs() <= half
                && e.position.y >= pos.y - 0.25
                && e.position.y <= pos.y + top;
            // Profession requests from the current row, and
            // only for a drop the cheap gates pass (see
            // `pickup_drop_wanted`): a take host that
            // re-professioned the villager must not leave it
            // taking the old profession's wares.
            let wanted = pickup_drop_wanted(near, e.pickup_delay, || live_drop(e), || {
                let requested = villager::requested_items(&l.mobs()[i], professions);
                wants_item(l.items(), picks_up, requested, &e.stack.item)
            });
            if !wanted {
                j += 1;
                continue;
            }
            let stack = l.dropped()[j].stack.clone();
            let max = stack_max_stack(&stack, l.item_max_stack(&stack.item));
            if !villager::ext_mut(&mut l.parts().mobs[i]).can_add(&stack, max) {
                j += 1;
                continue;
            }
            let before = l.dropped()[j].clone();
            let before_id = before.id;
            let rest = villager::ext_mut(&mut l.parts().mobs[i]).add_item(stack, max);
            if rest.as_ref().is_none_or(|r| r.count < before.stack.count) {
                let id = l.mobs()[i].id;
                l.take(id, before.clone());
                recheck.host_ran();
            }
            // The take host may have shrunk/reordered
            // `dropped`: discard/write back the row still
            // carrying this item entity, or nothing if the
            // host already removed it — never the stale index
            // unverified, and never a duplicate id elsewhere
            // in its place (see `pickup_writeback_row`).
            let Some(row) = pickup_writeback_row(l.dropped(), j, &before) else {
                // No writeback row: if a row carrying the
                // taken id still sits at the hint (the host
                // swapped/resized its stack, or a duplicate
                // slid in), skip past it so it is not taken
                // twice this pass; if the list shrank past
                // the hint, the row now there is unscanned
                // and the loop re-reads it.
                if l.dropped().get(j).is_some_and(|e| e.id == before_id) {
                    j += 1;
                }
                continue;
            };
            match rest {
                None => {
                    l.discard_item(row);
                    recheck.host_ran();
                    scan.removed(row);
                    j = row;
                }
                Some(rest) => {
                    l.parts().dropped[row].stack.count = rest.count;
                    j = row + 1;
                }
            }
        }
    }
}

fn apply_hurt_gossip(villager_mob: &mut Mob, hits: &[(Who, [i32; 4])]) -> usize {
    let alive = villager_mob.alive();
    let e = villager::ext_mut(villager_mob);
    let mut angry = 0;
    for &(attacker, uuid) in hits {
        e.gossips.add(
            uuid,
            GossipType::MinorNegative,
            gossip::REPUTATION_CHANGE_PER_EVENT,
        );
        if alive && attacker == Who::Player {
            angry += 1;
        }
    }
    angry
}

/// `Villager.setLastHurtByMob` and `ServerLevel.onReputationEvent`: each
/// accepted hit counts against that hit's attacker with the villager that was
/// hit, and player hits on a living villager emit the angry-villager event.
pub fn villager_reputation_tick<L: VillagerLevel + ?Sized>(l: &mut L) {
    let mut angry = Vec::new();
    // Ids snapshotted first (see `pending_reputation_ids`):
    // each villager is re-resolved by id from its verified
    // row hint, so a host that reorders/shrinks `mobs`
    // mid-pass skips nobody and an unmoved row costs no
    // full `villager_index` scan.
    for (at, hint) in pending_reputation_ids(l.mobs()) {
        let Some(i) = villager_row(l.mobs(), hint, at) else {
            continue;
        };
        if l.mobs()[i].removed
            || !villager::ext(&l.mobs()[i]).is_some_and(|e| !e.pending_hurt_by.is_empty())
        {
            continue;
        }
        let pending =
            std::mem::take(&mut villager::ext_mut(&mut l.parts().mobs[i]).pending_hurt_by);
        let resolved: Vec<(Who, [i32; 4])> = pending
            .into_iter()
            .filter_map(|(attacker, stamped)| {
                // A player hit stamped when it landed names its own attacker;
                // only an unstamped one falls back to the victim's last
                // remembered player credit.
                let uuid = match attacker {
                    Who::Player => stamped.or_else(|| l.hurt_by_uuid(at, attacker)),
                    Who::Mob(_) => l.hurt_by_uuid(at, attacker),
                };
                uuid.map(|uuid| (attacker, uuid))
            })
            .collect();
        // The `hurt_by_uuid` host may have reordered, shrunk or
        // removed rows since the queue was taken: gossip lands
        // on the villager's current row, never the stale index
        // (which could now hold another mob, or nothing), and
        // a villager the host removed takes no gossip or
        // angry event from outside the level.
        let Some(i) = villager_row(l.mobs(), i, at) else {
            continue;
        };
        if l.mobs()[i].removed {
            continue;
        }
        let count = apply_hurt_gossip(&mut l.parts().mobs[i], &resolved);
        angry.extend(std::iter::repeat_n(at, count));
    }
    // Villager.setLastHurtByMob: entity event 13.
    for id in angry {
        l.mob_event_particles(id, 13);
    }
}

/// `Villager.tellWitnessesThatIWasMurdered`: the villagers that saw a
/// player kill one remember it as a major wrong.
/// `killer` is the guest connection that last hurt it (None: the host).
pub fn villager_murdered<L: VillagerLevel + ?Sized>(
    l: &mut L,
    victim: &Mob,
    by_player: bool,
    killer: Option<u32>,
) {
    if victim.species() != Species::Villager || !by_player {
        return;
    }
    let Some(uuid) = l.player_uuid_of(killer) else {
        return;
    };
    let snapshot: Vec<_> = l.mobs().iter().map(|m| m.seen(None, l.items())).collect();
    let witnesses =
        villager_brain::murder_witnesses(&mut victim.clone(), &l.mob_world_seen(&snapshot));
    // No host runs between resolving the rows and stamping
    // the gossip, so the rows stay put for the loop below.
    for row in murder_witness_rows(l.mobs(), &witnesses) {
        villager::ext_mut(&mut l.parts().mobs[row]).gossips.add(
            uuid,
            GossipType::MajorNegative,
            gossip::REPUTATION_CHANGE_PER_EVENT,
        );
    }
}

/// Rows a murder's major-negative gossip lands on, in witness
/// order: per distinct witness id, the first row that is a
/// living, present villager carrying it. The witness row
/// itself, not any row sharing its id: a phantom/non-villager/
/// dead first row must not absorb the gossip (or gain a
/// villager extension) while the real witness remembers
/// nothing, and one villager takes one major-negative however
/// often its id is listed. Resolved in one `mobs` scan: the
/// witness list is every living villager in the snapshot, so
/// a fresh `find` per witness paid O(V * M) per murder — a
/// village of thousands paid millions of row checks for one
/// death — where this pays O(V + M) and stops once every
/// witness is placed.
fn murder_witness_rows(mobs: &[Mob], witnesses: &[u32]) -> Vec<usize> {
    let mut seen = SeenIds::new(witnesses.len());
    let mut slot: FxHashMap<u32, usize> =
        FxHashMap::with_capacity_and_hasher(witnesses.len(), Default::default());
    let mut rows = Vec::new();
    for &id in witnesses {
        if seen.insert(id) {
            slot.insert(id, rows.len());
            rows.push(usize::MAX);
        }
    }
    let mut remaining = rows.len();
    for (row, m) in mobs.iter().enumerate() {
        if remaining == 0 {
            break;
        }
        if m.species() != Species::Villager || !m.alive() || m.removed {
            continue;
        }
        if let Some(&at) = slot.get(&m.id) {
            if rows[at] == usize::MAX {
                rows[at] = row;
                remaining -= 1;
            }
        }
    }
    rows.retain(|&row| row != usize::MAX);
    rows
}

/// Retain the accepted trade's actual player until the eligible mob AI
/// phase, including across menu close. XP and rewards stay in the session.
#[cfg(test)]
pub fn villager_trade_pending<L: VillagerLevel + ?Sized>(l: &mut L, id: u32) {
    // Canonical gated stamp in villager_level: fail-closed
    // pending player (no acting guest / corrupt Some(0)
    // records nobody), adult-awake gate, and no extension
    // minted just to stamp. Still test-only: no production
    // trade caller constructs the level for a player yet.
    l.record_pending_trade_player(id);
}

/// `Villager.getPlayerReputation` of the local player.
#[cfg(test)]
pub fn villager_reputation<L: VillagerLevel + ?Sized>(l: &L, id: u32) -> i32 {
    let Some(uuid) = l.host_uuid() else {
        return 0;
    };
    l.villager_reputation_of(id, uuid)
}

/// `Villager.getPlayerReputation` of the player `uuid`.
#[cfg(test)]
pub fn villager_reputation_of<L: VillagerLevel + ?Sized>(l: &L, id: u32, uuid: [i32; 4]) -> i32 {
    l.villager_index(id)
        .and_then(|i| villager::ext(&l.mobs()[i]))
        .map_or(0, |e| e.gossips.reputation(uuid))
}

/// `AbstractBedBlock.kickVillagerOutOfBed`: the first sleeping villager
/// whose box touches the bed's head block wakes up
/// (`Villager.stopSleeping`). Whether one did.
#[cfg(test)]
pub fn kick_villager_out_of_bed<L: VillagerLevel + ?Sized>(l: &mut L, head: [i32; 3]) -> bool {
    let Some(i) = kick_target(l.mobs(), head) else {
        return false;
    };
    let id = l.mobs()[i].id;
    l.wake_villager(id);
    true
}

/// The row a bed kick wakes, if any: the first sleeping
/// villager whose box touches the bed's head block. Only the
/// first row of each id is the villager — it is the row
/// `wake_villager` resolves by id and the row `villager_index`
/// reads — so a duplicate row behind it is never the target:
/// letting a dead/removed first row pass the id through to a
/// sleeping duplicate reported a successful kick while
/// `wake_villager` cleared the dead row's flag and the
/// occupant stayed asleep. A dead/removed canonical row
/// likewise absorbs nothing: it is not kicked, and no other
/// row takes its place.
#[cfg(test)]
fn kick_target(mobs: &[Mob], head: [i32; 3]) -> Option<usize> {
    let min = Vec3::new(f64::from(head[0]), f64::from(head[1]), f64::from(head[2]));
    let max = Vec3::new(min.x + 1.0, min.y + 1.0, min.z + 1.0);
    let mut seen = SeenIds::new(mobs.len());
    mobs.iter().position(|m| {
        if m.species() != Species::Villager || !seen.insert(m.id) {
            return false;
        }
        m.alive()
            && !m.removed
            && villager::sleeping(m)
            && m.bounds().intersects_corners(min, max)
    })
}

/// `Villager.getBreedOffspring`: sets the child's type, clears its profession,
/// marks its data finalized, and sets baby age and claimed bed.
#[cfg(test)]
fn init_bred_child(child: &mut Mob, variant: u8, bed: [i32; 3]) {
    child.extra.variant = variant;
    child.extra.profession = Default::default();
    child.extra.age = -24000;
    child.extra.bed = Some(bed);
    villager::ext_mut(child).data_finalized = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_client::{
        health::TestLevel,
        mobs::{Anim, Brain, Damage, DamageKind, MobType, Part},
    };
    use std::sync::Arc;

    fn test_mob_type(id: &str, species: Species) -> Arc<MobType> {
        Arc::new(MobType {
            shadow: None,
            id: id.into(),
            species,
            width: 0.6,
            height: 1.95,
            eye_height: 1.62,
            category: "misc".into(),
            max_health: 20.0,
            speed: 0.5,
            flying_speed: 0.4,
            attack_damage: 0.0,
            attack_knockback: 0.0,
            follow_range: 48.0,
            step_height: 0.6,
            armor: 0.0,
            armor_toughness: 0.0,
            knockback_resistance: 0.0,
            jump_strength: 0.42,
            attributes: Arc::default(),
            item_stack_limits: Arc::default(),
            attribute_bounds: Default::default(),
            gravity: 0.08,
            safe_fall_distance: 3.0,
            fall_damage_multiplier: 1.0,
            water_efficiency: 0.0,
            water_slowdown: 0.8,
            air_speed: 0.02,
            baby_scale: 0.5,
            head_rot_speed: 10.0,
            max_head_x_rot: 40.0,
            max_head_y_rot: 75.0,
            ambient_interval: 80,
            flags: Default::default(),
            model: Arc::new(Part {
                name: "root".into(),
                pose: [0.0; 9],
                polygons: Vec::new(),
                children: Vec::new(),
            }),
            layers: Default::default(),
            texture: String::new(),
            brain: Brain::Passive,
            anim: Anim::Humanoid { zombie_arms: false },
            sounds: ["entity.villager.ambient"; 3],
            sound_overrides: Default::default(),
            food: Arc::default(),
            tempt: Arc::default(),
            passenger_attachments: Vec::new(),
        })
    }

    #[test]
    fn bonemeal_writeback_never_clobbers_a_changed_inventory() {
        let inv = vec![
            ItemStack::new("minecraft:wheat", 9),
            ItemStack::new("minecraft:bone_meal", 3),
        ];
        let meal = ItemStack::new("minecraft:bone_meal", 3);
        // Unchanged: original slot.
        assert_eq!(bonemeal_writeback_slot(&inv, 1, &meal), Some(1));
        // Reordered by the host: found by the whole stack.
        assert_eq!(bonemeal_writeback_slot(&inv, 0, &meal), Some(1));
        // Host spent/shrunk it: no writeback, wheat untouched.
        assert_eq!(
            bonemeal_writeback_slot(&inv, 1, &ItemStack::new("minecraft:bone_meal", 4)),
            None
        );
        assert_eq!(
            bonemeal_writeback_slot(&[], 0, &ItemStack::new("minecraft:bone_meal", 1)),
            None
        );
    }

    #[test]
    fn bonemeal_writeback_refuses_a_same_item_count_component_swap() {
        use horizon_core::nbt::Tag;
        let meal = ItemStack::new("minecraft:bone_meal", 3);
        // Same item and count, different damage: the host's
        // stack, not the decremented clone's slot — writing
        // back would destroy it.
        let mut damaged = meal.clone();
        damaged.damage = 1;
        assert_eq!(bonemeal_writeback_slot(&[damaged], 0, &meal), None);
        // Same item and count, patched components likewise;
        // the untouched identical stack behind it is the
        // writeback slot instead.
        let mut patched = meal.clone();
        patched
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(16)));
        assert_eq!(
            bonemeal_writeback_slot(&[patched, meal.clone()], 0, &meal),
            Some(1)
        );
        // A patched original still writes back to itself.
        let mut patched = meal.clone();
        patched
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(16)));
        assert_eq!(
            bonemeal_writeback_slot(std::slice::from_ref(&patched), 0, &patched),
            Some(0)
        );
    }

    #[test]
    fn item_scan_cadence_is_twenty_ticks_staggered_by_id() {
        for id in [0_u32, 1, 19, 20, 12345] {
            let due: Vec<i64> = (0..60).filter(|&t| item_scan_due(t, id)).collect();
            assert_eq!(due.len(), 3, "id {id} scans once per 20 ticks");
            assert!(due.windows(2).all(|w| w[1] - w[0] == 20));
        }
        // Neighbouring ids do not all scan on the same tick.
        assert!(!item_scan_due(0, 1) && item_scan_due(0, 20));
        assert!(item_scan_due(-20, 0));
        // Corrupt clock extremes reduce, never overflow:
        // i64::MAX is 7 mod 20, i64::MIN is 12 mod 20.
        assert!(item_scan_due(i64::MAX, 13));
        assert!(!item_scan_due(i64::MAX, 0));
        assert!(item_scan_due(i64::MIN, 8));
        assert!(!item_scan_due(i64::MIN, u32::MAX));
    }

    #[test]
    fn item_scan_ticked_lookup_only_for_due_or_armed_villagers() {
        use std::cell::Cell;
        let lookups = Cell::new(0);
        let ticked = |yes: bool| {
            lookups.set(lookups.get() + 1);
            yes
        };
        let mut m = Mob::new(
            1,
            test_mob_type("minecraft:villager", Species::Villager),
            Vec3::ZERO,
            0.0,
        );
        // Id 1 is due at tick 19, not tick 0. Not due and
        // nothing armed: no ticked lookup, no extension minted.
        assert!(!item_scan_arm_and_take(&mut m, 0, || ticked(true)));
        assert_eq!(lookups.get(), 0);
        assert!(villager::ext(&m).is_none());
        // Due but unticked: looked up once, not armed, and
        // still no extension minted just to refuse.
        assert!(!item_scan_arm_and_take(&mut m, 19, || ticked(false)));
        assert_eq!(lookups.get(), 1);
        assert!(villager::ext(&m).is_none());
        // Due and ticked: armed and consumed in the one
        // visit, with the single lookup the old separate
        // arm scan plus take paid twice for.
        assert!(item_scan_arm_and_take(&mut m, 19, || ticked(true)));
        assert_eq!(lookups.get(), 2);
        assert!(!villager::ext(&m).is_some_and(|e| e.scan_items));
        // A scan armed before its due tick, met unticked
        // on that tick, stays armed for the next pass.
        villager::ext_mut(&mut m).scan_items = true;
        assert!(!item_scan_arm_and_take(&mut m, 19, || ticked(false)));
        assert_eq!(lookups.get(), 3);
        assert!(villager::ext(&m).is_some_and(|e| e.scan_items));
        // Not due but armed and ticked: consumed exactly once.
        assert!(item_scan_arm_and_take(&mut m, 0, || ticked(true)));
        assert_eq!(lookups.get(), 4);
        assert!(!villager::ext(&m).is_some_and(|e| e.scan_items));
        assert!(!item_scan_arm_and_take(&mut m, 0, || ticked(true)));
        assert_eq!(lookups.get(), 4);
        // A sleeper is armed and consumed too, so the
        // sensor pass clears its stale wanted item.
        m.extra.ints[1] = 1;
        assert!(villager::sleeping(&m));
        assert!(item_scan_arm_and_take(&mut m, 19, || ticked(true)));
        assert_eq!(lookups.get(), 5);
        m.extra.ints[1] = 0;
        // A dead villager is not armed on its due tick...
        m.health = 0.0;
        assert!(!item_scan_arm_and_take(&mut m, 19, || ticked(true)));
        assert_eq!(lookups.get(), 5);
        assert!(!villager::ext(&m).is_some_and(|e| e.scan_items));
        // ...but a scan armed before death is still
        // consumed, so the caller clears, not senses.
        villager::ext_mut(&mut m).scan_items = true;
        assert!(item_scan_arm_and_take(&mut m, 19, || ticked(true)));
        assert_eq!(lookups.get(), 6);
        assert!(!villager::ext(&m).is_some_and(|e| e.scan_items));
    }

    #[test]
    fn awake_gate_excludes_sleeping_dead_and_non_villagers() {
        let mut m = Mob::new(
            1,
            test_mob_type("minecraft:villager", Species::Villager),
            Vec3::ZERO,
            0.0,
        );
        assert!(awake_villager(&m), "awake living villager works");
        m.extra.ints[1] = 1;
        assert!(villager::sleeping(&m));
        assert!(!awake_villager(&m), "no meet/composter/pickup from bed");
        m.extra.ints[1] = 0;
        m.removed = true;
        assert!(!awake_villager(&m), "removed villager does no awake work");
        m.removed = false;
        m.health = 0.0;
        assert!(!awake_villager(&m), "dead villager does no awake work");
        let zombie = Mob::new(
            2,
            test_mob_type("minecraft:zombie", Species::Zombie),
            Vec3::ZERO,
            0.0,
        );
        assert!(!awake_villager(&zombie));
    }

    #[test]
    fn adult_gate_excludes_babies_but_awake_gate_does_not() {
        let mut m = Mob::new(
            1,
            test_mob_type("minecraft:villager", Species::Villager),
            Vec3::ZERO,
            0.0,
        );
        assert!(adult_awake_villager(&m));
        m.extra.age = -24000;
        assert!(m.is_baby());
        assert!(awake_villager(&m), "babies still sense/pick up");
        assert!(!adult_awake_villager(&m), "no meet/work/breed/trade as a baby");
    }

    #[test]
    fn golem_initiator_must_be_an_awake_adult_not_a_baby() {
        let mut m = Mob::new(
            1,
            test_mob_type("minecraft:villager", Species::Villager),
            Vec3::new(0.5, 64.0, 0.5),
            0.0,
        );
        villager::ext_mut(&mut m).last_slept = Some(0);
        assert!(golem_initiator(&m), "awake adult initiates the summon");
        // A baby that slept recently wants a golem and counts
        // toward the quorum, but its play brain never runs
        // SpawnGolemIfNeeded: five such babies summon nothing
        // until an adult initiates.
        m.extra.age = -24000;
        assert!(m.is_baby());
        assert!(awake_villager(&m));
        assert!(!golem_initiator(&m), "baby cannot initiate a summon");
        // Sleeping adult likewise initiates nothing from bed.
        m.extra.age = 0;
        m.extra.ints[1] = 1;
        assert!(!golem_initiator(&m));
    }

    #[test]
    fn birth_bed_must_be_within_the_make_love_search_radius() {
        let at = |x: f64, y: f64, z: f64| Vec3::new(x, y, z);
        // At the radius in any direction: the bed counts.
        assert!(birth_bed_in_range(at(0.5, 64.0, 0.5), [48, 64, 0]));
        assert!(birth_bed_in_range(at(0.5, 64.0, 0.5), [0, 64, -48]));
        assert!(birth_bed_in_range(at(10.5, 64.0, 10.5), [10, 64, 10]));
        // Block positions, not exact ones: 48.9 floors to 48.
        assert!(birth_bed_in_range(at(48.9, 64.0, 0.5), [0, 64, 0]));
        // One block past it, or past it diagonally: no birth bed.
        assert!(!birth_bed_in_range(at(0.5, 64.0, 0.5), [49, 64, 0]));
        assert!(!birth_bed_in_range(at(0.5, 64.0, 0.5), [34, 64, 34]));
        // Corrupt extremes refuse instead of overflowing.
        assert!(!birth_bed_in_range(
            at(f64::from(i32::MIN), 0.0, 0.0),
            [i32::MAX, 0, 0]
        ));
        assert!(!birth_bed_in_range(at(f64::NAN, 64.0, 0.5), [0, 64, 0]));
        // Past the i32 range the block cast saturates: a
        // parent at x = 3e9 is not beside a bed on i32::MAX
        // (nor -3e9 beside i32::MIN), however the cast reads.
        assert!(!birth_bed_in_range(
            at(3_000_000_000.5, 64.0, 0.5),
            [i32::MAX, 64, 0]
        ));
        assert!(!birth_bed_in_range(
            at(-3_000_000_000.5, 64.0, 0.5),
            [i32::MIN, 64, 0]
        ));
        // Standing in the i32::MAX block itself still counts.
        assert!(birth_bed_in_range(
            at(f64::from(i32::MAX) + 0.5, 64.0, 0.5),
            [i32::MAX, 64, 0]
        ));
    }

    #[test]
    fn kick_target_is_the_row_wake_villager_resolves() {
        let sleeper = |id: u32| {
            let mut m = Mob::new(
                id,
                test_mob_type("minecraft:villager", Species::Villager),
                Vec3::new(0.5, 64.0, 0.5),
                0.0,
            );
            m.extra.ints[1] = 1;
            m
        };
        // The sleeping occupant is kicked.
        assert_eq!(kick_target(&[sleeper(1)], [0, 64, 0]), Some(0));
        // Awake, or sleeping away from this bed: nobody.
        let mut awake = sleeper(1);
        awake.extra.ints[1] = 0;
        assert_eq!(kick_target(&[awake], [0, 64, 0]), None);
        assert_eq!(kick_target(&[sleeper(1)], [8, 64, 8]), None);
        // A dead canonical row blocks its sleeping duplicate:
        // wake_villager(id) would clear the dead row, so the
        // kick must not claim the duplicate woke.
        let mut dead = sleeper(1);
        dead.health = 0.0;
        assert_eq!(kick_target(&[dead, sleeper(1)], [0, 64, 0]), None);
        let mut removed = sleeper(1);
        removed.removed = true;
        assert_eq!(kick_target(&[removed, sleeper(1)], [0, 64, 0]), None);
        // A different villager behind the dead row still kicks.
        let mut dead = sleeper(1);
        dead.health = 0.0;
        assert_eq!(kick_target(&[dead, sleeper(2)], [0, 64, 0]), Some(1));
    }

    #[test]
    fn composter_work_requires_standing_at_the_job_site() {
        let farmer_at = |p: Vec3| {
            Mob::new(
                1,
                test_mob_type("minecraft:villager", Species::Villager),
                p,
                0.0,
            )
        };
        // Beside, diagonally beside, and on top of the
        // composter: WorkAtPoi reach (block closer than 2).
        assert!(composter_in_reach(
            &farmer_at(Vec3::new(1.5, 64.0, 0.5)),
            [0, 64, 0]
        ));
        assert!(composter_in_reach(
            &farmer_at(Vec3::new(1.5, 64.0, 1.5)),
            [0, 64, 0]
        ));
        assert!(composter_in_reach(
            &farmer_at(Vec3::new(0.5, 65.0, 0.5)),
            [0, 64, 0]
        ));
        // Two blocks away, or across the village at the bell:
        // no remote bread-making or composting.
        assert!(!composter_in_reach(
            &farmer_at(Vec3::new(2.5, 64.0, 0.5)),
            [0, 64, 0]
        ));
        assert!(!composter_in_reach(
            &farmer_at(Vec3::new(40.5, 64.0, 0.5)),
            [0, 64, 0]
        ));
        // Corrupt extremes refuse instead of overflowing.
        assert!(!composter_in_reach(
            &farmer_at(Vec3::new(f64::from(i32::MIN), 64.0, 0.5)),
            [i32::MAX, 64, 0]
        ));
        // Past the i32 range the block cast saturates: a
        // farmer at x = 3e9 is not at a composter on
        // i32::MAX (nor -3e9 at i32::MIN, nor 3e9 up at a
        // composter on i32::MAX), however the cast reads.
        assert!(!composter_in_reach(
            &farmer_at(Vec3::new(3_000_000_000.5, 64.0, 0.5)),
            [i32::MAX, 64, 0]
        ));
        assert!(!composter_in_reach(
            &farmer_at(Vec3::new(-3_000_000_000.5, 64.0, 0.5)),
            [i32::MIN, 64, 0]
        ));
        assert!(!composter_in_reach(
            &farmer_at(Vec3::new(0.5, 3_000_000_000.5, 0.5)),
            [0, i32::MAX, 0]
        ));
        // Standing in the i32::MAX block itself still counts.
        assert!(composter_in_reach(
            &farmer_at(Vec3::new(f64::from(i32::MAX) + 0.5, 64.0, 0.5)),
            [i32::MAX, 64, 0]
        ));
    }

    #[test]
    fn villager_row_survives_a_reordering_host() {
        let row = |id: u32, species: Species| {
            let name = match species {
                Species::Villager => "minecraft:villager",
                _ => "minecraft:zombie",
            };
            Mob::new(id, test_mob_type(name, species), Vec3::ZERO, 0.0)
        };
        let mobs = vec![
            row(1, Species::Zombie),
            row(2, Species::Villager),
            row(3, Species::Villager),
        ];
        // Unmoved: the original row.
        assert_eq!(villager_row(&mobs, 1, 2), Some(1));
        // Host slid a zombie into the stale index: gossip
        // re-resolves to the villager's current row.
        assert_eq!(villager_row(&mobs, 0, 2), Some(1));
        // Host shrank the list past the stale index.
        assert_eq!(villager_row(&mobs, 99, 3), Some(2));
        // Villager gone, or only a zombie carries the id: none.
        assert_eq!(villager_row(&mobs, 1, 99), None);
        assert_eq!(villager_row(&mobs, 0, 1), None);
        // A duplicate row inserted ahead of the snapshotted
        // one does not steal the resolve: the hinted row is
        // the villager that was snapshotted, and gossip (or
        // pickup) landing on the duplicate would leave the
        // real villager's state untouched.
        let mobs = vec![row(2, Species::Villager), row(2, Species::Villager)];
        assert_eq!(villager_row(&mobs, 1, 2), Some(1));
    }

    #[test]
    fn hinted_row_keeps_the_taken_row_among_duplicate_ids() {
        // The drop taken from row 2 is discarded/written back
        // at row 2, not at the duplicate id in row 0: the old
        // first-match scan discarded the other drop and left
        // the taken one on the ground to be picked up again.
        let rows = [7, 8, 7];
        assert_eq!(hinted_row(&rows, 2, |id| *id == 7), Some(2));
        // A stale hint (another entry slid in, or the list
        // shrank past it) falls back to the first match.
        assert_eq!(hinted_row(&rows, 1, |id| *id == 7), Some(0));
        assert_eq!(hinted_row(&rows, 99, |id| *id == 7), Some(0));
        // Gone entirely: none, never a panic past the end.
        assert_eq!(hinted_row(&rows, 0, |id| *id == 9), None);
        assert_eq!(hinted_row::<i32>(&[], 0, |id| *id == 7), None);
    }

    #[test]
    fn bred_child_row_is_the_spawned_row_not_a_stale_duplicate() {
        let row = |id: u32, species: Species| {
            let name = match species {
                Species::Villager => "minecraft:villager",
                _ => "minecraft:zombie",
            };
            Mob::new(id, test_mob_type(name, species), Vec3::ZERO, 0.0)
        };
        // A pre-existing adult already carrying the spawned id
        // is not the child; the pushed-last villager row is.
        let mobs = vec![
            row(7, Species::Villager),
            row(8, Species::Villager),
            row(7, Species::Villager),
        ];
        assert_eq!(bred_child_row(&mobs, 7), Some(2));
        // A trailing non-villager with the id is not the child.
        let mobs = vec![row(7, Species::Villager), row(7, Species::Zombie)];
        assert_eq!(bred_child_row(&mobs, 7), Some(0));
        assert_eq!(bred_child_row(&mobs, 99), None);
    }

    #[test]
    fn birth_failure_events_target_parent_ids_not_stale_rows() {
        // Parent first, then partner, by the ids the caller
        // named: the first event's host may reorder or shrink
        // `mobs`, so the second target must not be read back
        // through the partner's pre-event row index (panic
        // past a shrunk list, or the event on an unrelated
        // mob that slid into the row).
        assert_eq!(birth_failure_event_ids(7, 9), [7, 9]);
        assert_eq!(birth_failure_event_ids(9, 7), [9, 7]);
    }

    #[test]
    fn golem_spawn_id_refuses_overflow_and_duplicates() {
        // `taken` is the caller's mob ids chained with its
        // dropped-item ids: entity ids are one namespace.
        assert_eq!(golem_spawn_id(100, [100].into_iter()), Some(101));
        assert_eq!(golem_spawn_id(100, [101].into_iter()), None);
        assert_eq!(golem_spawn_id(u32::MAX, [].into_iter()), None);
        // A drop carrying the next id refuses the summon even
        // when no mob does: checking mobs alone reissued the
        // drop's id to the golem under a stale counter, so a
        // later take/discard/sync by that id could land on
        // the wrong entity. A drop with any other id does not
        // block the summon.
        let mob_ids = [1, 2, 3];
        assert_eq!(golem_spawn_id(100, mob_ids.into_iter().chain([101])), None);
        assert_eq!(golem_spawn_id(100, mob_ids.into_iter().chain([99])), Some(101));
    }

    #[test]
    fn golem_quorum_counts_only_living_distinct_villagers() {
        let wanting = |id: u32| {
            let mut m = Mob::new(
                id,
                test_mob_type("minecraft:villager", Species::Villager),
                Vec3::new(0.5, 64.0, 0.5),
                0.0,
            );
            villager::ext_mut(&mut m).last_slept = Some(0);
            m
        };
        // One awake villager plus four dead ones that slept
        // recently is a quorum of one, not five.
        let mut mobs = vec![wanting(1)];
        for id in 2..=5 {
            let mut dead = wanting(id);
            dead.health = 0.0;
            mobs.push(dead);
        }
        assert_eq!(golem_summoner_ids(&mobs, 0, 100), vec![(1, 0)]);
        // Duplicated rows of one villager count once; a removed
        // row counts not at all.
        let mut removed = wanting(3);
        removed.removed = true;
        let mobs = vec![wanting(1), wanting(1), wanting(2), removed];
        assert_eq!(golem_summoner_ids(&mobs, 0, 100), vec![(1, 0), (2, 2)]);
        // Five living distinct villagers nearby do meet it.
        let mobs: Vec<_> = (1..=5).map(wanting).collect();
        assert_eq!(
            golem_summoner_ids(&mobs, 0, 100),
            vec![(1, 0), (2, 1), (3, 2), (4, 3), (5, 4)]
        );
        // The stamp list is not the helper's first five nearby
        // rows: five dead wanting villagers ahead of six living
        // ones hide none of them, and a duplicate of a living
        // summoner still stamps once. Truncating here left the
        // unstamped villagers wanting, so the next pass met
        // the quorum again and summoned another golem.
        let mut mobs: Vec<_> = (1..=5)
            .map(|id| {
                let mut dead = wanting(id);
                dead.health = 0.0;
                dead
            })
            .collect();
        mobs.extend((6..=11).map(wanting));
        mobs.push(wanting(6));
        assert_eq!(
            golem_summoner_ids(&mobs, 5, 100),
            vec![(6, 5), (7, 6), (8, 7), (9, 8), (10, 9), (11, 10)]
        );
    }

    #[test]
    fn golem_quorum_dead_row_does_not_hide_living_duplicate() {
        let wanting = |id: u32| {
            let mut m = Mob::new(
                id,
                test_mob_type("minecraft:villager", Species::Villager),
                Vec3::new(0.5, 64.0, 0.5),
                0.0,
            );
            villager::ext_mut(&mut m).last_slept = Some(0);
            m
        };
        // A dead, removed or non-finite row carrying an id is
        // not the villager: the living duplicate behind it is
        // the summoner, counted and stamped at its own row.
        // Marking the id seen on the dead row hid it from
        // both, so the quorum came up short and an unstamped
        // initiator summoned again on the next pass.
        let mut dead = wanting(2);
        dead.health = 0.0;
        let mut removed = wanting(3);
        removed.removed = true;
        let mut non_finite = wanting(4);
        non_finite.position = Vec3::new(f64::NAN, 64.0, 0.5);
        // The first living row is canonical: villager 5's
        // living row does not want a golem, so its wanting
        // duplicate behind it counts for nothing, and a
        // second living copy of summoner 2 counts once.
        let plain = Mob::new(
            5,
            test_mob_type("minecraft:villager", Species::Villager),
            Vec3::new(0.5, 64.0, 0.5),
            0.0,
        );
        let mobs = vec![
            wanting(1),
            dead,
            wanting(2),
            removed,
            wanting(3),
            non_finite,
            wanting(4),
            wanting(2),
            plain,
            wanting(5),
        ];
        assert_eq!(
            golem_summoner_ids(&mobs, 0, 100),
            vec![(1, 0), (2, 2), (3, 4), (4, 6)]
        );
    }

    #[test]
    fn golem_quorum_wants_and_area_gates_both_apply() {
        let villager = |id: u32, x: f64, wants: bool| {
            let mut m = Mob::new(
                id,
                test_mob_type("minecraft:villager", Species::Villager),
                Vec3::new(x, 64.0, 0.5),
                0.0,
            );
            if wants {
                villager::ext_mut(&mut m).last_slept = Some(0);
            }
            m
        };
        // The wants gate runs before the bounds/area gate, but
        // neither replaces the other: a wanting villager past
        // the initiator's inflated box and a non-wanting one
        // inside it are both out, a wanting one inside is in,
        // and a far canonical row still consumes its id, so
        // its wanting duplicate inside the box counts nothing.
        let mobs = vec![
            villager(1, 0.5, true),
            villager(2, 100.5, true),
            villager(3, 0.5, false),
            villager(4, 5.5, true),
            villager(2, 0.5, true),
        ];
        assert_eq!(golem_summoner_ids(&mobs, 0, 100), vec![(1, 0), (4, 3)]);
    }

    #[test]
    fn golem_summon_ready_keeps_the_initiator_wants_gate_in_one_scan() {
        let villager = |id: u32, wants: bool| {
            let mut m = Mob::new(
                id,
                test_mob_type("minecraft:villager", Species::Villager),
                Vec3::new(0.5, 64.0, 0.5),
                0.0,
            );
            if wants {
                villager::ext_mut(&mut m).last_slept = Some(0);
            }
            m
        };
        // Five wanting neighbours do not summon through an
        // initiator that wants no golem itself: dropping the
        // old helper scan must not drop its initiator gate.
        let mut mobs = vec![villager(1, false)];
        mobs.extend((2..=6).map(|id| villager(id, true)));
        assert_eq!(golem_summon_ready(&mobs, 0, 100, 5), None);
        // Initiator wanting plus four neighbours is ready,
        // with each summoner's row as its stamp hint.
        let mobs: Vec<_> = (1..=5).map(|id| villager(id, true)).collect();
        assert_eq!(
            golem_summon_ready(&mobs, 0, 100, 5),
            Some(vec![(1, 0), (2, 1), (3, 2), (4, 3), (5, 4)])
        );
        // Short of the quorum, or a zero quorum: not ready,
        // however much the initiator wants one.
        assert_eq!(golem_summon_ready(&mobs, 0, 100, 6), None);
        assert_eq!(golem_summon_ready(&mobs, 0, 100, 0), None);
    }

    #[test]
    fn non_finite_villager_does_no_awake_work_and_is_at_no_composter() {
        for pos in [
            Vec3::new(f64::NAN, 64.0, 0.5),
            Vec3::new(0.5, f64::INFINITY, 0.5),
            Vec3::new(0.5, 64.0, f64::NEG_INFINITY),
        ] {
            let m = Mob::new(
                1,
                test_mob_type("minecraft:villager", Species::Villager),
                pos,
                0.0,
            );
            assert!(!awake_villager(&m), "no work from {pos:?}");
            // NaN would cast to block 0: not at the origin composter.
            assert!(!composter_in_reach(&m, [0, 64, 0]));
            assert!(!composter_in_reach(&m, [0, 0, 0]));
        }
    }

    #[test]
    fn golem_quorum_and_start_refuse_zero_and_world_edge() {
        assert!(!golem_quorum_met(5, 0), "zero needed is no quorum");
        assert!(!golem_quorum_met(4, 5));
        assert!(golem_quorum_met(5, 5));
        assert!(golem_start_in_range([0, 64, 0]));
        assert!(golem_start_in_range([i32::MAX - 8, 64, i32::MIN + 8]));
        // The +-8 candidate search would overflow these.
        assert!(!golem_start_in_range([i32::MAX, 64, 0]));
        assert!(!golem_start_in_range([0, 64, i32::MIN]));
    }

    #[test]
    fn birth_variant_must_be_a_villager_type() {
        assert_eq!(valid_birth_variant(Some(0)), Some(0));
        assert_eq!(valid_birth_variant(Some(6)), Some(6));
        assert_eq!(valid_birth_variant(Some(7)), None);
        assert_eq!(valid_birth_variant(Some(u8::MAX)), None);
        assert_eq!(valid_birth_variant(None), None);
    }

    #[test]
    fn pickup_writeback_refuses_a_host_swapped_stack() {
        let before = ItemStack::new("minecraft:bread", 5);
        assert!(pickup_writeback_ok(
            &ItemStack::new("minecraft:bread", 5),
            &before
        ));
        // Host resized or swapped it: not our remainder's row.
        assert!(!pickup_writeback_ok(
            &ItemStack::new("minecraft:bread", 4),
            &before
        ));
        assert!(!pickup_writeback_ok(
            &ItemStack::new("minecraft:diamond", 5),
            &before
        ));
    }

    #[test]
    fn pickup_writeback_refuses_a_same_item_count_component_swap() {
        use horizon_core::nbt::Tag;
        let before = ItemStack::new("minecraft:bread", 5);
        // Same item and count, different damage: the host's
        // stack, not the remainder's row — discarding it
        // would destroy it while the villager kept the
        // original stack's components.
        let mut damaged = before.clone();
        damaged.damage = 1;
        assert!(!pickup_writeback_ok(&damaged, &before));
        // Same item and count, patched components likewise.
        let mut patched = before.clone();
        patched
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(16)));
        assert!(!pickup_writeback_ok(&patched, &before));
        // The untouched stack (a plain clone) still writes back.
        assert!(pickup_writeback_ok(&before.clone(), &before));
    }

    #[test]
    fn pickup_writeback_row_never_discards_a_duplicate_id_drop() {
        let drop = |id: u32, at: Vec3, stack: ItemStack| ItemEntity {
            attachment_lifetime: Default::default(),
            rotation: [0.0, 0.0],
            join: Default::default(),
            section_order: 0,
            health: 5,
            fire_ticks: 0,
            id,
            stack,
            thrower: None,
            target: None,
            position: at,
            previous: at,
            velocity: Vec3::ZERO,
            on_ground: false,
            fall_distance: 0.0,
            age: 0,
            pickup_delay: 0,
            bob_offset: 0.0,
            ticks: 0,
            needs_sync: false,
            stuck: Vec3::ZERO,
            was_touching_water: false,
            no_gravity: false,
            vertical_collision: false,
            horizontal_collision: false,
            random: horizon_core::random::EntityRandom::own(
                horizon_core::random::LegacyRandom::new(0),
            ),
        };
        let bread = || ItemStack::new("minecraft:bread", 5);
        let taken = drop(7, Vec3::new(1.5, 64.0, 1.5), bread());
        // Unmoved hint: the taken row itself, duplicate or not.
        let dropped = vec![
            drop(7, Vec3::new(9.5, 64.0, 9.5), bread()),
            taken.clone(),
        ];
        assert_eq!(pickup_writeback_row(&dropped, 1, &taken), Some(1));
        // Host reordered the unchanged entity: found by id,
        // position and whole stack, past the duplicate.
        assert_eq!(pickup_writeback_row(&dropped, 0, &taken), Some(1));
        // Host already removed the taken drop: the duplicate
        // id with an equal stack across the village is a
        // different drop and takes no discard/remainder —
        // the old id-only fallback destroyed it.
        let dropped = vec![drop(7, Vec3::new(9.5, 64.0, 9.5), bread())];
        assert_eq!(pickup_writeback_row(&dropped, 0, &taken), None);
        assert_eq!(pickup_writeback_row(&dropped, 5, &taken), None);
        // Host swapped the hinted row's stack: no writeback
        // onto the host's stack, and no other row matches.
        let dropped = vec![drop(
            7,
            Vec3::new(1.5, 64.0, 1.5),
            ItemStack::new("minecraft:diamond", 5),
        )];
        assert_eq!(pickup_writeback_row(&dropped, 0, &taken), None);
        // Gone entirely: none, never a panic past the end.
        assert_eq!(pickup_writeback_row(&[], 0, &taken), None);
    }

    #[test]
    fn pending_reputation_ids_are_first_row_per_villager() {
        let villager = |id: u32, pending: bool| {
            let mut m = Mob::new(
                id,
                test_mob_type("minecraft:villager", Species::Villager),
                Vec3::ZERO,
                0.0,
            );
            if pending {
                villager::ext_mut(&mut m)
                    .pending_hurt_by
                    .push((Who::Player, Some([1, 2, 3, 4])));
            }
            m
        };
        let mut removed = villager(3, true);
        removed.removed = true;
        let zombie = Mob::new(
            4,
            test_mob_type("minecraft:zombie", Species::Zombie),
            Vec3::ZERO,
            0.0,
        );
        // 1 pending, 2 idle (its pending duplicate is not the
        // canonical row), 3 removed, 4 not a villager.
        let mobs = vec![
            villager(1, true),
            villager(2, false),
            villager(2, true),
            removed,
            zombie,
            villager(5, true),
        ];
        // Each pending villager carries its canonical row as
        // the resolve hint: the tick re-resolves from there
        // in O(1) while the row is unmoved instead of a full
        // `villager_index` scan per pending villager (O(V^2)
        // when a whole village was hurt), and villager 2's
        // pending duplicate at row 2 hints at nothing — it
        // is not listed at all.
        assert_eq!(pending_reputation_ids(&mobs), vec![(1, 0), (5, 5)]);
        // The hint is the row the gossip lands on, and a
        // host that slid another row into it still resolves
        // to the villager's current row by id.
        for (id, hint) in pending_reputation_ids(&mobs) {
            assert_eq!(villager_row(&mobs, hint, id), Some(hint));
            assert_eq!(villager_row(&mobs, 4, id), Some(hint));
        }
        assert_eq!(pending_reputation_ids(&[]), Vec::<(u32, usize)>::new());
    }

    #[test]
    fn seen_ids_dedup_first_row_at_any_scale() {
        // The hash is earned by distinct ids actually seen,
        // not by the scanned row count: a pass over thousands
        // of mobs with a handful of villagers keeps the Vec
        // scan and never allocates the set, while a village
        // of thousands promotes past 64 distinct ids and does
        // not pay an O(V^2) `Vec::contains` dedup in every
        // pass (the pickup pass alone dedups twice per
        // loot tick). `expected` is a sizing hint, not a cap:
        // even an expected-zero pass promotes.
        assert!(SeenIds::new(10_000).large.is_none());
        let mut promoted = SeenIds::new(0);
        for id in 0..64 {
            assert!(promoted.insert(id));
        }
        assert!(promoted.large.is_none());
        assert!(promoted.insert(64));
        assert!(promoted.large.is_some());
        // Ids seen before the promotion stay seen after it.
        assert!(!promoted.insert(0));
        assert!(!promoted.insert(64));
        // Either side of the threshold: first sighting counts,
        // a duplicate id is never a second villager.
        for expected in [0, 64, 65, 10_000] {
            let mut seen = SeenIds::new(expected);
            assert!(seen.insert(7));
            assert!(seen.insert(9));
            assert!(!seen.insert(7));
            assert!(!seen.insert(9));
            assert!(seen.insert(u32::MAX));
            assert!(!seen.insert(u32::MAX));
        }
        // A large pass: thousands of distinct ids are each
        // first-seen exactly once, then every repeat refused.
        let mut seen = SeenIds::new(4096);
        for id in 0..4096 {
            assert!(seen.insert(id));
        }
        for id in 0..4096 {
            assert!(!seen.insert(id));
        }
    }

    #[test]
    fn pickup_candidates_are_first_row_per_villager() {
        let villager = |id: u32| {
            Mob::new(
                id,
                test_mob_type("minecraft:villager", Species::Villager),
                Vec3::ZERO,
                0.0,
            )
        };
        let zombie = Mob::new(
            4,
            test_mob_type("minecraft:zombie", Species::Zombie),
            Vec3::ZERO,
            0.0,
        );
        // Identity only: a duplicated row is visited once
        // (its first row), a non-villager never, and state
        // gates (sleep/death/removed) still run at each
        // villager's turn, so a removed row stays listed
        // here and is refused there. Snapshotting ids is
        // what keeps a reordering grief/take host from
        // sliding an unvisited villager behind a fixed
        // loop index and skipping its pickup for the tick.
        let mut removed = villager(3);
        removed.removed = true;
        let mobs = vec![villager(1), villager(2), villager(2), removed, zombie];
        // Each candidate carries its first row as the resolve
        // hint: villager 2's duplicate at row 2 is not a
        // candidate, and removed villager 3 hints at row 3.
        assert_eq!(pickup_candidates(&mobs), vec![(1, 0), (2, 1), (3, 3)]);
        assert_eq!(pickup_candidates(&[]), Vec::<(u32, usize)>::new());
    }

    #[test]
    fn murder_witness_rows_resolve_once_in_witness_order() {
        let villager = |id: u32| {
            Mob::new(
                id,
                test_mob_type("minecraft:villager", Species::Villager),
                Vec3::ZERO,
                0.0,
            )
        };
        let mut dead = villager(2);
        dead.health = 0.0;
        let mut removed = villager(3);
        removed.removed = true;
        let zombie = Mob::new(
            4,
            test_mob_type("minecraft:zombie", Species::Zombie),
            Vec3::ZERO,
            0.0,
        );
        // Row 0: witness 1. Rows 1-2: witness 2's dead first
        // row must not absorb the gossip; its living duplicate
        // is the witness. Row 3: witness 3 is removed, no row.
        // Rows 4-5: a zombie carrying witness 4's id first, the
        // villager behind it is the witness. Row 6: a second
        // living row for witness 1 takes no second stamp.
        let mobs = vec![
            villager(1),
            dead,
            villager(2),
            removed,
            zombie,
            villager(4),
            villager(1),
        ];
        // Witness order, not row order; a repeated witness id
        // and an unknown one (9) stamp nothing extra.
        assert_eq!(murder_witness_rows(&mobs, &[4, 1, 2, 1, 3, 9]), vec![5, 0, 2]);
        assert_eq!(murder_witness_rows(&mobs, &[]), Vec::<usize>::new());
        assert_eq!(murder_witness_rows(&[], &[1]), Vec::<usize>::new());
        // At village scale every witness still resolves to its
        // own row exactly once, however the ids are ordered.
        let mobs: Vec<_> = (0..4096).map(villager).collect();
        let witnesses: Vec<_> = (0..4096).rev().collect();
        let rows = murder_witness_rows(&mobs, &witnesses);
        assert_eq!(rows.len(), 4096);
        assert!(rows.iter().enumerate().all(|(at, &row)| row == 4095 - at));
    }

    #[test]
    fn pickup_wants_resolves_only_for_a_reachable_live_drop() {
        use std::cell::Cell;
        // Far or delayed drops reject on the cheap gates
        // alone: neither the live check (an identifier parse
        // in `live_drop`) nor the profession-request
        // resolution and food/tag lookups behind `wants` run
        // for them, however live/wanted they would have been.
        for (near, delay) in [(false, 0), (true, 1), (false, 1)] {
            let live_calls = Cell::new(0);
            let wants_calls = Cell::new(0);
            assert!(!pickup_drop_wanted(
                near,
                delay,
                || {
                    live_calls.set(live_calls.get() + 1);
                    true
                },
                || {
                    wants_calls.set(wants_calls.get() + 1);
                    true
                },
            ));
            assert_eq!(
                (live_calls.get(), wants_calls.get()),
                (0, 0),
                "live/wants ran for near={near} delay={delay}"
            );
        }
        // A reachable dead drop pays the live check once and
        // never asks `wants`.
        let wants_calls = Cell::new(0);
        assert!(!pickup_drop_wanted(true, 0, || false, || {
            wants_calls.set(wants_calls.get() + 1);
            true
        }));
        assert_eq!(wants_calls.get(), 0);
        // A reachable live drop asks `wants` exactly once,
        // and its answer decides; an elapsed (negative)
        // pickup delay still counts as ready.
        let calls = Cell::new(0);
        assert!(pickup_drop_wanted(true, 0, || true, || {
            calls.set(calls.get() + 1);
            true
        }));
        assert_eq!(calls.get(), 1);
        assert!(!pickup_drop_wanted(true, 0, || true, || false));
        assert!(pickup_drop_wanted(true, -1, || true, || true));
    }

    #[test]
    fn pickup_rechecks_the_villager_only_after_a_host_ran() {
        // Drops scanned before any take/discard host reuse
        // the row/gate/measure taken after the grief host:
        // no recheck is owed, however many are rejected.
        let mut recheck = PickupRecheck::default();
        assert!(!recheck.take(), "recheck owed before any host ran");
        assert!(!recheck.take(), "recheck owed before any host ran");
        // A take host may have moved/killed/slept the
        // villager: exactly one recheck is owed before the
        // next drop, then the fresh measure is reused again.
        recheck.host_ran();
        assert!(recheck.take(), "no recheck after the take host");
        assert!(!recheck.take(), "recheck repeated without a host");
        // Take and discard hosts in the same drop collapse
        // into the single recheck before the next drop.
        recheck.host_ran();
        recheck.host_ran();
        assert!(recheck.take());
        assert!(!recheck.take());
    }

    #[test]
    fn pickup_grief_gate_asks_the_host_only_when_hooked() {
        use std::cell::Cell;
        // Unhooked, the rule alone answers and the host never
        // runs, so the caller owes no row re-resolve or
        // awake/ticked re-gate against it — however the host
        // would have answered.
        for griefing in [true, false] {
            let calls = Cell::new(0);
            let (may, host_ran) = pickup_grief_gate(griefing, false, || {
                calls.set(calls.get() + 1);
                !griefing
            });
            assert_eq!((may, host_ran), (griefing, false));
            assert_eq!(calls.get(), 0, "unhooked host ran for griefing={griefing}");
        }
        // Hooked, the host answers exactly once and may deny
        // despite the rule or allow despite it; the caller
        // re-resolves because it ran.
        for (griefing, answer) in [(true, false), (false, true), (true, true)] {
            let calls = Cell::new(0);
            let (may, host_ran) = pickup_grief_gate(griefing, true, || {
                calls.set(calls.get() + 1);
                answer
            });
            assert_eq!((may, host_ran), (answer, true));
            assert_eq!(calls.get(), 1, "hooked host not asked once");
        }
    }

    #[test]
    fn pickup_snapshots_build_only_for_an_awake_ticked_candidate() {
        use std::cell::Cell;
        // No awake, ticked candidate reaches the snapshot
        // point: neither build runs, however many sleeping
        // or unticked candidates the pass walked past — the
        // eager build cloned the tag set and the professions
        // list for them every loot tick.
        let builds = Cell::new(0);
        let mut picks_up: Option<PicksUpTag> = None;
        let mut professions: Option<Vec<String>> = None;
        for awake_ticked in [false, false, false] {
            if !awake_ticked {
                continue;
            }
            lazy_snapshot(&mut picks_up, || {
                builds.set(builds.get() + 1);
                None
            });
            lazy_snapshot(&mut professions, || {
                builds.set(builds.get() + 1);
                Vec::new()
            });
        }
        assert_eq!(builds.get(), 0, "snapshot built with no candidate");
        assert!(picks_up.is_none() && professions.is_none());
        // The first awake, ticked candidate builds each
        // snapshot once; later candidates reuse the very
        // values, even though their build closures would
        // answer differently.
        for round in 0..3 {
            let tag = lazy_snapshot(&mut picks_up, || {
                builds.set(builds.get() + 1);
                Some(std::collections::HashSet::from([
                    "minecraft:wheat_seeds".to_string()
                ]))
            })
            .clone();
            let profs = lazy_snapshot(&mut professions, || {
                builds.set(builds.get() + 1);
                vec!["minecraft:farmer".to_string()]
            })
            .clone();
            assert!(
                tag.is_some_and(|t| t.contains("minecraft:wheat_seeds")),
                "round {round} reads the first build"
            );
            assert_eq!(profs, ["minecraft:farmer"], "round {round}");
        }
        assert_eq!(builds.get(), 2, "each snapshot built exactly once");
        // A tag the sense phase already built — absent
        // included — is taken over, never rebuilt.
        let mut taken: Option<PicksUpTag> = Some(None);
        assert_eq!(
            lazy_snapshot(&mut taken, || {
                builds.set(builds.get() + 1);
                Some(std::collections::HashSet::new())
            })
            .clone(),
            None
        );
        assert_eq!(builds.get(), 2, "sense-built absence rebuilt");
    }

    #[test]
    fn picks_up_tag_is_built_once_for_sense_and_pickup() {
        use std::cell::Cell;
        // Sense builds the tag set on first need; the pickup
        // phase of the same pass reuses that very set — its
        // build closure (a second clone of every tag member
        // string into a fresh HashSet) never runs, even
        // though it would answer differently.
        let builds = Cell::new(0);
        let mut cache = None;
        let sensed = picks_up_tag(&mut cache, || {
            builds.set(builds.get() + 1);
            Some(std::collections::HashSet::from([
                "minecraft:wheat_seeds".to_string()
            ]))
        })
        .clone();
        let picked = picks_up_tag(&mut cache, || {
            builds.set(builds.get() + 1);
            None
        })
        .clone();
        assert_eq!(builds.get(), 1, "tag set built twice in one pass");
        assert_eq!(sensed, picked);
        assert!(
            picked.is_some_and(|tag| tag.contains("minecraft:wheat_seeds")),
            "pickup reads the set sense built"
        );
        // An absent tag is a built answer too (`Some(None)`),
        // not a cache miss: the second phase reuses the
        // absence instead of rebuilding to ask again.
        let builds = Cell::new(0);
        let mut cache = None;
        assert_eq!(
            picks_up_tag(&mut cache, || {
                builds.set(builds.get() + 1);
                None
            })
            .clone(),
            None
        );
        assert_eq!(
            picks_up_tag(&mut cache, || {
                builds.set(builds.get() + 1);
                Some(std::collections::HashSet::from([
                    "minecraft:wheat_seeds".to_string()
                ]))
            })
            .clone(),
            None
        );
        assert_eq!(builds.get(), 1, "absent tag rebuilt in one pass");
    }

    #[test]
    fn bred_villager_child_is_finalized() {
        let mut child = Mob::new(
            1,
            test_mob_type("minecraft:villager", Species::Villager),
            Vec3::ZERO,
            0.0,
        );
        init_bred_child(&mut child, 2, [4, 64, 8]);
        assert_eq!(child.extra.variant, 2);
        assert_eq!(child.extra.age, -24000);
        assert_eq!(child.extra.bed, Some([4, 64, 8]));
        assert!(villager::ext(&child).is_some_and(|e| e.data_finalized));
    }

    #[test]
    fn villager_same_tick_player_and_mob_hits_both_add_gossip_and_only_player_angers() {
        let mut villager_mob = Mob::new(
            1,
            test_mob_type("minecraft:villager", Species::Villager),
            Vec3::new(0.5, 64.0, 0.5),
            0.0,
        );
        villager_mob.age = 50;
        let zombie = Mob::new(
            2,
            test_mob_type("minecraft:zombie", Species::Zombie),
            Vec3::new(1.5, 64.0, 0.5),
            0.0,
        );
        let player_uuid = [1, 2, 3, 4];
        let other_player_uuid = [9, 10, 11, 12];
        let zombie_uuid = [5, 6, 7, 8];

        let mut test_level = TestLevel::new(0);
        // Player hit (1.0), a stronger mob hit (3.0), a second player's hit
        // (5.0), plus a no-anger hit (6.0) which must not queue gossip. Each
        // player hit is stamped with its attacker's UUID as it lands, as the
        // game does in `remember_mob_player_credit`.
        assert!(villager_mob.damage(
            &mut test_level.level(),
            1.0,
            Damage {
                kind: DamageKind::PlayerAttack,
                attacker: Some(Who::Player),
                from: Some([1.5, 64.0, 0.5]),
                attacker_species: None,
                direct: true,
                direct_on_fire: false,
            },
        ));
        villager::ext_mut(&mut villager_mob).stamp_pending_hurt_by_player(player_uuid);
        assert!(villager_mob.damage(
            &mut test_level.level(),
            3.0,
            Damage {
                kind: DamageKind::MobAttack,
                attacker: Some(Who::Mob(zombie.id)),
                from: Some([1.5, 64.0, 0.5]),
                attacker_species: Some(Species::Zombie),
                direct: true,
                direct_on_fire: false,
            },
        ));
        assert!(villager_mob.damage(
            &mut test_level.level(),
            5.0,
            Damage {
                kind: DamageKind::PlayerAttack,
                attacker: Some(Who::Player),
                from: Some([1.5, 64.0, 0.5]),
                attacker_species: None,
                direct: true,
                direct_on_fire: false,
            },
        ));
        villager::ext_mut(&mut villager_mob).stamp_pending_hurt_by_player(other_player_uuid);
        assert!(villager_mob.damage(
            &mut test_level.level(),
            6.0,
            Damage {
                kind: DamageKind::MobAttackNoAggro,
                attacker: Some(Who::Mob(zombie.id)),
                from: Some([1.5, 64.0, 0.5]),
                attacker_species: Some(Species::Goat),
                direct: true,
                direct_on_fire: false,
            },
        ));

        let pending = std::mem::take(&mut villager::ext_mut(&mut villager_mob).pending_hurt_by);
        assert_eq!(
            pending,
            vec![
                (Who::Player, Some(player_uuid)),
                (Who::Mob(zombie.id), None),
                (Who::Player, Some(other_player_uuid)),
            ]
        );

        // The tick's resolution: a stamped player hit keeps its own attacker,
        // a mob hit resolves through the mob.
        let resolved: Vec<(Who, [i32; 4])> = pending
            .into_iter()
            .filter_map(|(attacker, stamped)| {
                let uuid = match attacker {
                    Who::Player => stamped,
                    Who::Mob(id) if id == zombie.id => Some(zombie_uuid),
                    Who::Mob(_) => None,
                }?;
                Some((attacker, uuid))
            })
            .collect();
        let angry_events = apply_hurt_gossip(&mut villager_mob, &resolved);

        assert_eq!(angry_events, 2, "only the player hits anger the villager");
        let ext = villager::ext(&villager_mob).expect("villager ext present");
        assert!(ext.pending_hurt_by.is_empty(), "drained queue stays empty");
        assert_eq!(
            ext.gossips.get(player_uuid, GossipType::MinorNegative),
            gossip::REPUTATION_CHANGE_PER_EVENT,
            "the first player's hit counts against the first player only"
        );
        assert_eq!(
            ext.gossips
                .get(other_player_uuid, GossipType::MinorNegative),
            gossip::REPUTATION_CHANGE_PER_EVENT,
            "the second player's hit counts against the second player only"
        );
        assert_eq!(
            ext.gossips.get(zombie_uuid, GossipType::MinorNegative),
            gossip::REPUTATION_CHANGE_PER_EVENT
        );

        // Draining again must not replay either hit.
        let second = std::mem::take(&mut villager::ext_mut(&mut villager_mob).pending_hurt_by);
        assert!(second.is_empty());
        assert_eq!(apply_hurt_gossip(&mut villager_mob, &[]), 0);
    }

    #[test]
    fn throw_velocity_scales_with_distance_and_lifts() {
        let k = f64::from(0.3_f32);
        let lift = f64::from(0.05_f32);
        // Two blocks over: delta * 0.3F plus 0.05F * 2 of
        // lift, not a unit direction * 0.3F — the old
        // normalized throw fell short of the partner.
        let v = throw_velocity(Vec3::new(0.0, 64.0, 0.0), Vec3::new(2.0, 64.0, 0.0))
            .expect("finite throw");
        assert!((v.x - 2.0 * k).abs() < 1e-12);
        assert!((v.y - 2.0 * lift).abs() < 1e-12);
        assert_eq!(v.z, 0.0);
        // Diagonal: lift rides the horizontal distance (5
        // for a 3-4 throw), each axis keeps its own delta.
        let v = throw_velocity(Vec3::ZERO, Vec3::new(3.0, 1.0, 4.0)).expect("finite throw");
        assert!((v.x - 3.0 * k).abs() < 1e-12);
        assert!((v.y - (k + 5.0 * lift)).abs() < 1e-12);
        assert!((v.z - 4.0 * k).abs() < 1e-12);
        // Same point: no delta, no lift, a straight drop.
        assert_eq!(
            throw_velocity(Vec3::new(1.0, 64.0, 1.0), Vec3::new(1.0, 64.0, 1.0)),
            Some(Vec3::ZERO)
        );
        // A huge but finite delta keeps a finite velocity
        // (the lift's hypot does not overflow on the square).
        let v = throw_velocity(Vec3::ZERO, Vec3::new(1e200, 0.0, 0.0)).expect("finite throw");
        assert!(v.is_finite() && v.x > 0.0 && v.y > 0.0);
        // Opposite extremes overflow the delta itself: the
        // spawn refuses instead of a NaN/infinite velocity.
        assert_eq!(
            throw_velocity(Vec3::new(-1e308, 0.0, 0.0), Vec3::new(1e308, 0.0, 0.0)),
            None
        );
    }

    #[test]
    fn meet_throw_stamps_the_throwing_villager_as_thrower() {
        let k = f64::from(0.3_f32);
        let thrower = [1, 2, 3, 4];
        // The meet path resolves villager `a`'s uuid and the
        // spawn carries it through, with the usual hand drop,
        // the distance-scaled velocity toward the partner
        // (10 blocks: 10 * 0.3F over, 10 * 0.05F of lift)
        // and throwItem's 40-tick pickup delay.
        let (at, velocity, delay, stamped) = throw_spawn(
            Vec3::new(0.0, 64.0, 0.0),
            65.62,
            Vec3::new(10.0, 64.0, 0.0),
            Some(thrower),
        )
        .expect("finite throw spawns");
        assert_eq!(at, [0.0, 65.62 - k, 0.0]);
        assert_eq!(velocity, [10.0 * k, 10.0 * f64::from(0.05_f32), 0.0]);
        assert_eq!(delay, 40);
        assert_eq!(stamped, Some(thrower));
        // The id-less trait seam stays thrower-less, and a
        // non-finite throw spawns nothing however valid the
        // thrower is.
        assert_eq!(
            throw_spawn(Vec3::ZERO, 1.62, Vec3::new(1.0, 0.0, 0.0), None)
                .map(|(_, _, _, t)| t),
            Some(None)
        );
        assert!(throw_spawn(
            Vec3::new(f64::NAN, 64.0, 0.0),
            65.62,
            Vec3::ZERO,
            Some(thrower),
        )
        .is_none());
    }

    #[test]
    fn item_sense_box_is_not_a_32_block_sphere() {
        // Corner of the (32, 16, 32) sensor box: (25, 0, 25) is
        // ~35.4 blocks away, past a 32 sphere, yet vanilla's
        // NearestItemSensor (box search) senses it.
        let corner = 25.0_f64.powi(2) * 2.0;
        assert!(corner > 32.0 * 32.0);
        assert!(sense_candidate(corner, None), "corner drop is sensed");
        assert!(sense_candidate(corner, Some(corner + 1.0)));
        // A nearer (or equal, first-found) best still wins.
        assert!(!sense_candidate(corner, Some(corner)));
        assert!(!sense_candidate(corner, Some(100.0)));
        // A drop at the exact position is final: nothing can
        // beat 0 under the strict comparison, not even a tie,
        // so the scan stops there; any positive distance, however
        // small, can still be beaten and does not end it.
        assert!(sense_best_final(0.0));
        assert!(!sense_candidate(0.0, Some(0.0)));
        assert!(!sense_best_final(f64::MIN_POSITIVE));
        assert!(sense_candidate(0.0, Some(f64::MIN_POSITIVE)));
    }

    #[test]
    fn sense_live_check_runs_only_for_an_in_box_candidate() {
        use std::cell::Cell;
        // Beaten by the best (or tied with it): neither the
        // box test nor the live check (an identifier parse
        // in `live_drop`) runs, however live the drop is.
        for best in [Some(100.0), Some(50.0)] {
            let in_box = Cell::new(0);
            let live = Cell::new(0);
            assert!(!sense_candidate_live(
                100.0,
                best,
                || {
                    in_box.set(in_box.get() + 1);
                    true
                },
                || {
                    live.set(live.get() + 1);
                    true
                },
            ));
            assert_eq!((in_box.get(), live.get()), (0, 0), "best={best:?}");
        }
        // Nearer than the best but outside the sensor box:
        // the box test decides and the live check never runs.
        let live = Cell::new(0);
        assert!(!sense_candidate_live(100.0, Some(200.0), || false, || {
            live.set(live.get() + 1);
            true
        }));
        assert_eq!(live.get(), 0);
        // In box: the live check runs exactly once and its
        // answer decides, with no best yet or a farther one.
        let live = Cell::new(0);
        assert!(sense_candidate_live(100.0, None, || true, || {
            live.set(live.get() + 1);
            true
        }));
        assert_eq!(live.get(), 1);
        assert!(!sense_candidate_live(100.0, Some(200.0), || true, || false));
    }

    #[test]
    fn sense_fit_and_sight_resolve_only_for_a_wanted_drop() {
        use std::cell::Cell;
        // An unwanted drop in the (32, 16, 32) sensor box
        // rejects on `wants` alone: neither the fit check
        // (catalog lookup plus inventory scan) nor the
        // line-of-sight ray runs for it.
        let fits = Cell::new(0);
        let visible = Cell::new(0);
        assert!(!sense_drop_accepted(
            false,
            || {
                fits.set(fits.get() + 1);
                true
            },
            || {
                visible.set(visible.get() + 1);
                true
            },
        ));
        assert_eq!((fits.get(), visible.get()), (0, 0));
        // A wanted drop that does not fit pays the fit check
        // once and never the ray.
        assert!(!sense_drop_accepted(
            true,
            || {
                fits.set(fits.get() + 1);
                false
            },
            || {
                visible.set(visible.get() + 1);
                true
            },
        ));
        assert_eq!((fits.get(), visible.get()), (1, 0));
        // Wanted and fitting: sight decides, each asked once.
        assert!(sense_drop_accepted(
            true,
            || {
                fits.set(fits.get() + 1);
                true
            },
            || {
                visible.set(visible.get() + 1);
                true
            },
        ));
        assert_eq!((fits.get(), visible.get()), (2, 1));
        assert!(!sense_drop_accepted(true, || true, || false));
    }

    #[test]
    fn inventory_limit_is_the_stacks_max_stack_size_not_the_catalog() {
        use horizon_core::nbt::Tag;
        // Plain stack: the catalog size stands.
        let plain = ItemStack::new("minecraft:bread", 1);
        assert_eq!(stack_max_stack(&plain, 64), 64);
        assert_eq!(stack_max_stack(&plain, 16), 16);
        // A patched `max_stack_size` beats the catalog, so a
        // picked-up drop merges/splits at 16 instead of
        // overfilling the villager's slot to 64.
        let mut patched = plain.clone();
        patched
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(16)));
        assert_eq!(stack_max_stack(&patched, 64), 16);
        // A removal patch reads as vanilla's default of 1.
        let mut removed = plain.clone();
        removed.data_mut().set_other(
            "!minecraft:max_stack_size",
            Some(Tag::compound([] as [(&str, Tag); 0])),
        );
        assert_eq!(stack_max_stack(&removed, 64), 1);
        // The container caps a raised component (or catalog)
        // at 64, and a zero catalog size floors at 1 instead
        // of splitting the stack into zero-count slots.
        let mut raised = plain.clone();
        raised
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(99)));
        assert_eq!(stack_max_stack(&raised, 64), 64);
        assert_eq!(stack_max_stack(&plain, 99), 64);
        assert_eq!(stack_max_stack(&plain, 0), 1);
    }

    #[test]
    fn dead_or_empty_drop_is_neither_sensed_nor_picked_up() {
        let drop = |health: i32, stack: ItemStack| ItemEntity {
            attachment_lifetime: Default::default(),
            rotation: [0.0, 0.0],
            join: Default::default(),
            section_order: 0,
            health,
            fire_ticks: 0,
            id: 1,
            stack,
            thrower: None,
            target: None,
            position: Vec3::ZERO,
            previous: Vec3::ZERO,
            velocity: Vec3::ZERO,
            on_ground: false,
            fall_distance: 0.0,
            age: 0,
            pickup_delay: 0,
            bob_offset: 0.0,
            ticks: 0,
            needs_sync: false,
            stuck: Vec3::ZERO,
            was_touching_water: false,
            no_gravity: false,
            vertical_collision: false,
            horizontal_collision: false,
            random: horizon_core::random::EntityRandom::own(
                horizon_core::random::LegacyRandom::new(0),
            ),
        };
        // A living drop of wanted food is sensed and taken.
        assert!(live_drop(&drop(5, ItemStack::new("minecraft:bread", 3))));
        // Burnt/expired this tick but not yet swept: vanilla's
        // entity query never returns it, however wanted.
        assert!(!live_drop(&drop(0, ItemStack::new("minecraft:bread", 3))));
        assert!(!live_drop(&drop(-1, ItemStack::new("minecraft:bread", 3))));
        // An empty stack discards itself in vanilla; it is not
        // a wanted item to walk to or take.
        assert!(!live_drop(&drop(5, ItemStack::new("minecraft:bread", 0))));
        assert!(!live_drop(&drop(5, ItemStack::new("minecraft:air", 1))));
    }
}
