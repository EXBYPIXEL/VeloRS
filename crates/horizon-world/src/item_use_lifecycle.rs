//! Living item-use lifecycle ordering over stable item-stack handles.
//!
//! The generic core below is the Horizon `LivingEntity` use lifecycle
//! (`tick`/`updateUsingItem`/`completeUsingItem`/`releaseUsingItem`/
//! `stopUsingItem`) copied first; Bedrock harmonization lives in
//! [`BedrockHeldUse`] at the bottom: the server is authoritative
//! (`is_client` is always false), item identity is the canonical Bedrock
//! item name (aux-encoded forms such as `potion#<aux>` stay distinct),
//! and Horizon's finish-vibration/using-flag pair surfaces as one
//! [`BedrockUseEvent::Stop`] cue for the CompletedUsingItem/pose clear.
//!
//! Wiring status (honest): the generic [`UseState`]/[`UseLifecycleWorld`]
//! surface is used by `inventory_use` (`ActiveStack`, lifecycle impl)
//! and `item_use_start` (`StartUseWorld`, `bedrock_start_use`, called
//! from the server). [`BedrockHeldUse`] has NO production caller yet:
//! the live split timers (`eating`, `bow_draw_tick` in the player)
//! remain the output owners, so it and the free lifecycle functions
//! are `pub(crate)` until an integrator wires a real caller and
//! deletes those duplicates in the same change.
#[derive(Clone, Copy, Debug)]
pub struct UseState<I> {
    pub item: I,
    pub remaining: i32,
    pub has_recent_kinetic_enemies: bool,
}
pub trait UseLifecycleWorld: Sized {
    type Error;
    type Item: Clone + Eq;
    type Hand: Copy;
    type Level: Copy;
    fn empty_item(&self) -> Self::Item;
    fn is_empty(&self, item: Self::Item) -> bool;
    fn same_item_type(&self, a: Self::Item, b: Self::Item) -> bool;
    fn using_item(&mut self, s: &mut UseState<Self::Item>) -> Result<bool, Self::Error>;
    fn used_hand(&mut self, s: &mut UseState<Self::Item>) -> Result<Self::Hand, Self::Error>;
    fn hand_item(
        &mut self,
        s: &mut UseState<Self::Item>,
        hand: Self::Hand,
    ) -> Result<Self::Item, Self::Error>;
    fn set_hand_item(
        &mut self,
        s: &mut UseState<Self::Item>,
        hand: Self::Hand,
        item: Self::Item,
    ) -> Result<(), Self::Error>;
    fn level(&mut self, s: &mut UseState<Self::Item>) -> Result<Self::Level, Self::Error>;
    fn is_client(
        &mut self,
        s: &mut UseState<Self::Item>,
        level: Self::Level,
    ) -> Result<bool, Self::Error>;
    fn remaining_ticks(&mut self, s: &mut UseState<Self::Item>) -> Result<i32, Self::Error>;
    fn item_tick(
        &mut self,
        s: &mut UseState<Self::Item>,
        item: Self::Item,
        level: Self::Level,
        remaining: i32,
    ) -> Result<(), Self::Error>;
    fn use_on_release(
        &mut self,
        s: &mut UseState<Self::Item>,
        item: Self::Item,
    ) -> Result<bool, Self::Error>;
    fn release_item(
        &mut self,
        s: &mut UseState<Self::Item>,
        item: Self::Item,
        level: Self::Level,
        remaining: i32,
    ) -> Result<(), Self::Error>;
    fn finish_item(
        &mut self,
        s: &mut UseState<Self::Item>,
        item: Self::Item,
        level: Self::Level,
    ) -> Result<Self::Item, Self::Error>;
    fn set_using_flag(
        &mut self,
        s: &mut UseState<Self::Item>,
        using: bool,
    ) -> Result<(), Self::Error>;
    fn finish_vibration(
        &mut self,
        s: &mut UseState<Self::Item>,
        item: Self::Item,
    ) -> Result<(), Self::Error>;
    fn update_using_item(
        &mut self,
        s: &mut UseState<Self::Item>,
        item: Self::Item,
    ) -> Result<(), Self::Error> {
        update(self, s, item)
    }
    fn complete_using_item(&mut self, s: &mut UseState<Self::Item>) -> Result<(), Self::Error> {
        complete(self, s)
    }
    fn release_using_item(&mut self, s: &mut UseState<Self::Item>) -> Result<(), Self::Error> {
        release(self, s)
    }
    fn stop_using_item(&mut self, s: &mut UseState<Self::Item>) -> Result<(), Self::Error> {
        stop(self, s)
    }
}
pub(crate) fn tick<W: UseLifecycleWorld>(w: &mut W, s: &mut UseState<W::Item>) -> Result<(), W::Error> {
    if w.using_item(s)? {
        let hand = w.used_hand(s)?;
        let held = w.hand_item(s, hand)?;
        if w.same_item_type(held.clone(), s.item.clone()) {
            // Horizon fetches the used hand's stack once; a second
            // fetch could observe a different stack (or repeat
            // service side effects) between check and update.
            s.item = held;
            w.update_using_item(s, s.item.clone())?;
        } else {
            w.stop_using_item(s)?;
        }
    }
    Ok(())
}
pub(crate) fn update<W: UseLifecycleWorld>(
    w: &mut W,
    s: &mut UseState<W::Item>,
    item: W::Item,
) -> Result<(), W::Error> {
    let level = w.level(s)?;
    let remaining = w.remaining_ticks(s)?;
    w.item_tick(s, item.clone(), level, remaining)?;
    s.remaining = s.remaining.wrapping_sub(1);
    // `<= 0`, not Horizon's `== 0`: a use started at zero/negative
    // remaining (zero or missing item duration) decrements past
    // zero and would otherwise never complete, leaking the use
    // with no Finish/Stop. `use_on_release` items are still
    // excluded below, so a bow held past zero never auto-finishes.
    if s.remaining <= 0 {
        let level = w.level(s)?;
        if !w.is_client(s, level)? && !w.use_on_release(s, item)? {
            w.complete_using_item(s)?;
        }
    }
    Ok(())
}
pub(crate) fn complete<W: UseLifecycleWorld>(
    w: &mut W,
    s: &mut UseState<W::Item>,
) -> Result<(), W::Error> {
    let level = w.level(s)?;
    // Horizon `completeUsingItem` guard is
    // `level.isClientSide || !isUsingItem()`: finishing is
    // server-only and requires an active use. With `&&` a client
    // mid-use would finish (double-consume) and a server with no
    // active use but a stale item differing from the hand would
    // fall into `release_using_item` and fire a release effect.
    if w.is_client(s, level)? || !w.using_item(s)? {
        return Ok(());
    }
    let hand = w.used_hand(s)?;
    let original = s.item.clone();
    if original != w.hand_item(s, hand)? {
        w.release_using_item(s)?;
        return Ok(());
    }
    if !w.is_empty(s.item.clone()) && w.using_item(s)? {
        let item = s.item.clone();
        let level = w.level(s)?;
        let result = w.finish_item(s, item, level)?;
        if result != s.item {
            w.set_hand_item(s, hand, result)?;
        }
        w.stop_using_item(s)?;
    }
    Ok(())
}
pub(crate) fn release<W: UseLifecycleWorld>(w: &mut W, s: &mut UseState<W::Item>) -> Result<(), W::Error> {
    let hand = w.used_hand(s)?;
    let held = w.hand_item(s, hand)?;
    if !w.is_empty(s.item.clone()) && w.same_item_type(held.clone(), s.item.clone()) {
        s.item = held;
        let item = s.item.clone();
        let level = w.level(s)?;
        let remaining = w.remaining_ticks(s)?;
        w.release_item(s, item, level, remaining)?;
        if w.use_on_release(s, s.item.clone())? {
            // Horizon calls `updateUsingItem(useItem)` directly here,
            // not the per-tick hand re-check: the release effect may
            // have emptied or swapped the hand (a thrown trident
            // leaves it), and the released item still gets its final
            // onUseTick and remaining decrement. Routing through
            // `tick` re-fetched the hand, skipped that tick on a
            // mismatch (or ticked the swapped-in stack), and stopped
            // twice.
            w.update_using_item(s, s.item.clone())?;
        }
    }
    w.stop_using_item(s)
}
pub(crate) fn stop<W: UseLifecycleWorld>(w: &mut W, s: &mut UseState<W::Item>) -> Result<(), W::Error> {
    let level = w.level(s)?;
    if !w.is_client(s, level)? {
        let using = w.using_item(s)?;
        s.has_recent_kinetic_enemies = false;
        w.set_using_flag(s, false)?;
        if using {
            w.finish_vibration(s, s.item.clone())?;
        }
    }
    s.item = w.empty_item();
    s.remaining = 0;
    Ok(())
}

