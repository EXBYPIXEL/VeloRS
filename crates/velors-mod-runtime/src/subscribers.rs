//! Subscriber sets for generated native-hook dispatch.

/// One mod's subscription to one hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subscription {
    /// The mod's index in installation (dependency) order.
    pub index: usize,
    /// The hook's index.
    pub hook: usize,
    /// Higher runs first; equal priorities keep installation order.
    pub priority: i32,
    /// Whether the mod is still called once an earlier listener cancelled the event.
    pub receives_cancelled: bool,
}

/// One subscriber of a hook, as dispatch visits it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subscriber {
    /// The mod's index in installation order.
    pub index: usize,
    /// Whether it is still called once the event is cancelled.
    pub receives_cancelled: bool,
}

/// Immutable per-hook subscriber lists, resolved and ordered once at installation.
pub struct Subscribers {
    /// Each hook's subscribers, in dispatch order: `order[starts[hook]..starts[hook + 1]]`.
    order: Box<[Subscriber]>,
    starts: Box<[usize]>,
    words_per_hook: usize,
    words: Box<[u64]>,
    receivers: Box<[bool]>,
}

impl Subscribers {
    /// Build the lists from subscriptions; a mod subscribing to a hook twice is listed once,
    /// merging duplicates regardless of order: the highest priority wins and the merged
    /// entry receives cancelled events if any of its subscriptions did.
    pub fn new(
        hooks: usize,
        mods: usize,
        subscriptions: impl IntoIterator<Item = Subscription>,
    ) -> Self {
        let words_per_hook = mods.div_ceil(64);
        let mut listed: Vec<Subscription> = subscriptions
            .into_iter()
            .map(|subscription| {
                assert!(subscription.index < mods && subscription.hook < hooks);
                subscription
            })
            .collect();
        let mut words = vec![0; hooks * words_per_hook];
        // Unstable sorts suffice: merging duplicates is order-independent
        // (`max`/`|=`), and after merging `(hook, priority, index)` is unique
        // per entry, so equal-priority ties still resolve by index in the key.
        listed.sort_unstable_by_key(|s| (s.hook, s.index));
        // Merge duplicates in place instead of allocating a second list:
        // `listed[..write]` is the merged prefix, sorted by `(hook, index)`.
        let mut write: usize = 0;
        for read in 0..listed.len() {
            let subscription = listed[read];
            match write.checked_sub(1).map(|last| &mut listed[last]) {
                Some(previous)
                    if previous.hook == subscription.hook
                        && previous.index == subscription.index =>
                {
                    previous.priority = previous.priority.max(subscription.priority);
                    previous.receives_cancelled |= subscription.receives_cancelled;
                }
                _ => {
                    words[subscription.hook * words_per_hook + subscription.index / 64] |=
                        1 << (subscription.index % 64);
                    listed[write] = subscription;
                    write += 1;
                }
            }
        }
        listed.truncate(write);
        listed.sort_unstable_by_key(|s| (s.hook, std::cmp::Reverse(s.priority), s.index));
        let mut starts = vec![0; hooks + 1];
        let mut receivers = vec![false; hooks];
        for subscription in &listed {
            starts[subscription.hook + 1] += 1;
            receivers[subscription.hook] |= subscription.receives_cancelled;
        }
        for hook in 0..hooks {
            starts[hook + 1] += starts[hook];
        }
        let order = listed
            .iter()
            .map(|s| Subscriber {
                index: s.index,
                receives_cancelled: s.receives_cancelled,
            })
            .collect();
        Self {
            order,
            starts: starts.into_boxed_slice(),
            words_per_hook,
            words: words.into_boxed_slice(),
            receivers: receivers.into_boxed_slice(),
        }
    }

    /// Whether a hook has a subscriber.
    pub fn contains_any(&self, hook: usize) -> bool {
        self.starts[hook] != self.starts[hook + 1]
    }

    /// Whether a particular mod subscribes to a hook.
    pub fn contains(&self, hook: usize, index: usize) -> bool {
        self.words[hook * self.words_per_hook + index / 64] & (1 << (index % 64)) != 0
    }

    /// Whether a subscriber of a hook is still called once the event is cancelled.
    pub fn receives_cancelled(&self, hook: usize) -> bool {
        self.receivers[hook]
    }

