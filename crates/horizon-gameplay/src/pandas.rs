//! Bedrock status: live, sole owner. All three `pub` entry points
//! have production callers in `src/entities.rs` (none is unused, so
//! none can be demoted): `tick_pandas` runs in the loot pass
//! (`horizon_mob_loot_tick`) over `BedrockHorizonLevel` (which
//! implements `PandaLevel`), `interact_panda` runs from
//! `interact_mob`'s panda arm, and `panda_sneezed` runs in
//! `tick_mobs_impl`'s post-phase on the facade baby-sneeze event.
//! The facade ground-pickup/food-scan/interact/sneeze-startle
//! duplicates in `src/mob_passive.rs` are deleted (only gene,
//! sneeze-roll and rule helpers remain there). Held/sitting/age/
//! love/food-scan and sneeze-jump velocity sync back through
//! `apply_back`; `Panda.tick`'s worried head also runs in
//! `tick_pandas` (thunderstorm sit + meal reset, fair-weather
//! stand-up), syncing sitting/eat the same way.
//! `Panda.handleEating` (Horizon `mobs/panda.rs`, which the Bedrock
//! client shim does not carry) also runs here in `tick_pandas`: the
//! eat counter advances, bites sound, and a finished ground-food
//! meal clears the held stack and the sit flag, all syncing back
//! through the same `apply_back` held/sitting/eat cells. Without it
//! a panda that picked up or was given bamboo sat holding it
//! forever (`eat` stuck at the `start_eating` 1).
//! Pandas on the game side: the food they find on the ground and pick up
//! (`Mob.aiStep`, `Panda.pickUpItem`), the bamboo a player gives them
//! (`Panda.mobInteract`), the meal they then eat (`Panda.handleEating`)
//! and the start a sneeze gives the grown pandas about.
use crate::panda_level::PandaLevel;
use horizon_client::{
    entities::ItemEntity,
    items::ItemStack,
    join_seq::RestoreOrder,
    mobs::{Species, panda},
};
use horizon_core::{
    geometry::{Aabb, Vec3},
    random::RandomSource,
};

/// Bedrock harmonization of Java `minecraft:entity.panda.eat`
/// (`SoundEvents.PANDA_EAT`): the bridge `play_sound` only maps the
/// fox-spit/allay Java ids and otherwise strips a `minecraft:`
/// prefix, so the Java id reached the wire as the unknown Bedrock
/// sound `entity.panda.eat` and the bite was silent on the client.
/// Bedrock's own name (`mob_sound_base("panda")` + `.eat`, as the
/// facade sneeze path builds it) passes through unchanged.
const EAT_SOUND_BEDROCK: &str = "mob.panda.eat";

/// `Mob.aiStep` looting + `Panda.canPickUpAndEat`: a ground stack is
/// wanted only with no pickup delay, a live item entity, a non-empty
/// stack and an item in `#minecraft:panda_eats_from_ground`.
/// `ItemEntity.hasPickUpDelay` is `pickupDelay > 0`, so a negative
/// counter is pickable (as `foxes.rs`'s `allowed_item` reads it).
/// The tag test arrives as a closure and runs last: passing its
/// answer eagerly paid the `panda_eats_from_ground` lookup for
/// every in-reach stack a cheaper gate had already rejected —
/// a just-dropped stack still under its pickup delay above all,
/// per panda per tick.
fn wants_ground_food(
    pickup_delay: i64, health: i32, count: u32, eats: impl FnOnce() -> bool,
) -> bool {
    pickup_delay <= 0 && health > 0 && count > 0 && eats()
}

/// `Panda.pickUpItem` holds one and drops the rest back
/// (`dropItemStack(split(n-1))`): the take may proceed only
/// when that split rest actually spawned. A failed spawn
/// (`spawn_item_own` answering `None`, as `foxes.rs`'s split
/// already treats it) aborts the pickup with the ground stack
/// whole and the mouth untouched — proceeding took the one,
/// discarded the ground entity and silently lost the other
/// n-1 bamboo/cake. A single-item stack spawns no rest, so
/// nothing can fail it.
fn split_rest_spawned(count: u32, spawned: Option<u32>) -> bool {
    count <= 1 || spawned.is_some()
}

/// A worried panda does not eat bamboo or cake on its own: it
/// neither loots ground food (`Mob.aiStep`) nor seeks it
/// (`PandaSitGoal.findFood`), and only a player's hand-feeding
/// (`interact_panda`, then `handle_eating`) gives it a meal.
/// Without this gate a worried panda walked to dropped bamboo,
/// picked it up, sat and ate it exactly like any other gene.
fn eats_on_its_own(variant: u8) -> bool {
    variant != panda::WORRIED
}

/// `PandaSitGoal` only runs while `Panda.canPerformAction` holds
/// — not on its back, rolling, sitting or eating, and not a
/// worried panda in a thunderstorm — on top of the AI/worried
/// gates in `tick_pandas`. Without it an on-back or rolling panda
/// recorded a wide-box seek target and the movement pass (which
/// excludes only sitting/held/in-love pandas) walked it to the
/// food still lying on its back or rolling, and a sitting panda
/// rescanned every dropped item each tick for a target that
/// could never arm. The action test arrives as a closure and
/// runs last: answering it eagerly paid `can_perform_action`
/// (and the `scared` read feeding it) for every AI-off or
/// worried panda too, per tick, though those gates had already
/// settled the answer.
fn sit_goal_may_seek(
    can_pick_up_loot: bool, variant: u8, can_perform_action: impl FnOnce() -> bool,
) -> bool {
    can_pick_up_loot && eats_on_its_own(variant) && can_perform_action()
}

/// Whether the ground-pickup scan may run at all, with the
/// `entity_grief` hook asked last and only then: a full mouth,
/// no loot permission, the worried gene — or nothing lying on
/// the ground anywhere — means the scan cannot take anything,
/// so the hook must not be paid for it, per panda per tick.
/// The empty-ground case is the common one (no dropped items
/// in the world) and was the one gate missing: every hungry
/// panda still paid the hook each tick for a scan over an
/// empty list. The same empty list likewise settles the
/// sit-goal scan in `tick_pandas` without building it.
fn pickup_may_run(
    mouth_free: bool,
    can_loot: bool,
    variant: u8,
    has_dropped: bool,
    grief: impl FnOnce() -> bool,
) -> bool {
    mouth_free && can_loot && eats_on_its_own(variant) && has_dropped && grief()
}

/// The `mobGriefing` rule feeding that hook, read on first use
/// and cached for the rest of the pass: `tick_pandas` used to
/// read it (`rule("mobGriefing")`, a string match on the level)
/// at the pass start every tick, even with no panda in the
/// world or none whose pickup scan could run — the eager half
/// of the very hook `pickup_may_run` defers. The cache keeps
/// the old at-most-one-read-per-pass bound; the read now
/// happens only once a scan can actually take something.
fn grief_rule(cache: &mut Option<bool>, read: impl FnOnce() -> bool) -> bool {
    *cache.get_or_insert_with(read)
}

/// The retained dropped-item cells, rebuilt on first use and
/// kept for the rest of the pass: `tick_pandas` used to
/// invalidate them at the pass start every tick, even with no
/// panda in the world or none whose pickup/sit-goal scan could
/// run (full mouth, sitting/eating, worried, AI off) — paying
/// the rebuild over every dropped item for cell walks that
/// never happened. The flag keeps the old at-most-one-rebuild-
/// per-pass bound; the rebuild now happens only once a scan
/// actually walks the cells, and a later scan in the same pass
/// reuses it exactly as the pass-start rebuild was reused.
fn ensure_item_areas(ready: &mut bool, invalidate: impl FnOnce()) {
    if !*ready {
        invalidate();
        *ready = true;
    }
}

/// `PandaSitGoal.findFood`'s predicate is `canPickUpAndEat` alone —
/// mouth free and stack in `#minecraft:panda_eats_from_ground` —
/// not `Mob.aiStep`'s looting gate: a just-dropped bamboo still
/// under its pickup delay is food the goal seeks/sits for (the
/// delay only stops the take itself, above), and a panda already
/// holding a meal records no seek target. Sharing the pickup
/// predicate here hid fresh bamboo from the goal for the whole
/// delay and armed a seek target under a full mouth.
fn sit_goal_food(
    health: i32, count: u32, eats: impl FnOnce() -> bool, mouth_free: bool,
) -> bool {
    // The tag closure runs last, as in `wants_ground_food`:
    // eagerly answering it paid the lookup for dead/empty
    // stacks (and a full mouth) the cheaper gates reject.
    mouth_free && health > 0 && count > 0 && eats()
}

/// The dropped-item indices an `ItemAreas` cell walk yields, in
/// list order: `next_from(j)` answers the first index at or past
/// `j` lying in a cell the reach meets (or `len` when none is
/// left), so stacks in far cells are never yielded at all. Both
/// panda scans walk the cells this way, as the fox/dolphin/
/// looting passes over the same list already do: the gate this
/// replaces (`may_meet` on the wide box) only skipped a scan
/// when no item lay anywhere near, and whenever one item did,
/// the pickup and sit-goal scans each still walked the whole
/// dropped list bounds-testing every far stack in the world,
/// per panda per tick. The walk is lazy, so a caller that stops
/// early (the pickup `find`, `sit_food_scan` once both answers
/// are known) never asks the cells for the indices past its
/// deciding item either. A `next_from` answer behind the cursor
/// or past the list ends the walk instead of revisiting a stack,
/// and a cursor already past the last index ends it without
/// asking the cells at all: the walk this replaces paid one
/// extra `next_from(len)` cell query on every scan that ran to
/// the list's end (the full-scan fallback above all, where the
/// last stack is always yielded), per panda per tick, for an
/// answer the cursor already knew.
fn scan_indices(
    mut next_from: impl FnMut(usize) -> usize, len: usize,
) -> impl Iterator<Item = usize> {
    let mut j = 0;
    std::iter::from_fn(move || {
        if j >= len {
            return None;
        }
        let at = next_from(j);
        if at < j || at >= len {
            return None;
        }
        j = at + 1;
        Some(at)
    })
}

/// The panda ids `tick_pandas` snapshots before any hook runs,
/// in list order: the first sixteen ride inline and only a
/// seventeenth panda spills to a heap `Vec`. Collecting the
/// snapshot into a `Vec` outright allocated once per tick
/// whenever at least one panda was in the world, for a list
/// the pass only reads once, front to back, and drops. The
/// snapshot itself is unchanged — same ids, same order, taken
/// at the same point — so `snapshot_mob_index` relocates each
/// panda exactly as it did from the `Vec`; a spilled snapshot
/// allocates as the old collect did, just for the tail past
/// the inline sixteen.
struct PandaIds {
    inline: [u32; 16],
    len: usize,
    spill: Vec<u32>,
}