/// One output of the Bedrock held-use lifecycle, in Horizon dispatch order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BedrockUseEvent {
    /// `onUseTick` for this tick; `remaining` is the count before decrement.
    Tick { remaining: i32 },
    /// Duration elapsed: apply the item's finish effect (eat/drink/...).
    Finish,
    /// Released early: apply the release effect (bow/trident/...) with the
    /// ticks still remaining. Only emitted for `use_on_release` items;
    /// releasing food/drink emits just [`BedrockUseEvent::Stop`].
    Release { remaining: i32 },
    /// Use ended (finish, release, held-item swap or explicit stop):
    /// clear the using pose / send CompletedUsingItem exactly once.
    Stop,
}

/// Bedrock held-use state driven through the copied Horizon lifecycle.
///
/// NOT YET WIRED (no production caller; see module docs): intended to
/// replace the split local timers (absolute eat finish tick,
/// bow draw start tick) once an integrator connects it: `start` with
/// the vanilla duration (food/drink
/// 32, bow 72000), then `tick` once per server tick with the currently
/// held item name, `release` on the Bedrock release transaction, and
/// `stop` on interrupt (slot change, death, sleep, shield raise).
/// `use_on_release` is Horizon's `useOnRelease` (bow/trident/crossbow):
/// such items never auto-complete at zero and tick once more on release.
#[derive(Clone, Debug, Default)]
pub(crate) struct BedrockHeldUse {
    state: Option<UseState<String>>,
    use_on_release: bool,
}
impl BedrockHeldUse {
    /// Horizon's `startUsingItem` gate: an empty held stack or an
    /// already-active use starts nothing and leaves the live use (item,
    /// remaining ticks and release mode) untouched, so the previous
    /// use can never lose its [`BedrockUseEvent::Stop`] cue to a silent
    /// overwrite. Callers interrupting a use (shield raise, slot
    /// change) `stop`/`release` first, then start. Returns whether a
    /// use actually started, so the caller broadcasts the using pose
    /// only then.
    pub(crate) fn start(&mut self, item: &str, duration_ticks: i32, use_on_release: bool) -> bool {
        if bedrock_item_is_empty(item) || self.state.is_some() {
            return false;
        }
        self.state = Some(UseState {
            item: item.to_string(),
            remaining: duration_ticks.max(1),
            has_recent_kinetic_enemies: false,
        });
        self.use_on_release = use_on_release;
        true
    }
    pub(crate) fn is_using(&self) -> bool {
        self.state.is_some()
    }
    pub(crate) fn item(&self) -> Option<&str> {
        self.state.as_ref().map(|s| s.item.as_str())
    }
    pub(crate) fn remaining(&self) -> i32 {
        self.state.as_ref().map_or(0, |s| s.remaining)
    }
    /// Advance one tick. `held` is the item now in the used hand; a
    /// different (or empty) held item stops the use without finishing,
    /// exactly like Horizon's `tick` same-type check.
    pub(crate) fn tick(&mut self, held: Option<&str>) -> Vec<BedrockUseEvent> {
        self.drive(held, tick)
    }
    /// Bedrock release transaction: fire the release effect if the same
    /// `use_on_release` item is still held, then stop. Releasing after
    /// a swap, or releasing a finish-on-zero item, only stops.
    pub(crate) fn release(&mut self, held: Option<&str>) -> Vec<BedrockUseEvent> {
        self.drive(held, release)
    }
    /// Interrupt without finish/release effects.
    pub(crate) fn stop(&mut self) -> Vec<BedrockUseEvent> {
        let held = self.item().map(str::to_string);
        self.drive(held.as_deref(), stop)
    }
    fn drive(
        &mut self,
        held: Option<&str>,
        op: fn(&mut BedrockUseWorld, &mut UseState<String>) -> Result<(), ()>,
    ) -> Vec<BedrockUseEvent> {
        let Some(mut state) = self.state.take() else {
            return Vec::new();
        };
        let mut world = BedrockUseWorld {
            held: held.unwrap_or_default().to_string(),
            using: true,
            use_on_release: self.use_on_release,
            events: Vec::new(),
        };
        let _ = op(&mut world, &mut state);
        // A `use_on_release` use held past its duration would count
        // below zero (Horizon's raw field does); clamp at the
        // Bedrock boundary so Tick/Release never report negative
        // remaining (a caller deriving bow charge from it would
        // overcharge past full draw).
        state.remaining = state.remaining.max(0);
        // `stop` empties the state item; anything else keeps the use live.
        self.state = (!state.item.is_empty()).then_some(state);
        world.events
    }
}
/// Horizon's `ItemStack.isEmpty` at the Bedrock boundary: an empty
/// slot surfaces either as no name or as the air item, and neither
/// may start or sustain a use. Item identities here are not always
/// namespaced (aux-encoded forms such as `potion#<aux>` stay
/// distinct), so the bare `air` spelling and an aux with no name at
/// all (`#<aux>`) are empty too; matching is exact on the name
/// before `#`, so another namespace's `air` item stays a real item.
fn bedrock_item_is_empty(item: &str) -> bool {
    let base = item.split('#').next().unwrap_or_default();
    matches!(base, "" | "air" | "minecraft:air")
}
struct BedrockUseWorld {
    held: String,
    using: bool,
    use_on_release: bool,
    events: Vec<BedrockUseEvent>,
}
impl UseLifecycleWorld for BedrockUseWorld {
    type Error = ();
    type Item = String;
    type Hand = ();
    type Level = ();
    fn empty_item(&self) -> String {
        String::new()
    }
    fn is_empty(&self, item: String) -> bool {
        bedrock_item_is_empty(&item)
    }
    fn same_item_type(&self, a: String, b: String) -> bool {
        a == b
    }
    fn using_item(&mut self, _: &mut UseState<String>) -> Result<bool, ()> {
        Ok(self.using)
    }
    fn used_hand(&mut self, _: &mut UseState<String>) -> Result<(), ()> {
        Ok(())
    }
    fn hand_item(&mut self, _: &mut UseState<String>, _: ()) -> Result<String, ()> {
        Ok(self.held.clone())
    }
    fn set_hand_item(&mut self, _: &mut UseState<String>, _: (), _: String) -> Result<(), ()> {
        // The caller applies consumption from the Finish event itself.
        Ok(())
    }
    fn level(&mut self, _: &mut UseState<String>) -> Result<(), ()> {
        Ok(())
    }
    fn is_client(&mut self, _: &mut UseState<String>, _: ()) -> Result<bool, ()> {
        Ok(false) // Bedrock server is authoritative.
    }
    fn remaining_ticks(&mut self, s: &mut UseState<String>) -> Result<i32, ()> {
        Ok(s.remaining)
    }
    fn item_tick(
        &mut self,
        _: &mut UseState<String>,
        _: String,
        _: (),
        remaining: i32,
    ) -> Result<(), ()> {
        self.events.push(BedrockUseEvent::Tick { remaining });
        Ok(())
    }
    fn use_on_release(&mut self, _: &mut UseState<String>, _: String) -> Result<bool, ()> {
        Ok(self.use_on_release)
    }
    fn release_item(
        &mut self,
        _: &mut UseState<String>,
        _: String,
        _: (),
        remaining: i32,
    ) -> Result<(), ()> {
        // Horizon's generic release calls `releaseUsing` for every
        // item (a no-op for food/drink in vanilla); the Bedrock event
        // must not invite a caller to apply a bow/trident release
        // effect to an interrupted eat.
        if self.use_on_release {
            self.events.push(BedrockUseEvent::Release { remaining });
        }
        Ok(())
    }
    fn finish_item(
        &mut self,
        _: &mut UseState<String>,
        item: String,
        _: (),
    ) -> Result<String, ()> {
        self.events.push(BedrockUseEvent::Finish);
        Ok(item)
    }
    fn set_using_flag(&mut self, _: &mut UseState<String>, using: bool) -> Result<(), ()> {
        self.using = using;
        Ok(())
    }
    fn finish_vibration(&mut self, _: &mut UseState<String>, _: String) -> Result<(), ()> {
        self.events.push(BedrockUseEvent::Stop);
        Ok(())
    }
}
#[cfg(test)]
mod bedrock_tests {
    use super::{BedrockHeldUse, BedrockUseEvent::*};
    #[test]
    fn eating_counts_down_and_finishes_at_zero() {
        let mut u = BedrockHeldUse::default();
        u.start("minecraft:bread", 3, false);
        assert_eq!(u.tick(Some("minecraft:bread")), [Tick { remaining: 3 }]);
        assert_eq!(u.tick(Some("minecraft:bread")), [Tick { remaining: 2 }]);
        assert!(u.is_using());
        assert_eq!(
            u.tick(Some("minecraft:bread")),
            [Tick { remaining: 1 }, Finish, Stop]
        );
        assert!(!u.is_using());
        assert!(u.tick(Some("minecraft:bread")).is_empty());
    }
    #[test]
    fn held_swap_stops_without_finishing() {
        let mut u = BedrockHeldUse::default();
        u.start("minecraft:bread", 32, false);
        assert_eq!(u.tick(Some("minecraft:stone")), [Stop]);
        assert!(!u.is_using());
        u.start("potion#5", 32, false);
        assert_eq!(u.tick(None), [Stop]);
    }
    #[test]
    fn bow_release_fires_then_ticks_once_then_stops() {
        let mut u = BedrockHeldUse::default();
        u.start("minecraft:bow", 72000, true);
        u.tick(Some("minecraft:bow"));
        u.tick(Some("minecraft:bow"));
        assert_eq!(
            u.release(Some("minecraft:bow")),
            [Release { remaining: 71998 }, Tick { remaining: 71998 }, Stop]
        );
        assert!(!u.is_using());
    }
    #[test]
    fn start_while_using_or_empty_never_clobbers_live_use() {
        let mut u = BedrockHeldUse::default();
        assert!(!u.start("", 32, false));
        assert!(!u.is_using());
        assert!(u.start("minecraft:bread", 3, false));
        assert_eq!(u.tick(Some("minecraft:bread")), [Tick { remaining: 3 }]);
        // A second start (or an empty-hand start) must not silently
        // replace/kill the live use and swallow its Stop cue.
        assert!(!u.start("minecraft:bow", 72000, true));
        assert!(!u.start("", 32, false));
        assert_eq!(u.item(), Some("minecraft:bread"));
        assert_eq!(u.remaining(), 2);
        // The original use still finishes on schedule, Stop exactly once.
        assert_eq!(u.tick(Some("minecraft:bread")), [Tick { remaining: 2 }]);
        assert_eq!(
            u.tick(Some("minecraft:bread")),
            [Tick { remaining: 1 }, Finish, Stop]
        );
        assert!(!u.is_using());
        // After it ends, a fresh start is accepted again.
        assert!(u.start("minecraft:bow", 72000, true));
        assert_eq!(u.item(), Some("minecraft:bow"));
    }
    #[test]
    fn release_after_swap_and_double_stop_are_quiet() {
        let mut u = BedrockHeldUse::default();
        u.start("minecraft:bow", 72000, true);
        assert_eq!(u.release(Some("minecraft:stone")), [Stop]);
        assert!(u.stop().is_empty());
        u.start("minecraft:spyglass", 1200, false);
        assert_eq!(u.stop(), [Stop]);
        assert!(u.release(Some("minecraft:spyglass")).is_empty());
    }
    #[test]
    fn releasing_food_only_stops_no_release_effect() {
        let mut u = BedrockHeldUse::default();
        assert!(u.start("minecraft:bread", 32, false));
        assert_eq!(u.tick(Some("minecraft:bread")), [Tick { remaining: 32 }]);
        assert_eq!(u.release(Some("minecraft:bread")), [Stop]);
        assert!(!u.is_using());
    }
    #[test]
    fn use_on_release_held_past_zero_clamps_remaining() {
        let mut u = BedrockHeldUse::default();
        assert!(u.start("minecraft:bow", 2, true));
        assert_eq!(u.tick(Some("minecraft:bow")), [Tick { remaining: 2 }]);
        assert_eq!(u.tick(Some("minecraft:bow")), [Tick { remaining: 1 }]);
        // At/past zero: no auto-complete, never negative remaining.
        assert_eq!(u.tick(Some("minecraft:bow")), [Tick { remaining: 0 }]);
        assert_eq!(u.tick(Some("minecraft:bow")), [Tick { remaining: 0 }]);
        assert_eq!(u.remaining(), 0);
        assert_eq!(
            u.release(Some("minecraft:bow")),
            [Release { remaining: 0 }, Tick { remaining: 0 }, Stop]
        );
    }
    #[test]
    fn air_empty_slot_never_starts_or_sustains_a_use() {
        let mut u = BedrockHeldUse::default();
        // The canonical Bedrock empty slot is air, not just "".
        assert!(!u.start("minecraft:air", 32, false));
        assert!(!u.start("minecraft:air#0", 32, false));
        // Identities are not always namespaced (`potion#<aux>`), so
        // bare air and an aux with no name are empty slots too, not
        // items that can tick down and finish.
        assert!(!u.start("air", 32, false));
        assert!(!u.start("air#0", 32, false));
        assert!(!u.start("#5", 32, false));
        assert!(!u.is_using());
        assert!(u.tick(Some("minecraft:air")).is_empty());
        assert!(u.tick(Some("air")).is_empty());
        // An air start attempt must not clobber a live use either,
        // and the hand emptying to air stops it without finishing.
        assert!(u.start("minecraft:bread", 32, false));
        assert!(!u.start("minecraft:air", 32, false));
        assert!(!u.start("air", 32, false));
        assert_eq!(u.item(), Some("minecraft:bread"));
        assert_eq!(u.tick(Some("air")), [Stop]);
        assert!(!u.is_using());
        // Exact-name matching: another namespace's `air` is a real
        // item and still starts and ticks.
        assert!(u.start("custom:air", 32, false));
        assert_eq!(u.tick(Some("custom:air")), [Tick { remaining: 32 }]);
        assert_eq!(u.stop(), [Stop]);
    }
}

