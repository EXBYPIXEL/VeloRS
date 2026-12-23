//! Where the level's dropped items lie, in 8-block cells, for the passes that
//! test each mob's reach against every item (`Mob.aiStep`'s looting, the
//! foxes' and dolphins' item searches). A reach that meets no cell holding an
//! item meets no item, so its scan, which would find nothing, is skipped; a
//! reach near an item scans as before, in the same order, with the same tests,
//! jumping over the items of the cells it doesn't meet (`ItemScan`).
//!
//! Bedrock status (live in code, not phone-proven): the Bedrock
//! production item-search path runs on this body. Per tick step,
//! `entities::mob_loot_pickup` calls `horizon_mob_loot_tick`, which
//! builds a `BedrockHorizonLevel` carrying an `ItemAreas` (lent out
//! through `MobParts::item_areas`) and runs the copied Horizon
//! passes over it: `foxes::tick_foxes` gates fox pickup and item
//! search on `ItemAreas::may_meet`, `mob_looting::tick_mob_looting`
//! walks `ItemAreas::scan` for canPickUpLoot equips, and
//! `villagers::villager_pickups` scans through it for villager
//! pickup and (when `ItemAreas::worthwhile`) item sensing. Each
//! pass calls `ItemAreas::invalidate` first, so the grid is
//! rebuilt from the items as they lie that tick, and its answers
//! decide which dropped items those passes test and take — the
//! output effect. No local Bedrock duplicate of this grid exists in
//! `src/`; the looting fallback duplicates were deleted with the
//! bridge becoming the single owner. `foxes::tick_dolphins`
//! also runs in that pass over this grid (dolphin pickup +
//! item search). Remaining limits are outside this file:
//! build/test/supervisor confirmation plus EXBY's phone test
//! are still owed before this counts as PASS.
//!
//! Visibility: only `ItemAreas` itself stays `pub` — the root
//! crate names it as a field type (`src/entities.rs`
//! `BedrockHorizonLevel`, lent via `MobParts::item_areas`) and
//! constructs it via `Default`, calling no method on it. Every
//! method (`worthwhile`/`may_meet`/`scan`/`invalidate`) and
//! `ItemScan` with `is_empty`/`next_from`/`removed` have
//! production callers only inside this crate (`foxes`,
//! `mob_looting`, `villagers`; grep of `src/` + `crates/`), so
//! they are `pub(crate)`, compile-enforcing that boundary.
//! In-crate test holders (`allays`, `mob_level`, `villager_level`)
//! need no wider visibility; no other `pub` item remains in this
//! file, and no second dropped-item grid duplicates this one.
use horizon_client::{entities::ItemEntity, fast_hash::FxHashMap, join_seq::JoinSeq};
use horizon_core::geometry::{Aabb, Vec3};

/// Cells of 8 blocks on each axis.
const SHIFT: i32 = 3;

#[derive(Default)]
pub struct ItemAreas {
    /// The items in each cell, by index, in the list's order, each
    /// list stamped with the build generation that filed it. A
    /// rebuild stamps the cells it files with the new generation
    /// and leaves the rest stale in the table — their lists keep
    /// their allocations for a later return — instead of clearing
    /// every list and retaining away the empties: those were two
    /// walks of every bucket in the table on every rebuild, and
    /// each pass invalidates and rebuilds, several times a tick,
    /// mostly refiling the same items into the same cells. A
    /// stale stamp reads as no cell at all, and the table is
    /// retained back to the live cells only once the stale ones
    /// pass a small fraction of them, so that walk is charged to
    /// the stale cells it removes and a wide reach's walk of the
    /// keys stays close to the live count.
    cells: FxHashMap<[i32; 3], (u32, Vec<u32>)>,
    /// The generation of the last build; never 0 once built, so a
    /// fresh entry's default stamp is always stale.
    generation: u32,
    /// How many cells the last build filed (the live cells; the
    /// table may also hold stale ones).
    live_cells: usize,
    /// What the cells were built from: the list's length, the last entity id
    /// the game handed out and the next join number. An item spawned or
    /// removed since changes one of them, and the cells are built again.
    /// Moves and reorders change none of them, so they are the caller's
    /// to announce with `invalidate` — every pass does so at its start,
    /// items move between passes, and inside a pass the list only
    /// spawns and removes. Checking every item's cell against a build
    /// record on each query instead would cost O(items) per mob,
    /// fox and villager asking, which is the full scan this grid
    /// exists to skip.
    built: Option<(usize, u32, u64)>,
}

