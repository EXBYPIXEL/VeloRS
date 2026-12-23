//! Foxes and dolphins on the game side: what they take from the ground (`Fox.pickUpItem`,
//! `Fox.canHoldItem`, `Dolphin.pickUpItem`) and where `FoxSearchForItemsGoal` and
//! `Dolphin.MoveToItemGoal` walk to.
//!
//! Bedrock status (candidate, not phone-proven): `fox_food` is called
//! over the shared item catalog from `mob_passive`/`entities`, and
//! `tick_foxes`/`fox_pick_up`/`FoxLevel` run live in every build
//! from `entities::horizon_level::horizon_mob_loot_tick` over the
//! `BedrockHorizonLevel` bridge (adult-only + no_ai sync-in gates,
//! item timer synced via facade `held_ticks`, held/split/spit/sound
//! synced back). The facade fox/dolphin pickup arms, the fox item
//! assignment and the local pickup cores were deleted, so
//! `BH_NO_HORIZON_GAMEPLAY=1` no longer changes fox/dolphin pickup
//! (single owner, like piglins/mob_looting). The
//! `FoxSearchForItemsGoal` half syncs out: `apply_back` writes
//! the shadow `extra.point` to brain `wanted_item` and
//! `mob_ai_inner` walks the empty-mouthed fox to it at 1.2.
//! `tick_dolphins` runs live in the same loot pass (whole-stack
//! take into an empty mouth, guaranteed drop; the held count
//! round-trips through the bridge `held_count` home, so the
//! throw below spawns the whole stack, not one item) and its
//! `MoveToItemGoal` point syncs out the same way for the swim
//! consumer (the caller seeds the shadow block snapshot with
//! the cells dropped items near a dolphin overlap, so the
//! goal's in-water read answers from real Bedrock cells
//! instead of air); `PlayWithItemsGoal`'s throw of the held stack runs
//! at the head of the same pass, before the looting scan, so a
//! dolphin that took an item last tick tosses it ahead (pickup
//! delay 40, thrower set) and the empty mouth syncs back with
//! the thrown stack. The goal halves honour the same sync-in
//! gates as pickup (`can_pick_up_loot`: adult + no_ai fox,
//! no_ai dolphin), so a baby/no_ai fox is not walked to an item
//! it cannot take and a no_ai dolphin neither throws its held
//! stack nor swims to one; the fox search additionally needs
//! an empty mouth and no target/last-hurt-by, as
//! `FoxSearchForItemsGoal.canUse` does, and the dolphin search
//! an empty mouth, taking the nearest allowed in-water item
//! (`MoveToItemGoal.canUse` sorts by `distanceToSqr`; the fox
//! search keeps list order). Remaining limits: the
//! `MoveToItemGoal` start play sound and stop-drop cooldown
//! (`tick + random(0..100)`), and the fox search random start
//! gate (`random(reducedTickDelay(10)) == 0`), are not modelled
//! — each needs goal state latched across ticks, and the
//! shadow level is rebuilt per pass with `extra.point` neither
//! seeded from brain `wanted_item` nor a cooldown int synced
//! in/out (integrator-owned shared caller), so modelling them
//! here would flicker the point/sound every tick; likewise the
//! bridge seeds shadow `yaw` but not `head_pitch` (stays 0), so
//! the dolphin throw's pitch share is level in production
//! until the integrator seeds it. EXBY's
//! phone test is owed before this counts as completely
//! fully live.
//!
//! Pub-surface audit (grep over `src/` + `crates/`,
//! 2026-12-17): this module has exactly five `pub` items
//! and none is vendored-only / without a production
//! caller, so none is demoted — narrowing any of them
//! would break compilation of its live caller
//! (compile-enforced, not merely documented).
//! `FoxLevel` is implemented for `BedrockHorizonLevel`
//! in `src/entities.rs`, delegating to `fox_food` and
//! `fox_pick_up` (the latter reached in production only
//! through that trait impl, called as `l.fox_pick_up`
//! from `tick_foxes` below — no direct external call);
//! `tick_foxes` and `tick_dolphins` are
//! called from `horizon_mob_loot_tick` in the same file;
//! `fox_food` is additionally called from
//! `mob_passive::fox_candidate_food` in
//! `src/mob_passive.rs` (its `src/items.rs` uses are
//! tests only and are not the production justification).
//! Everything else in this module is already private.
use crate::{item_areas::ItemScan, mob_level::MobLevel};
use horizon_client::{
    entities::ItemEntity,
    items::{ItemStack, Items},
    mobs::{
        Species, dolphin,
        equip::Slot,
        finalize::{self, set_drop_chance, set_item_stack},
        fox,
    },
};
use horizon_core::{
    geometry::{Aabb, Vec3, trig::Mth},
    random::RandomSource,
};

/// What fox code calls on its level beyond [`MobLevel`]: the game's own fox
/// methods, which mods target. Each runs the function of this module of the same name.
pub trait FoxLevel: MobLevel {
    /// `Fox.isConsumableFood` ([`fox_food`]).
    fn fox_food(&self, item: &str) -> bool;
    /// `Fox.pickUpItem` ([`fox_pick_up`]).
    fn fox_pick_up(&mut self, fox_index: usize, item_index: usize);
}

/// `Fox.ALLOWED_ITEMS` / `Dolphin.ALLOWED_ITEMS`, shared by the pickup
/// scans and the search goals below: `!hasPickUpDelay()` (a delay is
/// only a delay while positive, so a negative counter is pickable, as
/// the pickup scans already had it) and `isAlive()`, plus a present
/// stack — `ItemStack.isEmpty` judged by the equipment owner
/// (`horizon_items::equipment::is_present`, as `mob_looting` reads
/// it): count 0, every air spelling (bare/cave/void) and an invalid
/// id are EMPTY, and an empty-stack item entity discards itself in
/// vanilla, so it is never a pickup or a walk/swim target. The
/// former `count > 0` let an air stack the bridge seeded verbatim
/// be taken into the mouth and shadow a real item as the search
/// target; the four sites also used to split this predicate
/// (pickup: delay + count, search: delay-as-zero + health), which
/// let a dead stack be taken at the feet.
fn allowed_item(e: &ItemEntity) -> bool {
    e.pickup_delay <= 0
        && e.health > 0
        && horizon_items::equipment::is_present(&e.stack)
}

/// One stack against a walk's box: the box test first, the
/// [`allowed_item`] verdict only for a stack the box meets.
/// The walks below run over the item grid's 8-block cells, so
/// a pile sharing a cell with a fox's ~2.6-block reach (or
/// lying in a met cell outside a search box) is walked stack
/// by stack every tick; judging `allowed_item` first paid its
/// identifier parse (`is_present` validates the whole id
/// string) for every such out-of-box stack, per searching
/// fox/dolphin, per tick, where the box test is a few float
/// compares. Both predicates are pure, so the candidate set
/// and its order are unchanged.
fn candidate_in(
    e: &ItemEntity,
    area: Aabb,
    allowed: impl FnOnce(&ItemEntity) -> bool,
) -> bool {
    area.intersects(e.bounds()) && allowed(e)
}

/// Mouth occupancy as `getItemBySlot(MAINHAND).isEmpty()` reads
/// it: an untouched slot and a slot holding EMPTY alike are an
/// empty mouth. `main_hand_id().is_some()` alone made an
/// air/count-0 held stack block the search goals and the
/// dolphin take, and be spat/thrown as a phantom item.
fn mouth_occupied(held: Option<&ItemStack>) -> bool {
    held.is_some_and(horizon_items::equipment::is_present)
}

/// The fox scan's held verdicts — mouth occupancy and
/// whether the held stack is food — memoised on the held
/// stack's identity (its item `Arc` plus count, the only
/// inputs either verdict reads: presence judges item and
/// count, food judges the item). Between two candidates
/// the scan skips, no hook runs and the mouth cannot
/// change, yet the scan re-judged both per stack in the
/// pile: an identifier parse (`is_present`) and a catalog
/// lookup (`fox_food`) for every non-food stack a
/// swap-ready fox walked past, every tick. A cache hit
/// (same `Arc`, same count) answers both without either;
/// a different stack, a changed count or an emptied mouth
/// is judged fresh, and the caller drops the cache after
/// a pickup, whose hooks may swap the mouth or the
/// catalog. An empty mouth is never food and never pays
/// the food lookup, as the uncached read had it.
fn held_verdicts(
    cache: &mut Option<(std::sync::Arc<str>, u32, bool, bool)>,
    held: Option<&ItemStack>,
    food: impl FnOnce(&str) -> bool,
) -> (bool, bool) {
    let Some(held) = held else {
        *cache = None;
        return (false, false);
    };
    if let Some((item, count, occupied, held_food)) = cache.as_ref() {
        if std::sync::Arc::ptr_eq(item, &held.item) && *count == held.count {
            return (*occupied, *held_food);
        }
    }
    let occupied = mouth_occupied(Some(held));
    let held_food = occupied && food(&held.item);
    *cache = Some((held.item.clone(), held.count, occupied, held_food));
    (occupied, held_food)
}

/// Whether the mouth still holds the stack just spat out
/// (fully equal: item, count, damage and components, as
/// `ItemStack` equality reads them), so clearing it after a
/// successful spit removes only that stack: a spawn hook
/// that already emptied the mouth, or swapped a different
/// stack in, keeps whatever it left there. Comparing item
/// and count alone cleared a swapped-in stack that differed
/// only in damage or enchantments, deleting it.
fn mouth_still_holds(current: Option<&ItemStack>, spat: &ItemStack) -> bool {
    current.is_some_and(|c| c == spat)
}

/// Whether the taken stack may land in the fox's mouth
/// after the spit/sound/`on_item_pickup` hooks: by then
/// the mouth is empty (it was empty, or the held stack was
/// spat out and cleared), so a mouth occupied now holds a
/// different stack a hook swapped or filled in, and
/// landing the taken stack would overwrite — delete — it,
/// where `mouth_still_holds` above kept it through the
/// spit clearing only for the landing to erase it anyway
/// (the dolphin take re-decides its mouth the same way,
/// see `dolphin_take_wanted`). The one occupied mouth
/// that may still be overwritten is the spat stack
/// itself, still sitting there: its copy is already on
/// the ground, so overwriting it clears the duplicate
/// instead of deleting a stack. A refused landing aborts
/// with the ground stack whole and the split rest taken
/// back, keeping whatever the hook left held.
fn fox_take_wanted(
    current: Option<&ItemStack>, spat: Option<&ItemStack>,
) -> bool {
    !mouth_occupied(current)
        || spat.is_some_and(|spat| mouth_still_holds(current, spat))
}

/// Whether the pickup may still spit and take after the
/// split-rest spawn: that spawn is the one `&mut` hook
/// between the entry `canHoldItem` gate in `fox_pick_up`
/// and the spit, and a hook that swapped or filled the
/// mouth (empty to food, non-food to food) or reset the
/// eat timer left a swap the entry gate never judged —
/// the held food was spat out for a non-food candidate,
/// bypassing the self-gate the entry check exists for.
/// Re-judging `can_hold` here refuses that swap (the
/// caller aborts with the split rest taken back, the
/// ground stack whole and the mouth as the hook left
/// it). No split spawned (a single-item stack) means no
/// hook ran since the entry gate, and an empty mouth can
/// always hold, so neither pays the food lookups again.
fn fox_split_hold_wanted(
    split_spawned: bool,
    occupied: bool,
    can_hold: impl FnOnce() -> bool,
) -> bool {
    !split_spawned || !occupied || can_hold()
}

/// Where the ground stack `id` sits now, given it sat at `at`
/// when scanned. The pickup hooks between scan and discard
/// (`spawn_item_own`, `play_mob_sound`, `on_item_pickup`,
/// `take`) are `&mut` level callbacks: one that removes a drop
/// shifts every later index, so discarding the scanned index
/// blindly discards the wrong stack, or panics past the end
/// when the ground stack was the last row (`discard_item`'s
/// contract; `mob_looting` relocates by id for the same
/// reason, and the spit-abort path below already does for the
/// split rest). The exact row still sitting at `at` wins, so
/// a duplicate id elsewhere cannot steal it; `None` when a
/// callback already removed the ground stack — the pickup
/// already happened, and there is nothing left to discard.
fn ground_index(dropped: &[ItemEntity], at: usize, id: u32) -> Option<usize> {
    if dropped.get(at).is_some_and(|e| e.id == id) {
        return Some(at);
    }
    dropped.iter().position(|e| e.id == id)
}

/// Where mob `id` sits now, given it sat at `at` when scanned.
/// The spawn/pickup hooks between scan and write
/// (`spawn_item_own`, `spawn_item`, `play_mob_sound`,
/// `on_item_pickup`) are `&mut` level callbacks: one that
/// removes a mob shifts every later index, so writing the
/// mouth or the search point at the scanned index blindly
/// writes another mob — a thrown stack duplicated in the
/// shifted dolphin's still-full mouth while the wrong mob's
/// mouth is cleared, a pickup landing in the wrong fox — or
/// panics past the end when the mob was the last row
/// (`mob_level` documents spawn callbacks discarding the
/// mob; the allay pass relocates by id for the same reason,
/// and `ground_index` above does for drops). The exact row
/// still sitting at `at` wins, so a duplicate id elsewhere
/// cannot steal it; `None` when a callback already removed
/// the mob row entirely (a merely `removed` row is found,
/// and the caller decides whether it may still be written).
fn mob_index<T>(
    rows: &[T], at: usize, id: u32, id_of: impl Fn(&T) -> u32,
) -> Option<usize> {
    if rows.get(at).is_some_and(|r| id_of(r) == id) {
        return Some(at);
    }
    rows.iter().position(|r| id_of(r) == id)
}

