//! ItemStack finish-use component effects over shared stack storage. The copy
//! captured before the item handler determines both remainder and cooldown.
//!
//! Horizon copy first: `finish`/`after_use` below are the copied
//! `ItemStack.finishUsingItem` ordering (remainder conversion, then
//! use-cooldown). Bedrock harmonization is `bedrock_after_use` below: the
//! live server keeps stacks as name/count/meta rows, not shared
//! `StackRef`s, so it supplies the pre-use count, the post-use count, the
//! creative (`infinite_materials`) fact, whether the consumable plan
//! carries a `minecraft:use_remainder`, and the plan's cooldown ticks;
//! the decision itself still runs through the copied `after_use` core
//! over interned item ids (a definitional no-op — empty original, or
//! neither component present — returns the empty outcome directly,
//! without building the interned stacks), so there is one owner of
//! the placement/cooldown rules: an empty captured original carries
//! neither component, no remainder
//! for infinite materials or when the count did not actually
//! decrease, remainder replaces an emptied hand, otherwise it is an
//! extra item, and the cooldown applies after the remainder either way.
//!
//! Wiring honesty: `bedrock_after_use` (plus `BedrockRemainderPlacement`)
//! is the only production-wired surface here — `src/server.rs::
//! apply_after_use` calls it on eat/drink completion and executes the
//! placement/cooldown. The generic `AfterUseWorld`/`after_use` core is
//! crate-private and reached only through that boundary; `finish` has
//! no caller at all and is kept crate-private as copied Horizon parity,
//! not as a live entry point.
use crate::{
    component_patch::Prototype,
    item_cooldowns::UseCooldown,
    item_stack_refs::{ItemStacks, StackRef},
    item_stack_storage::ItemStackData,
    item_template::{ItemTemplate, ValidationRules},
    use_remainder,
};
pub(crate) trait AfterUseWorld<I, K, V>: ValidationRules<I, K, V> {
    type Error;
    type Level;
    type Group;
    fn remainder(&self, stack: &ItemStackData<I, K, V>) -> Option<ItemTemplate<I, K, V>>;
    fn cooldown(&self, stack: &ItemStackData<I, K, V>) -> Option<UseCooldown<Self::Group>>;
    fn prototype(&self, item: I) -> Prototype<K, V>;
    fn finish_item(
        &mut self,
        stack: StackRef<I, K, V>,
        level: Self::Level,
    ) -> Result<StackRef<I, K, V>, Self::Error>;
    fn infinite_materials(&mut self) -> Result<bool, Self::Error>;
    fn extra_item(&mut self, stack: StackRef<I, K, V>) -> Result<(), Self::Error>;
    fn apply_cooldown(
        &mut self,
        component: UseCooldown<Self::Group>,
        original: StackRef<I, K, V>,
    ) -> Result<(), Self::Error>;
}
#[allow(dead_code)] // caller-less Horizon parity, see header
pub(crate) fn finish<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, W: AfterUseWorld<I, K, V>>(
    stacks: &ItemStacks<I, K, V>,
    world: &mut W,
    stack: StackRef<I, K, V>,
    level: W::Level,
) -> Result<StackRef<I, K, V>, W::Error> {
    let original = stacks.copy(&stack);
    let result = world.finish_item(stack, level)?;
    after_use(stacks, world, result, original)
}
pub(crate) fn after_use<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, W: AfterUseWorld<I, K, V>>(
    stacks: &ItemStacks<I, K, V>,
    world: &mut W,
    result: StackRef<I, K, V>,
    original: StackRef<I, K, V>,
) -> Result<StackRef<I, K, V>, W::Error> {
    // Horizon reads both components off the captured copy, and an
    // empty stack's component `get` returns null for either: an
    // empty original starts no remainder conversion (not even the
    // infinite-materials lookup) and no cooldown, whatever a world
    // would report for it. Snapshot the captured data first (a
    // cheap copy-on-write clone) so no read borrow of `original`
    // is held across the world callbacks: a callback touching an
    // alias of the captured stack would otherwise panic on the
    // outstanding borrow, and the count/components deciding the
    // conversion must stay the captured ones either way.
    let captured = original.read().clone();
    let (remainder, cooldown) = if captured.is_empty() {
        (None, None)
    } else {
        (world.remainder(&captured), world.cooldown(&captured))
    };
    let count = captured.count();
    // The use already completed, so its cooldown applies after the
    // remainder step either way (Horizon's conversion cannot fail:
    // the extra item is dropped if it does not fit). A remainder
    // failure here — the infinite-materials lookup or extra-item
    // delivery — must not skip the cooldown; it is still the error
    // propagated to the caller.
    let conversion = if let Some(template) = remainder {
        match world.infinite_materials() {
            Ok(infinite) => use_remainder::convert_with(
                world,
                result,
                count,
                infinite,
                |world| {
                    template
                        .create(stacks, world.prototype(template.item()), world)
                        .0
                },
                |world, extra| world.extra_item(extra),
            ),
            Err(error) => Err(error),
        }
    } else {
        Ok(result)
    };
    let cooldown_result = match cooldown {
        Some(cooldown) => world.apply_cooldown(cooldown, original),
        None => Ok(()),
    };
    match conversion {
        Err(error) => Err(error),
        Ok(result) => cooldown_result.map(|()| result),
    }
}

