//! The inventory transaction engine: applies slot moves and crafting to a set
//! of inventories, the server-authoritative core of the Bedrock
//! `ItemStackRequest` system.
//!
//! Model follows pmmp's transaction executor: a request is a list of actions
//! (take / place / swap / drop / destroy / craft) that mutate source and
//! destination slots. This module owns the *effect* of each action on the
//! inventory model; the [`ItemStackRequest`] wire packet decodes into these
//! actions in the session layer. Every action validates its slots and item
//! counts and fails the whole request rather than corrupting state.

use crate::container::Inventory;
use crate::crafting::{Grid, RecipeBook};
use crate::player::PlayerInventory;
use crate::stack::ItemStack;

/// Addresses one slot in the transaction's inventory set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotRef {
    /// A main-inventory slot (0–35).
    Main(usize),
    /// An armor slot (0–3).
    Armor(usize),
    /// The offhand slot.
    Offhand,
    /// The cursor (held) stack.
    Cursor,
    /// A slot in the open container (chest, crafting grid, ...).
    Container(usize),
}

/// One transaction action.
#[derive(Debug, Clone)]
pub enum Action {
    /// Move `count` items from `source` onto `dest` (merging if compatible).
    Take {
        /// Source slot.
        source: SlotRef,
        /// Destination slot.
        dest: SlotRef,
        /// Number of items to move.
        count: u16,
    },
    /// Alias of [`Action::Take`] with the endpoints as the client names them
    /// (place = cursor → slot); kept distinct for faithful request replay.
    Place {
        /// Source slot.
        source: SlotRef,
        /// Destination slot.
        dest: SlotRef,
        /// Number of items to move.
        count: u16,
    },
    /// Swap the entire contents of two slots.
    Swap {
        /// First slot.
        a: SlotRef,
        /// Second slot.
        b: SlotRef,
    },
    /// Drop `count` items from `source` into the world (returned to the caller).
    Drop {
        /// Source slot.
        source: SlotRef,
        /// Number of items to drop.
        count: u16,
    },
    /// Destroy `count` items from `source` (creative delete).
    Destroy {
        /// Source slot.
        source: SlotRef,
        /// Number of items to destroy.
        count: u16,
    },
    /// Consume the crafting grid and place the recipe result on the cursor.
    Craft {
        /// The recipe grid edge length (2 inventory, 3 table).
        grid_size: usize,
        /// How many times to craft (shift-click stacks the result).
        times: u16,
    },
}

/// Errors that fail a transaction (leaving state unchanged).
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TransactionError {
    /// A referenced slot was out of range.
    #[error("slot {0:?} out of range")]
    BadSlot(SlotRef),
    /// Not enough items in the source slot.
    #[error("not enough items in {0:?}")]
    Insufficient(SlotRef),
    /// A move's destination could not hold the items (wrong item / full).
    #[error("destination {0:?} cannot accept the items")]
    DestinationFull(SlotRef),
    /// The crafting grid matched no recipe.
    #[error("no matching recipe")]
    NoRecipe,
}

/// The inventory set a transaction operates on. The container is the currently
/// open UI (crafting grid, chest, ...); `None` for actions that touch only the
/// player's own inventory.
pub struct TransactionContext<'a> {
    /// The player's inventory.
    pub player: &'a mut PlayerInventory,
    /// The open container, if any.
    pub container: Option<&'a mut Inventory>,
    /// Recipes for [`Action::Craft`].
    pub recipes: &'a RecipeBook,
}

/// Items produced by a transaction that leave the inventory set (drops).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct TransactionOutput {
    /// Stacks dropped into the world.
    pub drops: Vec<ItemStack>,
}

