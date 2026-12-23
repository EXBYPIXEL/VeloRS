//! Shim for the Java client's LAN/server hub surface gameplay names.
//! Upstream `horizon-client/src/lan/` is the whole multiplayer host
//! (~110k lines: connections, tracking, menus); the Bedrock server owns
//! networking in `src/`, so only the records vendored gameplay reads are
//! kept, with empty/default answers where no host exists. See
//! PROVENANCE.md.
pub mod hub;
pub mod menu;
pub mod tracking;