#[cfg(test)]
mod generic_tests {
    use super::{complete, release, tick, UseLifecycleWorld, UseState};
    #[derive(Default)]
    struct Mock {
        held: String,
        using: bool,
        client: bool,
        use_on_release: bool,
        release_empties_hand: bool,
        hand_fetches: u32,
        events: Vec<&'static str>,
    }
    impl UseLifecycleWorld for Mock {
        type Error = ();
        type Item = String;
        type Hand = ();
        type Level = ();
        fn empty_item(&self) -> String { String::new() }
        fn is_empty(&self, item: String) -> bool { item.is_empty() }
        fn same_item_type(&self, a: String, b: String) -> bool { a == b }
        fn using_item(&mut self, _: &mut UseState<String>) -> Result<bool, ()> { Ok(self.using) }
        fn used_hand(&mut self, _: &mut UseState<String>) -> Result<(), ()> { Ok(()) }
        fn hand_item(&mut self, _: &mut UseState<String>, _: ()) -> Result<String, ()> {
            self.hand_fetches += 1;
            Ok(self.held.clone())
        }
        fn set_hand_item(&mut self, _: &mut UseState<String>, _: (), _: String) -> Result<(), ()> { Ok(()) }
        fn level(&mut self, _: &mut UseState<String>) -> Result<(), ()> { Ok(()) }
        fn is_client(&mut self, _: &mut UseState<String>, _: ()) -> Result<bool, ()> { Ok(self.client) }
        fn remaining_ticks(&mut self, s: &mut UseState<String>) -> Result<i32, ()> { Ok(s.remaining) }
        fn item_tick(&mut self, _: &mut UseState<String>, _: String, _: (), _: i32) -> Result<(), ()> {
            self.events.push("tick");
            Ok(())
        }
        fn use_on_release(&mut self, _: &mut UseState<String>, _: String) -> Result<bool, ()> { Ok(self.use_on_release) }
        fn release_item(&mut self, _: &mut UseState<String>, _: String, _: (), _: i32) -> Result<(), ()> {
            self.events.push("release");
            if self.release_empties_hand {
                self.held.clear();
            }
            Ok(())
        }
        fn finish_item(&mut self, _: &mut UseState<String>, item: String, _: ()) -> Result<String, ()> {
            self.events.push("finish");
            Ok(item)
        }
        fn set_using_flag(&mut self, _: &mut UseState<String>, using: bool) -> Result<(), ()> {
            self.using = using;
            Ok(())
        }
        fn finish_vibration(&mut self, _: &mut UseState<String>, _: String) -> Result<(), ()> {
            self.events.push("stop");
            Ok(())
        }
    }
    fn state(item: &str, remaining: i32) -> UseState<String> {
        UseState { item: item.to_string(), remaining, has_recent_kinetic_enemies: true }
    }
    #[test]
    fn tick_fetches_held_stack_once_then_finishes() {
        let mut w = Mock { held: "bread".into(), using: true, ..Default::default() };
        let mut s = state("bread", 1);
        tick(&mut w, &mut s).unwrap();
        // One fetch in tick + one original-check fetch in complete;
        // the old double-fetch in tick made this 3.
        assert_eq!(w.hand_fetches, 2);
        assert_eq!(w.events, ["tick", "finish", "stop"]);
        assert!(s.item.is_empty() && s.remaining == 0 && !s.has_recent_kinetic_enemies);
        assert!(!w.using);
    }
    #[test]
    fn tick_after_swap_stops_without_tick_or_finish() {
        let mut w = Mock { held: "stone".into(), using: true, ..Default::default() };
        let mut s = state("bread", 10);
        tick(&mut w, &mut s).unwrap();
        assert_eq!(w.hand_fetches, 1);
        assert_eq!(w.events, ["stop"]);
        assert!(s.item.is_empty());
    }
    #[test]
    fn release_ticks_released_item_even_if_release_empties_hand() {
        // Thrown-trident shape: releaseUsing empties the hand, yet
        // Horizon still runs updateUsingItem on the released item.
        let mut w = Mock {
            held: "trident".into(),
            using: true,
            use_on_release: true,
            release_empties_hand: true,
            ..Default::default()
        };
        let mut s = state("trident", 10);
        release(&mut w, &mut s).unwrap();
        assert_eq!(w.events, ["release", "tick", "stop"]);
        // Only the initial same-type fetch; no hand re-fetch on release.
        assert_eq!(w.hand_fetches, 1);
        assert!(s.item.is_empty() && s.remaining == 0 && !w.using);
    }
    #[test]
    fn complete_guard_requires_server_and_active_use() {
        // Client mid-use: finishing is server-only, no finish/stop.
        let mut w = Mock { held: "bread".into(), using: true, client: true, ..Default::default() };
        let mut s = state("bread", 0);
        complete(&mut w, &mut s).unwrap();
        assert!(w.events.is_empty() && w.using && s.item == "bread");
        // Server with no active use and a stale item differing from
        // the hand: must not fall into release/stop.
        let mut w = Mock { held: "stone".into(), using: false, ..Default::default() };
        let mut s = state("bread", 0);
        complete(&mut w, &mut s).unwrap();
        assert!(w.events.is_empty() && w.hand_fetches == 0 && s.item == "bread");
    }
    #[test]
    fn tick_at_or_below_zero_remaining_still_finishes() {
        // A zero/negative starting duration (missing item data) must
        // not leak the use forever: decrementing past zero used to
        // skip the `== 0` completion check, so Finish/Stop never
        // fired and the using pose stuck.
        for remaining in [0, -3] {
            let mut w = Mock { held: "bread".into(), using: true, ..Default::default() };
            let mut s = state("bread", remaining);
            tick(&mut w, &mut s).unwrap();
            assert_eq!(w.events, ["tick", "finish", "stop"], "remaining={remaining}");
            assert!(s.item.is_empty() && s.remaining == 0 && !w.using);
        }
        // `use_on_release` items still never auto-complete at zero.
        let mut w = Mock {
            held: "bow".into(),
            using: true,
            use_on_release: true,
            ..Default::default()
        };
        let mut s = state("bow", 0);
        tick(&mut w, &mut s).unwrap();
        assert_eq!(w.events, ["tick"]);
        assert_eq!(s.item, "bow");
        assert!(w.using);
    }
}
