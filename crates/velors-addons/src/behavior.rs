//! Data-driven behavior-pack definitions: custom items, blocks, and recipes.
//!
//! Schemas per Mojang's data-driven formats (bedrock-samples,
//! learn.microsoft.com): a custom item is `minecraft:item` with a
//! `description.identifier` and a `components` map; a custom block mirrors it;
//! recipes come as `minecraft:recipe_shaped`/`_shapeless`/`_furnace`. This
//! module parses those JSON files into intermediate structs that the engine
//! compiles into the same registry/ECS structures as vanilla content at load
//! time — no per-tick JSON.

use serde_json::Value;

use crate::error::AddonError;

/// A parsed custom item definition.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemDefinition {
    /// Namespaced identifier (`myaddon:ruby`).
    pub identifier: String,
    /// Max stack size (from `minecraft:max_stack_size`, default 64).
    pub max_stack: u8,
    /// Whether it is food (`minecraft:food` present).
    pub is_food: bool,
    /// Food nutrition, if food.
    pub nutrition: Option<i64>,
    /// The raw component keys present (for engine-side handling).
    pub components: Vec<String>,
}

impl ItemDefinition {
    /// Parses a `minecraft:item` JSON document.
    pub fn parse(json: &str) -> Result<Self, AddonError> {
        let root: Value =
            serde_json::from_str(json).map_err(|e| AddonError::Behavior(e.to_string()))?;
        let item = root
            .get("minecraft:item")
            .ok_or_else(|| AddonError::Behavior("missing minecraft:item".into()))?;
        let identifier = item
            .pointer("/description/identifier")
            .and_then(Value::as_str)
            .ok_or_else(|| AddonError::Behavior("missing item identifier".into()))?
            .to_string();

        let components = item.get("components");
        let component_keys = components
            .and_then(Value::as_object)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        let max_stack = components
            .and_then(|c| c.get("minecraft:max_stack_size"))
            .and_then(Value::as_u64)
            .and_then(|n| u8::try_from(n).ok())
            .unwrap_or(64)
            .clamp(1, 64);
        let food = components.and_then(|c| c.get("minecraft:food"));
        let nutrition = food
            .and_then(|f| f.get("nutrition"))
            .and_then(Value::as_i64);

        Ok(Self {
            identifier,
            max_stack,
            is_food: food.is_some(),
            nutrition,
            components: component_keys,
        })
    }
}

/// A parsed custom block definition (identifier + component keys).
#[derive(Debug, Clone, PartialEq)]
pub struct BlockDefinition {
    /// Namespaced identifier.
    pub identifier: String,
    /// The component keys present.
    pub components: Vec<String>,
}

impl BlockDefinition {
    /// Parses a `minecraft:block` JSON document.
    pub fn parse(json: &str) -> Result<Self, AddonError> {
        let root: Value =
            serde_json::from_str(json).map_err(|e| AddonError::Behavior(e.to_string()))?;
        let block = root
            .get("minecraft:block")
            .ok_or_else(|| AddonError::Behavior("missing minecraft:block".into()))?;
        let identifier = block
            .pointer("/description/identifier")
            .and_then(Value::as_str)
            .ok_or_else(|| AddonError::Behavior("missing block identifier".into()))?
            .to_string();
        let components = block
            .get("components")
            .and_then(Value::as_object)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        Ok(Self {
            identifier,
            components,
        })
    }
}

/// A parsed recipe (the data-driven forms).
#[derive(Debug, Clone, PartialEq)]
pub enum RecipeDefinition {
    /// A furnace/smelting recipe: one input → one output.
    Furnace {
        /// Recipe identifier.
        identifier: String,
        /// Input item id.
        input: String,
        /// Output item id.
        output: String,
    },
    /// A shapeless recipe: ingredient list → output.
    Shapeless {
        /// Recipe identifier.
        identifier: String,
        /// Input item ids.
        ingredients: Vec<String>,
        /// Output item id.
        output: String,
    },
}

impl RecipeDefinition {
    /// The recipe's identifier.
    pub fn identifier(&self) -> &str {
        match self {
            RecipeDefinition::Furnace { identifier, .. }
            | RecipeDefinition::Shapeless { identifier, .. } => identifier,
        }
    }