/// Next row of a snapshot-id pass over the mobs: where mob
/// `id` sits now, advancing `hint` past it. The fox/dolphin
/// passes iterate a snapshot of ids taken before any hook
/// runs, relocating each by id (as `tick_allays` does): a
/// previous mob's pickup/throw hooks may remove or insert
/// mobs, so the former raw index range skipped the mob that
/// shifted into an already-passed index (no pickup or throw
/// that tick, and its stale search point never cleared) or
/// ticked one twice when a row was inserted before it. The
/// scan runs forward from the hint, so an unshifted pass
/// walks the mob list once in total however the species
/// interleave, and wraps to the front only for a mob a
/// hook shifted before the cursor. Advancing past the row
/// also visits each of two rows sharing an id once, in
/// list order. `None`
/// when a hook already removed the mob: it is not ticked.
fn snapshot_mob_index<T>(
    rows: &[T], hint: &mut usize, id: u32, id_of: impl Fn(&T) -> u32,
) -> Option<usize> {
    let start = (*hint).min(rows.len());
    let at = rows[start..]
        .iter()
        .position(|r| id_of(r) == id)
        .map(|k| start + k)
        .or_else(|| rows[..start].iter().position(|r| id_of(r) == id))?;
    *hint = at + 1;
    Some(at)
}

/// The ids a fox/dolphin pass ticks, snapshotted before any
/// hook runs (see `snapshot_mob_index`), or `None` when no
/// row is that species at all: the pass then returns before
/// the `mob_griefing` rule lookup and the item grid's
/// `invalidate`, which forced the next scanning pass to
/// rebuild the grid over every dropped item — both paid
/// every tick of the common no-fox/no-dolphin world, for a
/// pass with nothing to tick, clear or search. Skipping the
/// invalidate is safe under the grid's contract: every
/// scanning pass invalidates at its own start, so no later
/// pass reads cells this one left stale. A dead or unticked
/// row still snapshots, so its stale search point is still
/// cleared exactly as before. The first sixteen ids ride
/// inline and only a seventeenth spills to a heap `Vec` (the
/// panda pass's `PandaIds`): collecting the snapshot into a
/// `Vec` outright allocated once per pass per tick whenever
/// at least one fox/dolphin row existed, for a list the pass
/// only reads once, front to back, and drops. The snapshot
/// itself is unchanged — same ids, same order, taken at the
/// same point — so `snapshot_mob_index` relocates each mob
/// exactly as it did from the `Vec`; a spilled snapshot
/// allocates as the old collect did, just for the tail past
/// the inline sixteen.
struct SpeciesIds {
    inline: [u32; 16],
    len: usize,
    spill: Vec<u32>,
}

fn snapshot_species_ids<T>(
    rows: &[T],
    want: Species,
    species_of: impl Fn(&T) -> Species,
    id_of: impl Fn(&T) -> u32,
) -> Option<SpeciesIds> {
    let mut ids = SpeciesIds {
        inline: [0; 16],
        len: 0,
        spill: Vec::new(),
    };
    for id in rows
        .iter()
        .filter(|r| species_of(r) == want)
        .map(|r| id_of(r))
    {
        if ids.len < ids.inline.len() {
            ids.inline[ids.len] = id;
            ids.len += 1;
        } else {
            ids.spill.push(id);
        }
    }
    (ids.len > 0).then_some(ids)
}

/// The `mobGriefing` rule feeding `entity_grief`, read on
/// first use and cached for the rest of the pass (the panda
/// pass's `grief_rule`): both passes used to read it
/// (`rule("mobGriefing")`, a string match on the level) at
/// the pass start every tick a fox/dolphin row existed,
/// even when every row was dead, removed, unticked or
/// loot-gated and no pickup scan could run. The cache keeps
/// the old at-most-one-read-per-pass bound; the read now
/// happens at the first loot-eligible mob instead of the
/// pass start, and that read still wins for the rest of
/// the pass, as the pass-start read did.
fn grief_rule(cache: &mut Option<bool>, read: impl FnOnce() -> bool) -> bool {
    *cache.get_or_insert_with(read)
}

/// The retained dropped-item cells, rebuilt on first use and
/// kept for the rest of the pass (the panda pass's
/// `ensure_item_areas`): both passes used to invalidate
/// them at the pass start every tick a fox/dolphin row
/// existed, even when no pickup or search scan ran (every
/// row dead/removed/unticked, loot-gated, full-mouthed or
/// fighting) — forcing the next scanning pass to rebuild
/// the grid over every dropped item for cell walks that
/// never happened. The flag keeps the old at-most-one-
/// invalidate-per-pass bound; the rebuild now happens only
/// once a scan actually walks the cells, from the items as
/// they lie at that scan exactly as the pass-start
/// invalidate rebuilt them (the build itself was already
/// lazy, inside the first scan), and later scans in the
/// same pass reuse it as they reused the pass-start
/// rebuild. A pass that never scans leaves the cells as
/// the previous pass left them, safe under the grid's
/// contract: every scanning pass ensures its own rebuild
/// before its first scan, so no later pass reads cells
/// this one left stale.
fn ensure_item_areas(ready: &mut bool, invalidate: impl FnOnce()) {
    if !*ready {
        invalidate();
        *ready = true;
    }
}

/// The pass entry gates, re-decided whole after the `&mut`
/// pickup/throw hooks: a hook that killed this mob, removed
/// it, replaced its row's species or unticked it leaves a
/// mob the pass would never have entered for, so it takes
/// no further stacks and publishes no search point (the
/// allay pass re-decides its entry gates the same way).
/// Checking `removed` alone let a fox/dolphin a hook had
/// killed keep looting and be walked/swum to the next item.
/// `ticked` is lazy, as `held` is in `fox_search_wanted`
/// below: it is the ticked set's membership lookup, which
/// the callers used to evaluate eagerly as an argument, so
/// every dead, removed or species-replaced row paid it
/// every tick for a pass it would not run.
fn still_tickable(
    species_ok: bool,
    alive: bool,
    removed: bool,
    ticked: impl FnOnce() -> bool,
) -> bool {
    species_ok && alive && !removed && ticked()
}

/// Whether a mob the pass will not tick still has its stale
/// search point cleared: a dead or removed fox/dolphin
/// publishes no walk/swim target, so a point an earlier tick
/// left is cleared instead of syncing out as a stale
/// `wanted_item` — including when it was already dead or
/// removed at the pass entry (killed by a previous mob's
/// hooks, or before the pass), where the entry gate's plain
/// `continue` used to skip the clearing the search half
/// below does for a mob killed by its own hooks. A merely
/// unticked live mob keeps its point (it may tick next
/// pass), and a row whose species was replaced keeps its
/// `extra.point`: that point is the new species' to own.
fn clear_stale_point(species_ok: bool, alive: bool, removed: bool) -> bool {
    species_ok && (!alive || removed)
}

/// `FoxSearchForItemsGoal.canUse`'s state gates (the random
/// start gate and `canMove`'s sleeping/sitting/defending are
/// not in the shadow; sitting is gated by the walk consumer):
/// empty mouth, no target, no last-hurt-by. `loots` is the
/// bridge's harmonized pickup gate (adult + no_ai), so the
/// search never walks a fox to an item pickup would refuse.
/// `held` is judged last, and only when the cheap state
/// gates pass: it is `mouth_occupied`'s identifier parse,
/// which the caller used to evaluate eagerly as an
/// argument, so every gated fox (baby/no_ai, in a fight)
/// paid it every tick for a search it would not run.
fn fox_search_wanted(
    loots: bool,
    held: impl FnOnce() -> bool,
    has_target: bool,
    hurt_by: bool,
) -> bool {
    loots && !has_target && !hurt_by && !held()
}

/// `Dolphin.MoveToItemGoal.canUse`'s state gates: the bridge's
/// no_ai gate (`loots`) and an empty mouth — a holding dolphin
/// runs `PlayWithItemsGoal` instead, so it must not also swim
/// to the next item (e.g. the tick it just took one, or while
/// a failed throw keeps the stack held).
/// `held` is lazy for the same reason as in
/// `fox_search_wanted`: a no_ai dolphin must not pay
/// `mouth_occupied`'s identifier parse every tick.
fn dolphin_search_wanted(
    loots: bool, held: impl FnOnce() -> bool,
) -> bool {
    loots && !held()
}

/// Whether the dolphin take may still land after the
/// `on_item_pickup` hook: the entry gates whole (see
/// `still_tickable`) plus the loot gate and an empty mouth,
/// re-decided at the relocated row. Checking only
/// species/alive/removed/ticked let a hook that filled the
/// mouth (or no_ai'd the dolphin) have that stack
/// overwritten by `set_item_stack` below — deleted — while
/// the ground stack was taken anyway; a refused take leaves
/// the ground stack where it lies. `ticked` and `loots`
/// are lazy for the same reason as in `still_tickable`: a
/// dolphin a cheap gate already refused pays neither the
/// ticked lookup nor the loot gate.
fn dolphin_take_wanted(
    species_ok: bool,
    alive: bool,
    removed: bool,
    ticked: impl FnOnce() -> bool,
    loots: impl FnOnce() -> bool,
    held: impl FnOnce() -> bool,
) -> bool {
    still_tickable(species_ok, alive, removed, ticked)
        && dolphin_search_wanted(loots(), held)
}

/// Whether the fox pickup scan may take the next stack
/// after the previous pickup's hooks: the entry gates
/// whole (see `still_tickable`) plus the loot gate,
/// re-decided at the relocated row, as the dolphin scan
/// re-decides them. The scan used to pass `ticked` as
/// always true, so a hook that unticked this fox left it
/// taking the remaining stacks that tick, even though
/// the search half below then refused it a walk target
/// for the same unticking. `ticked` and `loots` are lazy
/// for the same reason as in `dolphin_take_wanted`: a
/// fox a cheap gate already refused pays neither lookup,
/// and an unticked fox does not pay the loot gate.
fn fox_pickup_wanted(
    species_ok: bool,
    alive: bool,
    removed: bool,
    ticked: impl FnOnce() -> bool,
    loots: impl FnOnce() -> bool,
) -> bool {
    still_tickable(species_ok, alive, removed, ticked) && loots()
}

/// One candidate stack in the fox pickup scan: take it, skip
/// it for the next stack, or stop the scan. An empty mouth
/// takes the first candidate, so its food verdict is never
/// looked up. A full mouth whose best case — `can_hold`
/// judged as if the candidate were food — already fails
/// (held food, or the eat timer has not run) can hold no
/// later stack either, and no hook runs between candidates
/// to empty the mouth or advance the timer, so the scan
/// stops at that candidate instead of testing every stack
/// in the pile against a mouth that cannot swap, every
/// tick, as the dolphin scan stops on a full mouth. Only
/// while a swap is possible is the candidate's own food
/// verdict looked up, and a non-food candidate is skipped
/// so a later food stack can still be taken. The swap
/// verdict itself is memoised in `swap` across the
/// candidates the scan skips: no hook runs between them,
/// so the mouth, the eat timer and the held-food verdict
/// it reads cannot change, yet the scan re-judged
/// `can_hold` twice per skipped stack (the best case,
/// then the candidate's own verdict), every tick. The
/// second judgement is also redundant on its own: an
/// occupied mouth is a present held stack, so
/// `fox::can_hold_item`'s empty-slot arm is already
/// false and a non-food candidate fails its food arm —
/// `can_hold(false)` is always false here, and a food
/// candidate is exactly the `can_hold(true)` best case
/// just judged. The caller drops the memo after a
/// pickup, whose hooks may swap the mouth or reset the
/// timer.
#[derive(Debug, PartialEq, Eq)]
enum FoxCandidate {
    Take,
    Skip,
    Stop,
}

fn fox_candidate_gate(
    occupied: bool,
    swap: &mut Option<bool>,
    can_hold: impl FnOnce(bool) -> bool,
    item_food: impl FnOnce() -> bool,
) -> FoxCandidate {
    if !occupied {
        return FoxCandidate::Take;
    }
    let can_swap = match swap {
        Some(verdict) => *verdict,
        None => {
            let verdict = can_hold(true);
            *swap = Some(verdict);
            verdict
        }
    };
    if !can_swap {
        return FoxCandidate::Stop;
    }
    if item_food() {
        FoxCandidate::Take
    } else {
        FoxCandidate::Skip
    }
}

/// The candidate food verdict memoised on the last item
/// id judged: a pile a swap-ready fox walks past is
/// usually one item repeated (a death drop, a farm
/// spill), and each stack paid `fox_food`'s catalog
/// lookup plus the bridge's consumable-list scan, per
/// stack, per tick, for a verdict that depends only on
/// the item id. A repeat of the last id — the same
/// allocation or merely the same spelling, one string
/// compare against the lookup's hash and list scan —
/// answers from the memo; a different id is judged
/// fresh and replaces it, so an alternating pile pays
/// exactly what it paid before. The caller drops the
/// memo after a pickup, whose hooks may swap the
/// catalog, as it drops the held verdicts.
fn candidate_food(
    cache: &mut Option<(std::sync::Arc<str>, bool)>,
    item: &std::sync::Arc<str>,
    food: impl FnOnce(&str) -> bool,
) -> bool {
    if let Some((cached, verdict)) = cache.as_ref() {
        if std::sync::Arc::ptr_eq(cached, item) || cached == item {
            return *verdict;
        }
    }
    let verdict = food(item);
    *cache = Some((item.clone(), verdict));
    verdict
}

/// `ItemEntity.isInWater` for `Dolphin.ALLOWED_ITEMS`: the
/// item's fluid-interaction box (its bounds deflated by
/// 0.001, as `updateFluidHeightAndDoFluidPushing` scans —
/// the `fluid_box` single owner, not an open-coded deflate)
/// overlaps a water cell, not merely the block at its feet
/// — a stack bobbing at a shore or falls edge can straddle
/// into the water cell beside its feet cell, and the
/// feet-cell read alone made such an item invisible to
/// `MoveToItemGoal`; the undeflated box alone made the
/// opposite error, counting a stack whose face pokes less
/// than the deflate into the water cell as in water when
/// vanilla's scan never reaches that cell. `water_at`
/// answers one cell; the production caller seeds the shadow
/// level's block snapshot with the cells dropped items near
/// a dolphin overlap, without which every cell reads air
/// and the search never finds an item.
fn item_in_water(
    e: &ItemEntity, water_at: impl Fn([i32; 3]) -> bool,
) -> bool {
    let Some(b) =
        horizon_world::fluid_box::passenger_interaction_box(e.bounds(), None)
    else {
        return false;
    };
    let (lo, hi) = (b.min_position(), b.max_position());
    // `AABB.intersects` is strict: a box whose max face lies
    // exactly on a cell boundary only touches the next cell,
    // it does not overlap it, so the last cell on an axis is
    // `ceil(max) - 1`, not `floor(max)` (the two agree except
    // at an exact integer max, where `floor` pulled the
    // touching shore cell in and a dry item read as in water).
    // A non-finite position overlaps nothing: `NaN as i32` is
    // 0, which would otherwise probe the origin cell.
    let cells = |lo: f64, hi: f64| {
        lo.floor() as i32..=(hi.ceil() - 1.0) as i32
    };
    [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z]
        .iter()
        .all(|c| c.is_finite())
        && cells(lo.x, hi.x).any(|x| {
            cells(lo.y, hi.y).any(|y| {
                cells(lo.z, hi.z).any(|z| water_at([x, y, z]))
            })
        })
}

