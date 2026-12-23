//! Engine crafting records gameplay converts to/from the `mod_api` ones
//! (shim; see PROVENANCE.md). Shapes mirror upstream
//! `horizon-client/src/crafting/` and the vocab records, with engine
//! stacks. Recipe parsing/matching itself is not vendored: the Bedrock
//! server owns crafting in `src/`. `Ingredient::prepare_components`
//! therefore keeps the rule uncompiled (upstream compiles a component
//! predicate and refuses a bad one) and `resolve_display` answers None.
use horizon_core::nbt::{Compound, Tag};
use horizon_items::firework::FireworkShape;
use horizon_items::items::{ItemStack, Items};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub use mod_api::{IngredientRule, Shape};

/// One recipe ingredient, engine-side.
#[derive(Clone, Debug)]
pub struct Ingredient {
    pub items: HashSet<String>,
    pub order: Vec<String>,
    pub custom: Option<(String, Compound)>,
    pub children: Option<(Shape, Vec<Ingredient>)>,
    pub rule: Option<IngredientRule>,
    /// Validated decoded component predicate upstream; opaque and always
    /// None here (see module docs).
    pub compiled: Option<Arc<()>>,
    pub display: Option<Compound>,
    pub shown: Option<Vec<ItemStack>>,
    pub component_defaults: Arc<HashMap<String, Compound>>,
}

/// The fields an [`Ingredient`] is built from (upstream `IngredientData`).
pub struct IngredientData {
    pub items: HashSet<String>,
    pub order: Vec<String>,
    pub custom: Option<(String, Compound)>,
    pub children: Option<(Shape, Vec<Ingredient>)>,
    pub rule: Option<IngredientRule>,
    pub compiled: Option<Arc<()>>,
    pub display: Option<Compound>,
    pub shown: Option<Vec<ItemStack>>,
    pub component_defaults: Arc<HashMap<String, Compound>>,
}
impl Ingredient {
    pub fn new(data: IngredientData) -> Self {
        // Collapse duplicate display-order entries to their first
        // occurrence, as the vocab `Ingredient::of` does: `items` is a
        // set, so a repeated name in `order` would display/match the
        // same candidate twice. Entries naming no candidate (a
        // separate slot display) and an empty order (non-simple kinds)
        // are kept as given.
        let mut seen = HashSet::new();
        let mut order = data.order;
        order.retain(|name| seen.insert(name.clone()));
        Self {
            items: data.items,
            order,
            custom: data.custom,
            children: data.children,
            rule: data.rule,
            compiled: data.compiled,
            display: data.display,
            shown: data.shown,
            component_defaults: data.component_defaults,
        }
    }
    /// Upstream compiles the component predicate; here the rule is kept
    /// as-is and always accepted (see module docs).
    pub fn prepare_components(&mut self, _items: &Items) -> Option<()> {
        Some(())
    }
    /// The slot display stacks a display compound names; None here (the
    /// display decoder is not vendored).
    pub fn resolve_display(_display: &Compound, _items: &Items) -> Option<Vec<ItemStack>> {
        None
    }
}

/// A recipe as the game holds it, engine-side (upstream `RecipeSnapshot`).
#[derive(Clone, Debug)]
pub struct RecipeSnapshot {
    pub id: String,
    pub kind: String,
    pub json: Arc<serde_json::Value>,
    pub group: String,
    pub ingredients: Vec<Ingredient>,
    pub results: Vec<ItemStack>,
    pub cooking_time: Option<u32>,
    pub experience: Option<f32>,
    pub rule: Option<RecipeRule>,
}