fn snapshot_panda_ids(ids: impl IntoIterator<Item = u32>) -> PandaIds {
    let mut snapshot = PandaIds {
        inline: [0; 16],
        len: 0,
        spill: Vec::new(),
    };
    for id in ids {
        if snapshot.len < snapshot.inline.len() {
            snapshot.inline[snapshot.len] = id;
            snapshot.len += 1;
        } else {
            snapshot.spill.push(id);
        }
    }
    snapshot
}

/// Next row of a snapshot-id pass over the mobs: where mob `id`
/// sits now, advancing `hint` past it. `tick_pandas` iterates a
/// snapshot of panda ids taken before any hook runs, relocating
/// each by id (as the fox/dolphin passes do): a previous panda's
/// pickup hooks (`spawn_item_own`/`on_item_pickup`/`take`) may
/// remove or insert mobs, so the former raw index range skipped
/// the panda that shifted into an already-passed index (no
/// pickup, meal or food scan that tick), ticked one twice when
/// a row was inserted before it, and panicked outright when the
/// list shrank below the range. The scan runs forward from the
/// hint, so an unshifted pass walks the mob list once in total,
/// and wraps only for a panda a hook shifted before the cursor.
/// Advancing past the row also visits each of two rows sharing
/// an id once, in list order. `None` when a hook already
/// removed the panda: it is not ticked.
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

/// Where row `id` sits now, given it sat at `at` before a hook
/// ran: the same row when nothing shifted, its new index when
/// the hook removed or inserted rows before it, `None` when
/// the hook removed the row itself. The pickup and meal hooks
/// are `&mut` level calls, so every index read before one —
/// the panda's own row for `hold`/sit/`eat`, the ground stack's
/// row for `discard_item` — must be relocated through here
/// before it is written through, or the write lands on
/// whatever mob or stack shifted into the stale index (or
/// panics past the end of a shrunken list). The search walks
/// outward from `at` (clamped to the shrunken list's end):
/// a hook that removed or inserted one row before this one
/// — the usual shift — is found in two or three id reads,
/// where the plain `position` scan this replaces re-read
/// every row from the list's start up to the shifted row,
/// per relocation. Each row is still read at most once, so
/// a row that is gone costs the same full scan as before,
/// and the nearest row carrying `id` wins: a duplicate id a
/// hook inserted far before `at` no longer shadows the row
/// that actually sat there.
fn relocated_index<T>(rows: &[T], at: usize, id: u32, id_of: impl Fn(&T) -> u32) -> Option<usize> {
    let center = at.min(rows.len().checked_sub(1)?);
    if id_of(&rows[center]) == id {
        return Some(center);
    }
    for d in 1..rows.len() {
        if let Some(lo) = center.checked_sub(d) {
            if id_of(&rows[lo]) == id {
                return Some(lo);
            }
        }
        if let Some(hi) = center.checked_add(d).filter(|&hi| hi < rows.len()) {
            if id_of(&rows[hi]) == id {
                return Some(hi);
            }
        }
    }
    None
}

/// The live panda row for `id`, relocated from `at` after a
/// hook: `None` when the hook removed the panda, killed it or
/// replaced its row, so no further state is written for it.
fn panda_row<L: PandaLevel + ?Sized>(l: &L, at: usize, id: u32) -> Option<usize> {
    let i = relocated_index(l.mobs(), at, id, |m| m.id)?;
    let m = &l.mobs()[i];
    (m.species() == Species::Panda && m.alive() && !m.removed).then_some(i)
}

/// One pass over the dropped items for `PandaSitGoal`, as
/// `(food_near, food_at)`: each item arrives as
/// `(wide_seek, near, position)` — already inside the 8-block box
/// and `canPickUpAndEat`, whether it is also inside the 6-block
/// box, and where it lies. The caller checks the wide bounds
/// first (the near box is its subset, so nothing near is
/// skipped) and only then the tag, and the pass stops as soon
/// as both answers are known: `food_at` is the first wide match
/// in list order, exactly as a plain `find` over the list chose
/// it, even when a later item is the near one.
fn sit_food_scan(
    items: impl IntoIterator<Item = (bool, bool, [f64; 3])>,
) -> (bool, Option<[f64; 3]>) {
    let mut food_near = false;
    let mut food_at = None;
    for (wide_seek, near, position) in items {
        if !wide_seek {
            continue;
        }
        if food_at.is_none() {
            food_at = Some(position);
        }
        food_near |= near;
        if food_near {
            break;
        }
    }
    (food_near, food_at)
}

/// One dropped stack's `(wide_seek, near)` for `sit_food_scan`,
/// deciding lazily what can still change either answer. Once a
/// wide food is known (`have_wide`, so `food_at` is set) and
/// this stack is outside the near box, it can change neither
/// answer — `food_at` keeps the first wide match and `near`
/// stays unset — so the `seek` tag lookup is not paid for it:
/// the scan this replaces ran that lookup on every wide-box
/// stack until a near food turned up, however many far stacks
/// lay past the first food. The other orders keep their
/// short-circuits too: outside the wide box neither closure
/// runs, and with no wide food yet the near test runs only for
/// a stack the tag already accepted.
fn sit_scan_item(
    wide_bounds: bool,
    have_wide: bool,
    near_bounds: impl FnOnce() -> bool,
    seek: impl FnOnce() -> bool,
) -> (bool, bool) {
    if !wide_bounds {
        return (false, false);
    }
    if have_wide {
        if !near_bounds() {
            return (false, false);
        }
        let food = seek();
        (food, food)
    } else if seek() {
        (true, near_bounds())
    } else {
        (false, false)
    }
}

/// `PandaSitGoal.findFood`'s `(near, wide)` boxes — the panda's
/// bounds inflated by 6 and by 8 — from one `bounds()` read:
/// the scan this replaces called `m.bounds()` twice back to
/// back for them, paying the dimensions lookup and box
/// arithmetic twice per panda per tick reaching the scan, for
/// two inflates of the same base box (`Aabb` is `Copy`, so the
/// boxes are exactly the ones the two reads produced).
fn sit_boxes(bounds: Aabb) -> (Aabb, Aabb) {
    (
        bounds.inflate(Vec3::new(6.0, 6.0, 6.0)),
        bounds.inflate(Vec3::new(8.0, 8.0, 8.0)),
    )
}

/// `ageUp((int) (-getAge() / 20 * 0.1F), true)` for a fed cub.
/// Saturating/clamped: a corrupt age must not overflow the negation
/// or age the cub backwards.
fn baby_age_up_seconds(age: i32) -> i32 {
    (((age.saturating_neg()) / 20) as f32 * 0.1).max(0.0) as i32
}

/// Which `Panda.mobInteract` food branch a click takes. The baby
/// branch is `isBaby() && canAgeUp()`: a baby an age lock holds
/// back does not pass — it falls through past the love branch
/// (its age is not 0) to sit-and-eat, exactly as
/// `panda_level`'s love decision keeps it answering
/// `Some((index, false))` for that routing. Returning the click
/// taken-but-unconsumed for such a cub (the old baby gate) meant
/// it could never be hand-fed a meal at all, however often the
/// player clicked it with bamboo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FeedBranch {
    AgeUp,
    Love,
    Sit,
}

fn feed_branch(is_baby: bool, can_age_up: bool, age: i32, in_love: i32) -> FeedBranch {
    if is_baby && can_age_up {
        FeedBranch::AgeUp
    } else if age == 0 && in_love <= 0 {
        FeedBranch::Love
    } else {
        FeedBranch::Sit
    }
}

/// How `Panda.mobInteract`'s sit-and-eat branch meets the panda
/// it was routed to. A sitting or in-water panda passes the
/// click unconsumed. Any other panda is offered `tryToSit`,
/// which vanilla gates on `canPerformAction` as well as dry
/// land: a rolling (or already-eating) panda does not sit, but
/// the branch still runs past the failed sit — `startEating`,
/// the held stack falling, the bamboo taken and consumed — so
/// that outcome is neither the pass nor a sit. The client
/// shim's `try_to_sit` carries only the water half of the gate,
/// so the `canPerformAction` half is decided here; without it
/// a hand-fed rolling panda sat down mid-roll and ate seated,
/// where vanilla leaves it rolling with the meal counter
/// running (and `handle_eating` then resets that counter for
/// a panda that never sat).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HandFeedSit {
    Pass,
    Sit,
    EatStanding,
}

fn hand_feed_sit(sitting: bool, in_water: bool, can_perform_action: bool) -> HandFeedSit {
    if sitting || in_water {
        HandFeedSit::Pass
    } else if can_perform_action {
        HandFeedSit::Sit
    } else {
        HandFeedSit::EatStanding
    }
}

/// `LivingEntity.jumpFromGround` as `Panda.afterSneeze` drives it:
/// no jump at or below the 1e-5 power floor, else the new vertical
/// velocity is the jump power but never below the current one.
/// A corrupt (non-finite) jump power or current velocity must not
/// jump at all: the caller writes the answer straight into
/// `velocity.y` and flags it for sync, so an infinite power or
/// velocity would ship as the panda's synced motion (the same
/// corrupt-seed guard `eat_sound_audible` puts on the bite sound).
/// A NaN velocity still jumps at the power — `f64::max` answers
/// the non-NaN side — overwriting the corrupt cell with a sane one.
fn sneeze_jump_vy(vy: f64, jump_power: f64) -> Option<f64> {
    (jump_power.is_finite() && jump_power > 1.0e-5)
        .then(|| jump_power.max(vy))
        .filter(|vy| vy.is_finite())
}

/// The sneeze jump the caller must actually write and sync:
/// `sneeze_jump_vy` answers the current velocity unchanged for a
/// panda already rising at or past its jump power, and writing
/// that same value back under `needs_sync` paid a velocity sync
/// for a jump that changed nothing. `None` here leaves both the
/// velocity cell and the sync flag exactly as they were — the
/// resulting motion is identical either way. A corrupt (NaN or
/// negative-infinite) velocity still answers the sane jump
/// power, which differs from the cell and so still syncs.
fn sneeze_jump_sync_vy(vy: f64, jump_power: f64) -> Option<f64> {
    sneeze_jump_vy(vy, jump_power).filter(|&new_vy| new_vy != vy)
}