/// `FoxSearchForItemsGoal.canUse`'s target: the first allowed
/// item meeting `area`, in list order. The walk is the level's
/// `ItemScan` for `area`, not the whole dropped list: gating on
/// `may_meet` and then iterating every drop tested each far
/// stack against every searching fox, every tick, whenever any
/// one stack lay near it — the scan jumps the stacks in cells
/// `area` doesn't meet (they cannot intersect it) and tests the
/// rest in the same list order, so the first match is the one
/// the full scan found. Read-only, so the scan needs no
/// removal/join bookkeeping here.
fn first_search_item(
    dropped: &[ItemEntity], scan: &mut ItemScan, area: Aabb,
) -> Option<[f64; 3]> {
    let mut j = 0;
    loop {
        j = scan.next_from(j, dropped.len());
        let e = dropped.get(j)?;
        if candidate_in(e, area, allowed_item) {
            return Some([e.position.x, e.position.y, e.position.z]);
        }
        j += 1;
    }
}

/// `MoveToItemGoal.canUse` sorts its allowed items by
/// `distanceToSqr` and takes the first (unlike the fox search,
/// which takes list order): the nearest allowed in-water item
/// meeting `area`, first on a tie, `None` when there are no
/// candidates. Walked over the level's `ItemScan` for `area`
/// as the fox search is, instead of testing every far drop
/// against every searching dolphin; and both verdicts —
/// `allowed_item`'s identifier parse and the in-water probe
/// (up to eight cell reads) — run only for a stack nearer
/// than the best in-water one so far: a farther or tying
/// stack cannot win, so judging or probing it was pure
/// waste (a pile inside the 8-block area paid the parse for
/// every stack in it, per searching dolphin, per tick, once
/// a near wet stack was best), while a nearer dry or
/// disallowed stack still leaves the farther wet one to
/// win. `allowed` is a parameter, as in `candidate_in`, so
/// the regression test can count the verdicts asked.
fn nearest_search_item(
    dropped: &[ItemEntity],
    scan: &mut ItemScan,
    area: Aabb,
    pos: Vec3,
    allowed: impl Fn(&ItemEntity) -> bool,
    water_at: impl Fn([i32; 3]) -> bool,
) -> Option<[f64; 3]> {
    let mut best: Option<(f64, [f64; 3])> = None;
    let mut j = 0;
    loop {
        j = scan.next_from(j, dropped.len());
        let Some(e) = dropped.get(j) else {
            return best.map(|(_, at)| at);
        };
        if area.intersects(e.bounds()) {
            let d = e.position.distance_squared(pos);
            if best.is_none_or(|(bd, _)| d < bd)
                && allowed(e)
                && item_in_water(e, &water_at)
            {
                best = Some((d, [e.position.x, e.position.y, e.position.z]));
            }
        }
        j += 1;
    }
}

/// The next pickup candidate at or after `j`: the first
/// allowed item meeting `reach`, in list order — the same
/// stack the former whole-list walk found. While `scan`
/// lasts the walk jumps the stacks in cells `reach` doesn't
/// meet, as the search walks above do: gating the pickup
/// scans on `may_meet` and then iterating every drop tested
/// each far stack against every fox/dolphin, every tick,
/// whenever any one stack lay near it (the dolphin walk
/// additionally relocated itself by id per far stack). The
/// caller drops the scan (`None`) once a pickup hook has
/// run — the hook may spawn/remove drops, so the scan's
/// indices no longer name the same stacks — and the rest of
/// that mob's walk is the plain list walk it was before,
/// never a stale-index walk that could skip a candidate.
fn next_pickup_item(
    dropped: &[ItemEntity],
    scan: Option<&mut ItemScan>,
    mut j: usize,
    reach: Aabb,
) -> Option<usize> {
    let mut scan = scan;
    loop {
        if let Some(scan) = scan.as_deref_mut() {
            j = scan.next_from(j, dropped.len());
        }
        let e = dropped.get(j)?;
        if candidate_in(e, reach, allowed_item) {
            return Some(j);
        }
        j += 1;
    }
}

/// `Fox.ALLOWED_ITEMS` and the looting block of `Mob.aiStep` for foxes, once a tick.
pub fn tick_foxes<L: FoxLevel + ?Sized>(l: &mut L) {
    // Snapshot the fox ids first (see `snapshot_mob_index`):
    // a previous fox's pickup hooks may shift the mob list.
    // No fox at all: return before the rule lookup and the
    // grid invalidate (see `snapshot_species_ids`).
    let Some(SpeciesIds {
        inline,
        len,
        spill,
    }) = snapshot_species_ids(
        l.mobs(), Species::Fox, |m| m.species(), |m| m.id,
    ) else {
        return;
    };
    // The rule and the retained cells are read/rebuilt on
    // first use, not at the pass start (see
    // `grief_rule`/`ensure_item_areas`): a pass whose rows
    // are all gated pays neither.
    let mut griefing = None;
    let mut areas_ready = false;
    let mut hint = 0;
    for id in inline[..len].iter().copied().chain(spill) {
        let Some(i) = snapshot_mob_index(l.mobs(), &mut hint, id, |m| m.id)
        else {
            continue;
        };
        let p = l.parts();
        let m = &p.mobs[i];
        let (species_ok, alive, removed) =
            (m.species() == Species::Fox, m.alive(), m.removed);
        if !still_tickable(
            species_ok,
            alive,
            removed,
            || p.ticked.contains(&id),
        ) {
            // Already dead/removed at entry: clear the stale
            // search point here, as the search half below
            // does after this fox's own hooks (see
            // `clear_stale_point`).
            if clear_stale_point(species_ok, alive, removed) {
                fox::set_item_at(&mut p.mobs[i], None);
            }
            continue;
        }
        let loots = p.mobs[i].can_pick_up_loot();
        let may_grief = loots
            && l.entity_grief(
                id,
                grief_rule(&mut griefing, || l.mob_griefing()),
            );
        let mut i = i;
        if may_grief {
            ensure_item_areas(
                &mut areas_ready,
                || l.parts().item_areas.invalidate(),
            );
            // `Mob.aiStep`: the items in the box grown by
            // (1, 0, 1), in order — built only for a fox whose
            // pickup scan will run, not for every baby/no_ai
            // or grief-gated fox every tick (`bounds` pays
            // `dims`). No hook runs between the entry gates
            // and here (`entity_grief` is a shared read), so
            // the box is the one built before the gates.
            let reach =
                l.mobs()[i].bounds().inflate(Vec3::new(1.0, 0.0, 1.0));
            // The grid walk (see `next_pickup_item`): an
            // empty scan is the `may_meet` false this gate
            // used to take, with no far stack tested.
            let p = l.parts();
            let scan = p.item_areas.scan(p.dropped, p.next_entity, reach);
            let mut scan = (!scan.is_empty()).then_some(scan);
            // Held occupancy/food memoised across the
            // candidates this scan skips (see
            // `held_verdicts`), as are the swap verdict
            // (see `fox_candidate_gate`) and the last
            // candidate food verdict (see
            // `candidate_food`); all dropped after a
            // pickup.
            let mut held_cache = None;
            let mut swap_cache = None;
            let mut food_cache = None;
            let mut j = 0;
            while let Some(at) =
                next_pickup_item(l.dropped(), scan.as_mut(), j, reach)
            {
                j = at;
                // Relocate this fox by id per stack: the
                // previous pickup's hooks may have removed
                // or shifted mobs, and the held/can-hold read
                // and `fox_pick_up` below must name this fox,
                // not whoever shifted into `i`. A gone or
                // removed fox takes no further stacks.
                let Some(at) = mob_index(l.mobs(), i, id, |m| m.id) else {
                    break;
                };
                i = at;
                // Re-decide the entry gates whole and the
                // loot gate (see `fox_pickup_wanted`): a
                // hook that killed, replaced, unticked or
                // no_ai'd this fox stops the scan, instead
                // of it taking the remaining stacks.
                let p = l.parts();
                if !fox_pickup_wanted(
                    p.mobs[i].species() == Species::Fox,
                    p.mobs[i].alive(),
                    p.mobs[i].removed,
                    || p.ticked.contains(&id),
                    || p.mobs[i].can_pick_up_loot(),
                ) {
                    break;
                }
                let e = &l.dropped()[j];
                let held = l.mobs()[i].extra.main_hand_stack();
                let (occupied, held_food) = held_verdicts(
                    &mut held_cache,
                    held,
                    |item| l.fox_food(item),
                );
                // An EMPTY held stack is an empty mouth, which
                // can always hold; `fox::can_hold_item` reads
                // slot presence (`main_hand_id`), so only a
                // present held stack goes through its swap gate
                // (see `fox_candidate_gate`: a mouth that cannot
                // swap at all stops the scan here).
                match fox_candidate_gate(
                    occupied,
                    &mut swap_cache,
                    |item_food| {
                        fox::can_hold_item(
                            &l.mobs()[i], item_food, held_food,
                        )
                    },
                    || {
                        candidate_food(
                            &mut food_cache,
                            &e.stack.item,
                            |item| l.fox_food(item),
                        )
                    },
                ) {
                    FoxCandidate::Take => {}
                    FoxCandidate::Skip => {
                        j += 1;
                        continue;
                    }
                    FoxCandidate::Stop => break,
                }
                let item_id = e.id;
                l.fox_pick_up(i, j);
                // The pickup hooks may have spawned/removed
                // drops: the grid indices are stale, so the
                // rest of this walk is the plain list walk
                // (see `next_pickup_item`), and may have
                // swapped the mouth or the catalog, so the
                // held, swap and candidate-food verdicts
                // are judged fresh.
                scan = None;
                held_cache = None;
                swap_cache = None;
                food_cache = None;
                // A completed pickup discards the entity, so
                // the next one is at `j` now. An aborted one
                // (a spawn failed in `fox_pick_up`) leaves it
                // there: step past it instead of retrying the
                // same stack forever this tick.
                if l.dropped().get(j).is_some_and(|e| e.id == item_id) {
                    j += 1;
                }
            }
        }
        // `FoxSearchForItemsGoal`: the first allowed item within 8 blocks,
        // only while `canUse`'s state gates hold (see `fox_search_wanted`);
        // a gated fox clears any stale point instead of keeping it.
        // Relocate by id after the pickup hooks above, as in
        // the scan: the search point must land on this fox,
        // and a gone/removed fox gets no point at all.
        let Some(i) = mob_index(l.mobs(), i, id, |m| m.id) else {
            continue;
        };
        let p = l.parts();
        if clear_stale_point(
            p.mobs[i].species() == Species::Fox,
            p.mobs[i].alive(),
            p.mobs[i].removed,
        ) {
            // A dead/removed fox publishes no walk target:
            // clear a point an earlier tick left instead of
            // letting it sync out as a stale `wanted_item`.
            fox::set_item_at(&mut p.mobs[i], None);
            continue;
        }
        if p.mobs[i].species() != Species::Fox {
            continue;
        }
        if !p.ticked.contains(&id) {
            continue;
        }
        let m = &p.mobs[i];
        // `loots` was read before the pickup hooks; re-read
        // it, so a hook that no_ai'd (or babied) this fox
        // does not leave it walked to an item it cannot take.
        let wanted = fox_search_wanted(
            m.can_pick_up_loot(),
            || mouth_occupied(m.extra.main_hand_stack()),
            m.ai.target.is_some(),
            m.ai.last_hurt_by.is_some(),
        );
        let at = if wanted {
            // The 8-block area only for a fox that will
            // actually search, not every gated/full-mouthed
            // fox every tick.
            let area = m.bounds().inflate(Vec3::new(8.0, 8.0, 8.0));
            ensure_item_areas(
                &mut areas_ready,
                || p.item_areas.invalidate(),
            );
            let mut scan = p.item_areas.scan(p.dropped, p.next_entity, area);
            first_search_item(p.dropped, &mut scan, area)
        } else {
            None
        };
        fox::set_item_at(&mut p.mobs[i], at);
    }
}

