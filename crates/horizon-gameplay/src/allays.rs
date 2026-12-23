//! Allays on the server side: spotting and picking up matching drops, and
//! throwing their load to the liked player or note block (`AllayAi`).
//!
//! Bedrock status (candidate, not phone-proven): `tick_allays` /
//! `AllayLevel` run live in every build from
//! `entities::horizon_level::horizon_mob_loot_tick` (first in the
//! loot pass, before fox/dolphin/looting/villager/piglin) over the
//! `BedrockHorizonLevel` bridge: held filter, pocket, pickup
//! cooldown, liked player and liked note block sync in from
//! `Mob.passive.allay`, and pocket/cooldown/stale-note-block plus
//! the walk target (`extra.point` -> brain `wanted_item`, consumed
//! by `mob_ai_inner`) sync back out. The local facade duplicate in
//! `src/mob_passive.rs` (fetch search, liked-player, deliver throw
//! and their helpers) and the pre-phase item assignment arm in
//! `entities` were deleted in the same change, so this module is
//! the single owner of allay fetch/deliver. Harmonization limits:
//! the far-item sensor's line-of-sight is the `MobWorld` shim
//! (distance only, no block occlusion); the note-block check goes
//! through the required [`AllayLevel::allay_is_note_block`]
//! override (no default: a forgotten override must not read as
//! "not a note block" and clear the liked block), which the
//! bridge answers from its live block facts/world; liked-player deposit
//! excludes creative
//! as the deleted facade did (survival/adventure only, via the
//! bridge `player_by_uuid`); `extra.point` also carries the
//! deposit/stay-close walk target (liked note block preferred,
//! else liked player) so the Bedrock movement consumer
//! needs no second deposit computation. The bridge never
//! seeds the shadow's `no_ai` (the facade exempted allays
//! from it, so `tick_allays` runs whole), so this module's
//! gates on `no_ai` (take/seek/deliver/stay) are inert in
//! production until the bridge seeds it — whether a Bedrock
//! NoAI allay should stop fetching/delivering is owed the
//! same phone/vanilla check. Regen, duplication,
//! note-block hearing and interact stay Bedrock cores in
//! `mob_passive`/`entities` (not this module's logic). EXBY's
//! phone test is owed before this counts as completely fully live.
//!
//! Public surface (grep of `src/` + `crates/`, this file
//! excluded): only [`AllayLevel`] and [`tick_allays`], both
//! with production callers in `src/entities.rs` (the bridge
//! `impl AllayLevel`, overriding `allay_is_note_block`, and
//! the loot-pass `tick_allays` call) — so neither is
//! vendored-only and neither can be demoted without breaking
//! that cross-crate caller. The trait exposes only that one
//! override point: its former default-method wrappers
//! (`allay_deliver` / `allay_liked_player` /
//! `allay_liked_uuid`) had no caller or override outside
//! this file, so they were removed and the private bodies
//! (`deliver`, `liked_player`, `liked_uuid`, `stay_point`,
//! and the small predicates) are called directly —
//! compile-enforced private, not vendored-only `pub`.
use crate::mob_level::MobLevel;
use horizon_client::{
    entities::ItemEntity,
    items::ItemStack,
    mobs::{Mob, Species, allay},
};
use horizon_core::{geometry::Vec3, random::RandomSource};

/// What allay code calls on its level beyond [`MobLevel`]: the
/// one block fact `deliver` cannot decide from mob state alone.
pub trait AllayLevel: MobLevel {
    /// Whether the block at `pos` is still a note block. The
    /// Bedrock bridge answers from its live block facts/world.
    /// Required, with no default: `deliver` clears the liked
    /// note block on a `false` answer, so a level that cannot
    /// answer must say so explicitly instead of silently
    /// unliking every note block.
    fn allay_is_note_block(&self, pos: [i32; 3]) -> bool;
}

/// Stay-close walk target: the deposit while the allay is more
/// than 2 blocks away (the deleted facade's `stay_close` gate),
/// else no target. The deposit is the liked note block first —
/// the same preference `deliver` throws to — else the liked
/// player's eyes; a note-block allay with an empty pocket
/// otherwise got no stay target at all and wandered away from
/// the block it delivers to. `publish_stay_point`
/// re-validates (and clears a stale) liked note block
/// before every `stay_point` call, so a note block still
/// present here is a live deposit. Brain behaviour, so a
/// `no_ai` allay gets no walk target (the movement consumer
/// does not re-check `no_ai`).
fn stay_point<L: AllayLevel + ?Sized>(l: &L, i: usize, pos: Vec3) -> Option<[f64; 3]> {
    if l.mobs()[i].no_ai {
        return None;
    }
    let noteblock = l.mobs()[i]
        .extra
        .allay
        .as_ref()
        .and_then(|st| st.noteblock)
        .map(|g| {
            Vec3::new(
                f64::from(g.pos[0]) + 0.5,
                f64::from(g.pos[1]) + 1.5,
                f64::from(g.pos[2]) + 0.5,
            )
        });
    noteblock
        .or_else(|| liked_player(l, i))
        .filter(|p| finite_deposit(*p) && p.distance_squared(pos) > 4.0)
        .map(|p| [p.x, p.y, p.z])
}

/// Whether a filterless allay still delivers its pocket: a
/// liked player OR a liked note block is a deposit (the held
/// branch calls `deliver` ungated on `tame`, and `deliver`
/// itself validates/clears a stale note block), gated only
/// on brain behaviour running at all.
fn deliver_without_filter(tame: bool, no_ai: bool, has_liked_noteblock: bool) -> bool {
    !no_ai && (tame || has_liked_noteblock)
}

/// A deposit is only a walk/throw target when every coordinate
/// is finite; a corrupt NaN/infinite liked-player eye is no
/// deposit at all.
fn finite_deposit(target: Vec3) -> bool {
    target.x.is_finite() && target.y.is_finite() && target.z.is_finite()
}

/// `ItemStack.isEmpty` for the pocket: absent, count-zero and
/// air/invalid-id stacks are all empty. Judging only the count
/// let an air pocket block fetching (the room check saw a
/// different item) and then be thrown as a real stack.
fn pocket_empty(stack: Option<&ItemStack>) -> bool {
    stack.is_none_or(|s| !horizon_items::equipment::is_present(s))
}

/// Whether no drop equal to the held filter can fit the
/// pocket, decided without scanning the dropped list: every
/// candidate the scan accepts carries the held item
/// (`considers_item_equal` is item identity plus potion), so
/// a pocket holding a different item has room zero for all
/// of them (`room` merges only same item, same components),
/// and a pocket at 99 has room zero for any stack (`room`
/// caps the limit at 99). A pocket full at a limit below 99
/// (64, or 1 for an unstackable) is the same: a candidate
/// that could merge carries the pocket's item and
/// components, which here are the held filter's, so its
/// stack limit — decided by item and components — is the
/// held limit, while a candidate with different components
/// has room zero by mismatch. A pocket with the held item
/// but different components is NOT blocked: a candidate
/// matching the pocket's components can still fit, at a
/// limit of its own. `held_limit` is asked lazily, only for
/// that same-item, same-components pocket below 99; every
/// other spelling decides without the limit lookup. The
/// caller has already cleared an EMPTY pocket spelling to
/// `None`, so a pocket present here is a real stack.
/// Skipping the scan then is the same outcome the scan
/// reached — no take, no seek, straight to deliver/stay —
/// without walking every dropped item in the level per
/// allay per tick while it carries a full load, or one the
/// player has since swapped the filter away from.
fn fetch_blocked_by_pocket(
    pocket: Option<&ItemStack>,
    held: &ItemStack,
    held_limit: impl FnOnce() -> u64,
) -> bool {
    pocket.is_some_and(|p| {
        p.item != held.item
            || p.count >= 99
            || (p.same_item_same_components(held)
                && u64::from(p.count) >= held_limit().min(99))
    })
}

/// Validate the liked note block at index `i`, clearing it
/// when stale (wrong dimension, ttl expired, block gone, or
/// beyond the 1024-block closeness bound), and return its
/// deposit point when live. The closeness bound is decided
/// in `i64` first: `noteblock_deposit`'s own check subtracts
/// in `i32`, so a corrupt liked position at `i32::MAX` with
/// the allay one block the other side overflowed that
/// subtraction (debug panic; release wrap read as close).
/// A far block is cleared here without reaching that check.
fn validate_liked_noteblock<L: AllayLevel + ?Sized>(l: &mut L, i: usize) -> Option<[f64; 3]> {
    let (liked, pos) = {
        let m = &l.mobs()[i];
        (
            m.extra.allay.as_ref().and_then(|st| st.noteblock)?.pos,
            m.position,
        )
    };
    // A non-finite allay position is no evidence the liked
    // block is stale: `NaN as i64` is 0 and infinity
    // saturates, so the closeness check below read a corrupt
    // position as "far from the block" and cleared a live
    // like (and `noteblock_deposit`'s own `as i32` cast
    // would do the same). No deposit this tick, like kept
    // for when the position is sane again.
    if !(pos.x.is_finite() && pos.y.is_finite() && pos.z.is_finite()) {
        return None;
    }
    let at = [
        pos.x.floor() as i64,
        pos.y.floor() as i64,
        pos.z.floor() as i64,
    ];
    // Saturating, with `unsigned_abs`: a finite but huge
    // corrupt position (e.g. `1e30`) saturates the `as i64`
    // cast to `i64::MAX`/`MIN`, so the plain subtraction
    // overflowed (debug panic; release wrap) and `.abs()`
    // of `i64::MIN` would panic even where it did not.
    // Such a position is simply far from the liked block.
    if (0..3).any(|axis| {
        i64::from(liked[axis])
            .saturating_sub(at[axis])
            .unsigned_abs()
            > 1024
    }) {
        if let Some(st) = l.parts().mobs[i].extra.allay.as_deref_mut() {
            st.noteblock = None;
        }
        return None;
    }
    let dimension = l.dimension();
    let is_note_block = l.allay_is_note_block(liked);
    let p = l.parts();
    allay::noteblock_deposit(&mut p.mobs[i], dimension, |_| is_note_block)
}

/// Publish the stay-close target for the allay `allay_id`
/// when its pocket is empty. Relocated by id: a `deliver`
/// spawn/trigger callback may have removed or shifted mobs,
/// so the index `deliver` was entered with can point at a
/// different mob (or past the end) by the time it returns.
/// The distance is measured from the allay's current
/// position, read after that relocation: a callback that
/// moved (teleported/knocked) the allay left the pre-deliver
/// position deciding the 2-block stay gate, so an allay now
/// far from its deposit got no stay target (or one it no
/// longer needs). `hint` is that entry index: relocation
/// trusts it only while it still holds `allay_id`
/// ([`relocate_mob`]), so the common unshifted tick pays
/// O(1) here instead of a from-the-start scan per allay —
/// with several allays late in a large mob list that scan
/// made this publish O(allays × mobs) every tick — while a
/// shifted list still falls back to the full scan.
fn publish_stay_point<L: AllayLevel + ?Sized>(
    l: &mut L,
    hint: usize,
    allay_id: u32,
    noteblock_validated: bool,
) {
    let Some(i) = relocate_mob(l.mobs(), hint, allay_id) else {
        return;
    };
    // The entry gates are re-decided here too: a `deliver`
    // spawn/trigger callback that killed, discarded,
    // replaced or brain-suppressed (`no_ai`) this allay
    // left the stay target published on a mob
    // `tick_allays` would never have entered for, and the
    // deposit point `deliver` published before the
    // callback stayed as its walk target — with a pocket
    // still non-empty the stay branch below would not
    // overwrite it, and the movement consumer does not
    // re-check `no_ai`. Clear that point instead of
    // publishing a new one.
    let m = &l.mobs()[i];
    if m.species() != Species::Allay || !m.alive() || m.removed || m.no_ai {
        // No callback ran since the relocation above, so
        // index `i` is still this mob; no second scan.
        l.parts().mobs[i].extra.point = None;
        return;
    }
    if pocket_empty(allay::inventory(&l.mobs()[i])) {
        // The liked note block is re-validated here too, for
        // the same reason: a spawn/trigger callback that
        // liked a stale block (wrong dimension, ttl already
        // expired, or no longer a note block) after
        // `deliver` validated the old one left `stay_point`
        // preferring that phantom deposit over the liked
        // player. Clearing it here makes the stay target
        // fall back to the player this tick. That re-check
        // is owed only when a callback could have run since
        // the validation, though: `deliver` reports
        // (`noteblock_validated`) when it validated the
        // block this tick and no spawn/trigger/sound
        // callback ran after it — the empty-pocket stay
        // tick, where nothing is thrown — and re-asking
        // the level then was a second bridge block-fact
        // lookup (`world.block` + facts table) every tick
        // for the answer `deliver` had just decided, with
        // no code between the two asks that could like a
        // different block. Only an empty
        // pocket needs that answer, though: with a load
        // still aboard no stay target is published, the
        // walk target is the deposit `deliver` already
        // validated this tick, and a stale block a callback
        // liked cannot become a target before the next
        // `deliver` validates it — so re-asking the level
        // whether the block is still a note block on every
        // carrying tick (the whole walk to the deposit)
        // was a second bridge block-fact lookup for an
        // answer nothing read.
        if !noteblock_validated {
            let _ = validate_liked_noteblock(l, i);
        }
        let point = stay_point(l, i, l.mobs()[i].position);
        // Re-located by id as before (validation asked the
        // level about the block), but hint-first: `i` still
        // holding the allay is the O(1) common case.
        if let Some(at) = relocate_mob(l.mobs(), i, allay_id) {
            l.parts().mobs[at].extra.point = point;
        }
    }
}

/// Relocate mob `id`, trusting `hint` (its index when the
/// id snapshot was taken) only when that slot still holds
/// it, and falling back to the full scan otherwise: a
/// pickup/deliver callback that removed or inserted mobs
/// shifts later indices, so the hint alone would tick the
/// wrong mob, while scanning from the start for every id
/// made the whole pass O(mobs²) a tick — paid over every
/// mob in the level, allay or not, even on ticks where
/// nothing moved.
fn relocate_mob(mobs: &[Mob], hint: usize, id: u32) -> Option<usize> {
    relocate_by_id(mobs, hint, id, |m| m.id)
}

/// [`relocate_mob`] for the dropped-item list, whose entries
/// shift the same way when a taken drop is discarded or a
/// pickup callback removes another: the pickup loop
/// relocates every drop (and re-relocates it after the
/// callbacks to charge it), so scanning from the start each
/// time made a many-drop tick O(drops²) even when nothing
/// had moved since the scan that found the drop.
fn relocate_by_id<T>(items: &[T], hint: usize, id: u32, id_of: impl Fn(&T) -> u32) -> Option<usize> {
    if items.get(hint).is_some_and(|item| id_of(item) == id) {
        return Some(hint);
    }
    items.iter().position(|item| id_of(item) == id)
}