/// `Panda.handleEating`'s finish roll: past 80 ticks a 1-in-20 roll
/// ends the meal; the held stack clears (and the panda gets up)
/// only past 100 ticks when what it holds is ground food. `None`
/// keeps eating. A non-ground-food held item (a player-given stack
/// a datapack retagged, say) ends the meal silently, still held.
/// `count` is the counter as the tick found it: Horizon checks the
/// bite and the finish against it and increments only at the end.
/// The ground-food test arrives as a closure and runs only past
/// 100: answering it eagerly paid the held-slot read and the
/// `panda_eats_from_ground` lookup on every successful finish
/// roll at 81..=100 too, where the answer cannot clear anything.
fn eat_finish(
    count: i32, finish_roll: bool, eats_from_ground: impl FnOnce() -> bool,
) -> Option<bool> {
    (count > 80 && finish_roll).then(|| count > 100 && eats_from_ground())
}

/// `addEatingParticles`' gate in `Panda.handleEating`: a bite on
/// every 5th tick of the counter as found, before the increment —
/// a meal that starts this tick (counter 1) does not bite, and the
/// first bite lands when the counter reaches 5, not 4.
fn eat_bite(count: i32) -> bool {
    count > 0 && count % 5 == 0
}

/// Whether a bite may reach `play_sound`: that channel takes the
/// position/volume/pitch verbatim onto the wire (the adapter
/// broadcasts it as a PlaySound packet whose position is
/// `pos * 8` as an `i32`), unlike `play_mob_sound`, whose guard
/// this mirrors. A panda seeded with a corrupt (non-finite or
/// wire-overflowing) position, or a broken random draw making
/// the volume/pitch non-finite or non-positive, must bite
/// silently — the draws themselves are still taken in
/// `handle_eating`, so the random stream is unchanged.
fn eat_sound_audible(silent: bool, at: [f64; 3], volume: f32, pitch: f32) -> bool {
    !silent
        && volume.is_finite()
        && volume > 0.0
        && pitch.is_finite()
        && pitch > 0.0
        && at.iter()
            .all(|c| c.is_finite() && c.abs() <= f64::from(i32::MAX) / 8.0)
}

/// `Panda.tick`'s worried head (Horizon `mobs/panda.rs::tick`, which
/// the Bedrock client shim does not carry), as `(sit, clear_eat)`:
/// a worried panda in a thunderstorm on dry land sits and its meal
/// is reset (`sit(true); eat(false)`), so `handle_eating` below
/// cannot advance, bite or finish it while scared; a worried panda
/// in any other weather — or swimming through the storm — that is
/// not eating is stood back up (`sit(false)`), so it only stays
/// seated for a meal already under way. `None` leaves both cells
/// alone. The bridge seeds `scared` as worried-and-thundering, so
/// `scared` carries the thunder half of the first branch, whose
/// Horizon form is `thundering && !in_water`: dropping that water
/// guard sat a swimming worried panda down in the water, stopped
/// its navigation and wiped its meal counter every thunder tick,
/// where Horizon leaves a mid-meal swimmer eating and stands a
/// non-eating one back up.
fn worried_tick(
    worried: bool, scared: bool, in_water: bool, eating: bool,
) -> Option<(bool, bool)> {
    if !worried {
        None
    } else if scared && !in_water {
        Some((true, true))
    } else if !eating {
        Some((false, false))
    } else {
        None
    }
}

/// `Panda.mobInteract`'s on-back get-up lives inside its bamboo
/// branch: only a food click gets a panda lying on its back up
/// (taken, nothing consumed). Any other click — empty hand, a
/// golden dandelion for a baby, a name tag — passes to the
/// caller's generic arms instead of being swallowed here and
/// clearing the on-back flag as a side effect.
fn get_up_takes_click(is_food: bool, on_back: bool) -> bool {
    is_food && on_back
}

/// What falls when a hand-fed panda takes the bamboo
/// (`Panda.mobInteract`'s sit branch): vanilla spawns the actual
/// main-hand stack (`spawnAtLocation(getMainHandItem())`), so its
/// damage and components fall with it — rebuilding a fresh stack
/// from the item id alone repaired a damaged held tool and
/// stripped its components. The count is the larger of the
/// stack's own and the panda state's `held_count` cell (the
/// bridge seeds the slot stack as a single and carries the count
/// in that cell), so neither authority can shrink the drop. An
/// empty/air stack is vanilla's `isEmpty` and drops nothing, and
/// infinite materials (`instabuild`) drop nothing either.
fn held_drop(stack: Option<&ItemStack>, held_count: u32, creative: bool) -> Option<ItemStack> {
    if creative {
        return None;
    }
    stack
        .filter(|s| s.count > 0 && !s.item.is_empty() && &*s.item != "minecraft:air")
        .map(|s| {
            let mut dropped = s.clone();
            dropped.count = dropped.count.max(held_count.max(1));
            dropped
        })
}

/// Horizon's `crumbs` (the `addEatingParticles` scatter): six
/// crumbs, each drawing three velocity floats then three position
/// floats from the panda's own random. This level has no particle
/// channel to show them on, but the draws themselves are part of
/// the meal: skipping them left every later draw on this panda —
/// the same tick's 1-in-20 finish roll past 80 first of all — on a
/// different stream than Horizon's.
fn draw_eating_crumbs<R: RandomSource>(random: &mut R) {
    for _ in 0..6 {
        for _ in 0..6 {
            random.next_float();
        }
    }
}

/// `Panda.handleEating` for the panda at `i`, copied from Horizon
/// `mobs/panda.rs::handle_eating` (itself `Panda.tick`'s tail, so
/// it runs after this tick's ground pickup and is not gated by
/// `can_pick_up_loot`/no-AI) and harmonized to Bedrock: the bite
/// sound goes through `MobLevel::play_sound` with the Bedrock id,
/// while the crumb particles and the `minecraft:eat` game event
/// have no channel on this level (the Bedrock client animates the
/// meal from the sitting + held-item state `apply_back` syncs) —
/// but the crumbs' RNG draws are still taken, below, so the
/// panda's random stream stays Horizon's.
/// RNG draws keep Horizon's order and short-circuits: the 1-in-80
/// start roll only for a sitting, unscared, holding, not-yet-eating
/// panda; then, against the counter as found, the bite
/// volume/pitch every 5th tick, then the 1-in-20 finish roll only
/// past 80, and the counter increments last (a meal that starts
/// this tick ends it at 2, a finishing meal never increments).
/// Horizon's `play` draws volume/pitch before its silent check, so
/// a silent panda still draws them and only the sound is dropped.
/// Returns the panda's row after the meal: the `play_sound`
/// hook is a `&mut` call that may shift the mob list (or remove
/// this panda), so the crumbs, the finish roll and the counter
/// write below relocate by `id` first. `None` when the hook
/// removed, killed or replaced the panda: its meal ends with it.
fn handle_eating<L: PandaLevel + ?Sized>(
    l: &mut L, mut i: usize, id: u32,
) -> Option<usize> {
    let (holds, sitting, scared, silent, eat, at) = {
        let m = &l.mobs()[i];
        (
            m.extra.main_hand_id().is_some(),
            panda::is_sitting(m),
            panda::scared(m),
            m.silent,
            m.extra.panda.as_ref().map_or(0, |s| s.eat),
            [m.position.x, m.position.y, m.position.z],
        )
    };
    let mut eat = eat;
    if eat <= 0 && sitting && !scared && holds {
        if l.parts().mobs[i].random.next_int_bound(80).unwrap_or(0) == 1 {
            eat = 1;
        }
    } else if !holds || !sitting {
        eat = 0;
    }
    if eat <= 0 {
        l.parts().mobs[i]
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .eat = 0;
        return Some(i);
    }
    // Horizon bites first: `addEatingParticles` reads the counter
    // as found, so its volume/pitch draws precede the finish
    // roll's, and a meal finishing on a multiple of 5 still bites.
    if eat_bite(eat) {
        let m = &mut l.parts().mobs[i];
        let volume = 0.5 + 0.5 * m.random.next_int_bound(2).unwrap_or(0) as f32;
        let pitch = (m.random.next_float() - m.random.next_float()) * 0.2 + 1.0;
        if eat_sound_audible(silent, at, volume, pitch) {
            l.play_sound(EAT_SOUND_BEDROCK, at, volume, pitch);
            // The sound hook may have shifted the mob list:
            // the crumbs, finish roll and counter below are
            // this panda's, not whoever shifted into `i`.
            i = panda_row(l, i, id)?;
        }
        // Horizon scatters the crumbs after the sound, and only
        // while it holds the meal; the particles have no channel
        // here, their draws do (see `draw_eating_crumbs`).
        if holds {
            draw_eating_crumbs(&mut l.parts().mobs[i].random);
        }
    }
    if eat > 80 {
        let finish_roll = l.parts().mobs[i].random.next_int_bound(20).unwrap_or(0) == 1;
        // Only a successful finish roll past 100 reads the tag
        // (see `eat_finish`); the other 19 ticks in 20 past 80,
        // and a finish at 81..=100, skip the lookup entirely.
        let finish = eat_finish(eat, finish_roll, || {
            l.mobs()[i]
                .extra
                .main_hand_id()
                .is_some_and(|item| l.panda_eats_from_ground(item))
        });
        if let Some(clear_held) = finish {
            let m = &mut l.parts().mobs[i];
            if clear_held {
                // `clearSlot(MAINHAND)` + `sit(false)`: the meal is
                // gone and the panda gets up; `apply_back` syncs
                // held/sitting/held-count from these cells.
                m.extra.set_main_hand_stack(None);
                let st = m.extra.panda.get_or_insert_with(Box::default);
                st.held_count = 0;
                st.flags &= !panda::FLAG_SIT;
            }
            m.extra.panda.get_or_insert_with(Box::default).eat = 0;
            return Some(i);
        }
    }
    // Horizon increments last, only for a meal that did not just
    // finish. Saturating: `eat` is seeded from persisted state,
    // and a corrupt counter at `i32::MAX` that keeps failing the
    // finish roll must not overflow-panic the tick (cf. the age
    // clamp).
    l.parts().mobs[i]
        .extra
        .panda
        .get_or_insert_with(Box::default)
        .eat = eat.saturating_add(1);
    Some(i)
}

