//! Engine trading records (`horizon_client::merchant`), mirroring
//! `mod_api::ItemCost`/`MerchantOffer` with engine item stacks.
//! (Upstream: `horizon-client/src/merchant.rs` records; the trading
//! logic itself is not in the Bedrock shim.)
use horizon_items::items::ItemStack;

/// An item payment, with an optional exact component predicate.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemCost {
    pub stack: ItemStack,
}

/// A merchant offer as the engine holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct MerchantOffer {
    pub base_cost_a: ItemCost,
    pub cost_b: Option<ItemCost>,
    pub result: ItemStack,
    pub uses: i32,
    pub max_uses: i32,
    pub reward_exp: bool,
    pub special_price_diff: i32,
    pub demand: i32,
    pub price_multiplier: f32,
    pub xp: i32,
}
impl MerchantOffer {
    /// Construct an unused offer, mirroring
    /// `mod_api::MerchantOffer::new`: discounts and demand
    /// begin at zero; completing it rewards experience.
    /// This record previously had no constructor or offer
    /// behaviour at all, so every engine-side caller had to
    /// struct-literal all ten fields and re-derive the
    /// stock/demand rules the API snapshot already owns —
    /// exactly the inline-duplicate drift `horizon_core::
    /// trading` exists to prevent.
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
    /// Whether this offer has exhausted its uses
    /// (`uses >= max_uses`, as in the API snapshot: an
    /// offer at exactly `max_uses` is out of stock).
    /// A corrupt `max_uses <= 0` is never tradeable even
    /// when `uses` is also corrupt-negative: raw
    /// `-5 >= 0` is false, so the bare comparison let an
    /// offer converted with negative uses (the API
    /// conversion copies both counts raw) trade against
    /// a zero/negative limit — the limit check below is
    /// what makes the never-tradeable rule hold for
    /// every `uses`, not just nonnegative ones. A
    /// negative `uses` against a positive limit stays
    /// tradeable, as `updated_demand` harmonizes it to
    /// an unused trade.
    pub fn out_of_stock(&self) -> bool {
        self.max_uses <= 0 || self.uses >= self.max_uses
    }
    /// Apply `MerchantOffer.updateDemand` on restock.
    /// Single owner: `horizon_core::trading::updated_demand`
    /// (saturating; an inline `demand += uses -
    /// (max_uses - uses)` here would panic on overflow in
    /// debug builds and wrap a near-`i32::MAX` demand to
    /// hugely negative in release, vanishing the demand
    /// surcharge — the wrap-to-cheap outcome that owner
    /// documents).
    pub fn update_demand(&mut self) {
        self.demand = horizon_core::trading::updated_demand(
            self.demand, self.uses, self.max_uses);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_offer(max_uses: i32) -> MerchantOffer {
        MerchantOffer::new(
            ItemCost { stack: ItemStack::new("minecraft:emerald", 1) },
            None,
            ItemStack::new("minecraft:bread", 1),
            max_uses,
            2,
            0.05,
        )
    }

    #[test]
    fn new_offer_defaults_and_stock_boundary() {
        let mut offer = make_offer(16);
        // Constructor defaults mirror the API snapshot.
        assert_eq!(offer.uses, 0);
        assert!(offer.reward_exp);
        assert_eq!(offer.special_price_diff, 0);
        assert_eq!(offer.demand, 0);
        assert!(!offer.out_of_stock());
        // Exactly max_uses is exhausted, not one more trade.
        offer.uses = 15;
        assert!(!offer.out_of_stock());
        offer.uses = 16;
        assert!(offer.out_of_stock());
        // A corrupt non-positive limit is never tradeable.
        assert!(make_offer(0).out_of_stock());
    }

    #[test]
    fn out_of_stock_holds_for_corrupt_negative_uses() {
        // Regression: raw `-5 >= 0` is false, so a corrupt
        // negative `uses` (copied raw by the API
        // conversion) made a zero/negative-limit offer
        // tradeable despite the never-tradeable rule.
        let mut offer = make_offer(0);
        offer.uses = -5;
        assert!(offer.out_of_stock());
        let mut offer = make_offer(-1);
        offer.uses = -5;
        assert!(offer.out_of_stock());
        // Negative uses against a positive limit is an
        // unused trade, not exhausted stock.
        let mut offer = make_offer(16);
        offer.uses = -5;
        assert!(!offer.out_of_stock());
    }

    #[test]
    fn update_demand_delegates_to_saturating_owner() {
        let mut offer = make_offer(16);
        offer.uses = 16;
        offer.update_demand();
        assert_eq!(offer.demand, 16);
        // Near-MAX demand restocking at full uses saturates
        // instead of wrapping negative (debug: panicking).
        offer.demand = i32::MAX - 8;
        offer.update_demand();
        assert_eq!(offer.demand, i32::MAX);
    }
}
