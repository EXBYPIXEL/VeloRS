//! Copied from Horizon `horizon-mod-vocab/src/item/stations.rs`
//! (AnvilResult; Wire derive removed).
use super::item_stack::ItemStack;

#[derive(Clone, Debug, Default, PartialEq)]
// exhaustive: the game builds it with a literal; mods only read it
pub struct AnvilResult {
    pub result: Option<ItemStack>,
    /// Level cost (the `cost` data slot).
    pub cost: i32,
    /// Material items consumed from the second slot on take.
    pub repair_item_count_cost: u32,
    pub only_renaming: bool,
}