/// A panda takes what lies at its feet when its mouth is free, and
/// looks for food within 6 and 8 blocks for `PandaSitGoal`.
pub fn tick_pandas<L: PandaLevel + ?Sized>(l: &mut L) {
    // Read on first use, not at the pass start (see `grief_rule`).
    let mut griefing = None;
    // The level's retained dropped-item cells, rebuilt from the
    // items as they lie now (as the fox/dolphin/looting passes
    // over the same list do) — but only once a scan below
    // actually walks them (see `ensure_item_areas`).
    let mut areas_ready = false;
    // Snapshot the panda ids first (see `snapshot_mob_index`):
    // a previous panda's pickup/meal hooks may shift the mob
    // list, and each panda is relocated by id at its turn.
    // Inline for the usual handful of pandas (see
    // `snapshot_panda_ids`): no heap allocation per tick.
    let PandaIds {
        inline,
        len,
        spill,
    } = snapshot_panda_ids(
        l.mobs()
            .iter()
            .filter(|m| m.species() == Species::Panda)
            .map(|m| m.id),
    );
    let mut hint = 0;
    for id in inline[..len].iter().copied().chain(spill) {
        let Some(mut i) = snapshot_mob_index(l.mobs(), &mut hint, id, |m| m.id) else {
            continue;
        };
        let p = l.parts();
        let m = &p.mobs[i];
        // `Mob.aiStep` never runs for a removed entity (the fox/dolphin
        // loops in `foxes.rs` guard the same way); without this a removed
        // panda still loots ground food and refreshes its sit-goal food.
        if m.species() != Species::Panda || !m.alive() || m.removed || !p.ticked.contains(&id) {
            continue;
        }
        let wants = |lv: &L, e: &ItemEntity| {
            wants_ground_food(
                e.pickup_delay,
                e.health,
                e.stack.count,
                || lv.panda_eats_from_ground(&e.stack.item),
            )
        };
        // Mob.aiStep: the items within the box grown by (1, 0, 1).
        let m = &l.mobs()[i];
        let (can_loot, variant, mouth_free) = (
            m.can_pick_up_loot(),
            m.extra.variant,
            m.extra.main_hand_id().is_none(),
        );
        // `entity_grief` is asked only when the pickup scan can
        // actually take something (see `pickup_may_run`): a full
        // mouth, no loot permission, the worried gene or an
        // empty dropped list never loots, so none of them pays
        // the hook either.
        let may_grief = pickup_may_run(
            mouth_free,
            can_loot,
            variant,
            !l.dropped().is_empty(),
            || {
                let rule = grief_rule(&mut griefing, || l.mob_griefing());
                l.entity_grief(id, rule)
            },
        );
        if may_grief {
            ensure_item_areas(&mut areas_ready, || l.parts().item_areas.invalidate());
            let reach = l.mobs()[i]
                .bounds()
                .inflate(Vec3::new(1.0, 0.0, 1.0));
            // The cell walk (see `scan_indices`): only stacks in
            // cells the reach meets are tested, in list order,
            // so the first wanted stack is the one a plain list
            // scan chose and far stacks cost nothing. Bounds
            // first: `wants` runs the tag lookup.
            let len = l.dropped().len();
            let mut scan = {
                let p = l.parts();
                p.item_areas.scan(p.dropped, p.next_entity, reach)
            };
            let taken = scan_indices(|j| scan.next_from(j, len), len).find(|&j| {
                let e = &l.dropped()[j];
                reach.intersects(e.bounds()) && wants(&*l, e)
            });
            if let Some(j) = taken {
                let before = l.dropped()[j].clone();
                let item_id = before.id;
                let at = {
                    let m = &l.mobs()[i];
                    [m.position.x, m.position.y, m.position.z]
                };
                // `Panda.pickUpItem`: the panda holds one; the rest of
                // the stack is dropped back (`dropItemStack(split(n-1))`,
                // same shape as `foxes.rs`), never swallowed whole.
                let split_ok = if before.stack.count > 1 {
                    let mut rest = before.stack.clone();
                    rest.count -= 1;
                    split_rest_spawned(before.stack.count, l.spawn_item_own(rest, at, 10))
                } else {
                    true
                };
                if !split_ok {
                    // The split rest never spawned (see
                    // `split_rest_spawned`): abort the pickup
                    // with the ground stack whole and the mouth
                    // untouched, rather than taking one and
                    // losing the rest. The failed spawn is still
                    // a hook that may have shifted the mob list,
                    // so relocate before the worried/meal/sit
                    // tail below — or end this panda's tick if
                    // the hook removed it.
                    let Some(at_i) = panda_row(l, i, id) else {
                        continue;
                    };
                    i = at_i;
                } else {
                    // The spawn hook may have shifted both lists:
                    // relocate this panda before naming its row to
                    // `onItemPickup`, and skip the advancement
                    // entirely when the hook removed the collector
                    // rather than crediting whoever shifted into
                    // `i`. `Panda.pickUpItem`'s `onItemPickup` is
                    // the advancement of whoever threw it.
                    if let Some(at_i) = panda_row(l, i, id) {
                        i = at_i;
                        l.on_item_pickup(i, &before);
                    }
                    // Relocate the ground stack by id after the
                    // hooks: discarding the stale `j` took whatever
                    // stack shifted into it, and a stack a hook
                    // already removed must not be discarded (or
                    // held) a second time. The original still
                    // leaves the ground when only the panda is
                    // gone, so the split rest above is not
                    // duplicated; only the hold/sit below needs
                    // the panda's row.
                    let taken_stack = relocated_index(l.dropped(), j, item_id, |e| e.id)
                        .map(|j| {
                            let e = l.discard_item(j);
                            l.take(id, e.clone());
                            e
                        });
                    // The worried/meal/sit tail below runs only
                    // for a surviving panda, at its current row:
                    // a hook that removed, killed or replaced it
                    // ends this panda's tick here instead of
                    // writing through the stale `i`.
                    let Some(at_i) = panda_row(l, i, id) else {
                        continue;
                    };
                    i = at_i;
                    if let Some(e) = taken_stack {
                        let m = &mut l.parts().mobs[i];
                        panda::hold(m, &e.stack.item, 1, true);
                        // `Panda.pickUpItem`'s tail: `sit(true)` +
                        // `startEating()` — unconditional, unlike the
                        // sit goal's water-guarded `try_to_sit`, so set
                        // the flag (and stop movement, as `sit(true)`
                        // does) directly. Without it a ground-food
                        // panda never sat in this state (`apply_back`
                        // only faked sitting from the held stack) and
                        // `handle_eating`'s 1-in-80 start roll was the
                        // only, delayed, way its meal ever began.
                        m.ai.zza = 0.0;
                        m.nav_stop();
                        m.extra.panda.get_or_insert_with(Box::default).flags |=
                            panda::FLAG_SIT;
                        panda::start_eating(m);
                    }
                }
            }
        }
        // `Panda.tick`'s worried head, after this tick's pickup
        // (Horizon runs it after `super.tick`'s looting) and before
        // the meal: without it a worried panda kept eating through
        // a thunderstorm — bites, finish roll and all — and sat
        // idle in fair weather, where Horizon resets the meal and
        // stands it up. Sitting/eat sync back through `apply_back`.
        {
            let m = &mut l.parts().mobs[i];
            let eating = m.extra.panda.as_ref().is_some_and(|s| s.eat > 0);
            if let Some((sit, clear_eat)) = worried_tick(
                m.extra.variant == panda::WORRIED,
                panda::scared(m),
                m.fluids.in_water,
                eating,
            ) {
                if sit {
                    // `sit(true)` also stops navigation and zeroes
                    // forward input (as the ground-pickup sit above
                    // does); setting the flag alone left a scared
                    // panda still walking its old path seated.
                    m.ai.zza = 0.0;
                    m.nav_stop();
                }
                let st = m.extra.panda.get_or_insert_with(Box::default);
                if sit {
                    st.flags |= panda::FLAG_SIT;
                } else {
                    st.flags &= !panda::FLAG_SIT;
                }
                if clear_eat {
                    st.eat = 0;
                }
            }
        }
        // `Panda.tick`'s tail: the meal advances (and can finish,
        // clearing held + sit) after this tick's pickup, before the
        // sit-goal food scan reads the mouth state. A bite sound
        // hook may have shifted the mob list (relocated inside)
        // or removed this panda.
        let Some(at_i) = handle_eating(l, i, id) else {
            continue;
        };
        i = at_i;
        let m = &l.mobs()[i];
        // The food scan feeds `PandaSitGoal`, a goal: a panda whose
        // AI is off (the bridge folds `no_ai` into `can_pick_up_loot`,
        // as `foxes.rs`'s search gate reads it) must not record a
        // seek target the movement pass would walk it to, neither
        // must a worried panda, which never seeks ground food on
        // its own (see `eats_on_its_own`), and neither must one
        // that cannot perform the goal's action — on its back,
        // rolling, sitting or eating (see `sit_goal_may_seek`).
        // Clear any stale scan instead of leaving the last target
        // armed, and skip the dropped-item scan entirely.
        if !sit_goal_may_seek(m.can_pick_up_loot(), m.extra.variant, || {
            panda::can_perform_action(m, panda::scared(m))
        }) {
            panda::set_food(&mut l.parts().mobs[i], false, None);
            continue;
        }
        // `findFood` reads `canPickUpAndEat`, not the looting
        // gate (see `sit_goal_food`): pickup delay does not hide
        // the food, a full mouth does — with a full mouth every
        // item fails the predicate, so record the empty scan
        // without walking the dropped list at all.
        if m.extra.main_hand_id().is_some() {
            panda::set_food(&mut l.parts().mobs[i], false, None);
            continue;
        }
        // Nothing on the ground anywhere settles the scan the
        // same way — `(false, None)`, exactly what the cell
        // walk over an empty list answers — without the two
        // bounds inflates or building the cell scan at all,
        // per panda per tick in a world with no dropped items.
        if l.dropped().is_empty() {
            panda::set_food(&mut l.parts().mobs[i], false, None);
            continue;
        }
        // Both boxes are read from the panda as it stands now,
        // after the pickup/meal hooks: the wide box this
        // replaces was read before them (and kept whenever no
        // hook ran), so a panda a hook had moved recorded food
        // against where it used to stand while the near box
        // already read its current bounds. One `bounds()` read
        // feeds both inflates (see `sit_boxes`).
        let (near, wide) = sit_boxes(m.bounds());
        ensure_item_areas(&mut areas_ready, || l.parts().item_areas.invalidate());
        let seek = |lv: &L, e: &ItemEntity| {
            sit_goal_food(
                e.health,
                e.stack.count,
                || lv.panda_eats_from_ground(&e.stack.item),
                true,
            )
        };
        // One bounds-first pass over the cell walk (see
        // `scan_indices`/`sit_food_scan`): only stacks in cells
        // the wide box meets are tested, in list order, the
        // wide bounds reject before the tag lookup, far stacks
        // past the first wide food skip that lookup entirely
        // (see `sit_scan_item`), and the pass stops once both
        // answers are known.
        let len = l.dropped().len();
        let mut scan = {
            let p = l.parts();
            p.item_areas.scan(p.dropped, p.next_entity, wide)
        };
        let mut have_wide = false;
        let (food_near, food_at) =
            sit_food_scan(scan_indices(|j| scan.next_from(j, len), len).map(|j| {
                let e = &l.dropped()[j];
                let bounds = e.bounds();
                let (wide_seek, near_food) = sit_scan_item(
                    wide.intersects(bounds),
                    have_wide,
                    || near.intersects(bounds),
                    || seek(&*l, e),
                );
                have_wide |= wide_seek;
                (
                    wide_seek,
                    near_food,
                    [e.position.x, e.position.y, e.position.z],
                )
            }));
        panda::set_food(&mut l.parts().mobs[i], food_near, food_at);
    }
}

