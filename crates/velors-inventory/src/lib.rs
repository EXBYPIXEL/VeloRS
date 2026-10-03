//! Items, item stacks, inventories, container UIs, crafting, and the
//! inventory-transaction engine.
//!
//! Phase 6 delivers the server-side inventory model: [`ItemStack`] with vanilla
//! stacking rules, the [`Inventory`] slot store and the [`ContainerType`] set
//! (every vanilla UI), the [`PlayerInventory`] layout, a crafting
//! [`RecipeBook`], and the [`TransactionContext`] engine that applies
//! `ItemStackRequest`-style moves and crafting atomically. Item behavior
//! specifics (durability, food, tool tiers) and per-UI processing build on
//! this in later passes.

#![deny(missing_docs)]

pub mod container;
pub mod crafting;
pub mod player;
pub mod stack;
pub mod transaction;

pub use container::{ContainerType, Inventory};
pub use crafting::{Grid, Ingredient, Recipe, RecipeBook};
pub use player::{ArmorSlot, PlayerInventory};
pub use stack::ItemStack;
pub use transaction::{Action, SlotRef, TransactionContext, TransactionError, TransactionOutput};