/// `Dolphin.PlayWithItemsGoal`'s throw, then `Dolphin.pickUpItem` in
/// `Mob.aiStep`'s looting block, and the item `Dolphin.MoveToItemGoal`
/// swims to (`Dolphin.ALLOWED_ITEMS`: no pickup delay, alive, in water).
pub fn tick_dolphins<L: MobLevel + ?Sized>(l: &mut L) {
    // Snapshot the dolphin ids first (see
    // `snapshot_mob_index`): a previous dolphin's
    // throw/pickup hooks may shift the mob list. No dolphin
    // at all: return before the rule lookup and the grid
    // invalidate (see `snapshot_species_ids`).
    let Some(SpeciesIds {
        inline,
        len,
        spill,
    }) = snapshot_species_ids(
        l.mobs(), Species::Dolphin, |m| m.species(), |m| m.id,
    ) else {
        return;
    };
    // The rule and the retained cells are read/rebuilt on
    // first use, not at the pass start (see
    // `grief_rule`/`ensure_item_areas`): a pass whose rows
    // are all gated pays neither.
    let mut griefing = None;
    let mut areas_ready = false;
    let mut hint = 0;
    for id in inline[..len].iter().copied().chain(spill) {
        let Some(i) = snapshot_mob_index(l.mobs(), &mut hint, id, |m| m.id)
        else {
            continue;
        };
        let p = l.parts();
        let m = &p.mobs[i];
        let (species_ok, alive, removed) =
            (m.species() == Species::Dolphin, m.alive(), m.removed);
        if !still_tickable(
            species_ok,
            alive,
            removed,
            || p.ticked.contains(&id),
        ) {
            // Already dead/removed at entry: clear the stale
            // swim point here, as the search half below does
            // after this dolphin's own hooks (see
            // `clear_stale_point`).
            if clear_stale_point(species_ok, alive, removed) {
                dolphin::set_item_at(&mut p.mobs[i], None);
            }
            continue;
        }
        let loots = p.mobs[i].can_pick_up_loot();
        // `Mob.aiStep`: the items in the box grown by
        // (1, 0, 1); `Dolphin.pickUpItem` takes the whole
        // stack when the mouth is empty (`Mob.canHoldItem`
        // is true). Built only for a dolphin that may loot
        // — a no_ai dolphin pays no `bounds` (`dims`) for a
        // scan that cannot run — but still before the throw
        // below, whose spawn hook may shift rows: the box
        // must name this dolphin while `i` still does.
        let reach = loots.then(|| {
            p.mobs[i].bounds().inflate(Vec3::new(1.0, 0.0, 1.0))
        });
        // `PlayWithItemsGoal` ticks before the looting block: what
        // it held from an earlier tick is thrown first, so the scan
        // below sees the empty mouth (and the thrown stack, still
        // on its 40-tick pickup delay, is not retaken at once).
        // `loots` is the bridge's no_ai gate: a no_ai dolphin runs
        // no goals, so it keeps what it holds.
        if loots {
            dolphin_drop_held(l, i);
        }
        let may_grief = loots
            && l.entity_grief(
                id,
                grief_rule(&mut griefing, || l.mob_griefing()),
            );
        let mut i = i;
        // `may_grief` implies `loots`, so the reach box was
        // built above; the pattern keeps that panic-free.
        if let (true, Some(reach)) = (may_grief, reach) {
            ensure_item_areas(
                &mut areas_ready,
                || l.parts().item_areas.invalidate(),
            );
            // The grid walk (see `next_pickup_item`), built
            // after the throw above so the thrown stack is
            // filed where it lies; an empty scan is the
            // `may_meet` false this gate used to take.
            let p = l.parts();
            let scan = p.item_areas.scan(p.dropped, p.next_entity, reach);
            let mut scan = (!scan.is_empty()).then_some(scan);
            let mut j = 0;
            while let Some(at) =
                next_pickup_item(l.dropped(), scan.as_mut(), j, reach)
            {
                j = at;
                // Relocate this dolphin by id per candidate:
                // the throw above and the previous pickup's
                // hooks may have removed or shifted mobs, and
                // the mouth read below must name this
                // dolphin, not whoever shifted into `i`. A
                // gone or removed dolphin takes no further
                // stacks.
                let Some(at) = mob_index(l.mobs(), i, id, |m| m.id) else {
                    break;
                };
                i = at;
                // Re-decide the entry gates and the loot
                // gate after the throw/pickup hooks, as the
                // fox scan does: a killed, replaced, unticked
                // or no_ai'd dolphin takes no further stacks.
                let p = l.parts();
                if !still_tickable(
                    p.mobs[i].species() == Species::Dolphin,
                    p.mobs[i].alive(),
                    p.mobs[i].removed,
                    || p.ticked.contains(&id),
                ) || !p.mobs[i].can_pick_up_loot()
                {
                    break;
                }
                let p = l.parts();
                // A full mouth can hold nothing further this
                // tick (`Mob.canHoldItem` is false for every
                // remaining stack, and no hook runs between
                // candidates to empty it), so stop instead
                // of testing the rest of the list — as the
                // walk after a successful take below did.
                if mouth_occupied(p.mobs[i].extra.main_hand_stack()) {
                    break;
                }
                let before = p.dropped[j].clone();
                let ground_id = before.id;
                l.on_item_pickup(i, &before);
                // The pickup hook may have spawned/removed
                // drops: the grid indices are stale (see
                // `next_pickup_item`).
                scan = None;
                // Relocate by id after the pickup hook, as
                // the ground stack is below: the stack must
                // land in this dolphin's mouth, not whoever
                // shifted into `i`. A gone dolphin takes
                // nothing and the ground stack stays where
                // it lies; so does one the hook killed,
                // removed, unticked, no_ai'd or filled the
                // mouth of (see `dolphin_take_wanted`).
                let Some(mi) = mob_index(l.mobs(), i, id, |m| m.id) else {
                    // Gone for good: stop here instead of
                    // walking the remaining drops (the plain
                    // list walk, the scan dropped above) only
                    // to re-find nobody at the next candidate.
                    break;
                };
                i = mi;
                let p = l.parts();
                if !dolphin_take_wanted(
                    p.mobs[mi].species() == Species::Dolphin,
                    p.mobs[mi].alive(),
                    p.mobs[mi].removed,
                    || p.ticked.contains(&id),
                    || p.mobs[mi].can_pick_up_loot(),
                    || mouth_occupied(p.mobs[mi].extra.main_hand_stack()),
                ) {
                    // Every refusing gate is terminal this
                    // tick — no hook runs between candidates
                    // to revive, re-tick or un-no_ai this
                    // dolphin, or to empty a mouth the hook
                    // filled — so stop instead of walking
                    // the remaining drops (the plain list
                    // walk, the scan dropped above) only to
                    // re-decide the same gates at the next
                    // candidate and break there.
                    break;
                }
                let m = &mut l.parts().mobs[mi];
                set_item_stack(m, Slot::MainHand.index(), before.stack.clone());
                set_drop_chance(m, Slot::MainHand.index(), 2.0);
                l.take(id, before);
                // Relocate by id after the `&mut` hooks above
                // (see `ground_index`): discard only the ground
                // stack itself, wherever it sits now, and
                // nothing when a hook already removed it.
                if let Some(at) = ground_index(&l.parts().dropped[..], j, ground_id) {
                    l.discard_item(at);
                }
                // The whole stack is in the mouth now: no
                // further stack can be held this tick, so
                // the walk stops here instead of testing
                // every remaining drop against a full mouth
                // — unless a hook already emptied the mouth
                // again (relocated by id, as above), in
                // which case the walk goes on as before.
                match mob_index(l.mobs(), mi, id, |m| m.id) {
                    Some(at)
                        if !mouth_occupied(
                            l.mobs()[at].extra.main_hand_stack(),
                        ) =>
                    {
                        i = at;
                    }
                    _ => break,
                }
            }
        }
        // `MoveToItemGoal`: same no_ai gate as the throw above,
        // plus an empty mouth; a gated dolphin clears any stale
        // point. The nearest allowed in-water item wins.
        // Relocate by id after the throw/pickup hooks above,
        // as in the scan: the swim point must land on this
        // dolphin, and a gone/removed dolphin gets none.
        let Some(i) = mob_index(l.mobs(), i, id, |m| m.id) else {
            continue;
        };
        let p = l.parts();
        if clear_stale_point(
            p.mobs[i].species() == Species::Dolphin,
            p.mobs[i].alive(),
            p.mobs[i].removed,
        ) {
            // A dead/removed dolphin publishes no swim
            // target: clear a point an earlier tick left.
            dolphin::set_item_at(&mut p.mobs[i], None);
            continue;
        }
        if p.mobs[i].species() != Species::Dolphin {
            continue;
        }
        if !p.ticked.contains(&id) {
            continue;
        }
        // Re-read the loot gate after the throw/pickup
        // hooks, as the fox search does.
        let wanted = dolphin_search_wanted(
            p.mobs[i].can_pick_up_loot(),
            || mouth_occupied(p.mobs[i].extra.main_hand_stack()),
        );
        let at = if wanted {
            // The 8-block area only for a dolphin that will
            // actually search, as in `tick_foxes`.
            let area =
                p.mobs[i].bounds().inflate(Vec3::new(8.0, 8.0, 8.0));
            ensure_item_areas(
                &mut areas_ready,
                || p.item_areas.invalidate(),
            );
            let mut scan = p.item_areas.scan(p.dropped, p.next_entity, area);
            let (facts, world, pos) = (p.facts, &*p.world, p.mobs[i].position);
            nearest_search_item(
                p.dropped,
                &mut scan,
                area,
                pos,
                allowed_item,
                |[x, y, z]| {
                    facts.get(world.block(x, y, z)).fluid
                        == horizon_client::blocks::Fluid::Water
                },
            )
        } else {
            None
        };
        dolphin::set_item_at(&mut p.mobs[i], at);
    }
}

/// `Fox.isConsumableFood`.
pub fn fox_food(items: &Items, item: &str) -> bool {
    items
        .get(item)
        .is_some_and(|i| i.food.is_some() && i.consumable.is_some())
}

/// Take back a stack this pickup spawned (`rest_id` from the
/// split) when the pickup aborts after spawning it, so the
/// ground stack staying whole does not duplicate it. The
/// newest row with that id is the spawned one; a hook that
/// already removed it leaves nothing to take back.
fn discard_spawned<L: MobLevel + ?Sized>(l: &mut L, spawned_id: Option<u32>) {
    let Some(id) = spawned_id else {
        return;
    };
    let index = l
        .parts()
        .dropped
        .iter()
        .enumerate()
        .rev()
        .find(|(_, e)| e.id == id)
        .map(|(index, _)| index);
    if let Some(index) = index {
        l.discard_item(index);
    }
}

/// `Fox.spitOutItem`'s spawn point: one block ahead of the
/// feet along the look vector, a block up. A non-finite look
/// component (a corrupt head yaw/pitch seeded from the
/// bridge; the reach box is built from position alone, so
/// the scan still reaches the swap) reads as 0 for that
/// share alone, as `dolphin_throw_motion` sanitises its
/// facing: spawning the held stack at a NaN point emptied
/// the mouth into an entity nothing can pick back up, the
/// stack lost. A non-finite feet point is refused outright
/// (`None`), so the caller aborts with the ground stack and
/// the mouth untouched, as `dolphin_throw_origin` refuses.
fn fox_spit_origin(feet: [f64; 3], look: [f64; 3]) -> Option<[f64; 3]> {
    if !feet.iter().all(|c| c.is_finite()) {
        return None;
    }
    let clean = |v: f64| if v.is_finite() { v } else { 0.0 };
    let at = [
        feet[0] + clean(look[0]),
        feet[1] + 1.0,
        feet[2] + clean(look[2]),
    ];
    at.iter().all(|c| c.is_finite()).then_some(at)
}

