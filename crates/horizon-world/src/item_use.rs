//! Living blocking-item eligibility retains the item read at entry and its
//! component delay around the virtual item-duration query.
pub trait ItemUseWorld {
    type Error;
    type Item: Clone;
    type ItemType: Copy;
    fn using_item(&mut self) -> Result<bool, Self::Error>;
    fn use_item(&self) -> Self::Item;
    fn blocking_delay(&self, item: Self::Item) -> Option<i32>;
    fn item_type(&self, item: Self::Item) -> Self::ItemType;
    fn use_duration(
        &mut self,
        item_type: Self::ItemType,
        item: Self::Item,
    ) -> Result<i32, Self::Error>;
    fn remaining_ticks(&self) -> i32;
    fn remaining_ticks_virtual(&mut self) -> Result<i32, Self::Error>;
    fn query_blocking_item(&mut self) -> Result<Option<Self::Item>, Self::Error>
    where
        Self: Sized,
    {
        blocking_item(self)
    }
    fn query_ticks_using_item(&mut self) -> Result<i32, Self::Error>
    where
        Self: Sized,
    {
        ticks_using_item(self)
    }
    fn query_is_blocking(&mut self) -> Result<bool, Self::Error>
    where
        Self: Sized,
    {
        is_blocking(self)
    }
}
pub fn blocking_item<W: ItemUseWorld>(w: &mut W) -> Result<Option<W::Item>, W::Error> {
    let (eligible, item) = blocking_verdict::<W, true>(w)?;
    Ok(if eligible { item } else { None })
}

pub fn is_blocking<W: ItemUseWorld>(w: &mut W) -> Result<bool, W::Error> {
    // Horizon/vanilla `isBlocking` calls the same private
    // `getItemBlockingWith` computation as `getBlockingItem`; it
    // does not dispatch through the virtual `getBlockingItem`
    // query, so a world overriding `query_blocking_item` cannot
    // flip this verdict (or its call sequence) away from the
    // stored item/delay/elapsed state `blocking_item` reads.
    // The verdict-only form also drops the retained item into
    // the duration query by move instead of cloning it a third
    // time only to discard it here.
    Ok(blocking_verdict::<W, false>(w)?.0)
}

/// The shared private blocking computation behind
/// [`blocking_item`] and [`is_blocking`].  `RETAIN_ITEM` selects
/// whether the entry stack is cloned into the duration query so
/// it can be handed back (`blocking_item`) or moved into that
/// query when only the verdict is wanted (`is_blocking`); the
/// world call sequence and verdict are identical either way.
fn blocking_verdict<W: ItemUseWorld, const RETAIN_ITEM: bool>(
    w: &mut W,
) -> Result<(bool, Option<W::Item>), W::Error> {
    if !w.using_item()? {
        return Ok((false, None));
    }
    // Horizon/vanilla `getItemBlockingWith` inlines the elapsed
    // computation on the one item stack it reads at entry: the
    // delay, the virtual item-duration query, and the item handed
    // back all come from that retained stack, and it subtracts
    // the stored (non-virtual) remaining ticks -- it does not go
    // through the virtual ticks-using query, does not recheck
    // `using_item` afterwards, and does not reread use-item
    // storage.  Rereading storage for the delay, type, duration
    // argument, or result would mix snapshots (delay from one
    // item, duration/return from a swapped-in one) whenever the
    // held item changes between reads or during the duration
    // query.  Routing through `query_ticks_using_item` (virtual
    // remaining, extra `using_item` calls) likewise changed the
    // verdict and call sequence whenever a world overrides those
    // queries.  The Bedrock wrapper below is immutable with
    // identical virtual and stored remaining ticks, so its
    // verdicts are unchanged.
    let item = w.use_item();
    let Some(delay) = w.blocking_delay(item.clone()) else {
        return Ok((false, None));
    };
    let item_type = w.item_type(item.clone());
    let (duration, retained) = if RETAIN_ITEM {
        (w.use_duration(item_type, item.clone())?, Some(item))
    } else {
        (w.use_duration(item_type, item)?, None)
    };
    let elapsed = duration.wrapping_sub(w.remaining_ticks());
    Ok((elapsed >= delay, retained))
}
pub fn ticks_using_item<W: ItemUseWorld>(w: &mut W) -> Result<i32, W::Error> {
    if !w.using_item()? {
        return Ok(0);
    }
    let item = w.use_item();
    let item_type = w.item_type(item.clone());
    let duration = w.use_duration(item_type, item)?;
    // Horizon/vanilla `getTicksUsingItem` checks `using_item`
    // once at entry, then unconditionally subtracts the virtual
    // remaining ticks: a use stopped (or an error raised) during
    // the duration query does not suppress the remaining query
    // or turn the answer into 0.
    Ok(duration.wrapping_sub(w.remaining_ticks_virtual()?))
}
pub fn ticks_using_item_partial<W: ItemUseWorld>(w: &mut W, partial: f32) -> Result<f32, W::Error> {
    if !w.using_item()? {
        return Ok(0.0);
    }
    // Horizon/vanilla checks `using_item` once at entry and adds
    // the partial to the virtual ticks query's answer as-is,
    // without rechecking whether the query stopped the use.
    Ok(w.query_ticks_using_item()? as f32 + partial)
}