impl ItemAreas {
    /// Build the grid for villager item sensors only when many due sensors
    /// would otherwise repeatedly scan a large, spatially spread item list.
    /// Sampling a few 32-block bands avoids overhead for crowded piles.
    /// The band is three-dimensional: a sensor reaches about 32 blocks
    /// vertically as well as sideways, so items spread up one column
    /// (a shaft or tower of drops) are as skippable by the grid as
    /// items spread across the ground, and counting only x/z columns
    /// left every due sensor full-scanning such a list.
    pub(crate) fn worthwhile(items: &[ItemEntity], queries: usize) -> bool {
        if items.len() < 2048 || queries < 32 {
            return false;
        }
        // Scatter the 32 samples by a fixed hash of their ordinal
        // (splitmix64) instead of stepping by a constant stride: a
        // stride aliases with any list laid out with that period —
        // e.g. every stride-th item dropped in one pile while the
        // rest lie spread over the world — and then every sample
        // lands in the pile's band, the grid is never built, and
        // each due sensor full-scans the whole list. The hash keeps
        // the same sample count and threshold, deterministically,
        // without a period for the layout to alias against.
        // At most nine bands are kept before returning, so a
        // fixed array and a linear `contains` replace a `HashSet`
        // allocation (and its hashing) on every call.
        let mut bands = [(0, 0, 0); 9];
        let mut found = 0;
        for k in 0..32u64 {
            let mut h = k.wrapping_add(items.len() as u64);
            h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            h ^= h >> 31;
            let p = items[(h % items.len() as u64) as usize].position;
            if p.is_finite() {
                let band = (cell(p.x) >> 2, cell(p.y) >> 2, cell(p.z) >> 2);
                if !bands[..found].contains(&band) {
                    bands[found] = band;
                    found += 1;
                    if found >= 9 {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Whether an item of `items` may meet `area`: false only when none can.
    pub(crate) fn may_meet(&mut self, items: &[ItemEntity], next_entity: u32, area: Aabb) -> bool {
        self.build(items, next_entity);
        if self.live_cells == 0 {
            return false;
        }
        let Some((from, to)) = cell_span(area) else {
            return true;
        };
        let generation = self.generation;
        if walk_cells(span(from, to), self.cells.len()) {
            return self.cells.iter().any(|(c, (stamp, _))| {
                *stamp == generation && (0..3).all(|a| (from[a]..=to[a]).contains(&c[a]))
            });
        }
        (from[2]..=to[2]).any(|z| {
            (from[1]..=to[1]).any(|y| {
                (from[0]..=to[0]).any(|x| {
                    self.cells
                        .get(&[x, y, z])
                        .is_some_and(|(stamp, _)| *stamp == generation)
                })
            })
        })
    }

    /// A scan of `items` for `area`, which jumps over the items that can't
    /// meet it; empty when none can ([`Self::may_meet`] false).
    pub(crate) fn scan(&mut self, items: &[ItemEntity], next_entity: u32, area: Aabb) -> ItemScan {
        let all = ItemScan {
            near: None,
            passed: 0,
            asked: 0,
            len: items.len(),
            gone: Vec::new(),
            near_left: 0,
        };
        // One walk of the cells, not two: gating on `may_meet`
        // first walked the same span (or the same built cells)
        // that collecting `near` walks again below, doubling the
        // hash lookups of every looting/villager scan — the
        // villager sensor span is ~9×5×9 cells, per due sensor.
        // The answers are the gate's: no items or no cell met is
        // the empty scan `may_meet` false gave, and a non-finite
        // area over items is the full scan it gave.
        self.build(items, next_entity);
        if self.live_cells == 0 {
            return ItemScan {
                near: Some(Vec::new()),
                ..all
            };
        }
        let Some((from, to)) = cell_span(area) else {
            return all;
        };
        let generation = self.generation;
        let mut near = Vec::new();
        // Each cell's list is ascending (filed in list order), so
        // the concatenation is already in list order exactly when
        // every met cell's first index lies past the previous met
        // cell's last — always true for a single met cell (a pile
        // in one cell, the common small reach) and often for
        // several. Sorting anyway paid a full `sort_unstable` of
        // an ordered list on every such scan; track the boundary
        // per met cell instead and sort only a concatenation that
        // actually came out of order. Collecting also stops at a
        // majority: most items near anyway, the plain full scan
        // is cheaper than sorting and walking a near list of
        // nearly all of them, and tests the same items in the
        // same order, so the items a caller meets are unchanged.
        let total = items.len();
        let mut ordered = true;
        let mut last: Option<usize> = None;
        // `near` keeps the cells' own `u32` indices: widening each
        // one to `usize` as it was collected paid a per-item
        // convert-and-push on every scan (and doubled the list's
        // footprint and sort width), where `extend_from_slice`
        // copies a cell's run whole and `next_from` widens only
        // the one candidate it is about to hand out.
        let mut collect = |near: &mut Vec<u32>, list: &[u32]| -> bool {
            // The majority check comes before extending: the list
            // that crosses it is usually the dense pile itself, and
            // extending first allocated and copied that whole pile
            // into a near list the full-scan fallback then threw
            // away, on every scan of a reach over it.
            if (near.len() + list.len()) * 2 > total {
                return true;
            }
            if let (Some(&first), Some(prev)) = (list.first(), last) {
                if first as usize <= prev {
                    ordered = false;
                }
            }
            if let Some(&tail) = list.last() {
                last = Some(tail as usize);
            }
            near.extend_from_slice(list);
            false
        };
        if walk_cells(span(from, to), self.cells.len()) {
            // The reach spans enough cells that probing each one
            // costs more than walking the table (a villager's
            // 65×32×65 sensor spans ~405 cells over a few thousand
            // built ones): giving up and full-scanning every item
            // for every due sensor would waste the grid, so walk
            // the built cells instead and keep those the reach meets.
            for (at, (stamp, list)) in &self.cells {
                if *stamp == generation && (0..3).all(|a| (from[a]..=to[a]).contains(&at[a])) {
                    // Already most of the list: the full scan is
                    // chosen whatever the remaining cells add, so
                    // collecting them only grows a list to discard.
                    if collect(&mut near, list) {
                        return all;
                    }
                }
            }
        } else {
            for z in from[2]..=to[2] {
                for y in from[1]..=to[1] {
                    for x in from[0]..=to[0] {
                        if let Some((stamp, list)) = self.cells.get(&[x, y, z]) {
                            if *stamp == generation && collect(&mut near, list) {
                                return all;
                            }
                        }
                    }
                }
            }
        }
        if !ordered {
            near.sort_unstable();
        }
        let near_left = near.len();
        ItemScan {
            near: Some(near),
            near_left,
            ..all
        }
    }

    /// Forget what the cells were built from, keeping their allocations: the
    /// next build re-files every item from its current position, as a fresh
    /// `ItemAreas` would. A retained instance (the level's, between ticks)
    /// calls this at each pass start, since items move (or the list is
    /// reordered) without changing the build key.
    pub(crate) fn invalidate(&mut self) {
        self.built = None;
    }

    fn build(&mut self, items: &[ItemEntity], next_entity: u32) {
        let key = (items.len(), next_entity, JoinSeq::upcoming().get());
        if self.built == Some(key) {
            return;
        }
        // Stamp this build with the next generation: cells it
        // files are cleared and restamped as they are filed, cells
        // it doesn't stay stale in the table (see `cells`), so no
        // walk of the table's buckets precedes or follows the
        // filing. Wrapping past the last generation clears the
        // table instead, so no stale stamp can alias the new one;
        // that takes 2^32 rebuilds to reach, and the clear costs
        // one rebuild's filing.
        let generation = self.generation.wrapping_add(1);
        if generation == 0 {
            self.cells.clear();
            self.generation = 1;
        } else {
            self.generation = generation;
        }
        let generation = self.generation;
        let mut live_cells = 0;
        // File each consecutive run of items in one cell with a
        // single hash lookup, extending by its index range: a pile
        // dropped together lies consecutively in one cell, and
        // hashing that cell once per item made rebuilding over a
        // pile cost a hash and probe per drop. Runs append in
        // list order, so each cell's indices stay ascending even
        // when the list leaves a cell and later returns to it.
        // A run is continued by the cell's own bounds, not by
        // recomputing the item's cell: `cell_of` is a divide,
        // floor, cast and clamp per axis, paid for every item of
        // every rebuild (several passes a tick) even when the
        // whole list is one pile lying in one cell, while six
        // comparisons against the run cell's `[lo, hi)` box
        // answer the same question. The bounds are exact — a
        // cell index is at most 2^28 in magnitude, so `cell * 8`
        // and `+ 8` are exact in `f64`, and a finite position
        // inside the box floors to that cell on every axis
        // (`-0.0` included: it compares equal to the `0.0` low
        // edge of cell 0). What falls outside the box takes the
        // old path unchanged, so a position past the clamped
        // edge cell still continues an edge run by equality
        // below, and a non-finite position, which meets no
        // bounds comparison, still breaks the run.
        let size = (1 << SHIFT) as f64;
        let mut run: Option<([i32; 3], usize)> = None;
        let mut run_lo = [0.0; 3];
        let mut run_hi = [0.0; 3];
        for (i, e) in items.iter().enumerate() {
            let p = e.position;
            if run.is_some()
                && p.x >= run_lo[0]
                && p.x < run_hi[0]
                && p.y >= run_lo[1]
                && p.y < run_hi[1]
                && p.z >= run_lo[2]
                && p.z < run_hi[2]
            {
                continue;
            }
            // An item whose position isn't finite meets no area:
            // its bounds carry the NaN (every comparison false)
            // or sit at `[inf, inf]` on that axis, which no box
            // intersects either. Filing it anyway cast NaN to
            // cell 0 and infinity to the edge cell, so a reach
            // at the origin (or the edge) met a phantom pile —
            // `may_meet` true, the scan testing each such item,
            // and a majority pile forcing the plain full-scan
            // fallback on a reach that meets nothing. File it
            // nowhere; it only breaks the run around it.
            let at = p.is_finite().then(|| cell_of(p));
            if at.is_some() && run.is_some_and(|(cell, _)| Some(cell) == at) {
                continue;
            }
            if let Some((cell, start)) = run.take() {
                file_run(&mut self.cells, generation, cell, start..i, &mut live_cells);
            }
            run = at.map(|cell| {
                run_lo = cell.map(|c| f64::from(c) * size);
                run_hi = run_lo.map(|lo| lo + size);
                (cell, i)
            });
        }
        if let Some((cell, start)) = run {
            file_run(
                &mut self.cells,
                generation,
                cell,
                start..items.len(),
                &mut live_cells,
            );
        }
        self.live_cells = live_cells;
        // Stale cells are only retained away once they pass a
        // quarter of the live ones plus a small slack: retaining
        // on every rebuild walked every bucket to remove usually
        // nothing, while never retaining would let a level whose
        // drops wander the world grow the table (and every
        // wide-reach walk of its keys) without bound. Past the
        // slack the walk removes a stale cell for every few live
        // ones it passes, so its cost is charged to cells filed
        // since the last retain.
        if self.cells.len()
            > live_cells
                .saturating_add(live_cells / 4)
                .saturating_add(16)
        {
            self.cells.retain(|_, (stamp, _)| *stamp == generation);
        }
        // A spike of drops spread over many cells grows the table,
        // and a hash table never gives that capacity back on its
        // own: once the spike clears, the bucket array stayed
        // allocated for the level's life, and the retain above,
        // when it does run, walks all of it to file a handful of
        // items. Hand it back once it dwarfs the live cells;
        // regrowing if the spike returns is the same order as
        // filing its items, and the ratio keeps ordinary
        // fluctuation from shrinking and regrowing in turn.
        if self.cells.capacity() > 4096 && self.cells.capacity() > live_cells.saturating_mul(16) {
            self.cells.shrink_to_fit();
        }
        self.built = Some(key);
    }
}

/// File one run of consecutive items into `cell` under
/// `generation`: the first run a build files into a cell clears
/// and restamps its list (keeping the allocation a stale list
/// left), later runs of the same build append, so the cell's
/// indices stay in list order. `live_cells` counts each cell
/// once, on that first run.
fn file_run(
    cells: &mut FxHashMap<[i32; 3], (u32, Vec<u32>)>,
    generation: u32,
    cell: [i32; 3],
    run: std::ops::Range<usize>,
    live_cells: &mut usize,
) {
    let (stamp, list) = cells.entry(cell).or_default();
    if *stamp != generation {
        *stamp = generation;
        list.clear();
        *live_cells += 1;
    }
    list.extend(run.map(|j| j as u32));
}

/// One reach's walk over the items, in the list's order: [`Self::next_from`] gives
/// the next index to test, past the items that lie in cells the reach doesn't
/// meet. Told of each item the walk removes, it keeps up; if the list changes
/// any other way (an item joins), the walk tests every item from there on.
pub(crate) struct ItemScan {
    /// The items in the cells the reach meets, by the index each had
    /// when the scan began; `None`: every item. The indices are not
    /// rewritten as the walk removes items — `gone` translates them.
    near: Option<Vec<u32>>,
    /// The first of `near` not yet passed.
    passed: usize,
    /// The `j` of the last `next_from` call: a smaller `j` next time
    /// rewinds the walk, so `passed` starts over (see there).
    asked: usize,
    /// The list's length as the walk knows it.
    len: usize,
    /// The original indices of the items the walk has removed, sorted.
    /// An item's current index is its original index less the number
    /// of `gone` entries below it.
    gone: Vec<usize>,
    /// How many of `near` have not been removed.
    near_left: usize,
}

impl ItemScan {
    /// Whether no item can meet the reach.
    pub(crate) fn is_empty(&self) -> bool {
        self.near.is_some() && self.near_left == 0
    }
    /// The first index from `j` the walk must test (`len` or more: done).
    pub(crate) fn next_from(&mut self, j: usize, len: usize) -> usize {
        if len != self.len {
            // The list changed some other way (an item joined): test
            // every item from here on, and track the real length so a
            // later `removed` of a joined item counts down from it
            // instead of underflowing the length the walk started with.
            self.near = None;
            self.len = len;
        }
        if self.near.is_none() {
            return j;
        }
        if j < self.asked {
            // The walk rewound: items `passed` skipped for lying
            // before the earlier, larger `j` may lie at or after
            // this one, so they must be considered again instead
            // of staying skipped for the rest of the walk.
            // (`gone` still skips the removed ones.)
            self.passed = 0;
        }
        self.asked = j;
        // A `j` far past the next near item — a walk starting or
        // resuming deep in the list, or rewound and then asked far
        // ahead again — made the loop below step over every near
        // item before it one by one, each with its own `gone`
        // search: O(near) per such ask over a large pile, repeated
        // on every rewind-and-jump. Gallop over that stretch
        // instead (see `skip_far`); a `j` within a short step of
        // the next near item, the sequential walk's case, never
        // takes it and pays one comparison.
        if let Some(&orig) = self.near.as_ref().and_then(|near| near.get(self.passed)) {
            if (orig as usize).saturating_add(64) < j {
                self.skip_far(j);
            }
        }
        loop {
            let Some(&orig) = self.near.as_ref().and_then(|near| near.get(self.passed))
            else {
                return len.max(j);
            };
            let orig = orig as usize;
            // One search answers both whether this item was removed
            // and where it sits now, after the removals before it;
            // searching `gone` twice per near item doubled that
            // cost on every walk that removes as it goes.
            let gone_before = self.gone.partition_point(|&g| g < orig);
            if self.gone.get(gone_before) == Some(&orig) {
                self.passed += 1;
                continue;
            }
            let at = orig - gone_before;
            if at < j {
                self.passed += 1;
                continue;
            }
            return at;
        }
    }
    /// Advance `passed` to the first near item sitting at or after
    /// `j`, galloping: probes at doubling offsets bracket it, then
    /// a binary search inside the bracket lands on it, so skipping
    /// `k` near items costs O(log k) `gone` searches, not `k`. The
    /// caller guarantees the near item at `passed` sits before `j`
    /// (its original index is more than 64 below `j`, and removals
    /// only move an item down). An item's current index never
    /// decreases as the original index rises — between two
    /// originals the removals below can rise by at most their
    /// distance — so "sits before `j`" is a monotone predicate over
    /// `near` and both searches are sound. Landing on a removed
    /// item is fine: the caller's loop steps over it as before.
    #[cold]
    fn skip_far(&mut self, j: usize) {
        let near = self.near.as_ref().expect("near scan");
        let at_of = |orig: u32| {
            let orig = orig as usize;
            orig - self.gone.partition_point(|&g| g < orig)
        };
        // `lo` sits before `j`; probe `lo + step` with `step`
        // doubling until the probe sits at or after `j` or runs
        // off the end, bracketing the landing spot in `(lo, hi]`.
        let mut lo = self.passed;
        let mut step = 1usize;
        while step < near.len() - lo && at_of(near[lo + step]) < j {
            lo += step;
            step = step.saturating_mul(2);
        }
        let hi = near.len().min(lo.saturating_add(step));
        self.passed = lo + 1 + near[lo + 1..hi].partition_point(|&orig| at_of(orig) < j);
    }
    /// The walk removed item `j`: the items after it moved down one.
    pub(crate) fn removed(&mut self, j: usize) {
        // Saturating: a walk that also removes items which joined
        // after it began can remove more than it started with.
        self.len = self.len.saturating_sub(1);
        let Some(near) = &self.near else {
            return;
        };
        // Record the removed item's original index in `gone`
        // instead of decrementing every `near` entry past `j`:
        // that tail rewrite made a walk removing many items from
        // a large near list (a villager/looting pass over a pile)
        // quadratic in the list length. The item now at `j` is
        // the one whose original index less the removals below
        // it is `j`, so with `c` removals below it its original
        // index is `j + c`, and `c` is the first count whose
        // next removal lies past `j + c`. `gone[c] - c` never
        // decreases (`gone` strictly rises), so that count is a
        // binary search. Iterating to the fixed point instead
        // (`orig = j + removals at or below orig`, repeated)
        // advanced one step per removal in a consecutive run —
        // a walk taking a whole pile stack by stack at the same
        // `j` paid a binary search per already-removed stack,
        // quadratic again. Recording the item also drops it
        // from the walk, where merely shifting the rest down
        // re-tested whatever shifted into `j` even when that
        // item lies in a cell the reach doesn't meet.
        let (mut lo, mut hi) = (0, self.gone.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.gone[mid] <= j + mid {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let orig = j + lo;
        if u32::try_from(orig).is_ok_and(|orig| near.binary_search(&orig).is_ok()) {
            self.near_left = self.near_left.saturating_sub(1);
        }
        // `lo` removals lie below `orig` and the next (if any)
        // lies past it, so `lo` is also its insertion point.
        self.gone.insert(lo, orig);
    }
}

/// The cells an item meeting `area` may lie in: an item's box spans its width
/// sideways and upwards from its position, and a margin of a whole width
/// keeps rounding on the safe side. `None` for an area that isn't finite.
fn cell_span(area: Aabb) -> Option<([i32; 3], [i32; 3])> {
    let (lo, hi) = (area.min_position(), area.max_position());
    if !lo.is_finite() || !hi.is_finite() {
        return None;
    }
    let m = ItemEntity::WIDTH;
    let from = [cell(lo.x - m), cell(lo.y - 2.0 * m), cell(lo.z - m)];
    let to = [cell(hi.x + m), cell(hi.y + m), cell(hi.z + m)];
    Some((from, to))
}

/// Whether meeting a reach is cheaper by walking the cell table
/// than by probing every cell of its span: a probe hashes the
/// cell and chases a bucket, a walk step is a stamp and range
/// check on the next sequential entry, and a standalone harness
/// over this table's key/value shape measured a probe at roughly
/// 12–25× a walk step (span 405: ~125–290ns per probe against
/// ~9–16ns per entry; span 8 alike). Comparing the span against
/// the entry count alone therefore kept probing long past the
/// crossover — a villager sensor's ~405 probes over a few
/// thousand built cells, per due sensor — so the span is scaled
/// by a factor inside the measured ratio. Entries, not live
/// cells: the walk pays for the stale entries too. Both routes
/// meet exactly the same cells, so only the cost changes.
fn walk_cells(span_cells: i64, entries: usize) -> bool {
    span_cells.saturating_mul(16) > entries as i64
}

fn span(from: [i32; 3], to: [i32; 3]) -> i64 {
    // Saturating: a huge finite area spans more cells than `i64`
    // holds, and callers only compare against the built cell count,
    // so saturation keeps that comparison (and the full-scan
    // fallback it selects) correct instead of overflowing.
    (0..3)
        .map(|a| i64::from(to[a]) - i64::from(from[a]) + 1)
        .fold(1i64, i64::saturating_mul)
}

fn cell(v: f64) -> i32 {
    // Divide first, then clamp: `(v.floor() as i32) >> SHIFT`
    // saturated at 2^31 before shifting, so past that a larger
    // coordinate filed under a *smaller* cell than one below it —
    // an area spanning the boundary got `from > to`, its span
    // looped over nothing, and an item meeting it was skipped.
    // Clamping the divided value keeps `cell` monotonic (in-range
    // values are unchanged) and files everything beyond the edge
    // in the edge cell, where a reach there still meets it.
    ((v / (1 << SHIFT) as f64).floor() as i64)
        .clamp(-(1 << (31 - SHIFT)), (1 << (31 - SHIFT)) - 1) as i32
}

fn cell_of(p: Vec3) -> [i32; 3] {
    [cell(p.x), cell(p.y), cell(p.z)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::geometry::Vec3;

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
            stack: horizon_client::items::ItemStack::new("minecraft:egg", 1),
            thrower: None,
            target: None,
            position: p,
            previous: p,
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

    /// Whether some item's own box meets `area`, as the scans test it.
    fn scan_meets(items: &[ItemEntity], area: Aabb) -> bool {
        items.iter().any(|e| area.intersects(e.bounds()))
    }

    #[test]
    fn a_reach_that_meets_an_item_is_never_skipped() {
        // Items just inside and just outside reach of a box, across cell
        // edges and on both sides of zero.
        let mut items = Vec::new();
        for &x in &[-16.13, -8.0, -7.9, -0.125, 0.0, 7.87, 8.0, 15.99] {
            for &y in &[-64.0, -1.0, 0.0, 7.75, 64.3] {
                items.push(item_at(x, y, x * 0.5));
            }
        }
        let mut cells = ItemAreas::default();
        for &x in &[-17.0, -9.0, -8.3, -1.0, -0.4, 0.2, 7.0, 7.9, 8.2, 15.0] {
            for &y in &[-65.0, -2.0, -0.3, 6.9, 7.6, 63.0] {
                for &w in &[0.3, 1.3, 8.3] {
                    let area = Aabb::new(
                        Vec3::new(x - w, y, x * 0.5 - w),
                        Vec3::new(x + w, y + 1.95, x * 0.5 + w),
                    );
                    if scan_meets(&items, area) {
                        assert!(cells.may_meet(&items, 1, area), "{area:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_reach_far_from_every_item_is_skipped() {
        let items = vec![item_at(100.5, 64.0, 100.5)];
        let mut cells = ItemAreas::default();
        let near = Aabb::new(Vec3::new(98.0, 63.0, 98.0), Vec3::new(101.0, 65.0, 101.0));
        let far = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(2.6, 65.0, 2.6));
        assert!(cells.may_meet(&items, 1, near));
        assert!(!cells.may_meet(&items, 1, far));
        assert!(!cells.may_meet(&[], 1, near));
        // The scan's own answers match the gate's: a far reach and
        // an empty list (even under a non-finite area, which over
        // items scans everything) are empty scans.
        assert!(cells.scan(&items, 1, far).is_empty());
        assert!(!cells.scan(&items, 1, near).is_empty());
        let unbounded = Aabb::new(
            Vec3::new(f64::NEG_INFINITY, 63.0, 0.0),
            Vec3::new(2.0, 65.0, 2.0),
        );
        assert!(cells.scan(&[], 1, unbounded).is_empty());
        assert!(!cells.scan(&items, 1, unbounded).is_empty());
    }

    /// The items a walk tests that meet `area`, by position: what the scans
    /// act on. `take` removes the item it names when the walk meets it.
    fn walk(items: &mut Vec<ItemEntity>, area: Aabb, take: Option<f64>) -> Vec<f64> {
        let mut cells = ItemAreas::default();
        let mut scan = cells.scan(items, 1, area);
        let (mut met, mut j) = (Vec::new(), 0);
        loop {
            j = scan.next_from(j, items.len());
            let Some(e) = items.get(j) else {
                break;
            };
            if !area.intersects(e.bounds()) {
                j += 1;
                continue;
            }
            met.push(e.position.x);
            if take == Some(e.position.x) {
                items.remove(j);
                scan.removed(j);
            } else {
                j += 1;
            }
        }
        met
    }

    #[test]
    fn a_wide_reach_over_dense_piles_still_jumps_the_far_pile() {
        // One item near, a dense pile far away: two built cells, but
        // the reach spans hundreds. Giving up on the grid here (the
        // old span check) full-scanned the whole pile for every due
        // villager sensor; the walk must jump straight past it.
        let mut items = vec![item_at(1.0, 64.0, 1.0)];
        items.extend((0..500).map(|_| item_at(1000.0, 64.0, 1000.0)));
        items.push(item_at(2.0, 64.0, 1.0));
        let area = Aabb::new(
            Vec3::new(-100.0, 63.0, -100.0),
            Vec3::new(100.0, 65.0, 100.0),
        );
        let mut cells = ItemAreas::default();
        let mut scan = cells.scan(&items, 1, area);
        assert_eq!(scan.next_from(0, items.len()), 0);
        // Past the first near item, the next tested is the last one,
        // not the 500 far-pile items in between.
        assert_eq!(scan.next_from(1, items.len()), items.len() - 1);
        assert_eq!(walk(&mut items.clone(), area, None), vec![1.0, 2.0]);

        // A reach covering most items keeps the plain full scan:
        // every index is tested, in order.
        let wide = Aabb::new(
            Vec3::new(-100.0, 63.0, -100.0),
            Vec3::new(2000.0, 65.0, 2000.0),
        );
        let mut scan = cells.scan(&items, 1, wide);
        assert_eq!(scan.next_from(1, items.len()), 1);
    }

    #[test]
    fn a_small_reach_over_a_dense_pile_keeps_the_plain_full_scan() {
        // Ten items spread over ten far cells, then a pile of 500 in
        // the reach's cells: the near list is nearly the whole
        // list. Sorting and walking it for every looting mob costs
        // more than the plain full scan (the fallback the
        // table-walking branch already had); the walk must test
        // from the first index and still meet only the pile.
        let mut items: Vec<_> = (0..10)
            .map(|i| item_at(100.0 + f64::from(i) * 100.0, 64.0, 100.0))
            .collect();
        items.extend((0..500).map(|_| item_at(1.0, 64.0, 1.0)));
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(3.0, 65.0, 2.0));
        let mut cells = ItemAreas::default();
        let mut scan = cells.scan(&items, 1, area);
        assert!(!scan.is_empty());
        assert_eq!(scan.next_from(0, items.len()), 0);
        assert_eq!(walk(&mut items.clone(), area, None).len(), 500);
    }

    #[test]
    fn runs_returning_to_a_cell_and_a_majority_pile_keep_walk_order() {
        // Consecutive runs that leave the reach's cell and return
        // to it are filed run by run; the walk must still meet the
        // near items in list order, jumping the far runs between.
        let mut items = Vec::new();
        for block in 0..4 {
            items.extend((0..25).map(|_| item_at(1.0, 64.0, 1.0)));
            items.extend((0..75).map(|_| item_at(100.0 + f64::from(block), 64.0, 100.0)));
        }
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(3.0, 65.0, 2.0));
        assert_eq!(walk(&mut items.clone(), area, None).len(), 100);
        let mut cells = ItemAreas::default();
        let mut scan = cells.scan(&items, 1, area);
        assert_eq!(scan.next_from(0, items.len()), 0);
        assert_eq!(scan.next_from(25, items.len()), 100);

        // A majority pile in the first met cell settles the plain
        // full scan before the remaining cells are collected: the
        // walk tests from the first (far) index and still meets
        // exactly the pile.
        let mut items: Vec<_> = (0..10).map(|_| item_at(100.0, 64.0, 100.0)).collect();
        items.extend((0..500).map(|_| item_at(1.0, 64.0, 1.0)));
        items.extend((0..10).map(|_| item_at(200.0, 64.0, 200.0)));
        let mut scan = cells.scan(&items, 1, area);
        assert_eq!(scan.next_from(0, items.len()), 0);
        assert_eq!(walk(&mut items.clone(), area, None).len(), 500);
    }

    #[test]
    fn a_walk_meets_what_a_full_scan_meets_in_the_same_order() {
        let mut items = Vec::new();
        for i in 0..60 {
            let x = -40.0 + f64::from(i) * 1.37;
            items.push(item_at(
                x,
                64.0 + f64::from(i % 3) * 0.6,
                (x * 0.7).sin() * 9.0,
            ));
        }
        for k in 0..40 {
            let x = -42.0 + f64::from(k) * 2.11;
            let area = Aabb::new(Vec3::new(x, 63.5, -10.0), Vec3::new(x + 3.3, 65.5, 10.0));
            let full: Vec<f64> = items
                .iter()
                .filter(|e| area.intersects(e.bounds()))
                .map(|e| e.position.x)
                .collect();
            assert_eq!(walk(&mut items.clone(), area, None), full, "{area:?}");
        }
    }

    #[test]
    fn a_walk_keeps_up_with_the_items_it_removes() {
        let xs = [1.0, 30.0, 1.5, 31.0, 2.0, 2.5];
        let mut items: Vec<ItemEntity> = xs.iter().map(|&x| item_at(x, 64.0, 1.0)).collect();
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(3.0, 65.0, 2.0));
        assert_eq!(walk(&mut items, area, Some(1.5)), vec![1.0, 1.5, 2.0, 2.5]);
        assert_eq!(items.len(), 5);
    }

    #[test]
    fn removing_far_and_already_passed_items_keeps_the_walk_aligned() {
        // Near items at indices 1, 3, 5; far items between them.
        // Removing a far item before them (binary-search miss) and
        // then an already-passed near item (hit before `passed`)
        // must shift the remaining near indices down exactly once.
        let xs = [30.0, 1.0, 31.0, 2.0, 32.0, 2.5];
        let mut items: Vec<ItemEntity> = xs.iter().map(|&x| item_at(x, 64.0, 1.0)).collect();
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(3.0, 65.0, 2.0));
        let mut cells = ItemAreas::default();
        let mut scan = cells.scan(&items, 1, area);
        assert_eq!(scan.next_from(0, items.len()), 1);
        items.remove(0);
        scan.removed(0);
        assert_eq!(scan.next_from(0, items.len()), 0);
        assert_eq!(scan.next_from(1, items.len()), 2);
        items.remove(0);
        scan.removed(0);
        assert_eq!(scan.next_from(0, items.len()), 1);
        assert_eq!(scan.next_from(2, items.len()), 3);
        assert_eq!(scan.next_from(4, items.len()), items.len());
    }

    #[test]
    fn a_rewound_walk_tests_the_near_items_it_had_passed() {
        // Near items at indices 1 and 3. Asking from past the first
        // must not lose it for a later ask from the start: the
        // first index from `j` is 1 again, even after the walk has
        // run to the end.
        let xs = [30.0, 1.0, 31.0, 2.0];
        let items: Vec<ItemEntity> = xs.iter().map(|&x| item_at(x, 64.0, 1.0)).collect();
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(3.0, 65.0, 2.0));
        let mut cells = ItemAreas::default();
        let mut scan = cells.scan(&items, 1, area);
        assert_eq!(scan.next_from(2, items.len()), 3);
        assert_eq!(scan.next_from(0, items.len()), 1);
        assert_eq!(scan.next_from(2, items.len()), 3);
        assert_eq!(scan.next_from(4, items.len()), items.len());
        assert_eq!(scan.next_from(0, items.len()), 1);
    }

    #[test]
    fn a_walk_jumping_far_and_rewinding_over_a_large_near_list_stays_exact() {
        // Near and far items interleaved, 6000 of each: the near
        // list is exactly half the items, so the walk stays
        // indexed. Asking far ahead, rewinding, and asking far
        // ahead again gallops over the near items before `j`
        // instead of stepping over each one; every landing —
        // including the gallop bracket boundaries at doubling
        // offsets and past the last near item — must be the first
        // near index at or after `j`, exactly as stepping gave.
        let mut items: Vec<ItemEntity> = (0..12_000)
            .map(|i| {
                if i % 2 == 0 {
                    item_at(1.0, 64.0, 1.0)
                } else {
                    item_at(100.0, 64.0, 100.0)
                }
            })
            .collect();
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(3.0, 65.0, 2.0));
        let mut cells = ItemAreas::default();
        let mut scan = cells.scan(&items, 1, area);
        for j in [130, 131, 132, 258, 514, 1026, 2050, 4098, 8194, 11_999] {
            // Rewind first, so each ask gallops from the start.
            assert_eq!(scan.next_from(0, items.len()), 0);
            let want = if j % 2 == 0 { j } else { j + 1 };
            let want = if want < items.len() { want } else { items.len() };
            assert_eq!(scan.next_from(j, items.len()), want, "jump to {j}");
        }
        assert_eq!(scan.next_from(12_000, items.len()), items.len());
        assert_eq!(scan.next_from(0, items.len()), 0);

        // Removals before and inside the galloped stretch shift
        // the landing down by exactly the removals below it: take
        // the near item at 0 and a far one, then jump and rewind.
        items.remove(0);
        scan.removed(0);
        items.remove(0);
        scan.removed(0);
        assert_eq!(scan.next_from(0, items.len()), 0);
        assert_eq!(scan.next_from(8192, items.len()), 8192);
        assert_eq!(scan.next_from(8193, items.len()), 8194);
        assert_eq!(scan.next_from(0, items.len()), 0);
        assert_eq!(scan.next_from(items.len(), items.len()), items.len());
        assert!(!scan.is_empty());
    }

    #[test]
    fn a_walk_removing_every_near_item_meets_each_once() {
        // Near and far items interleaved; the walk takes every near
        // one. Each removal is recorded, not rewritten into the
        // remaining near indices, so the walk must still meet the
        // near items in order, skip the far ones, and end empty.
        let mut items: Vec<ItemEntity> = (0..40)
            .map(|i| {
                if i % 2 == 0 {
                    item_at(1.0 + f64::from(i) * 0.01, 64.0, 1.0)
                } else {
                    item_at(100.0 + f64::from(i), 64.0, 100.0)
                }
            })
            .collect();
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(3.0, 65.0, 2.0));
        let mut cells = ItemAreas::default();
        let mut scan = cells.scan(&items, 1, area);
        assert!(!scan.is_empty());
        let mut met = Vec::new();
        let mut j = 0;
        loop {
            j = scan.next_from(j, items.len());
            let Some(e) = items.get(j) else {
                break;
            };
            assert!(area.intersects(e.bounds()), "far item tested at {j}");
            met.push(e.position.x);
            items.remove(j);
            scan.removed(j);
        }
        assert_eq!(met.len(), 20);
        assert!(met.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(items.len(), 20);
        assert!(scan.is_empty());
    }

    #[test]
    fn a_walk_taking_a_consecutive_pile_at_one_index_stays_aligned() {
        // 64 near items in a consecutive run, then 128 far ones
        // (near stays a minority, so the walk is indexed, not the
        // plain full scan). Taking the pile stack by stack at
        // index 0 records a consecutive run in `gone`; resolving
        // each removal's original index must land on the next
        // stack every time, meet each once in order, and end
        // empty with only the far items left.
        let mut items: Vec<ItemEntity> = (0..64)
            .map(|i| item_at(1.0 + f64::from(i) * 0.01, 64.0, 1.0))
            .chain((0..128).map(|_| item_at(100.0, 64.0, 100.0)))
            .collect();
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(3.0, 65.0, 2.0));
        let mut cells = ItemAreas::default();
        let mut scan = cells.scan(&items, 1, area);
        let mut met = Vec::new();
        while !scan.is_empty() {
            assert_eq!(scan.next_from(0, items.len()), 0);
            met.push(items[0].position.x);
            items.remove(0);
            scan.removed(0);
        }
        assert_eq!(met.len(), 64);
        assert!(met.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(items.len(), 128);
        assert_eq!(scan.next_from(0, items.len()), items.len());

        // Removals forming a cluster before and between the near
        // items (far items a hook took, then near ones) resolve
        // to the same original indices: near at 2, 4, 5 of ten.
        let xs = [30.0, 31.0, 1.0, 32.0, 2.0, 2.5, 33.0, 34.0, 35.0, 36.0];
        let mut items: Vec<ItemEntity> = xs.iter().map(|&x| item_at(x, 64.0, 1.0)).collect();
        let mut scan = cells.scan(&items, 1, area);
        for _ in 0..2 {
            items.remove(0);
            scan.removed(0);
        }
        assert_eq!(scan.next_from(0, items.len()), 0);
        items.remove(0);
        scan.removed(0);
        assert_eq!(scan.next_from(0, items.len()), 1);
        items.remove(0);
        scan.removed(0);
        assert_eq!(scan.next_from(0, items.len()), 0);
        items.remove(1);
        scan.removed(1);
        assert_eq!(scan.next_from(0, items.len()), 0);
        assert_eq!(scan.next_from(1, items.len()), items.len());
        assert!(!scan.is_empty());
    }

    #[test]
    fn a_walk_tests_an_item_that_joins_during_it() {
        let mut items = vec![item_at(1.0, 64.0, 1.0), item_at(40.0, 64.0, 1.0)];
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(3.0, 65.0, 2.0));
        let mut cells = ItemAreas::default();
        let mut scan = cells.scan(&items, 1, area);
        assert_eq!(scan.next_from(0, items.len()), 0);
        // One joins at the end, inside the reach, after the walk began.
        items.push(item_at(2.0, 64.0, 1.0));
        assert_eq!(scan.next_from(1, items.len()), 1);
        assert_eq!(scan.next_from(2, items.len()), 2);
    }

    #[test]
    fn a_walk_removing_more_than_it_started_with_does_not_underflow() {
        // One item when the walk begins; another joins during it and
        // the walk removes both. Counting removals down from the
        // starting length alone would underflow on the second.
        let mut items = vec![item_at(1.0, 64.0, 1.0)];
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(3.0, 65.0, 2.0));
        let mut cells = ItemAreas::default();
        let mut scan = cells.scan(&items, 1, area);
        assert_eq!(scan.next_from(0, items.len()), 0);
        items.push(item_at(2.0, 64.0, 1.0));
        // The join is noticed: every item is tested from here on.
        assert_eq!(scan.next_from(0, items.len()), 0);
        items.remove(0);
        scan.removed(0);
        assert_eq!(scan.next_from(0, items.len()), 0);
        items.remove(0);
        scan.removed(0);
        assert_eq!(scan.next_from(0, items.len()), 0);
        assert!(items.is_empty());
    }

    #[test]
    fn villager_sensing_candidates_match_full_scan_order() {
        let items: Vec<_> = (0..2600)
            .map(|i| {
                let x = f64::from(i % 52) * 31.0 - 800.0;
                let z = f64::from(i / 52) * 31.0 - 750.0;
                item_at(x, 64.0 + f64::from(i % 3) * 0.25, z)
            })
            .collect();
        assert!(ItemAreas::worthwhile(&items, 32));
        assert!(!ItemAreas::worthwhile(&items, 31));

        let clustered: Vec<_> = (0..2048).map(|_| item_at(1.0, 64.0, 1.0)).collect();
        assert!(!ItemAreas::worthwhile(&clustered, 32));

        let mut cells = ItemAreas::default();
        for (x, z) in [
            (-800.0, -750.0),
            (-80.0, 40.0),
            (0.0, 0.0),
            (220.0, -130.0),
            (790.0, 770.0),
        ] {
            // A villager's inflated item sensor box, with a conservative
            // fraction for the item bounding box at cell boundaries.
            let area = Aabb::new(
                Vec3::new(x - 32.4, 48.0, z - 32.4),
                Vec3::new(x + 32.4, 80.0, z + 32.4),
            );
            let expected: Vec<usize> = items
                .iter()
                .enumerate()
                .filter_map(|(i, e)| area.intersects(e.bounds()).then_some(i))
                .collect();
            let mut scan = cells.scan(&items, 1, area);
            let mut actual = Vec::new();
            let mut j = 0;
            loop {
                j = scan.next_from(j, items.len());
                let Some(e) = items.get(j) else {
                    break;
                };
                if area.intersects(e.bounds()) {
                    actual.push(j);
                }
                j += 1;
            }
            assert_eq!(actual, expected, "sensor at {x}, {z}");
        }
    }

    #[test]
    fn worthwhile_is_not_fooled_by_a_stride_periodic_layout() {
        // 4096 items spread over the world, except every 128th —
        // the old sampling stride for this length — dropped in one
        // pile at the origin. Stride sampling saw only the pile's
        // column and never built the grid, leaving every due
        // villager sensor to full-scan all 4096 items.
        let items: Vec<_> = (0..4096)
            .map(|i| {
                if i % 128 == 0 {
                    item_at(1.0, 64.0, 1.0)
                } else {
                    item_at(
                        f64::from(i % 64) * 31.0 - 1000.0,
                        64.0,
                        f64::from(i / 64) * 31.0 - 1000.0,
                    )
                }
            })
            .collect();
        assert!(ItemAreas::worthwhile(&items, 32));
        // The pile alone is still not worth indexing.
        let pile: Vec<_> = (0..4096).map(|_| item_at(1.0, 64.0, 1.0)).collect();
        assert!(!ItemAreas::worthwhile(&pile, 32));
    }

    #[test]
    fn worthwhile_sees_a_vertical_spread_in_one_column() {
        // 2600 items in a single x/z column, spread over thirteen
        // heights 31 blocks apart (a shaft of drops): a villager
        // sensor reaches only about one of those heights, so the
        // grid can jump the rest. Counting only x/z columns saw
        // one column and left every due sensor full-scanning.
        let shaft: Vec<_> = (0..2600)
            .map(|i| item_at(1.0, -64.0 + f64::from(i % 13) * 31.0, 1.0))
            .collect();
        assert!(ItemAreas::worthwhile(&shaft, 32));
        // The same column within one 32-block height band is still
        // one pile a sensor meets whole: not worth indexing.
        let pile: Vec<_> = (0..2600)
            .map(|i| item_at(1.0, 64.0 + f64::from(i % 8), 1.0))
            .collect();
        assert!(!ItemAreas::worthwhile(&pile, 32));
    }

    #[test]
    fn huge_and_non_finite_areas_and_items_stay_conservative() {
        let items = vec![
            item_at(1.0, 64.0, 1.0),
            item_at(f64::NAN, 64.0, 1.0),
            item_at(f64::INFINITY, 64.0, 1.0),
        ];
        let mut cells = ItemAreas::default();
        // An area spanning more cells than `i64` holds, and one with
        // a non-finite bound: both must fall back to meeting/scanning
        // everything rather than overflow or skip the real item.
        for area in [
            Aabb::new(
                Vec3::new(-1e308, -1e308, -1e308),
                Vec3::new(1e308, 1e308, 1e308),
            ),
            Aabb::new(
                Vec3::new(f64::NEG_INFINITY, 63.0, 0.0),
                Vec3::new(2.0, 65.0, 2.0),
            ),
        ] {
            assert!(cells.may_meet(&items, 1, area), "{area:?}");
            assert_eq!(walk(&mut items.clone(), area, None), vec![1.0], "{area:?}");
        }
        // The non-finite items alone meet no finite reach, matching
        // their bounds, which intersect nothing.
        let far = Aabb::new(Vec3::new(100.0, 63.0, 100.0), Vec3::new(102.0, 65.0, 102.0));
        assert!(!cells.may_meet(&items[1..], 1, far));
        assert!(walk(&mut items[1..].to_vec(), far, None).is_empty());
    }

    #[test]
    fn non_finite_items_are_filed_nowhere_and_meet_no_reach() {
        // A NaN position used to cast to cell 0 and infinity to
        // the edge cell, so a reach at the origin met items whose
        // bounds intersect nothing: `may_meet` true and a scan
        // testing each of them, where the walk meets none.
        let origin = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(3.0, 65.0, 2.0));
        let mut cells = ItemAreas::default();
        for items in [
            vec![item_at(f64::NAN, 64.0, 1.0)],
            vec![item_at(1.0, f64::NAN, 1.0)],
            vec![item_at(1.0, 64.0, f64::INFINITY)],
            vec![item_at(f64::NEG_INFINITY, 64.0, 1.0)],
        ] {
            assert!(!scan_meets(&items, origin));
            assert!(!cells.may_meet(&items, 1, origin), "{items:?}");
            assert!(cells.scan(&items, 1, origin).is_empty());
            // Even an unbounded area meets none of them.
            let unbounded = Aabb::new(
                Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
                Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY),
            );
            assert!(cells.scan(&items, 1, unbounded).is_empty());
            cells.invalidate();
        }

        // A phantom pile at the origin no longer forces the
        // plain full scan on a reach that meets nothing: the
        // one real item lies far away, so the scan is empty.
        let mut items: Vec<_> = (0..500).map(|_| item_at(f64::NAN, 64.0, 1.0)).collect();
        items.push(item_at(100.0, 64.0, 100.0));
        assert!(!cells.may_meet(&items, 1, origin));
        assert!(cells.scan(&items, 1, origin).is_empty());

        // Interleaved with real items, a non-finite item only
        // breaks the filing run around it: the near items keep
        // their indices and the walk jumps straight to them.
        let items = vec![
            item_at(1.0, 64.0, 1.0),
            item_at(f64::NAN, 64.0, 1.0),
            item_at(2.0, 64.0, 1.0),
            item_at(100.0, 64.0, 100.0),
            item_at(101.0, 64.0, 100.0),
            item_at(102.0, 64.0, 100.0),
        ];
        cells.invalidate();
        let mut scan = cells.scan(&items, 1, origin);
        assert_eq!(scan.next_from(0, items.len()), 0);
        assert_eq!(scan.next_from(1, items.len()), 2);
        assert_eq!(walk(&mut items.clone(), origin, None), vec![1.0, 2.0]);
    }

    #[test]
    fn an_item_spawned_after_the_cells_were_built_is_seen() {
        let mut items = vec![item_at(100.5, 64.0, 100.5)];
        let mut cells = ItemAreas::default();
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(2.6, 65.0, 2.6));
        assert!(!cells.may_meet(&items, 1, area));
        // Spawned where the first one was taken: the same length, a new id.
        items[0] = item_at(1.0, 64.0, 1.0);
        assert!(cells.may_meet(&items, 2, area));
    }

    #[test]
    fn items_reordered_or_moved_are_seen_after_invalidate() {
        // Reordering the list or moving an item changes neither the
        // length, the next entity id nor the join number, so the
        // build key stands and the cells keep filing each index
        // under its old cell. Detecting that inside `build` meant
        // re-checking every item's cell on every query — O(items)
        // per asking mob, the full scan the grid exists to skip —
        // so it is the caller's `invalidate` (each pass calls it
        // first; inside a pass the list only spawns and removes,
        // which the key sees) that announces moves and reorders.
        let mut items = vec![item_at(100.5, 64.0, 100.5), item_at(1.0, 64.0, 1.0)];
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(3.0, 65.0, 2.0));
        let mut cells = ItemAreas::default();
        assert_eq!(cells.scan(&items, 1, area).next_from(0, items.len()), 1);

        // Reordered, then invalidated: the near item is first now,
        // and the walk must test it first instead of jumping to
        // the far item's index.
        items.swap(0, 1);
        cells.invalidate();
        assert!(cells.may_meet(&items, 1, area));
        assert_eq!(cells.scan(&items, 1, area).next_from(0, items.len()), 0);

        // Moved across cells in place, still with no spawn/removal.
        items[0].position = Vec3::new(100.5, 64.0, 100.5);
        items[1].position = Vec3::new(1.0, 64.0, 1.0);
        cells.invalidate();
        assert_eq!(cells.scan(&items, 1, area).next_from(0, items.len()), 1);

        // Both moved away: the reach meets nothing again.
        items[1].position = Vec3::new(100.5, 64.0, 100.5);
        cells.invalidate();
        assert!(!cells.may_meet(&items, 1, area));
        assert!(cells.scan(&items, 1, area).is_empty());
    }

