//! Bedrock status (live): `Player::stats` in Bedrock `src/player.rs`
//! is the sole owner of the per-player counters (the old local
//! `time_since_rest_ticks` duplicate is deleted). `tick_survival`
//! feeds the tick counters (play/total/death/sneak/rest via
//! `add_tick_mask`), death feeds `deaths` + `reset_death_timers`,
//! sleep/respawn reset `time_since_rest`, jump feeds `jump`,
//! movement awards (`movement_statistics::check_bedrock`'s outcome
//! in `tick_survival`) feed the custom movement counters via
//! `add`, a survival block break feeds `mined` (an air/cave/
//! void-air cell is no block broken, as at the pickup site
//! below), item pickup feeds
//! `picked_up` with Horizon `ItemEntity.playerTouch`'s orgCount
//! (the stack count before the inventory add, not the amount
//! that fit; an empty/air (cave/void spellings too) or
//! negative-count stack is no pickup, as at the other award
//! sites below), and a player throw
//! (stack-request `Drop` / legacy transaction world-drop, never
//! death/container/overflow spill)
//! feeds `dropped` + custom `drop` via `award_player_drop`,
//! Horizon's `ServerPlayer.drop` award, and taking a crafting
//! result (grid container 14 only, never smithing/stonecutting/
//! crafter-block output) feeds `crafted` via `award_crafted`,
//! Horizon's `ResultSlot.onTake` award, and a shield block
//! (`Player::apply_shield_block`'s hurt closure, before the wear
//! so a breaking shield still counts) feeds `used` via
//! `award_item_used`, Horizon `BlocksAttacks.hurtBlockingItem`'s
//! `ITEM_USED` award, which the inventory adapter left a no-op
//! for want of a stat owner. The counters persist
//! in the Bedrock player record (`stats` KV / `velors:stats` NBT, the
//! `to_json`/`from_json` shape) and reload on join; a legacy
//! `time-since-rest`/`timeSinceRest` save migrates into
//! `minecraft:custom`/`minecraft:time_since_rest`. Not yet fed:
//! non-shield used, broken/killed counters, the
//! phantom-spawner countdown, and scoreboard dirty/event delivery
//! (events are cleared each survival tick so they cannot grow
//! unbounded); the Java `players/stats/<uuid>.json` file helpers,
//! phantom-spawner countdown, dirty/diff delivery and snapshot
//! surfaces below have no Bedrock production caller and are
//! private `#[cfg(test)]` (not fabricated as live), as is
//! their `valid_path_segment` helper. `get` likewise has no
//! production caller; it stays `pub` only because root-crate
//! tests in `src/player.rs` read counters through it, which a
//! `#[cfg(test)]`/`pub(crate)` demotion in this crate would not
//! reach. `set_received` is live (`from_json`, and the legacy
//! migration in `src/persistence.rs`).
//! Player statistics (`ServerStatsCounter`): the custom counters, blocks
//! mined, items used/crafted/broken/picked up/dropped and mobs killed or
//! killed by, saved to `players/stats/<uuid>.json`.
#[cfg(test)]
use horizon_core::random::RandomSource;
#[cfg(test)]
use std::path::{Path, PathBuf};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

const TICK_KEYS: [&str; 5] = [
    "minecraft:play_time",
    "minecraft:total_world_time",
    "minecraft:time_since_death",
    "minecraft:sneak_time",
    "minecraft:time_since_rest",
];
const TICK_MASK: u8 = (1 << TICK_KEYS.len()) - 1;

#[inline]
fn tick_index(ty: &str, key: &str) -> Option<usize> {
    if ty != "minecraft:custom" {
        return None;
    }
    match key {
        "minecraft:play_time" => Some(0),
        "minecraft:total_world_time" => Some(1),
        "minecraft:time_since_death" => Some(2),
        "minecraft:sneak_time" => Some(3),
        "minecraft:time_since_rest" => Some(4),
        _ => None,
    }
}

/// The nine movement counters in stored form, by bit: the
/// bit names the counter's inline slot
/// (`Stats::movement_counters`) and its dirty entry
/// (`Stats::movement_dirty`), so the per-tick award lands
/// and re-marks dirty with no BTree lookup at either map
/// level, as the tick counters already do.
const MOVEMENT_KEYS: [&str; 9] = [
    "minecraft:walk_one_cm",
    "minecraft:sprint_one_cm",
    "minecraft:crouch_one_cm",
    "minecraft:swim_one_cm",
    "minecraft:climb_one_cm",
    "minecraft:fly_one_cm",
    "minecraft:aviate_one_cm",
    "minecraft:walk_on_water_one_cm",
    "minecraft:walk_under_water_one_cm",
];

/// The per-tick movement award's key (`add("custom", stat.name(),
/// amount)` in `tick_survival`) is one of the nine `*_one_cm`
/// names, each already known canonical and valid and none a tick
/// counter: its stored form is a static string, so the award
/// pays neither the `is_valid_path` scan, the `namespaced` copy
/// (with its `:` scan and UTF-8 revalidation) nor the
/// `tick_index` match the general custom fast path below pays.
/// The length gate (the nine names are 10–13, 20 or 23 bytes)
/// keeps every other custom key (`jump`, `deaths`, `drop`, the
/// tick keys) to that one check before falling through to
/// `custom_canonical_key` and the existing paths unchanged.
/// The bit rides along so the
/// award lands on the counter's inline slot and marks
/// `movement_dirty`, with no map walk at either level.
#[inline]
fn movement_canonical_key(key: &str) -> Option<(&'static str, u16)> {
    if !matches!(key.len(), 10..=13 | 20 | 23) {
        return None;
    }
    let idx = match key {
        "walk_one_cm" => 0,
        "sprint_one_cm" => 1,
        "crouch_one_cm" => 2,
        "swim_one_cm" => 3,
        "climb_one_cm" => 4,
        "fly_one_cm" => 5,
        "aviate_one_cm" => 6,
        "walk_on_water_one_cm" => 7,
        "walk_under_water_one_cm" => 8,
        _ => return None,
    };
    Some((MOVEMENT_KEYS[idx], 1 << idx))
}

/// The bit of a movement counter in stored form, 0 for any
/// other key: it names the counter's inline slot and dirty
/// entry (`Stats::movement_counters`/`movement_dirty`), so
/// every site that can land on a movement counter by a
/// spelling other than the per-tick award's bare name (the
/// general `add`, `reset`, `set_received`, `from_json`,
/// `raw_get`) finds the one counter through it instead of
/// splitting it into the map. The length gate (the nine
/// stored names are 20–23, 30 or 33 bytes) keeps the other
/// custom counters (`minecraft:jump`, `minecraft:drop`,
/// `minecraft:deaths`) to that one check before the scan.
fn movement_dirty_bit(key: &str) -> u16 {
    if !matches!(key.len(), 20..=23 | 30 | 33) {
        return 0;
    }
    MOVEMENT_KEYS
        .iter()
        .position(|k| *k == key)
        .map_or(0, |idx| 1 << idx)
}

/// The other custom counters fed by bare name (`jump` per
/// jump, `deaths` per death, `drop` by its bare spelling,
/// and the five tick counters by theirs): each is already
/// known canonical and valid, so its stored form is a
/// static string and the award pays neither the
/// `is_valid_path` scan, the `namespaced` stack copy nor
/// the `tick_index` match the general custom fast path
/// below pays, as the movement names above already do.
/// The length gate (the names are 4, 6, 9, 10, 15 or 16
/// bytes) keeps every other bare custom key to that one
/// check before falling through unchanged; a tick name
/// carries its inline slot, the rest no tick slot.
#[inline]
fn custom_canonical_key(key: &str) -> Option<(&'static str, Option<usize>)> {
    if !matches!(key.len(), 4 | 6 | 9 | 10 | 15 | 16) {
        return None;
    }
    Some(match key {
        "jump" => ("minecraft:jump", None),
        "deaths" => ("minecraft:deaths", None),
        "drop" => ("minecraft:drop", None),
        "play_time" => (TICK_KEYS[0], Some(0)),
        "total_world_time" => (TICK_KEYS[1], Some(1)),
        "time_since_death" => (TICK_KEYS[2], Some(2)),
        "sneak_time" => (TICK_KEYS[3], Some(3)),
        "time_since_rest" => (TICK_KEYS[4], Some(4)),
        _ => return None,
    })
}

/// `stats[type][key]`, with `type` and `key` namespaced ids.
#[derive(Default)]
pub struct Stats {
    values: BTreeMap<String, BTreeMap<String, i32>>,
    tick_counters: [i32; 5],
    tick_present: u8,
    tick_dirty: u8,
    /// The nine movement counters inline, by `MOVEMENT_KEYS`
    /// bit, as the tick counters are: the per-tick movement
    /// award lands on its slot directly instead of walking
    /// the `values` BTree at both levels (type, then key)
    /// every tick for every moving player. `values` never
    /// holds a `minecraft:custom` movement key; every other
    /// spelling or site reaches the slot through
    /// `movement_dirty_bit`, and `to_json`/`type_map`/
    /// `merged_values` merge the present slots back into the
    /// custom map. The same key under another type is an
    /// ordinary map counter.
    movement_counters: [i32; 9],
    movement_present: u16,
    /// Movement counters changed since the client was last sent
    /// them, by `MOVEMENT_KEYS` bit (see there); merged into the
    /// dirty set by `take_dirty`, cleared with it and by
    /// `load_from`, and per counter by `set_received`.
    movement_dirty: u16,
    loaded: bool,
    /// Ticks until the phantom spawner runs again.
    phantom_tick: i32,
    /// Statistic changes (type, key, amount; `None` = reset) for the
    /// scoreboard criteria to follow.
    pub events: Vec<(String, String, Option<i32>)>,
    /// Changed since the client was last sent them (`StatsCounter`'s dirty
    /// set), by type.
    dirty: BTreeMap<String, BTreeSet<String>>,
}

/// `minecraft:` and `name`, given to `f` from the stack when short: some
/// counters go up every tick for every player, and they are found without
/// a string made for each. An already-namespaced id (the form stored in
/// the file and taken by `set_received`/`type_map`) passes through as-is,
/// as `Identifier::parse` reads it, instead of gaining a second
/// `minecraft:` prefix; a leading `:` takes the default namespace.
fn namespaced<T>(name: &str, f: impl FnOnce(&str) -> T) -> T {
    // A leading `:` takes the default namespace from the same
    // stack buffer as a bare name (`minecraft` + `:path`), where
    // it paid a `format!` allocation on every call; only a name
    // already carrying its namespace passes through, and only an
    // over-long name allocates.
    let prefix = if name.starts_with(':') {
        "minecraft"
    } else if name.contains(':') {
        return f(name);
    } else {
        "minecraft:"
    };
    let mut buf = [0u8; 96];
    let len = prefix.len() + name.len();
    if len > buf.len() {
        return f(&format!("{prefix}{name}"));
    }
    buf[..prefix.len()].copy_from_slice(prefix.as_bytes());
    buf[prefix.len()..len].copy_from_slice(name.as_bytes());
    // Two strings one after the other are one.
    f(std::str::from_utf8(&buf[..len]).unwrap_or_default())
}

/// A stored-form id (`namespace:path`, as `to_json` writes it) is a
/// counter name only when both halves are identifier halves:
/// namespace `[a-z0-9_.-]` and not the lone `..`, path
/// `[a-z0-9/._-]` and non-empty (no Horizon stat has an empty
/// path, and `Identifier::parse("minecraft:")` refuses that form,
/// so it could never survive a save/reload round trip). Anything
/// else can never
/// be a Horizon `Stat` (its type and key are registry identifiers),
/// and storing it would only lose it on reload: `from_json` drops
/// non-identifiers. So `add`/`reset`/`set_received` refuse it
/// outright, with no counter, event or dirty entry.
fn valid_canonical(id: &str) -> bool {
    // The stored form production actually carries is
    // `minecraft:<path>` (award/mined/picked-up keys, a saved
    // file's type and key): its namespace is known valid, so
    // only the path is scanned, where the general form below
    // also pays the `split_once` scan for the colon and the
    // namespace charset scan over the same nine bytes. Any
    // other id falls through unchanged after the prefix
    // compare's first mismatching byte.
    if let Some(path) = id.strip_prefix("minecraft:") {
        return !path.is_empty() && horizon_core::identifier::Identifier::is_valid_path(path);
    }
    let Some((namespace, path)) = id.split_once(':') else {
        return false;
    };
    !namespace.is_empty()
        && !path.is_empty()
        && horizon_core::identifier::Identifier::is_valid_namespace(namespace)
        && horizon_core::identifier::Identifier::is_valid_path(path)
}

/// Whether a canonical pair may name a counter: a tick pair is
/// two known-valid ids and needs neither identifier scan, and
/// the custom type alone is known-valid too, so the per-tick
/// movement awards (`minecraft:custom` with a non-tick key)
/// scan only the key. Every other pair scans both ids.
#[inline]
fn valid_counter_pair(ty: &str, key: &str, tick: Option<usize>) -> bool {
    tick.is_some()
        || ((ty == "minecraft:custom" || valid_canonical(ty)) && valid_canonical(key))
}

/// An id as a stats file or snapshot carries it, in stored form:
/// already-canonical ids pass through borrowed (the form
/// `to_json` writes, so a load allocates no owned copy of a type
/// or of a tick/movement key it only classifies into its inline
/// slot and drops; a map counter's key is owned once, when it is
/// stored), bare and `:path` forms read as `Identifier::parse`
/// reads them, and non-identifiers (the empty path included:
/// `try_parse("")` makes `minecraft:`, which no stat names) are
/// None.
fn parse_stored_id(id: &str) -> Option<Cow<'_, str>> {
    if valid_canonical(id) {
        return Some(Cow::Borrowed(id));
    }
    let parsed = horizon_core::identifier::Identifier::try_parse(id)?.to_string();
    valid_canonical(&parsed).then_some(Cow::Owned(parsed))
}

/// The empty stack's item ids in stored form: `air` and its
/// cave/void spellings, which have no item form of their own
/// (Horizon `ItemStack.isEmpty`; the equipment owner's judge
/// reads the same three as empty, at any count). A modded
/// `custom:air` is a real item and not among them.
fn is_empty_item_id(id: &str) -> bool {
    matches!(
        id,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    )
}

/// An item an award may name: a real identifier in stored form,
/// and not the empty stack in any form `Identifier::parse`
/// reads (`air`, `:cave_air` and `minecraft:void_air` are the
/// one empty stack). Gating the awards on this, rather than
/// on the raw string, keeps a `:air` throw from awarding
/// `dropped`/`drop` for the empty stack and a non-identifier
/// (`Stone`) from awarding the custom `drop` half of a throw
/// whose `dropped` half `add` refuses. The award itself runs
/// inside the same canonicalisation (`f` gets the stored-form
/// id), so an award site does not pay a second `namespaced`
/// pass and identifier scan in `add` for a pair already known
/// canonical and valid.
fn with_awardable_item(item: &str, f: impl FnOnce(&str)) {
    namespaced(item, |id| {
        if valid_canonical(id) && !is_empty_item_id(id) {
            f(id);
        }
    });
}

/// The map under `key`, made when missing, found without an owned key
/// when there.
fn entry<'a, V: Default>(map: &'a mut BTreeMap<String, V>, key: &str) -> &'a mut V {
    if map.contains_key(key) {
        return map.get_mut(key).expect("checked");
    }
    map.entry(key.to_owned()).or_default()
}