/// Bedrock harmonization of the Horizon query above.
///
/// The Bedrock server does not store a Java-style use duration plus
/// remaining-tick countdown for a raised shield: the use is
/// indefinite and the server knows how many ticks have elapsed since
/// the raise.  Presenting that state through [`ItemUseWorld`] with an
/// `i32::MAX` duration and `i32::MAX - elapsed` remaining makes
/// Horizon's own `duration - remaining` computation recover the
/// elapsed ticks exactly, so the delay comparison stays owned by the
/// copied Horizon logic instead of a local duplicate.  A negative
/// elapsed value (corrupt/restored state) is clamped to zero, i.e.
/// just raised, and therefore cannot satisfy a positive delay.  A
/// negative delay is likewise clamped to zero at this boundary --
/// Horizon's `BlocksAttacks` delay is never negative, and the
/// other owners (`BlockingRules::delay_ticks`, the player caller)
/// already clamp corrupt values the same way, so no caller can
/// feed a negative delay through and get a verdict the delay-0
/// item would not also give.
pub struct BedrockItemUse<I> {
    using: bool,
    item: I,
    blocking_delay: Option<i32>,
    elapsed_ticks: i32,
}

impl<I> BedrockItemUse<I> {
    pub fn new(
        using: bool,
        item: I,
        blocking_delay: Option<i32>,
        elapsed_ticks: i32,
    ) -> Self {
        Self {
            using,
            item,
            blocking_delay: blocking_delay.map(|delay| delay.max(0)),
            // Canonicalize once here, like the delay above, so no
            // present or future reader of the stored state can see
            // a raw negative elapsed the queries would not.
            elapsed_ticks: elapsed_ticks.max(0),
        }
    }

    fn remaining(&self) -> i32 {
        i32::MAX.wrapping_sub(self.elapsed_ticks)
    }
}

impl<I: Clone> ItemUseWorld for BedrockItemUse<I> {
    type Error = std::convert::Infallible;
    type Item = I;
    type ItemType = ();

    fn using_item(&mut self) -> Result<bool, Self::Error> {
        Ok(self.using)
    }

    fn use_item(&self) -> Self::Item {
        self.item.clone()
    }

    fn blocking_delay(&self, _item: Self::Item) -> Option<i32> {
        self.blocking_delay
    }

    fn item_type(&self, _item: Self::Item) -> Self::ItemType {}

    fn use_duration(
        &mut self,
        _item_type: Self::ItemType,
        _item: Self::Item,
    ) -> Result<i32, Self::Error> {
        Ok(i32::MAX)
    }

    fn remaining_ticks(&self) -> i32 {
        self.remaining()
    }

    fn remaining_ticks_virtual(&mut self) -> Result<i32, Self::Error> {
        Ok(self.remaining())
    }
}

/// Whether a Bedrock held use has passed its blocking delay, via
/// Horizon's [`blocking_item`] query.  Returns the item itself when
/// eligible, mirroring `LivingEntity::getBlockingItem`.
pub fn bedrock_blocking_item<I>(
    using: bool,
    item: I,
    blocking_delay: Option<i32>,
    elapsed_ticks: i32,
) -> Option<I> {
    // Known-`None` verdicts return before the Horizon query:
    // not using or no blocking component never hands the item
    // back.  The query itself runs on a unit placeholder, like
    // the item-discarding queries below: the Bedrock wrapper
    // takes delay/elapsed separately and its delay/duration/
    // remaining answers ignore the item, so the verdict is
    // identical, and the caller's item is handed back by move
    // instead of being cloned once per delay/type/duration read
    // inside `blocking_item`.  No `Clone` bound is needed --
    // nothing here clones the item -- so non-`Clone` items are
    // accepted too; existing `Clone` callers are unaffected.
    if !using || blocking_delay.is_none() {
        return None;
    }
    let mut world = BedrockItemUse::new(using, (), blocking_delay, elapsed_ticks);
    match blocking_item(&mut world) {
        Ok(Some(())) => Some(item),
        Ok(None) => None,
        Err(never) => match never {},
    }
}