    #[test]
    fn stale_cells_answer_nothing_and_are_retained_away_only_past_the_slack() {
        // Twelve drops in twelve cells, then all of them gone and
        // two drops far away: the rebuild stamps only the two new
        // cells and leaves the twelve stale in the table (no bucket
        // walk to clear or retain them), so a reach at the old
        // cells, narrow or wide, must meet nothing there, while
        // the far drops still answer.
        let origin = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(3.0, 65.0, 2.0));
        let wide = Aabb::new(
            Vec3::new(-500.0, 63.0, -500.0),
            Vec3::new(500.0, 65.0, 500.0),
        );
        let far = Aabb::new(
            Vec3::new(999.0, 63.0, 999.0),
            Vec3::new(1010.0, 65.0, 1002.0),
        );
        let spread: Vec<_> = (0..12)
            .map(|i| item_at(f64::from(i) * 8.0, 64.0, 1.0))
            .collect();
        let mut cells = ItemAreas::default();
        assert!(cells.may_meet(&spread, 1, origin));
        assert_eq!(cells.live_cells, 12);

        let moved = vec![item_at(1000.0, 64.0, 1000.0), item_at(1008.0, 64.0, 1000.0)];
        cells.invalidate();
        assert!(!cells.may_meet(&moved, 1, origin));
        assert!(cells.scan(&moved, 1, origin).is_empty());
        assert!(!cells.may_meet(&moved, 1, wide));
        assert!(cells.scan(&moved, 1, wide).is_empty());
        assert!(cells.may_meet(&moved, 1, far));
        assert_eq!(cells.live_cells, 2);
        // Within the slack the stale cells are still in the table.
        assert_eq!(cells.cells.len(), 14);