impl TransactionContext<'_> {
    fn slot_mut(&mut self, slot: SlotRef) -> Result<&mut ItemStack, TransactionError> {
        match slot {
            SlotRef::Cursor => Ok(&mut self.player.cursor),
            SlotRef::Offhand => Ok(&mut self.player.offhand),
            SlotRef::Main(i) => slot_of(&mut self.player.main, i, slot),
            SlotRef::Armor(i) => slot_of(&mut self.player.armor, i, slot),
            SlotRef::Container(i) => {
                let container = self
                    .container
                    .as_deref_mut()
                    .ok_or(TransactionError::BadSlot(slot))?;
                slot_of(container, i, slot)
            }
        }
    }

    fn clone_slot(&mut self, slot: SlotRef) -> Result<ItemStack, TransactionError> {
        Ok(self.slot_mut(slot)?.clone())
    }

    /// Applies a whole request atomically: validated on a clone, committed only
    /// if every action succeeds. Returns the world-bound drops.
    pub fn apply(&mut self, actions: &[Action]) -> Result<TransactionOutput, TransactionError> {
        // Validate + execute on scratch copies, commit on success.
        let mut player = self.player.clone();
        let mut container = self.container.as_deref().cloned();
        let mut output = TransactionOutput::default();
        {
            let mut scratch = TransactionContext {
                player: &mut player,
                container: container.as_mut(),
                recipes: self.recipes,
            };
            for action in actions {
                scratch.execute(action, &mut output)?;
            }
        }
        *self.player = player;
        if let (Some(dst), Some(src)) = (self.container.as_deref_mut(), container) {
            *dst = src;
        }
        Ok(output)
    }

    fn execute(
        &mut self,
        action: &Action,
        output: &mut TransactionOutput,
    ) -> Result<(), TransactionError> {
        match action {
            Action::Take {
                source,
                dest,
                count,
            }
            | Action::Place {
                source,
                dest,
                count,
            } => self.move_items(*source, *dest, *count),
            Action::Swap { a, b } => self.swap(*a, *b),
            Action::Drop { source, count } => {
                let dropped = self.remove(*source, *count)?;
                if !dropped.is_empty() {
                    output.drops.push(dropped);
                }
                Ok(())
            }
            Action::Destroy { source, count } => self.remove(*source, *count).map(|_| ()),
            Action::Craft { grid_size, times } => self.craft(*grid_size, *times),
        }
    }

    fn move_items(
        &mut self,
        source: SlotRef,
        dest: SlotRef,
        count: u16,
    ) -> Result<(), TransactionError> {
        if source == dest {
            return Ok(());
        }
        let src_stack = self.clone_slot(source)?;
        if src_stack.count < count || count == 0 {
            return Err(TransactionError::Insufficient(source));
        }
        let dest_stack = self.clone_slot(dest)?;
        // Destination must be empty or the same item with room.
        if !dest_stack.is_empty() && !dest_stack.can_stack_with(&src_stack) {
            return Err(TransactionError::DestinationFull(dest));
        }
        let room = dest_stack.max_stack().saturating_sub(dest_stack.count);
        if !dest_stack.is_empty() && room < count {
            return Err(TransactionError::DestinationFull(dest));
        }

        let mut moving = {
            let src = self.slot_mut(source)?;
            src.split(count)
        };
        let dest_ref = self.slot_mut(dest)?;
        dest_ref.merge_from(&mut moving);
        // Any un-merged remainder (shouldn't happen after the room check) goes
        // back to the source to preserve item conservation.
        if !moving.is_empty() {
            let src = self.slot_mut(source)?;
            src.merge_from(&mut moving);
        }
        Ok(())
    }

    fn swap(&mut self, a: SlotRef, b: SlotRef) -> Result<(), TransactionError> {
        if a == b {
            return Ok(());
        }
        let stack_a = self.clone_slot(a)?;
        let stack_b = self.clone_slot(b)?;
        *self.slot_mut(a)? = stack_b;
        *self.slot_mut(b)? = stack_a;
        Ok(())
    }

    fn remove(&mut self, source: SlotRef, count: u16) -> Result<ItemStack, TransactionError> {
        let src = self.slot_mut(source)?;
        if src.count < count || count == 0 {
            return Err(TransactionError::Insufficient(source));
        }
        Ok(src.split(count))
    }

    /// Consumes the crafting grid (container slots `0..grid_size²`) `times`
    /// times and merges the result onto the cursor.
    fn craft(&mut self, grid_size: usize, times: u16) -> Result<(), TransactionError> {
        let container = self
            .container
            .as_deref()
            .ok_or(TransactionError::NoRecipe)?;
        let cells = grid_cells(container, grid_size)?;
        let grid = Grid {
            cells: &cells,
            size: grid_size,
        };
        let result = self
            .recipes
            .find_match(&grid)
            .ok_or(TransactionError::NoRecipe)?
            .result()
            .clone();

        for _ in 0..times.max(1) {
            // Consume one of each non-empty grid cell.
            let container = self
                .container
                .as_deref_mut()
                .ok_or(TransactionError::NoRecipe)?;
            for slot in 0..grid_size * grid_size {
                let cell = container.get(slot).cloned().unwrap_or(ItemStack::EMPTY);
                if !cell.is_empty() {
                    let mut c = container.take(slot);
                    let _ = c.split(1);
                    container.set(slot, c);
                }
            }
            let mut produced = result.clone();
            self.player.cursor.merge_from(&mut produced);
            if !produced.is_empty() {
                // Cursor full — stop crafting further batches.
                break;
            }
        }
        Ok(())
    }
}