/// Ticks a Bedrock held use has been running, via Horizon's
/// [`ticks_using_item`] query (0 when not using).
///
/// The item value is never read here or by the queries below that
/// discard it: the Bedrock wrapper takes delay/elapsed separately
/// and its delay/duration/remaining answers ignore the item, so a
/// unit placeholder runs the same Horizon computation without
/// cloning the caller's item stack on every per-tick query.
/// [`bedrock_blocking_item`] uses the same placeholder and hands
/// the caller's item back by move when eligible.
pub fn bedrock_ticks_using_item<I>(
    using: bool,
    _item: I,
    elapsed_ticks: i32,
) -> i32 {
    // Known-0 verdict returns before the Horizon query, like
    // `bedrock_blocking_item`'s known-`None` fast path: not
    // using never reads elapsed, so building the wrapper and
    // running the query would only recompute that 0.
    if !using {
        return 0;
    }
    let mut world = BedrockItemUse::new(using, (), None, elapsed_ticks);
    match ticks_using_item(&mut world) {
        Ok(ticks) => ticks,
        Err(never) => match never {},
    }
}

/// Whether a Bedrock held use is currently blocking, via Horizon's
/// virtual `isBlocking` query ([`ItemUseWorld::query_is_blocking`],
/// whose default is [`is_blocking`]): exactly
/// `bedrock_blocking_item(..).is_some()` without handing the item
/// back, as `BedrockItemUse` does not override the query.
pub fn bedrock_is_blocking<I>(
    using: bool,
    _item: I,
    blocking_delay: Option<i32>,
    elapsed_ticks: i32,
) -> bool {
    // Known-false verdicts return before the Horizon query,
    // like `bedrock_blocking_item`'s known-`None` fast path:
    // not using or no blocking component never blocks, whatever
    // the elapsed ticks, so the wrapper/query would only
    // recompute that false.
    if !using || blocking_delay.is_none() {
        return false;
    }
    let mut world = BedrockItemUse::new(using, (), blocking_delay, elapsed_ticks);
    match world.query_is_blocking() {
        Ok(blocking) => blocking,
        Err(never) => match never {},
    }
}