/// An `ItemStackTemplate` in a crafting rule, not an assembled result.
/// The rule decides which input supplies inherited components and, when
/// `item` is absent, the result item. The rule decides the output.
#[derive(Clone, Debug)]
pub struct RecipeTemplate {
    /// Replacement item, or `None` to keep the rule's input item.
    pub item: Option<String>,
    /// Template count, before any material-count addition.
    pub count: u32,
    /// Component patch applied after inherited components, including explicit
    /// removals (`!component`) and zero values; `None` for no patch.
    pub components: Option<Tag>,
}
impl RecipeTemplate {
    /// A template with its parsed replacement item, count and component patch.
    pub fn new(item: Option<String>, count: u32, components: Option<Tag>) -> Self {
        Self {
            item,
            count,
            components,
        }
    }
}

/// An ingredient that chooses a firework star's explosion shape.
#[derive(Clone, Debug)]
pub struct FireworkShapeIngredient {
    /// Shape selected by this ingredient.
    pub shape: FireworkShape,
    /// Items which select the shape.
    pub ingredient: Ingredient,
}
impl FireworkShapeIngredient {
    /// A parsed shape and its ingredient.
    pub fn new(shape: FireworkShape, ingredient: Ingredient) -> Self {
        Self { shape, ingredient }
    }
}

/// A trim pattern registry reference or an inline pattern definition.
#[derive(Clone, Debug)]
pub enum RecipeTrimPattern {
    /// Registry identifier.
    Reference(String),
    /// Inline registry value, including its text component.
    Inline {
        /// Asset identifier.
        asset_id: String,
        /// Description text component in its JSON data form.
        description: Tag,
        /// Whether the pattern is a decal.
        decal: bool,
    },
}

