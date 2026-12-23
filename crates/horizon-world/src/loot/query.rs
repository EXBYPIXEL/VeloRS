//! Shared queried parameters and NeoForge conditions for both loot evaluators.
//!
//! Copied from Horizon. The Bedrock harmonization is identifier spelling:
//! Bedrock callers and inline tables commonly carry bare ids
//! (`chests/simple_dungeon`, `shears`), while the copied Java-shaped
//! evaluators and condition tables compare namespaced ids
//! (`minecraft:chests/simple_dungeon`, `minecraft:shears`). This module is
//! the single boundary that canonicalises the queried table id and the
//! queried/tool stack ids through Horizon's `Identifier.parse` owner, so
//! neither evaluator needs its own spelling table. Invalid ids are kept
//! exactly as supplied and therefore simply do not match, never guessed.
use super::LootStack;
use horizon_core::identifier::parse_or_keep;
pub use horizon_core::UNKNOWN_LOOT_TABLE;
use std::{cell::RefCell, rc::Rc};

fn canonical_stack(mut stack: LootStack) -> LootStack {
    stack.item = parse_or_keep(&stack.item);
    for (id, _) in &mut stack.enchantments {
        *id = parse_or_keep(id);
    }
    if let Some(id) = &mut stack.potion {
        *id = parse_or_keep(id);
    }
    for (id, _) in &mut stack.stew_effects {
        *id = parse_or_keep(id);
    }
    for (id, _) in &mut stack.components {
        *id = parse_or_keep(id);
    }
    stack
}