/// Ticks a Bedrock held use has been running plus the partial tick,
/// via Horizon's [`ticks_using_item_partial`] query (0 when not
/// using, whatever the partial).  A corrupt partial never leaves
/// `0.0..=1.0` at this boundary -- NaN reads as the tick boundary
/// and anything outside clamps to the nearer end, the same rule
/// `item_cooldowns` applies -- so no caller can feed a NaN or
/// out-of-range partial through and get a non-finite or
/// backwards-running tick count.  Identical for every valid
/// partial tick.
pub fn bedrock_ticks_using_item_partial<I>(
    using: bool,
    _item: I,
    elapsed_ticks: i32,
    partial: f32,
) -> f32 {
    // Known-0.0 verdict returns before sanitizing/querying,
    // like the other Bedrock fast paths: not using reads 0
    // whatever the elapsed ticks or partial, corrupt or not.
    if !using {
        return 0.0;
    }
    // One `>= 0.0` comparison covers every corrupt case the
    // old `is_nan` branch plus `clamp` handled: NaN, negative,
    // and `-inf` partials all fail it and read as the tick
    // boundary, while `min` caps `> 1.0`/`+inf` at the span end
    // and leaves valid partials unchanged.  Same sanitized
    // value (the sign of a zero partial is unspecified by
    // `min`/`clamp` either way, and `ticks + +-0.0` is the same
    // `+0.0`-signed sum), with no NaN branch or clamp sequence.
    let partial = if partial >= 0.0 {
        partial.min(1.0)
    } else {
        0.0
    };
    let mut world = BedrockItemUse::new(using, (), None, elapsed_ticks);
    match ticks_using_item_partial(&mut world, partial) {
        Ok(ticks) => ticks,
        Err(never) => match never {},
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::{
        bedrock_blocking_item, bedrock_is_blocking, bedrock_ticks_using_item,
        bedrock_ticks_using_item_partial,
    };

    #[test]
    fn shield_delay_boundary_is_exact() {
        // Vanilla shield delay is 5 ticks: 4 elapsed does not block,
        // 5 does, and the item is handed back when eligible.
        assert_eq!(
            bedrock_blocking_item(true, "shield", Some(5), 4),
            None
        );
        assert_eq!(
            bedrock_blocking_item(true, "shield", Some(5), 5),
            Some("shield")
        );
        assert_eq!(
            bedrock_blocking_item(true, "shield", Some(5), 500),
            Some("shield")
        );
    }

    #[test]
    fn not_using_or_no_blocking_component_never_blocks() {
        assert_eq!(
            bedrock_blocking_item(false, "shield", Some(5), 500),
            None
        );
        assert_eq!(
            bedrock_blocking_item(true, "apple", None, 500),
            None
        );
    }

    #[test]
    fn corrupt_negative_elapsed_counts_as_just_raised() {
        assert_eq!(
            bedrock_blocking_item(true, "shield", Some(5), -100),
            None
        );
        assert_eq!(bedrock_ticks_using_item(true, "shield", -100), 0);
    }

    #[test]
    fn corrupt_negative_delay_clamps_to_zero_delay() {
        // Same verdict as a genuine delay-0 item at every elapsed
        // value, including corrupt negative elapsed (just raised):
        // a negative delay must not invent a distinct verdict.
        for elapsed in [-100, 0, 1, 500] {
            assert_eq!(
                bedrock_blocking_item(true, "shield", Some(-5), elapsed),
                bedrock_blocking_item(true, "shield", Some(0), elapsed),
            );
        }
        assert_eq!(
            bedrock_blocking_item(false, "shield", Some(-5), 500),
            None
        );
    }

    #[test]
    fn ticks_using_recovers_elapsed() {
        assert_eq!(bedrock_ticks_using_item(true, "shield", 0), 0);
        assert_eq!(bedrock_ticks_using_item(true, "shield", 37), 37);
        assert_eq!(bedrock_ticks_using_item(false, "shield", 37), 0);
        // Known-0 fast path: not using never reads elapsed,
        // even a corrupt/extreme one.
        assert_eq!(bedrock_ticks_using_item(false, "shield", i32::MAX), 0);
        assert_eq!(bedrock_ticks_using_item(false, "shield", -100), 0);
    }

    #[test]
    fn zero_delay_blocks_immediately_and_extremes_hold() {
        // Delay 0 is already satisfied at the raise tick itself.
        assert_eq!(
            bedrock_blocking_item(true, "shield", Some(0), 0),
            Some("shield")
        );
        // The i32::MAX-duration presentation stays exact at the
        // extremes the player caller can feed (elapsed saturates
        // to i32::MAX for a raise arbitrarily long ago).
        assert_eq!(
            bedrock_blocking_item(true, "shield", Some(i32::MAX), i32::MAX - 1),
            None
        );
        assert_eq!(
            bedrock_blocking_item(true, "shield", Some(i32::MAX), i32::MAX),
            Some("shield")
        );
        assert_eq!(
            bedrock_ticks_using_item(true, "shield", i32::MAX),
            i32::MAX
        );
    }

    #[test]
    fn is_blocking_matches_blocking_item_presence() {
        for (using, delay, elapsed) in [
            (true, Some(5), 4),
            (true, Some(5), 5),
            (true, Some(0), 0),
            (true, None, 500),
            (false, Some(5), 500),
            (true, Some(-5), -100),
            // Known-false fast path: not using and/or no
            // blocking component, even at delay 0 / max elapsed.
            (false, None, 500),
            (false, Some(0), 0),
            (true, None, i32::MAX),
            (false, Some(0), i32::MAX),
        ] {
            assert_eq!(
                bedrock_is_blocking(using, "shield", delay, elapsed),
                bedrock_blocking_item(using, "shield", delay, elapsed).is_some(),
                "using={using} delay={delay:?} elapsed={elapsed}"
            );
        }
    }

    #[test]
    fn ticks_using_partial_adds_sanitized_partial() {
        assert_eq!(
            bedrock_ticks_using_item_partial(true, "shield", 37, 0.5),
            37.5
        );
        assert_eq!(
            bedrock_ticks_using_item_partial(true, "shield", 37, 0.0),
            37.0
        );
        // Not using reads 0 whatever the partial, corrupt or not.
        assert_eq!(
            bedrock_ticks_using_item_partial(false, "shield", 37, 0.5),
            0.0
        );
        assert_eq!(
            bedrock_ticks_using_item_partial(false, "shield", 37, f32::NAN),
            0.0
        );
        // Known-0.0 fast path: not using reads 0 even at max
        // elapsed with an out-of-range partial.
        assert_eq!(
            bedrock_ticks_using_item_partial(false, "shield", i32::MAX, 2.0),
            0.0
        );
        // Corrupt partials clamp to the tick span, never NaN/backwards.
        assert_eq!(
            bedrock_ticks_using_item_partial(true, "shield", 37, f32::NAN),
            37.0
        );
        assert_eq!(
            bedrock_ticks_using_item_partial(true, "shield", 37, -2.0),
            37.0
        );
        assert_eq!(
            bedrock_ticks_using_item_partial(true, "shield", 37, 2.0),
            38.0
        );
        assert_eq!(
            bedrock_ticks_using_item_partial(true, "shield", 37, f32::INFINITY),
            38.0
        );
        assert_eq!(
            bedrock_ticks_using_item_partial(true, "shield", -100, 0.5),
            0.5
        );
        // Regression for the single-comparison sanitizer: the
        // `>= 0.0` check alone must send `-inf` to the tick
        // boundary like NaN/negatives, `min` alone must cap at
        // exactly the span end, and a `-0.0` partial must still
        // sum to a `+0.0`-signed tick count.
        assert_eq!(
            bedrock_ticks_using_item_partial(true, "shield", 37, f32::NEG_INFINITY),
            37.0
        );
        assert_eq!(
            bedrock_ticks_using_item_partial(true, "shield", 37, 1.0),
            38.0
        );
        assert_eq!(
            bedrock_ticks_using_item_partial(true, "shield", 37, -0.0),
            37.0
        );
        assert_eq!(
            bedrock_ticks_using_item_partial(true, "shield", 0, -0.0).to_bits(),
            0.0f32.to_bits()
        );
    }

    #[test]
    fn item_discarding_queries_never_clone_the_item() {
        // Regression: the queries that discard the item used to
        // clone the caller's stack anyway (once per delay/type/
        // duration read inside the Horizon computation), and
        // `bedrock_blocking_item` cloned it the same way even
        // though the wrapper ignores the item.  A clone-panicking
        // item proves no clone happens now -- including the
        // eligible `bedrock_blocking_item` verdict, which hands
        // the item back by move -- with the verdicts unchanged.
        struct PanicOnClone;
        impl Clone for PanicOnClone {
            fn clone(&self) -> Self {
                panic!("item must not be cloned");
            }
        }
        assert!(!bedrock_is_blocking(true, PanicOnClone, Some(5), 4));
        assert!(bedrock_is_blocking(true, PanicOnClone, Some(5), 5));
        assert!(!bedrock_is_blocking(true, PanicOnClone, None, 500));
        assert_eq!(bedrock_ticks_using_item(true, PanicOnClone, 37), 37);
        assert_eq!(bedrock_ticks_using_item(false, PanicOnClone, 37), 0);
        assert_eq!(
            bedrock_ticks_using_item_partial(true, PanicOnClone, 37, 0.5),
            37.5
        );
        assert!(bedrock_blocking_item(false, PanicOnClone, Some(5), 500).is_none());
        assert!(bedrock_blocking_item(true, PanicOnClone, None, 500).is_none());
        assert!(bedrock_blocking_item(true, PanicOnClone, Some(5), 4).is_none());
        assert!(bedrock_blocking_item(true, PanicOnClone, Some(5), 5).is_some());
    }

    #[test]
    fn blocking_item_accepts_non_clone_item() {
        // Regression: `bedrock_blocking_item` required `I: Clone`
        // although the placeholder query never clones the item
        // and the eligible verdict hands it back by move, so a
        // non-`Clone` item was rejected at compile time for no
        // reason.  Verdicts match the `Clone` item's exactly.
        struct NotClone;
        assert!(bedrock_blocking_item(true, NotClone, Some(5), 5).is_some());
        assert!(bedrock_blocking_item(true, NotClone, Some(5), 4).is_none());
        assert!(bedrock_blocking_item(true, NotClone, None, 500).is_none());
        assert!(bedrock_blocking_item(false, NotClone, Some(5), 500).is_none());
    }
}

#[cfg(test)]
mod virtual_dispatch_tests {
    use super::{
        blocking_item, is_blocking, ticks_using_item, ticks_using_item_partial, ItemUseWorld,
    };
    use std::convert::Infallible;

    /// World whose virtual ticks/remaining queries disagree with
    /// the stored remaining ticks, as overriding
    /// `getTicksUsingItem`/`getUseItemRemainingTicks` would.
    struct OverridingWorld {
        remaining: i32,
        virtual_remaining: i32,
        virtual_ticks: i32,
        virtual_blocking: Option<&'static str>,
        virtual_is_blocking: Option<bool>,
    }

    impl ItemUseWorld for OverridingWorld {
        type Error = Infallible;
        type Item = &'static str;
        type ItemType = ();

        fn using_item(&mut self) -> Result<bool, Self::Error> {
            Ok(true)
        }
        fn use_item(&self) -> Self::Item {
            "shield"
        }
        fn blocking_delay(&self, _item: Self::Item) -> Option<i32> {
            Some(5)
        }
        fn item_type(&self, _item: Self::Item) -> Self::ItemType {}
        fn use_duration(
            &mut self,
            _item_type: Self::ItemType,
            _item: Self::Item,
        ) -> Result<i32, Self::Error> {
            Ok(100)
        }
        fn remaining_ticks(&self) -> i32 {
            self.remaining
        }
        fn remaining_ticks_virtual(&mut self) -> Result<i32, Self::Error> {
            Ok(self.virtual_remaining)
        }
        fn query_ticks_using_item(&mut self) -> Result<i32, Self::Error> {
            Ok(self.virtual_ticks)
        }
        fn query_blocking_item(&mut self) -> Result<Option<Self::Item>, Self::Error> {
            Ok(self.virtual_blocking)
        }
        fn query_is_blocking(&mut self) -> Result<bool, Self::Error> {
            match self.virtual_is_blocking {
                Some(blocking) => Ok(blocking),
                None => is_blocking(self),
            }
        }
    }

    #[test]
    fn blocking_item_inlines_stored_remaining_not_virtual_queries() {
        // Horizon/vanilla `getItemBlockingWith` subtracts the
        // stored remaining ticks from the duration itself: the
        // virtual ticks query (10, past the 5-tick delay) and the
        // virtual remaining query (0) must not decide eligibility
        // when the stored elapsed is 0 (100 duration, 100 stored).
        let mut world = OverridingWorld {
            remaining: 100,
            virtual_remaining: 0,
            virtual_ticks: 10,
            virtual_blocking: None,
            virtual_is_blocking: None,
        };
        assert_eq!(blocking_item(&mut world), Ok(None));
        // Stored elapsed is 100, so it blocks however the virtual
        // queries read (0 ticks, 100 virtual remaining).
        let mut world = OverridingWorld {
            remaining: 0,
            virtual_remaining: 100,
            virtual_ticks: 0,
            virtual_blocking: None,
            virtual_is_blocking: None,
        };
        assert_eq!(blocking_item(&mut world), Ok(Some("shield")));
    }

    #[test]
    fn is_blocking_ignores_virtual_blocking_item_query() {
        // Horizon/vanilla `isBlocking` shares the private
        // `getItemBlockingWith` computation with
        // `getBlockingItem`; overriding the virtual blocking-item
        // query must not flip the verdict either way.  Stored
        // elapsed is 0 (100 duration, 100 stored remaining, delay
        // 5), so not blocking however the virtual query reads.
        let mut world = OverridingWorld {
            remaining: 100,
            virtual_remaining: 0,
            virtual_ticks: 10,
            virtual_blocking: Some("apple"),
            virtual_is_blocking: None,
        };
        assert_eq!(is_blocking(&mut world), Ok(false));
        // Stored elapsed is 100, so blocking even though the
        // virtual query hands back nothing.
        let mut world = OverridingWorld {
            remaining: 0,
            virtual_remaining: 100,
            virtual_ticks: 0,
            virtual_blocking: None,
            virtual_is_blocking: None,
        };
        assert_eq!(is_blocking(&mut world), Ok(true));
    }

    #[test]
    fn query_is_blocking_dispatches_to_the_virtual_override() {
        // Horizon `isBlocking` is itself a public overridable
        // method, distinct from the private computation the base
        // implementation shares with `getBlockingItem`: a world
        // overriding it decides the `query_is_blocking` verdict
        // even when the stored item/delay/elapsed state reads the
        // other way, while the base `is_blocking` computation
        // still follows that stored state.  Stored elapsed is 0
        // (100 duration, 100 stored remaining, delay 5).
        let mut world = OverridingWorld {
            remaining: 100,
            virtual_remaining: 0,
            virtual_ticks: 10,
            virtual_blocking: None,
            virtual_is_blocking: Some(true),
        };
        assert_eq!(world.query_is_blocking(), Ok(true));
        assert_eq!(is_blocking(&mut world), Ok(false));
        // Stored elapsed is 100, so the base computation blocks
        // even though the override hands back false.
        let mut world = OverridingWorld {
            remaining: 0,
            virtual_remaining: 100,
            virtual_ticks: 0,
            virtual_blocking: None,
            virtual_is_blocking: Some(false),
        };
        assert_eq!(world.query_is_blocking(), Ok(false));
        assert_eq!(is_blocking(&mut world), Ok(true));
        // No override: the default slot is the base computation.
        let mut world = OverridingWorld {
            remaining: 0,
            virtual_remaining: 100,
            virtual_ticks: 0,
            virtual_blocking: None,
            virtual_is_blocking: None,
        };
        assert_eq!(world.query_is_blocking(), Ok(true));
    }

    /// World whose use stops (or whose held item is swapped for a
    /// non-blocking one) during the `&mut self` duration query.
    struct MutatingWorld {
        using: bool,
        item: &'static str,
        stop_on_duration: bool,
        swap_on_duration: bool,
    }

    impl ItemUseWorld for MutatingWorld {
        type Error = Infallible;
        type Item = &'static str;
        type ItemType = ();

        fn using_item(&mut self) -> Result<bool, Self::Error> {
            Ok(self.using)
        }
        fn use_item(&self) -> Self::Item {
            self.item
        }
        fn blocking_delay(&self, item: Self::Item) -> Option<i32> {
            (item == "shield").then_some(0)
        }
        fn item_type(&self, _item: Self::Item) -> Self::ItemType {}
        fn use_duration(
            &mut self,
            _item_type: Self::ItemType,
            _item: Self::Item,
        ) -> Result<i32, Self::Error> {
            if self.stop_on_duration {
                self.using = false;
            }
            if self.swap_on_duration {
                self.item = "apple";
            }
            Ok(100)
        }
        fn remaining_ticks(&self) -> i32 {
            0
        }
        fn remaining_ticks_virtual(&mut self) -> Result<i32, Self::Error> {
            Ok(0)
        }
    }

    #[test]
    fn use_stopping_during_duration_query_is_not_rechecked() {
        // Horizon/vanilla checks `using_item` once at entry: a
        // stop during the virtual duration query does not turn
        // the elapsed 100 ticks (100 duration, 0 remaining) into
        // 0 or suppress blocking eligibility.
        let mut world = MutatingWorld {
            using: true,
            item: "shield",
            stop_on_duration: true,
            swap_on_duration: false,
        };
        assert_eq!(ticks_using_item(&mut world), Ok(100));
        world.using = true;
        assert_eq!(ticks_using_item_partial(&mut world, 0.5), Ok(100.5));
        world.using = true;
        assert_eq!(blocking_item(&mut world), Ok(Some("shield")));
    }

    #[test]
    fn item_swapped_during_duration_query_is_not_reread() {
        // Horizon/vanilla retains the one item stack read at
        // entry: its delay decides eligibility and that same
        // stack is handed back, even if use-item storage is
        // swapped for a non-blocking item during the virtual
        // duration query.  Rereading storage for the result
        // would hand back the swapped-in item instead.
        let mut world = MutatingWorld {
            using: true,
            item: "shield",
            stop_on_duration: false,
            swap_on_duration: true,
        };
        assert_eq!(blocking_item(&mut world), Ok(Some("shield")));
        assert_eq!(world.item, "apple");
    }

    /// World whose use-item storage changes on every read, as an
    /// interior-mutable holder swapped between reads would: only
    /// the first read is the blocking shield, later reads are a
    /// non-blocking apple.
    struct SwappingReadsWorld {
        reads: std::cell::Cell<u32>,
        duration_item: Option<&'static str>,
    }

    impl ItemUseWorld for SwappingReadsWorld {
        type Error = Infallible;
        type Item = &'static str;
        type ItemType = &'static str;

        fn using_item(&mut self) -> Result<bool, Self::Error> {
            Ok(true)
        }
        fn use_item(&self) -> Self::Item {
            let read = self.reads.get();
            self.reads.set(read + 1);
            if read == 0 { "shield" } else { "apple" }
        }
        fn blocking_delay(&self, item: Self::Item) -> Option<i32> {
            (item == "shield").then_some(5)
        }
        fn item_type(&self, item: Self::Item) -> Self::ItemType {
            item
        }
        fn use_duration(
            &mut self,
            item_type: Self::ItemType,
            item: Self::Item,
        ) -> Result<i32, Self::Error> {
            // Type and stack must be the retained shield, not a
            // reread apple (whose duration here would also fail
            // the retained 5-tick delay).
            assert_eq!(item_type, "shield");
            self.duration_item = Some(item);
            Ok(100)
        }
        fn remaining_ticks(&self) -> i32 {
            0
        }
        fn remaining_ticks_virtual(&mut self) -> Result<i32, Self::Error> {
            Ok(0)
        }
    }

    #[test]
    fn blocking_item_reads_use_item_storage_exactly_once() {
        // One snapshot: delay, type, duration argument, and the
        // returned item are all the shield read at entry, however
        // storage would read afterwards.
        let mut world = SwappingReadsWorld {
            reads: std::cell::Cell::new(0),
            duration_item: None,
        };
        assert_eq!(blocking_item(&mut world), Ok(Some("shield")));
        assert_eq!(world.reads.get(), 1);
        assert_eq!(world.duration_item, Some("shield"));
    }

    /// World whose item counts its own clones, so a query that
    /// clones the retained stack only to discard it is visible.
    struct CloneCountingWorld {
        clones: std::rc::Rc<std::cell::Cell<u32>>,
        delay: Option<i32>,
        remaining: i32,
    }

    struct CloneCountedItem(std::rc::Rc<std::cell::Cell<u32>>);

    impl Clone for CloneCountedItem {
        fn clone(&self) -> Self {
            self.0.set(self.0.get() + 1);
            Self(std::rc::Rc::clone(&self.0))
        }
    }

    impl ItemUseWorld for CloneCountingWorld {
        type Error = Infallible;
        type Item = CloneCountedItem;
        type ItemType = ();

        fn using_item(&mut self) -> Result<bool, Self::Error> {
            Ok(true)
        }
        fn use_item(&self) -> Self::Item {
            // Construction of the retained stack, not a clone.
            CloneCountedItem(std::rc::Rc::clone(&self.clones))
        }
        fn blocking_delay(&self, _item: Self::Item) -> Option<i32> {
            self.delay
        }
        fn item_type(&self, _item: Self::Item) -> Self::ItemType {}
        fn use_duration(
            &mut self,
            _item_type: Self::ItemType,
            _item: Self::Item,
        ) -> Result<i32, Self::Error> {
            Ok(100)
        }
        fn remaining_ticks(&self) -> i32 {
            self.remaining
        }
        fn remaining_ticks_virtual(&mut self) -> Result<i32, Self::Error> {
            Ok(self.remaining)
        }
    }

    #[test]
    fn is_blocking_moves_item_into_duration_query_instead_of_cloning_it() {
        // Regression: `is_blocking` used to run the retained-item
        // query and discard its result, cloning the stack for the
        // delay, type, and duration reads (3 clones) although the
        // duration read can take the retained stack by move when
        // nothing is handed back (2 clones), eligible or not.
        // `blocking_item` still clones for the duration read so
        // the retained stack itself is handed back (3 clones),
        // and a non-blocking item still stops after the delay
        // read (1 clone) on either query.
        let world = |delay, remaining| CloneCountingWorld {
            clones: std::rc::Rc::new(std::cell::Cell::new(0)),
            delay,
            remaining,
        };
        // Eligible: elapsed 100 >= delay 5.
        let mut w = world(Some(5), 0);
        assert_eq!(is_blocking(&mut w), Ok(true));
        assert_eq!(w.clones.get(), 2);
        // Not eligible: elapsed 0 < delay 5.
        let mut w = world(Some(5), 100);
        assert_eq!(is_blocking(&mut w), Ok(false));
        assert_eq!(w.clones.get(), 2);
        // Retained-item query, eligible and not.
        let mut w = world(Some(5), 0);
        assert!(matches!(blocking_item(&mut w), Ok(Some(_))));
        assert_eq!(w.clones.get(), 3);
        let mut w = world(Some(5), 100);
        assert!(matches!(blocking_item(&mut w), Ok(None)));
        assert_eq!(w.clones.get(), 3);
        // No blocking component: delay read only.
        let mut w = world(None, 0);
        assert_eq!(is_blocking(&mut w), Ok(false));
        assert_eq!(w.clones.get(), 1);
        let mut w = world(None, 0);
        assert!(matches!(blocking_item(&mut w), Ok(None)));
        assert_eq!(w.clones.get(), 1);
    }

    /// World whose duration query stops the use and whose
    /// remaining-ticks query then errors, as a query against a
    /// stopped use may.
    struct StopsThenErrorsWorld {
        using: bool,
        remaining_called: bool,
    }

    impl ItemUseWorld for StopsThenErrorsWorld {
        type Error = ();
        type Item = &'static str;
        type ItemType = ();

        fn using_item(&mut self) -> Result<bool, Self::Error> {
            Ok(self.using)
        }
        fn use_item(&self) -> Self::Item {
            "shield"
        }
        fn blocking_delay(&self, _item: Self::Item) -> Option<i32> {
            Some(0)
        }
        fn item_type(&self, _item: Self::Item) -> Self::ItemType {}
        fn use_duration(
            &mut self,
            _item_type: Self::ItemType,
            _item: Self::Item,
        ) -> Result<i32, Self::Error> {
            self.using = false;
            Ok(100)
        }
        fn remaining_ticks(&self) -> i32 {
            0
        }
        fn remaining_ticks_virtual(&mut self) -> Result<i32, Self::Error> {
            self.remaining_called = true;
            Err(())
        }
    }

    #[test]
    fn stopped_use_still_queries_remaining_ticks_and_propagates_error() {
        // No `using_item` recheck between the queries: the
        // virtual remaining query runs even though the duration
        // query stopped the use, and its error propagates.
        let mut world = StopsThenErrorsWorld {
            using: true,
            remaining_called: false,
        };
        assert_eq!(ticks_using_item(&mut world), Err(()));
        assert!(world.remaining_called);
    }
}
