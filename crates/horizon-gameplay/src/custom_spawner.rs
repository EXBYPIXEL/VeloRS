//! What the custom spawners (`CustomSpawner`: cats, the wandering trader, the
//! village siege) call on `ServerLevel`, plus the village section
//! distance they all measure (`PoiManager.DistanceTracker`).
//!
//! Bedrock status (2026-12-17 EDIT, unrun — not PASS, not
//! phone-proven): the production surface of this module is
//! [`sections_to_village`] alone, production-wired with
//! output effect on two production paths (snapshot
//! build/test + supervisor PASS still owed — not claimed
//! here): (1) `src/server.rs`
//! `Game::tick_cat_spawner` (ticked every server tick) calls it
//! directly on the POI meeting-point/claimed-bed centres, and
//! its `<= 2` verdict inside `cat_spawner::spawn_decision`
//! decides whether a village cat spawns and its persistence;
//! (2) `village_siege::is_village` runs it (`<= 1`), reached
//! from `PoiManager::is_village` in `src/villager.rs`, which
//! gates golem summoning, raid/villager village checks and,
//! through `SiegeAdapter::is_village_at`, village-siege setup
//! and zombie spawn columns in `Game::tick_village_siege`.
//! Duplicate deleted: the former `cat_spawner::sections_to_village`
//! (same Chebyshev/cap-7 rule over block positions) is gone —
//! `village_siege.rs` imports this function and `src/server.rs`
//! calls it directly, while `cat_spawner.rs` and
//! `src/mob_passive.rs` only carry the scalar as an input
//! field, not a second computation (grep of `src/` + `crates/`,
//! 2026-12-17). This function is the single owner of the
//! section distance, and the only `pub` surface in this file.
//! It cannot be demoted: `src/server.rs` is outside this
//! crate and names it as
//! `horizon_gameplay::custom_spawner::sections_to_village`
//! (the `village_siege.rs` caller is in-crate and alone
//! would allow `pub(crate)`). Likewise the `pub(crate)`
//! cfg(test) items below cannot go private: the cfg(test)
//! wandering-trader body names the trait and reads
//! `SpawnerParts::{world, mobs}` /
//! `SpawnerPlayer::{alive, position}` through its returns.
//!
//! Harmonization, stated plainly: the Horizon
//! `CustomSpawnerLevel` trait half (typed on the horizon-client
//! `World` / `JoinList<Mob>` the Bedrock server does not hold)
//! has no Bedrock implementor and no production caller, so it
//! is `#[cfg(test)]`-only and `pub(crate)` (compile-enforced:
//! no external crate can name or implement it; grep of `src/`
//! + `crates/` 2026-12-17: the only in-crate user is the
//! cfg(test) wandering-trader body — `cat_spawner.rs` no
//! longer names the trait at all — and the sole implementor
//! anywhere is this file's test `FakeLevel`; `SpawnerParts`
//! and `SpawnerPlayer` are likewise `#[cfg(test)] pub(crate)`
//! with no naming outside this file) — preserved for the
//! vendored trader spawner body (itself test-only in its
//! module), not compiled into production, and never counted
//! live. Of the trait methods, only `parts`, `players`,
//! `motion_top`, `chunk_biome_has`, `is_spawn_position_ok`
//! and `spawn_mob` are called by that cfg(test) trader body;
//! `spawn_mob_facing` is exercised only by this file's tests.
//! Every other trait method no vendored body calls was pruned
//! rather than kept as dead surface (`overworld`,
//! `village_centers`, `structure_tag`, `structures_at` — the
//! same-named `overworld`/`village_centers` elsewhere belong
//! to `village_siege`'s `SiegeLevel` / `src/villager.rs`'s
//! inherent `PoiManager` fn — plus `sky_darken`,
//! `spawn_mobs_and_monsters`, `surface_height`, `biome_tag`,
//! `check_spawn_rules`, `spawn_event_mob` and
//! `village_siege_cancelled`; the siege now owns its
//! Bedrock-shaped `SiegeLevel` in `village_siege.rs`), as
//! were the unread fields `SpawnerParts::facts` and
//! `SpawnerPlayer::{uuid, spectator}` (the trader body reads
//! only `alive`/`position`), so no `allow(dead_code)` remains
//! in this file and every cfg(test) field/method left has a
//! named in-crate reader. A future Bedrock implementor lane
//! re-adds a pruned method in the same change that gives it
//! a production caller. The integrator
//! lane that wires a real Bedrock level implementor removes
//! the `cfg(test)` gates in the same change that deletes the
//! local siege/trader/cat decision logic; until then the
//! trait must not be counted live or PASS.
#[cfg(test)]
use horizon_client::{
    join_seq::{JoinList, JoinSeq},
    mobs::{Mob, Species, spawn_rules},
    world::World,
};
#[cfg(test)]
use horizon_core::geometry::Vec3;
use horizon_core::position::SectionPos;
use std::collections::HashSet;

/// The level's data as a custom spawner reads it: borrows only.
#[cfg(test)]
pub(crate) struct SpawnerParts<'a> {
    pub(crate) world: &'a mut World,
    pub(crate) mobs: &'a mut JoinList<Mob>,
}

/// A player of the level (`ServerLevel.players()`): only the
/// fields the cfg(test) trader body reads (`alive`/`position`).
#[cfg(test)]
pub(crate) struct SpawnerPlayer {
    pub(crate) position: Vec3,
    pub(crate) alive: bool,
}

