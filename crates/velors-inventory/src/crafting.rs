//! Crafting recipes and a matcher over the crafting grid.
//!
//! Recipe model follows PocketMine `ShapedRecipe`/`ShapelessRecipe`: a
//! shapeless recipe matches when the grid's non-empty items are a
//! multiset-equal to the ingredient list; a shaped recipe matches its pattern
//! at any origin offset within the grid. Ingredients match by item id (meta
//! and NBT ignored, as most vanilla recipes are id-only).
//!
//! Recipes are matched by ingredient only (no per-recipe RNG), so a given grid
//! deterministically yields the same result.

use velors_registry::ItemTable;

use crate::stack::ItemStack;

/// An ingredient predicate: which item satisfies a recipe cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ingredient {
    /// Empty cell (must be air).
    Empty,
    /// A specific item by network id.
    Item(i32),
}

impl Ingredient {
    /// An ingredient for the item with this name, or [`Ingredient::Empty`] if
    /// the name is unknown (so a bad recipe cell can't match a real item).
    pub fn of(name: &str) -> Self {
        ItemTable::global()
            .by_name(name)
            .map_or(Ingredient::Empty, |item| Ingredient::Item(item.numeric_id))
    }

    fn matches(&self, stack: &ItemStack) -> bool {
        match self {
            Ingredient::Empty => stack.is_empty(),
            Ingredient::Item(id) => !stack.is_empty() && stack.id == *id,
        }
    }
}

/// A crafting recipe.
#[derive(Debug, Clone)]
pub enum Recipe {
    /// Order-independent: the grid's items must equal `ingredients` as a
    /// multiset (ignoring empties).
    Shapeless {
        /// Required items (non-empty).
        ingredients: Vec<Ingredient>,
        /// Crafted result.
        result: ItemStack,
    },
    /// Pattern-based: `width × height` cells matched at any grid offset.
    Shaped {
        /// Pattern width (1–3).
        width: usize,
        /// Pattern height (1–3).
        height: usize,
        /// Row-major cells (`width * height`).
        cells: Vec<Ingredient>,
        /// Crafted result.
        result: ItemStack,
    },
}

/// The crafting grid: a `size × size` square (2 for inventory, 3 for a table).
pub struct Grid<'a> {
    /// Row-major slots.
    pub cells: &'a [ItemStack],
    /// Grid edge length.
    pub size: usize,
}

