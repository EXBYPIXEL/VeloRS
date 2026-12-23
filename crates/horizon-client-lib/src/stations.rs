//! Engine station records (`horizon_client::stations`), mirroring
//! `mod_api::item::stations::AnvilResult` with engine item stacks.
use horizon_items::enchant::Enchantments;
use horizon_items::items::ItemStack;
use std::sync::Arc;

/// An anvil result as the engine holds it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnvilResult {
    pub result: Option<ItemStack>,
    /// Level cost (the `cost` data slot).
    pub cost: i32,
    /// Material items consumed from the second slot on take.
    pub repair_item_count_cost: u32,
    pub only_renaming: bool,
}
impl AnvilResult {
    /// Canonical form of this result.
    ///
    /// With no output there is nothing to take, so a level cost, a
    /// material count and `only_renaming` are phantom state: the menu
    /// answer already resets a cancelled result to the default, but a
    /// hand-built or converted record could still carry `cost > 0`
    /// beside `result: None` (or an `ItemStack.EMPTY` spelling — a
    /// zero count or air), and `AnvilUpdate::new` would seed its
    /// editable costs from that phantom. Collapsing every empty
    /// spelling to the default restores the invariant at the type
    /// that owns it.
    ///
    /// A present result is left untouched, signed cost included: a
    /// negative (or zero) cost prevents taking the result rather
    /// than refunding levels, so it must not be clamped away here.
    pub fn normalized(self) -> Self {
        match &self.result {
            Some(stack) if horizon_items::equipment::is_present(stack) => self,
            _ => Self::default(),
        }
    }
}

/// Station tables gameplay reads. Adaptation subset of upstream
/// `StationData`: recipes/brewing/trades/banners/recipe index and the
/// asset `load` are omitted (no Java-client assets in the Bedrock shim).
#[derive(Clone)]
pub struct StationData {
    pub enchantments: Arc<Enchantments>,
    pub professions: Arc<crate::mobs::villager::ResolvedProfessions>,
}
impl Default for StationData {
    fn default() -> Self {
        Self {
            enchantments: Arc::new(Enchantments::default()),
            professions: Arc::new(crate::mobs::villager::ResolvedProfessions::vanilla()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phantom(result: Option<ItemStack>) -> AnvilResult {
        AnvilResult {
            result,
            cost: 5,
            repair_item_count_cost: 3,
            only_renaming: true,
        }
    }

    #[test]
    fn normalized_collapses_every_empty_spelling_to_default() {
        // No output, a zero-count stack and air are all
        // `ItemStack.EMPTY`: none may keep a phantom cost, material
        // count or only-renaming flag.
        assert_eq!(phantom(None).normalized(), AnvilResult::default());
        assert_eq!(
            phantom(Some(ItemStack::new("minecraft:diamond_sword", 0))).normalized(),
            AnvilResult::default()
        );
        assert_eq!(
            phantom(Some(ItemStack::new("minecraft:air", 1))).normalized(),
            AnvilResult::default()
        );
    }

    #[test]
    fn normalized_preserves_present_result_and_signed_cost() {
        // A negative cost prevents taking the result; it is not a
        // refund and must survive normalization unclamped, as must
        // the material count and the only-renaming flag.
        let present = AnvilResult {
            result: Some(ItemStack::new("minecraft:diamond_sword", 1)),
            cost: -2,
            repair_item_count_cost: 3,
            only_renaming: true,
        };
        assert_eq!(present.clone().normalized(), present);
    }
}