/// Where a Bedrock use-remainder lands, per the copied conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockRemainderPlacement {
    /// The used stack emptied: the remainder is the new held stack.
    InHand,
    /// The used stack remains: the remainder is an extra item for the
    /// inventory (drop the leftover, as with any extra item).
    Extra,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedrockAfterUseOutcome {
    pub remainder: Option<BedrockRemainderPlacement>,
    /// Cooldown ticks to start for the used item (0 = none).
    pub cooldown_ticks: i64,
}

const BEDROCK_AIR: u32 = 0;
const BEDROCK_USED: u32 = 1;
const BEDROCK_REMAINDER: u32 = 2;

struct BedrockAfterUseWorld {
    has_remainder: bool,
    cooldown_seconds: f32,
    /// Exact plan cooldown ticks. The component above only gates
    /// whether a cooldown applies (via the copied core); recovering
    /// the duration from f32 seconds through `UseCooldown::ticks`
    /// would saturate at `i32::MAX` and lose the caller's i64 value.
    cooldown_ticks: i64,
    infinite_materials: bool,
    extra_remainder: bool,
    applied_cooldown_ticks: i64,
}

impl ValidationRules<u32, u8, u8> for BedrockAfterUseWorld {
    type ContentsError = ();
    fn has_max_damage(&self, _stack: &ItemStackData<u32, u8, u8>) -> bool {
        false
    }
    fn max_stack_size(&self, _stack: &ItemStackData<u32, u8, u8>) -> i32 {
        64
    }
    fn validate_contents(
        &self,
        _stack: &ItemStackData<u32, u8, u8>,
    ) -> Result<(), ()> {
        Ok(())
    }
}

impl AfterUseWorld<u32, u8, u8> for BedrockAfterUseWorld {
    type Error = ();
    type Level = ();
    type Group = u32;
    fn remainder(
        &self,
        _stack: &ItemStackData<u32, u8, u8>,
    ) -> Option<ItemTemplate<u32, u8, u8>> {
        // Plan facts only: the copied core owns the empty-original
        // component rule and never asks here for an empty original.
        self.has_remainder.then(|| {
            ItemTemplate::new(
                BEDROCK_REMAINDER,
                BEDROCK_AIR,
                1,
                crate::component_patch::Patch::new([]),
            )
            .expect("remainder template is non-empty")
        })
    }
    fn cooldown(
        &self,
        _stack: &ItemStackData<u32, u8, u8>,
    ) -> Option<UseCooldown<u32>> {
        (self.cooldown_seconds > 0.0).then_some(
            UseCooldown {
                seconds: self.cooldown_seconds,
                group: None,
            },
        )
    }
    fn prototype(&self, _item: u32) -> Prototype<u8, u8> {
        Prototype::new([])
    }
    fn finish_item(
        &mut self,
        stack: StackRef<u32, u8, u8>,
        _level: (),
    ) -> Result<StackRef<u32, u8, u8>, ()> {
        Ok(stack)
    }
    fn infinite_materials(&mut self) -> Result<bool, ()> {
        Ok(self.infinite_materials)
    }
    fn extra_item(&mut self, _stack: StackRef<u32, u8, u8>) -> Result<(), ()> {
        self.extra_remainder = true;
        Ok(())
    }
    fn apply_cooldown(
        &mut self,
        _component: UseCooldown<u32>,
        _original: StackRef<u32, u8, u8>,
    ) -> Result<(), ()> {
        self.applied_cooldown_ticks = self.cooldown_ticks;
        Ok(())
    }
}

