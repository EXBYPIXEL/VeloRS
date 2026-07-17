//! Bedrock Edition network protocol layer.
//!
//! The server core never touches raw packets directly: everything flows through
//! version-agnostic internal types, and concrete wire formats live behind protocol
//! adapters registered per protocol version (Velors ships the adapter for the version
//! in [`version`]). Packet definitions follow pmmp/BedrockProtocol, cross-checked
//! against Mojang's bedrock-protocol-docs and CloudburstMC/Protocol.
//!
//! Codecs and the login flow are cross-checked against minecraft-data's 1.21.50
//! protocol dump and gophertunnel's encryption/login implementations.

#![deny(missing_docs)]

pub mod batch;
pub mod codec;
pub mod compress;
pub mod encrypt;
pub mod handshake;
pub mod login;
pub mod packets;
pub mod version;