/// `Panda.mobInteract` for a click with `item`; whether the click is taken.
pub fn interact_panda<L: PandaLevel + ?Sized>(l: &mut L, index: usize, item: &str) -> bool {
    // `Panda.mobInteract` only ever runs on a live panda; a stale index
    // (the animal left the interaction, as `panda_love_decision` allows)
    // must pass the click, not panic or mutate whatever mob sits there.
    match l.mobs().get(index) {
        Some(m) if m.species() == Species::Panda && m.alive() && !m.removed => {}
        _ => return false,
    }
    let m = &mut l.parts().mobs[index];
    if panda::scared(m) {
        return false;
    }
    // Only a bamboo click reaches the on-back get-up (see
    // `get_up_takes_click`); anything that is not bamboo — a
    // baby's golden dandelion included — passes back to the
    // caller's generic arms with the on-back flag untouched.
    let is_food = m.kind.food.iter().any(|f| f == item);
    let on_back = m
        .extra
        .panda
        .as_ref()
        .is_some_and(|st| st.flags & panda::FLAG_ON_BACK != 0);
    if get_up_takes_click(is_food, on_back) {
        panda::get_up(m);
        return true;
    }
    if !is_food {
        return false;
    }
    if m.ai.target.is_some() {
        // `Panda.setGotBamboo(true)`: fed while it has a target, it
        // stops treating that target as prey. The client shim only
        // exposes the `panda::got_bamboo` getter, so write the state
        // directly instead of calling the getter as a no-op.
        m.extra.panda.get_or_insert_with(Box::default).got_bamboo = true;
    }
    let mut at = [m.position.x, m.position.y, m.position.z];
    let mut dropped = None;
    // Vanilla answers PASS for the age-locked baby and the
    // sitting/in-water adult below, but only after `setGotBamboo`
    // above has already mutated the panda; the bridge level is
    // dropped unless the click is taken, so those PASSes answer
    // taken-but-unconsumed (as the love `None` below does) or the
    // got-bamboo target clear would never sync back.
    let mut sit_index = None;
    // `feed_branch` carries the age-lock fall-through: only a
    // baby that can age up takes the age-up branch; an
    // age-locked cub sits and eats like a cooldown adult.
    match feed_branch(
        m.is_baby(),
        horizon_client::mobs::ai::can_age_up(m),
        m.extra.age,
        m.extra.in_love,
    ) {
        FeedBranch::AgeUp => {
            let seconds = baby_age_up_seconds(m.extra.age);
            horizon_client::mobs::ai::age_up(m, seconds, true);
        }
        FeedBranch::Love => {
            let Some((index, loved)) = l.panda_love_decision(index) else {
                return true;
            };
            if !loved {
                // `canFallInLove` refused (a decision override): vanilla
                // falls to the sit-and-eat branch, it does not consume
                // the bamboo for nothing.
                sit_index = Some(index);
            } else {
                // The decision may remap the index; a remap that no longer
                // names a live panda must not panic or put love on whatever
                // mob sits there. Same taken-but-unconsumed answer as the
                // `None` decision above.
                match l.mobs().get(index) {
                    Some(m) if m.species() == Species::Panda && m.alive() && !m.removed => {}
                    _ => return true,
                }
                let m = &mut l.parts().mobs[index];
                m.extra.in_love = 600;
                m.extra.love_player = true;
                l.panda_in_love(index);
            }
        }
        FeedBranch::Sit => {
            sit_index = Some(index);
        }
    }
    if let Some(index) = sit_index {
        // A remapped sit target that no longer names a live panda
        // passes taken-but-unconsumed, as the love remap above.
        match l.mobs().get(index) {
            Some(m) if m.species() == Species::Panda && m.alive() && !m.removed => {}
            _ => return true,
        }
        // Only this branch reads `is_creative` (for `held_drop`
        // below): reading it at the click's start paid the hook
        // for every click routed here — stale index, scared,
        // on-back get-up, non-food, age-up and love included —
        // none of which drops a held stack. Read here it also
        // sits next to `consume_held`'s re-read after the branch,
        // the pair the level contract keeps in one mode.
        let creative = l.is_creative();
        let m = &mut l.parts().mobs[index];
        at = [m.position.x, m.position.y, m.position.z];
        // `hand_feed_sit` carries `tryToSit`'s full gate: a
        // rolling/eating panda (`can_perform_action` false,
        // the scared half read as in `tick_pandas`) is not
        // seated by the shim's water-only `try_to_sit`, but
        // still starts eating and takes the bamboo below.
        match hand_feed_sit(
            panda::is_sitting(m),
            m.fluids.in_water,
            panda::can_perform_action(m, panda::scared(m)),
        ) {
            HandFeedSit::Pass => return true,
            HandFeedSit::Sit => panda::try_to_sit(m),
            HandFeedSit::EatStanding => {}
        }
        panda::start_eating(m);
        // What it held falls, unless the player has infinite
        // materials: the actual stack, damage/components and all
        // (see `held_drop`), not a fresh id-only stack.
        dropped = held_drop(
            m.extra.main_hand_stack(),
            panda::held_count(m),
            creative,
        );
        // `Panda.mobInteract` calls `setGuaranteedDrop(MAINHAND)` for
        // the bamboo it takes (as ground pickup above already does):
        // without it the held bamboo keeps the default drop chance
        // and can vanish on death instead of always dropping.
        panda::hold(m, item, 1, true);
    }
    l.consume_held();
    if let Some(stack) = dropped {
        l.spawn_item(stack, at, [0.0, 0.2, 0.0], 10, None);
    }
    true
}

/// `Panda.afterSneeze`: the grown pandas within 10 blocks of a cub jump.
pub fn panda_sneezed<L: PandaLevel + ?Sized>(l: &mut L, id: u32) {
    // `afterSneeze` only ever runs on the live cub that sneezed; a
    // stale id naming a dead, removed or non-panda mob startles nobody.
    let Some(area) = l
        .mobs()
        .iter()
        .find(|m| m.id == id && m.species() == Species::Panda && m.alive() && !m.removed)
        .map(|m| m.bounds().inflate(Vec3::new(10.0, 10.0, 10.0)))
    else {
        return;
    };
    let mut mobs = l.parts().mobs.lift();
    l.after_mobs_lifted();
    let w = l.mob_world();
    for m in &mut mobs {
        // `getEntitiesOfClass` only returns live, non-removed entities.
        if m.species() == Species::Panda
            && m.alive()
            && !m.removed
            && !m.is_baby()
            && m.on_ground
            && !m.fluids.in_water
            && panda::can_perform_action(m, panda::scared(m))
            && area.intersects(m.bounds())
        {
            // LivingEntity.jumpFromGround; sync only when the
            // jump actually changes the velocity (see
            // `sneeze_jump_sync_vy`).
            if let Some(vy) = sneeze_jump_sync_vy(m.velocity.y, f64::from(m.jump_power(&w))) {
                m.needs_sync = true;
                m.velocity.y = vy;
            }
        }
    }
    l.parts().mobs.restore(mobs, RestoreOrder::SurvivorsFirst);
}

#[cfg(test)]
mod tests {
    use super::{
        EAT_SOUND_BEDROCK, baby_age_up_seconds, draw_eating_crumbs, eat_bite, eat_finish,
        eat_sound_audible, eats_on_its_own, feed_branch, FeedBranch,
        get_up_takes_click, hand_feed_sit, HandFeedSit, held_drop,
        ensure_item_areas, grief_rule, pickup_may_run, relocated_index, scan_indices,
        sit_boxes, snapshot_mob_index, snapshot_panda_ids, sit_food_scan, sit_goal_food,
        sit_goal_may_seek,
        sit_scan_item,
        sneeze_jump_sync_vy, sneeze_jump_vy, split_rest_spawned, wants_ground_food,
        worried_tick,
    };
    use horizon_core::random::{LegacyRandom, RandomSource};

    #[test]
    fn eat_sound_is_the_bedrock_name_not_the_java_id() {
        // The bridge strips only a `minecraft:` prefix (fox/allay
        // aside), so the Java id would ship as `entity.panda.eat`,
        // which no Bedrock client knows; pin the Bedrock name.
        assert_eq!(EAT_SOUND_BEDROCK, "mob.panda.eat");
    }

    #[test]
    fn ground_food_needs_no_delay_live_nonempty_and_tagged() {
        assert!(wants_ground_food(0, 5, 1, || true));
        // `hasPickUpDelay` is `> 0`: a negative counter is pickable.
        assert!(wants_ground_food(-1, 5, 1, || true));
        assert!(!wants_ground_food(1, 5, 1, || true));
        assert!(!wants_ground_food(0, 0, 1, || true));
        assert!(!wants_ground_food(0, 5, 0, || true));
        assert!(!wants_ground_food(0, 5, 1, || false));
    }

    #[test]
    fn ground_pickup_aborts_when_the_split_rest_cannot_spawn() {
        // A stack of one spawns no rest: the take proceeds.
        assert!(split_rest_spawned(1, None));
        // A split whose rest spawned: the take proceeds, the
        // panda holds one and the rest lies back on the ground.
        assert!(split_rest_spawned(2, Some(7)));
        assert!(split_rest_spawned(64, Some(7)));
        // A split whose rest failed to spawn must abort: the
        // old code ignored the `None`, took one, discarded the
        // ground stack and lost the other n-1 items.
        assert!(!split_rest_spawned(2, None));
        assert!(!split_rest_spawned(64, None));
    }