        // The drops return to their old cells: refiling a stale
        // cell clears its old list instead of appending to it, so
        // each index is met once, in order.
        cells.invalidate();
        let near = Aabb::new(Vec3::new(-1.0, 63.0, 0.0), Vec3::new(20.0, 65.0, 2.0));
        let mut scan = cells.scan(&spread, 1, near);
        assert_eq!(scan.next_from(0, spread.len()), 0);
        assert_eq!(scan.next_from(1, spread.len()), 1);
        assert_eq!(scan.next_from(2, spread.len()), 2);
        assert_eq!(scan.next_from(3, spread.len()), spread.len());
        assert_eq!(cells.live_cells, 12);

        // With many live cells a narrow reach takes the
        // cell-lookup branch instead of walking the keys: 140
        // cells filed, the first 39 drops taken, the rest live.
        // The stale origin cell is still in the table (140 entries
        // is within the slack over 101 live), and looking it up
        // must still answer nothing.
        let mut cells = ItemAreas::default();
        let spread: Vec<_> = (0..140)
            .map(|i| item_at(f64::from(i) * 8.0, 64.0, 1.0))
            .collect();
        assert!(cells.may_meet(&spread, 1, origin));
        let remaining = spread[39..].to_vec();
        cells.invalidate();
        assert!(!cells.may_meet(&remaining, 1, origin));
        assert!(cells.scan(&remaining, 1, origin).is_empty());
        assert_eq!(cells.live_cells, 101);
        assert_eq!(cells.cells.len(), 140);

