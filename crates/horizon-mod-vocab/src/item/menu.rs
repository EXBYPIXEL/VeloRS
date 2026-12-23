//! Copied from Horizon `horizon-mod-vocab/src/item/menu.rs`
//! (AnvilUpdate/AnvilVanilla/GrindstonePlace/GrindstoneTake/AnvilCraft;
//! Wire derives removed).
use super::item_stack::ItemStack;

/// What `AnvilUpdateEvent` asks about once `createResult` made vanilla's
/// result with a left input, and what the mods may change: the `output`,
/// its level `cost` and `material_cost`, the units of `right` used (0 or
/// more than it holds: all of it), each starting at vanilla's.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AnvilUpdate {
    pub left: ItemStack,
    pub right: Option<ItemStack>,
    /// The rename box's text, `None` when the client sent none.
    pub name: Option<String>,
    /// Vanilla's result for these inputs (`getVanillaResult`), whatever
    /// the mods set.
    pub vanilla: AnvilVanilla,
    pub output: Option<ItemStack>,
    /// Signed level cost, preserved as set by `AnvilUpdateEvent.setXpCost`.
    /// A negative cost prevents taking the result (as does zero), not a level refund.
    pub xp_cost: i32,
    pub material_cost: i32,
}
/// `AnvilUpdateEvent.VanillaResult`: the output, level cost and material
/// cost `createResult` made.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AnvilVanilla {
    pub output: Option<ItemStack>,
    pub xp_cost: i32,
    pub material_cost: i32,
}
impl AnvilUpdate {
    /// The question about `vanilla`, the result `createResult` made from
    /// these inputs and name: the output, level cost and material cost
    /// start at its own.
    pub fn new(
        left: ItemStack,
        right: Option<ItemStack>,
        name: Option<String>,
        vanilla: &crate::item::stations::AnvilResult,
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
    pub fn answer(self, cancel: bool, result: &mut crate::item::stations::AnvilResult) {
        if cancel {
            *result = crate::item::stations::AnvilResult::default();
            return;
        }
        result.only_renaming &= self.output == self.vanilla.output;
        result.cost = self.xp_cost;
        result.repair_item_count_cost = self.material_cost.max(0) as u32;
        result.result = self.output;
    }
}
/// Inputs and baseline result for [`PlayerRef::anvil_update`](crate::PlayerRef::anvil_update),
/// mirroring what the vanilla anvil menu supplies to `anvil_update` listeners
/// (`CommonHooks.onAnvilUpdate`).
#[derive(Clone, Debug, PartialEq)]
// exhaustive: mods build this literal to call `PlayerRef::anvil_update`
pub struct AnvilUpdateInputs {
    /// Left anvil input slot.
    pub left: ItemStack,
    /// Optional right anvil input slot (`None` for a rename).
    pub right: Option<ItemStack>,
    /// The rename box's text (`None` when none was sent).
    pub name: Option<String>,
    /// Baseline output stack before listeners run.
    pub output: Option<ItemStack>,
    /// Baseline level cost before listeners run.
    pub xp_cost: i32,
    /// Baseline material cost (units of `right` consumed) before listeners run.
    pub material_cost: i32,
}
impl AnvilUpdateInputs {
    /// Builds an inputs record from the anvil slots, rename text and baseline result.
    pub fn new(
        left: ItemStack,
        right: Option<ItemStack>,
        name: Option<String>,
        output: Option<ItemStack>,
        xp_cost: i32,
        material_cost: i32,
    ) -> Self {
        Self {
            left,
            right,
            name,
            output,
            xp_cost,
            material_cost,
        }
    }
}
/// Edits left by `anvil_update` listeners after
/// [`PlayerRef::anvil_update`](crate::PlayerRef::anvil_update) ran without cancellation.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AnvilUpdateEdits {
    /// Resulting output stack, or `None` for no output.
    pub output: Option<ItemStack>,
    /// Signed level cost preserved from the listeners; zero or less prevents taking the output.
    pub xp_cost: i32,
    /// Material units of `right` consumed; negative values clamp to zero when applied.
    pub material_cost: i32,
}
impl AnvilUpdateEdits {
    /// Builds an edits record from the resulting output and costs.
    pub fn new(output: Option<ItemStack>, xp_cost: i32, material_cost: i32) -> Self {
        Self {
            output,
            xp_cost,
            material_cost,
        }
    }
}
/// What `GrindstoneEvent.OnPlaceItem` asks about once the inputs changed,
/// and what the mods may set: an `output` (none until a mod sets one) and,
/// with it, `xp` (-1 for vanilla's experience). `vanilla_output` is the
/// vanilla's result, to read; set `output` to replace it.
#[derive(Clone, Debug, PartialEq)]
// exhaustive: the game builds it with a literal; mods only read it
pub struct GrindstonePlace {
    pub top: Option<ItemStack>,
    pub bottom: Option<ItemStack>,
    pub vanilla_output: Option<ItemStack>,
    pub output: Option<ItemStack>,
    pub xp: i32,
}
/// A grindstone result taken, as `GrindstoneEvent.OnTakeItem` reports it:
/// the inputs, the experience (-1 for vanilla's, or what OnPlaceItem set)
/// and what the inputs hold afterwards (empty, as vanilla's).
#[derive(Clone, Debug, PartialEq)]
// exhaustive: the game builds it with a literal; mods only read it
pub struct GrindstoneTake {
    pub top: Option<ItemStack>,
    pub bottom: Option<ItemStack>,
    pub xp: i32,
    pub new_top: Option<ItemStack>,
    pub new_bottom: Option<ItemStack>,
}
/// An anvil craft as `AnvilCraftEvent` reports it: the inputs, the result
/// taken, and the menu's experience level cost (`xp_cost`), captured before
/// the take changes anything and shared identically by `anvil_craft_pre` and
/// `anvil_craft_post`.
#[derive(Clone, Debug, PartialEq)]
// exhaustive: the game builds it with a literal; mods only read it
pub struct AnvilCraft {
    pub left: Option<ItemStack>,
    pub right: Option<ItemStack>,
    pub output: ItemStack,
    /// The anvil menu's experience level cost (`AnvilMenu.getCost()`) captured
    /// before the take clears it.
    pub xp_cost: i32,
}

