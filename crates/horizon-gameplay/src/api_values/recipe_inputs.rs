//! Read-only recipe inputs: resident inventory limits apply to writes, not predicates.
use super::{ApiStack, EngineStack, StackWriteError, encode_stack};
use horizon_items::items::Items;

/// Validate registry membership once while retaining the registry's shared item identity.
/// Counts and damage are API values, not attempted inventory writes.
pub fn stack(value: &ApiStack, items: &Items) -> Result<EngineStack, StackWriteError> {
    let name = mod_api::__private::item_key_id(value.item()).ok_or(StackWriteError::UnknownItem)?;
    // A bare path and an empty namespace are both `minecraft:` ids
    // (vanilla `Identifier.bySeparator`, the rule `identifier_id` in
    // horizon-items and `qualified` in its recipe sources already
    // apply), while registry keys carry the qualified spelling: an
    // exact-only lookup refused a known `stone` / `:stone` recipe
    // input as unknown. Exact hits still win, so a registry entry
    // stored under the spelling as written is unchanged; a foreign
    // namespace is a different entry and is never rewritten.
    let qualified = match name.split_once(':') {
        Some(("", path)) if !path.is_empty() => Some(format!("minecraft:{path}")),
        Some(_) => None,
        None if !name.is_empty() => Some(format!("minecraft:{name}")),
        None => None,
    };
    let (name, _) = items
        .items
        .get_key_value(name)
        .or_else(|| {
            qualified
                .as_deref()
                .and_then(|qualified| items.items.get_key_value(qualified))
        })
        .ok_or(StackWriteError::UnknownItem)?;
    encode_stack(value, name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_items::items::ItemInfo;
    use std::sync::Arc;

    // A recipe input naming a known item by its bare or
    // empty-namespace spelling resolves to the registry's qualified
    // identity (count untouched: predicates take no resident limit),
    // while the same path under a foreign namespace stays unknown.
    #[test]
    fn bare_recipe_input_resolves_to_qualified_registry_item() {
        let mut items = Items::empty();
        items.items = Arc::new(std::collections::HashMap::from([(
            Arc::from("minecraft:stone"),
            ItemInfo::default(),
        )]));
        for spelling in ["stone", ":stone", "minecraft:stone"] {
            let key = mod_api::__private::item_key(spelling).unwrap();
            let value = ApiStack::new(key, 100).unwrap();
            let stack = stack(&value, &items).unwrap();
            assert_eq!(&*stack.item, "minecraft:stone", "{spelling}");
            assert_eq!(stack.count, 100, "{spelling}");
        }
        let key = mod_api::__private::item_key("custom:stone").unwrap();
        let value = ApiStack::new(key, 1).unwrap();
        assert_eq!(
            stack(&value, &items).err(),
            Some(StackWriteError::UnknownItem)
        );
    }
}
