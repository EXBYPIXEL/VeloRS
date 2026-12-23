//! Bedrock adaptation shim for Horizon's `horizon-client-lib`.
//!
//! Upstream this crate is the whole Java client (501,591 lines under
//! `horizon-client/src`, wgpu renderer included). Bedrock Horizon is a
//! server: it must not pull a renderer, a window, or Java-client game
//! state in. What `horizon-gameplay` actually names through
//! `horizon_client::` is, in upstream's own layering, mostly re-exports
//! of crates already vendored here — those are re-exported verbatim below
//! (`text`/`nbt_path`/`gamerules`/`scoreboard`/`snbt` from
//! `horizon-client-core`, `command` from `horizon-command`,
//! `blocks`/`enchant`/`items`/... from `horizon-items`). The remaining
//! modules are the record types and pure helpers gameplay's conversions
//! and entity logic name, with upstream shapes; anything that needs live
//! client/game state is documented at its definition as an adaptation
//! stub and is **not** wired into the Bedrock server (`src/`).
#![forbid(unsafe_code)]
extern crate self as horizon_client;

pub use horizon_client_core::Result;
pub use horizon_client_core::{bossbar, component, component_codec, gamerules, lang, nbt_path};
pub use horizon_client_core::{scoreboard, snbt, text};
pub use horizon_command as command;
pub use horizon_items::{blocks, bundle, cooldowns, enchant, flowers, item_data, items};
#[cfg(any(test, feature = "test-support"))]
pub use horizon_items::random_sequences;

pub mod api_text;
pub mod stack_memo;
pub mod join_seq;
pub use horizon_core::fast_hash;
pub mod clock;
pub mod data_cmd;
pub mod entity_rules;
pub mod gossip;
pub mod ticket_levels;
pub mod boss_overlay;
pub mod camera;
pub mod hud_layout;
pub mod menu;
pub mod merchant;
pub mod particles;
pub mod random_source;
pub mod settings;
pub mod spans;
pub mod stations;
pub mod worldborder;
pub mod assets;
pub mod chunk;
pub mod chunk_map;
pub mod collisions;
pub mod command_block;
pub mod containers;
pub mod world;
pub mod first_person;
pub mod item_attributes;
pub mod lan;
pub mod save;
pub mod server;
pub mod stopwatches;
pub mod crafting;
pub mod scoreboard_cmd;
pub mod move_gate;
pub mod motion;
pub mod falling_block;
pub mod entities;
pub mod arrows;
pub mod projectiles;
pub mod entity_nbt;
pub mod health;
pub mod mobs;
