//! The Velors command engine: parsing, dispatch, permissions, and the vanilla
//! command set.
//!
//! Phase 9 delivers the command layer: an argument [`parser`] (target
//! selectors, coordinates, scalars, enums), the [`Command`] trait + [`Dispatcher`]
//! with a version-agnostic parameter tree for `AvailableCommandsPacket`
//! autocomplete, [`PermissionLevel`] gating, the operator/whitelist/ban stores
//! ([`permission`]), and the vanilla [`commands`] set. Commands act through the
//! [`CommandContext`] the engine supplies, so this crate stays independent of
//! the world/entity crates.

#![deny(missing_docs)]
// `CommandSender::name` returns `&str`; impls that return a string literal
// can't adopt the lint's `&'static str` suggestion without breaking the trait.
#![allow(clippy::unnecessary_literal_bound)]

pub mod command;
pub mod commands;
pub mod error;
pub mod parser;
pub mod permission;
pub mod sender;

pub use command::{
    ArgType, Command, CommandContext, CommandData, CommandParameter, Dispatcher, Overload,
};
pub use commands::register_vanilla;
pub use error::CommandError;
pub use parser::{ArgReader, Coord, Selector, Target};
pub use permission::{BanList, OpList, Whitelist};
pub use sender::{CommandSender, ConsoleSender, PermissionLevel};
