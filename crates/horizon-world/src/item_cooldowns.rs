//! Horizon `ItemCooldowns` / `UseCooldown`, copied first and then
//! harmonized for Bedrock.
//!
//! This module is the single owner of per-player item-cooldown state:
//! start/end ticks by cooldown group in a Java `HashMap`, so expiry and
//! remaining-entry order are Java bucket order. Production reaches it
//! through `horizon_items::cooldowns::Cooldowns`, whose key wraps the
//! canonical Horizon group id (`Arc<str>`, plus its `Identifier` when
//! the spelling is one, so bucket order is vanilla's) and whose plain
//! (observer-free) operations delegate here; the server use gate checks
//! that same canonical group, while the `PlayerStartItemCooldown`
//! packet category is derived from it separately
//! (`cooldowns::bedrock_category` strips the vanilla namespace), so
//! overlay and gate can never file one cooldown under two groups. The
//! `Arc<str>` `*_str` lookups and `Observer` (Horizon's
//! `onCooldownStarted`/`onCooldownEnded` callback surface) have no
//! production caller today; they are kept as the copied surface.

use horizon_core::java_hash_map::{CursorError, JavaHashMap, JavaKey};
use std::{convert::Infallible, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CooldownInstance {
    pub start: i32,
    pub end: i32,
}

pub struct ItemCooldowns<K> {
    pub tick_count: i32,
    entries: JavaHashMap<K, CooldownInstance>,
    /// The earliest end tick a scan has seen, as a skip hint for
    /// `tick`: while it is still ahead of the counter no entry can
    /// have run out, so the bucket scan is skipped entirely.
    /// `None` means unknown (a sweep fired a callback / failed
    /// part-way with entries still filed) and the next tick
    /// scans. Removals and longer replacements leave it
    /// stale-early, which only costs that one scan; `file` moves
    /// it earlier when a new entry ends sooner, never later, so
    /// it can never skip past a real expiry — except filing that
    /// leaves a sole entry (into an empty map, or replacing the
    /// only entry), where that entry's end is the exact earliest
    /// expiry, so the hint is established at once and even the
    /// first tick after a cooldown starts skips the bucket scan.
    next_expiry: Option<i32>,
}

// Manual impls: `JavaHashMap`'s Clone/Debug require `K: JavaKey`, which
// derive would not add (imperfect derives).
impl<K: JavaKey + Clone> Clone for ItemCooldowns<K> {
    fn clone(&self) -> Self {
        Self {
            tick_count: self.tick_count,
            entries: self.entries.clone(),
            next_expiry: self.next_expiry,
        }
    }
}

impl<K: JavaKey + std::fmt::Debug> std::fmt::Debug for ItemCooldowns<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ItemCooldowns")
            .field("tick_count", &self.tick_count)
            .field("entries", &self.entries)
            .finish()
    }
}

pub trait Observer<K: JavaKey + Clone> {
    type Error;
    fn started(
        &mut self,
        cooldowns: &mut ItemCooldowns<K>,
        group: K,
        duration: i32,
    ) -> Result<(), Self::Error>;
    fn ended(&mut self, cooldowns: &mut ItemCooldowns<K>, group: K) -> Result<(), Self::Error>;
}

/// Vanilla's own player uses the plain class: no callbacks.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoObserver;

impl<K: JavaKey + Clone> Observer<K> for NoObserver {
    type Error = Infallible;