/// Parameters shared unchanged by all nested tables. The first id set wins.
#[derive(Default)]
pub struct LootQuery {
    id: RefCell<Option<String>>,
    /// The stack whose data is being queried. No existing engine caller sets it.
    pub queried_stack: Option<LootStack>,
    /// Tool retained by the world evaluator and its nested tables.
    pub tool: Option<LootStack>,
}
impl LootQuery {
    /// An unset query with stack parameters retained for every nested table.
    pub fn new(queried_stack: Option<LootStack>, tool: Option<LootStack>) -> Self {
        Self {
            id: RefCell::new(None),
            queried_stack: queried_stack.map(canonical_stack),
            tool: tool.map(canonical_stack),
        }
    }
    /// Set once, either by the caller or after the root completes.
    pub fn set_id(&self, id: &str) {
        self.id
            .borrow_mut()
            .get_or_insert_with(|| parse_or_keep(id));
    }
    /// The stored id, if a caller or completed root supplied one.
    pub fn id(&self) -> Option<String> {
        self.id.borrow().clone()
    }
    /// Unset contexts always report the unknown-table fallback.
    pub fn table_id(&self) -> String {
        self.id().unwrap_or_else(|| UNKNOWN_LOOT_TABLE.into())
    }
    /// Root-only completion point, after all nested tables. Nested rolls never call this.
    pub fn finish(&self, id: Option<&str>) {
        self.set_id(id.unwrap_or(UNKNOWN_LOOT_TABLE));
        // arismoko/horizon#1270: the global loot modifier pass belongs here.
    }
}
thread_local! { static QUERY: RefCell<Option<Rc<LootQuery>>> = const { RefCell::new(None) }; }
/// Supply parameters and inspect the root's completed queried id. Restores on unwind.
pub fn with_query<T>(query: Rc<LootQuery>, roll: impl FnOnce() -> T) -> T {
    struct Restore(Option<Rc<LootQuery>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            QUERY.with(|q| *q.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(QUERY.with(|q| q.replace(Some(query))));
    roll()
}
/// A fresh context unless a caller explicitly supplied query parameters.
pub fn current_query() -> Rc<LootQuery> {
    QUERY.with(|q| q.borrow().clone()).unwrap_or_default()
}
/// Recognise stock conditions before the mod-kind fallback, without drawing randomness.
pub fn condition(
    value: &serde_json::Value,
    query: &LootQuery,
    tool: Option<&LootStack>,
    default: impl Fn(&str, &str) -> bool,
) -> Option<bool> {
    match value["type"].as_str()? {
        // The bare spellings are what a Bedrock inline table carries after
        // its generic bare-type normalisation (`minecraft:` is added to a
        // bare `type`); they name the same two NeoForge conditions.
        "neoforge:loot_table_id" | "loot_table_id" | "minecraft:loot_table_id" => Some(
            value["loot_table_id"]
                .as_str()
                .is_some_and(|id| parse_or_keep(id) == query.table_id()),
        ),
        "neoforge:can_item_perform_ability"
        | "can_item_perform_ability"
        | "minecraft:can_item_perform_ability" => Some(
            tool.zip(value["ability"].as_str())
                .is_some_and(|(tool, ability)| {
                    // A tool handed straight to the condition (the items
                    // evaluator's held stack) may still carry the bare
                    // Bedrock spelling; the default table and the native
                    // hook both compare namespaced ids.
                    let tool = canonical_stack(tool.clone());
                    let mut holds = default(&tool.item, ability);
                    crate::native_load_hooks::loot_ability(&tool, ability, &mut holds);
                    holds
                }),
        ),
        _ => None,
    }
}

/// Run a named root with one shared query, completing it after every nested table.
pub fn root<T>(id: &str, roll: impl FnOnce() -> T) -> T {
    let query = current_query();
    with_query(query.clone(), || {
        let result = roll();
        query.finish(Some(id));
        result
    })
}

#[cfg(test)]
mod bedrock_id_tests {
    use super::*;

    fn stack(item: &str) -> LootStack {
        LootStack {
            item: item.to_owned(),
            count: 1,
            damage: 0,
            enchantments: vec![("sharpness".to_owned(), 5)],
            potion: None,
            map: false,
            exploration: None,
            ominous_amplifier: None,
            stew_effects: Vec::new(),
            names: Vec::new(),
            components: vec![("custom_data".to_owned(), None)],
        }
    }

    #[test]
    fn bare_bedrock_ids_meet_the_namespaced_condition() {
        let query = LootQuery::new(Some(stack("shears")), Some(stack(":shears")));
        assert_eq!(query.queried_stack.as_ref().unwrap().item, "minecraft:shears");
        assert_eq!(query.tool.as_ref().unwrap().item, "minecraft:shears");
        assert_eq!(
            query.tool.as_ref().unwrap().enchantments[0].0,
            "minecraft:sharpness"
        );
        assert_eq!(
            query.tool.as_ref().unwrap().components[0].0,
            "minecraft:custom_data"
        );

        // Root finished under the bare spelling, condition written
        // namespaced (and vice versa): one table, one answer.
        query.finish(Some("chests/simple_dungeon"));
        assert_eq!(query.table_id(), "minecraft:chests/simple_dungeon");
        for kind in ["neoforge:loot_table_id", "minecraft:loot_table_id"] {
            let value = serde_json::json!({
                "type": kind,
                "loot_table_id": "minecraft:chests/simple_dungeon",
            });
            assert_eq!(condition(&value, &query, None, |_, _| false), Some(true));
        }
        let other = serde_json::json!({
            "type": "neoforge:loot_table_id",
            "loot_table_id": "example:chests/simple_dungeon",
        });
        assert_eq!(condition(&other, &query, None, |_, _| false), Some(false));

        // First id still wins, and an invalid id is kept, not guessed.
        query.set_id("minecraft:blocks/stone");
        assert_eq!(query.table_id(), "minecraft:chests/simple_dungeon");
        let invalid = LootQuery::default();
        invalid.set_id("Not An Id");
        assert_eq!(invalid.table_id(), "Not An Id");
    }

    #[test]
    fn bare_tool_meets_the_ability_default() {
        let query = LootQuery::default();
        let tool = stack("shears");
        let value = serde_json::json!({
            "type": "can_item_perform_ability",
            "ability": "shears_dig",
        });
        assert_eq!(
            condition(&value, &query, Some(&tool), |item, ability| {
                item == "minecraft:shears" && ability == "shears_dig"
            }),
            Some(true)
        );
        // No tool is still no ability, and unknown kinds stay unrecognised.
        assert_eq!(condition(&value, &query, None, |_, _| true), Some(false));
        let unknown = serde_json::json!({"type": "minecraft:random_chance"});
        assert_eq!(condition(&unknown, &query, Some(&tool), |_, _| true), None);
    }
}