    #[test]
    fn worried_panda_never_seeks_or_loots_ground_food_on_its_own() {
        // Worried is the one gene that does not eat bamboo/cake
        // on its own — no ground pickup, no sit-goal seek; only
        // hand-feeding reaches its meal. Every other gene does.
        assert!(!eats_on_its_own(super::panda::WORRIED));
        for variant in [
            0, // normal
            super::panda::LAZY,
            super::panda::PLAYFUL,
            4, // brown (no client const)
            super::panda::WEAK,
            super::panda::AGGRESSIVE,
        ] {
            assert!(eats_on_its_own(variant), "variant {variant}");
        }
    }

    #[test]
    fn sit_goal_food_ignores_pickup_delay_but_needs_a_free_mouth() {
        // `findFood` is `canPickUpAndEat` only: fresh bamboo under
        // its pickup delay (which `wants_ground_food` rejects for
        // the take) is still seek/sit food...
        assert!(!wants_ground_food(40, 5, 1, || true));
        assert!(sit_goal_food(5, 1, || true, true));
        // ...but a panda already holding a meal seeks nothing,
        // and dead/empty/untagged stacks are not food either way.
        assert!(!sit_goal_food(5, 1, || true, false));
        assert!(!sit_goal_food(0, 1, || true, true));
        assert!(!sit_goal_food(5, 0, || true, true));
        assert!(!sit_goal_food(5, 1, || false, true));
    }

    #[test]
    fn ground_food_tag_lookup_runs_only_past_the_cheap_gates() {
        use std::cell::Cell;
        // Regression: the tag answer used to arrive eagerly, so
        // `panda_eats_from_ground` ran for every in-reach stack
        // even when delay/health/count (pickup) or mouth/health/
        // count (sit goal) had already rejected it.
        let lookups = Cell::new(0);
        let tag = || {
            lookups.set(lookups.get() + 1);
            true
        };
        assert!(!wants_ground_food(40, 5, 1, tag));
        assert!(!wants_ground_food(0, 0, 1, tag));
        assert!(!wants_ground_food(0, 5, 0, tag));
        assert!(!sit_goal_food(5, 1, tag, false));
        assert!(!sit_goal_food(0, 1, tag, true));
        assert!(!sit_goal_food(5, 0, tag, true));
        assert_eq!(lookups.get(), 0, "tag lookup paid for a rejected stack");
        // Past every cheap gate the lookup still decides, once.
        assert!(wants_ground_food(0, 5, 1, tag));
        assert!(sit_goal_food(5, 1, tag, true));
        assert_eq!(lookups.get(), 2);
    }

    #[test]
    fn sit_goal_seeks_only_while_the_panda_can_perform_action() {
        use std::cell::Cell;
        // Awake, AI on: the goal may seek.
        assert!(sit_goal_may_seek(true, 0, || true));
        // On its back, rolling, sitting or eating
        // (`can_perform_action` false): no seek target is recorded
        // for the movement pass to walk it to, and no dropped-item
        // scan runs for a target that could never arm.
        assert!(!sit_goal_may_seek(true, 0, || false));
        // AI off (`no_ai`, folded into `can_pick_up_loot`) and the
        // worried gene never seek either, action or not — and
        // regression: the action test (with its `scared` read)
        // must not even run for them, as it did when its answer
        // arrived eagerly, per panda per tick.
        let actions = Cell::new(0);
        let action = || {
            actions.set(actions.get() + 1);
            true
        };
        assert!(!sit_goal_may_seek(false, 0, action));
        assert!(!sit_goal_may_seek(true, super::panda::WORRIED, action));
        assert_eq!(actions.get(), 0, "action test paid for a settled gate");
        // Past both cheap gates it still decides, once.
        assert!(sit_goal_may_seek(true, 0, action));
        assert_eq!(actions.get(), 1);
    }

    #[test]
    fn pickup_gate_skips_the_grief_hook_when_nothing_lies_on_the_ground() {
        use std::cell::Cell;
        // Regression: the grief hook was asked for every hungry
        // panda every tick even with an empty dropped list, when
        // the pickup scan cannot take anything. The hook now
        // runs only once every cheap gate — empty ground
        // included — has passed.
        let hooks = Cell::new(0);
        let grief = || {
            hooks.set(hooks.get() + 1);
            true
        };
        assert!(!pickup_may_run(true, true, 0, false, grief));
        // The older gates keep their short-circuit too: full
        // mouth, no loot permission, the worried gene.
        assert!(!pickup_may_run(false, true, 0, true, grief));
        assert!(!pickup_may_run(true, false, 0, true, grief));
        assert!(!pickup_may_run(
            true,
            true,
            super::panda::WORRIED,
            true,
            grief
        ));
        assert_eq!(hooks.get(), 0, "grief hook paid for a scan that cannot run");
        // Past every gate the hook still decides, once — and a
        // refusal still blocks the pickup.
        assert!(pickup_may_run(true, true, 0, true, grief));
        assert_eq!(hooks.get(), 1);
        assert!(!pickup_may_run(true, true, 0, true, || false));
        // The sit-goal fast path records exactly what the scan
        // over an empty list answered.
        assert_eq!(
            sit_food_scan(std::iter::empty::<(bool, bool, [f64; 3])>()),
            (false, None)
        );
    }

    #[test]
    fn grief_rule_is_read_once_and_only_on_first_use() {
        use std::cell::Cell;
        // Regression: the rule was read at the pass start every
        // tick, even with no panda whose pickup scan could run.
        // The cache starts unread, the first use reads once,
        // and later pandas in the pass reuse that answer.
        let reads = Cell::new(0);
        let mut cache = None;
        assert_eq!(reads.get(), 0, "rule read before any scan could run");
        assert!(grief_rule(&mut cache, || {
            reads.set(reads.get() + 1);
            true
        }));
        assert!(!grief_rule(&mut cache, || {
            reads.set(reads.get() + 1);
            false
        }));
        assert_eq!(reads.get(), 1, "rule re-read within one pass");
        // A refused rule caches the same way.
        let mut cache = None;
        assert!(!grief_rule(&mut cache, || false));
        assert!(!grief_rule(&mut cache, || true));
    }

    #[test]
    fn item_areas_are_rebuilt_once_and_only_for_a_scan_that_runs() {
        use std::cell::Cell;
        // Regression: the dropped-item cells were invalidated
        // at the pass start every tick, even with no panda or
        // none whose pickup/sit-goal scan could run. The flag
        // starts unready with no rebuild paid...
        let rebuilds = Cell::new(0);
        let mut ready = false;
        assert_eq!(rebuilds.get(), 0, "cells rebuilt before any scan could run");
        // ...the first scan that actually walks the cells
        // rebuilds them once...
        ensure_item_areas(&mut ready, || rebuilds.set(rebuilds.get() + 1));
        assert!(ready);
        assert_eq!(rebuilds.get(), 1);
        // ...and later scans in the same pass reuse that
        // rebuild, as they reused the pass-start one.
        ensure_item_areas(&mut ready, || rebuilds.set(rebuilds.get() + 1));
        ensure_item_areas(&mut ready, || rebuilds.set(rebuilds.get() + 1));
        assert_eq!(rebuilds.get(), 1, "cells rebuilt twice within one pass");
    }

    #[test]
    fn sit_boxes_are_the_6_and_8_inflates_of_one_bounds_read() {
        use horizon_core::geometry::{Aabb, Vec3};
        // The boxes the two back-to-back `m.bounds()` reads
        // produced, now from the single base box.
        let base = Aabb::new(Vec3::new(0.0, 64.0, 0.0), Vec3::new(1.3, 65.25, 1.3));
        let (near, wide) = sit_boxes(base);
        assert_eq!(near, base.inflate(Vec3::new(6.0, 6.0, 6.0)));
        assert_eq!(wide, base.inflate(Vec3::new(8.0, 8.0, 8.0)));
        // Food 7 blocks out is near, food 8 blocks out is only
        // wide — the distinction `sit_food_scan` records.
        let at = |x: f64| Aabb::new(Vec3::new(x, 64.0, 0.0), Vec3::new(x + 0.25, 64.25, 0.25));
        assert!(near.intersects(at(7.0)) && wide.intersects(at(7.0)));
        assert!(!near.intersects(at(8.0)) && wide.intersects(at(8.0)));
    }

    #[test]
    fn sit_food_scan_is_one_pass_and_keeps_the_first_wide_match() {
        // No wide seek food: no near flag, no target.
        assert_eq!(
            sit_food_scan([(false, false, [1.0, 0.0, 0.0])]),
            (false, None)
        );
        // `food_at` stays the first wide match in list order (the
        // old `find`), even when a later item is the near one.
        assert_eq!(
            sit_food_scan([
                (true, false, [7.0, 64.0, 0.0]),
                (true, true, [3.0, 64.0, 0.0]),
                (true, true, [1.0, 64.0, 0.0]),
            ]),
            (true, Some([7.0, 64.0, 0.0]))
        );
        // Wide-only food still records its target, near unset.
        assert_eq!(
            sit_food_scan([(false, false, [0.0; 3]), (true, false, [8.0, 64.0, 0.0])]),
            (false, Some([8.0, 64.0, 0.0]))
        );
        // The pass stops once both answers are known: items after
        // a near wide match are never even produced, so their
        // bounds/tag checks never run.
        let scanned = sit_food_scan((0..).map(|n| {
            assert_eq!(n, 0, "scan polled past the deciding item");
            (true, true, [2.0, 64.0, 0.0])
        }));
        assert_eq!(scanned, (true, Some([2.0, 64.0, 0.0])));
    }

    #[test]
    fn sit_scan_item_skips_the_tag_lookup_for_far_stacks_past_the_first_food() {
        use std::cell::Cell;
        // A wide food is already known and this stack is far:
        // it can change neither answer, so the tag lookup must
        // not run (the old scan paid it for every such stack).
        let seeks = Cell::new(0);
        let item = sit_scan_item(true, true, || false, || {
            seeks.set(seeks.get() + 1);
            true
        });
        assert_eq!(item, (false, false));
        assert_eq!(seeks.get(), 0, "far stack past the first food paid the tag lookup");
        // A near stack past the first food still decides
        // `food_near`, so its tag lookup does run.
        let item = sit_scan_item(true, true, || true, || {
            seeks.set(seeks.get() + 1);
            true
        });
        assert_eq!(item, (true, true));
        assert_eq!(seeks.get(), 1);
        // No wide food yet: the tag decides, and the near test
        // runs only for accepted food.
        let nears = Cell::new(0);
        let item = sit_scan_item(
            true,
            false,
            || {
                nears.set(nears.get() + 1);
                true
            },
            || false,
        );
        assert_eq!(item, (false, false));
        assert_eq!(nears.get(), 0);
        assert_eq!(sit_scan_item(true, false, || true, || true), (true, true));
        assert_eq!(sit_scan_item(true, false, || false, || true), (false, false));
        // Outside the wide box neither test runs.
        assert_eq!(
            sit_scan_item(
                false,
                false,
                || panic!("near test ran outside the wide box"),
                || panic!("tag lookup ran outside the wide box"),
            ),
            (false, false)
        );
    }