/// The parsed rule of a stonecutting, smithing or special crafting recipe.
/// These are the same resolved ingredients and rules the game uses, not a
/// second recipe implementation. Only `Stonecutting` has a fixed output;
/// every other variant depends on the grid or smithing inputs (components,
/// counts, dyes, trim material, damage or map state). Special crafting
/// results are assembled by [`crate::LevelRef::recipe_for`], not by treating the
/// template as a fixed stack. A mod-defined recipe type keeps its raw JSON
/// instead of inventing a vanilla rule.
#[derive(Clone, Debug)]
pub enum RecipeRule {
    /// A stonecutter input and fixed result.
    Stonecutting {
        /// Accepted input.
        input: Ingredient,
        /// Exact output stack.
        result: ItemStack,
    },
    /// Apply a result template over the base item and its components.
    SmithingTransform {
        /// Optional template slot; absent requires an empty slot.
        template: Option<Ingredient>,
        /// Base slot; supplies the output components.
        base: Ingredient,
        /// Optional addition slot; absent requires an empty slot.
        addition: Option<Ingredient>,
        /// Result template applied to inherited components.
        result: RecipeTemplate,
    },
    /// Apply the pattern using the addition's trim material to the base.
    SmithingTrim {
        /// Template slot.
        template: Ingredient,
        /// Base slot; supplies the output item and components.
        base: Ingredient,
        /// Addition slot; selects the trim material.
        addition: Ingredient,
        /// Registry reference or inline trim pattern.
        pattern: RecipeTrimPattern,
    },
    /// Copy a patterned banner onto a blank banner of the same colour.
    BannerDuplicate {
        /// Banner ingredient.
        banner: Ingredient,
        /// Result template; patterns come from the grid.
        result: RecipeTemplate,
    },
    /// Apply a banner's patterns to an undecorated shield.
    ShieldDecoration {
        /// Banner supplying patterns and colour.
        banner: Ingredient,
        /// Shield to decorate.
        target: Ingredient,
        /// Result template; components come from the grid.
        result: RecipeTemplate,
    },
    /// One input and a bounded number of materials, retaining input components.
    Transmute {
        /// Input supplying the inherited item and components.
        input: Ingredient,
        /// Material ingredient.
        material: Ingredient,
        /// Minimum number of occupied material slots.
        min: usize,
        /// Maximum number of occupied material slots.
        max: usize,
        /// Add the number of materials to the template's result count.
        add_count: bool,
        /// Patch applied after the input's components.
        result: RecipeTemplate,
    },
    /// Dye a target using the grid's dye colours.
    Dye {
        /// Target item.
        target: Ingredient,
        /// Dye items.
        dye: Ingredient,
        /// Template; the resulting colour depends on the grid.
        result: RecipeTemplate,
    },
    /// Imbue materials with the source's potion contents.
    Imbue {
        /// Source of potion contents.
        source: Ingredient,
        /// Material around the source.
        material: Ingredient,
        /// Template receiving the potion contents.
        result: RecipeTemplate,
    },
    /// Copy a written book within the allowed generation range.
    BookCloning {
        /// Written book supplying contents and generation.
        source: Ingredient,
        /// Blank books.
        material: Ingredient,
        /// Minimum allowed source generation.
        min: i32,
        /// Maximum allowed source generation.
        max: i32,
        /// Template; count and book contents depend on the grid.
        result: RecipeTemplate,
    },
    /// Build rockets with flight duration and explosions from the grid.
    FireworkRocket {
        /// Rocket shell.
        shell: Ingredient,
        /// Fuel, whose occupied slots choose flight duration.
        fuel: Ingredient,
        /// Optional stars supplying explosions.
        star: Ingredient,
        /// Rocket template.
        result: RecipeTemplate,
    },
    /// Build a star with colours, shape and effects from the grid.
    FireworkStar {
        /// Colour ingredients.
        dye: Ingredient,
        /// Fuel ingredient.
        fuel: Ingredient,
        /// Optional trail ingredient.
        trail: Ingredient,
        /// Optional twinkle ingredient.
        twinkle: Ingredient,
        /// Shape ingredients, in the parsed rule's order.
        shapes: Vec<FireworkShapeIngredient>,
        /// Star template.
        result: RecipeTemplate,
    },
    /// Add fade colours to an existing star.
    FireworkStarFade {
        /// Fade colour ingredients.
        dye: Ingredient,
        /// Star whose other explosion properties are retained.
        target: Ingredient,
        /// Star template.
        result: RecipeTemplate,
    },
    /// Extend a map when its live map state permits it.
    MapExtending {
        /// Map input.
        map: Ingredient,
        /// Surrounding material.
        material: Ingredient,
        /// Template; map identity and postprocessing depend on the input.
        result: RecipeTemplate,
    },
    /// Build a pot with decorations from the four sides of the grid.
    DecoratedPot {
        /// Back decoration.
        back: Ingredient,
        /// Left decoration.
        left: Ingredient,
        /// Right decoration.
        right: Ingredient,
        /// Front decoration.
        front: Ingredient,
        /// Pot template.
        result: RecipeTemplate,
    },
    /// Repair two damaged items of the same kind; eligibility, damage and
    /// retained curses depend on the input stacks, not a fixed ingredient list.
    RepairItem,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ingredient(items: &[&str], order: &[&str]) -> Ingredient {
        Ingredient::new(IngredientData {
            items: items.iter().map(|name| name.to_string()).collect(),
            order: order.iter().map(|name| name.to_string()).collect(),
            custom: None,
            children: None,
            rule: None,
            compiled: None,
            display: None,
            shown: None,
            component_defaults: Arc::new(HashMap::new()),
        })
    }

    // A repeated name in the display order collapses to its first
    // occurrence (the candidate set holds it once), while an
    // order-only display entry and the candidate set are untouched.
    #[test]
    fn duplicate_order_entries_collapse_to_first_occurrence() {
        let ingredient = ingredient(
            &["minecraft:stone", "minecraft:dirt"],
            &[
                "minecraft:stone",
                "minecraft:dirt",
                "minecraft:stone",
                "minecraft:glass",
                "minecraft:dirt",
                "minecraft:glass",
            ],
        );
        assert_eq!(
            ingredient.order,
            ["minecraft:stone", "minecraft:dirt", "minecraft:glass"]
        );
        assert_eq!(ingredient.items.len(), 2);
        assert!(ingredient.items.contains("minecraft:stone"));
        assert!(ingredient.items.contains("minecraft:dirt"));
    }
}