fn slot_of(
    inv: &mut Inventory,
    index: usize,
    slot: SlotRef,
) -> Result<&mut ItemStack, TransactionError> {
    if index < inv.size() {
        // `get`/`set` are the public API; reach the slot via a split borrow.
        Ok(inv_slot_mut(inv, index))
    } else {
        Err(TransactionError::BadSlot(slot))
    }
}

/// Mutable slot access without exposing the internal `Vec` publicly.
fn inv_slot_mut(inv: &mut Inventory, index: usize) -> &mut ItemStack {
    inv.slot_mut(index)
}

fn grid_cells(container: &Inventory, grid_size: usize) -> Result<Vec<ItemStack>, TransactionError> {
    let needed = grid_size * grid_size;
    if container.size() < needed {
        return Err(TransactionError::NoRecipe);
    }
    Ok((0..needed)
        .map(|i| container.get(i).cloned().unwrap_or(ItemStack::EMPTY))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> RecipeBook {
        RecipeBook::vanilla()
    }

    #[test]
    fn move_merges_matching_stacks() {
        let mut player = PlayerInventory::new();
        player.main.set(0, ItemStack::of("stone", 30).unwrap());
        player.main.set(1, ItemStack::of("stone", 10).unwrap());
        let recipes = book();
        let mut ctx = TransactionContext {
            player: &mut player,
            container: None,
            recipes: &recipes,
        };
        ctx.apply(&[Action::Take {
            source: SlotRef::Main(1),
            dest: SlotRef::Main(0),
            count: 10,
        }])
        .unwrap();
        assert_eq!(player.main.get(0).unwrap().count, 40);
        assert!(player.main.get(1).unwrap().is_empty());
    }

    #[test]
    fn move_to_incompatible_slot_fails_atomically() {
        let mut player = PlayerInventory::new();
        player.main.set(0, ItemStack::of("stone", 10).unwrap());
        player.main.set(1, ItemStack::of("dirt", 10).unwrap());
        let recipes = book();
        let mut ctx = TransactionContext {
            player: &mut player,
            container: None,
            recipes: &recipes,
        };
        let err = ctx
            .apply(&[Action::Take {
                source: SlotRef::Main(0),
                dest: SlotRef::Main(1),
                count: 5,
            }])
            .unwrap_err();
        assert_eq!(err, TransactionError::DestinationFull(SlotRef::Main(1)));
        // State unchanged.
        assert_eq!(player.main.get(0).unwrap().count, 10);
        assert_eq!(player.main.get(1).unwrap().count, 10);
    }

    #[test]
    fn swap_exchanges_slots() {
        let mut player = PlayerInventory::new();
        player.main.set(0, ItemStack::of("stone", 5).unwrap());
        player.cursor = ItemStack::of("dirt", 3).unwrap();
        let recipes = book();
        let mut ctx = TransactionContext {
            player: &mut player,
            container: None,
            recipes: &recipes,
        };
        ctx.apply(&[Action::Swap {
            a: SlotRef::Main(0),
            b: SlotRef::Cursor,
        }])
        .unwrap();
        assert_eq!(
            player.main.get(0).unwrap().id,
            ItemStack::of("dirt", 1).unwrap().id
        );
        assert_eq!(player.cursor.id, ItemStack::of("stone", 1).unwrap().id);
    }

    #[test]
    fn drop_returns_items_to_the_world() {
        let mut player = PlayerInventory::new();
        player.main.set(0, ItemStack::of("stone", 10).unwrap());
        let recipes = book();
        let mut ctx = TransactionContext {
            player: &mut player,
            container: None,
            recipes: &recipes,
        };
        let output = ctx
            .apply(&[Action::Drop {
                source: SlotRef::Main(0),
                count: 4,
            }])
            .unwrap();
        assert_eq!(output.drops.len(), 1);
        assert_eq!(output.drops[0].count, 4);
        assert_eq!(player.main.get(0).unwrap().count, 6);
    }

    #[test]
    fn insufficient_items_fails() {
        let mut player = PlayerInventory::new();
        player.main.set(0, ItemStack::of("stone", 2).unwrap());
        let recipes = book();
        let mut ctx = TransactionContext {
            player: &mut player,
            container: None,
            recipes: &recipes,
        };
        assert_eq!(
            ctx.apply(&[Action::Drop {
                source: SlotRef::Main(0),
                count: 5
            }])
            .unwrap_err(),
            TransactionError::Insufficient(SlotRef::Main(0))
        );
    }

    #[test]
    fn craft_consumes_grid_and_fills_cursor() {
        let mut player = PlayerInventory::new();
        // 2x2 inventory grid: one oak log in slot 0 -> 4 planks.
        let mut grid = Inventory::new(4);
        grid.set(0, ItemStack::of("oak_log", 1).unwrap());
        let recipes = book();
        let mut ctx = TransactionContext {
            player: &mut player,
            container: Some(&mut grid),
            recipes: &recipes,
        };
        ctx.apply(&[Action::Craft {
            grid_size: 2,
            times: 1,
        }])
        .unwrap();
        assert_eq!(player.cursor.count, 4);
        assert_eq!(player.cursor.id, ItemStack::of("oak_planks", 1).unwrap().id);
        assert!(grid.get(0).unwrap().is_empty(), "log consumed");
    }

    #[test]
    fn craft_without_a_recipe_fails() {
        let mut player = PlayerInventory::new();
        let mut grid = Inventory::new(4);
        grid.set(0, ItemStack::of("diamond", 1).unwrap());
        grid.set(1, ItemStack::of("stone", 1).unwrap());
        let recipes = book();
        let mut ctx = TransactionContext {
            player: &mut player,
            container: Some(&mut grid),
            recipes: &recipes,
        };
        assert_eq!(
            ctx.apply(&[Action::Craft {
                grid_size: 2,
                times: 1
            }])
            .unwrap_err(),
            TransactionError::NoRecipe
        );
    }

    #[test]
    fn bad_container_slot_is_rejected() {
        let mut player = PlayerInventory::new();
        let recipes = book();
        let mut ctx = TransactionContext {
            player: &mut player,
            container: None,
            recipes: &recipes,
        };
        assert_eq!(
            ctx.apply(&[Action::Drop {
                source: SlotRef::Container(0),
                count: 1
            }])
            .unwrap_err(),
            TransactionError::BadSlot(SlotRef::Container(0))
        );
    }
}