/// The services the custom spawners call on their level beyond its data.
#[cfg(test)]
pub(crate) trait CustomSpawnerLevel {
    fn parts(&mut self) -> SpawnerParts<'_>;
    /// `ServerLevel.players()`: the local player and the guests in the level.
    fn players(&self) -> Vec<SpawnerPlayer>;
    /// `Heightmap.Types.MOTION_BLOCKING_NO_LEAVES` at a column.
    fn motion_top(&self, x: i32, z: i32) -> i32;
    /// The chunk's own biome at a block is in the mob data's biome tag; false unloaded.
    fn chunk_biome_has(&self, tag: &str, pos: [i32; 3]) -> bool;
    /// `SpawnPlacements.isSpawnPositionOk`.
    fn is_spawn_position_ok(&self, entity: &str, species: Species, pos: [i32; 3]) -> bool;
    /// `EntityType.spawn`: the new mob finalized with `reason`; its id.
    fn spawn_mob(
        &mut self,
        kind: &str,
        at: [f64; 3],
        persistent: bool,
        reason: spawn_rules::Reason,
    ) -> Option<u32>;
    /// [`spawn_mob`](Self::spawn_mob) for a creation that snaps the mob to a
    /// yaw (`snapTo(pos, yaw, 0)`): the facing takes no draw from the level.
    ///
    /// The default spawns through [`spawn_mob`](Self::spawn_mob) and then
    /// snaps the returned mob to `at`/`yaw` (position, body/head yaw and
    /// pitch, with the previous-tick copies, so no interpolation runs from
    /// the spawn facing). An implementation whose `spawn_mob` itself draws
    /// a random facing, or whose creation must finalize at the origin
    /// before the snap (the cat spawner's black-variant check reads the
    /// origin), overrides this to keep the no-draw/origin semantics exact.
    /// `None` when `at`/`yaw` is non-finite or `at` lies outside the
    /// snap bound (nothing is spawned in that case), or the spawned
    /// mob cannot be identified live (not removed and `alive()`, so
    /// a spawn that finalized dead — health at/below zero or NaN —
    /// is not snapped or reported as a usable mob) in
    /// `parts().mobs` to snap, or it is indistinguishable
    /// from a pre-existing live row (a cloned row sharing
    /// its join and standing exactly as that row stood, kind
    /// included, so either physical row could be the spawn), or the
    /// identified row is not of the
    /// requested `kind` (a spawn that finalized as another mob is
    /// left standing unsnapped, never reported as the requested
    /// one). On a successful snap the row's persistence is set to
    /// the requested `persistent`, whatever the spawn finalized
    /// with, so a village/hut cat cannot silently lose (or gain)
    /// persistence through this path —
    /// in that second case `spawn_mob` already ran and a mob may
    /// stand unsnapped, so the caller must not blindly retry the
    /// spawn (that would duplicate it). `yaw` is wrapped to
    /// [-180, 180) before the snap. The snap also zeroes velocity
    /// and fall distance, and clears the collision flags
    /// (`on_ground` / `horizontal_collision` /
    /// `vertical_collision_below`) and the environmental state
    /// (`climbing` / `on_climbable` / `fluids` / `fire_ticks`,
    /// with `air` restored to the fresh-entity 300) and the
    /// damage state (`hurt_time` / `death_time` /
    /// `last_damage`, the `ai.last_hurt_by*` aggro memory and
    /// the `ai.target` / `ai.nav_target` / `ai.zza` movement
    /// intent acquired at the pre-snap position;
    /// health and invulnerability ticks are left alone, as
    /// finalize may legitimately set those): `snapTo`
    /// in Horizon runs on a fresh entity with no motion, no
    /// collision state and no environmental state, while this
    /// default spawns first, so any motion/fall, collision or
    /// environmental state the spawn finalized with at its
    /// pre-snap position must not carry into the snapped
    /// placement (fling / fall damage / a mob standing
    /// "on ground" in mid-air, burning, drowning or climbing
    /// at a dry, safe snap target). The next tick recomputes
    /// the environmental state at the snapped position.
    fn spawn_mob_facing(
        &mut self,
        kind: &str,
        at: [f64; 3],
        persistent: bool,
        reason: spawn_rules::Reason,
        yaw: f32,
    ) -> Option<u32> {
        // Refuse a non-finite snap before spawning: writing NaN/inf
        // into the mob's position/yaw would poison its bounds and
        // sync permanently, and there would be no clean id to return.
        // A finite-but-astronomical `at` (1e308) does the same damage
        // one step later — `bounds_at`/`grid_point` overflow to inf —
        // so the snap target must also lie inside a snap bound
        // (±30,000,000 blocks on every axis — the Bedrock/Java
        // world border on x/z, the same bound on y purely as an
        // overflow guard, not a Bedrock height limit; every real
        // caller derives `at` from a block position, far inside
        // it). A huge
        // finite yaw is wrapped instead of refused: facing is cyclic,
        // and an unwrapped 3e38 would poison the previous-yaw copies
        // and the sync packet while meaning an ordinary direction.
        const WORLD_LIMIT: f64 = 30_000_000.0;
        if !yaw.is_finite() || at.iter().any(|v| !v.is_finite() || v.abs() > WORLD_LIMIT) {
            return None;
        }
        // Only wrap out-of-range yaws: any round-trip would
        // shave low bits off an already-normal facing. Wrap by
        // reducing first and shifting only the reduced value:
        // the `(yaw + 180).rem_euclid(360) - 180` form absorbs
        // the +180 into a huge finite yaw (f32 spacing exceeds
        // 180 well before 3e38), so the -180 then flips the
        // facing to its opposite, and one ulp below -180 it
        // rounds through 360 back to +180, outside the
        // [-180, 180) range promised above. `rem_euclid` on
        // the yaw itself is exact for the represented value,
        // and the conditional shift of a value in [0, 360)
        // lands in [-180, 180) without either failure.
        let yaw = if (-180.0..180.0).contains(&yaw) {
            yaw
        } else {
            let reduced = yaw.rem_euclid(360.0);
            if reduced >= 180.0 {
                reduced - 360.0
            } else {
                reduced
            }
        };
        // Snapshot the join identity of every live row before
        // spawning: the returned id alone cannot tell the new
        // mob from a pre-existing live namesake, and searching
        // by id only would teleport that namesake (and report
        // success) when `spawn_mob` appended nothing live.
        // Identity is the row's `JoinSeq`, never its index:
        // `spawn_mob` may compact or reorder the list while
        // spawning (removing dead rows shifts every later
        // index), and an index-keyed snapshot then marks the
        // shifted namesake as the fresh row and snaps it
        // instead of the spawn. A join number follows its row
        // through any such shuffle. It is counted with
        // multiplicity, not as a set: `JoinList::push` numbers
        // only a row that has not joined yet, so a spawn that
        // admits a cloned/transferred row keeps the join of a
        // live namesake, and a set-keyed snapshot then sees
        // no fresh row at all and reports a successful spawn
        // as failed, leaving it unsnapped. The surplus live
        // row over the before-count for its `(join, id)` pair
        // is the spawn. Counting pairs alone is
        // order-dependent, though: a cloned spawn row inserted
        // *before* its namesake (or a reorder putting it
        // there) consumes the namesake's before-count first,
        // and the namesake then reads as the surplus row and
        // gets teleported. So the before-snapshot also keys
        // each live row by where it stood (position/yaw/
        // health/variant bits): a row still standing exactly
        // as before is the pre-existing one wherever it now
        // sits in the list, and only a row matching no
        // before-row is a spawn candidate. The key also
        // carries the kind's `Arc` identity: a namesake of
        // the wrong kind standing exactly where the spawn
        // landed is not indistinguishable from it — the
        // requested-kind check below would reject the
        // namesake, so keying kind out reported an
        // identifiable spawn as failed. Pointer identity
        // is enough (one registry `Arc` per kind in a
        // level; a clone shares its namesake's), and a
        // freed kind `Arc` whose address a fresh kind
        // reuses can only make a fresh row read as its
        // before-row — a safe `None`, never a guessed snap.
        // "Live" here means not removed *and* alive on both
        // sides of the count: a pre-existing corpse namesake
        // (health spent, removal not yet run) must not consume
        // the surplus slot of the fresh live spawn, and a
        // fresh corpse must not fill it.
        type RowKey = (JoinSeq, u32, [u64; 3], u32, u32, u8, usize);
        let row_key = |m: &Mob| -> RowKey {
            (
                m.join,
                m.id,
                [
                    m.position.x.to_bits(),
                    m.position.y.to_bits(),
                    m.position.z.to_bits(),
                ],
                m.yaw.to_bits(),
                m.health.to_bits(),
                m.extra.variant,
                std::sync::Arc::as_ptr(&m.kind) as usize,
            )
        };
        // A plain Vec, not hash maps: only rows carrying
        // the returned id are ever matched against the
        // snapshot (usually just the spawn, at most a
        // namesake or two — live ids are unique in a
        // level), and each such match is one linear scan
        // whose tuple compare fails on join/id for almost
        // every row. Hashing every live row into two
        // SipHash maps (allocations plus rehash growth)
        // taxed every facing spawn for lookups that
        // mostly never happen. Multiplicity is preserved
        // exactly: a matched before-row is swap-removed
        // into `consumed`, so duplicate keys count down
        // one by one, and the consumed keys stay readable
        // for the pair before-count and the exact-clone
        // check below.
        let mut live_before: Vec<RowKey> = Vec::new();
        {
            let mobs = self.parts().mobs;
            live_before.reserve(mobs.len());
            live_before.extend(
                mobs.iter()
                    .filter(|m| !m.removed && m.alive())
                    .map(row_key),
            );
        }
        let id = self.spawn_mob(kind, at, persistent, reason)?;
        // The snap must land on the mob just spawned: a live
        // row with `id` matching no before-row — an appended
        // row, a cloned row sharing a namesake's join wherever
        // it was inserted, or a formerly removed row revived
        // in place (its join was not counted live).
        // A spawn whose mob cannot be identified that way
        // (none appeared, or several new-looking rows make it
        // ambiguous) is a failed facing spawn: reporting
        // `Some(id)` would let the caller (the cat spawner's
        // black-variant fix-up) proceed as if the mob stood
        // snapped at `at`/`yaw` when it does not, and snapping
        // a guessed row teleports a bystander. Locate it
        // immutably and take only that row mutably: a reverse
        // `iter_mut` would touch every later mob and dirty
        // the whole join grid, while `get_mut` notes just
        // this mob.
        let mut parts = self.parts();
        let mut candidates: Vec<usize> = Vec::new();
        let mut consumed: Vec<RowKey> = Vec::new();
        let mut pairs_after: Vec<((JoinSeq, u32), usize)> = Vec::new();
        for (index, m) in parts.mobs.iter().enumerate() {
            if m.id != id || m.removed || !m.alive() {
                continue;
            }
            match pairs_after.iter_mut().find(|(pair, _)| *pair == (m.join, m.id)) {
                Some((_, count)) => *count += 1,
                None => pairs_after.push(((m.join, m.id), 1)),
            }
            let key = row_key(m);
            match live_before.iter().position(|before| *before == key) {
                Some(at_before) => consumed.push(live_before.swap_remove(at_before)),
                None => candidates.push(index),
            }
        }
        // Narrow to pair-surplus candidates in every case,
        // not only when several candidates compete: a spawn
        // that added no live row but moved/changed a
        // pre-existing namesake leaves that namesake as the
        // sole candidate (it no longer matches its
        // before-row), yet its `(join, id)` pair is not in
        // surplus — snapping it would teleport a bystander
        // and report a spawn that never happened. The same
        // check resolves the several-candidate case (a moved
        // namesake beside the real spawn). A row replaced
        // in place under the same pair is indistinguishable
        // from that moved namesake, so it too reads as no
        // identifiable spawn (`None`, possibly unsnapped)
        // rather than a guessed snap. Anything but exactly
        // one surplus candidate is ambiguous/absent. The
        // narrowing keeps only the one surplus index (a
        // second surplus candidate is already the ambiguous
        // verdict), so it allocates nothing: collecting the
        // surplus into a `Vec` first cost one heap allocation
        // on every facing spawn that identified its mob
        // (counting-allocator replica of this fragment:
        // 10000 allocations per 10000 calls before, 0 after,
        // verdicts identical on exhaustive small cases).
        let mut index: Option<usize> = None;
        for &candidate in &candidates {
            let m = &parts.mobs[candidate];
            let pair = (m.join, m.id);
            let after = pairs_after
                .iter()
                .find(|(p, _)| *p == pair)
                .map_or(0, |(_, count)| *count);
            // The pair's before-count: before-rows
            // still unmatched plus the ones rows of
            // this spawn already consumed.
            let before = live_before
                .iter()
                .chain(&consumed)
                .filter(|key| (key.0, key.1) == pair)
                .count();
            if after <= before {
                continue;
            }
            if index.is_some() {
                return None;
            }
            index = Some(candidate);
        }
        let index = index?;
        // A surplus candidate whose row key already stood
        // live before the spawn is indistinguishable from
        // that pre-existing row: an exact clone (same join,
        // id, position, yaw, health, variant, kind) inserted
        // anywhere consumes the before-count first in
        // iteration order and leaves the *namesake* as the
        // candidate, so snapping the candidate teleports
        // the bystander — its unkeyed state (name, owner,
        // equipment) moves to the target while the fresh
        // row's stays behind — and reports it as the spawn.
        // The matched before-row sits in `consumed` and
        // any unmatched duplicate in `live_before`, so
        // presence in either is exactly "this key stood
        // live before". Ambiguous, like two fresh rows:
        // snap neither, report `None`.
        let candidate_key = row_key(&parts.mobs[index]);
        if live_before
            .iter()
            .chain(&consumed)
            .any(|key| *key == candidate_key)
        {
            return None;
        }
        // The identified row must be the mob that was asked
        // for: `spawn_mob` returning an id is not proof it
        // finalized the requested kind, and snapping/reporting
        // a different mob would let the caller run its
        // kind-specific fix-ups (the cat spawner's variant
        // check) on the wrong entity. Leave it unsnapped.
        if parts.mobs[index].kind.id != kind {
            return None;
        }
        let m = parts.mobs.get_mut(index)?;
        // Persistence is the caller's decision (village cat
        // non-persistent, hut cat persistent), not whatever
        // the spawn happened to finalize with.
        m.persistent = persistent;
        m.position = Vec3::new(at[0], at[1], at[2]);
        m.previous = m.position;
        m.yaw = yaw;
        m.previous_yaw = yaw;
        m.body_yaw = yaw;
        m.previous_body_yaw = yaw;
        m.head_yaw = yaw;
        m.previous_head_yaw = yaw;
        m.head_pitch = 0.0;
        m.previous_head_pitch = 0.0;
        m.velocity = Vec3::ZERO;
        m.fall_distance = 0.0;
        m.on_ground = false;
        m.horizontal_collision = false;
        m.vertical_collision_below = false;
        // Environmental state from the pre-snap position must
        // not carry either (see the doc above): a spawn that
        // finalized in lava/water or on a climbable would
        // otherwise burn, drown or climb at the snap target
        // until the next tick recomputed it — and fire/air
        // damage can land before that recompute.
        m.climbing = false;
        m.on_climbable = false;
        m.fluids = Default::default();
        m.fire_ticks = 0;
        m.air = 300;
        // Damage state from the pre-snap position must not
        // carry either: a spawn hurt while finalizing there
        // (lava/fire/combat at the origin) would otherwise
        // arrive flashing hurt, with a death timer running
        // on a live mob and aggro memory of an attacker at
        // the pre-snap spot. A fresh entity has none of it
        // (`Mob::new` zeroes all of these); health and
        // invulnerability ticks stay, as finalize may set
        // them deliberately (e.g. spawn protection).
        m.hurt_time = 0;
        m.death_time = 0;
        m.last_damage = None;
        m.ai.last_hurt_by = None;
        m.ai.last_hurt_by_time = 0;
        m.ai.last_hurt_by_player = 0;
        // Clearing the aggro memory alone left the mob still
        // pursuing that same pre-snap attacker: `ai.target`
        // is the live pursuit, `ai.nav_target` the path goal
        // chosen there and `ai.zza` its forward input, so a
        // mob hurt while finalizing arrived at the snap
        // target already chasing/pathing back toward the
        // pre-snap spot. A fresh entity has none of these
        // (`Ai::default`); `ai.home` stays, as finalize may
        // deliberately anchor it.
        m.ai.target = None;
        m.ai.nav_target = None;
        m.ai.zza = 0.0;
        m.needs_sync = true;
        Some(id)
    }
}

