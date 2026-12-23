//! Use-remainder conversion preserves stack identity and only creates a
//! remainder after an actual count decrease for a finite-material actor.
//!
//! Horizon copy first: the two functions below are the copied conversion
//! ordering — infinite materials or a count that did not decrease returns
//! the used stack without creating anything; an emptied used stack is
//! replaced by the remainder; otherwise the remainder is handed to the
//! extra-item sink and the used stack stays in hand.
//!
//! Bedrock harmonization lives at the caller boundary, not in a second
//! decision here: `src/server.rs::apply_after_use` supplies the pre-use
//! count, post-use held count, creative fact and the consumable plan's
//! remainder name to `item_after_use::bedrock_after_use`, which runs
//! `after_use` over interned ids and reaches `convert_with` below. One
//! guards sit in the conversion itself: an empty created remainder
//! (the template layer returns canonical empty when creation
//! validation fails, and `after_use` discards that error) is never
//! delivered as an extra item or swapped into the hand — extra-item
//! sinks that record placement by the call itself would otherwise
//! report a phantom remainder placement for nothing. Likewise a
//! created remainder that aliases the held stack itself is not a
//! distinct remainder and must not be delivered as an extra copy of
//! the hand, and if the shared-world creation callback refilled the
//! hand back to (or beyond) the original count the decrease no
//! longer exists, so no remainder is owed — with any excess beyond
//! the original count trimmed, so creation cannot grow the hand
//! for free; placement (in hand vs extra) is likewise
//! decided by the hand's emptiness at entry, so creation cannot flip
//! it by emptying or resurrecting the hand, and creation draining
//! the remaining hand below its entry count, or partially refilling
//! it below the original count, is undone — template
//! creation cannot consume the used stack, so a drained hand would
//! otherwise be returned emptied/shrunk beside the extra remainder,
//! swallowing items no remainder was owed for, and the extra-item
//! sink likewise cannot drain or grow the remaining hand: delivery, whether
//! it succeeds or fails, leaves the used stack at its entry count
//! beside the delivered remainder. The server only executes
//! the resulting placement (remainder in the held
//! slot, or extra item through `give_or_drop`); it does not re-decide
//! whether a remainder exists. The Bedrock plan currently carries the
//! remainder as a name only, so the placed stack is count 1 / meta 0 —
//! a component-bearing remainder template is not represented on that
//! boundary yet. An empty hand's polluted raw count (air carrying a
//! raw count, or a negative ghost) is likewise re-zeroed on entry
//! and after creation: the count view hides it at 0, so view-only
//! guards would leave it on the shared canonical EMPTY for
//! snapshot/rollback to read.
use crate::item_stack_refs::StackRef;

