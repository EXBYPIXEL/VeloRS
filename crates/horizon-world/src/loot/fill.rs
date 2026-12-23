use super::*;

/// Bedrock-boundary form of Horizon's container placement
/// (`LootTable.fill`'s shuffle/split/scatter half) over the live
/// server's plain stacks, which carry Bedrock side data a
/// [`LootStack`] cannot represent. The caller supplies only stack
/// facts: current count, a clone carrying a new count (identity and
/// side data ride along), emptiness, and the effective max stack
/// size. Rolled stacks are first split to that maximum exactly like
/// `LootTable.createStackSplitter`, then Horizon's
/// `shuffleAndSplitItems` and slot shuffle decide placement, so a
/// max-stack-1 stack (enchanted/damaged gear, a filled bundle) is
/// never split into duplicated identity. `available` must name
/// distinct empty slots; out-of-range, repeated, or already
/// occupied indices are dropped rather than overwriting a slot
/// (a slot holding an empty stack still counts as empty, as the
/// live caller lists those). Returns the stacks that
/// did not fit, in placement order, instead of dropping them
/// silently; the caller decides how to report overflow.
pub fn bedrock_place_container_loot<T, R>(
    items: Vec<T>,
    slots: &mut [Option<T>],
    available: Vec<usize>,
    random: &mut R,
    count: impl Fn(&T) -> i32,
    with_count: impl Fn(&T, i32) -> T,
    is_empty: impl Fn(&T) -> bool,
    max_count: impl Fn(&T) -> i32,
) -> Vec<T>
where
    R: RandomSource,
{
    let mut available: Vec<usize> = available
        .into_iter()
        .filter(|&slot| {
            slot < slots.len()
                && slots[slot].as_ref().map_or(true, |stack| is_empty(stack))
        })
        .collect();
    // Container order, deduplicated; the shuffle below is the only
    // reordering vanilla applies.
    available.sort_unstable();
    available.dedup();
    shuffle(&mut available, random);

    // createStackSplitter, then shuffleAndSplitItems.
    let mut result: Vec<T> = Vec::new();
    let mut splittable: Vec<T> = Vec::new();
    for stack in items {
        // Vanilla's empty stack is count <= 0 whatever the caller
        // closure says; never place or return such a stack.
        if is_empty(&stack) || count(&stack) <= 0 {
            continue;
        }
        let max = max_count(&stack).max(1);
        let mut remaining = count(&stack);
        while remaining > max {
            // Splitter output still passes shuffleAndSplit, so a
            // multi-count chunk stays splittable like vanilla's.
            if max > 1 {
                splittable.push(with_count(&stack, max));
            } else {
                result.push(with_count(&stack, max));
            }
            remaining -= max;
        }
        let stack = with_count(&stack, remaining);
        if remaining > 1 {
            splittable.push(stack);
        } else {
            result.push(stack);
        }
    }
    while available.len() as i64 - result.len() as i64 - splittable.len() as i64 > 0
        && !splittable.is_empty()
    {
        let index = next_int(random, 0, splittable.len() as i32 - 1) as usize;
        let stack = splittable.remove(index);
        let total = count(&stack);
        let remove = next_int(random, 1, total / 2).min(total);
        let copy = with_count(&stack, remove);
        let stack = with_count(&stack, total - remove);
        if count(&stack) > 1 && random.next_boolean() {
            splittable.push(stack);
        } else {
            result.push(stack);
        }
        if count(&copy) > 1 && random.next_boolean() {
            splittable.push(copy);
        } else {
            result.push(copy);
        }
    }
    result.append(&mut splittable);
    shuffle(&mut result, random);

    let mut overflow = Vec::new();
    for stack in result {
        match available.pop() {
            Some(slot) => slots[slot] = Some(stack),
            None => overflow.push(stack),
        }
    }
    overflow
}

/// Parameters supplied by the first inventory access. Automation has no entity
/// and zero luck; a player opening supplies THIS_ENTITY and effective luck.
/// The place is the roll's `ORIGIN` and what a `location_check` reads there
/// (vanilla's `CHEST` param set always carries the origin); `None` keeps the
/// biome-only checks the plain `fill` entry points have always had.
#[derive(Clone, Copy, Default)]
pub struct ContainerLootContext<'a> {
    pub biome: Option<&'a str>,
    pub luck: f32,
    pub entity: Option<&'a LootEntity>,
    pub place: Option<&'a LootPlace>,
}

impl LootData {
    /// LootTable.fill into an empty container of `slots` slots with
    /// `RandomSource.create(seed)`; `biome` is the container's biome for
    /// location checks (None: no origin, checks fail).
    pub fn fill(
        &self,
        table: &str,
        seed: i64,
        slots: usize,
        biome: Option<&str>,
    ) -> Vec<Option<LootStack>> {
        self.fill_with(table, &mut horizon_core::random::create_seeded(seed), slots, biome)
    }
    /// LootTable.fill drawing from `random` (a seeded random or the table's
    /// random sequence), which is advanced.
    pub fn fill_with<R: RandomSource + Clone>(
        &self,
        table: &str,
        random: &mut R,
        slots: usize,
        biome: Option<&str>,
    ) -> Vec<Option<LootStack>> {
        let mut out = vec![None; slots];
        if let Some(items) = self.roll_container_with(
            table,
            random,
            ContainerLootContext {
                biome,
                ..Default::default()
            },
        ) {
            self.place_container_loot(items, &mut out, (0..slots).collect(), random);
        }
        out
    }