impl Stats {
    /// `PhantomSpawner.tick`'s countdown: one tick down, true when the spawner runs.
    #[cfg(test)]
    fn phantom_due(&mut self) -> bool {
        self.phantom_tick = self.phantom_tick.saturating_sub(1);
        self.phantom_tick <= 0
    }
    /// Sets the ticks until the phantom spawner runs.
    #[cfg(test)]
    fn set_phantom_tick(&mut self, ticks: i32) {
        self.phantom_tick = ticks;
    }
    /// Ticks until the phantom spawner runs again, added to the countdown.
    #[cfg(test)]
    fn phantom_delay(&mut self, ticks: i32) {
        self.phantom_tick = self.phantom_tick.saturating_add(ticks);
    }
    /// Both ids are read as `Identifier::parse` reads them: a bare `stone`
    /// and `minecraft:stone` are the one counter, for the key as for the type.
    /// Horizon `awardStat(stat, 0)` is `setValue(stat, getValue(stat))`,
    /// which changes nothing: a zero award stores no counter (not even
    /// an inline tick counter's zero), queues no event and marks
    /// nothing dirty, exactly as the `award_*` guards and the movement
    /// awards already refuse a zero amount. `reset` is the separate
    /// `setValue(stat, 0)` path and still stores its zero.
    /// `picked_up` and `mined` are the award sites fed through
    /// `add` directly (the pickup caller's orgCount and the
    /// block-break caller's block name, where the other sites
    /// have their `award_*` helpers): an empty/air stack or cell
    /// (cave/void included) is no pickup and no block broken,
    /// and a negative orgCount no amount picked up, so none of
    /// them lands a counter, event or dirty entry here either. A
    /// received/file value is `set_received`'s, not an award, and
    /// is unaffected.
    pub fn add(&mut self, ty: &str, key: &str, n: i32) {
        if n == 0 {
            return;
        }
        // The per-tick movement award (`add("custom", stat.name(),
        // amount)`, and `custom`'s bare keys) is exact-match
        // fast-pathed: the nine movement names and the other
        // known bare custom names go straight to their static
        // canonical key (`movement_canonical_key`,
        // `custom_canonical_key`), and any other bare key
        // that is a valid identifier path
        // (no colon can appear in one) canonicalises to
        // `minecraft:<key>`, a known-valid pair, so neither the
        // type's `namespaced` pass nor the namespace half of the
        // identifier scan is paid every tick. Every other
        // spelling takes the general path below unchanged.
        if ty == "custom" {
            if let Some((key, dirty_bit)) = movement_canonical_key(key) {
                self.add_canonical("minecraft:custom", key, n, None, dirty_bit);
                return;
            }
            if let Some((key, tick)) = custom_canonical_key(key) {
                self.add_canonical("minecraft:custom", key, n, tick, 0);
                return;
            }
            if !key.is_empty() && horizon_core::identifier::Identifier::is_valid_path(key) {
                namespaced(key, |key| {
                    let tick = tick_index("minecraft:custom", key);
                    self.add_canonical("minecraft:custom", key, n, tick, 0);
                });
                return;
            }
        }
        // The two award sites fed through `add` directly --
        // a survival block break (`add("mined", block, 1)`)
        // and an item pickup (`add("picked_up", &stack.name,
        // orgCount)`) -- spell the type bare and the block/
        // item canonical, so the type is a known-valid static
        // string and neither its `namespaced` stack copy nor
        // its identifier scan (nor the tick match, which only
        // `minecraft:custom` can hit) is paid per break or
        // pickup; a bare key canonicalises as on the custom
        // fast path above. The air/negative guards stay in
        // `add_canonical`, and every other spelling (a full
        // or leading-colon type, a leading-colon or invalid
        // key) takes the general path below unchanged.
        let award_ty = match ty {
            "mined" => Some("minecraft:mined"),
            "picked_up" => Some("minecraft:picked_up"),
            _ => None,
        };
        if let Some(award_ty) = award_ty {
            if valid_canonical(key) {
                self.add_canonical(award_ty, key, n, None, 0);
                return;
            }
            if !key.is_empty() && horizon_core::identifier::Identifier::is_valid_path(key) {
                namespaced(key, |key| {
                    self.add_canonical(award_ty, key, n, None, 0);
                });
                return;
            }
        }
        namespaced(ty, |ty| {
            namespaced(key, |key| {
                // A tick pair needs neither identifier scan and
                // the custom type needs no type scan (see
                // `valid_counter_pair`); every other pair scans.
                let tick = tick_index(ty, key);
                if !valid_counter_pair(ty, key, tick) {
                    return;
                }
                self.add_canonical(ty, key, n, tick, 0);
            })
        });
    }
    /// `add` for a pair already canonical and known valid (the
    /// general path checked, the custom fast path and the
    /// `award_*` sites constructed it so), with `n` already
    /// known non-zero (`add`'s zero guard, the awards' count
    /// guards): no `namespaced` pass or identifier scan is
    /// repeated here. `dirty_bit` is the counter's
    /// `MOVEMENT_KEYS` bit for the per-tick movement award, 0
    /// for every other pair, whose dirty entry is the map's.
    fn add_canonical(
        &mut self,
        ty: &str,
        key: &str,
        n: i32,
        tick: Option<usize>,
        dirty_bit: u16,
    ) {
        if (ty == "minecraft:picked_up" && (n < 0 || is_empty_item_id(key)))
            || (ty == "minecraft:mined" && is_empty_item_id(key))
        {
            return;
        }
        // The event carries the delta that actually landed:
        // counters saturate instead of wrapping, so at
        // i32::MAX/MIN the requested `n` would move a
        // scoreboard follower past the stored counter.
        if let Some(idx) = tick {
            self.tick_present |= 1 << idx;
            let old = self.tick_counters[idx];
            self.tick_counters[idx] = old.saturating_add(n);
            self.tick_dirty |= 1 << idx;
            self.events.push((
                ty.to_owned(),
                key.to_owned(),
                Some(self.tick_counters[idx].saturating_sub(old)),
            ));
            return;
        }
        // A movement counter is inline: the per-tick award
        // carries its bit (`dirty_bit`) and lands on the slot
        // with no map walk at all, and the same counter by
        // another spelling finds the slot through
        // `movement_dirty_bit` instead of splitting into the
        // map. Its dirty entry is the bit either way.
        let movement_bit = if dirty_bit != 0 {
            dirty_bit
        } else if ty == "minecraft:custom" {
            movement_dirty_bit(key)
        } else {
            0
        };
        if movement_bit != 0 {
            let idx = movement_bit.trailing_zeros() as usize;
            self.movement_present |= movement_bit;
            let old = self.movement_counters[idx];
            self.movement_counters[idx] = old.saturating_add(n);
            self.movement_dirty |= movement_bit;
            self.events.push((
                ty.to_owned(),
                key.to_owned(),
                Some(self.movement_counters[idx].saturating_sub(old)),
            ));
            return;
        }
        // Any other award usually lands on a counter that
        // already exists: find it with one lookup per map
        // level instead of `entry`'s contains-then-get pair
        // at each level. A counter's first award creates it
        // from the same match, as in `reset_map`/
        // `set_received`: the creating path used to re-walk
        // both levels through `entry(entry(..))` after the
        // failed lookup had already walked them (three walks
        // per level for a new key under an existing type,
        // where the match below walks the type once and the
        // key twice). A created counter starts from zero, so
        // the delta that landed is `n` itself, saturation
        // included.
        let delta = match self.values.get_mut(ty) {
            Some(counters) => match counters.get_mut(key) {
                Some(v) => {
                    let old = *v;
                    *v = old.saturating_add(n);
                    v.saturating_sub(old)
                }
                None => {
                    counters.insert(key.to_owned(), n);
                    n
                }
            },
            None => {
                self.values
                    .entry(ty.to_owned())
                    .or_default()
                    .insert(key.to_owned(), n);
                n
            }
        };
        self.events
            .push((ty.to_owned(), key.to_owned(), Some(delta)));
        // Classified non-tick, non-movement above: the dirty
        // entry is the map's, with no second movement scan.
        self.mark_dirty_map(ty, key);
    }
    /// Increment the inline custom tick counters in `mask` (`0..=4`) by 1 without touching
    /// maps or allocating event strings when `record_events` is false.
    pub fn add_tick_mask(&mut self, mask: u8, record_events: bool) {
        // Bits past the five tick counters name nothing. Walking
        // only the set bits (lowest first, so event order is the
        // key order) with present/dirty hoisted keeps the common
        // per-tick call off the unset counters entirely.
        let bits = mask & TICK_MASK;
        if bits == 0 {
            return;
        }
        self.tick_present |= bits;
        self.tick_dirty |= bits;
        let mut rest = bits;
        while rest != 0 {
            let idx = rest.trailing_zeros() as usize;
            rest &= rest - 1;
            let old = self.tick_counters[idx];
            self.tick_counters[idx] = old.saturating_add(1);
            if record_events {
                // Actual delta, as in `add`: 0 once saturated.
                self.events.push((
                    "minecraft:custom".to_owned(),
                    TICK_KEYS[idx].to_owned(),
                    Some(self.tick_counters[idx].saturating_sub(old)),
                ));
            }
        }
    }
    fn mark_dirty(&mut self, ty: &str, key: &str) {
        if let Some(idx) = tick_index(ty, key) {
            self.tick_dirty |= 1 << idx;
            return;
        }
        self.mark_dirty_non_tick(ty, key);
    }
    /// `mark_dirty` for a pair already known not to be a tick
    /// counter (`replace` checked): no second tick match.
    fn mark_dirty_non_tick(&mut self, ty: &str, key: &str) {
        // A movement counter's dirty entry is its bit, not
        // the map's (`replace` reaches here for one): marking
        // the map instead would still merge in `take_dirty`,
        // but a later `set_received` supersedes both, and one
        // owner is the invariant the bit was added for.
        if ty == "minecraft:custom" {
            let bit = movement_dirty_bit(key);
            if bit != 0 {
                self.movement_dirty |= bit;
                return;
            }
        }
        self.mark_dirty_map(ty, key);
    }
    /// `mark_dirty_non_tick` for a pair already known not to
    /// be a tick or movement counter (`add_canonical`'s map
    /// branch and `reset_map`'s callers classified it): the
    /// dirty entry is the map's, with no second movement
    /// scan on the award or reset.
    fn mark_dirty_map(&mut self, ty: &str, key: &str) {
        // Already dirty is the steady state (a repeated award
        // re-marks its counter): one lookup per level answers
        // it, and the same type lookup serves a newly dirty
        // counter under a type already dirty, where `entry`
        // would walk the type map twice more (contains, then
        // get) before the insert. Only a type dirty for the
        // first time pays for its owned key and set.
        match self.dirty.get_mut(ty) {
            Some(keys) => {
                if !keys.contains(key) {
                    keys.insert(key.to_owned());
                }
            }
            None => {
                let mut keys = BTreeSet::new();
                keys.insert(key.to_owned());
                self.dirty.insert(ty.to_owned(), keys);
            }
        }
    }
    /// No Bedrock production caller (see the module header):
    /// `pub` only for the root crate's tests.
    pub fn get(&self, ty: &str, key: &str) -> i32 {
        namespaced(ty, |ty| namespaced(key, |key| self.raw_get(ty, key).unwrap_or(0)))
    }
    fn raw_get(&self, full_ty: &str, key: &str) -> Option<i32> {
        if let Some(idx) = tick_index(full_ty, key) {
            return (self.tick_present & (1 << idx) != 0).then_some(self.tick_counters[idx]);
        }
        if full_ty == "minecraft:custom" {
            let bit = movement_dirty_bit(key);
            if bit != 0 {
                let idx = bit.trailing_zeros() as usize;
                return (self.movement_present & bit != 0)
                    .then_some(self.movement_counters[idx]);
            }
        }
        self.values.get(full_ty).and_then(|m| m.get(key)).copied()
    }
    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.tick_present == 0
            && self.movement_present == 0
            && self.values.values().all(BTreeMap::is_empty)
    }
    /// Read one stat category (such as `"minecraft:mined"` or `"minecraft:custom"`),
    /// borrowing directly when no inline tick counter needs merging.
    #[cfg(test)]
    fn type_map(&self, full_ty: &str) -> Cow<'_, BTreeMap<String, i32>> {
        static EMPTY: BTreeMap<String, i32> = BTreeMap::new();
        if full_ty == "minecraft:custom"
            && (self.tick_present != 0 || self.movement_present != 0)
        {
            let mut merged = self.values.get(full_ty).cloned().unwrap_or_default();
            for (idx, key) in TICK_KEYS.iter().enumerate() {
                if self.tick_present & (1 << idx) != 0 {
                    merged.insert((*key).to_owned(), self.tick_counters[idx]);
                }
            }
            for (idx, key) in MOVEMENT_KEYS.iter().enumerate() {
                if self.movement_present & (1 << idx) != 0 {
                    merged.insert((*key).to_owned(), self.movement_counters[idx]);
                }
            }
            return Cow::Owned(merged);
        }
        Cow::Borrowed(self.values.get(full_ty).unwrap_or(&EMPTY))
    }
    /// All stored statistics including the inline per-tick custom counters.
    #[cfg(test)]
    fn merged_values(&self) -> BTreeMap<String, BTreeMap<String, i32>> {
        let mut values = self.values.clone();
        if self.tick_present != 0 || self.movement_present != 0 {
            let custom = values.entry("minecraft:custom".to_owned()).or_default();
            for (idx, key) in TICK_KEYS.iter().enumerate() {
                if self.tick_present & (1 << idx) != 0 {
                    custom.insert((*key).to_owned(), self.tick_counters[idx]);
                }
            }
            for (idx, key) in MOVEMENT_KEYS.iter().enumerate() {
                if self.movement_present & (1 << idx) != 0 {
                    custom.insert((*key).to_owned(), self.movement_counters[idx]);
                }
            }
        }
        values
    }
    /// Store a counter received from a server packet or snapshot without emitting events/dirty flags.
    /// Bare ids are stored namespaced, so a snapshot's `mined`/`stone` lands
    /// on the same counter `add`/`get` read as `minecraft:mined`/`minecraft:stone`.
    /// The received absolute value supersedes any pending local change
    /// to the same counter: its queued event delta and dirty entry are
    /// dropped, or the delta would land on top of the received value
    /// and the received value would be resent to its sender. Other
    /// counters' pending changes are untouched, and a refused
    /// non-identifier clears nothing.
    pub fn set_received(&mut self, ty: String, key: String, value: i32) {
        namespaced(&ty, |ty| {
            namespaced(&key, |key| {
                let tick = tick_index(ty, key);
                if !valid_counter_pair(ty, key, tick) {
                    return;
                }
                if let Some(idx) = tick {
                    self.tick_present |= 1 << idx;
                    self.tick_counters[idx] = value;
                    self.tick_dirty &= !(1 << idx);
                } else {
                    // A movement counter is inline: the received
                    // value lands on its slot and supersedes its
                    // dirty bit, or the received value would be
                    // resent from the bit. Only the custom
                    // type's movement keys own a slot; a
                    // `mined`/`walk_one_cm` is a map counter.
                    let movement_bit = if ty == "minecraft:custom" {
                        movement_dirty_bit(key)
                    } else {
                        0
                    };
                    if movement_bit != 0 {
                        let idx = movement_bit.trailing_zeros() as usize;
                        self.movement_present |= movement_bit;
                        self.movement_counters[idx] = value;
                        self.movement_dirty &= !movement_bit;
                    } else {
                        // A received update usually lands on a
                        // counter that already exists: set it in
                        // place with one lookup per map level
                        // instead of allocating owned type and
                        // key strings for `entry`/`insert` to
                        // drop when both are already there. Only
                        // a counter (or type) seen for the first
                        // time pays for the owned key it is
                        // stored under.
                        match self.values.get_mut(ty) {
                            Some(counters) => match counters.get_mut(key) {
                                Some(stored) => *stored = value,
                                None => {
                                    counters.insert(key.to_owned(), value);
                                }
                            },
                            None => {
                                self.values
                                    .entry(ty.to_owned())
                                    .or_default()
                                    .insert(key.to_owned(), value);
                            }
                        }
                    }
                    let drop_ty = self.dirty.get_mut(ty).is_some_and(|keys| {
                        keys.remove(key);
                        keys.is_empty()
                    });
                    if drop_ty {
                        self.dirty.remove(ty);
                    }
                }
                if !self.events.is_empty() {
                    self.events.retain(|(t, k, _)| t != ty || k != key);
                }
            })
        });
    }
    /// Replace stored counters from a parsed `Stats` file, taking its load
    /// state; changes recorded before the load are not replayed after it.
    pub fn load_from(&mut self, other: Self) {
        self.values = other.values;
        self.tick_counters = other.tick_counters;
        self.tick_present = other.tick_present;
        self.movement_counters = other.movement_counters;
        self.movement_present = other.movement_present;
        self.tick_dirty = 0;
        self.movement_dirty = 0;
        self.dirty.clear();
        self.events.clear();
        self.loaded = other.loaded;
        // The phantom countdown is part of the loaded state, not a
        // leftover of whoever held this `Stats` before the load: a
        // parsed file carries none, so it restarts from due.
        self.phantom_tick = other.phantom_tick;
    }
    /// Horizon `resetStat` is `setValue(stat, 0)`: the zero is
    /// stored even when the counter was absent, so it persists
    /// in `to_json` and `mark_all_dirty` resends it after the
    /// pending dirty entry is taken. The Bedrock sleep/respawn/
    /// death resets of `time_since_rest`/`time_since_death`
    /// reach here before any tick counter exists on a fresh
    /// player, and that zero must not vanish from the record.
    pub fn reset(&mut self, ty: &str, key: &str) {
        // The resets production actually feeds -- sleep's
        // `reset("custom", "minecraft:time_since_rest")` every
        // tick while sleeping, respawn/death's same spelling,
        // and the bare custom names -- are exact-match
        // fast-pathed as in `add`: a known tick, movement or
        // map counter goes straight to its slot or static
        // canonical key, paying neither `namespaced` stack
        // copy, the identifier scans nor the tick match the
        // general path below pays. Every other spelling takes
        // that path unchanged.
        if ty == "custom" {
            if let Some((key, bit)) = movement_canonical_key(key) {
                self.reset_movement(bit, key);
                return;
            }
            if let Some((key, tick)) = custom_canonical_key(key) {
                match tick {
                    Some(idx) => self.reset_tick(idx),
                    None => self.reset_map("minecraft:custom", key),
                }
                return;
            }
            let tick = match key {
                "minecraft:play_time" => Some(0),
                "minecraft:total_world_time" => Some(1),
                "minecraft:time_since_death" => Some(2),
                "minecraft:sneak_time" => Some(3),
                "minecraft:time_since_rest" => Some(4),
                _ => None,
            };
            if let Some(idx) = tick {
                self.reset_tick(idx);
                return;
            }
        }
        namespaced(ty, |ty| {
            namespaced(key, |key| {
                let tick = tick_index(ty, key);
                if !valid_counter_pair(ty, key, tick) {
                    return;
                }
                if let Some(idx) = tick {
                    self.reset_tick(idx);
                    return;
                }
                // A movement counter's stored zero is its
                // inline slot present at 0, dirty by its bit,
                // as a tick counter's is.
                if ty == "minecraft:custom" {
                    let bit = movement_dirty_bit(key);
                    if bit != 0 {
                        self.reset_movement(bit, key);
                        return;
                    }
                }
                self.reset_map(ty, key);
            })
        });
    }
    /// A tick counter's stored zero: present at 0 in its
    /// inline slot, dirty by its bit, reset event queued --
    /// the one reset every tick spelling lands on.
    fn reset_tick(&mut self, idx: usize) {
        self.tick_present |= 1 << idx;
        self.tick_counters[idx] = 0;
        self.tick_dirty |= 1 << idx;
        self.events.push((
            "minecraft:custom".to_owned(),
            TICK_KEYS[idx].to_owned(),
            None,
        ));
    }
    /// A movement counter's stored zero, as `reset_tick`'s,
    /// under its canonical key.
    fn reset_movement(&mut self, bit: u16, key: &str) {
        let idx = bit.trailing_zeros() as usize;
        self.movement_present |= bit;
        self.movement_counters[idx] = 0;
        self.movement_dirty |= bit;
        self.events.push((
            "minecraft:custom".to_owned(),
            key.to_owned(),
            None,
        ));
    }
    /// A map counter's stored zero, for a pair already
    /// canonical, valid and known not tick or movement. A
    /// reset usually lands on a counter that already exists:
    /// zero it in place with one lookup per map level instead
    /// of `entry`'s contains-then-get pair plus an owned key
    /// string for `insert` to drop. Only a counter (or type)
    /// seen for the first time pays for the owned key it is
    /// stored under, as in `set_received`.
    fn reset_map(&mut self, ty: &str, key: &str) {
        match self.values.get_mut(ty) {
            Some(counters) => match counters.get_mut(key) {
                Some(stored) => *stored = 0,
                None => {
                    counters.insert(key.to_owned(), 0);
                }
            },
            None => {
                self.values
                    .entry(ty.to_owned())
                    .or_default()
                    .insert(key.to_owned(), 0);
            }
        }
        self.mark_dirty_map(ty, key);
        self.events.push((ty.to_owned(), key.to_owned(), None));
    }
    /// `ServerPlayer.die`'s `resetStat` of `TIME_SINCE_DEATH` and `TIME_SINCE_REST`.
    pub fn reset_death_timers(&mut self) {
        // By slot, in the same order: no spelling is matched.
        self.reset_tick(2);
        self.reset_tick(4);
    }
    pub fn custom(&mut self, key: &str, n: i32) {
        // `add` canonicalises the key itself; pre-namespacing it
        // here only made `add` scan the colon again and kept a
        // bare key off `add`'s custom fast path.
        self.add("custom", key, n);
    }
    /// Horizon `player_drop`'s award (`ServerPlayer.drop`): the
    /// thrown stack's whole count under `dropped`, plus one custom
    /// `drop` per throw, only when an item entity came of it. An
    /// empty/air stack (cave/void included) is no throw at all
    /// (`player_drop` returns before the swing), so it awards
    /// nothing. Death scatter,
    /// container spill and inventory-overflow drops never reach
    /// here: they are not `Player.drop` throws.
    pub fn award_player_drop(&mut self, item: &str, count: i32) {
        if count <= 0 {
            return;
        }
        // Both halves land or neither: the custom `drop` is
        // awarded only inside the awardable item's
        // canonicalisation, after `dropped` itself.
        with_awardable_item(item, |id| {
            self.add_canonical("minecraft:dropped", id, count, None, 0);
            // `minecraft:custom`/`minecraft:drop` is already
            // canonical, valid and no tick/movement counter:
            // `custom("drop", 1)` only re-paid its path scan,
            // `namespaced` copy and tick match per throw.
            self.add_canonical("minecraft:custom", "minecraft:drop", 1, None, 0);
        });
    }
    /// Horizon `ResultSlot.onTake`'s award
    /// (`awardStat(Stats.ITEM_CRAFTED.get(item), count)`): the
    /// whole result stack taken from a crafting grid, per craft.
    /// Smithing/stonecutting takes and crafter-block output are
    /// not `ResultSlot` takes and never reach here; an empty/air
    /// result (cave/void included) is no craft at all, so it
    /// awards nothing.
    pub fn award_crafted(&mut self, item: &str, count: i32) {
        if count <= 0 {
            return;
        }
        with_awardable_item(item, |id| {
            self.add_canonical("minecraft:crafted", id, count, None, 0);
        });
    }
    /// Horizon `BlocksAttacks.hurtBlockingItem`'s award
    /// (`awardStat(Stats.ITEM_USED.get(item))`): one `used` per
    /// blocked hit, awarded before the wear amount is even
    /// resolved, so a hit too weak to wear the shield (or one
    /// that breaks it) still counts. An empty/air stack
    /// (cave/void included) is no blocking item at all, so it
    /// awards nothing. Other `ITEM_USED` sites (consumables,
    /// tools) do not reach here.
    pub fn award_item_used(&mut self, item: &str) {
        with_awardable_item(item, |id| {
            self.add_canonical("minecraft:used", id, 1, None, 0);
        });
    }
    /// `StatsCounter.setValue` for every statistic: `next` in place of the counters, those
    /// it lacks back to 0. Each changed one is reset then raised to its value for the
    /// scoreboard criteria to follow, and is dirty for the client's next request.
    #[cfg(test)]
    fn replace(&mut self, next: Self) {
        let mut keys: BTreeSet<(String, String)> = self
            .values
            .iter()
            .chain(&next.values)
            .flat_map(|(ty, m)| m.keys().map(move |key| (ty.clone(), key.clone())))
            .collect();
        for (idx, key) in TICK_KEYS.iter().enumerate() {
            let bit = 1 << idx;
            if (self.tick_present | next.tick_present) & bit != 0 {
                keys.insert(("minecraft:custom".to_owned(), (*key).to_owned()));
            }
        }
        for (idx, key) in MOVEMENT_KEYS.iter().enumerate() {
            let bit = 1 << idx;
            if (self.movement_present | next.movement_present) & bit != 0 {
                keys.insert(("minecraft:custom".to_owned(), (*key).to_owned()));
            }
        }
        for (ty, key) in &keys {
            let new = next.raw_get(ty, key).unwrap_or(0);
            if self.raw_get(ty, key).unwrap_or(0) == new {
                continue;
            }
            self.events.push((ty.clone(), key.clone(), None));
            if new != 0 {
                self.events.push((ty.clone(), key.clone(), Some(new)));
            }
            self.mark_dirty(ty, key);
        }
        // A counter `next` lacks goes back to a *stored* zero, as
        // `reset` stores it: dropping it instead would lose the
        // zero from `to_json` and from a later `mark_all_dirty`,
        // so a client that had the old value would never be resent
        // the reset. Tick and movement counters likewise stay
        // present at 0 in their inline slots.
        let mut values = next.values;
        for (ty, key) in &keys {
            // Inline counters (tick, movement) keep their
            // stored zero in their slot, not in the map.
            if tick_index(ty, key).is_none()
                && !(ty == "minecraft:custom" && movement_dirty_bit(key) != 0)
            {
                values
                    .entry(ty.clone())
                    .or_default()
                    .entry(key.clone())
                    .or_insert(0);
            }
        }
        self.values = values;
        self.tick_counters = next.tick_counters;
        for idx in 0..TICK_KEYS.len() {
            if next.tick_present & (1 << idx) == 0 {
                self.tick_counters[idx] = 0;
            }
        }
        self.tick_present |= next.tick_present;
        self.movement_counters = next.movement_counters;
        for idx in 0..MOVEMENT_KEYS.len() {
            if next.movement_present & (1 << idx) == 0 {
                self.movement_counters[idx] = 0;
            }
        }
        self.movement_present |= next.movement_present;
        self.loaded = next.loaded;
    }
    /// `ServerStatsCounter.markAllDirty` (`dirty.addAll(stats.keySet())`):
    /// everything stored goes out on the next request, unioned with
    /// what was already pending — including a reset counter's stored
    /// zero (`reset` stores it, as Horizon's `setValue` does), which
    /// must be resent even after its pending entry was taken.
    #[cfg(test)]
    fn mark_all_dirty(&mut self) {
        for (ty, m) in &self.values {
            entry(&mut self.dirty, ty).extend(m.keys().cloned());
        }
        self.tick_dirty |= self.tick_present;
        // Inline movement counters are not in `values`: their
        // present bits are their dirty entries.
        self.movement_dirty |= self.movement_present;
    }
    /// `ServerStatsCounter.sendStats`' entries: the dirty statistics and
    /// their values, the set cleared.
    #[cfg(test)]
    fn take_dirty(&mut self) -> Vec<(String, String, i32)> {
        let mut dirty = std::mem::take(&mut self.dirty);
        let tick_dirty = std::mem::take(&mut self.tick_dirty);
        let movement_dirty = std::mem::take(&mut self.movement_dirty);
        if tick_dirty != 0 || movement_dirty != 0 {
            let custom = entry(&mut dirty, "minecraft:custom");
            for (idx, key) in TICK_KEYS.iter().enumerate() {
                if tick_dirty & (1 << idx) != 0 && !custom.contains(*key) {
                    custom.insert((*key).to_owned());
                }
            }
            // A movement counter marked by another spelling, a
            // reset or `mark_all_dirty` is already in the map:
            // its bit merges into that one entry, not a second.
            for (idx, key) in MOVEMENT_KEYS.iter().enumerate() {
                if movement_dirty & (1 << idx) != 0 && !custom.contains(*key) {
                    custom.insert((*key).to_owned());
                }
            }
        }
        dirty
            .into_iter()
            .flat_map(|(ty, keys)| keys.into_iter().map(move |key| (ty.clone(), key)))
            .map(|(ty, key)| {
                let v = self.raw_get(&ty, &key);
                (ty, key, v.unwrap_or(0))
            })
            .collect()
    }
    /// `ServerStatsCounter.parseLocal`: the counters of a stats file, upgraded as it is read
    /// ([`read_stats_json`]).
    #[cfg(test)]
    fn read(path: &Path) -> Self {
        Self::from_json(&read_stats_json(path).unwrap_or_default())
    }
    /// The counters of a stats file's JSON, or of a hand-over's record (`player-import`).
    pub fn from_json(json: &serde_json::Value) -> Self {
        let mut stats = Self {
            loaded: true,
            ..Self::default()
        };
        if let Some(all) = json.get("stats").and_then(|s| s.as_object()) {
            // A second spelling of one counter (`mined`/`stone`
            // beside `minecraft:mined`/`minecraft:stone`) is
            // ambiguous, as in `from_snapshot`, and which value
            // survived would otherwise depend on map iteration
            // order. The duplicated counter is dropped; the rest
            // of the file still loads. Presence in the store
            // itself marks a counter as seen, so the common load
            // builds no seen-set of cloned id pairs; only a
            // dropped duplicate is tombstoned here, lest a third
            // spelling resurrect it.
            let mut duplicated: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            for (ty, entries) in all {
                let Some(entries) = entries.as_object() else {
                    continue;
                };
                // Type and key are identifiers, as in `from_snapshot`:
                // a hand-edited or legacy file's bare/`:stone` forms
                // land on the canonical counter instead of splitting
                // beside it, and a non-identifier (capitals, a second
                // colon) is dropped rather than stored unreachable
                // and re-emitted by `to_json` forever. Unlike a
                // snapshot, one bad entry does not void the file.
                let Some(ty) = parse_stored_id(ty) else {
                    continue;
                };
                // Only the custom type owns tick/movement
                // slots: classify the type once for the whole
                // block instead of re-comparing it against
                // `minecraft:custom` for every counter (in
                // `tick_index` and again for the movement
                // bit), so a mined/used block's counters go
                // straight to the map store below.
                let is_custom = &*ty == "minecraft:custom";
                // The type's counter map, found once for the
                // whole block, lazily so a block of only
                // tick/movement/invalid entries creates no
                // empty map: each map counter then costs the
                // one `entry` walk below, where `raw_get`'s
                // two walks (type, then key), `entry`'s two
                // more and the insert's were paid per counter.
                // A second spelling of the type re-finds the
                // same map, so a duplicate across spellings is
                // still seen in the store itself.
                let mut counters: Option<&mut BTreeMap<String, i32>> = None;
                for (key, v) in entries {
                    // Counters are i32 (`from_snapshot` is strict the same
                    // way); an out-of-range file value is dropped, never
                    // wrapped to the opposite sign.
                    let Some(key) = parse_stored_id(key) else {
                        continue;
                    };
                    let Some(n) = v.as_i64().and_then(|n| i32::try_from(n).ok()) else {
                        continue;
                    };
                    // The common load has no duplicate at all:
                    // the tombstone map stays empty and no
                    // counter pays its lookup.
                    if !duplicated.is_empty()
                        && duplicated
                            .get(&*ty)
                            .is_some_and(|keys| keys.contains(&*key))
                    {
                        continue;
                    }
                    // Tick and movement slots are disjoint, so
                    // one classification serves the seen check
                    // and the store: present in the slot is the
                    // seen mark, and neither scan is paid twice
                    // (`raw_get` paid both, then the branches
                    // paid `tick_index` again).
                    let tick = if is_custom {
                        tick_index(&ty, &key)
                    } else {
                        None
                    };
                    if let Some(idx) = tick {
                        if stats.tick_present & (1 << idx) != 0 {
                            stats.tick_present &= !(1 << idx);
                            stats.tick_counters[idx] = 0;
                            entry(&mut duplicated, &ty).insert(key.into_owned());
                        } else {
                            stats.tick_present |= 1 << idx;
                            stats.tick_counters[idx] = n;
                        }
                        continue;
                    }
                    let movement_bit = if is_custom {
                        movement_dirty_bit(&key)
                    } else {
                        0
                    };
                    if movement_bit != 0 {
                        let idx = movement_bit.trailing_zeros() as usize;
                        if stats.movement_present & movement_bit != 0 {
                            stats.movement_present &= !movement_bit;
                            stats.movement_counters[idx] = 0;
                            entry(&mut duplicated, &ty).insert(key.into_owned());
                        } else {
                            stats.movement_present |= movement_bit;
                            stats.movement_counters[idx] = n;
                        }
                        continue;
                    }
                    // Stored directly, not via `set_received`:
                    // this fresh `Stats` has no event or dirty
                    // entry for a received value to supersede,
                    // and the key is owned only here, where it
                    // is stored, instead of at each level. An
                    // occupied entry is the duplicate: it is
                    // removed and tombstoned under its stored
                    // key, in the same walk.
                    if counters.is_none() {
                        counters = Some(entry(&mut stats.values, &ty));
                    }
                    let counters = counters.as_deref_mut().expect("just set");
                    match counters.entry(key.into_owned()) {
                        std::collections::btree_map::Entry::Occupied(e) => {
                            let (key, _) = e.remove_entry();
                            entry(&mut duplicated, &ty).insert(key);
                        }
                        std::collections::btree_map::Entry::Vacant(e) => {
                            e.insert(n);
                        }
                    }
                }
            }
        }
        stats
    }
    /// `ServerStatsCounter.toJson`: what `write` puts in the file, and what a
    /// hand-over's record carries (`player-export`).
    pub fn to_json(&self) -> serde_json::Value {
        const CUSTOM_TY: &str = "minecraft:custom";
        let mut stats = serde_json::Map::new();
        let insert_custom = |stats: &mut serde_json::Map<String, serde_json::Value>,
                             existing: Option<&BTreeMap<String, i32>>| {
            let mut entries = serde_json::Map::new();
            if let Some(m) = existing {
                for (k, v) in m {
                    entries.insert(k.clone(), (*v).into());
                }
            }
            for (idx, key) in TICK_KEYS.iter().enumerate() {
                if self.tick_present & (1 << idx) != 0 {
                    entries.insert((*key).to_owned(), self.tick_counters[idx].into());
                }
            }
            for (idx, key) in MOVEMENT_KEYS.iter().enumerate() {
                if self.movement_present & (1 << idx) != 0 {
                    entries.insert((*key).to_owned(), self.movement_counters[idx].into());
                }
            }
            if !entries.is_empty() {
                stats.insert(CUSTOM_TY.to_owned(), serde_json::Value::Object(entries));
            }
        };
        // Inline custom counters (tick, movement) need the
        // custom section written at its sorted place even
        // when `values` holds no custom map, or only an
        // empty one.
        let inline_custom = self.tick_present != 0 || self.movement_present != 0;
        let mut custom_written = false;
        for (ty, m) in &self.values {
            if inline_custom && !custom_written && ty.as_str() >= CUSTOM_TY {
                custom_written = true;
                if ty == CUSTOM_TY {
                    insert_custom(&mut stats, Some(m));
                    continue;
                }
                insert_custom(&mut stats, None);
            }
            if !m.is_empty() {
                let entries: serde_json::Map<String, serde_json::Value> =
                    m.iter().map(|(k, v)| (k.clone(), (*v).into())).collect();
                stats.insert(ty.clone(), serde_json::Value::Object(entries));
            }
        }
        if inline_custom && !custom_written {
            insert_custom(&mut stats, None);
        }
        serde_json::json!({
            "stats": stats,
            "DataVersion": horizon_world::DATA_VERSION,
        })
    }
    /// `ServerStatsCounter.save`: written whole (`save::write_durable`), so a crash or a full disk
    /// leaves the old file; a failure is logged.
    #[cfg(test)]
    fn write(&self, path: &Path) {
        if let Err(e) = self.try_write(path) {
            log::warn!("could not save the statistics file {}: {e}", path.display());
        }
    }
    /// [`Self::write`], reporting why it failed. The old file is left as it was then.
    #[cfg(test)]
    fn try_write(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(&self.to_json()).map_err(std::io::Error::other)?;
        horizon_client::save::write_durable_io(path, text.as_bytes())
    }
    /// The counters of a snapshot a mod hands over (`player_set_statistics`), read strictly: a JSON
    /// object with a `stats` object of type objects of whole numbers that fit an `i32`, whose type
    /// and key are identifiers as `Identifier::parse` reads them (a bare or `:stone` id is
    /// `minecraft`'s) and name no counter twice once read that way. Anything else is
    /// None, so a half-valid snapshot never replaces live counters; `{"stats":{}}` is the explicit reset.
    #[cfg(test)]
    fn from_snapshot(json: &serde_json::Value) -> Option<Self> {
        let all = json.get("stats")?.as_object()?;
        let mut stats = Self {
            loaded: true,
            ..Self::default()
        };
        let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
        for (ty, entries) in all {
            let ty = parse_stored_id(ty)?;
            for (key, v) in entries.as_object()? {
                let key = parse_stored_id(key)?;
                if !seen.insert((ty.clone().into_owned(), key.clone().into_owned())) {
                    return None;
                }
                stats.set_received(
                    ty.clone().into_owned(),
                    key.into_owned(),
                    i32::try_from(v.as_i64()?).ok()?,
                );
            }
        }
        Some(stats)
    }
}
/// A player's advancements or statistics file written whole (`save::write_durable`): a crash
/// during the write leaves the old file, and a failure names the file.
#[cfg(test)]
fn write_player_json(path: &Path, json: &serde_json::Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(json).map_err(|e| e.to_string())?;
    horizon_client::save::write_durable(path, text.as_bytes())
        .map_err(|e| format!("{} is not saved: {e}", path.display()))
}
/// `ServerStatsCounter.parse`: a statistics file's JSON with `DataFixTypes.STATS` run on it when it
/// was saved by an older version (#20903). None for a missing file or one that isn't JSON; a file
/// whose upgrade fails is read as saved (the failure is logged).
#[cfg(test)]
fn read_stats_json(path: &Path) -> Option<serde_json::Value> {
    read_player_json(path, horizon_world::datafix::files::upgrade_stats_json)
}
/// `PlayerAdvancements.load`: an advancements file's JSON with `DataFixTypes.ADVANCEMENTS` run on
/// it when it was saved by an older version (#20903). None for a missing file or one that isn't
/// JSON; a file whose upgrade fails is read as saved (the failure is logged).
#[cfg(test)]
fn read_advancements_json(path: &Path) -> Option<serde_json::Value> {
    read_player_json(
        path,
        horizon_world::datafix::files::upgrade_advancements_json,
    )
}
#[cfg(test)]
fn read_player_json(path: &Path, upgrade: fn(&str) -> Option<String>) -> Option<serde_json::Value> {
    let text = std::fs::read_to_string(path).ok()?;
    // An upgrade whose output does not parse as a JSON object is a
    // failed upgrade: stats and advancements files are objects, so
    // a parseable `null`/`[]`/scalar would discard the saved file
    // just as surely as unreadable text. The file is read as saved,
    // not lost.
    if let Some(upgraded) = upgrade(&text) {
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&upgraded) {
            if json.is_object() {
                return Some(json);
            }
        }
        log::warn!(
            "Horizon: upgrading {} produced no JSON object; it is read as saved",
            path.display()
        );
    }
    serde_json::from_str(&text).ok()
}
/// `players/<dir>/<uuid>.json` of a world (advancements, stats).
#[cfg(test)]
fn player_json(world: &Path, dir: &str, uuid: [i32; 4]) -> PathBuf {
    let hex: String = uuid.iter().map(|v| format!("{:08x}", *v as u32)).collect();
    let text = format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    );
    world.join("players").join(dir).join(format!("{text}.json"))
}
/// `FileUtil.isValidPathSegment`: not `.` or `..`, and only the characters
/// `[-._a-z0-9]`. A player name with a capital letter in it is refused like any
/// other segment vanilla would not write to disk.
#[cfg(test)]
fn valid_path_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.' | b'_')
        })
}

