//! One installer for the world library test binary; observations belong to each test thread.
use super::*;
thread_local! {
    static CONTEXT: std::cell::RefCell<Option<(String, Option<LootStack>)>> = const { std::cell::RefCell::new(None) };
    static ABILITY: std::cell::RefCell<Option<(String, String)>> = const { std::cell::RefCell::new(None) };
}
pub(crate) fn take_context() -> Option<(String, Option<LootStack>)> {
    CONTEXT.with(|v| v.take())
}
pub(crate) fn take_ability() -> Option<(String, String)> {
    ABILITY.with(|v| v.take())
}
/// The one condition kind this fixture claims. The hook is
/// authoritative for its kind (see `NativeLoadHooks::bedrock`): a
/// caller may preset `holds`, and an unclaimed kind must fail
/// either way instead of leaking a preset `true` through as a
/// passed mod condition, exactly as the Bedrock placeholder and
/// the uninstalled dispatch answer it.
fn fixture_loot_condition(
    kind: &str,
    _data: &Value,
    ctx: &LootContext<'_>,
    holds: &mut bool,
    _tags: &dyn LootTags,
) {
    if kind == "test:query" {
        CONTEXT.with(|v| {
            *v.borrow_mut() = Some((ctx.table_id().to_owned(), ctx.queried_stack.clone()))
        });
        *holds = true;
    } else {
        *holds = false;
    }
}
pub(crate) fn install() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        assert!(
            super::install(NativeLoadHooks {
                item_ability_default: |item, ability, tags| match ability {
                    "shears_dig" => item == "minecraft:shears",
                    "sword_sweep" => tags.contains("item", "minecraft:swords", item),
                    _ => false,
                },
                loot_table_load: |_, _, _| {},
                modify_default_components: |_, item, components| match item {
                    "a:raised" => {
                        components.insert("minecraft:max_stack_size".into(), 500.into());
                    }
                    "a:zero" => {
                        components.insert("minecraft:max_stack_size".into(), 0.into());
                    }
                    "a:huge" => {
                        components.insert("minecraft:max_stack_size".into(), u64::MAX.into());
                    }
                    "a:string" => {
                        components.insert("minecraft:max_stack_size".into(), "500".into());
                    }
                    "a:removed" => {
                        components.remove("minecraft:max_stack_size");
                    }
                    _ => {}
                },
                loot_function: |_, _, _, _, _| {},
                loot_condition: fixture_loot_condition,
                loot_ability: |tool, ability, holds| {
                    ABILITY
                        .with(|v| *v.borrow_mut() = Some((tool.item.clone(), ability.to_owned())));
                    if tool.item == "test:grant" && ability == "shears_dig" {
                        *holds = true;
                    }
                    if tool.item == "test:deny" {
                        *holds = false;
                    }
                },
            })
            .is_ok()
        );
    });
}

/// An unclaimed kind fails even on a preset `true`; the claimed
/// kind still passes and records its context for `take_context`.
#[test]
fn unclaimed_condition_fails_instead_of_leaking_preset() {
    struct NoTags;
    impl LootTags for NoTags {
        fn members(&self, _: &str, _: &str) -> Vec<String> {
            Vec::new()
        }
    }
    let ctx = LootContext {
        queried_table_id: Some("test:table".into()),
        queried_stack: None,
        entity: None,
        damage: None,
        player: None,
        tool: None,
        block: None,
        luck: 0.0,
        biome: None,
        seed: 0,
        place: None,
    };
    let _ = take_context();
    for start in [false, true] {
        let mut holds = start;
        fixture_loot_condition("test:other", &Value::Null, &ctx, &mut holds, &NoTags);
        assert!(!holds, "unclaimed condition preset {start} must fail");
    }
    assert!(take_context().is_none(), "unclaimed kind records nothing");
    let mut holds = false;
    fixture_loot_condition("test:query", &Value::Null, &ctx, &mut holds, &NoTags);
    assert!(holds);
    assert_eq!(
        take_context().map(|(id, stack)| (id, stack.is_none())),
        Some(("test:table".to_owned(), true))
    );
}