    /// Roll container loot in table order, splitting to maximum stack sizes.
    /// Advances `random`; `None` means the table is missing (no draws).
    /// An existing table with no results returns `Some(Vec::new())`.
    pub fn roll_container_with<R: RandomSource + Clone>(
        &self,
        table: &str,
        random: &mut R,
        context: ContainerLootContext<'_>,
    ) -> Option<Vec<LootStack>> {
        let json = self.tables.get(table)?;
        // Vanilla's CHEST set: ORIGIN is the container, THIS_ENTITY the
        // opener. A location check therefore reads the place's origin,
        // never the opening player's position.
        let origin = context.place.and_then(|place| place.origin);
        let entity = context.entity.map(|this| EntityLootParams {
            this: this.clone(),
            origin,
            ..Default::default()
        });
        let mut c = Context {
            query: query::current_query(),
            data: self,
            random: random.clone(),
            biome: context.biome,
            visited: Vec::new(),
            luck: context.luck,
            open_water: None,
            entity: entity.as_ref(),
            enchanted_level: None,
            origin,
            enchant_level: 0,
        };
        let mut items = Vec::new();
        match context.place {
            Some(place) => with_native_loot_place(place.clone(), || {
                c.table_raw(table, json, &mut |c, stack| c.data.split(stack, &mut items))
            }),
            None => c.table_raw(table, json, &mut |c, stack| c.data.split(stack, &mut items)),
        }
        c.query.finish(Some(table));
        *random = c.random;
        Some(items)
    }

    /// Shuffle free slots, split and shuffle rolled stacks, then place them.
    /// Continue with the roll's RNG. `available` must contain distinct, valid
    /// empty slot indices in container order; other slots are untouched.
    pub fn place_container_loot<R: RandomSource>(
        &self,
        items: Vec<LootStack>,
        slots: &mut [Option<LootStack>],
        available: Vec<usize>,
        random: &mut R,
    ) {
        // Rolled stacks already passed createStackSplitter in
        // `roll_container_with`, so no second max split applies;
        // overflow past the free slots is dropped as before.
        let _ = bedrock_place_container_loot(
            items,
            slots,
            available,
            random,
            |stack| stack.count,
            |stack, count| {
                let mut copy = stack.clone();
                copy.count = count;
                copy
            },
            |stack| stack.is_empty(),
            |_| i32::MAX,
        );
    }
}

#[cfg(test)]
mod bedrock_place_tests {
    use super::*;

    // Plain Bedrock-shaped stack: identity label plus count. The
    // label rides through splits the way side data rides a Stack.
    type Plain = (&'static str, i32);

    fn place(
        items: Vec<Plain>,
        slots: &mut [Option<Plain>],
        available: Vec<usize>,
        seed: i64,
    ) -> Vec<Plain> {
        bedrock_place_container_loot(
            items,
            slots,
            available,
            &mut LegacyRandom::new(seed),
            |stack| stack.1,
            |stack, count| (stack.0, count),
            |stack| stack.1 <= 0,
            |stack| if stack.0 == "gear" { 1 } else { 64 },
        )
    }

    #[test]
    fn splits_to_max_and_preserves_total_and_occupied() {
        let mut slots: Vec<Option<Plain>> = vec![None; 6];
        slots[2] = Some(("sentinel", 1));
        let overflow = place(
            vec![("stone", 130), ("gear", 3), ("air", 0)],
            &mut slots,
            vec![0, 1, 3, 4, 5],
            37,
        );
        assert_eq!(slots[2], Some(("sentinel", 1)));
        let placed: i32 = slots
            .iter()
            .flatten()
            .filter(|stack| stack.0 == "stone")
            .map(|stack| stack.1)
            .sum();
        let spilled: i32 = overflow
            .iter()
            .filter(|stack| stack.0 == "stone")
            .map(|stack| stack.1)
            .sum();
        assert_eq!(placed + spilled, 130);
        // Max-stack-1 gear is split into singles, never cloned
        // into a multi-count identity stack.
        assert!(slots
            .iter()
            .flatten()
            .chain(overflow.iter())
            .filter(|stack| stack.0 == "gear")
            .all(|stack| stack.1 == 1));
        assert_eq!(
            slots
                .iter()
                .flatten()
                .chain(overflow.iter())
                .filter(|stack| stack.0 == "gear")
                .count(),
            3
        );
    }

    #[test]
    fn occupied_slot_is_never_overwritten() {
        // A listed occupied slot is dropped from the scatter, a
        // listed slot holding an empty stack still receives loot,
        // and a count <= 0 stack is never placed even when the
        // caller's emptiness closure does not flag it.
        let mut slots: Vec<Option<Plain>> =
            vec![Some(("sentinel", 1)), Some(("air", 0)), None];
        let overflow = bedrock_place_container_loot(
            vec![("ghost", 0), ("a", 1), ("b", 1)],
            &mut slots,
            vec![0, 1, 2],
            &mut LegacyRandom::new(7),
            |stack| stack.1,
            |stack, count| (stack.0, count),
            |stack| stack.0 == "air",
            |_| 64,
        );
        assert_eq!(slots[0], Some(("sentinel", 1)));
        assert!(overflow.is_empty());
        let placed: Vec<&str> = slots[1..]
            .iter()
            .flatten()
            .map(|stack| stack.0)
            .collect();
        assert_eq!(placed.len(), 2);
        assert!(placed.contains(&"a") && placed.contains(&"b"));
    }

    #[test]
    fn overflow_is_returned_not_dropped() {
        let mut slots: Vec<Option<Plain>> = vec![None; 2];
        let overflow = place(
            vec![("a", 1), ("b", 1), ("c", 1)],
            &mut slots,
            vec![0, 0, 1, 99],
            7,
        );
        assert_eq!(slots.iter().flatten().count(), 2);
        assert_eq!(overflow.len(), 1);
    }
}
