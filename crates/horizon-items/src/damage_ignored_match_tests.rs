//! `ItemStack::matches_ignoring_damage`: the comparison that tells whether a worn stack's
//! attribute modifiers can have changed (durability alone cannot change them).
use crate::items::ItemStack;
use horizon_core::nbt::Tag;

fn chestplate() -> ItemStack {
    ItemStack::new("minecraft:diamond_chestplate", 1)
}

/// A stack carrying its own `attribute_modifiers` (armour +2 on the chest),
/// replacing the item type's list whole.
fn own_modifiers() -> ItemStack {
    let mut stack = chestplate();
    stack.data_mut().set_other(
        "minecraft:attribute_modifiers",
        Some(Tag::List(vec![Tag::compound([
            ("type", Tag::String("minecraft:armor".into())),
            ("id", Tag::String("test:plate".into())),
            ("amount", Tag::Double(2.0f64.to_bits())),
            ("operation", Tag::String("add_value".into())),
            ("slot", Tag::String("chest".into())),
        ])])),
    );
    stack
}

/// Wear alone changes nothing the attribute modifiers read.
#[test]
fn durability_alone_matches() {
    let mut worn = chestplate();
    worn.damage = 37;
    assert!(chestplate().matches_ignoring_damage(&worn));
    assert!(worn.matches_ignoring_damage(&chestplate()));
    assert!(
        !chestplate().matches(&worn),
        "vanilla's `matches` sees the wear"
    );
}

/// Everything else that the modifiers can depend on still tells stacks apart.
#[test]
fn item_count_and_components_still_differ() {
    let base = chestplate();
    assert!(!base.matches_ignoring_damage(&ItemStack::new("minecraft:iron_chestplate", 1)));
    assert!(!base.matches_ignoring_damage(&ItemStack::new("minecraft:diamond_chestplate", 2)));
    let mut enchanted = chestplate();
    enchanted.data_mut().enchantments = vec![("minecraft:protection".into(), 4)];
    assert!(!base.matches_ignoring_damage(&enchanted));
    let mut level_up = enchanted.clone();
    level_up.data_mut().enchantments = vec![("minecraft:protection".into(), 5)];
    assert!(!enchanted.matches_ignoring_damage(&level_up));
    // Same enchantments, different wear: still the same for the modifiers.
    let mut worn = enchanted.clone();
    worn.damage = 100;
    assert!(enchanted.matches_ignoring_damage(&worn));
}

/// The component the modifiers are read from: a stack's own
/// `attribute_modifiers`, or their removal, changes what a worn stack
/// contributes, so neither may match the plain stack; wear on top of the
/// same own list still may.
#[test]
fn attribute_modifiers_still_differ() {
    let base = chestplate();
    let own = own_modifiers();
    assert!(!base.matches_ignoring_damage(&own));
    assert!(!own.matches_ignoring_damage(&base));
    let mut removed = chestplate();
    removed.data_mut().set_other(
        "!minecraft:attribute_modifiers",
        Some(Tag::compound([] as [(&str, Tag); 0])),
    );
    assert!(!base.matches_ignoring_damage(&removed));
    assert!(!own.matches_ignoring_damage(&removed));
    let mut worn = own.clone();
    worn.damage = 100;
    assert!(own.matches_ignoring_damage(&worn));
    assert!(worn.matches_ignoring_damage(&own));
}