        // Past the slack the stale cells are retained away: two
        // hundred cells filed, then one drop remains.
        let spread: Vec<_> = (0..200)
            .map(|i| item_at(f64::from(i) * 8.0, 64.0, 1.0))
            .collect();
        cells.invalidate();
        assert!(cells.may_meet(&spread, 1, origin));
        let one = vec![item_at(1.0, 64.0, 1.0)];
        cells.invalidate();
        assert!(cells.may_meet(&one, 1, origin));
        assert_eq!(cells.live_cells, 1);
        assert_eq!(cells.cells.len(), 1);
        assert!(!cells.may_meet(&one, 1, far));

        // The generation wrapping clears the table rather than
        // letting a stale stamp alias the new generation.
        cells.generation = u32::MAX;
        cells.invalidate();
        assert!(cells.may_meet(&one, 1, origin));
        assert_eq!(cells.generation, 1);
        assert_eq!(cells.cells.len(), 1);
        assert!(!cells.may_meet(&one, 1, far));
        assert_eq!(walk(&mut one.clone(), origin, None), vec![1.0]);
    }

    #[test]
    fn a_cleared_spike_gives_the_cell_table_back() {
        // 8192 drops in distinct cells grow the table far past the
        // shrink threshold. When the spike clears and one drop
        // remains, the next pass's rebuild must hand the bucket
        // array back instead of walking it in retain on every
        // rebuild for the rest of the level's life -- and the grid
        // must still answer for the drop that stayed.
        let items: Vec<_> = (0..8192)
            .map(|i| item_at(f64::from(i) * 8.0, 64.0, 1.0))
            .collect();
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(3.0, 65.0, 2.0));
        let mut cells = ItemAreas::default();
        assert!(cells.may_meet(&items, 1, area));
        assert!(cells.cells.capacity() > 4096);
        let items = vec![item_at(1.0, 64.0, 1.0)];
        cells.invalidate();
        assert!(cells.may_meet(&items, 2, area));
        assert!(
            cells.cells.capacity() <= 4096,
            "capacity {} kept after the spike cleared",
            cells.cells.capacity()
        );
        let far = Aabb::new(
            Vec3::new(100.0, 63.0, 100.0),
            Vec3::new(102.0, 65.0, 102.0),
        );
        assert!(!cells.may_meet(&items, 2, far));
    }

    #[test]
    fn near_cells_in_and_out_of_list_order_both_walk_in_list_order() {
        // The scan sorts its near list only when the met cells'
        // ascending lists concatenated out of list order. Both
        // shapes must walk in list order, jumping the far items:
        // skipping the sort for an ordered concatenation must not
        // change the walk, and an out-of-order one must still be
        // sorted rather than walked cell by cell.
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(12.0, 65.0, 2.0));
        // Twenty far items in twenty cells; the reach's span
        // probes dearer than walking the table, so the met cells
        // arrive in table order, not x ascending.
        let far: Vec<_> = (0..20)
            .map(|i| item_at(100.0 + f64::from(i) * 8.0, 64.0, 100.0))
            .collect();

        // Met in list order: index 0 in the first cell, index 21
        // in the second, far items between them.
        let mut items = vec![item_at(1.0, 64.0, 1.0)];
        items.extend(far.iter().cloned());
        items.push(item_at(9.0, 64.0, 1.0));
        let mut cells = ItemAreas::default();
        let mut scan = cells.scan(&items, 1, area);
        assert_eq!(scan.next_from(0, items.len()), 0);
        assert_eq!(scan.next_from(1, items.len()), 21);
        assert_eq!(walk(&mut items.clone(), area, None), vec![1.0, 9.0]);

        // Met out of list order: index 0 lies in the second cell
        // met, index 21 in the first, so the concatenation is
        // [21, 0] and only the sort restores the walk's order.
        let mut items = vec![item_at(9.0, 64.0, 1.0)];
        items.extend(far.iter().cloned());
        items.push(item_at(1.0, 64.0, 1.0));
        cells.invalidate();
        let mut scan = cells.scan(&items, 1, area);
        assert_eq!(scan.next_from(0, items.len()), 0);
        assert_eq!(scan.next_from(1, items.len()), 21);
        assert_eq!(walk(&mut items.clone(), area, None), vec![9.0, 1.0]);

        // A minority pile in a single met cell (the wide-reach
        // branch over two built cells): its list alone is the
        // near list, already ascending, and the walk meets the
        // pile in order and nothing past it.
        let mut items: Vec<_> = (0..30)
            .map(|i| item_at(1.0 + f64::from(i) * 0.01, 64.0, 1.0))
            .collect();
        items.extend((0..100).map(|_| item_at(1000.0, 64.0, 1000.0)));
        cells.invalidate();
        let mut scan = cells.scan(&items, 1, area);
        assert_eq!(scan.next_from(0, items.len()), 0);
        assert_eq!(scan.next_from(29, items.len()), 29);
        assert_eq!(scan.next_from(30, items.len()), items.len());
        assert_eq!(walk(&mut items.clone(), area, None).len(), 30);
    }

    #[test]
    fn an_area_spanning_the_i32_edge_still_meets_its_item() {
        // Past 2^31 the old `cell` saturated before shifting, so
        // the item at 3e9 filed under a smaller cell than the
        // area's near edge at 2.2e9: `from > to`, the span looped
        // over nothing, and a reach meeting the item was skipped
        // as if the list were empty there.
        let mut items = vec![item_at(3.0e9, 64.0, 1.0)];
        let area = Aabb::new(
            Vec3::new(2.2e9, 63.0, 0.0),
            Vec3::new(3.1e9, 65.0, 2.0),
        );
        let mut cells = ItemAreas::default();
        assert!(cells.may_meet(&items, 1, area));
        assert_eq!(walk(&mut items, area, None), vec![3.0e9]);
        // The mirror image below -2^31.
        let mut items = vec![item_at(-3.0e9, 64.0, 1.0)];
        let area = Aabb::new(
            Vec3::new(-3.1e9, 63.0, 0.0),
            Vec3::new(-2.2e9, 65.0, 2.0),
        );
        let mut cells = ItemAreas::default();
        assert!(cells.may_meet(&items, 1, area));
        assert_eq!(walk(&mut items, area, None), vec![-3.0e9]);
    }

    #[test]
    fn a_run_continues_by_its_cell_bounds_and_stops_at_the_edge() {
        // A run is continued by comparing the next position
        // against the run cell's `[lo, hi)` bounds instead of
        // recomputing its cell, so the boundary cases must file
        // exactly as `cell_of` did: just inside the high edge
        // stays in the run, exactly on it starts the next cell
        // (on each axis), `-0.0` lies in cell 0, and leaving a
        // cell and returning to it appends to its list in list
        // order.
        let mut items = vec![
            item_at(0.0, 64.0, 1.0),
            item_at(7.999, 71.999, 7.999),
            item_at(-0.0, 64.0, 1.0),
            item_at(8.0, 64.0, 1.0),
            item_at(15.999, 64.0, 1.0),
            item_at(1.0, 72.0, 1.0),
            item_at(1.0, 64.0, 8.0),
            item_at(7.0, 64.0, 1.0),
        ];
        items.extend((0..20).map(|_| item_at(1000.0, 64.0, 1000.0)));
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(16.0, 73.0, 9.0));
        let mut cells = ItemAreas::default();
        assert!(cells.may_meet(&items, 1, area));
        // Cells (0,8,0), (1,8,0), (0,9,0), (0,8,1) and the far
        // pile's: the returning item reuses the first, it does
        // not file a sixth.
        assert_eq!(cells.live_cells, 5);
        assert_eq!(
            walk(&mut items.clone(), area, None),
            vec![0.0, 7.999, -0.0, 8.0, 15.999, 1.0, 1.0, 7.0]
        );

        // Past the clamped edge the bounds box ends at 2^31, so
        // consecutive items beyond it miss the bounds check and
        // must still continue the one edge-cell run by cell
        // equality, not file a cell per item or lose one.
        let mut items = vec![
            item_at(3.0e9, 64.0, 1.0),
            item_at(4.0e9, 64.0, 1.0),
            item_at(2.2e9, 64.0, 1.0),
        ];
        items.extend((0..20).map(|_| item_at(1.0, 64.0, 1.0)));
        let area = Aabb::new(
            Vec3::new(2.0e9, 63.0, 0.0),
            Vec3::new(4.1e9, 65.0, 2.0),
        );
        let mut cells = ItemAreas::default();
        assert!(cells.may_meet(&items, 1, area));
        assert_eq!(cells.live_cells, 2);
        assert_eq!(walk(&mut items, area, None), vec![3.0e9, 4.0e9, 2.2e9]);
    }

    #[test]
    fn a_sensor_span_over_thousands_of_cells_walks_the_table_in_list_order() {
        // A villager sensor spans ~600 cells here over 1503 built
        // ones: probing every span cell cost more than walking
        // the table, so this regime walks it. The met cells then
        // arrive in table order, and the walk must still meet
        // exactly the near items, in list order, jumping the far
        // cells between them; a reach over no built cell meets
        // nothing on the same route.
        let far = |i: usize| {
            item_at(
                1000.0 + f64::from(i % 50) * 8.0,
                64.0,
                1000.0 + f64::from(i / 50) * 8.0,
            )
        };
        let mut items = vec![item_at(1.0, 64.0, 1.0)];
        items.extend((0..750).map(far));
        items.push(item_at(2.0, 64.0, 1.0));
        items.extend((750..1500).map(far));
        items.push(item_at(3.0, 64.0, 1.0));
        let area = Aabb::new(Vec3::new(-32.0, 48.0, -32.0), Vec3::new(32.0, 80.0, 32.0));
        let mut cells = ItemAreas::default();
        assert!(cells.may_meet(&items, 1, area));
        assert_eq!(cells.live_cells, 1501);
        let mut scan = cells.scan(&items, 1, area);
        assert_eq!(scan.next_from(0, items.len()), 0);
        assert_eq!(scan.next_from(1, items.len()), 751);
        assert_eq!(scan.next_from(752, items.len()), items.len() - 1);
        assert_eq!(walk(&mut items.clone(), area, None), vec![1.0, 2.0, 3.0]);
        let empty = Aabb::new(
            Vec3::new(5000.0, 48.0, 5000.0),
            Vec3::new(5064.0, 80.0, 5064.0),
        );
        assert!(!cells.may_meet(&items, 1, empty));
        assert!(cells.scan(&items, 1, empty).is_empty());
    }

    #[test]
    fn an_indexed_walk_over_out_of_order_cells_survives_removals_and_rewind() {
        // Near items at original indices 0 and 42 (cell x=1) and
        // 21 (cell x=0), far items filling the rest, so the met
        // cells concatenate as [21, 0, 42] and only the sort
        // restores list order. Removing a near item, then a far
        // one, then rewinding past both must keep every remaining
        // near index exact, and taking the last near item ends
        // the walk empty.
        let far: Vec<_> = (0..20)
            .map(|i| item_at(100.0 + f64::from(i) * 8.0, 64.0, 100.0))
            .collect();
        let mut items = vec![item_at(9.0, 64.0, 1.0)];
        items.extend(far.iter().cloned());
        items.push(item_at(1.0, 64.0, 1.0));
        items.extend(far.iter().cloned());
        items.push(item_at(10.0, 64.0, 1.0));
        let area = Aabb::new(Vec3::new(0.0, 63.0, 0.0), Vec3::new(12.0, 65.0, 2.0));
        let mut cells = ItemAreas::default();
        let mut scan = cells.scan(&items, 1, area);
        assert!(!scan.is_empty());
        assert_eq!(scan.next_from(0, items.len()), 0);
        assert_eq!(items[0].position.x, 9.0);
        items.remove(0);
        scan.removed(0);
        assert_eq!(scan.next_from(0, items.len()), 20);
        assert_eq!(items[20].position.x, 1.0);
        // A far item before it goes too; the near index shifts
        // down exactly once more.
        items.remove(0);
        scan.removed(0);
        assert_eq!(scan.next_from(20, items.len()), 40);
        assert_eq!(items[40].position.x, 10.0);
        // Rewound to the start, the passed near item is met again.
        assert_eq!(scan.next_from(0, items.len()), 19);
        assert_eq!(items[19].position.x, 1.0);
        items.remove(19);
        scan.removed(19);
        assert!(!scan.is_empty());
        assert_eq!(scan.next_from(0, items.len()), 39);
        assert_eq!(items[39].position.x, 10.0);
        items.remove(39);
        scan.removed(39);
        assert!(scan.is_empty());
        assert_eq!(scan.next_from(0, items.len()), items.len());
    }
}