/// `Fox.pickUpItem`: the extra items drop where it stands, what it held is spat out
/// ahead of it, and it holds one of the item. Like vanilla, it
/// self-gates on `canHoldItem` (the `Mob.aiStep` scan in
/// `tick_foxes` checks too, as vanilla's does), so the direct
/// `FoxLevel` entry cannot swap a held stack for a non-food, or
/// before the eat timer has run, bypassing the scan's gate.
pub fn fox_pick_up<L: FoxLevel + ?Sized>(l: &mut L, fox_index: usize, item_index: usize) {
    let p = l.parts();
    // A stale index (a caller's hooks shifted the lists
    // between scan and call) must not panic the tick: no
    // ground stack or no fox, no pickup. `fox_id` is what
    // the hooks below are relocated by (see `mob_index`).
    let Some(before) = p.dropped.get(item_index).cloned() else {
        return;
    };
    let Some(fox_id) = p.mobs.get(fox_index).map(|m| m.id) else {
        return;
    };
    // The direct `FoxLevel` entry self-gates on identity
    // too, as it does on `canHoldItem` below: a dead,
    // removed or non-fox row takes nothing.
    {
        let m = &p.mobs[fox_index];
        if m.species() != Species::Fox || !m.alive() || m.removed {
            return;
        }
    }
    let mut fox_index = fox_index;
    let mut stack = before.stack.clone();
    let count = stack.count;
    if !horizon_items::equipment::is_present(&stack) {
        // An EMPTY stack (count 0, air, invalid id) discards
        // itself in vanilla; it is never held (`allowed_item`
        // already keeps it out of the pickup scan, this guards
        // the direct `FoxLevel` entry too).
        return;
    }
    let feet = {
        let m = &p.mobs[fox_index];
        [m.position.x, m.position.y, m.position.z]
    };
    // A non-finite feet point spawns nothing: the split rest
    // below and the spat stack would land at a NaN/infinite
    // point and be lost (see `fox_spit_origin`), so abort
    // with the ground stack and the mouth untouched. The
    // scan's reach box already excludes a non-finite
    // position; this guards the direct `FoxLevel` entry too.
    if !feet.iter().all(|c| c.is_finite()) {
        return;
    }
    // `if (canHoldItem(stack))`, before anything is spawned or
    // spat: an EMPTY held stack is an empty mouth, which can
    // always hold (see the scan's gate in `tick_foxes`).
    let held = l.mobs()[fox_index].extra.main_hand_stack();
    if mouth_occupied(held) {
        let item_food = l.fox_food(&stack.item);
        let held_food = held.is_some_and(|held| l.fox_food(&held.item));
        if !fox::can_hold_item(&l.mobs()[fox_index], item_food, held_food) {
            return;
        }
    }
    // `dropItemStack(itemStack.split(count - 1))`: a default
    // ItemEntity at its feet. A failed spawn aborts the
    // pickup with the ground stack and the mouth untouched
    // (as `dolphin_drop_held` keeps its stack): taking one
    // and discarding the entity would silently lose the
    // rest, and the scan steps past the stack this tick.
    let mut rest_id = None;
    if count > 1 {
        let mut rest = stack.clone();
        rest.count = count - 1;
        stack.count = 1;
        match l.spawn_item_own(rest, feet, 10) {
            Some(id) => rest_id = Some(id),
            None => return,
        }
    }
    // Relocate the fox by id after the split spawn hook: the
    // held read and the spit below must name this fox, not
    // whoever shifted into `fox_index`. A gone or removed
    // fox aborts with the ground stack whole and the split
    // rest taken back, so nothing is duplicated or lost.
    let at = mob_index(l.mobs(), fox_index, fox_id, |m| m.id);
    let Some(at) = at.filter(|&at| {
        let m = &l.mobs()[at];
        m.species() == Species::Fox && m.alive() && !m.removed
    }) else {
        discard_spawned(l, rest_id);
        return;
    };
    fox_index = at;
    // Re-judge `canHoldItem` after the split spawn hook
    // (see `fox_split_hold_wanted`): a mouth it swapped or
    // filled, or a timer it reset, is not the mouth the
    // entry gate judged. Refusing aborts with the split
    // rest taken back and the ground stack whole.
    let held_now = l.mobs()[fox_index].extra.main_hand_stack();
    if !fox_split_hold_wanted(
        rest_id.is_some(),
        // Short-circuit: no split, no occupancy parse either.
        rest_id.is_some() && mouth_occupied(held_now),
        || {
            fox::can_hold_item(
                &l.mobs()[fox_index],
                l.fox_food(&stack.item),
                held_now.is_some_and(|held| l.fox_food(&held.item)),
            )
        },
    ) {
        discard_spawned(l, rest_id);
        return;
    }
    // `spitOutItem(getItemBySlot(MAINHAND))`; an EMPTY held
    // stack is an empty mouth, so nothing is spat or sounded.
    // `spat` is kept for the landing gate below (see
    // `fox_take_wanted`).
    let mut spat = None;
    let held = finalize::item_stack(&l.parts().mobs[fox_index], Slot::MainHand.index())
        .filter(horizon_items::equipment::is_present);
    if let Some(held) = held {
        let p = l.parts();
        let look = p.mobs[fox_index].view_vector();
        // A corrupt non-finite look share reads as 0 (see
        // `fox_spit_origin`), so the held stack is spat at
        // the fox instead of lost at a NaN point; a refused
        // origin aborts with the split rest taken back, as a
        // failed spit spawn below does.
        let Some(from) = fox_spit_origin(feet, look) else {
            discard_spawned(l, rest_id);
            return;
        };
        let Some(thrown_id) = l.spawn_item_own(held.clone(), from, 40) else {
            // The held stack never left the mouth: abort,
            // taking back the split rest spawned above so
            // the ground stack is not duplicated either.
            discard_spawned(l, rest_id);
            return;
        };
        // The held stack is out on the ground now, so the
        // mouth empties here, not when the taken stack lands
        // in it below: the abort paths after the spit (a hook
        // removing this fox before `on_item_pickup` or during
        // it) otherwise left the spat stack in the mouth as
        // well as on the ground, duplicating it. Only the
        // spat stack itself is cleared (see
        // `mouth_still_holds`); a gone row needs nothing.
        if let Some(at) = mob_index(l.mobs(), fox_index, fox_id, |m| m.id) {
            let current = finalize::item_stack(
                &l.parts().mobs[at], Slot::MainHand.index(),
            );
            if mouth_still_holds(current.as_ref(), &held) {
                l.parts().mobs[at].extra.set_main_hand_stack(None);
            }
        }
        let id = l.mob_uuid(fox_id);
        if let Some(thrown) = l.item_entity_mut(thrown_id) {
            thrown.thrower = Some(id);
        }
        // `spitOutItem`'s `playSound` is the fox's own, and
        // only once the stack is actually out: a silent fox
        // spits silently (`play_mob_sound`, as the allay
        // throw does), where the direct `play_sound` played
        // even for a spawn that never happened.
        // The spit spawn hook may have shifted mobs: sound
        // from this fox at its current index, or not at all
        // if a hook removed it.
        if let Some(at) = mob_index(l.mobs(), fox_index, fox_id, |m| m.id) {
            l.play_mob_sound(
                at,
                "minecraft:entity.fox.spit",
                6,
                1.0,
                1.0,
                false,
            );
        }
        spat = Some(held);
    }
    // Relocate by id after the spit/sound hooks, and again
    // after `on_item_pickup`: the taken stack must land in
    // this fox's mouth, not whoever shifted into
    // `fox_index`. A gone or removed fox aborts with the
    // ground stack whole and the split rest taken back
    // (the held stack is already spat out), so the taken
    // item is neither duplicated nor lost into a dead row.
    let at = mob_index(l.mobs(), fox_index, fox_id, |m| m.id);
    let Some(at) = at.filter(|&at| {
        let m = &l.mobs()[at];
        m.species() == Species::Fox && m.alive() && !m.removed
    }) else {
        discard_spawned(l, rest_id);
        return;
    };
    fox_index = at;
    // `onItemPickup`, then `setItemSlot(MAINHAND, split(1))`, `setGuaranteedDrop`.
    l.on_item_pickup(fox_index, &before);
    let at = mob_index(l.mobs(), fox_index, fox_id, |m| m.id);
    let Some(at) = at.filter(|&at| {
        let m = &l.mobs()[at];
        m.species() == Species::Fox && m.alive() && !m.removed
    }) else {
        discard_spawned(l, rest_id);
        return;
    };
    // Re-decide the mouth after the hooks (see
    // `fox_take_wanted`): a stack a hook left held is kept,
    // and the ground stack stays whole, instead of the
    // landing below overwriting and deleting it.
    if !fox_take_wanted(
        l.mobs()[at].extra.main_hand_stack(),
        spat.as_ref(),
    ) {
        discard_spawned(l, rest_id);
        return;
    }
    let m = &mut l.parts().mobs[at];
    set_item_stack(m, Slot::MainHand.index(), stack);
    set_drop_chance(m, Slot::MainHand.index(), 2.0);
    fox::took_item(m);
    let id = fox_id;
    // `take(entity, count)` and `entity.discard()`. Relocate
    // the ground stack by id first (see `ground_index`): the
    // spawn/sound/pickup hooks above are `&mut` callbacks, so
    // `item_index` may no longer name it — discarding it
    // blindly would discard the wrong stack or panic.
    let ground_id = before.id;
    l.take(id, before);
    if let Some(at) = ground_index(&l.parts().dropped[..], item_index, ground_id) {
        l.discard_item(at);
    }
}

/// `Dolphin.ItemGoal.dropItem`'s throw motion: ahead at 0.3 in the
/// facing direction, at 1.5x the pitch share vertically, off by at
/// most 0.02 sideways (`dir`/`pow2` are the goal's two random draws).
/// `head_pitch` is Java `getXRot` (positive looking down, as
/// `Mob::view_vector`'s `-sin(pitch)` y), so the vertical share is
/// `-sin(pitch)`: a dolphin looking down throws down, not up.
/// A non-finite input reads as 0 for that share alone: the throw
/// runs on bridge-seeded yaw/head-pitch with no finite gate in
/// `tick_dolphins`, so a corrupt NaN/infinite facing otherwise
/// spawned the held stack with NaN motion (its position NaN from
/// the next tick, the stack lost) instead of a level throw. A
/// huge-but-finite facing is the same loss one step later: the
/// degree-to-radian product overflows to infinity and its
/// sin/cos is NaN, so an angle past one turn is wrapped back
/// into it first (sin/cos are periodic; angles within a turn
/// pass through bit-identical), and the sideways draw is
/// clamped to the 0.02 cap above, so no finite input can
/// poison or blow up the motion.
fn dolphin_throw_motion(yaw: f32, head_pitch: f32, dir: f32, pow2: f32) -> [f64; 3] {
    let clean = |v: f32| if v.is_finite() { v } else { 0.0 };
    let wrap = |v: f32, period: f32| {
        let v = clean(v);
        if v.abs() > period { v.rem_euclid(period) } else { v }
    };
    let (yaw, head_pitch, dir, pow2) = (
        wrap(yaw, 360.0),
        wrap(head_pitch, 360.0),
        wrap(dir, std::f32::consts::PI * 2.0),
        clean(pow2).clamp(-0.02, 0.02),
    );
    let pow = 0.3_f32;
    let to_rad = std::f32::consts::PI / 180.0;
    let (yaw, pitch) = (yaw * to_rad, head_pitch * to_rad);
    [
        f64::from(pow * -yaw.msin() * pitch.mcos() + dir.mcos() * pow2),
        f64::from(pow * -pitch.msin() * 1.5),
        f64::from(pow * yaw.mcos() * pitch.mcos() + dir.msin() * pow2),
    ]
}

/// `ItemGoal.dropItem`'s spawn point: the dolphin's x/z at
/// `getEyeY() - 0.3F`, or `None` when any coordinate is
/// non-finite — spawning there would empty the mouth into an
/// entity at a NaN/infinite position that nothing can ever
/// pick back up, so the caller keeps the stack held instead
/// (as it does on a failed spawn).
fn dolphin_throw_origin(position: Vec3, eye_y: f64) -> Option<[f64; 3]> {
    let at = [position.x, eye_y - f64::from(0.3_f32), position.z];
    at.iter().all(|c| c.is_finite()).then_some(at)
}

