//! Dropped-item entities and pickup logic.
//!
//! Behavior follows PocketMine `ItemEntity`: a dropped stack sits in the world
//! with a pickup delay, despawns after a lifetime, merges with nearby item
//! entities of the same stack, and is collected when a player comes within
//! range. Merge and pickup radii match the `[entities]` config defaults.

use velors_inventory::ItemStack;

/// The item stack carried by a dropped-item entity (a component).
#[derive(Debug, Clone)]
pub struct ItemEntity {
    /// The dropped stack.
    pub stack: ItemStack,
    /// Ticks before the item can be picked up (throw cooldown).
    pub pickup_delay: u32,
    /// Ticks lived; the item despawns at [`ItemEntity::despawn_ticks`].
    pub age: u32,
}

impl ItemEntity {
    /// Default despawn age (vanilla: 5 minutes at 20 TPS).
    pub const DEFAULT_DESPAWN_TICKS: u32 = 6000;
    /// Default pickup delay when a player drops an item (vanilla: 0.5s).
    pub const DEFAULT_PICKUP_DELAY: u32 = 10;

    /// A freshly dropped item with the default pickup delay.
    pub fn dropped(stack: ItemStack) -> Self {
        Self {
            stack,
            pickup_delay: Self::DEFAULT_PICKUP_DELAY,
            age: 0,
        }
    }

    /// An item placed with no pickup delay (block break drops, spawners).
    pub fn spawned(stack: ItemStack) -> Self {
        Self {
            stack,
            pickup_delay: 0,
            age: 0,
        }
    }

    /// Advances one tick: decrements the pickup delay and ages the item.
    /// Returns true when the item should despawn.
    pub fn tick(&mut self) -> bool {
        self.pickup_delay = self.pickup_delay.saturating_sub(1);
        self.age += 1;
        self.age >= Self::DEFAULT_DESPAWN_TICKS
    }

    /// Whether a player may pick this item up now.
    pub fn can_be_picked_up(&self) -> bool {
        self.pickup_delay == 0 && !self.stack.is_empty()
    }

    /// Merges another dropped item into this one if the stacks match and there
    /// is room; returns true if the other item was fully consumed.
    pub fn merge(&mut self, other: &mut ItemEntity) -> bool {
        if !self.stack.can_stack_with(&other.stack) {
            return false;
        }
        self.stack.merge_from(&mut other.stack);
        // Reset age on merge so combined stacks live the full lifetime.
        self.age = 0;
        other.stack.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pickup_delay_counts_down() {
        let mut item = ItemEntity::dropped(ItemStack::of("stone", 1).unwrap());
        assert!(!item.can_be_picked_up(), "delayed after drop");
        for _ in 0..ItemEntity::DEFAULT_PICKUP_DELAY {
            item.tick();
        }
        assert!(item.can_be_picked_up());
    }

    #[test]
    fn spawned_items_are_immediately_collectible() {
        let item = ItemEntity::spawned(ItemStack::of("stone", 1).unwrap());
        assert!(item.can_be_picked_up());
    }

    #[test]
    fn items_despawn_after_their_lifetime() {
        let mut item = ItemEntity::spawned(ItemStack::of("dirt", 1).unwrap());
        let mut despawned = false;
        for _ in 0..ItemEntity::DEFAULT_DESPAWN_TICKS {
            if item.tick() {
                despawned = true;
                break;
            }
        }
        assert!(despawned);
    }

    #[test]
    fn matching_items_merge() {
        let mut a = ItemEntity::spawned(ItemStack::of("stone", 30).unwrap());
        let mut b = ItemEntity::spawned(ItemStack::of("stone", 20).unwrap());
        assert!(a.merge(&mut b));
        assert_eq!(a.stack.count, 50);
        assert!(b.stack.is_empty());
    }

    #[test]
    fn different_items_do_not_merge() {
        let mut a = ItemEntity::spawned(ItemStack::of("stone", 1).unwrap());
        let mut b = ItemEntity::spawned(ItemStack::of("dirt", 1).unwrap());
        assert!(!a.merge(&mut b));
        assert_eq!(b.stack.count, 1);
    }
}