/// Index of the nearest visible sensor candidate, in entity
/// order. `visible` (the line-of-sight check) runs only for a
/// candidate that could still win: once a visible candidate
/// is in hand, a later candidate no nearer than it — farther,
/// equidistant (the first minimum wins, as in the Java
/// stream `min`), or NaN-distanced (`total_cmp` orders NaN
/// last) — cannot become the pick whether it is visible or
/// not, so checking it was pure waste on every tick with
/// several wanted drops in the sensor box. A nearer
/// candidate is always checked, so an invisible nearest
/// still yields to the nearest visible one behind it.
fn nearest_visible(
    candidates: impl IntoIterator<Item = (usize, f64)>,
    mut visible: impl FnMut(usize) -> bool,
) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (j, dist) in candidates {
        if best.is_some_and(|(_, best_dist)| {
            dist.total_cmp(&best_dist) != std::cmp::Ordering::Less
        }) {
            continue;
        }
        if visible(j) {
            best = Some((j, dist));
        }
    }
    best.map(|(j, _)| j)
}

/// `Allay.aiStep`'s looting and the brain's item behaviours, once a tick.
pub fn tick_allays<L: AllayLevel + ?Sized>(l: &mut L) {
    // Iterate a snapshot of the allays present at entry,
    // relocating each by id: pickup/deliver callbacks may
    // remove or insert mobs, so a raw index range would
    // panic past a shrunken list, skip a shifted allay, or
    // tick one twice. Only allays are snapshotted (as in
    // the fox/dolphin/panda passes): snapshotting every mob
    // allocated an id per mob in the level and borrowed
    // `parts` for each non-allay on every tick, even with
    // no allay present, and a mob a callback turned into
    // an allay mid-pass ticked in the same pass instead of
    // the next. The entry index rides along as the
    // relocation hint, so filtering costs no rescan.
    let ids: Vec<(usize, u32)> = l
        .mobs()
        .iter()
        .enumerate()
        .filter(|(_, m)| m.species() == Species::Allay)
        .map(|(hint, m)| (hint, m.id))
        .collect();
    for (hint, allay_id) in ids {
        let Some(i) = relocate_mob(l.mobs(), hint, allay_id) else {
            continue;
        };
        let p = l.parts();
        // `Mob.aiStep`/brain never run for a removed entity
        // (the fox/dolphin/panda loops guard the same way);
        // `alive()` is health alone, so without `removed` a
        // discarded allay still fetched, delivered and
        // published a walk target.
        if p.mobs[i].species() != Species::Allay
            || !p.mobs[i].alive()
            || p.mobs[i].removed
            || !p.ticked.contains(&p.mobs[i].id)
        {
            // A dead/discarded allay publishes no walk
            // target: clear a point an earlier tick left
            // instead of letting it sync out as a stale
            // `wanted_item`. A merely unticked allay keeps
            // its target (brain memory outlives a tick),
            // and a non-allay's point is its own module's.
            if p.mobs[i].species() == Species::Allay
                && (!p.mobs[i].alive() || p.mobs[i].removed)
            {
                p.mobs[i].extra.point = None;
            }
            continue;
        }
        // A missing allay state is healed, not honoured:
        // `Mob::new` creates it only for the species at
        // construction, so a callback that cleared it (on a
        // successful spawn, say) or replaced this mob with
        // an allay left `room` reading 0 forever and the
        // allay never fetched again. Recreating the empty
        // state here — the same heal `deliver`'s
        // spawn-failure restore does — is exactly a fresh
        // allay: empty pocket, no pickup pause, no liked
        // note block.
        let st = p.mobs[i].extra.allay.get_or_insert_with(Default::default);
        // The post-delivery pickup pause (`deliver` restarts it at
        // 60) counts down once a tick; nothing else in the crates
        // decremented it, so after the first delivery
        // `can_pick_up_loot` stayed false and the allay never
        // picked up again. Runs even with no held filter, as in
        // the local Bedrock body (`src/mob_passive.rs`).
        if let Some(t) = st.pickup_cooldown.as_mut() {
            if *t > 0 {
                *t -= 1;
            }
        }
        // An EMPTY pocket stack (zero-count or air) is no
        // pocket at all: left in place it made `room`
        // refuse every other item, and `add` merging into
        // it would have kept the empty stack's item name.
        // Clearing it here syncs back out as an empty
        // pocket through the bridge.
        if pocket_empty(st.inventory.as_ref()) {
            st.inventory = None;
        }
        let pos = p.mobs[i].position;
        // The dance follows the jukebox events the allay hears
        // (`mob_listen`), `Allay.tick` and `aiStep`.
        // An EMPTY main-hand stack (zero-count or air) is no
        // filter at all. Only its presence is decided under
        // `parts`: the filter itself is borrowed from `mobs`
        // below, not cloned — it is only read for equality
        // in the scans, so cloning the stack (id string and
        // components) once per allay per tick was pure waste.
        let has_held = p.mobs[i]
            .extra
            .main_hand_stack()
            .is_some_and(|s| horizon_items::equipment::is_present(s));
        if !has_held {
            // No filter stops fetching, not delivering: a pocket
            // gathered before the player took the held item back
            // was stranded forever, since this branch continued
            // before the only `deliver` call below. The
            // local Bedrock body delivers regardless of the held
            // filter, gated on a deposit existing (its deposit
            // gate is held-or-liked); `tame` is the liked-player
            // fact here, but a liked note block alone is also a
            // deposit — gating on `tame` only stranded the
            // pocket of a note-block allay whose filter was
            // taken back. Delivery is brain behaviour, so
            // `no_ai` still suppresses it.
            let should_deliver = deliver_without_filter(
                p.mobs[i].extra.tame,
                p.mobs[i].no_ai,
                p.mobs[i]
                    .extra
                    .allay
                    .as_ref()
                    .is_some_and(|st| st.noteblock.is_some()),
            );
            p.mobs[i].extra.point = None;
            // `deliver` leaves the deposit as the walk
            // target in `extra.point`, and reports whether
            // its note-block validation still stands (no
            // callback since), so the stay publish does not
            // re-ask the level for the same block.
            let noteblock_validated = should_deliver && deliver(l, i);
            publish_stay_point(l, i, allay_id, noteblock_validated);
            continue;
        }
        let (mobs, dropped) = (l.mobs(), l.dropped());
        // No callback ran since `has_held` decided presence
        // on this same stack, and `is_present` reads only
        // count and item id, so re-parsing that identifier
        // here decided nothing new once per allay per tick.
        // The `None` arm is unreachable; it keeps this
        // borrow honest instead of unwrapping.
        let Some(held) = mobs[i].extra.main_hand_stack() else {
            continue;
        };
        // The held filter chooses item types; the pocket independently
        // decides whether the candidate's full components can fit.
        // `Mob.aiStep`'s looting loop gates on `canPickUpLoot`,
        // mob_griefing (through `entity_grief`) and `no_ai` — the
        // shared `pickup_allowed` / `ai_step_loots` gate the
        // fox/panda/mob-looting passes already honour (theirs
        // folded into `can_pick_up_loot` by the bridge, the
        // allay branch of which reads held + cooldown only, so
        // the `no_ai` term must be stated here or a `no_ai`
        // allay still pocketed every equal drop at its feet
        // while seek/deliver/stay were suppressed).
        // Those grief/delay gates stop the actual take only:
        // `NearestItemSensor`/`GoToWantedItem` read
        // `Allay.wantsToPickUp` (held filter + pickup cooldown +
        // equal + room), so a freshly dropped stack is still
        // sought during its pickup delay, and with mob_griefing
        // off the allay still flies to the wanted item even
        // though `aiStep` will not let it pick the stack up.
        let can_pick = mobs[i].can_pick_up_loot();
        // `mob_griefing` is read fresh per allay, not
        // snapshotted once for the whole pass: an earlier
        // allay's pickup/deliver callback that turned it off
        // left the next allay scanning in-reach drops under
        // the stale `true`, and although the per-drop
        // recheck below then refused every take, the
        // non-empty scan still cleared its walk target and
        // skipped seek/deliver for that tick instead of
        // seeking the wanted item as griefing-off allows.
        let wants =
            can_pick && !mobs[i].no_ai && l.entity_grief(mobs[i].id, l.mob_griefing());
        let room = |stack: &ItemStack| {
            mobs[i].extra.allay.as_ref().map_or(0, |st| {
                st.room(stack, mobs[i].kind.inventory_stack_limit(stack))
            })
        };
        let reach = allay::pickup_reach(mobs[i].bounds());
        // The sensor looks in the allay's box grown by
        // (32, 16, 32) (`NearestItemSensor`'s
        // `getBoundingBox().inflate(32, 16, 32)`): a box,
        // not a 32-block sphere, so a matching drop at
        // (25, 0, 25) is sensed and fetched instead of
        // the allay giving up and delivering/staying.
        // Nearest by distance among the box's contents.
        let sensor = mobs[i].bounds().inflate(Vec3::new(32.0, 16.0, 32.0));
        // One scan of the dropped list classifies both
        // questions: the reach box lies inside the sensor
        // box, so a drop meeting neither is out, and a
        // wanted drop in the sensor box is either taken
        // now (in reach, delay out, grief gate open) or a
        // seek candidate. Scanning separately for reach
        // and then, when nothing was in reach — the common
        // seeking/delivering tick — again for the sensor
        // walked the whole list twice per allay per tick,
        // recomputing every drop's bounds, presence and
        // equality/room tests the first scan had just
        // decided. Seeking is gated on `canPickUpLoot`
        // (held + cooldown) and `no_ai`, not on the
        // `aiStep` take gates, so the scan runs exactly
        // when either question can be asked (`wants`
        // already implies both seek gates).
        // `Mob.aiStep`: takes every equal drop in reach without a
        // line-of-sight check (#20557) — its looting loop runs over
        // all item entities in the inflated box in one tick, so two
        // half stacks at the allay's feet both land in the pocket
        // that tick, not one a tick. Nearest first, so a pocket
        // that fills mid-loop keeps the closest drops.
        // Each drop's scanned index rides along as its
        // relocation hint (validated by id before use, as
        // with the allays above): discarding it here made
        // the take loop re-scan the whole dropped list from
        // the start for every drop it had just found. The
        // distance stays in the tuple through the take loop
        // instead of being stripped by a second `collect`:
        // that rebuilt the whole list into a fresh allocation
        // per allay per tick with drops in reach, only to
        // throw the distances away. Seek candidates are
        // only collected while nothing pickable is in
        // reach yet: once a take is queued the seek result
        // is unused this tick, so collecting the rest
        // would only grow a list to discard.
        let mut in_reach: Vec<(u32, f64, usize)> = Vec::new();
        let mut seek_candidates: Vec<(usize, f64)> = Vec::new();
        if can_pick
            && !mobs[i].no_ai
            && !fetch_blocked_by_pocket(allay::inventory(&mobs[i]), held, || {
                mobs[i].kind.inventory_stack_limit(held) as u64
            })
        {
            for (hint, e) in dropped.iter().enumerate() {
                // An EMPTY stack (zero-count or air) must not
                // trigger take/sound/discard below, nor be
                // sought. No pickup-delay filter on seeking:
                // the sensor wants the stack while it is
                // still unpickable; only the in-reach take
                // waits the delay out. Cheap rejects first,
                // and no `is_present` term at all: it reads
                // only count and item id, the count is
                // refused up front when zero, and a drop
                // equal to the held filter carries that
                // filter's item id — already judged present
                // by `has_held` — so an air/invalid stack is
                // refused by the equality itself and parsing
                // the candidate's identifier again per equal
                // drop in the sensor box, per allay, per
                // tick, could only repeat that verdict.
                if e.health <= 0 || e.stack.count == 0 {
                    continue;
                }
                let bounds = e.bounds();
                if !sensor.intersects(bounds)
                    || !allay::considers_item_equal(held, &e.stack)
                    || room(&e.stack) == 0
                {
                    continue;
                }
                if wants && e.pickup_delay <= 0 && reach.intersects(bounds) {
                    in_reach.push((e.id, e.position.distance_squared(pos), hint));
                } else if in_reach.is_empty() {
                    seek_candidates.push((hint, e.position.distance_squared(pos)));
                }
            }
            // Unstable sort (no scratch allocation), with the
            // scanned index as the tiebreak: equidistant drops
            // keep entity order — the guarantee the stable
            // sort gave implicitly — now stated in the key, so
            // a pocket with room for one of two equidistant
            // stacks still keeps the first in the list.
            in_reach
                .sort_unstable_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.2.cmp(&b.2)));
        }
        if !in_reach.is_empty() {
            // Drops are relocated by entity id, trusting the
            // index they had when scanned only while it still
            // holds that id ([`relocate_by_id`]): discarding a
            // fully taken drop shifts the rest, and a pickup
            // callback (`on_item_pickup`/`take`) that removes
            // another drop would otherwise leave a stale index
            // pointing at the wrong stack
            // (decremented/discarded in the taken drop's place)
            // or past the end of the list.
            // Room is re-decided per drop by `add` against the
            // pocket as it fills: a drop the pocket no longer
            // fits takes zero and is left untouched (no
            // animation/sound). `take` itself is the pickup
            // sound (`random.pop` in the bridge, as
            // fox/panda/looting rely on); an extra
            // `entity.item.pickup` doubled it under a name
            // Bedrock does not have.
            // The allay's last known index, refreshed per
            // drop: hint-first relocation (see above)
            // instead of a from-the-start mob scan per drop.
            let mut allay_hint = i;
            for (drop_id, _dist, drop_hint) in in_reach.drain(..) {
                // The grief gate is part of that same pickup
                // gate, so it is re-decided per drop as well:
                // a pickup callback that turned mob_griefing
                // off (or an `entity_grief` hook now refusing
                // this allay) left the loop pocketing the
                // remaining drops under the stale `wants`
                // decided before the first take. Read fresh
                // here, before borrowing `parts`.
                if !l.entity_grief(allay_id, l.mob_griefing()) {
                    break;
                }
                let p = l.parts();
                // Relocate the allay by id per drop, as the
                // drops are: a pickup callback may have
                // removed/shifted mobs, and index `i` would
                // then pocket into the wrong mob or panic.
                // A gone/dead/removed/`no_ai` allay takes no
                // further drops this tick. The entry gates are
                // re-decided whole: a pickup callback that
                // replaced this id with a non-allay (or unticked
                // it) left the loop pocketing the remaining
                // drops into a mob `tick_allays` would never
                // have entered for.
                let Some(ai) = relocate_mob(&p.mobs, allay_hint, allay_id) else {
                    break;
                };
                allay_hint = ai;
                if p.mobs[ai].species() != Species::Allay
                    || !p.mobs[ai].alive()
                    || p.mobs[ai].removed
                    || p.mobs[ai].no_ai
                    || !p.ticked.contains(&allay_id)
                {
                    break;
                }
                // The pickup gate is re-decided per drop too,
                // like `no_ai` above: a pickup callback that
                // took the held filter back (or restarted the
                // pickup cooldown) left the loop pocketing the
                // remaining drops against the stale `held`
                // filter even though `canPickUpLoot` no longer
                // holds. The current filter, not the scanned
                // one, decides equality, and the reach is the
                // allay's current box, not where it stood when
                // the drops were scanned. The current filter
                // is borrowed, not cloned per drop: it is
                // only read for that equality check, and the
                // borrow ends before the pocket is mutated
                // below (`mobs`/`dropped` are disjoint parts).
                if !p.mobs[ai].can_pick_up_loot() {
                    break;
                }
                // Presence is parsed once, on the borrowed
                // filter itself: deciding it in a guard and
                // again in a filter on this same stack, with
                // no callback between, paid the identifier
                // parse twice per drop taken. The borrow
                // ends at the equality check below, before
                // the pocket is mutated.
                let Some(current_held) = p.mobs[ai]
                    .extra
                    .main_hand_stack()
                    .filter(|s| horizon_items::equipment::is_present(s))
                else {
                    break;
                };
                let reach_now = allay::pickup_reach(p.mobs[ai].bounds());
                let Some(j) = relocate_by_id(&p.dropped, drop_hint, drop_id, |e| e.id) else {
                    continue;
                };
                let e = &p.dropped[j];
                // No candidate `is_present` term, as in the
                // scan: nonzero count plus equality with
                // the present current filter already decide
                // it, since presence reads only count and
                // the item id equality just matched.
                if e.health <= 0
                    || e.stack.count == 0
                    || e.pickup_delay > 0
                    || !reach_now.intersects(e.bounds())
                    || !allay::considers_item_equal(current_held, &e.stack)
                {
                    continue;
                }
                let max = p.mobs[ai].kind.inventory_stack_limit(&e.stack);
                let Some(st) = p.mobs[ai].extra.allay.as_mut() else {
                    continue;
                };
                // Room is decided before any clone: once the
                // pocket filled mid-loop (or a callback swapped
                // in a different stack), every remaining drop
                // was still cloned whole — entity and stack —
                // only for `add` to take zero and discard both.
                // `add` takes `min(count, room)`, so room zero
                // here is exactly its zero-take outcome: no
                // animation, no sound, drop untouched.
                if st.room(&e.stack, max) == 0 {
                    continue;
                }
                // The collector id is `allay_id` itself (the
                // relocation above matched on it), so it needs
                // no read back through the pocket's borrow.
                let item = e.clone();
                let take = st.add(e.stack.clone(), max);
                if take > 0 {
                    // `Mob.pickUpItem` order, as in
                    // `mob_looting`: `onItemPickup` sees the
                    // whole ground stack, but the `take`
                    // pickup animation carries only what the
                    // pocket actually took — a partial take
                    // that leaves a remainder on the ground
                    // must not animate the full stack flying
                    // to the allay.
                    l.on_item_pickup(ai, &item);
                    let mut taken_item = item;
                    taken_item.stack.count = take;
                    let taken_stack = taken_item.stack.clone();
                    l.take(allay_id, taken_item);
                    // Relocate by id after the callbacks: the
                    // drop may have shifted, or a callback may
                    // already have removed it (the pocket keeps
                    // what it took; no other stack is charged).
                    // Id alone is not identity, though: a
                    // callback that swapped this drop's stack
                    // for a different one left the charge below
                    // decrementing (or discarding) that other
                    // stack in the taken stack's place, so only
                    // the same item with the same components is
                    // charged, as in `deliver`'s spawn-failure
                    // restore.
                    let p = l.parts();
                    if let Some(j) = relocate_by_id(&p.dropped, j, drop_id, |e| e.id) {
                        let e = &mut p.dropped[j];
                        if e.stack.same_item_same_components(&taken_stack) {
                            e.stack.count = e.stack.count.saturating_sub(take);
                            if e.stack.count == 0 {
                                l.discard_item(j);
                            }
                        }
                    }
                }
            }
            // Only this allay's walk target is cleared,
            // relocated by id after the pickup callbacks
            // (a shifted allay kept its stale target when
            // the clear was gated on still sitting at `i`),
            // hint-first from its last known index.
            if let Some(at) = relocate_mob(l.mobs(), allay_hint, allay_id) {
                l.parts().mobs[at].extra.point = None;
            }
            continue;
        }
        // GoToWantedItem: a stack it considers equal within 32 that the
        // allay sees (NearestItemSensor's hasLineOfSight, eye to eye).
        // The candidates are the seek half of the single scan
        // above (empty when seeking was gated off, so no
        // second gate is decided here); no callback ran
        // since that scan — the take loop above is the only
        // callback path, and it continues — so their indices
        // still name the same drops.
        let target = if seek_candidates.is_empty() {
            None
        } else {
            let w = l.mob_world();
            let eye = Vec3::new(pos.x, mobs[i].eye_y(), pos.z);
            nearest_visible(seek_candidates, |j| {
                // ItemEntity's eye height is 0.2125.
                let e = &dropped[j];
                let at = Vec3::new(
                    e.position.x,
                    e.position.y + ItemEntity::EYE_HEIGHT,
                    e.position.z,
                );
                w.line_of_sight(eye, at)
            })
        };
        let Some(j) = target else {
            let p = l.parts();
            p.mobs[i].extra.point = None;
            // `GiveInventoryToLookTargetPlayer` is the brain's too.
            let no_ai = p.mobs[i].no_ai;
            let noteblock_validated = !no_ai && deliver(l, i);
            publish_stay_point(l, i, allay_id, noteblock_validated);
            continue;
        };
        // Publish the wanted item as the walk target for the
        // movement consumer (`wanted_item`): normally out of
        // reach (pickable in-reach drops were taken above),
        // but an in-reach stack still under its pickup delay
        // or with mob_griefing off is sought the same way.
        let p = l.parts();
        let e = &p.dropped[j];
        p.mobs[i].extra.point = Some([e.position.x, e.position.y, e.position.z]);
    }
}

