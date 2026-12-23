//! Begin using a held stack, retaining native callback and flag ordering.
//!
//! Wiring status (honest): the only production entry point is
//! [`bedrock_start_use`], called from the Bedrock server's food,
//! drinkable-potion and ominous-bottle arms. Every live call passes
//! `held_empty = false`, `off_hand = false` and
//! `kinetic_weapon = false`, gates on `player.eating.is_some()`, and
//! consumes only `Some`/`None` plus [`BedrockUseStart::remaining`]
//! (stored as `total_ticks + remaining as u64`, then the caller's
//! own `begin_use` pose broadcast). The generic [`start`] /
//! [`StartUseWorld`] surface and the recorded effect list have no
//! production caller yet, so they are `pub(crate)` until an
//! integrator wires a real caller that maps them onto output.
use crate::item_use_lifecycle::{UseLifecycleWorld, UseState};
pub(crate) trait StartUseWorld: UseLifecycleWorld {
    fn duration(
        &mut self,
        s: &mut UseState<Self::Item>,
        item: Self::Item,
    ) -> Result<i32, Self::Error>;
    fn synchronize_equipment(
        &mut self,
        s: &mut UseState<Self::Item>,
        level: Self::Level,
        hand: Self::Hand,
        item: Self::Item,
    ) -> Result<(), Self::Error>;
    fn is_off_hand(&self, hand: Self::Hand) -> bool;
    fn set_off_hand_flag(
        &mut self,
        s: &mut UseState<Self::Item>,
        off: bool,
    ) -> Result<(), Self::Error>;
    fn start_vibration(
        &mut self,
        s: &mut UseState<Self::Item>,
        item: Self::Item,
    ) -> Result<(), Self::Error>;
    fn has_kinetic_weapon(&self, item: Self::Item) -> bool;
    fn reset_recent_kinetic_enemies(&mut self, s: &mut UseState<Self::Item>);
}
pub(crate) fn start<W: StartUseWorld>(
    w: &mut W,
    s: &mut UseState<W::Item>,
    hand: W::Hand,
) -> Result<(), W::Error> {
    let item = w.hand_item(s, hand)?;
    if w.is_empty(item.clone()) || w.using_item(s)? {
        return Ok(());
    }
    // Capture before resolving the duration, as Horizon does, so the
    // duration callback observes the new active item. But every step
    // after the capture is fallible: on error, restore the previous
    // item/remaining instead of leaving a half-started use (new item
    // with a stale remaining count, or a set using-flag with no valid
    // use behind it) for the lifecycle tick to act on. Equipment
    // synchronization and vibration already performed cannot be
    // undone; the using/off-hand flags can, so restore them
    // best-effort and still propagate the original error. The
    // off-hand bit is independent of the using bit in Horizon
    // (`stopUsingItem` clears only the using bit), so an idle
    // entity can carry a recorded hand: a failed start must give
    // that bit back, not leave the new hand recorded over no use
    // (or erase the recorded hand on a failed main-hand start).
    let previous_item = s.item.clone();
    let previous_remaining = s.remaining;
    s.item = item.clone();
    let mut using_flag_set = false;
    let mut previous_off_hand: Option<bool> = None;
    let result = (|| {
        s.remaining = w.duration(s, item)?;
        // Fetch the level once: `is_client` and equipment
        // synchronization must observe the same level, and a second
        // fetch could repeat service side effects.
        let level = w.level(s)?;
        if !w.is_client(s, level)? {
            w.synchronize_equipment(s, level, hand, s.item.clone())?;
            // Arm the rollback before each flag write: a setter
            // may apply the flag and only then report an error,
            // and arming after `?` would skip restoring a flag
            // that was in fact changed. Restoring an unchanged
            // flag writes back the same value, so this is safe
            // when the write truly did not apply.
            using_flag_set = true;
            w.set_using_flag(s, true)?;
            // Read the recorded hand back through the lifecycle
            // surface before overwriting it, so the rollback below
            // can restore the exact previous bit. Captured only
            // here, after the gate, so a refused start observes no
            // extra callback.
            let used_hand = w.used_hand(s)?;
            let previous = w.is_off_hand(used_hand);
            let off = w.is_off_hand(hand);
            previous_off_hand = Some(previous);
            w.set_off_hand_flag(s, off)?;
            w.start_vibration(s, s.item.clone())?;
            if w.has_kinetic_weapon(s.item.clone()) {
                w.reset_recent_kinetic_enemies(s);
            }
        }
        Ok(())
    })();
    if result.is_err() {
        s.item = previous_item;
        s.remaining = previous_remaining;
        // Reverse write order: off-hand bit first, then using.
        if let Some(previous) = previous_off_hand {
            let _ = w.set_off_hand_flag(s, previous);
        }
        if using_flag_set {
            let _ = w.set_using_flag(s, false);
        }
    }
    result
}

