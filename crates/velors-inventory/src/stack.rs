//! [`ItemStack`]: the server-side item representation and vanilla stacking
//! rules.
//!
//! Stacking logic follows PocketMine `Item::canStackWith` / `Inventory`
//! merge behavior and Bedrock defaults: two stacks merge only when their item
//! id, metadata, and NBT tag match, and the merged count is capped at the
//! item's max stack size (`ItemTable`).

use velors_registry::ItemTable;

/// A stack of a single item type.
///
/// The empty stack (air) is represented by [`ItemStack::EMPTY`] — count 0 and
/// the air id — rather than an `Option`, so inventory slots are always a valid
/// stack and merge/split math needs no special-casing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemStack {
    /// Item network numeric id (`ItemTable`); 0 = air/empty.
    pub id: i32,
    /// Metadata / damage / aux value.
    pub meta: i16,
    /// Stack size; 0 for the empty stack.
    pub count: u16,
    /// Opaque item NBT tag (custom name, enchantments, ...), empty by default.
    pub tag: Vec<u8>,
}

impl ItemStack {
    /// The empty stack (air).
    pub const EMPTY: Self = Self {
        id: 0,
        meta: 0,
        count: 0,
        tag: Vec::new(),
    };

    /// A stack of `count` items of the given network id and metadata.
    pub fn new(id: i32, meta: i16, count: u16) -> Self {
        if id == 0 || count == 0 {
            return Self::EMPTY;
        }
        Self {
            id,
            meta,
            count,
            tag: Vec::new(),
        }
    }

    /// Looks up an item by name and builds a stack of it, or `None` if unknown.
    pub fn of(name: &str, count: u16) -> Option<Self> {
        ItemTable::global()
            .by_name(name)
            .map(|item| Self::new(item.numeric_id, 0, count))
    }

    /// True for the empty (air) stack.
    pub fn is_empty(&self) -> bool {
        self.id == 0 || self.count == 0
    }

    /// This item's max stack size from the registry (defaults to 64 if the id
    /// is unknown, matching vanilla's tolerant behavior).
    pub fn max_stack(&self) -> u16 {
        if self.is_empty() {
            return 64;
        }
        ItemTable::global()
            .by_numeric_id(self.id)
            .map_or(64, |item| u16::from(item.max_stack))
    }

    /// Whether two stacks are the same item (id + meta + tag) and can merge.
    /// Count is ignored; empties never stack with anything.
    pub fn can_stack_with(&self, other: &Self) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.id == other.id
            && self.meta == other.meta
            && self.tag == other.tag
    }

    /// Merges as much of `other` into `self` as the max stack allows, mutating
    /// both; returns how many items moved. No-op unless the stacks merge.
    pub fn merge_from(&mut self, other: &mut Self) -> u16 {
        if self.is_empty() {
            // Empty target: absorb the other stack's identity, then fill.
            if other.is_empty() {
                return 0;
            }
            *self = other.clone();
            let capped = self.count.min(self.max_stack());
            let moved = capped;
            self.count = capped;
            other.count -= moved;
            if other.count == 0 {
                *other = Self::EMPTY;
            }
            return moved;
        }
        if !self.can_stack_with(other) {
            return 0;
        }
        let room = self.max_stack().saturating_sub(self.count);
        let moved = room.min(other.count);
        self.count += moved;
        other.count -= moved;
        if other.count == 0 {
            *other = Self::EMPTY;
        }
        moved
    }

    /// Splits `amount` items off into a new stack, reducing `self`. Clamped to
    /// the available count; empties `self` when it reaches zero.
    #[must_use = "the split-off stack must be placed somewhere or items are lost"]
    pub fn split(&mut self, amount: u16) -> Self {
        if self.is_empty() || amount == 0 {
            return Self::EMPTY;
        }
        let taken = amount.min(self.count);
        let mut out = self.clone();
        out.count = taken;
        self.count -= taken;
        if self.count == 0 {
            *self = Self::EMPTY;
        }
        out
    }
}

impl Default for ItemStack {
    fn default() -> Self {
        Self::EMPTY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_stack_helpers() {
        let empty = ItemStack::EMPTY;
        assert!(empty.is_empty());
        assert_eq!(ItemStack::new(1, 0, 0), ItemStack::EMPTY);
        assert_eq!(ItemStack::new(0, 0, 5), ItemStack::EMPTY);
    }

    #[test]
    fn stacks_of_the_same_item_merge_up_to_the_cap() {
        let mut a = ItemStack::of("stone", 40).unwrap();
        let mut b = ItemStack::of("stone", 40).unwrap();
        let moved = a.merge_from(&mut b);
        assert_eq!(moved, 24, "stone caps at 64");
        assert_eq!(a.count, 64);
        assert_eq!(b.count, 16);
    }

    #[test]
    fn different_items_do_not_merge() {
        let mut stone = ItemStack::of("stone", 10).unwrap();
        let mut dirt = ItemStack::of("dirt", 10).unwrap();
        assert_eq!(stone.merge_from(&mut dirt), 0);
        assert_eq!(stone.count, 10);
        assert_eq!(dirt.count, 10);
    }

    #[test]
    fn tags_and_meta_gate_stacking() {
        let a = ItemStack::of("stone", 1).unwrap();
        let mut b = ItemStack::of("stone", 1).unwrap();
        b.meta = 1;
        assert!(!a.can_stack_with(&b));
        b.meta = 0;
        b.tag = vec![1, 2, 3];
        assert!(!a.can_stack_with(&b));
    }

    #[test]
    fn unstackable_items_cap_at_one() {
        let mut a = ItemStack::of("diamond_sword", 1).unwrap();
        let mut b = ItemStack::of("diamond_sword", 1).unwrap();
        assert_eq!(a.max_stack(), 1);
        assert_eq!(a.merge_from(&mut b), 0, "sword is full at 1");
    }

    #[test]
    fn merge_into_empty_absorbs_and_caps() {
        let mut target = ItemStack::EMPTY;
        let mut source = ItemStack::of("stone", 100).unwrap();
        let moved = target.merge_from(&mut source);
        assert_eq!(moved, 64);
        assert_eq!(target, ItemStack::of("stone", 64).unwrap());
        assert_eq!(source.count, 36);
    }

    #[test]
    fn split_takes_and_reduces() {
        let mut stack = ItemStack::of("stone", 10).unwrap();
        let taken = stack.split(3);
        assert_eq!(taken.count, 3);
        assert_eq!(stack.count, 7);
        let rest = stack.split(100);
        assert_eq!(rest.count, 7);
        assert!(stack.is_empty());
    }
}