/// The UUID of the player an allay likes (`LIKED_PLAYER`).
fn liked_uuid<L: MobLevel + ?Sized>(l: &L, i: usize) -> [i32; 4] {
    // An allay saved before its player was kept belongs to the host.
    l.mobs()[i]
        .extra
        .owner
        .filter(|u| *u != [0, 0, 0, 1])
        .or(l.host_uuid())
        .unwrap_or([0, 0, 0, 1])
}

/// `AllayAi.getLikedPlayer`: the player the allay was given an item by,
/// found by UUID among the players of the level, in survival or
/// adventure (the Bedrock bridge excludes creative/spectator, as the
/// deleted facade deposit gate did) and within 64 blocks.
fn liked_player<L: AllayLevel + ?Sized>(l: &L, i: usize) -> Option<Vec3> {
    let m = &l.mobs()[i];
    if !m.extra.tame {
        return None;
    }
    let uuid = liked_uuid(l, i);
    let found = l.player_by_uuid(uuid);
    // The 64-block search uses the feet; the deposit point is the eyes
    // (`new EntityTracker(player, true)`). The eye is held to
    // the same 1024-block closeness bound as the liked note
    // block (`validate_liked_noteblock`): a corrupt finite
    // eye (e.g. 1e30) with sane feet passed `finite_deposit`
    // (which rejects only NaN/infinity) and was published as
    // the deliver/stay walk target, while a legitimate eye
    // is within ~66 blocks (feet within 64, plus eye height).
    // A NaN eye fails the bound comparison too.
    found
        .filter(|(feet, _)| feet.distance_squared(m.position) < 64.0 * 64.0)
        .map(|(_, eye)| Vec3::new(eye[0], eye[1], eye[2]))
        .filter(|eye| eye.distance_squared(m.position) <= 1024.0 * 1024.0)
}