/// `PlayerList.locateStatsFile`: the player's stats file, with the one an older
/// version named after the player (`stats/<name>.json`) moved to the uuid file the
/// first time it is asked for. A uuid file that is already there wins, and a move
/// that fails leaves the old one in place.
#[cfg(test)]
fn locate_player_json(world: &Path, dir: &str, uuid: [i32; 4], name: &str) -> PathBuf {
    let uuid_file = player_json(world, dir, uuid);
    if uuid_file.exists() {
        return uuid_file;
    }
    let file = format!("{name}.json");
    if !valid_path_segment(&file) {
        return uuid_file;
    }
    let named = uuid_file.with_file_name(&file);
    if !named.is_file() {
        return uuid_file;
    }
    match std::fs::rename(&named, &uuid_file) {
        Ok(()) => uuid_file,
        Err(e) => {
            log::warn!(
                "Horizon: failed to move the {} file {} to {}: {e}",
                dir,
                named.display(),
                uuid_file.display()
            );
            named
        }
    }
}

/// `1 + random.nextInt(difficulty.getId() + 1)` of `PhantomSpawner.tick`: Peaceful still draws.
#[cfg(test)]
fn phantom_group_size(random: &mut impl RandomSource, difficulty_id: i32) -> i32 {
    1 + random
        .next_int_bound(difficulty_id.saturating_add(1))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #20903 `ServerStatsCounter.parse` and `PlayerAdvancements.load`: a player's statistics and
    /// advancements files saved by an older version, in a world whose level.dat is current, are
    /// upgraded as they are read: 1.16.5's `play_one_minute` is 1.17's `play_time` (V2710), and
    /// 1.21.4's `nether/use_lodestone` is 1.21.5's `adventure/use_lodestone` (V4311).
    #[test]
    fn older_statistics_and_advancements_files_are_upgraded_as_they_are_read() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-old-player-json-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let stats = dir.join("stats.json");
        std::fs::write(
            &stats,
            r#"{"DataVersion":2586,"stats":{"minecraft:custom":{"minecraft:play_one_minute":40}}}"#,
        )
        .unwrap();
        let read = Stats::read(&stats);
        assert_eq!(read.get("custom", "minecraft:play_time"), 40);
        let advancements = dir.join("advancements.json");
        std::fs::write(
            &advancements,
            r#"{"minecraft:nether/use_lodestone":{"criteria":{"use_lodestone":"2024-01-01 00:00:00 +0000"},"done":true},"DataVersion":4300}"#,
        )
        .unwrap();
        let json = read_advancements_json(&advancements).unwrap();
        assert!(
            json.get("minecraft:adventure/use_lodestone").is_some(),
            "{json}"
        );
        assert!(
            json.get("minecraft:nether/use_lodestone").is_none(),
            "{json}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `PlayerList.locateStatsFile`: a stats file an older version named after the player is moved
    /// to the uuid file the first time it is asked for; a uuid file that is already there wins, and
    /// a name vanilla would not write as a path segment is not looked for at all.
    #[test]
    fn an_old_stats_file_named_after_the_player_moves_to_its_uuid() {
        let world = std::env::temp_dir().join(format!(
            "horizon-stats-file-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let stats = world.join("players").join("stats");
        std::fs::create_dir_all(&stats).unwrap();
        let uuid = [1, 2, 3, 4];
        let located = player_json(&world, "stats", uuid);
        // Nothing to move: the uuid name is the answer, and looking writes nothing.
        assert_eq!(locate_player_json(&world, "stats", uuid, "notch"), located);
        assert!(!located.exists(), "looking for the file writes none");
        // The old name-based file is moved onto the uuid name, and not left behind.
        let old = stats.join("notch.json");
        std::fs::write(&old, "{}").unwrap();
        assert_eq!(locate_player_json(&world, "stats", uuid, "notch"), located);
        assert!(located.is_file(), "the old file landed on the uuid name");
        assert!(!old.exists(), "and is not left behind");
        // A uuid file that exists is the answer, whether or not an old one does.
        std::fs::write(&old, "{}").unwrap();
        assert_eq!(locate_player_json(&world, "stats", uuid, "notch"), located);
        assert!(old.is_file(), "the old file is left alone");
        // FileUtil.isValidPathSegment on the file name: capitals and separators are not a segment,
        // while a lowercase name with dashes, dots or digits is.
        for name in ["Notch", "no/tch", "no tch"] {
            assert!(
                !valid_path_segment(&format!("{name}.json")),
                "{name:?} is not a path segment"
            );
        }
        for name in ["notch", "a-b_c.1", "jeb_"] {
            assert!(
                valid_path_segment(&format!("{name}.json")),
                "{name:?} is a path segment"
            );
        }
        let _ = std::fs::remove_dir_all(&world);
    }

    /// An advancements file is replaced whole: when the new one cannot be written, the old one is
    /// still there as it was, and the failure names the file.
    #[test]
    fn a_failed_player_file_write_keeps_the_old_file_and_is_reported() {
        let world = std::env::temp_dir().join(format!(
            "horizon-player-json-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&world);
        let path = player_json(&world, "advancements", [1, 2, 3, 4]);
        let good = serde_json::json!({"minecraft:story/root": {"done": true}});
        write_player_json(&path, &good).unwrap();
        let before = std::fs::read_to_string(&path).unwrap();
        // A folder where the new file goes: it cannot be created.
        let file = path.file_name().unwrap().to_str().unwrap();
        std::fs::create_dir(path.with_file_name(format!("{file}_new"))).unwrap();
        let error = write_player_json(&path, &serde_json::json!({})).unwrap_err();
        assert!(error.contains(file), "{error}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        let _ = std::fs::remove_dir_all(&world);
    }

    /// ServerPlayer.die zeroes the two timers (and only them) and sends the new zero.
    #[test]
    fn death_resets_the_timers_since_death_and_rest() {
        let mut s = Stats::default();
        s.custom("time_since_death", 700);
        s.custom("time_since_rest", 900);
        s.custom("deaths", 2);
        s.events.clear();
        s.reset_death_timers();
        assert_eq!(s.get("custom", "minecraft:time_since_death"), 0);
        assert_eq!(s.get("custom", "minecraft:time_since_rest"), 0);
        assert_eq!(s.get("custom", "minecraft:deaths"), 2);
        assert_eq!(s.events.len(), 2);
    }

    /// Bare and already-namespaced ids name the same counter: the stored
    /// form (`minecraft:custom`) must not gain a second `minecraft:` prefix.
    #[test]
    fn full_and_bare_ids_name_the_same_counter() {
        let mut s = Stats::default();
        s.add("minecraft:mined", "minecraft:stone", 2);
        s.custom("minecraft:play_time", 3);
        assert_eq!(s.get("mined", "minecraft:stone"), 2);
        assert_eq!(s.get("minecraft:custom", "minecraft:play_time"), 3);
        assert_eq!(
            s.to_json()["stats"]["minecraft:custom"]["minecraft:play_time"],
            3
        );
        s.reset("minecraft:mined", "minecraft:stone");
        assert_eq!(s.get("mined", "minecraft:stone"), 0);
    }

    /// The key is namespaced like the type, not only through `custom`: a bare
    /// key must not split into a second counter beside its full form, a bare
    /// tick key reaches the inline counter, and a snapshot's bare ids land on
    /// the counters `get` reads.
    #[test]
    fn bare_keys_name_the_same_counter_as_full_keys() {
        let mut s = Stats::default();
        s.add("mined", "stone", 2);
        s.add("minecraft:mined", "minecraft:stone", 3);
        assert_eq!(s.get("mined", "stone"), 5);
        assert_eq!(s.get("minecraft:mined", "minecraft:stone"), 5);
        assert_eq!(
            s.to_json()["stats"]["minecraft:mined"],
            serde_json::json!({"minecraft:stone": 5})
        );
        s.add("custom", "play_time", 4);
        assert_eq!(s.get("custom", "minecraft:play_time"), 4);
        assert_eq!(
            s.merged_values()["minecraft:custom"]["minecraft:play_time"],
            4
        );
        assert!(
            s.take_dirty()
                .contains(&("minecraft:custom".into(), "minecraft:play_time".into(), 4))
        );
        s.reset("mined", "stone");
        assert_eq!(s.get("minecraft:mined", "minecraft:stone"), 0);
        let snap = Stats::from_snapshot(&serde_json::json!({
            "stats": {"mined": {"stone": 7}, "custom": {"play_time": 9}}
        }))
        .unwrap();
        assert_eq!(snap.get("minecraft:mined", "minecraft:stone"), 7);
        assert_eq!(snap.get("custom", "play_time"), 9);
        assert_eq!(
            snap.to_json()["stats"]["minecraft:mined"],
            serde_json::json!({"minecraft:stone": 7})
        );
    }

    #[test]
    fn phantom_group_size_follows_difficulty() {
        // Expected from java.util.Random(12345): 1 + nextInt(id + 1), six draws each.
        let expected: [(i32, [i32; 6]); 4] = [
            (0, [1, 1, 1, 1, 1, 1]),
            (1, [1, 2, 2, 2, 2, 1]),
            (2, [2, 2, 1, 1, 2, 2]),
            (3, [2, 3, 4, 4, 4, 1]),
        ];
        for (id, sizes) in expected {
            let mut r = horizon_core::random::LegacyRandom::new(12345);
            let got: Vec<i32> = (0..6).map(|_| phantom_group_size(&mut r, id)).collect();
            assert_eq!(got, sizes, "difficulty {id}");
        }
    }

    #[test]
    fn counters_events_and_dirty_entries() {
        let mut s = Stats::default();
        s.custom("play_time", 1);
        s.custom("play_time", 1);
        s.add("mined", "minecraft:stone", 2);
        s.custom(&"x".repeat(100), 3);
        assert_eq!(s.get("custom", "minecraft:play_time"), 2);
        assert_eq!(s.get("mined", "minecraft:stone"), 2);
        assert_eq!(
            s.get("custom", &format!("minecraft:{}", "x".repeat(100))),
            3
        );
        assert_eq!(s.events.len(), 4);
        assert_eq!(
            s.events[1],
            (
                "minecraft:custom".into(),
                "minecraft:play_time".into(),
                Some(1)
            )
        );
        let long = format!("minecraft:{}", "x".repeat(100));
        let sent = |v: &[(&str, &str, i32)]| -> Vec<(String, String, i32)> {
            v.iter()
                .map(|&(t, k, n)| (t.to_owned(), k.to_owned(), n))
                .collect()
        };
        assert_eq!(
            s.take_dirty(),
            sent(&[
                ("minecraft:custom", "minecraft:play_time", 2),
                ("minecraft:custom", &long, 3),
                ("minecraft:mined", "minecraft:stone", 2),
            ])
        );
        assert!(s.take_dirty().is_empty());
        s.reset("mined", "minecraft:stone");
        assert_eq!(
            s.take_dirty(),
            sent(&[("minecraft:mined", "minecraft:stone", 0)])
        );
        s.mark_all_dirty();
        assert_eq!(s.take_dirty().len(), 3);
    }

    /// A snapshot is read whole or not at all; the file the mod's counters are saved to is replaced
    /// atomically and a failed save leaves the old one.
    #[test]
    fn a_snapshot_is_validated_whole_and_a_save_is_atomic() {
        let ok = serde_json::json!({"stats": {"minecraft:mined": {"minecraft:stone": 3}}});
        let read = Stats::from_snapshot(&ok).unwrap();
        assert_eq!(read.get("mined", "minecraft:stone"), 3);
        assert!(
            Stats::from_snapshot(&serde_json::json!({"stats": {}}))
                .unwrap()
                .is_empty()
        );
        for bad in [
            serde_json::json!({}),
            serde_json::json!({"DataVersion": 1}),
            serde_json::json!({"stats": []}),
            serde_json::json!({"stats": {"minecraft:mined": 5}}),
            serde_json::json!({"stats": {"minecraft:mined": {"minecraft:stone": "3"}}}),
            serde_json::json!({"stats": {"minecraft:mined": {"minecraft:stone": 2_147_483_648_i64}}}),
            serde_json::json!({"stats": {"minecraft:mined": {"minecraft:stone": 1.5}}}),
            // Type and key are identifiers: capitals, a second colon and a
            // trailing colon are not, however whole the number beside them.
            serde_json::json!({"stats": {"MINECRAFT:mined": {"minecraft:stone": 3}}}),
            serde_json::json!({"stats": {"minecraft:mined": {"minecraft:Stone": 3}}}),
            serde_json::json!({"stats": {"minecraft:mined": {"a:b:c": 3}}}),
            serde_json::json!({"stats": {"mined:": {"minecraft:stone": 3}}}),
            // Bare and full forms of one counter in one snapshot are a
            // duplicate, not a last-one-wins overwrite.
            serde_json::json!({"stats": {"mined": {"stone": 1}, "minecraft:mined": {"minecraft:stone": 2}}}),
        ] {
            assert!(Stats::from_snapshot(&bad).is_none(), "{bad}");
        }
        let dir = std::env::temp_dir().join(format!("stats-atomic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("p.json");
        read.try_write(&path).unwrap();
        assert!(!dir.join("p.json_new").exists());
        let before = std::fs::read_to_string(&path).unwrap();
        // the temporary file cannot be made (its name is a directory): the old file stays whole
        std::fs::create_dir(dir.join("p.json_new")).unwrap();
        let error = Stats::default().try_write(&path).unwrap_err();
        // The operating system's own error, not one rebuilt from its text.
        assert_ne!(error.kind(), std::io::ErrorKind::Other, "{error}");
        assert!(error.raw_os_error().is_some(), "{error}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tick_counters_preserve_order_snapshots_json_and_merged_values() {
        let mut s = Stats::default();
        s.add_tick_mask(0b11111, true);
        assert_eq!(
            s.events,
            vec![
                (
                    "minecraft:custom".into(),
                    "minecraft:play_time".into(),
                    Some(1)
                ),
                (
                    "minecraft:custom".into(),
                    "minecraft:total_world_time".into(),
                    Some(1)
                ),
                (
                    "minecraft:custom".into(),
                    "minecraft:time_since_death".into(),
                    Some(1)
                ),
                (
                    "minecraft:custom".into(),
                    "minecraft:sneak_time".into(),
                    Some(1)
                ),
                (
                    "minecraft:custom".into(),
                    "minecraft:time_since_rest".into(),
                    Some(1)
                ),
            ]
        );
        s.events.clear();
        assert_eq!(s.get("custom", "minecraft:play_time"), 1);
        assert_eq!(
            s.merged_values()["minecraft:custom"]["minecraft:play_time"],
            1
        );
        assert_eq!(
            s.to_json()["stats"]["minecraft:custom"]["minecraft:play_time"],
            1
        );

        // Unchanged play_time must emit zero events on replace; changed play_time updates inline store.
        let snap = Stats::from_snapshot(&serde_json::json!({
            "stats": {"minecraft:custom": {"minecraft:play_time": 1, "minecraft:sneak_time": 50}}
        }))
        .unwrap();
        assert_eq!(snap.get("custom", "minecraft:sneak_time"), 50);
        s.replace(snap);
        assert!(
            !s.events.iter().any(|(_, k, _)| k == "minecraft:play_time"),
            "unchanged play_time emitted events: {:?}",
            s.events
        );
        assert_eq!(s.get("custom", "minecraft:play_time"), 1);
        assert_eq!(s.get("custom", "minecraft:sneak_time"), 50);
        assert_eq!(s.get("custom", "minecraft:total_world_time"), 0);
        assert_eq!(
            s.to_json()["stats"]["minecraft:custom"]["minecraft:sneak_time"],
            50
        );

        // Explicit reset zeroes inline counters too, and the zeros
        // are stored (as `reset` stores them), so `to_json` persists
        // them and `mark_all_dirty` resends them instead of a client
        // keeping the pre-reset values.
        let reset = Stats::from_snapshot(&serde_json::json!({"stats": {}})).unwrap();
        s.replace(reset);
        assert!(!s.is_empty());
        assert_eq!(s.get("custom", "minecraft:play_time"), 0);
        assert_eq!(s.get("custom", "minecraft:sneak_time"), 0);
        assert_eq!(
            s.to_json()["stats"]["minecraft:custom"],
            serde_json::json!({
                "minecraft:play_time": 0,
                "minecraft:sneak_time": 0,
                "minecraft:time_since_death": 0,
                "minecraft:time_since_rest": 0,
                "minecraft:total_world_time": 0
            })
        );
        s.take_dirty();
        s.mark_all_dirty();
        assert_eq!(s.take_dirty().len(), 5);

        // The same stored zero for a non-tick counter `next` lacks.
        let mut mined = Stats::default();
        mined.add("mined", "minecraft:stone", 2);
        mined.replace(Stats::from_snapshot(&serde_json::json!({"stats": {}})).unwrap());
        assert_eq!(
            mined.to_json()["stats"],
            serde_json::json!({"minecraft:mined": {"minecraft:stone": 0}})
        );
        mined.take_dirty();
        mined.mark_all_dirty();
        assert_eq!(
            mined.take_dirty(),
            vec![("minecraft:mined".into(), "minecraft:stone".into(), 0)]
        );
    }

    /// `markAllDirty` unions (`dirty.addAll(...)`): a reset of an
    /// absent counter and of an absent tick counter stores its zero
    /// (Horizon `setValue`), so it goes out after `mark_all_dirty`
    /// alongside every stored counter — and again after the pending
    /// entries are taken, because the zero is stored, not pending-only.
    #[test]
    fn mark_all_dirty_keeps_pending_resets_of_absent_counters() {
        let mut s = Stats::default();
        s.add("mined", "minecraft:stone", 2);
        assert_eq!(s.take_dirty().len(), 1);
        // Neither counter existed: no `used` map at all, and
        // play_time was never present as a tick counter.
        s.reset("used", "minecraft:stick");
        s.reset("custom", "minecraft:play_time");
        s.mark_all_dirty();
        let sent = s.take_dirty();
        assert!(
            sent.contains(&("minecraft:mined".into(), "minecraft:stone".into(), 2)),
            "{sent:?}"
        );
        assert!(
            sent.contains(&("minecraft:used".into(), "minecraft:stick".into(), 0)),
            "{sent:?}"
        );
        assert!(
            sent.contains(&("minecraft:custom".into(), "minecraft:play_time".into(), 0)),
            "{sent:?}"
        );
        assert_eq!(sent.len(), 3, "{sent:?}");
        assert!(s.take_dirty().is_empty());
        // The reset zeros are stored, so a later markAllDirty
        // resends all three instead of dropping the resets.
        s.mark_all_dirty();
        assert_eq!(s.take_dirty().len(), 3);
    }

    /// Horizon `resetStat` is `setValue(stat, 0)`: resetting a
    /// counter that was never stored still stores the zero, for a
    /// tick counter (the fresh-player sleep/death reset), a
    /// non-tick custom key and any other type alike, so `to_json`
    /// persists it and a reload reads the same record back.
    #[test]
    fn reset_of_an_absent_counter_stores_the_zero() {
        let mut empty = Stats::default();
        empty.reset("custom", "minecraft:time_since_rest");
        empty.reset("custom", "minecraft:jump");
        empty.reset("mined", "minecraft:stone");
        assert_eq!(
            empty.to_json()["stats"],
            serde_json::json!({
                "minecraft:custom": {
                    "minecraft:jump": 0,
                    "minecraft:time_since_rest": 0
                },
                "minecraft:mined": {"minecraft:stone": 0}
            })
        );
        assert!(!empty.is_empty());
        let back = Stats::from_json(&empty.to_json());
        assert_eq!(back.to_json(), empty.to_json());

        // With an inline tick counter present, resetting a non-tick
        // custom key stores 0 beside it without disturbing it.
        let mut s = Stats::default();
        s.add_tick_mask(0b00001, true); // play_time
        s.reset("custom", "minecraft:jump");
        assert_eq!(
            s.to_json()["stats"]["minecraft:custom"]["minecraft:jump"],
            0
        );
        assert_eq!(
            s.to_json()["stats"]["minecraft:custom"]["minecraft:play_time"],
            1
        );
    }

    /// A saved file's bare/`:stone` ids land on the canonical counter
    /// and non-identifiers are dropped, not stored unreachable beside
    /// it and re-emitted forever; one bad entry does not void the rest.
    #[test]
    fn from_json_normalizes_ids_and_drops_non_identifiers() {
        let s = Stats::from_json(&serde_json::json!({
            "stats": {
                "mined": {"stone": 3, ":dirt": 1, "minecraft:Stone": 9, "a:b:c": 9},
                "MINECRAFT:used": {"minecraft:stick": 9},
                "custom": {"play_time": 40}
            }
        }));
        assert_eq!(s.get("minecraft:mined", "minecraft:stone"), 3);
        assert_eq!(s.get("mined", "dirt"), 1);
        assert_eq!(s.get("custom", "minecraft:play_time"), 40);
        let json = s.to_json();
        assert_eq!(
            json["stats"]["minecraft:mined"],
            serde_json::json!({"minecraft:dirt": 1, "minecraft:stone": 3})
        );
        assert!(json["stats"].get("minecraft:used").is_none(), "{json}");
    }

    /// One counter spelled two ways in one file (`mined`/`stone`
    /// beside `minecraft:mined`/`minecraft:stone`) is ambiguous:
    /// neither value wins by iteration order, the duplicated
    /// counter is dropped, and the rest of the file still loads.
    /// A duplicate whose other spelling carries no i32 value is
    /// not ambiguous and keeps the valid entry.
    #[test]
    fn from_json_drops_a_counter_spelled_two_ways() {
        let s = Stats::from_json(&serde_json::json!({
            "stats": {
                "mined": {"stone": 3, "dirt": 1},
                "minecraft:mined": {"minecraft:stone": 9},
                "custom": {"play_time": 40, "sneak_time": 5},
                "minecraft:custom": {"minecraft:play_time": 41}
            }
        }));
        assert_eq!(s.get("mined", "dirt"), 1);
        assert_eq!(s.get("custom", "sneak_time"), 5);
        assert_eq!(
            s.to_json()["stats"],
            serde_json::json!({
                "minecraft:custom": {"minecraft:sneak_time": 5},
                "minecraft:mined": {"minecraft:dirt": 1}
            })
        );
        let s = Stats::from_json(&serde_json::json!({
            "stats": {
                "mined": {"stone": "3"},
                "minecraft:mined": {"minecraft:stone": 9}
            }
        }));
        assert_eq!(s.get("mined", "stone"), 9);
    }

    /// The duplicate tombstone in `from_json`: a third spelling
    /// of a dropped counter (a tick counter included) does not
    /// resurrect it, while a later spelling carrying no i32
    /// value still leaves the valid entry standing.
    #[test]
    fn from_json_third_spelling_does_not_resurrect_a_dropped_counter() {
        let s = Stats::from_json(&serde_json::json!({
            "stats": {
                "mined": {"stone": 3, "dirt": 1},
                "minecraft:mined": {"minecraft:stone": 9},
                ":mined": {":stone": 7},
                "custom": {"play_time": 40, "sneak_time": 5},
                "minecraft:custom": {"minecraft:play_time": 41},
                ":custom": {":play_time": 42},
                "used": {"stick": 2},
                "minecraft:used": {"minecraft:stick": "2"}
            }
        }));
        assert_eq!(
            s.to_json()["stats"],
            serde_json::json!({
                "minecraft:custom": {"minecraft:sneak_time": 5},
                "minecraft:mined": {"minecraft:dirt": 1},
                "minecraft:used": {"minecraft:stick": 2}
            })
        );
        assert!(s.events.is_empty(), "{:?}", s.events);
    }

    /// Events carry the delta that landed, not the requested amount:
    /// a saturated counter must not move a scoreboard follower.
    #[test]
    fn saturated_adds_emit_the_actual_delta() {
        let mut s = Stats::default();
        s.set_received("custom".into(), "play_time".into(), i32::MAX);
        s.set_received("mined".into(), "stone".into(), i32::MIN);
        s.add_tick_mask(0b00001, true);
        s.add("mined", "stone", -5);
        s.custom("play_time", 5);
        assert_eq!(s.get("custom", "play_time"), i32::MAX);
        assert_eq!(s.get("mined", "stone"), i32::MIN);
        assert_eq!(
            s.events,
            vec![
                (
                    "minecraft:custom".into(),
                    "minecraft:play_time".into(),
                    Some(0)
                ),
                ("minecraft:mined".into(), "minecraft:stone".into(), Some(0)),
                (
                    "minecraft:custom".into(),
                    "minecraft:play_time".into(),
                    Some(0)
                ),
            ]
        );
    }

    /// A map counter's first award creates it from zero, under
    /// a new type and as a new key under an existing type
    /// alike: the stored value and the event delta are the
    /// award itself, at the `i32` extremes too, and each
    /// created counter is dirty with its value. The next award
    /// on a created counter accumulates onto it in place.
    #[test]
    fn first_award_creates_a_map_counter_with_its_own_delta() {
        let mut s = Stats::default();
        s.add("mined", "stone", i32::MAX);
        s.add("mined", "dirt", i32::MIN);
        s.add("used", "stick", -3);
        assert_eq!(s.get("mined", "stone"), i32::MAX);
        assert_eq!(s.get("mined", "dirt"), i32::MIN);
        assert_eq!(s.get("used", "stick"), -3);
        assert_eq!(
            s.events,
            vec![
                (
                    "minecraft:mined".into(),
                    "minecraft:stone".into(),
                    Some(i32::MAX)
                ),
                (
                    "minecraft:mined".into(),
                    "minecraft:dirt".into(),
                    Some(i32::MIN)
                ),
                ("minecraft:used".into(), "minecraft:stick".into(), Some(-3)),
            ]
        );
        assert_eq!(
            s.take_dirty(),
            vec![
                (
                    "minecraft:mined".into(),
                    "minecraft:dirt".into(),
                    i32::MIN
                ),
                (
                    "minecraft:mined".into(),
                    "minecraft:stone".into(),
                    i32::MAX
                ),
                ("minecraft:used".into(), "minecraft:stick".into(), -3),
            ]
        );
        s.events.clear();
        s.add("used", "stick", 3);
        s.add("mined", "stone", 5);
        assert_eq!(s.get("used", "stick"), 0);
        assert_eq!(s.get("mined", "stone"), i32::MAX);
        assert_eq!(
            s.events,
            vec![
                ("minecraft:used".into(), "minecraft:stick".into(), Some(3)),
                ("minecraft:mined".into(), "minecraft:stone".into(), Some(0)),
            ]
        );
    }

    /// An upgrade that produces unreadable JSON is a failed upgrade:
    /// the file is read as saved.
    #[test]
    fn an_unreadable_upgrade_falls_back_to_the_saved_file() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-stats-upgrade-fallback-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("stats.json");
        std::fs::write(&path, r#"{"stats":{"minecraft:mined":{"minecraft:stone":3}}}"#).unwrap();
        fn broken_upgrade(_: &str) -> Option<String> {
            Some("not json".to_owned())
        }
        let json = read_player_json(&path, broken_upgrade).unwrap();
        assert_eq!(json["stats"]["minecraft:mined"]["minecraft:stone"], 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An upgrade that produces parseable non-object JSON (`null`,
    /// an array, a scalar) is likewise a failed upgrade: a stats or
    /// advancements file is an object, so accepting it would lose
    /// the saved counters exactly as unreadable output would.
    #[test]
    fn a_non_object_upgrade_falls_back_to_the_saved_file() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-stats-non-object-upgrade-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("stats.json");
        std::fs::write(&path, r#"{"stats":{"minecraft:mined":{"minecraft:stone":3}}}"#).unwrap();
        fn null_upgrade(_: &str) -> Option<String> {
            Some("null".to_owned())
        }
        fn array_upgrade(_: &str) -> Option<String> {
            Some("[]".to_owned())
        }
        fn scalar_upgrade(_: &str) -> Option<String> {
            Some("42".to_owned())
        }
        for upgrade in [null_upgrade, array_upgrade, scalar_upgrade] {
            let json = read_player_json(&path, upgrade).unwrap();
            assert_eq!(
                json["stats"]["minecraft:mined"]["minecraft:stone"], 3,
                "{json}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn phantom_countdown_and_replace_saturate_and_carry_load_state() {
        let mut s = Stats::default();
        s.set_phantom_tick(i32::MIN);
        assert!(s.phantom_due());
        s.set_phantom_tick(i32::MAX);
        s.phantom_delay(1);
        assert!(!s.phantom_due());

        let next = Stats::from_snapshot(&serde_json::json!({"stats": {}})).unwrap();
        assert!(!s.loaded);
        s.replace(next);
        assert!(s.loaded);
        assert!(!valid_path_segment(""));
    }

    /// A non-identifier type/key can never be a Horizon `Stat`, and
    /// storing it would lose it on reload (`from_json` drops it):
    /// `add`/`reset`/`set_received` refuse it with no counter, event
    /// or dirty entry, and a file/snapshot carrying one (the empty
    /// path included) does not resurrect it.
    #[test]
    fn non_identifier_counters_are_refused_everywhere() {
        let mut s = Stats::default();
        for (ty, key) in [
            ("MINED", "stone"),
            ("mined", "Stone"),
            ("a:b:c", "stone"),
            ("mined", "a:b:c"),
            ("..:mined", "stone"),
            (":", "stone"),
            ("mined", ":"),
            ("", ""),
            ("minecraft:", "minecraft:stone"),
            ("mined", "minecraft:"),
            ("mined", "minecraft:stone:extra"),
            ("minecraft:mined:extra", "stone"),
        ] {
            s.add(ty, key, 3);
            s.reset(ty, key);
            s.set_received(ty.into(), key.into(), 3);
        }
        assert!(s.is_empty(), "{:?}", s.to_json());
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        assert_eq!(s.to_json()["stats"], serde_json::json!({}));

        let file = Stats::from_json(&serde_json::json!({
            "stats": {"": {"": 4}, "minecraft:mined": {"minecraft:stone": 2}}
        }));
        assert_eq!(file.get("mined", "stone"), 2);
        assert_eq!(
            file.to_json()["stats"],
            serde_json::json!({"minecraft:mined": {"minecraft:stone": 2}})
        );
        assert!(Stats::from_snapshot(&serde_json::json!({
            "stats": {"": {"": 4}}
        }))
        .is_none());
        // A valid counter still round-trips whole.
        let back = Stats::from_json(&file.to_json());
        assert_eq!(back.to_json(), file.to_json());
    }

    /// `load_from` takes the whole loaded state: a phantom countdown
    /// left by the previous holder does not survive a load whose
    /// parsed counters carry none.
    #[test]
    fn load_from_restarts_the_phantom_countdown() {
        let mut s = Stats::default();
        s.set_phantom_tick(72000);
        s.add("mined", "stone", 1);
        s.load_from(Stats::from_json(&serde_json::json!({
            "stats": {"minecraft:mined": {"minecraft:stone": 7}}
        })));
        assert_eq!(s.get("mined", "stone"), 7);
        assert!(s.events.is_empty());
        assert!(s.take_dirty().is_empty());
        assert!(s.phantom_due(), "countdown restarted from the load");
    }

    /// `picked_up` as the Bedrock pickup caller feeds it: the
    /// orgCount of the stack before the add, stored under the
    /// canonical type/key and persisted by `to_json`. An
    /// empty/air stack (in any spelling) is no pickup and a
    /// negative orgCount no amount picked up, as at the
    /// `award_*` sites: neither moves a counter, queues an
    /// event or marks anything dirty.
    #[test]
    fn picked_up_org_count_persists() {
        let mut s = Stats::default();
        s.add("picked_up", "minecraft:stone", 64);
        s.add("minecraft:picked_up", "stone", 3);
        assert_eq!(s.get("picked_up", "stone"), 67);
        assert_eq!(
            s.to_json()["stats"]["minecraft:picked_up"],
            serde_json::json!({"minecraft:stone": 67})
        );
        assert!(s.take_dirty().contains(&(
            "minecraft:picked_up".into(),
            "minecraft:stone".into(),
            67
        )));
        s.events.clear();
        s.add("picked_up", "minecraft:air", 3);
        s.add("picked_up", "air", 3);
        s.add("minecraft:picked_up", ":air", 3);
        s.add("picked_up", "minecraft:stone", -5);
        assert_eq!(s.get("picked_up", "stone"), 67);
        assert_eq!(s.get("picked_up", "minecraft:air"), 0);
        assert_eq!(
            s.to_json()["stats"]["minecraft:picked_up"],
            serde_json::json!({"minecraft:stone": 67})
        );
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
    }

    /// `ServerPlayer.drop` as the Bedrock throw callers feed it:
    /// each throw adds the stack's whole count to `dropped` and
    /// one to custom `drop`; an empty/air stack awards nothing.
    #[test]
    fn player_drop_awards_dropped_count_and_one_drop() {
        let mut s = Stats::default();
        s.award_player_drop("minecraft:stick", 5);
        s.award_player_drop("stick", 1);
        s.award_player_drop("minecraft:stone", 64);
        assert_eq!(s.get("dropped", "minecraft:stick"), 6);
        assert_eq!(s.get("dropped", "stone"), 64);
        assert_eq!(s.get("custom", "minecraft:drop"), 3);
        assert_eq!(
            s.to_json()["stats"]["minecraft:dropped"],
            serde_json::json!({"minecraft:stick": 6, "minecraft:stone": 64})
        );
        assert_eq!(
            s.to_json()["stats"]["minecraft:custom"]["minecraft:drop"],
            3
        );
        // No entity, no award: empty, air and negative stacks.
        s.award_player_drop("minecraft:stick", 0);
        s.award_player_drop("minecraft:air", 3);
        s.award_player_drop("air", 3);
        s.award_player_drop(":air", 3);
        s.award_player_drop("", 3);
        s.award_player_drop("minecraft:stick", -2);
        // A non-identifier names no item entity either: neither
        // half of the award lands, not even the custom `drop`.
        s.award_player_drop("Stone", 3);
        assert_eq!(s.get("dropped", "minecraft:stick"), 6);
        assert_eq!(s.get("dropped", "minecraft:air"), 0);
        assert_eq!(s.get("custom", "minecraft:drop"), 3);
        assert!(s.take_dirty().contains(&(
            "minecraft:custom".into(),
            "minecraft:drop".into(),
            3
        )));
    }

    /// `ResultSlot.onTake` as the Bedrock crafting-take caller
    /// feeds it: each craft adds the whole result count to
    /// `crafted` under the canonical type/key and persists by
    /// `to_json`; an empty/air result awards nothing.
    #[test]
    fn crafting_take_awards_crafted_count() {
        let mut s = Stats::default();
        s.award_crafted("minecraft:oak_planks", 4);
        s.award_crafted("oak_planks", 4);
        s.award_crafted("minecraft:crafting_table", 1);
        assert_eq!(s.get("crafted", "minecraft:oak_planks"), 8);
        assert_eq!(
            s.to_json()["stats"]["minecraft:crafted"],
            serde_json::json!({
                "minecraft:crafting_table": 1,
                "minecraft:oak_planks": 8
            })
        );
        s.award_crafted("minecraft:oak_planks", 0);
        s.award_crafted("minecraft:air", 3);
        s.award_crafted("air", 3);
        s.award_crafted(":air", 3);
        s.award_crafted("", 3);
        s.award_crafted("minecraft:oak_planks", -2);
        assert_eq!(s.get("crafted", "oak_planks"), 8);
        assert!(s.take_dirty().contains(&(
            "minecraft:crafted".into(),
            "minecraft:oak_planks".into(),
            8
        )));
    }

    /// `BlocksAttacks.hurtBlockingItem` as the Bedrock shield-block
    /// caller feeds it: one `used` per blocked hit under the
    /// canonical type/key, persisted by `to_json`; an empty/air
    /// stack awards nothing.
    #[test]
    fn shield_block_awards_one_item_used() {
        let mut s = Stats::default();
        s.award_item_used("minecraft:shield");
        s.award_item_used("shield");
        assert_eq!(s.get("used", "minecraft:shield"), 2);
        assert_eq!(
            s.to_json()["stats"]["minecraft:used"],
            serde_json::json!({"minecraft:shield": 2})
        );
        s.award_item_used("minecraft:air");
        s.award_item_used("air");
        s.award_item_used(":air");
        s.award_item_used("");
        assert_eq!(s.get("used", "shield"), 2);
        assert!(s.take_dirty().contains(&(
            "minecraft:used".into(),
            "minecraft:shield".into(),
            2
        )));
    }

    /// A received absolute value supersedes the pending local change
    /// to the same counter: its queued delta and dirty entry are
    /// dropped (the delta must not land on the received value, nor
    /// the value be resent to its sender), other counters' pending
    /// changes survive, and a refused non-identifier clears nothing.
    #[test]
    fn set_received_supersedes_pending_change_to_the_same_counter() {
        let mut s = Stats::default();
        s.add("mined", "stone", 2);
        s.add_tick_mask(0b00001, true); // play_time
        s.custom("jump", 1);
        s.set_received("mined".into(), "stone".into(), 100);
        s.set_received("custom".into(), "play_time".into(), 50);
        assert_eq!(s.get("mined", "stone"), 100);
        assert_eq!(s.get("custom", "play_time"), 50);
        assert_eq!(
            s.events,
            vec![("minecraft:custom".into(), "minecraft:jump".into(), Some(1))]
        );
        assert_eq!(
            s.take_dirty(),
            vec![("minecraft:custom".into(), "minecraft:jump".into(), 1)]
        );
        // A refused spelling names no counter and clears no pending change.
        s.add("used", "stick", 1);
        s.set_received("USED".into(), "stick".into(), 9);
        assert_eq!(s.get("used", "stick"), 1);
        assert_eq!(
            s.take_dirty(),
            vec![("minecraft:used".into(), "minecraft:stick".into(), 1)]
        );
        assert_eq!(s.events.len(), 2);
    }

    /// `awardStat(stat, 0)` changes nothing: no stored zero (tick or
    /// otherwise) to persist in `to_json`, no event, no dirty entry,
    /// and an existing counter is neither moved nor resent. A
    /// non-zero award beside it still lands, negative included.
    #[test]
    fn a_zero_award_changes_nothing() {
        let mut s = Stats::default();
        s.add("mined", "stone", 0);
        s.custom("play_time", 0);
        s.custom("jump", 0);
        assert!(s.is_empty(), "{:?}", s.to_json());
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        assert_eq!(s.to_json()["stats"], serde_json::json!({}));
        s.add("mined", "stone", 2);
        assert_eq!(s.take_dirty().len(), 1);
        s.events.clear();
        s.add("mined", "stone", 0);
        assert_eq!(s.get("mined", "stone"), 2);
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        s.add("mined", "stone", -2);
        assert_eq!(s.get("mined", "stone"), 0);
        assert_eq!(
            s.events,
            vec![("minecraft:mined".into(), "minecraft:stone".into(), Some(-2))]
        );
    }

    /// Cave/void air are the empty stack too (no item form of
    /// their own; the equipment owner's judge reads them empty
    /// at any count), in every spelling `Identifier::parse`
    /// reads: no award site — pickup, throw, craft or shield
    /// use — lands a counter, event or dirty entry for them,
    /// while a modded `custom:air` is a real item and awards.
    #[test]
    fn cave_and_void_air_are_empty_at_every_award_site() {
        let mut s = Stats::default();
        for empty in [
            "minecraft:cave_air",
            "cave_air",
            ":cave_air",
            "minecraft:void_air",
            "void_air",
            ":void_air",
        ] {
            s.add("picked_up", empty, 3);
            s.award_player_drop(empty, 3);
            s.award_crafted(empty, 3);
            s.award_item_used(empty);
        }
        assert!(s.is_empty(), "{:?}", s.to_json());
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        assert_eq!(s.to_json()["stats"], serde_json::json!({}));
        s.award_player_drop("custom:air", 2);
        assert_eq!(s.get("dropped", "custom:air"), 2);
        assert_eq!(s.get("custom", "minecraft:drop"), 1);
    }

    /// `mined` as the Bedrock block-break caller feeds it: the
    /// broken block's name under the canonical type/key. An
    /// air/cave/void-air cell is no block broken (the break
    /// path refuses only `minecraft:air` by name), so it lands
    /// no counter, event or dirty entry, as at the pickup site;
    /// a modded `custom:air` block is a real block and counts.
    #[test]
    fn mined_air_family_is_no_block_broken() {
        let mut s = Stats::default();
        for empty in [
            "minecraft:air",
            "air",
            ":air",
            "minecraft:cave_air",
            "cave_air",
            ":void_air",
        ] {
            s.add("mined", empty, 1);
        }
        s.add("minecraft:mined", "minecraft:stone", 1);
        s.add("mined", "custom:air", 1);
        assert_eq!(s.get("mined", "stone"), 1);
        assert_eq!(s.get("mined", "custom:air"), 1);
        assert_eq!(
            s.to_json()["stats"]["minecraft:mined"],
            serde_json::json!({"custom:air": 1, "minecraft:stone": 1})
        );
        assert_eq!(s.events.len(), 2, "{:?}", s.events);
        assert_eq!(s.take_dirty().len(), 2);
    }

    /// `add_tick_mask` walks only the set bits: bits past the
    /// five tick counters name nothing (no counter, event or
    /// dirty entry), and a sparse mask's events stay in key
    /// order.
    #[test]
    fn tick_mask_ignores_high_bits_and_keeps_event_order() {
        let mut s = Stats::default();
        s.add_tick_mask(0b1110_0000, true);
        assert!(s.is_empty(), "{:?}", s.to_json());
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        // total_world_time (bit 1) and time_since_rest (bit 4),
        // with the high bits set beside them.
        s.add_tick_mask(0b1111_0010, true);
        assert_eq!(
            s.events,
            vec![
                (
                    "minecraft:custom".into(),
                    "minecraft:total_world_time".into(),
                    Some(1)
                ),
                (
                    "minecraft:custom".into(),
                    "minecraft:time_since_rest".into(),
                    Some(1)
                ),
            ]
        );
        assert_eq!(s.get("custom", "play_time"), 0);
        assert_eq!(s.get("custom", "total_world_time"), 1);
        assert_eq!(s.get("custom", "time_since_rest"), 1);
        assert_eq!(s.take_dirty().len(), 2);
    }

    /// The tick pair's identifier-scan skip in
    /// `add`/`reset`/`set_received` is exact-match only: every
    /// spelling of a tick counter still lands on it, and a
    /// lookalike that is no identifier is still refused.
    #[test]
    fn tick_pair_spellings_land_and_lookalikes_are_refused() {
        let mut s = Stats::default();
        s.add("custom", "play_time", 3);
        s.add(":custom", ":sneak_time", 2);
        s.add("minecraft:custom", "minecraft:Play_time", 5);
        s.add("minecraft:custom", "minecraft:play_time ", 5);
        assert_eq!(s.get("custom", "play_time"), 3);
        assert_eq!(s.get("custom", "sneak_time"), 2);
        s.reset("custom", "minecraft:play_time");
        assert_eq!(s.get("custom", "play_time"), 0);
        s.set_received("custom".into(), "play_time".into(), 7);
        assert_eq!(s.get("custom", "play_time"), 7);
        assert_eq!(s.get("custom", "sneak_time"), 2);
        assert_eq!(
            s.to_json()["stats"]["minecraft:custom"],
            serde_json::json!({
                "minecraft:play_time": 7,
                "minecraft:sneak_time": 2
            })
        );
    }

    /// The custom type's identifier-scan skip in
    /// `add`/`reset`/`set_received` is exact-match only: a
    /// non-tick custom counter (the per-tick movement awards)
    /// still lands through all three, and a custom pair with a
    /// non-identifier key is still refused by all three.
    #[test]
    fn custom_type_scan_skip_is_exact_match_only() {
        let mut s = Stats::default();
        s.add("custom", "walk_one_cm", 3);
        s.add("minecraft:custom", "Walk_one_cm", 5);
        s.reset("custom", "Walk_one_cm");
        s.set_received("custom".into(), "Walk_one_cm".into(), 9);
        assert_eq!(s.get("custom", "walk_one_cm"), 3);
        assert_eq!(
            s.to_json()["stats"]["minecraft:custom"],
            serde_json::json!({"minecraft:walk_one_cm": 3})
        );
        s.reset("custom", "walk_one_cm");
        assert_eq!(s.get("custom", "walk_one_cm"), 0);
        s.set_received("custom".into(), "walk_one_cm".into(), 7);
        assert_eq!(s.get("custom", "walk_one_cm"), 7);
    }

    /// The existing-counter fast path in `add`/`mark_dirty_non_tick`
    /// (the per-tick movement award) is the same award as the
    /// creating path: repeated adds accumulate on the one counter
    /// with each delta queued, the dirty set holds the counter
    /// once at its final value, a first award under an existing
    /// type and under a new type still creates its counter, and
    /// an add after the dirty entry was taken (or superseded by
    /// `set_received`) marks it dirty again.
    #[test]
    fn repeated_adds_on_an_existing_counter_accumulate_and_dirty_once() {
        let mut s = Stats::default();
        s.add("custom", "walk_one_cm", 30);
        s.add("custom", "walk_one_cm", 25);
        s.add("minecraft:custom", "minecraft:walk_one_cm", 5);
        assert_eq!(s.get("custom", "walk_one_cm"), 60);
        assert_eq!(
            s.events,
            vec![
                (
                    "minecraft:custom".into(),
                    "minecraft:walk_one_cm".into(),
                    Some(30)
                ),
                (
                    "minecraft:custom".into(),
                    "minecraft:walk_one_cm".into(),
                    Some(25)
                ),
                (
                    "minecraft:custom".into(),
                    "minecraft:walk_one_cm".into(),
                    Some(5)
                ),
            ]
        );
        assert_eq!(
            s.take_dirty(),
            vec![(
                "minecraft:custom".into(),
                "minecraft:walk_one_cm".into(),
                60
            )]
        );
        // First award of a new key under the existing type, and of
        // a counter under a new type: both create, both dirty.
        s.add("custom", "sprint_one_cm", 10);
        s.add("mined", "stone", 2);
        assert_eq!(s.get("custom", "sprint_one_cm"), 10);
        assert_eq!(s.get("mined", "stone"), 2);
        assert_eq!(s.take_dirty().len(), 2);
        // Taken dirty is re-marked by the next award on the
        // existing counter, and so is a received value's counter.
        s.add("custom", "walk_one_cm", 1);
        assert_eq!(
            s.take_dirty(),
            vec![(
                "minecraft:custom".into(),
                "minecraft:walk_one_cm".into(),
                61
            )]
        );
        s.set_received("custom".into(), "walk_one_cm".into(), 100);
        assert!(s.take_dirty().is_empty());
        s.add("custom", "walk_one_cm", 1);
        assert_eq!(s.get("custom", "walk_one_cm"), 101);
        assert_eq!(
            s.take_dirty(),
            vec![(
                "minecraft:custom".into(),
                "minecraft:walk_one_cm".into(),
                101
            )]
        );
    }

    /// The custom fast path in `add` (bare valid-path key, the
    /// per-tick movement award's shape) and the single
    /// canonicalisation in the `award_*` sites land exactly
    /// where the general path did: every spelling of one
    /// counter is the one counter, a bare tick key still
    /// reaches the inline counter, lookalikes that are no
    /// identifier path are still refused with no counter,
    /// event or dirty entry, and a `:item` award names the
    /// canonical item.
    #[test]
    fn custom_fast_path_and_award_canonicalisation_match_the_general_path() {
        let mut s = Stats::default();
        // Fast path, then the same counters by their other
        // spellings through the general path.
        s.add("custom", "walk_one_cm", 30);
        s.custom("jump", 1);
        s.custom(":jump", 1);
        s.custom("minecraft:jump", 1);
        s.add("custom", "play_time", 5);
        assert_eq!(s.get("custom", "walk_one_cm"), 30);
        assert_eq!(s.get("custom", "jump"), 3);
        assert_eq!(s.get("custom", "minecraft:play_time"), 5);
        assert_eq!(
            s.to_json()["stats"]["minecraft:custom"],
            serde_json::json!({
                "minecraft:jump": 3,
                "minecraft:play_time": 5,
                "minecraft:walk_one_cm": 30
            })
        );
        assert_eq!(s.events.len(), 5, "{:?}", s.events);
        assert_eq!(s.take_dirty().len(), 3);
        s.events.clear();
        // No identifier path, no counter: capitals, the empty
        // key and a second colon are refused by the fast path's
        // gate and by the general path alike.
        for key in ["Walk_one_cm", "", "a:b:c", "walk one cm"] {
            s.add("custom", key, 3);
            s.custom(key, 3);
        }
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        assert_eq!(s.get("custom", "walk_one_cm"), 30);
        // The awards canonicalise once: a `:item` spelling
        // lands on the canonical item, both drop halves
        // together.
        s.award_player_drop(":stick", 2);
        s.award_crafted(":oak_planks", 4);
        s.award_item_used(":shield");
        assert_eq!(s.get("dropped", "minecraft:stick"), 2);
        assert_eq!(s.get("custom", "minecraft:drop"), 1);
        assert_eq!(s.get("crafted", "minecraft:oak_planks"), 4);
        assert_eq!(s.get("used", "minecraft:shield"), 1);
        assert_eq!(s.take_dirty().len(), 4);
    }

    /// The movement shortcut in `add` (the nine `*_one_cm` names
    /// straight to their static canonical key) lands exactly
    /// where the general path did: each name is its canonical
    /// counter in `to_json`, with its event and dirty entry, the
    /// same counter by its other spellings accumulates onto it,
    /// a zero award still changes nothing, and keys the length
    /// gate or the match miss (`jump`, a lookalike valid path)
    /// fall through to the existing paths — a non-identifier
    /// lookalike still refused with no counter, event or dirty
    /// entry.
    #[test]
    fn movement_shortcut_lands_on_the_canonical_counters() {
        let mut s = Stats::default();
        let movement = [
            ("swim_one_cm", 10),
            ("walk_under_water_one_cm", 20),
            ("walk_on_water_one_cm", 30),
            ("climb_one_cm", 40),
            ("sprint_one_cm", 50),
            ("crouch_one_cm", 60),
            ("walk_one_cm", 70),
            ("aviate_one_cm", 80),
            ("fly_one_cm", 90),
        ];
        for (key, amount) in movement {
            s.add("custom", key, amount);
            assert_eq!(s.get("custom", key), amount, "{key}");
        }
        assert_eq!(
            s.to_json()["stats"]["minecraft:custom"],
            serde_json::json!({
                "minecraft:aviate_one_cm": 80,
                "minecraft:climb_one_cm": 40,
                "minecraft:crouch_one_cm": 60,
                "minecraft:fly_one_cm": 90,
                "minecraft:sprint_one_cm": 50,
                "minecraft:swim_one_cm": 10,
                "minecraft:walk_on_water_one_cm": 30,
                "minecraft:walk_one_cm": 70,
                "minecraft:walk_under_water_one_cm": 20
            })
        );
        assert_eq!(s.events.len(), 9, "{:?}", s.events);
        assert!(s.events.contains(&(
            "minecraft:custom".into(),
            "minecraft:walk_one_cm".into(),
            Some(70)
        )));
        let dirty = s.take_dirty();
        assert_eq!(dirty.len(), 9, "{dirty:?}");
        assert!(dirty.contains(&(
            "minecraft:custom".into(),
            "minecraft:walk_under_water_one_cm".into(),
            20
        )));
        // The same counters by their other spellings, through
        // the general path, accumulate onto the shortcut's.
        s.add("minecraft:custom", "minecraft:walk_one_cm", 5);
        s.custom(":sprint_one_cm", 5);
        assert_eq!(s.get("custom", "walk_one_cm"), 75);
        assert_eq!(s.get("custom", "sprint_one_cm"), 55);
        assert_eq!(s.take_dirty().len(), 2);
        s.events.clear();
        // A zero movement award changes nothing, and a saturated
        // movement counter emits the delta that landed (0).
        s.add("custom", "walk_one_cm", 0);
        assert_eq!(s.get("custom", "walk_one_cm"), 75);
        assert!(s.events.is_empty(), "{:?}", s.events);
        s.set_received("custom".into(), "fly_one_cm".into(), i32::MAX);
        s.add("custom", "fly_one_cm", 5);
        assert_eq!(s.get("custom", "fly_one_cm"), i32::MAX);
        assert_eq!(
            s.events,
            vec![(
                "minecraft:custom".into(),
                "minecraft:fly_one_cm".into(),
                Some(0)
            )]
        );
        // Misses fall through unchanged: `jump` (length gate)
        // and a lookalike valid path land as their own counters,
        // while a non-identifier lookalike is refused outright.
        s.events.clear();
        s.take_dirty();
        s.custom("jump", 1);
        s.add("custom", "walk_one_cmm", 3);
        s.add("custom", "walk_one_cm ", 3);
        s.add("custom", "Walk_one_cm", 3);
        assert_eq!(s.get("custom", "jump"), 1);
        assert_eq!(s.get("custom", "walk_one_cmm"), 3);
        assert_eq!(s.get("custom", "walk_one_cm"), 75);
        assert_eq!(s.events.len(), 2, "{:?}", s.events);
        assert_eq!(s.take_dirty().len(), 2);
    }

    /// The movement award's dirty bit (`movement_dirty`, in
    /// place of the dirty map's two BTree lookups per tick) is
    /// the same pending entry the map held: repeated awards and
    /// a mark by another spelling, a reset or `mark_all_dirty`
    /// merge into one entry at the final value, taken dirty is
    /// re-marked, `set_received` supersedes the bit (and only
    /// the custom type's bit), `load_from` clears it, and a zero
    /// award sets none.
    #[test]
    fn movement_dirty_bit_merges_once_and_is_superseded_and_cleared() {
        let mut s = Stats::default();
        s.add("custom", "walk_one_cm", 30);
        s.add("custom", "walk_one_cm", 25);
        // The same counter by its full spelling marks the map.
        s.add("minecraft:custom", "minecraft:walk_one_cm", 5);
        assert_eq!(
            s.take_dirty(),
            vec![(
                "minecraft:custom".into(),
                "minecraft:walk_one_cm".into(),
                60
            )]
        );
        assert!(s.take_dirty().is_empty());
        // A reset's map entry and the next award's bit are one.
        s.reset("custom", "walk_one_cm");
        s.add("custom", "walk_one_cm", 7);
        assert_eq!(
            s.take_dirty(),
            vec![(
                "minecraft:custom".into(),
                "minecraft:walk_one_cm".into(),
                7
            )]
        );
        // `mark_all_dirty`'s map entries and a later bit are one
        // entry per counter, at the final values.
        s.add("custom", "sprint_one_cm", 3);
        s.mark_all_dirty();
        s.add("custom", "walk_one_cm", 1);
        let dirty = s.take_dirty();
        assert_eq!(dirty.len(), 2, "{dirty:?}");
        assert!(dirty.contains(&(
            "minecraft:custom".into(),
            "minecraft:walk_one_cm".into(),
            8
        )));
        assert!(dirty.contains(&(
            "minecraft:custom".into(),
            "minecraft:sprint_one_cm".into(),
            3
        )));
        // A received value supersedes its counter's bit and
        // queued delta; the other movement counter's pending
        // entry and event are untouched.
        s.events.clear();
        s.add("custom", "walk_one_cm", 10);
        s.add("custom", "sprint_one_cm", 10);
        s.set_received("custom".into(), "walk_one_cm".into(), 100);
        assert_eq!(s.get("custom", "walk_one_cm"), 100);
        assert_eq!(
            s.events,
            vec![(
                "minecraft:custom".into(),
                "minecraft:sprint_one_cm".into(),
                Some(10)
            )]
        );
        assert_eq!(
            s.take_dirty(),
            vec![(
                "minecraft:custom".into(),
                "minecraft:sprint_one_cm".into(),
                13
            )]
        );
        // The same key under another type owns no bit and
        // clears none.
        s.add("custom", "walk_one_cm", 1);
        s.set_received("mined".into(), "walk_one_cm".into(), 4);
        assert_eq!(s.get("mined", "walk_one_cm"), 4);
        assert_eq!(
            s.take_dirty(),
            vec![(
                "minecraft:custom".into(),
                "minecraft:walk_one_cm".into(),
                101
            )]
        );
        // A load clears the pending bit with the rest of the
        // recorded changes; the next award re-marks it, and a
        // zero award marks nothing.
        s.add("custom", "walk_one_cm", 1);
        s.load_from(Stats::from_json(&serde_json::json!({
            "stats": {"minecraft:custom": {"minecraft:walk_one_cm": 9}}
        })));
        assert_eq!(s.get("custom", "walk_one_cm"), 9);
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        s.add("custom", "walk_one_cm", 0);
        assert!(s.take_dirty().is_empty());
        s.add("custom", "walk_one_cm", 1);
        assert_eq!(
            s.take_dirty(),
            vec![(
                "minecraft:custom".into(),
                "minecraft:walk_one_cm".into(),
                10
            )]
        );
    }

    /// The existing-counter path in `set_received` (set in place,
    /// no owned type/key strings allocated for `entry`/`insert`
    /// to drop) is the same received value as the creating
    /// paths: a bare or full spelling replaces the one stored
    /// counter and supersedes only its pending event/dirty
    /// entry (a movement counter's bit included), while a new
    /// key under an existing type and a counter under a new
    /// type still create theirs, with no event or dirty entry.
    #[test]
    fn set_received_replaces_existing_and_creates_new_counters() {
        let mut s = Stats::default();
        s.add("mined", "stone", 2);
        s.custom("jump", 1);
        // Existing counter, by its bare spelling.
        s.set_received("mined".into(), "stone".into(), 100);
        assert_eq!(s.get("mined", "stone"), 100);
        assert_eq!(
            s.events,
            vec![("minecraft:custom".into(), "minecraft:jump".into(), Some(1))]
        );
        assert_eq!(
            s.take_dirty(),
            vec![("minecraft:custom".into(), "minecraft:jump".into(), 1)]
        );
        s.events.clear();
        // The same counter by its full spelling is still the one
        // counter, replaced again with nothing queued or dirty.
        s.set_received("minecraft:mined".into(), "minecraft:stone".into(), 101);
        assert_eq!(s.get("mined", "stone"), 101);
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        // A new key under the existing type, and a counter under
        // a new type: both create, neither queues or dirties.
        s.set_received("mined".into(), "dirt".into(), 5);
        s.set_received("used".into(), "stick".into(), 3);
        assert_eq!(s.get("mined", "dirt"), 5);
        assert_eq!(s.get("used", "stick"), 3);
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        assert_eq!(
            s.to_json()["stats"],
            serde_json::json!({
                "minecraft:custom": {"minecraft:jump": 1},
                "minecraft:mined": {"minecraft:dirt": 5, "minecraft:stone": 101},
                "minecraft:used": {"minecraft:stick": 3}
            })
        );
        // An existing movement counter: the received value
        // replaces it and supersedes its dirty bit and event.
        s.add("custom", "walk_one_cm", 30);
        s.set_received("custom".into(), "walk_one_cm".into(), 7);
        assert_eq!(s.get("custom", "walk_one_cm"), 7);
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
    }

    /// The inline movement counters (the per-tick award's slot
    /// in place of the `values` BTree walk at both levels) are
    /// the one counter at every site: every spelling of a
    /// movement award accumulates on the slot, the same key
    /// under another type stays a separate map counter, a
    /// reset of an absent movement counter stores its zero, a
    /// received value supersedes the slot's dirty bit and
    /// queued delta, saturation emits the delta that landed,
    /// a duplicated movement counter in a file is dropped and
    /// not resurrected by a third spelling, and `load_from`,
    /// `mark_all_dirty`, `replace` and `to_json` carry the
    /// present slots (the custom section written even when
    /// `values` holds no custom map).
    #[test]
    fn inline_movement_counters_are_the_one_counter_at_every_site() {
        fn json_counter(s: &Stats, ty: &str, key: &str) -> Option<i64> {
            s.to_json().get("stats")?.get(ty)?.get(key)?.as_i64()
        }
        let mut s = Stats::default();
        assert!(s.is_empty());
        s.add("custom", "walk_one_cm", 30);
        s.add("minecraft:custom", "minecraft:walk_one_cm", 5);
        s.custom(":walk_one_cm", 1);
        assert_eq!(s.get("custom", "walk_one_cm"), 36);
        assert!(!s.is_empty());
        assert_eq!(
            json_counter(&s, "minecraft:custom", "minecraft:walk_one_cm"),
            Some(36)
        );
        assert_eq!(
            s.type_map("minecraft:custom").get("minecraft:walk_one_cm"),
            Some(&36)
        );
        assert_eq!(
            s.merged_values()["minecraft:custom"]["minecraft:walk_one_cm"],
            36
        );
        assert_eq!(
            s.take_dirty(),
            vec![(
                "minecraft:custom".into(),
                "minecraft:walk_one_cm".into(),
                36
            )]
        );
        // The same key under another type is its own map
        // counter and touches neither the slot nor its bit.
        s.add("mined", "walk_one_cm", 4);
        assert_eq!(s.get("mined", "walk_one_cm"), 4);
        assert_eq!(s.get("custom", "walk_one_cm"), 36);
        assert_eq!(
            json_counter(&s, "minecraft:mined", "minecraft:walk_one_cm"),
            Some(4)
        );
        s.take_dirty();
        s.events.clear();
        // A reset of an absent movement counter stores the
        // zero, dirty by its bit.
        s.reset("custom", "sprint_one_cm");
        assert_eq!(
            json_counter(&s, "minecraft:custom", "minecraft:sprint_one_cm"),
            Some(0)
        );
        assert_eq!(
            s.take_dirty(),
            vec![(
                "minecraft:custom".into(),
                "minecraft:sprint_one_cm".into(),
                0
            )]
        );
        // A received value replaces the slot and supersedes
        // its pending bit and queued delta.
        s.events.clear();
        s.add("custom", "walk_one_cm", 10);
        s.set_received("custom".into(), "minecraft:walk_one_cm".into(), 100);
        assert_eq!(s.get("custom", "walk_one_cm"), 100);
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        // Saturation on the slot emits the delta that landed.
        s.set_received("custom".into(), "walk_one_cm".into(), i32::MAX);
        s.add("custom", "walk_one_cm", 5);
        assert_eq!(s.get("custom", "walk_one_cm"), i32::MAX);
        assert_eq!(
            s.events,
            vec![(
                "minecraft:custom".into(),
                "minecraft:walk_one_cm".into(),
                Some(0)
            )]
        );
        // A file's movement counter loads into the slot; one
        // spelled two ways is dropped, and a third spelling
        // does not resurrect it.
        let mut custom = serde_json::Map::new();
        custom.insert(
            "minecraft:walk_one_cm".into(),
            serde_json::Value::from(9),
        );
        custom.insert("walk_one_cm".into(), serde_json::Value::from(10));
        custom.insert(":walk_one_cm".into(), serde_json::Value::from(11));
        custom.insert(
            "minecraft:sprint_one_cm".into(),
            serde_json::Value::from(7),
        );
        custom.insert("minecraft:jump".into(), serde_json::Value::from(2));
        let mut all = serde_json::Map::new();
        all.insert(
            "minecraft:custom".into(),
            serde_json::Value::Object(custom),
        );
        let mut root = serde_json::Map::new();
        root.insert("stats".into(), serde_json::Value::Object(all));
        let loaded = Stats::from_json(&serde_json::Value::Object(root));
        assert_eq!(loaded.get("custom", "walk_one_cm"), 0);
        assert_eq!(
            json_counter(&loaded, "minecraft:custom", "minecraft:walk_one_cm"),
            None
        );
        assert_eq!(loaded.get("custom", "sprint_one_cm"), 7);
        assert_eq!(loaded.get("custom", "jump"), 2);
        // `load_from` carries the slots and clears the pending
        // changes; `mark_all_dirty` re-marks the present slot
        // beside the map counters, once each.
        s.load_from(loaded);
        assert_eq!(s.get("custom", "sprint_one_cm"), 7);
        assert_eq!(s.get("custom", "walk_one_cm"), 0);
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        s.mark_all_dirty();
        let dirty = s.take_dirty();
        assert_eq!(dirty.len(), 2, "{dirty:?}");
        assert!(dirty.contains(&(
            "minecraft:custom".into(),
            "minecraft:sprint_one_cm".into(),
            7
        )));
        assert!(dirty.contains(&("minecraft:custom".into(), "minecraft:jump".into(), 2)));
        // `replace` raises the slot it carries and returns a
        // slot it lacks to a stored zero, each dirty once.
        let mut next = Stats::default();
        next.add("custom", "walk_one_cm", 3);
        s.events.clear();
        s.replace(next);
        assert_eq!(s.get("custom", "walk_one_cm"), 3);
        assert_eq!(s.get("custom", "sprint_one_cm"), 0);
        assert_eq!(s.get("custom", "jump"), 0);
        assert_eq!(
            json_counter(&s, "minecraft:custom", "minecraft:sprint_one_cm"),
            Some(0)
        );
        assert_eq!(
            json_counter(&s, "minecraft:custom", "minecraft:walk_one_cm"),
            Some(3)
        );
        let dirty = s.take_dirty();
        assert_eq!(dirty.len(), 3, "{dirty:?}");
        // The custom section is written from the slots alone,
        // beside types on either side of it in `values`.
        let mut only = Stats::default();
        only.add("used", "stick", 1);
        only.add("mined", "stone", 1);
        only.add("custom", "fly_one_cm", 6);
        assert_eq!(
            json_counter(&only, "minecraft:custom", "minecraft:fly_one_cm"),
            Some(6)
        );
        assert_eq!(
            json_counter(&only, "minecraft:used", "minecraft:stick"),
            Some(1)
        );
        assert_eq!(
            json_counter(&only, "minecraft:mined", "minecraft:stone"),
            Some(1)
        );
    }

    /// Every spelling `Identifier::parse` reads as the default
    /// namespace -- bare, leading-colon (stack-buffered like the
    /// bare form, not a fresh `format!` per call) and full -- is
    /// the one counter, at stack-buffer length and past it, for
    /// the type as for the key.
    #[test]
    fn leading_colon_spelling_names_the_same_counter_at_any_length() {
        let mut s = Stats::default();
        s.add(":mined", ":stone", 1);
        s.add("mined", "stone", 2);
        s.add("minecraft:mined", "minecraft:stone", 4);
        assert_eq!(s.get(":mined", ":stone"), 7);
        assert_eq!(s.events.len(), 3, "{:?}", s.events);
        assert!(s
            .events
            .iter()
            .all(|(ty, key, _)| ty.as_str() == "minecraft:mined" && key.as_str() == "minecraft:stone"));
        // Past the 96-byte stack buffer both spellings still land
        // on the one counter (the allocating fallback).
        let long = "x".repeat(100);
        s.add("custom", &format!(":{long}"), 1);
        s.add("custom", &long, 2);
        assert_eq!(s.get("custom", &format!("minecraft:{long}")), 3);
        // A foreign namespace is untouched by the defaulting.
        s.add("custom:thing", ":stone", 5);
        assert_eq!(s.get("custom:thing", "minecraft:stone"), 5);
        assert_eq!(s.get("minecraft:thing", "stone"), 0);
    }

    /// The block-break/pickup award spellings (`add("mined",
    /// block, 1)`, `add("picked_up", &stack.name, orgCount)`)
    /// take `add`'s bare-type fast path and land on the one
    /// canonical counter the general path names, bare key and
    /// canonical key alike; a leading-colon key still lands
    /// through the general path, a non-identifier key is
    /// refused with no counter, event or dirty entry, and a
    /// movement name under `mined` is its own map counter,
    /// never the custom movement slot.
    #[test]
    fn mined_and_picked_up_fast_path_matches_the_general_path() {
        let mut s = Stats::default();
        s.add("mined", "minecraft:stone", 1);
        s.add("mined", "stone", 2);
        s.add("mined", ":stone", 4);
        s.add("minecraft:mined", "minecraft:stone", 8);
        assert_eq!(s.get("mined", "stone"), 15);
        s.add("picked_up", "dirt", 3);
        s.add("picked_up", "minecraft:dirt", 5);
        assert_eq!(s.get("picked_up", "dirt"), 8);
        // A foreign-namespace key is stored as spelled.
        s.add("mined", "custom:stone", 1);
        assert_eq!(s.get("mined", "custom:stone"), 1);
        assert_eq!(s.get("mined", "stone"), 15);
        // A movement name under `mined` is a map counter; the
        // custom slot is untouched.
        s.add("mined", "minecraft:walk_one_cm", 6);
        assert_eq!(s.get("mined", "walk_one_cm"), 6);
        assert_eq!(s.get("custom", "walk_one_cm"), 0);
        assert_eq!(s.events.len(), 8, "{:?}", s.events);
        assert!(s.events.iter().all(|(ty, _, _)| ty.starts_with("minecraft:")));
        let dirty = s.take_dirty();
        assert_eq!(dirty.len(), 4, "{dirty:?}");
        assert!(dirty.contains(&(
            "minecraft:mined".into(),
            "minecraft:stone".into(),
            15
        )));
        assert!(dirty.contains(&(
            "minecraft:picked_up".into(),
            "minecraft:dirt".into(),
            8
        )));
        // Non-identifier keys are refused on the fast path's
        // type spellings too, with nothing queued or dirty.
        s.events.clear();
        for bad in ["Stone", "minecraft:Stone", "", "minecraft:", "a:b:c"] {
            s.add("mined", bad, 1);
            s.add("picked_up", bad, 1);
        }
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        assert_eq!(s.get("mined", "stone"), 15);
        assert_eq!(s.get("picked_up", "dirt"), 8);
    }

    /// Resetting a counter that already exists zeroes it in
    /// place (the in-place path in `reset`), and marking a
    /// second counter dirty under an already-dirty type joins
    /// that type's one dirty set (the `get_mut` path in
    /// `mark_dirty_non_tick`): the stored zero, the reset
    /// event and one dirty entry per counter all survive,
    /// for an existing counter, a new counter under an
    /// existing type and a counter of a new type alike.
    #[test]
    fn reset_of_an_existing_counter_and_dirty_under_a_dirty_type() {
        let mut s = Stats::default();
        s.add("mined", "stone", 5);
        s.add("mined", "dirt", 2);
        assert_eq!(s.take_dirty().len(), 2);
        s.events.clear();

        // Existing counter, existing type: zero stored,
        // reset event queued, dirty once.
        s.reset("mined", "stone");
        assert_eq!(s.get("mined", "stone"), 0);
        assert_eq!(
            s.events,
            vec![("minecraft:mined".into(), "minecraft:stone".into(), None)]
        );
        // A second reset of the same counter re-marks the
        // same dirty entry, never a duplicate.
        s.reset("minecraft:mined", "minecraft:stone");
        // New counter under the already-dirty type joins its
        // set; a counter of a new type starts its own.
        s.reset("mined", "gravel");
        s.reset("crafted", "stone");
        let dirty = s.take_dirty();
        assert_eq!(dirty.len(), 3, "{dirty:?}");
        assert!(dirty.contains(&("minecraft:mined".into(), "minecraft:stone".into(), 0)));
        assert!(dirty.contains(&("minecraft:mined".into(), "minecraft:gravel".into(), 0)));
        assert!(dirty.contains(&("minecraft:crafted".into(), "minecraft:stone".into(), 0)));
        assert!(s.take_dirty().is_empty());
        // The stored zeros persist and awarding resumes from 0.
        assert_eq!(
            s.to_json()["stats"]["minecraft:mined"]["minecraft:stone"],
            serde_json::json!(0)
        );
        s.add("mined", "stone", 3);
        assert_eq!(s.get("mined", "stone"), 3);
        assert_eq!(s.get("mined", "dirt"), 2);
    }

    /// The reset fast path -- sleep's canonical tick spelling,
    /// the bare tick/movement/map custom names, and
    /// `reset_death_timers` by slot -- is the general path's
    /// reset: the stored zero, one reset event and one dirty
    /// entry per counter, in call order, untouched counters
    /// untouched. A spelling off the fast path (the canonical
    /// type, a canonical movement key) still lands on the
    /// same counter.
    #[test]
    fn reset_custom_fast_path_matches_the_general_reset() {
        let mut s = Stats::default();
        s.add_tick_mask(0b1_1111, false);
        s.add("custom", "walk_one_cm", 30);
        s.custom("jump", 3);
        s.custom("deaths", 1);
        s.events.clear();
        assert_eq!(s.take_dirty().len(), 8);

        s.reset("custom", "minecraft:time_since_rest");
        s.reset("custom", "play_time");
        s.reset("custom", "walk_one_cm");
        s.reset("custom", "jump");
        assert_eq!(
            s.events,
            vec![
                (
                    "minecraft:custom".into(),
                    "minecraft:time_since_rest".into(),
                    None
                ),
                ("minecraft:custom".into(), "minecraft:play_time".into(), None),
                (
                    "minecraft:custom".into(),
                    "minecraft:walk_one_cm".into(),
                    None
                ),
                ("minecraft:custom".into(), "minecraft:jump".into(), None),
            ]
        );
        let dirty = s.take_dirty();
        assert_eq!(dirty.len(), 4, "{dirty:?}");
        for key in [
            "minecraft:time_since_rest",
            "minecraft:play_time",
            "minecraft:walk_one_cm",
            "minecraft:jump",
        ] {
            assert!(
                dirty.contains(&("minecraft:custom".into(), key.into(), 0)),
                "{dirty:?}"
            );
        }
        assert_eq!(s.get("custom", "time_since_rest"), 0);
        assert_eq!(s.get("custom", "total_world_time"), 1);
        assert_eq!(s.get("custom", "deaths"), 1);
        assert_eq!(
            s.to_json()["stats"]["minecraft:custom"]["minecraft:walk_one_cm"],
            serde_json::json!(0)
        );

        // Off the fast path, the same movement counter.
        s.add("custom", "walk_one_cm", 5);
        s.events.clear();
        assert_eq!(s.take_dirty().len(), 1);
        s.reset("minecraft:custom", "minecraft:walk_one_cm");
        assert_eq!(s.get("custom", "walk_one_cm"), 0);
        assert_eq!(
            s.events,
            vec![(
                "minecraft:custom".into(),
                "minecraft:walk_one_cm".into(),
                None
            )]
        );

        // Death timers by slot, death before rest.
        s.custom("time_since_death", 9);
        s.custom("time_since_rest", 9);
        s.events.clear();
        s.reset_death_timers();
        assert_eq!(
            s.events,
            vec![
                (
                    "minecraft:custom".into(),
                    "minecraft:time_since_death".into(),
                    None
                ),
                (
                    "minecraft:custom".into(),
                    "minecraft:time_since_rest".into(),
                    None
                ),
            ]
        );
        assert_eq!(s.get("custom", "time_since_death"), 0);
        assert_eq!(s.get("custom", "time_since_rest"), 0);
    }

    /// The one-walk load in `from_json` (the type's map found
    /// once per block, tick/movement classified once) is the
    /// same load as the per-counter `raw_get`/`entry` walks:
    /// interleaved tick, movement and map counters in one
    /// custom block land in their slots/map, a counter spelled
    /// two ways in one block or across type spellings is
    /// dropped and not resurrected by a third spelling, a
    /// block of only invalid entries creates no section or
    /// empty map, and the counters beside the dropped ones
    /// still load and round-trip.
    #[test]
    fn from_json_one_walk_load_matches_the_per_counter_load() {
        let mut s = Stats::from_json(&serde_json::json!({
            "stats": {
                "custom": {
                    "jump": 1,
                    "minecraft:play_time": 40,
                    "walk_one_cm": 30,
                    "minecraft:jump": 2,
                    ":jump": 3,
                    "play_time": 41,
                    "minecraft:walk_one_cm": 31,
                    "deaths": 4,
                    "sneak_time": 5,
                    "fly_one_cm": 6
                },
                ":custom": {":play_time": 42},
                "minecraft:mined": {"stone": 3, "dirt": 1},
                "mined": {"minecraft:stone": 9, ":stone": 7, "gravel": 2},
                "used": {"Stick": 9}
            }
        }));
        assert_eq!(
            s.to_json()["stats"],
            serde_json::json!({
                "minecraft:custom": {
                    "minecraft:deaths": 4,
                    "minecraft:fly_one_cm": 6,
                    "minecraft:sneak_time": 5
                },
                "minecraft:mined": {"minecraft:dirt": 1, "minecraft:gravel": 2}
            })
        );
        assert_eq!(s.get("custom", "jump"), 0);
        assert_eq!(s.get("custom", "play_time"), 0);
        assert_eq!(s.get("custom", "walk_one_cm"), 0);
        assert!(s.merged_values().get("minecraft:used").is_none());
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        let back = Stats::from_json(&s.to_json());
        assert_eq!(back.to_json(), s.to_json());
    }

    /// The known bare custom names in `add` (`jump`, `deaths`,
    /// `drop` and the tick counters by their bare spellings,
    /// straight to their static canonical key) land exactly
    /// where the general custom fast path did: each is its
    /// canonical counter (a tick name its inline slot) in
    /// `to_json`, with its event and dirty entry, the same
    /// counter by its other spellings accumulates onto it, a
    /// zero award still changes nothing, a saturated counter
    /// emits the delta that landed, and lookalikes fall
    /// through unchanged — a valid-path lookalike its own
    /// counter, a non-identifier still refused with no
    /// counter, event or dirty entry.
    #[test]
    fn known_bare_custom_names_land_on_the_canonical_counters() {
        let mut s = Stats::default();
        s.custom("jump", 1);
        s.add("custom", "deaths", 2);
        s.custom("drop", 3);
        s.custom("play_time", 40);
        s.custom("total_world_time", 50);
        s.custom("time_since_death", 60);
        s.custom("sneak_time", 70);
        s.custom("time_since_rest", 80);
        assert_eq!(s.get("custom", "jump"), 1);
        assert_eq!(s.get("custom", "deaths"), 2);
        assert_eq!(s.get("custom", "drop"), 3);
        assert_eq!(s.get("custom", "minecraft:play_time"), 40);
        assert_eq!(s.get("custom", "minecraft:time_since_rest"), 80);
        assert_eq!(
            s.to_json()["stats"]["minecraft:custom"],
            serde_json::json!({
                "minecraft:deaths": 2,
                "minecraft:drop": 3,
                "minecraft:jump": 1,
                "minecraft:play_time": 40,
                "minecraft:sneak_time": 70,
                "minecraft:time_since_death": 60,
                "minecraft:time_since_rest": 80,
                "minecraft:total_world_time": 50
            })
        );
        assert_eq!(s.events.len(), 8, "{:?}", s.events);
        assert!(s.events.contains(&(
            "minecraft:custom".into(),
            "minecraft:jump".into(),
            Some(1)
        )));
        assert!(s.events.contains(&(
            "minecraft:custom".into(),
            "minecraft:sneak_time".into(),
            Some(70)
        )));
        assert_eq!(s.take_dirty().len(), 8);
        // The same counters by their other spellings, through
        // the general path, accumulate onto the shortcut's;
        // a zero award changes nothing.
        s.custom(":jump", 1);
        s.add("minecraft:custom", "minecraft:play_time", 5);
        s.custom("jump", 0);
        s.custom("play_time", 0);
        assert_eq!(s.get("custom", "jump"), 2);
        assert_eq!(s.get("custom", "play_time"), 45);
        assert_eq!(s.take_dirty().len(), 2);
        // A saturated shortcut counter emits the delta that
        // landed (0), map and inline alike.
        s.events.clear();
        s.set_received("custom".into(), "jump".into(), i32::MAX);
        s.set_received("custom".into(), "sneak_time".into(), i32::MAX);
        s.custom("jump", 5);
        s.custom("sneak_time", 5);
        assert_eq!(s.get("custom", "jump"), i32::MAX);
        assert_eq!(s.get("custom", "sneak_time"), i32::MAX);
        assert_eq!(
            s.events,
            vec![
                ("minecraft:custom".into(), "minecraft:jump".into(), Some(0)),
                (
                    "minecraft:custom".into(),
                    "minecraft:sneak_time".into(),
                    Some(0)
                ),
            ]
        );
        // Lookalikes fall through unchanged: a valid path is
        // its own counter, a non-identifier is refused.
        s.events.clear();
        s.take_dirty();
        s.custom("jumps", 4);
        s.custom("Jump", 4);
        s.custom("play_time ", 4);
        assert_eq!(s.get("custom", "jumps"), 4);
        assert_eq!(s.get("custom", "jump"), i32::MAX);
        assert_eq!(s.get("custom", "play_time"), 45);
        assert_eq!(s.events.len(), 1, "{:?}", s.events);
        assert_eq!(s.take_dirty().len(), 1);
    }

    /// A stored-form id as `to_json` writes it is borrowed, not
    /// copied, on load (`parse_stored_id`): the type and the
    /// tick/movement keys a load only classifies into their
    /// inline slots allocate nothing, and a map counter's key is
    /// owned once, when stored. Bare and `:path` forms still
    /// read as `Identifier::parse` reads them, a non-identifier
    /// is still None, and the load itself is unchanged: inline
    /// and map counters land where they did, a counter spelled
    /// two ways (canonical beside bare) is dropped and a third
    /// spelling does not resurrect it, and a snapshot reads the
    /// same ids the same strict way.
    #[test]
    fn canonical_stored_ids_load_borrowed_and_unchanged() {
        assert!(matches!(
            parse_stored_id("minecraft:stone"),
            Some(Cow::Borrowed("minecraft:stone"))
        ));
        assert!(matches!(
            parse_stored_id("custom:stone"),
            Some(Cow::Borrowed("custom:stone"))
        ));
        assert!(matches!(
            parse_stored_id("stone"),
            Some(Cow::Owned(ref s)) if s == "minecraft:stone"
        ));
        assert!(matches!(
            parse_stored_id(":stone"),
            Some(Cow::Owned(ref s)) if s == "minecraft:stone"
        ));
        assert_eq!(parse_stored_id("Stone"), None);
        assert_eq!(parse_stored_id(""), None);
        assert_eq!(parse_stored_id("minecraft:"), None);

        let mut s = Stats::from_json(&serde_json::json!({
            "stats": {
                "minecraft:custom": {
                    "minecraft:play_time": 40,
                    "play_time": 41,
                    ":play_time": 42,
                    "minecraft:walk_one_cm": 30,
                    "walk_one_cm": 31,
                    "minecraft:jump": 3,
                    "minecraft:sneak_time": 5
                },
                "custom": {"deaths": 4},
                ":custom": {":drop": 6},
                "mined": {"stone": 2},
                "minecraft:mined": {"minecraft:stone": 9, "minecraft:dirt": 1},
                "used": {"Stick": 9, "minecraft:stick": 2}
            }
        }));
        assert_eq!(
            s.to_json()["stats"],
            serde_json::json!({
                "minecraft:custom": {
                    "minecraft:deaths": 4,
                    "minecraft:drop": 6,
                    "minecraft:jump": 3,
                    "minecraft:sneak_time": 5
                },
                "minecraft:mined": {"minecraft:dirt": 1},
                "minecraft:used": {"minecraft:stick": 2}
            })
        );
        assert_eq!(s.get("custom", "play_time"), 0);
        assert_eq!(s.get("custom", "walk_one_cm"), 0);
        assert_eq!(s.get("custom", "sneak_time"), 5);
        assert_eq!(s.get("mined", "stone"), 0);
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        let back = Stats::from_json(&s.to_json());
        assert_eq!(back.to_json(), s.to_json());

        let snap = Stats::from_snapshot(&serde_json::json!({
            "stats": {
                "minecraft:custom": {"minecraft:play_time": 40, "jump": 3},
                "mined": {"minecraft:stone": 2}
            }
        }))
        .unwrap();
        assert_eq!(snap.get("custom", "play_time"), 40);
        assert_eq!(snap.get("custom", "jump"), 3);
        assert_eq!(snap.get("mined", "stone"), 2);
        assert!(Stats::from_snapshot(&serde_json::json!({
            "stats": {"minecraft:mined": {"minecraft:stone": 2, "stone": 3}}
        }))
        .is_none());
    }

    /// The load's per-block custom classification (`is_custom`
    /// in `from_json`): only the custom type's tick/movement
    /// names land in the inline slots, the same names under
    /// another type are ordinary map counters that neither
    /// read nor disturb the slots, and a duplicated map
    /// counter beside them is still dropped (the tombstone
    /// lookup the empty-map skip bypasses only while no
    /// duplicate has been seen).
    #[test]
    fn from_json_non_custom_tick_and_movement_names_are_map_counters() {
        let mut s = Stats::from_json(&serde_json::json!({
            "stats": {
                "custom": {"play_time": 40, "walk_one_cm": 30},
                "mined": {
                    "play_time": 3,
                    "walk_one_cm": 4,
                    "stone": 1
                },
                "minecraft:mined": {"minecraft:stone": 9},
                "used": {"time_since_rest": 5, "sprint_one_cm": 6}
            }
        }));
        assert_eq!(s.get("custom", "play_time"), 40);
        assert_eq!(s.get("custom", "walk_one_cm"), 30);
        assert_eq!(s.get("mined", "play_time"), 3);
        assert_eq!(s.get("mined", "walk_one_cm"), 4);
        assert_eq!(s.get("used", "time_since_rest"), 5);
        assert_eq!(s.get("used", "sprint_one_cm"), 6);
        // The duplicated mined stone is dropped; the rest,
        // slots and map counters alike, round-trips whole.
        assert_eq!(
            s.to_json()["stats"],
            serde_json::json!({
                "minecraft:custom": {
                    "minecraft:play_time": 40,
                    "minecraft:walk_one_cm": 30
                },
                "minecraft:mined": {
                    "minecraft:play_time": 3,
                    "minecraft:walk_one_cm": 4
                },
                "minecraft:used": {
                    "minecraft:sprint_one_cm": 6,
                    "minecraft:time_since_rest": 5
                }
            })
        );
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.take_dirty().is_empty());
        let back = Stats::from_json(&s.to_json());
        assert_eq!(back.to_json(), s.to_json());
        assert_eq!(back.get("mined", "play_time"), 3);
        assert_eq!(back.get("custom", "play_time"), 40);
    }
}
