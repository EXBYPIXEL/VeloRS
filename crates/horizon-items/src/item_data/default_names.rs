//! The items' default names where they aren't their description id's translation.
use horizon_client_core::text::Text;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
};

/// Each item whose default `minecraft:item_name` (the loaded `items.json`) is not the
/// translation of its description id, `item.<ns>.<path>` or `block.<ns>.<path>`, as every
/// vanilla item's is: what a content mod declares, such as a translation with arguments.
/// Each item-data load replaces it.
///
/// Bedrock harmonization: ids are keyed canonicalised through Horizon's
/// one identifier owner (`parse_or_keep`, the same canonicalisation
/// `cooldowns` applies to a cooldown group), so a Bedrock stack spelled
/// bare (`stick`) or with an empty namespace (`:stick`) finds the name a
/// defaults table registered as `minecraft:stick`, and a bare defaults
/// entry registers under `minecraft:` instead of being dropped as
/// Horizon's verbatim `split_once(':')` dropped it. An id that is not a
/// valid identifier at all keeps its spelling on both sides, so a
/// content id Horizon would have kept verbatim still matches itself.
///
/// Not yet live in the Bedrock server: no production loader calls `set`
/// (only the test below), the module is still `pub(crate)` in
/// `item_data.rs`, and `ItemStack::item_name` has no production caller,
/// so `of` returns `None` there. Wiring is the integrator's: publish
/// the module, call `set` from the item-data load that owns the
/// defaults snapshot (Horizon: `load_item_data`, right after
/// `ItemData::load`; here the Route B catalog build / `load_with`,
/// feeding the same prototypes `bind_catalog_component_defaults`
/// binds — vanilla prototypes carry no `minecraft:item_name`, so the
/// vanilla map is empty by construction and only content defaults
/// populate it), and give `item_name`/`of` a Bedrock output (a stack
/// with no custom name whose default name differs must reach the
/// client as its display `Name`, else the client localises the item
/// id itself).
static NAMES: RwLock<Option<Arc<HashMap<String, Value>>>> = RwLock::new(None);

/// Keep the default names among `defaults` (item id, its default components) that are not
/// the item's description id.
pub fn set<'a>(defaults: impl IntoIterator<Item = (&'a String, &'a Value)>) {
    let names = defaults
        .into_iter()
        .filter_map(|(id, components)| {
            let name = components.get("minecraft:item_name")?;
            let canonical = horizon_core::identifier::parse_or_keep(id);
            let (namespace, path) = canonical.split_once(':')?;
            let own = |kind: &str| {
                let key = format!("{kind}.{namespace}.{}", path.replace('/', "."));
                serde_json::json!({ "translate": key })
            };
            (*name != own("item") && *name != own("block"))
                .then(|| (canonical, name.clone()))
        })
        .collect();
    *NAMES.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(names));
}

/// `item`'s default name, when it is not its description id's translation.
pub fn of(item: &str) -> Option<Text> {
    let names = NAMES.read().unwrap_or_else(|e| e.into_inner()).clone()?;
    names
        .get(&horizon_core::identifier::parse_or_keep(item))
        .map(horizon_client_core::scoreboard::comp_text)
}

#[cfg(test)]
mod tests {
    use crate::items::ItemStack;

    /// A content item's declared name names its stacks; an item named by its description
    /// id, and a stack's own name, keep theirs.
    #[test]
    fn a_declared_default_name_names_the_stack() {
        let defaults: Vec<(String, serde_json::Value)> = vec![
            (
                "stick_test:table".into(),
                serde_json::json!({"minecraft:item_name": {
                    "translate": "item.stick_test.table",
                    "fallback": "%s",
                    "with": [{"text": "Crafting Table"}],
                }}),
            ),
            (
                "stick_test:plain".into(),
                serde_json::json!({"minecraft:item_name": {"translate": "item.stick_test.plain"}}),
            ),
        ];
        super::set(defaults.iter().map(|(id, c)| (id, c)));
        assert_eq!(
            ItemStack::new("stick_test:table", 1).item_name().as_deref(),
            Some("Crafting Table")
        );
        assert_eq!(ItemStack::new("stick_test:plain", 1).item_name(), None);
        let renamed = crate::item_data::parse_stack(
            r#"{id:"stick_test:table",count:1,components:{"minecraft:item_name":"Workbench"}}"#,
        )
        .unwrap()
        .unwrap();
        assert_eq!(renamed.item_name().as_deref(), Some("Workbench"));

        // Bedrock spellings of one id are one item: a defaults entry
        // registered bare is `minecraft:`'s, a block description id is
        // the item's own name (not a declared default), and a stack
        // spelled bare or with an empty namespace finds the name the
        // namespaced registration kept. A later load replaces the
        // earlier one whole, as Horizon's item-data load does.
        let defaults: Vec<(String, serde_json::Value)> = vec![
            (
                "workbench".into(),
                serde_json::json!({"minecraft:item_name": {"text": "Bench"}}),
            ),
            (
                "minecraft:stone".into(),
                serde_json::json!({"minecraft:item_name": {"translate": "block.minecraft.stone"}}),
            ),
        ];
        super::set(defaults.iter().map(|(id, c)| (id, c)));
        assert_eq!(
            ItemStack::new("minecraft:workbench", 1).item_name().as_deref(),
            Some("Bench")
        );
        assert_eq!(
            ItemStack::new("workbench", 1).item_name().as_deref(),
            Some("Bench")
        );
        assert_eq!(
            ItemStack::new(":workbench", 1).item_name().as_deref(),
            Some("Bench")
        );
        assert_eq!(ItemStack::new("minecraft:stone", 1).item_name(), None);
        assert_eq!(ItemStack::new("stick_test:table", 1).item_name(), None);
    }
}