/// Bedrock finish-use decision, run through the copied `after_use` core.
/// `original_count` is the held count captured before the use handler,
/// `result_count` the held count after it (0 when the stack emptied;
/// a negative result is corrupt boundary data, not an emptied hand,
/// and yields no remainder); `cooldown_ticks` is the consumable
/// plan's completion cooldown.
pub fn bedrock_after_use(
    original_count: i32,
    result_count: i32,
    infinite_materials: bool,
    has_remainder: bool,
    cooldown_ticks: i64,
) -> BedrockAfterUseOutcome {
    // A legitimate consume leaves a result count >= 0 (absent
    // stack = 0). A negative result cannot be the emptied hand
    // the conversion replaces: treating it as empty would hand
    // the caller an InHand remainder to overwrite the held slot
    // with, a free item for corrupt data. Suppress only the
    // remainder; the cooldown of a completed use still applies.
    let has_remainder = has_remainder && result_count >= 0;
    // Definitional no-op: an empty captured original carries
    // neither component, and with no remainder component and no
    // positive cooldown there is nothing for the core to decide.
    // Returning here skips building the interned stacks (several
    // `Rc<RefCell<_>>` allocations) on every plain food/drink
    // completion, which is the common wired case.
    if original_count <= 0 || (!has_remainder && cooldown_ticks <= 0) {
        return BedrockAfterUseOutcome {
            remainder: None,
            cooldown_ticks: 0,
        };
    }
    let stacks = ItemStacks::<u32, u8, u8>::new(BEDROCK_AIR);
    let original = stacks.create(BEDROCK_USED, original_count, Prototype::new([]));
    let result = if result_count > 0 {
        stacks.create(BEDROCK_USED, result_count, Prototype::new([]))
    } else {
        stacks.empty()
    };
    let mut world = BedrockAfterUseWorld {
        has_remainder,
        // The component stores seconds; Bedrock plan ticks convert at
        // 20 ticks/second (chorus fruit: 20 ticks = 1.0s exactly).
        cooldown_seconds: cooldown_ticks.max(0) as f32 / 20.0,
        cooldown_ticks: cooldown_ticks.max(0),
        infinite_materials,
        extra_remainder: false,
        applied_cooldown_ticks: 0,
    };
    let result = after_use(&stacks, &mut world, result, original)
        .expect("bedrock after-use world is infallible");
    let remainder = if world.extra_remainder {
        Some(BedrockRemainderPlacement::Extra)
    } else if result.read().item() == BEDROCK_REMAINDER {
        Some(BedrockRemainderPlacement::InHand)
    } else {
        None
    };
    BedrockAfterUseOutcome {
        remainder,
        cooldown_ticks: world.applied_cooldown_ticks,
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    #[test]
    fn remainder_placement_and_cooldown_follow_horizon() {
        // Last stew eaten: bowl replaces the emptied hand.
        assert_eq!(
            bedrock_after_use(1, 0, false, true, 0),
            BedrockAfterUseOutcome {
                remainder: Some(BedrockRemainderPlacement::InHand),
                cooldown_ticks: 0,
            }
        );
        // Stack remains: bowl is an extra item.
        assert_eq!(
            bedrock_after_use(3, 2, false, true, 0).remainder,
            Some(BedrockRemainderPlacement::Extra)
        );
        // Creative (infinite materials): no remainder, but the chorus
        // cooldown still starts.
        assert_eq!(
            bedrock_after_use(1, 1, true, true, 20),
            BedrockAfterUseOutcome {
                remainder: None,
                cooldown_ticks: 20,
            }
        );
        // Count did not decrease (nothing actually consumed): no
        // remainder even outside creative.
        assert_eq!(
            bedrock_after_use(2, 2, false, true, 0).remainder,
            None
        );
        // No remainder component: nothing lands, cooldown unaffected.
        assert_eq!(
            bedrock_after_use(1, 0, false, false, 20),
            BedrockAfterUseOutcome {
                remainder: None,
                cooldown_ticks: 20,
            }
        );
        // An empty captured original has no components in Horizon:
        // supplied plan facts alone start neither remainder nor
        // cooldown. A non-empty original whose count did not
        // decrease still starts its cooldown, as above.
        for original_count in [0, -1] {
            assert_eq!(
                bedrock_after_use(original_count, 0, false, true, 20),
                BedrockAfterUseOutcome {
                    remainder: None,
                    cooldown_ticks: 0,
                }
            );
        }
        assert_eq!(
            bedrock_after_use(2, 2, false, true, 20).cooldown_ticks,
            20
        );
    }

    #[test]
    fn cooldown_ticks_are_preserved_exactly() {
        // Wired plan values (chorus fruit 20, wind charge 10, goat
        // horn 140) and odd tick counts survive the seconds-based
        // component gate unchanged.
        for ticks in [1, 7, 10, 20, 140] {
            assert_eq!(
                bedrock_after_use(1, 0, false, false, ticks)
                    .cooldown_ticks,
                ticks
            );
        }
        // Beyond i32 the old f32-seconds -> ticks() recovery
        // saturated; the caller's exact i64 duration is kept.
        let large = i64::from(i32::MAX) + 20;
        assert_eq!(
            bedrock_after_use(1, 0, false, true, large),
            BedrockAfterUseOutcome {
                remainder: Some(BedrockRemainderPlacement::InHand),
                cooldown_ticks: large,
            }
        );
        // A negative plan duration is no cooldown, never a
        // negative start.
        assert_eq!(
            bedrock_after_use(1, 0, false, true, -20),
            BedrockAfterUseOutcome {
                remainder: Some(BedrockRemainderPlacement::InHand),
                cooldown_ticks: 0,
            }
        );
    }

    #[test]
    fn placement_edges_match_the_wired_caller() {
        // Creative with an emptied-looking result: infinite
        // materials still create no remainder, cooldown applies.
        assert_eq!(
            bedrock_after_use(1, 0, true, true, 20),
            BedrockAfterUseOutcome {
                remainder: None,
                cooldown_ticks: 20,
            }
        );
        // A decrease larger than one still yields exactly one
        // extra remainder, and a grown result yields none.
        assert_eq!(
            bedrock_after_use(64, 1, false, true, 0).remainder,
            Some(BedrockRemainderPlacement::Extra)
        );
        assert_eq!(
            bedrock_after_use(2, 3, false, true, 20),
            BedrockAfterUseOutcome {
                remainder: None,
                cooldown_ticks: 20,
            }
        );
        // A negative result count is corrupt boundary data, not
        // the emptied hand (0) the remainder replaces: no InHand
        // or Extra remainder is granted for it, while the
        // completed use's cooldown still starts. The legitimate
        // emptied hand above (result 0) keeps its InHand bowl.
        for result_count in [-1, i32::MIN] {
            assert_eq!(
                bedrock_after_use(1, result_count, false, true, 20),
                BedrockAfterUseOutcome {
                    remainder: None,
                    cooldown_ticks: 20,
                }
            );
            assert_eq!(
                bedrock_after_use(3, result_count, false, true, 0)
                    .remainder,
                None
            );
        }
    }

    #[test]
    fn noop_inputs_return_the_empty_outcome() {
        // The allocation-free fast path must agree with the core:
        // an empty/corrupt original carries neither component
        // even when the plan supplies both, and a real consume
        // with neither component (or only a suppressed remainder
        // for a negative result, and no positive cooldown) lands
        // nothing and starts no cooldown.
        let empty = BedrockAfterUseOutcome {
            remainder: None,
            cooldown_ticks: 0,
        };
        for original_count in [0, -1, i32::MIN] {
            assert_eq!(
                bedrock_after_use(original_count, 0, false, true, 20),
                empty
            );
        }
        assert_eq!(bedrock_after_use(64, 0, false, false, 0), empty);
        assert_eq!(bedrock_after_use(64, 63, true, false, -5), empty);
        assert_eq!(bedrock_after_use(1, -1, false, true, 0), empty);
        // Just outside the fast path the core still decides: a
        // lone cooldown applies, and a lone remainder replaces
        // the emptied hand.
        assert_eq!(
            bedrock_after_use(1, 0, false, false, 1).cooldown_ticks,
            1
        );
        assert_eq!(
            bedrock_after_use(1, 0, false, true, 0).remainder,
            Some(BedrockRemainderPlacement::InHand)
        );
    }

    /// World whose remainder step fails, either at the
    /// infinite-materials lookup or at extra-item delivery.
    struct FailingRemainderWorld {
        fail_infinite_lookup: bool,
        cooldown_applied: bool,
    }

    impl ValidationRules<u32, u8, u8> for FailingRemainderWorld {
        type ContentsError = ();
        fn has_max_damage(&self, _stack: &ItemStackData<u32, u8, u8>) -> bool {
            false
        }
        fn max_stack_size(&self, _stack: &ItemStackData<u32, u8, u8>) -> i32 {
            64
        }
        fn validate_contents(
            &self,
            _stack: &ItemStackData<u32, u8, u8>,
        ) -> Result<(), ()> {
            Ok(())
        }
    }

    impl AfterUseWorld<u32, u8, u8> for FailingRemainderWorld {
        type Error = &'static str;
        type Level = ();
        type Group = u32;
        fn remainder(
            &self,
            _stack: &ItemStackData<u32, u8, u8>,
        ) -> Option<ItemTemplate<u32, u8, u8>> {
            Some(
                ItemTemplate::new(
                    BEDROCK_REMAINDER,
                    BEDROCK_AIR,
                    1,
                    crate::component_patch::Patch::new([]),
                )
                .expect("remainder template is non-empty"),
            )
        }
        fn cooldown(
            &self,
            _stack: &ItemStackData<u32, u8, u8>,
        ) -> Option<UseCooldown<u32>> {
            Some(UseCooldown {
                seconds: 1.0,
                group: None,
            })
        }
        fn prototype(&self, _item: u32) -> Prototype<u8, u8> {
            Prototype::new([])
        }
        fn finish_item(
            &mut self,
            stack: StackRef<u32, u8, u8>,
            _level: (),
        ) -> Result<StackRef<u32, u8, u8>, &'static str> {
            Ok(stack)
        }
        fn infinite_materials(&mut self) -> Result<bool, &'static str> {
            if self.fail_infinite_lookup {
                Err("infinite materials lookup failed")
            } else {
                Ok(false)
            }
        }
        fn extra_item(
            &mut self,
            _stack: StackRef<u32, u8, u8>,
        ) -> Result<(), &'static str> {
            Err("extra item delivery failed")
        }
        fn apply_cooldown(
            &mut self,
            _component: UseCooldown<u32>,
            _original: StackRef<u32, u8, u8>,
        ) -> Result<(), &'static str> {
            self.cooldown_applied = true;
            Ok(())
        }
    }

    #[test]
    fn empty_original_carries_neither_component() {
        // FailingRemainderWorld reports both components
        // unconditionally and fails every remainder step; an empty
        // captured original (canonical empty, or a zero-count used
        // stack) must still start neither conversion nor cooldown,
        // as Horizon's component `get` on an empty stack is null.
        for zero_count in [false, true] {
            let stacks = ItemStacks::<u32, u8, u8>::new(BEDROCK_AIR);
            let original = if zero_count {
                stacks.create(BEDROCK_USED, 0, Prototype::new([]))
            } else {
                stacks.empty()
            };
            let mut world = FailingRemainderWorld {
                fail_infinite_lookup: true,
                cooldown_applied: false,
            };
            let result =
                after_use(&stacks, &mut world, stacks.empty(), original)
                    .expect("empty original converts nothing");
            assert_eq!(result.read().item(), BEDROCK_AIR);
            assert!(!world.cooldown_applied);
        }
    }

    #[test]
    fn remainder_failure_still_applies_cooldown_and_propagates() {
        // The use completed (3 -> 2, so the remainder is an extra
        // item): whichever remainder step fails, the error reaches
        // the caller but the completed use's cooldown still starts,
        // as in Horizon where conversion cannot fail.
        for (fail_infinite_lookup, expected) in [
            (false, "extra item delivery failed"),
            (true, "infinite materials lookup failed"),
        ] {
            let stacks = ItemStacks::<u32, u8, u8>::new(BEDROCK_AIR);
            let original =
                stacks.create(BEDROCK_USED, 3, Prototype::new([]));
            let result =
                stacks.create(BEDROCK_USED, 2, Prototype::new([]));
            let mut world = FailingRemainderWorld {
                fail_infinite_lookup,
                cooldown_applied: false,
            };
            assert_eq!(
                after_use(&stacks, &mut world, result, original).err(),
                Some(expected)
            );
            assert!(world.cooldown_applied);
        }
    }

    /// World whose remainder query empties an alias of the captured
    /// original, and whose cooldown query is faithful to the stack
    /// it is handed (an empty stack reports no cooldown).
    struct MutatingQueryWorld {
        alias: StackRef<u32, u8, u8>,
        cooldown_saw_count: std::cell::Cell<i32>,
        extra_delivered: bool,
        cooldown_applied: bool,
    }

    impl ValidationRules<u32, u8, u8> for MutatingQueryWorld {
        type ContentsError = ();
        fn has_max_damage(&self, _stack: &ItemStackData<u32, u8, u8>) -> bool {
            false
        }
        fn max_stack_size(&self, _stack: &ItemStackData<u32, u8, u8>) -> i32 {
            64
        }
        fn validate_contents(
            &self,
            _stack: &ItemStackData<u32, u8, u8>,
        ) -> Result<(), ()> {
            Ok(())
        }
    }

    impl AfterUseWorld<u32, u8, u8> for MutatingQueryWorld {
        type Error = ();
        type Level = ();
        type Group = u32;
        fn remainder(
            &self,
            stack: &ItemStackData<u32, u8, u8>,
        ) -> Option<ItemTemplate<u32, u8, u8>> {
            assert_eq!(stack.count(), 3);
            // Empty the captured original through its alias while
            // the query runs: no read borrow of it may be held
            // across this callback, or this write panics.
            self.alias.write().count = 0;
            Some(
                ItemTemplate::new(
                    BEDROCK_REMAINDER,
                    BEDROCK_AIR,
                    1,
                    crate::component_patch::Patch::new([]),
                )
                .expect("remainder template is non-empty"),
            )
        }
        fn cooldown(
            &self,
            stack: &ItemStackData<u32, u8, u8>,
        ) -> Option<UseCooldown<u32>> {
            self.cooldown_saw_count.set(stack.count());
            (!stack.is_empty()).then_some(UseCooldown {
                seconds: 1.0,
                group: None,
            })
        }
        fn prototype(&self, _item: u32) -> Prototype<u8, u8> {
            Prototype::new([])
        }
        fn finish_item(
            &mut self,
            stack: StackRef<u32, u8, u8>,
            _level: (),
        ) -> Result<StackRef<u32, u8, u8>, ()> {
            Ok(stack)
        }
        fn infinite_materials(&mut self) -> Result<bool, ()> {
            Ok(false)
        }
        fn extra_item(
            &mut self,
            _stack: StackRef<u32, u8, u8>,
        ) -> Result<(), ()> {
            self.extra_delivered = true;
            Ok(())
        }
        fn apply_cooldown(
            &mut self,
            _component: UseCooldown<u32>,
            _original: StackRef<u32, u8, u8>,
        ) -> Result<(), ()> {
            self.cooldown_applied = true;
            Ok(())
        }
    }

    #[test]
    fn component_queries_run_on_the_captured_snapshot() {
        // Captured original 3, result 2: the remainder query
        // empties the original through an alias, but both
        // component queries and the conversion count must stay
        // the captured 3 — the cooldown query still sees a
        // non-empty stack and the decrease 3 -> 2 still delivers
        // the extra remainder.
        let stacks = ItemStacks::<u32, u8, u8>::new(BEDROCK_AIR);
        let original = stacks.create(BEDROCK_USED, 3, Prototype::new([]));
        let result = stacks.create(BEDROCK_USED, 2, Prototype::new([]));
        let mut world = MutatingQueryWorld {
            alias: original.clone(),
            cooldown_saw_count: std::cell::Cell::new(-1),
            extra_delivered: false,
            cooldown_applied: false,
        };
        let result = after_use(&stacks, &mut world, result, original)
            .expect("snapshot queries convert");
        assert_eq!(world.cooldown_saw_count.get(), 3);
        assert!(world.extra_delivered);
        assert!(world.cooldown_applied);
        assert_eq!(result.read().item(), BEDROCK_USED);
        assert_eq!(result.read().count(), 2);
    }
}
