//! Engine menu records (`horizon_client::menu`), mirroring
//! `mod_api::item::menu` with engine item stacks.
use horizon_items::items::ItemStack;

/// Vanilla's anvil result for the current inputs.
#[derive(Clone, Debug, PartialEq)]
pub struct AnvilVanilla {
    pub output: Option<ItemStack>,
    pub xp_cost: i32,
    pub material_cost: i32,
}

/// What `AnvilUpdateEvent` asks about, engine side.
#[derive(Clone, Debug, PartialEq)]
pub struct AnvilUpdate {
    pub left: ItemStack,
    pub right: Option<ItemStack>,
    pub name: Option<String>,
    pub vanilla: AnvilVanilla,
    pub output: Option<ItemStack>,
    pub xp_cost: i32,
    pub material_cost: i32,
}

impl AnvilUpdate {
    /// The question about `vanilla`, the result `createResult` made from
    /// these inputs and name: the output, level cost and material cost
    /// start at its own. Mirrors `mod_api::item::menu::AnvilUpdate::new`;
    /// without it every engine caller hand-seeded those three fields and
    /// could start them anywhere but at vanilla's.
    pub fn new(
        left: ItemStack,
        right: Option<ItemStack>,
        name: Option<String>,
        vanilla: &crate::stations::AnvilResult,
    ) -> Self {
        let vanilla = AnvilVanilla {
            output: vanilla.result.clone(),
            xp_cost: vanilla.cost,
            material_cost: i32::try_from(vanilla.repair_item_count_cost).unwrap_or(i32::MAX),
        };
        Self {
            left,
            right,
            name,
            output: vanilla.output.clone(),
            xp_cost: vanilla.xp_cost,
            material_cost: vanilla.material_cost,
            vanilla,
        }
    }

    /// The mods' answer, in place of `result`: a cancel leaves no result at
    /// cost 0; otherwise their output, signed level cost and nonnegative
    /// material cost. A changed output is no longer only a rename.
    /// Mirrors `mod_api::item::menu::AnvilUpdate::answer`.
    pub fn answer(self, cancel: bool, result: &mut crate::stations::AnvilResult) {
        if cancel {
            *result = crate::stations::AnvilResult::default();
            return;
        }
        result.only_renaming &= self.output == self.vanilla.output;
        result.cost = self.xp_cost;
        result.repair_item_count_cost = self.material_cost.max(0) as u32;
        result.result = self.output;
    }
}

/// An anvil craft as reported, engine side.
#[derive(Clone, Debug, PartialEq)]
pub struct AnvilCraft {
    pub left: Option<ItemStack>,
    pub right: Option<ItemStack>,
    pub output: ItemStack,
    pub xp_cost: i32,
}

/// Grindstone inputs/output question, engine side.
#[derive(Clone, Debug, PartialEq)]
pub struct GrindstonePlace {
    pub top: Option<ItemStack>,
    pub bottom: Option<ItemStack>,
    pub vanilla_output: Option<ItemStack>,
    pub output: Option<ItemStack>,
    pub xp: i32,
}

/// A grindstone result taken, engine side.
#[derive(Clone, Debug, PartialEq)]
pub struct GrindstoneTake {
    pub top: Option<ItemStack>,
    pub bottom: Option<ItemStack>,
    pub xp: i32,
    pub new_top: Option<ItemStack>,
    pub new_bottom: Option<ItemStack>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stations::AnvilResult;

    fn vanilla() -> AnvilResult {
        AnvilResult {
            result: Some(ItemStack::new("minecraft:diamond_sword", 1)),
            cost: 3,
            repair_item_count_cost: 2,
            only_renaming: true,
        }
    }

    #[test]
    fn new_seeds_editable_fields_from_vanilla_and_saturates_material() {
        let mut result = vanilla();
        result.repair_item_count_cost = u32::MAX;
        let update = AnvilUpdate::new(
            ItemStack::new("minecraft:diamond_sword", 1),
            None,
            Some("Excalibur".to_owned()),
            &result,
        );
        assert_eq!(update.output, update.vanilla.output);
        assert_eq!(update.xp_cost, 3);
        assert_eq!(update.material_cost, i32::MAX);
        assert_eq!(update.vanilla.material_cost, i32::MAX);
    }

    #[test]
    fn answer_cancel_clears_result_and_changed_output_ends_only_renaming() {
        let mut result = vanilla();
        let mut update = AnvilUpdate::new(
            ItemStack::new("minecraft:diamond_sword", 1),
            None,
            None,
            &result,
        );
        update.output = Some(ItemStack::new("minecraft:netherite_sword", 1));
        update.xp_cost = -1;
        update.material_cost = -5;
        update.answer(false, &mut result);
        assert!(!result.only_renaming);
        assert_eq!(result.cost, -1);
        assert_eq!(result.repair_item_count_cost, 0);
        assert_eq!(
            result.result,
            Some(ItemStack::new("minecraft:netherite_sword", 1))
        );

        let update = AnvilUpdate::new(
            ItemStack::new("minecraft:diamond_sword", 1),
            None,
            None,
            &result,
        );
        update.answer(true, &mut result);
        assert_eq!(result, AnvilResult::default());
    }

    #[test]
    fn answer_unchanged_output_keeps_only_renaming() {
        let mut result = vanilla();
        let update = AnvilUpdate::new(
            ItemStack::new("minecraft:diamond_sword", 1),
            None,
            Some("Excalibur".to_owned()),
            &result,
        );
        update.answer(false, &mut result);
        assert!(result.only_renaming);
        assert_eq!(result.cost, 3);
        assert_eq!(result.repair_item_count_cost, 2);
    }
}