    /// Parses a recipe JSON document (furnace or shapeless).
    pub fn parse(json: &str) -> Result<Self, AddonError> {
        let root: Value =
            serde_json::from_str(json).map_err(|e| AddonError::Behavior(e.to_string()))?;

        if let Some(furnace) = root.get("minecraft:recipe_furnace") {
            let identifier = ident(furnace)?;
            let input = item_id(furnace.get("input"))
                .ok_or_else(|| AddonError::Behavior("furnace recipe missing input".into()))?;
            let output = item_id(furnace.get("output"))
                .ok_or_else(|| AddonError::Behavior("furnace recipe missing output".into()))?;
            return Ok(RecipeDefinition::Furnace {
                identifier,
                input,
                output,
            });
        }
        if let Some(shapeless) = root.get("minecraft:recipe_shapeless") {
            let identifier = ident(shapeless)?;
            let ingredients = shapeless
                .get("ingredients")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(|v| item_id(Some(v))).collect())
                .unwrap_or_default();
            let output = shapeless
                .pointer("/result/item")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| item_id(shapeless.get("result")))
                .ok_or_else(|| AddonError::Behavior("shapeless recipe missing result".into()))?;
            return Ok(RecipeDefinition::Shapeless {
                identifier,
                ingredients,
                output,
            });
        }
        Err(AddonError::Behavior("unrecognized recipe format".into()))
    }
}

fn ident(recipe: &Value) -> Result<String, AddonError> {
    recipe
        .pointer("/description/identifier")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| AddonError::Behavior("recipe missing identifier".into()))
}

/// Extracts an item id from a recipe slot: a bare string, or `{ "item": id }`.
fn item_id(value: Option<&Value>) -> Option<String> {
    let value = value?;
    if let Some(s) = value.as_str() {
        return Some(s.to_string());
    }
    value
        .get("item")
        .and_then(Value::as_str)
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_food_item() {
        let json = r#"{
            "format_version": "1.10",
            "minecraft:item": {
                "description": { "identifier": "minecraft:chorus_fruit" },
                "components": {
                    "minecraft:use_duration": 32,
                    "minecraft:max_stack_size": 16,
                    "minecraft:food": { "nutrition": 4, "can_always_eat": true }
                }
            }
        }"#;
        let item = ItemDefinition::parse(json).unwrap();
        assert_eq!(item.identifier, "minecraft:chorus_fruit");
        assert_eq!(item.max_stack, 16);
        assert!(item.is_food);
        assert_eq!(item.nutrition, Some(4));
        assert!(item.components.contains(&"minecraft:food".to_string()));
    }

    #[test]
    fn item_defaults_stack_and_non_food() {
        let json = r#"{"minecraft:item":{"description":{"identifier":"a:ruby"},"components":{}}}"#;
        let item = ItemDefinition::parse(json).unwrap();
        assert_eq!(item.max_stack, 64);
        assert!(!item.is_food);
    }

    #[test]
    fn parses_a_custom_block() {
        let json = r#"{
            "minecraft:block": {
                "description": { "identifier": "a:ruby_block" },
                "components": { "minecraft:destructible_by_mining": { "seconds_to_destroy": 3 } }
            }
        }"#;
        let block = BlockDefinition::parse(json).unwrap();
        assert_eq!(block.identifier, "a:ruby_block");
        assert!(
            block
                .components
                .contains(&"minecraft:destructible_by_mining".to_string())
        );
    }

    #[test]
    fn parses_a_furnace_recipe() {
        let json = r#"{
            "minecraft:recipe_furnace": {
                "description": { "identifier": "a:smelt_ruby" },
                "input": "a:ruby_ore",
                "output": "a:ruby"
            }
        }"#;
        let recipe = RecipeDefinition::parse(json).unwrap();
        assert_eq!(recipe.identifier(), "a:smelt_ruby");
        assert_eq!(
            recipe,
            RecipeDefinition::Furnace {
                identifier: "a:smelt_ruby".into(),
                input: "a:ruby_ore".into(),
                output: "a:ruby".into(),
            }
        );
    }

    #[test]
    fn parses_a_shapeless_recipe() {
        let json = r#"{
            "minecraft:recipe_shapeless": {
                "description": { "identifier": "a:ruby_from_block" },
                "ingredients": [{ "item": "a:ruby_block" }],
                "result": { "item": "a:ruby", "count": 9 }
            }
        }"#;
        let recipe = RecipeDefinition::parse(json).unwrap();
        match recipe {
            RecipeDefinition::Shapeless {
                ingredients,
                output,
                ..
            } => {
                assert_eq!(ingredients, vec!["a:ruby_block"]);
                assert_eq!(output, "a:ruby");
            }
            RecipeDefinition::Furnace { .. } => panic!("wrong variant"),
        }
    }

    #[test]
    fn unrecognized_or_broken_recipes_error() {
        assert!(RecipeDefinition::parse(r#"{"minecraft:recipe_brewing":{}}"#).is_err());
        assert!(ItemDefinition::parse("{}").is_err());
    }
}
