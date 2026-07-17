//! The single home for protocol/game version constants.
//!
//! A protocol bump must only ever touch this file (and the data registries generated
//! for it) — nothing else in the workspace may hard-code these numbers.

/// Bedrock network protocol version Velors speaks natively.
///
/// Sent in `RequestNetworkSettings`/`Login` and checked during the handshake.
pub const PROTOCOL_VERSION: i32 = 766;

/// Human-readable Minecraft version matching [`PROTOCOL_VERSION`].
pub const GAME_VERSION: &str = "1.21.50";

/// RakNet protocol version expected in `OpenConnectionRequest1`.
///
/// Mismatched clients receive `IncompatibleProtocolVersion` per RakNet rules.
pub const RAKNET_PROTOCOL_VERSION: u8 = 11;

/// Server software name, as advertised in the unconnected-pong MOTD string.
pub const SERVER_SOFTWARE: &str = "Velors";