impl Grid<'_> {
    fn at(&self, x: usize, y: usize) -> &ItemStack {
        &self.cells[y * self.size + x]
    }

    /// The tight bounding box of non-empty cells: `(min_x, min_y, w, h)`, or
    /// `None` if the grid is empty.
    fn bounds(&self) -> Option<(usize, usize, usize, usize)> {
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (self.size, self.size, 0, 0);
        let mut any = false;
        for y in 0..self.size {
            for x in 0..self.size {
                if !self.at(x, y).is_empty() {
                    any = true;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }
        if any {
            Some((min_x, min_y, max_x - min_x + 1, max_y - min_y + 1))
        } else {
            None
        }
    }

    fn non_empty(&self) -> Vec<&ItemStack> {
        self.cells.iter().filter(|s| !s.is_empty()).collect()
    }
}

impl Recipe {
    /// Whether this recipe matches the grid.
    pub fn matches(&self, grid: &Grid) -> bool {
        match self {
            Recipe::Shapeless { ingredients, .. } => Self::matches_shapeless(ingredients, grid),
            Recipe::Shaped {
                width,
                height,
                cells,
                ..
            } => Self::matches_shaped(*width, *height, cells, grid),
        }
    }

    /// The result stack, if this recipe matches.
    pub fn result(&self) -> &ItemStack {
        match self {
            Recipe::Shapeless { result, .. } | Recipe::Shaped { result, .. } => result,
        }
    }

    fn matches_shapeless(ingredients: &[Ingredient], grid: &Grid) -> bool {
        let items = grid.non_empty();
        if items.len() != ingredients.len() {
            return false;
        }
        // Greedy multiset match: each ingredient consumes one distinct item.
        let mut used = vec![false; items.len()];
        for ingredient in ingredients {
            let Some(idx) = items
                .iter()
                .enumerate()
                .position(|(i, stack)| !used[i] && ingredient.matches(stack))
            else {
                return false;
            };
            used[idx] = true;
        }
        true
    }

    fn matches_shaped(width: usize, height: usize, cells: &[Ingredient], grid: &Grid) -> bool {
        let Some((min_x, min_y, bw, bh)) = grid.bounds() else {
            return false;
        };
        // The non-empty footprint must match the pattern's dimensions exactly
        // (so a 2x2 pattern never matches a stray-item 3x3 layout).
        if bw != width || bh != height {
            return false;
        }
        for py in 0..height {
            for px in 0..width {
                let expected = &cells[py * width + px];
                let actual = grid.at(min_x + px, min_y + py);
                if !expected.matches(actual) {
                    return false;
                }
            }
        }
        true
    }
}

/// A set of recipes, matched against a grid.
pub struct RecipeBook {
    recipes: Vec<Recipe>,
}

impl RecipeBook {
    /// An empty book.
    pub fn new() -> Self {
        Self {
            recipes: Vec::new(),
        }
    }

    /// The built-in vanilla starter recipes (enough to bootstrap: planks,
    /// sticks, crafting table, chest, furnace). The full recipe set is
    /// data-driven from the registry in a later pass.
    pub fn vanilla() -> Self {
        let mut book = Self::new();
        let plank_woods = [
            ("oak_log", "oak_planks"),
            ("spruce_log", "spruce_planks"),
            ("birch_log", "birch_planks"),
            ("jungle_log", "jungle_planks"),
            ("acacia_log", "acacia_planks"),
            ("dark_oak_log", "dark_oak_planks"),
        ];
        for (log, planks) in plank_woods {
            if let Some(result) = ItemStack::of(planks, 4) {
                book.add(Recipe::Shapeless {
                    ingredients: vec![Ingredient::of(log)],
                    result,
                });
            }
        }
        if let Some(sticks) = ItemStack::of("stick", 4) {
            book.add(Recipe::Shaped {
                width: 1,
                height: 2,
                cells: vec![Ingredient::of("oak_planks"), Ingredient::of("oak_planks")],
                result: sticks,
            });
        }
        if let Some(table) = ItemStack::of("crafting_table", 1) {
            book.add(Recipe::Shaped {
                width: 2,
                height: 2,
                cells: vec![Ingredient::of("oak_planks"); 4],
                result: table,
            });
        }
        if let Some(chest) = ItemStack::of("chest", 1) {
            let p = Ingredient::of("oak_planks");
            book.add(Recipe::Shaped {
                width: 3,
                height: 3,
                cells: vec![
                    p.clone(),
                    p.clone(),
                    p.clone(),
                    p.clone(),
                    Ingredient::Empty,
                    p.clone(),
                    p.clone(),
                    p.clone(),
                    p,
                ],
                result: chest,
            });
        }
        if let Some(furnace) = ItemStack::of("furnace", 1) {
            let c = Ingredient::of("cobblestone");
            book.add(Recipe::Shaped {
                width: 3,
                height: 3,
                cells: vec![
                    c.clone(),
                    c.clone(),
                    c.clone(),
                    c.clone(),
                    Ingredient::Empty,
                    c.clone(),
                    c.clone(),
                    c.clone(),
                    c,
                ],
                result: furnace,
            });
        }
        book
    }

    /// Adds a recipe.
    pub fn add(&mut self, recipe: Recipe) {
        self.recipes.push(recipe);
    }

    /// Number of recipes.
    pub fn len(&self) -> usize {
        self.recipes.len()
    }

    /// True when the book has no recipes.
    pub fn is_empty(&self) -> bool {
        self.recipes.is_empty()
    }

    /// The first recipe matching the grid, if any.
    pub fn find_match(&self, grid: &Grid) -> Option<&Recipe> {
        self.recipes.iter().find(|recipe| recipe.matches(grid))
    }
}

impl Default for RecipeBook {
    fn default() -> Self {
        Self::vanilla()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(size: usize, items: &[(usize, &str)]) -> Vec<ItemStack> {
        let mut cells = vec![ItemStack::EMPTY; size * size];
        for &(slot, name) in items {
            cells[slot] = ItemStack::of(name, 1).unwrap();
        }
        cells
    }

    #[test]
    fn shapeless_planks_from_a_log_anywhere() {
        let book = RecipeBook::vanilla();
        // A log in any single cell of a 2x2 grid yields planks.
        for slot in 0..4 {
            let cells = grid(2, &[(slot, "oak_log")]);
            let g = Grid {
                cells: &cells,
                size: 2,
            };
            let recipe = book.find_match(&g).expect("log crafts planks");
            assert_eq!(recipe.result().count, 4);
            assert_eq!(
                recipe.result().id,
                ItemStack::of("oak_planks", 1).unwrap().id
            );
        }
    }

    #[test]
    fn shaped_sticks_match_vertical_pattern_at_offset() {
        let book = RecipeBook::vanilla();
        // Two planks stacked vertically in the right column of a 2x2 grid.
        let cells = grid(2, &[(1, "oak_planks"), (3, "oak_planks")]);
        let g = Grid {
            cells: &cells,
            size: 2,
        };
        let recipe = book.find_match(&g).expect("planks craft sticks");
        assert_eq!(recipe.result().id, ItemStack::of("stick", 1).unwrap().id);
    }

    #[test]
    fn shaped_requires_the_exact_footprint() {
        let book = RecipeBook::vanilla();
        // Three planks in an L — not the 2x1 stick pattern, not 2x2 table.
        let cells = grid(
            2,
            &[(0, "oak_planks"), (1, "oak_planks"), (2, "oak_planks")],
        );
        let g = Grid {
            cells: &cells,
            size: 2,
        };
        assert!(book.find_match(&g).is_none(), "L shape matches nothing");
    }

    #[test]
    fn crafting_table_needs_four_planks() {
        let book = RecipeBook::vanilla();
        let cells = grid(
            2,
            &[
                (0, "oak_planks"),
                (1, "oak_planks"),
                (2, "oak_planks"),
                (3, "oak_planks"),
            ],
        );
        let g = Grid {
            cells: &cells,
            size: 2,
        };
        let recipe = book.find_match(&g).unwrap();
        assert_eq!(
            recipe.result().id,
            ItemStack::of("crafting_table", 1).unwrap().id
        );
    }

    #[test]
    fn chest_needs_the_full_ring_on_a_3x3() {
        let book = RecipeBook::vanilla();
        let mut items: Vec<(usize, &str)> = (0..9).map(|s| (s, "oak_planks")).collect();
        items.remove(4); // hollow center
        let cells = grid(3, &items);
        let g = Grid {
            cells: &cells,
            size: 3,
        };
        let recipe = book.find_match(&g).unwrap();
        assert_eq!(recipe.result().id, ItemStack::of("chest", 1).unwrap().id);
    }

    #[test]
    fn empty_grid_matches_nothing() {
        let book = RecipeBook::vanilla();
        let cells = vec![ItemStack::EMPTY; 9];
        let g = Grid {
            cells: &cells,
            size: 3,
        };
        assert!(book.find_match(&g).is_none());
    }
}