    fn started(
        &mut self,
        _cooldowns: &mut ItemCooldowns<K>,
        _group: K,
        _duration: i32,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    fn ended(&mut self, _cooldowns: &mut ItemCooldowns<K>, _group: K) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// Collects the groups whose cooldown ended, in Java bucket order —
/// the plain tick's `onCooldownEnded` hand-back.
#[derive(Clone, Debug)]
pub struct EndedGroups<K>(pub Vec<K>);

// Manual: derive would require `K: Default` for the empty Vec.
impl<K> Default for EndedGroups<K> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<K: JavaKey + Clone> Observer<K> for EndedGroups<K> {
    type Error = Infallible;

    fn started(
        &mut self,
        _cooldowns: &mut ItemCooldowns<K>,
        _group: K,
        _duration: i32,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    fn ended(&mut self, _cooldowns: &mut ItemCooldowns<K>, group: K) -> Result<(), Self::Error> {
        self.0.push(group);
        Ok(())
    }
}

#[derive(Debug)]
pub enum TickError<E> {
    Iterator(CursorError),
    Observer(E),
}

impl<K: JavaKey + Clone> Default for ItemCooldowns<K> {
    fn default() -> Self {
        Self::with_tick_count(0)
    }
}

impl<K: JavaKey + Clone> ItemCooldowns<K> {
    pub fn with_tick_count(tick_count: i32) -> Self {
        Self {
            tick_count,
            entries: JavaHashMap::default(),
            next_expiry: None,
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = (&K, &CooldownInstance)> {
        self.entries.entries()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Each group still cooling down and its ticks left, in Java
    /// `HashMap` bucket order. The difference wraps, so an entry whose
    /// end tick wrapped past `i32::MAX` still reports its real
    /// remaining time instead of reading as long expired. An entry
    /// whose end tick has been reached but which no tick has removed
    /// yet (an `ended` observer error stops that tick's expiry sweep
    /// part-way, leaving later expired entries filed) is not still
    /// cooling down — `percent`/`is_on_cooldown` already read it as
    /// finished — so it is not reported here with zero or negative
    /// ticks left; the next tick still removes it and fires `ended`.
    /// Symmetrically, an entry whose start tick is still ahead of
    /// the counter (the public `tick_count` moved back past it)
    /// never reports more ticks left than its whole duration —
    /// `percent` already clamps that state to a full 1.0, so the
    /// two readouts agree instead of `remaining` inventing extra
    /// ticks the cooldown never had.
    pub fn remaining(&self) -> impl Iterator<Item = (&K, i32)> {
        self.entries.entries().filter_map(|(group, instance)| {
            let ticks = instance.end.wrapping_sub(self.tick_count);
            let duration = instance.end.wrapping_sub(instance.start);
            (ticks > 0 && duration > 0).then_some((group, ticks.min(duration)))
        })
    }

    fn percent_of(&self, instance: Option<&CooldownInstance>, partial_tick: f32) -> f32 {
        // An absent group (the common gate miss) answers before the
        // partial tick is even sanitised.
        let Some(instance) = instance else {
            return 0.0;
        };
        let duration = instance.end.wrapping_sub(instance.start);
        if duration <= 0 {
            return 0.0;
        }
        // A corrupt partial tick never leaves 0.0..=1.0: NaN reads as
        // the tick boundary and anything outside clamps to the nearer
        // end. Identical for every valid partial tick.
        let partial_tick = if partial_tick.is_nan() {
            0.0
        } else {
            partial_tick.clamp(0.0, 1.0)
        };
        let remaining = instance.end.wrapping_sub(self.tick_count) as f32 - partial_tick;
        (remaining / duration as f32).clamp(0.0, 1.0)
    }

    /// The boolean half of `percent_of` at partial tick 0, read off
    /// the entry in integers: the percent is positive exactly when
    /// the duration and the wrapping ticks left are both positive
    /// (the same pair `remaining` reports). The smallest positive
    /// ratio, one tick left of an `i32::MAX` duration, is still far
    /// above `f32` underflow, so the clamp can never zero it, and
    /// zero or negative ticks left clamp to exactly 0.0 — so the
    /// gate never divides out a fraction only to compare it
    /// against zero.
    fn on_cooldown_of(&self, instance: Option<&CooldownInstance>) -> bool {
        instance.is_some_and(|instance| {
            instance.end.wrapping_sub(instance.start) > 0
                && instance.end.wrapping_sub(self.tick_count) > 0
        })
    }

    /// `getCooldownPercent`: what is left of the entry, from 1 to 0.
    pub fn percent(&self, group: &K, partial_tick: f32) -> f32 {
        self.percent_of(self.entries.get(group), partial_tick)
    }

    /// `isOnCooldown`: whether the group still has time to run —
    /// Horizon's `getCooldownPercent(group, 0) > 0`, answered by
    /// `on_cooldown_of` without the division.
    pub fn is_on_cooldown(&self, group: &K) -> bool {
        self.on_cooldown_of(self.entries.get(group))
    }

    /// Files one positive-duration entry at the current tick: the
    /// one `put` both `addCooldown` shapes share, so the instance
    /// construction cannot drift between them.
    fn file(&mut self, group: K, duration: i32) {
        let end = self.tick_count.wrapping_add(duration);
        self.entries.put(
            group,
            CooldownInstance {
                start: self.tick_count,
                end,
            },
        );
        // Keep the skip hint at or before every filed end: a
        // sooner-ending entry pulls it earlier; a hint already
        // due (or stale-early from a removal) stays, so the next
        // tick still scans and recomputes it. Filing that leaves
        // a sole entry is the one exact case: that entry is the
        // earliest expiry whether it was just inserted into an
        // empty map or replaced the only entry with a longer
        // duration (which used to leave the old, sooner end as a
        // stale-early hint and cost one whole bucket scan at
        // that tick for nothing), so the hint is its end,
        // replacing any stale hint, and no tick before that end
        // scans the table at all. The skip condition in `tick`
        // is the exact complement of its expiry condition, wrap
        // included, so this only ever skips sweeps that would
        // have removed nothing.
        if self.entries.len() == 1 {
            self.next_expiry = Some(end);
        } else if let Some(next) = self.next_expiry {
            if next.wrapping_sub(self.tick_count) > duration {
                self.next_expiry = Some(end);
            }
        }
    }

    /// `addCooldown`. A non-positive duration is no cooldown: vanilla
    /// only files (and announces) a positive one, so an already-expired
    /// entry is never inserted and a live entry is never disturbed.
    pub fn add<O: Observer<K>>(
        &mut self,
        group: K,
        duration: i32,
        observer: &mut O,
    ) -> Result<(), O::Error> {
        if duration <= 0 {
            return Ok(());
        }
        // The map keeps one copy and `started` receives the other:
        // vanilla hands the callback the very `Identifier` it filed,
        // but the observer here takes the group by value.
        self.file(group.clone(), duration);
        observer.started(self, group, duration)
    }

    /// `removeCooldown`: `onCooldownEnded` fires only when the map
    /// actually held the group; the return says whether it did.
    pub fn remove<O: Observer<K>>(
        &mut self,
        group: K,
        observer: &mut O,
    ) -> Result<bool, O::Error> {
        if self.entries.remove(&group).is_none() {
            return Ok(false);
        }
        observer.ended(self, group)?;
        Ok(true)
    }

    /// `ItemCooldowns.tick`: the counter, then every entry that has run
    /// out, removed through the iterator so `onCooldownEnded` fires in
    /// Java bucket order. Expiry compares wrapping differences, so an
    /// entry spanning the `i32` tick wrap ends on time instead of
    /// being kept (nearly) forever by an absolute comparison.
    pub fn tick<O: Observer<K>>(&mut self, observer: &mut O) -> Result<(), TickError<O::Error>> {
        self.tick_count = self.tick_count.wrapping_add(1);
        // Nothing filed, or the earliest known end is still
        // ahead: no entry can have run out, so the cursor's
        // bucket scan (which walks the whole allocated table
        // even when it holds one far-from-due entry, every
        // player tick) is skipped. The counter still advances,
        // so timing is exactly the scanned tick's.
        if self.entries.is_empty() {
            self.next_expiry = None;
            return Ok(());
        }
        if let Some(next) = self.next_expiry {
            if next.wrapping_sub(self.tick_count) > 0 {
                return Ok(());
            }
        }
        let mut cursor = self.entries.cursor();
        let mut earliest: Option<(i32, i32)> = None;
        let mut fired = false;
        let mut ran_out = false;
        while cursor.has_next() {
            // No `unwrap`: an `ended` observer receives `&mut self`
            // and may structurally modify the map, which the cursor
            // reports as Java's concurrent modification; a cursor
            // that simply runs out ends the sweep instead of
            // panicking on a contract only this loop upheld. Any
            // failure leaves the hint unknown: the sweep stopped
            // part-way, so no earliest end was established.
            let entry = match self.entries.next_entry(&mut cursor) {
                Ok(entry) => entry,
                Err(error) => {
                    self.next_expiry = None;
                    return Err(TickError::Iterator(error));
                }
            };
            let Some((key, instance)) = entry else {
                ran_out = true;
                break;
            };
            let ticks_left = instance.end.wrapping_sub(self.tick_count);
            if ticks_left <= 0 {
                let key = key.clone();
                if let Err(error) = self.entries.remove_current(&mut cursor) {
                    self.next_expiry = None;
                    return Err(TickError::Iterator(error));
                }
                fired = true;
                if let Err(error) = observer.ended(self, key) {
                    self.next_expiry = None;
                    return Err(TickError::Observer(error));
                }
            } else if earliest.is_none_or(|(_, soonest)| ticks_left < soonest) {
                earliest = Some((instance.end, ticks_left));
            }
        }
        // A fired callback may have filed, replaced or removed
        // entries this sweep never visited, so its earliest end
        // is not established: the next tick scans once and
        // recomputes. With no callback nothing could mutate
        // mid-sweep, and the tracked earliest is exact.
        self.next_expiry = if fired || ran_out {
            None
        } else {
            earliest.map(|(end, _)| end)
        };
        Ok(())
    }

    /// Plain `addCooldown`, no callbacks (the Bedrock production path:
    /// `horizon_items::cooldowns::Cooldowns::add` files its `GroupKey`
    /// here). It files directly instead of routing through `add`:
    /// that cloned the group for the map only to hand the original
    /// to `NoObserver`, which drops it unread — an `Arc` clone and
    /// drop on every production cooldown start for a callback that
    /// does not exist. Vanilla's `put` and `onCooldownStarted` share
    /// the one `Identifier` object; with no observer there is
    /// nothing to share it with, so the group moves into the map
    /// exactly once. The non-positive guard is `add`'s, unchanged.
    pub fn add_plain(&mut self, group: K, duration: i32) {
        if duration > 0 {
            self.file(group, duration);
        }
    }

    /// Plain `removeCooldown`: whether an entry was actually removed.
    pub fn remove_plain(&mut self, group: K) -> bool {
        self.remove(group, &mut NoObserver).unwrap_or(false)
    }

    /// Plain tick: the groups that just ended, in Java bucket order.
    pub fn tick_plain(&mut self) -> Vec<K> {
        let mut ended = EndedGroups::default();
        let _ = self.tick(&mut ended);
        ended.0
    }
}

/// Bedrock group keys are resolved group-id strings; these lookups take
/// `&str` so callers need not allocate an `Arc<str>` to query or remove.
impl ItemCooldowns<Arc<str>> {
    pub fn percent_str(&self, group: &str, partial_tick: f32) -> f32 {
        self.percent_of(
            // `get_str` carries String.compareTo order, so an
            // equal-hash tree bin descends instead of scanning both
            // subtrees (the plain `get_with` probe shape).
            self.entries.get_str(group),
            partial_tick,
        )
    }

    pub fn is_on_cooldown_str(&self, group: &str) -> bool {
        self.on_cooldown_of(self.entries.get_str(group))
    }

    /// Plain `removeCooldown` by group id: whether an entry was removed.
    pub fn remove_str(&mut self, group: &str) -> bool {
        self.entries.remove_str(group).is_some()
    }
}

#[derive(Clone, Debug)]
pub struct UseCooldown<K> {
    pub seconds: f32,
    pub group: Option<K>,
}

impl<K: PartialEq> PartialEq for UseCooldown<K> {
    fn eq(&self, other: &Self) -> bool {
        let bits = |v: f32| if v.is_nan() { 0x7fc00000 } else { v.to_bits() };
        bits(self.seconds) == bits(other.seconds) && self.group == other.group
    }
}

// The equality above is total (every NaN payload is the one value,
// `-0.0` stays distinct from `0.0` — Java record `equals`), so it is
// `Eq`, and `Hash` is the matching record `hashCode`: the same
// canonical NaN bits `eq` compares, never the raw payload, so values
// `eq` calls one cannot split across hash buckets. This is the one
// owner of that canonicalisation; downstream component types delegate
// to it instead of restating the bit pattern.
impl<K: Eq> Eq for UseCooldown<K> {}

impl<K: std::hash::Hash> std::hash::Hash for UseCooldown<K> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        let bits = if self.seconds.is_nan() {
            0x7fc00000
        } else {
            self.seconds.to_bits()
        };
        bits.hash(state);
        self.group.hash(state);
    }
}

impl<K> UseCooldown<K> {
    /// `UseCooldown.ticks`: the seconds in ticks, truncated. A corrupt
    /// duration (NaN, infinite, zero or negative seconds, as a
    /// malformed component can carry) is no cooldown, never the raw
    /// cast: `+inf` used to become an `i32::MAX`-tick cooldown and a
    /// negative one an already-expired entry. A finite duration so
    /// large its ticks do not fit `i32` is the same corruption
    /// through the back door — the saturating cast filed it as that
    /// same `i32::MAX`-tick cooldown — so it is no cooldown too.
    /// Identical for every finite positive duration whose ticks fit,
    /// truncation included.
    pub fn ticks(&self) -> i32 {
        let ticks = self.seconds * 20.0;
        // `2^31` exactly: `i32::MAX as f32` rounds up to it, and a
        // product at or past it has no `i32` truncation.
        if self.seconds.is_finite() && self.seconds > 0.0 && ticks < 2_147_483_648.0 {
            ticks as i32
        } else {
            0
        }
    }
}

/// The registered item identifier is fetched even when the component has a group.
pub fn group<K: Clone>(
    component: Option<&UseCooldown<K>>,
    item_identifier: impl FnOnce() -> K,
) -> K {
    let item = item_identifier();
    component.and_then(|c| c.group.clone()).unwrap_or(item)
}

/// The player query is a class test; retrieving its cooldown manager is virtual.
pub trait CooldownUser {
    type Error;
    type Stack;
    type Manager;
    fn is_player(&self) -> bool;
    fn cooldowns(&mut self) -> Result<Self::Manager, Self::Error>;
    fn add_cooldown(
        &mut self,
        manager: Self::Manager,
        stack: Self::Stack,
        ticks: i32,
    ) -> Result<(), Self::Error>;
}

impl<K> UseCooldown<K> {
    pub fn apply<W: CooldownUser>(&self, user: &mut W, stack: W::Stack) -> Result<(), W::Error> {
        if user.is_player() {
            let manager = user.cooldowns()?;
            user.add_cooldown(manager, stack, self.ticks())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[derive(Default)]
    struct Recording {
        events: Vec<(&'static str, String, i32)>,
    }

    impl Observer<String> for Recording {
        type Error = Infallible;

        fn started(
            &mut self,
            _cooldowns: &mut ItemCooldowns<String>,
            group: String,
            duration: i32,
        ) -> Result<(), Self::Error> {
            self.events.push(("started", group, duration));
            Ok(())
        }

        fn ended(
            &mut self,
            _cooldowns: &mut ItemCooldowns<String>,
            group: String,
        ) -> Result<(), Self::Error> {
            self.events.push(("ended", group, 0));
            Ok(())
        }
    }

    #[test]
    fn percent_falls_from_one_to_zero_and_tick_ends_the_entry() {
        let mut cooldowns = ItemCooldowns::<Arc<str>>::default();
        cooldowns.add_plain(Arc::from("minecraft:ender_pearl"), 20);
        assert!(cooldowns.is_on_cooldown_str("minecraft:ender_pearl"));
        assert_eq!(cooldowns.percent_str("minecraft:ender_pearl", 0.0), 1.0);
        for _ in 0..10 {
            assert!(cooldowns.tick_plain().is_empty());
        }
        assert_eq!(cooldowns.percent_str("minecraft:ender_pearl", 0.0), 0.5);
        assert_eq!(cooldowns.percent_str("minecraft:ender_pearl", 0.5), 0.475);
        // A corrupt partial tick stays in range.
        assert_eq!(
            cooldowns.percent_str("minecraft:ender_pearl", f32::NAN),
            0.5
        );
        assert_eq!(
            cooldowns.percent_str("minecraft:ender_pearl", f32::INFINITY),
            0.45
        );
        for _ in 0..9 {
            assert!(cooldowns.tick_plain().is_empty());
        }
        assert_eq!(
            cooldowns.tick_plain(),
            [Arc::<str>::from("minecraft:ender_pearl")]
        );
        assert!(!cooldowns.is_on_cooldown_str("minecraft:ender_pearl"));
        assert!(cooldowns.is_empty());
    }

    #[test]
    fn an_entry_spanning_the_tick_wrap_still_counts_down_and_ends() {
        let mut cooldowns = ItemCooldowns::<Arc<str>>::with_tick_count(i32::MAX - 5);
        cooldowns.add_plain(Arc::from("minecraft:ender_pearl"), 20);
        assert_eq!(cooldowns.percent_str("minecraft:ender_pearl", 0.0), 1.0);
        assert_eq!(
            cooldowns.remaining().next().map(|(_, ticks)| ticks),
            Some(20)
        );
        for _ in 0..10 {
            assert!(cooldowns.tick_plain().is_empty());
        }
        assert_eq!(cooldowns.percent_str("minecraft:ender_pearl", 0.0), 0.5);
        for _ in 0..9 {
            assert!(cooldowns.tick_plain().is_empty());
        }
        assert_eq!(
            cooldowns.tick_plain(),
            [Arc::<str>::from("minecraft:ender_pearl")]
        );
        assert!(cooldowns.is_empty());
    }

    #[test]
    fn non_positive_add_and_absent_remove_fire_no_callbacks() {
        let mut cooldowns = ItemCooldowns::<String>::default();
        let mut recording = Recording::default();
        cooldowns
            .add("minecraft:shield".to_string(), 100, &mut recording)
            .unwrap();
        // A non-positive duration neither replaces the live entry nor
        // announces a start.
        cooldowns
            .add("minecraft:shield".to_string(), 0, &mut recording)
            .unwrap();
        cooldowns
            .add("minecraft:shield".to_string(), -5, &mut recording)
            .unwrap();
        assert_eq!(cooldowns.len(), 1);
        assert_eq!(
            cooldowns.remaining().next().map(|(_, ticks)| ticks),
            Some(100)
        );
        // Removing an absent group fires no ended callback.
        assert!(!cooldowns
            .remove("minecraft:ender_pearl".to_string(), &mut recording)
            .unwrap());
        assert!(cooldowns
            .remove("minecraft:shield".to_string(), &mut recording)
            .unwrap());
        assert_eq!(
            recording.events,
            [
                ("started", "minecraft:shield".to_string(), 100),
                ("ended", "minecraft:shield".to_string(), 0),
            ]
        );
    }

    /// An `ended` observer whose callback fails (the packet-send
    /// failure shape): the expiry sweep stops part-way.
    struct FailingEnded;

    impl Observer<String> for FailingEnded {
        type Error = ();

        fn started(
            &mut self,
            _cooldowns: &mut ItemCooldowns<String>,
            _group: String,
            _duration: i32,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        fn ended(
            &mut self,
            _cooldowns: &mut ItemCooldowns<String>,
            _group: String,
        ) -> Result<(), Self::Error> {
            Err(())
        }
    }

    #[test]
    fn remaining_never_reports_an_expired_entry_left_by_a_failed_tick() {
        let mut cooldowns = ItemCooldowns::<String>::default();
        cooldowns.add_plain("minecraft:shield".to_string(), 20);
        cooldowns.add_plain("minecraft:ender_pearl".to_string(), 1);
        cooldowns.add_plain("minecraft:chorus_fruit".to_string(), 1);
        // The tick reaches both 1-tick entries' end tick, removes
        // the first in bucket order, then the observer error stops
        // the sweep with the second expired entry still filed.
        assert!(matches!(
            cooldowns.tick(&mut FailingEnded),
            Err(TickError::Observer(()))
        ));
        assert_eq!(cooldowns.len(), 2);
        assert!(!cooldowns.is_on_cooldown(&"minecraft:ender_pearl".to_string()));
        assert!(!cooldowns.is_on_cooldown(&"minecraft:chorus_fruit".to_string()));
        // Only the live shield entry is still cooling down; the
        // expired leftover is not reported with 0 ticks left.
        let remaining: Vec<(&str, i32)> = cooldowns
            .remaining()
            .map(|(group, ticks)| (group.as_str(), ticks))
            .collect();
        assert_eq!(remaining, [("minecraft:shield", 19)]);
        // The next tick still removes the leftover and says so.
        let ended = cooldowns.tick_plain();
        assert_eq!(ended.len(), 1);
        assert!(matches!(
            ended[0].as_str(),
            "minecraft:ender_pearl" | "minecraft:chorus_fruit"
        ));
        assert_eq!(cooldowns.len(), 1);
    }

    #[test]
    fn remaining_never_exceeds_the_cooldowns_own_duration() {
        let mut cooldowns = ItemCooldowns::<Arc<str>>::with_tick_count(100);
        cooldowns.add_plain(Arc::from("minecraft:ender_pearl"), 20);
        // The counter sits before the entry's start tick: percent
        // clamps to a full cooldown, so remaining must report the
        // whole 20 ticks, not the 30 from here to the end tick.
        cooldowns.tick_count = 90;
        assert_eq!(cooldowns.percent_str("minecraft:ender_pearl", 0.0), 1.0);
        assert!(cooldowns.is_on_cooldown_str("minecraft:ender_pearl"));
        assert_eq!(
            cooldowns.remaining().next().map(|(_, ticks)| ticks),
            Some(20)
        );
        // Back inside the entry's window the count is exact again.
        cooldowns.tick_count = 110;
        assert_eq!(
            cooldowns.remaining().next().map(|(_, ticks)| ticks),
            Some(10)
        );
    }

    #[test]
    fn corrupt_seconds_are_no_cooldown_and_group_fetches_the_item() {
        for seconds in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0] {
            assert_eq!(
                UseCooldown::<String> {
                    seconds,
                    group: None
                }
                .ticks(),
                0
            );
        }
        assert_eq!(
            UseCooldown::<String> {
                seconds: 0.5,
                group: None
            }
            .ticks(),
            10
        );
        // A finite duration whose ticks overflow `i32` must not
        // saturate into an `i32::MAX`-tick cooldown either.
        for seconds in [200_000_000.0, 1.0e30, f32::MAX] {
            assert_eq!(
                UseCooldown::<String> {
                    seconds,
                    group: None
                }
                .ticks(),
                0,
                "{seconds}"
            );
        }
        // A large duration whose ticks still fit converts exactly.
        assert_eq!(
            UseCooldown::<String> {
                seconds: 100_000_000.0,
                group: None
            }
            .ticks(),
            2_000_000_000
        );

        let fetched = Cell::new(0);
        let component = UseCooldown {
            seconds: 1.0,
            group: Some("minecraft:pearls".to_string()),
        };
        assert_eq!(
            group(Some(&component), || {
                fetched.set(fetched.get() + 1);
                "minecraft:ender_pearl".to_string()
            }),
            "minecraft:pearls"
        );
        assert_eq!(fetched.get(), 1);
        assert_eq!(
            group::<String>(None, || "minecraft:ender_pearl".to_string()),
            "minecraft:ender_pearl"
        );
    }

    #[test]
    fn use_cooldown_equality_and_hash_agree_on_nan_and_signed_zero() {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let hash = |c: &UseCooldown<String>| {
            let mut h = DefaultHasher::new();
            c.hash(&mut h);
            h.finish()
        };
        let nan_a = UseCooldown {
            seconds: f32::from_bits(0x7fc00001),
            group: None,
        };
        let nan_b = UseCooldown {
            seconds: f32::from_bits(0xffc12345),
            group: None,
        };
        assert_eq!(nan_a, nan_b);
        assert_eq!(hash(&nan_a), hash(&nan_b));
        let neg_zero = UseCooldown::<String> {
            seconds: -0.0,
            group: None,
        };
        let zero = UseCooldown::<String> {
            seconds: 0.0,
            group: None,
        };
        assert_ne!(neg_zero, zero);
        // One hash bucket per value `eq` sees: a set holds one NaN.
        let mut set = std::collections::HashSet::new();
        set.insert(nan_a);
        assert!(set.contains(&nan_b));
        assert_eq!(set.len(), 1);
    }

    /// An `ended` observer that structurally modifies the map
    /// mid-sweep (files a new group), as a Java `onCooldownEnded`
    /// override mutating the `HashMap` would.
    struct MutatingEnded;

    impl Observer<String> for MutatingEnded {
        type Error = Infallible;

        fn started(
            &mut self,
            _cooldowns: &mut ItemCooldowns<String>,
            _group: String,
            _duration: i32,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        fn ended(
            &mut self,
            cooldowns: &mut ItemCooldowns<String>,
            _group: String,
        ) -> Result<(), Self::Error> {
            cooldowns.add_plain("minecraft:goat_horn".to_string(), 20);
            Ok(())
        }
    }

    #[test]
    fn a_mutating_ended_observer_fails_the_sweep_like_java() {
        let mut cooldowns = ItemCooldowns::<String>::default();
        cooldowns.add_plain("minecraft:ender_pearl".to_string(), 1);
        cooldowns.add_plain("minecraft:chorus_fruit".to_string(), 1);
        // The first expiry's callback files a new group; reaching
        // for the next entry then reports Java's concurrent
        // modification instead of panicking or silently skipping,
        // and the unvisited expired entry stays filed for the
        // next tick.
        assert!(matches!(
            cooldowns.tick(&mut MutatingEnded),
            Err(TickError::Iterator(CursorError::ConcurrentModification))
        ));
        assert_eq!(cooldowns.tick_count, 1);
        assert_eq!(cooldowns.len(), 2);
        assert!(cooldowns.is_on_cooldown(&"minecraft:goat_horn".to_string()));
        let ended = cooldowns.tick_plain();
        assert_eq!(ended.len(), 1);
        assert!(matches!(
            ended[0].as_str(),
            "minecraft:ender_pearl" | "minecraft:chorus_fruit"
        ));
    }

    /// A group key that counts its own clones, so the plain
    /// production path's no-clone filing is pinned, not assumed.
    #[derive(Debug)]
    struct CountedKey {
        name: &'static str,
        clones: std::rc::Rc<Cell<usize>>,
    }

    impl Clone for CountedKey {
        fn clone(&self) -> Self {
            self.clones.set(self.clones.get() + 1);
            Self {
                name: self.name,
                clones: std::rc::Rc::clone(&self.clones),
            }
        }
    }

    impl PartialEq for CountedKey {
        fn eq(&self, other: &Self) -> bool {
            self.name == other.name
        }
    }

    impl Eq for CountedKey {}

    impl JavaKey for CountedKey {
        fn java_hash(&self) -> i32 {
            horizon_core::java_hash_map::java_string_hash(self.name)
        }

        fn comparable_compare(&self, other: &Self) -> Option<std::cmp::Ordering> {
            Some(self.name.cmp(other.name))
        }

        fn tie_break(&self, other: &Self) -> std::cmp::Ordering {
            self.name
                .cmp(other.name)
                .then(std::cmp::Ordering::Less)
        }
    }

    #[test]
    fn the_boolean_gate_agrees_with_percent_at_every_tick_state() {
        let group: Arc<str> = Arc::from("minecraft:ender_pearl");
        let mut cooldowns = ItemCooldowns::<Arc<str>>::with_tick_count(100);
        // Absent: both read finished, corrupt partial tick included.
        assert!(!cooldowns.is_on_cooldown(&group));
        assert!(!cooldowns.is_on_cooldown_str("minecraft:ender_pearl"));
        assert_eq!(
            cooldowns.percent_str("minecraft:ender_pearl", f32::NAN),
            0.0
        );

        cooldowns.add_plain(Arc::clone(&group), 20);
        // Before the start tick, inside the window, on the end tick
        // (filed but not yet swept) and past it: the integer gate
        // and Horizon's percent definition never disagree.
        for tick_count in [90, 99, 100, 110, 119, 120, 121, 1_000] {
            cooldowns.tick_count = tick_count;
            let expected = cooldowns.percent(&group, 0.0) > 0.0;
            assert_eq!(cooldowns.is_on_cooldown(&group), expected, "{tick_count}");
            assert_eq!(
                cooldowns.is_on_cooldown_str("minecraft:ender_pearl"),
                expected,
                "{tick_count}"
            );
        }
        assert_eq!(cooldowns.len(), 1);

        // Across the i32 wrap, checked at every tick of the countdown.
        let mut wrapping = ItemCooldowns::<Arc<str>>::with_tick_count(i32::MAX - 5);
        wrapping.add_plain(Arc::clone(&group), 20);
        for _ in 0..25 {
            assert_eq!(
                wrapping.is_on_cooldown(&group),
                wrapping.percent(&group, 0.0) > 0.0
            );
            wrapping.tick_plain();
        }
        assert!(wrapping.is_empty());

        // The longest fileable cooldown on its last tick: the
        // percent is the smallest positive ratio this owner can
        // produce, and the gate still reads it as cooling down.
        let mut longest = ItemCooldowns::<Arc<str>>::default();
        longest.add_plain(Arc::clone(&group), i32::MAX);
        longest.tick_count = i32::MAX - 1;
        assert!(longest.percent(&group, 0.0) > 0.0);
        assert!(longest.is_on_cooldown(&group));
        longest.tick_count = i32::MAX;
        assert_eq!(longest.percent(&group, 0.0), 0.0);
        assert!(!longest.is_on_cooldown(&group));
    }

    #[test]
    fn plain_add_files_the_group_without_cloning_it() {
        let clones = std::rc::Rc::new(Cell::new(0));
        let key = |name| CountedKey {
            name,
            clones: std::rc::Rc::clone(&clones),
        };
        let mut cooldowns = ItemCooldowns::<CountedKey>::default();
        // The production shape: the group moves into the map once,
        // with no clone spent on a callback that does not exist.
        cooldowns.add_plain(key("minecraft:ender_pearl"), 20);
        assert_eq!(clones.get(), 0);
        assert!(cooldowns.is_on_cooldown(&key("minecraft:ender_pearl")));
        // Replacing the live entry is still clone-free, and a
        // non-positive duration still files (and clones) nothing.
        cooldowns.add_plain(key("minecraft:ender_pearl"), 10);
        cooldowns.add_plain(key("minecraft:shield"), 0);
        assert_eq!(clones.get(), 0);
        assert_eq!(cooldowns.len(), 1);
        assert_eq!(
            cooldowns.remaining().next().map(|(_, ticks)| ticks),
            Some(10)
        );
    }

    #[test]
    fn tick_skips_until_the_earliest_expiry_and_still_ends_on_time() {
        // Empty ticks still advance the counter, wrap included,
        // and a cooldown filed after them runs its full duration.
        let mut empty = ItemCooldowns::<Arc<str>>::with_tick_count(i32::MAX);
        assert!(empty.tick_plain().is_empty());
        assert_eq!(empty.tick_count, i32::MIN);
        empty.add_plain(Arc::from("minecraft:ender_pearl"), 1);
        assert_eq!(
            empty.tick_plain(),
            [Arc::<str>::from("minecraft:ender_pearl")]
        );

        let mut cooldowns = ItemCooldowns::<Arc<str>>::default();
        cooldowns.add_plain(Arc::from("minecraft:shield"), 100);
        cooldowns.add_plain(Arc::from("minecraft:ender_pearl"), 20);
        // Skipped ticks end nothing early; the pearl ends exactly
        // on its end tick, not a scan later.
        for _ in 0..19 {
            assert!(cooldowns.tick_plain().is_empty());
        }
        assert_eq!(cooldowns.tick_count, 19);
        assert_eq!(
            cooldowns.remaining().filter(|(_, ticks)| *ticks == 1).count(),
            1
        );
        assert_eq!(
            cooldowns.tick_plain(),
            [Arc::<str>::from("minecraft:ender_pearl")]
        );
        // A sooner-ending entry filed after a scan pulls the
        // earliest expiry earlier and still ends on time.
        assert!(cooldowns.tick_plain().is_empty());
        cooldowns.add_plain(Arc::from("minecraft:chorus_fruit"), 5);
        for _ in 0..4 {
            assert!(cooldowns.tick_plain().is_empty());
        }
        assert_eq!(
            cooldowns.tick_plain(),
            [Arc::<str>::from("minecraft:chorus_fruit")]
        );
        // Removing the earliest entry leaves a stale-early hint:
        // its old end tick ends nothing, and the survivor still
        // ends on its own tick after a counter jump.
        cooldowns.add_plain(Arc::from("minecraft:goat_horn"), 5);
        assert!(cooldowns.tick_plain().is_empty());
        assert!(cooldowns.remove_str("minecraft:goat_horn"));
        for _ in 0..5 {
            assert!(cooldowns.tick_plain().is_empty());
        }
        assert!(cooldowns.is_on_cooldown_str("minecraft:shield"));
        cooldowns.tick_count = 99;
        assert_eq!(
            cooldowns.tick_plain(),
            [Arc::<str>::from("minecraft:shield")]
        );
        assert!(cooldowns.is_empty());

        // Replacing the earliest entry with a longer one leaves
        // the same stale-early hint: nothing ends at the old end
        // tick, both entries end on their real ticks.
        let mut replaced = ItemCooldowns::<Arc<str>>::default();
        replaced.add_plain(Arc::from("minecraft:ender_pearl"), 5);
        replaced.add_plain(Arc::from("minecraft:shield"), 50);
        assert!(replaced.tick_plain().is_empty());
        replaced.add_plain(Arc::from("minecraft:ender_pearl"), 50);
        for _ in 0..48 {
            assert!(replaced.tick_plain().is_empty());
        }
        assert_eq!(replaced.tick_count, 49);
        assert_eq!(
            replaced.tick_plain(),
            [Arc::<str>::from("minecraft:shield")]
        );
        assert_eq!(
            replaced.tick_plain(),
            [Arc::<str>::from("minecraft:ender_pearl")]
        );

        // Across the i32 wrap the hint is a wrapping difference
        // too: skipped ticks cross the wrap, expiry is on time.
        let mut wrapping = ItemCooldowns::<Arc<str>>::with_tick_count(i32::MAX - 5);
        wrapping.add_plain(Arc::from("minecraft:ender_pearl"), 20);
        for _ in 0..19 {
            assert!(wrapping.tick_plain().is_empty());
        }
        assert_eq!(
            wrapping.tick_plain(),
            [Arc::<str>::from("minecraft:ender_pearl")]
        );
    }

    #[test]
    fn filing_into_an_empty_map_establishes_the_expiry_hint() {
        let mut cooldowns = ItemCooldowns::<Arc<str>>::default();
        assert_eq!(cooldowns.next_expiry, None);
        // The sole entry is the exact earliest expiry, so the
        // hint is known before any tick has scanned: the first
        // tick after a cooldown starts already skips the sweep.
        cooldowns.add_plain(Arc::from("minecraft:ender_pearl"), 20);
        assert_eq!(cooldowns.next_expiry, Some(20));
        // A later-ending entry never pushes the hint later; a
        // sooner-ending one pulls it earlier, and still ends
        // exactly on its own end tick.
        cooldowns.add_plain(Arc::from("minecraft:shield"), 100);
        assert_eq!(cooldowns.next_expiry, Some(20));
        cooldowns.add_plain(Arc::from("minecraft:chorus_fruit"), 5);
        assert_eq!(cooldowns.next_expiry, Some(5));
        for _ in 0..4 {
            assert!(cooldowns.tick_plain().is_empty());
        }
        assert_eq!(
            cooldowns.tick_plain(),
            [Arc::<str>::from("minecraft:chorus_fruit")]
        );
        // That sweep fired a callback, so the hint is unknown
        // again; filing into the non-empty map must not invent
        // one (an unvisited entry could end sooner), yet the
        // new entry still ends on time.
        assert_eq!(cooldowns.next_expiry, None);
        cooldowns.add_plain(Arc::from("minecraft:goat_horn"), 1);
        assert_eq!(cooldowns.next_expiry, None);
        assert_eq!(
            cooldowns.tick_plain(),
            [Arc::<str>::from("minecraft:goat_horn")]
        );
        // Emptying the map and filing again re-establishes the
        // exact hint, replacing whatever stale state remained.
        assert!(cooldowns.remove_str("minecraft:ender_pearl"));
        assert!(cooldowns.remove_str("minecraft:shield"));
        assert!(cooldowns.is_empty());
        cooldowns.add_plain(Arc::from("minecraft:ender_pearl"), 7);
        assert_eq!(cooldowns.next_expiry, Some(cooldowns.tick_count + 7));
        for _ in 0..6 {
            assert!(cooldowns.tick_plain().is_empty());
        }
        assert_eq!(
            cooldowns.tick_plain(),
            [Arc::<str>::from("minecraft:ender_pearl")]
        );
        // Across the i32 wrap the established hint is the
        // wrapped end tick itself.
        let mut wrapping = ItemCooldowns::<Arc<str>>::with_tick_count(i32::MAX - 5);
        wrapping.add_plain(Arc::from("minecraft:ender_pearl"), 20);
        assert_eq!(wrapping.next_expiry, Some((i32::MAX - 5).wrapping_add(20)));
    }

    #[test]
    fn replacing_the_sole_entry_reestablishes_the_expiry_hint() {
        let mut cooldowns = ItemCooldowns::<Arc<str>>::default();
        cooldowns.add_plain(Arc::from("minecraft:ender_pearl"), 5);
        assert_eq!(cooldowns.next_expiry, Some(5));
        // Refreshing the only cooldown with a longer duration:
        // the sole entry's new end is the exact earliest expiry,
        // so the hint moves to it instead of staying stale-early
        // at the old end and costing a bucket scan there.
        cooldowns.tick_plain();
        cooldowns.add_plain(Arc::from("minecraft:ender_pearl"), 50);
        assert_eq!(cooldowns.len(), 1);
        assert_eq!(cooldowns.next_expiry, Some(51));
        // Nothing ends at the old end tick; the entry ends
        // exactly on its new one.
        for _ in 0..49 {
            assert!(cooldowns.tick_plain().is_empty());
        }
        assert_eq!(cooldowns.tick_count, 50);
        assert_eq!(
            cooldowns.tick_plain(),
            [Arc::<str>::from("minecraft:ender_pearl")]
        );
        assert!(cooldowns.is_empty());

        // The same across the i32 wrap: the re-established hint
        // is the wrapped new end, and expiry stays on time.
        let mut wrapping = ItemCooldowns::<Arc<str>>::with_tick_count(i32::MAX - 5);
        wrapping.add_plain(Arc::from("minecraft:ender_pearl"), 5);
        wrapping.add_plain(Arc::from("minecraft:ender_pearl"), 20);
        assert_eq!(wrapping.next_expiry, Some((i32::MAX - 5).wrapping_add(20)));
        for _ in 0..19 {
            assert!(wrapping.tick_plain().is_empty());
        }
        assert_eq!(
            wrapping.tick_plain(),
            [Arc::<str>::from("minecraft:ender_pearl")]
        );
    }
}