/// Bedrock harmonization of the copied `startUsingItem` ordering.
///
/// The Bedrock server is authoritative, so the level is never a client
/// level. Its stored timed-use state (`player.eating`) supplies
/// `already_using`; the held stack is represented only by emptiness
/// because the server stack is not Horizon's `StackRef`. The duration
/// callback is invoked at exactly Horizon's point: after the
/// empty/already-using gate and after the active item is captured, but
/// before equipment synchronization and the using/off-hand flags.
///
/// Caller-less surface, demoted to `pub(crate)`: no live caller reads
/// the recorded effects or `off_hand`, and none passes a true
/// `held_empty`/`off_hand`/`kinetic_weapon`. Equipment
/// synchronization, the using/off-hand flags, vibration and the
/// kinetic-enemy reset are therefore NOT performed or mapped onto
/// Bedrock output by this module today; the pose/`SetActorData`
/// broadcast is the caller's own `begin_use`, independent of this
/// list. The list only pins Horizon's callback order in tests until
/// an integrator wires a caller that consumes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BedrockStartEffect {
    ResolveDuration,
    SynchronizeEquipment,
    SetUsingFlag(bool),
    SetOffHandFlag(bool),
    StartVibration,
    ResetRecentKineticEnemies,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BedrockUseStart {
    /// The one field live callers consume (see module docs).
    pub remaining: i32,
    pub(crate) off_hand: bool,
    pub(crate) effects: Vec<BedrockStartEffect>,
}

struct BedrockStartWorld<D> {
    held_empty: bool,
    already_using: bool,
    kinetic_weapon: bool,
    duration: Option<D>,
    started: bool,
    effects: Vec<BedrockStartEffect>,
}

impl<D: FnOnce() -> i32> UseLifecycleWorld for BedrockStartWorld<D> {
    type Error = std::convert::Infallible;
    /// 0 is the empty stack; 1 is the captured held stack.
    type Item = u8;
    type Hand = bool;
    type Level = bool;