    /// A hook's subscribers in dispatch order: descending priority, then installation order.
    pub fn subscribers(&self, hook: usize) -> impl Iterator<Item = Subscriber> + '_ {
        self.order[self.starts[hook]..self.starts[hook + 1]]
            .iter()
            .copied()
    }

    /// A hook's subscribers' indices in dispatch order.
    pub fn indices(&self, hook: usize) -> impl Iterator<Item = usize> + '_ {
        self.subscribers(hook).map(|s| s.index)
    }
}

#[cfg(test)]
mod tests {
    use super::{Subscribers, Subscription};

    fn at(index: usize, hook: usize, priority: i32) -> Subscription {
        Subscription {
            index,
            hook,
            priority,
            receives_cancelled: false,
        }
    }

    #[test]
    fn builds_sparse_sets_in_mod_order() {
        let set = Subscribers::new(2, 70, [at(69, 0, 0), at(1, 0, 0), at(1, 0, 0)]);
        assert!(set.contains_any(0));
        assert!(!set.contains_any(1));
        assert!(set.contains(0, 69));
        assert!(!set.contains(0, 68));
        assert_eq!(set.indices(0).collect::<Vec<_>>(), [1, 69]);
    }

    #[test]
    fn higher_priority_runs_first_and_ties_keep_mod_order() {
        let set = Subscribers::new(
            2,
            4,
            [
                at(0, 0, 0),
                at(1, 0, 5),
                at(2, 0, -1),
                at(3, 0, 5),
                at(3, 1, 0),
            ],
        );
        assert_eq!(set.indices(0).collect::<Vec<_>>(), [1, 3, 0, 2]);
        assert_eq!(set.indices(1).collect::<Vec<_>>(), [3]);
    }

    #[test]
    fn a_hook_knows_whether_any_subscriber_receives_cancelled_events() {
        let receiving = Subscription {
            receives_cancelled: true,
            ..at(1, 1, 0)
        };
        let set = Subscribers::new(2, 2, [at(0, 0, 0), receiving]);
        assert!(!set.receives_cancelled(0));
        assert!(set.receives_cancelled(1));
        assert!(set.subscribers(1).all(|s| s.receives_cancelled));
    }

    #[test]
    fn duplicate_subscriptions_merge_regardless_of_order() {
        let low = at(1, 0, 0);
        let high = Subscription {
            receives_cancelled: true,
            ..at(1, 0, 10)
        };
        for subscriptions in [[low, high, at(0, 0, 5)], [high, at(0, 0, 5), low]] {
            let set = Subscribers::new(1, 2, subscriptions);
            // Listed once, at the duplicate's higher priority, ahead of priority 5.
            assert_eq!(set.indices(0).collect::<Vec<_>>(), [1, 0]);
            assert!(set.receives_cancelled(0));
            assert!(set.subscribers(0).next().unwrap().receives_cancelled);
        }
    }

    #[test]
    fn scrambled_input_with_duplicates_keeps_exact_dispatch_order() {
        // Regression guard for the in-place merge and unstable sorts: input
        // order must not leak into dispatch order, equal priorities keep mod
        // order, and duplicates merge to their highest priority.
        let raised = Subscription {
            receives_cancelled: true,
            ..at(7, 0, 4)
        };
        let set = Subscribers::new(
            2,
            10,
            [
                at(9, 0, 3),
                at(7, 0, -1),
                at(5, 0, 5),
                at(3, 0, -1),
                at(8, 0, 10),
                at(1, 0, 5),
                at(6, 0, 0),
                at(4, 0, -100),
                at(2, 0, 5),
                at(0, 0, 0),
                at(4, 0, 10),
                raised,
                at(9, 1, 0),
                at(0, 1, 7),
            ],
        );
        assert_eq!(
            set.indices(0).collect::<Vec<_>>(),
            [4, 8, 1, 2, 5, 7, 9, 0, 6, 3]
        );
        assert_eq!(set.indices(1).collect::<Vec<_>>(), [0, 9]);
        assert!(set.receives_cancelled(0));
        assert!(!set.receives_cancelled(1));
        assert!(
            set.subscribers(0)
                .find(|s| s.index == 7)
                .unwrap()
                .receives_cancelled
        );
        assert!((0..10).all(|index| set.contains(0, index)));
        assert!(set.contains(1, 0) && set.contains(1, 9) && !set.contains(1, 1));
    }
}
