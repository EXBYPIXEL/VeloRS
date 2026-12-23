//! A seeded fuzz of `horizon:stack_id` in item NBT: kept exactly (same values, nested
//! through every template nesting the saved codec recurses into — `container`,
//! `bundle_contents`, `charged_projectiles` and `pot_decorations` — included) inside
//! the disk scope, absent from the non-disk encodings checked below
//! (`item_to_nbt`, `item_to_nbt_with_items`, `encode_items`, and the live
//! `encode_extra_components` snapshot even inside the scope). Test-only: no production
//! path enters the disk scope yet (see `horizon_core::provenance`), so this proves the
//! codec boundary, not persisted Bedrock saves. `ANTIDUPE_FUZZ_STEPS` sets the number
//! of stacks per seed. The boundary is the typed `stack_id` field: an unknown
//! component that already carries a `horizon:` key in the input (including a
//! retained `use_remainder`/`crafting_remainder` template, which has no typed
//! stack) is preserved as input data in both scopes, as the damaged fuzz pins;
//! it is not provenance the codec minted or read into a stack.
//!
//! Wiring: mounted only as the private `#[cfg(test)] mod provenance_fuzz`
//! in `item_nbt.rs`; nothing here is `pub`, so there is no production
//! caller and no production output effect — the three `#[test]`s are the
//! whole surface. No duplicate: the root server's `src/persistence.rs`
//! `item_to_nbt`/`item_from_nbt` are the distinct Bedrock `ItemRecord`
//! disk codec, not this Java-shaped codec or its `horizon:stack_id`
//! boundary, and no other fuzz covers that boundary.
use super::*;
use crate::items::{ItemStack, Items};
use horizon_core::nbt::{Limits, NamedTag, read_named, write_named};
use horizon_core::provenance::with_disk_codec;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn env(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

fn stack(rng: &mut Rng, depth: usize, next: &mut u64) -> ItemStack {
    let deeper = depth < 14 && rng.below(100) < if depth < 2 { 75 } else { 92 };
    let item = match (deeper, rng.below(6)) {
        (true, 0 | 1) => "minecraft:shulker_box",
        (true, 2 | 3) => "minecraft:bundle",
        (true, 4) => "minecraft:crossbow",
        (true, _) => "minecraft:decorated_pot",
        (false, 0) => "minecraft:diamond_sword",
        (false, 1) => "minecraft:totem_of_undying",
        (false, _) => "minecraft:stone",
    };
    let count = if item == "minecraft:stone" {
        1 + rng.below(64) as u32
    } else {
        1
    };
    let mut stack = ItemStack::new(item, count);
    if rng.below(4) != 0 {
        *next += 1;
        stack.stack_id = StackId::new(rng.below(4096) as u16, *next);
    }
    if deeper {
        let children = 1 + rng.below(if depth < 2 { 3 } else { 1 });
        // A pot holds at most one sherd per side; the other carriers take
        // every generated child. No generated child is a brick, so a pot's
        // decorations never collapse to the all-brick prototype on save.
        let mut sides: [Option<ItemStack>; 4] = [None, None, None, None];
        // Rotate the first side: at most three children are generated, so
        // filling sides 0.. in order would never reach the front (index 3)
        // and its template recursion would go unfuzzed.
        let side_offset = rng.below(4);
        for slot in 0..children {
            let child = self::stack(rng, depth + 1, next);
            match item {
                "minecraft:bundle" => stack.data_mut().bundle_contents.push(child),
                "minecraft:crossbow" => stack.data_mut().charged.push(child),
                "minecraft:decorated_pot" => sides[(side_offset + slot) % 4] = Some(child),
                _ => stack.data_mut().container.push((slot as u8 * 3, child)),
            }
        }
        if item == "minecraft:decorated_pot" {
            stack.data_mut().pot_decorations = Some(Box::new(sides));
        }
    }
    stack
}

/// Every stack id in the tree, this stack first. `visit_provenance` walks
/// only `container` and `bundle_contents`, but the saved codec's template
/// recursion (and its disk-scope `horizon:stack_id`) also reaches
/// `charged_projectiles` and `pot_decorations`, so the expectation must
/// walk all four nestings or a leak/drop there would go unseen.
fn ids(stack: &ItemStack) -> Vec<u64> {
    fn collect(stack: &ItemStack, out: &mut Vec<u64>) {
        // No count guard: `item_to_nbt` writes a count-0 stack's id too,
        // so skipping it (and its children) would blind the expectation.
        out.push(stack.stack_id.raw());
        if let Some(data) = stack.data() {
            for (_, child) in &data.container {
                collect(child, out);
            }
            for child in &data.bundle_contents {
                collect(child, out);
            }
            for child in &data.charged {
                collect(child, out);
            }
            if let Some(sides) = &data.pot_decorations {
                for child in sides.iter().flatten() {
                    collect(child, out);
                }
            }
        }
    }
    let mut ids = Vec::new();
    collect(stack, &mut ids);
    ids
}

/// `to_string_lossy().starts_with("horizon:")` without decoding (and
/// allocating a `String` for) every key on every traversal: the prefix is
/// ASCII, so an unpaired surrogate inside it mismatches its unit exactly
/// as its lossy replacement character mismatches the ASCII byte, and one
/// after it cannot affect the prefix either way.
fn has_private_prefix(units: &[u16]) -> bool {
    units.len() >= b"horizon:".len()
        && units[..b"horizon:".len()]
            .iter()
            .zip(b"horizon:")
            .all(|(&unit, &byte)| unit == u16::from(byte))
}

fn private_keys(tag: &Tag) -> usize {
    match tag {
        Tag::Compound(compound) => compound
            .iter()
            .map(|(key, value)| usize::from(has_private_prefix(&key.0)) + private_keys(value))
            .sum(),
        Tag::List(list) => list.iter().map(private_keys).sum(),
        _ => 0,
    }
}

/// The exact `horizon:stack_id` values in a tag tree, sorted for comparison.
fn private_ids(tag: &Tag) -> Vec<u64> {
    fn collect(tag: &Tag, out: &mut Vec<u64>) {
        match tag {
            Tag::Compound(compound) => {
                for (key, value) in compound.iter() {
                    // `JavaString: PartialEq<&str>` compares units in
                    // place; no lossy decode/allocation per key.
                    if *key == STACK_ID_NBT_KEY
                        && let Tag::Long(raw) = value
                    {
                        out.push(*raw as u64);
                    }
                    collect(value, out);
                }
            }
            Tag::List(list) => list.iter().for_each(|value| collect(value, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    collect(tag, &mut out);
    out.sort_unstable();
    out
}

#[test]
fn private_prefix_matches_the_lossy_spelling_it_replaces() {
    let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let mut cases = vec![
        Vec::new(),
        units("horizon"),
        units("horizon:"),
        units(STACK_ID_NBT_KEY),
        units("Horizon:stack_id"),
        units("horizo:stack_id"),
        units("horizon;stack_id"),
    ];
    // An unpaired surrogate after the prefix keeps it; one inside it
    // breaks it, as the lossy replacement character did.
    let mut after = units("horizon:");
    after.push(0xd800);
    cases.push(after);
    let mut inside = units("horizo");
    inside.extend([0xd800, u16::from(b':')]);
    cases.push(inside);
    for case in &cases {
        assert_eq!(
            has_private_prefix(case),
            String::from_utf16_lossy(case).starts_with("horizon:"),
            "{case:?}"
        );
    }
}

fn binary(tag: Tag) -> Vec<u8> {
    write_named(
        &NamedTag {
            name: "item".into(),
            tag,
        },
        Limits::default(),
    )
    .unwrap()
}

#[test]
fn fuzz_stack_ids_survive_the_disk_scope_exactly_and_no_other_encoding() {
    let first = env("ANTIDUPE_FUZZ_SEED", 1);
    let cases = env("ANTIDUPE_FUZZ_STEPS", 400).max(1);
    let items = Items::empty();
    let (mut tracked, mut deepest) = (0, 0);
    for seed in (0..3).map(|offset| first.wrapping_add(offset)) {
        let mut rng = Rng(seed);
        for case in 0..cases {
            let mut next = 0;
            let stack = stack(&mut rng, 0, &mut next);
            let expected = ids(&stack);
            tracked += expected.iter().filter(|&&id| id != 0).count();
            deepest = deepest.max(expected.len());
            let context = || format!("seed {seed} case {case}: {stack:?}");

            let mut tracked_ids: Vec<u64> =
                expected.iter().copied().filter(|&id| id != 0).collect();
            tracked_ids.sort_unstable();
            let disk = with_disk_codec(|| item_to_nbt(&stack));
            let wire = item_to_nbt(&stack);
            assert_eq!(private_keys(&disk), tracked_ids.len(), "{}", context());
            assert_eq!(private_ids(&disk), tracked_ids, "{}", context());
            assert_eq!(private_keys(&wire), 0, "{}", context());
            // The prototype-aware save obeys the same boundary, value for value.
            assert_eq!(
                private_keys(&item_to_nbt_with_items(&stack, &items)),
                0,
                "{}",
                context()
            );
            assert_eq!(
                private_keys(&with_disk_codec(|| item_to_nbt_with_items(&stack, &items))),
                tracked_ids.len(),
                "{}",
                context()
            );
            assert_eq!(
                private_ids(&with_disk_codec(|| item_to_nbt_with_items(&stack, &items))),
                tracked_ids,
                "{}",
                context()
            );
            // The live component snapshot never carries provenance, scope or not.
            for extra in [
                crate::item_data::encode_extra_components(&stack),
                with_disk_codec(|| crate::item_data::encode_extra_components(&stack)),
            ] {
                assert_eq!(extra.as_ref().map_or(0, private_keys), 0, "{}", context());
            }

            let restored = with_disk_codec(|| item_from_nbt(&disk)).unwrap();
            assert_eq!(restored, stack, "{}", context());
            assert_eq!(ids(&restored), expected, "{}", context());
            assert_eq!(
                with_disk_codec(|| item_to_nbt(&restored)),
                disk,
                "{}",
                context()
            );

            // The save file's bytes, and the same bytes read by code outside the scope.
            let bytes = with_disk_codec(|| binary(item_to_nbt(&stack)));
            let (root, used) = read_named(&bytes, Limits::default()).unwrap();
            assert_eq!(used, bytes.len(), "{}", context());
            let reread = with_disk_codec(|| item_from_nbt(&root.tag)).unwrap();
            assert_eq!(ids(&reread), expected, "{}", context());
            let stripped = item_from_nbt(&root.tag).unwrap();
            assert!(ids(&stripped).iter().all(|&id| id == 0), "{}", context());
            assert_eq!(stripped, stack, "{}", context());
            assert_eq!(item_to_nbt(&stripped), wire, "{}", context());
            assert_eq!(
                with_disk_codec(|| item_to_nbt(&stripped)),
                wire,
                "{}",
                context()
            );

            // The strict persistent reader follows the same scope rule.
            let persistent = with_disk_codec(|| item_from_persistent_nbt(&disk)).unwrap();
            assert_eq!(ids(&persistent), expected, "{}", context());
            assert_eq!(private_keys(&item_to_nbt(&persistent)), 0, "{}", context());
            assert_eq!(
                private_ids(&with_disk_codec(|| item_to_nbt(&persistent))),
                tracked_ids,
                "{}",
                context()
            );
            let persistent_stripped = item_from_persistent_nbt(&disk).unwrap();
            assert!(
                ids(&persistent_stripped).iter().all(|&id| id == 0),
                "{}",
                context()
            );

            let slots = [None, Some(stack.clone())];
            assert_eq!(private_keys(&encode_items(&slots)), 0, "{}", context());
            let saved = with_disk_codec(|| encode_items(&slots));
            assert_eq!(private_keys(&saved), tracked_ids.len(), "{}", context());
            assert_eq!(private_ids(&saved), tracked_ids, "{}", context());
            let loaded = with_disk_codec(|| decode_items(Some(&saved), 2));
            assert_eq!(ids(loaded[1].as_ref().unwrap()), expected, "{}", context());
            let loaded_stripped = decode_items(Some(&saved), 2);
            assert!(
                ids(loaded_stripped[1].as_ref().unwrap())
                    .iter()
                    .all(|&id| id == 0),
                "{}",
                context()
            );
        }
    }
    println!(
        "ANTIDUPE_ITEM_NBT_FUZZ valid seeds={first}..{} stacks={} tracked_ids={tracked} most_ids_in_one_stack={deepest}",
        first.wrapping_add(3),
        cases.saturating_mul(3)
    );
    // Aggregate reach is only guaranteed at the default scale; a small
    // ANTIDUPE_FUZZ_STEPS probe must not false-fail on it.
    if cases >= 400 {
        assert!(tracked > 0 && deepest >= 12);
    }
}

/// A saved item compound with a wrong `horizon:stack_id` somewhere: another type, a zero, a
/// zero sequence, or the same ID twice.
fn damaged(rng: &mut Rng, depth: usize) -> Tag {
    let mut entries = vec![
        (
            "id",
            match rng.below(8) {
                0 => Tag::Int(4),
                1 => string("Not An Id"),
                2 => string("minecraft:air"),
                3 => string("stone"),
                _ => string(
                    [
                        "minecraft:shulker_box",
                        "minecraft:bundle",
                        "minecraft:crossbow",
                        "minecraft:decorated_pot",
                    ][rng.below(4)],
                ),
            },
        ),
        (
            "count",
            match rng.below(6) {
                0 => Tag::Int(0),
                1 => Tag::Int(-3),
                2 => Tag::Long(i64::MAX),
                3 => string("1"),
                _ => Tag::Int(1),
            },
        ),
    ];
    match rng.below(8) {
        0 => {}
        1 => entries.push((STACK_ID_NBT_KEY, Tag::Int(42))),
        2 => entries.push((STACK_ID_NBT_KEY, Tag::Long(0))),
        3 => entries.push((
            STACK_ID_NBT_KEY,
            Tag::Long(StackId::new(1 + rng.below(4095) as u16, 0).raw() as i64),
        )),
        4 => entries.push((STACK_ID_NBT_KEY, Tag::LongArray(vec![7, 7]))),
        5 => entries.push((STACK_ID_NBT_KEY, Tag::Long(-1))),
        // A handful of values, so that one tree repeats them.
        _ => entries.push((STACK_ID_NBT_KEY, Tag::Long(1 + rng.below(3) as i64))),
    }
    if depth < 10 && rng.below(100) < 85 {
        let children: Vec<Tag> = (0..1 + rng.below(if depth < 2 { 3 } else { 1 }))
            .map(|_| damaged(rng, depth + 1))
            .collect();
        let components = match rng.below(8) {
            0 => Tag::List(children),
            1 => Tag::compound([("minecraft:bundle_contents", Tag::List(children))]),
            2 => Tag::compound([(
                "minecraft:container",
                Tag::List(
                    children
                        .into_iter()
                        .map(|item| {
                            let slot =
                                [Tag::Int(300), Tag::Int(-1), string("0")][rng.below(3)].clone();
                            Tag::compound([("slot", slot), ("item", item)])
                        })
                        .collect(),
                ),
            )]),
            3 => Tag::compound([
                ("minecraft:container", Tag::Int(1)),
                ("minecraft:bundle_contents", Tag::List(children)),
                (STACK_ID_NBT_KEY, Tag::Long(9)),
            ]),
            4 => Tag::compound([("minecraft:charged_projectiles", Tag::List(children))]),
            5 => {
                // Rotate the first side so `front` is reachable with at
                // most three children, as in the valid generator.
                let offset = rng.below(4);
                let names = ["back", "left", "right", "front"];
                Tag::compound([(
                    "minecraft:pot_decorations",
                    Tag::compound(
                        children
                            .into_iter()
                            .enumerate()
                            .map(|(slot, child)| (names[(offset + slot) % 4], child))
                            .collect::<Vec<_>>(),
                    ),
                )])
            }
            // A retained remainder template: no typed stack, so a
            // `horizon:stack_id` inside it is input data kept as-is.
            6 => Tag::compound([(
                ["minecraft:use_remainder", "minecraft:crafting_remainder"][rng.below(2)],
                children.into_iter().next().unwrap(),
            )]),
            _ => Tag::compound([(
                "minecraft:container",
                Tag::List(
                    children
                        .into_iter()
                        .enumerate()
                        .map(|(slot, item)| {
                            Tag::compound([("slot", Tag::Int(slot as i32)), ("item", item)])
                        })
                        .collect(),
                ),
            )]),
        };
        entries.push(("components", components));
    }
    Tag::compound(entries)
}

#[test]
fn fuzz_damaged_stack_ids_never_panic_and_never_leave_the_disk_scope() {
    let first = env("ANTIDUPE_FUZZ_SEED", 1);
    let cases = env("ANTIDUPE_FUZZ_STEPS", 400).max(1);
    let (mut read, mut refused) = (0, 0);
    for seed in (0..3).map(|offset| first.wrapping_add(offset)) {
        let mut rng = Rng(seed);
        for case in 0..cases {
            let tag = damaged(&mut rng, 0);
            let context = || format!("seed {seed} case {case}: {tag:?}");
            let plain = item_from_nbt(&tag);
            let saved = with_disk_codec(|| item_from_nbt(&tag));
            assert_eq!(plain.is_some(), saved.is_some(), "{}", context());
            // The strict persistent reader agrees on refusal, scope or not, and
            // never surfaces an ID outside the scope.
            let persistent = item_from_persistent_nbt(&tag);
            assert_eq!(
                persistent.is_some(),
                with_disk_codec(|| item_from_persistent_nbt(&tag)).is_some(),
                "{}",
                context()
            );
            if let Some(persistent) = &persistent {
                assert!(ids(persistent).iter().all(|&id| id == 0), "{}", context());
            }
            let (Some(plain), Some(saved)) = (plain, saved) else {
                refused += 1;
                continue;
            };
            read += 1;
            assert_eq!(plain, saved, "{}", context());
            assert!(ids(&plain).iter().all(|&id| id == 0), "{}", context());
            // An unknown component is kept as it came, whatever its name; the IDs the disk
            // scope read change nothing outside it.
            assert_eq!(item_to_nbt(&saved), item_to_nbt(&plain), "{}", context());
            // What the disk scope read is what it writes back, and reads again.
            let again = with_disk_codec(|| item_to_nbt(&saved));
            let reread = with_disk_codec(|| item_from_nbt(&again)).unwrap();
            assert_eq!(ids(&reread), ids(&saved), "{}", context());
            // The same through actual NBT bytes, not just the tag tree.
            let bytes = binary(again.clone());
            let (root, used) = read_named(&bytes, Limits::default()).unwrap();
            assert_eq!(used, bytes.len(), "{}", context());
            assert_eq!(private_keys(&root.tag), private_keys(&again), "{}", context());
            let byte_reread = with_disk_codec(|| item_from_nbt(&root.tag)).unwrap();
            assert_eq!(ids(&byte_reread), ids(&saved), "{}", context());
            assert!(
                ids(&item_from_nbt(&root.tag).unwrap())
                    .iter()
                    .all(|&id| id == 0),
                "{}",
                context()
            );
        }
    }
    println!(
        "ANTIDUPE_ITEM_NBT_FUZZ damaged seeds={first}..{} trees={} read={read} refused={refused}",
        first.wrapping_add(3),
        cases.saturating_mul(3)
    );
    if cases >= 400 {
        assert!(read > 0 && refused > 0);
    }
}
