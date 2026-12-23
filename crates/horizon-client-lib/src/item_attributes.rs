//! The attribute modifiers an item stack grants (`ItemStack.getAttributeModifiers`):
//! the stack's own `minecraft:attribute_modifiers` or its item's
//! (`ItemStack::default_attribute_modifiers`). Upstream
//! (`horizon-client/src/item_attributes.rs`) then asks the mods'
//! `item_attribute_modifier` hook; there is no mod host in the Bedrock
//! server shim, so the rows come back as they are — the same answer
//! upstream gives when no mod is listening. See PROVENANCE.md.
use horizon_items::item_data::ModifierRow;
use horizon_items::items::{ItemStack, Items};
use std::borrow::Cow;

/// `ItemStack.isEmpty`: a stack whose count has reached zero (a save or
/// a mod can leave one), or the air stack — bare/`minecraft:`/`:air`
/// with any `[state]` suffix dropped, never a foreign `custom:air`.
/// An empty stack grants no modifiers, whatever component or item
/// default it still carries; the sibling component readers in
/// `horizon-items` (`mining_damage`, `weapon_damage`, ...) guard the
/// same way, but `default_attribute_modifiers` itself does not.
fn is_empty(stack: &ItemStack) -> bool {
    if stack.count == 0 {
        return true;
    }
    let id = stack.item.split('[').next().unwrap_or(&stack.item);
    matches!(id, "air" | ":air" | "minecraft:air")
}

/// The modifiers `stack` grants, with its item's from `items`.
pub fn attribute_modifiers<'a>(stack: &ItemStack, items: &'a Items) -> Cow<'a, [ModifierRow]> {
    if is_empty(stack) {
        return Cow::Borrowed(&[]);
    }
    stack.default_attribute_modifiers(items)
}

/// `attribute_modifiers` with the item's list given: `default`.
pub fn attribute_modifiers_or<'a>(
    stack: &ItemStack,
    default: &'a [ModifierRow],
) -> Cow<'a, [ModifierRow]> {
    if is_empty(stack) {
        return Cow::Borrowed(&[]);
    }
    stack.default_attribute_modifiers_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_rows() -> Vec<ModifierRow> {
        vec![ModifierRow {
            attribute: "minecraft:attack_damage".to_owned(),
            id: "minecraft:base_attack_damage".to_owned(),
            amount: 6.0,
            operation: "add_value".to_owned(),
            slot: "mainhand".to_owned(),
        }]
    }

    #[test]
    fn an_empty_stack_grants_no_modifiers() {
        let default = default_rows();
        // Count reached zero: the item's rows no longer apply.
        let spent = ItemStack::new("minecraft:diamond_sword", 0);
        assert!(attribute_modifiers_or(&spent, &default).is_empty());
        // The air stack, in every spelling the empty check accepts.
        for air in ["minecraft:air", "air", ":air", "minecraft:air[foo=bar]"] {
            let stack = ItemStack::new(air, 1);
            assert!(
                attribute_modifiers_or(&stack, &default).is_empty(),
                "{air} must grant no modifiers"
            );
        }
        // A foreign `custom:air` is a real item, and a live stack keeps
        // its item's rows.
        for live in ["custom:air", "minecraft:diamond_sword"] {
            let stack = ItemStack::new(live, 1);
            assert_eq!(&*attribute_modifiers_or(&stack, &default), &default[..]);
        }
    }
}