    fn empty_item(&self) -> Self::Item {
        0
    }
    fn is_empty(&self, item: Self::Item) -> bool {
        item == 0
    }
    fn same_item_type(&self, a: Self::Item, b: Self::Item) -> bool {
        a == b
    }
    fn using_item(&mut self, _: &mut UseState<Self::Item>) -> Result<bool, Self::Error> {
        Ok(self.already_using)
    }
    fn used_hand(&mut self, _: &mut UseState<Self::Item>) -> Result<Self::Hand, Self::Error> {
        Ok(false)
    }
    fn hand_item(
        &mut self,
        _: &mut UseState<Self::Item>,
        _: Self::Hand,
    ) -> Result<Self::Item, Self::Error> {
        Ok(u8::from(!self.held_empty))
    }
    fn set_hand_item(
        &mut self,
        _: &mut UseState<Self::Item>,
        _: Self::Hand,
        _: Self::Item,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
    fn level(&mut self, _: &mut UseState<Self::Item>) -> Result<Self::Level, Self::Error> {
        Ok(false)
    }
    fn is_client(
        &mut self,
        _: &mut UseState<Self::Item>,
        _: Self::Level,
    ) -> Result<bool, Self::Error> {
        Ok(false)
    }
    fn remaining_ticks(&mut self, state: &mut UseState<Self::Item>) -> Result<i32, Self::Error> {
        Ok(state.remaining)
    }
    fn item_tick(
        &mut self,
        _: &mut UseState<Self::Item>,
        _: Self::Item,
        _: Self::Level,
        _: i32,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
    fn use_on_release(
        &mut self,
        _: &mut UseState<Self::Item>,
        _: Self::Item,
    ) -> Result<bool, Self::Error> {
        Ok(false)
    }
    fn release_item(
        &mut self,
        _: &mut UseState<Self::Item>,
        _: Self::Item,
        _: Self::Level,
        _: i32,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
    fn finish_item(
        &mut self,
        _: &mut UseState<Self::Item>,
        item: Self::Item,
        _: Self::Level,
    ) -> Result<Self::Item, Self::Error> {
        Ok(item)
    }
    fn set_using_flag(
        &mut self,
        _: &mut UseState<Self::Item>,
        using: bool,
    ) -> Result<(), Self::Error> {
        self.effects.push(BedrockStartEffect::SetUsingFlag(using));
        Ok(())
    }
    fn finish_vibration(
        &mut self,
        _: &mut UseState<Self::Item>,
        _: Self::Item,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<D: FnOnce() -> i32> StartUseWorld for BedrockStartWorld<D> {
    fn duration(
        &mut self,
        _: &mut UseState<Self::Item>,
        _: Self::Item,
    ) -> Result<i32, Self::Error> {
        self.started = true;
        self.effects.push(BedrockStartEffect::ResolveDuration);
        Ok(self.duration.take().expect("duration resolved once")())
    }
    fn synchronize_equipment(
        &mut self,
        _: &mut UseState<Self::Item>,
        _: Self::Level,
        _: Self::Hand,
        _: Self::Item,
    ) -> Result<(), Self::Error> {
        self.effects.push(BedrockStartEffect::SynchronizeEquipment);
        Ok(())
    }
    fn is_off_hand(&self, hand: Self::Hand) -> bool {
        hand
    }
    fn set_off_hand_flag(
        &mut self,
        _: &mut UseState<Self::Item>,
        off: bool,
    ) -> Result<(), Self::Error> {
        self.effects.push(BedrockStartEffect::SetOffHandFlag(off));
        Ok(())
    }
    fn start_vibration(
        &mut self,
        _: &mut UseState<Self::Item>,
        _: Self::Item,
    ) -> Result<(), Self::Error> {
        self.effects.push(BedrockStartEffect::StartVibration);
        Ok(())
    }
    fn has_kinetic_weapon(&self, _: Self::Item) -> bool {
        self.kinetic_weapon
    }
    fn reset_recent_kinetic_enemies(&mut self, _: &mut UseState<Self::Item>) {
        self.effects
            .push(BedrockStartEffect::ResetRecentKineticEnemies);
    }
}

/// Run Horizon's copied start gate/ordering over Bedrock stored state.
/// Returns `None` without resolving the duration when the held stack
/// is empty or a timed use is already active.
///
/// Bedrock harmonization: the resolved duration is clamped to at
/// least one tick, exactly as `BedrockHeldUse::start`
/// (item_use_lifecycle) clamps the same timed-use state. The live
/// callers store `total_ticks + remaining as u64` as the finish
/// tick, so a zero duration would finish the use instantly and a
/// negative one would wrap that sum to a finish tick that never
/// arrives, leaving the use (and its already-using gate) stuck
/// forever. The generic copied `start` above is unchanged; only
/// this Bedrock boundary clamps.
pub fn bedrock_start_use<D: FnOnce() -> i32>(
    held_empty: bool,
    already_using: bool,
    duration: D,
    off_hand: bool,
    kinetic_weapon: bool,
) -> Option<BedrockUseStart> {
    let mut world = BedrockStartWorld {
        held_empty,
        already_using,
        kinetic_weapon,
        duration: Some(duration),
        started: false,
        effects: Vec::new(),
    };
    let mut state = UseState {
        item: 0,
        remaining: 0,
        has_recent_kinetic_enemies: false,
    };
    match start(&mut world, &mut state, off_hand) {
        Ok(()) => {}
        Err(error) => match error {},
    }
    world.started.then_some(BedrockUseStart {
        remaining: state.remaining.max(1),
        off_hand,
        effects: world.effects,
    })
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn gate_refuses_without_resolving_duration() {
        for (held_empty, already_using) in [(true, false), (false, true)] {
            let calls = Cell::new(0);
            let started = bedrock_start_use(
                held_empty,
                already_using,
                || {
                    calls.set(calls.get() + 1);
                    32
                },
                false,
                false,
            );
            assert_eq!(started, None);
            assert_eq!(calls.get(), 0);
        }
    }

    #[test]
    fn non_positive_duration_clamps_to_one_tick() {
        // Live callers store `total_ticks + remaining as u64`;
        // 0 would finish instantly and a negative value would
        // wrap to a finish tick that never arrives.
        for duration in [0, -1, i32::MIN] {
            let started = bedrock_start_use(false, false, || duration, false, false)
                .expect("held item starts");
            assert_eq!(started.remaining, 1);
            assert_eq!(
                started.effects.first(),
                Some(&BedrockStartEffect::ResolveDuration)
            );
        }
    }

    #[test]
    fn production_call_shape_starts_main_hand_consumable() {
        // Exact live shape (food/potion/ominous arms in the server):
        // held_empty=false, already_using=eating.is_some(),
        // off_hand=false, kinetic_weapon=false; only `remaining`
        // is stored as total_ticks + remaining as u64.
        for ticks in [16, 32, 40] {
            let started = bedrock_start_use(false, false, || ticks, false, false)
                .expect("not eating yet");
            assert_eq!(started.remaining, ticks);
            assert!(!started.off_hand);
            assert!(!started
                .effects
                .contains(&BedrockStartEffect::ResetRecentKineticEnemies));
        }
        // Already eating: gate refuses, duration never resolved, so
        // the live use keeps its original finish tick.
        let calls = Cell::new(0);
        assert_eq!(
            bedrock_start_use(
                false,
                true,
                || {
                    calls.set(calls.get() + 1);
                    32
                },
                false,
                false
            ),
            None
        );
        assert_eq!(calls.get(), 0);
    }

    /// Generic `start` mock: counts level fetches and records the
    /// server-side callback order.
    struct MockWorld {
        client: bool,
        level_calls: usize,
        log: Vec<&'static str>,
        fail_at: Option<&'static str>,
        using_flag: bool,
        off_hand_flag: bool,
    }
    impl UseLifecycleWorld for MockWorld {
        type Error = &'static str;
        type Item = u8;
        type Hand = bool;
        type Level = bool;
        fn empty_item(&self) -> u8 { 0 }
        fn is_empty(&self, item: u8) -> bool { item == 0 }
        fn same_item_type(&self, a: u8, b: u8) -> bool { a == b }
        fn using_item(&mut self, _: &mut UseState<u8>) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn used_hand(&mut self, _: &mut UseState<u8>) -> Result<bool, Self::Error> {
            Ok(self.off_hand_flag)
        }
        fn hand_item(&mut self, _: &mut UseState<u8>, _: bool) -> Result<u8, Self::Error> {
            Ok(1)
        }
        fn set_hand_item(&mut self, _: &mut UseState<u8>, _: bool, _: u8)
            -> Result<(), Self::Error> { Ok(()) }
        fn level(&mut self, _: &mut UseState<u8>) -> Result<bool, Self::Error> {
            self.level_calls += 1;
            Ok(self.client)
        }
        fn is_client(&mut self, _: &mut UseState<u8>, level: bool)
            -> Result<bool, Self::Error> { Ok(level) }
        fn remaining_ticks(&mut self, s: &mut UseState<u8>) -> Result<i32, Self::Error> {
            Ok(s.remaining)
        }
        fn item_tick(&mut self, _: &mut UseState<u8>, _: u8, _: bool, _: i32)
            -> Result<(), Self::Error> { Ok(()) }
        fn use_on_release(&mut self, _: &mut UseState<u8>, _: u8)
            -> Result<bool, Self::Error> { Ok(false) }
        fn release_item(&mut self, _: &mut UseState<u8>, _: u8, _: bool, _: i32)
            -> Result<(), Self::Error> { Ok(()) }
        fn finish_item(&mut self, _: &mut UseState<u8>, item: u8, _: bool)
            -> Result<u8, Self::Error> { Ok(item) }
        fn set_using_flag(&mut self, _: &mut UseState<u8>, using: bool)
            -> Result<(), Self::Error> {
            self.log.push("using");
            self.using_flag = using;
            // Apply-then-fail: the flag changed before the error.
            if self.fail_at == Some("using") { Err("using") } else { Ok(()) }
        }
        fn finish_vibration(&mut self, _: &mut UseState<u8>, _: u8)
            -> Result<(), Self::Error> { Ok(()) }
    }
    impl StartUseWorld for MockWorld {
        fn duration(&mut self, _: &mut UseState<u8>, _: u8)
            -> Result<i32, Self::Error> {
            self.log.push("duration");
            if self.fail_at == Some("duration") { Err("duration") } else { Ok(32) }
        }
        fn synchronize_equipment(&mut self, _: &mut UseState<u8>, _: bool, _: bool, _: u8)
            -> Result<(), Self::Error> { self.log.push("sync"); Ok(()) }
        fn is_off_hand(&self, hand: bool) -> bool { hand }
        fn set_off_hand_flag(&mut self, _: &mut UseState<u8>, off: bool)
            -> Result<(), Self::Error> {
            self.log.push("off_hand");
            self.off_hand_flag = off;
            // Apply-then-fail: the flag changed before the error.
            if self.fail_at == Some("off_hand") { Err("off_hand") } else { Ok(()) }
        }
        fn start_vibration(&mut self, _: &mut UseState<u8>, _: u8)
            -> Result<(), Self::Error> {
            self.log.push("vibration");
            if self.fail_at == Some("vibration") { Err("vibration") } else { Ok(()) }
        }
        fn has_kinetic_weapon(&self, _: u8) -> bool { false }
        fn reset_recent_kinetic_enemies(&mut self, _: &mut UseState<u8>) {
            self.log.push("kinetic");
        }
    }

    #[test]
    fn generic_start_fetches_level_once() {
        let mut world = MockWorld {
            client: false, level_calls: 0, log: Vec::new(),
            fail_at: None, using_flag: false, off_hand_flag: true,
        };
        let mut state = UseState { item: 0, remaining: 0, has_recent_kinetic_enemies: false };
        start(&mut world, &mut state, false).unwrap();
        assert_eq!(world.level_calls, 1);
        assert_eq!((state.item, state.remaining), (1, 32));
        assert!(world.using_flag && !world.off_hand_flag);
        assert_eq!(world.log, ["duration", "sync", "using", "off_hand", "vibration"]);
    }

    #[test]
    fn generic_start_client_captures_without_server_effects() {
        // Horizon captures item/remaining before the client check;
        // sync/flags/vibration are server-only.
        let mut world = MockWorld {
            client: true, level_calls: 0, log: Vec::new(),
            fail_at: None, using_flag: false, off_hand_flag: true,
        };
        let mut state = UseState { item: 0, remaining: 0, has_recent_kinetic_enemies: false };
        start(&mut world, &mut state, true).unwrap();
        assert_eq!((state.item, state.remaining), (1, 32));
        assert!(!world.using_flag && world.off_hand_flag);
        assert_eq!(world.log, ["duration"]);
    }

    #[test]
    fn generic_start_error_restores_previous_state() {
        // A fallible step after the capture must not leave a
        // half-started use: previous item/remaining come back, a
        // using-flag set before the failure is cleared again, and
        // the recorded off-hand bit (independent of the using bit:
        // an idle entity may carry one) is restored even though
        // this main-hand start overwrote it with `false`.
        // The "using"/"off_hand" cases fail inside the flag
        // setter itself, after it applied the new value: the
        // rollback must still be armed and restore both bits.
        for (fail_at, expected_log) in [
            ("duration", vec!["duration"]),
            (
                "using",
                vec!["duration", "sync", "using", "using"],
            ),
            (
                "off_hand",
                vec![
                    "duration", "sync", "using", "off_hand",
                    "off_hand", "using",
                ],
            ),
            (
                "vibration",
                vec![
                    "duration", "sync", "using", "off_hand", "vibration",
                    "off_hand", "using",
                ],
            ),
        ] {
            let mut world = MockWorld {
                client: false, level_calls: 0, log: Vec::new(),
                fail_at: Some(fail_at), using_flag: false,
                off_hand_flag: true,
            };
            let mut state = UseState {
                item: 9, remaining: 17, has_recent_kinetic_enemies: false,
            };
            assert_eq!(start(&mut world, &mut state, false), Err(fail_at));
            assert_eq!((state.item, state.remaining), (9, 17));
            assert!(!world.using_flag);
            assert!(world.off_hand_flag);
            assert_eq!(world.log, expected_log);
        }
    }

    #[test]
    fn start_keeps_horizon_effect_order() {
        let started = bedrock_start_use(false, false, || 32, true, true)
            .expect("held item starts");
        assert_eq!(started.remaining, 32);
        assert!(started.off_hand);
        assert_eq!(
            started.effects,
            [
                BedrockStartEffect::ResolveDuration,
                BedrockStartEffect::SynchronizeEquipment,
                BedrockStartEffect::SetUsingFlag(true),
                BedrockStartEffect::SetOffHandFlag(true),
                BedrockStartEffect::StartVibration,
                BedrockStartEffect::ResetRecentKineticEnemies,
            ]
        );
    }
}