/// `GoAndGiveItemsToTarget` / `AllayAi.throwItem`: within 3 blocks of
/// the deposit, one item a tick, each restarting the three-second pause
/// before it picks anything up again. Returns whether the
/// liked note block was validated on this call with no
/// level callback (`mob_uuid`/`spawn_item`/
/// `trigger_block_for`/`play_mob_sound`) running since, so
/// `publish_stay_point` may trust that validation instead
/// of re-asking the level for the same block; `false`
/// when validation never ran (dead/removed/`no_ai`) or a
/// callback could have liked a different block since.
fn deliver<L: AllayLevel + ?Sized>(l: &mut L, i: usize) -> bool {
    // Brain behaviour: a dead/removed/`no_ai` allay throws
    // nothing (`tick_allays` gates the same way on both its
    // paths; this keeps any direct `deliver` entry honest
    // too, as `stay_point` already gates `no_ai` itself).
    if !l.mobs()[i].alive() || l.mobs()[i].removed || l.mobs()[i].no_ai {
        return false;
    }
    // An EMPTY pocket stack (zero-count or air) is empty:
    // delivering it would mint a one-count thrown stack out
    // of nothing (`take(1)` no-ops on zero; air would spawn
    // as a phantom item).
    let pocket_is_empty = pocket_empty(allay::inventory(&l.mobs()[i]));
    // AllayAi.getItemDepositPosition: the liked note block, else the player.
    // Validate (and clear a stale/expired) liked note block even
    // with an empty pocket: this module owns that clearing, and
    // returning on the empty pocket first left a broken or
    // ttl-expired note block liked until the next non-empty
    // delivery, so the filterless-deliver gate kept treating it
    // as a deposit. `apply_back` syncs the clear to Bedrock.
    // With no liked block at all the validation returns before
    // borrowing the level's parts.
    let noteblock = validate_liked_noteblock(l, i);
    if pocket_is_empty {
        return true;
    }
    // `AllayAi.throwItem` credits the criterion only when
    // `getLikedPlayer` actually found that player (present,
    // survival/adventure, within 64): a tame allay whose
    // liked player is offline or far away and which throws
    // to its note block must not credit the absent player.
    // That presence is decided lazily, at the criterion
    // below: with a liked note block as the deposit the
    // player is not the target, so looking them up here
    // (`player_by_uuid` through the bridge) on every
    // carrying tick — the whole walk to the block, still
    // out of throw range — paid a bridge player lookup
    // per allay per tick for an answer only the throw
    // itself reads. Without a note block the player IS
    // the target, so that lookup decides both, once
    // (`liked_player` already refuses an untame allay
    // before any bridge lookup).
    // The pocket stack is not cloned yet: it is only read
    // once a finite deposit is inside throw range, and the
    // common carrying tick — walking to a deposit more
    // than 3 blocks away, or no deposit at all — returned
    // below having cloned the whole stack (id string and
    // components) only to discard it. No level callback
    // runs between here and that clone, so the stack read
    // there is the one this snapshot would have taken.
    let (tame, eye, pos, eye_height) = {
        let m = &l.mobs()[i];
        (
            m.extra.tame,
            Vec3::new(m.position.x, m.eye_y(), m.position.z),
            m.position,
            m.eye_height(),
        )
    };
    let (target, liked_player_present) = match noteblock {
        Some(p) => (Vec3::new(p[0], p[1], p[2]), None),
        None => match liked_player(l, i) {
            Some(p) => (p, Some(true)),
            None => return true,
        },
    };
    // A corrupt (non-finite) deposit — e.g. a NaN liked-player
    // eye — must not reach the movement consumer as a walk
    // target either: the range guard below already refuses the
    // throw, but it used to still publish the NaN point.
    if !finite_deposit(target) {
        l.parts().mobs[i].extra.point = None;
        return true;
    }
    // Walk target for the Bedrock movement consumer: the deposit
    // itself, refreshed every tick the pocket is non-empty.
    let deposit_point = [target.x, target.y, target.z];
    // `>= 9.0` is false for NaN: a corrupt deposit/eye position
    // threw the item with NaN velocity and drained the pocket.
    // Only a finite in-range distance delivers (exactly 9 does not).
    if !(target.distance_squared(eye) < 9.0) {
        l.parts().mobs[i].extra.point = Some(deposit_point);
        return true;
    }
    let Some(item) = allay::inventory(&l.mobs()[i]).cloned() else {
        return true;
    };
    let from = [pos.x, pos.y + eye_height - 0.2, pos.z];
    // BehaviorUtils.throwItem: the vector runs from the allay's feet.
    let d = [target.x - pos.x, target.y + 1.0 - pos.y, target.z - pos.z];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
    let v = [d[0] / len * 0.2, d[1] / len * 0.3, d[2] / len * 0.2];
    l.parts().mobs[i].extra.point = Some(deposit_point);
    // AllayAi.throwItem: the liked player hears of the block below the deposit.
    let below = [
        target.x.floor() as i32,
        (target.y - 1.0).floor() as i32,
        target.z.floor() as i32,
    ];
    // AllayAi.throwItem: one item of the pocket stack, its components and all.
    let stack = ItemStack { count: 1, ..item };
    // Reserve the thrown item from the pocket BEFORE the
    // level callbacks (`mob_uuid`/`spawn_item`/
    // `trigger_block_for`): consuming after the spawn let a
    // callback that cleared/replaced the pocket state turn
    // the throw into a duplication (spawned item, pocket
    // untouched or a different stack decremented) while
    // still starting the pickup cooldown. If the spawn then
    // fails (`None`), the reserved item goes back into the
    // pocket it came from (empty, or the same stack one
    // short) and no cooldown starts; a pocket a callback
    // replaced with a different stack is that callback's
    // state and is left alone. ItemEntity.setDefaultPickUpDelay;
    // BehaviorUtils.throwItem sets the allay as the thrower.
    let allay_id = l.mobs()[i].id;
    // The lazy presence decision from above: a note-block
    // deposit asks after the liked player only now, in
    // throw range, where the criterion actually reads it.
    // Resolved before the spawn callback: afterwards index
    // `i` may no longer be this allay.
    let liked_player_present =
        liked_player_present.unwrap_or_else(|| liked_player(l, i).is_some());
    let criterion_uuid = (tame && liked_player_present).then(|| liked_uuid(l, i));
    let reserved = l.parts().mobs[i]
        .extra
        .allay
        .as_mut()
        .and_then(|st| st.take(1));
    if reserved.is_none() {
        // No level callback has run yet, so the validation
        // above still stands for the stay publish.
        return true;
    }
    let thrower = l.mob_uuid(allay_id);
    if l.spawn_item(stack.clone(), from, v, 10, Some(thrower)).is_none() {
        // Restore into the same allay, relocated by id: a
        // spawn callback that removed/shifted mobs must not
        // land the item in whoever now sits at index `i`
        // (or panic past the end), and one that cleared the
        // allay state entirely gets a fresh state holding
        // the reserved item instead of destroying it. The
        // count saturates: a callback that refilled the
        // pocket to `u32::MAX` must not overflow the tick.
        // Hint-first relocation, as in the pickup loop.
        if let Some(at) = relocate_mob(l.mobs(), i, allay_id) {
            let p = l.parts();
            let st = p.mobs[at]
                .extra
                .allay
                .get_or_insert_with(Default::default);
            match &mut st.inventory {
                None => st.inventory = Some(stack),
                Some(held) if held.same_item_same_components(&stack) => {
                    held.count = held.count.saturating_add(1);
                }
                Some(_) => {}
            }
        }
        // The spawn callback ran: it may have liked a
        // different block, so the stay publish re-validates.
        return false;
    }
    // The criterion belongs to the liked player only: a
    // note-block-only deposit (no liked player, `tame` false)
    // must not credit the host/sentinel fallback `liked_uuid`
    // returns for an unowned allay.
    if let Some(uuid) = criterion_uuid {
        l.trigger_block_for(uuid, "minecraft:allay_drop_item_on_block", below, &stack);
    }
    // The pocket was already decremented by the reservation
    // above; only the pickup pause remains to restart, on
    // the same allay relocated by id (the spawn/trigger
    // callbacks may have shifted the mob list), hint-first.
    // The index is kept for the sound below: no callback
    // runs between here and there.
    let at = relocate_mob(l.mobs(), i, allay_id);
    if let Some(at) = at {
        allay::set_pickup_cooldown(&mut l.parts().mobs[at], Some(60));
    }
    let world = l.parts().world;
    if world.game_time % 7 == 0 && world.random.next_double() < 0.9 {
        const PITCHES: [f32; 16] = [
            0.5625, 0.625, 0.75, 0.9375, 1.0, 1.0, 1.125, 1.25, 1.5, 1.875, 2.0, 2.25, 2.5, 3.0,
            3.75, 4.0,
        ];
        // `rem_euclid`: a broken random source returning an
        // out-of-bound draw must not panic the tick indexing
        // the pitch table (a correct source draws 0..16).
        let pitch = PITCHES[world
            .random
            .next_int_bound(16)
            .unwrap_or(4)
            .rem_euclid(16) as usize];
        // The sound is this allay's, at its current index;
        // if a callback removed it, there is nothing to
        // sound from.
        if let Some(at) = at {
            l.play_mob_sound(
                at,
                "minecraft:entity.allay.item_thrown",
                6,
                1.0,
                pitch,
                false,
            );
        }
    }
    // Spawn/trigger/sound callbacks ran since the
    // validation: the stay publish re-validates.
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob_level::MobParts;
    use horizon_client::mobs::{
        Anim, Brain, Mob, MobType, MobWorld, Part,
        equip::{Facts, Slot},
    };
    use std::sync::Arc;

    fn test_mob_type() -> Arc<MobType> {
        Arc::new(MobType {
            shadow: None,
            id: "minecraft:allay".into(),
            species: Species::Allay,
            width: 0.35,
            height: 0.6,
            eye_height: 0.35,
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
            sounds: ["entity.allay.ambient"; 3],
            sound_overrides: Default::default(),
            food: Arc::default(),
            tempt: Arc::default(),
            passenger_attachments: Vec::new(),
        })
    }

    /// The smallest level the body can run against: one
    /// allay, an optional host/player, and a spawn counter. `parts`
    /// is unimplemented on purpose — the paths under test must
    /// return before borrowing the level's data.
    struct TestLevel {
        mobs: Vec<Mob>,
        host: Option<[i32; 4]>,
        player: Option<(Vec3, [f64; 3])>,
        spawned: usize,
    }

    impl TestLevel {
        fn new() -> Self {
            Self {
                mobs: vec![Mob::new(1, test_mob_type(), Vec3::ZERO, 0.0)],
                host: None,
                player: None,
                spawned: 0,
            }
        }
    }

    impl MobLevel for TestLevel {
        type Equip = ();
        fn parts(&mut self) -> MobParts<'_> {
            unimplemented!("the paths under test return before borrowing parts")
        }
        fn mobs(&self) -> &[Mob] {
            &self.mobs
        }
        fn dropped(&self) -> &[ItemEntity] {
            &[]
        }
        fn mob_world(&self) -> MobWorld<'_> {
            MobWorld::new(&[])
        }
        fn dimension(&self) -> &'static str {
            "minecraft:overworld"
        }
        fn host_uuid(&self) -> Option<[i32; 4]> {
            self.host
        }
        fn player_by_uuid(&self, _uuid: [i32; 4]) -> Option<(Vec3, [f64; 3])> {
            self.player
        }
        fn rule(&self, _name: &str) -> bool {
            true
        }
        fn spawn_item_own(
            &mut self,
            _stack: ItemStack,
            _at: [f64; 3],
            _pickup_delay: u32,
        ) -> Option<u32> {
            None
        }
        fn spawn_item(
            &mut self,
            _stack: ItemStack,
            _at: [f64; 3],
            _velocity: [f64; 3],
            _pickup_delay: u32,
            _thrower: Option<[i32; 4]>,
        ) -> Option<u32> {
            self.spawned += 1;
            Some(2)
        }
        fn item_entity_mut(&mut self, _id: u32) -> Option<&mut ItemEntity> {
            None
        }
        fn mob_uuid(&mut self, id: u32) -> [i32; 4] {
            [0, 0, 0, id as i32]
        }
        fn play_sound(&mut self, _event: &str, _at: [f64; 3], _volume: f32, _pitch: f32) {}
        fn take(&mut self, _collector: u32, _item: ItemEntity) {}
        fn discard_item(&mut self, _index: usize) -> ItemEntity {
            unimplemented!("no item entities in this level")
        }
        fn on_equip_item(&mut self, _id: u32, _at: [f64; 3], _equip: bool) {}
        fn equip_prepare(&self, _index: usize, _stack: &ItemStack) -> Self::Equip {}
        fn equip_item_if_possible(&mut self, _index: usize, _stack: &ItemStack) -> Option<u32> {
            None
        }
        fn stack_facts(&self, _m: &Mob, _stack: &ItemStack, _slot: Slot) -> Facts {
            Facts::default()
        }
    }

    // No liked note block in these tests: answer explicitly,
    // as the trait requires (there is no default to fall back on).
    impl AllayLevel for TestLevel {
        fn allay_is_note_block(&self, _pos: [i32; 3]) -> bool {
            false
        }
    }

    #[test]
    fn liked_uuid_prefers_owner_then_host_then_sentinel() {
        let mut level = TestLevel::new();
        // No owner, no host (dedicated server): the sentinel.
        assert_eq!(liked_uuid(&level, 0), [0, 0, 0, 1]);
        // Saved before its player was kept: belongs to the host.
        level.host = Some([9, 9, 9, 9]);
        assert_eq!(liked_uuid(&level, 0), [9, 9, 9, 9]);
        // The sentinel stored as owner is not a real player.
        level.mobs[0].extra.owner = Some([0, 0, 0, 1]);
        assert_eq!(liked_uuid(&level, 0), [9, 9, 9, 9]);
        // A real owner wins over the host.
        level.mobs[0].extra.owner = Some([1, 2, 3, 4]);
        assert_eq!(liked_uuid(&level, 0), [1, 2, 3, 4]);
    }

    #[test]
    fn liked_player_needs_tame_and_strictly_within_64() {
        let mut level = TestLevel::new();
        level.player = Some((Vec3::new(3.0, 0.0, 0.0), [3.0, 1.62, 0.0]));
        // Not given an item by anyone yet: no liked player.
        assert_eq!(liked_player(&level, 0), None);
        level.mobs[0].extra.tame = true;
        // In range: the deposit point is the eyes, not the feet.
        assert_eq!(
            liked_player(&level, 0),
            Some(Vec3::new(3.0, 1.62, 0.0))
        );
        // Exactly 64 blocks at the feet is out of the search.
        level.player = Some((Vec3::new(64.0, 0.0, 0.0), [64.0, 1.62, 0.0]));
        assert_eq!(liked_player(&level, 0), None);
        // Player gone (offline/spectator filtered upstream).
        level.player = None;
        assert_eq!(liked_player(&level, 0), None);
    }

    #[test]
    fn filterless_deliver_accepts_noteblock_only_and_stay_needs_ai() {
        // Liked player, liked note block, or both: a deposit.
        assert!(deliver_without_filter(true, false, false));
        assert!(deliver_without_filter(false, false, true));
        assert!(deliver_without_filter(true, false, true));
        // No deposit at all, or brain suppressed: no delivery.
        assert!(!deliver_without_filter(false, false, false));
        assert!(!deliver_without_filter(true, true, true));
        // Stay-close is brain behaviour too.
        let mut level = TestLevel::new();
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(10.0, 0.0, 0.0), [10.0, 1.62, 0.0]));
        assert_eq!(
            stay_point(&level, 0, Vec3::ZERO),
            Some([10.0, 1.62, 0.0])
        );
        level.mobs[0].no_ai = true;
        assert_eq!(stay_point(&level, 0, Vec3::ZERO), None);
        // A liked note block is the stay deposit too (preferred
        // over the player, as in `deliver`): empty-pocket allay
        // stays by the block it delivers to.
        level.mobs[0].no_ai = false;
        level.mobs[0].extra.allay.as_deref_mut().unwrap().noteblock =
            Some(allay::GlobalPos {
                dimension: "minecraft:overworld",
                pos: [10, 64, -3],
            });
        assert_eq!(
            stay_point(&level, 0, Vec3::ZERO),
            Some([10.5, 65.5, -2.5])
        );
        // Already within 2 blocks of the deposit: no walk target.
        assert_eq!(
            stay_point(&level, 0, Vec3::new(10.5, 65.5, -2.5)),
            None
        );
    }

    #[test]
    fn non_finite_deposit_is_no_deposit() {
        assert!(finite_deposit(Vec3::new(1.0, 64.0, -2.0)));
        assert!(!finite_deposit(Vec3::new(f64::NAN, 64.0, 0.0)));
        assert!(!finite_deposit(Vec3::new(0.0, f64::INFINITY, 0.0)));
        assert!(!finite_deposit(Vec3::new(0.0, 64.0, f64::NEG_INFINITY)));
    }

    #[test]
    fn deliver_with_empty_or_zero_count_pocket_spawns_nothing() {
        let mut level = TestLevel::new();
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(1.0, 0.0, 0.0), [1.0, 1.62, 0.0]));
        // Empty pocket: returns before borrowing parts or spawning.
        deliver(&mut level, 0);
        assert_eq!(level.spawned, 0);
        // A zero-count pocket stack must not mint a thrown item.
        level.mobs[0]
            .extra
            .allay
            .as_deref_mut()
            .unwrap()
            .inventory = Some(ItemStack::new("minecraft:stone", 0));
        deliver(&mut level, 0);
        assert_eq!(level.spawned, 0);
        // An air pocket at a positive count is EMPTY too: it
        // must not be thrown as a phantom item.
        level.mobs[0]
            .extra
            .allay
            .as_deref_mut()
            .unwrap()
            .inventory = Some(ItemStack::new("minecraft:air", 3));
        deliver(&mut level, 0);
        assert_eq!(level.spawned, 0);
    }

    /// A level with real [`MobParts`], so `deliver` /
    /// `tick_allays` run whole: one allay, an optional liked
    /// player, a note-block answer, and a spawn that can be
    /// made to fail. This is the shape the Bedrock bridge
    /// (`BedrockHorizonLevel`) presents in production.
    struct PartsLevel {
        mobs: horizon_client::join_seq::JoinList<Mob>,
        dropped: horizon_client::join_seq::JoinList<ItemEntity>,
        ticked: horizon_client::fast_hash::FxHashSet<u32>,
        items: horizon_client::items::Items,
        stations: horizon_client::stations::StationData,
        facts: horizon_client::blocks::BlockFacts,
        world: horizon_client::world::World,
        item_areas: crate::item_areas::ItemAreas,
        player: Option<(Vec3, [f64; 3])>,
        player_calls: std::cell::Cell<usize>,
        note_block: bool,
        note_block_calls: std::cell::Cell<usize>,
        griefing: bool,
        spawn_fails: bool,
        clear_allay_state_on_spawn: bool,
        remove_drop_on_take: Option<u32>,
        swap_drop_stack_on_take: Option<u32>,
        remove_allay_on_take: bool,
        clear_held_on_take: bool,
        swap_held_to_dirt_on_take: bool,
        disable_griefing_on_take: bool,
        change_species_on_take: bool,
        make_second_allay_on_take: bool,
        remove_allay_on_spawn: bool,
        discard_allay_on_spawn: bool,
        kill_allay_on_spawn: bool,
        no_ai_allay_on_spawn: bool,
        stale_noteblock_on_spawn: bool,
        thrown: Vec<(ItemStack, [f64; 3], u32, Option<[i32; 4]>)>,
        take_counts: Vec<u32>,
        triggers: Vec<([i32; 4], String)>,
    }

    impl PartsLevel {
        fn new() -> Self {
            use horizon_world::registry::BlockStateId;
            let mut mobs = horizon_client::join_seq::JoinList::default();
            mobs.push(Mob::new(1, test_mob_type(), Vec3::ZERO, 0.0));
            let mut ticked = horizon_client::fast_hash::FxHashSet::default();
            ticked.insert(1);
            Self {
                mobs,
                dropped: Default::default(),
                ticked,
                items: horizon_client::items::Items::empty(),
                stations: Default::default(),
                facts: horizon_client::blocks::BlockFacts {
                    states: Vec::new(),
                    air: BlockStateId(0),
                    woods: Default::default(),
                    sign_texts: Default::default(),
                    experience: Default::default(),
                },
                world: horizon_client::world::World::new(BlockStateId(0), 0),
                item_areas: Default::default(),
                player: None,
                player_calls: std::cell::Cell::new(0),
                note_block: false,
                note_block_calls: std::cell::Cell::new(0),
                griefing: true,
                spawn_fails: false,
                clear_allay_state_on_spawn: false,
                remove_drop_on_take: None,
                swap_drop_stack_on_take: None,
                remove_allay_on_take: false,
                clear_held_on_take: false,
                swap_held_to_dirt_on_take: false,
                disable_griefing_on_take: false,
                change_species_on_take: false,
                make_second_allay_on_take: false,
                remove_allay_on_spawn: false,
                discard_allay_on_spawn: false,
                kill_allay_on_spawn: false,
                no_ai_allay_on_spawn: false,
                stale_noteblock_on_spawn: false,
                thrown: Vec::new(),
                take_counts: Vec::new(),
                triggers: Vec::new(),
            }
        }

        fn pocket(&self) -> Option<u32> {
            allay::inventory(&self.mobs[0]).map(|s| s.count)
        }

        fn set_pocket(&mut self, count: u32) {
            self.mobs[0].extra.allay.as_deref_mut().unwrap().inventory =
                Some(ItemStack::new("minecraft:stone", count));
        }
    }

    impl MobLevel for PartsLevel {
        type Equip = ();
        fn parts(&mut self) -> MobParts<'_> {
            MobParts {
                mobs: &mut self.mobs,
                dropped: &mut self.dropped,
                next_entity: 0,
                ticked: &self.ticked,
                items: &self.items,
                stations: &self.stations,
                facts: &self.facts,
                world: &mut self.world,
                item_areas: &mut self.item_areas,
            }
        }
        fn mobs(&self) -> &[Mob] {
            &self.mobs
        }
        fn dropped(&self) -> &[ItemEntity] {
            &self.dropped
        }
        fn mob_world(&self) -> MobWorld<'_> {
            MobWorld::new(&[])
        }
        fn dimension(&self) -> &'static str {
            "minecraft:overworld"
        }
        fn player_by_uuid(&self, _uuid: [i32; 4]) -> Option<(Vec3, [f64; 3])> {
            self.player_calls.set(self.player_calls.get() + 1);
            self.player
        }
        fn rule(&self, name: &str) -> bool {
            name != "mobGriefing" || self.griefing
        }
        fn spawn_item_own(
            &mut self,
            _stack: ItemStack,
            _at: [f64; 3],
            _pickup_delay: u32,
        ) -> Option<u32> {
            None
        }
        fn spawn_item(
            &mut self,
            stack: ItemStack,
            _at: [f64; 3],
            velocity: [f64; 3],
            pickup_delay: u32,
            thrower: Option<[i32; 4]>,
        ) -> Option<u32> {
            if self.clear_allay_state_on_spawn {
                self.mobs[0].extra.allay = None;
            }
            if self.remove_allay_on_spawn {
                self.mobs.retain(|m| m.id != 1);
            }
            if self.discard_allay_on_spawn {
                if let Some(m) = self.mobs.iter_mut().find(|m| m.id == 1) {
                    m.removed = true;
                }
            }
            if self.kill_allay_on_spawn {
                if let Some(m) = self.mobs.iter_mut().find(|m| m.id == 1) {
                    m.health = 0.0;
                }
            }
            if self.no_ai_allay_on_spawn {
                if let Some(m) = self.mobs.iter_mut().find(|m| m.id == 1) {
                    m.no_ai = true;
                }
            }
            if self.stale_noteblock_on_spawn {
                if let Some(m) = self.mobs.iter_mut().find(|m| m.id == 1) {
                    m.extra.ints[2] = 0;
                    if let Some(st) = m.extra.allay.as_deref_mut() {
                        st.noteblock = Some(allay::GlobalPos {
                            dimension: "minecraft:the_nether",
                            pos: [100, 64, 0],
                        });
                    }
                }
            }
            if self.spawn_fails {
                return None;
            }
            self.thrown.push((stack, velocity, pickup_delay, thrower));
            Some(2)
        }
        fn mob_uuid(&mut self, id: u32) -> [i32; 4] {
            [0, 0, 0, id as i32]
        }
        fn play_sound(&mut self, _event: &str, _at: [f64; 3], _volume: f32, _pitch: f32) {}
        fn take(&mut self, _collector: u32, item: ItemEntity) {
            self.take_counts.push(item.stack.count);
            if let Some(id) = self.remove_drop_on_take.take() {
                self.dropped.retain(|e| e.id != id);
            }
            if let Some(id) = self.swap_drop_stack_on_take.take() {
                if let Some(e) = self.dropped.iter_mut().find(|e| e.id == id) {
                    e.stack = ItemStack::new("minecraft:dirt", 7);
                }
            }
            if self.remove_allay_on_take {
                self.mobs.retain(|m| m.id != 1);
            }
            if self.clear_held_on_take {
                if let Some(m) = self.mobs.iter_mut().find(|m| m.id == 1) {
                    m.extra.set_main_hand_stack(None);
                }
            }
            if self.swap_held_to_dirt_on_take {
                if let Some(m) = self.mobs.iter_mut().find(|m| m.id == 1) {
                    m.extra
                        .set_main_hand_stack(Some(ItemStack::new("minecraft:dirt", 1)));
                }
            }
            if self.disable_griefing_on_take {
                self.griefing = false;
            }
            if self.change_species_on_take {
                if let Some(m) = self.mobs.iter_mut().find(|m| m.id == 1) {
                    let mut kind = (*m.kind).clone();
                    kind.species = Species::Fox;
                    m.kind = Arc::new(kind);
                    // A loot-picking replacement: `can_pick_up_loot`
                    // alone would not stop the loop.
                    m.extra.pick_up_loot = true;
                }
            }
            if self.make_second_allay_on_take {
                if let Some(m) = self.mobs.iter_mut().find(|m| m.id == 2) {
                    let mut kind = (*m.kind).clone();
                    kind.species = Species::Allay;
                    m.kind = Arc::new(kind);
                    m.extra
                        .allay
                        .get_or_insert_with(Default::default)
                        .pickup_cooldown = Some(2);
                    m.extra.point = Some([9.0, 9.0, 9.0]);
                }
            }
        }
        fn trigger_block_for(
            &mut self,
            uuid: [i32; 4],
            name: &str,
            _pos: [i32; 3],
            _stack: &ItemStack,
        ) {
            self.triggers.push((uuid, name.to_string()));
        }
        fn on_equip_item(&mut self, _id: u32, _at: [f64; 3], _equip: bool) {}
        fn equip_prepare(&self, _index: usize, _stack: &ItemStack) -> Self::Equip {}
        fn equip_item_if_possible(&mut self, _index: usize, _stack: &ItemStack) -> Option<u32> {
            None
        }
        fn stack_facts(&self, _m: &Mob, _stack: &ItemStack, _slot: Slot) -> Facts {
            Facts::default()
        }
    }

    impl AllayLevel for PartsLevel {
        fn allay_is_note_block(&self, _pos: [i32; 3]) -> bool {
            self.note_block_calls.set(self.note_block_calls.get() + 1);
            self.note_block
        }
    }

    #[test]
    fn deliver_throws_one_and_restarts_pickup_cooldown() {
        let mut level = PartsLevel::new();
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(1.0, 0.0, 0.0), [1.0, 1.62, 0.0]));
        level.set_pocket(3);
        deliver(&mut level, 0);
        // One item thrown at the liked player's eyes, default
        // pickup delay, the allay as thrower.
        assert_eq!(level.thrown.len(), 1);
        let (stack, _velocity, delay, thrower) = &level.thrown[0];
        assert_eq!((&*stack.item, stack.count), ("minecraft:stone", 1));
        assert_eq!(*delay, 10);
        assert_eq!(*thrower, Some([0, 0, 0, 1]));
        // Pocket drops by exactly the thrown item; the
        // three-second pickup pause restarts; the deposit
        // stays published as the walk target.
        assert_eq!(level.pocket(), Some(2));
        assert_eq!(
            level.mobs[0].extra.allay.as_ref().unwrap().pickup_cooldown,
            Some(60)
        );
        assert_eq!(level.mobs[0].extra.point, Some([1.0, 1.62, 0.0]));
    }

    #[test]
    fn deliver_spawn_failure_keeps_pocket_and_cooldown() {
        let mut level = PartsLevel::new();
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(1.0, 0.0, 0.0), [1.0, 1.62, 0.0]));
        level.set_pocket(3);
        level.mobs[0]
            .extra
            .allay
            .as_deref_mut()
            .unwrap()
            .pickup_cooldown = Some(5);
        level.spawn_fails = true;
        deliver(&mut level, 0);
        // Nothing thrown, nothing consumed, no fresh pause:
        // the item is not destroyed by a failed spawn.
        assert!(level.thrown.is_empty());
        assert_eq!(level.pocket(), Some(3));
        assert_eq!(
            level.mobs[0].extra.allay.as_ref().unwrap().pickup_cooldown,
            Some(5)
        );
    }

    #[test]
    fn deliver_out_of_range_only_publishes_the_walk_target() {
        let mut level = PartsLevel::new();
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(10.0, 0.0, 0.0), [10.0, 1.62, 0.0]));
        level.set_pocket(3);
        deliver(&mut level, 0);
        assert!(level.thrown.is_empty());
        assert_eq!(level.pocket(), Some(3));
        // The movement consumer flies the allay to the deposit.
        assert_eq!(level.mobs[0].extra.point, Some([10.0, 1.62, 0.0]));
        // The pocket is cloned only once in throw range
        // (the far tick above must not consume or alter
        // it): arriving at the deposit still throws
        // exactly one item from that same pocket.
        level.player = Some((Vec3::new(1.0, 0.0, 0.0), [1.0, 1.62, 0.0]));
        deliver(&mut level, 0);
        assert_eq!(level.thrown.len(), 1);
        assert_eq!(level.thrown[0].0.count, 1);
        assert_eq!(level.pocket(), Some(2));
    }

    #[test]
    fn deliver_clears_stale_noteblock_even_with_empty_pocket() {
        let mut level = PartsLevel::new();
        level.mobs[0].extra.allay.as_deref_mut().unwrap().noteblock =
            Some(allay::GlobalPos {
                dimension: "minecraft:overworld",
                pos: [10, 64, -3],
            });
        // The block is gone: the like is cleared (and syncs
        // back out through the bridge) instead of lingering
        // as a phantom deposit until the next delivery.
        level.note_block = false;
        deliver(&mut level, 0);
        assert!(level.thrown.is_empty());
        assert!(level.mobs[0]
            .extra
            .allay
            .as_ref()
            .unwrap()
            .noteblock
            .is_none());
        // A still-live liked note block (ttl running) is kept.
        level.mobs[0].extra.ints[2] = 600;
        level.mobs[0].extra.allay.as_deref_mut().unwrap().noteblock =
            Some(allay::GlobalPos {
                dimension: "minecraft:overworld",
                pos: [10, 64, -3],
            });
        level.note_block = true;
        deliver(&mut level, 0);
        assert!(level.mobs[0]
            .extra
            .allay
            .as_ref()
            .unwrap()
            .noteblock
            .is_some());
    }

    #[test]
    fn tick_validates_liked_noteblock_once_while_carrying() {
        // Regression for the stay publish: it re-asked the
        // level whether the liked block is still a note
        // block on every tick, even with a load still in
        // the pocket — when no stay target is published
        // and the walk target is the deposit `deliver`
        // had just validated. A carrying allay walking to
        // its note block paid that second bridge lookup
        // every tick for an answer nothing read; now the
        // block is asked about once a tick, in `deliver`,
        // and the deposit target and pocket are unchanged.
        let mut level = PartsLevel::new();
        level.mobs[0].extra.ints[2] = 600;
        level.mobs[0].extra.allay.as_deref_mut().unwrap().noteblock =
            Some(allay::GlobalPos {
                dimension: "minecraft:overworld",
                pos: [10, 0, 0],
            });
        level.note_block = true;
        level.set_pocket(3);
        // No held filter: the liked note block alone is
        // the deposit, out of throw range, so each tick
        // only publishes it as the walk target.
        tick_allays(&mut level);
        assert_eq!(level.note_block_calls.get(), 1);
        assert!(level.thrown.is_empty());
        assert_eq!(level.pocket(), Some(3));
        assert_eq!(level.mobs[0].extra.point, Some([10.5, 1.5, 0.5]));
        tick_allays(&mut level);
        assert_eq!(level.note_block_calls.get(), 2);
        assert_eq!(level.mobs[0].extra.point, Some([10.5, 1.5, 0.5]));
        // Once the pocket is empty and the block is gone,
        // the stale like is still cleared and no phantom
        // stay target is published (the callback-liked
        // stale block is covered by
        // `stale_noteblock_liked_by_callback_is_not_the_stay_deposit`).
        level.mobs[0].extra.allay.as_deref_mut().unwrap().inventory = None;
        level.note_block = false;
        tick_allays(&mut level);
        assert!(level.mobs[0]
            .extra
            .allay
            .as_ref()
            .unwrap()
            .noteblock
            .is_none());
        assert_eq!(level.mobs[0].extra.point, None);
    }

    #[test]
    fn tick_validates_liked_noteblock_once_with_empty_pocket() {
        // Regression for the stay publish: with an empty
        // pocket it re-validated the liked note block
        // `deliver` had just validated on the same tick —
        // no spawn/trigger callback runs when nothing is
        // thrown, so nothing could have liked a different
        // block between the two asks, yet the level paid a
        // second bridge block-fact lookup every tick the
        // allay stayed by its block. Now the block is
        // asked about once a tick, in `deliver`, and the
        // stay target is still published from that answer
        // (a callback-liked stale block still re-validates:
        // `stale_noteblock_liked_by_callback_is_not_the_stay_deposit`).
        let mut level = PartsLevel::new();
        level.mobs[0].extra.ints[2] = 600;
        level.mobs[0].extra.allay.as_deref_mut().unwrap().noteblock =
            Some(allay::GlobalPos {
                dimension: "minecraft:overworld",
                pos: [10, 0, 0],
            });
        level.note_block = true;
        // No held filter and an empty pocket: the liked
        // note block alone is the deposit, so each tick
        // validates it in `deliver` and publishes the
        // stay-close target from it.
        tick_allays(&mut level);
        assert_eq!(level.note_block_calls.get(), 1);
        assert!(level.thrown.is_empty());
        assert!(level.mobs[0]
            .extra
            .allay
            .as_ref()
            .unwrap()
            .noteblock
            .is_some());
        assert_eq!(level.mobs[0].extra.point, Some([10.5, 1.5, 0.5]));
        tick_allays(&mut level);
        assert_eq!(level.note_block_calls.get(), 2);
        assert_eq!(level.mobs[0].extra.point, Some([10.5, 1.5, 0.5]));
    }

    #[test]
    fn tick_counts_down_pickup_cooldown_without_a_filter() {
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .allay
            .as_deref_mut()
            .unwrap()
            .pickup_cooldown = Some(2);
        // No held filter, no liked player/note block: nothing
        // to fetch or deliver, but the post-delivery pause
        // still counts down once a tick (else the allay could
        // never pick up again after its first delivery).
        tick_allays(&mut level);
        assert_eq!(
            level.mobs[0].extra.allay.as_ref().unwrap().pickup_cooldown,
            Some(1)
        );
        assert_eq!(level.mobs[0].extra.point, None);
        tick_allays(&mut level);
        assert_eq!(
            level.mobs[0].extra.allay.as_ref().unwrap().pickup_cooldown,
            Some(0)
        );
    }

    fn dropped_stack(id: u32, item: &str, count: u32, x: f64) -> ItemEntity {
        ItemEntity {
            attachment_lifetime: Default::default(),
            fall_distance: 0.0,
            random: horizon_core::random::EntityRandom::own(
                horizon_core::random::LegacyRandom::new(i64::from(id)),
            ),
            rotation: [0.0, 0.0],
            join: Default::default(),
            section_order: 0,
            health: 5,
            fire_ticks: 0,
            id,
            stack: ItemStack::new(item, count),
            thrower: None,
            target: None,
            position: Vec3::new(x, 0.0, 0.0),
            previous: Vec3::new(x, 0.0, 0.0),
            velocity: Vec3::ZERO,
            on_ground: true,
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

    #[test]
    fn tick_takes_every_equal_drop_in_reach_in_one_tick() {
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        // Nearest equal drop first, a non-matching drop between
        // the two in list order (its index shifts when the
        // first is discarded), then a farther equal drop. The
        // pocket fits 64: 40 + 24 of the second 40.
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 40, 0.2));
        level
            .dropped
            .push(dropped_stack(11, "minecraft:dirt", 1, 0.4));
        level
            .dropped
            .push(dropped_stack(12, "minecraft:stone", 40, 0.8));
        tick_allays(&mut level);
        // Both equal drops were taken in this one tick
        // (`Mob.aiStep`'s looting loop), nearest first.
        assert_eq!(level.pocket(), Some(64));
        let left: Vec<(u32, &str, u32)> = level
            .dropped
            .iter()
            .map(|e| (e.id, &*e.stack.item, e.stack.count))
            .collect();
        assert_eq!(
            left,
            [(11, "minecraft:dirt", 1), (12, "minecraft:stone", 16)]
        );
        // The pickup animation carries what the pocket took
        // (40, then the partial 24), not each full ground
        // stack (40, then 40).
        assert_eq!(level.take_counts, [40, 24]);
        assert_eq!(level.mobs[0].extra.point, None);
    }

    #[test]
    fn tick_in_reach_tie_keeps_entity_order_and_full_pocket_leaves_rest() {
        // Regression for the in-reach ordering: the list is
        // sorted unstably now, so equidistant drops keep
        // entity order only through the scanned-index
        // tiebreak. With room for exactly one, the first of
        // two equidistant stacks is taken and the second is
        // left whole — in both list orders, so the pick
        // follows the list, not the direction. The leftover
        // also rides the room-zero path: a pocket that
        // filled mid-loop leaves it untouched, with no
        // pickup animation for it.
        for (first, second) in [(0.5, -0.5), (-0.5, 0.5)] {
            let mut level = PartsLevel::new();
            level.mobs[0]
                .extra
                .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
            level.set_pocket(63);
            level
                .dropped
                .push(dropped_stack(10, "minecraft:stone", 1, first));
            level
                .dropped
                .push(dropped_stack(11, "minecraft:stone", 1, second));
            tick_allays(&mut level);
            assert_eq!(level.pocket(), Some(64));
            let left: Vec<(u32, u32)> = level
                .dropped
                .iter()
                .map(|e| (e.id, e.stack.count))
                .collect();
            assert_eq!(left, [(11, 1)]);
            assert_eq!(level.take_counts, [1]);
        }
        // A first drop that fills the pocket outright: every
        // later equal drop in reach is left exactly as it
        // was, and only the filling take animates.
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 64, 0.2));
        level
            .dropped
            .push(dropped_stack(11, "minecraft:stone", 5, 0.4));
        level
            .dropped
            .push(dropped_stack(12, "minecraft:stone", 5, 0.6));
        tick_allays(&mut level);
        assert_eq!(level.pocket(), Some(64));
        let left: Vec<(u32, u32)> = level
            .dropped
            .iter()
            .map(|e| (e.id, e.stack.count))
            .collect();
        assert_eq!(left, [(11, 5), (12, 5)]);
        assert_eq!(level.take_counts, [64]);
    }

    #[test]
    fn tick_empty_pocket_spellings_do_not_block_fetching() {
        // A zero-count or air pocket is EMPTY: it must not
        // make `room` refuse the wanted item, nor lend its
        // item name to the take (`add` merges into the stack
        // already there).
        for empty in [
            ItemStack::new("minecraft:dirt", 0),
            ItemStack::new("minecraft:air", 3),
        ] {
            let mut level = PartsLevel::new();
            level.mobs[0]
                .extra
                .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
            level.mobs[0]
                .extra
                .allay
                .as_deref_mut()
                .unwrap()
                .inventory = Some(empty);
            level
                .dropped
                .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
            tick_allays(&mut level);
            let pocket = allay::inventory(&level.mobs[0]).unwrap();
            assert_eq!((&*pocket.item, pocket.count), ("minecraft:stone", 5));
            assert!(level.dropped.is_empty());
        }
        // An air held stack is no filter and an air drop is
        // not loot: nothing is fetched or sought.
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:air", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:air", 5, 0.2));
        tick_allays(&mut level);
        assert_eq!(level.pocket(), None);
        assert_eq!(level.dropped[0].stack.count, 5);
        assert_eq!(level.mobs[0].extra.point, None);
    }

    #[test]
    fn tick_mismatched_or_full_pocket_delivers_without_fetching() {
        // Regression for skipping the dropped scan when no
        // equal drop can fit: the outcome is the one the
        // scan reached anyway (room zero for every
        // candidate, so no take and no seek), and the tick
        // goes straight to delivering the load instead.
        let held = ItemStack::new("minecraft:stone", 1);
        // The limit lookup is lazy: spellings decided
        // without it (no pocket, a different item, the 99
        // cap) never ask.
        let limit_calls = std::cell::Cell::new(0);
        let limit64 = || {
            limit_calls.set(limit_calls.get() + 1);
            64
        };
        assert!(!fetch_blocked_by_pocket(None, &held, limit64));
        assert!(fetch_blocked_by_pocket(
            Some(&ItemStack::new("minecraft:dirt", 1)),
            &held,
            limit64
        ));
        assert!(fetch_blocked_by_pocket(
            Some(&ItemStack::new("minecraft:stone", 99)),
            &held,
            limit64
        ));
        assert_eq!(limit_calls.get(), 0);
        // Full at a limit below 99 is blocked too — the
        // common 64/64 load, an over-limit 98, and an
        // unstackable 1/1 — while one short of the limit,
        // or 98 under a 99 limit, still fetches.
        assert!(fetch_blocked_by_pocket(
            Some(&ItemStack::new("minecraft:stone", 64)),
            &held,
            limit64
        ));
        assert_eq!(limit_calls.get(), 1);
        assert!(fetch_blocked_by_pocket(
            Some(&ItemStack::new("minecraft:stone", 98)),
            &held,
            limit64
        ));
        assert!(!fetch_blocked_by_pocket(
            Some(&ItemStack::new("minecraft:stone", 63)),
            &held,
            limit64
        ));
        assert!(fetch_blocked_by_pocket(
            Some(&ItemStack::new("minecraft:stone", 1)),
            &held,
            || 1
        ));
        assert!(!fetch_blocked_by_pocket(
            Some(&ItemStack::new("minecraft:stone", 98)),
            &held,
            || 99
        ));

        // Pocket of dirt, filter swapped to stone: the
        // stone in reach is not taken and the stone in the
        // sensor box is not sought; one dirt is thrown to
        // the liked player instead.
        let mut level = PartsLevel::new();
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(1.0, 0.0, 0.0), [1.0, 1.62, 0.0]));
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level.mobs[0]
            .extra
            .allay
            .as_deref_mut()
            .unwrap()
            .inventory = Some(ItemStack::new("minecraft:dirt", 3));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        level
            .dropped
            .push(dropped_stack(11, "minecraft:stone", 5, 10.0));
        tick_allays(&mut level);
        let pocket = allay::inventory(&level.mobs[0]).unwrap();
        assert_eq!((&*pocket.item, pocket.count), ("minecraft:dirt", 2));
        assert_eq!(level.thrown.len(), 1);
        assert_eq!(&*level.thrown[0].0.item, "minecraft:dirt");
        assert!(level.take_counts.is_empty());
        assert_eq!(
            level
                .dropped
                .iter()
                .map(|e| (e.id, e.stack.count))
                .collect::<Vec<_>>(),
            [(10, 5), (11, 5)]
        );
        assert_eq!(level.mobs[0].extra.point, Some([1.0, 1.62, 0.0]));

        // Pocket at the 99 cap: the equal drop in reach is
        // left whole and delivery still throws one.
        let mut level = PartsLevel::new();
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(1.0, 0.0, 0.0), [1.0, 1.62, 0.0]));
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level.set_pocket(99);
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        tick_allays(&mut level);
        assert_eq!(level.pocket(), Some(98));
        assert_eq!(level.thrown.len(), 1);
        assert!(level.take_counts.is_empty());
        assert_eq!(level.dropped[0].stack.count, 5);

        // Pocket full at the ordinary 64 limit, below the
        // 99 cap: the equal drop in reach is not taken and
        // the one in the sensor box is not sought — the
        // outcome the scan reached through room zero on
        // every candidate — and delivery still throws one
        // to the liked player instead.
        let mut level = PartsLevel::new();
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(1.0, 0.0, 0.0), [1.0, 1.62, 0.0]));
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level.set_pocket(64);
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        level
            .dropped
            .push(dropped_stack(11, "minecraft:stone", 5, 10.0));
        tick_allays(&mut level);
        assert_eq!(level.pocket(), Some(63));
        assert_eq!(level.thrown.len(), 1);
        assert_eq!(&*level.thrown[0].0.item, "minecraft:stone");
        assert!(level.take_counts.is_empty());
        assert_eq!(
            level
                .dropped
                .iter()
                .map(|e| (e.id, e.stack.count))
                .collect::<Vec<_>>(),
            [(10, 5), (11, 5)]
        );
        assert_eq!(level.mobs[0].extra.point, Some([1.0, 1.62, 0.0]));
    }

    #[test]
    fn tick_scan_cheap_rejects_keep_empty_dead_and_far_drops_out() {
        // Regression for the scan's cheap-first order
        // (health/count, sensor box, held equality — the
        // equality itself refusing air/invalid spellings,
        // with no candidate `is_present` parse): every
        // refused spelling is still refused, and only the
        // real equal drop in reach is taken.
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 0, 0.2));
        level
            .dropped
            .push(dropped_stack(11, "minecraft:air", 5, 0.3));
        level
            .dropped
            .push(dropped_stack(12, "minecraft:dirt", 5, 0.4));
        let mut dead = dropped_stack(13, "minecraft:stone", 5, 0.5);
        dead.health = 0;
        level.dropped.push(dead);
        level
            .dropped
            .push(dropped_stack(14, "minecraft:stone", 3, 0.6));
        level
            .dropped
            .push(dropped_stack(15, "minecraft:stone", 5, 100.0));
        tick_allays(&mut level);
        assert_eq!(level.pocket(), Some(3));
        assert_eq!(level.take_counts, [3]);
        let left: Vec<(u32, u32)> = level
            .dropped
            .iter()
            .map(|e| (e.id, e.stack.count))
            .collect();
        assert_eq!(left, [(10, 0), (11, 5), (12, 5), (13, 5), (15, 5)]);
        assert_eq!(level.mobs[0].extra.point, None);
        // Seek side of the same order: with nothing in
        // reach, the empty/dead/far drops are not sought
        // and the one live equal drop in the sensor box is.
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 0, 5.0));
        level
            .dropped
            .push(dropped_stack(11, "minecraft:air", 5, 6.0));
        let mut dead = dropped_stack(12, "minecraft:stone", 5, 7.0);
        dead.health = 0;
        level.dropped.push(dead);
        level
            .dropped
            .push(dropped_stack(13, "minecraft:stone", 5, 100.0));
        level
            .dropped
            .push(dropped_stack(14, "minecraft:stone", 5, 10.0));
        tick_allays(&mut level);
        assert_eq!(level.pocket(), None);
        assert_eq!(level.mobs[0].extra.point, Some([10.0, 0.0, 0.0]));
    }

    #[test]
    fn tick_senses_wanted_item_in_sensor_box_beyond_32_sphere() {
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        // (25, 0, 25) is ~35 blocks away — outside a
        // 32-block sphere but inside the sensor's
        // inflate(32, 16, 32) box, so it is the wanted
        // item and its position is the walk target.
        let mut drop = dropped_stack(10, "minecraft:stone", 1, 25.0);
        drop.position.z = 25.0;
        drop.previous.z = 25.0;
        level.dropped.push(drop);
        tick_allays(&mut level);
        assert_eq!(level.mobs[0].extra.point, Some([25.0, 0.0, 25.0]));
        assert_eq!(level.pocket(), None);
    }

    #[test]
    fn tick_seek_tie_picks_first_equidistant_drop() {
        // Two wanted drops exactly equidistant from the
        // allay: the sensor's nearest pick is the first in
        // entity order (Java stream `min` keeps the first
        // minimum), not the last (`Iterator::min_by` alone
        // keeps the last). Both orders are checked, so the
        // pick follows list order, not direction.
        for (first, second) in [(5.0, -5.0), (-5.0, 5.0)] {
            let mut level = PartsLevel::new();
            level.mobs[0]
                .extra
                .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
            level
                .dropped
                .push(dropped_stack(10, "minecraft:stone", 1, first));
            level
                .dropped
                .push(dropped_stack(11, "minecraft:stone", 1, second));
            tick_allays(&mut level);
            assert_eq!(level.mobs[0].extra.point, Some([first, 0.0, 0.0]));
            assert_eq!(level.pocket(), None);
        }
    }

    #[test]
    fn nearest_visible_checks_line_of_sight_only_for_possible_winners() {
        // Regression for the sensor scan: line-of-sight ran
        // for every wanted drop in the box, even ones already
        // beaten by a nearer visible drop. Only candidates
        // that could still win are checked now, and the pick
        // is unchanged: nearest visible, first on a tie.
        let mut checked = Vec::new();
        let pick = nearest_visible(
            [
                (0, 100.0), // visible: best so far
                (1, 50.0),  // nearer, checked, invisible
                (2, 75.0),  // nearer than best, checked, visible
                (3, 80.0),  // farther than best: never checked
                (4, 75.0),  // equidistant, later: never checked
                (5, 25.0),  // nearer, checked, visible: the pick
                (6, 30.0),  // farther than best: never checked
            ],
            |j| {
                checked.push(j);
                j != 1
            },
        );
        assert_eq!(pick, Some(5));
        assert_eq!(checked, [0, 1, 2, 5]);

        // No visible candidate: every nearer one is checked
        // and there is no pick.
        let mut checked = Vec::new();
        let pick = nearest_visible([(0, 10.0), (1, 5.0)], |j| {
            checked.push(j);
            false
        });
        assert_eq!(pick, None);
        assert_eq!(checked, [0, 1]);

        // NaN distances keep `total_cmp` order (NaN last): a
        // finite candidate still beats a visible NaN one, and
        // a NaN candidate behind a finite visible one is not
        // checked at all.
        assert_eq!(
            nearest_visible([(0, f64::NAN), (1, 10.0)], |_| true),
            Some(1)
        );
        let mut checked = Vec::new();
        let pick = nearest_visible([(0, 10.0), (1, f64::NAN)], |j| {
            checked.push(j);
            true
        });
        assert_eq!(pick, Some(0));
        assert_eq!(checked, [0]);
    }

    #[test]
    fn tick_seeks_unpickable_wanted_item_without_taking_it() {
        // Pickup delay: `NearestItemSensor` wants the freshly
        // dropped stack now; only the in-reach `aiStep` take
        // waits the delay out, so the walk target is the item
        // and nothing is pocketed yet.
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        let mut drop = dropped_stack(10, "minecraft:stone", 3, 5.0);
        drop.pickup_delay = 10;
        level.dropped.push(drop);
        tick_allays(&mut level);
        assert_eq!(level.mobs[0].extra.point, Some([5.0, 0.0, 0.0]));
        assert_eq!(level.pocket(), None);
        assert_eq!(level.dropped[0].stack.count, 3);

        // mob_griefing off: seeking is brain work
        // (`wantsToPickUp` has no grief gate), so even an
        // in-reach stack is the walk target — but the take
        // itself stays refused and the pocket is not
        // delivered past the wanted item.
        let mut level = PartsLevel::new();
        level.griefing = false;
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(1.0, 0.0, 0.0), [1.0, 1.62, 0.0]));
        level.set_pocket(3);
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 3, 0.2));
        tick_allays(&mut level);
        assert_eq!(level.mobs[0].extra.point, Some([0.2, 0.0, 0.0]));
        assert_eq!(level.pocket(), Some(3));
        assert_eq!(level.dropped[0].stack.count, 3);
        assert!(level.thrown.is_empty());
    }

    #[test]
    fn tick_one_scan_classifies_take_and_seek_together() {
        // The reach and sensor questions are decided in one
        // scan of the dropped list now; each drop must land
        // on exactly the side the two scans put it on.
        // A delayed drop in reach is sought (nearest), not
        // taken, and beats a farther pickable one.
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        let mut delayed = dropped_stack(10, "minecraft:stone", 3, 0.5);
        delayed.pickup_delay = 10;
        level.dropped.push(delayed);
        level
            .dropped
            .push(dropped_stack(11, "minecraft:stone", 3, 5.0));
        tick_allays(&mut level);
        assert_eq!(level.mobs[0].extra.point, Some([0.5, 0.0, 0.0]));
        assert_eq!(level.pocket(), None);
        assert_eq!(level.dropped.len(), 2);

        // mob_griefing off: the in-reach drop is a seek
        // candidate, not a take, and still the nearest.
        let mut level = PartsLevel::new();
        level.griefing = false;
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 3, 0.5));
        level
            .dropped
            .push(dropped_stack(11, "minecraft:stone", 3, 5.0));
        tick_allays(&mut level);
        assert_eq!(level.mobs[0].extra.point, Some([0.5, 0.0, 0.0]));
        assert_eq!(level.pocket(), None);
        assert_eq!(level.dropped.len(), 2);

        // A pickable drop in reach is taken even when a
        // nearer delayed drop was collected as a seek
        // candidate first: the take wins the tick and no
        // seek target is published over it.
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        let mut delayed = dropped_stack(10, "minecraft:stone", 3, 0.2);
        delayed.pickup_delay = 10;
        level.dropped.push(delayed);
        level
            .dropped
            .push(dropped_stack(11, "minecraft:stone", 4, 0.8));
        tick_allays(&mut level);
        assert_eq!(level.pocket(), Some(4));
        assert_eq!(level.take_counts, [4]);
        assert_eq!(level.mobs[0].extra.point, None);
        assert_eq!(level.dropped.len(), 1);
        assert_eq!(level.dropped[0].id, 10);
        assert_eq!(level.dropped[0].stack.count, 3);
    }

    #[test]
    fn no_ai_allay_does_not_deliver_or_stay() {
        // Brain behaviour is suppressed whole: filterless, the
        // pocket is not thrown to the liked player in range
        // and no stay-close walk target is published, on
        // either the tick path or a direct `deliver` entry.
        // (The production bridge does not seed `no_ai` at
        // all yet — see the module header.)
        let mut level = PartsLevel::new();
        level.mobs[0].no_ai = true;
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(1.0, 0.0, 0.0), [1.0, 1.62, 0.0]));
        level.set_pocket(3);
        tick_allays(&mut level);
        deliver(&mut level, 0);
        assert!(level.thrown.is_empty());
        assert_eq!(level.pocket(), Some(3));
        assert_eq!(level.mobs[0].extra.point, None);
        // The in-reach `aiStep` take is suppressed too (the
        // shared `pickup_allowed` gate): an equal drop at a
        // `no_ai` allay's feet is neither pocketed nor sought.
        let mut level = PartsLevel::new();
        level.mobs[0].no_ai = true;
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        tick_allays(&mut level);
        assert_eq!(level.pocket(), None);
        assert_eq!(level.dropped[0].stack.count, 5);
        assert_eq!(level.mobs[0].extra.point, None);
    }

    #[test]
    fn deliver_to_noteblock_credits_only_a_present_liked_player() {
        // Tame, but the liked player is absent: the throw to
        // the liked note block still happens, yet the
        // criterion is not credited to the absent player
        // (`getLikedPlayer` found nobody).
        let mut level = PartsLevel::new();
        level.mobs[0].extra.tame = true;
        level.mobs[0].extra.owner = Some([1, 2, 3, 4]);
        level.mobs[0].extra.ints[2] = 600;
        level.mobs[0].extra.allay.as_deref_mut().unwrap().noteblock =
            Some(allay::GlobalPos {
                dimension: "minecraft:overworld",
                pos: [1, 0, 0],
            });
        level.note_block = true;
        level.set_pocket(2);
        deliver(&mut level, 0);
        assert_eq!(level.thrown.len(), 1);
        assert!(level.triggers.is_empty());
        // Same deposit with the liked player present nearby:
        // the criterion is credited to that player.
        level.player = Some((Vec3::new(2.0, 0.0, 0.0), [2.0, 1.62, 0.0]));
        deliver(&mut level, 0);
        assert_eq!(level.thrown.len(), 2);
        assert_eq!(
            level.triggers,
            [([1, 2, 3, 4], "minecraft:allay_drop_item_on_block".to_string())]
        );
    }

    #[test]
    fn deliver_to_noteblock_looks_up_liked_player_only_in_throw_range() {
        // Regression: with a liked note block as the deposit,
        // `deliver` looked the liked player up through the
        // bridge on every carrying tick, although that
        // presence is read only by the throw's criterion —
        // the whole walk to the block paid a player lookup
        // per tick for an answer nothing read. Now the far
        // tick publishes the deposit with no lookup, and the
        // in-range throw still credits the present player
        // (absent-player credit stays covered by
        // `deliver_to_noteblock_credits_only_a_present_liked_player`).
        let mut level = PartsLevel::new();
        level.mobs[0].extra.tame = true;
        level.mobs[0].extra.owner = Some([1, 2, 3, 4]);
        level.mobs[0].extra.ints[2] = 600;
        level.mobs[0].extra.allay.as_deref_mut().unwrap().noteblock =
            Some(allay::GlobalPos {
                dimension: "minecraft:overworld",
                pos: [10, 0, 0],
            });
        level.note_block = true;
        level.player = Some((Vec3::new(2.0, 0.0, 0.0), [2.0, 1.62, 0.0]));
        level.set_pocket(3);
        // Out of throw range: deposit published, pocket
        // kept, and no liked-player lookup at all.
        deliver(&mut level, 0);
        assert_eq!(level.player_calls.get(), 0);
        assert!(level.thrown.is_empty());
        assert_eq!(level.pocket(), Some(3));
        assert_eq!(level.mobs[0].extra.point, Some([10.5, 1.5, 0.5]));
        // In throw range: exactly one lookup, the throw
        // happens and the present liked player is credited.
        level.mobs[0].extra.allay.as_deref_mut().unwrap().noteblock =
            Some(allay::GlobalPos {
                dimension: "minecraft:overworld",
                pos: [1, 0, 0],
            });
        deliver(&mut level, 0);
        assert_eq!(level.player_calls.get(), 1);
        assert_eq!(level.thrown.len(), 1);
        assert_eq!(level.pocket(), Some(2));
        assert_eq!(
            level.triggers,
            [([1, 2, 3, 4], "minecraft:allay_drop_item_on_block".to_string())]
        );
        // Untame, the note-block throw still happens but
        // asks after no player and credits nobody.
        level.mobs[0].extra.tame = false;
        deliver(&mut level, 0);
        assert_eq!(level.player_calls.get(), 1);
        assert_eq!(level.thrown.len(), 2);
        assert_eq!(level.pocket(), Some(1));
        assert_eq!(level.triggers.len(), 1);
    }

    #[test]
    fn removed_allay_neither_fetches_nor_delivers() {
        let mut level = PartsLevel::new();
        level.mobs[0].removed = true;
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(1.0, 0.0, 0.0), [1.0, 1.62, 0.0]));
        level.set_pocket(3);
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        // Health is untouched (`alive()` alone would pass),
        // but a removed entity runs no aiStep/brain: no
        // pickup, no throw, no walk target.
        tick_allays(&mut level);
        deliver(&mut level, 0);
        assert!(level.thrown.is_empty());
        assert_eq!(level.pocket(), Some(3));
        assert_eq!(level.dropped[0].stack.count, 5);
        assert_eq!(level.mobs[0].extra.point, None);
    }

    #[test]
    fn tick_pickup_callback_removing_a_drop_charges_no_other_stack() {
        // The pickup callback removes the farther equal drop
        // while the nearest is being taken: drops are
        // relocated by id, so the dirt stack that shifts into
        // the taken drop's old index is not decremented or
        // discarded in its place, and nothing panics.
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        level
            .dropped
            .push(dropped_stack(11, "minecraft:dirt", 7, 0.4));
        level
            .dropped
            .push(dropped_stack(12, "minecraft:stone", 9, 0.8));
        level.remove_drop_on_take = Some(12);
        tick_allays(&mut level);
        assert_eq!(level.pocket(), Some(5));
        let left: Vec<(u32, &str, u32)> = level
            .dropped
            .iter()
            .map(|e| (e.id, &*e.stack.item, e.stack.count))
            .collect();
        assert_eq!(left, [(11, "minecraft:dirt", 7)]);
        assert_eq!(level.take_counts, [5]);
    }

    #[test]
    fn deliver_spawn_failure_restores_last_item_and_cleared_state() {
        // Pocket of one: the reservation empties it, the
        // spawn fails, and the reserved item goes back.
        let mut level = PartsLevel::new();
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(1.0, 0.0, 0.0), [1.0, 1.62, 0.0]));
        level.set_pocket(1);
        level.spawn_fails = true;
        deliver(&mut level, 0);
        assert!(level.thrown.is_empty());
        assert_eq!(level.pocket(), Some(1));
        // A spawn callback that cleared the allay state
        // entirely: the restore recreates it holding the
        // reserved item instead of destroying the item.
        level.clear_allay_state_on_spawn = true;
        deliver(&mut level, 0);
        assert!(level.thrown.is_empty());
        assert_eq!(level.pocket(), Some(1));
    }

    #[test]
    fn tick_callbacks_removing_the_allay_charge_no_other_mob() {
        // Pickup callback removes the allay itself after the
        // nearest drop: the farther equal drop is left
        // untouched instead of being pocketed by whoever
        // shifted into index 0 (or panicking on the empty
        // list).
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        level
            .dropped
            .push(dropped_stack(12, "minecraft:stone", 5, 0.8));
        level.remove_allay_on_take = true;
        tick_allays(&mut level);
        assert!(level.mobs.is_empty());
        assert_eq!(level.take_counts, [5]);
        let left: Vec<(u32, u32)> = level
            .dropped
            .iter()
            .map(|e| (e.id, e.stack.count))
            .collect();
        assert_eq!(left, [(12, 5)]);
        // Spawn callback removes the allay during a
        // filterless delivery: the post-deliver stay publish
        // relocates by id and finds nobody, instead of
        // indexing the shrunken list.
        let mut level = PartsLevel::new();
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(1.0, 0.0, 0.0), [1.0, 1.62, 0.0]));
        level.set_pocket(1);
        level.remove_allay_on_spawn = true;
        tick_allays(&mut level);
        assert_eq!(level.thrown.len(), 1);
        assert!(level.mobs.is_empty());
    }

    #[test]
    fn tick_pickup_callback_clearing_the_filter_stops_further_takes() {
        // The pickup callback takes the held filter back
        // while the nearest drop is being pocketed: the
        // farther equal drop is left on the ground instead
        // of being taken against the stale filter clone
        // (`canPickUpLoot` no longer holds).
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        level
            .dropped
            .push(dropped_stack(12, "minecraft:stone", 7, 0.8));
        level.clear_held_on_take = true;
        tick_allays(&mut level);
        assert_eq!(level.pocket(), Some(5));
        assert_eq!(level.take_counts, [5]);
        let left: Vec<(u32, u32)> = level
            .dropped
            .iter()
            .map(|e| (e.id, e.stack.count))
            .collect();
        assert_eq!(left, [(12, 7)]);
    }

    #[test]
    fn tick_pickup_callback_swapping_the_filter_stops_old_item_takes() {
        // The pickup callback swaps the held filter from
        // stone to dirt while the nearest stone drop is
        // being pocketed: `canPickUpLoot` still holds (a
        // filter is present), so only re-reading the
        // current filter per drop — borrowed, not the
        // entry scan's filter — leaves the farther stone
        // drop on the ground.
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        level
            .dropped
            .push(dropped_stack(12, "minecraft:stone", 7, 0.8));
        level.swap_held_to_dirt_on_take = true;
        tick_allays(&mut level);
        assert_eq!(level.pocket(), Some(5));
        assert_eq!(level.take_counts, [5]);
        let left: Vec<(u32, u32)> = level
            .dropped
            .iter()
            .map(|e| (e.id, e.stack.count))
            .collect();
        assert_eq!(left, [(12, 7)]);
    }

    #[test]
    fn tick_pickup_callback_disabling_griefing_stops_further_takes() {
        // The pickup callback turns mob_griefing off while
        // the nearest drop is being pocketed: the grief
        // gate is re-decided per drop, so the farther equal
        // drop is left on the ground instead of being taken
        // under the stale pre-loop `wants`.
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        level
            .dropped
            .push(dropped_stack(12, "minecraft:stone", 7, 0.8));
        level.disable_griefing_on_take = true;
        tick_allays(&mut level);
        assert_eq!(level.pocket(), Some(5));
        assert_eq!(level.take_counts, [5]);
        let left: Vec<(u32, u32)> = level
            .dropped
            .iter()
            .map(|e| (e.id, e.stack.count))
            .collect();
        assert_eq!(left, [(12, 7)]);
        assert_eq!(level.mobs[0].extra.point, None);
    }

    #[test]
    fn tick_griefing_disabled_by_first_allay_lets_second_seek() {
        // The first allay's pickup callback turns
        // mob_griefing off: the second allay must decide its
        // take gate on the fresh rule, so its in-reach equal
        // drop becomes the sought wanted item (seeking has
        // no grief gate) instead of being scanned under a
        // pass-wide snapshot, refused per drop, and left
        // with its walk target cleared and no seek/deliver
        // that tick.
        let mut level = PartsLevel::new();
        level.mobs.push(Mob::new(
            2,
            test_mob_type(),
            Vec3::new(10.0, 0.0, 0.0),
            0.0,
        ));
        level.ticked.insert(2);
        for m in level.mobs.iter_mut() {
            m.extra
                .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        }
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        level
            .dropped
            .push(dropped_stack(12, "minecraft:stone", 7, 10.2));
        level.disable_griefing_on_take = true;
        tick_allays(&mut level);
        assert_eq!(level.pocket(), Some(5));
        assert_eq!(level.take_counts, [5]);
        // Second allay: nothing pocketed, drop untouched,
        // and the wanted item is its walk target.
        assert_eq!(allay::inventory(&level.mobs[1]).map(|s| s.count), None);
        assert_eq!(level.dropped[0].id, 12);
        assert_eq!(level.dropped[0].stack.count, 7);
        assert_eq!(level.mobs[1].extra.point, Some([10.2, 0.0, 0.0]));
    }

    #[test]
    fn tick_pickup_callback_replacing_the_allay_stops_further_takes() {
        // The pickup callback replaces this id with a
        // non-allay (same held filter and pocket state) while
        // the nearest drop is being pocketed: the entry
        // species gate is re-decided per drop, so the farther
        // equal drop is left on the ground instead of being
        // pocketed by a mob `tick_allays` never entered for.
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        level
            .dropped
            .push(dropped_stack(12, "minecraft:stone", 7, 0.8));
        level.change_species_on_take = true;
        tick_allays(&mut level);
        assert_eq!(level.pocket(), Some(5));
        assert_eq!(level.take_counts, [5]);
        let left: Vec<(u32, u32)> = level
            .dropped
            .iter()
            .map(|e| (e.id, e.stack.count))
            .collect();
        assert_eq!(left, [(12, 7)]);
        assert_eq!(level.mobs[0].extra.point, None);
    }

    #[test]
    fn dead_or_discarded_allay_publishes_no_stay_target() {
        // Entry: a point an earlier tick left on a dead or
        // discarded allay is cleared, not synced out as a
        // stale `wanted_item`.
        for discard in [false, true] {
            let mut level = PartsLevel::new();
            level.mobs[0].extra.point = Some([10.0, 1.62, 0.0]);
            if discard {
                level.mobs[0].removed = true;
            } else {
                level.mobs[0].health = 0.0;
            }
            tick_allays(&mut level);
            assert_eq!(level.mobs[0].extra.point, None);
        }
        // Post-deliver: the spawn callback discards/kills
        // the allay while its last pocket item is thrown.
        // The stay publish re-decides the entry gates, so
        // neither the deposit point `deliver` published
        // before the callback nor a fresh stay target
        // survives on the corpse.
        for discard in [false, true] {
            let mut level = PartsLevel::new();
            level.mobs[0].extra.tame = true;
            // Eye 2.8 from the allay's eye: inside the
            // 3-block throw range, outside the 2-block
            // stay-close gate, so a live allay would keep
            // the deposit as its walk target here.
            level.player = Some((Vec3::new(2.5, 0.0, 0.0), [2.5, 1.62, 0.0]));
            level.set_pocket(1);
            level.discard_allay_on_spawn = discard;
            level.kill_allay_on_spawn = !discard;
            tick_allays(&mut level);
            assert_eq!(level.thrown.len(), 1);
            assert_eq!(level.pocket(), None);
            assert_eq!(level.mobs[0].extra.point, None);
        }
    }

    #[test]
    fn deliver_callback_setting_no_ai_clears_the_deposit_target() {
        // The spawn callback brain-suppresses the allay while
        // one of its two pocket items is thrown: the deposit
        // point `deliver` published before the callback must
        // not survive as a walk target (the pocket is still
        // non-empty, so the stay publish alone would not
        // overwrite it, and the movement consumer does not
        // re-check `no_ai`).
        let mut level = PartsLevel::new();
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(2.5, 0.0, 0.0), [2.5, 1.62, 0.0]));
        level.set_pocket(2);
        level.no_ai_allay_on_spawn = true;
        tick_allays(&mut level);
        assert_eq!(level.thrown.len(), 1);
        assert_eq!(level.pocket(), Some(1));
        assert_eq!(level.mobs[0].extra.point, None);
    }

    #[test]
    fn tick_pickup_callback_swapping_the_drop_stack_charges_no_other_stack() {
        // The pickup callback swaps the taken drop's stack
        // for a different one (same entity id) while the
        // stone is being pocketed: relocating by id alone
        // charged the swap, decrementing the dirt 7 -> 2 in
        // the stone's place. Only the same item with the
        // same components is charged, so the swapped stack
        // is left whole and the pocket keeps what it took.
        let mut level = PartsLevel::new();
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        level.swap_drop_stack_on_take = Some(10);
        tick_allays(&mut level);
        assert_eq!(level.pocket(), Some(5));
        assert_eq!(level.take_counts, [5]);
        let left: Vec<(u32, &str, u32)> = level
            .dropped
            .iter()
            .map(|e| (e.id, &*e.stack.item, e.stack.count))
            .collect();
        assert_eq!(left, [(10, "minecraft:dirt", 7)]);
    }

    #[test]
    fn stale_noteblock_liked_by_callback_is_not_the_stay_deposit() {
        // The spawn callback likes a stale note block (wrong
        // dimension, ttl already expired) while the last
        // pocket item is thrown to the liked player: the stay
        // publish re-validates it, so the phantom block is
        // cleared and the stay target falls back to the
        // liked player's eyes instead of the block.
        let mut level = PartsLevel::new();
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(2.5, 0.0, 0.0), [2.5, 1.62, 0.0]));
        level.set_pocket(1);
        level.stale_noteblock_on_spawn = true;
        tick_allays(&mut level);
        // `deliver` had no liked block to validate at
        // entry; the one ask is the stay publish
        // re-validating after the spawn callback, which
        // the validated-fast-path must not skip.
        assert_eq!(level.note_block_calls.get(), 1);
        assert_eq!(level.thrown.len(), 1);
        assert_eq!(level.pocket(), None);
        assert!(level.mobs[0]
            .extra
            .allay
            .as_ref()
            .unwrap()
            .noteblock
            .is_none());
        assert_eq!(level.mobs[0].extra.point, Some([2.5, 1.62, 0.0]));
        // A corrupt liked position at the i32 edge, with the
        // allay one block the other side: the closeness
        // check must clear it as far away, not overflow the
        // i32 subtraction (debug panic / release wrap read
        // as close enough and kept the phantom deposit).
        let mut level = PartsLevel::new();
        level.mobs[0].position = Vec3::new(-1.0, 0.0, 0.0);
        level.mobs[0].extra.ints[2] = 600;
        level.mobs[0].extra.allay.as_deref_mut().unwrap().noteblock =
            Some(allay::GlobalPos {
                dimension: "minecraft:overworld",
                pos: [i32::MAX, 0, 0],
            });
        level.note_block = true;
        deliver(&mut level, 0);
        assert!(level.thrown.is_empty());
        assert!(level.mobs[0]
            .extra
            .allay
            .as_ref()
            .unwrap()
            .noteblock
            .is_none());
    }

    #[test]
    fn non_finite_allay_position_keeps_liked_noteblock() {
        // A corrupt (NaN/infinite) allay position must not
        // clear a live liked note block: the closeness check
        // cast NaN to 0 / saturated infinity, read the block
        // as beyond the 1024 bound, and unliked it. No
        // deposit is published either (nothing thrown).
        for pos in [
            Vec3::new(f64::NAN, 64.0, 0.0),
            Vec3::new(f64::INFINITY, 64.0, 0.0),
            Vec3::new(10.0, f64::NEG_INFINITY, -3.0),
        ] {
            let mut level = PartsLevel::new();
            level.mobs[0].position = pos;
            level.mobs[0].extra.ints[2] = 600;
            level.mobs[0].extra.allay.as_deref_mut().unwrap().noteblock =
                Some(allay::GlobalPos {
                    dimension: "minecraft:overworld",
                    pos: [2000, 64, -3],
                });
            level.note_block = true;
            level.set_pocket(1);
            deliver(&mut level, 0);
            assert!(level.thrown.is_empty());
            assert_eq!(level.pocket(), Some(1));
            assert_eq!(level.mobs[0].extra.point, None);
            assert!(level.mobs[0]
                .extra
                .allay
                .as_ref()
                .unwrap()
                .noteblock
                .is_some());
        }
    }

    #[test]
    fn huge_finite_allay_position_clears_far_noteblock_without_overflow() {
        // A finite but huge corrupt position saturates the
        // closeness check's `as i64` cast to `i64::MAX`/`MIN`;
        // the plain subtraction from the liked position then
        // overflowed (debug panic / release wrap) instead of
        // reading as simply far away and clearing the like.
        for (pos, liked) in [
            (Vec3::new(1e30, 64.0, 0.0), [-2000, 64, -3]),
            (Vec3::new(-1e30, 64.0, 0.0), [2000, 64, -3]),
            (Vec3::new(0.0, 1e30, 0.0), [0, -2000, -3]),
        ] {
            let mut level = PartsLevel::new();
            level.mobs[0].position = pos;
            level.mobs[0].extra.ints[2] = 600;
            level.mobs[0].extra.allay.as_deref_mut().unwrap().noteblock =
                Some(allay::GlobalPos {
                    dimension: "minecraft:overworld",
                    pos: liked,
                });
            level.note_block = true;
            level.set_pocket(1);
            deliver(&mut level, 0);
            assert!(level.thrown.is_empty());
            assert_eq!(level.pocket(), Some(1));
            assert_eq!(level.mobs[0].extra.point, None);
            assert!(level.mobs[0]
                .extra
                .allay
                .as_ref()
                .unwrap()
                .noteblock
                .is_none());
        }
    }

    #[test]
    fn huge_finite_liked_eye_is_no_deposit() {
        // Feet in range but a corrupt finite eye (1e30):
        // `finite_deposit` only rejects NaN/infinity, so the
        // eye was published as the walk target and the allay
        // set off for a point 1e30 blocks away, on both the
        // deliver path (pocket non-empty, throw out of
        // range) and the stay-close path (pocket empty).
        // The liked note block already has a 1024-block
        // closeness bound; the liked player's eye deposit
        // (legitimately within ~66 blocks, feet being within
        // 64) is held to the same bound.
        let mut level = PartsLevel::new();
        level.mobs[0].extra.tame = true;
        level.player = Some((Vec3::new(1.0, 0.0, 0.0), [1e30, 1.62, 0.0]));
        assert_eq!(liked_player(&level, 0), None);
        level.set_pocket(3);
        deliver(&mut level, 0);
        assert!(level.thrown.is_empty());
        assert_eq!(level.pocket(), Some(3));
        assert_eq!(level.mobs[0].extra.point, None);
        // Empty pocket: no stay-close target either.
        level.mobs[0].extra.allay.as_deref_mut().unwrap().inventory = None;
        tick_allays(&mut level);
        assert_eq!(level.mobs[0].extra.point, None);
        // A sane eye for the same feet is still the deposit.
        level.player = Some((Vec3::new(1.0, 0.0, 0.0), [1.0, 1.62, 0.0]));
        assert_eq!(
            liked_player(&level, 0),
            Some(Vec3::new(1.0, 1.62, 0.0))
        );
    }

    #[test]
    fn tick_heals_a_missing_allay_state_and_fetches_again() {
        // No allay state at all (cleared by a callback, or
        // this mob became an allay after construction, when
        // `Mob::new` would have created it): `room` read 0
        // forever, so the held filter never fetched or even
        // sought a wanted drop again. The tick recreates the
        // empty state, and the in-reach equal drop is
        // pocketed this tick.
        let mut level = PartsLevel::new();
        level.mobs[0].extra.allay = None;
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        tick_allays(&mut level);
        assert_eq!(level.pocket(), Some(5));
        assert!(level.dropped.is_empty());
        assert_eq!(level.take_counts, [5]);
        assert_eq!(level.mobs[0].extra.point, None);
    }

    #[test]
    fn relocate_mob_trusts_only_a_still_valid_hint() {
        // The tick pass relocates every snapshot id through
        // its original index instead of rescanning the mob
        // list from the start (O(mobs²) a tick over every
        // mob, allay or not). The hint is only a shortcut:
        // after a callback removes an earlier mob the slot
        // holds a different id and the full scan must find
        // the shifted mob, and a removed mob or an
        // out-of-range hint finds nobody instead of
        // panicking or ticking whoever took the slot.
        let mut mobs: Vec<Mob> = [10, 20, 30]
            .into_iter()
            .map(|id| Mob::new(id, test_mob_type(), Vec3::ZERO, 0.0))
            .collect();
        // Nothing moved: each hint still holds its mob.
        assert_eq!(relocate_mob(&mobs, 0, 10), Some(0));
        assert_eq!(relocate_mob(&mobs, 2, 30), Some(2));
        // A callback removed the first mob: id 30 shifted
        // from index 2 to 1, so its stale hint (now past
        // the end) and a hint naming the wrong slot both
        // fall back to the scan.
        mobs.remove(0);
        assert_eq!(relocate_mob(&mobs, 2, 30), Some(1));
        assert_eq!(relocate_mob(&mobs, 0, 30), Some(1));
        // The removed mob is gone, whoever sits at its hint.
        assert_eq!(relocate_mob(&mobs, 0, 10), None);
        assert_eq!(relocate_mob(&mobs, 99, 10), None);
        // The dropped list relocates the same way: a valid
        // scanned hint, a stale one after a discard shifted
        // the rest, and a gone drop.
        let drops = [
            dropped_stack(10, "minecraft:stone", 1, 0.0),
            dropped_stack(20, "minecraft:stone", 1, 0.0),
        ];
        assert_eq!(relocate_by_id(&drops, 1, 20, |e| e.id), Some(1));
        assert_eq!(relocate_by_id(&drops, 0, 20, |e| e.id), Some(1));
        assert_eq!(relocate_by_id(&drops, 0, 99, |e| e.id), None);
    }

    #[test]
    fn publish_stay_point_hint_never_publishes_on_the_wrong_mob() {
        // The stay publish relocates hint-first instead of
        // scanning the mob list from the start per allay per
        // tick. The hint is only a shortcut: a stale hint
        // (a deliver callback shifted the list, so the slot
        // holds another mob) must fall back to the id scan
        // and publish on the allay itself, never on whoever
        // sits at the hint, and a gone allay publishes
        // nowhere.
        let mut level = PartsLevel::new();
        level
            .mobs
            .push(Mob::new(2, test_mob_type(), Vec3::ZERO, 0.0));
        level.mobs[1].extra.tame = true;
        level.player = Some((Vec3::new(10.0, 0.0, 0.0), [10.0, 1.62, 0.0]));
        // Stale hint naming mob 1's slot for allay 2.
        publish_stay_point(&mut level, 0, 2, false);
        assert_eq!(level.mobs[0].extra.point, None);
        assert_eq!(level.mobs[1].extra.point, Some([10.0, 1.62, 0.0]));
        // Valid hint, same publish; gone id, no publish.
        level.mobs[1].extra.point = None;
        publish_stay_point(&mut level, 1, 2, false);
        assert_eq!(level.mobs[1].extra.point, Some([10.0, 1.62, 0.0]));
        level.mobs[1].extra.point = None;
        publish_stay_point(&mut level, 1, 99, false);
        assert_eq!(level.mobs[0].extra.point, None);
        assert_eq!(level.mobs[1].extra.point, None);
    }

    #[test]
    fn tick_snapshots_only_allays_present_at_entry() {
        // The snapshot is the allays at entry (with their
        // entry indices as relocation hints), not every mob
        // in the level: a fox a pickup callback turns into
        // an allay mid-pass must not tick until the next
        // pass — its fresh pickup pause and walk target
        // survive this one untouched — while the allay that
        // was present still fetches as before.
        let mut level = PartsLevel::new();
        let mut fox_kind = (*test_mob_type()).clone();
        fox_kind.species = Species::Fox;
        level.mobs.push(Mob::new(
            2,
            Arc::new(fox_kind),
            Vec3::new(5.0, 0.0, 0.0),
            0.0,
        ));
        level.ticked.insert(2);
        level.mobs[0]
            .extra
            .set_main_hand_stack(Some(ItemStack::new("minecraft:stone", 1)));
        level
            .dropped
            .push(dropped_stack(10, "minecraft:stone", 5, 0.2));
        level.make_second_allay_on_take = true;
        tick_allays(&mut level);
        // The entry allay took the drop (so the callback
        // really ran and made the second mob an allay)...
        assert_eq!(level.pocket(), Some(5));
        assert_eq!(level.mobs[1].species(), Species::Allay);
        // ...but the new allay was not in the entry
        // snapshot: no cooldown countdown, no cleared
        // walk target this pass.
        assert_eq!(
            level.mobs[1].extra.allay.as_ref().unwrap().pickup_cooldown,
            Some(2)
        );
        assert_eq!(level.mobs[1].extra.point, Some([9.0, 9.0, 9.0]));
        // Next pass it is an entry allay and ticks: the
        // pause counts down and the stale target clears.
        tick_allays(&mut level);
        assert_eq!(
            level.mobs[1].extra.allay.as_ref().unwrap().pickup_cooldown,
            Some(1)
        );
        assert_eq!(level.mobs[1].extra.point, None);
    }
}