/// `Dolphin.PlayWithItemsGoal` tick (`ItemGoal.dropItem`): a dolphin
/// holding something throws the whole stack from its eye, pickup
/// delay 40, itself as thrower, and its mouth is empty after. An
/// empty mouth (EMPTY held stack included) throws nothing; a
/// failed spawn (or a non-finite throw origin, see
/// `dolphin_throw_origin`) keeps the stack held rather than
/// losing it, and the next tick throws again.
fn dolphin_drop_held<L: MobLevel + ?Sized>(l: &mut L, dolphin_index: usize) -> bool {
    let Some(m) = l.mobs().get(dolphin_index) else {
        return false;
    };
    // A goal tick: a dead, removed or non-dolphin row
    // throws nothing.
    if m.species() != Species::Dolphin || !m.alive() || m.removed {
        return false;
    }
    let Some(stack) =
        finalize::item_stack(m, Slot::MainHand.index())
            .filter(horizon_items::equipment::is_present)
    else {
        return false;
    };
    let (at, motion, id) = {
        let m = &mut l.parts().mobs[dolphin_index];
        // Before the random draws: a refused throw consumes
        // none of them, so the retry draws the same throw.
        let Some(at) = dolphin_throw_origin(m.position, m.eye_y()) else {
            return false;
        };
        let dir = m.random.next_float() * (std::f32::consts::PI * 2.0);
        let pow2 = 0.02_f32 * m.random.next_float();
        (
            at,
            dolphin_throw_motion(m.yaw, m.head_pitch, dir, pow2),
            m.id,
        )
    };
    let thrower = l.mob_uuid(id);
    let thrown = stack.clone();
    if l.spawn_item(stack, at, motion, 40, Some(thrower)).is_none() {
        return false;
    }
    // Relocate by id after the spawn hook: only this
    // dolphin's mouth empties, and only of the thrown stack
    // itself (see `mouth_still_holds`, as the fox spit
    // clears). Clearing the scanned index blindly deleted
    // whoever shifted into it and left this dolphin still
    // holding a copy of the thrown stack to throw again
    // next tick, and clearing unconditionally deleted a
    // different stack a spawn hook had swapped in; a
    // removed row is still cleared (the stack is out), a
    // gone row needs nothing.
    if let Some(at) = mob_index(l.mobs(), dolphin_index, id, |m| m.id) {
        let current = finalize::item_stack(
            &l.parts().mobs[at], Slot::MainHand.index(),
        );
        if mouth_still_holds(current.as_ref(), &thrown) {
            l.parts().mobs[at].extra.set_main_hand_stack(None);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{
        FoxCandidate, SpeciesIds, allowed_item, candidate_food,
        candidate_in,
        clear_stale_point, dolphin_search_wanted, dolphin_take_wanted,
        dolphin_throw_motion, dolphin_throw_origin, ensure_item_areas,
        first_search_item, fox_candidate_gate, fox_pickup_wanted,
        fox_search_wanted,
        fox_spit_origin, fox_split_hold_wanted, fox_take_wanted,
        grief_rule, ground_index,
        held_verdicts,
        item_in_water, mob_index, mouth_occupied, mouth_still_holds,
        nearest_search_item, next_pickup_item, snapshot_mob_index,
        snapshot_species_ids, still_tickable,
    };
    use crate::item_areas::ItemAreas;
    use horizon_client::entities::ItemEntity;
    use horizon_core::geometry::{Aabb, Vec3};

    fn item_at(x: f64, y: f64, z: f64) -> ItemEntity {
        let p = Vec3::new(x, y, z);
        ItemEntity {
            attachment_lifetime: Default::default(),
            fall_distance: 0.0,
            random: horizon_core::random::EntityRandom::own(
                horizon_core::random::LegacyRandom::new(0),
            ),
            rotation: [0.0, 0.0],
            join: Default::default(),
            section_order: 0,
            health: 5,
            fire_ticks: 0,
            id: 1,
            stack: horizon_client::items::ItemStack::new(
                "minecraft:cod", 1,
            ),
            thrower: None,
            target: None,
            position: p,
            previous: p,
            velocity: Vec3::ZERO,
            on_ground: false,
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
        }
    }

    /// EMPTY is count 0, every air spelling and an invalid
    /// id, not only a zero count: such a stack is neither a
    /// pickup/search target nor a full mouth, while a real
    /// stack is both (and delay/death still gate the target).
    #[test]
    fn empty_stacks_are_not_items_or_a_full_mouth() {
        use horizon_client::items::ItemStack;
        for empty in [
            ItemStack::new("minecraft:cod", 0),
            ItemStack::new("minecraft:air", 3),
            ItemStack::new("air", 1),
            ItemStack::new("minecraft:cave_air", 1),
            ItemStack::new("minecraft:void_air", 1),
            ItemStack::new("not an id!", 1),
        ] {
            let mut e = item_at(0.5, 64.0, 0.5);
            e.stack = empty.clone();
            assert!(!allowed_item(&e), "{}", empty.item);
            assert!(!mouth_occupied(Some(&empty)), "{}", empty.item);
        }
        assert!(allowed_item(&item_at(0.5, 64.0, 0.5)));
        assert!(mouth_occupied(Some(&ItemStack::new(
            "minecraft:cod", 1,
        ))));
        assert!(!mouth_occupied(None));
        let mut dead = item_at(0.5, 64.0, 0.5);
        dead.health = 0;
        assert!(!allowed_item(&dead));
        let mut delayed = item_at(0.5, 64.0, 0.5);
        delayed.pickup_delay = 1;
        assert!(!allowed_item(&delayed));
    }

    /// The box test runs before the allowed verdict: a stack
    /// in a met grid cell but outside the reach/search box
    /// is refused without paying `allowed_item`'s identifier
    /// parse (the verdict is never even asked), while a stack
    /// the box meets is judged exactly as before — allowed
    /// in, delayed out.
    #[test]
    fn candidate_box_test_runs_before_allowed_verdict() {
        let reach = Aabb::new(
            Vec3::new(-0.5, 64.0, -0.5),
            Vec3::new(1.5, 65.0, 1.5),
        );
        let verdicts = std::cell::Cell::new(0);
        let counted = |e: &ItemEntity| {
            verdicts.set(verdicts.get() + 1);
            allowed_item(e)
        };
        // Same 8-block cell as the reach, outside the box:
        // refused, verdict not asked.
        assert!(!candidate_in(&item_at(5.5, 64.0, 0.5), reach, counted));
        assert_eq!(verdicts.get(), 0);
        // Inside the box: judged, allowed stack in.
        assert!(candidate_in(&item_at(0.5, 64.0, 0.5), reach, counted));
        assert_eq!(verdicts.get(), 1);
        // Inside the box but delayed: judged, refused.
        let mut delayed = item_at(0.5, 64.0, 0.5);
        delayed.pickup_delay = 5;
        assert!(!candidate_in(&delayed, reach, counted));
        assert_eq!(verdicts.get(), 2);
    }

    /// After a successful spit only the spat stack itself is
    /// cleared from the mouth: the same stack still sitting
    /// there is that stack (clearing it stops the post-spit
    /// abort paths duplicating it), while an emptied mouth or
    /// a different stack a spawn hook swapped in is left
    /// alone — including one with the same item and count
    /// that differs only in damage/components.
    #[test]
    fn spit_clears_only_the_spat_stack_from_the_mouth() {
        use horizon_client::items::ItemStack;
        let spat = ItemStack::new("minecraft:cod", 3);
        assert!(mouth_still_holds(
            Some(&ItemStack::new("minecraft:cod", 3)), &spat,
        ));
        assert!(!mouth_still_holds(None, &spat));
        assert!(!mouth_still_holds(
            Some(&ItemStack::new("minecraft:cod", 2)), &spat,
        ));
        assert!(!mouth_still_holds(
            Some(&ItemStack::new("minecraft:salmon", 3)), &spat,
        ));
        let mut damaged = ItemStack::new("minecraft:cod", 3);
        damaged.damage = 1;
        assert!(!mouth_still_holds(Some(&damaged), &spat));
    }

    /// The taken stack lands only in an empty mouth (or
    /// over the spat stack itself, whose copy is already
    /// on the ground): a different stack a spit/sound/
    /// pickup hook swapped or filled in is kept, not
    /// overwritten and deleted by the landing — including
    /// a stack filled into a mouth that was empty, where
    /// nothing was spat at all.
    #[test]
    fn fox_landing_keeps_a_hook_swapped_stack() {
        use horizon_client::items::ItemStack;
        let spat = ItemStack::new("minecraft:cod", 3);
        // Empty mouth, spat or not: land.
        assert!(fox_take_wanted(None, None));
        assert!(fox_take_wanted(None, Some(&spat)));
        assert!(fox_take_wanted(
            Some(&ItemStack::new("minecraft:air", 1)), None,
        ));
        // The spat stack itself still held: land over it.
        assert!(fox_take_wanted(
            Some(&ItemStack::new("minecraft:cod", 3)), Some(&spat),
        ));
        // A different stack swapped in during the spit:
        // refuse, keeping it.
        assert!(!fox_take_wanted(
            Some(&ItemStack::new("minecraft:salmon", 3)), Some(&spat),
        ));
        assert!(!fox_take_wanted(
            Some(&ItemStack::new("minecraft:cod", 2)), Some(&spat),
        ));
        // A stack filled into an empty mouth by a hook,
        // nothing spat: refuse, keeping it.
        assert!(!fox_take_wanted(
            Some(&ItemStack::new("minecraft:cod", 1)), None,
        ));
    }

    /// `canHoldItem` is re-judged after the split-rest
    /// spawn, the one hook between the entry gate and the
    /// spit: a mouth that hook swapped or filled (or a
    /// timer it reset) refuses a swap the entry gate never
    /// judged, instead of the held food being spat out for
    /// a non-food candidate. No split spawned, or an empty
    /// mouth after it, proceeds without paying the food
    /// lookups the re-judgement would need.
    #[test]
    fn fox_hold_is_rejudged_after_the_split_spawn() {
        let judged = std::cell::Cell::new(0);
        let can_hold = |verdict: bool| {
            let judged = &judged;
            move || {
                judged.set(judged.get() + 1);
                verdict
            }
        };
        // No split hook ran: the entry gate still stands,
        // whatever the mouth holds, and nothing is re-judged.
        assert!(fox_split_hold_wanted(false, true, can_hold(false)));
        assert!(fox_split_hold_wanted(false, false, can_hold(false)));
        assert_eq!(judged.get(), 0);
        // Split spawned, mouth empty (or emptied by the
        // hook): can always hold, still no re-judgement.
        assert!(fox_split_hold_wanted(true, false, can_hold(false)));
        assert_eq!(judged.get(), 0);
        // Split spawned, mouth occupied: the fresh verdict
        // decides — a swap still allowed proceeds, one the
        // hook made illegal (held food, timer reset) refuses.
        assert!(fox_split_hold_wanted(true, true, can_hold(true)));
        assert!(!fox_split_hold_wanted(true, true, can_hold(false)));
        assert_eq!(judged.get(), 2);
    }

    /// The ground stack is relocated by id after the pickup
    /// hooks: still at its scanned index it is discarded in
    /// place (a duplicate id earlier cannot steal it), shifted
    /// by a hook removing a row before it it is found at its
    /// new index, and already removed by a hook there is
    /// nothing to discard — never the stack that shifted into
    /// the scanned index, and never past the end.
    #[test]
    fn ground_stack_is_relocated_by_id_after_hooks() {
        let drop = |id: u32| {
            let mut e = item_at(0.5, 64.0, 0.5);
            e.id = id;
            e
        };
        assert_eq!(ground_index(&[drop(20), drop(20), drop(30)], 1, 20), Some(1));
        assert_eq!(ground_index(&[drop(20), drop(30)], 1, 20), Some(0));
        assert_eq!(ground_index(&[drop(10), drop(30)], 1, 20), None);
        assert_eq!(ground_index(&[drop(10)], 1, 20), None);
    }

    /// The mob is relocated by id after the spawn/pickup
    /// hooks, as the ground stack is: still at its scanned
    /// index it is written in place (a duplicate id earlier
    /// cannot steal it), shifted by a hook removing a row
    /// before it it is found at its new index, and already
    /// removed by a hook there is nothing to write — never
    /// the mob that shifted into the scanned index, and
    /// never past the end.
    #[test]
    fn mob_is_relocated_by_id_after_hooks() {
        let rows = [10_u32, 20, 30];
        assert_eq!(mob_index(&rows, 1, 20, |id| *id), Some(1));
        assert_eq!(mob_index(&[20_u32, 20, 30], 1, 20, |id| *id), Some(1));
        assert_eq!(mob_index(&[20_u32, 30], 1, 20, |id| *id), Some(0));
        assert_eq!(mob_index(&[10_u32, 30], 1, 20, |id| *id), None);
        assert_eq!(mob_index(&[10_u32], 1, 20, |id| *id), None);
    }

    /// The snapshot pass visits each fox/dolphin once even
    /// when a hook shifts the mob list between mobs: removing
    /// the row just ticked does not skip the next mob (the
    /// raw index range jumped over the one that shifted into
    /// its place), inserting a row before the cursor does not
    /// tick a mob twice, a mob a hook removed outright is
    /// skipped, and two rows sharing an id are each visited.
    #[test]
    fn snapshot_pass_visits_each_mob_once_despite_hook_shifts() {
        let run = |mut rows: Vec<u32>, hook: &dyn Fn(u32, &mut Vec<u32>)| {
            let ids = rows.clone();
            let mut hint = 0;
            let mut seen = Vec::new();
            for id in ids {
                let Some(at) =
                    snapshot_mob_index(&rows, &mut hint, id, |r| *r)
                else {
                    continue;
                };
                seen.push((id, at));
                hook(id, &mut rows);
            }
            seen
        };
        // Hook removes the row just ticked: 20 shifts into
        // index 0 and must still be ticked, then 30.
        assert_eq!(
            run(vec![10, 20, 30], &|id, rows| {
                if id == 10 {
                    rows.remove(0);
                }
            }),
            vec![(10, 0), (20, 0), (30, 1)],
        );
        // Hook inserts before the cursor: 10 is not reticked.
        assert_eq!(
            run(vec![10, 20], &|id, rows| {
                if id == 10 {
                    rows.insert(0, 5);
                }
            }),
            vec![(10, 0), (20, 2)],
        );
        // Hook removes a mob not yet ticked: it is skipped,
        // the rest still tick.
        assert_eq!(
            run(vec![10, 20, 30], &|id, rows| {
                if id == 10 {
                    rows.retain(|&r| r != 20);
                }
            }),
            vec![(10, 0), (30, 1)],
        );
        // Duplicate ids: each row visited once, in order.
        assert_eq!(
            run(vec![20, 20, 30], &|_, _| {}),
            vec![(20, 0), (20, 1), (30, 2)],
        );
    }

    /// A pass with no row of its species snapshots nothing,
    /// so it returns before the rule lookup and the grid
    /// invalidate it used to pay every tick; rows of the
    /// species snapshot in list order (duplicates included),
    /// other species never leak in. Up to sixteen ids ride
    /// inline with no heap allocation at all (the spill
    /// `Vec` never grows a capacity); past sixteen only the
    /// tail spills, and the chained read the passes walk
    /// answers every id in list order exactly as the old
    /// collected `Vec` did.
    #[test]
    fn species_snapshot_is_none_without_that_species() {
        use horizon_client::mobs::Species;
        let walked = |ids: SpeciesIds| {
            let SpeciesIds {
                inline,
                len,
                spill,
            } = ids;
            inline[..len]
                .iter()
                .copied()
                .chain(spill)
                .collect::<Vec<_>>()
        };
        let rows = [
            (Species::Dolphin, 10_u32),
            (Species::Fox, 20),
            (Species::Fox, 20),
            (Species::Dolphin, 30),
        ];
        let foxes =
            snapshot_species_ids(&rows, Species::Fox, |r| r.0, |r| r.1)
                .expect("fox rows snapshot");
        assert_eq!(foxes.len, 2);
        assert_eq!(&foxes.inline[..foxes.len], &[20, 20]);
        assert_eq!(foxes.spill.capacity(), 0);
        assert_eq!(walked(foxes), vec![20, 20]);
        let dolphins = snapshot_species_ids(
            &rows,
            Species::Dolphin,
            |r| r.0,
            |r| r.1,
        )
        .expect("dolphin rows snapshot");
        assert_eq!(dolphins.spill.capacity(), 0);
        assert_eq!(walked(dolphins), vec![10, 30]);
        // Sixteen of the species still allocate nothing;
        // the seventeenth on spills, in order.
        let many: Vec<(Species, u32)> = (0..20)
            .map(|id| (Species::Fox, id))
            .chain([(Species::Dolphin, 99)])
            .collect();
        let spilled =
            snapshot_species_ids(&many, Species::Fox, |r| r.0, |r| r.1)
                .expect("fox rows snapshot");
        assert_eq!(spilled.len, 16);
        assert_eq!(spilled.spill, vec![16, 17, 18, 19]);
        assert_eq!(walked(spilled), (0..20).collect::<Vec<_>>());
        let sixteen: Vec<(Species, u32)> =
            (0..16).map(|id| (Species::Fox, id)).collect();
        let inline_only = snapshot_species_ids(
            &sixteen,
            Species::Fox,
            |r| r.0,
            |r| r.1,
        )
        .expect("fox rows snapshot");
        assert_eq!(inline_only.len, 16);
        assert_eq!(inline_only.spill.capacity(), 0);
        assert_eq!(walked(inline_only), (0..16).collect::<Vec<_>>());
        let no_fox = [(Species::Dolphin, 10_u32)];
        assert!(
            snapshot_species_ids(&no_fox, Species::Fox, |r| r.0, |r| r.1)
                .is_none()
        );
        let empty: [(Species, u32); 0] = [];
        assert!(
            snapshot_species_ids(&empty, Species::Fox, |r| r.0, |r| r.1)
                .is_none()
        );
    }

    /// `isInWater` is box overlap: a stack straddling the
    /// shore edge (feet cell air, box reaching into the
    /// water cell beside it) counts, a stack clear of the
    /// water does not.
    #[test]
    fn dolphin_item_in_water_is_box_overlap() {
        let water = |[x, y, _]: [i32; 3]| x == 0 && y == 63;
        // Feet in the water cell itself.
        assert!(item_in_water(&item_at(0.5, 63.9, 0.5), water));
        // Feet just past the edge (cell 1), box still
        // reaching back into cell 0.
        assert!(item_in_water(&item_at(1.05, 63.9, 0.5), water));
        // Clear of the water horizontally and vertically.
        assert!(!item_in_water(&item_at(1.5, 63.9, 0.5), water));
        assert!(!item_in_water(&item_at(0.5, 65.0, 0.5), water));
        // A max face exactly on a cell boundary only touches
        // the next cell (`AABB.intersects` is strict): box
        // x 0.75..=1.0 against water only in cell 1, and box
        // y 63.75..=64.0 against water only in cell 64, are
        // both dry; a min face on the boundary does overlap.
        let east = |[x, y, _]: [i32; 3]| x == 1 && y == 63;
        assert!(!item_in_water(&item_at(0.875, 63.9, 0.5), east));
        assert!(item_in_water(&item_at(1.125, 63.9, 0.5), east));
        let above = |[_, y, _]: [i32; 3]| y == 64;
        assert!(!item_in_water(&item_at(0.5, 63.75, 0.5), above));
        // The fluid scan deflates the box by 0.001 first: a
        // face poking only 0.0005 into the water cell (max
        // face x 1.0005 against water in cell 1, min face
        // x 0.9995 against water in cell 0) never reaches
        // that cell, so the stack is dry on that side —
        // while the cell its body sits in still counts.
        assert!(!item_in_water(&item_at(0.8755, 63.9, 0.5), east));
        let west = |[x, y, _]: [i32; 3]| x == 0 && y == 63;
        assert!(!item_in_water(&item_at(1.1245, 63.9, 0.5), west));
        assert!(item_in_water(&item_at(1.1245, 63.9, 0.5), east));
        // A non-finite position overlaps no cell, not even
        // the origin cell `NaN as i32` would name.
        assert!(!item_in_water(
            &item_at(f64::NAN, 63.9, 0.5),
            |_| true,
        ));
    }

    /// The entry gates are re-decided whole after the
    /// pickup/throw hooks: each gate alone (species
    /// replaced, killed, removed, unticked) stops the mob
    /// taking further stacks or publishing a search point,
    /// where checking `removed` alone let a killed
    /// fox/dolphin keep looting. The ticked lookup is
    /// judged only when the cheap gates pass, never for a
    /// dead, removed or species-replaced row.
    #[test]
    fn entry_gates_are_redecided_after_hooks() {
        let judged = std::cell::Cell::new(0);
        let ticked = |verdict: bool| {
            let judged = &judged;
            move || {
                judged.set(judged.get() + 1);
                verdict
            }
        };
        assert!(still_tickable(true, true, false, ticked(true)));
        assert_eq!(judged.get(), 1);
        assert!(!still_tickable(false, true, false, ticked(true)));
        assert!(!still_tickable(true, false, false, ticked(true)));
        assert!(!still_tickable(true, true, true, ticked(true)));
        assert_eq!(judged.get(), 1);
        assert!(!still_tickable(true, true, false, ticked(false)));
        assert_eq!(judged.get(), 2);
    }

    /// The dolphin take is re-decided whole after the
    /// `on_item_pickup` hook, not only species/alive/
    /// removed/ticked: a hook that filled the mouth or
    /// no_ai'd the dolphin stops the take, so the stack it
    /// left held is not overwritten (deleted) by the ground
    /// stack, which stays where it lies.
    #[test]
    fn dolphin_take_is_redecided_after_pickup_hook() {
        assert!(dolphin_take_wanted(
            true, true, false, || true, || true, || false,
        ));
        assert!(!dolphin_take_wanted(
            false, true, false, || true, || true, || false,
        ));
        assert!(!dolphin_take_wanted(
            true, false, false, || true, || true, || false,
        ));
        assert!(!dolphin_take_wanted(
            true, true, true, || true, || true, || false,
        ));
        assert!(!dolphin_take_wanted(
            true, true, false, || false, || true, || false,
        ));
        // no_ai'd by the hook, and mouth filled by the hook:
        // the two gates the old post-hook check never re-read.
        assert!(!dolphin_take_wanted(
            true, true, false, || true, || false, || false,
        ));
        assert!(!dolphin_take_wanted(
            true, true, false, || true, || true, || true,
        ));
        // A dolphin already refused on a cheap gate never
        // pays the ticked lookup, the loot gate or the
        // mouth verdict's identifier parse; an unticked
        // one pays neither of the latter two.
        let judged = std::cell::Cell::new(0);
        let counted = |verdict: bool| {
            let judged = &judged;
            move || {
                judged.set(judged.get() + 1);
                verdict
            }
        };
        assert!(!dolphin_take_wanted(
            true, false, false,
            counted(true), counted(true), counted(false),
        ));
        assert_eq!(judged.get(), 0);
        assert!(!dolphin_take_wanted(
            true, true, false,
            counted(false), counted(true), counted(false),
        ));
        assert_eq!(judged.get(), 1);
    }

    /// The fox pickup scan re-decides the entry gates
    /// whole after the previous pickup's hooks, as the
    /// dolphin scan does: each gate alone (species
    /// replaced, killed, removed, unticked, no_ai'd) stops
    /// the scan taking the remaining stacks. The unticked
    /// arm is the one the scan used to skip (`ticked`
    /// passed as always true), so a fox a hook unticked
    /// kept looting that tick while the search half
    /// refused it a walk target for the same unticking.
    /// A fox already refused on a cheap gate pays neither
    /// the ticked lookup nor the loot gate; an unticked
    /// one does not pay the loot gate.
    #[test]
    fn fox_pickup_is_redecided_after_hooks() {
        assert!(fox_pickup_wanted(
            true, true, false, || true, || true,
        ));
        assert!(!fox_pickup_wanted(
            false, true, false, || true, || true,
        ));
        assert!(!fox_pickup_wanted(
            true, false, false, || true, || true,
        ));
        assert!(!fox_pickup_wanted(
            true, true, true, || true, || true,
        ));
        assert!(!fox_pickup_wanted(
            true, true, false, || false, || true,
        ));
        assert!(!fox_pickup_wanted(
            true, true, false, || true, || false,
        ));
        let judged = std::cell::Cell::new(0);
        let counted = |verdict: bool| {
            let judged = &judged;
            move || {
                judged.set(judged.get() + 1);
                verdict
            }
        };
        assert!(!fox_pickup_wanted(
            true, false, false, counted(true), counted(true),
        ));
        assert_eq!(judged.get(), 0);
        assert!(!fox_pickup_wanted(
            true, true, false, counted(false), counted(true),
        ));
        assert_eq!(judged.get(), 1);
    }

    /// A fox/dolphin already dead or removed at the pass
    /// entry still has its stale search point cleared (the
    /// entry gate's plain `continue` used to skip the
    /// clearing, so the point an earlier tick left synced
    /// out as a stale `wanted_item`); a live mob keeps its
    /// point for the search half to re-decide, and a row
    /// whose species was replaced keeps the point that is
    /// now the new species' to own, dead or not.
    #[test]
    fn dead_or_removed_at_entry_clears_stale_point() {
        assert!(clear_stale_point(true, false, false));
        assert!(clear_stale_point(true, true, true));
        assert!(clear_stale_point(true, false, true));
        assert!(!clear_stale_point(true, true, false));
        assert!(!clear_stale_point(false, false, false));
        assert!(!clear_stale_point(false, true, true));
    }

    /// Search runs only for a loot-eligible (adult, AI-on),
    /// empty-mouthed fox with no fight on: each gate alone
    /// clears the walk target. The mouth verdict (an
    /// identifier parse in production) is judged only when
    /// the cheap gates pass, never for a gated fox.
    #[test]
    fn fox_search_state_gates() {
        let judged = std::cell::Cell::new(0);
        let held = |full: bool| {
            let judged = &judged;
            move || {
                judged.set(judged.get() + 1);
                full
            }
        };
        assert!(fox_search_wanted(true, held(false), false, false));
        assert_eq!(judged.get(), 1);
        assert!(!fox_search_wanted(false, held(false), false, false));
        assert!(!fox_search_wanted(true, held(false), true, false));
        assert!(!fox_search_wanted(true, held(false), false, true));
        assert_eq!(judged.get(), 1);
        assert!(!fox_search_wanted(true, held(true), false, false));
        assert_eq!(judged.get(), 2);
    }

    /// The fox pickup scan stops at the first candidate a
    /// full mouth cannot swap for at all (held food or the
    /// eat timer not run: even a food candidate fails
    /// `can_hold`), instead of testing every remaining stack
    /// in the pile every tick; an empty mouth takes without
    /// a food lookup, and while a swap is possible a
    /// non-food candidate is skipped for a later food one.
    /// The candidate's food verdict is looked up only in
    /// that last case, and the swap verdict is judged once
    /// for the whole scan segment: skipped candidates
    /// re-ask neither `can_hold` arm (the best case is
    /// memoised, and a non-food candidate's own arm is
    /// always false for an occupied mouth).
    #[test]
    fn fox_scan_stops_when_no_stack_can_be_held() {
        let lookups = std::cell::Cell::new(0);
        let counted = |food: bool| {
            lookups.set(lookups.get() + 1);
            food
        };
        let holds = std::cell::Cell::new(0);
        // Empty mouth: take, no swap judgement, no food
        // lookup.
        assert_eq!(
            fox_candidate_gate(
                false,
                &mut None,
                |_| {
                    holds.set(holds.get() + 1);
                    false
                },
                || counted(false),
            ),
            FoxCandidate::Take,
        );
        assert_eq!(lookups.get(), 0);
        assert_eq!(holds.get(), 0);
        // Full mouth, no swap possible: stop, still no
        // lookup for this or any later candidate, and the
        // memoised verdict stops the next candidate
        // without judging `can_hold` again.
        let mut swap = None;
        assert_eq!(
            fox_candidate_gate(
                true,
                &mut swap,
                |_| {
                    holds.set(holds.get() + 1);
                    false
                },
                || counted(true),
            ),
            FoxCandidate::Stop,
        );
        assert_eq!(
            fox_candidate_gate(
                true,
                &mut swap,
                |_| {
                    holds.set(holds.get() + 1);
                    true
                },
                || counted(true),
            ),
            FoxCandidate::Stop,
        );
        assert_eq!(lookups.get(), 0);
        assert_eq!(holds.get(), 1);
        // Swap possible (`can_hold` follows the candidate's
        // food verdict): non-food skipped, food taken, one
        // food lookup each — and however many non-food
        // stacks are skipped first, `can_hold` is judged
        // only for the first of them.
        let mut swap = None;
        for _ in 0..3 {
            assert_eq!(
                fox_candidate_gate(
                    true,
                    &mut swap,
                    |food| {
                        holds.set(holds.get() + 1);
                        food
                    },
                    || counted(false),
                ),
                FoxCandidate::Skip,
            );
        }
        assert_eq!(
            fox_candidate_gate(
                true,
                &mut swap,
                |food| {
                    holds.set(holds.get() + 1);
                    food
                },
                || counted(true),
            ),
            FoxCandidate::Take,
        );
        assert_eq!(lookups.get(), 4);
        assert_eq!(holds.get(), 2);
    }

    /// The candidate food verdict is memoised on the last
    /// item id judged: a repeated id (a fresh allocation
    /// of the same spelling, as each dropped stack is
    /// seeded) answers without a new `fox_food` lookup,
    /// a different id is judged fresh and replaces the
    /// memo, and returning to the first id pays again —
    /// only the last verdict is kept.
    #[test]
    fn candidate_food_is_memoised_on_the_last_item_id() {
        use horizon_client::items::ItemStack;
        let lookups = std::cell::Cell::new(0);
        let food = |item: &str| {
            lookups.set(lookups.get() + 1);
            item == "minecraft:cod"
        };
        let mut cache = None;
        let cobble = ItemStack::new("minecraft:cobblestone", 1).item;
        assert!(!candidate_food(&mut cache, &cobble, food));
        assert_eq!(lookups.get(), 1);
        // Same spelling, new allocation: memo hit.
        let cobble_again =
            ItemStack::new("minecraft:cobblestone", 64).item;
        assert!(!candidate_food(&mut cache, &cobble_again, food));
        assert_eq!(lookups.get(), 1);
        // A different id is judged fresh, food and all.
        let cod = ItemStack::new("minecraft:cod", 1).item;
        assert!(candidate_food(&mut cache, &cod, food));
        assert_eq!(lookups.get(), 2);
        // The memo now holds cod, so cobblestone pays
        // again rather than answering a stale verdict.
        assert!(!candidate_food(&mut cache, &cobble, food));
        assert_eq!(lookups.get(), 3);
    }

    /// The held verdicts are memoised across the candidates
    /// a fox scan skips: the same held stack (same item
    /// `Arc`, same count) is judged once, however many
    /// stacks are walked past; a changed count, a different
    /// stack or an emptied mouth is judged fresh, and an
    /// empty mouth never pays the food lookup.
    #[test]
    fn held_verdicts_are_memoised_across_skipped_candidates() {
        use horizon_client::items::ItemStack;
        let lookups = std::cell::Cell::new(0);
        let food = |item: &str| {
            lookups.set(lookups.get() + 1);
            item == "minecraft:cod"
        };
        let mut cache = None;
        let held = ItemStack::new("minecraft:cod", 1);
        assert_eq!(held_verdicts(&mut cache, Some(&held), food), (true, true));
        // Skipped candidates re-ask about the same stack
        // (a clone shares the item `Arc`): no new lookup.
        let same = held.clone();
        assert_eq!(held_verdicts(&mut cache, Some(&same), food), (true, true));
        assert_eq!(held_verdicts(&mut cache, Some(&held), food), (true, true));
        assert_eq!(lookups.get(), 1);
        // Count dropped to 0: an empty mouth, judged fresh
        // and never food, with no food lookup paid.
        let mut emptied = held.clone();
        emptied.count = 0;
        assert_eq!(
            held_verdicts(&mut cache, Some(&emptied), food),
            (false, false),
        );
        assert_eq!(lookups.get(), 1);
        // A different stack is judged fresh: occupied, and
        // its own food verdict is looked up.
        let other = ItemStack::new("minecraft:stick", 1);
        assert_eq!(
            held_verdicts(&mut cache, Some(&other), food),
            (true, false),
        );
        assert_eq!(lookups.get(), 2);
        // An emptied slot clears the memo, so the next
        // stack — even the one just judged — is fresh.
        assert_eq!(held_verdicts(&mut cache, None, food), (false, false));
        assert_eq!(
            held_verdicts(&mut cache, Some(&other), food),
            (true, false),
        );
        assert_eq!(lookups.get(), 3);
    }

    /// The rule read and the grid invalidate run on first
    /// use only, and at most once however many mobs then
    /// scan: a pass whose rows never reach a pickup/search
    /// scan (all dead/removed/unticked, loot-gated,
    /// full-mouthed or fighting) pays neither the
    /// `rule("mobGriefing")` string match nor the
    /// invalidate that forced the next scanning pass to
    /// rebuild the grid over every dropped item — both
    /// used to run at the pass start every tick a
    /// fox/dolphin row existed. The first read's verdict
    /// wins for the pass, true or false.
    #[test]
    fn rule_and_grid_are_paid_on_first_use_only() {
        let reads = std::cell::Cell::new(0);
        let mut griefing = None;
        assert!(grief_rule(&mut griefing, || {
            reads.set(reads.get() + 1);
            true
        }));
        assert!(grief_rule(&mut griefing, || {
            reads.set(reads.get() + 1);
            false
        }));
        assert_eq!(reads.get(), 1);
        let mut griefing = None;
        assert!(!grief_rule(&mut griefing, || false));
        assert!(!grief_rule(&mut griefing, || true));
        let rebuilds = std::cell::Cell::new(0);
        let mut ready = false;
        for _ in 0..3 {
            ensure_item_areas(&mut ready, || {
                rebuilds.set(rebuilds.get() + 1);
            });
        }
        assert_eq!(rebuilds.get(), 1);
    }

    fn close(got: [f64; 3], want: [f64; 3]) {
        for a in 0..3 {
            assert!(
                (got[a] - want[a]).abs() <= 1e-5,
                "axis {a}: got {got:?}, want {want:?}"
            );
        }
    }

    /// Facing south (yaw 0), level, no sideways draw: straight ahead
    /// (+Z) at 0.3, no climb — the `PlayWithItemsGoal` throw the
    /// pickup scan must not retake for 40 ticks.
    #[test]
    fn dolphin_throw_level_south_is_straight_ahead() {
        close(dolphin_throw_motion(0.0, 0.0, 0.0, 0.0), [0.0, 0.0, 0.3]);
    }

    /// `MoveToItemGoal` runs only for an AI-on, empty-mouthed
    /// dolphin, and swims to the nearest allowed in-water item
    /// (first on a tie), not the first in list order. The walk
    /// jumps the far pile through the item grid, and both the
    /// allowed verdict and the water probe run only for a
    /// stack that can still win: once a wet stack is best, a
    /// farther stack is neither judged nor probed, while a
    /// nearer dry or delayed stack does not block a farther
    /// wet one.
    #[test]
    fn dolphin_search_gates_and_nearest_item() {
        assert!(dolphin_search_wanted(true, || false));
        assert!(!dolphin_search_wanted(false, || false));
        assert!(!dolphin_search_wanted(true, || true));
        let pos = Vec3::new(0.5, 63.9, 0.5);
        let area = Aabb::new(
            Vec3::new(-8.0, 56.0, -8.0),
            Vec3::new(8.0, 72.0, 8.0),
        );
        // A far pile the grid jumps, then the candidates in
        // list order: farther wet first, nearer wet second.
        let mut dropped: Vec<_> =
            (0..20).map(|_| item_at(1000.0, 64.0, 1000.0)).collect();
        dropped.push(item_at(7.5, 63.9, 0.5));
        dropped.push(item_at(0.5, 63.9, 2.5));
        let probes = std::cell::Cell::new(0);
        let wet = |_: [i32; 3]| {
            probes.set(probes.get() + 1);
            true
        };
        let mut areas = ItemAreas::default();
        let mut scan = areas.scan(&dropped, 1, area);
        assert_eq!(
            nearest_search_item(
                &dropped, &mut scan, area, pos, allowed_item, wet,
            ),
            Some([0.5, 63.9, 2.5]),
        );
        // Both candidates could win when probed (the nearer
        // beats the farther best), one cell read each: the
        // first cell probed is already water.
        assert_eq!(probes.get(), 2);
        // Nearest first: the farther stack can no longer win
        // and is neither judged nor probed at all; a tie
        // keeps the first, likewise unjudged.
        dropped.truncate(20);
        dropped.push(item_at(0.5, 63.9, 2.5));
        dropped.push(item_at(7.5, 63.9, 0.5));
        dropped.push(item_at(0.5, 63.9, -1.5));
        probes.set(0);
        let verdicts = std::cell::Cell::new(0);
        let counted = |e: &ItemEntity| {
            verdicts.set(verdicts.get() + 1);
            allowed_item(e)
        };
        let mut scan = areas.scan(&dropped, 1, area);
        assert_eq!(
            nearest_search_item(
                &dropped, &mut scan, area, pos, counted, wet,
            ),
            Some([0.5, 63.9, 2.5]),
        );
        assert_eq!(probes.get(), 1);
        assert_eq!(verdicts.get(), 1);
        // A nearer delayed stack is judged and refused, and
        // does not block the farther wet one.
        dropped.truncate(20);
        let mut delayed = item_at(0.5, 63.9, 2.5);
        delayed.pickup_delay = 5;
        dropped.push(delayed);
        dropped.push(item_at(7.5, 63.9, 0.5));
        let mut scan = areas.scan(&dropped, 1, area);
        assert_eq!(
            nearest_search_item(
                &dropped, &mut scan, area, pos, allowed_item, wet,
            ),
            Some([7.5, 63.9, 0.5]),
        );
        // A nearer dry stack leaves the farther wet one to
        // win; no candidate at all is `None`.
        dropped.truncate(20);
        dropped.push(item_at(0.5, 63.9, 2.5));
        dropped.push(item_at(7.5, 63.9, 0.5));
        let east_water = |[x, _, _]: [i32; 3]| x >= 7;
        let mut scan = areas.scan(&dropped, 1, area);
        assert_eq!(
            nearest_search_item(
                &dropped, &mut scan, area, pos, allowed_item, east_water,
            ),
            Some([7.5, 63.9, 0.5]),
        );
        dropped.truncate(20);
        let mut scan = areas.scan(&dropped, 1, area);
        assert_eq!(
            nearest_search_item(
                &dropped, &mut scan, area, pos, allowed_item, wet,
            ),
            None,
        );
    }

    /// The fox search takes the first allowed item meeting
    /// its area in list order — a delayed near stack is
    /// passed over, the far pile the grid jumps never wins,
    /// and a search with only far stacks finds nothing.
    #[test]
    fn fox_search_first_allowed_item_in_list_order() {
        let area = Aabb::new(
            Vec3::new(-8.0, 56.0, -8.0),
            Vec3::new(8.0, 72.0, 8.0),
        );
        let mut dropped: Vec<_> =
            (0..20).map(|_| item_at(1000.0, 64.0, 1000.0)).collect();
        let mut delayed = item_at(1.5, 64.0, 0.5);
        delayed.pickup_delay = 5;
        dropped.push(delayed);
        dropped.push(item_at(3.5, 64.0, 0.5));
        dropped.push(item_at(0.5, 64.0, 0.5));
        let mut areas = ItemAreas::default();
        let mut scan = areas.scan(&dropped, 1, area);
        assert_eq!(
            first_search_item(&dropped, &mut scan, area),
            Some([3.5, 64.0, 0.5]),
        );
        dropped.truncate(20);
        let mut scan = areas.scan(&dropped, 1, area);
        assert_eq!(first_search_item(&dropped, &mut scan, area), None);
    }

    /// The pickup walk finds the same candidates in the
    /// same list order as the whole-list walk it replaced —
    /// a delayed stack, a dead stack and an out-of-reach
    /// stack in a met cell are passed over, the far pile
    /// the grid jumps never wins — both while the grid scan
    /// lasts and on the plain list walk (`None`) the caller
    /// falls back to after a pickup hook. A reach meeting
    /// no item cell is the empty scan the pickup gates skip.
    #[test]
    fn pickup_walk_first_allowed_item_in_reach_in_list_order() {
        let reach = Aabb::new(
            Vec3::new(-0.5, 64.0, -0.5),
            Vec3::new(1.5, 65.0, 1.5),
        );
        let mut dropped: Vec<_> =
            (0..20).map(|_| item_at(1000.0, 64.0, 1000.0)).collect();
        let mut delayed = item_at(0.5, 64.0, 0.5);
        delayed.pickup_delay = 5;
        dropped.push(delayed);
        let mut dead = item_at(0.5, 64.0, 0.5);
        dead.health = 0;
        dropped.push(dead);
        dropped.push(item_at(5.5, 64.0, 0.5));
        dropped.push(item_at(0.5, 64.0, 0.5));
        dropped.push(item_at(1.0, 64.0, 0.5));
        let mut areas = ItemAreas::default();
        let mut scan = areas.scan(&dropped, 1, reach);
        assert!(!scan.is_empty());
        assert_eq!(
            next_pickup_item(&dropped, Some(&mut scan), 0, reach),
            Some(23),
        );
        assert_eq!(
            next_pickup_item(&dropped, Some(&mut scan), 24, reach),
            Some(24),
        );
        assert_eq!(
            next_pickup_item(&dropped, Some(&mut scan), 25, reach),
            None,
        );
        // The post-hook plain walk agrees, candidate for
        // candidate, and still finds a stack the grid walk
        // for this reach would jump.
        assert_eq!(next_pickup_item(&dropped, None, 0, reach), Some(23));
        assert_eq!(next_pickup_item(&dropped, None, 24, reach), Some(24));
        assert_eq!(next_pickup_item(&dropped, None, 25, reach), None);
        let far_reach = Aabb::new(
            Vec3::new(999.5, 64.0, 999.5),
            Vec3::new(1000.5, 65.0, 1000.5),
        );
        assert_eq!(
            next_pickup_item(&dropped, None, 0, far_reach),
            Some(0),
        );
        dropped.truncate(20);
        let mut scan = areas.scan(&dropped, 1, reach);
        assert!(scan.is_empty());
        assert_eq!(
            next_pickup_item(&dropped, Some(&mut scan), 0, reach),
            None,
        );
    }

    /// The sideways draw caps at 0.02 and a pitched head trades the
    /// ahead share for the vertical share at 1.5x: pitch +90
    /// (looking straight down, Java `getXRot`) throws down at
    /// 0.45, pitch -90 throws up.
    #[test]
    fn dolphin_throw_sideways_and_pitch_shares() {
        close(
            dolphin_throw_motion(0.0, 0.0, 0.0, 0.02),
            [0.02, 0.0, 0.3],
        );
        close(
            dolphin_throw_motion(0.0, 90.0, 0.0, 0.0),
            [0.0, -0.45, 0.0],
        );
        close(
            dolphin_throw_motion(0.0, -90.0, 0.0, 0.0),
            [0.0, 0.45, 0.0],
        );
        // Facing west (yaw 90) the ahead share lands on -X.
        close(
            dolphin_throw_motion(90.0, 0.0, 0.0, 0.0),
            [-0.3, 0.0, 0.0],
        );
    }

    /// A corrupt non-finite facing/draw must not poison the
    /// throw with NaN motion (the stack would be lost at a
    /// NaN position): that share alone reads as 0, so the
    /// throw stays finite and level/south where the facing
    /// itself is the corrupt part. Likewise a non-finite
    /// throw origin is refused outright, so the caller keeps
    /// the stack held instead of emptying the mouth into a
    /// NaN/infinite spawn point.
    #[test]
    fn dolphin_throw_non_finite_state_stays_finite() {
        close(
            dolphin_throw_motion(f32::NAN, 0.0, 0.0, 0.0),
            [0.0, 0.0, 0.3],
        );
        close(
            dolphin_throw_motion(0.0, f32::INFINITY, 0.0, 0.0),
            [0.0, 0.0, 0.3],
        );
        close(
            dolphin_throw_motion(0.0, 0.0, f32::NAN, f32::NAN),
            [0.0, 0.0, 0.3],
        );
        // A finite share beside a corrupt one is kept: pitch
        // still throws down when only the yaw is NaN.
        close(
            dolphin_throw_motion(f32::NAN, 90.0, 0.0, 0.0),
            [0.0, -0.45, 0.0],
        );
        let pos = Vec3::new(1.5, 63.0, -2.5);
        assert_eq!(
            dolphin_throw_origin(pos, 63.6),
            Some([1.5, 63.6 - f64::from(0.3_f32), -2.5]),
        );
        assert_eq!(
            dolphin_throw_origin(Vec3::new(f64::NAN, 63.0, -2.5), 63.6),
            None,
        );
        assert_eq!(
            dolphin_throw_origin(Vec3::new(1.5, 63.0, f64::INFINITY), 63.6),
            None,
        );
        assert_eq!(dolphin_throw_origin(pos, f64::NAN), None);
    }

    /// A huge-but-finite facing/draw is the non-finite loss
    /// one step later: the radian product overflows and its
    /// sin/cos is NaN (or the sideways share is infinite),
    /// so the angles wrap into one turn and the draw clamps
    /// to its 0.02 cap — every motion stays finite and
    /// bounded, and a whole extra turn throws exactly as
    /// no turn does.
    #[test]
    fn dolphin_throw_huge_finite_state_stays_finite() {
        for motion in [
            dolphin_throw_motion(1e38, 0.0, 0.0, 0.0),
            dolphin_throw_motion(0.0, -1e38, 0.0, 0.0),
            dolphin_throw_motion(0.0, 0.0, 1e38, 0.02),
            dolphin_throw_motion(1e38, 1e38, 1e38, 1e38),
        ] {
            assert!(
                motion.iter().all(|c| c.is_finite() && c.abs() <= 0.47),
                "{motion:?}",
            );
        }
        close(
            dolphin_throw_motion(360.0, 0.0, 0.0, 0.0),
            [0.0, 0.0, 0.3],
        );
        close(
            dolphin_throw_motion(0.0, 0.0, 0.0, 1e30),
            [0.02, 0.0, 0.3],
        );
    }

    /// A corrupt non-finite look share must not spit the held
    /// stack at a NaN point (the mouth emptied into an entity
    /// nothing can pick back up): that share alone reads as
    /// 0, so the stack lands at the fox, a block up, with the
    /// finite shares kept. A non-finite feet point is refused
    /// outright, so the pickup aborts untouched instead.
    #[test]
    fn fox_spit_non_finite_look_stays_at_the_fox() {
        assert_eq!(
            fox_spit_origin([1.5, 64.0, -2.5], [0.0, 0.0, 1.0]),
            Some([1.5, 65.0, -1.5]),
        );
        assert_eq!(
            fox_spit_origin([1.5, 64.0, -2.5], [f64::NAN, 0.0, 1.0]),
            Some([1.5, 65.0, -1.5]),
        );
        assert_eq!(
            fox_spit_origin(
                [1.5, 64.0, -2.5],
                [1.0, f64::INFINITY, f64::NAN],
            ),
            Some([2.5, 65.0, -2.5]),
        );
        assert_eq!(
            fox_spit_origin([f64::NAN, 64.0, -2.5], [0.0; 3]),
            None,
        );
        assert_eq!(
            fox_spit_origin([1.5, f64::INFINITY, -2.5], [0.0; 3]),
            None,
        );
    }
}