pub fn convert<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, E>(
    stack: StackRef<I, K, V>,
    original_count: i32,
    infinite_materials: bool,
    create: impl FnOnce() -> StackRef<I, K, V>,
    extra: impl FnOnce(StackRef<I, K, V>) -> Result<(), E>,
) -> Result<StackRef<I, K, V>, E> {
    convert_with(
        &mut (),
        stack,
        original_count,
        infinite_materials,
        |()| create(),
        |(), remainder| extra(remainder),
    )
}
/// Variant for creation and extra-item effects that share one mutable world.
/// The world is borrowed only for the current callback.
pub fn convert_with<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, E, W>(
    world: &mut W,
    stack: StackRef<I, K, V>,
    original_count: i32,
    infinite_materials: bool,
    create: impl FnOnce(&mut W) -> StackRef<I, K, V>,
    extra: impl FnOnce(&mut W, StackRef<I, K, V>) -> Result<(), E>,
) -> Result<StackRef<I, K, V>, E> {
    // One snapshot for the gate and the placement/drain guards
    // below: no callback runs between them, so re-reading the hand
    // would only repeat the same borrow. Emptiness is the zero
    // count view (an empty stack views 0, a live one views its raw
    // count), so no separate emptiness check is needed. A raw
    // count differing from the view is a polluted empty (air
    // carrying a raw count, or a negative ghost): re-zero it here
    // so even the early return below cannot hand the ghost back
    // on the shared canonical EMPTY.
    let (entry_count, entry_raw) = {
        let hand = stack.read();
        (hand.count(), hand.count)
    };
    if entry_raw != entry_count {
        stack.write().count = entry_count;
    }
    let hand_was_empty = entry_count == 0;
    if infinite_materials || entry_count >= original_count {
        return Ok(stack);
    }
    // Placement is decided by the hand at entry, as in the copied
    // conversion where template creation cannot touch the hand.
    // Snapshotting emptiness here stops a shared-world creation
    // callback from flipping it: emptying a remaining hand would
    // swap the remainder in and swallow that stack instead of
    // delivering an extra item, and resurrecting an emptied hand
    // would deliver the remainder as an extra copy beside it
    // instead of replacing it.
    let remainder = create(world);
    // Template creation cannot touch the hand in the copied
    // conversion; a shared-world creation callback draining the
    // remaining hand below its entry count would swallow those
    // items (returned emptied/shrunk beside the extra remainder,
    // or lost entirely when the created remainder is empty/aliased
    // and nothing is delivered), and partially refilling it below
    // the original count would duplicate items beside the extra
    // remainder. Undo both deviations; only a refill back to the
    // original count is left for the decrease re-check below,
    // which cancels the remainder instead. A refill beyond the
    // original count is trimmed back to it before that re-check:
    // left alone it would cancel the remainder and still grow the
    // hand past what it held before use, creating items for free.
    let (after_create, after_raw) = {
        let hand = stack.read();
        (hand.count(), hand.count)
    };
    if after_create > original_count {
        stack.write().count = original_count;
    } else if after_create < entry_count
        || (entry_count < after_create && after_create < original_count)
    {
        stack.write().count = entry_count;
    } else if after_raw != after_create {
        // Creation polluted an empty (air) hand's raw count, which
        // the count view hides at 0: re-zero the ghost instead of
        // leaving it on the shared canonical EMPTY.
        stack.write().count = after_create;
    }
    if remainder.same_reference(&stack) || remainder.read().is_empty() {
        return Ok(stack);
    }
    // Creation shares the mutable world in this variant, unlike the
    // copied template creation; re-check the decrease it was owed
    // for. The guard above leaves the hand at its entry count
    // unless creation refilled it to the original count (an
    // over-refill trimmed back to it), so the post-creation view
    // already decides this without re-borrowing the hand. An
    // emptied hand (count 0 < original) still takes the remainder
    // below.
    if after_create >= original_count {
        return Ok(stack);
    }
    if hand_was_empty {
        return Ok(remainder);
    }
    // Delivery shares the mutable world too, and in the copied
    // conversion handing over the extra item cannot consume or
    // grow the used stack. A sink draining the remaining hand
    // would swallow it beside the delivered remainder, and one
    // growing it would duplicate items beside that remainder, so
    // undo either deviation whether delivery succeeds or fails;
    // the error still propagates.
    let delivered = extra(world, remainder);
    if stack.read().count() != entry_count {
        stack.write().count = entry_count;
    }
    delivered?;
    Ok(stack)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{component_patch::Prototype, item_stack_refs::ItemStacks};

    // Same interned-id instantiation the Bedrock boundary uses:
    // 0 = air, 1 = used item, 2 = remainder.
    fn stacks() -> ItemStacks<u32, u8, i64> {
        ItemStacks::new(0)
    }

    #[test]
    fn infinite_materials_and_no_decrease_create_nothing() {
        let stacks = stacks();
        // Creative: even an emptied-looking result keeps the used stack
        // and never creates a remainder.
        let used = stacks.create(1, 1, Prototype::new([]));
        let result = convert::<u32, u8, i64, ()>(
            used.clone(),
            1,
            true,
            || panic!("remainder must not be created"),
            |_| panic!("extra item must not be delivered"),
        )
        .expect("infallible");
        assert!(result.same_reference(&used));

        // Finite materials but the count did not decrease (equal or
        // grown): still no remainder.
        for result_count in [2, 3] {
            let used = stacks.create(1, result_count, Prototype::new([]));
            let result = convert::<u32, u8, i64, ()>(
                used.clone(),
                2,
                false,
                || panic!("remainder must not be created"),
                |_| panic!("extra item must not be delivered"),
            )
            .expect("infallible");
            assert!(result.same_reference(&used));
            assert_eq!(result.read().count(), result_count);
        }
    }

    #[test]
    fn emptied_hand_is_replaced_by_the_remainder() {
        let stacks = stacks();
        let remainder = stacks.create(2, 1, Prototype::new([]));
        let created = remainder.clone();
        let result = convert::<u32, u8, i64, ()>(
            stacks.empty(),
            1,
            false,
            move || created,
            |_| panic!("remainder replaces the hand, not an extra item"),
        )
        .expect("infallible");
        assert!(result.same_reference(&remainder));
        assert_eq!(result.read().item(), 2);
        assert_eq!(result.read().count(), 1);
    }

    #[test]
    fn remaining_stack_keeps_hand_and_remainder_is_extra() {
        let stacks = stacks();
        let used = stacks.create(1, 2, Prototype::new([]));
        let remainder = stacks.create(2, 1, Prototype::new([]));
        let created = remainder.clone();
        let mut extra_seen = None;
        let result = convert::<u32, u8, i64, ()>(
            used.clone(),
            3,
            false,
            move || created,
            |extra| {
                extra_seen = Some((extra.read().item(), extra.read().count()));
                Ok(())
            },
        )
        .expect("infallible");
        assert!(result.same_reference(&used));
        assert_eq!(result.read().count(), 2);
        assert_eq!(extra_seen, Some((2, 1)));
    }

    #[test]
    fn empty_created_remainder_is_never_delivered_or_swapped_in() {
        let stacks = stacks();
        // Remaining hand: an empty remainder (template creation
        // validation failure upstream) must not reach the extra
        // sink, whose call alone records an extra placement.
        let used = stacks.create(1, 2, Prototype::new([]));
        let empty = stacks.empty();
        let result = convert::<u32, u8, i64, ()>(
            used.clone(),
            3,
            false,
            move || empty,
            |_| panic!("empty remainder must not be delivered"),
        )
        .expect("infallible");
        assert!(result.same_reference(&used));

        // Emptied hand: the empty remainder does not replace it;
        // the used stack identity is preserved and nothing lands.
        let used = stacks.empty();
        let empty = stacks.create(2, 0, Prototype::new([]));
        let result = convert::<u32, u8, i64, ()>(
            used.clone(),
            1,
            false,
            move || empty,
            |_| panic!("empty remainder must not be delivered"),
        )
        .expect("infallible");
        assert!(result.same_reference(&used));
    }

    #[test]
    fn aliased_or_refilled_hand_creates_no_extra_remainder() {
        let stacks = stacks();
        // Creation returning the held stack itself is not a distinct
        // remainder: delivering it as extra would duplicate the hand.
        let used = stacks.create(1, 2, Prototype::new([]));
        let aliased = used.clone();
        let result = convert::<u32, u8, i64, ()>(
            used.clone(),
            3,
            false,
            move || aliased,
            |_| panic!("held stack must not be delivered as extra"),
        )
        .expect("infallible");
        assert!(result.same_reference(&used));
        assert_eq!(result.read().count(), 2);

        // Shared-world creation that refills the hand to the original
        // count removes the decrease the remainder was owed for.
        let used = stacks.create(1, 2, Prototype::new([]));
        let refill = used.clone();
        let remainder = stacks.create(2, 1, Prototype::new([]));
        let result = convert_with::<u32, u8, i64, (), ()>(
            &mut (),
            used.clone(),
            3,
            false,
            move |()| {
                refill.write().grow(1);
                remainder
            },
            |(), _| panic!("refilled hand is owed no remainder"),
        )
        .expect("infallible");
        assert!(result.same_reference(&used));
        assert_eq!(result.read().count(), 3);
    }

    #[test]
    fn creation_over_refill_is_trimmed_to_the_original_count() {
        let stacks = stacks();
        // Remaining hand (2 of 3): creation refilling it past the
        // original count cancels the remainder like a refill to
        // the original does, but the excess must not survive —
        // otherwise creation grows the hand beyond what it held
        // before use, creating items for free.
        let used = stacks.create(1, 2, Prototype::new([]));
        let refill = used.clone();
        let remainder = stacks.create(2, 1, Prototype::new([]));
        let result = convert_with::<u32, u8, i64, (), ()>(
            &mut (),
            used.clone(),
            3,
            false,
            move |()| {
                refill.write().grow(7);
                remainder
            },
            |(), _| panic!("over-refilled hand is owed no remainder"),
        )
        .expect("infallible");
        assert!(result.same_reference(&used));
        assert_eq!(result.read().count(), 3);

        // Same trim when the created remainder is empty and
        // nothing is delivered at all.
        let used = stacks.create(1, 2, Prototype::new([]));
        let refill = used.clone();
        let empty = stacks.empty();
        let result = convert_with::<u32, u8, i64, (), ()>(
            &mut (),
            used.clone(),
            3,
            false,
            move |()| {
                refill.write().grow(7);
                empty
            },
            |(), _| panic!("empty remainder must not be delivered"),
        )
        .expect("infallible");
        assert!(result.same_reference(&used));
        assert_eq!(result.read().count(), 3);
    }

    #[test]
    fn creation_cannot_flip_remainder_placement() {
        let stacks = stacks();
        // Remaining hand (2 of 3): creation emptying it must not
        // swap the remainder into the hand and swallow the stack;
        // the remainder owed at entry is still the extra item.
        let used = stacks.create(1, 2, Prototype::new([]));
        let drain = used.clone();
        let remainder = stacks.create(2, 1, Prototype::new([]));
        let mut extra_seen = None;
        let result = convert_with::<u32, u8, i64, (), ()>(
            &mut (),
            used.clone(),
            3,
            false,
            move |()| {
                drain.write().shrink(2);
                remainder
            },
            |(), extra| {
                extra_seen = Some((extra.read().item(), extra.read().count()));
                Ok(())
            },
        )
        .expect("infallible");
        assert!(result.same_reference(&used));
        assert_eq!(extra_seen, Some((2, 1)));

        // Emptied hand (0 of 3): creation resurrecting it below the
        // original count must not turn the in-hand remainder into
        // an extra copy beside the resurrected stack.
        let used = stacks.create(1, 0, Prototype::new([]));
        let resurrect = used.clone();
        let remainder = stacks.create(2, 1, Prototype::new([]));
        let created = remainder.clone();
        let result = convert_with::<u32, u8, i64, (), ()>(
            &mut (),
            used,
            3,
            false,
            move |()| {
                resurrect.write().grow(2);
                created
            },
            |(), _| panic!("in-hand remainder must not become an extra item"),
        )
        .expect("infallible");
        assert!(result.same_reference(&remainder));
        assert_eq!(result.read().item(), 2);
        assert_eq!(result.read().count(), 1);
    }

    #[test]
    fn creation_cannot_drain_the_remaining_hand() {
        let stacks = stacks();
        // Remaining hand (2 of 3): creation emptying it must not
        // swallow the used stack beside the extra remainder; the
        // hand is returned at its entry count.
        for drain in [2, 1] {
            let used = stacks.create(1, 2, Prototype::new([]));
            let drained = used.clone();
            let remainder = stacks.create(2, 1, Prototype::new([]));
            let mut extra_seen = None;
            let result = convert_with::<u32, u8, i64, (), ()>(
                &mut (),
                used.clone(),
                3,
                false,
                move |()| {
                    drained.write().shrink(drain);
                    remainder
                },
                |(), extra| {
                    extra_seen = Some((extra.read().item(), extra.read().count()));
                    Ok(())
                },
            )
            .expect("infallible");
            assert!(result.same_reference(&used));
            assert_eq!(result.read().count(), 2);
            assert_eq!(extra_seen, Some((2, 1)));
        }

        // Creation draining the hand and returning an empty
        // remainder delivers nothing, but still must not consume
        // the used stack.
        let used = stacks.create(1, 2, Prototype::new([]));
        let drained = used.clone();
        let empty = stacks.empty();
        let result = convert_with::<u32, u8, i64, (), ()>(
            &mut (),
            used.clone(),
            3,
            false,
            move |()| {
                drained.write().shrink(2);
                empty
            },
            |(), _| panic!("empty remainder must not be delivered"),
        )
        .expect("infallible");
        assert!(result.same_reference(&used));
        assert_eq!(result.read().count(), 2);
    }

    #[test]
    fn extra_delivery_cannot_drain_the_remaining_hand() {
        let stacks = stacks();
        // Remaining hand (2 of 3): the extra-item sink emptying it
        // must not swallow the used stack beside the delivered
        // remainder, and a failed delivery must not consume it
        // either — the hand stays at its entry count and the error
        // still propagates.
        for outcome in [Ok(()), Err("delivery failed")] {
            let used = stacks.create(1, 2, Prototype::new([]));
            let drain = used.clone();
            let remainder = stacks.create(2, 1, Prototype::new([]));
            let result = convert_with::<u32, u8, i64, &str, ()>(
                &mut (),
                used.clone(),
                3,
                false,
                move |()| remainder,
                move |(), _extra| {
                    drain.write().shrink(2);
                    outcome
                },
            );
            assert_eq!(used.read().count(), 2);
            match outcome {
                Ok(()) => {
                    let result = result.expect("delivery succeeded");
                    assert!(result.same_reference(&used));
                    assert_eq!(result.read().count(), 2);
                }
                Err(error) => assert_eq!(result.err(), Some(error)),
            }
        }
    }

    #[test]
    fn partial_refill_and_extra_growth_cannot_duplicate_the_hand() {
        let stacks = stacks();
        // Remaining hand (2 of 10): creation partially refilling it
        // below the original count must not duplicate items beside
        // the extra remainder; only a refill to the original count
        // cancels the remainder (covered above).
        let used = stacks.create(1, 2, Prototype::new([]));
        let refill = used.clone();
        let remainder = stacks.create(2, 1, Prototype::new([]));
        let mut extra_seen = None;
        let result = convert_with::<u32, u8, i64, (), ()>(
            &mut (),
            used.clone(),
            10,
            false,
            move |()| {
                refill.write().grow(3);
                remainder
            },
            |(), extra| {
                extra_seen = Some((extra.read().item(), extra.read().count()));
                Ok(())
            },
        )
        .expect("infallible");
        assert!(result.same_reference(&used));
        assert_eq!(result.read().count(), 2);
        assert_eq!(extra_seen, Some((2, 1)));

        // Remaining hand (2 of 3): the extra-item sink growing it
        // must not duplicate items beside the delivered remainder,
        // whether delivery succeeds or fails.
        for outcome in [Ok(()), Err("delivery failed")] {
            let used = stacks.create(1, 2, Prototype::new([]));
            let grow = used.clone();
            let remainder = stacks.create(2, 1, Prototype::new([]));
            let result = convert_with::<u32, u8, i64, &str, ()>(
                &mut (),
                used.clone(),
                3,
                false,
                move |()| remainder,
                move |(), _extra| {
                    grow.write().grow(7);
                    outcome
                },
            );
            assert_eq!(used.read().count(), 2);
            match outcome {
                Ok(()) => {
                    let result = result.expect("delivery succeeded");
                    assert!(result.same_reference(&used));
                    assert_eq!(result.read().count(), 2);
                }
                Err(error) => assert_eq!(result.err(), Some(error)),
            }
        }
    }

    #[test]
    fn polluted_empty_hand_raw_count_is_rezeroed() {
        let stacks = stacks();
        // Air carrying a raw count views as empty 0, so view-only
        // guards would hand the ghost back on the shared canonical
        // EMPTY; even the infinite-materials early return re-zeroes
        // the raw field snapshot/rollback reads.
        let used = stacks.create(0, 5, Prototype::new([]));
        let result = convert::<u32, u8, i64, ()>(
            used.clone(),
            1,
            true,
            || panic!("remainder must not be created"),
            |_| panic!("extra item must not be delivered"),
        )
        .expect("infallible");
        assert!(result.same_reference(&used));
        assert!(result.read().is_empty());
        assert_eq!(result.read().count, 0);

        // Creation polluting an emptied air hand's raw count is
        // likewise invisible to the count view; the remainder still
        // replaces the hand and no ghost survives on it.
        let used = stacks.create(0, 0, Prototype::new([]));
        let pollute = used.clone();
        let remainder = stacks.create(2, 1, Prototype::new([]));
        let created = remainder.clone();
        let result = convert_with::<u32, u8, i64, (), ()>(
            &mut (),
            used.clone(),
            1,
            false,
            move |()| {
                pollute.write().count = 7;
                created
            },
            |(), _| panic!("remainder replaces the hand, not an extra item"),
        )
        .expect("infallible");
        assert!(result.same_reference(&remainder));
        assert_eq!(used.read().count, 0);

        // A negative ghost on a drained stored-item hand is
        // re-zeroed on entry; the remainder still lands in hand.
        let used = stacks.create(1, -3, Prototype::new([]));
        let remainder = stacks.create(2, 1, Prototype::new([]));
        let created = remainder.clone();
        let result = convert::<u32, u8, i64, ()>(
            used.clone(),
            1,
            false,
            move || created,
            |_| panic!("remainder replaces the hand, not an extra item"),
        )
        .expect("infallible");
        assert!(result.same_reference(&remainder));
        assert_eq!(used.read().count, 0);
    }

    #[test]
    fn refill_of_emptied_hand_to_original_cancels_remainder() {
        let stacks = stacks();
        // Emptied hand (0 of 1): creation refilling it exactly to
        // the original count removes the decrease, so the used
        // stack stays in hand and no remainder is delivered.
        let used = stacks.create(1, 0, Prototype::new([]));
        let refill = used.clone();
        let remainder = stacks.create(2, 1, Prototype::new([]));
        let result = convert_with::<u32, u8, i64, (), ()>(
            &mut (),
            used.clone(),
            1,
            false,
            move |()| {
                refill.write().grow(1);
                remainder
            },
            |(), _| panic!("refilled hand is owed no remainder"),
        )
        .expect("infallible");
        assert!(result.same_reference(&used));
        assert_eq!(result.read().item(), 1);
        assert_eq!(result.read().count(), 1);
    }

    #[test]
    fn shared_world_sees_create_before_extra_and_error_propagates() {
        let stacks = stacks();
        let used = stacks.create(1, 2, Prototype::new([]));
        let remainder = stacks.create(2, 1, Prototype::new([]));
        let mut order: Vec<&str> = Vec::new();
        let result = convert_with::<u32, u8, i64, &str, Vec<&str>>(
            &mut order,
            used,
            3,
            false,
            |world| {
                world.push("create");
                remainder
            },
            |world, _extra| {
                world.push("extra");
                Err("delivery failed")
            },
        );
        assert_eq!(result.err(), Some("delivery failed"));
        assert_eq!(order, ["create", "extra"]);
    }
}