    #[test]
    fn cell_walk_yields_only_near_indices_in_list_order_and_stops_early() {
        // Eight dropped stacks, only indices 2 and 5 in cells the
        // reach meets: the walk yields exactly those, in list
        // order — the old `may_meet` gate let one near stack
        // send both panda scans bounds-testing all eight.
        let walk = |j: usize| [2, 5].into_iter().find(|&at| at >= j).unwrap_or(8);
        assert_eq!(scan_indices(walk, 8).collect::<Vec<_>>(), vec![2, 5]);
        // The pickup `find` stops at its deciding stack: the
        // skipped far indices and the later near one are never
        // tested.
        let mut tested = Vec::new();
        let taken = scan_indices(walk, 8).find(|&at| {
            tested.push(at);
            at == 2
        });
        assert_eq!(taken, Some(2));
        assert_eq!(tested, vec![2]);
        // No near cell at all: an empty walk, no stack tested.
        assert_eq!(scan_indices(|_| 8, 8).count(), 0);
        // The cells' full-scan fallback (most stacks near) walks
        // the list in order, unchanged.
        assert_eq!(
            scan_indices(|j| j, 3).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
        // An answer behind the cursor ends the walk rather than
        // revisiting a stack.
        assert_eq!(scan_indices(|_| 0, 3).collect::<Vec<_>>(), vec![0]);
        // Regression: a walk that yields the last index used to
        // ask the cells once more at the cursor past the end
        // (`next_from(len)`) before ending — one wasted cell
        // query per exhausting scan. The cursor now ends the
        // walk itself, and an empty list never asks at all.
        use std::cell::Cell;
        let asks = Cell::new(0);
        let counted = |j: usize| {
            asks.set(asks.get() + 1);
            j
        };
        assert_eq!(scan_indices(counted, 3).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert_eq!(asks.get(), 3, "cells asked past the last index");
        asks.set(0);
        assert_eq!(scan_indices(counted, 0).count(), 0);
        assert_eq!(asks.get(), 0, "cells asked for an empty list");
    }

    #[test]
    fn baby_age_up_is_ten_percent_of_remaining_growth() {
        // -24000 ticks to adult: 24000 / 20 * 0.1 = 120 seconds.
        assert_eq!(baby_age_up_seconds(-24000), 120);
        assert_eq!(baby_age_up_seconds(-200), 1);
        assert_eq!(baby_age_up_seconds(0), 0);
        // Adult / cooldown ages never age backwards; corrupt ages clamp.
        assert_eq!(baby_age_up_seconds(6000), 0);
        assert_eq!(baby_age_up_seconds(i32::MIN), baby_age_up_seconds(-i32::MAX));
    }

    #[test]
    fn age_locked_baby_panda_sits_and_eats_instead_of_passing() {
        // A cub that can age up takes the age-up branch.
        assert_eq!(feed_branch(true, true, -24000, 0), FeedBranch::AgeUp);
        // An age-locked cub (`can_age_up` false) falls through to
        // sit-and-eat — the old baby gate returned its click
        // taken-but-unconsumed, so it could never be hand-fed.
        assert_eq!(feed_branch(true, false, -24000, 0), FeedBranch::Sit);
        // Adults: love only at age 0 out of love; a breeding
        // cooldown or an already-loving adult sits and eats.
        assert_eq!(feed_branch(false, false, 0, 0), FeedBranch::Love);
        assert_eq!(feed_branch(false, false, 0, 600), FeedBranch::Sit);
        assert_eq!(feed_branch(false, false, 6000, 0), FeedBranch::Sit);
    }

    #[test]
    fn hand_fed_rolling_panda_eats_without_sitting() {
        // Standing, dry and able to act: `tryToSit` seats it.
        assert_eq!(hand_feed_sit(false, false, true), HandFeedSit::Sit);
        // Rolling or already eating (`can_perform_action`
        // false): vanilla's `tryToSit` fails, but the branch
        // still starts the meal and takes the bamboo — neither
        // a pass nor a sit. The shim's water-only `try_to_sit`
        // seated such a panda mid-roll before this gate.
        assert_eq!(
            hand_feed_sit(false, false, false),
            HandFeedSit::EatStanding
        );
        // Sitting or in water passes unconsumed, action or not.
        assert_eq!(hand_feed_sit(true, false, true), HandFeedSit::Pass);
        assert_eq!(hand_feed_sit(true, false, false), HandFeedSit::Pass);
        assert_eq!(hand_feed_sit(false, true, true), HandFeedSit::Pass);
        assert_eq!(hand_feed_sit(false, true, false), HandFeedSit::Pass);
    }

    #[test]
    fn eating_finishes_only_past_80_on_the_roll_and_clears_past_100() {
        use std::cell::Cell;
        // `handleEating`: no finish at or below 80, nor without the
        // 1-in-20 roll, however long the meal has run.
        assert_eq!(eat_finish(80, true, || true), None);
        assert_eq!(eat_finish(200, false, || true), None);
        // 81..=100: the meal ends but the held stack stays.
        assert_eq!(eat_finish(81, true, || true), Some(false));
        assert_eq!(eat_finish(100, true, || true), Some(false));
        // Past 100 ground food clears (and the panda gets up);
        // anything else ends silently, still held.
        assert_eq!(eat_finish(101, true, || true), Some(true));
        assert_eq!(eat_finish(101, true, || false), Some(false));
        // Regression: the ground-food test used to arrive
        // eagerly, so the held-slot read and tag lookup ran on
        // every successful finish roll — at 81..=100 included,
        // where the answer cannot clear anything. It now runs
        // only past 100 on a successful roll, once.
        let lookups = Cell::new(0);
        let tag = || {
            lookups.set(lookups.get() + 1);
            true
        };
        assert_eq!(eat_finish(80, true, tag), None);
        assert_eq!(eat_finish(200, false, tag), None);
        assert_eq!(eat_finish(81, true, tag), Some(false));
        assert_eq!(eat_finish(100, true, tag), Some(false));
        assert_eq!(lookups.get(), 0, "tag lookup paid where it cannot clear");
        assert_eq!(eat_finish(101, true, tag), Some(true));
        assert_eq!(lookups.get(), 1);
    }

    #[test]
    fn eating_bites_on_the_counter_as_found_not_after_increment() {
        // Horizon checks bite/finish against the counter as found
        // and increments last: a starting meal (1) and the ticks
        // before 5 do not bite, 5/80/100 do, and 81 — the first
        // finish-roll tick — does not bite a tick early.
        assert!(!eat_bite(0));
        assert!(!eat_bite(1));
        assert!(!eat_bite(4));
        assert!(eat_bite(5));
        assert!(eat_bite(80));
        assert!(!eat_bite(81));
        assert!(eat_bite(100));
    }

    #[test]
    fn eating_bite_sound_never_ships_a_corrupt_position_or_draw() {
        // Ordinary bite: audible.
        assert!(eat_sound_audible(false, [1.0, 64.0, -2.0], 0.5, 1.0));
        assert!(eat_sound_audible(false, [0.0; 3], 1.0, 1.2));
        // Silent pandas stay silent, as before.
        assert!(!eat_sound_audible(true, [0.0; 3], 1.0, 1.0));
        // A corrupt seeded position must not reach the wire as a
        // NaN/infinite or `pos * 8`-overflowing PlaySound.
        assert!(!eat_sound_audible(false, [f64::NAN, 0.0, 0.0], 1.0, 1.0));
        assert!(!eat_sound_audible(
            false,
            [0.0, f64::INFINITY, 0.0],
            1.0,
            1.0
        ));
        let past_wire = f64::from(i32::MAX) / 8.0 + 1.0;
        assert!(!eat_sound_audible(false, [0.0, 0.0, past_wire], 1.0, 1.0));
        assert!(eat_sound_audible(
            false,
            [f64::from(i32::MAX) / 8.0, 0.0, 0.0],
            1.0,
            1.0
        ));
        // Nor may a broken random draw ship a non-finite or
        // non-positive volume/pitch.
        assert!(!eat_sound_audible(false, [0.0; 3], f32::NAN, 1.0));
        assert!(!eat_sound_audible(false, [0.0; 3], 0.0, 1.0));
        assert!(!eat_sound_audible(false, [0.0; 3], 1.0, f32::INFINITY));
        assert!(!eat_sound_audible(false, [0.0; 3], 1.0, -0.5));
    }

    #[test]
    fn eating_crumbs_take_horizons_thirty_six_float_draws() {
        // Horizon's `crumbs`: 6 crumbs x (3 velocity + 3 position)
        // floats. The particles are not shown on this level, but
        // the stream after a bite must be Horizon's — the finish
        // roll later in the same tick reads it.
        let mut scattered = LegacyRandom::new(7);
        draw_eating_crumbs(&mut scattered);
        let mut manual = LegacyRandom::new(7);
        for _ in 0..36 {
            manual.next_float();
        }
        assert_eq!(
            scattered.next_int_bound(20),
            manual.next_int_bound(20),
            "the draw after the crumbs is the one Horizon would make"
        );
    }

    #[test]
    fn worried_panda_sits_and_drops_its_meal_only_in_a_thunderstorm() {
        // Thundering on dry land: sit + eat reset, meal or not —
        // `handle_eating` then sees a scared, seated panda with no
        // counter to advance.
        assert_eq!(worried_tick(true, true, false, true), Some((true, true)));
        assert_eq!(worried_tick(true, true, false, false), Some((true, true)));
        // Regression: Horizon's branch is `thundering &&
        // !in_water`, so a worried panda swimming through the
        // storm is never seated or meal-reset by it — a
        // non-eating swimmer is stood back up, a mid-meal one is
        // left alone and keeps eating. Dropping the water guard
        // sat it down in the water and wiped its meal counter.
        assert_eq!(worried_tick(true, true, true, false), Some((false, false)));
        assert_eq!(worried_tick(true, true, true, true), None);
        // Fair weather: stood up unless a meal is already under
        // way, which is left alone.
        assert_eq!(worried_tick(true, false, false, false), Some((false, false)));
        assert_eq!(worried_tick(true, false, false, true), None);
        // Any other gene: `Panda.tick`'s head does not touch it.
        assert_eq!(worried_tick(false, true, false, true), None);
        assert_eq!(worried_tick(false, false, false, false), None);
    }

    #[test]
    fn only_a_bamboo_click_gets_an_on_back_panda_up() {
        // Bamboo on a panda lying on its back: taken by the
        // get-up, nothing consumed.
        assert!(get_up_takes_click(true, true));
        // Any other click on that panda passes to the caller's
        // generic arms (golden dandelion, name tag, empty hand)
        // instead of clearing the on-back flag here.
        assert!(!get_up_takes_click(false, true));
        // A panda not on its back goes on to the feeding branches.
        assert!(!get_up_takes_click(true, false));
        assert!(!get_up_takes_click(false, false));
    }

    #[test]
    fn hand_fed_panda_drops_its_actual_held_stack() {
        use super::ItemStack;
        // A damaged held tool falls damaged, at its stack count:
        // the old id-only rebuild repaired it and could shrink
        // the count to the `held_count` cell.
        let mut sword = ItemStack::new("minecraft:iron_sword", 2);
        sword.damage = 17;
        let dropped = held_drop(Some(&sword), 1, false).expect("held stack drops");
        assert_eq!(&*dropped.item, "minecraft:iron_sword");
        assert_eq!(dropped.count, 2);
        assert_eq!(dropped.damage, 17);
        // The bridge seeds the slot as a single and carries the
        // count in the state cell: that authority still counts.
        let bamboo = ItemStack::new("minecraft:bamboo", 1);
        assert_eq!(
            held_drop(Some(&bamboo), 3, false).map(|s| s.count),
            Some(3)
        );
        // Infinite materials, an empty mouth and an empty/air
        // stack drop nothing (vanilla `instabuild` / `isEmpty`).
        assert!(held_drop(Some(&bamboo), 1, true).is_none());
        assert!(held_drop(None, 1, false).is_none());
        assert!(held_drop(Some(&ItemStack::new("minecraft:bamboo", 0)), 3, false).is_none());
        assert!(held_drop(Some(&ItemStack::new("minecraft:air", 1)), 1, false).is_none());
    }

    #[test]
    fn panda_id_snapshot_is_inline_up_to_sixteen_and_spills_in_order() {
        // Regression: the snapshot collected into a `Vec`, so
        // every tick with at least one panda paid a heap
        // allocation for a list read once and dropped. Up to
        // sixteen pandas now ride inline with no spill `Vec`
        // allocation at all...
        let snapshot = snapshot_panda_ids([7, 9, 11]);
        assert_eq!(snapshot.len, 3);
        assert_eq!(&snapshot.inline[..snapshot.len], &[7, 9, 11]);
        assert!(snapshot.spill.is_empty());
        let snapshot = snapshot_panda_ids(0..16);
        assert_eq!(snapshot.len, 16);
        assert!(snapshot.spill.is_empty(), "sixteen pandas still allocate");
        // ...and past sixteen only the tail spills, with the
        // chained read `tick_pandas` walks answering the ids
        // in list order exactly as the old `Vec` did.
        let snapshot = snapshot_panda_ids(0..20);
        assert_eq!(snapshot.len, 16);
        assert_eq!(snapshot.spill, vec![16, 17, 18, 19]);
        let super::PandaIds {
            inline,
            len,
            spill,
        } = snapshot;
        let walked: Vec<u32> = inline[..len].iter().copied().chain(spill).collect();
        assert_eq!(walked, (0..20).collect::<Vec<_>>());
        // No panda, no snapshot: the empty pass stays empty.
        let snapshot = snapshot_panda_ids([]);
        assert_eq!(snapshot.len, 0);
        assert!(snapshot.spill.is_empty());
    }

    #[test]
    fn snapshot_pass_visits_each_panda_once_across_hook_shifts() {
        // Unshifted, interleaved with other mobs: each panda
        // row in order, hint advancing past it.
        let rows = [10, 20, 30, 40];
        let mut hint = 0;
        assert_eq!(snapshot_mob_index(&rows, &mut hint, 20, |r| *r), Some(1));
        assert_eq!(snapshot_mob_index(&rows, &mut hint, 40, |r| *r), Some(3));
        // A hook removed the row before the next panda, so it
        // shifted into an already-passed index: the wrap finds
        // it instead of skipping its tick.
        let rows = [20, 30];
        assert_eq!(snapshot_mob_index(&rows, &mut hint, 30, |r| *r), Some(1));
        let mut hint = 2;
        assert_eq!(snapshot_mob_index(&[30, 20], &mut hint, 30, |r| *r), Some(0));
        // A hook removed the panda itself: not ticked, no panic
        // past the shrunken list's end.
        let mut hint = 5;
        assert_eq!(snapshot_mob_index(&[20], &mut hint, 30, |r| *r), None);
        // Two rows sharing an id are each visited once, in
        // list order, not the first row twice.
        let rows = [7, 7];
        let mut hint = 0;
        assert_eq!(snapshot_mob_index(&rows, &mut hint, 7, |r| *r), Some(0));
        assert_eq!(snapshot_mob_index(&rows, &mut hint, 7, |r| *r), Some(1));
    }

    #[test]
    fn relocated_index_follows_a_row_across_hooks_or_reports_it_gone() {
        // Nothing shifted: the row is where it was.
        assert_eq!(relocated_index(&[10, 20, 30], 1, 20, |r| *r), Some(1));
        // A hook removed a row before it (the panda, or the
        // ground stack about to be discarded): follow it to
        // its new index instead of writing through the stale
        // one onto whatever shifted in.
        assert_eq!(relocated_index(&[20, 30], 1, 20, |r| *r), Some(0));
        // A hook inserted a row before it: likewise.
        assert_eq!(relocated_index(&[10, 15, 20], 1, 20, |r| *r), Some(2));
        // The hook removed the row itself: gone, never the
        // neighbour that took its index.
        assert_eq!(relocated_index(&[10, 30], 1, 20, |r| *r), None);
        assert_eq!(relocated_index::<u32>(&[], 0, 20, |r| *r), None);
        // A stale index past a shrunken list's end still finds
        // the row at its new last index, never panics.
        assert_eq!(relocated_index(&[10, 20], 5, 20, |r| *r), Some(1));
        // Regression: the fallback was a plain `position` scan
        // from the list's start, so a one-row shift deep in a
        // long mob/dropped list re-read every row before the
        // shifted one, per relocation. The outward search
        // finds a one-row removal/insertion in a few id reads,
        // and a gone row still costs exactly one read per row.
        use std::cell::Cell;
        let rows: Vec<u32> = (0..1000).collect();
        let reads = Cell::new(0);
        let counted = |r: &u32| {
            reads.set(reads.get() + 1);
            *r
        };
        assert_eq!(relocated_index(&rows, 500, 499, counted), Some(499));
        assert_eq!(reads.get(), 2, "one-row removal re-scanned from the start");
        reads.set(0);
        assert_eq!(relocated_index(&rows, 500, 501, counted), Some(501));
        assert_eq!(reads.get(), 3, "one-row insertion re-scanned from the start");
        reads.set(0);
        assert_eq!(relocated_index(&rows, 500, 1000, counted), None);
        assert_eq!(reads.get(), 1000, "gone row read some row twice");
        // The nearest duplicate wins: a same-id row a hook
        // inserted far before `at` must not shadow the row
        // that actually sat there and shifted by one.
        assert_eq!(
            relocated_index(&[20, 10, 15, 20, 30], 2, 20, |r| *r),
            Some(3)
        );
    }

    #[test]
    fn sneeze_jump_respects_power_floor_and_current_velocity() {
        assert_eq!(sneeze_jump_vy(0.0, 0.42), Some(0.42));
        assert_eq!(sneeze_jump_vy(0.5, 0.42), Some(0.5));
        assert_eq!(sneeze_jump_vy(0.0, 1.0e-5), None);
        assert_eq!(sneeze_jump_vy(0.0, 0.0), None);
        // A corrupt jump power or current velocity never jumps:
        // the answer is written into `velocity.y` and synced, so
        // an infinite one would ship as the panda's motion. The
        // old gate let both through (`inf > 1e-5`, `max` keeps
        // the infinite velocity).
        assert_eq!(sneeze_jump_vy(0.0, f64::INFINITY), None);
        assert_eq!(sneeze_jump_vy(0.0, f64::NAN), None);
        assert_eq!(sneeze_jump_vy(f64::INFINITY, 0.42), None);
        // A NaN velocity is overwritten by the sane jump power.
        assert_eq!(sneeze_jump_vy(f64::NAN, 0.42), Some(0.42));
    }

    #[test]
    fn sneeze_jump_syncs_only_when_the_velocity_actually_changes() {
        // Rising slower than the jump power (or falling): the
        // jump raises the velocity, so it is written and synced.
        assert_eq!(sneeze_jump_sync_vy(0.0, 0.42), Some(0.42));
        assert_eq!(sneeze_jump_sync_vy(-0.5, 0.42), Some(0.42));
        // Regression: already rising at or past the jump power,
        // `sneeze_jump_vy` answers the current velocity and the
        // caller still flagged `needs_sync` and rewrote the same
        // value — a velocity sync for a jump that changed
        // nothing. No write, no sync now; the motion is the same.
        assert_eq!(sneeze_jump_vy(0.5, 0.42), Some(0.5));
        assert_eq!(sneeze_jump_sync_vy(0.5, 0.42), None);
        assert_eq!(sneeze_jump_sync_vy(0.42, 0.42), None);
        // The corrupt-velocity repairs still differ from the
        // cell, so they still write and sync the sane power.
        assert_eq!(sneeze_jump_sync_vy(f64::NAN, 0.42), Some(0.42));
        assert_eq!(sneeze_jump_sync_vy(f64::NEG_INFINITY, 0.42), Some(0.42));
        // And the no-jump gates are unchanged.
        assert_eq!(sneeze_jump_sync_vy(0.0, 1.0e-5), None);
        assert_eq!(sneeze_jump_sync_vy(f64::INFINITY, 0.42), None);
        assert_eq!(sneeze_jump_sync_vy(0.0, f64::NAN), None);
    }
}
