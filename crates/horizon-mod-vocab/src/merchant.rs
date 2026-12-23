//! Copied from Horizon `horizon-mod-vocab/src/item/merchant.rs` (Wire derives
//! and Host-backed methods removed; see the note at the end of the impl).
//! Owned trading snapshots; the game keeps its own trading state and validates writes.
use crate::item::item_stack::ItemStack;

/// An item payment, with an optional exact component predicate.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ItemCost {
    /// Item and minimum count required for this payment.
    pub stack: ItemStack,
}
impl ItemCost {
    /// Construct a payment from a nonempty item value.
    pub fn new(stack: ItemStack) -> Self {
        Self { stack }
    }
    /// Whether `stack` matches the payment's identity and explicit component predicate.
    pub fn test(&self, stack: &ItemStack) -> bool {
        // Damage is stored separately from the component patch, so a
        // damage-only predicate has `components() == None`; it must still
        // be checked instead of matching every damage state.
        let has_predicate =
            self.stack.components().is_some() || self.stack.damage_component().is_some();
        stack.same_item(&self.stack) && (!has_predicate || stack.same_components(&self.stack))
    }
}

/// A merchant offer copied at an API boundary, not a reference into the game's trade table.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct MerchantOffer {
    /// Undiscounted first payment.
    pub base_cost_a: ItemCost,
    /// Optional second payment.
    pub cost_b: Option<ItemCost>,
    /// Items received in exchange.
    pub result: ItemStack,
    /// Trades already performed since restocking.
    pub uses: i32,
    /// Trades allowed before the offer is out of stock.
    pub max_uses: i32,
    /// Whether completing this trade awards experience.
    pub reward_exp: bool,
    /// Player-specific price adjustment.
    pub special_price_diff: i32,
    /// Demand accumulated during restocking.
    pub demand: i32,
    /// Multiplier for demand and reputation price adjustments.
    pub price_multiplier: f32,
    /// Villager experience awarded by this trade.
    pub xp: i32,
}
impl MerchantOffer {
    /// Construct an unused offer with explicit payments, output, limits and experience.
    /// Discounts and demand begin at zero; completing it rewards experience.
    pub fn new(
        base_cost_a: ItemCost,
        cost_b: Option<ItemCost>,
        result: ItemStack,
        max_uses: i32,
        xp: i32,
        price_multiplier: f32,
    ) -> Self {
        Self {
            base_cost_a,
            cost_b,
            result,
            uses: 0,
            max_uses,
            reward_exp: true,
            special_price_diff: 0,
            demand: 0,
            price_multiplier,
            xp,
        }
    }
    /// The optional second payment.
    pub fn cost_b(&self) -> Option<ItemStack> {
        self.cost_b.as_ref().map(|cost| cost.stack.clone())
    }
    /// Whether this offer has exhausted its uses.
    /// A corrupt `max_uses <= 0` is never tradeable even when `uses`
    /// is also corrupt-negative: raw `-5 >= 0` is false, so the bare
    /// comparison let such a snapshot (the API conversion copies both
    /// counts raw) report stock against a zero/negative limit, while
    /// the engine mirror (`horizon_client::merchant`) already refuses
    /// it. A negative `uses` against a positive limit stays tradeable,
    /// as `updated_demand` harmonizes it to an unused trade.
    pub fn out_of_stock(&self) -> bool {
        self.max_uses <= 0 || self.uses >= self.max_uses
    }
    /// Apply `MerchantOffer.updateDemand` to this snapshot.
    /// Single owner: `horizon_core::trading::updated_demand`
    /// (Java `int` wrapping; the former inline formula here
    /// panicked on overflow in debug builds).
    pub fn update_demand(&mut self) {
        self.demand = horizon_core::trading::updated_demand(
            self.demand, self.uses, self.max_uses);
    }
    // Host-backed price queries (`cost_a_count`, `cost_a`, `satisfied_by`,
    // `take`) are not in the Bedrock shim: they need the game's item
    // metadata host, which a Bedrock server does not provide to mods here.
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ItemKey;

    fn stack(damage: Option<u32>) -> ItemStack {
        let mut stack = ItemStack::of(ItemKey::intern("minecraft:iron_sword"));
        if let Some(damage) = damage {
            stack.set_damage(damage);
        }
        stack
    }

    #[test]
    fn item_cost_test_enforces_damage_only_predicate() {
        let cost = ItemCost::new(stack(Some(5)));
        assert!(cost.stack.components().is_none());
        assert!(cost.test(&stack(Some(5))));
        assert!(!cost.test(&stack(None)));
        assert!(!cost.test(&stack(Some(6))));
    }

    #[test]
    fn item_cost_test_without_predicate_ignores_damage() {
        let cost = ItemCost::new(stack(None));
        assert!(cost.test(&stack(None)));
        assert!(cost.test(&stack(Some(5))));
    }

    fn offer(max_uses: i32) -> MerchantOffer {
        MerchantOffer::new(
            ItemCost::new(ItemStack::of(ItemKey::intern("minecraft:emerald"))),
            None,
            ItemStack::of(ItemKey::intern("minecraft:bread")),
            max_uses,
            2,
            0.05,
        )
    }

    /// Regression: raw `-5 >= 0` is false, so a corrupt negative
    /// `uses` (copied raw by the API conversion) made a
    /// zero/negative-limit snapshot report stock, diverging from
    /// the engine mirror's never-tradeable rule.
    #[test]
    fn out_of_stock_holds_for_corrupt_negative_uses() {
        let mut zero_limit = offer(0);
        zero_limit.uses = -5;
        assert!(zero_limit.out_of_stock());
        let mut negative_limit = offer(-1);
        negative_limit.uses = -5;
        assert!(negative_limit.out_of_stock());
        // Boundary and normal cases are unchanged.
        assert!(offer(0).out_of_stock());
        let mut at_limit = offer(16);
        at_limit.uses = 16;
        assert!(at_limit.out_of_stock());
        // Negative uses against a positive limit is an unused
        // trade, not exhausted stock.
        let mut unused = offer(16);
        unused.uses = -5;
        assert!(!unused.out_of_stock());
        assert!(!offer(16).out_of_stock());
    }
}
