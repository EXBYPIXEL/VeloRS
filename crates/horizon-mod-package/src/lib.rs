//! Bedrock adaptation shim for Horizon's `horizon-mod-package`
//! (31,004 lines upstream: `.hmod` files, registry index, jar/wasm/native
//! package loading).
//!
//! Only the surface vendored Horizon crates name is provided:
//! `enabled` is copied **verbatim** from upstream (the enabled-mods
//! snapshot `horizon-items` reads), `content::DYE_COLORS` is verbatim, and
//! `manifest`/`packages`/`selection`/`mod_list`/`content` carry the record
//! shapes `horizon-gameplay`'s conversions name, with a real TOML manifest
//! parser for the fields those records hold. Package discovery, downloading,
//! signature checks and loading are deliberately absent: Bedrock Horizon
//! does not load Horizon mods.
#![forbid(unsafe_code)]

pub mod content;
pub mod enabled;
pub mod manifest;
pub mod mod_list;
pub mod packages;
pub mod selection;