/// `PoiManager.DistanceTracker`: sections from the nearest village centre,
/// 7 when farther than 6.
pub fn sections_to_village(centers: &HashSet<SectionPos>, at: SectionPos) -> i32 {
    // Bind the length once: the gates below read it three
    // times, and the `contains` calls between them would
    // otherwise reload it from the set each time.
    let len = centers.len();
    // Empty (no village POI loaded yet) and single-centre
    // sets answer directly: the bounds-scan setup below
    // (six saturating edges, floor, loop) costs more than
    // the one exact Chebyshev distance it would guard.
    // Measured on a standalone replica (interleaved rounds,
    // min): empty 5.6 -> 2.8 ns/query, single centre at
    // distance 1 17.5 -> 7.7, distance 0 10.9 -> 6.9, far
    // (capped 7) tied. Two centres in this `abs_diff` form
    // already lose on the far case (the box rejects on x
    // alone), so this gate stops at 1; the signed form
    // below is what extends the direct path to 2..=3.
    // `abs_diff` is exact for every `i32` pair, so
    // extreme coordinates cap at 7 exactly as the scan did.
    // Inside this path the empty set returns 7 without
    // building the set iterator at all, and a single centre
    // already at/over the cap on x (then z, then y) returns
    // the capped 7 without paying the remaining axes'
    // `abs_diff`/`max`: that far verdict is the per-tick
    // answer while the lone loaded centre is elsewhere
    // (cat spawner `<= 2` and `is_village` both false).
    // Replica, interleaved rounds, min over repeated runs:
    // single far-x ~7.7 -> ~4.8 ns/query, far-z ~8.0 ->
    // ~5.7, far-y ~7.5 -> ~6.8, empty tied, near single
    // (distance 0/1/6, every axis still computed) tied to
    // ~0.8 ns/query slower on the added cap branches. The
    // scan path below keeps its single `len <= 1` compare.
    if len <= 1 {
        if len == 0 {
            return 7;
        }
        return centers.iter().next().map_or(7, |c| {
            let dx = c.x.abs_diff(at.x);
            if dx >= 7 {
                return 7;
            }
            let dz = c.z.abs_diff(at.z);
            if dz >= 7 {
                return 7;
            }
            let dy = c.y.abs_diff(at.y);
            if dy >= 7 {
                return 7;
            }
            dx.max(dz).max(dy) as i32
        });
    }
    // Two or three centres (a small village's meeting point
    // plus a bed or two) also answer directly, but in signed
    // form: the bounds scan below pays six saturating edges
    // up front and six more on every `best` shrink, which
    // dwarfs the at most three centres it guards, while a
    // plain `abs_diff` loop loses the far case to the box's
    // x rejection. A wrapping signed difference rejects an
    // axis with two compares and no `abs` until a centre
    // survives all three axes. Exactness: the query guard
    // (7 sections inside either `i32` edge, always true for
    // a real section) means a true axis difference inside
    // the cap never wraps, and one at/over the cap either
    // stays at/over it or wraps to at most -8, so the
    // `>= best` / `<= -best` rejection is exact as `best`
    // shrinks; a surviving difference lies in -6..=6, so
    // its `abs` cannot overflow. A query at the edge falls
    // through to the saturating scan. Measured on a
    // standalone replica (interleaved rounds, mean of the
    // per-layout min over 4 layouts): at 2 and 3 centres
    // the far-x/far-z verdicts run ~0.80-0.86x the scan,
    // near/clustered (distance 0/1/2/6) ~0.50-0.59x, and
    // far-y ~1.03x (centres 1000 sections above the query,
    // not a layout a village produces). Four centres lose
    // the far cases (~1.03-1.10x), so the gate stops at 3.
    if len <= 3
        && (i32::MIN + 7..=i32::MAX - 7).contains(&at.x)
        && (i32::MIN + 7..=i32::MAX - 7).contains(&at.z)
        && (i32::MIN + 7..=i32::MAX - 7).contains(&at.y)
    {
        let mut best: i32 = 7;
        for c in centers {
            let dx = c.x.wrapping_sub(at.x);
            if dx >= best || dx <= -best {
                continue;
            }
            let dz = c.z.wrapping_sub(at.z);
            if dz >= best || dz <= -best {
                continue;
            }
            let dy = c.y.wrapping_sub(at.y);
            if dy >= best || dy <= -best {
                continue;
            }
            let d = dx.abs().max(dz.abs()).max(dy.abs());
            if d < best {
                best = d;
                if best == 0 {
                    return 0;
                }
            }
        }
        return best;
    }
    // Standing in a centre section is distance 0; skip the
    // scan of every centre on this hot per-tick path. Only
    // above a handful of centres, though: with at most 16
    // (a small village's claimed-bed/meeting sections, or
    // none at all before any village POI loads) the scan
    // below walks those centres anyway on every non-centre
    // query — the common case — so the SipHash lookup is
    // pure extra work there, while the distance-0 scan it
    // replaces is bounded by the same 16 centres and exits
    // on the hit (the scan floor below covers 0). Above 16
    // the lookup stays: it bounds the distance-0 hit
    // however far into the set's iteration order the
    // centre section sits. The gate was 8; measured on a
    // standalone replica (interleaved rounds, mean of the
    // per-layout min over 8 layouts), raising it to 16
    // wins the distance-2 and far queries — the cat
    // spawner's outside-village verdict and most siege
    // columns — by ~9 ns/query at 9, 12 and 16 centres
    // alike, and loses distance 0/1 by 0.6–5.7 ns/query
    // (the floor-0 scan walks the remaining centres past
    // a distance-1 neighbour instead of exiting on it),
    // so it stays ahead unless distance 0/1 queries
    // dominate the mix. A gate of 24 was measured too and
    // rejected: at 20–24 centres its distance-0/1 loss
    // (~9–12 ns/query) outweighs the same ~9 ns win.
    if len > 16 && centers.contains(&at) {
        return 0;
    }
    // Large centre sets (every loaded village's beds and
    // meeting points in the dimension) make the scan below
    // walk hundreds of centres before it happens on a
    // neighbour, yet distance 1 is the hot hit (`is_village`
    // <= 1 on the siege column scan, the cat spawner's
    // <= 2 inside a village). Probing the 26 neighbouring
    // sections directly bounds that hit to 26 lookups
    // however large the set grows. The gate is 512, not
    // lower: each probe is a SipHash lookup on the default
    // `HashSet`, and a miss (distance >= 2, the cat
    // spawner's outside-village verdict and most siege
    // columns) pays all 26 probes and then the scan
    // anyway, so below a few hundred centres the probe
    // costs more than the scan it was meant to shortcut —
    // measured on a standalone replica of this function,
    // the probe path was slower than scan-only at 129 and
    // 256 centres for distance 1, 2 and far alike, and
    // only wins the distance-1 hit once the scan walks
    // ~512+ centres. The dy=0 plane is probed first: centres and
    // query usually share a section height (beds/meeting
    // point vs the column above them), so the hit is
    // normally in the first 8 probes. `checked_add`: a
    // query at `i32::MAX` has no neighbour beyond it, and
    // wrapping would probe the far side of the world while
    // saturating would probe the query section itself.
    let probed = len > 512;
    if probed {
        for dy in [0, -1, 1] {
            let Some(y) = at.y.checked_add(dy) else { continue };
            for dx in -1..=1 {
                let Some(x) = at.x.checked_add(dx) else { continue };
                for dz in -1..=1 {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    let Some(z) = at.z.checked_add(dz) else { continue };
                    if centers.contains(&SectionPos { x, y, z }) {
                        return 1;
                    }
                }
            }
        }
    }
    // Bounds scan: only a centre inside the box
    // `at ± (best - 1)` on every axis can improve `best`
    // (Chebyshev distance is the max axis), so the box is
    // precomputed once and each centre is rejected by
    // plain `i32` comparisons — no subtraction or `abs`
    // per centre on this per-tick scan; only the rare
    // in-box survivor pays the exact three-axis
    // `abs_diff` (exact `u32` for every `i32` pair, so a
    // caller handing in extreme `SectionPos` coordinates
    // still gets the capped 7, never an overflow panic
    // or a wrapped neighbour). The box edges saturate:
    // at `i32::MAX` the high edge clamps to `i32::MAX`
    // itself (no centre stands beyond it) and the low
    // edge stays exact, so an opposite-edge centre is
    // outside the box, not wrapped into it. Measured on
    // a standalone replica of this scan (600 centres,
    // interleaved rounds, min): far-spread and
    // x-near/z-far layouts several times faster than the
    // former widened-`i64` difference scan, y-far and
    // near-cluster layouts tied, results identical.
    let mut best: u32 = 7;
    // The scan's unbeatable floor, by what the shortcuts
    // above already excluded: a probed set (> 512) missed
    // every neighbour and the centre itself, so 2; a set
    // of 17..=512 missed only the centre itself (the
    // `contains` above), so 1; a tiny set (4..=16 here,
    // plus 2..=3 with the query at an `i32` edge, the
    // direct paths above having returned the rest) skipped
    // that lookup, so a centre standing in the query
    // section may still be waiting later in iteration
    // order and the floor is 0 — stopping at a distance-1
    // neighbour there would report 1 for a query inside a
    // centre section whenever the neighbour iterated
    // first. The extra walk is bounded by the same 16
    // centres the lookup was skipped to avoid hashing.
    let floor: u32 = if probed {
        2
    } else if len > 16 {
        1
    } else {
        0
    };
    // The improving box (see above), x/z checked before
    // y: centre and query section heights are usually
    // close (beds/meeting point vs the column above
    // them), so the y edge rarely rejects, while the z
    // edge rejects the x-near villages strung along z
    // that the x edge alone let through.
    let radius = (best - 1) as i32;
    let (mut lo_x, mut hi_x) = (at.x.saturating_sub(radius), at.x.saturating_add(radius));
    let (mut lo_z, mut hi_z) = (at.z.saturating_sub(radius), at.z.saturating_add(radius));
    let (mut lo_y, mut hi_y) = (at.y.saturating_sub(radius), at.y.saturating_add(radius));
    for c in centers {
        if c.x < lo_x || c.x > hi_x || c.z < lo_z || c.z > hi_z || c.y < lo_y || c.y > hi_y {
            continue;
        }
        let d = c
            .x
            .abs_diff(at.x)
            .max(c.z.abs_diff(at.z))
            .max(c.y.abs_diff(at.y));
        if d < best {
            best = d;
            // No later centre can beat `floor` (see its
            // definition above: 2 on the probed path, the
            // cat spawner's `<= 2` boundary hit; 1 on the
            // unprobed path with the centre itself already
            // excluded, the common `is_village` (<= 1)
            // hit; 0 for a tiny set, where the centre
            // itself was never excluded), so stop instead
            // of walking every centre left in the set
            // (hundreds, on the probed path) only to
            // re-confirm it. Neighbours beyond an `i32`
            // edge were skipped by the probe, but no
            // centre can stand there, so the floor holds
            // at the edge too.
            if best <= floor {
                // `best` only ever holds 0..=7, so the cast is exact.
                return best as i32;
            }
            // Shrink the box to the new improving radius
            // (`best >= 1` here: `best == 0` returned via
            // the floor above, and radius 0 — only the
            // query section itself, the tiny-set floor-0
            // search for a centre standing in it — is
            // exact), so later centres are rejected by
            // the tighter edges, not the stale wide box.
            let radius = (best - 1) as i32;
            lo_x = at.x.saturating_sub(radius);
            hi_x = at.x.saturating_add(radius);
            lo_z = at.z.saturating_sub(radius);
            hi_z = at.z.saturating_add(radius);
            lo_y = at.y.saturating_sub(radius);
            hi_y = at.y.saturating_add(radius);
        }
    }
    best as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::position::BlockPos;

    #[test]
    fn sections_to_village_is_a_chebyshev_distance_capped_at_seven() {
        let mut centers = HashSet::new();
        assert_eq!(sections_to_village(&centers, SectionPos::new(0, 0, 0)), 7);
        centers.insert(BlockPos::new(40, 64, 40).section());
        assert_eq!(sections_to_village(&centers, SectionPos::new(2, 4, 2)), 0);
        // Diagonal neighbour is distance 1 (Chebyshev), the
        // early-exit case; a farther centre added alongside
        // must not raise it.
        assert_eq!(sections_to_village(&centers, SectionPos::new(3, 5, 3)), 1);
        centers.insert(SectionPos::new(20, 4, 2));
        assert_eq!(sections_to_village(&centers, SectionPos::new(3, 5, 3)), 1);
        assert_eq!(sections_to_village(&centers, SectionPos::new(4, 4, 2)), 2);
        assert_eq!(sections_to_village(&centers, SectionPos::new(-10, 4, 2)), 7);
        // Cap boundary: 6 is a real distance, 7 is already the
        // capped sentinel (a centre exactly 7 away and one 8
        // away are indistinguishable), on every axis.
        let mut one = HashSet::new();
        one.insert(SectionPos::new(0, 4, 0));
        assert_eq!(sections_to_village(&one, SectionPos::new(6, 4, 0)), 6);
        assert_eq!(sections_to_village(&one, SectionPos::new(7, 4, 0)), 7);
        assert_eq!(sections_to_village(&one, SectionPos::new(8, 4, 0)), 7);
        assert_eq!(sections_to_village(&one, SectionPos::new(0, -2, 0)), 6);
        assert_eq!(sections_to_village(&one, SectionPos::new(0, 4, -7)), 7);
        // The single-centre cap shortcut fires per axis in
        // x/z/y order: at/over the cap on z or y alone (x
        // near) still caps at 7, while every axis at exactly
        // 6 computes the real distance 6, not the cap.
        assert_eq!(sections_to_village(&one, SectionPos::new(0, 4, 8)), 7);
        assert_eq!(sections_to_village(&one, SectionPos::new(0, 11, 0)), 7);
        assert_eq!(sections_to_village(&one, SectionPos::new(0, -3, 0)), 7);
        assert_eq!(sections_to_village(&one, SectionPos::new(6, 10, 6)), 6);
        assert_eq!(sections_to_village(&one, SectionPos::new(6, 10, 7)), 7);
        // Empty and single-centre sets take the direct path
        // above the scan; it stays exact at the `i32` edges
        // (real 6 next to a clamped edge, capped 7 beyond
        // it and from the opposite edge).
        assert_eq!(
            sections_to_village(&HashSet::new(), SectionPos::new(i32::MAX, i32::MIN, 0)),
            7
        );
        let mut single = HashSet::new();
        single.insert(SectionPos::new(i32::MAX, 4, i32::MIN));
        assert_eq!(
            sections_to_village(&single, SectionPos::new(i32::MAX, 4, i32::MIN)),
            0
        );
        assert_eq!(
            sections_to_village(&single, SectionPos::new(i32::MAX - 6, 4, i32::MIN)),
            6
        );
        assert_eq!(
            sections_to_village(&single, SectionPos::new(i32::MAX - 7, 4, i32::MIN)),
            7
        );
        assert_eq!(
            sections_to_village(&single, SectionPos::new(i32::MIN, 4, i32::MAX)),
            7
        );
        // Two- and three-centre sets take the signed direct
        // path above the scan: exact on every axis, at the
        // cap boundary, and whichever centre iterates first
        // (fresh sets vary the hash order) — a rejection
        // threshold that failed to shrink with `best` would
        // let a farther centre mask the nearer one, and one
        // shrunk too far would lose a centre standing
        // exactly `best - 1` away.
        for _ in 0..32 {
            let mut two = HashSet::new();
            two.insert(SectionPos::new(6, 4, 0));
            two.insert(SectionPos::new(2, 6, -2));
            assert_eq!(sections_to_village(&two, SectionPos::new(0, 4, 0)), 2);
            two.remove(&SectionPos::new(2, 6, -2));
            two.insert(SectionPos::new(0, 4, -6));
            assert_eq!(sections_to_village(&two, SectionPos::new(0, 4, 0)), 6);
            let mut three = two.clone();
            three.insert(SectionPos::new(0, 11, 0));
            assert_eq!(sections_to_village(&three, SectionPos::new(0, 4, 0)), 6);
            three.insert(SectionPos::new(1, 5, 1));
            three.remove(&SectionPos::new(6, 4, 0));
            assert_eq!(three.len(), 3);
            assert_eq!(sections_to_village(&three, SectionPos::new(0, 4, 0)), 1);
            three.remove(&SectionPos::new(1, 5, 1));
            three.insert(SectionPos::new(0, 4, 0));
            assert_eq!(sections_to_village(&three, SectionPos::new(0, 4, 0)), 0);
            // At/over the cap on each axis alone, with the
            // other centres near on the remaining axes.
            let mut capped = HashSet::new();
            capped.insert(SectionPos::new(7, 4, 0));
            capped.insert(SectionPos::new(0, 4, -8));
            capped.insert(SectionPos::new(0, -3, 0));
            assert_eq!(sections_to_village(&capped, SectionPos::new(0, 4, 0)), 7);
        }
        // The signed path stays exact with centres at the
        // opposite `i32` edges (their wrapping differences
        // must reject, never read as neighbours) while the
        // query sits inside the guard, and a query at the
        // edge itself falls through to the saturating scan
        // with the same exact answers.
        let mut opposite = HashSet::new();
        opposite.insert(SectionPos::new(i32::MAX, 4, 0));
        opposite.insert(SectionPos::new(i32::MIN, 4, 0));
        opposite.insert(SectionPos::new(3, 4, 0));
        assert_eq!(sections_to_village(&opposite, SectionPos::new(0, 4, 0)), 3);
        opposite.remove(&SectionPos::new(3, 4, 0));
        assert_eq!(sections_to_village(&opposite, SectionPos::new(0, 4, 0)), 7);
        opposite.remove(&SectionPos::new(i32::MAX, 4, 0));
        opposite.insert(SectionPos::new(i32::MAX - 6, 4, 0));
        assert_eq!(
            sections_to_village(&opposite, SectionPos::new(i32::MAX, 4, 0)),
            6
        );
        assert_eq!(
            sections_to_village(&opposite, SectionPos::new(i32::MIN, 4, 0)),
            0
        );
        assert_eq!(
            sections_to_village(&opposite, SectionPos::new(i32::MIN + 7, 4, 0)),
            7
        );
        // The nearest centre wins regardless of set order, and
        // a centre far on x alone (rejected by the scan box)
        // never masks a nearer one behind it.
        let mut many = HashSet::new();
        many.insert(SectionPos::new(100, 4, 0));
        many.insert(SectionPos::new(0, 40, 0));
        many.insert(SectionPos::new(3, 4, 3));
        assert_eq!(sections_to_village(&many, SectionPos::new(0, 4, 0)), 3);
        // Extreme coordinates cap at 7 instead of overflowing.
        assert_eq!(
            sections_to_village(&centers, SectionPos::new(i32::MIN, i32::MAX, 0)),
            7
        );
        let mut far = HashSet::new();
        far.insert(SectionPos::new(i32::MIN, 0, 0));
        assert_eq!(sections_to_village(&far, SectionPos::new(i32::MAX, 0, 0)), 7);
        // The bounds scan stays exact at both `i32`
        // edges on every axis and in both directions (a
        // wrapping box edge would read the opposite
        // edge as a neighbour), and a centre at an edge
        // still reports the real 6 / capped 7 boundary
        // next to it.
        for (centre, query) in [
            (SectionPos::new(i32::MAX, 0, 0), SectionPos::new(i32::MIN, 0, 0)),
            (SectionPos::new(0, i32::MIN, 0), SectionPos::new(0, i32::MAX, 0)),
            (SectionPos::new(0, i32::MAX, 0), SectionPos::new(0, i32::MIN, 0)),
            (SectionPos::new(0, 0, i32::MIN), SectionPos::new(0, 0, i32::MAX)),
            (SectionPos::new(0, 0, i32::MAX), SectionPos::new(0, 0, i32::MIN)),
        ] {
            let mut edge = HashSet::new();
            edge.insert(centre);
            assert_eq!(sections_to_village(&edge, query), 7);
        }
        let mut edge = HashSet::new();
        edge.insert(SectionPos::new(i32::MIN, 4, i32::MAX));
        assert_eq!(
            sections_to_village(&edge, SectionPos::new(i32::MIN + 6, 4, i32::MAX)),
            6
        );
        assert_eq!(
            sections_to_village(&edge, SectionPos::new(i32::MIN + 7, 4, i32::MAX)),
            7
        );
        assert_eq!(
            sections_to_village(&edge, SectionPos::new(i32::MIN, 4, i32::MAX - 6)),
            6
        );
        assert_eq!(
            sections_to_village(&edge, SectionPos::new(i32::MIN, 4, i32::MAX - 7)),
            7
        );
        assert_eq!(BlockPos::new(-1, -17, 15).section(), SectionPos::new(-1, -2, 0));
        // Centre sets on both sides of the 16-centre lookup
        // gate return the same exact distances: at or below
        // it the scan alone answers (including distance 0,
        // which the lookup used to short-circuit, and the
        // empty set), above it the lookup answers 0 and the
        // scan the rest.
        for n in 0..=17usize {
            let mut tiny = HashSet::new();
            if n > 0 {
                tiny.insert(SectionPos::new(0, 4, 0));
                for i in 1..n {
                    tiny.insert(SectionPos::new(1000 + i as i32 * 10, 4, 1000));
                }
            }
            assert_eq!(tiny.len(), n);
            let want0 = if n == 0 { 7 } else { 0 };
            assert_eq!(sections_to_village(&tiny, SectionPos::new(0, 4, 0)), want0);
            let want1 = if n == 0 { 7 } else { 1 };
            assert_eq!(sections_to_village(&tiny, SectionPos::new(1, 5, 1)), want1);
            let want2 = if n == 0 { 7 } else { 2 };
            assert_eq!(sections_to_village(&tiny, SectionPos::new(2, 4, 0)), want2);
            assert_eq!(sections_to_village(&tiny, SectionPos::new(-10, 4, 0)), 7);
        }
        // Regression: a tiny set (<= 16, so no centre lookup
        // above the scan) holding the query section itself
        // plus seven distance-1 neighbours (and eight far
        // centres padding it to the gate) must report 0,
        // not the 1 of whichever neighbour iterates first.
        // The scan's floor there is 0, not 1; with the old
        // floor this returned 1 unless the centre happened
        // to iterate first (one order in sixteen), so repeat
        // over fresh sets (fresh hash order each) to make
        // that old failure effectively certain to surface.
        for _ in 0..32 {
            let mut tiny = HashSet::new();
            tiny.insert(SectionPos::new(0, 4, 0));
            for neighbour in [
                SectionPos::new(1, 4, 0),
                SectionPos::new(-1, 4, 0),
                SectionPos::new(0, 5, 0),
                SectionPos::new(0, 3, 0),
                SectionPos::new(0, 4, 1),
                SectionPos::new(0, 4, -1),
                SectionPos::new(1, 5, 1),
            ] {
                tiny.insert(neighbour);
            }
            for i in 0..8 {
                tiny.insert(SectionPos::new(1000 + i * 10, 4, 1000));
            }
            assert_eq!(tiny.len(), 16);
            assert_eq!(sections_to_village(&tiny, SectionPos::new(0, 4, 0)), 0);
            // And with the centre removed the same neighbours
            // still report their exact distance 1.
            tiny.remove(&SectionPos::new(0, 4, 0));
            assert_eq!(sections_to_village(&tiny, SectionPos::new(0, 4, 0)), 1);
        }
        // Centre sets on both sides of the 512 probe gate
        // return the same exact distances: below it the
        // scan alone answers (140 centres: probing would
        // cost more than scanning), above it distance 1
        // (including the dy=+-1 diagonals) is found by
        // probing, while 0/2/7 still fall through to the
        // exact scan, and a query at the i32 edge probes
        // no wrapped neighbour on the far side.
        let mut large = HashSet::new();
        for i in 0..140 {
            large.insert(SectionPos::new(1000 + i * 10, 4, 1000));
        }
        large.insert(SectionPos::new(0, 4, 0));
        assert_eq!(sections_to_village(&large, SectionPos::new(0, 4, 0)), 0);
        assert_eq!(sections_to_village(&large, SectionPos::new(1, 5, 1)), 1);
        assert_eq!(sections_to_village(&large, SectionPos::new(1, 3, -1)), 1);
        assert_eq!(sections_to_village(&large, SectionPos::new(2, 4, 0)), 2);
        assert_eq!(sections_to_village(&large, SectionPos::new(-10, 4, 0)), 7);
        let mut huge = large.clone();
        for i in 0..600 {
            huge.insert(SectionPos::new(5000 + i * 10, 4, 5000));
        }
        assert!(huge.len() > 512);
        assert_eq!(sections_to_village(&huge, SectionPos::new(0, 4, 0)), 0);
        assert_eq!(sections_to_village(&huge, SectionPos::new(1, 5, 1)), 1);
        assert_eq!(sections_to_village(&huge, SectionPos::new(1, 3, -1)), 1);
        assert_eq!(sections_to_village(&huge, SectionPos::new(2, 4, 0)), 2);
        assert_eq!(sections_to_village(&huge, SectionPos::new(-10, 4, 0)), 7);
        let mut edge = huge.clone();
        edge.insert(SectionPos::new(i32::MAX, 4, 0));
        assert_eq!(
            sections_to_village(&edge, SectionPos::new(i32::MAX, 5, 1)),
            1
        );
        assert_eq!(
            sections_to_village(&edge, SectionPos::new(i32::MAX, 4, 10)),
            7
        );
        let mut wrap = huge;
        wrap.insert(SectionPos::new(i32::MIN, 4, 0));
        assert_eq!(
            sections_to_village(&wrap, SectionPos::new(i32::MAX, 4, 0)),
            7
        );
        // Probed-path floor: a >512 set whose probe misses
        // cannot hold a centre at distance 0 or 1, so the
        // scan stops at the first distance 2 it finds (the
        // cat spawner's boundary hit) instead of walking
        // the whole set. That early exit must still report
        // the exact distance: 2 for a diagonal centre two
        // sections out on every axis, 3 — not the floor —
        // when the nearest centre is three out, and 2 at
        // the `i32` edge, where the probe skipped the
        // neighbours beyond it.
        let mut floored = HashSet::new();
        for i in 0..600 {
            floored.insert(SectionPos::new(5000 + i * 10, 4, 5000));
        }
        floored.insert(SectionPos::new(2, 6, 2));
        assert!(floored.len() > 512);
        assert_eq!(sections_to_village(&floored, SectionPos::new(0, 4, 0)), 2);
        let mut three = floored.clone();
        three.remove(&SectionPos::new(2, 6, 2));
        three.insert(SectionPos::new(3, 4, 0));
        assert_eq!(sections_to_village(&three, SectionPos::new(0, 4, 0)), 3);
        let mut edge_two = floored;
        edge_two.insert(SectionPos::new(i32::MAX - 2, 4, 0));
        assert_eq!(
            sections_to_village(&edge_two, SectionPos::new(i32::MAX, 4, 0)),
            2
        );
    }

    #[test]
    fn sections_to_village_bounds_scan_shrinks_and_saturates_exactly() {
        // Regression for the bounds scan: as `best` shrinks
        // the improving box must shrink with it, in any
        // iteration order — a stale wide box would still
        // answer correctly here, but a box shrunk one step
        // too far (radius `best - 2`, or not shrunk past a
        // distance-1 neighbour in a tiny floor-0 set, where
        // radius 0 must still admit the query section
        // itself) would lose the centre and report the
        // neighbour. Fresh sets vary the hash order.
        for _ in 0..32 {
            let mut set = HashSet::new();
            for centre in [
                SectionPos::new(6, 4, 0),
                SectionPos::new(3, 4, 3),
                SectionPos::new(1, 4, 0),
                SectionPos::new(0, 4, 0),
            ] {
                set.insert(centre);
            }
            assert_eq!(sections_to_village(&set, SectionPos::new(0, 4, 0)), 0);
            set.remove(&SectionPos::new(0, 4, 0));
            assert_eq!(sections_to_village(&set, SectionPos::new(0, 4, 0)), 1);
            set.remove(&SectionPos::new(1, 4, 0));
            assert_eq!(sections_to_village(&set, SectionPos::new(0, 4, 0)), 3);
        }
        // Each box edge rejects on its own axis: x-near but
        // z at the cap boundary, and x/z-near but y far.
        let mut one = HashSet::new();
        one.insert(SectionPos::new(0, 4, 6));
        assert_eq!(sections_to_village(&one, SectionPos::new(0, 4, 0)), 6);
        one.clear();
        one.insert(SectionPos::new(0, 4, 7));
        assert_eq!(sections_to_village(&one, SectionPos::new(0, 4, 0)), 7);
        one.clear();
        one.insert(SectionPos::new(0, 10, 0));
        assert_eq!(sections_to_village(&one, SectionPos::new(0, 4, 0)), 6);
        one.clear();
        one.insert(SectionPos::new(0, 11, 0));
        assert_eq!(sections_to_village(&one, SectionPos::new(0, 4, 0)), 7);
        // Saturating edges at both `i32` extremes: the
        // clamped edge admits the real 6 next to it, the
        // exact edge still rejects 7, and an opposite-edge
        // centre is never wrapped into the box.
        for (centre, query, want) in [
            (SectionPos::new(i32::MAX, 4, 0), SectionPos::new(i32::MAX - 6, 4, 0), 6),
            (SectionPos::new(i32::MAX, 4, 0), SectionPos::new(i32::MAX - 7, 4, 0), 7),
            (SectionPos::new(i32::MIN, 4, 0), SectionPos::new(i32::MIN + 6, 4, 0), 6),
            (SectionPos::new(i32::MIN, 4, 0), SectionPos::new(i32::MIN + 7, 4, 0), 7),
            (
                SectionPos::new(i32::MAX, 4, i32::MAX),
                SectionPos::new(i32::MAX - 6, 4, i32::MAX),
                6,
            ),
            (SectionPos::new(i32::MIN, 4, 0), SectionPos::new(i32::MAX, 4, 0), 7),
            (SectionPos::new(0, i32::MAX, 0), SectionPos::new(0, i32::MIN, 0), 7),
        ] {
            let mut edge = HashSet::new();
            edge.insert(centre);
            assert_eq!(sections_to_village(&edge, query), want);
        }
        // Probed path (> 512, probe misses): x-near/z-far
        // centres are box-rejected and the exact distance
        // behind them still wins.
        let mut huge = HashSet::new();
        for i in 0..600 {
            huge.insert(SectionPos::new((i % 7) - 3, 4, 1000 + i * 10));
        }
        huge.insert(SectionPos::new(3, 4, 3));
        assert!(huge.len() > 512);
        assert_eq!(sections_to_village(&huge, SectionPos::new(0, 4, 0)), 3);
    }

    use horizon_client::mobs::{Anim, Brain, MobType, Part};
    use horizon_world::registry::BlockStateId;
    use std::sync::Arc;

    fn test_mob_type() -> Arc<MobType> {
        Arc::new(MobType {
            shadow: None,
            id: "minecraft:cat".into(),
            species: Species::Cat,
            width: 0.6,
            height: 0.7,
            eye_height: 0.35,
            category: "misc".into(),
            max_health: 10.0,
            speed: 0.3,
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
            sounds: ["entity.cat.ambient"; 3],
            sound_overrides: Default::default(),
            food: Arc::default(),
            tempt: Arc::default(),
            passenger_attachments: Vec::new(),
        })
    }

    /// Minimal level whose `spawn_mob` lands a mob at a wrong
    /// position/facing, so the default `spawn_mob_facing` snap is
    /// what the assertions measure. `mode`: 0 = live mob pushed,
    /// 1 = a removed namesake with the same id first, then live,
    /// 2 = only the removed namesake (nothing live to snap),
    /// 3 = live mob pushed behind a pre-seeded live namesake,
    /// 4 = the live mob, then an unrelated trailing mob,
    /// 5 = only a live namesake (nothing new spawned),
    /// 6 = row 0 (pre-seeded removed) revived in place,
    /// 7 = pre-seeded dead row removed mid-spawn (the list
    /// compacts, shifting the live namesake), then live,
    /// 8 = a clone of the pre-seeded live namesake pushed
    /// (same id and same `JoinSeq`: `push` renumbers only
    /// rows that have not joined yet),
    /// 9 = two fresh live rows with the returned id (the
    /// spawn is ambiguous: neither may be snapped),
    /// 10 = one fresh row with the returned id, but dead
    /// (health 0, not yet removed),
    /// 11 = a clone of the pre-seeded live namesake inserted
    /// *before* it (same id and `JoinSeq`, earlier index),
    /// 12 = no new row; the pre-seeded live namesake is
    /// moved/changed in place (it must not be snapped),
    /// 13 = one fresh live row, but of the wrong kind
    /// (`minecraft:ocelot` for a requested cat),
    /// 14 = one fresh live row finalized persistent,
    /// whatever persistence the caller requested,
    /// 15 = an exact-key clone of the pre-seeded live
    /// namesake inserted *before* it (same join/id/
    /// position/yaw/health/variant, differing only in
    /// unkeyed state: no custom name), so neither row
    /// is identifiable as the spawn,
    /// 16 = a clone of the pre-seeded wrong-kind
    /// (ocelot) namesake re-kinded to the requested cat
    /// and inserted *before* it (same join/id/position/
    /// yaw/health/variant, differing in kind), so the
    /// spawn is identifiable and must be snapped,
    /// 17 = the pre-seeded live namesake is moved in place
    /// *and* a fresh live row is appended, so two rows
    /// stand as candidates and only the fresh row's pair
    /// is in surplus.
    struct FakeLevel {
        world: World,
        mobs: JoinList<Mob>,
        mode: u8,
        spawn_calls: usize,
    }

    impl FakeLevel {
        fn new(mode: u8) -> Self {
            Self {
                world: World::new(BlockStateId(0), 0),
                mobs: JoinList::default(),
                mode,
                spawn_calls: 0,
            }
        }
    }

    impl CustomSpawnerLevel for FakeLevel {
        fn parts(&mut self) -> SpawnerParts<'_> {
            SpawnerParts {
                world: &mut self.world,
                mobs: &mut self.mobs,
            }
        }
        fn players(&self) -> Vec<SpawnerPlayer> {
            Vec::new()
        }
        fn motion_top(&self, _x: i32, _z: i32) -> i32 {
            64
        }
        fn chunk_biome_has(&self, _tag: &str, _pos: [i32; 3]) -> bool {
            false
        }
        fn is_spawn_position_ok(&self, _e: &str, _s: Species, _p: [i32; 3]) -> bool {
            true
        }
        fn spawn_mob(
            &mut self,
            _kind: &str,
            _at: [f64; 3],
            _persistent: bool,
            _reason: spawn_rules::Reason,
        ) -> Option<u32> {
            self.spawn_calls += 1;
            let id = 7;
            if self.mode == 5 {
                // A live namesake was pre-seeded by the test;
                // this spawn adds no new mob at all.
                return Some(id);
            }
            if self.mode == 12 {
                // No new mob: the live namesake is moved and
                // hurt in place, so it no longer matches its
                // before-row but its pair is not in surplus.
                let m = self.mobs.get_mut(0).expect("pre-seeded row");
                m.position = Vec3::new(9.0, 9.0, 9.0);
                m.yaw = 123.0;
                m.health = 5.0;
                return Some(id);
            }
            if self.mode == 6 {
                // The removed row 0 is reused in place; the
                // live namesake after it is not the spawn.
                let m = self.mobs.get_mut(0).expect("pre-seeded row");
                m.removed = false;
                m.position = Vec3::new(9.0, 9.0, 9.0);
                m.yaw = 123.0;
                return Some(id);
            }
            if self.mode == 9 {
                for x in [9.0, 11.0] {
                    let mut m =
                        Mob::new(id, test_mob_type(), Vec3::new(x, 9.0, 9.0), 123.0);
                    m.needs_sync = false;
                    self.mobs.push(m);
                }
                return Some(id);
            }
            if self.mode == 10 {
                let mut m =
                    Mob::new(id, test_mob_type(), Vec3::new(9.0, 9.0, 9.0), 123.0);
                m.health = 0.0;
                m.needs_sync = false;
                self.mobs.push(m);
                return Some(id);
            }
            if self.mode == 13 {
                let mut m =
                    Mob::new(id, test_mob_type(), Vec3::new(9.0, 9.0, 9.0), 123.0);
                let mut wrong = (*test_mob_type()).clone();
                wrong.id = "minecraft:ocelot".into();
                m.kind = Arc::new(wrong);
                m.needs_sync = false;
                self.mobs.push(m);
                return Some(id);
            }
            if self.mode == 14 {
                let mut m =
                    Mob::new(id, test_mob_type(), Vec3::new(9.0, 9.0, 9.0), 123.0);
                m.persistent = true;
                m.needs_sync = false;
                self.mobs.push(m);
                return Some(id);
            }
            if self.mode == 8 {
                let mut m = self.mobs[0].clone();
                m.position = Vec3::new(9.0, 9.0, 9.0);
                m.yaw = 123.0;
                self.mobs.push(m);
                return Some(id);
            }
            if self.mode == 11 {
                let mut m = self.mobs[0].clone();
                m.position = Vec3::new(9.0, 9.0, 9.0);
                m.yaw = 123.0;
                m.needs_sync = false;
                self.mobs.insert(0, m);
                return Some(id);
            }
            if self.mode == 15 {
                // Exact-key clone: only unkeyed state
                // differs from the namesake it precedes.
                let mut m = self.mobs[0].clone();
                m.custom_name = None;
                m.needs_sync = false;
                self.mobs.insert(0, m);
                return Some(id);
            }
            if self.mode == 16 {
                let mut m = self.mobs[0].clone();
                m.kind = test_mob_type();
                m.custom_name = None;
                m.persistent = false;
                m.needs_sync = false;
                self.mobs.insert(0, m);
                return Some(id);
            }
            if self.mode == 17 {
                // The live namesake moves during the spawn
                // (its before-row no longer matches) and the
                // real spawn is appended behind it: both are
                // candidates, only the fresh row is surplus.
                let m = self.mobs.get_mut(0).expect("pre-seeded row");
                m.position = Vec3::new(5.0, 5.0, 5.0);
                m.yaw = -45.0;
                let mut m =
                    Mob::new(id, test_mob_type(), Vec3::new(9.0, 9.0, 9.0), 123.0);
                m.needs_sync = false;
                self.mobs.push(m);
                return Some(id);
            }
            if self.mode == 7 {
                // Compaction during the spawn: the pre-seeded
                // dead row 0 leaves, shifting the live namesake
                // from index 1 to index 0 before the new mob is
                // appended behind it.
                self.mobs.remove(0);
            }
            if (1..=2).contains(&self.mode) {
                let mut gone = Mob::new(id, test_mob_type(), Vec3::new(1.0, 1.0, 1.0), -90.0);
                gone.removed = true;
                self.mobs.push(gone);
            }
            if self.mode != 2 {
                let mut m = Mob::new(id, test_mob_type(), Vec3::new(9.0, 9.0, 9.0), 123.0);
                m.head_pitch = 45.0;
                m.velocity = Vec3::new(1.0, 2.0, 3.0);
                m.fall_distance = 9.0;
                m.on_ground = true;
                m.horizontal_collision = true;
                m.vertical_collision_below = true;
                // Environmental state finalized at the pre-snap
                // position (in lava, climbing, air spent): the
                // snap must not carry it to the target.
                m.climbing = true;
                m.on_climbable = true;
                m.fluids.in_water = true;
                m.fluids.in_lava = true;
                m.fluids.water = 0.5;
                m.fluids.lava = 0.5;
                m.fire_ticks = 100;
                m.air = -20;
                // Damage state from that same pre-snap spot:
                // hurt flash, a death timer on a live mob and
                // aggro memory of the pre-snap attacker.
                m.hurt_time = 10;
                m.death_time = 5;
                m.last_damage =
                    Some((horizon_client::mobs::Damage::fall(), 3));
                m.ai.last_hurt_by =
                    Some(horizon_client::mobs::Who::Player);
                m.ai.last_hurt_by_time = 7;
                m.ai.last_hurt_by_player = 100;
                // Live pursuit of that pre-snap attacker, a
                // path goal chosen there and forward input:
                // none may survive the snap either.
                m.ai.target = Some(horizon_client::mobs::Who::Player);
                m.ai.nav_target = Some([9, 9, 9]);
                m.ai.zza = 1.0;
                m.needs_sync = false;
                self.mobs.push(m);
            }
            if self.mode == 4 {
                self.mobs.push(Mob::new(
                    id + 1,
                    test_mob_type(),
                    Vec3::new(5.0, 5.0, 5.0),
                    45.0,
                ));
            }
            Some(id)
        }
    }

    #[test]
    fn spawn_mob_facing_snaps_the_live_mob_and_its_previous_copies() {
        // Mode 1: the removed namesake earlier in the list must not
        // be the one snapped.
        let mut l = FakeLevel::new(1);
        let id = l.spawn_mob_facing(
            "minecraft:cat",
            [2.5, 64.0, -3.5],
            false,
            spawn_rules::Reason::Natural,
            30.0,
        );
        assert_eq!(id, Some(7));
        assert_eq!(l.spawn_calls, 1);
        let gone = &l.mobs[0];
        assert!(gone.removed);
        assert_eq!((gone.position.x, gone.position.y, gone.position.z), (1.0, 1.0, 1.0));
        let m = &l.mobs[1];
        assert_eq!((m.position.x, m.position.y, m.position.z), (2.5, 64.0, -3.5));
        assert_eq!((m.previous.x, m.previous.y, m.previous.z), (2.5, 64.0, -3.5));
        assert_eq!((m.yaw, m.previous_yaw), (30.0, 30.0));
        assert_eq!((m.body_yaw, m.previous_body_yaw), (30.0, 30.0));
        assert_eq!((m.head_yaw, m.previous_head_yaw), (30.0, 30.0));
        assert_eq!((m.head_pitch, m.previous_head_pitch), (0.0, 0.0));
        // Spawn-finalized motion/fall must not survive the snap.
        assert_eq!((m.velocity.x, m.velocity.y, m.velocity.z), (0.0, 0.0, 0.0));
        assert_eq!(m.fall_distance, 0.0);
        // Nor may its pre-snap collision state: the snapped mob
        // has not collided with anything at the snap target.
        assert!(!m.on_ground);
        assert!(!m.horizontal_collision);
        assert!(!m.vertical_collision_below);
        // Nor may its pre-snap environmental state: the snapped
        // mob is not in lava/water, not climbing, not burning
        // and has a fresh entity's full air at the target.
        assert!(!m.climbing);
        assert!(!m.on_climbable);
        assert!(!m.fluids.in_water);
        assert!(!m.fluids.in_lava);
        assert_eq!((m.fluids.water, m.fluids.lava), (0.0, 0.0));
        assert_eq!(m.fire_ticks, 0);
        assert_eq!(m.air, 300);
        // Nor may its pre-snap damage state: no hurt flash,
        // no death timer and no aggro memory at the target.
        assert_eq!(m.hurt_time, 0);
        assert_eq!(m.death_time, 0);
        assert!(m.last_damage.is_none());
        assert!(m.ai.last_hurt_by.is_none());
        assert_eq!(m.ai.last_hurt_by_time, 0);
        assert_eq!(m.ai.last_hurt_by_player, 0);
        assert!(m.ai.target.is_none());
        assert!(m.ai.nav_target.is_none());
        assert_eq!(m.ai.zza, 0.0);
        assert!(m.needs_sync);
    }

    #[test]
    fn spawn_mob_facing_snaps_the_new_mob_not_a_live_namesake() {
        // Mode 3: a live mob with the same id already stands
        // earlier in the list; the appended spawn is the one
        // that must move, the namesake must not teleport.
        let mut l = FakeLevel::new(3);
        l.mobs
            .push(Mob::new(7, test_mob_type(), Vec3::new(1.0, 1.0, 1.0), -90.0));
        let id = l.spawn_mob_facing(
            "minecraft:cat",
            [2.5, 64.0, -3.5],
            false,
            spawn_rules::Reason::Natural,
            30.0,
        );
        assert_eq!(id, Some(7));
        let namesake = &l.mobs[0];
        assert!(!namesake.removed);
        assert_eq!(
            (namesake.position.x, namesake.position.y, namesake.position.z),
            (1.0, 1.0, 1.0)
        );
        assert_eq!(namesake.yaw, -90.0);
        let m = &l.mobs[1];
        assert_eq!((m.position.x, m.position.y, m.position.z), (2.5, 64.0, -3.5));
        assert_eq!(m.yaw, 30.0);
    }

    #[test]
    fn spawn_mob_facing_snaps_the_target_not_a_trailing_mob() {
        // Mode 4: the spawned mob is not the last row; the
        // unrelated trailing mob must not move or need sync.
        let mut l = FakeLevel::new(4);
        let id = l.spawn_mob_facing(
            "minecraft:cat",
            [2.5, 64.0, -3.5],
            false,
            spawn_rules::Reason::Natural,
            30.0,
        );
        assert_eq!(id, Some(7));
        let m = &l.mobs[0];
        assert_eq!((m.position.x, m.position.y, m.position.z), (2.5, 64.0, -3.5));
        assert_eq!(m.yaw, 30.0);
        assert!(m.needs_sync);
        let trailing = &l.mobs[1];
        assert_eq!(
            (trailing.position.x, trailing.position.y, trailing.position.z),
            (5.0, 5.0, 5.0)
        );
        assert_eq!(trailing.yaw, 45.0);
        assert!(!trailing.needs_sync);
    }

    #[test]
    fn spawn_mob_facing_refuses_non_finite_snap_without_spawning() {
        let mut l = FakeLevel::new(0);
        for (at, yaw) in [
            ([f64::NAN, 64.0, 0.0], 0.0),
            ([0.0, f64::INFINITY, 0.0], 0.0),
            ([0.0, 64.0, 0.0], f32::NAN),
            ([0.0, 64.0, 0.0], f32::NEG_INFINITY),
        ] {
            assert_eq!(
                l.spawn_mob_facing("minecraft:cat", at, false, spawn_rules::Reason::Natural, yaw),
                None
            );
        }
        assert_eq!(l.spawn_calls, 0);
        assert!(l.mobs.is_empty());
    }

    #[test]
    fn spawn_mob_facing_refuses_astronomical_snap_and_wraps_yaw() {
        // Finite but far outside the world limit: bounds/grid
        // would overflow to inf, so refuse before spawning,
        // exactly like the non-finite case.
        let mut l = FakeLevel::new(0);
        for at in [
            [1e308, 64.0, 0.0],
            [0.0, -1e308, 0.0],
            [0.0, 64.0, 30_000_001.0],
        ] {
            assert_eq!(
                l.spawn_mob_facing("minecraft:cat", at, false, spawn_rules::Reason::Natural, 0.0),
                None
            );
        }
        assert_eq!(l.spawn_calls, 0);
        assert!(l.mobs.is_empty());
        // The limit itself is a legal snap target, and an
        // out-of-range yaw wraps to the same facing instead of
        // poisoning the previous-yaw copies.
        let id = l.spawn_mob_facing(
            "minecraft:cat",
            [30_000_000.0, 64.0, -30_000_000.0],
            false,
            spawn_rules::Reason::Natural,
            450.0,
        );
        assert_eq!(id, Some(7));
        assert_eq!(l.mobs[0].position.x, 30_000_000.0);
        assert_eq!((l.mobs[0].yaw, l.mobs[0].previous_yaw), (90.0, 90.0));
        assert_eq!(l.mobs[0].head_yaw, 90.0);
    }

    #[test]
    fn spawn_mob_facing_never_teleports_a_pre_existing_namesake() {
        // Mode 5: the only live mob with the returned id
        // already stood there before the spawn, which added
        // nothing; it must not move and no success is claimed.
        let mut l = FakeLevel::new(5);
        l.mobs
            .push(Mob::new(7, test_mob_type(), Vec3::new(1.0, 1.0, 1.0), -90.0));
        assert_eq!(
            l.spawn_mob_facing(
                "minecraft:cat",
                [2.5, 64.0, -3.5],
                false,
                spawn_rules::Reason::Natural,
                30.0,
            ),
            None
        );
        assert_eq!(l.mobs[0].position.x, 1.0);
        assert_eq!(l.mobs[0].yaw, -90.0);
    }

    #[test]
    fn spawn_mob_facing_never_snaps_a_moved_namesake_when_nothing_spawned() {
        // Mode 12: the spawn added no live row, but moved and
        // hurt the pre-existing live namesake, so it no longer
        // matches its before-row and stands as the sole
        // candidate. Its `(join, id)` pair is not in surplus,
        // so it is a bystander, not the spawn: no snap, no
        // success claimed, and it stays where the spawn left
        // it (not teleported to the snap target).
        let mut l = FakeLevel::new(12);
        l.mobs
            .push(Mob::new(7, test_mob_type(), Vec3::new(1.0, 1.0, 1.0), -90.0));
        assert_eq!(
            l.spawn_mob_facing(
                "minecraft:cat",
                [2.5, 64.0, -3.5],
                false,
                spawn_rules::Reason::Natural,
                30.0,
            ),
            None
        );
        assert_eq!(l.spawn_calls, 1);
        assert_eq!(l.mobs.len(), 1);
        assert_eq!(
            (l.mobs[0].position.x, l.mobs[0].position.y, l.mobs[0].position.z),
            (9.0, 9.0, 9.0)
        );
        assert_eq!(l.mobs[0].yaw, 123.0);
        assert_eq!(l.mobs[0].health, 5.0);
    }

    #[test]
    fn spawn_mob_facing_snaps_the_spawn_beside_a_moved_namesake() {
        // Mode 17: the spawn moved the pre-existing live
        // namesake in place and appended the real spawn, so
        // both rows stand as candidates (neither matches a
        // before-row). Only the fresh row's `(join, id)`
        // pair is in surplus, so it alone is snapped; the
        // moved namesake is a bystander and stays where the
        // spawn left it, not teleported to the snap target.
        let mut l = FakeLevel::new(17);
        l.mobs
            .push(Mob::new(7, test_mob_type(), Vec3::new(1.0, 1.0, 1.0), -90.0));
        assert_eq!(
            l.spawn_mob_facing(
                "minecraft:cat",
                [2.5, 64.0, -3.5],
                false,
                spawn_rules::Reason::Natural,
                30.0,
            ),
            Some(7)
        );
        assert_eq!(l.spawn_calls, 1);
        assert_eq!(l.mobs.len(), 2);
        assert_eq!(
            (l.mobs[0].position.x, l.mobs[0].position.y, l.mobs[0].position.z),
            (5.0, 5.0, 5.0)
        );
        assert_eq!(l.mobs[0].yaw, -45.0);
        assert_eq!(
            (l.mobs[1].position.x, l.mobs[1].position.y, l.mobs[1].position.z),
            (2.5, 64.0, -3.5)
        );
        assert_eq!(l.mobs[1].yaw, 30.0);
        assert!(l.mobs[1].needs_sync);
    }

    #[test]
    fn spawn_mob_facing_snaps_a_reused_removed_row_not_the_namesake() {
        // Mode 6: the spawn revives the removed row 0 in
        // place; the live namesake behind it must not move.
        let mut l = FakeLevel::new(6);
        let mut gone = Mob::new(7, test_mob_type(), Vec3::new(1.0, 1.0, 1.0), -90.0);
        gone.removed = true;
        l.mobs.push(gone);
        l.mobs
            .push(Mob::new(7, test_mob_type(), Vec3::new(3.0, 3.0, 3.0), -45.0));
        let id = l.spawn_mob_facing(
            "minecraft:cat",
            [2.5, 64.0, -3.5],
            false,
            spawn_rules::Reason::Natural,
            30.0,
        );
        assert_eq!(id, Some(7));
        assert_eq!(
            (l.mobs[0].position.x, l.mobs[0].position.y, l.mobs[0].position.z),
            (2.5, 64.0, -3.5)
        );
        assert_eq!(l.mobs[0].yaw, 30.0);
        assert_eq!(l.mobs[1].position.x, 3.0);
        assert_eq!(l.mobs[1].yaw, -45.0);
    }

    #[test]
    fn spawn_mob_facing_reports_none_when_no_live_mob_to_snap() {
        let mut l = FakeLevel::new(2);
        assert_eq!(
            l.spawn_mob_facing(
                "minecraft:cat",
                [2.5, 64.0, -3.5],
                false,
                spawn_rules::Reason::Natural,
                30.0,
            ),
            None
        );
        // The removed namesake was not snapped either.
        assert_eq!(l.mobs[0].position.x, 1.0);
    }

    #[test]
    fn spawn_mob_facing_survives_compaction_during_spawn() {
        // Mode 7: the spawn removes the dead row 0, shifting
        // the live namesake to index 0 and appending the new
        // mob at index 1 — the exact layout an index-keyed
        // before-snapshot misreads as "namesake is fresh,
        // spawn is the old row". Join identity must snap the
        // appended mob and leave the namesake standing.
        let mut l = FakeLevel::new(7);
        let mut gone = Mob::new(8, test_mob_type(), Vec3::new(0.0, 0.0, 0.0), 0.0);
        gone.removed = true;
        l.mobs.push(gone);
        l.mobs
            .push(Mob::new(7, test_mob_type(), Vec3::new(1.0, 1.0, 1.0), -90.0));
        let id = l.spawn_mob_facing(
            "minecraft:cat",
            [2.5, 64.0, -3.5],
            false,
            spawn_rules::Reason::Natural,
            30.0,
        );
        assert_eq!(id, Some(7));
        assert_eq!(l.mobs.len(), 2);
        let namesake = &l.mobs[0];
        assert_eq!(
            (namesake.position.x, namesake.position.y, namesake.position.z),
            (1.0, 1.0, 1.0)
        );
        assert_eq!(namesake.yaw, -90.0);
        let m = &l.mobs[1];
        assert_eq!((m.position.x, m.position.y, m.position.z), (2.5, 64.0, -3.5));
        assert_eq!(m.yaw, 30.0);
        assert!(m.needs_sync);
    }

    #[test]
    fn spawn_mob_facing_snaps_a_cloned_row_sharing_the_namesakes_join() {
        // Mode 8: the spawn pushes a clone of the live
        // namesake — same id, same JoinSeq, because
        // `JoinList::push` renumbers only unjoined rows. A
        // set-keyed before-snapshot sees no fresh row and
        // reports the successful spawn as failed; counting
        // multiplicity finds the surplus row and snaps it,
        // leaving the namesake standing.
        let mut l = FakeLevel::new(8);
        l.mobs
            .push(Mob::new(7, test_mob_type(), Vec3::new(1.0, 1.0, 1.0), -90.0));
        let id = l.spawn_mob_facing(
            "minecraft:cat",
            [2.5, 64.0, -3.5],
            false,
            spawn_rules::Reason::Natural,
            30.0,
        );
        assert_eq!(id, Some(7));
        assert_eq!(l.mobs.len(), 2);
        assert_eq!(l.mobs[0].join, l.mobs[1].join);
        let namesake = &l.mobs[0];
        assert_eq!(
            (namesake.position.x, namesake.position.y, namesake.position.z),
            (1.0, 1.0, 1.0)
        );
        assert_eq!(namesake.yaw, -90.0);
        let m = &l.mobs[1];
        assert_eq!((m.position.x, m.position.y, m.position.z), (2.5, 64.0, -3.5));
        assert_eq!(m.yaw, 30.0);
        assert!(m.needs_sync);
    }

    #[test]
    fn spawn_mob_facing_snaps_a_clone_inserted_before_its_namesake() {
        // Mode 11: the cloned spawn row (same id, same
        // JoinSeq) lands at index 0, ahead of the live
        // namesake it was cloned from. Pair-counting alone
        // consumes the namesake's before-count on the clone
        // and then reads the namesake as the surplus row,
        // teleporting it; the before-row key must instead
        // recognise the namesake standing where it stood and
        // snap the inserted clone.
        let mut l = FakeLevel::new(11);
        l.mobs
            .push(Mob::new(7, test_mob_type(), Vec3::new(1.0, 1.0, 1.0), -90.0));
        let id = l.spawn_mob_facing(
            "minecraft:cat",
            [2.5, 64.0, -3.5],
            false,
            spawn_rules::Reason::Natural,
            30.0,
        );
        assert_eq!(id, Some(7));
        assert_eq!(l.mobs.len(), 2);
        assert_eq!(l.mobs[0].join, l.mobs[1].join);
        let m = &l.mobs[0];
        assert_eq!((m.position.x, m.position.y, m.position.z), (2.5, 64.0, -3.5));
        assert_eq!(m.yaw, 30.0);
        assert!(m.needs_sync);
        let namesake = &l.mobs[1];
        assert_eq!(
            (namesake.position.x, namesake.position.y, namesake.position.z),
            (1.0, 1.0, 1.0)
        );
        assert_eq!(namesake.yaw, -90.0);
        assert!(!namesake.needs_sync);
    }

    #[test]
    fn spawn_mob_facing_snaps_neither_row_of_an_exact_clone() {
        // Mode 15: the cloned spawn row matches the live
        // namesake on every key field (join/id/position/
        // yaw/health/variant) and lands before it, differing
        // only in unkeyed state (no custom name). Iteration
        // order alone would consume the before-count on the
        // clone and read the namesake as the surplus row,
        // teleporting the named, persistent bystander to
        // the snap target and reporting it as the spawn.
        // Neither physical row is identifiable, so the
        // facing spawn fails and both stand where they were.
        let mut l = FakeLevel::new(15);
        let mut namesake =
            Mob::new(7, test_mob_type(), Vec3::new(1.0, 1.0, 1.0), -90.0);
        namesake.custom_name = Some("namesake".into());
        namesake.persistent = true;
        l.mobs.push(namesake);
        assert_eq!(
            l.spawn_mob_facing(
                "minecraft:cat",
                [2.5, 64.0, -3.5],
                false,
                spawn_rules::Reason::Natural,
                30.0,
            ),
            None
        );
        assert_eq!(l.spawn_calls, 1);
        assert_eq!(l.mobs.len(), 2);
        assert_eq!(l.mobs[0].join, l.mobs[1].join);
        for m in l.mobs.iter() {
            assert_eq!(
                (m.position.x, m.position.y, m.position.z),
                (1.0, 1.0, 1.0)
            );
            assert_eq!(m.yaw, -90.0);
            assert!(m.persistent);
            assert!(!m.needs_sync);
        }
        assert_eq!(l.mobs[0].custom_name, None);
        assert_eq!(l.mobs[1].custom_name.as_deref(), Some("namesake"));
    }

    #[test]
    fn spawn_mob_facing_snaps_a_spawn_cloned_from_a_wrong_kind_namesake() {
        // Mode 16: the spawn row is a clone of the live
        // ocelot namesake re-kinded to the requested cat,
        // inserted before it, standing exactly where the
        // namesake stands (same join/id/position/yaw/
        // health/variant). Without kind in the row key
        // the clone consumed the namesake's before-count,
        // the namesake read as the surplus candidate, and
        // the exact-clone check reported the identifiable
        // spawn as failed (`None`, cat left unsnapped).
        // The cat row must snap; the named, persistent
        // ocelot bystander must not move.
        let mut l = FakeLevel::new(16);
        let mut namesake =
            Mob::new(7, test_mob_type(), Vec3::new(1.0, 1.0, 1.0), -90.0);
        let mut wrong = (*test_mob_type()).clone();
        wrong.id = "minecraft:ocelot".into();
        namesake.kind = Arc::new(wrong);
        namesake.custom_name = Some("namesake".into());
        namesake.persistent = true;
        l.mobs.push(namesake);
        assert_eq!(
            l.spawn_mob_facing(
                "minecraft:cat",
                [2.5, 64.0, -3.5],
                false,
                spawn_rules::Reason::Natural,
                30.0,
            ),
            Some(7)
        );
        assert_eq!(l.spawn_calls, 1);
        assert_eq!(l.mobs.len(), 2);
        assert_eq!(l.mobs[0].join, l.mobs[1].join);
        let m = &l.mobs[0];
        assert_eq!(m.kind.id, "minecraft:cat");
        assert_eq!(
            (m.position.x, m.position.y, m.position.z),
            (2.5, 64.0, -3.5)
        );
        assert_eq!(m.yaw, 30.0);
        assert!(!m.persistent);
        assert!(m.needs_sync);
        let namesake = &l.mobs[1];
        assert_eq!(namesake.kind.id, "minecraft:ocelot");
        assert_eq!(
            (namesake.position.x, namesake.position.y, namesake.position.z),
            (1.0, 1.0, 1.0)
        );
        assert_eq!(namesake.yaw, -90.0);
        assert!(namesake.persistent);
        assert_eq!(namesake.custom_name.as_deref(), Some("namesake"));
        assert!(!namesake.needs_sync);
    }

    #[test]
    fn spawn_mob_facing_snaps_neither_of_two_ambiguous_fresh_rows() {
        // Mode 9: the spawn left two fresh live rows with the
        // returned id. Guessing either would teleport a
        // bystander half the time, so the facing spawn fails
        // and both rows stand exactly where they spawned
        // (the caller must not blindly retry: a mob — here
        // two — already stands unsnapped).
        let mut l = FakeLevel::new(9);
        assert_eq!(
            l.spawn_mob_facing(
                "minecraft:cat",
                [2.5, 64.0, -3.5],
                false,
                spawn_rules::Reason::Natural,
                30.0,
            ),
            None
        );
        assert_eq!(l.spawn_calls, 1);
        assert_eq!(l.mobs.len(), 2);
        assert_eq!(l.mobs[0].position.x, 9.0);
        assert_eq!(l.mobs[1].position.x, 11.0);
        assert_eq!((l.mobs[0].yaw, l.mobs[1].yaw), (123.0, 123.0));
        assert!(!l.mobs[0].needs_sync);
        assert!(!l.mobs[1].needs_sync);
    }

    #[test]
    fn spawn_mob_facing_never_snaps_or_reports_a_dead_spawn() {
        // Mode 10: the fresh row is not removed yet, but its
        // health is spent. Snapping it and reporting `Some`
        // would hand the caller a corpse as a usable mob.
        let mut l = FakeLevel::new(10);
        assert_eq!(
            l.spawn_mob_facing(
                "minecraft:cat",
                [2.5, 64.0, -3.5],
                false,
                spawn_rules::Reason::Natural,
                30.0,
            ),
            None
        );
        assert_eq!(l.spawn_calls, 1);
        assert_eq!(l.mobs[0].position.x, 9.0);
        assert_eq!(l.mobs[0].yaw, 123.0);
        assert!(!l.mobs[0].needs_sync);
        // The mirror case: a pre-existing corpse namesake
        // must not mask the fresh live spawn behind it.
        let mut l = FakeLevel::new(0);
        let mut corpse = Mob::new(7, test_mob_type(), Vec3::new(1.0, 1.0, 1.0), -90.0);
        corpse.health = f32::NAN;
        l.mobs.push(corpse);
        assert_eq!(
            l.spawn_mob_facing(
                "minecraft:cat",
                [2.5, 64.0, -3.5],
                false,
                spawn_rules::Reason::Natural,
                30.0,
            ),
            Some(7)
        );
        assert_eq!(l.mobs[0].position.x, 1.0);
        assert_eq!(l.mobs[0].yaw, -90.0);
        assert_eq!(
            (l.mobs[1].position.x, l.mobs[1].position.y, l.mobs[1].position.z),
            (2.5, 64.0, -3.5)
        );
        assert_eq!(l.mobs[1].yaw, 30.0);
    }

    #[test]
    fn spawn_mob_facing_never_snaps_or_reports_a_wrong_kind_spawn() {
        // Mode 13: the fresh live row carries the returned id
        // but finalized as an ocelot, not the requested cat.
        // Snapping it and reporting `Some` would hand the
        // caller the wrong mob for its cat-specific fix-ups.
        let mut l = FakeLevel::new(13);
        assert_eq!(
            l.spawn_mob_facing(
                "minecraft:cat",
                [2.5, 64.0, -3.5],
                false,
                spawn_rules::Reason::Natural,
                30.0,
            ),
            None
        );
        assert_eq!(l.spawn_calls, 1);
        assert_eq!(l.mobs[0].kind.id, "minecraft:ocelot");
        assert_eq!(l.mobs[0].position.x, 9.0);
        assert_eq!(l.mobs[0].yaw, 123.0);
        assert!(!l.mobs[0].needs_sync);
    }

    #[test]
    fn spawn_mob_facing_enforces_the_requested_persistence() {
        // The spawn finalized non-persistent (mode 0) but the
        // caller asked for a persistent mob (the hut cat):
        // the snapped mob must carry the requested flag, or
        // it despawns like an ordinary village cat.
        let mut l = FakeLevel::new(0);
        assert_eq!(
            l.spawn_mob_facing(
                "minecraft:cat",
                [2.5, 64.0, -3.5],
                true,
                spawn_rules::Reason::Natural,
                30.0,
            ),
            Some(7)
        );
        assert!(l.mobs[0].persistent);
        // Mirror: the spawn finalized persistent (mode 14)
        // but the caller asked for non-persistent (the
        // village cat): the flag is cleared on the snap.
        let mut l = FakeLevel::new(14);
        assert_eq!(
            l.spawn_mob_facing(
                "minecraft:cat",
                [2.5, 64.0, -3.5],
                false,
                spawn_rules::Reason::Natural,
                30.0,
            ),
            Some(7)
        );
        assert!(!l.mobs[0].persistent);
        assert_eq!(
            (l.mobs[0].position.x, l.mobs[0].position.y, l.mobs[0].position.z),
            (2.5, 64.0, -3.5)
        );
    }

    #[test]
    fn spawn_mob_facing_wraps_the_yaw_seam() {
        // +180 is the same facing as -180 and wraps to it;
        // -180 itself is already normal and stays bit-exact.
        // Regression: one ulp either side of the seam wraps
        // to the representable value just inside the opposite
        // side, never to +180 (outside [-180, 180)); and a
        // huge finite yaw wraps to its true facing instead
        // of the opposite one — the old `(yaw + 180)` form
        // absorbed the +180 at that magnitude and then
        // subtracted it anyway (3e38 came out -28, not 152).
        let below_seam = f32::from_bits((-180.0f32).to_bits() + 1);
        let above_seam = f32::from_bits((180.0f32).to_bits() + 1);
        for (yaw, want) in [
            (180.0, -180.0),
            (-180.0, -180.0),
            (540.0, -180.0),
            (below_seam, f32::from_bits((180.0f32).to_bits() - 1)),
            (above_seam, f32::from_bits((-180.0f32).to_bits() - 1)),
            (3.0e38, 152.0),
            (-3.0e38, -152.0),
            (1.0e12, 144.0),
            (-1.0e12, -144.0),
        ] {
            let mut l = FakeLevel::new(0);
            assert_eq!(
                l.spawn_mob_facing(
                    "minecraft:cat",
                    [2.5, 64.0, -3.5],
                    false,
                    spawn_rules::Reason::Natural,
                    yaw,
                ),
                Some(7)
            );
            assert_eq!((l.mobs[0].yaw, l.mobs[0].previous_yaw), (want, want));
        }
    }
}
